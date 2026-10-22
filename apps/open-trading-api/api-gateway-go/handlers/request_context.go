package handlers

import (
	"strings"

	"github.com/gofiber/fiber/v2"
)

// mode extracts the trading mode from query or defaults to production.
func mode(c *fiber.Ctx) string {
	m, _ := requestedTradeMode(c)
	return m
}

// user extracts the logical user-id from a header. Default "default".
func user(c *fiber.Ctx) string {
	u := c.Get("X-User-Id")
	if u == "" {
		return "default"
	}
	return u
}

func errJSON(c *fiber.Ctx, status int, message string) error {
	return writeErrorEnvelope(c, status, message, nil)
}

func requestedTradeMode(c *fiber.Ctx) (string, bool) {
	return "prod", true
}

func RejectLegacyTradeMode(c *fiber.Ctx) error {
	for _, candidate := range []string{c.Get("X-Trade-Mode"), c.Query("mode")} {
		if strings.TrimSpace(candidate) != "" && !strings.EqualFold(strings.TrimSpace(candidate), "prod") {
			return errJSON(c, fiber.StatusBadRequest, "broker paper mode is disabled; X-Trade-Mode/mode must be prod")
		}
	}
	return c.Next()
}
