package main

import (
	"context"
	"encoding/json"
	"errors"
	"os"
	"path/filepath"
	"strings"
	"sync/atomic"
	"testing"
	"time"
)

func TestLedgerWriterSlowDiskKeepsHeartbeatAndDurableGrantOrder(t *testing.T) {
	for _, mode := range []string{"fsync", "ledger_lock"} {
		t.Run(mode, func(t *testing.T) {
			entered, release := make(chan struct{}), make(chan struct{})
			firstSynced, secondSynced := make(chan struct{}), make(chan struct{})
			var calls atomic.Int32
			syncFile := func(file *os.File) error {
				n := calls.Add(1)
				if mode == "fsync" && n == 2 {
					close(entered)
					<-release
				}
				started := time.Now()
				err := file.Sync()
				switch n {
				case 2:
					close(firstSynced)
					if elapsed := time.Since(started); elapsed > time.Second {
						t.Logf("%s: first grant fsync took %s", mode, elapsed)
					}
				case 3:
					close(secondSynced)
					if elapsed := time.Since(started); elapsed > time.Second {
						t.Logf("%s: second grant fsync took %s", mode, elapsed)
					}
				}
				return err
			}
			c := newCoordinatorWithSync(filepath.Join(t.TempDir(), "ledger.jsonl"), map[string]time.Duration{"read": time.Millisecond}, nil, syncFile)
			defer c.Close()
			if err := c.stateOp(func(_ map[string]*trState) {}); err != nil {
				t.Fatal(err)
			}
			unlocked := false
			if mode == "ledger_lock" {
				c.ledgerMu.Lock()
			}
			defer func() {
				if !unlocked {
					if mode == "ledger_lock" {
						c.ledgerMu.Unlock()
					} else {
						close(release)
					}
				}
			}()
			type answer struct {
				p   Permit
				err error
			}
			first := make(chan answer, 1)
			second := make(chan answer, 1)
			go func() {
				p, err := c.Acquire(context.Background(), AcquireRequest{Caller: "fixture", TR: "read", Lane: "execution", WorkUnit: "first"})
				first <- answer{p, err}
			}()
			if mode == "fsync" {
				select {
				case <-entered:
				case <-time.After(3 * time.Second):
					t.Fatal("sync not entered")
				}
			}
			until := time.Now().Add(ledgerStallLimit + 300*time.Millisecond)
			for time.Now().Before(until) {
				select {
				case got := <-first:
					t.Fatalf("permit before durable fsync: %+v", got)
				case <-time.After(50 * time.Millisecond):
				}
				if err := c.watchdogReady(); err != nil {
					t.Fatalf("disk wait stopped heartbeat: %v", err)
				}
			}
			status := c.LedgerStatus()
			if status.Pending != 1 || !status.Stalled || status.OldestMS < 5000 {
				t.Fatalf("ledger status=%+v", status)
			}
			if err := c.Ready(); err == nil || !strings.Contains(err.Error(), "ledger delayed") {
				t.Fatalf("ready=%v", err)
			}
			go func() {
				p, err := c.Acquire(context.Background(), AcquireRequest{Caller: "fixture", TR: "read", Lane: "execution", WorkUnit: "second"})
				second <- answer{p, err}
			}()
			// A scheduler operation still completes while disk is blocked.
			checked := make(chan struct{})
			go func() { _ = c.stateOp(func(_ map[string]*trState) {}); close(checked) }()
			select {
			case <-checked:
			case <-time.After(time.Second):
				t.Fatal("scheduler blocked on disk")
			}
			if c.LedgerStatus().Pending != 1 {
				t.Fatal("stalled ledger admitted another grant")
			}
			if mode == "ledger_lock" {
				c.ledgerMu.Unlock()
			} else {
				close(release)
			}
			unlocked = true
			var a, b answer
			select {
			case <-firstSynced:
			case <-time.After(30 * time.Second):
				t.Fatal("first grant fsync did not complete")
			}
			select {
			case a = <-first:
			case <-time.After(3 * time.Second):
				t.Fatal("first grant not delivered")
			}
			select {
			case <-secondSynced:
			case <-time.After(30 * time.Second):
				t.Fatal("second grant fsync did not complete")
			}
			select {
			case b = <-second:
			case <-time.After(3 * time.Second):
				t.Fatal("second grant not delivered")
			}
			if a.err != nil || b.err != nil || a.p.ID == b.p.ID {
				t.Fatalf("grants: %+v %+v", a, b)
			}
			data, err := os.ReadFile(c.ledger)
			if err != nil {
				t.Fatal(err)
			}
			var ids []string
			for _, line := range strings.Split(string(data), "\n") {
				var event map[string]any
				if json.Unmarshal([]byte(line), &event) == nil && event["kind"] == "grant" {
					ids = append(ids, event["id"].(string))
				}
			}
			if len(ids) != 2 || ids[0] != a.p.ID || ids[1] != b.p.ID {
				t.Fatalf("durable grant order=%v", ids)
			}
			if err := c.Ready(); err != nil {
				t.Fatal(err)
			}
			t.Logf("%s: blocked %dms; heartbeat alive; durable grants=%v", mode, status.OldestMS, ids)
		})
	}
}

func TestLedgerWriterSyncFailureReturnsNoPermit(t *testing.T) {
	var calls atomic.Int32
	c := newCoordinatorWithSync(filepath.Join(t.TempDir(), "ledger.jsonl"), map[string]time.Duration{"read": time.Millisecond}, nil, func(file *os.File) error {
		if calls.Add(1) == 2 {
			return errors.New("fixture fsync failure")
		}
		return file.Sync()
	})
	defer c.Close()
	for i := 0; i < 2; i++ {
		p, err := c.Acquire(context.Background(), AcquireRequest{Caller: "fixture", TR: "read", Lane: "execution"})
		if err == nil || p.ID != "" {
			t.Fatalf("failed sync delivered permit: %+v err=%v", p, err)
		}
	}
	if c.healthy.Load() || c.Ready() == nil {
		t.Fatal("durability failure remained ready")
	}
	if got := c.LedgerStatus(); got.Durable || !strings.Contains(got.Failure, "fixture fsync failure") {
		t.Fatalf("failure status=%+v", got)
	}
	watch := startWatchdog(c.stop, time.Millisecond, c.watchdogReady)
	select {
	case err := <-watch:
		if err == nil || !strings.Contains(err.Error(), "fixture fsync failure") {
			t.Fatalf("watchdog failure=%v", err)
		}
	case <-time.After(2 * time.Second):
		t.Fatal("watchdog missed permanent ledger failure")
	}
	c.mu.RLock()
	for _, count := range c.granted {
		if count != 0 {
			t.Error("failed grant counted")
		}
	}
	c.mu.RUnlock()
	c.Close()
	// A fresh process on the repaired disk regains durable admission.
	recovered := NewCoordinator(c.ledger, c.rates)
	defer recovered.Close()
	permit, err := recovered.Acquire(context.Background(), AcquireRequest{Caller: "fixture", TR: "read", Lane: "execution"})
	if err != nil || permit.ID == "" || recovered.Ready() != nil {
		t.Fatalf("repaired restart: %+v err=%v", permit, err)
	}
}

func TestLedgerWriterRealSchedulerDeadlockIsDetected(t *testing.T) {
	c := NewCoordinator(filepath.Join(t.TempDir(), "ledger.jsonl"), map[string]time.Duration{"read": time.Millisecond})
	entered, release := make(chan struct{}), make(chan struct{})
	defer c.Close()
	defer close(release)
	c.stateOps <- func(_ map[string]*trState) { close(entered); <-release }
	<-entered
	watch := startWatchdog(c.stop, 20*time.Millisecond, c.watchdogReady)
	select {
	case err := <-watch:
		if err == nil || !strings.Contains(err.Error(), "heartbeat stale") {
			t.Fatalf("watchdog=%v", err)
		}
	case <-time.After(schedulerHeartbeatLimit + time.Second):
		t.Fatal("watchdog missed a real scheduler deadlock")
	}
}

func TestLedgerWriterPreservesRecordNumbers(t *testing.T) {
	c := NewCoordinator(filepath.Join(t.TempDir(), "ledger.jsonl"), nil)
	defer c.Close()
	if err := c.appendEntry(map[string]any{"kind": "number_fixture", "value": int64(9223372036854775807)}); err != nil {
		t.Fatal(err)
	}
	body, err := os.ReadFile(c.ledger)
	if err != nil {
		t.Fatal(err)
	}
	if !strings.Contains(string(body), `"value":9223372036854775807`) {
		t.Fatal("writer changed the original numeric record")
	}
}

func TestLedgerWriterBrokenStartupNeverBecomesReady(t *testing.T) {
	parent := filepath.Join(t.TempDir(), "not-a-directory")
	if err := os.WriteFile(parent, []byte("fixture"), 0600); err != nil {
		t.Fatal(err)
	}
	c := NewCoordinator(filepath.Join(parent, "ledger.jsonl"), map[string]time.Duration{"read": time.Millisecond})
	defer c.Close()
	if c.Ready() == nil || c.LedgerStatus().Failure == "" {
		t.Fatal("broken startup became ready or lost failure cause")
	}
	p, err := c.Acquire(context.Background(), AcquireRequest{Caller: "fixture", TR: "read", Lane: "execution"})
	if err == nil || p.ID != "" || c.watchdogReady() == nil {
		t.Fatalf("broken startup admitted permit or suppressed restart: %+v err=%v", p, err)
	}
}

// BT has no order journal/response gate. Exercise its actual held send API.
func TestLedgerWriterBeginSendWaitsOutsideScheduler(t *testing.T) {
	entered, release := make(chan struct{}), make(chan struct{})
	var calls atomic.Int32
	c := newCoordinatorWithSync(filepath.Join(t.TempDir(), "ledger.jsonl"), map[string]time.Duration{"read": time.Millisecond}, nil, func(file *os.File) error {
		if calls.Add(1) == 3 {
			close(entered)
			<-release
		}
		return file.Sync()
	})
	defer c.Close()
	released := false
	defer func() {
		if !released {
			close(release)
		}
	}()
	p, err := c.Acquire(context.Background(), AcquireRequest{Caller: "fixture", TR: "read", Lane: "interactive", hold: true})
	if err != nil {
		t.Fatal(err)
	}
	result := make(chan error, 1)
	go func() { result <- c.BeginSend(p, p.KeyID, time.Time{}) }()
	select {
	case <-entered:
	case <-time.After(3 * time.Second):
		t.Fatal("rate-state fsync not entered")
	}
	checked := make(chan error, 1)
	go func() { checked <- c.stateOp(func(_ map[string]*trState) {}) }()
	select {
	case err := <-checked:
		if err != nil {
			t.Fatal(err)
		}
	case <-time.After(3 * time.Second):
		t.Fatal("send persistence blocked scheduler")
	}
	if err := c.watchdogReady(); err != nil {
		t.Fatal(err)
	}
	select {
	case err := <-result:
		t.Fatalf("send returned before fsync: %v", err)
	default:
	}
	after := time.Now()
	close(release)
	released = true
	select {
	case err := <-result:
		if err != nil {
			t.Fatal(err)
		}
	case <-time.After(3 * time.Second):
		t.Fatal("durable send not released")
	}
	if err := c.stateOp(func(states map[string]*trState) {
		state := poolState(states, p.KeyID, p.TR)
		if state.owner != "" || state.nextAllowed.Before(after) {
			t.Errorf("send state not advanced after durability: %+v", state)
		}
	}); err != nil {
		t.Fatal(err)
	}
}

func TestLedgerWriterShutdownDrainsAndRejectsUndeliveredGrant(t *testing.T) {
	entered, release := make(chan struct{}), make(chan struct{})
	var calls atomic.Int32
	path := filepath.Join(t.TempDir(), "ledger.jsonl")
	c := newCoordinatorWithSync(path, map[string]time.Duration{"read": time.Millisecond}, nil, func(file *os.File) error {
		if calls.Add(1) == 2 {
			close(entered)
			<-release
		}
		return file.Sync()
	})
	defer c.Close()
	released := false
	defer func() {
		if !released {
			close(release)
		}
	}()
	type answer struct {
		permit Permit
		err    error
	}
	result := make(chan answer, 1)
	go func() {
		p, e := c.Acquire(context.Background(), AcquireRequest{Caller: "fixture", TR: "read", Lane: "interactive"})
		result <- answer{p, e}
	}()
	select {
	case <-entered:
	case <-time.After(3 * time.Second):
		t.Fatal("grant fsync not entered")
	}
	stopped := make(chan struct{})
	go func() { c.stopScheduling(); close(stopped) }()
	select {
	case <-stopped:
	case <-time.After(3 * time.Second):
		t.Fatal("scheduler shutdown blocked on disk")
	}
	select {
	case a := <-result:
		if a.err == nil || a.permit.ID != "" {
			t.Fatalf("undelivered grant escaped shutdown: %+v", a)
		}
	case <-time.After(3 * time.Second):
		t.Fatal("pending caller not rejected")
	}
	drained := make(chan struct{})
	go func() { c.closeLedgerWriter(); close(drained) }()
	if c.LedgerStatus().Pending == 0 {
		t.Fatal("blocked disk lost pending record")
	}
	close(release)
	released = true
	select {
	case <-drained:
	case <-time.After(3 * time.Second):
		t.Fatal("ledger did not drain")
	}
	body, err := os.ReadFile(path)
	if err != nil {
		t.Fatal(err)
	}
	grants, rejected := 0, 0
	for _, line := range strings.Split(string(body), "\n") {
		var entry map[string]any
		if json.Unmarshal([]byte(line), &entry) != nil {
			continue
		}
		switch entry["kind"] {
		case "grant":
			grants++
		case "shutdown_reject":
			rejected++
		}
	}
	if grants != 1 || rejected != 1 {
		t.Fatalf("durable shutdown journal grants=%d rejected=%d", grants, rejected)
	}
	recovered := NewCoordinator(path, c.rates)
	defer recovered.Close()
	if p, e := recovered.Acquire(context.Background(), AcquireRequest{Caller: "fixture", TR: "read", Lane: "interactive"}); e != nil || p.ID == "" {
		t.Fatalf("restart failed: %+v %v", p, e)
	}
}

func TestLedgerWriterEmptyPathRejectsReadinessAndAcquireWithOriginalCause(t *testing.T) {
	c := NewCoordinator("", map[string]time.Duration{"read": time.Millisecond})
	defer c.Close()
	if c.Ready() == nil {
		t.Fatal("empty ledger path became ready")
	}
	before := c.LedgerStatus()
	if before.Durable || !strings.Contains(before.Failure, "ledger path is empty") {
		t.Fatalf("missing original empty-path cause: %+v", before)
	}
	ctx, cancel := context.WithTimeout(context.Background(), 3*time.Second)
	defer cancel()
	permit, err := c.Acquire(ctx, AcquireRequest{Caller: "fixture", TR: "read", Lane: "interactive"})
	if err == nil || permit.ID != "" || errors.Is(err, context.DeadlineExceeded) {
		t.Fatalf("empty-path admission was not rejected: %+v %v", permit, err)
	}
	after := c.LedgerStatus()
	if after.Durable || after.Failure != before.Failure {
		t.Fatalf("original cause changed: before=%+v after=%+v", before, after)
	}
	if err := c.watchdogReady(); err == nil || !strings.Contains(err.Error(), before.Failure) {
		t.Fatalf("watchdog lost original cause: %v", err)
	}
}
