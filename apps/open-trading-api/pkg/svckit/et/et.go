// Package et provides the shared market-zone resolver and America/New_York
// clock helpers. tzdata is embedded so loading ET never depends on host zoneinfo.
package et

import (
	"strings"
	"time"

	"github.com/fentanest/mytradingdesk/pkg/svckit/kst"

	// Embed the IANA database so Location() works even on minimal containers
	// without system tzdata or with ZONEINFO pointing at a missing directory.
	_ "time/tzdata"
)

// ZoneName is the canonical IANA name of the US Eastern time zone.
const ZoneName = "America/New_York"

var location = loadLocation()

func loadLocation() *time.Location {
	loc, err := time.LoadLocation(ZoneName)
	if err != nil {
		// Unreachable while time/tzdata is embedded; keep a deterministic
		// standard-time fallback rather than panicking at package init.
		return time.FixedZone("EST", -5*3600)
	}
	return loc
}

// Location returns the America/New_York location. It never consults host
// zoneinfo and never panics.
func Location() *time.Location { return location }

// Now returns the current instant in ET.
func Now() time.Time { return time.Now().In(location) }

// In converts t to ET.
func In(t time.Time) time.Time { return t.In(location) }

// DateYYYYMMDD formats t's ET calendar date as YYYYMMDD.
func DateYYYYMMDD(t time.Time) string { return In(t).Format("20060102") }

// DateISO formats t's ET calendar date as YYYY-MM-DD.
func DateISO(t time.Time) string { return In(t).Format("2006-01-02") }

// Parse parses value using layout in ET.
func Parse(layout, value string) (time.Time, error) {
	return time.ParseInLocation(layout, value, location)
}

// MarketLocation resolves the market zones used by gateway and feed timestamps.
func MarketLocation(zone string) *time.Location {
	trimmed := strings.TrimSpace(zone)
	switch trimmed {
	case "":
		return nil
	case "Asia/Seoul":
		return kst.Location()
	case "America/New_York":
		return location
	default:
		loc, err := time.LoadLocation(trimmed)
		if err != nil {
			return nil
		}
		return loc
	}
}
