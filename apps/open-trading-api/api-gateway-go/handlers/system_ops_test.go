package handlers

import (
	"bufio"
	"bytes"
	"context"
	"encoding/json"
	"fmt"
	"github.com/fentanest/mytradingdesk/pkg/svckit/testkit"
	"io"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"strings"
	"sync/atomic"
	"testing"
	"time"

	"github.com/gofiber/fiber/v2"
)

const testOperatorToken = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"

func systemOpsTestApp(control *OperatorControl, deps *Deps) *fiber.App {
	app := fiber.New()
	deps.Operator = control
	RegisterSystemOps(app.Group("/api/system/ops", control.RequireOperator), deps)
	return app
}

func operatorJSONRequest(t *testing.T, app *fiber.App, method, path string, payload any, spoofedUser string) (*http.Response, map[string]any) {
	t.Helper()
	body, err := json.Marshal(payload)
	if err != nil {
		t.Fatal(err)
	}
	request := httptest.NewRequest(method, path, bytes.NewReader(body))
	request.Header.Set(fiber.HeaderAuthorization, "Bearer "+testOperatorToken)
	request.Header.Set(fiber.HeaderContentType, fiber.MIMEApplicationJSON)
	if spoofedUser != "" {
		request.Header.Set("X-User-Id", spoofedUser)
	}
	response, err := app.Test(request, -1)
	if err != nil {
		t.Fatal(err)
	}
	var decoded map[string]any
	if err := json.NewDecoder(response.Body).Decode(&decoded); err != nil {
		_ = response.Body.Close()
		t.Fatalf("decode response: %v", err)
	}
	_ = response.Body.Close()
	return response, decoded
}

func issueHTTPChallenge(t *testing.T, app *fiber.App, binding OperatorBinding, spoofedUser string) string {
	t.Helper()
	response, decoded := operatorJSONRequest(t, app, http.MethodPost, "/api/system/ops/challenges", binding, spoofedUser)
	if response.StatusCode != http.StatusCreated {
		t.Fatalf("challenge status=%d body=%#v", response.StatusCode, decoded)
	}
	challengeID, _ := decoded["challenge_id"].(string)
	if challengeID == "" {
		t.Fatalf("challenge id missing: %#v", decoded)
	}
	return challengeID
}

func TestSystemOpsMutationFsyncsIntentBeforeECTLAndDeduplicates(t *testing.T) {
	control, _ := newTestOperatorControl(t)
	var upstreamCalls atomic.Int32
	core := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, request *http.Request) {
		upstreamCalls.Add(1)
		paths, _ := filepath.Glob(filepath.Join(control.dataRoot, "audit", "operator-ledger-*.jsonl"))
		if len(paths) != 1 {
			t.Errorf("upstream crossed before ledger intent existed: %v", paths)
		} else {
			body, err := os.ReadFile(paths[0])
			if err != nil || !bytes.Contains(body, []byte(`"phase":"intent"`)) {
				t.Errorf("upstream crossed before fsynced intent: err=%v body=%s", err, body)
			}
		}
		w.Header().Set("Content-Type", "application/json")
		_, _ = io.WriteString(w, `{"operation":"pause","affected":1,"request_ids":[],"state_authority":"e_ctl"}`)
	}))
	defer core.Close()
	app := systemOpsTestApp(control, &Deps{RustEngine: core.URL})
	binding := validOperatorBinding()

	for attempt := 0; attempt < 2; attempt++ {
		challengeID := issueHTTPChallenge(t, app, binding, fmt.Sprintf("spoof-%d", attempt))
		response, decoded := operatorJSONRequest(t, app, http.MethodPost,
			"/api/system/ops/candle-ingestion/pause",
			operatorActionBody{Scope: binding.Scope, IdempotencyKey: binding.IdempotencyKey, ChallengeID: challengeID},
			fmt.Sprintf("spoof-%d", attempt),
		)
		if response.StatusCode != http.StatusOK {
			t.Fatalf("mutation status=%d body=%#v", response.StatusCode, decoded)
		}
		if attempt == 1 && decoded["deduplicated"] != true {
			t.Fatalf("second request was not durably deduplicated: %#v", decoded)
		}
	}
	if upstreamCalls.Load() != 1 {
		t.Fatalf("idempotent replay made %d upstream calls", upstreamCalls.Load())
	}
}

func TestSystemOpsLedgerFailurePreventsMutation(t *testing.T) {
	control, _ := newTestOperatorControl(t)
	var upstreamCalls atomic.Int32
	core := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, _ *http.Request) {
		upstreamCalls.Add(1)
		w.WriteHeader(http.StatusOK)
		_, _ = io.WriteString(w, `{}`)
	}))
	defer core.Close()
	app := systemOpsTestApp(control, &Deps{RustEngine: core.URL})
	binding := validOperatorBinding()
	challengeID := issueHTTPChallenge(t, app, binding, "alice")

	blockedRoot := filepath.Join(t.TempDir(), "not-a-directory")
	if err := os.WriteFile(blockedRoot, []byte("x"), 0o600); err != nil {
		t.Fatal(err)
	}
	control.dataRoot = blockedRoot
	response, decoded := operatorJSONRequest(t, app, http.MethodPost,
		"/api/system/ops/candle-ingestion/pause",
		operatorActionBody{Scope: binding.Scope, IdempotencyKey: binding.IdempotencyKey, ChallengeID: challengeID}, "root")
	if response.StatusCode != http.StatusServiceUnavailable || upstreamCalls.Load() != 0 {
		t.Fatalf("ledger failure did not fail before mutation: status=%d calls=%d body=%#v", response.StatusCode, upstreamCalls.Load(), decoded)
	}
}

func TestSystemOpsXUserCannotSplitMutationRateOrLedgerPrincipal(t *testing.T) {
	control, _ := newTestOperatorControl(t)
	core := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, _ *http.Request) {
		w.Header().Set("Content-Type", "application/json")
		_, _ = io.WriteString(w, `{"operation":"start","affected":0,"request_ids":[],"state_authority":"e_ctl"}`)
	}))
	defer core.Close()
	app := systemOpsTestApp(control, &Deps{RustEngine: core.URL})

	for index := 0; index < 7; index++ {
		binding := OperatorBinding{
			OperationClass: "ingestion_start",
			Scope:          OperatorScope{Asset: "equity_kr"},
			IdempotencyKey: fmt.Sprintf("rate-test-%03d", index),
		}
		spoofed := fmt.Sprintf("spoofed-user-%d", index)
		challengeID := issueHTTPChallenge(t, app, binding, spoofed)
		response, decoded := operatorJSONRequest(t, app, http.MethodPost,
			"/api/system/ops/candle-ingestion/start",
			operatorActionBody{Scope: binding.Scope, IdempotencyKey: binding.IdempotencyKey, ChallengeID: challengeID}, spoofed)
		if index < 6 && response.StatusCode != http.StatusOK {
			t.Fatalf("allowed mutation %d failed: status=%d body=%#v", index, response.StatusCode, decoded)
		}
		if index == 6 && response.StatusCode != http.StatusTooManyRequests {
			t.Fatalf("spoofed X-User-Id split the rate bucket: status=%d body=%#v", response.StatusCode, decoded)
		}
		if index == 6 && (response.Header.Get("Retry-After") == "" || decoded["retry_after"] == nil) {
			t.Fatalf("rate response omitted retry_after: headers=%v body=%#v", response.Header, decoded)
		}
	}

	paths, _ := filepath.Glob(filepath.Join(control.dataRoot, "audit", "operator-ledger-*.jsonl"))
	if len(paths) != 1 {
		t.Fatalf("unexpected ledgers: %v", paths)
	}
	file, err := os.Open(paths[0])
	if err != nil {
		t.Fatal(err)
	}
	defer file.Close()
	scanner := bufio.NewScanner(file)
	for scanner.Scan() {
		var event OperatorLedgerEvent
		if err := json.Unmarshal(scanner.Bytes(), &event); err != nil {
			t.Fatal(err)
		}
		if event.AuthenticatedPrincipal != operatorPrincipal || strings.Contains(string(scanner.Bytes()), "spoofed-user") {
			t.Fatalf("request identity reached operator ledger: %s", scanner.Bytes())
		}
	}
}

func TestSystemOpsManualValidationIsProtectedAndExcludesKiwoom(t *testing.T) {
	control, _ := newTestOperatorControl(t)
	var validations atomic.Int32
	deps := &Deps{OperatorCredentialValidator: func(_ context.Context, _ string) string {
		validations.Add(1)
		return "success"
	}}
	app := systemOpsTestApp(control, deps)

	unauthenticated, err := app.Test(httptest.NewRequest(http.MethodPost, "/api/system/ops/credentials/kis/validate", nil))
	if err != nil {
		t.Fatal(err)
	}
	_ = unauthenticated.Body.Close()
	if unauthenticated.StatusCode != http.StatusUnauthorized {
		t.Fatalf("manual validation was not protected: %d", unauthenticated.StatusCode)
	}

	kiwoomResponse, _ := operatorJSONRequest(t, app, http.MethodPost,
		"/api/system/ops/credentials/kiwoom/validate", operatorActionBody{}, "operator-spoof")
	if kiwoomResponse.StatusCode != http.StatusBadRequest || validations.Load() != 0 {
		t.Fatalf("Kiwoom validation was not excluded: status=%d calls=%d", kiwoomResponse.StatusCode, validations.Load())
	}

	binding := OperatorBinding{
		OperationClass: "credential_validation",
		Scope:          OperatorScope{RequestID: "kis"},
		IdempotencyKey: "validate-kis-001",
	}
	challengeID := issueHTTPChallenge(t, app, binding, "alice")
	response, decoded := operatorJSONRequest(t, app, http.MethodPost,
		"/api/system/ops/credentials/kis/validate",
		operatorActionBody{IdempotencyKey: binding.IdempotencyKey, ChallengeID: challengeID}, "bob")
	if response.StatusCode != http.StatusOK || validations.Load() != 1 || decoded["result_class"] != "success" {
		t.Fatalf("safe manual validation failed: status=%d calls=%d body=%#v", response.StatusCode, validations.Load(), decoded)
	}
}

func TestU10PreflightMaintenanceGET(t *testing.T) {
	for _, tc := range []struct {
		name, path, body string
		upstream, want   int
		unauthenticated  bool
	}{
		{"operational", "reimport/status", `{"current_approval_source":"operational","badrow_policy_version":1,"current_approval_revision":3,"current_approval_file_sha256":"` + strings.Repeat("a", 64) + `","current_approval_entry_count":0,"runs":[]}`, 200, 200, false},
		{"invalid-operational", "reimport/status", `{"current_approval_source":"operational","badrow_policy_version":2,"current_approval_file_sha256":"` + strings.Repeat("a", 64) + `","current_approval_entry_count":0,"runs":[]}`, 200, 503, false},
		{"empty-list", "reimport/status", `{"current_approval_file_sha256":"` + strings.Repeat("a", 64) + `","current_approval_entry_count":0,"runs":[]}`, 200, 200, false},
		{"run-list", "reimport/status", `{"current_approval_file_sha256":"` + strings.Repeat("b", 64) + `","current_approval_entry_count":18,"runs":[{"run_id":"fixed-run","unsettled_count":0}]}`, 200, 200, false},
		{"old-array", "reimport/status", `[]`, 200, 503, false},
		{"invalid-count", "reimport/status", `{"current_approval_file_sha256":"` + strings.Repeat("a", 64) + `","current_approval_entry_count":-1,"runs":[]}`, 200, 503, false},
		{"malformed", "reimport/status", `[`, 200, 503, false},
		{"null", "reimport/status", `null`, 200, 503, false},
		{"wrong-shape", "reimport/status", `{}`, 200, 503, false},
		{"core-error", "reimport/status", `{"error":"status unavailable"}`, 409, 409, false},
		{"coordinates", "reimport/fixed-run?coordinates=true", `{"run_id":"fixed-run","coordinates":[]}`, 200, 200, false},
		{"coordinates-auth", "reimport/fixed-run?coordinates=true", `{}`, 200, 401, true},
		{"coordinates-mixed", "reimport/fixed-run?coordinates=true&coordinate_index=0", `{}`, 200, 400, false},
		{"detail", "reimport/fixed-run?coordinate_index=100&page_index=49", `{"run_id":"fixed-run"}`, 200, 200, false},
		{"detail-rejects-array", "reimport/fixed-run", `[]`, 200, 503, false},
		{"reset-list", "period-reset/status", `{"runs":[],"unsettled_count":0}`, 200, 200, false},
		{"reset-detail", "period-reset/fixed-run", `{"run_id":"fixed-run"}`, 200, 200, false},
		{"auth", "reimport/status", `[]`, 200, 401, true},
		{"list-index", "reimport/status?coordinate_index=0", `[]`, 200, 400, false},
		{"page-without-coordinate", "reimport/fixed-run?page_index=0", `{}`, 200, 400, false},
	} {
		t.Run(tc.name, func(t *testing.T) {
			var calls atomic.Int32
			core := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
				calls.Add(1)
				if r.Method != http.MethodGet || r.URL.RequestURI() != "/internal/candles/ingestion/"+tc.path {
					t.Errorf("unexpected upstream request: %s %s", r.Method, r.URL.RequestURI())
				}
				w.WriteHeader(tc.upstream)
				_, _ = io.WriteString(w, tc.body)
			}))
			defer core.Close()
			control, _ := newTestOperatorControl(t)
			app := systemOpsTestApp(control, &Deps{RustEngine: core.URL})
			request := httptest.NewRequest(http.MethodGet, "/api/system/ops/candle-ingestion/"+tc.path, nil)
			if !tc.unauthenticated {
				request.Header.Set("Authorization", "Bearer "+testOperatorToken)
			}
			response, err := app.Test(request, -1)
			if err != nil {
				t.Fatal(err)
			}
			defer response.Body.Close()
			body, err := io.ReadAll(response.Body)
			if err != nil || response.StatusCode != tc.want {
				t.Fatalf("status=%d want=%d body=%s err=%v", response.StatusCode, tc.want, body, err)
			}
			if tc.want == tc.upstream && (string(body) != tc.body || !strings.HasPrefix(response.Header.Get("Content-Type"), "application/json")) {
				t.Fatalf("upstream JSON not preserved: %s", body)
			}
			if (tc.want == 400 || tc.want == 401) && calls.Load() != 0 {
				t.Fatal("rejected request reached core")
			}
		})
	}
}

func TestP5F3ReimportOperatorBindingAndReplay(t *testing.T) {
	var posts atomic.Int32
	var detailGets atomic.Int32
	upstream := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		w.Header().Set("Content-Type", "application/json")
		if r.Method == http.MethodPost {
			posts.Add(1)
			var internal map[string]string
			if err := json.NewDecoder(r.Body).Decode(&internal); err != nil {
				t.Error(err)
			}
			if internal["scope_ref"] != "reimport1:"+digestString(internal["intent_json"]) {
				t.Error("unbound intent")
			}
		}
		if r.Method == http.MethodGet && r.URL.Query().Get("coordinate_index") == "100" && r.URL.Query().Get("page_index") == "49" {
			detailGets.Add(1)
		}
		fmt.Fprint(w, `{"run_id":"fixed-run","inspection":"accepted"}`)
	}))
	defer upstream.Close()
	control, _ := newTestOperatorControl(t)
	app := systemOpsTestApp(control, &Deps{RustEngine: upstream.URL})
	body := reimportBody{Intent: reimportIntent{RunID: "fixed-run", ArtifactSHA256: strings.Repeat("a", 64)}, IdempotencyKey: "p5f3-apply-0001"}
	binding, _ := reimportBinding(body, "apply")
	body.ChallengeID = issueHTTPChallenge(t, app, binding, "")
	changed := body
	changed.Intent.ArtifactSHA256 = strings.Repeat("b", 64)
	response, _ := operatorJSONRequest(t, app, http.MethodPost, "/api/system/ops/candle-ingestion/reimport/apply", changed, "")
	if response.StatusCode < 400 || posts.Load() != 0 {
		t.Fatal("changed hash crossed challenge")
	}
	changed = body
	changed.Intent.RunID = "wrong-run"
	response, _ = operatorJSONRequest(t, app, http.MethodPost, "/api/system/ops/candle-ingestion/reimport/apply", changed, "")
	if response.StatusCode < 400 || posts.Load() != 0 {
		t.Fatal("changed run crossed challenge")
	}
	raw, _ := json.Marshal(body)
	request := httptest.NewRequest(http.MethodPost, "/api/system/ops/candle-ingestion/reimport/apply", bytes.NewReader(raw))
	request.Header.Set("Content-Type", "application/json")
	response, err := app.Test(request, -1)
	if err != nil {
		t.Fatal(err)
	}
	response.Body.Close()
	if response.StatusCode != http.StatusUnauthorized || posts.Load() != 0 {
		t.Fatal("unauthorized apply")
	}
	response, decoded := operatorJSONRequest(t, app, http.MethodPost, "/api/system/ops/candle-ingestion/reimport/apply", body, "")
	if response.StatusCode != 200 || posts.Load() != 1 {
		t.Fatalf("apply rejected: %v", decoded)
	}
	inspect := reimportBody{Intent: reimportIntent{Coordinates: []reimportCoordinate{{Venue: "krx", Period: "D", Code: "005930", Start: "20260901", Target: "20260918"}}}, IdempotencyKey: "p5f3-inspect-0001"}
	binding, _ = reimportBinding(inspect, "inspect")
	inspect.ChallengeID = issueHTTPChallenge(t, app, binding, "")
	for i := 0; i < 2; i++ {
		if i > 0 {
			inspect.ChallengeID = issueHTTPChallenge(t, app, binding, "")
		}
		response, decoded = operatorJSONRequest(t, app, http.MethodPost, "/api/system/ops/candle-ingestion/reimport/inspect", inspect, "")
		if response.StatusCode != 200 {
			t.Fatalf("inspect/replay: %v", decoded)
		}
	}
	if posts.Load() != 2 {
		t.Fatal("inspect replay resent start")
	}
	response, _ = operatorJSONRequest(t, app, http.MethodGet, "/api/system/ops/candle-ingestion/reimport/fixed-run?coordinate_index=100&page_index=49", nil, "")
	if response.StatusCode != 200 || detailGets.Load() != 1 {
		t.Fatal("authenticated coordinate/page detail query was not forwarded")
	}
}

func TestSystemOpsPeriodResetBindingAuthorizationAndActions(t *testing.T) {
	control, _ := newTestOperatorControl(t)
	var calls atomic.Int32
	core := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		calls.Add(1)
		var internal map[string]string
		if err := json.NewDecoder(r.Body).Decode(&internal); err != nil {
			t.Error(err)
		}
		if internal["scope_ref"] != "reset1:"+digestString(internal["intent_json"]) {
			t.Error("unbound reset intent")
		}
		w.Header().Set("Content-Type", "application/json")
		_, _ = io.WriteString(w, `{"application":"accepted"}`)
	}))
	defer core.Close()
	app := systemOpsTestApp(control, &Deps{RustEngine: core.URL})
	body := periodResetBody{Intent: periodResetIntent{RunID: "fixed-reset", ArtifactSHA256: strings.Repeat("a", 64)}, IdempotencyKey: "u28e-apply-0001"}
	binding, _ := periodResetBinding(body, "apply")
	body.ChallengeID = issueHTTPChallenge(t, app, binding, "")
	changed := body
	changed.Intent.ArtifactSHA256 = strings.Repeat("b", 64)
	response, _ := operatorJSONRequest(t, app, http.MethodPost, "/api/system/ops/candle-ingestion/period-reset/apply", changed, "")
	if response.StatusCode != http.StatusConflict || calls.Load() != 0 {
		t.Fatal("changed artifact crossed challenge")
	}
	changed = body
	changed.Intent.RunID = "other-reset"
	response, _ = operatorJSONRequest(t, app, http.MethodPost, "/api/system/ops/candle-ingestion/period-reset/apply", changed, "")
	if response.StatusCode != http.StatusConflict || calls.Load() != 0 {
		t.Fatal("changed execution crossed challenge")
	}
	changed = body
	changed.Intent.Coordinates = []string{"candle-store/krx/W/005930.csv"}
	response, _ = operatorJSONRequest(t, app, http.MethodPost, "/api/system/ops/candle-ingestion/period-reset/apply", changed, "")
	if response.StatusCode != http.StatusConflict || calls.Load() != 0 {
		t.Fatal("changed coordinates crossed challenge")
	}
	// The explicit unreceived exception list is part of the challenged intent.
	changed = body
	changed.Intent.ConfirmedUnreceived = []string{"candle-store/krx/W/005930.csv"}
	response, _ = operatorJSONRequest(t, app, http.MethodPost, "/api/system/ops/candle-ingestion/period-reset/apply", changed, "")
	if response.StatusCode != http.StatusConflict || calls.Load() != 0 {
		t.Fatal("changed unreceived confirmation crossed challenge")
	}
	raw, _ := json.Marshal(body)
	request := httptest.NewRequest(http.MethodPost, "/api/system/ops/candle-ingestion/period-reset/apply", bytes.NewReader(raw))
	request.Header.Set("Content-Type", "application/json")
	denied, err := app.Test(request, -1)
	if err != nil {
		t.Fatal(err)
	}
	_ = denied.Body.Close()
	if denied.StatusCode != http.StatusUnauthorized || calls.Load() != 0 {
		t.Fatal("missing authentication crossed boundary")
	}
	for _, action := range []string{"inspect", "apply", "acknowledge", "confirm-release", "cleanup"} {
		c, _ := newTestOperatorControl(t)
		a := systemOpsTestApp(c, &Deps{RustEngine: core.URL})
		b := body
		b.IdempotencyKey = "u28e-" + action + "-0001"
		bind, _ := periodResetBinding(b, action)
		b.ChallengeID = issueHTTPChallenge(t, a, bind, "")
		response, decoded := operatorJSONRequest(t, a, http.MethodPost, "/api/system/ops/candle-ingestion/period-reset/"+action, b, "")
		if response.StatusCode != http.StatusOK {
			t.Fatalf("%s: %d %v", action, response.StatusCode, decoded)
		}
	}
	for _, family := range []string{"reimport", "period-reset"} {
		changed = body
		changed.Intent.RunID = "period-reset"
		before := calls.Load()
		response, _ = operatorJSONRequest(t, app, http.MethodPost, "/api/system/ops/candle-ingestion/"+family+"/apply", changed, "")
		if response.StatusCode != http.StatusBadRequest || calls.Load() != before {
			t.Fatal("reserved execution accepted")
		}
	}
}

func TestU10F1ResumeRetriesUndeliveredIntentWithSameKey(t *testing.T) {
	control, _ := newTestOperatorControl(t)
	var posts atomic.Int32
	var paused atomic.Bool
	paused.Store(true)
	upstream := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.Method == http.MethodPost {
			if r.URL.Path != "/internal/candles/collectors/resume" {
				t.Error("wrong action")
			}
			if posts.Add(1) == 1 {
				// The proxy failed before core received the first resume.
				w.WriteHeader(http.StatusServiceUnavailable)
				fmt.Fprint(w, `{}`)
				return
			}
			paused.Store(false)
		}
		fmt.Fprintf(w, `{"paused":%t,"drained":%t}`, paused.Load(), paused.Load())
	}))
	defer upstream.Close()
	app := systemOpsTestApp(control, &Deps{RustEngine: upstream.URL})
	binding := OperatorBinding{OperationClass: "ingestion_collectors_resume", Scope: OperatorScope{RequestID: "collectors"}, IdempotencyKey: "u10-f1-resume"}
	body := operatorActionBody{Scope: binding.Scope, IdempotencyKey: binding.IdempotencyKey}
	url := "/api/system/ops/candle-ingestion/collectors/resume"
	body.ChallengeID = issueHTTPChallenge(t, app, binding, "")
	response, _ := operatorJSONRequest(t, app, http.MethodPost, url, body, "")
	if response.StatusCode != http.StatusServiceUnavailable || !paused.Load() {
		t.Fatal("first delivery must fail before opening latch")
	}
	for i := 0; i < 2; i++ {
		body.ChallengeID = issueHTTPChallenge(t, app, binding, "")
		response, result := operatorJSONRequest(t, app, http.MethodPost, url, body, "")
		if response.StatusCode != http.StatusOK || result["paused"] != false {
			t.Fatalf("same-key resume stuck: %v", result)
		}
	}
	if posts.Load() != 2 {
		t.Fatal("retry must deliver once; successful replay must only read")
	}
}

func TestU10CollectorsRequireBoundChallengeAndReplayOnlyReads(t *testing.T) {
	control, _ := newTestOperatorControl(t)
	var posts atomic.Int32
	upstream := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.Method == http.MethodPost {
			posts.Add(1)
			if r.URL.Path != "/internal/candles/collectors/drain" {
				t.Error("wrong collector action")
			}
			paths, _ := filepath.Glob(filepath.Join(control.dataRoot, "audit", "operator-ledger-*.jsonl"))
			if len(paths) == 0 {
				t.Error("collector crossed before durable intent")
			}
		} else if r.URL.Path != "/internal/candles/collectors/status" {
			t.Error("wrong replay URL")
		}
		w.Header().Set("Content-Type", "application/json")
		fmt.Fprint(w, `{"paused":true,"drained":true}`)
	}))
	defer upstream.Close()
	app := systemOpsTestApp(control, &Deps{RustEngine: upstream.URL})
	binding := OperatorBinding{OperationClass: "ingestion_collectors_drain", Scope: OperatorScope{RequestID: "collectors"}, IdempotencyKey: "u10-drain-0001"}
	body := operatorActionBody{Scope: binding.Scope, IdempotencyKey: binding.IdempotencyKey}
	url := "/api/system/ops/candle-ingestion/collectors/drain"
	unauthorized, err := app.Test(httptest.NewRequest(http.MethodPost, url, nil))
	if err != nil {
		t.Fatal(err)
	}
	unauthorized.Body.Close()
	if unauthorized.StatusCode != 401 {
		t.Fatal("unauthenticated collector control admitted")
	}
	response, _ := operatorJSONRequest(t, app, http.MethodPost, url, body, "")
	if response.StatusCode < 400 || posts.Load() != 0 {
		t.Fatal("missing challenge admitted")
	}
	body.ChallengeID = issueHTTPChallenge(t, app, binding, "")
	response, _ = operatorJSONRequest(t, app, http.MethodPost, "/api/system/ops/candle-ingestion/collectors/resume", body, "")
	if response.StatusCode < 400 || posts.Load() != 0 {
		t.Fatal("cross-action challenge admitted")
	}
	for i := 0; i < 2; i++ {
		body.ChallengeID = issueHTTPChallenge(t, app, binding, "")
		response, result := operatorJSONRequest(t, app, http.MethodPost, url, body, "")
		if response.StatusCode != 200 || result["drained"] != true {
			t.Fatalf("collector result: %v", result)
		}
	}
	if posts.Load() != 1 {
		t.Fatal("collector replay mutated again")
	}
	binding.Scope.RequestID = "wrong-root"
	if _, err := binding.normalized(); err == nil {
		t.Fatal("unbound collector scope")
	}
}

func TestOpsSessionLocalAutoCookieLifecycleAndTokenNeverExposed(t *testing.T) {
	withLocalAutoOpsMode(t)
	control, _ := newTestOperatorControl(t)
	fixedNow := time.Date(2026, 12, 20, 9, 0, 0, 0, time.UTC)
	control.now = func() time.Time { return fixedNow }
	var upstreamCalls atomic.Int32
	core := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		upstreamCalls.Add(1)
		w.Header().Set("Content-Type", "application/json")
		_, _ = io.WriteString(w, `{"operation":"pause","affected":1,"request_ids":[],"state_authority":"e_ctl"}`)
	}))
	defer core.Close()
	app := opsSessionTestApp(control, &Deps{RustEngine: core.URL, Operator: control})

	var responseBodies []string
	var setCookies []string
	record := func(response *http.Response, body []byte) {
		responseBodies = append(responseBodies, string(body))
		setCookies = append(setCookies, response.Header.Values("Set-Cookie")...)
	}

	response, body := doOpsSessionRequest(t, app, http.MethodGet, "/api/system/ops-session", "localhost:8081", nil, nil)
	record(response, body)
	if response.StatusCode != http.StatusOK || response.Header.Get("Cache-Control") != "no-store" {
		t.Fatalf("GET status=%d cache=%q body=%s", response.StatusCode, response.Header.Get("Cache-Control"), body)
	}
	payload := testkit.DecodeJSON(t, body)
	if payload["authenticated"] != false || payload["mode"] != operatorSessionModeLocalAuto {
		t.Fatalf("unexpected unauthenticated GET payload: %#v", payload)
	}
	if _, exists := payload["expires_at"]; exists {
		t.Fatalf("unauthenticated GET exposed expires_at: %#v", payload)
	}
	if len(response.Header.Values("Set-Cookie")) != 0 {
		t.Fatalf("GET issued a cookie: %v", response.Header.Values("Set-Cookie"))
	}

	response, body = doOpsSessionRequest(t, app, http.MethodPost, "/api/system/ops-session", "localhost:8081", nil,
		map[string]string{operatorCSRFHeader: "1"})
	record(response, body)
	if response.StatusCode != http.StatusOK || response.Header.Get("Cache-Control") != "no-store" {
		t.Fatalf("POST status=%d cache=%q body=%s", response.StatusCode, response.Header.Get("Cache-Control"), body)
	}
	expectedExpires := fixedNow.Add(operatorSessionTTL).Format(time.RFC3339)
	payload = testkit.DecodeJSON(t, body)
	if payload["authenticated"] != true || payload["mode"] != operatorSessionModeLocalAuto || payload["expires_at"] != expectedExpires {
		t.Fatalf("unexpected session payload: %#v", payload)
	}
	cookie := sessionCookieFromResponse(t, response)
	if !cookie.HttpOnly || cookie.SameSite != http.SameSiteStrictMode || cookie.Path != "/api" ||
		cookie.MaxAge != int(operatorSessionTTL.Seconds()) || cookie.Secure {
		t.Fatalf("unexpected cookie attributes: %#v", cookie)
	}
	if !opsSessionValuePattern.MatchString(cookie.Value) || strings.Contains(cookie.Value, testOperatorToken) {
		t.Fatalf("unexpected session cookie value: %q", cookie.Value)
	}
	rawSetCookie := strings.Join(response.Header.Values("Set-Cookie"), "\n")
	lowerSetCookie := strings.ToLower(rawSetCookie)
	for _, needle := range []string{"httponly", "samesite=strict", "path=/api", "max-age=43200"} {
		if !strings.Contains(lowerSetCookie, needle) {
			t.Fatalf("Set-Cookie missing %q: %s", needle, rawSetCookie)
		}
	}
	if strings.Contains(lowerSetCookie, "secure") {
		t.Fatalf("plain HTTP session cookie was Secure: %s", rawSetCookie)
	}

	// Secure is set when TLS terminates in front of nginx.
	for _, proto := range []string{"https", "HTTPS"} {
		response, body = doOpsSessionRequest(t, app, http.MethodPost, "/api/system/ops-session", "localhost:8081", nil,
			map[string]string{operatorCSRFHeader: "1", "X-Forwarded-Proto": proto})
		record(response, body)
		if response.StatusCode != http.StatusOK {
			t.Fatalf("HTTPS POST status=%d body=%s", response.StatusCode, body)
		}
		secureCookie := sessionCookieFromResponse(t, response)
		if !secureCookie.Secure || !strings.Contains(strings.ToLower(strings.Join(response.Header.Values("Set-Cookie"), "\n")), "secure") {
			t.Fatalf("X-Forwarded-Proto=%q cookie was not Secure: %v", proto, response.Header.Values("Set-Cookie"))
		}
	}

	response, body = doOpsSessionRequest(t, app, http.MethodGet, "/api/system/ops-session", "localhost:8081", nil,
		cookieAuthHeaders(cookie.Value, false))
	record(response, body)
	payload = testkit.DecodeJSON(t, body)
	if response.StatusCode != http.StatusOK || payload["authenticated"] != true || payload["mode"] != operatorSessionModeLocalAuto || payload["expires_at"] != expectedExpires {
		t.Fatalf("cookie GET status=%d body=%s", response.StatusCode, body)
	}

	binding := validOperatorBinding()
	challengeBody, _ := json.Marshal(binding)
	response, body = doOpsSessionRequest(t, app, http.MethodPost, "/api/system/ops/challenges", "localhost:8081", challengeBody,
		cookieAuthHeaders(cookie.Value, true))
	record(response, body)
	if response.StatusCode != http.StatusCreated {
		t.Fatalf("cookie challenge status=%d body=%s", response.StatusCode, body)
	}
	challengeID, _ := testkit.DecodeJSON(t, body)["challenge_id"].(string)
	actionBody, _ := json.Marshal(operatorActionBody{
		Scope: binding.Scope, IdempotencyKey: binding.IdempotencyKey, ChallengeID: challengeID,
	})
	response, body = doOpsSessionRequest(t, app, http.MethodPost, "/api/system/ops/candle-ingestion/pause", "localhost:8081", actionBody,
		cookieAuthHeaders(cookie.Value, true))
	record(response, body)
	if response.StatusCode != http.StatusOK || upstreamCalls.Load() != 1 {
		t.Fatalf("cookie mutation status=%d calls=%d body=%s", response.StatusCode, upstreamCalls.Load(), body)
	}

	paths, _ := filepath.Glob(filepath.Join(control.dataRoot, "audit", "operator-ledger-*.jsonl"))
	if len(paths) != 1 {
		t.Fatalf("unexpected audit ledgers: %v", paths)
	}
	ledger, err := os.ReadFile(paths[0])
	if err != nil {
		t.Fatal(err)
	}
	if !bytes.Contains(ledger, []byte(`"phase":"intent"`)) || !bytes.Contains(ledger, []byte(`"phase":"result"`)) {
		t.Fatalf("cookie mutation skipped durable ledger: %s", ledger)
	}
	if strings.Contains(string(ledger), testOperatorToken) || strings.Contains(string(ledger), cookie.Value) {
		t.Fatalf("ledger leaked operator credentials: %s", ledger)
	}
	for _, text := range responseBodies {
		if strings.Contains(text, testOperatorToken) {
			t.Fatalf("response leaked raw operator token: %s", text)
		}
	}
	for _, header := range setCookies {
		if strings.Contains(header, testOperatorToken) {
			t.Fatalf("Set-Cookie leaked raw operator token: %s", header)
		}
	}
	if strings.Contains(cookie.Value, testOperatorToken) {
		t.Fatal("cookie value leaked raw operator token")
	}
}

func TestOpsSessionCookieKeepsRateLimitAndFsyncLedgerIdentity(t *testing.T) {
	withLocalAutoOpsMode(t)
	control, _ := newTestOperatorControl(t)
	fixedNow := time.Date(2026, 12, 20, 9, 0, 0, 0, time.UTC)
	control.now = func() time.Time { return fixedNow }
	var upstreamCalls atomic.Int32
	core := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		upstreamCalls.Add(1)
		w.Header().Set("Content-Type", "application/json")
		_, _ = io.WriteString(w, `{"operation":"start","affected":0,"request_ids":[],"state_authority":"e_ctl"}`)
	}))
	defer core.Close()
	app := opsSessionTestApp(control, &Deps{RustEngine: core.URL, Operator: control})
	cookie, _ := issueOpsSessionCookie(t, app, nil)

	for index := 0; index < 7; index++ {
		binding := OperatorBinding{
			OperationClass: "ingestion_start",
			Scope:          OperatorScope{Asset: "equity_kr"},
			IdempotencyKey: fmt.Sprintf("cookie-rate-%03d", index),
		}
		challengeBody, _ := json.Marshal(binding)
		response, body := doOpsSessionRequest(t, app, http.MethodPost, "/api/system/ops/challenges", "localhost:8081", challengeBody,
			cookieAuthHeaders(cookie.Value, true))
		if response.StatusCode != http.StatusCreated {
			t.Fatalf("challenge %d status=%d body=%s", index, response.StatusCode, body)
		}
		challengeID, _ := testkit.DecodeJSON(t, body)["challenge_id"].(string)
		actionBody, _ := json.Marshal(operatorActionBody{
			Scope: binding.Scope, IdempotencyKey: binding.IdempotencyKey, ChallengeID: challengeID,
		})
		response, body = doOpsSessionRequest(t, app, http.MethodPost, "/api/system/ops/candle-ingestion/start", "localhost:8081", actionBody,
			cookieAuthHeaders(cookie.Value, true))
		if index < 6 && response.StatusCode != http.StatusOK {
			t.Fatalf("allowed mutation %d status=%d body=%s", index, response.StatusCode, body)
		}
		if index == 6 {
			payload := testkit.DecodeJSON(t, body)
			if response.StatusCode != http.StatusTooManyRequests || response.Header.Get("Retry-After") == "" || payload["retry_after"] == nil {
				t.Fatalf("cookie auth bypassed rate limit: status=%d headers=%v body=%s", response.StatusCode, response.Header, body)
			}
		}
	}
	if upstreamCalls.Load() != 6 {
		t.Fatalf("rate-limited request reached upstream: calls=%d", upstreamCalls.Load())
	}
	paths, _ := filepath.Glob(filepath.Join(control.dataRoot, "audit", "operator-ledger-*.jsonl"))
	if len(paths) != 1 {
		t.Fatalf("unexpected audit ledgers: %v", paths)
	}
	ledger, err := os.ReadFile(paths[0])
	if err != nil {
		t.Fatal(err)
	}
	if lines := bytes.Count(ledger, []byte("\n")); lines != 12 {
		t.Fatalf("ledger lines=%d want 12 (6 intent + 6 result): %s", lines, ledger)
	}
	if strings.Contains(string(ledger), testOperatorToken) || strings.Contains(string(ledger), cookie.Value) {
		t.Fatalf("ledger leaked credentials: %s", ledger)
	}
}

func TestOpsSessionPasswordMode(t *testing.T) {
	const adminPassword = "synthetic-admin-passphrase-for-tests"
	t.Setenv("MTD_ADMIN_PASSWORD", adminPassword)
	control, _ := newTestOperatorControl(t)
	fixedNow := time.Date(2026, 12, 20, 9, 0, 0, 0, time.UTC)
	control.now = func() time.Time { return fixedNow }
	app := opsSessionTestApp(control, &Deps{})

	response, body := doOpsSessionRequest(t, app, http.MethodGet, "/api/system/ops-session", "localhost:8081", nil, nil)
	if response.StatusCode != http.StatusOK || response.Header.Get("Cache-Control") != "no-store" {
		t.Fatalf("GET status=%d body=%s", response.StatusCode, body)
	}
	payload := testkit.DecodeJSON(t, body)
	if payload["authenticated"] != false || payload["mode"] != operatorSessionModePasswordRequired {
		t.Fatalf("unexpected password-mode GET: %#v", payload)
	}

	for name, rawBody := range map[string]string{
		"missing-body":   "",
		"malformed-json": "{",
		"wrong-password": `{"password":"wrong-password"}`,
		"empty-password": `{"password":""}`,
		"wrong-type":     `{"password":123}`,
		"unknown-field":  `{"password":"` + adminPassword + `","extra":true}`,
	} {
		t.Run(name, func(t *testing.T) {
			var requestBody []byte
			if rawBody != "" {
				requestBody = []byte(rawBody)
			}
			response, body := doOpsSessionRequest(t, app, http.MethodPost, "/api/system/ops-session", "localhost:8081", requestBody,
				map[string]string{operatorCSRFHeader: "1", "Content-Type": "application/json"})
			if response.StatusCode != http.StatusUnauthorized {
				t.Fatalf("status=%d body=%s", response.StatusCode, body)
			}
			if values := response.Header.Values("Set-Cookie"); len(values) != 0 {
				t.Fatalf("failed password unlocked session: %v", values)
			}
			if strings.Contains(string(body), adminPassword) || strings.Contains(string(body), "wrong-password") {
				t.Fatalf("password leaked in response: %s", body)
			}
		})
	}

	correctBody := []byte(`{"password":"` + adminPassword + `"}`)
	response, body = doOpsSessionRequest(t, app, http.MethodPost, "/api/system/ops-session", "localhost:8081", correctBody,
		map[string]string{operatorCSRFHeader: "1", "Content-Type": "application/json"})
	if response.StatusCode != http.StatusOK || response.Header.Get("Cache-Control") != "no-store" {
		t.Fatalf("correct password status=%d body=%s", response.StatusCode, body)
	}
	payload = testkit.DecodeJSON(t, body)
	if payload["authenticated"] != true || payload["mode"] != operatorSessionModePasswordRequired ||
		payload["expires_at"] != fixedNow.Add(operatorSessionTTL).Format(time.RFC3339) {
		t.Fatalf("unexpected password-mode session payload: %#v", payload)
	}
	cookie := sessionCookieFromResponse(t, response)
	if !cookie.HttpOnly || cookie.SameSite != http.SameSiteStrictMode || cookie.Path != "/api" {
		t.Fatalf("unexpected password-mode cookie attributes: %#v", cookie)
	}
	rawSetCookie := strings.Join(response.Header.Values("Set-Cookie"), "\n")
	if strings.Contains(rawSetCookie, adminPassword) || strings.Contains(rawSetCookie, testOperatorToken) || strings.Contains(cookie.Value, testOperatorToken) {
		t.Fatalf("credential leaked through session cookie: %s", rawSetCookie)
	}
	if strings.Contains(string(body), adminPassword) || strings.Contains(string(body), testOperatorToken) {
		t.Fatalf("credential leaked through session body: %s", body)
	}

	response, body = doOpsSessionRequest(t, app, http.MethodGet, "/api/system/ops-session", "localhost:8081", nil,
		cookieAuthHeaders(cookie.Value, false))
	payload = testkit.DecodeJSON(t, body)
	if response.StatusCode != http.StatusOK || payload["authenticated"] != true || payload["mode"] != operatorSessionModePasswordRequired {
		t.Fatalf("password-mode cookie GET status=%d body=%s", response.StatusCode, body)
	}
	bindingBody, _ := json.Marshal(validOperatorBinding())
	response, body = doOpsSessionRequest(t, app, http.MethodPost, "/api/system/ops/challenges", "localhost:8081", bindingBody,
		cookieAuthHeaders(cookie.Value, true))
	if response.StatusCode != http.StatusCreated {
		t.Fatalf("password-mode cookie ops status=%d body=%s", response.StatusCode, body)
	}
}

func TestBTFeatStopRetainsOperatorChallengeBinding(t *testing.T) {
	for _, family := range []string{"reimport", "period-reset"} {
		t.Run(family, func(t *testing.T) {
			control, _ := newTestOperatorControl(t)
			var calls atomic.Int32
			core := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
				calls.Add(1)
				if r.URL.Path != "/internal/candles/ingestion/"+family+"/stop" {
					t.Error("wrong upstream")
				}
				fmt.Fprint(w, `{"stop_requested":true}`)
			}))
			defer core.Close()
			app := systemOpsTestApp(control, &Deps{RustEngine: core.URL})
			var body any
			var binding OperatorBinding
			if family == "reimport" {
				b := reimportBody{Intent: reimportIntent{RunID: "fixed-run"}, IdempotencyKey: "btfeat-stop-key"}
				binding, _ = reimportBinding(b, "stop")
				b.ChallengeID = issueHTTPChallenge(t, app, binding, "")
				body = b
			} else {
				b := periodResetBody{Intent: periodResetIntent{RunID: "fixed-run", ArtifactSHA256: strings.Repeat("a", 64)}, IdempotencyKey: "btfeat-stop-key"}
				binding, _ = periodResetBinding(b, "stop")
				b.ChallengeID = issueHTTPChallenge(t, app, binding, "")
				body = b
			}
			response, _ := operatorJSONRequest(t, app, http.MethodPost, "/api/system/ops/candle-ingestion/"+family+"/stop", body, "")
			if response.StatusCode != http.StatusOK || calls.Load() != 1 {
				t.Fatal("challenged stop was not delivered")
			}
		})
	}
}

func TestReimportStatusTimeoutAndNormalResponse(t *testing.T) {
	if reimportStatusTimeout < 10*time.Second {
		t.Fatalf("reimportStatusTimeout=%v, want >= 10s", reimportStatusTimeout)
	}
	payload := `{"current_approval_source":"operational","badrow_policy_version":1,"current_approval_revision":3,"current_approval_file_sha256":"` + strings.Repeat("a", 64) + `","current_approval_entry_count":2,"runs":[{"run_id":"fixed-run","unsettled_count":0}]}`
	core := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		w.Header().Set("Content-Type", "application/json")
		_, _ = io.WriteString(w, payload)
	}))
	defer core.Close()
	status, body, err := getReimportStatusRust(context.Background(), core.URL+"/internal/candles/ingestion/reimport/status")
	if err != nil || status != http.StatusOK || string(body) != payload {
		t.Fatalf("status=%d err=%v body=%s", status, err, body)
	}
}
