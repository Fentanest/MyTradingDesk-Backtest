package main

import (
	"context"
	"net/http"
	"sync/atomic"
	"testing"
	"time"
)

// BT #102: recoverKey/quarantine fsync the ledger and must not hold e.mu,
// while still finishing before singleflight waiters wake.
func TestBT102TokenLeaseReleasesMutexDuringKeyHealthLedger(t *testing.T) {
	var egress atomic.Pointer[Egress]
	var observed, locked atomic.Int64
	e, _ := testEgressWithLedgerFailure(t, func(w http.ResponseWriter, r *http.Request) {
		_, _ = w.Write([]byte(`{"access_token":"tok","expires_in":3600}`))
	}, func(entry map[string]any) error {
		if entry["kind"] == "key_health" {
			if x := egress.Load(); x != nil {
				observed.Add(1)
				if x.mu.TryLock() {
					x.mu.Unlock()
				} else {
					locked.Add(1)
				}
			}
		}
		return nil
	})
	egress.Store(e)
	id := keyFingerprint(e.appKey)
	e.pool.mu.Lock()
	e.pool.health[id] = keyHealth{Until: time.Now().Add(-time.Second)}
	e.pool.mu.Unlock()
	if !e.pool.beginProbe(id) {
		t.Fatal("probe not admitted")
	}
	if _, err := e.tokenLease(context.Background(), e.appKey, e.appSecret, "ls:prod", true, false); err != nil {
		t.Fatal(err)
	}
	if observed.Load() == 0 || locked.Load() != 0 {
		t.Fatalf("key_health ledger writes=%d with e.mu held=%d", observed.Load(), locked.Load())
	}
	if !e.pool.healthy(id) {
		t.Fatal("key not recovered before lease returned")
	}
}

// BT #102: a probe of the prod key must refresh the ls:prod credential status.
func TestBT102ProdProbeUpdatesProdCredentialStatus(t *testing.T) {
	e, _ := testEgress(t, func(w http.ResponseWriter, r *http.Request) {
		_, _ = w.Write([]byte(`{"access_token":"tok","expires_in":3600}`))
	})
	id := keyFingerprint(e.appKey)
	e.pool.mu.Lock()
	e.pool.health[id] = keyHealth{Until: time.Now().Add(-time.Second)}
	e.pool.mu.Unlock()
	e.recoverCredentials(context.Background(), "oauth2-token", "execution", false)
	if got := e.credentials.Snapshot().LastResultClass; got != "success" {
		t.Fatalf("ls:prod status not updated by prod probe: %q", got)
	}
}

func TestBT102ProgressPrunedByTTLAndCap(t *testing.T) {
	c := &Coordinator{progress: map[string]*workProgress{}}
	now := time.Now()
	c.progress["stale"] = &workProgress{lastProgressAt: now.Add(-progressEntryTTL - time.Second)}
	c.progress["fresh"] = &workProgress{lastProgressAt: now}
	c.pruneProgress(now)
	if _, ok := c.progress["stale"]; ok || c.progress["fresh"] == nil {
		t.Fatalf("ttl prune wrong: %v", c.progress)
	}
	for i := 0; i < maxProgressEntries+10; i++ {
		c.progress[string(rune('A'+i%26))+time.Duration(i).String()] = &workProgress{lastProgressAt: now.Add(-time.Duration(i) * time.Second)}
	}
	c.pruneProgress(now)
	if len(c.progress) > maxProgressEntries {
		t.Fatalf("cap exceeded: %d", len(c.progress))
	}
	if c.progress["fresh"] == nil {
		t.Fatal("newest entry evicted")
	}
}
