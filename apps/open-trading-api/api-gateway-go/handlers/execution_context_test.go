package handlers

import (
	"net/http"
	"net/http/httptest"
	"testing"

	"github.com/gofiber/fiber/v2"
)

func TestRequireExecutionProviderFailsClosed(t *testing.T) {
	t.Parallel()
	app := fiber.New()
	app.Use(RequireExecutionProvider(&Deps{}))
	app.Get("/account", func(c *fiber.Ctx) error { return c.SendStatus(fiber.StatusNoContent) })

	for _, target := range []string{"/account", "/account?execution_provider=unknown"} {
		resp, err := app.Test(httptest.NewRequest(http.MethodGet, target, nil))
		if err != nil {
			t.Fatal(err)
		}
		resp.Body.Close()
		if resp.StatusCode != http.StatusBadRequest {
			t.Fatalf("%s status=%d, want 400", target, resp.StatusCode)
		}
	}

	req := httptest.NewRequest(http.MethodGet, "/account", nil)
	req.Header.Set("X-Execution-Broker", "kis")
	resp, err := app.Test(req)
	if err != nil {
		t.Fatal(err)
	}
	resp.Body.Close()
	if resp.StatusCode != http.StatusNoContent {
		t.Fatalf("explicit KIS status=%d, want 204", resp.StatusCode)
	}
}
