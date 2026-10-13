package handlers

import (
	"encoding/json"
	"errors"
	"github.com/gofiber/fiber/v2"
	"net/http"
	"strings"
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
	switch status {
	case fiber.StatusBadRequest:
		return "invalid_request"
	case fiber.StatusUnauthorized:
		return "unauthorized"
	case fiber.StatusForbidden:
		return "forbidden"
	case fiber.StatusNotFound:
		return "not_found"
	case fiber.StatusMethodNotAllowed:
		return "method_not_allowed"
	case fiber.StatusConflict:
		return "conflict"
	case fiber.StatusUnprocessableEntity:
		return "validation_error"
	case fiber.StatusTooManyRequests:
		return "rate_limited"
	case fiber.StatusInternalServerError:
		return "internal_error"
	case fiber.StatusBadGateway:
		return "upstream_error"
	case fiber.StatusServiceUnavailable:
		return "service_unavailable"
	case fiber.StatusGatewayTimeout:
		return "upstream_timeout"
	default:
		return "http_error"
	}
}

func errorMessage(details any, status int) string {
	if message, ok := details.(string); ok && strings.TrimSpace(message) != "" {
		return strings.TrimSpace(message)
	}
	if payload, ok := details.(map[string]any); ok {
		for _, key := range []string{"message", "detail", "error"} {
			if message, ok := payload[key].(string); ok && strings.TrimSpace(message) != "" {
				return strings.TrimSpace(message)
			}
		}
	}
	if status == fiber.StatusUnprocessableEntity {
		return "request validation failed"
	}
	if message := http.StatusText(status); message != "" {
		return message
	}
	return "HTTP error"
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
	var details any
	if len(body) > 0 {
		if err := json.Unmarshal(body, &details); err != nil {
			details = strings.TrimSpace(string(body))
		}
	}
	if payload, ok := details.(map[string]any); ok {
		_, hasDetails := payload["details"]
		if code, codeOK := payload["code"].(string); codeOK && strings.TrimSpace(code) != "" {
			if message, messageOK := payload["message"].(string); messageOK && strings.TrimSpace(message) != "" && hasDetails {
				return body, nil
			}
		}
	}
	return json.Marshal(httpErrorEnvelope{
		Code:    errorCodeForStatus(status),
		Message: errorMessage(details, status),
		Details: details,
	})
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

func (e brokerMutationError) Error() string { return e.err.Error() }

func (e brokerMutationError) Unwrap() error { return e.err }

func asMutationError(err error) error { return brokerMutationError{err: err} }

func formatBrokerErr(c *fiber.Ctx, err error) error {
	if response, ok := maybeLSResultIndeterminateJSON(c, err); ok {
		return response
	}
	var me brokerMutationError
	if errors.As(err, &me) {
		return mutateErrJSON(c, me.err)
	}
	return errJSON(c, brokerErrorStatus(err), err.Error())
}

func brokerErrorStatus(err error) int {
	var fe *fiber.Error
	if errors.As(err, &fe) {
		return fe.Code
	}
	return fiber.StatusBadGateway
}

type brokerMutationError struct{ err error }
