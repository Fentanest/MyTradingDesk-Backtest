package handlers

// V2 public relative-return projection plus U2 page GET registration.
//
// This route is intentionally a second DTO, not a redacted private response.
// Only date and relative-return values cross the boundary. NAV, currency,
// broker/account identity, holdings, cash, transactions, FX, raw timestamps,
// and upstream errors have no fields in these types. The projection reads the
// local snapshot store only. The three U2 page routes below use the separate
// sanitized DTO and may start/join the approved fast_balance account refresh;
// public-performance itself never falls through to a broker read.

import (
	"math"
	"sort"
	"time"

	"github.com/gofiber/fiber/v2"
	portfoliomodel "github.com/koreainvestment/open-trading-api/api-gateway-go/portfolio"
)

type publicPortfolioCurvePoint struct {
	Date                string  `json:"date"`
	CumulativeReturnPct float64 `json:"cumulative_return_pct"`
}

type publicPortfolioPeriodReturns struct {
	OneDay   *float64 `json:"one_day"`
	OneMonth *float64 `json:"one_month"`
	YTD      *float64 `json:"ytd"`
	All      *float64 `json:"all"`
}

type publicPortfolioPerformance struct {
	SchemaVersion    int                          `json:"schema_version"`
	AsOfDate         string                       `json:"as_of_date"`
	Status           string                       `json:"status"`
	Curve            []publicPortfolioCurvePoint  `json:"curve"`
	PeriodReturnsPct publicPortfolioPeriodReturns `json:"period_returns_pct"`
}

func RegisterPortfolioPublic(group fiber.Router, deps *Deps) {
	registerPricingPublic(group, deps)
	group.Get("/public-performance", func(c *fiber.Ctx) error {
		c.Set(fiber.HeaderCacheControl, "no-store")
		result := emptyPublicPortfolioPerformance("unavailable")
		bundle, release, err := acquirePortfolioGeneration(c.UserContext(), deps)
		if err != nil || bundle.Snapshots == nil {
			return c.JSON(result)
		}
		defer release()
		histories, err := bundle.Snapshots.Histories("global")
		if err != nil {
			// The public DTO deliberately does not reflect storage error text.
			return c.JSON(result)
		}
		days, err := bundle.Snapshots.PerformanceDays()
		if err != nil {
			return c.JSON(result)
		}
		return c.JSON(projectPublicPortfolioPerformance(histories, days))
	})
	group.Get("/snapshots", func(c *fiber.Ctx) error {
		startFastPortfolioRefresh(deps)
		return portfolioPageResponse(c, deps, false)
	})
	group.Get("/overview", func(c *fiber.Ctx) error {
		return portfolioPageResponse(c, deps, true)
	})
	group.Get("/performance", func(c *fiber.Ctx) error {
		return portfolioPageResponse(c, deps, false)
	})
}

func emptyPublicPortfolioPerformance(status string) publicPortfolioPerformance {
	return publicPortfolioPerformance{
		SchemaVersion: portfoliomodel.SchemaVersion,
		Status:        status,
		Curve:         []publicPortfolioCurvePoint{},
		PeriodReturnsPct: publicPortfolioPeriodReturns{
			OneDay: nil, OneMonth: nil, YTD: nil, All: nil,
		},
	}
}

// projectPublicPortfolioPerformance builds a single all-portfolio TWR from
// dates shared by every persisted account. Using a union would create false
// returns whenever one account missed a capture. Absolute NAV is used only as
// an internal weighting input and never enters the projection DTO.
func projectPublicPortfolioPerformance(histories []portfoliomodel.SnapshotHistory, coverage ...[]portfoliomodel.CaptureDayState) publicPortfolioPerformance {
	result := emptyPublicPortfolioPerformance("insufficient_data")
	combined, _ := commonPortfolioSnapshots(histories)
	latestIncomplete := false
	if len(coverage) > 0 {
		combined, _, latestIncomplete = coveredPortfolioSnapshots(histories, coverage[0])
	}
	if len(combined) == 0 {
		result.Status = "unavailable"
		return result
	}

	allAdjusted := true
	points := portfoliomodel.CalculateTWR(combined)
	for index, point := range points {
		if point.Reason == "nav_basis_changed" || point.Reason == "configuration_changed" || point.Reason == "missing_logical_date" || point.Reason == "cash_flow_unavailable" || point.Reason == "cash_flow_coverage_unavailable" {
			allAdjusted = true
			// Public period returns must not pick an anchor from the incompatible
			// pre-cutover NAV basis. Keep only the newest corrected segment.
			result.Curve = result.Curve[:0]
			result.Curve = append(result.Curve, publicPortfolioCurvePoint{Date: point.LogicalDate, CumulativeReturnPct: 0})
			continue
		}
		if index == 0 && point.Reason == "no_prior_snapshot" {
			result.Curve = append(result.Curve, publicPortfolioCurvePoint{
				Date: point.LogicalDate, CumulativeReturnPct: 0,
			})
			continue
		}
		if point.CumulativeLogReturn == nil || !finitePublicReturn(*point.CumulativeLogReturn) {
			continue
		}
		if point.Status == "available" && !point.Adjusted {
			allAdjusted = false
		}
		value := math.Expm1(*point.CumulativeLogReturn) * 100
		if finitePublicReturn(value) {
			result.Curve = append(result.Curve, publicPortfolioCurvePoint{
				Date: point.LogicalDate, CumulativeReturnPct: value,
			})
		}
	}
	if len(result.Curve) == 0 {
		result.Status = "unavailable"
		return result
	}

	result.AsOfDate = result.Curve[len(result.Curve)-1].Date
	if len(result.Curve) >= 2 {
		result.Status = "available"
		if !allAdjusted {
			result.Status = "available_unadjusted"
		}
		result.PeriodReturnsPct = publicPeriodReturns(result.Curve)
	}
	if latestIncomplete {
		result.Status = "unavailable"
		result.PeriodReturnsPct = publicPortfolioPeriodReturns{}
	}
	return result
}

func commonPortfolioSnapshots(histories []portfoliomodel.SnapshotHistory) ([]portfoliomodel.Snapshot, bool) {
	if len(histories) == 0 {
		return []portfoliomodel.Snapshot{}, false
	}
	byDate := make(map[string][]portfoliomodel.Snapshot)
	for _, history := range histories {
		seen := make(map[string]bool)
		for _, snapshot := range history.Snapshots {
			if !seen[snapshot.LogicalDate] {
				byDate[snapshot.LogicalDate] = append(byDate[snapshot.LogicalDate], snapshot)
				seen[snapshot.LogicalDate] = true
			}
		}
	}
	dates := make([]string, 0, len(byDate))
	for date, snapshots := range byDate {
		if len(snapshots) == len(histories) {
			dates = append(dates, date)
		}
	}
	sort.Strings(dates)

	allAdjusted := true
	combined := make([]portfoliomodel.Snapshot, 0, len(dates))
	for _, date := range dates {
		synthetic := portfoliomodel.Snapshot{
			SchemaVersion:    portfoliomodel.SchemaVersion,
			NAVBasis:         portfoliomodel.NAVBasisCorrectedGross,
			LogicalDate:      date,
			CashFlows:        []portfoliomodel.CashFlow{},
			AdjustmentStatus: "adjusted",
		}
		for _, snapshot := range byDate[date] {
			synthetic.BreakBefore = synthetic.BreakBefore || snapshot.BreakBefore
			synthetic.NAVKRW += snapshot.NAVKRW
			if snapshot.TS.After(synthetic.TS) {
				synthetic.TS = snapshot.TS
			}
			if snapshot.AsOf.After(synthetic.AsOf) {
				synthetic.AsOf = snapshot.AsOf
			}
			if snapshot.AdjustmentStatus != "adjusted" {
				synthetic.AdjustmentStatus = "unadjusted"
				allAdjusted = false
			}
			for _, flow := range snapshot.CashFlows {
				amount, ok := portfoliomodel.ConvertFlowToKRW(flow, snapshot.ExchangeRate)
				if !ok {
					// Preserve an invalid marker so CalculateTWR fails closed for
					// this interval instead of silently dropping a cash flow.
					amount = -1
				}
				synthetic.CashFlows = append(synthetic.CashFlows, portfoliomodel.CashFlow{
					TransactionID: flow.TransactionID,
					OccurredAt:    flow.OccurredAt,
					Direction:     flow.Direction,
					Currency:      "KRW",
					Amount:        amount,
				})
			}
		}
		combined = append(combined, synthetic)
	}
	return combined, allAdjusted
}

func publicPeriodReturns(curve []publicPortfolioCurvePoint) publicPortfolioPeriodReturns {
	result := publicPortfolioPeriodReturns{}
	if len(curve) < 2 {
		return result
	}
	latest := curve[len(curve)-1]
	result.OneDay = publicReturnBetween(curve[len(curve)-2], latest)
	result.All = publicReturnBetween(curve[0], latest)

	asOf, err := time.Parse("2006-01-02", latest.Date)
	if err != nil {
		return result
	}
	if anchor, ok := publicCurveAnchor(curve, asOf.AddDate(0, -1, 0)); ok {
		result.OneMonth = publicReturnBetween(anchor, latest)
	}
	yearStart := time.Date(asOf.Year(), time.January, 1, 0, 0, 0, 0, time.UTC)
	if anchor, ok := publicCurveAnchor(curve, yearStart.AddDate(0, 0, -1)); ok {
		result.YTD = publicReturnBetween(anchor, latest)
	}
	return result
}

func publicCurveAnchor(curve []publicPortfolioCurvePoint, cutoff time.Time) (publicPortfolioCurvePoint, bool) {
	for index := len(curve) - 1; index >= 0; index-- {
		date, err := time.Parse("2006-01-02", curve[index].Date)
		if err == nil && !date.After(cutoff) {
			return curve[index], true
		}
	}
	return publicPortfolioCurvePoint{}, false
}

func publicReturnBetween(first, last publicPortfolioCurvePoint) *float64 {
	denominator := 1 + first.CumulativeReturnPct/100
	if denominator <= 0 || !finitePublicReturn(denominator) {
		return nil
	}
	value := ((1+last.CumulativeReturnPct/100)/denominator - 1) * 100
	if !finitePublicReturn(value) {
		return nil
	}
	return &value
}

func finitePublicReturn(value float64) bool {
	return !math.IsNaN(value) && !math.IsInf(value, 0)
}

// Date-frozen registration, not the set of directories that happen to exist,
// determines the all-account denominator. Missing past composition stays unknown.
func coveredPortfolioSnapshots(histories []portfoliomodel.SnapshotHistory, days []portfoliomodel.CaptureDayState) ([]portfoliomodel.Snapshot, bool, bool) {
	byAccount := map[string]map[string]portfoliomodel.Snapshot{}
	for _, h := range histories {
		key := h.Broker + "\x00" + h.AccountRef
		dates := map[string]portfoliomodel.Snapshot{}
		for _, s := range h.Snapshots {
			dates[s.LogicalDate] = s
		}
		byAccount[key] = dates
	}
	ordered := append([]portfoliomodel.CaptureDayState(nil), days...)
	sort.Slice(ordered, func(i, j int) bool { return ordered[i].LogicalDate < ordered[j].LogicalDate })
	out := []portfoliomodel.Snapshot{}
	adjusted := true
	priorGeneration := ""
	latestIncomplete := false
	priorAccounts := map[string]portfoliomodel.Snapshot{}
	for _, d := range ordered {
		if portfoliomodel.ConfirmedClosedDay(d) {
			continue
		}
		latestIncomplete = true
		if d.Status != "complete" || d.ConfigurationGeneration == "" || len(d.Expected) == 0 {
			continue
		}
		rows := []portfoliomodel.SnapshotHistory{}
		valid := true
		nextAccounts := map[string]portfoliomodel.Snapshot{}
		flowReason := ""
		for _, a := range d.Expected {
			key := a.Broker + "\x00" + a.AccountRef
			row, ok := byAccount[key][d.LogicalDate]
			if !ok {
				valid = false
				break
			}
			nextAccounts[key] = row
			if prev, ok := priorAccounts[key]; ok {
				points := portfoliomodel.CalculateTWR([]portfoliomodel.Snapshot{prev, row})
				if len(points) == 2 && (points[1].Reason == "cash_flow_unavailable" || points[1].Reason == "cash_flow_coverage_unavailable") {
					flowReason = points[1].Reason
				}
			}
			rows = append(rows, portfoliomodel.SnapshotHistory{Broker: a.Broker, AccountRef: a.AccountRef, Snapshots: []portfoliomodel.Snapshot{row}})
		}
		if !valid {
			continue
		}
		combined, allAdjusted := commonPortfolioSnapshots(rows)
		if len(combined) != 1 {
			continue
		}
		v := combined[0]
		if priorGeneration != "" && priorGeneration != d.ConfigurationGeneration {
			v.ContinuityReason = "configuration_changed"
		} else if flowReason != "" {
			v.ContinuityReason = flowReason
		}
		out = append(out, v)
		adjusted = adjusted && allAdjusted
		priorGeneration = d.ConfigurationGeneration
		priorAccounts = nextAccounts
		latestIncomplete = false
	}
	out = portfoliomodel.CalendarBoundSnapshots(out, days)
	return out, adjusted, latestIncomplete
}
