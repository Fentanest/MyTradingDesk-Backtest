package retryutil

import (
	"context"
	"errors"
	"testing"
	"time"
)

func TestSleepContext(t *testing.T) {
	if err := SleepContext(context.Background(), time.Millisecond); err != nil {
		t.Fatalf("SleepContext = %v", err)
	}
	ctx, cancel := context.WithCancel(context.Background())
	cancel()
	if err := SleepContext(ctx, time.Hour); !errors.Is(err, context.Canceled) {
		t.Fatalf("SleepContext canceled = %v", err)
	}
}

func TestJitterBounds(t *testing.T) {
	for i := 0; i < 100; i++ {
		base := 100 * time.Millisecond
		got := JitteredBackoff(base)
		if got < base/2 || got > base {
			t.Fatalf("JitteredBackoff(%v) = %v out of bounds", base, got)
		}
		initial := JitteredInitialRetryDelay(base)
		if initial < base || initial > base+base/5 {
			t.Fatalf("JitteredInitialRetryDelay(%v) = %v out of bounds", base, initial)
		}
	}
	if JitteredBackoff(0) != 0 || JitteredBackoff(-time.Second) != 0 {
		t.Fatal("non-positive JitteredBackoff changed")
	}
	if JitteredInitialRetryDelay(0) != 0 || JitteredInitialRetryDelay(-time.Second) != -time.Second {
		t.Fatal("non-positive JitteredInitialRetryDelay changed")
	}
}
