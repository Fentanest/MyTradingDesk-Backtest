package handlers

// Cross-language fixtures bind the proof format and reader-first transition.
import (
	"encoding/json"
	"os"
	"path/filepath"
	"strings"
	"testing"
	"time"
)

func boundaryFixtures(t *testing.T) []marketCalendarLedgerEntry {
	t.Helper()
	raw, e := os.ReadFile(filepath.Join(slotContractDir(), "fixtures/nxt-calendar/boundary-fixtures.json"))
	if e != nil {
		t.Fatal(e)
	}
	var entries []marketCalendarLedgerEntry
	if e = json.Unmarshal(raw, &entries); e != nil {
		t.Fatal(e)
	}
	return entries
}
func TestCalendarBoundaryFixturesCanonicalAndMismatch(t *testing.T) {
	c, e := loadSlotContract()
	if e != nil {
		t.Fatal(e)
	}
	for _, entry := range boundaryFixtures(t) {
		if e = c.validate(entry); e != nil {
			t.Fatal(e)
		}
		// N2 changed projection metadata without changing the proof vocabulary.
		// Both the rollback writer revision and current artifact revision remain
		// readable during the reader-first transition.
		current := *entry.BoundaryOverrides
		current.ContractSHA256 = c.hash
		current.ProofID = boundaryProofID(entry.Market, entry.Venue, entry.Date, &current, entry.Proof.SourceRefs, entry.Proof.SourceRowHashes)
		entry.BoundaryOverrides = &current
		if e = c.validate(entry); e != nil {
			t.Fatal(e)
		}
		b := *entry.BoundaryOverrides
		b.ContractSHA256 = "mismatch"
		entry.BoundaryOverrides = &b
		if e = c.validate(entry); e == nil || e.Error() != "contract_mismatch" {
			t.Fatal(e)
		}
	}
	entry := boundaryFixtures(t)[0]
	b := entry.BoundaryOverrides
	id := boundaryProofID(entry.Market, entry.Venue, entry.Date, b, entry.Proof.SourceRefs, entry.Proof.SourceRowHashes)
	refs := append([]string(nil), entry.Proof.SourceRefs...)
	hashes := append([]string(nil), entry.Proof.SourceRowHashes...)
	for i, j := 0, len(refs)-1; i < j; i, j = i+1, j-1 {
		refs[i], refs[j] = refs[j], refs[i]
		hashes[i], hashes[j] = hashes[j], hashes[i]
	}
	if boundaryProofID(entry.Market, entry.Venue, entry.Date, b, refs, hashes) != id {
		t.Fatal("pair sort changed proof")
	}
	b.Windows[1].Start = "14:00:00"
	b.ProofID = boundaryProofID(entry.Market, entry.Venue, entry.Date, b, refs, hashes)
	if e = c.validate(entry); e == nil {
		t.Fatal("overlap accepted")
	}
}

func TestCalendarLegacyKRXSuppressionVocabularySwitchesAtEffectiveDate(t *testing.T) {
	c, err := loadSlotContract()
	if err != nil {
		t.Fatal(err)
	}
	validate := func(date, suppressed string) error {
		entry := marketCalendarLedgerEntry{
			Market: "kr",
			Venue:  "krx",
			Date:   date,
			State:  calendarConfirmedOpen,
			Proof: marketCalendarProof{
				SourceRefs:      []string{"fixture"},
				SourceRowHashes: []string{strings.Repeat("0", 64)},
			},
			BoundaryOverrides: &boundaryOverrides{
				SuppressedWindows: []string{suppressed},
				Timezone:          "Asia/Seoul",
				Windows: []boundaryWindow{{
					WindowCode: "regular",
					Start:      "09:00:00",
					End:        "15:20:00",
				}},
				ContractSHA256: c.BoundaryProofCompatibility.WriteSHA256,
			},
		}
		entry.BoundaryOverrides.ProofID = boundaryProofID(
			entry.Market,
			entry.Venue,
			entry.Date,
			entry.BoundaryOverrides,
			entry.Proof.SourceRefs,
			entry.Proof.SourceRowHashes,
		)
		return c.validate(entry)
	}
	if err = validate("20260911", "post_offhours_single"); err != nil {
		t.Fatal(err)
	}
	if err = validate("20260911", "krx_aftermarket"); err == nil {
		t.Fatal("pre-effective proof accepted the current KRX vocabulary")
	}
	if err = validate("20260914", "post_offhours_single"); err == nil {
		t.Fatal("effective proof accepted the legacy KRX vocabulary")
	}
	if err = validate("20260914", "krx_aftermarket"); err != nil {
		t.Fatal(err)
	}
}

func TestCalendarContractRejectsDuplicateAndInvalidMerges(t *testing.T) {
	dir := t.TempDir()
	for _, name := range []string{"domestic-session-contract.json", "us-session-contract.json"} {
		raw, e := os.ReadFile(filepath.Join(slotContractDir(), name))
		if e != nil {
			t.Fatal(e)
		}
		if e = os.WriteFile(filepath.Join(dir, name), raw, 0600); e != nil {
			t.Fatal(e)
		}
	}
	raw, e := os.ReadFile(filepath.Join(slotContractDir(), "candle-slot-contract.json"))
	if e != nil {
		t.Fatal(e)
	}
	for _, kind := range []string{"duplicate", "missing-source", "wrong-activity", "wrong-target"} {
		var c slotContract
		if e = json.Unmarshal(raw, &c); e != nil {
			t.Fatal(e)
		}
		w := c.Windows["krx"]
		switch kind {
		case "duplicate":
			extra := w[2]
			extra.Code = "duplicate"
			w = append(w, extra)
		case "missing-source":
			w[0].SourceWindowRef = "missing"
		case "wrong-activity":
			w[0].SourceWindowRef = "regular"
		case "wrong-target":
			w[0].MergeTarget = "closing_auction"
		}
		c.Windows["krx"] = w
		bad, _ := json.Marshal(c)
		os.WriteFile(filepath.Join(dir, "candle-slot-contract.json"), bad, 0600)
		if _, e = readSlotContract(dir); e == nil {
			t.Fatalf("accepted %s", kind)
		}
	}
}
func TestCalendarDualReadSparseV1WriterAndCutover(t *testing.T) {
	root := t.TempDir()
	s := &MarketCalendarService{root: root}
	fixture := boundaryFixtures(t)[0]
	for _, version := range []int{1, 2} {
		ledger := marketCalendarLedger{SchemaVersion: version, Entries: []marketCalendarLedgerEntry{fixture}}
		if e := writeCalendarAtomic(filepath.Join(root, "market-ledger.json"), ledger); e != nil {
			t.Fatal(e)
		}
		read, e := s.readMarketLedger()
		if e != nil {
			t.Fatal(e)
		}
		if (read.Entries[0].BoundaryOverrides == nil) != (version == 1) {
			t.Fatal("v1 must ignore boundary extension")
		}
		// The previous field-only struct tolerates new fields (no DisallowUnknownFields).
		raw, _ := json.Marshal(ledger)
		var legacy struct {
			SchemaVersion int `json:"schema_version"`
			Entries       []struct {
				Date string `json:"date"`
			} `json:"entries"`
		}
		if e = json.Unmarshal(raw, &legacy); e != nil || legacy.Entries[0].Date != fixture.Date {
			t.Fatal(e)
		}
	}
	rec := newCalendarProviderRecord("fixture", "kr", "nxt", "20250304", "none", "none", nil, time.Now())
	rec.BoundaryOverrides = fixture.BoundaryOverrides
	if e := s.persistRecord("fixture", rec, nil); e != nil {
		t.Fatal(e)
	}
	raw, e := os.ReadFile(s.recordPath("fixture", rec.Date))
	if e != nil {
		t.Fatal(e)
	}
	if PROVIDER_CACHE_WRITE_VERSION == 1 && strings.Contains(string(raw), "boundary_overrides") {
		t.Fatal("v2 field leaked through v1 writer")
	}
	for _, version := range []int{1, 2} {
		rec.SchemaVersion = version
		if e := writeCalendarAtomic(s.recordPath("fixture", rec.Date), rec); e != nil {
			t.Fatal(e)
		}
		if _, e := s.readRecord("fixture", rec.Date); e != nil {
			t.Fatal(e)
		}
	}
	if _, e = s.MarketDateEntry("kr", "nxt", fixture.Date); e == nil || e.Error() != "nxt_calendar_unready" {
		t.Fatal(e)
	}
	t.Setenv("IMAGE_REVISION", "test-revision")
	contract, e := loadSlotContract()
	if e != nil {
		t.Fatal(e)
	}
	c := nxtCutover{Watermark: "20250304", VerifiedAt: time.Now().UTC().Format(time.RFC3339), WalkIDs: []string{"walk"}, SchemaVersion: 2, ContractSHA256: contract.hash}
	c.ReaderRevisions.Rust = "test-revision"
	c.ReaderRevisions.Go = "test-revision"
	if e = writeCalendarAtomic(filepath.Join(root, "nxt-cutover.json"), c); e != nil {
		t.Fatal(e)
	}
	if _, e = s.MarketDateEntry("kr", "nxt", fixture.Date); e == nil || e.Error() != "nxt_calendar_unready" {
		t.Fatalf("schema 2 must stay preserved but unready: %v", e)
	}
	c.SchemaVersion = 3
	if e = writeCalendarAtomic(filepath.Join(root, "nxt-cutover.json"), c); e != nil {
		t.Fatal(e)
	}
	if _, e = s.MarketDateEntry("kr", "nxt", fixture.Date); e != nil {
		t.Fatal(e)
	}
	if _, e = s.MarketDateEntry("kr", "nxt", "20250305"); e == nil || e.Error() != "nxt_calendar_unready" {
		t.Fatal(e)
	}
	c.ReaderRevisions.Go = "old"
	writeCalendarAtomic(filepath.Join(root, "nxt-cutover.json"), c)
	if _, e = s.MarketDateEntry("kr", "nxt", fixture.Date); e == nil {
		t.Fatal("mismatched reader admitted")
	}
}

func TestCalendarLegacyOpenDatesDoNotInventBoundaryHistory(t *testing.T) {
	s := &MarketCalendarService{root: t.TempDir()}
	for _, axis := range [][2]string{{"kr", "krx"}, {"us", "regular"}} {
		entry := boundaryFixtures(t)[0]
		entry.Market, entry.Venue = axis[0], axis[1]
		entry.BoundaryOverrides = nil
		if err := writeCalendarAtomic(filepath.Join(s.root, "market-ledger.json"), marketCalendarLedger{SchemaVersion: 2, Entries: []marketCalendarLedgerEntry{entry}}); err != nil {
			t.Fatal(err)
		}
		if _, err := s.MarketDateEntry(axis[0], axis[1], entry.Date); err != nil {
			t.Fatal(err)
		}
		if _, err := s.MarketBoundaryEntry(axis[0], axis[1], entry.Date); err == nil || err.Error() != "boundary_history_unverified" {
			t.Fatal(err)
		}
	}
}

func TestKrxRuleProjectionDoesNotConfirmHistoricalCandle(t *testing.T) {
	raw, err := os.ReadFile(filepath.Join(slotContractDir(), "fixtures/nxt-calendar/krx-rule-projection-fixture.json"))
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
	if err = writeCalendarAtomic(filepath.Join(service.root, "market-ledger.json"), marketCalendarLedger{SchemaVersion: 2, Entries: packet.Entries}); err != nil {
		t.Fatal(err)
	}
	if _, err = service.MarketDateEntry("kr", "krx", "20260907"); err == nil {
		t.Fatal("rule projection confirmed a historical candle")
	}
}

func TestRuleProjectedCalendarIsLiveOnlyAndBasisIsBound(t *testing.T) {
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
	s := &MarketCalendarService{root: t.TempDir()}
	if err = writeCalendarAtomic(filepath.Join(s.root, "market-ledger.json"), marketCalendarLedger{SchemaVersion: 2, Entries: packet.Entries}); err != nil {
		t.Fatal(err)
	}
	open, err := s.MarketLiveEntry("kr", "nxt", "20260907")
	if err != nil || open.State != calendarRuleOpen || open.Basis != "rule_projected" {
		t.Fatalf("%+v %v", open, err)
	}
	closed, err := s.MarketLiveEntry("kr", "nxt", "20260906")
	if err != nil || closed.State != calendarRuleClosed {
		t.Fatal(closed, err)
	}
	if _, err = s.MarketLiveEntry("kr", "krx", "20260907"); err == nil {
		t.Fatal("missing KRX raw opened KRX")
	}
	if _, err = s.MarketDateEntry("kr", "nxt", "20260907"); err == nil {
		t.Fatal("rule projection crossed historical C gate")
	}
	for i := range packet.Entries {
		packet.Entries[i].Basis = "confirmed"
	}
	writeCalendarAtomic(filepath.Join(s.root, "market-ledger.json"), marketCalendarLedger{SchemaVersion: 2, Entries: packet.Entries})
	if _, err = s.MarketLiveEntry("kr", "nxt", "20260907"); err == nil {
		t.Fatal("wrong basis accepted")
	}
}
