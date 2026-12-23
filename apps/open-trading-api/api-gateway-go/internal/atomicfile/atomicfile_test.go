package atomicfile

import (
	"encoding/json"
	"errors"
	"os"
	"path/filepath"
	"strings"
	"testing"
)

func restoreHooks(t *testing.T) {
	t.Helper()
	origSyncFile := syncFile
	origRenameFile := renameFile
	origSyncDirFunc := syncDirFunc
	t.Cleanup(func() {
		syncFile = origSyncFile
		renameFile = origRenameFile
		syncDirFunc = origSyncDirFunc
	})
}

func assertNoTempFiles(t *testing.T, dir string) {
	t.Helper()
	entries, err := os.ReadDir(dir)
	if err != nil {
		t.Fatalf("read dir %s: %v", dir, err)
	}
	for _, entry := range entries {
		if strings.HasSuffix(entry.Name(), ".tmp") {
			t.Fatalf("temp file left behind: %s", entry.Name())
		}
	}
}

func TestWriteFileCreatesAndOverwrites(t *testing.T) {
	restoreHooks(t)
	dir := t.TempDir()
	path := filepath.Join(dir, "state.json")

	if err := WriteFile(path, []byte("first"), Options{}); err != nil {
		t.Fatalf("create: %v", err)
	}
	if raw, err := os.ReadFile(path); err != nil || string(raw) != "first" {
		t.Fatalf("read after create = %q, %v", raw, err)
	}
	if err := WriteFile(path, []byte("second"), Options{Mode: 0o640}); err != nil {
		t.Fatalf("overwrite: %v", err)
	}
	if raw, err := os.ReadFile(path); err != nil || string(raw) != "second" {
		t.Fatalf("read after overwrite = %q, %v", raw, err)
	}
	assertNoTempFiles(t, dir)
}

func TestWriteFilePreservesPermissions(t *testing.T) {
	restoreHooks(t)
	for _, mode := range []os.FileMode{0o600, 0o640, 0o644} {
		dir := t.TempDir()
		path := filepath.Join(dir, "perm.bin")
		if err := WriteFile(path, []byte("x"), Options{Mode: mode}); err != nil {
			t.Fatalf("mode %o: %v", mode, err)
		}
		info, err := os.Stat(path)
		if err != nil {
			t.Fatalf("stat mode %o: %v", mode, err)
		}
		if perm := info.Mode().Perm(); perm != mode {
			t.Fatalf("mode %o: perm = %o, want %o", mode, perm, mode)
		}
		assertNoTempFiles(t, dir)
	}
}

func TestWriteFileHookOrder(t *testing.T) {
	restoreHooks(t)
	dir := t.TempDir()
	path := filepath.Join(dir, "ordered.json")
	var order []string
	syncFile = func(f *os.File) error {
		order = append(order, "syncFile")
		return f.Sync()
	}
	renameFile = func(oldPath, newPath string) error {
		order = append(order, "renameFile")
		return os.Rename(oldPath, newPath)
	}
	syncDirFunc = func(d string) error {
		order = append(order, "syncDirFunc")
		return SyncDir(d)
	}
	if err := WriteFile(path, []byte("ok"), Options{SyncDir: true}); err != nil {
		t.Fatalf("WriteFile: %v", err)
	}
	want := []string{"syncFile", "renameFile", "syncDirFunc"}
	if len(order) != len(want) {
		t.Fatalf("order = %v, want %v", order, want)
	}
	for i := range want {
		if order[i] != want[i] {
			t.Fatalf("order = %v, want %v", order, want)
		}
	}
	assertNoTempFiles(t, dir)
}

func TestWriteFileSyncFailureKeepsOriginal(t *testing.T) {
	restoreHooks(t)
	dir := t.TempDir()
	path := filepath.Join(dir, "keep.txt")
	if err := os.WriteFile(path, []byte("original"), 0o640); err != nil {
		t.Fatal(err)
	}
	renameCalled := false
	syncDirCalled := false
	syncFile = func(*os.File) error { return errors.New("sync boom") }
	renameFile = func(oldPath, newPath string) error {
		renameCalled = true
		return os.Rename(oldPath, newPath)
	}
	syncDirFunc = func(string) error {
		syncDirCalled = true
		return nil
	}
	err := WriteFile(path, []byte("replacement"), Options{SyncDir: true})
	if err == nil || !strings.Contains(err.Error(), "sync boom") {
		t.Fatalf("err = %v, want sync boom", err)
	}
	if renameCalled {
		t.Fatal("renameFile called after syncFile failure")
	}
	if syncDirCalled {
		t.Fatal("syncDirFunc called after syncFile failure")
	}
	raw, readErr := os.ReadFile(path)
	if readErr != nil || string(raw) != "original" {
		t.Fatalf("original file = %q, %v", raw, readErr)
	}
	assertNoTempFiles(t, dir)
}

func TestWriteFileRenameFailureCleansTemp(t *testing.T) {
	restoreHooks(t)
	dir := t.TempDir()
	target := filepath.Join(dir, "target-is-dir")
	if err := os.Mkdir(target, 0o750); err != nil {
		t.Fatal(err)
	}
	err := WriteFile(target, []byte("data"), Options{})
	if err == nil {
		t.Fatal("WriteFile over directory succeeded")
	}
	assertNoTempFiles(t, dir)
}

func TestWriteFileMkdirAll(t *testing.T) {
	restoreHooks(t)
	root := t.TempDir()
	dir := filepath.Join(root, "a", "b")
	path := filepath.Join(dir, "nested.json")
	err := WriteFile(path, []byte("nested"), Options{MkdirAll: true, DirMode: 0o700, Mode: 0o640})
	if err != nil {
		t.Fatalf("WriteFile: %v", err)
	}
	info, err := os.Stat(dir)
	if err != nil {
		t.Fatalf("stat dir: %v", err)
	}
	if info.Mode().Perm() != 0o700 {
		t.Fatalf("dir perm = %o, want 700", info.Mode().Perm())
	}
	raw, err := os.ReadFile(path)
	if err != nil || string(raw) != "nested" {
		t.Fatalf("read = %q, %v", raw, err)
	}
	assertNoTempFiles(t, dir)
}

func TestWriteFileDefaultOptions(t *testing.T) {
	restoreHooks(t)
	dir := t.TempDir()
	path := filepath.Join(dir, "default.txt")
	if err := WriteFile(path, []byte("d"), Options{}); err != nil {
		t.Fatalf("WriteFile: %v", err)
	}
	info, err := os.Stat(path)
	if err != nil {
		t.Fatal(err)
	}
	if info.Mode().Perm() != 0o640 {
		t.Fatalf("default mode = %o, want 640", info.Mode().Perm())
	}
	assertNoTempFiles(t, dir)
}

func TestWriteJSONWriters(t *testing.T) {
	restoreHooks(t)
	dir := t.TempDir()
	value := map[string]any{"b": 1, "a": "x"}

	compactPath := filepath.Join(dir, "compact.json")
	if err := WriteJSON(compactPath, value, Options{}); err != nil {
		t.Fatalf("WriteJSON: %v", err)
	}
	raw, err := os.ReadFile(compactPath)
	if err != nil {
		t.Fatal(err)
	}
	var decoded map[string]any
	if err := json.Unmarshal(raw, &decoded); err != nil || decoded["a"] != "x" {
		t.Fatalf("compact JSON = %q, err=%v", raw, err)
	}
	if strings.Contains(string(raw), "\n") {
		t.Fatalf("compact JSON unexpectedly has newline: %q", raw)
	}

	indentNoNL := filepath.Join(dir, "indent-no-nl.json")
	if err := WriteJSONIndent(indentNoNL, value, false, Options{Mode: 0o644}); err != nil {
		t.Fatalf("WriteJSONIndent(no newline): %v", err)
	}
	raw, err = os.ReadFile(indentNoNL)
	if err != nil {
		t.Fatal(err)
	}
	if strings.HasSuffix(string(raw), "\n") {
		t.Fatalf("unexpected trailing newline: %q", raw)
	}
	if !strings.Contains(string(raw), "\n  ") {
		t.Fatalf("not indented: %q", raw)
	}

	indentNL := filepath.Join(dir, "indent-nl.json")
	if err := WriteJSONIndent(indentNL, value, true, Options{Mode: 0o640}); err != nil {
		t.Fatalf("WriteJSONIndent(newline): %v", err)
	}
	raw, err = os.ReadFile(indentNL)
	if err != nil {
		t.Fatal(err)
	}
	if !strings.HasSuffix(string(raw), "\n") {
		t.Fatalf("missing trailing newline: %q", raw)
	}

	info, err := os.Stat(indentNL)
	if err != nil {
		t.Fatal(err)
	}
	if info.Mode().Perm() != 0o640 {
		t.Fatalf("indent mode = %o, want 640", info.Mode().Perm())
	}
	assertNoTempFiles(t, dir)
}

func TestSyncDirAndBestEffort(t *testing.T) {
	restoreHooks(t)
	dir := t.TempDir()
	if err := SyncDir(dir); err != nil {
		t.Fatalf("SyncDir: %v", err)
	}
	if err := SyncDir(filepath.Join(dir, "missing")); err == nil {
		t.Fatal("SyncDir on missing directory succeeded")
	}

	syncDirFunc = func(string) error { return errors.New("dir sync boom") }
	path := filepath.Join(dir, "best-effort.txt")
	if err := WriteFile(path, []byte("written"), Options{SyncDir: true, SyncDirBestEffort: true}); err != nil {
		t.Fatalf("best effort should ignore sync failure: %v", err)
	}
	if raw, err := os.ReadFile(path); err != nil || string(raw) != "written" {
		t.Fatalf("read = %q, %v", raw, err)
	}
	strictPath := filepath.Join(dir, "strict.txt")
	if err := WriteFile(strictPath, []byte("strict"), Options{SyncDir: true}); err == nil || !strings.Contains(err.Error(), "dir sync boom") {
		t.Fatalf("strict SyncDir err = %v, want dir sync boom", err)
	}
	if raw, err := os.ReadFile(strictPath); err != nil || string(raw) != "strict" {
		t.Fatalf("strict file should still be renamed: %q, %v", raw, err)
	}
	assertNoTempFiles(t, dir)
}
