//go:build us_calendar_recovery

package main

import (
	"bytes"
	"context"
	"encoding/json"
	"errors"
	"io"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"strings"
	"testing"
	"time"

	"github.com/koreainvestment/open-trading-api/api-gateway-go/handlers"
	lsbroker "github.com/koreainvestment/open-trading-api/api-gateway-go/ls"
)

type roundTripFunc func(*http.Request) (*http.Response, error)

func (f roundTripFunc) RoundTrip(r *http.Request) (*http.Response, error) { return f(r) }
func commandApproval(t *testing.T) handlers.USRecoveryApproval {
	t.Helper()
	now := time.Date(2026, 10, 14, 21, 0, 0, 0, time.UTC)
	hash := strings.Repeat("a", 64)
	a := handlers.USRecoveryApproval{SchemaVersion: 1, RunID: "trace-fixture", BaseRevision: handlers.USRecoveryBase, ToolSourceSHA: hash, BinarySHA: hash, Runtime: handlers.USRecoveryRuntime{Revision: handlers.USRecoveryBase, Hostname: "fixture", GatewaySHA: hash, CoordinatorURL: "http://fixture.invalid"}, DataRoot: t.TempDir(), NotBefore: now.Add(-time.Minute), ExpiresAt: now.Add(time.Hour), SettledDate: "20261013"}
	for _, date := range []string{"20261005", "20261006", "20261007", "20261008", "20261009", "20261012", "20261013"} {
		d := handlers.USRecoveryDate{Date: date, ExpectedUsed: 6, PointerSHA: hash, MarkerSHA: hash, HistorySHA: map[string]string{}}
		for _, n := range []string{"01", "02", "03", "04", "05", "06"} {
			d.HistorySHA[n+".json"] = hash
			if n != "01" {
				d.HistorySHA[n+".claim.json"] = hash
			}
		}
		a.Dates = append(a.Dates, d)
	}
	return a
}
func traceFixture(t *testing.T) (*traceTransport, *time.Time) {
	t.Helper()
	a := commandApproval(t)
	now := a.NotBefore.Add(time.Minute)
	tr := &traceTransport{approval: a, digest: strings.Repeat("d", 64), date: "20261005", now: func() time.Time { return now }, check: func() error { return nil }}
	dir := filepath.Join(a.DataRoot, "shared", "market-calendar", "provider-cache", "ls-us", "attempts", tr.date)
	if err := os.MkdirAll(dir, 0700); err != nil {
		t.Fatal(err)
	}
	raw, _ := json.Marshal(map[string]any{"date": tr.date, "provider": "ls-us", "attempt": 7, "reason": "explicit-recovery:" + tr.digest, "round": a.RunID, "claimed_at": now.Format(time.RFC3339Nano)})
	if err := os.WriteFile(filepath.Join(dir, "07.claim.json"), raw, 0600); err != nil {
		t.Fatal(err)
	}
	if err := os.MkdirAll(filepath.Join(a.DataRoot, "shared", "market-calendar", "recovery", a.RunID), 0700); err != nil {
		t.Fatal(err)
	}
	return tr, &now
}
func traceRequest(t *testing.T, tr *traceTransport, id string) *http.Request {
	t.Helper()
	body, _ := json.Marshal(map[string]any{"request_id": id, "caller": "api-gateway", "tr": "g3204", "profile": "prod", "lane": "interactive-market-data", "body": map[string]any{"g3204InBlock": map[string]any{"sdate": tr.date, "edate": tr.date, "qrycnt": 500}}})
	req, _ := http.NewRequest(http.MethodPost, tr.approval.Runtime.CoordinatorURL+"/v2/execute", bytes.NewReader(body))
	req.Header.Set("X-LS-Signature", "never-log-signature")
	return req
}

func TestUSRecoveryCommandDefaultAndApprovalBindings(t *testing.T) {
	t.Setenv("LS_COORDINATOR_AUTH_SECRET_FILE", "/nonexistent/do-not-open-secret")
	t.Setenv("LS_COORDINATOR_URL", "http://should-never-send.invalid")
	old := http.DefaultTransport
	defer func() { http.DefaultTransport = old }()
	calls := 0
	http.DefaultTransport = roundTripFunc(func(*http.Request) (*http.Response, error) { calls++; return nil, errors.New("network forbidden") })
	var out bytes.Buffer
	if code := run(context.Background(), nil, &out); code != 0 || !strings.Contains(out.String(), "no client") || calls != 0 {
		t.Fatalf("default: %d %s", code, out.String())
	}
	a := commandApproval(t)
	raw, _ := json.Marshal(a)
	path := filepath.Join(t.TempDir(), "approval.json")
	if err := os.WriteFile(path, raw, 0600); err != nil {
		t.Fatal(err)
	}
	if _, err := loadApproval(path, strings.Repeat("f", 64), false); err == nil {
		t.Fatal("wrong approval SHA accepted")
	}
	loaded, err := loadApproval(path, hashBytes(raw), false)
	if err != nil {
		t.Fatal(err)
	}
	previous := toolSourceSHA
	defer func() { toolSourceSHA = previous }()
	toolSourceSHA = strings.Repeat("b", 64)
	if err := checkRuntime(loaded); err == nil {
		t.Fatal("wrong tool source binding accepted")
	}
	toolSourceSHA = loaded.ToolSourceSHA
	if err := checkRuntime(loaded); err == nil {
		t.Fatal("wrong executing binary SHA accepted")
	}
	if err := os.Chmod(path, 0666); err != nil {
		t.Fatal(err)
	}
	if _, err := loadApproval(path, hashBytes(raw), true); err == nil {
		t.Fatal("mutable approval execution accepted")
	}
	if calls != 0 {
		t.Fatal("guard contacted network")
	}
}

func TestUSRecoveryTraceRetainsExistingClientRetry(t *testing.T) {
	tr, now := traceFixture(t)
	calls := 0
	var ids []string
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		calls++
		var wire map[string]any
		_ = json.NewDecoder(r.Body).Decode(&wire)
		id := wire["request_id"].(string)
		ids = append(ids, id)
		if calls == 1 {
			w.WriteHeader(503)
			_, _ = io.WriteString(w, `{"temporary":"fixture"}`)
			return
		}
		_ = json.NewEncoder(w).Encode(map[string]any{"request_id": id, "tr": "g3204", "status": 200, "attempts": 2, "payload": json.RawMessage(`{"rsp_cd":"00000","g3204OutBlock":{"cts_date":"99999999"},"g3204OutBlock1":[]}`), "headers": map[string]string{"tr_cont": "N"}})
	}))
	defer server.Close()
	tr.approval.Runtime.CoordinatorURL = server.URL
	tr.approval.ExpiresAt = now.Add(time.Hour)
	secret := filepath.Join(t.TempDir(), "synthetic-signing-secret")
	if err := os.WriteFile(secret, []byte(strings.Repeat("x", 32)), 0600); err != nil {
		t.Fatal(err)
	}
	t.Setenv("LS_COORDINATOR_URL", server.URL)
	t.Setenv("LS_COORDINATOR_AUTH_SECRET_FILE", secret)
	old := http.DefaultTransport
	defer func() { http.DefaultTransport = old }()
	tr.base = old
	http.DefaultTransport = tr
	client := lsbroker.NewClient(nil)
	_, parsed, err := client.Call(context.Background(), "prod", "", "g3204", map[string]any{"g3204InBlock": map[string]any{"sdate": tr.date, "edate": tr.date, "qrycnt": 500}})
	if err != nil || parsed == nil || calls != 2 || ids[0] != ids[1] {
		t.Fatalf("existing retry changed: calls=%d ids=%v err=%v", calls, ids, err)
	}
	raw, err := os.ReadFile(filepath.Join(tr.approval.DataRoot, "shared", "market-calendar", "recovery", tr.approval.RunID, "coordinator-trace.jsonl"))
	if err != nil {
		t.Fatal(err)
	}
	text := string(raw)
	if strings.Count(text, "coordinator_post_intent") != 2 || !strings.Contains(text, `"reported_attempts":2`) {
		t.Fatal("retry receipt missing")
	}
	if strings.Contains(text, "X-LS-Signature") || strings.Contains(text, "g3204OutBlock") || strings.Contains(text, "never-log-signature") || strings.Contains(text, strings.Repeat("x", 32)) {
		t.Fatal("secret/raw body entered trace")
	}
}

func TestUSRecoveryTraceGuardsAndUnknown(t *testing.T) {
	tr, now := traceFixture(t)
	calls := 0
	tr.base = roundTripFunc(func(*http.Request) (*http.Response, error) {
		calls++
		return nil, errors.New("lost response with sensitive upstream detail")
	})
	tr.check = func() error { return errors.New("runtime changed") }
	if _, err := tr.RoundTrip(traceRequest(t, tr, "one")); err == nil || calls != 0 {
		t.Fatal("identity gate bypass")
	}
	tr.check = func() error { return nil }
	original := *now
	*now = tr.approval.ExpiresAt
	if _, err := tr.RoundTrip(traceRequest(t, tr, "one")); err == nil || calls != 0 {
		t.Fatal("expiry gate bypass")
	}
	*now = original
	if _, err := tr.RoundTrip(traceRequest(t, tr, "one")); err == nil || calls != 1 || strings.Contains(err.Error(), "sensitive") {
		t.Fatal("unknown outcome handling")
	}
	if _, err := tr.RoundTrip(traceRequest(t, tr, "different-logical-id")); err == nil || calls != 1 {
		t.Fatal("second logical request admitted")
	}
	raw, _ := os.ReadFile(filepath.Join(tr.approval.DataRoot, "shared", "market-calendar", "recovery", tr.approval.RunID, "coordinator-trace.jsonl"))
	if !bytes.Contains(raw, []byte(`"physical_http":"unknown"`)) {
		t.Fatal("unknown was not retained")
	}
	// An expired request after receipt fsync is still blocked at the send boundary.
	tr2, now2 := traceFixture(t)
	checks := 0
	tr2.base = tr.base
	tr2.check = func() error {
		checks++
		if checks == 2 {
			*now2 = tr2.approval.ExpiresAt
		}
		return nil
	}
	if _, err := tr2.RoundTrip(traceRequest(t, tr2, "two")); err == nil || calls != 1 {
		t.Fatal("expiry during receipt fsync crossed transport")
	}
}
