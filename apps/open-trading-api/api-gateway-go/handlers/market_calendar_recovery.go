//go:build us_calendar_recovery

package handlers

// One explicitly approved maintenance slot, not a change to CAL-0e's automatic
// budget. This file is absent from ordinary service builds. All network creation
// is delayed until native preflight succeeds; replay never creates a client.
import (
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"os"
	"path/filepath"
	"regexp"
	"sort"
	"strings"
	"syscall"
	"time"

	"github.com/fentanest/mytradingdesk/pkg/svckit/fsutil"
	lsbroker "github.com/koreainvestment/open-trading-api/api-gateway-go/ls"
)

const USRecoveryBase = "e26b7c818b91e2af75e3607c2d8f155c96433f4f"

var recoveryDates = []string{"20261005", "20261006", "20261007", "20261008", "20261009", "20261012", "20261013"}
var recoverySHA = regexp.MustCompile(`^[0-9a-f]{64}$`)
var recoveryID = regexp.MustCompile(`^[a-zA-Z0-9][a-zA-Z0-9_-]{0,63}$`)

type USRecoveryDate struct {
	Date         string            `json:"date"`
	ExpectedUsed int               `json:"expected_used"`
	PointerSHA   string            `json:"pointer_sha256"`
	MarkerSHA    string            `json:"first_marker_sha256"`
	HistorySHA   map[string]string `json:"history_sha256"`
	RawSHA       []string          `json:"known_raw_sha256"`
	// Explicit approval of an already-consumed slot, for no-send completion only.
	Claim07SHA  string `json:"claim_07_sha256,omitempty"`
	Record07SHA string `json:"record_07_sha256,omitempty"`
}
type USRecoveryRuntime struct {
	Revision       string `json:"revision"`
	Hostname       string `json:"hostname"`
	GatewaySHA     string `json:"gateway_binary_sha256"`
	CoordinatorURL string `json:"coordinator_url"`
}
type USRecoveryApproval struct {
	SchemaVersion          int               `json:"schema_version"`
	RunID                  string            `json:"run_id"`
	BaseRevision           string            `json:"base_revision"`
	ToolSourceSHA          string            `json:"tool_source_sha256"`
	BinarySHA              string            `json:"binary_sha256"`
	Runtime                USRecoveryRuntime `json:"runtime"`
	DataRoot               string            `json:"data_root"`
	NotBefore              time.Time         `json:"not_before"`
	ExpiresAt              time.Time         `json:"expires_at"`
	SettledDate            string            `json:"settled_date"`
	ExecutionApproved      bool              `json:"root_execution_approved"`
	ReviewID               string            `json:"independent_review_id"`
	AllowNoSendFinish      bool              `json:"allow_no_send_finish_after_expiry"`
	AcceptTransportRetries bool              `json:"accept_existing_transport_retries"`
	ProjectionReady        bool              `json:"root_attests_native_projection_ready"`
	ExclusiveWriter        bool              `json:"root_attests_no_other_manual_writer"`
	Dates                  []USRecoveryDate  `json:"dates"`
	SendDates              []string          `json:"send_dates"`
}
type USRecoveryResult struct {
	Mode         string            `json:"mode"`
	Dates        map[string]string `json:"dates"`
	LogicalCalls int               `json:"logical_calls_this_invocation"`
	PhysicalHTTP string            `json:"physical_http"`
	Acceptance   string            `json:"acceptance"`
}

// Hooks belong only to the finite helper. The CLI supplies native identity,
// signed coordinator client, and a real clock. Tests supply loopback fixtures.
type USRecoveryHooks struct {
	CheckRuntime func() error
	NewClient    func(date string, deadline time.Time) (*lsbroker.Client, error)
	Now          func() time.Time
	Wait         func(context.Context, time.Duration) error
}

func ValidateUSRecoveryApproval(a USRecoveryApproval, digest string) error {
	if a.SchemaVersion != 1 || a.BaseRevision != USRecoveryBase || !recoveryID.MatchString(a.RunID) || !recoverySHA.MatchString(digest) {
		return errors.New("invalid recovery identity")
	}
	if !recoverySHA.MatchString(a.ToolSourceSHA) || !recoverySHA.MatchString(a.BinarySHA) || a.Runtime.Revision != USRecoveryBase || a.Runtime.Hostname == "" || !recoverySHA.MatchString(a.Runtime.GatewaySHA) || a.Runtime.CoordinatorURL == "" {
		return errors.New("missing binary/source/runtime binding")
	}
	if !filepath.IsAbs(a.DataRoot) || filepath.Clean(a.DataRoot) != a.DataRoot || a.NotBefore.IsZero() || !a.ExpiresAt.After(a.NotBefore) || len(a.Dates) != len(recoveryDates) {
		return errors.New("invalid recovery scope/window")
	}
	if usCalendarSettledDate(a.NotBefore) != a.SettledDate || usCalendarSettledDate(a.ExpiresAt) != a.SettledDate {
		return errors.New("approval crosses settled-date boundary")
	}
	sends := map[string]bool{}
	for _, date := range a.SendDates {
		if sends[date] || !containsString(recoveryDates, date) {
			return errors.New("invalid/duplicate send date")
		}
		sends[date] = true
	}
	for i, d := range a.Dates {
		if d.Date != recoveryDates[i] || d.ExpectedUsed != 6 || !recoverySHA.MatchString(d.PointerSHA) || !recoverySHA.MatchString(d.MarkerSHA) || len(d.HistorySHA) != 11 || d.HistorySHA["06.json"] != d.PointerSHA {
			return errors.New("exact seven dates and six immutable attempts required")
		}
		for n := 1; n <= 6; n++ {
			if !recoverySHA.MatchString(d.HistorySHA[fmt.Sprintf("%02d.json", n)]) {
				return errors.New("missing history hash")
			}
			if n > 1 && !recoverySHA.MatchString(d.HistorySHA[fmt.Sprintf("%02d.claim.json", n)]) {
				return errors.New("missing claim hash")
			}
		}
		for _, hash := range d.RawSHA {
			if !recoverySHA.MatchString(hash) {
				return errors.New("invalid original raw hash")
			}
		}
		if d.Claim07SHA != "" || d.Record07SHA != "" {
			if sends[d.Date] || !recoverySHA.MatchString(d.Claim07SHA) || !recoverySHA.MatchString(d.Record07SHA) {
				return errors.New("consumed 07 cannot be approved for resend")
			}
		}
	}
	return nil
}

func recoveryRead(path string) ([]byte, error) {
	info, err := os.Lstat(path)
	if err != nil {
		return nil, err
	}
	if !info.Mode().IsRegular() || info.Size() > 8<<20 {
		return nil, errors.New("nonregular or oversized recovery evidence")
	}
	return os.ReadFile(path)
}
func recoveryMatch(path, hash string) ([]byte, error) {
	b, err := recoveryRead(path)
	if err != nil {
		return nil, err
	}
	if calendarHash(b) != hash {
		return nil, errors.New("recovery evidence SHA mismatch")
	}
	return b, nil
}
func recoveryDirectory(path string) error {
	resolved, err := filepath.EvalSymlinks(path)
	if err != nil || resolved != path {
		return errors.New("recovery directory missing or symlinked")
	}
	info, err := os.Stat(path)
	if err != nil || !info.IsDir() {
		return errors.New("invalid recovery directory")
	}
	return nil
}
func recoveryAbsent(path string) error {
	_, err := os.Lstat(path)
	if errors.Is(err, os.ErrNotExist) {
		return nil
	}
	return errors.New("07 exists or cannot be checked; consumed slot cannot resend")
}
func recoveryAuthorized(a USRecoveryApproval) error {
	if !a.ExecutionApproved || strings.TrimSpace(a.ReviewID) == "" || !a.AllowNoSendFinish || !a.AcceptTransportRetries || !a.ProjectionReady || !a.ExclusiveWriter {
		return errors.New("Root execution/review/finish/transport/projection/ownership approval missing")
	}
	return nil
}
func recoveryWindow(a USRecoveryApproval, now time.Time) error {
	if now.Before(a.NotBefore) || !now.Before(a.ExpiresAt) || usCalendarSettledDate(now) != a.SettledDate {
		return errors.New("recovery execution window closed")
	}
	return nil
}

// Baseline validation never repairs files. Only exact approved 07 records may
// differ from the retained 06 pointer. Extra attempts, symlinks and orphan 07s
// fail closed, including after a crash before the first HTTP request.
func (s *MarketCalendarService) recoveryBaseline(a USRecoveryApproval, completed map[string]string) error {
	if err := recoveryDirectory(a.DataRoot); err != nil {
		return err
	}
	for _, path := range []string{s.root, filepath.Join(s.root, "provider-raw"), filepath.Join(s.root, "provider-cache", "ls-us")} {
		if err := recoveryDirectory(path); err != nil {
			return err
		}
	}
	for _, d := range a.Dates {
		if err := recoveryDirectory(s.usAttemptDir("ls-us", d.Date)); err != nil {
			return err
		}
		marker, err := recoveryMatch(s.attemptPath("ls-us", d.Date), d.MarkerSHA)
		if err != nil {
			return err
		}
		var m struct{ Date, Provider, ClaimedAt string }
		// The timestamp's JSON name differs from the Go identifier.
		var markerFields map[string]json.RawMessage
		if json.Unmarshal(marker, &markerFields) != nil {
			return errors.New("invalid first marker")
		}
		_ = json.Unmarshal(markerFields["date"], &m.Date)
		_ = json.Unmarshal(markerFields["provider"], &m.Provider)
		_ = json.Unmarshal(markerFields["claimed_at"], &m.ClaimedAt)
		if m.Date != d.Date || m.Provider != "ls-us" || parseCalendarTime(m.ClaimedAt).IsZero() {
			return errors.New("first marker identity/time invalid")
		}
		for name, hash := range d.HistorySHA {
			b, err := recoveryMatch(filepath.Join(s.usAttemptDir("ls-us", d.Date), name), hash)
			if err != nil {
				return err
			}
			if strings.HasSuffix(name, ".claim.json") {
				var c usRequeryClaim
				if json.Unmarshal(b, &c) != nil || c.Date != d.Date || c.Provider != "ls-us" || fmt.Sprintf("%02d.claim.json", c.Attempt) != name || parseCalendarTime(c.ClaimedAt).IsZero() {
					return errors.New("baseline claim identity/time invalid")
				}
			} else {
				var r calendarProviderRecord
				if json.Unmarshal(b, &r) != nil || r.Date != d.Date || r.Provider != "ls" || parseCalendarTime(r.AttemptedAt).IsZero() {
					return errors.New("baseline record identity/time invalid")
				}
				if r.ResponseHash != "" && (!containsString(d.RawSHA, r.ResponseHash) || r.RawResponseRef != "shared/market-calendar/provider-raw/"+r.ResponseHash+".json") {
					return errors.New("baseline raw binding missing")
				}
			}
		}
		for _, hash := range d.RawSHA {
			if _, err := recoveryMatch(filepath.Join(s.root, "provider-raw", hash+".json"), hash); err != nil {
				return err
			}
		}
		allowed07 := d.Record07SHA
		if completed[d.Date] != "" {
			allowed07 = completed[d.Date]
		}
		names, err := os.ReadDir(s.usAttemptDir("ls-us", d.Date))
		if err != nil {
			return err
		}
		for _, n := range names {
			if _, ok := d.HistorySHA[n.Name()]; ok {
				continue
			}
			if allowed07 != "" && (n.Name() == "07.json" || n.Name() == "07.claim.json") {
				continue
			}
			return errors.New("unexpected history or consumed/unknown 07")
		}
		if allowed07 == "" {
			if err := recoveryAbsent(s.usAttemptClaimPath("ls-us", d.Date, 7)); err != nil {
				return err
			}
			if err := recoveryAbsent(s.usAttemptRecordPath("ls-us", d.Date, 7)); err != nil {
				return err
			}
		} else {
			if _, err := recoveryMatch(s.usAttemptRecordPath("ls-us", d.Date, 7), allowed07); err != nil {
				return err
			}
			claimRaw, err := recoveryRead(s.usAttemptClaimPath("ls-us", d.Date, 7))
			if err != nil {
				return err
			}
			var c usRequeryClaim
			if json.Unmarshal(claimRaw, &c) != nil || c.Date != d.Date || c.Provider != "ls-us" || c.Attempt != 7 || parseCalendarTime(c.ClaimedAt).IsZero() {
				return errors.New("invalid durable07 claim")
			}
			if d.Claim07SHA != "" && calendarHash(claimRaw) != d.Claim07SHA {
				return errors.New("durable07 claim SHA mismatch")
			}
		}
		pointer, err := recoveryRead(s.recordPath("ls-us", d.Date))
		if err != nil {
			return err
		}
		actual := calendarHash(pointer)
		if actual != d.PointerSHA && (allowed07 == "" || actual != allowed07) {
			return errors.New("pointer conflict; refusing replacement")
		}
	}
	return nil
}

// Unlike usProviderAttemptState this reader has no pointer-repair side effect.
func (s *MarketCalendarService) recoveryAttempts(date string) (int, time.Time, error) {
	used := 0
	var last time.Time
	paths := []string{s.recordPath("ls-us", date), s.attemptPath("ls-us", date)}
	for _, p := range paths {
		raw, err := recoveryRead(p)
		if errors.Is(err, os.ErrNotExist) {
			continue
		}
		if err != nil {
			return 0, last, err
		}
		used = 1
		var v map[string]json.RawMessage
		if json.Unmarshal(raw, &v) != nil {
			return 0, last, errors.New("invalid attempt metadata")
		}
		for _, key := range []string{"attempted_at", "claimed_at"} {
			if b := v[key]; b != nil {
				var value string
				_ = json.Unmarshal(b, &value)
				at := parseCalendarTime(value)
				if at.IsZero() {
					return 0, last, errors.New("invalid attempt timestamp")
				}
				if at.After(last) {
					last = at
				}
			}
		}
	}
	entries, err := os.ReadDir(s.usAttemptDir("ls-us", date))
	if err != nil && !errors.Is(err, os.ErrNotExist) {
		return 0, last, err
	}
	for _, e := range entries {
		if !usRequeryClaimName.MatchString(e.Name()) {
			continue
		}
		raw, err := recoveryRead(filepath.Join(s.usAttemptDir("ls-us", date), e.Name()))
		if err != nil {
			return 0, last, err
		}
		var c usRequeryClaim
		if json.Unmarshal(raw, &c) != nil || c.Date != date || c.Provider != "ls-us" || parseCalendarTime(c.ClaimedAt).IsZero() {
			return 0, last, errors.New("invalid retry claim")
		}
		used++
		at := parseCalendarTime(c.ClaimedAt)
		if at.After(last) {
			last = at
		}
	}
	return used, last, nil
}

// Require native ledger readability and no competing automatic candidate in
// the same 14-day window. Never call the mutating candidate enumerator here.
func (s *MarketCalendarService) recoveryEnvironment(a USRecoveryApproval, now time.Time) (map[string]bool, error) {
	ledger, err := s.readMarketLedger()
	if err != nil {
		return nil, errors.New("native Go ledger unavailable")
	}
	confirmed := map[string]bool{}
	for _, e := range ledger.Entries {
		if e.Market == "us" && e.Venue == "regular" && (e.State == calendarConfirmedOpen || e.State == calendarConfirmedClosed) {
			confirmed[e.Date] = true
		}
	}
	settled, _ := time.Parse("20060102", a.SettledDate)
	for _, date := range recoveryDates {
		day, _ := time.Parse("20060102", date)
		if day.After(settled) || day.Before(settled.AddDate(0, 0, -13)) {
			return nil, errors.New("recovery date outside fourteen-day window")
		}
	}
	for offset := 0; offset < 14; offset++ {
		day := settled.AddDate(0, 0, -offset)
		date := day.Format("20060102")
		if containsString(recoveryDates, date) {
			continue
		}
		// collectUS claims the settled date before consulting the ledger.
		if offset == 0 {
			if _, err := recoveryRead(s.attemptPath("ls-us", date)); err != nil {
				return nil, errors.New("outside settled-date collection possible")
			}
		}
		if confirmed[date] {
			continue
		}
		used, last, err := s.recoveryAttempts(date)
		if err != nil {
			return nil, err
		}
		ls, err := s.readRecord("ls-us", date)
		if err != nil && !errors.Is(err, os.ErrNotExist) {
			return nil, err
		}
		kis, err := s.readRecord("kis-us", date)
		if err != nil && !errors.Is(err, os.ErrNotExist) {
			return nil, err
		}
		missing := used == 0 && offset > 0 && day.Weekday() != time.Saturday && day.Weekday() != time.Sunday && classifyUSCalendar(nil, kis) == calendarUnverified
		if missing || (used < 6 && usRequeryReason(kis, ls) != "" && !now.Add(90*time.Second).Before(last.Add(2*time.Hour))) {
			return nil, errors.New("outside automatic candidate; recovery held")
		}
		if used > 0 && ls == nil {
			return nil, errors.New("outside attempt outcome unknown")
		}
	}
	return confirmed, nil
}

func (s *MarketCalendarService) recoveryValidate07(d USRecoveryDate) (calendarProviderRecord, []byte, error) {
	var r calendarProviderRecord
	raw, err := recoveryRead(s.usAttemptRecordPath("ls-us", d.Date, 7))
	if err != nil {
		return r, nil, err
	}
	if json.Unmarshal(raw, &r) != nil || r.Date != d.Date || r.Market != "us" || r.Venue != "regular" || !r.SchemaOK || !calendarVersion(PROVIDER_CACHE_READ_VERSIONS, r.SchemaVersion) || r.RawResponseRef != "shared/market-calendar/provider-raw/"+r.ResponseHash+".json" || !recoverySHA.MatchString(r.ResponseHash) {
		return r, nil, errors.New("invalid 07 record")
	}
	body, err := recoveryMatch(filepath.Join(filepath.Dir(filepath.Dir(s.root)), r.RawResponseRef), r.ResponseHash)
	if err != nil || !replayUSCalendarRecord("ls-us", r, body) || classifyUSCalendar(&r, nil) == calendarUnverified {
		return r, nil, errors.New("07 raw cannot prove a native verdict")
	}
	return r, raw, nil
}

func RunUSCalendarRecovery(ctx context.Context, a USRecoveryApproval, digest, mode string, h USRecoveryHooks) (USRecoveryResult, error) {
	result := USRecoveryResult{Mode: mode, Dates: map[string]string{}, PhysicalHTTP: "not measured here; correlate coordinator request_id/permit reports", Acceptance: "not accepted; native Rust and final Go evidence still required"}
	if err := ValidateUSRecoveryApproval(a, digest); err != nil {
		return result, err
	}
	if mode != "dry-run" && mode != "execute" && mode != "resume" && mode != "verify" {
		return result, errors.New("unknown recovery mode")
	}
	if h.Now == nil {
		h.Now = time.Now
	}
	if h.Wait == nil {
		h.Wait = func(ctx context.Context, d time.Duration) error {
			t := time.NewTimer(d)
			defer t.Stop()
			select {
			case <-ctx.Done():
				return ctx.Err()
			case <-t.C:
				return nil
			}
		}
	}
	if h.CheckRuntime == nil {
		return result, errors.New("native runtime identity check required")
	}
	if err := h.CheckRuntime(); err != nil {
		return result, err
	}
	s := NewMarketCalendarService(&Deps{DataRoot: a.DataRoot})
	completed := map[string]string{}
	if err := s.recoveryBaseline(a, completed); err != nil {
		return result, err
	}
	if mode == "verify" {
		ledger, err := s.readMarketLedger()
		if err != nil {
			return result, errors.New("native Go ledger unavailable")
		}
		for _, d := range a.Dates {
			var saved *calendarProviderRecord
			if d.Record07SHA != "" {
				r, raw, err := s.recoveryValidate07(d)
				if err != nil {
					return result, err
				}
				saved = &r
				if _, err := recoveryMatch(s.recordPath("ls-us", d.Date), calendarHash(raw)); err != nil {
					return result, err
				}
			}
			var found *marketCalendarLedgerEntry
			for i := range ledger.Entries {
				e := &ledger.Entries[i]
				if e.Market == "us" && e.Venue == "regular" && e.Date == d.Date {
					if found != nil {
						return result, errors.New("duplicate ledger date")
					}
					found = e
				}
			}
			if found == nil || (found.State != calendarConfirmedOpen && found.State != calendarConfirmedClosed) {
				return result, errors.New("native Go date remains unconfirmed")
			}
			if saved != nil && (found.State != classifyUSCalendar(saved, nil) || !containsString(found.Proof.ResponseHashes, saved.ResponseHash) || !containsString(found.Proof.RawResponseRefs, saved.RawResponseRef)) {
				return result, errors.New("native Go ledger is not bound to07 evidence")
			}
			result.Dates[d.Date] = found.State
		}
		result.Acceptance = "Go native seven-date replay passed; independent Rust GET/physical audit still required"
		return result, nil
	}
	if err := recoveryWindow(a, h.Now()); err != nil {
		return result, err
	}
	if _, err := s.recoveryEnvironment(a, h.Now()); err != nil {
		return result, err
	}
	if mode == "dry-run" {
		for _, d := range a.Dates {
			if containsString(a.SendDates, d.Date) {
				used, last, err := s.recoveryAttempts(d.Date)
				if err != nil {
					return result, err
				}
				if used != 6 || h.Now().Sub(last) < 2*time.Hour {
					return result, errors.New("used6/two-hour precondition failed")
				}
			}
			result.Dates[d.Date] = "preflight_only_no_client_no_write"
		}
		return result, nil
	}
	if err := recoveryAuthorized(a); err != nil {
		return result, err
	}
	if mode == "resume" && len(a.SendDates) != 0 {
		return result, errors.New("resume must have no send dates")
	}
	if mode == "execute" && len(a.SendDates) == 0 {
		return result, errors.New("execute requires explicit send dates")
	}
	// This lock excludes helper instances, not the normal e26 pointer repair.
	lockPath := filepath.Join(s.root, "us-recovery.lock")
	if info, err := os.Lstat(lockPath); err == nil && !info.Mode().IsRegular() {
		return result, errors.New("invalid recovery lock")
	}
	lock, err := os.OpenFile(lockPath, os.O_CREATE|os.O_RDWR|syscall.O_NOFOLLOW, 0600)
	if err != nil {
		return result, err
	}
	defer lock.Close()
	if syscall.Flock(int(lock.Fd()), syscall.LOCK_EX|syscall.LOCK_NB) != nil {
		return result, errors.New("another recovery helper owns the lock")
	}
	defer syscall.Flock(int(lock.Fd()), syscall.LOCK_UN)
	if err := s.recoveryBaseline(a, completed); err != nil {
		return result, err
	}
	runParent := filepath.Join(s.root, "recovery")
	if _, err := os.Lstat(runParent); err == nil {
		if err := recoveryDirectory(runParent); err != nil {
			return result, err
		}
	} else if !errors.Is(err, os.ErrNotExist) {
		return result, err
	}
	runDir := filepath.Join(runParent, a.RunID)
	if _, err := os.Lstat(runDir); err == nil {
		if err := recoveryDirectory(runDir); err != nil {
			return result, err
		}
	} else if !errors.Is(err, os.ErrNotExist) {
		return result, err
	}
	// A packet authorizes one invocation; continuation uses a new explicit packet.
	if mode == "execute" {
		if err := os.MkdirAll(runDir, 0700); err != nil {
			return result, err
		}
		f, err := os.OpenFile(filepath.Join(runDir, digest+".started"), os.O_WRONLY|os.O_CREATE|os.O_EXCL, 0600)
		if err != nil {
			return result, errors.New("approval already started; no automatic restart")
		}
		_, err = f.WriteString(digest + "\n")
		if err == nil {
			err = f.Sync()
		}
		closeErr := f.Close()
		if err != nil {
			return result, err
		}
		if closeErr != nil {
			return result, closeErr
		}
		if err := fsutil.SyncDir(runDir); err != nil {
			return result, err
		}
	}
	var batch context.Context
	var cancel context.CancelFunc
	defer func() {
		if cancel != nil {
			cancel()
		}
	}()
	batchCount := 0
	for _, d := range a.Dates {
		if err := ctx.Err(); err != nil {
			return result, err
		}
		if d.Record07SHA != "" {
			_, raw, err := s.recoveryValidate07(d)
			if err != nil {
				return result, err
			}
			if mode == "resume" {
				if err := h.CheckRuntime(); err != nil {
					return result, err
				}
				if err := recoveryWindow(a, h.Now()); err != nil {
					return result, err
				}
				if err := s.recoveryBaseline(a, completed); err != nil {
					return result, err
				}
				// No arbitrary newer history is allowed by baseline; repair can select only07.
				if err := s.repairUSPointer("ls-us", d.Date); err != nil {
					return result, err
				}
				if _, err := recoveryMatch(s.recordPath("ls-us", d.Date), calendarHash(raw)); err != nil {
					return result, err
				}
			}
			result.Dates[d.Date] = "durable07_no_send"
			continue
		}
		if mode == "resume" || !containsString(a.SendDates, d.Date) {
			result.Dates[d.Date] = "not_authorized_to_send"
			continue
		}
		// Rolling pacing is derived from durable claims, never process memory alone.
		var recent []time.Time
		for _, date := range recoveryDates {
			b, err := recoveryRead(s.usAttemptClaimPath("ls-us", date, 7))
			if errors.Is(err, os.ErrNotExist) {
				continue
			}
			if err != nil {
				return result, err
			}
			var c usRequeryClaim
			if json.Unmarshal(b, &c) != nil || parseCalendarTime(c.ClaimedAt).IsZero() {
				return result, errors.New("invalid 07 claim time")
			}
			recent = append(recent, parseCalendarTime(c.ClaimedAt))
		}
		sort.Slice(recent, func(i, j int) bool { return recent[i].After(recent[j]) })
		if len(recent) >= 2 {
			until := recent[1].Add(30 * time.Minute)
			if until.After(h.Now()) {
				if !until.Before(a.ExpiresAt) {
					return result, errors.New("rolling budget cannot fit approval window")
				}
				if err := h.Wait(ctx, until.Sub(h.Now())); err != nil {
					return result, err
				}
				batchCount = 0
			}
		}
		if err := recoveryWindow(a, h.Now()); err != nil {
			return result, err
		}
		if err := h.CheckRuntime(); err != nil {
			return result, err
		}
		if err := s.recoveryBaseline(a, completed); err != nil {
			return result, err
		}
		confirmed, err := s.recoveryEnvironment(a, h.Now())
		if err != nil {
			return result, err
		}
		if confirmed[d.Date] {
			result.Dates[d.Date] = "confirmed_skip"
			continue
		}
		used, last, err := s.recoveryAttempts(d.Date)
		if err != nil {
			return result, err
		}
		if used != 6 || h.Now().Sub(last) < 2*time.Hour {
			return result, errors.New("used6/two-hour precondition failed")
		}
		if batchCount == 0 || batchCount == 2 {
			if cancel != nil {
				cancel()
			}
			duration := 90 * time.Second
			if remaining := a.ExpiresAt.Sub(h.Now()); remaining < duration {
				duration = remaining
			}
			batch, cancel = context.WithTimeout(ctx, duration)
			batchCount = 0
		}
		if err := batch.Err(); err != nil {
			return result, err
		}
		if h.NewClient == nil {
			return result, errors.New("coordinator factory missing")
		}
		client, err := h.NewClient(d.Date, a.ExpiresAt)
		if err != nil {
			return result, errors.New("coordinator client unavailable")
		}
		if client == nil || !client.QueryAvailable("prod") {
			return result, errors.New("coordinator query transport unavailable")
		}
		s.deps.LS = client
		if err := recoveryWindow(a, h.Now()); err != nil {
			return result, err
		}
		if err := s.recoveryBaseline(a, completed); err != nil {
			return result, err
		}
		// Metadata hashing and native identity reads can cross the expiry.
		if err := h.CheckRuntime(); err != nil {
			return result, err
		}
		if err := recoveryWindow(a, h.Now()); err != nil {
			return result, err
		}
		if err := batch.Err(); err != nil {
			return result, err
		}
		claimed, err := s.claimUSRequery("ls-us", d.Date, 7, "explicit-recovery:"+digest, a.RunID, h.Now())
		if err != nil {
			return result, err
		}
		if !claimed {
			return result, errors.New("07 already consumed")
		}
		result.LogicalCalls++
		batchCount++
		record, raw, callErr := s.requestUSProvider(batch, "ls-us", d.Date, h.Now())
		record.RequeryRound = a.RunID
		// Even a deadline/error consumes07. Preserve actual returned evidence before
		// stopping; never expose an arbitrary provider error/body in CLI diagnostics.
		prepared, err := s.prepareRecord(record, raw)
		if err != nil {
			return result, errors.New("raw persistence failed; 07 consumed")
		}
		encoded, err := json.MarshalIndent(prepared, "", "  ")
		if err != nil {
			return result, err
		}
		encoded = append(encoded, '\n')
		// Native automatic repair may publish07 itself; it must never erase another pointer.
		if _, err := recoveryMatch(s.recordPath("ls-us", d.Date), d.PointerSHA); err != nil {
			return result, errors.New("pointer conflict after response; raw retained, 07 consumed")
		}
		if err := writeCalendarBytesExclusive(s.usAttemptRecordPath("ls-us", d.Date, 7), encoded); err != nil {
			return result, err
		}
		completed[d.Date] = calendarHash(encoded)
		if err := s.recoveryBaseline(a, completed); err != nil {
			return result, err
		}
		if err := writeCalendarBytesAtomic(s.recordPath("ls-us", d.Date), encoded); err != nil {
			return result, err
		}
		if callErr != nil {
			return result, errors.New("provider/transport failure retained; remaining sends stopped")
		}
		if _, _, err := s.recoveryValidate07(d); err != nil {
			return result, err
		}
		result.Dates[d.Date] = classifyUSCalendar(&prepared, nil)
	}
	if err := s.recoveryBaseline(a, completed); err != nil {
		return result, err
	}
	result.Acceptance = "evidence saved only; await natural core reconcile then native Go/Rust acceptance"
	return result, nil
}
