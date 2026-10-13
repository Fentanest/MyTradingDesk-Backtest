package handlers

import (
	"encoding/json"
	"fmt"
	"net/url"
	"strings"
	"time"

	"github.com/gofiber/fiber/v2"
)

const (
	investorFlowTRID          = "INVESTOR-FLOW-LS-KIS"
	investorTrendEstimateTRID = "HHPTJ04160200"
	investorFlowCacheTTL      = 30 * time.Second
	investorFlowOffHoursTTL   = 10 * time.Minute
	investorFlowCacheStaleTTL = 20 * time.Minute
	investorFlowCallPause     = 350 * time.Millisecond
	// Immutable LS history and raw KIS series share only the requested date range.
	investorHistoryLookbackDays = 3 * 365
)

func marketInvestorFlow(d *Deps) fiber.Handler {
	return func(c *fiber.Ctx) error {
		code := normalizeStockCode(c.Params("code"))
		if code == "" {
			return errJSON(c, fiber.StatusBadRequest, "stock code required")
		}

		market := strings.ToUpper(strings.TrimSpace(c.Query("market", "J")))
		scope := normalizeInvestorScope(c.Query("scope", "ALL"))
		// Public market data is user/account independent. Sharing this cache also
		// prevents parallel desk users from multiplying the user-approved KIS calls.
		cacheKey := marketCacheKey("investor-flow", market, scope, code)
		cacheTTL := investorFlowCacheTTL
		if !kisInvestorRecordingWindow(time.Now()) {
			cacheTTL = investorFlowOffHoursTTL
		}
		return serveCachedMarket(c, cacheKey, cacheTTL, investorFlowCacheStaleTTL, func() (fiber.Map, string, error) {
			return buildInvestorFlowPayload(d, c, code, market, scope)
		})
	}
}

func buildInvestorFlowPayload(d *Deps, c *fiber.Ctx, code, market string, scope string) (fiber.Map, string, error) {
	history, basisDate, series, historyErr := fetchInvestorTradeHistory(d, c, code, market)
	if historyErr != nil {
		history = []fiber.Map{}
		basisDate = ""
	}
	estimate, estimateErr := fetchInvestorTrendEstimate(d, c, code)
	if estimateErr != nil {
		estimate = fiber.Map{
			"available": false,
			"note":      "장중 추정치는 외국인/기관만 제공되며 현재 조회에 실패했습니다.",
			"slots":     []fiber.Map{},
			"error":     estimateErr.Error(),
		}
	}
	foreignTrend, foreignTrendErr := fetchKISForeignMemberTrend(d, c, code)
	foreignTrendStatus := "live"
	if foreignTrendErr != nil {
		foreignTrend = []fiber.Map{}
		foreignTrendStatus = "unavailable"
	}
	if basisDate == "" && (foreignTrendStatus == "live" || parseBoolLoose(estimate["available"])) {
		basisDate = investorHistoryQueryDateKST(time.Now()).Format("20060102")
	}
	latestFlows := []fiber.Map{}
	dayVolume := int64(0)
	if len(history) > 0 {
		if flows, ok := history[0]["flows"].([]fiber.Map); ok {
			latestFlows = flows
		}
		dayVolume = parseInt64Loose(history[0]["volume"])
	}
	// 회원사 스냅샷은 LS t1752(members)로 대체 — 외국계 비중은 당일 누적거래량
	// 기준으로 재계산해 기존 표시를 유지한다.
	memberSnapshot, memberSnapshotErr := fetchMemberSnapshotViewLS(d, c, code, market, dayVolume)

	notes := []string{
		fmt.Sprintf("LS 과거 이력 %d거래일과 KIS 장중 추정치를 제공합니다. 확정 수급의 LS·KIS 계열은 단위·주체 동등성 확인 전까지 분리됩니다. 장중 추정치는 외국인/기관만 지원됩니다.", len(history)),
		fmt.Sprintf("0442식 선택 종목 구성은 KIS 0416 추정 슬롯으로 복원했고, 0440·0441 전체 표는 별도 데스크에서 제공합니다. 현재 기준 범위는 %s입니다.", investorScopeLabel(scope)),
	}
	if historyErr != nil {
		notes = append(notes, "LS 상세 수급 이력은 현재 조회에 실패했습니다.")
	}
	if foreignTrendErr != nil {
		notes = append(notes, "KIS 0433 외국계 시간흐름은 현재 조회에 실패했습니다.")
	} else {
		notes = append(notes, "외국계 시간흐름은 KIS 0433(KRX) 기준입니다.")
	}
	if memberSnapshotErr != nil {
		notes = append(notes, "회원사 스냅샷은 현재 조회에 실패했습니다.")
	}

	return fiber.Map{
		"code":                      code,
		"market":                    market,
		"scope":                     scope,
		"scope_label":               investorScopeLabel(scope),
		"basis_date":                basisDate,
		"realtime":                  foreignTrendStatus == "live" || parseBoolLoose(estimate["available"]),
		"flows":                     latestFlows,
		"history":                   history,
		"history_source":            "ls",
		"history_read_only":         true,
		"series":                    series,
		"intraday_estimate":         estimate,
		"foreign_time_trend":        foreignTrend,
		"foreign_time_trend_status": foreignTrendStatus,
		"member_snapshot":           memberSnapshot,
		"note":                      strings.Join(notes, " "),
	}, investorFlowTRID, nil
}

// U18: fetch independent stored source series once; never merge KIS categories into LS.
func fetchInvestorTradeHistory(d *Deps, c *fiber.Ctx, code, market string) ([]fiber.Map, string, []any, error) {
	basis := investorHistoryQueryDateKST(time.Now())
	from := basis.AddDate(0, 0, -investorHistoryLookbackDays).Format("20060102")
	to := basis.Format("20060102")
	base := "/api/ls/investor-flow/" + url.PathEscape(code) +
		"?from=" + from + "&to=" + to +
		"&side=net&exchange=" + lsExchangeForKISMarket(market)

	payload, err := fetchCoreLSPayload(d, c, base+"&unit=value")
	if err != nil {
		return nil, "", nil, err
	}
	series := asArray(payload["series"])
	if series == nil {
		return nil, "", nil, fmt.Errorf("investor source series missing")
	}
	var lsRows []any
	for _, raw := range series {
		row, ok := raw.(map[string]any)
		if ok && asString(row["source"]) == "ls" {
			lsRows = asArray(row["rows"])
		}
	}
	history := buildInvestorHistoryFromLS(lsRows, nil)
	for _, row := range history {
		row["source"] = "ls"
		row["quantity_available"] = false
		if flows, ok := row["flows"].([]fiber.Map); ok {
			for _, flow := range flows {
				delete(flow, "netQty")
			}
		}
	}
	basisDate := ""
	if len(history) > 0 {
		basisDate = asString(history[0]["date"])
	}
	return history, basisDate, series, nil
}

func fetchInvestorTrendEstimate(d *Deps, c *fiber.Ctx, code string) (fiber.Map, error) {
	raw, err := callKISInvestorSurface(d, c.Context(), kisInvestorEstimatePath, investorTrendEstimateTRID, map[string]string{
		"MKSC_SHRN_ISCD": code,
	})
	if err != nil {
		return nil, err
	}
	payload := map[string]any{}
	if err := json.Unmarshal(raw, &payload); err != nil {
		return nil, fmt.Errorf("KIS 0416 decode: %w", err)
	}
	if err := ensureKISInvestorResult(payload); err != nil {
		return nil, err
	}
	slots := make([]fiber.Map, 0)
	for _, row := range kisOutputRows(payload, "output2") {
		slot := strings.TrimSpace(asString(row["bsop_hour_gb"]))
		if slot == "" {
			continue
		}
		slots = append(slots, fiber.Map{
			"slot":              slot,
			"label":             estimateSlotLabel(slot),
			"foreignNetQty":     parseInt64Loose(row["frgn_fake_ntby_qty"]),
			"institutionNetQty": parseInt64Loose(row["orgn_fake_ntby_qty"]),
			"combinedNetQty":    parseInt64Loose(row["sum_fake_ntby_qty"]),
		})
	}
	sortFiberMaps(slots, func(left, right fiber.Map) bool {
		return parseInt64Loose(left["slot"]) < parseInt64Loose(right["slot"])
	})
	if len(slots) == 0 {
		return nil, fmt.Errorf("KIS 0416 returned empty output2")
	}
	return fiber.Map{
		"available": true,
		"source":    "kis",
		"tr":        investorTrendEstimateTRID,
		"note":      "KIS 0416 외국인·기관 장중 추정 입력 시각은 공식 안내상 변동될 수 있습니다.",
		"slots":     slots,
	}, nil
}

func estimateSlotLabel(slot string) string {
	switch slot {
	case "1":
		return "1차 추정 (09:30/10:00)"
	case "2":
		return "2차 추정 (11:20)"
	case "3":
		return "3차 추정 (13:20)"
	case "4":
		return "4차 추정 (14:30)"
	default:
		return fmt.Sprintf("%s차 추정", slot)
	}
}

func ensureKISResult(payload map[string]any) error {
	if payload == nil {
		return fmt.Errorf("empty KIS response")
	}
	if rtCode := asString(payload["rt_cd"]); rtCode != "" && rtCode != "0" {
		message := asString(payload["msg1"])
		if message == "" {
			message = "KIS request failed"
		}
		if msgCode := asString(payload["msg_cd"]); msgCode != "" {
			return fmt.Errorf("%s (msg_cd=%s, rt_cd=%s)", message, msgCode, rtCode)
		}
		return fmt.Errorf("%s (rt_cd=%s)", message, rtCode)
	}
	return nil
}
