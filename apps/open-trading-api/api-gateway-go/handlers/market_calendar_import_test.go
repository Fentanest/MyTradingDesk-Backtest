package handlers

import (
	"encoding/json"
	"os"
	"path/filepath"
	"reflect"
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
	if exported := os.Getenv("CALIMP_TEST_REPLAY_ROOT"); exported != "" {
		roots := []string{exported}
		if os.Getenv("CALIMP_TEST_PUBLIC_STORE") == "" {
			roots = append(roots, exported+".mixed")
		}
		for _, root := range roots {
			mixed := root != exported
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
			if _, err := os.Stat(filepath.Join(public.root, "frozen-history.json")); !mixed && !os.IsNotExist(err) || mixed && err != nil {
				t.Fatalf("mixed=%t frozen archive: %v", mixed, err)
			}
			diagnostic := public.importReadiness(time.Now())
			rustRaw, err := os.ReadFile(filepath.Join(root, "rust-readiness.json"))
			if err != nil {
				t.Fatal(err)
			}
			var rust officialObject
			if err = json.Unmarshal(rustRaw, &rust); err != nil {
				t.Fatal(err)
			}
			for _, key := range []string{"status", "publication_status", "generation_id", "manifest_sha256", "last_attempt", "last_success_download_at", "last_error", "rows", "legacy_rows", "unverified", "warnings"} {
				if !oe(diagnostic[key], rust[key]) {
					t.Fatalf("diagnostic mismatch %s: Go=%v Rust=%v", key, diagnostic[key], rust[key])
				}
			}
			if len(oa(diagnostic["sources"])) != len(oa(rust["sources"])) {
				t.Fatal("source count mismatch")
			}
			for i, rv := range oa(rust["sources"]) {
				got, want := oo(oa(diagnostic["sources"])[i]), oo(rv)
				for _, key := range []string{"venue", "year", "validity", "included", "freshness", "last_valid_checked_at", "unpublished", "unpublished_evidence", "reason"} {
					if !oe(got[key], want[key]) {
						t.Fatalf("source diagnostic mismatch %s: Go=%v Rust=%v", key, got[key], want[key])
					}
				}
			}

			if os.Getenv("CALIMP_TEST_PUBLIC_STORE") == "" {
				for _, coord := range [][3]string{{"kr", "krx", "20261012"}, {"kr", "nxt", "20260102"}, {"us", "regular", "20261127"}} {
					if _, err := public.MarketBoundaryEntry(coord[0], coord[1], coord[2]); err != nil {
						t.Fatal(err)
					}
				}
			}
			if _, err := public.MarketDateEntry("kr", "krx", "20250102"); err == nil {
				t.Fatal("unsupported 2025 admitted")
			}
			if mixed {
				found := false
				for _, e := range replay.Entries {
					if e.Market == "us" && e.Date == "20251224" && e.Proof.Kind == "calendar_with_holiday_metadata" && calendarConfirmed(e.State) {
						found = true
					}
				}
				if !found {
					t.Fatal("mixed legacy early close lost its seed evidence")
				}
			}
			t.Logf("Public diagnostics: %s", oj(diagnostic))
			t.Logf("mixed=%t; Rust/Go rows: %d", mixed, len(replay.Entries))
		}
	}

}

func TestCalendarImportDiagnostics(t *testing.T) {
	root := t.TempDir()
	t.Setenv("DATA_ROOT", root)
	s := NewMarketCalendarService(&Deps{DataRoot: root})
	now := time.Date(2026, 11, 9, 0, 0, 0, 0, time.UTC)
	state := officialObject{"schema_version": 1, "last_attempt": officialObject{"at": now.Format(time.RFC3339Nano), "ok": false, "error": "offline"}}
	path := filepath.Join(s.root, "import/state.json")
	if err := os.MkdirAll(filepath.Dir(path), 0755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(path, oj(state), 0644); err != nil {
		t.Fatal(err)
	}
	got := s.importReadiness(now)
	if got["publication_status"] != "unpublished" || got["last_error"] != "offline" || oo(got["last_attempt"])["ok"] != false || got["bundle_status"] != "unavailable" {
		t.Fatalf("missing initial failure: %s", oj(got))
	}
	// Exercise the health path itself. The official parse is deliberately
	// asynchronous, so wait for it to settle before comparing.
	var health map[string]any
	deadline := time.Now().Add(10 * time.Second)
	for {
		health = calendarReaderReadinessFor(&Deps{DataRoot: root})
		want := officialReaderReadiness(root)
		if reflect.DeepEqual(health["official_calendar"], want) {
			break
		}
		if time.Now().After(deadline) {
			t.Fatalf("health official diagnostic not connected: got %v want %v", health["official_calendar"], want)
		}
		time.Sleep(10 * time.Millisecond)
	}
	if oo(health["import_calendar"])["last_error"] != "offline" {
		t.Fatalf("health import diagnostic not connected: %v", health["import_calendar"])
	}
	source := NewMarketCalendarService(&Deps{DataRoot: t.TempDir()})
	b := importF1Bundle(t, source, [][2]string{{"krx", "20261110"}, {"nxt", "20261110"}}, now.Format(time.RFC3339Nano))
	entries := []marketCalendarLedgerEntry{importF1Entry(t, b, "kr", "krx", "20261110", now), importF1Entry(t, b, "kr", "nxt", "20261110", now)}
	importF1Write(t, filepath.Join(source.root, "market-ledger.json"), oj(marketCalendarLedger{SchemaVersion: 3, WriterRevision: "source-checkout", GeneratedAt: now.Format(time.RFC3339Nano), Entries: entries}))
	for _, tc := range []struct {
		at   time.Time
		want string
	}{{now, "fresh"}, {now.Add(49 * time.Hour), "warning"}, {now.Add(8 * 24 * time.Hour), "expired"}} {
		got := source.importReadiness(tc.at)
		if len(oa(got["sources"])) != 2 {
			t.Fatalf("missing sources: %s", oj(got))
		}
		for _, v := range oa(got["sources"]) {
			if oo(v)["freshness"] != tc.want {
				t.Fatalf("freshness: %s", oj(got))
			}
		}
	}
	b.state["pending_downgrades"] = officialObject{"krx-2026": officialObject{"venue": "krx", "year": 2026, "validity": "held", "included": true, "reason": "revoked"}}
	importF1Write(t, filepath.Join(source.root, "import/state.json"), oj(b.state))
	held := source.importReadiness(now)
	if held["status"] != "degraded" || held["unverified"] != 1 || oo(oa(held["sources"])[0])["freshness"] != "unverified" {
		t.Fatalf("held: %s", oj(held))
	}
	importF1Write(t, filepath.Join(source.root, "import/bundles", osText(oo(b.state["current"])["bundle"]), "calendar-2026.json"), []byte("broken"))
	broken := source.importReadiness(now)
	if broken["bundle_status"] != "unavailable" || len(oa(broken["sources"])) != 0 || broken["status"] != "degraded" {
		t.Fatalf("broken: %s", oj(broken))
	}
}

func TestCalendarImportV2BundleAcceptance(t *testing.T) {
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
	fixtureNow, _ := time.Parse(time.RFC3339Nano, osText(v["now"]))
	// The retained v1 bundle keeps its unpublished-peer fallback.
	v1, err := s.importBundle()
	if err != nil {
		t.Fatal(err)
	}
	if _, _, err := v1.projection("us", "regular", "20270105", fixtureNow); err != nil {
		t.Fatalf("v1 unpublished peer fallback: %v", err)
	}
	// Rebuild the installed bundle as a v2 publication: rows omit `sources`,
	// scopes drop v1-only evidence and carry `basis`, the manifest adds the v2
	// library/cross-check fields.
	m := oc(v1.manifest)
	m["schema_version"] = float64(2)
	m["generation_id"] = "G2-v2"
	m["library_versions"] = officialObject{"holidays": "0.60.0"}
	m["cross_check"] = officialObject{"venues": []any{"nyse", "nasdaq"}, "result": "agree"}
	for _, sv := range oa(m["scopes"]) {
		scope := oo(sv)
		for _, key := range []string{"evidence_generation", "unpublished", "unpublished_evidence", "annual_evidence", "source_manifest_sha256"} {
			delete(scope, key)
		}
		scope["basis"] = "library_rules"
	}
	oldDir := filepath.Join(s.root, "import/bundles", osText(oo(v1.state["current"])["bundle"]))
	files := officialObject{}
	inventory := officialObject{}
	for _, fv := range oa(m["files"]) {
		f := oo(fv)
		name := osText(f["path"])
		yearRaw, err := os.ReadFile(filepath.Join(oldDir, name))
		if err != nil {
			t.Fatal(err)
		}
		var rows []officialObject
		if err = json.Unmarshal(yearRaw, &rows); err != nil {
			t.Fatal(err)
		}
		for _, row := range rows {
			delete(row, "sources")
		}
		content := oj(rows)
		f["sha256"] = calendarHash(content)
		files[name] = content
		inventory[name] = f["sha256"]
	}
	mr := oj(m)
	id := calendarHash(mr)
	write(filepath.Join(s.root, "import/bundles", id, "manifest.json"), mr)
	for name, content := range files {
		write(filepath.Join(s.root, "import/bundles", id, name), content.([]byte))
	}
	state := oc(v1.state)
	oo(state["current"])["bundle"] = id
	oo(state["current"])["generation_id"] = "G2-v2"
	oo(state["current"])["files"] = inventory
	// A v2 publication carries no v1 unpublished evidence; drop the retained
	// v1 downgrade snapshots so the manifest scopes are authoritative.
	state["pending_downgrades"] = officialObject{}
	write(filepath.Join(s.root, "import/state.json"), oj(state))
	b, err := s.importBundle()
	if err != nil {
		t.Fatalf("v2 manifest rejected: %v", err)
	}
	row, _, err := b.projection("kr", "krx", "20261012", fixtureNow)
	if err != nil {
		t.Fatalf("v2 projection: %v", err)
	}
	if grade := osText(oo(oo(row["proof"])["source_grades"])["krx"]); grade != "library_rules" {
		t.Fatalf("v2 basis grade: %q %s", grade, oj(row))
	}
	// v2 annual holds carry no `unpublished` evidence, so the held peer cannot
	// be bypassed: the US date fails closed instead of borrowing NYSE.
	if _, _, err := b.projection("us", "regular", "20270105", fixtureNow); err == nil {
		t.Fatal("v2 held scope admitted without unpublished evidence")
	}
	// Only integer schema versions 1|2 are accepted.
	m["schema_version"] = float64(3)
	bad := oj(m)
	badID := calendarHash(bad)
	write(filepath.Join(s.root, "import/bundles", badID, "manifest.json"), bad)
	oo(state["current"])["bundle"] = badID
	write(filepath.Join(s.root, "import/state.json"), oj(state))
	if _, err := s.importBundle(); err == nil {
		t.Fatal("schema_version 3 admitted")
	}
}

func TestCalendarHistoricalProjection(t *testing.T) {
	raw, err := os.ReadFile(filepath.Join(slotContractDir(), "fixtures/market-calendar/projection-history-test.json"))
	if err != nil {
		t.Fatal(err)
	}
	var fixture struct {
		Now   time.Time
		Files map[string]string
		Cases []officialObject
	}
	if err := json.Unmarshal(raw, &fixture); err != nil {
		t.Fatal(err)
	}
	s := NewMarketCalendarService(&Deps{DataRoot: t.TempDir()})
	id := calendarHash([]byte(fixture.Files["manifest.json"]))
	dir := filepath.Join(s.root, "import", "bundles", id)
	if err := os.MkdirAll(dir, 0755); err != nil {
		t.Fatal(err)
	}
	var manifest officialObject
	if err := json.Unmarshal([]byte(fixture.Files["manifest.json"]), &manifest); err != nil {
		t.Fatal(err)
	}
	files := officialObject{}
	for _, f := range oa(manifest["files"]) {
		files[osText(oo(f)["path"])] = oo(f)["sha256"]
	}
	for name, contents := range fixture.Files {
		if err := os.WriteFile(filepath.Join(dir, name), []byte(contents), 0644); err != nil {
			t.Fatal(err)
		}
	}
	state := officialObject{"current": officialObject{"bundle": id, "generation_id": manifest["generation_id"], "downloaded_at": fixture.Now, "files": files}}
	if err := os.WriteFile(filepath.Join(s.root, "import/state.json"), oj(state), 0644); err != nil {
		t.Fatal(err)
	}
	b, err := s.importBundle()
	if err != nil {
		t.Fatal(err)
	}
	for _, tc := range fixture.Cases {
		p, _, err := b.projection(osText(tc["market"]), osText(tc["venue"]), osText(tc["date"]), fixture.Now)
		if tc["state"] == calendarUnverified {
			if err == nil {
				t.Fatalf("%v: admitted unverified row", tc)
			}
			continue
		}
		if err != nil || !oe(p["state"], tc["state"]) || !oe(oo(p["proof"])["source_grades"], tc["source_grades"]) ||
			osText(p["regular_break"]) != osText(tc["regular_break"]) ||
			!oe(append([]any{}, oa(oo(p["boundary_overrides"])["windows"])...), tc["windows"]) {
			t.Fatalf("projection failed %v: %v %v", tc, p, err)
		}
		if want, ok := tc["unverified_windows"]; ok && !oe(p["unverified_windows"], want) {
			t.Fatalf("%s: unverified windows %v, want %v", tc["date"], p["unverified_windows"], want)
		}
	}
	t.Logf("%d historical projection cases passed", len(fixture.Cases))
}
