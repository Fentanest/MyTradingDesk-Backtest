package handlers

// Retired TR routes are observed only when the durable journal is ready. No
// request path, query, body, or credential is written to this journal.
import (
	"bufio"
	"encoding/json"
	"errors"
	"fmt"
	"log"
	"os"
	"path/filepath"
	"strings"
	"sync"
	"sync/atomic"
	"time"

	"github.com/gofiber/fiber/v2"
)

var retiredGroups = []string{"domestic-bond", "domestic-fo", "overseas-fo", "elw", "etfetn"}

type retiredRow struct {
	T                string `json:"t"`
	Kind             string `json:"kind"`
	Mode             string `json:"mode,omitempty"`
	BootSeq          uint64 `json:"boot_seq,omitempty"`
	Group            string `json:"group,omitempty"`
	Method           string `json:"method,omitempty"`
	Template         string `json:"template,omitempty"`
	Status           int    `json:"status,omitempty"`
	CallsTotal       uint64 `json:"calls_total"`
	Inflight         int64  `json:"inflight"`
	WriteErrorActive bool   `json:"write_error_active"`
	Since            string `json:"since,omitempty"`
	Until            string `json:"until,omitempty"`
	LostCalls        uint64 `json:"lost_calls"`
}

type retiredState struct {
	BootSeq uint64 `json:"boot_seq"`
}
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

func (c *retiredGroupCounter) record(method, template, at string) {
	c.Calls++
	c.Last = at
	key := method + " " + template
	if _, ok := c.Keys[key]; ok {
		c.Keys[key]++
	} else if len(c.Keys) < 64 {
		c.Keys[key] = 1
	} else {
		c.Other++
	}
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

func NewRetiredRoutes(mode, dataRoot string) *RetiredRoutes {
	r := &RetiredRoutes{mode: "register", root: filepath.Join(dataRoot, "retired-routes"), groups: make(map[string]*retiredGroupCounter), previousGroups: make(map[string]*retiredGroupCounter)}
	for _, group := range retiredGroups {
		r.groups[group] = &retiredGroupCounter{Keys: make(map[string]uint64)}
		r.previousGroups[group] = &retiredGroupCounter{Keys: make(map[string]uint64)}
	}
	if strings.TrimSpace(mode) != "observe" {
		return r
	}
	if err := r.start(); err != nil {
		log.Printf("retired routes observe unavailable; starting register mode: %v", err)
		r.degraded = true
		r.writeError = true
		r.since = ""
		if r.file != nil {
			_ = r.file.Close()
			r.file = nil
		}
		return r
	}
	r.mode = "observe"
	r.stop, r.done = make(chan struct{}), make(chan struct{})
	go r.heartbeatLoop(time.Minute)
	return r
}

func (r *RetiredRoutes) start() error {
	if err := os.MkdirAll(r.root, 0o750); err != nil {
		return err
	}
	statePath := filepath.Join(r.root, "state.json")
	var state retiredState
	if b, err := os.ReadFile(statePath); err == nil {
		if err := json.Unmarshal(b, &state); err != nil {
			return err
		}
	} else if !errors.Is(err, os.ErrNotExist) {
		return err
	}
	path := filepath.Join(r.root, "observations.jsonl")
	// A failed state rename can leave a start row behind. Never reuse its sequence.
	if f, err := os.Open(path); err == nil {
		s := bufio.NewScanner(f)
		s.Buffer(make([]byte, 4096), 1<<20)
		for s.Scan() {
			var row retiredRow
			if err := json.Unmarshal(s.Bytes(), &row); err != nil {
				_ = f.Close()
				return fmt.Errorf("retired routes journal corrupt: %w", err)
			}
			if row.BootSeq > state.BootSeq {
				state.BootSeq = row.BootSeq
			}
			// The new boot gets a fresh adjudication window. Keep older calls
			// visible separately without adding them to current-boot totals.
			if row.Kind == "call" {
				if counter := r.previousGroups[row.Group]; counter != nil {
					counter.record(row.Method, row.Template, row.T)
				}
			}
		}
		scanErr := s.Err()
		_ = f.Close()
		if scanErr != nil {
			return scanErr
		}
	} else if !errors.Is(err, os.ErrNotExist) {
		return err
	}
	if state.BootSeq == ^uint64(0) {
		return errors.New("retired routes boot sequence exhausted")
	}
	r.bootSeq = state.BootSeq + 1
	f, err := os.OpenFile(path, os.O_CREATE|os.O_APPEND|os.O_WRONLY, 0o640)
	if err != nil {
		return err
	}
	r.file = f
	r.since = time.Now().UTC().Format(time.RFC3339Nano)
	if err := r.appendLocked(retiredRow{T: r.since, Kind: "start", BootSeq: r.bootSeq}, true); err != nil {
		return err
	}
	b, _ := json.Marshal(retiredState{BootSeq: r.bootSeq})
	tmp, err := os.CreateTemp(r.root, ".state-*")
	if err != nil {
		return err
	}
	defer os.Remove(tmp.Name())
	if _, err = tmp.Write(b); err != nil {
		_ = tmp.Close()
		return err
	}
	if err = tmp.Sync(); err != nil {
		_ = tmp.Close()
		return err
	}
	if err = tmp.Close(); err != nil {
		return err
	}
	if err = os.Rename(tmp.Name(), statePath); err != nil {
		return err
	}
	// Ensure the atomic directory entry survives a normal filesystem crash.
	dir, err := os.Open(r.root)
	if err != nil {
		return err
	}
	defer dir.Close()
	return dir.Sync()
}

func (r *RetiredRoutes) Mode() string { return r.mode }

func (r *RetiredRoutes) appendLocked(row retiredRow, syncFile bool) error {
	b, err := json.Marshal(row)
	if err != nil {
		return err
	}
	b = append(b, '\n')
	n, err := r.file.Write(b)
	if err == nil && n != len(b) {
		err = fmt.Errorf("short retired routes journal write")
	}
	if err == nil && syncFile {
		err = r.file.Sync()
	}
	return err
}

func (r *RetiredRoutes) failLocked(now time.Time, lost bool, err error) {
	if r.writeErrorSince == "" {
		r.writeErrorSince = now.UTC().Format(time.RFC3339Nano)
	}
	if lost {
		r.lostCalls++
	}
	r.writeError = true
	if now.Sub(r.lastErrorLog) >= time.Minute {
		log.Printf("retired routes journal write failed: %v", err)
		r.lastErrorLog = now
	}
}

func (r *RetiredRoutes) recoverWriteLocked(now time.Time) error {
	if r.writeErrorSince == "" {
		return nil
	}
	err := r.appendLocked(retiredRow{T: now.UTC().Format(time.RFC3339Nano), Kind: "write_error", BootSeq: r.bootSeq, Since: r.writeErrorSince, Until: now.UTC().Format(time.RFC3339Nano), LostCalls: r.lostCalls}, true)
	if err != nil {
		r.failLocked(now, false, err)
		return err
	}
	r.writeErrorSince = ""
	r.lostCalls = 0
	return nil
}

func (r *RetiredRoutes) Handler(group string) fiber.Handler {
	return func(c *fiber.Ctx) error {
		r.inflight.Add(1)
		defer r.inflight.Add(-1)
		now := time.Now().UTC()
		// Fiber's matched route is the registered catch-all template, never the raw URL.
		template := c.Route().Path
		method := c.Method()
		r.mu.Lock()
		r.calls++
		counter := r.groups[group]
		counter.record(method, template, now.Format(time.RFC3339Nano))
		if err := r.recoverWriteLocked(now); err == nil {
			row := retiredRow{T: counter.Last, Kind: "call", BootSeq: r.bootSeq, Group: group, Method: method, Template: template, Status: fiber.StatusGone}
			if err := r.appendLocked(row, false); err != nil {
				r.failLocked(now, true, err)
			}
		} else {
			r.lostCalls++
		}
		r.mu.Unlock()
		retired := fiber.NewError(fiber.StatusGone, "route_retired_observation")
		return writeErrorEnvelope(c, retired.Code, retired.Message, nil)
	}
}

func (r *RetiredRoutes) heartbeatLoop(period time.Duration) {
	ticker := time.NewTicker(period)
	defer ticker.Stop()
	defer close(r.done)
	for {
		select {
		case <-ticker.C:
			r.Heartbeat()
		case <-r.stop:
			return
		}
	}
}

func (r *RetiredRoutes) Heartbeat() {
	if r.mode != "observe" {
		return
	}
	r.mu.Lock()
	defer r.mu.Unlock()
	now := time.Now().UTC()
	_ = r.recoverWriteLocked(now)
	row := retiredRow{T: now.Format(time.RFC3339Nano), Kind: "hb", Mode: "observe", BootSeq: r.bootSeq, CallsTotal: r.calls, Inflight: r.inflight.Load(), WriteErrorActive: r.writeErrorSince != ""}
	if err := r.appendLocked(row, true); err != nil {
		r.failLocked(now, false, err)
	}
	log.Printf("retired routes observe calls_total=%d inflight=%d write_error_active=%t", row.CallsTotal, row.Inflight, row.WriteErrorActive)
}

func (r *RetiredRoutes) Close() {
	r.closeOnce.Do(func() {
		if r.mode != "observe" {
			return
		}
		close(r.stop)
		<-r.done
		r.mu.Lock()
		defer r.mu.Unlock()
		now := time.Now().UTC()
		_ = r.recoverWriteLocked(now)
		if err := r.appendLocked(retiredRow{T: now.Format(time.RFC3339Nano), Kind: "stop", BootSeq: r.bootSeq, CallsTotal: r.calls, Inflight: r.inflight.Load(), WriteErrorActive: r.writeErrorSince != ""}, true); err != nil {
			r.failLocked(now, false, err)
		}
		_ = r.file.Close()
	})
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
