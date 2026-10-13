package pricing

// U3 selected-venue truth table; actual resolver and unchanged component gates.
import (
	"crypto/sha256"
	"encoding/hex"
	"testing"
	"time"
)

func TestN13U3SingleVenueSymmetric(t *testing.T) {
	for _, venue := range []string{"krx", "nxt"} {
		t.Run(venue, func(t *testing.T) {
			c := loadFixtureContract(t)
			r := brokerRow(t, c, "kis.kr.stock."+venue)
			r.Resolution = "user_asserted"
			r.ResolverEligible = true
			replaceBrokerRow(c, r)
			result, err := c.Resolve(ResolveInput{Broker: "kis", Market: "KR", ListingBoard: "KOSPI", InstrumentType: "stock", AccountType: "bankis_direct", VenueAxis: "UN", Side: "sell", Currency: "KRW", Price: "100000", Quantity: "10", PurchaseAmount: "900000", CalculatedAt: time.Date(2026, 9, 5, 1, 0, 0, 0, time.UTC), ProjectionAsOf: time.Date(2026, 9, 5, 1, 0, 0, 0, time.UTC)})
			if err != nil || result.Status != "available" || result.ConservativeVenueAssumption {
				t.Fatalf("single eligible venue rejected: %+v err=%v", result, err)
			}
		})
	}
}

func TestN13U3PairMaximumTieAndMissingMetadata(t *testing.T) {
	for _, tc := range []struct{ name, krx, nxt, venue, missing, assumption, status string }{
		{"tie", "0.001", "0.001", "KRX", "", "conservative_max", "available"},
		{"nxt_max", "0.001", "0.002", "NXT", "", "conservative_max", "available"},
		{"krx_only", "0.001", "", "KRX", "NXT", "single_venue", "available"},
		{"nxt_only", "", "0.001", "NXT", "KRX", "single_venue", "available"},
		{"neither", "", "", "", "", "", "unavailable"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			c := loadFixtureContract(t)
			for _, v := range []struct{ venue, rate string }{{"krx", tc.krx}, {"nxt", tc.nxt}} {
				r := brokerRow(t, c, "kis.kr.stock."+v.venue)
				r.ResolverEligible = v.rate != ""
				if v.rate != "" {
					r.NotionalRate = &v.rate
					r.Rules = nil
					r.Fixed = nil
					r.PerShare = nil
					r.Resolution = "user_asserted"
				}
				replaceBrokerRow(c, r)
			}
			at := time.Date(2026, 9, 5, 1, 0, 0, 0, time.UTC)
			out, e := c.Resolve(ResolveInput{Broker: "kis", Market: "KR", ListingBoard: "KOSPI", InstrumentType: "stock", AccountType: "bankis_direct", VenueAxis: "UN", Side: "sell", Currency: "KRW", Price: "100000", Quantity: "10", PurchaseAmount: "900000", CalculatedAt: at, ProjectionAsOf: at})
			if e != nil || out.Status != tc.status || out.AppliedVenue != tc.venue || out.MissingVenue != tc.missing || out.AssumptionKind != tc.assumption {
				t.Fatal(out, e)
			}
			if tc.missing != "" && out.MissingVenueReason != "commission_not_eligible" {
				t.Fatal(out)
			}
			if (out.TotalCost == nil) != (tc.status != "available") {
				t.Fatal(out)
			}
		})
	}
}
func TestN13U3SingleVenueDoesNotRelaxOtherComponentOrEffectiveDate(t *testing.T) {
	c := loadFixtureContract(t)
	r := brokerRow(t, c, "kis.kr.stock.nxt")
	r.ResolverEligible = true
	r.Resolution = "user_asserted"
	replaceBrokerRow(c, r)
	at := time.Date(2026, 9, 5, 1, 0, 0, 0, time.UTC)
	input := ResolveInput{Broker: "kis", Market: "KR", ListingBoard: "KOSPI", InstrumentType: "stock", AccountType: "bankis_direct", VenueAxis: "UN", Side: "sell", Currency: "KRW", Price: "100000", Quantity: "10", PurchaseAmount: "900000", CalculatedAt: at, ProjectionAsOf: at}
	for i := range c.MarketCharges {
		if c.MarketCharges[i].Market == "KR" {
			c.MarketCharges[i].ResolverEligible = false
		}
	}
	out, e := c.Resolve(input)
	if e != nil || out.Status != "unavailable" || out.TotalCost != nil || out.ProjectedAfterCostReturnPct != nil {
		t.Fatal(out, e)
	}
	c = loadFixtureContract(t)
	r = brokerRow(t, c, "kis.kr.stock.nxt")
	r.ResolverEligible = true
	r.Resolution = "user_asserted"
	past := "2026-09-05"
	r.EffectiveTo = &past
	replaceBrokerRow(c, r)
	out, e = c.Resolve(input)
	if e != nil || out.Status != "unavailable" {
		t.Fatal(out, e)
	}
}

func TestN13U3PolicyChangeInvalidatesOldRevision(t *testing.T) {
	c := loadFixtureContract(t)
	store := newFixtureStore(t, c, bytesOf('p'))
	store.SetKnownAccounts(map[string]string{fixtureAccountRef: "kiwoom"})
	overlay, _, e := store.Read(fixtureAccountRef)
	if e != nil {
		t.Fatal(e)
	}
	payload, e := canonicalOverlay(overlay)
	if e != nil {
		t.Fatal(e)
	}
	// Exact former policy inputs, before U3/quantity-average binding was added.
	old := sha256.New()
	old.Write(c.CanonicalJSON())
	old.Write([]byte{0})
	old.Write(payload)
	old.Write([]byte("\x00tax_gate_policy_revision\x00"))
	old.Write([]byte(taxGatePolicyRevision))
	revision, e := store.Revision(fixtureAccountRef)
	if e != nil || revision == hex.EncodeToString(old.Sum(nil)) {
		t.Fatal(revision, e)
	}
	again, e := store.Revision(fixtureAccountRef)
	if e != nil || again != revision {
		t.Fatal(again, e)
	}
}
