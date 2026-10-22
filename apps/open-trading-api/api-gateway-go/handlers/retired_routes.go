package handlers

// Retired TR routes are observed only when the durable journal is ready. No
// request path, query, body, or credential is written to this journal.
import (
	"os"
	"sync"
	"sync/atomic"
	"time"
)

type retiredGroupStatus struct {
	Calls                   uint64 `json:"calls"`
	LastCallAt              string `json:"last_call_at,omitempty"`
	Keys                    int    `json:"keys"`
	PreviousBootsCalls      uint64 `json:"previous_boots_calls,omitempty"`
	PreviousBootsLastCallAt string `json:"previous_boots_last_call_at,omitempty"`
	PreviousBootsKeys       int    `json:"previous_boots_keys,omitempty"`
}
type RetiredRoutesStatus struct {
	Mode              string                        `json:"mode"`
	ObserveSince      string                        `json:"observe_since,omitempty"`
	BootSeq           uint64                        `json:"boot_seq,omitempty"`
	ObserveDegraded   bool                          `json:"observe_degraded"`
	DurableWriteError bool                          `json:"durable_write_error"`
	Groups            map[string]retiredGroupStatus `json:"groups"`
}
type retiredGroupCounter struct {
	Calls uint64
	Last  string
	Keys  map[string]uint64
	Other uint64
}

func (c *retiredGroupCounter) keyCount() int {
	keys := len(c.Keys)
	if c.Other > 0 {
		keys++
	}
	return keys
}

type RetiredRoutes struct {
	mu              sync.Mutex
	file            *os.File
	root            string
	mode            string
	bootSeq         uint64
	since           string
	degraded        bool
	writeError      bool
	writeErrorSince string
	lostCalls       uint64
	lastErrorLog    time.Time
	calls           uint64
	inflight        atomic.Int64
	groups          map[string]*retiredGroupCounter
	previousGroups  map[string]*retiredGroupCounter
	stop            chan struct{}
	done            chan struct{}
	closeOnce       sync.Once
}

func (r *RetiredRoutes) Status() RetiredRoutesStatus {
	r.mu.Lock()
	defer r.mu.Unlock()
	s := RetiredRoutesStatus{Mode: r.mode, ObserveSince: r.since, BootSeq: r.bootSeq, ObserveDegraded: r.degraded, DurableWriteError: r.writeError, Groups: make(map[string]retiredGroupStatus, len(r.groups))}
	for group, c := range r.groups {
		previous := r.previousGroups[group]
		s.Groups[group] = retiredGroupStatus{Calls: c.Calls, LastCallAt: c.Last, Keys: c.keyCount(), PreviousBootsCalls: previous.Calls, PreviousBootsLastCallAt: previous.Last, PreviousBootsKeys: previous.keyCount()}
	}
	return s
}
