package orderguard

// Only the actual sender may create evidence. Raw bodies are mode 0600 under
// mode 0700 directories; the public review is a fixed metadata allowlist.
// Redacting arbitrary broker text with a blacklist was rejected: a response
// may repeat an account/password under an undocumented key. No raw text leaks
// into errors, regular audit ledgers or the public result.
// Recovery verifies the complete private wire/response evidence, not a claimed
// terminal status. HALT and final send commitment share one local lock; an
// already committed send is never relabelled as unsent by a later HALT.
import (
	"bytes"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"net/http"
	"os"
	"path/filepath"
	"strings"
	"sync"
	"time"
)

type EvidenceStore struct {
	mu     sync.Mutex
	sendMu sync.Mutex
	root   string
	boot   string
	clock  Clock
	halted bool
}
type EvidenceAttempt struct {
	store     *EvidenceStore
	command   Command
	directory string
	started   bool
	deadline  time.Duration
}
type Result struct {
	Raw         []byte `json:"-"`
	ID          string `json:"request_id"`
	Sent        bool   `json:"sent"`
	Outcome     string `json:"outcome"`
	Status      int    `json:"http_status"`
	RequestSHA  string `json:"request_sha256"`
	ResponseSHA string `json:"response_sha256"`
	SentAt      string `json:"sent_at"`
	CompletedAt string `json:"completed_at"`
}

// A failed RPC has no evidence that a physical send did or did not happen.
// Preserve that uncertainty as JSON null, rather than claiming sent=false.
func (r Result) MarshalJSON() ([]byte, error) {
	type plain Result
	if r.Outcome == "outcome_unknown" && r.SentAt == "" {
		raw, _ := json.Marshal(plain(r))
		var m map[string]any
		_ = json.Unmarshal(raw, &m)
		m["sent"] = nil
		return json.Marshal(m)
	}
	return json.Marshal(plain(r))
}

func NewEvidenceStore(root string, clock Clock) (*EvidenceStore, error) {
	boot, e := ID()
	if e != nil {
		return nil, e
	}
	if clock == nil {
		clock = NewClock()
	}
	s := &EvidenceStore{root: root, boot: boot, clock: clock}
	if e = privateDir(root); e != nil {
		return nil, e
	}
	entries, e := os.ReadDir(root)
	if e != nil {
		return nil, e
	}
	for _, entry := range entries {
		if entry.Name() == "HALTED" {
			s.halted = true
		}
		if !entry.IsDir() {
			if entry.Name() != "HALTED" {
				s.halted = true
			}
			continue
		}
		dir := filepath.Join(root, entry.Name())
		// Preparation alone cannot send or restore a grant. Any transmission
		// artifact, including an orphan result, requires the complete proof.
		for _, name := range []string{"attempt.json", "result.json", "response.private.bin"} {
			if _, err := os.Lstat(filepath.Join(dir, name)); !os.IsNotExist(err) {
				if !completeEvidence(dir) {
					s.halted = true
				}
				break
			}
		}
	}
	return s, nil
}

type attemptMarker struct {
	ID         string    `json:"request_id"`
	Digest     string    `json:"digest"`
	IssuerBoot string    `json:"issuer_boot"`
	EgressBoot string    `json:"egress_boot"`
	AttemptAt  time.Time `json:"attempt_at"`
}

// Read only bounded regular owner-private files. Comparing the opened inode
// with lstat rejects a symlink/replacement between inspection and open.
func privateRead(path string, limit int64) ([]byte, error) {
	before, err := os.Lstat(path)
	if err != nil || !before.Mode().IsRegular() || before.Mode().Perm() != 0600 || before.Size() > limit {
		return nil, errors.New("n18_evidence_invalid")
	}
	f, err := os.Open(path)
	if err != nil {
		return nil, err
	}
	defer f.Close()
	after, err := f.Stat()
	if err != nil || !os.SameFile(before, after) || after.Mode().Perm() != 0600 {
		return nil, errors.New("n18_evidence_invalid")
	}
	raw, err := io.ReadAll(io.LimitReader(f, limit+1))
	if err != nil || int64(len(raw)) > limit {
		return nil, errors.New("n18_evidence_invalid")
	}
	return raw, nil
}
func completeEvidence(dir string) bool {
	info, err := os.Lstat(dir)
	if err != nil || !info.IsDir() || info.Mode().Perm() != 0700 {
		return false
	}
	files := make(map[string][]byte)
	for _, name := range []string{"command.private.json", "request.private.json", "binding.private.json", "attempt.json", "response.private.bin", "result.json"} {
		limit := int64(MaxCommandBytes)
		if name == "response.private.bin" {
			limit = MaxResponseBytes
		}
		raw, err := privateRead(filepath.Join(dir, name), limit)
		if err != nil {
			return false
		}
		files[name] = raw
	}
	var c Command
	var marker attemptMarker
	var result Result
	if StrictDecode(files["command.private.json"], &c) != nil || StrictDecode(files["attempt.json"], &marker) != nil || StrictDecode(files["result.json"], &result) != nil {
		return false
	}
	sent, e1 := time.Parse(time.RFC3339Nano, result.SentAt)
	completed, e2 := time.Parse(time.RFC3339Nano, result.CompletedAt)
	if len(c.ID) != 64 || strings.Trim(c.ID, "0123456789abcdef") != "" || c.ID != filepath.Base(dir) || c.IssuerBoot == "" || c.EgressBoot == "" || c.PolicyRevision == "" ||
		marker.ID != c.ID || marker.Digest != c.Digest() || marker.IssuerBoot != c.IssuerBoot || marker.EgressBoot != c.EgressBoot ||
		marker.AttemptAt.IsZero() || e1 != nil || e2 != nil || sent.Before(marker.AttemptAt) || completed.Before(sent) || !sent.Before(c.ExpiresAt) || c.ExpiresAt.Sub(marker.AttemptAt) > 60*time.Second ||
		result.ID != c.ID || !result.Sent || result.Outcome != "observed" || result.Status < 100 || result.Status > 599 ||
		result.RequestSHA != c.BodyDigest || result.ResponseSHA != Digest(files["response.private.bin"]) {
		return false
	}
	return VerifyWire(c, files["request.private.json"], files["binding.private.json"]) == nil
}
func (s *EvidenceStore) Boot() string    { return s.boot }
func (s *EvidenceStore) Available() bool { s.mu.Lock(); defer s.mu.Unlock(); return !s.halted }
func privateDir(path string) error {
	if err := os.MkdirAll(path, 0700); err != nil {
		return errors.New("n18_evidence_unavailable")
	}
	info, e := os.Lstat(path)
	if e != nil || !info.IsDir() || info.Mode()&os.ModeSymlink != 0 || info.Mode().Perm() != 0700 {
		return errors.New("n18_evidence_permissions")
	}
	return syncDir(filepath.Dir(path))
}
func syncDir(path string) error {
	f, e := os.Open(path)
	if e != nil {
		return e
	}
	defer f.Close()
	return f.Sync()
}
func exclusiveFile(path string, raw []byte) error {
	f, e := os.OpenFile(path, os.O_WRONLY|os.O_CREATE|os.O_EXCL, 0600)
	if e != nil {
		return e
	}
	_, e = f.Write(raw)
	if e == nil {
		e = f.Sync()
	}
	ce := f.Close()
	if e == nil {
		e = ce
	}
	if e == nil {
		e = syncDir(filepath.Dir(path))
	}
	return e
}
func (s *EvidenceStore) halt() {
	s.mu.Lock()
	defer s.mu.Unlock()
	s.halted = true
	_ = exclusiveFile(filepath.Join(s.root, "HALTED"), []byte("response evidence incomplete; reconcile before further supervised orders\n"))
}

// A sender's mandatory journal may fail after raw evidence was captured. Keep
// that uncertainty durable too; the public result cannot remain observed.
func (a *EvidenceAttempt) MarkUnknown() { a.store.halt() }
func (s *EvidenceStore) Prepare(c Command, raw []byte, credentials []byte) (*EvidenceAttempt, error) {
	if len(credentials) > MaxCommandBytes {
		return nil, Invalid()
	}
	if e := VerifyWire(c, raw, credentials); e != nil {
		return nil, e
	}
	if c.EgressBoot != s.boot {
		return nil, errors.New("n18_egress_restarted")
	}
	s.mu.Lock()
	defer s.mu.Unlock()
	if s.halted {
		return nil, errors.New("n18_supervised_halted")
	}
	if len(c.ID) != 64 || strings.Trim(c.ID, "0123456789abcdef") != "" {
		return nil, Invalid()
	}
	ttl := c.ExpiresAt.Sub(s.clock.Wall())
	if ttl <= 0 || ttl > 60*time.Second {
		return nil, errors.New("n18_grant_expired")
	}
	directory := filepath.Join(s.root, c.ID)
	if e := os.Mkdir(directory, 0700); e != nil {
		return nil, errors.New("n18_evidence_already_claimed_or_unavailable")
	}
	command, _ := json.Marshal(c)
	if len(command) > MaxCommandBytes {
		return nil, Invalid()
	}
	for name, data := range map[string][]byte{"command.private.json": command, "request.private.json": raw, "binding.private.json": credentials} {
		if e := exclusiveFile(filepath.Join(directory, name), data); e != nil {
			return nil, errors.New("n18_evidence_prepare_failed")
		}
	}
	return &EvidenceAttempt{store: s, command: c, directory: directory, deadline: s.clock.Mono() + ttl}, nil
}
func (a *EvidenceAttempt) CheckDeadline() error {
	a.store.mu.Lock()
	defer a.store.mu.Unlock()
	return a.checkLocked()
}
func (a *EvidenceAttempt) checkLocked() error {
	return a.checkAtLocked(a.store.clock.Wall())
}
func (a *EvidenceAttempt) checkAtLocked(now time.Time) error {
	if a.store.halted {
		return errors.New("n18_supervised_halted")
	}
	if !now.Before(a.command.ExpiresAt) || a.store.clock.Mono() >= a.deadline {
		return errors.New("n18_grant_expired")
	}
	return nil
}
func (a *EvidenceAttempt) Start(consume func(Claim) error) error {
	if e := a.CheckDeadline(); e != nil {
		return e
	}
	// Marker remains unknown if the online consume/crash boundary fails. It is
	// deliberately never deleted and cannot be restored as an active grant.
	marker, _ := json.Marshal(map[string]any{"request_id": a.command.ID, "digest": a.command.Digest(), "issuer_boot": a.command.IssuerBoot, "egress_boot": a.command.EgressBoot, "attempt_at": a.store.clock.Wall().Format(time.RFC3339Nano)})
	if e := exclusiveFile(filepath.Join(a.directory, "attempt.json"), marker); e != nil {
		return errors.New("n18_attempt_marker_failed")
	}
	if e := consume(ClaimFor(a.command)); e != nil {
		a.store.halt()
		return e
	}
	if e := a.CheckDeadline(); e != nil {
		a.store.halt()
		return e
	}
	a.started = true
	return nil
}
func (a *EvidenceAttempt) Finish(status int, raw []byte, sentAt time.Time, transportErr error) (Result, error) {
	result := Result{ID: a.command.ID, Sent: a.started, Status: status, RequestSHA: a.command.BodyDigest, SentAt: sentAt.UTC().Format(time.RFC3339Nano), CompletedAt: a.store.clock.Wall().Format(time.RFC3339Nano), Outcome: "observed"}
	if !a.started {
		return result, errors.New("n18_attempt_not_started")
	}
	if transportErr != nil || len(raw) > MaxResponseBytes {
		result.Outcome = "outcome_unknown"
	}
	if len(raw) > MaxResponseBytes {
		a.store.halt()
		return result, errors.New("n18_response_evidence_limit")
	}
	result.ResponseSHA = Digest(raw)
	if e := exclusiveFile(filepath.Join(a.directory, "response.private.bin"), raw); e != nil {
		result.Outcome = "outcome_unknown"
		a.store.halt()
		return result, errors.New("n18_response_evidence_failed")
	}
	encoded, _ := json.Marshal(result)
	if e := exclusiveFile(filepath.Join(a.directory, "result.json"), encoded); e != nil {
		result.Outcome = "outcome_unknown"
		a.store.halt()
		return result, errors.New("n18_result_evidence_failed")
	}
	if transportErr != nil {
		a.store.halt()
	}
	return result, nil
}

// Send checks the fresh clock after all authorization/fsync work. Redirects
// are denied on a copied client, preserving query behavior on the caller's
// client. Response capture happens here, before provider projection.
func (a *EvidenceAttempt) Send(client *http.Client, req *http.Request, consume func(Claim) error) (Result, error) {
	// A failed preceding supervised send must finish its durable HALT before
	// the next claimed attempt proceeds. This lock never blocks MarkUnknown.
	a.store.sendMu.Lock()
	defer a.store.sendMu.Unlock()
	if req.GetBody == nil || req.Method != http.MethodPost || req.URL.Path != a.command.Path || req.URL.RawQuery != "" || req.URL.Fragment != "" {
		return Result{ID: a.command.ID, Outcome: "not_sent"}, Invalid()
	}
	if req.Body == nil {
		return Result{ID: a.command.ID, Outcome: "not_sent"}, Invalid()
	}
	requestRaw, err := io.ReadAll(io.LimitReader(req.Body, MaxCommandBytes+1))
	_ = req.Body.Close()
	if err != nil {
		return Result{ID: a.command.ID, Outcome: "not_sent"}, Invalid()
	}
	if err = VerifyWire(a.command, requestRaw, WireBinding(req)); err != nil {
		return Result{ID: a.command.ID, Outcome: "not_sent"}, err
	}
	// The online consume callback must not retain a mutable alias to the wire
	// we just verified. Clone special Host/URL/header fields and own the bytes
	// through the wait; trusting GetBody or a caller pointer was rejected.
	req = req.Clone(req.Context())
	req.Body = io.NopCloser(bytes.NewReader(requestRaw))
	req.GetBody = func() (io.ReadCloser, error) { return io.NopCloser(bytes.NewReader(requestRaw)), nil }
	copied := *client
	copied.CheckRedirect = func(*http.Request, []*http.Request) error { return http.ErrUseLastResponse }
	if e := a.Start(consume); e != nil {
		return Result{ID: a.command.ID, Outcome: "not_sent"}, e
	}
	// Linearization boundary with halt(): no callback or other wait occurs
	// after approval. A later HALT cannot retract an already committed send.
	a.store.mu.Lock()
	sentAt := a.store.clock.Wall()
	e := a.checkAtLocked(sentAt)
	a.store.mu.Unlock()
	if e != nil {
		a.store.halt()
		return Result{ID: a.command.ID, Outcome: "not_sent"}, e
	}
	response, e := copied.Do(req)
	status := 0
	var raw []byte
	if response != nil {
		status = response.StatusCode
		var readErr error
		raw, readErr = io.ReadAll(io.LimitReader(response.Body, MaxResponseBytes+1))
		_ = response.Body.Close()
		if readErr != nil {
			e = readErr
		}
	}
	result, saveErr := a.Finish(status, raw, sentAt, e)
	result.Raw = raw
	if saveErr != nil {
		return result, saveErr
	}
	if e != nil {
		return result, fmt.Errorf("n18_outcome_unknown")
	}
	return result, nil
}

// Includes the final URL, net/http's separate Host override, and every wire
// header, including LS password-derived auth and Toss account selection. Only
// its digest may cross a public boundary; Header["Host"] is not req.Host.
func WireBinding(req *http.Request) []byte {
	raw, _ := json.Marshal(struct {
		URL     string      `json:"url"`
		Host    string      `json:"host"`
		Headers http.Header `json:"headers"`
	}{req.URL.String(), req.Host, req.Header})
	return raw
}
