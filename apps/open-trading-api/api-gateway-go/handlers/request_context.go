package handlers

import (
	"strings"

	profilex "github.com/fentanest/mytradingdesk/pkg/svckit/profile"
	"github.com/gofiber/fiber/v2"
)

// mode extracts the trading mode from query or defaults to production.
func mode(c *fiber.Ctx) string {
	m, _ := requestedTradeMode(c)
	return m
}

// user extracts the logical user-id from a header. Default "default".
// Multi-account support per implementation_plan §3 Phase 1.
func user(c *fiber.Ctx) string {
	u := c.Get("X-User-Id")
	if u == "" {
		return "default"
	}
	// Auth state retains this logical user ID as a map key.
	return strings.Clone(u)
}

func errJSON(c *fiber.Ctx, status int, message string) error {
	return writeErrorEnvelope(c, status, message, nil)
}

// requestedTradeMode는 RejectLegacyTradeMode를 통과한 요청만 받는다. 거래
// 모드는 prod 하나이며 명시 여부와 무관하게 다른 세션 상태로 대체하지 않는다.
func requestedTradeMode(c *fiber.Ctx) (string, bool) {
	return "prod", true
}

// RejectLegacyTradeMode rejects the retired broker mock-account selector before
// any handler can obtain a KIS token. Watch-bot dry-run uses execution_profile
// and workspace_kind instead, so it remains a separate contract.
func RejectLegacyTradeMode(c *fiber.Ctx) error {
	if profilex.HasLegacyTradeMode(c.Get("X-Trade-Mode"), c.Query("mode")) {
		return errJSON(c, fiber.StatusBadRequest, "broker paper mode is disabled; X-Trade-Mode/mode must be prod")
	}
	return c.Next()
}
