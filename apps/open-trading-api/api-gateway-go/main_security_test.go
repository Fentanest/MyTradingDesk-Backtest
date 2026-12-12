package main

import (
	"net/http"
	"net/http/httptest"
	"testing"

	"github.com/gofiber/fiber/v2"

	"github.com/koreainvestment/open-trading-api/api-gateway-go/handlers"
)

func TestGatewayCORSLoopbackOnly(t *testing.T) {
	app := fiber.New()
	app.Use(gatewayCORS())
	app.Get("/x", func(c *fiber.Ctx) error { return c.SendString("ok") })
	for origin, want := range map[string]bool{
		"http://localhost:8081":         true,
		"http://127.0.0.1:3002":         true,
		"https://evil.example":          false,
		"http://localhost.evil.example": false,
		"null":                          false,
	} {
		req := httptest.NewRequest("GET", "/x", nil)
		req.Header.Set("Origin", origin)
		resp, err := app.Test(req)
		if err != nil {
			t.Fatal(err)
		}
		if got := resp.Header.Get("Access-Control-Allow-Origin") != ""; got != want {
			t.Fatalf("origin %q allowed=%v want %v", origin, got, want)
		}
	}
}

func TestInternalIngestionBoundary(t *testing.T) {
	app := fiber.New()
	app.Group("/internal/candle-ingestion", requireInternalIngestionBoundary).
		Get("/ping", func(c *fiber.Ctx) error { return c.SendString("ok") })
	cases := []struct {
		name   string
		host   string
		hdr    map[string]string
		status int
	}{
		{"internal", "api-gateway:2997", nil, 200},
		{"origin", "api-gateway:2997", map[string]string{"Origin": "https://evil.example"}, 403},
		{"fetch-site", "api-gateway:2997", map[string]string{"Sec-Fetch-Site": "cross-site"}, 403},
		{"referer", "api-gateway:2997", map[string]string{"Referer": "https://evil.example/"}, 403},
		{"xff", "api-gateway:2997", map[string]string{"X-Forwarded-For": "203.0.113.10"}, 403},
		{"host", "evil.example", nil, 403},
	}
	for _, tc := range cases {
		req := httptest.NewRequest("GET", "http://"+tc.host+"/internal/candle-ingestion/ping", nil)
		for k, v := range tc.hdr {
			req.Header.Set(k, v)
		}
		resp, err := app.Test(req)
		if err != nil {
			t.Fatal(err)
		}
		if resp.StatusCode != tc.status {
			t.Fatalf("%s: status %d want %d", tc.name, resp.StatusCode, tc.status)
		}
	}
}

func newAssembledGatewayApp(t *testing.T) *fiber.App {
	t.Helper()
	dir := t.TempDir()
	deps := &handlers.Deps{DataRoot: dir, Operator: handlers.NewOperatorControl("", dir)}
	app := fiber.New()
	registerGatewayRoutes(app, deps, nil, false)
	return app
}

func TestAssembledGatewaySecurity(t *testing.T) {
	app := newAssembledGatewayApp(t)
	do := func(method, url string, hdr map[string]string) *http.Response {
		req := httptest.NewRequest(method, url, nil)
		for k, v := range hdr {
			req.Header.Set(k, v)
		}
		resp, err := app.Test(req)
		if err != nil {
			t.Fatal(err)
		}
		return resp
	}
	if st := do("GET", "/api/engine/health", nil).StatusCode; st != http.StatusNotFound {
		t.Fatalf("/api/engine/health status %d want 404", st)
	}
	if do("GET", "/api/engine/health", nil).Header.Get("Location") != "" {
		t.Fatal("engine redirect must not exist")
	}
	r := do("GET", "/health", map[string]string{"Origin": "https://evil.example"})
	if r.Header.Get("Access-Control-Allow-Origin") != "" {
		t.Fatal("evil origin must not get CORS allow")
	}
	r = do("GET", "/health", map[string]string{"Origin": "http://localhost:8081"})
	if r.Header.Get("Access-Control-Allow-Origin") == "" {
		t.Fatal("loopback origin must get CORS allow")
	}
	const internal = "/internal/candle-ingestion/domestic-halt/ready"
	if st := do("GET", "http://api-gateway:2997"+internal, map[string]string{"Origin": "https://evil.example"}).StatusCode; st != http.StatusForbidden {
		t.Fatalf("browser origin status %d want 403", st)
	}
	if st := do("GET", "http://evil.example"+internal, nil).StatusCode; st != http.StatusForbidden {
		t.Fatalf("bad host status %d want 403", st)
	}
	if st := do("GET", "http://api-gateway:2997"+internal, nil).StatusCode; st == http.StatusForbidden {
		t.Fatal("internal caller must pass the boundary")
	}
}
