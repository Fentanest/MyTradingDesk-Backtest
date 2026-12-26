package handlers

import (
	"context"
	"encoding/json"
	"fmt"
	"io"
	"net/http"
	"net/http/httptest"
	"strings"
	"sync/atomic"
	"testing"
	"time"

	"github.com/gofiber/fiber/v2"
)

func badRowTestBody() badRowBody {
	return badRowBody{IdempotencyKey: "badrow-confirm-1", Reason: "exclude only", Items: []badRowSelection{{ID: strings.Repeat("a", 64), Revision: 1, RawRowSHA256: strings.Repeat("b", 64)}}}
}

func TestProviderBadRowsOperatorBoundary(t *testing.T) {
	control, _ := newTestOperatorControl(t)
	var calls atomic.Int32
	core := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		calls.Add(1)
		if r.URL.Path != badRowPrefix+"/approve" {
			t.Errorf("unexpected route %s", r.URL.Path)
		}
		if r.Header.Get("Authorization") != "" {
			t.Error("bearer forwarded to core")
		}
		var body map[string]any
		if json.NewDecoder(r.Body).Decode(&body) != nil {
			t.Error("invalid core body")
		}
		if len(body) != 3 || !strings.HasPrefix(body["ledger_request_id"].(string), "op-") {
			t.Errorf("core payload keys=%v", body)
		}
		w.Header().Set("Content-Type", "application/json")
		io.WriteString(w, `{"status":"success","revision":2}`)
	}))
	defer core.Close()
	app := fiber.New()
	d := &Deps{Operator: control, RustEngine: core.URL, DataRoot: t.TempDir()}
	RegisterProviderBadRows(app.Group("/api"), d)
	RegisterSystemOps(app.Group("/api/system/ops", control.RequireOperator), d)
	path := "/api/system/ops/provider-bad-rows/approve"
	response, err := app.Test(httptest.NewRequest(http.MethodPost, path, strings.NewReader(`{}`)))
	if err != nil {
		t.Fatal(err)
	}
	response.Body.Close()
	if response.StatusCode != 401 || calls.Load() != 0 {
		t.Fatal("unauthenticated mutation reached core")
	}
	body := badRowTestBody()
	scope, ok := normalizeBadRows("approve", &body)
	if !ok {
		t.Fatal("normalization")
	}
	body.Scope = scope
	binding := OperatorBinding{OperationClass: "provider_bad_row_approve", Scope: scope, IdempotencyKey: body.IdempotencyKey}
	body.ChallengeID = issueHTTPChallenge(t, app, binding, "")
	changed := body
	changed.Reason = "changed after challenge"
	response, _ = operatorJSONRequest(t, app, http.MethodPost, path, changed, "")
	if response.StatusCode != 400 || calls.Load() != 0 {
		t.Fatal("changed content accepted")
	}
	response, _ = operatorJSONRequest(t, app, http.MethodPost, path, body, "")
	if response.StatusCode != 200 || calls.Load() != 1 {
		t.Fatalf("valid operation status %d", response.StatusCode)
	}
	// A fresh challenge and the same idempotency binding replay without core IO.
	body.ChallengeID = issueHTTPChallenge(t, app, binding, "")
	response, doc := operatorJSONRequest(t, app, http.MethodPost, path, body, "")
	if response.StatusCode != 200 || doc["deduplicated"] != true || calls.Load() != 1 {
		t.Fatalf("replay %d %v", response.StatusCode, doc)
	}
	oversized := badRowTestBody()
	oversized.Items = make([]badRowSelection, 21)
	for i := range oversized.Items {
		oversized.Items[i] = body.Items[0]
	}
	response, _ = operatorJSONRequest(t, app, http.MethodPost, path, oversized, "")
	if response.StatusCode != 400 || calls.Load() != 1 {
		t.Fatal("21-row body accepted")
	}
}

func TestProviderBadRowsReadProtectionAndNarrowProxy(t *testing.T) {
	control, _ := newTestOperatorControl(t)
	var calls atomic.Int32
	core := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		calls.Add(1)
		if !strings.HasPrefix(r.URL.Path, badRowPrefix) || r.Header.Get("Authorization") != "" {
			t.Error("unsafe forwarding")
		}
		w.Header().Set("Content-Type", "application/json")
		io.WriteString(w, `{"items":[],"total":0}`)
	}))
	defer core.Close()
	app := fiber.New()
	RegisterProviderBadRows(app.Group("/api"), &Deps{Operator: control, RustEngine: core.URL})
	for _, tc := range []struct {
		path   string
		status int
	}{
		{"/api/candles/provider-bad-rows?market=kr&page_size=50", 200},
		{"/api/candles/provider-bad-rows?market=us&period=5m", 200},
		{"/api/candles/provider-bad-rows?period=5m", 200},
		{"/api/candles/provider-bad-rows?period=5m&market=kr", 400},
		{"/api/candles/provider-bad-rows/summary", 200},
		{"/api/candles/provider-bad-rows/" + strings.Repeat("a", 64), 401},
		{"/api/candles/provider-bad-rows/" + strings.Repeat("a", 64) + "/history", 401},
		{"/api/candles/provider-bad-rows?path=/etc/passwd", 400},
		{"/api/candles/provider-bad-rows?market=kr&market=us", 400},
		{"/api/candles/provider-bad-rows/not-a-hash/neighbors", 400},
	} {
		t.Run(tc.path, func(t *testing.T) {
			r, e := app.Test(httptest.NewRequest(http.MethodGet, tc.path, nil))
			if e != nil {
				t.Fatal(e)
			}
			r.Body.Close()
			if r.StatusCode != tc.status {
				t.Fatalf("got %d expected %d", r.StatusCode, tc.status)
			}
		})
	}
	if calls.Load() != 4 {
		t.Fatalf("unexpected core calls %d", calls.Load())
	}
}

func TestProviderBadRowsSegmentFilter(t *testing.T) {
	control, _ := newTestOperatorControl(t)
	var seen []string
	core := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		seen = append(seen, r.URL.RawQuery)
		w.Header().Set("Content-Type", "application/json")
		io.WriteString(w, `{"items":[],"total":0}`)
	}))
	defer core.Close()
	app := fiber.New()
	RegisterProviderBadRows(app.Group("/api"), &Deps{Operator: control, RustEngine: core.URL})

	for _, tc := range []struct {
		segment string
		status  int
	}{
		{"needs", 200},
		{"auto", 200},
		{"done", 200},
		{"invalid", 400},
		{"", 400},
	} {
		r, err := app.Test(httptest.NewRequest(http.MethodGet, "/api/candles/provider-bad-rows?segment="+tc.segment, nil))
		if err != nil {
			t.Fatal(err)
		}
		r.Body.Close()
		if r.StatusCode != tc.status {
			t.Fatalf("segment=%q status = %d, want %d", tc.segment, r.StatusCode, tc.status)
		}
	}
	if len(seen) != 3 {
		t.Fatalf("forwarded queries = %v, want 3 valid segment queries", seen)
	}
}

func TestProviderBadRowsSecurityKeyFilterPassesUsSecurityKeys(t *testing.T) {
	control, _ := newTestOperatorControl(t)
	var seen []string
	core := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		seen = append(seen, r.URL.Path+"?"+r.URL.RawQuery)
		w.Header().Set("Content-Type", "application/json")
		io.WriteString(w, `{"items":[],"total":0}`)
	}))
	defer core.Close()
	app := fiber.New()
	RegisterProviderBadRows(app.Group("/api"), &Deps{Operator: control, RustEngine: core.URL})
	const key = "cik-0001500435__sym-GPRO__g-001"
	response, err := app.Test(httptest.NewRequest(http.MethodGet, "/api/candles/provider-bad-rows?market=us&security_key="+key, nil))
	if err != nil {
		t.Fatal(err)
	}
	response.Body.Close()
	if response.StatusCode != http.StatusOK {
		t.Fatalf("valid security_key status=%d", response.StatusCode)
	}
	if len(seen) != 1 || seen[0] != badRowPrefix+"?market=us&security_key="+key {
		t.Fatalf("core query=%v", seen)
	}
	for _, bad := range []string{
		"cik-" + strings.Repeat("1", 93),
		"cik-0001500435__sym-GPRO.g-001",
		"AAAAAAAABBBB",
	} {
		r, e := app.Test(httptest.NewRequest(http.MethodGet, "/api/candles/provider-bad-rows?market=us&security_key="+bad, nil))
		if e != nil {
			t.Fatal(e)
		}
		r.Body.Close()
		if r.StatusCode != http.StatusBadRequest {
			t.Fatalf("invalid security_key %q status=%d", bad, r.StatusCode)
		}
	}
	if len(seen) != 1 {
		t.Fatalf("invalid security_key reached core: %v", seen)
	}
}

func TestProviderBadRowsRateLimitsArePerOperationClass(t *testing.T) {
	control, _ := newTestOperatorControl(t)
	control.now = func() time.Time { return time.Unix(1000, 0) }
	for _, class := range []string{"provider_bad_row_approve", "provider_bad_row_revoke", "provider_bad_row_refetch"} {
		for i := 0; i < 6; i++ {
			if _, err := control.AllowOperation(operatorPrincipal, class); err != nil {
				t.Fatal(fmt.Sprintf("%s %d: %v", class, i, err))
			}
		}
		if _, err := control.AllowOperation(operatorPrincipal, class); err == nil {
			t.Fatal("seventh operation allowed")
		}
	}
}

func TestProviderBadRowsGetTimeoutLongerThanWrite(t *testing.T) {
	if badRowGetTimeout != 30*time.Second || badRowWriteTimeout != 10*time.Second {
		t.Fatalf("defaults get=%v write=%v", badRowGetTimeout, badRowWriteTimeout)
	}
	core := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		time.Sleep(70 * time.Millisecond)
		w.Header().Set("Content-Type", "application/json")
		io.WriteString(w, `{"ok":true}`)
	}))
	defer core.Close()
	oldGet, oldWrite := badRowGetTimeout, badRowWriteTimeout
	t.Cleanup(func() { badRowGetTimeout, badRowWriteTimeout = oldGet, oldWrite })
	badRowGetTimeout, badRowWriteTimeout = 120*time.Millisecond, 40*time.Millisecond
	if status, _ := forwardBadRows(context.Background(), core.URL, http.MethodGet, "/x", nil); status != 200 {
		t.Fatalf("GET status=%d, want 200", status)
	}
	if status, _ := forwardBadRows(context.Background(), core.URL, http.MethodPost, "/x", map[string]any{}); status != 502 {
		t.Fatalf("POST status=%d, want 502", status)
	}
}
