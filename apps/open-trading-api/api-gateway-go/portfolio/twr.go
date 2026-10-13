package portfolio

import (
	"math"
	"sort"
	"time"
)

// CalculateTWR applies the date-only convention when no intraday NAV exists:
// deposits enter at period start and withdrawals leave at period end. The two
// directions are summed separately and are never netted. Dividends, fees, tax,
// trades, and FX conversions are not external CashFlows, so their NAV effect
// remains performance.
func CalculateTWR(snapshots []Snapshot) []PerformancePoint {
	ordered := append([]Snapshot(nil), snapshots...)
	sort.Slice(ordered, func(i, j int) bool { return ordered[i].LogicalDate < ordered[j].LogicalDate })
	points := make([]PerformancePoint, 0, len(ordered))
	var cumulative float64
	for index, snapshot := range ordered {
		point := PerformancePoint{
			LogicalDate: snapshot.LogicalDate, TS: snapshot.TS, NAVKRW: snapshot.NAVKRW,
			Status: "unavailable", Adjusted: snapshot.AdjustmentStatus == "adjusted",
		}
		if snapshot.ContinuityReason != "" {
			cumulative = 0
			point.Reason = snapshot.ContinuityReason
			points = append(points, point)
			continue
		}
		if snapshot.BreakBefore {
			cumulative = 0
			point.Reason = "nav_basis_changed"
			point.CumulativeLogReturn = floatPtr(0)
			points = append(points, point)
			continue
		}
		if index == 0 {
			point.Reason = "no_prior_snapshot"
			points = append(points, point)
			continue
		}
		if reason := flowCoverageReason(snapshot, ordered[index-1]); reason != "" {
			cumulative = 0
			point.Reason = reason
			points = append(points, point)
			continue
		}
		var deposits, withdrawals float64
		flowsValid := true
		for _, flow := range snapshot.CashFlows {
			// kt00015 returns a requested range, so consecutive snapshots can
			// contain the same rows. Apply each external flow exactly once in the
			// open/closed snapshot interval instead of counting the full range on
			// every day.
			if flow.OccurredAt.IsZero() || !flow.OccurredAt.After(ordered[index-1].AsOf) || flow.OccurredAt.After(snapshot.AsOf) {
				continue
			}
			amount, ok := ConvertFlowToKRW(flow, snapshot.ExchangeRate)
			if !ok || amount < 0 {
				flowsValid = false
				break
			}
			switch flow.Direction {
			case "deposit":
				deposits += amount
			case "withdrawal":
				withdrawals += amount
			default:
				flowsValid = false
			}
		}
		if !flowsValid {
			point.Reason = "cash_flow_unavailable"
			points = append(points, point)
			continue
		}
		denominator := ordered[index-1].NAVKRW + deposits
		if denominator <= 0 || !finite(denominator) {
			point.Reason = "non_positive_denominator"
			points = append(points, point)
			continue
		}
		dayReturn := (snapshot.NAVKRW+withdrawals)/denominator - 1
		if dayReturn <= -1 || !finite(dayReturn) {
			point.Reason = "return_out_of_domain"
			points = append(points, point)
			continue
		}
		logReturn := math.Log1p(dayReturn)
		if !finite(logReturn) {
			point.Reason = "log_return_unavailable"
			points = append(points, point)
			continue
		}
		cumulative += logReturn
		point.Status = "available"
		point.DailyReturn = floatPtr(dayReturn)
		point.DailyLogReturn = floatPtr(logReturn)
		point.CumulativeLogReturn = floatPtr(cumulative)
		if !point.Adjusted {
			point.Reason = "cashflow_unavailable_unadjusted"
		}
		points = append(points, point)
	}
	return points
}

func floatPtr(value float64) *float64 { return &value }

func flowCoverageReason(current, previous Snapshot) string {
	coverage := current.FlowCoverage
	if coverage == nil {
		if current.Broker != "" && current.AdjustmentStatus == "adjusted" {
			return "cash_flow_coverage_unavailable"
		}
		return ""
	}
	if coverage.Status == "unsupported" {
		return ""
	}
	if coverage.Status != "complete" {
		return "cash_flow_unavailable"
	}
	// Dates are the existing broker query's inclusive UTC+9 transaction dates.
	// Do not promote a successful 35-day request into lifetime flow coverage.
	location := time.FixedZone("KST", 9*60*60)
	from, e1 := time.ParseInLocation("2006-01-02", coverage.From, location)
	to, e2 := time.ParseInLocation("2006-01-02", coverage.To, location)
	if e1 != nil || e2 != nil || from.After(previous.AsOf) || !to.AddDate(0, 0, 1).After(current.AsOf) {
		return "cash_flow_coverage_unavailable"
	}
	return ""
}
func CalendarBoundSnapshots(input []Snapshot, days []CaptureDayState) []Snapshot {
	out := append([]Snapshot(nil), input...)
	sort.Slice(out, func(i, j int) bool { return out[i].LogicalDate < out[j].LogicalDate })
	calendar := map[string]CaptureDayState{}
	for _, d := range days {
		calendar[d.LogicalDate] = d
	}
	for i := 1; i < len(out); i++ {
		prior, e1 := LogicalUTCDate(out[i-1].LogicalDate)
		current, e2 := LogicalUTCDate(out[i].LogicalDate)
		if e1 != nil || e2 != nil || !current.After(prior) {
			out[i].ContinuityReason = "logical_date_unverified"
			continue
		}
		for d := prior.AddDate(0, 0, 1); d.Before(current); d = d.AddDate(0, 0, 1) {
			if !ConfirmedClosedDay(calendar[d.Format("2006-01-02")]) {
				out[i].ContinuityReason = "missing_logical_date"
				break
			}
		}
	}
	return out
}
