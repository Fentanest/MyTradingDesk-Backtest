package officialcal

import (
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"fmt"
	"net/http"
	"slices"
	"sort"
	"strconv"
	"strings"
	"time"

	"github.com/fentanest/mytradingdesk/pkg/svckit/calcontract"
	"github.com/fentanest/mytradingdesk/pkg/svckit/convutil"
	svcket "github.com/fentanest/mytradingdesk/pkg/svckit/et"
	"github.com/fentanest/mytradingdesk/pkg/svckit/hashutil"
	"github.com/fentanest/mytradingdesk/pkg/svckit/sanitize"
)

const (
	CalendarConfirmedOpen     = "confirmed_open"
	CalendarConfirmedClosed   = "confirmed_closed"
	CalendarUnverified        = "unverified"
	CalendarRuleOpen          = "rule_projected_open"
	CalendarRuleClosed        = "rule_projected_closed"
	ProviderCacheWriteVersion = 2
	FinnhubHolidayProofDomain = "n14-holiday-observation-v1"
)

type HolidayCoverage struct {
	CoverageKind  string `json:"coverage_kind"`
	ObservedYears []int  `json:"observed_years"`
	CoverageYears []int  `json:"coverage_years"`
	ObservedAt    string `json:"observed_at"`
}

type HolidayObservationProof struct {
	ProofID             string `json:"proof_id"`
	RawResponseRef      string `json:"raw_response_ref"`
	RawResponseHash     string `json:"raw_response_hash"`
	SemanticRequestHash string `json:"semantic_request_hash"`
}

type HolidayObservation struct {
	Kind              string                  `json:"kind"`
	RegularCloseLocal *string                 `json:"regular_close_local"`
	Timezone          string                  `json:"timezone"`
	AfterCloseLocal   *string                 `json:"after_close_local"`
	Source            string                  `json:"source"`
	Proof             HolidayObservationProof `json:"proof"`
	Coverage          HolidayCoverage         `json:"coverage"`
}

type HolidayObservationProofMaterial struct {
	Domain              string          `json:"domain"`
	Market              string          `json:"market"`
	Venue               string          `json:"venue"`
	Date                string          `json:"date"`
	Kind                string          `json:"kind"`
	RegularCloseLocal   *string         `json:"regular_close_local"`
	Timezone            string          `json:"timezone"`
	AfterCloseLocal     *string         `json:"after_close_local"`
	Source              string          `json:"source"`
	RawResponseRef      string          `json:"raw_response_ref"`
	RawResponseHash     string          `json:"raw_response_hash"`
	SemanticRequestHash string          `json:"semantic_request_hash"`
	Coverage            HolidayCoverage `json:"coverage"`
}

type CalendarDayEvidence struct {
	Date    string `json:"date"`
	OpenYN  string `json:"opnd_yn"`
	Source  string `json:"source,omitempty"`
	ProofID string `json:"proof_id,omitempty"`
}

type CalendarProof[I, O any] struct {
	Import             *I       `json:"import,omitempty"`
	Official           *O       `json:"official,omitempty"`
	ProofID            string   `json:"proof_id"`
	Kind               string   `json:"kind"`
	ProviderRecordRefs []string `json:"provider_record_refs"`
	RawResponseRefs    []string `json:"raw_response_refs"`
	RequestHashes      []string `json:"request_hashes"`
	ResponseHashes     []string `json:"response_hashes"`
	EndProofs          []string `json:"end_proofs"`
	SourceRefs         []string `json:"source_refs"`
	SourceRowHashes    []string `json:"source_row_hashes"`
}

type CalendarLedgerEntry[I, O any] struct {
	Basis              string                         `json:"basis,omitempty"`
	Market             string                         `json:"market"`
	Venue              string                         `json:"venue"`
	Date               string                         `json:"date"`
	State              string                         `json:"state"`
	Source             string                         `json:"source"`
	Proof              CalendarProof[I, O]            `json:"proof"`
	BoundaryOverrides  *calcontract.BoundaryOverrides `json:"boundary_overrides,omitempty"`
	HolidayObservation *HolidayObservation            `json:"holiday_observation,omitempty"`
}

type CalendarProviderRecord struct {
	BoundaryOverrides   *calcontract.BoundaryOverrides `json:"boundary_overrides,omitempty"`
	SchemaVersion       int                            `json:"schema_version"`
	Provider            string                         `json:"provider"`
	Market              string                         `json:"market"`
	Venue               string                         `json:"venue"`
	Date                string                         `json:"date"`
	Endpoint            string                         `json:"endpoint"`
	TR                  string                         `json:"tr"`
	Request             map[string]string              `json:"request"`
	RequestHash         string                         `json:"request_hash"`
	AttemptedAt         string                         `json:"attempted_at"`
	HTTPStatus          int                            `json:"http_status"`
	ProviderCode        string                         `json:"provider_code"`
	ProviderMessage     string                         `json:"provider_message"`
	TRCont              string                         `json:"tr_cont"`
	TRContKey           string                         `json:"tr_cont_key"`
	ExpectedOutBlocks   []string                       `json:"expected_out_blocks"`
	ObservedOutBlocks   []string                       `json:"observed_out_blocks"`
	SchemaOK            bool                           `json:"schema_ok"`
	Completed           bool                           `json:"completed"`
	EndProof            string                         `json:"end_proof,omitempty"`
	RowsTotal           int                            `json:"rows_total"`
	ExactPositiveRows   int                            `json:"exact_positive_rows"`
	Days                []CalendarDayEvidence          `json:"days,omitempty"`
	HolidayObservations map[string]HolidayObservation  `json:"holiday_observations,omitempty"`
	Coverage            *HolidayCoverage               `json:"coverage,omitempty"`
	PageRequestHashes   []string                       `json:"page_request_hashes,omitempty"`
	PageResponseHashes  []string                       `json:"page_response_hashes,omitempty"`
	PageRawResponseRefs []string                       `json:"page_raw_response_refs,omitempty"`
	ResponseHash        string                         `json:"response_hash,omitempty"`
	RawResponseRef      string                         `json:"raw_response_ref,omitempty"`
	ErrorClass          string                         `json:"error_class,omitempty"`
	Error               string                         `json:"error,omitempty"`
	RequeryRound        string                         `json:"requery_round,omitempty"`
}

type finnhubHolidayEnvelope struct {
	Exchange string              `json:"exchange"`
	Timezone string              `json:"timezone"`
	Data     []finnhubHolidayRow `json:"data"`
}

type finnhubHolidayRow struct {
	EventName   string `json:"eventName"`
	AtDate      string `json:"atDate"`
	TradingHour string `json:"tradingHour"`
	PostMarket  string `json:"postMarket"`
}

// USCalendarSettledDate returns the latest settled US calendar date in ET
// (YYYYMMDD), rolling back one day before 20:10 ET.
func USCalendarSettledDate(now time.Time) string {
	local := svcket.In(now)
	date := time.Date(local.Year(), local.Month(), local.Day(), 0, 0, 0, 0, svcket.Location())
	if local.Hour() < 20 || (local.Hour() == 20 && local.Minute() < 10) {
		date = date.AddDate(0, 0, -1)
	}
	return date.Format("20060102")
}

// ParseFinnhubHolidayResponse parses and validates a Finnhub US holiday payload.
func ParseFinnhubHolidayResponse(
	raw []byte,
	now time.Time,
	rawRef, responseHash, requestHash string,
) (map[string]HolidayObservation, HolidayCoverage, error) {
	emptyCoverage := HolidayCoverage{
		CoverageKind: "explicit_dates_only", ObservedYears: []int{}, CoverageYears: []int{},
		ObservedAt: now.UTC().Format(time.RFC3339Nano),
	}
	var payload finnhubHolidayEnvelope
	if len(raw) == 0 || json.Unmarshal(raw, &payload) != nil {
		return nil, emptyCoverage, fmt.Errorf("Finnhub holiday response is not a JSON object")
	}
	if payload.Exchange != "US" || payload.Timezone != "America/New_York" || len(payload.Data) == 0 || len(payload.Data) > 1000 {
		return nil, emptyCoverage, fmt.Errorf("Finnhub holiday response identity/coverage mismatch")
	}
	rows := make(map[string]finnhubHolidayRow, len(payload.Data))
	years := map[int]bool{}
	for _, row := range payload.Data {
		day, err := time.Parse("2006-01-02", row.AtDate)
		if err != nil || day.Format("2006-01-02") != row.AtDate || strings.TrimSpace(row.EventName) == "" {
			return nil, emptyCoverage, fmt.Errorf("Finnhub holiday row has an invalid date/name")
		}
		if previous, exists := rows[row.AtDate]; exists {
			if previous != row {
				return nil, emptyCoverage, fmt.Errorf("Finnhub holiday response has a conflicting duplicate date")
			}
			continue
		}
		if row.TradingHour != "" {
			parts := strings.Split(row.TradingHour, "-")
			if len(parts) != 2 || !ValidHolidayClock(parts[0]) || !ValidHolidayClock(parts[1]) || parts[0] >= parts[1] {
				return nil, emptyCoverage, fmt.Errorf("Finnhub holiday row has an invalid tradingHour")
			}
		}
		rows[row.AtDate] = row
		years[day.Year()] = true
	}
	observedYears := make([]int, 0, len(years))
	for year := range years {
		observedYears = append(observedYears, year)
	}
	sort.Ints(observedYears)
	coverage := HolidayCoverage{
		CoverageKind: "explicit_dates_only", ObservedYears: observedYears, CoverageYears: []int{},
		ObservedAt: now.UTC().Format(time.RFC3339Nano),
	}
	observations := make(map[string]HolidayObservation, len(rows))
	for atDate, row := range rows {
		date := strings.ReplaceAll(atDate, "-", "")
		kind := "full_close"
		var regularClose *string
		if row.TradingHour != "" {
			kind = "early_close"
			closeValue := strings.Split(row.TradingHour, "-")[1]
			regularClose = &closeValue
		}
		observation := HolidayObservation{
			Kind: kind, RegularCloseLocal: regularClose, Timezone: payload.Timezone,
			AfterCloseLocal: nil, Source: "finnhub:market-holiday", Coverage: coverage,
			Proof: HolidayObservationProof{
				RawResponseRef: rawRef, RawResponseHash: responseHash, SemanticRequestHash: requestHash,
			},
		}
		observation.Proof.ProofID = HolidayObservationProofID("us", "regular", date, observation)
		observations[date] = observation
	}
	return observations, coverage, nil
}

// ValidHolidayClock reports whether value is an exact HH:MM 24-hour clock string.
func ValidHolidayClock(value string) bool {
	parsed, err := time.Parse("15:04", value)
	return err == nil && parsed.Format("15:04") == value
}

// HolidayObservationProofID computes the canonical proof hash for a holiday
// observation.
func HolidayObservationProofID(market, venue, date string, observation HolidayObservation) string {
	material := HolidayObservationProofMaterial{
		Domain: FinnhubHolidayProofDomain, Market: market, Venue: venue, Date: date,
		Kind: observation.Kind, RegularCloseLocal: observation.RegularCloseLocal,
		Timezone: observation.Timezone, AfterCloseLocal: observation.AfterCloseLocal,
		Source: observation.Source, RawResponseRef: observation.Proof.RawResponseRef,
		RawResponseHash:     observation.Proof.RawResponseHash,
		SemanticRequestHash: observation.Proof.SemanticRequestHash,
		Coverage:            observation.Coverage,
	}
	encoded, _ := json.Marshal(material)
	return hashutil.SHA256Hex(encoded)
}

// StringMapAny widens a string map into map[string]any.
func StringMapAny(values map[string]string) map[string]any {
	out := make(map[string]any, len(values))
	for key, value := range values {
		out[key] = value
	}
	return out
}

// NewCalendarProviderRecord initializes a versioned calendar provider record
// with its canonical request hash and attempt timestamp.
func NewCalendarProviderRecord(provider, market, venue, date, endpoint, tr string, request map[string]string, now time.Time) CalendarProviderRecord {
	requestBytes, _ := json.Marshal(request)
	requestHash := sha256.Sum256(requestBytes)
	return CalendarProviderRecord{
		SchemaVersion: ProviderCacheWriteVersion, Provider: provider, Market: market, Venue: venue, Date: date,
		Endpoint: endpoint, TR: tr, Request: request, RequestHash: hex.EncodeToString(requestHash[:]),
		AttemptedAt: now.UTC().Format(time.RFC3339Nano),
	}
}

// FillKISRecord populates transport/header metadata and sanitized error state
// on a KIS calendar provider record.
func FillKISRecord(record *CalendarProviderRecord, raw []byte, headers http.Header, callErr error) {
	record.HTTPStatus, _ = strconv.Atoi(headers.Get("X-MTD-HTTP-Status"))
	record.TRCont = strings.TrimSpace(headers.Get("tr_cont"))
	record.TRContKey = strings.TrimSpace(headers.Get("tr_cont_key"))
	var payload map[string]any
	_ = json.Unmarshal(raw, &payload)
	record.ProviderCode = convutil.MapString(payload, "rt_cd")
	record.ProviderMessage = convutil.MapString(payload, "msg1")
	if callErr != nil {
		record.ErrorClass = "provider_or_transport"
		record.Error = sanitize.CalendarError(callErr)
		if len(raw) == 0 {
			record.HTTPStatus = 0
		}
	}
}

// FillLSRecord populates transport metadata and sanitized error state on an LS
// calendar provider record.
func FillLSRecord(record *CalendarProviderRecord, raw []byte, parsed map[string]any, callErr error) {
	record.ProviderCode = convutil.MapString(parsed, "rsp_cd")
	record.ProviderMessage = convutil.MapString(parsed, "rsp_msg", "message")
	transport := convutil.AsMap(parsed["_ls_transport"])
	record.HTTPStatus = int(convutil.ParseFloat64Rounded(transport["http_status"]))
	record.TRCont = convutil.MapString(transport, "tr_cont")
	record.TRContKey = convutil.MapString(transport, "tr_cont_key")
	if callErr != nil {
		record.ErrorClass = "provider_or_transport"
		record.Error = sanitize.CalendarError(callErr)
		if len(raw) == 0 {
			record.HTTPStatus = 0
		}
	}
}

// ParseKRCalendarResponse extracts the exact requested KR date from raw using
// parsePage and updates record in place.
func ParseKRCalendarResponse(record *CalendarProviderRecord, raw []byte, parsePage func([]byte) ([]CalendarDayEvidence, error)) {
	record.SchemaOK, record.Completed = false, false
	record.Days = nil
	days, err := parsePage(raw)
	if err != nil {
		record.ErrorClass, record.Error = "schema", err.Error()
		return
	}
	record.ExpectedOutBlocks, record.ObservedOutBlocks = []string{"output"}, []string{"output"}
	record.RowsTotal = len(days)
	for _, day := range days {
		if day.Date == record.Date {
			record.Days = append(record.Days, day)
		}
	}
	if len(record.Days) == 0 {
		record.ErrorClass, record.Error = "schema", "KIS KR calendar lacks requested date"
		return
	}
	record.SchemaOK, record.Completed = true, true
	record.ErrorClass, record.Error = "", ""
	record.EndProof = "exact_date_first_page"
}

// ParseUSKISResponse validates a single-page KIS US exact-date calendar
// response and updates record in place.
func ParseUSKISResponse(record *CalendarProviderRecord, raw []byte) {
	var payload map[string]any
	if json.Unmarshal(raw, &payload) != nil || convutil.MapString(payload, "rt_cd") != "0" {
		record.ErrorClass = "schema"
		record.Error = "KIS US calendar response is not a successful object"
		return
	}
	record.ExpectedOutBlocks = []string{"output1", "output2"}
	for _, block := range record.ExpectedOutBlocks {
		if _, ok := payload[block]; ok {
			record.ObservedOutBlocks = append(record.ObservedOutBlocks, block)
		}
	}
	if len(record.ObservedOutBlocks) != len(record.ExpectedOutBlocks) {
		record.ErrorClass = "schema"
		record.Error = "KIS US calendar expected output1/output2"
		return
	}
	rows := convutil.AsArray(payload["output2"])
	if rows == nil {
		record.ErrorClass = "schema"
		record.Error = "KIS US calendar output2 is not an array"
		return
	}
	record.RowsTotal = len(rows)
	for _, rawRow := range rows {
		row := convutil.AsMap(rawRow)
		date := convutil.MapString(row, "xymd", "stck_bsop_date", "date")
		if date != record.Date {
			record.ErrorClass = "schema"
			record.Error = "KIS US calendar returned a row outside the exact date"
			return
		}
		if CalendarPositivePrice(row, "clos", "close", "ovrs_nmix_prpr") {
			record.ExactPositiveRows++
		}
	}
	if strings.EqualFold(strings.TrimSpace(record.TRCont), "M") || strings.EqualFold(strings.TrimSpace(record.TRCont), "F") {
		record.ErrorClass = "incomplete_continuation"
		record.Error = "KIS US exact-date response advertised another page"
		return
	}
	record.SchemaOK = true
	record.Completed = true
	record.EndProof = "exact_date_single_page"
}

// CursorAllNines reports whether value is a sentinel cursor of at least six '9' digits.
func CursorAllNines(value string) bool {
	trimmed := strings.TrimSpace(value)
	if len(trimmed) < 6 {
		return false
	}
	for _, char := range trimmed {
		if char != '9' {
			return false
		}
	}
	return true
}

// CalendarPositivePrice reports whether any of keys in row parses to a positive number.
func CalendarPositivePrice(row map[string]any, keys ...string) bool {
	for _, key := range keys {
		if value, ok := row[key]; ok && convutil.ParseFloat64Rounded(value) > 0 {
			return true
		}
	}
	return false
}

// StrictSortedYears reports whether years are strictly increasing four-digit years (1900..9999).
func StrictSortedYears(years []int) bool {
	for index, year := range years {
		if year < 1900 || year > 9999 || index > 0 && years[index-1] >= year {
			return false
		}
	}
	return true
}

// ParseCalendarTime parses an RFC3339Nano timestamp, returning zero time on error.
func ParseCalendarTime(value string) time.Time {
	parsed, err := time.Parse(time.RFC3339Nano, value)
	if err != nil {
		return time.Time{}
	}
	return parsed
}

// NewOfficialCalendarProof constructs a canonical proof bound to an official
// calendar resolution and optional official evidence pointer.
func NewOfficialCalendarProof[I, O any](res LedgerResolution, official *O, markVerified func(*O)) CalendarProof[I, O] {
	proof := CanonicalCalendarProof(CalendarProof[I, O]{Kind: DefaultScheduleProofKind})
	proof.Official = official
	if res.Verified {
		proof.Kind = res.ProofKind
		proof.ProofID = res.ProofID
		if official != nil && markVerified != nil {
			markVerified(official)
		}
	}
	return proof
}

// CanonicalCalendarProof normalizes nil slices to empty slices and computes ProofID.
func CanonicalCalendarProof[I, O any](p CalendarProof[I, O]) CalendarProof[I, O] {
	for _, values := range []*[]string{&p.ProviderRecordRefs, &p.RawResponseRefs, &p.RequestHashes, &p.ResponseHashes, &p.EndProofs, &p.SourceRefs, &p.SourceRowHashes} {
		if *values == nil {
			*values = []string{}
		}
	}
	p.ProofID = ""
	raw, _ := json.Marshal(p)
	p.ProofID = hashutil.SHA256Hex(raw)
	return p
}

// CombineCalendarProofs merges multiple proofs into a deduplicated, sorted canonical proof.
func CombineCalendarProofs[I, O any](kind string, proofs ...CalendarProof[I, O]) CalendarProof[I, O] {
	p := CalendarProof[I, O]{Kind: kind}
	for _, other := range proofs {
		p.ProviderRecordRefs = append(p.ProviderRecordRefs, other.ProviderRecordRefs...)
		p.RawResponseRefs = append(p.RawResponseRefs, other.RawResponseRefs...)
		p.RequestHashes = append(p.RequestHashes, other.RequestHashes...)
		p.ResponseHashes = append(p.ResponseHashes, other.ResponseHashes...)
		p.EndProofs = append(p.EndProofs, other.EndProofs...)
		p.SourceRefs = append(p.SourceRefs, other.SourceRefs...)
		p.SourceRowHashes = append(p.SourceRowHashes, other.SourceRowHashes...)
	}
	for _, values := range []*[]string{&p.ProviderRecordRefs, &p.RawResponseRefs, &p.RequestHashes, &p.ResponseHashes, &p.EndProofs, &p.SourceRefs, &p.SourceRowHashes} {
		sort.Strings(*values)
		unique := []string{}
		for _, v := range *values {
			if len(unique) == 0 || unique[len(unique)-1] != v {
				unique = append(unique, v)
			}
		}
		*values = unique
	}
	return CanonicalCalendarProof(p)
}

// ProviderCalendarProof builds a canonical proof from provider record references and records.
func ProviderCalendarProof[I, O any](kind string, references []string, records []CalendarProviderRecord) CalendarProof[I, O] {
	p := CalendarProof[I, O]{Kind: kind, ProviderRecordRefs: references}
	for _, r := range records {
		if r.RawResponseRef != "" {
			p.RawResponseRefs = append(p.RawResponseRefs, r.RawResponseRef)
		}
		if r.RequestHash != "" {
			p.RequestHashes = append(p.RequestHashes, r.RequestHash)
		}
		if r.ResponseHash != "" {
			p.ResponseHashes = append(p.ResponseHashes, r.ResponseHash)
		}
		if r.EndProof != "" {
			p.EndProofs = append(p.EndProofs, r.EndProof)
		}
		p.SourceRefs = append(p.SourceRefs, r.Provider+":"+r.Date)
	}
	return CombineCalendarProofs(kind, p)
}

// CalendarProofBound reports whether every reference/hash in candidate is
// contained within published.
func CalendarProofBound[I, O any](candidate, published CalendarProof[I, O]) bool {
	for _, pair := range [][2][]string{
		{candidate.ProviderRecordRefs, published.ProviderRecordRefs},
		{candidate.RawResponseRefs, published.RawResponseRefs},
		{candidate.RequestHashes, published.RequestHashes},
		{candidate.ResponseHashes, published.ResponseHashes},
		{candidate.EndProofs, published.EndProofs},
		{candidate.SourceRefs, published.SourceRefs},
		{candidate.SourceRowHashes, published.SourceRowHashes},
	} {
		for _, v := range pair[0] {
			if !slices.Contains(pair[1], v) {
				return false
			}
		}
	}
	return true
}

func calendarConfirmed(state string) bool {
	return state == CalendarConfirmedOpen || state == CalendarConfirmedClosed
}

// CalendarBasis returns the evidence basis label for a ledger state.
func CalendarBasis(state string) string {
	if calendarConfirmed(state) {
		return "confirmed"
	}
	if state == CalendarRuleOpen || state == CalendarRuleClosed {
		return "rule_projected"
	}
	return CalendarUnverified
}

// ResolveCalendarEvidence combines candidate ledger evidence entries into a
// single resolved entry, detecting conflicts and merging proofs.
func ResolveCalendarEvidence[I, O any](evidence []CalendarLedgerEntry[I, O]) CalendarLedgerEntry[I, O] {
	sort.Slice(evidence, func(i, j int) bool {
		if evidence[i].Source == evidence[j].Source {
			return evidence[i].Proof.ProofID < evidence[j].Proof.ProofID
		}
		return evidence[i].Source < evidence[j].Source
	})
	confirmed := []CalendarLedgerEntry[I, O]{}
	projected := []CalendarLedgerEntry[I, O]{}
	opened, closed := false, false
	for _, e := range evidence {
		if calendarConfirmed(e.State) {
			confirmed = append(confirmed, e)
			opened = opened || e.State == CalendarConfirmedOpen
			closed = closed || e.State == CalendarConfirmedClosed
		} else if e.State == CalendarRuleOpen || e.State == CalendarRuleClosed {
			projected = append(projected, e)
		}
	}
	result := evidence[0]
	if len(confirmed) > 0 {
		result = confirmed[0]
	} else if len(projected) > 0 {
		result = projected[0]
	}
	conflict := opened && closed
	selectedState := result.State
	var observation *HolidayObservation
	proofs := []CalendarProof[I, O]{}
	for _, e := range evidence {
		if o := e.HolidayObservation; o != nil {
			if observation == nil || o.Coverage.ObservedAt > observation.Coverage.ObservedAt || o.Coverage.ObservedAt == observation.Coverage.ObservedAt && o.Proof.ProofID > observation.Proof.ProofID {
				observation = o
			}
		}
		active := e.State == selectedState
		if conflict || calendarConfirmed(selectedState) {
			active = calendarConfirmed(e.State)
		}
		if active || e.HolidayObservation != nil {
			proofs = append(proofs, e.Proof)
		}
	}
	if conflict {
		result.State = CalendarUnverified
		result.Source = "calendar:evidence-conflict:confirmed_open"
		result.BoundaryOverrides = nil
	}
	result.Basis = CalendarBasis(result.State)
	result.HolidayObservation = observation
	if len(proofs) > 1 {
		kind := "calendar_evidence_agreement"
		for _, e := range evidence {
			if e.State == CalendarUnverified && e.HolidayObservation != nil {
				kind = "calendar_with_holiday_metadata"
			}
		}
		if conflict {
			kind = "calendar_evidence_conflict"
		}
		result.Proof = CombineCalendarProofs(kind, proofs...)
	}
	return result
}

// InvalidHolidayEntry downgrades a ledger entry to unverified due to an invalid
// holiday observation.
func InvalidHolidayEntry[I, O any](entry CalendarLedgerEntry[I, O]) CalendarLedgerEntry[I, O] {
	entry.State = CalendarUnverified
	entry.Basis = CalendarUnverified
	entry.Source = "finnhub:invalid-holiday-observation"
	entry.Proof = CanonicalCalendarProof(CalendarProof[I, O]{Kind: "invalid_holiday_observation"})
	entry.BoundaryOverrides = nil
	entry.HolidayObservation = nil
	return entry
}
