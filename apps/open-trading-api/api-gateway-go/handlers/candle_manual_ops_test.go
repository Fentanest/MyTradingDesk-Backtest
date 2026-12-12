package handlers

import (
	"io"
	"net/http"
	"net/http/httptest"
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
