// Package kiwoom owns Kiwoom token and business HTTP boundaries. Phase-3
// records only their sanitized outcome classes. U2 adds bounded read-only retry
// for 1700/1701/1702 and server-global cooldowns; mutating TRs remain terminal
// on the first broker error so rate handling can never duplicate an order.
// N1 treats body-read failures, a missing/malformed return_code, and an
// incomplete continuation header pair as failures rather than empty success.
package kiwoom

import (
	"bytes"
	"context"
	"encoding/json"
	"fmt"
	orderguard "github.com/fentanest/mytradingdesk/order-guard-go"
	"io"
	"net/http"
	"strconv"
	"strings"
	"sync"
	"time"

	"github.com/koreainvestment/open-trading-api/api-gateway-go/config"
)

type cachedToken struct {
	Token     string
	ExpiresAt time.Time
}

type Client struct {
	// N18 final gate is owned here; admission time is never reused after auth/rate waits.
	OrderGuard *orderguard.Gate
	cfg        *config.Config
	http       *http.Client
	mu         sync.Mutex
	cache      map[string]cachedToken
	observerMu sync.RWMutex
	observer   func(logicalCredential, operationClass, resultClass string)
	rateMu     sync.Mutex
	globalNext time.Time
	groupNext  map[string]time.Time
}

type tokenResponse struct {
	Token       string `json:"token"`
	AccessToken string `json:"access_token"`
	ExpiresIn   int    `json:"expires_in"`
	ReturnCode  *int   `json:"return_code"`
}

// Continuation is the official cont-yn/next-key response pair. Account ledgers
// such as kt00015 can span pages; silently returning page one would make cash
// flow adjustment incomplete.
type Continuation struct {
	More    bool
	NextKey string
}

func NewClient(cfg *config.Config) *Client {
	return &Client{
		OrderGuard: orderguard.NewGate(),
		cfg:        cfg, http: &http.Client{Timeout: 20 * time.Second},
		cache: make(map[string]cachedToken), groupNext: make(map[string]time.Time),
	}
}

func (c *Client) SetCredentialObserver(observer func(logicalCredential, operationClass, resultClass string)) {
	c.observerMu.Lock()
	defer c.observerMu.Unlock()
	c.observer = observer
}

func (c *Client) observeCredential(profile, operationClass, resultClass string) {
	c.observerMu.RLock()
	observer := c.observer
	c.observerMu.RUnlock()
	if observer != nil {
		observer("kiwoom:"+normalizeProfile(profile), operationClass, resultClass)
	}
}

func normalizeProfile(profile string) string {
	if strings.EqualFold(strings.TrimSpace(profile), "prod") {
		return "prod"
	}
	return ""
}

func (c *Client) Available(profile string) bool {
	if c == nil || c.cfg == nil {
		return false
	}
	_, _, err := c.cfg.KiwoomCredsFor(normalizeProfile(profile))
	return err == nil
}

// Reconnect forces a brand-new OAuth token for the profile, discarding any cached
// one. Used by the daily pre-open broker reconnect so the trading day starts on a
// fresh token instead of a stale/near-expiry cache.
func (c *Client) Reconnect(ctx context.Context, profile string) error {
	if c == nil || c.cfg == nil {
		return fmt.Errorf("config not loaded")
	}
	p := normalizeProfile(profile)
	if p == "" {
		return fmt.Errorf("kiwoom profile %q is disabled; only prod is accepted", profile)
	}
	c.mu.Lock()
	delete(c.cache, p)
	c.mu.Unlock()
	_, err := c.token(ctx, p)
	return err
}

func (c *Client) token(ctx context.Context, profile string) (string, error) {
	profile = normalizeProfile(profile)
	if profile == "" {
		return "", fmt.Errorf("kiwoom paper profile is disabled; only prod is accepted")
	}
	if c == nil || c.cfg == nil {
		return "", fmt.Errorf("config not loaded")
	}

	c.mu.Lock()
	if token, ok := c.cache[profile]; ok && time.Now().Add(5*time.Minute).Before(token.ExpiresAt) {
		c.mu.Unlock()
		return token.Token, nil
	}
	c.mu.Unlock()

	appKey, appSecret, err := c.cfg.KiwoomCredsFor(profile)
	if err != nil {
		return "", err
	}
	baseURL := strings.TrimRight(c.cfg.KiwoomBaseURLFor(profile), "/")
	body, _ := json.Marshal(map[string]string{
		"grant_type": "client_credentials",
		"appkey":     appKey,
		"secretkey":  appSecret,
	})
	req, err := http.NewRequestWithContext(ctx, http.MethodPost, baseURL+"/oauth2/token", bytes.NewReader(body))
	if err != nil {
		return "", err
	}
	req.Header.Set("Content-Type", "application/json;charset=UTF-8")
	resp, err := c.http.Do(req)
	if err != nil {
		c.observeCredential(profile, "token", "transport_failure")
		return "", err
	}
	defer resp.Body.Close()
	payload, readErr := io.ReadAll(resp.Body)
	if readErr != nil {
		c.observeCredential(profile, "token", "read_failure")
		return "", fmt.Errorf("kiwoom token response read failed: %w", readErr)
	}
	if resp.StatusCode < 200 || resp.StatusCode >= 300 {
		c.observeCredential(profile, "token", "http_failure")
		return "", fmt.Errorf("kiwoom token request failed: status=%d body=%s", resp.StatusCode, strings.TrimSpace(string(payload)))
	}
	var parsed tokenResponse
	if err := json.Unmarshal(payload, &parsed); err != nil {
		c.observeCredential(profile, "token", "decode_failure")
		return "", fmt.Errorf("kiwoom token decode failed: %w", err)
	}
	if parsed.ReturnCode == nil {
		c.observeCredential(profile, "token", "schema_failure")
		return "", fmt.Errorf("kiwoom token response missing return_code")
	}
	if *parsed.ReturnCode != 0 {
		c.observeCredential(profile, "token", "broker_failure")
		return "", fmt.Errorf("kiwoom token api error: return_code=%d", *parsed.ReturnCode)
	}
	tokenValue := strings.TrimSpace(parsed.Token)
	if tokenValue == "" {
		tokenValue = strings.TrimSpace(parsed.AccessToken)
	}
	if tokenValue == "" {
		c.observeCredential(profile, "token", "broker_failure")
		return "", fmt.Errorf("kiwoom token missing in response")
	}
	expiresIn := parsed.ExpiresIn
	if expiresIn <= 0 {
		expiresIn = 24 * 60 * 60
	}
	c.mu.Lock()
	c.cache[profile] = cachedToken{
		Token:     tokenValue,
		ExpiresAt: time.Now().Add(time.Duration(expiresIn) * time.Second),
	}
	c.mu.Unlock()
	c.observeCredential(profile, "token", "success")
	return tokenValue, nil
}

func (c *Client) Call(
	ctx context.Context,
	profile string,
	resourceURL string,
	apiID string,
	body map[string]any,
) ([]byte, map[string]any, error) {
	var payload []byte
	var parsed map[string]any
	var err error
	tokenRetried := false
	for attempt := 1; attempt <= 3; attempt++ {
		if waitErr := c.waitRateCooldown(ctx, resourceURL, apiID); waitErr != nil {
			return nil, nil, waitErr
		}
		payload, parsed, _, err = c.callOnce(ctx, profile, resourceURL, apiID, body, "")
		if err == nil {
			return payload, parsed, nil
		}
		if kiwoomTokenInvalid(parsed) && !tokenRetried {
			// 캐시 토큰이 키움 측에서 이미 만료됐을 수 있어 딱 한 번 재발급한다.
			tokenRetried = true
			c.invalidateToken(profile)
			continue
		}
		if code := kiwoomRateCode(parsed); code != 0 {
			c.registerRateCooldown(resourceURL, apiID, code, attempt)
			if kiwoomReadRetryAllowed(resourceURL, apiID) && attempt < 3 {
				continue
			}
		}
		return payload, parsed, err
	}
	return payload, parsed, err
}

// CallWithContinuation performs one official Kiwoom continuation page. An
// empty key sends cont-yn=N; a response key sends cont-yn=Y on the next call.
func (c *Client) CallWithContinuation(
	ctx context.Context,
	profile string,
	resourceURL string,
	apiID string,
	body map[string]any,
	continuationKey string,
) ([]byte, map[string]any, Continuation, error) {
	var payload []byte
	var parsed map[string]any
	var continuation Continuation
	var err error
	tokenRetried := false
	for attempt := 1; attempt <= 3; attempt++ {
		if waitErr := c.waitRateCooldown(ctx, resourceURL, apiID); waitErr != nil {
			return nil, nil, Continuation{}, waitErr
		}
		payload, parsed, continuation, err = c.callOnce(ctx, profile, resourceURL, apiID, body, continuationKey)
		if err == nil {
			return payload, parsed, continuation, nil
		}
		if kiwoomTokenInvalid(parsed) && !tokenRetried {
			tokenRetried = true
			c.invalidateToken(profile)
			continue
		}
		if code := kiwoomRateCode(parsed); code != 0 {
			c.registerRateCooldown(resourceURL, apiID, code, attempt)
			if kiwoomReadRetryAllowed(resourceURL, apiID) && attempt < 3 {
				continue
			}
		}
		return payload, parsed, continuation, err
	}
	return payload, parsed, continuation, err
}

func (c *Client) invalidateToken(profile string) {
	c.mu.Lock()
	delete(c.cache, profile)
	c.mu.Unlock()
}

func kiwoomTokenInvalid(parsed map[string]any) bool {
	if parsed == nil {
		return false
	}
	msg := fmt.Sprintf("%v", parsed["return_msg"])
	return strings.Contains(msg, "8005") || strings.Contains(msg, "유효하지")
}

func kiwoomRateCode(parsed map[string]any) int {
	if parsed == nil {
		return 0
	}
	raw := strings.TrimSpace(fmt.Sprintf("%v", parsed["return_code"]))
	raw = strings.TrimSuffix(raw, ".0")
	for _, code := range []int{1700, 1701, 1702} {
		if raw == fmt.Sprintf("%d", code) || strings.Contains(fmt.Sprintf("%v", parsed["return_msg"]), fmt.Sprintf("%d", code)) {
			return code
		}
	}
	return 0
}

func kiwoomReadRetryAllowed(resourceURL, apiID string) bool {
	tuple := resourceURL + "\x00" + apiID
	switch tuple {
	case "/api/dostk/acnt\x00kt00001",
		"/api/dostk/acnt\x00kt00018",
		"/api/dostk/acnt\x00kt00015",
		"/api/us/acnt\x00ust21070",
		"/api/us/acnt\x00ust21160":
		return true
	default:
		return false
	}
}

func (c *Client) registerRateCooldown(resourceURL, apiID string, code, attempt int) {
	delay := time.Duration(attempt) * 250 * time.Millisecond
	c.rateMu.Lock()
	defer c.rateMu.Unlock()
	until := time.Now().Add(delay)
	switch code {
	case 1701:
		if until.After(c.globalNext) {
			c.globalNext = until
		}
	case 1700:
		key := resourceURL + "\x00" + apiID
		if until.After(c.groupNext[key]) {
			c.groupNext[key] = until
		}
	case 1702:
		// Kiwoom defines 1702 at the API group/category level. The resource
		// path is that shared category; api-id would make the cooldown too narrow.
		key := resourceURL
		if until.After(c.groupNext[key]) {
			c.groupNext[key] = until
		}
	}
}

func (c *Client) waitRateCooldown(ctx context.Context, resourceURL, apiID string) error {
	key := resourceURL + "\x00" + apiID
	for {
		c.rateMu.Lock()
		until := c.globalNext
		if group := c.groupNext[resourceURL]; group.After(until) {
			until = group
		}
		if backoff := c.groupNext[key]; backoff.After(until) {
			until = backoff
		}
		c.rateMu.Unlock()
		if !until.After(time.Now()) {
			return nil
		}
		timer := time.NewTimer(time.Until(until))
		select {
		case <-ctx.Done():
			timer.Stop()
			return ctx.Err()
		case <-timer.C:
		}
	}
}

func (c *Client) callOnce(
	ctx context.Context,
	profile string,
	resourceURL string,
	apiID string,
	body map[string]any,
	continuationKey string,
) ([]byte, map[string]any, Continuation, error) {
	encodedBody, err := json.Marshal(body)
	if err != nil {
		return nil, nil, Continuation{}, fmt.Errorf("kiwoom request encode failed: %w", err)
	}
	body = nil
	if json.Unmarshal(encodedBody, &body) != nil {
		return nil, nil, Continuation{}, orderguard.Invalid()
	}
	if err := c.n18Gate(resourceURL, apiID, body); err != nil {
		return nil, nil, Continuation{}, err
	}
	tokenValue, err := c.token(ctx, profile)
	if err != nil {
		return nil, nil, Continuation{}, err
	}
	baseURL := strings.TrimRight(c.cfg.KiwoomBaseURLFor(profile), "/")

	req, err := http.NewRequestWithContext(ctx, http.MethodPost, baseURL+resourceURL, bytes.NewReader(encodedBody))
	if err != nil {
		return nil, nil, Continuation{}, err
	}
	req.Header.Set("Content-Type", "application/json;charset=UTF-8")
	req.Header.Set("authorization", "Bearer "+tokenValue)
	req.Header.Set("api-id", apiID)
	if strings.TrimSpace(continuationKey) == "" {
		req.Header.Set("cont-yn", "N")
		req.Header.Set("next-key", "")
	} else {
		req.Header.Set("cont-yn", "Y")
		req.Header.Set("next-key", continuationKey)
	}
	if err := c.n18Gate(resourceURL, apiID, body); err != nil {
		return nil, nil, Continuation{}, err
	}
	if n18OrderCandidate(resourceURL, apiID) && (req.URL.RequestURI() != resourceURL || req.Header.Get("api-id") != apiID) {
		return nil, nil, Continuation{}, orderguard.Invalid()
	}
	client := c.http
	if n18OrderCandidate(resourceURL, apiID) {
		copied := *client
		copied.CheckRedirect = func(*http.Request, []*http.Request) error { return http.ErrUseLastResponse }
		client = &copied
	}
	resp, err := client.Do(req)
	if err != nil {
		c.observeCredential(profile, "business", "transport_failure")
		return nil, nil, Continuation{}, err
	}
	defer resp.Body.Close()
	continuation := Continuation{
		More:    strings.EqualFold(strings.TrimSpace(resp.Header.Get("cont-yn")), "Y"),
		NextKey: strings.TrimSpace(resp.Header.Get("next-key")),
	}
	payload, readErr := io.ReadAll(resp.Body)
	if readErr != nil {
		c.observeCredential(profile, "business", "read_failure")
		return nil, nil, continuation, fmt.Errorf("kiwoom response read failed: %w", readErr)
	}
	if resp.StatusCode < 200 || resp.StatusCode >= 300 {
		c.observeCredential(profile, "business", "http_failure")
		return payload, nil, continuation, fmt.Errorf("kiwoom request failed: status=%d body=%s", resp.StatusCode, strings.TrimSpace(string(payload)))
	}
	var parsed map[string]any
	if err := json.Unmarshal(payload, &parsed); err != nil {
		c.observeCredential(profile, "business", "decode_failure")
		return payload, nil, continuation, fmt.Errorf("kiwoom response decode failed: %w", err)
	}
	returnCode, err := parseKiwoomReturnCode(parsed)
	if err != nil {
		c.observeCredential(profile, "business", "schema_failure")
		return payload, parsed, continuation, err
	}
	if returnCode != 0 {
		c.observeCredential(profile, "business", "broker_failure")
		return payload, parsed, continuation, fmt.Errorf("kiwoom api error: return_code=%d %v", returnCode, parsed["return_msg"])
	}
	if continuation.More && continuation.NextKey == "" {
		c.observeCredential(profile, "business", "schema_failure")
		return payload, parsed, continuation, fmt.Errorf("kiwoom continuation says more but next-key is missing")
	}
	c.observeCredential(profile, "business", "success")
	return payload, parsed, continuation, nil
}

func parseKiwoomReturnCode(parsed map[string]any) (int, error) {
	value, ok := parsed["return_code"]
	if !ok {
		return 0, fmt.Errorf("kiwoom response schema: return_code is missing")
	}
	raw := strings.TrimSpace(fmt.Sprintf("%v", value))
	raw = strings.TrimSuffix(raw, ".0")
	code, err := strconv.Atoi(raw)
	if err != nil {
		return 0, fmt.Errorf("kiwoom response schema: invalid return_code %q", raw)
	}
	return code, nil
}

func n18OrderCandidate(path, tr string) bool {
	return strings.Contains(path, "ordr") || strings.HasPrefix(tr, "kt100") || strings.HasPrefix(tr, "ust200")
}
func (c *Client) n18Gate(path, tr string, body map[string]any) error {
	if !n18OrderCandidate(path, tr) {
		return nil
	}
	raw, err := json.Marshal(body)
	if err != nil {
		return orderguard.Invalid()
	}
	if err := c.OrderGuard.Wire("kiwoom", http.MethodPost, path, tr, raw); err != nil {
		return err
	}
	// The policy window ending at 20:00 does not revive the abolished 62 code.
	if path == "/api/dostk/ordr" && tr != "kt10003" && body["trde_tp"] == "62" && c.OrderGuard.Now().In(time.FixedZone("KST", 9*3600)).Format("2006-01-02") >= "2026-09-14" {
		return orderguard.Invalid()
	}
	return nil
}
