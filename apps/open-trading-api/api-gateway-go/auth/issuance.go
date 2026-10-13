package auth

// MK-4: both tokenP owners use SHA-256[:16] and the same durable reservation
// protocol. The lock inode is never replaced. Reserve before sending, retain the
// lock through completion, and extend the interval even on failure. Corrupt or
// unavailable storage fails closed; WS approval keys never enter this protocol.
import (
	"encoding/json"
	"fmt"
	"os"
	"path/filepath"
	"syscall"
	"time"
)

type issuanceRecord struct {
	Version int   `json:"version"`
	Last    int64 `json:"last_issue_ms"`
	Next    int64 `json:"next_allowed_ms"`
}

func writeIssuance(path string, record issuanceRecord) error {
	b, err := json.Marshal(record)
	if err != nil {
		return err
	}
	f, err := os.CreateTemp(filepath.Dir(path), ".issuance-*")
	if err != nil {
		return err
	}
	defer os.Remove(f.Name())
	defer f.Close()
	if _, err = f.Write(b); err != nil {
		return err
	}
	if err = f.Sync(); err != nil {
		return err
	}
	if err = os.Rename(f.Name(), path); err != nil {
		return err
	}
	d, err := os.Open(filepath.Dir(path))
	if err != nil {
		return err
	}
	defer d.Close()
	return d.Sync()
}

// reserveIssuance returns a completion callback. A competing caller receives a
// cooldown error, never permission to try another key or a hidden token retry.
func reserveIssuance(dir, fingerprint string) (func() error, error) {
	if err := os.MkdirAll(dir, 0o700); err != nil {
		return nil, err
	}
	path := filepath.Join(dir, fingerprint)
	f, err := os.OpenFile(path+".lock", os.O_CREATE|os.O_RDWR, 0o600)
	if err != nil {
		return nil, err
	}
	unlock := func() { _ = syscall.Flock(int(f.Fd()), syscall.LOCK_UN); _ = f.Close() }
	if err = syscall.Flock(int(f.Fd()), syscall.LOCK_EX|syscall.LOCK_NB); err != nil {
		f.Close()
		return nil, fmt.Errorf("tokenP issuance busy")
	}
	var r issuanceRecord
	b, err := os.ReadFile(path + ".json")
	if err == nil {
		if json.Unmarshal(b, &r) != nil || r.Version != 1 || r.Last <= 0 || r.Next < r.Last+60000 {
			unlock()
			return nil, fmt.Errorf("invalid tokenP reservation")
		}
	} else if !os.IsNotExist(err) {
		unlock()
		return nil, err
	}
	now := time.Now().UnixMilli()
	if now < r.Next {
		unlock()
		return nil, fmt.Errorf("tokenP issuance cooldown")
	}
	r = issuanceRecord{Version: 1, Last: now, Next: now + 60000}
	if err = writeIssuance(path+".json", r); err != nil {
		unlock()
		return nil, err
	}
	return func() error {
		defer unlock()
		if next := time.Now().UnixMilli() + 60000; next > r.Next {
			r.Next = next
		}
		return writeIssuance(path+".json", r)
	}, nil
}

func (m *Manager) reserveTokenIssue(appKey string) (func() error, error) {
	if m.cacheDir != "" {
		return reserveIssuance(filepath.Join(filepath.Dir(m.cacheDir), "shared", "kis-token-issuance"), appKeyFingerprint(appKey))
	}
	// In-memory embedders still enforce failure spacing. Production always uses
	// NewManagerWithTokenCache and the shared reservation above.
	m.mu.Lock()
	defer m.mu.Unlock()
	if time.Now().Before(m.nextIssue) {
		return nil, fmt.Errorf("tokenP issuance cooldown")
	}
	m.nextIssue = time.Now().Add(time.Minute)
	return func() error {
		m.mu.Lock()
		defer m.mu.Unlock()
		m.nextIssue = time.Now().Add(time.Minute)
		return nil
	}, nil
}

// CollectionManagers keeps the three numbered collection owners separate while
// aliases share the same token reservation and budget. Missing pairs are inactive.
func (m *Manager) CollectionManagers() []*Manager {
	owners := []*Manager{m}
	if m.cfg == nil {
		return owners
	}
	seen := map[string]bool{m.cfg.MyApp: true}
	for i, pair := range [][2]string{{m.cfg.KISApp2, m.cfg.KISSec2}, {m.cfg.KISApp3, m.cfg.KISSec3}} {
		if pair[0] == "" || pair[1] == "" || seen[pair[0]] {
			continue
		}
		seen[pair[0]] = true
		cfg := *m.cfg
		cfg.MyApp, cfg.MySec = pair[0], pair[1]
		additional := newManager(&cfg, m.cacheDir)
		additional.client = m.client
		additional.credentialLabel = fmt.Sprintf("kis:collection:%d", i+2)
		additional.SetOutboundObserver(m.observe)
		owners = append(owners, additional)
	}
	return owners
}
