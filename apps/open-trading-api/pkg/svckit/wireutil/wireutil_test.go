package wireutil

import (
	"testing"
	"time"
)

func TestRFC3339NanoPtr(t *testing.T) {
	if got := RFC3339NanoPtr(time.Time{}); got != nil {
		t.Fatalf("zero time -> %v, want nil", *got)
	}
	at := time.Date(2026, 1, 2, 3, 4, 5, 123456789, time.FixedZone("KST", 9*3600))
	got := RFC3339NanoPtr(at)
	if got == nil || *got != "2026-01-01T18:04:05.123456789Z" {
		t.Fatalf("RFC3339NanoPtr = %v", got)
	}
}

func TestNonEmptyPtr(t *testing.T) {
	if got := NonEmptyPtr(""); got != nil {
		t.Fatalf("empty string -> %q, want nil", *got)
	}
	got := NonEmptyPtr("x")
	if got == nil || *got != "x" {
		t.Fatalf("NonEmptyPtr(x) = %v", got)
	}
	if StringValue(nil) != "" || StringValue(got) != "x" {
		t.Fatal("StringValue mismatch")
	}
}
