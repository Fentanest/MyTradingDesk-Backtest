package handlers

// Investor aggregate desk — official 0440 tuple, shared scheduled cache.
//
// Conclusion (canonical W1, 2026-09-02): HTS 0441 has no separate public TR.
// Both the 0440 table (ETC=0) and the reconstructed institutional ranking
// surface (ETC=2, RANK=0/1) use the single official GET
// foreign-institution-total / FHPTJ04400000 tuple.  The response contains net
// quantities/amounts, not gross buy/sell quantities; those fields therefore
// remain typed unsupported instead of being synthesized from another source.
//
// Rejected alternatives: the LS daily store cannot restore the intraday
// quantity/KOSPI200 axes, a guessed "0441 TR" does not exist, and 60-second
// broker polling is wasteful because KIS documents only four manual inputs per
// participant per day.  The exact-query cache below refreshes after documented
// input windows, coalesces concurrent cold misses, serves bounded stale data on
// failure, and applies the same cache to button-triggered manual refreshes.

import (
	"context"
	"encoding/json"
	"fmt"
	"strings"
	"sync"
	"time"

	"github.com/gofiber/fiber/v2"
)

const (
	investorAggregateDeskTRID       = "INVESTOR-AGGREGATE-DESK"
	kisInvestorAggregatePath        = "/uapi/domestic-stock/v1/quotations/foreign-institution-total"
	kisInvestorAggregateTRID        = "FHPTJ04400000"
	investorAggregateFailureBackoff = 5 * time.Minute
	investorAggregateStaleTTL       = 96 * time.Hour
)

func marketInvestorAggregateDesk(d *Deps) fiber.Handler {
	return func(c *fiber.Ctx) error {
		scope := normalizeInvestorAggregateDeskScope(c.Query("scope", "KOSPI"))
		metric := normalizeInvestorAggregateDeskMetric(c.Query("metric", "qty"))
		direction := normalizeInvestorAggregateDeskDirection(c.Query("direction", "buy"))
		cacheKey := marketCacheKey(
			"investor-aggregate-desk",
			scope,
			metric,
			direction,
		)
		if entry, ok := loadFreshMarketCache(cacheKey); ok {
			return c.JSON(successEnvelope(entry.trID, cloneMarketPayload(entry.payload)))
		}

		payload, buildErrors := buildInvestorAggregateDeskPayload(d, c, scope, metric, direction)
		if len(buildErrors) > 0 {
			payload["stale"] = true
			payload["stale_reason"] = strings.Join(buildErrors, " / ")
			return c.JSON(successEnvelope(investorAggregateDeskTRID, payload))
		}

		storeMarketCache(
			cacheKey,
			investorAggregateDeskTRID,
			payload,
			investorFlowCacheTTL,
			investorFlowCacheStaleTTL,
		)
		return c.JSON(successEnvelope(investorAggregateDeskTRID, cloneMarketPayload(payload)))
	}
}

func buildInvestorAggregateDeskPayload(
	d *Deps,
	c *fiber.Ctx,
	scope string,
	metric string,
	direction string,
) (fiber.Map, []string) {
	scope = normalizeInvestorAggregateDeskScope(scope)
	metric = normalizeInvestorAggregateDeskMetric(metric)
	direction = normalizeInvestorAggregateDeskDirection(direction)

	aggregateRows, aggregateStale, aggregateStaleReason, aggregateErr :=
		fetchInvestorAggregate0440Rows(d, c.Context(), scope, metric, direction)
	buyRows, buyStale, buyStaleReason, buyErr :=
		fetchInvestorAggregate0441Rows(d, c.Context(), scope, "buy")
	sellRows, sellStale, sellStaleReason, sellErr :=
		fetchInvestorAggregate0441Rows(d, c.Context(), scope, "sell")

	buildErrors := make([]string, 0, 3)
	for _, err := range []error{aggregateErr, buyErr, sellErr} {
		if err != nil {
			buildErrors = append(buildErrors, err.Error())
		}
	}
	for _, reason := range []string{aggregateStaleReason, buyStaleReason, sellStaleReason} {
		if strings.TrimSpace(reason) != "" {
			buildErrors = append(buildErrors, reason)
		}
	}

	payload := fiber.Map{
		"scope":                   scope,
		"scope_label":             investorAggregateDeskScopeLabel(scope),
		"metric":                  metric,
		"metric_label":            investorAggregateDeskMetricLabel(metric),
		"direction":               direction,
		"direction_label":         investorAggregateDeskDirectionLabel(direction),
		"fetched_at":              time.Now().Format(time.RFC3339),
		"hts_0440":                buildInvestorAggregate0440Payload(scope, metric, direction, aggregateRows, aggregateErr, "kis", ""),
		"hts_0441":                buildInvestorAggregate0441Payload(scope, buyRows, sellRows, buyErr, sellErr),
		"note":                    "0440과 0441 기관 순위는 공식 FHPTJ04400000 가집계입니다. 외국인·기관 입력 시각이 다른 수기 누계이며, gross 매수·매도 수량은 공식 응답에 없어 지원하지 않습니다.",
		"supports_kospi200":       true,
		"supports_kosdaq":         true,
		"kospi200_support_status": "observed_supported_official_enumeration_unconfirmed",
	}
	if aggregateStale || buyStale || sellStale {
		payload["stale"] = true
		payload["stale_reason"] = strings.Join(buildErrors, " / ")
	}

	return payload, buildErrors
}

// normalizeInvestorAggregateDeskScope — KIS FHPTJ04400000 공식 예제는 0001
// (코스피)·1001(코스닥)을 열거한다. 2001은 운영 실측으로 지원되지만 공식 FAQ
// 업종코드 원본의 명시 열거를 아직 확보하지 못했으므로 그 상태를 응답에 밝힌다.
// 세 scope 모두 서로 접지 않으며 미지 값만 KOSPI로 정규화한다.
func normalizeInvestorAggregateDeskScope(scope string) string {
	switch strings.ToUpper(strings.TrimSpace(scope)) {
	case "KOSPI200", "KP200", "2001":
		return "KOSPI200"
	case "KOSDAQ", "KQ", "1001":
		return "KOSDAQ"
	default:
		return "KOSPI"
	}
}

func investorAggregateDeskScopeLabel(scope string) string {
	switch normalizeInvestorAggregateDeskScope(scope) {
	case "KOSPI200":
		return "코스피200"
	case "KOSDAQ":
		return "코스닥 전체"
	default:
		return "코스피 전체"
	}
}

func investorAggregateDeskScopeInputCode(scope string) string {
	switch normalizeInvestorAggregateDeskScope(scope) {
	case "KOSPI200":
		return "2001"
	case "KOSDAQ":
		return "1001"
	default:
		return "0001"
	}
}

func normalizeInvestorAggregateDeskMetric(metric string) string {
	switch strings.ToLower(strings.TrimSpace(metric)) {
	case "amount", "amt", "value", "1":
		return "amount"
	default:
		return "qty"
	}
}

func investorAggregateDeskMetricCode(metric string) string {
	if normalizeInvestorAggregateDeskMetric(metric) == "amount" {
		return "1"
	}
	return "0"
}

func investorAggregateDeskMetricLabel(metric string) string {
	if normalizeInvestorAggregateDeskMetric(metric) == "amount" {
		return "금액"
	}
	return "수량"
}

func investorAggregateDeskMetricUnit(metric string) string {
	if normalizeInvestorAggregateDeskMetric(metric) == "amount" {
		return "억원"
	}
	return "만주"
}

func normalizeInvestorAggregateDeskDirection(direction string) string {
	switch strings.ToLower(strings.TrimSpace(direction)) {
	case "sell", "1", "net-sell":
		return "sell"
	default:
		return "buy"
	}
}

func investorAggregateDeskDirectionCode(direction string) string {
	if normalizeInvestorAggregateDeskDirection(direction) == "sell" {
		return "1"
	}
	return "0"
}

func investorAggregateDeskDirectionLabel(direction string) string {
	if normalizeInvestorAggregateDeskDirection(direction) == "sell" {
		return "순매도 상위"
	}
	return "순매수 상위"
}

func buildInvestorAggregate0440Payload(
	scope string,
	metric string,
	direction string,
	rows []fiber.Map,
	err error,
	source string,
	basisDate string,
) fiber.Map {
	note := "KIS 0440 공식 가집계(ETC=0)입니다. 외국인 09:30·11:20·13:20·14:30, 기관 10:00·11:20·13:20·14:30 입력(각 ±10분) 뒤 갱신을 기대합니다."
	return fiber.Map{
		"available":         err == nil,
		"unsupported":       source == "unavailable",
		"label":             "0440 외국인/기관 매매종목 가집계",
		"scope":             normalizeInvestorAggregateDeskScope(scope),
		"scope_label":       investorAggregateDeskScopeLabel(scope),
		"metric":            normalizeInvestorAggregateDeskMetric(metric),
		"metric_label":      investorAggregateDeskMetricLabel(metric),
		"unit_label":        investorAggregateDeskMetricUnit(metric),
		"direction":         normalizeInvestorAggregateDeskDirection(direction),
		"direction_label":   investorAggregateDeskDirectionLabel(direction),
		"rows":              rows,
		"row_count":         len(rows),
		"primary_value_key": "net_value",
		"source":            source,
		"basis_date":        basisDate,
		"note":              note,
		"error":             errorString(err),
	}
}

// formatInvestorAggregateBasisDate renders YYYYMMDD as YYYY-MM-DD for the note.
func formatInvestorAggregateBasisDate(basisDate string) string {
	if len(basisDate) != 8 {
		return basisDate
	}
	return basisDate[:4] + "-" + basisDate[4:6] + "-" + basisDate[6:]
}

func buildInvestorAggregate0441Payload(
	scope string,
	buyRows []fiber.Map,
	sellRows []fiber.Map,
	buyErr error,
	sellErr error,
) fiber.Map {
	errorText := joinErrorTexts(errorString(buyErr), errorString(sellErr))
	return fiber.Map{
		"available":                          buyErr == nil || sellErr == nil,
		"unsupported":                        false,
		"label":                              "0441 기관 매매 가집계 상위",
		"scope":                              normalizeInvestorAggregateDeskScope(scope),
		"scope_label":                        investorAggregateDeskScopeLabel(scope),
		"unit_label":                         "만주",
		"absolute_values_available":          false,
		"absolute_values_unsupported":        true,
		"absolute_values_unsupported_reason": "gross_buy_sell_not_in_official_response",
		"absolute_values_after_cutoff":       false,
		"absolute_values_basis_date":         "",
		"sell_top": fiber.Map{
			"label":     "순매도상위",
			"direction": "sell",
			"rows":      sellRows,
			"row_count": len(sellRows),
			"error":     errorString(sellErr),
		},
		"buy_top": fiber.Map{
			"label":     "순매수상위",
			"direction": "buy",
			"rows":      buyRows,
			"row_count": len(buyRows),
			"error":     errorString(buyErr),
		},
		"note":  "0441 전용 공개 TR은 없습니다. KIS 0440 공식 가집계의 기관계(ETC=2) 순매수/순매도 랭킹을 사용합니다. 공식 응답에 gross 매수·매도 수량이 없어 해당 절대치는 typed unsupported이며 기관계 순수량만 표시합니다.",
		"error": errorText,
	}
}

type investorAggregateKISCacheEntry struct {
	body        []byte
	expiresAt   time.Time
	staleUntil  time.Time
	retryAfter  time.Time
	lastFailure string
}

type investorAggregateKISFlight struct {
	done chan struct{}
}

var investorAggregateKISCache = struct {
	mu       sync.Mutex
	items    map[string]investorAggregateKISCacheEntry
	inflight map[string]*investorAggregateKISFlight
}{
	items:    map[string]investorAggregateKISCacheEntry{},
	inflight: map[string]*investorAggregateKISFlight{},
}

func investorAggregateKISQuery(scope, metric, direction, etc string) map[string]string {
	return map[string]string{
		"FID_COND_MRKT_DIV_CODE": "V",
		"FID_COND_SCR_DIV_CODE":  "16449",
		"FID_INPUT_ISCD":         investorAggregateDeskScopeInputCode(scope),
		"FID_DIV_CLS_CODE":       investorAggregateDeskMetricCode(metric),
		"FID_RANK_SORT_CLS_CODE": investorAggregateDeskDirectionCode(direction),
		"FID_ETC_CLS_CODE":       etc,
	}
}

func investorAggregateKISQueryKey(query map[string]string) string {
	return marketCacheKey(
		query["FID_COND_MRKT_DIV_CODE"],
		query["FID_COND_SCR_DIV_CODE"],
		query["FID_INPUT_ISCD"],
		query["FID_DIV_CLS_CODE"],
		query["FID_RANK_SORT_CLS_CODE"],
		query["FID_ETC_CLS_CODE"],
	)
}

// investorAggregateNextRefresh follows the documented KST input windows.  ETC=2
// is institutional-only, while ETC=0 can change at both the foreign 09:30 and
// institution 10:00 first inputs.  Ten minutes are added because KIS documents
// ±10-minute operational variance.
func investorAggregateNextRefresh(now time.Time, etc string) time.Time {
	allWindows := [][2]int{{9, 40}, {10, 10}, {11, 30}, {13, 30}, {14, 40}}
	institutionWindows := [][2]int{{10, 10}, {11, 30}, {13, 30}, {14, 40}}
	windows := allWindows
	if etc == "2" {
		windows = institutionWindows
	}
	current := now.In(kstZone)
	for offset := 0; offset < 8; offset++ {
		date := current.AddDate(0, 0, offset)
		if date.Weekday() == time.Saturday || date.Weekday() == time.Sunday {
			continue
		}
		for _, window := range windows {
			candidate := time.Date(date.Year(), date.Month(), date.Day(), window[0], window[1], 0, 0, kstZone)
			if candidate.After(current) {
				return candidate
			}
		}
	}
	return current.Add(24 * time.Hour)
}

func decodeInvestorAggregateKISBody(body []byte) (map[string]any, error) {
	payload := map[string]any{}
	if err := json.Unmarshal(body, &payload); err != nil {
		return nil, fmt.Errorf("KIS 0440 decode: %w", err)
	}
	if err := ensureKISInvestorResult(payload); err != nil {
		return nil, fmt.Errorf("KIS 0440: %w", err)
	}
	if _, exists := payload["output"]; !exists {
		return nil, fmt.Errorf("KIS 0440 response is missing output")
	}
	return payload, nil
}

// fetchCachedInvestorAggregateKIS is the sole automatic path to the tuple.  A
// full six-field query key is shared across users and endpoint refresh styles.
func fetchCachedInvestorAggregateKIS(
	d *Deps,
	ctx context.Context,
	query map[string]string,
) (map[string]any, bool, string, error) {
	if !validKISInvestorQuery(kisInvestorAggregatePath, kisInvestorAggregateTRID, query) {
		return nil, false, "", fmt.Errorf("KIS 0440 query is outside the exact automatic allowlist")
	}
	key := investorAggregateKISQueryKey(query)
	for {
		now := time.Now()
		investorAggregateKISCache.mu.Lock()
		entry, exists := investorAggregateKISCache.items[key]
		if exists && now.Before(entry.expiresAt) {
			body := append([]byte(nil), entry.body...)
			investorAggregateKISCache.mu.Unlock()
			payload, err := decodeInvestorAggregateKISBody(body)
			return payload, false, "", err
		}
		if exists && now.Before(entry.retryAfter) {
			body := append([]byte(nil), entry.body...)
			failure := entry.lastFailure
			stale := len(body) > 0 && now.Before(entry.staleUntil)
			investorAggregateKISCache.mu.Unlock()
			if stale {
				payload, err := decodeInvestorAggregateKISBody(body)
				return payload, true, failure, err
			}
			return nil, false, "", fmt.Errorf("KIS 0440 refresh backoff: %s", failure)
		}
		if flight := investorAggregateKISCache.inflight[key]; flight != nil {
			done := flight.done
			investorAggregateKISCache.mu.Unlock()
			select {
			case <-ctx.Done():
				return nil, false, "", ctx.Err()
			case <-done:
				continue
			}
		}
		flight := &investorAggregateKISFlight{done: make(chan struct{})}
		investorAggregateKISCache.inflight[key] = flight
		investorAggregateKISCache.mu.Unlock()

		body, callErr := callKISInvestorSurface(d, ctx, kisInvestorAggregatePath, kisInvestorAggregateTRID, query)
		if callErr == nil {
			_, callErr = decodeInvestorAggregateKISBody(body)
		}

		now = time.Now()
		investorAggregateKISCache.mu.Lock()
		entry = investorAggregateKISCache.items[key]
		if callErr == nil {
			entry = investorAggregateKISCacheEntry{
				body:       append([]byte(nil), body...),
				expiresAt:  investorAggregateNextRefresh(now, query["FID_ETC_CLS_CODE"]),
				staleUntil: now.Add(investorAggregateStaleTTL),
			}
			investorAggregateKISCache.items[key] = entry
		} else {
			entry.retryAfter = now.Add(investorAggregateFailureBackoff)
			entry.lastFailure = callErr.Error()
			investorAggregateKISCache.items[key] = entry
		}
		delete(investorAggregateKISCache.inflight, key)
		close(flight.done)
		staleBody := append([]byte(nil), entry.body...)
		stale := callErr != nil && len(staleBody) > 0 && now.Before(entry.staleUntil)
		investorAggregateKISCache.mu.Unlock()

		if callErr != nil {
			if stale {
				payload, err := decodeInvestorAggregateKISBody(staleBody)
				return payload, true, callErr.Error(), err
			}
			return nil, false, "", callErr
		}
		payload, err := decodeInvestorAggregateKISBody(body)
		return payload, false, "", err
	}
}

func fetchInvestorAggregate0440Rows(
	d *Deps,
	ctx context.Context,
	scope string,
	metric string,
	direction string,
) ([]fiber.Map, bool, string, error) {
	payload, stale, staleReason, err := fetchCachedInvestorAggregateKIS(
		d,
		ctx,
		investorAggregateKISQuery(scope, metric, direction, "0"),
	)
	if err != nil {
		return nil, false, "", err
	}
	return buildInvestorAggregate0440Rows(asArray(payload["output"]), metric), stale, staleReason, nil
}

func buildInvestorAggregate0440Rows(items []any, metric string) []fiber.Map {
	rows := make([]fiber.Map, 0, len(items))
	for _, item := range items {
		row := asMap(item)
		if row == nil {
			continue
		}
		code := normalizeStockCode(asString(row["mksc_shrn_iscd"]))
		if code == "" {
			continue
		}
		insuranceOtherFinanceQty := parseInt64Loose(row["insu_ntby_qty"]) + parseInt64Loose(row["mrbn_ntby_qty"])
		insuranceOtherFinanceAmount := parseMillionKRW(row["insu_ntby_tr_pbmn"]) + parseMillionKRW(row["mrbn_ntby_tr_pbmn"])
		netAmount := parseMillionKRW(row["frgn_ntby_tr_pbmn"]) +
			parseMillionKRW(row["orgn_ntby_tr_pbmn"]) +
			parseMillionKRW(row["etc_orgt_ntby_tr_pbmn"]) +
			parseMillionKRW(row["etc_corp_ntby_tr_pbmn"])
		display := func(qtyKey string, amountValue int64) int64 {
			if normalizeInvestorAggregateDeskMetric(metric) == "amount" {
				return amountValue
			}
			return parseInt64Loose(row[qtyKey])
		}
		rows = append(rows, fiber.Map{
			"rank":                   len(rows) + 1,
			"code":                   code,
			"name":                   asString(row["hts_kor_isnm"]),
			"current_price":          parseInt64Loose(row["stck_prpr"]),
			"change":                 signedIntBySign(asString(row["prdy_vrss_sign"]), row["prdy_vrss"]),
			"change_pct":             signedFloatBySign(asString(row["prdy_vrss_sign"]), row["prdy_ctrt"]),
			"volume":                 parseInt64Loose(row["acml_vol"]),
			"net_value":              display("ntby_qty", netAmount),
			"foreign_value":          display("frgn_ntby_qty", parseMillionKRW(row["frgn_ntby_tr_pbmn"])),
			"institution_value":      display("orgn_ntby_qty", parseMillionKRW(row["orgn_ntby_tr_pbmn"])),
			"investment_trust_value": display("ivtr_ntby_qty", parseMillionKRW(row["ivtr_ntby_tr_pbmn"])),
			"bank_value":             display("bank_ntby_qty", parseMillionKRW(row["bank_ntby_tr_pbmn"])),
			"insurance_other_finance_value": func() int64 {
				if normalizeInvestorAggregateDeskMetric(metric) == "amount" {
					return insuranceOtherFinanceAmount
				}
				return insuranceOtherFinanceQty
			}(),
			"pension_value":        display("fund_ntby_qty", parseMillionKRW(row["fund_ntby_tr_pbmn"])),
			"national_local_value": display("etc_orgt_ntby_vol", parseMillionKRW(row["etc_orgt_ntby_tr_pbmn"])),
			"other_value":          display("etc_corp_ntby_vol", parseMillionKRW(row["etc_corp_ntby_tr_pbmn"])),
		})
	}
	return rows
}

func fetchInvestorAggregate0441Rows(
	d *Deps,
	ctx context.Context,
	scope string,
	direction string,
) ([]fiber.Map, bool, string, error) {
	payload, stale, staleReason, err := fetchCachedInvestorAggregateKIS(
		d,
		ctx,
		investorAggregateKISQuery(scope, "qty", direction, "2"),
	)
	if err != nil {
		return nil, false, "", err
	}
	return buildInvestorAggregate0441Rows(asArray(payload["output"])), stale, staleReason, nil
}

func buildInvestorAggregate0441Rows(items []any) []fiber.Map {
	rows := make([]fiber.Map, 0, len(items))
	for _, item := range items {
		row := asMap(item)
		if row == nil {
			continue
		}
		code := normalizeStockCode(asString(row["mksc_shrn_iscd"]))
		if code == "" {
			continue
		}
		rows = append(rows, fiber.Map{
			"rank":          len(rows) + 1,
			"code":          code,
			"name":          asString(row["hts_kor_isnm"]),
			"sell_qty":      nil,
			"buy_qty":       nil,
			"net_qty":       parseInt64Loose(row["orgn_ntby_qty"]),
			"volume":        parseInt64Loose(row["acml_vol"]),
			"current_price": parseInt64Loose(row["stck_prpr"]),
			"change":        signedIntBySign(asString(row["prdy_vrss_sign"]), row["prdy_vrss"]),
			"change_pct":    signedFloatBySign(asString(row["prdy_vrss_sign"]), row["prdy_ctrt"]),
		})
	}
	return rows
}

func joinErrorTexts(values ...string) string {
	parts := make([]string, 0, len(values))
	for _, value := range values {
		value = strings.TrimSpace(value)
		if value == "" {
			continue
		}
		parts = append(parts, value)
	}
	return strings.Join(parts, " / ")
}
