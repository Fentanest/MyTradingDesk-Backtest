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

func TestMarketIndexDailyChartUsesStoreAndNeverBrokerFallback(t *testing.T) {
	var calls atomic.Int32
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		calls.Add(1)
		if r.URL.Path != "/api/candles/history/index_kr/krx/001" ||
			r.URL.Query().Get("timeframe") != "D" ||
			r.URL.Query().Get("from") != "20260801" ||
			r.URL.Query().Get("to") != "20260827" ||
			r.URL.Query().Get("required_end") != "20260826" {
			t.Errorf("unexpected store request: %s", r.URL.String())
			http.Error(w, "unexpected store request", http.StatusBadRequest)
			return
		}
		_ = json.NewEncoder(w).Encode(map[string]any{
			"source": "candle-store",
			"candles": []any{
				map[string]any{"ts": time.Date(2026, 8, 25, 0, 0, 0, 0, time.UTC).Unix(), "close": 3210.5, "open": 3200.0, "high": 3220.0, "low": 3190.0, "volume": 10},
				map[string]any{"ts": time.Date(2026, 8, 26, 0, 0, 0, 0, time.UTC).Unix(), "close": 3225.5, "open": 3211.0, "high": 3230.0, "low": 3205.0, "volume": 20},
				// Calendar finality가 아직 8/26이면 날짜가 8/27인 장중 row는 미확정이다.
				map[string]any{"ts": time.Date(2026, 8, 27, 0, 0, 0, 0, time.UTC).Unix(), "close": 3999.9, "open": 3900.0, "high": 4000.0, "low": 3800.0, "volume": 5},
			},
		})
	}))
	defer server.Close()
	deps, closeCalendar := indexCalendarTestDeps(t, server.URL, "20260826")
	defer closeCalendar()

	cacheKey := marketCacheKey("index-daily-store", "001", "D", "20260801", "20260827")
	marketDataCache.mu.Lock()
	delete(marketDataCache.items, cacheKey)
	marketDataCache.mu.Unlock()
	defer func() {
		marketDataCache.mu.Lock()
		delete(marketDataCache.items, cacheKey)
		marketDataCache.mu.Unlock()
	}()

	app := fiber.New()
	app.Get("/index", marketIndexDailyChart(deps))
	requestURL := "/index?FID_COND_MRKT_DIV_CODE=U&FID_INPUT_ISCD=0001&" +
		"FID_INPUT_DATE_1=20260801&FID_INPUT_DATE_2=20260827&FID_PERIOD_DIV_CODE=D"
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
		if body["source"] != "candle-store" || body["msg_cd"] != "STORE000" ||
			body["data_as_of"] != "20260826" || body["freshness"] != "fresh" {
			t.Fatalf("unexpected provenance: %#v", body)
		}
		rows := asArray(body["output2"])
		if len(rows) != 2 || asString(asMap(rows[0])["stck_bsop_date"]) != "20260826" {
			t.Fatalf("unexpected output2: %#v", rows)
		}
	}
	if got := calls.Load(); got != 1 {
		t.Fatalf("store calls=%d, want 1 behind cache", got)
	}

	unsupported, err := app.Test(httptest.NewRequest(http.MethodGet,
		"/index?FID_COND_MRKT_DIV_CODE=U&FID_INPUT_ISCD=9999&FID_INPUT_DATE_1=20260801&FID_INPUT_DATE_2=20260826&FID_PERIOD_DIV_CODE=D", nil))
	if err != nil {
		t.Fatal(err)
	}
	defer unsupported.Body.Close()
	if unsupported.StatusCode != fiber.StatusServiceUnavailable || calls.Load() != 1 {
		t.Fatalf("unsupported status=%d store calls=%d", unsupported.StatusCode, calls.Load())
	}
}

func TestLSUpcodeMappingMatchesOfficialT1511Specification(t *testing.T) {
	want := map[string]string{
		"0001": "001", // KIS 코스피 -> LS 코스피
		"1001": "301", // KIS 코스닥 -> LS 코스닥
		"2001": "101", // KIS 코스피200 -> LS 코스피200
	}
	for kisCode, lsCode := range want {
		if got := lsUpcodeForKISIndexCode(kisCode); got != lsCode {
			t.Fatalf("KIS %s mapped to LS %s, want %s", kisCode, got, lsCode)
		}
	}
}

func TestIndexStoreCandlesToKISOutput2AggregatesMonthlyBarsByYear(t *testing.T) {
	rows := indexStoreCandlesToKISOutput2([]any{
		map[string]any{"ts": time.Date(2025, 1, 31, 0, 0, 0, 0, time.UTC).Unix(), "close": 100.0, "open": 90.0, "high": 110.0, "low": 80.0, "volume": 3.0},
		map[string]any{"ts": time.Date(2025, 2, 28, 0, 0, 0, 0, time.UTC).Unix(), "close": 120.0, "open": 101.0, "high": 130.0, "low": 95.0, "volume": 5.0},
		map[string]any{"ts": time.Date(2026, 1, 31, 0, 0, 0, 0, time.UTC).Unix(), "close": 140.0, "open": 130.0, "high": 145.0, "low": 125.0, "volume": 7.0},
	}, true, "20250101", "20261231")
	if len(rows) != 2 {
		t.Fatalf("yearly rows=%d, want 2", len(rows))
	}
	latest := asMap(rows[0])
	older := asMap(rows[1])
	if asString(latest["stck_bsop_date"]) != "20260131" || asString(older["stck_bsop_date"]) != "20250228" {
		t.Fatalf("unexpected yearly order: %#v", rows)
	}
	if got := parseFloat64Loose(older["bstp_nmix_oprc"]); got != 90 {
		t.Fatalf("year open=%v, want 90", got)
	}
	if got := parseFloat64Loose(older["bstp_nmix_hgpr"]); got != 130 {
		t.Fatalf("year high=%v, want 130", got)
	}
	if got := parseFloat64Loose(older["acml_vol"]); got != 8 {
		t.Fatalf("year volume=%v, want 8", got)
	}
}
