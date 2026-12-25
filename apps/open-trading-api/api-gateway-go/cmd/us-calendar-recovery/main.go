//go:build us_calendar_recovery

// A finite maintenance command; never imports the gateway main, loads .env,
// starts collectors, or adds a service/API. Root must separately approve staging
// and execution in the existing gateway container after independent review.
package main

import (
	"bytes"
	"context"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"errors"
	"flag"
	"io"
	"net/http"
	"net/url"
	"os"
	"os/signal"
	"path/filepath"
	"strings"
	"syscall"
	"time"

	"github.com/fentanest/mytradingdesk/pkg/svckit/fsutil"
	"github.com/fentanest/mytradingdesk/pkg/svckit/hashutil"
	"github.com/fentanest/mytradingdesk/pkg/svckit/jsonx"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/handlers"
	lsbroker "github.com/koreainvestment/open-trading-api/api-gateway-go/ls"
)

// Set to the four-source-file manifest digest when building the reviewed tool.
// It is deliberately separate from the running service's IMAGE_REVISION.
var toolSourceSHA string

func hashBytes(b []byte) string { return hashutil.SHA256Hex(b) }
func hashFile(p string) (string, error) {
	f, e := os.Open(p)
	if e != nil {
		return "", e
	}
	defer f.Close()
	h := sha256.New()
	if _, e = io.Copy(h, f); e != nil {
		return "", e
	}
	return hex.EncodeToString(h.Sum(nil)), nil
}

func loadApproval(path, digest string, mutating bool) (handlers.USRecoveryApproval, error) {
	var a handlers.USRecoveryApproval
	info, err := os.Lstat(path)
	if err != nil {
		return a, errors.New("approval file unavailable")
	}
	if !info.Mode().IsRegular() || info.Size() > 4<<20 {
		return a, errors.New("invalid approval file")
	}
	if mutating {
		st, ok := info.Sys().(*syscall.Stat_t)
		if !ok || st.Uid != 0 || info.Mode().Perm()&0022 != 0 || os.Geteuid() != 0 {
			return a, errors.New("execution requires a Root-owned, non-group/world-writable approval file and Root invocation")
		}
	}
	raw, err := os.ReadFile(path)
	if err != nil || hashBytes(raw) != digest {
		return a, errors.New("approval SHA mismatch")
	}
	if err := jsonx.DecodeStrict(raw, &a); err != nil {
		if errors.Is(err, jsonx.ErrTrailingData) {
			return a, errors.New("approval trailing data")
		}
		return a, errors.New("approval schema invalid")
	}
	return a, handlers.ValidateUSRecoveryApproval(a, digest)
}

func checkRuntime(a handlers.USRecoveryApproval) error {
	if toolSourceSHA == "" || a.ToolSourceSHA != toolSourceSHA {
		return errors.New("tool source digest mismatch/unset")
	}
	exe, err := os.Executable()
	if err != nil {
		return errors.New("tool executable unavailable")
	}
	got, err := hashFile(exe)
	if err != nil || got != a.BinarySHA {
		return errors.New("executing binary SHA mismatch")
	}
	host, err := os.Hostname()
	if err != nil || host != a.Runtime.Hostname || os.Getenv("IMAGE_REVISION") != a.Runtime.Revision {
		return errors.New("runtime container/revision mismatch")
	}
	// Root supplies the image's gateway binary hash in the approved packet; the
	// process actually running as PID1 must match the installed gateway binary.
	for _, path := range []string{"/proc/1/exe", "/app/api-gateway"} {
		got, err := hashFile(path)
		if err != nil || got != a.Runtime.GatewaySHA {
			return errors.New("native gateway process/image binary mismatch")
		}
	}
	if a.DataRoot != "/app/data" {
		return errors.New("only existing gateway data root is executable")
	}
	if strings.TrimRight(strings.TrimSpace(os.Getenv("LS_COORDINATOR_URL")), "/") != a.Runtime.CoordinatorURL {
		return errors.New("coordinator endpoint identity mismatch")
	}
	u, err := url.Parse(a.Runtime.CoordinatorURL)
	if err != nil || u.Scheme != "http" && u.Scheme != "https" || u.Host == "" || u.User != nil || u.RawQuery != "" || u.Fragment != "" || u.Path != "" {
		return errors.New("invalid coordinator base URL")
	}
	return nil
}

type traceTransport struct {
	base         http.RoundTripper
	approval     handlers.USRecoveryApproval
	digest, date string
	check        func() error
	now          func() time.Time
	requestID    string
	bodySHA      string
}

func (t *traceTransport) record(event map[string]any) error {
	event["date"] = t.date
	event["at"] = t.now().UTC().Format(time.RFC3339Nano)
	event["request_id"] = t.requestID
	path := filepath.Join(t.approval.DataRoot, "shared", "market-calendar", "recovery", t.approval.RunID, "coordinator-trace.jsonl")
	f, err := os.OpenFile(path, os.O_CREATE|os.O_WRONLY|os.O_APPEND|syscall.O_NOFOLLOW, 0600)
	if err != nil {
		return errors.New("transport receipt unavailable")
	}
	defer f.Close()
	raw, _ := json.Marshal(event)
	if _, err = f.Write(append(raw, '\n')); err != nil {
		return errors.New("transport receipt write failed")
	}
	if f.Sync() != nil {
		return errors.New("transport receipt sync failed")
	}
	if _, err := os.Stat(filepath.Dir(path)); err != nil {
		return errors.New("transport receipt directory unavailable")
	}
	if fsutil.SyncDir(filepath.Dir(path)) != nil {
		return errors.New("transport receipt directory sync failed")
	}
	return nil
}
func (t *traceTransport) RoundTrip(req *http.Request) (*http.Response, error) {
	if err := t.check(); err != nil {
		return nil, err
	}
	now := t.now()
	if now.Before(t.approval.NotBefore) || !now.Before(t.approval.ExpiresAt) || req.Context().Err() != nil {
		return nil, errors.New("coordinator POST outside approved window")
	}
	if req.Method != http.MethodPost || req.URL.String() != t.approval.Runtime.CoordinatorURL+"/v2/execute" {
		return nil, errors.New("non-coordinator request blocked")
	}
	body, err := io.ReadAll(io.LimitReader(req.Body, 16<<10))
	if err != nil || len(body) >= 16<<10 {
		return nil, errors.New("invalid coordinator request")
	}
	req.Body = io.NopCloser(bytes.NewReader(body))
	var wire struct {
		RequestID string                    `json:"request_id"`
		Caller    string                    `json:"caller"`
		TR        string                    `json:"tr"`
		Profile   string                    `json:"profile"`
		Lane      string                    `json:"lane"`
		Body      map[string]map[string]any `json:"body"`
	}
	if json.Unmarshal(body, &wire) != nil {
		return nil, errors.New("invalid coordinator request encoding")
	}
	in := wire.Body["g3204InBlock"]
	if wire.RequestID == "" || wire.Caller != "api-gateway" || wire.TR != "g3204" || wire.Profile != "prod" || wire.Lane != "interactive-market-data" || in["sdate"] != t.date || in["edate"] != t.date || in["qrycnt"] != float64(500) || req.Header.Get("X-LS-Signature") == "" {
		return nil, errors.New("coordinator query scope mismatch")
	}
	// Claim precedes every physical transport entry, including unchanged client retries.
	claimPath := filepath.Join(t.approval.DataRoot, "shared", "market-calendar", "provider-cache", "ls-us", "attempts", t.date, "07.claim.json")
	raw, err := os.ReadFile(claimPath)
	if err != nil {
		return nil, errors.New("durable07 claim missing")
	}
	var claim struct {
		Date, Provider, Reason, Round string
		Attempt                       int
	}
	if json.Unmarshal(raw, &claim) != nil || claim.Date != t.date || claim.Provider != "ls-us" || claim.Attempt != 7 || claim.Reason != "explicit-recovery:"+t.digest || claim.Round != t.approval.RunID {
		return nil, errors.New("durable07 claim binding mismatch")
	}
	sum := hashBytes(body)
	if t.requestID != "" && (t.requestID != wire.RequestID || t.bodySHA != sum) {
		return nil, errors.New("second logical request blocked")
	}
	t.requestID = wire.RequestID
	t.bodySHA = sum
	if err := t.record(map[string]any{"phase": "coordinator_post_intent", "body_sha256": sum}); err != nil {
		return nil, err
	}
	// Last check after fsync; identity/expiry failures must not reach transport.
	if err := t.check(); err != nil {
		return nil, err
	}
	if !t.now().Before(t.approval.ExpiresAt) || req.Context().Err() != nil {
		return nil, errors.New("expired before coordinator send")
	}
	response, err := t.base.RoundTrip(req)
	if err != nil {
		_ = t.record(map[string]any{"phase": "transport_unknown", "physical_http": "unknown"})
		return nil, errors.New("coordinator transport outcome unknown")
	}
	payload, readErr := io.ReadAll(io.LimitReader(response.Body, maxCoordinatorResponseBytes+1))
	_ = response.Body.Close()
	if readErr == nil && len(payload) > maxCoordinatorResponseBytes {
		readErr = errors.New("coordinator response too large")
	}
	response.Body = io.NopCloser(bytes.NewReader(payload))
	if readErr != nil {
		_ = t.record(map[string]any{"phase": "response_unknown", "physical_http": "unknown"})
		return nil, errors.New("coordinator response outcome unknown")
	}
	var v struct {
		RequestID      string `json:"request_id"`
		TR             string `json:"tr"`
		Attempts       int    `json:"attempts"`
		Status         int    `json:"status"`
		OutcomeUnknown bool   `json:"outcome_unknown"`
	}
	decoded := json.Unmarshal(payload, &v) == nil && v.RequestID == t.requestID && v.TR == "g3204"
	event := map[string]any{"phase": "coordinator_response", "http_status": response.StatusCode, "correlated": decoded, "physical_http": "requires native coordinator ledger correlation"}
	if decoded {
		event["reported_attempts"] = v.Attempts
		event["broker_status"] = v.Status
		event["outcome_unknown"] = v.OutcomeUnknown
	}
	if err := t.record(event); err != nil {
		return nil, err
	}
	return response, nil
}

func run(ctx context.Context, args []string, out io.Writer) int {
	flags := flag.NewFlagSet("us-calendar-recovery", flag.ContinueOnError)
	flags.SetOutput(out)
	mode := flags.String("mode", "dry-run", "dry-run (default), execute, resume (no send), verify (native Go only)")
	file := flags.String("approval", "", "Root-controlled approval packet (no secrets)")
	digest := flags.String("approval-sha256", "", "exact approved packet SHA-256")
	version := flags.Bool("version", false, "print tool source binding, no data/client access")
	if err := flags.Parse(args); err != nil {
		if errors.Is(err, flag.ErrHelp) {
			return 0
		}
		return 2
	}
	if flags.NArg() != 0 {
		return 2
	}
	if *version {
		_ = json.NewEncoder(out).Encode(map[string]string{"base_revision": handlers.USRecoveryBase, "tool_source_sha256": toolSourceSHA})
		return 0
	}
	if *file == "" {
		_ = json.NewEncoder(out).Encode(map[string]string{"mode": "dry-run", "status": "no approval supplied; no client, send or operating writes"})
		if *mode != "dry-run" {
			return 2
		}
		return 0
	}
	a, err := loadApproval(*file, *digest, *mode == "execute" || *mode == "resume")
	if err != nil {
		_ = json.NewEncoder(out).Encode(map[string]string{"status": "blocked", "error": err.Error()})
		return 2
	}
	original := http.DefaultTransport
	defer func() { http.DefaultTransport = original }()
	hooks := handlers.USRecoveryHooks{CheckRuntime: func() error { return checkRuntime(a) }, NewClient: func(date string, deadline time.Time) (*lsbroker.Client, error) {
		http.DefaultTransport = &traceTransport{base: original, approval: a, digest: *digest, date: date, check: func() error { return checkRuntime(a) }, now: time.Now}
		return lsbroker.NewClient(nil), nil // Existing gateway signing environment only; no config.Load/.env/account.
	}}
	result, err := handlers.RunUSCalendarRecovery(ctx, a, *digest, *mode, hooks)
	// Never print provider errors or raw bodies. Library operational errors are
	// bounded descriptions; filesystem path errors contain no response payloads.
	status := "completed_offline_or_evidence_only"
	if err != nil {
		status = "stopped"
	}
	_ = json.NewEncoder(out).Encode(struct {
		Status string                    `json:"status"`
		Result handlers.USRecoveryResult `json:"result"`
		Error  string                    `json:"error,omitempty"`
	}{status, result, func() string {
		if err != nil {
			return err.Error()
		}
		return ""
	}()})
	if err != nil {
		return 1
	}
	return 0
}
func main() {
	ctx, cancel := signal.NotifyContext(context.Background(), os.Interrupt, syscall.SIGTERM)
	defer cancel()
	os.Exit(run(ctx, os.Args[1:], os.Stdout))
}

const maxCoordinatorResponseBytes = 16 << 20
