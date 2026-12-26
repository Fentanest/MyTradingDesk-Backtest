package kismetrics

import (
	"testing"
	"time"
)

func TestInferCategoryAndExtractRTCDAndLabel(t *testing.T) {
	cases := map[string]string{
		"/uapi/domestic-stock/v1/quotations/inquire-elw-price": "elw",
		"/uapi/domestic-stock/v1/quotations/inquire-price":     "domestic_stock",
		"/uapi/overseas-price/v1/quotations/price":             "overseas_stock",
		"/uapi/domestic-futureoption/v1/trading":               "domestic_futureoption",
		"/uapi/overseas-futureoption/v1/trading":               "overseas_futureoption",
		"/uapi/domestic-bond/v1/quotations":                    "domestic_bond",
		"/uapi/etfetn/v1/quotations":                           "etfetn",
		"/oauth2/tokenP":                                       "auth",
		"/other":                                               "unknown",
	}
	for path, want := range cases {
		if got := InferCategory(path); got != want {
			t.Fatalf("InferCategory(%q) = %q, want %q", path, got, want)
		}
	}

	if got := ExtractRTCD([]byte(`{"rt_cd":" 0 "}`)); got != "0" {
		t.Fatalf("ExtractRTCD valid = %q", got)
	}
	if got := ExtractRTCD([]byte("bad-json")); got != "" {
		t.Fatalf("ExtractRTCD invalid = %q", got)
	}
	if got := NormalizeMetricLabel("  ", "fallback"); got != "fallback" {
		t.Fatalf("NormalizeMetricLabel blank = %q", got)
	}
	if got := NormalizeMetricLabel(" prod ", "fallback"); got != "prod" {
		t.Fatalf("NormalizeMetricLabel trimmed = %q", got)
	}
}

func TestCoreObserveAndSortKeys(t *testing.T) {
	core := NewCore()
	core.ObserveCallLocked("manual", "prod", "get", "/uapi/domestic-stock/v1/quotations/inquire-price", "FHKST01010100", 200, "0", 120*time.Millisecond)
	core.ObserveCallLocked("manual", "prod", "get", "/uapi/domestic-stock/v1/quotations/inquire-price", "FHKST01010100", 200, "1", 300*time.Millisecond)
	core.ObserveFailureLocked("calendar", "prod", "get", "/uapi/overseas-price/v1/quotations/inquire-daily-chartprice", "FHKST03030100", "transport", 2*time.Second)

	if len(core.Requests) != 2 || len(core.Failures) != 2 || len(core.Durations) != 2 {
		t.Fatalf("unexpected counts: req=%d fail=%d dur=%d", len(core.Requests), len(core.Failures), len(core.Durations))
	}
	if core.LastObserved.IsZero() {
		t.Fatalf("expected LastObserved to be set")
	}

	sortedFailures := SortCounterKeys(core.Failures)
	if len(sortedFailures) != 2 || sortedFailures[0].Origin != "calendar" || sortedFailures[1].Origin != "manual" {
		t.Fatalf("unexpected sorted counter keys: %+v", sortedFailures)
	}
	sortedHist := SortHistogramKeys(core.Durations)
	if len(sortedHist) != 2 || sortedHist[0].Origin != "calendar" || sortedHist[1].Origin != "manual" {
		t.Fatalf("unexpected sorted histogram keys: %+v", sortedHist)
	}
}
