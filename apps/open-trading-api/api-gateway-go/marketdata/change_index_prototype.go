package marketdata

// N16-D2 is an isolated in-memory prototype. It is deliberately not wired to
// the Redis LIST reader or any HTTP route, and always reports positive overlay
// unavailable until a lossless source authority is adopted.
import (
	"encoding/json"
	"errors"
	"fmt"
	"sync"
	"sync/atomic"
)

const (
	D2DefaultStreams       = 128
	D2DefaultChanges       = 2048
	D2DefaultStreamBytes   = 1 << 20
	D2DefaultTotalBytes    = 32 << 20
	D2DefaultResponseItems = 256
	D2DefaultResponseBytes = 256 << 10
)

var d2Boot atomic.Uint64

type D2SourceDescriptor struct {
	SchemaVersion uint32
	SourceKind    string
	Authority     bool
}
type D2Change struct {
	Revision      uint64          `json:"revision"`
	Op            string          `json:"op"`
	Key           string          `json:"key"`
	Row           json.RawMessage `json:"row,omitempty"`
	ProofRevision uint64          `json:"proof_revision"`
}
type D2Snapshot struct {
	StreamGeneration        string                     `json:"stream_generation"`
	SnapshotRevision        uint64                     `json:"snapshot_revision"`
	OldestAvailableRevision uint64                     `json:"oldest_available_revision"`
	Rows                    map[string]json.RawMessage `json:"rows"`
	OverlayStatus           string                     `json:"overlay_status"`
}
type D2Delta struct {
	StreamGeneration        string     `json:"stream_generation"`
	FromRevision            uint64     `json:"from_revision"`
	ToRevision              uint64     `json:"to_revision"`
	ResetRequired           bool       `json:"reset_required"`
	OldestAvailableRevision uint64     `json:"oldest_available_revision"`
	Changes                 []D2Change `json:"changes"`
	OverlayStatus           string     `json:"overlay_status"`
}
type D2ChangeIndex struct {
	mu          sync.RWMutex
	generation  string
	revision    uint64
	oldest      uint64
	rows        map[string]json.RawMessage
	changes     []D2Change
	changeBytes int
	maxChanges  int
	maxBytes    int
}

func NewD2ChangeIndex(maxChanges, maxBytes int) *D2ChangeIndex {
	if maxChanges <= 0 {
		maxChanges = D2DefaultChanges
	}
	if maxBytes <= 0 {
		maxBytes = D2DefaultStreamBytes
	}
	return &D2ChangeIndex{generation: fmt.Sprintf("prototype-%d", d2Boot.Add(1)), rows: make(map[string]json.RawMessage), maxChanges: maxChanges, maxBytes: maxBytes}
}
func (p *D2ChangeIndex) Apply(source D2SourceDescriptor, op, key string, row json.RawMessage) error {
	if source.SourceKind == "index" {
		return errors.New("unsupported_index_anchor")
	}
	if source.SchemaVersion != 1 {
		return errors.New("old_producer")
	}
	if !source.Authority {
		return errors.New("authority_unavailable")
	}
	if op != "upsert" && op != "delete" && op != "invalidate" {
		return errors.New("invalid_change")
	}
	if key == "" || (op == "upsert" && !json.Valid(row)) {
		return errors.New("invalid_change")
	}
	p.mu.Lock()
	defer p.mu.Unlock()
	p.revision++
	change := D2Change{Revision: p.revision, Op: op, Key: key, ProofRevision: p.revision}
	if op == "upsert" {
		change.Row = append(json.RawMessage(nil), row...)
		p.rows[key] = append(json.RawMessage(nil), row...)
	} else {
		delete(p.rows, key)
	}
	size := len(key) + len(change.Row) + 64
	if len(p.changes)+1 > p.maxChanges || p.changeBytes+size > p.maxBytes {
		p.generation = fmt.Sprintf("prototype-%d", d2Boot.Add(1))
		p.changes = nil
		p.changeBytes = 0
		p.oldest = p.revision
	}
	p.changes = append(p.changes, change)
	p.changeBytes += size
	if p.oldest == 0 {
		p.oldest = change.Revision
	}
	return nil
}
func (p *D2ChangeIndex) Snapshot() D2Snapshot {
	p.mu.RLock()
	defer p.mu.RUnlock()
	rows := make(map[string]json.RawMessage, len(p.rows))
	for key, row := range p.rows {
		rows[key] = append(json.RawMessage(nil), row...)
	}
	return D2Snapshot{StreamGeneration: p.generation, SnapshotRevision: p.revision, OldestAvailableRevision: p.oldest, Rows: rows, OverlayStatus: "unavailable"}
}
func (p *D2ChangeIndex) Changes(generation string, from uint64) D2Delta {
	p.mu.RLock()
	defer p.mu.RUnlock()
	out := D2Delta{StreamGeneration: p.generation, FromRevision: from, ToRevision: p.revision, OldestAvailableRevision: p.oldest, OverlayStatus: "unavailable"}
	if generation != p.generation || (p.oldest > 0 && from+1 < p.oldest) {
		out.ResetRequired = true
		return out
	}
	bytes := 0
	for _, change := range p.changes {
		if change.Revision <= from {
			continue
		}
		size := len(change.Key) + len(change.Row) + 64
		if len(out.Changes) == D2DefaultResponseItems || bytes+size > D2DefaultResponseBytes {
			break
		}
		copy := change
		copy.Row = append(json.RawMessage(nil), change.Row...)
		out.Changes = append(out.Changes, copy)
		bytes += size
	}
	if len(out.Changes) > 0 {
		out.ToRevision = out.Changes[len(out.Changes)-1].Revision
	}
	return out
}
