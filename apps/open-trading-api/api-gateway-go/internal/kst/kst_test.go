package kst

import (
	"testing"
	"time"
)

func TestLocationContract(t *testing.T) {
	if Name != "KST" {
		t.Fatalf("Name = %q, want KST", Name)
	}
	if OffsetSeconds != 9*3600 {
		t.Fatalf("OffsetSeconds = %d, want %d", OffsetSeconds, 9*3600)
	}
	loc := Location()
	if loc == nil {
		t.Fatal("Location() returned nil")
	}
	if loc.String() != "KST" {
		t.Fatalf("Location().String() = %q, want KST", loc.String())
	}
	// Winter and summer must both be fixed UTC+9 with no DST shift.
	for _, tc := range []struct {
		name string
		at   time.Time
	}{
		{"winter", time.Date(2026, 1, 15, 12, 0, 0, 0, time.UTC)},
		{"summer", time.Date(2026, 7, 15, 12, 0, 0, 0, time.UTC)},
	} {
		_, offset := tc.at.In(loc).Zone()
		if offset != 9*3600 {
			t.Fatalf("%s offset = %d, want %d", tc.name, offset, 9*3600)
		}
		if offset != OffsetSeconds {
			t.Fatalf("%s offset = %d, want OffsetSeconds %d", tc.name, offset, OffsetSeconds)
		}
	}
}

func TestDateBoundaries(t *testing.T) {
	cases := []struct {
		utc string
		ymd string
		iso string
	}{
		{"2026-01-15T14:59:59Z", "20260115", "2026-01-15"},
		{"2026-01-15T15:00:00Z", "20260116", "2026-01-16"},
		{"2026-07-15T14:59:59Z", "20260715", "2026-07-15"},
		{"2026-07-15T15:00:00Z", "20260716", "2026-07-16"},
	}
	for _, tc := range cases {
		parsed, err := time.Parse(time.RFC3339, tc.utc)
		if err != nil {
			t.Fatalf("parse %s: %v", tc.utc, err)
		}
		if got := DateYYYYMMDD(parsed); got != tc.ymd {
			t.Fatalf("DateYYYYMMDD(%s) = %q, want %q", tc.utc, got, tc.ymd)
		}
		if got := DateISO(parsed); got != tc.iso {
			t.Fatalf("DateISO(%s) = %q, want %q", tc.utc, got, tc.iso)
		}
	}
}

func TestInNowParse(t *testing.T) {
	utc := time.Date(2026, 1, 15, 15, 0, 0, 0, time.UTC)
	in := In(utc)
	if in.Location() != Location() {
		t.Fatalf("In location = %v, want KST location", in.Location())
	}
	if in.Format(time.RFC3339) != "2026-01-16T00:00:00+09:00" {
		t.Fatalf("In = %s", in.Format(time.RFC3339))
	}
	name, offset := in.Zone()
	if name != Name || offset != 9*3600 {
		t.Fatalf("In zone = %s/%d", name, offset)
	}

	now := Now()
	if now.Location() != Location() {
		t.Fatalf("Now location = %v, want KST location", now.Location())
	}
	if name, offset := now.Zone(); name != Name || offset != 9*3600 {
		t.Fatalf("Now zone = %s/%d", name, offset)
	}
	if delta := time.Since(now); delta < -2*time.Second || delta > 2*time.Second {
		t.Fatalf("Now() differs from wall clock by %s", delta)
	}

	parsed, err := Parse("2006-01-02 15:04:05", "2026-01-16 00:00:00")
	if err != nil {
		t.Fatalf("Parse: %v", err)
	}
	if !parsed.Equal(utc) {
		t.Fatalf("Parse = %s, want %s", parsed.Format(time.RFC3339Nano), utc.Format(time.RFC3339Nano))
	}
	if parsed.Location() != Location() {
		t.Fatalf("Parse location = %v, want KST", parsed.Location())
	}
	if _, err := Parse("2006-01-02 15:04:05", "not-a-time"); err == nil {
		t.Fatal("Parse accepted invalid input")
	}
}
