package fsutil

import (
	"path/filepath"
	"testing"
)

func TestSyncDir(t *testing.T) {
	if err := SyncDir(t.TempDir()); err != nil {
		t.Fatalf("SyncDir(t.TempDir()) = %v, want nil", err)
	}
}

func TestSyncDirMissingPath(t *testing.T) {
	missing := filepath.Join(t.TempDir(), "missing")
	if err := SyncDir(missing); err == nil {
		t.Fatal("SyncDir on missing directory returned nil")
	}
}
