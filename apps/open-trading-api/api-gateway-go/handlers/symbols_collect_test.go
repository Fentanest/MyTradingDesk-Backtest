package handlers

import (
	"io"
	"net/http"
	"net/http/httptest"
	"strings"
	"sync/atomic"
	"testing"

	"github.com/gofiber/fiber/v2"
)

func testP5HMasterCollection(t *testing.T, market, path, coreResponse string, expectedCount float64) {
	t.Helper()
	control, _ := newTestOperatorControl(t)
	var calls atomic.Int32
	core := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		calls.Add(1)
		if r.Method != http.MethodPost || r.URL.Path != path {
			t.Errorf("wrong core request: %s %s", r.Method, r.URL.Path)
		}
		if r.Header.Get("Authorization") != "" {
			t.Error("operator bearer forwarded to core")
		}
		w.Header().Set("Content-Type", "application/json")
		_, _ = io.WriteString(w, coreResponse)
	}))
	defer core.Close()
	deps := &Deps{Operator: control, RustEngine: core.URL, DataRoot: t.TempDir()}
	app := fiber.New()
	RegisterSymbols(app.Group("/api/symbols"), deps)
	RegisterSymbolMasterCollections(app.Group("/api"), deps)
	RegisterSystemOps(app.Group("/api/system/ops", control.RequireOperator), deps)
	unauthenticated, err := app.Test(httptest.NewRequest(http.MethodPost, path, strings.NewReader("{}")))
	if err != nil {
		t.Fatal(err)
	}
	_ = unauthenticated.Body.Close()
	if unauthenticated.StatusCode != http.StatusUnauthorized || calls.Load() != 0 {
		t.Fatalf("unauthorized collection status=%d calls=%d", unauthenticated.StatusCode, calls.Load())
	}
	binding := OperatorBinding{OperationClass: "symbols_collect_" + market, Scope: OperatorScope{Asset: "equity_" + market}, IdempotencyKey: "p5h-master-" + market}
	challengeID := issueHTTPChallenge(t, app, binding, "")
	response, result := operatorJSONRequest(t, app, http.MethodPost, path, operatorActionBody{
		Scope: binding.Scope, IdempotencyKey: binding.IdempotencyKey, ChallengeID: challengeID,
	}, "")
	if response.StatusCode != http.StatusOK || result["success"] != true || result["total_count"] != expectedCount || calls.Load() != 1 {
		t.Fatalf("authenticated collection status=%d result=%#v calls=%d", response.StatusCode, result, calls.Load())
	}
	if result["updated_at"] != "2026-10-05T00:00:00Z" {
		t.Fatalf("missing core collection timestamp: %#v", result)
	}
}

func TestP5HMasterCollectionKR(t *testing.T) {
	testP5HMasterCollection(t, "kr", "/api/symbols/collect", `{"status":"success","count":4000,"kospi_count":2000,"kosdaq_count":2000,"synced_at":"2026-10-05T00:00:00Z"}`, 4000)
}

func TestP5HMasterCollectionUS(t *testing.T) {
	testP5HMasterCollection(t, "us", "/api/us-symbols/collect", `{"status":"success","counts":{"total":12000},"synced_at":"2026-10-05T00:00:00Z"}`, 12000)
}
