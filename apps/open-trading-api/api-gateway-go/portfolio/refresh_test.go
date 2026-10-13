package portfolio

// Refresh coordinator regressions.
//
// Conclusion: restart cache, same-mode singleflight, cross-mode separation, and
// hard cooldown are tested without any broker network. Per-broker serialization
// may queue different modes, but it must never make them share one result.

import (
	"context"
	"errors"
	"sync"
	"sync/atomic"
	"testing"
	"time"
)

type countingRefreshSource struct {
	calls   atomic.Int32
	started chan RefreshMode
	release <-chan struct{}
}

func (source *countingRefreshSource) Broker() string { return "fixture" }
func (source *countingRefreshSource) Fetch(ctx context.Context, request Request) (SourceAccount, error) {
	source.calls.Add(1)
	if source.started != nil {
		source.started <- request.Mode
	}
	if source.release != nil {
		select {
		case <-ctx.Done():
			return SourceAccount{}, ctx.Err()
		case <-source.release:
		}
	}
	return fixtureAccount("fixture-account"), nil
}

func TestRefreshCoordinatorPersistsColdStartOverview(t *testing.T) {
	now := time.Date(2026, 9, 4, 20, 11, 0, 0, time.UTC)
	store := NewOverviewStore(t.TempDir())
	source := &countingRefreshSource{}
	service := NewService([]Source{source}, []byte("0123456789abcdef0123456789abcdef"), func() time.Time { return now })
	coordinator := NewRefreshCoordinator(service, store, func() time.Time { return now })

	cache, err := coordinator.Refresh(context.Background(), RefreshFastBalance, Request{})
	if err != nil {
		t.Fatal(err)
	}
	if cache.Mode != RefreshFastBalance || len(cache.Overview.Accounts) != 1 {
		t.Fatalf("cache=%#v", cache)
	}

	restarted := NewRefreshCoordinator(service, store, func() time.Time { return now })
	restored, ok := restarted.Latest()
	if !ok || restored.CompletedAt != now || len(restored.Overview.Accounts) != 1 {
		t.Fatalf("cold-start cache=%#v ok=%v", restored, ok)
	}
}

func TestRefreshCoordinatorSharesSameModeFlightAndEnforcesCooldown(t *testing.T) {
	now := time.Date(2026, 9, 4, 20, 11, 0, 0, time.UTC)
	release := make(chan struct{})
	source := &countingRefreshSource{started: make(chan RefreshMode, 2), release: release}
	service := NewService([]Source{source}, []byte("0123456789abcdef0123456789abcdef"), func() time.Time { return now })
	coordinator := NewRefreshCoordinator(service, NewOverviewStore(t.TempDir()), func() time.Time { return now })

	var wg sync.WaitGroup
	errorsSeen := make(chan error, 2)
	for range 2 {
		wg.Add(1)
		go func() {
			defer wg.Done()
			_, err := coordinator.Refresh(context.Background(), RefreshFastBalance, Request{})
			errorsSeen <- err
		}()
	}
	if mode := <-source.started; mode != RefreshFastBalance {
		t.Fatalf("mode=%s", mode)
	}
	time.Sleep(20 * time.Millisecond)
	if calls := source.calls.Load(); calls != 1 {
		t.Fatalf("same-mode calls=%d", calls)
	}
	close(release)
	wg.Wait()
	close(errorsSeen)
	for err := range errorsSeen {
		if err != nil {
			t.Fatal(err)
		}
	}
	_, err := coordinator.Refresh(context.Background(), RefreshFastBalance, Request{})
	var cooldown *CooldownError
	if !errors.As(err, &cooldown) || !cooldown.Until.Equal(now.Add(FastBalanceCooldown)) {
		t.Fatalf("cooldown=%v", err)
	}
	if calls := source.calls.Load(); calls != 1 {
		t.Fatalf("cooldown bypass calls=%d", calls)
	}
}

func TestRefreshCoordinatorNeverJoinsFastBalanceToDailyFull(t *testing.T) {
	now := time.Date(2026, 9, 4, 20, 11, 0, 0, time.UTC)
	source := &countingRefreshSource{started: make(chan RefreshMode, 2)}
	service := NewService([]Source{source}, []byte("0123456789abcdef0123456789abcdef"), func() time.Time { return now })
	coordinator := NewRefreshCoordinator(service, NewOverviewStore(t.TempDir()), func() time.Time { return now })

	var wg sync.WaitGroup
	for _, mode := range []RefreshMode{RefreshFastBalance, RefreshDailyFull} {
		mode := mode
		wg.Add(1)
		go func() {
			defer wg.Done()
			if _, err := coordinator.Refresh(context.Background(), mode, Request{}); err != nil {
				t.Errorf("Refresh(%s): %v", mode, err)
			}
		}()
	}
	wg.Wait()
	close(source.started)
	modes := map[RefreshMode]int{}
	for mode := range source.started {
		modes[mode]++
	}
	if source.calls.Load() != 2 || modes[RefreshFastBalance] != 1 || modes[RefreshDailyFull] != 1 {
		t.Fatalf("calls=%d modes=%v", source.calls.Load(), modes)
	}
}
