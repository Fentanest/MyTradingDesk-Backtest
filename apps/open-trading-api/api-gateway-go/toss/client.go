// Package toss owns Toss token and business HTTP boundaries. Phase-3 records
// only their sanitized outcome classes. U2 centralizes provider-group pacing
// here so concurrent portfolio refreshes cannot bypass ACCOUNT/ASSET/
// ORDER_INFO/MARKET_INFO limits; Retry-After wins over inferred reset timing.
// N1 rejects unreadable bodies and HTTP-success responses without exactly one
// provider envelope (`result` or `error`).
package toss

import (
	"bytes"
	"context"
	"encoding/json"
	"fmt"
	orderguard "github.com/fentanest/mytradingdesk/order-guard-go"
	"io"
	"net/http"
	"net/url"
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

type Account struct {
	AccountNo   string `json:"accountNo"`
	AccountSeq  int64  `json:"accountSeq"`
	AccountType string `json:"accountType"`
}

type cachedAccount struct {
	Account   Account
	ExpiresAt time.Time
}

type Client struct {
	// N18 final gate is owned here; admission time is never reused after auth/rate waits.
	OrderGuard   *orderguard.Gate
	n18Products  map[string]n18Product
	n18Originals map[string]n18Original
	cfg          *config.Config
	http         *http.Client
	mu           sync.Mutex
	tokens       map[string]cachedToken
	account      cachedAccount

	observerMu sync.RWMutex
	observer   func(logicalCredential, operationClass, resultClass string)

	// MARKET_INDICATOR_CHART is a separate 5 TPS provider group. Only the
	// ingestion method below touches this lock; account/order traffic keeps its
	// independent provider groups and cannot consume or bypass this pace.
	marketIndicatorMu   sync.Mutex
	marketIndicatorNext time.Time

	rateMu           sync.Mutex
	rateNext         map[string]time.Time
	rateBlockedUntil map[string]time.Time
	rateObserved     map[string]RateLimitObservation
}

const marketIndicatorSafetyInterval = 220 * time.Millisecond

type RateLimitObservation struct {
	Limit     string
	Remaining string
	Reset     string
	Observed  time.Time
}

var bondYieldIndicatorSymbols = map[string]struct{}{
	"KR_BOND_2Y": {}, "KR_BOND_3Y": {}, "KR_BOND_5Y": {},
	"KR_BOND_10Y": {}, "KR_BOND_20Y": {}, "KR_BOND_30Y": {},
}

type tokenResponse struct {
	AccessToken string `json:"access_token"`
	ExpiresIn   int    `json:"expires_in"`
}

func NewClient(cfg *config.Config) *Client {
	return &Client{
		OrderGuard:       orderguard.NewGate(),
		cfg:              cfg,
		http:             &http.Client{Timeout: 20 * time.Second},
		tokens:           make(map[string]cachedToken),
		rateNext:         make(map[string]time.Time),
		rateBlockedUntil: make(map[string]time.Time),
		rateObserved:     make(map[string]RateLimitObservation),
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
		observer("toss:"+normalizeProfile(profile), operationClass, resultClass)
	}
}

func normalizeProfile(profile string) string {
	if strings.EqualFold(strings.TrimSpace(profile), "prod") {
		return "prod"
	}
	return ""
}

func (c *Client) Available(profile string) bool {
	if c == nil || c.cfg == nil || normalizeProfile(profile) != "prod" {
		return false
	}
	_, _, err := c.cfg.TossCredsFor(profile)
	return err == nil
}

// Reconnect forces a brand-new OAuth token for the profile, discarding any cached
// one. Used by the daily pre-open broker reconnect.
func (c *Client) Reconnect(ctx context.Context, profile string) error {
	if c == nil || c.cfg == nil {
		return fmt.Errorf("config not loaded")
	}
	p := normalizeProfile(profile)
	if p == "" {
		return fmt.Errorf("toss profile %q is disabled; only prod is accepted", profile)
	}
	c.mu.Lock()
	delete(c.tokens, p)
	c.mu.Unlock()
	_, err := c.token(ctx, p)
	return err
}

func (c *Client) token(ctx context.Context, profile string) (string, error) {
	profile = normalizeProfile(profile)
	if profile == "" {
		return "", fmt.Errorf("toss paper profile is disabled; only prod is accepted")
	}
	if c == nil || c.cfg == nil {
		return "", fmt.Errorf("config not loaded")
	}

	c.mu.Lock()
	if token, ok := c.tokens[profile]; ok && time.Now().Add(5*time.Minute).Before(token.ExpiresAt) {
		c.mu.Unlock()
		return token.Token, nil
	}
	c.mu.Unlock()

	clientID, clientSecret, err := c.cfg.TossCredsFor(profile)
	if err != nil {
		return "", err
	}
	baseURL := strings.TrimRight(c.cfg.TossBaseURLFor(profile), "/")
	if baseURL == "" {
		return "", fmt.Errorf("toss base url missing for profile=%s", profile)
	}
	form := url.Values{}
	form.Set("grant_type", "client_credentials")
	form.Set("client_id", clientID)
	form.Set("client_secret", clientSecret)
	req, err := http.NewRequestWithContext(ctx, http.MethodPost, baseURL+"/oauth2/token", strings.NewReader(form.Encode()))
	if err != nil {
		return "", err
	}
	req.Header.Set("Content-Type", "application/x-www-form-urlencoded")
	resp, err := c.http.Do(req)
	if err != nil {
		c.observeCredential(profile, "token", "transport_failure")
		return "", err
	}
	defer resp.Body.Close()
	payload, readErr := io.ReadAll(resp.Body)
	if readErr != nil {
		c.observeCredential(profile, "token", "read_failure")
		return "", fmt.Errorf("toss token response read failed: %w", readErr)
	}
	if resp.StatusCode < 200 || resp.StatusCode >= 300 {
		c.observeCredential(profile, "token", "http_failure")
		return "", fmt.Errorf("toss token request failed: status=%d body=%s", resp.StatusCode, strings.TrimSpace(string(payload)))
	}
	var parsed tokenResponse
	if err := json.Unmarshal(payload, &parsed); err != nil {
		c.observeCredential(profile, "token", "decode_failure")
		return "", fmt.Errorf("toss token decode failed: %w", err)
	}
	tokenValue := strings.TrimSpace(parsed.AccessToken)
	if tokenValue == "" {
		c.observeCredential(profile, "token", "broker_failure")
		return "", fmt.Errorf("toss token missing in response")
	}
	expiresIn := parsed.ExpiresIn
	if expiresIn <= 0 {
		expiresIn = 24 * 60 * 60
	}
	c.mu.Lock()
	c.tokens[profile] = cachedToken{
		Token:     tokenValue,
		ExpiresAt: time.Now().Add(time.Duration(expiresIn) * time.Second),
	}
	c.mu.Unlock()
	c.observeCredential(profile, "token", "success")
	return tokenValue, nil
}

func (c *Client) Account(ctx context.Context, profile string) (Account, error) {
	if c == nil || c.cfg == nil {
		return Account{}, fmt.Errorf("config not loaded")
	}
	c.mu.Lock()
	if c.account.Account.AccountSeq != 0 && time.Now().Before(c.account.ExpiresAt) {
		account := c.account.Account
		c.mu.Unlock()
		return account, nil
	}
	c.mu.Unlock()

	_, raw, err := c.Call(ctx, profile, http.MethodGet, "/api/v1/accounts", nil, false)
	if err != nil {
		return Account{}, err
	}
	var accounts []Account
	if result, ok := raw["result"].([]any); ok {
		for _, item := range result {
			if object, ok := item.(map[string]any); ok {
				accounts = append(accounts, Account{
					AccountNo:   looseString(object["accountNo"]),
					AccountSeq:  looseInt(object["accountSeq"]),
					AccountType: looseString(object["accountType"]),
				})
			}
		}
	}
	if len(accounts) == 0 {
		return Account{}, fmt.Errorf("toss brokerage account not found")
	}
	selected := accounts[0]
	for _, account := range accounts {
		if strings.EqualFold(account.AccountType, "BROKERAGE") {
			selected = account
			break
		}
	}
	if selected.AccountSeq == 0 {
		return Account{}, fmt.Errorf("toss accountSeq missing in accounts response")
	}
	c.mu.Lock()
	c.account = cachedAccount{Account: selected, ExpiresAt: time.Now().Add(30 * time.Minute)}
	c.mu.Unlock()
	return selected, nil
}

// MarketIndicatorCandles is the only automatic Toss candle ingestion entry.
// The checked provider contract allows KR_BOND_* at interval=1d only and caps
// this rate group at 5 TPS. Validation happens before token or network access.
func (c *Client) MarketIndicatorCandles(
	ctx context.Context,
	profile, symbol string,
	count int,
	before string,
) ([]byte, map[string]any, error) {
	symbol = strings.ToUpper(strings.TrimSpace(symbol))
	if _, allowed := bondYieldIndicatorSymbols[symbol]; !allowed {
		return nil, nil, fmt.Errorf("unsupported Toss bond-yield ingestion symbol %q", symbol)
	}
	if count < 1 || count > 200 {
		return nil, nil, fmt.Errorf("Toss market-indicator count must be 1..200")
	}
	query := url.Values{}
	query.Set("interval", "1d")
	query.Set("count", strconv.Itoa(count))
	if strings.TrimSpace(before) != "" {
		query.Set("before", strings.TrimSpace(before))
	}

	c.marketIndicatorMu.Lock()
	defer c.marketIndicatorMu.Unlock()
	if wait := time.Until(c.marketIndicatorNext); wait > 0 {
		timer := time.NewTimer(wait)
		defer timer.Stop()
		select {
		case <-ctx.Done():
			return nil, nil, ctx.Err()
		case <-timer.C:
		}
	}
	c.marketIndicatorNext = time.Now().Add(marketIndicatorSafetyInterval)
	path := "/api/v1/market-indicators/" + url.PathEscape(symbol) + "/candles?" + query.Encode()
	return c.Call(ctx, profile, http.MethodGet, path, nil, false)
}

func (c *Client) Call(
	ctx context.Context,
	profile string,
	method string,
	path string,
	body map[string]any,
	accountRequired bool,
) ([]byte, map[string]any, error) {
	var encodedBody []byte
	if body != nil {
		var err error
		encodedBody, err = json.Marshal(body)
		if err != nil {
			return nil, nil, orderguard.Invalid()
		}
		body = nil
		if json.Unmarshal(encodedBody, &body) != nil {
			return nil, nil, orderguard.Invalid()
		}
	}
	if err := c.n18Gate(profile, method, path, body, ""); err != nil {
		return nil, nil, err
	}
	tokenValue, err := c.token(ctx, profile)
	if err != nil {
		return nil, nil, err
	}
	baseURL := strings.TrimRight(c.cfg.TossBaseURLFor(profile), "/")

	accountHeader := ""
	if accountRequired {
		account, err := c.Account(ctx, profile)
		if err != nil {
			return nil, nil, err
		}
		accountHeader = strconv.FormatInt(account.AccountSeq, 10)
	}
	rateGroup := tossRateGroup(method, path)
	for attempt := 1; attempt <= 3; attempt++ {
		if err := c.waitRateGroup(ctx, rateGroup); err != nil {
			return nil, nil, err
		}
		var reader io.Reader
		if encodedBody != nil {
			reader = bytes.NewReader(encodedBody)
		}
		req, err := http.NewRequestWithContext(ctx, method, baseURL+path, reader)
		if err != nil {
			return nil, nil, err
		}
		req.Header.Set("Authorization", "Bearer "+tokenValue)
		if body != nil {
			req.Header.Set("Content-Type", "application/json")
		}
		if accountHeader != "" {
			req.Header.Set("X-Tossinvest-Account", accountHeader)
		}
		if err := c.n18Gate(profile, method, path, body, accountHeader); err != nil {
			return nil, nil, err
		}
		if method != http.MethodGet && req.URL.RequestURI() != path {
			return nil, nil, orderguard.Invalid()
		}
		client := c.http
		if method != http.MethodGet {
			copied := *c.http
			copied.CheckRedirect = func(*http.Request, []*http.Request) error { return http.ErrUseLastResponse }
			client = &copied
		}
		resp, err := client.Do(req)
		if err != nil {
			c.observeCredential(profile, "business", "transport_failure")
			return nil, nil, err
		}
		payload, readErr := io.ReadAll(resp.Body)
		resp.Body.Close()
		if readErr != nil {
			c.observeCredential(profile, "business", "read_failure")
			return nil, nil, fmt.Errorf("toss response read failed: %w", readErr)
		}
		c.observeRateLimit(rateGroup, resp.Header)
		if resp.StatusCode == http.StatusTooManyRequests {
			c.blockRateGroup(rateGroup, retryAfter(resp.Header, time.Now()))
			if strings.EqualFold(method, http.MethodGet) && attempt < 3 {
				continue
			}
		}
		if resp.StatusCode < 200 || resp.StatusCode >= 300 {
			c.observeCredential(profile, "business", "http_failure")
			return payload, nil, fmt.Errorf("toss request failed: status=%d body=%s", resp.StatusCode, strings.TrimSpace(string(payload)))
		}
		var parsed map[string]any
		if err := json.Unmarshal(payload, &parsed); err != nil || parsed == nil {
			if err == nil {
				err = fmt.Errorf("top-level JSON value is not an object")
			}
			c.observeCredential(profile, "business", "decode_failure")
			return payload, nil, fmt.Errorf("toss response decode failed: %w", err)
		}
		result, hasResult := parsed["result"]
		errorValue, hasError := parsed["error"]
		if hasResult == hasError {
			c.observeCredential(profile, "business", "schema_failure")
			return payload, parsed, fmt.Errorf("toss response schema: exactly one of result or error is required")
		}
		if errorObject, ok := errorValue.(map[string]any); hasError && ok {
			c.observeCredential(profile, "business", "broker_failure")
			return payload, parsed, fmt.Errorf("toss api error: %s %s", looseString(errorObject["code"]), looseString(errorObject["message"]))
		}
		if hasError {
			c.observeCredential(profile, "business", "schema_failure")
			return payload, parsed, fmt.Errorf("toss response schema: error must be an object")
		}
		if result == nil {
			c.observeCredential(profile, "business", "schema_failure")
			return payload, parsed, fmt.Errorf("toss response schema: result must not be null")
		}
		if method == http.MethodGet {
			c.n18Observe(profile, path, accountHeader, result)
		}
		c.observeCredential(profile, "business", "success")
		return payload, parsed, nil
	}
	return nil, nil, fmt.Errorf("toss rate-limit retry budget exhausted")
}

func tossRateGroup(method, path string) string {
	if !strings.EqualFold(strings.TrimSpace(method), http.MethodGet) {
		return ""
	}
	cleanPath := strings.SplitN(path, "?", 2)[0]
	switch {
	case cleanPath == "/api/v1/accounts":
		return "ACCOUNT"
	case cleanPath == "/api/v1/holdings":
		return "ASSET"
	case cleanPath == "/api/v1/buying-power", cleanPath == "/api/v1/sellable-quantity", cleanPath == "/api/v1/commissions":
		return "ORDER_INFO"
	case cleanPath == "/api/v1/exchange-rate", strings.HasPrefix(cleanPath, "/api/v1/market-calendar/"):
		return "MARKET_INFO"
	default:
		return ""
	}
}

func tossRateInterval(group string, now time.Time) time.Duration {
	switch group {
	case "ACCOUNT":
		return time.Second
	case "ASSET":
		return 200 * time.Millisecond
	case "MARKET_INFO":
		return time.Second / 3
	case "ORDER_INFO":
		location, err := time.LoadLocation("Asia/Seoul")
		if err != nil {
			panic(err)
		}
		local := now.In(location)
		minutes := local.Hour()*60 + local.Minute()
		if minutes >= 9*60 && minutes < 9*60+10 {
			return time.Second / 3
		}
		return time.Second / 6
	default:
		return 0
	}
}

func (c *Client) waitRateGroup(ctx context.Context, group string) error {
	for group != "" {
		now := time.Now()
		c.rateMu.Lock()
		readyAt := c.rateNext[group]
		if blocked := c.rateBlockedUntil[group]; blocked.After(readyAt) {
			readyAt = blocked
		}
		if !readyAt.After(now) {
			c.rateNext[group] = now.Add(tossRateInterval(group, now))
			c.rateMu.Unlock()
			return nil
		}
		c.rateMu.Unlock()
		timer := time.NewTimer(time.Until(readyAt))
		select {
		case <-ctx.Done():
			timer.Stop()
			return ctx.Err()
		case <-timer.C:
		}
	}
	return nil
}

func (c *Client) observeRateLimit(group string, header http.Header) {
	if group == "" {
		return
	}
	observation := RateLimitObservation{
		Limit: header.Get("X-RateLimit-Limit"), Remaining: header.Get("X-RateLimit-Remaining"),
		Reset: header.Get("X-RateLimit-Reset"), Observed: time.Now().UTC(),
	}
	c.rateMu.Lock()
	c.rateObserved[group] = observation
	c.rateMu.Unlock()
}

func (c *Client) RateLimit(group string) (RateLimitObservation, bool) {
	c.rateMu.Lock()
	defer c.rateMu.Unlock()
	value, ok := c.rateObserved[strings.ToUpper(strings.TrimSpace(group))]
	return value, ok
}

func (c *Client) blockRateGroup(group string, duration time.Duration) {
	if group == "" {
		return
	}
	if duration <= 0 {
		duration = time.Second
	}
	until := time.Now().Add(duration)
	c.rateMu.Lock()
	if until.After(c.rateBlockedUntil[group]) {
		c.rateBlockedUntil[group] = until
	}
	c.rateMu.Unlock()
}

func retryAfter(header http.Header, now time.Time) time.Duration {
	value := strings.TrimSpace(header.Get("Retry-After"))
	if seconds, err := strconv.Atoi(value); err == nil && seconds >= 0 {
		return time.Duration(seconds) * time.Second
	}
	if at, err := http.ParseTime(value); err == nil && at.After(now) {
		return at.Sub(now)
	}
	return time.Second
}

func looseString(value any) string {
	switch typed := value.(type) {
	case string:
		return strings.TrimSpace(typed)
	case fmt.Stringer:
		return strings.TrimSpace(typed.String())
	case float64:
		if typed == float64(int64(typed)) {
			return strconv.FormatInt(int64(typed), 10)
		}
		return strconv.FormatFloat(typed, 'f', -1, 64)
	case int:
		return strconv.Itoa(typed)
	case int64:
		return strconv.FormatInt(typed, 10)
	default:
		return ""
	}
}

func looseInt(value any) int64 {
	switch typed := value.(type) {
	case float64:
		return int64(typed)
	case int:
		return int64(typed)
	case int64:
		return typed
	case string:
		cleaned := strings.ReplaceAll(strings.TrimSpace(typed), ",", "")
		parsed, _ := strconv.ParseInt(cleaned, 10, 64)
		return parsed
	default:
		return 0
	}
}
