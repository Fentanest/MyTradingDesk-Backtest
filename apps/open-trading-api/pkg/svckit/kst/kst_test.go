package kst

import (
	"testing"
	"time"
)

func TestLocationFixedKSTWithoutDST(t *testing.T) {
	loc := Location()
	if loc == nil {
		t.Fatal("Location() returned nil")
	}
	if loc.String() != "KST" {
		t.Fatalf("Location().String() = %q, want %q", loc.String(), "KST")
	}
	if Name != "KST" {
		t.Fatalf("Name = %q, want KST", Name)
	}
	if OffsetSeconds != 9*3600 {
		t.Fatalf("OffsetSeconds = %d, want 32400 (test must fail if the constant drifts)", OffsetSeconds)
	}
	winter := time.Date(2026, 1, 15, 12, 0, 0, 0, loc)
	_, winterOffset := winter.Zone()
	if winterOffset != 9*3600 {
		t.Fatalf("winter offset = %d, want 32400", winterOffset)
	}
	summer := time.Date(2026, 7, 15, 12, 0, 0, 0, loc)
	_, summerOffset := summer.Zone()
	if summerOffset != 9*3600 {
		t.Fatalf("summer offset = %d, want 32400 (KST has no DST)", summerOffset)
	}
	if winterOffset != summerOffset {
		t.Fatalf("offset changed across seasons: winter=%d summer=%d", winterOffset, summerOffset)
	}
}

func TestUTCBoundaryConversion(t *testing.T) {
	before := time.Date(2026, 1, 15, 14, 59, 59, 0, time.UTC)
	if got := DateYYYYMMDD(before); got != "20260115" {
		t.Fatalf("DateYYYYMMDD(14:59:59Z) = %q, want 20260115", got)
	}
	if got := DateISO(before); got != "2026-01-15" {
		t.Fatalf("DateISO(14:59:59Z) = %q, want 2026-01-15", got)
	}
	after := time.Date(2026, 1, 15, 15, 0, 0, 0, time.UTC)
	if got := DateYYYYMMDD(after); got != "20260116" {
		t.Fatalf("DateYYYYMMDD(15:00:00Z) = %q, want 20260116", got)
	}
	if got := DateISO(after); got != "2026-01-16" {
		t.Fatalf("DateISO(15:00:00Z) = %q, want 2026-01-16", got)
	}
	// The underlying instant must be unchanged by conversion.
	if !In(after).Equal(after) {
		t.Fatalf("In changed the instant: %v vs %v", In(after), after)
	}
	if _, offset := In(after).Zone(); offset != OffsetSeconds {
		t.Fatalf("In offset = %d, want %d", offset, OffsetSeconds)
	}
}

func TestNowAndParseUseFixedKST(t *testing.T) {
	now := Now()
	if _, offset := now.Zone(); offset != OffsetSeconds {
		t.Fatalf("Now offset = %d, want %d", offset, OffsetSeconds)
	}
	if now.Location().String() != "KST" {
		t.Fatalf("Now location = %q, want KST", now.Location().String())
	}

	parsed, err := Parse("2006-01-02 15:04:05", "2026-08-19 09:30:00")
	if err != nil {
		t.Fatalf("Parse: %v", err)
	}
	if got := parsed.Format(time.RFC3339); got != "2026-08-19T09:30:00+09:00" {
		t.Fatalf("Parse RFC3339 = %q, want 2026-08-19T09:30:00+09:00", got)
	}
	if _, offset := parsed.Zone(); offset != OffsetSeconds {
		t.Fatalf("Parse offset = %d, want %d", offset, OffsetSeconds)
	}
	if got := parsed.UTC().Format(time.RFC3339); got != "2026-08-19T00:30:00Z" {
		t.Fatalf("Parse UTC = %q, want 2026-08-19T00:30:00Z", got)
	}
	if _, err := Parse("2006-01-02", "not-a-date"); err == nil {
		t.Fatal("Parse accepted an invalid date")
	}
}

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

func TestValidYYYYMMDD(t *testing.T) {
	for _, tc := range []struct {
		in   string
		want bool
	}{
		{"20260101", true},
		{"20261231", true},
		{"20260229", false},
		{"20240229", true},
		{"2026111", false},
		{"2026-01-01", false},
		{"", false},
		{"abcdefgh", false},
	} {
		if got := ValidYYYYMMDD(tc.in); got != tc.want {
			t.Fatalf("ValidYYYYMMDD(%q) = %v, want %v", tc.in, got, tc.want)
		}
	}
}

func TestParseHHMM(t *testing.T) {
	cases := []struct {
		in     string
		hh, mm int
		ok     bool
	}{
		{"07:55", 7, 55, true},
		{"00:00", 0, 0, true},
		{"23:59", 23, 59, true},
		{" 9:05 ", 9, 5, true},
		{"24:00", 0, 0, false},
		{"07:60", 0, 0, false},
		{"7", 0, 0, false},
		{"", 0, 0, false},
		{"ab:cd", 0, 0, false},
	}
	for _, c := range cases {
		hh, mm, ok := ParseHHMM(c.in)
		if ok != c.ok || (ok && (hh != c.hh || mm != c.mm)) {
			t.Fatalf("ParseHHMM(%q) = (%d,%d,%v), want (%d,%d,%v)", c.in, hh, mm, ok, c.hh, c.mm, c.ok)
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
