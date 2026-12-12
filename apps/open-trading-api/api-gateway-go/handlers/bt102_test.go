package handlers

import (
	"net/http"
	"net/http/httptest"
	"strings"
	"sync"
	"sync/atomic"
	"testing"
	"time"

	"github.com/gofiber/fiber/v2"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/auth"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/config"
)

func TestBT102SystemStatusConcurrentMissCollectsOnce(t *testing.T) {
	var calls atomic.Int32
	upstream := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.URL.Path == "/health/ready" {
			calls.Add(1)
		}
		time.Sleep(100 * time.Millisecond)
		_, _ = w.Write([]byte(`{"status":"ready"}`))
	}))
	defer upstream.Close()
	cache := &systemStatusCache{}
	deps := &Deps{RustEngine: upstream.URL, LeanBacktest: upstream.URL, LSCoordinator: upstream.URL, DataRoot: t.TempDir()}
	var wg sync.WaitGroup
	for i := 0; i < 8; i++ {
		wg.Add(1)
		go func() { defer wg.Done(); cache.get(deps, true) }()
	}
	wg.Wait()
	// three /health/ready probes per single collection
	if got := calls.Load(); got != 3 {
		t.Fatalf("health probes=%d want 3 (one collection)", got)
	}
}

func TestBT102CredentialStatusIncludesCollection3Deduped(t *testing.T) {
	has := func(cfg *config.Config, id string) bool {
		for _, item := range gatewayCredentialStatus(&Deps{Auth: auth.NewManager(cfg)}) {
			if item["id"] == id {
				return true
			}
		}
		return false
	}
	if !has(&config.Config{MyApp: "p", MySec: "s", KISApp3: "c3", KISSec3: "s"}, "kis:collection:3") {
		t.Fatal("collection:3 missing")
	}
	if has(&config.Config{MyApp: "p", MySec: "s", KISApp3: "p", KISSec3: "s"}, "kis:collection:3") {
		t.Fatal("collection:3 duplicating prod key reported")
	}
	if has(&config.Config{MyApp: "p", MySec: "s", KISApp2: "c2", KISSec2: "s", KISApp3: "c2", KISSec3: "s"}, "kis:collection:3") {
		t.Fatal("collection:3 duplicating collection:2 reported")
	}
}

func TestBT102ForwardRejectsOversizedUpstreamBody(t *testing.T) {
	big := strings.Repeat("x", maxProxyResponseBytes+1)
	upstream := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		_, _ = w.Write([]byte(big))
	}))
	defer upstream.Close()
	app := fiber.New()
	var forwardErr error
	app.Get("/x", func(c *fiber.Ctx) error {
		_, _, _, _, forwardErr = doForwardWithHTTPClient(c, upstream.URL, http.MethodGet, 30*time.Second)
		return c.SendStatus(fiber.StatusOK)
	})
	resp, err := app.Test(httptest.NewRequest(http.MethodGet, "/x", nil), -1)
	if err != nil {
		t.Fatal(err)
	}
	_ = resp.Body.Close()
	if forwardErr == nil || !strings.Contains(forwardErr.Error(), "exceeds") {
		t.Fatalf("want explicit size error, got %v", forwardErr)
	}
}
