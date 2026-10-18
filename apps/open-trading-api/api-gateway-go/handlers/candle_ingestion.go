// U5/U18: US equity supplement is retired; KIS collects domestic equity and investor flow.
// N7-§9-O adds bounded read-only summary/detail routes. The legacy status and
// registration remain compatible; observation GETs never enter provider code.
// NAS/NYS/AMS and MODP=1. Y/minute synthesis and a generic proxy were rejected.
// N7-D returns the exact existing response bytes with their hash. Re-encoding
// the parsed map as provider evidence was rejected because whitespace and number
// representations would no longer match the retained response SHA-256.
package handlers

// Track E provider boundary for the core-owned candle writer. These routes are
// mounted below /internal, never the browser API. Conclusion (2026-09-02): the
// KIS bond chart uses only the official B/ISIN query pair and header continuation;
// date/period guesses were rejected because the current official sample has no
// such fields. The KIS origin gate and Toss symbol/rate gate independently
// re-check the exact daily-bond contracts. V1a/BL-3 add one temporary
// evidence-only overseas-index query: its handler fixes N, maps only official
// master/example symbols, accepts D/W and exactly 27 approved logical tuples,
// and derives narrow target-centered date windows. An attempted target-ending D
// window was rejected after live KIS returned no rows for the one missing target;
// the previously verified symmetric window is retained. SOXX remains in the same
// logical registry but terminates as provider_no_data before the KIS client
// because no official KIS symbol was verified. Guessing an empty or third-party symbol and reusing
// the generated quote proxy were rejected because they would permit calls
// outside the approved symbol/period/date boundary. No generic proxy, UI
// fallback, order, or account surface is reachable from this router. N7-C adds
// one production fallback tuple for domestic equity: GET
// FHKST03010100 only, with handler-validated J/NX/UN + D/W/M/Y + bounded dates.
// Reusing the generated/manual proxy was rejected because it would let callers
// widen the tuple or reach this provider from a browser path.

import (
	"crypto/sha256"
	"encoding/json"
	"fmt"
	"net/http"
	"strconv"
	"strings"
	"time"

	"github.com/gofiber/fiber/v2"
)

const bondSecurityChartPath = "/uapi/domestic-bond/v1/quotations/inquire-daily-itemchartprice"
const bondSecurityChartTR = "FHKBJ773701C0"
const bondSecurityMaxPages = 10

const overseasIndexEvidencePath = "/uapi/overseas-price/v1/quotations/inquire-daily-chartprice"
const overseasIndexEvidenceTR = "FHKST03030100"

const domesticEquityChartPath = "/uapi/domestic-stock/v1/quotations/inquire-daily-itemchartprice"
const domesticEquityChartTR = "FHKST03010100"
const domesticMinuteChartPath = "/uapi/domestic-stock/v1/quotations/inquire-time-dailychartprice"
const domesticMinuteChartTR = "FHKST03010230"

const executionWindowStartHeader = "X-MTD-Execution-Window-Start"
const executionWindowEndHeader = "X-MTD-Execution-Window-End"

type ingestionExecutionWindow struct {
	startUTC int64
	endUTC   int64
}

type queuedOutsideWindowError struct{}

func (*queuedOutsideWindowError) Error() string { return "queued_outside_window" }

func parseIngestionExecutionWindow(period, startRaw, endRaw string) (*ingestionExecutionWindow, error) {
	if period != "W" && period != "M" && period != "Y" {
		return nil, nil
	}
	start, startErr := strconv.ParseInt(strings.TrimSpace(startRaw), 10, 64)
	end, endErr := strconv.ParseInt(strings.TrimSpace(endRaw), 10, 64)
	if startErr != nil || endErr != nil {
		return nil, fmt.Errorf("execution_window_required")
	}
	if end-start != int64((5*time.Hour)/time.Second) {
		return nil, fmt.Errorf("execution_window_invalid")
	}
	location, err := time.LoadLocation("America/New_York")
	if err != nil {
		return nil, fmt.Errorf("execution_window_timezone_unavailable")
	}
	local := time.Unix(start, 0).UTC().In(location)
	if (local.Weekday() != time.Friday && local.Weekday() != time.Saturday) ||
		local.Hour() != 20 || local.Minute() != 10 || local.Second() != 0 {
		return nil, fmt.Errorf("execution_window_invalid")
	}
	return &ingestionExecutionWindow{startUTC: start, endUTC: end}, nil
}

func (window *ingestionExecutionWindow) beforeSend() error {
	return window.allowsAt(time.Now())
}

func (window *ingestionExecutionWindow) allowsAt(at time.Time) error {
	if window == nil {
		return nil
	}
	now := at.UTC().Unix()
	if now < window.startUTC || now >= window.endUTC {
		return &queuedOutsideWindowError{}
	}
	return nil
}

func ingestionWindowHook(c *fiber.Ctx, period string) (func() error, error) {
	window, err := parseIngestionExecutionWindow(
		period,
		c.Get(executionWindowStartHeader),
		c.Get(executionWindowEndHeader),
	)
	if err != nil || window == nil {
		return nil, err
	}
	return window.beforeSend, nil
}

type overseasIndexEvidenceTuple struct {
	KISSymbol   string
	Period      string
	Target      string
	Disposition string
}

const evidenceProviderNoData = "provider_no_data"

// Exact 27-row V1a/BL-3 investigation ledger. Symbols come from the official KIS
// frgn_code.mst (SPX/COMP) and official daily-chart example (.DJI). SOXX has no
// verified official KIS symbol and is deliberately a non-sending disposition.
var overseasIndexEvidenceTuples = map[string]overseasIndexEvidenceTuple{
	"spx:D:20080929":    {KISSymbol: "SPX", Period: "D", Target: "20080929"},
	"nasdaq:D:20121101": {KISSymbol: "COMP", Period: "D", Target: "20121101"},
	"nasdaq:D:20130102": {KISSymbol: "COMP", Period: "D", Target: "20130102"},
	"nasdaq:D:20130205": {KISSymbol: "COMP", Period: "D", Target: "20130205"},
	"nasdaq:D:20130225": {KISSymbol: "COMP", Period: "D", Target: "20130225"},
	"nasdaq:D:20130619": {KISSymbol: "COMP", Period: "D", Target: "20130619"},
	"nasdaq:D:20130819": {KISSymbol: "COMP", Period: "D", Target: "20130819"},
	"nasdaq:D:20140124": {KISSymbol: "COMP", Period: "D", Target: "20140124"},
	"nasdaq:D:20140326": {KISSymbol: "COMP", Period: "D", Target: "20140326"},
	"nasdaq:D:20140506": {KISSymbol: "COMP", Period: "D", Target: "20140506"},
	"nasdaq:D:20141010": {KISSymbol: "COMP", Period: "D", Target: "20141010"},
	"nasdaq:D:20141212": {KISSymbol: "COMP", Period: "D", Target: "20141212"},
	"nasdaq:D:20141216": {KISSymbol: "COMP", Period: "D", Target: "20141216"},
	"nasdaq:D:20150310": {KISSymbol: "COMP", Period: "D", Target: "20150310"},
	"nasdaq:D:20150323": {KISSymbol: "COMP", Period: "D", Target: "20150323"},
	"nasdaq:D:20150324": {KISSymbol: "COMP", Period: "D", Target: "20150324"},
	"nasdaq:D:20150325": {KISSymbol: "COMP", Period: "D", Target: "20150325"},
	"nasdaq:D:20150407": {KISSymbol: "COMP", Period: "D", Target: "20150407"},
	"nasdaq:W:20091231": {KISSymbol: "COMP", Period: "W", Target: "20091231"},
	"nasdaq:W:20110930": {KISSymbol: "COMP", Period: "W", Target: "20110930"},
	"nasdaq:W:20120629": {KISSymbol: "COMP", Period: "W", Target: "20120629"},
	"nasdaq:W:20120817": {KISSymbol: "COMP", Period: "W", Target: "20120817"},
	"nasdaq:W:20140124": {KISSymbol: "COMP", Period: "W", Target: "20140124"},
	"nasdaq:W:20141010": {KISSymbol: "COMP", Period: "W", Target: "20141010"},
	"nasdaq:W:20141212": {KISSymbol: "COMP", Period: "W", Target: "20141212"},
	"dji:D:20060728":    {KISSymbol: ".DJI", Period: "D", Target: "20060728"},
	"soxx:D:20130415":   {Period: "D", Target: "20130415", Disposition: evidenceProviderNoData},
}

func privateOverseasIndexEvidence(d *Deps) fiber.Handler {
	return func(c *fiber.Ctx) error {
		logicalSymbol := strings.ToLower(strings.TrimSpace(c.Params("symbol")))
		period := strings.ToUpper(strings.TrimSpace(c.Query("period")))
		target := strings.TrimSpace(c.Query("target"))
		tuple, ok := overseasIndexEvidenceTuples[logicalSymbol+":"+period+":"+target]
		if !ok {
			return errJSON(c, fiber.StatusBadRequest, "query is outside the approved V1a/BL-3 27-row evidence ledger")
		}
		if tuple.Disposition == evidenceProviderNoData {
			return c.JSON(fiber.Map{
				"request": fiber.Map{
					"logical_symbol": logicalSymbol,
					"period":         tuple.Period,
					"target_date":    tuple.Target,
				},
				"disposition": evidenceProviderNoData,
				"reason":      "official KIS symbol is not verified; request not sent",
			})
		}
		date, err := time.Parse("20060102", tuple.Target)
		if err != nil {
			return errJSON(c, fiber.StatusInternalServerError, "invalid approved investigation date")
		}
		start := date.AddDate(0, 0, -3).Format("20060102")
		end := date.AddDate(0, 0, 3).Format("20060102")
		if tuple.Period == "W" {
			start = date.AddDate(0, 0, -7).Format("20060102")
			end = date.AddDate(0, 0, 7).Format("20060102")
		}
		query := map[string]string{
			"FID_COND_MRKT_DIV_CODE": "N",
			"FID_INPUT_ISCD":         tuple.KISSymbol,
			"FID_INPUT_DATE_1":       start,
			"FID_INPUT_DATE_2":       end,
			"FID_PERIOD_DIV_CODE":    tuple.Period,
		}
		if d == nil || d.KIS == nil {
			return errJSON(c, fiber.StatusServiceUnavailable, "KIS ingestion client unavailable")
		}
		raw, _, err := d.KIS.CallWithHeaders(
			ingestionKISContext(c.Context()), "default", "prod", http.MethodGet,
			overseasIndexEvidencePath, overseasIndexEvidenceTR, query, nil, nil,
		)
		if err != nil {
			return errJSON(c, fiber.StatusServiceUnavailable, describeKISError(err, raw))
		}
		payload, err := parseKISBody(raw)
		if err != nil {
			return errJSON(c, fiber.StatusBadGateway, "KIS overseas-index evidence response is not JSON")
		}
		if err := ensureKISResult(payload); err != nil {
			return errJSON(c, fiber.StatusServiceUnavailable, err.Error())
		}
		return c.JSON(fiber.Map{
			"request": fiber.Map{
				"method": http.MethodGet, "path": overseasIndexEvidencePath,
				"tr_id": overseasIndexEvidenceTR, "query": query,
				"logical_symbol": logicalSymbol, "target_date": tuple.Target,
			},
			"response": payload,
		})
	}
}

func privateBondSecurityCandles(d *Deps) fiber.Handler {
	return func(c *fiber.Ctx) error {
		symbol := strings.ToUpper(strings.TrimSpace(c.Params("symbol")))
		if !validBondSecuritySymbol(symbol) {
			return errJSON(c, fiber.StatusBadRequest, "invalid KRX bond security symbol")
		}
		if d == nil || d.KIS == nil {
			return errJSON(c, fiber.StatusServiceUnavailable, "KIS ingestion client unavailable")
		}
		payload, err := fetchBondSecurityPayload(d, c, symbol)
		if err != nil {
			return errJSON(c, fiber.StatusServiceUnavailable, err.Error())
		}
		return c.JSON(payload)
	}
}

func validYYYYMMDD(value string) bool {
	if len(value) != 8 {
		return false
	}
	if _, err := time.Parse("20060102", value); err != nil {
		return false
	}
	return true
}

// U16: private collection uses the existing numbered KIS pool, never the generated proxy.
const domesticIndexPeriodPath = "/uapi/domestic-stock/v1/quotations/inquire-daily-indexchartprice"
const domesticIndexMinutePath = "/uapi/domestic-stock/v1/quotations/inquire-time-indexchartprice"

func privateDomesticIndexCandles(d *Deps) fiber.Handler {
	return func(c *fiber.Ctx) error {
		symbol := strings.TrimSpace(c.Params("symbol"))
		if lsUpcodeForKISIndexCode(symbol) == "" {
			return errJSON(c, fiber.StatusBadRequest, "unsupported domestic index code")
		}
		period := c.Query("period")
		query := map[string]string{"FID_COND_MRKT_DIV_CODE": "U", "FID_INPUT_ISCD": symbol}
		path, tr := domesticIndexPeriodPath, "FHKUP03500100"
		if strings.HasSuffix(period, "m") {
			minutes, err := strconv.Atoi(strings.TrimSuffix(period, "m"))
			past := c.Query("past", "Y")
			if err != nil || minutes < 1 || minutes > 240 || (past != "Y" && past != "N") {
				return errJSON(c, fiber.StatusBadRequest, "invalid index interval or past flag")
			}
			path, tr = domesticIndexMinutePath, "FHKUP03500200"
			query["FID_INPUT_HOUR_1"] = strconv.Itoa(minutes * 60)
			query["FID_PW_DATA_INCU_YN"] = past
			// Official 1 excludes the non-time closing/after-hours records.
			query["FID_ETC_CLS_CODE"] = "1"
		} else {
			from, to := c.Query("from"), c.Query("to")
			if (period != "D" && period != "W" && period != "M" && period != "Y") || !validYYYYMMDD(from) || !validYYYYMMDD(to) || from > to {
				return errJSON(c, fiber.StatusBadRequest, "invalid index period/date range")
			}
			query["FID_INPUT_DATE_1"], query["FID_INPUT_DATE_2"] = from, to
			query["FID_PERIOD_DIV_CODE"] = period
		}
		if d == nil || d.KIS == nil {
			return errJSON(c, fiber.StatusServiceUnavailable, "KIS ingestion client unavailable")
		}
		raw, headers, err := d.KIS.CallWithHeadersLimitBeforeSend(
			ingestionKISContext(c.Context()), "default", "prod", http.MethodGet,
			path, tr, query, nil, nil, 1, nil,
		)
		if err != nil {
			if retry := headers.Get("Retry-After"); retry != "" {
				c.Set("Retry-After", retry)
			}
			return ingestionPageFailure(c, fiber.StatusServiceUnavailable, raw, headers, "", describeKISError(err, raw))
		}
		payload, err := parseKISBody(raw)
		if err != nil {
			return ingestionPageFailure(c, fiber.StatusBadGateway, raw, headers, "parse", "invalid KIS index JSON")
		}
		if err := ensureKISResult(payload); err != nil {
			return ingestionPageFailure(c, fiber.StatusServiceUnavailable, raw, headers, "broker", err.Error())
		}
		if _, ok := payload["output2"].([]any); !ok {
			return ingestionPageFailure(c, fiber.StatusBadGateway, raw, headers, "parse", "KIS index output2 must be an array")
		}
		return c.JSON(fiber.Map{
			"request":  fiber.Map{"method": http.MethodGet, "path": path, "tr_id": tr, "query": query},
			"response": payload, "response_sha256": fmt.Sprintf("%x", sha256.Sum256(raw)), "raw_response": string(raw),
		})
	}
}

func privateDomesticEquityCandles(d *Deps) fiber.Handler {
	return func(c *fiber.Ctx) error {
		symbol := strings.TrimSpace(c.Params("symbol"))
		venue := strings.ToUpper(strings.TrimSpace(c.Query("venue")))
		period := strings.ToUpper(strings.TrimSpace(c.Query("period")))
		from := strings.TrimSpace(c.Query("from"))
		to := strings.TrimSpace(c.Query("to"))
		if len(symbol) != 6 {
			return errJSON(c, fiber.StatusBadRequest, "domestic equity symbol must be six ASCII alphanumeric characters")
		}
		for _, character := range symbol {
			if !(character >= '0' && character <= '9' || character >= 'A' && character <= 'Z' || character >= 'a' && character <= 'z') {
				return errJSON(c, fiber.StatusBadRequest, "domestic equity symbol must be six ASCII alphanumeric characters")
			}
		}
		if venue != "J" && venue != "NX" && venue != "UN" {
			return errJSON(c, fiber.StatusBadRequest, "venue must be J, NX, or UN")
		}
		if period != "D" && period != "W" && period != "M" && period != "Y" && period != "1M" {
			return errJSON(c, fiber.StatusBadRequest, "period must be D, W, M, Y, or 1m")
		}
		if !validYYYYMMDD(from) || !validYYYYMMDD(to) || from > to {
			return errJSON(c, fiber.StatusBadRequest, "from/to must be an ordered YYYYMMDD range")
		}
		query := map[string]string{
			"FID_COND_MRKT_DIV_CODE": venue,
			"FID_INPUT_ISCD":         symbol,
			"FID_INPUT_DATE_1":       from,
			"FID_INPUT_DATE_2":       to,
			"FID_PERIOD_DIV_CODE":    period,
			// LS t8451 uses sujung=Y. KIS official contract maps 0 to adjusted.
			"FID_ORG_ADJ_PRC": "0",
		}
		path, tr := domesticEquityChartPath, domesticEquityChartTR
		if period == "1M" {
			at := strings.TrimSpace(c.Query("time", "235959"))
			if _, err := time.Parse("150405", at); err != nil || len(at) != 6 || from != to || (venue != "J" && venue != "NX") {
				return errJSON(c, fiber.StatusBadRequest, "minute page requires J/NX, one date and HHMMSS")
			}
			path, tr = domesticMinuteChartPath, domesticMinuteChartTR
			query = map[string]string{
				"FID_COND_MRKT_DIV_CODE": venue, "FID_INPUT_ISCD": symbol,
				"FID_INPUT_DATE_1": from, "FID_INPUT_HOUR_1": at,
				"FID_PW_DATA_INCU_YN": "N", "FID_FAKE_TICK_INCU_YN": "N",
			}
		}
		if d == nil || d.KIS == nil {
			return errJSON(c, fiber.StatusServiceUnavailable, "KIS ingestion client unavailable")
		}
		// CAL-0h applies only to this validated FHKST03010100 J/NX
		// tuple. UN and the overseas handler retain N14-D's final send hook.
		var beforeSend func() error
		var windowErr error
		if venue != "J" && venue != "NX" {
			beforeSend, windowErr = ingestionWindowHook(c, period)
		}
		if windowErr != nil {
			return errJSON(c, fiber.StatusServiceUnavailable, windowErr.Error())
		}
		raw, headers, err := d.KIS.CallWithHeadersLimitBeforeSend(
			ingestionKISContext(c.Context()), "default", "prod", http.MethodGet,
			path, tr, query, nil, nil, 1, beforeSend,
		)
		if err != nil {
			if _, ok := err.(*queuedOutsideWindowError); ok {
				return errJSON(c, fiber.StatusServiceUnavailable, "queued_outside_window")
			}
			if retryAfter := headers.Get("Retry-After"); retryAfter != "" {
				c.Set("Retry-After", retryAfter)
			}
			return ingestionPageFailure(c, fiber.StatusServiceUnavailable, raw, headers, "", describeKISError(err, raw))
		}
		payload, err := parseKISBody(raw)
		if err != nil {
			return ingestionPageFailure(c, fiber.StatusBadGateway, raw, headers, "parse", "KIS domestic-equity chart response is not JSON")
		}
		if err := ensureKISResult(payload); err != nil {
			return ingestionPageFailure(c, fiber.StatusServiceUnavailable, raw, headers, "broker", err.Error())
		}
		if _, ok := payload["output2"]; !ok {
			return ingestionPageFailure(c, fiber.StatusBadGateway, raw, headers, "parse", "KIS domestic-equity chart response missing output2")
		}
		return c.JSON(fiber.Map{
			"request": fiber.Map{
				"method": http.MethodGet, "path": path,
				"tr_id": tr, "query": query,
			},
			"response":        payload,
			"response_sha256": fmt.Sprintf("%x", sha256.Sum256(raw)),
			"raw_response":    string(raw),
		})
	}
}

// Official source: examples_llm/overseas_stock/dailyprice/chk_dailyprice.py.
// Each request buys one page containing the pinned target; Rust verifies the
// target row, raw hash, provenance and WAL before counting completion.
// U5: retained route returns an explicit retirement response without broker I/O.
func privateUSEquityCandles(_ *Deps) fiber.Handler {
	return func(c *fiber.Ctx) error {
		return errJSON(c, fiber.StatusGone, "US candle ingestion uses LS only")
	}
}

// U18: one physical request per page through the existing numbered collection pool.
func privateInvestorFlow(d *Deps) fiber.Handler {
	return func(c *fiber.Ctx) error {
		code, date, venue := c.Params("symbol"), c.Query("date"), c.Query("venue", "J")
		if !(len(code) == 6 && strings.Trim(code, "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz") == "") || !validYYYYMMDD(date) || (venue != "J" && venue != "NX" && venue != "UN") {
			return errJSON(c, fiber.StatusBadRequest, "invalid investor-flow coordinate")
		}
		cont := c.Query("cont")
		if cont != "" && cont != "N" {
			return errJSON(c, fiber.StatusBadRequest, "invalid continuation")
		}
		if d == nil || d.KIS == nil {
			return errJSON(c, fiber.StatusServiceUnavailable, "KIS ingestion client unavailable")
		}
		const path = "/uapi/domestic-stock/v1/quotations/investor-trade-by-stock-daily"
		const tr = "FHPTJ04160001"
		query := map[string]string{"FID_COND_MRKT_DIV_CODE": venue, "FID_INPUT_ISCD": code, "FID_INPUT_DATE_1": date, "FID_ORG_ADJ_PRC": "", "FID_ETC_CLS_CODE": "1"}
		headers := map[string]string{}
		if cont != "" {
			headers["tr_cont"] = cont
		}
		raw, responseHeaders, err := d.KIS.CallWithHeadersLimitBeforeSend(ingestionKISContext(c.Context()), "default", "prod", http.MethodGet, path, tr, query, nil, headers, 1, nil)
		if err != nil {
			return errJSON(c, fiber.StatusServiceUnavailable, describeKISError(err, raw))
		}
		payload, err := parseKISBody(raw)
		if err != nil {
			return errJSON(c, fiber.StatusBadGateway, "invalid KIS JSON")
		}
		if err := ensureKISResult(payload); err != nil {
			return errJSON(c, fiber.StatusServiceUnavailable, err.Error())
		}
		if _, ok := payload["output2"].([]any); !ok {
			return errJSON(c, fiber.StatusBadGateway, "KIS output2 missing")
		}
		return c.JSON(fiber.Map{"source": "kis", "tr": tr, "request": fiber.Map{"method": http.MethodGet, "path": path, "tr_id": tr, "query": query}, "response": payload, "raw_response": string(raw), "response_sha256": fmt.Sprintf("%x", sha256.Sum256(raw)), "tr_cont": responseHeaders.Get("tr_cont")})
	}
}

func fetchBondSecurityPayload(d *Deps, c *fiber.Ctx, symbol string) (map[string]any, error) {
	query := map[string]string{
		"FID_COND_MRKT_DIV_CODE": "B",
		"FID_INPUT_ISCD":         symbol,
	}
	var merged map[string]any
	var mergedRows []any
	outputKey := "output"
	var pageHeaders map[string]string

	for page := 0; page < bondSecurityMaxPages; page++ {
		raw, responseHeaders, err := d.KIS.CallWithHeaders(
			ingestionKISContext(c.Context()),
			"default",
			"prod",
			http.MethodGet,
			bondSecurityChartPath,
			bondSecurityChartTR,
			query,
			nil,
			pageHeaders,
		)
		if err != nil {
			return nil, fmt.Errorf("%s", describeKISError(err, raw))
		}
		payload, err := parseKISBody(raw)
		if err != nil {
			return nil, fmt.Errorf("KIS daily bond chart response is not JSON: %w", err)
		}
		if err := ensureKISResult(payload); err != nil {
			return nil, err
		}
		if merged == nil {
			merged = payload
		}
		key, rows := bondSecurityRows(payload)
		if page == 0 && key != "" {
			outputKey = key
		}
		mergedRows = append(mergedRows, rows...)

		if !strings.EqualFold(strings.TrimSpace(responseHeaders.Get("tr_cont")), "M") {
			merged[outputKey] = mergedRows
			return merged, nil
		}
		// The official KIS sample sends N only after a response tr_cont=M.
		pageHeaders = map[string]string{"tr_cont": "N"}
	}

	return nil, fmt.Errorf("KIS daily bond chart continuation exceeded %d pages", bondSecurityMaxPages)
}

func bondSecurityRows(payload map[string]any) (string, []any) {
	if value, ok := payload["output"]; ok {
		return "output", asArray(value)
	}
	if value, ok := payload["output2"]; ok {
		return "output2", asArray(value)
	}
	return "", nil
}

func privateBondYieldCandles(d *Deps) fiber.Handler {
	return func(c *fiber.Ctx) error {
		symbol := strings.ToUpper(strings.TrimSpace(c.Params("symbol")))
		if !validBondYieldSymbol(symbol) {
			return errJSON(c, fiber.StatusBadRequest, "unsupported bond yield symbol")
		}
		count, err := strconv.Atoi(c.Query("count", "200"))
		if err != nil || count < 1 || count > 200 {
			return errJSON(c, fiber.StatusBadRequest, "count must be 1..200")
		}
		if d == nil || d.Toss == nil {
			return errJSON(c, fiber.StatusServiceUnavailable, "Toss ingestion client unavailable")
		}
		payload, metadata, err := d.Toss.MarketIndicatorCandles(
			c.Context(), "prod", symbol, count, c.Query("before"),
		)
		if err != nil {
			return errJSON(c, fiber.StatusServiceUnavailable, err.Error())
		}
		var decoded any
		if err := json.Unmarshal(payload, &decoded); err != nil {
			return errJSON(c, fiber.StatusBadGateway, "Toss candle response is not JSON")
		}
		return c.JSON(fiber.Map{"payload": decoded, "metadata": metadata})
	}
}

func validBondSecuritySymbol(symbol string) bool {
	if len(symbol) < 10 || len(symbol) > 20 {
		return false
	}
	for _, character := range symbol {
		if (character < 'A' || character > 'Z') && (character < '0' || character > '9') {
			return false
		}
	}
	return true
}

func validBondYieldSymbol(symbol string) bool {
	switch symbol {
	case "KR_BOND_2Y", "KR_BOND_3Y", "KR_BOND_5Y", "KR_BOND_10Y", "KR_BOND_20Y", "KR_BOND_30Y":
		return true
	default:
		return false
	}
}

func RegisterCandleIngestion(g fiber.Router, d *Deps) {
	g.Get("/domestic-halt/ready", privateHaltReady(d))
	g.Get("/domestic-halt/:symbol", privateHaltStatus(d))
	g.Get("/domestic-equity/:symbol", privateDomesticEquityCandles(d))
	g.Get("/domestic-index/:symbol", privateDomesticIndexCandles(d))
	g.Get("/us-equity/:symbol", privateUSEquityCandles(d))
	g.Get("/investor-flow/:symbol", privateInvestorFlow(d))
	g.Get("/bond-security/:symbol", privateBondSecurityCandles(d))
	g.Get("/bond-yield/:symbol", privateBondYieldCandles(d))
	g.Get("/dq/overseas-index/:symbol", privateOverseasIndexEvidence(d))
}

// RegisterCandleIngestionPublic exposes only status and registration. The E-CTL
// start/pause/resume/restart methods remain core-process private in P4a.
func RegisterCandleIngestionPublic(g fiber.Router, d *Deps) {
	for _, name := range []string{"summary", "requests", "coordinates", "expected-coordinates"} {
		g.Get("/"+name, ingestionObservationProxy(d, name))
	}
	g.Get("/status", func(c *fiber.Ctx) error {
		return proxyToRust(c, d, fiber.MethodGet, "/api/candles/ingestion/status")
	})
	g.Post("/registrations", func(c *fiber.Ctx) error {
		return proxyToRust(c, d, fiber.MethodPost, "/api/candles/ingestion/registrations")
	})
}

// U10 failure evidence is restricted to public quote metadata and body hashes.
// Free-form msg1/error text can echo credentials; it is never returned here.
func ingestionPageFailure(c *fiber.Ctx, status int, raw []byte, headers http.Header, class, legacyMessage string) error {
	if c.Get("X-MTD-Page-Failure-Evidence") != "1" {
		return errJSON(c, status, legacyMessage)
	}
	providerStatus, _ := strconv.Atoi(headers.Get("X-MTD-HTTP-Status"))
	var body map[string]any
	parseErr := json.Unmarshal(raw, &body)
	if class == "" {
		switch {
		case providerStatus == 0:
			class = "transport_or_read"
		case providerStatus < 200 || providerStatus >= 300:
			class = "http"
		case parseErr != nil:
			class = "parse"
		case asString(body["rt_cd"]) != "0":
			class = "broker"
		default:
			class = "parse"
		}
	}
	failure := fiber.Map{"classification": class}
	if providerStatus >= 100 && providerStatus <= 599 {
		failure["http_status"] = providerStatus
	}
	if raw != nil {
		failure["body_sha256"] = fmt.Sprintf("%x", sha256.Sum256(raw))
	}
	if code, ok := body["msg_cd"].(string); ok && len(code) > 0 && len(code) <= 16 {
		valid := true
		for _, ch := range code {
			if !(ch >= 'A' && ch <= 'Z' || ch >= '0' && ch <= '9') {
				valid = false
			}
		}
		if valid {
			failure["msg_cd"] = code
		}
	}
	// Preserve only valid Retry-After values, never arbitrary header text.
	c.Response().Header.Del("Retry-After")
	retry := headers.Get("Retry-After")
	if seconds, err := strconv.ParseUint(retry, 10, 32); err == nil {
		c.Set("Retry-After", strconv.FormatUint(seconds, 10))
	} else if date, err := http.ParseTime(retry); err == nil {
		c.Set("Retry-After", date.UTC().Format(http.TimeFormat))
	}
	return c.Status(status).JSON(fiber.Map{"error": "KIS public page fetch failed", "page_failure": failure})
}
