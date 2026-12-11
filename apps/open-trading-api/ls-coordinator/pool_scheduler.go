package main

import (
	"errors"
	"strings"
	"time"
)

func rateKey(key, tr string) string {
	if key == "" {
		return tr
	}
	return key + "|" + tr
}
func (c *Coordinator) stateOp(fn func(map[string]*trState)) error {
	done := make(chan struct{})
	var tail *ledgerWrite
	select {
	case c.stateOps <- func(states map[string]*trState) {
		before := c.ledgerTail()
		fn(states)
		after := c.ledgerTail()
		if after != before {
			tail = after
		}
		close(done)
	}:
	case <-c.stop:
		return errors.New("LS coordinator stopped")
	}
	select {
	case <-done:
	case <-c.stop:
		return errors.New("LS coordinator stopped")
	}
	// Persistence is awaited by the caller, never by the scheduler goroutine.
	if tail != nil {
		select {
		case <-tail.done:
			return tail.err
		case <-c.stop:
			return errors.New("LS coordinator stopped")
		}
	}
	return nil
}
func (c *Coordinator) setPool(pool *credentialPool) {
	c.restoreKeyHealth(pool) // Startup disk replay never runs inside the scheduler.
	c.stateOp(func(states map[string]*trState) {
		c.pool = pool
		for _, k := range pool.keys {
			if k.Prod {
				for tr := range c.rates {
					old := states[tr]
					target := rateKey(k.ID, tr)
					current := states[target]
					if current == nil {
						current = &trState{}
						states[target] = current
					}
					if old != nil {
						if old.nextAllowed.After(current.nextAllowed) {
							current.nextAllowed = old.nextAllowed
						}
						if old.circuitOpen.After(current.circuitOpen) {
							current.circuitOpen = old.circuitOpen
						}
						if old.responseReady.After(current.responseReady) {
							current.responseReady = old.responseReady
						}
						delete(states, tr)
					}
				}
			}
		}
	})
}
func poolState(states map[string]*trState, key, tr string) *trState {
	id := rateKey(key, tr)
	if states[id] == nil {
		states[id] = &trState{}
	}
	return states[id]
}
func (c *Coordinator) choosePool(queue []*pending, states map[string]*trState, now time.Time) (int, string, time.Time) {
	if c.pool == nil {
		i, w := choose(queue, states, now)
		return i, "", w
	}
	best := -1
	selected := ""
	var wake time.Time
	for i, p := range queue {
		if p.ctx.Err() != nil {
			continue
		}
		choice := ""
		var due time.Time
		for _, k := range c.pool.eligible(p.request.TR, p.lane, p.request.targetKey) {
			// Only internal OAuth can probe an unhealthy key; business requests never do.
			if p.request.targetKey == "" && !c.pool.healthy(k.ID) {
				continue
			}
			state := poolState(states, k.ID, p.request.TR)
			if state.pendingGrant != "" || state.owner != "" {
				continue
			}
			at := state.nextAllowed
			if p.lane != LaneExecution {
				if ready := responseDue(state, now); ready.After(at) {
					at = ready
				}
			}
			if state.circuitOpen.After(at) {
				at = state.circuitOpen
			}
			if choice == "" || at.Before(due) {
				choice = k.ID
				due = at
			}
		}
		if choice == "" {
			continue
		}
		if due.After(now) {
			if wake.IsZero() || due.Before(wake) {
				wake = due
			}
			continue
		}
		if best < 0 || effectiveLane(p, now) < effectiveLane(queue[best], now) || (effectiveLane(p, now) == effectiveLane(queue[best], now) && p.enqueued.Before(queue[best].enqueued)) {
			best = i
			selected = choice
		}
	}
	return best, selected, wake
}

// A held permit excludes subsequent grants on the same (key, TR) while token
// preparation is pending. The durable send timestamp, not the early grant,
// starts the next interval. Prepared ownership is released here; read responses
// have their separate bounded completion gate so execution grants stay unchanged.
func (c *Coordinator) BeginSend(permit Permit, key string, deadline time.Time) error {
	err := errors.New("coordinator stopped")
	persisted := c.stateOp(func(states map[string]*trState) {
		state := poolState(states, permit.KeyID, permit.TR)
		if permit.KeyID != key || (permit.held && state.owner != permit.ID) {
			err = errors.New("credential/permit mismatch")
			return
		}
		if c.pool != nil && permit.TR != "oauth2-token" && !c.pool.healthy(key) {
			err = errCredentialUnavailable
			return
		}
		state.nextAllowed = time.Now().Add(c.rates[permit.TR])
		err = c.persistRate(permit.KeyID, permit.TR, state)
	})
	if persisted != nil {
		return persisted
	}
	if err != nil {
		return err
	}
	return c.stateOp(func(states map[string]*trState) {
		state := poolState(states, permit.KeyID, permit.TR)
		// Disk latency cannot compress actual sends after the durable boundary.
		state.nextAllowed = time.Now().Add(c.rates[permit.TR])
		if guardsResponse(permit.Lane) {
			if deadline.IsZero() {
				deadline = time.Now().Add(brokerHTTPTimeout)
			}
			state.inFlightID, state.inFlightUntil = permit.ID, deadline
		}
		if permit.held && state.owner == permit.ID {
			state.owner = ""
		}
	})
}
func (c *Coordinator) Release(permit Permit) {
	if !permit.held {
		return
	}
	// The scheduler queues the rate state before it can issue another grant.
	// That grant waits for its own fsync behind the rate write in the FIFO.
	// A canceled caller can return as soon as the scheduler takes the release.
	select {
	case c.stateOps <- func(states map[string]*trState) {
		state := poolState(states, permit.KeyID, permit.TR)
		if state.owner == permit.ID {
			state.owner = ""
			_ = c.persistRate(permit.KeyID, permit.TR, state)
		}
	}:
	case <-c.stop:
	}
}
func (c *Coordinator) persistRate(key, tr string, s *trState) error {
	_, err := c.queueLedger(map[string]any{"kind": "rate_state", "timestamp": time.Now().UTC().Format(time.RFC3339Nano), "key_id": key, "tr": tr, "next_allowed": s.nextAllowed.UTC().Format(time.RFC3339Nano), "circuit_open": s.circuitOpen.UTC().Format(time.RFC3339Nano), "failures": s.failures}, nil)
	return err
}
func (c *Coordinator) quarantine(key string) {
	until := c.pool.quarantine(key)
	_ = c.appendEntry(map[string]any{"kind": "key_health", "timestamp": time.Now().UTC().Format(time.RFC3339Nano), "key_id": key, "until": until.UTC().Format(time.RFC3339Nano)})
}
func (c *Coordinator) recoverKey(key string) {
	c.pool.recovered(key)
	_ = c.appendEntry(map[string]any{"kind": "key_health", "timestamp": time.Now().UTC().Format(time.RFC3339Nano), "key_id": key, "until": ""})
}

func metricParts(key string) (string, string, string) {
	parts := strings.Split(key, "|")
	if len(parts) == 3 {
		return parts[0], parts[1], parts[2]
	}
	return "", parts[0], parts[1]
}
