package handlers

import (
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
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
	if response.StatusCode != http.StatusServiceUnavailable || !strings.Contains(string(body), "operator credential is unavailable") {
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
