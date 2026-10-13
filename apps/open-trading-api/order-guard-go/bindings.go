package orderguard

// A durable idempotency binding outlives the issuer's active grant. Restoring
// this record never reopens a command: only its original public preview may be
// replayed. The key is hashed and neither account nor request body is stored.
import (
	"encoding/json"
	"errors"
	"os"
	"path/filepath"
	"strings"
	"sync"
)

type Bindings struct {
	mu   sync.Mutex
	root string
}

func (b *Bindings) Result(id string) (json.RawMessage, error) {
	b.mu.Lock()
	defer b.mu.Unlock()
	if len(id) != 64 || strings.Trim(id, "0123456789abcdef") != "" {
		return nil, Invalid()
	}
	path := filepath.Join(b.root, id+".result.json")
	info, e := os.Lstat(path)
	if os.IsNotExist(e) {
		return nil, nil
	}
	if e != nil || !info.Mode().IsRegular() || info.Mode().Perm() != 0600 || info.Size() > MaxCommandBytes {
		return nil, errors.New("n18_result_unavailable")
	}
	raw, e := os.ReadFile(path)
	if e != nil || StrictJSON(raw) != nil {
		return nil, errors.New("n18_result_unavailable")
	}
	return raw, nil
}
func (b *Bindings) SaveResult(result Result) error {
	b.mu.Lock()
	defer b.mu.Unlock()
	if len(result.ID) != 64 || strings.Trim(result.ID, "0123456789abcdef") != "" {
		return Invalid()
	}
	raw, e := json.Marshal(result)
	if e != nil {
		return e
	}
	return exclusiveFile(filepath.Join(b.root, result.ID+".result.json"), raw)
}
func (b *Bindings) Halt() {
	b.mu.Lock()
	defer b.mu.Unlock()
	_ = exclusiveFile(filepath.Join(b.root, "HALTED"), []byte("supervised result or ledger incomplete\n"))
}
func (b *Bindings) Available() bool {
	b.mu.Lock()
	defer b.mu.Unlock()
	_, e := os.Lstat(filepath.Join(b.root, "HALTED"))
	return os.IsNotExist(e)
}

type Binding struct {
	DraftDigest string          `json:"draft_digest"`
	PreparedID  string          `json:"prepared_id"`
	Preview     json.RawMessage `json:"preview"`
}

func NewBindings(root string) (*Bindings, error) {
	if e := privateDir(root); e != nil {
		return nil, e
	}
	return &Bindings{root: root}, nil
}
func (b *Bindings) Load(key string) (*Binding, error) {
	b.mu.Lock()
	defer b.mu.Unlock()
	return b.load(key)
}
func (b *Bindings) load(key string) (*Binding, error) {
	path := filepath.Join(b.root, Digest([]byte(key))+".json")
	info, e := os.Lstat(path)
	if os.IsNotExist(e) {
		return nil, nil
	}
	if e != nil || !info.Mode().IsRegular() || info.Mode().Perm() != 0600 || info.Size() > MaxCommandBytes {
		return nil, errors.New("n18_binding_unavailable")
	}
	raw, e := os.ReadFile(path)
	if e != nil {
		return nil, e
	}
	var v Binding
	if StrictDecode(raw, &v) != nil {
		return nil, errors.New("n18_binding_invalid")
	}
	return &v, nil
}
func (b *Bindings) Bind(key string, value Binding) error {
	b.mu.Lock()
	defer b.mu.Unlock()
	old, e := b.load(key)
	if e != nil {
		return e
	}
	if old != nil {
		return errors.New("n18_idempotency_already_bound")
	}
	raw, _ := json.Marshal(value)
	if len(raw) > MaxCommandBytes {
		return Invalid()
	}
	return exclusiveFile(filepath.Join(b.root, Digest([]byte(key))+".json"), raw)
}
