package handlers

import (
	"encoding/json"
	"fmt"
	"github.com/gofiber/fiber/v2"
	"math"
	"net/http"
	"sort"
	"strconv"
	"strings"
)

func successEnvelope(trID string, data any) fiber.Map {
	return fiber.Map{
		"status":   "success",
		"tr_id":    trID,
		"data":     data,
		"warnings": []string{},
	}
}

// fetchKISPagedPayload runs one page of the KIS paged-proxy pipeline
// (CallWithHeaders → describeKISError → parseKISBody → ensureKISResult) that the
// index/time-series proxies re-inlined verbatim. On failure it writes the 502
// errJSON response itself and returns ok=false; callers must `return err`
// unchanged (err is errJSON's return value, so the response semantics stay
// byte-identical to the inlined version).
func fetchKISPagedPayload(
	d *Deps,
	c *fiber.Ctx,
	apiURL string,
	trID string,
	params map[string]string,
	pageHeaders map[string]string,
) (map[string]any, http.Header, bool, error) {
	raw, responseHeaders, err := d.KIS.CallWithHeaders(
		manualKISContext(c),
		user(c),
		mode(c),
		fiber.MethodGet,
		apiURL,
		trID,
		params,
		nil,
		pageHeaders,
	)
	if err != nil {
		return nil, nil, false, errJSON(c, fiber.StatusBadGateway, describeKISError(err, raw))
	}

	payload, err := parseKISBody(raw)
	if err != nil {
		return nil, nil, false, errJSON(c, fiber.StatusBadGateway, err.Error())
	}
	if err := ensureKISResult(payload); err != nil {
		return nil, nil, false, errJSON(c, fiber.StatusBadGateway, err.Error())
	}
	return payload, responseHeaders, true, nil
}

func describeKISError(err error, raw []byte) string {
	base := strings.TrimSpace(err.Error())
	if len(raw) == 0 {
		return base
	}

	doc, parseErr := parseKISBody(raw)
	if parseErr != nil {
		return base
	}

	message := asString(doc["msg1"])
	if message == "" {
		message = asString(doc["message"])
	}
	if message == "" {
		return base
	}

	details := make([]string, 0, 3)
	if strings.HasPrefix(base, "kis status ") {
		details = append(details, "HTTP "+strings.TrimPrefix(base, "kis status "))
	} else if base != "" && !strings.EqualFold(base, message) {
		details = append(details, base)
	}

	if msgCode := asString(doc["msg_cd"]); msgCode != "" {
		details = append(details, "msg_cd="+msgCode)
	}
	if rtCode := asString(doc["rt_cd"]); rtCode != "" {
		details = append(details, "rt_cd="+rtCode)
	}

	if len(details) == 0 {
		return message
	}

	return fmt.Sprintf("%s (%s)", message, strings.Join(details, ", "))
}

func validateConfiguredAccount(mode, acct, prod string) error {
	if strings.TrimSpace(acct) == "" {
		return fmt.Errorf("account number not configured for mode=%s", mode)
	}
	if strings.TrimSpace(prod) == "" {
		return fmt.Errorf("account product code not configured for mode=%s", mode)
	}
	// 모의 계좌 placeholder 검사는 제거했다 — 모의 계좌를 쓰지 않으므로
	// 이 경로로는 계좌가 들어오지 않는다.
	return nil
}

func parseKISBody(raw []byte) (map[string]any, error) {
	var doc map[string]any
	if err := json.Unmarshal(raw, &doc); err != nil {
		return nil, err
	}
	return doc, nil
}

func asMap(v any) map[string]any {
	if m, ok := v.(map[string]any); ok {
		return m
	}
	if m, ok := v.(fiber.Map); ok {
		return map[string]any(m)
	}
	return nil
}

func asArray(v any) []any {
	if arr, ok := v.([]any); ok {
		return arr
	}
	if arr, ok := v.([]fiber.Map); ok {
		out := make([]any, 0, len(arr))
		for _, item := range arr {
			out = append(out, item)
		}
		return out
	}
	if arr, ok := v.([]map[string]any); ok {
		out := make([]any, 0, len(arr))
		for _, item := range arr {
			out = append(out, item)
		}
		return out
	}
	return nil
}

func asString(v any) string {
	switch x := v.(type) {
	case string:
		return strings.TrimSpace(x)
	case json.Number:
		return x.String()
	case float64:
		return strconv.FormatFloat(x, 'f', -1, 64)
	case float32:
		return strconv.FormatFloat(float64(x), 'f', -1, 64)
	case int:
		return strconv.Itoa(x)
	case int64:
		return strconv.FormatInt(x, 10)
	case uint64:
		return strconv.FormatUint(x, 10)
	default:
		return ""
	}
}

func asInt(v any) int {
	switch x := v.(type) {
	case int:
		return x
	case int64:
		return int(x)
	case float64:
		return int(x)
	case float32:
		return int(x)
	case json.Number:
		n, _ := x.Int64()
		return int(n)
	case string:
		s := strings.TrimSpace(strings.ReplaceAll(x, ",", ""))
		if s == "" {
			return 0
		}
		if strings.Contains(s, ".") {
			f, _ := strconv.ParseFloat(s, 64)
			return int(f)
		}
		n, _ := strconv.Atoi(s)
		return n
	default:
		return 0
	}
}

func asFloat(v any) float64 {
	switch x := v.(type) {
	case float64:
		return x
	case float32:
		return float64(x)
	case int:
		return float64(x)
	case int64:
		return float64(x)
	case json.Number:
		f, _ := x.Float64()
		return f
	case string:
		s := strings.TrimSpace(strings.ReplaceAll(x, ",", ""))
		if s == "" {
			return 0
		}
		f, _ := strconv.ParseFloat(s, 64)
		return f
	default:
		return 0
	}
}

func hasValue(v any) bool {
	return asString(v) != ""
}

func modeLabel(mode string) string {
	if mode == "prod" {
		return "실전투자"
	}
	return "모의투자"
}

func maskAccount(acct string) string {
	if len(acct) <= 4 {
		return acct
	}
	return acct[:4] + "****"
}

func accountTypeName(prod string) string {
	switch prod {
	case "01":
		return "위탁"
	case "03":
		return "선물옵션"
	case "08":
		return "해외선물"
	case "22":
		return "개인연금"
	case "29":
		return "퇴직연금"
	default:
		return "기타"
	}
}

func normalizedPrice(_ *fiber.Ctx, trID string, raw []byte) (fiber.Map, error) {
	doc, err := parseKISBody(raw)
	if err != nil {
		return nil, err
	}
	out := asMap(doc["output"])
	if out == nil {
		out = map[string]any{}
	}
	data := fiber.Map{
		"price":       asInt(out["stck_prpr"]),
		"change":      asInt(out["prdy_vrss"]),
		"change_rate": asFloat(out["prdy_ctrt"]),
		"high":        asInt(out["stck_hgpr"]),
		"low":         asInt(out["stck_lwpr"]),
		"volume":      asInt(out["acml_vol"]),
		"w52_high":    asInt(out["w52_hgpr"]),
		"w52_low":     asInt(out["w52_lwpr"]),
	}
	if hasValue(out["hts_avls"]) {
		data["market_cap"] = int64(math.Round(asFloat(out["hts_avls"]) * 100_000_000))
	}
	if hasValue(out["hts_frgn_ehrt"]) {
		data["foreign_ownership"] = asFloat(out["hts_frgn_ehrt"])
	}
	if hasValue(out["per"]) {
		data["per"] = asFloat(out["per"])
	}
	if hasValue(out["pbr"]) {
		data["pbr"] = asFloat(out["pbr"])
	}
	if hasValue(out["eps"]) {
		data["eps"] = asInt(out["eps"])
	}
	if hasValue(out["bps"]) {
		data["bps"] = asInt(out["bps"])
	}
	if hasValue(out["whol_loan_rmnd_rate"]) {
		data["credit_ratio"] = asFloat(out["whol_loan_rmnd_rate"])
	}
	return successEnvelope(trID, data), nil
}

func normalizedOrderbook(_ *fiber.Ctx, trID string, raw []byte, code string) (fiber.Map, error) {
	doc, err := parseKISBody(raw)
	if err != nil {
		return nil, err
	}
	output1 := asMap(doc["output1"])
	output2 := asMap(doc["output2"])
	if output1 == nil {
		output1 = map[string]any{}
	}
	if output2 == nil {
		output2 = map[string]any{}
	}

	askPrices := make([]int, 0, 10)
	askVolumes := make([]int, 0, 10)
	bidPrices := make([]int, 0, 10)
	bidVolumes := make([]int, 0, 10)
	for i := 1; i <= 10; i++ {
		suffix := strconv.Itoa(i)
		askPrices = append(askPrices, asInt(output1["askp"+suffix]))
		askVolumes = append(askVolumes, asInt(output1["askp_rsqn"+suffix]))
		bidPrices = append(bidPrices, asInt(output1["bidp"+suffix]))
		bidVolumes = append(bidVolumes, asInt(output1["bidp_rsqn"+suffix]))
	}

	return successEnvelope(trID, fiber.Map{
		"stock_code":       code,
		"stock_name":       asString(output1["hts_kor_isnm"]),
		"current_price":    asInt(output2["stck_prpr"]),
		"ask_prices":       askPrices,
		"ask_volumes":      askVolumes,
		"bid_prices":       bidPrices,
		"bid_volumes":      bidVolumes,
		"total_ask_volume": asInt(output1["total_askp_rsqn"]),
		"total_bid_volume": asInt(output1["total_bidp_rsqn"]),
		"expected_price":   asInt(output2["antc_cnpr"]),
		"expected_volume":  asInt(output2["antc_cnqn"]),
	}), nil
}

func balanceParts(raw []byte) ([]fiber.Map, fiber.Map, error) {
	doc, err := parseKISBody(raw)
	if err != nil {
		return nil, nil, err
	}
	output1 := asArray(doc["output1"])
	output2 := asArray(doc["output2"])
	if output1 == nil {
		output1 = []any{}
	}

	holdings := make([]fiber.Map, 0, len(output1))
	for _, item := range output1 {
		row := asMap(item)
		if row == nil {
			continue
		}
		quantity := asInt(row["hldg_qty"])
		if quantity <= 0 {
			continue
		}
		holdings = append(holdings, fiber.Map{
			"stock_code":    asString(row["pdno"]),
			"stock_name":    asString(row["prdt_name"]),
			"quantity":      quantity,
			"avg_price":     asInt(row["pchs_avg_pric"]),
			"current_price": asInt(row["prpr"]),
			"eval_amount":   asInt(row["evlu_amt"]),
			"profit_loss":   asInt(row["evlu_pfls_amt"]),
			"profit_rate":   asFloat(row["evlu_pfls_rt"]),
		})
	}

	summary := defaultBalanceSummary()
	if len(output2) > 0 {
		if row := asMap(output2[0]); row != nil {
			summary = fiber.Map{
				"deposit":               asInt(row["dnca_tot_amt"]),
				"total_eval":            asInt(row["tot_evlu_amt"]),
				"purchase_amount":       asInt(row["pchs_amt_smtl_amt"]),
				"eval_amount":           asInt(row["evlu_amt_smtl_amt"]),
				"profit_loss":           asInt(row["evlu_pfls_smtl_amt"]),
				"deposit_formatted":     strconv.Itoa(asInt(row["dnca_tot_amt"])),
				"total_eval_formatted":  strconv.Itoa(asInt(row["tot_evlu_amt"])),
				"profit_loss_formatted": strconv.Itoa(asInt(row["evlu_pfls_smtl_amt"])),
			}
			summary["deposit_formatted"] = formatWon(summary["deposit"])
			summary["total_eval_formatted"] = formatWon(summary["total_eval"])
			summary["profit_loss_formatted"] = formatSignedWon(summary["profit_loss"])
		}
	}
	return holdings, summary, nil
}

func defaultBalanceSummary() fiber.Map {
	return fiber.Map{
		"deposit":               0,
		"total_eval":            0,
		"purchase_amount":       0,
		"eval_amount":           0,
		"profit_loss":           0,
		"deposit_formatted":     formatWon(0),
		"total_eval_formatted":  formatWon(0),
		"profit_loss_formatted": formatSignedWon(0),
	}
}

func normalizedBuyable(trID string, raw []byte, code string, price int) (fiber.Map, error) {
	doc, err := parseKISBody(raw)
	if err != nil {
		return nil, err
	}
	out := asMap(doc["output"])
	if out == nil {
		out = map[string]any{}
	}
	amount := asInt(out["nrcvb_buy_amt"])
	quantity := asInt(out["nrcvb_buy_qty"])
	return successEnvelope(trID, fiber.Map{
		"stock_code":       code,
		"price":            price,
		"amount":           amount,
		"quantity":         quantity,
		"amount_formatted": formatWon(amount),
	}), nil
}

func normalizedPending(trID string, raw []byte) (fiber.Map, error) {
	doc, err := parseKISBody(raw)
	if err != nil {
		return nil, err
	}
	rows := asArray(doc["output1"])
	orders := make([]fiber.Map, 0, len(rows))
	seen := map[string]struct{}{}
	for _, item := range rows {
		row := asMap(item)
		if row == nil {
			continue
		}
		orderNo := asString(row["odno"])
		if orderNo == "" {
			continue
		}
		if _, ok := seen[orderNo]; ok {
			continue
		}
		seen[orderNo] = struct{}{}
		unfilled := asInt(row["rmn_qty"])
		if unfilled <= 0 {
			continue
		}
		orders = append(orders, fiber.Map{
			"order_no":     orderNo,
			"org_no":       asString(row["ord_orgno"]),
			"stock_code":   asString(row["pdno"]),
			"stock_name":   asString(row["prdt_name"]),
			"order_type":   asString(row["sll_buy_dvsn_cd_name"]),
			"order_qty":    asInt(row["ord_qty"]),
			"order_price":  asInt(row["ord_unpr"]),
			"filled_qty":   asInt(row["tot_ccld_qty"]),
			"unfilled_qty": unfilled,
			"order_time":   asString(row["ord_tmd"]),
		})
	}
	return successEnvelope(trID, fiber.Map{
		"orders":      orders,
		"total_count": len(orders),
	}), nil
}

func normalizedOrderHistory(trID string, raw []byte) (fiber.Map, error) {
	doc, err := parseKISBody(raw)
	if err != nil {
		return nil, err
	}
	rows := asArray(doc["output1"])
	byOrderNo := map[string]fiber.Map{}
	for _, item := range rows {
		row := asMap(item)
		if row == nil {
			continue
		}
		orderNo := asString(row["odno"])
		if orderNo == "" {
			continue
		}
		candidate := fiber.Map{
			"order_no":            orderNo,
			"original_order_no":   asString(row["orgn_odno"]),
			"org_no":              asString(row["ord_orgno"]),
			"stock_code":          asString(row["pdno"]),
			"stock_name":          asString(row["prdt_name"]),
			"order_type":          asString(row["sll_buy_dvsn_cd_name"]),
			"order_qty":           asInt(row["ord_qty"]),
			"order_price":         asInt(row["ord_unpr"]),
			"avg_price":           asInt(row["avg_prvs"]),
			"total_filled_amount": asInt(row["tot_ccld_amt"]),
			"filled_qty":          asInt(row["tot_ccld_qty"]),
			"unfilled_qty":        asInt(row["rmn_qty"]),
			"order_date":          asString(row["ord_dt"]),
			"order_time":          asString(row["ord_tmd"]),
			"cancelled":           strings.EqualFold(asString(row["cncl_yn"]), "Y"),
		}
		candidate["status"] = orderHistoryStatus(candidate)
		if existing, ok := byOrderNo[orderNo]; ok {
			if orderHistoryRowRank(candidate) < orderHistoryRowRank(existing) {
				continue
			}
		}
		byOrderNo[orderNo] = candidate
	}
	orders := make([]fiber.Map, 0, len(byOrderNo))
	filledCount := 0
	openCount := 0
	cancelledCount := 0
	for _, row := range byOrderNo {
		status := asString(row["status"])
		switch status {
		case "filled":
			filledCount++
		case "cancelled", "partial_cancelled":
			cancelledCount++
		default:
			openCount++
		}
		orders = append(orders, row)
	}
	sort.SliceStable(orders, func(i, j int) bool {
		leftKey := asString(orders[i]["order_date"]) + asString(orders[i]["order_time"])
		rightKey := asString(orders[j]["order_date"]) + asString(orders[j]["order_time"])
		if leftKey == rightKey {
			return asString(orders[i]["order_no"]) > asString(orders[j]["order_no"])
		}
		return leftKey > rightKey
	})
	return successEnvelope(trID, fiber.Map{
		"orders":          orders,
		"total_count":     len(orders),
		"filled_count":    filledCount,
		"open_count":      openCount,
		"cancelled_count": cancelledCount,
	}), nil
}

func orderHistoryStatus(row fiber.Map) string {
	cancelled := false
	if value, ok := row["cancelled"].(bool); ok {
		cancelled = value
	}
	orderQty := asInt(row["order_qty"])
	filledQty := asInt(row["filled_qty"])
	unfilledQty := asInt(row["unfilled_qty"])
	switch {
	case cancelled && filledQty > 0 && unfilledQty > 0:
		return "partial_cancelled"
	case cancelled:
		return "cancelled"
	case orderQty > 0 && filledQty >= orderQty:
		return "filled"
	case filledQty > 0 && unfilledQty > 0:
		return "partial"
	case unfilledQty > 0:
		return "pending"
	default:
		return "submitted"
	}
}

func orderHistoryRowRank(row fiber.Map) int {
	rank := 0
	rank += asInt(row["filled_qty"]) * 100
	rank += asInt(row["avg_price"])
	if asBool, ok := row["cancelled"].(bool); ok && asBool {
		rank++
	}
	return rank
}

func formatWon(v any) string {
	return formatGrouped(int64(asInt(v))) + "원"
}

func formatSignedWon(v any) string {
	n := asInt(v)
	if n > 0 {
		return "+" + formatGrouped(int64(n)) + "원"
	}
	return formatGrouped(int64(n)) + "원"
}

func formatGrouped(n int64) string {
	sign := ""
	if n < 0 {
		sign = "-"
		n = -n
	}
	s := strconv.FormatInt(n, 10)
	if len(s) <= 3 {
		return sign + s
	}
	out := make([]byte, 0, len(s)+len(s)/3)
	prefix := len(s) % 3
	if prefix == 0 {
		prefix = 3
	}
	out = append(out, s[:prefix]...)
	for i := prefix; i < len(s); i += 3 {
		out = append(out, ',')
		out = append(out, s[i:i+3]...)
	}
	return sign + string(out)
}

func mapString(raw map[string]any, keys ...string) string {
	for _, key := range keys {
		if raw != nil && hasValue(raw[key]) {
			return strings.TrimSpace(asString(raw[key]))
		}
	}
	return ""
}

func mapBool(raw map[string]any, key string) bool {
	if raw == nil {
		return false
	}
	switch value := raw[key].(type) {
	case bool:
		return value
	case string:
		return strings.EqualFold(value, "true") || value == "1"
	case float64:
		return value != 0
	}
	return false
}
