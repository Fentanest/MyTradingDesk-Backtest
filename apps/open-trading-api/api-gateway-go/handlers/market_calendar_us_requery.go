package handlers

// CAL-0e: durable, bounded re-query of unverified US calendar evidence.
//
// LS exact-date evidence is first requested at ET 20:10 (collectUS).
// Only an unverified LS transport/HTTP-5xx failure is re-queried; a valid
// completed LS zero-row response closes the date. Legacy KIS positive rows
// still prove open, but KIS pointers and history are never repaired or written.
// RequeryRound remains an attempt identifier, with no cross-provider pairing.
//
// History is append-only. Each re-query attempt N (N >= 2) is claimed by an
// fsynced provider-cache/<provider>/attempts/<date>/NN.claim.json before the
// send and recorded, exclusively, as NN.json. The legacy <date>.json stays the
// current-evidence pointer that core reconcile and both replayers read; before
// it is replaced its bytes are preserved in the same history directory
// (01.json for the original ET 20:10 attempt). Raw responses remain
// content-addressed in provider-raw/. Readers skip the attempts/ directory
// because it has no .json extension. Core therefore changes a date's state
// only when a new attempt replaces the pointer.
//
// Request budget (hard caps, documented in CAL-0e report):
//   - lookback: the settled ET date and the 13 dates before it (14 dates);
//   - at most 6 attempts per provider-date, including the first ET 20:10 one;
//   - at least 2h since the date's latest LS attempt;
//   - at most 2 dates per collection cycle (30 min), i.e. 2 LS requests.
// A date therefore costs at most 5 re-query requests over its lifetime and a
// cycle at most 2. Missing first attempts on past weekdays share this budget
// and use the original marker/pointer writer; weekends need no catch-up query.
// Durable pointer repair runs for every date in the window before the
// canonical-ledger skip, so a recorded attempt is never hidden by a ledger
// entry derived from an older pointer.

import (
	"bytes"
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"os"
	"path/filepath"
	"regexp"
	"sort"
	"strconv"
	"strings"
	"time"

	"github.com/fentanest/mytradingdesk/pkg/svckit/fsutil"
)

const (
	usRequeryLookbackDays     = 14
	usRequeryMaxAttempts      = 6
	usRequeryMinSpacing       = 2 * time.Hour
	usRequeryMaxDatesPerCycle = 2
)

var usRequeryClaimName = regexp.MustCompile(`^([0-9]{2})\.claim\.json$`)
var usRequeryRecordName = regexp.MustCompile(`^([0-9]{2})\.json$`)

type usRequeryClaim struct {
	SchemaVersion int    `json:"schema_version"`
	Provider      string `json:"provider"`
	Date          string `json:"date"`
	Attempt       int    `json:"attempt"`
	Reason        string `json:"reason"`
	Round         string `json:"round"`
	ClaimedAt     string `json:"claimed_at"`
}

// usProviderAttempts summarizes one provider's durable attempts for one date.
type usProviderAttempts struct {
	record   *calendarProviderRecord
	original bool
	used     int
	next     int
	last     time.Time
}

type usRequeryCandidate struct {
	date   string
	reason string
	last   time.Time
	state  map[string]usProviderAttempts
}

// usRecordTransportFailure is a send that produced no provider verdict: no
// response, a non-2xx coordinator/broker status, or HTTP 5xx.
func usRecordTransportFailure(record *calendarProviderRecord) bool {
	return record != nil && record.ErrorClass == "provider_or_transport" &&
		(record.HTTPStatus == 0 || record.HTTPStatus >= 500)
}

// usRequeryReason returns why an unverified date may be re-queried, or "".
func usRequeryReason(kis, ls *calendarProviderRecord) string {
	if classifyUSCalendar(ls, kis) != calendarUnverified {
		return ""
	}
	if usRecordTransportFailure(ls) {
		return "ls-us:transport_or_5xx"
	}
	return ""
}

func (s *MarketCalendarService) usAttemptDir(provider, date string) string {
	return filepath.Join(s.root, "provider-cache", provider, "attempts", date)
}

func (s *MarketCalendarService) usAttemptClaimPath(provider, date string, attempt int) string {
	return filepath.Join(s.usAttemptDir(provider, date), fmt.Sprintf("%02d.claim.json", attempt))
}

func (s *MarketCalendarService) usAttemptRecordPath(provider, date string, attempt int) string {
	return filepath.Join(s.usAttemptDir(provider, date), fmt.Sprintf("%02d.json", attempt))
}

func parseCalendarTime(value string) time.Time {
	parsed, err := time.Parse(time.RFC3339Nano, value)
	if err != nil {
		return time.Time{}
	}
	return parsed
}

// usProviderAttemptState reads the pointer, the first-attempt marker and the
// re-query history. It first repairs a pointer left behind by a crash between
// an attempt record and its pointer replacement.
func (s *MarketCalendarService) usProviderAttemptState(provider, date string) (usProviderAttempts, error) {
	var state usProviderAttempts
	if err := s.repairUSPointer(provider, date); err != nil {
		return state, err
	}
	record, err := s.readRecord(provider, date)
	switch {
	case err == nil:
		state.record = record
		state.original = true
		if at := parseCalendarTime(record.AttemptedAt); at.After(state.last) {
			state.last = at
		}
	case errors.Is(err, os.ErrNotExist):
	default:
		return state, err
	}
	if raw, err := os.ReadFile(s.attemptPath(provider, date)); err == nil {
		state.original = true
		var marker struct {
			ClaimedAt string `json:"claimed_at"`
		}
		if json.Unmarshal(raw, &marker) == nil {
			if at := parseCalendarTime(marker.ClaimedAt); at.After(state.last) {
				state.last = at
			}
		}
	} else if !errors.Is(err, os.ErrNotExist) {
		return state, err
	}
	highest := 0
	if state.original {
		state.used = 1
		highest = 1
	}
	entries, err := os.ReadDir(s.usAttemptDir(provider, date))
	if err != nil && !errors.Is(err, os.ErrNotExist) {
		return state, err
	}
	for _, entry := range entries {
		match := usRequeryClaimName.FindStringSubmatch(entry.Name())
		if match == nil {
			continue
		}
		attempt, _ := strconv.Atoi(match[1])
		state.used++
		if attempt > highest {
			highest = attempt
		}
		raw, err := os.ReadFile(filepath.Join(s.usAttemptDir(provider, date), entry.Name()))
		if err != nil {
			return state, err
		}
		var claim usRequeryClaim
		if json.Unmarshal(raw, &claim) == nil {
			if at := parseCalendarTime(claim.ClaimedAt); at.After(state.last) {
				state.last = at
			}
		}
	}
	state.next = highest + 1
	if state.next < 2 {
		state.next = 2
	}
	return state, nil
}

// preserveUSPointer copies the current pointer into the attempt history unless
// an identical history record already exists. It never overwrites history.
func (s *MarketCalendarService) preserveUSPointer(provider, date string) error {
	current, err := os.ReadFile(s.recordPath(provider, date))
	if errors.Is(err, os.ErrNotExist) {
		return nil
	}
	if err != nil {
		return err
	}
	directory := s.usAttemptDir(provider, date)
	entries, err := os.ReadDir(directory)
	if err != nil && !errors.Is(err, os.ErrNotExist) {
		return err
	}
	for _, entry := range entries {
		if entry.IsDir() || !strings.HasSuffix(entry.Name(), ".json") || strings.HasSuffix(entry.Name(), ".claim.json") {
			continue
		}
		existing, err := os.ReadFile(filepath.Join(directory, entry.Name()))
		if err != nil {
			return err
		}
		if bytes.Equal(existing, current) {
			return nil
		}
	}
	name := "01.json"
	if _, err := os.Stat(filepath.Join(directory, name)); err == nil {
		name = "preserved-" + calendarHash(current)[:16] + ".json"
	} else if !errors.Is(err, os.ErrNotExist) {
		return err
	}
	return writeCalendarBytesExclusive(filepath.Join(directory, name), current)
}

// repairUSPointer points <date>.json at the newest recorded re-query attempt
// when a crash left the pointer on an older attempt.
func (s *MarketCalendarService) repairUSPointer(provider, date string) error {
	directory := s.usAttemptDir(provider, date)
	entries, err := os.ReadDir(directory)
	if errors.Is(err, os.ErrNotExist) {
		return nil
	}
	if err != nil {
		return err
	}
	newest, newestName := 0, ""
	for _, entry := range entries {
		match := usRequeryRecordName.FindStringSubmatch(entry.Name())
		if match == nil {
			continue
		}
		attempt, _ := strconv.Atoi(match[1])
		if attempt >= 2 && attempt > newest {
			newest, newestName = attempt, entry.Name()
		}
	}
	if newest == 0 {
		return nil
	}
	latest, err := os.ReadFile(filepath.Join(directory, newestName))
	if err != nil {
		return err
	}
	current, err := os.ReadFile(s.recordPath(provider, date))
	if err == nil && bytes.Equal(current, latest) {
		return nil
	}
	if err != nil && !errors.Is(err, os.ErrNotExist) {
		return err
	}
	if err := s.preserveUSPointer(provider, date); err != nil {
		return err
	}
	return writeCalendarBytesAtomic(s.recordPath(provider, date), latest)
}

func (s *MarketCalendarService) claimUSRequery(provider, date string, attempt int, reason, round string, now time.Time) (bool, error) {
	directory := s.usAttemptDir(provider, date)
	if err := os.MkdirAll(directory, 0o750); err != nil {
		return false, err
	}
	file, err := os.OpenFile(s.usAttemptClaimPath(provider, date, attempt), os.O_WRONLY|os.O_CREATE|os.O_EXCL, 0o640)
	if errors.Is(err, os.ErrExist) {
		return false, nil
	}
	if err != nil {
		return false, err
	}
	encoded, _ := json.Marshal(usRequeryClaim{
		SchemaVersion: 1, Provider: provider, Date: date, Attempt: attempt, Reason: reason,
		Round: round, ClaimedAt: now.UTC().Format(time.RFC3339Nano),
	})
	if _, err := file.Write(append(encoded, '\n')); err != nil {
		_ = file.Close()
		return false, err
	}
	if err := file.Sync(); err != nil {
		_ = file.Close()
		return false, err
	}
	if err := file.Close(); err != nil {
		return false, err
	}
	return true, fsutil.SyncDir(directory)
}

// usLedgerConfirmed returns dates the canonical ledger already confirms. A
// missing or unreadable ledger confirms nothing (provider evidence decides).
func (s *MarketCalendarService) usLedgerConfirmed() map[string]bool {
	confirmed := map[string]bool{}
	ledger, err := s.readMarketLedger()
	if err != nil {
		return confirmed
	}
	for _, entry := range ledger.Entries {
		if entry.Market == "us" && entry.Venue == "regular" &&
			(entry.State == calendarConfirmedOpen || entry.State == calendarConfirmedClosed) {
			confirmed[entry.Date] = true
		}
	}
	return confirmed
}

// usRequeryCandidates lists eligible dates in budget order: least recently
// attempted first, then oldest date first.
func (s *MarketCalendarService) usRequeryCandidates(now time.Time) ([]usRequeryCandidate, error) {
	settled, err := time.ParseInLocation("20060102", usCalendarSettledDate(now), time.UTC)
	if err != nil {
		return nil, err
	}
	confirmed := s.usLedgerConfirmed()
	var collected []error
	var candidates []usRequeryCandidate
	for offset := 0; offset < usRequeryLookbackDays; offset++ {
		date := settled.AddDate(0, 0, -offset).Format("20060102")
		state := map[string]usProviderAttempts{}
		anyOriginal, readFailed := false, false
		for _, provider := range usCalendarProviders {
			attempts, err := s.usProviderAttemptState(provider, date)
			if err != nil {
				collected = append(collected, fmt.Errorf("US calendar re-query state %s/%s: %w", provider, date, err))
				readFailed = true
				break
			}
			anyOriginal = anyOriginal || attempts.original
			state[provider] = attempts
		}
		// Repair (inside usProviderAttemptState) has already run; only now may
		// an already-confirmed canonical ledger entry skip the date.
		if readFailed || confirmed[date] {
			continue
		}
		// Historical KIS evidence can prove open, but must remain untouched.
		kis, err := s.readRecord("kis-us", date)
		if err != nil && !errors.Is(err, os.ErrNotExist) {
			collected = append(collected, err)
			continue
		}
		reason := usRequeryReason(kis, state["ls-us"].record)
		if !anyOriginal && classifyUSCalendar(nil, kis) == calendarUnverified {
			day := settled.AddDate(0, 0, -offset).Weekday()
			if offset > 0 && day != time.Saturday && day != time.Sunday {
				reason = "ls-us:first_attempt_missing"
			}
		}
		if reason == "" {
			continue
		}
		var last time.Time
		exhausted := false
		for _, attempts := range state {
			exhausted = exhausted || attempts.used >= usRequeryMaxAttempts
			if attempts.last.After(last) {
				last = attempts.last
			}
		}
		if exhausted || now.Sub(last) < usRequeryMinSpacing {
			continue
		}
		candidates = append(candidates, usRequeryCandidate{date: date, reason: reason, last: last, state: state})
	}
	sort.SliceStable(candidates, func(i, j int) bool {
		if !candidates[i].last.Equal(candidates[j].last) {
			return candidates[i].last.Before(candidates[j].last)
		}
		return candidates[i].date < candidates[j].date
	})
	return candidates, errors.Join(collected...)
}

// requeryUS re-sends LS for at most usRequeryMaxDatesPerCycle eligible dates.
func (s *MarketCalendarService) requeryUS(ctx context.Context, now time.Time) error {
	if s == nil {
		return nil
	}
	for _, provider := range usCalendarProviders {
		if !s.usProviderAvailable(provider) {
			return nil
		}
	}
	candidates, err := s.usRequeryCandidates(now)
	collected := []error{}
	if err != nil {
		collected = append(collected, err)
	}
	if len(candidates) > usRequeryMaxDatesPerCycle {
		candidates = candidates[:usRequeryMaxDatesPerCycle]
	}
	round := now.UTC().Format(time.RFC3339Nano)
	for _, candidate := range candidates {
		for _, provider := range usCalendarProviders {
			if err := s.requeryUSProvider(ctx, provider, candidate.date, candidate.state[provider], candidate.reason, round, now); err != nil {
				collected = append(collected, err)
			}
		}
	}
	return errors.Join(collected...)
}

func (s *MarketCalendarService) requeryUSProvider(
	ctx context.Context, provider, date string, state usProviderAttempts, reason, round string, now time.Time,
) error {
	if !state.original {
		// Never sent for this date: the first attempt keeps the legacy
		// marker/pointer path so collectUS can never send it again.
		claimed, err := s.claim(provider, date, now)
		if err != nil || !claimed {
			return err
		}
		record, raw, callErr := s.requestUSProvider(ctx, provider, date, now)
		record.RequeryRound = round
		return errors.Join(s.persistRecord(provider, record, raw), callErr)
	}
	if err := s.preserveUSPointer(provider, date); err != nil {
		return err
	}
	claimed, err := s.claimUSRequery(provider, date, state.next, reason, round, now)
	if err != nil || !claimed {
		return err
	}
	record, raw, callErr := s.requestUSProvider(ctx, provider, date, now)
	record.RequeryRound = round
	prepared, err := s.prepareRecord(record, raw)
	if err != nil {
		return errors.Join(err, callErr)
	}
	encoded, err := json.MarshalIndent(prepared, "", "  ")
	if err != nil {
		return errors.Join(err, callErr)
	}
	encoded = append(encoded, '\n')
	if err := writeCalendarBytesExclusive(s.usAttemptRecordPath(provider, date, state.next), encoded); err != nil {
		return errors.Join(err, callErr)
	}
	return errors.Join(writeCalendarBytesAtomic(s.recordPath(provider, date), encoded), callErr)
}

// writeCalendarBytesExclusive durably creates path and refuses to replace an
// existing file with different bytes.
func writeCalendarBytesExclusive(path string, raw []byte) error {
	directory := filepath.Dir(path)
	if err := os.MkdirAll(directory, 0o750); err != nil {
		return err
	}
	temporary, err := os.CreateTemp(directory, ".calendar-*.tmp")
	if err != nil {
		return err
	}
	temporaryPath := temporary.Name()
	defer os.Remove(temporaryPath)
	if err := temporary.Chmod(0o640); err != nil {
		_ = temporary.Close()
		return err
	}
	if _, err := temporary.Write(raw); err != nil {
		_ = temporary.Close()
		return err
	}
	if err := temporary.Sync(); err != nil {
		_ = temporary.Close()
		return err
	}
	if err := temporary.Close(); err != nil {
		return err
	}
	if err := os.Link(temporaryPath, path); err != nil {
		if errors.Is(err, os.ErrExist) {
			existing, readErr := os.ReadFile(path)
			if readErr == nil && bytes.Equal(existing, raw) {
				return nil
			}
			return fmt.Errorf("calendar attempt history %s already exists with different content", path)
		}
		return err
	}
	return fsutil.SyncDir(directory)
}
