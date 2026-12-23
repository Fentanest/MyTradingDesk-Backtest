// Package fsutil provides small filesystem durability helpers shared by the
// Go services.
package fsutil

import "os"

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
