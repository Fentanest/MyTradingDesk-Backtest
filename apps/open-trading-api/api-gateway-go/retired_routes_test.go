package main

import (
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"io"
	"net/http/httptest"
	"strings"
	"testing"

	"github.com/gofiber/fiber/v2"
	"github.com/gofiber/fiber/v2/middleware/logger"
	"github.com/gofiber/fiber/v2/middleware/recover"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/handlers"
)

func retiredTestApp(t *testing.T, mode string) (*fiber.App, *handlers.RetiredRoutes) {
	t.Helper()
	r := handlers.NewRetiredRoutes(mode, t.TempDir())
	t.Cleanup(r.Close)
	d := &handlers.Deps{RetiredRoutes: r}
	app := fiber.New()
	app.Use(handlers.StandardizeHTTPErrors)
	app.Use(recover.New())
	app.Use(logger.New())
	registerObservedUnusedTRRoutes(app, d)
	app.Use(gatewayCORS())
	app.Use(handlers.RejectLegacyTradeMode)
	registerUnusedTRRoutes(app.Group("/api"), d)
	return app, r
}

func retiredStack(app *fiber.App) string {
	var b strings.Builder
	for _, method := range app.Stack() {
		for _, route := range method {
			b.WriteString(route.Method)
			b.WriteByte(' ')
			b.WriteString(route.Path)
			b.WriteByte('\n')
		}
	}
	return b.String()
}

func TestRetiredRegisterStackSnapshot(t *testing.T) {
	app, _ := retiredTestApp(t, "")
	snapshot := retiredStack(app)
	sum := sha256.Sum256([]byte(snapshot))
	got := hex.EncodeToString(sum[:])
	const quoteOnlyStack = "4abb5bec9be66f37d4e80e4e8c4bc7af4d10cde461e9c31f168c3f27d4ec65ee"
	if got != quoteOnlyStack {
		t.Fatalf("register stack changed: sha256=%s routes=%d\n%s", got, strings.Count(snapshot, "\n"), snapshot)
	}
}

func TestRetiredObserveRoutesAndMiddlewareOrder(t *testing.T) {
	app, r := retiredTestApp(t, "observe")
	if r.Mode() != "observe" {
		t.Fatal(r.Status())
	}
	stack := retiredStack(app)
	sum := sha256.Sum256([]byte(stack))
	const observeSnapshot = "2059cb13e9682474952afb9fa50070247ff6f118ff154f313ed373140f54436f"
	if got := hex.EncodeToString(sum[:]); got != observeSnapshot {
		t.Fatalf("observe stack changed: sha256=%s routes=%d", got, strings.Count(stack, "\n"))
	}
	if strings.Index(stack, "GET /api/domestic-fo/quote/ls-summary") > strings.Index(stack, "GET /api/domestic-fo/*") {
		t.Fatal("LS route registered after catch-all")
	}
	for _, path := range []string{"/api/domestic-bond/order/anything", "/api/domestic-fo/order/anything", "/api/overseas-fo/account/anything", "/api/elw/quote/anything", "/api/etfetn/quote/anything"} {
		req := httptest.NewRequest("GET", path+"?mode=paper", nil)
		res, err := app.Test(req, -1)
		if err != nil {
			t.Fatal(err)
		}
		body, _ := io.ReadAll(res.Body)
		_ = res.Body.Close()
		var envelope map[string]any
		if err := json.Unmarshal(body, &envelope); err != nil {
			t.Fatal(err)
		}
		if res.StatusCode != 410 || envelope["code"] != "http_error" || envelope["message"] != "route_retired_observation" || envelope["details"] != nil {
			t.Fatalf("%s: %d %s", path, res.StatusCode, body)
		}
	}
	res, err := app.Test(httptest.NewRequest("GET", "/api/elw", nil), -1)
	if err != nil {
		t.Fatal(err)
	}
	_ = res.Body.Close()
	if res.StatusCode != 410 {
		t.Fatalf("group root status=%d", res.StatusCode)
	}
	res, err = app.Test(httptest.NewRequest("OPTIONS", "/api/elw/quote/x", nil), -1)
	if err != nil {
		t.Fatal(err)
	}
	_ = res.Body.Close()
	if res.StatusCode != 410 {
		t.Fatalf("OPTIONS status=%d", res.StatusCode)
	}
	res, err = app.Test(httptest.NewRequest("OPTIONS", "/api/domestic-fo/quote-other/x", nil), -1)
	if err != nil {
		t.Fatal(err)
	}
	_ = res.Body.Close()
	if res.StatusCode != 410 {
		t.Fatalf("LS-neighbor preflight status=%d", res.StatusCode)
	}
	for _, path := range []string{"/api/elw-other/x", "/api/etfetn-other/x", "/api/domestic-fo-other/x"} {
		res, err := app.Test(httptest.NewRequest("GET", path, nil), -1)
		if err != nil {
			t.Fatal(err)
		}
		_ = res.Body.Close()
		if res.StatusCode == 410 {
			t.Fatalf("adjacent prefix retired: %s", path)
		}
	}
	res, err = app.Test(httptest.NewRequest("GET", "/api/overseas-fo/quote/ls-proxy/INVALID", nil), -1)
	if err != nil {
		t.Fatal(err)
	}
	_ = res.Body.Close()
	if res.StatusCode != 400 {
		t.Fatalf("LS path status=%d", res.StatusCode)
	}
	res, err = app.Test(httptest.NewRequest("GET", "/api/domestic-fo/quote/ls-summary", nil), -1)
	if err != nil {
		t.Fatal(err)
	}
	_ = res.Body.Close()
	if res.StatusCode != 503 {
		t.Fatalf("domestic LS path status=%d", res.StatusCode)
	}
	preflight := httptest.NewRequest("OPTIONS", "/api/domestic-fo/quote/ls-summary", nil)
	preflight.Header.Set("Origin", "https://example.test")
	preflight.Header.Set("Access-Control-Request-Method", "GET")
	res, err = app.Test(preflight, -1)
	if err != nil {
		t.Fatal(err)
	}
	_ = res.Body.Close()
	if res.StatusCode != 204 {
		t.Fatalf("LS preflight status=%d", res.StatusCode)
	}
	if r.Status().Groups["overseas-fo"].Calls != 1 {
		t.Fatalf("LS path counted: %+v", r.Status())
	}
	if r.Status().Groups["domestic-fo"].Calls != 2 {
		t.Fatalf("domestic LS path counted: %+v", r.Status())
	}
}

func TestRetiredLSAliasesKeepCORSLegacyGateAndPreflight(t *testing.T) {
	for _, mode := range []string{"register", "observe"} {
		t.Run(mode, func(t *testing.T) {
			app, retired := retiredTestApp(t, mode)
			for _, path := range []string{
				"/api/domestic-fo/quote/ls-summary",
				"/api/domestic-fo/quote/ls-summary/",
				"/API/DOMESTIC-FO/QUOTE/LS-SUMMARY/",
				"/api/overseas-fo/quote/ls-proxy/NQ",
				"/api/overseas-fo/quote/ls-proxy/NQ/",
				"/API/OVERSEAS-FO/QUOTE/LS-PROXY/nq/",
			} {
				t.Run(path, func(t *testing.T) {
					get := httptest.NewRequest("GET", path, nil)
					get.Header.Set("Origin", "https://example.test")
					res, err := app.Test(get, -1)
					if err != nil {
						t.Fatal(err)
					}
					_ = res.Body.Close()
					if res.StatusCode != 503 || res.Header.Get("Access-Control-Allow-Origin") != "*" {
						t.Fatalf("LS GET: status=%d origin=%q", res.StatusCode, res.Header.Get("Access-Control-Allow-Origin"))
					}
					legacy := httptest.NewRequest("GET", path+"?mode=paper", nil)
					res, err = app.Test(legacy, -1)
					if err != nil {
						t.Fatal(err)
					}
					body, _ := io.ReadAll(res.Body)
					_ = res.Body.Close()
					if res.StatusCode != 400 || !strings.Contains(string(body), "broker paper mode is disabled") {
						t.Fatalf("LS legacy: status=%d body=%s", res.StatusCode, body)
					}
					preflight := httptest.NewRequest("OPTIONS", path, nil)
					preflight.Header.Set("Origin", "https://example.test")
					preflight.Header.Set("Access-Control-Request-Method", "GET")
					res, err = app.Test(preflight, -1)
					if err != nil {
						t.Fatal(err)
					}
					_ = res.Body.Close()
					if res.StatusCode != 204 || res.Header.Get("Access-Control-Allow-Origin") != "*" {
						t.Fatalf("LS OPTIONS: status=%d origin=%q", res.StatusCode, res.Header.Get("Access-Control-Allow-Origin"))
					}
				})
			}
			if mode == "observe" {
				for _, group := range []string{"domestic-fo", "overseas-fo"} {
					if got := retired.Status().Groups[group].Calls; got != 0 {
						t.Fatalf("LS requests counted in %s: %d", group, got)
					}
				}
			}
		})
	}
}
