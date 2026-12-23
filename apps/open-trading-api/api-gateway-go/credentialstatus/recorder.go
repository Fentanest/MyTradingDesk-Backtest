// Package credentialstatus owns the gateway-side implementation of the common
// S0 credential observation contract. The shared implementation lives in
// pkg/svckit/credentialstatus; this package keeps the gateway path layout and
// the historical now hook.
package credentialstatus

import (
	"errors"
	"path/filepath"
	"strings"
	"time"

	svckitcs "github.com/fentanest/mytradingdesk/pkg/svckit/credentialstatus"
)

type Event = svckitcs.Event

type Status = svckitcs.Status

type Recorder struct {
	now   func() time.Time
	inner *svckitcs.Recorder
}

func New(dataRoot string) *Recorder {
	recorder := &Recorder{now: time.Now}
	recorder.inner = svckitcs.NewAtPath(
		filepath.Join(strings.TrimSpace(dataRoot), "audit", "credential-observations.jsonl"),
		svckitcs.Options{
			ValidateLabels: true,
			Now:            func() time.Time { return recorder.now() },
		},
	)
	return recorder
}

func (r *Recorder) Record(owner, logicalCredential, operationClass, resultClass string) error {
	if r == nil || r.inner == nil {
		return errors.New("credential recorder is unavailable")
	}
	return r.inner.Record(owner, logicalCredential, operationClass, resultClass)
}

func (r *Recorder) Snapshot() []Status {
	if r == nil || r.inner == nil {
		return []Status{}
	}
	return r.inner.Snapshot()
}
