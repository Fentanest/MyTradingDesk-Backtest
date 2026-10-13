package handlers

import (
	"net/http"
	"net/http/httptest"
	"strings"
	"testing"

	"github.com/gofiber/fiber/v2"
)

func TestSendExportedStrategySupportsYAMLOnly(t *testing.T) {
	t.Parallel()

	app := fiber.New()
	app.Get("/export", func(c *fiber.Ctx) error {
		return sendExportedStrategy(
			c,
			&Deps{},
			"demo_strategy",
			[]byte("metadata:\n  name: Demo\n"),
			c.Query("format"),
		)
	})

	req := httptest.NewRequest(http.MethodGet, "/export?format=yaml", nil)
	resp, err := app.Test(req)
	if err != nil {
		t.Fatalf("yaml export: %v", err)
	}
	defer resp.Body.Close()

	body := readBody(t, resp.Body)
	if resp.StatusCode != http.StatusOK {
		t.Fatalf("expected 200, got %d body=%s", resp.StatusCode, body)
	}
	if !strings.Contains(body, "metadata:") {
		t.Fatalf("expected YAML body, got %s", body)
	}
}

func TestSendExportedStrategyRejectsPythonAndZip(t *testing.T) {
	t.Parallel()

	for _, format := range []string{"python", "zip"} {
		format := format
		t.Run(format, func(t *testing.T) {
			t.Parallel()

			app := fiber.New()
			app.Get("/export", func(c *fiber.Ctx) error {
				return sendExportedStrategy(
					c,
					&Deps{},
					"demo_strategy",
					[]byte("metadata:\n  name: Demo\n"),
					c.Query("format"),
				)
			})

			req := httptest.NewRequest(http.MethodGet, "/export?format="+format, nil)
			resp, err := app.Test(req)
			if err != nil {
				t.Fatalf("%s export: %v", format, err)
			}
			defer resp.Body.Close()

			body := readBody(t, resp.Body)
			if resp.StatusCode != http.StatusBadRequest {
				t.Fatalf("expected 400 for %s, got %d body=%s", format, resp.StatusCode, body)
			}
			if !strings.Contains(body, "unsupported export format") {
				t.Fatalf("unexpected %s export body: %s", format, body)
			}
		})
	}
}
