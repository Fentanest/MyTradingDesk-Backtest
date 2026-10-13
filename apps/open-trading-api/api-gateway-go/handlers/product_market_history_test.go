package handlers

import (
	"context"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"strings"
	"testing"
)

func TestHistoricalProductMarketReaderUsesCanonicalStoreOnly(t *testing.T) {
	raw, err := os.ReadFile(filepath.Join("..", "..", "..", "..", "apps/open-trading-api/tests/fixtures/product-market-data/candle-store/derivative-kr.json"))
	if err != nil {
		t.Fatal(err)
	}
	var receivedPath string
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, request *http.Request) {
		receivedPath = request.URL.RequestURI()
		w.Header().Set("Content-Type", "application/json")
		_, _ = w.Write(raw)
	}))
	defer server.Close()

	reader := &historicalProductMarketReader{baseURL: server.URL, client: server.Client()}
	result, err := reader.Read(context.Background(), ProductMarketDataRequest{
		Broker: "ls", Product: "domestic_index_future", Operation: "chart_1d", Symbol: "A0169000", Limit: "100",
	})
	if err != nil {
		t.Fatal(err)
	}
	if !strings.HasPrefix(receivedPath, "/api/candles/history/derivative_kr/krx/A0169000?") ||
		!strings.Contains(receivedPath, "timeframe=D") || !strings.Contains(receivedPath, "limit=100") {
		t.Fatalf("historical reader path drifted: %s", receivedPath)
	}
	if result.Source.Transport != "candle_store" || result.Source.IngestionProvider != "ls" || result.Source.IngestionSelector != "t9943,t8465,t8466" {
		t.Fatalf("historical provenance is incomplete: %#v", result.Source)
	}
	if result.Payload.Chart == nil || result.Payload.Chart.Timezone != "UTC" || len(result.Payload.Chart.Points) != 2 || result.Payload.Chart.Points[0].Finality != "final" {
		t.Fatalf("historical chart normalization drifted: %#v", result.Payload.Chart)
	}
}

func TestHistoricalProductMarketReaderPreservesStoreMissWithoutFallback(t *testing.T) {
	requests := 0
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, _ *http.Request) {
		requests++
		w.WriteHeader(http.StatusServiceUnavailable)
		_, _ = w.Write([]byte(`{"code":"candle_store_miss","message":"canonical candle-store coverage is unavailable"}`))
	}))
	defer server.Close()
	reader := &historicalProductMarketReader{baseURL: server.URL, client: server.Client()}
	_, err := reader.Read(context.Background(), ProductMarketDataRequest{
		Broker: "kis", Product: "domestic_index_future", Operation: "chart_intraday", Symbol: "MISSING",
	})
	if err == nil || !strings.Contains(err.Error(), "canonical candle-store coverage is unavailable") || requests != 1 {
		t.Fatalf("store miss was not preserved: requests=%d err=%v", requests, err)
	}
}

func TestHistoricalProductTimeframeRejectsCrossOperationFallback(t *testing.T) {
	if _, err := historicalProductTimeframe("chart_1d", "1m"); err == nil {
		t.Fatal("chart_1d accepted intraday timeframe")
	}
	if _, err := historicalProductTimeframe("chart_intraday", "D"); err == nil {
		t.Fatal("chart_intraday accepted daily timeframe")
	}
}
