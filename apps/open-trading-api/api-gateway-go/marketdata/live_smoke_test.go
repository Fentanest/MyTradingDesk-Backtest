package marketdata

import (
	"context"
	"os"
	"testing"
	"time"
)

// TestLiveBusSmoke is an env-gated smoke test against the real Redis bus.
// Run: MD_SMOKE_REDIS=redis://localhost:6379 go test ./marketdata -run TestLiveBusSmoke -v
func TestLiveBusSmoke(t *testing.T) {
	url := os.Getenv("MD_SMOKE_REDIS")
	if url == "" {
		t.Skip("MD_SMOKE_REDIS unset")
	}
	client, err := New(url)
	if err != nil || client == nil {
		t.Fatalf("client: %v", err)
	}
	ctx, cancel := context.WithTimeout(context.Background(), 10*time.Second)
	defer cancel()

	quotes, err := client.BatchLast(ctx, []string{"005930"})
	if err != nil {
		t.Fatalf("BatchLast: %v", err)
	}
	q := quotes["005930"]
	t.Logf("last: present=%v price=%.0f change=%.0f pct=%.2f open=%.0f high=%.0f low=%.0f vol=%.0f session=%s feed=%s",
		q.Present, q.Price, q.Change, q.ChangePct, q.Open, q.High, q.Low, q.AccVolume, q.Session, q.FeedMode)
	if !q.Present || q.Price <= 0 {
		t.Fatalf("no usable md:last snapshot")
	}

	books, err := client.BatchOrderbook(ctx, []string{"005930"})
	if err != nil {
		t.Fatalf("BatchOrderbook: %v", err)
	}
	b := books["005930"]
	t.Logf("book: present=%v ask1=%.0f bid1=%.0f totalAsk=%d totalBid=%d hotime=%s",
		b.Present, b.AskPrices[0], b.BidPrices[0], b.TotalAskVolume, b.TotalBidVolume, b.Hotime)
	if !b.Present || b.AskPrices[0] <= 0 {
		t.Fatalf("no usable md:orderbook snapshot")
	}

	stream, cleanup := client.OrderbookStream(ctx, []string{"005930"})
	defer cleanup()
	select {
	case ob := <-stream:
		t.Logf("obtick: code=%s ask1=%.0f bid1=%.0f hotime=%s", ob.Code, ob.AskPrices[0], ob.BidPrices[0], ob.Hotime)
		if ob.Code != "005930" || ob.AskPrices[0] <= 0 {
			t.Fatalf("obtick parse failed: %+v", ob)
		}
	case <-ctx.Done():
		t.Fatalf("no obtick frame within timeout (feed idle?)")
	}
}
