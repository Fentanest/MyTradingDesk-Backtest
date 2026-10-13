package kiwoom

import (
	"context"
	orderguard "github.com/fentanest/mytradingdesk/order-guard-go"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/config"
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
}

func (c *n18Clock) Wall() time.Time     { c.mu.Lock(); defer c.mu.Unlock(); return c.wall }
func (c *n18Clock) Mono() time.Duration { return 0 }
func TestN18KiwoomPreAuthAndPostTokenBoundary(t *testing.T) {
	blocked, _ := time.Parse(time.RFC3339, "2026-09-14T07:00:00Z")
	clock := &n18Clock{wall: blocked}
	var oauth, posts atomic.Int64
	var jump atomic.Bool
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.URL.Path == "/oauth2/token" {
			oauth.Add(1)
			if jump.Load() {
				clock.mu.Lock()
				clock.wall = blocked
				clock.mu.Unlock()
			}
			w.Write([]byte(`{"token":"fixture-token","expires_dt":"20260915100000","return_code":0}`))
			return
		}
		posts.Add(1)
		w.Write([]byte(`{"return_code":0,"ord_no":"fixture-order"}`))
	}))
	defer server.Close()
	client := NewClient(&config.Config{KiwoomProdApp: "fixture", KiwoomProdSec: "fixture", KiwoomProdURL: server.URL})
	client.OrderGuard = &orderguard.Gate{Policy: orderguard.DefaultPolicy(), Clock: clock}
	ctx := context.Background()
	body := map[string]any{"stk_cd": "005930", "ord_qty": "1"}
	for _, tr := range []string{"kt10000", "kt10001", "kt10002"} {
		if _, _, e := client.Call(ctx, "prod", "/api/dostk/ordr", tr, body); e == nil {
			t.Fatal(tr)
		}
	}
	if oauth.Load() != 0 || posts.Load() != 0 {
		t.Fatal("blocked high level called OAuth")
	}
	if _, _, e := client.Call(ctx, "prod", "/api/dostk/ordr", "kt10003", body); e != nil {
		t.Fatal(e)
	}
	if _, _, e := client.Call(ctx, "prod", "/api/us/ordr", "ust20000", body); e != nil {
		t.Fatal(e)
	}
	if posts.Load() != 2 {
		t.Fatal("cancel/foreign missing")
	}
	client.invalidateToken("prod")
	clock.mu.Lock()
	clock.wall = blocked.Add(-time.Second)
	clock.mu.Unlock()
	jump.Store(true)
	if _, _, e := client.Call(ctx, "prod", "/api/dostk/ordr", "kt10000", body); e == nil {
		t.Fatal("token wait crossed boundary")
	}
	if posts.Load() != 2 {
		t.Fatal("late mutation sent")
	}
	t.Logf("oauth=%d physical_mutations=%d; late request hash/token completed but mutation=0", oauth.Load(), posts.Load())
}
