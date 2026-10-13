package handlers

import (
	"encoding/json"
	"errors"
	"github.com/gofiber/fiber/v2"
	"github.com/gofiber/fiber/v2/middleware/recover"
	lspkg "github.com/koreainvestment/open-trading-api/api-gateway-go/ls"
	"net/http"
	"net/http/httptest"
	"testing"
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

func TestNormalizeMutationPayloadBytesAddsStructuredFields(t *testing.T) {
	t.Parallel()

	body := normalizeMutationPayloadBytes(
		[]byte(`{"status":"error","message":"generic order failed: status=429 body={}"}`),
		http.StatusOK,
		"mut-test",
	)

	var payload map[string]any
	if err := json.Unmarshal(body, &payload); err != nil {
		t.Fatalf("unmarshal normalized payload failed: %v", err)
	}
	if got := asString(payload["error_code"]); got != "upstream_rate_limited" {
		t.Fatalf("expected upstream_rate_limited, got %q", got)
	}
	if got := asString(payload["trace_id"]); got != "mut-test" {
		t.Fatalf("expected trace_id mut-test, got %q", got)
	}
	if retryable, ok := payload["retryable"].(bool); !ok || !retryable {
		t.Fatalf("expected retryable=true, got %#v", payload["retryable"])
	}
	if got := asString(payload["upstream_status"]); got != "429" {
		t.Fatalf("expected upstream_status=429, got %q", got)
	}
}

func TestLSResultIndeterminateIsStructuredAndForbidsRetry(t *testing.T) {
	t.Parallel()
	app := fiber.New()
	app.Post("/order", func(c *fiber.Ctx) error {
		return formatBrokerErr(c, &lspkg.ResultIndeterminateError{
			TR: "CSPAT00601", Result: "transport_error",
		})
	})

	resp, err := app.Test(httptest.NewRequest(http.MethodPost, "/order", nil))
	if err != nil {
		t.Fatal(err)
	}
	defer resp.Body.Close()
	body := mustReadBody(t, resp.Body)
	if resp.StatusCode != http.StatusBadGateway {
		t.Fatalf("status=%d body=%s", resp.StatusCode, body)
	}
	assertBodyContains(t, body, `"error_code":"result_indeterminate"`)
	assertBodyContains(t, body, `"result_status":"indeterminate"`)
	assertBodyContains(t, body, `"retryable":false`)
	assertBodyContains(t, body, `"upstream_result":"transport_error"`)
	assertBodyContains(t, body, "같은 주문을 다시 보내지 말고")
}
