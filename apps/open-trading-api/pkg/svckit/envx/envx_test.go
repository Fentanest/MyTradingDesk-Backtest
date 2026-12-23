package envx

import (
	"testing"
	"time"
)

func TestDefault(t *testing.T) {
	const key = "SVCKIT_TEST_DEFAULT"
	t.Setenv(key, "")
	if got := Default(key, "fallback"); got != "fallback" {
		t.Fatalf("empty = %q, want fallback", got)
	}
	t.Setenv(key, "  spaced  ")
	if got := Default(key, "fallback"); got != "  spaced  " {
		t.Fatalf("spaced = %q, want untrimmed value", got)
	}
	t.Setenv(key, "value")
	if got := Default(key, "fallback"); got != "value" {
		t.Fatalf("value = %q, want value", got)
	}
}

func TestTrimmedDefault(t *testing.T) {
	const key = "SVCKIT_TEST_TRIMMED_DEFAULT"
	t.Setenv(key, "   ")
	if got := TrimmedDefault(key, "fallback"); got != "fallback" {
		t.Fatalf("whitespace = %q, want fallback", got)
	}
	t.Setenv(key, "  trimmed  ")
	if got := TrimmedDefault(key, "fallback"); got != "trimmed" {
		t.Fatalf("spaced = %q, want trimmed", got)
	}
	t.Setenv(key, "value")
	if got := TrimmedDefault(key, "fallback"); got != "value" {
		t.Fatalf("value = %q, want value", got)
	}
}

func TestInt(t *testing.T) {
	const key = "SVCKIT_TEST_INT"
	for _, tc := range []struct {
		name string
		val  string
		want int
	}{
		{"empty", "", 7},
		{"whitespace", "   ", 7},
		{"valid", "42", 42},
		{"padded valid", "  42  ", 42},
		{"zero", "0", 0},
		{"negative", "-3", -3},
		{"invalid", "abc", 7},
		{"float", "1.5", 7},
	} {
		t.Run(tc.name, func(t *testing.T) {
			t.Setenv(key, tc.val)
			if got := Int(key, 7); got != tc.want {
				t.Fatalf("Int(%q) = %d, want %d", tc.val, got, tc.want)
			}
		})
	}
}

func TestBool(t *testing.T) {
	const key = "SVCKIT_TEST_BOOL"
	for _, tc := range []struct {
		name string
		val  string
		def  bool
		want bool
	}{
		{"empty default true", "", true, true},
		{"empty default false", "", false, false},
		{"whitespace default true", "  ", true, true},
		{"one", "1", false, true},
		{"true", "true", false, true},
		{"uppercase true", " TRUE ", false, true},
		{"yes", "yes", false, true},
		{"on", "On", false, true},
		{"zero", "0", true, false},
		{"false", "false", true, false},
		{"no", "no", true, false},
		{"off", "off", true, false},
		{"garbage fails closed", "maybe", true, false},
		{"two fails closed", "2", true, false},
	} {
		t.Run(tc.name, func(t *testing.T) {
			t.Setenv(key, tc.val)
			if got := Bool(key, tc.def); got != tc.want {
				t.Fatalf("Bool(%q, %v) = %v, want %v", tc.val, tc.def, got, tc.want)
			}
		})
	}
}

func TestParseDurationMS(t *testing.T) {
	for _, tc := range []struct {
		name string
		raw  string
		want time.Duration
		ok   bool
	}{
		{"empty", "", 0, false},
		{"whitespace", "   ", 0, false},
		{"zero", "0", 0, false},
		{"negative", "-10", 0, false},
		{"invalid", "abc", 0, false},
		{"float", "1.5", 0, false},
		{"valid", "300", 300 * time.Millisecond, true},
		{"padded valid", " 1500 ", 1500 * time.Millisecond, true},
	} {
		t.Run(tc.name, func(t *testing.T) {
			got, ok := ParseDurationMS(tc.raw)
			if ok != tc.ok || got != tc.want {
				t.Fatalf("ParseDurationMS(%q) = (%v, %v), want (%v, %v)", tc.raw, got, ok, tc.want, tc.ok)
			}
		})
	}
}

func TestDurationMS(t *testing.T) {
	const key = "SVCKIT_TEST_DURATION_MS"
	fallback := 2 * time.Second
	t.Setenv(key, "")
	if got := DurationMS(key, fallback); got != fallback {
		t.Fatalf("empty = %v, want %v", got, fallback)
	}
	t.Setenv(key, "250")
	if got := DurationMS(key, fallback); got != 250*time.Millisecond {
		t.Fatalf("valid = %v, want 250ms", got)
	}
	t.Setenv(key, "0")
	if got := DurationMS(key, fallback); got != fallback {
		t.Fatalf("zero = %v, want %v", got, fallback)
	}
	t.Setenv(key, "bogus")
	if got := DurationMS(key, fallback); got != fallback {
		t.Fatalf("invalid = %v, want %v", got, fallback)
	}
}
