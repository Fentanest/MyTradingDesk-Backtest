package handlers

import (
	"context"
	"testing"
	"time"
)

func indexCalendarTestDeps(t *testing.T, rustEngine, previousDate string) (*Deps, func()) {
	t.Helper()
	service := NewMarketCalendarService(&Deps{DataRoot: t.TempDir()})
	entry := marketCalendarLedgerEntry{
		Market: "kr", Venue: "krx", Date: previousDate,
		State: calendarConfirmedOpen, Source: "kis:CTCA0903R/opnd_yn",
	}
	entry.Proof.ProofID = "fixture-proof"
	ledger := marketCalendarLedger{SchemaVersion: 1, Entries: []marketCalendarLedgerEntry{entry}}
	if err := writeCalendarAtomic(service.root+"/market-ledger.json", ledger); err != nil {
		t.Fatal(err)
	}
	return &Deps{RustEngine: rustEngine, MarketCalendar: service}, func() {}
}

func TestLatestConfirmedKRXTradingDayCoversHolidayAndSessionBoundaries(t *testing.T) {
	testCases := []struct {
		name string
		now  time.Time
		days []calendarDayEvidence
		want string
	}{
		{
			name: "holiday", now: time.Date(2026, 9, 3, 12, 0, 0, 0, kstZone),
			days: []calendarDayEvidence{{Date: "20260902", OpenYN: "Y"}, {Date: "20260903", OpenYN: "N"}}, want: "20260902",
		},
		{
			name: "pre_open", now: time.Date(2026, 9, 3, 8, 30, 0, 0, kstZone),
			days: []calendarDayEvidence{{Date: "20260902", OpenYN: "Y"}, {Date: "20260903", OpenYN: "Y"}}, want: "20260902",
		},
		{
			name: "during_market", now: time.Date(2026, 9, 3, 13, 0, 0, 0, kstZone),
			days: []calendarDayEvidence{{Date: "20260902", OpenYN: "Y"}, {Date: "20260903", OpenYN: "Y"}}, want: "20260902",
		},
		{
			name: "after_finality", now: time.Date(2026, 9, 3, 15, 40, 0, 0, kstZone),
			days: []calendarDayEvidence{{Date: "20260902", OpenYN: "Y"}, {Date: "20260903", OpenYN: "Y"}}, want: "20260903",
		},
	}
	for _, testCase := range testCases {
		t.Run(testCase.name, func(t *testing.T) {
			service := NewMarketCalendarService(&Deps{DataRoot: t.TempDir()})
			entries := make([]marketCalendarLedgerEntry, 0, len(testCase.days))
			for _, day := range testCase.days {
				state := calendarConfirmedClosed
				if day.OpenYN == "Y" {
					state = calendarConfirmedOpen
				}
				entry := marketCalendarLedgerEntry{
					Market: "kr", Venue: "krx", Date: day.Date,
					State: state, Source: "kis:CTCA0903R/opnd_yn",
				}
				entry.Proof.ProofID = "fixture-" + day.Date
				entries = append(entries, entry)
			}
			ledger := marketCalendarLedger{SchemaVersion: 1, Entries: entries}
			if err := writeCalendarAtomic(service.root+"/market-ledger.json", ledger); err != nil {
				t.Fatal(err)
			}
			boundary, err := latestConfirmedKRXTradingDay(
				context.Background(), &Deps{MarketCalendar: service}, testCase.now,
			)
			if err != nil {
				t.Fatal(err)
			}
			if boundary.Date != testCase.want {
				t.Fatalf("boundary=%s, want %s", boundary.Date, testCase.want)
			}
			if boundary.Source != "kis:CTCA0903R/opnd_yn" {
				t.Fatalf("calendar source=%q", boundary.Source)
			}
		})
	}
}

func TestLatestConfirmedKRXTradingDayFailsClosedWithoutCalendar(t *testing.T) {
	if _, err := latestConfirmedKRXTradingDay(context.Background(), &Deps{}, time.Now()); err == nil {
		t.Fatal("missing calendar must fail closed")
	}
}

func TestCompletionDateSeparatesDisplayCeilingFromCalendarRequirement(t *testing.T) {
	boundary := indexCalendarBoundary{Date: "20260902"}
	if got := completionDate("20260903", boundary); got != "20260902" {
		t.Fatalf("today display ceiling changed completeness to %s", got)
	}
	if got := completionDate("20260826", boundary); got != "20260826" {
		t.Fatalf("historical display ceiling completeness=%s", got)
	}
}
