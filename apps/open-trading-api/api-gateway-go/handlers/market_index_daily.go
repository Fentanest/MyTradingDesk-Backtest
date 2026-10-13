package handlers

// 국내 지수 일/주/월/년봉(FHKUP03500100 inquire-daily-indexchartprice)을
// core-engine canonical candle-store로 대체한다. 응답은 기존
// KIS body shape(output2: stck_bsop_date / bstp_nmix_* / acml_vol / acml_tr_pbmn,
// 최신일 우선)을 그대로 유지해 프론트(IndicesRealtimePage 등) 파싱 무변경.
//
// 매핑 가능한 지수는 core-engine과 동일한 3종(0001→001 코스피, 1001→301 코스닥,
// 2001→101 코스피200)뿐이다. 매핑 밖 코드는 KIS로 폴백하지 않고 unavailable이다.
// store seed는 일/주/월을 보유하므로 년봉(Y)은 월봉을 연 단위로 집계해 만든다.
// P4d 결론: 자동 화면의 broker 동기 프록시는 제거한다. store miss는 E1 durable
// 요청을 남긴 503으로 유지하며 LS/KIS로 되돌아가지 않는다.
// V1b 결론: 화면의 `to`는 표시 상한으로 유지하고, Toss KR 휴장 캘린더가
// 확정한 최근 거래일을 별도 required_end로 전달한다. 캘린더가 없을 때 평일
// 산술로 보충하는 안은 휴장일에 stale을 live로 만들므로 fail-closed한다.
// F-1 결론: 장중 t8429가 만든 당일 D/W/M 행은 날짜만 오늘일 뿐 미확정이다.
// output2는 calendar finality boundary까지만 노출하고, 16:20 승격기가 같은 날
// 완료 요청도 다시 조회해 확정한다. 당일 행을 날짜만 보고 확정하는 안은 9/3
// 13:38 KST의 KOSPI 6667.2를 종가로 고정한 재현 때문에 폐기했다.

import (
	"math"
	"net/url"
	"strings"
	"time"

	"github.com/gofiber/fiber/v2"
)

const (
	domesticIndexDailyChartTRID  = "FHKUP03500100"
	indexDailyChartCacheTTL      = 60 * time.Second
	indexDailyChartCacheStaleTTL = 12 * time.Hour
)

// lsUpcodeForKISIndexCode: KIS 지수코드 → LS 업종코드 (core-engine
// ls_upcode_for_kis_index_code와 동일 매핑). 매핑 없으면 "" → unavailable.
func lsUpcodeForKISIndexCode(code string) string {
	switch strings.TrimSpace(code) {
	case "0001":
		return "001"
	case "1001":
		return "301"
	case "2001":
		return "101"
	}
	return ""
}

// marketIndexDailyChart serves /inquire-daily-indexchartprice from the store for
// the three mapped indices and D/W/M/Y. Unsupported inputs stay unavailable.
func marketIndexDailyChart(d *Deps) fiber.Handler {
	return func(c *fiber.Ctx) error {
		params := map[string]string{
			"FID_COND_MRKT_DIV_CODE": strings.TrimSpace(c.Query("FID_COND_MRKT_DIV_CODE", c.Query("fid_cond_mrkt_div_code"))),
			"FID_INPUT_ISCD":         strings.TrimSpace(c.Query("FID_INPUT_ISCD", c.Query("fid_input_iscd"))),
			"FID_INPUT_DATE_1":       strings.TrimSpace(c.Query("FID_INPUT_DATE_1", c.Query("fid_input_date_1"))),
			"FID_INPUT_DATE_2":       strings.TrimSpace(c.Query("FID_INPUT_DATE_2", c.Query("fid_input_date_2"))),
			"FID_PERIOD_DIV_CODE":    strings.TrimSpace(c.Query("FID_PERIOD_DIV_CODE", c.Query("fid_period_div_code"))),
		}
		for key, value := range params {
			if value == "" {
				return errJSON(c, fiber.StatusBadRequest, "missing required query parameter: "+key)
			}
		}

		code := params["FID_INPUT_ISCD"]
		period := strings.ToUpper(params["FID_PERIOD_DIV_CODE"])
		upcode := lsUpcodeForKISIndexCode(code)
		periodSupported := period == "D" || period == "W" || period == "M" || period == "Y"
		if upcode == "" || !periodSupported {
			return indexUnavailable(c, "output2", "index code or period is not supported by the candle-store contract", nil)
		}

		from := params["FID_INPUT_DATE_1"]
		to := params["FID_INPUT_DATE_2"]
		boundary, err := latestConfirmedKRXTradingDay(c.UserContext(), d, time.Now())
		if err != nil {
			return indexUnavailable(c, "output2", err.Error(), nil)
		}
		boundary.Date = completionDate(to, boundary)
		cacheKey := marketCacheKey("index-daily-store", upcode, period, from, to)
		if entry, ok := loadFreshMarketCache(cacheKey); ok {
			cached := cloneMarketPayload(entry.payload)
			return c.JSON(addIndexFreshness(cached, asArray(cached["output2"]), boundary))
		}

		storePeriod := period
		if period == "Y" {
			storePeriod = "M" // store seed는 연봉이 없어 월봉을 연 단위로 집계
		}
		path := "/api/candles/history/index_kr/krx/" + url.PathEscape(upcode) +
			"?timeframe=" + url.QueryEscape(storePeriod) +
			"&from=" + url.QueryEscape(from) +
			"&to=" + url.QueryEscape(to) +
			"&required_end=" + url.QueryEscape(boundary.Date)
		payload, err := fetchCoreCandlePayload(d, c, path)
		if err != nil {
			if entry, ok := loadStaleMarketCache(cacheKey); ok {
				stale := cloneMarketPayload(entry.payload)
				stale = addIndexFreshness(stale, asArray(stale["output2"]), boundary)
				stale["stale"] = true
				stale["freshness"] = "stale"
				stale["stale_reason"] = err.Error()
				return c.JSON(stale)
			}
			return indexUnavailable(c, "output2", err.Error(), &boundary)
		}

		// 표시 범위가 오늘까지여도 장중 당일 row는 boundary 뒤이므로 제외한다.
		// 마감 finality 뒤에는 boundary가 오늘로 전진하고 재확정된 row가 노출된다.
		rows := indexStoreCandlesToKISOutput2(asArray(payload["candles"]), period == "Y", from, boundary.Date)
		if len(rows) == 0 {
			return indexUnavailable(c, "output2", "candle-store index series is empty", &boundary)
		}

		result := fiber.Map{
			"rt_cd":   "0",
			"msg_cd":  "STORE000",
			"msg1":    "candle-store-index-chart",
			"source":  "candle-store",
			"output2": rows,
		}
		result = addIndexFreshness(result, rows, boundary)
		storeMarketCache(cacheKey, domesticIndexDailyChartTRID, result, indexDailyChartCacheTTL, indexDailyChartCacheStaleTTL)
		return c.JSON(cloneMarketPayload(result))
	}
}

// indexStoreCandlesToKISOutput2 converts canonical candles(ts 오름차순) into KIS-shaped
// output2 rows(최신일 우선). aggregateYearly=월봉→연봉 집계.
func indexStoreCandlesToKISOutput2(rows []any, aggregateYearly bool, from, to string) []any {
	type bar struct {
		date                        string
		open, high, low, closeValue float64
		volume, turnover            float64
	}
	bars := make([]bar, 0, len(rows))
	for _, item := range rows {
		row := asMap(item)
		if row == nil {
			continue
		}
		ts := int64(math.Round(parseFloat64Loose(row["ts"])))
		if ts <= 0 {
			continue
		}
		date := time.Unix(ts, 0).UTC().Format("20060102")
		closeValue := parseFloat64Loose(row["close"])
		openValue := parseFloat64Loose(row["open"])
		if openValue == 0 {
			openValue = closeValue
		}
		highValue := parseFloat64Loose(row["high"])
		if highValue == 0 {
			highValue = closeValue
		}
		lowValue := parseFloat64Loose(row["low"])
		if lowValue == 0 {
			lowValue = closeValue
		}
		bars = append(bars, bar{
			date:       date,
			open:       openValue,
			high:       highValue,
			low:        lowValue,
			closeValue: closeValue,
			volume:     parseFloat64Loose(row["volume"]),
			turnover:   parseFloat64Loose(row["value"]),
		})
	}

	if aggregateYearly {
		aggregated := make([]bar, 0, len(bars)/12+1)
		for _, current := range bars {
			if len(current.date) < 4 {
				continue
			}
			year := current.date[:4]
			if last := len(aggregated) - 1; last >= 0 && strings.HasPrefix(aggregated[last].date, year) {
				aggregated[last].high = math.Max(aggregated[last].high, current.high)
				aggregated[last].low = math.Min(aggregated[last].low, current.low)
				aggregated[last].closeValue = current.closeValue
				aggregated[last].volume += current.volume
				aggregated[last].turnover += current.turnover
				aggregated[last].date = current.date
			} else {
				aggregated = append(aggregated, current)
			}
		}
		bars = aggregated
	}

	output := make([]any, 0, len(bars))
	// KIS output2는 최신일 우선 — 역순으로 방출하며 요청 구간으로 필터.
	for index := len(bars) - 1; index >= 0; index -= 1 {
		current := bars[index]
		if (from != "" && current.date < from) || (to != "" && current.date > to) {
			continue
		}
		output = append(output, map[string]any{
			"stck_bsop_date": current.date,
			"bstp_nmix_prpr": current.closeValue,
			"bstp_nmix_oprc": current.open,
			"bstp_nmix_hgpr": current.high,
			"bstp_nmix_lwpr": current.low,
			"acml_vol":       current.volume,
			"acml_tr_pbmn":   current.turnover,
		})
	}
	return output
}
