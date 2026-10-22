package kis

import (
	"strings"
	"testing"
	"time"
)

func TestMetricsCollectorRendersPrometheusText(t *testing.T) {
	t.Parallel()

	collector := newMetricsCollector()
	collector.observeCall(
		"market_data",
		"prod",
		"GET",
		"/uapi/domestic-stock/v1/quotations/inquire-price",
		"FHKST01010100",
		200,
		"0",
		120*time.Millisecond,
	)
	collector.observeFailure(
		"ingestion",
		"vps",
		"POST",
		"/uapi/overseas-stock/v1/quotations/fixture",
		"VTTS0308U",
		"transport",
		250*time.Millisecond,
	)

	rendered := collector.render()
	for _, expected := range []string{
		`open_trading_api_kis_requests_total{origin="market_data",mode="prod",method="GET",category="domestic_stock",tr_id="FHKST01010100",status_code="200",rt_cd="0"} 1`,
		`open_trading_api_kis_failures_total{origin="ingestion",mode="vps",method="POST",category="overseas_stock",tr_id="VTTS0308U",status_code="transport",rt_cd="unknown",failure="transport"} 1`,
		`open_trading_api_kis_request_duration_seconds_bucket{origin="market_data",mode="prod",method="GET",category="domestic_stock",tr_id="FHKST01010100",le="0.25"} 1`,
	} {
		if !strings.Contains(rendered, expected) {
			t.Fatalf("expected metrics output to contain %q\n%s", expected, rendered)
		}
	}
}

func TestExtractRTCDHandlesInvalidJSON(t *testing.T) {
	t.Parallel()

	if got := extractRTCD([]byte("not-json")); got != "" {
		t.Fatalf("expected empty rt_cd for invalid json, got %q", got)
	}
	if got := extractRTCD([]byte(`{"rt_cd":"1"}`)); got != "1" {
		t.Fatalf("expected rt_cd=1, got %q", got)
	}
}
