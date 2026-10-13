package pricing

// Resolver arithmetic is math/big.Rat end-to-end. Binary float conversion was
// rejected: KRW truncation, USD cents, per-share TAF caps, and ordered rules all
// need exact boundary behavior. Effective rows use CalculatedAt in the market
// zone; ProjectionAsOf is freshness metadata only. N14-I display estimates may
// carry a civil PriceDateBasis instead of inventing a quote timestamp; strict
// callers still require ProjectionAsOf.
// N4-ETF rejects component totals for KR ETFs until tax evidence is verified.
// Commission or raw classification strings cannot establish that evidence;
// the existing eligible opaque-total contract remains independent.
// N13 U3 admits one eligible UN commission venue symmetrically; it does not
// bypass any other charge gate. Missing-venue evidence is distinct from max.

import (
	"fmt"
	"math/big"
	"sort"
	"strings"
	"time"
)

type ResolveInput struct {
	Broker             string
	Market             string
	ListingBoard       string
	InstrumentType     string
	AccountType        string
	VenueAxis          string
	Side               string
	Currency           string
	Price              string
	Quantity           string
	PurchaseAmount     string
	CalculatedAt       time.Time
	ProjectionAsOf     time.Time
	PriceDateBasis     time.Time
	ValuationBasis     string
	Observed           *ObservedCost
	ObservedCommission *ObservedCommissionRate
	FXCurrencyPair     string
	FXDirection        string
	FXNotional         string
}

type ObservedCommissionRate struct {
	Market        string
	Rate          string
	EffectiveFrom *string
	EffectiveTo   *string
	ObservedAt    time.Time
}

type ObservedCost struct {
	Mode              string
	CoveredComponents map[string]string
	OpaqueAmount      *string
	CalculationUnit   string
	Currency          string
	Price             string
	Quantity          string
	ObservedAt        time.Time
}

type ComponentResult struct {
	ComponentID string  `json:"component_id"`
	Amount      *string `json:"amount"`
	Currency    string  `json:"currency"`
	Status      string  `json:"status"`
	Source      *string `json:"source"`
}

type ResolveResult struct {
	AppliedVenue             string `json:"applied_venue"`
	MissingVenue             string `json:"missing_venue"`
	AssumptionKind           string `json:"assumption_kind"`
	MissingVenueReason       string `json:"missing_venue_reason"`
	notional, purchase, cost *big.Rat

	Status                      string            `json:"status"`
	Reason                      string            `json:"reason,omitempty"`
	ConservativeVenueAssumption bool              `json:"conservative_venue_assumption"`
	TotalCost                   *string           `json:"total_cost"`
	ProjectedAfterCostReturnPct *string           `json:"projected_after_cost_return_pct"`
	Components                  []ComponentResult `json:"components"`
}

func (contract *Contract) Resolve(input ResolveInput) (ResolveResult, error) {
	price, err := positiveDecimal("price", input.Price)
	if err != nil {
		return ResolveResult{}, err
	}
	quantity, err := positiveDecimal("quantity", input.Quantity)
	if err != nil {
		return ResolveResult{}, err
	}
	purchase, err := positiveDecimal("purchase_amount", input.PurchaseAmount)
	if err != nil {
		return ResolveResult{}, err
	}
	if input.CalculatedAt.IsZero() {
		return ResolveResult{}, fmt.Errorf("calculated_at is required")
	}
	if input.ValuationBasis == "" {
		input.ValuationBasis = "strict"
	}
	if input.ValuationBasis != "strict" && input.ValuationBasis != "display" {
		return ResolveResult{}, fmt.Errorf("valuation_basis is invalid")
	}
	if input.ValuationBasis == "strict" && input.ProjectionAsOf.IsZero() {
		return ResolveResult{}, fmt.Errorf("projection_as_of is required for strict valuation")
	}
	if input.ValuationBasis == "display" && input.ProjectionAsOf.IsZero() && input.PriceDateBasis.IsZero() {
		return ResolveResult{}, fmt.Errorf("projection time or date basis is required for display valuation")
	}
	input.Market = strings.ToUpper(strings.TrimSpace(input.Market))
	input.VenueAxis = strings.ToUpper(strings.TrimSpace(input.VenueAxis))
	input.Side = strings.ToLower(strings.TrimSpace(input.Side))
	input.Broker = strings.ToLower(strings.TrimSpace(input.Broker))
	if input.Side == "" {
		input.Side = "sell"
	}
	if input.Market == "KR" && (input.InstrumentType == "ETF" || input.InstrumentType == "ETN") && input.VenueAxis == "NXT" {
		return ResolveResult{}, fmt.Errorf("ETF/ETN cannot use NXT")
	}
	notional := new(big.Rat).Mul(price, quantity)
	if observed, ok := contract.applicableObserved(input, price, quantity); ok && observed.Mode == "opaque_total" && observed.OpaqueAmount != nil {
		amount, _ := parseNonNegativeDecimal(*observed.OpaqueAmount)
		source := "broker"
		formatted := formatCurrency(amount, input.Currency)
		component := ComponentResult{ComponentID: "opaque_total", Amount: &formatted, Currency: input.Currency, Status: "observed", Source: &source}
		components := []ComponentResult{component}
		if fx, expected := contract.resolveFX(input, notional, quantity); expected {
			components = append(components, componentResult("fx_conversion_cost", fx))
			if fx.amount == nil {
				return ResolveResult{Status: "unavailable", Reason: "fx_unavailable", Components: components}, nil
			}
			amount.Add(amount, fx.amount)
		}
		return completeResult(notional, purchase, amount, components, false, input.Currency), nil
	}

	if input.Market == "KR" && input.InstrumentType == "ETF" {
		return ResolveResult{Status: "unavailable", Reason: "etf_tax_evidence_unavailable", Components: []ComponentResult{}}, nil
	}

	covered := map[string]*big.Rat{}
	if observed, ok := contract.applicableObserved(input, price, quantity); ok && observed.Mode == "covered_components" {
		for componentID, value := range observed.CoveredComponents {
			amount, err := parseNonNegativeDecimal(value)
			if err != nil {
				return ResolveResult{}, fmt.Errorf("observed component %s: %w", componentID, err)
			}
			covered[componentID] = amount
		}
	}

	components := []ComponentResult{}
	total := new(big.Rat)
	unavailable := false
	reason := ""
	commission, conservative, commissionReason := contract.resolveCommission(input, notional, quantity)
	if observedCommission, ok := contract.resolveObservedCommission(input, notional, quantity); ok {
		commission = observedCommission
		conservative = false
		commissionReason = ""
	}
	if observed, ok := covered["broker_commission"]; ok {
		commission = resolvedAmount{amount: observed, currency: input.Currency, status: "observed", source: "broker"}
		conservative = false
		commissionReason = ""
	}
	components = append(components, componentResult("broker_commission", commission))
	if commission.amount == nil {
		unavailable = true
		reason = commissionReason
	} else {
		total.Add(total, commission.amount)
	}

	marketRows := contract.matchMarketRows(input, true)
	expectedComponents := contract.expectedMarketComponents(input)
	matchedByComponent := make(map[string]MarketChargeRow, len(marketRows))
	for _, row := range marketRows {
		matchedByComponent[row.ComponentID] = row
	}
	for _, componentID := range expectedComponents {
		if observed, ok := covered[componentID]; ok {
			amount := resolvedAmount{amount: observed, currency: input.Currency, status: "observed", source: "broker"}
			components = append(components, componentResult(componentID, amount))
			total.Add(total, observed)
			continue
		}
		row, ok := matchedByComponent[componentID]
		if !ok || !row.ResolverEligible {
			components = append(components, ComponentResult{ComponentID: componentID, Currency: input.Currency, Status: "unavailable"})
			unavailable = true
			if reason == "" {
				reason = "component_unavailable"
			}
			continue
		}
		amount, err := calculateCharge(row.ChargeFields, notional, quantity)
		if err != nil {
			return ResolveResult{}, fmt.Errorf("row %s: %w", row.RowID, err)
		}
		status := "resolved"
		if row.Applicability == "not_applicable" {
			status = "not_applicable"
		}
		source := sourceFor(row.Resolution)
		resolved := resolvedAmount{amount: amount, currency: row.Currency, status: status, source: source}
		components = append(components, componentResult(componentID, resolved))
		total.Add(total, amount)
	}
	if fx, expected := contract.resolveFX(input, notional, quantity); expected {
		components = append(components, componentResult("fx_conversion_cost", fx))
		if fx.amount == nil {
			unavailable = true
			if reason == "" {
				reason = "fx_unavailable"
			}
		} else {
			total.Add(total, fx.amount)
		}
	}
	sort.Slice(components, func(i, j int) bool { return components[i].ComponentID < components[j].ComponentID })
	if unavailable {
		result := ResolveResult{Status: "unavailable", Reason: reason, ConservativeVenueAssumption: conservative, Components: components}
		return applyCommissionEvidence(result, commission), nil
	}
	return applyCommissionEvidence(completeResult(notional, purchase, total, components, conservative, input.Currency), commission), nil
}

// NextRevaluationAt returns the first future instant at which the same price
// and holding inputs can resolve differently. Observed-cost TTL uses the exact
// resolver predicate (age > TTL), hence the one-nanosecond step beyond expiry.
// Civil effective dates are converted in the market zone before UTC output.
func (contract *Contract) NextRevaluationAt(input ResolveInput) *time.Time {
	if input.CalculatedAt.IsZero() {
		return nil
	}
	now := input.CalculatedAt
	var next time.Time
	consider := func(candidate time.Time) {
		candidate = candidate.UTC()
		if candidate.After(now) && (next.IsZero() || candidate.Before(next)) {
			next = candidate
		}
	}
	if input.Observed != nil && !input.Observed.ObservedAt.IsZero() {
		consider(input.Observed.ObservedAt.Add(time.Duration(contract.RuntimePolicy.BrokerProjectionTTLSeconds)*time.Second + time.Nanosecond))
	}
	date, err := marketDate(now, strings.ToUpper(strings.TrimSpace(input.Market)))
	if err != nil {
		return nil
	}
	considerFields := func(fields ChargeFields) {
		if from, parseErr := time.ParseInLocation("2006-01-02", fields.EffectiveFrom, date.Location()); parseErr == nil {
			consider(from)
		}
		if fields.EffectiveTo != nil {
			if to, parseErr := time.ParseInLocation("2006-01-02", *fields.EffectiveTo, date.Location()); parseErr == nil {
				consider(to)
			}
		}
	}
	market := strings.ToUpper(strings.TrimSpace(input.Market))
	venue := strings.ToUpper(strings.TrimSpace(input.VenueAxis))
	for _, row := range contract.MarketCharges {
		if axisMatches(row.Market, market) && axisMatches(row.ListingBoard, input.ListingBoard) &&
			axisMatches(row.InstrumentType, input.InstrumentType) && axisMatches(row.Side, input.Side) {
			considerFields(row.ChargeFields)
		}
	}
	for _, row := range contract.BrokerPricing {
		venueMatches := market == "US" && axisMatches(row.ExecutionVenue, "any") ||
			market == "KR" && venue == "UN" && (axisMatches(row.ExecutionVenue, "KRX") || axisMatches(row.ExecutionVenue, "NXT")) ||
			axisMatches(row.ExecutionVenue, venue)
		if axisMatches(row.Broker, input.Broker) && axisMatches(row.Market, market) && venueMatches &&
			axisMatches(row.InstrumentType, input.InstrumentType) && axisMatches(row.AccountType, input.AccountType) && axisMatches(row.Side, input.Side) {
			considerFields(row.ChargeFields)
		}
	}
	if pair := strings.ToUpper(strings.TrimSpace(input.FXCurrencyPair)); pair != "" {
		for _, row := range contract.FXPricing {
			if axisMatches(row.Broker, input.Broker) && axisMatches(row.CurrencyPair, pair) && axisMatches(row.Direction, strings.ToLower(strings.TrimSpace(input.FXDirection))) {
				considerFields(row.ChargeFields)
			}
		}
	}
	if observed := input.ObservedCommission; observed != nil {
		if observed.EffectiveFrom != nil {
			if from, parseErr := time.ParseInLocation("2006-01-02", *observed.EffectiveFrom, date.Location()); parseErr == nil {
				consider(from)
			}
		}
		if observed.EffectiveTo != nil {
			// Broker-observed commission end dates are inclusive.
			if to, parseErr := time.ParseInLocation("2006-01-02", *observed.EffectiveTo, date.Location()); parseErr == nil {
				consider(to.AddDate(0, 0, 1))
			}
		}
	}
	if next.IsZero() {
		return nil
	}
	return &next
}

func (contract *Contract) resolveFX(input ResolveInput, notional, quantity *big.Rat) (resolvedAmount, bool) {
	pair := strings.ToUpper(strings.TrimSpace(input.FXCurrencyPair))
	if pair == "" {
		return resolvedAmount{}, false
	}
	direction := strings.ToLower(strings.TrimSpace(input.FXDirection))
	date, err := marketDate(input.CalculatedAt, input.Market)
	if err != nil {
		return resolvedAmount{currency: input.Currency, status: "unavailable"}, true
	}
	fxNotional := notional
	if strings.TrimSpace(input.FXNotional) != "" {
		fxNotional, err = positiveDecimal("fx_notional", input.FXNotional)
		if err != nil {
			return resolvedAmount{currency: input.Currency, status: "unavailable"}, true
		}
	}
	for _, row := range contract.FXPricing {
		if !axisMatches(row.Broker, input.Broker) || !axisMatches(row.CurrencyPair, pair) || !axisMatches(row.Direction, direction) || !activeOn(row.ChargeFields, date) {
			continue
		}
		if !row.ResolverEligible {
			return resolvedAmount{currency: row.Currency, status: "unavailable"}, true
		}
		if !strings.EqualFold(row.Currency, input.Currency) {
			return resolvedAmount{currency: row.Currency, status: "unavailable"}, true
		}
		amount, calculateErr := calculateCharge(row.ChargeFields, fxNotional, quantity)
		if calculateErr != nil {
			return resolvedAmount{currency: row.Currency, status: "unavailable"}, true
		}
		return resolvedAmount{amount: amount, currency: row.Currency, status: "resolved", source: sourceFor(row.Resolution)}, true
	}
	return resolvedAmount{currency: input.Currency, status: "unavailable"}, true
}

func (contract *Contract) resolveObservedCommission(input ResolveInput, notional, quantity *big.Rat) (resolvedAmount, bool) {
	observed := input.ObservedCommission
	if observed == nil || !strings.EqualFold(observed.Market, input.Market) || observed.ObservedAt.IsZero() {
		return resolvedAmount{}, false
	}
	_, err := parseNonNegativeDecimal(observed.Rate)
	if err != nil {
		return resolvedAmount{}, false
	}
	date, err := marketDate(input.CalculatedAt, input.Market)
	if err != nil {
		return resolvedAmount{}, false
	}
	if observed.EffectiveFrom != nil {
		from, parseErr := time.ParseInLocation("2006-01-02", *observed.EffectiveFrom, date.Location())
		if parseErr != nil || date.Before(from) {
			return resolvedAmount{}, false
		}
	}
	if observed.EffectiveTo != nil {
		// Broker commission endDate is an inclusive civil date, unlike the
		// committed contract's exclusive effective_to.
		to, parseErr := time.ParseInLocation("2006-01-02", *observed.EffectiveTo, date.Location())
		if parseErr != nil || date.After(to) {
			return resolvedAmount{}, false
		}
	}
	venue := input.VenueAxis
	if input.Market == "US" {
		venue = "any"
	} else if venue == "UN" {
		venue = "KRX"
	}
	for _, row := range contract.BrokerPricing {
		if !axisMatches(row.Broker, input.Broker) || !axisMatches(row.Market, input.Market) ||
			!axisMatches(row.ExecutionVenue, venue) || !axisMatches(row.InstrumentType, input.InstrumentType) ||
			!axisMatches(row.AccountType, input.AccountType) || !axisMatches(row.Side, input.Side) {
			continue
		}
		fields := row.ChargeFields
		if fields.Rules != nil {
			fields.Rules = append([]ConditionalRule(nil), fields.Rules...)
			for index := range fields.Rules {
				if fields.Rules[index].Otherwise && fields.Rules[index].Charge.NotionalRate != nil {
					text := observed.Rate
					fields.Rules[index].Charge.NotionalRate = &text
				}
			}
		} else {
			text := observed.Rate
			fields.NotionalRate = &text
			fields.PerShare = nil
			fields.Fixed = nil
		}
		amount, calculateErr := calculateCharge(fields, notional, quantity)
		if calculateErr != nil {
			return resolvedAmount{}, false
		}
		return resolvedAmount{amount: amount, currency: row.Currency, status: "observed", source: "broker"}, true
	}
	return resolvedAmount{}, false
}

type resolvedAmount struct {
	appliedVenue, missingVenue, assumptionKind, missingReason string
	amount                                                    *big.Rat
	currency                                                  string
	status                                                    string
	source                                                    string
}

func (contract *Contract) applicableObserved(input ResolveInput, price, quantity *big.Rat) (*ObservedCost, bool) {
	observed := input.Observed
	if observed == nil || observed.Currency != input.Currency || observed.ObservedAt.IsZero() {
		return nil, false
	}
	observedPrice, err := parseNonNegativeDecimal(observed.Price)
	if err != nil || observedPrice.Cmp(price) != 0 {
		return nil, false
	}
	observedQuantity, err := parseNonNegativeDecimal(observed.Quantity)
	if err != nil || observedQuantity.Cmp(quantity) != 0 {
		return nil, false
	}
	age := input.CalculatedAt.Sub(observed.ObservedAt)
	if age < 0 || age > time.Duration(contract.RuntimePolicy.BrokerProjectionTTLSeconds)*time.Second {
		return nil, false
	}
	if observed.Mode == "opaque_total" && observed.OpaqueAmount == nil {
		return nil, false
	}
	return observed, true
}

func (contract *Contract) resolveCommission(input ResolveInput, notional, quantity *big.Rat) (resolvedAmount, bool, string) {
	if input.Market == "KR" && input.VenueAxis == "UN" {
		krx, okKRX := contract.resolveCommissionVenue(input, "KRX", notional, quantity)
		nxt, okNXT := contract.resolveCommissionVenue(input, "NXT", notional, quantity)
		if input.InstrumentType == "ETF" || input.InstrumentType == "ETN" {
			if !okKRX {
				return resolvedAmount{currency: input.Currency, status: "unavailable"}, false, "component_unavailable"
			}
			krx.appliedVenue = "KRX"
			return krx, false, ""
		}
		if !okKRX && !okNXT {
			return resolvedAmount{currency: input.Currency, status: "unavailable"}, false, "incomplete_venue_pair"
		}
		if okKRX && okNXT {
			if krx.amount.Cmp(nxt.amount) >= 0 {
				krx.appliedVenue = "KRX"
				krx.assumptionKind = "conservative_max"
				return krx, true, ""
			}
			nxt.appliedVenue = "NXT"
			nxt.assumptionKind = "conservative_max"
			return nxt, true, ""
		}
		chosen, venue, missing := krx, "KRX", "NXT"
		if !okKRX {
			chosen, venue, missing = nxt, "NXT", "KRX"
		}
		chosen.appliedVenue = venue
		chosen.missingVenue = missing
		chosen.assumptionKind = "single_venue"
		chosen.missingReason = "commission_not_eligible"
		return chosen, false, ""
	}
	venue := input.VenueAxis
	if input.Market == "US" {
		venue = "any"
	}
	amount, ok := contract.resolveCommissionVenue(input, venue, notional, quantity)
	if !ok {
		return resolvedAmount{currency: input.Currency, status: "unavailable"}, false, "component_unavailable"
	}
	amount.appliedVenue = venue
	return amount, false, ""
}

func (contract *Contract) resolveCommissionVenue(input ResolveInput, venue string, notional, quantity *big.Rat) (resolvedAmount, bool) {
	date, err := marketDate(input.CalculatedAt, input.Market)
	if err != nil {
		return resolvedAmount{}, false
	}
	for _, row := range contract.BrokerPricing {
		if !axisMatches(row.Broker, input.Broker) || !axisMatches(row.Market, input.Market) ||
			!axisMatches(row.ExecutionVenue, venue) || !axisMatches(row.InstrumentType, input.InstrumentType) ||
			!axisMatches(row.AccountType, input.AccountType) || !axisMatches(row.Side, input.Side) || !activeOn(row.ChargeFields, date) {
			continue
		}
		if !row.ResolverEligible {
			return resolvedAmount{}, false
		}
		amount, err := calculateCharge(row.ChargeFields, notional, quantity)
		if err != nil {
			return resolvedAmount{}, false
		}
		return resolvedAmount{amount: amount, currency: row.Currency, status: "resolved", source: sourceFor(row.Resolution)}, true
	}
	return resolvedAmount{}, false
}

func (contract *Contract) matchMarketRows(input ResolveInput, eligibleOnly bool) []MarketChargeRow {
	date, err := marketDate(input.CalculatedAt, input.Market)
	if err != nil {
		return nil
	}
	rows := []MarketChargeRow{}
	for _, row := range contract.MarketCharges {
		if axisMatches(row.Market, input.Market) && axisMatches(row.ListingBoard, input.ListingBoard) &&
			axisMatches(row.InstrumentType, input.InstrumentType) && axisMatches(row.Side, input.Side) && activeOn(row.ChargeFields, date) {
			if !eligibleOnly || row.ResolverEligible {
				rows = append(rows, row)
			}
		}
	}
	return rows
}

func (contract *Contract) expectedMarketComponents(input ResolveInput) []string {
	set := map[string]struct{}{}
	for _, row := range contract.MarketCharges {
		if axisMatches(row.Market, input.Market) && axisMatches(row.ListingBoard, input.ListingBoard) &&
			axisMatches(row.InstrumentType, input.InstrumentType) && axisMatches(row.Side, input.Side) {
			set[row.ComponentID] = struct{}{}
		}
	}
	out := make([]string, 0, len(set))
	for componentID := range set {
		out = append(out, componentID)
	}
	sort.Strings(out)
	return out
}

func calculateCharge(fields ChargeFields, notional, quantity *big.Rat) (*big.Rat, error) {
	amount := new(big.Rat)
	switch {
	case fields.NotionalRate != nil:
		rate, _ := parseNonNegativeDecimal(*fields.NotionalRate)
		amount.Mul(notional, rate)
	case fields.PerShare != nil:
		rate, _ := parseNonNegativeDecimal(*fields.PerShare)
		amount.Mul(quantity, rate)
	case fields.Fixed != nil:
		amount, _ = parseNonNegativeDecimal(*fields.Fixed)
	case fields.Rules != nil:
		for _, rule := range fields.Rules {
			matches := rule.Otherwise
			if rule.When != nil {
				limit, _ := parseNonNegativeDecimal(rule.When.NotionalLTE)
				matches = notional.Cmp(limit) <= 0
			}
			if !matches {
				continue
			}
			if rule.Charge.Fixed != nil {
				amount, _ = parseNonNegativeDecimal(*rule.Charge.Fixed)
			} else {
				rate, _ := parseNonNegativeDecimal(*rule.Charge.NotionalRate)
				amount.Mul(notional, rate)
			}
			break
		}
	default:
		return nil, fmt.Errorf("charge form unavailable")
	}
	for _, operation := range fields.CalculationOrder {
		switch operation {
		case "min":
			if fields.Min != nil {
				minimum, _ := parseNonNegativeDecimal(*fields.Min)
				if amount.Cmp(minimum) < 0 {
					amount.Set(minimum)
				}
			}
		case "max":
			if fields.Max != nil {
				maximum, _ := parseNonNegativeDecimal(*fields.Max)
				if amount.Cmp(maximum) > 0 {
					amount.Set(maximum)
				}
			}
		case "cap":
			if fields.Cap != nil {
				capValue, _ := parseNonNegativeDecimal(*fields.Cap)
				if amount.Cmp(capValue) > 0 {
					amount.Set(capValue)
				}
			}
		case "round":
			increment, _ := parseNonNegativeDecimal(fields.RoundingIncrement)
			amount = roundToIncrement(amount, increment, fields.RoundingMode)
		}
	}
	return amount, nil
}

func roundToIncrement(value, increment *big.Rat, mode string) *big.Rat {
	units := new(big.Rat).Quo(value, increment)
	quotient, remainder := new(big.Int).QuoRem(units.Num(), units.Denom(), new(big.Int))
	if remainder.Sign() != 0 {
		switch mode {
		case "up":
			quotient.Add(quotient, big.NewInt(1))
		case "half_up":
			double := new(big.Int).Lsh(new(big.Int).Abs(remainder), 1)
			if double.Cmp(units.Denom()) >= 0 {
				quotient.Add(quotient, big.NewInt(1))
			}
		}
	}
	return new(big.Rat).Mul(new(big.Rat).SetInt(quotient), increment)
}

func completeResult(notional, purchase, total *big.Rat, components []ComponentResult, conservative bool, currency string) ResolveResult {
	netProfit := new(big.Rat).Sub(new(big.Rat).Sub(notional, total), purchase)
	returnPct := new(big.Rat).Mul(new(big.Rat).Quo(netProfit, purchase), big.NewRat(100, 1))
	totalText := formatCurrency(total, currency)
	returnText := returnPct.FloatString(6)
	return ResolveResult{
		Status: "available", ConservativeVenueAssumption: conservative,
		notional: new(big.Rat).Set(notional), purchase: new(big.Rat).Set(purchase), cost: new(big.Rat).Set(total),
		TotalCost: &totalText, ProjectedAfterCostReturnPct: &returnText, Components: components,
	}
}

func componentResult(componentID string, amount resolvedAmount) ComponentResult {
	result := ComponentResult{ComponentID: componentID, Currency: amount.currency, Status: amount.status}
	if amount.amount != nil {
		text := formatCurrency(amount.amount, amount.currency)
		result.Amount = &text
	}
	if amount.source != "" {
		source := amount.source
		result.Source = &source
	}
	return result
}

func sourceFor(resolution string) string {
	if resolution == "user_asserted" {
		return "overlay"
	}
	return "default"
}

func positiveDecimal(name, value string) (*big.Rat, error) {
	parsed, err := parseNonNegativeDecimal(value)
	if err != nil || parsed.Sign() <= 0 {
		return nil, fmt.Errorf("%s must be a positive decimal string", name)
	}
	return parsed, nil
}

func marketDate(at time.Time, market string) (time.Time, error) {
	zoneName := "America/New_York"
	if market == "KR" {
		zoneName = "Asia/Seoul"
	}
	zone, err := time.LoadLocation(zoneName)
	if err != nil {
		return time.Time{}, err
	}
	local := at.In(zone)
	return time.Date(local.Year(), local.Month(), local.Day(), 0, 0, 0, 0, zone), nil
}

func activeOn(fields ChargeFields, date time.Time) bool {
	from, err := time.ParseInLocation("2006-01-02", fields.EffectiveFrom, date.Location())
	if err != nil || date.Before(from) {
		return false
	}
	if fields.EffectiveTo == nil {
		return true
	}
	to, err := time.ParseInLocation("2006-01-02", *fields.EffectiveTo, date.Location())
	return err == nil && date.Before(to)
}

func axisMatches(predicate, value string) bool {
	return predicate == "any" || strings.EqualFold(predicate, value)
}

func formatCurrency(value *big.Rat, currency string) string {
	if strings.EqualFold(currency, "KRW") {
		return value.FloatString(0)
	}
	return value.FloatString(2)
}

func applyCommissionEvidence(result ResolveResult, commission resolvedAmount) ResolveResult {
	result.AppliedVenue = commission.appliedVenue
	result.MissingVenue = commission.missingVenue
	result.AssumptionKind = commission.assumptionKind
	result.MissingVenueReason = commission.missingReason
	return result
}

// ExactAmounts shares the resolver's actual arithmetic, never the rounded UI
// totals or percentages. Copies prevent a projection consumer mutating results.
func (result ResolveResult) ExactAmounts() (notional, purchase, cost *big.Rat, available bool) {
	if result.Status != "available" || result.notional == nil || result.purchase == nil || result.cost == nil {
		return nil, nil, nil, false
	}
	return new(big.Rat).Set(result.notional), new(big.Rat).Set(result.purchase), new(big.Rat).Set(result.cost), true
}
