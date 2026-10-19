package main

import (
	"context"
	"encoding/json"
	"fmt"
	"net/http"
	"os"
	"path/filepath"
	"runtime"
	"strings"
	"sync"
	"sync/atomic"
	"testing"
	"time"
)

func extraKey(t *testing.T) {
	t.Helper()
	t.Setenv("LS_WS_APP_2", "extra-app")
	t.Setenv("LS_WS_SEC_2", "extra-secret")
}
func chartRequest(id string) ExecuteRequest {
	r := executeFixture("t8451", "interactive", map[string]any{"t8451InBlock": map[string]string{"shcode": "005930"}})
	r.RequestID = id
	return r
}
func mockToken(w http.ResponseWriter, r *http.Request) bool {
	if r.URL.Path != "/oauth2/token" {
		return false
	}
	_ = r.ParseForm()
	_, _ = fmt.Fprintf(w, `{"access_token":%q,"expires_in":3600}`, "token-"+r.PostForm.Get("appkey"))
	return true
}
func TestMK1ClosedPoolAndIdentity(t *testing.T) {
	expected := strings.Fields("t1405 t1665 t8412 t8451 t8452 t8409 t8429 g3203 g3204 t2216 t8461 t8464 t8465 t8466 o3103 o3108 o3117 o3139")
	allowed := map[string]bool{}
	for _, tr := range expected {
		allowed[tr] = true
	}
	for tr, c := range officialTRContracts() {
		if (c.Policy == PoolRead) != allowed[tr] {
			t.Fatalf("policy %s", tr)
		}
	}
	for _, tr := range []string{"unknown", "CSPAT00601", "t0424", "COSOQ02701"} {
		if policyForTR(tr) != ProdOnly {
			t.Fatalf("unexpected pool %s", tr)
		}
	}
	slots := []lsWSKey{{Index: 1, App: " prod ", Sec: "sec"}, {Index: 2, App: "extra", Sec: "sec2"}, {Index: 3, App: "extra", Sec: "sec2"}, {Index: 4, App: "half"}}
	p := newCredentialPool("prod", "sec", slots)
	if len(p.keys) != 2 {
		t.Fatalf("duplicate/half key changed budget: %d", len(p.keys))
	}
	moved := newCredentialPool("prod", "sec", []lsWSKey{{Index: 1, App: "extra", Sec: "sec2"}})
	if p.keys[1].ID != moved.keys[1].ID {
		t.Fatal("slot changed identity")
	}
	for _, tr := range []string{"CSPAT00601", "CSPAT00701", "CSPAT00801", "COSAT00301", "COSAT00311", "t0424", "t0425", "CSPAQ12200", "COSAQ00102", "COSOQ00201", "COSOQ02701", "unknown"} {
		for _, lane := range []Lane{LaneExecution, LaneInteractive, LaneBackground} {
			eligible := p.eligible(tr, lane, "")
			if len(eligible) != 1 || !eligible[0].Prod {
				t.Fatalf("PROD boundary %s %v", tr, lane)
			}
		}
	}
	if len(p.eligible("t8451", LaneExecution, "")) != 1 {
		t.Fatal("execution lane bypass")
	}
}
func TestMK1ActualCredentialFailoverAndAttemptBudget(t *testing.T) {
	for _, budget := range []int{1, 2} {
		t.Run(fmt.Sprint(budget), func(t *testing.T) {
			extraKey(t)
			var mu sync.Mutex
			var headers []string
			e, _ := testEgress(t, func(w http.ResponseWriter, r *http.Request) {
				if mockToken(w, r) {
					return
				}
				mu.Lock()
				headers = append(headers, r.Header.Get("Authorization"))
				mu.Unlock()
				if r.Header.Get("Authorization") == "Bearer token-test-app" {
					w.WriteHeader(401)
					_, _ = w.Write([]byte(`{"error":"unauthorized"}`))
					return
				}
				_, _ = w.Write([]byte(`{"rsp_cd":"00000"}`))
			})
			req := chartRequest("failover")
			req.MaxPhysicalAttempts = budget
			out, err := e.Execute(context.Background(), req)
			if err != nil {
				t.Fatal(err)
			}
			if out.Attempts != budget || len(headers) != budget {
				t.Fatalf("physical count %+v %v", out, headers)
			}
			if headers[0] != "Bearer token-test-app" {
				t.Fatal(headers)
			}
			if budget == 1 {
				if out.Result != "credential_unavailable" || out.AllEligibleUnavailable {
					t.Fatalf("key-local result %+v", out)
				}
			} else if out.Result != "success" || headers[1] != "Bearer token-extra-app" {
				t.Fatalf("failover %+v %v", out, headers)
			}
			again, _ := e.Execute(context.Background(), req)
			if again.Attempts != out.Attempts || len(headers) != budget {
				t.Fatal("dedupe resent")
			}
			caps, _ := json.Marshal(e.Capabilities())
			if strings.Contains(string(caps), "extra-app") || strings.Contains(string(caps), "secret") || strings.Contains(string(caps), "token-") {
				t.Fatal("capabilities leaked credential")
			}
		})
	}
}
func TestMK1ProdFailureNeverRoutesOrdersOrAccountsToExtra(t *testing.T) {
	extraKey(t)
	var business atomic.Int64
	e, _ := testEgress(t, func(w http.ResponseWriter, r *http.Request) {
		if mockToken(w, r) {
			return
		}
		business.Add(1)
		_, _ = w.Write([]byte(`{"rsp_cd":"00000"}`))
	})
	e.coordinator.quarantine(keyFingerprint(e.appKey))
	for _, tr := range []string{"CSPAT00801", "COSAT00301", "COSAT00311", "t0424", "t0425", "CSPAQ12200", "COSAQ00102", "COSOQ00201", "COSOQ02701"} {
		// Additional rates are configured before any request under scheduler ownership.
		e.coordinator.stateOp(func(_ map[string]*trState) { e.coordinator.rates[tr] = time.Millisecond })
		lane := "execution"
		if !e.contracts[tr].Order {
			lane = "interactive"
		}
		req := executeFixture(tr, lane, map[string]any{tr + "InBlock1": map[string]string{}})
		req.RequestID = tr
		if _, err := e.Execute(context.Background(), req); err == nil || !strings.Contains(err.Error(), "no transport allowlist entry") {
			t.Fatalf("%s was not rejected before admission: %v", tr, err)
		}
	}
	if business.Load() != 0 {
		t.Fatal("PROD outage sent a business request")
	}
	for _, tr := range []string{"CSPAT00601", "CSPAT00701"} {
		req := executeFixture(tr, "interactive", map[string]any{tr + "InBlock1": map[string]string{}})
		if _, err := e.Execute(context.Background(), req); err == nil {
			t.Fatal("order lane forgery admitted")
		}
	}
}
func TestMK1BoundaryRejectsMismatchedCredentialWithoutSend(t *testing.T) {
	extraKey(t)
	e, count := testEgress(t, func(w http.ResponseWriter, r *http.Request) { t.Error("unexpected physical send") })
	p, err := e.coordinator.Acquire(context.Background(), AcquireRequest{Caller: "test", TR: "t8451", Lane: "interactive", hold: true})
	if err != nil {
		t.Fatal(err)
	}
	defer e.coordinator.Release(p)
	r, _ := http.NewRequest("POST", "http://mock/stock/chart", nil)
	r.Header.Set("Authorization", "Bearer wrong")
	for _, entry := range []tokenEntry{{keyID: keyFingerprint("extra-app"), value: "wrong"}, {keyID: p.KeyID, value: "correct"}} {
		if e.checkCredentialBoundary(p, entry, r) == nil {
			t.Fatal("mismatch accepted")
		}
	}
	if count.Load() != 0 {
		t.Fatal("boundary sent")
	}
}
func TestMK1RESTExpirySingleflightAndStaleGeneration(t *testing.T) {
	var issued atomic.Int64
	e, _ := testEgress(t, func(w http.ResponseWriter, r *http.Request) {
		if r.URL.Path == "/oauth2/token" {
			issued.Add(1)
			time.Sleep(15 * time.Millisecond)
			_, _ = w.Write([]byte(`{"access_token":"same-token","expires_in":3600}`))
			return
		}
		_, _ = w.Write([]byte(`{"rsp_cd":"00000"}`))
	})
	id := keyFingerprint(e.appKey)
	old := tokenEntry{keyID: id, generation: 7, value: "same-token", expires: time.Now().Add(time.Minute)}
	e.tokens[id] = old
	var wg sync.WaitGroup
	for n := 0; n < 12; n++ {
		wg.Add(1)
		go func(n int) {
			defer wg.Done()
			if _, err := e.Execute(context.Background(), chartRequest(fmt.Sprint(n))); err != nil {
				t.Error(err)
			}

		}(n)
	}
	wg.Wait()
	if issued.Load() != 1 {
		t.Fatalf("refresh count %d", issued.Load())
	}
	if e.invalidateGeneration(old) {
		t.Fatal("old generation invalidated new token with same token text")
	}
	if _, err := e.token(context.Background(), "prod"); err != nil {
		t.Fatal(err)
	}
	if issued.Load() != 1 {
		t.Fatal("late error reminted")
	}
}
func TestMK1RecoveryProbeIsSingleAndBusinessWaits(t *testing.T) {
	var issued, business atomic.Int64
	entered := make(chan struct{})
	resume := make(chan struct{})
	e, _ := testEgress(t, func(w http.ResponseWriter, r *http.Request) {
		if r.URL.Path == "/oauth2/token" {
			if issued.Add(1) == 1 {
				close(entered)
			}
			<-resume
			mockToken(w, r)
			return
		}
		business.Add(1)
		_, _ = w.Write([]byte(`{"rsp_cd":"00000"}`))
	})
	e.pool.cooldown = time.Millisecond
	e.coordinator.quarantine(keyFingerprint(e.appKey))
	time.Sleep(2 * time.Millisecond)
	done := make(chan struct{})
	go func() { defer close(done); _, _ = e.Execute(context.Background(), chartRequest("probe")) }()
	<-entered
	var wg sync.WaitGroup
	for i := 0; i < 8; i++ {
		wg.Add(1)
		go func(i int) {
			defer wg.Done()
			out, err := e.Execute(context.Background(), chartRequest(fmt.Sprint(i)))
			if err != nil || out.Result != "credential_unavailable" || !out.AllEligibleUnavailable {
				t.Errorf("during probe %+v %v", out, err)
			}
		}(i)
	}
	wg.Wait()
	if business.Load() != 0 || issued.Load() != 1 {
		t.Fatal("business or duplicate probe sent")
	}
	close(resume)
	<-done
	if business.Load() != 1 || !e.pool.healthy(keyFingerprint(e.appKey)) {
		t.Fatal("probe did not recover")
	}
}
func TestMK1RequestFirstSchedulingAndAging(t *testing.T) {
	now := time.Now()
	pool := newCredentialPool("prod", "sec", []lsWSKey{{App: "extra", Sec: "sec"}})
	c := &Coordinator{pool: pool}
	states := map[string]*trState{}
	// PROD delayed, additional key ready: interactive must not wait for PROD.
	poolState(states, pool.keys[0].ID, "t8451").nextAllowed = now.Add(time.Second)
	background := &pending{ctx: context.Background(), lane: LaneBackground, enqueued: now, request: AcquireRequest{TR: "t8451"}}
	interactive := &pending{ctx: context.Background(), lane: LaneInteractive, enqueued: now, request: AcquireRequest{TR: "t8451"}}
	i, key, _ := c.choosePool([]*pending{background, interactive}, states, now)
	if i != 1 || key != pool.keys[1].ID {
		t.Fatal("request/key selection order")
	}
	// Each later interactive arrival loses to the aged background, even with a
	// finite older execution request ahead of it. No fixed wait bound asserted.
	older := &pending{ctx: context.Background(), lane: LaneExecution, enqueued: now.Add(-time.Second), request: AcquireRequest{TR: "t8451"}}
	queue := []*pending{older, background}
	progress := false
	for step := 0; step < 4; step++ {
		at := now.Add(time.Minute + time.Duration(step)*time.Second)
		queue = append(queue, &pending{ctx: context.Background(), lane: LaneInteractive, enqueued: at, request: AcquireRequest{TR: "t8451"}})
		i, _, _ = c.choosePool(queue, states, at)
		if queue[i] == background {
			progress = true
			break
		}
		queue = append(queue[:i], queue[i+1:]...)
	}
	if !progress {
		t.Fatal("background starved")
	}
	states = map[string]*trState{}
	_, key, _ = c.choosePool([]*pending{interactive}, states, now)
	if key != pool.keys[0].ID {
		t.Fatal("tie not PROD")
	}
}
func TestMK1RestoreLegacyFingerprintCircuitAndHealth(t *testing.T) {
	path := filepath.Join(t.TempDir(), "ledger.jsonl")
	now := time.Now()
	raw, _ := json.Marshal(map[string]any{"kind": "grant", "tr": "t8451", "timestamp": now.UTC().Format(time.RFC3339Nano)})
	if err := os.WriteFile(path, append(raw, '\n'), 0600); err != nil {
		t.Fatal(err)
	}
	rates := map[string]time.Duration{"t8451": time.Second}
	c := NewCoordinator(path, rates)
	p := newCredentialPool("prod", "sec", []lsWSKey{{Index: 2, App: "extra", Sec: "s"}})
	c.setPool(p)
	c.stateOp(func(states map[string]*trState) {
		if !poolState(states, p.keys[0].ID, "t8451").nextAllowed.After(now) {
			t.Error("legacy not PROD")
		}
		if !poolState(states, p.keys[1].ID, "t8451").nextAllowed.IsZero() {
			t.Error("legacy polluted extra")
		}
		s := poolState(states, p.keys[1].ID, "t8451")
		s.nextAllowed = now.Add(2 * time.Second)
		s.circuitOpen = now.Add(3 * time.Second)
		s.failures = 12
		_ = c.persistRate(p.keys[1].ID, "t8451", s)
	})
	c.quarantine(p.keys[0].ID)
	c.Close()
	next := NewCoordinator(path, rates)
	defer next.Close()
	moved := newCredentialPool("prod", "sec", []lsWSKey{{Index: 1, App: "extra", Sec: "s"}, {Index: 3, App: "extra", Sec: "s"}})
	next.setPool(moved)
	next.stateOp(func(states map[string]*trState) {
		s := poolState(states, moved.keys[1].ID, "t8451")
		if !s.circuitOpen.Equal(now.Add(3*time.Second)) || s.failures != 12 || !s.nextAllowed.Equal(now.Add(2*time.Second)) {
			t.Error("lost keyed restore")
		}
	})
	if moved.healthy(p.keys[0].ID) || len(moved.keys) != 2 {
		t.Fatal("restart lost health or duplicated budget")
	}
}
func TestMK1SlowTokenPreparationDoesNotBurst(t *testing.T) {
	const interval = 40 * time.Millisecond
	var oauth, business atomic.Int64
	var mu sync.Mutex
	var events []map[string]any
	entered, resume := make(chan struct{}), make(chan struct{})
	var release sync.Once
	defer release.Do(func() { close(resume) })
	e, _ := testEgressWithLedgerFailure(t, func(w http.ResponseWriter, r *http.Request) {
		if r.URL.Path == "/oauth2/token" {
			if oauth.Add(1) == 1 {
				close(entered)
			}
			<-resume
			mockToken(w, r)
			return
		}
		business.Add(1)
		_, _ = w.Write([]byte(`{"rsp_cd":"00000"}`))
	}, func(event map[string]any) error {
		if event["tr"] == "t8451" {
			if event["kind"] == "rate_state" {
				// rate_state has no permit ID or cause. Observe only BeginSend's
				// synchronous append, never an interleaved completion/Release.
				var pcs [16]uintptr
				frames := runtime.CallersFrames(pcs[:runtime.Callers(2, pcs[:])])
				reservation := false
				for {
					frame, more := frames.Next()
					if strings.HasSuffix(frame.Function, "(*Coordinator).BeginSend.func1") {
						reservation = true
						break
					}
					if !more {
						break
					}
				}
				if !reservation {
					return nil
				}
			}
			mu.Lock()
			events = append(events, event)
			mu.Unlock()
		}
		return nil
	})
	e.coordinator.stateOp(func(_ map[string]*trState) { e.coordinator.rates["t8451"] = interval })
	var wg sync.WaitGroup
	for n := 0; n < 3; n++ {
		wg.Add(1)
		go func(n int) {
			defer wg.Done()
			out, err := e.Execute(context.Background(), chartRequest(fmt.Sprint(n)))
			if err != nil || out.Result != "success" || out.Attempts != 1 {
				t.Errorf("request: %+v err=%v", out, err)
			}
		}(n)
	}
	<-entered
	e.coordinator.stateOp(func(states map[string]*trState) {
		state := poolState(states, keyFingerprint(e.appKey), "t8451")
		// Advance the scheduling observation beyond the early grant's interval,
		// while OAuth is still blocked. Ownership must prevent another grant.
		later := state.nextAllowed.Add(2 * interval)
		waiting := &pending{ctx: context.Background(), lane: LaneInteractive, enqueued: later, request: AcquireRequest{TR: "t8451"}}
		index, _, _ := e.coordinator.choosePool([]*pending{waiting}, states, later)
		if state.owner == "" || index != -1 {
			t.Error("token preparation did not retain the held permit")
		}
		// Expire the early reservation without sleeping. BeginSend must replace
		// it with a full interval measured from the send boundary.
		state.nextAllowed = time.Now().Add(-interval)
	})
	release.Do(func() { close(resume) })
	wg.Wait()
	if oauth.Load() != 1 || business.Load() != 3 {
		t.Fatalf("oauth=%d business=%d", oauth.Load(), business.Load())
	}
	mu.Lock()
	defer mu.Unlock()
	var due, sendStarted time.Time
	grants, reservations := 0, 0
	awaitingReservation := false
	for _, event := range events {
		at, err := time.Parse(time.RFC3339Nano, event["timestamp"].(string))
		if err != nil {
			t.Fatal(err)
		}
		switch event["kind"] {
		case "grant":
			grants++
			if awaitingReservation {
				t.Fatal("grant before pending send reservation")
			}
			if at.Before(due) {
				t.Fatalf("grant before previous send interval: grant=%v due=%v", at, due)
			}
		case "send_started":
			if awaitingReservation {
				t.Fatal("send before pending send reservation")
			}
			sendStarted = at
			awaitingReservation = true
		case "rate_state":
			// Only BeginSend records reach here. Held ownership prevents another
			// grant/send until this reservation has been persisted.
			if !awaitingReservation {
				t.Fatal("reservation without a pending send")
			}
			awaitingReservation = false
			due, err = time.Parse(time.RFC3339Nano, event["next_allowed"].(string))
			if err != nil {
				t.Fatal(err)
			}
			reservations++
			if sendStarted.IsZero() || due.Before(sendStarted.Add(interval)) {
				t.Fatalf("send did not reserve the full interval: send=%v due=%v", sendStarted, due)
			}
		}
	}
	if grants != 3 || reservations != 3 || awaitingReservation {
		t.Fatalf("grants=%d send reservations=%d", grants, reservations)
	}
}
func TestMK1DuplicateSlotsShareOAuthFlight(t *testing.T) {
	extraKey(t)
	t.Setenv("LS_WS_APP_1", "extra-app")
	t.Setenv("LS_WS_SEC_1", "extra-secret")
	var issued atomic.Int64
	e, _ := testEgress(t, func(w http.ResponseWriter, r *http.Request) {
		issued.Add(1)
		time.Sleep(time.Millisecond)
		mockToken(w, r)
	})
	var wg sync.WaitGroup
	for _, slot := range []string{"prod#ws1", "prod#ws2"} {
		wg.Add(1)
		go func(slot string) {
			defer wg.Done()
			if _, err := e.tokenFor(context.Background(), slot, "extra-app", "extra-secret", slot); err != nil {
				t.Error(err)
			}
		}(slot)
	}
	wg.Wait()
	if issued.Load() != 1 {
		t.Fatalf("duplicate minted %d times", issued.Load())
	}
}

// A mock RoundTripper proves transport loss keeps the order's physical budget
// at one, even when an additional credential is available for chart reads.
type mkTransport func(*http.Request) (*http.Response, error)

func (f mkTransport) RoundTrip(r *http.Request) (*http.Response, error) { return f(r) }

func TestMK1ThrottleIsKeyTRLocalAndExpiredCircuitResumes(t *testing.T) {
	extraKey(t)
	e, _ := testEgress(t, func(w http.ResponseWriter, r *http.Request) {
		if mockToken(w, r) {
			return
		}
		_, _ = w.Write([]byte(`{"rsp_cd":"00000"}`))
	})
	prod, extra := keyFingerprint(e.appKey), keyFingerprint("extra-app")
	e.coordinator.stateOp(func(states map[string]*trState) {
		for n := 0; n < 12; n++ {
			e.coordinator.applyReport(states, Report{KeyID: prod, TR: "t8451", Sent: true, Result: "throttle"})
		}
		if !poolState(states, prod, "t8451").circuitOpen.After(time.Now()) {
			t.Error("throttle circuit absent")
		}
		if !poolState(states, extra, "t8451").circuitOpen.IsZero() || !poolState(states, prod, "g3204").circuitOpen.IsZero() {
			t.Error("throttle escaped key/TR")
		}
	})
	out, err := e.Execute(context.Background(), chartRequest("throttled-prod"))
	if err != nil || out.KeyID != extra {
		t.Fatalf("%+v %v", out, err)
	}
	e.coordinator.stateOp(func(states map[string]*trState) {
		s := poolState(states, prod, "t8451")
		s.circuitOpen = time.Now().Add(-time.Second)
		s.nextAllowed = time.Time{}
	})
	out, err = e.Execute(context.Background(), chartRequest("resumed-prod"))
	if err != nil || out.KeyID != prod {
		t.Fatalf("%+v %v", out, err)
	}
}
func TestMK1CanceledAcquisitionDoesNotLeakHeldPermit(t *testing.T) {
	e, _ := testEgress(t, func(w http.ResponseWriter, r *http.Request) {
		if mockToken(w, r) {
			return
		}
		_, _ = w.Write([]byte(`{"rsp_cd":"00000"}`))
	})
	for n := 0; n < 40; n++ {
		ctx, cancel := context.WithCancel(context.Background())
		go cancel()
		p, err := e.coordinator.Acquire(ctx, AcquireRequest{Caller: "test", TR: "t8451", Lane: "interactive", hold: true})
		if err == nil {
			e.coordinator.Release(p)
		}
	}
	ctx, cancel := context.WithTimeout(context.Background(), time.Second)
	defer cancel()
	out, err := e.Execute(ctx, chartRequest("after-cancels"))
	if err != nil || out.Result != "success" {
		t.Fatalf("reservation leaked %+v %v", out, err)
	}
}

func TestMK1IdleHealthAndCircuitSurviveAllLedgerRotations(t *testing.T) {
	ledger := filepath.Join(t.TempDir(), "ledger.jsonl")
	rates := map[string]time.Duration{"t8451": time.Millisecond}
	c := NewCoordinator(ledger, rates)
	pool := newCredentialPool("prod", "sec", nil)
	c.setPool(pool)
	id := pool.keys[0].ID
	c.quarantine(id)
	until := time.Now().Add(time.Minute)
	c.stateOp(func(states map[string]*trState) {
		s := poolState(states, id, "t8451")
		s.circuitOpen = until
		s.failures = 12
		_ = c.persistRate(id, "t8451", s)
	})
	c.mu.Lock()
	c.ledgerMaxBytes = 512
	c.ledgerKeep = 1
	c.mu.Unlock()
	for n := 0; n < 10; n++ {
		if err := c.appendEntry(map[string]any{"kind": "unrelated", "padding": strings.Repeat("x", 600)}); err != nil {
			t.Fatal(err)
		}
	}
	c.Close()
	restored := NewCoordinator(ledger, rates)
	defer restored.Close()
	p := newCredentialPool("prod", "sec", nil)
	restored.setPool(p)
	if p.healthy(id) {
		t.Fatal("rotation forgot idle quarantine")
	}
	restored.stateOp(func(states map[string]*trState) {
		if !poolState(states, id, "t8451").circuitOpen.Equal(until) {
			t.Error("rotation forgot idle circuit")
		}
	})
}

func TestMK1QuarantineAfterTokenPreparationReselectsBeforePhysicalSend(t *testing.T) {
	extraKey(t)
	var business atomic.Int64
	e, _ := testEgress(t, func(w http.ResponseWriter, r *http.Request) {
		if mockToken(w, r) {
			return
		}
		business.Add(1)
		if r.Header.Get("Authorization") != "Bearer token-extra-app" {
			t.Error("quarantined credential was sent")
		}
		_, _ = w.Write([]byte(`{"rsp_cd":"00000"}`))
	})
	checks := 0
	e.now = func() time.Time {
		checks++
		if checks == 2 {
			e.coordinator.quarantine(keyFingerprint(e.appKey))
		}
		return time.Now()
	}
	req := chartRequest("quarantine-race")
	req.MaxPhysicalAttempts = 1
	out, err := e.Execute(context.Background(), req)
	if err != nil || out.Result != "success" || out.Attempts != 1 || business.Load() != 1 {
		t.Fatalf("remaining physical budget lost: %+v %v count=%d", out, err, business.Load())
	}
}
