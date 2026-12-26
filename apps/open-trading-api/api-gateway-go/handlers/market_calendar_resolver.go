package handlers

// N14-A post-validation resolver mirrors Rust calendar_resolver.rs. Replay is
// restricted to sources bound by the published proof; caches cannot introduce a
// newer fact. Inferring a surviving direction from a conflict's source string,
// or deleting unowned raw/hash fields, was rejected. CalendarProof's existing
// ordered JSON hash contract is unchanged.
import (
	"bytes"
	"encoding/json"
	"errors"
	"fmt"
	"math"
	"os"
	"path/filepath"
	"sort"
	"strconv"
	"strings"
	"time"

	"github.com/fentanest/mytradingdesk/pkg/svckit/officialcal"
)

func newOfficialCalendarProof(res officialcal.LedgerResolution, official *officialEvidence) marketCalendarProof {
	proof := canonicalCalendarProof(marketCalendarProof{Kind: officialcal.DefaultScheduleProofKind})
	proof.Official = official
	if res.Verified {
		proof.Kind = res.ProofKind
		proof.ProofID = res.ProofID
		if official != nil {
			official.verified = true
		}
	}
	return proof
}

func canonicalCalendarProof(p marketCalendarProof) marketCalendarProof {
	for _, values := range []*[]string{&p.ProviderRecordRefs, &p.RawResponseRefs, &p.RequestHashes, &p.ResponseHashes, &p.EndProofs, &p.SourceRefs, &p.SourceRowHashes} {
		if *values == nil {
			*values = []string{}
		}
	}
	p.ProofID = ""
	raw, _ := json.Marshal(p)
	p.ProofID = calendarHash(raw)
	return p
}
func combineCalendarProofs(kind string, proofs ...marketCalendarProof) marketCalendarProof {
	p := marketCalendarProof{Kind: kind}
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
	return canonicalCalendarProof(p)
}
func providerCalendarProof(kind string, references []string, records []calendarProviderRecord) marketCalendarProof {
	p := marketCalendarProof{Kind: kind, ProviderRecordRefs: references}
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
	return combineCalendarProofs(kind, p)
}
func calendarProofBound(candidate, published marketCalendarProof) bool {
	for _, pair := range [][2][]string{{candidate.ProviderRecordRefs, published.ProviderRecordRefs}, {candidate.RawResponseRefs, published.RawResponseRefs}, {candidate.RequestHashes, published.RequestHashes}, {candidate.ResponseHashes, published.ResponseHashes}, {candidate.EndProofs, published.EndProofs}, {candidate.SourceRefs, published.SourceRefs}, {candidate.SourceRowHashes, published.SourceRowHashes}} {
		for _, v := range pair[0] {
			if !containsString(pair[1], v) {
				return false
			}
		}
	}
	return true
}
func calendarConfirmed(state string) bool {
	return state == calendarConfirmedOpen || state == calendarConfirmedClosed
}
func calendarBasis(state string) string {
	if calendarConfirmed(state) {
		return "confirmed"
	}
	if state == calendarRuleOpen || state == calendarRuleClosed {
		return "rule_projected"
	}
	return calendarUnverified
}
func resolveCalendarEvidence(evidence []marketCalendarLedgerEntry) marketCalendarLedgerEntry {
	sort.Slice(evidence, func(i, j int) bool {
		if evidence[i].Source == evidence[j].Source {
			return evidence[i].Proof.ProofID < evidence[j].Proof.ProofID
		}
		return evidence[i].Source < evidence[j].Source
	})
	confirmed := []marketCalendarLedgerEntry{}
	projected := []marketCalendarLedgerEntry{}
	opened, closed := false, false
	for _, e := range evidence {
		if calendarConfirmed(e.State) {
			confirmed = append(confirmed, e)
			opened = opened || e.State == calendarConfirmedOpen
			closed = closed || e.State == calendarConfirmedClosed
		} else if e.State == calendarRuleOpen || e.State == calendarRuleClosed {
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
	var observation *holidayObservation
	proofs := []marketCalendarProof{}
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
		result.State = calendarUnverified
		result.Source = "calendar:evidence-conflict:confirmed_open"
		result.BoundaryOverrides = nil
	}
	result.Basis = calendarBasis(result.State)
	result.HolidayObservation = observation
	if len(proofs) > 1 {
		kind := "calendar_evidence_agreement"
		for _, e := range evidence {
			if e.State == calendarUnverified && e.HolidayObservation != nil {
				kind = "calendar_with_holiday_metadata"
			}
		}
		if conflict {
			kind = "calendar_evidence_conflict"
		}
		result.Proof = combineCalendarProofs(kind, proofs...)
	}
	return result
}
func invalidHolidayEntry(entry marketCalendarLedgerEntry) marketCalendarLedgerEntry {
	entry.State = calendarUnverified
	entry.Basis = calendarUnverified
	entry.Source = "finnhub:invalid-holiday-observation"
	entry.Proof = canonicalCalendarProof(marketCalendarProof{Kind: "invalid_holiday_observation"})
	entry.BoundaryOverrides = nil
	entry.HolidayObservation = nil
	return entry
}
func calendarReadIO(err error) bool {
	var pathError *os.PathError
	return errors.As(err, &pathError) && !errors.Is(err, os.ErrNotExist)
}
func (s *MarketCalendarService) replayHolidayEntry(entry marketCalendarLedgerEntry, writer string) (marketCalendarLedgerEntry, error) {
	replayed, err := s.replayHolidayEvidence(entry, writer)
	if err != nil {
		return replayed, err
	}
	// A surviving weekend rule must not erase a missing/changed opposing fact.
	if (weekendRuleTagged(entry) || krProviderTagged(entry)) && replayed.Proof.ProofID != entry.Proof.ProofID {
		return invalidHolidayEntry(entry), nil
	}
	return replayed, nil
}

func (s *MarketCalendarService) replayHolidayEvidence(entry marketCalendarLedgerEntry, writer string) (marketCalendarLedgerEntry, error) {
	date, dateErr := time.Parse("20060102", entry.Date)
	weekend := weekendRuleTagged(entry)
	// Pure legacy KR agreement components are replayed only from their bound raw.
	krObservation := entry.Market == "kr" && (entry.Venue == "nxt" || entry.Venue == "krx" && containsString(entry.Proof.SourceRefs, "candle-store/index/krx/D/001.csv") && containsString(entry.Proof.SourceRefs, "candle-store/index/krx/D/101.csv") && containsString(entry.Proof.SourceRefs, "candle-store/index/krx/D/301.csv"))
	if (!weekend && !krProviderTagged(entry) && !krObservation && (entry.Market != "us" || entry.Venue != "regular")) || dateErr != nil || date.Format("20060102") != entry.Date {
		return invalidHolidayEntry(entry), nil
	}
	published := entry.Proof
	if canonicalCalendarProof(published).ProofID != published.ProofID {
		return invalidHolidayEntry(entry), nil
	}
	evidence := []marketCalendarLedgerEntry{}
	if weekend {
		rules, err := restoreWeekendRules(entry)
		if err != nil {
			return invalidHolidayEntry(entry), nil
		}
		evidence = append(evidence, rules...)
	}
	root := filepath.Dir(filepath.Dir(s.root))
	seedRefs := []string{"candle-store/index/us/D/SPI@SPX.csv", "candle-store/index/us/D/DJI@DJI.csv"}
	seedKind, seedSource := "ls_us_spx_dji_intersection", "ls:SPX-DJI-intersection"
	if entry.Market == "kr" && entry.Venue == "krx" {
		seedRefs = []string{"candle-store/index/krx/D/001.csv", "candle-store/index/krx/D/101.csv", "candle-store/index/krx/D/301.csv"}
		seedKind, seedSource = "ls_kr_index_three_way_intersection", "ls:kr-index-three-way-intersection"
	}
	boundSeeds := entry.Venue == "krx" || entry.Market == "us" && entry.Date >= "20120101"
	for _, ref := range seedRefs {
		boundSeeds = boundSeeds && containsString(published.SourceRefs, ref)
	}
	if boundSeeds {
		hashes := []string{}
		for _, reference := range seedRefs {
			raw, err := s.readLedgerReplayFile(filepath.Join(root, reference))
			if calendarReadIO(err) {
				return entry, fmt.Errorf("read calendar seed %s: %w", reference, err)
			}
			if err != nil {
				break
			}
			hash := ""
			seen := map[string]bool{}
			for _, line := range strings.Split(strings.TrimSuffix(string(raw), "\n"), "\n") {
				fields := strings.Split(line, ",")
				if len(fields) != 6 && len(fields) != 10 {
					hash = ""
					break
				}
				ts, err := strconv.ParseInt(fields[0], 10, 64)
				if err != nil {
					hash = ""
					break
				}
				valid := true
				for i, field := range fields[1:6] {
					v, err := strconv.ParseFloat(field, 64)
					if err != nil || math.IsNaN(v) || math.IsInf(v, 0) || i < 4 && v <= 0 || i == 4 && v < 0 {
						valid = false
					}
				}
				day := time.Unix(ts, 0).UTC().Format("20060102")
				if !valid || seen[day] {
					hash = ""
					break
				}
				seen[day] = true
				if time.Unix(ts, 0).UTC().Format("20060102") == entry.Date {
					if hash != "" {
						hash = ""
						break
					}
					hash = calendarHash([]byte(line))
				}
			}
			if hash == "" {
				break
			}
			hashes = append(hashes, hash)
		}
		proof := canonicalCalendarProof(marketCalendarProof{Kind: seedKind, SourceRefs: seedRefs, SourceRowHashes: hashes})
		if len(hashes) == len(seedRefs) && calendarProofBound(proof, published) {
			e := entry
			e.State = calendarConfirmedOpen
			e.Source = seedSource
			e.Proof = proof
			e.HolidayObservation = nil
			e.BoundaryOverrides = nil
			evidence = append(evidence, e)
		}
	}
	if entry.Market == "kr" {
		other, err := s.replayKRWeekendComponents(entry)
		if err != nil {
			return entry, err
		}
		evidence = append(evidence, other...)
		if len(evidence) == 0 {
			return invalidHolidayEntry(entry), nil
		}
		return resolveCalendarEvidence(evidence), nil
	}
	records := []calendarProviderRecord{}
	references := []string{}
	for _, provider := range []string{"kis-us", "ls-us"} {
		reference := "shared/market-calendar/provider-cache/" + provider + "/" + entry.Date + ".json"
		if !containsString(published.ProviderRecordRefs, reference) {
			continue
		}
		raw, err := s.readLedgerReplayFile(filepath.Join(root, reference))
		if calendarReadIO(err) {
			return entry, fmt.Errorf("read calendar evidence %s: %w", reference, err)
		}
		if err != nil {
			continue
		}
		var record calendarProviderRecord
		if json.Unmarshal(raw, &record) != nil || !calendarVersion(PROVIDER_CACHE_READ_VERSIONS, record.SchemaVersion) || record.Date != entry.Date || record.Market != "us" || record.Venue != "regular" || !record.SchemaOK {
			continue
		}
		proof := providerCalendarProof("us_exact_date_provider", []string{reference}, []calendarProviderRecord{record})
		if !calendarProofBound(proof, published) {
			continue
		}
		if record.RawResponseRef != "shared/market-calendar/provider-raw/"+record.ResponseHash+".json" {
			continue
		}
		raw, err = s.readLedgerReplayFile(filepath.Join(root, record.RawResponseRef))
		if calendarReadIO(err) {
			return entry, fmt.Errorf("read calendar raw: %w", err)
		}
		if err != nil || calendarHash(raw) != record.ResponseHash {
			continue
		}
		if !replayUSCalendarRecord(provider, record, raw) {
			continue
		}
		records = append(records, record)
		references = append(references, reference)
	}
	positive, lsZero := false, false
	for _, r := range records {
		positive = positive || r.ExactPositiveRows > 0
		lsZero = lsZero || (r.Provider == "ls" && r.Completed && r.ErrorClass == "" && r.ExactPositiveRows == 0)
	}
	if len(records) > 0 {
		direct := providerCalendarProof("us_exact_date_provider", references, records)
		e := entry
		e.HolidayObservation = nil
		e.BoundaryOverrides = nil
		e.Proof = direct
		if positive {
			e.State = calendarConfirmedOpen
			e.Source = "kis-or-ls:exact-date-positive"
		} else if lsZero {
			e.State = calendarConfirmedClosed
			e.Source = "ls:exact-date-zero"
		} else {
			e.State = calendarUnverified
			e.Source = "ls:unverified"
		}
		evidence = append(evidence, e)
	}
	if observation := entry.HolidayObservation; observation != nil {
		err := s.validateHolidayObservation(entry.Market, entry.Venue, entry.Date, *observation)
		if calendarReadIO(err) {
			return entry, err
		}
		if writer == finnhubHolidayWriterRevision && err == nil {
			for _, reference := range published.ProviderRecordRefs {
				prefix := "shared/market-calendar/provider-cache/finnhub-us-holiday/"
				if !strings.HasPrefix(reference, prefix) || !strings.HasSuffix(reference, ".json") {
					continue
				}
				manifestDate := strings.TrimSuffix(strings.TrimPrefix(reference, prefix), ".json")
				parsedDate, err := time.Parse("20060102", manifestDate)
				if err != nil || parsedDate.Format("20060102") != manifestDate {
					continue
				}
				raw, err := s.readLedgerReplayFile(filepath.Join(root, reference))
				if calendarReadIO(err) {
					return entry, fmt.Errorf("read Finnhub ledger-bound manifest: %w", err)
				}
				if err != nil {
					continue
				}
				var record calendarProviderRecord
				if json.Unmarshal(raw, &record) != nil || record.Date != manifestDate || record.SchemaVersion != 2 || record.Provider != "finnhub" || record.Market != "us" || record.Venue != "regular" || record.Endpoint != finnhubHolidayPath || record.TR != "finnhub-market-holiday" || record.RequestHash != finnhubHolidaySemanticRequestHash() || !record.SchemaOK || !record.Completed || record.ErrorClass != "" || record.EndProof != "complete_explicit_date_snapshot" {
					continue
				}
				if len(record.Request) != 1 || record.Request["exchange"] != "US" || record.Coverage == nil || record.RowsTotal != len(record.HolidayObservations) {
					continue
				}
				attempted, err := time.Parse(time.RFC3339Nano, record.AttemptedAt)
				if err != nil || finnhubCalendarCollectionDate(attempted) != record.Date {
					continue
				}
				observed, err := time.Parse(time.RFC3339Nano, record.Coverage.ObservedAt)
				if err != nil || !observed.Equal(attempted) {
					continue
				}
				if record.RawResponseRef != "shared/market-calendar/provider-raw/"+record.ResponseHash+".json" {
					continue
				}
				raw, err = s.readLedgerReplayFile(filepath.Join(root, record.RawResponseRef))
				if calendarReadIO(err) {
					return entry, err
				}
				if err != nil || calendarHash(raw) != record.ResponseHash {
					continue
				}
				expected, coverage, err := parseFinnhubHolidayResponse(raw, observed, record.RawResponseRef, record.ResponseHash, record.RequestHash)
				if err != nil {
					continue
				}
				want, _ := json.Marshal(expected)
				got, _ := json.Marshal(record.HolidayObservations)
				covWant, _ := json.Marshal(coverage)
				covGot, _ := json.Marshal(record.Coverage)
				obsWant, _ := json.Marshal(expected[entry.Date])
				obsGot, _ := json.Marshal(observation)
				if !bytes.Equal(want, got) || !bytes.Equal(covWant, covGot) || !bytes.Equal(obsWant, obsGot) {
					continue
				}
				kind, state := "finnhub_early_close_metadata", calendarUnverified
				if observation.Kind == "full_close" {
					kind = "finnhub_explicit_full_close"
					state = calendarConfirmedClosed
				}
				proof := providerCalendarProof(kind, []string{reference}, []calendarProviderRecord{record})
				if calendarProofBound(proof, published) {
					e := entry
					e.State = state
					e.Source = "finnhub:market-holiday"
					e.Proof = proof
					e.BoundaryOverrides = nil
					evidence = append(evidence, e)
				}
			}
		}
	}
	if len(evidence) == 0 {
		return invalidHolidayEntry(entry), nil
	}
	return resolveCalendarEvidence(evidence), nil
}

func replayUSCalendarRecord(provider string, r calendarProviderRecord, raw []byte) bool {
	request, _ := json.Marshal(r.Request)
	if calendarHash(request) != r.RequestHash {
		return false
	}
	parsed := r
	parsed.SchemaOK = false
	parsed.Completed = false
	parsed.EndProof = ""
	parsed.ExactPositiveRows = 0
	parsed.RowsTotal = 0
	parsed.ErrorClass = ""
	parsed.ExpectedOutBlocks = nil
	parsed.ObservedOutBlocks = nil
	if provider == "kis-us" {
		if r.Provider != "kis" || r.Endpoint != usCalendarPath || r.TR != usCalendarTR || r.Request["FID_INPUT_DATE_1"] != r.Date || r.Request["FID_INPUT_DATE_2"] != r.Date {
			return false
		}
		parseUSKISResponse(&parsed, raw)
	} else {
		if r.Provider != "ls" || r.Endpoint != "/overseas-stock/chart" || r.TR != "g3204" || r.Request["sdate"] != r.Date || r.Request["edate"] != r.Date {
			return false
		}
		var payload map[string]any
		if json.Unmarshal(raw, &payload) != nil {
			return false
		}
		parsed.ProviderCode = mapString(payload, "rsp_cd")
		parseUSLSResponse(&parsed, payload)
	}
	return parsed.SchemaOK && parsed.Completed == r.Completed && parsed.EndProof == r.EndProof && parsed.ExactPositiveRows == r.ExactPositiveRows && parsed.RowsTotal == r.RowsTotal
}
