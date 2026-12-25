// Package httperr implements the common HTTP error response boundary. Only
// non-2xx responses are buffered and normalized; successful responses stream
// through unchanged.
package httperr

import (
	"bytes"
	"encoding/json"
	"net/http"
	"strings"
)

type errorCaptureWriter struct {
	target      http.ResponseWriter
	status      int
	bufferError bool
	body        bytes.Buffer
}

func (w *errorCaptureWriter) Header() http.Header { return w.target.Header() }

func (w *errorCaptureWriter) WriteHeader(status int) {
	if w.status != 0 {
		return
	}
	w.status = status
	w.bufferError = status >= 400
	if !w.bufferError {
		w.target.WriteHeader(status)
	}
}

func (w *errorCaptureWriter) Write(body []byte) (int, error) {
	if w.status == 0 {
		w.WriteHeader(http.StatusOK)
	}
	if w.bufferError {
		return w.body.Write(body)
	}
	return w.target.Write(body)
}

// ErrorCode maps an HTTP status to the stable error code used by the common
// envelope. Unmapped statuses return the empty string.
func ErrorCode(status int) string {
	return map[int]string{
		400: "invalid_request", 401: "unauthorized", 403: "forbidden",
		404: "not_found", 405: "method_not_allowed", 409: "conflict",
		422: "validation_error", 429: "rate_limited", 500: "internal_error",
		502: "upstream_error", 503: "service_unavailable", 504: "upstream_timeout",
	}[status]
}

// CodeForStatus maps an HTTP status to the common envelope error code,
// falling back to "http_error" for unmapped statuses.
func CodeForStatus(status int) string {
	if code := ErrorCode(status); code != "" {
		return code
	}
	return "http_error"
}

// Message extracts the human-readable message from an arbitrary error body
// value. It checks string details, the common message/detail/error keys, and
// the nested error object (message/detail/code). Status 422 has a validation
// fallback; other statuses use http.StatusText and finally "HTTP error".
func Message(details any, status int) string {
	if message, ok := details.(string); ok && strings.TrimSpace(message) != "" {
		return strings.TrimSpace(message)
	}
	if payload, ok := details.(map[string]any); ok {
		for _, key := range []string{"message", "detail", "error"} {
			if message, ok := payload[key].(string); ok && strings.TrimSpace(message) != "" {
				return strings.TrimSpace(message)
			}
		}
		if nested, ok := payload["error"].(map[string]any); ok {
			for _, key := range []string{"message", "detail", "code"} {
				if message, ok := nested[key].(string); ok && strings.TrimSpace(message) != "" {
					return strings.TrimSpace(message)
				}
			}
		}
	}
	if status == http.StatusUnprocessableEntity {
		return "request validation failed"
	}
	if message := http.StatusText(status); message != "" {
		return message
	}
	return "HTTP error"
}

// Normalize converts an arbitrary error body into the common
// {code, message, details} envelope. An already valid envelope is preserved
// byte-for-byte.
func Normalize(status int, raw []byte) []byte {
	code := CodeForStatus(status)
	var details any
	if len(raw) > 0 {
		if err := json.Unmarshal(raw, &details); err != nil {
			details = strings.TrimSpace(string(raw))
		}
	}
	if payload, ok := details.(map[string]any); ok {
		_, hasDetails := payload["details"]
		if code, codeOK := payload["code"].(string); codeOK && strings.TrimSpace(code) != "" {
			if message, messageOK := payload["message"].(string); messageOK && strings.TrimSpace(message) != "" && hasDetails {
				return raw
			}
		}
	}
	normalized, _ := json.Marshal(map[string]any{
		"code": code, "message": Message(details, status), "details": details,
	})
	return normalized
}

// StandardizeHTTPErrors wraps next so that status >= 400 responses are buffered
// and normalized while 2xx/3xx responses stream through unchanged.
func StandardizeHTTPErrors(next http.Handler) http.Handler {
	return http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		capture := &errorCaptureWriter{target: w}
		next.ServeHTTP(capture, r)
		if !capture.bufferError {
			return
		}
		body := Normalize(capture.status, capture.body.Bytes())
		w.Header().Del("Content-Length")
		w.Header().Set("Content-Type", "application/json; charset=utf-8")
		w.WriteHeader(capture.status)
		_, _ = w.Write(body)
	})
}
