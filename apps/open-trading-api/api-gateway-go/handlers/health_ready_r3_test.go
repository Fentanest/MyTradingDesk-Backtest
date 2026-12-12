package handlers

import (
	"path/filepath"
	"strings"
	"testing"
	"time"
)

func r3Proof(kind string, verified bool, entry officialObject) marketCalendarProof {
	return marketCalendarProof{Kind: kind, ProofID: "p", Official: &officialEvidence{Generation: "gen", Entry: entry, verified: verified}}
}

// The generation facts must reproduce the old per-row readiness predicates at
// every call time, including after dates pass and the 7-day proof expires.
func TestImportReadinessMatchesLegacyPerRowPredicates(t *testing.T) {
	base := time.Date(2026, 11, 9, 0, 0, 0, 0, time.UTC)
	at := base.Format(time.RFC3339Nano)
	entries := []marketCalendarLedgerEntry{
		// D1: checked 2026-11-09, date 2026-12-30, outside checked+7d (A').
		{Market: "kr", Venue: "krx", Date: "20261230", State: calendarConfirmedClosed, Proof: r3Proof(calendarImport, true, officialObject{"last_valid_checked_at": at})},
		// Covered import date: becomes past-covered after its market midnight.
		{Market: "kr", Venue: "krx", Date: "20261110", State: calendarConfirmedClosed, Proof: r3Proof(calendarImport, true, officialObject{"last_valid_checked_at": at})},
		// D2: official-tagged non-import with unverified evidence.
		{Market: "us", Venue: "regular", Date: "20260102", State: calendarConfirmedOpen, Proof: marketCalendarProof{ProofID: "x", Kind: "official_schedule_v1", Official: &officialEvidence{Generation: "gen", Entry: officialObject{"proof": officialObject{"last_verified_at": "2025-01-01T00:00:00Z"}}, verified: false}}},
		// Official-tagged non-import with verified evidence.
		{Market: "us", Venue: "regular", Date: "20260103", State: calendarConfirmedOpen, Proof: marketCalendarProof{ProofID: "x", Kind: "official_schedule_v1", Official: &officialEvidence{Generation: "gen", Entry: officialObject{"proof": officialObject{"last_verified_at": "2025-01-01T00:00:00Z"}}, verified: true}}},
		// Frozen import proof is always admitted.
		{Market: "kr", Venue: "krx", Date: "20250102", State: calendarConfirmedClosed, Proof: r3Proof(calendarFrozen, true, officialObject{"last_valid_checked_at": at})},
		// Legacy rows: the old override used confirmed+proof_id only.
		{Market: "us", Venue: "regular", Date: "20250103", State: calendarConfirmedOpen, Proof: marketCalendarProof{ProofID: "legacy", Kind: "legacy"}},
		{Market: "us", Venue: "regular", Date: "20250104", State: calendarUnverified, Proof: marketCalendarProof{ProofID: "", Kind: "legacy"}},
	}
	svc := NewMarketCalendarService(&Deps{DataRoot: t.TempDir()})
	snap := svc.buildImportReadiness(&marketCalendarLedger{SchemaVersion: 3, WriterRevision: "r3", GeneratedAt: "r3", Entries: entries})
	times := []time.Time{base, base.Add(24 * time.Hour), base.Add(60 * 24 * time.Hour), base.Add(400 * 24 * time.Hour)}
	// Hourly grid through the 7-day/covered-midnight overlap window.
	for hour := 0; hour <= 20*24; hour++ {
		times = append(times, base.Add(time.Duration(hour)*time.Hour))
	}
	for _, when := range times {
		oldUnverified, oldWarnings := 0, 0
		for _, e := range entries {
			valid := officialAdmittedAt(e, when)
			if !importTagged(e) && !officialTagged(e) {
				valid = calendarConfirmed(e.State) && e.Proof.ProofID != ""
			}
			if !valid {
				oldUnverified++
			}
			if e.Proof.Kind == calendarImport && e.Proof.Official != nil {
				checked, err := time.Parse(time.RFC3339Nano, osText(e.Proof.Official.Entry["last_valid_checked_at"]))
				if err == nil && !importPastCovered(e.Market, e.Date, when, checked) && int64(when.Sub(checked).Seconds()) > 48*3600 {
					oldWarnings++
				}
			}
		}
		out := snap.output(when)
		if out["unverified"] != oldUnverified || out["warnings"] != oldWarnings {
			t.Fatalf("%s: new unverified=%v warnings=%v, old %d/%d", when, out["unverified"], out["warnings"], oldUnverified, oldWarnings)
		}
	}
	// Synthetic degraded case from the review: one truly unverified legacy row
	// plus one covered import row must stay degraded when the covered-midnight
	// and checked+7d windows overlap.
	small := []marketCalendarLedgerEntry{
		{Market: "kr", Venue: "krx", Date: "20261110", State: calendarConfirmedClosed, Proof: r3Proof(calendarImport, true, officialObject{"last_valid_checked_at": at})},
		{Market: "us", Venue: "regular", Date: "20250104", State: calendarUnverified, Proof: marketCalendarProof{ProofID: "", Kind: "legacy"}},
	}
	synthetic := svc.buildImportReadiness(&marketCalendarLedger{SchemaVersion: 3, WriterRevision: "r3", GeneratedAt: "r3", Entries: small}).output(time.Date(2026, 11, 12, 0, 0, 0, 0, time.UTC))
	if synthetic["unverified"] != 1 || synthetic["status"] != "degraded" {
		t.Fatalf("overlap window undercount: %s", oj(synthetic))
	}
}

func TestReadinessReportsMissingAndCorruptLedgerAsFailure(t *testing.T) {
	missingRoot := t.TempDir()
	missing := NewMarketCalendarService(&Deps{DataRoot: missingRoot})
	first := calendarReaderReadinessFor(&Deps{DataRoot: missingRoot, MarketCalendar: missing})
	second := calendarReaderReadinessFor(&Deps{DataRoot: missingRoot, MarketCalendar: missing})
	if first["status"] != "degraded" {
		t.Fatalf("failed calendar must report degraded: %v", first)
	}
	if first["calendar_generation"] != "failed" || oo(first["import_calendar"])["status"] != "input_unavailable" {
		t.Fatalf("missing ledger not reported: %v", first)
	}
	if oo(first["import_calendar"])["reason"] == "" || oo(second["import_calendar"])["reason"] != oo(first["import_calendar"])["reason"] {
		t.Fatalf("missing ledger reason changed: %v / %v", first["import_calendar"], second["import_calendar"])
	}

	corruptRoot := t.TempDir()
	corrupt := NewMarketCalendarService(&Deps{DataRoot: corruptRoot})
	importF1Write(t, filepath.Join(corrupt.root, "market-ledger.json"), []byte("{"))
	_ = calendarReaderReadinessFor(&Deps{DataRoot: corruptRoot, MarketCalendar: corrupt})
	deadline := time.Now().Add(10 * time.Second)
	for corrupt.failure.Load() == nil && time.Now().Before(deadline) {
		time.Sleep(10 * time.Millisecond)
	}
	if corrupt.failure.Load() == nil {
		t.Fatal("corrupt ledger did not record a failure")
	}
	failed := calendarReaderReadinessFor(&Deps{DataRoot: corruptRoot, MarketCalendar: corrupt})
	if failed["status"] != "degraded" {
		t.Fatalf("corrupt calendar must report degraded: %v", failed)
	}
	if failed["calendar_generation"] != "failed" || oo(failed["import_calendar"])["status"] != "input_unavailable" {
		t.Fatalf("corrupt ledger not reported: %v", failed)
	}
	if !strings.Contains(osText(oo(failed["import_calendar"])["reason"]), "unexpected end") &&
		!strings.Contains(osText(oo(failed["import_calendar"])["reason"]), "invalid") {
		t.Fatalf("corrupt reason is not the parse failure: %v", failed["import_calendar"])
	}
	builds := corrupt.buildCount.Load()
	_ = calendarReaderReadinessFor(&Deps{DataRoot: corruptRoot, MarketCalendar: corrupt})
	_ = calendarReaderReadinessFor(&Deps{DataRoot: corruptRoot, MarketCalendar: corrupt})
	if corrupt.buildCount.Load() != builds {
		t.Fatalf("corrupt ledger replayed again: %d -> %d", builds, corrupt.buildCount.Load())
	}

	// Fixing the input retries and recovers.
	valid := marketCalendarLedger{SchemaVersion: 3, WriterRevision: "r3", GeneratedAt: "r3", Entries: []marketCalendarLedgerEntry{{
		Market: "us", Venue: "regular", Date: "20250103", State: calendarConfirmedOpen, Proof: marketCalendarProof{ProofID: "legacy", Kind: "legacy"},
	}}}
	importF1Write(t, filepath.Join(corrupt.root, "market-ledger.json"), oj(valid))
	deadline = time.Now().Add(10 * time.Second)
	for time.Now().Before(deadline) {
		out := calendarReaderReadinessFor(&Deps{DataRoot: corruptRoot, MarketCalendar: corrupt})
		if out["calendar_generation"] == "ready" {
			return
		}
		time.Sleep(10 * time.Millisecond)
	}
	t.Fatal("fixed ledger did not recover")
}
