package credentialstatus

import (
	"bufio"
	"encoding/json"
	"fmt"
	"os"
	"path/filepath"
	"strings"
	"sync"
	"testing"
	"time"
)

func fixedTime() time.Time {
	return time.Date(2026, 9, 2, 0, 0, 0, 0, time.UTC)
}

func TestRecorderDurableDTOHasExactlyFiveSanitizedFields(t *testing.T) {
	root := t.TempDir()
	path := filepath.Join(root, "audit", "credential-observations.jsonl")
	recorder := NewAtPath(path, Options{
		ValidateLabels: true,
		Now:            fixedTime,
	})
	if err := recorder.Record("api-gateway", "kis:prod", "business", "success"); err != nil {
		t.Fatal(err)
	}
	info, err := os.Stat(path)
	if err != nil {
		t.Fatal(err)
	}
	if info.Mode().Perm() != 0o640 {
		t.Fatalf("mode=%#o want=0640", info.Mode().Perm())
	}
	dirInfo, err := os.Stat(filepath.Dir(path))
	if err != nil {
		t.Fatal(err)
	}
	if dirInfo.Mode().Perm() != 0o750 {
		t.Fatalf("dir mode=%#o want=0750", dirInfo.Mode().Perm())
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
	if event["timestamp"] != fixedTime().Format(time.RFC3339Nano) {
		t.Fatalf("timestamp = %v", event["timestamp"])
	}

	restarted := NewAtPath(path, Options{ValidateLabels: true})
	snapshot := restarted.Snapshot()
	if len(snapshot) != 1 || snapshot[0].LastSuccessAt == "" {
		t.Fatalf("durable status did not restore: %#v", snapshot)
	}
	status, ok := restarted.StatusFor("api-gateway", "kis:prod")
	if !ok || status.LastResultClass != "success" || status.LastOperationClass != "business" {
		t.Fatalf("StatusFor = %+v, %v", status, ok)
	}
}

func TestRecordNormalizesAndValidatesLabels(t *testing.T) {
	root := t.TempDir()
	path := filepath.Join(root, "audit", "credential-observations.jsonl")
	recorder := NewAtPath(path, Options{
		ValidateLabels: true,
		Now:            fixedTime,
	})
	if err := recorder.Record("  API-Gateway ", " KIS:Prod ", " Business ", " SUCCESS "); err != nil {
		t.Fatal(err)
	}
	status, ok := recorder.StatusFor("api-gateway", "kis:prod")
	if !ok {
		t.Fatal("normalized key missing")
	}
	if status.Owner != "api-gateway" || status.LogicalCredential != "kis:prod" ||
		status.LastOperationClass != "business" || status.LastResultClass != "success" {
		t.Fatalf("status = %+v", status)
	}
	body, err := os.ReadFile(path)
	if err != nil {
		t.Fatal(err)
	}
	var event Event
	if err := json.Unmarshal(body, &event); err != nil {
		t.Fatal(err)
	}
	if event.Owner != "api-gateway" || event.LogicalCredential != "kis:prod" ||
		event.OperationClass != "business" || event.SuccessFailureClass != "success" {
		t.Fatalf("event = %+v", event)
	}

	for _, tc := range []struct {
		name  string
		args  [4]string
		field string
	}{
		{"owner empty", [4]string{"", "kis:prod", "business", "success"}, "owner"},
		{"owner invalid", [4]string{"-owner", "kis:prod", "business", "success"}, "owner"},
		{"logical credential invalid", [4]string{"api-gateway", "bad label", "business", "success"}, "logical credential"},
		{"operation class invalid", [4]string{"api-gateway", "kis:prod", "bad/class", "success"}, "operation class"},
		{"result class invalid", [4]string{"api-gateway", "kis:prod", "business", ":bad"}, "result class"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			err := recorder.Record(tc.args[0], tc.args[1], tc.args[2], tc.args[3])
			want := fmt.Sprintf("invalid credential recorder %s", tc.field)
			if err == nil || err.Error() != want {
				t.Fatalf("err = %v, want %q", err, want)
			}
		})
	}
}

func TestValidLabel(t *testing.T) {
	for _, value := range []string{
		"a", "0", "api-gateway", "kis:prod", "a.b_c-d:e", "  KIS:PROD  ",
		strings.Repeat("a", 128),
	} {
		if !ValidLabel(value) {
			t.Fatalf("ValidLabel(%q) = false, want true", value)
		}
	}
	for _, value := range []string{
		"", "   ", "-a", ".a", ":a", "_a", "a b", "a/b", "a@b",
		strings.Repeat("a", 129), "é",
	} {
		if ValidLabel(value) {
			t.Fatalf("ValidLabel(%q) = true, want false", value)
		}
	}
}

func TestRecordWithoutValidationPreservesRawFields(t *testing.T) {
	root := t.TempDir()
	path := filepath.Join(root, "credential-observations.jsonl")
	recorder := NewAtPath(path, Options{Now: fixedTime})
	if err := recorder.Record("LS-Owner", "LS:WS:1", "Token", "Success"); err != nil {
		t.Fatal(err)
	}
	status, ok := recorder.StatusFor("LS-Owner", "LS:WS:1")
	if !ok || status.Owner != "LS-Owner" || status.LastResultClass != "Success" {
		t.Fatalf("status = %+v, %v", status, ok)
	}
}

func TestRecordSymlinkRejected(t *testing.T) {
	parent := t.TempDir()
	target := filepath.Join(parent, "target.jsonl")
	if err := os.WriteFile(target, []byte("keep\n"), 0o600); err != nil {
		t.Fatal(err)
	}
	dir := filepath.Join(parent, "audit")
	if err := os.MkdirAll(dir, 0o750); err != nil {
		t.Fatal(err)
	}
	link := filepath.Join(dir, "credential-observations.jsonl")
	if err := os.Symlink(target, link); err != nil {
		t.Fatal(err)
	}
	recorder := NewAtPath(link, Options{ValidateLabels: true})
	err := recorder.Record("api-gateway", "kis:prod", "business", "success")
	if err == nil || err.Error() != "credential observation ledger must not be a symlink" {
		t.Fatalf("default symlink err = %v", err)
	}
	custom := NewAtPath(link, Options{
		ValidateLabels: true,
		SymlinkError:   "custom symlink refused",
	})
	err = custom.Record("api-gateway", "kis:prod", "business", "success")
	if err == nil || err.Error() != "custom symlink refused" {
		t.Fatalf("custom symlink err = %v", err)
	}
	body, err := os.ReadFile(target)
	if err != nil {
		t.Fatal(err)
	}
	if string(body) != "keep\n" {
		t.Fatalf("symlink target modified: %q", body)
	}
}

func TestRecorderUnavailableAndNilReceivers(t *testing.T) {
	var nilRecorder *Recorder
	want := "credential recorder is unavailable"
	if err := nilRecorder.Record("api-gateway", "kis:prod", "business", "success"); err == nil || err.Error() != want {
		t.Fatalf("nil Record err = %v", err)
	}
	empty := NewAtPath("", Options{})
	if err := empty.Record("api-gateway", "kis:prod", "business", "success"); err == nil || err.Error() != want {
		t.Fatalf("empty path Record err = %v", err)
	}
	if snap := nilRecorder.Snapshot(); snap == nil || len(snap) != 0 {
		t.Fatalf("nil Snapshot = %#v, want non-nil empty slice", snap)
	}
	if status, ok := nilRecorder.StatusFor("a", "b"); ok || status != (Status{}) {
		t.Fatalf("nil StatusFor = (%+v, %v)", status, ok)
	}
	if status, ok := empty.StatusFor("a", "b"); ok || status != (Status{}) {
		t.Fatalf("missing StatusFor = (%+v, %v)", status, ok)
	}
}

func TestTrackFilterPersistsButOnlyTracksMatches(t *testing.T) {
	root := t.TempDir()
	path := filepath.Join(root, "credential-observations.jsonl")
	filter := func(event Event) bool {
		return event.Owner == "ls-coordinator" && event.LogicalCredential == "ls:prod"
	}
	recorder := NewAtPath(path, Options{TrackFilter: filter})
	if err := recorder.Record("ls-coordinator", "ls:ws:1", "subscribe", "success"); err != nil {
		t.Fatal(err)
	}
	if _, ok := recorder.StatusFor("ls-coordinator", "ls:ws:1"); ok {
		t.Fatal("untracked event entered latest status")
	}
	if len(recorder.Snapshot()) != 0 {
		t.Fatalf("snapshot after untracked = %#v", recorder.Snapshot())
	}
	if err := recorder.Record("ls-coordinator", "ls:prod", "token", "failure"); err != nil {
		t.Fatal(err)
	}
	if status, ok := recorder.StatusFor("ls-coordinator", "ls:prod"); !ok ||
		status.LastOperationClass != "token" || status.LastResultClass != "failure" ||
		status.LastFailureAt == "" || status.LastSuccessAt != "" {
		t.Fatalf("tracked status = %+v, %v", status, ok)
	}
	if len(recorder.Snapshot()) != 1 {
		t.Fatalf("snapshot = %#v", recorder.Snapshot())
	}

	lines := 0
	file, err := os.Open(path)
	if err != nil {
		t.Fatal(err)
	}
	scanner := bufio.NewScanner(file)
	for scanner.Scan() {
		lines++
	}
	_ = file.Close()
	if lines != 2 {
		t.Fatalf("durable lines = %d, want 2", lines)
	}

	restarted := NewAtPath(path, Options{TrackFilter: filter})
	if _, ok := restarted.StatusFor("ls-coordinator", "ls:ws:1"); ok {
		t.Fatal("untracked event restored into latest status")
	}
	if len(restarted.Snapshot()) != 1 {
		t.Fatalf("restarted snapshot = %#v", restarted.Snapshot())
	}
	unfiltered := NewAtPath(path, Options{})
	if len(unfiltered.Snapshot()) != 2 {
		t.Fatalf("unfiltered snapshot = %#v", unfiltered.Snapshot())
	}
}

func TestRestoreAppliesSuccessAndFailureHistory(t *testing.T) {
	root := t.TempDir()
	path := filepath.Join(root, "credential-observations.jsonl")
	now := time.Date(2026, 9, 2, 0, 0, 0, 0, time.UTC)
	times := []time.Time{now, now.Add(time.Minute), now.Add(2 * time.Minute)}
	index := 0
	recorder := NewAtPath(path, Options{
		ValidateLabels: true,
		Now: func() time.Time {
			value := times[index]
			index++
			return value
		},
	})
	if err := recorder.Record("api-gateway", "kis:prod", "token", "success"); err != nil {
		t.Fatal(err)
	}
	if err := recorder.Record("api-gateway", "kis:prod", "business", "broker_failure"); err != nil {
		t.Fatal(err)
	}
	if err := recorder.Record("api-gateway", "kiwoom:prod", "token", "success"); err != nil {
		t.Fatal(err)
	}

	// Append junk and an invalid-label event; restore must skip both.
	file, err := os.OpenFile(path, os.O_APPEND|os.O_WRONLY, 0o640)
	if err != nil {
		t.Fatal(err)
	}
	if _, err := file.WriteString("not json\n{\"timestamp\":\"t\",\"owner\":\"BAD OWNER\",\"logical_credential\":\"kis:prod\",\"operation_class\":\"token\",\"success_failure_class\":\"success\"}\n"); err != nil {
		t.Fatal(err)
	}
	_ = file.Close()

	restarted := NewAtPath(path, Options{ValidateLabels: true})
	status, ok := restarted.StatusFor("api-gateway", "kis:prod")
	if !ok {
		t.Fatal("kis:prod missing after restore")
	}
	if status.LastOperationClass != "business" || status.LastResultClass != "broker_failure" ||
		status.LastSuccessAt != times[0].Format(time.RFC3339Nano) ||
		status.LastFailureAt != times[1].Format(time.RFC3339Nano) ||
		status.LastObservedAt != times[1].Format(time.RFC3339Nano) {
		t.Fatalf("restored status = %+v", status)
	}
	if len(restarted.Snapshot()) != 2 {
		t.Fatalf("snapshot = %#v", restarted.Snapshot())
	}
}

func TestSnapshotReturnsCopy(t *testing.T) {
	root := t.TempDir()
	path := filepath.Join(root, "credential-observations.jsonl")
	recorder := NewAtPath(path, Options{ValidateLabels: true, Now: fixedTime})
	if err := recorder.Record("api-gateway", "kis:prod", "business", "success"); err != nil {
		t.Fatal(err)
	}
	snapshot := recorder.Snapshot()
	snapshot[0].Owner = "mutated"
	again, ok := recorder.StatusFor("api-gateway", "kis:prod")
	if !ok || again.Owner != "api-gateway" {
		t.Fatalf("snapshot mutation affected recorder: %+v", again)
	}
}

func TestDefaultNowProducesTimestamp(t *testing.T) {
	root := t.TempDir()
	path := filepath.Join(root, "credential-observations.jsonl")
	recorder := NewAtPath(path, Options{ValidateLabels: true})
	before := time.Now().UTC().Add(-time.Second)
	if err := recorder.Record("api-gateway", "kis:prod", "business", "success"); err != nil {
		t.Fatal(err)
	}
	status, ok := recorder.StatusFor("api-gateway", "kis:prod")
	if !ok {
		t.Fatal("missing status")
	}
	parsed, err := time.Parse(time.RFC3339Nano, status.LastObservedAt)
	if err != nil {
		t.Fatalf("timestamp %q: %v", status.LastObservedAt, err)
	}
	if parsed.Before(before) || parsed.After(time.Now().UTC().Add(time.Second)) {
		t.Fatalf("timestamp %v outside expected window", parsed)
	}
}

func TestRecorderConcurrentRecordAndRead(t *testing.T) {
	root := t.TempDir()
	path := filepath.Join(root, "audit", "credential-observations.jsonl")
	recorder := NewAtPath(path, Options{ValidateLabels: true})
	const writers = 8
	const perWriter = 25
	var wg sync.WaitGroup
	for w := 0; w < writers; w++ {
		w := w
		wg.Add(1)
		go func() {
			defer wg.Done()
			owner := fmt.Sprintf("owner-%d", w)
			for i := 0; i < perWriter; i++ {
				result := "success"
				if i%2 == 1 {
					result = "broker_failure"
				}
				if err := recorder.Record(owner, "cred:prod", "business", result); err != nil {
					t.Errorf("Record: %v", err)
					return
				}
				_ = recorder.Snapshot()
				_, _ = recorder.StatusFor(owner, "cred:prod")
			}
		}()
	}
	wg.Wait()
	snapshot := recorder.Snapshot()
	if len(snapshot) != writers {
		t.Fatalf("snapshot len = %d, want %d", len(snapshot), writers)
	}
	for _, status := range snapshot {
		if status.LastObservedAt == "" || status.LastResultClass == "" {
			t.Fatalf("incomplete status: %+v", status)
		}
	}
	file, err := os.Open(path)
	if err != nil {
		t.Fatal(err)
	}
	defer file.Close()
	scanner := bufio.NewScanner(file)
	lines := 0
	for scanner.Scan() {
		var event Event
		if err := json.Unmarshal(scanner.Bytes(), &event); err != nil {
			t.Fatalf("line %d invalid JSON: %v", lines+1, err)
		}
		lines++
	}
	if lines != writers*perWriter {
		t.Fatalf("durable lines = %d, want %d", lines, writers*perWriter)
	}
}

func TestRecordReturnsOpenFileErrors(t *testing.T) {
	root := t.TempDir()
	// The ledger path is a directory: OpenFile fails and the error is returned.
	path := filepath.Join(root, "ledger")
	if err := os.MkdirAll(path, 0o750); err != nil {
		t.Fatal(err)
	}
	recorder := NewAtPath(path, Options{ValidateLabels: true})
	if err := recorder.Record("api-gateway", "kis:prod", "business", "success"); err == nil {
		t.Fatal("Record with directory ledger path succeeded")
	}
}
