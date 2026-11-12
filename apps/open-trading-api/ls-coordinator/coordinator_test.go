package main

import (
	"context"
	"fmt"
	"os"
	"path/filepath"
	"strings"
	"testing"
	"time"
)

func TestPerTRSpacingAndInteractivePriority(t *testing.T) {
	c := NewCoordinator(filepath.Join(t.TempDir(), "ledger.jsonl"), map[string]time.Duration{"t8451": 40 * time.Millisecond})
	defer c.Close()
	ctx, cancel := context.WithTimeout(context.Background(), time.Second)
	defer cancel()
	first, err := c.Acquire(ctx, AcquireRequest{Caller: "seed", TR: "t8451", Lane: "background"})
	if err != nil {
		t.Fatal(err)
	}
	if first.WaitMS > 20 {
		t.Fatalf("first permit waited %dms", first.WaitMS)
	}

	background := make(chan Permit, 1)
	go func() {
		permit, _ := c.Acquire(ctx, AcquireRequest{Caller: "repair", TR: "t8451", Lane: "background"})
		background <- permit
	}()
	time.Sleep(5 * time.Millisecond)
	interactive := make(chan Permit, 1)
	go func() {
		permit, _ := c.Acquire(ctx, AcquireRequest{Caller: "ui", TR: "t8451", Lane: "interactive"})
		interactive <- permit
	}()

	gotInteractive := <-interactive
	gotBackground := <-background
	if gotInteractive.GrantedAt >= gotBackground.GrantedAt {
		t.Fatalf("interactive was not granted first: interactive=%s background=%s", gotInteractive.GrantedAt, gotBackground.GrantedAt)
	}
}

func TestSustainedBackgroundYieldsToExecutionAndInteractiveThenResumes(t *testing.T) {
	c := NewCoordinator(filepath.Join(t.TempDir(), "ledger.jsonl"), map[string]time.Duration{"t8451": 70 * time.Millisecond})
	defer c.Close()
	ctx, cancel := context.WithTimeout(context.Background(), 2*time.Second)
	defer cancel()
	if _, err := c.Acquire(ctx, AcquireRequest{Caller: "seed", TR: "t8451", Lane: "background"}); err != nil {
		t.Fatal(err)
	}
	type result struct {
		lane string
		at   string
		err  error
	}
	results := make(chan result, 5)
	submit := func(caller, lane string) {
		go func() {
			permit, err := c.Acquire(ctx, AcquireRequest{Caller: caller, TR: "t8451", Lane: lane})
			results <- result{lane: permit.Lane, at: permit.GrantedAt, err: err}
		}()
	}
	for index := 0; index < 3; index++ {
		submit(fmt.Sprintf("background-%d", index), "background")
	}
	deadline := time.Now().Add(time.Second)
	for {
		c.mu.RLock()
		queued := c.queued
		c.mu.RUnlock()
		if queued >= 3 {
			break
		}
		if time.Now().After(deadline) {
			t.Fatal("background load did not queue")
		}
		time.Sleep(time.Millisecond)
	}
	submit("interactive", "interactive")
	submit("execution", "execution")
	for {
		c.mu.RLock()
		queued := c.queued
		c.mu.RUnlock()
		if queued >= 5 {
			break
		}
		if time.Now().After(deadline) {
			t.Fatal("higher-priority load did not queue")
		}
		time.Sleep(time.Millisecond)
	}

	order := make([]string, 0, 5)
	for range 5 {
		item := <-results
		if item.err != nil {
			t.Fatal(item.err)
		}
		order = append(order, item.lane)
	}
	if order[0] != LaneExecution.String() || order[1] != LaneInteractive.String() {
		t.Fatalf("higher lanes did not receive the first eligible slots: %v", order)
	}
	for _, lane := range order[2:] {
		if lane != LaneBackground.String() {
			t.Fatalf("background did not resume after higher load ended: %v", order)
		}
	}
}

func TestUnknownTRAndLaneFailClosed(t *testing.T) {
	c := NewCoordinator(filepath.Join(t.TempDir(), "ledger.jsonl"), map[string]time.Duration{"t8451": time.Millisecond})
	defer c.Close()
	if _, err := c.Acquire(context.Background(), AcquireRequest{Caller: "x", TR: "missing", Lane: "interactive"}); err == nil {
		t.Fatal("unknown TR must fail closed")
	}
	if _, err := c.Acquire(context.Background(), AcquireRequest{Caller: "x", TR: "t8451", Lane: "mystery"}); err == nil {
		t.Fatal("unknown lane must fail closed")
	}
}

func TestReadinessFailsClosedWhenLedgerCannotBeWritten(t *testing.T) {
	c := NewCoordinator("/dev/full", map[string]time.Duration{"t8451": time.Millisecond})
	defer c.Close()
	if err := c.Ready(); err == nil || !strings.Contains(err.Error(), "not durable") {
		t.Fatalf("unwritable ledger remained ready: %v", err)
	}
}

func TestLedgerCorrelatesGrantAndActualSendReport(t *testing.T) {
	ledger := filepath.Join(t.TempDir(), "repair-ledger", "ls-request-ledger.jsonl")
	c := NewCoordinator(ledger, map[string]time.Duration{"t8452": time.Millisecond})
	permit, err := c.Acquire(context.Background(), AcquireRequest{
		Caller: "repair-w2", TR: "t8452", Lane: "background", Cursor: "20260825:101500", WorkUnit: "005930:20260825",
	})
	if err != nil {
		t.Fatal(err)
	}
	c.Report(Report{ID: permit.ID, Caller: "repair-w2", TR: "t8452", Lane: permit.Lane, Sent: true, Result: "success", Progress: true})
	deadline := time.Now().Add(time.Second)
	for {
		body, _ := os.ReadFile(ledger)
		text := string(body)
		if strings.Contains(text, `"kind":"grant"`) && strings.Contains(text, `"kind":"report"`) {
			if strings.Count(text, permit.ID) != 2 {
				t.Fatalf("permit id must correlate two entries: %s", text)
			}
			break
		}
		if time.Now().After(deadline) {
			t.Fatalf("ledger entries were not written: %s", text)
		}
		time.Sleep(time.Millisecond)
	}
	c.Close()
}

func TestBackgroundAgingAndFailureCircuitAreBounded(t *testing.T) {
	p := &pending{lane: LaneBackground, enqueued: time.Now().Add(-45 * time.Second)}
	if got := effectiveLane(p, time.Now()); got != LaneExecution {
		t.Fatalf("background did not age to the front: %v", got)
	}

	c := NewCoordinator(filepath.Join(t.TempDir(), "ledger.jsonl"), map[string]time.Duration{"t8452": time.Millisecond})
	states := map[string]*trState{"t8452": {}}
	for range 12 {
		c.applyReport(states, Report{TR: "t8452", Sent: true, Result: "throttle"})
	}
	if !states["t8452"].circuitOpen.After(time.Now().Add(29 * time.Second)) {
		t.Fatalf("persistent throttle did not open a bounded circuit: %+v", states["t8452"])
	}
	c.Close()
}

func TestOfficialRateTableKeepsTRContractsSeparate(t *testing.T) {
	rates := officialRateTable()
	if rates["t8412"] != 1100*time.Millisecond || rates["t8451"] != 1100*time.Millisecond || rates["g3204"] != 1100*time.Millisecond {
		t.Fatalf("1/s chart safety interval drifted: %+v", rates)
	}
	if rates["g3101"] != 110*time.Millisecond {
		t.Fatalf("10/s quote rate was replaced by chart limit: %+v", rates)
	}
	// P1: order/account TRs have no rate entry because they have no contract.
	for _, tr := range []string{"CSPAT00601", "CSPAT00701", "CSPAT00801", "COSAT00301", "COSAT00311", "CSPAQ12200", "t0424", "t0425", "COSAQ00102", "COSOQ00201", "COSOQ02701"} {
		if _, ok := rates[tr]; ok {
			t.Fatalf("order/account TR %s still has a rate entry", tr)
		}
	}
	for _, tr := range []string{"t2216", "t8461", "t8464", "t8465", "t8466", "o3103", "o3108", "o3117"} {
		if rates[tr] != 1100*time.Millisecond {
			t.Fatalf("1/s ingestion chart interval drifted: %s=%s", tr, rates[tr])
		}
	}
	if rates["o3139"] != 110*time.Millisecond {
		t.Fatalf("o3139 10/s interval drifted: %s", rates["o3139"])
	}
	if rates["t1901"] != 1100*time.Millisecond || rates["t1904"] != 1100*time.Millisecond {
		t.Fatalf("ETF 1/s interval drifted: t1901=%s t1904=%s", rates["t1901"], rates["t1904"])
	}
	if rates["t1950"] != 110*time.Millisecond || rates["t1971"] != 110*time.Millisecond {
		t.Fatalf("ELW 10/s interval drifted: t1950=%s t1971=%s", rates["t1950"], rates["t1971"])
	}
	if rates["t2541"] != 1100*time.Millisecond {
		t.Fatalf("commodity investor t2541 1/s interval drifted: %s", rates["t2541"])
	}
}

func TestRepeatedCursorUsesProgressAsRunawayCircuitNotQuota(t *testing.T) {
	c := NewCoordinator(filepath.Join(t.TempDir(), "ledger.jsonl"), map[string]time.Duration{"t8452": time.Millisecond})
	defer c.Close()
	states := map[string]*trState{"t8452": {}}
	for index := 0; index < runawayRepeatedCursor+1; index++ {
		c.applyReport(states, Report{
			Caller: "repair-w2", TR: "t8452", WorkUnit: "005930:20260825",
			Cursor: "20260825:101500", Sent: true, Result: "success",
		})
	}
	if !states["t8452"].circuitOpen.After(time.Now().Add(29 * time.Second)) {
		t.Fatalf("same-cursor runaway did not open a short circuit: %+v", states["t8452"])
	}
	if !strings.Contains(c.Metrics(), "ls_coordinator_runaway_circuits_total") {
		t.Fatal("runaway circuit is not observable")
	}

	// A cursor move is progress regardless of total call count; there is no daily quota.
	states["t8452"].circuitOpen = time.Time{}
	for index := 0; index < 100; index++ {
		c.applyReport(states, Report{
			Caller: "healthy-repair", TR: "t8452", WorkUnit: "000660:20260825",
			Cursor: fmt.Sprintf("page-%03d", index), Sent: true, Result: "success",
		})
	}
	if !states["t8452"].circuitOpen.IsZero() {
		t.Fatal("advancing work was incorrectly treated as a quota violation")
	}
}

func TestExpectedDurationRebasesOnProgress(t *testing.T) {
	c := NewCoordinator(filepath.Join(t.TempDir(), "ledger.jsonl"), map[string]time.Duration{"t8452": time.Millisecond})
	defer c.Close()
	states := map[string]*trState{"t8452": {}}
	key := progressKey(Report{Caller: "repair-w2", TR: "t8452", WorkUnit: "005930:20260825"})
	c.progress[key] = &workProgress{
		startedAt:      time.Now().Add(-31 * time.Millisecond),
		lastProgressAt: time.Now(),
		expected:       10 * time.Millisecond,
	}
	c.applyReport(states, Report{
		Caller: "repair-w2", TR: "t8452", WorkUnit: "005930:20260825",
		Cursor: "page-2", Sent: true, Result: "success", Progress: true,
	})
	if !states["t8452"].circuitOpen.IsZero() {
		t.Fatalf("advancing page inherited the work-unit wall clock: %+v", states["t8452"])
	}
}

func TestExpectedDurationStillOpensWithoutProgress(t *testing.T) {
	c := NewCoordinator(filepath.Join(t.TempDir(), "ledger.jsonl"), map[string]time.Duration{"t8452": time.Millisecond})
	defer c.Close()
	states := map[string]*trState{"t8452": {}}
	key := progressKey(Report{Caller: "repair-w2", TR: "t8452", WorkUnit: "005930:20260825"})
	c.progress[key] = &workProgress{
		startedAt:      time.Now().Add(-31 * time.Millisecond),
		lastProgressAt: time.Now(),
		expected:       10 * time.Millisecond,
	}
	c.applyReport(states, Report{
		Caller: "repair-w2", TR: "t8452", WorkUnit: "005930:20260825",
		Cursor: "page-1", Sent: true, Result: "success",
	})
	if !states["t8452"].circuitOpen.After(time.Now().Add(29 * time.Second)) {
		t.Fatalf("3x expected duration without progress did not open a short circuit: %+v", states["t8452"])
	}
}

func TestCompletedWorkUnitRemovesProgressEntry(t *testing.T) {
	c := NewCoordinator(filepath.Join(t.TempDir(), "ledger.jsonl"), map[string]time.Duration{"t8452": time.Millisecond})
	defer c.Close()
	states := map[string]*trState{"t8452": {}}
	report := Report{Caller: "repair-w2", TR: "t8452", WorkUnit: "005930:20260825"}
	key := progressKey(report)
	c.progress[key] = &workProgress{startedAt: time.Now(), lastProgressAt: time.Now()}
	report.Sent = true
	report.Result = "success"
	report.Done = true
	c.applyReport(states, report)
	if _, exists := c.progress[key]; exists {
		t.Fatal("completed work-unit progress entry was retained")
	}
}

func TestRestartRestoresRemainingTRSpacingFromLedger(t *testing.T) {
	ledger := filepath.Join(t.TempDir(), "repair-ledger", "ls-request-ledger.jsonl")
	interval := 80 * time.Millisecond
	first := NewCoordinator(ledger, map[string]time.Duration{"t8451": interval})
	if _, err := first.Acquire(context.Background(), AcquireRequest{Caller: "first", TR: "t8451", Lane: "interactive"}); err != nil {
		t.Fatal(err)
	}
	first.Close()

	started := time.Now()
	second := NewCoordinator(ledger, map[string]time.Duration{"t8451": interval})
	defer second.Close()
	if _, err := second.Acquire(context.Background(), AcquireRequest{Caller: "second", TR: "t8451", Lane: "interactive"}); err != nil {
		t.Fatal(err)
	}
	if elapsed := time.Since(started); elapsed < 45*time.Millisecond {
		t.Fatalf("restart discarded durable TR spacing: elapsed=%s", elapsed)
	}
	if metrics := second.Metrics(); !strings.Contains(metrics, `ls_coordinator_restart_restored_tr_total{tr="t8451"} 1`) {
		t.Fatalf("restart restoration is not observable: %s", metrics)
	}
	body, _ := os.ReadFile(ledger)
	if !strings.Contains(string(body), `"kind":"restart_restore"`) {
		t.Fatalf("restart restoration missing from ledger: %s", body)
	}
}

func TestExistingLedgerPermissionsAreMigrated(t *testing.T) {
	ledger := filepath.Join(t.TempDir(), "repair-ledger", "ls-request-ledger.jsonl")
	if err := os.MkdirAll(filepath.Dir(ledger), 0o750); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(ledger, []byte(""), 0o644); err != nil {
		t.Fatal(err)
	}
	c := NewCoordinator(ledger, map[string]time.Duration{"t8451": time.Millisecond})
	defer c.Close()
	info, err := os.Stat(ledger)
	if err != nil {
		t.Fatal(err)
	}
	if got := info.Mode().Perm(); got != 0o640 {
		t.Fatalf("existing ledger mode=%#o, want migrated 0640", got)
	}
	if metrics := c.Metrics(); !strings.Contains(metrics, "ls_coordinator_ledger_mode_migrations_total 1") {
		t.Fatalf("permission migration is not observable: %s", metrics)
	}
}

func TestShutdownRejectsQueuedPermitsAndRecordsThem(t *testing.T) {
	ledger := filepath.Join(t.TempDir(), "repair-ledger", "ls-request-ledger.jsonl")
	c := NewCoordinator(ledger, map[string]time.Duration{"t8451": time.Hour})
	if _, err := c.Acquire(context.Background(), AcquireRequest{Caller: "first", TR: "t8451", Lane: "interactive"}); err != nil {
		t.Fatal(err)
	}
	errCh := make(chan error, 1)
	go func() {
		_, err := c.Acquire(context.Background(), AcquireRequest{Caller: "queued", TR: "t8451", Lane: "background", WorkUnit: "queued-work"})
		errCh <- err
	}()
	deadline := time.Now().Add(time.Second)
	for {
		c.mu.RLock()
		queued := c.queued
		c.mu.RUnlock()
		if queued == 1 {
			break
		}
		if time.Now().After(deadline) {
			t.Fatal("second request did not enter coordinator queue")
		}
		time.Sleep(time.Millisecond)
	}
	c.Close()
	if err := <-errCh; err == nil || !strings.Contains(err.Error(), "stopped") {
		t.Fatalf("queued caller did not receive shutdown error: %v", err)
	}
	if metrics := c.Metrics(); !strings.Contains(metrics, `ls_coordinator_shutdown_rejections_total{tr="t8451",lane="background-repair/backfill"} 1`) {
		t.Fatalf("shutdown rejection is not observable: %s", metrics)
	}
	body, _ := os.ReadFile(ledger)
	if !strings.Contains(string(body), `"kind":"shutdown_reject"`) {
		t.Fatalf("shutdown rejection missing from ledger: %s", body)
	}
}

func TestLedgerRotatesWithRestrictedPermissions(t *testing.T) {
	ledger := filepath.Join(t.TempDir(), "repair-ledger", "ls-request-ledger.jsonl")
	c := NewCoordinator(ledger, map[string]time.Duration{"t8451": time.Millisecond})
	c.mu.Lock()
	c.ledgerMaxBytes = 220
	c.ledgerKeep = 2
	c.mu.Unlock()
	for index := 0; index < 8; index++ {
		c.appendEntry(map[string]any{
			"kind": "test", "index": index, "payload": strings.Repeat("x", 80),
		})
	}
	c.Close()
	if _, err := os.Stat(ledger + ".1"); err != nil {
		t.Fatalf("rotated ledger missing: %v", err)
	}
	info, err := os.Stat(ledger)
	if err != nil {
		t.Fatal(err)
	}
	if got := info.Mode().Perm(); got != 0o640 {
		t.Fatalf("ledger mode=%#o, want 0640", got)
	}
	if _, err := os.Stat(ledger + ".3"); !os.IsNotExist(err) {
		t.Fatalf("retention exceeded: %v", err)
	}
}
