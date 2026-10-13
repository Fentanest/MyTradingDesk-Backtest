package marketdata

import (
	"context"
	"testing"
)

func TestN14EBoundedReaderReturnsOneTypedFailurePerRequestedCodeWhenUnavailable(t *testing.T) {
	results := (*Client)(nil).BatchCandlesBounded(context.Background(), []string{"AAPL", "MSFT"}, 10)
	if len(results) != 2 || results[0].Code != "AAPL" || results[0].Status != CandleBatchRedisError || results[1].Code != "MSFT" || results[1].Status != CandleBatchRedisError {
		t.Fatalf("results=%#v", results)
	}
}
