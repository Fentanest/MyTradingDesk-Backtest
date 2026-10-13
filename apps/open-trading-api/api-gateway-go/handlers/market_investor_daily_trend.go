package handlers

// 시장 전체 일별 투자자 매매추이 — core-engine `/api/ls/investor-trend`
// (LS t1665 기간별투자자매매추이) 프록시.
//
// t1602는 장중 시간대별 누적 곡선이고 t1665는 실제 거래일이 포함된 일별 자료다.
// 일별 0404 의미를 보존하는 화면은 이 경로의 최신 row.date를 기준일로 사용하며,
// 브라우저의 KST 오늘을 거래일로 꾸며 붙이지 않는다.

import (
	"net/url"
	"strings"
	"time"

	"github.com/gofiber/fiber/v2"
)

const (
	investorDailyTrendTRID     = "INVESTOR-DAILY-TREND-LS"
	investorDailyTrendCacheTTL = 5 * time.Minute
	investorDailyTrendStaleTTL = 24 * time.Hour
)

func marketInvestorDailyTrend(d *Deps) fiber.Handler {
	return func(c *fiber.Ctx) error {
		market := strings.ToLower(strings.TrimSpace(c.Query("market", "kospi")))
		switch market {
		case "kospi", "kosdaq", "kospi200":
		default:
			return errJSON(c, fiber.StatusBadRequest, "market must be kospi | kosdaq | kospi200")
		}
		exchange := strings.ToUpper(strings.TrimSpace(c.Query("exchange", "K")))
		switch exchange {
		case "K", "N", "U":
		default:
			return errJSON(c, fiber.StatusBadRequest, "exchange must be K | N | U")
		}

		cacheKey := marketCacheKey("investor-daily-trend", market, exchange)
		if entry, ok := loadFreshMarketCache(cacheKey); ok {
			return c.JSON(successEnvelope(entry.trID, cloneMarketPayload(entry.payload)))
		}

		query := url.Values{}
		query.Set("market", market)
		query.Set("period", "D")
		query.Set("exchange", exchange)
		payload, err := fetchCoreLSPayload(d, c, "/api/ls/investor-trend?"+query.Encode())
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
			investorDailyTrendTRID,
			result,
			investorDailyTrendCacheTTL,
			investorDailyTrendStaleTTL,
		)
		return c.JSON(successEnvelope(investorDailyTrendTRID, cloneMarketPayload(result)))
	}
}
