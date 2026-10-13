package portfolio

// N13 U1: an immutable complete triplet precedes any scope write. Both manual
// capture and automation use this owner. A partial legacy date has no immutable
// input proof, so live data cannot fill its holes. Recovery consumes intent,
// never a later balance. A filesystem lock also serializes distinct Store
// instances; per-instance mutexes alone do not protect a restarted writer.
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
)

type CaptureIntent struct {
	SchemaVersion   int        `json:"schema_version"`
	InputGeneration string     `json:"input_generation"`
	Snapshots       []Snapshot `json:"snapshots"`
}
type CaptureResult struct {
	Reused          []bool     `json:"reused"`
	Snapshots       []Snapshot `json:"snapshots"`
	NewScopes       int        `json:"new_scopes"`
	ReusedScopes    int        `json:"reused_scopes"`
	InputGeneration string     `json:"input_generation"`
}

func captureGeneration(rows []Snapshot) (string, error) {
	b, e := json.Marshal(rows)
	if e != nil {
		return "", e
	}
	h := sha256.Sum256(b)
	return hex.EncodeToString(h[:]), nil
}
func (s *Store) captureRoot() string { return filepath.Join(filepath.Dir(s.root), "capture-intents") }
func (s *Store) capturePath(broker, ref, date string) string {
	return filepath.Join(s.captureRoot(), broker, ref, date+".json")
}
func (s *Store) captureLock() (*os.File, error) {
	if e := os.MkdirAll(s.captureRoot(), 0750); e != nil {
		return nil, e
	}
	f, e := os.OpenFile(filepath.Join(s.captureRoot(), ".writer.lock"), os.O_CREATE|os.O_RDWR, 0640)
	if e != nil {
		return nil, e
	}
	if e = syscall.Flock(int(f.Fd()), syscall.LOCK_EX); e != nil {
		f.Close()
		return nil, e
	}
	return f, nil
}
func unlockCapture(f *os.File) { _ = syscall.Flock(int(f.Fd()), syscall.LOCK_UN); _ = f.Close() }
func readCapture(path string) (CaptureIntent, error) {
	b, e := os.ReadFile(path)
	if e != nil {
		return CaptureIntent{}, e
	}
	var v CaptureIntent
	if e = json.Unmarshal(b, &v); e != nil {
		return v, e
	}
	if v.SchemaVersion != 1 {
		return v, fmt.Errorf("capture_intent_invalid")
	}
	rows, e := validTriplet(v.Snapshots)
	if e != nil {
		return v, e
	}
	g, e := captureGeneration(rows)
	if e != nil || g != v.InputGeneration {
		return v, fmt.Errorf("capture_intent_conflict")
	}
	v.Snapshots = rows
	return v, nil
}
func validTriplet(input []Snapshot) ([]Snapshot, error) {
	if len(input) != 3 {
		return nil, fmt.Errorf("triplet_ineligible")
	}
	rows := append([]Snapshot(nil), input...)
	sort.Slice(rows, func(i, j int) bool { return rows[i].Scope < rows[j].Scope })
	seen := map[string]bool{}
	for _, v := range rows {
		if e := validateSnapshotKey(v.Broker, v.AccountRef, v.Scope, v.LogicalDate); e != nil {
			return nil, e
		}
		if seen[v.Scope] || v.SchemaVersion != SchemaVersion || v.NAVBasis != NAVBasisCorrectedGross || !finite(v.NAVKRW) || v.NAVKRW < 0 {
			return nil, fmt.Errorf("triplet_ineligible")
		}
		seen[v.Scope] = true
		if v.Broker != rows[0].Broker || v.AccountRef != rows[0].AccountRef || v.LogicalDate != rows[0].LogicalDate || !v.AsOf.Equal(rows[0].AsOf) || !reflect.DeepEqual(v.Components, rows[0].Components) || !reflect.DeepEqual(v.ExchangeRate, rows[0].ExchangeRate) {
			return nil, fmt.Errorf("triplet_input_mismatch")
		}
	}
	return rows, nil
}

// captureFailpoint is set only by package tests, before starting any writer.
// It receives intent/scope:<scope>/complete after the corresponding durable step.
// Production constructors never set it.
func (s *Store) captureStep(step string) error {
	if s.captureFailpoint != nil {
		return s.captureFailpoint(step)
	}
	return nil
}
func (s *Store) CaptureTriplet(input []Snapshot) (CaptureResult, error) {
	rows, e := validTriplet(input)
	if e != nil {
		return CaptureResult{}, e
	}
	lock, e := s.captureLock()
	if e != nil {
		return CaptureResult{}, e
	}
	defer unlockCapture(lock)
	path := s.capturePath(rows[0].Broker, rows[0].AccountRef, rows[0].LogicalDate)
	intent, e := readCapture(path)
	if os.IsNotExist(e) {
		for i, v := range rows {
			for _, p := range []string{s.path(v.Broker, v.AccountRef, v.Scope, v.LogicalDate), filepath.Join(s.root, v.Broker, v.AccountRef, v.Scope, v.LogicalDate+".json")} {
				if _, x := os.Lstat(p); x == nil {
					return CaptureResult{}, fmt.Errorf("legacy_coverage_unverified")
				} else if !os.IsNotExist(x) {
					return CaptureResult{}, x
				}
			}
			has, e := s.hasV2History(v.Broker, v.AccountRef, v.Scope)
			if e != nil {
				return CaptureResult{}, e
			}
			if !has {
				legacy, e := s.hasLegacyV1History(v.Broker, v.AccountRef, v.Scope)
				if e != nil {
					return CaptureResult{}, e
				}
				rows[i].BreakBefore = legacy
			}
		}
		generation, e := captureGeneration(rows)
		if e != nil {
			return CaptureResult{}, e
		}
		intent = CaptureIntent{1, generation, rows}
		payload, marshalErr := json.Marshal(intent)
		if marshalErr != nil {
			return CaptureResult{}, marshalErr
		}
		writeIntent := func() error { return writeCaptureAtomic(path, intent) }
		if s.admission != nil {
			e = s.admission.AdmitGenerationMutation(s.generationID, "portfolio.capture_intent", rows[0].AccountRef, payload, writeIntent)
		} else {
			e = writeIntent()
		}
		if e != nil {
			return CaptureResult{}, e
		}
		if e = s.captureStep("intent"); e != nil {
			return CaptureResult{}, e
		}
	} else if e != nil {
		return CaptureResult{}, e
	} else {
		// BreakBefore is a store migration fact, not a new live-input field.
		for i := range rows {
			rows[i].BreakBefore = intent.Snapshots[i].BreakBefore
		}
		g, e := captureGeneration(rows)
		if e != nil || g != intent.InputGeneration {
			return CaptureResult{}, fmt.Errorf("capture_input_conflict")
		}
	}
	return s.writeIntent(intent)
}

func (s *Store) ApplyCaptureIntentMutation(accountRef string, payload json.RawMessage) error {
	var intent CaptureIntent
	if err := json.Unmarshal(payload, &intent); err != nil || intent.SchemaVersion != 1 {
		return fmt.Errorf("capture_intent_invalid")
	}
	rows, err := validTriplet(intent.Snapshots)
	if err != nil {
		return err
	}
	for i := range rows {
		rows[i].AccountRef = accountRef
	}
	intent.Snapshots = rows
	intent.InputGeneration, err = captureGeneration(rows)
	if err != nil {
		return err
	}
	return writeCaptureAtomic(s.capturePath(rows[0].Broker, accountRef, rows[0].LogicalDate), intent)
}
func (s *Store) ResumeTriplet(broker, ref, date string) (CaptureResult, error) {
	if e := validateSnapshotKey(broker, ref, "global", date); e != nil {
		return CaptureResult{}, e
	}
	lock, e := s.captureLock()
	if e != nil {
		return CaptureResult{}, e
	}
	defer unlockCapture(lock)
	v, e := readCapture(s.capturePath(broker, ref, date))
	if e != nil {
		return CaptureResult{}, e
	}
	if v.Snapshots[0].Broker != broker || v.Snapshots[0].AccountRef != ref || v.Snapshots[0].LogicalDate != date {
		return CaptureResult{}, fmt.Errorf("capture_identity_mismatch")
	}
	return s.writeIntent(v)
}
func (s *Store) writeIntent(v CaptureIntent) (CaptureResult, error) {
	out := CaptureResult{Snapshots: []Snapshot{}, InputGeneration: v.InputGeneration}
	for _, row := range v.Snapshots {
		path := s.path(row.Broker, row.AccountRef, row.Scope, row.LogicalDate)
		if existing, e := readSnapshot(path); e == nil {
			a, _ := captureGeneration([]Snapshot{existing})
			b, _ := captureGeneration([]Snapshot{row})
			if a != b {
				return out, fmt.Errorf("capture_scope_conflict")
			}
		} else if !os.IsNotExist(e) {
			return out, e
		}
		saved, reused, e := s.Write(row)
		if e != nil {
			return out, e
		}
		out.Snapshots = append(out.Snapshots, saved)
		out.Reused = append(out.Reused, reused)
		if reused {
			out.ReusedScopes++
		} else {
			out.NewScopes++
		}
		if e = s.captureStep("scope:" + row.Scope); e != nil {
			return out, e
		}
	}
	if e := s.captureStep("complete"); e != nil {
		return out, e
	}
	return out, nil
}
func writeCaptureAtomic(path string, value any) error {
	dir := filepath.Dir(path)
	if e := os.MkdirAll(dir, 0750); e != nil {
		return e
	}
	b, e := json.MarshalIndent(value, "", "  ")
	if e != nil {
		return e
	}
	b = append(b, '\n')
	f, e := os.CreateTemp(dir, ".capture-*.tmp")
	if e != nil {
		return e
	}
	defer os.Remove(f.Name())
	defer f.Close()
	if e = f.Chmod(0640); e != nil {
		return e
	}
	if _, e = f.Write(b); e != nil {
		return e
	}
	if e = f.Sync(); e != nil {
		return e
	}
	if e = f.Close(); e != nil {
		return e
	}
	if e = os.Rename(f.Name(), path); e != nil {
		return e
	}
	d, e := os.Open(dir)
	if e != nil {
		return e
	}
	defer d.Close()
	return d.Sync()
}
