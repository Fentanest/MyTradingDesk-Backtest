// Package kst defines the fixed UTC+9 Korea Standard Time zone used by the
// gateway's domestic trading-day and broker timestamp contracts. It depends
// only on the standard library and never loads tzdata.
package kst

import "time"

const (
	Name          = "KST"
	OffsetSeconds = 9 * 3600
)

var location = time.FixedZone(Name, OffsetSeconds)

// Location returns the fixed UTC+9 KST location. It never panics.
func Location() *time.Location { return location }

// Now returns the current instant in KST.
func Now() time.Time { return time.Now().In(location) }

// In converts t into KST.
func In(t time.Time) time.Time { return t.In(location) }

// DateYYYYMMDD formats t as the KST calendar date (20060102).
func DateYYYYMMDD(t time.Time) string { return In(t).Format("20060102") }

// DateISO formats t as the KST calendar date (2006-01-02).
func DateISO(t time.Time) string { return In(t).Format("2006-01-02") }

// Parse parses value in KST using layout.
func Parse(layout, value string) (time.Time, error) {
	return time.ParseInLocation(layout, value, location)
}
