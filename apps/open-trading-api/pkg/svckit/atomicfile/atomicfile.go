// Package atomicfile writes files by creating a temp file in the destination
// directory, applying exact permissions, syncing, closing, renaming over the
// target, and optionally fsyncing the directory. Failed writes leave no temp
// files and never replace the existing target.
package atomicfile

import (
	"encoding/json"
	"os"
	"path/filepath"

	"github.com/fentanest/mytradingdesk/pkg/svckit/fsutil"
)

// Options controls WriteFile behavior. Zero values select the documented
// defaults: mode 0o640, directory mode 0o750, pattern ".atomic-*.tmp".
type Options struct {
	Mode              os.FileMode
	DirMode           os.FileMode
	MkdirAll          bool
	TempPattern       string
	SyncDir           bool
	SyncDirBestEffort bool
}

// PrivateOptions returns the owner-only (0600) preset with a required
// directory fsync and the given temp pattern.
func PrivateOptions(tempPattern string) Options {
	return Options{Mode: 0o600, TempPattern: tempPattern, SyncDir: true}
}

// ExactFileOptions returns the exact-mode preset that creates parent
// directories with 0750, uses the given temp pattern, and fsyncs the directory.
func ExactFileOptions(mode os.FileMode, tempPattern string) Options {
	return Options{
		MkdirAll:    true,
		DirMode:     0o750,
		Mode:        mode,
		TempPattern: tempPattern,
		SyncDir:     true,
	}
}

// PublicJSONOptions returns the 0644 JSON preset with the ".tmp-*" temp
// pattern and no directory creation or directory sync.
func PublicJSONOptions() Options {
	return Options{Mode: 0o644, TempPattern: ".tmp-*"}
}

// Test hooks; defaults call stdlib operations.
var (
	syncFile    = func(f *os.File) error { return f.Sync() }
	renameFile  = os.Rename
	syncDirFunc = SyncDir
)

// SyncDir fsyncs a directory so a rename into it is durable.
func SyncDir(dir string) error {
	return fsutil.SyncDir(dir)
}

// WriteFile atomically replaces path with data.
func WriteFile(path string, data []byte, opts Options) error {
	mode := opts.Mode
	if mode == 0 {
		mode = 0o640
	}
	dirMode := opts.DirMode
	if dirMode == 0 {
		dirMode = 0o750
	}
	pattern := opts.TempPattern
	if pattern == "" {
		pattern = ".atomic-*.tmp"
	}
	dir := filepath.Dir(path)
	if opts.MkdirAll {
		if err := os.MkdirAll(dir, dirMode); err != nil {
			return err
		}
	}
	tmp, err := os.CreateTemp(dir, pattern)
	if err != nil {
		return err
	}
	tmpPath := tmp.Name()
	closed := false
	renamed := false
	defer func() {
		if !closed {
			_ = tmp.Close()
		}
		if !renamed {
			_ = os.Remove(tmpPath)
		}
	}()
	if err := tmp.Chmod(mode); err != nil {
		return err
	}
	if _, err := tmp.Write(data); err != nil {
		return err
	}
	if err := syncFile(tmp); err != nil {
		return err
	}
	if err := tmp.Close(); err != nil {
		return err
	}
	closed = true
	if err := renameFile(tmpPath, path); err != nil {
		return err
	}
	renamed = true
	if opts.SyncDir {
		if err := syncDirFunc(dir); err != nil && !opts.SyncDirBestEffort {
			return err
		}
	}
	return nil
}

// WriteJSON writes compact JSON atomically.
func WriteJSON(path string, value any, opts Options) error {
	raw, err := json.Marshal(value)
	if err != nil {
		return err
	}
	return WriteFile(path, raw, opts)
}

// WriteJSONIndent writes two-space indented JSON atomically, optionally ending
// with a trailing newline.
func WriteJSONIndent(path string, value any, trailingNewline bool, opts Options) error {
	raw, err := json.MarshalIndent(value, "", "  ")
	if err != nil {
		return err
	}
	if trailingNewline {
		raw = append(raw, '\n')
	}
	return WriteFile(path, raw, opts)
}
