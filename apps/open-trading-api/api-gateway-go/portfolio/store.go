package portfolio

// Snapshot store boundary.
//
// F4 conclusion: operator-authenticated onboarding may enumerate persisted
// global histories without constructing a broker Source or performing fan-out.
// N4 writes date.v2.json beside preserved date.json v1 files. The first v2 point
// after any v1 history is marked break_before/nav_basis_changed; numerically
// promoting the old total-only NAV was rejected because its double-counted cash
// cannot be reconstructed. Returning raw account identities or treating the
// store as a public endpoint was rejected because snapshots contain valuation.

import (
	"encoding/json"
	"fmt"
	"os"
	"path/filepath"
	"regexp"
	"sort"
	"strings"
	"sync"
)

var (
	brokerPattern = regexp.MustCompile(`^[a-z][a-z0-9_-]{1,31}$`)
	refPattern    = regexp.MustCompile(`^acct_[A-Za-z0-9_-]{24}$`)
	datePattern   = regexp.MustCompile(`^\d{4}-\d{2}-\d{2}$`)
)

type Store struct {
	captureFailpoint func(string) error
	root             string
	mu               sync.Mutex
	admission        GenerationAdmission
	generationID     string
}

type SnapshotHistory struct {
	Broker     string
	AccountRef string
	Scope      string
	Snapshots  []Snapshot
}

func NewStore(dataRoot string) *Store {
	return &Store{root: filepath.Join(dataRoot, "portfolio", "snapshots")}
}

func (s *Store) BindGenerationAdmission(admission GenerationAdmission, generationID string) {
	s.mu.Lock()
	defer s.mu.Unlock()
	s.admission, s.generationID = admission, strings.TrimSpace(generationID)
}

func (s *Store) Write(snapshot Snapshot) (Snapshot, bool, error) {
	if s.admission != nil {
		var stored Snapshot
		var reused bool
		payload, err := json.Marshal(snapshot)
		if err != nil {
			return Snapshot{}, false, err
		}
		err = s.admission.AdmitGenerationMutation(s.generationID, "portfolio.snapshot", snapshot.AccountRef, payload, func() error {
			var err error
			stored, reused, err = s.WritePinned(snapshot)
			return err
		})
		return stored, reused, err
	}
	return s.WritePinned(snapshot)
}

// ApplyGenerationMutation replays one authoritative WAL snapshot write into a
// selected generation. The WAL record supplies the physical ref for that side.
func (s *Store) ApplyGenerationMutation(accountRef string, payload json.RawMessage) error {
	var snapshot Snapshot
	if err := json.Unmarshal(payload, &snapshot); err != nil {
		return err
	}
	snapshot.AccountRef = accountRef
	_, _, err := s.WritePinned(snapshot)
	return err
}

// WritePinned is for a caller already holding the request generation lease.
func (s *Store) WritePinned(snapshot Snapshot) (Snapshot, bool, error) {
	if err := validateSnapshotKey(snapshot.Broker, snapshot.AccountRef, snapshot.Scope, snapshot.LogicalDate); err != nil {
		return Snapshot{}, false, err
	}
	if snapshot.SchemaVersion != SchemaVersion {
		return Snapshot{}, false, fmt.Errorf("unsupported snapshot schema_version %d", snapshot.SchemaVersion)
	}
	if snapshot.NAVBasis != NAVBasisCorrectedGross {
		return Snapshot{}, false, fmt.Errorf("unsupported snapshot nav_basis %q", snapshot.NAVBasis)
	}
	s.mu.Lock()
	defer s.mu.Unlock()
	path := s.path(snapshot.Broker, snapshot.AccountRef, snapshot.Scope, snapshot.LogicalDate)
	if existing, err := readSnapshot(path); err == nil {
		return existing, true, nil
	} else if !os.IsNotExist(err) {
		return Snapshot{}, false, err
	}
	if hasV2, err := s.hasV2History(snapshot.Broker, snapshot.AccountRef, snapshot.Scope); err != nil {
		return Snapshot{}, false, err
	} else if !hasV2 {
		legacy, err := s.hasLegacyV1History(snapshot.Broker, snapshot.AccountRef, snapshot.Scope)
		if err != nil {
			return Snapshot{}, false, err
		}
		snapshot.BreakBefore = legacy
	}
	directory := filepath.Dir(path)
	if err := os.MkdirAll(directory, 0o750); err != nil {
		return Snapshot{}, false, err
	}
	payload, err := json.MarshalIndent(snapshot, "", "  ")
	if err != nil {
		return Snapshot{}, false, err
	}
	payload = append(payload, '\n')
	temporary, err := os.CreateTemp(directory, ".snapshot-*.tmp")
	if err != nil {
		return Snapshot{}, false, err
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
		return Snapshot{}, false, err
	}
	if _, err := temporary.Write(payload); err != nil {
		return Snapshot{}, false, err
	}
	if err := temporary.Sync(); err != nil {
		return Snapshot{}, false, err
	}
	if err := temporary.Close(); err != nil {
		return Snapshot{}, false, err
	}
	if err := os.Rename(temporaryPath, path); err != nil {
		return Snapshot{}, false, err
	}
	removeTemporary = false
	dirHandle, err := os.Open(directory)
	if err != nil {
		return Snapshot{}, false, err
	}
	defer dirHandle.Close()
	if err := dirHandle.Sync(); err != nil {
		return Snapshot{}, false, err
	}
	return snapshot, false, nil
}

func (s *Store) History(broker, accountRef, scope string) ([]Snapshot, error) {
	if err := validateSnapshotKey(broker, accountRef, scope, "2000-01-01"); err != nil {
		return nil, err
	}
	directory := filepath.Join(s.root, broker, accountRef, scope)
	entries, err := os.ReadDir(directory)
	if os.IsNotExist(err) {
		return []Snapshot{}, nil
	}
	if err != nil {
		return nil, err
	}
	out := make([]Snapshot, 0, len(entries))
	byDate := make(map[string]Snapshot)
	for _, entry := range entries {
		if entry.IsDir() || !strings.HasSuffix(entry.Name(), ".json") {
			continue
		}
		name := entry.Name()
		date := strings.TrimSuffix(name, ".json")
		isV2Name := strings.HasSuffix(date, ".v2")
		date = strings.TrimSuffix(date, ".v2")
		if !datePattern.MatchString(date) {
			continue
		}
		snapshot, version, err := readSnapshotVersion(filepath.Join(directory, entry.Name()))
		if err != nil {
			return nil, err
		}
		if version == 1 {
			// v1 remains byte-for-byte on disk but is isolated from the corrected
			// chain because it has no cash/holding decomposition.
			continue
		}
		if version != SchemaVersion || !isV2Name {
			return nil, fmt.Errorf("v2 snapshot has non-canonical filename: %s", entry.Name())
		}
		if snapshot.Broker != broker || snapshot.AccountRef != accountRef || snapshot.Scope != scope || snapshot.LogicalDate != date {
			return nil, fmt.Errorf("snapshot identity mismatch: %s", entry.Name())
		}
		if _, duplicate := byDate[date]; duplicate {
			return nil, fmt.Errorf("duplicate v2 snapshot date: %s", date)
		}
		byDate[date] = snapshot
	}
	for _, snapshot := range byDate {
		out = append(out, snapshot)
	}
	sort.Slice(out, func(i, j int) bool { return out[i].LogicalDate < out[j].LogicalDate })
	return out, nil
}

// Histories enumerates only identities already present in the private snapshot
// root. It never calls a broker Source and skips unknown directory names rather
// than reflecting them into the API response.
func (s *Store) Histories(scope string) ([]SnapshotHistory, error) {
	if !validSnapshotScope(scope) {
		return nil, fmt.Errorf("invalid valuation scope")
	}
	brokers, err := os.ReadDir(s.root)
	if os.IsNotExist(err) {
		return []SnapshotHistory{}, nil
	}
	if err != nil {
		return nil, err
	}
	out := make([]SnapshotHistory, 0)
	for _, brokerEntry := range brokers {
		broker := brokerEntry.Name()
		if !brokerEntry.IsDir() || !brokerPattern.MatchString(broker) {
			continue
		}
		accounts, err := os.ReadDir(filepath.Join(s.root, broker))
		if err != nil {
			return nil, err
		}
		for _, accountEntry := range accounts {
			accountRef := accountEntry.Name()
			if !accountEntry.IsDir() || !refPattern.MatchString(accountRef) {
				continue
			}
			scopeInfo, err := os.Lstat(filepath.Join(s.root, broker, accountRef, scope))
			if os.IsNotExist(err) {
				continue
			}
			if err != nil {
				return nil, err
			}
			if !scopeInfo.IsDir() || scopeInfo.Mode()&os.ModeSymlink != 0 {
				continue
			}
			history, err := s.History(broker, accountRef, scope)
			if err != nil {
				return nil, err
			}
			if len(history) > 0 {
				out = append(out, SnapshotHistory{Broker: broker, AccountRef: accountRef, Scope: scope, Snapshots: history})
			}
		}
	}
	sort.Slice(out, func(i, j int) bool {
		if out[i].Broker != out[j].Broker {
			return out[i].Broker < out[j].Broker
		}
		return out[i].AccountRef < out[j].AccountRef
	})
	return out, nil
}

func (s *Store) path(broker, accountRef, scope, date string) string {
	return filepath.Join(s.root, broker, accountRef, scope, date+".v2.json")
}

func (s *Store) hasV2History(broker, accountRef, scope string) (bool, error) {
	matches, err := filepath.Glob(filepath.Join(s.root, broker, accountRef, scope, "????-??-??.v2.json"))
	if err != nil {
		return false, err
	}
	return len(matches) > 0, nil
}

func (s *Store) hasLegacyV1History(broker, accountRef, scope string) (bool, error) {
	physicalRef, err := s.legacyPhysicalRef(broker, accountRef)
	if err != nil {
		return false, err
	}
	matches, err := filepath.Glob(filepath.Join(s.root, broker, physicalRef, scope, "????-??-??.json"))
	if err != nil {
		return false, err
	}
	for _, path := range matches {
		if strings.HasSuffix(path, ".v2.json") {
			continue
		}
		_, version, err := readSnapshotVersion(path)
		if err != nil {
			return false, err
		}
		if version == 1 {
			return true, nil
		}
	}
	return false, nil
}

func validateSnapshotKey(broker, accountRef, scope, date string) error {
	if !brokerPattern.MatchString(broker) {
		return fmt.Errorf("invalid broker")
	}
	if !refPattern.MatchString(accountRef) {
		return fmt.Errorf("invalid opaque account ref")
	}
	if !validSnapshotScope(scope) {
		return fmt.Errorf("invalid valuation scope")
	}
	if !datePattern.MatchString(date) {
		return fmt.Errorf("invalid logical date")
	}
	return nil
}

func validSnapshotScope(scope string) bool {
	for _, candidate := range SnapshotScopes {
		if scope == candidate {
			return true
		}
	}
	return false
}

func readSnapshot(path string) (Snapshot, error) {
	snapshot, version, err := readSnapshotVersion(path)
	if err != nil {
		return Snapshot{}, err
	}
	if version != SchemaVersion {
		return Snapshot{}, fmt.Errorf("unsupported snapshot schema_version %d", version)
	}
	if snapshot.NAVBasis != NAVBasisCorrectedGross {
		return Snapshot{}, fmt.Errorf("unsupported snapshot nav_basis %q", snapshot.NAVBasis)
	}
	return snapshot, nil
}

func readSnapshotVersion(path string) (Snapshot, int, error) {
	payload, err := os.ReadFile(path)
	if err != nil {
		return Snapshot{}, 0, err
	}
	var header struct {
		SchemaVersion int `json:"schema_version"`
	}
	if err := json.Unmarshal(payload, &header); err != nil {
		return Snapshot{}, 0, err
	}
	if header.SchemaVersion == 1 {
		return Snapshot{}, 1, nil
	}
	var snapshot Snapshot
	if err := json.Unmarshal(payload, &snapshot); err != nil {
		return Snapshot{}, 0, err
	}
	if snapshot.SchemaVersion != SchemaVersion || snapshot.NAVBasis != NAVBasisCorrectedGross {
		return Snapshot{}, snapshot.SchemaVersion, fmt.Errorf("unsupported v2 snapshot contract")
	}
	return snapshot, snapshot.SchemaVersion, nil
}
