package handlers

// N2 regression sources are local N1 fixtures; this reader has no broker client.
import (
	"encoding/json"
	"os"
	"path/filepath"
	"testing"
	"time"
)

func TestN2RuleProjectionKeepsAxesIndependentAndShowsBasis(t *testing.T) {
	raw, err := os.ReadFile(filepath.Join(slotContractDir(), "fixtures/nxt-calendar/rule-projection-fixture.json"))
	if err != nil {
		t.Fatal(err)
	}
	var packet struct {
		Entries []marketCalendarLedgerEntry `json:"entries"`
	}
	if err = json.Unmarshal(raw, &packet); err != nil {
		t.Fatal(err)
	}
	service := &MarketCalendarService{root: t.TempDir()}
	writeCalendarAtomic(filepath.Join(service.root, "market-ledger.json"), marketCalendarLedger{SchemaVersion: 2, Entries: packet.Entries})
	now, _ := time.Parse(time.RFC3339, "2026-09-07T08:00:00+09:00")
	result := ProjectMarketSession(service, "kr", now)
	if result.CalendarState != "KnownOpen" || result.Basis != "rule_projected" || result.Venues["nxt"].Phase != "pre" || result.Venues["krx"].State != "Unknown" || result.ConfirmationScopeID != "kr:20260907" {
		t.Fatalf("%+v", result)
	}
	sunday, _ := time.Parse(time.RFC3339, "2026-09-06T10:00:00+09:00")
	result = ProjectMarketSession(service, "kr", sunday)
	if result.Venues["nxt"].State != "KnownClosed" || result.Venues["nxt"].Basis != "rule_projected" || result.ConfirmationScopeID != "" {
		t.Fatal(result)
	}
	outside, _ := time.Parse(time.RFC3339, "2027-01-04T10:00:00+09:00")
	if result := ProjectMarketSession(service, "kr", outside); result.CalendarState != "Unknown" || result.ConfirmationScopeID != "" {
		t.Fatal(result)
	}
}
func TestN2SpecialDayDoesNotRestoreSuppressedPremarketOrGuessOrderEntry(t *testing.T) {
	service := &MarketCalendarService{root: t.TempDir()}
	entries := boundaryFixtures(t)
	writeCalendarAtomic(filepath.Join(service.root, "market-ledger.json"), marketCalendarLedger{SchemaVersion: 2, Entries: entries})
	for _, tc := range []struct{ instant, phase string }{{"2026-01-02T08:00:00+09:00", "closed"}, {"2026-01-02T10:00:30+09:00", "main"}, {"2026-01-02T15:30:00+09:00", "closed"}, {"2026-01-02T15:40:00+09:00", "after"}} {
		now, _ := time.Parse(time.RFC3339, tc.instant)
		p := ProjectMarketSession(service, "kr", now)
		if p.Venues["nxt"].Phase != tc.phase || p.ConfirmationScopeID != "" {
			t.Fatalf("%s %+v", tc.instant, p)
		}
	}
}

func TestN18DomesticProjectionUsesLegacyAndEffectiveSchedules(t *testing.T) {
	service := n6Calendar{}
	cases := []struct {
		instant  string
		krxPhase string
		nxtPhase string
	}{
		{"2026-09-11T15:59:59+09:00", "post_offhours_close", "after"},
		{"2026-09-11T16:00:00+09:00", "post_offhours_single", "after"},
		{"2026-09-11T17:59:59+09:00", "post_offhours_single", "after"},
		{"2026-09-11T18:00:00+09:00", "closed", "after"},
		{"2026-09-11T19:59:59+09:00", "closed", "after"},
		{"2026-09-11T20:00:00+09:00", "closed", "closed"},
		{"2026-09-14T15:59:59+09:00", "post_offhours_close", "after"},
		{"2026-09-14T16:00:00+09:00", "krx_aftermarket", "after"},
		{"2026-09-14T17:59:59+09:00", "krx_aftermarket", "after"},
		{"2026-09-14T18:00:00+09:00", "krx_aftermarket", "after"},
		{"2026-09-14T19:59:59+09:00", "krx_aftermarket", "after"},
		{"2026-09-14T20:00:00+09:00", "closed", "closed"},
	}
	for _, tc := range cases {
		now, err := time.Parse(time.RFC3339, tc.instant)
		if err != nil {
			t.Fatal(err)
		}
		got := ProjectMarketSession(service, "kr", now)
		if got.Venues["krx"].Phase != tc.krxPhase || got.Venues["nxt"].Phase != tc.nxtPhase {
			t.Fatalf("%s krx=%s nxt=%s want krx=%s nxt=%s", tc.instant, got.Venues["krx"].Phase, got.Venues["nxt"].Phase, tc.krxPhase, tc.nxtPhase)
		}
	}
}

func TestN2UnverifiedUSClockBoundaryInvalidatesWithoutOpeningVenue(t *testing.T) {
	service := &MarketCalendarService{root: t.TempDir()}
	before, _ := time.Parse(time.RFC3339, "2026-09-07T03:59:59-04:00")
	a, b := ProjectMarketSession(service, "us", before), ProjectMarketSession(service, "us", before.Add(time.Second))
	if a.CalendarState != "Unknown" || b.CalendarState != "Unknown" || a.ConfirmationScopeID != "" || b.ConfirmationScopeID != "" {
		t.Fatal("clock granted calendar authority", a, b)
	}
	if a.Revision == b.Revision {
		t.Fatal("US route boundary retained stale preview revision")
	}
}
