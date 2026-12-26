package handlers

// S0 operator protection boundary.
//
// The bearer secret is loaded exactly once at process startup. Missing secret
// files keep the gateway usable but make the whole /api/system/ops route group
// fail closed. Request-supplied identity (including X-User-Id and body fields)
// is deliberately ignored: successful bearer verification creates the sole
// fixed principal. Challenges are memory-only, one-shot, and bind all four
// mutation coordinates. Persisting browser/operator tokens, raw scopes, URLs,
// request bodies, or upstream errors was rejected.

import (
	"bufio"
	"bytes"
	"crypto/hmac"
	"crypto/sha256"
	"crypto/subtle"
	"encoding/hex"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"net"
	"net/url"
	"os"
	"path/filepath"
	"regexp"
	"strconv"
	"strings"
	"sync"
	"time"

	"github.com/fentanest/mytradingdesk/pkg/svckit/fsutil"
	"github.com/fentanest/mytradingdesk/pkg/svckit/hashutil"
	"github.com/fentanest/mytradingdesk/pkg/svckit/randid"
	"github.com/fentanest/mytradingdesk/pkg/svckit/ratelimit"
	"github.com/gofiber/fiber/v2"
)

const (
	operatorPrincipal     = "operator"
	operatorPrincipalKey  = "system.operator.principal"
	operatorChallengeTTL  = 60 * time.Second
	operatorRateWindow    = time.Minute
	operatorTokenMinBytes = 32

	operatorSessionCookieName = "mtd_ops_session"
	operatorSessionTTL        = 12 * time.Hour
	operatorSessionKeyLabel   = "mtd-bt-ops-session-v1"
	operatorSessionVersion    = "v1"
	operatorCSRFHeader        = "X-MTD-CSRF"

	operatorSessionModeLocalAuto        = "local_auto"
	operatorSessionModePasswordRequired = "password_required"

	operatorForbiddenCSRFMessage        = "교차 출처 요청은 허용되지 않습니다."
	operatorForbiddenCSRFMissingMessage = "CSRF 확인이 필요합니다. X-MTD-CSRF 헤더를 확인해 주세요."
)

var (
	errOperatorUnavailable  = errors.New("operator credential is unavailable")
	errChallengeInvalid     = errors.New("operator challenge is invalid")
	errChallengeExpired     = errors.New("operator challenge expired")
	errChallengeConsumed    = errors.New("operator challenge already consumed")
	errOperationRateLimited = errors.New("operator operation rate limit exceeded")
	operatorSafePart        = regexp.MustCompile(`^[A-Za-z0-9@._:-]+$`)
	operatorCoordinateRef   = regexp.MustCompile(`^retry1:[a-f0-9]{64}$`)
)

// OperatorScope is intentionally smaller than the E-CTL internal selector.
// Exactly one public selector is allowed; request_source remains server-owned.
type OperatorScope struct {
	All           bool   `json:"all,omitempty"`
	Asset         string `json:"asset,omitempty"`
	Symbol        string `json:"symbol,omitempty"`
	RequestID     string `json:"request_id,omitempty"`
	CoordinateRef string `json:"coordinate_ref,omitempty"`
}

func (s OperatorScope) normalized() (OperatorScope, error) {
	normalized := OperatorScope{
		All:           s.All,
		Asset:         strings.ToLower(strings.TrimSpace(s.Asset)),
		Symbol:        strings.ToUpper(strings.TrimSpace(s.Symbol)),
		RequestID:     strings.TrimSpace(s.RequestID),
		CoordinateRef: strings.ToLower(strings.TrimSpace(s.CoordinateRef)),
	}
	selectors := 0
	if normalized.All {
		selectors++
	}
	if normalized.Asset != "" {
		selectors++
	}
	if normalized.Symbol != "" {
		selectors++
	}
	if normalized.RequestID != "" {
		selectors++
	}
	if normalized.CoordinateRef != "" {
		selectors++
	}
	if selectors != 1 {
		return OperatorScope{}, errors.New("scope must select exactly one supported selector")
	}
	for _, value := range []string{normalized.Asset, normalized.Symbol, normalized.RequestID, normalized.CoordinateRef} {
		if value != "" && (len(value) > 128 || !operatorSafePart.MatchString(value)) {
			return OperatorScope{}, errors.New("scope contains an unsafe component")
		}
	}
	return normalized, nil
}

func (s OperatorScope) kindAndRef() (string, string) {
	switch {
	case s.All:
		return "all", "all"
	case s.RequestID != "":
		return "request_id", digestString(s.RequestID)
	case s.CoordinateRef != "":
		return "coordinate_ref", s.CoordinateRef
	case s.Symbol != "":
		return "symbol", s.Symbol
	default:
		return "asset", s.Asset
	}
}

type OperatorBinding struct {
	OperationClass string        `json:"operation_class"`
	Scope          OperatorScope `json:"scope"`
	IdempotencyKey string        `json:"idempotency_key"`
}

func (b OperatorBinding) normalized() (OperatorBinding, error) {
	operationClass := strings.ToLower(strings.TrimSpace(b.OperationClass))
	if !validOperatorOperationClass(operationClass) {
		return OperatorBinding{}, errors.New("unsupported operator operation class")
	}
	idempotencyKey := strings.TrimSpace(b.IdempotencyKey)
	if len(idempotencyKey) < 8 || len(idempotencyKey) > 128 || !operatorSafePart.MatchString(idempotencyKey) {
		return OperatorBinding{}, errors.New("idempotency_key must be 8..128 safe characters")
	}
	scope, err := b.Scope.normalized()
	if err != nil {
		return OperatorBinding{}, err
	}
	if strings.HasPrefix(operationClass, "ingestion_collectors_") && scope.RequestID != "collectors" {
		return OperatorBinding{}, errors.New("collector operation requires exact collectors scope")
	}
	if strings.HasPrefix(operationClass, "ingestion_period_reset_") {
		if !regexp.MustCompile(`^reset1:[a-f0-9]{64}$`).MatchString(scope.RequestID) {
			return OperatorBinding{}, errors.New("reset requires immutable request digest")
		}
	}
	if strings.HasPrefix(operationClass, "ingestion_reimport_") {
		if !regexp.MustCompile(`^reimport1:[a-f0-9]{64}$`).MatchString(scope.RequestID) {
			return OperatorBinding{}, errors.New("reimport requires immutable request digest")
		}
	}
	if operationClass == "ingestion_manual_backfill" || operationClass == "ingestion_manual_update" {
		if scope.Asset != "equity_kr" && scope.Asset != "equity_us" {
			return OperatorBinding{}, errors.New("manual ingestion requires equity_kr or equity_us asset scope")
		}
	}
	if operationClass == "ingestion_manual_deepen" && scope.Asset != "equity_us" {
		return OperatorBinding{}, errors.New("manual deepen requires equity_us asset scope")
	}
	if operationClass == "ingestion_coordinate_retry" {
		if !operatorCoordinateRef.MatchString(scope.CoordinateRef) {
			return OperatorBinding{}, errors.New("coordinate retry requires coordinate_ref")
		}
	} else if scope.CoordinateRef != "" {
		return OperatorBinding{}, errors.New("coordinate_ref is limited to coordinate retry")
	}
	return OperatorBinding{OperationClass: operationClass, Scope: scope, IdempotencyKey: idempotencyKey}, nil
}

func validOperatorOperationClass(value string) bool {
	if collectionTargetOperationClass(value) || badRowOperationClass(value) {
		return true
	}
	switch value {
	case "ingestion_collectors_drain", "ingestion_collectors_resume", "symbols_collect_kr", "symbols_collect_us":
		return true
	case "ingestion_period_reset_stop", "ingestion_reimport_stop", "ingestion_period_reset_inspect", "ingestion_period_reset_apply", "ingestion_period_reset_acknowledge", "ingestion_period_reset_confirm_release", "ingestion_period_reset_cleanup", "ingestion_reimport_acknowledge", "ingestion_reimport_inspect", "ingestion_reimport_apply", "credential_validation", "ingestion_start", "ingestion_pause", "ingestion_resume", "ingestion_restart", "ingestion_coordinate_retry", "ingestion_manual_backfill", "ingestion_manual_update", "ingestion_manual_deepen":
		return true
	default:
		return false
	}
}

func (b OperatorBinding) fingerprint(principal string) string {
	kind, reference := b.Scope.kindAndRef()
	return digestString(strings.Join([]string{
		principal,
		b.OperationClass,
		kind,
		reference,
		b.IdempotencyKey,
	}, "\x00"))
}

type operatorChallenge struct {
	Fingerprint string
	ExpiresAt   time.Time
	Consumed    bool
}

type OperatorChallenge struct {
	ID        string `json:"challenge_id"`
	ExpiresAt string `json:"expires_at"`
	TTL       int    `json:"ttl_seconds"`
}

type operatorRateBucket struct {
	StartedAt time.Time
	Count     int
}

type operatorIdempotencyRecord struct {
	RequestID   string
	Phase       string
	ResultClass string
}

type OperatorIdempotencyReplay struct {
	RequestID   string `json:"request_id"`
	Phase       string `json:"phase"`
	ResultClass string `json:"result_class"`
}

// OperatorLedgerEvent is the exact ten-field S0 audit DTO. Keep this separate
// from writeAuditEvent: the older diagnostic intentionally contains route/body
// fragments that are forbidden at this control-plane boundary.
type OperatorLedgerEvent struct {
	Timestamp              string `json:"timestamp"`
	AuthenticatedPrincipal string `json:"authenticated_principal"`
	OperationClass         string `json:"operation_class"`
	ScopeKind              string `json:"scope_kind"`
	SanitizedScopeRef      string `json:"sanitized_scope_ref"`
	IdempotencyKeyDigest   string `json:"idempotency_key_digest"`
	ChallengeIDDigest      string `json:"challenge_id_digest"`
	RequestID              string `json:"request_id"`
	Phase                  string `json:"phase"`
	ResultClass            string `json:"result_class"`
}

type OperatorControl struct {
	token    []byte
	dataRoot string
	now      func() time.Time
	// adminPassword is optional. The default reads MTD_ADMIN_PASSWORD at call
	// time so tests can control the mode; an empty value means local_auto.
	adminPassword func() string

	mu              sync.Mutex
	challenges      map[string]operatorChallenge
	rate            map[string]operatorRateBucket
	loginRateOnce   sync.Once
	loginIPRate     *ratelimit.Limiter
	loginGlobalRate *ratelimit.Limiter
	ledgerMu        sync.Mutex
	idempotency     map[string]operatorIdempotencyRecord
	ledgerErr       error
}

// NewOperatorControl performs the one and only credential read. Any missing,
// empty, or short token is represented as an unavailable optional feature.
func NewOperatorControl(tokenFile, dataRoot string) *OperatorControl {
	control := &OperatorControl{
		dataRoot:      strings.TrimSpace(dataRoot),
		now:           time.Now,
		adminPassword: func() string { return os.Getenv("MTD_ADMIN_PASSWORD") },
		challenges:    make(map[string]operatorChallenge),
		rate:          make(map[string]operatorRateBucket),
		idempotency:   make(map[string]operatorIdempotencyRecord),
	}
	value, err := os.ReadFile(strings.TrimSpace(tokenFile))
	value = bytes.TrimSpace(value)
	if err == nil && len(value) >= operatorTokenMinBytes {
		control.token = append([]byte(nil), value...)
	}
	control.ledgerErr = control.restoreLedger()
	control.initLoginRateLimiters()
	return control
}

func (o *OperatorControl) initLoginRateLimiters() {
	if o == nil {
		return
	}
	o.loginRateOnce.Do(func() {
		if o.loginIPRate == nil {
			o.loginIPRate = ratelimit.New(4096,
				ratelimit.Window{Duration: time.Minute, Limit: 10},
				ratelimit.Window{Duration: time.Hour, Limit: 30},
			)
		}
		if o.loginGlobalRate == nil {
			o.loginGlobalRate = ratelimit.New(1,
				ratelimit.Window{Duration: time.Minute, Limit: 30},
				ratelimit.Window{Duration: time.Hour, Limit: 100},
			)
		}
	})
}

func (o *OperatorControl) allowSessionLogin(ip string) (bool, time.Duration) {
	if o == nil {
		return false, time.Second
	}
	o.initLoginRateLimiters()
	now := time.Now().UTC()
	if o.now != nil {
		now = o.now().UTC()
	}
	key := strings.TrimSpace(ip)
	if key == "" {
		key = "unknown"
	}
	if ok, retry := o.loginIPRate.Allow(key, now); !ok {
		return false, retry
	}
	return o.loginGlobalRate.AllowGlobal(now)
}

func (o *OperatorControl) Available() bool {
	return o != nil && len(o.token) >= operatorTokenMinBytes
}

func (o *OperatorControl) adminPasswordValue() string {
	if o == nil {
		return ""
	}
	if o.adminPassword != nil {
		return o.adminPassword()
	}
	return os.Getenv("MTD_ADMIN_PASSWORD")
}

func (o *OperatorControl) sessionMode() string {
	if strings.TrimSpace(o.adminPasswordValue()) == "" {
		return operatorSessionModeLocalAuto
	}
	return operatorSessionModePasswordRequired
}

// sessionSigningKey derives the cookie signing key from the startup-loaded
// operator token. The raw token itself is never placed in a cookie, response,
// header, or log entry.
func (o *OperatorControl) sessionSigningKey() []byte {
	mac := hmac.New(sha256.New, o.token)
	_, _ = mac.Write([]byte(operatorSessionKeyLabel))
	return mac.Sum(nil)
}

// issueSessionToken creates v1.<expiresUnixSeconds>.<nonceHex>.<hmacHex>.
func (o *OperatorControl) issueSessionToken() (string, time.Time, error) {
	nonce, err := randid.Hex(16)
	if err != nil {
		return "", time.Time{}, fmt.Errorf("generate operator session nonce: %w", err)
	}
	expiresAt := o.now().UTC().Add(operatorSessionTTL)
	payload := fmt.Sprintf("%s.%d.%s", operatorSessionVersion, expiresAt.Unix(), nonce)
	mac := hmac.New(sha256.New, o.sessionSigningKey())
	_, _ = mac.Write([]byte(payload))
	return payload + "." + hex.EncodeToString(mac.Sum(nil)), expiresAt, nil
}

func (o *OperatorControl) verifySessionToken(value string) (time.Time, bool) {
	if !o.Available() {
		return time.Time{}, false
	}
	parts := strings.Split(value, ".")
	if len(parts) != 4 || parts[0] != operatorSessionVersion {
		return time.Time{}, false
	}
	if parts[1] == "" || len(parts[1]) > 12 {
		return time.Time{}, false
	}
	for _, r := range parts[1] {
		if r < '0' || r > '9' {
			return time.Time{}, false
		}
	}
	expiresUnix, err := strconv.ParseInt(parts[1], 10, 64)
	if err != nil || expiresUnix <= 0 {
		return time.Time{}, false
	}
	if len(parts[2]) != 32 {
		return time.Time{}, false
	}
	if _, err := hex.DecodeString(parts[2]); err != nil {
		return time.Time{}, false
	}
	signature, err := hex.DecodeString(parts[3])
	if err != nil || len(signature) != sha256.Size {
		return time.Time{}, false
	}
	payload := parts[0] + "." + parts[1] + "." + parts[2]
	mac := hmac.New(sha256.New, o.sessionSigningKey())
	_, _ = mac.Write([]byte(payload))
	if !hmac.Equal(signature, mac.Sum(nil)) {
		return time.Time{}, false
	}
	expiresAt := time.Unix(expiresUnix, 0).UTC()
	if !expiresAt.After(o.now().UTC()) {
		return time.Time{}, false
	}
	return expiresAt, true
}

func normalizeAuthorityPort(port string) (string, bool) {
	if port == "" {
		return "", true
	}
	if len(port) > 5 {
		return "", false
	}
	for _, r := range port {
		if r < '0' || r > '9' {
			return "", false
		}
	}
	value, err := strconv.Atoi(port)
	if err != nil || value <= 0 || value > 65535 {
		return "", false
	}
	return strconv.Itoa(value), true
}

func splitAuthority(authority string) (string, string, bool) {
	if authority == "" {
		return "", "", false
	}
	if host, port, err := net.SplitHostPort(authority); err == nil {
		normalizedPort, ok := normalizeAuthorityPort(port)
		if host == "" || !ok || normalizedPort == "" {
			return "", "", false
		}
		return strings.ToLower(host), normalizedPort, true
	}
	if strings.HasPrefix(authority, "[") && strings.HasSuffix(authority, "]") {
		host := authority[1 : len(authority)-1]
		if host == "" {
			return "", "", false
		}
		return strings.ToLower(host), "", true
	}
	if strings.ContainsAny(authority, ":/@[] \t\r\n") {
		return "", "", false
	}
	return strings.ToLower(authority), "", true
}

// verifyOperatorSameOrigin enforces Sec-Fetch-Site and Origin checks. An
// external TLS terminator may sit in front of HTTP nginx, so the Origin scheme
// is not compared with X-Forwarded-Proto; only its host and port must match the
// request Host after implicit default ports are normalized.
func verifyOperatorSameOrigin(c *fiber.Ctx) bool {
	if strings.EqualFold(strings.TrimSpace(c.Get("Sec-Fetch-Site")), "cross-site") {
		return false
	}
	origin := strings.TrimSpace(c.Get(fiber.HeaderOrigin))
	if origin == "" {
		return true
	}
	if strings.EqualFold(origin, "null") {
		return false
	}
	parsed, err := url.Parse(origin)
	if err != nil {
		return false
	}
	scheme := strings.ToLower(parsed.Scheme)
	defaultPort := ""
	switch scheme {
	case "http":
		defaultPort = "80"
	case "https":
		defaultPort = "443"
	default:
		return false
	}
	if parsed.Opaque != "" || parsed.User != nil || parsed.Path != "" || parsed.RawQuery != "" || parsed.Fragment != "" || parsed.Host == "" {
		return false
	}
	originHost := strings.ToLower(parsed.Hostname())
	if originHost == "" {
		return false
	}
	originPort, ok := normalizeAuthorityPort(parsed.Port())
	if !ok {
		return false
	}
	if originPort == "" {
		originPort = defaultPort
	}
	requestAuthority := strings.TrimSpace(c.Hostname())
	if requestAuthority == "" {
		requestAuthority = strings.TrimSpace(c.Get(fiber.HeaderHost))
	}
	requestHost, requestPort, ok := splitAuthority(requestAuthority)
	if !ok || requestHost == "" {
		return false
	}
	if requestPort == "" {
		requestPort = defaultPort
	}
	return originHost == requestHost && originPort == requestPort
}

// verifyOperatorSameOriginCSRF writes a 403 response and returns an error when
// the request fails either the custom CSRF header or same-origin checks.
// Callers must stop the chain when the returned error is non-nil.
func verifyOperatorSameOriginCSRF(c *fiber.Ctx) error {
	if strings.TrimSpace(c.Get(operatorCSRFHeader)) != "1" {
		_ = writeErrorEnvelope(c, fiber.StatusForbidden, operatorForbiddenCSRFMissingMessage, nil)
		return fiber.NewError(fiber.StatusForbidden, operatorForbiddenCSRFMissingMessage)
	}
	if !verifyOperatorSameOrigin(c) {
		_ = writeErrorEnvelope(c, fiber.StatusForbidden, operatorForbiddenCSRFMessage, nil)
		return fiber.NewError(fiber.StatusForbidden, operatorForbiddenCSRFMessage)
	}
	return nil
}

func operatorRequestSecure(c *fiber.Ctx) bool {
	if strings.EqualFold(strings.TrimSpace(c.Get(fiber.HeaderXForwardedProto)), "https") {
		return true
	}
	return strings.EqualFold(strings.TrimSpace(c.Protocol()), "https")
}

func operatorPrincipalFrom(c *fiber.Ctx) string {
	if c == nil {
		return ""
	}
	value, _ := c.Locals(operatorPrincipalKey).(string)
	return value
}

// RequireOperator is designed to be installed once on the whole ops route
// group. Individual handlers must never duplicate or weaken this check.
// Authorization: Bearer remains the original CLI/test path. Without it, a
// signed HttpOnly same-origin session cookie plus X-MTD-CSRF: 1 authenticates
// the same fixed principal.
func (o *OperatorControl) RequireOperator(c *fiber.Ctx) error {
	if !o.Available() {
		return writeErrorEnvelope(c, fiber.StatusServiceUnavailable, "운영자 인증이 설정되지 않았습니다. 운영자 런북의 「운영자 토큰」 절에 따라 토큰 파일을 설정하고 API 게이트웨이를 다시 시작해 주세요.", nil)
	}
	if header := strings.TrimSpace(c.Get(fiber.HeaderAuthorization)); header != "" {
		const prefix = "Bearer "
		if !strings.HasPrefix(header, prefix) {
			return writeErrorEnvelope(c, fiber.StatusUnauthorized, "운영자 인증이 필요합니다. 운영자 토큰을 입력해 주세요.", nil)
		}
		provided := []byte(strings.TrimSpace(strings.TrimPrefix(header, prefix)))
		if len(provided) != len(o.token) || subtle.ConstantTimeCompare(provided, o.token) != 1 {
			return writeErrorEnvelope(c, fiber.StatusUnauthorized, "운영자 인증에 실패했습니다. 운영자 토큰을 확인해 주세요.", nil)
		}
		c.Locals(operatorPrincipalKey, operatorPrincipal)
		return c.Next()
	}
	cookieValue := strings.TrimSpace(c.Cookies(operatorSessionCookieName))
	if cookieValue == "" {
		return writeErrorEnvelope(c, fiber.StatusUnauthorized, "운영자 인증이 필요합니다. 운영자 토큰을 입력해 주세요.", nil)
	}
	if err := verifyOperatorSameOriginCSRF(c); err != nil {
		return nil
	}
	if _, ok := o.verifySessionToken(cookieValue); !ok {
		return writeErrorEnvelope(c, fiber.StatusUnauthorized, "운영자 세션이 만료되었거나 유효하지 않습니다. 운영자 세션을 다시 시작해 주세요.", nil)
	}
	c.Locals(operatorPrincipalKey, operatorPrincipal)
	return c.Next()
}

type operatorSessionRequest struct {
	Password string `json:"password"`
}

// registerOperatorSessionRoutes is mounted from RegisterSystem under
// /api/system. Keeping it out of registerGatewayRoutes preserves the fixed
// top-level gateway handler inventory.
func registerOperatorSessionRoutes(g fiber.Router, d *Deps) {
	g.Get("/ops-session", getOperatorSession(d))
	g.Post("/ops-session", postOperatorSession(d))
}

func operatorSessionUnavailable(c *fiber.Ctx) error {
	return writeErrorEnvelope(c, fiber.StatusServiceUnavailable, "운영자 세션을 사용할 수 없습니다. 운영자 토큰 파일 설정을 확인해 주세요.", nil)
}

func getOperatorSession(d *Deps) fiber.Handler {
	return func(c *fiber.Ctx) error {
		c.Set(fiber.HeaderCacheControl, "no-store")
		if d == nil || d.Operator == nil || !d.Operator.Available() {
			return operatorSessionUnavailable(c)
		}
		// GET is read-only, so X-MTD-CSRF is optional; cross-origin reads are
		// still rejected before touching the session cookie.
		if !verifyOperatorSameOrigin(c) {
			return writeErrorEnvelope(c, fiber.StatusForbidden, operatorForbiddenCSRFMessage, nil)
		}
		mode := d.Operator.sessionMode()
		payload := fiber.Map{"authenticated": false, "mode": mode}
		if cookieValue := strings.TrimSpace(c.Cookies(operatorSessionCookieName)); cookieValue != "" {
			if expiresAt, ok := d.Operator.verifySessionToken(cookieValue); ok {
				payload["authenticated"] = true
				payload["expires_at"] = expiresAt.Format(time.RFC3339)
			}
		}
		return c.JSON(payload)
	}
}

func postOperatorSession(d *Deps) fiber.Handler {
	return func(c *fiber.Ctx) error {
		c.Set(fiber.HeaderCacheControl, "no-store")
		if d == nil || d.Operator == nil || !d.Operator.Available() {
			return operatorSessionUnavailable(c)
		}
		if err := verifyOperatorSameOriginCSRF(c); err != nil {
			return nil
		}
		mode := d.Operator.sessionMode()
		if mode == operatorSessionModePasswordRequired {
			if allowed, retryAfter := d.Operator.allowSessionLogin(c.IP()); !allowed {
				c.Set(fiber.HeaderRetryAfter, strconv.Itoa(ratelimit.RetryAfterSeconds(retryAfter)))
				return writeErrorEnvelope(c, fiber.StatusTooManyRequests, "로그인 시도가 너무 많습니다. 잠시 후 다시 시도해 주세요.", nil)
			}
			expected := strings.TrimSpace(d.Operator.adminPasswordValue())
			var body operatorSessionRequest
			if strictJSON(c.Body(), &body) != nil {
				return writeErrorEnvelope(c, fiber.StatusUnauthorized, "관리 비밀번호가 올바르지 않습니다.", nil)
			}
			provided := body.Password
			if len(provided) != len(expected) || subtle.ConstantTimeCompare([]byte(provided), []byte(expected)) != 1 {
				return writeErrorEnvelope(c, fiber.StatusUnauthorized, "관리 비밀번호가 올바르지 않습니다.", nil)
			}
		}
		token, expiresAt, err := d.Operator.issueSessionToken()
		if err != nil {
			return writeErrorEnvelope(c, fiber.StatusServiceUnavailable, "운영자 세션을 만들 수 없습니다.", nil)
		}
		c.Cookie(&fiber.Cookie{
			Name:     operatorSessionCookieName,
			Value:    token,
			Path:     "/api",
			Expires:  expiresAt,
			MaxAge:   int(operatorSessionTTL.Seconds()),
			HTTPOnly: true,
			SameSite: fiber.CookieSameSiteStrictMode,
			Secure:   operatorRequestSecure(c),
		})
		c.Set(fiber.HeaderCacheControl, "no-store")
		return c.JSON(fiber.Map{
			"authenticated": true,
			"mode":          mode,
			"expires_at":    expiresAt.Format(time.RFC3339),
		})
	}
}

func (o *OperatorControl) IssueChallenge(principal string, binding OperatorBinding) (OperatorChallenge, error) {
	if !o.Available() || principal != operatorPrincipal {
		return OperatorChallenge{}, errOperatorUnavailable
	}
	normalized, err := binding.normalized()
	if err != nil {
		return OperatorChallenge{}, err
	}
	id, err := randid.Hex(32)
	if err != nil {
		return OperatorChallenge{}, fmt.Errorf("generate operator challenge: %w", err)
	}
	now := o.now().UTC()
	expiresAt := now.Add(operatorChallengeTTL)
	o.mu.Lock()
	defer o.mu.Unlock()
	for challengeID, challenge := range o.challenges {
		if challenge.Consumed || !challenge.ExpiresAt.After(now) {
			delete(o.challenges, challengeID)
		}
	}
	o.challenges[id] = operatorChallenge{
		Fingerprint: normalized.fingerprint(principal),
		ExpiresAt:   expiresAt,
	}
	return OperatorChallenge{ID: id, ExpiresAt: expiresAt.Format(time.RFC3339Nano), TTL: int(operatorChallengeTTL.Seconds())}, nil
}

// ConsumeChallenge performs the compare-and-mark under one mutex so two
// concurrent mutation requests cannot both pass the same challenge.
func (o *OperatorControl) ConsumeChallenge(principal string, binding OperatorBinding, challengeID string) error {
	if !o.Available() || principal != operatorPrincipal {
		return errOperatorUnavailable
	}
	normalized, err := binding.normalized()
	if err != nil {
		return err
	}
	challengeID = strings.TrimSpace(challengeID)
	o.mu.Lock()
	defer o.mu.Unlock()
	challenge, ok := o.challenges[challengeID]
	if !ok {
		return errChallengeInvalid
	}
	if challenge.Consumed {
		return errChallengeConsumed
	}
	if !challenge.ExpiresAt.After(o.now().UTC()) {
		challenge.Consumed = true
		o.challenges[challengeID] = challenge
		return errChallengeExpired
	}
	if subtle.ConstantTimeCompare([]byte(challenge.Fingerprint), []byte(normalized.fingerprint(principal))) != 1 {
		return errChallengeInvalid
	}
	challenge.Consumed = true
	o.challenges[challengeID] = challenge
	return nil
}

func operatorRateLimit(operationClass string) int {
	if operationClass == "credential_validation" {
		return 10
	}
	return 6
}

func (o *OperatorControl) AllowOperation(principal, operationClass string) (time.Duration, error) {
	if !o.Available() || principal != operatorPrincipal {
		return 0, errOperatorUnavailable
	}
	if !validOperatorOperationClass(operationClass) {
		return 0, errors.New("unsupported operator operation class")
	}
	now := o.now().UTC()
	key := principal + "\x00" + operationClass
	o.mu.Lock()
	defer o.mu.Unlock()
	bucket := o.rate[key]
	if bucket.StartedAt.IsZero() || !bucket.StartedAt.Add(operatorRateWindow).After(now) {
		bucket = operatorRateBucket{StartedAt: now}
	}
	if bucket.Count >= operatorRateLimit(operationClass) {
		retryAfter := bucket.StartedAt.Add(operatorRateWindow).Sub(now)
		if retryAfter < time.Second {
			retryAfter = time.Second
		}
		return retryAfter, errOperationRateLimited
	}
	bucket.Count++
	o.rate[key] = bucket
	return 0, nil
}

func digestString(value string) string {
	return hashutil.SHA256String(value)
}

func operatorLedgerKey(binding OperatorBinding) (string, error) {
	normalized, err := binding.normalized()
	if err != nil {
		return "", err
	}
	kind, reference := normalized.Scope.kindAndRef()
	return strings.Join([]string{
		operatorPrincipal,
		normalized.OperationClass,
		kind,
		reference,
		digestString(normalized.IdempotencyKey),
	}, "\x00"), nil
}

func ledgerKeyFromEvent(event OperatorLedgerEvent) string {
	return strings.Join([]string{
		event.AuthenticatedPrincipal,
		event.OperationClass,
		event.ScopeKind,
		event.SanitizedScopeRef,
		event.IdempotencyKeyDigest,
	}, "\x00")
}

func (o *OperatorControl) restoreLedger() error {
	if o == nil || strings.TrimSpace(o.dataRoot) == "" {
		return errors.New("operator ledger root is unavailable")
	}
	paths, err := filepath.Glob(filepath.Join(o.dataRoot, "audit", "operator-ledger-*.jsonl"))
	if err != nil {
		return err
	}
	for _, path := range paths {
		info, err := os.Lstat(path)
		if err != nil {
			return err
		}
		if fsutil.RejectSymlink(path) != nil || !info.Mode().IsRegular() {
			return errors.New("operator ledger must be a regular non-symlink file")
		}
		file, err := os.Open(path)
		if err != nil {
			return err
		}
		scanner := bufio.NewScanner(file)
		scanner.Buffer(make([]byte, 4096), 256*1024)
		for scanner.Scan() {
			var event OperatorLedgerEvent
			if err := json.Unmarshal(scanner.Bytes(), &event); err != nil {
				_ = file.Close()
				return errors.New("operator ledger contains an invalid event")
			}
			if event.AuthenticatedPrincipal != operatorPrincipal ||
				(event.Phase != "intent" && event.Phase != "result") {
				_ = file.Close()
				return errors.New("operator ledger contains an invalid identity or phase")
			}
			o.idempotency[ledgerKeyFromEvent(event)] = operatorIdempotencyRecord{
				RequestID: event.RequestID, Phase: event.Phase, ResultClass: event.ResultClass,
			}
		}
		if err := scanner.Err(); err != nil {
			_ = file.Close()
			return err
		}
		if err := file.Close(); err != nil {
			return err
		}
	}
	return nil
}

func (o *OperatorControl) ledgerEvent(
	principal string,
	binding OperatorBinding,
	challengeID string,
	requestID string,
	phase string,
	resultClass string,
) (time.Time, OperatorLedgerEvent, error) {
	if principal != operatorPrincipal {
		return time.Time{}, OperatorLedgerEvent{}, errors.New("operator ledger principal is not authenticated")
	}
	normalized, err := binding.normalized()
	if err != nil {
		return time.Time{}, OperatorLedgerEvent{}, err
	}
	requestID = strings.TrimSpace(requestID)
	if len(requestID) < 8 || len(requestID) > 128 || !operatorSafePart.MatchString(requestID) {
		return time.Time{}, OperatorLedgerEvent{}, errors.New("invalid operator request id")
	}
	if phase != "intent" && phase != "result" {
		return time.Time{}, OperatorLedgerEvent{}, errors.New("invalid operator ledger phase")
	}
	if resultClass == "" || len(resultClass) > 64 || !operatorSafePart.MatchString(resultClass) {
		return time.Time{}, OperatorLedgerEvent{}, errors.New("invalid operator ledger result class")
	}
	kind, reference := normalized.Scope.kindAndRef()
	now := o.now().UTC()
	return now, OperatorLedgerEvent{
		Timestamp:              now.Format(time.RFC3339Nano),
		AuthenticatedPrincipal: principal,
		OperationClass:         normalized.OperationClass,
		ScopeKind:              kind,
		SanitizedScopeRef:      reference,
		IdempotencyKeyDigest:   digestString(normalized.IdempotencyKey),
		ChallengeIDDigest:      digestString(strings.TrimSpace(challengeID)),
		RequestID:              requestID,
		Phase:                  phase,
		ResultClass:            resultClass,
	}, nil
}

// BeginLedgerIntent checks durable idempotency and fsyncs a new intent while
// holding the ledger mutex. Two separately challenged concurrent requests with
// one idempotency key therefore cannot both cross the upstream send boundary.
func (o *OperatorControl) BeginLedgerIntent(
	principal string,
	binding OperatorBinding,
	challengeID string,
	requestID string,
) (*OperatorIdempotencyReplay, error) {
	key, err := operatorLedgerKey(binding)
	if err != nil {
		return nil, err
	}
	now, event, err := o.ledgerEvent(principal, binding, challengeID, requestID, "intent", "pending")
	if err != nil {
		return nil, err
	}
	o.ledgerMu.Lock()
	defer o.ledgerMu.Unlock()
	if o.ledgerErr != nil {
		return nil, o.ledgerErr
	}
	if existing, ok := o.idempotency[key]; ok {
		return &OperatorIdempotencyReplay{
			RequestID: existing.RequestID, Phase: existing.Phase, ResultClass: existing.ResultClass,
		}, nil
	}
	if err := o.appendLedgerUnlocked(now, event); err != nil {
		return nil, err
	}
	o.idempotency[key] = operatorIdempotencyRecord{RequestID: requestID, Phase: "intent", ResultClass: "pending"}
	return nil, nil
}

func (o *OperatorControl) RecordLedgerResult(
	principal string,
	binding OperatorBinding,
	challengeID string,
	requestID string,
	resultClass string,
) error {
	key, err := operatorLedgerKey(binding)
	if err != nil {
		return err
	}
	now, event, err := o.ledgerEvent(principal, binding, challengeID, requestID, "result", resultClass)
	if err != nil {
		return err
	}
	o.ledgerMu.Lock()
	defer o.ledgerMu.Unlock()
	if o.ledgerErr != nil {
		return o.ledgerErr
	}
	existing, ok := o.idempotency[key]
	// Collector latch retries may confirm success after an upstream failure.
	// Other operations retain their one-result contract.
	collectorRecovery := oneOf(binding.OperationClass, "ingestion_collectors_drain", "ingestion_collectors_resume") &&
		existing.Phase == "result" && existing.ResultClass == "upstream_failure" && resultClass == "success"
	if !ok || existing.RequestID != requestID || (existing.Phase != "intent" && !collectorRecovery) {
		return errors.New("operator result has no matching durable intent")
	}
	if err := o.appendLedgerUnlocked(now, event); err != nil {
		return err
	}
	o.idempotency[key] = operatorIdempotencyRecord{RequestID: requestID, Phase: "result", ResultClass: resultClass}
	return nil
}

func (o *OperatorControl) appendLedgerUnlocked(now time.Time, event OperatorLedgerEvent) error {
	if o == nil || strings.TrimSpace(o.dataRoot) == "" {
		return errors.New("operator ledger root is unavailable")
	}
	if o.ledgerErr != nil {
		return o.ledgerErr
	}
	body, err := json.Marshal(event)
	if err != nil {
		return err
	}
	body = append(body, '\n')
	path := filepath.Join(o.dataRoot, "audit", "operator-ledger-"+now.Format("200601")+".jsonl")
	directory := filepath.Dir(path)

	if err := mkdirPrivateWithoutSymlinks(o.dataRoot, directory); err != nil {
		return err
	}
	if err := fsutil.RejectSymlink(path); errors.Is(err, fsutil.ErrSymlink) {
		return errors.New("operator ledger must not be a symlink")
	} else if err != nil {
		return err
	}
	if info, err := os.Lstat(path); err == nil && !info.Mode().IsRegular() {
		return errors.New("operator ledger must be a regular file")
	} else if err != nil && !errors.Is(err, os.ErrNotExist) {
		return err
	}
	file, err := os.OpenFile(path, os.O_CREATE|os.O_APPEND|os.O_WRONLY, 0o640)
	if err != nil {
		return err
	}
	if err := file.Chmod(0o640); err != nil {
		_ = file.Close()
		return err
	}
	written, err := file.Write(body)
	if err != nil {
		_ = file.Close()
		return err
	}
	if written != len(body) {
		_ = file.Close()
		return io.ErrShortWrite
	}
	if err := file.Sync(); err != nil {
		_ = file.Close()
		return err
	}
	if err := file.Close(); err != nil {
		return err
	}
	return nil
}

func mkdirPrivateWithoutSymlinks(root, target string) error {
	return fsutil.EnsurePathNoSymlinks(root, target, 0o750)
}
