package handlers

import (
	"io"
	"net/http"
	"net/http/httptest"
	"testing"

	"github.com/gofiber/fiber/v2"
)

func TestBacktestCancelRoutesByJobPrefixAndForwardsStatus(t *testing.T) {
	t.Parallel()

	upstream := func(name string, status int, body string, hits *[]string) *httptest.Server {
		return httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
			*hits = append(*hits, name+" "+r.Method+" "+r.URL.Path)
			w.Header().Set("Content-Type", "application/json")
			w.WriteHeader(status)
			_, _ = w.Write([]byte(body))
		}))
	}
	var rustHits, leanHits []string
	rust := upstream("rust", http.StatusOK, `{"success":true,"job_id":"bt-1","status":"cancelled"}`, &rustHits)
	defer rust.Close()
	lean := upstream("lean", http.StatusConflict, `{"detail":"done"}`, &leanHits)
	defer lean.Close()

	app := fiber.New()
	RegisterBacktest(app.Group("/api/backtest"), &Deps{RustEngine: rust.URL, LeanBacktest: lean.URL})

	do := func(method, path string) (int, string) {
		resp, err := app.Test(httptest.NewRequest(method, path, nil), -1)
		if err != nil {
			t.Fatal(err)
		}
		defer resp.Body.Close()
		raw, _ := io.ReadAll(resp.Body)
		return resp.StatusCode, string(raw)
	}

	if status, _ := do(http.MethodPost, "/api/backtest/bt-1/cancel"); status != http.StatusOK {
		t.Fatalf("rust cancel status = %d", status)
	}
	if len(rustHits) != 1 || rustHits[0] != "rust POST /api/backtest/bt-1/cancel" || len(leanHits) != 0 {
		t.Fatalf("rust routing wrong: rust=%v lean=%v", rustHits, leanHits)
	}
	if status, body := do(http.MethodPost, "/api/backtest/lean-20260101-ab/cancel"); status != http.StatusConflict || body != `{"detail":"done"}` {
		t.Fatalf("lean 409 not forwarded: %d %s", status, body)
	}
	if len(leanHits) != 1 || leanHits[0] != "lean POST /api/backtest/lean-20260101-ab/cancel" {
		t.Fatalf("lean routing wrong: %v", leanHits)
	}
	if status, _ := do(http.MethodPost, "/api/backtest/..%2Fx/cancel"); status != http.StatusBadRequest && status != http.StatusNotFound {
		t.Fatalf("dot-segment id must be rejected, got %d", status)
	}
	if len(rustHits)+len(leanHits) != 2 {
		t.Fatalf("rejected id reached an upstream: rust=%v lean=%v", rustHits, leanHits)
	}
}

func TestBacktestCancelForwardsNotFound(t *testing.T) {
	t.Parallel()
	lean := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		w.WriteHeader(http.StatusNotFound)
	}))
	defer lean.Close()
	app := fiber.New()
	RegisterBacktest(app.Group("/api/backtest"), &Deps{LeanBacktest: lean.URL})
	resp, err := app.Test(httptest.NewRequest(http.MethodPost, "/api/backtest/lean-missing/cancel", nil), -1)
	if err != nil {
		t.Fatal(err)
	}
	defer resp.Body.Close()
	if resp.StatusCode != http.StatusNotFound {
		t.Fatalf("404 not forwarded: %d", resp.StatusCode)
	}
}
