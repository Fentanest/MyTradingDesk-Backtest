package handlers

import (
	"errors"
	"strings"

	"github.com/fentanest/mytradingdesk/pkg/svckit/httperr"
	"github.com/gofiber/fiber/v2"
)

// Track 12 standardizes HTTP non-2xx responses at the gateway boundary. The
// only bypass is an explicitly marked broker-origin body whose byte-for-byte
// pass-through is itself a contract; path-wide exemptions were rejected
// because they would also hide local validation and authorization failures.

const preserveBrokerErrorLocal = "track12.preserve-broker-error"

type httpErrorEnvelope struct {
	Code    string `json:"code"`
	Message string `json:"message"`
	Details any    `json:"details"`
}

func errorCodeForStatus(status int) string {
	return httperr.CodeForStatus(status)
}

func errorMessage(details any, status int) string {
	return httperr.Message(details, status)
}

func writeErrorEnvelope(c *fiber.Ctx, status int, message string, details any) error {
	if strings.TrimSpace(message) == "" {
		message = errorMessage(details, status)
	}
	return c.Status(status).JSON(httpErrorEnvelope{
		Code:    errorCodeForStatus(status),
		Message: message,
		Details: details,
	})
}

func preserveBrokerError(c *fiber.Ctx) {
	c.Locals(preserveBrokerErrorLocal, true)
}

func normalizeErrorBody(status int, body []byte) ([]byte, error) {
	return httperr.Normalize(status, body), nil
}

func StandardizeHTTPErrors(c *fiber.Ctx) error {
	if err := c.Next(); err != nil {
		status := fiber.StatusInternalServerError
		message := err.Error()
		var fiberError *fiber.Error
		if errors.As(err, &fiberError) {
			status = fiberError.Code
			message = fiberError.Message
		}
		return writeErrorEnvelope(c, status, message, nil)
	}

	status := c.Response().StatusCode()
	if status < 400 || c.Locals(preserveBrokerErrorLocal) == true {
		return nil
	}
	body, err := normalizeErrorBody(status, c.Response().Body())
	if err != nil {
		return writeErrorEnvelope(c, fiber.StatusInternalServerError, "internal server error", nil)
	}
	c.Response().Header.Del(fiber.HeaderContentLength)
	c.Response().Header.SetContentType(fiber.MIMEApplicationJSONCharsetUTF8)
	c.Response().SetBodyRaw(body)
	return nil
}
