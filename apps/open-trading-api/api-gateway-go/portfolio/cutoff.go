package portfolio

import (
	"fmt"
	"sort"
	"time"
)

var et = mustLocation("America/New_York")

func mustLocation(name string) *time.Location {
	location, err := time.LoadLocation(name)
	if err != nil {
		panic(err)
	}
	return location
}

// GlobalCutoff is 16:00 America/New_York. The returned instant naturally moves
// by one UTC hour across DST; a fixed KST/UTC offset is intentionally rejected.
func GlobalCutoff(logicalDate string) (time.Time, error) {
	date, err := time.ParseInLocation("2006-01-02", logicalDate, et)
	if err != nil {
		return time.Time{}, fmt.Errorf("invalid logical date: %w", err)
	}
	return time.Date(date.Year(), date.Month(), date.Day(), 16, 0, 0, 0, et), nil
}

func LogicalUTCDate(logicalDate string) (time.Time, error) {
	date, err := time.Parse("2006-01-02", logicalDate)
	if err != nil {
		return time.Time{}, err
	}
	return time.Date(date.Year(), date.Month(), date.Day(), 0, 0, 0, 0, time.UTC), nil
}

// PlanEvaluation selects the latest scheduled close at or before the global
// cutoff. Equality is included. If that latest close is not confirmed, it is
// reported stale instead of silently choosing a prior day's confirmed close.
func PlanEvaluation(logicalDate string, unionTradingDay bool, krCloses, usCloses []MarketClose) (EvaluationPlan, error) {
	cutoff, err := GlobalCutoff(logicalDate)
	if err != nil {
		return EvaluationPlan{}, err
	}
	plan := EvaluationPlan{LogicalDate: logicalDate, Cutoff: cutoff, Status: "unavailable", Components: []Component{}}
	if !unionTradingDay {
		plan.Reason = "both_markets_closed"
		return plan, nil
	}
	kr, krOK := selectComponent("kr", logicalDate, cutoff, krCloses)
	us, usOK := selectComponent("us", logicalDate, cutoff, usCloses)
	plan.Components = []Component{kr, us}
	if !krOK || !usOK {
		plan.Status = "unavailable"
		plan.Reason = "component_close_unavailable"
		return plan, nil
	}
	if kr.Status != "final" || us.Status != "final" {
		plan.Status = "stale"
		plan.Reason = "latest_component_not_final"
		return plan, nil
	}
	plan.Eligible = true
	plan.Status = "final"
	return plan, nil
}

func selectComponent(market, logicalDate string, cutoff time.Time, closes []MarketClose) (Component, bool) {
	candidates := append([]MarketClose(nil), closes...)
	sort.Slice(candidates, func(i, j int) bool { return candidates[i].ScheduledClose.Before(candidates[j].ScheduledClose) })
	var selected *MarketClose
	for i := range candidates {
		candidate := &candidates[i]
		if candidate.ScheduledClose.After(cutoff) {
			continue
		}
		if selected == nil || selected.ScheduledClose.Before(candidate.ScheduledClose) {
			selected = candidate
		}
	}
	if selected == nil {
		return Component{Market: market, Status: "unavailable"}, false
	}
	status := "stale"
	if selected.Confirmed {
		status = "final"
	}
	return Component{
		Market: market, TradingDate: selected.TradingDate,
		ScheduledClose: selected.ScheduledClose, AsOf: selected.AsOf,
		Status: status, Holiday: selected.TradingDate != logicalDate,
	}, true
}
