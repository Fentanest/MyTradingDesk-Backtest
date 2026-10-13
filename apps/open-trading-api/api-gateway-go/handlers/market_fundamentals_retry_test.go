package handlers

import (
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"sync/atomic"
	"testing"

	"github.com/gofiber/fiber/v2"
)

// cold fundamentals가 컨테이너 재생성 공백 한 번으로 영구 unavailable이 되지
// 않는지 고정한다. KIS 폴백이나 stale stamp 갱신은 이 회귀의 대안이 아니다.
func TestDomesticFundamentalsRetriesTransientCoreFailures(t *testing.T) {
	cacheKey := marketCacheKey("domestic-fundamentals-ls", "005930", "U")
	marketDataCache.mu.Lock()
	delete(marketDataCache.items, cacheKey)
	marketDataCache.mu.Unlock()
	t.Cleanup(func() {
		marketDataCache.mu.Lock()
		delete(marketDataCache.items, cacheKey)
		marketDataCache.mu.Unlock()
	})

	var calls atomic.Int32
	core := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.URL.Path != "/api/ls/domestic-fundamentals/005930" || r.URL.Query().Get("exchange") != "U" {
			t.Fatalf("unexpected request: %s", r.URL.String())
		}
		if calls.Add(1) < 3 {
			http.Error(w, `{"error":"coordinator refreshing"}`, http.StatusServiceUnavailable)
			return
		}
		_ = json.NewEncoder(w).Encode(map[string]any{
			"available": true,
			"fields":    map[string]any{"per": 12.34, "pbr": 1.23},
		})
	}))
	defer core.Close()

	app := fiber.New()
	app.Get("/", func(c *fiber.Ctx) error {
		payload, err := fetchDomesticFundamentalsLS(&Deps{RustEngine: core.URL}, c, "005930", "U")
		if err != nil {
			return err
		}
		return c.JSON(payload)
	})
	response, err := app.Test(httptest.NewRequest(http.MethodGet, "/", nil), 5_000)
	if err != nil {
		t.Fatal(err)
	}
	defer response.Body.Close()
	if response.StatusCode != http.StatusOK {
		t.Fatalf("status=%d", response.StatusCode)
	}
	if got := calls.Load(); got != 3 {
		t.Fatalf("fundamentals calls=%d, want 3", got)
	}
}
