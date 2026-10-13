package portfolio

// U8/U12 share decimal metrics. Canonical models have already lost raw decimal
// precision in some broker adapters; FormatFloat('f',-1) is the explicit boundary,
// not a claim of recovering source precision. Every later product/sum is Rat.
// Source completeness, cash completeness and cost eligibility are independent.
import (
	"math/big"
	"strconv"
	"strings"
	"time"
)

type DecimalMetric struct {
	Amount *string `json:"amount"`
	Status string  `json:"status"`
	AsOf   *string `json:"as_of"`
	Basis  string  `json:"basis"`
}
type PercentMetric struct {
	ValuePct *string `json:"value_pct"`
	Status   string  `json:"status"`
	AsOf     *string `json:"as_of"`
	Basis    string  `json:"basis"`
}
type NativeTotal struct {
	ProjectedLiquidationCost    DecimalMetric `json:"projected_liquidation_cost"`
	Currency                    string        `json:"currency"`
	PurchaseAmount              DecimalMetric `json:"purchase_amount"`
	DisplayPurchaseAmount       DecimalMetric `json:"display_purchase_amount"`
	EvaluationAmount            DecimalMetric `json:"evaluation_amount"`
	CashAmount                  DecimalMetric `json:"cash_amount"`
	GrossProfitLoss             DecimalMetric `json:"gross_profit_loss"`
	GrossReturnPct              PercentMetric `json:"gross_return_pct"`
	ProjectedAfterCostReturnPct PercentMetric `json:"projected_after_cost_return_pct"`
}
type NativeHolding struct {
	DisplayPurchaseAmount DecimalMetric `json:"display_purchase_amount"`
	PurchaseAmount        DecimalMetric `json:"purchase_amount"`
	EvaluationAmount      DecimalMetric `json:"evaluation_amount"`
	GrossProfitLoss       DecimalMetric `json:"gross_profit_loss"`
	GrossReturnPct        PercentMetric `json:"gross_return_pct"`
}

func DecimalFromFloat(v float64) (*big.Rat, bool) {
	if !finite(v) {
		return nil, false
	}
	r, ok := new(big.Rat).SetString(strconv.FormatFloat(v, 'f', -1, 64))
	return r, ok
}
func CanonicalPurchase(h Holding) (*big.Rat, bool) {
	q, ok := DecimalFromFloat(h.Quantity)
	if !ok || q.Sign() < 0 {
		return nil, false
	}
	a, ok := DecimalFromFloat(h.AveragePrice)
	if !ok || a.Sign() <= 0 {
		return nil, false
	}
	return new(big.Rat).Mul(q, a), true
}

// ExactDecimal emits terminating rational amounts without currency rounding.
// Price/quantity/charges are decimal inputs and sums/products remain terminating.
func ExactDecimal(v *big.Rat) string {
	if v == nil {
		return ""
	}
	d := new(big.Int).Set(v.Denom())
	two, five := 0, 0
	zero := big.NewInt(0)
	for _, x := range []struct {
		base  int64
		count *int
	}{{2, &two}, {5, &five}} {
		for {
			q, r := new(big.Int), new(big.Int)
			q.QuoRem(d, big.NewInt(x.base), r)
			if r.Cmp(zero) != 0 {
				break
			}
			d = q
			*x.count++
		}
	}
	if d.Cmp(big.NewInt(1)) != 0 {
		return "" // AmountMetric fails closed for a non-terminating amount.
	}
	scale := two
	if five > scale {
		scale = five
	}
	s := v.FloatString(scale)
	if strings.Contains(s, ".") {
		s = strings.TrimRight(strings.TrimRight(s, "0"), ".")
	}
	return s
}
func metricAt(at time.Time) *string {
	if at.IsZero() {
		return nil
	}
	s := at.UTC().Format(time.RFC3339Nano)
	return &s
}
func AmountMetric(v *big.Rat, status, basis string, at time.Time) DecimalMetric {
	m := DecimalMetric{Status: status, Basis: basis, AsOf: metricAt(at)}
	if status == "available" && v != nil {
		s := ExactDecimal(v)
		if s == "" {
			m.Status = "unavailable"
		} else {
			m.Amount = &s
		}
	}
	return m
}
func ReturnMetric(profit, purchase *big.Rat, status, basis string, at time.Time) PercentMetric {
	m := PercentMetric{Status: status, Basis: basis, AsOf: metricAt(at)}
	if status == "available" && profit != nil && purchase != nil && purchase.Sign() > 0 {
		s := new(big.Rat).Mul(new(big.Rat).Quo(profit, purchase), big.NewRat(100, 1)).FloatString(12)
		m.ValuePct = &s
	} else if status == "available" {
		m.Status = "unavailable"
	}
	return m
}
func NativeHoldingValue(h Holding, price *big.Rat, at time.Time, basis string) NativeHolding {
	q, ok := CanonicalPurchase(h)
	qs := "available"
	if !ok {
		qs = "unavailable"
	}
	v := new(big.Rat)
	vs := "unavailable"
	qty, valid := DecimalFromFloat(h.Quantity)
	if valid && qty.Sign() >= 0 && price != nil && price.Sign() > 0 {
		v.Mul(qty, price)
		vs = "available"
	}
	gs := "unavailable"
	var g *big.Rat
	if qs == "available" && vs == "available" {
		g = new(big.Rat).Sub(v, q)
		gs = "available"
	}
	return NativeHolding{AmountMetric(q, qs, "quantity_average", at), AmountMetric(q, qs, "quantity_average", at), AmountMetric(v, vs, basis, at), AmountMetric(g, gs, "quantity_average;"+basis, at), ReturnMetric(g, q, gs, "quantity_average;"+basis, at)}
}
func NativeTotals(accounts []Account, unknownAccounts bool, at time.Time) []NativeTotal {
	out := []NativeTotal{}
	for _, currency := range []string{"KRW", "USD"} {
		purchase, evaluation, cash := new(big.Rat), new(big.Rat), new(big.Rat)
		ps, vs, cs := "available", "available", "available"
		cashBasis := ""
		if unknownAccounts {
			ps, vs, cs = "partial", "partial", "partial"
		}
		for _, a := range accounts {
			holdingsComplete, cashComplete := false, false
			for _, c := range a.NativeCoverage {
				if c.Currency == currency {
					holdingsComplete = c.HoldingsStatus == "complete"
					cashComplete = c.CashStatus == "complete"
					if cashBasis == "" {
						cashBasis = c.CashBasis
					} else if cashBasis != c.CashBasis {
						cashBasis = "mixed_native_cash_basis"
					}
				}
			}
			if !holdingsComplete {
				ps, vs = "partial", "partial"
			}
			if !cashComplete {
				cs = "partial"
			}
			seenCash := false
			for _, c := range a.Cash {
				if c.Currency == currency {
					v, ok := DecimalFromFloat(c.Amount)
					if !ok || seenCash {
						cs = "partial"
					} else {
						cash.Add(cash, v)
					}
					seenCash = true
				}
			}
			if cashComplete && !seenCash {
				cs = "partial"
			}
			seenHoldings := map[string]bool{}
			for _, h := range a.Holdings {
				if (h.Market != "kr" || h.Currency != "KRW") && (h.Market != "us" || h.Currency != "USD") {
					ps, vs = "partial", "partial"
					continue
				}
				if h.Currency != "KRW" && h.Currency != "USD" {
					ps, vs = "partial", "partial"
					continue
				}
				if h.Currency != currency {
					continue
				}
				// Validated currency bounds a duplicate's uncertainty. Unknown or
				// contradictory market/currency above still invalidates both totals.
				key := h.Market + "\x00" + h.Symbol
				if seenHoldings[key] {
					ps, vs = "partial", "partial"
				}
				seenHoldings[key] = true
				qty, ok := DecimalFromFloat(h.Quantity)
				if !ok || qty.Sign() < 0 {
					ps, vs = "partial", "partial"
					continue
				}
				if qty.Sign() == 0 {
					continue
				}
				q, ok := CanonicalPurchase(h)
				if !ok {
					ps = "partial"
				} else {
					purchase.Add(purchase, q)
				}
				price, ok := DecimalFromFloat(h.CurrentPrice)
				if !ok || price.Sign() <= 0 {
					vs = "partial"
				} else {
					evaluation.Add(evaluation, new(big.Rat).Mul(qty, price))
				}
			}
		}
		if len(accounts) == 0 {
			cs = "unavailable"
		}
		if cashBasis == "" {
			cashBasis = "cash_unverified"
		}
		gs := "available"
		if ps != "available" || vs != "available" {
			gs = "partial"
		}
		g := new(big.Rat).Sub(evaluation, purchase)
		q := AmountMetric(purchase, ps, "quantity_average", at)
		out = append(out, NativeTotal{AmountMetric(nil, "unavailable", "projection_required", at), currency, q, q, AmountMetric(evaluation, vs, "balance_price_vector", at), AmountMetric(cash, cs, cashBasis, at), AmountMetric(g, gs, "quantity_average;balance_price_vector", at), ReturnMetric(g, purchase, gs, "quantity_average;balance_price_vector", at), ReturnMetric(nil, nil, "unavailable", "projection_required", at)})
	}
	return out
}
