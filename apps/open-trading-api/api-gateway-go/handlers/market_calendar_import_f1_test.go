package handlers

import (
	"fmt"
	"os"
	"path/filepath"
	"sort"
	"testing"
	"time"
)

func importF1Time(s string) time.Time { at, _ := time.Parse(time.RFC3339, s); return at }
func importF1Write(t *testing.T, path string, raw []byte) {
	t.Helper()
	if err := os.MkdirAll(filepath.Dir(path), 0755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(path, raw, 0644); err != nil {
		t.Fatal(err)
	}
}
func importF1Bundle(t *testing.T, s *MarketCalendarService, coords [][2]string, checked string) *importBundle {
	t.Helper()
	rows := map[int][]any{}
	scopes := []any{}
	seen := map[string]bool{}
	for _, c := range coords {
		y, _ := time.Parse("20060102", c[1])
		rows[y.Year()] = append(rows[y.Year()], officialObject{"venue": c[0], "date": c[1], "status": "closed", "sessions": []any{}})
		key := c[0] + c[1][:4]
		if !seen[key] {
			scopes = append(scopes, officialObject{"venue": c[0], "year": y.Year(), "included": true, "validity": "valid", "last_checked_at": checked})
			seen[key] = true
		}
	}
	files := []any{}
	inventory := officialObject{}
	data := map[string][]byte{}
	years := []int{}
	for year := range rows {
		years = append(years, year)
	}
	sort.Ints(years)
	for _, year := range years {
		name := fmt.Sprintf("calendar-%d.json", year)
		raw := oj(rows[year])
		data[name] = raw
		inventory[name] = calendarHash(raw)
		files = append(files, officialObject{"path": name, "year": year, "sha256": calendarHash(raw)})
	}
	m := officialObject{"schema_version": 1, "generation_id": checked, "files": files, "scopes": scopes}
	mr := oj(m)
	id := calendarHash(mr)
	for name, raw := range data {
		importF1Write(t, filepath.Join(s.root, "import/bundles", id, name), raw)
	}
	importF1Write(t, filepath.Join(s.root, "import/bundles", id, "manifest.json"), mr)
	state := officialObject{"current": officialObject{"bundle": id, "generation_id": checked, "downloaded_at": checked, "files": inventory}}
	importF1Write(t, filepath.Join(s.root, "import/state.json"), oj(state))
	b, err := s.importBundle()
	if err != nil {
		t.Fatal(err)
	}
	return b
}
func importF1Entry(t *testing.T, b *importBundle, market, venue, day string, now time.Time) marketCalendarLedgerEntry {
	t.Helper()
	r, at, err := b.projection(market, venue, day, now)
	if err != nil {
		t.Fatal(err)
	}
	e, err := importEntry(officialObject{"kind": calendarImport, "projection": r, "last_valid_checked_at": at.Format(time.RFC3339Nano)}, osText(oo(b.state["current"])["bundle"]))
	if err != nil {
		t.Fatal(err)
	}
	return e
}
func TestImportF1PastFutureAndMidnight(t *testing.T) {
	s := NewMarketCalendarService(&Deps{DataRoot: t.TempDir()})
	b := importF1Bundle(t, s, [][2]string{{"krx", "20261230"}, {"krx", "20270110"}, {"krx", "20270107"}, {"nyse", "20270107"}, {"nasdaq", "20270107"}}, "2026-12-31T06:00:00Z")
	now := importF1Time("2027-01-08T00:00:00Z")
	e := importF1Entry(t, b, "kr", "krx", "20261230", now)
	if !officialAdmittedAt(e, now) {
		t.Fatal("past expired")
	}
	if _, _, err := b.projection("kr", "krx", "20270110", now); err == nil {
		t.Fatal("future accepted")
	}
	future := importF1Entry(t, b, "kr", "krx", "20270110", importF1Time("2026-12-31T06:00:00Z"))
	if officialAdmittedAt(future, now) {
		t.Fatal("expired future admitted")
	}
	before, after := importF1Time("2027-01-08T04:59:59Z"), importF1Time("2027-01-08T05:00:00Z")
	if _, _, err := b.projection("kr", "krx", "20270107", before); err != nil {
		t.Fatal(err)
	}
	if _, _, err := b.projection("us", "regular", "20270107", before); err == nil {
		t.Fatal("ET today accepted")
	}
	e = importF1Entry(t, b, "us", "regular", "20270107", after)
	if !officialAdmittedAt(e, after) {
		t.Fatal("ET yesterday expired")
	}
}
func TestImportF1RetainedReplayAndRevocation(t *testing.T) {
	s := NewMarketCalendarService(&Deps{DataRoot: t.TempDir()})
	old := importF1Bundle(t, s, [][2]string{{"krx", "20260102"}, {"krx", "20261230"}}, "2026-01-02T00:00:00Z")
	day := importF1Entry(t, old, "kr", "krx", "20260102", importF1Time("2026-01-02T00:00:00Z"))
	future := importF1Entry(t, old, "kr", "krx", "20261230", importF1Time("2026-01-02T00:00:00Z"))
	b := importF1Bundle(t, s, [][2]string{{"krx", "20270110"}}, "2026-10-01T00:00:00Z")
	l := marketCalendarLedger{SchemaVersion: 3, WriterRevision: "source-checkout", GeneratedAt: "2026-10-01T00:00:00Z", Entries: []marketCalendarLedgerEntry{day, future}}
	s.replayImported(&l)
	if !officialAdmitted(l.Entries[0]) || !oe(oc(day), oc(l.Entries[0])) {
		t.Fatal("past proof lost")
	}
	if officialAdmitted(l.Entries[1]) {
		t.Fatal("missing future admitted")
	}
	// A raw-byte change invalidates the old proof as well as its cached reader.
	importF1Write(t, filepath.Join(s.root, "market-ledger.json"), oj(l))
	if _, err := s.MarketDateEntry("kr", "krx", "20260102"); err != nil {
		t.Fatal(err)
	}
	b.state["pending_downgrades"] = officialObject{"krx-2026": officialObject{"validity": "held", "included": true}}
	importF1Write(t, filepath.Join(s.root, "import/state.json"), oj(b.state))
	if _, err := s.MarketDateEntry("kr", "krx", "20260102"); err == nil {
		t.Fatal("retained held admitted")
	}
	b.state["pending_downgrades"] = officialObject{}
	importF1Write(t, filepath.Join(s.root, "import/state.json"), oj(b.state))
	if _, err := s.MarketDateEntry("kr", "krx", "20260102"); err != nil {
		t.Fatal(err)
	}
	id := day.Proof.Official.Generation
	importF1Write(t, filepath.Join(s.root, "import/bundles", id, "calendar-2026.json"), []byte("[]"))
	if _, err := s.MarketDateEntry("kr", "krx", "20260102"); err == nil {
		t.Fatal("damaged retained bundle admitted")
	}
}

func TestImportF2StoppedScopeHorizon(t *testing.T) {
	s := NewMarketCalendarService(&Deps{DataRoot: t.TempDir()})
	checked := importF1Time("2026-10-18T11:00:00Z")
	b := importF1Bundle(t, s, [][2]string{{"krx", "20261025"}, {"krx", "20261026"}}, "2026-10-18T11:00:00Z")
	now := importF1Time("2027-01-19T00:00:00Z")
	covered := importF1Entry(t, b, "kr", "krx", "20261025", checked)
	uncovered := importF1Entry(t, b, "kr", "krx", "20261026", checked)
	if _, _, err := b.projection("kr", "krx", "20261025", now); err != nil {
		t.Fatal(err)
	}
	if _, _, err := b.projection("kr", "krx", "20261026", now); err == nil {
		t.Fatal("stopped scope gate")
	}
	if !officialAdmittedAt(covered, now) || officialAdmittedAt(uncovered, now) {
		t.Fatal("stopped scope admission")
	}
}

func TestImportF2PublishedUnknownStaysUnknown(t *testing.T) {
	s := NewMarketCalendarService(&Deps{DataRoot: t.TempDir()})
	b := importF1Bundle(t, s, [][2]string{{"krx", "20260108"}}, "2026-01-01T11:00:00Z")
	if _, _, err := b.projection("kr", "krx", "20260108", importF1Time("2026-01-08T12:00:00Z")); err == nil {
		t.Fatal("publication must be unknown")
	}
	// The producer's durable denial row, without an invented valid clock.
	e, err := importEntry(officialObject{"kind": calendarImport, "projection": officialObject{"market": "kr", "venue": "krx", "date": "20260108", "state": calendarUnverified, "reason": "import scope expired/future"}}, osText(oo(b.state["current"])["bundle"]))
	if err != nil {
		t.Fatal(err)
	}
	if _, _, err := b.projection("kr", "krx", "20260108", time.Now()); err != nil {
		t.Fatal(err)
	}
	l := marketCalendarLedger{Entries: []marketCalendarLedgerEntry{e}}
	s.replayImported(&l)
	if l.Entries[0].State != calendarUnverified || officialAdmitted(l.Entries[0]) {
		t.Fatal("published unknown promoted")
	}
}
