// N17 cache expiry is independent of provider outcome and retained OHLCV.
package handlers

import (
	"github.com/koreainvestment/open-trading-api/api-gateway-go/marketdata"
	"strconv"
	"time"

	"bytes"
	"io"
	"net/http"
	"net/http/httptest"
	"os"
	"sync/atomic"

	"encoding/json"
	"github.com/gofiber/fiber/v2"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/intraday"
	"testing"
)

func TestN17RustCacheTodayExpiredRowsSurvive(t *testing.T) {
	var p map[string]any
	if e := json.Unmarshal(n13TodayFixture(t, "J"), &p); e != nil {
		t.Fatal(e)
	}
	p["current_bar_state"] = "missing_retryable"
	p["current_bar_ts"] = nil
	p["expected_bucket"] = nil
	p["day_final"] = false
	p["coverage_status"] = "partial"
	p["window_status"] = "partial"
	delete(p, "intraday_evidence")
	p["intraday_evidence_result"] = map[string]any{"error": "cache_authority_expired", "evidence": nil}
	wire, _ := json.Marshal(p)
	out, d, b, e := decodeTodayCore(wire, "005930", "J")
	if e != nil {
		t.Fatal(e)
	}
	if len(b) != 128 {
		t.Fatal(len(b))
	}
	overlayToday(out, d, b, nil, "")
	if out["current_bar_state"] != "missing_retryable" || out["current_bar_ts"] != nil || out["day_final"] != false {
		t.Fatal("overlay restored expired authority", out["current_bar_state"])
	}
}
func TestN17RustCacheLegacyCannotRestorePresent(t *testing.T) {
	f := engineSeriesFacts{Intraday: intraday.Unavailable("cache_authority_expired"), CurrentBarState: "missing_retryable", LiveLegOutcome: "bars", LiveLegRows: 1}
	applyCurrentMinuteFacts(&f, []minuteOutCandle{{Ts: 1, Finality: "forming", CaptureCoverage: "complete"}})
	out := fiber.Map{}
	seriesFactsJSON(f, out)
	if out["current_bar_state"] != "missing_retryable" || out["current_bar_ts"] != nil || out["current_bar_finality"] != nil || out["current_bar_capture_coverage"] != nil {
		t.Fatal("positive current survived", out)
	}
	if out["live_leg_outcome"] != "bars" || out["live_leg_rows"] != 1 {
		t.Fatal("provider facts changed")
	}
}

func TestN17RustCacheActualHTTPGolden(t *testing.T) {
	original, err := os.ReadFile("testdata/n17-rust-today-expired.json")
	if err != nil {
		t.Fatal(err)
	}
	before := bytes.Clone(original)
	var calls atomic.Int64
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		calls.Add(1)
		if r.URL.Path != "/api/candles/005930" || r.URL.RawQuery != "venue=krx&period=3m&window=today" {
			t.Error(r.URL.String())
			w.WriteHeader(500)
			return
		}
		w.Write(original)
	}))
	defer server.Close()
	app := fiber.New()
	app.Get("/minute/:code", marketMinuteCandles(&Deps{RustEngine: server.URL}))
	response, err := app.Test(httptest.NewRequest("GET", "/minute/005930?market=J&period=3m&window=today", nil))
	if err != nil {
		t.Fatal(err)
	}
	defer response.Body.Close()
	body, err := io.ReadAll(response.Body)
	if err != nil {
		t.Fatal(err)
	}
	if response.StatusCode != 200 {
		t.Fatalf("%d %s", response.StatusCode, body)
	}
	var p map[string]any
	json.Unmarshal(body, &p)
	if p["current_bar_state"] != "missing_retryable" || p["current_bar_ts"] != nil || p["day_final"] != false || p["coverage_status"] != "partial" || len(p["candles"].([]any)) != 1 {
		t.Fatal(string(body))
	}
	if calls.Load() != 1 || !bytes.Equal(original, before) {
		t.Fatal("input/calls changed")
	}
	if path := os.Getenv("N17_GO_GOLDEN_OUT"); path != "" {
		if err := os.WriteFile(path, body, 0600); err != nil {
			t.Fatal(err)
		}
	}
}
func TestN17RustCacheTodayStrictNegativeControls(t *testing.T) {
	original, err := os.ReadFile("testdata/n17-rust-today-expired.json")
	if err != nil {
		t.Fatal(err)
	}
	for _, kind := range []string{"wrong_date", "count", "ohlcv", "present", "final", "complete", "unrelated", "old_server"} {
		t.Run(kind, func(t *testing.T) {
			var p map[string]any
			json.Unmarshal(original, &p)
			switch kind {
			case "wrong_date":
				p["trading_date"] = "2026-09-03"
			case "count":
				p["coverage"].(map[string]any)["observed_count"] = 0
			case "ohlcv":
				p["candles"].([]any)[0].(map[string]any)["high"] = 0
			case "present":
				p["current_bar_state"] = "present"
			case "final":
				p["day_final"] = true
			case "complete":
				p["coverage_status"] = "complete"
			case "unrelated":
				p["intraday_evidence_result"].(map[string]any)["error"] = "generation_changed"
			case "old_server":
				delete(p, "intraday_evidence_result")
			}
			wire, _ := json.Marshal(p)
			if _, _, _, err := decodeTodayCore(wire, "005930", "J"); err == nil {
				t.Fatal("invalid expired payload accepted")
			}
		})
	}
}

func TestN17RustCacheActualLegacyHTTP(t *testing.T) {
	for _, kind := range []string{"daily", "minute"} {
		t.Run(kind, func(t *testing.T) {
			raw, e := os.ReadFile("testdata/n17-rust-" + kind + "-expired.json")
			if e != nil {
				t.Fatal(e)
			}
			var calls atomic.Int64
			server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
				calls.Add(1)
				if r.URL.Path != "/api/candles/005930" {
					t.Error(r.URL.String())
					w.WriteHeader(500)
					return
				}
				w.Write(raw)
			}))
			defer server.Close()
			app := fiber.New()
			query := "/bars/005930?market=J&period=3m"
			if kind == "daily" {
				app.Get("/bars/:code", marketDailyLiveCandles(&Deps{RustEngine: server.URL}))
				query = "/bars/005930?market=J&period=D"
			} else {
				app.Get("/bars/:code", marketMinuteCandles(&Deps{RustEngine: server.URL}))
			}
			response, e := app.Test(httptest.NewRequest("GET", query, nil))
			if e != nil {
				t.Fatal(e)
			}
			defer response.Body.Close()
			body, _ := io.ReadAll(response.Body)
			var p map[string]any
			json.Unmarshal(body, &p)
			wantRows := 1
			if kind == "minute" {
				wantRows = 2
			}
			if response.StatusCode != 200 || p["current_bar_state"] != "missing_retryable" || p["current_bar_ts"] != nil || p["current_bar_finality"] != nil || p["current_bar_capture_coverage"] != nil || p["client_ttl_sec"] != float64(0) || p["live_leg_outcome"] != "bars" || len(p["candles"].([]any)) != wantRows {
				t.Fatal(string(body))
			}
			if calls.Load() != 1 {
				t.Fatal(calls.Load())
			}
		})
	}
}

func TestN17RustCacheNoRowCannotSeed(t *testing.T) {
	now := time.Date(2026, 9, 4, 8, 20, 0, 0, kstZone)
	facts := engineSeriesFacts{CurrentBarState: "missing_retryable", TradingDate: "2026-09-04", ExpectedSourceAxis: "N", LiveLegOutcome: "no_row"}
	status := map[string]string{"feed_mode": "nxt", "startup_state": "streaming", "shards": "2", "connected_shards": "2", "subscribed": "100", "observed_at_unix_ms": strconv.FormatInt(now.UnixMilli(), 10)}
	quote := marketdata.Quote{Code: "005930", FeedMode: "nxt", Price: 71000, Open: 70000, High: 72000, Low: 69000, AccVolume: 1234, Date: "20260904", TZ: "Asia/Seoul", RecvTs: now.UnixMilli(), Present: true}
	if _, _, _, ok := seedDomesticDailyFromSnapshot(nil, quote, status, "nxt", "D", 10, facts, now); !ok {
		t.Fatal("fresh no_row seed control failed")
	}
	facts.Intraday = intraday.Unavailable("cache_authority_expired")
	rows, source, got, ok := seedDomesticDailyFromSnapshot(nil, quote, status, "nxt", "D", 10, facts, now)
	if ok || source != "" || len(rows) != 0 || got.LiveLegOutcome != "no_row" {
		t.Fatal("expired no_row was seeded")
	}
}
