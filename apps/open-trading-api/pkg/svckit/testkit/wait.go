// Package testkit holds shared Go test helpers. It is stdlib-only (plus
// other stdlib-only packages inside pkg/svckit) so every GO module can use it
// without adding third-party dependencies to pkg/svckit.
package testkit

import (
	"context"
	"sync"
	"testing"
	"time"
)

// WaitLimit bounds a wait for an event that must happen: until 5s before the
// go test deadline (an hour without one). A busy host then only slows the test,
// and an event that never comes still fails, at the deadline, instead of a
// short wall-clock guess deciding the verdict (W-LOADFLAKY-2).
func WaitLimit(t *testing.T) time.Duration {
	t.Helper()
	if deadline, ok := t.Deadline(); ok {
		return time.Until(deadline) - 5*time.Second
	}
	return time.Hour
}

// WaitLimitMS is WaitLimit for fiber's app.Test timeout argument, never below
// 1ms (a negative value would make app.Test wait forever).
func WaitLimitMS(t *testing.T) int {
	t.Helper()
	if ms := WaitLimit(t).Milliseconds(); ms > 0 {
		return int(ms)
	}
	return 1
}

// ManualDeadline is a context whose deadline the test expires at a chosen
// event; Err then reports context.DeadlineExceeded. "The deadline passed while
// X was in flight" then holds however slowly the host reaches X.
type ManualDeadline struct {
	context.Context
	done chan struct{}
	once sync.Once
}

// NewManualDeadline wraps parent with a deadline that expires only on Expire.
func NewManualDeadline(parent context.Context) *ManualDeadline {
	return &ManualDeadline{Context: parent, done: make(chan struct{})}
}

func (c *ManualDeadline) Done() <-chan struct{} { return c.done }

func (c *ManualDeadline) Err() error {
	select {
	case <-c.done:
		return context.DeadlineExceeded
	default:
		return nil
	}
}

// Expire marks the context deadline as exceeded exactly once.
func (c *ManualDeadline) Expire() { c.once.Do(func() { close(c.done) }) }
