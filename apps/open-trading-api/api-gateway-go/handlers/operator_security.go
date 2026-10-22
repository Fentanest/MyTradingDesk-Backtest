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
	"crypto/rand"
	"crypto/sha256"
	"crypto/subtle"
	"encoding/hex"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"os"
	"path/filepath"
	"regexp"
	"strings"
	"sync"
	"time"

	"github.com/gofiber/fiber/v2"
)

const (
	operatorPrincipal     = "operator"
	operatorPrincipalKey  = "system.operator.principal"
	operatorChallengeTTL  = 60 * time.Second
	operatorRateWindow    = time.Minute
	operatorTokenMinBytes = 32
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
	if operationClass == "n18_supervised_order" && scope.RequestID == "" {
		return OperatorBinding{}, errors.New("supervised order requires prepared request_id")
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
	if collectionTargetOperationClass(value) {
		return true
	}
	switch value {
	case "ingestion_collectors_drain", "ingestion_collectors_resume", "symbols_collect_kr", "symbols_collect_us":
		return true
	case "ingestion_period_reset_inspect", "ingestion_period_reset_apply", "ingestion_period_reset_acknowledge", "ingestion_period_reset_confirm_release", "ingestion_period_reset_cleanup", "ingestion_reimport_acknowledge", "ingestion_reimport_inspect", "ingestion_reimport_apply", "n18_supervised_order", "credential_validation", "ingestion_start", "ingestion_pause", "ingestion_resume", "ingestion_restart", "ingestion_coordinate_retry", "portfolio_snapshot_capture", "pricing_settings_update":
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

	mu          sync.Mutex
	challenges  map[string]operatorChallenge
	rate        map[string]operatorRateBucket
	ledgerMu    sync.Mutex
	idempotency map[string]operatorIdempotencyRecord
	ledgerErr   error
}

// NewOperatorControl performs the one and only credential read. Any missing,
// empty, or short token is represented as an unavailable optional feature.
func NewOperatorControl(tokenFile, dataRoot string) *OperatorControl {
	control := &OperatorControl{
		dataRoot:    strings.TrimSpace(dataRoot),
		now:         time.Now,
		challenges:  make(map[string]operatorChallenge),
		rate:        make(map[string]operatorRateBucket),
		idempotency: make(map[string]operatorIdempotencyRecord),
	}
	value, err := os.ReadFile(strings.TrimSpace(tokenFile))
	value = bytes.TrimSpace(value)
	if err == nil && len(value) >= operatorTokenMinBytes {
		control.token = append([]byte(nil), value...)
	}
	control.ledgerErr = control.restoreLedger()
	return control
}

func (o *OperatorControl) Available() bool {
	return o != nil && len(o.token) >= operatorTokenMinBytes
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
func (o *OperatorControl) RequireOperator(c *fiber.Ctx) error {
	if !o.Available() {
		return writeErrorEnvelope(c, fiber.StatusServiceUnavailable, errOperatorUnavailable.Error(), nil)
	}
	header := strings.TrimSpace(c.Get(fiber.HeaderAuthorization))
	const prefix = "Bearer "
	if !strings.HasPrefix(header, prefix) {
		return writeErrorEnvelope(c, fiber.StatusUnauthorized, "operator authentication required", nil)
	}
	provided := []byte(strings.TrimSpace(strings.TrimPrefix(header, prefix)))
	if len(provided) != len(o.token) || subtle.ConstantTimeCompare(provided, o.token) != 1 {
		return writeErrorEnvelope(c, fiber.StatusUnauthorized, "operator authentication failed", nil)
	}
	c.Locals(operatorPrincipalKey, operatorPrincipal)
	return c.Next()
}

func (o *OperatorControl) IssueChallenge(principal string, binding OperatorBinding) (OperatorChallenge, error) {
	if !o.Available() || principal != operatorPrincipal {
		return OperatorChallenge{}, errOperatorUnavailable
	}
	normalized, err := binding.normalized()
	if err != nil {
		return OperatorChallenge{}, err
	}
	idBytes := make([]byte, 32)
	if _, err := rand.Read(idBytes); err != nil {
		return OperatorChallenge{}, fmt.Errorf("generate operator challenge: %w", err)
	}
	id := hex.EncodeToString(idBytes)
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
	digest := sha256.Sum256([]byte(value))
	return hex.EncodeToString(digest[:])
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
		if info.Mode()&os.ModeSymlink != 0 || !info.Mode().IsRegular() {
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

func (o *OperatorControl) RecordLedger(
	principal string,
	binding OperatorBinding,
	challengeID string,
	requestID string,
	phase string,
	resultClass string,
) error {
	now, event, err := o.ledgerEvent(principal, binding, challengeID, requestID, phase, resultClass)
	if err != nil {
		return err
	}
	return o.appendLedger(now, event)
}

func (o *OperatorControl) appendLedger(now time.Time, event OperatorLedgerEvent) error {
	o.ledgerMu.Lock()
	defer o.ledgerMu.Unlock()
	return o.appendLedgerUnlocked(now, event)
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
	if info, err := os.Lstat(path); err == nil {
		if info.Mode()&os.ModeSymlink != 0 {
			return errors.New("operator ledger must not be a symlink")
		}
		if !info.Mode().IsRegular() {
			return errors.New("operator ledger must be a regular file")
		}
	} else if !errors.Is(err, os.ErrNotExist) {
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
	root = filepath.Clean(root)
	target = filepath.Clean(target)
	relative, err := filepath.Rel(root, target)
	if err != nil || relative == ".." || strings.HasPrefix(relative, ".."+string(os.PathSeparator)) {
		return errors.New("operator ledger escaped its private root")
	}
	if info, err := os.Lstat(root); err == nil && info.Mode()&os.ModeSymlink != 0 {
		return errors.New("operator ledger root must not be a symlink")
	}
	current := root
	if err := os.MkdirAll(root, 0o750); err != nil {
		return err
	}
	if err := os.Chmod(root, 0o750); err != nil {
		return err
	}
	for _, part := range strings.Split(relative, string(os.PathSeparator)) {
		if part == "" || part == "." {
			continue
		}
		current = filepath.Join(current, part)
		if info, err := os.Lstat(current); err == nil {
			if info.Mode()&os.ModeSymlink != 0 || !info.IsDir() {
				return errors.New("operator ledger directory must not contain symlinks")
			}
		} else if errors.Is(err, os.ErrNotExist) {
			if err := os.Mkdir(current, 0o750); err != nil {
				return err
			}
		} else {
			return err
		}
		if err := os.Chmod(current, 0o750); err != nil {
			return err
		}
	}
	return nil
}
