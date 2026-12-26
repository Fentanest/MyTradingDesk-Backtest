package testkit

import (
	"testing"
	"time"

	"github.com/fentanest/mytradingdesk/pkg/svckit/et"
	"github.com/fentanest/mytradingdesk/pkg/svckit/kst"
)

// MustRFC3339 parses an RFC3339 timestamp or fails the test.
func MustRFC3339(t testing.TB, raw string) time.Time {
	t.Helper()
	at, err := time.Parse(time.RFC3339, raw)
	if err != nil {
		t.Fatal(err)
	}
	return at
}

// KST builds a fixed Korea Standard Time instant.
func KST(year int, month time.Month, day, hour, min, sec int) time.Time {
	return time.Date(year, month, day, hour, min, sec, 0, kst.Location())
}

// ET builds a fixed America/New_York instant. A nil t is accepted for
// package-local helpers that do not receive a *testing.T.
func ET(t testing.TB, year int, month time.Month, day, hour, min, sec int) time.Time {
	if t != nil {
		t.Helper()
	}
	return time.Date(year, month, day, hour, min, sec, 0, et.Location())
}
