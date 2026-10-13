package pricing

import (
	"encoding/json"
	"os"
	"path/filepath"
	"strings"
	"testing"
	"time"
)

func TestN14GOverrideAndFingerprintGenerationAdapterPreservesEffectiveRevision(t *testing.T) {
	source, candidate := t.TempDir(), t.TempDir()
	contract := loadFixtureContract(t)
	oldKey := bytesOf('o')
	newKey := bytesOf('n')
	oldStore, err := NewStore(source, contract, oldKey, func() time.Time { return time.Date(2026, 9, 20, 1, 2, 3, 0, time.UTC) })
	if err != nil {
		t.Fatal(err)
	}
	oldStore.SetKnownAccounts(map[string]string{fixtureAccountRef: "kiwoom"})
	if _, err := oldStore.SavePatch(fixtureAccountRef, "kiwoom", "kiwoom.kr.stock.krx", map[string]string{"/notional_rate": "0.0002"}); err != nil {
		t.Fatal(err)
	}
	wantRevision, err := oldStore.Revision(fixtureAccountRef)
	if err != nil {
		t.Fatal(err)
	}
	newRef := "acct_ABCDEFGHIJKLMNOPQRSTUVWX"
	fingerprint := KeyFingerprint(newKey)
	if !strings.HasPrefix(fingerprint, "sha256:") {
		t.Fatalf("fingerprint=%s", fingerprint)
	}
	if err := PrepareGeneration(source, candidate, map[string]string{fixtureAccountRef: newRef}, "candidate", "fixture-new", fingerprint, time.Date(2026, 9, 20, 2, 3, 4, 0, time.UTC)); err != nil {
		t.Fatal(err)
	}
	store, err := NewStoreForGeneration(candidate, contract, newKey, "candidate", "fixture-new", time.Now)
	if err != nil {
		t.Fatal(err)
	}
	store.SetKnownAccounts(map[string]string{newRef: "kiwoom"})
	overlay, _, err := store.Read(newRef)
	if err != nil || overlay.AccountRef != newRef || len(overlay.Overrides) != 1 {
		t.Fatalf("overlay=%#v err=%v", overlay, err)
	}
	gotRevision, err := store.Revision(newRef)
	if err != nil || gotRevision != wantRevision {
		t.Fatalf("revision=%s want=%s err=%v", gotRevision, wantRevision, err)
	}
	raw, err := os.ReadFile(filepath.Join(candidate, "settings", keyFingerprintFilename))
	if err != nil {
		t.Fatal(err)
	}
	var metadata keyFingerprintMetadata
	if json.Unmarshal(raw, &metadata) != nil || metadata.GenerationID != "candidate" || metadata.KeySelector != "fixture-new" || metadata.Fingerprint != fingerprint || store.WritesLocked() {
		t.Fatalf("metadata=%#v writes_locked=%v", metadata, store.WritesLocked())
	}
}

func TestN14GLegacyFingerprintIsNormalizedWithoutUnlockingWrongKey(t *testing.T) {
	root := t.TempDir()
	contract := loadFixtureContract(t)
	key := bytesOf('f')
	store, err := NewStore(root, contract, key, time.Now)
	if err != nil {
		t.Fatal(err)
	}
	path := filepath.Join(root, "settings", keyFingerprintFilename)
	raw, err := os.ReadFile(path)
	if err != nil {
		t.Fatal(err)
	}
	var metadata keyFingerprintMetadata
	if json.Unmarshal(raw, &metadata) != nil {
		t.Fatal("invalid fixture metadata")
	}
	metadata.Fingerprint = strings.TrimPrefix(metadata.Fingerprint, "sha256:")
	legacy, _ := json.Marshal(metadata)
	if err := os.WriteFile(path, legacy, 0o640); err != nil {
		t.Fatal(err)
	}
	reopened, err := NewStore(root, contract, key, time.Now)
	if err != nil || reopened.WritesLocked() {
		t.Fatalf("reopened=%#v err=%v", reopened, err)
	}
	normalized, err := os.ReadFile(path)
	if err != nil || !strings.Contains(string(normalized), `"fingerprint": "sha256:`) {
		t.Fatalf("normalized=%s err=%v", normalized, err)
	}
	_ = store
}
