package profile

import "testing"

func TestNormalize(t *testing.T) {
	for _, tc := range []struct {
		in, want string
	}{
		{"prod", "prod"},
		{" PROD ", "prod"},
		{"Paper", ""},
		{"vps", ""},
		{"", ""},
	} {
		if got := Normalize(tc.in); got != tc.want {
			t.Errorf("Normalize(%q) = %q, want %q", tc.in, got, tc.want)
		}
		mode, ok := NormalizeMode(tc.in)
		if mode != tc.want || ok != (tc.want != "") {
			t.Errorf("NormalizeMode(%q) = (%q, %v)", tc.in, mode, ok)
		}
	}
}

func TestHasLegacyTradeMode(t *testing.T) {
	for _, tc := range []struct {
		in   []string
		want bool
	}{
		{nil, false},
		{[]string{"", "  "}, false},
		{[]string{"prod", " PROD "}, false},
		{[]string{"prod", "paper"}, true},
		{[]string{"", "vps"}, true},
		{[]string{"mock"}, true},
	} {
		if got := HasLegacyTradeMode(tc.in...); got != tc.want {
			t.Fatalf("HasLegacyTradeMode(%q) = %v, want %v", tc.in, got, tc.want)
		}
	}
}

func TestExecutionProfile(t *testing.T) {
	for _, tc := range []struct {
		in, want string
	}{
		{"paper", "paper"},
		{" VPS ", "paper"},
		{"prod", "prod"},
		{"", "prod"},
		{"unknown", "prod"},
	} {
		if got := ExecutionProfile(tc.in); got != tc.want {
			t.Errorf("ExecutionProfile(%q) = %q, want %q", tc.in, got, tc.want)
		}
	}
}
