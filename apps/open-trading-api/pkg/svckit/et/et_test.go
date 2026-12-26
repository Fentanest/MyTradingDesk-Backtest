package et

import (
	"testing"
	"time"

	"github.com/fentanest/mytradingdesk/pkg/svckit/kst"
)

func TestLocationContract(t *testing.T) {
	loc := Location()
	if loc == nil {
		t.Fatal("Location() returned nil")
	}
	if loc.String() != ZoneName || loc.String() != "America/New_York" {
		t.Fatalf("Location().String() = %q, want %q", loc.String(), ZoneName)
	}
	if ZoneName != "America/New_York" {
		t.Fatalf("ZoneName = %q, want America/New_York", ZoneName)
	}
}

func TestESTAndEDTOffsets(t *testing.T) {
	loc := Location()
	// 2026-01-15 is standard time (UTC-5); 2026-07-15 is daylight time (UTC-4).
	winter := time.Date(2026, 1, 15, 12, 0, 0, 0, time.UTC).In(loc)
	name, offset := winter.Zone()
	if name != "EST" || offset != -5*3600 {
		t.Fatalf("winter zone = %s/%d, want EST/-18000", name, offset)
	}
	if got := winter.Format("2006-01-02 15:04:05 MST"); got != "2026-01-15 07:00:00 EST" {
		t.Fatalf("winter wall clock = %q", got)
	}

	summer := time.Date(2026, 7, 15, 12, 0, 0, 0, time.UTC).In(loc)
	name, offset = summer.Zone()
	if name != "EDT" || offset != -4*3600 {
		t.Fatalf("summer zone = %s/%d, want EDT/-14400", name, offset)
	}
	if got := summer.Format("2006-01-02 15:04:05 MST"); got != "2026-07-15 08:00:00 EDT" {
		t.Fatalf("summer wall clock = %q", got)
	}
}

func TestDateBoundariesAcrossDST(t *testing.T) {
	cases := []struct {
		utc string
		ymd string
		iso string
	}{
		// EST is UTC-5, so ET midnight is 05:00 UTC.
		{"2026-01-16T04:59:59Z", "20260115", "2026-01-15"},
		{"2026-01-16T05:00:00Z", "20260116", "2026-01-16"},
		// EDT is UTC-4, so ET midnight is 04:00 UTC.
		{"2026-07-16T03:59:59Z", "20260715", "2026-07-15"},
		{"2026-07-16T04:00:00Z", "20260716", "2026-07-16"},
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
		t.Fatalf("In location = %v, want ET location", in.Location())
	}
	if !in.Equal(utc) {
		t.Fatalf("In changed the instant: %v vs %v", in, utc)
	}
	if in.Format(time.RFC3339) != "2026-01-15T10:00:00-05:00" {
		t.Fatalf("In = %s", in.Format(time.RFC3339))
	}

	now := Now()
	if now.Location() != Location() {
		t.Fatalf("Now location = %v, want ET location", now.Location())
	}
	if delta := time.Since(now); delta < -2*time.Second || delta > 2*time.Second {
		t.Fatalf("Now() differs from wall clock by %s", delta)
	}

	parsed, err := Parse("2006-01-02 15:04:05", "2026-01-15 10:00:00")
	if err != nil {
		t.Fatalf("Parse: %v", err)
	}
	if !parsed.Equal(utc) {
		t.Fatalf("Parse = %s, want %s", parsed.Format(time.RFC3339Nano), utc.Format(time.RFC3339Nano))
	}
	if parsed.Location() != Location() {
		t.Fatalf("Parse location = %v, want ET", parsed.Location())
	}
	if _, err := Parse("2006-01-02 15:04:05", "not-a-time"); err == nil {
		t.Fatal("Parse accepted invalid input")
	}

	// DST jump: 2026-03-08 02:30 does not exist; Go normalizes it but must stay
	// in the ET zone, and 2026-11-01 01:30 is unambiguous only with a zone.
	if _, err := Parse("2006-01-02 15:04:05", "2026-03-08 02:30:00"); err == nil {
		// Go accepts the gap by normalizing, so just ensure no host-TZ leak.
		parsedGap, _ := Parse("2006-01-02 15:04:05", "2026-03-08 02:30:00")
		if parsedGap.Location() != Location() {
			t.Fatalf("gap parse location = %v, want ET", parsedGap.Location())
		}
	}
}

func TestMarketLocation(t *testing.T) {
	cases := []struct {
		zone string
		want string
	}{
		{"Asia/Seoul", "KST"},
		{"America/New_York", "America/New_York"},
		{"UTC", "UTC"},
		{"Asia/Tokyo", "Asia/Tokyo"},
	}
	for _, tc := range cases {
		if got := MarketLocation(tc.zone); got == nil || got.String() != tc.want {
			t.Errorf("MarketLocation(%q) = %v, want %q", tc.zone, got, tc.want)
		}
	}
	if got := MarketLocation("not/a-zone"); got != nil {
		t.Errorf("MarketLocation(invalid) = %v, want nil", got)
	}
	for _, blank := range []string{"", "   ", "\t\n "} {
		if got := MarketLocation(blank); got != nil {
			t.Errorf("MarketLocation(%q) = %v, want nil", blank, got)
		}
	}
	if got := MarketLocation("  Asia/Seoul  "); got != kst.Location() {
		t.Errorf("MarketLocation(trimmed Seoul) = %v, want shared KST location", got)
	}
}
