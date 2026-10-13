// Package pricing owns the N4 fee/tax contract, sparse account overlays, exact
// decimal resolver, and content-derived revision.
//
// The committed contract keeps market charges, broker pricing, broker cost
// descriptors, and FX pricing separate. Broker-duplicated taxes, float money,
// wildcard precedence, unverified calculation, and opaque-total recomposition
// were rejected because they make double counting or silent defaults possible.
package pricing

import (
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"fmt"
	"io"
	"math/big"
	"os"
	"regexp"
	"sort"
	"strings"
	"time"
)

const SchemaVersion = 1

var rowIDPattern = regexp.MustCompile(`^[a-z][a-z0-9_.-]{0,63}$`)

type RuntimePolicy struct {
	BrokerProjectionTTLSeconds int `json:"broker_projection_ttl_seconds"`
	QuoteStaleSeconds          int `json:"quote_stale_seconds"`
	QuoteFutureSkewSeconds     int `json:"quote_future_skew_seconds"`
	ProjectionThrottleMS       int `json:"projection_throttle_ms"`
}

type Contract struct {
	SchemaVersion    int                   `json:"schema_version"`
	Canonicalization string                `json:"canonicalization"`
	RuntimePolicy    RuntimePolicy         `json:"runtime_policy"`
	Components       []ComponentDescriptor `json:"components"`
	MarketCharges    []MarketChargeRow     `json:"market_charges"`
	BrokerPricing    []BrokerPricingRow    `json:"broker_pricing"`
	BrokerCostSource []BrokerCostSourceRow `json:"broker_cost_sources"`
	FXPricing        []FXPricingRow        `json:"fx_pricing"`
	canonical        []byte                `json:"-"`
	revision         string                `json:"-"`
}

type ComponentDescriptor struct {
	ID          string `json:"id"`
	OwnerArray  string `json:"owner_array"`
	Description string `json:"description"`
}

type SourceMetadata struct {
	SourceURL        *string `json:"source_url"`
	VerifiedAt       *string `json:"verified_at"`
	EvidenceKind     string  `json:"evidence_kind"`
	Resolution       string  `json:"resolution_status"`
	ResolverEligible bool    `json:"resolver_eligible"`
}

type ChargeFields struct {
	Currency          string            `json:"currency"`
	Applicability     string            `json:"applicability_status"`
	NotionalRate      *string           `json:"notional_rate,omitempty"`
	PerShare          *string           `json:"per_share,omitempty"`
	Fixed             *string           `json:"fixed,omitempty"`
	Min               *string           `json:"min,omitempty"`
	Max               *string           `json:"max,omitempty"`
	Cap               *string           `json:"cap,omitempty"`
	Rules             []ConditionalRule `json:"rules,omitempty"`
	CalculationUnit   string            `json:"calculation_unit"`
	RoundingMode      string            `json:"rounding_mode"`
	RoundingIncrement string            `json:"rounding_increment"`
	CalculationOrder  []string          `json:"calculation_order"`
	EffectiveFrom     string            `json:"effective_from"`
	EffectiveTo       *string           `json:"effective_to"`
	SourceMetadata
}

type ConditionalRule struct {
	When      *RulePredicate `json:"when,omitempty"`
	Otherwise bool           `json:"otherwise,omitempty"`
	Charge    RuleCharge     `json:"charge"`
}

type RulePredicate struct {
	NotionalLTE string `json:"notional_lte"`
}

type RuleCharge struct {
	NotionalRate *string `json:"notional_rate,omitempty"`
	Fixed        *string `json:"fixed,omitempty"`
}

type MarketChargeRow struct {
	RowID          string `json:"row_id"`
	ComponentID    string `json:"component_id"`
	Market         string `json:"market"`
	ListingBoard   string `json:"listing_board"`
	InstrumentType string `json:"instrument_type"`
	Side           string `json:"side"`
	ChargeFields
}

type BrokerPricingRow struct {
	RowID          string `json:"row_id"`
	ComponentID    string `json:"component_id"`
	Broker         string `json:"broker"`
	Market         string `json:"market"`
	ExecutionVenue string `json:"execution_venue"`
	InstrumentType string `json:"instrument_type"`
	AccountType    string `json:"account_type"`
	Side           string `json:"side"`
	ChargeFields
}

type BrokerCostSourceRow struct {
	RowID              string   `json:"row_id"`
	Broker             string   `json:"broker"`
	Market             string   `json:"market"`
	Purpose            string   `json:"purpose"`
	Endpoint           string   `json:"endpoint"`
	OperationID        string   `json:"operation_id"`
	AmountField        string   `json:"amount_field"`
	ObservedAtField    string   `json:"observed_at_field"`
	PriceField         string   `json:"price_field"`
	QuantityField      string   `json:"quantity_field"`
	Currency           string   `json:"currency"`
	CalculationUnit    string   `json:"calculation_unit"`
	TTLSeconds         int      `json:"ttl_seconds"`
	Mode               string   `json:"mode"`
	CoveredComponents  []string `json:"covered_components,omitempty"`
	OpaqueReplacesUnit string   `json:"opaque_replaces_unit,omitempty"`
}

type FXPricingRow struct {
	RowID        string `json:"row_id"`
	ComponentID  string `json:"component_id"`
	Broker       string `json:"broker"`
	CurrencyPair string `json:"currency_pair"`
	Direction    string `json:"direction"`
	ChargeFields
}

func LoadFile(path string) (*Contract, error) {
	file, err := os.Open(path)
	if err != nil {
		return nil, err
	}
	defer file.Close()
	return Load(file)
}

func Load(reader io.Reader) (*Contract, error) {
	decoder := json.NewDecoder(reader)
	decoder.DisallowUnknownFields()
	var contract Contract
	if err := decoder.Decode(&contract); err != nil {
		return nil, fmt.Errorf("pricing contract decode: %w", err)
	}
	if err := ensureJSONEOF(decoder); err != nil {
		return nil, err
	}
	if err := contract.validate(); err != nil {
		return nil, err
	}
	canonical, err := canonicalContract(contract)
	if err != nil {
		return nil, err
	}
	digest := sha256.Sum256(canonical)
	contract.canonical = canonical
	contract.revision = hex.EncodeToString(digest[:])
	return &contract, nil
}

func ensureJSONEOF(decoder *json.Decoder) error {
	var extra any
	if err := decoder.Decode(&extra); err != io.EOF {
		if err == nil {
			return fmt.Errorf("pricing contract contains multiple JSON values")
		}
		return fmt.Errorf("pricing contract trailing data: %w", err)
	}
	return nil
}

func (contract *Contract) Revision() string { return contract.revision }

func (contract *Contract) CanonicalJSON() []byte {
	return append([]byte(nil), contract.canonical...)
}

func (contract *Contract) validate() error {
	if contract.SchemaVersion != SchemaVersion {
		return fmt.Errorf("unsupported pricing schema_version %d", contract.SchemaVersion)
	}
	if strings.TrimSpace(contract.Canonicalization) == "" {
		return fmt.Errorf("canonicalization contract is required")
	}
	policy := contract.RuntimePolicy
	if policy.BrokerProjectionTTLSeconds <= 0 || policy.QuoteStaleSeconds <= 0 || policy.QuoteFutureSkewSeconds <= 0 || policy.ProjectionThrottleMS <= 0 {
		return fmt.Errorf("runtime policy values must be positive")
	}
	if contract.Components == nil || contract.MarketCharges == nil || contract.BrokerPricing == nil || contract.BrokerCostSource == nil || contract.FXPricing == nil {
		return fmt.Errorf("all four pricing arrays and components must be present")
	}
	components := make(map[string]string, len(contract.Components))
	for _, component := range contract.Components {
		if !rowIDPattern.MatchString(component.ID) || strings.TrimSpace(component.Description) == "" {
			return fmt.Errorf("invalid component descriptor %q", component.ID)
		}
		if _, duplicate := components[component.ID]; duplicate {
			return fmt.Errorf("duplicate component id %q", component.ID)
		}
		switch component.OwnerArray {
		case "market_charges", "broker_pricing", "fx_pricing":
		default:
			return fmt.Errorf("component %q has invalid owner_array %q", component.ID, component.OwnerArray)
		}
		components[component.ID] = component.OwnerArray
	}
	rowIDs := map[string]struct{}{}
	for index := range contract.MarketCharges {
		row := &contract.MarketCharges[index]
		if err := validateStaticRow(row.RowID, row.ComponentID, "market_charges", &row.ChargeFields, components, rowIDs); err != nil {
			return err
		}
	}
	for index := range contract.BrokerPricing {
		row := &contract.BrokerPricing[index]
		if err := validateStaticRow(row.RowID, row.ComponentID, "broker_pricing", &row.ChargeFields, components, rowIDs); err != nil {
			return err
		}
	}
	for index := range contract.FXPricing {
		row := &contract.FXPricing[index]
		if err := validateStaticRow(row.RowID, row.ComponentID, "fx_pricing", &row.ChargeFields, components, rowIDs); err != nil {
			return err
		}
	}
	for index := range contract.BrokerCostSource {
		row := &contract.BrokerCostSource[index]
		if !rowIDPattern.MatchString(row.RowID) {
			return fmt.Errorf("invalid broker_cost_sources row_id %q", row.RowID)
		}
		if _, duplicate := rowIDs[row.RowID]; duplicate {
			return fmt.Errorf("duplicate row_id %q", row.RowID)
		}
		rowIDs[row.RowID] = struct{}{}
		if row.TTLSeconds <= 0 {
			return fmt.Errorf("descriptor %q ttl_seconds must be positive", row.RowID)
		}
		switch row.Mode {
		case "covered_components":
			if len(row.CoveredComponents) == 0 || row.OpaqueReplacesUnit != "" {
				return fmt.Errorf("descriptor %q covered_components union is invalid", row.RowID)
			}
			seen := map[string]struct{}{}
			for _, componentID := range row.CoveredComponents {
				if _, ok := components[componentID]; !ok {
					return fmt.Errorf("descriptor %q references unknown component %q", row.RowID, componentID)
				}
				if _, duplicate := seen[componentID]; duplicate {
					return fmt.Errorf("descriptor %q repeats component %q", row.RowID, componentID)
				}
				seen[componentID] = struct{}{}
			}
		case "opaque_total":
			if len(row.CoveredComponents) != 0 || row.OpaqueReplacesUnit == "" || row.OpaqueReplacesUnit != row.CalculationUnit {
				return fmt.Errorf("descriptor %q opaque_total union is invalid", row.RowID)
			}
		default:
			return fmt.Errorf("descriptor %q must select exactly one supported mode", row.RowID)
		}
	}
	if err := validateMarketOverlaps(contract.MarketCharges); err != nil {
		return err
	}
	if err := validateBrokerOverlaps(contract.BrokerPricing); err != nil {
		return err
	}
	if err := validateFXOverlaps(contract.FXPricing); err != nil {
		return err
	}
	if err := validateDescriptorOverlaps(contract.BrokerCostSource); err != nil {
		return err
	}
	return nil
}

func validateStaticRow(rowID, componentID, owner string, fields *ChargeFields, components map[string]string, rowIDs map[string]struct{}) error {
	if !rowIDPattern.MatchString(rowID) {
		return fmt.Errorf("invalid %s row_id %q", owner, rowID)
	}
	if _, duplicate := rowIDs[rowID]; duplicate {
		return fmt.Errorf("duplicate row_id %q", rowID)
	}
	rowIDs[rowID] = struct{}{}
	actualOwner, ok := components[componentID]
	if !ok {
		return fmt.Errorf("row %q references unknown component %q", rowID, componentID)
	}
	if actualOwner != owner {
		return fmt.Errorf("row %q component %q owner_array is %q, want %q", rowID, componentID, actualOwner, owner)
	}
	return validateChargeFields(rowID, fields)
}

func validateChargeFields(rowID string, fields *ChargeFields) error {
	if fields.Resolution == "unverified" && fields.ResolverEligible {
		return fmt.Errorf("row %q cannot be unverified and resolver_eligible", rowID)
	}
	switch fields.Resolution {
	case "verified", "user_asserted", "unverified":
	default:
		return fmt.Errorf("row %q has invalid resolution_status", rowID)
	}
	switch fields.EvidenceKind {
	case "official", "corroborated", "user_provided", "secondary":
	default:
		return fmt.Errorf("row %q has invalid evidence_kind", rowID)
	}
	switch fields.Applicability {
	case "charge", "not_applicable":
	default:
		return fmt.Errorf("row %q has invalid applicability_status", rowID)
	}
	if fields.Currency == "" || fields.CalculationUnit == "" || len(fields.CalculationOrder) == 0 {
		return fmt.Errorf("row %q omits currency/calculation contract", rowID)
	}
	switch fields.RoundingMode {
	case "down", "up", "half_up":
	default:
		return fmt.Errorf("row %q has invalid rounding_mode", rowID)
	}
	if value, err := parseNonNegativeDecimal(fields.RoundingIncrement); err != nil || value.Sign() <= 0 {
		return fmt.Errorf("row %q has invalid rounding_increment", rowID)
	}
	from, err := time.Parse("2006-01-02", fields.EffectiveFrom)
	if err != nil {
		return fmt.Errorf("row %q has invalid effective_from", rowID)
	}
	if fields.EffectiveTo != nil {
		to, err := time.Parse("2006-01-02", *fields.EffectiveTo)
		if err != nil || !to.After(from) {
			return fmt.Errorf("row %q has invalid effective_to", rowID)
		}
	}
	forms := 0
	for _, value := range []*string{fields.NotionalRate, fields.PerShare, fields.Fixed} {
		if value != nil {
			forms++
			if _, err := parseNonNegativeDecimal(*value); err != nil {
				return fmt.Errorf("row %q has invalid decimal: %w", rowID, err)
			}
		}
	}
	if fields.Rules != nil {
		forms++
		if err := validateRules(rowID, fields.Rules); err != nil {
			return err
		}
	}
	for _, value := range []*string{fields.Min, fields.Max, fields.Cap} {
		if value != nil {
			if _, err := parseNonNegativeDecimal(*value); err != nil {
				return fmt.Errorf("row %q has invalid limit decimal", rowID)
			}
		}
	}
	if fields.Cap != nil && fields.PerShare == nil {
		return fmt.Errorf("row %q cap requires per_share", rowID)
	}
	if fields.ResolverEligible && forms != 1 {
		return fmt.Errorf("eligible row %q must have exactly one charge form", rowID)
	}
	if forms > 1 {
		return fmt.Errorf("row %q has multiple charge forms", rowID)
	}
	return nil
}

func validateRules(rowID string, rules []ConditionalRule) error {
	if len(rules) == 0 || !rules[len(rules)-1].Otherwise {
		return fmt.Errorf("row %q ordered rules require a terminal otherwise", rowID)
	}
	for index, rule := range rules {
		if rule.Otherwise == (rule.When != nil) {
			return fmt.Errorf("row %q rule %d must select when xor otherwise", rowID, index)
		}
		if rule.When != nil {
			if _, err := parseNonNegativeDecimal(rule.When.NotionalLTE); err != nil {
				return fmt.Errorf("row %q rule %d has invalid predicate", rowID, index)
			}
		}
		forms := 0
		for _, value := range []*string{rule.Charge.Fixed, rule.Charge.NotionalRate} {
			if value != nil {
				forms++
				if _, err := parseNonNegativeDecimal(*value); err != nil {
					return fmt.Errorf("row %q rule %d has invalid charge", rowID, index)
				}
			}
		}
		if forms != 1 {
			return fmt.Errorf("row %q rule %d must have exactly one charge", rowID, index)
		}
	}
	return nil
}

func parseNonNegativeDecimal(value string) (*big.Rat, error) {
	trimmed := strings.TrimSpace(value)
	if trimmed == "" || strings.ContainsAny(trimmed, "eE") {
		return nil, fmt.Errorf("decimal string is empty or exponential")
	}
	parsed, ok := new(big.Rat).SetString(trimmed)
	if !ok || parsed.Sign() < 0 {
		return nil, fmt.Errorf("invalid non-negative decimal %q", value)
	}
	return parsed, nil
}

func effectiveOverlap(left, right ChargeFields) bool {
	leftFrom, _ := time.Parse("2006-01-02", left.EffectiveFrom)
	rightFrom, _ := time.Parse("2006-01-02", right.EffectiveFrom)
	leftTo := time.Date(9999, 12, 31, 0, 0, 0, 0, time.UTC)
	rightTo := leftTo
	if left.EffectiveTo != nil {
		leftTo, _ = time.Parse("2006-01-02", *left.EffectiveTo)
	}
	if right.EffectiveTo != nil {
		rightTo, _ = time.Parse("2006-01-02", *right.EffectiveTo)
	}
	return leftFrom.Before(rightTo) && rightFrom.Before(leftTo)
}

func axisOverlap(left, right string) bool {
	return left == right || left == "any" || right == "any"
}

func validateMarketOverlaps(rows []MarketChargeRow) error {
	for i := range rows {
		for j := i + 1; j < len(rows); j++ {
			left, right := rows[i], rows[j]
			if left.ComponentID == right.ComponentID && effectiveOverlap(left.ChargeFields, right.ChargeFields) &&
				axisOverlap(left.Market, right.Market) && axisOverlap(left.ListingBoard, right.ListingBoard) &&
				axisOverlap(left.InstrumentType, right.InstrumentType) && axisOverlap(left.Side, right.Side) {
				return fmt.Errorf("market_charges predicate overlap: %s and %s", left.RowID, right.RowID)
			}
		}
	}
	return nil
}

func validateBrokerOverlaps(rows []BrokerPricingRow) error {
	for i := range rows {
		for j := i + 1; j < len(rows); j++ {
			left, right := rows[i], rows[j]
			if left.ComponentID == right.ComponentID && effectiveOverlap(left.ChargeFields, right.ChargeFields) &&
				axisOverlap(left.Broker, right.Broker) && axisOverlap(left.Market, right.Market) &&
				axisOverlap(left.ExecutionVenue, right.ExecutionVenue) && axisOverlap(left.InstrumentType, right.InstrumentType) &&
				axisOverlap(left.AccountType, right.AccountType) && axisOverlap(left.Side, right.Side) {
				return fmt.Errorf("broker_pricing predicate overlap: %s and %s", left.RowID, right.RowID)
			}
		}
	}
	return nil
}

func validateFXOverlaps(rows []FXPricingRow) error {
	for i := range rows {
		for j := i + 1; j < len(rows); j++ {
			left, right := rows[i], rows[j]
			if left.ComponentID == right.ComponentID && effectiveOverlap(left.ChargeFields, right.ChargeFields) &&
				axisOverlap(left.Broker, right.Broker) && axisOverlap(left.CurrencyPair, right.CurrencyPair) && axisOverlap(left.Direction, right.Direction) {
				return fmt.Errorf("fx_pricing predicate overlap: %s and %s", left.RowID, right.RowID)
			}
		}
	}
	return nil
}

func validateDescriptorOverlaps(rows []BrokerCostSourceRow) error {
	for i := range rows {
		for j := i + 1; j < len(rows); j++ {
			left, right := rows[i], rows[j]
			if !axisOverlap(left.Broker, right.Broker) || !axisOverlap(left.Market, right.Market) || left.Purpose != right.Purpose {
				continue
			}
			if left.Mode == "opaque_total" && right.Mode == "opaque_total" && left.CalculationUnit == right.CalculationUnit {
				return fmt.Errorf("broker_cost_sources opaque predicate overlap: %s and %s", left.RowID, right.RowID)
			}
			if left.Mode == "covered_components" && right.Mode == "covered_components" && intersects(left.CoveredComponents, right.CoveredComponents) {
				return fmt.Errorf("broker_cost_sources component predicate overlap: %s and %s", left.RowID, right.RowID)
			}
		}
	}
	return nil
}

func intersects(left, right []string) bool {
	set := make(map[string]struct{}, len(left))
	for _, value := range left {
		set[value] = struct{}{}
	}
	for _, value := range right {
		if _, ok := set[value]; ok {
			return true
		}
	}
	return false
}

func canonicalContract(contract Contract) ([]byte, error) {
	contract.canonical = nil
	contract.revision = ""
	sort.Slice(contract.Components, func(i, j int) bool { return contract.Components[i].ID < contract.Components[j].ID })
	sort.Slice(contract.MarketCharges, func(i, j int) bool { return contract.MarketCharges[i].RowID < contract.MarketCharges[j].RowID })
	sort.Slice(contract.BrokerPricing, func(i, j int) bool { return contract.BrokerPricing[i].RowID < contract.BrokerPricing[j].RowID })
	sort.Slice(contract.BrokerCostSource, func(i, j int) bool { return contract.BrokerCostSource[i].RowID < contract.BrokerCostSource[j].RowID })
	sort.Slice(contract.FXPricing, func(i, j int) bool { return contract.FXPricing[i].RowID < contract.FXPricing[j].RowID })
	payload, err := json.Marshal(contract)
	if err != nil {
		return nil, fmt.Errorf("pricing contract canonical encode: %w", err)
	}
	return payload, nil
}
