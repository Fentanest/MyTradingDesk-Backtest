package ls

import (
	"bytes"
	"context"
	"crypto/hmac"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"fmt"
	"io"
	"net/http"
	"strings"
	"time"
)

type executeV2Request struct {
	RequestID       string         `json:"request_id"`
	Caller          string         `json:"caller"`
	TR              string         `json:"tr"`
	Lane            string         `json:"lane"`
	LogicalWorkID   string         `json:"logical_work_id"`
	Cursor          string         `json:"cursor,omitempty"`
	Profile         string         `json:"profile"`
	ContinuationKey string         `json:"continuation_key,omitempty"`
	Body            map[string]any `json:"body"`
}

type executeV2Response struct {
	RequestID      string            `json:"request_id"`
	TR             string            `json:"tr"`
	Status         int               `json:"status"`
	Headers        map[string]string `json:"headers"`
	Payload        json.RawMessage   `json:"payload"`
	Result         string            `json:"result"`
	Retryable      bool              `json:"retryable"`
	OutcomeUnknown bool              `json:"outcome_unknown"`
	QueueWaitMS    int64             `json:"queue_wait_ms"`
	BrokerWaitMS   int64             `json:"broker_wait_ms"`
	Attempts       int               `json:"attempts"`
	Error          string            `json:"error"`
}

func (c *Client) sign(body []byte) (string, error) {
	if len(c.coordinatorSecret) < 32 {
		return "", fmt.Errorf("LS coordinator auth secret is unavailable")
	}
	mac := hmac.New(sha256.New, c.coordinatorSecret)
	_, _ = mac.Write(body)
	return hex.EncodeToString(mac.Sum(nil)), nil
}

func (c *Client) executeV2(ctx context.Context, profile, tr, lane, cursor, continuationKey string, body map[string]any) (*executeV2Response, error) {
	if c.coordinatorURL == "" {
		return nil, fmt.Errorf("LS coordinator URL is required; standalone LS REST is disabled")
	}
	requestID := fmt.Sprintf("api-gateway-%d-%d", time.Now().UTC().UnixNano(), c.requestSequence.Add(1))
	logicalWorkID := tr
	if cursor != "" {
		logicalWorkID += ":" + cursor
	}
	encoded, err := json.Marshal(executeV2Request{RequestID: requestID, Caller: "api-gateway", TR: tr, Lane: lane, LogicalWorkID: logicalWorkID, Cursor: cursor, Profile: normalizeProfile(profile), ContinuationKey: continuationKey, Body: body})
	if err != nil {
		return nil, fmt.Errorf("LS coordinator v2 encode: %w", err)
	}
	signature, err := c.sign(encoded)
	if err != nil {
		return nil, err
	}
	order := isLSOrderTR(tr)
	maxAttempts := 3
	if order {
		maxAttempts = 1
	}
	var lastErr error
	for attempt := 1; attempt <= maxAttempts; attempt++ {
		req, err := http.NewRequestWithContext(ctx, http.MethodPost, c.coordinatorURL+"/v2/execute", bytes.NewReader(encoded))
		if err != nil {
			return nil, err
		}
		req.Header.Set("Content-Type", "application/json")
		req.Header.Set("X-LS-Signature", signature)
		resp, err := c.coordinatorHTTP.Do(req)
		if err != nil {
			lastErr = err
			if order {
				return nil, &ResultIndeterminateError{TR: tr, Result: "coordinator_transport_error", Cause: err}
			}
			if attempt < maxAttempts {
				if waitErr := waitLSRetry(ctx, attempt); waitErr != nil {
					return nil, waitErr
				}
				continue
			}
			return nil, fmt.Errorf("LS coordinator v2 execute: %w", err)
		}
		payload, readErr := io.ReadAll(resp.Body)
		_ = resp.Body.Close()
		if readErr != nil {
			lastErr = fmt.Errorf("LS coordinator v2 response read: %w", readErr)
			if order {
				return nil, &ResultIndeterminateError{TR: tr, Result: "coordinator_response_read_error", UpstreamStatus: fmt.Sprintf("%d", resp.StatusCode), Cause: readErr}
			}
			if attempt < maxAttempts {
				if waitErr := waitLSRetry(ctx, attempt); waitErr != nil {
					return nil, waitErr
				}
				continue
			}
			return nil, lastErr
		}
		if resp.StatusCode >= 500 && attempt < maxAttempts && !order {
			lastErr = fmt.Errorf("LS coordinator HTTP %d", resp.StatusCode)
			if waitErr := waitLSRetry(ctx, attempt); waitErr != nil {
				return nil, waitErr
			}
			continue
		}
		if resp.StatusCode < 200 || resp.StatusCode >= 300 {
			return nil, fmt.Errorf("LS coordinator v2 rejected %s: status=%d body=%s", tr, resp.StatusCode, strings.TrimSpace(string(payload)))
		}
		var result executeV2Response
		if err := json.Unmarshal(payload, &result); err != nil {
			return nil, fmt.Errorf("LS coordinator v2 decode: %w", err)
		}
		if result.RequestID != requestID || !strings.EqualFold(strings.TrimSpace(result.TR), strings.TrimSpace(tr)) {
			return nil, fmt.Errorf("LS coordinator v2 response correlation mismatch")
		}
		if len(result.Payload) == 0 {
			return nil, fmt.Errorf("LS coordinator v2 response payload is missing")
		}
		if result.OutcomeUnknown {
			return &result, &ResultIndeterminateError{TR: tr, Result: result.Result, UpstreamStatus: fmt.Sprintf("%d", result.Status)}
		}
		return &result, nil
	}
	return nil, fmt.Errorf("LS coordinator v2 retries exhausted: %w", lastErr)
}

func laneForTR(tr string) string {
	upper := strings.ToUpper(strings.TrimSpace(tr))
	if strings.HasPrefix(upper, "CSPAT") || strings.HasPrefix(upper, "COSAT") || strings.HasPrefix(upper, "CSPAQ") || strings.HasPrefix(upper, "COSAQ") || strings.HasPrefix(upper, "COSOQ") || upper == "T0424" || upper == "T0425" {
		return "execution/account-critical"
	}
	return "interactive-market-data"
}
