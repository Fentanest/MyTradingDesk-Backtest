package ratelimit

import (
	"fmt"
	"sync"
	"testing"
	"time"
)

func TestMultiWindowPerKeyAndRecovery(t *testing.T) {
	l := New(16, Window{Duration: time.Minute, Limit: 2}, Window{Duration: time.Hour, Limit: 3})
	t0 := time.Date(2026, 12, 27, 10, 0, 0, 0, time.UTC)

	if ok, retry := l.Allow("10.0.0.1", t0); !ok || retry != 0 {
		t.Fatalf("1st attempt = (%v, %v), want (true, 0)", ok, retry)
	}
	if ok, retry := l.Allow("10.0.0.1", t0.Add(10*time.Second)); !ok || retry != 0 {
		t.Fatalf("2nd attempt = (%v, %v), want (true, 0)", ok, retry)
	}
	// 3rd attempt within 1 minute hits minute window (expires at t0+60s -> 40s left).
	if ok, retry := l.Allow("10.0.0.1", t0.Add(20*time.Second)); ok || retry != 40*time.Second {
		t.Fatalf("3rd attempt = (%v, %v), want (false, 40s)", ok, retry)
	}
	// Another IP has an independent per-key budget.
	if ok, retry := l.Allow("10.0.0.2", t0.Add(20*time.Second)); !ok || retry != 0 {
		t.Fatalf("other key attempt = (%v, %v), want (true, 0)", ok, retry)
	}
	// After 1 minute passes, 3rd total attempt succeeds; 4th hits the hourly limit (3/h).
	if ok, retry := l.Allow("10.0.0.1", t0.Add(2*time.Minute)); !ok || retry != 0 {
		t.Fatalf("post-minute attempt = (%v, %v), want (true, 0)", ok, retry)
	}
	if ok, retry := l.Allow("10.0.0.1", t0.Add(2*time.Minute+5*time.Second)); ok || retry != 57*time.Minute+55*time.Second {
		t.Fatalf("hourly limit = (%v, %v), want (false, 57m55s)", ok, retry)
	}
	// After 1 hour passes from t0, budget recovers.
	if ok, retry := l.Allow("10.0.0.1", t0.Add(time.Hour)); !ok || retry != 0 {
		t.Fatalf("post-hour recovery = (%v, %v), want (true, 0)", ok, retry)
	}
}

func TestAllowGlobalAndRetryAfterSeconds(t *testing.T) {
	l := New(8, Window{Duration: time.Minute, Limit: 1})
	t0 := time.Date(2026, 12, 27, 10, 0, 0, 0, time.UTC)

	if ok, _ := l.AllowGlobal(t0); !ok {
		t.Fatal("first global attempt rejected")
	}
	ok, retry := l.AllowGlobal(t0.Add(59*time.Second + 500*time.Millisecond))
	if ok || retry != 500*time.Millisecond {
		t.Fatalf("second global attempt = (%v, %v), want (false, 500ms)", ok, retry)
	}
	if got := RetryAfterSeconds(retry); got != 1 {
		t.Fatalf("RetryAfterSeconds(500ms) = %d, want 1", got)
	}
	if got := RetryAfterSeconds(0); got != 0 {
		t.Fatalf("RetryAfterSeconds(0) = %d, want 0", got)
	}
}

func TestMaxKeysPruningAndEviction(t *testing.T) {
	l := New(2, Window{Duration: time.Minute, Limit: 5})
	t0 := time.Date(2026, 12, 27, 10, 0, 0, 0, time.UTC)

	l.Allow("k1", t0)
	l.Allow("k2", t0.Add(time.Second))
	l.Allow("k3", t0.Add(2*time.Second))

	l.mu.Lock()
	n := len(l.entries)
	_, hasK1 := l.entries["k1"]
	l.mu.Unlock()
	if n != 2 || hasK1 {
		t.Fatalf("expected oldest key k1 evicted and size 2, got size=%d hasK1=%v", n, hasK1)
	}
}

func TestConcurrentSafety(t *testing.T) {
	l := New(32, Window{Duration: time.Minute, Limit: 10})
	t0 := time.Date(2026, 12, 27, 10, 0, 0, 0, time.UTC)
	var wg sync.WaitGroup
	for i := 0; i < 8; i++ {
		wg.Add(1)
		go func(id int) {
			defer wg.Done()
			key := fmt.Sprintf("ip-%d", id%4)
			for j := 0; j < 20; j++ {
				l.Allow(key, t0.Add(time.Duration(j)*time.Second))
			}
		}(i)
	}
	wg.Wait()
}
