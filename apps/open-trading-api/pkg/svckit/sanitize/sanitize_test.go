package sanitize

import (
	"errors"
	"strings"
	"testing"
)

func TestTrendPathSegment(t *testing.T) {
	for _, in := range []string{".", "..", " .. ", "a/../b", `a\..\b`, "...", "x\x00y"} {
		got := TrendPathSegment(in)
		if got == "" || got == "." || got == ".." || strings.ContainsAny(got, "/\\\x00") || strings.Contains(got, "..") {
			t.Fatalf("TrendPathSegment(%q) = %q", in, got)
		}
	}
	if TrendPathSegment("..") != "default" || TrendPathSegment(".") != "default" || TrendPathSegment("   ") != "default" {
		t.Fatal("dot/empty segments must map to default")
	}
	if got := TrendPathSegment("a/b"); got != "a_b" {
		t.Fatalf("slashes not replaced: %q", got)
	}
	if got := TrendPathSegment("x\x00y"); got != "xy" {
		t.Fatalf("control character not removed: %q", got)
	}
}

func TestCalendarError(t *testing.T) {
	if CalendarError(nil) != "" {
		t.Fatal("nil error must produce empty string")
	}
	if got := CalendarError(errors.New("bearer token value")); got != "" {
		t.Fatalf("sensitive prefix not cut: %q", got)
	}
	long := strings.Repeat("오류", 150)
	got := CalendarError(errors.New(long))
	if len([]rune(got)) != 240 {
		t.Fatalf("rune length = %d, want 240", len([]rune(got)))
	}
	if got := CalendarError(errors.New("  a\n b  ")); got != "a b" {
		t.Fatalf("whitespace normalization = %q", got)
	}
	for _, tc := range []struct {
		in   string
		want string
	}{
		{"prefix İ Authorization: secret-token", "prefix İ "},
		{"İİİ Bearer top-secret", "İİİ "},
	} {
		if got := CalendarError(errors.New(tc.in)); got != tc.want {
			t.Fatalf("CalendarError(%q) = %q, want %q", tc.in, got, tc.want)
		}
	}
}

func TestResultClassAndSafeIdentifier(t *testing.T) {
	if ResultClass("  Success ") != "success" || ResultClass("bad value!") != "validation_failure" || ResultClass("") != "validation_failure" {
		t.Fatal("ResultClass mismatch")
	}
	if SafeIdentifier(" abc ") != "abc" || SafeIdentifier("bad value") != "" || SafeIdentifier(strings.Repeat("a", 129)) != "" {
		t.Fatal("SafeIdentifier mismatch")
	}
}

func TestTimestamp(t *testing.T) {
	if got := Timestamp(" 2026-01-02T03:04:05.5+09:00 "); got != "2026-01-01T18:04:05.5Z" {
		t.Fatalf("Timestamp = %q", got)
	}
	if Timestamp("not-a-time") != "" || Timestamp("") != "" {
		t.Fatal("invalid timestamp accepted")
	}
}
