package handlers

import (
	"encoding/json"
	"io"
	"net/http"
	"net/http/httptest"
	"reflect"
	"strconv"
	"strings"
	"sync/atomic"
	"testing"

	"github.com/gofiber/fiber/v2"
)

const manualBase = "/api/system/ops/candle-ingestion/markets/"

func manualBinding(class, asset, key string) OperatorBinding {
	return OperatorBinding{OperationClass: class, Scope: OperatorScope{Asset: asset}, IdempotencyKey: key}
}

func manualUpstream(t *testing.T, calls *atomic.Int32, lastURL *atomic.Value) *httptest.Server {
	t.Helper()
	return httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		calls.Add(1)
		lastURL.Store(r.Method + " " + r.URL.RequestURI())
		w.Header().Set("Content-Type", "application/json")
		_, _ = io.WriteString(w, `{"status":"started"}`)
	}))
}

func TestManualIngestionRequiresOperator(t *testing.T) {
	control, _ := newTestOperatorControl(t)
	app := systemOpsTestApp(control, &Deps{})
	for _, p := range []string{"kr/runs/status", "kr/update", "us/deepen"} {
		method := http.MethodPost
		if p == "kr/runs/status" {
			method = http.MethodGet
		}
		resp, err := app.Test(httptest.NewRequest(method, manualBase+p, nil), -1)
		if err != nil || resp.StatusCode != fiber.StatusUnauthorized {
			t.Fatalf("%s: err=%v status=%v", p, err, resp)
		}
	}
}

func TestManualIngestionProxyAndIdempotency(t *testing.T) {
	control, _ := newTestOperatorControl(t)
	var calls atomic.Int32
	var last atomic.Value
	core := manualUpstream(t, &calls, &last)
	defer core.Close()
	app := systemOpsTestApp(control, &Deps{RustEngine: core.URL})

	cases := []struct {
		name, class, asset, path, wantURL string
		body                              map[string]any
	}{
		{"kr backfill", "ingestion_manual_backfill", "equity_kr", "kr/backfill/start", "POST /api/candles/markets/kr/backfill/start?force=true&periods=D%2C1m&throttle_ms=100&venue=krx",
			map[string]any{"periods": []string{"D", "1m"}, "venue": "krx", "force": true, "throttle_ms": 100}},
		{"us backfill", "ingestion_manual_backfill", "equity_us", "us/backfill/start", "POST /api/candles/markets/us/backfill/start?max_calls=50&periods=240m",
			map[string]any{"periods": []string{"240m"}, "max_calls": 50}},
		{"kr update", "ingestion_manual_update", "equity_kr", "kr/update", "POST /api/candles/markets/kr/update",
			map[string]any{}},
		{"us deepen", "ingestion_manual_deepen", "equity_us", "us/deepen", "POST /api/us-candles/deepen?max_calls=10&probe_symbols=3&reset_probe=true",
			map[string]any{"max_calls": 10, "reset_probe": true, "probe_symbols": 3}},
	}
	for i, tc := range cases {
		key := "manual-test-key-" + string(rune('a'+i))
		before := calls.Load()
		for attempt := 0; attempt < 2; attempt++ {
			challenge := issueHTTPChallenge(t, app, manualBinding(tc.class, tc.asset, key), "")
			payload := map[string]any{"scope": map[string]any{"asset": tc.asset}, "challenge_id": challenge, "idempotency_key": key}
			for k, v := range tc.body {
				payload[k] = v
			}
			resp, decoded := operatorJSONRequest(t, app, http.MethodPost, manualBase+tc.path, payload, "")
			if resp.StatusCode != http.StatusOK {
				t.Fatalf("%s attempt %d: status=%d %#v", tc.name, attempt, resp.StatusCode, decoded)
			}
			if attempt == 1 && decoded["deduplicated"] != true {
				t.Fatalf("%s: replay not deduplicated: %#v", tc.name, decoded)
			}
		}
		if calls.Load()-before != 1 {
			t.Fatalf("%s: upstream calls=%d, want 1", tc.name, calls.Load()-before)
		}
		if got := last.Load(); got != tc.wantURL {
			t.Fatalf("%s: upstream %v, want %s", tc.name, got, tc.wantURL)
		}
	}
}

func TestManualIngestionRejectsBadRequests(t *testing.T) {
	control, _ := newTestOperatorControl(t)
	var calls atomic.Int32
	var last atomic.Value
	core := manualUpstream(t, &calls, &last)
	defer core.Close()
	app := systemOpsTestApp(control, &Deps{RustEngine: core.URL})
	scope := map[string]any{"asset": "equity_kr"}
	req := func(path string, extra map[string]any, challenge string) int {
		payload := map[string]any{"scope": scope, "challenge_id": challenge, "idempotency_key": "manual-bad-key-1"}
		for k, v := range extra {
			payload[k] = v
		}
		resp, _ := operatorJSONRequest(t, app, http.MethodPost, manualBase+path, payload, "")
		return resp.StatusCode
	}
	if s := req("jp/update", nil, "x"); s != 400 {
		t.Fatalf("bad market status=%d", s)
	}
	if s := req("us/update", nil, "x"); s != 400 {
		t.Fatalf("scope mismatch status=%d", s)
	}
	if s := req("kr/backfill/start", map[string]any{"periods": []string{"5m"}}, "x"); s != 400 {
		t.Fatalf("kr period status=%d", s)
	}
	if s := req("kr/update", map[string]any{"venue": "bogus"}, "x"); s != 400 {
		t.Fatalf("venue status=%d", s)
	}
	if s := req("kr/update", nil, "nonexistent"); s != 409 {
		t.Fatalf("missing challenge status=%d", s)
	}
	challenge := issueHTTPChallenge(t, app, manualBinding("ingestion_manual_update", "equity_kr", "other-key-12345"), "")
	if s := req("kr/update", nil, challenge); s != 409 {
		t.Fatalf("mismatched challenge status=%d", s)
	}
	if _, err := manualBinding("ingestion_manual_deepen", "equity_kr", "manual-bad-key-1").normalized(); err == nil {
		t.Fatal("deepen accepted kr scope")
	}
	if calls.Load() != 0 {
		t.Fatalf("rejected requests reached upstream: %d", calls.Load())
	}
}

func TestManualIngestionRunsStatus(t *testing.T) {
	control, _ := newTestOperatorControl(t)
	fail, badBody := false, false
	core := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if fail && r.URL.Path == "/api/candles/markets/us/update/status" {
			w.WriteHeader(500)
			_, _ = io.WriteString(w, `{"secret":"internal"}`)
			return
		}
		if badBody && r.URL.Path == "/api/candles/markets/us/update/status" {
			_, _ = io.WriteString(w, `not json`)
			return
		}
		_, _ = io.WriteString(w, `{"running":false}`)
	}))
	defer core.Close()
	app := systemOpsTestApp(control, &Deps{RustEngine: core.URL})
	get := func(market string) (*http.Response, map[string]any) {
		return operatorJSONRequest(t, app, http.MethodGet, manualBase+market+"/runs/status", nil, "")
	}
	resp, body := get("us")
	if resp.StatusCode != 200 || body["market"] != "us" || body["backfill"] == nil || body["update"] == nil || body["observed_at"] == nil {
		t.Fatalf("status=%d %#v", resp.StatusCode, body)
	}
	if resp, _ := get("zz"); resp.StatusCode != 400 {
		t.Fatalf("bad market=%d", resp.StatusCode)
	}
	fail = true
	resp, body = get("us")
	if resp.StatusCode != 503 || body["error"].(map[string]any)["code"] != "manual_runs_status_unavailable" {
		t.Fatalf("status=%d %#v", resp.StatusCode, body)
	}
	fail, badBody = false, true
	resp, body = get("us")
	if resp.StatusCode != 503 || body["error"].(map[string]any)["code"] != "manual_runs_status_unavailable" {
		t.Fatalf("invalid upstream body: status=%d %#v", resp.StatusCode, body)
	}
}

func TestManualIngestionRunsStatusRequestsUpdateSummary(t *testing.T) {
	control, _ := newTestOperatorControl(t)
	var backfillURI, updateURI atomic.Value
	core := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.URL.Path == "/api/candles/markets/us/backfill/status" {
			backfillURI.Store(r.URL.RequestURI())
		}
		if r.URL.Path == "/api/candles/markets/us/update/status" {
			updateURI.Store(r.URL.RequestURI())
		}
		w.Header().Set("Content-Type", "application/json")
		_, _ = io.WriteString(w, `{"running":false}`)
	}))
	defer core.Close()
	app := systemOpsTestApp(control, &Deps{RustEngine: core.URL})
	request := httptest.NewRequest(http.MethodGet, manualBase+"us/runs/status", nil)
	request.Header.Set(fiber.HeaderAuthorization, "Bearer "+testOperatorToken)
	resp, err := app.Test(request, -1)
	if err != nil {
		t.Fatal(err)
	}
	_ = resp.Body.Close()
	if resp.StatusCode != http.StatusOK {
		t.Fatalf("status=%d", resp.StatusCode)
	}
	if got := backfillURI.Load(); got != "/api/candles/markets/us/backfill/status" {
		t.Fatalf("backfill upstream %v", got)
	}
	if got := updateURI.Load(); got != "/api/candles/markets/us/update/status?summary=1" {
		t.Fatalf("update upstream %v, want summary=1", got)
	}
}

func TestManualIngestionRunsStatusLargePayloadSummarized(t *testing.T) {
	control, _ := newTestOperatorControl(t)
	big := make([]string, 30000)
	for i := range big {
		big[i] = "krx:D:005930:" + strconv.Itoa(i) + ":" + strings.Repeat("x", 64)
	}
	upstream := map[string]any{
		"running": true, "done": 12, "total": 30, "legs_total": 45, "errors": 2,
		"current_key": "krx:D:005930", "current": "krx:D:005930",
		"updated_at": "2026-12-20T00:00:00Z", "last_update_at": "2026-12-20T00:00:01Z",
		"stopped_because": "", "last_error": "runtime_write: test_failure: boom",
		"startup_retry_pending": true, "startup_retry_attempts": 3,
		"startup_retry_next_at": "2026-12-20T00:05:00Z", "mode": "deepen",
		"deepen_note": "note", "deepen_bottomed": []string{"005930", "000660"},
		"deepen_partial_day": []string{"AAPL"},
		"deepen":             map[string]any{"state": "running", "stopped_because": ""},
		"status":             "running", "campaign_id": "camp-1", "target_date": "2026-12-19",
		"started_at": "2026-12-19T23:00:00Z", "finished_at": "", "elapsed_seconds": 42,
		"completed_keys": big, "cold_symbols": big, "completed": big,
		"hot_symbols": big, "failed_cold": big, "daily_retries": big, "coordinates": big,
	}
	encoded, err := json.Marshal(upstream)
	if err != nil {
		t.Fatal(err)
	}
	if len(encoded) <= 2<<20 {
		t.Fatalf("fixture too small: %d bytes", len(encoded))
	}
	core := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		w.Header().Set("Content-Type", "application/json")
		_, _ = w.Write(encoded)
	}))
	defer core.Close()
	app := systemOpsTestApp(control, &Deps{RustEngine: core.URL})

	wantFields := map[string]any{
		"running": true, "done": float64(12), "total": float64(30), "legs_total": float64(45),
		"errors": float64(2), "current_key": "krx:D:005930", "current": "krx:D:005930",
		"updated_at": "2026-12-20T00:00:00Z", "last_update_at": "2026-12-20T00:00:01Z",
		"stopped_because": "", "last_error": "runtime_write: test_failure: boom",
		"startup_retry_pending": true, "startup_retry_attempts": float64(3),
		"startup_retry_next_at": "2026-12-20T00:05:00Z", "mode": "deepen",
		"deepen_note": "note", "deepen_bottomed": []any{"005930", "000660"},
		"deepen_partial_day": []any{"AAPL"},
		"deepen":             map[string]any{"state": "running", "stopped_because": ""},
		"status":             "running", "campaign_id": "camp-1", "target_date": "2026-12-19",
		"started_at": "2026-12-19T23:00:00Z", "finished_at": "", "elapsed_seconds": float64(42),
	}
	removedFields := []string{
		"completed_keys", "cold_symbols", "completed", "hot_symbols",
		"failed_cold", "daily_retries", "coordinates",
	}
	for _, market := range []string{"kr", "us"} {
		request := httptest.NewRequest(http.MethodGet, manualBase+market+"/runs/status", nil)
		request.Header.Set(fiber.HeaderAuthorization, "Bearer "+testOperatorToken)
		resp, err := app.Test(request, -1)
		if err != nil {
			t.Fatal(err)
		}
		raw, readErr := io.ReadAll(resp.Body)
		_ = resp.Body.Close()
		if readErr != nil {
			t.Fatal(readErr)
		}
		if resp.StatusCode != http.StatusOK {
			t.Fatalf("%s status=%d body=%s", market, resp.StatusCode, raw)
		}
		if len(raw) >= 64<<10 {
			t.Fatalf("%s response too large: %d bytes", market, len(raw))
		}
		var decoded map[string]any
		if err := json.Unmarshal(raw, &decoded); err != nil {
			t.Fatalf("%s decode: %v", market, err)
		}
		if decoded["market"] != market {
			t.Fatalf("%s market=%v", market, decoded["market"])
		}
		for _, name := range []string{"backfill", "update"} {
			run, ok := decoded[name].(map[string]any)
			if !ok {
				t.Fatalf("%s/%s missing summary object: %#v", market, name, decoded[name])
			}
			for key, want := range wantFields {
				got, present := run[key]
				if !present || !reflect.DeepEqual(got, want) {
					t.Fatalf("%s/%s field %s = %#v (present=%v), want %#v", market, name, key, got, present, want)
				}
			}
			for _, key := range removedFields {
				if _, present := run[key]; present {
					t.Fatalf("%s/%s leaked large field %s", market, name, key)
				}
			}
		}
	}
}
