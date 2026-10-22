package handlers

import (
	"crypto/rand"
	"encoding/hex"
	"fmt"
	"strings"
	"time"

	"github.com/gofiber/fiber/v2"
)

const (
	mutationTraceIDHeader   = "X-Trace-Id"
	mutationTraceIDLocalKey = "mutation-trace-id"
)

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
