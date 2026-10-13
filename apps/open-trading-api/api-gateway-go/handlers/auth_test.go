package handlers

import (
	"io"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"strings"
	"testing"

	"github.com/gofiber/fiber/v2"
	authpkg "github.com/koreainvestment/open-trading-api/api-gateway-go/auth"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/config"
)

func TestRegisterAuthLoginReturnsStructuredConfigMissingError(t *testing.T) {
	t.Parallel()

	app := fiber.New()
	RegisterAuth(app.Group("/api/auth"), &Deps{Auth: authpkg.NewManager(nil)})

	req := httptest.NewRequest(http.MethodPost, "/api/auth/login", strings.NewReader(`{"mode":"prod"}`))
	req.Header.Set("Content-Type", "application/json")
	resp, err := app.Test(req)
	if err != nil {
		t.Fatalf("login request failed: %v", err)
	}
	defer resp.Body.Close()

	body := mustReadBody(t, resp.Body)
	if resp.StatusCode != http.StatusUnauthorized {
		t.Fatalf("expected 401, got %d body=%s", resp.StatusCode, body)
	}
	assertBodyContains(t, body, `"error_code":"config_missing"`)
	assertBodyContains(t, body, `"retryable":false`)
	assertBodyContains(t, body, `"hint":"api-gateway KIS 설정과 .env 로딩 상태를 확인해 주세요."`)
}

func TestRegisterAuthLoginReturnsStructuredMissingCredentialsError(t *testing.T) {
	t.Parallel()

	app := fiber.New()
	RegisterAuth(app.Group("/api/auth"), &Deps{
		Auth: authpkg.NewManager(&config.Config{
			ProdUrl: "https://openapi.koreainvestment.com:9443",
		}),
	})

	req := httptest.NewRequest(http.MethodPost, "/api/auth/login", strings.NewReader(`{"mode":"prod"}`))
	req.Header.Set("Content-Type", "application/json")
	resp, err := app.Test(req)
	if err != nil {
		t.Fatalf("login request failed: %v", err)
	}
	defer resp.Body.Close()

	body := mustReadBody(t, resp.Body)
	if resp.StatusCode != http.StatusUnauthorized {
		t.Fatalf("expected 401, got %d body=%s", resp.StatusCode, body)
	}
	assertBodyContains(t, body, `"error_code":"missing_credentials"`)
	assertBodyContains(t, body, `"hint":"KIS_PROD_APP, KIS_PROD_SEC 환경변수를 확인해 주세요."`)
}

func TestRegisterAuthLoginWritesAuditEvent(t *testing.T) {
	t.Parallel()

	tmp := t.TempDir()
	app := fiber.New()
	RegisterAuth(app.Group("/api/auth"), &Deps{Auth: authpkg.NewManager(nil), DataRoot: tmp})

	req := httptest.NewRequest(http.MethodPost, "/api/auth/login", strings.NewReader(`{"mode":"prod"}`))
	req.Header.Set("Content-Type", "application/json")
	resp, err := app.Test(req)
	if err != nil {
		t.Fatalf("login request failed: %v", err)
	}
	resp.Body.Close()

	raw, err := os.ReadFile(filepath.Join(tmp, "diagnostics", "api-gateway", "write-audit", "write-events.jsonl"))
	if err != nil {
		t.Fatalf("read audit log failed: %v", err)
	}
	body := string(raw)
	assertBodyContains(t, body, `"category":"auth"`)
	assertBodyContains(t, body, `"operation":"login"`)
	assertBodyContains(t, body, `"outcome":"error"`)
}

func mustReadBody(t *testing.T, body io.Reader) string {
	t.Helper()
	raw, err := io.ReadAll(body)
	if err != nil {
		t.Fatalf("read body failed: %v", err)
	}
	return string(raw)
}

func assertBodyContains(t *testing.T, body string, needle string) {
	t.Helper()
	if !strings.Contains(body, needle) {
		t.Fatalf("expected body to contain %q, got %s", needle, body)
	}
}
