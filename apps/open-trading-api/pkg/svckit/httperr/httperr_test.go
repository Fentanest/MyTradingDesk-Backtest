package httperr

import (
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"testing"
)

func TestErrorCodeMapping(t *testing.T) {
	want := map[int]string{
		400: "invalid_request", 401: "unauthorized", 403: "forbidden",
		404: "not_found", 405: "method_not_allowed", 409: "conflict",
		422: "validation_error", 429: "rate_limited", 500: "internal_error",
		502: "upstream_error", 503: "service_unavailable", 504: "upstream_timeout",
	}
	for status, code := range want {
		if got := ErrorCode(status); got != code {
			t.Fatalf("ErrorCode(%d) = %q, want %q", status, got, code)
		}
	}
	for _, status := range []int{0, 200, 204, 301, 418, 501, 599} {
		if got := ErrorCode(status); got != "" {
			t.Fatalf("ErrorCode(%d) = %q, want empty", status, got)
		}
	}
}

func decodeEnvelope(t *testing.T, raw []byte) map[string]any {
	t.Helper()
	var payload map[string]any
	if err := json.Unmarshal(raw, &payload); err != nil {
		t.Fatalf("invalid envelope %q: %v", raw, err)
	}
	return payload
}

func TestNormalize(t *testing.T) {
	t.Run("empty 400 uses status text", func(t *testing.T) {
		payload := decodeEnvelope(t, Normalize(400, nil))
		if payload["code"] != "invalid_request" || payload["message"] != "Bad Request" {
			t.Fatalf("payload = %#v", payload)
		}
		if _, ok := payload["details"]; !ok {
			t.Fatalf("missing details key: %#v", payload)
		}
		if payload["details"] != nil {
			t.Fatalf("details = %#v, want nil", payload["details"])
		}
	})

	t.Run("empty 422 uses validation message", func(t *testing.T) {
		payload := decodeEnvelope(t, Normalize(422, nil))
		if payload["code"] != "validation_error" || payload["message"] != "request validation failed" {
			t.Fatalf("payload = %#v", payload)
		}
	})

	for status, code := range map[int]string{
		404: "not_found", 409: "conflict", 500: "internal_error", 503: "service_unavailable",
	} {
		payload := decodeEnvelope(t, Normalize(status, []byte(`{"error":"fixture message"}`)))
		if payload["code"] != code || payload["message"] != "fixture message" {
			t.Fatalf("status=%d payload=%#v", status, payload)
		}
		if _, ok := payload["details"].(map[string]any); !ok {
			t.Fatalf("status=%d details=%#v, want object", status, payload["details"])
		}
	}

	t.Run("message detail error precedence", func(t *testing.T) {
		for _, key := range []string{"message", "detail", "error"} {
			raw, _ := json.Marshal(map[string]any{key: "  " + key + " text  "})
			payload := decodeEnvelope(t, Normalize(400, raw))
			if payload["message"] != key+" text" {
				t.Fatalf("key=%s payload=%#v", key, payload)
			}
		}
	})

	t.Run("plain text body", func(t *testing.T) {
		payload := decodeEnvelope(t, Normalize(409, []byte("  conflict happened  ")))
		if payload["code"] != "conflict" || payload["message"] != "conflict happened" {
			t.Fatalf("payload = %#v", payload)
		}
		if payload["details"] != "conflict happened" {
			t.Fatalf("details = %#v", payload["details"])
		}
	})

	t.Run("standardized envelope preserved verbatim", func(t *testing.T) {
		raw := []byte(`{ "code": "custom_code", "message": "kept", "details": {"field": "x"} }`)
		got := Normalize(400, raw)
		if string(got) != string(raw) {
			t.Fatalf("got %q, want %q", got, raw)
		}
	})

	t.Run("standardized shape with empty message is normalized", func(t *testing.T) {
		raw := []byte(`{"code":"custom","message":"  ","details":null}`)
		payload := decodeEnvelope(t, Normalize(400, raw))
		if payload["message"] != "Bad Request" {
			t.Fatalf("payload = %#v", payload)
		}
	})

	t.Run("unmapped status", func(t *testing.T) {
		payload := decodeEnvelope(t, Normalize(418, nil))
		if payload["code"] != "http_error" || payload["message"] != http.StatusText(418) {
			t.Fatalf("payload = %#v", payload)
		}
	})
}

func TestStandardizeHTTPErrors(t *testing.T) {
	t.Run("2xx streams through untouched", func(t *testing.T) {
		handler := StandardizeHTTPErrors(http.HandlerFunc(func(w http.ResponseWriter, _ *http.Request) {
			w.Header().Set("Content-Type", "application/json")
			w.Header().Set("Content-Length", "9")
			w.WriteHeader(200)
			_, _ = w.Write([]byte(`{"ok":1}`))
		}))
		response := httptest.NewRecorder()
		handler.ServeHTTP(response, httptest.NewRequest(http.MethodGet, "/ok", nil))
		if response.Code != 200 {
			t.Fatalf("status = %d, want 200", response.Code)
		}
		if response.Body.String() != `{"ok":1}` {
			t.Fatalf("body = %q", response.Body.String())
		}
		if response.Header().Get("Content-Type") != "application/json" {
			t.Fatalf("Content-Type = %q", response.Header().Get("Content-Type"))
		}
	})

	t.Run("3xx streams through untouched", func(t *testing.T) {
		handler := StandardizeHTTPErrors(http.HandlerFunc(func(w http.ResponseWriter, _ *http.Request) {
			w.Header().Set("Location", "/next")
			w.WriteHeader(302)
		}))
		response := httptest.NewRecorder()
		handler.ServeHTTP(response, httptest.NewRequest(http.MethodGet, "/redirect", nil))
		if response.Code != 302 || response.Header().Get("Location") != "/next" {
			t.Fatalf("status=%d location=%q", response.Code, response.Header().Get("Location"))
		}
	})

	t.Run("implicit 200 write", func(t *testing.T) {
		handler := StandardizeHTTPErrors(http.HandlerFunc(func(w http.ResponseWriter, _ *http.Request) {
			_, _ = w.Write([]byte("hello"))
		}))
		response := httptest.NewRecorder()
		handler.ServeHTTP(response, httptest.NewRequest(http.MethodGet, "/", nil))
		if response.Code != 200 || response.Body.String() != "hello" {
			t.Fatalf("status=%d body=%q", response.Code, response.Body.String())
		}
	})

	t.Run("error response normalized and headers replaced", func(t *testing.T) {
		handler := StandardizeHTTPErrors(http.HandlerFunc(func(w http.ResponseWriter, _ *http.Request) {
			w.Header().Set("Content-Type", "text/plain")
			w.Header().Set("Content-Length", "11")
			w.WriteHeader(400)
			_, _ = w.Write([]byte("plain error"))
		}))
		response := httptest.NewRecorder()
		handler.ServeHTTP(response, httptest.NewRequest(http.MethodGet, "/bad", nil))
		if response.Code != 400 {
			t.Fatalf("status = %d, want 400", response.Code)
		}
		if got := response.Header().Get("Content-Type"); got != "application/json; charset=utf-8" {
			t.Fatalf("Content-Type = %q", got)
		}
		if got := response.Header().Get("Content-Length"); got != "" {
			t.Fatalf("Content-Length = %q, want removed", got)
		}
		payload := decodeEnvelope(t, response.Body.Bytes())
		if payload["code"] != "invalid_request" || payload["message"] != "plain error" {
			t.Fatalf("payload = %#v", payload)
		}
	})

	t.Run("empty 422 normalized", func(t *testing.T) {
		handler := StandardizeHTTPErrors(http.HandlerFunc(func(w http.ResponseWriter, _ *http.Request) {
			w.WriteHeader(422)
		}))
		response := httptest.NewRecorder()
		handler.ServeHTTP(response, httptest.NewRequest(http.MethodPost, "/validate", nil))
		if response.Code != 422 {
			t.Fatalf("status = %d, want 422", response.Code)
		}
		payload := decodeEnvelope(t, response.Body.Bytes())
		if payload["code"] != "validation_error" || payload["message"] != "request validation failed" {
			t.Fatalf("payload = %#v", payload)
		}
	})

	t.Run("503 normalized", func(t *testing.T) {
		handler := StandardizeHTTPErrors(http.HandlerFunc(func(w http.ResponseWriter, _ *http.Request) {
			w.WriteHeader(503)
			_, _ = w.Write([]byte(`{"error":"upstream down"}`))
		}))
		response := httptest.NewRecorder()
		handler.ServeHTTP(response, httptest.NewRequest(http.MethodGet, "/", nil))
		payload := decodeEnvelope(t, response.Body.Bytes())
		if response.Code != 503 || payload["code"] != "service_unavailable" || payload["message"] != "upstream down" {
			t.Fatalf("status=%d payload=%#v", response.Code, payload)
		}
	})

	t.Run("duplicate WriteHeader keeps first status", func(t *testing.T) {
		handler := StandardizeHTTPErrors(http.HandlerFunc(func(w http.ResponseWriter, _ *http.Request) {
			w.WriteHeader(409)
			w.WriteHeader(500)
			_, _ = w.Write([]byte("conflict body"))
		}))
		response := httptest.NewRecorder()
		handler.ServeHTTP(response, httptest.NewRequest(http.MethodGet, "/", nil))
		if response.Code != 409 {
			t.Fatalf("status = %d, want 409", response.Code)
		}
		payload := decodeEnvelope(t, response.Body.Bytes())
		if payload["code"] != "conflict" || payload["message"] != "conflict body" {
			t.Fatalf("payload = %#v", payload)
		}
	})
}

func TestHTTPErrorEnvelopeFixtures(t *testing.T) {
	for status, code := range map[int]string{
		400: "invalid_request", 404: "not_found", 409: "conflict",
		422: "validation_error", 500: "internal_error",
	} {
		handler := StandardizeHTTPErrors(http.HandlerFunc(func(w http.ResponseWriter, _ *http.Request) {
			w.Header().Set("Content-Type", "application/json")
			w.WriteHeader(status)
			_ = json.NewEncoder(w).Encode(map[string]any{"error": "fixture message"})
		}))
		response := httptest.NewRecorder()
		handler.ServeHTTP(response, httptest.NewRequest(http.MethodGet, "/fixture", nil))
		payload := decodeEnvelope(t, response.Body.Bytes())
		if payload["code"] != code || payload["message"] != "fixture message" || payload["details"] == nil {
			t.Fatalf("status=%d payload=%#v", status, payload)
		}
	}
}

func TestCodeForStatusFallback(t *testing.T) {
	if got := CodeForStatus(418); got != "http_error" {
		t.Fatalf("CodeForStatus(418) = %q, want http_error", got)
	}
	if got := CodeForStatus(404); got != "not_found" {
		t.Fatalf("CodeForStatus(404) = %q, want not_found", got)
	}
	for _, status := range []int{0, 200, 301, 418, 599} {
		if got := ErrorCode(status); got != "" {
			t.Fatalf("ErrorCode(%d) = %q, want empty", status, got)
		}
	}
}

func TestMessageExtraction(t *testing.T) {
	cases := []struct {
		name    string
		details any
		status  int
		want    string
	}{
		{"string trimmed", "  hello  ", 400, "hello"},
		{"flat message", map[string]any{"message": " m "}, 400, "m"},
		{"flat detail", map[string]any{"detail": " d "}, 400, "d"},
		{"flat error", map[string]any{"error": " e "}, 400, "e"},
		{"nested message", map[string]any{"error": map[string]any{"message": " nested msg "}}, 400, "nested msg"},
		{"nested detail", map[string]any{"error": map[string]any{"detail": " nested detail "}}, 400, "nested detail"},
		{"nested code", map[string]any{"error": map[string]any{"code": " invalid_query "}}, 400, "invalid_query"},
		{"422 fallback", map[string]any{}, 422, "request validation failed"},
		{"status text", map[string]any{}, 400, "Bad Request"},
		{"no status text", map[string]any{}, 599, "HTTP error"},
		{"nil details", nil, 503, "Service Unavailable"},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			if got := Message(tc.details, tc.status); got != tc.want {
				t.Fatalf("Message(%#v, %d) = %q, want %q", tc.details, tc.status, got, tc.want)
			}
		})
	}
}

func TestNormalizeTrimsCodeAndHandlesNestedError(t *testing.T) {
	raw := []byte(`{"code":"   ","message":"x","details":{}}`)
	payload := decodeEnvelope(t, Normalize(400, raw))
	if payload["code"] != "invalid_request" || payload["message"] != "x" {
		t.Fatalf("payload = %#v", payload)
	}

	nested := []byte(`{"error":{"code":"invalid_query","message":"bad query"}}`)
	payload = decodeEnvelope(t, Normalize(400, nested))
	if payload["message"] != "bad query" || payload["code"] != "invalid_request" {
		t.Fatalf("nested payload = %#v", payload)
	}

	unmapped := decodeEnvelope(t, Normalize(599, nil))
	if unmapped["code"] != "http_error" || unmapped["message"] != "HTTP error" {
		t.Fatalf("unmapped payload = %#v", unmapped)
	}
}
