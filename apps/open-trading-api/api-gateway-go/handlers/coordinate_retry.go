package handlers

// N7-§9-R public protection boundary. Only one L-issued coordinate descriptor
// can cross this route. The operator intent is fsynced before the fixed Rust
// upstream is called; communication ambiguity is recovered with a read-only
// operation digest lookup rather than creating another command.

import (
	"bytes"
	"context"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"net/http"
	"net/url"
	"strings"
	"time"

	"github.com/gofiber/fiber/v2"
)

const coordinateRetryResponseCap = 1 << 20

type coordinateRetryBody struct {
	SchemaVersion      uint32 `json:"schema_version"`
	Owner              string `json:"owner"`
	OriginCampaignID   string `json:"origin_campaign_id"`
	CoordinateID       string `json:"coordinate_id"`
	CoordinateRevision string `json:"coordinate_revision"`
	SnapshotID         string `json:"snapshot_id"`
	IdempotencyKey     string `json:"idempotency_key"`
	ChallengeID        string `json:"challenge_id"`
}

type internalCoordinateRetry struct {
	SchemaVersion      uint32 `json:"schema_version"`
	Owner              string `json:"owner"`
	OriginCampaignID   string `json:"origin_campaign_id"`
	CoordinateID       string `json:"coordinate_id"`
	CoordinateRevision string `json:"coordinate_revision"`
	SnapshotID         string `json:"snapshot_id"`
	OperatorRequestID  string `json:"operator_request_id"`
	PrincipalDigest    string `json:"principal_digest"`
	IdempotencyDigest  string `json:"idempotency_digest"`
	PayloadDigest      string `json:"payload_digest"`
	OperationDigest    string `json:"operation_digest"`
}

func strictJSON(body []byte, target any) error {
	decoder := json.NewDecoder(bytes.NewReader(body))
	decoder.DisallowUnknownFields()
	if err := decoder.Decode(target); err != nil {
		return err
	}
	var trailing any
	if err := decoder.Decode(&trailing); !errors.Is(err, io.EOF) {
		return errors.New("trailing JSON value")
	}
	return nil
}

func coordinateRetryTupleHash(action, owner, origin, coordinate, revision string) string {
	encoded, _ := json.Marshal([]any{"n7-coordinate-retry.v1", action, owner, origin, coordinate, revision})
	hash := sha256.Sum256(encoded)
	return hex.EncodeToString(hash[:])
}

func coordinateRetryPayloadHash(body coordinateRetryBody) string {
	encoded, _ := json.Marshal([]any{"n7-coordinate-retry.v1", body.SchemaVersion, body.Owner, body.OriginCampaignID, body.CoordinateID, body.CoordinateRevision, body.SnapshotID})
	hash := sha256.Sum256(encoded)
	return hex.EncodeToString(hash[:])
}

func validCoordinateRetryBody(body coordinateRetryBody) bool {
	return body.SchemaVersion == 1 && oneOf(body.Owner, "kr_incremental", "us_incremental", "us_period_incremental") &&
		operatorCoordinateRef.MatchString("retry1:"+strings.TrimPrefix(body.CoordinateID, "coord1:")) && strings.HasPrefix(body.CoordinateID, "coord1:") && len(body.CoordinateID) == 71 &&
		operatorCoordinateRef.MatchString("retry1:"+strings.TrimPrefix(body.CoordinateRevision, "rev1:")) && strings.HasPrefix(body.CoordinateRevision, "rev1:") && len(body.CoordinateRevision) == 69 &&
		body.OriginCampaignID != "" && len(body.OriginCampaignID) <= 128 && body.SnapshotID != "" && len(body.SnapshotID) <= 4096
}

func registerCoordinateRetryRoutes(g fiber.Router, d *Deps) {
	g.Post("/candle-ingestion/coordinate-retries", postCoordinateRetry(d))
	g.Get("/candle-ingestion/coordinate-retries/:retry_id", getCoordinateRetry(d))
}

func postCoordinateRetry(d *Deps) fiber.Handler {
	return func(c *fiber.Ctx) error {
		if d == nil || d.Operator == nil {
			return operatorError(c, fiber.StatusServiceUnavailable, "operator_unavailable", "availability", "operator control is unavailable", true)
		}
		var body coordinateRetryBody
		if strictJSON(c.Body(), &body) != nil || !validCoordinateRetryBody(body) {
			return operatorError(c, fiber.StatusBadRequest, "invalid_retry_request", "validation", "coordinate retry request is invalid", false)
		}
		coordinateRef := "retry1:" + coordinateRetryTupleHash("coordinate_retry", body.Owner, body.OriginCampaignID, body.CoordinateID, body.CoordinateRevision)
		binding := OperatorBinding{OperationClass: "ingestion_coordinate_retry", Scope: OperatorScope{CoordinateRef: coordinateRef}, IdempotencyKey: body.IdempotencyKey}
		requestID, replay, ok := authorizeOperatorOperation(c, d, binding, body.ChallengeID)
		if !ok {
			return nil
		}
		principal := operatorPrincipalFrom(c)
		normalized, _ := binding.normalized()
		operationDigest := normalized.fingerprint(principal)
		internal := internalCoordinateRetry{
			SchemaVersion: body.SchemaVersion, Owner: body.Owner, OriginCampaignID: body.OriginCampaignID,
			CoordinateID: body.CoordinateID, CoordinateRevision: body.CoordinateRevision, SnapshotID: body.SnapshotID,
			OperatorRequestID: requestID, PrincipalDigest: digestString(principal), IdempotencyDigest: digestString(body.IdempotencyKey),
			PayloadDigest: coordinateRetryPayloadHash(body), OperationDigest: operationDigest,
		}
		var status int
		var response []byte
		var err error
		if replay != nil {
			requestID = replay.RequestID
			status, response, err = callCoordinateRetryLookup(c.Context(), d.RustEngine, operationDigest)
		} else {
			status, response, err = callCoordinateRetryPost(c.Context(), d.RustEngine, internal)
			if err != nil {
				status, response, err = callCoordinateRetryLookup(c.Context(), d.RustEngine, operationDigest)
			}
		}
		if err != nil || status == fiber.StatusNotFound {
			return operatorErrorWithRequest(c, fiber.StatusConflict, "operation_outcome_unknown", "idempotency", "durable retry outcome is unknown", true, requestID)
		}
		resultClass := "success"
		if status < 200 || status >= 300 {
			resultClass = "upstream_failure"
		}
		if replay == nil || replay.Phase == "intent" {
			if err := d.Operator.RecordLedgerResult(principal, binding, body.ChallengeID, requestID, resultClass); err != nil {
				return operatorErrorWithRequest(c, fiber.StatusServiceUnavailable, "ledger_result_failed", "storage", "operation result could not be durably recorded", true, requestID)
			}
		}
		c.Set(fiber.HeaderContentType, fiber.MIMEApplicationJSONCharsetUTF8)
		return c.Status(status).Send(response)
	}
}

func getCoordinateRetry(d *Deps) fiber.Handler {
	return func(c *fiber.Ctx) error {
		retryID := strings.TrimSpace(c.Params("retry_id"))
		if retryID == "" || len(retryID) > 128 || !operatorSafePart.MatchString(retryID) {
			return operatorError(c, fiber.StatusBadRequest, "invalid_retry_id", "validation", "retry id is invalid", false)
		}
		status, response, err := callCoordinateRetryGet(c.Context(), d.RustEngine, retryID)
		if err != nil {
			return operatorError(c, fiber.StatusServiceUnavailable, "retry_status_unavailable", "availability", "retry status is unavailable", true)
		}
		c.Set(fiber.HeaderContentType, fiber.MIMEApplicationJSONCharsetUTF8)
		return c.Status(status).Send(response)
	}
}

func callCoordinateRetryPost(parent context.Context, baseURL string, body internalCoordinateRetry) (int, []byte, error) {
	encoded, err := json.Marshal(body)
	if err != nil {
		return 0, nil, err
	}
	return callCoordinateRetryRust(parent, http.MethodPost, strings.TrimRight(baseURL, "/")+"/internal/candles/ingestion/coordinate-retries", encoded)
}

func callCoordinateRetryLookup(parent context.Context, baseURL, operationDigest string) (int, []byte, error) {
	return callCoordinateRetryGet(parent, baseURL, "operation1:"+operationDigest)
}

func callCoordinateRetryGet(parent context.Context, baseURL, retryID string) (int, []byte, error) {
	return callCoordinateRetryRust(parent, http.MethodGet, strings.TrimRight(baseURL, "/")+"/internal/candles/ingestion/coordinate-retries/"+url.PathEscape(retryID), nil)
}

func callCoordinateRetryRust(parent context.Context, method, target string, body []byte) (int, []byte, error) {
	// An empty RustEngine base yields a relative "/internal/..." target; reject
	// anything that is not an absolute http(s) URL before it can be dialed.
	target = strings.TrimSpace(target)
	if !strings.HasPrefix(target, "http://") && !strings.HasPrefix(target, "https://") {
		return 0, nil, errors.New("rust engine unavailable")
	}
	ctx, cancel := context.WithTimeout(parent, 15*time.Second)
	defer cancel()
	request, err := http.NewRequestWithContext(ctx, method, target, bytes.NewReader(body))
	if err != nil {
		return 0, nil, err
	}
	if method == http.MethodPost {
		request.Header.Set(fiber.HeaderContentType, fiber.MIMEApplicationJSON)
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
		return 0, nil, errors.New("retry response too large")
	}
	var envelope map[string]any
	if json.Unmarshal(payload, &envelope) != nil || envelope == nil {
		return 0, nil, fmt.Errorf("invalid retry response")
	}
	return response.StatusCode, payload, nil
}
