package handlers

// Kiwoom portfolio transaction boundary.
//
// Workbook evidence rejects adding guessed date fields to ka10076: its official
// request has stk_cd/qry_tp/sell_tp/ord_no/stex_tp only. Period history and TWR
// cash flows therefore use kt00015, whose official required body is
// strt_dt/end_dt/tp/gds_tp/dmst_stex_tp. Trades, dividends, fees, tax, and FX
// remain transactions but never become external cash flows.
// N4-ETF preserves kt00015.txon_base_pric verbatim in daily_full transactions.
// Receipt time is UTC evidence metadata, not the effective tax-basis time;
// numeric ledger helpers and inferring missing acquisition lots are rejected.

import (
	"context"
	"fmt"
	"strconv"
	"strings"
	"time"

	"github.com/gofiber/fiber/v2"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/kiwoom"
	portfoliomodel "github.com/koreainvestment/open-trading-api/api-gateway-go/portfolio"
)

func fetchKiwoomLedgerPages(ctx context.Context, client *kiwoom.Client, profile string, body map[string]any) (map[string]any, error) {
	if client == nil {
		return nil, fmt.Errorf("kiwoom client unavailable")
	}
	merged := map[string]any{"trst_ovrl_trde_prps_array": []any{}}
	nextKey := ""
	for page := 0; page < 100; page++ {
		_, raw, continuation, err := client.CallWithContinuation(ctx, profile, "/api/dostk/acnt", "kt00015", body, nextKey)
		if err != nil {
			return nil, err
		}
		rows, ok := raw["trst_ovrl_trde_prps_array"].([]any)
		if !ok {
			return nil, fmt.Errorf("kiwoom kt00015 rows unavailable")
		}
		merged["trst_ovrl_trde_prps_array"] = append(merged["trst_ovrl_trde_prps_array"].([]any), rows...)
		if !continuation.More {
			return merged, nil
		}
		if continuation.NextKey == "" || continuation.NextKey == nextKey {
			return nil, fmt.Errorf("kiwoom kt00015 invalid continuation")
		}
		nextKey = continuation.NextKey
	}
	return nil, fmt.Errorf("kiwoom kt00015 exceeded 100 continuation pages")
}

func kiwoomLedgerRequest(startDate, endDate string) map[string]any {
	return map[string]any{
		"strt_dt": startDate, "end_dt": endDate, "tp": "0", "stk_cd": "",
		"crnc_cd": "", "gds_tp": "0", "frgn_stex_code": "",
		"dmst_stex_tp": "%", "qry_sort_tp": "1",
	}
}

func kiwoomHistoryRequest(startDate, endDate string) (string, map[string]any) {
	if startDate != "" {
		return "kt00015", kiwoomLedgerRequest(startDate, endDate)
	}
	return "ka10076", map[string]any{"qry_tp": "0", "sell_tp": "0", "stex_tp": "0", "stk_cd": "", "ord_no": ""}
}

func kiwoomNormalizeTransactions(raw map[string]any) ([]portfoliomodel.Transaction, []portfoliomodel.CashFlow) {
	return kiwoomNormalizeTransactionsAt(raw, time.Now().UTC())
}

func kiwoomNormalizeTransactionsAt(raw map[string]any, receivedAt time.Time) ([]portfoliomodel.Transaction, []portfoliomodel.CashFlow) {
	rows := firstArrayObjectsByKeys(raw, "trst_ovrl_trde_prps_array")
	transactions := make([]portfoliomodel.Transaction, 0, len(rows))
	flows := make([]portfoliomodel.CashFlow, 0)
	for _, row := range rows {
		description := mapFirstString(row, "rmrk_nm", "trde_kind_nm")
		ioName := strings.TrimSpace(mapFirstString(row, "io_tp_nm"))
		amount := kiwoomLedgerNumber(row["exct_amt"])
		occurredAt := kiwoomLedgerTime(mapFirstString(row, "trde_dt"), mapFirstString(row, "proc_tm"))
		kind := kiwoomTransactionKind(description, ioName, mapFirstString(row, "trde_ocr_tp"))
		transaction := portfoliomodel.Transaction{
			ID: mapFirstString(row, "trde_no"), OccurredAt: occurredAt, Kind: kind,
			Description: description, Currency: firstNonEmptyString(mapFirstString(row, "crnc_cd"), "KRW"),
			Amount: amount, Symbol: normalizeStockCode(mapFirstString(row, "stk_cd")),
			Quantity: kiwoomLedgerNumber(row["trde_qty_jwa_cnt"]), UnitPrice: kiwoomLedgerNumber(row["trde_unit"]),
			TaxBasisEvidence: portfoliomodel.PreserveRawTaxEvidence("kiwoom", "kt00015", "txon_base_pric", row, receivedAt),
		}
		if total := absFloat(kiwoomLedgerNumber(row["tax_sum_cmsn"])); total != 0 {
			// Workbook fixture shows tax_sum_cmsn equals cmsn on a buy row. It is
			// therefore an opaque total, not a tax component to add to cmsn.
			transaction.CostTotal = total
			transaction.CostMode = "opaque_total"
		} else if commission := absFloat(kiwoomLedgerNumber(row["cmsn"])); commission != 0 {
			transaction.Fee = commission
			transaction.CostMode = "component"
		}
		if direction := kiwoomExternalCashFlowDirection(kind, description, ioName, mapFirstString(row, "trde_ocr_tp")); direction != "" {
			transaction.External = true
			flows = append(flows, portfoliomodel.CashFlow{
				TransactionID: transaction.ID, OccurredAt: occurredAt, Direction: direction,
				Currency: transaction.Currency, Amount: absFloat(amount),
			})
		}
		transactions = append(transactions, transaction)
	}
	return transactions, flows
}

func kiwoomTransactionKind(description, ioName, occurrenceType string) string {
	combined := description + " " + ioName
	switch {
	case strings.Contains(combined, "배당"):
		return "dividend"
	case strings.Contains(combined, "수수료"):
		return "fee"
	case strings.Contains(combined, "세금"):
		return "tax"
	case strings.Contains(combined, "환전") || strings.Contains(combined, "외화매수") || strings.Contains(combined, "외화매도"):
		return "fx"
	case strings.Contains(combined, "매수") || strings.Contains(combined, "매도") || occurrenceType != "1":
		return "trade"
	case strings.Contains(combined, "입금"):
		return "deposit"
	case strings.Contains(combined, "출금"):
		return "withdrawal"
	default:
		return "other"
	}
}

func kiwoomExternalCashFlowDirection(kind, description, ioName, occurrenceType string) string {
	if occurrenceType != "1" || kind == "dividend" || kind == "fee" || kind == "tax" || kind == "trade" || kind == "fx" {
		return ""
	}
	combined := description + " " + ioName
	if strings.Contains(combined, "입금") {
		return "deposit"
	}
	if strings.Contains(combined, "출금") {
		return "withdrawal"
	}
	return ""
}

func kiwoomLedgerTime(date, clock string) time.Time {
	date = strings.TrimSpace(date)
	clock = strings.ReplaceAll(strings.TrimSpace(clock), ":", "")
	if len(clock) != 6 {
		clock = "000000"
	}
	parsed, err := time.ParseInLocation("20060102150405", date+clock, kstZone)
	if err != nil {
		return time.Time{}
	}
	return parsed
}

func kiwoomLedgerNumber(value any) float64 {
	raw := strings.ReplaceAll(strings.TrimSpace(fmt.Sprintf("%v", value)), ",", "")
	if raw == "" || raw == "<nil>" {
		return 0
	}
	parsed, _ := strconv.ParseFloat(raw, 64)
	return parsed
}

func absFloat(value float64) float64 {
	if value < 0 {
		return -value
	}
	return value
}

// kt00015 trade rows can back the period history route because they carry the
// requested date range. They are deliberately not treated as cash flows.
func kiwoomNormalizeLedgerOrders(raw map[string]any) []fiber.Map {
	transactions, _ := kiwoomNormalizeTransactions(raw)
	orders := make([]fiber.Map, 0, len(transactions))
	for _, transaction := range transactions {
		if transaction.Kind != "trade" || transaction.Symbol == "" {
			continue
		}
		orders = append(orders, fiber.Map{
			"order_no": transaction.ID, "stock_code": transaction.Symbol,
			"order_type": transaction.Description, "order_qty": transaction.Quantity,
			"order_price": transaction.UnitPrice, "filled_qty": transaction.Quantity,
			"unfilled_qty": 0, "avg_price": transaction.UnitPrice,
			"filled_amount": absFloat(transaction.Amount), "order_time": transaction.OccurredAt.In(kstZone).Format("150405"),
			"order_date": transaction.OccurredAt.In(kstZone).Format("20060102"), "status": "체결",
		})
	}
	return orders
}
