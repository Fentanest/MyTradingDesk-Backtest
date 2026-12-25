package handlers

// C2: native replay of the frozen C1 published-schedule contract. Admission is
// local to these consumers; a wire kind/state is never an authority token.
import (
	"encoding/json"
	"fmt"
	"os"
	"path/filepath"
	"reflect"
	"sort"
	"strings"
	"time"

	"github.com/fentanest/mytradingdesk/pkg/svckit/officialcal"
)

type officialObject = officialcal.Object

func oo(v any) officialObject           { return officialcal.AsObject(v) }
func oa(v any) []any                    { return officialcal.AsArray(v) }
func osText(v any) string               { return officialcal.AsString(v) }
func oj(v any) []byte                   { return officialcal.CanonicalJSON(v) }
func oh(v any) string                   { return officialcal.CanonicalHash(v) }
func oc(v any) officialObject           { return officialcal.CloneObject(v) }
func oe(a, b any) bool                  { return officialcal.WireEqual(a, b) }
func om(s, p string) [][]string         { return officialcal.MatchAll(s, p) }
func officialStripTags(s string) string { return officialcal.StripTags(s) }
func plainOfficial(s string) string     { return officialcal.PlainText(s) }
func officialDate(s string) (time.Time, error) {
	return officialcal.ParseDate(s)
}
func officialDays(start, end string) []string { return officialcal.DateRange(start, end) }
func officialKRX(raw []byte, year string) ([]string, error) {
	return officialcal.ParseKRXAnnual(raw, year)
}
func officialKASI(raw []byte, year string, publication bool) (officialObject, error) {
	return officialcal.ParseKASI(raw, year, publication)
}
func officialSemantic(raw []byte, parser string) ([]byte, error) {
	return officialcal.Semantic(raw, parser)
}
func officialScopes(c officialObject, id string) []any { return officialcal.Scopes(c, id) }
func officialContains(a any, s string) bool            { return officialcal.Contains(a, s) }
func officialAffects(f officialObject, venue, day, axis string) bool {
	return officialcal.Affects(f, venue, day, axis)
}
func officialEntry(day, venue string, c, sources, failures officialObject, holidays map[string][]string) officialObject {
	return officialcal.DeriveEntry(day, venue, c, sources, failures, holidays)
}
func officialCoverage(entries []any) officialObject { return officialcal.Coverage(entries) }

type officialCalendar struct {
	*officialcal.Calendar
}

func readOfficialCalendar(root, dir string, read func(string) ([]byte, error)) (*officialCalendar, error) {
	c, e := officialcal.Replay(officialcal.ReplayOptions{
		MaxDocumentBytes: maxMarketLedgerBytes,
		OfficialDocPath:  filepath.Join(root, "nxt-archiver/official-calendar.json"),
		RawDirPath:       filepath.Join(root, "nxt-archiver/calendar-raw"),
		StatusPath:       filepath.Join(root, "nxt-archiver/official-calendar-status.json"),
		ContractDir:      dir,
		Read:             read,
	})
	if e != nil {
		return nil, e
	}
	return &officialCalendar{Calendar: c}, nil
}

func (c *officialCalendar) decision(venue, day string, now time.Time) officialObject {
	return c.Calendar.Decision(venue, day, now)
}

func (c *officialCalendar) coverage() officialObject { return c.Calendar.Coverage() }

// Used only after a generation replay. Private marker cannot be deserialized.
type officialEvidence struct {
	Generation string                     `json:"generation_sha256"`
	Entry      officialObject             `json:"entry"`
	Observed   *marketCalendarLedgerEntry `json:"observed,omitempty"`
	verified   bool
}

func officialAdmitted(e marketCalendarLedgerEntry) bool {
	return officialAdmittedAt(e, time.Now())
}
func officialAdmittedAt(e marketCalendarLedgerEntry, now time.Time) bool {
	p := e.Proof.Official
	if p == nil || !p.verified || e.State == calendarUnverified {
		return false
	}
	if e.Proof.Kind == calendarFrozen {
		return true
	}
	if e.Proof.Kind == calendarImport {
		at, err := time.Parse(time.RFC3339Nano, osText(p.Entry["last_valid_checked_at"]))
		return err == nil && !now.Before(at) && (importPastCovered(e.Market, e.Date, now, at) || now.Sub(at) <= 7*24*time.Hour)
	}
	at, err := time.Parse(time.RFC3339Nano, osText(oo(p.Entry["proof"])["last_verified_at"]))
	return err == nil && !time.Now().Before(at)
}
func officialTagged(e marketCalendarLedgerEntry) bool {
	return e.Proof.Official != nil || strings.HasPrefix(e.Source, "official:") || strings.HasPrefix(e.Proof.Kind, "official_")
}
func (c *officialCalendar) ledgerEntry(venue, day string, now time.Time) marketCalendarLedgerEntry {
	r := c.Entries[[2]string{venue, day}]
	h := c.decision(venue, day, now)
	e := marketCalendarLedgerEntry{Market: "kr", Venue: venue, Date: day, State: calendarUnverified, Source: "official:published_schedule"}
	p := oo(r["proof"])
	e.Proof = canonicalCalendarProof(marketCalendarProof{Kind: "official_schedule_v1"})
	e.Proof.Official = &officialEvidence{Generation: osText(c.Doc["generation_sha256"]), Entry: r}
	if h["date_admissible"] == true {
		e.State = osText(r["state"])
		e.Proof.Kind = osText(p["kind"])
		e.Proof.ProofID = osText(p["proof_sha256"])
		e.Proof.Official.verified = true
	}
	e.Basis = calendarBasis(e.State)
	return e
}

// Only a clean, self-consistent published copy may cross generations. Its old
// proof is a format check, never authority: replay returns the current raw-backed
// entry in full. Same-generation mismatches and all observations still replay.
func officialGenerationRefreshable(e, current marketCalendarLedgerEntry) bool {
	o := e.Proof.Official
	if o == nil || o.Observed != nil || e.Source != "official:published_schedule" ||
		!officialAdmitted(current) || o.Generation == current.Proof.Official.Generation ||
		len(o.Generation) != 64 || strings.Trim(o.Generation, "0123456789abcdef") != "" {
		return false
	}
	r := oc(o.Entry)
	p := oo(r["proof"])
	if p == nil || r["venue"] != e.Venue || r["date"] != e.Date || r["state"] != e.State ||
		p["venue"] != e.Venue || p["date"] != e.Date || p["evidence_scope"] != "published_schedule" ||
		p["schedule_revision"] != oh(r["windows"]) {
		return false
	}
	kind := "official_schedule_v1"
	if calendarConfirmed(e.State) {
		kind = "official_explicit_v1"
	} else if e.State != calendarRuleOpen && e.State != calendarRuleClosed {
		return false
	}
	proofID := p["proof_sha256"]
	delete(p, "proof_sha256")
	if p["kind"] != kind || proofID != oh(r) {
		return false
	}
	previous := current
	previous.State, previous.Basis = e.State, calendarBasis(e.State)
	previous.Proof = canonicalCalendarProof(marketCalendarProof{Kind: kind})
	previous.Proof.ProofID = osText(proofID)
	previous.Proof.Official = o
	return oe(e, previous)
}

func (s *MarketCalendarService) replayOfficial(ledger *marketCalendarLedger) error {
	s.replayImported(ledger)
	tagged := false
	for _, e := range ledger.Entries {
		tagged = tagged || officialTagged(e) && !importTagged(e)
	}
	root := filepath.Dir(filepath.Dir(s.root))
	hasKR := false
	for _, e := range ledger.Entries {
		hasKR = hasKR || e.Market == "kr"
	}
	// The official generation is needed by the projection pass and by the tagged
	// replay below. Read it once per replay instead of parsing the whole
	// generation twice; both passes are pure readers of the same snapshot.
	var (
		c            *officialCalendar
		officialErr  error
		binding      officialObject
		bindingErr   error
		officialRead bool
	)
	loadOfficial := func() {
		if officialRead {
			return
		}
		officialRead = true
		c, officialErr = readOfficialCalendar(root, slotContractDir(), s.readLedgerReplayFile)
		binding, bindingErr = readOfficialBinding(root, s.readLedgerReplayFile)
	}
	if hasKR {
		raw, _ := s.readLedgerReplayFile(filepath.Join(root, "shared/market-calendar/nxt-cutover.json"))
		var mode officialObject
		_ = json.Unmarshal(raw, &mode)
		if mode["schema_version"] == float64(4) || mode["mode"] == "official" {
			loadOfficial()
			for i, e := range ledger.Entries {
				if e.Market == "kr" && !officialTagged(e) {
					// Project from independently verified official bytes during the
					// binding-to-writer interval; legacy labels grant no authority.
					if officialErr == nil && bindingErr == nil && binding["producer_revision"] == c.Doc["producer_revision"] {
						want := c.ledgerEntry(e.Venue, e.Date, time.Now())
						reconcileOfficialObservation(&want, e)
						ledger.Entries[i] = want
						continue
					}
					e.State = calendarUnverified
					e.Basis = calendarUnverified
					e.Proof.ProofID = ""
					e.BoundaryOverrides = nil
					ledger.Entries[i] = e
				}
			}
		}
	}
	if !tagged {
		return nil
	}
	loadOfficial()
	for i, e := range ledger.Entries {
		if !officialTagged(e) || importTagged(e) {
			continue
		}
		valid := officialErr == nil && bindingErr == nil && ledger.SchemaVersion == 3 && binding["producer_revision"] == c.Doc["producer_revision"]
		if valid {
			expected := c.ledgerEntry(e.Venue, e.Date, time.Now())
			if officialGenerationRefreshable(e, expected) {
				ledger.Entries[i] = expected
				continue
			}
			if o := e.Proof.Official; o != nil && o.Observed != nil {
				if officialTagged(*o.Observed) {
					valid = false
				} else if officialObservationConflict(expected, *o.Observed) {
					var observed marketCalendarLedgerEntry
					var err error
					observed, err = s.replayHolidayEntry(*o.Observed, ledger.WriterRevision)
					contract, contractErr := loadSlotContract()
					valid = err == nil && contractErr == nil && contract.validate(observed) == nil && oe(observed, *o.Observed)
					expected.Proof.Official.Observed = o.Observed
					if observed.Proof.Kind == "calendar_evidence_conflict" || officialClockConflict(expected, observed) || calendarConfirmed(observed.State) && expected.State != calendarUnverified && (strings.HasSuffix(observed.State, "open") != strings.HasSuffix(expected.State, "open")) {
						expected.State = calendarUnverified
						expected.Basis = calendarUnverified
						expected.Source = "official:conflict"
						expected.Proof.Official.verified = false
					}
				} else {
					// Agreement is retained metadata, not a replayed authority or
					// a dependency on the current U10 Replace target CSV.
					expected.Proof.Official.Observed = o.Observed
				}
			}
			valid = valid && reflect.DeepEqual(oc(e), oc(expected))
			if valid {
				ledger.Entries[i] = expected
				continue
			}
		}
		e.State = calendarUnverified
		e.Basis = calendarUnverified
		e.BoundaryOverrides = nil
		e.Proof.Official = nil
		e.Source = "official:invalid"
		ledger.Entries[i] = e
	}
	return nil
}

func officialObservationConflict(e, o marketCalendarLedgerEntry) bool {
	return o.Proof.Kind == "calendar_evidence_conflict" || officialClockConflict(e, o) ||
		calendarConfirmed(o.State) && e.State != calendarUnverified &&
			(strings.HasSuffix(o.State, "open") != strings.HasSuffix(e.State, "open"))
}

func reconcileOfficialObservation(e *marketCalendarLedgerEntry, o marketCalendarLedgerEntry) {
	if officialObservationConflict(*e, o) {
		e.State, e.Basis, e.Source = calendarUnverified, calendarUnverified, "official:conflict"
		e.Proof.Official.verified = false
	}
}
func readOfficialBinding(root string, read func(string) ([]byte, error)) (officialObject, error) {
	raw, e := read(filepath.Join(root, "shared/market-calendar/nxt-cutover.json"))
	var b officialObject
	if e != nil {
		return nil, e
	}
	if json.Unmarshal(raw, &b) != nil {
		return nil, fmt.Errorf("official binding")
	}
	rev := os.Getenv("IMAGE_REVISION")
	if b["schema_version"] != float64(4) || b["mode"] != "official" || rev == "" || rev == "unversioned" || oo(b["reader_revisions"])["rust"] != rev || oo(b["reader_revisions"])["go"] != rev || b["producer_revision"] != rev || osText(b["verified_at"]) == "" {
		return nil, fmt.Errorf("official reader revision")
	}
	for field, file := range map[string]string{"candle_slot_contract_sha256": "candle-slot-contract.json", "schedule_contract_sha256": "domestic-session-contract.json", "official_schema_sha256": "official-calendar-v1.schema.json"} {
		raw, e := read(filepath.Join(slotContractDir(), file))
		if e != nil || b[field] != calendarHash(raw) {
			return nil, fmt.Errorf("official binding contract")
		}
	}
	return b, nil
}

func officialSchemaHash() string {
	raw, _ := os.ReadFile(filepath.Join(slotContractDir(), "official-calendar-v1.schema.json"))
	return calendarHash(raw)
}
func officialScheduleHash() string {
	raw, _ := os.ReadFile(filepath.Join(slotContractDir(), "domestic-session-contract.json"))
	return calendarHash(raw)
}

func officialClockConflict(e, o marketCalendarLedgerEntry) bool {
	if o.BoundaryOverrides == nil || !strings.HasSuffix(e.State, "open") || !strings.HasSuffix(o.State, "open") || e.Proof.Official == nil || len(oa(e.Proof.Official.Entry["windows"])) == 0 {
		return false
	}
	c, err := loadSlotContract()
	if err != nil || c.validate(o) != nil {
		return true
	}
	type interval struct {
		Code       string
		Start, End int
	}
	expected, observed := []interval{}, []interval{}
	if e.Venue == "nxt" {
		for _, v := range oa(e.Proof.Official.Entry["windows"]) {
			w := oo(v)
			start, e1 := boundaryClock(osText(w["start"]))
			end, e2 := boundaryClock(osText(w["end"]))
			if e1 != nil || e2 != nil {
				return true
			}
			expected = append(expected, interval{osText(w["window_code"]), start, end})
		}
	} else {
		raw, err := os.ReadFile(filepath.Join(slotContractDir(), c.Sources["kr"].File))
		var source slotSource
		if err != nil || json.Unmarshal(raw, &source) != nil {
			return true
		}
		for _, w := range c.Windows["krx"] {
			if w.Emission == "None" {
				continue
			}
			start, end := source.Boundaries[w.StartBoundary], source.Boundaries[w.EndBoundary]
			if w.Emission == "SinglePrintAtBoundary" {
				start = source.Boundaries[w.Boundary]
				end = start + 1
			}
			expected = append(expected, interval{w.Code, start, end})
		}
	}
	for _, w := range o.BoundaryOverrides.Windows {
		start, e1 := boundaryClock(w.Start)
		end, e2 := boundaryClock(w.End)
		if e1 != nil || e2 != nil {
			return true
		}
		for _, d := range c.Windows[o.Venue] {
			if d.Code == w.WindowCode && d.Emission == "SinglePrintAtBoundary" {
				if end-start != 1 {
					start = end
				}
				end = start + 1
			}
		}
		observed = append(observed, interval{w.WindowCode, start, end})
	}
	sort.Slice(expected, func(i, j int) bool { return expected[i].Code < expected[j].Code })
	sort.Slice(observed, func(i, j int) bool { return observed[i].Code < observed[j].Code })
	return !reflect.DeepEqual(expected, observed)
}
