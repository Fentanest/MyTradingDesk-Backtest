package handlers

import (
	"encoding/json"
	"io"
	"net/http"
	"net/http/httptest"
	"strings"
	"sync/atomic"
	"testing"

	"github.com/gofiber/fiber/v2"
)

// 변경은 운영자 인증·범위 일치·챌린지를 모두 지나야 core 에 닿고, core 에는 값만 간다.
func TestCollectionTargetsMutationsRequireOperatorChallenge(t *testing.T) {
	control, _ := newTestOperatorControl(t)
	var calls atomic.Int32
	var seen []string
	core := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		calls.Add(1)
		body, _ := io.ReadAll(r.Body)
		if r.Header.Get("Authorization") != "" {
			t.Error("operator bearer forwarded to core")
		}
		seen = append(seen, r.Method+" "+r.URL.Path+" "+string(body))
		w.Header().Set("Content-Type", "application/json")
		_, _ = io.WriteString(w, `{"status":"success","market":"us","targets":{"version":2}}`)
	}))
	defer core.Close()
	deps := &Deps{Operator: control, RustEngine: core.URL, DataRoot: t.TempDir()}
	app := fiber.New()
	RegisterCollectionTargets(app.Group("/api/collection-targets"), deps)
	RegisterSystemOps(app.Group("/api/system/ops", control.RequireOperator), deps)

	unauthenticated, err := app.Test(httptest.NewRequest(http.MethodPost, "/api/collection-targets/us/symbols", strings.NewReader(`{"codes":["AAPL"]}`)))
	if err != nil {
		t.Fatal(err)
	}
	_ = unauthenticated.Body.Close()
	if unauthenticated.StatusCode != http.StatusUnauthorized || calls.Load() != 0 {
		t.Fatalf("unauthenticated add status=%d calls=%d", unauthenticated.StatusCode, calls.Load())
	}

	add := OperatorBinding{OperationClass: collectionTargetsAddClass, Scope: collectionTargetsValueScope(collectionTargetsAddClass, "us", "AAPL"), IdempotencyKey: "targets-add-001"}
	wrongScope, _ := operatorJSONRequest(t, app, http.MethodPost, "/api/collection-targets/us/symbols", collectionTargetsBody{
		Scope: OperatorScope{Asset: "equity_us"}, IdempotencyKey: add.IdempotencyKey, ChallengeID: issueHTTPChallenge(t, app, add, ""), Codes: []string{"AAPL"},
	}, "")
	if wrongScope.StatusCode != http.StatusBadRequest || calls.Load() != 0 {
		t.Fatalf("scope mismatch status=%d calls=%d", wrongScope.StatusCode, calls.Load())
	}
	// 챌린지가 값을 묶는다: AAPL 로 받은 범위로 다른 코드를 보낼 수 없다.
	wrongValue, _ := operatorJSONRequest(t, app, http.MethodPost, "/api/collection-targets/us/symbols", collectionTargetsBody{
		Scope: add.Scope, IdempotencyKey: add.IdempotencyKey, ChallengeID: issueHTTPChallenge(t, app, add, ""), Codes: []string{"MSFT"},
	}, "")
	if wrongValue.StatusCode != http.StatusBadRequest || calls.Load() != 0 {
		t.Fatalf("value mismatch status=%d calls=%d", wrongValue.StatusCode, calls.Load())
	}

	response, result := operatorJSONRequest(t, app, http.MethodPost, "/api/collection-targets/us/symbols", collectionTargetsBody{
		Scope: add.Scope, IdempotencyKey: add.IdempotencyKey, ChallengeID: issueHTTPChallenge(t, app, add, ""), Codes: []string{" aapl"},
	}, "")
	if response.StatusCode != http.StatusOK || result["request_id"] == nil || calls.Load() != 1 {
		t.Fatalf("add status=%d result=%#v calls=%d", response.StatusCode, result, calls.Load())
	}

	remove := OperatorBinding{OperationClass: collectionTargetsRemoveClass, Scope: OperatorScope{Symbol: "US:AAPL"}, IdempotencyKey: "targets-remove-001"}
	response, _ = operatorJSONRequest(t, app, http.MethodDelete, "/api/collection-targets/us/symbols/AAPL", collectionTargetsBody{
		Scope: remove.Scope, IdempotencyKey: remove.IdempotencyKey, ChallengeID: issueHTTPChallenge(t, app, remove, ""),
	}, "")
	if response.StatusCode != http.StatusOK || calls.Load() != 2 {
		t.Fatalf("remove status=%d calls=%d", response.StatusCode, calls.Load())
	}
	var addBody map[string]any
	if err := json.Unmarshal([]byte(strings.SplitN(seen[0], " ", 3)[2]), &addBody); err != nil || len(addBody) != 1 || len(addBody["codes"].([]any)) != 1 || addBody["codes"].([]any)[0] != "AAPL" {
		t.Fatalf("core must receive only the codes: %q", seen[0])
	}
	if !strings.HasPrefix(seen[0], "POST /api/collection-targets/us/symbols ") || seen[1] != "DELETE /api/collection-targets/us/symbols/AAPL " {
		t.Fatalf("wrong core requests: %q", seen)
	}
}

func TestCandleTrashMutationUsesBoundOperatorChallenge(t *testing.T) {
	control, _ := newTestOperatorControl(t)
	var calls atomic.Int32
	core := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		calls.Add(1)
		if r.URL.Path != "/api/candle-trash/us" || r.Header.Get("Authorization") != "" {
			t.Errorf("unexpected forwarding: %s", r.URL.Path)
		}
		w.Header().Set("Content-Type", "application/json")
		_, _ = io.WriteString(w, `{"items":[]}`)
	}))
	defer core.Close()
	app := fiber.New()
	deps := &Deps{Operator: control, RustEngine: core.URL, DataRoot: t.TempDir()}
	RegisterCollectionTargets(app.Group("/api/collection-targets"), deps)
	RegisterSystemOps(app.Group("/api/system/ops", control.RequireOperator), deps)
	for _, path := range []string{"/api/collection-targets/us/trash", "/api/collection-targets/us/trash/restore"} {
		r, err := app.Test(httptest.NewRequest(http.MethodPost, path, strings.NewReader(`{"codes":["AAPL"]}`)))
		if err != nil {
			t.Fatal(err)
		}
		r.Body.Close()
		if r.StatusCode != http.StatusUnauthorized || calls.Load() != 0 {
			t.Fatalf("unauthenticated trash: %d", r.StatusCode)
		}
	}
	binding := OperatorBinding{OperationClass: candleTrashDeleteClass, Scope: collectionTargetsValueScope(candleTrashDeleteClass, "us", "AAPL"), IdempotencyKey: "trash-delete-001"}
	wrong, _ := operatorJSONRequest(t, app, http.MethodPost, "/api/collection-targets/us/trash", collectionTargetsBody{Scope: binding.Scope, IdempotencyKey: binding.IdempotencyKey, ChallengeID: issueHTTPChallenge(t, app, binding, ""), Codes: []string{"MSFT"}}, "")
	if wrong.StatusCode != http.StatusBadRequest || calls.Load() != 0 {
		t.Fatal("trash challenge did not bind symbols")
	}
	r, _ := operatorJSONRequest(t, app, http.MethodPost, "/api/collection-targets/us/trash", collectionTargetsBody{Scope: binding.Scope, IdempotencyKey: binding.IdempotencyKey, ChallengeID: issueHTTPChallenge(t, app, binding, ""), Codes: []string{"AAPL"}}, "")
	if r.StatusCode != http.StatusOK || calls.Load() != 1 {
		t.Fatalf("trash mutation status=%d calls=%d", r.StatusCode, calls.Load())
	}
}

func TestCollectionTargetsMinutePolicyRequiresBoundOperatorAndReplays(t *testing.T) {
	for _, market := range []string{"kr", "us"} {
		t.Run(market, func(t *testing.T) {
			control, _ := newTestOperatorControl(t)
			var calls atomic.Int32
			path := "/api/collection-targets/" + market + "/minute-policy"
			codes := []string{"AAPL", "MSFT"}
			if market == "kr" {
				codes = []string{"0009K0", "A1234567890B"}
			}
			core := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
				calls.Add(1)
				if r.Method != http.MethodPost || r.URL.Path != path ||
					r.Header.Get("Authorization") != "" || r.Header.Get("Idempotency-Key") != "" {
					t.Errorf("unexpected forwarding: %s %s", r.Method, r.URL.Path)
				}
				var body minutePolicy
				if err := json.NewDecoder(r.Body).Decode(&body); err != nil {
					t.Errorf("decode core request: %v", err)
				}
				if body.Action != "bulk_selected" || body.Enabled == nil || *body.Enabled ||
					strings.Join(body.Codes, ",") != strings.Join(codes, ",") || body.ExpectedVersion == nil {
					t.Errorf("wrong core request: %#v", body)
				}
				w.Header().Set("Content-Type", "application/json")
				if body.ExpectedVersion != nil && *body.ExpectedVersion == 199 {
					w.WriteHeader(http.StatusConflict)
				}
				_, _ = io.WriteString(w, `{"targets":{"version":201}}`)
			}))
			defer core.Close()
			app := fiber.New()
			deps := &Deps{Operator: control, RustEngine: core.URL, DataRoot: t.TempDir()}
			RegisterCollectionTargets(app.Group("/api/collection-targets"), deps)
			RegisterSystemOps(app.Group("/api/system/ops", control.RequireOperator), deps)

			const key = "targets-minute-001"
			binding := OperatorBinding{
				OperationClass: collectionTargetsMinutePolicyClass,
				Scope:          collectionTargetsValueScope(collectionTargetsMinutePolicyClass, market, "bulk_selected|false|"+strings.Join(codes, ",")+"||200"),
				IdempotencyKey: key,
			}
			enabled, version := false, uint64(200)
			body := collectionTargetsBody{
				Scope: binding.Scope, IdempotencyKey: key, Action: "bulk_selected", Enabled: &enabled,
				Codes: []string{" " + strings.ToLower(codes[0]), codes[1]}, ExpectedVersion: &version,
			}
			send := func(auth bool, header string) (int, map[string]any) {
				t.Helper()
				payload, err := json.Marshal(body)
				if err != nil {
					t.Fatal(err)
				}
				req := httptest.NewRequest(http.MethodPost, path, strings.NewReader(string(payload)))
				req.Header.Set("Content-Type", "application/json")
				if header != "" {
					req.Header.Set("Idempotency-Key", header)
				}
				if auth {
					req.Header.Set("Authorization", "Bearer "+testOperatorToken)
				}
				res, err := app.Test(req, -1)
				if err != nil {
					t.Fatal(err)
				}
				defer res.Body.Close()
				var result map[string]any
				if err := json.NewDecoder(res.Body).Decode(&result); err != nil {
					t.Fatal(err)
				}
				return res.StatusCode, result
			}
			if status, _ := send(false, key); status != http.StatusUnauthorized {
				t.Fatalf("unauthenticated: %d", status)
			}
			body.ChallengeID = issueHTTPChallenge(t, app, binding, "")
			if status, _ := send(true, ""); status != http.StatusBadRequest {
				t.Fatalf("missing idempotency header: %d", status)
			}
			if status, _ := send(true, "different-key"); status != http.StatusBadRequest {
				t.Fatalf("mismatched idempotency header: %d", status)
			}
			version++
			if status, _ := send(true, key); status != http.StatusBadRequest {
				t.Fatalf("unbound revision: %d", status)
			}
			version--
			if status, _ := send(true, key); status != http.StatusOK || calls.Load() != 1 {
				t.Fatalf("valid policy status=%d calls=%d", status, calls.Load())
			}
			body.ChallengeID = issueHTTPChallenge(t, app, binding, "")
			if status, result := send(true, key); status != http.StatusOK || result["deduplicated"] != true || calls.Load() != 1 {
				t.Fatalf("replayed policy status=%d result=%#v calls=%d", status, result, calls.Load())
			}
			version = 199
			binding.IdempotencyKey = "targets-minute-stale"
			binding.Scope = collectionTargetsValueScope(collectionTargetsMinutePolicyClass, market, "bulk_selected|false|"+strings.Join(codes, ",")+"||199")
			body.IdempotencyKey, body.Scope = binding.IdempotencyKey, binding.Scope
			body.ChallengeID = issueHTTPChallenge(t, app, binding, "")
			if status, _ := send(true, binding.IdempotencyKey); status != http.StatusConflict || calls.Load() != 2 {
				t.Fatalf("stale policy status=%d calls=%d", status, calls.Load())
			}
		})
	}
}
