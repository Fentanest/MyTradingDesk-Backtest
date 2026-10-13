package orderguard

// Supervised authority is one immutable command, not an armed time window.
// The issuer's active map is never restored. Durable egress markers precede
// physical transmission; failed/unknown claims are never refunded or retried.
import (
	"crypto/hmac"
	"crypto/rand"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"errors"
	"fmt"
	"sync"
	"time"
)

const MaxCommandBytes = 64 << 10
const MaxResponseBytes = 8 << 20
const MaxPrepared = 128

type Command struct {
	ID               string    `json:"id"`
	Provider         string    `json:"provider"`
	Profile          string    `json:"profile"`
	Account          string    `json:"account"`
	Market           Market    `json:"market"`
	Venue            string    `json:"venue"`
	Phase            string    `json:"phase"`
	Symbol           string    `json:"symbol"`
	Side             string    `json:"side"`
	Operation        Operation `json:"operation"`
	OriginalOrder    string    `json:"original_order"`
	Quantity         string    `json:"quantity"`
	Price            string    `json:"price"`
	OrderType        string    `json:"order_type"`
	Path             string    `json:"path"`
	TR               string    `json:"tr"`
	BodyDigest       string    `json:"body_digest"`
	CredentialDigest string    `json:"credential_digest"`
	PolicyRevision   string    `json:"policy_revision"`
	ExpiresAt        time.Time `json:"expires_at"`
	IssuerBoot       string    `json:"issuer_boot"`
	Egress           string    `json:"egress"`
	EgressBoot       string    `json:"egress_boot"`
	NamedExemption   string    `json:"named_exemption"`
}

func Digest(raw []byte) string { h := sha256.Sum256(raw); return hex.EncodeToString(h[:]) }
func ID() (string, error) {
	b := make([]byte, 32)
	_, e := rand.Read(b)
	return hex.EncodeToString(b), e
}
func (c Command) Digest() string { b, _ := json.Marshal(c); return Digest(b) }
func (c Command) Validate(p Policy) error {
	if !p.Supported || c.PolicyRevision != p.Revision || c.ID == "" || c.Profile != "prod" || c.Account == "" || c.Market != Domestic || c.Symbol == "" || c.Quantity == "" || c.Price == "" || c.OrderType == "" || c.BodyDigest == "" || c.CredentialDigest == "" || c.IssuerBoot == "" || c.EgressBoot == "" {
		return Invalid()
	}
	if c.Venue != "KRX" && c.Venue != "NXT" && c.Venue != "SOR" {
		return Invalid()
	}
	if c.Phase != "regular" && c.Phase != "after" {
		return Invalid()
	}
	if c.Side != "BUY" && c.Side != "SELL" {
		return Invalid()
	}
	switch c.Operation {
	case New, Revise, Cancel, Protect, Reserve:
	default:
		return Invalid()
	}
	if c.Operation == Revise || c.Operation == Cancel {
		if c.OriginalOrder == "" {
			return Invalid()
		}
	}
	want := map[string]string{"kis": "core-engine", "ls": "ls-coordinator", "toss": "api-gateway", "kiwoom": "api-gateway"}[c.Provider]
	if want == "" || want != c.Egress || !CleanPath(c.Path) {
		return Invalid()
	}
	if c.NamedExemption != "n18_supervised_legacy_phase_only" {
		return Invalid()
	}
	return nil
}

// Preview intentionally excludes account IDs, credential digests and raw body.
func (c Command) Preview() map[string]any {
	return map[string]any{"prepared_id": c.ID, "provider": c.Provider, "profile": c.Profile, "account_ref": Digest([]byte(c.Account))[:16], "market": c.Market, "venue": c.Venue, "phase": c.Phase, "symbol": c.Symbol, "side": c.Side, "operation": c.Operation, "quantity": c.Quantity, "price": c.Price, "order_type": c.OrderType, "path": c.Path, "tr": c.TR, "command_digest": c.Digest(), "policy_revision": c.PolicyRevision, "expires_at": c.ExpiresAt.UTC().Format(time.RFC3339Nano), "named_exemption": c.NamedExemption}
}

type Clock interface {
	Wall() time.Time
	Mono() time.Duration
}
type realClock struct{ origin time.Time }

func NewClock() Clock                    { return &realClock{time.Now()} }
func (c *realClock) Wall() time.Time     { return time.Now().UTC() }
func (c *realClock) Mono() time.Duration { return time.Since(c.origin) }

type grant struct {
	command  Command
	deadline time.Duration
	armed    bool
	consumed bool
}
type Claim struct {
	ID         string `json:"id"`
	Digest     string `json:"digest"`
	IssuerBoot string `json:"issuer_boot"`
	Egress     string `json:"egress"`
	EgressBoot string `json:"egress_boot"`
}
type Issuer struct {
	mu     sync.Mutex
	boot   string
	clock  Clock
	policy Policy
	active map[string]*grant
	halted bool
}

func NewIssuer(p Policy, clock Clock) (*Issuer, error) {
	boot, e := ID()
	if e != nil {
		return nil, e
	}
	if clock == nil {
		clock = NewClock()
	}
	return &Issuer{boot: boot, clock: clock, policy: p, active: map[string]*grant{}}, nil
}
func (i *Issuer) Boot() string { return i.boot }
func (i *Issuer) Prepare(c Command) (Command, error) {
	i.mu.Lock()
	defer i.mu.Unlock()
	if i.halted {
		return Command{}, errors.New("n18_supervised_halted")
	}
	for id, g := range i.active {
		if i.clock.Mono() >= g.deadline {
			delete(i.active, id)
		}
	}
	if len(i.active) >= MaxPrepared {
		return Command{}, errors.New("n18_prepared_capacity")
	}
	var err error
	c.ID, err = ID()
	if err != nil {
		return Command{}, err
	}
	c.IssuerBoot = i.boot
	c.ExpiresAt = i.clock.Wall().Add(60 * time.Second)
	c.PolicyRevision = i.policy.Revision
	if err = c.Validate(i.policy); err != nil {
		return Command{}, err
	}
	i.active[c.ID] = &grant{command: c, deadline: i.clock.Mono() + 60*time.Second}
	return c, nil
}
func (i *Issuer) check(q Claim) (*grant, error) {
	g := i.active[q.ID]
	if i.halted || g == nil || q.IssuerBoot != i.boot || q.Digest != g.command.Digest() || q.Egress != g.command.Egress || q.EgressBoot != g.command.EgressBoot || !i.clock.Wall().Before(g.command.ExpiresAt) || i.clock.Mono() >= g.deadline {
		return nil, errors.New("n18_grant_invalid_or_expired")
	}
	return g, nil
}
func (i *Issuer) Arm(q Claim) error {
	i.mu.Lock()
	defer i.mu.Unlock()
	g, e := i.check(q)
	if e != nil {
		return e
	}
	if g.armed || g.consumed {
		return errors.New("n18_grant_already_armed")
	}
	g.armed = true
	return nil
}
func (i *Issuer) Consume(q Claim) error {
	i.mu.Lock()
	defer i.mu.Unlock()
	g, e := i.check(q)
	if e != nil {
		return e
	}
	if !g.armed || g.consumed {
		return errors.New("n18_grant_consumed_or_unapproved")
	}
	g.consumed = true
	return nil
}
func (i *Issuer) Halt()        { i.mu.Lock(); defer i.mu.Unlock(); i.halted = true }
func ClaimFor(c Command) Claim { return Claim{c.ID, c.Digest(), c.IssuerBoot, c.Egress, c.EgressBoot} }

// Domain-separated signatures bind the exact RPC purpose and complete bytes.
// Existing LS caller credentials are reused without accepting ordinary LS calls
// as supervised authority. No signed boolean can mint a grant in an egress.
func Sign(key []byte, purpose string, body []byte) string {
	m := hmac.New(sha256.New, key)
	m.Write([]byte("mytradingdesk:n18:v1:" + purpose + "\x00"))
	m.Write(body)
	return hex.EncodeToString(m.Sum(nil))
}
func Verify(key []byte, purpose string, body []byte, signature string) bool {
	if len(key) < 32 {
		return false
	}
	got, e := hex.DecodeString(signature)
	if e != nil {
		return false
	}
	expected, _ := hex.DecodeString(Sign(key, purpose, body))
	return hmac.Equal(got, expected)
}
func VerifyWire(c Command, body []byte, credentialBinding []byte) error {
	if len(body) > MaxCommandBytes || StrictJSON(body) != nil || Digest(body) != c.BodyDigest || Digest(credentialBinding) != c.CredentialDigest {
		return fmt.Errorf("n18_prepared_wire_mismatch")
	}
	return nil
}
