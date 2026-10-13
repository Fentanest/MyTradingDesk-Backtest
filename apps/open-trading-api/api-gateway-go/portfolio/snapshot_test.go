package portfolio

import (
	"testing"
	"time"
)

func TestBuildSnapshotsWritesThreeScopesAndConvertsOnlyWithTossMidRate(t *testing.T) {
	plan := EvaluationPlan{
		LogicalDate: "2026-09-02", Status: "final", Eligible: true,
		Components: []Component{{Market: "kr", TradingDate: "2026-09-02", Status: "final"}, {Market: "us", TradingDate: "2026-09-02", Status: "final"}},
	}
	overview := Overview{AsOf: time.Date(2026, 9, 2, 20, 10, 0, 0, time.UTC), Accounts: []Account{{
		Broker: "kiwoom", AccountRef: "acct_abcdefghijklmnopqrstuvwx", ValuationStatus: "complete", ReturnAdjustment: "adjusted",
		Cash: []CashBalance{{Currency: "KRW", Amount: 100}, {Currency: "USD", Amount: 2}},
		Holdings: []Holding{
			{Market: "kr", Currency: "KRW", EvaluationAmount: 300},
			{Market: "us", Currency: "USD", EvaluationAmount: 4},
		},
		CashFlows: []CashFlow{{Currency: "KRW", Amount: 10}, {Currency: "USD", Amount: 1}},
	}}}
	rate := ExchangeRate{Source: "toss", Base: "USD", Quote: "KRW", MidRate: 1_400}
	snapshots, failures := BuildSnapshots(overview, plan, rate)
	if len(failures) != 0 || len(snapshots) != 3 {
		t.Fatalf("snapshots=%#v failures=%#v", snapshots, failures)
	}
	byScope := map[string]Snapshot{}
	for _, snapshot := range snapshots {
		byScope[snapshot.Scope] = snapshot
	}
	if byScope["kr-regular"].NAVKRW != 400 || byScope["us-regular"].NAVKRW != 8_400 || byScope["global"].NAVKRW != 8_800 {
		t.Fatalf("scope NAVs=%#v", byScope)
	}
	if len(byScope["kr-regular"].CashFlows) != 1 || len(byScope["us-regular"].CashFlows) != 1 || len(byScope["global"].CashFlows) != 2 {
		t.Fatalf("scope cash flows=%#v", byScope)
	}
	if byScope["global"].ExchangeRate.Source != "toss" || byScope["global"].ExchangeRate.Fallback {
		t.Fatalf("exchange rate=%#v", byScope["global"].ExchangeRate)
	}
}

func TestBuildSnapshotsRejectsPartialValuationAndUnfinalPlan(t *testing.T) {
	plan := EvaluationPlan{LogicalDate: "2026-09-02", Status: "final", Eligible: true}
	overview := Overview{Accounts: []Account{{Broker: "kis", AccountRef: "acct_abcdefghijklmnopqrstuvwx", ValuationStatus: "partial"}}}
	if snapshots, failures := BuildSnapshots(overview, plan, ExchangeRate{MidRate: 1_400}); len(snapshots) != 0 || len(failures) != 1 || failures[0].ErrorClass != "partial_valuation" {
		t.Fatalf("partial snapshots=%#v failures=%#v", snapshots, failures)
	}
	plan.Status, plan.Eligible, plan.Reason = "stale", false, "latest_component_not_final"
	if snapshots, failures := BuildSnapshots(Overview{}, plan, ExchangeRate{MidRate: 1_400}); len(snapshots) != 0 || len(failures) != 1 || failures[0].ErrorClass != "stale" {
		t.Fatalf("stale snapshots=%#v failures=%#v", snapshots, failures)
	}
}

func TestBuildSnapshotsRejectsUnavailableNativeCashEvenIfValuationSaysComplete(t *testing.T) {
	plan := EvaluationPlan{LogicalDate: "2026-09-02", Status: "final", Eligible: true}
	account := Account{
		Broker: "toss", ValuationStatus: "complete",
		Cash: []CashBalance{{Currency: "KRW", Amount: 250000}},
		NativeCoverage: []NativeSourceCoverage{
			{Currency: "KRW", HoldingsStatus: "complete", CashStatus: "complete"},
			{Currency: "USD", HoldingsStatus: "complete", CashStatus: "unavailable"},
		},
	}
	snapshots, failures := BuildSnapshots(Overview{Accounts: []Account{account}}, plan, ExchangeRate{MidRate: 1400})
	if len(snapshots) != 0 || len(failures) != 1 || failures[0].ErrorClass != "partial_valuation" {
		t.Fatalf("unavailable USD cash snapshots=%#v failures=%#v", snapshots, failures)
	}
}

func TestBuildSnapshotsRejectsUnsupportedValuationBoundaryInsteadOfDroppingIt(t *testing.T) {
	plan := EvaluationPlan{LogicalDate: "2026-09-02", Status: "final", Eligible: true}
	overview := Overview{Accounts: []Account{{
		Broker: "kis", AccountRef: "acct_abcdefghijklmnopqrstuvwx", ValuationStatus: "complete",
		Cash: []CashBalance{{Currency: "JPY", Amount: 1}},
	}}}
	snapshots, failures := BuildSnapshots(overview, plan, ExchangeRate{MidRate: 1_400})
	if len(snapshots) != 0 || len(failures) != 1 || failures[0].ErrorClass != "valuation_boundary_unavailable" {
		t.Fatalf("unsupported currency snapshots=%#v failures=%#v", snapshots, failures)
	}
}
