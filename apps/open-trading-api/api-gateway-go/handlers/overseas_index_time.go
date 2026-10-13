package handlers

// P4d 결론: 대표 해외지수 과거 시계열은 canonical index_us store만 읽는다.
// 종전 t3518 동기 프록시는 single-writer 우회라 제거했고, store miss는 E1 durable
// 요청으로 남긴다. 현재가·호가 같은 당일 live 표면의 LS 경계는 그대로 분리한다.

import (
	"net/url"
	"strconv"
	"strings"
	"time"

	"github.com/gofiber/fiber/v2"
)

const (
	overseasIndexSeriesCacheTTL      = 60 * time.Second
	overseasIndexSeriesCacheStaleTTL = 12 * time.Hour
	overseasQuoteDetailCacheTTL      = 15 * time.Minute
	overseasQuoteDetailStaleTTL      = 24 * time.Hour
)

func RegisterOverseasQuoteCustom(g fiber.Router, d *Deps) {
	// generated KIS index routes stay available to the explicit API explorer.
	// Automatic UI consumers use this candle-store-only route instead.
	g.Get("/index-series/:code", marketOverseasIndexSeries(d))
	// generated KIS /price-detail과 별도인 LS-only normalized hero 경로.
	g.Get("/ls-detail/:symbol", marketOverseasQuoteDetailLS(d))
	g.Get("/orderbook/:symbol", marketOverseasOrderbookLS(d))
	g.Get("/community-media", marketCommunityMedia())
}

func marketOverseasQuoteDetailLS(d *Deps) fiber.Handler {
	return func(c *fiber.Ctx) error {
		symbol := strings.ToUpper(strings.TrimSpace(c.Params("symbol")))
		if symbol == "" || len(symbol) > 16 {
			return errJSON(c, fiber.StatusBadRequest, "overseas symbol required")
		}
		exchange := strings.ToUpper(strings.TrimSpace(c.Query("exchange", "NAS")))
		cacheKey := marketCacheKey("overseas-quote-detail-ls", symbol, exchange)
		if entry, ok := loadFreshMarketCache(cacheKey); ok {
			return c.JSON(cloneMarketPayload(entry.payload))
		}
		path := "/api/ls/overseas-quote/" + url.PathEscape(symbol) +
			"?exchange=" + url.QueryEscape(exchange)
		payload, err := fetchCoreLSPayload(d, c, path)
		if err != nil {
			if entry, ok := loadStaleMarketCache(cacheKey); ok {
				stale := cloneMarketPayload(entry.payload)
				stale["stale"] = true
				stale["stale_reason"] = err.Error()
				return c.JSON(stale)
			}
			return c.Status(fiber.StatusServiceUnavailable).JSON(fiber.Map{
				"source": "ls-g3101", "tr": "g3101", "symbol": symbol,
				"unavailable": true, "unavailable_reason": err.Error(),
			})
		}
		result := fiber.Map(payload)
		storeMarketCache(
			cacheKey,
			"LS-g3101",
			result,
			overseasQuoteDetailCacheTTL,
			overseasQuoteDetailStaleTTL,
		)
		return c.JSON(cloneMarketPayload(result))
	}
}

func marketOverseasOrderbookLS(d *Deps) fiber.Handler {
	return func(c *fiber.Ctx) error {
		symbol := strings.ToUpper(strings.TrimSpace(c.Params("symbol")))
		if symbol == "" || len(symbol) > 20 {
			return errJSON(c, fiber.StatusBadRequest, "overseas symbol required")
		}
		if d.MarketData == nil {
			return errJSON(c, fiber.StatusServiceUnavailable, "LS market-data bus is unavailable")
		}
		quotes, quoteErr := d.MarketData.BatchLast(c.Context(), []string{symbol})
		books, bookErr := d.MarketData.BatchOrderbook(c.Context(), []string{symbol})
		quote := quotes[symbol]
		book := books[symbol]
		now := time.Now()
		if quoteErr != nil || bookErr != nil || !quote.FromTradingDay(now) || !book.FromTradingDay(now) {
			return c.Status(fiber.StatusServiceUnavailable).JSON(fiber.Map{
				"status": "error", "source": "ls-gsc-gsh", "unavailable": true,
				"message": "same-trading-day LS GSC/GSH snapshot is unavailable",
			})
		}
		return c.JSON(fiber.Map{
			"status": "success",
			"data": fiber.Map{
				"stock_code": symbol, "stock_name": symbol, "source": "ls-gsc-gsh",
				"current_price": quote.Price, "open_price": quote.Open,
				"high_price": quote.High, "low_price": quote.Low,
				"ask_prices": book.AskPrices, "ask_volumes": book.AskVolumes,
				"bid_prices": book.BidPrices, "bid_volumes": book.BidVolumes,
				"total_ask_volume": book.TotalAskVolume, "total_bid_volume": book.TotalBidVolume,
				"trade_date": quote.Date, "trade_time": quote.TradeTime,
				"session": quote.Session, "session_code": quote.SessionCode,
				"tz": quote.TZ, "recv_ts": quote.RecvTs,
				"quote_model": "ls_realtime_gsc_gsh_10_level",
			},
		})
	}
}

func marketOverseasIndexSeries(d *Deps) fiber.Handler {
	// P4d: E2 index store is the sole historical source. Missing unseeded
	// intervals become E1 store-miss requests instead of synchronous t3518 calls.
	return func(c *fiber.Ctx) error {
		code := strings.ToUpper(strings.TrimPrefix(strings.TrimSpace(c.Params("code")), "."))
		switch code {
		case "SPX", "COMP", "IXIC", "DJI":
		default:
			return errJSON(c, fiber.StatusBadRequest, "unsupported candle-store index code")
		}
		timeframe := strings.ToLower(strings.TrimSpace(c.Query("timeframe", "1m")))
		switch timeframe {
		case "1m", "3m", "5m", "10m", "15m", "30m", "60m", "1d", "1w", "1mo":
		default:
			return errJSON(c, fiber.StatusBadRequest, "unsupported candle-store index timeframe")
		}
		count, err := strconv.Atoi(strings.TrimSpace(c.Query("count", "500")))
		if err != nil {
			return errJSON(c, fiber.StatusBadRequest, "count must be an integer")
		}
		count = clampInt(count, 2, 500)
		cacheKey := marketCacheKey("overseas-index-store", code, timeframe, strconv.Itoa(count))
		if entry, ok := loadFreshMarketCache(cacheKey); ok {
			return c.JSON(cloneMarketPayload(entry.payload))
		}
		symbol := map[string]string{"SPX": "SPI@SPX", "COMP": "NAS@IXIC", "IXIC": "NAS@IXIC", "DJI": "DJI@DJI"}[code]
		path := "/api/candles/history/index_us/us/" + url.PathEscape(symbol) +
			"?timeframe=" + url.QueryEscape(timeframe) + "&limit=" + strconv.Itoa(count)
		payload, err := fetchCoreCandlePayload(d, c, path)
		if err != nil || len(asArray(payload["candles"])) == 0 {
			if entry, ok := loadStaleMarketCache(cacheKey); ok {
				stale := cloneMarketPayload(entry.payload)
				stale["stale"] = true
				stale["stale_reason"] = "candle-store index series is unavailable"
				return c.JSON(stale)
			}
			return c.Status(fiber.StatusServiceUnavailable).JSON(fiber.Map{
				"source": "candle-store", "candles": []any{}, "unavailable": true,
				"unavailable_reason": "candle-store index series is unavailable",
			})
		}
		result := fiber.Map{
			"source": "candle-store", "code": code, "timeframe": timeframe,
			"candles": payload["candles"], "count": len(asArray(payload["candles"])),
		}
		storeMarketCache(cacheKey, "candle-store-index", result, overseasIndexSeriesCacheTTL, overseasIndexSeriesCacheStaleTTL)
		return c.JSON(cloneMarketPayload(result))
	}
}
