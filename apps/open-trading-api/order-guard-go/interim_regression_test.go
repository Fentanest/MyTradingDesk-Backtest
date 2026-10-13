package orderguard

import (
	"bytes"
	"encoding/json"
	"os"
	"testing"
	"time"
)

func reviewPolicy(t *testing.T) ([]byte, Policy) {
	t.Helper()
	raw, err := os.ReadFile("../contracts/temporary-order-policy.json")
	if err != nil {
		t.Fatal(err)
	}
	p := ParsePolicy(raw)
	if !p.Supported {
		t.Fatal("positive policy failed")
	}
	return raw, p
}
func TestN18InterimIssuerEveryCommandFieldAndWireBinding(t *testing.T) {
	_, p := reviewPolicy(t)
	clock := &fixtureClock{wall: time.Date(2026, 9, 14, 7, 0, 0, 0, time.UTC)}
	i, _ := NewIssuer(p, clock)
	c := fixtureCommand(t, i, "synthetic-egress-boot")
	raw, _ := json.Marshal(c)
	var fields map[string]json.RawMessage
	_ = json.Unmarshal(raw, &fields)
	if i.Consume(ClaimFor(c)) == nil {
		t.Fatal("unarmed consume")
	}
	for field := range fields {
		var values map[string]json.RawMessage
		_ = json.Unmarshal(raw, &values)
		if field == "expires_at" {
			values[field] = json.RawMessage(`"2026-09-14T07:00:59Z"`)
		} else {
			values[field] = json.RawMessage(`"changed-by-review"`)
		}
		altered, _ := json.Marshal(values)
		var changed Command
		if err := json.Unmarshal(altered, &changed); err != nil {
			t.Fatal(err)
		}
		if changed.Digest() == c.Digest() {
			t.Fatalf("mutation missing: %s", field)
		}
		if i.Arm(ClaimFor(changed)) == nil {
			t.Fatalf("mutation accepted: %s", field)
		}
	}
	if err := VerifyWire(c, []byte(`{}`), []byte("fixture-only")); err != nil {
		t.Fatal("positive wire", err)
	}
	for _, x := range []struct{ body, cred []byte }{{[]byte(`{ }`), []byte("fixture-only")}, {[]byte(`{}`), []byte("wrong-binding")}, {[]byte(`{"a":1,"a":2}`), []byte("fixture-only")}} {
		if VerifyWire(c, x.body, x.cred) == nil {
			t.Fatal("wire/binding mutation accepted")
		}
	}
	if i.Arm(ClaimFor(c)) != nil || i.Consume(ClaimFor(c)) != nil {
		t.Fatal("unchanged command denied")
	}
	if i.Consume(ClaimFor(c)) == nil || i.Arm(ClaimFor(c)) == nil {
		t.Fatal("replay reopened command")
	}
	t.Logf("all %d serialized command fields reject mutation; unarmed/replay/raw-wire/credential binding controls PASS", len(fields))
}
func TestN18InterimPolicyRejectsWrongArrayElements(t *testing.T) {
	raw, _ := reviewPolicy(t)
	for _, tc := range []struct{ name, old, replacement string }{
		{"operations", `["new", "increase", "revise", "protect", "reserve"]`, `["new increase revise protect reserve"]`},
		{"venues", `["KRX", "NXT", "SOR"]`, `["KRX NXT SOR"]`},
	} {
		t.Run(tc.name, func(t *testing.T) {
			candidate := bytes.Replace(raw, []byte(tc.old), []byte(tc.replacement), 1)
			if bytes.Equal(candidate, raw) {
				t.Fatal("mutation missing")
			}
			p := ParsePolicy(candidate)
			t.Logf("supported=%v", p.Supported)
			if p.Supported {
				t.Error("invalid token array accepted as supported policy")
			}
		})
	}
}
func TestN18InterimStrictDecodeRejectsUnicodeFieldAlias(t *testing.T) {
	raw, _ := reviewPolicy(t)
	candidate := bytes.Replace(raw, []byte(`"version": 1`), []byte(`"version": 9, "verſion": 1`), 1)
	t.Logf("strict_error=%v supported=%v", StrictJSON(candidate), ParsePolicy(candidate).Supported)
	if ParsePolicy(candidate).Supported {
		t.Fatal("duplicate decoder-equivalent version keys accepted; version 9 overwritten")
	}
}
func TestN18InterimWireRejectsMismatchedOperationBody(t *testing.T) {
	_, p := reviewPolicy(t)
	clock := &fixtureClock{wall: time.Date(2026, 9, 14, 7, 0, 0, 0, time.UTC)}
	g := &Gate{p, clock}
	cases := []struct{ name, provider, method, path, tr, body string }{
		{"ls_cancel_tr_new_block", "ls", "POST", "/stock/order", "CSPAT00801", `{"CSPAT00601InBlock1":{"OrdQty":1}}`},
		{"ls_conflicting_blocks", "ls", "POST", "/stock/order", "CSPAT00801", `{"CSPAT00801InBlock1":{"OrgOrdNo":1},"CSPAT00601InBlock1":{"OrdQty":1}}`},
		{"kis_nested_operation_conflict", "kis", "POST", "/uapi/domestic-stock/v1/trading/order-rvsecncl", "TTTC0013U", `{"RVSE_CNCL_DVSN_CD":"02","request":{"RVSE_CNCL_DVSN_CD":"01"}}`},
		{"get_mutation_path_invalid_body", "kis", "GET", "/uapi/domestic-stock/v1/trading/order-cash", "TTTC0802U", `not-json`},
		{"get_unregistered_path", "unknown", "GET", "https://invalid.test/order?x=1", "UNKNOWN", `not-json`},
	}
	for _, c := range cases {
		t.Run(c.name, func(t *testing.T) {
			classification, e := Classify(c.provider, c.method, c.path, c.tr, []byte(c.body))
			gateErr := g.Wire(c.provider, c.method, c.path, c.tr, []byte(c.body))
			t.Logf("class=%+v classify_error=%v gate_error=%v", classification, e, gateErr)
			if e == nil {
				t.Error("invalid final wire accepted")
			}
		})
	}
}
func TestN18InterimIssuerExactExpiryBootHaltAndMAC(t *testing.T) {
	_, p := reviewPolicy(t)
	for _, delta := range []time.Duration{60*time.Second - time.Nanosecond, 60 * time.Second} {
		clock := &fixtureClock{wall: time.Date(2026, 9, 14, 7, 0, 0, 0, time.UTC)}
		i, e := NewIssuer(p, clock)
		if e != nil {
			t.Fatal(e)
		}
		c := fixtureCommand(t, i, "synthetic-egress-boot")
		q := ClaimFor(c)
		wrong := q
		wrong.EgressBoot = "changed"
		if i.Arm(wrong) == nil {
			t.Fatal("boot mutation accepted")
		}
		if i.Arm(q) != nil {
			t.Fatal("arm")
		}
		clock.advance(delta, delta)
		allowed := i.Consume(q) == nil
		if allowed != (delta < 60*time.Second) {
			t.Fatalf("delta=%v allowed=%v", delta, allowed)
		}
	}
	clock := &fixtureClock{wall: time.Date(2026, 9, 14, 7, 0, 0, 0, time.UTC)}
	i, _ := NewIssuer(p, clock)
	c := fixtureCommand(t, i, "synthetic-egress-boot")
	q := ClaimFor(c)
	if i.Arm(q) != nil {
		t.Fatal("arm")
	}
	i.Halt()
	if i.Consume(q) == nil {
		t.Fatal("halt bypass")
	}
	key := bytes.Repeat([]byte{7}, 32)
	body := []byte(`{"fixture":true}`)
	sig := Sign(key, "consume", body)
	if !Verify(key, "consume", body, sig) || Verify(key, "arm", body, sig) || Verify(key, "consume", []byte(`{}`), sig) || Verify([]byte("short"), "consume", body, sig) {
		t.Fatal("MAC binding failure")
	}
	t.Log("exact 60s UTC/monotonic boundary, boot mutation, halt and purpose/body MAC controls PASS")
}
