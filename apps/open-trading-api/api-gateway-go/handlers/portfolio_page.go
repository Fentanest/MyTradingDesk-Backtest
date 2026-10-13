package handlers

// U2 no-token portfolio page projection.
//
// Conclusion: snapshots/overview/performance share one exact page DTO containing
// holdings, KRW valuation, TWR percentages, period returns, freshness, and
// sanitized broker coordinates. V3 adds native-currency decimal totals and an
// explicit capture-coverage state; persisted overview/snapshot schemas stay v2.
// Transactions, cash flows, raw account
// numbers, and upstream error text have no JSON fields. snapshots starts a
// fast_balance refresh while returning the restart-safe cache immediately.

import (
	"context"
	"errors"
	"math"
	"net/http"
	"strconv"
	"time"

	"github.com/gofiber/fiber/v2"
	portfoliomodel "github.com/koreainvestment/open-trading-api/api-gateway-go/portfolio"
)

const portfolioPageSchemaVersion = 3

const portfolioPageStaleAfter = 5 * time.Minute

type portfolioPageHolding struct {
	Native                   portfoliomodel.NativeHolding `json:"native"`
	BrokerPurchaseAmount     *string                      `json:"broker_purchase_amount"`
	QuantityDecimal          *string                      `json:"quantity_decimal"`
	AveragePriceDecimal      *string                      `json:"average_price_decimal"`
	Broker                   string                       `json:"broker"`
	BrokerLabel              string                       `json:"broker_label"`
	AccountRef               string                       `json:"account_ref"`
	Market                   string                       `json:"market"`
	Symbol                   string                       `json:"symbol"`
	Name                     string                       `json:"name"`
	Exchange                 string                       `json:"exchange"`
	Currency                 string                       `json:"currency"`
	Quantity                 *float64                     `json:"quantity"`
	AveragePrice             *float64                     `json:"average_price"`
	CurrentPrice             *float64                     `json:"current_price"`
	EvaluationAmount         *float64                     `json:"evaluation_amount"`
	ProfitLoss               *float64                     `json:"profit_loss"`
	UnrealizedPriceReturnPct *float64                     `json:"unrealized_price_return_pct"`
	ReturnUnavailable        string                       `json:"return_unavailable"`
}

type portfolioPageValuation struct {
	NativeTotals     []portfoliomodel.NativeTotal `json:"native_currency_totals"`
	Broker           string                       `json:"broker"`
	BrokerLabel      string                       `json:"broker_label"`
	AccountRef       string                       `json:"account_ref"`
	NAVKRW           *float64                     `json:"nav_krw"`
	Status           string                       `json:"status"`
	HoldingCount     int                          `json:"holding_count"`
	ReturnAdjustment string                       `json:"return_adjustment"`
}

type portfolioPageTWRPoint struct {
	Date                string   `json:"date"`
	DailyReturnPct      *float64 `json:"daily_return_pct"`
	CumulativeReturnPct *float64 `json:"cumulative_return_pct"`
	Status              string   `json:"status"`
	Adjusted            bool     `json:"adjusted"`
	Reason              string   `json:"reason"`
}

type portfolioPageTWR struct {
	Broker     string                  `json:"broker"`
	AccountRef string                  `json:"account_ref"`
	Points     []portfolioPageTWRPoint `json:"points"`
}

type portfolioPageBrokerError struct {
	Broker     string `json:"broker"`
	ErrorClass string `json:"error_class"`
}

type portfolioPerformanceState struct {
	Status             string `json:"status"`
	Reason             string `json:"reason"`
	LogicalDate        string `json:"logical_date"`
	ExpectedAccounts   int    `json:"expected_accounts"`
	CompleteAccounts   int    `json:"complete_accounts"`
	UnrecordedAccounts int    `json:"unrecorded_accounts"`
	RecordedPoints     int    `json:"recorded_points"`
}
type portfolioPageDTO struct {
	ValuationGeneration string                       `json:"valuation_generation"`
	HoldingGeneration   string                       `json:"holding_generation"`
	NativeTotals        []portfoliomodel.NativeTotal `json:"native_currency_totals"`
	PerformanceState    portfolioPerformanceState    `json:"performance_state"`
	SchemaVersion       int                          `json:"schema_version"`
	AsOf                string                       `json:"as_of"`
	NextRefreshAt       string                       `json:"next_refresh_at"`
	Stale               bool                         `json:"stale"`
	Holdings            []portfolioPageHolding       `json:"holdings"`
	Valuations          []portfolioPageValuation     `json:"valuations"`
	TWR                 []portfolioPageTWR           `json:"twr"`
	PeriodReturnsPct    publicPortfolioPeriodReturns `json:"period_returns_pct"`
	BrokerErrors        []portfolioPageBrokerError   `json:"broker_errors"`
}

func portfolioPageFromCache(snapshots *portfoliomodel.Store, cache portfoliomodel.OverviewCache, found bool, refreshErr error, now time.Time) portfolioPageDTO {
	result := portfolioPageDTO{
		SchemaVersion: portfolioPageSchemaVersion, Stale: true,
		NativeTotals:     portfoliomodel.NativeTotals(nil, true, time.Time{}),
		PerformanceState: portfolioPerformanceState{Status: "unavailable", Reason: "coverage_unverified"},
		Holdings:         []portfolioPageHolding{}, Valuations: []portfolioPageValuation{},
		TWR: []portfolioPageTWR{}, BrokerErrors: []portfolioPageBrokerError{},
	}
	histories := []portfoliomodel.SnapshotHistory{}
	if snapshots != nil {
		if stored, err := snapshots.Histories("global"); err == nil {
			histories = stored
		}
	}
	days := []portfoliomodel.CaptureDayState{}
	if snapshots != nil {
		if v, e := snapshots.PerformanceDays(); e == nil {
			days = v
		}
	}
	historyByAccount := make(map[string][]portfoliomodel.Snapshot, len(histories))
	for _, history := range histories {
		key := history.Broker + "\x00" + history.AccountRef
		historyByAccount[key] = history.Snapshots
		points := portfoliomodel.CalculateTWR(portfoliomodel.CalendarBoundSnapshots(history.Snapshots, days))
		row := portfolioPageTWR{Broker: history.Broker, AccountRef: history.AccountRef, Points: []portfolioPageTWRPoint{}}
		for index, point := range points {
			var daily, cumulative *float64
			if point.DailyReturn != nil {
				value := *point.DailyReturn * 100
				daily = finitePortfolioPointer(value)
			}
			if index == 0 && (point.Reason == "no_prior_snapshot" || point.Reason == "nav_basis_changed") {
				value := float64(0)
				cumulative = finitePortfolioPointer(value)
			} else if point.CumulativeLogReturn != nil {
				value := math.Expm1(*point.CumulativeLogReturn) * 100
				cumulative = finitePortfolioPointer(value)
			}
			row.Points = append(row.Points, portfolioPageTWRPoint{
				Date: point.LogicalDate, DailyReturnPct: daily, CumulativeReturnPct: cumulative,
				Status: point.Status, Adjusted: point.Adjusted, Reason: point.Reason,
			})
		}
		result.TWR = append(result.TWR, row)
	}
	public := projectPublicPortfolioPerformance(histories, days)
	result.PeriodReturnsPct = public.PeriodReturnsPct
	result.PerformanceState.Status = public.Status
	result.PerformanceState.RecordedPoints = len(public.Curve)
	if len(days) > 0 {
		day := days[len(days)-1]
		result.PerformanceState.LogicalDate = day.LogicalDate
		result.PerformanceState.ExpectedAccounts = len(day.Expected)
		for _, a := range day.Accounts {
			if a.State == "complete" {
				result.PerformanceState.CompleteAccounts++
			}
		}
		result.PerformanceState.UnrecordedAccounts = result.PerformanceState.ExpectedAccounts - result.PerformanceState.CompleteAccounts
		result.PerformanceState.Reason = day.Status
	}
	if !found {
		if refreshErr != nil {
			result.BrokerErrors = append(result.BrokerErrors, portfolioPageBrokerError{ErrorClass: "refresh_unavailable"})
		}
		return result
	}

	result.HoldingGeneration = portfolioOverviewGeneration(cache.Overview)
	result.ValuationGeneration = hashProjectionBinding(struct{ Holding, Basis string }{result.HoldingGeneration, "balance_price_vector"})
	result.NativeTotals = portfoliomodel.NativeTotals(cache.Overview.Accounts, len(cache.Overview.Errors) > 0, cache.Overview.AsOf)
	result.AsOf = cache.Overview.AsOf.UTC().Format(time.RFC3339Nano)
	result.NextRefreshAt = cache.NextRefreshAt.UTC().Format(time.RFC3339Nano)
	result.Stale = refreshErr != nil || now.UTC().After(cache.CompletedAt.Add(portfolioPageStaleAfter))
	for _, item := range cache.Overview.Errors {
		result.BrokerErrors = append(result.BrokerErrors, portfolioPageBrokerError{Broker: item.Broker, ErrorClass: item.ErrorClass})
	}
	for _, account := range cache.Overview.Accounts {
		key := account.Broker + "\x00" + account.AccountRef
		history := historyByAccount[key]
		var midRate float64
		if len(history) > 0 {
			midRate = history[len(history)-1].ExchangeRate.MidRate
		}
		nav, available := accountPageNAV(account, midRate)
		valuation := portfolioPageValuation{
			NativeTotals: portfoliomodel.NativeTotals([]portfoliomodel.Account{account}, false, account.AsOf),
			Broker:       account.Broker, BrokerLabel: account.BrokerLabel, AccountRef: account.AccountRef,
			Status: account.ValuationStatus, HoldingCount: len(account.Holdings), ReturnAdjustment: account.ReturnAdjustment,
		}
		if available {
			valuation.NAVKRW = &nav
		} else if valuation.Status == "complete" {
			valuation.Status = "exchange_rate_unavailable"
		}
		result.Valuations = append(result.Valuations, valuation)
		for _, holding := range account.Holdings {
			var priceReturn *float64
			if holding.UnrealizedPriceLogReturn != nil {
				value := math.Expm1(*holding.UnrealizedPriceLogReturn) * 100
				priceReturn = finitePortfolioPointer(value)
			}
			price, _ := portfoliomodel.DecimalFromFloat(holding.CurrentPrice)
			result.Holdings = append(result.Holdings, portfolioPageHolding{
				Native:               portfoliomodel.NativeHoldingValue(holding, price, account.AsOf, "balance_price_vector"),
				BrokerPurchaseAmount: holding.BrokerPurchaseAmount, QuantityDecimal: portfolioDecimalPointer(holding.Quantity, false), AveragePriceDecimal: portfolioDecimalPointer(holding.AveragePrice, true),
				Broker: account.Broker, BrokerLabel: account.BrokerLabel, AccountRef: account.AccountRef,
				Market: holding.Market, Symbol: holding.Symbol, Name: holding.Name, Exchange: holding.Exchange,
				Currency: holding.Currency, Quantity: finitePortfolioPointer(holding.Quantity), AveragePrice: finitePortfolioPointer(holding.AveragePrice),
				CurrentPrice: finitePortfolioPointer(holding.CurrentPrice), EvaluationAmount: finitePortfolioPointer(holding.EvaluationAmount),
				ProfitLoss: finitePortfolioPointer(holding.ProfitLoss), UnrealizedPriceReturnPct: priceReturn,
				ReturnUnavailable: holding.UnrealizedReturnUnavailable,
			})
		}
	}
	if refreshErr != nil {
		var cooldown *portfoliomodel.CooldownError
		if !errors.As(refreshErr, &cooldown) {
			result.BrokerErrors = append(result.BrokerErrors, portfolioPageBrokerError{ErrorClass: "refresh_unavailable"})
		}
	}
	return result
}

func accountPageNAV(account portfoliomodel.Account, midRate float64) (float64, bool) {
	if account.ValuationStatus != "complete" {
		return 0, false
	}
	requiresUSD := false
	for _, cash := range account.Cash {
		requiresUSD = requiresUSD || cash.Currency == "USD"
	}
	for _, holding := range account.Holdings {
		requiresUSD = requiresUSD || holding.Currency == "USD"
	}
	if requiresUSD && midRate <= 0 {
		return 0, false
	}
	value := portfoliomodel.AccountNAVKRW(account, "global", midRate)
	return value, !math.IsNaN(value) && !math.IsInf(value, 0)
}

func setPortfolioRetryAfter(c *fiber.Ctx, next time.Time, now time.Time) {
	if next.IsZero() || !next.After(now) {
		return
	}
	seconds := int(math.Ceil(next.Sub(now).Seconds()))
	c.Set(fiber.HeaderRetryAfter, strconv.Itoa(seconds))
}

func startFastPortfolioRefresh(deps *Deps) {
	if deps == nil {
		return
	}
	go func() {
		ctx, cancel := context.WithTimeout(context.Background(), 25*time.Second)
		defer cancel()
		bundle, release, err := acquirePortfolioGeneration(ctx, deps)
		if err != nil || bundle.Refresh == nil {
			return
		}
		defer release()
		_, _ = bundle.Refresh.RefreshPinned(ctx, portfoliomodel.RefreshFastBalance, portfoliomodel.Request{UserID: "portfolio-page"})
	}()
}

func portfolioPageResponse(c *fiber.Ctx, deps *Deps, refresh bool) error {
	c.Set(fiber.HeaderCacheControl, "no-store")
	bundle, release, err := acquirePortfolioGeneration(c.UserContext(), deps)
	if err != nil || bundle.Refresh == nil || bundle.Snapshots == nil {
		return errJSON(c, fiber.StatusServiceUnavailable, "portfolio generation is unavailable")
	}
	defer release()
	now := time.Now().UTC()
	var cache portfoliomodel.OverviewCache
	var found bool
	var refreshErr error
	if refresh {
		ctx, cancel := context.WithTimeout(c.UserContext(), 25*time.Second)
		cache, refreshErr = bundle.Refresh.RefreshPinned(ctx, portfoliomodel.RefreshFastBalance, portfoliomodel.Request{UserID: "portfolio-page"})
		cancel()
		found = cache.SchemaVersion == portfoliomodel.SchemaVersion
	}
	if !found {
		cache, found = bundle.Refresh.Latest()
	}
	if found {
		setPortfolioRetryAfter(c, cache.NextRefreshAt, now)
	}
	return c.Status(http.StatusOK).JSON(successEnvelope("PORTFOLIO-PAGE", portfolioPageFromCache(bundle.Snapshots, cache, found, refreshErr, now)))
}

func portfolioDecimalPointer(v float64, positive bool) *string {
	r, ok := portfoliomodel.DecimalFromFloat(v)
	if !ok || r.Sign() < 0 || (positive && r.Sign() == 0) {
		return nil
	}
	s := portfoliomodel.ExactDecimal(r)
	return &s
}

func finitePortfolioPointer(v float64) *float64 {
	if math.IsNaN(v) || math.IsInf(v, 0) {
		return nil
	}
	return &v
}
