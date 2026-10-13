package credentialstatus

import (
	"bufio"
	"encoding/json"
	"os"
	"path/filepath"
	"testing"
	"time"
)

func TestRecorderDurableDTOHasExactlyFiveSanitizedFields(t *testing.T) {
	root := t.TempDir()
	recorder := New(root)
	recorder.now = func() time.Time { return time.Date(2026, 9, 2, 0, 0, 0, 0, time.UTC) }
	if err := recorder.Record("api-gateway", "kis:prod", "business", "success"); err != nil {
		t.Fatal(err)
	}
	path := filepath.Join(root, "audit", "credential-observations.jsonl")
	info, err := os.Stat(path)
	if err != nil {
		t.Fatal(err)
	}
	if info.Mode().Perm() != 0o640 {
		t.Fatalf("mode=%#o want=0640", info.Mode().Perm())
	}
	file, err := os.Open(path)
	if err != nil {
		t.Fatal(err)
	}
	defer file.Close()
	scanner := bufio.NewScanner(file)
	if !scanner.Scan() {
		t.Fatal("missing recorder event")
	}
	event := map[string]any{}
	if err := json.Unmarshal(scanner.Bytes(), &event); err != nil {
		t.Fatal(err)
	}
	if len(event) != 5 {
		t.Fatalf("expected five fields, got %#v", event)
	}
	for _, key := range []string{"timestamp", "owner", "logical_credential", "operation_class", "success_failure_class"} {
		if _, ok := event[key]; !ok {
			t.Fatalf("missing %s: %#v", key, event)
		}
	}
	for _, forbidden := range []string{"url", "query", "body", "error", "token", "key"} {
		if _, ok := event[forbidden]; ok {
			t.Fatalf("forbidden recorder field %s: %#v", forbidden, event)
		}
	}

	restarted := New(root)
	snapshot := restarted.Snapshot()
	if len(snapshot) != 1 || snapshot[0].LastSuccessAt == "" {
		t.Fatalf("durable status did not restore: %#v", snapshot)
	}
}
