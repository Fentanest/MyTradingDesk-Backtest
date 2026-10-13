package handlers

import (
	"testing"
	"time"

	"github.com/koreainvestment/open-trading-api/api-gateway-go/marketdata"
)

func TestParseBatchQuoteMaxAge(t *testing.T) {
	if got := parseBatchQuoteMaxAge("10000"); got != 10*time.Second {
		t.Fatalf("max age = %s", got)
	}
	if got := parseBatchQuoteMaxAge("999999"); got != time.Minute {
		t.Fatalf("clamped max age = %s", got)
	}
	if got := parseBatchQuoteMaxAge("invalid"); got != 0 {
		t.Fatalf("invalid max age = %s", got)
	}
}

func TestBatchQuoteFreshEnoughUsesReceiveTimestamp(t *testing.T) {
	now := time.Date(2026, 8, 24, 12, 0, 0, 0, time.UTC)
	within := marketdata.Quote{RecvTs: now.Add(-10 * time.Second).UnixMilli()}
	stale := marketdata.Quote{RecvTs: now.Add(-10*time.Second - time.Millisecond).UnixMilli()}
	future := marketdata.Quote{RecvTs: now.Add(time.Millisecond).UnixMilli()}

	if !batchQuoteFreshEnough(within, now, 10*time.Second) {
		t.Fatal("10 second boundary must remain fresh")
	}
	if batchQuoteFreshEnough(stale, now, 10*time.Second) {
		t.Fatal("quote older than 10 seconds must be stale")
	}
	if batchQuoteFreshEnough(future, now, 10*time.Second) {
		t.Fatal("future receive timestamp must not be trusted")
	}
	if batchQuoteFreshEnough(marketdata.Quote{}, now, 10*time.Second) {
		t.Fatal("missing receive timestamp must fail closed")
	}
}

func TestLsBatchPriceRowPreservesReceiveTimestamp(t *testing.T) {
	quote := marketdata.Quote{Price: 70_000, RecvTs: 123456789}
	row := lsBatchPriceRow("005930", "J", quote, marketdata.Orderbook{})
	if row["recv_ts"] != int64(123456789) {
		t.Fatalf("recv_ts = %#v", row["recv_ts"])
	}
}
