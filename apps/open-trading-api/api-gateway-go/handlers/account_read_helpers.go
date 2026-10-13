package handlers

import (
	"context"
	"fmt"
	"github.com/gofiber/fiber/v2"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/toss"
	"math"
	"net/http"
	"strconv"
	"strings"
)

func kisBalanceParams(acct, prod string) map[string]string {
	return map[string]string{
		"CANO":         acct,
		"ACNT_PRDT_CD": prod,
		// 2026-09-14 의미: N=KRX 정규장 종가, X=NXT, Y=KRX+NXT 통합시세.
		// 기존 조회 의미와 같은 N을 유지한다.
		"AFHR_FLPR_YN":          "N",
		"OFL_YN":                "",
		"INQR_DVSN":             "02",
		"UNPR_DVSN":             "01",
		"FUND_STTL_ICLD_YN":     "N",
		"FNCG_AMT_AUTO_RDPT_YN": "N",
		"PRCS_DVSN":             "01",
		"CTX_AREA_FK100":        "",
		"CTX_AREA_NK100":        "",
	}
}

func kiwoomNormalizeBalance(raw map[string]any) ([]fiber.Map, fiber.Map) {
	summarySource := firstObjectByKeys(raw, "acnt_evlt_remn_tot", "output", "data")
	if summarySource == nil {
		summarySource = raw
	}
	holdingsSource := firstArrayObjectsByKeys(raw, "acnt_evlt_remn_indv_tot", "output1", "items")
	holdings := make([]fiber.Map, 0, len(holdingsSource))
	for _, item := range holdingsSource {
		holdings = append(holdings, fiber.Map{
			"stock_code":    normalizeStockCode(mapFirstString(item, "stk_cd", "stock_code")),
			"stock_name":    mapFirstString(item, "stk_nm", "stock_name"),
			"quantity":      mapFirstInt(item, "rmnd_qty", "qty", "quantity"),
			"avg_price":     mapFirstInt(item, "pur_pric", "avg_price"),
			"current_price": mapFirstInt(item, "cur_prc", "current_price"),
			"eval_amount":   mapFirstInt(item, "evlt_amt", "eval_amount"),
			"profit_loss":   mapFirstInt(item, "evltv_prft", "profit_loss"),
			"profit_rate":   mapFirstFloat(item, "prft_rt", "profit_rate"),
		})
	}
	purchaseAmount := mapFirstInt(summarySource, "tot_pur_amt", "purchase_amount")
	evalAmount := mapFirstInt(summarySource, "tot_evlt_amt", "eval_amount")
	profitLoss := mapFirstInt(summarySource, "tot_evlt_pl", "profit_loss")
	return holdings, fiber.Map{
		"purchase_amount": purchaseAmount,
		"eval_amount":     evalAmount,
		"profit_loss":     profitLoss,
	}
}

func firstObjectByKeys(raw map[string]any, keys ...string) map[string]any {
	for _, key := range keys {
		if value, ok := raw[key]; ok {
			switch typed := value.(type) {
			case map[string]any:
				return typed
			case []any:
				if len(typed) == 0 {
					continue
				}
				if object, ok := typed[0].(map[string]any); ok {
					return object
				}
			}
		}
	}
	return nil
}

func firstArrayObjectsByKeys(raw map[string]any, keys ...string) []map[string]any {
	for _, key := range keys {
		if value, ok := raw[key]; ok {
			switch typed := value.(type) {
			case []any:
				rows := make([]map[string]any, 0, len(typed))
				for _, item := range typed {
					if object, ok := item.(map[string]any); ok {
						rows = append(rows, object)
					}
				}
				if len(rows) > 0 {
					return rows
				}
			case map[string]any:
				return []map[string]any{typed}
			}
		}
	}
	return nil
}

func mapFirstString(raw map[string]any, keys ...string) string {
	for _, key := range keys {
		if value, ok := raw[key]; ok {
			if text := kiwoomLooseString(value); text != "" {
				return text
			}
		}
	}
	return ""
}

func mapFirstInt(raw map[string]any, keys ...string) int64 {
	for _, key := range keys {
		if value, ok := raw[key]; ok {
			if parsed := kiwoomLooseInt(value); parsed != 0 {
				return parsed
			}
		}
	}
	return 0
}

func mapFirstFloat(raw map[string]any, keys ...string) float64 {
	for _, key := range keys {
		if value, ok := raw[key]; ok {
			if parsed := kiwoomLooseFloat(value); parsed != 0 {
				return parsed
			}
		}
	}
	return 0
}

func kiwoomLooseString(value any) string {
	switch typed := value.(type) {
	case string:
		return strings.TrimSpace(typed)
	case fmt.Stringer:
		return strings.TrimSpace(typed.String())
	case float64:
		if math.Mod(typed, 1) == 0 {
			return strconv.FormatInt(int64(typed), 10)
		}
		return strconv.FormatFloat(typed, 'f', -1, 64)
	case int:
		return strconv.Itoa(typed)
	case int64:
		return strconv.FormatInt(typed, 10)
	default:
		return ""
	}
}

func kiwoomLooseInt(value any) int64 {
	switch typed := value.(type) {
	case float64:
		return int64(typed)
	case int:
		return int64(typed)
	case int64:
		return typed
	case string:
		cleaned := strings.ReplaceAll(strings.TrimSpace(typed), ",", "")
		if cleaned == "" {
			return 0
		}
		parsed, _ := strconv.ParseInt(cleaned, 10, 64)
		return parsed
	default:
		return 0
	}
}

func kiwoomLooseFloat(value any) float64 {
	switch typed := value.(type) {
	case float64:
		return typed
	case int:
		return float64(typed)
	case int64:
		return float64(typed)
	case string:
		cleaned := strings.ReplaceAll(strings.TrimSpace(typed), ",", "")
		parsed, _ := strconv.ParseFloat(cleaned, 64)
		return parsed
	default:
		return 0
	}
}

func lsNormalizeBalance(raw map[string]any) ([]fiber.Map, fiber.Map) {
	summarySource := firstObjectByKeys(raw, "t0424OutBlock", "T0424OutBlock", "output", "data")
	if summarySource == nil {
		summarySource = raw
	}
	holdingsSource := firstArrayObjectsByKeys(raw, "t0424OutBlock1", "T0424OutBlock1", "output1", "items")
	holdings := make([]fiber.Map, 0, len(holdingsSource))
	for _, item := range holdingsSource {
		quantity := mapFirstInt(item, "janqty", "JanQty", "qty", "quantity")
		if quantity <= 0 {
			continue
		}
		holdings = append(holdings, fiber.Map{
			"stock_code":    normalizeStockCode(mapFirstString(item, "expcode", "ExpCode", "stock_code")),
			"stock_name":    mapFirstString(item, "hname", "Hname", "stock_name"),
			"quantity":      quantity,
			"avg_price":     mapFirstInt(item, "pamt", "Pamt", "avg_price"),
			"current_price": mapFirstInt(item, "price", "Price", "current_price"),
			"eval_amount":   mapFirstInt(item, "appamt", "AppAmt", "eval_amount"),
			"profit_loss":   mapFirstInt(item, "dtsunik", "Dtsunik", "profit_loss"),
			"profit_rate":   mapFirstFloat(item, "sunikrt", "SunikRt", "profit_rate"),
		})
	}
	purchaseAmount := mapFirstInt(summarySource, "mamt", "Mamt", "purchase_amount")
	evalAmount := mapFirstInt(summarySource, "tappamt", "TappAmt", "eval_amount")
	profitLoss := mapFirstInt(summarySource, "tdtsunik", "Tdtsunik", "profit_loss")
	summary := fiber.Map{
		"purchase_amount":       purchaseAmount,
		"eval_amount":           evalAmount,
		"profit_loss":           profitLoss,
		"profit_loss_formatted": formatSignedWon(profitLoss),
	}
	if deposit, state := portfolioCashValue(summarySource, "sunamt1", "Sunamt1"); state == portfolioCashActual {
		depositInt := int64(deposit)
		summary["deposit"] = depositInt
		summary["total_eval"] = depositInt + evalAmount
		summary["deposit_formatted"] = formatWon(depositInt)
		summary["total_eval_formatted"] = formatWon(depositInt + evalAmount)
	} else {
		summary["cash_state"] = string(state)
	}
	return holdings, summary
}

func overseasLooseFloat(value string) float64 {
	cleaned := strings.ReplaceAll(strings.TrimSpace(value), ",", "")
	parsed, _ := strconv.ParseFloat(cleaned, 64)
	return parsed
}

func kiwoomExchangeNameCode(value string) string {
	upper := strings.ToUpper(value)
	if strings.Contains(upper, "NYSE") || strings.Contains(upper, "뉴욕") {
		return "NYS"
	}
	if strings.Contains(upper, "AMEX") {
		return "AMS"
	}
	return "NAS"
}

func lsMarketExchange(value string) string {
	if value == "81" {
		return "NYS"
	}
	return "NAS"
}

func overseasAmount(raw map[string]any) float64 {
	if raw == nil {
		return 0
	}
	for _, key := range []string{"usd", "amount", "amountAfterCost"} {
		if hasValue(raw[key]) {
			return overseasLooseFloat(asString(raw[key]))
		}
	}
	return 0
}

func tossKRWBuyingPower(ctx context.Context, client *toss.Client, profile string) (int, error) {
	amount, err := tossBuyingPower(ctx, client, profile, "KRW")
	if err != nil {
		return 0, err
	}
	if amount > float64(int(^uint(0)>>1)) || math.Trunc(amount) != amount {
		return 0, fmt.Errorf("KRW buying power amount missing or invalid")
	}
	return int(amount), nil
}

func tossBuyingPower(ctx context.Context, client *toss.Client, profile, currency string) (float64, error) {
	_, raw, err := client.Call(ctx, profile, http.MethodGet, "/api/v1/buying-power?currency="+currency, nil, true)
	if err != nil {
		return 0, fmt.Errorf("%s buying power request failed", currency)
	}
	result := asMap(raw["result"])
	if !strings.EqualFold(asString(result["currency"]), currency) {
		return 0, fmt.Errorf("%s buying power currency missing or invalid", currency)
	}
	amount, state := portfolioCashValue(result, "cashBuyingPower")
	if state != portfolioCashActual || amount < 0 {
		return 0, fmt.Errorf("%s buying power amount missing or invalid", currency)
	}
	return amount, nil
}

func looksDomesticStockCode(code string) bool {
	if len(code) != 6 {
		return false
	}
	for _, ch := range code {
		if ch < '0' || ch > '9' {
			return false
		}
	}
	return true
}
