package portfolio

import (
	"os"
	"path/filepath"
	"testing"
	"time"
)

func n13DayFixture() (OverviewCache, EvaluationPlan, ExchangeRate, time.Time) {
	now := time.Date(2026, 9, 2, 20, 11, 0, 0, time.UTC)
	plan := EvaluationPlan{LogicalDate: "2026-09-02", Cutoff: now.Add(-11 * time.Minute), Status: "final", Eligible: true}
	account := Account{Broker: "fixture", AccountRef: "acct_abcdefghijklmnopqrstuvwx", AsOf: now, ValuationStatus: "complete", Cash: []CashBalance{{Currency: "KRW", Amount: 100}}, ReturnAdjustment: "unadjusted"}
	return OverviewCache{SchemaVersion: 2, Mode: RefreshDailyFull, StartedAt: now, CompletedAt: now, Overview: Overview{SchemaVersion: 2, AsOf: now, Accounts: []Account{account}, Errors: []AccountError{{Broker: "failed", ErrorClass: "timeout"}}}}, plan, ExchangeRate{MidRate: 1400}, now
}
func TestN13U1ExpectedFailedSlotIndependentTripletAndFirstBinding(t *testing.T) {
	cache, plan, rate, now := n13DayFixture()
	s := NewStore(t.TempDir())
	out, e := s.CaptureDay(cache, plan, rate, []string{"failed", "fixture"}, now)
	if e != nil || out.NewScopes != 3 || out.CompleteAccounts != 1 || out.UnrecordedAccounts != 1 || out.Day.ConfigurationGeneration != "" {
		t.Fatalf("%+v %v", out, e)
	}
	first, e := s.ReadCaptureDay(plan.LogicalDate)
	if e != nil || len(first.Expected) != 2 || first.Expected[0].AccountRef != "" {
		t.Fatal(first, e)
	}
	account := cache.Overview.Accounts[0]
	account.Broker = "failed"
	account.AccountRef = "acct_ABCDEFGHIJKLMNOPQRSTUVWX"
	cache.Overview.Accounts = append(cache.Overview.Accounts, account)
	cache.Overview.Errors = nil
	out, e = NewStore(filepath.Dir(filepath.Dir(s.root))).CaptureDay(cache, plan, rate, []string{"failed", "fixture"}, now)
	if e != nil || out.Day.Status != "complete" || out.NewScopes != 3 || out.ReusedScopes != 3 || out.Day.ConfigurationGeneration == "" {
		t.Fatalf("first bind %+v %v", out, e)
	}
	cache.Overview.Accounts[1].AccountRef = "acct_123456789012345678901234"
	if _, e = s.CaptureDay(cache, plan, rate, []string{"failed", "fixture"}, now); e == nil {
		t.Fatal("confirmed identity changed")
	}
	cache.Overview.Accounts = cache.Overview.Accounts[:1]
	if _, e = s.CaptureDay(cache, plan, rate, []string{"fixture"}, now); e == nil {
		t.Fatal("registration removed")
	}
	old, e := s.ReadCaptureDay(plan.LogicalDate)
	if e != nil || old.ConfigurationGeneration != out.Day.ConfigurationGeneration {
		t.Fatal("conflict rewrote day")
	}
}
func TestN13U1DayNeverBackdatesCurrentBalancesOrFillsLegacyHoles(t *testing.T) {
	cache, plan, rate, now := n13DayFixture()
	cache.CompletedAt = now.Add(24 * time.Hour)
	s := NewStore(t.TempDir())
	out, e := s.CaptureDay(cache, plan, rate, []string{"fixture", "failed"}, now)
	if e != nil || out.NewScopes != 0 || out.CompleteAccounts != 0 {
		t.Fatal(out, e)
	}
	cache.CompletedAt = now
	rows, _ := BuildSnapshots(cache.Overview, plan, rate)
	if _, _, e = s.Write(rows[0]); e != nil {
		t.Fatal(e)
	}
	out, e = s.CaptureDay(cache, plan, rate, []string{"fixture", "failed"}, now)
	if e != nil || out.NewScopes != 0 || out.CompleteAccounts != 0 {
		t.Fatal(out, e)
	}
	for _, v := range out.Day.Accounts {
		if v.Broker == "fixture" && v.Reason != "legacy_coverage_unverified" {
			t.Fatal(v)
		}
	}
	// A different date cannot retroactively bind yesterday's unknown slot.
	next := plan
	next.LogicalDate = "2026-09-03"
	next.Cutoff = plan.Cutoff.Add(24 * time.Hour)
	cache.StartedAt = now.Add(24 * time.Hour)
	cache.CompletedAt = cache.StartedAt
	cache.Overview.AsOf = cache.StartedAt
	cache.Overview.Accounts[0].AsOf = cache.StartedAt
	if _, e = s.CaptureDay(cache, next, rate, []string{"fixture", "failed"}, cache.StartedAt); e != nil {
		t.Fatal(e)
	}
	old, e := s.ReadCaptureDay(plan.LogicalDate)
	if e != nil || old.Expected[0].AccountRef != "" {
		t.Fatal(old, e)
	}
}
func TestN13U1ResumeAfterDayCompletionRecordLost(t *testing.T) {
	cache, plan, rate, now := n13DayFixture()
	s := NewStore(t.TempDir())
	out, e := s.CaptureDay(cache, plan, rate, []string{"fixture", "failed"}, now)
	if e != nil {
		t.Fatal(e)
	}
	// Durable intent + scopes outlive a failed completion-state write.
	out.Day.Accounts[1].State = "pending"
	out.Day.Accounts[1].InputGeneration = ""
	if e = writeCaptureAtomic(filepath.Join(s.dayRoot(), plan.LogicalDate+".json"), out.Day); e != nil {
		t.Fatal(e)
	}
	if e = os.Remove(s.path("fixture", "acct_abcdefghijklmnopqrstuvwx", "us-regular", plan.LogicalDate)); e != nil {
		t.Fatal(e)
	}
	cache.Overview.Accounts = nil
	cache.Overview.Errors = []AccountError{{Broker: "fixture", ErrorClass: "timeout"}, {Broker: "failed", ErrorClass: "timeout"}}
	out, e = s.CaptureDay(cache, plan, rate, []string{"fixture", "failed"}, now)
	if e != nil || out.NewScopes != 1 || out.ReusedScopes != 2 || out.CompleteAccounts != 1 {
		t.Fatalf("%+v %v", out, e)
	}
}

func TestN13U1PrepareRegistrationRestartAndConfirmedBytes(t *testing.T) {
	cache, plan, rate, now := n13DayFixture()
	root := t.TempDir()
	s := NewStore(root)
	if err := s.PrepareCaptureDay(plan.LogicalDate, []string{"fixture", "failed"}, now); err != nil {
		t.Fatal(err)
	}
	path := filepath.Join(s.dayRoot(), plan.LogicalDate+".json")
	before, err := os.ReadFile(path)
	if err != nil {
		t.Fatal(err)
	}
	restarted := NewStore(root)
	if err = restarted.PrepareCaptureDay(plan.LogicalDate, []string{"failed", "fixture"}, now.Add(time.Minute)); err != nil {
		t.Fatal(err)
	}
	same, _ := os.ReadFile(path)
	if string(same) != string(before) {
		t.Fatal("restart rewrote pending registration")
	}
	if err = restarted.PrepareCaptureDay(plan.LogicalDate, []string{"fixture"}, now); err == nil || err.Error() != "registration_changed" {
		t.Fatal("changed registration accepted", err)
	}
	after, _ := os.ReadFile(path)
	if string(after) != string(before) {
		t.Fatal("conflict changed durable registration")
	}
	out, err := restarted.CaptureDay(cache, plan, rate, []string{"failed", "fixture"}, now)
	if err != nil || out.CompleteAccounts != 1 || out.NewScopes != 3 {
		t.Fatal(out, err)
	}
	confirmed, _ := os.ReadFile(path)
	if err = NewStore(root).PrepareCaptureDay(plan.LogicalDate, []string{"fixture", "failed"}, now.Add(time.Minute)); err != nil {
		t.Fatal(err)
	}
	after, _ = os.ReadFile(path)
	if string(after) != string(confirmed) {
		t.Fatal("prepare changed confirmed identity/completion")
	}
	next := "2026-09-03"
	if err = NewStore(root).PrepareCaptureDay(next, []string{"fixture", "failed"}, now.Add(24*time.Hour)); err != nil {
		t.Fatal(err)
	}
	day, err := s.ReadCaptureDay(next)
	if err != nil {
		t.Fatal(err)
	}
	for _, v := range day.Expected {
		if v.AccountRef != "" {
			t.Fatal("new date borrowed an older ref", v)
		}
	}
}
