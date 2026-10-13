package handlers

// F-1 결론: 대표지수 카드/목록의 현재값은 LS t1511 root quote가 소유하고,
// E2 canonical store는 당일 과거 점과 차트만 소유한다. V1c에서 root quote까지
// 막아 store 종가를 실시간 카드로 쓰게 한 선택은 폐기한다. 반대로 t8409를 UI가
// 직접 걷게 하는 안도 단일 writer를 우회하므로 복원하지 않는다.
// F2 결론: KIS 호환 행에는 구간 거래량(cntg_vol)과 당일 누적(acml_vol)을 함께 낸다.
// 구간값을 생략하고 누적값만 내는 안은 차트 막대가 누적량으로 커지는 회귀를 만들어 기각했다.
// V1b 결론: Toss KR 휴장 캘린더가 확정한 최근 거래일을 required_end로 보내며,
// 캘린더 unavailable이면 fail-closed한다. limit=500만으로 최신성을 추측하는 안은
// 9/1에 멈춘 파일을 정상 응답으로 만들었으므로 폐기했다.

import (
	"math"
	"net/url"
	"sort"
	"strconv"
	"strings"
	"time"

	"github.com/gofiber/fiber/v2"
)

const domesticIndexTimepriceTRID = "FHPUP02110200"

const (
	indexMinuteChartCacheTTL   = 15 * time.Second
	indexMinuteChartCacheStale = 60 * time.Second
)

func marketIndexTimeprice(d *Deps) fiber.Handler {
	return func(c *fiber.Ctx) error {
		params := map[string]string{
			"FID_INPUT_HOUR_1":       strings.TrimSpace(c.Query("FID_INPUT_HOUR_1", c.Query("fid_input_hour_1"))),
			"FID_INPUT_ISCD":         strings.TrimSpace(c.Query("FID_INPUT_ISCD", c.Query("fid_input_iscd"))),
			"FID_COND_MRKT_DIV_CODE": strings.TrimSpace(c.Query("FID_COND_MRKT_DIV_CODE", c.Query("fid_cond_mrkt_div_code"))),
		}
		for key, value := range params {
			if value == "" {
				return errJSON(c, fiber.StatusBadRequest, "missing required query parameter: "+key)
			}
		}

		upcode := lsUpcodeForKISIndexCode(params["FID_INPUT_ISCD"])
		seconds, secondsErr := strconv.Atoi(params["FID_INPUT_HOUR_1"])
		if upcode == "" || secondsErr != nil || seconds <= 0 || seconds%60 != 0 {
			return indexUnavailable(c, "output", "index code or interval is not supported by the candle-store contract", nil)
		}
		ncnt := seconds / 60
		if ncnt != 1 && ncnt != 3 && ncnt != 5 && ncnt != 10 && ncnt != 15 && ncnt != 30 && ncnt != 60 {
			return indexUnavailable(c, "output", "index interval is not supported by the candle-store contract", nil)
		}
		cacheKey := marketCacheKey("index-root-live", upcode, strconv.Itoa(ncnt))
		if entry, ok := loadFreshMarketCache(cacheKey); ok {
			return c.JSON(cloneMarketPayload(entry.payload))
		}

		now := time.Now()
		quote, quoteErr := fetchCoreLSPayload(d, c, "/api/ls/index-quote/"+url.PathEscape(upcode))
		liveRow := indexRootQuoteToKISOutput(quote, upcode, now)
		if quoteErr != nil || liveRow == nil {
			if entry, ok := loadStaleMarketCache(cacheKey); ok {
				stale := cloneMarketPayload(entry.payload)
				stale["freshness"] = "stale"
				stale["stale"] = true
				stale["stale_reason"] = "LS t1511 representative index quote is unavailable"
				return c.JSON(stale)
			}
			return indexRootQuoteUnavailable(c, "LS t1511 representative index quote is unavailable")
		}

		result := fiber.Map{
			"rt_cd":        "0",
			"msg_cd":       "LS1511_LIVE",
			"msg1":         "ls-representative-index-live-with-store-chart",
			"source":       "ls-t1511",
			"freshness":    "fresh",
			"quote_as_of":  now.In(kstZone).Format(time.RFC3339),
			"live_quote":   liveRow,
			"chart_source": "candle-store",
			"output":       []any{},
		}

		boundary, calendarErr := latestConfirmedKRXTradingDay(c.UserContext(), d, now)
		if calendarErr != nil {
			result["chart_freshness"] = "unavailable"
			result["chart_stale_reason"] = calendarErr.Error()
		} else {
			path := "/api/candles/history/index_kr/krx/" + url.PathEscape(upcode) +
				"?timeframe=" + url.QueryEscape(strconv.Itoa(ncnt)+"m") + "&limit=500" +
				"&required_end=" + url.QueryEscape(boundary.Date)
			payload, storeErr := fetchCoreCandlePayload(d, c, path)
			rows := indexMinuteCandlesToKISOutput(asArray(payload["candles"]))
			if storeErr != nil || len(rows) == 0 {
				result["chart_freshness"] = "unavailable"
				result["chart_stale_reason"] = "candle-store index window is unavailable"
			} else {
				chartMeta := addIndexFreshness(fiber.Map{}, rows, boundary)
				result["output"] = rows
				result["chart_data_as_of"] = chartMeta["data_as_of"]
				result["chart_expected_data_as_of"] = chartMeta["expected_data_as_of"]
				result["chart_freshness"] = chartMeta["freshness"]
				if reason, ok := chartMeta["stale_reason"]; ok {
					result["chart_stale_reason"] = reason
				}
			}
		}
		storeMarketCache(cacheKey, domesticIndexTimepriceTRID, result, indexMinuteChartCacheTTL, indexMinuteChartCacheStale)
		return c.JSON(cloneMarketPayload(result))
	}
}

// indexRootQuoteToKISOutput maps the official t1511 root quote to the existing
// KIS-shaped frontend vocabulary. Change is derived from current/previous index
// values instead of guessing whether LS's sign-separated change field is signed.
func indexRootQuoteToKISOutput(payload map[string]any, expectedUpcode string, now time.Time) map[string]any {
	if asString(payload["upcode"]) != expectedUpcode {
		return nil
	}
	price := parseFloat64Loose(payload["index_value"])
	if price <= 0 {
		return nil
	}
	previous := parseFloat64Loose(payload["prev_index"])
	change := parseFloat64Loose(payload["change"])
	changePct := parseFloat64Loose(payload["diff_pct"])
	if previous > 0 {
		change = price - previous
		changePct = change / previous * 100
	}
	clock := now.In(kstZone)
	return map[string]any{
		"stck_bsop_date":      clock.Format("20060102"),
		"bsop_hour":           clock.Format("150405"),
		"bstp_nmix_prpr":      price,
		"bstp_nmix_oprc":      parseFloat64Loose(payload["open"]),
		"bstp_nmix_hgpr":      parseFloat64Loose(payload["high"]),
		"bstp_nmix_lwpr":      parseFloat64Loose(payload["low"]),
		"bstp_nmix_prdy_vrss": change,
		"bstp_nmix_prdy_ctrt": changePct,
		"acml_vol":            parseFloat64Loose(payload["volume"]),
	}
}

func indexRootQuoteUnavailable(c *fiber.Ctx, reason string) error {
	return c.Status(fiber.StatusServiceUnavailable).JSON(fiber.Map{
		"rt_cd": "1", "msg_cd": "LS_UNAVAILABLE", "msg1": reason,
		"source": "ls-t1511", "output": []any{}, "live_quote": nil,
		"unavailable": true, "unavailable_reason": reason,
		"freshness": "unavailable", "stale_reason": reason,
	})
}

// indexMinuteCandlesToKISOutput converts the bounded canonical-store window into
// FHPUP02110200's output shape. Previous-day bars are used only to derive
// previous-close change; the response itself contains the latest KST date so the
// tile never draws several days with duplicate HH:MM labels.
func indexMinuteCandlesToKISOutput(candles []any) []any {
	type bar struct {
		ts                             int64
		open, high, low, close, volume float64
	}
	bars := make([]bar, 0, len(candles))
	for _, item := range candles {
		row := asMap(item)
		if row == nil {
			continue
		}
		ts := int64(math.Round(parseFloat64Loose(row["ts"])))
		closeValue := parseFloat64Loose(row["close"])
		if ts <= 0 || closeValue == 0 {
			continue
		}
		bars = append(bars, bar{
			ts: ts, open: parseFloat64Loose(row["open"]),
			high: parseFloat64Loose(row["high"]), low: parseFloat64Loose(row["low"]),
			close: closeValue, volume: parseFloat64Loose(row["volume"]),
		})
	}
	if len(bars) == 0 {
		return nil
	}
	sort.Slice(bars, func(left, right int) bool { return bars[left].ts < bars[right].ts })
	latestDate := time.Unix(bars[len(bars)-1].ts, 0).In(kstZone).Format("20060102")
	previousClose := 0.0
	for index := len(bars) - 1; index >= 0; index -= 1 {
		if time.Unix(bars[index].ts, 0).In(kstZone).Format("20060102") != latestDate {
			previousClose = bars[index].close
			break
		}
	}
	latestClose := bars[len(bars)-1].close
	change := 0.0
	changePct := 0.0
	if previousClose != 0 {
		change = latestClose - previousClose
		changePct = change / previousClose * 100
	}
	rows := make([]any, 0, len(bars))
	cumulativeVolume := 0.0
	for _, current := range bars {
		clock := time.Unix(current.ts, 0).In(kstZone)
		if clock.Format("20060102") != latestDate {
			continue
		}
		cumulativeVolume += current.volume
		rows = append(rows, map[string]any{
			"stck_bsop_date":      latestDate,
			"bsop_hour":           clock.Format("150405"),
			"bstp_nmix_prpr":      current.close,
			"bstp_nmix_oprc":      current.open,
			"bstp_nmix_hgpr":      current.high,
			"bstp_nmix_lwpr":      current.low,
			"bstp_nmix_prdy_vrss": change,
			"bstp_nmix_prdy_ctrt": changePct,
			"cntg_vol":            current.volume,
			"acml_vol":            cumulativeVolume,
		})
	}
	return rows
}
