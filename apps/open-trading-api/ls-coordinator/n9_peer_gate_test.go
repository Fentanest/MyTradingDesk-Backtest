package main

import (
	"encoding/json"
	"os"
	"testing"
)

func n9WriteState(t *testing.T, g *firewallStateGate, s firewallState) {
	t.Helper()
	b, _ := json.Marshal(s)
	tmp := g.path + ".next"
	if err := os.WriteFile(tmp, b, 0600); err != nil {
		t.Fatal(err)
	}
	if err := os.Rename(tmp, g.path); err != nil {
		t.Fatal(err)
	}
}

func TestN9PeerRejectsMalformedAddress(t *testing.T) {
	g := testFirewallGate(t, validFirewallState())
	g.localIPv4 = func() ([]string, error) { return []string{"172.30.0.8"}, nil }
	for _, peer := range []string{"", "172.30.0.8", "host:1234", "[2001:db8::1]:1234", "172.30.0.8:bad", "172.30.0.8:65536", "172.30.0.8:0"} {
		t.Run(peer, func(t *testing.T) {
			if err := g.ReadyForWSPeer(peer); err == nil {
				t.Fatal("malformed peer admitted")
			}
		})
	}
}

func TestN9PeerMembershipUsesValidatedSnapshot(t *testing.T) {
	s := validFirewallState()
	g := testFirewallGate(t, s)
	var reads int
	g.localIPv4 = func() ([]string, error) {
		reads++
		replacement := s
		replacement.WSSources = []string{"172.30.0.99"}
		replacement.Status = "blocked"
		n9WriteState(t, g, replacement)
		return []string{s.RestSource}, nil
	}
	if err := g.ReadyForWSPeer("172.30.0.99:1234"); err == nil {
		t.Fatal("unvalidated replacement admitted peer")
	}
	if reads != 1 {
		t.Fatalf("validation reads=%d", reads)
	}
}
