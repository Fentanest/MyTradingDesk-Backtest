package symnorm

import (
	"errors"
	"strings"
	"testing"
)

type customMap map[string]any

func TestLSUpcodeForKISIndexCode(t *testing.T) {
	cases := map[string]string{
		"0001":   "001",
		" 1001 ": "301",
		"2001":   "101",
		"9999":   "",
	}
	for in, want := range cases {
		if got := LSUpcodeForKISIndexCode(in); got != want {
			t.Fatalf("LSUpcodeForKISIndexCode(%q) = %q, want %q", in, got, want)
		}
	}
}

func TestLSG3104ConfirmsSymbolAbsent(t *testing.T) {
	absent := map[string]any{
		"rsp_cd":        "00000",
		"rsp_msg":       "[g3104] 해당종목이 없습니다.",
		"g3104OutBlock": map[string]any{},
	}
	schemaErr := errors.New("ls response schema: expected g3104 OutBlock is missing")
	if !LSG3104ConfirmsSymbolAbsent(absent, schemaErr) {
		t.Fatalf("expected absent confirmation")
	}
	if LSG3104ConfirmsSymbolAbsent(absent, errors.New("other error")) {
		t.Fatalf("unexpected confirmation on unrelated error")
	}
	present := map[string]any{
		"rsp_cd":        "00000",
		"rsp_msg":       "[g3104] 해당종목이 없습니다.",
		"g3104OutBlock": map[string]any{"symbol": "AAPL"},
	}
	if LSG3104ConfirmsSymbolAbsent(present, nil) {
		t.Fatalf("unexpected confirmation when block is non-empty")
	}
}

func TestParseAndNormalizeLSOverseasSymbol(t *testing.T) {
	row := ParseLSOverseasSymbol(map[string]any{
		"symbol":   "spy",
		"exchcd":   "81",
		"exchname": "아멕스",
		"engname":  "SPDR S&P 500 ETF",
		"industry": "ETF",
	})
	if row.Symbol != "SPY" || row.Exchange != "AMS" || row.ExchangeName != "아멕스" || row.KeySymbol != "81SPY" {
		t.Fatalf("unexpected parsed row: %+v", row)
	}
	if LSOverseasRowGroup(row) != "1" {
		t.Fatalf("expected group 1, got %q", LSOverseasRowGroup(row))
	}

	m := NormalizeLSOverseasSymbol[customMap](row)
	if m["symbol"] != "SPY" || m["name"] != "SPDR S&P 500 ETF" || m["currency"] != "USD" || m["sector"] != "ETF" {
		t.Fatalf("unexpected normalized map: %#v", m)
	}
}

func TestLSOverseasExchangeAndSearchHelpers(t *testing.T) {
	if LSOverseasExchangeGroup("NASDAQ") != "2" || LSOverseasExchangeGroup("81") != "1" || LSOverseasExchangeGroup("all") != "0" {
		t.Fatalf("unexpected exchange group mapping")
	}
	if LSOverseasSearchVenue("nyse") != "NYS" || LSOverseasSearchVenue("amex") != "AMS" || LSOverseasSearchVenue("81") != "" {
		t.Fatalf("unexpected search venue mapping")
	}
	if got := LSOverseasProbeExchanges("2"); len(got) != 1 || got[0] != "82" {
		t.Fatalf("unexpected probe exchanges for 2: %v", got)
	}
	if got := LSOverseasProbeExchanges("0"); len(got) != 2 || got[0] != "82" || got[1] != "81" {
		t.Fatalf("unexpected probe exchanges for 0: %v", got)
	}
	if LSOverseasExchCDForInput("nas") != "82" || LSOverseasExchCDForInput("nys") != "81" {
		t.Fatalf("unexpected exchcd mapping")
	}
	if LSOverseasExchangeName("NAS") != "NASDAQ" || LSOverseasExchangeName("AMS") != "AMEX" || LSOverseasExchangeName("NYS") != "NYSE" {
		t.Fatalf("unexpected exchange display name")
	}
	if !LooksLikeLSOverseasTicker("BRK.B") || LooksLikeLSOverseasTicker("삼성전자") || LooksLikeLSOverseasTicker("") {
		t.Fatalf("unexpected ticker heuristic")
	}

	row := LSOverseasSymbol{
		KeySymbol:   "82AAPL",
		Symbol:      "AAPL",
		KoreanName:  "애플",
		EnglishName: "Apple Inc",
		Aliases:     []string{"Apple"},
	}
	if !LSOverseasContains(row, "apple") || LSOverseasContains(row, "tesla") {
		t.Fatalf("unexpected LSOverseasContains result")
	}
	if score := LSOverseasScore(row, "AAPL", "AAPL"); score < LSOverseasScoreExactSymbol {
		t.Fatalf("expected exact symbol score, got %d", score)
	}
}

func TestNormalizeSymbolsAndCountExchanges(t *testing.T) {
	norm := func(m string) string {
		switch strings.ToLower(strings.TrimSpace(m)) {
		case "kospi":
			return "kospi"
		case "kosdaq":
			return "kosdaq"
		default:
			return ""
		}
	}
	name := func(e string) string { return strings.ToUpper(e) }

	list := []DomesticSymbol{
		{Code: "005930", Name: "삼성전자", Market: "KOSPI"},
		{Code: "035720", Name: "카카오", Market: "KOSDAQ"},
		{Code: "000000", Name: "기타", Market: "KONEX"},
	}
	items := NormalizeSymbols[customMap](list, norm, name)
	if len(items) != 3 || items[0]["exchange"] != "kospi" || items[0]["exchange_name"] != "KOSPI" || items[2]["exchange"] != "" {
		t.Fatalf("unexpected normalized symbols: %#v", items)
	}
	kospi, kosdaq := CountExchanges(list, norm)
	if kospi != 1 || kosdaq != 1 {
		t.Fatalf("CountExchanges = (%d, %d), want (1, 1)", kospi, kosdaq)
	}
}
