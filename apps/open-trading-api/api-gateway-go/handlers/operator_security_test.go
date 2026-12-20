package handlers

import (
	"bytes"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"regexp"
	"strconv"
	"strings"
	"sync"
	"sync/atomic"
	"testing"
	"time"

	"github.com/gofiber/fiber/v2"
)

func newTestOperatorControl(t *testing.T) (*OperatorControl, string) {
	t.Helper()
	root := t.TempDir()
	tokenPath := filepath.Join(root, "secrets", "operator-token")
	if err := os.MkdirAll(filepath.Dir(tokenPath), 0o750); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(tokenPath, []byte(strings.Repeat("a", 64)), 0o640); err != nil {
		t.Fatal(err)
	}
	return NewOperatorControl(tokenPath, filepath.Join(root, "data")), tokenPath
}

func withLocalAutoOpsMode(t *testing.T) {
	t.Helper()
	t.Setenv("MTD_ADMIN_PASSWORD", "")
}

func opsSessionTestApp(control *OperatorControl, deps *Deps) *fiber.App {
	if deps.Operator == nil {
		deps.Operator = control
	}
	app := fiber.New()
	registerOperatorSessionRoutes(app.Group("/api/system"), deps)
	RegisterSystemOps(app.Group("/api/system/ops", control.RequireOperator), deps)
	return app
}

func doOpsSessionRequest(
	t *testing.T,
	app *fiber.App,
	method, path, host string,
	body []byte,
	headers map[string]string,
) (*http.Response, []byte) {
	t.Helper()
	var reader io.Reader
	if body != nil {
		reader = bytes.NewReader(body)
	}
	request := httptest.NewRequest(method, path, reader)
	if host != "" {
		request.Host = host
	}
	hasContentType := false
	for key, value := range headers {
		request.Header.Set(key, value)
		if strings.EqualFold(key, fiber.HeaderContentType) {
			hasContentType = true
		}
	}
	if body != nil && !hasContentType {
		request.Header.Set(fiber.HeaderContentType, fiber.MIMEApplicationJSON)
	}
	response, err := app.Test(request, -1)
	if err != nil {
		t.Fatal(err)
	}
	payload, err := io.ReadAll(response.Body)
	_ = response.Body.Close()
	if err != nil {
		t.Fatal(err)
	}
	return response, payload
}

func decodeOpsSessionJSON(t *testing.T, body []byte) map[string]any {
	t.Helper()
	var payload map[string]any
	if err := json.Unmarshal(body, &payload); err != nil {
		t.Fatalf("decode response %q: %v", body, err)
	}
	return payload
}

func sessionCookieFromResponse(t *testing.T, response *http.Response) *http.Cookie {
	t.Helper()
	for _, cookie := range response.Cookies() {
		if cookie.Name == operatorSessionCookieName {
			return cookie
		}
	}
	t.Fatalf("mtd_ops_session cookie missing: set-cookie=%v", response.Header.Values("Set-Cookie"))
	return nil
}

func issueOpsSessionCookie(t *testing.T, app *fiber.App, extraHeaders map[string]string) (*http.Cookie, map[string]any) {
	t.Helper()
	headers := map[string]string{operatorCSRFHeader: "1"}
	for key, value := range extraHeaders {
		headers[key] = value
	}
	response, body := doOpsSessionRequest(t, app, http.MethodPost, "/api/system/ops-session", "localhost:8081", nil, headers)
	if response.StatusCode != http.StatusOK {
		t.Fatalf("ops-session status=%d body=%s", response.StatusCode, body)
	}
	return sessionCookieFromResponse(t, response), decodeOpsSessionJSON(t, body)
}

func cookieAuthHeaders(cookieValue string, csrf bool) map[string]string {
	headers := map[string]string{"Cookie": operatorSessionCookieName + "=" + cookieValue}
	if csrf {
		headers[operatorCSRFHeader] = "1"
	}
	return headers
}

var opsSessionValuePattern = regexp.MustCompile(`^v1\.[0-9]+\.[0-9a-f]{32}\.[0-9a-f]{64}$`)

func validOperatorBinding() OperatorBinding {
	return OperatorBinding{
		OperationClass: "ingestion_pause",
		Scope:          OperatorScope{Symbol: "005930"},
		IdempotencyKey: "phase-a-test-001",
	}
}

func TestOperatorRouteGroupFailsClosedWhenStartupTokenIsMissing(t *testing.T) {
	root := t.TempDir()
	tokenPath := filepath.Join(root, "missing", "operator-token")
	control := NewOperatorControl(tokenPath, filepath.Join(root, "data"))

	// Startup-only means creating the file later cannot silently enable the
	// control plane; rotation or provisioning needs a process restart.
	if err := os.MkdirAll(filepath.Dir(tokenPath), 0o750); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(tokenPath, []byte(strings.Repeat("x", 64)), 0o640); err != nil {
		t.Fatal(err)
	}

	app := fiber.New()
	group := app.Group("/api/system/ops", control.RequireOperator)
	group.Post("/mutation", func(c *fiber.Ctx) error { return c.SendStatus(http.StatusNoContent) })
	response, err := app.Test(httptest.NewRequest(http.MethodPost, "/api/system/ops/mutation", nil))
	if err != nil {
		t.Fatal(err)
	}
	defer response.Body.Close()
	body, _ := io.ReadAll(response.Body)
	if response.StatusCode != http.StatusServiceUnavailable || !strings.Contains(string(body), "운영자 인증이 설정되지 않았습니다.") {
		t.Fatalf("expected fail-closed 503, got %d %s", response.StatusCode, body)
	}
}

func TestOperatorPrincipalIgnoresXUserID(t *testing.T) {
	control, _ := newTestOperatorControl(t)
	app := fiber.New()
	group := app.Group("/api/system/ops", control.RequireOperator)
	group.Get("/principal", func(c *fiber.Ctx) error {
		return c.JSON(fiber.Map{"principal": operatorPrincipalFrom(c), "legacy_user": user(c)})
	})

	for _, spoofed := range []string{"alice", "root", "some-other-user"} {
		request := httptest.NewRequest(http.MethodGet, "/api/system/ops/principal", nil)
		request.Header.Set(fiber.HeaderAuthorization, "Bearer "+strings.Repeat("a", 64))
		request.Header.Set("X-User-Id", spoofed)
		response, err := app.Test(request)
		if err != nil {
			t.Fatal(err)
		}
		var payload map[string]any
		if err := json.NewDecoder(response.Body).Decode(&payload); err != nil {
			t.Fatal(err)
		}
		_ = response.Body.Close()
		if payload["principal"] != operatorPrincipal {
			t.Fatalf("X-User-Id changed authenticated principal: %#v", payload)
		}
	}
}

func TestOperatorChallengeExpiryReuseAndScopeReplay(t *testing.T) {
	control, _ := newTestOperatorControl(t)
	now := time.Date(2026, 9, 2, 0, 0, 0, 0, time.UTC)
	control.now = func() time.Time { return now }
	binding := validOperatorBinding()

	issued, err := control.IssueChallenge(operatorPrincipal, binding)
	if err != nil {
		t.Fatal(err)
	}
	differentScope := binding
	differentScope.Scope = OperatorScope{Symbol: "000660"}
	if err := control.ConsumeChallenge(operatorPrincipal, differentScope, issued.ID); !errors.Is(err, errChallengeInvalid) {
		t.Fatalf("different-scope replay should fail, got %v", err)
	}
	if err := control.ConsumeChallenge(operatorPrincipal, binding, issued.ID); err != nil {
		t.Fatalf("valid challenge failed: %v", err)
	}
	if err := control.ConsumeChallenge(operatorPrincipal, binding, issued.ID); !errors.Is(err, errChallengeConsumed) {
		t.Fatalf("challenge reuse should fail, got %v", err)
	}

	expiring, err := control.IssueChallenge(operatorPrincipal, binding)
	if err != nil {
		t.Fatal(err)
	}
	now = now.Add(operatorChallengeTTL)
	if err := control.ConsumeChallenge(operatorPrincipal, binding, expiring.ID); !errors.Is(err, errChallengeExpired) {
		t.Fatalf("expired challenge should fail, got %v", err)
	}
}

func TestOperatorChallengeConcurrentDoubleConsumeAllowsExactlyOne(t *testing.T) {
	control, _ := newTestOperatorControl(t)
	binding := validOperatorBinding()
	issued, err := control.IssueChallenge(operatorPrincipal, binding)
	if err != nil {
		t.Fatal(err)
	}

	var successes atomic.Int32
	var wait sync.WaitGroup
	for range 24 {
		wait.Add(1)
		go func() {
			defer wait.Done()
			if control.ConsumeChallenge(operatorPrincipal, binding, issued.ID) == nil {
				successes.Add(1)
			}
		}()
	}
	wait.Wait()
	if successes.Load() != 1 {
		t.Fatalf("expected exactly one challenge consumer, got %d", successes.Load())
	}
}

func TestOperatorRateBucketsArePerFixedPrincipalAndOperationClass(t *testing.T) {
	control, _ := newTestOperatorControl(t)
	now := time.Date(2026, 9, 2, 0, 0, 0, 0, time.UTC)
	control.now = func() time.Time { return now }

	for index := 0; index < 6; index++ {
		if _, err := control.AllowOperation(operatorPrincipal, "ingestion_start"); err != nil {
			t.Fatalf("mutation allowance %d failed: %v", index, err)
		}
	}
	if retry, err := control.AllowOperation(operatorPrincipal, "ingestion_start"); !errors.Is(err, errOperationRateLimited) || retry <= 0 {
		t.Fatalf("expected mutation rate limit with retry, got retry=%s err=%v", retry, err)
	}
	for index := 0; index < 10; index++ {
		if _, err := control.AllowOperation(operatorPrincipal, "credential_validation"); err != nil {
			t.Fatalf("validation allowance %d failed: %v", index, err)
		}
	}
	if _, err := control.AllowOperation(operatorPrincipal, "credential_validation"); !errors.Is(err, errOperationRateLimited) {
		t.Fatalf("expected validation rate limit, got %v", err)
	}
	now = now.Add(time.Minute)
	if _, err := control.AllowOperation(operatorPrincipal, "ingestion_start"); err != nil {
		t.Fatalf("rate bucket did not reset: %v", err)
	}
}

func TestOperatorIdempotencyRestoresAndSerializesConcurrentIntents(t *testing.T) {
	control, tokenPath := newTestOperatorControl(t)
	binding := validOperatorBinding()
	const requestID = "request-durable-001"

	var newIntents atomic.Int32
	var replays atomic.Int32
	var wait sync.WaitGroup
	for index := 0; index < 16; index++ {
		wait.Add(1)
		go func(index int) {
			defer wait.Done()
			replay, err := control.BeginLedgerIntent(
				operatorPrincipal, binding, fmt.Sprintf("challenge-%02d", index), requestID,
			)
			if err != nil {
				t.Errorf("begin intent: %v", err)
				return
			}
			if replay == nil {
				newIntents.Add(1)
			} else {
				replays.Add(1)
			}
		}(index)
	}
	wait.Wait()
	if newIntents.Load() != 1 || replays.Load() != 15 {
		t.Fatalf("concurrent idempotency new=%d replay=%d", newIntents.Load(), replays.Load())
	}
	if err := control.RecordLedgerResult(operatorPrincipal, binding, "challenge-00", requestID, "success"); err != nil {
		t.Fatal(err)
	}

	restarted := NewOperatorControl(tokenPath, control.dataRoot)
	replay, err := restarted.BeginLedgerIntent(operatorPrincipal, binding, "challenge-after-restart", "request-new-002")
	if err != nil {
		t.Fatal(err)
	}
	if replay == nil || replay.Phase != "result" || replay.RequestID != requestID || replay.ResultClass != "success" {
		t.Fatalf("durable idempotency was not restored: %#v", replay)
	}
}

// P1-F1: these two ledger security tests used the removed RecordLedger
// entry point. They now enter through BeginLedgerIntent, the live intent
// writer every operator mutation calls before its upstream send.
func TestOperatorLedgerHasExactTenFieldsAndPrivateModes(t *testing.T) {
	control, _ := newTestOperatorControl(t)
	control.now = func() time.Time { return time.Date(2026, 9, 2, 1, 2, 3, 0, time.UTC) }
	binding := validOperatorBinding()
	if replay, err := control.BeginLedgerIntent(operatorPrincipal, binding, "challenge-secret", "request-0001"); err != nil || replay != nil {
		t.Fatalf("intent: replay=%v err=%v", replay, err)
	}

	path := filepath.Join(control.dataRoot, "audit", "operator-ledger-202609.jsonl")
	info, err := os.Stat(path)
	if err != nil {
		t.Fatal(err)
	}
	if info.Mode().Perm() != 0o640 {
		t.Fatalf("ledger mode=%#o, want 0640", info.Mode().Perm())
	}
	directoryInfo, err := os.Stat(filepath.Dir(path))
	if err != nil {
		t.Fatal(err)
	}
	if directoryInfo.Mode().Perm() != 0o750 {
		t.Fatalf("ledger directory mode=%#o, want 0750", directoryInfo.Mode().Perm())
	}
	raw, err := os.ReadFile(path)
	if err != nil {
		t.Fatal(err)
	}
	line := strings.TrimSpace(string(raw))
	var event map[string]any
	if err := json.Unmarshal([]byte(line), &event); err != nil {
		t.Fatal(err)
	}
	expected := []string{
		"timestamp", "authenticated_principal", "operation_class", "scope_kind",
		"sanitized_scope_ref", "idempotency_key_digest", "challenge_id_digest",
		"request_id", "phase", "result_class",
	}
	if len(event) != len(expected) {
		t.Fatalf("operator ledger has %d fields: %#v", len(event), event)
	}
	for _, field := range expected {
		if _, ok := event[field]; !ok {
			t.Fatalf("missing exact ledger field %q: %#v", field, event)
		}
	}
	for _, forbidden := range []string{"challenge-secret", binding.IdempotencyKey, "url", "body", "raw", "X-User-Id"} {
		if strings.Contains(line, forbidden) {
			t.Fatalf("ledger leaked forbidden value %q: %s", forbidden, line)
		}
	}
}

func TestOperatorSessionCSRFAndSameOriginDefense(t *testing.T) {
	withLocalAutoOpsMode(t)
	control, _ := newTestOperatorControl(t)
	app := opsSessionTestApp(control, &Deps{})
	cookie, _ := issueOpsSessionCookie(t, app, nil)
	bindingBody, err := json.Marshal(validOperatorBinding())
	if err != nil {
		t.Fatal(err)
	}

	// Matching Origins are accepted, including case-insensitive hosts and
	// implicit default ports. The Origin scheme need not match X-Forwarded-Proto.
	for _, tc := range []struct {
		host, origin string
	}{
		{"localhost:8081", "http://localhost:8081"},
		{"localhost:8081", "http://LOCALHOST:8081"},
		{"example.com", "http://example.com"},
		{"example.com:80", "http://example.com"},
		{"example.com:443", "https://example.com"},
		{"example.com", "https://example.com"},
	} {
		response, body := doOpsSessionRequest(t, app, http.MethodGet, "/api/system/ops-session", tc.host, nil,
			map[string]string{
				"Origin": tc.origin, "Sec-Fetch-Site": "same-origin",
				"Cookie": operatorSessionCookieName + "=" + cookie.Value,
			})
		if response.StatusCode != http.StatusOK || decodeOpsSessionJSON(t, body)["authenticated"] != true {
			t.Fatalf("host=%q origin=%q rejected: status=%d body=%s", tc.host, tc.origin, response.StatusCode, body)
		}
	}

	// GET is read-only and must not require X-MTD-CSRF, but still blocks
	// cross-site and mismatched Origins.
	for _, headers := range []map[string]string{
		{},
		{"Sec-Fetch-Site": "same-origin"},
		{"Sec-Fetch-Site": "none"},
		{"Origin": "http://localhost:8081"},
	} {
		response, body := doOpsSessionRequest(t, app, http.MethodGet, "/api/system/ops-session", "localhost:8081", nil, headers)
		if response.StatusCode != http.StatusOK || response.Header.Get("Cache-Control") != "no-store" {
			t.Fatalf("GET headers=%v status=%d cache=%q body=%s", headers, response.StatusCode, response.Header.Get("Cache-Control"), body)
		}
	}
	for _, headers := range []map[string]string{
		{"Sec-Fetch-Site": "cross-site"},
		{"Sec-Fetch-Site": "Cross-Site"},
		{"Origin": "https://evil.example"},
		{"Origin": "http://localhost:3000"},
		{"Origin": "null"},
		{"Origin": "http://localhost:8081/path"},
	} {
		response, body := doOpsSessionRequest(t, app, http.MethodGet, "/api/system/ops-session", "localhost:8081", nil, headers)
		if response.StatusCode != http.StatusForbidden {
			t.Fatalf("GET headers=%v status=%d body=%s", headers, response.StatusCode, body)
		}
	}

	csrfCases := []struct {
		name    string
		headers map[string]string
	}{
		{"missing-csrf", map[string]string{}},
		{"empty-csrf", map[string]string{operatorCSRFHeader: ""}},
		{"wrong-csrf-zero", map[string]string{operatorCSRFHeader: "0"}},
		{"wrong-csrf-yes", map[string]string{operatorCSRFHeader: "yes"}},
		{"wrong-csrf-eleven", map[string]string{operatorCSRFHeader: "11"}},
		{"sec-fetch-cross-site", map[string]string{operatorCSRFHeader: "1", "Sec-Fetch-Site": "cross-site"}},
		{"sec-fetch-cross-site-padded-case", map[string]string{operatorCSRFHeader: "1", "Sec-Fetch-Site": " Cross-Site "}},
		{"origin-evil", map[string]string{operatorCSRFHeader: "1", "Origin": "https://evil.example"}},
		{"origin-mismatched-port", map[string]string{operatorCSRFHeader: "1", "Origin": "http://localhost:3000"}},
		{"origin-default-port-mismatch", map[string]string{operatorCSRFHeader: "1", "Origin": "http://localhost:80"}},
		{"origin-null", map[string]string{operatorCSRFHeader: "1", "Origin": "null"}},
		{"origin-path", map[string]string{operatorCSRFHeader: "1", "Origin": "http://localhost:8081/path"}},
		{"origin-query", map[string]string{operatorCSRFHeader: "1", "Origin": "http://localhost:8081?x=1"}},
		{"origin-fragment", map[string]string{operatorCSRFHeader: "1", "Origin": "http://localhost:8081#frag"}},
		{"origin-userinfo", map[string]string{operatorCSRFHeader: "1", "Origin": "http://user@localhost:8081"}},
		{"origin-scheme", map[string]string{operatorCSRFHeader: "1", "Origin": "ftp://localhost:8081"}},
	}
	for _, tc := range csrfCases {
		t.Run(tc.name, func(t *testing.T) {
			response, body := doOpsSessionRequest(t, app, http.MethodPost, "/api/system/ops-session", "localhost:8081", nil, tc.headers)
			if response.StatusCode != http.StatusForbidden {
				t.Fatalf("POST ops-session status=%d body=%s", response.StatusCode, body)
			}
			if values := response.Header.Values("Set-Cookie"); len(values) != 0 {
				t.Fatalf("rejected session issued cookie: %v", values)
			}
			if response.Header.Get("Cache-Control") != "no-store" {
				t.Fatalf("rejected session cache-control=%q", response.Header.Get("Cache-Control"))
			}
			opsHeaders := map[string]string{"Cookie": operatorSessionCookieName + "=" + cookie.Value}
			for key, value := range tc.headers {
				opsHeaders[key] = value
			}
			response, body = doOpsSessionRequest(t, app, http.MethodPost, "/api/system/ops/challenges", "localhost:8081", bindingBody, opsHeaders)
			if response.StatusCode != http.StatusForbidden {
				t.Fatalf("cookie-auth ops status=%d body=%s", response.StatusCode, body)
			}
		})
	}

	// The same cookie succeeds only when the CSRF header and same-origin checks pass.
	response, body := doOpsSessionRequest(t, app, http.MethodPost, "/api/system/ops/challenges", "localhost:8081", bindingBody,
		map[string]string{
			"Cookie":           operatorSessionCookieName + "=" + cookie.Value,
			operatorCSRFHeader: "1",
			"Origin":           "http://localhost:8081",
			"Sec-Fetch-Site":   "same-origin",
		})
	if response.StatusCode != http.StatusCreated {
		t.Fatalf("valid cookie auth status=%d body=%s", response.StatusCode, body)
	}
}

func TestOperatorSessionRejectsTamperedAndExpiredCookies(t *testing.T) {
	withLocalAutoOpsMode(t)
	control, _ := newTestOperatorControl(t)
	fixedNow := time.Date(2026, 12, 20, 9, 0, 0, 0, time.UTC)
	control.now = func() time.Time { return fixedNow }
	app := opsSessionTestApp(control, &Deps{})
	cookie, issuedPayload := issueOpsSessionCookie(t, app, nil)
	if !opsSessionValuePattern.MatchString(cookie.Value) {
		t.Fatalf("session cookie format unexpected: %q", cookie.Value)
	}
	if strings.Contains(cookie.Value, testOperatorToken) || strings.Contains(fmt.Sprint(issuedPayload), testOperatorToken) {
		t.Fatal("raw operator token leaked through session response")
	}
	parts := strings.Split(cookie.Value, ".")
	if len(parts) != 4 {
		t.Fatalf("session cookie parts=%d", len(parts))
	}
	expiresUnix, err := strconv.ParseInt(parts[1], 10, 64)
	if err != nil {
		t.Fatal(err)
	}
	signature := []byte(parts[3])
	if signature[0] == '0' {
		signature[0] = '1'
	} else {
		signature[0] = '0'
	}
	nonce := []byte(parts[2])
	if nonce[0] == '0' {
		nonce[0] = '1'
	} else {
		nonce[0] = '0'
	}
	variants := map[string]string{
		"modified-signature": parts[0] + "." + parts[1] + "." + parts[2] + "." + string(signature),
		"modified-expiry":    parts[0] + "." + strconv.FormatInt(expiresUnix+1, 10) + "." + parts[2] + "." + parts[3],
		"modified-nonce":     parts[0] + "." + parts[1] + "." + string(nonce) + "." + parts[3],
		"wrong-version":      "v2." + parts[1] + "." + parts[2] + "." + parts[3],
		"malformed-short":    "not-a-session",
		"malformed-parts":    "v1." + parts[1] + "." + parts[2],
		"malformed-expiry":   parts[0] + ".abc." + parts[2] + "." + parts[3],
		"malformed-nonce":    parts[0] + "." + parts[1] + ".zzzz." + parts[3],
		"empty":              "",
	}
	bindingBody, _ := json.Marshal(validOperatorBinding())
	for name, value := range variants {
		t.Run(name, func(t *testing.T) {
			response, body := doOpsSessionRequest(t, app, http.MethodGet, "/api/system/ops-session", "localhost:8081", nil,
				map[string]string{"Cookie": operatorSessionCookieName + "=" + value})
			if response.StatusCode != http.StatusOK {
				t.Fatalf("GET status=%d body=%s", response.StatusCode, body)
			}
			payload := decodeOpsSessionJSON(t, body)
			if payload["authenticated"] != false || payload["mode"] != operatorSessionModeLocalAuto || payload["expires_at"] != nil {
				t.Fatalf("tampered cookie authenticated: %#v", payload)
			}
			headers := cookieAuthHeaders(value, true)
			response, body = doOpsSessionRequest(t, app, http.MethodPost, "/api/system/ops/challenges", "localhost:8081", bindingBody, headers)
			if response.StatusCode != http.StatusUnauthorized {
				t.Fatalf("ops status=%d body=%s", response.StatusCode, body)
			}
		})
	}

	// A valid session works right before its 12-hour expiry.
	control.now = func() time.Time { return fixedNow.Add(operatorSessionTTL - time.Second) }
	response, body := doOpsSessionRequest(t, app, http.MethodGet, "/api/system/ops-session", "localhost:8081", nil,
		map[string]string{"Cookie": operatorSessionCookieName + "=" + cookie.Value})
	if payload := decodeOpsSessionJSON(t, body); response.StatusCode != http.StatusOK || payload["authenticated"] != true {
		t.Fatalf("near-expiry session rejected: status=%d body=%s", response.StatusCode, body)
	}
	response, body = doOpsSessionRequest(t, app, http.MethodPost, "/api/system/ops/challenges", "localhost:8081", bindingBody,
		cookieAuthHeaders(cookie.Value, true))
	if response.StatusCode != http.StatusCreated {
		t.Fatalf("near-expiry ops status=%d body=%s", response.StatusCode, body)
	}

	for _, advance := range []time.Duration{operatorSessionTTL, operatorSessionTTL + time.Second} {
		currentNow := fixedNow.Add(advance)
		control.now = func() time.Time { return currentNow }
		response, body = doOpsSessionRequest(t, app, http.MethodGet, "/api/system/ops-session", "localhost:8081", nil,
			map[string]string{"Cookie": operatorSessionCookieName + "=" + cookie.Value})
		payload := decodeOpsSessionJSON(t, body)
		if response.StatusCode != http.StatusOK || payload["authenticated"] != false || payload["expires_at"] != nil {
			t.Fatalf("expired session reported authenticated at +%s: status=%d body=%s", advance, response.StatusCode, body)
		}
		response, body = doOpsSessionRequest(t, app, http.MethodPost, "/api/system/ops/challenges", "localhost:8081", bindingBody,
			cookieAuthHeaders(cookie.Value, true))
		if response.StatusCode != http.StatusUnauthorized {
			t.Fatalf("expired session ops status at +%s=%d body=%s", advance, response.StatusCode, body)
		}
	}
}

func TestOperatorSessionBearerCompatibilityAndInvalidBearerPriority(t *testing.T) {
	withLocalAutoOpsMode(t)
	control, _ := newTestOperatorControl(t)
	app := opsSessionTestApp(control, &Deps{})
	bindingBody, _ := json.Marshal(validOperatorBinding())

	// Existing Bearer path needs neither cookie nor CSRF header (nor same-origin).
	for _, headers := range []map[string]string{
		{"Authorization": "Bearer " + testOperatorToken},
		{"Authorization": "Bearer " + testOperatorToken, "Origin": "https://evil.example"},
	} {
		response, body := doOpsSessionRequest(t, app, http.MethodPost, "/api/system/ops/challenges", "localhost:8081", bindingBody, headers)
		if response.StatusCode != http.StatusCreated {
			t.Fatalf("bearer path broken: headers=%v status=%d body=%s", headers, response.StatusCode, body)
		}
	}

	cookie, _ := issueOpsSessionCookie(t, app, nil)
	for _, authorization := range []string{
		"Bearer " + strings.Repeat("b", 64),
		"Bearer wrong",
		"Basic dXNlcjpwYXNzd29yZA==",
		"Bearer",
	} {
		headers := map[string]string{
			"Authorization":    authorization,
			"Cookie":           operatorSessionCookieName + "=" + cookie.Value,
			operatorCSRFHeader: "1",
			"Origin":           "http://localhost:8081",
		}
		response, body := doOpsSessionRequest(t, app, http.MethodPost, "/api/system/ops/challenges", "localhost:8081", bindingBody, headers)
		if response.StatusCode != http.StatusUnauthorized {
			t.Fatalf("invalid Authorization %q fell through to cookie: status=%d body=%s", authorization, response.StatusCode, body)
		}
	}
}

func TestOperatorSessionEndpointsFailClosedWhenUnavailable(t *testing.T) {
	root := t.TempDir()
	unavailable := NewOperatorControl(filepath.Join(root, "missing", "operator-token"), filepath.Join(root, "data"))
	for name, deps := range map[string]*Deps{
		"missing-token": {Operator: unavailable},
		"nil-operator":  {},
		"nil-deps":      nil,
	} {
		t.Run(name, func(t *testing.T) {
			app := fiber.New()
			registerOperatorSessionRoutes(app.Group("/api/system"), deps)
			response, body := doOpsSessionRequest(t, app, http.MethodGet, "/api/system/ops-session", "localhost:8081", nil, nil)
			if response.StatusCode != http.StatusServiceUnavailable {
				t.Fatalf("GET status=%d body=%s", response.StatusCode, body)
			}
			response, body = doOpsSessionRequest(t, app, http.MethodPost, "/api/system/ops-session", "localhost:8081", nil,
				map[string]string{operatorCSRFHeader: "1"})
			if response.StatusCode != http.StatusServiceUnavailable {
				t.Fatalf("POST status=%d body=%s", response.StatusCode, body)
			}
			if values := response.Header.Values("Set-Cookie"); len(values) != 0 {
				t.Fatalf("unavailable session issued cookie: %v", values)
			}
		})
	}
}

func TestOperatorLedgerUnwritableAndSymlinkFailClosed(t *testing.T) {
	control, _ := newTestOperatorControl(t)
	binding := validOperatorBinding()

	// A file where the private root directory must be makes durable intent fail.
	unwritableRoot := filepath.Join(t.TempDir(), "not-a-directory")
	if err := os.WriteFile(unwritableRoot, []byte("x"), 0o600); err != nil {
		t.Fatal(err)
	}
	control.dataRoot = unwritableRoot
	if _, err := control.BeginLedgerIntent(operatorPrincipal, binding, "challenge-id", "request-0001"); err == nil {
		t.Fatal("expected an unwritable ledger root to reject intent")
	}

	root := t.TempDir()
	realDirectory := filepath.Join(root, "real-audit")
	if err := os.Mkdir(realDirectory, 0o750); err != nil {
		t.Fatal(err)
	}
	if err := os.Symlink(realDirectory, filepath.Join(root, "audit")); err != nil {
		t.Skipf("symlink unsupported: %v", err)
	}
	control.dataRoot = root
	if _, err := control.BeginLedgerIntent(operatorPrincipal, binding, "challenge-id", "request-0002"); err == nil {
		t.Fatal("expected a symlinked ledger directory to be rejected")
	}
	if entries, err := os.ReadDir(realDirectory); err != nil || len(entries) != 0 {
		t.Fatalf("ledger followed the symlink: entries=%v err=%v", entries, err)
	}
}
