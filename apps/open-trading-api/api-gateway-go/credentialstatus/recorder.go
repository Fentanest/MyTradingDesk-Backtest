// Package credentialstatus owns the gateway-side implementation of the common
// S0 credential observation contract.
//
// Only five sanitized fields are durable. URLs, query strings, request/response
// bodies, raw errors, and credential values are not accepted by the API at all.
// Keeping derived current status in memory instead of widening the event DTO was
// chosen so every transport has one reviewable recorder shape.
package credentialstatus

import (
	"bufio"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"os"
	"path/filepath"
	"regexp"
	"strings"
	"sync"
	"time"
)

var safeLabel = regexp.MustCompile(`^[a-z0-9][a-z0-9._:-]{0,127}$`)

type Event struct {
	Timestamp           string `json:"timestamp"`
	Owner               string `json:"owner"`
	LogicalCredential   string `json:"logical_credential"`
	OperationClass      string `json:"operation_class"`
	SuccessFailureClass string `json:"success_failure_class"`
}

type Status struct {
	Owner              string `json:"owner"`
	LogicalCredential  string `json:"logical_credential"`
	LastOperationClass string `json:"last_operation_class,omitempty"`
	LastResultClass    string `json:"last_result_class,omitempty"`
	LastObservedAt     string `json:"last_observed_at,omitempty"`
	LastSuccessAt      string `json:"last_success_at,omitempty"`
	LastFailureAt      string `json:"last_failure_at,omitempty"`
}

type Recorder struct {
	path   string
	now    func() time.Time
	mu     sync.Mutex
	latest map[string]Status
}

func New(dataRoot string) *Recorder {
	recorder := &Recorder{
		path:   filepath.Join(strings.TrimSpace(dataRoot), "audit", "credential-observations.jsonl"),
		now:    time.Now,
		latest: make(map[string]Status),
	}
	recorder.restore()
	return recorder
}

func statusKey(owner, logicalCredential string) string {
	return owner + "\x00" + logicalCredential
}

func validEventPart(value string) bool {
	return safeLabel.MatchString(strings.ToLower(strings.TrimSpace(value)))
}

func (r *Recorder) Record(owner, logicalCredential, operationClass, resultClass string) error {
	if r == nil || strings.TrimSpace(r.path) == "" {
		return errors.New("credential recorder is unavailable")
	}
	owner = strings.ToLower(strings.TrimSpace(owner))
	logicalCredential = strings.ToLower(strings.TrimSpace(logicalCredential))
	operationClass = strings.ToLower(strings.TrimSpace(operationClass))
	resultClass = strings.ToLower(strings.TrimSpace(resultClass))
	for name, value := range map[string]string{
		"owner": owner, "logical credential": logicalCredential,
		"operation class": operationClass, "result class": resultClass,
	} {
		if !validEventPart(value) {
			return fmt.Errorf("invalid credential recorder %s", name)
		}
	}
	event := Event{
		Timestamp:           r.now().UTC().Format(time.RFC3339Nano),
		Owner:               owner,
		LogicalCredential:   logicalCredential,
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
		return errors.New("credential observation ledger must not be a symlink")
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
	r.apply(event)
	return nil
}

func (r *Recorder) apply(event Event) {
	key := statusKey(event.Owner, event.LogicalCredential)
	status := r.latest[key]
	status.Owner = event.Owner
	status.LogicalCredential = event.LogicalCredential
	status.LastOperationClass = event.OperationClass
	status.LastResultClass = event.SuccessFailureClass
	status.LastObservedAt = event.Timestamp
	if event.SuccessFailureClass == "success" {
		status.LastSuccessAt = event.Timestamp
	} else {
		status.LastFailureAt = event.Timestamp
	}
	r.latest[key] = status
}

func (r *Recorder) Snapshot() []Status {
	if r == nil {
		return []Status{}
	}
	r.mu.Lock()
	defer r.mu.Unlock()
	out := make([]Status, 0, len(r.latest))
	for _, status := range r.latest {
		out = append(out, status)
	}
	return out
}

func (r *Recorder) restore() {
	file, err := os.Open(r.path)
	if err != nil {
		return
	}
	defer file.Close()
	scanner := bufio.NewScanner(file)
	scanner.Buffer(make([]byte, 4096), 64<<10)
	for scanner.Scan() {
		var event Event
		if json.Unmarshal(scanner.Bytes(), &event) == nil &&
			validEventPart(event.Owner) && validEventPart(event.LogicalCredential) &&
			validEventPart(event.OperationClass) && validEventPart(event.SuccessFailureClass) {
			r.apply(event)
		}
	}
}
