package handlers

import (
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"sync/atomic"
	"testing"
	"time"

	"github.com/gofiber/fiber/v2"
)

func indexMinuteTestTS(year int, month time.Month, day, hour, minute int) int64 {
	kst := time.FixedZone("KST", 9*60*60)
	return time.Date(year, month, day, hour, minute, 0, 0, kst).Unix()
}

func TestIndexMinuteCandlesToKISOutputKeepsLatestKSTDayAndDerivesChange(t *testing.T) {
	rows := indexMinuteCandlesToKISOutput([]any{
		map[string]any{"ts": indexMinuteTestTS(2026, 8, 21, 15, 30), "open": 99.0, "high": 101.0, "low": 98.0, "close": 100.0, "volume": 7.0},
		map[string]any{"ts": indexMinuteTestTS(2026, 8, 24, 9, 0), "open": 104.0, "high": 106.0, "low": 103.0, "close": 105.0, "volume": 10.0},
		map[string]any{"ts": indexMinuteTestTS(2026, 8, 24, 9, 5), "open": 105.0, "high": 111.0, "low": 105.0, "close": 110.0, "volume": 20.0},
	})
	if len(rows) != 2 {
		t.Fatalf("latest day rows=%d, want 2", len(rows))
	}
	first := asMap(rows[0])
	last := asMap(rows[1])
	if asString(first["stck_bsop_date"]) != "20260824" || asString(first["bsop_hour"]) != "090000" {
		t.Fatalf("unexpected first axis: %#v", first)
	}
	if got := parseFloat64Loose(last["bstp_nmix_prdy_vrss"]); got != 10 {
		t.Fatalf("change=%v, want 10", got)
	}
	if got := parseFloat64Loose(last["bstp_nmix_prdy_ctrt"]); got != 10 {
		t.Fatalf("change pct=%v, want 10", got)
	}
	if got := parseFloat64Loose(first["cntg_vol"]); got != 10 {
		t.Fatalf("first interval volume=%v, want 10", got)
	}
	if got := parseFloat64Loose(last["cntg_vol"]); got != 20 {
		t.Fatalf("last interval volume=%v, want 20", got)
	}
	if got := parseFloat64Loose(last["acml_vol"]); got != 30 {
		t.Fatalf("cumulative volume=%v, want 30", got)
	}
	intervalSum := 0.0
	for _, row := range rows {
		intervalSum += parseFloat64Loose(asMap(row)["cntg_vol"])
	}
	if cumulative := parseFloat64Loose(last["acml_vol"]); intervalSum != cumulative {
		t.Fatalf("interval volume sum=%v, cumulative volume=%v", intervalSum, cumulative)
	}
}

func TestIndexRootQuoteToKISOutputDerivesSignedChangeFromOfficialValues(t *testing.T) {
	now := time.Date(2026, 9, 3, 16, 41, 0, 0, time.FixedZone("KST", 9*60*60))
	row := indexRootQuoteToKISOutput(map[string]any{
		"upcode": "301", "index_value": 790.21, "prev_index": 803.98,
		"change": 13.77, "diff_pct": 1.71, "open": 814.31,
		"high": 815.79, "low": 782.87, "volume": 554329,
	}, "301", now)
	if row == nil {
		t.Fatal("official root quote must map")
	}
	if got := parseFloat64Loose(row["bstp_nmix_prdy_vrss"]); got >= 0 {
		t.Fatalf("derived change=%v, want negative", got)
	}
	if got := asString(row["stck_bsop_date"]); got != "20260903" {
		t.Fatalf("quote date=%s", got)
	}
	if indexRootQuoteToKISOutput(map[string]any{"upcode": "101", "index_value": 1}, "301", now) != nil {
		t.Fatal("cross-series upcode echo must be rejected")
	}
}

func TestMarketIndexTimepriceUsesLiveRootQuoteAndStoreOnlyForChart(t *testing.T) {
	var calls atomic.Int32
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		calls.Add(1)
		switch r.URL.Path {
		case "/api/ls/index-quote/001":
			_ = json.NewEncoder(w).Encode(map[string]any{
				"source": "ls", "tr": "t1511", "upcode": "001", "name": "종합",
				"index_value": 110.0, "prev_index": 100.0, "change": 10.0,
				"diff_pct": 10.0, "open": 104.0, "high": 111.0, "low": 103.0,
				"volume": 30.0,
			})
		case "/api/candles/history/index_kr/krx/001":
			if r.URL.Query().Get("timeframe") != "5m" || r.URL.Query().Get("limit") != "500" ||
				r.URL.Query().Get("required_end") != "20260824" {
				t.Errorf("unexpected store request: %s", r.URL.String())
				http.Error(w, "unexpected store request", http.StatusBadRequest)
				return
			}
			_ = json.NewEncoder(w).Encode(map[string]any{
				"source": "candle-store",
				"candles": []any{
					map[string]any{"ts": indexMinuteTestTS(2026, 8, 21, 15, 30), "open": 99, "high": 101, "low": 98, "close": 100, "volume": 7},
					map[string]any{"ts": indexMinuteTestTS(2026, 8, 24, 9, 0), "open": 104, "high": 106, "low": 103, "close": 105, "volume": 10},
				},
			})
		default:
			t.Errorf("unexpected core request: %s", r.URL.String())
			http.NotFound(w, r)
		}
	}))
	defer server.Close()
	deps, closeCalendar := indexCalendarTestDeps(t, server.URL, "20260824")
	defer closeCalendar()

	cacheKey := marketCacheKey("index-root-live", "001", "5")
	marketDataCache.mu.Lock()
	delete(marketDataCache.items, cacheKey)
	marketDataCache.mu.Unlock()
	defer func() {
		marketDataCache.mu.Lock()
		delete(marketDataCache.items, cacheKey)
		marketDataCache.mu.Unlock()
	}()

	app := fiber.New()
	app.Get("/index", marketIndexTimeprice(deps))
	requestURL := "/index?FID_INPUT_HOUR_1=300&FID_INPUT_ISCD=0001&FID_COND_MRKT_DIV_CODE=U"
	for attempt := 0; attempt < 2; attempt += 1 {
		response, err := app.Test(httptest.NewRequest(http.MethodGet, requestURL, nil))
		if err != nil {
			t.Fatal(err)
		}
		var body map[string]any
		if err := json.NewDecoder(response.Body).Decode(&body); err != nil {
			_ = response.Body.Close()
			t.Fatal(err)
		}
		_ = response.Body.Close()
		quote := asMap(body["live_quote"])
		if body["source"] != "ls-t1511" || len(asArray(body["output"])) != 1 ||
			body["chart_data_as_of"] != "20260824" || body["freshness"] != "fresh" ||
			parseFloat64Loose(quote["bstp_nmix_prpr"]) != 110 {
			t.Fatalf("unexpected response: %#v", body)
		}
	}
	if got := calls.Load(); got != 2 {
		t.Fatalf("core calls=%d, want one live + one store call behind cache", got)
	}
}
