package orderguard

// PreparedBook is private to one physical egress boot. It freezes the request
// after credentials/account headers are inserted, and returns only a digest to
// the issuer. Submission never calls a market/session resolver again.
import (
	"bytes"
	"context"
	"encoding/json"
	"errors"
	"io"
	"net/http"
	"sync"
	"time"
)

type Prepared struct {
	Handle  string  `json:"handle"`
	Command Command `json:"command"`
}
type Submission struct {
	Handle  string  `json:"handle"`
	Command Command `json:"command"`
}
type frozenWire struct {
	draft    Command
	request  *http.Request
	deadline time.Duration
	claimed  bool
}
type PreparedBook struct {
	mu    sync.Mutex
	wires map[string]*frozenWire
	store *EvidenceStore
	clock Clock
}

func NewPreparedBook(store *EvidenceStore) *PreparedBook {
	return &PreparedBook{wires: map[string]*frozenWire{}, store: store, clock: store.clock}
}
func (b *PreparedBook) Available() bool { return b != nil && b.store.Available() }
func (b *PreparedBook) Prepare(draft Command, req *http.Request) (Prepared, error) {
	if req.Method != http.MethodPost || req.GetBody == nil || !CleanPath(req.URL.RequestURI()) {
		return Prepared{}, Invalid()
	}
	r, e := req.GetBody()
	if e != nil {
		return Prepared{}, Invalid()
	}
	raw, e := io.ReadAll(io.LimitReader(r, MaxCommandBytes+1))
	_ = r.Close()
	if e != nil || len(raw) > MaxCommandBytes || StrictJSON(raw) != nil {
		return Prepared{}, Invalid()
	}
	cl, e := Classify(draft.Provider, req.Method, req.URL.Path, draft.TR, raw)
	actualTR := map[string]string{"ls": req.Header.Get("tr_cd"), "kiwoom": req.Header.Get("api-id"), "toss": ""}[draft.Provider]
	if actualTR != draft.TR {
		return Prepared{}, Invalid()
	}
	if e != nil {
		return Prepared{}, e
	}
	if cl.Operation != draft.Operation && !(cl.Operation == New && draft.Operation == Protect) {
		return Prepared{}, Invalid()
	}
	handle, e := ID()
	if e != nil {
		return Prepared{}, e
	}
	draft.Path = req.URL.Path
	draft.BodyDigest = Digest(raw)
	draft.CredentialDigest = Digest(WireBinding(req))
	draft.EgressBoot = b.store.boot
	b.mu.Lock()
	defer b.mu.Unlock()
	if !b.store.Available() {
		return Prepared{}, errors.New("n18_supervised_halted")
	}
	for id, w := range b.wires {
		if b.clock.Mono() >= w.deadline {
			delete(b.wires, id)
		}
	}
	if len(b.wires) >= MaxPrepared {
		return Prepared{}, errors.New("n18_prepared_capacity")
	}
	frozen := req.Clone(context.Background())
	frozen.GetBody = func() (io.ReadCloser, error) { return io.NopCloser(bytes.NewReader(raw)), nil }
	frozen.Body, _ = frozen.GetBody()
	b.wires[handle] = &frozenWire{draft: draft, request: frozen, deadline: b.clock.Mono() + 60*time.Second}
	return Prepared{handle, draft}, nil
}
func wireFields(c Command) string {
	c.ID = ""
	c.IssuerBoot = ""
	c.PolicyRevision = ""
	c.ExpiresAt = time.Time{}
	raw, _ := json.Marshal(c)
	return Digest(raw)
}
func (b *PreparedBook) Claim(ctx context.Context, s Submission) (*EvidenceAttempt, *http.Request, error) {
	b.mu.Lock()
	defer b.mu.Unlock()
	w := b.wires[s.Handle]
	if w == nil || w.claimed || wireFields(w.draft) != wireFields(s.Command) || b.clock.Mono() >= w.deadline || s.Command.EgressBoot != b.store.boot {
		return nil, nil, errors.New("n18_prepared_wire_unavailable")
	}
	if e := s.Command.Validate(DefaultPolicy()); e != nil {
		return nil, nil, e
	}
	w.claimed = true
	req := w.request.Clone(ctx)
	r, e := req.GetBody()
	if e != nil {
		return nil, nil, Invalid()
	}
	raw, e := io.ReadAll(io.LimitReader(r, MaxCommandBytes+1))
	_ = r.Close()
	if e != nil {
		return nil, nil, Invalid()
	}
	req.Body = io.NopCloser(bytes.NewReader(raw))
	attempt, e := b.store.Prepare(s.Command, raw, WireBinding(req))
	if e != nil {
		return nil, nil, e
	}
	if w.deadline < attempt.deadline {
		attempt.deadline = w.deadline
	}
	return attempt, req, nil
}
