// Package ratelimit provides a stdlib-only sliding-window rate limiter
// supporting multiple time windows, per-key or global accounting, and bounded
// key cardinality with automatic pruning.
package ratelimit

import (
	"sync"
	"time"
)

const defaultMaxKeys = 4096

// Window defines a single sliding-window cap: at most Limit events within Duration.
type Window struct {
	Duration time.Duration
	Limit    int
}

// Limiter enforces one or more sliding windows per key with bounded memory.
type Limiter struct {
	mu        sync.Mutex
	windows   []Window
	maxWindow time.Duration
	maxKeys   int
	entries   map[string][]time.Time
}

// New constructs a sliding-window Limiter. Invalid windows (non-positive
// Duration or Limit) are ignored; a non-positive maxKeys defaults to 4096.
func New(maxKeys int, windows ...Window) *Limiter {
	if maxKeys <= 0 {
		maxKeys = defaultMaxKeys
	}
	valid := make([]Window, 0, len(windows))
	var maxWindow time.Duration
	for _, w := range windows {
		if w.Duration <= 0 || w.Limit <= 0 {
			continue
		}
		valid = append(valid, w)
		if w.Duration > maxWindow {
			maxWindow = w.Duration
		}
	}
	return &Limiter{
		windows:   valid,
		maxWindow: maxWindow,
		maxKeys:   maxKeys,
		entries:   make(map[string][]time.Time),
	}
}

// Allow records one event for key at now when every configured window permits
// it. When any window is exhausted, no event is recorded and retryAfter reports
// the longest remaining wait across violated windows.
func (l *Limiter) Allow(key string, now time.Time) (bool, time.Duration) {
	if l == nil || len(l.windows) == 0 {
		return true, 0
	}
	l.mu.Lock()
	defer l.mu.Unlock()

	kept := pruneWindow(l.entries[key], now, l.maxWindow)
	var retryAfter time.Duration
	for _, w := range l.windows {
		count := 0
		for i := len(kept) - 1; i >= 0; i-- {
			if kept[i].Add(w.Duration).After(now) {
				count++
			} else {
				break
			}
		}
		if count >= w.Limit {
			wait := kept[len(kept)-w.Limit].Add(w.Duration).Sub(now)
			if wait > retryAfter {
				retryAfter = wait
			}
		}
	}
	if retryAfter > 0 {
		if len(kept) == 0 {
			delete(l.entries, key)
		} else {
			l.entries[key] = kept
		}
		return false, retryAfter
	}

	if _, exists := l.entries[key]; !exists && len(l.entries) >= l.maxKeys {
		l.pruneOrEvictLocked(now)
	}
	l.entries[key] = insertSorted(kept, now)
	return true, 0
}

// AllowGlobal applies the limiter to a single shared global bucket.
func (l *Limiter) AllowGlobal(now time.Time) (bool, time.Duration) {
	return l.Allow("", now)
}

// RetryAfterSeconds converts a positive wait duration to whole seconds,
// rounding up with a minimum of 1 second.
func RetryAfterSeconds(d time.Duration) int {
	if d <= 0 {
		return 0
	}
	sec := int((d + time.Second - 1) / time.Second)
	if sec < 1 {
		return 1
	}
	return sec
}

func pruneWindow(ts []time.Time, now time.Time, maxWindow time.Duration) []time.Time {
	if len(ts) == 0 {
		return nil
	}
	cut := 0
	for cut < len(ts) && !ts[cut].Add(maxWindow).After(now) {
		cut++
	}
	if cut == 0 {
		return ts
	}
	if cut == len(ts) {
		return nil
	}
	kept := make([]time.Time, len(ts)-cut)
	copy(kept, ts[cut:])
	return kept
}

func insertSorted(ts []time.Time, now time.Time) []time.Time {
	if len(ts) == 0 || !now.Before(ts[len(ts)-1]) {
		return append(ts, now)
	}
	idx := len(ts)
	for idx > 0 && now.Before(ts[idx-1]) {
		idx--
	}
	ts = append(ts, time.Time{})
	copy(ts[idx+1:], ts[idx:])
	ts[idx] = now
	return ts
}

func (l *Limiter) pruneOrEvictLocked(now time.Time) {
	for k, ts := range l.entries {
		kept := pruneWindow(ts, now, l.maxWindow)
		if len(kept) == 0 {
			delete(l.entries, k)
		} else {
			l.entries[k] = kept
		}
	}
	if len(l.entries) < l.maxKeys {
		return
	}
	var victim string
	var oldest time.Time
	first := true
	for k, ts := range l.entries {
		last := ts[len(ts)-1]
		if first || last.Before(oldest) || (last.Equal(oldest) && k < victim) {
			victim, oldest, first = k, last, false
		}
	}
	if !first {
		delete(l.entries, victim)
	}
}
