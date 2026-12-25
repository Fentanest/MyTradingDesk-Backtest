// Package credentialstatus owns the shared implementation of the S0
// credential observation contract.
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

	"github.com/fentanest/mytradingdesk/pkg/svckit/fsutil"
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

// ValidLabel reports whether value, after trimming and lowercasing, matches
// the safe credential observation label grammar.
func ValidLabel(value string) bool {
	return safeLabel.MatchString(strings.ToLower(strings.TrimSpace(value)))
}

// Options configures a Recorder.
type Options struct {
	// ValidateLabels trims and lowercases Record fields and rejects any value
	// that does not satisfy ValidLabel. Restore also skips invalid events.
	ValidateLabels bool
	// Now supplies the event timestamp; nil selects time.Now.
	Now func() time.Time
	// SymlinkError is returned when the ledger path is a symlink. Empty selects
	// the default message.
	SymlinkError string
	// TrackFilter limits which events update the in-memory latest status. File
	// persistence always happens. Nil tracks every event.
	TrackFilter func(Event) bool
}

// Recorder appends sanitized credential observations to a JSONL ledger and
// keeps the latest derived status per (owner, logical credential) in memory.
type Recorder struct {
	path           string
	validateLabels bool
	now            func() time.Time
	symlinkError   string
	trackFilter    func(Event) bool
	mu             sync.Mutex
	latest         map[string]Status
}

// NewAtPath creates a Recorder backed by path and restores any durable events.
func NewAtPath(path string, opts Options) *Recorder {
	now := opts.Now
	if now == nil {
		now = time.Now
	}
	symlinkError := opts.SymlinkError
	if symlinkError == "" {
		symlinkError = "credential observation ledger must not be a symlink"
	}
	recorder := &Recorder{
		path:           path,
		validateLabels: opts.ValidateLabels,
		now:            now,
		symlinkError:   symlinkError,
		trackFilter:    opts.TrackFilter,
		latest:         make(map[string]Status),
	}
	recorder.restore()
	return recorder
}

func statusKey(owner, logicalCredential string) string {
	return owner + "\x00" + logicalCredential
}

func (r *Recorder) Record(owner, logicalCredential, operationClass, resultClass string) error {
	if r == nil || strings.TrimSpace(r.path) == "" {
		return errors.New("credential recorder is unavailable")
	}
	if r.validateLabels {
		owner = strings.ToLower(strings.TrimSpace(owner))
		logicalCredential = strings.ToLower(strings.TrimSpace(logicalCredential))
		operationClass = strings.ToLower(strings.TrimSpace(operationClass))
		resultClass = strings.ToLower(strings.TrimSpace(resultClass))
		for _, field := range []struct {
			name  string
			value string
		}{
			{"owner", owner},
			{"logical credential", logicalCredential},
			{"operation class", operationClass},
			{"result class", resultClass},
		} {
			if !ValidLabel(field.value) {
				return fmt.Errorf("invalid credential recorder %s", field.name)
			}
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
	if err := fsutil.EnsurePrivateDir(filepath.Dir(r.path), 0o750); err != nil {
		return err
	}
	if err := fsutil.RejectSymlink(r.path); errors.Is(err, fsutil.ErrSymlink) {
		return errors.New(r.symlinkError)
	} else if err != nil {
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
	if r.trackFilter == nil || r.trackFilter(event) {
		r.apply(event)
	}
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

// Snapshot returns the latest status for every tracked credential.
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

// StatusFor returns the latest status for one (owner, logical credential) pair.
func (r *Recorder) StatusFor(owner, logicalCredential string) (Status, bool) {
	if r == nil {
		return Status{}, false
	}
	r.mu.Lock()
	defer r.mu.Unlock()
	status, ok := r.latest[statusKey(owner, logicalCredential)]
	return status, ok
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
		if json.Unmarshal(scanner.Bytes(), &event) != nil {
			continue
		}
		if r.validateLabels &&
			!(ValidLabel(event.Owner) && ValidLabel(event.LogicalCredential) &&
				ValidLabel(event.OperationClass) && ValidLabel(event.SuccessFailureClass)) {
			continue
		}
		if r.trackFilter != nil && !r.trackFilter(event) {
			continue
		}
		r.apply(event)
	}
}
