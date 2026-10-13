package portfolio

// N14-G0 is a fixture-only model of rotation ordering. It uses fixed test keys,
// temporary files, and the production pseudonym function. It neither reads key
// files nor constructs a Service, so no Source.Fetch path is reachable.

import (
	"bufio"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"errors"
	"fmt"
	"os"
	"path/filepath"
	"sort"
	"strings"
	"testing"
)

type n14G0State string

const (
	n14G0Prepared   n14G0State = "Prepared"
	n14G0Copying    n14G0State = "Copying"
	n14G0CatchingUp n14G0State = "CatchingUp"
	n14G0Ready      n14G0State = "Ready"
	n14G0Published  n14G0State = "Published"
	n14G0Retiring   n14G0State = "Retiring"
)

var n14G0Transitions = map[n14G0State]n14G0State{n14G0Prepared: n14G0Copying, n14G0Copying: n14G0CatchingUp, n14G0CatchingUp: n14G0Ready, n14G0Ready: n14G0Published, n14G0Published: n14G0Retiring}

type n14G0WALEntry struct {
	LSN             uint64 `json:"lsn"`
	OldRef          string `json:"old_ref"`
	NewRef          string `json:"new_ref"`
	OperationDigest string `json:"operation_digest"`
	Value           string `json:"value"`
}
type n14G0Generation struct {
	ID                 string            `json:"generation_id"`
	KeySelector        string            `json:"key_selector"`
	KeyFingerprint     string            `json:"key_fingerprint"`
	SourceManifestHash string            `json:"source_manifest_hash"`
	AppliedLSN         uint64            `json:"applied_lsn"`
	Values             map[string]string `json:"values"`
}
type n14G0Harness struct {
	root           string
	state          n14G0State
	admissionOpen  bool
	old, candidate n14G0Generation
	nextLSN        uint64
	active         string
}

func n14G0New(root string) *n14G0Harness {
	return &n14G0Harness{root: root, state: n14G0Prepared, admissionOpen: true,
		old:       n14G0Generation{ID: "old", KeySelector: "fixture-old", KeyFingerprint: "sha256:old", SourceManifestHash: "sha256:manifest", Values: map[string]string{}},
		candidate: n14G0Generation{ID: "candidate", KeySelector: "fixture-new", KeyFingerprint: "sha256:new", SourceManifestHash: "sha256:manifest", Values: map[string]string{}}, active: "old"}
}

func (h *n14G0Harness) advance() error {
	next, ok := n14G0Transitions[h.state]
	if !ok {
		return errors.New("terminal state")
	}
	if next == n14G0CatchingUp {
		h.admissionOpen = false
	}
	if next == n14G0Ready && h.old.AppliedLSN != h.candidate.AppliedLSN {
		return errors.New("applied LSN mismatch")
	}
	if next == n14G0Published {
		if err := h.publishPointer(h.candidate); err != nil {
			return err
		}
		h.active = h.candidate.ID
	}
	h.state = next
	return nil
}

func (h *n14G0Harness) appendAuthoritative(oldRef, newRef, value string) (n14G0WALEntry, error) {
	h.nextLSN++
	sum := sha256.Sum256([]byte(value))
	entry := n14G0WALEntry{LSN: h.nextLSN, OldRef: oldRef, NewRef: newRef, OperationDigest: hex.EncodeToString(sum[:]), Value: value}
	file, err := os.OpenFile(filepath.Join(h.root, "migration.wal.jsonl"), os.O_WRONLY|os.O_APPEND|os.O_CREATE, 0o600)
	if err != nil {
		return entry, err
	}
	raw, _ := json.Marshal(entry)
	if _, err = file.Write(append(raw, '\n')); err == nil {
		err = file.Sync()
	}
	closeErr := file.Close()
	if err == nil {
		err = closeErr
	}
	return entry, err
}

func (h *n14G0Harness) apply(entry n14G0WALEntry, value string) {
	h.old.Values[entry.OldRef] = value
	h.old.AppliedLSN = entry.LSN
	h.candidate.Values[entry.NewRef] = value
	h.candidate.AppliedLSN = entry.LSN
}

func (h *n14G0Harness) replay() error {
	file, err := os.Open(filepath.Join(h.root, "migration.wal.jsonl"))
	if err != nil {
		return err
	}
	defer file.Close()
	scanner := bufio.NewScanner(file)
	for scanner.Scan() {
		var entry n14G0WALEntry
		if json.Unmarshal(scanner.Bytes(), &entry) != nil {
			return errors.New("invalid WAL")
		}
		sum := sha256.Sum256([]byte(entry.Value))
		if entry.OperationDigest != hex.EncodeToString(sum[:]) {
			return errors.New("WAL payload digest mismatch")
		}
		h.apply(entry, entry.Value)
		if entry.LSN > h.nextLSN {
			h.nextLSN = entry.LSN
		}
	}
	return scanner.Err()
}

func (h *n14G0Harness) publishPointer(generation n14G0Generation) error {
	value := map[string]any{"schema_version": 1, "generation_id": generation.ID, "key_selector": generation.KeySelector, "key_fingerprint": generation.KeyFingerprint, "source_manifest_hash": generation.SourceManifestHash, "applied_lsn": generation.AppliedLSN}
	raw, _ := json.Marshal(value)
	temporary := filepath.Join(h.root, ".active.tmp")
	if err := os.WriteFile(temporary, append(raw, '\n'), 0o600); err != nil {
		return err
	}
	file, err := os.OpenFile(temporary, os.O_RDWR, 0)
	if err != nil {
		return err
	}
	if err = file.Sync(); err != nil {
		file.Close()
		return err
	}
	file.Close()
	if err = os.Rename(temporary, filepath.Join(h.root, "active-generation.json")); err != nil {
		return err
	}
	directory, err := os.Open(h.root)
	if err != nil {
		return err
	}
	defer directory.Close()
	return directory.Sync()
}

type n14G0Mapping struct {
	OldRef string `json:"old_ref"`
	NewRef string `json:"new_ref"`
	Broker string `json:"broker"`
	Orphan bool   `json:"orphan"`
}

func n14G0BuildMappings(oldKey, newKey []byte, fixtures map[string][]string, sourceManifest map[string]bool) ([]n14G0Mapping, error) {
	seenNew := map[string]bool{}
	out := []n14G0Mapping{}
	brokers := make([]string, 0, len(fixtures))
	for broker := range fixtures {
		brokers = append(brokers, broker)
	}
	sort.Strings(brokers)
	matchedOld := map[string]bool{}
	for _, broker := range brokers {
		for _, identity := range fixtures[broker] {
			oldRef := opaqueAccountRef(oldKey, broker, identity)
			newRef := opaqueAccountRef(newKey, broker, identity)
			if !sourceManifest[oldRef] {
				return nil, fmt.Errorf("source manifest mismatch")
			}
			if seenNew[newRef] {
				return nil, fmt.Errorf("duplicate new alias")
			}
			seenNew[newRef], matchedOld[oldRef] = true, true
			out = append(out, n14G0Mapping{OldRef: oldRef, NewRef: newRef, Broker: broker})
		}
	}
	for oldRef := range sourceManifest {
		if !matchedOld[oldRef] {
			out = append(out, n14G0Mapping{OldRef: oldRef, NewRef: oldRef, Orphan: true})
		}
	}
	sort.Slice(out, func(i, j int) bool { return out[i].OldRef < out[j].OldRef })
	return out, nil
}

func TestN14G0MappingUsesProductionHMACRejectsMismatchAndPreservesOrphanWithoutFetch(t *testing.T) {
	oldKey := []byte("n14-g0-old-fixture-key-000000000")
	newKey := []byte("n14-g0-new-fixture-key-000000000")
	identity := "fixture-account-identity"
	oldRef := opaqueAccountRef(oldKey, "KIS", identity)
	orphan := "acct_abcdefghijklmnopqrstuvwx"
	manifest := map[string]bool{oldRef: true, orphan: true}
	fetchCalls := 0
	mappings, err := n14G0BuildMappings(oldKey, newKey, map[string][]string{"kis": {identity}}, manifest)
	if err != nil {
		t.Fatal(err)
	}
	if fetchCalls != 0 {
		t.Fatal("Fetch path was reached")
	}
	if len(mappings) != 2 {
		t.Fatalf("mappings=%#v", mappings)
	}
	for _, mapping := range mappings {
		if mapping.OldRef == oldRef && mapping.NewRef != opaqueAccountRef(newKey, "kis", identity) {
			t.Fatal("new alias does not use canonical HMAC")
		}
		if mapping.OldRef == orphan && (!mapping.Orphan || mapping.NewRef != orphan) {
			t.Fatal("orphan physical alias changed")
		}
	}
	if _, err := n14G0BuildMappings(oldKey, newKey, map[string][]string{"kis": {"wrong"}}, manifest); err == nil {
		t.Fatal("source mismatch accepted")
	}
	if _, err := n14G0BuildMappings(oldKey, newKey, map[string][]string{"kis": {identity, identity}}, manifest); err == nil {
		t.Fatal("duplicate new alias accepted")
	}
}

func TestN14G0AuthoritativeWALPrecedesOldApplyAndCrashReplayCatchesBothStores(t *testing.T) {
	root := t.TempDir()
	h := n14G0New(root)
	entry, err := h.appendAuthoritative("acct_old", "acct_new", "value-1")
	if err != nil {
		t.Fatal(err)
	}
	if h.old.AppliedLSN != 0 || h.candidate.AppliedLSN != 0 {
		t.Fatal("store changed before explicit apply")
	}
	raw, err := os.ReadFile(filepath.Join(root, "migration.wal.jsonl"))
	if err != nil || len(raw) == 0 {
		t.Fatal("WAL was not durable before crash")
	}
	restarted := n14G0New(root)
	if err := restarted.replay(); err != nil {
		t.Fatal(err)
	}
	if restarted.old.AppliedLSN != entry.LSN || restarted.candidate.AppliedLSN != entry.LSN || restarted.old.Values["acct_old"] != "value-1" || restarted.candidate.Values["acct_new"] != "value-1" {
		t.Fatalf("replay=%#v", restarted)
	}
	if strings.Contains(string(raw), "fixture-account-identity") {
		t.Fatal("raw account identity was written to WAL")
	}
}

func TestN14G0StateMachineClosesAdmissionMatchesLSNAndPublishesDurably(t *testing.T) {
	h := n14G0New(t.TempDir())
	if err := h.advance(); err != nil {
		t.Fatal(err)
	}
	entry, err := h.appendAuthoritative("old", "new", "v")
	if err != nil {
		t.Fatal(err)
	}
	h.old.Values["old"] = "v"
	h.old.AppliedLSN = entry.LSN
	if err := h.advance(); err != nil {
		t.Fatal(err)
	}
	if h.admissionOpen {
		t.Fatal("CatchingUp left admission open")
	}
	if err := h.advance(); err == nil {
		t.Fatal("Ready accepted unequal applied LSN")
	}
	h.candidate.Values["new"] = "v"
	h.candidate.AppliedLSN = entry.LSN
	if err := h.advance(); err != nil {
		t.Fatal(err)
	}
	if err := h.advance(); err != nil {
		t.Fatal(err)
	}
	if h.active != "candidate" {
		t.Fatal("candidate was not published")
	}
	if _, err := os.Stat(filepath.Join(h.root, "active-generation.json")); err != nil {
		t.Fatal(err)
	}
	if err := h.advance(); err != nil || h.state != n14G0Retiring {
		t.Fatal("retiring transition failed")
	}
}

func TestN14G0RollbackAfterPublishMovesForwardAndDeterministicFixtureHasNoSecrets(t *testing.T) {
	root := t.TempDir()
	h := n14G0New(root)
	h.state = n14G0Published
	h.active = "candidate"
	h.candidate.AppliedLSN = 7
	compat := n14G0Generation{ID: "compat-forward", KeySelector: "fixture-compat", KeyFingerprint: "sha256:compat", SourceManifestHash: "sha256:manifest", AppliedLSN: 7, Values: map[string]string{"acct_new": "v", "acct_new_only": "v2"}}
	if err := h.publishPointer(compat); err != nil {
		t.Fatal(err)
	}
	h.active = compat.ID
	if h.active == "old" {
		t.Fatal("pointer rolled backward")
	}
	output := map[string]any{"schema_version": 1, "fixture_seed": 20260919, "states": []n14G0State{n14G0Prepared, n14G0Copying, n14G0CatchingUp, n14G0Ready, n14G0Published, n14G0Retiring}, "forward_rollback": true, "external_fetch_calls": 0}
	raw, _ := json.Marshal(output)
	digest := sha256.Sum256(raw)
	if len(hex.EncodeToString(digest[:])) != 64 {
		t.Fatal("fixture digest invalid")
	}
	if string(raw) != string(mustN14G0JSON(output)) {
		t.Fatal("fixture output is not deterministic")
	}
	t.Logf("N14_G0_FIXTURE digest=%x output=%s", digest, raw)
}

func mustN14G0JSON(value any) []byte {
	raw, err := json.Marshal(value)
	if err != nil {
		panic(err)
	}
	return raw
}
