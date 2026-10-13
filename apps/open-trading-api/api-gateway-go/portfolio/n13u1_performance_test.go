package portfolio

import (
	"os"
	"testing"
	"time"
)

func TestN13U1CalendarGapAndFlowCoverage(t *testing.T) {
	first := twrSnapshot("2026-09-02", 100)
	last := twrSnapshot("2026-09-04", 110)
	p := CalculateTWR(CalendarBoundSnapshots([]Snapshot{first, last}, nil))
	if p[1].DailyReturn != nil || p[1].Reason != "missing_logical_date" {
		t.Fatal(p)
	}
	closed := CaptureDayState{LogicalDate: "2026-09-03", Status: "market_closed", Plan: EvaluationPlan{Reason: "both_markets_closed", Components: []Component{{Market: "kr", Status: "closed", Holiday: true, TradingDate: "2026-09-03"}, {Market: "us", Status: "closed", Holiday: true, TradingDate: "2026-09-03"}}}}
	p = CalculateTWR(CalendarBoundSnapshots([]Snapshot{first, last}, []CaptureDayState{closed}))
	if p[1].DailyReturn == nil {
		t.Fatal(p)
	}
	for _, coverage := range []*FlowCoverage{{Status: "failed"}, {Status: "not_requested"}, {Status: "complete", From: "2026-09-04", To: "2026-09-05"}} {
		last.FlowCoverage = coverage
		p = CalculateTWR([]Snapshot{first, last})
		if p[1].DailyReturn != nil {
			t.Fatal(coverage, p)
		}
	}
	last.FlowCoverage = &FlowCoverage{Status: "unsupported"}
	p = CalculateTWR([]Snapshot{first, last})
	if p[1].DailyReturn == nil {
		t.Fatal(p)
	}
	last.FlowCoverage = &FlowCoverage{Status: "complete", From: "2026-09-01", To: "2026-09-05"}
	p = CalculateTWR([]Snapshot{first, last})
	if p[1].DailyReturn == nil {
		t.Fatal(p)
	}
}
func TestN13U1CompletionMarkerDoesNotReplaceTripletBytes(t *testing.T) {
	cache, plan, rate, now := n13DayFixture()
	cache.Overview.Errors = nil
	s := NewStore(t.TempDir())
	out, e := s.CaptureDay(cache, plan, rate, []string{"fixture"}, now)
	if e != nil || !s.VerifyDay(out.Day) {
		t.Fatal(out, e)
	}
	row := out.Captures[0].Snapshots[1]
	if e = os.Remove(s.path(row.Broker, row.AccountRef, row.Scope, row.LogicalDate)); e != nil {
		t.Fatal(e)
	}
	if s.VerifyDay(out.Day) {
		t.Fatal("missing scope accepted")
	}
	days, e := s.PerformanceDays()
	if e != nil || days[0].Status != "coverage_unverified" {
		t.Fatal(days, e)
	}
	resumed, e := s.CaptureDay(cache, plan, rate, []string{"fixture"}, now.Add(time.Minute))
	if e != nil || resumed.NewScopes != 1 || !s.VerifyDay(resumed.Day) {
		t.Fatal(resumed, e)
	}
}

func TestN13U1LegacyAdjustedWithoutRangeIsUnverified(t *testing.T) {
	a := twrSnapshot("2026-09-01", 100)
	b := twrSnapshot("2026-09-02", 110)
	b.FlowCoverage = nil
	points := CalculateTWR([]Snapshot{a, b})
	if points[1].DailyReturn != nil || points[1].Reason != "cash_flow_coverage_unavailable" {
		t.Fatal(points)
	}
}
