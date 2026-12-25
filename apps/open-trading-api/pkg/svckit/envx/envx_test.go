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

func TestTrimHelpers(t *testing.T) {
	const key = "SVCKIT_TEST_TRIM"
	t.Setenv(key, "  MixedCase  ")
	if got := Trimmed(key); got != "MixedCase" {
		t.Fatalf("Trimmed = %q, want MixedCase", got)
	}
	if got := TrimmedLower(key); got != "mixedcase" {
		t.Fatalf("TrimmedLower = %q, want mixedcase", got)
	}
}

func TestIntPositive(t *testing.T) {
	const key = "SVCKIT_TEST_INT_POSITIVE"
	for _, tc := range []struct {
		val  string
		want int
	}{
		{"", 180}, {"   ", 180}, {"0", 180}, {"-5", 180}, {"abc", 180},
		{"1.5", 180}, {"42", 42}, {"  30  ", 30},
	} {
		t.Setenv(key, tc.val)
		if got := IntPositive(key, 180); got != tc.want {
			t.Fatalf("IntPositive(%q) = %d, want %d", tc.val, got, tc.want)
		}
	}
}

func TestIntBounded(t *testing.T) {
	const key = "SVCKIT_TEST_INT_BOUNDED"
	for _, tc := range []struct {
		val   string
		want  int
		valid bool
	}{
		{"", 5, true}, {"   ", 5, true}, {"5", 5, true}, {"  7  ", 7, true},
		{"1", 1, true}, {"10", 10, true}, {"0", 0, false}, {"11", 0, false},
		{"abc", 0, false},
	} {
		t.Setenv(key, tc.val)
		got, ok := IntBounded(key, 5, 1, 10)
		if ok != tc.valid || got != tc.want {
			t.Fatalf("IntBounded(%q) = (%d, %v), want (%d, %v)", tc.val, got, ok, tc.want, tc.valid)
		}
	}
}

func TestBoolHelperContracts(t *testing.T) {
	const key = "SVCKIT_TEST_BOOL_HELPER"
	trueOnly := map[string]bool{
		"true": true, " TRUE ": true, "": false, "1": false, "yes": false, "on": false, "false": false,
	}
	for val, want := range trueOnly {
		t.Setenv(key, val)
		if got := BoolTrueOnly(key); got != want {
			t.Fatalf("BoolTrueOnly(%q) = %v, want %v", val, got, want)
		}
	}

	strict := map[string]bool{
		"true": true, " true ": false, "TRUE": false, "": false, "1": false,
	}
	for val, want := range strict {
		t.Setenv(key, val)
		if got := BoolStrictTrue(key); got != want {
			t.Fatalf("BoolStrictTrue(%q) = %v, want %v", val, got, want)
		}
	}

	onDefault := map[string]bool{
		"": true, "   ": true, "on": true, " ON ": true, "off": false, "1": false, "true": false,
	}
	for val, want := range onDefault {
		t.Setenv(key, val)
		if got := BoolOnDefaultTrue(key); got != want {
			t.Fatalf("BoolOnDefaultTrue(%q) = %v, want %v", val, got, want)
		}
	}

	defaultTrue := map[string]bool{
		"": true, "   ": true, "1": true, "true": true, "on": true, "maybe": true,
		"0": false, "false": false, " FALSE ": false, "no": false, "off": false,
	}
	for val, want := range defaultTrue {
		t.Setenv(key, val)
		if got := BoolDefaultTrue(key); got != want {
			t.Fatalf("BoolDefaultTrue(%q) = %v, want %v", val, got, want)
		}
	}

	notFalse := map[string]bool{
		"": true, "  ": true, "true": true, "0": true, "no": true, "off": true,
		"false": false, " FALSE ": false,
	}
	for val, want := range notFalse {
		t.Setenv(key, val)
		if got := BoolNotFalse(key); got != want {
			t.Fatalf("BoolNotFalse(%q) = %v, want %v", val, got, want)
		}
	}
}

func TestFloatBounded(t *testing.T) {
	const key = "SVCKIT_TEST_FLOAT_BOUNDED"
	t.Setenv(key, "")
	if got, err := FloatBounded(key, 10, 20); err != nil || got != 10 {
		t.Fatalf("empty = (%v, %v), want (10, nil)", got, err)
	}
	t.Setenv(key, "12.5")
	if got, err := FloatBounded(key, 10, 20); err != nil || got != 12.5 {
		t.Fatalf("valid = (%v, %v), want (12.5, nil)", got, err)
	}
	// Parsing preserves the historical no-trim contract.
	for _, invalid := range []string{" 12 ", "0", "-1", "21", "NaN", "Inf", "abc"} {
		t.Setenv(key, invalid)
		if got, err := FloatBounded(key, 10, 20); err == nil || got != 0 {
			t.Fatalf("FloatBounded(%q) = (%v, %v), want (0, error)", invalid, got, err)
		}
	}
}
