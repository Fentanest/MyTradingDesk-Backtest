package auth

import (
	"bytes"
	"context"
	"crypto/sha256"
	"encoding/json"
	"fmt"
	"io"
	"log"
	"net/http"
	"os"
	"path/filepath"
	"strings"
	"sync"
	"time"

	"github.com/koreainvestment/open-trading-api/api-gateway-go/config"
)

// TokenResponse mirrors the KIS /oauth2/tokenP response.
// maxTokenResponseBytes bounds the OAuth tokenP response read.
const maxTokenResponseBytes = 1 << 20

type TokenResponse struct {
	AccessToken             string `json:"access_token"`
	AccessTokenTokenExpired string `json:"access_token_token_expired"`
	TokenType               string `json:"token_type"`
	ExpiresIn               int    `json:"expires_in"`
}

// cacheKey identifies a token slot per (user, mode). user="" is the default.
type cacheKey struct {
	user string
	mode string
}

// Manager handles multi-user, multi-mode KIS token issuance & caching.
// Replaces the global state pattern used by the legacy Python kis_auth.py.
type Manager struct {
	cfg             *config.Config
	client          *http.Client
	cacheDir        string
	nextIssue       time.Time
	credentialLabel string
	generation      map[string]uint64

	mu         sync.RWMutex
	cache      map[cacheKey]TokenResponse
	pending    map[string]*tokenFlight
	activeMode map[string]string
	lastSwitch map[string]time.Time
	sessionOn  map[string]bool
	observerMu sync.RWMutex
	observer   OutboundObserver
}

type tokenFlight struct {
	done  chan struct{}
	token TokenResponse
	err   error
}

type kisOriginContextKey struct{}

// WithKISOrigin tags the caller purpose carried into both tokenP and the KIS
// REST request. Values are deliberately a small operational vocabulary.
func WithKISOrigin(ctx context.Context, origin string) context.Context {
	return context.WithValue(ctx, kisOriginContextKey{}, normalizeOrigin(origin))
}

func KISOrigin(ctx context.Context) string {
	if ctx != nil {
		if value, ok := ctx.Value(kisOriginContextKey{}).(string); ok && value != "" {
			return value
		}
	}
	return "unclassified"
}

func normalizeOrigin(origin string) string {
	// P1-F1: the WTS execution (unchecked order/account) and portfolio_read
	// (account balance) origins are removed; they normalize to unclassified.
	switch strings.ToLower(strings.TrimSpace(origin)) {
	case "manual":
		return "manual"
	case "market_data":
		return "market_data"
	case "ingestion":
		return "ingestion"
	case "calendar":
		return "calendar"
	default:
		return "unclassified"
	}
}

type OutboundObservation struct {
	Origin            string
	LogicalCredential string
	Mode              string
	Method            string
	Path              string
	TRID              string
	StatusCode        int
	RTCD              string
	Failure           string
	Duration          time.Duration
}

type OutboundObserver func(OutboundObservation)

func (m *Manager) SetOutboundObserver(observer OutboundObserver) {
	m.observerMu.Lock()
	defer m.observerMu.Unlock()
	m.observer = observer
}

func (m *Manager) observe(observation OutboundObservation) {
	if observation.LogicalCredential == "" {
		observation.LogicalCredential = m.CredentialLabel()
	}
	m.observerMu.RLock()
	observer := m.observer
	m.observerMu.RUnlock()
	if observer != nil {
		observer(observation)
	}
}

const switchCooldown = time.Minute

const tokenCacheVersion = 1

type diskTokenCache struct {
	Version           int           `json:"version"`
	AppKeyFingerprint string        `json:"app_key_fingerprint"`
	Token             TokenResponse `json:"token"`
}

// NewManager builds a purely in-memory manager. Production uses
// NewManagerWithTokenCache; this constructor is kept for the gateway, KIS and
// calendar tests that exercise live code without a token cache (P1 keeps it
// although it is not reachable from main).
func NewManager(cfg *config.Config) *Manager {
	return newManager(cfg, "")
}

// NewManagerWithTokenCache enables restart-safe token reuse under a private
// runtime directory. Tests and embedders can keep using NewManager for a purely
// in-memory instance.
func NewManagerWithTokenCache(cfg *config.Config, cacheDir string) *Manager {
	return newManager(cfg, cacheDir)
}

func newManager(cfg *config.Config, cacheDir string) *Manager {
	manager := &Manager{
		cfg:             cfg,
		credentialLabel: "kis:prod",
		generation:      make(map[string]uint64),
		client:          &http.Client{Timeout: 10 * time.Second},
		cacheDir:        strings.TrimSpace(cacheDir),
		cache:           make(map[cacheKey]TokenResponse),
		pending:         make(map[string]*tokenFlight),
		activeMode:      make(map[string]string),
		lastSwitch:      make(map[string]time.Time),
		sessionOn:       make(map[string]bool),
	}
	manager.restoreDiskToken("prod")
	return manager
}

// Token returns a valid access token for (user, mode). Uses cached value when valid.
func (m *Manager) Token(ctx context.Context, user, mode string) (string, error) {
	origin := KISOrigin(ctx)
	if origin != "manual" && origin != "market_data" && origin != "ingestion" && origin != "calendar" {
		return "", fmt.Errorf("KIS token origin %q is denied; only explicit manual or client-allowlisted market-data/ingestion/calendar requests are allowed", origin)
	}
	if m.cfg == nil {
		return "", fmt.Errorf("config not loaded: missing KIS environment variables")
	}
	mode, ok := normalizeMode(mode)
	if !ok {
		return "", fmt.Errorf("KIS mode %q is disabled; only prod is accepted", mode)
	}
	key := cacheKey{user: user, mode: mode}
	if err := ctx.Err(); err != nil {
		return "", err
	}

	m.mu.Lock()
	tk, ok := m.cache[key]
	if (!ok || !tokenStillFresh(tk)) && user != "" {
		tk, ok = m.cache[cacheKey{user: "", mode: mode}]
	}
	if ok && tokenStillFresh(tk) {
		m.markTokenSessionLocked(key, tk)
		m.mu.Unlock()
		if err := ctx.Err(); err != nil {
			return "", err
		}
		return tk.AccessToken, nil
	}
	m.mu.Unlock()
	return m.refresh(ctx, key)
}

func (m *Manager) refresh(ctx context.Context, key cacheKey) (string, error) {
	for {
		if err := ctx.Err(); err != nil {
			return "", err
		}
		m.mu.Lock()
		if tk, ok := m.cache[key]; ok && tokenStillFresh(tk) {
			m.markTokenSessionLocked(key, tk)
			m.mu.Unlock()
			return tk.AccessToken, nil
		}
		sharedKey := cacheKey{user: "", mode: key.mode}
		if tk, ok := m.cache[sharedKey]; ok && tokenStillFresh(tk) {
			m.markTokenSessionLocked(key, tk)
			m.mu.Unlock()
			return tk.AccessToken, nil
		}
		if flight := m.pending[key.mode]; flight != nil {
			m.mu.Unlock()
			select {
			case <-ctx.Done():
				return "", ctx.Err()
			case <-flight.done:
			}
			if err := ctx.Err(); err != nil {
				return "", err
			}
			if flight.err != nil {
				return "", flight.err
			}
			// Recheck cache/generation: an invalid response may have arrived after completion.
			continue
		}
		flight := &tokenFlight{done: make(chan struct{})}
		m.pending[key.mode] = flight
		m.mu.Unlock()

		token, issueErr := m.issueToken(ctx, key.mode)
		if issueErr == nil && (!tokenStillFresh(token) || strings.TrimSpace(token.AccessToken) == "") {
			issueErr = fmt.Errorf("token response is missing a fresh access token")
		}
		m.mu.Lock()
		// An old business response may invalidate the previous generation
		// while this replacement is in flight. Publish the replacement under
		// a new generation; that old error must not discard a fresh issuance.
		if issueErr == nil {
			if err := m.persistDiskToken(key.mode, token); err != nil {
				log.Printf("WARN: KIS runtime token cache write failed: %v", err)
			}
		}
		if issueErr == nil {
			m.generation[key.mode]++
			m.cache[sharedKey] = token
			m.markTokenSessionLocked(key, token)
		}
		flight.token = token
		flight.err = issueErr
		delete(m.pending, key.mode)
		close(flight.done)
		m.mu.Unlock()
		if err := ctx.Err(); err != nil {
			return "", err
		}
		if issueErr != nil {
			return "", issueErr
		}
		return token.AccessToken, nil
	}
}

func (m *Manager) markTokenSessionLocked(key cacheKey, token TokenResponse) {
	m.cache[key] = token
	if key.user != "" {
		m.activeMode[key.user] = key.mode
		m.sessionOn[key.user] = true
	}
}

func (m *Manager) issueToken(ctx context.Context, mode string) (TokenResponse, error) {
	var empty TokenResponse
	appKey, appSec, err := m.cfg.CredsFor(mode)
	if err != nil {
		return empty, err
	}
	restHost, _ := m.cfg.EndpointFor(mode)
	body, _ := json.Marshal(map[string]string{
		"grant_type": "client_credentials",
		"appkey":     appKey,
		"appsecret":  appSec,
	})
	finish, err := m.reserveTokenIssue(appKey)
	if err != nil {
		return empty, err
	}
	defer func() {
		if err := finish(); err != nil {
			log.Printf("WARN: tokenP completion reservation failed: %v", err)
		}
	}()
	if err := ctx.Err(); err != nil {
		return empty, err
	}
	req, err := http.NewRequestWithContext(ctx, http.MethodPost, restHost+"/oauth2/tokenP", bytes.NewReader(body))
	if err != nil {
		return empty, err
	}
	req.Header.Set("Content-Type", "application/json")
	startedAt := time.Now()
	client := *m.client
	client.CheckRedirect = func(*http.Request, []*http.Request) error { return http.ErrUseLastResponse }
	resp, err := client.Do(req)
	if err != nil {
		m.observe(OutboundObservation{Origin: KISOrigin(ctx), Mode: mode, Method: http.MethodPost, Path: "/oauth2/tokenP", TRID: "oauth2/tokenP", Failure: "transport", Duration: time.Since(startedAt)})
		return empty, fmt.Errorf("token request: %w", err)
	}
	defer resp.Body.Close()
	responseBody, err := io.ReadAll(io.LimitReader(resp.Body, maxTokenResponseBytes+1))
	if err == nil && len(responseBody) > maxTokenResponseBytes {
		err = fmt.Errorf("token response exceeds %d bytes", maxTokenResponseBytes)
	}
	m.observe(OutboundObservation{Origin: KISOrigin(ctx), Mode: mode, Method: http.MethodPost, Path: "/oauth2/tokenP", TRID: "oauth2/tokenP", StatusCode: resp.StatusCode, Duration: time.Since(startedAt)})
	if err != nil {
		return empty, err
	}
	if resp.StatusCode != http.StatusOK {
		return empty, fmt.Errorf("token request failed: status=%d", resp.StatusCode)
	}
	var token TokenResponse
	if err := json.Unmarshal(responseBody, &token); err != nil {
		return empty, fmt.Errorf("token decode: %w", err)
	}
	return token, nil
}

func appKeyFingerprint(appKey string) string {
	sum := sha256.Sum256([]byte(appKey))
	return fmt.Sprintf("%x", sum[:16])
}

func (m *Manager) tokenCachePath(mode string) string {
	if m.cacheDir == "" || m.cfg == nil {
		return ""
	}
	normalized, ok := normalizeMode(mode)
	if !ok {
		return ""
	}
	appKey, _, err := m.cfg.CredsFor(normalized)
	if err != nil {
		return ""
	}
	return filepath.Join(m.cacheDir, "api-gateway-"+appKeyFingerprint(appKey)+".json")
}

func (m *Manager) restoreDiskToken(mode string) {
	path := m.tokenCachePath(mode)
	if path == "" || m.cfg == nil {
		return
	}
	appKey, _, err := m.cfg.CredsFor(mode)
	if err != nil {
		return
	}
	raw, err := os.ReadFile(path)
	legacy := false
	if os.IsNotExist(err) {
		raw, err = os.ReadFile(filepath.Join(m.cacheDir, "api-gateway-prod.json"))
		legacy = true
	}
	if err != nil {
		if !os.IsNotExist(err) {
			log.Printf("WARN: KIS runtime token cache read failed: %v", err)
		}
		return
	}
	var stored diskTokenCache
	if err := json.Unmarshal(raw, &stored); err != nil || stored.Version != tokenCacheVersion ||
		(stored.AppKeyFingerprint != appKeyFingerprint(appKey) && !(legacy && stored.AppKeyFingerprint == fmt.Sprintf("%x", sha256.Sum256([]byte(appKey))))) || !tokenStillFresh(stored.Token) {
		return
	}
	_ = os.Chmod(path, 0o600)
	normalized, ok := normalizeMode(mode)
	if !ok {
		return
	}
	m.cache[cacheKey{user: "", mode: normalized}] = stored.Token
	if legacy {
		if m.persistDiskToken(mode, stored.Token) == nil {
			_ = os.Remove(filepath.Join(m.cacheDir, "api-gateway-prod.json"))
		}
	}
}

func (m *Manager) persistDiskToken(mode string, token TokenResponse) error {
	path := m.tokenCachePath(mode)
	if path == "" || m.cfg == nil {
		return nil
	}
	appKey, _, err := m.cfg.CredsFor(mode)
	if err != nil {
		return err
	}
	stored := diskTokenCache{
		Version:           tokenCacheVersion,
		AppKeyFingerprint: appKeyFingerprint(appKey),
		Token:             token,
	}
	payload, err := json.Marshal(stored)
	if err != nil {
		return err
	}
	if err := os.MkdirAll(filepath.Dir(path), 0o700); err != nil {
		return err
	}
	_ = os.Chmod(filepath.Dir(path), 0o700)
	tmp, err := os.CreateTemp(filepath.Dir(path), ".api-gateway-token-*.tmp")
	if err != nil {
		return err
	}
	tmpPath := tmp.Name()
	defer os.Remove(tmpPath)
	if err := tmp.Chmod(0o600); err != nil {
		tmp.Close()
		return err
	}
	if _, err := tmp.Write(payload); err != nil {
		tmp.Close()
		return err
	}
	if err := tmp.Sync(); err != nil {
		tmp.Close()
		return err
	}
	if err := tmp.Close(); err != nil {
		return err
	}
	if err := os.Rename(tmpPath, path); err != nil {
		return err
	}
	if dir, err := os.Open(filepath.Dir(path)); err == nil {
		_ = dir.Sync()
		_ = dir.Close()
	}
	return nil
}

func (m *Manager) removeDiskToken(mode string) {
	path := m.tokenCachePath(mode)
	if path == "" {
		return
	}
	if err := os.Remove(path); err != nil && !os.IsNotExist(err) {
		log.Printf("WARN: KIS runtime token cache removal failed: %v", err)
	}
}

// Status returns whether the user has a cached, fresh token for the mode.
func (m *Manager) Status(user, mode string) (bool, string) {
	mode, ok := normalizeMode(mode)
	if !ok {
		return false, ""
	}
	m.mu.RLock()
	defer m.mu.RUnlock()
	if !m.sessionOn[user] {
		return false, ""
	}
	tk, ok := m.cache[cacheKey{user: user, mode: mode}]
	if ok && tokenStillFresh(tk) {
		return true, tk.AccessTokenTokenExpired
	}
	if tk, ok := m.cache[cacheKey{user: "", mode: mode}]; ok {
		return tokenStillFresh(tk), tk.AccessTokenTokenExpired
	}
	return false, ""
}

// Config exposes the underlying config (read-only).
func (m *Manager) Config() *config.Config { return m.cfg }

// ActiveMode returns the user-selected trading mode.
func (m *Manager) ActiveMode(user, fallback string) string {
	m.mu.RLock()
	defer m.mu.RUnlock()
	if mode, ok := m.activeMode[user]; ok && mode == "prod" {
		return mode
	}
	if normalized, ok := normalizeMode(fallback); ok {
		return normalized
	}
	return ""
}

// SetActiveMode stores the user-selected mode without starting cooldown.
func (m *Manager) SetActiveMode(user, mode string) {
	normalized, ok := normalizeMode(mode)
	if !ok {
		return
	}
	m.mu.Lock()
	defer m.mu.Unlock()
	m.activeMode[user] = normalized
	m.sessionOn[user] = true
}

// RecordModeSwitch stores the selected mode and starts the switch cooldown.
func (m *Manager) RecordModeSwitch(user, mode string) {
	normalized, ok := normalizeMode(mode)
	if !ok {
		return
	}
	m.mu.Lock()
	defer m.mu.Unlock()
	m.activeMode[user] = normalized
	m.lastSwitch[user] = time.Now()
	m.sessionOn[user] = true
}

// Logout clears the browser-facing auth session while preserving cached KIS tokens.
func (m *Manager) Logout(user string) {
	m.mu.Lock()
	defer m.mu.Unlock()
	delete(m.sessionOn, user)
	delete(m.activeMode, user)
	delete(m.lastSwitch, user)
}

// CooldownRemaining returns the remaining switch cooldown in seconds.
func (m *Manager) CooldownRemaining(user string) int {
	m.mu.RLock()
	defer m.mu.RUnlock()
	last, ok := m.lastSwitch[user]
	if !ok {
		return 0
	}
	remaining := time.Until(last.Add(switchCooldown))
	if remaining <= 0 {
		return 0
	}
	seconds := int(remaining.Seconds())
	if remaining > time.Duration(seconds)*time.Second {
		seconds++
	}
	return seconds
}

// CanSwitchMode reports whether the user's switch cooldown has expired.
func (m *Manager) CanSwitchMode(user string) bool {
	return m.CooldownRemaining(user) == 0
}

// 국장 벽시계 존. KIS 응답의 날짜·시각 문자열은 오프셋을 달고 오지 않으므로
// 파싱할 때 존을 **우리가** 지정해야 한다.
var kstZone = time.FixedZone("KST", 9*3600)

// tokenStillFresh 는 캐시된 KIS 토큰을 그대로 더 쓸 수 있는지 본다.
//
// # `access_token_token_expired` 는 KST 벽시계다 — UTC 로 읽으면 안 된다
//
// 종전에는 `time.Parse(layout, s)` 였다. Go 의 `time.Parse` 는 존이 없는 문자열을
// **UTC 로 해석**하는데, 이 필드는 KST 벽시계로 처리한다. 근거와 적용 구분:
// docs/broker-apis/kis-open-trading-api-original-structure-and-functional-spec-ko.md
// 「백테스트 보존 경로의 근거」 및 https://apiportal.koreainvestment.com/apiservice-summary
// OAuth 접근토큰발급(P)의 access_token_token_expired. 포털의 존 없는 일시를
// KST로 읽는 것은 이 저장소의 명시적 시간대 계약이다.
//
// 그래서 만료 시각이 실제보다 **9시간 뒤**로 계산됐고, 이 함수는 이미 죽은 토큰을
// 최대 9시간 동안 "아직 싱싱하다" 고 답했다. 그 답은 `Token()` 경로(:67·:71·:82·:85)가
// **재발급 여부를 정하는 데** 쓰므로, 그 구간 동안 게이트웨이는 만료 토큰을 KIS 로
// 계속 보낸다. 매일 장전 재발급(`BROKER_RECONNECT_AT`)이 창을 좁혀 왔지만, 좁힌 것이지
// 없앤 것이 아니다.
//
// **이 결함은 grep 으로 안 잡혔다.** 소스에 `Local` 도 `UTC` 도 적혀 있지 않기
// 때문이다. `scripts/tz-matrix-test.sh` 가 `TZ=America/New_York` 에서만 auth 테스트가
// 깨지는 것으로 찾아냈다.
func tokenStillFresh(tk TokenResponse) bool {
	t, err := time.ParseInLocation("2006-01-02 15:04:05", tk.AccessTokenTokenExpired, kstZone)
	if err != nil {
		return false
	}
	return time.Now().Add(10 * time.Minute).Before(t)
}

// normalizeMode는 prod만 승인한다. 비실전 의도를 prod로 바꾸면 실계좌로
// 향할 수 있으므로 호출 경계에서 반드시 거부한다.
func normalizeMode(mode string) (string, bool) {
	if strings.EqualFold(strings.TrimSpace(mode), "prod") {
		return "prod", true
	}
	return "", false
}
