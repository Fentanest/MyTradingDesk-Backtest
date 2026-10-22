package handlers

import (
	"encoding/json"
	"github.com/gofiber/fiber/v2"
	"io"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"strings"
	"sync/atomic"
	"testing"
	"time"
)

func TestSystemStatusCalendarWaitNestedValueIsSafe(t *testing.T) {
	wait := map[string]any{"krx": map[string]any{"since_target_date": "2026-09-04", "open_days": float64(2)}}
	if !safeObservationValue(wait, 0) {
		t.Fatal("calendar wait map rejected")
	}
	wait["krx"].(map[string]any)["raw_response"] = "secret"
	if safeObservationValue(wait, 0) {
		t.Fatal("unsafe nested field accepted")
	}
}

func TestSystemStatusConcurrentSanitizedCachedAggregation(t *testing.T) {
	var calls atomic.Int32
	upstream := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		calls.Add(1)
		time.Sleep(80 * time.Millisecond)
		w.Header().Set("Content-Type", "application/json")
		switch r.URL.Path {
		case "/api/candles/ingestion/status":
			_, _ = w.Write([]byte(`{
          "status":"ok",
          "queue":{"total":2,"terminal":1,"processing_rate_percent":50,"states":{"new":0,"queued":1,"running":0,"pausing":0,"paused":0,"completed":1,"failed":0}},
          "asset_classes":{"equity_kr":{"registrations":2,"terminal":1,"rows_written":400,"listing_coverage":{"registered_series":2,"registered_symbols":2,"universe_symbols":3000,"percent":0}}},
          "coverage":{"req-1":{"rows":400,"target_satisfied":true},"req-2":{"rows":0,"target_satisfied":false}},
          "requests":[{"request_id":"req-2","key":{"asset":"equity_kr","symbol":"005930","timeframe":"D"},"error":{"stage":"fetch","error_class":"timeout","message":"https://internal/?apikey=SECRET Bearer RAW","stopped_at":"2026-09-02T00:00:00Z","resumable":true}}]
        }`))
		case "/diagnostics/credential-status":
			_, _ = w.Write([]byte(`{"credentials":[{"id":"sample:prod","owner":"owner","credential_kind":"api_key","configured":true,"masked":"LEAK","last_operation_class":"business","last_result_class":"success","last_success_at":"2026-09-02T00:00:00Z","url":"https://internal","raw_error":"Bearer SECRET"}]}`))
		default:
			_, _ = w.Write([]byte(`{"status":"ready","url":"http://internal:2998","message":"Bearer SECRET","watch_bot_cycles":{"active_jobs":2,"logical_cycle_total":{"count":20,"total_us":5000,"p50_us":200,"p95_us":400,"symbols":["SECRET"]},"evaluation_attempt_total":{"count":22,"total_us":4500,"p50_us":180,"p95_us":300},"user_id":"SECRET"}}`))
		}
	}))
	defer upstream.Close()

	dataRoot := t.TempDir()
	statusPath := filepath.Join(dataRoot, "diagnostics", "nxt-archiver", "status.json")
	if err := os.MkdirAll(filepath.Dir(statusPath), 0o750); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(statusPath, []byte(`{"status":"idle","expected_latest_trading_day":"20260901","latest_archived_trading_day":"20260901","last_success_at":"2026-09-01T12:00:00Z","raw_error":"SECRET"}`), 0o640); err != nil {
		t.Fatal(err)
	}

	deps := &Deps{
		RustEngine: upstream.URL, LeanBacktest: upstream.URL, LSCoordinator: upstream.URL,
		DataRoot: dataRoot,
	}
	app := fiber.New()
	RegisterSystem(app.Group("/api/system"), deps, true)
	started := time.Now()
	response, err := app.Test(httptest.NewRequest(http.MethodGet, "/api/system/status", nil), -1)
	if err != nil {
		t.Fatal(err)
	}
	defer response.Body.Close()
	elapsed := time.Since(started)
	body, _ := io.ReadAll(response.Body)
	if response.StatusCode != http.StatusOK {
		t.Fatalf("status=%d body=%s", response.StatusCode, body)
	}
	if elapsed >= 500*time.Millisecond {
		t.Fatalf("probes did not execute concurrently: %s", elapsed)
	}
	text := string(body)
	for _, forbidden := range []string{"SECRET", "Bearer", "http://internal", "https://internal", "raw_error", "raw_key", `"url"`} {
		if strings.Contains(text, forbidden) {
			t.Fatalf("system status leaked %q: %s", forbidden, text)
		}
	}
	var payload map[string]any
	if err := json.Unmarshal(body, &payload); err != nil {
		t.Fatal(err)
	}
	if asString(payload["status"]) != "healthy" || asString(asMap(payload["readiness"])["status"]) != "healthy" {
		t.Fatalf("unexpected health aggregation: %#v", payload)
	}
	// P2: only the candle project's own three components are probed; WTS-only
	// service and fields (ls-market-feed, feed, source catalog, quota, retired
	// routes, watch-bot cycles) must not come back.
	if got := len(asArray(payload["services"])); got != 3 {
		t.Fatalf("services=%d want 3: %#v", got, payload["services"])
	}
	for _, removed := range []string{"market_feed", "data_sources", "api_usage", "gateway", "watch_bot_cycles"} {
		if _, exists := payload[removed]; exists {
			t.Fatalf("removed WTS field %q is back: %#v", removed, payload)
		}
	}
	if strings.Contains(text, "ls-market-feed") {
		t.Fatalf("ls-market-feed is probed again: %s", text)
	}
	candle := asMap(payload["candle_store"])
	if asInt(candle["series_with_rows"]) != 1 || asInt(candle["target_complete_series"]) != 1 {
		t.Fatalf("E6 inventory summary mismatch: %#v", candle)
	}
	failures := asArray(candle["failures"])
	if len(failures) != 1 || asString(asMap(failures[0])["error_class"]) != "timeout" {
		t.Fatalf("sanitized failure drilldown mismatch: %#v", failures)
	}
	if asString(asMap(payload["nxt_archiver"])["freshness"]) != "fresh" {
		t.Fatalf("NXT expected-day freshness mismatch: %#v", payload["nxt_archiver"])
	}

	firstCalls := calls.Load()
	second, err := app.Test(httptest.NewRequest(http.MethodGet, "/api/system/status", nil), -1)
	if err != nil {
		t.Fatal(err)
	}
	defer second.Body.Close()
	var cached map[string]any
	if err := json.NewDecoder(second.Body).Decode(&cached); err != nil {
		t.Fatal(err)
	}
	if asMap(cached["cache"])["hit"] != true || calls.Load() != firstCalls {
		t.Fatalf("short cache was not reused: before=%d after=%d payload=%#v", firstCalls, calls.Load(), cached)
	}
	if systemStatusCacheTTL != 5*time.Second {
		t.Fatalf("status cache TTL=%s want 5s", systemStatusCacheTTL)
	}
}

func TestSystemStatusDegradedWhenOneRequiredComponentUnhealthy(t *testing.T) {
	healthy := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		w.Header().Set("Content-Type", "application/json")
		_, _ = w.Write([]byte(`{"status":"ready"}`))
	}))
	defer healthy.Close()
	broken := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		http.Error(w, "down", http.StatusServiceUnavailable)
	}))
	defer broken.Close()

	payload := collectSystemStatus(&Deps{
		RustEngine: healthy.URL, LeanBacktest: broken.URL, LSCoordinator: healthy.URL, DataRoot: t.TempDir(),
	}, true, time.Now())
	if asString(payload["status"]) != "degraded" || asString(asMap(payload["readiness"])["status"]) != "degraded" {
		t.Fatalf("one unhealthy required component must degrade the verdict: %#v", payload)
	}
}

func TestNXTStatusFreshnessUsesArchiverExpectedTradingDay(t *testing.T) {
	root := t.TempDir()
	path := filepath.Join(root, "diagnostics", "nxt-archiver", "status.json")
	if err := os.MkdirAll(filepath.Dir(path), 0o750); err != nil {
		t.Fatal(err)
	}
	// The gateway does not infer weekdays. The owner supplies the holiday-aware
	// expected trading day and the reader compares that exact business date.
	if err := os.WriteFile(path, []byte(`{"status":"idle","expected_latest_trading_day":"20260814","latest_archived_trading_day":"20260813"}`), 0o640); err != nil {
		t.Fatal(err)
	}
	status := readNXTStatus(root, time.Now().UTC())
	if status["freshness"] != "stale" {
		t.Fatalf("expected stale holiday-aware status, got %#v", status)
	}
	if err := os.WriteFile(path, []byte(`{"status":"idle","expected_latest_trading_day":"20260814","latest_archived_trading_day":"20260814"}`), 0o640); err != nil {
		t.Fatal(err)
	}
	status = readNXTStatus(root, time.Now().UTC())
	if status["freshness"] != "fresh" {
		t.Fatalf("expected fresh holiday-aware status, got %#v", status)
	}
}
