package handlers

import (
	"context"
	"encoding/json"
	"fmt"
	"net/http"
	"net/http/httptest"
	"os"
	"testing"
	"time"

	"github.com/gofiber/fiber/v2"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/marketdata"
	"github.com/redis/go-redis/v9"
)

// The bus has one series per symbol. After 15:30 KST its NXT rows must not
// overwrite a KRX or unified store axis, even when all three have that minute.
func TestN18AftermarketMinuteOverlayStaysOnFeedVenue(t *testing.T) {
	const redisURL = "redis://127.0.0.1:6416/15"
	if os.Getenv("REDIS_TEST_URL") != redisURL {
		t.Skip("N18 isolated Redis DB 15 required")
	}
	opt, err := redis.ParseURL(redisURL)
	if err != nil {
		t.Fatal(err)
	}
	rdb := redis.NewClient(opt)
	defer rdb.Close()
	ctx := context.Background()
	if err := rdb.Ping(ctx).Err(); err != nil {
		t.Fatal(err)
	}
	bus, err := marketdata.New(redisURL)
	if err != nil {
		t.Fatal(err)
	}
	defer bus.Close()
	const code = "999987"
	feedKey := "md:candle:" + code + ":1m"
	if n, err := rdb.Exists(ctx, feedKey).Result(); err != nil || n != 0 {
		t.Fatalf("test DB must have no N18 keys: count=%d err=%v", n, err)
	}
	defer rdb.Del(ctx, feedKey)
	feedAxisMu.Lock()
	priorVal, priorAt, priorOnce := feedAxisVal, feedAxisAt, feedAxisOnce
	feedAxisMu.Unlock()
	defer func() {
		feedAxisMu.Lock()
		feedAxisVal, feedAxisAt, feedAxisOnce = priorVal, priorAt, priorOnce
		feedAxisMu.Unlock()
	}()
	minute := func(h, m int) int64 {
		return time.Date(2026, 9, 14, h, m, 0, 0, time.FixedZone("KST", 9*3600)).Unix()
	}
	before, after := minute(15, 30), minute(16, 5)
	storeClose := map[string]float64{"krx": 101, "nxt": 201, "unified": 301}
	engine := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		venue := r.URL.Query().Get("venue")
		close, ok := storeClose[venue]
		if !ok || r.URL.Query().Get("include_today") != "1" {
			http.Error(w, "wrong axis/query", http.StatusBadRequest)
			return
		}
		_, _ = fmt.Fprintf(w, `{"candles":[{"ts":%d,"open":90,"high":100,"low":80,"close":90,"volume":1},{"ts":%d,"open":%.0f,"high":%.0f,"low":%.0f,"close":%.0f,"volume":2}]}`, before, after, close, close, close, close)
	}))
	defer engine.Close()
	app := fiber.New()
	app.Get("/minute/:code", marketMinuteCandles(&Deps{RustEngine: engine.URL, MarketData: bus}))

	for _, feedVenue := range []string{"nxt", "unified"} {
		if err := rdb.Del(ctx, feedKey).Err(); err != nil {
			t.Fatal(err)
		}
		wire, _ := json.Marshal(marketdata.MinuteBar{Ts: after, Open: 999, High: 999, Low: 999, Cls: 999, Vol: 7})
		if err := rdb.RPush(ctx, feedKey, wire).Err(); err != nil {
			t.Fatal(err)
		}
		feedAxisMu.Lock()
		feedAxisVal, feedAxisAt, feedAxisOnce = feedVenue, time.Now(), true
		feedAxisMu.Unlock()
		for _, tc := range []struct{ market, venue string }{{"J", "krx"}, {"NX", "nxt"}, {"UN", "unified"}} {
			response, err := app.Test(httptest.NewRequest(http.MethodGet, "/minute/"+code+"?market="+tc.market+"&period=1m", nil))
			if err != nil {
				t.Fatal(err)
			}
			var payload struct {
				Venue       string `json:"venue"`
				FeedVenue   string `json:"feed_venue"`
				FeedOverlay bool   `json:"feed_overlay"`
				Candles     []struct {
					Ts    int64   `json:"ts"`
					Close float64 `json:"c"`
				} `json:"candles"`
			}
			if err := json.NewDecoder(response.Body).Decode(&payload); err != nil {
				t.Fatal(err)
			}
			response.Body.Close()
			encoded, _ := json.Marshal(payload)
			wantOverlay := tc.venue == feedVenue
			wantClose := storeClose[tc.venue]
			if wantOverlay {
				wantClose = 999
			}
			if response.StatusCode != http.StatusOK || payload.Venue != tc.venue || payload.FeedVenue != feedVenue || payload.FeedOverlay != wantOverlay || len(payload.Candles) != 2 || payload.Candles[0].Ts != before || payload.Candles[1].Ts != after || payload.Candles[1].Close != wantClose {
				t.Fatalf("feed=%s requested=%s status=%d payload=%s", feedVenue, tc.venue, response.StatusCode, encoded)
			}
		}
	}
}
