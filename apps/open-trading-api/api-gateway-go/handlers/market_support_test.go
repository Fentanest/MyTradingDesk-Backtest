package handlers

import (
	"reflect"
	"testing"
)

func TestNormalizeStockCode(t *testing.T) {
	tests := []struct {
		name  string
		input string
		want  string
	}{
		{name: "domestic six digits", input: "005930", want: "005930"},
		{name: "domestic prefixed six digits", input: "A005930", want: "005930"},
		{name: "domestic short digits", input: "5930", want: "005930"},
		{name: "domestic prefixed short digits", input: "A5930", want: "005930"},
		{name: "domestic lowercase prefix and whitespace", input: " a5930 ", want: "005930"},
		{name: "domestic seven digits", input: "1234567", want: ""},
		{name: "domestic prefixed seven digits", input: "A1234567", want: ""},
		{name: "amazon", input: "AMZN", want: "AMZN"},
		{name: "apple", input: "AAPL", want: "AAPL"},
		{name: "amd", input: "AMD", want: "AMD"},
		{name: "broadcom", input: "AVGO", want: "AVGO"},
		{name: "adobe", input: "ADBE", want: "ADBE"},
		{name: "airbnb", input: "ABNB", want: "ABNB"},
		{name: "cloudflare", input: "NET", want: "NET"},
		{name: "microsoft", input: "MSFT", want: "MSFT"},
		{name: "lowercase ticker", input: "amzn", want: "AMZN"},
		{name: "ticker with whitespace", input: " AMZN ", want: "AMZN"},
		{name: "empty", input: "", want: ""},
		{name: "whitespace only", input: " \t\n", want: ""},
		{name: "single A", input: "A", want: "A"},
		{name: "only As", input: "AAAA", want: "AAAA"},
	}

	for _, test := range tests {
		t.Run(test.name, func(t *testing.T) {
			if got := normalizeStockCode(test.input); got != test.want {
				t.Fatalf("normalizeStockCode(%q) = %q, want %q", test.input, got, test.want)
			}
		})
	}
}

func TestParseBatchStockCodesNormalizesLeadingZeros(t *testing.T) {
	got := parseBatchStockCodes("003720,A3720,005930, 5930 ")
	want := []string{"003720", "005930"}
	if !reflect.DeepEqual(got, want) {
		t.Fatalf("parseBatchStockCodes() = %#v, want %#v", got, want)
	}
}

func TestParseRealtimeCodesPreservesOverseasTickers(t *testing.T) {
	got := parseRealtimeCodes("AAPL,TSLA,NAS:NVDA,82MSFT,A005930,005930, 5930 ")
	want := []string{"AAPL", "TSLA", "NVDA", "MSFT", "005930"}
	if !reflect.DeepEqual(got, want) {
		t.Fatalf("parseRealtimeCodes() = %#v, want %#v", got, want)
	}
}

func TestNormalizeTrendSymbolPadsLeadingZeros(t *testing.T) {
	if got := normalizeTrendSymbol("domestic", "A3720"); got != "A003720" {
		t.Fatalf("normalizeTrendSymbol() = %q, want %q", got, "A003720")
	}
}
