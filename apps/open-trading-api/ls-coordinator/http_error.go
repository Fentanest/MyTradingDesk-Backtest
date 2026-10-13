package main

// Track 12 response boundary for this internal HTTP service. Successful broker
// payloads are streamed unchanged; only non-2xx transport errors are buffered
// and normalized.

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

func httpErrorCode(status int) string {
	return map[int]string{
		400: "invalid_request", 401: "unauthorized", 403: "forbidden",
		404: "not_found", 405: "method_not_allowed", 409: "conflict",
		422: "validation_error", 429: "rate_limited", 500: "internal_error",
		502: "upstream_error", 503: "service_unavailable", 504: "upstream_timeout",
	}[status]
}

func normalizeHTTPError(status int, raw []byte) []byte {
	code := httpErrorCode(status)
	if code == "" {
		code = "http_error"
	}
	var details any
	if len(raw) > 0 {
		if err := json.Unmarshal(raw, &details); err != nil {
			details = strings.TrimSpace(string(raw))
		}
	}
	if payload, ok := details.(map[string]any); ok {
		_, hasDetails := payload["details"]
		if _, codeOK := payload["code"].(string); codeOK && hasDetails {
			if message, messageOK := payload["message"].(string); messageOK && strings.TrimSpace(message) != "" {
				return raw
			}
		}
	}
	message := ""
	if payload, ok := details.(map[string]any); ok {
		for _, key := range []string{"message", "detail", "error"} {
			if candidate, ok := payload[key].(string); ok && strings.TrimSpace(candidate) != "" {
				message = strings.TrimSpace(candidate)
				break
			}
		}
	} else if candidate, ok := details.(string); ok {
		message = strings.TrimSpace(candidate)
	}
	if message == "" {
		if status == http.StatusUnprocessableEntity {
			message = "request validation failed"
		} else {
			message = http.StatusText(status)
		}
	}
	normalized, _ := json.Marshal(map[string]any{
		"code": code, "message": message, "details": details,
	})
	return normalized
}

func standardizeHTTPErrors(next http.Handler) http.Handler {
	return http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		capture := &errorCaptureWriter{target: w}
		next.ServeHTTP(capture, r)
		if !capture.bufferError {
			return
		}
		body := normalizeHTTPError(capture.status, capture.body.Bytes())
		w.Header().Del("Content-Length")
		w.Header().Set("Content-Type", "application/json; charset=utf-8")
		w.WriteHeader(capture.status)
		_, _ = w.Write(body)
	})
}
