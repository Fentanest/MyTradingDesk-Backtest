package handlers

import (
	"bufio"
	"encoding/json"
	"fmt"
	"io"
	"net/http/httptest"
	"os"
	"path/filepath"
	"strings"
	"sync"
	"testing"
	"time"

	"github.com/gofiber/fiber/v2"
)

func readRetiredRows(t *testing.T, path string) []retiredRow {
	t.Helper()
	f, err := os.Open(path)
	if err != nil {
		t.Fatal(err)
	}
	defer f.Close()
	var rows []retiredRow
	s := bufio.NewScanner(f)
	for s.Scan() {
		var row retiredRow
		if err := json.Unmarshal(s.Bytes(), &row); err != nil {
			t.Fatal(err)
		}
		rows = append(rows, row)
	}
	if err := s.Err(); err != nil {
		t.Fatal(err)
	}
	return rows
}

func TestRetiredJournalLifecycleAndCurrentBoot(t *testing.T) {
	root := t.TempDir()
	r := NewRetiredRoutes("observe", root)
	if r.Mode() != "observe" {
		t.Fatal(r.Status())
	}
	app := fiber.New()
	app.Use(StandardizeHTTPErrors)
	app.All("/api/elw/*", r.Handler("elw"))
	for _, method := range []string{"GET", "OPTIONS"} {
		res, err := app.Test(httptest.NewRequest(method, "/api/elw/secret?token=private", nil), -1)
		if err != nil {
			t.Fatal(err)
		}
		body, _ := io.ReadAll(res.Body)
		_ = res.Body.Close()
		if res.StatusCode != 410 || !strings.Contains(string(body), `"details":null`) {
			t.Fatalf("%s: %d %s", method, res.StatusCode, body)
		}
	}
	r.Heartbeat()
	if r.Status().Groups["elw"].Calls != 2 || r.inflight.Load() != 0 {
		t.Fatal(r.Status())
	}
	status := collectSystemStatus(&Deps{DataRoot: root, RetiredRoutes: r}, true, time.Now().UTC())
	encoded, err := json.Marshal(status)
	if err != nil {
		t.Fatal(err)
	}
	if status["schema_version"] != 1 || !strings.Contains(string(encoded), `"gateway":{"retired_routes":{"mode":"observe"`) {
		t.Fatalf("status projection=%s", encoded)
	}
	r.Close()
	path := filepath.Join(root, "retired-routes", "observations.jsonl")
	rows := readRetiredRows(t, path)
	if len(rows) != 5 || rows[0].Kind != "start" || rows[1].Kind != "call" || rows[2].Kind != "call" || rows[3].Kind != "hb" || rows[4].Kind != "stop" {
		t.Fatalf("rows=%+v", rows)
	}
	if rows[3].CallsTotal != 2 || rows[3].Inflight != 0 || rows[3].WriteErrorActive || rows[1].Template != "/api/elw/*" || strings.Contains(rows[1].T, "private") {
		t.Fatalf("journal contract=%+v", rows)
	}
	for _, row := range rows {
		if row.BootSeq != 1 {
			t.Fatalf("boot sequence=%+v", row)
		}
	}
	r2 := NewRetiredRoutes("observe", root)
	previous := r2.Status().Groups["elw"]
	if r2.Status().BootSeq != 2 || previous.Calls != 0 || previous.Keys != 0 || previous.LastCallAt != "" || previous.PreviousBootsCalls != 2 || previous.PreviousBootsKeys != 2 || previous.PreviousBootsLastCallAt != rows[2].T {
		t.Fatal(r2.Status())
	}
	if r2.calls != 0 {
		t.Fatalf("new boot calls_total includes previous calls: %d", r2.calls)
	}
	r2.Heartbeat()
	r2.Close()
	rows = readRetiredRows(t, path)
	if len(rows) != 8 || rows[5].Kind != "start" || rows[5].BootSeq != 2 || rows[6].Kind != "hb" || rows[6].CallsTotal != 0 {
		t.Fatalf("append-only boot rows=%+v", rows)
	}
	state, err := os.ReadFile(filepath.Join(root, "retired-routes", "state.json"))
	if err != nil {
		t.Fatal(err)
	}
	var current retiredState
	if err := json.Unmarshal(state, &current); err != nil || current.BootSeq != 2 {
		t.Fatalf("state=%s err=%v", state, err)
	}
}

func TestRetiredStartupFailureFallsBackAndKeyLimit(t *testing.T) {
	root := t.TempDir()
	if err := os.WriteFile(filepath.Join(root, "retired-routes"), []byte("blocked"), 0o600); err != nil {
		t.Fatal(err)
	}
	r := NewRetiredRoutes("observe", root)
	if r.Mode() != "register" || !r.Status().ObserveDegraded {
		t.Fatal(r.Status())
	}
	r.Close()
	observeRoot := t.TempDir()
	other := NewRetiredRoutes("observe", observeRoot)
	defer other.Close()
	app := fiber.New()
	for i := 0; i < 70; i++ {
		path := fmt.Sprintf("/api/elw/k%d", i)
		app.Get(path, other.Handler("elw"))
	}
	for i := 0; i < 70; i++ {
		res, err := app.Test(httptest.NewRequest("GET", fmt.Sprintf("/api/elw/k%d", i), nil), -1)
		if err != nil {
			t.Fatal(err)
		}
		_ = res.Body.Close()
	}
	status := other.Status().Groups["elw"]
	if status.Keys != 65 || status.Calls != 70 || other.groups["elw"].Other != 6 {
		t.Fatal(status)
	}
	other.Close()
	restarted := NewRetiredRoutes("observe", observeRoot)
	defer restarted.Close()
	previous := restarted.Status().Groups["elw"]
	if previous.Calls != 0 || previous.Keys != 0 || previous.PreviousBootsCalls != 70 || previous.PreviousBootsKeys != 65 || restarted.previousGroups["elw"].Other != 6 {
		t.Fatalf("restored key cap=%+v other=%d", previous, restarted.previousGroups["elw"].Other)
	}
}

func TestRetiredWriteErrorRecoveryAndInflight(t *testing.T) {
	root := t.TempDir()
	r := NewRetiredRoutes("observe", root)
	defer r.Close()
	app := fiber.New()
	app.Use(StandardizeHTTPErrors)
	app.All("/api/elw/*", r.Handler("elw"))
	r.mu.Lock()
	var wait sync.WaitGroup
	wait.Add(1)
	go func() {
		defer wait.Done()
		res, err := app.Test(httptest.NewRequest("GET", "/api/elw/x", nil), -1)
		if err == nil {
			_ = res.Body.Close()
		}
	}()
	deadline := time.Now().Add(time.Second)
	for r.inflight.Load() == 0 && time.Now().Before(deadline) {
		time.Sleep(time.Millisecond)
	}
	if r.inflight.Load() != 1 {
		t.Fatal("request not counted before append lock")
	}
	r.mu.Unlock()
	wait.Wait()
	if r.inflight.Load() != 0 {
		t.Fatal("request still in flight")
	}
	r.mu.Lock()
	_ = r.file.Close()
	r.mu.Unlock()
	res, err := app.Test(httptest.NewRequest("GET", "/api/elw/y", nil), -1)
	if err != nil {
		t.Fatal(err)
	}
	_ = res.Body.Close()
	if !r.Status().DurableWriteError {
		t.Fatal("write failure omitted from status")
	}
	r.mu.Lock()
	f, err := os.OpenFile(filepath.Join(root, "retired-routes", "observations.jsonl"), os.O_APPEND|os.O_WRONLY, 0o640)
	if err != nil {
		r.mu.Unlock()
		t.Fatal(err)
	}
	r.file = f
	r.mu.Unlock()
	r.Heartbeat()
	r.Close()
	rows := readRetiredRows(t, filepath.Join(root, "retired-routes", "observations.jsonl"))
	found := false
	for _, row := range rows {
		if row.Kind == "write_error" {
			found = true
			if row.Since == "" || row.Until == "" || row.LostCalls != 1 {
				t.Fatalf("bad error interval %+v", row)
			}
		}
	}
	if !found {
		t.Fatalf("write_error row absent: %+v", rows)
	}
}
