package main

import (
	"net/http"
	"net/http/httptest"
	"testing"

	"github.com/gofiber/fiber/v2"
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

func TestEngineProxyRouteRemoved(t *testing.T) {
	app := fiber.New()
	resp, err := app.Test(httptest.NewRequest("GET", "/api/engine/health", nil))
	if err != nil {
		t.Fatal(err)
	}
	if resp.StatusCode != http.StatusNotFound {
		t.Fatalf("status %d want 404", resp.StatusCode)
	}
}
