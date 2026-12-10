package main

import (
	"encoding/json"
	"errors"
	"fmt"
	"log"
	"sync"
	"time"
)

const schedulerHeartbeatLimit = 5 * time.Second

// Stop admitting new permits at the existing five-second safety boundary;
// waiting for durable I/O is reported separately from a stopped scheduler.
const ledgerStallLimit = 5 * time.Second
const maxPendingLedgerRecords = 1024

type ledgerWrite struct {
	body     []byte
	at       time.Time
	done     chan struct{}
	err      error
	complete func(error)
}
type ledgerWriter struct {
	mu            sync.Mutex
	queue         []*ledgerWrite
	active        *ledgerWrite
	tail          *ledgerWrite
	closed        bool
	wake          chan struct{}
	done          chan struct{}
	lastCompleted time.Time
	failure       string
}
type ledgerStatus struct {
	Pending       int    `json:"pending_records"`
	OldestMS      int64  `json:"oldest_pending_ms"`
	Stalled       bool   `json:"stalled"`
	Durable       bool   `json:"durable"`
	LastCompleted string `json:"last_completed_at,omitempty"`
	Failure       string `json:"failure_reason,omitempty"`
}

func (c *Coordinator) queueLedger(entry map[string]any, complete func(error)) (*ledgerWrite, error) {
	// Snapshot before handing the record to the single writer. Never share a
	// caller-owned mutable map with disk I/O or the failure injector.
	raw, err := json.Marshal(entry)
	if err != nil {
		return nil, c.failLedger(err)
	}
	job := &ledgerWrite{body: raw, at: time.Now(), done: make(chan struct{}), complete: complete}
	w := c.writer
	w.mu.Lock()
	defer w.mu.Unlock()
	if w.closed {
		return nil, errors.New("LS coordinator ledger writer stopped")
	}
	pending := len(w.queue)
	if w.active != nil {
		pending++
	}
	if pending >= maxPendingLedgerRecords {
		err := errors.New("LS coordinator ledger queue full")
		if w.failure == "" {
			w.failure = err.Error()
		}
		c.healthy.Store(false)
		return nil, err
	}
	w.queue = append(w.queue, job)
	w.tail = job
	select {
	case w.wake <- struct{}{}:
	default:
	}
	return job, nil
}
func (c *Coordinator) appendEntry(entry map[string]any) error {
	job, err := c.queueLedger(entry, nil)
	if err != nil {
		return err
	}
	<-job.done
	return job.err
}
func (c *Coordinator) ledgerTail() *ledgerWrite {
	c.writer.mu.Lock()
	defer c.writer.mu.Unlock()
	return c.writer.tail
}
func (c *Coordinator) runLedgerWriter() {
	w := c.writer
	defer close(w.done)
	for {
		w.mu.Lock()
		if len(w.queue) == 0 {
			closed := w.closed
			w.mu.Unlock()
			if closed {
				return
			}
			<-w.wake
			continue
		}
		job := w.queue[0]
		w.queue[0] = nil
		w.queue = w.queue[1:]
		w.active = job
		w.mu.Unlock()
		if !c.healthy.Load() {
			job.err = errors.New("LS coordinator ledger is not durable")
		} else {
			job.err = c.writeEntry(job.body)
		}
		w.mu.Lock()
		w.active = nil
		w.lastCompleted = time.Now()
		w.mu.Unlock()
		close(job.done)
		// Wake queued permits after a slow write clears or a write fails,
		// including records without a permit completion callback.
		if job.complete != nil || job.err != nil || time.Since(job.at) >= ledgerStallLimit {
			select {
			case c.ledgerCompleted <- job:
			case <-c.stop:
			}
		}
	}
}
func (c *Coordinator) LedgerStatus() ledgerStatus {
	w := c.writer
	w.mu.Lock()
	defer w.mu.Unlock()
	status := ledgerStatus{Pending: len(w.queue), Durable: c.healthy.Load(), Failure: w.failure}
	oldest := w.active
	if oldest != nil {
		status.Pending++
	} else if len(w.queue) > 0 {
		oldest = w.queue[0]
	}
	if oldest != nil {
		status.OldestMS = max(0, time.Since(oldest.at).Milliseconds())
		status.Stalled = time.Since(oldest.at) >= ledgerStallLimit
	}
	if !w.lastCompleted.IsZero() {
		status.LastCompleted = w.lastCompleted.UTC().Format(time.RFC3339Nano)
	}
	return status
}
func (c *Coordinator) schedulerReady() error {
	age := time.Since(time.Unix(0, c.heartbeat.Load()))
	if age > schedulerHeartbeatLimit {
		return fmt.Errorf("LS coordinator scheduler heartbeat stale: %s", age.Round(time.Millisecond))
	}
	return nil
}
func (c *Coordinator) watchdogReady() error {
	status := c.LedgerStatus()
	// Returned I/O errors latch fail-closed; only a new process can recover.
	if !status.Durable {
		return fmt.Errorf("LS coordinator ledger failed (restart required): %s", status.Failure)
	}
	delayed := status.Stalled
	if delayed && c.ledgerWarned.CompareAndSwap(false, true) {
		log.Printf("LS coordinator ledger delayed: pending_records=%d oldest_pending_ms=%d durable=%t; new permits paused", status.Pending, status.OldestMS, status.Durable)
	}
	if !delayed && c.ledgerWarned.CompareAndSwap(true, false) {
		log.Printf("LS coordinator ledger recovered: pending_records=%d oldest_pending_ms=%d", status.Pending, status.OldestMS)
	}
	// Only a slow (not failed) writer is excluded from restart. The scheduler
	// heartbeat still reflects actual event processing, not an independent timer.
	return c.schedulerReady()
}
func (c *Coordinator) stopScheduling() {
	c.stopOnce.Do(func() {
		// Linearize shutdown with grant completion in the scheduler itself.
		select {
		case c.stateOps <- func(_ map[string]*trState) { close(c.stop) }:
		case <-c.done:
		}
	})
	<-c.done
}
func (c *Coordinator) closeLedgerWriter() {
	w := c.writer
	w.mu.Lock()
	w.closed = true
	w.mu.Unlock()
	select {
	case w.wake <- struct{}{}:
	default:
	}
	<-w.done
}

func stopped(stop <-chan struct{}) bool {
	select {
	case <-stop:
		return true
	default:
		return false
	}
}

// Publish the original failure before durability becomes false so health and
// the terminating watchdog report the cause even when they race the writer.
func (c *Coordinator) failLedger(err error) error {
	c.writer.mu.Lock()
	if c.writer.failure == "" {
		c.writer.failure = err.Error()
	}
	c.healthy.Store(false)
	c.writer.mu.Unlock()
	return err
}
