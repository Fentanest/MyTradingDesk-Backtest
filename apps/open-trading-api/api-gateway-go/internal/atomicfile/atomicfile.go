// Package atomicfile provides a shared temp+fsync+rename writer for gateway
// state files. Callers keep their own path-safety contracts and pass their
// permissions, temp naming, and directory-sync requirements through Options.
package atomicfile

import (
	"encoding/json"
	"os"
	"path/filepath"
)

type Options struct {
	Mode              os.FileMode
	DirMode           os.FileMode
	MkdirAll          bool
	TempPattern       string
	SyncDir           bool
	SyncDirBestEffort bool
}

var syncFile = func(f *os.File) error { return f.Sync() }
var renameFile = os.Rename
var syncDirFunc = SyncDir

// SyncDir fsyncs a directory so a preceding rename is durable.
func SyncDir(dir string) error {
	file, err := os.Open(dir)
	if err != nil {
		return err
	}
	syncErr := file.Sync()
	closeErr := file.Close()
	if syncErr != nil {
		return syncErr
	}
	return closeErr
}

// WriteFile atomically replaces path with data. The temp file is always
// removed on failure and never left behind after a successful rename.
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

// WriteJSON writes value as compact JSON.
func WriteJSON(path string, value any, opts Options) error {
	raw, err := json.Marshal(value)
	if err != nil {
		return err
	}
	return WriteFile(path, raw, opts)
}

// WriteJSONIndent writes value as two-space indented JSON, optionally ending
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
