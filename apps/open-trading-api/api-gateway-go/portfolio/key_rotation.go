package portfolio

// N14-G implements the durable ordering boundary for account-reference HMAC
// rotation. It does not load keys, discover accounts, or call a broker. Callers
// supply already validated in-memory identities and store mutation callbacks.

import (
	"bufio"
	"context"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"errors"
	"fmt"
	"os"
	"path/filepath"
	"sort"
	"strings"
	"sync"
	"syscall"
)

type RotationPhase string

const (
	RotationPrepared   RotationPhase = "Prepared"
	RotationCopying    RotationPhase = "Copying"
	RotationCatchingUp RotationPhase = "CatchingUp"
	RotationReady      RotationPhase = "Ready"
	RotationPublished  RotationPhase = "Published"
	RotationRetiring   RotationPhase = "Retiring"
)

type RotationGeneration struct {
	ID                 string `json:"generation_id"`
	KeySelector        string `json:"key_selector"`
	KeyFingerprint     string `json:"key_fingerprint"`
	SourceManifestHash string `json:"source_manifest_hash"`
	AppliedLSN         uint64 `json:"applied_lsn"`
}

type ActiveGenerationPointer struct {
	SchemaVersion int `json:"schema_version"`
	RotationGeneration
}

type RotationState struct {
	SchemaVersion int                `json:"schema_version"`
	Phase         RotationPhase      `json:"phase"`
	Old           RotationGeneration `json:"old_generation"`
	Candidate     RotationGeneration `json:"candidate_generation"`
	NextLSN       uint64             `json:"next_lsn"`
}

type RotationWALRecord struct {
	LSN             uint64          `json:"lsn"`
	OldRef          string          `json:"old_ref"`
	NewRef          string          `json:"new_ref"`
	OperationDigest string          `json:"operation_digest"`
	Payload         json.RawMessage `json:"payload"`
}

type RotationApply func(accountRef string, payload json.RawMessage) error

type AccountRefRotation struct {
	root      string
	lockFile  *os.File
	mu        sync.Mutex
	lease     sync.RWMutex
	draining  bool
	admission bool
	state     RotationState
	failpoint func(string) error
}

func OpenAccountRefRotation(root string, old, candidate RotationGeneration) (*AccountRefRotation, error) {
	root = filepath.Clean(strings.TrimSpace(root))
	if root == "." || !validRotationGeneration(old) || !validRotationGeneration(candidate) || old.ID == candidate.ID || old.KeyFingerprint == candidate.KeyFingerprint || old.SourceManifestHash != candidate.SourceManifestHash {
		return nil, errors.New("invalid rotation generations")
	}
	if err := os.MkdirAll(root, 0o700); err != nil {
		return nil, err
	}
	if _, err := os.Stat(filepath.Join(root, "rotation-state.json")); err == nil {
		return nil, errors.New("rotation state already exists; resume it")
	} else if !errors.Is(err, os.ErrNotExist) {
		return nil, err
	}
	lock, err := acquireRotationLock(root)
	if err != nil {
		return nil, err
	}
	r := &AccountRefRotation{root: root, lockFile: lock, admission: true, state: RotationState{SchemaVersion: 1, Phase: RotationPrepared, Old: old, Candidate: candidate, NextLSN: old.AppliedLSN}}
	if err := r.persistState(); err != nil {
		r.Close()
		return nil, err
	}
	return r, nil
}

// ResumeAccountRefRotation restores only durable local state. Replaying the
// WAL into each store remains explicit so a caller must supply that store's
// lock-aware idempotent apply function before advancing.
func ResumeAccountRefRotation(root string) (*AccountRefRotation, error) {
	root = filepath.Clean(strings.TrimSpace(root))
	raw, err := os.ReadFile(filepath.Join(root, "rotation-state.json"))
	if err != nil {
		return nil, err
	}
	var state RotationState
	if json.Unmarshal(raw, &state) != nil || state.SchemaVersion != 1 || !validRotationGeneration(state.Old) || !validRotationGeneration(state.Candidate) || state.Old.SourceManifestHash != state.Candidate.SourceManifestHash || !validRotationPhase(state.Phase) {
		return nil, errors.New("invalid durable rotation state")
	}
	lock, err := acquireRotationLock(root)
	if err != nil {
		return nil, err
	}
	if err := repairRotationWALTail(root); err != nil {
		_ = syscall.Flock(int(lock.Fd()), syscall.LOCK_UN)
		_ = lock.Close()
		return nil, err
	}
	pointer, pointerErr := readActiveGenerationPointer(root)
	if pointerErr == nil {
		if pointer.ID == state.Old.ID {
			_ = syscall.Flock(int(lock.Fd()), syscall.LOCK_UN)
			_ = lock.Close()
			return nil, errors.New("active generation pointer regressed to old generation")
		}
		if pointer.RotationGeneration != state.Candidate {
			if !validRotationGeneration(pointer.RotationGeneration) || pointer.AppliedLSN != state.Candidate.AppliedLSN || pointer.SourceManifestHash != state.Candidate.SourceManifestHash {
				_ = syscall.Flock(int(lock.Fd()), syscall.LOCK_UN)
				_ = lock.Close()
				return nil, errors.New("active generation pointer does not match durable rotation state")
			}
			state.Candidate = pointer.RotationGeneration
		}
		// The pointer is the publication commit record. A crash after its rename
		// but before rotation-state persistence must resume as Published, never
		// reopen the Ready candidate or the old runtime bundle.
		if state.Phase != RotationRetiring {
			state.Phase = RotationPublished
		}
		if err := durableJSON(filepath.Join(root, "rotation-state.json"), state); err != nil {
			_ = syscall.Flock(int(lock.Fd()), syscall.LOCK_UN)
			_ = lock.Close()
			return nil, err
		}
	} else if state.Phase == RotationPublished || state.Phase == RotationRetiring {
		_ = syscall.Flock(int(lock.Fd()), syscall.LOCK_UN)
		_ = lock.Close()
		return nil, pointerErr
	} else if !errors.Is(pointerErr, os.ErrNotExist) {
		_ = syscall.Flock(int(lock.Fd()), syscall.LOCK_UN)
		_ = lock.Close()
		return nil, pointerErr
	}
	r := &AccountRefRotation{root: root, lockFile: lock, state: state}
	switch state.Phase {
	case RotationPrepared, RotationCopying, RotationPublished, RotationRetiring:
		r.admission = true
	case RotationCatchingUp, RotationReady:
		r.lease.Lock()
		r.draining = true
	}
	return r, nil
}

func acquireRotationLock(root string) (*os.File, error) {
	lock, err := os.OpenFile(filepath.Join(root, "migration.lock"), os.O_CREATE|os.O_RDWR, 0o600)
	if err != nil {
		return nil, err
	}
	if err := syscall.Flock(int(lock.Fd()), syscall.LOCK_EX|syscall.LOCK_NB); err != nil {
		lock.Close()
		return nil, fmt.Errorf("account rotation already active: %w", err)
	}
	return lock, nil
}

func validRotationGeneration(g RotationGeneration) bool {
	return strings.TrimSpace(g.ID) != "" && strings.TrimSpace(g.KeySelector) != "" && strings.HasPrefix(g.KeyFingerprint, "sha256:") && strings.HasPrefix(g.SourceManifestHash, "sha256:")
}

func validRotationPhase(phase RotationPhase) bool {
	switch phase {
	case RotationPrepared, RotationCopying, RotationCatchingUp, RotationReady, RotationPublished, RotationRetiring:
		return true
	default:
		return false
	}
}

func (r *AccountRefRotation) Close() error {
	if r == nil || r.lockFile == nil {
		return nil
	}
	if r.draining {
		r.draining = false
		r.lease.Unlock()
	}
	_ = syscall.Flock(int(r.lockFile.Fd()), syscall.LOCK_UN)
	err := r.lockFile.Close()
	r.lockFile = nil
	return err
}

// State returns a consistent copy for an orchestrator that binds durable
// publication to the in-memory store bundle swap.
func (r *AccountRefRotation) State() RotationState {
	if r == nil {
		return RotationState{}
	}
	r.mu.Lock()
	defer r.mu.Unlock()
	return r.state
}

// Acquire pins one generation for a complete request. The release function is
// idempotent and must run after all store reads and writes in that request.
func (r *AccountRefRotation) Acquire(ctx context.Context) (RotationGeneration, func(), error) {
	if r == nil {
		return RotationGeneration{}, nil, errors.New("rotation runtime unavailable")
	}
	select {
	case <-ctx.Done():
		return RotationGeneration{}, nil, ctx.Err()
	default:
	}
	r.lease.RLock()
	r.mu.Lock()
	if !r.admission {
		r.mu.Unlock()
		r.lease.RUnlock()
		return RotationGeneration{}, nil, errors.New("rotation admission closed")
	}
	generation := r.state.Old
	if r.state.Phase == RotationPublished || r.state.Phase == RotationRetiring {
		generation = r.state.Candidate
	}
	r.mu.Unlock()
	var once sync.Once
	return generation, func() { once.Do(r.lease.RUnlock) }, nil
}

// WithGenerationLease establishes the required lock order: generation lease
// first, then store locks acquired inside fn.
func (r *AccountRefRotation) WithGenerationLease(fn func(RotationGeneration) error) error {
	generation, release, err := r.Acquire(context.Background())
	if err != nil {
		return err
	}
	defer release()
	return fn(generation)
}

// AppendMutation fsyncs the authoritative WAL before applying the old store.
// Prepared is admitted because the runtime binds the rotation before it starts
// copying the source bundle; mutations in that interval must be replayable too.
// A failed apply remains replayable and is never acknowledged as success.
func (r *AccountRefRotation) AppendMutation(oldRef, newRef string, payload json.RawMessage, applyOld RotationApply) (uint64, error) {
	r.mu.Lock()
	defer r.mu.Unlock()
	if !r.admission || (r.state.Phase != RotationPrepared && r.state.Phase != RotationCopying) || oldRef == "" || newRef == "" || !json.Valid(payload) {
		return 0, errors.New("rotation mutation not admitted")
	}
	r.state.NextLSN++
	digest := sha256.Sum256(payload)
	record := RotationWALRecord{LSN: r.state.NextLSN, OldRef: oldRef, NewRef: newRef, OperationDigest: hex.EncodeToString(digest[:]), Payload: append(json.RawMessage(nil), payload...)}
	if err := r.appendWAL(record); err != nil {
		// A failed fsync is indeterminate: the newline may still reach disk.
		// Close admission and require restart/tail repair rather than reuse the LSN.
		r.admission = false
		return record.LSN, err
	}
	if err := applyOld(oldRef, record.Payload); err != nil {
		return record.LSN, err
	}
	r.state.Old.AppliedLSN = record.LSN
	return record.LSN, r.persistState()
}

func (r *AccountRefRotation) ReplayCandidate(apply RotationApply) error {
	r.mu.Lock()
	defer r.mu.Unlock()
	last, err := r.replayFrom(r.state.Candidate.AppliedLSN, true, apply)
	if err != nil {
		return err
	}
	r.state.Candidate.AppliedLSN = last
	if last > r.state.NextLSN {
		r.state.NextLSN = last
	}
	return r.persistState()
}

func (r *AccountRefRotation) ReplayOld(apply RotationApply) error {
	r.mu.Lock()
	defer r.mu.Unlock()
	last, err := r.replayFrom(r.state.Old.AppliedLSN, false, apply)
	if err != nil {
		return err
	}
	r.state.Old.AppliedLSN = last
	if last > r.state.NextLSN {
		r.state.NextLSN = last
	}
	return r.persistState()
}

func (r *AccountRefRotation) Advance() error {
	r.mu.Lock()
	defer r.mu.Unlock()
	switch r.state.Phase {
	case RotationPrepared:
		r.state.Phase = RotationCopying
	case RotationCopying:
		r.admission = false
		r.mu.Unlock()
		r.lease.Lock() // drains every lease admitted before the phase change
		r.mu.Lock()
		r.draining = true
		r.state.Phase = RotationCatchingUp
	case RotationCatchingUp:
		if r.state.Old.AppliedLSN != r.state.Candidate.AppliedLSN {
			return errors.New("rotation applied LSN mismatch")
		}
		r.state.Phase = RotationReady
	case RotationReady:
		pointer := ActiveGenerationPointer{SchemaVersion: 1, RotationGeneration: r.state.Candidate}
		if err := r.writeDurableJSON("pointer", filepath.Join(r.root, "active-generation.json"), pointer); err != nil {
			return err
		}
		r.state.Phase = RotationPublished
		r.admission = true
		if r.draining {
			r.draining = false
			r.lease.Unlock()
		}
	case RotationPublished:
		r.state.Phase = RotationRetiring
	default:
		return errors.New("rotation state is terminal")
	}
	return r.persistState()
}

// PublishForwardCompatibility publishes a newly exported compatible generation;
// it never points back at the pre-rotation physical generation.
func (r *AccountRefRotation) PublishForwardCompatibility(g RotationGeneration) error {
	r.mu.Lock()
	defer r.mu.Unlock()
	if (r.state.Phase != RotationPublished && r.state.Phase != RotationRetiring) || !validRotationGeneration(g) || g.AppliedLSN != r.state.Candidate.AppliedLSN || g.SourceManifestHash != r.state.Candidate.SourceManifestHash || g.ID == r.state.Old.ID {
		return errors.New("forward rollback generation unavailable")
	}
	pointer, pointerErr := readActiveGenerationPointer(r.root)
	if pointerErr == nil && pointer.RotationGeneration == g {
		// The pointer is the commit record. Retrying after pointer publication but
		// before state persistence must only catch state up, never reject the
		// already-published compatible generation as an identity mismatch.
		r.state.Candidate = g
		return r.persistState()
	}
	if pointerErr != nil && !errors.Is(pointerErr, os.ErrNotExist) {
		return pointerErr
	}
	if g.ID == r.state.Candidate.ID {
		return errors.New("forward rollback generation unavailable")
	}
	if err := r.writeDurableJSON("pointer", filepath.Join(r.root, "active-generation.json"), ActiveGenerationPointer{SchemaVersion: 1, RotationGeneration: g}); err != nil {
		return err
	}
	r.state.Candidate = g
	return r.persistState()
}

// ActiveGeneration returns the durable publication truth. Runtime managers use
// it to catch their in-memory bundle up after a pointer-success/state-failure.
func (r *AccountRefRotation) ActiveGeneration() (RotationGeneration, error) {
	if r == nil {
		return RotationGeneration{}, errors.New("rotation runtime unavailable")
	}
	r.mu.Lock()
	defer r.mu.Unlock()
	pointer, err := readActiveGenerationPointer(r.root)
	if err != nil {
		return RotationGeneration{}, err
	}
	return pointer.RotationGeneration, nil
}

func readActiveGenerationPointer(root string) (ActiveGenerationPointer, error) {
	raw, err := os.ReadFile(filepath.Join(root, "active-generation.json"))
	if err != nil {
		return ActiveGenerationPointer{}, err
	}
	var pointer ActiveGenerationPointer
	if json.Unmarshal(raw, &pointer) != nil || pointer.SchemaVersion != 1 || !validRotationGeneration(pointer.RotationGeneration) {
		return ActiveGenerationPointer{}, errors.New("invalid active generation pointer")
	}
	return pointer, nil
}

// A killed, unacknowledged append may leave a final partial JSON fragment.
// Only newline-terminated WAL records are durable protocol entries.
func repairRotationWALTail(root string) error {
	path := filepath.Join(root, "migration.wal.jsonl")
	raw, err := os.ReadFile(path)
	if errors.Is(err, os.ErrNotExist) {
		return nil
	}
	if err != nil {
		return err
	}
	if len(raw) == 0 || raw[len(raw)-1] == '\n' {
		return nil
	}
	lastNewline := strings.LastIndexByte(string(raw), '\n')
	keep := int64(lastNewline + 1)
	file, err := os.OpenFile(path, os.O_WRONLY, 0)
	if err != nil {
		return err
	}
	if err = file.Truncate(keep); err == nil {
		err = file.Sync()
	}
	closeErr := file.Close()
	if err == nil {
		err = closeErr
	}
	return err
}

func (r *AccountRefRotation) appendWAL(record RotationWALRecord) error {
	file, err := os.OpenFile(filepath.Join(r.root, "migration.wal.jsonl"), os.O_CREATE|os.O_APPEND|os.O_WRONLY, 0o600)
	if err != nil {
		return err
	}
	raw, err := json.Marshal(record)
	if err == nil {
		_, err = file.Write(append(raw, '\n'))
	}
	if err == nil {
		if r.failpoint != nil {
			err = r.failpoint("wal:fsync")
		}
	}
	if err == nil {
		err = file.Sync()
	}
	closeErr := file.Close()
	if err == nil {
		err = closeErr
	}
	return err
}

func (r *AccountRefRotation) replayFrom(applied uint64, candidate bool, apply RotationApply) (uint64, error) {
	file, err := os.Open(filepath.Join(r.root, "migration.wal.jsonl"))
	if errors.Is(err, os.ErrNotExist) {
		return applied, nil
	}
	if err != nil {
		return applied, err
	}
	defer file.Close()
	scanner := bufio.NewScanner(file)
	last := uint64(0)
	for scanner.Scan() {
		var record RotationWALRecord
		if json.Unmarshal(scanner.Bytes(), &record) != nil || record.LSN != last+1 || !json.Valid(record.Payload) {
			return applied, errors.New("invalid rotation WAL")
		}
		digest := sha256.Sum256(record.Payload)
		if record.OperationDigest != hex.EncodeToString(digest[:]) {
			return applied, errors.New("rotation WAL digest mismatch")
		}
		last = record.LSN
		if record.LSN <= applied {
			continue
		}
		ref := record.OldRef
		if candidate {
			ref = record.NewRef
		}
		if err := apply(ref, record.Payload); err != nil {
			return applied, err
		}
		applied = record.LSN
	}
	return applied, scanner.Err()
}

func (r *AccountRefRotation) persistState() error {
	return r.writeDurableJSON("state", filepath.Join(r.root, "rotation-state.json"), r.state)
}

func (r *AccountRefRotation) writeDurableJSON(kind, path string, value any) error {
	return durableJSONWithFailpoint(path, value, func(step string) error {
		if r == nil || r.failpoint == nil {
			return nil
		}
		return r.failpoint(kind + ":" + step)
	})
}

func durableJSON(path string, value any) error {
	return durableJSONWithFailpoint(path, value, nil)
}

func durableJSONWithFailpoint(path string, value any, failpoint func(string) error) error {
	raw, err := json.Marshal(value)
	if err != nil {
		return err
	}
	temporary := path + ".tmp"
	file, err := os.OpenFile(temporary, os.O_CREATE|os.O_TRUNC|os.O_WRONLY, 0o600)
	if err != nil {
		return err
	}
	if _, err = file.Write(append(raw, '\n')); err == nil {
		if failpoint != nil {
			err = failpoint("fsync")
		}
	}
	if err == nil {
		err = file.Sync()
	}
	closeErr := file.Close()
	if err == nil {
		err = closeErr
	}
	if err != nil {
		return err
	}
	if failpoint != nil {
		if err = failpoint("rename"); err != nil {
			return err
		}
	}
	if err = os.Rename(temporary, path); err != nil {
		return err
	}
	directory, err := os.Open(filepath.Dir(path))
	if err != nil {
		return err
	}
	defer directory.Close()
	if failpoint != nil {
		if err := failpoint("dir_fsync"); err != nil {
			return err
		}
	}
	return directory.Sync()
}

type AccountRefMapping struct {
	OldRef string `json:"old_ref"`
	NewRef string `json:"new_ref"`
	Broker string `json:"broker"`
	Orphan bool   `json:"orphan"`
}

// BuildAccountRefMappings consumes identities only in memory. The returned
// manifest contains opaque refs and broker names, never account identities.
func BuildAccountRefMappings(oldKey, newKey []byte, identities map[string][]string, sourceManifest map[string]bool) ([]AccountRefMapping, error) {
	brokers := make([]string, 0, len(identities))
	for broker := range identities {
		brokers = append(brokers, broker)
	}
	sort.Strings(brokers)
	matched, seenNew := map[string]bool{}, map[string]bool{}
	out := []AccountRefMapping{}
	for _, broker := range brokers {
		for _, identity := range identities[broker] {
			oldRef, newRef := opaqueAccountRef(oldKey, broker, identity), opaqueAccountRef(newKey, broker, identity)
			if !sourceManifest[oldRef] || seenNew[newRef] {
				return nil, errors.New("account rotation mapping mismatch")
			}
			matched[oldRef], seenNew[newRef] = true, true
			out = append(out, AccountRefMapping{OldRef: oldRef, NewRef: newRef, Broker: strings.ToLower(strings.TrimSpace(broker))})
		}
	}
	for oldRef := range sourceManifest {
		if !matched[oldRef] {
			if seenNew[oldRef] {
				return nil, errors.New("account rotation orphan alias collision")
			}
			seenNew[oldRef] = true
			out = append(out, AccountRefMapping{OldRef: oldRef, NewRef: oldRef, Orphan: true})
		}
	}
	sort.Slice(out, func(i, j int) bool { return out[i].OldRef < out[j].OldRef })
	return out, nil
}
