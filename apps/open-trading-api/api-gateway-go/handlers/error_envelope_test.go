package handlers

import (
	"encoding/json"
	"errors"
	"net/http"
	"net/http/httptest"
	"testing"

	"github.com/gofiber/fiber/v2"
	"github.com/gofiber/fiber/v2/middleware/recover"
)

func TestStandardizeHTTPErrorsRepresentativeFixtures(t *testing.T) {
	fixtures := []struct {
		status int
		code   string
	}{
		{400, "invalid_request"},
		{404, "not_found"},
		{409, "conflict"},
		{422, "validation_error"},
		{500, "internal_error"},
	}
	for _, fixture := range fixtures {
		fixture := fixture
		t.Run(fixture.code, func(t *testing.T) {
			app := fiber.New()
			app.Use(StandardizeHTTPErrors)
			app.Get("/fixture", func(c *fiber.Ctx) error {
				return c.Status(fixture.status).JSON(fiber.Map{"detail": "fixture message"})
			})
			response, err := app.Test(httptest.NewRequest(http.MethodGet, "/fixture", nil), -1)
			if err != nil {
				t.Fatal(err)
			}
			defer response.Body.Close()
			var payload httpErrorEnvelope
			if err := json.NewDecoder(response.Body).Decode(&payload); err != nil {
				t.Fatal(err)
			}
			if payload.Code != fixture.code || payload.Message != "fixture message" || payload.Details == nil {
				t.Fatalf("unexpected envelope: %#v", payload)
			}
		})
	}
}

func TestStandardizeHTTPErrorsWrapsReturnedFiberErrors(t *testing.T) {
	app := fiber.New()
	app.Use(StandardizeHTTPErrors)
	app.Get("/fixture", func(*fiber.Ctx) error {
		return fiber.NewError(fiber.StatusConflict, "busy")
	})

	response, err := app.Test(httptest.NewRequest(http.MethodGet, "/fixture", nil), -1)
	if err != nil {
		t.Fatal(err)
	}
	defer response.Body.Close()
	var payload httpErrorEnvelope
	if err := json.NewDecoder(response.Body).Decode(&payload); err != nil {
		t.Fatal(err)
	}
	if payload.Code != "conflict" || payload.Message != "busy" {
		t.Fatalf("unexpected envelope: %#v", payload)
	}
}

func TestStandardizeHTTPErrorsWrapsRecoveredPanics(t *testing.T) {
	app := fiber.New()
	app.Use(StandardizeHTTPErrors)
	app.Use(recover.New())
	app.Get("/panic", func(*fiber.Ctx) error {
		panic("fixture panic")
	})

	response, err := app.Test(httptest.NewRequest(http.MethodGet, "/panic", nil), -1)
	if err != nil {
		t.Fatal(err)
	}
	defer response.Body.Close()
	var payload httpErrorEnvelope
	if err := json.NewDecoder(response.Body).Decode(&payload); err != nil {
		t.Fatal(err)
	}
	if response.StatusCode != fiber.StatusInternalServerError || payload.Code != "internal_error" || payload.Message == "" {
		t.Fatalf("unexpected panic envelope: status=%d payload=%#v", response.StatusCode, payload)
	}
}

func TestStandardizeHTTPErrorsPreservesExplicitBrokerBody(t *testing.T) {
	app := fiber.New()
	app.Use(StandardizeHTTPErrors)
	app.Get("/fixture", func(c *fiber.Ctx) error {
		preserveBrokerError(c)
		return c.Status(fiber.StatusBadGateway).SendString(`{"error":"broker raw"}`)
	})

	response, err := app.Test(httptest.NewRequest(http.MethodGet, "/fixture", nil), -1)
	if err != nil {
		t.Fatal(err)
	}
	defer response.Body.Close()
	var payload map[string]any
	if err := json.NewDecoder(response.Body).Decode(&payload); err != nil {
		t.Fatal(err)
	}
	if payload["error"] != "broker raw" || payload["code"] != nil {
		t.Fatalf("broker body changed: %#v", payload)
	}
}

func TestWriteErrorEnvelopeNeverDropsMessage(t *testing.T) {
	app := fiber.New()
	app.Get("/fixture", func(c *fiber.Ctx) error {
		return writeErrorEnvelope(c, fiber.StatusInternalServerError, "", errors.New("ignored"))
	})
	response, err := app.Test(httptest.NewRequest(http.MethodGet, "/fixture", nil), -1)
	if err != nil {
		t.Fatal(err)
	}
	defer response.Body.Close()
	var payload httpErrorEnvelope
	if err := json.NewDecoder(response.Body).Decode(&payload); err != nil {
		t.Fatal(err)
	}
	if payload.Message == "" {
		t.Fatal("message must be present")
	}
}

func TestErrorMessageExtractsNestedErrorObject(t *testing.T) {
	got := errorMessage(map[string]any{"error": map[string]any{"code": "invalid_query", "message": "bad query"}}, 400)
	if got != "bad query" {
		t.Fatalf("got %q", got)
	}
	got = errorMessage(map[string]any{"error": map[string]any{"code": "invalid_query"}}, 400)
	if got != "invalid_query" {
		t.Fatalf("got %q", got)
	}
}
