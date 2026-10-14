package handlers

import (
	"bytes"
	"context"
	"fmt"
	"os"
	"path/filepath"
	"strings"
	"testing"
	"time"
)

func TestOfficialRepairHistoricalMode(t *testing.T) {
	root, parity := officialTestRoot(t)
	t.Setenv("IMAGE_REVISION", "c2-history")
	wire := oc(parity["wire"])
	wire["producer_revision"] = "c2-history"
	delete(wire, "generation_sha256")
	wire["generation_sha256"] = oh(wire)
	os.WriteFile(filepath.Join(root, "nxt-archiver/official-calendar.json"), oj(wire), 0644)
	shared := filepath.Join(root, "shared/market-calendar")
	os.MkdirAll(shared, 0755)
	e := marketCalendarLedgerEntry{Market: "kr", Venue: "krx", Date: "20160905", State: calendarConfirmedOpen, Basis: "confirmed", Source: "ls:kr-index-three-way-intersection", Proof: canonicalCalendarProof(marketCalendarProof{Kind: "ls_kr_index_three_way_intersection", SourceRefs: []string{"candle-store/index/krx/D/001.csv", "candle-store/index/krx/D/101.csv", "candle-store/index/krx/D/301.csv"}, SourceRowHashes: []string{"sample"}})}
	l := marketCalendarLedger{SchemaVersion: 2, WriterRevision: "n14-holiday-observation-writer-v1", Entries: []marketCalendarLedgerEntry{e}}
	os.WriteFile(filepath.Join(shared, "market-ledger.json"), oj(l), 0644)
	s := &MarketCalendarService{root: shared}
	_, before := s.MarketDateEntry("kr", "krx", "20160905")
	_, daysBefore := s.krDays()
	t.Logf("before date=%v krDays=%v", before, daysBefore)
	if before != nil || daysBefore != nil {
		t.Fatal("invalid baseline")
	}
	os.WriteFile(filepath.Join(shared, "nxt-cutover.json"), oj(officialObject{"schema_version": 4, "mode": "official", "producer_revision": "c2-history", "reader_revisions": officialObject{"rust": "c2-history", "go": "c2-history"}, "verified_at": "2026-10-14T00:00:00Z", "candle_slot_contract_sha256": func() string { c, _ := loadSlotContract(); return c.hash }(), "schedule_contract_sha256": officialScheduleHash(), "official_schema_sha256": officialSchemaHash()}), 0644)
	if _, err := readOfficialBinding(root, os.ReadFile); err != nil {
		t.Fatal(err)
	}
	if _, err := readOfficialCalendar(root, slotContractDir(), os.ReadFile); err != nil {
		t.Fatal(err)
	}
	_, after := s.MarketDateEntry("kr", "krx", "20160905")
	_, daysAfter := s.krDays()
	t.Logf("after date=%v krDays=%v", after, daysAfter)
	if after != nil || daysAfter != nil {
		t.Fatal("historical date/list lost", after, daysAfter)
	}
}

func TestOfficialRepairSpecialClockFreshness(t *testing.T) {
	root, parity := officialTestRoot(t)
	t.Setenv("IMAGE_REVISION", "c2-index")
	wire := oc(parity["wire"])
	wire["producer_revision"] = "c2-index"
	delete(wire, "generation_sha256")
	wire["generation_sha256"] = oh(wire)
	os.WriteFile(filepath.Join(root, "nxt-archiver/official-calendar.json"), oj(wire), 0644)
	c, err := readOfficialCalendar(root, slotContractDir(), os.ReadFile)
	if err != nil {
		t.Fatal(err)
	}
	now, _ := time.Parse(time.RFC3339, "2026-11-19T06:41:00Z")
	row := c.ledgerEntry("krx", "20261119", now)
	t.Logf("schedule state=%s admitted=%v windows=%d reason=%v", row.State, officialAdmitted(row), len(oa(row.Proof.Official.Entry["windows"])), row.Proof.Official.Entry["reason"])
	shared := filepath.Join(root, "shared/market-calendar")
	os.MkdirAll(shared, 0755)
	slot, _ := loadSlotContract()
	b := officialObject{"schema_version": 4, "mode": "official", "producer_revision": "c2-index", "reader_revisions": officialObject{"rust": "c2-index", "go": "c2-index"}, "verified_at": "2026-10-14T00:00:00Z", "candle_slot_contract_sha256": slot.hash, "schedule_contract_sha256": officialScheduleHash(), "official_schema_sha256": officialSchemaHash()}
	os.WriteFile(filepath.Join(shared, "nxt-cutover.json"), oj(b), 0644)
	os.WriteFile(filepath.Join(shared, "market-ledger.json"), oj(marketCalendarLedger{SchemaVersion: 3, Entries: []marketCalendarLedgerEntry{c.ledgerEntry("krx", "20261118", now), row}}), 0644)
	service := &MarketCalendarService{root: shared}
	boundary, err := latestConfirmedKRXTradingDay(context.Background(), &Deps{MarketCalendar: service}, now)
	t.Logf("freshness date=%s close=%v err=%v", boundary.Date, boundary.CloseAt, err)
	if err == nil && boundary.Date == "20261119" {
		t.Error("unknown special clock finalized at ordinary 15:30")
	}
}

func TestOfficialRepairStrictUTF8(t *testing.T) {
	root, p := officialTestRoot(t)
	wire := oc(p["wire"])
	source := oo(oo(wire["sources"])["krx-annual-2026"])
	raw, err := os.ReadFile(filepath.Join(root, "nxt-archiver/calendar-raw", osText(source["raw_sha256"])+".json"))
	if err != nil {
		t.Fatal(err)
	}
	start := bytes.Index(raw, []byte(`"holdy_nm":"`))
	if start < 0 {
		t.Fatal("fixture holiday field absent")
	}
	start += len(`"holdy_nm":"`)
	end := start + bytes.IndexByte(raw[start:], '"')
	raw = append(append(append([]byte{}, raw[:start]...), 0xff), raw[end:]...)
	h := calendarHash(raw)
	source["raw_sha256"] = h
	source["semantic_sha256"] = h
	os.WriteFile(filepath.Join(root, "nxt-archiver/calendar-raw", h+".json"), raw, 0644)
	delete(wire, "generation_sha256")
	wire["generation_sha256"] = oh(wire)
	os.WriteFile(filepath.Join(root, "nxt-archiver/official-calendar.json"), oj(wire), 0644)
	if _, err := readOfficialCalendar(root, slotContractDir(), os.ReadFile); err == nil {
		t.Fatal("rehash must not admit actual 0xff")
	}
}

// The caller supplies only the Root-approved, hash-verified offline copy.
func TestOfficialRepairCapturedHistory(t *testing.T) {
	capture := os.Getenv("P8_F1_HISTORY")
	if capture == "" {
		t.Skip("approved offline capture not supplied")
	}
	root, p := officialTestRoot(t)
	t.Setenv("IMAGE_REVISION", "c2-history")
	wire := oc(p["wire"])
	wire["producer_revision"] = "c2-history"
	delete(wire, "generation_sha256")
	wire["generation_sha256"] = oh(wire)
	os.WriteFile(filepath.Join(root, "nxt-archiver/official-calendar.json"), oj(wire), 0644)
	for _, name := range []string{"shared/market-calendar/market-ledger.json", "candle-store/index/krx/D/001.csv", "candle-store/index/krx/D/101.csv", "candle-store/index/krx/D/301.csv"} {
		raw, err := os.ReadFile(filepath.Join(capture, name))
		if err != nil {
			t.Fatal(err)
		}
		dest := filepath.Join(root, name)
		os.MkdirAll(filepath.Dir(dest), 0755)
		os.WriteFile(dest, raw, 0644)
	}
	shared := filepath.Join(root, "shared/market-calendar")
	s := &MarketCalendarService{root: shared}
	before, err := s.readMarketLedger()
	if err != nil {
		t.Fatal(err)
	}
	if len(before.Entries) != 2912 {
		t.Fatalf("capture count %d", len(before.Entries))
	}
	opens := 0
	for _, e := range before.Entries {
		checked, err := s.replayHolidayEntry(e, before.WriterRevision)
		if err != nil || !oe(checked, e) {
			t.Fatalf("legacy native replay %s err=%v", e.Date, err)
		}
		if _, err = s.MarketDateEntry("kr", "krx", e.Date); err != nil {
			t.Fatalf("before date %s: %v", e.Date, err)
		}
		if e.State == calendarConfirmedOpen {
			opens++
		}
	}
	slot, _ := loadSlotContract()
	b := officialObject{"schema_version": 4, "mode": "official", "producer_revision": "c2-history", "reader_revisions": officialObject{"rust": "c2-history", "go": "c2-history"}, "verified_at": "2026-10-14T00:00:00Z", "candle_slot_contract_sha256": slot.hash, "schedule_contract_sha256": officialScheduleHash(), "official_schema_sha256": officialSchemaHash()}
	os.WriteFile(filepath.Join(shared, "nxt-cutover.json"), oj(b), 0644)
	for _, e := range before.Entries {
		after, err := s.MarketDateEntry("kr", "krx", e.Date)
		if err != nil || !officialAdmitted(after) || (e.State == calendarConfirmedOpen) != (after.State == calendarRuleOpen || after.State == calendarConfirmedOpen) {
			t.Fatalf("direction/admission difference %s err=%v", e.Date, err)
		}
	}
	days, err := s.krDays()
	if err != nil || len(days) != 2912 {
		t.Fatalf("after list count=%d err=%v", len(days), err)
	}
	t.Logf("native_raw_replayed=2912 before_after_date_admissible=2912 open=%d closed=%d differences=0", opens, 2912-opens)
}

func TestOfficialRepairAuxiliaryReplace(t *testing.T) {
	root, p := officialTestRoot(t)
	t.Setenv("IMAGE_REVISION", "c2-test")
	wire := oc(p["wire"])
	wire["producer_revision"] = "c2-test"
	delete(wire, "generation_sha256")
	wire["generation_sha256"] = oh(wire)
	os.WriteFile(filepath.Join(root, "nxt-archiver/official-calendar.json"), oj(wire), 0644)
	c, err := readOfficialCalendar(root, slotContractDir(), os.ReadFile)
	if err != nil {
		t.Fatal(err)
	}
	shared := filepath.Join(root, "shared/market-calendar")
	os.MkdirAll(shared, 0755)
	slot, _ := loadSlotContract()
	os.WriteFile(filepath.Join(shared, "nxt-cutover.json"), oj(officialObject{"schema_version": 4, "mode": "official", "producer_revision": "c2-test", "reader_revisions": officialObject{"rust": "c2-test", "go": "c2-test"}, "verified_at": "2026-10-14T00:00:00Z", "candle_slot_contract_sha256": slot.hash, "schedule_contract_sha256": officialScheduleHash(), "official_schema_sha256": officialSchemaHash()}), 0644)
	refs := []string{"candle-store/index/krx/D/001.csv", "candle-store/index/krx/D/101.csv", "candle-store/index/krx/D/301.csv"}
	rows := ""
	entries := []marketCalendarLedgerEntry{}
	for _, day := range []string{"20261009", "20261013"} {
		date, _ := time.Parse("20060102", day)
		line := fmt.Sprintf("%d,1,1,1,1,1", date.Unix())
		rows += line + "\n"
		h := calendarHash([]byte(line))
		o := marketCalendarLedgerEntry{Market: "kr", Venue: "krx", Date: day, State: calendarConfirmedOpen, Basis: "confirmed", Source: "ls:kr-index-three-way-intersection", Proof: canonicalCalendarProof(marketCalendarProof{Kind: "ls_kr_index_three_way_intersection", SourceRefs: refs, SourceRowHashes: []string{h, h, h}})}
		e := c.ledgerEntry("krx", day, time.Now())
		e.Proof.Official.Observed = &o
		reconcileOfficialObservation(&e, o)
		entries = append(entries, e)
	}
	os.WriteFile(filepath.Join(shared, "market-ledger.json"), oj(marketCalendarLedger{SchemaVersion: 3, WriterRevision: "n14-holiday-observation-writer-v1", Entries: entries}), 0644)
	service := &MarketCalendarService{root: shared}
	for _, raw := range []string{rows, strings.ReplaceAll(rows, ",1,1,1,1,1", ",2,2,2,2,2"), "", rows} {
		for _, ref := range refs {
			path := filepath.Join(root, ref)
			os.MkdirAll(filepath.Dir(path), 0755)
			if raw == "" {
				os.Remove(path)
			} else {
				os.WriteFile(path, []byte(raw), 0644)
			}
		}
		if _, err := service.MarketDateEntry("kr", "krx", "20261013"); err != nil {
			t.Fatal("independent official agreement revoked", err)
		}
		if _, err := service.MarketDateEntry("kr", "krx", "20261009"); err == nil {
			t.Fatal("actual conflict escaped quarantine")
		}
	}
}

func TestOfficialRepairUnverifiedListIsolated(t *testing.T) {
	service := NewMarketCalendarService(&Deps{DataRoot: t.TempDir()})
	valid := marketCalendarLedgerEntry{Market: "kr", Venue: "krx", Date: "20160905", State: calendarConfirmedOpen, Source: "ls:kr-index-three-way-intersection"}
	valid.Proof.ProofID = "fixture-existing-proof"
	missing := marketCalendarLedgerEntry{Market: "kr", Venue: "krx", Date: "20150907", State: calendarUnverified}
	if err := writeCalendarAtomic(service.root+"/market-ledger.json", marketCalendarLedger{SchemaVersion: 2, Entries: []marketCalendarLedgerEntry{missing, valid}}); err != nil {
		t.Fatal(err)
	}
	days, err := service.krDays()
	if err != nil || len(days) != 1 || days[0].Date != "20160905" {
		t.Fatalf("unverified coordinate erased valid list: %v %v", days, err)
	}
}
