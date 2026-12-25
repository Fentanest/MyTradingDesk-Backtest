// Package kst is the single fixed Korea Standard Time (UTC+9) clock source.
//
// KST has no daylight saving time, so a fixed zone is exact and avoids depending
// on host tzdata (`time.LoadLocation("Asia/Seoul")` can fail when zoneinfo is
// absent, which previously panicked at call time). All calendar/date math for the
// domestic market uses this zone explicitly instead of the container-local zone.
package kst

import (
	"strconv"
	"strings"
	"time"
)

const (
	// Name is the zone name attached to times produced by this package.
	Name = "KST"
	// OffsetSeconds is the fixed offset from UTC in seconds.
	OffsetSeconds = 9 * 3600
)

var location = time.FixedZone(Name, OffsetSeconds)

// Location returns the fixed UTC+9 location. It never consults tzdata and never
// panics.
func Location() *time.Location { return location }

// Now returns the current instant in KST.
func Now() time.Time { return time.Now().In(location) }

// In converts t to KST.
func In(t time.Time) time.Time { return t.In(location) }

// DateYYYYMMDD formats t's KST calendar date as YYYYMMDD.
func DateYYYYMMDD(t time.Time) string { return In(t).Format("20060102") }

// DateISO formats t's KST calendar date as YYYY-MM-DD.
func DateISO(t time.Time) string { return In(t).Format("2006-01-02") }

// Parse parses value using layout in KST.
func Parse(layout, value string) (time.Time, error) {
	return time.ParseInLocation(layout, value, location)
}

// ValidYYYYMMDD reports whether value is an exact, real calendar date in
// YYYYMMDD form.
func ValidYYYYMMDD(value string) bool {
	if len(value) != 8 {
		return false
	}
	if _, err := time.Parse("20060102", value); err != nil {
		return false
	}
	return true
}

// ParseHHMM parses a "HH:MM" string into hour/minute, reporting validity.
func ParseHHMM(s string) (int, int, bool) {
	parts := strings.SplitN(strings.TrimSpace(s), ":", 2)
	if len(parts) != 2 {
		return 0, 0, false
	}
	hh, err1 := strconv.Atoi(strings.TrimSpace(parts[0]))
	mm, err2 := strconv.Atoi(strings.TrimSpace(parts[1]))
	if err1 != nil || err2 != nil || hh < 0 || hh > 23 || mm < 0 || mm > 59 {
		return 0, 0, false
	}
	return hh, mm, true
}
