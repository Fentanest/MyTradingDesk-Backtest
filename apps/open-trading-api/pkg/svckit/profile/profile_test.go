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
