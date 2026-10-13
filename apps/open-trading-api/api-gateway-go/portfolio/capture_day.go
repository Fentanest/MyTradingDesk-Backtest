package portfolio

// Date-local registration slots precede account completeness. A failed source
// remains expected even before its HMAC reference is known. First identity
// confirmation binds only this date; replacing a confirmed identity or changing
// the registered slots cannot rewrite historical composition. Complete accounts
// are recovered independently from their original immutable triplets.
import (
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"fmt"
	"os"
	"path/filepath"
	"reflect"
	"sort"
	"syscall"
	"time"
)

type Registration struct {
	Broker     string `json:"broker"`
	AccountRef string `json:"account_ref"`
}
type CaptureAccountState struct {
	Registration
	State           string `json:"state"`
	Reason          string `json:"reason"`
	InputGeneration string `json:"input_generation"`
}
type CaptureDayState struct {
	Diagnostics             []SourceDiagnostic    `json:"diagnostics,omitempty"`
	SchemaVersion           int                   `json:"schema_version"`
	LogicalDate             string                `json:"logical_date"`
	Expected                []Registration        `json:"expected"`
	ConfigurationGeneration string                `json:"configuration_generation"`
	Accounts                []CaptureAccountState `json:"accounts"`
	Plan                    EvaluationPlan        `json:"plan"`
	UpdatedAt               time.Time             `json:"updated_at"`
	Status                  string                `json:"status"`
}
type CaptureDayResult struct {
	Day                                                           CaptureDayState
	Captures                                                      []CaptureResult
	Errors                                                        []AccountError
	NewScopes, ReusedScopes, CompleteAccounts, UnrecordedAccounts int
}

func (s *Store) dayRoot() string { return filepath.Join(filepath.Dir(s.root), "automation", "days") }
func (s *Store) ReadCaptureDay(date string) (CaptureDayState, error) {
	if _, e := LogicalUTCDate(date); e != nil {
		return CaptureDayState{}, e
	}
	b, e := os.ReadFile(filepath.Join(s.dayRoot(), date+".json"))
	if e != nil {
		return CaptureDayState{}, e
	}
	var v CaptureDayState
	if e = json.Unmarshal(b, &v); e != nil {
		return v, e
	}
	if v.SchemaVersion != 2 || v.LogicalDate != date || v.Plan.LogicalDate != date || len(v.Expected) != len(v.Accounts) {
		return v, fmt.Errorf("capture_day_invalid")
	}
	_, generation, err := bindRegistration(nil, v.Expected)
	if err != nil || generation != v.ConfigurationGeneration {
		return v, fmt.Errorf("capture_day_invalid")
	}
	seen := map[string]bool{}
	for i, expected := range v.Expected {
		key := expected.Broker + "\x00" + expected.AccountRef
		if seen[key] || v.Accounts[i].Registration != expected {
			return v, fmt.Errorf("capture_day_invalid")
		}
		seen[key] = true
		if v.Accounts[i].State == "complete" && (expected.AccountRef == "" || len(v.Accounts[i].InputGeneration) != 64) {
			return v, fmt.Errorf("capture_day_invalid")
		}
	}
	return v, nil
}
func (s *Store) CaptureDays() ([]CaptureDayState, error) {
	entries, e := os.ReadDir(s.dayRoot())
	if os.IsNotExist(e) {
		return []CaptureDayState{}, nil
	}
	if e != nil {
		return nil, e
	}
	out := []CaptureDayState{}
	for _, v := range entries {
		if v.IsDir() || len(v.Name()) != 15 || filepath.Ext(v.Name()) != ".json" {
			continue
		}
		d, e := s.ReadCaptureDay(v.Name()[:10])
		if e != nil {
			return nil, e
		}
		out = append(out, d)
	}
	sort.Slice(out, func(i, j int) bool { return out[i].LogicalDate < out[j].LogicalDate })
	return out, nil
}
func registrations(overview Overview, brokers []string) []Registration {
	out := []Registration{}
	seen := map[string]bool{}
	for _, a := range overview.Accounts {
		out = append(out, Registration{a.Broker, a.AccountRef})
		seen[a.Broker] = true
	}
	for _, v := range overview.Errors {
		if !seen[v.Broker] {
			out = append(out, Registration{Broker: v.Broker})
			seen[v.Broker] = true
		}
	}
	for _, b := range brokers {
		if !seen[b] {
			out = append(out, Registration{Broker: b})
			seen[b] = true
		}
	}
	sort.Slice(out, func(i, j int) bool {
		if out[i].Broker != out[j].Broker {
			return out[i].Broker < out[j].Broker
		}
		return out[i].AccountRef < out[j].AccountRef
	})
	return out
}
func bindRegistration(previous, current []Registration) ([]Registration, string, error) {
	out := append([]Registration(nil), current...)
	if previous != nil {
		if len(previous) != len(current) {
			return nil, "", fmt.Errorf("registration_changed")
		}
		for i, old := range previous {
			if old.Broker != current[i].Broker {
				return nil, "", fmt.Errorf("registration_changed")
			}
			if old.AccountRef != "" {
				if current[i].AccountRef != "" && current[i].AccountRef != old.AccountRef {
					return nil, "", fmt.Errorf("registration_changed")
				}
				out[i].AccountRef = old.AccountRef
			}
		}
	}
	if len(out) == 0 {
		return out, "", nil
	}
	unknown := false
	seen := map[string]bool{}
	for _, r := range out {
		if !brokerPattern.MatchString(r.Broker) {
			return nil, "", fmt.Errorf("registration_invalid")
		}
		key := r.Broker + "\x00" + r.AccountRef
		if seen[key] {
			return nil, "", fmt.Errorf("registration_invalid")
		}
		seen[key] = true
		if r.AccountRef == "" {
			unknown = true
			continue
		}
		if !refPattern.MatchString(r.AccountRef) {
			return nil, "", fmt.Errorf("registration_invalid")
		}
	}
	if unknown {
		return out, "", nil
	}
	b, _ := json.Marshal(out)
	h := sha256.Sum256(b)
	return out, hex.EncodeToString(h[:]), nil
}

// PrepareCaptureDay durably freezes registration before any external collection.
// Existing same-date identities and completion stay untouched. Binding refs from
// an older overview here would retroactively assert account identity, so only the
// configured slots are accepted; CaptureDay binds current successful evidence.
func (s *Store) PrepareCaptureDay(date string, brokers []string, now time.Time) error {
	if _, err := LogicalUTCDate(date); err != nil {
		return err
	}
	lock, err := s.lockCaptureDay()
	if err != nil {
		return err
	}
	defer lock.Close()
	defer syscall.Flock(int(lock.Fd()), syscall.LOCK_UN)
	previous, err := s.ReadCaptureDay(date)
	if err != nil && !os.IsNotExist(err) {
		return err
	}
	var old []Registration
	if err == nil {
		old = previous.Expected
	}
	expected, generation, bindErr := bindRegistration(old, registrations(Overview{}, brokers))
	if bindErr != nil {
		return bindErr
	}
	if err == nil {
		return nil
	}
	day := CaptureDayState{SchemaVersion: 2, LogicalDate: date, Expected: expected,
		ConfigurationGeneration: generation, Accounts: []CaptureAccountState{},
		Plan:      EvaluationPlan{LogicalDate: date, Status: "unavailable", Reason: "collection_pending"},
		UpdatedAt: now.UTC(), Status: "pending"}
	for _, registration := range expected {
		day.Accounts = append(day.Accounts, CaptureAccountState{Registration: registration, State: "pending", Reason: "source_unavailable"})
	}
	return s.writeCaptureDay(day)
}

func (s *Store) lockCaptureDay() (*os.File, error) {
	if err := os.MkdirAll(s.dayRoot(), 0750); err != nil {
		return nil, err
	}
	lock, err := os.OpenFile(filepath.Join(s.dayRoot(), ".writer.lock"), os.O_CREATE|os.O_RDWR, 0640)
	if err != nil {
		return nil, err
	}
	if err = syscall.Flock(int(lock.Fd()), syscall.LOCK_EX); err != nil {
		lock.Close()
		return nil, err
	}
	return lock, nil
}

func (s *Store) CaptureDay(cache OverviewCache, plan EvaluationPlan, rate ExchangeRate, brokers []string, now time.Time) (CaptureDayResult, error) {
	out := CaptureDayResult{Captures: []CaptureResult{}, Errors: []AccountError{}}
	if _, e := LogicalUTCDate(plan.LogicalDate); e != nil {
		return out, e
	}
	lock, e := s.lockCaptureDay()
	if e != nil {
		return out, e
	}
	defer lock.Close()
	defer syscall.Flock(int(lock.Fd()), syscall.LOCK_UN)
	previous, e := s.ReadCaptureDay(plan.LogicalDate)
	if e != nil && !os.IsNotExist(e) {
		return out, e
	}
	var old []Registration
	if e == nil {
		old = previous.Expected
	}
	expected, generation, e := bindRegistration(old, registrations(cache.Overview, brokers))
	if e != nil {
		return out, e
	}
	day := CaptureDayState{SchemaVersion: 2, LogicalDate: plan.LogicalDate, Expected: expected, ConfigurationGeneration: generation, Accounts: []CaptureAccountState{}, Plan: plan, UpdatedAt: now.UTC(), Status: "pending"}
	day.Diagnostics = append([]SourceDiagnostic(nil), cache.Overview.Diagnostics...)
	for _, a := range cache.Overview.Accounts {
		day.Diagnostics = append(day.Diagnostics, a.Diagnostics...)
	}
	prior := map[string]CaptureAccountState{}
	for _, v := range previous.Accounts {
		prior[v.Broker+"\x00"+v.AccountRef] = v
	}
	for _, v := range expected {
		a := CaptureAccountState{Registration: v, State: "pending"}
		if x, ok := prior[v.Broker+"\x00"+v.AccountRef]; ok {
			a = x
		}
		day.Accounts = append(day.Accounts, a)
	}
	if e = s.writeCaptureDay(day); e != nil {
		return out, e
	}
	accounts := map[string]Account{}
	for _, a := range cache.Overview.Accounts {
		accounts[a.Broker+"\x00"+a.AccountRef] = a
	}
	freshness := cache.Mode == RefreshDailyFull && !cache.StartedAt.IsZero() && !cache.CompletedAt.Before(cache.StartedAt) && !cache.StartedAt.Before(plan.Cutoff.Add(10*time.Minute)) && SnapshotLogicalDateAt(cache.StartedAt) == plan.LogicalDate && SnapshotLogicalDateAt(cache.CompletedAt) == plan.LogicalDate && SnapshotLogicalDateAt(cache.Overview.AsOf) == plan.LogicalDate && SnapshotLogicalDateAt(now) == plan.LogicalDate
	for i := range day.Accounts {
		status := &day.Accounts[i]
		status.State = "partial"
		status.Reason = "source_unavailable"
		// Intent recovery is independent of the current balance and is allowed after
		// a source fails; that source cannot overwrite a previously durable scope.
		var result CaptureResult
		var captureErr error
		hasIntent := false
		if status.AccountRef != "" {
			_, x := os.Stat(s.capturePath(status.Broker, status.AccountRef, plan.LogicalDate))
			hasIntent = x == nil
			if x != nil && !os.IsNotExist(x) {
				captureErr = x
			}
		}
		if hasIntent {
			result, captureErr = s.ResumeTriplet(status.Broker, status.AccountRef, plan.LogicalDate)
		} else if a, ok := accounts[status.Broker+"\x00"+status.AccountRef]; ok && captureErr == nil {
			if !freshness || (!a.AsOf.IsZero() && SnapshotLogicalDateAt(a.AsOf) != plan.LogicalDate) {
				status.Reason = "source_logical_date_unverified"
			} else {
				rows, errs := BuildSnapshots(Overview{AsOf: cache.Overview.AsOf, Accounts: []Account{a}}, plan, rate)
				if len(rows) == 3 && len(errs) == 0 {
					result, captureErr = s.CaptureTriplet(rows)
				} else {
					status.Reason = "triplet_ineligible"
					if len(errs) > 0 {
						status.Reason = errs[0].ErrorClass
					}
				}
			}
		}
		if captureErr != nil {
			status.State = "write_error"
			status.Reason = "capture_write_error"
			switch captureErr.Error() {
			case "legacy_coverage_unverified", "capture_input_conflict", "capture_scope_conflict", "capture_intent_conflict":
				status.Reason = captureErr.Error()
			}
			out.Errors = append(out.Errors, AccountError{Broker: status.Broker, ErrorClass: status.Reason, Message: "account capture unavailable"})
		} else if len(result.Snapshots) == 3 {
			status.State = "complete"
			status.Reason = ""
			status.InputGeneration = result.InputGeneration
			out.Captures = append(out.Captures, result)
			out.NewScopes += result.NewScopes
			out.ReusedScopes += result.ReusedScopes
			out.CompleteAccounts++
		}
		if status.State != "complete" {
			if captureErr == nil {
				out.Errors = append(out.Errors, AccountError{Broker: status.Broker, ErrorClass: status.Reason, Message: "account capture unavailable"})
			}
			out.UnrecordedAccounts++
		}
		day.UpdatedAt = now.UTC()
		if e = s.writeCaptureDay(day); e != nil {
			out.Day = day
			return out, e
		}
	}
	day.Status = "partial"
	if len(expected) > 0 && out.UnrecordedAccounts == 0 && generation != "" {
		day.Status = "complete"
	}
	if plan.Reason == "both_markets_closed" {
		day.Status = "market_closed"
	}
	if e = s.writeCaptureDay(day); e != nil {
		return out, e
	}
	out.Day = day
	return out, nil
}

func (s *Store) writeCaptureDay(day CaptureDayState) error {
	payload, err := json.Marshal(day)
	if err != nil {
		return err
	}
	write := func() error { return writeCaptureAtomic(filepath.Join(s.dayRoot(), day.LogicalDate+".json"), day) }
	if s.admission != nil {
		return s.admission.AdmitGenerationMutation(s.generationID, "portfolio.capture_day", "bundle", payload, write)
	}
	return write()
}

func (s *Store) ApplyCaptureDayMutation(payload json.RawMessage, refs map[string]string) error {
	var day CaptureDayState
	if err := json.Unmarshal(payload, &day); err != nil || day.SchemaVersion != 2 || day.LogicalDate == "" || len(day.Expected) != len(day.Accounts) {
		return fmt.Errorf("capture_day_invalid")
	}
	for i := range day.Expected {
		oldRef := day.Expected[i].AccountRef
		if oldRef == "" {
			continue
		}
		mapped := refs[oldRef]
		if mapped == "" {
			mapped = oldRef
		}
		day.Expected[i].AccountRef = mapped
		day.Accounts[i].AccountRef = mapped
		if day.Accounts[i].State == "complete" {
			intent, err := readCapture(s.capturePath(day.Accounts[i].Broker, mapped, day.LogicalDate))
			if err != nil {
				return err
			}
			day.Accounts[i].InputGeneration = intent.InputGeneration
		}
	}
	_, generation, err := bindRegistration(nil, day.Expected)
	if err != nil {
		return err
	}
	day.ConfigurationGeneration = generation
	return writeCaptureAtomic(filepath.Join(s.dayRoot(), day.LogicalDate+".json"), day)
}

// VerifyDay is read-only. A completion marker alone is not proof that the three
// original scope files survived a crash or that their bytes still match intent.
func (s *Store) VerifyDay(day CaptureDayState) bool {
	if day.Status == "market_closed" {
		return ConfirmedClosedDay(day)
	}
	if day.Status != "complete" || day.ConfigurationGeneration == "" || len(day.Accounts) == 0 {
		return false
	}
	for _, a := range day.Accounts {
		if a.State != "complete" {
			return false
		}
		intent, e := readCapture(s.capturePath(a.Broker, a.AccountRef, day.LogicalDate))
		if e != nil || intent.InputGeneration != a.InputGeneration {
			return false
		}
		for _, row := range intent.Snapshots {
			if row.Broker != a.Broker || row.AccountRef != a.AccountRef || row.LogicalDate != day.LogicalDate {
				return false
			}
			saved, e := readSnapshot(s.path(row.Broker, row.AccountRef, row.Scope, row.LogicalDate))
			if e != nil || !reflect.DeepEqual(saved, row) {
				return false
			}
		}
	}
	return true
}
func (s *Store) PerformanceDays() ([]CaptureDayState, error) {
	days, e := s.CaptureDays()
	if e != nil {
		return nil, e
	}
	for i := range days {
		if !s.VerifyDay(days[i]) {
			days[i].Status = "coverage_unverified"
		}
	}
	return days, nil
}

// Only the existing two-market calendar proof can bridge a date without a NAV.
// Weekdays/weekends are not inferred from the browser or local calendar.
func ConfirmedClosedDay(day CaptureDayState) bool {
	if day.Status != "market_closed" || day.Plan.Reason != "both_markets_closed" || len(day.Plan.Components) != 2 {
		return false
	}
	seen := map[string]bool{}
	for _, c := range day.Plan.Components {
		if !c.Holiday || c.Status != "closed" || c.TradingDate != day.LogicalDate || seen[c.Market] || (c.Market != "kr" && c.Market != "us") {
			return false
		}
		seen[c.Market] = true
	}
	return seen["kr"] && seen["us"]
}
