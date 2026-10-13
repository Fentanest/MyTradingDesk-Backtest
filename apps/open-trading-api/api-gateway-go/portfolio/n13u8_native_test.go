package portfolio

// Real normalized inputs establish decimal/coverage boundaries. Broker totals
// are references; they cannot substitute for the common quantity-average basis.
import (
	"math"
	"math/big"
	"testing"
	"time"
)

func n13NativeAccount(holdings ...Holding) Account {
	return Account{Broker: "fixture", AccountRef: "acct_abcdefghijklmnopqrstuvwx", AsOf: time.Date(2026, 9, 2, 20, 11, 0, 0, time.UTC), Holdings: holdings, Cash: []CashBalance{{Currency: "KRW", Amount: 0}, {Currency: "USD", Amount: 0}}, NativeCoverage: []NativeSourceCoverage{{Currency: "KRW", HoldingsStatus: "complete", CashStatus: "complete", CashBasis: "source_d2"}, {Currency: "USD", HoldingsStatus: "complete", CashStatus: "complete", CashBasis: "source_d0"}}}
}
func TestN13U8NativeDecimalWeightedAndBrokerReference(t *testing.T) {
	a := n13NativeAccount(Holding{Market: "us", Symbol: "A", Currency: "USD", Quantity: 1, AveragePrice: 100, CurrentPrice: 110, PurchaseAmount: 555}, Holding{Market: "us", Symbol: "B", Currency: "USD", Quantity: 1, AveragePrice: 900, CurrentPrice: 900, PurchaseAmount: 999})
	totals := NativeTotals([]Account{a}, false, a.AsOf)
	usd := totals[1]
	if *usd.PurchaseAmount.Amount != "1000" || *usd.EvaluationAmount.Amount != "1010" || *usd.GrossReturnPct.ValuePct != "1.000000000000" {
		t.Fatal(usd)
	}
	ref := "100.01"
	h := Holding{Currency: "USD", Quantity: 3, AveragePrice: 33.33, BrokerPurchaseAmount: &ref, PurchaseAmount: 100.01}
	v := NativeHoldingValue(h, big.NewRat(35, 1), a.AsOf, "fixture")
	if *v.PurchaseAmount.Amount != "99.99" || *v.EvaluationAmount.Amount != "105" || *v.GrossProfitLoss.Amount != "5.01" {
		t.Fatal(v)
	}
}
func TestN13U8NativePartialUnknownCashAndEmpty(t *testing.T) {
	a := n13NativeAccount()
	zero := NativeTotals([]Account{a}, false, a.AsOf)
	for _, v := range zero {
		if v.PurchaseAmount.Amount == nil || *v.PurchaseAmount.Amount != "0" || v.GrossReturnPct.ValuePct != nil {
			t.Fatal(v)
		}
	}
	a.NativeCoverage[1].CashStatus = "unavailable"
	a.Cash = a.Cash[:1]
	v := NativeTotals([]Account{a}, false, a.AsOf)[1]
	if v.CashAmount.Amount != nil || v.PurchaseAmount.Amount == nil || *v.PurchaseAmount.Amount != "0" {
		t.Fatal(v)
	}
	for _, h := range []Holding{{Currency: "", Quantity: 1, AveragePrice: 10, CurrentPrice: 11}, {Currency: "USD", Quantity: -1, AveragePrice: 10, CurrentPrice: 11}, {Currency: "USD", Quantity: 1, AveragePrice: math.NaN(), CurrentPrice: 11}} {
		a.Holdings = []Holding{h}
		v = NativeTotals([]Account{a}, false, a.AsOf)[1]
		if v.PurchaseAmount.Amount != nil || v.PurchaseAmount.Status != "partial" {
			t.Fatal(v)
		}
	}
	a = n13NativeAccount()
	a.NativeCoverage = nil
	if NativeTotals([]Account{a}, false, a.AsOf)[0].PurchaseAmount.Amount != nil {
		t.Fatal("old cache promoted to empty")
	}
	a = n13NativeAccount()
	if NativeTotals([]Account{a}, true, a.AsOf)[0].PurchaseAmount.Amount != nil {
		t.Fatal("failed registered source dropped")
	}
}
