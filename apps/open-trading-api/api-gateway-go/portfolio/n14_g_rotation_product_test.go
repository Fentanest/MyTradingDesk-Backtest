package portfolio

import (
	"encoding/json"
	"os"
	"path/filepath"
	"testing"
)

func TestN14GProductRotationWALDrainLSNAndDurablePublish(t *testing.T) {
	root := t.TempDir()
	old := RotationGeneration{ID: "old", KeySelector: "old-secret", KeyFingerprint: "sha256:old", SourceManifestHash: "sha256:manifest"}
	candidate := RotationGeneration{ID: "candidate", KeySelector: "new-secret", KeyFingerprint: "sha256:new", SourceManifestHash: "sha256:manifest"}
	r, err := OpenAccountRefRotation(root, old, candidate)
	if err != nil {
		t.Fatal(err)
	}
	defer r.Close()
	if _, err := OpenAccountRefRotation(root, old, candidate); err == nil {
		t.Fatal("concurrent OS migration lock accepted")
	}
	if err := r.Advance(); err != nil {
		t.Fatal(err)
	}
	oldApplied := map[string]string{}
	lsn, err := r.AppendMutation("acct_old", "acct_new", json.RawMessage(`{"value":"fixture"}`), func(ref string, payload json.RawMessage) error {
		oldApplied[ref] = string(payload)
		return nil
	})
	if err != nil || lsn != 1 || oldApplied["acct_old"] == "" {
		t.Fatalf("lsn=%d applied=%#v err=%v", lsn, oldApplied, err)
	}
	if raw, err := os.ReadFile(filepath.Join(root, "migration.wal.jsonl")); err != nil || len(raw) == 0 {
		t.Fatal("authoritative WAL was not durable")
	}
	candidateApplied := map[string]string{}
	if err := r.ReplayCandidate(func(ref string, payload json.RawMessage) error {
		candidateApplied[ref] = string(payload)
		return nil
	}); err != nil {
		t.Fatal(err)
	}
	if candidateApplied["acct_new"] == "" {
		t.Fatal("candidate did not replay transformed ref")
	}
	for _, phase := range []RotationPhase{RotationCatchingUp, RotationReady, RotationPublished, RotationRetiring} {
		if err := r.Advance(); err != nil || r.state.Phase != phase {
			t.Fatalf("phase=%s state=%s err=%v", phase, r.state.Phase, err)
		}
	}
	if _, err := os.Stat(filepath.Join(root, "active-generation.json")); err != nil {
		t.Fatal(err)
	}
}

func TestN14GProductMappingRejectsMismatchAndPreservesOrphanWithoutFetch(t *testing.T) {
	oldKey := []byte("n14-product-old-key")
	newKey := []byte("n14-product-new-key")
	identity := "in-memory-fixture-account"
	oldRef := opaqueAccountRef(oldKey, "kis", identity)
	orphan := "acct_orphan_fixture"
	mappings, err := BuildAccountRefMappings(oldKey, newKey, map[string][]string{"kis": {identity}}, map[string]bool{oldRef: true, orphan: true})
	if err != nil || len(mappings) != 2 {
		t.Fatalf("mappings=%#v err=%v", mappings, err)
	}
	for _, mapping := range mappings {
		if mapping.OldRef == orphan && (!mapping.Orphan || mapping.NewRef != orphan) {
			t.Fatal("orphan physical ref changed")
		}
	}
	if _, err := BuildAccountRefMappings(oldKey, newKey, map[string][]string{"kis": {"wrong"}}, map[string]bool{oldRef: true}); err == nil {
		t.Fatal("source manifest mismatch accepted")
	}
	collidingOrphan := opaqueAccountRef(newKey, "kis", identity)
	if _, err := BuildAccountRefMappings(oldKey, newKey, map[string][]string{"kis": {identity}}, map[string]bool{oldRef: true, collidingOrphan: true}); err == nil {
		t.Fatal("new alias collision with immutable orphan accepted")
	}
}

func TestN14GProductRollbackPublishesCompatibleForwardGeneration(t *testing.T) {
	root := t.TempDir()
	old := RotationGeneration{ID: "old", KeySelector: "old-secret", KeyFingerprint: "sha256:old", SourceManifestHash: "sha256:manifest"}
	candidate := RotationGeneration{ID: "candidate", KeySelector: "new-secret", KeyFingerprint: "sha256:new", SourceManifestHash: "sha256:manifest"}
	rotation, err := OpenAccountRefRotation(root, old, candidate)
	if err != nil {
		t.Fatal(err)
	}
	for step := 0; step < 4; step++ {
		if err := rotation.Advance(); err != nil {
			t.Fatal(err)
		}
	}
	if err := rotation.PublishForwardCompatibility(old); err == nil {
		t.Fatal("rollback pointed at old physical generation")
	}
	forward := RotationGeneration{ID: "compat-forward", KeySelector: "compat-secret", KeyFingerprint: "sha256:compat", SourceManifestHash: candidate.SourceManifestHash, AppliedLSN: candidate.AppliedLSN}
	if err := rotation.PublishForwardCompatibility(forward); err != nil {
		t.Fatal(err)
	}
	if err := rotation.Close(); err != nil {
		t.Fatal(err)
	}
	resumed, err := ResumeAccountRefRotation(root)
	if err != nil {
		t.Fatal(err)
	}
	defer resumed.Close()
	if resumed.State().Candidate.ID != forward.ID {
		t.Fatalf("candidate=%#v", resumed.State().Candidate)
	}
	pointer, err := readActiveGenerationPointer(root)
	if err != nil || pointer.ID != forward.ID || pointer.ID == old.ID {
		t.Fatalf("pointer=%#v err=%v", pointer, err)
	}
}
