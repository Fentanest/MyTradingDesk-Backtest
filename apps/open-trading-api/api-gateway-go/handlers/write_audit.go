package handlers

import (
	"encoding/json"
	"os"
	"path/filepath"
	"sync"
	"time"
)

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
	// P1: the audit root is the gateway data root; the WTS portfolio
	// generation lease that could redirect it is removed with the portfolio code.
	root := defaultDataRootValue(d.DataRoot)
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
