package pricing

// Synthetic policy regression inputs, never evidence of tax eligibility or fees.
import (
	"encoding/json"
	"os"
	"path/filepath"
	"testing"
	"time"
)

func n4ETFInput() ResolveInput {
	now := time.Date(2026, 9, 9, 1, 0, 0, 0, time.UTC)
	return ResolveInput{Broker: "toss", Market: "KR", ListingBoard: "KOSPI", InstrumentType: "ETF", AccountType: "any", VenueAxis: "KRX", Side: "sell", Currency: "KRW", Price: "11000", Quantity: "10", PurchaseAmount: "100000", CalculatedAt: now, ProjectionAsOf: now}
}
func assertN4ETFBlocked(t *testing.T, contract *Contract, input ResolveInput) {
	t.Helper()
	result, err := contract.Resolve(input)
	if err != nil || result.Status != "unavailable" || result.Reason != "etf_tax_evidence_unavailable" || result.TotalCost != nil || result.ProjectedAfterCostReturnPct != nil || result.Components == nil || len(result.Components) != 0 {
		t.Fatalf("BLOCK violated: %#v err=%v", result, err)
	}
	raw, _ := json.Marshal(result)
	t.Logf("%s", raw)
}
func TestN4ETFComponentGate(t *testing.T) {
	for _, venue := range []string{"KRX", "UN"} {
		for _, mode := range []string{"unverified", "static_eligible", "observed_commission", "covered_commission"} {
			t.Run(venue+"/"+mode, func(t *testing.T) {
				contract := loadFixtureContract(t)
				input := n4ETFInput()
				input.VenueAxis = venue
				switch mode {
				case "static_eligible":
					for i := range contract.BrokerPricing {
						row := &contract.BrokerPricing[i]
						if row.Broker == "toss" && row.Market == "KR" && row.InstrumentType == "ETF" {
							row.NotionalRate = decimalPointer("0.0003")
							row.Resolution = "user_asserted"
							row.ResolverEligible = true
						}
					}
				case "observed_commission":
					input.ObservedCommission = &ObservedCommissionRate{Market: "KR", Rate: "0.0003", ObservedAt: input.CalculatedAt}
				case "covered_commission":
					input.Observed = &ObservedCost{Mode: "covered_components", CoveredComponents: map[string]string{"broker_commission": "33"}, Currency: "KRW", Price: input.Price, Quantity: input.Quantity, ObservedAt: input.CalculatedAt}
				}
				// Neither tax classification nor acquisition basis is an accepted input.
				assertN4ETFBlocked(t, contract, input)
			})
		}
	}
}
func TestN4ETFOpaqueEligibilityAndStructuralPrecedence(t *testing.T) {
	contract := loadFixtureContract(t)
	for _, name := range []string{"valid", "ttl_equal", "currency", "price", "quantity", "expired", "future", "missing_time", "missing_amount"} {
		t.Run(name, func(t *testing.T) {
			input := n4ETFInput()
			amount := "100"
			input.Observed = &ObservedCost{Mode: "opaque_total", OpaqueAmount: &amount, CalculationUnit: "holding_liquidation", Currency: "KRW", Price: input.Price, Quantity: input.Quantity, ObservedAt: input.CalculatedAt}
			switch name {
			case "ttl_equal":
				input.Observed.ObservedAt = input.CalculatedAt.Add(-time.Duration(contract.RuntimePolicy.BrokerProjectionTTLSeconds) * time.Second)
			case "currency":
				input.Observed.Currency = "USD"
			case "price":
				input.Observed.Price = "11001"
			case "quantity":
				input.Observed.Quantity = "11"
			case "expired":
				input.Observed.ObservedAt = input.CalculatedAt.Add(-time.Duration(contract.RuntimePolicy.BrokerProjectionTTLSeconds)*time.Second - time.Nanosecond)
			case "future":
				input.Observed.ObservedAt = input.CalculatedAt.Add(time.Nanosecond)
			case "missing_time":
				input.Observed.ObservedAt = time.Time{}
			case "missing_amount":
				input.Observed.OpaqueAmount = nil
			}
			if name != "valid" && name != "ttl_equal" {
				assertN4ETFBlocked(t, contract, input)
				return
			}
			result, err := contract.Resolve(input)
			if err != nil || result.Status != "available" || stringValue(result.TotalCost) != "100" || stringValue(result.ProjectedAfterCostReturnPct) != "9.900000" || len(result.Components) != 1 || result.Components[0].ComponentID != "opaque_total" {
				t.Fatalf("opaque drift: %#v %v", result, err)
			}
		})
	}
	for _, instrument := range []string{"ETF", "ETN"} {
		input := n4ETFInput()
		input.InstrumentType = instrument
		input.VenueAxis = "NXT"
		_, err := contract.Resolve(input)
		if err == nil || err.Error() != "ETF/ETN cannot use NXT" {
			t.Fatalf("structural error=%v", err)
		}
	}
	for _, name := range []string{"price", "quantity", "purchase", "time"} {
		input := n4ETFInput()
		switch name {
		case "price":
			input.Price = "0"
		case "quantity":
			input.Quantity = "bad"
		case "purchase":
			input.PurchaseAmount = "-1"
		case "time":
			input.CalculatedAt = time.Time{}
		}
		if _, err := contract.Resolve(input); err == nil {
			t.Fatalf("%s validation bypassed", name)
		}
	}
	for _, instrument := range []string{"stock", "ETN"} {
		input := n4ETFInput()
		input.InstrumentType = instrument
		result, err := contract.Resolve(input)
		if err != nil || result.Reason == "etf_tax_evidence_unavailable" {
			t.Fatalf("KR %s policy expanded: %#v %v", instrument, result, err)
		}
	}
	input := n4ETFInput()
	input.Market = "US"
	input.Currency = "USD"
	input.VenueAxis = "any"
	input.ListingBoard = "any"
	result, err := contract.Resolve(input)
	if err != nil || result.Reason == "etf_tax_evidence_unavailable" {
		t.Fatalf("US ETF policy expanded: %#v %v", result, err)
	}
}
func TestN4ETFPolicyRevisionPreservesOverlayAndFingerprint(t *testing.T) {
	contract := loadFixtureContract(t)
	store := newFixtureStore(t, contract, bytesOf('n'))
	store.SetKnownAccounts(map[string]string{fixtureAccountRef: "kiwoom"})
	if _, err := store.SavePatch(fixtureAccountRef, "kiwoom", "kiwoom.kr.stock.krx", map[string]string{"/notional_rate": "0.0003"}); err != nil {
		t.Fatal(err)
	}
	fingerprintPath := filepath.Join(store.root, keyFingerprintFilename)
	before, err := os.ReadFile(fingerprintPath)
	if err != nil {
		t.Fatal(err)
	}
	overlay, _, err := store.Read(fixtureAccountRef)
	if err != nil {
		t.Fatal(err)
	}
	payload, err := canonicalOverlay(overlay)
	if err != nil {
		t.Fatal(err)
	}
	revision, err := store.Revision(fixtureAccountRef)
	if err != nil {
		t.Fatal(err)
	}
	if revision != pricingPolicyRevision(contract.CanonicalJSON(), payload, taxGatePolicyRevision) || revision == pricingPolicyRevision(contract.CanonicalJSON(), payload, "synthetic-next-policy") {
		t.Fatal("policy revision not versioned")
	}
	for i := 0; i < 3; i++ {
		next, err := store.Revision(fixtureAccountRef)
		if err != nil || next != revision {
			t.Fatalf("unstable revision %s %v", next, err)
		}
	}
	after, err := os.ReadFile(fingerprintPath)
	if err != nil || string(before) != string(after) {
		t.Fatal("policy revision changed HMAC fingerprint")
	}
	resolved, _, err := store.ResolvedContract(fixtureAccountRef)
	if err != nil || stringValue(brokerRow(t, resolved, "kiwoom.kr.stock.krx").NotionalRate) != "0.0003" {
		t.Fatal("old overlay no longer resolves")
	}
}
