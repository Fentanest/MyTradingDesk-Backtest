package main

// The LS coordinator owns LS OAuth and every REST send, so credential
// observation belongs here rather than in gateway proxies. This is the same
// five-field S0 contract used by other owners. Its API accepts no URL, payload,
// credential value, or raw error, making those leaks structurally impossible.

import (
	"bufio"
	"encoding/json"
	"errors"
	"io"
	"os"
	"path/filepath"
	"sync"
	"time"
)

type credentialObservation struct {
	Timestamp           string `json:"timestamp"`
	Owner               string `json:"owner"`
	LogicalCredential   string `json:"logical_credential"`
	OperationClass      string `json:"operation_class"`
	SuccessFailureClass string `json:"success_failure_class"`
}

type credentialObservationStatus struct {
	Owner              string `json:"owner"`
	LogicalCredential  string `json:"logical_credential"`
	LastOperationClass string `json:"last_operation_class,omitempty"`
	LastResultClass    string `json:"last_result_class,omitempty"`
	LastObservedAt     string `json:"last_observed_at,omitempty"`
	LastSuccessAt      string `json:"last_success_at,omitempty"`
	LastFailureAt      string `json:"last_failure_at,omitempty"`
}

type credentialRecorder struct {
	path   string
	mu     sync.Mutex
	latest credentialObservationStatus
}

func newCredentialRecorder(dataRoot string) *credentialRecorder {
	recorder := &credentialRecorder{path: filepath.Join(dataRoot, "credential-observations.jsonl")}
	recorder.restore()
	return recorder
}

func (r *credentialRecorder) Record(operationClass, resultClass string) error {
	return r.RecordFor("ls:prod", operationClass, resultClass)
}

// RecordFor appends an observation for one logical credential. Only the order
// key ("ls:prod") drives the latest status snapshot; realtime subscription keys
// ("ls:ws:<n>", F1) are journaled without overwriting it.
func (r *credentialRecorder) RecordFor(logical, operationClass, resultClass string) error {
	event := credentialObservation{
		Timestamp:           time.Now().UTC().Format(time.RFC3339Nano),
		Owner:               "ls-coordinator",
		LogicalCredential:   logical,
		OperationClass:      operationClass,
		SuccessFailureClass: resultClass,
	}
	body, err := json.Marshal(event)
	if err != nil {
		return err
	}
	r.mu.Lock()
	defer r.mu.Unlock()
	if err := os.MkdirAll(filepath.Dir(r.path), 0o750); err != nil {
		return err
	}
	if info, err := os.Lstat(r.path); err == nil && info.Mode()&os.ModeSymlink != 0 {
		return errors.New("LS credential observation ledger must not be a symlink")
	} else if err != nil && !errors.Is(err, os.ErrNotExist) {
		return err
	}
	file, err := os.OpenFile(r.path, os.O_CREATE|os.O_APPEND|os.O_WRONLY, 0o640)
	if err != nil {
		return err
	}
	if err := file.Chmod(0o640); err != nil {
		_ = file.Close()
		return err
	}
	encoded := append(body, '\n')
	written, err := file.Write(encoded)
	if err != nil {
		_ = file.Close()
		return err
	}
	if written != len(encoded) {
		_ = file.Close()
		return io.ErrShortWrite
	}
	if err := file.Sync(); err != nil {
		_ = file.Close()
		return err
	}
	if err := file.Close(); err != nil {
		return err
	}
	if logical == "ls:prod" {
		r.apply(event)
	}
	return nil
}

func (r *credentialRecorder) apply(event credentialObservation) {
	r.latest.Owner = event.Owner
	r.latest.LogicalCredential = event.LogicalCredential
	r.latest.LastOperationClass = event.OperationClass
	r.latest.LastResultClass = event.SuccessFailureClass
	r.latest.LastObservedAt = event.Timestamp
	if event.SuccessFailureClass == "success" {
		r.latest.LastSuccessAt = event.Timestamp
	} else {
		r.latest.LastFailureAt = event.Timestamp
	}
}

func (r *credentialRecorder) Snapshot() credentialObservationStatus {
	r.mu.Lock()
	defer r.mu.Unlock()
	return r.latest
}

func (r *credentialRecorder) restore() {
	file, err := os.Open(r.path)
	if err != nil {
		return
	}
	defer file.Close()
	scanner := bufio.NewScanner(file)
	for scanner.Scan() {
		var event credentialObservation
		if json.Unmarshal(scanner.Bytes(), &event) == nil && event.Owner == "ls-coordinator" && event.LogicalCredential == "ls:prod" {
			r.apply(event)
		}
	}
}
