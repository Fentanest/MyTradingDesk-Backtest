// Package retryutil provides context-cancellable waits and jittered retry
// delays shared by the Go services.
package retryutil

import (
	"context"
	"math/rand"
	"time"
)

// SleepContext waits for d or returns ctx.Err() if ctx is canceled first.
func SleepContext(ctx context.Context, d time.Duration) error {
	timer := time.NewTimer(d)
	defer timer.Stop()
	select {
	case <-ctx.Done():
		return ctx.Err()
	case <-timer.C:
		return nil
	}
}

// JitteredBackoff spreads retries over [backoff/2, backoff].
func JitteredBackoff(backoff time.Duration) time.Duration {
	if backoff <= 0 {
		return 0
	}
	half := backoff / 2
	return half + time.Duration(rand.Int63n(int64(backoff-half)+1))
}

// JitteredInitialRetryDelay returns delay plus up to 20% jitter, preserving the
// historical initial-retry contract.
func JitteredInitialRetryDelay(delay time.Duration) time.Duration {
	if delay <= 0 {
		return delay
	}
	window := delay / 5
	if window <= 0 {
		return delay
	}
	return delay + time.Duration(time.Now().UnixNano()%int64(window+1))
}
