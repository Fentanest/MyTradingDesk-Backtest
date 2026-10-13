package handlers

// Daily portfolio snapshot automation.
//
// Conclusion: the scheduler derives 16:10 from America/New_York civil time on
// every iteration, catches up after restart, records market-closed days, retries
// failures, and persists last success. Automation has its own secret-free ledger
// whose content-derived event IDs make WAL replay idempotent even when a copy
// already contains non-tail rows. It never fabricates an operator principal or
// challenge. A daily_full cache whose refresh started or completed before
// finality is rejected.

import (
	"bytes"
	"context"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"errors"
	"fmt"
	"log"
	"os"
	"path/filepath"
	"strings"
	"sync"
	"time"

	portfoliomodel "github.com/koreainvestment/open-trading-api/api-gateway-go/portfolio"
)

const (
	portfolioAutomationRetry  = 5 * time.Minute
	portfolioAutomationHour   = 16
	portfolioAutomationMinute = 10
)

type PortfolioAutomationClock interface {
	Now() time.Time
	After(time.Duration) <-chan time.Time
}

type realPortfolioAutomationClock struct{}

func (realPortfolioAutomationClock) Now() time.Time { return time.Now() }
func (realPortfolioAutomationClock) After(wait time.Duration) <-chan time.Time {
	return time.After(wait)
}

type portfolioAutomationState struct {
	SchemaVersion   int                             `json:"schema_version"`
	CurrentDay      *portfoliomodel.CaptureDayState `json:"current_day,omitempty"`
	LastSuccessDate string                          `json:"last_success_date"`
	ResultClass     string                          `json:"result_class"`
	UpdatedAt       time.Time                       `json:"updated_at"`
}

type portfolioAutomationLedgerRecord struct {
	EventID            string    `json:"event_id"`
	NewScopes          int       `json:"new_scopes"`
	ReusedScopes       int       `json:"reused_scopes"`
	CompleteAccounts   int       `json:"complete_accounts"`
	UnrecordedAccounts int       `json:"unrecorded_accounts"`
	SchemaVersion      int       `json:"schema_version"`
	At                 time.Time `json:"at"`
	LogicalDate        string    `json:"logical_date"`
	Phase              string    `json:"phase"`
	ResultClass        string    `json:"result_class"`
	SnapshotCount      int       `json:"snapshot_count"`
	ErrorClass         string    `json:"error_class,omitempty"`
}

type portfolioAutomationStore struct {
	root      string
	mu        sync.Mutex
	admission interface {
		AdmitGeneration(string, func() error) error
		AdmitGenerationMutation(string, string, string, json.RawMessage, func() error) error
	}
	generationID string
}

func newPortfolioAutomationStore(dataRoot string) *portfolioAutomationStore {
	return &portfolioAutomationStore{root: filepath.Join(dataRoot, "portfolio", "automation")}
}

func (s *portfolioAutomationStore) bindGenerationAdmission(admission interface {
	AdmitGeneration(string, func() error) error
	AdmitGenerationMutation(string, string, string, json.RawMessage, func() error) error
}, generationID string) {
	s.mu.Lock()
	defer s.mu.Unlock()
	s.admission, s.generationID = admission, generationID
}

func (s *portfolioAutomationStore) readState() (portfolioAutomationState, error) {
	payload, err := os.ReadFile(filepath.Join(s.root, "state.json"))
	if err != nil {
		return portfolioAutomationState{}, err
	}
	var state portfolioAutomationState
	if err := json.Unmarshal(payload, &state); err != nil {
		return portfolioAutomationState{}, err
	}
	if state.SchemaVersion != 1 && state.SchemaVersion != 2 {
		return portfolioAutomationState{}, fmt.Errorf("unsupported portfolio automation state")
	}
	return state, nil
}

func (s *portfolioAutomationStore) writeState(state portfolioAutomationState) error {
	if s.admission != nil {
		payload, err := json.Marshal(state)
		if err != nil {
			return err
		}
		return s.admission.AdmitGenerationMutation(s.generationID, "portfolio.automation.state", "bundle", payload, func() error { return s.writeStatePinned(state) })
	}
	return s.writeStatePinned(state)
}

func (s *portfolioAutomationStore) writeStatePinned(state portfolioAutomationState) error {
	s.mu.Lock()
	defer s.mu.Unlock()
	if err := os.MkdirAll(s.root, 0o750); err != nil {
		return err
	}
	payload, err := json.MarshalIndent(state, "", "  ")
	if err != nil {
		return err
	}
	payload = append(payload, '\n')
	return writePortfolioAutomationAtomic(s.root, "state.json", payload)
}

func (s *portfolioAutomationStore) appendLedger(record portfolioAutomationLedgerRecord) error {
	record, err := normalizePortfolioAutomationLedgerRecord(record)
	if err != nil {
		return err
	}
	if s.admission != nil {
		payload, err := json.Marshal(record)
		if err != nil {
			return err
		}
		return s.admission.AdmitGenerationMutation(s.generationID, "portfolio.automation.ledger", "bundle", payload, func() error { return s.appendLedgerPinned(record) })
	}
	return s.appendLedgerPinned(record)
}

func (s *portfolioAutomationStore) applyLedgerMutation(payload json.RawMessage) error {
	var record portfolioAutomationLedgerRecord
	if err := json.Unmarshal(payload, &record); err != nil {
		return err
	}
	record, err := normalizePortfolioAutomationLedgerRecord(record)
	if err != nil {
		return err
	}
	want, err := json.Marshal(record)
	if err != nil {
		return err
	}
	s.mu.Lock()
	defer s.mu.Unlock()
	path := filepath.Join(s.root, "ledger.jsonl")
	if raw, readErr := os.ReadFile(path); readErr == nil {
		for _, line := range bytes.Split(bytes.TrimSpace(raw), []byte{'\n'}) {
			if len(bytes.TrimSpace(line)) == 0 {
				continue
			}
			var existing portfolioAutomationLedgerRecord
			if err := json.Unmarshal(line, &existing); err != nil {
				return fmt.Errorf("invalid portfolio automation ledger row: %w", err)
			}
			existing, err = normalizePortfolioAutomationLedgerRecord(existing)
			if err != nil {
				return err
			}
			if existing.EventID != record.EventID {
				continue
			}
			existingRaw, marshalErr := json.Marshal(existing)
			if marshalErr != nil {
				return marshalErr
			}
			if !bytes.Equal(existingRaw, want) {
				return fmt.Errorf("portfolio automation ledger event identity conflict")
			}
			return nil
		}
	} else if !os.IsNotExist(readErr) {
		return readErr
	}
	return s.appendLedgerPinnedLocked(record)
}

func (s *portfolioAutomationStore) appendLedgerPinned(record portfolioAutomationLedgerRecord) error {
	var err error
	record, err = normalizePortfolioAutomationLedgerRecord(record)
	if err != nil {
		return err
	}
	s.mu.Lock()
	defer s.mu.Unlock()
	return s.appendLedgerPinnedLocked(record)
}

func (s *portfolioAutomationStore) appendLedgerPinnedLocked(record portfolioAutomationLedgerRecord) error {
	if err := os.MkdirAll(s.root, 0o750); err != nil {
		return err
	}
	payload, err := json.Marshal(record)
	if err != nil {
		return err
	}
	payload = append(payload, '\n')
	path := filepath.Join(s.root, "ledger.jsonl")
	file, err := os.OpenFile(path, os.O_CREATE|os.O_APPEND|os.O_WRONLY, 0o640)
	if err != nil {
		return err
	}
	if _, err := file.Write(payload); err != nil {
		_ = file.Close()
		return err
	}
	if err := file.Sync(); err != nil {
		_ = file.Close()
		return err
	}
	return file.Close()
}

func normalizePortfolioAutomationLedgerRecord(record portfolioAutomationLedgerRecord) (portfolioAutomationLedgerRecord, error) {
	provided := record.EventID
	record.EventID = ""
	raw, err := json.Marshal(record)
	if err != nil {
		return portfolioAutomationLedgerRecord{}, err
	}
	digest := sha256.Sum256(raw)
	expected := "sha256:" + hex.EncodeToString(digest[:])
	if provided != "" && provided != expected {
		return portfolioAutomationLedgerRecord{}, fmt.Errorf("portfolio automation ledger event identity mismatch")
	}
	record.EventID = expected
	return record, nil
}

func writePortfolioAutomationAtomic(directory, name string, payload []byte) error {
	temporary, err := os.CreateTemp(directory, ".automation-*.tmp")
	if err != nil {
		return err
	}
	temporaryPath := temporary.Name()
	removeTemporary := true
	defer func() {
		_ = temporary.Close()
		if removeTemporary {
			_ = os.Remove(temporaryPath)
		}
	}()
	if err := temporary.Chmod(0o640); err != nil {
		return err
	}
	if _, err := temporary.Write(payload); err != nil {
		return err
	}
	if err := temporary.Sync(); err != nil {
		return err
	}
	if err := temporary.Close(); err != nil {
		return err
	}
	if err := os.Rename(temporaryPath, filepath.Join(directory, name)); err != nil {
		return err
	}
	removeTemporary = false
	dir, err := os.Open(directory)
	if err != nil {
		return err
	}
	defer dir.Close()
	return dir.Sync()
}

type PortfolioAutomation struct {
	deps  *Deps
	clock PortfolioAutomationClock
	store *portfolioAutomationStore
}

func NewPortfolioAutomation(deps *Deps, clock PortfolioAutomationClock) *PortfolioAutomation {
	if clock == nil {
		clock = realPortfolioAutomationClock{}
	}
	dataRoot := ""
	if deps != nil {
		dataRoot = deps.DataRoot
	}
	return &PortfolioAutomation{deps: deps, clock: clock, store: newPortfolioAutomationStore(dataRoot)}
}

func portfolioAutomationET() *time.Location {
	location, err := time.LoadLocation("America/New_York")
	if err != nil {
		panic(err)
	}
	return location
}

func portfolioAutomationFinality(logicalDate string) (time.Time, error) {
	cutoff, err := portfoliomodel.GlobalCutoff(logicalDate)
	if err != nil {
		return time.Time{}, err
	}
	return cutoff.Add(portfolioFinalityWait), nil
}

func portfolioAutomationDueAt(now time.Time, lastSuccessDate string) time.Time {
	location := portfolioAutomationET()
	local := now.In(location)
	today := local.Format("2006-01-02")
	due := time.Date(local.Year(), local.Month(), local.Day(), portfolioAutomationHour, portfolioAutomationMinute, 0, 0, location)
	if local.Before(due) || lastSuccessDate != today {
		return due
	}
	tomorrow := local.AddDate(0, 0, 1)
	return time.Date(tomorrow.Year(), tomorrow.Month(), tomorrow.Day(), portfolioAutomationHour, portfolioAutomationMinute, 0, 0, location)
}

func (automation *PortfolioAutomation) RunOnce(ctx context.Context) error {
	if automation == nil || automation.deps == nil {
		return fmt.Errorf("portfolio automation runtime unavailable")
	}
	bundle, release, acquireErr := acquirePortfolioGeneration(ctx, automation.deps)
	if acquireErr != nil || bundle.Refresh == nil || bundle.Snapshots == nil {
		return fmt.Errorf("portfolio generation is unavailable")
	}
	defer release()
	generationStore := bundle.AutomationStore
	if generationStore == nil {
		generationStore = automation.store
	}
	now := automation.clock.Now().UTC()
	logicalDate := portfoliomodel.SnapshotLogicalDateAt(now)
	finality, err := portfolioAutomationFinality(logicalDate)
	if err != nil {
		return err
	}
	if now.Before(finality) {
		return fmt.Errorf("portfolio automation is not due before %s", finality.Format(time.RFC3339))
	}
	state, stateErr := generationStore.readState()
	if stateErr == nil && state.SchemaVersion == 2 && state.LastSuccessDate == logicalDate {
		day, e := bundle.Snapshots.ReadCaptureDay(logicalDate)
		if e == nil && (day.Status == "complete" || day.Status == "market_closed") && bundle.Snapshots.VerifyDay(day) && captureRegistrationBrokersMatch(day.Expected, bundle.Refresh.RegisteredBrokers()) {
			return nil
		}
	}
	if stateErr != nil && !os.IsNotExist(stateErr) {
		return stateErr
	}
	started := portfolioAutomationLedgerRecord{
		SchemaVersion: 2, At: now, LogicalDate: logicalDate,
		Phase: "intent", ResultClass: "started",
	}
	if err := generationStore.appendLedger(started); err != nil {
		return err
	}
	recordFailure := func(class string) error {
		cache, _ := bundle.Refresh.Latest()
		cache.Mode = portfoliomodel.RefreshFastBalance
		failedPlan := portfoliomodel.EvaluationPlan{LogicalDate: logicalDate, Status: "unavailable", Reason: class}
		captured, e := bundle.Snapshots.CaptureDay(cache, failedPlan, portfoliomodel.ExchangeRate{}, bundle.Refresh.RegisteredBrokers(), automation.clock.Now().UTC())
		if e != nil {
			return e
		}
		if e = generationStore.writeState(portfolioAutomationState{SchemaVersion: 2, LastSuccessDate: state.LastSuccessDate, ResultClass: "failed", UpdatedAt: automation.clock.Now().UTC(), CurrentDay: &captured.Day}); e != nil {
			return e
		}
		return generationStore.appendLedger(portfolioAutomationLedgerRecord{
			SchemaVersion: 2, At: automation.clock.Now().UTC(), LogicalDate: logicalDate,
			Phase: "result", ResultClass: "failed", ErrorClass: class,
		})
	}

	// A killed collection must not erase the date's expected account set. Do not
	// borrow yesterday's successful account refs or wait for today's first reply.
	if err := bundle.Snapshots.PrepareCaptureDay(logicalDate, bundle.Refresh.RegisteredBrokers(), now); err != nil {
		return err
	}

	plan, rate, err := tossPortfolioEvaluation(ctx, automation.deps, now, logicalDate)
	if err != nil {
		_ = recordFailure("market_info_unavailable")
		return err
	}
	if plan.Reason == "both_markets_closed" {
		if err := generationStore.appendLedger(portfolioAutomationLedgerRecord{
			SchemaVersion: 2, At: automation.clock.Now().UTC(), LogicalDate: logicalDate,
			Phase: "result", ResultClass: "market_closed",
		}); err != nil {
			return err
		}
		cache, _ := bundle.Refresh.Latest()
		captured, e := bundle.Snapshots.CaptureDay(cache, plan, rate, bundle.Refresh.RegisteredBrokers(), now)
		if e != nil {
			return e
		}
		return generationStore.writeState(portfolioAutomationState{SchemaVersion: 2, LastSuccessDate: logicalDate, ResultClass: "market_closed", UpdatedAt: now, CurrentDay: &captured.Day})
	}
	if !plan.Eligible {
		_ = recordFailure("close_not_final")
		return fmt.Errorf("portfolio close is not final")
	}
	cache, refreshErr := bundle.Refresh.RefreshPinned(ctx, portfoliomodel.RefreshDailyFull, portfolioAutomationLedgerRequest(automation.clock.Now().UTC()))
	if refreshErr != nil {
		var cooldown *portfoliomodel.CooldownError
		if !errors.As(refreshErr, &cooldown) {
			_ = recordFailure("portfolio_read_unavailable")
			return refreshErr
		}
	}
	if cache.StartedAt.Before(finality) || cache.CompletedAt.Before(finality) {
		_ = recordFailure("pre_finality_refresh")
		return fmt.Errorf("daily_full refresh is older than finality")
	}
	captured, captureErr := bundle.Snapshots.CaptureDay(cache, plan, rate, bundle.Refresh.RegisteredBrokers(), automation.clock.Now().UTC())
	if captureErr != nil {
		_ = recordFailure("capture_write_failure")
		return captureErr
	}
	completedAt := automation.clock.Now().UTC()
	resultClass := "partial"
	lastSuccess := state.LastSuccessDate
	if captured.Day.Status == "complete" {
		resultClass = "success"
		lastSuccess = logicalDate
	}
	if err := generationStore.appendLedger(portfolioAutomationLedgerRecord{SchemaVersion: 2, At: completedAt, LogicalDate: logicalDate, Phase: "result", ResultClass: resultClass, SnapshotCount: captured.NewScopes, NewScopes: captured.NewScopes, ReusedScopes: captured.ReusedScopes, CompleteAccounts: captured.CompleteAccounts, UnrecordedAccounts: captured.UnrecordedAccounts}); err != nil {
		return err
	}
	if err := generationStore.writeState(portfolioAutomationState{SchemaVersion: 2, LastSuccessDate: lastSuccess, ResultClass: resultClass, UpdatedAt: completedAt, CurrentDay: &captured.Day}); err != nil {
		return err
	}
	if resultClass != "success" {
		return fmt.Errorf("portfolio automatic snapshot is partial")
	}
	return nil
}

func portfolioAutomationEnabled() bool {
	switch strings.ToLower(strings.TrimSpace(os.Getenv("DAILY_PORTFOLIO_SNAPSHOT_ENABLED"))) {
	case "0", "false", "no", "off":
		return false
	default:
		return true
	}
}

func StartPortfolioAutomation(deps *Deps) {
	if !portfolioAutomationEnabled() || deps == nil || deps.PortfolioAutomation == nil {
		log.Printf("portfolio automation disabled or unavailable")
		return
	}
	go func() {
		for {
			store := deps.PortfolioAutomation.store
			release := func() {}
			if bundle, acquiredRelease, acquireErr := acquirePortfolioGeneration(context.Background(), deps); acquireErr == nil {
				if bundle.AutomationStore != nil {
					store = bundle.AutomationStore
				}
				release = acquiredRelease
			}
			state, err := store.readState()
			release()
			if err != nil && !os.IsNotExist(err) {
				log.Printf("portfolio automation state read failed: %v", err)
			}
			now := deps.PortfolioAutomation.clock.Now()
			due := portfolioAutomationDueAt(now, state.LastSuccessDate)
			wait := due.Sub(now)
			if wait > 0 {
				<-deps.PortfolioAutomation.clock.After(wait)
			}
			ctx, cancel := context.WithTimeout(context.Background(), 90*time.Second)
			err = deps.PortfolioAutomation.RunOnce(ctx)
			cancel()
			if err != nil {
				log.Printf("portfolio automation retryable failure: %v", err)
				<-deps.PortfolioAutomation.clock.After(portfolioAutomationRetry)
			}
		}
	}()
}

func captureRegistrationBrokersMatch(expected []portfoliomodel.Registration, brokers []string) bool {
	if len(expected) != len(brokers) {
		return false
	}
	counts := map[string]int{}
	for _, v := range expected {
		counts[v.Broker]++
	}
	for _, b := range brokers {
		counts[b]--
	}
	for _, n := range counts {
		if n != 0 {
			return false
		}
	}
	return true
}

// kt00015's dt/end_dt are Korean transaction dates. The NAV logical date remains
// ET; passing it as the ledger end date leaves the next KST morning unobserved.
// Keep the same existing -35-day window and the same single daily_full request.
func portfolioAutomationLedgerRequest(at time.Time) portfoliomodel.Request {
	return portfoliomodel.Request{UserID: "portfolio-automation", DateTo: at.In(kstZone).Format("2006-01-02")}
}
