// Package fsutil provides small filesystem durability helpers shared by the
// Go services.
package fsutil

import (
	"errors"
	"fmt"
	"io"
	"os"
	"path/filepath"
	"strings"
)

// ErrSymlink is returned when a path component must not be a symbolic link.
var ErrSymlink = errors.New("path must not be a symlink")

// ErrNotDirectory is returned when an expected directory is another file type.
var ErrNotDirectory = errors.New("path is not a directory")

// ErrNotRegularFile is returned when an expected regular file is another type.
var ErrNotRegularFile = errors.New("path is not a regular file")

// SyncDir fsyncs a directory so preceding renames or creates are durable.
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

// RejectSymlink returns ErrSymlink when path itself is a symbolic link. A
// missing path is not an error; other stat errors are returned unchanged.
func RejectSymlink(path string) error {
	info, err := os.Lstat(path)
	if err != nil {
		if errors.Is(err, os.ErrNotExist) {
			return nil
		}
		return err
	}
	if info.Mode()&os.ModeSymlink != 0 {
		return ErrSymlink
	}
	return nil
}

// EnsurePrivateDir creates path (and parents) with perm and verifies path is a
// real directory rather than a symbolic link.
func EnsurePrivateDir(path string, perm os.FileMode) error {
	if err := RejectSymlink(path); err != nil {
		return err
	}
	if info, err := os.Lstat(path); err == nil && !info.IsDir() {
		return ErrNotDirectory
	} else if err != nil && !errors.Is(err, os.ErrNotExist) {
		return err
	}
	if err := os.MkdirAll(path, perm); err != nil {
		return err
	}
	info, err := os.Lstat(path)
	if err != nil {
		return err
	}
	if info.Mode()&os.ModeSymlink != 0 {
		return ErrSymlink
	}
	if !info.IsDir() {
		return ErrNotDirectory
	}
	return nil
}

// EnsureExactPrivateDir creates path via EnsurePrivateDir and verifies its
// permission bits equal perm exactly.
func EnsureExactPrivateDir(path string, perm os.FileMode) error {
	if err := EnsurePrivateDir(path, perm); err != nil {
		return err
	}
	info, err := os.Lstat(path)
	if err != nil {
		return err
	}
	if info.Mode().Perm() != perm {
		return fmt.Errorf("directory mode %o is not %o", info.Mode().Perm(), perm)
	}
	return nil
}

// EnsurePathNoSymlinks creates root and target under root with perm, rejecting
// symlink components and chmod-ing every directory in the path to perm.
func EnsurePathNoSymlinks(root, target string, perm os.FileMode) error {
	root = filepath.Clean(root)
	target = filepath.Clean(target)
	relative, err := filepath.Rel(root, target)
	if err != nil || relative == ".." || strings.HasPrefix(relative, ".."+string(os.PathSeparator)) {
		return errors.New("path escaped its private root")
	}
	if err := RejectSymlink(root); err != nil {
		return err
	}
	if err := os.MkdirAll(root, perm); err != nil {
		return err
	}
	if err := os.Chmod(root, perm); err != nil {
		return err
	}
	current := root
	for _, part := range strings.Split(relative, string(os.PathSeparator)) {
		if part == "" || part == "." {
			continue
		}
		current = filepath.Join(current, part)
		if info, err := os.Lstat(current); err == nil {
			if info.Mode()&os.ModeSymlink != 0 || !info.IsDir() {
				return errors.New("directory must not contain symlinks")
			}
		} else if errors.Is(err, os.ErrNotExist) {
			if err := os.Mkdir(current, perm); err != nil {
				return err
			}
		} else {
			return err
		}
		if err := os.Chmod(current, perm); err != nil {
			return err
		}
	}
	return nil
}

// ReadRegularBounded reads a regular non-symlink file up to limit bytes and
// verifies the file did not change between stat and read.
func ReadRegularBounded(path string, limit int64) ([]byte, error) {
	info, err := os.Lstat(path)
	if err != nil {
		return nil, err
	}
	if info.Mode()&os.ModeSymlink != 0 || !info.Mode().IsRegular() {
		return nil, ErrNotRegularFile
	}
	if info.Size() > limit {
		return nil, errors.New("file exceeds size limit")
	}
	file, err := os.Open(path)
	if err != nil {
		return nil, err
	}
	defer file.Close()
	after, err := file.Stat()
	if err != nil {
		return nil, err
	}
	if !os.SameFile(info, after) {
		return nil, errors.New("file changed while reading")
	}
	raw, err := io.ReadAll(io.LimitReader(file, limit+1))
	if err != nil {
		return nil, err
	}
	if int64(len(raw)) > limit {
		return nil, errors.New("file exceeds size limit")
	}
	return raw, nil
}
