package handlers

// N4 pricing HTTP boundary.
//
// Settings reads and quote-aware projections consume only the last successful
// portfolio cache and local pricing files; they never start a broker refresh.
// Mutations reuse the fixed operator bearer plus one-shot challenge with the
// canonical pricing:<account_ref>:<row> RequestID scope. Account numbers,
// X-User-Id ownership, client-asserted verification, and Overview refresh after
// a save were rejected.
// U8/U12 use one batch/holding generation and native Rat totals. Account-local
// responses cannot be spliced into a weighted all-account summary.

import (
	"bytes"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"math/big"
	"net/http"
	"sort"
	"strconv"
	"strings"
	"time"

	"github.com/gofiber/fiber/v2"
	portfoliomodel "github.com/koreainvestment/open-trading-api/api-gateway-go/portfolio"
	pricingmodel "github.com/koreainvestment/open-trading-api/api-gateway-go/pricing"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/ussession"
)

type pricingAccountDTO struct {
	Broker      string `json:"broker"`
	BrokerLabel string `json:"broker_label"`
	AccountRef  string `json:"account_ref"`
}

type pricingSettingsRowDTO struct {
	RowID            string                     `json:"row_id"`
	OwnerArray       string                     `json:"owner_array"`
	ComponentID      string                     `json:"component_id"`
	Broker           string                     `json:"broker,omitempty"`
	Market           string                     `json:"market,omitempty"`
	ListingBoard     string                     `json:"listing_board,omitempty"`
	ExecutionVenue   string                     `json:"execution_venue,omitempty"`
	InstrumentType   string                     `json:"instrument_type,omitempty"`
	AccountType      string                     `json:"account_type,omitempty"`
	Side             string                     `json:"side,omitempty"`
	CurrencyPair     string                     `json:"currency_pair,omitempty"`
	Default          pricingmodel.ChargeFields  `json:"default"`
	Current          *pricingmodel.ChargeFields `json:"current"`
	Editable         bool                       `json:"editable"`
	EvidenceBadge    string                     `json:"evidence_badge"`
	CalculationBadge string                     `json:"calculation_badge"`
}

type pricingSettingsDTO struct {
	SchemaVersion   int                          `json:"schema_version"`
	Accounts        []pricingAccountDTO          `json:"accounts"`
	Selected        string                       `json:"selected_account_ref,omitempty"`
	PricingProfile  *pricingmodel.PricingProfile `json:"pricing_profile,omitempty"`
	RuntimePolicy   pricingmodel.RuntimePolicy   `json:"runtime_policy"`
	PricingRevision string                       `json:"pricing_revision"`
	WritesLocked    bool                         `json:"writes_locked"`
	Warnings        []string                     `json:"warnings"`
	Rows            []pricingSettingsRowDTO      `json:"rows"`
}

type projectionPriceRequest struct {
	Market             string  `json:"market"`
	Symbol             string  `json:"symbol"`
	Price              string  `json:"price"`
	QuotedAt           *string `json:"quoted_at"`
	PriceDate          string  `json:"price_date,omitempty"`
	Source             string  `json:"source,omitempty"`
	ObservedAt         *string `json:"observed_at,omitempty"`
	Axis               string  `json:"axis,omitempty"`
	DayChangeDirection string  `json:"day_change_direction,omitempty"`
}

type projectionAccountRequest struct {
	AccountRef string                   `json:"account_ref"`
	Prices     []projectionPriceRequest `json:"prices"`
}

type projectionAxisStateRequest struct {
	Market      string `json:"market"`
	Axis        string `json:"axis"`
	State       string `json:"state"`
	TradingDate string `json:"trading_date,omitempty"`
}

type projectionRequest struct {
	Accounts            []projectionAccountRequest   `json:"accounts,omitempty"`
	AxisStates          []projectionAxisStateRequest `json:"axis_states,omitempty"`
	HoldingGeneration   string                       `json:"holding_generation,omitempty"`
	AccountRef          string                       `json:"account_ref"`
	VenueAxis           string                       `json:"venue_axis"`
	Prices              []projectionPriceRequest     `json:"prices"`
	PricingRevisionSeen string                       `json:"pricing_revision_seen,omitempty"`
	ValuationBasis      string                       `json:"valuation_basis,omitempty"`
}

type projectionHoldingDTO struct {
	LiquidationCost             portfoliomodel.DecimalMetric `json:"liquidation_cost"`
	AccountRef                  string                       `json:"account_ref"`
	Broker                      string                       `json:"broker"`
	Native                      portfoliomodel.NativeHolding `json:"native"`
	AppliedVenue                string                       `json:"applied_venue"`
	MissingVenue                string                       `json:"missing_venue"`
	AssumptionKind              string                       `json:"assumption_kind"`
	MissingVenueReason          string                       `json:"missing_venue_reason"`
	exactCost                   *big.Rat
	Market                      string                         `json:"market"`
	Symbol                      string                         `json:"symbol"`
	ProjectionPrice             *string                        `json:"projection_price"`
	Currency                    string                         `json:"currency"`
	ProjectedAfterCostReturnPct *string                        `json:"projected_after_cost_return_pct"`
	Status                      string                         `json:"status"`
	Reason                      string                         `json:"reason,omitempty"`
	ConservativeAssumption      bool                           `json:"conservative_venue_assumption"`
	Components                  []pricingmodel.ComponentResult `json:"components"`
	QuotedAt                    *string                        `json:"quoted_at"`
	PriceDate                   string                         `json:"price_date"`
	Source                      string                         `json:"source"`
	ObservedAt                  *string                        `json:"observed_at"`
	Axis                        string                         `json:"axis"`
	AxisState                   string                         `json:"axis_state,omitempty"`
	PrevClose                   *string                        `json:"prev_close,omitempty"`
	DayChangeDirection          string                         `json:"day_change_direction"`
}

type projectionAccountValuation struct {
	AccountRef   string                       `json:"account_ref"`
	Broker       string                       `json:"broker"`
	NativeTotals []portfoliomodel.NativeTotal `json:"native_currency_totals"`
}
type projectionResponse struct {
	AccountValuations     []projectionAccountValuation `json:"account_valuations"`
	VenueAxis             string                       `json:"venue_axis"`
	SchemaVersion         int                          `json:"schema_version"`
	HoldingGeneration     string                       `json:"holding_generation"`
	ValuationGeneration   string                       `json:"valuation_generation"`
	NativeTotals          []portfoliomodel.NativeTotal `json:"native_currency_totals"`
	CalculatedAt          string                       `json:"calculated_at"`
	ProjectionAsOf        *string                      `json:"projection_as_of"`
	PricingRevision       string                       `json:"pricing_revision"`
	ValuationBasis        string                       `json:"valuation_basis"`
	NextRevaluationAt     *string                      `json:"next_revaluation_at"`
	NextRevaluationState  string                       `json:"next_revaluation_state,omitempty"`
	NextRevaluationReason string                       `json:"next_revaluation_reason,omitempty"`
	RecalcIdentity        string                       `json:"recalc_identity"`
	Projections           []projectionHoldingDTO       `json:"projections"`
}

type pricingMutationBody struct {
	IdempotencyKey string                       `json:"idempotency_key"`
	ChallengeID    string                       `json:"challenge_id"`
	Patch          map[string]string            `json:"patch,omitempty"`
	PricingProfile *pricingmodel.PricingProfile `json:"pricing_profile,omitempty"`
}

func registerPricingPublic(group fiber.Router, deps *Deps) {
	group.Get("/pricing/settings", func(c *fiber.Ctx) error { return getPricingSettings(c, deps) })
	group.Post("/projection", func(c *fiber.Ctx) error { return projectPortfolioCosts(c, deps) })
}

func registerPricingMutations(group fiber.Router, deps *Deps) {
	group.Patch("/pricing/settings/:account_ref/rows/:row_id", func(c *fiber.Ctx) error {
		return mutatePricingSettings(c, deps, c.Params("row_id"), "patch")
	})
	group.Delete("/pricing/settings/:account_ref/rows/:row_id", func(c *fiber.Ctx) error {
		return mutatePricingSettings(c, deps, c.Params("row_id"), "restore_row")
	})
	group.Delete("/pricing/settings/:account_ref/overrides", func(c *fiber.Ctx) error {
		return mutatePricingSettings(c, deps, "__all__", "restore_all")
	})
	group.Patch("/pricing/settings/:account_ref/profile", func(c *fiber.Ctx) error {
		return mutatePricingSettings(c, deps, "__profile__", "profile")
	})
}

func getPricingSettings(c *fiber.Ctx, deps *Deps) error {
	c.Set(fiber.HeaderCacheControl, "no-store")
	bundle, release, acquireErr := acquirePortfolioGeneration(c.UserContext(), deps)
	if acquireErr != nil || bundle.PricingContract == nil || bundle.PricingSettings == nil || bundle.Refresh == nil {
		return errJSON(c, fiber.StatusServiceUnavailable, "pricing settings runtime unavailable")
	}
	defer release()
	cache, found := bundle.Refresh.Latest()
	accounts := []pricingAccountDTO{}
	if found {
		accounts = pricingAccounts(cache.Overview)
		bundle.PricingSettings.SetKnownAccountsPinned(knownAccountsFromRefresh(bundle.Refresh))
	}
	selected := strings.TrimSpace(c.Query("account_ref"))
	if selected == "" && len(accounts) == 1 {
		selected = accounts[0].AccountRef
	}
	if selected != "" && !pricingAccountInList(accounts, selected) {
		return errJSON(c, fiber.StatusNotFound, "pricing account is not present in the latest successful overview")
	}
	contract := bundle.PricingContract
	var selectedPortfolioAccount *portfoliomodel.Account
	if found && selected != "" {
		if account, ok := portfolioAccountByRef(cache.Overview, selected); ok {
			selectedPortfolioAccount = &account
		}
	}
	warnings := []string{}
	var profile *pricingmodel.PricingProfile
	if selected != "" {
		resolved, overlayWarnings, err := bundle.PricingSettings.ResolvedContract(selected)
		if err != nil {
			return errJSON(c, fiber.StatusInternalServerError, "pricing settings are unavailable")
		}
		contract = resolved
		warnings = append(warnings, overlayWarnings...)
		overlay, _, err := bundle.PricingSettings.Read(selected)
		if err == nil {
			profile = overlay.PricingProfile
		}
	}
	revision := bundle.PricingContract.Revision()
	if selected != "" {
		var err error
		revision, err = bundle.PricingSettings.Revision(selected)
		if err != nil {
			return errJSON(c, fiber.StatusInternalServerError, "pricing revision is unavailable")
		}
	}
	result := pricingSettingsDTO{
		SchemaVersion: pricingmodel.SchemaVersion, Accounts: accounts, Selected: selected,
		PricingProfile: profile, RuntimePolicy: bundle.PricingContract.RuntimePolicy,
		PricingRevision: revision, WritesLocked: bundle.PricingSettings.WritesLocked(),
		Warnings: warnings, Rows: pricingSettingsRows(bundle.PricingContract, contract, selectedPortfolioAccount),
	}
	return c.JSON(successEnvelope("PRICING-SETTINGS", result))
}

func pricingAccounts(overview portfoliomodel.Overview) []pricingAccountDTO {
	accounts := make([]pricingAccountDTO, 0, len(overview.Accounts))
	for _, account := range overview.Accounts {
		accounts = append(accounts, pricingAccountDTO{Broker: account.Broker, BrokerLabel: account.BrokerLabel, AccountRef: account.AccountRef})
	}
	sort.Slice(accounts, func(i, j int) bool {
		if accounts[i].Broker == accounts[j].Broker {
			return accounts[i].AccountRef < accounts[j].AccountRef
		}
		return accounts[i].Broker < accounts[j].Broker
	})
	return accounts
}

func pricingSettingsRows(defaults, resolved *pricingmodel.Contract, selectedAccount *portfoliomodel.Account) []pricingSettingsRowDTO {
	rows := []pricingSettingsRowDTO{}
	selectedBroker := ""
	if selectedAccount != nil {
		selectedBroker = selectedAccount.Broker
	}
	resolvedBroker := make(map[string]pricingmodel.BrokerPricingRow, len(resolved.BrokerPricing))
	for _, row := range resolved.BrokerPricing {
		resolvedBroker[row.RowID] = row
	}
	resolvedFX := make(map[string]pricingmodel.FXPricingRow, len(resolved.FXPricing))
	for _, row := range resolved.FXPricing {
		resolvedFX[row.RowID] = row
	}
	for _, row := range defaults.MarketCharges {
		current := row.ChargeFields
		var currentValue *pricingmodel.ChargeFields
		if current.ResolverEligible && current.Resolution != "unverified" {
			currentValue = &current
		}
		rows = append(rows, pricingSettingsRowDTO{
			RowID: row.RowID, OwnerArray: "market_charges", ComponentID: row.ComponentID, Market: row.Market,
			ListingBoard: row.ListingBoard, InstrumentType: row.InstrumentType, Side: row.Side,
			Default: row.ChargeFields, Current: currentValue, Editable: false,
			EvidenceBadge: pricingEvidenceBadge(row.EvidenceKind), CalculationBadge: pricingCalculationBadge(current),
		})
	}
	for _, row := range defaults.BrokerPricing {
		currentRow := resolvedBroker[row.RowID]
		current := currentRow.ChargeFields
		if selectedAccount != nil && row.Broker == selectedAccount.Broker {
			current = observedSettingsCharge(current, row.Market, selectedAccount.BrokerCommissionRates)
		}
		var currentValue *pricingmodel.ChargeFields
		if current.ResolverEligible && current.Resolution != "unverified" {
			currentValue = &current
		}
		rows = append(rows, pricingSettingsRowDTO{
			RowID: row.RowID, OwnerArray: "broker_pricing", ComponentID: row.ComponentID, Broker: row.Broker,
			Market: row.Market, ExecutionVenue: row.ExecutionVenue, InstrumentType: row.InstrumentType,
			AccountType: row.AccountType, Side: row.Side, Default: row.ChargeFields, Current: currentValue,
			Editable:      selectedBroker != "" && row.Broker == selectedBroker,
			EvidenceBadge: pricingEvidenceBadge(row.EvidenceKind), CalculationBadge: pricingCalculationBadge(current),
		})
	}
	for _, row := range defaults.FXPricing {
		currentRow := resolvedFX[row.RowID]
		current := currentRow.ChargeFields
		var currentValue *pricingmodel.ChargeFields
		if current.ResolverEligible && current.Resolution != "unverified" {
			currentValue = &current
		}
		rows = append(rows, pricingSettingsRowDTO{
			RowID: row.RowID, OwnerArray: "fx_pricing", ComponentID: row.ComponentID, Broker: row.Broker,
			CurrencyPair: row.CurrencyPair, Default: row.ChargeFields, Current: currentValue,
			Editable:      selectedBroker != "" && row.Broker == selectedBroker,
			EvidenceBadge: pricingEvidenceBadge(row.EvidenceKind), CalculationBadge: pricingCalculationBadge(current),
		})
	}
	sort.Slice(rows, func(i, j int) bool { return rows[i].RowID < rows[j].RowID })
	return rows
}

func pricingEvidenceBadge(kind string) string {
	switch kind {
	case "official":
		return "공식"
	case "corroborated":
		return "교차확인"
	case "user_provided":
		return "사용자제공"
	default:
		return "2차출처"
	}
}

func pricingCalculationBadge(fields pricingmodel.ChargeFields) string {
	if fields.Resolution == "observed" && fields.ResolverEligible {
		return "계좌 실측 · 계산 사용"
	}
	if fields.Resolution == "unverified" || !fields.ResolverEligible {
		return "미검증 · 계산 미사용"
	}
	return "계산 사용"
}

func observedSettingsCharge(fields pricingmodel.ChargeFields, market string, rates []portfoliomodel.BrokerCommissionRate) pricingmodel.ChargeFields {
	for _, rate := range rates {
		if !strings.EqualFold(rate.Market, market) {
			continue
		}
		if fields.Rules != nil {
			fields.Rules = append([]pricingmodel.ConditionalRule(nil), fields.Rules...)
			for index := range fields.Rules {
				if fields.Rules[index].Otherwise && fields.Rules[index].Charge.NotionalRate != nil {
					value := rate.Rate
					fields.Rules[index].Charge.NotionalRate = &value
				}
			}
		} else {
			value := rate.Rate
			fields.NotionalRate = &value
			fields.PerShare = nil
			fields.Fixed = nil
		}
		if rate.EffectiveFrom != nil {
			fields.EffectiveFrom = *rate.EffectiveFrom
		}
		fields.EffectiveTo = rate.EffectiveTo
		fields.Resolution = "observed"
		fields.ResolverEligible = true
		return fields
	}
	return fields
}

// U8/U12: one cache snapshot and one client price vector own rows and totals.
// The optional batch shares the existing endpoint; the old single-account reader
// remains supported. No broker refresh, rounded-cost reverse calculation or
// client-selected currency participates in the aggregate.
func projectPortfolioCosts(c *fiber.Ctx, deps *Deps) error {
	return projectPortfolioCostsAt(c, deps, time.Now().UTC())
}
func projectPortfolioCostsAt(c *fiber.Ctx, deps *Deps, calculatedAt time.Time) error {
	c.Set(fiber.HeaderCacheControl, "no-store")
	bundle, release, acquireErr := acquirePortfolioGeneration(c.UserContext(), deps)
	if acquireErr != nil || bundle.Refresh == nil || bundle.PricingSettings == nil {
		return errJSON(c, 503, "portfolio generation is unavailable")
	}
	defer release()
	var request projectionRequest
	if e := decodeStrictJSON(c.Body(), &request); e != nil {
		return errJSON(c, 400, "projection request is invalid")
	}
	venue, ok := normalizeProjectionVenue(request.VenueAxis)
	if !ok {
		return errJSON(c, 422, "invalid venue_axis")
	}
	basis := strings.ToLower(strings.TrimSpace(request.ValuationBasis))
	if basis == "" {
		basis = "strict"
	}
	if basis != "strict" && basis != "display" {
		return errJSON(c, 422, "invalid valuation_basis")
	}
	axisStates := map[string]projectionAxisStateRequest{}
	if basis == "display" {
		var axisErr error
		axisStates, axisErr = normalizeProjectionAxisStates(request.AxisStates, venue)
		if axisErr != nil {
			return errJSON(c, 422, axisErr.Error())
		}
	}
	cache, found := bundle.Refresh.Latest()
	if !found {
		return errJSON(c, 503, "latest portfolio overview is unavailable")
	}
	requests := request.Accounts
	batch := requests != nil
	if batch {
		if request.AccountRef != "" || len(request.Prices) > 0 || request.HoldingGeneration == "" {
			return errJSON(c, 400, "ambiguous projection scope")
		}
		if request.HoldingGeneration != portfolioOverviewGeneration(cache.Overview) {
			return errJSON(c, 409, "holding generation changed")
		}
		if len(requests) != len(cache.Overview.Accounts) {
			return errJSON(c, 422, "projection account set is incomplete")
		}
	} else {
		requests = []projectionAccountRequest{{request.AccountRef, request.Prices}}
	}
	bundle.PricingSettings.SetKnownAccountsPinned(knownAccountsFromRefresh(bundle.Refresh))
	result := projectionResponse{SchemaVersion: 2, AccountValuations: []projectionAccountValuation{}, VenueAxis: venue, ValuationBasis: basis, CalculatedAt: calculatedAt.Format(time.RFC3339Nano), Projections: []projectionHoldingDTO{}, HoldingGeneration: portfolioOverviewGeneration(cache.Overview)}
	selected := []portfoliomodel.Account{}
	revisions := map[string]string{}
	seen := map[string]bool{}
	var nextRevaluation time.Time
	calendarUnknownReason := ""
	considerRevaluation := func(candidate *time.Time) {
		if candidate != nil && candidate.After(calculatedAt) && (nextRevaluation.IsZero() || candidate.Before(nextRevaluation)) {
			nextRevaluation = candidate.UTC()
		}
	}
	for _, req := range requests {
		if !pricingmodel.ValidAccountRef(req.AccountRef) || seen[req.AccountRef] {
			return errJSON(c, 400, "invalid or duplicate account_ref")
		}
		seen[req.AccountRef] = true
		account, found := portfolioAccountByRef(cache.Overview, req.AccountRef)
		if !found {
			return errJSON(c, 404, "portfolio account is unavailable")
		}
		if venue == "NXT" {
			for _, h := range account.Holdings {
				if h.Market == "kr" && (h.InstrumentType == "ETF" || h.InstrumentType == "ETN") {
					return errJSON(c, 422, "ETF/ETN cannot use NXT")
				}
			}
		}
		prices := map[string]validatedProjectionPrice{}
		oldest := time.Time{}
		var e error
		if basis == "display" {
			if len(req.Prices) != 0 {
				return errJSON(c, 422, "display projection prices are server-owned")
			}
		} else {
			prices, oldest, e = validateProjectionPrices(req.Prices, account, basis, venue)
			if e != nil {
				return errJSON(c, 422, e.Error())
			}
		}
		revision, e := bundle.PricingSettings.Revision(req.AccountRef)
		if e != nil {
			return errJSON(c, 500, "pricing revision is unavailable")
		}
		contract, _, e := bundle.PricingSettings.ResolvedContract(req.AccountRef)
		if e != nil {
			return errJSON(c, 500, "pricing settings are unavailable")
		}
		accountType := "any"
		if overlay, _, e := bundle.PricingSettings.Read(req.AccountRef); e == nil && overlay.PricingProfile != nil {
			accountType = overlay.PricingProfile.AccountType
		}
		revisions[req.AccountRef] = revision
		previousAsOf := time.Time{}
		if result.ProjectionAsOf != nil {
			previousAsOf, _ = time.Parse(time.RFC3339Nano, *result.ProjectionAsOf)
		}
		if !oldest.IsZero() && (previousAsOf.IsZero() || oldest.Before(previousAsOf)) {
			v := oldest.UTC().Format(time.RFC3339Nano)
			result.ProjectionAsOf = &v
		}
		for _, h := range account.Holdings {
			row := projectionHoldingDTO{LiquidationCost: portfoliomodel.AmountMetric(nil, "unavailable", "liquidation_cost", calculatedAt), Broker: account.Broker, AccountRef: account.AccountRef, Market: h.Market, Symbol: h.Symbol, Currency: h.Currency, Status: "unavailable", Components: []pricingmodel.ComponentResult{}, Native: portfoliomodel.NativeHoldingValue(h, nil, calculatedAt, "projection_price_vector"), Source: "unavailable", Axis: projectionPriceAxis(h.Market, venue, ""), DayChangeDirection: "unknown"}
			price, present := prices[projectionHoldingKey(h.Market, h.Symbol)]
			if basis == "display" {
				axis, axisPresent := projectionAxisForHolding(axisStates, h, venue)
				row.Axis = axis.Axis
				if !axisPresent {
					row.AxisState = "unknown"
					row.Reason = "axis_state_missing"
					calendarUnknownReason = "axis_state_missing"
					result.Projections = append(result.Projections, row)
					continue
				}
				if transition, reason := nextProjectionAxisTransition(projectionCalendarReader(deps), h.Market, axis.Axis, calculatedAt); reason != "" {
					calendarUnknownReason = reason
				} else {
					considerRevaluation(transition)
				}
				var sourceReason string
				price, row.AxisState, sourceReason = projectionDisplayPrice(c.UserContext(), deps, account, h, venue, axis, calculatedAt)
				if sourceReason != "" {
					row.Reason = sourceReason
					result.Projections = append(result.Projections, row)
					continue
				}
				present = true
			}
			if !present {
				row.Reason = "price_missing"
				result.Projections = append(result.Projections, row)
				continue
			}
			row.QuotedAt = formatOptionalProjectionTime(price.QuotedAt)
			row.PriceDate = price.PriceDate
			row.Source = price.Source
			row.ObservedAt = formatOptionalProjectionTime(price.ObservedAt)
			row.Axis = price.Axis
			if basis == "display" {
				row.PrevClose, row.DayChangeDirection = projectionPreviousClose(deps, h, price.Axis, price)
			} else {
				row.DayChangeDirection = "unknown"
			}
			row.ProjectionPrice = &price.Price
			if !price.TimeKnown {
				row.Reason = "price_time_unknown"
				result.Projections = append(result.Projections, row)
				continue
			}
			age := calculatedAt.Sub(price.QuotedAt)
			if basis == "strict" && (age > time.Duration(contract.RuntimePolicy.QuoteStaleSeconds)*time.Second || age < -time.Duration(contract.RuntimePolicy.QuoteFutureSkewSeconds)*time.Second) {
				row.Reason = "quote_stale"
				result.Projections = append(result.Projections, row)
				continue
			}
			if basis == "display" && priceFutureOfMarketDate(price, h.Market, calculatedAt) {
				row.Reason = "quote_future"
				result.Projections = append(result.Projections, row)
				continue
			}
			if !price.QuotedAt.IsZero() {
				previousAsOf := time.Time{}
				if result.ProjectionAsOf != nil {
					previousAsOf, _ = time.Parse(time.RFC3339Nano, *result.ProjectionAsOf)
				}
				if previousAsOf.IsZero() || price.QuotedAt.Before(previousAsOf) {
					value := price.QuotedAt.UTC().Format(time.RFC3339Nano)
					result.ProjectionAsOf = &value
				}
			}
			decimal, _ := new(big.Rat).SetString(price.Price)
			row.Native = portfoliomodel.NativeHoldingValue(h, decimal, price.QuotedAt, "projection_price_vector")
			if h.InstrumentType == "" || (h.Market == "kr" && h.ListingBoard == "") {
				row.Reason = "instrument_unclassified"
				result.Projections = append(result.Projections, row)
				continue
			}
			purchase, valid := portfoliomodel.CanonicalPurchase(h)
			if !valid {
				row.Reason = "purchase_unavailable"
				result.Projections = append(result.Projections, row)
				continue
			}
			resolveInput := pricingmodel.ResolveInput{Broker: account.Broker, Market: strings.ToUpper(h.Market), ListingBoard: h.ListingBoard, InstrumentType: h.InstrumentType, AccountType: accountType, VenueAxis: venue, Side: "sell", Currency: h.Currency, Price: price.Price, Quantity: strconv.FormatFloat(h.Quantity, 'f', -1, 64), PurchaseAmount: portfoliomodel.ExactDecimal(purchase), CalculatedAt: calculatedAt, ProjectionAsOf: price.QuotedAt, PriceDateBasis: price.DateBasis, ValuationBasis: basis, Observed: observedHoldingCost(h), ObservedCommission: observedAccountCommission(account, h.Market)}
			resolved, e := contract.Resolve(resolveInput)
			if e != nil {
				row.Reason = "calculation_unavailable"
				result.Projections = append(result.Projections, row)
				continue
			}
			considerRevaluation(contract.NextRevaluationAt(resolveInput))
			row.Status = resolved.Status
			row.Reason = resolved.Reason
			row.ProjectedAfterCostReturnPct = resolved.ProjectedAfterCostReturnPct
			row.Components = resolved.Components
			row.ConservativeAssumption = resolved.ConservativeVenueAssumption
			row.AppliedVenue = resolved.AppliedVenue
			row.MissingVenue = resolved.MissingVenue
			row.AssumptionKind = resolved.AssumptionKind
			row.MissingVenueReason = resolved.MissingVenueReason
			_, _, row.exactCost, _ = resolved.ExactAmounts()
			if row.exactCost != nil {
				row.LiquidationCost = portfoliomodel.AmountMetric(row.exactCost, "available", "liquidation_cost", price.QuotedAt)
			}
			result.Projections = append(result.Projections, row)
		}
		selected = append(selected, account)
		result.AccountValuations = append(result.AccountValuations, projectionAccountValuation{account.AccountRef, account.Broker, projectionNativeTotals([]portfoliomodel.Account{account}, false, result.Projections, calculatedAt)})
	}
	result.PricingRevision = hashProjectionBinding(revisions)
	if !batch && len(requests) == 1 {
		result.PricingRevision = revisions[requests[0].AccountRef]
	}
	result.ValuationGeneration = hashProjectionBinding(struct {
		Holding, Revision, Venue, Basis string
		Accounts                        []portfoliomodel.Account
		Requests                        []projectionAccountRequest
	}{result.HoldingGeneration, result.PricingRevision, venue, basis, selected, requests})
	result.RecalcIdentity = hashProjectionBinding(struct {
		Schema                                                               int
		HoldingGeneration, ValuationGeneration, PricingRevision, Axis, Basis string
		Rows                                                                 []projectionHoldingDTO
	}{result.SchemaVersion, result.HoldingGeneration, result.ValuationGeneration, result.PricingRevision, venue, basis, result.Projections})
	if basis == "display" && calendarUnknownReason != "" {
		result.NextRevaluationState = "unknown"
		result.NextRevaluationReason = calendarUnknownReason
		result.NextRevaluationAt = nil
	} else if !nextRevaluation.IsZero() {
		formatted := nextRevaluation.UTC().Format(time.RFC3339Nano)
		result.NextRevaluationAt = &formatted
		if basis == "display" {
			result.NextRevaluationState = "scheduled"
		}
	}
	result.NativeTotals = projectionNativeTotals(selected, batch && len(cache.Overview.Errors) > 0, result.Projections, calculatedAt)
	latest, ok := bundle.Refresh.Latest()
	if !ok || portfolioOverviewGeneration(latest.Overview) != result.HoldingGeneration {
		return errJSON(c, 409, "holding generation changed")
	}
	for ref, revision := range revisions {
		v, e := bundle.PricingSettings.Revision(ref)
		if e != nil || v != revision {
			return errJSON(c, 409, "pricing revision changed")
		}
	}
	return c.Status(http.StatusOK).JSON(successEnvelope("PORTFOLIO-PROJECTION", result))
}
func hashProjectionBinding(v any) string {
	b, _ := json.Marshal(v)
	h := sha256.Sum256(b)
	return hex.EncodeToString(h[:])
}
func portfolioOverviewGeneration(overview portfoliomodel.Overview) string {
	// Include all canonical account inputs, source coverage and errors, not only a
	// clock. Prices and cash in the overview can change without quantity changing.
	return hashProjectionBinding(overview)
}
func projectionNativeTotals(accounts []portfoliomodel.Account, unknown bool, rows []projectionHoldingDTO, at time.Time) []portfoliomodel.NativeTotal {
	totals := portfoliomodel.NativeTotals(accounts, unknown, at)
	// Price availability is independent of purchase/average availability. Derive
	// source/quantity coverage without using an old balance price as a live gate.
	coverageAccounts := append([]portfoliomodel.Account(nil), accounts...)
	for i := range coverageAccounts {
		coverageAccounts[i].Holdings = append([]portfoliomodel.Holding(nil), coverageAccounts[i].Holdings...)
		for j := range coverageAccounts[i].Holdings {
			coverageAccounts[i].Holdings[j].CurrentPrice = 1
		}
	}
	coverage := portfoliomodel.NativeTotals(coverageAccounts, unknown, at)
	byRow := map[string]projectionHoldingDTO{}
	for _, r := range rows {
		byRow[r.AccountRef+"\x00"+projectionHoldingKey(r.Market, r.Symbol)] = r
	}
	for i := range totals {
		total := &totals[i]
		value, cost := new(big.Rat), new(big.Rat)
		vs, cs := "available", "available"
		if unknown || coverage[i].EvaluationAmount.Status != "available" {
			vs, cs = "partial", "partial"
		}
		for _, a := range accounts {
			for _, h := range a.Holdings {
				if h.Currency != total.Currency {
					continue
				}
				if h.Quantity == 0 {
					continue
				}
				r, ok := byRow[a.AccountRef+"\x00"+projectionHoldingKey(h.Market, h.Symbol)]
				if !ok || r.Native.EvaluationAmount.Amount == nil {
					vs = "partial"
				} else if v, ok := new(big.Rat).SetString(*r.Native.EvaluationAmount.Amount); ok {
					value.Add(value, v)
				} else {
					vs = "partial"
				}
				if !ok || r.exactCost == nil {
					cs = "partial"
				} else {
					cost.Add(cost, r.exactCost)
				}
			}
		}
		total.EvaluationAmount = portfoliomodel.AmountMetric(value, vs, "projection_price_vector", at)
		var purchase *big.Rat
		if total.PurchaseAmount.Amount != nil {
			purchase, _ = new(big.Rat).SetString(*total.PurchaseAmount.Amount)
		}
		gs := vs
		if purchase == nil {
			gs = "partial"
			purchase = new(big.Rat)
		}
		gross := new(big.Rat).Sub(value, purchase)
		total.GrossProfitLoss = portfoliomodel.AmountMetric(gross, gs, "quantity_average;projection_price_vector", at)
		total.GrossReturnPct = portfoliomodel.ReturnMetric(gross, purchase, gs, "quantity_average;projection_price_vector", at)
		if gs != "available" {
			cs = "partial"
		}
		total.ProjectedLiquidationCost = portfoliomodel.AmountMetric(cost, cs, "liquidation_cost", at)
		total.ProjectedAfterCostReturnPct = portfoliomodel.ReturnMetric(new(big.Rat).Sub(gross, cost), purchase, cs, "quantity_average;projection_price_vector;liquidation_cost", at)
	}
	return totals
}

func observedAccountCommission(account portfoliomodel.Account, market string) *pricingmodel.ObservedCommissionRate {
	for _, rate := range account.BrokerCommissionRates {
		if strings.EqualFold(rate.Market, market) {
			return &pricingmodel.ObservedCommissionRate{
				Market: rate.Market, Rate: rate.Rate, EffectiveFrom: rate.EffectiveFrom,
				EffectiveTo: rate.EffectiveTo, ObservedAt: rate.ObservedAt,
			}
		}
	}
	return nil
}

type validatedProjectionPrice struct {
	Price              string
	QuotedAt           time.Time
	DateBasis          time.Time
	PriceDate          string
	Source             string
	ObservedAt         time.Time
	Axis               string
	DayChangeDirection string
	TimeKnown          bool
}

func validateProjectionPrices(rows []projectionPriceRequest, account portfoliomodel.Account, basis, venue string) (map[string]validatedProjectionPrice, time.Time, error) {
	holdings := make(map[string]struct{}, len(account.Holdings))
	for _, holding := range account.Holdings {
		holdings[projectionHoldingKey(holding.Market, holding.Symbol)] = struct{}{}
	}
	out := make(map[string]validatedProjectionPrice, len(rows))
	var oldest time.Time
	for _, row := range rows {
		key := projectionHoldingKey(row.Market, row.Symbol)
		if _, duplicate := out[key]; duplicate {
			return nil, time.Time{}, fmt.Errorf("duplicate projection price")
		}
		if _, held := holdings[key]; !held {
			return nil, time.Time{}, fmt.Errorf("projection symbol is outside account holdings")
		}
		if !validPositiveDecimalString(row.Price) {
			return nil, time.Time{}, fmt.Errorf("projection price must be a positive decimal string")
		}
		value := validatedProjectionPrice{Price: row.Price, Source: strings.TrimSpace(row.Source), PriceDate: strings.TrimSpace(row.PriceDate), Axis: projectionPriceAxis(row.Market, venue, row.Axis), DayChangeDirection: normalizeDayChangeDirection(row.DayChangeDirection)}
		if row.QuotedAt != nil {
			quotedAt, err := time.Parse(time.RFC3339Nano, *row.QuotedAt)
			if err != nil {
				return nil, time.Time{}, fmt.Errorf("quoted_at must be RFC3339 or null")
			}
			value.QuotedAt = quotedAt.UTC()
			value.TimeKnown = true
			if oldest.IsZero() || quotedAt.Before(oldest) {
				oldest = quotedAt
			}
		}
		if row.ObservedAt != nil {
			observedAt, err := time.Parse(time.RFC3339Nano, *row.ObservedAt)
			if err != nil {
				return nil, time.Time{}, fmt.Errorf("observed_at must be RFC3339 or null")
			}
			value.ObservedAt = observedAt.UTC()
		}
		if basis == "strict" {
			if !value.TimeKnown {
				return nil, time.Time{}, fmt.Errorf("quoted_at must be RFC3339")
			}
			value.Source = "strict_quote"
		} else {
			if value.Source != "feed_snapshot" && value.Source != "daily_close" {
				return nil, time.Time{}, fmt.Errorf("display projection source is invalid")
			}
			if value.PriceDate != "" {
				dateBasis, err := projectionPriceDateBasis(row.Market, value.PriceDate)
				if err != nil {
					return nil, time.Time{}, fmt.Errorf("price_date must be a market civil date")
				}
				value.DateBasis = dateBasis
				value.TimeKnown = true
			}
		}
		out[key] = value
	}
	return out, oldest, nil
}

func projectionPriceAxis(market, venue, axis string) string {
	axis = strings.ToLower(strings.TrimSpace(axis))
	if strings.EqualFold(market, "us") {
		switch axis {
		case "daytime", "premarket", "regular", "after":
			return axis
		default:
			return "unknown"
		}
	}
	if axis == "j" || axis == "krx" {
		return "J"
	}
	if axis == "nx" || axis == "nxt" {
		return "NX"
	}
	if axis == "un" || axis == "unified" {
		return "UN"
	}
	return strings.ToUpper(strings.TrimSpace(venue))
}

func normalizeDayChangeDirection(value string) string {
	switch strings.ToLower(strings.TrimSpace(value)) {
	case "up", "down", "flat":
		return strings.ToLower(strings.TrimSpace(value))
	default:
		return "unknown"
	}
}

func projectionPriceDateBasis(market, value string) (time.Time, error) {
	zoneName := "America/New_York"
	if strings.EqualFold(market, "kr") {
		zoneName = "Asia/Seoul"
	}
	zone, err := time.LoadLocation(zoneName)
	if err != nil {
		return time.Time{}, err
	}
	parsed, err := time.ParseInLocation("2006-01-02", value, zone)
	if err != nil || parsed.Format("2006-01-02") != value {
		return time.Time{}, fmt.Errorf("invalid market date")
	}
	return parsed, nil
}

func holdingSnapshotProjectionPrice(holding portfoliomodel.Holding, account portfoliomodel.Account, venue string) validatedProjectionPrice {
	priceDate := ""
	var dateBasis time.Time
	if !account.AsOf.IsZero() {
		parsed, err := projectionPriceDateBasis(holding.Market, account.AsOf.In(marketLocationForProjection(holding.Market)).Format("2006-01-02"))
		if err == nil {
			dateBasis = parsed
			priceDate = dateBasis.Format("2006-01-02")
		}
	}
	return validatedProjectionPrice{
		Price: strconv.FormatFloat(holding.CurrentPrice, 'f', -1, 64), PriceDate: priceDate,
		DateBasis: dateBasis, Source: "holding_snapshot", ObservedAt: account.AsOf.UTC(),
		Axis: projectionPriceAxis(holding.Market, venue, ""), DayChangeDirection: "unknown",
		TimeKnown: !dateBasis.IsZero(),
	}
}

func marketLocationForProjection(market string) *time.Location {
	if strings.EqualFold(market, "kr") {
		return kstZone
	}
	return ussession.Location()
}

func formatOptionalProjectionTime(value time.Time) *string {
	if value.IsZero() {
		return nil
	}
	formatted := value.UTC().Format(time.RFC3339Nano)
	return &formatted
}

func priceFutureOfMarketDate(price validatedProjectionPrice, market string, calculatedAt time.Time) bool {
	if !price.QuotedAt.IsZero() {
		return price.QuotedAt.After(calculatedAt)
	}
	if price.DateBasis.IsZero() {
		return false
	}
	local := calculatedAt.In(marketLocationForProjection(market))
	today := time.Date(local.Year(), local.Month(), local.Day(), 0, 0, 0, 0, local.Location())
	return price.DateBasis.After(today)
}

func validPositiveDecimalString(value string) bool {
	if strings.TrimSpace(value) == "" || strings.ContainsAny(value, "eE") {
		return false
	}
	parsed, ok := new(big.Rat).SetString(strings.TrimSpace(value))
	return ok && parsed.Sign() > 0
}

func observedHoldingCost(holding portfoliomodel.Holding) *pricingmodel.ObservedCost {
	if holding.BrokerProjectedCost == "" || holding.BrokerProjectionMode == "" {
		return nil
	}
	amount := holding.BrokerProjectedCost
	return &pricingmodel.ObservedCost{
		Mode: holding.BrokerProjectionMode, OpaqueAmount: &amount, CalculationUnit: "holding_liquidation",
		Currency: holding.Currency, Price: holding.BrokerProjectionPrice, Quantity: holding.BrokerProjectionQuantity,
		ObservedAt: holding.BrokerProjectionObservedAt,
	}
}

func mutatePricingSettings(c *fiber.Ctx, deps *Deps, target, action string) error {
	bundle, release, acquireErr := acquirePortfolioGeneration(c.UserContext(), deps)
	if acquireErr != nil || bundle.PricingSettings == nil || bundle.Refresh == nil || bundle.Operator == nil {
		return errJSON(c, fiber.StatusServiceUnavailable, "pricing settings runtime unavailable")
	}
	defer release()
	accountRef := strings.TrimSpace(c.Params("account_ref"))
	if !pricingmodel.ValidAccountRef(accountRef) || (target != "__all__" && target != "__profile__" && !pricingmodel.ValidRowID(target)) {
		return operatorError(c, fiber.StatusBadRequest, "invalid_pricing_target", "validation", "pricing target is invalid", false)
	}
	var body pricingMutationBody
	if err := decodeStrictJSON(c.Body(), &body); err != nil {
		return operatorError(c, fiber.StatusBadRequest, "invalid_pricing_update", "validation", "pricing update is invalid", false)
	}
	cache, found := bundle.Refresh.Latest()
	if !found {
		return operatorError(c, fiber.StatusConflict, "pricing_account_unknown", "state", "latest successful overview is required", true)
	}
	bundle.PricingSettings.SetKnownAccountsPinned(knownAccountsFromRefresh(bundle.Refresh))
	account, found := portfolioAccountByRef(cache.Overview, accountRef)
	if !found {
		return operatorError(c, fiber.StatusConflict, "pricing_account_unknown", "state", "account is not present in the latest successful overview", true)
	}
	binding := OperatorBinding{
		OperationClass: "pricing_settings_update", Scope: OperatorScope{RequestID: "pricing:" + accountRef + ":" + target},
		IdempotencyKey: body.IdempotencyKey,
	}
	requestDeps := *deps
	requestDeps.Operator = bundle.Operator
	requestID, replay, authorized := authorizeOperatorOperation(c, &requestDeps, binding, body.ChallengeID)
	if !authorized {
		return nil
	}
	if replay != nil {
		return writeOperatorReplay(c, replay)
	}
	var overlay pricingmodel.Overlay
	var err error
	switch action {
	case "patch":
		overlay, err = bundle.PricingSettings.SavePatch(accountRef, account.Broker, target, body.Patch)
	case "restore_row":
		overlay, err = bundle.PricingSettings.RestoreRow(accountRef, account.Broker, target)
	case "restore_all":
		overlay, err = bundle.PricingSettings.RestoreAll(accountRef, account.Broker)
	case "profile":
		if body.PricingProfile == nil {
			err = fmt.Errorf("pricing_profile is required")
		} else {
			overlay, err = bundle.PricingSettings.SaveProfile(accountRef, account.Broker, *body.PricingProfile)
		}
	default:
		err = fmt.Errorf("unsupported pricing action")
	}
	if err != nil {
		resultClass := "validation_failure"
		status := fiber.StatusUnprocessableEntity
		if errors.Is(err, pricingmodel.ErrKeyFingerprintMismatch) {
			resultClass = "key_fingerprint_mismatch"
			status = fiber.StatusLocked
		}
		if ledgerErr := bundle.Operator.RecordLedgerResult(operatorPrincipalFrom(c), binding, body.ChallengeID, requestID, resultClass); ledgerErr != nil {
			return operatorErrorWithRequest(c, fiber.StatusServiceUnavailable, "ledger_result_failed", "storage", "pricing result could not be durably recorded", true, requestID)
		}
		return operatorErrorWithRequest(c, status, "pricing_update_rejected", "validation", err.Error(), false, requestID)
	}
	if err := bundle.Operator.RecordLedgerResult(operatorPrincipalFrom(c), binding, body.ChallengeID, requestID, "success"); err != nil {
		return operatorErrorWithRequest(c, fiber.StatusServiceUnavailable, "ledger_result_failed", "storage", "pricing result could not be durably recorded", true, requestID)
	}
	revision, _ := bundle.PricingSettings.Revision(accountRef)
	return c.JSON(successEnvelope("PRICING-SETTINGS-UPDATED", fiber.Map{
		"account_ref": accountRef, "overrides": overlay.Overrides, "pricing_profile": overlay.PricingProfile,
		"pricing_revision": revision, "request_id": requestID, "deduplicated": false,
	}))
}

func decodeStrictJSON(payload []byte, target any) error {
	decoder := json.NewDecoder(bytes.NewReader(payload))
	decoder.DisallowUnknownFields()
	if err := decoder.Decode(target); err != nil {
		return err
	}
	var extra any
	if err := decoder.Decode(&extra); err == nil {
		return fmt.Errorf("multiple JSON values")
	} else if err != io.EOF {
		return err
	}
	return nil
}

func normalizeProjectionVenue(value string) (string, bool) {
	switch strings.ToUpper(strings.TrimSpace(value)) {
	case "J", "KRX":
		return "KRX", true
	case "NX", "NXT":
		return "NXT", true
	case "UN":
		return "UN", true
	default:
		return "", false
	}
}

func portfolioAccountByRef(overview portfoliomodel.Overview, accountRef string) (portfoliomodel.Account, bool) {
	for _, account := range overview.Accounts {
		if account.AccountRef == accountRef {
			return account, true
		}
	}
	return portfoliomodel.Account{}, false
}

func projectionHoldingKey(market, symbol string) string {
	market = strings.ToLower(strings.TrimSpace(market))
	symbol = strings.TrimSpace(symbol)
	if market == "us" {
		symbol = strings.ToUpper(symbol)
	} else {
		symbol = normalizeStockCode(symbol)
	}
	return market + "\x00" + symbol
}

func pricingAccountInList(accounts []pricingAccountDTO, accountRef string) bool {
	for _, account := range accounts {
		if account.AccountRef == accountRef {
			return true
		}
	}
	return false
}
