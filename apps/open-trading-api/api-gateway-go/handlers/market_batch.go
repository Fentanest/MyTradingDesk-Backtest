package handlers

import (
	"fmt"
	"math"
	"strconv"
	"strings"
	"time"

	"github.com/gofiber/fiber/v2"

	"github.com/koreainvestment/open-trading-api/api-gateway-go/marketdata"
)

const (
	batchPriceTRID     = "LS-MD-BATCH"
	batchPriceMaxCodes = 30
)

// marketBatchPrices serves 관심종목 멀티시세 from the LS realtime bus only.
// 누락 종목이나 축 불일치는 다른 증권사 값으로 조용히 채우지 않고 missing_codes 로
// 자기서술한다. 이 경로는 30초 recorder와 UI poll의 공용 자동 소비자이므로 KIS
// 멀티시세를 폴백으로 두면 LS 장애가 곧 KIS 호출 폭주로 바뀐다.
//
// 세션 규칙(11~12): LS 피드는 **자기가 구독한 축 하나**만 담는 단일 스냅샷이다
// (`md:last` 에 venue 차원이 없다). 예전에는 요청 market(J/NX/UN)을 그대로 라벨로만
// 돌려줬는데, 그러면 배포 기본값(feed_mode=unified)에서 J/NX 탭 사이드바·스파크라인이
// **통합 값에 J/NX 도장만 찍힌 것**을 봤다 — 규칙 12 가 금지한 "다른 세션 값 덮어쓰기".
// 이제 버스 축과 요청 축이 같을 때만 LS 를 쓰고, 다르면 unavailable 로 남긴다.
func marketBatchPrices(d *Deps) fiber.Handler {
	return func(c *fiber.Ctx) error {
		codes := parseBatchStockCodes(c.Query("codes"))
		if len(codes) == 0 {
			return errJSON(c, fiber.StatusBadRequest, "codes query required")
		}
		if len(codes) > batchPriceMaxCodes {
			return errJSON(c, fiber.StatusBadRequest, fmt.Sprintf("up to %d codes per request", batchPriceMaxCodes))
		}

		market := strings.ToUpper(strings.TrimSpace(c.Query("market", "J")))
		maxQuoteAge := parseBatchQuoteMaxAge(c.Query("max_age_ms"))

		// 1) LS 실시간 버스(md:last) — 요청 축을 버스가 실제로 싣고 있을 때만.
		lsRows := map[string]fiber.Map{}
		if d.MarketData != nil && lsBusServesVenue(c.Context(), d, venueForMarket(market)) {
			if quotes, err := d.MarketData.BatchLast(c.Context(), codes); err == nil {
				now := time.Now()
				books := map[string]marketdata.Orderbook{}
				if fetched, obErr := d.MarketData.BatchOrderbook(c.Context(), codes); obErr == nil {
					books = fetched
				}
				for _, code := range codes {
					quote := quotes[code]
					// 전일 스냅샷은 unavailable로 둔다(md:last TTL 26h → 경계는 payload date).
					// max_age_ms는 watch-bot처럼 주문 판단에 쓰는 소비자가 요청하는 엄격한
					// 수신 신선도다. 일반 UI 호출은 이를 생략해 저유동 종목까지 무조건
					// stale 처리하지 않는다.
					if !quote.Present || quote.Price <= 0 || !quote.FromTradingDay(now) ||
						!batchQuoteFreshEnough(quote, now, maxQuoteAge) {
						continue
					}
					lsRows[code] = lsBatchPriceRow(code, market, quote, books[code])
				}
			}
		}

		missing := make([]string, 0, len(codes))
		for _, code := range codes {
			if _, ok := lsRows[code]; !ok {
				missing = append(missing, code)
			}
		}

		prices := make([]fiber.Map, 0, len(codes))
		for _, code := range codes {
			if row, ok := lsRows[code]; ok {
				prices = append(prices, row)
			}
		}

		result := fiber.Map{
			"market":          market,
			"requested_count": len(codes),
			"count":           len(prices),
			"prices":          prices,
			"source":          "ls-redis",
		}
		if len(missing) > 0 {
			result["unavailable"] = true
			result["missing_codes"] = missing
			result["unavailable_reason"] = "requested LS session snapshots are unavailable"
		}
		return c.JSON(successEnvelope(batchPriceTRID, result))
	}
}

// lsBatchPriceRow maps one LS md:last snapshot (+ optional md:orderbook best levels)
// to the KIS 멀티시세 row shape consumers already parse. stock_name/w52 are not on
// the LS tick and stay empty/0 (the desk keeps names locally; w52 was already 0 on
// the KIS path too). turnover is intentionally omitted (LS 단위 미확정 — the client
// derives it from price*volume, same as the LS poll/stream path).
func lsBatchPriceRow(code, market string, quote marketdata.Quote, book marketdata.Orderbook) fiber.Map {
	change := normalizedLSChange(quote)
	askPrice := 0
	bidPrice := 0
	if book.Present {
		if len(book.AskPrices) > 0 {
			askPrice = int(math.Round(book.AskPrices[0]))
		}
		if len(book.BidPrices) > 0 {
			bidPrice = int(math.Round(book.BidPrices[0]))
		}
	}
	row := fiber.Map{
		"stock_code":     code,
		"stock_name":     "",
		"market":         market,
		"price":          int(math.Round(quote.Price)),
		"change":         int(math.Round(change)),
		"change_rate":    quote.ChangePct,
		"open":           int(math.Round(quote.Open)),
		"high":           int(math.Round(quote.High)),
		"low":            int(math.Round(quote.Low)),
		"volume":         int(math.Round(quote.AccVolume)),
		"turnover":       0,
		"previous_close": int(math.Round(quote.Price - change)),
		"ask_price":      askPrice,
		"bid_price":      bidPrice,
		"w52_high":       0,
		"w52_low":        0,
		"source":         "ls-redis",
		"recv_ts":        quote.RecvTs,
	}
	// 체결강도(LS chdegree): md:last에 있을 때만 실어 "데이터 없음"을 0과 구분한다.
	if quote.Strength != nil {
		row["strength"] = *quote.Strength
	}
	return row
}

// normalizedLSChange returns the signed 전일대비 for an LS snapshot. The feed already
// normalizes the sign (redisbus normalizeChangeSign), but keep the same defensive
// check the frontend applies in case an unsigned frame slips through.
func normalizedLSChange(quote marketdata.Quote) float64 {
	change := quote.Change
	if quote.ChangePct < 0 && change > 0 {
		return -change
	}
	if quote.ChangePct > 0 && change < 0 {
		return -change
	}
	return change
}

func parseBatchQuoteMaxAge(raw string) time.Duration {
	millis, err := strconv.ParseInt(strings.TrimSpace(raw), 10, 64)
	if err != nil || millis <= 0 {
		return 0
	}
	// 이 endpoint의 엄격 신선도 노브는 주문/상태 소비용이다. 비정상적으로 큰
	// 값으로 거래일 가드를 대체하지 못하도록 1분에서 제한한다.
	if millis > 60_000 {
		millis = 60_000
	}
	return time.Duration(millis) * time.Millisecond
}

func batchQuoteFreshEnough(quote marketdata.Quote, now time.Time, maxAge time.Duration) bool {
	if maxAge <= 0 {
		return true
	}
	if quote.RecvTs <= 0 {
		return false
	}
	age := now.Sub(time.UnixMilli(quote.RecvTs))
	return age >= 0 && age <= maxAge
}

func parseBatchStockCodes(raw string) []string {
	if raw == "" {
		return nil
	}

	seen := make(map[string]struct{})
	codes := make([]string, 0, batchPriceMaxCodes)
	for _, field := range strings.FieldsFunc(raw, func(r rune) bool {
		return r == ',' || r == ';' || r == '|' || r == '\n' || r == '\r' || r == '\t' || r == ' '
	}) {
		code := normalizeStockCode(field)
		if code == "" {
			continue
		}
		if _, ok := seen[code]; ok {
			continue
		}
		seen[code] = struct{}{}
		codes = append(codes, code)
	}
	return codes
}
