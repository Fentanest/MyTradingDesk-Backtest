package auth

import (
	"context"
	"encoding/json"
	"fmt"
	"os"
	"path/filepath"
	"time"
)

// CredentialLabel is the owner-assigned, secret-free PROD identity. Aliases
// that share an owner also share recovery; a distinct collection-only owner is
// numbered separately (key 2).
func (m *Manager) CredentialLabel() string { return m.credentialLabel }

// TokenWithGeneration binds a physical request to the cached token generation.
// A concurrent invalidation/refresh between Token and this snapshot is retried
// locally, without a business send or a second tokenP issuance.
func (m *Manager) TokenWithGeneration(ctx context.Context, user, mode string) (string, uint64, error) {
	for {
		token, err := m.Token(ctx, user, mode)
		if err != nil {
			return "", 0, err
		}
		normalized, _ := normalizeMode(mode)
		m.mu.RLock()
		cached, ok := m.cache[cacheKey{user: user, mode: normalized}]
		if !ok {
			cached, ok = m.cache[cacheKey{user: "", mode: normalized}]
		}
		generation := m.generation[normalized]
		m.mu.RUnlock()
		if ok && cached.AccessToken == token && tokenStillFresh(cached) {
			return token, generation, nil
		}
	}
}

// InvalidateTokenGeneration evicts all user aliases of this key, including its
// restart cache, exactly once per generation. Renewal is lazy and single-flight;
// invalidation never resets issuance reservations or another owner's state.
func (m *Manager) InvalidateTokenGeneration(mode string, generation uint64) bool {
	normalized, ok := normalizeMode(mode)
	if !ok {
		return false
	}
	m.mu.Lock()
	defer m.mu.Unlock()
	if m.generation[normalized] != generation {
		return false
	}
	m.generation[normalized]++
	for key := range m.cache {
		if key.mode == normalized {
			delete(m.cache, key)
		}
	}
	m.removeDiskToken(normalized)
	return true
}

// CollectionTokenReady is advisory admission only. A fresh token remains usable
// during the issuance cooldown. Without one, skip local in-flight issuance and
// the cross-process reservation record. Actual issuance still acquires the lock.
func (m *Manager) CollectionTokenReady() error {
	m.mu.RLock()
	token, ok := m.cache[cacheKey{user: "", mode: "prod"}]
	pending, next := m.pending["prod"] != nil, m.nextIssue
	m.mu.RUnlock()
	if ok && tokenStillFresh(token) {
		return nil
	}
	if pending {
		return fmt.Errorf("tokenP issuance busy")
	}
	if m.cfg == nil {
		return fmt.Errorf("config not loaded")
	}
	appKey, _, err := m.cfg.CredsFor("prod")
	if err != nil {
		return err
	}
	if m.cacheDir == "" {
		if time.Now().Before(next) {
			return fmt.Errorf("tokenP issuance cooldown")
		}
		return nil
	}
	path := filepath.Join(filepath.Dir(m.cacheDir), "shared", "kis-token-issuance", appKeyFingerprint(appKey))
	b, err := os.ReadFile(path + ".json")
	if os.IsNotExist(err) {
		return nil
	}
	if err != nil {
		return err
	}
	var r issuanceRecord
	if json.Unmarshal(b, &r) != nil || r.Version != 1 || r.Last <= 0 || r.Next < r.Last+60000 {
		return fmt.Errorf("invalid tokenP reservation")
	}
	if time.Now().UnixMilli() < r.Next {
		return fmt.Errorf("tokenP issuance cooldown")
	}
	return nil
}
