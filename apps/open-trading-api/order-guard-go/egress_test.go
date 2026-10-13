package orderguard

// Actual loopback transport proves that issuer/book/evidence guards compose.
// Gate-only nil assertions were rejected as proof of physical single sending.
// Repair regressions corrupt actual captured evidence and fence HALT at sender
// callbacks; hand-authored successful terminal JSON is not a recovery oracle.
import (
	"bytes"
	"context"
	"encoding/json"
	"io"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"strings"
	"sync"
	"sync/atomic"
	"testing"
	"time"
)

func preparedFixture(t *testing.T, base string) (*PreparedBook, *Issuer, Submission, *fixtureClock) {
	t.Helper()
	clock := &fixtureClock{wall: fixtureTime(t, "2026-09-14T07:00:00Z")}
	store, err := NewEvidenceStore(filepath.Join(t.TempDir(), "evidence"), clock)
	if err != nil {
		t.Fatal(err)
	}
	issuer, err := NewIssuer(fixturePolicy(t), clock)
	if err != nil {
		t.Fatal(err)
	}
	book := NewPreparedBook(store)
	body := []byte(`{"CSPAT00601InBlock1":{"AcntNo":"fixture-account","InptPwd":"fixture-secret","OrdQty":1}}`)
	req, _ := http.NewRequest("POST", base+"/stock/order", bytes.NewReader(body))
	req.Header.Set("tr_cd", "CSPAT00601")
	req.Header.Set("Authorization", "Bearer fixture-token")
	draft := Draft{Provider: "ls", Profile: "prod", Venue: "KRX", Phase: "after", Symbol: "005930", Side: "BUY", Operation: New, Quantity: 1, Price: 70000, OrderType: "00"}
	prepared, err := book.Prepare(draft.Command("fixture-account", "/stock/order", "CSPAT00601"), req)
	if err != nil {
		t.Fatal(err)
	}
	// Mutating the caller's body/header after prepare cannot change frozen wire.
	req.Body = io.NopCloser(bytes.NewBufferString(`{"altered":true}`))
	req.Header.Set("Authorization", "changed")
	command, err := issuer.Prepare(prepared.Command)
	if err != nil {
		t.Fatal(err)
	}
	if err = issuer.Arm(ClaimFor(command)); err != nil {
		t.Fatal(err)
	}
	return book, issuer, Submission{prepared.Handle, command}, clock
}
func TestN18PhysicalSingleSendAndRestrictedEvidence(t *testing.T) {
	var sends atomic.Int64
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		sends.Add(1)
		raw, _ := io.ReadAll(r.Body)
		if !bytes.Contains(raw, []byte("fixture-secret")) || r.Header.Get("Authorization") != "Bearer fixture-token" {
			t.Error("frozen wire changed")
		}
		w.Write([]byte(`{"arbitrary_secret_echo":"fixture-secret","ord_no":"123"}`))
	}))
	defer server.Close()
	book, issuer, submission, _ := preparedFixture(t, server.URL)
	var wg sync.WaitGroup
	var successes atomic.Int64
	for n := 0; n < 16; n++ {
		wg.Add(1)
		go func() {
			defer wg.Done()
			a, req, e := book.Claim(context.Background(), submission)
			if e != nil {
				return
			}
			result, e := a.Send(server.Client(), req, issuer.Consume)
			if e != nil {
				t.Error(e)
				return
			}
			public, _ := json.Marshal(result)
			if bytes.Contains(public, []byte("fixture-secret")) || bytes.Contains(public, []byte("arbitrary_secret_echo")) {
				t.Error("raw escaped")
			}
			successes.Add(1)
		}()
	}
	wg.Wait()
	if sends.Load() != 1 || successes.Load() != 1 {
		t.Fatalf("sends=%d success=%d", sends.Load(), successes.Load())
	}
	dir := filepath.Join(book.store.root, submission.Command.ID)
	for _, name := range []string{"command.private.json", "request.private.json", "binding.private.json", "attempt.json", "response.private.bin", "result.json"} {
		info, e := os.Stat(filepath.Join(dir, name))
		if e != nil || info.Mode().Perm() != 0600 {
			t.Fatalf("evidence %s: %v", name, e)
		}
	}
	restarted, e := NewEvidenceStore(book.store.root, nil)
	if e != nil || !restarted.Available() {
		t.Fatal("complete observation should survive")
	}
	fresh := NewPreparedBook(restarted)
	if _, _, e = fresh.Claim(context.Background(), submission); e == nil {
		t.Fatal("egress restart restored grant")
	}
	t.Log("16 concurrent submissions -> physical POST=1; request/response private evidence=6 files; replay/restart no send")
}

func TestN18GoRustWireDigestAndSignatureFixture(t *testing.T) {
	raw, e := os.ReadFile("../contracts/fixtures/n18-command.json")
	if e != nil {
		t.Fatal(e)
	}
	var fixture struct {
		Command   Command `json:"command"`
		Digest    string  `json:"command_digest"`
		Body      string  `json:"consume_body"`
		Signature string  `json:"consume_signature"`
	}
	if e = json.Unmarshal(raw, &fixture); e != nil {
		t.Fatal(e)
	}
	if fixture.Command.Digest() != fixture.Digest || !Verify(bytes.Repeat([]byte("k"), 64), "consume", []byte(fixture.Body), fixture.Signature) {
		t.Fatal("cross-language wire fixture drift")
	}
	body, _ := json.Marshal(ClaimFor(fixture.Command))
	if string(body) != fixture.Body {
		t.Fatal("claim wire field order drift")
	}
}
func TestN18PhysicalRedirectTokenAndThrottleNeverRetry(t *testing.T) {
	for _, status := range []int{307, 308, 401, 429} {
		t.Run(http.StatusText(status), func(t *testing.T) {
			var sends, hops atomic.Int64
			var server *httptest.Server
			server = httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
				if r.URL.Path == "/hop" {
					hops.Add(1)
				} else {
					sends.Add(1)
				}
				w.Header().Set("Location", server.URL+"/hop")
				w.WriteHeader(status)
				w.Write([]byte(`{"msg_cd":"EGW00201","return_code":8005}`))
			}))
			defer server.Close()
			book, issuer, s, _ := preparedFixture(t, server.URL)
			a, req, e := book.Claim(context.Background(), s)
			if e != nil {
				t.Fatal(e)
			}
			result, e := a.Send(server.Client(), req, issuer.Consume)
			if e != nil || result.Status != status || sends.Load() != 1 || hops.Load() != 0 {
				t.Fatalf("status=%d sends=%d hops=%d err=%v", result.Status, sends.Load(), hops.Load(), e)
			}
			if _, _, e = book.Claim(context.Background(), s); e == nil {
				t.Fatal("retry acquired consumed command")
			}
		})
	}
}
func TestN18PhysicalExpiryConsumeFailureTamperAndEvidenceFailure(t *testing.T) {
	for _, scenario := range []string{"expiry", "wall_rollback", "consume_failure", "body_tamper", "request_storage_failure", "response_storage_failure"} {
		t.Run(scenario, func(t *testing.T) {
			var sends atomic.Int64
			server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
				sends.Add(1)
				w.Write([]byte(`{"secret":"fixture-secret"}`))
			}))
			defer server.Close()
			book, issuer, s, clock := preparedFixture(t, server.URL)
			if scenario == "request_storage_failure" {
				// Exclusive collision is deterministic under every process privilege.
				if e := os.Mkdir(filepath.Join(book.store.root, s.Command.ID), 0700); e != nil {
					t.Fatal(e)
				}
			}
			a, req, e := book.Claim(context.Background(), s)
			if scenario == "request_storage_failure" {
				if e == nil || sends.Load() != 0 {
					t.Fatal("storage failure sent")
				}
				return
			}
			if e != nil {
				t.Fatal(e)
			}
			consume := issuer.Consume
			switch scenario {
			case "expiry":
				consume = func(q Claim) error { e := issuer.Consume(q); clock.advance(time.Minute, time.Minute); return e }
			case "wall_rollback":
				consume = func(q Claim) error { e := issuer.Consume(q); clock.advance(-time.Hour, time.Minute); return e }
			case "consume_failure":
				fresh, _ := NewIssuer(fixturePolicy(t), clock)
				consume = fresh.Consume
			case "body_tamper":
				req.Body = io.NopCloser(bytes.NewBufferString(`{"tampered":true}`))
			case "response_storage_failure":
				if e = os.Mkdir(filepath.Join(a.directory, "response.private.bin"), 0700); e != nil {
					t.Fatal(e)
				}
			}
			result, e := a.Send(server.Client(), req, consume)
			want := int64(0)
			if scenario == "response_storage_failure" {
				want = 1
				if result.Outcome != "outcome_unknown" || !result.Sent {
					t.Fatal("lost evidence reported success")
				}
			}
			if e == nil || sends.Load() != want {
				t.Fatalf("sends=%d want=%d err=%v", sends.Load(), want, e)
			}
			if scenario != "body_tamper" {
				restarted, e := NewEvidenceStore(book.store.root, clock)
				if e != nil || restarted.Available() {
					t.Fatal("unknown marker/halt did not survive restart")
				}
			}
		})
	}
}

// A parseable but incomplete result is not evidence that an attempt completed.
func TestN18RestartRejectsIncompleteTerminalEvidence(t *testing.T) {
	for _, raw := range []string{`{}`, `{"outcome":"future"}`, `{"outcome":"observed","sent":true,"request_id":"other"}`, `{"outcome":"observed","sent":false,"request_id":"fixture"}`} {
		root := filepath.Join(t.TempDir(), "evidence")
		s, err := NewEvidenceStore(root, nil)
		if err != nil {
			t.Fatal(err)
		}
		dir := filepath.Join(root, "fixture")
		if err := privateDir(dir); err != nil {
			t.Fatal(err)
		}
		if err := exclusiveFile(filepath.Join(dir, "attempt.json"), []byte(`{}`)); err != nil {
			t.Fatal(err)
		}
		if err := exclusiveFile(filepath.Join(dir, "result.json"), []byte(raw)); err != nil {
			t.Fatal(err)
		}
		restarted, err := NewEvidenceStore(root, nil)
		if err != nil {
			t.Fatal(err)
		}
		if restarted.Available() || restarted.Boot() == s.Boot() {
			t.Fatal("incomplete evidence restored as reconciled")
		}
	}
}

type repairTransport struct{ sends *int }

func (r repairTransport) RoundTrip(q *http.Request) (*http.Response, error) {
	*r.sends++
	return &http.Response{StatusCode: 200, Header: make(http.Header), Body: io.NopCloser(strings.NewReader(`{"ok":true}`)), Request: q}, nil
}
func TestN18RepairHaltedAfterClaimNeverSends(t *testing.T) {
	for _, during := range []bool{false, true} {
		t.Run(map[bool]string{false: "before_start", true: "during_consume"}[during], func(t *testing.T) {
			b, i, s, _ := preparedFixture(t, "http://fixture.invalid")
			a, r, e := b.Claim(context.Background(), s)
			if e != nil {
				t.Fatal(e)
			}
			consume := i.Consume
			if during {
				consume = func(c Claim) error { e := i.Consume(c); a.MarkUnknown(); return e }
			} else {
				a.MarkUnknown()
			}
			sent := 0
			result, e := a.Send(&http.Client{Transport: repairTransport{&sent}}, r, consume)
			t.Logf("halted=%v sends=%d result=%s error=%v", !b.Available(), sent, result.Outcome, e)
			if sent != 0 {
				t.Fatal("previously claimed attempt transmitted after store halted")
			}
		})
	}
}
func TestN18RepairRestartRequiresActualEvidence(t *testing.T) {
	for _, scenario := range []string{"missing_response", "changed_response", "changed_request", "terminal_fields_only"} {
		t.Run(scenario, func(t *testing.T) {
			b, i, s, _ := preparedFixture(t, "http://fixture.invalid")
			a, r, e := b.Claim(context.Background(), s)
			if e != nil {
				t.Fatal(e)
			}
			sent := 0
			if _, e = a.Send(&http.Client{Transport: repairTransport{&sent}}, r, i.Consume); e != nil {
				t.Fatal(e)
			}
			dir := filepath.Join(b.store.root, s.Command.ID)
			switch scenario {
			case "missing_response":
				e = os.Remove(filepath.Join(dir, "response.private.bin"))
			case "changed_response":
				e = os.WriteFile(filepath.Join(dir, "response.private.bin"), []byte("corrupt"), 0600)
			case "changed_request":
				e = os.WriteFile(filepath.Join(dir, "request.private.json"), []byte("corrupt"), 0600)
			case "terminal_fields_only":
				e = os.WriteFile(filepath.Join(dir, "result.json"), []byte(`{"request_id":"`+s.Command.ID+`","sent":true,"outcome":"observed"}`), 0600)
			}
			if e != nil {
				t.Fatal(e)
			}
			restored, e := NewEvidenceStore(b.store.root, nil)
			if e != nil {
				return
			}
			t.Logf("scenario=%s restored_available=%v", scenario, restored.Available())
			if restored.Available() {
				t.Fatal("damaged raw/hash evidence counted as completed recovery")
			}
		})
	}
}
func TestN18RepairOriginalEvidenceControl(t *testing.T) {
	b, i, s, _ := preparedFixture(t, "http://fixture.invalid")
	a, r, e := b.Claim(context.Background(), s)
	if e != nil {
		t.Fatal(e)
	}
	sent := 0
	if _, e = a.Send(&http.Client{Transport: repairTransport{&sent}}, r, i.Consume); e != nil || sent != 1 {
		t.Fatalf("send=%d err=%v", sent, e)
	}
	restored, e := NewEvidenceStore(b.store.root, nil)
	if e != nil || !restored.Available() {
		t.Fatalf("original restore failed %v", e)
	}
}

func TestN18RepairBodyAndIssuerHaltControls(t *testing.T) {
	for _, scenario := range []string{"body_differs_from_getbody", "issuer_halt"} {
		t.Run(scenario, func(t *testing.T) {
			b, i, s, _ := preparedFixture(t, "http://fixture.invalid")
			a, r, e := b.Claim(context.Background(), s)
			if e != nil {
				t.Fatal(e)
			}
			if scenario == "issuer_halt" {
				i.Halt()
			} else {
				r.Body = io.NopCloser(strings.NewReader(`{"tampered":true}`))
			}
			sent := 0
			_, e = a.Send(&http.Client{Transport: repairTransport{&sent}}, r, i.Consume)
			if e == nil || sent != 0 {
				t.Fatalf("scenario=%s M=%d err=%v", scenario, sent, e)
			}
		})
	}
}

func TestN18RepairFinalHostOverrideIsBound(t *testing.T) {
	b, i, s, _ := preparedFixture(t, "http://fixture.invalid")
	a, r, e := b.Claim(context.Background(), s)
	if e != nil {
		t.Fatal(e)
	}
	originalBinding := Digest(WireBinding(r))
	r.Host = "different-authority.invalid"
	t.Logf("host_changed=%s binding_unchanged=%v", r.Host, originalBinding == Digest(WireBinding(r)))
	sent := 0
	_, e = a.Send(&http.Client{Transport: repairTransport{&sent}}, r, i.Consume)
	if sent != 0 {
		t.Fatalf("unapproved actual Host override reached transport M=%d err=%v", sent, e)
	}
}

func TestN18RepairRecoveryRequiresPrivateBoundedFiles(t *testing.T) {
	for _, name := range []string{"command.private.json", "request.private.json", "binding.private.json", "attempt.json", "response.private.bin", "result.json"} {
		for _, mutation := range []string{"missing", "bytes", "permissions", "symlink", "directory", "oversized"} {
			t.Run(name+"/"+mutation, func(t *testing.T) {
				b, issuer, submission, _ := preparedFixture(t, "http://fixture.invalid")
				a, req, err := b.Claim(context.Background(), submission)
				if err != nil {
					t.Fatal(err)
				}
				sends := 0
				if _, err = a.Send(&http.Client{Transport: repairTransport{&sends}}, req, issuer.Consume); err != nil || sends != 1 {
					t.Fatalf("M=%d error=%v", sends, err)
				}
				path := filepath.Join(a.directory, name)
				switch mutation {
				case "missing":
					err = os.Remove(path)
				case "bytes":
					err = os.WriteFile(path, []byte("corrupt"), 0600)
				case "permissions":
					err = os.Chmod(path, 0644)
				case "symlink":
					target := filepath.Join(t.TempDir(), "replacement")
					raw, readErr := os.ReadFile(path)
					if readErr != nil {
						t.Fatal(readErr)
					}
					if err = os.WriteFile(target, raw, 0600); err != nil {
						t.Fatal(err)
					}
					if err = os.Remove(path); err != nil {
						t.Fatal(err)
					}
					err = os.Symlink(target, path)
				case "directory":
					if err = os.Remove(path); err != nil {
						t.Fatal(err)
					}
					err = os.Mkdir(path, 0700)
				case "oversized":
					limit := MaxCommandBytes
					if name == "response.private.bin" {
						limit = MaxResponseBytes
					}
					err = os.WriteFile(path, bytes.Repeat([]byte("x"), limit+1), 0600)
				}
				if err != nil {
					t.Fatal(err)
				}
				restored, err := NewEvidenceStore(b.store.root, nil)
				if err == nil && restored.Available() {
					t.Fatal("incomplete durable evidence restored as available")
				}
			})
		}
	}
}

func TestN18RepairRecoveryRejectsBrokenCrossFileProof(t *testing.T) {
	for _, scenario := range []string{"command_identity", "marker_identity", "marker_digest", "issuer_boot", "egress_boot", "attempt_time", "request_hash", "response_hash", "sent_time", "completed_time", "status", "directory_permissions"} {
		t.Run(scenario, func(t *testing.T) {
			b, issuer, submission, _ := preparedFixture(t, "http://fixture.invalid")
			a, req, err := b.Claim(context.Background(), submission)
			if err != nil {
				t.Fatal(err)
			}
			sends := 0
			if _, err = a.Send(&http.Client{Transport: repairTransport{&sends}}, req, issuer.Consume); err != nil || sends != 1 {
				t.Fatalf("M=%d error=%v", sends, err)
			}
			name, key, value := "result.json", "", any("tampered")
			switch scenario {
			case "command_identity":
				name, key = "command.private.json", "id"
			case "marker_identity":
				name, key = "attempt.json", "request_id"
			case "marker_digest":
				name, key = "attempt.json", "digest"
			case "issuer_boot", "egress_boot":
				name, key = "attempt.json", scenario
			case "attempt_time":
				name, key, value = "attempt.json", "attempt_at", "2026-09-14T07:00:01Z"
			case "request_hash":
				key = "request_sha256"
			case "response_hash":
				key = "response_sha256"
			case "sent_time":
				key, value = "sent_at", "2026-09-14T07:01:00Z"
			case "completed_time":
				key, value = "completed_at", "2026-09-14T06:59:59Z"
			case "status":
				key, value = "http_status", 0
			case "directory_permissions":
				err = os.Chmod(a.directory, 0755)
			}
			if key != "" {
				path := filepath.Join(a.directory, name)
				raw, e := os.ReadFile(path)
				if e != nil {
					t.Fatal(e)
				}
				var v map[string]any
				if e = json.Unmarshal(raw, &v); e != nil {
					t.Fatal(e)
				}
				v[key] = value
				raw, e = json.Marshal(v)
				if e != nil {
					t.Fatal(e)
				}
				err = os.WriteFile(path, raw, 0600)
			}
			if err != nil {
				t.Fatal(err)
			}
			restored, err := NewEvidenceStore(b.store.root, nil)
			if err == nil && restored.Available() {
				t.Fatal("broken identity/hash/time proof restored as available")
			}
		})
	}
}

func TestN18RepairHaltAfterCommitPreservesSent(t *testing.T) {
	b, issuer, submission, _ := preparedFixture(t, "http://fixture.invalid")
	a, req, err := b.Claim(context.Background(), submission)
	if err != nil {
		t.Fatal(err)
	}
	transport := repairRoundTripFunc(func(r *http.Request) (*http.Response, error) {
		a.MarkUnknown()
		return &http.Response{StatusCode: 200, Body: io.NopCloser(strings.NewReader(`{}`)), Header: make(http.Header), Request: r}, nil
	})
	result, err := a.Send(&http.Client{Transport: transport}, req, issuer.Consume)
	if err != nil || !result.Sent || b.Available() {
		t.Fatalf("sent=%v available=%v error=%v", result.Sent, b.Available(), err)
	}
}

type repairRoundTripFunc func(*http.Request) (*http.Response, error)

func (f repairRoundTripFunc) RoundTrip(r *http.Request) (*http.Response, error) { return f(r) }

func TestN18RepairQueuedClaimStopsAfterEarlierUnknown(t *testing.T) {
	b, issuer, submission, _ := preparedFixture(t, "http://fixture.invalid")
	a, req, err := b.Claim(context.Background(), submission)
	if err != nil {
		t.Fatal(err)
	}
	prepared, err := b.Prepare(submission.Command, req)
	if err != nil {
		t.Fatal(err)
	}
	command, err := issuer.Prepare(prepared.Command)
	if err != nil {
		t.Fatal(err)
	}
	if err = issuer.Arm(ClaimFor(command)); err != nil {
		t.Fatal(err)
	}
	second, request2, err := b.Claim(context.Background(), Submission{prepared.Handle, command})
	if err != nil {
		t.Fatal(err)
	}
	entered, release := make(chan struct{}), make(chan struct{})
	var sends atomic.Int64
	transport := repairRoundTripFunc(func(r *http.Request) (*http.Response, error) {
		if sends.Add(1) == 1 {
			close(entered)
			<-release
		}
		return nil, io.ErrUnexpectedEOF
	})
	client := &http.Client{Transport: transport}
	done := make(chan Result, 2)
	go func() { result, _ := a.Send(client, req, issuer.Consume); done <- result }()
	<-entered
	go func() { result, _ := second.Send(client, request2, issuer.Consume); done <- result }()
	close(release)
	firstResult, secondResult := <-done, <-done
	if sends.Load() != 1 || b.Available() || firstResult.Sent == secondResult.Sent {
		t.Fatalf("M=%d available=%v sent flags %v/%v", sends.Load(), b.Available(), firstResult.Sent, secondResult.Sent)
	}
}

func TestN18RepairConsumeCannotMutateOwnedWire(t *testing.T) {
	b, issuer, submission, _ := preparedFixture(t, "http://fixture.invalid")
	a, req, err := b.Claim(context.Background(), submission)
	if err != nil {
		t.Fatal(err)
	}
	sends := 0
	transport := repairRoundTripFunc(func(wire *http.Request) (*http.Response, error) {
		sends++
		raw, err := io.ReadAll(wire.Body)
		if err != nil || VerifyWire(submission.Command, raw, WireBinding(wire)) != nil {
			t.Fatal("consume callback changed owned transport bytes/authority")
		}
		return &http.Response{StatusCode: 200, Body: io.NopCloser(strings.NewReader(`{}`)), Header: make(http.Header), Request: wire}, nil
	})
	consume := func(c Claim) error {
		err := issuer.Consume(c)
		req.Host = "different-authority.invalid"
		req.URL.Host = "changed-url.invalid"
		req.Header.Set("Authorization", "changed")
		req.Body = io.NopCloser(strings.NewReader(`{"changed":true}`))
		return err
	}
	result, err := a.Send(&http.Client{Transport: transport}, req, consume)
	if err != nil || sends != 1 || !result.Sent {
		t.Fatalf("M=%d sent=%v error=%v", sends, result.Sent, err)
	}
}
