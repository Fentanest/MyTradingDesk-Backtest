package symnorm

import "testing"

func TestValidators(t *testing.T) {
	if !ValidKRCode("005930") || ValidKRCode("00593") || ValidKRCode("0059300") || ValidKRCode("00-930") {
		t.Fatal("ValidKRCode mismatch")
	}
	if !ValidELWSymbol("57JBHH") || ValidELWSymbol("57jbhh") || ValidELWSymbol("57JBH") {
		t.Fatal("ValidELWSymbol mismatch")
	}
	if !ValidBondSecuritySymbol("KR2033022D33") || ValidBondSecuritySymbol("KR/2033") || ValidBondSecuritySymbol("KR2033022D331234567890") {
		t.Fatal("ValidBondSecuritySymbol mismatch")
	}
	if !ValidDomesticFOSymbol("101W09") || ValidDomesticFOSymbol("101W0") || ValidDomesticFOSymbol("101W0944000") {
		t.Fatal("ValidDomesticFOSymbol mismatch")
	}
}

func TestNormalizeDomesticStockCode(t *testing.T) {
	for _, tc := range []struct{ in, want string }{
		{"005930", "005930"},
		{" a5930 ", "005930"},
		{"A005930", "005930"},
		{"5930", "005930"},
		{"0005D0", "0005D0"},
		{"A0005D0", "0005D0"},
		{"00-050", ""},
		{"0059300", ""},
		{"", ""},
		{"Ａ5930", ""},
	} {
		if got := NormalizeDomesticStockCode(tc.in); got != tc.want {
			t.Errorf("NormalizeDomesticStockCode(%q) = %q, want %q", tc.in, got, tc.want)
		}
	}
}

func TestNormalizeStockCode(t *testing.T) {
	for _, tc := range []struct{ in, want string }{
		{"005930", "005930"},
		{"A005930", "005930"},
		{"5930", "005930"},
		{"1234567", ""},
		{"AMZN", "AMZN"},
		{"", ""},
		{"A", "A"},
	} {
		if got := NormalizeStockCode(tc.in); got != tc.want {
			t.Errorf("NormalizeStockCode(%q) = %q, want %q", tc.in, got, tc.want)
		}
	}
}

func TestNormalizeDomesticCode(t *testing.T) {
	for _, tc := range []struct{ in, want string }{
		{"005930", "005930"},
		{"A005930", "005930"},
		{" a005930 ", "005930"},
		{"5930", ""},
		{"0088M0", "0088M0"},
		{"0088m0", "0088M0"},
		{"F1234567", ""},
	} {
		if got := NormalizeDomesticCode(tc.in); got != tc.want {
			t.Errorf("NormalizeDomesticCode(%q) = %q, want %q", tc.in, got, tc.want)
		}
	}
}

func TestNormalizeDomesticOrderCode(t *testing.T) {
	if got := NormalizeDomesticOrderCode("q123456"); got != "Q123456" {
		t.Fatalf("NormalizeDomesticOrderCode q = %q", got)
	}
	if got := NormalizeDomesticOrderCode("A005930"); got != "005930" {
		t.Fatalf("NormalizeDomesticOrderCode A = %q", got)
	}
	if ValidDomesticOrderCode("kiwoom", "Q123456") || !ValidDomesticOrderCode("kis", "Q123456") || !ValidDomesticOrderCode("ls", "Q123456") {
		t.Fatal("ValidDomesticOrderCode mismatch")
	}
}

func TestNormalizeUSSymbol(t *testing.T) {
	if NormalizeUSSymbol(" brk.b ") != "BRK.B" || NormalizeUSSymbol("aapl") != "AAPL" || NormalizeUSSymbol("A-1") != "A-1" {
		t.Fatal("NormalizeUSSymbol mismatch")
	}
	if NormalizeUSSymbol("AB/CD") != "" || NormalizeUSSymbol("") != "" || NormalizeUSSymbol("1234567890123") != "" {
		t.Fatal("NormalizeUSSymbol should reject invalid input")
	}
	if NormalizeUSStopSymbol("ABCDEFGHIJKLMNOP") != "ABCDEFGHIJKLMNOP" || NormalizeUSStopSymbol("ABCDEFGHIJKLMNOPQ") != "" {
		t.Fatal("NormalizeUSStopSymbol length mismatch")
	}
}
