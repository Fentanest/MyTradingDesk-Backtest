package handlers

import (
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"testing"

	"github.com/gofiber/fiber/v2"
)

func TestMarketInvestorDailyTrendUsesT1665AndPreservesBasisDate(t *testing.T) {
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.URL.Path != "/api/ls/investor-trend" ||
			r.URL.Query().Get("market") != "kospi" ||
			r.URL.Query().Get("period") != "D" ||
			r.URL.Query().Get("exchange") != "K" {
			t.Errorf("unexpected LS request: %s", r.URL.String())
			http.Error(w, "unexpected LS request", http.StatusBadRequest)
			return
		}
		_ = json.NewEncoder(w).Encode(map[string]any{
			"source": "ls",
			"tr":     "t1665",
			"rows": []any{
				map[string]any{"date": "20260821", "amount": map[string]any{"individual": -100}},
				map[string]any{"date": "20260824", "amount": map[string]any{"individual": 200}},
			},
		})
	}))
	defer server.Close()

	cacheKey := marketCacheKey("investor-daily-trend", "kospi", "K")
	marketDataCache.mu.Lock()
	delete(marketDataCache.items, cacheKey)
	marketDataCache.mu.Unlock()
	defer func() {
		marketDataCache.mu.Lock()
		delete(marketDataCache.items, cacheKey)
		marketDataCache.mu.Unlock()
	}()

	app := fiber.New()
	app.Get("/trend", marketInvestorDailyTrend(&Deps{RustEngine: server.URL}))
	response, err := app.Test(httptest.NewRequest(http.MethodGet, "/trend?market=kospi&exchange=K", nil))
	if err != nil {
		t.Fatal(err)
	}
	defer response.Body.Close()
	var body map[string]any
	if err := json.NewDecoder(response.Body).Decode(&body); err != nil {
		t.Fatal(err)
	}
	data := asMap(body["data"])
	if data == nil || asString(data["tr"]) != "t1665" {
		t.Fatalf("expected t1665 payload, got %#v", body)
	}
	rows := asArray(data["rows"])
	if len(rows) != 2 || asString(asMap(rows[1])["date"]) != "20260824" {
		t.Fatalf("actual LS basis date was not preserved: %#v", rows)
	}
}
