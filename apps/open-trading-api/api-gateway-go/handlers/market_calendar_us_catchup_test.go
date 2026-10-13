package handlers

import (
	"bytes"
	"context"
	"encoding/json"
	"os"
	"path/filepath"
	"strings"
	"testing"
	"time"

	"github.com/koreainvestment/open-trading-api/api-gateway-go/config"
	lsbroker "github.com/koreainvestment/open-trading-api/api-gateway-go/ls"
)

// Existing retry-only scenarios start with evidence for the other weekdays.
// Missing-first-attempt behavior is exercised separately below.
func seedUSCalendarOtherWeekdays(t *testing.T, s *MarketCalendarService, now time.Time, targets ...string) {
	t.Helper()
	settled, _ := time.Parse("20060102", usCalendarSettledDate(now))
	for offset := 0; offset < usRequeryLookbackDays; offset++ {
		day := settled.AddDate(0, 0, -offset)
		date := day.Format("20060102")
		target := false
		for _, keep := range targets {
			target = target || date == keep
		}
		if !target && day.Weekday() != time.Saturday && day.Weekday() != time.Sunday {
			seedUSRecord(t, s, "ls-us", date, "positive", now.Add(-24*time.Hour))
		}
	}
}

func TestP8USCalendarCatchupWithoutOrderAccount(t *testing.T) {
	f := newUSCalendarFixture(t, cal0eAlways("zero"), cal0eAlways("positive"))
	s := f.service
	// Only synthetic coordinator configuration; no LS order account or keys.
	s.deps.LS = lsbroker.NewClient(&config.Config{})
	if s.deps.LS.Available("prod") || !s.usProviderAvailable("ls-us") {
		t.Fatal("calendar must use query transport while order availability remains false")
	}
	first := cal0eET(t, 2026, 10, 13, 20, 13)
	for _, date := range []string{"20260930", "20261001", "20261002"} {
		seedUSRecord(t, s, "ls-us", date, "positive", first.Add(-24*time.Hour))
	}
	dates := []string{"20261005", "20261006", "20261007", "20261008", "20261009", "20261012", "20261013"}
	for cycle := 0; cycle < 4; cycle++ {
		if cycle == 1 {
			s = NewMarketCalendarService(s.deps)
			f.service = s
		}
		_, before := f.totals()
		err := s.CollectDue(context.Background(), first.Add(time.Duration(cycle)*30*time.Minute))
		if err == nil || err.Error() != "Finnhub holiday unavailable: credential" {
			t.Fatalf("unexpected collection error: %v", err)
		}
		kis, after := f.totals()
		want := []int{3, 2, 2, 0}[cycle] // settled first attempt + two catch-up dates
		if kis != 0 || after-before != want {
			t.Fatalf("cycle %d: KIS=%d LS delta=%d want %d", cycle, kis, after-before, want)
		}
	}
	files := map[string]string{}
	for _, date := range dates {
		kis, calls := f.counts(date)
		record, err := s.readRecord("ls-us", date)
		if err != nil || kis != 0 || calls != 1 || f.state(date) != calendarConfirmedOpen {
			t.Fatalf("date %s: KIS=%d LS=%d record=%v", date, kis, calls, err)
		}
		if record.Request["sdate"] != date || record.Request["edate"] != date || !record.SchemaOK || !record.Completed || record.ExactPositiveRows != 1 {
			t.Fatalf("invalid exact-date proof: %+v", record)
		}
		state, err := s.usProviderAttemptState("ls-us", date)
		if err != nil || state.used != 1 || !state.original {
			t.Fatalf("first-attempt state %s: %+v %v", date, state, err)
		}
		for path, body := range snapshotUSDate(t, s, date) {
			files[path] = body
		}
		raw := f.read(filepath.Join(s.deps.DataRoot, record.RawResponseRef))
		if calendarHash(raw) != record.ResponseHash {
			t.Fatal("raw response hash mismatch")
		}
		files[record.RawResponseRef] = string(raw)
	}
	for _, date := range []string{"20260929", "20261003", "20261004", "20261010", "20261011", "20261014"} {
		if _, err := os.Stat(s.attemptPath("ls-us", date)); !os.IsNotExist(err) {
			t.Fatalf("ineligible date %s was attempted: %v", date, err)
		}
	}
	fixture := map[string]any{"dates": dates, "files": files}
	encoded, err := json.MarshalIndent(fixture, "", "  ")
	if err != nil {
		t.Fatal(err)
	}
	encoded = append(encoded, '\n')
	path := filepath.Join("..", "..", "contracts", "fixtures", "market-calendar", "p8-us-calendar-catchup.json")
	if os.Getenv("P8_US_CAL_WRITE_FIXTURE") == "1" {
		if err := os.WriteFile(path, encoded, 0o644); err != nil {
			t.Fatal(err)
		}
	}
	if !bytes.Equal(f.read(path), encoded) {
		t.Fatal("gateway catch-up writer differs from shared core fixture")
	}
}

func TestP8USCalendarUnavailableReportsSkipWithoutClaim(t *testing.T) {
	f := newUSCalendarFixture(t, cal0eAlways("zero"), cal0eAlways("positive"))
	t.Setenv("LS_COORDINATOR_URL", "")
	f.service.deps.LS = lsbroker.NewClient(&config.Config{})
	err := f.service.CollectDue(context.Background(), cal0eET(t, 2026, 10, 13, 20, 13))
	if err == nil || !strings.Contains(sanitizeCalendarError(err), "US calendar skipped provider=ls-us date=20261013: coordinator query transport unavailable") {
		t.Fatalf("missing skip reason: %v", err)
	}
	if _, err := os.Stat(f.service.attemptPath("ls-us", "20261013")); !os.IsNotExist(err) {
		t.Fatalf("unavailable transport claimed a date: %v", err)
	}
	if kis, ls := f.totals(); kis != 0 || ls != 0 {
		t.Fatalf("unavailable transport sent requests: %d/%d", kis, ls)
	}
}
