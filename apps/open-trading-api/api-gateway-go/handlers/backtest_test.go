package handlers

import (
	"bytes"
	"encoding/json"
	"io"
	"net/http"
	"net/http/httptest"
	"strings"
	"testing"

	"github.com/gofiber/fiber/v2"
)

func TestRegisterBacktestRunDoesNotIssueOrInjectKISToken(t *testing.T) {
	t.Parallel()

	leanServer := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.URL.Path != "/api/backtest/run" {
			t.Fatalf("unexpected lean path: %s", r.URL.Path)
		}
		if r.Method != http.MethodPost {
			t.Fatalf("expected POST to lean, got %s", r.Method)
		}
		if ct := r.Header.Get("Content-Type"); ct != fiber.MIMEApplicationJSON {
			t.Fatalf("expected application/json content-type, got %s", ct)
		}
		body, err := io.ReadAll(r.Body)
		if err != nil {
			t.Fatalf("read upstream body: %v", err)
		}
		payload := map[string]any{}
		if err := json.Unmarshal(body, &payload); err != nil {
			t.Fatalf("decode upstream body: %v", err)
		}
		if _, exists := payload["access_token"]; exists {
			t.Fatalf("backtest received a KIS token: %#v", payload["access_token"])
		}
		if payload["strategy_id"] != "sma_crossover" {
			t.Fatalf("unexpected strategy id: %#v", payload["strategy_id"])
		}
		w.Header().Set("Content-Type", "application/json")
		_, _ = w.Write([]byte(`{"success":true,"job_id":"lean-1","status":"running"}`))
	}))
	defer leanServer.Close()

	deps := &Deps{LeanBacktest: leanServer.URL}

	app := fiber.New()
	RegisterBacktest(app.Group("/api/backtest"), deps)

	req := httptest.NewRequest(
		http.MethodPost,
		"/api/backtest/run?mode=prod",
		bytes.NewBufferString(`{"strategy_id":"sma_crossover","symbols":["005930"],"start_date":"2024-05-01","end_date":"2024-05-03"}`),
	)
	req.Header.Set("Content-Type", fiber.MIMEApplicationJSON)
	req.Header.Set("X-User-Id", "alice")

	resp, err := app.Test(req, -1)
	if err != nil {
		t.Fatalf("fiber app returned error: %v", err)
	}
	defer resp.Body.Close()

	if resp.StatusCode != http.StatusOK {
		body, _ := io.ReadAll(resp.Body)
		t.Fatalf("expected 200, got %d body=%s", resp.StatusCode, string(body))
	}
	body, _ := io.ReadAll(resp.Body)
	if !bytes.Contains(body, []byte(`"job_id":"lean-1"`)) {
		t.Fatalf("expected lean response body, got %s", string(body))
	}
}

func TestRegisterBacktestRunRoutesStageStrategyToRust(t *testing.T) {
	t.Parallel()

	rustHit := false
	rustServer := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.URL.Path != "/api/backtest/run" {
			t.Fatalf("unexpected rust path: %s", r.URL.Path)
		}
		payload := map[string]any{}
		if err := json.NewDecoder(r.Body).Decode(&payload); err != nil {
			t.Fatalf("decode rust request: %v", err)
		}
		if _, exists := payload["access_token"]; exists {
			t.Fatalf("stage backtest received a KIS token: %#v", payload["access_token"])
		}
		rustHit = true
		w.Header().Set("Content-Type", "application/json")
		_, _ = w.Write([]byte(`{"success":true,"job_id":"bt-1","status":"pending"}`))
	}))
	defer rustServer.Close()

	leanServer := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		t.Fatalf("stage strategy must not reach LEAN (path %s)", r.URL.Path)
	}))
	defer leanServer.Close()

	deps := &Deps{RustEngine: rustServer.URL, LeanBacktest: leanServer.URL}

	app := fiber.New()
	RegisterBacktest(app.Group("/api/backtest"), deps)

	// yaml_content carrying a per-series operand marks a stage / 멀티시리즈 strategy.
	body := `{"yaml_content":"strategy:\n  builder_mode: stage_builder\n  entry:\n    conditions:\n      - series_target: kospi\n        series_timeframe: 1d\n","symbols":["005930"],"start_date":"2025-08-01","end_date":"2026-06-30","interval":"15m"}`
	req := httptest.NewRequest(http.MethodPost, "/api/backtest/run?mode=prod", bytes.NewBufferString(body))
	req.Header.Set("Content-Type", fiber.MIMEApplicationJSON)
	req.Header.Set("X-User-Id", "alice")

	resp, err := app.Test(req, -1)
	if err != nil {
		t.Fatalf("fiber app returned error: %v", err)
	}
	defer resp.Body.Close()
	out, _ := io.ReadAll(resp.Body)
	if !rustHit {
		t.Fatalf("stage strategy should route to Rust; body=%s", string(out))
	}
	if !bytes.Contains(out, []byte(`"job_id":"bt-1"`)) {
		t.Fatalf("expected rust response, got %s", string(out))
	}
}

func TestRegisterBacktestRunRoutesUSMinuteOrderWindowToLEAN(t *testing.T) {
	t.Parallel()

	rustServer := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		t.Errorf("supported US minute request reached Rust: %s", r.URL.Path)
		w.WriteHeader(http.StatusInternalServerError)
	}))
	defer rustServer.Close()

	leanServer := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		body, err := io.ReadAll(r.Body)
		if err != nil || r.URL.Path != "/api/backtest/run" || !bytes.Contains(body, []byte(`"session":"premarket"`)) {
			t.Errorf("LEAN received path %s, body %s, error %v", r.URL.Path, body, err)
		}
		w.Header().Set("Content-Type", "application/json")
		_, _ = w.Write([]byte(`{"success":true,"job_id":"lean-us","status":"pending"}`))
	}))
	defer leanServer.Close()

	app := fiber.New()
	RegisterBacktest(app.Group("/api/backtest"), &Deps{
		RustEngine:   rustServer.URL,
		LeanBacktest: leanServer.URL,
	})
	req := httptest.NewRequest(
		http.MethodPost,
		"/api/backtest/run",
		bytes.NewBufferString(`{"strategy_id":"sma_crossover","market":"us","session":"premarket","symbols":["AAPL"],"start_date":"2026-01-01","end_date":"2026-01-31","interval":"15m"}`),
	)
	req.Header.Set("Content-Type", fiber.MIMEApplicationJSON)
	resp, err := app.Test(req, -1)
	if err != nil {
		t.Fatalf("fiber app returned error: %v", err)
	}
	defer resp.Body.Close()
	body, _ := io.ReadAll(resp.Body)
	if !bytes.Contains(body, []byte(`"job_id":"lean-us"`)) {
		t.Fatalf("expected LEAN response, got %s", string(body))
	}
}

func TestBacktestRuntimeSelectionRoutesNXTAndUnifiedToRust(t *testing.T) {
	for _, body := range []string{
		`{"market":"kr","venue":"nxt","session":"NX"}`,
		`{"market":"kr","venue":"unified","session":"UN"}`,
	} {
		if !backtestUsesStageRuntime([]byte(body), &Deps{}) {
			t.Fatalf("venue-qualified request must use Rust: %s", body)
		}
	}
	if backtestUsesStageRuntime([]byte(`{"market":"kr","venue":"krx","session":"J"}`), &Deps{}) {
		t.Fatal("plain KRX request should remain eligible for LEAN")
	}
}

func TestBacktestRuntimeSelectionRoutesEqualRebalanceToRust(t *testing.T) {
	for _, tc := range []struct {
		body string
		rust bool
	}{
		{`{"market":"us","session":"regular","interval":"1d","portfolio_allocation":"equal_rebalance"}`, true},
		{`{"market":"kr","venue":"krx","session":"J","portfolio_allocation":" equal_rebalance "}`, true},
		{`{"market":"kr","venue":"krx","session":"J","portfolio_allocation":"equal_static"}`, false},
		// An explicit LEAN choice still reaches LEAN, which refuses it with its own code.
		{`{"market":"kr","venue":"krx","session":"J","engine":"lean","portfolio_allocation":"equal_rebalance"}`, false},
	} {
		if got := backtestUsesStageRuntime([]byte(tc.body), &Deps{}); got != tc.rust {
			t.Fatalf("route=%v want=%v: %s", got, tc.rust, tc.body)
		}
	}
}

func TestBacktestRuntimeSelectionUsesSharedCapabilities(t *testing.T) {
	for _, tc := range []struct {
		body string
		rust bool
	}{
		{`{"market":"us","session":"regular","interval":"1d"}`, false},
		{`{"market":"us","session":"regular","interval":"daily"}`, false},
		{`{"market":"us","session":"regular","interval":"15m"}`, false},
		{`{"market":"us","session":"premarket","interval":"60m"}`, false},
		{`{"market":"us","session":"after","interval":"120m"}`, false},
		{`{"market":"us","session":"daytime","interval":"240m"}`, false},
		{`{"market":"us","interval":"intraday"}`, false},
		{`{"market":"us","session":"all_extended","interval":"15m"}`, true},
		{`{"market":"us","session":"closed","interval":"15m"}`, true},
		{`{"market":"us","session":"after","interval":"1mo"}`, true},
		{`{"market":"us","session":"regular","interval":"1w"}`, false},
		{`{"market":"us","session":"regular","venue":"us","interval":"1d"}`, false},
		{`{"market":"us","session":"regular","venue":"krx","interval":"1d"}`, false},
		{`{"market":"us","session":"regular","venue":"nxt","interval":"1d"}`, true},
		{`{"market":"kr","session":"J","venue":"us","interval":"1d"}`, true},
		{`{"market":"us","session":"after","interval":"1d"}`, true},
		{`{"market":"us","session":"regular","engine":"lean","interval":"15m"}`, false},
	} {
		if got := backtestUsesStageRuntime([]byte(tc.body), &Deps{}); got != tc.rust {
			t.Fatalf("capability route=%v want=%v: %s", got, tc.rust, tc.body)
		}
	}
}

func TestRegisterBacktestStatusRoutesByJobPrefix(t *testing.T) {
	t.Parallel()

	rustServer := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.URL.Path != "/api/backtest/bt-9/status" {
			t.Fatalf("unexpected rust path: %s", r.URL.Path)
		}
		w.Header().Set("Content-Type", "application/json")
		_, _ = w.Write([]byte(`{"success":true,"data":{"state":"completed","engine":"rust"}}`))
	}))
	defer rustServer.Close()

	leanServer := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.URL.Path != "/api/backtest/lean-7/status" {
			t.Fatalf("unexpected lean path: %s", r.URL.Path)
		}
		w.Header().Set("Content-Type", "application/json")
		_, _ = w.Write([]byte(`{"success":true,"data":{"state":"running","engine":"lean"}}`))
	}))
	defer leanServer.Close()

	app := fiber.New()
	RegisterBacktest(app.Group("/api/backtest"), &Deps{RustEngine: rustServer.URL, LeanBacktest: leanServer.URL})

	for _, tc := range []struct{ job, engine string }{
		{"bt-9", "rust"},
		{"lean-7", "lean"},
	} {
		req := httptest.NewRequest(http.MethodGet, "/api/backtest/"+tc.job+"/status", nil)
		resp, err := app.Test(req, -1)
		if err != nil {
			t.Fatalf("fiber app returned error: %v", err)
		}
		body, _ := io.ReadAll(resp.Body)
		resp.Body.Close()
		if !bytes.Contains(body, []byte(`"engine":"`+tc.engine+`"`)) {
			t.Fatalf("job %s should route to %s, got %s", tc.job, tc.engine, string(body))
		}
	}
}

func TestRegisterBacktestJobsPassesThroughLeanResponse(t *testing.T) {
	t.Parallel()

	leanServer := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.URL.Path != "/api/backtest/jobs" {
			t.Fatalf("unexpected lean path: %s", r.URL.Path)
		}
		if r.URL.RawQuery != "limit=5" {
			t.Fatalf("expected query passthrough, got %q", r.URL.RawQuery)
		}
		if r.Method != http.MethodGet {
			t.Fatalf("expected GET to lean, got %s", r.Method)
		}
		w.Header().Set("Content-Type", "application/json")
		_, _ = w.Write([]byte(`{"success":true,"data":[{"job_id":"lean-1","state":"completed"}]}`))
	}))
	defer leanServer.Close()

	app := fiber.New()
	RegisterBacktest(app.Group("/api/backtest"), &Deps{LeanBacktest: leanServer.URL})

	req := httptest.NewRequest(http.MethodGet, "/api/backtest/jobs?limit=5", nil)
	resp, err := app.Test(req, -1)
	if err != nil {
		t.Fatalf("fiber app returned error: %v", err)
	}
	defer resp.Body.Close()

	if resp.StatusCode != http.StatusOK {
		body, _ := io.ReadAll(resp.Body)
		t.Fatalf("expected 200, got %d body=%s", resp.StatusCode, string(body))
	}
	body, err := io.ReadAll(resp.Body)
	if err != nil {
		t.Fatal(err)
	}
	var payload struct {
		Success bool `json:"success"`
		Data    []struct {
			JobID string `json:"job_id"`
			State string `json:"state"`
		} `json:"data"`
	}
	if err := json.Unmarshal(body, &payload); err != nil {
		t.Fatalf("invalid passthrough JSON: %v body=%s", err, body)
	}
	if !payload.Success || len(payload.Data) != 1 || payload.Data[0].JobID != "lean-1" || payload.Data[0].State != "completed" {
		t.Fatalf("unexpected passthrough body: %s", body)
	}

}

func TestRegisterBacktestCompareAndFactsheetProxyToRust(t *testing.T) {
	t.Parallel()

	rustServer := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		switch r.URL.Path {
		case "/api/backtest/compare":
			if r.Method != http.MethodPost {
				t.Fatalf("expected compare POST, got %s", r.Method)
			}
			w.Header().Set("Content-Type", "application/json")
			_, _ = w.Write([]byte(`{"success":true,"data":{"schema_version":1}}`))
		case "/api/backtest/bt-7/factsheet.pdf", "/api/backtest/lean-fixture/factsheet.pdf":
			if r.Method != http.MethodGet {
				t.Fatalf("expected factsheet GET, got %s", r.Method)
			}
			w.Header().Set("Content-Type", "application/pdf")
			w.Header().Set("Content-Disposition", "attachment; filename=backtest-factsheet.pdf")
			_, _ = w.Write([]byte("%PDF-1.4\nfixture"))
		default:
			t.Fatalf("unexpected rust path: %s", r.URL.Path)
		}
	}))
	defer rustServer.Close()

	app := fiber.New()
	RegisterBacktest(app.Group("/api/backtest"), &Deps{RustEngine: rustServer.URL})

	compareReq := httptest.NewRequest(http.MethodPost, "/api/backtest/compare", bytes.NewBufferString(`{"left_job_id":"bt-1","right_job_id":"bt-2"}`))
	compareReq.Header.Set("Content-Type", fiber.MIMEApplicationJSON)
	compareResp, err := app.Test(compareReq, -1)
	if err != nil {
		t.Fatalf("compare request failed: %v", err)
	}
	compareBody, _ := io.ReadAll(compareResp.Body)
	compareResp.Body.Close()
	if !bytes.Contains(compareBody, []byte(`"schema_version":1`)) {
		t.Fatalf("unexpected compare response: %s", string(compareBody))
	}

	for _, job := range []string{"bt-7", "lean-fixture"} {
		factsheetReq := httptest.NewRequest(http.MethodGet, "/api/backtest/"+job+"/factsheet.pdf", nil)
		factsheetResp, err := app.Test(factsheetReq, -1)
		if err != nil {
			t.Fatalf("factsheet request failed: %v", err)
		}
		defer factsheetResp.Body.Close()
		factsheetBody, _ := io.ReadAll(factsheetResp.Body)
		if contentType := factsheetResp.Header.Get("Content-Type"); contentType != "application/pdf" {
			t.Fatalf("expected PDF content type, got %q", contentType)
		}
		if !bytes.HasPrefix(factsheetBody, []byte("%PDF-1.4")) {
			t.Fatalf("unexpected factsheet response: %q", string(factsheetBody))
		}
	}
}

func TestMergeBacktestJobsDoesNotHideUpstreamFailure(t *testing.T) {
	t.Parallel()
	bad := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) { w.WriteHeader(500) }))
	defer bad.Close()
	broken := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) { _, _ = w.Write([]byte("{not json")) }))
	defer broken.Close()
	good := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		_, _ = w.Write([]byte(`{"success":true,"data":[{"job_id":"lean-1"}]}`))
	}))
	defer good.Close()
	do := func(d *Deps) (int, string) {
		app := fiber.New()
		RegisterBacktest(app.Group("/api/backtest"), d)
		resp, err := app.Test(httptest.NewRequest(http.MethodGet, "/api/backtest/jobs", nil), -1)
		if err != nil {
			t.Fatal(err)
		}
		defer resp.Body.Close()
		b, _ := io.ReadAll(resp.Body)
		return resp.StatusCode, string(b)
	}
	if s, b := do(&Deps{RustEngine: bad.URL, LeanBacktest: broken.URL}); s != http.StatusBadGateway {
		t.Fatalf("all upstreams failed: want 502, got %d %s", s, b)
	}
	if s, b := do(&Deps{}); s != http.StatusServiceUnavailable {
		t.Fatalf("no upstream: want 503, got %d %s", s, b)
	}
	s, b := do(&Deps{RustEngine: bad.URL, LeanBacktest: good.URL})
	if s != http.StatusOK || !strings.Contains(b, `"warnings"`) || !strings.Contains(b, "lean-1") {
		t.Fatalf("partial: want 200 with warnings, got %d %s", s, b)
	}
}
