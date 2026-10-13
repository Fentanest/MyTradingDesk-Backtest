package pricing

import (
	"bytes"
	"encoding/json"
	"math/big"
	"os"
	"sort"
	"strings"
	"testing"
	"time"
)

const fixtureContractPath = "../../contracts/cost-pricing-defaults.json"

func TestCommittedContractExactDefaultsAndRegistry(t *testing.T) {
	contract, err := LoadFile(fixtureContractPath)
	if err != nil {
		t.Fatal(err)
	}
	if len(contract.Components) != 6 || len(contract.MarketCharges) != 9 || len(contract.BrokerPricing) != 20 || len(contract.BrokerCostSource) != 2 || len(contract.FXPricing) != 4 {
		t.Fatalf("contract cardinality components=%d market=%d broker=%d sources=%d fx=%d", len(contract.Components), len(contract.MarketCharges), len(contract.BrokerPricing), len(contract.BrokerCostSource), len(contract.FXPricing))
	}
	want := map[string]*string{
		"kis.kr.stock.krx":    decimalPointer("0.000140527"),
		"kis.kr.stock.nxt":    decimalPointer("0.000130527"),
		"kiwoom.kr.stock.krx": decimalPointer("0.00015"),
		"kiwoom.kr.stock.nxt": decimalPointer("0.000145"),
		"ls.kr.stock.krx":     decimalPointer("0.00015"),
		"ls.kr.stock.nxt":     decimalPointer("0.00014"),
		"toss.kr.stock.krx":   decimalPointer("0.00015"),
		"toss.kr.stock.nxt":   decimalPointer("0.00014"),
		"toss.kr.etf.krx":     nil,
		"ls.kr.etf.krx":       nil,
	}
	for rowID, expected := range want {
		row := brokerRow(t, contract, rowID)
		if !sameOptionalString(row.NotionalRate, expected) || row.EffectiveFrom != "2026-09-05" || row.Resolution != "unverified" || row.ResolverEligible {
			t.Fatalf("row %s = %#v", rowID, row)
		}
	}
	for _, rowID := range []string{"kr.kospi.transaction_tax", "kr.kosdaq.transaction_tax"} {
		row := marketRow(t, contract, rowID)
		if row.EffectiveFrom != "2026-01-02" || row.Resolution != "verified" || !row.ResolverEligible {
			t.Fatalf("tax row %s = %#v", rowID, row)
		}
	}
	if len(contract.Revision()) != 64 || len(contract.CanonicalJSON()) == 0 {
		t.Fatalf("revision=%q canonical=%d", contract.Revision(), len(contract.CanonicalJSON()))
	}
	if contract.Revision() != "3ddfc0eed188df6bfd6ff19c9aad36c7b95cf3a376240fc0a7fd5710f0e75631" {
		t.Fatalf("canonical pricing revision drifted: %s", contract.Revision())
	}
	t.Logf("canonical pricing revision=%s", contract.Revision())
}

func TestLoaderRejectsUnverifiedEligibleAndPredicateOverlap(t *testing.T) {
	assertMutatedContractRejected(t, func(root map[string]any) {
		row := root["broker_pricing"].([]any)[0].(map[string]any)
		row["resolver_eligible"] = true
	}, "unverified and resolver_eligible")

	assertMutatedContractRejected(t, func(root map[string]any) {
		rows := root["market_charges"].([]any)
		clone := cloneJSONMap(rows[0].(map[string]any))
		clone["row_id"] = "kr.etf.transaction_tax.overlap"
		root["market_charges"] = append(rows, clone)
	}, "predicate overlap")
}

func TestLoaderRejectsEffectiveRangeAndDescriptorUnion(t *testing.T) {
	assertMutatedContractRejected(t, func(root map[string]any) {
		row := root["market_charges"].([]any)[0].(map[string]any)
		row["effective_to"] = row["effective_from"]
	}, "invalid effective_to")

	assertMutatedContractRejected(t, func(root map[string]any) {
		row := root["broker_cost_sources"].([]any)[0].(map[string]any)
		row["covered_components"] = []any{"broker_commission"}
	}, "opaque_total union")

	assertMutatedContractRejected(t, func(root map[string]any) {
		row := root["broker_cost_sources"].([]any)[0].(map[string]any)
		delete(row, "opaque_replaces_unit")
		row["mode"] = ""
	}, "must select exactly one")
}

func TestLoaderRejectsRegistryMismatchAndDescriptorFieldsOnStaticRows(t *testing.T) {
	assertMutatedContractRejected(t, func(root map[string]any) {
		component := root["components"].([]any)[0].(map[string]any)
		component["owner_array"] = "market_charges"
	}, "owner_array")

	assertMutatedContractRejected(t, func(root map[string]any) {
		row := root["market_charges"].([]any)[0].(map[string]any)
		row["covered_components"] = []any{"broker_commission"}
	}, "unknown field")
}

func TestCanonicalRevisionIgnoresArraySerializationOrder(t *testing.T) {
	payload := fixtureBytes(t)
	left, err := Load(bytes.NewReader(payload))
	if err != nil {
		t.Fatal(err)
	}
	root := decodeRoot(t, payload)
	for _, key := range []string{"components", "market_charges", "broker_pricing", "broker_cost_sources", "fx_pricing"} {
		rows := root[key].([]any)
		for i, j := 0, len(rows)-1; i < j; i, j = i+1, j-1 {
			rows[i], rows[j] = rows[j], rows[i]
		}
	}
	reordered, _ := json.Marshal(root)
	right, err := Load(bytes.NewReader(reordered))
	if err != nil {
		t.Fatal(err)
	}
	if left.Revision() != right.Revision() || !bytes.Equal(left.CanonicalJSON(), right.CanonicalJSON()) {
		t.Fatalf("canonical revision drifted: %s != %s", left.Revision(), right.Revision())
	}
}

func TestResolverConservativeVenueUsesAmountMaxAndAllMarketCharges(t *testing.T) {
	contract := loadFixtureContract(t)
	assertRows := map[string]bool{"kis.kr.stock.krx": true, "kis.kr.stock.nxt": true}
	for index := range contract.BrokerPricing {
		if assertRows[contract.BrokerPricing[index].RowID] {
			contract.BrokerPricing[index].Resolution = "user_asserted"
			contract.BrokerPricing[index].ResolverEligible = true
		}
	}
	result, err := contract.Resolve(ResolveInput{
		Broker: "kis", Market: "KR", ListingBoard: "KOSPI", InstrumentType: "stock", AccountType: "bankis_direct",
		VenueAxis: "UN", Side: "sell", Currency: "KRW", Price: "100000", Quantity: "10", PurchaseAmount: "900000",
		CalculatedAt: time.Date(2026, 9, 5, 1, 0, 0, 0, time.UTC), ProjectionAsOf: time.Date(2026, 9, 5, 0, 59, 59, 0, time.UTC),
	})
	if err != nil {
		t.Fatal(err)
	}
	if result.Status != "available" || !result.ConservativeVenueAssumption || stringValue(result.TotalCost) != "2140" || stringValue(result.ProjectedAfterCostReturnPct) != "10.873333" {
		t.Fatalf("result=%#v", result)
	}
	if amountFor(result.Components, "broker_commission") != "140" || amountFor(result.Components, "kr_securities_transaction_tax") != "500" || amountFor(result.Components, "kr_rural_special_tax") != "1500" {
		t.Fatalf("components=%#v", result.Components)
	}
}

func TestResolverSingleEligibleVenueKeepsUnverifiedPeerUnavailable(t *testing.T) {
	contract := loadFixtureContract(t)
	row := brokerRow(t, contract, "kis.kr.stock.krx")
	row.Resolution = "user_asserted"
	row.ResolverEligible = true
	replaceBrokerRow(contract, row)
	result, err := contract.Resolve(ResolveInput{
		Broker: "kis", Market: "KR", ListingBoard: "KOSPI", InstrumentType: "stock", AccountType: "bankis_direct",
		VenueAxis: "UN", Side: "sell", Currency: "KRW", Price: "100000", Quantity: "10", PurchaseAmount: "900000",
		CalculatedAt: time.Date(2026, 9, 5, 1, 0, 0, 0, time.UTC), ProjectionAsOf: time.Date(2026, 9, 5, 1, 0, 0, 0, time.UTC),
	})
	if err != nil {
		t.Fatal(err)
	}
	if result.Status != "available" || result.AppliedVenue != "KRX" || result.MissingVenue != "NXT" || result.AssumptionKind != "single_venue" || result.TotalCost == nil || result.ProjectedAfterCostReturnPct == nil {
		t.Fatalf("result=%#v", result)
	}
}

func TestResolverUsesCalculatedAtMarketDateNotProjectionAsOf(t *testing.T) {
	contract := loadFixtureContract(t)
	row := brokerRow(t, contract, "kis.kr.stock.krx")
	row.EffectiveFrom = "2026-01-01"
	row.Resolution = "user_asserted"
	row.ResolverEligible = true
	replaceBrokerRow(contract, row)
	result, err := contract.Resolve(ResolveInput{
		Broker: "kis", Market: "KR", ListingBoard: "KOSPI", InstrumentType: "stock", AccountType: "bankis_direct",
		VenueAxis: "KRX", Side: "sell", Currency: "KRW", Price: "100000", Quantity: "10", PurchaseAmount: "900000",
		CalculatedAt:   time.Date(2026, 1, 1, 15, 10, 0, 0, time.UTC),
		ProjectionAsOf: time.Date(2025, 12, 31, 14, 59, 0, 0, time.UTC),
	})
	if err != nil || result.Status != "available" || amountFor(result.Components, "kr_securities_transaction_tax") != "500" {
		t.Fatalf("effective-date result=%#v err=%v", result, err)
	}
}

func TestResolverAddsSECAndTAFAndAppliesCapThenRounding(t *testing.T) {
	contract := loadFixtureContract(t)
	for index := range contract.BrokerPricing {
		if contract.BrokerPricing[index].RowID == "toss.us.stock" {
			contract.BrokerPricing[index].Resolution = "user_asserted"
			contract.BrokerPricing[index].ResolverEligible = true
		}
	}
	for index := range contract.MarketCharges {
		if contract.MarketCharges[index].RowID == "us.finra.taf" {
			contract.MarketCharges[index].Resolution = "user_asserted"
			contract.MarketCharges[index].ResolverEligible = true
		}
	}
	result, err := contract.Resolve(ResolveInput{
		Broker: "toss", Market: "US", ListingBoard: "any", InstrumentType: "stock", AccountType: "any",
		VenueAxis: "any", Side: "sell", Currency: "USD", Price: "100", Quantity: "100", PurchaseAmount: "9000",
		CalculatedAt: time.Date(2026, 9, 5, 15, 0, 0, 0, time.UTC), ProjectionAsOf: time.Date(2026, 9, 5, 14, 59, 59, 0, time.UTC),
	})
	if err != nil || result.Status != "available" || stringValue(result.TotalCost) != "10.23" {
		t.Fatalf("US result=%#v err=%v", result, err)
	}
	if amountFor(result.Components, "broker_commission") != "10.00" || amountFor(result.Components, "us_sec_section31") != "0.21" || amountFor(result.Components, "us_finra_taf") != "0.02" {
		t.Fatalf("US components=%#v", result.Components)
	}
	row := marketRow(t, contract, "us.finra.taf")
	charge, err := calculateCharge(row.ChargeFields, mustRat(t, "10000000"), mustRat(t, "100000"))
	if err != nil || formatCurrency(charge, "USD") != "9.79" {
		t.Fatalf("TAF cap=%v err=%v", charge, err)
	}
}

func TestResolverObservedCoverageAndOpaqueTotalPreventReaddition(t *testing.T) {
	contract := loadFixtureContract(t)
	now := time.Date(2026, 9, 5, 15, 0, 0, 0, time.UTC)
	base := ResolveInput{
		Broker: "toss", Market: "US", ListingBoard: "any", InstrumentType: "stock", AccountType: "any",
		VenueAxis: "any", Side: "sell", Currency: "USD", Price: "100", Quantity: "10", PurchaseAmount: "900",
		CalculatedAt: now, ProjectionAsOf: now,
	}
	opaque := "1.23"
	base.Observed = &ObservedCost{Mode: "opaque_total", OpaqueAmount: &opaque, CalculationUnit: "holding_liquidation", Currency: "USD", Price: "100", Quantity: "10", ObservedAt: now.Add(-time.Second)}
	result, err := contract.Resolve(base)
	if err != nil || result.Status != "available" || stringValue(result.TotalCost) != "1.23" || len(result.Components) != 1 {
		t.Fatalf("opaque result=%#v err=%v", result, err)
	}

	base.Observed = &ObservedCost{Mode: "covered_components", Currency: "USD", Price: "100", Quantity: "10", ObservedAt: now.Add(-time.Second), CoveredComponents: map[string]string{
		"broker_commission": "1", "us_sec_section31": "0.50", "us_finra_taf": "0.25",
	}}
	result, err = contract.Resolve(base)
	if err != nil || result.Status != "available" || stringValue(result.TotalCost) != "1.75" {
		t.Fatalf("covered result=%#v err=%v", result, err)
	}
	for _, component := range result.Components {
		if component.Status != "observed" || stringValue(component.Source) != "broker" {
			t.Fatalf("observed component=%#v", component)
		}
	}

	base.Observed.ObservedAt = now.Add(-31 * time.Second)
	result, err = contract.Resolve(base)
	if err != nil || result.Status != "unavailable" {
		t.Fatalf("stale broker projection kept priority: result=%#v err=%v", result, err)
	}
}

func TestResolverAccountCommissionSchedulePrecedesUnverifiedDefaults(t *testing.T) {
	contract := loadFixtureContract(t)
	start := "2026-01-01"
	result, err := contract.Resolve(ResolveInput{
		Broker: "toss", Market: "KR", ListingBoard: "KOSPI", InstrumentType: "stock", AccountType: "any",
		VenueAxis: "UN", Side: "sell", Currency: "KRW", Price: "100000", Quantity: "10", PurchaseAmount: "900000",
		CalculatedAt: time.Date(2026, 9, 5, 1, 0, 0, 0, time.UTC), ProjectionAsOf: time.Date(2026, 9, 5, 0, 59, 59, 0, time.UTC),
		ObservedCommission: &ObservedCommissionRate{Market: "KR", Rate: "0.0003", EffectiveFrom: &start, ObservedAt: time.Date(2026, 9, 5, 0, 0, 0, 0, time.UTC)},
	})
	if err != nil || result.Status != "available" || stringValue(result.TotalCost) != "2300" || amountFor(result.Components, "broker_commission") != "300" {
		t.Fatalf("observed commission result=%#v err=%v", result, err)
	}
	for _, component := range result.Components {
		if component.ComponentID == "broker_commission" && (component.Status != "observed" || stringValue(component.Source) != "broker") {
			t.Fatalf("commission source=%#v", component)
		}
	}
}

func TestResolverAddsFXOnlyWhenExplicitlyRequired(t *testing.T) {
	contract := loadFixtureContract(t)
	for index := range contract.BrokerPricing {
		if contract.BrokerPricing[index].RowID == "kis.kr.stock.krx" {
			contract.BrokerPricing[index].Resolution = "user_asserted"
			contract.BrokerPricing[index].ResolverEligible = true
		}
	}
	for index := range contract.FXPricing {
		if contract.FXPricing[index].RowID == "kis.fx.usdkrw" {
			rate := "0.001"
			contract.FXPricing[index].NotionalRate = &rate
			contract.FXPricing[index].Resolution = "user_asserted"
			contract.FXPricing[index].ResolverEligible = true
		}
	}
	base := ResolveInput{
		Broker: "kis", Market: "KR", ListingBoard: "KOSPI", InstrumentType: "stock", AccountType: "bankis_direct",
		VenueAxis: "KRX", Side: "sell", Currency: "KRW", Price: "100000", Quantity: "10", PurchaseAmount: "900000",
		CalculatedAt: time.Date(2026, 9, 5, 1, 0, 0, 0, time.UTC), ProjectionAsOf: time.Date(2026, 9, 5, 1, 0, 0, 0, time.UTC),
	}
	withoutFX, err := contract.Resolve(base)
	if err != nil || stringValue(withoutFX.TotalCost) != "2140" || amountFor(withoutFX.Components, "fx_conversion_cost") != "" {
		t.Fatalf("implicit FX result=%#v err=%v", withoutFX, err)
	}
	base.FXCurrencyPair = "USD/KRW"
	base.FXDirection = "sell_base"
	base.FXNotional = "1000000"
	withFX, err := contract.Resolve(base)
	if err != nil || stringValue(withFX.TotalCost) != "3140" || amountFor(withFX.Components, "fx_conversion_cost") != "1000" {
		t.Fatalf("explicit FX result=%#v err=%v", withFX, err)
	}
}

func TestResolverSingleCallP95Budget(t *testing.T) {
	contract := loadFixtureContract(t)
	for index := range contract.BrokerPricing {
		if contract.BrokerPricing[index].RowID == "kis.kr.stock.krx" {
			contract.BrokerPricing[index].Resolution = "user_asserted"
			contract.BrokerPricing[index].ResolverEligible = true
		}
	}
	input := ResolveInput{
		Broker: "kis", Market: "KR", ListingBoard: "KOSPI", InstrumentType: "stock", AccountType: "bankis_direct",
		VenueAxis: "KRX", Side: "sell", Currency: "KRW", Price: "100000", Quantity: "10", PurchaseAmount: "900000",
		CalculatedAt: time.Date(2026, 9, 5, 1, 0, 0, 0, time.UTC), ProjectionAsOf: time.Date(2026, 9, 5, 1, 0, 0, 0, time.UTC),
	}
	durations := make([]time.Duration, 1000)
	for index := range durations {
		started := time.Now()
		if _, err := contract.Resolve(input); err != nil {
			t.Fatal(err)
		}
		durations[index] = time.Since(started)
	}
	sort.Slice(durations, func(i, j int) bool { return durations[i] < durations[j] })
	p95 := durations[949]
	t.Logf("resolver single-call p95=%s over %d local fixture calls", p95, len(durations))
	if p95 > 5*time.Millisecond {
		t.Fatalf("resolver p95 %s exceeds 5ms local budget", p95)
	}
}

func loadFixtureContract(t *testing.T) *Contract {
	t.Helper()
	contract, err := LoadFile(fixtureContractPath)
	if err != nil {
		t.Fatal(err)
	}
	return contract
}

func fixtureBytes(t *testing.T) []byte {
	t.Helper()
	payload, err := os.ReadFile(fixtureContractPath)
	if err != nil {
		t.Fatal(err)
	}
	return payload
}

func decodeRoot(t *testing.T, payload []byte) map[string]any {
	t.Helper()
	decoder := json.NewDecoder(bytes.NewReader(payload))
	decoder.UseNumber()
	var root map[string]any
	if err := decoder.Decode(&root); err != nil {
		t.Fatal(err)
	}
	return root
}

func assertMutatedContractRejected(t *testing.T, mutate func(map[string]any), want string) {
	t.Helper()
	root := decodeRoot(t, fixtureBytes(t))
	mutate(root)
	payload, _ := json.Marshal(root)
	_, err := Load(bytes.NewReader(payload))
	if err == nil || !strings.Contains(err.Error(), want) {
		t.Fatalf("error=%v, want substring %q", err, want)
	}
}

func cloneJSONMap(in map[string]any) map[string]any {
	payload, _ := json.Marshal(in)
	var out map[string]any
	decoder := json.NewDecoder(bytes.NewReader(payload))
	decoder.UseNumber()
	_ = decoder.Decode(&out)
	return out
}

func brokerRow(t *testing.T, contract *Contract, rowID string) BrokerPricingRow {
	t.Helper()
	for _, row := range contract.BrokerPricing {
		if row.RowID == rowID {
			return row
		}
	}
	t.Fatalf("missing broker row %s", rowID)
	return BrokerPricingRow{}
}

func replaceBrokerRow(contract *Contract, replacement BrokerPricingRow) {
	for index := range contract.BrokerPricing {
		if contract.BrokerPricing[index].RowID == replacement.RowID {
			contract.BrokerPricing[index] = replacement
			return
		}
	}
}

func marketRow(t *testing.T, contract *Contract, rowID string) MarketChargeRow {
	t.Helper()
	for _, row := range contract.MarketCharges {
		if row.RowID == rowID {
			return row
		}
	}
	t.Fatalf("missing market row %s", rowID)
	return MarketChargeRow{}
}

func decimalPointer(value string) *string { return &value }

func sameOptionalString(left, right *string) bool {
	return (left == nil && right == nil) || (left != nil && right != nil && *left == *right)
}

func stringValue(value *string) string {
	if value == nil {
		return ""
	}
	return *value
}

func amountFor(components []ComponentResult, componentID string) string {
	for _, component := range components {
		if component.ComponentID == componentID {
			return stringValue(component.Amount)
		}
	}
	return ""
}

func mustRat(t *testing.T, value string) *big.Rat {
	t.Helper()
	parsed, err := parseNonNegativeDecimal(value)
	if err != nil {
		t.Fatal(err)
	}
	return parsed
}
