package handlers

import (
	"testing"

	"github.com/koreainvestment/open-trading-api/api-gateway-go/marketdata"
)

func TestMinuteMetadataAggregatesFinalityAndCoverageIndependently(t *testing.T) {
	bars := []marketdata.MinuteBar{
		{Ts: 60, Open: 10, High: 11, Low: 9, Cls: 10, Vol: 1, CaptureCoverage: "complete", Finality: "final", Source: "ls_realtime_capture"},
		{Ts: 120, Open: 10, High: 12, Low: 10, Cls: 12, Vol: 2, CaptureCoverage: "partial", Finality: "forming", Source: "ls_realtime_capture"},
	}
	got := aggregateFeedBars(bars, 3)
	if len(got) != 1 {
		t.Fatalf("aggregated bars=%d, want 1", len(got))
	}
	if got[0].Finality != "forming" || got[0].CaptureCoverage != "partial" {
		t.Fatalf("independent metadata was collapsed: %+v", got[0])
	}
}

func TestPartialFeedBarUsesCompleteProviderCorrection(t *testing.T) {
	provider := minuteOutCandle{
		Ts: 60, O: 100, H: 110, L: 90, C: 105, V: 1_000,
		CaptureCoverage: "complete", Finality: "final", Source: "ls_t8452_exchgubun_U",
	}
	partial := minuteOutCandle{
		Ts: 60, O: 104, H: 108, L: 104, C: 108, V: 10,
		CaptureCoverage: "partial", Finality: "forming", Source: "ls_realtime_capture",
	}
	got := feedMinuteBarWithProviderCorrection(provider, partial, true)
	if got.O != provider.O || got.V != provider.V || got.Source != provider.Source {
		t.Fatalf("provider OHLCV/source was not retained: %+v", got)
	}
	if got.Finality != "forming" || got.CaptureCoverage != "complete" {
		t.Fatalf("correction metadata mismatch: %+v", got)
	}

	complete := partial
	complete.CaptureCoverage = "complete"
	got = feedMinuteBarWithProviderCorrection(provider, complete, true)
	if got.O != complete.O || got.V != complete.V || got.Source != complete.Source {
		t.Fatalf("complete live authority must remain freshest: %+v", got)
	}
}
