package handlers

import (
	"context"
	"errors"
	"testing"
)

type fakeBroker struct {
	availProfiles map[string]bool
	reconnected   []string
	failOn        string
}

func (f *fakeBroker) Available(profile string) bool { return f.availProfiles[profile] }

func (f *fakeBroker) Reconnect(_ context.Context, profile string) error {
	f.reconnected = append(f.reconnected, profile)
	if profile == f.failOn {
		return errors.New("boom")
	}
	return nil
}

func TestReconnectNonKisBrokersRunsAvailableProfilesOnly(t *testing.T) {
	kiwoom := &fakeBroker{availProfiles: map[string]bool{"prod": true, "paper": true}}
	ls := &fakeBroker{availProfiles: map[string]bool{"prod": true}} // prod-only
	toss := &fakeBroker{availProfiles: map[string]bool{"prod": true}, failOn: "prod"}

	d := &Deps{Kiwoom: nil, LS: nil, Toss: nil}
	// Inject via the interface-typed targets by overriding through a local Deps copy
	// is not possible (concrete fields), so test the pure helper directly.
	results := reconnectNonKisBrokersFor(context.Background(), []namedBroker{
		{"kiwoom", kiwoom},
		{"ls", ls},
		{"toss", toss},
	})

	if results["kiwoom:prod"] != "ok" {
		t.Fatalf("kiwoom prod should reconnect ok, got %v", results)
	}
	if _, ok := results["kiwoom:paper"]; ok {
		t.Fatalf("reconnect must never iterate paper, got %v", results)
	}
	if results["ls:prod"] != "ok" {
		t.Fatalf("ls prod should reconnect ok, got %v", results)
	}
	if _, ok := results["ls:paper"]; ok {
		t.Fatalf("ls paper is not available and must be skipped, got %v", results)
	}
	if results["toss:prod"] == "" || results["toss:prod"][:5] != "error" {
		t.Fatalf("toss prod should report the error, got %v", results)
	}
	_ = d
}

func TestParseHHMM(t *testing.T) {
	cases := []struct {
		in     string
		hh, mm int
		ok     bool
	}{
		{"07:55", 7, 55, true},
		{"00:00", 0, 0, true},
		{"23:59", 23, 59, true},
		{"24:00", 0, 0, false},
		{"07:60", 0, 0, false},
		{"bad", 0, 0, false},
		{"", 0, 0, false},
	}
	for _, c := range cases {
		hh, mm, ok := parseHHMM(c.in)
		if ok != c.ok || (ok && (hh != c.hh || mm != c.mm)) {
			t.Fatalf("parseHHMM(%q)=(%d,%d,%v) want (%d,%d,%v)", c.in, hh, mm, ok, c.hh, c.mm, c.ok)
		}
	}
}

func TestBrokerReconnectEnabledDefault(t *testing.T) {
	t.Setenv("BROKER_RECONNECT_ENABLED", "")
	if !brokerReconnectEnabled() {
		t.Fatalf("unset BROKER_RECONNECT_ENABLED should default to true")
	}
	t.Setenv("BROKER_RECONNECT_ENABLED", "false")
	if brokerReconnectEnabled() {
		t.Fatalf("explicit false must disable")
	}
}
