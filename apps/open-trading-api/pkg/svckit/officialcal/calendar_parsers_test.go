package officialcal

import (
	"errors"
	"net/http"
	"testing"
	"time"
)

func TestCalendarParserHelpers(t *testing.T) {
	loc, _ := time.LoadLocation("America/New_York")
	before := time.Date(2026, 7, 3, 20, 9, 0, 0, loc)
	if got := USCalendarSettledDate(before); got != "20260702" {
		t.Fatalf("USCalendarSettledDate before 20:10 = %q, want 20260702", got)
	}
	after := time.Date(2026, 7, 3, 20, 10, 0, 0, loc)
	if got := USCalendarSettledDate(after); got != "20260703" {
		t.Fatalf("USCalendarSettledDate at 20:10 = %q, want 20260703", got)
	}

	if !CursorAllNines("99999999") || CursorAllNines("99999") || CursorAllNines("99999a") {
		t.Fatalf("unexpected CursorAllNines result")
	}
	if !CalendarPositivePrice(map[string]any{"clos": "123.45"}, "clos") || CalendarPositivePrice(map[string]any{"clos": "0"}, "clos") {
		t.Fatalf("unexpected CalendarPositivePrice result")
	}
	if !StrictSortedYears([]int{2024, 2025, 2026}) || StrictSortedYears([]int{2025, 2025}) || StrictSortedYears([]int{1899}) {
		t.Fatalf("unexpected StrictSortedYears result")
	}
	if ParseCalendarTime("2026-07-03T12:00:00Z").IsZero() || !ParseCalendarTime("not-a-time").IsZero() {
		t.Fatalf("unexpected ParseCalendarTime result")
	}
	if got := StringMapAny(map[string]string{"a": "1"}); got["a"] != "1" {
		t.Fatalf("StringMapAny = %#v", got)
	}
}

func TestParseFinnhubAndProviderRecords(t *testing.T) {
	now := time.Date(2026, 7, 1, 0, 0, 0, 0, time.UTC)
	raw := []byte(`{"exchange":"US","timezone":"America/New_York","data":[{"eventName":"Independence Day","atDate":"2026-07-03","tradingHour":"09:30-13:00"}]}`)
	obs, cov, err := ParseFinnhubHolidayResponse(raw, now, "raw/ref", "resp-hash", "req-hash")
	if err != nil || len(obs) != 1 || len(cov.ObservedYears) != 1 || cov.ObservedYears[0] != 2026 {
		t.Fatalf("ParseFinnhubHolidayResponse failed: obs=%+v cov=%+v err=%v", obs, cov, err)
	}
	entry := obs["20260703"]
	if entry.Kind != "early_close" || entry.RegularCloseLocal == nil || *entry.RegularCloseLocal != "13:00" || entry.Proof.ProofID == "" {
		t.Fatalf("unexpected observation: %+v", entry)
	}

	rec := NewCalendarProviderRecord("kis", "us", "regular", "20260703", "/ep", "TR", map[string]string{"k": "v"}, now)
	if rec.SchemaVersion != ProviderCacheWriteVersion || len(rec.RequestHash) != 64 {
		t.Fatalf("unexpected provider record: %+v", rec)
	}
	hdr := http.Header{"X-Mtd-Http-Status": []string{"200"}, "Tr_cont": []string{"N"}}
	FillKISRecord(&rec, []byte(`{"rt_cd":"0","msg1":"ok"}`), hdr, nil)
	if rec.HTTPStatus != 200 || rec.ProviderCode != "0" {
		t.Fatalf("FillKISRecord = %+v", rec)
	}
	ParseUSKISResponse(&rec, []byte(`{"rt_cd":"0","output1":{},"output2":[{"xymd":"20260703","clos":"100.5"}]}`))
	if !rec.SchemaOK || !rec.Completed || rec.ExactPositiveRows != 1 {
		t.Fatalf("ParseUSKISResponse = %+v", rec)
	}

	lsRec := NewCalendarProviderRecord("ls", "us", "regular", "20260703", "/ep", "TR", map[string]string{}, now)
	FillLSRecord(&lsRec, []byte(`{}`), map[string]any{"rsp_cd": "00000", "_ls_transport": map[string]any{"http_status": 200}}, errors.New("boom"))
	if lsRec.ErrorClass != "provider_or_transport" || lsRec.HTTPStatus != 200 {
		t.Fatalf("FillLSRecord = %+v", lsRec)
	}

	krRec := NewCalendarProviderRecord("kis", "kr", "krx", "20260703", "/ep", "TR", map[string]string{}, now)
	ParseKRCalendarResponse(&krRec, []byte(`{}`), func([]byte) ([]CalendarDayEvidence, error) {
		return []CalendarDayEvidence{{Date: "20260703", OpenYN: "Y"}}, nil
	})
	if !krRec.SchemaOK || !krRec.Completed || len(krRec.Days) != 1 {
		t.Fatalf("ParseKRCalendarResponse = %+v", krRec)
	}
}

func TestProofAndEvidenceResolution(t *testing.T) {
	type dummyOfficial struct{ verified bool }
	off := &dummyOfficial{}
	proof := NewOfficialCalendarProof[struct{}, dummyOfficial](
		LedgerResolution{Verified: true, ProofKind: "official_kind", ProofID: "pid-1"},
		off,
		func(o *dummyOfficial) { o.verified = true },
	)
	if !off.verified || proof.ProofID != "pid-1" || proof.Kind != "official_kind" {
		t.Fatalf("NewOfficialCalendarProof = %+v, verified=%v", proof, off.verified)
	}

	p1 := ProviderCalendarProof[struct{}, dummyOfficial]("p", []string{"r1"}, []CalendarProviderRecord{{Provider: "kis", Date: "20260703", RequestHash: "h1"}})
	p2 := ProviderCalendarProof[struct{}, dummyOfficial]("p", []string{"r2"}, []CalendarProviderRecord{{Provider: "ls", Date: "20260703", RequestHash: "h2"}})
	combined := CombineCalendarProofs("merged", p1, p2)
	if !CalendarProofBound(p1, combined) || !CalendarProofBound(p2, combined) {
		t.Fatalf("expected p1 and p2 to be bound by combined proof")
	}
	if CalendarBasis(CalendarConfirmedOpen) != "confirmed" || CalendarBasis(CalendarRuleOpen) != "rule_projected" || CalendarBasis(CalendarUnverified) != CalendarUnverified {
		t.Fatalf("unexpected CalendarBasis")
	}

	resolved := ResolveCalendarEvidence([]CalendarLedgerEntry[struct{}, dummyOfficial]{
		{Market: "us", Venue: "regular", Date: "20260703", State: CalendarConfirmedOpen, Source: "s1", Proof: p1},
		{Market: "us", Venue: "regular", Date: "20260703", State: CalendarConfirmedClosed, Source: "s2", Proof: p2},
	})
	if resolved.State != CalendarUnverified || resolved.Proof.Kind != "calendar_evidence_conflict" {
		t.Fatalf("expected conflict resolution, got %+v", resolved)
	}

	inv := InvalidHolidayEntry(resolved)
	if inv.State != CalendarUnverified || inv.Source != "finnhub:invalid-holiday-observation" {
		t.Fatalf("unexpected InvalidHolidayEntry: %+v", inv)
	}
}
