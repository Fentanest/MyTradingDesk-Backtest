package handlers

import (
	"crypto/rand"
	"encoding/hex"
	"encoding/json"
	"fmt"
	"net/http"
	"regexp"
	"strings"
	"time"

	"github.com/gofiber/fiber/v2"
)

const (
	mutationTraceIDHeader   = "X-Trace-Id"
	mutationTraceIDLocalKey = "mutation-trace-id"
)

var mutationUpstreamStatusPattern = regexp.MustCompile(`status=(\d{3})`)

type mutationDiagnostic struct {
	ErrorCode      string
	Retryable      bool
	Hint           string
	UpstreamStatus string
}

func ensureMutationTraceID(c *fiber.Ctx) string {
	if c == nil {
		return generateMutationTraceID()
	}
	if existing := strings.TrimSpace(asString(c.Locals(mutationTraceIDLocalKey))); existing != "" {
		c.Set(mutationTraceIDHeader, existing)
		return existing
	}
	if header := strings.TrimSpace(c.Get(mutationTraceIDHeader)); header != "" {
		c.Locals(mutationTraceIDLocalKey, header)
		c.Set(mutationTraceIDHeader, header)
		return header
	}
	traceID := generateMutationTraceID()
	c.Locals(mutationTraceIDLocalKey, traceID)
	c.Set(mutationTraceIDHeader, traceID)
	return traceID
}

func generateMutationTraceID() string {
	buf := make([]byte, 8)
	if _, err := rand.Read(buf); err == nil {
		return "mut-" + hex.EncodeToString(buf)
	}
	return fmt.Sprintf("mut-%d", time.Now().UnixNano())
}

func classifyMutation(status int, message string) mutationDiagnostic {
	lower := strings.ToLower(strings.TrimSpace(message))
	diag := mutationDiagnostic{
		ErrorCode: "mutation_failed",
		Retryable: false,
	}

	switch {
	case status == fiber.StatusBadRequest || strings.Contains(lower, "invalid json body"):
		diag.ErrorCode = "invalid_request"
		diag.Hint = "주문 요청 필드와 값 형식을 다시 확인해 주세요."
	case status == fiber.StatusForbidden:
		diag.ErrorCode = "confirmation_required"
		diag.Hint = "실전 주문/취소는 확인 헤더 또는 UI 확인 절차를 다시 확인해 주세요."
	case strings.Contains(lower, "upstream not configured") || strings.Contains(lower, "kis environment not loaded"):
		diag.ErrorCode = "upstream_not_configured"
		diag.Hint = "Rust core-engine 또는 KIS 환경설정이 정상 로딩됐는지 확인해 주세요."
	case strings.Contains(lower, "msg_cd=egw00201") || strings.Contains(lower, "초당 거래건수를 초과") || strings.Contains(lower, "failed after retries"):
		diag.ErrorCode = "upstream_rate_limited"
		diag.Retryable = true
		diag.Hint = "KIS 주문 호출 한도에 걸렸을 수 있습니다. 잠시 후 다시 시도해 주세요."
	case strings.Contains(lower, "generic order request") ||
		strings.Contains(lower, "client.timeout exceeded") ||
		strings.Contains(lower, "context deadline exceeded") ||
		strings.Contains(lower, "connection refused") ||
		strings.Contains(lower, "dial tcp") ||
		strings.Contains(lower, "eof"):
		diag.ErrorCode = "upstream_unreachable"
		diag.Retryable = true
		diag.Hint = "KIS upstream 또는 core-engine 연결 상태를 확인한 뒤 다시 시도해 주세요."
	case status == fiber.StatusBadGateway:
		diag.ErrorCode = "upstream_unreachable"
		diag.Retryable = true
		diag.Hint = "주문 upstream(core-engine / broker bridge) 상태를 확인한 뒤 다시 시도해 주세요."
	}

	if match := mutationUpstreamStatusPattern.FindStringSubmatch(message); len(match) == 2 {
		diag.UpstreamStatus = match[1]
		switch match[1] {
		case "429":
			diag.ErrorCode = "upstream_rate_limited"
			diag.Retryable = true
			if diag.Hint == "" {
				diag.Hint = "KIS 주문 호출 한도 또는 일시적인 제한일 수 있습니다. 잠시 후 다시 시도해 주세요."
			}
		case "500", "502", "503", "504":
			diag.ErrorCode = "upstream_unreachable"
			diag.Retryable = true
			if diag.Hint == "" {
				diag.Hint = fmt.Sprintf("KIS upstream returned HTTP %s. 잠시 후 다시 시도해 주세요.", match[1])
			}
		default:
			diag.ErrorCode = "upstream_rejected"
			diag.Retryable = false
			if diag.Hint == "" {
				diag.Hint = "브로커 upstream이 요청을 거절했습니다. 주문 파라미터, 장상태, 계좌 권한을 확인해 주세요."
			}
		}
	}

	return diag
}

func buildMutationPayload(status int, message, traceID string) fiber.Map {
	diag := classifyMutation(status, message)
	payload := fiber.Map{
		"status":     "error",
		"message":    message,
		"error_code": diag.ErrorCode,
		"retryable":  diag.Retryable,
		"trace_id":   traceID,
	}
	if diag.Hint != "" {
		payload["hint"] = diag.Hint
	}
	if diag.UpstreamStatus != "" {
		payload["upstream_status"] = diag.UpstreamStatus
	}
	return payload
}

func normalizeMutationPayloadBytes(body []byte, status int, traceID string) []byte {
	var payload map[string]any
	if err := json.Unmarshal(body, &payload); err != nil {
		return body
	}
	if strings.TrimSpace(asString(payload["status"])) != "error" && status < http.StatusBadRequest {
		return body
	}

	message := strings.TrimSpace(firstNonEmpty(payload, "message", "detail", "error"))
	if message == "" {
		message = "unknown mutation error"
	}
	diag := classifyMutation(status, message)
	payload["status"] = "error"
	payload["message"] = message
	payload["error_code"] = diag.ErrorCode
	payload["retryable"] = diag.Retryable
	payload["trace_id"] = traceID
	if diag.Hint != "" {
		payload["hint"] = diag.Hint
	}
	if diag.UpstreamStatus != "" {
		payload["upstream_status"] = diag.UpstreamStatus
	}

	normalized, err := json.Marshal(payload)
	if err != nil {
		return body
	}
	return normalized
}

func mutationCallSucceeded(status int, body []byte) bool {
	if status >= http.StatusBadRequest {
		return false
	}
	var payload map[string]any
	if err := json.Unmarshal(body, &payload); err != nil {
		return true
	}
	if strings.EqualFold(asString(payload["status"]), "error") {
		return false
	}
	if success, ok := payload["success"].(bool); ok && !success {
		return false
	}
	return true
}

func mutationAuditRequestSnapshot(payload map[string]any) map[string]any {
	if payload == nil {
		return nil
	}
	snapshot := map[string]any{}
	copyIfPresent(snapshot, "stock_code", payload, "stock_code", "code", "PDNO")
	copyIfPresent(snapshot, "exchange", payload, "exchange", "OVRS_EXCG_CD")
	copyIfPresent(snapshot, "action", payload, "action", "side", "ord_dv", "order_dv")
	copyIfPresent(snapshot, "quantity", payload, "quantity", "qty", "ORD_QTY", "FT_ORD_QTY")
	copyIfPresent(snapshot, "price", payload, "price", "OVRS_ORD_UNPR", "FT_ORD_UNPR3")
	copyIfPresent(snapshot, "order_no", payload, "order_no", "ORGN_ODNO")
	copyIfPresent(snapshot, "reserved_order_no", payload, "OVRS_RSVN_ODNO")
	copyIfPresent(snapshot, "revise_cancel_code", payload, "rvse_cncl_dvsn_cd", "RVSE_CNCL_DVSN_CD")
	copyIfPresent(snapshot, "mode", payload, "mode")
	copyIfPresent(snapshot, "dry_run", payload, "dry_run")
	copyIfPresent(snapshot, "api_url", payload, "api_url")
	copyIfPresent(snapshot, "tr_id_real", payload, "tr_id_real")
	copyIfPresent(snapshot, "tr_id_paper", payload, "tr_id_paper")
	if len(snapshot) == 0 {
		return nil
	}
	return snapshot
}

func mutationAuditResponseSnapshot(status int, body []byte) map[string]any {
	snapshot := map[string]any{
		"http_status": status,
	}
	var payload map[string]any
	if err := json.Unmarshal(body, &payload); err != nil {
		if text := strings.TrimSpace(string(body)); text != "" {
			snapshot["raw"] = text
		}
		return snapshot
	}

	copyIfPresent(snapshot, "status", payload, "status")
	copyIfPresent(snapshot, "message", payload, "message")
	copyIfPresent(snapshot, "error_code", payload, "error_code")
	copyIfPresent(snapshot, "retryable", payload, "retryable")
	copyIfPresent(snapshot, "hint", payload, "hint")
	copyIfPresent(snapshot, "trace_id", payload, "trace_id")
	copyIfPresent(snapshot, "upstream_status", payload, "upstream_status")
	copyIfPresent(snapshot, "tr_id", payload, "tr_id")
	copyIfPresent(snapshot, "dry_run", payload, "dry_run")

	if data := asMap(payload["data"]); data != nil {
		copyIfPresent(snapshot, "order_id", data, "order_id", "ODNO", "odno")
		copyIfPresent(snapshot, "data_status", data, "status")
		copyIfPresent(snapshot, "org_no", data, "KRX_FWDG_ORD_ORGNO", "krx_fwdg_ord_orgno")
	}

	if kisRaw := asMap(payload["kis_raw"]); kisRaw != nil {
		copyIfPresent(snapshot, "kis_message", kisRaw, "msg1")
		copyIfPresent(snapshot, "kis_msg_code", kisRaw, "msg_cd")
		copyIfPresent(snapshot, "kis_rt_code", kisRaw, "rt_cd")
		if output := asMap(kisRaw["output"]); output != nil {
			copyIfPresent(snapshot, "order_id", output, "ODNO", "odno")
			copyIfPresent(snapshot, "org_no", output, "KRX_FWDG_ORD_ORGNO", "krx_fwdg_ord_orgno")
		}
	}

	if kis := asMap(payload["kis"]); kis != nil {
		copyIfPresent(snapshot, "kis_message", kis, "msg1")
		copyIfPresent(snapshot, "kis_msg_code", kis, "msg_cd")
		copyIfPresent(snapshot, "kis_rt_code", kis, "rt_cd")
		if output := asMap(kis["output"]); output != nil {
			copyIfPresent(snapshot, "order_id", output, "ODNO", "odno")
			copyIfPresent(snapshot, "org_no", output, "KRX_FWDG_ORD_ORGNO", "krx_fwdg_ord_orgno")
		}
	}

	return snapshot
}

func copyIfPresent(dst map[string]any, dstKey string, src map[string]any, srcKeys ...string) {
	if dst == nil || src == nil {
		return
	}
	for _, key := range srcKeys {
		if value, ok := src[key]; ok && hasMeaningfulMutationValue(value) {
			dst[dstKey] = value
			return
		}
	}
}

func hasMeaningfulMutationValue(value any) bool {
	switch typed := value.(type) {
	case nil:
		return false
	case string:
		return strings.TrimSpace(typed) != ""
	default:
		return true
	}
}
