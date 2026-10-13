package handlers

import (
	"bytes"
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"os"
	"path/filepath"
	"strings"
	"sync"
	"time"
)

// prepareAuditGeneration copies audit/idempotency evidence byte-for-byte. It
// deliberately never decodes or recomputes scope/idempotency digests.
func prepareAuditGeneration(sourceRoot, candidateRoot string) error {
	sourceRoot, candidateRoot = filepath.Clean(sourceRoot), filepath.Clean(candidateRoot)
	if sourceRoot == "." || candidateRoot == "." || sourceRoot == candidateRoot {
		return fmt.Errorf("invalid audit generation roots")
	}
	for _, relativeRoot := range []string{"audit", "diagnostics/api-gateway/write-audit"} {
		source := filepath.Join(sourceRoot, filepath.FromSlash(relativeRoot))
		if _, err := os.Stat(source); errors.Is(err, os.ErrNotExist) {
			continue
		} else if err != nil {
			return err
		}
		if err := filepath.WalkDir(source, func(path string, entry os.DirEntry, walkErr error) error {
			if walkErr != nil {
				return walkErr
			}
			if entry.IsDir() {
				return nil
			}
			info, err := entry.Info()
			if err != nil {
				return err
			}
			if !info.Mode().IsRegular() || info.Mode()&os.ModeSymlink != 0 {
				return fmt.Errorf("audit generation contains non-regular file")
			}
			relative, err := filepath.Rel(sourceRoot, path)
			if err != nil || relative == ".." || strings.HasPrefix(relative, ".."+string(os.PathSeparator)) {
				return fmt.Errorf("audit generation path escaped root")
			}
			raw, err := os.ReadFile(path)
			if err != nil {
				return err
			}
			destination := filepath.Join(candidateRoot, relative)
			if err := os.MkdirAll(filepath.Dir(destination), 0o750); err != nil {
				return err
			}
			temporary, err := os.CreateTemp(filepath.Dir(destination), ".audit-generation-*.tmp")
			if err != nil {
				return err
			}
			temporaryPath := temporary.Name()
			defer os.Remove(temporaryPath)
			if err := temporary.Chmod(info.Mode().Perm()); err != nil {
				temporary.Close()
				return err
			}
			if _, err := io.Copy(temporary, bytes.NewReader(raw)); err != nil {
				temporary.Close()
				return err
			}
			if err := temporary.Sync(); err != nil {
				temporary.Close()
				return err
			}
			if err := temporary.Close(); err != nil {
				return err
			}
			if err := os.Rename(temporaryPath, destination); err != nil {
				return err
			}
			directory, err := os.Open(filepath.Dir(destination))
			if err != nil {
				return err
			}
			err = directory.Sync()
			_ = directory.Close()
			return err
		}); err != nil {
			return err
		}
	}
	return nil
}

type writeAuditEvent struct {
	Timestamp  string         `json:"timestamp"`
	TraceID    string         `json:"trace_id,omitempty"`
	Category   string         `json:"category"`
	Operation  string         `json:"operation"`
	UserID     string         `json:"user_id"`
	Mode       string         `json:"mode,omitempty"`
	Route      string         `json:"route"`
	Outcome    string         `json:"outcome"`
	StatusCode int            `json:"status_code,omitempty"`
	Message    string         `json:"message,omitempty"`
	Details    map[string]any `json:"details,omitempty"`
	Request    map[string]any `json:"request,omitempty"`
	Response   map[string]any `json:"response,omitempty"`
}

var writeAuditMu sync.Mutex

func recordWriteAudit(d *Deps, event writeAuditEvent) {
	if d == nil {
		return
	}
	root := defaultDataRootValue(d.DataRoot)
	release := func() {}
	if bundle, acquiredRelease, err := acquirePortfolioGeneration(context.Background(), d); err == nil {
		root = defaultDataRootValue(bundle.AuditRoot)
		release = acquiredRelease
	}
	defer release()
	if root == "" {
		return
	}
	event.Timestamp = time.Now().UTC().Format(time.RFC3339)
	path := filepath.Join(root, "diagnostics", "api-gateway", "write-audit", "write-events.jsonl")
	if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
		return
	}
	line, err := json.Marshal(event)
	if err != nil {
		return
	}

	writeAuditMu.Lock()
	defer writeAuditMu.Unlock()

	f, err := os.OpenFile(path, os.O_CREATE|os.O_WRONLY|os.O_APPEND, 0o644)
	if err != nil {
		return
	}
	defer f.Close()
	_, _ = f.Write(append(line, '\n'))
}
