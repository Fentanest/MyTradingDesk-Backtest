package handlers

import (
	"context"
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
			if !strings.Contains(body, "선택한 파일 형식은 지원하지 않습니다.") {
				t.Fatalf("unexpected %s export body: %s", format, body)
			}
		})
	}
}

func TestValidateYAMLWithRustKeepsPercentMessageVerbatim(t *testing.T) {
	t.Parallel()
	srv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		w.WriteHeader(http.StatusBadRequest)
		_, _ = w.Write([]byte(`{"message":"bad value %s here"}`))
	}))
	defer srv.Close()
	_, err := validateYAMLWithRust(&Deps{RustEngine: srv.URL}, "a: 1")
	if err == nil || err.Error() != "bad value %s here" {
		t.Fatalf("message must be verbatim, got %v", err)
	}
}

func TestCallCoordinateRetryPostRejectsEmptyBaseURL(t *testing.T) {
	t.Parallel()
	_, _, err := callCoordinateRetryPost(context.Background(), "", internalCoordinateRetry{})
	if err == nil || err.Error() != "rust engine unavailable" {
		t.Fatalf("empty base must fail before dialing, got %v", err)
	}
}
