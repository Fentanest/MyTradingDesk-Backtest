package orderguard

import (
	"encoding/json"
	"os"
	"path/filepath"
	"sync"
	"sync/atomic"
	"testing"
	"time"
)

type fixtureClock struct {
	mu   sync.Mutex
	wall time.Time
	mono time.Duration
}

func (c *fixtureClock) Wall() time.Time     { c.mu.Lock(); defer c.mu.Unlock(); return c.wall }
func (c *fixtureClock) Mono() time.Duration { c.mu.Lock(); defer c.mu.Unlock(); return c.mono }
func (c *fixtureClock) advance(wall, mono time.Duration) {
	c.mu.Lock()
	defer c.mu.Unlock()
	c.wall = c.wall.Add(wall)
	c.mono += mono
}
func fixturePolicy(t *testing.T) Policy {
	t.Helper()
	p := LoadPolicy("../contracts/temporary-order-policy.json")
	if !p.Supported {
		t.Fatal("policy not loaded")
	}
	return p
}
func fixtureTime(t *testing.T, value string) time.Time {
	t.Helper()
	v, e := time.Parse(time.RFC3339, value)
	if e != nil {
		t.Fatal(e)
	}
	return v
}
func TestN18PolicyBoundaryAndFailure(t *testing.T) {
	p := fixturePolicy(t)
	raw, err := os.ReadFile("../contracts/fixtures/n18-boundaries.json")
	if err != nil {
		t.Fatal(err)
	}
	var fixture struct {
		Cases []struct {
			UTC     string `json:"utc"`
			Blocked bool   `json:"blocked"`
		} `json:"cases"`
	}
	if err = json.Unmarshal(raw, &fixture); err != nil || len(fixture.Cases) != 18 {
		t.Fatal("shared boundary fixture", err)
	}
	for _, row := range fixture.Cases {
		now := fixtureTime(t, row.UTC)
		for _, op := range []Operation{New, Increase, Revise, Protect, Reserve} {
			if got := p.Check(now, Domestic, op) != nil; got != row.Blocked {
				t.Fatalf("%s %s blocked=%v want=%v", row.UTC, op, got, row.Blocked)
			}
		}
		if p.Check(now, Domestic, Cancel) != nil || p.Check(now, Foreign, New) != nil {
			t.Fatal("cancel/foreign changed")
		}
	}
	for _, p := range []Policy{{}, ParsePolicy([]byte(`{"version":9}`))} {
		if p.Check(time.Now(), Domestic, New) == nil {
			t.Fatal("bad policy open")
		}
		if p.Check(time.Now(), Domestic, Cancel) != nil {
			t.Fatal("bad policy blocked cancel")
		}
	}
	for _, value := range []string{"2026-09-13T23:59:59+09:00", "2026-09-14T00:00:00+09:00"} {
		if p.Check(fixtureTime(t, value), Domestic, New) != nil {
			t.Fatal("midnight is outside evening")
		}
	}
	t.Log("six clock boundaries × three dates × five mutations; cancel/foreign positive controls")
}
func TestN18FinalWireRejectsAmbiguity(t *testing.T) {
	for _, raw := range []string{`{"a":1,"a":2}`, `{"A":1,"a":1}`, `{"request":{"qty":1,"QTY":2}}`} {
		if StrictJSON([]byte(raw)) == nil {
			t.Fatal("accepted ambiguous JSON")
		}
	}
	for _, path := range []string{"/uapi/domestic-stock/v1/trading/../trading/order-cash", "/uapi/domestic-stock/v1/trading/order%2dcash", "/uapi/domestic-stock/v1/trading/order-cash?x=1", "/uapi/domestic-stock/v1/trading/order-cash#x"} {
		if _, e := Classify("kis", "POST", path, "TTTC0802U", []byte(`{}`)); e == nil {
			t.Fatal(path)
		}
	}
	for _, raw := range []string{`{}`, `{"RVSE_CNCL_DVSN_CD":"03"}`, `{"rvse_cncl_dvsn_cd":"02"}`} {
		if _, e := Classify("kis", "POST", "/uapi/domestic-stock/v1/trading/order-rvsecncl", "TTTC0013U", []byte(raw)); e == nil {
			t.Fatal(raw)
		}
	}
	for _, v := range []struct {
		value string
		want  Operation
	}{{"01", Revise}, {"02", Cancel}} {
		c, e := Classify("kis", "POST", "/uapi/domestic-stock/v1/trading/order-rvsecncl", "TTTC0013U", []byte(`{"RVSE_CNCL_DVSN_CD":"`+v.value+`"}`))
		if e != nil || c.Operation != v.want {
			t.Fatalf("%+v %v", c, e)
		}
	}
	c, e := Classify("toss", "POST", "/api/v1/orders", "", []byte(`{"symbol":"005930","market":"us"}`))
	if e != nil || c.Market != Unknown {
		t.Fatal("untrusted market promoted")
	}
}
func fixtureCommand(t *testing.T, i *Issuer, boot string) Command {
	t.Helper()
	c, e := i.Prepare(Command{Provider: "ls", Profile: "prod", Account: "fixture-account", Market: Domestic, Venue: "KRX", Phase: "after", Symbol: "005930", Side: "BUY", Operation: New, Quantity: "1", Price: "70000", OrderType: "00", Path: "/stock/order", TR: "CSPAT00601", BodyDigest: Digest([]byte(`{}`)), CredentialDigest: Digest([]byte("fixture-only")), Egress: "ls-coordinator", EgressBoot: boot, NamedExemption: "n18_supervised_legacy_phase_only"})
	if e != nil {
		t.Fatal(e)
	}
	return c
}
func TestN18IssuerSingleConsumeTamperClockAndRestart(t *testing.T) {
	clock := &fixtureClock{wall: fixtureTime(t, "2026-09-14T07:00:00Z")}
	i, _ := NewIssuer(fixturePolicy(t), clock)
	c := fixtureCommand(t, i, "egress-boot")
	q := ClaimFor(c)
	fields := []string{"quantity", "price", "account", "provider", "profile", "phase", "venue", "path", "tr", "body_digest", "policy_revision"}
	raw, _ := json.Marshal(c)
	for _, field := range fields {
		var m map[string]any
		_ = json.Unmarshal(raw, &m)
		m[field] = "tampered"
		b, _ := json.Marshal(m)
		var changed Command
		_ = json.Unmarshal(b, &changed)
		if i.Arm(ClaimFor(changed)) == nil {
			t.Fatal("accepted " + field)
		}
	}
	if i.Arm(q) != nil || i.Arm(q) == nil {
		t.Fatal("arm was not one-shot")
	}
	var winners atomic.Int64
	var wg sync.WaitGroup
	for n := 0; n < 16; n++ {
		wg.Add(1)
		go func() {
			defer wg.Done()
			if i.Consume(q) == nil {
				winners.Add(1)
			}
		}()
	}
	wg.Wait()
	if winners.Load() != 1 {
		t.Fatal(winners.Load())
	}
	c = fixtureCommand(t, i, "egress-boot")
	q = ClaimFor(c)
	if i.Arm(q) != nil {
		t.Fatal("arm")
	}
	clock.advance(-time.Hour, 61*time.Second)
	if i.Consume(q) == nil {
		t.Fatal("wall rollback extended grant")
	}
	fresh, _ := NewIssuer(fixturePolicy(t), clock)
	if fresh.Consume(q) == nil {
		t.Fatal("issuer restart restored grant")
	}
	t.Log("16 concurrent consumers: exactly one; 11 bound fields rejected; monotonic expiry and restart closed")
}
func TestN18EvidenceDurableMarkerFailureAndRestart(t *testing.T) {
	clock := &fixtureClock{wall: fixtureTime(t, "2026-09-14T07:00:00Z")}
	root := filepath.Join(t.TempDir(), "evidence")
	s, e := NewEvidenceStore(root, clock)
	if e != nil {
		t.Fatal(e)
	}
	i, _ := NewIssuer(fixturePolicy(t), clock)
	c := fixtureCommand(t, i, s.Boot())
	if i.Arm(ClaimFor(c)) != nil {
		t.Fatal("arm")
	}
	a, e := s.Prepare(c, []byte(`{}`), []byte("fixture-only"))
	if e != nil {
		t.Fatal(e)
	}
	if e = a.Start(i.Consume); e != nil {
		t.Fatal(e)
	}
	if e = os.Mkdir(filepath.Join(a.directory, "response.private.bin"), 0700); e != nil {
		t.Fatal(e)
	}
	result, e := a.Finish(200, []byte(`{"account":"fixture-account","InptPwd":"fixture-secret"}`), clock.Wall(), nil)
	if e == nil || !result.Sent || result.Outcome != "outcome_unknown" {
		t.Fatal("response failure hidden")
	}
	restarted, e := NewEvidenceStore(root, clock)
	if e != nil {
		t.Fatal(e)
	}
	next := fixtureCommand(t, i, restarted.Boot())
	if _, e = restarted.Prepare(next, []byte(`{}`), []byte("fixture-only")); e == nil {
		t.Fatal("restart cleared halt")
	}
	info, _ := os.Stat(filepath.Join(a.directory, "command.private.json"))
	if info.Mode().Perm() != 0600 {
		t.Fatal(info.Mode())
	}
	info, _ = os.Stat(a.directory)
	if info.Mode().Perm() != 0700 {
		t.Fatal(info.Mode())
	}
}
