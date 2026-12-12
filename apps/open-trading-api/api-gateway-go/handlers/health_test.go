package handlers

import (
	"encoding/json"
	"io"
	"net/http"
	"net/http/httptest"
	"strings"
	"testing"
	"time"

	"github.com/gofiber/fiber/v2"
)

func TestRegisterHealthAcceptsSlowCoreReadiness(t *testing.T) {
	core := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		time.Sleep(2200 * time.Millisecond)
		w.Header().Set("Content-Type", "application/json")
		_, _ = w.Write([]byte(`{"status":"ready"}`))
	}))
	defer core.Close()
	other := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		_, _ = w.Write([]byte(`{"status":"ready"}`))
	}))
	defer other.Close()

	app := fiber.New()
	RegisterHealth(app, &Deps{RustEngine: core.URL, LeanBacktest: other.URL, LSCoordinator: other.URL}, true)
	resp, err := app.Test(httptest.NewRequest(http.MethodGet, "/health/ready", nil), -1)
	if err != nil {
		t.Fatal(err)
	}
	defer resp.Body.Close()
	var body struct {
		Status   string           `json:"status"`
		Upstream []UpstreamHealth `json:"upstream"`
	}
	if err := json.NewDecoder(resp.Body).Decode(&body); err != nil {
		t.Fatal(err)
	}
	if resp.StatusCode != http.StatusOK || body.Status != "healthy" {
		t.Fatalf("slow ready core must stay healthy: code=%d body=%+v", resp.StatusCode, body)
	}
	if len(body.Upstream) != 3 || body.Upstream[0].Name != "rust" || body.Upstream[0].HTTPStatus != http.StatusOK || body.Upstream[0].Status != "healthy" {
		t.Fatalf("slow core readiness was lost: %+v", body.Upstream)
	}
}

func TestRegisterHealthReportsStructuredUpstreamStatus(t *testing.T) {
	t.Parallel()

	healthyServer := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		w.Header().Set("Content-Type", "application/json")
		_, _ = w.Write([]byte(`{"status":"healthy","service":"ok"}`))
	}))
	defer healthyServer.Close()

	okServer := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		w.Header().Set("Content-Type", "application/json")
		_, _ = w.Write([]byte(`{"status":"ok","service":"ok"}`))
	}))
	defer okServer.Close()

	degradedServer := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		w.WriteHeader(http.StatusServiceUnavailable)
		w.Header().Set("Content-Type", "application/json")
		_, _ = w.Write([]byte(`{"status":"error","message":"upstream down"}`))
	}))
	defer degradedServer.Close()

	app := fiber.New()
	RegisterHealth(app, &Deps{
		RustEngine:    healthyServer.URL,
		LeanBacktest:  degradedServer.URL,
		LSCoordinator: okServer.URL,
	}, true)

	req := httptest.NewRequest(http.MethodGet, "/health/ready", nil)
	resp, err := app.Test(req, -1)
	if err != nil {
		t.Fatalf("health request failed: %v", err)
	}
	defer resp.Body.Close()

	body, _ := io.ReadAll(resp.Body)
	if resp.StatusCode != http.StatusServiceUnavailable {
		t.Fatalf("expected 503, got %d body=%s", resp.StatusCode, string(body))
	}
	bodyText := string(body)
	if !strings.Contains(bodyText, `"status":"degraded"`) {
		t.Fatalf("expected degraded status, got %s", bodyText)
	}
	if !strings.Contains(bodyText, `"name":"lean"`) {
		t.Fatalf("expected lean upstream entry, got %s", bodyText)
	}
	if !strings.Contains(bodyText, `"http_status":503`) {
		t.Fatalf("expected failing upstream status code, got %s", bodyText)
	}
	if !strings.Contains(bodyText, `"health_path":"/health/ready"`) {
		t.Fatalf("expected health path in response, got %s", bodyText)
	}
}

func TestRegisterHealthKeepsLivenessLocalAndLegacyReadinessAlias(t *testing.T) {
	t.Parallel()

	app := fiber.New()
	RegisterHealth(app, &Deps{}, false)

	live, err := app.Test(httptest.NewRequest(http.MethodGet, "/health/live", nil), -1)
	if err != nil {
		t.Fatalf("liveness request failed: %v", err)
	}
	defer live.Body.Close()
	liveBody, _ := io.ReadAll(live.Body)
	if live.StatusCode != http.StatusOK || !strings.Contains(string(liveBody), `"status":"live"`) {
		t.Fatalf("unexpected liveness response: status=%d body=%s", live.StatusCode, liveBody)
	}

	legacy, err := app.Test(httptest.NewRequest(http.MethodGet, "/api/health", nil), -1)
	if err != nil {
		t.Fatalf("legacy readiness request failed: %v", err)
	}
	defer legacy.Body.Close()
	legacyBody, _ := io.ReadAll(legacy.Body)
	if legacy.StatusCode != http.StatusServiceUnavailable || !strings.Contains(string(legacyBody), `"status":"degraded"`) {
		t.Fatalf("unexpected legacy readiness response: status=%d body=%s", legacy.StatusCode, legacyBody)
	}
}

func TestProbeUpstreamHandlesMissingConfiguration(t *testing.T) {
	t.Parallel()

	probe := probeUpstream("context_service", "", "/health")
	if probe.Status != "not_configured" {
		t.Fatalf("expected not_configured, got %s", probe.Status)
	}
	if probe.Message == "" {
		t.Fatalf("expected explanatory message")
	}
}

// Core coordinate isolation is informational, while global ledger failures and
// candle dependencies retain readiness semantics; removed WTS policy is ignored.
func TestHealthPropagatesCoordinateReadiness(t *testing.T) {
	for _, mode := range []string{"ready", "pending", "global", "unresolved", "other_dependency", "policy"} {
		t.Run(mode, func(t *testing.T) {
			pending := 0
			if mode == "pending" {
				pending = 1
			}
			status, code := "ready", http.StatusOK
			if mode == "global" || mode == "unresolved" {
				status, code = "not_ready", http.StatusServiceUnavailable
			}
			core := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
				policy := map[string]any{"supported": true, "policy_revision": "p1-fixture"}
				if mode == "policy" {
					policy = map[string]any{"supported": false}
				}
				w.Header().Set("Content-Type", "application/json")
				w.WriteHeader(code)
				_ = json.NewEncoder(w).Encode(map[string]any{"status": status, "temporary_order_policy": policy,
					"series_ledger": map[string]any{"ready": code == 200, "pending_count": pending, "pending_reasons": map[string]int{"evidence_conflict": pending}}})
			}))
			defer core.Close()
			other := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
				w.Header().Set("Content-Type", "application/json")
				if mode == "other_dependency" {
					w.WriteHeader(http.StatusServiceUnavailable)
				}
				_ = json.NewEncoder(w).Encode(map[string]any{"status": "ready", "temporary_order_policy": map[string]any{"supported": true, "policy_revision": "p1-fixture"}})
			}))
			defer other.Close()
			app := fiber.New()
			RegisterHealth(app, &Deps{RustEngine: core.URL, LeanBacktest: other.URL, LSCoordinator: other.URL}, true)
			want := http.StatusOK
			if mode != "ready" && mode != "pending" && mode != "policy" {
				want = http.StatusServiceUnavailable
			}
			for _, path := range []string{"/health/ready", "/api/health"} {
				response, err := app.Test(httptest.NewRequest(http.MethodGet, path, nil), -1)
				if err != nil {
					t.Fatal(err)
				}
				var body struct {
					Status   string           `json:"status"`
					Upstream []UpstreamHealth `json:"upstream"`
				}
				err = json.NewDecoder(response.Body).Decode(&body)
				response.Body.Close()
				if err != nil {
					t.Fatal(err)
				}
				if response.StatusCode != want {
					t.Fatalf("%s code=%d want=%d payload=%+v", path, response.StatusCode, want, body)
				}
				if want == 200 && body.Status != "healthy" {
					t.Fatalf("unexpected status %s", body.Status)
				}
				if len(body.Upstream) != 3 {
					t.Fatalf("missing upstreams: %+v", body)
				}
				ledger := body.Upstream[0].Payload["series_ledger"].(map[string]any)
				if ledger["pending_count"] != float64(pending) {
					t.Fatalf("lost pending details: %+v", ledger)
				}
				reasons := ledger["pending_reasons"].(map[string]any)
				if reasons["evidence_conflict"] != float64(pending) {
					t.Fatalf("lost reason: %+v", ledger)
				}
			}
		})
	}
}

// P1: order-guard is deleted; a stale temporary_order_policy field from an
// older upstream must still be ignored by candle readiness.
func TestCandleReadinessDoesNotRequireDormantN18Revision(t *testing.T) {
	for _, revision := range []string{"p1-fixture", "old-revision", ""} {
		server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
			json.NewEncoder(w).Encode(map[string]any{"status": "ready", "temporary_order_policy": map[string]any{"supported": true, "policy_revision": revision}})
		}))
		app := fiber.New()
		RegisterHealth(app, &Deps{RustEngine: server.URL, LSCoordinator: server.URL, LeanBacktest: server.URL}, true)
		response, e := app.Test(httptest.NewRequest("GET", "/health/ready", nil), -1)
		if e != nil {
			t.Fatal(e)
		}
		response.Body.Close()
		server.Close()
		want := 200
		if response.StatusCode != want {
			t.Fatalf("revision %s status=%d", revision, response.StatusCode)
		}
	}
}

func TestProbeUpstreamClassifiesNonJSON200AsError(t *testing.T) {
	t.Parallel()
	srv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) { _, _ = w.Write([]byte("<html>not json")) }))
	defer srv.Close()
	if probe := probeUpstream("x", srv.URL, "/health"); probe.Status != "error" || probe.Message == "" {
		t.Fatalf("non-JSON 200 must be error, got %+v", probe)
	}
}
