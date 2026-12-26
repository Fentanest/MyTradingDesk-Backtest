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
	"strconv"
	"strings"
	"time"

	"github.com/fentanest/mytradingdesk/pkg/svckit/officialcal"
)

func newOfficialCalendarProof(res officialcal.LedgerResolution, official *officialEvidence) marketCalendarProof {
	return officialcal.NewOfficialCalendarProof[struct{}, officialEvidence](res, official, func(o *officialEvidence) { o.verified = true })
}

var (
	canonicalCalendarProof  = officialcal.CanonicalCalendarProof[struct{}, officialEvidence]
	combineCalendarProofs   = officialcal.CombineCalendarProofs[struct{}, officialEvidence]
	providerCalendarProof   = officialcal.ProviderCalendarProof[struct{}, officialEvidence]
	calendarProofBound      = officialcal.CalendarProofBound[struct{}, officialEvidence]
	calendarBasis           = officialcal.CalendarBasis
	resolveCalendarEvidence = officialcal.ResolveCalendarEvidence[struct{}, officialEvidence]
	invalidHolidayEntry     = officialcal.InvalidHolidayEntry[struct{}, officialEvidence]
)

func calendarConfirmed(state string) bool {
	return state == calendarConfirmedOpen || state == calendarConfirmedClosed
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
