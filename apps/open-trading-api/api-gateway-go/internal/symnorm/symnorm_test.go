package symnorm

import "testing"

func TestExchangeNormalization(t *testing.T) {
	for in, want := range map[string]string{
		"nasdaq": "nasdaq", "NASD": "nasdaq", "nys": "nyse", "amex": "amex",
		"kosdaq": "kosdaq", "KOSPI": "kospi", "": "", "bogus": "",
	} {
		if got := NormalizeExchange(in); got != want {
			t.Errorf("NormalizeExchange(%q) = %q, want %q", in, got, want)
		}
	}
	if ExchangeName("nasdaq") != "NASDAQ" {
		t.Fatal("ExchangeName mismatch")
	}
	if code, ok := ParseOverseasNatcode(""); !ok || code != "US" {
		t.Fatalf("ParseOverseasNatcode empty = %q %v", code, ok)
	}
	if code, ok := ParseOverseasNatcode(" jp "); ok || code != "JP" {
		t.Fatalf("ParseOverseasNatcode jp = %q %v", code, ok)
	}
}
