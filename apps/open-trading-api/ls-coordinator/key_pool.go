package main

// MK-1: identity is the app key, never the configurable slot. This pool owns
// credential health only; session budgets remain the feed's static contract.
import (
	"crypto/sha256"
	"encoding/hex"
	"errors"
	"net/http"
	"strings"
	"sync"
	"time"
)

type keyPolicy uint8

const (
	ProdOnly keyPolicy = iota
	PoolRead
)

func policyForTR(tr string) keyPolicy {
	switch tr {
	case "t1405", "t1665", "t8412", "t8451", "t8452", "t8409", "t8429", "g3203", "g3204",
		"t2216", "t8461", "t8464", "t8465", "t8466", "o3103", "o3108", "o3117", "o3139":
		return PoolRead
	default:
		return ProdOnly
	}
}

func keyFingerprint(app string) string {
	sum := sha256.Sum256([]byte(strings.TrimSpace(app)))
	return hex.EncodeToString(sum[:])[:32]
}

type poolCredential struct {
	ID, App, Sec string
	Prod         bool
}
type keyHealth struct {
	Until   time.Time
	Probing bool
}
type credentialPool struct {
	mu       sync.Mutex
	keys     []poolCredential // PROD first is the stable tie breaker.
	health   map[string]keyHealth
	cooldown time.Duration
}

var errCredentialUnavailable = errors.New("credential_unavailable")

func newCredentialPool(app, sec string, slots []lsWSKey) *credentialPool {
	p := &credentialPool{health: map[string]keyHealth{}, cooldown: 30 * time.Second}
	add := func(app, sec string, prod bool) {
		app, sec = strings.TrimSpace(app), strings.TrimSpace(sec)
		if app == "" || sec == "" {
			return
		}
		id := keyFingerprint(app)
		for _, k := range p.keys {
			if k.ID == id {
				return
			}
		}
		p.keys = append(p.keys, poolCredential{ID: id, App: app, Sec: sec, Prod: prod})
	}
	add(app, sec, true)
	for _, k := range slots {
		add(k.App, k.Sec, false)
	}
	return p
}
func (p *credentialPool) credential(id string) (poolCredential, bool) {
	for _, k := range p.keys {
		if k.ID == id {
			return k, true
		}
	}
	return poolCredential{}, false
}
func (p *credentialPool) eligible(tr string, lane Lane, target string) []poolCredential {
	var out []poolCredential
	for _, k := range p.keys {
		if target != "" {
			if tr == "oauth2-token" && k.ID == target {
				out = append(out, k)
			}
			continue
		}
		if k.Prod || (policyForTR(tr) == PoolRead && lane != LaneExecution) {
			out = append(out, k)
		}
	}
	return out
}
func (p *credentialPool) healthy(id string) bool {
	p.mu.Lock()
	defer p.mu.Unlock()
	h := p.health[id]
	return h.Until.IsZero() && !h.Probing
}
func (p *credentialPool) quarantine(id string) time.Time {
	p.mu.Lock()
	defer p.mu.Unlock()
	until := time.Now().Add(p.cooldown)
	p.health[id] = keyHealth{Until: until}
	return until
}
func (p *credentialPool) beginProbe(id string) bool {
	p.mu.Lock()
	defer p.mu.Unlock()
	h := p.health[id]
	if h.Until.IsZero() || h.Probing || time.Now().Before(h.Until) {
		return false
	}
	h.Probing = true
	p.health[id] = h
	return true
}
func (p *credentialPool) recovered(id string) {
	p.mu.Lock()
	defer p.mu.Unlock()
	delete(p.health, id)
}
func (p *credentialPool) allUnavailable(tr, lane string) bool {
	l, _ := parseLane(lane)
	for _, k := range p.eligible(tr, l, "") {
		if p.healthy(k.ID) {
			return false
		}
	}
	return true
}
func (e *Egress) Capabilities() map[string]any {
	p := e.pool
	keys := []map[string]any{}
	healthy := 0
	p.mu.Lock()
	for _, k := range p.keys {
		h := p.health[k.ID]
		state := "healthy"
		if !h.Until.IsZero() {
			state = "quarantined"
		}
		if h.Probing {
			state = "probing"
		}
		if state == "healthy" {
			healthy++
		}
		keys = append(keys, map[string]any{"key_id": k.ID, "prod": k.Prod, "state": state})
	}
	p.mu.Unlock()
	trs := map[string]any{}
	e.coordinator.stateOp(func(states map[string]*trState) {
		for tr, contract := range e.contracts {
			total, available := 0, 0
			for _, k := range p.keys {
				if k.Prod || contract.Policy == PoolRead {
					total++
					state := poolState(states, k.ID, tr)
					if p.healthy(k.ID) && !state.circuitOpen.After(time.Now()) {
						available++
					}
				}
			}
			trs[tr] = map[string]int{"unique_keys": total, "healthy_keys": available}
		}
	})
	return map[string]any{"signed_execution_window": "v1", "key_pool": "v1", "unique_keys": len(keys), "healthy_keys": healthy, "keys": keys, "trs": trs}
}
func (e *Egress) credentialUnavailable(req ExecuteRequest, attempts int) ExecuteResponse {
	return ExecuteResponse{RequestID: req.RequestID, TR: req.TR, Headers: map[string]string{}, Payload: []byte(`{}`), Result: "credential_unavailable", Attempts: attempts, AllEligibleUnavailable: e.pool.allUnavailable(req.TR, req.Lane)}
}

// Also guards N18's separate physical-send path after its consume RPC.
type credentialTransport struct {
	base  http.RoundTripper
	check func(*http.Request) error
}

func (t credentialTransport) RoundTrip(r *http.Request) (*http.Response, error) {
	if err := t.check(r); err != nil {
		return nil, err
	}
	return t.base.RoundTrip(r)
}
