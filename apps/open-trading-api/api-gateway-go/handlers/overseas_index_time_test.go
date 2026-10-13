package handlers

// P4d regression: automatic overseas-index history is a candle-store consumer.
// A missing store response may fail, but it must never retry through t3518.

import (
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"sync/atomic"
	"testing"

	"github.com/gofiber/fiber/v2"
)

func TestMarketOverseasIndexSeriesUsesCanonicalStore(t *testing.T) {
	var calls atomic.Int32
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		calls.Add(1)
		if r.URL.Path != "/api/candles/history/index_us/us/SPI@SPX" ||
			r.URL.Query().Get("timeframe") != "15m" || r.URL.Query().Get("limit") != "50" {
			t.Errorf("unexpected store request: %s", r.URL.String())
			http.Error(w, "unexpected store request", http.StatusBadRequest)
			return
		}
		_ = json.NewEncoder(w).Encode(map[string]any{
			"source": "candle-store",
			"candles": []any{
				map[string]any{"ts": 1_787_616_000, "open": 6500, "high": 6520, "low": 6490, "close": 6510, "volume": 10},
			},
		})
	}))
	defer server.Close()

	cacheKey := marketCacheKey("overseas-index-store", "SPX", "15m", "50")
	marketDataCache.mu.Lock()
	delete(marketDataCache.items, cacheKey)
	marketDataCache.mu.Unlock()
	defer func() {
		marketDataCache.mu.Lock()
		delete(marketDataCache.items, cacheKey)
		marketDataCache.mu.Unlock()
	}()

	app := fiber.New()
	app.Get("/index/:code", marketOverseasIndexSeries(&Deps{RustEngine: server.URL}))
	response, err := app.Test(httptest.NewRequest(http.MethodGet, "/index/SPX?timeframe=15m&count=50", nil))
	if err != nil {
		t.Fatal(err)
	}
	defer response.Body.Close()
	if response.StatusCode != fiber.StatusOK {
		t.Fatalf("status=%d", response.StatusCode)
	}
	var body map[string]any
	if err := json.NewDecoder(response.Body).Decode(&body); err != nil {
		t.Fatal(err)
	}
	if body["source"] != "candle-store" || len(asArray(body["candles"])) != 1 {
		t.Fatalf("unexpected response: %#v", body)
	}
	if calls.Load() != 1 {
		t.Fatalf("store calls=%d, want 1", calls.Load())
	}
}

func TestMarketOverseasIndexSeriesStoreMissNeverRetriesBroker(t *testing.T) {
	var calls atomic.Int32
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, _ *http.Request) {
		calls.Add(1)
		w.Header().Set("Content-Type", "application/json")
		w.WriteHeader(http.StatusServiceUnavailable)
		_, _ = w.Write([]byte(`{"code":"candle_store_miss","message":"coverage unavailable"}`))
	}))
	defer server.Close()

	cacheKey := marketCacheKey("overseas-index-store", "SPX", "15m", "50")
	marketDataCache.mu.Lock()
	delete(marketDataCache.items, cacheKey)
	marketDataCache.mu.Unlock()

	app := fiber.New()
	app.Get("/index/:code", marketOverseasIndexSeries(&Deps{RustEngine: server.URL}))
	response, err := app.Test(httptest.NewRequest(http.MethodGet, "/index/SPX?timeframe=15m&count=50", nil))
	if err != nil {
		t.Fatal(err)
	}
	defer response.Body.Close()
	if response.StatusCode != fiber.StatusServiceUnavailable {
		t.Fatalf("status=%d, want %d", response.StatusCode, fiber.StatusServiceUnavailable)
	}
	var body map[string]any
	if err := json.NewDecoder(response.Body).Decode(&body); err != nil {
		t.Fatal(err)
	}
	if body["source"] != "candle-store" || body["unavailable"] != true {
		t.Fatalf("unexpected miss response: %#v", body)
	}
	if calls.Load() != 1 {
		t.Fatalf("upstream calls=%d, want one store read and no broker retry", calls.Load())
	}
}
