package handlers

import (
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"strconv"
	"strings"
	"testing"
	"time"

	"github.com/gofiber/fiber/v2"
)

func TestOperatorSessionTrimSpaceRateLimitsAndCSRFBudget(t *testing.T) {
	// Zero-value OperatorControl must not panic on allowSessionLogin.
	var zero OperatorControl
	if ok, _ := zero.allowSessionLogin("127.0.0.1"); !ok {
		t.Fatal("zero-value OperatorControl rejected first login attempt")
	}

	control, _ := newTestOperatorControl(t)
	now := time.Date(2026, 12, 27, 12, 0, 0, 0, time.UTC)
	control.now = func() time.Time { return now }
	control.adminPassword = func() string { return "  correct-horse-battery \n" }

	app := fiber.New(fiber.Config{ProxyHeader: fiber.HeaderXForwardedFor})
	registerOperatorSessionRoutes(app.Group("/api/system"), &Deps{Operator: control})

	postLogin := func(ip, password string, withCSRF bool) *http.Response {
		req := httptest.NewRequest(http.MethodPost, "/api/system/ops-session", strings.NewReader(`{"password":"`+password+`"}`))
		req.Header.Set("Content-Type", "application/json")
		req.Header.Set(fiber.HeaderXForwardedFor, ip)
		if withCSRF {
			req.Header.Set(operatorCSRFHeader, "1")
		}
		resp, err := app.Test(req)
		if err != nil {
			t.Fatalf("postLogin(%s): %v", ip, err)
		}
		return resp
	}

	// 1. CSRF-rejected requests must not consume any rate-limit budget.
	for i := 0; i < 8; i++ {
		resp := postLogin("10.0.0.1", "wrong", false)
		resp.Body.Close()
		if resp.StatusCode != fiber.StatusForbidden {
			t.Fatalf("CSRF rejection #%d status = %d, want 403", i+1, resp.StatusCode)
		}
	}

	// 2. TrimSpace password auth succeeds even with surrounding whitespace in configured password.
	resp := postLogin("10.0.0.1", "correct-horse-battery", true)
	resp.Body.Close()
	if resp.StatusCode != fiber.StatusOK {
		t.Fatalf("TrimSpace password status = %d, want 200", resp.StatusCode)
	}

	// 3. Per-IP rate limit: 9 more attempts (total 10/min) return 401; 11th returns 429 + Retry-After.
	for i := 0; i < 9; i++ {
		r := postLogin("10.0.0.1", "wrong", true)
		r.Body.Close()
		if r.StatusCode != fiber.StatusUnauthorized {
			t.Fatalf("attempt #%d status = %d, want 401", i+2, r.StatusCode)
		}
	}
	limited := postLogin("10.0.0.1", "wrong", true)
	limited.Body.Close()
	if limited.StatusCode != fiber.StatusTooManyRequests {
		t.Fatalf("11th IP attempt status = %d, want 429", limited.StatusCode)
	}
	retrySec, err := strconv.Atoi(limited.Header.Get(fiber.HeaderRetryAfter))
	if err != nil || retrySec < 1 {
		t.Fatalf("IP 429 Retry-After = %q, want integer >= 1", limited.Header.Get(fiber.HeaderRetryAfter))
	}

	// 4. Global rate limit: distinct IPs consume remaining global minute budget (30/min total).
	// IP 10.0.0.1 already used 10 of 30; 2 more IPs x 10 = 20 -> total 30.
	for ipIdx := 2; ipIdx <= 3; ipIdx++ {
		ip := "10.0.0." + strconv.Itoa(ipIdx)
		for j := 0; j < 10; j++ {
			r := postLogin(ip, "wrong", true)
			r.Body.Close()
			if r.StatusCode != fiber.StatusUnauthorized {
				t.Fatalf("global budget %s #%d status = %d, want 401", ip, j+1, r.StatusCode)
			}
		}
	}
	// A brand new IP now hits the global 30/min limit.
	globalLimited := postLogin("10.0.0.99", "wrong", true)
	globalLimited.Body.Close()
	if globalLimited.StatusCode != fiber.StatusTooManyRequests {
		t.Fatalf("global 31st attempt status = %d, want 429", globalLimited.StatusCode)
	}
	globalRetry, err := strconv.Atoi(globalLimited.Header.Get(fiber.HeaderRetryAfter))
	if err != nil || globalRetry < 1 {
		t.Fatalf("global 429 Retry-After = %q, want integer >= 1", globalLimited.Header.Get(fiber.HeaderRetryAfter))
	}

	// 5. After 1 minute passes, budget recovers and login succeeds again.
	now = now.Add(61 * time.Second)
	recovered := postLogin("10.0.0.1", "correct-horse-battery", true)
	recovered.Body.Close()
	if recovered.StatusCode != fiber.StatusOK {
		t.Fatalf("post-recovery status = %d, want 200", recovered.StatusCode)
	}
}

func TestRecordNoLedgerFailureReturnsNilWhenLedgerExists(t *testing.T) {
	dir := t.TempDir()
	if err := os.WriteFile(filepath.Join(dir, "market-ledger.json"), []byte(`{}`), 0o600); err != nil {
		t.Fatal(err)
	}
	svc := &MarketCalendarService{root: dir}
	if failure := svc.recordNoLedgerFailure(); failure != nil {
		t.Fatalf("recordNoLedgerFailure() = %+v, want nil when market-ledger.json exists", failure)
	}
}

func TestCachedOfficialReadinessReturnsStaleFallbackOnChange(t *testing.T) {
	dir := t.TempDir()
	now := time.Date(2026, 12, 27, 12, 0, 0, 0, time.UTC)

	officialReadinessCache.mu.Lock()
	savedKey := officialReadinessCache.key
	savedFacts := officialReadinessCache.facts
	savedBuilding := officialReadinessCache.building
	officialReadinessCache.key = "old-key-before-change"
	officialReadinessCache.facts = &officialReadinessFacts{
		reader:     "legacy-c1",
		deprecated: true,
		err:        "stale-prior-reason",
	}
	officialReadinessCache.building = false
	officialReadinessCache.mu.Unlock()
	t.Cleanup(func() {
		// Wait briefly for background goroutine to finish before restoring cache.
		deadline := time.Now().Add(time.Second)
		for time.Now().Before(deadline) {
			officialReadinessCache.mu.Lock()
			busy := officialReadinessCache.building
			officialReadinessCache.mu.Unlock()
			if !busy {
				break
			}
			time.Sleep(5 * time.Millisecond)
		}
		officialReadinessCache.mu.Lock()
		officialReadinessCache.key = savedKey
		officialReadinessCache.facts = savedFacts
		officialReadinessCache.building = savedBuilding
		officialReadinessCache.mu.Unlock()
	})

	got := cachedOfficialReadiness(dir, now)
	if got["status"] != "input_unavailable" || got["reason"] != "stale-prior-reason" {
		t.Fatalf("cachedOfficialReadiness on key change = %+v, want stale fallback (reason=stale-prior-reason)", got)
	}
}

func TestHealthReadyProbesUpstreamsInParallelAndPreservesOrder(t *testing.T) {
	const delay = 120 * time.Millisecond
	newSlowServer := func(name string) *httptest.Server {
		return httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
			time.Sleep(delay)
			w.Header().Set("Content-Type", "application/json")
			_, _ = w.Write([]byte(`{"status":"healthy","service":"` + name + `"}`))
		}))
	}
	rustSrv := newSlowServer("rust")
	defer rustSrv.Close()
	leanSrv := newSlowServer("lean")
	defer leanSrv.Close()
	lsSrv := newSlowServer("ls_coordinator")
	defer lsSrv.Close()

	app := fiber.New()
	RegisterHealth(app, &Deps{
		RustEngine:    rustSrv.URL,
		LeanBacktest:  leanSrv.URL,
		LSCoordinator: lsSrv.URL,
	}, true)

	start := time.Now()
	resp, err := app.Test(httptest.NewRequest(http.MethodGet, "/health/ready", nil), 2000)
	elapsed := time.Since(start)
	if err != nil {
		t.Fatalf("/health/ready: %v", err)
	}
	defer resp.Body.Close()

	// Sequential would take >= 360ms; parallel should finish well under 300ms.
	if elapsed >= 300*time.Millisecond {
		t.Fatalf("/health/ready elapsed = %v, expected parallel execution (< 300ms)", elapsed)
	}

	var body struct {
		Upstream []UpstreamHealth `json:"upstream"`
	}
	if err := json.NewDecoder(resp.Body).Decode(&body); err != nil {
		t.Fatalf("decode /health/ready: %v", err)
	}
	if len(body.Upstream) != 3 ||
		body.Upstream[0].Name != "rust" ||
		body.Upstream[1].Name != "lean" ||
		body.Upstream[2].Name != "ls_coordinator" {
		t.Fatalf("upstream order = %+v, want [rust, lean, ls_coordinator]", body.Upstream)
	}
}
