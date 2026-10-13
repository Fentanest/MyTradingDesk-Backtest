// N17: tier 수치는 보존하고 취득 기준의 절대기한만 한 번 결속한다.
// 늦은 응답에 양수 TTL을 다시 주거나 stale 유예로 원천 기한을 넘기는 방안은 기각한다.
package handlers

import (
	"strconv"
	"strings"
	"time"

	"github.com/koreainvestment/open-trading-api/api-gateway-go/ussession"
)

// 미장(해외주식) 차트 응답의 **캐시 등급**. TTL 을 "분봉이냐 일봉이냐"로만 나누던
// 종전 두 갈래(30초 / 5분)를 "이 응답이 앞으로 변할 수 있는가"로 다시 나눈다.
//
// ## 왜 다시 나누는가 — 종전 수치의 문제
//
// 종전 3중 캐시는 프론트 45초 → 게이트웨이 30초 → 코어엔진 45초였고 상세차트 폴
// 주기는 60초였다. **세 층이 전부 폴 주기보다 짧아** 폴마다 사슬 끝(LS)까지 갔다.
// 그 자체가 항상 낭비인 건 아니다 — 진행 중인 1분봉은 실제로 매 분 바뀌므로
// "폴마다 1회 LS"가 라이브 구간의 **환원 불가능한 비용**이다. 문제는 **변하지
// 않는 구간에도 같은 TTL 을 썼다**는 것이다.
//
// 실측 근거로 계산한다. 1분봉 `days=1` 한 종목 ≈ 1,250봉 → LS 페이지 500행 →
// 3콜, LS 계정 게이트는 1.1초 직렬(`core-engine-rust/src/ls_rest.rs` pace)이므로
// 조회 1회 = 3.3초 점유.
//
//	LS 공급이 멈춘 시간 = 주 58시간
//	  (금 ET 18:00 → 일 ET 20:00 = 50h) + (월~목 ET 18:00~20:00 공백 4 × 2h = 8h)
//	종전: 58h × 60폴/h × 3콜        = 10,440콜/주 = 11,484초 = 게이트 3.19시간/주
//	개선: 주말 6시간 상한 ≈ 9회 + 공백 4회 = 13회 × 3콜 = 39콜/주 = 43초
//	→ 열려 있는 차트 1개당 주당 게이트 3.18시간 회수(99.6% 절감).
//
// 국장 1분봉 백필 실측 처리량이 610키/시(2026-08-08 mtime 대조)이므로, 이 3.18시간은
// **주당 국장 백필 약 1,900키**에 해당한다. 차트를 열어 둔 탭 수만큼 곱해진다.
//
// ## 등급
//
//	settled : `to=` 가 현지(ET) 오늘보다 과거 → 이 구간엔 새 봉이 붙지 않는다.
//	          6시간 / stale 7일.
//	closed  : LS 가 지금 봉을 안 만든다(주말 또는 ET 18:00~20:00 공급 공백).
//	          **다음 공급 개시까지**로 자기 클램프, 60초~6시간. stale 48시간.
//	live    : 그 외. 진행 중 봉이 계속 변하므로 짧게.
//	          분봉은 봉 폭의 1/3(하한 20초·상한 120초), 일봉 계열은 120초.
//
// `closed` 를 "다음 공급 개시까지"로 클램프하는 이유: ET 19:59 에 10분 TTL 로
// 굳히면 20:00 에 열리는 주간거래(= 한국 오전) 첫 봉이 최대 9분 늦게 보인다.
// 경계를 넘겨 캐시하지 않으면 그 함정이 생기지 않는다.
// D 현재 봉은 코어엔진 `retry_at`을 추가 상한으로 쓴다. 그래야 16:00의
// forming→provisional, 20:00의 provisional→final 전환도 게이트웨이 캐시에 막히지
// 않는다. 분봉의 `forming`은 이 규칙 대상이 아니다.
//
// ## 봉 폭의 1/3 규칙 (라이브 분봉)
//
// 계층별 TTL 의 합이 곧 최악 지연이다. 종전 45+30+45 = 120초는 1분봉 **두 칸**이라
// 화면이 두 봉 뒤처질 수 있었다. 층마다 봉 폭의 1/3 을 넘지 않으면 3층 합이 봉
// 하나를 넘지 않는다. 하한 20초는 버스트 흡수용이다(React StrictMode 이중 렌더 +
// 여러 컴포넌트 팬아웃이 ≈2초 안에 도착한다 — 그 10배). 상한 120초는 15분봉
// 이상에서 진행 중 봉이 눈에 띄게 얼지 않게 한다.
//
// 일봉 계열 120초의 근거: 1,200일 차트를 800px 로 그리면 1px ≈ 1.5일이라 2분 묵은
// 진행 중 봉은 화면상 구분되지 않는다. LS 콜은 코어엔진 일봉 TTL(600초)이 이미
// 막고 있어 여기를 줄여도 LS 비용은 늘지 않는다.
//
// ## 알려진 한계
//
// 미국 공휴일·조기폐장은 `ussession` 표에 없다(주말만 판정한다). 그날은 `live` 로
// 분류돼 TTL 이 짧아질 뿐이라 **안전한 방향**으로 틀린다 — 콜이 조금 더 들지언정
// 틀린 봉이 나오지는 않는다. 조기폐장(예: 추수감사절 다음날 ET 13:00)은 아래
// `overseasChartSupplyGap` 의 안전 가드(공백 시작이 애프터 창 안 + 폭 6시간 이내)에
// 걸려 공백으로 인정되지 않는다. 그 가드를 풀면 LS 헤더가 이상값을 줬을 때 하루의
// 대부분이 "공급 없음"으로 굳어 라이브 차트가 멈추므로, 가드를 유지하고 조기폐장
// 절감은 포기한다.

const (
	// 라이브 등급 — 진행 중 봉이 계속 변한다.
	overseasChartLiveMinTTL      = 20 * time.Second
	overseasChartLiveMaxTTL      = 120 * time.Second
	overseasChartLiveMinuteStale = 15 * time.Minute
	overseasChartLiveDailyStale  = 12 * time.Hour

	// 정지 등급 — LS 공급 창 밖. 다음 공급 개시까지로 자기 클램프한다.
	overseasChartClosedMinTTL = 60 * time.Second
	overseasChartClosedMaxTTL = 6 * time.Hour
	overseasChartClosedStale  = 48 * time.Hour

	// 확정 등급 — 요청 상한이 과거라 구간이 더 자라지 않는다.
	// 6시간 상한을 두는 이유: 야간 딥닝 백필이 **더 오래된 봉**을 스토어에 붙일 수
	// 있고(구간의 앞쪽이 깊어진다), 분할 소급 수정도 마감 후에 들어온다.
	overseasChartSettledTTL   = 6 * time.Hour
	overseasChartSettledStale = 7 * 24 * time.Hour

	// 빈 응답 상한 — "없다"는 증거가 약하다. 스토어 적재 직전, 심볼 오타, LS 일시
	// 결측을 6시간씩 굳히면 사용자가 사유 없는 빈 차트를 반나절 본다.
	overseasChartEmptyTTLCap   = 5 * time.Minute
	overseasChartEmptyStaleCap = time.Hour

	// 다음 공급 개시 탐색. 10분 격자로 훑고 **찾은 지점에서 한 칸 물러난다** —
	// 앞당겨 만료되면 조회가 한 번 더 갈 뿐이지만, 경계를 넘겨 캐시하면 개장
	// 첫 봉이 늦게 보인다. 96시간은 주말 + 월요일 공휴일을 덮는 길이다.
	overseasChartSupplyScanStep    = 10 * time.Minute
	overseasChartSupplyScanHorizon = 96 * time.Hour
)

// overseasChartNow: 테스트가 시계를 고정할 수 있게 한 주입점. 세션 경계 동작은
// 벽시계에 달려 있어서 실시각으로는 재현이 불가능하다.
var overseasChartNow = time.Now

// overseasChartCachePlan: 이 응답을 얼마나 오래 신선하다고 볼 것인가.
type overseasChartCachePlan struct {
	// Tier: settled | closed | live.
	Tier string
	// TTL/Stale: 게이트웨이 캐시의 신선·유예 한도.
	TTL   time.Duration
	Stale time.Duration
	// Reason: 사람이 읽는 근거. 응답에 실어 "왜 이 값이 이만큼 묵었는가"를
	// 화면에서 되짚을 수 있게 한다.
	Reason string
}

// overseasChartPeriodSeconds: 정규화된 주기의 봉 폭(초). 일봉 계열은 0.
func overseasChartPeriodSeconds(period string) int {
	if !isOverseasChartMinutePeriod(period) {
		return 0
	}
	n, err := strconv.Atoi(strings.TrimSuffix(period, "m"))
	if err != nil || n <= 0 {
		// normalizeOverseasChartPeriod 가 이미 걸러 주지만, 여기서 0 을 돌려주면
		// 분봉이 일봉 TTL 을 타므로 최소 주기로 접는다.
		return 60
	}
	return n * 60
}

// overseasChartAfterStartMin: 계약본 표에서 애프터 창 시작(ET 16:00)을 읽는다.
// 상수를 여기 다시 적으면 시간표가 두 벌이 된다(CLAUDE.md 12).
func overseasChartAfterStartMin() int {
	for _, w := range ussession.Windows {
		if w.Code == ussession.After {
			return w.StartMin
		}
	}
	return 16 * 60
}

// parseOverseasChartLocalHHMM: LS 헤더 `HHMMSS` → ET 자정 기준 분. 실패면 false.
func parseOverseasChartLocalHHMM(raw string) (int, bool) {
	v := strings.TrimSpace(raw)
	if len(v) < 4 {
		return 0, false
	}
	hh, err1 := strconv.Atoi(v[0:2])
	mm, err2 := strconv.Atoi(v[2:4])
	if err1 != nil || err2 != nil || hh < 0 || hh > 24 || mm < 0 || mm > 59 {
		return 0, false
	}
	return hh*60 + mm, true
}

// overseasChartSupplyGap: LS 가 봉 공급을 끊는 구간 [start,end) (ET 분).
//
// 실측 헤더는 `market_close_local=180000` / `market_open_local=200000` 이다 —
// 즉 ET 18:00 에 공급이 끝나고 20:00 에 주간거래로 다시 시작한다. 애프터 세션 창은
// 20:00 까지지만 그 마지막 두 시간엔 새 봉이 오지 않는다.
//
// **헤더를 무조건 믿지 않는다.** 값이 이상하면(예: close=000000) 하루의 대부분을
// "공급 없음"으로 판정해 라이브 차트를 얼려 버린다. 그래서 (a) 공백 시작이 애프터
// 창 안이고 (b) 폭이 6시간 이내일 때만 유효한 공백으로 인정한다. 나머지는 공백
// 없음으로 보고 짧은 TTL(=안전한 방향)로 떨어진다.
func overseasChartSupplyGap(openLocal, closeLocal string) (int, int, bool) {
	closeMin, ok := parseOverseasChartLocalHHMM(closeLocal)
	if !ok {
		return 0, 0, false
	}
	openMin, ok := parseOverseasChartLocalHHMM(openLocal)
	if !ok {
		return 0, 0, false
	}
	if closeMin < overseasChartAfterStartMin() || openMin <= closeMin || openMin > 24*60 {
		return 0, 0, false
	}
	if openMin-closeMin > 6*60 {
		return 0, 0, false
	}
	return closeMin, openMin, true
}

// overseasChartSupplyActive: 지금 LS 가 이 종목 봉을 만들고 있는가.
//
// 두 가지가 겹친다: (1) 계약본 세션 판정 — 주말은 **거래일 기준**으로 닫힌다
// (ET 금 21:00 은 거래일이 토요일이라 닫힘, ET 일 21:00 은 거래일이 월요일이라
// 열림), (2) LS 헤더 공백(ET 18:00~20:00).
func overseasChartSupplyActive(now time.Time, openLocal, closeLocal string) bool {
	if !ussession.At(now).Open {
		return false
	}
	gapStart, gapEnd, ok := overseasChartSupplyGap(openLocal, closeLocal)
	if !ok {
		return true
	}
	et := now.In(ussession.Location())
	minuteOfDay := et.Hour()*60 + et.Minute()
	return minuteOfDay < gapStart || minuteOfDay >= gapEnd
}

// overseasChartTimeToSupply: 지금부터 LS 공급이 다시 시작될 때까지.
//
// 경계를 직접 계산하지 않고 **같은 판정기를 앞으로 훑는다** — 주말·야간·공급 공백이
// 겹치는 경우(금 18:30 → 다음 공급은 일 20:00)를 특수 분기 없이 맞힌다. 격자 한 칸을
// 물러나므로 결과는 항상 실제 경계 **이하**다(늦게 만료되는 쪽으로 틀리지 않는다).
func overseasChartTimeToSupply(now time.Time, openLocal, closeLocal string) time.Duration {
	for d := time.Duration(0); d <= overseasChartSupplyScanHorizon; d += overseasChartSupplyScanStep {
		if !overseasChartSupplyActive(now.Add(d), openLocal, closeLocal) {
			continue
		}
		if d < overseasChartSupplyScanStep {
			return 0
		}
		return d - overseasChartSupplyScanStep
	}
	return overseasChartSupplyScanHorizon
}

// normalizeOverseasChartDateKey: "20260807" / "2026-08-07" → "2026-08-07".
// 실패면 빈 문자열 — 비교에 쓰이지 않는다.
func normalizeOverseasChartDateKey(raw string) string {
	v := strings.ReplaceAll(strings.TrimSpace(raw), "-", "")
	if len(v) != 8 {
		return ""
	}
	for _, ch := range v {
		if ch < '0' || ch > '9' {
			return ""
		}
	}
	return v[0:4] + "-" + v[4:6] + "-" + v[6:8]
}

// overseasChartWindowIsSettled: 요청 구간이 통째로 과거인가.
//
// `to` 는 코어엔진 계약상 **현지(ET) 조회 상한 YYYYMMDD** 다. 그래서 비교 대상은
// 거래일(TradingDate)이 아니라 **ET 달력 날짜(ETDate)** 여야 한다 — ET 8/7 21:00 은
// 거래일이 8/8 이지만 그 순간 찍히는 주간거래 봉의 현지 날짜는 8/7 이라, 거래일과
// 비교하면 `to=20260807` 을 "과거"로 오판해 **라이브 구간을 6시간 얼린다**.
//
// 응답 쪽에서 한 겹 더 막는다: 마지막 봉(오름차순)의 거래일이 현재 거래일 이상이면
// 무슨 이유로든 라이브 봉이 섞인 것이므로 확정으로 보지 않는다.
func overseasChartWindowIsSettled(to string, res *overseasChartEngineResponse, now time.Time) bool {
	key := normalizeOverseasChartDateKey(to)
	if key == "" {
		return false
	}
	state := ussession.At(now)
	if key >= state.ETDate {
		return false
	}
	if res != nil && len(res.Candles) > 0 {
		newest := strings.TrimSpace(res.Candles[len(res.Candles)-1].TradingDate)
		if newest != "" && newest >= state.TradingDate {
			return false
		}
	}
	return true
}

func clampOverseasChartTTL(d, lo, hi time.Duration) time.Duration {
	if d < lo {
		return lo
	}
	if d > hi {
		return hi
	}
	return d
}

// overseasChartLivePlan: 라이브 등급의 TTL(§봉 폭의 1/3 규칙).
func overseasChartLivePlan(period string) overseasChartCachePlan {
	if barSeconds := overseasChartPeriodSeconds(period); barSeconds > 0 {
		ttl := clampOverseasChartTTL(
			time.Duration(barSeconds)*time.Second/3,
			overseasChartLiveMinTTL, overseasChartLiveMaxTTL,
		)
		return overseasChartCachePlan{
			Tier: "live", TTL: ttl, Stale: overseasChartLiveMinuteStale,
			Reason: "LS 공급 중 — 진행 중 " + period + " 봉이 계속 변한다. 봉 폭의 1/3(" +
				strconv.Itoa(int(ttl.Seconds())) + "초)까지만 신선으로 본다",
		}
	}
	return overseasChartCachePlan{
		Tier: "live", TTL: overseasChartLiveMaxTTL, Stale: overseasChartLiveDailyStale,
		Reason: "LS 공급 중 — 오늘 봉이 아직 확정 전이다. 일봉 계열은 120초(장기 차트 1px ≈ 1.5일이라 그 안에서는 화면상 차이가 없다)",
	}
}

// overseasChartCachePlanFor: 응답 내용으로 캐시 등급을 정한다.
func overseasChartCachePlanFor(period, to string, res *overseasChartEngineResponse, now time.Time) overseasChartCachePlan {
	openLocal, closeLocal := "", ""
	rows := 0
	if res != nil {
		openLocal, closeLocal = res.MarketOpenLocal, res.MarketCloseLocal
		rows = len(res.Candles)
	}
	if res != nil && res.CurrentBarState == "missing_retryable" {
		return overseasChartCachePlan{
			Tier: "missing_retryable", TTL: 0, Stale: 0,
			Reason: "현재 권위 봉 결손 — 전 계층 무저장, 다음 폴에서 즉시 재시도",
		}
	}

	plan := overseasChartLivePlan(period)
	switch {
	case overseasChartWindowIsSettled(to, res, now):
		plan = overseasChartCachePlan{
			Tier: "settled", TTL: overseasChartSettledTTL, Stale: overseasChartSettledStale,
			Reason: "조회 상한 to=" + to + " 이 현지(ET) 오늘보다 과거다 — 이 구간엔 새 봉이 붙지 않는다",
		}
	case !overseasChartSupplyActive(now, openLocal, closeLocal):
		wait := overseasChartTimeToSupply(now, openLocal, closeLocal)
		ttl := clampOverseasChartTTL(wait, overseasChartClosedMinTTL, overseasChartClosedMaxTTL)
		resume := now.Add(wait).In(ussession.Location()).Format("2006-01-02 15:04")
		plan = overseasChartCachePlan{
			Tier: "closed", TTL: ttl, Stale: overseasChartClosedStale,
			Reason: "LS 공급 창 밖(주말 또는 ET 애프터 종료~주간거래 개시 공백) — 다시 봉이 붙는 " +
				resume + " ET 를 넘겨서 캐시하지 않는다",
		}
	}

	if rows == 0 {
		// 봉 0개는 "이 구간에 자료가 없다"의 증거로 약하다. 스토어가 아직 비어
		// 있는 배포 초기에 특히 그렇다 — 적재가 끝나도 반나절 빈 차트가 남는다.
		plan.TTL, plan.Stale = capOverseasChartPlan(plan.TTL, plan.Stale)
		plan.Reason += " · 봉 0개라 캐시를 " +
			strconv.Itoa(int(overseasChartEmptyTTLCap.Seconds())) + "초로 줄였다(빈 결과를 굳히지 않는다)"
	} else if res != nil && strings.TrimSpace(res.LiveError) != "" {
		// 과거는 스토어에서 나왔는데 **오늘 봉만 실패**한 응답이다. 내용상으로는
		// 완결된 구간처럼 보여서 정지/확정 등급을 받을 수 있는데, 그대로 몇 시간
		// 굳히면 오늘 봉이 복구된 뒤에도 어제까지만 그려진 차트가 남는다.
		plan.TTL, plan.Stale = capOverseasChartPlan(plan.TTL, plan.Stale)
		plan.Reason += " · 오늘 봉 조회가 실패해(live_error) 캐시를 " +
			strconv.Itoa(int(overseasChartEmptyTTLCap.Seconds())) + "초로 줄였다"
	}
	if retryAt, ok := overseasChartRetryDeadline(period, res); ok {
		untilRetry := retryAt.Sub(now)
		if untilRetry < 0 {
			untilRetry = 0
		}
		if plan.TTL > untilRetry {
			plan.TTL = untilRetry
		}
		if plan.Stale > untilRetry {
			plan.Stale = untilRetry
		}
		plan.Reason += " · 현재 봉 권위 상태는 retry_at을 넘겨 캐시하지 않는다"
	}

	return plan
}

// capOverseasChartPlan: 불완전한 응답에 씌우는 상한.
func capOverseasChartPlan(ttl, stale time.Duration) (time.Duration, time.Duration) {
	if ttl > overseasChartEmptyTTLCap {
		ttl = overseasChartEmptyTTLCap
	}
	if stale > overseasChartEmptyStaleCap {
		stale = overseasChartEmptyStaleCap
	}
	return ttl, stale
}

// Same existing applicability for tier and absolute bound; even an already past
// retry_at stays that exact deadline rather than being shifted to acquisition.
func overseasChartRetryDeadline(period string, res *overseasChartEngineResponse) (time.Time, bool) {
	if res == nil || !(res.CurrentBarState == "not_expected" ||
		(normalizeOverseasChartPeriod(period) == "D" && (res.CurrentBarFinality == "forming" || res.CurrentBarFinality == "provisional"))) {
		return time.Time{}, false
	}
	deadline, err := time.Parse(time.RFC3339, strings.TrimSpace(res.RetryAt))
	return deadline, err == nil
}

// overseasChartCacheDeadlines binds existing tier durations to acquisition once.
// Existing retry clamps are already in plan. Closed supply's conservative next
// opening is a hard bound even when the old tier minimum exceeds the remainder.
// N16's validated fresh_until is consumed when supplied; missing calendar/source
// deadlines are not invented, and wire bytes are never reserialized here.
func overseasChartCacheDeadlines(period string, plan overseasChartCachePlan, res *overseasChartEngineResponse, acquired time.Time) (time.Time, time.Time) {
	fresh, stale := acquired.Add(plan.TTL), acquired.Add(plan.Stale)
	clamp := func(hard time.Time) {
		if hard.Before(fresh) {
			fresh = hard
		}
		if hard.Before(stale) {
			stale = hard
		}
	}
	if deadline, ok := overseasChartRetryDeadline(period, res); ok {
		clamp(deadline)
	}
	if plan.Tier == "closed" && res != nil {
		clamp(acquired.Add(overseasChartTimeToSupply(acquired, res.MarketOpenLocal, res.MarketCloseLocal)))
	}
	if res != nil {
		if stamp, ok := res.Intraday.Verdict.Evidence["fresh_until_ts"].(float64); ok && stamp > 0 {
			clamp(time.Unix(int64(stamp), 0))
		}
	}
	// HTTP exposes whole epoch seconds. Round down once, never claim a later
	// internal lifetime than the exact expires_at sent to the client.
	return fresh.Truncate(time.Second), stale.Truncate(time.Second)
}
