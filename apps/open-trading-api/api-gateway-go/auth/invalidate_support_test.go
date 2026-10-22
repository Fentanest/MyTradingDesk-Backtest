package auth

// P1 test support: Invalidate has no production caller (it was unreachable
// from main before P1 too); the token-cache tests still use it.
// Invalidate drops cached tokens for the given user (mode="" wipes both).
func (m *Manager) Invalidate(user, mode string) {
	m.mu.Lock()
	defer m.mu.Unlock()
	if mode == "" {
		for k := range m.cache {
			if k.user == user {
				delete(m.cache, k)
			}
		}
		delete(m.sessionOn, user)
		if user == "" {
			m.removeDiskToken("prod")
		}
		return
	}
	normalized, ok := normalizeMode(mode)
	if !ok {
		return
	}
	delete(m.cache, cacheKey{user: user, mode: normalized})
	if user == "" {
		m.removeDiskToken(normalized)
	}
}
