package main

import (
	"testing"
)

func TestLSWSKeysLoadPairsAndKeepHalfConfiguredKeysInactive(t *testing.T) {
	env := map[string]string{
		"LS_WS_APP_1": "app-1", "LS_WS_SEC_1": "sec-1",
		"LS_WS_APP_2": "app-2",
	}
	keys := loadLSWSKeys(func(name string) string { return env[name] })
	if len(keys) != 2 || keys[0].Index != 1 || keys[0].Name != "" || !keys[0].active() {
		t.Fatalf("keys=%+v", keys)
	}
	if keys[1].Index != 2 || keys[1].active() {
		t.Fatalf("a key with one half must stay inactive: %+v", keys[1])
	}
}
