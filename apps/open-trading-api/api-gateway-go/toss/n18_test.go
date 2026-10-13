package toss

import (
	"context"
	orderguard "github.com/fentanest/mytradingdesk/order-guard-go"
	"net/http"
	"net/http/httptest"
	"sync"
	"sync/atomic"
	"testing"
	"time"
)

type n18Clock struct {
	mu   sync.Mutex
	wall time.Time
	mono time.Duration
}

func (c *n18Clock) Wall() time.Time     { c.mu.Lock(); defer c.mu.Unlock(); return c.wall }
func (c *n18Clock) Mono() time.Duration { c.mu.Lock(); defer c.mu.Unlock(); return c.mono }
func (c *n18Clock) set(w time.Time)     { c.mu.Lock(); defer c.mu.Unlock(); c.wall = w }
func TestN18TossIdentityAdmissionAndFinalWait(t *testing.T) {
	blocked, _ := time.Parse(time.RFC3339, "2026-09-14T07:00:00Z")
	clock := &n18Clock{wall: blocked}
	var oauth, accounts, posts atomic.Int64
	var jump atomic.Bool
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		switch r.URL.Path {
		case "/oauth2/token":
			oauth.Add(1)
			w.Write([]byte(`{"access_token":"fixture-token","expires_in":3600}`))
		case "/api/v1/accounts":
			accounts.Add(1)
			if jump.Load() {
				clock.set(blocked)
			}
			w.Write([]byte(`{"result":[{"accountNo":"fixture-only","accountSeq":77,"accountType":"BROKERAGE"}]}`))
		case "/api/v1/stocks":
			w.Write([]byte(`{"result":[{"symbol":"AAPL","market":"NASDAQ","currency":"USD","status":"ACTIVE"},{"symbol":"005930","market":"KOSPI","currency":"KRW","status":"ACTIVE"}]}`))
		case "/api/v1/orders/original":
			w.Write([]byte(`{"result":{"orderId":"original","symbol":"AAPL","side":"BUY","currency":"USD"}}`))
		case "/api/v1/orders", "/api/v1/orders/original/modify", "/api/v1/orders/domestic/cancel":
			posts.Add(1)
			w.Write([]byte(`{"result":{"orderId":"fixture-order"}}`))
		default:
			t.Errorf("unexpected %s", r.URL.Path)
			w.WriteHeader(404)
		}
	}))
	defer server.Close()
	c := testClient(server.URL)
	c.OrderGuard = &orderguard.Gate{Policy: orderguard.DefaultPolicy(), Clock: clock}
	ctx := context.Background()
	body := map[string]any{"symbol": "005930", "market": "us", "exchange": "NAS", "quantity": "1"}
	if _, _, e := c.Call(ctx, "prod", "POST", "/api/v1/orders", body, true); e == nil {
		t.Fatal("domestic overseas spoof allowed")
	}
	if oauth.Load() != 0 || accounts.Load() != 0 || posts.Load() != 0 {
		t.Fatal("blocked admission had network")
	}
	if _, _, e := c.Call(ctx, "prod", "GET", "/api/v1/stocks?symbols=AAPL,005930", nil, false); e != nil {
		t.Fatal(e)
	}
	body = map[string]any{"symbol": "AAPL", "side": "BUY", "orderType": "LIMIT", "timeInForce": "DAY", "quantity": "1", "price": "100"}
	if _, _, e := c.Call(ctx, "prod", "POST", "/api/v1/orders", body, true); e != nil {
		t.Fatal(e)
	}
	if posts.Load() != 1 {
		t.Fatal("verified foreign did not reach transport")
	}
	if _, _, e := c.Call(ctx, "prod", "GET", "/api/v1/orders/original", nil, true); e != nil {
		t.Fatal(e)
	}
	// Existing account TTL uses real wall time: align the future fixture clock.
	c.mu.Lock()
	c.account.ExpiresAt = blocked.Add(time.Hour)
	c.mu.Unlock()
	if _, _, e := c.Call(ctx, "prod", "POST", "/api/v1/orders/original/modify", map[string]any{"orderType": "LIMIT", "price": "100"}, true); e != nil {
		t.Fatal(e)
	}
	if posts.Load() != 2 {
		t.Fatal("verified original did not reach transport")
	}
	if _, _, e := c.Call(ctx, "prod", "POST", "/api/v1/orders/domestic/cancel", map[string]any{}, true); e != nil {
		t.Fatal(e)
	}
	if posts.Load() != 3 {
		t.Fatal("cancel did not reach transport")
	}
	c.mu.Lock()
	c.account = cachedAccount{}
	c.mu.Unlock()
	clock.set(blocked.Add(-time.Second))
	jump.Store(true)
	body["symbol"] = "005930"
	if _, _, e := c.Call(ctx, "prod", "POST", "/api/v1/orders", body, true); e == nil {
		t.Fatal("account wait crossing 16:00 allowed")
	}
	if posts.Load() != 3 {
		t.Fatal("late mutation sent")
	}
	t.Logf("oauth=%d account=%d physical_mutations=%d; blocked admission 0 and foreign/revise/cancel positive controls", oauth.Load(), accounts.Load(), posts.Load())
}

func TestN18TossAmbiguousOfficialProductRevokesForeignProof(t *testing.T) {
	clock := &n18Clock{wall: time.Date(2026, 9, 14, 7, 0, 0, 0, time.UTC)}
	c := &Client{OrderGuard: &orderguard.Gate{Policy: orderguard.DefaultPolicy(), Clock: clock}}
	stock := func(m, currency string) any {
		return map[string]any{"symbol": "fixture", "market": m, "currency": currency, "status": "ACTIVE"}
	}
	c.n18Observe("prod", "/api/v1/stocks", "", []any{stock("NASDAQ", "USD")})
	body := map[string]any{"symbol": "fixture"}
	if err := c.CheckOrderAdmission("prod", "POST", "/api/v1/orders", body); err != nil {
		t.Fatal(err)
	}
	c.n18Observe("prod", "/api/v1/stocks", "", []any{stock("NASDAQ", "USD"), stock("KOSPI", "KRW"), stock("NASDAQ", "USD")})
	if err := c.CheckOrderAdmission("prod", "POST", "/api/v1/orders", body); err == nil {
		t.Fatal("ambiguous product reused as foreign")
	}
	c.n18Observe("prod", "/api/v1/stocks", "", []any{stock("NASDAQ", "USD")})
	c.n18Observe("prod", "/api/v1/stocks", "", []any{stock("NASDAQ", "KRW")})
	if err := c.CheckOrderAdmission("prod", "POST", "/api/v1/orders", body); err == nil {
		t.Fatal("invalid latest currency retained prior proof")
	}
}
