//go:build us_calendar_recovery

package handlers

import (
	"context"
	"encoding/json"
	"errors"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"reflect"
	"strings"
	"syscall"
	"testing"
	"time"

	lsbroker "github.com/koreainvestment/open-trading-api/api-gateway-go/ls"
)

func recoveryFixture(t *testing.T, kind string) (*usCalendarFixture, USRecoveryApproval, *time.Time) {
	t.Helper()
	f := newUSCalendarFixture(t, cal0eAlways("zero"), cal0eAlways(kind))
	s := f.service
	now := time.Date(2026, 10, 14, 21, 0, 0, 0, time.UTC)
	a := USRecoveryApproval{SchemaVersion: 1, RunID: "offline-seven", BaseRevision: USRecoveryBase, ToolSourceSHA: strings.Repeat("a", 64), BinarySHA: strings.Repeat("b", 64), Runtime: USRecoveryRuntime{Revision: USRecoveryBase, Hostname: "fixture", GatewaySHA: strings.Repeat("c", 64), CoordinatorURL: "http://fixture.invalid"}, DataRoot: s.deps.DataRoot, NotBefore: now.Add(-time.Minute), ExpiresAt: now.Add(3 * time.Hour), SettledDate: "20261013", ExecutionApproved: true, ReviewID: "independent-review-fixture", AllowNoSendFinish: true, AcceptTransportRetries: true, ProjectionReady: true, ExclusiveWriter: true, SendDates: append([]string{}, recoveryDates...)}
	ledger := marketCalendarLedger{SchemaVersion: 2, WriterRevision: finnhubHolidayWriterRevision}
	for offset := 0; offset < 14; offset++ {
		date := time.Date(2026, 10, 13, 0, 0, 0, 0, time.UTC).AddDate(0, 0, -offset).Format("20060102")
		if !containsString(recoveryDates, date) {
			ledger.Entries = append(ledger.Entries, marketCalendarLedgerEntry{Market: "us", Venue: "regular", Date: date, State: calendarConfirmedClosed, Source: "fixture-outside", Basis: "confirmed", Proof: canonicalCalendarProof(marketCalendarProof{Kind: "fixture-outside"})})
		}
	}
	for _, date := range recoveryDates {
		start := now.Add(-10 * time.Hour)
		if ok, err := s.claim("ls-us", date, start); err != nil || !ok {
			t.Fatal(err)
		}
		d := USRecoveryDate{Date: date, ExpectedUsed: 6, HistorySHA: map[string]string{}}
		for attempt := 1; attempt <= 6; attempt++ {
			at := start.Add(time.Duration(attempt) * 30 * time.Minute)
			r := newCalendarProviderRecord("ls", "us", "regular", date, "/overseas-stock/chart", "g3204", map[string]string{"sdate": date, "edate": date, "qrycnt": "500"}, at)
			r.ErrorClass = "provider_or_transport"
			raw := []byte(`{"rsp_cd":"IGW40011","rsp_msg":"qrycnt data type"}`)
			if err := s.persistRecord("ls-us", r, raw); err != nil {
				t.Fatal(err)
			}
			current := f.read(s.recordPath("ls-us", date))
			name := filepath.Base(s.usAttemptRecordPath("ls-us", date, attempt))
			if err := writeCalendarBytesExclusive(s.usAttemptRecordPath("ls-us", date, attempt), current); err != nil {
				t.Fatal(err)
			}
			d.HistorySHA[name] = calendarHash(current)
			if attempt > 1 {
				if ok, err := s.claimUSRequery("ls-us", date, attempt, "old", "old", at); err != nil || !ok {
					t.Fatal(err)
				}
				name = filepath.Base(s.usAttemptClaimPath("ls-us", date, attempt))
				d.HistorySHA[name] = calendarHash(f.read(s.usAttemptClaimPath("ls-us", date, attempt)))
			}
			if attempt == 6 {
				cached, err := s.readRecord("ls-us", date)
				if err != nil {
					t.Fatal(err)
				}
				d.PointerSHA = calendarHash(current)
				d.RawSHA = []string{cached.ResponseHash}
				ref := "shared/market-calendar/provider-cache/ls-us/" + date + ".json"
				ledger.Entries = append(ledger.Entries, marketCalendarLedgerEntry{Market: "us", Venue: "regular", Date: date, State: calendarUnverified, Source: "ls:unverified", Proof: providerCalendarProof("us_exact_date_provider", []string{ref}, []calendarProviderRecord{*cached})})
			}
		}
		d.MarkerSHA = calendarHash(f.read(s.attemptPath("ls-us", date)))
		a.Dates = append(a.Dates, d)
	}
	if err := writeCalendarAtomic(filepath.Join(s.root, "market-ledger.json"), ledger); err != nil {
		t.Fatal(err)
	}
	return f, a, &now
}
func recoveryTree(t *testing.T, root string) map[string]string {
	t.Helper()
	out := map[string]string{}
	err := filepath.WalkDir(root, func(path string, d os.DirEntry, err error) error {
		if err != nil {
			return err
		}
		if !d.IsDir() {
			b, err := os.ReadFile(path)
			if err != nil {
				return err
			}
			relative, _ := filepath.Rel(root, path)
			out[relative] = calendarHash(b)
		}
		return nil
	})
	if err != nil {
		t.Fatal(err)
	}
	return out
}
func recoveryHooks(f *usCalendarFixture, now *time.Time, created *int) USRecoveryHooks {
	return USRecoveryHooks{Now: func() time.Time { return *now }, Wait: func(_ context.Context, d time.Duration) error { *now = now.Add(d); return nil }, CheckRuntime: func() error { return nil }, NewClient: func(string, time.Time) (*lsbroker.Client, error) { *created++; return f.service.deps.LS, nil }}
}
func recoveryResumePacket(t *testing.T, f *usCalendarFixture, a USRecoveryApproval) USRecoveryApproval {
	t.Helper()
	a.SendDates = nil
	a.Dates = append([]USRecoveryDate{}, a.Dates...)
	for i := range a.Dates {
		d := &a.Dates[i]
		p := f.service.usAttemptRecordPath("ls-us", d.Date, 7)
		if b, err := os.ReadFile(p); err == nil {
			d.Record07SHA = calendarHash(b)
			d.Claim07SHA = calendarHash(f.read(f.service.usAttemptClaimPath("ls-us", d.Date, 7)))
		}
	}
	return a
}

func TestUSRecoveryNoSendGuards(t *testing.T) {
	f, base, now := recoveryFixture(t, "positive")
	digest := strings.Repeat("d", 64)
	tests := []struct {
		name, mode   string
		change       func(*USRecoveryApproval)
		runtimeError bool
		wantError    bool
	}{
		{name: "default-dry-run", mode: "dry-run"},
		{name: "approval-missing", mode: "execute", change: func(a *USRecoveryApproval) { a.ExecutionApproved = false }, wantError: true},
		{name: "expiry", mode: "execute", change: func(a *USRecoveryApproval) { a.ExpiresAt = *now }, wantError: true},
		{name: "runtime", mode: "execute", runtimeError: true, wantError: true},
		{name: "wrong-pointer-hash", mode: "execute", change: func(a *USRecoveryApproval) { a.Dates[0].PointerSHA = strings.Repeat("f", 64) }, wantError: true},
		{name: "used-not-six", mode: "execute", change: func(a *USRecoveryApproval) { a.Dates[0].ExpectedUsed = 5 }, wantError: true},
		{name: "review-missing", mode: "execute", change: func(a *USRecoveryApproval) { a.ReviewID = "" }, wantError: true},
	}
	for _, tc := range tests {
		t.Run(tc.name, func(t *testing.T) {
			a := base
			a.Dates = append([]USRecoveryDate{}, base.Dates...)
			if tc.change != nil {
				tc.change(&a)
			}
			created := 0
			hooks := recoveryHooks(f, now, &created)
			if tc.runtimeError {
				hooks.CheckRuntime = func() error { return errors.New("different native identity") }
			}
			before := recoveryTree(t, f.service.root)
			_, err := RunUSCalendarRecovery(context.Background(), a, digest, tc.mode, hooks)
			if (err != nil) != tc.wantError {
				t.Fatalf("err=%v", err)
			}
			if created != 0 {
				t.Fatal("client created on non-send path")
			}
			if !reflect.DeepEqual(before, recoveryTree(t, f.service.root)) {
				t.Fatal("non-send preflight mutated operating evidence")
			}
		})
	}
}

func TestUSRecoveryNativeVerdictsAndPacing(t *testing.T) {
	for _, kind := range []string{"positive", "zero", "qrycnt-error", "empty-response"} {
		t.Run(kind, func(t *testing.T) {
			f, a, now := recoveryFixture(t, kind)
			initial := *now
			before := recoveryTree(t, f.service.root)
			created := 0
			hooks := recoveryHooks(f, now, &created)
			if kind == "empty-response" {
				server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
					var request map[string]any
					_ = json.NewDecoder(r.Body).Decode(&request)
					_ = json.NewEncoder(w).Encode(map[string]any{"request_id": request["request_id"], "tr": "g3204", "status": 200})
				}))
				defer server.Close()
				t.Setenv("LS_COORDINATOR_URL", server.URL)
				hooks.NewClient = func(string, time.Time) (*lsbroker.Client, error) { created++; return lsbroker.NewClient(nil), nil }
			}
			got, err := RunUSCalendarRecovery(context.Background(), a, strings.Repeat("d", 64), "execute", hooks)
			if kind == "qrycnt-error" || kind == "empty-response" {
				if err == nil || got.LogicalCalls != 1 || created != 1 {
					t.Fatalf("invalid must stop remaining: %+v %v", got, err)
				}
				r, _ := f.service.readRecord("ls-us", recoveryDates[0])
				if r.SchemaOK || r.Completed {
					t.Fatal("invalid response promoted")
				}
				if _, err := os.Stat(f.service.usAttemptClaimPath("ls-us", recoveryDates[1], 7)); !os.IsNotExist(err) {
					t.Fatal("second invalid-date request claimed")
				}
			} else {
				if err != nil || got.LogicalCalls != 7 || created != 7 {
					t.Fatalf("native run %+v %v", got, err)
				}
				if now.Sub(initial) != 90*time.Minute {
					t.Fatalf("rolling pacing=%s", now.Sub(initial))
				}
				// Simulate only the already-existing core projection with native Go proof
				// replay. No Rust process or live reader is invoked in this offline test.
				var ledger marketCalendarLedger
				_ = json.Unmarshal(f.read(filepath.Join(f.service.root, "market-ledger.json")), &ledger)
				for i, e := range ledger.Entries {
					if !containsString(recoveryDates, e.Date) {
						continue
					}
					r, _ := f.service.readRecord("ls-us", e.Date)
					ref := "shared/market-calendar/provider-cache/ls-us/" + e.Date + ".json"
					e.Proof = providerCalendarProof("us_exact_date_provider", []string{ref}, []calendarProviderRecord{*r})
					entry, err := f.service.replayHolidayEntry(e, ledger.WriterRevision)
					if err != nil {
						t.Fatal(err)
					}
					ledger.Entries[i] = entry
				}
				if err := writeCalendarAtomic(filepath.Join(f.service.root, "market-ledger.json"), ledger); err != nil {
					t.Fatal(err)
				}
				verify := recoveryResumePacket(t, f, a)
				v, err := RunUSCalendarRecovery(context.Background(), verify, strings.Repeat("e", 64), "verify", hooks)
				if err != nil {
					t.Fatal(err)
				}
				want := calendarConfirmedOpen
				if kind == "zero" {
					want = calendarConfirmedClosed
				}
				for _, date := range recoveryDates {
					if v.Dates[date] != want {
						t.Fatalf("%s=%s", date, v.Dates[date])
					}
				}
			}
			// Historical evidence is immutable; pointers and the derived fixture ledger
			// are the only original files permitted to change.
			after := recoveryTree(t, f.service.root)
			for path, sha := range before {
				if strings.Contains(path, "/attempts/") || strings.HasPrefix(path, "provider-raw/") || strings.HasSuffix(path, ".attempt.json") {
					if after[path] != sha {
						t.Fatalf("old evidence changed: %s", path)
					}
				}
			}
			resume := recoveryResumePacket(t, f, a)
			calls := created
			if kind == "qrycnt-error" || kind == "empty-response" {
				if _, err := RunUSCalendarRecovery(context.Background(), resume, strings.Repeat("e", 64), "resume", hooks); err == nil {
					t.Fatal("invalid07 resumed as valid")
				}
			}
			if created != calls {
				t.Fatal("resume sent a request")
			}
		})
	}
}

func TestUSRecoveryConsumedAndDurableResume(t *testing.T) {
	f, a, now := recoveryFixture(t, "positive")
	a.SendDates = a.SendDates[:1]
	created := 0
	hooks := recoveryHooks(f, now, &created)
	digest := strings.Repeat("d", 64)
	// An in-flight helper cannot be raced by another one.
	lock, err := os.OpenFile(filepath.Join(f.service.root, "us-recovery.lock"), os.O_CREATE|os.O_RDWR, 0600)
	if err != nil {
		t.Fatal(err)
	}
	defer lock.Close()
	if err := syscall.Flock(int(lock.Fd()), syscall.LOCK_EX); err != nil {
		t.Fatal(err)
	}
	if _, err := RunUSCalendarRecovery(context.Background(), a, digest, "execute", hooks); err == nil || created != 0 {
		t.Fatal("concurrent helper admitted")
	}
	_ = syscall.Flock(int(lock.Fd()), syscall.LOCK_UN)
	if _, err := RunUSCalendarRecovery(context.Background(), a, digest, "execute", hooks); err != nil {
		t.Fatal(err)
	}
	// Crash before pointer publication / stale native auto-repair is represented
	// by putting the exact preserved06 bytes back, not changing expected values.
	date := recoveryDates[0]
	saved := f.read(f.service.usAttemptRecordPath("ls-us", date, 7))
	old := f.read(f.service.usAttemptRecordPath("ls-us", date, 6))
	if err := writeCalendarBytesAtomic(f.service.recordPath("ls-us", date), old); err != nil {
		t.Fatal(err)
	}
	resume := recoveryResumePacket(t, f, a)
	if _, err := RunUSCalendarRecovery(context.Background(), resume, strings.Repeat("e", 64), "resume", hooks); err != nil {
		t.Fatal(err)
	}
	if calendarHash(f.read(f.service.recordPath("ls-us", date))) != calendarHash(saved) || created != 1 {
		t.Fatal("durable resume did not publish without send")
	}
	if _, err := RunUSCalendarRecovery(context.Background(), a, digest, "execute", hooks); err == nil || created != 1 {
		t.Fatal("consumed07 was resent")
	}
	if err := os.WriteFile(f.service.recordPath("ls-us", date), []byte(`{"unrelated":"new pointer"}`), 0600); err != nil {
		t.Fatal(err)
	}
	conflict := f.read(f.service.recordPath("ls-us", date))
	if _, err := RunUSCalendarRecovery(context.Background(), resume, strings.Repeat("f", 64), "resume", hooks); err == nil {
		t.Fatal("pointer conflict accepted")
	}
	if string(conflict) != string(f.read(f.service.recordPath("ls-us", date))) {
		t.Fatal("conflict overwritten")
	}
}

func TestUSRecoveryUnknownClaimAndOutsideCandidate(t *testing.T) {
	t.Run("orphan-claim", func(t *testing.T) {
		f, a, now := recoveryFixture(t, "positive")
		date := recoveryDates[0]
		_, err := f.service.claimUSRequery("ls-us", date, 7, "explicit-recovery:"+strings.Repeat("d", 64), a.RunID, *now)
		if err != nil {
			t.Fatal(err)
		}
		created := 0
		before := recoveryTree(t, f.service.root)
		if _, err := RunUSCalendarRecovery(context.Background(), a, strings.Repeat("d", 64), "execute", recoveryHooks(f, now, &created)); err == nil {
			t.Fatal("unknown consumed slot admitted")
		}
		if created != 0 || !reflect.DeepEqual(before, recoveryTree(t, f.service.root)) {
			t.Fatal("unknown outcome was mutated or retried")
		}
	})
	t.Run("outside-automatic-candidate", func(t *testing.T) {
		f, a, now := recoveryFixture(t, "positive")
		var ledger marketCalendarLedger
		_ = json.Unmarshal(f.read(filepath.Join(f.service.root, "market-ledger.json")), &ledger)
		for i := range ledger.Entries {
			if ledger.Entries[i].Date == "20261002" {
				ledger.Entries[i].State = calendarUnverified
			}
		}
		_ = writeCalendarAtomic(filepath.Join(f.service.root, "market-ledger.json"), ledger)
		created := 0
		before := recoveryTree(t, f.service.root)
		if _, err := RunUSCalendarRecovery(context.Background(), a, strings.Repeat("d", 64), "execute", recoveryHooks(f, now, &created)); err == nil {
			t.Fatal("outside automatic request overlap admitted")
		}
		if created != 0 || !reflect.DeepEqual(before, recoveryTree(t, f.service.root)) {
			t.Fatal("outside candidate path wrote or sent")
		}
	})
}

func TestUSRecoveryExpiresBeforeClaim(t *testing.T) {
	f, a, now := recoveryFixture(t, "positive")
	a.SendDates = a.SendDates[:1]
	created := 0
	h := recoveryHooks(f, now, &created)
	checks := 0
	h.CheckRuntime = func() error {
		checks++
		if checks == 3 {
			*now = a.ExpiresAt
		}
		return nil
	}
	_, err := RunUSCalendarRecovery(context.Background(), a, strings.Repeat("d", 64), "execute", h)
	if err == nil {
		t.Fatal("identity/preflight latency crossed expiry and still sent")
	}
	if _, err := os.Stat(f.service.usAttemptClaimPath("ls-us", recoveryDates[0], 7)); !os.IsNotExist(err) {
		t.Fatal("expired preflight consumed a new claim")
	}
	if _, ls := f.counts(recoveryDates[0]); ls != 0 {
		t.Fatal("expired preflight sent")
	}
}
