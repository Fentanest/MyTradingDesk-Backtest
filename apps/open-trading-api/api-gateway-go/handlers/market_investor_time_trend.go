package handlers

// 시장 전체 시간대별 투자자 매매추이.
//
// 사용자 2026-09-01 결정으로 데스크가 실제 소비하는 KRX(K) 코스피/코스닥
// 당일·금액 축은 KIS 0403(FHPTJ04030000) 스냅샷을 1분마다 영속 기록한 계열을
// 공급한다. 공식 샘플이 확인하지 않은 NXT/통합 및 KOSPI200·전일·수량 축은 기존
// LS t1602 의미를 유지한다. 다른 축에 KRX 값을 붙이는 downgrade는 하지 않는다.
//
// 단위(실측 근거): t1602 금액(gubun1=2)은 백만원 — 같은 날 t1602 summary가
// t1665 sa_xx(백만원, market_ls_source.go에서 KIS ntby_tr_pbmn 규약과 대조
// 완료)와 완전 일치함을 2026-07-31 데이터로 확인했다. 수량(gubun1=1) 스케일은
// 미검증이라 프론트 기본 경로는 금액만 쓴다.
//
// 호출량: t1602는 연속조회로 요청당 LS 3~4콜(글로벌 ≤1req/s 공유)이라 반드시
// 이 캐시(60s) 뒤에서만 호출한다 — 프론트 폴링도 60s 이상(CLAUDE.md 규칙 7).

import (
	"net/url"
	"strings"
	"time"

	"github.com/gofiber/fiber/v2"
)

const (
	investorTimeTrendTRID     = "INVESTOR-TIME-TREND-LS"
	investorTimeTrendCacheTTL = 60 * time.Second
	investorTimeTrendStaleTTL = 20 * time.Minute
)

// marketInvestorTimeTrend GET /api/markets/investor-time-trend
//
//	?market=kospi(기본)|kosdaq|kospi200
//	&unit=value(금액, 기본)|volume(수량)
//	&day=today(기본)|prev
//	&exchange=K(기본)|N|U — t1602 exchgubun 스펙 그대로(그외 입력은 KRX 처리)
//
// 응답 data는 core-engine 페이로드 그대로(rows[].investors 는 InvestorBreakdown
// 필드명) — 주체 라벨 매핑은 프론트 몫. LS는 사용자/모드와 무관한 시장 데이터라
// 캐시 키에 user/mode를 넣지 않는다(전 사용자 공유가 호출량에 유리).
func marketInvestorTimeTrend(d *Deps) fiber.Handler {
	return func(c *fiber.Ctx) error {
		market := strings.ToLower(strings.TrimSpace(c.Query("market", "kospi")))
		switch market {
		case "kospi", "kosdaq", "kospi200":
		default:
			return errJSON(c, fiber.StatusBadRequest, "market must be kospi | kosdaq | kospi200")
		}
		unit := strings.ToLower(strings.TrimSpace(c.Query("unit", "value")))
		if unit != "value" && unit != "volume" {
			return errJSON(c, fiber.StatusBadRequest, "unit must be value | volume")
		}
		day := strings.ToLower(strings.TrimSpace(c.Query("day", "today")))
		if day != "today" && day != "prev" {
			return errJSON(c, fiber.StatusBadRequest, "day must be today | prev")
		}
		exchange := strings.ToUpper(strings.TrimSpace(c.Query("exchange", "K")))
		switch exchange {
		case "K", "N", "U":
		default:
			return errJSON(c, fiber.StatusBadRequest, "exchange must be K | N | U")
		}

		cacheKey := marketCacheKey("investor-time-trend", market, unit, day, exchange)
		if entry, ok := loadFreshMarketCache(cacheKey); ok {
			return c.JSON(successEnvelope(entry.trID, cloneMarketPayload(entry.payload)))
		}

		if exchange == "K" && day == "today" && unit == "value" && (market == "kospi" || market == "kosdaq") {
			if d.InvestorKIS == nil {
				return c.JSON(successEnvelope(kisInvestorMarketTRID, unavailableKISInvestorSnapshot(market, "KIS investor recorder is unavailable")))
			}
			result := d.InvestorKIS.Snapshot(c.Context(), market)
			storeMarketCache(cacheKey, kisInvestorMarketTRID, result, investorTimeTrendCacheTTL, investorTimeTrendStaleTTL)
			return c.JSON(successEnvelope(kisInvestorMarketTRID, cloneMarketPayload(result)))
		}

		query := url.Values{}
		query.Set("market", market)
		query.Set("unit", unit)
		query.Set("day", day)
		query.Set("exchange", exchange)
		payload, err := fetchCoreLSPayload(d, c, "/api/ls/investor-time-trend?"+query.Encode())
		if err != nil {
			if entry, ok := loadStaleMarketCache(cacheKey); ok {
				stale := cloneMarketPayload(entry.payload)
				stale["stale"] = true
				stale["stale_reason"] = err.Error()
				return c.JSON(successEnvelope(entry.trID, stale))
			}
			return errJSON(c, fiber.StatusBadGateway, err.Error())
		}

		result := fiber.Map(payload)
		storeMarketCache(
			cacheKey,
			investorTimeTrendTRID,
			result,
			investorTimeTrendCacheTTL,
			investorTimeTrendStaleTTL,
		)
		return c.JSON(successEnvelope(investorTimeTrendTRID, cloneMarketPayload(result)))
	}
}
