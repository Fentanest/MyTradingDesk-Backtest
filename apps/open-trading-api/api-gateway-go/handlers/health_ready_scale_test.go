package handlers

import (
	"encoding/json"
	"path/filepath"
	"testing"
	"time"
)

// Readiness must judge from the validated generation's metadata: its response
// size and work stay bounded when the calendar history grows, and a second
// probe reuses the generation instead of walking every row again.
func TestHealthReadinessDoesNotScaleWithCalendarHistory(t *testing.T) {
	now := importF1Time("2026-12-31T06:00:00Z")
	build := func(entries int) (int, *MarketCalendarService) {
		root := t.TempDir()
		svc := NewMarketCalendarService(&Deps{DataRoot: root})
		b := importF1Bundle(t, svc, [][2]string{{"krx", "20261230"}}, now.Format(time.RFC3339Nano))
		imported := importF1Entry(t, b, "kr", "krx", "20261230", now)
		ledger := marketCalendarLedger{SchemaVersion: 3, WriterRevision: "b52-test", GeneratedAt: now.Format(time.RFC3339Nano), Entries: []marketCalendarLedgerEntry{imported}}
		start := time.Date(1985, 1, 1, 0, 0, 0, 0, time.UTC)
		for i := 0; i < entries; i++ {
			day := start.AddDate(0, 0, i).Format("20060102")
			ledger.Entries = append(ledger.Entries, marketCalendarLedgerEntry{
				Market: "us", Venue: "regular", Date: day, State: calendarConfirmedOpen, Source: "test",
				Proof: marketCalendarProof{ProofID: "legacy-" + day, Kind: "legacy"},
			})
		}
		importF1Write(t, filepath.Join(svc.root, "market-ledger.json"), oj(ledger))
		readiness := calendarReaderReadinessFor(&Deps{DataRoot: root, MarketCalendar: svc})
		raw, err := json.Marshal(readiness)
		if err != nil {
			t.Fatal(err)
		}
		g, err := svc.currentLedgerGeneration()
		if err != nil || g.importReadiness == nil {
			t.Fatalf("readiness generation missing: %v", err)
		}
		if g.importReadiness.rows != len(ledger.Entries) {
			t.Fatalf("rows=%d want=%d", g.importReadiness.rows, len(ledger.Entries))
		}
		snapshot := g.importReadiness
		_ = svc.importReadiness(now)
		again, _ := svc.currentLedgerGeneration()
		if again != g || again.importReadiness != snapshot {
			t.Fatal("readiness recomputed the generation metadata")
		}
		return len(raw), svc
	}

	const cap = 32 * 1024
	small, _ := build(250)
	large, _ := build(40000)
	if small > cap || large > cap {
		t.Fatalf("readiness response not bounded: one-year=%d forty-year=%d cap=%d", small, large, cap)
	}
	if large-small > 1024 {
		t.Fatalf("readiness grew with history: one-year=%d forty-year=%d", small, large)
	}
}
