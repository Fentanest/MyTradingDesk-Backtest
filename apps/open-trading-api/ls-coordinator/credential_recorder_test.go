package main

import (
	"encoding/json"
	"os"
	"path/filepath"
	"strings"
	"testing"
)

func TestCredentialRecorderWritesExactFiveFieldDTO(t *testing.T) {
	root := t.TempDir()
	recorder := newCredentialRecorder(root)
	if err := recorder.Record("token", "success"); err != nil {
		t.Fatal(err)
	}
	path := filepath.Join(root, "credential-observations.jsonl")
	body, err := os.ReadFile(path)
	if err != nil {
		t.Fatal(err)
	}
	var event map[string]any
	if err := json.Unmarshal(body, &event); err != nil {
		t.Fatal(err)
	}
	for _, field := range []string{"timestamp", "owner", "logical_credential", "operation_class", "success_failure_class"} {
		if _, ok := event[field]; !ok {
			t.Fatalf("missing %s: %#v", field, event)
		}
	}
	if len(event) != 5 {
		t.Fatalf("credential event has %d fields: %#v", len(event), event)
	}
	for _, forbidden := range []string{"url", "query", "body", "raw_error", "secret"} {
		if strings.Contains(string(body), forbidden) {
			t.Fatalf("credential event leaked %q: %s", forbidden, body)
		}
	}
	info, err := os.Stat(path)
	if err != nil {
		t.Fatal(err)
	}
	if info.Mode().Perm() != 0o640 {
		t.Fatalf("credential ledger mode=%#o", info.Mode().Perm())
	}
}
