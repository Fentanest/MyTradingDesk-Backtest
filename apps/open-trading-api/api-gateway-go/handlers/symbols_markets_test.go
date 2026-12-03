package handlers

import (
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"strings"
	"testing"
	"time"

	"github.com/gofiber/fiber/v2"
)

func TestSymbolEndpointsShareMarketCatalog(t *testing.T) {
	root := t.TempDir()
	for market, content := range map[string]string{
		"kr": `[{"code":"005930","name":"삼성전자","market":"KOSPI"}]`,
		"us": `[{"symbol":"AAPL","name_ko":"애플","name_en":"Apple","exchange":"NAS"},{"symbol":"IBM","name_en":"IBM","exchange":"NYS"}]`,
	} {
		dir := filepath.Join(root, "shared", "catalog", market)
		if err := os.MkdirAll(dir, 0755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(filepath.Join(dir, "symbols.json"), []byte(content), 0644); err != nil {
			t.Fatal(err)
		}
	}
	app := fiber.New()
	RegisterSymbols(app.Group("/api/symbols"), &Deps{DataRoot: root})
	for _, tc := range []struct{ path, contains string }{
		{"/api/symbols/005930", `"exchange":"kospi"`},
		{"/api/symbols/AAPL?market=us", `"name":"애플"`},
		{"/api/symbols/search?market=us&q=Apple", `"exchange":"nasdaq"`},
		{"/api/symbols/search?market=us&q=IBM&exchange=nyse", `"name":"IBM"`},
		{"/api/symbols/status?market=us", `"total_count":2`},
		{"/api/symbols/status", `"kospi_count":1`},
	} {
		res, err := app.Test(httptest.NewRequest("GET", tc.path, nil))
		if err != nil {
			t.Fatal(err)
		}
		var body json.RawMessage
		if err := json.NewDecoder(res.Body).Decode(&body); err != nil {
			t.Fatal(err)
		}
		res.Body.Close()
		if res.StatusCode != 200 || !strings.Contains(string(body), tc.contains) {
			t.Fatalf("%s: %d %s", tc.path, res.StatusCode, body)
		}
	}
	for _, endpoint := range []string{"search?q=AAPL", "status", "AAPL"} {
		res, _ := app.Test(httptest.NewRequest("GET", "/api/symbols/"+endpoint+map[bool]string{true: "&", false: "?"}[strings.Contains(endpoint, "?")]+"market=other", nil))
		res.Body.Close()
		if res.StatusCode != 400 {
			t.Fatalf("invalid market: %s: %d", endpoint, res.StatusCode)
		}
	}
	res, _ := app.Test(httptest.NewRequest("GET", "/api/symbols/AAPL", nil))
	res.Body.Close()
	if res.StatusCode != 404 {
		t.Fatal("US detail leaked into default KR catalog")
	}
	if err := os.WriteFile(filepath.Join(root, "shared/catalog/us/symbols.json"), []byte("broken"), 0644); err != nil {
		t.Fatal(err)
	}
	res, _ = app.Test(httptest.NewRequest("GET", "/api/symbols/status?market=us", nil))
	res.Body.Close()
	if res.StatusCode != 500 {
		t.Fatal("corrupt catalog presented as valid status")
	}
}

func TestUSSymbolSeedDoesNotClaimCollectedMaster(t *testing.T) {
	app := fiber.New()
	RegisterSymbols(app.Group("/api/symbols"), &Deps{DataRoot: t.TempDir()})
	res, err := app.Test(httptest.NewRequest("GET", "/api/symbols/status?market=us", nil))
	if err != nil {
		t.Fatal(err)
	}
	defer res.Body.Close()
	var status struct {
		NeedsUpdate bool    `json:"needs_update"`
		UpdatedAt   *string `json:"updated_at"`
	}
	if err := json.NewDecoder(res.Body).Decode(&status); err != nil {
		t.Fatal(err)
	}
	if !status.NeedsUpdate || status.UpdatedAt != nil {
		t.Fatalf("seed masqueraded as master: %+v", status)
	}
}

func TestConfirmedEndDateForwardsMarketVenue(t *testing.T) {
	upstream := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.URL.Path != "/api/backtest/confirmed-end-date" || r.URL.Query().Get("market") != "us" || r.URL.Query().Get("venue") != "us" || r.URL.Query().Get("symbols") != "AAPL" {
			t.Errorf("lost coordinate: %s", r.URL)
		}
		w.Header().Set("Content-Type", "application/json")
		w.Write([]byte(`{"data":{"end_date":"2024-08-30"}}`))
	}))
	defer upstream.Close()
	app := fiber.New()
	RegisterBacktest(app.Group("/api/backtest"), &Deps{LeanBacktest: upstream.URL})
	res, err := app.Test(httptest.NewRequest("GET", "/api/backtest/confirmed-end-date?symbols=AAPL&interval=1d&market=us&venue=us", nil))
	if err != nil {
		t.Fatal(err)
	}
	res.Body.Close()
	if res.StatusCode != 200 {
		t.Fatalf("proxy status: %d", res.StatusCode)
	}
}

func TestSymbolSearchCatalogStateAndUnknownExchange(t *testing.T) {
	root := t.TempDir()
	app := fiber.New()
	RegisterSymbols(app.Group("/api/symbols"), &Deps{DataRoot: root})
	search := func(query string, partial, stale bool, timestamp, exchange string, total int) {
		t.Helper()
		res, err := app.Test(httptest.NewRequest(http.MethodGet, "/api/symbols/search?"+query, nil))
		if err != nil {
			t.Fatal(err)
		}
		defer res.Body.Close()
		var result struct {
			Partial   *bool                       `json:"partial"`
			Stale     *bool                       `json:"stale"`
			FetchedAt string                      `json:"master_fetched_at"`
			Items     []struct{ Exchange string } `json:"items"`
		}
		if err := json.NewDecoder(res.Body).Decode(&result); err != nil {
			t.Fatal(err)
		}
		if res.StatusCode != 200 || result.Partial == nil || *result.Partial != partial ||
			result.Stale == nil || *result.Stale != stale || result.FetchedAt != timestamp ||
			len(result.Items) != total || total > 0 && result.Items[0].Exchange != exchange {
			t.Fatalf("%s status=%d result=%+v", query, res.StatusCode, result)
		}
	}
	search("q=005930", true, false, "", "kospi", 1)
	search("q=207940", true, false, "", "kospi", 1)
	path := filepath.Join(root, "shared/catalog/kr/symbols.json")
	if err := os.MkdirAll(filepath.Dir(path), 0755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(path, []byte(`[{"code":"F1","name":"Fixture","market":"unknown"}]`), 0644); err != nil {
		t.Fatal(err)
	}
	info, err := os.Stat(path)
	if err != nil {
		t.Fatal(err)
	}
	timestamp := info.ModTime().UTC().Format(time.RFC3339)
	search("q=F1", false, false, timestamp, "", 1)
	search("q=F1&exchange=kospi", false, false, timestamp, "", 0)
	if err := os.Remove(path); err != nil {
		t.Fatal(err)
	}
	search("q=F1", false, true, timestamp, "", 1)
}
