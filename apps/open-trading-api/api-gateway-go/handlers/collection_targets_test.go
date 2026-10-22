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

	add := OperatorBinding{OperationClass: collectionTargetsAddClass, Scope: OperatorScope{Asset: "equity_us"}, IdempotencyKey: "targets-add-001"}
	wrongScope, _ := operatorJSONRequest(t, app, http.MethodPost, "/api/collection-targets/us/symbols", collectionTargetsBody{
		Scope: OperatorScope{Asset: "equity_kr"}, IdempotencyKey: add.IdempotencyKey, ChallengeID: issueHTTPChallenge(t, app, add, ""), Codes: []string{"AAPL"},
	}, "")
	if wrongScope.StatusCode != http.StatusBadRequest || calls.Load() != 0 {
		t.Fatalf("scope mismatch status=%d calls=%d", wrongScope.StatusCode, calls.Load())
	}

	response, result := operatorJSONRequest(t, app, http.MethodPost, "/api/collection-targets/us/symbols", collectionTargetsBody{
		Scope: add.Scope, IdempotencyKey: add.IdempotencyKey, ChallengeID: issueHTTPChallenge(t, app, add, ""), Codes: []string{"AAPL"},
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
	if err := json.Unmarshal([]byte(strings.SplitN(seen[0], " ", 3)[2]), &addBody); err != nil || len(addBody) != 1 {
		t.Fatalf("core must receive only the codes: %q", seen[0])
	}
	if !strings.HasPrefix(seen[0], "POST /api/collection-targets/us/symbols ") || seen[1] != "DELETE /api/collection-targets/us/symbols/AAPL " {
		t.Fatalf("wrong core requests: %q", seen)
	}
}
