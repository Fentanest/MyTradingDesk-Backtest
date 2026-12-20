package handlers

// S0/S2/S3 protected operator HTTP boundary.
//
// The route group is authenticated once by RequireOperator in main. Every
// operation then consumes a scope-bound challenge, charges the fixed-principal
// rate bucket, and fsyncs its intent before any upstream request. Reusing the
// browser X-User-Id, proxying arbitrary validation URLs, and controlling the
// ingestion worker directly were rejected. Credential validation uses only
// fixed read-only probes, and Kiwoom is deliberately unavailable here because
// it is a real-account surface.

import (
	"bytes"
	"context"
	"crypto/rand"
	"encoding/hex"
	"encoding/json"
	"errors"
	"io"
	"net/http"
	"regexp"
	"strconv"
	"strings"
	"time"

	"github.com/gofiber/fiber/v2"
)

type operatorActionBody struct {
	Scope          OperatorScope `json:"scope"`
	IdempotencyKey string        `json:"idempotency_key"`
	ChallengeID    string        `json:"challenge_id"`
	RestartMode    string        `json:"restart_mode,omitempty"`
}

type operatorUpstreamError struct {
	Code      string `json:"code"`
	Category  string `json:"category"`
	Message   string `json:"message"`
	Resumable bool   `json:"resumable"`
}

type operatorUpstreamEnvelope struct {
	Operation      string                `json:"operation"`
	Affected       int                   `json:"affected"`
	RequestIDs     []string              `json:"request_ids"`
	StateAuthority string                `json:"state_authority"`
	Error          operatorUpstreamError `json:"error"`
}

type OperatorCredentialValidator func(ctx context.Context, credentialID string) string

func RegisterSystemOps(g fiber.Router, d *Deps) {
	g.Get("/candle-ingestion/collectors/status", getCandleCollectors(d))
	g.Post("/candle-ingestion/collectors/:action", controlCandleCollectors(d))
	registerCoordinateRetryRoutes(g, d)
	registerCandleManualOpsRoutes(g, d)
	g.Post("/candle-ingestion/period-reset/:action", maintenanceCandleIngestion(d, true))
	g.Get("/candle-ingestion/period-reset/:run_id", getMaintenanceCandleIngestion(d, "period-reset"))
	g.Post("/candle-ingestion/reimport/:action", reimportCandleIngestion(d))
	g.Get("/candle-ingestion/reimport/:run_id", getReimportCandleIngestion(d))
	g.Post("/challenges", issueOperatorChallenge(d))
	g.Post("/candle-ingestion/:action", mutateCandleIngestion(d))
	g.Post("/credentials/:credential_id/validate", validateCredentialManually(d))
}

func issueOperatorChallenge(d *Deps) fiber.Handler {
	return func(c *fiber.Ctx) error {
		if d == nil || d.Operator == nil {
			return operatorError(c, fiber.StatusServiceUnavailable, "operator_unavailable", "availability", "operator control is unavailable", true)
		}
		var binding OperatorBinding
		if err := c.BodyParser(&binding); err != nil {
			return operatorError(c, fiber.StatusBadRequest, "invalid_challenge_request", "validation", "challenge binding is invalid", false)
		}
		challenge, err := d.Operator.IssueChallenge(operatorPrincipalFrom(c), binding)
		if err != nil {
			return operatorError(c, fiber.StatusBadRequest, "invalid_challenge_request", "validation", "challenge binding is invalid", false)
		}
		return c.Status(fiber.StatusCreated).JSON(challenge)
	}
}

func mutateCandleIngestion(d *Deps) fiber.Handler {
	return func(c *fiber.Ctx) error {
		action := strings.ToLower(strings.TrimSpace(c.Params("action")))
		operationClass := "ingestion_" + action
		if !oneOf(action, "start", "pause", "resume", "restart") {
			return operatorError(c, fiber.StatusNotFound, "unknown_control_operation", "validation", "unsupported control operation", false)
		}
		var body operatorActionBody
		if err := c.BodyParser(&body); err != nil {
			return operatorError(c, fiber.StatusBadRequest, "invalid_control_request", "validation", "control request is invalid", false)
		}
		if action == "restart" {
			body.RestartMode = strings.ToLower(strings.TrimSpace(body.RestartMode))
			if body.RestartMode == "" {
				body.RestartMode = "checkpoint"
			}
			if body.RestartMode != "checkpoint" && body.RestartMode != "from_scratch" {
				return operatorError(c, fiber.StatusBadRequest, "invalid_restart_mode", "validation", "restart mode is invalid", false)
			}
		} else if strings.TrimSpace(body.RestartMode) != "" {
			return operatorError(c, fiber.StatusBadRequest, "unexpected_restart_mode", "validation", "restart mode applies only to restart", false)
		}
		binding := OperatorBinding{OperationClass: operationClass, Scope: body.Scope, IdempotencyKey: body.IdempotencyKey}
		requestID, replay, ok := authorizeOperatorOperation(c, d, binding, body.ChallengeID)
		if !ok {
			return nil
		}
		if replay != nil {
			return writeOperatorReplay(c, replay)
		}

		status, envelope := callECTL(c.Context(), d.RustEngine, action, binding, body.RestartMode)
		resultClass := "success"
		if status < 200 || status >= 300 {
			resultClass = "upstream_failure"
		}
		if err := d.Operator.RecordLedgerResult(operatorPrincipalFrom(c), binding, body.ChallengeID, requestID, resultClass); err != nil {
			return operatorErrorWithRequest(c, fiber.StatusServiceUnavailable, "ledger_result_failed", "storage", "operation result could not be durably recorded", true, requestID)
		}
		if status < 200 || status >= 300 {
			return c.Status(status).JSON(fiber.Map{"error": envelope.Error, "request_id": requestID})
		}
		return c.Status(status).JSON(fiber.Map{
			"operation": envelope.Operation, "affected": envelope.Affected,
			"request_ids": envelope.RequestIDs, "state_authority": envelope.StateAuthority,
			"request_id": requestID, "deduplicated": false,
		})
	}
}

func validateCredentialManually(d *Deps) fiber.Handler {
	return func(c *fiber.Ctx) error {
		credentialID := strings.ToLower(strings.TrimSpace(c.Params("credential_id")))
		if credentialID == "kiwoom" || credentialID == "kiwoom:prod" {
			return operatorError(c, fiber.StatusBadRequest, "manual_validation_excluded", "safety", "Kiwoom manual validation is excluded", false)
		}
		if !manualCredentialIDAllowed(credentialID) {
			return operatorError(c, fiber.StatusNotFound, "unknown_credential", "validation", "credential is not registered", false)
		}
		var body operatorActionBody
		if err := c.BodyParser(&body); err != nil {
			return operatorError(c, fiber.StatusBadRequest, "invalid_validation_request", "validation", "validation request is invalid", false)
		}
		binding := OperatorBinding{
			OperationClass: "credential_validation",
			Scope:          OperatorScope{RequestID: credentialID},
			IdempotencyKey: body.IdempotencyKey,
		}
		requestID, replay, ok := authorizeOperatorOperation(c, d, binding, body.ChallengeID)
		if !ok {
			return nil
		}
		if replay != nil {
			return writeOperatorReplay(c, replay)
		}

		resultClass := d.validateOperatorCredential(c.Context(), credentialID)
		if err := d.Operator.RecordLedgerResult(operatorPrincipalFrom(c), binding, body.ChallengeID, requestID, resultClass); err != nil {
			return operatorErrorWithRequest(c, fiber.StatusServiceUnavailable, "ledger_result_failed", "storage", "validation result could not be durably recorded", true, requestID)
		}
		status := fiber.StatusOK
		if resultClass != "success" {
			status = fiber.StatusServiceUnavailable
		}
		return c.Status(status).JSON(fiber.Map{
			"credential_id": credentialID, "result_class": resultClass,
			"checked_at": time.Now().UTC().Format(time.RFC3339Nano),
			"request_id": requestID, "deduplicated": false,
		})
	}
}

func authorizeOperatorOperation(
	c *fiber.Ctx,
	d *Deps,
	binding OperatorBinding,
	challengeID string,
) (string, *OperatorIdempotencyReplay, bool) {
	if d == nil || d.Operator == nil {
		_ = operatorError(c, fiber.StatusServiceUnavailable, "operator_unavailable", "availability", "operator control is unavailable", true)
		return "", nil, false
	}
	principal := operatorPrincipalFrom(c)
	if err := d.Operator.ConsumeChallenge(principal, binding, challengeID); err != nil {
		code := "challenge_invalid"
		if errors.Is(err, errChallengeExpired) {
			code = "challenge_expired"
		} else if errors.Is(err, errChallengeConsumed) {
			code = "challenge_consumed"
		}
		_ = operatorError(c, fiber.StatusConflict, code, "confirmation", "operator challenge was rejected", true)
		return "", nil, false
	}
	if retryAfter, err := d.Operator.AllowOperation(principal, binding.OperationClass); err != nil {
		seconds := int(retryAfter.Round(time.Second) / time.Second)
		if seconds < 1 {
			seconds = 1
		}
		c.Set(fiber.HeaderRetryAfter, strconv.Itoa(seconds))
		_ = c.Status(fiber.StatusTooManyRequests).JSON(fiber.Map{
			"error": operatorUpstreamError{
				Code: "operator_rate_limited", Category: "rate_limit",
				Message: "operator rate limit exceeded", Resumable: true,
			},
			"retry_after": seconds,
		})
		return "", nil, false
	}
	requestID, err := newOperatorRequestID()
	if err != nil {
		_ = operatorError(c, fiber.StatusServiceUnavailable, "request_id_unavailable", "availability", "operator request id could not be created", true)
		return "", nil, false
	}
	replay, err := d.Operator.BeginLedgerIntent(principal, binding, challengeID, requestID)
	if err != nil {
		_ = operatorError(c, fiber.StatusServiceUnavailable, "ledger_intent_failed", "storage", "operation intent could not be durably recorded", true)
		return "", nil, false
	}
	return requestID, replay, true
}

func callECTL(ctx context.Context, baseURL, action string, binding OperatorBinding, restartMode string) (int, operatorUpstreamEnvelope) {
	envelope := operatorUpstreamEnvelope{}
	if strings.TrimSpace(baseURL) == "" {
		envelope.Error = operatorUpstreamError{Code: "e_ctl_unavailable", Category: "availability", Message: "E-CTL is unavailable", Resumable: true}
		return fiber.StatusServiceUnavailable, envelope
	}
	payload := map[string]any{"scope": binding.Scope, "idempotency_key": binding.IdempotencyKey}
	if action == "restart" {
		payload["restart_mode"] = restartMode
	}
	body, _ := json.Marshal(payload)
	timeoutContext, cancel := context.WithTimeout(ctx, 15*time.Second)
	defer cancel()
	request, err := http.NewRequestWithContext(timeoutContext, http.MethodPost,
		strings.TrimRight(baseURL, "/")+"/internal/candles/ingestion/control/"+action, bytes.NewReader(body))
	if err != nil {
		envelope.Error = operatorUpstreamError{Code: "e_ctl_request_failed", Category: "availability", Message: "E-CTL request could not be created", Resumable: true}
		return fiber.StatusServiceUnavailable, envelope
	}
	request.Header.Set(fiber.HeaderContentType, fiber.MIMEApplicationJSON)
	response, err := http.DefaultClient.Do(request)
	if err != nil {
		envelope.Error = operatorUpstreamError{Code: "e_ctl_unavailable", Category: "availability", Message: "E-CTL did not respond", Resumable: true}
		return fiber.StatusServiceUnavailable, envelope
	}
	defer response.Body.Close()
	limited := io.LimitReader(response.Body, 256*1024)
	if err := json.NewDecoder(limited).Decode(&envelope); err != nil {
		envelope.Error = operatorUpstreamError{Code: "e_ctl_invalid_response", Category: "protocol", Message: "E-CTL returned an invalid response", Resumable: true}
		return fiber.StatusBadGateway, envelope
	}
	if response.StatusCode < 200 || response.StatusCode >= 300 {
		if envelope.Error.Code == "" {
			envelope.Error = operatorUpstreamError{Code: "e_ctl_rejected", Category: "upstream", Message: "E-CTL rejected the transition", Resumable: true}
		}
		return response.StatusCode, envelope
	}
	return response.StatusCode, envelope
}

func manualCredentialIDAllowed(credentialID string) bool {
	switch credentialID {
	case "kis", "ls":
		return true
	default:
		return false
	}
}

func (d *Deps) validateOperatorCredential(ctx context.Context, credentialID string) string {
	if d == nil {
		return "unavailable"
	}
	if d.OperatorCredentialValidator != nil {
		return sanitizeResultClass(d.OperatorCredentialValidator(ctx, credentialID))
	}
	var err error
	switch credentialID {
	case "kis":
		if d.KIS == nil {
			return "unavailable"
		}
		_, err = d.KIS.Call(manualKISOperationContext(ctx), "default", "prod", http.MethodGet,
			"/uapi/domestic-stock/v1/quotations/inquire-price", "FHKST01010100",
			map[string]string{"FID_COND_MRKT_DIV_CODE": "J", "FID_INPUT_ISCD": "005930"}, nil)
	case "ls":
		if d.LS == nil {
			return "unavailable"
		}
		_, _, err = d.LS.Call(ctx, "prod", "", "t1102", map[string]any{"t1102InBlock": map[string]any{"shcode": "005930"}})
	default:
		return "unavailable"
	}
	if err != nil {
		return "validation_failure"
	}
	return "success"
}

func sanitizeResultClass(value string) string {
	value = strings.ToLower(strings.TrimSpace(value))
	if value == "" || len(value) > 64 || !operatorSafePart.MatchString(value) {
		return "validation_failure"
	}
	return value
}

func newOperatorRequestID() (string, error) {
	value := make([]byte, 16)
	if _, err := rand.Read(value); err != nil {
		return "", err
	}
	return "op-" + hex.EncodeToString(value), nil
}

func writeOperatorReplay(c *fiber.Ctx, replay *OperatorIdempotencyReplay) error {
	if replay.Phase != "result" {
		return operatorErrorWithRequest(c, fiber.StatusConflict, "operation_outcome_unknown", "idempotency", "a prior durable intent has no recorded result", true, replay.RequestID)
	}
	status := fiber.StatusOK
	if replay.ResultClass != "success" {
		status = fiber.StatusServiceUnavailable
	}
	return c.Status(status).JSON(fiber.Map{
		"request_id": replay.RequestID, "result_class": replay.ResultClass,
		"deduplicated": true,
	})
}

func operatorError(c *fiber.Ctx, status int, code, category, message string, resumable bool) error {
	return c.Status(status).JSON(fiber.Map{"error": operatorUpstreamError{
		Code: code, Category: category, Message: message, Resumable: resumable,
	}})
}

func operatorErrorWithRequest(c *fiber.Ctx, status int, code, category, message string, resumable bool, requestID string) error {
	return c.Status(status).JSON(fiber.Map{
		"error":      operatorUpstreamError{Code: code, Category: category, Message: message, Resumable: resumable},
		"request_id": requestID,
	})
}

// F3: hash the exact public intent, then bind it to the existing operator
// challenge and durable idempotency ledger. Core resolves all apply artifacts.
type reimportCoordinate struct {
	Venue  string `json:"venue"`
	Period string `json:"period"`
	Code   string `json:"code"`
	Start  string `json:"start"`
	Target string `json:"target"`
}
type reimportIntent struct {
	RunID          string               `json:"run_id"`
	ArtifactSHA256 string               `json:"artifact_sha256"`
	Reason         string               `json:"reason,omitempty"`
	Coordinates    []reimportCoordinate `json:"coordinates"`
}
type reimportBody struct {
	Intent         reimportIntent `json:"intent"`
	ChallengeID    string         `json:"challenge_id"`
	IdempotencyKey string         `json:"idempotency_key"`
}

func reimportBinding(body reimportBody, action string) (OperatorBinding, string) {
	if body.Intent.Coordinates == nil {
		body.Intent.Coordinates = []reimportCoordinate{}
	}
	encoded, _ := json.Marshal(body.Intent)
	return OperatorBinding{OperationClass: "ingestion_reimport_" + action, Scope: OperatorScope{RequestID: "reimport1:" + digestString(string(encoded))}, IdempotencyKey: body.IdempotencyKey}, string(encoded)
}

type periodResetIntent struct {
	ConfirmedUnreceived []string `json:"confirmed_unreceived,omitempty"`
	RunID               string   `json:"run_id"`
	ArtifactSHA256      string   `json:"artifact_sha256"`
	Coordinates         []string `json:"coordinates"`
	Reason              string   `json:"reason,omitempty"`
}
type periodResetBody struct {
	Intent         periodResetIntent `json:"intent"`
	ChallengeID    string            `json:"challenge_id"`
	IdempotencyKey string            `json:"idempotency_key"`
}

func periodResetBinding(body periodResetBody, action string) (OperatorBinding, string) {
	if body.Intent.Coordinates == nil {
		body.Intent.Coordinates = []string{}
	}
	encoded, _ := json.Marshal(body.Intent)
	return OperatorBinding{OperationClass: "ingestion_period_reset_" + strings.ReplaceAll(action, "-", "_"), Scope: OperatorScope{RequestID: "reset1:" + digestString(string(encoded))}, IdempotencyKey: body.IdempotencyKey}, string(encoded)
}
func validMaintenanceRunID(id string) bool {
	return len(id) > 0 && len(id) <= 128 && strings.Trim(id, "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789-_") == "" && !oneOf(id, "period-reset", "status", "inspect", "apply", "acknowledge", "confirm-release", "cleanup", "stop")
}
func reimportCandleIngestion(d *Deps) fiber.Handler { return maintenanceCandleIngestion(d, false) }
func maintenanceCandleIngestion(d *Deps, reset bool) fiber.Handler {
	return func(c *fiber.Ctx) error {
		action := c.Params("action")
		family := "reimport"
		var binding OperatorBinding
		var intent, runID, challenge string
		if reset {
			family = "period-reset"
			var body periodResetBody
			if !oneOf(action, "inspect", "apply", "acknowledge", "confirm-release", "cleanup", "stop") || strictJSON(c.Body(), &body) != nil {
				return operatorError(c, fiber.StatusBadRequest, "invalid_reset", "validation", "invalid reset request", false)
			}
			binding, intent = periodResetBinding(body, action)
			runID, challenge = body.Intent.RunID, body.ChallengeID
		} else {
			var body reimportBody
			if !oneOf(action, "inspect", "apply", "acknowledge", "stop") || strictJSON(c.Body(), &body) != nil {
				return operatorError(c, fiber.StatusBadRequest, "invalid_reimport", "validation", "invalid reimport request", false)
			}
			binding, intent = reimportBinding(body, action)
			runID, challenge = body.Intent.RunID, body.ChallengeID
		}
		if (runID == "" && action != "inspect") || (runID != "" && !validMaintenanceRunID(runID)) {
			return operatorError(c, fiber.StatusBadRequest, "invalid_run_id", "validation", "invalid or reserved run ID", false)
		}
		requestID, replay, ok := authorizeOperatorOperation(c, d, binding, challenge)
		if !ok {
			return nil
		}
		normalized, _ := binding.normalized()
		operation := normalized.fingerprint(operatorPrincipalFrom(c))
		var status int
		var response []byte
		var err error
		base := strings.TrimRight(d.RustEngine, "/") + "/internal/candles/ingestion/" + family + "/"
		if replay != nil && action == "inspect" {
			id := runID
			if id == "" {
				id = operation
			}
			status, response, err = callCoordinateRetryRust(c.Context(), http.MethodGet, base+id, nil)
		} else {
			encoded, _ := json.Marshal(map[string]string{"intent_json": intent, "scope_ref": binding.Scope.RequestID, "operation_digest": operation})
			status, response, err = callCoordinateRetryRust(c.Context(), http.MethodPost, base+action, encoded)
		}
		if err != nil {
			return operatorErrorWithRequest(c, fiber.StatusConflict, "operation_outcome_unknown", "idempotency", "reimport outcome unknown; inspect the same run", true, requestID)
		}
		if replay == nil || replay.Phase == "intent" {
			result := "success"
			if status < 200 || status >= 300 {
				result = "upstream_failure"
			}
			if err := d.Operator.RecordLedgerResult(operatorPrincipalFrom(c), binding, challenge, requestID, result); err != nil {
				return operatorErrorWithRequest(c, fiber.StatusServiceUnavailable, "ledger_result_failed", "storage", "result persistence failed", true, requestID)
			}
		}
		c.Set(fiber.HeaderContentType, fiber.MIMEApplicationJSONCharsetUTF8)
		return c.Status(status).Send(response)
	}
}
func getReimportCandleIngestion(d *Deps) fiber.Handler {
	return getMaintenanceCandleIngestion(d, "reimport")
}

const reimportStatusTimeout = 15 * time.Second

// Only the reimport status GET carries current approval metadata and runs. Keep mutation,
// replay, run-detail and period-reset paths on callCoordinateRetryRust.
func getReimportStatusRust(parent context.Context, target string) (int, []byte, error) {
	ctx, cancel := context.WithTimeout(parent, reimportStatusTimeout)
	defer cancel()
	request, err := http.NewRequestWithContext(ctx, http.MethodGet, target, nil)
	if err != nil {
		return 0, nil, err
	}
	response, err := http.DefaultClient.Do(request)
	if err != nil {
		return 0, nil, err
	}
	defer response.Body.Close()
	payload, err := io.ReadAll(io.LimitReader(response.Body, coordinateRetryResponseCap+1))
	if err != nil {
		return 0, nil, err
	}
	if len(payload) > coordinateRetryResponseCap {
		return 0, nil, errors.New("reimport status response too large")
	}
	if response.StatusCode >= 200 && response.StatusCode < 300 {
		var envelope struct {
			Source        string           `json:"current_approval_source"`
			PolicyVersion *uint64          `json:"badrow_policy_version"`
			Revision      *uint64          `json:"current_approval_revision"`
			SHA           string           `json:"current_approval_file_sha256"`
			Count         *int64           `json:"current_approval_entry_count"`
			Runs          []map[string]any `json:"runs"`
		}
		if json.Unmarshal(payload, &envelope) != nil || !regexp.MustCompile(`^[a-f0-9]{64}$`).MatchString(envelope.SHA) || envelope.Count == nil || envelope.Runs == nil {
			return 0, nil, errors.New("invalid reimport status metadata")
		}
		if *envelope.Count < 0 {
			return 0, nil, errors.New("invalid reimport approval count")
		}
		if envelope.Source != "" && (envelope.Source != "operational" || envelope.PolicyVersion == nil || *envelope.PolicyVersion != 1 || envelope.Revision == nil || *envelope.Revision == 0) {
			return 0, nil, errors.New("invalid operational approval metadata")
		}
		for _, run := range envelope.Runs {
			if run == nil {
				return 0, nil, errors.New("invalid reimport status entry")
			}
		}
	} else {
		var envelope map[string]any
		if json.Unmarshal(payload, &envelope) != nil || envelope == nil {
			return 0, nil, errors.New("invalid reimport status error")
		}
	}
	return response.StatusCode, payload, nil
}

func getMaintenanceCandleIngestion(d *Deps, family string) fiber.Handler {
	return func(c *fiber.Ctx) error {
		id := c.Params("run_id")
		if id != "status" && !validMaintenanceRunID(id) {
			return operatorError(c, fiber.StatusBadRequest, "invalid_run_id", "validation", "invalid run ID", false)
		}
		query := ""
		if family == "reimport" {
			if raw := c.Query("coordinates"); raw != "" {
				if raw != "true" || id == "status" || c.Query("coordinate_index") != "" || c.Query("page_index") != "" {
					return operatorError(c, fiber.StatusBadRequest, "invalid_detail_index", "validation", "invalid coordinate summary query", false)
				}
				query = "?coordinates=true"
			}
			for _, key := range []string{"coordinate_index", "page_index"} {
				if raw := c.Query(key); raw != "" {
					index, err := strconv.ParseUint(raw, 10, 32)
					if err != nil || id == "status" || (key == "page_index" && c.Query("coordinate_index") == "") {
						return operatorError(c, fiber.StatusBadRequest, "invalid_detail_index", "validation", "invalid detail index", false)
					}
					if query == "" {
						query = "?"
					} else {
						query += "&"
					}
					query += key + "=" + strconv.FormatUint(index, 10)
				}
			}
		}
		target := strings.TrimRight(d.RustEngine, "/") + "/internal/candles/ingestion/" + family + "/" + id + query
		var status int
		var response []byte
		var err error
		if family == "reimport" && id == "status" {
			status, response, err = getReimportStatusRust(c.Context(), target)
		} else {
			status, response, err = callCoordinateRetryRust(c.Context(), http.MethodGet, target, nil)
		}
		if err != nil {
			return operatorError(c, fiber.StatusServiceUnavailable, "reimport_status_unavailable", "availability", "reimport status unavailable", true)
		}
		c.Set(fiber.HeaderContentType, fiber.MIMEApplicationJSONCharsetUTF8)
		return c.Status(status).Send(response)
	}
}

// Collector admission is a protected operator mutation, like reimport/reset.
// The core endpoint remains private; public callers cannot bypass challenges.
func controlCandleCollectors(d *Deps) fiber.Handler {
	return func(c *fiber.Ctx) error {
		action := c.Params("action")
		if !oneOf(action, "drain", "resume") {
			return operatorError(c, fiber.StatusNotFound, "unknown_control_operation", "validation", "unsupported collector operation", false)
		}
		var body operatorActionBody
		if strictJSON(c.Body(), &body) != nil || body.RestartMode != "" {
			return operatorError(c, fiber.StatusBadRequest, "invalid_control_request", "validation", "invalid collector request", false)
		}
		binding := OperatorBinding{OperationClass: "ingestion_collectors_" + action, Scope: body.Scope, IdempotencyKey: body.IdempotencyKey}
		requestID, replay, ok := authorizeOperatorOperation(c, d, binding, body.ChallengeID)
		if !ok {
			return nil
		}
		method, suffix := http.MethodPost, action
		if replay != nil {
			requestID = replay.RequestID
			method, suffix = http.MethodGet, "status"
		}
		status, response, err := callCoordinateRetryRust(c.Context(), method, strings.TrimRight(d.RustEngine, "/")+"/internal/candles/collectors/"+suffix, nil)
		// An intent or failed result does not prove delivery to core. Observe
		// first, then retry the same authorized action if its latch is still unmet.
		if replay != nil && replay.ResultClass != "success" && err == nil && status >= 200 && status < 300 {
			var observed struct {
				Paused *bool `json:"paused"`
			}
			if json.Unmarshal(response, &observed) == nil && observed.Paused != nil && *observed.Paused != (action == "drain") {
				status, response, err = callCoordinateRetryRust(c.Context(), http.MethodPost, strings.TrimRight(d.RustEngine, "/")+"/internal/candles/collectors/"+action, nil)
			}
		}
		if err != nil {
			return operatorErrorWithRequest(c, fiber.StatusConflict, "operation_outcome_unknown", "idempotency", "collector outcome unknown; read status", true, requestID)
		}
		if replay == nil || replay.Phase == "intent" || (replay.ResultClass != "success" && status >= 200 && status < 300) {
			result := "success"
			var observed struct {
				Paused *bool `json:"paused"`
			}
			if status < 200 || status >= 300 || json.Unmarshal(response, &observed) != nil || observed.Paused == nil || *observed.Paused != (action == "drain") {
				result = "upstream_failure"
			}
			if err := d.Operator.RecordLedgerResult(operatorPrincipalFrom(c), binding, body.ChallengeID, requestID, result); err != nil {
				return operatorErrorWithRequest(c, fiber.StatusServiceUnavailable, "ledger_result_failed", "storage", "collector result persistence failed", true, requestID)
			}
		}
		c.Set(fiber.HeaderContentType, fiber.MIMEApplicationJSONCharsetUTF8)
		return c.Status(status).Send(response)
	}
}
func getCandleCollectors(d *Deps) fiber.Handler {
	return func(c *fiber.Ctx) error {
		status, response, err := callCoordinateRetryRust(c.Context(), http.MethodGet, strings.TrimRight(d.RustEngine, "/")+"/internal/candles/collectors/status", nil)
		if err != nil {
			return operatorError(c, fiber.StatusServiceUnavailable, "collector_status_unavailable", "availability", "collector status unavailable", true)
		}
		c.Set(fiber.HeaderContentType, fiber.MIMEApplicationJSONCharsetUTF8)
		return c.Status(status).Send(response)
	}
}
