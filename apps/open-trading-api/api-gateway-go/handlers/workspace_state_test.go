package handlers

import (
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"strings"
	"testing"

	"github.com/gofiber/fiber/v2"
)

func TestRegisterWorkspaceStateStoresBacktesterStocksAndHasNoBuilderRoutes(t *testing.T) {
	tmp := t.TempDir()
	app := fiber.New()
	RegisterWorkspaceState(app.Group("/api/workspace"), &Deps{DataRoot: tmp})

	// P2: the strategy-builder routes are gone, so they 404 and write nothing.
	for _, route := range []string{"/api/workspace/strategy-builder/execute-stocks", "/api/workspace/strategy-builder/custom-strategies"} {
		resp, err := app.Test(httptest.NewRequest(http.MethodPost, route, strings.NewReader(`[]`)))
		if err != nil {
			t.Fatalf("post %s: %v", route, err)
		}
		if resp.StatusCode != http.StatusNotFound {
			t.Fatalf("%s status=%d want 404", route, resp.StatusCode)
		}
	}
	if _, err := os.Stat(filepath.Join(tmp, "strategy-builder")); !os.IsNotExist(err) {
		t.Fatalf("strategy-builder state directory must not be created: %v", err)
	}

	backtesterReq := httptest.NewRequest(http.MethodPost, "/api/workspace/backtester/stocks", strings.NewReader(`{"entries":[{"code":"035720","name":"카카오"}]}`))
	backtesterReq.Header.Set(fiber.HeaderContentType, fiber.MIMEApplicationJSON)
	backtesterReq.Header.Set("X-User-Id", "alice")
	backtesterReq.Header.Set("X-Trade-Mode", "vps")
	if _, err := app.Test(backtesterReq); err != nil {
		t.Fatalf("post backtester stocks: %v", err)
	}

	backtesterPath := filepath.Join(tmp, "backtester", "state", "stocks", "alice", "prod.json")
	if _, err := os.Stat(backtesterPath); err != nil {
		t.Fatalf("expected backtester stocks file: %v", err)
	}

	getReq := httptest.NewRequest(http.MethodGet, "/api/workspace/backtester/stocks", nil)
	getReq.Header.Set("X-User-Id", "alice")
	getReq.Header.Set("X-Trade-Mode", "vps")
	getResp, err := app.Test(getReq)
	if err != nil {
		t.Fatalf("get backtester stocks: %v", err)
	}
	defer getResp.Body.Close()

	var payload struct {
		Data struct {
			Entries []struct {
				Code string `json:"code"`
			} `json:"entries"`
		} `json:"data"`
	}
	if err := json.NewDecoder(getResp.Body).Decode(&payload); err != nil {
		t.Fatalf("decode backtester stocks payload: %v", err)
	}
	if len(payload.Data.Entries) != 1 || payload.Data.Entries[0].Code != "035720" {
		t.Fatalf("unexpected backtester payload: %+v", payload)
	}
}
