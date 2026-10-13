package handlers

import (
	"context"
	"encoding/json"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/intraday"
	"io"
	"math"
	"net/http"
	"net/url"
	"strconv"
	"strings"
	"time"

	"github.com/gofiber/fiber/v2"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/marketdata"
)

// 국장 일/주/월/년봉 상세차트 데이터 소스: 과거는 DB 캔들스토어(KRX/NXT 마감 후 적재),
// 오늘은 LS t8451 미확정 봉. 코어엔진 `/api/candles?include_today=1`이 그 병합을
// 수행하고 여기서는 통과시킨다.
//
// **캐시를 두지 않는다.** `/api/domestic-stock/quote/daily/:code`는 응답을
// dailyChartCacheTTL(6시간) 캐시하는데, 거기에 오늘 봉을 실으면 09시 값이 15시까지
// 얼어붙는다. 그래서 오늘 봉이 필요한 차트는 분봉 선례(marketMinuteCandles)와 같이
// **별도 무캐시 경로**로 받는다 — 기존 `/quote/daily`는 손대지 않으므로 LEAN
// 백테스터/NPS 평가/기존 데스크는 지금까지와 똑같이 확정봉만 받는다.

type dailyLiveCandle struct {
	Ts        int64   `json:"ts"`
	Date      string  `json:"date"`
	O         float64 `json:"o"`
	H         float64 `json:"h"`
	L         float64 `json:"l"`
	C         float64 `json:"c"`
	V         float64 `json:"v"`
	Unsettled bool    `json:"unsettled"`
}

type dailyLiveStoreResponse struct {
	Candles []struct {
		Ts        int64   `json:"ts"`
		Date      string  `json:"date"`
		Open      float64 `json:"open"`
		High      float64 `json:"high"`
		Low       float64 `json:"low"`
		Close     float64 `json:"close"`
		Volume    float64 `json:"volume"`
		Unsettled bool    `json:"unsettled"`
	} `json:"candles"`
	UnsettledCount  int    `json:"unsettled_count"`
	UnsettledSource string `json:"unsettled_source"`
	engineSeriesFacts
}

// engineSeriesFacts: 코어엔진 `/api/candles` 가 실어 주는 **계열 자기서술**.
// 게이트웨이는 이 값을 만들지 않고 **통과만** 시킨다 — 사유를 아는 정보(스토어
// 파일 상태, 창 필터 전 행수, 오늘 봉 LS 프로브 결과)가 전부 코어엔진에만 있어서
// 여기서 문장을 지어내면 그게 곧 데이터 날조다. 미장 경로가 이미 같은 구조다
// (market_overseas_chart.go: 엔진 사유는 통과, 홉 실패만 자기 문장).
type engineSeriesFacts struct {
	Intraday            intraday.Transport `json:"-"`
	PersistenceCoverage json.RawMessage    `json:"persistence_coverage"`
	// 왜 0행인가. 행이 있으면 엔진이 null 을 준다.
	EmptyReason string `json:"empty_reason"`
	// 사유의 **기계 분기 어휘** — fetch_failed|window|not_ingested|axis_empty.
	// 미장 경로(`market_overseas_chart.go`)와 같은 표다.
	EmptyKind string `json:"empty_kind"`
	// 이 축이 아는 가장 최근 봉(YYYYMMDD)과 오늘까지의 캘린더 일수.
	// count>0 인데 계열이 얼어 있는 경우는 empty_reason 이 잡지 못한다.
	LatestBarDate            string          `json:"latest_bar_date"`
	AxisStaleDays            *int64          `json:"axis_stale_days"`
	CurrentBarState          string          `json:"current_bar_state"`
	CurrentBarTs             *int64          `json:"current_bar_ts"`
	ExpectedBucket           string          `json:"expected_bucket"`
	StateAsOf                string          `json:"state_as_of"`
	RetryAt                  string          `json:"retry_at"`
	ProviderFailureReason    *string         `json:"provider_failure_reason"`
	ProviderRetryAfter       *string         `json:"provider_retry_after"`
	ProviderPrefixRetryAfter *string         `json:"provider_prefix_retry_after"`
	ProviderMissingRange     json.RawMessage `json:"provider_missing_range"`
	CurrentBarSource         string          `json:"current_bar_source"`
	// N0 exact 관측성. Rust가 만든 enum/축/거래일을 Gateway가 재해석하지 않고
	// 통과시키며, md:last 시드가 성공해도 provider 레그 결과는 그대로 보존한다.
	TradingDate          string          `json:"trading_date"`
	ExpectedSourceAxis   string          `json:"expected_source_axis"`
	LiveLegOutcome       string          `json:"live_leg_outcome"`
	LiveLegRows          int             `json:"live_leg_rows"`
	SkippedReason        string          `json:"skipped_reason"`
	ProviderErrorClass   string          `json:"provider_error_class"`
	ProviderErrorMessage string          `json:"provider_error_message"`
	CurrentBarFinality   string          `json:"current_bar_finality"`
	ProviderFinality     string          `json:"provider_finality"`
	ProviderCapturedAt   string          `json:"provider_captured_at"`
	PeriodSeed           json.RawMessage `json:"period_seed"`
	CurrentBarCoverage   string          `json:"current_bar_capture_coverage"`
}

func normalizeProviderFinality(value string) string {
	switch strings.TrimSpace(value) {
	case "forming", "provisional", "final", "unknown":
		return strings.TrimSpace(value)
	default:
		return "unknown"
	}
}

// seriesFactsJSON: 응답에 실을 모양. `axis_stale_days` 는 "모름"과 "0일"이
// 달라야 하므로 포인터 그대로 내보낸다(모름 = null).
func seriesFactsJSON(f engineSeriesFacts, out fiber.Map) {
	intraday.Attach(out, f.Intraday)
	out["aftermarket_support"] = domesticAftermarketSupport(f.TradingDate, !krCacheExpired(f.Intraday))
	out["persistence_coverage"] = normalizePersistenceCoverage(f.PersistenceCoverage)
	out["empty_reason"] = f.EmptyReason
	out["empty_kind"] = f.EmptyKind
	out["latest_bar_date"] = f.LatestBarDate
	out["axis_stale_days"] = f.AxisStaleDays
	out["current_bar_state"] = f.CurrentBarState
	out["current_bar_ts"] = f.CurrentBarTs
	out["expected_bucket"] = f.ExpectedBucket
	out["state_as_of"] = f.StateAsOf
	out["retry_at"] = f.RetryAt
	out["provider_failure_reason"] = f.ProviderFailureReason
	out["provider_retry_after"] = f.ProviderRetryAfter
	out["provider_prefix_retry_after"] = f.ProviderPrefixRetryAfter
	out["provider_missing_range"] = f.ProviderMissingRange
	out["current_bar_source"] = f.CurrentBarSource
	out["trading_date"] = f.TradingDate
	out["expected_source_axis"] = f.ExpectedSourceAxis
	out["live_leg_outcome"] = f.LiveLegOutcome
	out["live_leg_rows"] = f.LiveLegRows
	out["skipped_reason"] = f.SkippedReason
	out["provider_error_class"] = f.ProviderErrorClass
	out["provider_error_message"] = f.ProviderErrorMessage
	out["current_bar_finality"] = f.CurrentBarFinality
	out["provider_finality"] = normalizeProviderFinality(f.ProviderFinality)
	out["provider_captured_at"] = func() any {
		if strings.TrimSpace(f.ProviderCapturedAt) == "" {
			return nil
		}
		return f.ProviderCapturedAt
	}()
	if len(f.PeriodSeed) > 0 && string(f.PeriodSeed) != "null" {
		out["period_seed"] = f.PeriodSeed
	} else {
		out["period_seed"] = nil
	}
	out["current_bar_capture_coverage"] = f.CurrentBarCoverage
	if krCacheExpired(f.Intraday) {
		krExpiredCurrent(out)
	}
}

const (
	// dailyLiveDefaultLimit: limit 미지정 시 코어엔진 기본과 같은 4000봉.
	dailyLiveDefaultLimit = 4000
	// dailyLiveMaxLimit: 코어엔진 /api/candles의 clamp(200k)와 동일한 상한.
	dailyLiveMaxLimit = 200000
)

// normalizeDailyPeriod: "d"/"1d"/"W"/"" → D/W/M/Y. 분봉 토큰은 이 경로가 아니다.
func normalizeDailyPeriod(raw string) string {
	switch strings.ToUpper(strings.TrimSpace(raw)) {
	case "W", "1W", "WEEK", "WEEKLY":
		return "W"
	case "M", "1MO", "MONTH", "MONTHLY":
		return "M"
	case "Y", "1Y", "YEAR", "YEARLY":
		return "Y"
	default:
		return "D"
	}
}

func parseDailyLiveLimit(raw string) int {
	n, err := strconv.Atoi(strings.TrimSpace(raw))
	if err != nil || n <= 0 {
		return dailyLiveDefaultLimit
	}
	if n > dailyLiveMaxLimit {
		return dailyLiveMaxLimit
	}
	return n
}

// buildDailyLiveStoreURL: 코어엔진 질의 URL. `include_today=1`은 이 경로에서만 붙는다
// — 기본값(0)은 확정봉만이라 이 파라미터를 안 붙이는 다른 소비자는 영향이 없다.
// dailyLiveEngineTimeout: 코어엔진 /api/candles 대기 상한.
// 종전 10초는 통합(unified) 대용량 요청의 실측(6,000봉 8.8~9.9초)과 겹쳐 4회 중
// 3회가 타임아웃 → 빈 배열 → 세션 폴백으로 이어졌다. 통합은 이제 LS `exchgubun=U`
// 단일 호출이라 LS 구간이 절반이지만, 스토어 2계열 병합은 그대로라 여유를 둔다.
const dailyLiveEngineTimeout = 30 * time.Second

func buildDailyLiveStoreURL(engine, code, venue, period string, limit int, from, to string) string {
	u := strings.TrimRight(engine, "/") + "/api/candles/" + code +
		"?period=" + period + "&venue=" + venue +
		"&limit=" + strconv.Itoa(limit) + "&include_today=1"
	if from != "" {
		u += "&from=" + url.QueryEscape(from)
	}
	if to != "" {
		u += "&to=" + url.QueryEscape(to)
	}
	return u
}

// fetchDailyLiveCandles: 코어엔진에서 (과거 스토어 + 오늘 LS) 병합 결과를 가져온다.
// 실패/빈 응답은 nil — 호출부가 그대로 빈 배열을 돌려주고, 확정봉만 필요한 소비자는
// 기존 `/quote/daily`를 계속 쓰면 된다(폴백 사슬을 새로 만들지 않는다).
func fetchDailyLiveCandles(d *Deps, code, venue, period string, limit int, from, to string) ([]dailyLiveCandle, string, string, engineSeriesFacts) {
	var none engineSeriesFacts
	if d.RustEngine == "" {
		return nil, "", "core-engine 미설정", none
	}
	req, err := http.NewRequest(http.MethodGet, buildDailyLiveStoreURL(d.RustEngine, code, venue, period, limit, from, to), nil)
	if err != nil {
		return nil, "", "요청 생성 실패", none
	}
	resp, err := httpClientFactory(dailyLiveEngineTimeout).Do(req)
	if err != nil {
		// **여기가 조용히 축을 바꾸던 자리다.** 타임아웃이면 빈 배열이 나가고
		// 클라이언트는 "이 축에 데이터가 없다"로 읽어 UN→NX→J 폴백을 탄다.
		// 사유를 실어 보내 화면이 "정규장으로 내려갔다"고 말할 수 있게 한다.
		return nil, "", "코어엔진 응답 실패: " + err.Error(), none
	}
	defer resp.Body.Close()
	if resp.StatusCode < http.StatusOK || resp.StatusCode >= http.StatusMultipleChoices {
		return nil, "", "코어엔진 HTTP " + strconv.Itoa(resp.StatusCode), none
	}
	body, err := io.ReadAll(resp.Body)
	if err != nil {
		return nil, "", "코어엔진 본문 읽기 실패", none
	}
	body, transport, extractErr := intraday.Extract(body)
	if extractErr != nil {
		return nil, "", "코어엔진 응답 파싱 실패", none
	}
	var decoded dailyLiveStoreResponse
	if err := json.Unmarshal(body, &decoded); err != nil {
		return nil, "", "코어엔진 응답 파싱 실패", none
	}
	decoded.Intraday = transport.CheckIdentity(intraday.Object{"symbol": code, "market": "KR", "venue": venue})
	out := make([]dailyLiveCandle, 0, len(decoded.Candles))
	for _, c := range decoded.Candles {
		out = append(out, dailyLiveCandle{
			Ts: c.Ts, Date: c.Date, O: c.Open, H: c.High, L: c.Low, C: c.Close, V: c.Volume,
			Unsettled: c.Unsettled,
		})
	}
	return out, decoded.UnsettledSource, "", decoded.engineSeriesFacts
}

const (
	domesticDailySeedFreshness  = 12 * time.Hour
	domesticFeedStatusFreshness = 20 * time.Second
)

func expectedDomesticAxis(venue string) string {
	switch venue {
	case "nxt":
		return "N"
	case "unified":
		return "U"
	default:
		return "K"
	}
}

// feedStatusCanSeedDaily는 md:last가 살아 있는 exact 축의 스냅샷이라는 최소 증거다.
// status hash 자체 TTL 외에도 마지막 게시시각을 확인해 멎은 피드의 오래된 hash를
// 시드 권위로 승격하지 않는다.
func feedStatusCanSeedDaily(status map[string]string, venue string, now time.Time) bool {
	if strings.TrimSpace(status["feed_mode"]) != venue || status["startup_state"] != "streaming" {
		return false
	}
	shards, shardErr := strconv.Atoi(strings.TrimSpace(status["shards"]))
	connected, connectedErr := strconv.Atoi(strings.TrimSpace(status["connected_shards"]))
	subscribed, subscribedErr := strconv.ParseInt(strings.TrimSpace(status["subscribed"]), 10, 64)
	observedMS, observedErr := strconv.ParseInt(strings.TrimSpace(status["observed_at_unix_ms"]), 10, 64)
	if shardErr != nil || connectedErr != nil || subscribedErr != nil || observedErr != nil ||
		shards <= 0 || connected != shards || subscribed <= 0 || observedMS <= 0 {
		return false
	}
	age := now.Sub(time.UnixMilli(observedMS))
	return age >= -5*time.Second && age <= domesticFeedStatusFreshness
}

func validDomesticDailySnapshot(quote marketdata.Quote, venue, tradingDate string, now time.Time) bool {
	wantDate := strings.ReplaceAll(strings.TrimSpace(tradingDate), "-", "")
	if len(wantDate) != 8 || quote.Date != wantDate || quote.TZ != "Asia/Seoul" ||
		strings.TrimSpace(quote.FeedMode) != venue || !quote.FromTradingDay(now) {
		return false
	}
	age := now.Sub(time.UnixMilli(quote.RecvTs))
	if quote.RecvTs <= 0 || age < -5*time.Second || age > domesticDailySeedFreshness {
		return false
	}
	return quote.Open > 0 && quote.High >= math.Max(quote.Open, quote.Price) &&
		quote.Low > 0 && quote.Low <= math.Min(quote.Open, quote.Price) &&
		quote.Price > 0 && quote.AccVolume > 0
}

// seedDomesticDailyFromSnapshot은 Redis I/O와 무관한 순수 조립부다. t8451 레그의
// no_row/error 관측은 그대로 두고 current bar 권위만 md_last_seed로 보정한다.
func seedDomesticDailyFromSnapshot(
	candles []dailyLiveCandle,
	quote marketdata.Quote,
	status map[string]string,
	venue, period string,
	limit int,
	facts engineSeriesFacts,
	now time.Time,
) ([]dailyLiveCandle, string, engineSeriesFacts, bool) {
	if krCacheExpired(facts.Intraday) || period != "D" || facts.CurrentBarState != "missing_retryable" ||
		(facts.LiveLegOutcome != "no_row" && facts.LiveLegOutcome != "error") ||
		facts.ExpectedSourceAxis != expectedDomesticAxis(venue) ||
		!feedStatusCanSeedDaily(status, venue, now) ||
		!validDomesticDailySnapshot(quote, venue, facts.TradingDate, now) {
		return candles, "", facts, false
	}
	date := strings.ReplaceAll(facts.TradingDate, "-", "")
	parsed, err := time.Parse("20060102", date)
	if err != nil {
		return candles, "", facts, false
	}
	seed := dailyLiveCandle{
		Ts: parsed.Unix(), Date: date, O: quote.Open, H: quote.High, L: quote.Low,
		C: quote.Price, V: quote.AccVolume, Unsettled: true,
	}
	replaced := false
	for i := range candles {
		if candles[i].Ts == seed.Ts {
			candles[i] = seed
			replaced = true
			break
		}
	}
	if !replaced {
		candles = append(candles, seed)
	}
	if limit > 0 && len(candles) > limit {
		candles = candles[len(candles)-limit:]
	}
	facts.CurrentBarState = "seeded"
	facts.CurrentBarTs = &seed.Ts
	facts.CurrentBarSource = "md_last_seed"
	facts.ProviderFinality = "unknown"
	facts.ProviderCapturedAt = time.UnixMilli(quote.RecvTs).UTC().Format(time.RFC3339Nano)
	facts.RetryAt = now.UTC().Add(30 * time.Second).Format(time.RFC3339)
	return candles, "md_last_seed", facts, true
}

func maybeSeedDomesticDaily(
	ctx context.Context,
	d *Deps,
	code, venue, period string,
	limit int,
	candles []dailyLiveCandle,
	facts engineSeriesFacts,
	now time.Time,
) ([]dailyLiveCandle, string, engineSeriesFacts) {
	if krCacheExpired(facts.Intraday) || d == nil || d.MarketData == nil || period != "D" || facts.CurrentBarState != "missing_retryable" {
		return candles, "", facts
	}
	status, err := d.MarketData.FeedStatus(ctx)
	if err != nil {
		return candles, "", facts
	}
	quotes, err := d.MarketData.BatchLast(ctx, []string{code})
	if err != nil {
		return candles, "", facts
	}
	seeded, source, seededFacts, ok := seedDomesticDailyFromSnapshot(
		candles, quotes[code], status, venue, period, limit, facts, now,
	)
	if !ok {
		return candles, "", facts
	}
	return seeded, source, seededFacts
}

// marketDailyLiveCandles serves GET /api/markets/realtime/daily-candles/:code.
// 오름차순 {ts,date,o,h,l,c,v,unsettled}. 마지막 봉이 오늘이면 `unsettled:true`이며,
// 그 봉은 장중 계속 변한다 — 확정봉이 필요한 소비자는 이 경로를 쓰면 안 된다.
func marketDailyLiveCandles(d *Deps) fiber.Handler {
	return func(c *fiber.Ctx) error {
		code := normalizeStockCode(c.Params("code"))
		if code == "" {
			return errJSON(c, fiber.StatusBadRequest, "stock code required")
		}
		// 세션 축은 요청 그대로 유지한다(J/NX/UN → krx/nxt/unified). 코어엔진이
		// 그 축의 exchgubun으로만 오늘 봉을 받으므로 축이 섞이지 않는다.
		venue := venueForMarket(c.Query("market", "UN"))
		period := normalizeDailyPeriod(c.Query("period", "D"))
		limit := parseDailyLiveLimit(c.Query("limit"))
		from := strings.TrimSpace(c.Query("from"))
		to := strings.TrimSpace(c.Query("to"))

		candles, unsettledSource, fetchError, facts := fetchDailyLiveCandles(d, code, venue, period, limit, from, to)
		if fetchError == "" {
			if seeded, source, seededFacts := maybeSeedDomesticDaily(
				c.Context(), d, code, venue, period, limit, candles, facts, time.Now(),
			); source != "" {
				candles, unsettledSource, facts = seeded, source, seededFacts
			}
		}
		if candles == nil {
			candles = []dailyLiveCandle{}
		}
		unsettled := 0
		for _, b := range candles {
			if b.Unsettled {
				unsettled += 1
			}
		}
		out := fiber.Map{
			"source":           "store+ls-today",
			"venue":            venue,
			"period":           period,
			"unsettled_count":  unsettled,
			"unsettled_source": unsettledSource,
			// 빈 배열이 "그 축에 봉이 없다"인지 "가져오다 실패했다"인지 구분한다.
			// 후자를 조용히 빈 배열로 내보내면 클라이언트가 세션 폴백을 타고
			// **통합 차트가 말없이 정규장 차트로 바뀐다**(CLAUDE.md 11).
			//
			// ── 계약 (`error` vs `empty_reason`) ───────────────────────────
			//  `error`        = **이 홉이 답을 얻지 못했다**(전송/HTTP/파싱/타임아웃).
			//  `empty_reason` = 답은 얻었는데 **왜 0행인가**(코어엔진이 만든 문장).
			//  불변식: `len(candles)==0` 이면 둘 중 **적어도 하나**는 비어 있지 않다.
			//  소비자 규칙은 배타가 아니라 **우선순위**다 — `error` 가 있으면 폴백,
			//  없고 `empty_reason` 만 있으면 폴백을 멈추고 그 문장을 고지한다.
			//  ("정확히 하나"로 못박으면 미장 경로가 깨진다: 홉 실패 시 두 필드에
			//   같은 사유를 싣는 계약이 이미 배포돼 있다 — market_overseas_chart.go)
			"error":   fetchError,
			"candles": candles,
		}
		seriesFactsJSON(facts, out)
		// 홉이 실패한 회차에는 엔진 사유가 없다 — 계약 불변식(0행이면 사유 하나는
		// 있다)을 지키려고 홉 실패 문장을 여기에도 싣는다(미장과 같은 모양).
		if len(candles) == 0 && out["empty_reason"] == "" && fetchError != "" {
			out["empty_reason"] = fetchError
			out["empty_kind"] = "fetch_failed"
		}
		return intradayJSON(c, out)
	}
}
