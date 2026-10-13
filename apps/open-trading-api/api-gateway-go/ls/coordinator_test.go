package ls

import (
	"context"
	"strings"
	"testing"
	"time"
)

func TestMissingCoordinatorURLFailsClosed(t *testing.T) {
	client := &Client{coordinatorSecret: []byte(strings.Repeat("x", 32))}
	_, err := client.executeV2(context.Background(), "prod", "t1102", "interactive-market-data", "", "", map[string]any{"t1102InBlock": map[string]any{}})
	if err == nil || !strings.Contains(err.Error(), "standalone LS REST is disabled") {
		t.Fatalf("missing coordinator did not fail closed: %v", err)
	}
}

func TestRetryDelayIsExponentialJitteredAndBounded(t *testing.T) {
	first := lsRetryDelay(1)
	second := lsRetryDelay(2)
	third := lsRetryDelay(3)
	if !(first < second && second < third) {
		t.Fatalf("retry delay is not increasing: %s %s %s", first, second, third)
	}
	if second == first*2 {
		t.Fatal("retry delay has no jitter")
	}
	if got := lsRetryDelay(20); got > 5500*time.Millisecond {
		t.Fatalf("retry delay exceeded cap+jitter: %s", got)
	}
}
