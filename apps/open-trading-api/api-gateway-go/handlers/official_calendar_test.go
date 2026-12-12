package handlers

import (
	"encoding/json"
	"os"
	"path/filepath"
	"sync"
	"testing"
	"time"
)

// officialFixtureFiles is the parsed parity fixture, serialized wire bytes, and
// raw source assets. Loading it costs a 3.6 MB parity.json decode plus a 15 MB
// asset copy per call, so parse once per test process; each test still gets its
// own t.TempDir() populated from the cached bytes.
type officialFixtureFiles struct {
	parity officialObject
	wire   []byte
	assets [][2]string // sha256, raw bytes
}

var (
	officialFixtureOnce sync.Once
	officialFixtureData *officialFixtureFiles
	officialFixtureErr  error
)

func loadOfficialFixture() (*officialFixtureFiles, error) {
	officialFixtureOnce.Do(func() {
		dir := filepath.Join(slotContractDir(), "fixtures/official-calendar")
		raw, err := os.ReadFile(filepath.Join(dir, "parity.json"))
		if err != nil {
			officialFixtureErr = err
			return
		}
		var p officialObject
		if err := json.Unmarshal(raw, &p); err != nil {
			officialFixtureErr = err
			return
		}
		var manifest officialObject
		raw, err = os.ReadFile(filepath.Join(dir, "source-manifest.json"))
		if err != nil {
			officialFixtureErr = err
			return
		}
		if err := json.Unmarshal(raw, &manifest); err != nil {
			officialFixtureErr = err
			return
		}
		fixture := &officialFixtureFiles{parity: p, wire: oj(p["wire"])}
		for _, v := range oa(manifest["assets"]) {
			s := oo(v)
			raw, err := os.ReadFile(filepath.Join(dir, osText(s["path"])))
			if err != nil {
				officialFixtureErr = err
				return
			}
			fixture.assets = append(fixture.assets, [2]string{osText(s["sha256"]), string(raw)})
		}
		officialFixtureData = fixture
	})
	return officialFixtureData, officialFixtureErr
}

func officialTestRoot(t *testing.T) (string, officialObject) {
	t.Helper()
	fixture, err := loadOfficialFixture()
	if err != nil {
		t.Fatal(err)
	}
	root := t.TempDir()
	archive := filepath.Join(root, "nxt-archiver")
	if err := os.MkdirAll(filepath.Join(archive, "calendar-raw"), 0755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(archive, "official-calendar.json"), fixture.wire, 0644); err != nil {
		t.Fatal(err)
	}
	for _, asset := range fixture.assets {
		if err := os.WriteFile(filepath.Join(archive, "calendar-raw", asset[0]+".json"), []byte(asset[1]), 0644); err != nil {
			t.Fatal(err)
		}
	}
	return root, fixture.parity
}

func TestOfficialReaderReadinessLabelsLegacyWithoutChangingC1Status(t *testing.T) {
	root, fixture := officialTestRoot(t)
	result := officialReaderReadiness(root)
	if result["reader"] != "legacy-c1" || result["deprecated"] != true ||
		result["status"] != "binding_required" || result["generation_sha256"] != oo(fixture["wire"])["generation_sha256"] {
		t.Fatalf("C1 cutover status/generation or legacy label changed: %v", result)
	}
	if err := os.Remove(filepath.Join(root, "nxt-archiver", "official-calendar.json")); err != nil {
		t.Fatal(err)
	}
	result = officialReaderReadiness(root)
	if result["reader"] != "legacy-c1" || result["deprecated"] != true ||
		result["status"] != "input_unavailable" || osText(result["reason"]) == "" {
		t.Fatalf("missing C1 input must remain a labeled legacy diagnostic: %v", result)
	}
}

func TestOfficialCalendarC1Parity(t *testing.T) {
	if got := plainOfficial("<b>&copy;&NotEqualTilde;&#x80;&#1;</b><unfinished"); got != "©≂̸€ <unfinished" {
		t.Fatalf("C1 HTML semantic parity: %q", got)
	}
	root, p := officialTestRoot(t)
	c, e := readOfficialCalendar(root, slotContractDir(), os.ReadFile)
	if e != nil {
		t.Fatal(e)
	}
	sample := oo(p["canonical_sample"])
	if oh(sample["value"]) != sample["sha256"] {
		t.Fatal("canonical hash")
	}
	for _, v := range oa(p["cases"]) {
		v := oo(v)
		r := c.entries[[2]string{osText(v["venue"]), osText(v["date"])}]
		for key, want := range oo(v["expected"]) {
			if !oe(r[key], want) {
				t.Fatalf("%v %s: %v != %v", v["date"], key, r[key], want)
			}
		}
	}
	for _, v := range oa(p["read_cases"]) {
		v := oo(v)
		now, _ := time.Parse(time.RFC3339Nano, osText(v["now"]))
		if got := c.decision(osText(v["venue"]), osText(v["date"]), now); !oe(got, v["expected"]) {
			t.Fatalf("decision %s != %s", oj(got), oj(v["expected"]))
		}
	}
	// Re-signing a fabricated proof never changes the independently replayed row.
	wire := oc(p["wire"])
	oo(oa(wire["entries"])[0])["state"] = "confirmed_open"
	delete(wire, "generation_sha256")
	wire["generation_sha256"] = oh(wire)
	_ = os.WriteFile(filepath.Join(root, "nxt-archiver/official-calendar.json"), oj(wire), 0644)
	if _, e = readOfficialCalendar(root, slotContractDir(), os.ReadFile); e == nil {
		t.Fatal("forged entry admitted")
	}
}

func TestOfficialCalendarGenerationAheadOfLedger(t *testing.T) {
	root, p := officialTestRoot(t)
	wire := oc(p["wire"])
	rev := osText(wire["producer_revision"])
	t.Setenv("IMAGE_REVISION", rev)
	write := func(path string, v any) {
		t.Helper()
		if err := os.WriteFile(path, oj(v), 0644); err != nil {
			t.Fatal(err)
		}
	}
	load := func() *officialCalendar {
		t.Helper()
		c, err := readOfficialCalendar(root, slotContractDir(), os.ReadFile)
		if err != nil {
			t.Fatal(err)
		}
		return c
	}
	shared := filepath.Join(root, "shared/market-calendar")
	if err := os.MkdirAll(shared, 0755); err != nil {
		t.Fatal(err)
	}
	slot, _ := loadSlotContract()
	write(filepath.Join(shared, "nxt-cutover.json"), officialObject{"schema_version": 4, "mode": "official", "producer_revision": rev, "reader_revisions": officialObject{"rust": rev, "go": rev}, "verified_at": "2026-10-14T00:00:00Z", "candle_slot_contract_sha256": slot.hash, "schedule_contract_sha256": officialScheduleHash(), "official_schema_sha256": officialSchemaHash()})
	c := load()
	old := marketCalendarLedger{SchemaVersion: 3, Entries: []marketCalendarLedgerEntry{c.ledgerEntry("krx", "20261013", time.Now()), c.ledgerEntry("nxt", "20261013", time.Now())}}
	ledgerPath := filepath.Join(shared, "market-ledger.json")
	write(ledgerPath, old)
	service := &MarketCalendarService{root: shared}
	if _, err := service.MarketDateEntry("kr", "krx", "20261013"); err != nil {
		t.Fatal(err)
	}
	// Publish G2 with refreshed KRX verification; NXT's entry is unchanged.
	for _, v := range oo(wire["sources"]) {
		s := oo(v)
		if oo(s["scope"])["venue"] == "krx" {
			s["verified_at"] = "2026-10-15T00:00:00Z"
		}
	}
	for _, v := range oa(wire["entries"]) {
		r := oo(v)
		if r["venue"] == "krx" && r["proof"] != nil {
			proof := oo(r["proof"])
			proof["last_verified_at"] = "2026-10-15T00:00:00Z"
			delete(proof, "proof_sha256")
			proof["proof_sha256"] = oh(r)
		}
	}
	delete(wire, "generation_sha256")
	wire["generation_sha256"] = oh(wire)
	write(filepath.Join(root, "nxt-archiver/official-calendar.json"), wire)
	current := load()
	if oe(old.Entries[0].Proof.Official.Entry, current.entries[[2]string{"krx", "20261013"}]) || !oe(old.Entries[1].Proof.Official.Entry, current.entries[[2]string{"nxt", "20261013"}]) {
		t.Fatal("fixture must change KRX proof and preserve NXT entry")
	}
	projected := marketCalendarLedger{SchemaVersion: 3}
	for _, venue := range []string{"krx", "nxt"} {
		want := current.ledgerEntry(venue, "20261013", time.Now())
		got, err := service.MarketDateEntry("kr", venue, "20261013")
		if err != nil || !officialAdmitted(got) || !oe(got, want) {
			t.Fatalf("%s lost current authority while ledger is G1: %v", venue, err)
		}
		projected.Entries = append(projected.Entries, want)
	}
	// G2 writer catch-up must produce exactly the same reader result.
	write(ledgerPath, projected)
	for _, want := range projected.Entries {
		got, err := service.MarketDateEntry("kr", want.Venue, want.Date)
		if err != nil || !oe(got, want) {
			t.Fatal("writer catch-up changed the reader result", err)
		}
	}
	// Neither same-generation tampering nor malformed/marked G1 is repairable.
	for _, input := range []marketCalendarLedger{projected, old} {
		bad := cloneMarketLedger(input)
		bad.Entries[0].Proof.ProofID = "tampered"
		write(ledgerPath, bad)
		if _, err := service.MarketDateEntry("kr", "krx", "20261013"); err == nil {
			t.Fatal("tampered ledger admitted")
		}
	}
	marked := cloneMarketLedger(old)
	marked.Entries[0].Source = "official:conflict"
	write(ledgerPath, marked)
	if _, err := service.MarketDateEntry("kr", "krx", "20261013"); err == nil {
		t.Fatal("stored conflict repaired by generation change")
	}
	write(ledgerPath, old)
	h := osText(oo(oo(wire["sources"])["krx-annual-2026"])["raw_sha256"])
	if err := os.WriteFile(filepath.Join(root, "nxt-archiver/calendar-raw", h+".json"), []byte("tampered"), 0644); err != nil {
		t.Fatal(err)
	}
	if _, err := service.MarketDateEntry("kr", "krx", "20261013"); err == nil {
		t.Fatal("G1 ledger hid damaged current raw")
	}
}

func TestOfficialCalendarReaderBindingAndRaw(t *testing.T) {
	root, p := officialTestRoot(t)
	t.Setenv("IMAGE_REVISION", "c2-test")
	wire := oc(p["wire"])
	wire["producer_revision"] = "c2-test"
	delete(wire, "generation_sha256")
	wire["generation_sha256"] = oh(wire)
	archive := filepath.Join(root, "nxt-archiver")
	_ = os.WriteFile(filepath.Join(archive, "official-calendar.json"), oj(wire), 0644)
	now, _ := time.Parse(time.RFC3339, "2026-10-18T00:00:00Z")
	c, err := readOfficialCalendar(root, slotContractDir(), os.ReadFile)
	if err != nil {
		t.Fatal(err)
	}
	official := c.ledgerEntry("nxt", "20261013", now)
	observed := official
	observed.Proof = canonicalCalendarProof(marketCalendarProof{Kind: "legacy-boundary"})
	observed.State = calendarConfirmedOpen
	h := osText(oo(oo(wire["sources"])["rules_pdf.pdf"])["raw_sha256"])
	observed.Proof.SourceRefs = []string{"nxt-archiver/calendar-raw/" + h + ".json"}
	observed.Proof.SourceRowHashes = []string{h}
	slot, _ := loadSlotContract()
	b := &boundaryOverrides{Timezone: "Asia/Seoul", ContractSHA256: slot.hash}
	_ = json.Unmarshal(oj(official.Proof.Official.Entry["windows"]), &b.Windows)
	b.ProofID = boundaryProofID("kr", "nxt", official.Date, b, observed.Proof.SourceRefs, observed.Proof.SourceRowHashes)
	observed.BoundaryOverrides = b
	if officialClockConflict(official, observed) {
		t.Fatal("matching clock rejected")
	}
	b.Windows[0].Start = "08:01:00"
	b.ProofID = boundaryProofID("kr", "nxt", official.Date, b, observed.Proof.SourceRefs, observed.Proof.SourceRowHashes)
	if !officialClockConflict(official, observed) {
		t.Fatal("incompatible observed clock not quarantined")
	}
	shared := filepath.Join(root, "shared/market-calendar")
	_ = os.MkdirAll(shared, 0755)
	contract, _ := loadSlotContract()
	binding := officialObject{"schema_version": 4, "mode": "official", "producer_revision": "c2-test", "reader_revisions": officialObject{"rust": "c2-test", "go": "c2-test"}, "verified_at": now.Format(time.RFC3339), "candle_slot_contract_sha256": contract.hash, "schedule_contract_sha256": officialScheduleHash(), "official_schema_sha256": officialSchemaHash()}
	_ = os.WriteFile(filepath.Join(shared, "nxt-cutover.json"), oj(binding), 0644)
	ledger := marketCalendarLedger{SchemaVersion: 3, Entries: []marketCalendarLedgerEntry{c.ledgerEntry("nxt", "20261013", now), c.ledgerEntry("nxt", "20261119", now), c.ledgerEntry("krx", "20261013", now)}}
	_ = os.WriteFile(filepath.Join(shared, "market-ledger.json"), oj(ledger), 0644)
	service := &MarketCalendarService{root: shared}
	for _, keys := range [][2]string{{"", ""}, {"fixture-ls", ""}, {"", "fixture-kis"}} {
		t.Setenv("LS_APP_KEY", keys[0])
		t.Setenv("KIS_APP_KEY", keys[1])
		e, err := service.MarketDateEntry("kr", "nxt", "20261013")
		if err != nil || e.State != calendarRuleOpen || !officialAdmitted(e) {
			t.Fatalf("reader: %v %v", e, err)
		}
	}
	returned, _ := service.MarketDateEntry("kr", "nxt", "20261013")
	returned.Proof.Official.Entry["windows"] = []any{}
	again, _ := service.MarketDateEntry("kr", "nxt", "20261013")
	if len(oa(again.Proof.Official.Entry["windows"])) == 0 {
		t.Fatal("caller mutated cached official authority")
	}
	if _, err = service.MarketBoundaryEntry("kr", "nxt", "20261119"); err == nil {
		t.Fatal("known special clock admitted")
	}
	days, err := service.krDays()
	if err != nil || len(days) != 1 || days[0].OpenYN != "Y" {
		t.Fatalf("KR consumer %v %v", days, err)
	}
	// Native admission marker must be lost in a wire round trip.
	var forged marketCalendarLedgerEntry
	_ = json.Unmarshal(oj(ledger.Entries[0]), &forged)
	if officialAdmitted(forged) {
		t.Fatal("wire marker trusted")
	}
	binding["reader_revisions"] = officialObject{"rust": "other", "go": "c2-test"}
	_ = os.WriteFile(filepath.Join(shared, "nxt-cutover.json"), oj(binding), 0644)
	if _, err = service.MarketDateEntry("kr", "nxt", "20261013"); err == nil {
		t.Fatal("wrong revision admitted")
	}
	binding["reader_revisions"] = officialObject{"rust": "c2-test", "go": "c2-test"}
	_ = os.WriteFile(filepath.Join(shared, "nxt-cutover.json"), oj(binding), 0644)
	h = osText(oo(oo(wire["sources"])["rules_pdf.pdf"])["raw_sha256"])
	_ = os.Remove(filepath.Join(archive, "calendar-raw", h+".json"))
	if _, err = service.MarketDateEntry("kr", "nxt", "20261013"); err == nil {
		t.Fatal("missing raw cached as authority")
	}
	if _, err = service.MarketDateEntry("kr", "krx", "20261013"); err != nil {
		t.Fatalf("unrelated KRX lost on NXT raw failure: %v", err)
	}
	ledger.SchemaVersion = 2
	_ = os.WriteFile(filepath.Join(shared, "market-ledger.json"), oj(ledger), 0644)
	if _, err = service.readMarketLedger(); err == nil {
		t.Fatal("official proof in legacy ledger admitted")
	}
}

func TestOfficialNXTHistoricalClockBoundaryReader(t *testing.T) {
	root, p := officialTestRoot(t)
	wire := oo(p["wire"])
	rev := osText(wire["producer_revision"])
	t.Setenv("IMAGE_REVISION", rev)
	now, _ := time.Parse(time.RFC3339, "2026-10-18T00:00:00Z")
	c, err := readOfficialCalendar(root, slotContractDir(), os.ReadFile)
	if err != nil {
		t.Fatal(err)
	}
	shared := filepath.Join(root, "shared/market-calendar")
	if err = os.MkdirAll(shared, 0755); err != nil {
		t.Fatal(err)
	}
	contract, _ := loadSlotContract()
	binding := officialObject{"schema_version": 4, "mode": "official", "producer_revision": rev, "reader_revisions": officialObject{"rust": rev, "go": rev}, "verified_at": now.Format(time.RFC3339), "candle_slot_contract_sha256": contract.hash, "schedule_contract_sha256": officialScheduleHash(), "official_schema_sha256": officialSchemaHash()}
	if err = os.WriteFile(filepath.Join(shared, "nxt-cutover.json"), oj(binding), 0644); err != nil {
		t.Fatal(err)
	}
	entries := []marketCalendarLedgerEntry{}
	for _, day := range []string{"20250307", "20250331", "20250818", "20261013"} {
		entries = append(entries, c.ledgerEntry("nxt", day, now))
	}
	if err = os.WriteFile(filepath.Join(shared, "market-ledger.json"), oj(marketCalendarLedger{SchemaVersion: 3, WriterRevision: finnhubHolidayWriterRevision, Entries: entries}), 0644); err != nil {
		t.Fatal(err)
	}
	service := &MarketCalendarService{root: shared}
	for _, day := range []string{"20250307", "20250331", "20261013"} {
		e, err := service.MarketBoundaryEntry("kr", "nxt", day)
		if err != nil {
			t.Fatalf("%s: %v", day, err)
		}
		ws := oa(e.Proof.Official.Entry["windows"])
		if len(ws) != 3 || oo(ws[1])["start"] != "09:00:30" || oo(ws[2])["start"] != "15:40:00" || oo(ws[2])["end"] != "20:00:00" {
			t.Fatalf("%s clocks: %v", day, ws)
		}
	}
	if _, err = service.MarketBoundaryEntry("kr", "nxt", "20250818"); err == nil {
		t.Fatal("unreviewed historical edition admitted")
	}
	h := osText(oo(oo(wire["sources"])["nxt-bylaw-amend-250325"])["raw_sha256"])
	if err = os.Remove(filepath.Join(root, "nxt-archiver/calendar-raw", h+".json")); err != nil {
		t.Fatal(err)
	}
	if _, err = service.MarketBoundaryEntry("kr", "nxt", "20250307"); err == nil {
		t.Fatal("missing historical amendment admitted")
	}
	if _, err = service.MarketBoundaryEntry("kr", "nxt", "20250331"); err != nil {
		t.Fatalf("unaffected March edition: %v", err)
	}
	if _, err = service.MarketBoundaryEntry("kr", "nxt", "20261013"); err != nil {
		t.Fatalf("unaffected current edition: %v", err)
	}
}
