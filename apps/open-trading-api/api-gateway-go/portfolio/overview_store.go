// Overview cache is the restart-safe page-entry read model.
//
// Conclusion: fast_balance and daily_full keep separate files and cooldowns so
// daily cash-flow work can never join a balance-only flight. The latest valid
// cache may seed the page after restart; account identities remain private on
// disk and only the page projection crosses HTTP.
package portfolio

import (
	"encoding/json"
	"fmt"
	"os"
	"path/filepath"
	"sync"
	"time"
)

type OverviewCache struct {
	SchemaVersion int         `json:"schema_version"`
	Mode          RefreshMode `json:"mode"`
	StartedAt     time.Time   `json:"started_at"`
	CompletedAt   time.Time   `json:"completed_at"`
	NextRefreshAt time.Time   `json:"next_refresh_at"`
	Overview      Overview    `json:"overview"`
}

type OverviewStore struct {
	root         string
	mu           sync.Mutex
	admission    GenerationAdmission
	generationID string
}

func NewOverviewStore(dataRoot string) *OverviewStore {
	return &OverviewStore{root: filepath.Join(dataRoot, "portfolio", "overview")}
}

func (s *OverviewStore) BindGenerationAdmission(admission GenerationAdmission, generationID string) {
	s.mu.Lock()
	defer s.mu.Unlock()
	s.admission, s.generationID = admission, generationID
}

func (s *OverviewStore) Write(cache OverviewCache) error {
	if s.admission != nil {
		payload, err := json.Marshal(cache)
		if err != nil {
			return err
		}
		return s.admission.AdmitGenerationMutation(s.generationID, "portfolio.overview", "bundle", payload, func() error { return s.WritePinned(cache) })
	}
	return s.WritePinned(cache)
}

// WritePinned is for RefreshCoordinator after it admitted the whole refresh.
func (s *OverviewStore) WritePinned(cache OverviewCache) error {
	if err := validateOverviewCache(cache); err != nil {
		return err
	}
	s.mu.Lock()
	defer s.mu.Unlock()
	if err := os.MkdirAll(s.root, 0o750); err != nil {
		return err
	}
	payload, err := json.MarshalIndent(cache, "", "  ")
	if err != nil {
		return err
	}
	payload = append(payload, '\n')
	temporary, err := os.CreateTemp(s.root, ".overview-*.tmp")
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
	if err := os.Rename(temporaryPath, s.path(cache.Mode)); err != nil {
		return err
	}
	removeTemporary = false
	directory, err := os.Open(s.root)
	if err != nil {
		return err
	}
	defer directory.Close()
	return directory.Sync()
}

func (s *OverviewStore) Read(mode RefreshMode) (OverviewCache, error) {
	if !validRefreshMode(mode) {
		return OverviewCache{}, fmt.Errorf("invalid portfolio refresh mode")
	}
	payload, err := os.ReadFile(s.path(mode))
	if err != nil {
		return OverviewCache{}, err
	}
	var cache OverviewCache
	if err := json.Unmarshal(payload, &cache); err != nil {
		return OverviewCache{}, err
	}
	if err := validateOverviewCache(cache); err != nil {
		return OverviewCache{}, err
	}
	if cache.Mode != mode {
		return OverviewCache{}, fmt.Errorf("portfolio overview mode mismatch")
	}
	return cache, nil
}

func (s *OverviewStore) Latest() (OverviewCache, error) {
	var latest OverviewCache
	found := false
	for _, mode := range []RefreshMode{RefreshFastBalance, RefreshDailyFull} {
		cache, err := s.Read(mode)
		if os.IsNotExist(err) {
			continue
		}
		if err != nil {
			return OverviewCache{}, err
		}
		if !found || cache.CompletedAt.After(latest.CompletedAt) {
			latest, found = cache, true
		}
	}
	if !found {
		return OverviewCache{}, os.ErrNotExist
	}
	return latest, nil
}

func (s *OverviewStore) path(mode RefreshMode) string {
	return filepath.Join(s.root, string(mode)+".json")
}

func validRefreshMode(mode RefreshMode) bool {
	return mode == RefreshFastBalance || mode == RefreshDailyFull
}

func validateOverviewCache(cache OverviewCache) error {
	if cache.SchemaVersion != SchemaVersion || cache.Overview.SchemaVersion != SchemaVersion {
		return fmt.Errorf("unsupported portfolio overview schema")
	}
	if !validRefreshMode(cache.Mode) {
		return fmt.Errorf("invalid portfolio refresh mode")
	}
	if cache.StartedAt.IsZero() || cache.CompletedAt.Before(cache.StartedAt) || cache.NextRefreshAt.Before(cache.CompletedAt) {
		return fmt.Errorf("invalid portfolio overview timestamps")
	}
	return nil
}
