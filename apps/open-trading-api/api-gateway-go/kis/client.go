// Package kis provides a thin REST client around KIS Open API endpoints.
// Order/quote calls share auth-token lifecycle managed by the auth package.
// Phase-3 observes token and business outcomes at their existing send owners;
// recording URLs, request bodies, raw errors, or credential values was rejected.
// N1 makes transport success insufficient: an unreadable body, malformed schema,
// missing rt_cd, or non-zero provider code is returned as an error.
// N7-C adds an attempt-limited entrypoint for the exact domestic candle-ingestion
// fallback. Its caller passes one because the Rust coordinate ledger owns the
// three-attempt schedule; stacking both retry loops was rejected.
// N14-A prepares authentication before the durable business-send hook. Typed
// stages keep token/config failures out of CTCA budgets; guessing from an absent
// HTTP status and charging OAuth as a business request were rejected.
package kis

import (
	"bytes"
	"context"
	"encoding/json"
	"fmt"
	"io"
	"net/http"
	"net/url"
	"strconv"
	"strings"
	"sync"
	"time"

	"github.com/koreainvestment/open-trading-api/api-gateway-go/auth"
)

type Client struct {
	poolOnce     sync.Once
	pool         *collectionPool
	auth         *auth.Manager
	http         *http.Client
	calendarHTTP *http.Client
	metrics      *metricsCollector
	observerMu   sync.RWMutex
	observer     func(logicalCredential, operationClass, resultClass string)
}

func NewClient(am *auth.Manager) *Client {
	calendarTransport := http.DefaultTransport.(*http.Transport).Clone()
	calendarTransport.DisableKeepAlives = true // No reused-connection implicit GET retry.
	calendarTransport.ForceAttemptHTTP2 = false
	return &Client{
		auth: am,
		http: &http.Client{Timeout: 15 * time.Second},
		// CTCA0903R owns a physical-send budget. Redirect following would send a
		// second request outside its durable counter, so this policy is immutable
		// and isolated from every other KIS tuple.
		calendarHTTP: &http.Client{
			Transport: calendarTransport,
			Timeout:   15 * time.Second,
			CheckRedirect: func(*http.Request, []*http.Request) error {
				return http.ErrUseLastResponse
			},
		},
		metrics: newMetricsCollector(),
	}
}

func (c *Client) Metrics() string {
	return c.metrics.render()
}

// SetCredentialObserver extends the existing observeCall/observeFailure
// boundary with the common five-field credential recorder. The observer never
// receives a path, query, payload, raw error, token, or app key.
func (c *Client) SetCredentialObserver(observer func(logicalCredential, operationClass, resultClass string)) {
	c.observerMu.Lock()
	defer c.observerMu.Unlock()
	c.observer = observer
}

func (c *Client) observeCredential(label, operationClass, resultClass string) {
	c.metrics.observeCredential(label, operationClass, resultClass)
	c.observerMu.RLock()
	observer := c.observer
	c.observerMu.RUnlock()
	if observer != nil {
		observer(label, operationClass, resultClass)
	}
}

func (c *Client) ObserveAuthOutbound(observation auth.OutboundObservation) {
	label := observation.LogicalCredential
	if label == "" {
		label = "kis:" + normalizeMetricLabel(observation.Mode, "prod")
	}
	if observation.Failure != "" {
		c.metrics.observeFailure(observation.Origin, observation.Mode, observation.Method, observation.Path, observation.TRID, observation.Failure, observation.Duration)
		c.observeCredential(label, "token", observation.Failure+"_failure")
		return
	}
	c.metrics.observeCall(observation.Origin, observation.Mode, observation.Method, observation.Path, observation.TRID, observation.StatusCode, observation.RTCD, observation.Duration)
	resultClass := "success"
	if observation.StatusCode < 200 || observation.StatusCode >= 300 {
		resultClass = "http_failure"
	}
	c.observeCredential(label, "token", resultClass)
}

func (c *Client) CallWithHeaders(
	ctx context.Context,
	user, mode, method, path, trID string,
	query map[string]string,
	body any,
	extraHeaders map[string]string,
) ([]byte, http.Header, error) {
	return c.callWithHeadersLimit(ctx, user, mode, method, path, trID, query, body, extraHeaders, 4)
}

// CallWithHeadersLimit is reserved for exact internal ingestion contracts whose
// durable state machine owns the retry budget. It cannot widen the existing origin
// allowlist and clamps attempts to the client's established maximum.
func (c *Client) CallWithHeadersLimit(
	ctx context.Context,
	user, mode, method, path, trID string,
	query map[string]string,
	body any,
	extraHeaders map[string]string,
	maxAttempts int,
) ([]byte, http.Header, error) {
	if maxAttempts < 1 {
		maxAttempts = 1
	}
	if maxAttempts > 4 {
		maxAttempts = 4
	}
	return c.callWithHeadersLimit(ctx, user, mode, method, path, trID, query, body, extraHeaders, maxAttempts)
}

// CallWithHeadersLimitBeforeSend is the narrow ingestion entrypoint for a
// caller-owned durable admission. The hook runs after token preparation and on
// every retry immediately before the physical business Do; failing it sends no
// broker request and does not widen the KIS origin/tuple allowlist.
func (c *Client) CallWithHeadersLimitBeforeSend(
	ctx context.Context,
	user, mode, method, path, trID string,
	query map[string]string,
	body any,
	extraHeaders map[string]string,
	maxAttempts int,
	beforeSend func() error,
) ([]byte, http.Header, error) {
	if maxAttempts < 1 {
		maxAttempts = 1
	}
	if maxAttempts > 4 {
		maxAttempts = 4
	}
	return c.callWithHeadersLimitHook(ctx, user, mode, method, path, trID, query, body, extraHeaders, maxAttempts, beforeSend)
}

// CalendarCallStage identifies the boundary actually reached by a calendar call.
type CalendarCallStage string

const (
	CalendarStageAuth       CalendarCallStage = "auth"
	CalendarStageBeforeSend CalendarCallStage = "before_send"
	CalendarStageBusiness   CalendarCallStage = "business"
)

type CalendarCallError struct {
	Stage CalendarCallStage
	Err   error
}

func (e *CalendarCallError) Error() string { return string(e.Stage) + ": " + e.Err.Error() }
func (e *CalendarCallError) Unwrap() error { return e.Err }

// CallCalendarOnce preserves the first response without implicit business retries.
func (c *Client) CallCalendarOnce(ctx context.Context, user, mode, method, path, trID string,
	query map[string]string, extraHeaders map[string]string,
) ([]byte, http.Header, error) {
	return c.CallCalendarOnceBeforeSend(ctx, user, mode, method, path, trID, query, extraHeaders, nil)
}

// CallCalendarOnceBeforeSend runs the durable claim hook after token preparation
// and immediately before Do. A failed hook forbids the physical business send.
// OAuth remains separately observed by auth.Manager within the same context.
func (c *Client) CallCalendarOnceBeforeSend(ctx context.Context, user, mode, method, path, trID string,
	query map[string]string, extraHeaders map[string]string, beforeSend func() error,
) ([]byte, http.Header, error) {
	if auth.KISOrigin(ctx) != "calendar" || method != http.MethodGet || path != "/uapi/domestic-stock/v1/quotations/chk-holiday" || trID != "CTCA0903R" {
		return nil, nil, fmt.Errorf("calendar single-send tuple is denied")
	}
	stage := CalendarStageAuth
	raw, headers, err := c.callWithHeadersLimitHook(ctx, user, mode, method, path, trID, query, nil, extraHeaders, 1, func() error {
		stage = CalendarStageBeforeSend
		if beforeSend != nil {
			if err := beforeSend(); err != nil {
				return err
			}
		}
		stage = CalendarStageBusiness
		return nil
	})
	if err != nil {
		err = &CalendarCallError{Stage: stage, Err: err}
	}
	return raw, headers, err
}

func (c *Client) callWithHeadersLimit(
	ctx context.Context,
	user, mode, method, path, trID string,
	query map[string]string,
	body any,
	extraHeaders map[string]string,
	maxAttempts int,
) ([]byte, http.Header, error) {
	return c.callWithHeadersLimitHook(ctx, user, mode, method, path, trID, query, body, extraHeaders, maxAttempts, nil)
}

func (c *Client) callWithHeadersLimitHook(ctx context.Context, user, mode, method, path, trID string,
	query map[string]string, body any, extraHeaders map[string]string, maxAttempts int, beforeSend func() error,
) ([]byte, http.Header, error) {
	origin := auth.KISOrigin(ctx)
	haltStatus := ctx.Value(haltStatusContextKey{}) == true && haltStatusTuple(origin, method, path, trID)
	if !haltStatus && origin != "execution" && origin != "manual" &&
		(origin != "market_data" || !allowedAutomaticMarketData(method, path, trID)) &&
		(origin != "ingestion" || !allowedIngestion(method, path, trID)) &&
		(origin != "portfolio_read" || !allowedPortfolioRead(method, path, trID)) &&
		(origin != "calendar" || !allowedCalendar(method, path, trID)) {
		return nil, nil, fmt.Errorf("KIS outbound origin %q is denied; only explicit execution, manual, or an exact automatic market-data/ingestion/portfolio/calendar allowlist tuple is allowed", origin)
	}
	if c.auth == nil {
		return nil, nil, fmt.Errorf("authentication manager unavailable")
	}
	cfg := c.auth.Config()
	if cfg == nil {
		c.metrics.observeFailure(origin, mode, method, path, trID, "config", time.Duration(0))
		return nil, nil, fmt.Errorf("config not loaded")
	}

	owner := c.auth
	var collection *collectionKey
	if haltStatus || collectionTuple(origin, method, path, trID) {
		if mode != "prod" || (!haltStatus && !collectionPeriod(trID, query)) {
			return nil, nil, fmt.Errorf("invalid stock collection mode/period")
		}
		for key := range extraHeaders {
			switch strings.ToLower(key) {
			case "authorization", "appkey", "appsecret", "tr_id":
				return nil, nil, fmt.Errorf("credential/tuple header override denied")
			}
		}
		c.poolOnce.Do(func() { c.pool = newCollectionPool(c.auth) })
		var err error
		if haltStatus {
			collection, err = c.pool.acquireFor(ctx, true)
		} else {
			collection, err = c.pool.acquire(ctx)
		}
		if err != nil {
			return nil, nil, err
		}
		defer c.pool.release(collection)
		owner = collection.owner
		cfg = owner.Config()
		maxAttempts = 1
	}
	appKey, appSec, err := cfg.CredsFor(mode)
	if err != nil {
		c.metrics.observeFailure(origin, mode, method, path, trID, "config", time.Duration(0))
		return nil, nil, err
	}
	restHost, _ := cfg.EndpointFor(mode)

	endpoint, err := url.Parse(restHost + path)
	if err != nil {
		return nil, nil, err
	}
	if len(query) > 0 {
		q := endpoint.Query()
		for k, v := range query {
			if strings.EqualFold(k, "tr_cont") {
				continue
			}
			q.Set(k, v)
		}
		endpoint.RawQuery = q.Encode()
	}

	var bodyBytes []byte
	if body != nil {
		buf, err := json.Marshal(body)
		if err != nil {
			return nil, nil, err
		}
		bodyBytes = buf
	}
	httpClient := c.http
	if collection != nil {
		httpClient = collectionHTTP(c.http)
	}
	if origin == "calendar" && path == "/uapi/domestic-stock/v1/quotations/chk-holiday" && trID == "CTCA0903R" {
		httpClient = c.calendarHTTP
	}

	for attempt := 1; attempt <= maxAttempts; attempt += 1 {
		if err := ctx.Err(); err != nil {
			return nil, nil, err
		}
		token, generation, err := owner.TokenWithGeneration(ctx, user, mode)
		if err != nil {
			c.metrics.observeFailure(origin, mode, method, path, trID, "auth", time.Duration(0))
			return nil, nil, err
		}

		var bodyReader io.Reader
		if bodyBytes != nil {
			bodyReader = bytes.NewReader(bodyBytes)
		}

		req, err := http.NewRequestWithContext(ctx, method, endpoint.String(), bodyReader)
		if err != nil {
			return nil, nil, err
		}
		req.Header.Set("Content-Type", "application/json")
		req.Header.Set("authorization", "Bearer "+token)
		req.Header.Set("appkey", appKey)
		req.Header.Set("appsecret", appSec)
		req.Header.Set("tr_id", trID)
		req.Header.Set("custtype", "P")
		for key, value := range extraHeaders {
			if strings.TrimSpace(value) == "" {
				continue
			}
			req.Header.Set(key, value)
		}

		startedAt := time.Now()
		if err := ctx.Err(); err != nil {
			return nil, nil, err
		}
		if collection != nil {
			if err := waitCollection(ctx, time.Until(collection.next)); err != nil {
				return nil, nil, err
			}
		}
		if beforeSend != nil {
			if err := beforeSend(); err != nil {
				return nil, nil, err
			}
		}
		// The collection transport prohibits redirects and implicit retries.
		c.metrics.beginSend(collection != nil)
		resp, err := httpClient.Do(req)
		if err != nil {
			c.metrics.finishSend("transport_failure")
			c.metrics.observeFailure(origin, mode, method, path, trID, "transport", time.Since(startedAt))
			c.observeCredential(owner.CredentialLabel(), "business", "transport_failure")
			return nil, nil, fmt.Errorf("kis call: %w", err)
		}

		respBody, readErr := io.ReadAll(resp.Body)
		resp.Body.Close()
		if readErr != nil {
			c.metrics.finishSend("read_failure")
			c.metrics.observeFailure(origin, mode, method, path, trID, "read", time.Since(startedAt))
			c.observeCredential(owner.CredentialLabel(), "business", "read_failure")
			return nil, nil, readErr
		}
		rtCD := extractRTCD(respBody)
		responseHeaders := resp.Header.Clone()
		responseHeaders.Set("X-MTD-HTTP-Status", strconv.Itoa(resp.StatusCode))
		c.metrics.observeCall(origin, mode, method, path, trID, resp.StatusCode, rtCD, time.Since(startedAt))
		var providerErr error
		if resp.StatusCode >= 200 && resp.StatusCode < 300 {
			providerErr = validateKISBusinessResponse(respBody)
		}
		resultClass := "success"
		if resp.StatusCode < 200 || resp.StatusCode >= 300 {
			resultClass = "http_failure"
		} else if rtCD != "" && rtCD != "0" {
			resultClass = "broker_failure"
		} else if providerErr != nil {
			resultClass = "schema_failure"
		}
		c.metrics.finishSend(resultClass)
		c.observeCredential(owner.CredentialLabel(), "business", resultClass)

		if attempt < maxAttempts && shouldRetryRateLimit(method, attempt, resp.StatusCode, respBody) {
			select {
			case <-ctx.Done():
				return nil, nil, ctx.Err()
			case <-time.After(rateLimitBackoff(attempt)):
			}
			continue
		}
		// Invalidity is independent of the business retry budget. The pool
		// never resends: the next admitted call renews through single-flight
		// and the same shared tokenP reservation. Late errors cannot evict a
		// newer generation or another key's cache.
		if shouldRetryExpiredToken(1, respBody) && (collection != nil || attempt < maxAttempts) {
			owner.InvalidateTokenGeneration(mode, generation)
			if attempt < maxAttempts {
				continue
			}
		}

		if resp.StatusCode < 200 || resp.StatusCode >= 300 {
			return respBody, responseHeaders, fmt.Errorf("kis status %d", resp.StatusCode)
		}
		if providerErr != nil {
			return respBody, responseHeaders, providerErr
		}
		return respBody, responseHeaders, nil
	}

	return nil, nil, fmt.Errorf("kis retry budget exhausted")
}

// allowedCalendar is the complete automatic exchange-calendar surface. It is
// intentionally separate from ingestion so future candle tuples cannot inherit
// the daily calendar principal.
func allowedCalendar(method, path, trID string) bool {
	if strings.ToUpper(strings.TrimSpace(method)) != http.MethodGet {
		return false
	}
	return (path == "/uapi/domestic-stock/v1/quotations/chk-holiday" && trID == "CTCA0903R") ||
		(path == "/uapi/overseas-price/v1/quotations/inquire-daily-chartprice" && trID == "FHKST03030100")
}

func validateKISBusinessResponse(body []byte) error {
	var envelope map[string]json.RawMessage
	if err := json.Unmarshal(body, &envelope); err != nil || envelope == nil {
		if err == nil {
			err = fmt.Errorf("top-level JSON value is not an object")
		}
		return fmt.Errorf("kis response schema: %w", err)
	}
	rawCode, ok := envelope["rt_cd"]
	if !ok {
		return fmt.Errorf("kis response schema: rt_cd is missing")
	}
	var code string
	if err := json.Unmarshal(rawCode, &code); err != nil || strings.TrimSpace(code) == "" {
		return fmt.Errorf("kis response schema: rt_cd must be a non-empty string")
	}
	if strings.TrimSpace(code) != "0" {
		var msgCode, message string
		_ = json.Unmarshal(envelope["msg_cd"], &msgCode)
		_ = json.Unmarshal(envelope["msg1"], &message)
		return fmt.Errorf("kis api error: %s %s %s", code, strings.TrimSpace(msgCode), strings.TrimSpace(message))
	}
	return nil
}

// allowedIngestion is the complete KIS surface for Track E/N7-C/N7-B. Bond security,
// the V1a overseas-index evidence query, and the domestic equity fallback are
// read-only; origin alone
// is never sufficient to pass this gate, and no order/account TR is admitted.
// Handler-level validation further restricts the overseas tuple to N, the three
// officially confirmed symbols, D/W, and the 17 approved investigation dates.
func allowedIngestion(method, path, trID string) bool {
	if strings.ToUpper(strings.TrimSpace(method)) != http.MethodGet {
		return false
	}
	type tuple struct {
		path string
		trID string
	}
	allowed := [...]tuple{
		{"/uapi/domestic-bond/v1/quotations/inquire-daily-itemchartprice", "FHKBJ773701C0"},
		{"/uapi/overseas-price/v1/quotations/inquire-daily-chartprice", "FHKST03030100"},
		{"/uapi/domestic-stock/v1/quotations/inquire-daily-itemchartprice", "FHKST03010100"},
		{"/uapi/domestic-stock/v1/quotations/inquire-time-dailychartprice", "FHKST03010230"},
		{"/uapi/domestic-stock/v1/quotations/investor-trade-by-stock-daily", "FHPTJ04160001"},
		{"/uapi/domestic-stock/v1/quotations/inquire-daily-indexchartprice", "FHKUP03500100"},
		{"/uapi/domestic-stock/v1/quotations/inquire-time-indexchartprice", "FHKUP03500200"},
	}
	for _, candidate := range allowed {
		if path == candidate.path && trID == candidate.trID {
			return true
		}
	}
	return false
}

// allowedAutomaticMarketData is the sole transport exception to the default
// automatic-KIS deny gate. User decisions restored only the domestic
// investor-flow surface: market-wide 0403 snapshots, foreign-member 0433 trend,
// the four-slot investor estimate, and the sole official 0440 tuple used for
// both 0440 and reconstructed 0441 rankings. Method, path and TR ID must all match;
// adding a generated route or merely tagging a context market_data cannot widen
// the exception.  Orders/accounts and every other quote remain denied.
func allowedAutomaticMarketData(method, path, trID string) bool {
	if strings.ToUpper(strings.TrimSpace(method)) != http.MethodGet {
		return false
	}
	type tuple struct {
		path string
		trID string
	}
	allowed := [...]tuple{
		{"/uapi/domestic-stock/v1/quotations/inquire-investor-time-by-market", "FHPTJ04030000"},
		{"/uapi/domestic-stock/v1/quotations/frgnmem-pchs-trend", "FHKST644400C0"},
		{"/uapi/domestic-stock/v1/quotations/investor-trend-estimate", "HHPTJ04160200"},
		{"/uapi/domestic-stock/v1/quotations/foreign-institution-total", "FHPTJ04400000"},
	}
	for _, candidate := range allowed {
		if path == candidate.path && trID == candidate.trID {
			return true
		}
	}
	return false
}

// allowedPortfolioRead is the complete automatic KIS account surface approved
// for page-entry balance refresh and the daily snapshot. Origin alone is not a
// grant: method, path, and TR ID must match one of these three read-only tuples.
func allowedPortfolioRead(method, path, trID string) bool {
	if strings.ToUpper(strings.TrimSpace(method)) != http.MethodGet {
		return false
	}
	type tuple struct {
		path string
		trID string
	}
	allowed := [...]tuple{
		{"/uapi/domestic-stock/v1/trading/inquire-balance", "TTTC8434R"},
		{"/uapi/overseas-stock/v1/trading/inquire-balance", "TTTS3012R"},
		{"/uapi/overseas-stock/v1/trading/inquire-present-balance", "CTRP6504R"},
	}
	for _, candidate := range allowed {
		if path == candidate.path && trID == candidate.trID {
			return true
		}
	}
	return false
}

// Call invokes a KIS Open API REST endpoint.
//   - mode: "prod" or "vps"
//   - method: GET or POST
//   - path: e.g. "/uapi/domestic-stock/v1/quotations/inquire-price"
//   - trID: KIS transaction ID header
//   - query: optional query parameters (GET)
//   - body: optional JSON body (POST)
func (c *Client) Call(
	ctx context.Context,
	user, mode, method, path, trID string,
	query map[string]string,
	body any,
) ([]byte, error) {
	raw, _, err := c.CallWithHeaders(ctx, user, mode, method, path, trID, query, body, nil)
	return raw, err
}

// CallJSON does Call and decodes the JSON response into out.
func (c *Client) CallJSON(
	ctx context.Context,
	user, mode, method, path, trID string,
	query map[string]string,
	body any,
	out any,
) error {
	raw, err := c.Call(ctx, user, mode, method, path, trID, query, body)
	if err != nil {
		return err
	}
	if out == nil {
		return nil
	}
	return json.Unmarshal(raw, out)
}

func shouldRetryRateLimit(method string, attempt, statusCode int, body []byte) bool {
	if strings.ToUpper(method) != http.MethodGet || attempt >= 3 {
		return false
	}
	msgCD := extractMsgCD(body)
	if msgCD != "EGW00201" {
		return false
	}
	return statusCode >= 200
}

func shouldRetryExpiredToken(attempt int, body []byte) bool {
	if attempt >= 4 {
		return false
	}
	return extractMsgCD(body) == "EGW00123"
}

func rateLimitBackoff(attempt int) time.Duration {
	switch attempt {
	case 1:
		return 250 * time.Millisecond
	case 2:
		return 600 * time.Millisecond
	default:
		return time.Second
	}
}

func extractMsgCD(body []byte) string {
	var payload struct {
		MsgCD string `json:"msg_cd"`
	}
	if err := json.Unmarshal(body, &payload); err != nil {
		return ""
	}
	return payload.MsgCD
}
