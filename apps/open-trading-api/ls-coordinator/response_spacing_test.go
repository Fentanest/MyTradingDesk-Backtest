package main

import (
	"context"
	"encoding/json"
	"net/http"
	"os"
	"path/filepath"
	"sync"
	"testing"
	"time"
)

func TestResponseGuardActualEgressAcrossReadTRs(t *testing.T) {
	for _, tr := range []string{"g3203", "g3204", "t8451"} {
		t.Run(tr, func(t *testing.T) {
			var mu sync.Mutex
			var starts, ends []time.Time
			entered := make(chan struct{})
			release := make(chan struct{})
			egress, _ := testEgress(t, func(w http.ResponseWriter, r *http.Request) {
				if r.URL.Path == "/oauth2/token" {
					_, _ = w.Write([]byte(`{"access_token":"token","expires_in":3600}`))
					return
				}
				mu.Lock()
				n := len(starts)
				now := time.Now()
				early := n > 0 && (len(ends) == 0 || now.Sub(ends[len(ends)-1]) < responseProtectionInterval)
				starts = append(starts, now)
				mu.Unlock()
				if n == 0 {
					close(entered)
					<-release
				}
				mu.Lock()
				ends = append(ends, time.Now())
				mu.Unlock()
				if early {
					w.WriteHeader(http.StatusInternalServerError)
					_, _ = w.Write([]byte(`{"rsp_cd":"IGW00201"}`))
					return
				}
				_, _ = w.Write([]byte(`{"rsp_cd":"00000"}`))
			})
			egress.now = time.Now // actual wire timing; no fixed business-clock fixture
			req := executeFixture(tr, "background", map[string]any{
				tr + "InBlock": map[string]any{"symbol": "AAPL", "shcode": "005930", "exchcd": "82", "exchgubun": "K"},
			})
			req.MaxPhysicalAttempts = 1
			first := make(chan ExecuteResponse, 1)
			go func() {
				r, e := egress.Execute(context.Background(), req)
				if e != nil {
					r.Result = e.Error()
				}
				first <- r
			}()
			<-entered
			req.RequestID = "req-second"
			req.LogicalWorkID = "work-second"
			second := make(chan ExecuteResponse, 1)
			go func() {
				r, e := egress.Execute(context.Background(), req)
				if e != nil {
					r.Result = e.Error()
				}
				second <- r
			}()
			time.Sleep(30 * time.Millisecond)
			mu.Lock()
			during := len(starts)
			mu.Unlock()
			close(release)
			a, b := <-first, <-second
			if during != 1 || a.Status != http.StatusOK || b.Status != http.StatusOK {
				t.Fatalf("during=%d first=%+v second=%+v", during, a, b)
			}
			mu.Lock()
			gap := starts[1].Sub(ends[0])
			mu.Unlock()
			if gap < responseProtectionInterval {
				t.Fatalf("wire response gap=%s want >=%s", gap, responseProtectionInterval)
			}
			t.Logf("%s response-complete to next actual send=%s", tr, gap)
		})
	}
}

func TestResponseGuardDueBoundaryAndExecutionUnchanged(t *testing.T) {
	at := time.Date(2026, 12, 11, 5, 0, 0, 0, time.UTC)
	ctx := context.Background()
	reads := []*pending{{id: "read", lane: LaneInteractive, request: AcquireRequest{TR: "t8451"}, ctx: ctx}}
	for _, tc := range []struct {
		name string
		now  time.Time
		want int
	}{
		{"just_completed", at, -1},
		{"before_guard_499ms", at.Add(499 * time.Millisecond), -1},
		{"guard_elapsed_500ms", at.Add(500 * time.Millisecond), 0},
	} {
		t.Run(tc.name, func(t *testing.T) {
			state := &trState{nextAllowed: at.Add(-time.Second), responseReady: at.Add(responseProtectionInterval)}
			i, wake := choose(reads, map[string]*trState{"t8451": state}, tc.now)
			if i != tc.want {
				t.Fatalf("index=%d want=%d wake=%s", i, tc.want, wake)
			}
			if i < 0 && !wake.Equal(at.Add(responseProtectionInterval)) {
				t.Fatalf("wake=%s want=%s", wake, at.Add(responseProtectionInterval))
			}
		})
	}

	// Execution lane (e.g. oauth2-token) must bypass the read-side response gate.
	execPending := []*pending{{id: "oauth", lane: LaneExecution, request: AcquireRequest{TR: "oauth2-token"}, ctx: ctx}}
	blockedState := &trState{nextAllowed: at, responseReady: at.Add(time.Hour), inFlightID: "read", inFlightUntil: at.Add(time.Minute)}
	if i, _ := choose(execPending, map[string]*trState{"oauth2-token": blockedState}, at); i != 0 {
		t.Fatalf("execution lane delayed by response gate in choose: %d", i)
	}

	egress, _ := testEgress(t, func(w http.ResponseWriter, r *http.Request) {})
	if err := egress.coordinator.stateOp(func(states map[string]*trState) {
		key := egress.pool.keys[0].ID
		s := poolState(states, key, "oauth2-token")
		s.nextAllowed = at
		s.responseReady = at.Add(time.Hour)
		s.inFlightID = "read"
		s.inFlightUntil = at.Add(time.Minute)
		p := []*pending{{id: "oauth", lane: LaneExecution, request: AcquireRequest{TR: "oauth2-token", targetKey: key}, ctx: ctx}}
		if i, _, _ := egress.coordinator.choosePool(p, states, at); i != 0 {
			t.Errorf("execution lane delayed by response gate in choosePool: %d", i)
		}
	}); err != nil {
		t.Fatal(err)
	}
}

func TestResponseGuardMissingCompletionUsesTransportDeadline(t *testing.T) {
	c := NewCoordinator(filepath.Join(t.TempDir(), "ledger.jsonl"), map[string]time.Duration{"read": time.Millisecond})
	defer c.Close()
	req := AcquireRequest{Caller: "fixture", TR: "read", Lane: "interactive", hold: true}
	first, err := c.Acquire(context.Background(), req)
	if err != nil {
		t.Fatal(err)
	}
	deadline := time.Now().Add(50 * time.Millisecond)
	if err = c.BeginSend(first, "", deadline); err != nil {
		t.Fatal(err)
	}
	ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
	defer cancel()
	next, err := c.Acquire(ctx, req)
	if err != nil {
		t.Fatal(err)
	}
	at, err := time.Parse(time.RFC3339Nano, next.GrantedAt)
	if err != nil {
		t.Fatal(err)
	}
	if at.Before(deadline.Add(responseProtectionInterval)) {
		t.Fatalf("missing callback released early: granted=%s want>=%s", at, deadline.Add(responseProtectionInterval))
	}
	c.Release(next)
}

func TestResponseGuardRestoreFromSendTerminalOnRestart(t *testing.T) {
	ledgerPath := filepath.Join(t.TempDir(), "ledger.jsonl")
	terminalAt := time.Now().UTC()
	entries := []map[string]any{
		{
			"kind": "send_terminal", "id": "p-read", "request_id": "req-1",
			"caller": "core-engine", "tr": "t8451", "key_id": "",
			"lane":      "background-repair/backfill",
			"timestamp": terminalAt.Format(time.RFC3339Nano),
			"response":  ExecuteResponse{RequestID: "req-1", TR: "t8451", Status: 200, Result: "success"},
		},
		{
			"kind": "send_terminal", "id": "p-exec", "request_id": "req-exec",
			"caller": "ls-coordinator-egress", "tr": "oauth2-token", "key_id": "",
			"lane":      "execution/account-critical",
			"timestamp": terminalAt.Format(time.RFC3339Nano),
			"response":  ExecuteResponse{RequestID: "req-exec", TR: "oauth2-token", Status: 200, Result: "success"},
		},
	}
	var raw []byte
	for _, entry := range entries {
		b, err := json.Marshal(entry)
		if err != nil {
			t.Fatal(err)
		}
		raw = append(raw, b...)
		raw = append(raw, '\n')
	}
	if err := os.WriteFile(ledgerPath, raw, 0o640); err != nil {
		t.Fatal(err)
	}

	c := NewCoordinator(ledgerPath, map[string]time.Duration{
		"t8451":        time.Millisecond,
		"oauth2-token": time.Millisecond,
	})
	defer c.Close()

	wantReady := terminalAt.Add(responseProtectionInterval)
	if err := c.stateOp(func(states map[string]*trState) {
		readState := poolState(states, "", "t8451")
		if !readState.responseReady.Equal(wantReady) {
			t.Errorf("restored read responseReady=%s want=%s", readState.responseReady, wantReady)
		}
		execState := poolState(states, "", "oauth2-token")
		if !execState.responseReady.IsZero() {
			t.Errorf("execution lane send_terminal unexpectedly set responseReady=%s", execState.responseReady)
		}
	}); err != nil {
		t.Fatal(err)
	}

	// Verify setPool migrates legacy unkeyed responseReady to the PROD key.
	pool := newCredentialPool("prod-app", "prod-sec", nil)
	c.setPool(pool)
	if err := c.stateOp(func(states map[string]*trState) {
		migrated := poolState(states, pool.keys[0].ID, "t8451")
		if !migrated.responseReady.Equal(wantReady) {
			t.Errorf("setPool did not migrate responseReady: got=%s want=%s", migrated.responseReady, wantReady)
		}
	}); err != nil {
		t.Fatal(err)
	}

	// Acquiring on the restored coordinator must wait until at least terminalAt + 500ms.
	p, err := c.Acquire(context.Background(), AcquireRequest{Caller: "core-engine", TR: "t8451", Lane: "background"})
	if err != nil {
		t.Fatal(err)
	}
	grantedAt, err := time.Parse(time.RFC3339Nano, p.GrantedAt)
	if err != nil {
		t.Fatal(err)
	}
	if grantedAt.Before(wantReady) {
		t.Fatalf("restored coordinator granted before 500ms response guard: granted=%s want>=%s", grantedAt, wantReady)
	}
}

func TestResponseGuardMultiKeyPoolIsolation(t *testing.T) {
	extraKey(t)
	var mu sync.Mutex
	var firstCompleted time.Time
	var thirdArrived time.Time
	firstStarted := make(chan struct{})
	releaseFirst := make(chan struct{})
	callNum := 0

	egress, _ := testEgress(t, func(w http.ResponseWriter, r *http.Request) {
		if mockToken(w, r) {
			return
		}
		mu.Lock()
		callNum++
		n := callNum
		if n == 3 {
			thirdArrived = time.Now()
		}
		mu.Unlock()
		if n == 1 {
			close(firstStarted)
			<-releaseFirst
			mu.Lock()
			firstCompleted = time.Now()
			mu.Unlock()
		}
		_, _ = w.Write([]byte(`{"rsp_cd":"00000"}`))
	})
	egress.now = time.Now

	if len(egress.pool.keys) < 2 {
		t.Fatalf("expected multi-key pool (>=2), got %d", len(egress.pool.keys))
	}

	// Deterministic scheduler check: when key#1 is in its 500ms response guard,
	// choosePool must immediately select key#2 for the same TR without waiting.
	at := time.Date(2026, 12, 11, 6, 0, 0, 0, time.UTC)
	k1, k2 := egress.pool.keys[0].ID, egress.pool.keys[1].ID
	if err := egress.coordinator.stateOp(func(states map[string]*trState) {
		s1 := poolState(states, k1, "t8451")
		s2 := poolState(states, k2, "t8451")
		s1.nextAllowed = at.Add(-time.Second)
		s1.responseReady = at.Add(responseProtectionInterval)
		s2.nextAllowed = at.Add(-time.Second)
		s2.responseReady = time.Time{}
		q := []*pending{{id: "p-pool", lane: LaneInteractive, request: AcquireRequest{TR: "t8451"}, ctx: context.Background()}}
		idx, chosen, wake := egress.coordinator.choosePool(q, states, at)
		if idx != 0 || chosen != k2 || !wake.IsZero() {
			t.Errorf("choosePool while key#1 guarded: idx=%d chosen=%q want=%q wake=%s", idx, chosen, k2, wake)
		}
		// Reset deterministic fixture state before wire test.
		s1.nextAllowed, s1.responseReady = time.Time{}, time.Time{}
		s2.nextAllowed, s2.responseReady = time.Time{}, time.Time{}
	}); err != nil {
		t.Fatal(err)
	}

	// Pre-mint tokens for both keys so OAuth timing does not confound key#2 dispatch.
	for _, k := range egress.pool.keys {
		if _, err := egress.tokenLease(context.Background(), k.App, k.Sec, "ls:key:"+k.ID, false, false); err != nil {
			t.Fatalf("pre-mint key %s: %v", k.ID, err)
		}
	}

	// First request runs on key#1 with slow response, finishing and entering its 500ms guard.
	req1 := chartRequest("pool-guard-1")
	req1.MaxPhysicalAttempts = 1
	res1Ch := make(chan ExecuteResponse, 1)
	go func() {
		r, err := egress.Execute(context.Background(), req1)
		if err != nil {
			t.Errorf("req1 failed: %v", err)
		}
		res1Ch <- r
	}()
	<-firstStarted
	time.Sleep(25 * time.Millisecond)
	close(releaseFirst)
	res1 := <-res1Ch
	if res1.Status != http.StatusOK {
		t.Fatalf("req1 unexpected response: %+v", res1)
	}

	// Immediately issue a second request for the same TR while key#1 is in its 500ms
	// response protection window. key#2 must be granted immediately without waiting 500ms.
	req2 := chartRequest("pool-guard-2")
	req2.MaxPhysicalAttempts = 1
	res2, err := egress.Execute(context.Background(), req2)
	if err != nil {
		t.Fatalf("req2 failed: %v", err)
	}
	if res2.Status != http.StatusOK {
		t.Fatalf("req2 unexpected response: %+v", res2)
	}
	if res2.KeyID == res1.KeyID {
		t.Fatalf("req2 reused key#1 (%s) instead of immediately switching to key#2", res1.KeyID)
	}
	if res2.QueueWaitMS >= 250 {
		t.Fatalf("req2 queue_wait_ms=%d on key#2 while only key#1 was in 500ms response guard", res2.QueueWaitMS)
	}

	// A third request immediately afterwards sees both keys guarded and must wait
	// until key#1's 500ms response protection window expires.
	req3 := chartRequest("pool-guard-3")
	req3.MaxPhysicalAttempts = 1
	res3, err := egress.Execute(context.Background(), req3)
	if err != nil {
		t.Fatalf("req3 failed: %v", err)
	}
	if res3.Status != http.StatusOK {
		t.Fatalf("req3 unexpected response: %+v", res3)
	}
	mu.Lock()
	gapSinceFirst := thirdArrived.Sub(firstCompleted)
	mu.Unlock()
	if gapSinceFirst < responseProtectionInterval {
		t.Fatalf("req3 arrived before key#1's 500ms guard elapsed: %s", gapSinceFirst)
	}
	t.Logf("multi-key isolation: key1=%s key2=%s req2_queue_wait_ms=%d req3_key=%s gap_since_key1=%s", res1.KeyID, res2.KeyID, res2.QueueWaitMS, res3.KeyID, gapSinceFirst)
}
