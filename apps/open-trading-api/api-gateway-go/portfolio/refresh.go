// Server-global portfolio refresh coordination.
//
// Conclusion: callers with the same mode share one flight and every completed
// mode observes a hard cooldown that no HTTP query flag can bypass. Different
// modes never share results; per-broker serialization remains in Service.
package portfolio

import (
	"context"
	"fmt"
	"sync"
	"time"
)

const (
	FastBalanceCooldown = 30 * time.Second
	DailyFullCooldown   = 5 * time.Minute
)

type CooldownError struct {
	Until time.Time
}

func (err *CooldownError) Error() string {
	return fmt.Sprintf("portfolio refresh is cooling down until %s", err.Until.Format(time.RFC3339))
}

type refreshFlight struct {
	done  chan struct{}
	cache OverviewCache
	err   error
}

type RefreshCoordinator struct {
	service      *Service
	store        *OverviewStore
	now          func() time.Time
	admission    GenerationAdmission
	generationID string

	mu      sync.Mutex
	flights map[RefreshMode]*refreshFlight
	cached  map[RefreshMode]OverviewCache
}

func (c *RefreshCoordinator) BindGenerationAdmission(admission GenerationAdmission, generationID string) {
	c.mu.Lock()
	defer c.mu.Unlock()
	c.admission, c.generationID = admission, generationID
}

func NewRefreshCoordinator(service *Service, store *OverviewStore, now func() time.Time) *RefreshCoordinator {
	if now == nil {
		now = time.Now
	}
	coordinator := &RefreshCoordinator{
		service: service, store: store, now: now,
		flights: make(map[RefreshMode]*refreshFlight),
		cached:  make(map[RefreshMode]OverviewCache),
	}
	if store != nil {
		for _, mode := range []RefreshMode{RefreshFastBalance, RefreshDailyFull} {
			if cache, err := store.Read(mode); err == nil {
				coordinator.cached[mode] = cache
			}
		}
	}
	return coordinator
}

func (c *RefreshCoordinator) Cached(mode RefreshMode) (OverviewCache, bool) {
	c.mu.Lock()
	defer c.mu.Unlock()
	cache, ok := c.cached[mode]
	return cache, ok
}

func (c *RefreshCoordinator) Latest() (OverviewCache, bool) {
	c.mu.Lock()
	defer c.mu.Unlock()
	var latest OverviewCache
	found := false
	for _, cache := range c.cached {
		if !found || cache.CompletedAt.After(latest.CompletedAt) {
			latest, found = cache, true
		}
	}
	return latest, found
}

// SeedCachePinned applies an already durable generation-WAL replay to the
// in-memory cache. The caller owns the generation publication/admission lock.
func (c *RefreshCoordinator) SeedCachePinned(cache OverviewCache) {
	if c == nil || !validRefreshMode(cache.Mode) {
		return
	}
	c.mu.Lock()
	defer c.mu.Unlock()
	c.cached[cache.Mode] = cache
}

func (c *RefreshCoordinator) Refresh(ctx context.Context, mode RefreshMode, request Request) (OverviewCache, error) {
	if c != nil && c.admission != nil {
		if err := c.admission.CheckGeneration(c.generationID); err != nil {
			return OverviewCache{}, err
		}
	}
	return c.RefreshPinned(ctx, mode, request)
}

// RefreshPinned is for a request that already owns its bundle lease.
func (c *RefreshCoordinator) RefreshPinned(ctx context.Context, mode RefreshMode, request Request) (OverviewCache, error) {
	if c == nil || c.service == nil || c.store == nil {
		return OverviewCache{}, fmt.Errorf("portfolio refresh runtime unavailable")
	}
	if !validRefreshMode(mode) {
		return OverviewCache{}, fmt.Errorf("invalid portfolio refresh mode")
	}
	c.mu.Lock()
	if flight := c.flights[mode]; flight != nil {
		c.mu.Unlock()
		select {
		case <-ctx.Done():
			return OverviewCache{}, ctx.Err()
		case <-flight.done:
			return flight.cache, flight.err
		}
	}
	now := c.now().UTC()
	if cache, ok := c.cached[mode]; ok && now.Before(cache.NextRefreshAt) {
		c.mu.Unlock()
		return cache, &CooldownError{Until: cache.NextRefreshAt}
	}
	flight := &refreshFlight{done: make(chan struct{})}
	c.flights[mode] = flight
	c.mu.Unlock()

	request.Mode = mode
	startedAt := c.now().UTC()
	overview, err := c.service.Fetch(ctx, request)
	completedAt := c.now().UTC()
	if err == nil {
		flight.cache = OverviewCache{
			SchemaVersion: SchemaVersion, Mode: mode, StartedAt: startedAt,
			CompletedAt: completedAt, NextRefreshAt: completedAt.Add(refreshCooldown(mode)),
			Overview: overview,
		}
		if writeErr := c.store.Write(flight.cache); writeErr != nil {
			err = writeErr
		}
	}
	flight.err = err

	c.mu.Lock()
	if err == nil {
		c.cached[mode] = flight.cache
	}
	delete(c.flights, mode)
	close(flight.done)
	c.mu.Unlock()
	return flight.cache, flight.err
}

func refreshCooldown(mode RefreshMode) time.Duration {
	if mode == RefreshDailyFull {
		return DailyFullCooldown
	}
	return FastBalanceCooldown
}

func (c *RefreshCoordinator) RegisteredBrokers() []string {
	if c == nil {
		return nil
	}
	return c.service.RegisteredBrokers()
}
