package main

// The LS coordinator owns LS OAuth and every REST send, so credential
// observation belongs here rather than in gateway proxies. This is the same
// five-field S0 contract used by other owners, backed by
// pkg/svckit/credentialstatus. Its API accepts no URL, payload, credential
// value, or raw error, making those leaks structurally impossible.

import (
	"errors"
	"path/filepath"
	"time"

	svckitcs "github.com/fentanest/mytradingdesk/pkg/svckit/credentialstatus"
)

type credentialObservation = svckitcs.Event

type credentialObservationStatus = svckitcs.Status

type credentialRecorder struct {
	inner *svckitcs.Recorder
}

func newCredentialRecorder(dataRoot string) *credentialRecorder {
	return &credentialRecorder{inner: svckitcs.NewAtPath(
		filepath.Join(dataRoot, "credential-observations.jsonl"),
		svckitcs.Options{
			Now:          time.Now,
			SymlinkError: "LS credential observation ledger must not be a symlink",
			TrackFilter: func(event svckitcs.Event) bool {
				return event.Owner == "ls-coordinator" && event.LogicalCredential == "ls:prod"
			},
		},
	)}
}

func (r *credentialRecorder) Record(operationClass, resultClass string) error {
	return r.RecordFor("ls:prod", operationClass, resultClass)
}

// RecordFor appends an observation for one logical credential. Only the order
// key ("ls:prod") drives the latest status snapshot; realtime subscription keys
// ("ls:ws:<n>", F1) are journaled without overwriting it.
func (r *credentialRecorder) RecordFor(logical, operationClass, resultClass string) error {
	if r == nil || r.inner == nil {
		return errors.New("credential recorder is unavailable")
	}
	return r.inner.Record("ls-coordinator", logical, operationClass, resultClass)
}

func (r *credentialRecorder) Snapshot() credentialObservationStatus {
	if r == nil || r.inner == nil {
		return credentialObservationStatus{}
	}
	status, _ := r.inner.StatusFor("ls-coordinator", "ls:prod")
	return status
}
