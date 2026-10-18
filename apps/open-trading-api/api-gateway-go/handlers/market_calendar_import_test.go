package handlers

import (
	"encoding/json"
	"os"
	"path/filepath"
	"testing"
	"time"
)

func TestCalendarImportReplayConsumers(t *testing.T) {
	root := t.TempDir()
	s := NewMarketCalendarService(&Deps{DataRoot: root})
	raw, err := os.ReadFile(filepath.Join(slotContractDir(), "fixtures/market-calendar/import-reader-v1.json"))
	if err != nil {
		t.Fatal(err)
	}
	var v officialObject
	if err = json.Unmarshal(raw, &v); err != nil {
		t.Fatal(err)
	}
	write := func(path string, raw []byte) {
		t.Helper()
		if err := os.MkdirAll(filepath.Dir(path), 0755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(path, raw, 0644); err != nil {
			t.Fatal(err)
		}
	}
	for path, raw := range oo(v["files"]) {
		write(filepath.Join(s.root, "import", path), []byte(osText(raw)))
	}
	b, err := s.importBundle()
	if err != nil {
		t.Fatal(err)
	}
	fixtureNow, _ := time.Parse(time.RFC3339Nano, osText(v["now"]))
	for _, rv := range oa(v["entries"]) {
		row := oc(rv)
		got, _, err := b.projection(osText(row["market"]), osText(row["venue"]), osText(row["date"]), fixtureNow)
		if row["state"] == calendarUnverified {
			if err == nil {
				t.Fatalf("unknown admitted %v", row)
			}
			continue
		}
		delete(row, "freshness")
		if err != nil || !oe(row, got) {
			t.Fatalf("Python/Rust projection mismatch %s/%s: %v\nwant %s\ngot %s", row["venue"], row["date"], err, oj(row), oj(got))
		}
	}
	now := time.Now().UTC()
	m := oc(b.manifest)
	for _, sv := range oa(m["scopes"]) {
		oo(sv)["last_checked_at"] = now.Add(-time.Hour).Format(time.RFC3339Nano)
	}
	mr := oj(m)
	id := calendarHash(mr)
	for _, fv := range oa(m["files"]) {
		f := oo(fv)
		bytes, err := os.ReadFile(filepath.Join(s.root, "import/bundles", osText(oo(b.state["current"])["bundle"]), osText(f["path"])))
		if err != nil {
			t.Fatal(err)
		}
		write(filepath.Join(s.root, "import/bundles", id, osText(f["path"])), bytes)
	}
	write(filepath.Join(s.root, "import/bundles", id, "manifest.json"), mr)
	oo(b.state["current"])["bundle"] = id
	oo(b.state["current"])["downloaded_at"] = now.Format(time.RFC3339Nano)
	write(filepath.Join(s.root, "import/state.json"), oj(b.state))
	b, err = s.importBundle()
	if err != nil {
		t.Fatal(err)
	}
	l := marketCalendarLedger{SchemaVersion: 3, WriterRevision: "source-checkout", GeneratedAt: now.Format(time.RFC3339Nano)}
	for _, coord := range [][3]string{{"kr", "krx", "20261012"}, {"kr", "nxt", "20260102"}, {"us", "regular", "20261127"}} {
		r, at, err := b.projection(coord[0], coord[1], coord[2], now)
		if err != nil {
			t.Fatal(err)
		}
		entry, err := importEntry(officialObject{"kind": calendarImport, "projection": r, "last_valid_checked_at": at.Format(time.RFC3339Nano)}, id)
		if err != nil {
			t.Fatal(err)
		}
		l.Entries = append(l.Entries, entry)
	}
	c, err := loadSlotContract()
	if err != nil {
		t.Fatal(err)
	}
	record := officialObject{"kind": calendarFrozen, "projection": officialObject{"market": "kr", "venue": "nxt", "date": "20251230", "state": calendarRuleOpen}, "resolved_windows": []any{officialObject{"code": "main", "start": float64(32430), "end": float64(55200), "emission": "Continuous"}}, "resolved_close": float64(55200)}
	frozen := officialObject{"kind": calendarFrozen, "cutoff": "20260101", "migrated_at": now.Format(time.RFC3339Nano), "original_binding_raw": "{}", "original_binding_sha256": calendarHash([]byte("{}")), "slot_contract_sha256": c.hash, "entries": []any{record}}
	frozen["content_sha256"] = importHash(frozen)
	write(filepath.Join(s.root, "frozen-history.json"), oj(frozen))
	e, err := importEntry(record, osText(frozen["content_sha256"]))
	if err != nil {
		t.Fatal(err)
	}
	l.Entries = append(l.Entries, e)
	write(filepath.Join(s.root, "market-ledger.json"), oj(l))
	for _, e := range l.Entries {
		got, err := s.MarketDateEntry(e.Market, e.Venue, e.Date)
		if err != nil || !officialAdmitted(got) {
			t.Fatalf("read %s/%s: %v", e.Venue, e.Date, err)
		}
		if _, err := s.MarketBoundaryEntry(e.Market, e.Venue, e.Date); err != nil {
			t.Fatal(err)
		}
	}
	// P1 removed WTS index/order projections. The public API now proxies Rust;
	// assert replayed session evidence here and session authority in Rust.
	usEntry, err := s.MarketBoundaryEntry("us", "regular", "20261127")
	if err != nil || len(oa(oo(usEntry.Proof.Official.Entry["projection"])["unverified_windows"])) == 0 {
		t.Fatalf("early-close daytime evidence must remain unverified: %+v %v", usEntry, err)
	}
	// An imported KRX ordinary regular close includes its closing auction (15:30).
	entry, _ := s.MarketDateEntry("kr", "krx", "20261012")
	end := ""
	for _, v := range officialWindows(entry) {
		w := oo(v)
		if (w["window_code"] == "regular" || w["window_code"] == "closing_auction") && osText(w["end"]) > end {
			end = osText(w["end"])
		}
	}
	if end != "15:30:00" {
		t.Fatal(end)
	}
	// A self-consistent local proof hash cannot hide a false projection.
	l.Entries[0].Proof.Official.Entry["projection"].(map[string]any)["reason"] = "tampered"
	l.Entries[0].Proof.ProofID = importHash(l.Entries[0].Proof.Official.Entry)
	write(filepath.Join(s.root, "market-ledger.json"), oj(l))
	if _, err := s.MarketDateEntry("kr", "krx", "20261012"); err == nil {
		t.Fatal("tampered admitted")
	}
	b.state["pending_downgrades"] = officialObject{"nxt-2026": officialObject{"validity": "held", "included": true}}
	write(filepath.Join(s.root, "import/state.json"), oj(b.state))
	if _, err := s.MarketDateEntry("kr", "nxt", "20260102"); err == nil {
		t.Fatal("held admitted")
	}
	if _, err := s.MarketDateEntry("kr", "nxt", "20251230"); err != nil {
		t.Fatal("frozen affected", err)
	}
	if root := os.Getenv("CALIMP_TEST_REPLAY_ROOT"); root != "" {
		public := NewMarketCalendarService(&Deps{DataRoot: root})
		raw, err := os.ReadFile(filepath.Join(public.root, "market-ledger.json"))
		if err != nil {
			t.Fatal(err)
		}
		var original marketCalendarLedger
		if err = json.Unmarshal(raw, &original); err != nil {
			t.Fatal(err)
		}
		replay, err := public.readMarketLedger()
		if err != nil {
			t.Fatal(err)
		}
		for i, e := range replay.Entries {
			if e.State != original.Entries[i].State {
				t.Fatalf("Rust/Go public replay mismatch %s/%s %s != %s", e.Venue, e.Date, e.State, original.Entries[i].State)
			}
		}
		t.Logf("Public generation: %s; Rust/Go rows: %d", original.Entries[len(original.Entries)-1].Proof.Official.Generation, len(replay.Entries))
	}

}
