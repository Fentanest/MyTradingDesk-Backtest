package atomicfile

import (
	"encoding/json"
	"errors"
	"os"
	"path/filepath"
	"reflect"
	"strings"
	"testing"
)

func listDir(t *testing.T, dir string) []string {
	t.Helper()
	entries, err := os.ReadDir(dir)
	if err != nil {
		t.Fatalf("ReadDir(%s): %v", dir, err)
	}
	names := make([]string, 0, len(entries))
	for _, entry := range entries {
		names = append(names, entry.Name())
	}
	return names
}

func assertOnlyEntry(t *testing.T, dir string, allowed ...string) {
	t.Helper()
	names := listDir(t, dir)
	allowedSet := map[string]bool{}
	for _, name := range allowed {
		allowedSet[name] = true
	}
	for _, name := range names {
		if !allowedSet[name] {
			t.Fatalf("unexpected leftover temp/entry in %s: %q (all entries: %v)", dir, name, names)
		}
	}
	if len(names) != len(allowed) {
		t.Fatalf("entries in %s = %v, want only %v", dir, names, allowed)
	}
}

func restoreHooks(t *testing.T) {
	t.Helper()
	origSyncFile, origRenameFile, origSyncDirFunc := syncFile, renameFile, syncDirFunc
	t.Cleanup(func() {
		syncFile, renameFile, syncDirFunc = origSyncFile, origRenameFile, origSyncDirFunc
	})
}

func TestWriteFileCreatesAndOverwrites(t *testing.T) {
	restoreHooks(t)
	dir := t.TempDir()
	path := filepath.Join(dir, "data.json")

	if err := WriteFile(path, []byte("first"), Options{}); err != nil {
		t.Fatalf("WriteFile create: %v", err)
	}
	raw, err := os.ReadFile(path)
	if err != nil || string(raw) != "first" {
		t.Fatalf("read created = %q, %v; want first", raw, err)
	}
	info, err := os.Stat(path)
	if err != nil {
		t.Fatalf("stat: %v", err)
	}
	if info.Mode().Perm() != 0o640 {
		t.Fatalf("default mode = %#o, want 0640", info.Mode().Perm())
	}

	if err := WriteFile(path, []byte("second"), Options{Mode: 0o600}); err != nil {
		t.Fatalf("WriteFile overwrite: %v", err)
	}
	raw, err = os.ReadFile(path)
	if err != nil || string(raw) != "second" {
		t.Fatalf("read overwritten = %q, %v; want second", raw, err)
	}
	info, err = os.Stat(path)
	if err != nil {
		t.Fatalf("stat overwritten: %v", err)
	}
	if info.Mode().Perm() != 0o600 {
		t.Fatalf("overwritten mode = %#o, want 0600", info.Mode().Perm())
	}
	assertOnlyEntry(t, dir, "data.json")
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
	assertOnlyEntry(t, dir, "default.txt")
}

func TestWriteFilePreservesExactModes(t *testing.T) {
	restoreHooks(t)
	dir := t.TempDir()
	for _, mode := range []os.FileMode{0o600, 0o640, 0o644} {
		path := filepath.Join(dir, "mode-"+mode.String()+".json")
		if err := WriteFile(path, []byte("x"), Options{Mode: mode}); err != nil {
			t.Fatalf("WriteFile mode %#o: %v", mode, err)
		}
		info, err := os.Stat(path)
		if err != nil {
			t.Fatalf("stat mode %#o: %v", mode, err)
		}
		if info.Mode().Perm() != mode {
			t.Fatalf("perm = %#o, want %#o", info.Mode().Perm(), mode)
		}
	}
	if entries := listDir(t, dir); len(entries) != 3 {
		t.Fatalf("entries = %v, want 3 files and no temp leftovers", entries)
	}
}

func TestWriteFileHookOrderSyncRenameSyncDir(t *testing.T) {
	restoreHooks(t)
	dir := t.TempDir()
	path := filepath.Join(dir, "ordered.json")

	var events []string
	syncFile = func(f *os.File) error {
		events = append(events, "syncFile")
		return f.Sync()
	}
	renameFile = func(oldPath, newPath string) error {
		events = append(events, "renameFile")
		return os.Rename(oldPath, newPath)
	}
	syncDirFunc = func(target string) error {
		events = append(events, "syncDirFunc")
		if target != dir {
			t.Fatalf("syncDirFunc dir = %q, want %q", target, dir)
		}
		return SyncDir(target)
	}

	if err := WriteFile(path, []byte("payload"), Options{TempPattern: ".ordered-*.tmp", SyncDir: true}); err != nil {
		t.Fatalf("WriteFile: %v", err)
	}
	want := []string{"syncFile", "renameFile", "syncDirFunc"}
	if !reflect.DeepEqual(events, want) {
		t.Fatalf("hook order = %v, want %v", events, want)
	}
	raw, err := os.ReadFile(path)
	if err != nil || string(raw) != "payload" {
		t.Fatalf("read = %q, %v; want payload", raw, err)
	}
	assertOnlyEntry(t, dir, "ordered.json")
}

func TestWriteFileSyncDirSkippedWhenNotRequested(t *testing.T) {
	restoreHooks(t)
	dir := t.TempDir()
	path := filepath.Join(dir, "nosync.json")

	called := false
	syncDirFunc = func(string) error {
		called = true
		return nil
	}
	if err := WriteFile(path, []byte("x"), Options{}); err != nil {
		t.Fatalf("WriteFile: %v", err)
	}
	if called {
		t.Fatal("syncDirFunc called although SyncDir is false")
	}
	assertOnlyEntry(t, dir, "nosync.json")
}

func TestWriteFileSyncFailurePreservesTargetAndRemovesTemp(t *testing.T) {
	restoreHooks(t)
	dir := t.TempDir()
	path := filepath.Join(dir, "keep.json")
	if err := os.WriteFile(path, []byte("old"), 0o600); err != nil {
		t.Fatal(err)
	}

	syncFile = func(*os.File) error { return errors.New("sync refused") }
	renameCalls := 0
	renameFile = func(oldPath, newPath string) error {
		renameCalls++
		return os.Rename(oldPath, newPath)
	}

	err := WriteFile(path, []byte("new"), Options{TempPattern: ".syncfail-*.tmp", SyncDir: true})
	if err == nil || !strings.Contains(err.Error(), "sync refused") {
		t.Fatalf("err = %v, want sync failure", err)
	}
	if renameCalls != 0 {
		t.Fatalf("renameFile called %d times after sync failure", renameCalls)
	}
	raw, readErr := os.ReadFile(path)
	if readErr != nil || string(raw) != "old" {
		t.Fatalf("existing target changed: %q, %v", raw, readErr)
	}
	assertOnlyEntry(t, dir, "keep.json")
}

func TestWriteFileRenameFailureRemovesTemp(t *testing.T) {
	restoreHooks(t)
	dir := t.TempDir()
	target := filepath.Join(dir, "target-dir")
	if err := os.Mkdir(target, 0o750); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(target, "inner"), []byte("keep"), 0o600); err != nil {
		t.Fatal(err)
	}

	err := WriteFile(target, []byte("new"), Options{TempPattern: ".renamefail-*.tmp", SyncDir: true})
	if err == nil {
		t.Fatal("WriteFile over a directory unexpectedly succeeded")
	}
	info, statErr := os.Stat(target)
	if statErr != nil || !info.IsDir() {
		t.Fatalf("target directory was replaced: info=%v err=%v", info, statErr)
	}
	raw, readErr := os.ReadFile(filepath.Join(target, "inner"))
	if readErr != nil || string(raw) != "keep" {
		t.Fatalf("existing target contents changed: %q, %v", raw, readErr)
	}
	assertOnlyEntry(t, dir, "target-dir")
}

func TestWriteFileSyncDirErrorAndBestEffort(t *testing.T) {
	restoreHooks(t)
	dir := t.TempDir()
	path := filepath.Join(dir, "best.json")

	syncDirFunc = func(string) error { return errors.New("dir sync failed") }

	err := WriteFile(path, []byte("ok"), Options{SyncDir: true})
	if err == nil || !strings.Contains(err.Error(), "dir sync failed") {
		t.Fatalf("strict sync dir err = %v, want dir sync failed", err)
	}
	raw, readErr := os.ReadFile(path)
	if readErr != nil || string(raw) != "ok" {
		t.Fatalf("strict rename result missing: %q, %v", raw, readErr)
	}

	if err := WriteFile(path, []byte("ok2"), Options{SyncDir: true, SyncDirBestEffort: true}); err != nil {
		t.Fatalf("best-effort sync dir returned error: %v", err)
	}
	raw, readErr = os.ReadFile(path)
	if readErr != nil || string(raw) != "ok2" {
		t.Fatalf("best-effort rename result missing: %q, %v", raw, readErr)
	}
	assertOnlyEntry(t, dir, "best.json")
}

func TestWriteFileMkdirAllAndDirMode(t *testing.T) {
	restoreHooks(t)
	root := t.TempDir()
	nested := filepath.Join(root, "a", "b")
	path := filepath.Join(nested, "file.json")

	if err := WriteFile(path, []byte("x"), Options{}); err == nil {
		t.Fatal("WriteFile without MkdirAll unexpectedly succeeded on missing directory")
	}

	if err := WriteFile(path, []byte("x"), Options{MkdirAll: true, DirMode: 0o750}); err != nil {
		t.Fatalf("WriteFile MkdirAll: %v", err)
	}
	info, err := os.Stat(nested)
	if err != nil {
		t.Fatalf("stat nested dir: %v", err)
	}
	if info.Mode().Perm() != 0o750 {
		t.Fatalf("dir perm = %#o, want 0750", info.Mode().Perm())
	}
	assertOnlyEntry(t, nested, "file.json")

	nested700 := filepath.Join(root, "private", "dir")
	if err := WriteFile(filepath.Join(nested700, "file.json"), []byte("x"), Options{MkdirAll: true, DirMode: 0o700}); err != nil {
		t.Fatalf("WriteFile MkdirAll 0700: %v", err)
	}
	info, err = os.Stat(nested700)
	if err != nil {
		t.Fatalf("stat 0700 dir: %v", err)
	}
	if info.Mode().Perm() != 0o700 {
		t.Fatalf("private dir perm = %#o, want 0700", info.Mode().Perm())
	}
}

func TestWriteJSONAndWriteJSONIndent(t *testing.T) {
	restoreHooks(t)
	dir := t.TempDir()
	value := map[string]any{"b": 2, "a": 1}

	compact := filepath.Join(dir, "compact.json")
	if err := WriteJSON(compact, value, Options{Mode: 0o640}); err != nil {
		t.Fatalf("WriteJSON: %v", err)
	}
	raw, err := os.ReadFile(compact)
	if err != nil {
		t.Fatal(err)
	}
	wantCompact := `{"a":1,"b":2}`
	if string(raw) != wantCompact {
		t.Fatalf("compact = %q, want %q", raw, wantCompact)
	}
	var decoded map[string]any
	if err := json.Unmarshal(raw, &decoded); err != nil {
		t.Fatalf("compact JSON invalid: %v", err)
	}

	indented := filepath.Join(dir, "indented.json")
	if err := WriteJSONIndent(indented, value, true, Options{}); err != nil {
		t.Fatalf("WriteJSONIndent newline: %v", err)
	}
	raw, err = os.ReadFile(indented)
	if err != nil {
		t.Fatal(err)
	}
	wantIndented := "{\n  \"a\": 1,\n  \"b\": 2\n}\n"
	if string(raw) != wantIndented {
		t.Fatalf("indented+newline = %q, want %q", raw, wantIndented)
	}

	noNewline := filepath.Join(dir, "indented-no-newline.json")
	if err := WriteJSONIndent(noNewline, value, false, Options{}); err != nil {
		t.Fatalf("WriteJSONIndent no newline: %v", err)
	}
	raw, err = os.ReadFile(noNewline)
	if err != nil {
		t.Fatal(err)
	}
	wantNoNewline := strings.TrimSuffix(wantIndented, "\n")
	if string(raw) != wantNoNewline {
		t.Fatalf("indented no newline = %q, want %q", raw, wantNoNewline)
	}
	assertOnlyEntry(t, dir, "compact.json", "indented.json", "indented-no-newline.json")
}

func TestWriteJSONMarshalErrorLeavesNoFile(t *testing.T) {
	restoreHooks(t)
	dir := t.TempDir()
	path := filepath.Join(dir, "bad.json")
	if err := WriteJSON(path, make(chan int), Options{}); err == nil {
		t.Fatal("WriteJSON of channel unexpectedly succeeded")
	}
	if entries := listDir(t, dir); len(entries) != 0 {
		t.Fatalf("leftover entries after marshal error: %v", entries)
	}
}

func TestPresetOptions(t *testing.T) {
	private := PrivateOptions(".tmp-*")
	if private.Mode != 0o600 || private.TempPattern != ".tmp-*" || !private.SyncDir || private.MkdirAll {
		t.Fatalf("PrivateOptions = %#v", private)
	}
	exact := ExactFileOptions(0o640, ".calendar-*.tmp")
	if exact.Mode != 0o640 || exact.DirMode != 0o750 || !exact.MkdirAll || !exact.SyncDir || exact.TempPattern != ".calendar-*.tmp" {
		t.Fatalf("ExactFileOptions = %#v", exact)
	}
	public := PublicJSONOptions()
	if public.Mode != 0o644 || public.TempPattern != ".tmp-*" || public.MkdirAll || public.SyncDir {
		t.Fatalf("PublicJSONOptions = %#v", public)
	}
}

func TestSyncDir(t *testing.T) {
	dir := t.TempDir()
	if err := SyncDir(dir); err != nil {
		t.Fatalf("SyncDir(%s): %v", dir, err)
	}
	if err := SyncDir(filepath.Join(dir, "missing")); err == nil {
		t.Fatal("SyncDir on missing directory unexpectedly succeeded")
	}
}
