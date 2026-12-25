package fsutil

import (
	"errors"
	"os"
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

func TestRejectSymlink(t *testing.T) {
	dir := t.TempDir()
	if err := RejectSymlink(filepath.Join(dir, "missing")); err != nil {
		t.Fatalf("missing path rejected: %v", err)
	}
	real := filepath.Join(dir, "real")
	if err := os.Mkdir(real, 0o700); err != nil {
		t.Fatal(err)
	}
	if err := RejectSymlink(real); err != nil {
		t.Fatalf("real dir rejected: %v", err)
	}
	link := filepath.Join(dir, "link")
	if err := os.Symlink(real, link); err != nil {
		t.Skipf("symlink unsupported: %v", err)
	}
	if err := RejectSymlink(link); !errors.Is(err, ErrSymlink) {
		t.Fatalf("RejectSymlink(link) = %v, want ErrSymlink", err)
	}
}

func TestEnsurePrivateDirAndExact(t *testing.T) {
	root := t.TempDir()
	path := filepath.Join(root, "a", "b")
	if err := EnsurePrivateDir(path, 0o750); err != nil {
		t.Fatalf("EnsurePrivateDir = %v", err)
	}
	info, err := os.Lstat(path)
	if err != nil || !info.IsDir() || info.Mode().Perm() != 0o750 {
		t.Fatalf("dir info = %v, %v", info, err)
	}
	if err := EnsureExactPrivateDir(path, 0o700); err == nil {
		t.Fatal("EnsureExactPrivateDir accepted mismatched mode")
	}
	file := filepath.Join(root, "file")
	if err := os.WriteFile(file, []byte("x"), 0o600); err != nil {
		t.Fatal(err)
	}
	if err := EnsurePrivateDir(file, 0o700); !errors.Is(err, ErrNotDirectory) {
		t.Fatalf("EnsurePrivateDir(file) = %v, want ErrNotDirectory", err)
	}
	link := filepath.Join(root, "dirlink")
	if err := os.Symlink(path, link); err != nil {
		t.Skipf("symlink unsupported: %v", err)
	}
	if err := EnsurePrivateDir(link, 0o750); !errors.Is(err, ErrSymlink) {
		t.Fatalf("EnsurePrivateDir(link) = %v, want ErrSymlink", err)
	}
}

func TestEnsurePathNoSymlinks(t *testing.T) {
	root := t.TempDir()
	target := filepath.Join(root, "ledger", "nested")
	if err := EnsurePathNoSymlinks(root, target, 0o750); err != nil {
		t.Fatalf("EnsurePathNoSymlinks = %v", err)
	}
	info, err := os.Lstat(target)
	if err != nil || !info.IsDir() || info.Mode().Perm() != 0o750 {
		t.Fatalf("target info = %v, %v", info, err)
	}
	if err := EnsurePathNoSymlinks(root, filepath.Join(root, "..", "escape"), 0o750); err == nil {
		t.Fatal("escaping target accepted")
	}
	linkTarget := t.TempDir()
	link := filepath.Join(root, "link")
	if err := os.Symlink(linkTarget, link); err != nil {
		t.Skipf("symlink unsupported: %v", err)
	}
	if err := EnsurePathNoSymlinks(root, filepath.Join(link, "child"), 0o750); err == nil {
		t.Fatal("symlink component accepted")
	}
}

func TestReadRegularBounded(t *testing.T) {
	dir := t.TempDir()
	path := filepath.Join(dir, "data")
	if err := os.WriteFile(path, []byte("hello"), 0o600); err != nil {
		t.Fatal(err)
	}
	raw, err := ReadRegularBounded(path, 10)
	if err != nil || string(raw) != "hello" {
		t.Fatalf("ReadRegularBounded = %q, %v", raw, err)
	}
	if _, err := ReadRegularBounded(path, 4); err == nil {
		t.Fatal("oversized file accepted")
	}
	if _, err := ReadRegularBounded(dir, 10); !errors.Is(err, ErrNotRegularFile) {
		t.Fatalf("directory read = %v, want ErrNotRegularFile", err)
	}
	link := filepath.Join(dir, "link")
	if err := os.Symlink(path, link); err != nil {
		t.Skipf("symlink unsupported: %v", err)
	}
	if _, err := ReadRegularBounded(link, 10); !errors.Is(err, ErrNotRegularFile) {
		t.Fatalf("symlink read = %v, want ErrNotRegularFile", err)
	}
}
