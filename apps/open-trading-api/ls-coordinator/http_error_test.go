package main

import (
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"testing"
)

func TestHTTPErrorEnvelopeFixtures(t *testing.T) {
	for status, code := range map[int]string{
		400: "invalid_request", 404: "not_found", 409: "conflict",
		422: "validation_error", 500: "internal_error",
	} {
		handler := standardizeHTTPErrors(http.HandlerFunc(func(w http.ResponseWriter, _ *http.Request) {
			writeJSON(w, status, map[string]any{"error": "fixture message"})
		}))
		response := httptest.NewRecorder()
		handler.ServeHTTP(response, httptest.NewRequest(http.MethodGet, "/fixture", nil))
		var payload map[string]any
		if err := json.Unmarshal(response.Body.Bytes(), &payload); err != nil {
			t.Fatal(err)
		}
		if payload["code"] != code || payload["message"] != "fixture message" || payload["details"] == nil {
			t.Fatalf("status=%d payload=%#v", status, payload)
		}
	}
}
