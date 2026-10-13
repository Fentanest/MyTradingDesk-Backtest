package handlers

import (
	"strings"

	"github.com/gofiber/fiber/v2"
)

func requireLiveOrderConfirmation(c *fiber.Ctx) error {
	if mode(c) != "prod" {
		return nil
	}
	if strings.EqualFold(strings.TrimSpace(c.Get("X-Confirm-Live")), "yes") {
		return nil
	}
	// errJSON writes the response and returns nil. Returning it here used to let
	// callers continue into the broker after a nominal 403, where a later session
	// guard happened to mask the bug outside market hours. Return a real error so
	// every `if err != nil { return err }` call site terminates immediately.
	return fiber.NewError(fiber.StatusForbidden, "live orders require X-Confirm-Live: yes")
}
