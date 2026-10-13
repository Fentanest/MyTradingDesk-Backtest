// LS egress contracts are an exact TR-to-path firewall. Track G2 adds t2541

// only because the official contract proves commodity-futures investor flow;
// wildcard future/option paths and inferred investor TRs remain rejected.
// Phase-3 also records token and business outcomes here, the sole LS REST send
// owner; gateway-side inference and raw URL/error recording remain rejected.
// N14-D keeps confirmed background W/M/Y sends inside signed ET weekend bounds;
// the final check occurs after permit wait and immediately before client.Do.
package main

import (
	"bytes"
	"context"
	"crypto/hmac"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"log"
	"net/http"
	"net/url"
	"os"
	"strings"
	"sync"
	"time"
)

type trContract struct {
	Path   string
	Order  bool
	Policy keyPolicy
}

func officialTRContracts() map[string]trContract {
	paths := map[string]string{
		"t2111": "/futureoption/market-data", "t2112": "/futureoption/market-data", "t2424": "/futureoption/market-data", "t8434": "/futureoption/market-data", "t9943": "/futureoption/market-data",
		"t1405": "/stock/market-data", "t1752": "/stock/exchange", "t1101": "/stock/market-data", "t1102": "/stock/market-data", "t3320": "/stock/investinfo", "t3518": "/stock/investinfo", "t3521": "/stock/investinfo",
		"t1665": "/stock/chart", "t8412": "/stock/chart", "t8451": "/stock/chart", "t8452": "/stock/chart", "g3101": "/overseas-stock/market-data", "g3104": "/overseas-stock/market-data", "g3106": "/overseas-stock/market-data", "g3190": "/overseas-stock/market-data",
		"t9945": "/stock/etc", "t1926": "/stock/etc", "t1927": "/stock/etc", "t1941": "/stock/etc", "t8430": "/stock/etc", "t8436": "/stock/etc",
		"t1901": "/stock/market-data", "t1904": "/stock/market-data", "t1950": "/stock/market-data", "t1971": "/stock/market-data",
		"CSPAQ12200": "/stock/accno", "t0424": "/stock/accno", "t0425": "/stock/accno", "CSPAT00601": "/stock/order", "CSPAT00701": "/stock/order", "CSPAT00801": "/stock/order",
		"t1702": "/stock/frgr-itt", "t1602": "/stock/investor", "t1514": "/indtp/market-data", "t8424": "/indtp/market-data", "t1511": "/indtp/market-data",
		"t2541":      "/futureoption/investor",
		"COSAT00301": "/overseas-stock/order", "COSAT00311": "/overseas-stock/order", "t8409": "/indtp/chart", "t8429": "/indtp/chart",
		"o3101": "/overseas-futureoption/market-data", "o3105": "/overseas-futureoption/market-data", "o3106": "/overseas-futureoption/market-data",
		"COSAQ00102": "/overseas-stock/accno", "COSOQ00201": "/overseas-stock/accno", "COSOQ02701": "/overseas-stock/accno", "g3203": "/overseas-stock/chart", "g3204": "/overseas-stock/chart",
		"t2216": "/futureoption/chart", "t8461": "/futureoption/chart", "t8464": "/futureoption/chart", "t8465": "/futureoption/chart", "t8466": "/futureoption/chart",
		"o3103": "/overseas-futureoption/chart", "o3108": "/overseas-futureoption/chart", "o3117": "/overseas-futureoption/chart", "o3139": "/overseas-futureoption/chart",
	}
	orders := map[string]bool{"CSPAT00601": true, "CSPAT00701": true, "CSPAT00801": true, "COSAT00301": true, "COSAT00311": true}
	out := make(map[string]trContract, len(paths))
	for tr, path := range paths {
		out[tr] = trContract{Path: path, Order: orders[tr], Policy: policyForTR(tr)}
	}
	return out
}

type ExecuteRequest struct {
	ConfirmedUSEquityPeriod bool             `json:"confirmed_us_equity_period,omitempty"`
	RequestID               string           `json:"request_id"`
	Caller                  string           `json:"caller"`
	TR                      string           `json:"tr"`
	Lane                    string           `json:"lane"`
	LogicalWorkID           string           `json:"logical_work_id,omitempty"`
	Cursor                  string           `json:"cursor,omitempty"`
	Profile                 string           `json:"profile,omitempty"`
	Continuation            string           `json:"continuation_key,omitempty"`
	Continue                bool             `json:"continuation,omitempty"`
	ExecutionWindow         *ExecutionWindow `json:"execution_window,omitempty"`
	MaxPhysicalAttempts     int              `json:"max_physical_attempts,omitempty"`
	Body                    json.RawMessage  `json:"body"`
}

type ExecutionWindow struct {
	StartUTC int64 `json:"start_utc"`
	EndUTC   int64 `json:"end_utc"`
}

type ExecuteResponse struct {
	KeyID                  string            `json:"key_id,omitempty"`
	AllEligibleUnavailable bool              `json:"all_eligible_unavailable"`
	RequestID              string            `json:"request_id"`
	TR                     string            `json:"tr"`
	Status                 int               `json:"status"`
	Headers                map[string]string `json:"headers"`
	Payload                json.RawMessage   `json:"payload,omitempty"`
	SentAt                 string            `json:"sent_at,omitempty"`
	Result                 string            `json:"result"`
	Retryable              bool              `json:"retryable"`
	OutcomeUnknown         bool              `json:"outcome_unknown"`
	QueueWaitMS            int64             `json:"queue_wait_ms"`
	BrokerWaitMS           int64             `json:"broker_wait_ms"`
	Attempts               int               `json:"attempts"`
	Error                  string            `json:"error,omitempty"`
}

type tokenEntry struct {
	generation uint64
	keyID      string
	value      string
	expires    time.Time
}

type Egress struct {
	pool        *credentialPool
	coordinator *Coordinator
	baseURL     string
	appKey      string
	appSecret   string
	// wsKeys retain the numbered collection credential slots.
	wsKeys       []lsWSKey
	http         *http.Client
	contracts    map[string]trContract
	authSecrets  map[string][]byte
	authRequired bool
	mu           sync.Mutex
	tokens       map[string]tokenEntry
	tokenPending map[string]chan struct{}
	completed    map[string]dedupeEntry
	inflight     map[string]chan struct{}
	firewall     *firewallStateGate
	credentials  *credentialRecorder
	now          func() time.Time
}

type nonSecretAppIdentity struct {
	Present      bool   `json:"present"`
	Length       int    `json:"length"`
	SHA256Prefix string `json:"sha256_prefix,omitempty"`
}

// CredentialIdentity is safe to expose to the scheduled diagnostic: it proves
// which configured app key the sole credential owner has without returning any
// credential bytes. Account identity stays with the Gateway account owner.
func (e *Egress) CredentialIdentity() map[string]any {
	appKey := strings.TrimSpace(e.appKey)
	identity := nonSecretAppIdentity{Present: appKey != "", Length: len(appKey)}
	if appKey != "" {
		digest := sha256.Sum256([]byte(appKey))
		identity.SHA256Prefix = hex.EncodeToString(digest[:])[:16]
	}
	return map[string]any{"app_key": identity}
}

type dedupeEntry struct {
	fingerprint      [32]byte
	fingerprintKnown bool
	response         ExecuteResponse
}

var requiredCallerAuthPrincipals = []string{"api-gateway", "core-engine", "ingestion"}

func loadCallerAuthSecrets(spec string) (map[string][]byte, error) {
	secrets := map[string][]byte{}
	for _, item := range strings.Split(spec, ",") {
		parts := strings.SplitN(strings.TrimSpace(item), "=", 2)
		if len(parts) != 2 || strings.TrimSpace(parts[0]) == "" || strings.TrimSpace(parts[1]) == "" {
			return nil, fmt.Errorf("invalid LS caller auth entry %q", item)
		}
		principal := strings.TrimSpace(parts[0])
		if _, exists := secrets[principal]; exists {
			return nil, fmt.Errorf("duplicate LS caller auth principal %q", principal)
		}
		value, err := os.ReadFile(strings.TrimSpace(parts[1]))
		if err != nil {
			return nil, fmt.Errorf("read LS caller auth principal %s: %w", principal, err)
		}
		value = bytes.TrimSpace(value)
		if len(value) < 32 {
			return nil, fmt.Errorf("LS caller auth principal %s has a short secret", principal)
		}
		secrets[principal] = value
	}
	if len(secrets) == 0 {
		return nil, errors.New("LS caller auth map is empty")
	}
	for _, required := range requiredCallerAuthPrincipals {
		if _, ok := secrets[required]; !ok {
			return nil, fmt.Errorf("LS caller auth map is missing %s", required)
		}
	}
	return secrets, nil
}

func authPrincipalForCaller(caller string) (string, bool) {
	switch strings.TrimSpace(caller) {
	case "api-gateway", "core-engine", "ingestion":
		return strings.TrimSpace(caller), true
	case "repair-f4", "repair-w2", "ls-socket-probe", "ls-investor-trkey-verify":
		return "repair-operator", true
	default:
		return "", false
	}
}

func newEgressTransport(coordinator *Coordinator, dataRoot string) (*Egress, error) {
	authRequired := strings.ToLower(strings.TrimSpace(os.Getenv("LS_COORDINATOR_AUTH_REQUIRED"))) != "false"
	secrets := map[string][]byte{}
	if authRequired {
		var err error
		secrets, err = loadCallerAuthSecrets(strings.TrimSpace(os.Getenv("LS_COORDINATOR_AUTH_KEYS")))
		if err != nil {
			return nil, fmt.Errorf("LS coordinator caller auth: %w", err)
		}
	}
	egress := &Egress{
		coordinator: coordinator,
		baseURL:     strings.TrimRight(envDefault("LS_PROD_URL", "https://openapi.ls-sec.co.kr:8080"), "/"),
		appKey:      strings.TrimSpace(os.Getenv("LS_PROD_APP")), appSecret: strings.TrimSpace(os.Getenv("LS_PROD_SEC")),
		wsKeys: loadLSWSKeys(os.Getenv),
		http:   &http.Client{Timeout: 25 * time.Second}, contracts: officialTRContracts(),
		authSecrets: secrets, authRequired: authRequired, tokens: map[string]tokenEntry{}, tokenPending: map[string]chan struct{}{},
		completed: map[string]dedupeEntry{}, inflight: map[string]chan struct{}{},
		firewall:    newFirewallStateGate(),
		credentials: newCredentialRecorder(dataRoot),
		now:         time.Now,
	}
	if root := strings.TrimSpace(os.Getenv("LS_COORDINATOR_CREDENTIALS_DIR")); root != "" {
		keys, err := loadCollectionCredentialFiles(root)
		if err != nil {
			return nil, err
		}
		egress.appKey, egress.appSecret, egress.wsKeys = "", "", keys
		for _, key := range keys {
			if key.Index == 1 {
				egress.appKey, egress.appSecret = key.App, key.Sec
			}
		}
	}
	egress.pool = newCredentialPool(egress.appKey, egress.appSecret, egress.wsKeys)
	coordinator.setPool(egress.pool)
	return egress, nil
}

func (e *Egress) observeCredential(operationClass, resultClass string) {
	if e == nil || e.credentials == nil {
		return
	}
	if err := e.credentials.Record(operationClass, resultClass); err != nil {
		log.Printf("LS credential observation recorder failed: %v", err)
	}
}

func (e *Egress) CredentialStatus() map[string]any {
	status := credentialObservationStatus{}
	if e != nil && e.credentials != nil {
		status = e.credentials.Snapshot()
	}
	return map[string]any{
		"credentials": []map[string]any{{
			"id": "ls:prod", "owner": "ls-coordinator", "credential_kind": "api_key",
			"configured": e != nil && e.appKey != "" && e.appSecret != "", "masked": "configured",
			"last_operation_class": status.LastOperationClass, "last_result_class": status.LastResultClass,
			"last_observed_at": status.LastObservedAt, "last_success_at": status.LastSuccessAt,
			"last_failure_at": status.LastFailureAt,
		}},
	}
}

func envDefault(key, fallback string) string {
	if value := strings.TrimSpace(os.Getenv(key)); value != "" {
		return value
	}
	return fallback
}

func (e *Egress) Ready() error {
	return e.readyWithFirewall(e.firewall.Ready)
}

func (e *Egress) readyWithFirewall(check func() error) error {
	if err := e.coordinator.Ready(); err != nil {
		return err
	}
	if err := check(); err != nil {
		return err
	}

	if e.authRequired {
		for _, principal := range requiredCallerAuthPrincipals {
			if len(e.authSecrets[principal]) < 32 {
				return errors.New("auth secret unavailable")
			}
		}
	}
	if len(e.pool.keys) == 0 {
		return errCredentialUnavailable
	}
	return nil
}

func (e *Egress) Authenticate(body []byte, signature, caller string) bool {
	if !e.authRequired {
		return true
	}
	principal, ok := authPrincipalForCaller(caller)
	if !ok {
		return false
	}
	secret, ok := e.authSecrets[principal]
	if !ok {
		return false
	}
	provided, err := hex.DecodeString(strings.TrimSpace(signature))
	if err != nil {
		return false
	}
	mac := hmac.New(sha256.New, secret)
	_, _ = mac.Write(body)
	return hmac.Equal(mac.Sum(nil), provided)
}

func validateExecuteRequest(req ExecuteRequest, contract trContract) error {
	if req.Profile != "" && req.Profile != "prod" {
		return errors.New("LS coordinator supports only the configured prod profile")
	}
	if strings.TrimSpace(req.RequestID) == "" || strings.TrimSpace(req.Caller) == "" || strings.TrimSpace(req.LogicalWorkID) == "" {
		return errors.New("request_id, caller and logical_work_id are required")
	}
	if len(req.RequestID) > 256 || len(req.Caller) > 64 || len(req.TR) > 64 || len(req.Lane) > 64 || len(req.Profile) > 64 {
		return errors.New("request identity fields exceed their bounded transport contract")
	}
	if len(req.LogicalWorkID) > 512 || len(req.Cursor) > 512 || len(req.Continuation) > 4096 {
		return errors.New("request work or continuation fields exceed their bounded transport contract")
	}
	if len(req.Body) == 0 || len(req.Body) > 1<<20 {
		return errors.New("body must be a JSON object no larger than 1MiB")
	}
	var object map[string]json.RawMessage
	if err := json.Unmarshal(req.Body, &object); err != nil || len(object) != 1 {
		return errors.New("body must contain exactly one TR input block")
	}
	for key := range object {
		if !strings.HasPrefix(key, req.TR+"InBlock") {
			return fmt.Errorf("body block %q does not belong to TR %s", key, req.TR)
		}
	}
	lane, err := parseLane(req.Lane)
	if err != nil {
		return err
	}
	if contract.Order && lane != LaneExecution {
		return errors.New("order TR requires execution/account-critical lane")
	}
	upperTR := strings.ToUpper(req.TR)
	if !contract.Order && lane == LaneExecution && !strings.Contains(upperTR, "AQ") && !strings.Contains(upperTR, "OQ") && req.TR != "t0424" && req.TR != "t0425" {
		return errors.New("market-data TR cannot claim execution lane")
	}
	if requiresWeekendWindow(req, lane) && req.ExecutionWindow == nil {
		return errors.New("confirmed W/M/Y transport requires execution_window")
	}
	if req.ExecutionWindow != nil {
		if err := validateWeekendWindowShape(*req.ExecutionWindow); err != nil {
			return err
		}
	}
	return authorizeCaller(req.Caller, req.TR, lane, contract.Order)
}

func requiresWeekendWindow(req ExecuteRequest, lane Lane) bool {
	if lane != LaneBackground {
		return false
	}
	var object map[string]map[string]any
	if json.Unmarshal(req.Body, &object) != nil {
		return false
	}
	field := ""
	switch req.TR {
	case "t8451":
		// CAL-0h: only the separate domestic KRX/NXT equity series leave
		// N14-D. Unified, missing and unknown venue codes keep the old gate.
		venue, _ := object["t8451InBlock"]["exchgubun"].(string)
		field, _ = object["t8451InBlock"]["gubun"].(string)
		return (field == "3" || field == "4" || field == "5") && venue != "K" && venue != "N"
	case "g3204":
		block := object["g3204InBlock"]
		field, _ = block["gubun"].(string)
		venue, _ := block["exchcd"].(string)
		symbol, _ := block["symbol"].(string)
		key, _ := block["keysymbol"].(string)
		// CAL-0i: exact US equity query axes; indices and other TRs retain admission.
		equity := req.ConfirmedUSEquityPeriod && req.Caller == "core-engine" && (venue == "81" || venue == "82") && symbol != "" && key == venue+symbol
		for _, ch := range symbol {
			equity = equity && ((ch >= 'A' && ch <= 'Z') || (ch >= '0' && ch <= '9') || ch == '.' || ch == '-')
		}
		return (field == "3" || field == "4" || field == "5") && !equity
	case "t3518":
		field, _ = object["t3518InBlock"]["jgbn"].(string)
		return field == "1"
	default:
		return false
	}
}

func (e *Egress) nowUTC() time.Time {
	if e.now == nil {
		return time.Now().UTC()
	}
	return e.now().UTC()
}

func validateWeekendWindowShape(window ExecutionWindow) error {
	if window.EndUTC-window.StartUTC != int64((5*time.Hour)/time.Second) {
		return errors.New("execution_window must span exactly 18000 seconds")
	}
	location, err := time.LoadLocation("America/New_York")
	if err != nil {
		return fmt.Errorf("load execution-window timezone: %w", err)
	}
	start := time.Unix(window.StartUTC, 0).UTC().In(location)
	if (start.Weekday() != time.Friday && start.Weekday() != time.Saturday) || start.Hour() != 20 || start.Minute() != 10 || start.Second() != 0 {
		return errors.New("execution_window must start Friday or Saturday at 20:10 America/New_York")
	}
	return nil
}

func executionWindowAllows(req ExecuteRequest, now time.Time) error {
	if req.ExecutionWindow == nil {
		return nil
	}
	unix := now.UTC().Unix()
	if unix < req.ExecutionWindow.StartUTC || unix >= req.ExecutionWindow.EndUTC {
		return errors.New("queued_outside_window")
	}
	return nil
}

func sameExecutionWindow(left, right *ExecutionWindow) bool {
	if left == nil || right == nil {
		return left == nil && right == nil
	}
	return *left == *right
}

func queuedOutsideWindow(req ExecuteRequest, attempts int) ExecuteResponse {
	return ExecuteResponse{
		RequestID: req.RequestID, TR: req.TR, Result: "queued_outside_window",
		Headers: map[string]string{}, Retryable: true, Attempts: attempts,
		Error: "execution window closed before physical send",
	}
}

var repairTRAllowlist = map[string]map[string]struct{}{
	"repair-f4": {"t8452": {}},
	"repair-w2": {"t8412": {}, "t8452": {}},
}

// ingestionTRAllowlist is the complete broker transport surface available to
// the Track E single writer.  It is intentionally independent from the broad
// core-engine read principal: a queue worker may use only background,
// non-order historical sources and cannot turn a manifest typo into another TR.
var ingestionTRAllowlist = map[string]struct{}{
	"t8451": {}, "t8452": {}, "g3203": {}, "g3204": {},
	"t8409": {}, "t8429": {}, "t3518": {}, "t9943": {},
	"t2216": {}, "t8461": {}, "t8464": {}, "t8465": {}, "t8466": {},
	"o3103": {}, "o3108": {}, "o3117": {}, "o3139": {},
}

func authorizeCaller(caller, tr string, lane Lane, order bool) error {
	caller = strings.TrimSpace(caller)
	if tr == "t8412" && (caller != "repair-w2" || lane != LaneBackground || order) {
		return errors.New("t8412 is authorized only for repair-w2 in the background lane")
	}
	switch caller {
	case "api-gateway":
		return nil
	case "core-engine":
		if order {
			return errors.New("core-engine is not authorized for direct LS order TRs")
		}
		return nil
	case "ingestion":
		if lane != LaneBackground {
			return errors.New("ingestion caller requires background lane")
		}
		if order {
			return errors.New("ingestion caller cannot submit orders")
		}
		if _, allowed := ingestionTRAllowlist[tr]; !allowed {
			return fmt.Errorf("ingestion caller is not authorized for TR %s", tr)
		}
		return nil

	case "repair-f4", "repair-w2":
		if lane != LaneBackground {
			return errors.New("repair caller requires background lane")
		}
		if order {
			return errors.New("repair caller cannot submit orders")
		}
		if _, allowed := repairTRAllowlist[caller][tr]; !allowed {
			return fmt.Errorf("repair caller %s is not authorized for TR %s", caller, tr)
		}
		return nil
	case "ls-socket-probe", "ls-investor-trkey-verify":
		return errors.New("LS probe caller may request only /v2/ws-token")
	default:
		return fmt.Errorf("unknown LS coordinator caller %q", caller)
	}
}

func classifyLS(status int, payload []byte, transportErr error) string {
	if transportErr != nil {
		return "transport_error"
	}
	text := string(payload)
	if status == http.StatusTooManyRequests || strings.Contains(text, "IGW00201") || strings.Contains(text, "거래건수를 초과") {
		return "throttle"
	}
	if status >= 500 {
		return "http_5xx"
	}
	if status >= 400 {
		return "http_4xx"
	}
	if len(bytes.TrimSpace(payload)) == 0 || strings.Contains(text, "IGW40011") {
		return "empty"
	}
	var envelope struct {
		Code string `json:"rsp_cd"`
	}
	if json.Unmarshal(payload, &envelope) == nil && envelope.Code != "" && !lsSuccessResponseCode(envelope.Code) {
		return "broker_rejected"
	}
	return "success"
}

func lsInvalidToken(payload []byte) bool {
	var envelope struct {
		Code string `json:"rsp_cd"`
	}
	return json.Unmarshal(payload, &envelope) == nil && strings.TrimSpace(envelope.Code) == "IGW00121"
}

// LS uses endpoint-specific completion codes. In particular, domestic order
// acceptance and cancellation are not represented by the read-only 00136 code.
func lsSuccessResponseCode(code string) bool {
	switch strings.TrimSpace(code) {
	case "00000", "00001", "00040", "00136", "00156":
		return true
	default:
		return false
	}
}

func (e *Egress) token(ctx context.Context, profile string) (string, error) {
	profile = strings.TrimSpace(profile)
	if profile == "" {
		profile = "prod"
	}
	if profile != "prod" {
		return "", errors.New("LS coordinator supports only the configured prod profile")
	}
	e.recoverCredentials(ctx, "oauth2-token", "execution")
	return e.tokenFor(ctx, profile, e.appKey, e.appSecret, "ls:prod")
}

// REST and WS share this exact key identity and generation. Only an OAuth
// credential rejection quarantines the key before waking singleflight waiters.
func (e *Egress) tokenFor(ctx context.Context, cacheID, appKey, appSecret, logical string) (string, error) {
	entry, err := e.tokenLease(ctx, appKey, appSecret, logical, false)
	return entry.value, err
}
func (e *Egress) tokenLease(ctx context.Context, appKey, appSecret, logical string, probe bool) (tokenEntry, error) {
	id := keyFingerprint(appKey)
	credential, ok := e.pool.credential(id)
	if !ok {
		return tokenEntry{}, errCredentialUnavailable
	}
	appKey, appSecret = credential.App, credential.Sec
	for {
		e.mu.Lock()
		if !probe && !e.pool.healthy(id) {
			e.mu.Unlock()
			return tokenEntry{}, errCredentialUnavailable
		}
		cached := e.tokens[id]
		if !probe && cached.value != "" && time.Now().Add(5*time.Minute).Before(cached.expires) {
			e.mu.Unlock()
			return cached, nil
		}
		if pending, ok := e.tokenPending[id]; ok {
			e.mu.Unlock()
			select {
			case <-ctx.Done():
				return tokenEntry{}, ctx.Err()
			case <-pending:
				continue
			}
		}
		pending := make(chan struct{})
		e.tokenPending[id] = pending
		e.mu.Unlock()
		value, expires, err := e.issueToken(ctx, id, appKey, appSecret, logical)
		e.mu.Lock()
		entry := tokenEntry{value: value, expires: expires, keyID: id, generation: cached.generation + 1}
		if err == nil {
			e.tokens[id] = entry
			if probe {
				e.coordinator.recoverKey(id)
			}
		} else if errors.Is(err, errCredentialUnavailable) {
			e.coordinator.quarantine(id)
		} else if probe {
			// Issuance ended without an authentication verdict. Keep the prior
			// quarantine unchanged and release only this probe's in-flight flag.
			e.pool.mu.Lock()
			h := e.pool.health[id]
			h.Probing = false
			e.pool.health[id] = h
			e.pool.mu.Unlock()
		}
		delete(e.tokenPending, id)
		close(pending)
		e.mu.Unlock()
		if err != nil {
			return tokenEntry{}, err
		}
		return entry, nil
	}
}
func (e *Egress) invalidateGeneration(rejected tokenEntry) bool {
	e.mu.Lock()
	defer e.mu.Unlock()
	cached, ok := e.tokens[rejected.keyID]
	if ok && cached.generation == rejected.generation && cached.value == rejected.value {
		cached.expires = time.Time{}
		e.tokens[rejected.keyID] = cached
		return true
	}
	return false
}
func (e *Egress) recoverCredentials(ctx context.Context, tr, lane string) {
	l, _ := parseLane(lane)
	for _, k := range e.pool.eligible(tr, l, "") {
		if e.pool.beginProbe(k.ID) {
			_, _ = e.tokenLease(ctx, k.App, k.Sec, "ls:key:"+k.ID, true)
		}
	}
}
func (e *Egress) checkCredentialBoundary(permit Permit, entry tokenEntry, request *http.Request) error {
	if entry.keyID != permit.KeyID || request.Header.Get("authorization") != "Bearer "+entry.value {
		return errors.New("credential/permit mismatch")
	}
	lane, _ := parseLane(permit.Lane)
	allowed := false
	for _, k := range e.pool.eligible(permit.TR, lane, "") {
		if k.ID == permit.KeyID {
			allowed = true
		}
	}
	if !allowed {
		return errors.New("credential policy mismatch")
	}
	return e.coordinator.BeginSend(permit, entry.keyID)
}

func (e *Egress) issueToken(ctx context.Context, profile, appKey, appSecret, logical string) (string, time.Time, error) {
	if err := e.Ready(); err != nil {
		return "", time.Time{}, err
	}
	permit, err := e.coordinator.Acquire(ctx, AcquireRequest{Caller: "ls-coordinator-egress", TR: "oauth2-token", Lane: "execution/account-critical", WorkUnit: "oauth:" + profile, targetKey: keyFingerprint(appKey), hold: true})
	if err != nil {
		return "", time.Time{}, err
	}
	defer e.coordinator.Release(permit)
	if permit.KeyID != keyFingerprint(appKey) {
		return "", time.Time{}, errors.New("OAuth credential/permit mismatch")
	}
	form := url.Values{"grant_type": {"client_credentials"}, "appkey": {appKey}, "appsecretkey": {appSecret}, "scope": {"oob"}}
	request, err := http.NewRequestWithContext(ctx, http.MethodPost, e.baseURL+"/oauth2/token", strings.NewReader(form.Encode()))
	if err != nil {
		return "", time.Time{}, err
	}
	request.Header.Set("Content-Type", "application/x-www-form-urlencoded")
	started := time.Now().UTC()
	if err := e.coordinator.AppendTransportEvent(permit, "send_started", started, "", "ls-coordinator-egress"); err != nil {
		return "", time.Time{}, err
	}
	if err := e.coordinator.BeginSend(permit, keyFingerprint(appKey)); err != nil {
		return "", time.Time{}, err
	}
	client := *e.http
	client.CheckRedirect = func(*http.Request, []*http.Request) error { return http.ErrUseLastResponse }
	response, transportErr := client.Do(request)
	status := 0
	payload := []byte(nil)
	if response != nil {
		status = response.StatusCode
		payload, _ = io.ReadAll(io.LimitReader(response.Body, 2<<20))
		_ = response.Body.Close()
	}
	// Caller cancellation is neither a credential failure nor a provider failure.
	// Preserve the reserved send interval, but do not record a failed attempt.
	if ctx.Err() != nil {
		return "", time.Time{}, ctx.Err()
	}
	result := classifyLS(status, payload, transportErr)
	credentialResult := result
	if credentialResult != "success" {
		credentialResult += "_failure"
	}
	if logical == "ls:prod" {
		e.observeCredential("token", credentialResult)
	} else if e.credentials != nil {
		if err := e.credentials.RecordFor(logical, "token", credentialResult); err != nil {
			log.Printf("LS credential observation recorder failed: %v", err)
		}
	}
	e.coordinator.Report(Report{KeyID: permit.KeyID, ID: permit.ID, Caller: "ls-coordinator-egress", TR: "oauth2-token", Lane: permit.Lane, Sent: true, Result: result, Done: true, Detail: fmt.Sprintf("HTTP %d", status)})
	if transportErr != nil {
		return "", time.Time{}, transportErr
	}
	if status == http.StatusUnauthorized || status == http.StatusForbidden {
		return "", time.Time{}, fmt.Errorf("%w: LS OAuth status=%d", errCredentialUnavailable, status)
	}
	if status < 200 || status >= 300 {
		return "", time.Time{}, fmt.Errorf("LS OAuth status=%d", status)
	}
	var parsed struct {
		AccessToken string `json:"access_token"`
		ExpiresIn   int    `json:"expires_in"`
	}
	if err := json.Unmarshal(payload, &parsed); err != nil || strings.TrimSpace(parsed.AccessToken) == "" {
		return "", time.Time{}, errors.New("LS OAuth response missing access_token")
	}
	if parsed.ExpiresIn <= 0 {
		parsed.ExpiresIn = 12 * 60 * 60
	}
	return parsed.AccessToken, time.Now().Add(time.Duration(parsed.ExpiresIn) * time.Second), nil
}

func (e *Egress) Execute(ctx context.Context, req ExecuteRequest) (ExecuteResponse, error) {
	// Own the exact bytes through queue waits and final classification.
	req.Body = append(json.RawMessage(nil), req.Body...)
	contract, ok := e.contracts[req.TR]
	if !ok {
		return ExecuteResponse{}, fmt.Errorf("LS TR %s has no transport allowlist entry", req.TR)
	}
	if err := validateExecuteRequest(req, contract); err != nil {
		return ExecuteResponse{}, err
	}
	if err := e.Ready(); err != nil {
		if errors.Is(err, errCredentialUnavailable) {
			return e.credentialUnavailable(req, 0), nil
		}
		return ExecuteResponse{}, err
	}
	fingerprintBody, _ := json.Marshal(req)
	fingerprint := sha256.Sum256(fingerprintBody)
	key := strings.TrimSpace(req.Caller) + "|" + strings.TrimSpace(req.RequestID)
	for {
		e.mu.Lock()
		if prior, exists := e.completed[key]; exists {
			e.mu.Unlock()
			if prior.fingerprintKnown && prior.fingerprint != fingerprint {
				return ExecuteResponse{}, errors.New("request_id was reused with a different LS payload")
			}
			return prior.response, nil
		}
		if pending, exists := e.inflight[key]; exists {
			e.mu.Unlock()
			select {
			case <-ctx.Done():
				return ExecuteResponse{}, ctx.Err()
			case <-pending:
				continue
			}
		}
		pending := make(chan struct{})
		e.inflight[key] = pending
		e.mu.Unlock()
		response, err := e.executeOwned(ctx, req, contract)
		e.mu.Lock()
		delete(e.inflight, key)
		if err == nil {
			e.completed[key] = dedupeEntry{fingerprint: fingerprint, fingerprintKnown: true, response: response}
			if len(e.completed) > 10_000 {
				for oldKey := range e.completed {
					delete(e.completed, oldKey)
					if len(e.completed) <= 8_000 {
						break
					}
				}
			}
		}
		close(pending)
		e.mu.Unlock()
		return response, err
	}
}

func (e *Egress) executeOwned(ctx context.Context, req ExecuteRequest, contract trContract) (ExecuteResponse, error) {
	if err := executionWindowAllows(req, e.nowUTC()); err != nil {
		return queuedOutsideWindow(req, 0), nil
	}
	e.recoverCredentials(ctx, req.TR, req.Lane)
	maxAttempts := 3
	if req.MaxPhysicalAttempts > 0 && req.MaxPhysicalAttempts < maxAttempts {
		maxAttempts = req.MaxPhysicalAttempts
	}
	var out ExecuteResponse
	refreshedKeys := map[string]bool{}
	for attempt := 1; attempt <= maxAttempts; attempt++ {
		permit, err := e.coordinator.Acquire(ctx, AcquireRequest{Caller: req.Caller, TR: req.TR, Lane: req.Lane, Cursor: req.Cursor, WorkUnit: req.LogicalWorkID, ExecutionWindow: req.ExecutionWindow, MaxPhysicalAttempts: req.MaxPhysicalAttempts, hold: true})
		if errors.Is(err, errCredentialUnavailable) {
			return e.credentialUnavailable(req, attempt-1), nil
		}
		if err != nil {
			return ExecuteResponse{}, err
		}
		defer e.coordinator.Release(permit)
		credential, ok := e.pool.credential(permit.KeyID)
		if !ok {
			return ExecuteResponse{}, errors.New("unknown permit credential")
		}
		logical := "ls:key:" + credential.ID
		if credential.Prod {
			logical = "ls:prod"
		}
		entry, tokenErr := e.tokenLease(ctx, credential.App, credential.Sec, logical, false)
		if tokenErr != nil {
			e.coordinator.Release(permit)
			if ctx.Err() != nil {
				return ExecuteResponse{}, ctx.Err()
			}
			if !errors.Is(tokenErr, errCredentialUnavailable) {
				return ExecuteResponse{}, tokenErr
			}
			if e.pool.allUnavailable(req.TR, req.Lane) {
				return e.credentialUnavailable(req, attempt-1), nil
			}
			attempt--
			continue // no business send; finite keys are quarantined
		}
		token := entry.value
		if !sameExecutionWindow(req.ExecutionWindow, permit.ExecutionWindow) {
			return ExecuteResponse{}, errors.New("coordinator permit lost execution_window")
		}
		if err := executionWindowAllows(req, e.nowUTC()); err != nil {
			out := queuedOutsideWindow(req, attempt-1)
			e.coordinator.Report(Report{KeyID: permit.KeyID, ID: permit.ID, Caller: req.Caller, TR: req.TR, Lane: permit.Lane, WorkUnit: req.LogicalWorkID, Sent: false, Result: out.Result, Done: true})
			_ = e.coordinator.AppendTransportTerminal(permit, time.Now().UTC(), req.RequestID, req.Caller, out)
			return out, nil
		}
		httpReq, err := http.NewRequestWithContext(ctx, http.MethodPost, e.baseURL+contract.Path, bytes.NewReader(req.Body))
		if err != nil {
			return ExecuteResponse{}, err
		}
		httpReq.Header.Set("Content-Type", "application/json; charset=utf-8")
		httpReq.Header.Set("authorization", "Bearer "+token)
		httpReq.Header.Set("tr_cd", req.TR)
		if req.Continue || req.Continuation != "" {
			httpReq.Header.Set("tr_cont", "Y")
			httpReq.Header.Set("tr_cont_key", req.Continuation)
		} else {
			httpReq.Header.Set("tr_cont", "N")
			httpReq.Header.Set("tr_cont_key", "")
		}
		sentAt := time.Now().UTC()
		if err := e.coordinator.AppendTransportEvent(permit, "send_started", sentAt, req.RequestID, req.Caller); err != nil {
			return ExecuteResponse{}, err
		}
		copied := *e.http
		copied.CheckRedirect = func(*http.Request, []*http.Request) error { return http.ErrUseLastResponse }
		client := &copied
		if err := e.checkCredentialBoundary(permit, entry, httpReq); err != nil {
			if errors.Is(err, errCredentialUnavailable) {
				e.coordinator.Release(permit)
				if !e.pool.allUnavailable(req.TR, req.Lane) {
					attempt-- // quarantine raced token preparation; no physical send consumed
					continue
				}
				return e.credentialUnavailable(req, attempt-1), nil
			}
			return ExecuteResponse{}, err
		}
		// Ledger work and final policy checks can consume the last instant of an
		// admitted window. This is the last branch before client.Do: a closed
		// W/M/Y window is returned to the durable queue with zero broker sends.
		if err := executionWindowAllows(req, e.nowUTC()); err != nil {
			out := queuedOutsideWindow(req, attempt-1)
			e.coordinator.Report(Report{KeyID: permit.KeyID, ID: permit.ID, Caller: req.Caller, TR: req.TR, Lane: permit.Lane, WorkUnit: req.LogicalWorkID, Sent: false, Result: out.Result, Done: true})
			_ = e.coordinator.AppendTransportTerminal(permit, time.Now().UTC(), req.RequestID, req.Caller, out)
			return out, nil
		}
		brokerStarted := time.Now()
		response, transportErr := client.Do(httpReq)
		brokerWait := time.Since(brokerStarted)
		status := 0
		payload := []byte(nil)
		headers := map[string]string{}
		if response != nil {
			status = response.StatusCode
			payload, _ = io.ReadAll(io.LimitReader(response.Body, 8<<20))
			_ = response.Body.Close()
			for _, key := range []string{"tr_cont", "tr_cont_key", "content-type"} {
				if value := response.Header.Get(key); value != "" {
					headers[key] = value
				}
			}
		}
		result := classifyLS(status, payload, transportErr)
		invalid := lsInvalidToken(payload)
		credentialFailure := status == 401 || status == 403 || invalid
		if credentialFailure {
			e.mu.Lock()
			current := e.tokens[entry.keyID]
			e.mu.Unlock()
			stale := invalid && current.generation > entry.generation
			if stale {
				// A delayed old-generation rejection cannot evict or quarantine its successor.
			} else if invalid && status != 401 && status != 403 && !refreshedKeys[entry.keyID] && !contract.Order {
				e.invalidateGeneration(entry)
				refreshedKeys[entry.keyID] = true
			} else {
				e.coordinator.quarantine(entry.keyID)
			}
		}
		credentialResult := result
		if credentialResult != "success" {
			credentialResult += "_failure"
		}
		if credential.Prod {
			e.observeCredential("business", credentialResult)
		} else if e.credentials != nil {
			_ = e.credentials.RecordFor("ls:key:"+credential.ID, "business", credentialResult)
		}
		encodedPayload := json.RawMessage(payload)
		if len(payload) > 0 && !json.Valid(payload) {
			quoted, _ := json.Marshal(string(payload))
			encodedPayload = quoted
		}
		out = ExecuteResponse{KeyID: permit.KeyID, RequestID: req.RequestID, TR: req.TR, Status: status, Headers: headers, Payload: encodedPayload, SentAt: sentAt.Format(time.RFC3339Nano), Result: result, Retryable: (result == "transport_error" || result == "throttle" || result == "http_5xx"), OutcomeUnknown: false, QueueWaitMS: permit.WaitMS, BrokerWaitMS: brokerWait.Milliseconds(), Attempts: attempt}
		if credentialFailure && !contract.Order {
			unavailable := e.credentialUnavailable(req, attempt)
			unavailable.KeyID = permit.KeyID
			unavailable.SentAt = out.SentAt
			unavailable.QueueWaitMS = out.QueueWaitMS
			unavailable.BrokerWaitMS = out.BrokerWaitMS
			out = unavailable
		}
		e.coordinator.ObserveBrokerWait(req.TR, permit.Lane, out.BrokerWaitMS, permit.KeyID)
		if transportErr != nil {
			out.Error = transportErr.Error()
		}
		e.coordinator.Report(Report{KeyID: permit.KeyID, ID: permit.ID, Caller: req.Caller, TR: req.TR, Lane: permit.Lane, Cursor: req.Cursor, WorkUnit: req.LogicalWorkID, Sent: true, Result: out.Result, Progress: out.Result == "success", Done: true, Detail: fmt.Sprintf("request_id=%s HTTP=%d broker_wait_ms=%d", req.RequestID, status, out.BrokerWaitMS)})
		transportLedgerErr := e.coordinator.AppendTransportTerminal(permit, time.Now().UTC(), req.RequestID, req.Caller, out)
		if transportLedgerErr != nil {
			return out, transportLedgerErr
		}
		e.coordinator.Release(permit)
		if credentialFailure && attempt < maxAttempts && !out.AllEligibleUnavailable {
			continue
		}
		if !out.Retryable || attempt == maxAttempts {
			return out, nil
		}
		select {
		case <-ctx.Done():
			return out, ctx.Err()
		case <-time.After(time.Duration(attempt*attempt) * 250 * time.Millisecond):
		}
	}
	return out, nil
}

// NewCandleEgress installs read-only market-data contracts, never order/account TRs.
// /v2/execute is also the core candle REST transport and must remain available.
func NewCandleEgress(coordinator *Coordinator, dataRoot string) (*Egress, error) {
	egress, err := newEgressTransport(coordinator, dataRoot)
	if err != nil {
		return nil, err
	}
	contracts := map[string]trContract{}
	for _, tr := range []string{"t2111", "t2112", "t2424", "t8434", "t9943", "t1405", "t1752", "t1101", "t1102", "t3320", "t3518", "t3521", "t1665", "t8412", "t8451", "t8452", "g3101", "g3104", "g3106", "g3190", "t9945", "t1926", "t1927", "t1941", "t8430", "t8436", "t1901", "t1904", "t1950", "t1971", "t1702", "t1602", "t1514", "t8424", "t1511", "t2541", "t8409", "t8429", "o3101", "o3105", "o3106", "g3203", "g3204", "t2216", "t8461", "t8464", "t8465", "t8466", "o3103", "o3108", "o3117", "o3139"} {
		contracts[tr] = egress.contracts[tr]
	}
	egress.contracts = contracts
	return egress, nil
}
