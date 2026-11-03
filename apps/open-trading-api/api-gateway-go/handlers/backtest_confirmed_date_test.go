package handlers

import (
	"io"
	"net/http"
	"net/http/httptest"
	"testing"

	"github.com/gofiber/fiber/v2"
)

func TestBacktestConfirmedDateReadOnlyProxy(t *testing.T) {
	upstream := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.Method != http.MethodGet || r.URL.Path != "/api/backtest/confirmed-end-date" || r.URL.Query().Get("symbols") != "005930" {
			t.Errorf("unexpected upstream request: %s %s", r.Method, r.URL)
		}
		w.Header().Set("Content-Type", "application/json")
		io.WriteString(w, `{"success":true,"data":{"end_date":"2026-10-30"}}`)
	}))
	defer upstream.Close()
	app := fiber.New()
	RegisterBacktest(app.Group("/api/backtest"), &Deps{LeanBacktest: upstream.URL})
	response, err := app.Test(httptest.NewRequest(http.MethodGet, "/api/backtest/confirmed-end-date?symbols=005930&interval=1d", nil))
	if err != nil {
		t.Fatal(err)
	}
	defer response.Body.Close()
	if response.StatusCode != http.StatusOK {
		t.Fatalf("status %d", response.StatusCode)
	}
}
