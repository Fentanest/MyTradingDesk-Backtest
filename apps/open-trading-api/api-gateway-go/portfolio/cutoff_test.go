package portfolio

import (
	"testing"
	"time"
)

func closeAt(t *testing.T, market, date, zone string, hour, minute int, confirmed bool) MarketClose {
	t.Helper()
	location, err := time.LoadLocation(zone)
	if err != nil {
		t.Fatal(err)
	}
	day, err := time.ParseInLocation("2006-01-02", date, location)
	if err != nil {
		t.Fatal(err)
	}
	instant := time.Date(day.Year(), day.Month(), day.Day(), hour, minute, 0, 0, location)
	return MarketClose{Market: market, TradingDate: date, ScheduledClose: instant, AsOf: instant.Add(10 * time.Minute), Confirmed: confirmed}
}

func TestGlobalCutoffTracksUSDST(t *testing.T) {
	summer, err := GlobalCutoff("2026-07-15")
	if err != nil {
		t.Fatal(err)
	}
	winter, err := GlobalCutoff("2026-12-15")
	if err != nil {
		t.Fatal(err)
	}
	if summer.UTC().Hour() != 20 || winter.UTC().Hour() != 21 {
		t.Fatalf("DST cutoff UTC hours = summer %d winter %d", summer.UTC().Hour(), winter.UTC().Hour())
	}
}

func TestPlanEvaluationIncludesUSCloseAtExactGlobalCutoff(t *testing.T) {
	date := "2026-09-02"
	plan, err := PlanEvaluation(date, true,
		[]MarketClose{closeAt(t, "kr", date, "Asia/Seoul", 15, 30, true)},
		[]MarketClose{closeAt(t, "us", date, "America/New_York", 16, 0, true)},
	)
	if err != nil {
		t.Fatal(err)
	}
	if !plan.Eligible || plan.Components[1].TradingDate != date {
		t.Fatalf("equal cutoff was excluded: %#v", plan)
	}
}

func TestPlanEvaluationDoesNotSilentlyConfirmPriorUSCloseWhenTodayIsUnconfirmed(t *testing.T) {
	date := "2026-09-02"
	plan, err := PlanEvaluation(date, true,
		[]MarketClose{closeAt(t, "kr", date, "Asia/Seoul", 15, 30, true)},
		[]MarketClose{
			closeAt(t, "us", "2026-09-01", "America/New_York", 16, 0, true),
			closeAt(t, "us", date, "America/New_York", 16, 0, false),
		},
	)
	if err != nil {
		t.Fatal(err)
	}
	if plan.Eligible || plan.Status != "stale" || plan.Components[1].TradingDate != date || plan.Components[1].Status != "stale" {
		t.Fatalf("unconfirmed close fell back silently: %#v", plan)
	}
}

func TestPlanEvaluationUsesUnionDayAndMarksKRHoliday(t *testing.T) {
	date := "2026-05-05"
	plan, err := PlanEvaluation(date, true,
		[]MarketClose{closeAt(t, "kr", "2026-05-04", "Asia/Seoul", 15, 30, true)},
		[]MarketClose{closeAt(t, "us", date, "America/New_York", 16, 0, true)},
	)
	if err != nil {
		t.Fatal(err)
	}
	if !plan.Eligible || !plan.Components[0].Holiday || plan.Components[1].Holiday {
		t.Fatalf("mixed-market holiday plan = %#v", plan)
	}
	closed, err := PlanEvaluation("2026-12-25", false, nil, nil)
	if err != nil {
		t.Fatal(err)
	}
	if closed.Eligible || closed.Reason != "both_markets_closed" {
		t.Fatalf("closed plan = %#v", closed)
	}
}
