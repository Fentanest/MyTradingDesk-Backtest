package portfolio

import (
	"fmt"
	"math"
	"sort"
	"time"
)

var SnapshotScopes = []string{"kr-regular", "us-regular", "global"}

func BuildSnapshots(overview Overview, plan EvaluationPlan, exchangeRate ExchangeRate) ([]Snapshot, []AccountError) {
	snapshots := make([]Snapshot, 0, len(overview.Accounts)*len(SnapshotScopes))
	errors := []AccountError{}
	if !plan.Eligible || plan.Status != "final" {
		return snapshots, []AccountError{{ErrorClass: plan.Status, Message: plan.Reason}}
	}
	if exchangeRate.MidRate <= 0 || !finite(exchangeRate.MidRate) {
		return snapshots, []AccountError{{ErrorClass: "exchange_rate_unavailable", Message: "Toss midRate is unavailable"}}
	}
	ts, err := LogicalUTCDate(plan.LogicalDate)
	if err != nil {
		return snapshots, []AccountError{{ErrorClass: "logical_date_invalid", Message: err.Error()}}
	}
	for _, account := range overview.Accounts {
		if account.ValuationStatus != "complete" || incompleteNativeCashCoverage(account.NativeCoverage) {
			errors = append(errors, AccountError{Broker: account.Broker, ErrorClass: "partial_valuation", Message: "partial account valuation is not snapshotted"})
			continue
		}
		if reason := validateAccountValuation(account); reason != "" {
			errors = append(errors, AccountError{Broker: account.Broker, ErrorClass: "valuation_boundary_unavailable", Message: reason})
			continue
		}
		triplet := make([]Snapshot, 0, len(SnapshotScopes))
		for _, scope := range SnapshotScopes {
			nav := accountNAVKRW(account, scope, exchangeRate.MidRate)
			if !finite(nav) || nav < 0 {
				errors = append(errors, AccountError{Broker: account.Broker, ErrorClass: "nav_unavailable", Message: fmt.Sprintf("%s NAV is unavailable", scope)})
				triplet = nil
				break
			}
			flows := scopeCashFlows(account.CashFlows, scope)
			triplet = append(triplet, Snapshot{
				SchemaVersion: SchemaVersion, Broker: account.Broker, AccountRef: account.AccountRef,
				Scope: scope, LogicalDate: plan.LogicalDate, TS: ts, AsOf: overview.AsOf,
				NAVKRW: nav, NAVBasis: NAVBasisCorrectedGross, Components: append([]Component(nil), plan.Components...),
				ExchangeRate: exchangeRate, CashFlows: flows, AdjustmentStatus: account.ReturnAdjustment, FlowCoverage: account.FlowCoverage,
			})
		}
		if len(triplet) == len(SnapshotScopes) {
			snapshots = append(snapshots, triplet...)
		}
	}
	sort.Slice(snapshots, func(i, j int) bool {
		if snapshots[i].Broker != snapshots[j].Broker {
			return snapshots[i].Broker < snapshots[j].Broker
		}
		if snapshots[i].AccountRef != snapshots[j].AccountRef {
			return snapshots[i].AccountRef < snapshots[j].AccountRef
		}
		return snapshots[i].Scope < snapshots[j].Scope
	})
	return snapshots, errors
}

func incompleteNativeCashCoverage(coverage []NativeSourceCoverage) bool {
	if len(coverage) == 0 {
		return false
	}
	seen := map[string]bool{}
	for _, source := range coverage {
		if source.CashStatus != "complete" {
			return true
		}
		seen[source.Currency] = true
	}
	return !seen["KRW"] || !seen["USD"]
}

func validateAccountValuation(account Account) string {
	for _, cash := range account.Cash {
		if (cash.Currency != "KRW" && cash.Currency != "USD") || !finite(cash.Amount) {
			return "unsupported or non-finite cash valuation"
		}
	}
	for _, holding := range account.Holdings {
		if !finite(holding.EvaluationAmount) {
			return "non-finite holding valuation"
		}
		if (holding.Market == "kr" && holding.Currency != "KRW") ||
			(holding.Market == "us" && holding.Currency != "USD") ||
			(holding.Market != "kr" && holding.Market != "us") {
			return "unsupported holding market or currency"
		}
	}
	return ""
}

func accountNAVKRW(account Account, scope string, midRate float64) float64 {
	var nav float64
	if scope == "kr-regular" || scope == "global" {
		for _, cash := range account.Cash {
			if cash.Currency == "KRW" {
				nav += cash.Amount
			}
		}
	}
	if scope == "us-regular" || scope == "global" {
		for _, cash := range account.Cash {
			if cash.Currency == "USD" {
				nav += cash.Amount * midRate
			}
		}
	}
	for _, holding := range account.Holdings {
		switch {
		case holding.Market == "kr" && (scope == "kr-regular" || scope == "global"):
			nav += holding.EvaluationAmount
		case holding.Market == "us" && (scope == "us-regular" || scope == "global"):
			nav += holding.EvaluationAmount * midRate
		}
	}
	return nav
}

// AccountNAVKRW exposes the same valuation arithmetic to the page projection;
// callers must still provide a documented positive USD/KRW mid-rate whenever
// the account contains USD assets.
func AccountNAVKRW(account Account, scope string, midRate float64) float64 {
	return accountNAVKRW(account, scope, midRate)
}

func scopeCashFlows(flows []CashFlow, scope string) []CashFlow {
	out := make([]CashFlow, 0, len(flows))
	for _, flow := range flows {
		if scope == "global" || (scope == "kr-regular" && flow.Currency == "KRW") || (scope == "us-regular" && flow.Currency == "USD") {
			out = append(out, flow)
		}
	}
	return out
}

func finite(value float64) bool { return !math.IsNaN(value) && !math.IsInf(value, 0) }

func ConvertFlowToKRW(flow CashFlow, rate ExchangeRate) (float64, bool) {
	switch flow.Currency {
	case "KRW":
		return flow.Amount, finite(flow.Amount)
	case "USD":
		value := flow.Amount * rate.MidRate
		return value, rate.MidRate > 0 && finite(value)
	default:
		return 0, false
	}
}

func SnapshotLogicalDateAt(now time.Time) string { return now.In(et).Format("2006-01-02") }
