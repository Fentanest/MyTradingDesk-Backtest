package main

import (
	"bufio"
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"os"
	"path/filepath"
	"sort"
	"strings"
	"sync"
	"sync/atomic"
	"time"
)

type Lane int

const (
	LaneExecution Lane = iota
	LaneInteractive
	LaneLiveRefresh
	LaneBackground
)

func parseLane(raw string) (Lane, error) {
	switch strings.ToLower(strings.TrimSpace(raw)) {
	case "execution", "account-critical", "execution/account-critical":
		return LaneExecution, nil
	case "interactive", "interactive-market-data":
		return LaneInteractive, nil
	case "live", "live-refresh":
		return LaneLiveRefresh, nil
	case "background", "repair", "backfill", "background-repair/backfill":
		return LaneBackground, nil
	default:
		return 0, fmt.Errorf("unknown LS coordinator lane %q", raw)
	}
}

func (l Lane) String() string {
	return [...]string{"execution/account-critical", "interactive-market-data", "live-refresh", "background-repair/backfill"}[l]
}

type AcquireRequest struct {
	targetKey           string           // internal OAuth only, never decoded from JSON
	hold                bool             // sole egress retains the slot through token preparation and transport
	Caller              string           `json:"caller"`
	TR                  string           `json:"tr"`
	Lane                string           `json:"lane"`
	Cursor              string           `json:"cursor,omitempty"`
	WorkUnit            string           `json:"work_unit,omitempty"`
	ExpectedMS          int64            `json:"expected_ms,omitempty"`
	ExecutionWindow     *ExecutionWindow `json:"execution_window,omitempty"`
	MaxPhysicalAttempts int              `json:"max_physical_attempts,omitempty"`
}

type Permit struct {
	KeyID           string `json:"key_id,omitempty"`
	held            bool
	ID              string           `json:"id"`
	TR              string           `json:"tr"`
	Lane            string           `json:"lane"`
	WaitMS          int64            `json:"wait_ms"`
	ExpectedMS      int64            `json:"expected_ms"`
	GrantedAt       string           `json:"granted_at"`
	ExecutionWindow *ExecutionWindow `json:"execution_window,omitempty"`
}

type Report struct {
	callerCanceled bool   // internal classification; retain the public report/audit shape
	KeyID          string `json:"key_id,omitempty"`
	ID             string `json:"id"`
	Caller         string `json:"caller,omitempty"`
	TR             string `json:"tr"`
	Lane           string `json:"lane,omitempty"`
	Cursor         string `json:"cursor,omitempty"`
	WorkUnit       string `json:"work_unit,omitempty"`
	ExpectedMS     int64  `json:"expected_ms,omitempty"`
	Sent           bool   `json:"sent"`
	Result         string `json:"result"`
	Progress       bool   `json:"progress,omitempty"`
	Done           bool   `json:"done,omitempty"`
	Detail         string `json:"detail,omitempty"`
}

type pending struct {
	id       string
	request  AcquireRequest
	lane     Lane
	enqueued time.Time
	ctx      context.Context
	response chan permitResult
}

type permitResult struct {
	permit Permit
	err    error
}

type trState struct {
	pendingGrant  string
	inFlightID    string
	inFlightUntil time.Time
	responseReady time.Time
	owner         string
	nextAllowed   time.Time
	failures      int
	circuitOpen   time.Time
}

type workProgress struct {
	lastCursor     string
	lastProgressAt time.Time
	startedAt      time.Time
	expected       time.Duration
	reports        int
	repeatedCursor int
}

type Coordinator struct {
	writer          *ledgerWriter
	ledgerCompleted chan *ledgerWrite
	stopOnce        sync.Once
	ledgerWarned    atomic.Bool
	ledgerSync      func(*os.File) error
	durableStates   map[string]json.RawMessage // ledgerMu; retain idle circuits/health across rotation
	pool            *credentialPool            // scheduler goroutine owns installation
	stateOps        chan func(map[string]*trState)
	ledgerMu        sync.Mutex
	requests        chan *pending
	reports         chan Report
	stop            chan struct{}
	done            chan struct{}
	rates           map[string]time.Duration
	ledger          string
	// appendFailure is an immutable test-only fault injector. Keeping it on the
	// constructor path avoids racing a live scheduler by mutating ledger.
	appendFailure func(map[string]any) error
	sequence      atomic.Uint64
	healthy       atomic.Bool
	heartbeat     atomic.Int64

	mu             sync.RWMutex
	queued         int
	granted        map[string]uint64
	results        map[string]uint64
	waitMS         map[string]uint64
	waitSamples    map[string][]uint64
	brokerSamples  map[string][]uint64
	runaway        map[string]uint64
	shutdownReject map[string]uint64
	restored       map[string]uint64
	progress       map[string]*workProgress
	modeMigrations uint64
	ledgerMaxBytes int64
	ledgerKeep     int
}

func (c *Coordinator) AppendTransportEvent(permit Permit, kind string, at time.Time, requestID, caller string) error {
	if c.ledger == "" {
		return errors.New("LS coordinator ledger path is empty")
	}
	event := map[string]any{
		"kind": kind, "id": permit.ID, "request_id": requestID,
		"caller": caller, "tr": permit.TR, "key_id": permit.KeyID, "lane": permit.Lane, "timestamp": at.UTC().Format(time.RFC3339Nano),
	}
	return c.appendEntry(event)
}

func (c *Coordinator) AppendTransportTerminal(permit Permit, at time.Time, requestID, caller string, response ExecuteResponse) error {
	if c.ledger == "" {
		return errors.New("LS coordinator ledger path is empty")
	}
	event := map[string]any{
		"kind": "send_terminal", "id": permit.ID, "request_id": requestID,
		"caller": caller, "tr": permit.TR, "key_id": permit.KeyID, "lane": permit.Lane,
		"timestamp": at.UTC().Format(time.RFC3339Nano), "response": response,
	}
	return c.appendEntry(event)
}

const (
	defaultLedgerMaxBytes     int64 = 50 << 20
	defaultLedgerKeep               = 5
	runawayRepeatedCursor           = 12
	runawayNoProgressDuration       = 5 * time.Minute
	runawayExpectedMultiplier       = 3
)

func expectedDuration(lane Lane, rawMS int64) time.Duration {
	if rawMS > 0 {
		return time.Duration(rawMS) * time.Millisecond
	}
	if lane == LaneBackground {
		return 5 * time.Minute
	}
	return 20 * time.Second
}

// The local broker specification is the source for these per-TR rates. Each
// interval carries a 10% safety margin (1/s => 1100ms). There is deliberately no
// invented provider-wide 1/s bucket: doing so would replace the separate 10/s
// quote contracts with the chart limit.
func officialRateTable() map[string]time.Duration {
	ratesPerSecond := map[string]int{
		"oauth2-token": 1,
		"t1405":        1, "t1101": 10, "t1102": 10, "t1511": 10,
		"t1514": 1, "t1602": 1, "t1665": 1, "t1702": 1, "t1752": 1,
		"t1926": 1, "t1927": 1, "t1941": 1,
		"t1901": 1, "t1904": 1, "t1950": 10, "t1971": 10, "t2541": 1,
		"t2111": 10, "t2112": 10, "t2424": 1, "t8434": 3,
		"t9943": 2, "t9945": 2,
		"t3320": 1, "t3518": 1, "t3521": 1,
		"t8409": 1, "t8424": 1, "t8429": 1, "t8430": 2, "t8436": 2,
		"t8412": 1, "t8451": 1, "t8452": 1,
		"t2216": 1, "t8461": 1, "t8464": 1, "t8465": 1, "t8466": 1,
		"g3101": 10, "g3104": 10, "g3106": 10, "g3190": 10,
		"g3203": 1, "g3204": 1,
		"o3103": 1, "o3108": 1, "o3117": 1, "o3139": 10,
		"o3101": 1, "o3105": 2, "o3106": 1,
	}
	out := make(map[string]time.Duration, len(ratesPerSecond))
	for tr, rate := range ratesPerSecond {
		out[tr] = time.Duration(float64(time.Second)/float64(rate)*1.10 + 0.5)
	}
	return out
}

func NewCoordinator(ledger string, rates map[string]time.Duration) *Coordinator {
	return newCoordinator(ledger, rates, nil)
}

func newCoordinator(ledger string, rates map[string]time.Duration, appendFailure func(map[string]any) error) *Coordinator {
	return newCoordinatorWithSync(ledger, rates, appendFailure, nil)
}

func newCoordinatorWithSync(ledger string, rates map[string]time.Duration, appendFailure func(map[string]any) error, syncFile func(*os.File) error) *Coordinator {
	if rates == nil {
		rates = officialRateTable()
	}
	migrations := migrateLedgerModes(ledger, defaultLedgerKeep)
	c := &Coordinator{
		writer: &ledgerWriter{wake: make(chan struct{}, 1), done: make(chan struct{})}, ledgerCompleted: make(chan *ledgerWrite, maxPendingLedgerRecords), ledgerSync: syncFile,
		durableStates: map[string]json.RawMessage{}, stateOps: make(chan func(map[string]*trState)), requests: make(chan *pending), reports: make(chan Report, 1024),
		stop: make(chan struct{}), done: make(chan struct{}), rates: rates,
		ledger: ledger, appendFailure: appendFailure,
		granted: map[string]uint64{}, results: map[string]uint64{}, waitMS: map[string]uint64{},
		waitSamples: map[string][]uint64{}, brokerSamples: map[string][]uint64{},
		runaway: map[string]uint64{}, shutdownReject: map[string]uint64{}, restored: map[string]uint64{}, progress: map[string]*workProgress{},
		modeMigrations: migrations,
		ledgerMaxBytes: defaultLedgerMaxBytes, ledgerKeep: defaultLedgerKeep,
	}
	go c.runLedgerWriter()
	c.healthy.Store(true)
	c.heartbeat.Store(time.Now().UnixNano())
	if err := c.appendEntry(map[string]any{"timestamp": time.Now().UTC().Format(time.RFC3339Nano), "kind": "coordinator_start"}); err != nil {
		c.healthy.Store(false)
	}
	go c.run()
	return c
}

func (c *Coordinator) Ready() error {
	if err := c.admissionReady(); err != nil {
		return err
	}
	status := c.LedgerStatus()
	if status.Stalled {
		return fmt.Errorf("LS coordinator ledger delayed: pending_records=%d oldest_pending_ms=%d", status.Pending, status.OldestMS)
	}
	return nil
}

func (c *Coordinator) admissionReady() error {
	if !c.healthy.Load() {
		return errors.New("LS coordinator ledger is not durable")
	}
	if stopped(c.stop) {
		return errors.New("LS coordinator stopped")
	}
	return c.schedulerReady()
}

func (c *Coordinator) Close() {
	c.stopScheduling()
	c.closeLedgerWriter()
}

func (c *Coordinator) Acquire(ctx context.Context, req AcquireRequest) (Permit, error) {
	req.TR = strings.TrimSpace(req.TR)
	req.Caller = strings.TrimSpace(req.Caller)
	if req.TR == "" || req.Caller == "" {
		return Permit{}, errors.New("caller and tr are required")
	}
	if _, ok := c.rates[req.TR]; !ok {
		return Permit{}, fmt.Errorf("LS TR %s has no verified rate-table entry", req.TR)
	}
	lane, err := parseLane(req.Lane)
	if err != nil {
		return Permit{}, err
	}
	req.ExpectedMS = expectedDuration(lane, req.ExpectedMS).Milliseconds()
	id := fmt.Sprintf("ls-%d-%d", time.Now().UTC().UnixMilli(), c.sequence.Add(1))
	p := &pending{id: id, request: req, lane: lane, enqueued: time.Now(), ctx: ctx, response: make(chan permitResult, 1)}
	select {
	case c.requests <- p:
	case <-ctx.Done():
		return Permit{}, ctx.Err()
	case <-c.stop:
		return Permit{}, errors.New("LS coordinator stopped")
	}
	select {
	case result := <-p.response:
		return result.permit, result.err
	case <-ctx.Done():
		// If cancellation races a grant, return its held slot to the scheduler.
		go func() {
			select {
			case r := <-p.response:
				c.Release(r.permit)
			case <-c.stop:
			}
		}()
		return Permit{}, ctx.Err()
	case <-c.stop:
		return Permit{}, errors.New("LS coordinator stopped")
	}
}

func (c *Coordinator) Report(report Report) {
	if report.KeyID != "" {
		c.stateOp(func(states map[string]*trState) { c.applyReport(states, report) })
		return
	}
	select {
	case c.reports <- report:
	case <-c.stop:
	}
}

func effectiveLane(p *pending, now time.Time) Lane {
	// Background work gains one lane every 15 seconds and can eventually reach
	// the front. This proves non-starvation without letting a queued sweep reserve
	// future slots ahead of a newly arrived interactive request.
	aged := int(now.Sub(p.enqueued) / (15 * time.Second))
	value := int(p.lane) - aged
	if value < int(LaneExecution) {
		value = int(LaneExecution)
	}
	return Lane(value)
}

func choose(queue []*pending, states map[string]*trState, now time.Time) (int, time.Time) {
	best := -1
	var wake time.Time
	for i, p := range queue {
		select {
		case <-p.ctx.Done():
			continue
		default:
		}
		state := states[p.request.TR]
		if state.pendingGrant != "" || state.owner != "" {
			continue
		}
		due := state.nextAllowed
		if p.lane != LaneExecution {
			if ready := responseDue(state, now); ready.After(due) {
				due = ready
			}
		}
		if state.circuitOpen.After(due) {
			due = state.circuitOpen
		}
		if due.After(now) {
			if wake.IsZero() || due.Before(wake) {
				wake = due
			}
			continue
		}
		if best < 0 || effectiveLane(p, now) < effectiveLane(queue[best], now) ||
			(effectiveLane(p, now) == effectiveLane(queue[best], now) && p.enqueued.Before(queue[best].enqueued)) {
			best = i
		}
	}
	return best, wake
}

func compactCanceled(queue []*pending) []*pending {
	out := queue[:0]
	for _, p := range queue {
		select {
		case <-p.ctx.Done():
			p.response <- permitResult{err: p.ctx.Err()}
		default:
			out = append(out, p)
		}
	}
	return out
}

func (c *Coordinator) permitAdmissionError(req AcquireRequest) error {
	if !c.healthy.Load() {
		return errors.New("LS coordinator ledger is not durable")
	}
	if c.pool != nil && req.targetKey == "" && c.pool.allUnavailable(req.TR, req.Lane) {
		return errCredentialUnavailable
	}
	return nil
}

func (c *Coordinator) run() {
	defer close(c.done)
	states := map[string]*trState{}
	for tr := range c.rates {
		states[tr] = &trState{}
	}
	c.restoreRateState(states)
	queue := []*pending{}
	waiting := map[string]*pending{}
	timer := time.NewTimer(time.Hour)
	if !timer.Stop() {
		<-timer.C
	}
	defer timer.Stop()
	for {
		c.heartbeat.Store(time.Now().UnixNano())
		now := time.Now()
		queue = compactCanceled(queue)
		live := queue[:0]
		for _, p := range queue {
			if err := c.permitAdmissionError(p.request); err != nil {
				p.response <- permitResult{err: err}
			} else {
				live = append(live, p)
			}
		}
		queue = live
		for {
			// Failed durability closes admission. Slow durability pauses new grants,
			// while this loop continues processing completions, reports and shutdown.
			if !c.healthy.Load() {
				for _, p := range queue {
					p.response <- permitResult{err: errors.New("LS coordinator ledger is not durable")}
				}
				queue = nil
				break
			}
			if c.LedgerStatus().Stalled {
				break
			}
			if stopped(c.stop) {
				break
			}
			index, key, _ := c.choosePool(queue, states, now)
			if index < 0 {
				break
			}
			p := queue[index]
			queue = append(queue[:index], queue[index+1:]...)
			state := poolState(states, key, p.request.TR)
			state.pendingGrant = p.id
			state.nextAllowed = now.Add(c.rates[p.request.TR])
			permit := Permit{KeyID: key, held: p.request.hold, ID: p.id, TR: p.request.TR, Lane: p.lane.String(), WaitMS: now.Sub(p.enqueued).Milliseconds(), ExpectedMS: p.request.ExpectedMS, GrantedAt: now.UTC().Format(time.RFC3339Nano), ExecutionWindow: p.request.ExecutionWindow}
			waiting[p.id] = p
			complete := func(err error) {
				delete(waiting, p.id)
				c.mu.Lock()
				c.queued = len(queue) + len(waiting)
				c.mu.Unlock()
				state.pendingGrant = ""
				if stopped(c.stop) {
					c.mu.Lock()
					c.shutdownReject[p.request.TR+"|"+p.lane.String()]++
					c.mu.Unlock()
					if err == nil {
						err = errors.New("LS coordinator stopped")
					}
					_, _ = c.queueLedger(map[string]any{"timestamp": time.Now().UTC().Format(time.RFC3339Nano), "kind": "shutdown_reject", "id": p.id, "caller": p.request.Caller, "tr": p.request.TR, "lane": p.lane.String(), "detail": "stopped before durable permit delivery"}, nil)
				}
				if err == nil && !c.healthy.Load() {
					err = errors.New("LS coordinator ledger is not durable")
				}
				if err == nil {
					err = p.ctx.Err()
				}
				if err != nil {
					p.response <- permitResult{err: err}
					return
				}
				if p.request.hold {
					state.owner = p.id
				}
				if next := time.Now().Add(c.rates[p.request.TR]); next.After(state.nextAllowed) {
					state.nextAllowed = next
				}
				c.mu.Lock()
				grantKey := rateKey(key, p.request.TR) + "|" + p.lane.String()
				c.granted[grantKey]++
				c.waitMS[grantKey] += uint64(max(permit.WaitMS, 0))
				c.waitSamples[grantKey] = boundedSample(c.waitSamples[grantKey], uint64(max(permit.WaitMS, 0)))
				c.mu.Unlock()
				// The only permit-delivery boundary is this fsync completion event.
				p.response <- permitResult{permit: permit}
			}
			if err := c.appendGrant(p, permit, complete); err != nil {
				complete(err)
			}
			now = time.Now()
		}
		c.mu.Lock()
		c.queued = len(queue) + len(waiting)
		c.mu.Unlock()
		_, _, wake := c.choosePool(queue, states, time.Now())
		var timerC <-chan time.Time
		if !wake.IsZero() {
			delay := max(time.Until(wake), time.Millisecond)
			timer.Reset(delay)
			timerC = timer.C
		}
		select {
		case fn := <-c.stateOps:
			fn(states)
		case job := <-c.ledgerCompleted:
			if job.complete != nil {
				job.complete(job.err)
			}
		case p := <-c.requests:
			if err := c.permitAdmissionError(p.request); err != nil {
				p.response <- permitResult{err: err}
				continue
			}
			c.registerExpectedWork(p.request, p.enqueued)
			queue = append(queue, p)
		case report := <-c.reports:
			c.applyReport(states, report)
		case <-timerC:
		case <-time.After(time.Second):
		case <-c.stop:
			for _, p := range waiting {
				queue = append(queue, p)
			}
			for _, p := range queue {
				key := p.request.TR + "|" + p.lane.String()
				c.mu.Lock()
				c.shutdownReject[key]++
				c.mu.Unlock()
				_, _ = c.queueLedger(map[string]any{"timestamp": time.Now().UTC().Format(time.RFC3339Nano), "kind": "shutdown_reject", "id": p.id, "caller": p.request.Caller, "tr": p.request.TR, "lane": p.lane.String(), "cursor": p.request.Cursor, "work_unit": p.request.WorkUnit, "detail": "coordinator stopped before durable permit delivery"}, nil)
				p.response <- permitResult{err: errors.New("LS coordinator stopped")}
			}
			c.mu.Lock()
			c.queued = 0
			c.mu.Unlock()
			return
		}
		if timerC != nil && !timer.Stop() {
			select {
			case <-timer.C:
			default:
			}
		}
	}
}

func boundedSample(samples []uint64, value uint64) []uint64 {
	if len(samples) >= 10_000 {
		copy(samples, samples[len(samples)-8_000:])
		samples = samples[:8_000]
	}
	return append(samples, value)
}

func (c *Coordinator) ObserveBrokerWait(tr, lane string, waitMS int64, keyID ...string) {
	key := tr + "|" + lane
	if len(keyID) > 0 {
		key = rateKey(keyID[0], tr) + "|" + lane
	}
	c.mu.Lock()
	c.brokerSamples[key] = boundedSample(c.brokerSamples[key], uint64(max(waitMS, 0)))
	c.mu.Unlock()
}

func percentile(samples []uint64, quantile float64) uint64 {
	if len(samples) == 0 {
		return 0
	}
	ordered := append([]uint64(nil), samples...)
	sort.Slice(ordered, func(i, j int) bool { return ordered[i] < ordered[j] })
	index := int(float64(len(ordered)-1) * quantile)
	return ordered[index]
}

const (
	progressEntryTTL   = time.Hour
	maxProgressEntries = 4096
)

// pruneProgress drops work-units that were cancelled or failed without a Done
// report, so c.progress cannot grow for the life of the process.
func (c *Coordinator) pruneProgress(now time.Time) {
	for key, p := range c.progress {
		if now.Sub(p.lastProgressAt) > progressEntryTTL {
			delete(c.progress, key)
		}
	}
	for len(c.progress) > maxProgressEntries {
		oldestKey := ""
		var oldest time.Time
		for key, p := range c.progress {
			if oldestKey == "" || p.lastProgressAt.Before(oldest) {
				oldestKey, oldest = key, p.lastProgressAt
			}
		}
		delete(c.progress, oldestKey)
	}
}

func (c *Coordinator) registerExpectedWork(request AcquireRequest, startedAt time.Time) {
	if strings.TrimSpace(request.WorkUnit) == "" {
		return
	}
	c.pruneProgress(startedAt)
	key := strings.Join([]string{strings.TrimSpace(request.Caller), strings.TrimSpace(request.TR), strings.TrimSpace(request.WorkUnit)}, "|")
	progress := c.progress[key]
	if progress == nil {
		progress = &workProgress{lastProgressAt: startedAt, startedAt: startedAt}
		c.progress[key] = progress
	}
	if progress.expected <= 0 && request.ExpectedMS > 0 {
		progress.expected = time.Duration(request.ExpectedMS) * time.Millisecond
	}
}

func (c *Coordinator) applyReport(states map[string]*trState, report Report) {
	report.Result = strings.ToLower(strings.TrimSpace(report.Result))
	state := states[rateKey(report.KeyID, report.TR)]
	if state != nil && report.Sent {
		if report.Done && guardsResponse(report.Lane) {
			finishResponse(state, report.ID, time.Now())
		}
		if !report.callerCanceled {
			switch report.Result {
			case "throttle", "transport_error", "http_5xx":
				state.failures++
				if report.Result == "throttle" {
					state.nextAllowed = time.Now().Add(c.rates[report.TR] * time.Duration(min(state.failures+1, 10)))
				}
				if state.failures >= 12 {
					state.circuitOpen = time.Now().Add(30 * time.Second)
				}
			case "success", "empty", "http_4xx", "broker_rejected":
				state.failures = 0
			}
		}
		if c.reportIsRunaway(report) {
			state.circuitOpen = time.Now().Add(30 * time.Second)
		}
	}
	if state != nil {
		_ = c.persistRate(report.KeyID, report.TR, state)
	}
	c.mu.Lock()
	c.results[rateKey(report.KeyID, report.TR)+"|"+report.Result]++
	c.mu.Unlock()
	c.appendLedger(report)
}

func progressKey(report Report) string {
	return strings.Join([]string{
		strings.TrimSpace(report.Caller),
		strings.TrimSpace(report.TR),
		strings.TrimSpace(report.WorkUnit),
	}, "|")
}

// reportIsRunaway uses caller-reported progress plus cursor movement. It never
// caps normal total work: only one work-unit repeating the same cursor or making
// no progress for a bounded interval opens the short retry circuit.
func (c *Coordinator) reportIsRunaway(report Report) bool {
	if strings.TrimSpace(report.WorkUnit) == "" {
		return false
	}
	now := time.Now()
	c.pruneProgress(now)
	key := progressKey(report)
	if report.Done {
		delete(c.progress, key)
		return false
	}
	progress := c.progress[key]
	if progress == nil {
		progress = &workProgress{lastProgressAt: now, startedAt: now}
		c.progress[key] = progress
	}
	if progress.expected <= 0 && report.ExpectedMS > 0 {
		progress.expected = time.Duration(report.ExpectedMS) * time.Millisecond
	}
	progress.reports++
	cursor := strings.TrimSpace(report.Cursor)
	cursorMoved := cursor != "" && progress.lastCursor != "" && cursor != progress.lastCursor
	if report.Progress || cursorMoved {
		progress.lastProgressAt = now
		// expected_ms is the expected duration of one useful permit/page, not
		// a wall-clock limit for the whole pagination work unit. Rebase it
		// whenever the caller proves forward progress.
		progress.startedAt = now
		progress.repeatedCursor = 0
	} else if cursor != "" && cursor == progress.lastCursor {
		progress.repeatedCursor++
	}
	if cursor != "" {
		progress.lastCursor = cursor
	}
	runaway := progress.repeatedCursor >= runawayRepeatedCursor ||
		(progress.reports >= 3 && now.Sub(progress.lastProgressAt) >= runawayNoProgressDuration) ||
		(progress.expected > 0 && now.Sub(progress.startedAt) >= runawayExpectedMultiplier*progress.expected)
	if runaway {
		c.mu.Lock()
		c.runaway[rateKey(report.KeyID, report.TR)+"|"+report.WorkUnit]++
		c.mu.Unlock()
		progress.lastProgressAt = now
		progress.startedAt = now
		progress.repeatedCursor = 0
	}
	return runaway
}

func (c *Coordinator) appendLedger(report Report) {
	_, _ = c.queueLedger(map[string]any{"timestamp": time.Now().UTC().Format(time.RFC3339Nano), "kind": "report", "report": report}, nil)
}

func (c *Coordinator) appendGrant(p *pending, permit Permit, complete func(error)) error {
	_, err := c.queueLedger(map[string]any{
		"timestamp": time.Now().UTC().Format(time.RFC3339Nano), "kind": "grant",
		"id": permit.ID, "key_id": permit.KeyID, "caller": p.request.Caller, "tr": p.request.TR,
		"lane": permit.Lane, "cursor": p.request.Cursor, "work_unit": p.request.WorkUnit,
		"wait_ms": permit.WaitMS, "expected_ms": permit.ExpectedMS,
	}, complete)
	return err
}

// restoreRateState keeps a coordinator restart from creating a burst window.
// Granted permits are durable in the append-only ledger, so the newest grant per
// TR restores only the remaining official spacing; caller checkpoints remain the
// authority for business progress.
// Replay oldest rotation first; legacy grants without key_id are migrated to
// PROD when the immutable credential inventory is installed.
func (c *Coordinator) readRateLedger(visit func([]byte)) {
	if strings.TrimSpace(c.ledger) == "" {
		return
	}
	c.mu.RLock()
	keep := c.ledgerKeep
	c.mu.RUnlock()
	c.ledgerMu.Lock()
	defer c.ledgerMu.Unlock()
	for index := keep; index >= 0; index-- {
		path := c.ledger
		if index > 0 {
			path = fmt.Sprintf("%s.%d", path, index)
		}
		file, err := os.Open(path)
		if err != nil {
			continue
		}
		scanner := bufio.NewScanner(file)
		scanner.Buffer(make([]byte, 64<<10), 1<<20)
		for scanner.Scan() {
			c.retainState(scanner.Bytes())
			visit(scanner.Bytes())
		}
		_ = file.Close()
	}
}
func (c *Coordinator) restoreRateState(states map[string]*trState) {
	c.readRateLedger(func(raw []byte) {
		var e struct {
			Kind, TR, Timestamp, ID, Lane string
			KeyID                         string `json:"key_id"`
			Next                          string `json:"next_allowed"`
			Circuit                       string `json:"circuit_open"`
			Failures                      int    `json:"failures"`
		}
		if json.Unmarshal(raw, &e) != nil {
			return
		}
		interval, ok := c.rates[e.TR]
		if !ok {
			return
		}
		state := poolState(states, e.KeyID, e.TR)
		switch e.Kind {
		case "grant", "send_started":
			at, err := time.Parse(time.RFC3339Nano, e.Timestamp)
			if err == nil && at.Add(interval).After(state.nextAllowed) {
				state.nextAllowed = at.Add(interval)
			}
		case "send_terminal":
			if at, err := time.Parse(time.RFC3339Nano, e.Timestamp); err == nil && guardsResponse(e.Lane) {
				if next := at.Add(responseProtectionInterval); next.After(state.responseReady) {
					state.responseReady = next
				}
			}
		case "rate_state":
			next, err := time.Parse(time.RFC3339Nano, e.Next)
			if err == nil && next.After(state.nextAllowed) {
				state.nextAllowed = next
			}
			state.circuitOpen, _ = time.Parse(time.RFC3339Nano, e.Circuit)
			state.failures = e.Failures
		}
	})
	for key, state := range states {
		if state.nextAllowed.After(time.Now()) {
			c.mu.Lock()
			c.restored[key]++
			c.mu.Unlock()
			_ = c.appendEntry(map[string]any{"kind": "restart_restore", "timestamp": time.Now().UTC().Format(time.RFC3339Nano), "rate_key": key, "remaining_ms": time.Until(state.nextAllowed).Milliseconds()})
		}
	}
}
func (c *Coordinator) restoreKeyHealth(pool *credentialPool) {
	c.readRateLedger(func(raw []byte) {
		var e struct {
			Kind  string
			KeyID string `json:"key_id"`
			Until string
		}
		if json.Unmarshal(raw, &e) != nil || e.Kind != "key_health" {
			return
		}
		if _, ok := pool.credential(e.KeyID); !ok {
			return
		}
		if e.Until == "" {
			delete(pool.health, e.KeyID)
		} else if until, err := time.Parse(time.RFC3339Nano, e.Until); err == nil {
			pool.health[e.KeyID] = keyHealth{Until: until}
		}
	})
}

// migrateLedgerModes closes the historical 0644 gap as well as protecting new
// files. Ledger content is not rewritten; only the explicit coordinator files
// and their bounded rotations are narrowed to the policy mode.
func migrateLedgerModes(ledger string, keep int) uint64 {
	if strings.TrimSpace(ledger) == "" {
		return 0
	}
	var changed uint64
	for index := 0; index <= keep; index++ {
		path := ledger
		if index > 0 {
			path = fmt.Sprintf("%s.%d", ledger, index)
		}
		info, err := os.Stat(path)
		if err != nil || info.Mode().Perm() == 0o640 {
			continue
		}
		if os.Chmod(path, 0o640) == nil {
			changed++
		}
	}
	return changed
}

// A key may be idle longer than every retained rotation. Carry its last
// health/circuit record into each new segment so restart cannot clear it.
func (c *Coordinator) retainState(raw []byte) {
	var event struct {
		Kind  string
		KeyID string `json:"key_id"`
		TR    string
	}
	if json.Unmarshal(raw, &event) != nil || (event.Kind != "rate_state" && event.Kind != "key_health") {
		return
	}
	id := event.Kind + "|" + event.KeyID + "|" + event.TR
	c.durableStates[id] = append(json.RawMessage(nil), raw...)
}

func (c *Coordinator) writeEntry(body []byte) error {
	c.ledgerMu.Lock()
	defer c.ledgerMu.Unlock()
	if c.appendFailure != nil {
		var entry map[string]any
		if err := json.Unmarshal(body, &entry); err != nil {
			return c.failLedger(err)
		}
		if err := c.appendFailure(entry); err != nil {
			return c.failLedger(err)
		}
	}
	if strings.TrimSpace(c.ledger) == "" {
		return c.failLedger(errors.New("ledger path is empty"))
	}
	if err := os.MkdirAll(filepath.Dir(c.ledger), 0o750); err != nil {
		return c.failLedger(err)
	}
	c.retainState(body)
	rotated := c.rotateLedgerIfNeeded(int64(len(body) + 1))
	file, err := os.OpenFile(c.ledger, os.O_CREATE|os.O_APPEND|os.O_WRONLY, 0o640)
	if err != nil {
		return c.failLedger(err)
	}
	defer file.Close()
	if rotated {
		for _, state := range c.durableStates {
			if _, err := file.Write(append(append([]byte(nil), state...), '\n')); err != nil {
				return c.failLedger(err)
			}
		}
	}
	if _, err := file.Write(append(body, '\n')); err != nil {
		return c.failLedger(err)
	}
	syncFile := c.ledgerSync
	if syncFile == nil {
		syncFile = (*os.File).Sync
	}
	if err := syncFile(file); err != nil {
		return c.failLedger(err)
	}
	return nil
}

func (c *Coordinator) rotateLedgerIfNeeded(incoming int64) bool {
	c.mu.RLock()
	ledgerMaxBytes := c.ledgerMaxBytes
	ledgerKeep := c.ledgerKeep
	c.mu.RUnlock()
	if ledgerMaxBytes <= 0 || ledgerKeep <= 0 {
		return false
	}
	info, err := os.Stat(c.ledger)
	if err != nil || info.Size()+incoming <= ledgerMaxBytes {
		return false
	}
	_ = os.Remove(fmt.Sprintf("%s.%d", c.ledger, ledgerKeep))
	for index := ledgerKeep - 1; index >= 1; index-- {
		from := fmt.Sprintf("%s.%d", c.ledger, index)
		to := fmt.Sprintf("%s.%d", c.ledger, index+1)
		_ = os.Rename(from, to)
	}
	return os.Rename(c.ledger, c.ledger+".1") == nil
}

func (c *Coordinator) Metrics() string {
	c.mu.RLock()
	defer c.mu.RUnlock()
	var body strings.Builder
	fmt.Fprintf(&body, "# HELP ls_coordinator_queue Current queued LS requests.\n# TYPE ls_coordinator_queue gauge\nls_coordinator_queue %d\n", c.queued)
	grantKeys := make([]string, 0, len(c.granted))
	for key := range c.granted {
		grantKeys = append(grantKeys, key)
	}
	sort.Strings(grantKeys)
	for _, key := range grantKeys {
		keyID, tr, lane := metricParts(key)
		parts := []string{tr, lane}
		fmt.Fprintf(&body, "ls_coordinator_grants_total{key_id=%q,tr=%q,lane=%q} %d\n", keyID, parts[0], parts[1], c.granted[key])
		fmt.Fprintf(&body, "ls_coordinator_wait_milliseconds_total{key_id=%q,tr=%q,lane=%q} %d\n", keyID, parts[0], parts[1], c.waitMS[key])
		for _, quantile := range []struct {
			name  string
			value float64
		}{{"p50", .50}, {"p95", .95}, {"p99", .99}} {
			fmt.Fprintf(&body, "ls_coordinator_queue_wait_milliseconds{key_id=%q,tr=%q,lane=%q,quantile=%q} %d\n", keyID, parts[0], parts[1], quantile.name, percentile(c.waitSamples[key], quantile.value))
			fmt.Fprintf(&body, "ls_coordinator_broker_wait_milliseconds{key_id=%q,tr=%q,lane=%q,quantile=%q} %d\n", keyID, parts[0], parts[1], quantile.name, percentile(c.brokerSamples[key], quantile.value))
		}
	}
	keys := make([]string, 0, len(c.results))
	for key := range c.results {
		keys = append(keys, key)
	}
	sort.Strings(keys)
	for _, key := range keys {
		keyID, tr, result := metricParts(key)
		fmt.Fprintf(&body, "ls_coordinator_reports_total{key_id=%q,tr=%q,result=%q} %d\n", keyID, tr, result, c.results[key])
	}
	runawayKeys := make([]string, 0, len(c.runaway))
	for key := range c.runaway {
		runawayKeys = append(runawayKeys, key)
	}
	sort.Strings(runawayKeys)
	for _, key := range runawayKeys {
		keyID, tr, work := metricParts(key)
		fmt.Fprintf(&body, "ls_coordinator_runaway_circuits_total{key_id=%q,tr=%q,work_unit=%q} %d\n", keyID, tr, work, c.runaway[key])
	}
	shutdownKeys := make([]string, 0, len(c.shutdownReject))
	for key := range c.shutdownReject {
		shutdownKeys = append(shutdownKeys, key)
	}
	sort.Strings(shutdownKeys)
	for _, key := range shutdownKeys {
		parts := strings.SplitN(key, "|", 2)
		fmt.Fprintf(&body, "ls_coordinator_shutdown_rejections_total{tr=%q,lane=%q} %d\n", parts[0], parts[1], c.shutdownReject[key])
	}
	restoredKeys := make([]string, 0, len(c.restored))
	for key := range c.restored {
		restoredKeys = append(restoredKeys, key)
	}
	sort.Strings(restoredKeys)
	for _, key := range restoredKeys {
		if keyID, tr, ok := strings.Cut(key, "|"); ok {
			fmt.Fprintf(&body, "ls_coordinator_restart_restored_tr_total{key_id=%q,tr=%q} %d\n", keyID, tr, c.restored[key])
		} else {
			fmt.Fprintf(&body, "ls_coordinator_restart_restored_tr_total{tr=%q} %d\n", key, c.restored[key])
		}
	}
	fmt.Fprintf(&body, "ls_coordinator_ledger_mode_migrations_total %d\n", c.modeMigrations)
	return body.String()
}
