package handlers

// N1 exchange-calendar evidence collector and canonical-ledger reader.
//
// KRX collection is deliberately one CTCA0903R request per KST date. The
// attempt marker is fsynced before the HTTP boundary, so a process crash cannot
// turn restart recovery into a second call to KIS's account-ledger service.
// Pagination is not followed: a response advertising another page is preserved
// but remains unverified. Replaying ten years through this endpoint was rejected.
//
// US closure needs independent exact-date evidence. KIS `.DJI` and LS g3204
// `81/SPY` use date-bounded daily requests; one valid positive target-date row
// proves open, while closed requires both providers to complete normally with
// zero target rows. Weekday arithmetic and a single provider's zero rows were
// rejected. Raw responses are content-addressed and have no automatic deletion.
// CAL-0e adds a bounded, append-only re-query of still-unverified US dates
// (market_calendar_us_requery.go); the first ET 20:10 request is unchanged.
// The core-engine is the sole writer of market-ledger.json; product reads here
// consume that projection and never reinterpret provider caches independently.
//
// N14-A adds Finnhub's explicit US holiday snapshot to this existing owner.
// The raw response is capped, content-addressed, and replayable; each normalized
// observation has a separate proof domain and explicit-date-only coverage.
// Treating an absent Finnhub row as an open day, parsing its undocumented
// postMarket value, or applying early-close metadata to session windows was
// rejected. The KIS pagination engine remains production-gated until a terminal
// response fixture is reviewed; its exact transport already forbids redirects
// and implicit retries so legacy one-page evidence cannot overspend its claim.

import (
	"context"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"log"
	"net/http"
	"net/url"
	"os"
	"path/filepath"
	"sort"
	"strconv"
	"strings"
	"sync"
	"sync/atomic"
	"time"

	"github.com/koreainvestment/open-trading-api/api-gateway-go/auth"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/config"
)

const (
	calendarConfirmedOpen   = "confirmed_open"
	calendarConfirmedClosed = "confirmed_closed"
	calendarUnverified      = "unverified"
	calendarRuleOpen        = "rule_projected_open"
	calendarRuleClosed      = "rule_projected_closed"

	krCalendarPath = "/uapi/domestic-stock/v1/quotations/chk-holiday"
	krCalendarTR   = "CTCA0903R"
	usCalendarPath = "/uapi/overseas-price/v1/quotations/inquire-daily-chartprice"
	usCalendarTR   = "FHKST03030100"
	usLSCalendarTR = "g3204"

	finnhubHolidayPath           = "/api/v1/stock/market-holiday"
	finnhubHolidayProvider       = "finnhub-us-holiday"
	finnhubHolidayProofDomain    = "n14-holiday-observation-v1"
	finnhubHolidayWriterRevision = "n14-holiday-observation-writer-v1"
	finnhubHolidayMaxBytes       = 1 << 20
)

type holidayCoverage struct {
	CoverageKind  string `json:"coverage_kind"`
	ObservedYears []int  `json:"observed_years"`
	CoverageYears []int  `json:"coverage_years"`
	ObservedAt    string `json:"observed_at"`
}

type holidayObservationProof struct {
	ProofID             string `json:"proof_id"`
	RawResponseRef      string `json:"raw_response_ref"`
	RawResponseHash     string `json:"raw_response_hash"`
	SemanticRequestHash string `json:"semantic_request_hash"`
}

type holidayObservation struct {
	Kind              string                  `json:"kind"`
	RegularCloseLocal *string                 `json:"regular_close_local"`
	Timezone          string                  `json:"timezone"`
	AfterCloseLocal   *string                 `json:"after_close_local"`
	Source            string                  `json:"source"`
	Proof             holidayObservationProof `json:"proof"`
	Coverage          holidayCoverage         `json:"coverage"`
}

type holidayObservationProofMaterial struct {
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
	Coverage            holidayCoverage `json:"coverage"`
}

type calendarDayEvidence struct {
	Date    string `json:"date"`
	OpenYN  string `json:"opnd_yn"`
	Source  string `json:"source,omitempty"`
	ProofID string `json:"proof_id,omitempty"`
}

type marketCalendarLedger struct {
	SchemaVersion  int                         `json:"schema_version"`
	WriterRevision string                      `json:"writer_revision,omitempty"`
	GeneratedAt    string                      `json:"generated_at"`
	Entries        []marketCalendarLedgerEntry `json:"entries"`
}

type marketCalendarProof struct {
	Official           *officialEvidence `json:"official,omitempty"`
	ProofID            string            `json:"proof_id"`
	Kind               string            `json:"kind"`
	ProviderRecordRefs []string          `json:"provider_record_refs"`
	RawResponseRefs    []string          `json:"raw_response_refs"`
	RequestHashes      []string          `json:"request_hashes"`
	ResponseHashes     []string          `json:"response_hashes"`
	EndProofs          []string          `json:"end_proofs"`
	SourceRefs         []string          `json:"source_refs"`
	SourceRowHashes    []string          `json:"source_row_hashes"`
}

type marketCalendarLedgerEntry struct {
	Basis              string              `json:"basis,omitempty"`
	Market             string              `json:"market"`
	Venue              string              `json:"venue"`
	Date               string              `json:"date"`
	State              string              `json:"state"`
	Source             string              `json:"source"`
	Proof              marketCalendarProof `json:"proof"`
	BoundaryOverrides  *boundaryOverrides  `json:"boundary_overrides,omitempty"`
	HolidayObservation *holidayObservation `json:"holiday_observation,omitempty"`
}

type calendarProviderRecord struct {
	BoundaryOverrides   *boundaryOverrides            `json:"boundary_overrides,omitempty"`
	SchemaVersion       int                           `json:"schema_version"`
	Provider            string                        `json:"provider"`
	Market              string                        `json:"market"`
	Venue               string                        `json:"venue"`
	Date                string                        `json:"date"`
	Endpoint            string                        `json:"endpoint"`
	TR                  string                        `json:"tr"`
	Request             map[string]string             `json:"request"`
	RequestHash         string                        `json:"request_hash"`
	AttemptedAt         string                        `json:"attempted_at"`
	HTTPStatus          int                           `json:"http_status"`
	ProviderCode        string                        `json:"provider_code"`
	ProviderMessage     string                        `json:"provider_message"`
	TRCont              string                        `json:"tr_cont"`
	TRContKey           string                        `json:"tr_cont_key"`
	ExpectedOutBlocks   []string                      `json:"expected_out_blocks"`
	ObservedOutBlocks   []string                      `json:"observed_out_blocks"`
	SchemaOK            bool                          `json:"schema_ok"`
	Completed           bool                          `json:"completed"`
	EndProof            string                        `json:"end_proof,omitempty"`
	RowsTotal           int                           `json:"rows_total"`
	ExactPositiveRows   int                           `json:"exact_positive_rows"`
	Days                []calendarDayEvidence         `json:"days,omitempty"`
	HolidayObservations map[string]holidayObservation `json:"holiday_observations,omitempty"`
	Coverage            *holidayCoverage              `json:"coverage,omitempty"`
	PageRequestHashes   []string                      `json:"page_request_hashes,omitempty"`
	PageResponseHashes  []string                      `json:"page_response_hashes,omitempty"`
	PageRawResponseRefs []string                      `json:"page_raw_response_refs,omitempty"`
	ResponseHash        string                        `json:"response_hash,omitempty"`
	RawResponseRef      string                        `json:"raw_response_ref,omitempty"`
	ErrorClass          string                        `json:"error_class,omitempty"`
	Error               string                        `json:"error,omitempty"`
	// RequeryRound retains the attempt identifier for stored-record compatibility.
	// First ET 20:10 records leave it empty; LS closure needs no paired round.
	RequeryRound string `json:"requery_round,omitempty"`
}

type MarketCalendarService struct {
	ledgerMu        sync.Mutex
	ledgerCache     *marketLedgerGeneration
	ledgerLoading   *marketLedgerGeneration
	ready           atomic.Pointer[marketLedgerGeneration]
	failure         atomic.Pointer[generationFailure]
	nextID          atomic.Uint64
	building        atomic.Bool
	buildCount      atomic.Int64
	ledgerReads     atomic.Int64
	deps            *Deps
	root            string
	mu              sync.Mutex
	cutover         *nxtCutover
	finnhubBaseURL  string
	finnhubHTTP     *http.Client
	credentialsDir  string
	kisCampaignNow  func() time.Time
	kisCampaignWait func(context.Context, time.Duration) error
}

type generationFailure struct {
	files    map[string]marketLedgerFile
	reason   string
	snapshot *importReadinessSnapshot
}

func NewMarketCalendarService(deps *Deps) *MarketCalendarService {
	root := defaultDataRootValue("")
	if deps != nil {
		root = defaultDataRootValue(deps.DataRoot)
	}
	cutover, _ := readNxtCutover(filepath.Join(root, "shared", "market-calendar"))
	return &MarketCalendarService{
		cutover:        cutover,
		deps:           deps,
		root:           filepath.Join(root, "shared", "market-calendar"),
		finnhubBaseURL: "https://finnhub.io",
		finnhubHTTP:    newFinnhubCalendarHTTPClient(),
		credentialsDir: strings.TrimSpace(os.Getenv("API_GATEWAY_CREDENTIALS_DIR")),
	}
}

func newFinnhubCalendarHTTPClient() *http.Client {
	return &http.Client{
		Timeout: 10 * time.Second,
		CheckRedirect: func(*http.Request, []*http.Request) error {
			return http.ErrUseLastResponse
		},
	}
}

// Start performs a non-blocking initial collection and then checks for newly
// due dates. Durable attempt markers, rather than the ticker, enforce cardinality.
func (s *MarketCalendarService) Start() {
	if s == nil {
		return
	}
	go func() {
		collect := func() {
			ctx, cancel := context.WithTimeout(context.Background(), 5*time.Minute)
			defer cancel()
			if err := s.CollectDue(ctx, time.Now()); err != nil {
				log.Printf("[market-calendar] collection incomplete: %s", sanitizeCalendarError(err))
			}
		}
		collect()
		ticker := time.NewTicker(30 * time.Minute)
		defer ticker.Stop()
		for range ticker.C {
			collect()
		}
	}()
}

func (s *MarketCalendarService) CollectDue(ctx context.Context, now time.Time) error {
	if s == nil {
		return fmt.Errorf("market calendar service is unavailable")
	}
	s.mu.Lock()
	defer s.mu.Unlock()
	var collected []error
	krContext, cancelKR := context.WithTimeout(ctx, 180*time.Second)
	if err := s.collectKR(krContext, now); err != nil {
		collected = append(collected, err)
	}
	cancelKR()
	usContext, cancelUS := context.WithTimeout(ctx, 90*time.Second)
	if err := s.collectUS(usContext, usCalendarSettledDate(now), now); err != nil {
		collected = append(collected, err)
	}
	cancelUS()
	// CAL-0e: bounded re-query of unverified US dates runs after the first
	// ET 20:10 attempt so that attempt's spacing already applies.
	requeryContext, cancelRequery := context.WithTimeout(ctx, 90*time.Second)
	if err := s.requeryUS(requeryContext, now); err != nil {
		collected = append(collected, err)
	}
	cancelRequery()
	finnhubContext, cancelFinnhub := context.WithTimeout(ctx, 10*time.Second)
	if err := s.collectFinnhubHoliday(finnhubContext, now); err != nil {
		collected = append(collected, err)
	}
	cancelFinnhub()
	return errors.Join(collected...)
}

func finnhubCalendarCollectionDate(now time.Time) string {
	location, err := time.LoadLocation("America/New_York")
	if err != nil {
		panic(err)
	}
	return now.In(location).Format("20060102")
}

func usCalendarSettledDate(now time.Time) string {
	location, err := time.LoadLocation("America/New_York")
	if err != nil {
		panic(err)
	}
	et := now.In(location)
	date := time.Date(et.Year(), et.Month(), et.Day(), 0, 0, 0, 0, location)
	if et.Hour() < 20 || (et.Hour() == 20 && et.Minute() < 10) {
		date = date.AddDate(0, 0, -1)
	}
	return date.Format("20060102")
}

func (s *MarketCalendarService) collectKR(ctx context.Context, now time.Time) error {
	// The reviewed source confirms continuation wiring but not the finite set of
	// terminal header values. Keep the bounded campaign dormant until that raw
	// fixture is added to the compiled policy; the legacy one-page collector
	// remains useful insurance and now uses the same single-send transport.
	if terminal := reviewedKISCalendarTerminalPolicy(); terminal != nil {
		return s.collectKRCampaign(ctx, now, terminal)
	}
	return s.collectKRSinglePage(ctx, now)
}

func (s *MarketCalendarService) collectKRSinglePage(ctx context.Context, now time.Time) error {
	if s.deps == nil || s.deps.KIS == nil || s.deps.Auth == nil || s.deps.Auth.Config() == nil {
		return nil
	}
	key := now.In(kstZone).Format("20060102")
	provider := "kis-kr"
	claimed, err := s.claim(provider, key, now)
	if err != nil || !claimed {
		return err
	}
	query := map[string]string{"BASS_DT": key, "CTX_AREA_FK": "", "CTX_AREA_NK": ""}
	record := newCalendarProviderRecord("kis", "kr", "krx", key, krCalendarPath, krCalendarTR, query, now)
	raw, headers, callErr := s.deps.KIS.CallCalendarOnce(
		auth.WithKISOrigin(ctx, "calendar"), "market-calendar", "prod", http.MethodGet,
		krCalendarPath, krCalendarTR, query, nil,
	)
	fillKISRecord(&record, raw, headers, callErr)
	if callErr == nil {
		parseKRCalendarResponse(&record, raw)
	}
	if err := s.persistRecord(provider, record, raw); err != nil {
		return err
	}
	return callErr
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

type calendarProviderStatus struct {
	SchemaVersion int    `json:"schema_version"`
	Provider      string `json:"provider"`
	AttemptedAt   string `json:"attempted_at"`
	Status        string `json:"status"`
	Reason        string `json:"reason,omitempty"`
	SnapshotDate  string `json:"snapshot_date,omitempty"`
}

func (s *MarketCalendarService) collectFinnhubHoliday(ctx context.Context, now time.Time) error {
	claimDate := finnhubCalendarCollectionDate(now)
	status := calendarProviderStatus{
		SchemaVersion: 1,
		Provider:      finnhubHolidayProvider,
		AttemptedAt:   now.UTC().Format(time.RFC3339Nano),
		Status:        "unavailable",
	}
	key, err := config.ReadDeferredCredential(s.credentialsDir, "finnhub-api-key")
	if err != nil {
		status.Reason = "credential_unavailable"
		_ = s.persistProviderStatus(status)
		return fmt.Errorf("Finnhub holiday unavailable: credential")
	}
	claimed, err := s.claim(finnhubHolidayProvider, claimDate, now)
	if err != nil || !claimed {
		return err
	}
	record := newCalendarProviderRecord(
		"finnhub", "us", "regular", claimDate, finnhubHolidayPath,
		"finnhub-market-holiday", map[string]string{"exchange": "US"}, now,
	)
	record.RequestHash = finnhubHolidaySemanticRequestHash()
	endpoint, err := url.Parse(strings.TrimRight(s.finnhubBaseURL, "/") + finnhubHolidayPath)
	if err != nil {
		return fmt.Errorf("Finnhub holiday endpoint configuration is invalid")
	}
	query := endpoint.Query()
	query.Set("exchange", "US")
	query.Set("token", key)
	endpoint.RawQuery = query.Encode()
	req, err := http.NewRequestWithContext(ctx, http.MethodGet, endpoint.String(), nil)
	if err != nil {
		return fmt.Errorf("Finnhub holiday request construction failed")
	}
	req.Header.Set("Accept", "application/json")
	client := s.finnhubHTTP
	if client == nil {
		client = newFinnhubCalendarHTTPClient()
	}
	resp, callErr := client.Do(req)
	if callErr != nil {
		record.ErrorClass = "transport"
		record.Error = "Finnhub market holiday transport failed"
		status.Reason = "transport"
		_ = s.persistRecord(finnhubHolidayProvider, record, nil)
		_ = s.persistProviderStatus(status)
		return fmt.Errorf("Finnhub holiday unavailable: transport")
	}
	record.HTTPStatus = resp.StatusCode
	raw, readErr := io.ReadAll(io.LimitReader(resp.Body, finnhubHolidayMaxBytes+1))
	resp.Body.Close()
	if readErr != nil {
		record.ErrorClass = "read"
		record.Error = "Finnhub market holiday response read failed"
		status.Reason = "read"
		_ = s.persistRecord(finnhubHolidayProvider, record, nil)
		_ = s.persistProviderStatus(status)
		return fmt.Errorf("Finnhub holiday unavailable: read")
	}
	if len(raw) > finnhubHolidayMaxBytes {
		record.ErrorClass = "raw_size_cap"
		record.Error = "Finnhub market holiday response exceeded 1 MiB"
		status.Reason = "raw_size_cap"
		_ = s.persistRecord(finnhubHolidayProvider, record, nil)
		_ = s.persistProviderStatus(status)
		return fmt.Errorf("Finnhub holiday unavailable: raw size cap")
	}
	if resp.StatusCode < 200 || resp.StatusCode >= 300 {
		record.ErrorClass = "http_status"
		record.Error = fmt.Sprintf("Finnhub market holiday HTTP status %d", resp.StatusCode)
		status.Reason = "http_status"
		_ = s.persistRecord(finnhubHolidayProvider, record, raw)
		_ = s.persistProviderStatus(status)
		return fmt.Errorf("Finnhub holiday unavailable: HTTP status %d", resp.StatusCode)
	}
	hash := sha256.Sum256(raw)
	responseHash := hex.EncodeToString(hash[:])
	rawRef := filepath.ToSlash(filepath.Join("shared", "market-calendar", "provider-raw", responseHash+".json"))
	observations, coverage, parseErr := parseFinnhubHolidayResponse(raw, now, rawRef, responseHash, record.RequestHash)
	if parseErr != nil {
		record.ErrorClass = "schema"
		record.Error = parseErr.Error()
		status.Reason = "schema"
		_ = s.persistRecord(finnhubHolidayProvider, record, raw)
		_ = s.persistProviderStatus(status)
		return fmt.Errorf("Finnhub holiday unavailable: schema")
	}
	record.SchemaOK = true
	record.Completed = true
	record.EndProof = "complete_explicit_date_snapshot"
	record.RowsTotal = len(observations)
	record.HolidayObservations = observations
	record.Coverage = &coverage
	if err := s.persistRecord(finnhubHolidayProvider, record, raw); err != nil {
		status.Reason = "persistence"
		_ = s.persistProviderStatus(status)
		return err
	}
	status.Status = "fresh"
	status.SnapshotDate = claimDate
	if err := s.persistProviderStatus(status); err != nil {
		return err
	}
	return nil
}

func parseFinnhubHolidayResponse(
	raw []byte,
	now time.Time,
	rawRef, responseHash, requestHash string,
) (map[string]holidayObservation, holidayCoverage, error) {
	emptyCoverage := holidayCoverage{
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
			if len(parts) != 2 || !validHolidayClock(parts[0]) || !validHolidayClock(parts[1]) || parts[0] >= parts[1] {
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
	coverage := holidayCoverage{
		CoverageKind: "explicit_dates_only", ObservedYears: observedYears, CoverageYears: []int{},
		ObservedAt: now.UTC().Format(time.RFC3339Nano),
	}
	observations := make(map[string]holidayObservation, len(rows))
	for atDate, row := range rows {
		date := strings.ReplaceAll(atDate, "-", "")
		kind := "full_close"
		var regularClose *string
		if row.TradingHour != "" {
			kind = "early_close"
			closeValue := strings.Split(row.TradingHour, "-")[1]
			regularClose = &closeValue
		}
		observation := holidayObservation{
			Kind: kind, RegularCloseLocal: regularClose, Timezone: payload.Timezone,
			AfterCloseLocal: nil, Source: "finnhub:market-holiday", Coverage: coverage,
			Proof: holidayObservationProof{
				RawResponseRef: rawRef, RawResponseHash: responseHash, SemanticRequestHash: requestHash,
			},
		}
		observation.Proof.ProofID = holidayObservationProofID("us", "regular", date, observation)
		observations[date] = observation
	}
	return observations, coverage, nil
}

func validHolidayClock(value string) bool {
	parsed, err := time.Parse("15:04", value)
	return err == nil && parsed.Format("15:04") == value
}

func finnhubHolidaySemanticRequestHash() string {
	return calendarHash([]byte("GET\x00/api/v1/stock/market-holiday\x00exchange=US"))
}

func holidayObservationProofID(market, venue, date string, observation holidayObservation) string {
	material := holidayObservationProofMaterial{
		Domain: finnhubHolidayProofDomain, Market: market, Venue: venue, Date: date,
		Kind: observation.Kind, RegularCloseLocal: observation.RegularCloseLocal,
		Timezone: observation.Timezone, AfterCloseLocal: observation.AfterCloseLocal,
		Source: observation.Source, RawResponseRef: observation.Proof.RawResponseRef,
		RawResponseHash:     observation.Proof.RawResponseHash,
		SemanticRequestHash: observation.Proof.SemanticRequestHash,
		Coverage:            observation.Coverage,
	}
	encoded, _ := json.Marshal(material)
	return calendarHash(encoded)
}

func (s *MarketCalendarService) persistProviderStatus(status calendarProviderStatus) error {
	return writeCalendarAtomic(filepath.Join(s.root, "provider-status", status.Provider+".json"), status)
}

func (s *MarketCalendarService) collectUS(ctx context.Context, date string, now time.Time) error {
	if len(date) != 8 {
		return fmt.Errorf("invalid US calendar date %q", date)
	}
	var collected []error
	for _, provider := range usCalendarProviders {
		if !s.usProviderAvailable(provider) {
			collected = append(collected, fmt.Errorf("US calendar skipped provider=%s date=%s: coordinator query transport unavailable", provider, date))
			continue
		}
		claimed, err := s.claim(provider, date, now)
		if err != nil {
			collected = append(collected, err)
			continue
		}
		if !claimed {
			continue
		}
		record, raw, callErr := s.requestUSProvider(ctx, provider, date, now)
		if persistErr := s.persistRecord(provider, record, raw); persistErr != nil {
			collected = append(collected, persistErr)
		}
		if callErr != nil {
			collected = append(collected, callErr)
		}
	}
	return errors.Join(collected...)
}

// usCalendarProviders collects only LS; legacy KIS evidence remains readable.
var usCalendarProviders = []string{"ls-us"}

func (s *MarketCalendarService) usProviderAvailable(provider string) bool {
	switch provider {
	case "ls-us":
		return s.deps != nil && s.deps.LS.QueryAvailable("prod")
	default:
		return false
	}
}

// requestUSProvider performs one exact-date US calendar request and returns
// the unpersisted record. Legacy KIS records are replayed without new requests.
func (s *MarketCalendarService) requestUSProvider(
	ctx context.Context, provider, date string, now time.Time,
) (calendarProviderRecord, []byte, error) {
	switch provider {
	case "ls-us":
		query := map[string]string{
			"sujung": "Y", "delaygb": "R", "keysymbol": "81SPY", "exchcd": "81",
			"symbol": "SPY", "gubun": "2", "qrycnt": "500", "comp_yn": "N",
			"sdate": date, "edate": date, "cts_date": "", "cts_info": "",
		}
		inBlock := stringMapAny(query)
		// g3204 requires a JSON number; retain the string metadata/hash contract.
		inBlock["qrycnt"] = 500
		body := map[string]any{"g3204InBlock": inBlock}
		record := newCalendarProviderRecord("ls", "us", "regular", date, "/overseas-stock/chart", usLSCalendarTR, query, now)
		raw, parsed, callErr := s.deps.LS.Call(ctx, "prod", "", usLSCalendarTR, body)
		fillLSRecord(&record, raw, parsed, callErr)
		if callErr == nil {
			parseUSLSResponse(&record, parsed)
		}
		return record, raw, callErr
	default:
		return calendarProviderRecord{}, nil, fmt.Errorf("unknown US calendar provider %q", provider)
	}
}

func stringMapAny(values map[string]string) map[string]any {
	out := make(map[string]any, len(values))
	for key, value := range values {
		out[key] = value
	}
	return out
}

func newCalendarProviderRecord(provider, market, venue, date, endpoint, tr string, request map[string]string, now time.Time) calendarProviderRecord {
	requestBytes, _ := json.Marshal(request)
	requestHash := sha256.Sum256(requestBytes)
	return calendarProviderRecord{
		SchemaVersion: PROVIDER_CACHE_WRITE_VERSION, Provider: provider, Market: market, Venue: venue, Date: date,
		Endpoint: endpoint, TR: tr, Request: request, RequestHash: hex.EncodeToString(requestHash[:]),
		AttemptedAt: now.UTC().Format(time.RFC3339Nano),
	}
}

func fillKISRecord(record *calendarProviderRecord, raw []byte, headers http.Header, callErr error) {
	record.HTTPStatus, _ = strconv.Atoi(headers.Get("X-MTD-HTTP-Status"))
	record.TRCont = strings.TrimSpace(headers.Get("tr_cont"))
	record.TRContKey = strings.TrimSpace(headers.Get("tr_cont_key"))
	var payload map[string]any
	_ = json.Unmarshal(raw, &payload)
	record.ProviderCode = mapString(payload, "rt_cd")
	record.ProviderMessage = mapString(payload, "msg1")
	if callErr != nil {
		record.ErrorClass = "provider_or_transport"
		record.Error = sanitizeCalendarError(callErr)
		if len(raw) == 0 {
			record.HTTPStatus = 0
		}
	}
}

func fillLSRecord(record *calendarProviderRecord, raw []byte, parsed map[string]any, callErr error) {
	record.ProviderCode = mapString(parsed, "rsp_cd")
	record.ProviderMessage = mapString(parsed, "rsp_msg", "message")
	transport := asMap(parsed["_ls_transport"])
	record.HTTPStatus = int(parseFloat64Loose(transport["http_status"]))
	record.TRCont = mapString(transport, "tr_cont")
	record.TRContKey = mapString(transport, "tr_cont_key")
	if callErr != nil {
		record.ErrorClass = "provider_or_transport"
		record.Error = sanitizeCalendarError(callErr)
		if len(raw) == 0 {
			record.HTTPStatus = 0
		}
	}
}

// CAL-0f: completion is scoped to BASS_DT, not the provider's forward calendar.
// A first-page exact-date observation needs no continuation or extra daily call.
func parseKRCalendarResponse(record *calendarProviderRecord, raw []byte) {
	record.SchemaOK, record.Completed = false, false
	record.Days = nil
	days, err := parseKRCalendarPage(raw)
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

func parseUSKISResponse(record *calendarProviderRecord, raw []byte) {
	var payload map[string]any
	if json.Unmarshal(raw, &payload) != nil || mapString(payload, "rt_cd") != "0" {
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
	rows := asArray(payload["output2"])
	if rows == nil {
		record.ErrorClass = "schema"
		record.Error = "KIS US calendar output2 is not an array"
		return
	}
	record.RowsTotal = len(rows)
	for _, rawRow := range rows {
		row := asMap(rawRow)
		date := mapString(row, "xymd", "stck_bsop_date", "date")
		if date != record.Date {
			record.ErrorClass = "schema"
			record.Error = "KIS US calendar returned a row outside the exact date"
			return
		}
		if calendarPositivePrice(row, "clos", "close", "ovrs_nmix_prpr") {
			record.ExactPositiveRows++
		}
	}
	if kisHasMore(record.TRCont) {
		record.ErrorClass = "incomplete_continuation"
		record.Error = "KIS US exact-date response advertised another page"
		return
	}
	record.SchemaOK = true
	record.Completed = true
	record.EndProof = "exact_date_single_page"
}

func parseUSLSResponse(record *calendarProviderRecord, payload map[string]any) {
	record.ExpectedOutBlocks = []string{"g3204OutBlock", "g3204OutBlock1"}
	// IGW40011 can report a qrycnt type error, not a completed empty query.
	if !lsResponseCodeForCalendar(record.ProviderCode) {
		record.ErrorClass = "provider_code"
		record.Error = "LS US calendar returned a non-success rsp_cd"
		return
	}
	for _, block := range record.ExpectedOutBlocks {
		if _, ok := payload[block]; ok {
			record.ObservedOutBlocks = append(record.ObservedOutBlocks, block)
		}
	}
	if len(record.ObservedOutBlocks) != len(record.ExpectedOutBlocks) {
		record.ErrorClass = "schema"
		record.Error = "LS US calendar expected g3204 OutBlock/OutBlock1"
		return
	}
	rows := asArray(payload["g3204OutBlock1"])
	if rows == nil {
		record.ErrorClass = "schema"
		record.Error = "LS US calendar g3204OutBlock1 is not an array"
		return
	}
	record.RowsTotal = len(rows)
	for _, rawRow := range rows {
		row := asMap(rawRow)
		if mapString(row, "date") != record.Date {
			record.ErrorClass = "schema"
			record.Error = "LS US calendar returned a row outside the exact date"
			return
		}
		if calendarPositivePrice(row, "close", "price") {
			record.ExactPositiveRows++
		}
	}
	record.SchemaOK = true
	if strings.EqualFold(strings.TrimSpace(record.TRCont), "N") {
		record.Completed = true
		record.EndProof = "tr_cont_n"
		return
	}
	block := asMap(payload["g3204OutBlock"])
	cursor := mapString(block, "cts_date")
	if cursorAllNines(cursor) {
		record.Completed = true
		record.EndProof = "cursor_sentinel"
		return
	}
	record.ErrorClass = "incomplete_continuation"
	record.Error = "LS US exact-date response lacks a valid end proof"
}

func kisHasMore(value string) bool {
	return strings.EqualFold(strings.TrimSpace(value), "M") || strings.EqualFold(strings.TrimSpace(value), "F")
}

func lsResponseCodeForCalendar(code string) bool {
	switch strings.TrimSpace(code) {
	case "00000", "00001", "00136":
		return true
	default:
		return false
	}
}

func cursorAllNines(value string) bool {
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

func calendarPositivePrice(row map[string]any, keys ...string) bool {
	for _, key := range keys {
		if value, ok := row[key]; ok && parseFloat64Loose(value) > 0 {
			return true
		}
	}
	return false
}

func classifyUSCalendar(ls, kis *calendarProviderRecord) string {
	for _, proof := range []*calendarProviderRecord{ls, kis} {
		if proof != nil && proof.SchemaOK && proof.ExactPositiveRows > 0 {
			return calendarConfirmedOpen
		}
	}
	if ls != nil && ls.Completed && ls.SchemaOK && ls.ExactPositiveRows == 0 {
		return calendarConfirmedClosed
	}
	return calendarUnverified
}

func (s *MarketCalendarService) claim(provider, date string, now time.Time) (bool, error) {
	if _, err := os.Stat(s.recordPath(provider, date)); err == nil {
		return false, nil
	}
	directory := filepath.Dir(s.attemptPath(provider, date))
	if err := os.MkdirAll(directory, 0o750); err != nil {
		return false, err
	}
	file, err := os.OpenFile(s.attemptPath(provider, date), os.O_WRONLY|os.O_CREATE|os.O_EXCL, 0o640)
	if errors.Is(err, os.ErrExist) {
		return false, nil
	}
	if err != nil {
		return false, err
	}
	encoded, _ := json.Marshal(map[string]any{
		"schema_version": 1, "provider": provider, "date": date,
		"claimed_at": now.UTC().Format(time.RFC3339Nano),
	})
	if _, err := file.Write(append(encoded, '\n')); err != nil {
		_ = file.Close()
		return false, err
	}
	if err := file.Sync(); err != nil {
		_ = file.Close()
		return false, err
	}
	if err := file.Close(); err != nil {
		return false, err
	}
	if err := syncCalendarDirectory(directory); err != nil {
		return false, err
	}
	return true, nil
}

func (s *MarketCalendarService) persistRecord(provider string, record calendarProviderRecord, raw []byte) error {
	prepared, err := s.prepareRecord(record, raw)
	if err != nil {
		return err
	}
	return writeCalendarAtomic(s.recordPath(provider, record.Date), prepared)
}

// prepareRecord stores the content-addressed raw response and binds its hash
// and reference to the record without writing the record itself.
func (s *MarketCalendarService) prepareRecord(record calendarProviderRecord, raw []byte) (calendarProviderRecord, error) {
	record.SchemaVersion = PROVIDER_CACHE_WRITE_VERSION
	if record.SchemaVersion == 1 {
		record.BoundaryOverrides = nil
	}
	if len(raw) > 0 {
		hash := sha256.Sum256(raw)
		record.ResponseHash = hex.EncodeToString(hash[:])
		record.RawResponseRef = filepath.ToSlash(filepath.Join("shared", "market-calendar", "provider-raw", record.ResponseHash+".json"))
		if err := s.persistRaw(record.ResponseHash, raw); err != nil {
			return record, err
		}
	}
	return record, nil
}

func (s *MarketCalendarService) persistRaw(hash string, raw []byte) error {
	path := filepath.Join(s.root, "provider-raw", hash+".json")
	if existing, err := os.ReadFile(path); err == nil {
		if string(existing) != string(raw) {
			return fmt.Errorf("calendar raw hash/ref mismatch at %s", path)
		}
		return nil
	} else if !errors.Is(err, os.ErrNotExist) {
		return err
	}
	return writeCalendarBytesAtomic(path, raw)
}

func (s *MarketCalendarService) recordPath(provider, date string) string {
	return filepath.Join(s.root, "provider-cache", provider, date+".json")
}

func (s *MarketCalendarService) attemptPath(provider, date string) string {
	return filepath.Join(s.root, "provider-cache", provider, date+".attempt.json")
}

func (s *MarketCalendarService) readRecord(provider, date string) (*calendarProviderRecord, error) {
	raw, err := os.ReadFile(s.recordPath(provider, date))
	if err != nil {
		return nil, err
	}
	var record calendarProviderRecord
	if err := json.Unmarshal(raw, &record); err != nil {
		return nil, err
	}
	if !calendarVersion(PROVIDER_CACHE_READ_VERSIONS, record.SchemaVersion) || record.Date != date {
		return nil, fmt.Errorf("calendar provider cache identity mismatch")
	}
	if record.SchemaVersion == 1 {
		record.BoundaryOverrides = nil
	}
	return &record, nil
}

// Warm validates the current calendar generation once. Readiness then answers
// from its metadata instead of replaying the whole history on the first probe.
func (s *MarketCalendarService) Warm() {
	_, _ = s.currentLedgerGeneration()
}

func (s *MarketCalendarService) readMarketLedger() (marketCalendarLedger, error) {
	s.ledgerReads.Add(1)
	s.ledgerMu.Lock()
	defer s.ledgerMu.Unlock()
	g, err := s.marketLedgerGeneration()
	if err != nil {
		return marketCalendarLedger{}, err
	}
	return cloneMarketLedger(g.ledger), nil
}

// currentLedgerGeneration exposes the validated generation without copying the
// ledger. Readiness may judge from its metadata; mutable product readers keep
// using readMarketLedger.
func (s *MarketCalendarService) currentLedgerGeneration() (*marketLedgerGeneration, error) {
	s.ledgerMu.Lock()
	defer s.ledgerMu.Unlock()
	return s.marketLedgerGeneration()
}

type readinessState int

const (
	readinessReady readinessState = iota
	readinessBuilding
	readinessFailed
)

// readinessState never waits for a replay. A generation is usable only while
// its input signature is current; a stale generation is not served as if it
// described the current inputs. A failed attempt is cached against its input
// signature so health probes do not replay the ledger again.
func (s *MarketCalendarService) readinessState() (*marketLedgerGeneration, *generationFailure, readinessState) {
	if failure := s.failure.Load(); failure != nil {
		if ledgerFilesUnchanged(failure.files) {
			return nil, failure, readinessFailed
		}
		s.failure.CompareAndSwap(failure, nil)
	}
	if g := s.ready.Load(); g != nil {
		if g.unchanged() {
			return g, nil, readinessReady
		}
		s.startRebuild()
		return nil, nil, readinessBuilding
	}
	if s.ledgerMu.TryLock() {
		if g := s.ready.Load(); g != nil && g.unchanged() {
			s.ledgerMu.Unlock()
			return g, nil, readinessReady
		}
		if s.ledgerCache != nil && s.ledgerCache.unchanged() {
			g := s.ledgerCache
			s.ready.Store(g)
			s.ledgerMu.Unlock()
			return g, nil, readinessReady
		}
		s.ledgerMu.Unlock()
	}
	if _, err := os.Stat(filepath.Join(s.root, "market-ledger.json")); os.IsNotExist(err) {
		if failure := s.recordNoLedgerFailure(); failure != nil {
			return nil, failure, readinessFailed
		}
	}
	s.startRebuild()
	return nil, nil, readinessBuilding
}

func (s *MarketCalendarService) recordNoLedgerFailure() *generationFailure {
	if !s.ledgerMu.TryLock() {
		return nil
	}
	defer s.ledgerMu.Unlock()
	if s.ready.Load() != nil {
		return nil
	}
	path := filepath.Join(s.root, "market-ledger.json")
	info, statErr := os.Stat(path)
	recorder := &marketLedgerGeneration{files: map[string]marketLedgerFile{path: {info: info, missing: os.IsNotExist(statErr)}}}
	s.ledgerLoading = recorder
	snapshot := s.buildImportReadiness(nil)
	s.ledgerLoading = nil
	failure := &generationFailure{files: cloneLedgerFiles(recorder.files), reason: statErr.Error(), snapshot: snapshot}
	s.failure.Store(failure)
	return failure
}

func (s *MarketCalendarService) failureDiagnostics(failure *generationFailure, now time.Time) officialObject {
	snapshot := failure.snapshot
	if snapshot == nil {
		s.ledgerMu.Lock()
		snapshot = s.buildImportReadiness(nil)
		s.ledgerMu.Unlock()
	}
	out := snapshot.output(now)
	out["status"] = "input_unavailable"
	out["reason"] = failure.reason
	return out
}

func ledgerFilesUnchanged(files map[string]marketLedgerFile) bool {
	for path, before := range files {
		after, err := os.Stat(path)
		if before.missing {
			if !os.IsNotExist(err) {
				return false
			}
			continue
		}
		if before.info == nil || err != nil || !os.SameFile(before.info, after) ||
			before.info.Size() != after.Size() || !before.info.ModTime().Equal(after.ModTime()) ||
			before.info.Mode() != after.Mode() || !sameLedgerCTime(before.info, after) {
			return false
		}
	}
	return true
}

func cloneLedgerFiles(files map[string]marketLedgerFile) map[string]marketLedgerFile {
	out := make(map[string]marketLedgerFile, len(files))
	for path, file := range files {
		out[path] = file
	}
	return out
}

func (s *MarketCalendarService) startRebuild() {
	if !s.building.CompareAndSwap(false, true) {
		return
	}
	go func() {
		defer s.building.Store(false)
		_, _ = s.currentLedgerGeneration()
	}()
}

// ledgerMu must be held by the caller.
func (s *MarketCalendarService) marketLedgerGeneration() (g *marketLedgerGeneration, err error) {
	if s.ledgerCache != nil && s.ledgerCache.unchanged() {
		return s.ledgerCache, nil
	}
	s.ledgerCache = nil
	s.buildCount.Add(1)
	g = &marketLedgerGeneration{id: s.nextID.Add(1), files: make(map[string]marketLedgerFile)}
	build := g
	s.ledgerLoading = build
	defer func() { s.ledgerLoading = nil }()
	defer func() {
		if err != nil {
			// Keep the failure against the exact input signature. Health probes
			// reuse it instead of replaying the ledger on every call.
			s.failure.Store(&generationFailure{
				files:    cloneLedgerFiles(build.files),
				reason:   err.Error(),
				snapshot: s.buildImportReadiness(nil),
			})
		}
	}()
	var ledger marketCalendarLedger
	raw, err := s.readLedgerReplayFile(filepath.Join(s.root, "market-ledger.json"))
	if err != nil {
		return nil, err
	}
	if err := json.Unmarshal(raw, &ledger); err != nil {
		return nil, err
	}
	if !calendarVersion(MARKET_LEDGER_READ_VERSIONS, ledger.SchemaVersion) {
		return nil, fmt.Errorf("unsupported canonical market calendar schema %d", ledger.SchemaVersion)
	}
	if ledger.SchemaVersion < 3 {
		for _, entry := range ledger.Entries {
			if officialTagged(entry) {
				return nil, fmt.Errorf("official evidence requires ledger schema 3")
			}
		}
	}
	if ledger.SchemaVersion == 1 {
		for i := range ledger.Entries {
			ledger.Entries[i].BoundaryOverrides = nil
			ledger.Entries[i].HolidayObservation = nil
		}
	}
	if ledger.SchemaVersion == 1 {
		ledger.WriterRevision = ""
	} else if err := s.validateLedgerHolidayObservations(&ledger); err != nil {
		return nil, err
	}
	if err := s.replayOfficial(&ledger); err != nil {
		return nil, err
	}
	// Never publish a generation assembled across a file replacement.
	if !g.unchanged() {
		return nil, fmt.Errorf("calendar evidence changed during validation")
	}
	now := time.Now()
	for _, e := range ledger.Entries {
		if e.Proof.Kind == calendarImport && !importPast(e.Market, e.Date, now) {
			zone := "Asia/Seoul"
			if e.Market == "us" {
				zone = "America/New_York"
			}
			loc, err := time.LoadLocation(zone)
			if err != nil {
				return nil, err
			}
			local := now.In(loc)
			expiry := time.Date(local.Year(), local.Month(), local.Day()+1, 0, 0, 0, 0, loc)
			if officialAdmittedAt(e, now) {
				at, _ := time.Parse(time.RFC3339Nano, osText(e.Proof.Official.Entry["last_valid_checked_at"]))
				deadline := at.Add(7*24*time.Hour + time.Nanosecond)
				if deadline.After(now) && deadline.Before(expiry) {
					expiry = deadline
				}
			}
			if g.expiresAt.IsZero() || expiry.Before(g.expiresAt) {
				g.expiresAt = expiry
			}
		}
	}
	g.ledger = ledger
	g.index = make(map[[3]string]marketLedgerLookup, len(ledger.Entries))
	for _, entry := range ledger.Entries {
		key := [3]string{entry.Market, entry.Venue, entry.Date}
		previous, exists := g.index[key]
		g.index[key] = marketLedgerLookup{entry: entry, duplicate: exists || previous.duplicate}
	}
	// One validation per generation: readiness then reads its metadata instead
	// of replaying the bundle or scanning rows on every health probe.
	g.importReadiness = s.buildImportReadiness(&ledger)
	s.failure.Store(nil)
	s.ledgerCache = g
	s.ready.Store(g)
	return g, nil
}

func (s *MarketCalendarService) validateLedgerHolidayObservations(ledger *marketCalendarLedger) error {
	for i, entry := range ledger.Entries {
		replay := weekendRuleTagged(entry) || krProviderTagged(entry) || entry.HolidayObservation != nil
		for _, ref := range entry.Proof.ProviderRecordRefs {
			replay = replay || strings.Contains(ref, finnhubHolidayProvider) ||
				strings.HasPrefix(ref, "shared/market-calendar/provider-cache/ls-us/")
		}
		if !replay {
			continue
		}
		resolved, err := s.replayHolidayEntry(entry, ledger.WriterRevision)
		if err != nil {
			return err
		}
		ledger.Entries[i] = resolved
	}
	return nil
}

func (s *MarketCalendarService) validateHolidayObservation(market, venue, date string, observation holidayObservation) error {
	if market != "us" || venue != "regular" || len(date) != 8 || observation.Source != "finnhub:market-holiday" ||
		observation.Timezone != "America/New_York" || observation.AfterCloseLocal != nil ||
		observation.Coverage.CoverageKind != "explicit_dates_only" || len(observation.Coverage.CoverageYears) != 0 ||
		observation.Proof.SemanticRequestHash != finnhubHolidaySemanticRequestHash() {
		return fmt.Errorf("holiday observation identity mismatch")
	}
	if observation.Kind == "full_close" {
		if observation.RegularCloseLocal != nil {
			return fmt.Errorf("full close must not carry a close clock")
		}
	} else if observation.Kind == "early_close" {
		if observation.RegularCloseLocal == nil || !validHolidayClock(*observation.RegularCloseLocal) {
			return fmt.Errorf("early close lacks a valid close clock")
		}
	} else {
		return fmt.Errorf("unknown holiday observation kind")
	}
	if !strictSortedYears(observation.Coverage.ObservedYears) {
		return fmt.Errorf("holiday observed years are not canonical")
	}
	observedAt, err := time.Parse(time.RFC3339Nano, observation.Coverage.ObservedAt)
	if err != nil || observedAt.Location() == nil {
		return fmt.Errorf("holiday observation time is invalid")
	}
	hash := observation.Proof.RawResponseHash
	wantRef := filepath.ToSlash(filepath.Join("shared", "market-calendar", "provider-raw", hash+".json"))
	if len(hash) != 64 || observation.Proof.RawResponseRef != wantRef {
		return fmt.Errorf("holiday raw reference mismatch")
	}
	raw, err := s.readLedgerReplayFile(filepath.Join(s.root, "provider-raw", hash+".json"))
	if err != nil {
		return fmt.Errorf("read holiday raw: %w", err)
	}
	if calendarHash(raw) != hash {
		return fmt.Errorf("holiday raw hash changed")
	}
	expected, coverage, err := parseFinnhubHolidayResponse(
		raw, observedAt, observation.Proof.RawResponseRef, hash, observation.Proof.SemanticRequestHash,
	)
	if err != nil || coverage.ObservedAt != observation.Coverage.ObservedAt {
		return fmt.Errorf("holiday raw replay failed")
	}
	want, ok := expected[date]
	wantJSON, _ := json.Marshal(want)
	observationJSON, _ := json.Marshal(observation)
	if !ok || string(wantJSON) != string(observationJSON) || holidayObservationProofID(market, venue, date, observation) != observation.Proof.ProofID {
		return fmt.Errorf("holiday observation proof mismatch")
	}
	return nil
}

func strictSortedYears(years []int) bool {
	for index, year := range years {
		if year < 1900 || year > 9999 || index > 0 && years[index-1] >= year {
			return false
		}
	}
	return true
}

func sanitizeCalendarError(err error) string {
	if err == nil {
		return ""
	}
	text := strings.Join(strings.Fields(err.Error()), " ")
	lower := strings.ToLower(text)
	cut := len(text)
	for _, needle := range []string{"authorization", "access_token", "appsecret", "bearer ", "client_secret", "token="} {
		if index := strings.Index(lower, needle); index >= 0 && index < cut {
			cut = index
		}
	}
	safe := []rune(text[:cut])
	if len(safe) > 240 {
		safe = safe[:240]
	}
	return string(safe)
}

func writeCalendarAtomic(path string, value any) error {
	raw, err := json.MarshalIndent(value, "", "  ")
	if err != nil {
		return err
	}
	return writeCalendarBytesAtomic(path, append(raw, '\n'))
}

func writeCalendarBytesAtomic(path string, raw []byte) error {
	directory := filepath.Dir(path)
	if err := os.MkdirAll(directory, 0o750); err != nil {
		return err
	}
	temporary, err := os.CreateTemp(directory, ".calendar-*.tmp")
	if err != nil {
		return err
	}
	temporaryPath := temporary.Name()
	defer os.Remove(temporaryPath)
	if err := temporary.Chmod(0o640); err != nil {
		_ = temporary.Close()
		return err
	}
	if _, err := temporary.Write(raw); err != nil {
		_ = temporary.Close()
		return err
	}
	if err := temporary.Sync(); err != nil {
		_ = temporary.Close()
		return err
	}
	if err := temporary.Close(); err != nil {
		return err
	}
	if err := os.Rename(temporaryPath, path); err != nil {
		return err
	}
	return syncCalendarDirectory(directory)
}

func syncCalendarDirectory(directory string) error {
	file, err := os.Open(directory)
	if err != nil {
		return err
	}
	defer file.Close()
	return file.Sync()
}
