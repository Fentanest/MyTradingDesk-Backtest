package handlers

import (
	"crypto/sha256"
	"fmt"
	"github.com/gofiber/fiber/v2"
)

func privateHaltReady(d *Deps) fiber.Handler {
	return func(c *fiber.Ctx) error {
		if d == nil || d.KIS == nil || d.KIS.HaltStatusReady(c.Context()) != nil {
			return errJSON(c, 503, "KIS halt status unavailable")
		}
		return c.JSON(fiber.Map{"ready": true})
	}
}

func privateHaltStatus(d *Deps) fiber.Handler {
	return func(c *fiber.Ctx) error {
		symbol := c.Params("symbol")
		if len(symbol) != 6 {
			return errJSON(c, 400, "invalid status symbol")
		}
		for _, ch := range symbol {
			if !(ch >= '0' && ch <= '9' || ch >= 'A' && ch <= 'Z') {
				return errJSON(c, 400, "invalid status symbol")
			}
		}
		if d == nil || d.KIS == nil {
			return errJSON(c, 503, "KIS halt status unavailable")
		}
		raw, err := d.KIS.HaltStatus(c.Context(), symbol)
		if err != nil {
			return errJSON(c, 503, "KIS halt status unverified")
		}
		return c.JSON(fiber.Map{"raw_response": string(raw), "response_sha256": fmt.Sprintf("%x", sha256.Sum256(raw)),
			"request": fiber.Map{"tr_id": "FHKST01010100", "symbol": symbol, "venue": "J"}})
	}
}
