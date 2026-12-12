package main

// Root-package smoke test: main.go owns the middleware order and health route
// registration but has no exported seam, so this mirrors the same assembly with
// a minimal app and asserts the boundary contract (live probe + error envelope).

import (
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"testing"

	"github.com/gofiber/fiber/v2"

	"github.com/koreainvestment/open-trading-api/api-gateway-go/handlers"
)

func newSmokeApp() *fiber.App {
	app := fiber.New(fiber.Config{DisableStartupMessage: true})
	app.Use(handlers.StandardizeHTTPErrors)
	app.Use(gatewayCORS())
	handlers.RegisterHealth(app, &handlers.Deps{}, false)
	app.Get("/api/boom", func(*fiber.Ctx) error {
		return fiber.NewError(fiber.StatusTeapot, "smoke failure")
	})
	return app
}

func TestSmokeAppServesLiveProbeAndErrorEnvelope(t *testing.T) {
	app := newSmokeApp()

	live, err := app.Test(httptest.NewRequest(http.MethodGet, "/health/live", nil), -1)
	if err != nil {
		t.Fatal(err)
	}
	defer live.Body.Close()
	if live.StatusCode != fiber.StatusOK {
		t.Fatalf("health/live status = %d", live.StatusCode)
	}
	var livePayload map[string]any
	if err := json.NewDecoder(live.Body).Decode(&livePayload); err != nil {
		t.Fatal(err)
	}
	if livePayload["status"] != "live" || livePayload["service"] != "api-gateway" || livePayload["config_loaded"] != false {
		t.Fatalf("health/live body: %#v", livePayload)
	}

	boom, err := app.Test(httptest.NewRequest(http.MethodGet, "/api/boom", nil), -1)
	if err != nil {
		t.Fatal(err)
	}
	defer boom.Body.Close()
	var boomPayload map[string]any
	if err := json.NewDecoder(boom.Body).Decode(&boomPayload); err != nil {
		t.Fatal(err)
	}
	if boom.StatusCode != fiber.StatusTeapot || boomPayload["code"] != "http_error" || boomPayload["message"] != "smoke failure" {
		t.Fatalf("returned fiber error envelope: %d %#v", boom.StatusCode, boomPayload)
	}

	missing, err := app.Test(httptest.NewRequest(http.MethodGet, "/api/missing", nil), -1)
	if err != nil {
		t.Fatal(err)
	}
	defer missing.Body.Close()
	var missingPayload map[string]any
	if err := json.NewDecoder(missing.Body).Decode(&missingPayload); err != nil {
		t.Fatal(err)
	}
	if missing.StatusCode != fiber.StatusNotFound || missingPayload["code"] != "not_found" {
		t.Fatalf("not-found envelope: %d %#v", missing.StatusCode, missingPayload)
	}
}

func TestSmokeAppAnswersCORSPreflight(t *testing.T) {
	app := newSmokeApp()
	request := httptest.NewRequest(http.MethodOptions, "/health/live", nil)
	request.Header.Set(fiber.HeaderOrigin, "http://localhost:3000")
	request.Header.Set(fiber.HeaderAccessControlRequestMethod, http.MethodGet)
	response, err := app.Test(request, -1)
	if err != nil {
		t.Fatal(err)
	}
	defer response.Body.Close()
	if got := response.Header.Get(fiber.HeaderAccessControlAllowOrigin); got != "*" && got != "http://localhost:3000" {
		t.Fatalf("CORS allow-origin = %q", got)
	}
}
