package handlers

// CALIMP-P3-F2 reader replay: revoked/omitted year recovery and frozen authority.
import (
	"fmt"
	"os"
	"path/filepath"
	"sort"
	"strings"
	"testing"
	"time"
)

func f2Any(xs []officialObject) []any {
	out := make([]any, len(xs))
	for i, x := range xs {
		out[i] = x
	}
	return out
}

func f2KrxWeekday(tz string) []any {
	return []any{
		officialObject{"code": "opening_auction", "start": "08:30:00", "end": "09:00:00", "tz": tz},
		officialObject{"code": "regular", "start": "09:00:00", "end": "15:30:00", "tz": tz},
		officialObject{"code": "closing_auction", "start": "15:20:00", "end": "15:30:00", "tz": tz},
	}
}

func f2KrxSpecial(tz string) []any {
	return []any{
		officialObject{"code": "opening_auction", "start": "09:30:00", "end": "10:00:00", "tz": tz},
		officialObject{"code": "regular", "start": "10:00:00", "end": "15:30:00", "tz": tz},
		officialObject{"code": "closing_auction", "start": "15:20:00", "end": "15:30:00", "tz": tz},
	}
}

func f2UsRegular() []any {
	return []any{officialObject{"code": "regular", "start": "09:30:00", "end": "16:00:00", "tz": "America/New_York"}}
}

func f2Row(venue, day string, sessions []any) officialObject {
	return officialObject{"venue": venue, "date": day, "status": "open", "sessions": sessions}
}

func f2Scope(venue string, year int, checked string) officialObject {
	return officialObject{"venue": venue, "year": year, "included": true, "validity": "valid",
		"last_checked_at": checked, "basis": "library_rules"}
}

func f2Held(venue string, year int, checked string) officialObject {
	return officialObject{"venue": venue, "year": year, "included": true, "validity": "held",
		"last_checked_at": checked, "reason": "annual_recheck"}
}

// f2Publish writes a v2 bundle and returns its manifest plus the state inventory.
func f2Publish(t *testing.T, s *MarketCalendarService, rows []officialObject, scopes []officialObject, generation string) (officialObject, officialObject, string) {
	t.Helper()
	years := map[int][]any{}
	for _, r := range rows {
		y, err := time.Parse("20060102", osText(r["date"]))
		if err != nil {
			t.Fatal(err)
		}
		years[y.Year()] = append(years[y.Year()], r)
	}
	names := make([]string, 0, len(years))
	for y := range years {
		names = append(names, fmt.Sprintf("calendar-%d.json", y))
	}
	sort.Strings(names)
	files := []any{}
	inventory := officialObject{}
	data := map[string][]byte{}
	for _, name := range names {
		var year int
		if _, err := fmt.Sscanf(name, "calendar-%d.json", &year); err != nil {
			t.Fatal(err)
		}
		raw := oj(years[year])
		data[name] = raw
		inventory[name] = calendarHash(raw)
		files = append(files, officialObject{"path": name, "year": year, "sha256": calendarHash(raw)})
	}
	m := officialObject{"schema_version": float64(2), "generation_id": generation, "files": files, "scopes": f2Any(scopes)}
	mr := oj(m)
	id := calendarHash(mr)
	for name, raw := range data {
		importF1Write(t, filepath.Join(s.root, "import/bundles", id, name), raw)
	}
	importF1Write(t, filepath.Join(s.root, "import/bundles", id, "manifest.json"), mr)
	return m, inventory, id
}

func f2Install(t *testing.T, s *MarketCalendarService, generation, checked string, m officialObject, inventory officialObject, pending officialObject) {
	t.Helper()
	if pending == nil {
		pending = officialObject{}
	}
	state := officialObject{"current": officialObject{"bundle": calendarHash(oj(m)), "generation_id": generation,
		"downloaded_at": checked, "files": inventory}, "pending_downgrades": pending}
	importF1Write(t, filepath.Join(s.root, "import/state.json"), oj(state))
}

func f2Entry(t *testing.T, s *MarketCalendarService, market, venue, day string, now time.Time) marketCalendarLedgerEntry {
	t.Helper()
	b, err := s.importBundle()
	if err != nil {
		t.Fatal(err)
	}
	r, at, err := b.projection(market, venue, day, now)
	if err != nil {
		t.Fatal(err)
	}
	e, err := importEntry(officialObject{"kind": calendarImport, "projection": r,
		"last_valid_checked_at": at.Format(time.RFC3339Nano)}, osText(oo(b.state["current"])["bundle"]))
	if err != nil {
		t.Fatal(err)
	}
	return e
}

func f2Ledger(entries ...marketCalendarLedgerEntry) marketCalendarLedger {
	return marketCalendarLedger{SchemaVersion: 3, WriterRevision: "source-checkout",
		GeneratedAt: time.Now().UTC().Format(time.RFC3339Nano), Entries: entries}
}

func f2Find(t *testing.T, l marketCalendarLedger, market, venue, day string) marketCalendarLedgerEntry {
	t.Helper()
	for _, e := range l.Entries {
		if e.Market == market && e.Venue == venue && e.Date == day {
			return e
		}
	}
	t.Fatalf("missing %s/%s/%s", market, venue, day)
	return marketCalendarLedgerEntry{}
}

func TestMarketCalendarImportF2HeldRevokedYearRecoversKRX(t *testing.T) {
	s := NewMarketCalendarService(&Deps{DataRoot: t.TempDir()})
	now := time.Now().UTC().Truncate(time.Second)
	b1c, b2c, b3c := now.Add(-3*time.Hour), now.Add(-2*time.Hour), now.Add(-time.Hour)
	m1, i1, _ := f2Publish(t, s, []officialObject{
		f2Row("krx", "20261116", f2KrxWeekday("Asia/Seoul")),
		f2Row("krx", "20261117", f2KrxSpecial("Asia/Seoul")),
	}, []officialObject{f2Scope("krx", 2026, b1c.Format(time.RFC3339Nano))}, "G1")
	f2Install(t, s, "G1", b1c.Format(time.RFC3339Nano), m1, i1, nil)
	ordinary := f2Entry(t, s, "kr", "krx", "20261116", now)
	special := f2Entry(t, s, "kr", "krx", "20261117", now)
	if ordinary.State != calendarConfirmedOpen || special.State != calendarConfirmedOpen || special.BoundaryOverrides == nil {
		t.Fatalf("initial rows %s/%s", oj(ordinary), oj(special))
	}
	if got := oo(oo(special.Proof.Official.Entry["projection"])["proof"])["source_grades"]; !oe(got, officialObject{"krx": "library_rules"}) {
		t.Fatalf("source grades: %s", oj(got))
	}

	// Publish the hold, then omit the year from the next bundle.
	pending := officialObject{"krx-2026": f2Held("krx", 2026, b2c.Format(time.RFC3339Nano))}
	m2, i2, _ := f2Publish(t, s, []officialObject{
		f2Row("krx", "20270104", f2KrxWeekday("Asia/Seoul")),
	}, []officialObject{f2Scope("krx", 2027, b2c.Format(time.RFC3339Nano))}, "G2")
	f2Install(t, s, "G2", b2c.Format(time.RFC3339Nano), m2, i2, pending)
	revoked := f2Ledger(ordinary, special)
	s.replayImported(&revoked)
	for _, e := range revoked.Entries {
		if e.State != calendarUnverified || e.Basis != calendarUnverified || e.BoundaryOverrides != nil || e.Proof.Official.verified {
			t.Fatalf("held omitted year admitted: %s", oj(e))
		}
	}

	// Re-publish the year as valid; the Rust writer's fresh rows replay cleanly.
	m3, i3, _ := f2Publish(t, s, []officialObject{
		f2Row("krx", "20261116", f2KrxWeekday("Asia/Seoul")),
		f2Row("krx", "20261117", f2KrxSpecial("Asia/Seoul")),
		f2Row("krx", "20270104", f2KrxWeekday("Asia/Seoul")),
	}, []officialObject{f2Scope("krx", 2026, b3c.Format(time.RFC3339Nano)), f2Scope("krx", 2027, b3c.Format(time.RFC3339Nano))}, "G3")
	f2Install(t, s, "G3", b3c.Format(time.RFC3339Nano), m3, i3, nil)
	recovered := f2Ledger(
		f2Entry(t, s, "kr", "krx", "20261116", now),
		f2Entry(t, s, "kr", "krx", "20261117", now),
		f2Entry(t, s, "kr", "krx", "20270104", now),
	)
	s.replayImported(&recovered)
	generation := calendarHash(oj(m3))
	for _, day := range []string{"20261116", "20261117"} {
		e := f2Find(t, recovered, "kr", "krx", day)
		if e.State != calendarConfirmedOpen || !officialAdmittedAt(e, now) || e.Proof.Official.Generation != generation {
			t.Fatalf("recovery %s: %s", day, oj(e))
		}
	}
	back := f2Find(t, recovered, "kr", "krx", "20261117")
	if back.BoundaryOverrides == nil || len(back.BoundaryOverrides.Windows) != 3 {
		t.Fatalf("special overrides lost: %s", oj(back))
	}
	if back.BoundaryOverrides.Windows[1].Start != "10:00:00" || back.BoundaryOverrides.Windows[1].End != "15:20:00" {
		t.Fatalf("special window changed: %s", oj(back.BoundaryOverrides))
	}
}

func TestMarketCalendarImportF2USPeerPartialRecoveryFailsClosed(t *testing.T) {
	s := NewMarketCalendarService(&Deps{DataRoot: t.TempDir()})
	now := time.Now().UTC().Truncate(time.Second)
	b1c, b2c, b3c, b4c := now.Add(-4*time.Hour), now.Add(-3*time.Hour), now.Add(-2*time.Hour), now.Add(-time.Hour)
	m1, i1, _ := f2Publish(t, s, []officialObject{
		f2Row("nyse", "20261116", f2UsRegular()),
		f2Row("nasdaq", "20261116", f2UsRegular()),
	}, []officialObject{f2Scope("nyse", 2026, b1c.Format(time.RFC3339Nano)), f2Scope("nasdaq", 2026, b1c.Format(time.RFC3339Nano))}, "G1")
	f2Install(t, s, "G1", b1c.Format(time.RFC3339Nano), m1, i1, nil)
	original := f2Entry(t, s, "us", "regular", "20261116", now)

	pending := officialObject{"nyse-2026": f2Held("nyse", 2026, b2c.Format(time.RFC3339Nano)),
		"nasdaq-2026": f2Held("nasdaq", 2026, b2c.Format(time.RFC3339Nano))}
	m2, i2, _ := f2Publish(t, s, []officialObject{
		f2Row("nyse", "20270104", f2UsRegular()), f2Row("nasdaq", "20270104", f2UsRegular()),
	}, []officialObject{f2Scope("nyse", 2027, b2c.Format(time.RFC3339Nano)), f2Scope("nasdaq", 2027, b2c.Format(time.RFC3339Nano))}, "G2")
	f2Install(t, s, "G2", b2c.Format(time.RFC3339Nano), m2, i2, pending)
	l := f2Ledger(original)
	s.replayImported(&l)
	if e := f2Find(t, l, "us", "regular", "20261116"); e.State != calendarUnverified {
		t.Fatalf("revoked US date admitted: %s", oj(e))
	}

	// Only NYSE recovers; held NASDAQ has no unpublished evidence.
	held := officialObject{"nasdaq-2026": f2Held("nasdaq", 2026, b3c.Format(time.RFC3339Nano))}
	m3, i3, _ := f2Publish(t, s, []officialObject{
		f2Row("nyse", "20261116", f2UsRegular()),
		f2Row("nyse", "20270104", f2UsRegular()),
		f2Row("nasdaq", "20270104", f2UsRegular()),
	}, []officialObject{f2Scope("nyse", 2026, b3c.Format(time.RFC3339Nano)), f2Scope("nyse", 2027, b3c.Format(time.RFC3339Nano)),
		f2Scope("nasdaq", 2027, b3c.Format(time.RFC3339Nano))}, "G3")
	f2Install(t, s, "G3", b3c.Format(time.RFC3339Nano), m3, i3, held)
	l = f2Ledger(original)
	s.replayImported(&l)
	if e := f2Find(t, l, "us", "regular", "20261116"); e.State != calendarUnverified {
		t.Fatalf("partial US recovery admitted: %s", oj(e))
	}

	m4, i4, _ := f2Publish(t, s, []officialObject{
		f2Row("nyse", "20261116", f2UsRegular()),
		f2Row("nasdaq", "20261116", f2UsRegular()),
		f2Row("nyse", "20270104", f2UsRegular()),
		f2Row("nasdaq", "20270104", f2UsRegular()),
	}, []officialObject{f2Scope("nyse", 2026, b4c.Format(time.RFC3339Nano)), f2Scope("nasdaq", 2026, b4c.Format(time.RFC3339Nano)),
		f2Scope("nyse", 2027, b4c.Format(time.RFC3339Nano)), f2Scope("nasdaq", 2027, b4c.Format(time.RFC3339Nano))}, "G4")
	f2Install(t, s, "G4", b4c.Format(time.RFC3339Nano), m4, i4, nil)
	l = f2Ledger(f2Entry(t, s, "us", "regular", "20261116", now))
	s.replayImported(&l)
	us := f2Find(t, l, "us", "regular", "20261116")
	if us.State != calendarConfirmedOpen || us.BoundaryOverrides != nil || !officialAdmittedAt(us, now) {
		t.Fatalf("full US recovery: %s", oj(us))
	}
	if !oe(oo(us.Proof.Official.Entry["projection"])["us_source"], []any{"nyse", "nasdaq"}) {
		t.Fatalf("us source: %s", oj(us))
	}
}

func TestMarketCalendarImportF2NormalOmittedYearSurvivesRepeatedReplay(t *testing.T) {
	s := NewMarketCalendarService(&Deps{DataRoot: t.TempDir()})
	now := time.Now().UTC().Truncate(time.Second)
	b1c := now.Add(-3 * time.Hour)
	m1, i1, id1 := f2Publish(t, s, []officialObject{
		f2Row("krx", "20261116", f2KrxWeekday("Asia/Seoul")),
		f2Row("krx", "20261117", f2KrxSpecial("Asia/Seoul")),
		f2Row("krx", "20270104", f2KrxWeekday("Asia/Seoul")),
	}, []officialObject{f2Scope("krx", 2026, b1c.Format(time.RFC3339Nano)), f2Scope("krx", 2027, b1c.Format(time.RFC3339Nano))}, "G1")
	f2Install(t, s, "G1", b1c.Format(time.RFC3339Nano), m1, i1, nil)
	kept := []marketCalendarLedgerEntry{
		f2Entry(t, s, "kr", "krx", "20261116", now),
		f2Entry(t, s, "kr", "krx", "20261117", now),
	}
	for i := 2; i <= 5; i++ {
		checked := now.Add(-time.Duration(i) * time.Hour)
		m, inv, _ := f2Publish(t, s, []officialObject{f2Row("krx", "20270104", f2KrxWeekday("Asia/Seoul"))},
			[]officialObject{f2Scope("krx", 2027, checked.Format(time.RFC3339Nano))}, fmt.Sprintf("G%d", i))
		f2Install(t, s, fmt.Sprintf("G%d", i), checked.Format(time.RFC3339Nano), m, inv, nil)
		l := f2Ledger(kept[0], kept[1])
		s.replayImported(&l)
		for _, want := range kept {
			got := f2Find(t, l, "kr", "krx", want.Date)
			if !oe(oc(got), oc(want)) || !officialAdmittedAt(got, now) {
				t.Fatalf("G%d changed retained %s: %s", i, want.Date, oj(got))
			}
			if got.Proof.Official.Generation != id1 || got.BoundaryOverrides == nil && want.Date == "20261117" {
				t.Fatalf("G%d proof/overrides %s: %s", i, want.Date, oj(got))
			}
		}
	}
}

func TestMarketCalendarImportF2FrozenHistoryWinsOverConflictingPublic2025(t *testing.T) {
	s := NewMarketCalendarService(&Deps{DataRoot: t.TempDir()})
	now := time.Now().UTC().Truncate(time.Second)
	contract, err := loadSlotContract()
	if err != nil {
		t.Fatal(err)
	}
	records := []any{
		officialObject{"kind": calendarFrozen, "projection": officialObject{"market": "kr", "venue": "krx", "date": "20251230", "state": calendarConfirmedOpen},
			"resolved_windows": []any{officialObject{"code": "regular", "start": float64(32400), "end": float64(55800), "emission": "Continuous"}}, "resolved_close": float64(55800)},
		officialObject{"kind": calendarFrozen, "projection": officialObject{"market": "kr", "venue": "nxt", "date": "20250818", "state": calendarConfirmedClosed},
			"resolved_windows": []any{}, "resolved_close": nil},
		officialObject{"kind": calendarFrozen, "projection": officialObject{"market": "us", "venue": "regular", "date": "20251230", "state": calendarConfirmedOpen},
			"resolved_windows": []any{officialObject{"code": "regular", "start": float64(34200), "end": float64(57600), "emission": "Continuous"}}, "resolved_close": float64(57600)},
	}
	frozen := officialObject{"kind": calendarFrozen, "cutoff": "20260101", "migrated_at": now.Add(-time.Hour).Format(time.RFC3339Nano),
		"original_binding_raw": "{}", "original_binding_sha256": calendarHash([]byte("{}")),
		"slot_contract_sha256": contract.hash, "entries": records}
	frozen["content_sha256"] = importHash(frozen)
	content := osText(frozen["content_sha256"])
	importF1Write(t, filepath.Join(s.root, "frozen-history.json"), oj(frozen))
	frozenEntries := []marketCalendarLedgerEntry{}
	for _, rv := range records {
		e, err := importEntry(oo(rv), content)
		if err != nil {
			t.Fatal(err)
		}
		frozenEntries = append(frozenEntries, e)
	}

	checked := now.Add(-2 * time.Hour).Format(time.RFC3339Nano)
	m1, i1, _ := f2Publish(t, s, []officialObject{f2Row("krx", "20261116", f2KrxWeekday("Asia/Seoul"))},
		[]officialObject{f2Scope("krx", 2026, checked)}, "G1")
	f2Install(t, s, "G1", checked, m1, i1, nil)
	fresh := f2Entry(t, s, "kr", "krx", "20261116", now)
	l := f2Ledger(append(append([]marketCalendarLedgerEntry{}, frozenEntries...), fresh)...)
	s.replayImported(&l)
	for _, e := range frozenEntries {
		got := f2Find(t, l, e.Market, e.Venue, e.Date)
		if !oe(oc(got), oc(e)) || got.Proof.Kind != calendarFrozen || got.Proof.Official.Generation != content {
			t.Fatalf("frozen row changed %s/%s: %s", e.Venue, e.Date, oj(got))
		}
	}

	// The public bundle re-publishes 2025 with conflicting content; frozen rows win.
	m2, i2, _ := f2Publish(t, s, []officialObject{
		officialObject{"venue": "krx", "date": "20251230", "status": "closed", "sessions": []any{}},
		officialObject{"venue": "nxt", "date": "20250818", "status": "open", "sessions": f2KrxWeekday("Asia/Seoul")},
		f2Row("krx", "20261116", f2KrxWeekday("Asia/Seoul")),
	}, []officialObject{f2Scope("krx", 2025, checked), f2Scope("nxt", 2025, checked), f2Scope("krx", 2026, checked)}, "G2")
	f2Install(t, s, "G2", checked, m2, i2, nil)
	l = f2Ledger(append(append([]marketCalendarLedgerEntry{}, frozenEntries...), fresh)...)
	s.replayImported(&l)
	if got := f2Find(t, l, "kr", "krx", "20251230"); got.State != calendarConfirmedOpen || got.Proof.Kind != calendarFrozen {
		t.Fatalf("public 2025 overwrote frozen: %s", oj(got))
	}
	if got := f2Find(t, l, "kr", "nxt", "20250818"); got.State != calendarConfirmedClosed || got.Proof.Kind != calendarFrozen {
		t.Fatalf("public NXT 2025 overwrote frozen: %s", oj(got))
	}
	if got := f2Find(t, l, "us", "regular", "20251230"); got.Proof.Kind != calendarFrozen {
		t.Fatalf("frozen US kind: %s", oj(got))
	}

	// A public past year absent from frozen history that the bundle omits is not
	// promoted: a retained proof whose immutable bundle is gone stays unverified.
	orphan, err := importEntry(officialObject{
		"kind": calendarImport,
		"projection": officialObject{"market": "kr", "venue": "krx", "date": "20241230",
			"state": calendarConfirmedOpen, "reason": "external_open", "special": false,
			"windows":            []any{officialObject{"window_code": "regular", "start": "09:00:00", "end": "15:30:00"}},
			"boundary_overrides": nil},
		"last_valid_checked_at": checked,
	}, strings.Repeat("0", 64))
	if err != nil {
		t.Fatal(err)
	}
	l = f2Ledger(orphan)
	s.replayImported(&l)
	if l.Entries[0].State != calendarUnverified || l.Entries[0].Basis != calendarUnverified {
		t.Fatalf("orphan past year promoted: %s", oj(l.Entries[0]))
	}
	_ = os.Remove(filepath.Join(s.root, "frozen-history.json"))
}
