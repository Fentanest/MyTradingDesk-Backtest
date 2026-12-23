package main

// Track 12 response boundary for this internal HTTP service. Successful broker
// payloads are streamed unchanged; only non-2xx transport errors are buffered
// and normalized.

import (
	"net/http"

	"github.com/fentanest/mytradingdesk/pkg/svckit/httperr"
)

func httpErrorCode(status int) string {
	return httperr.ErrorCode(status)
}

func normalizeHTTPError(status int, raw []byte) []byte {
	return httperr.Normalize(status, raw)
}

func standardizeHTTPErrors(next http.Handler) http.Handler {
	return httperr.StandardizeHTTPErrors(next)
}
