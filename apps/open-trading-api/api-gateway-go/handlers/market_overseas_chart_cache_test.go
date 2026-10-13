package handlers

import (
	"testing"
	"time"

	"github.com/gofiber/fiber/v2"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/ussession"
)

func TestOverseasChartCacheMetaUsesResidualAbsoluteExpiry(t *testing.T) {
	t0 := time.Unix(2_000_000_000, 0)
	expiresAt := t0.Add(100 * time.Second)
	payload := fiber.Map{"cache": overseasChartCacheBlock(overseasChartCachePlan{
		Tier: "live", TTL: 100 * time.Second, Stale: time.Minute,
	}, t0)}
	for _, tc := range []struct {
		at   time.Time
		want int
	}{{t0, 100}, {t0.Add(50 * time.Second), 50}, {t0.Add(100 * time.Second), 0}} {
		out := overseasChartWithCacheMeta(payload, true, tc.at, expiresAt)
		meta := out["cache"].(fiber.Map)
		if got := meta["client_ttl_sec"]; got != tc.want {
			t.Fatalf("at=%v residual=%v want=%d", tc.at.Sub(t0), got, tc.want)
		}
		if got := meta["expires_at"]; got != expiresAt.Unix() {
			t.Fatalf("absolute expires_at=%v want=%d", got, expiresAt.Unix())
		}
	}
}

func TestOverseasChartMissingIsNoStoreAndNotExpectedStopsAtRetry(t *testing.T) {
	now := etTime(t, "2026-08-04", 10, 0)
	missing := engineRes(2, "2026-08-04")
	missing.CurrentBarState = "missing_retryable"
	plan := overseasChartCachePlanFor("D", "", missing, now)
	if plan.TTL != 0 || plan.Stale != 0 || plan.Tier != "missing_retryable" {
		t.Fatalf("missing plan=%+v", plan)
	}

	notExpected := engineRes(2, "2026-08-04")
	notExpected.CurrentBarState = "not_expected"
	notExpected.RetryAt = now.Add(37 * time.Second).Format(time.RFC3339)
	plan = overseasChartCachePlanFor("D", "", notExpected, now)
	if plan.TTL > 37*time.Second || plan.Stale > 37*time.Second {
		t.Fatalf("retry_at을 넘긴 plan=%+v", plan)
	}

	for _, finality := range []string{"forming", "provisional"} {
		current := engineRes(2, "2026-08-04")
		current.CurrentBarState = "present"
		current.CurrentBarFinality = finality
		current.RetryAt = now.Add(31 * time.Second).Format(time.RFC3339)
		plan = overseasChartCachePlanFor("D", "", current, now)
		if plan.TTL > 31*time.Second || plan.Stale > 31*time.Second {
			t.Fatalf("%s 권위 경계를 넘긴 plan=%+v", finality, plan)
		}
	}
}

// etTime: 테스트용 ET 벽시계. 세션 등급은 전부 ET 경계에 달려 있어서 UTC/KST 로
// 적으면 서머타임 분기 때문에 읽는 사람이 검산을 못 한다.
func etTime(t *testing.T, layoutDate string, hh, mm int) time.Time {
	t.Helper()
	d, err := time.Parse("2006-01-02", layoutDate)
	if err != nil {
		t.Fatalf("날짜 파싱 %q: %v", layoutDate, err)
	}
	return time.Date(d.Year(), d.Month(), d.Day(), hh, mm, 0, 0, ussession.Location())
}

// engineRes: 등급 판정에 쓰이는 필드만 채운 코어엔진 응답 대역.
// LS 헤더 실측값은 `s_time=200000`(주간거래 개시) / `e_time=180000`(애프터 공급 종료).
func engineRes(rows int, newestTradingDate string) *overseasChartEngineResponse {
	res := &overseasChartEngineResponse{
		MarketOpenLocal:  "200000",
		MarketCloseLocal: "180000",
	}
	for i := 0; i < rows; i++ {
		res.Candles = append(res.Candles, overseasChartEngineCandle{TradingDate: newestTradingDate})
	}
	return res
}

// 라이브 등급은 **봉 폭의 1/3**(하한 20초·상한 120초)이다.
//
// 종전 고정 30초는 두 방향으로 틀렸다: 1분봉에서는 3층 TTL 합(45+30+45=120초)이
// 봉 두 칸이라 화면이 두 봉 뒤처질 수 있었고, 30분봉에서는 같은 30초를 써서
// 진행 중 봉 하나에 60번 물었다.
func TestOverseasChartLiveTierScalesWithBarWidth(t *testing.T) {
	// 2026-08-04 는 화요일. ET 10:00 은 정규장 한복판이라 LS 가 봉을 만들고 있다.
	now := etTime(t, "2026-08-04", 10, 0)
	for _, tc := range []struct {
		period    string
		wantTTL   time.Duration
		wantStale time.Duration
	}{
		{"1m", 20 * time.Second, 15 * time.Minute},   // 60/3=20 → 하한과 같다
		{"3m", 60 * time.Second, 15 * time.Minute},   // 180/3
		{"5m", 100 * time.Second, 15 * time.Minute},  // 300/3
		{"15m", 120 * time.Second, 15 * time.Minute}, // 900/3=300 → 상한 120 으로 접힘
		{"60m", 120 * time.Second, 15 * time.Minute},
		{"D", 120 * time.Second, 12 * time.Hour},
		{"Y", 120 * time.Second, 12 * time.Hour},
	} {
		plan := overseasChartCachePlanFor(tc.period, "", engineRes(2, "2026-08-04"), now)
		if plan.Tier != "live" {
			t.Fatalf("%s: tier = %q, want live (%s)", tc.period, plan.Tier, plan.Reason)
		}
		if plan.TTL != tc.wantTTL {
			t.Fatalf("%s: TTL = %v, want %v", tc.period, plan.TTL, tc.wantTTL)
		}
		if plan.Stale != tc.wantStale {
			t.Fatalf("%s: stale = %v, want %v", tc.period, plan.Stale, tc.wantStale)
		}
	}
}

// LS 공급이 멈춘 구간은 **다음 공급 개시까지** 캐시한다.
//
// 여기가 종전 낭비의 본체다: 주 58시간(주말 50h + ET 18:00~20:00 공백 4×2h) 동안
// 30초 TTL 로 폴마다 사슬 끝까지 갔다 — 열린 차트 1개당 주 10,440 LS 콜.
func TestOverseasChartClosedTierClampsToNextSupplyOpen(t *testing.T) {
	t.Run("평일 ET 18:00~20:00 공백은 20:00 을 넘겨 캐시하지 않는다", func(t *testing.T) {
		// 화요일 18:30 ET — 세션 코드는 아직 after 지만 LS 공급은 18:00 에 끝났다.
		now := etTime(t, "2026-08-04", 18, 30)
		plan := overseasChartCachePlanFor("1m", "", engineRes(2, "2026-08-04"), now)
		if plan.Tier != "closed" {
			t.Fatalf("tier = %q, want closed (%s)", plan.Tier, plan.Reason)
		}
		// 20:00 까지 90분. 격자 한 칸(10분) 물러나므로 80분.
		if plan.TTL != 80*time.Minute {
			t.Fatalf("TTL = %v, want 80m", plan.TTL)
		}
		// **경계를 절대 넘지 않아야 한다** — 넘기면 20:00 에 열리는 주간거래
		// (= 한국 오전) 첫 봉이 그만큼 늦게 보인다.
		if now.Add(plan.TTL).After(etTime(t, "2026-08-04", 20, 0)) {
			t.Fatalf("TTL 이 공급 개시(20:00 ET)를 넘겼다: %v", plan.TTL)
		}
	})

	t.Run("금요일 밤 공백은 토요일이 아니라 일요일 20:00 을 향한다", func(t *testing.T) {
		// 금요일 18:30 ET. 금 20:00 슬롯은 거래일이 토요일이라 닫혀 있고,
		// 실제 재개는 일 20:00 ET(= 한국 월요일 오전 주간거래)다 → 49.5시간.
		now := etTime(t, "2026-08-07", 18, 30)
		plan := overseasChartCachePlanFor("1m", "", engineRes(2, "2026-08-07"), now)
		if plan.Tier != "closed" {
			t.Fatalf("tier = %q, want closed (%s)", plan.Tier, plan.Reason)
		}
		if plan.TTL != overseasChartClosedMaxTTL {
			t.Fatalf("TTL = %v, want 상한 %v", plan.TTL, overseasChartClosedMaxTTL)
		}
		if raw := overseasChartTimeToSupply(now, "200000", "180000"); raw < 49*time.Hour {
			t.Fatalf("다음 공급까지 %v — 토요일을 열려 있다고 봤다", raw)
		}
	})

	t.Run("주말 한복판", func(t *testing.T) {
		now := etTime(t, "2026-08-08", 12, 0) // 토요일 정오
		plan := overseasChartCachePlanFor("D", "", engineRes(2, "2026-08-07"), now)
		if plan.Tier != "closed" || plan.TTL != overseasChartClosedMaxTTL {
			t.Fatalf("tier=%q TTL=%v, want closed/%v (%s)", plan.Tier, plan.TTL, overseasChartClosedMaxTTL, plan.Reason)
		}
		if plan.Stale != overseasChartClosedStale {
			t.Fatalf("stale = %v, want %v", plan.Stale, overseasChartClosedStale)
		}
	})

	t.Run("일요일 20:00 ET 는 이미 열려 있다", func(t *testing.T) {
		// 거래일 기준 판정 — ET 일요일 21:00 은 거래일이 월요일이라 주간거래가 돈다.
		now := etTime(t, "2026-08-09", 21, 0)
		plan := overseasChartCachePlanFor("1m", "", engineRes(2, "2026-08-10"), now)
		if plan.Tier != "live" {
			t.Fatalf("tier = %q, want live — 한국 월요일 오전 주간거래가 막혔다 (%s)", plan.Tier, plan.Reason)
		}
	})
}

// 다음 공급 개시 탐색은 **늦게 만료되는 쪽으로 틀리지 않는다**.
// 격자 한 칸을 물러나므로 결과는 항상 실제 경계 이하다.
func TestOverseasChartTimeToSupplyNeverOvershoots(t *testing.T) {
	for _, hhmm := range [][2]int{{18, 0}, {18, 1}, {18, 7}, {19, 0}, {19, 55}, {19, 59}} {
		now := etTime(t, "2026-08-04", hhmm[0], hhmm[1])
		wait := overseasChartTimeToSupply(now, "200000", "180000")
		if now.Add(wait).After(etTime(t, "2026-08-04", 20, 0)) {
			t.Fatalf("%02d:%02d ET: +%v 가 20:00 을 넘겼다", hhmm[0], hhmm[1], wait)
		}
	}
	// 공급 중이면 0.
	if got := overseasChartTimeToSupply(etTime(t, "2026-08-04", 10, 0), "200000", "180000"); got != 0 {
		t.Fatalf("공급 중인데 %v 를 기다리라고 했다", got)
	}
}

// LS 헤더가 이상값을 주면 공백으로 인정하지 않는다 — 인정하면 하루의 대부분이
// "공급 없음"으로 굳어 라이브 차트가 멈춘다(안전한 방향으로만 틀린다).
func TestOverseasChartSupplyGapRejectsImplausibleHeaders(t *testing.T) {
	if s, e, ok := overseasChartSupplyGap("200000", "180000"); !ok || s != 18*60 || e != 20*60 {
		t.Fatalf("실측 헤더가 거부됐다: %d %d %v", s, e, ok)
	}
	for _, tc := range []struct{ open, close string }{
		{"200000", "000000"}, // 자정 종료 → 하루 전체가 공백이 된다
		{"200000", "093000"}, // 애프터 창 밖
		{"200000", "130000"}, // 조기폐장 — 폭 7시간이라 가드에 걸린다(설계상 포기)
		{"200000", "210000"}, // 종료가 개시보다 늦다
		{"", "180000"},       // 헤더 없음
		{"200000", ""},       //
		{"200000", "18"},     // 잘린 값
		{"200000", "996100"}, // 범위 밖
	} {
		if _, _, ok := overseasChartSupplyGap(tc.open, tc.close); ok {
			t.Fatalf("이상 헤더(open=%q close=%q)를 공백으로 인정했다", tc.open, tc.close)
		}
	}
	// 공백을 인정 못 하면 항상 "공급 중" = 짧은 TTL 로 떨어진다.
	res := &overseasChartEngineResponse{MarketOpenLocal: "200000", MarketCloseLocal: "000000"}
	if plan := overseasChartCachePlanFor("1m", "", res, etTime(t, "2026-08-04", 18, 30)); plan.Tier != "live" {
		t.Fatalf("이상 헤더인데 tier=%q 로 굳혔다", plan.Tier)
	}
}

// 확정 등급: 조회 상한(`to`)이 현지 오늘보다 과거면 그 구간엔 새 봉이 안 붙는다.
func TestOverseasChartSettledTierNeedsAPastEtCalendarDate(t *testing.T) {
	t.Run("과거 상한", func(t *testing.T) {
		now := etTime(t, "2026-08-04", 10, 0)
		plan := overseasChartCachePlanFor("D", "20260701", engineRes(3, "2026-07-01"), now)
		if plan.Tier != "settled" {
			t.Fatalf("tier = %q, want settled (%s)", plan.Tier, plan.Reason)
		}
		if plan.TTL != overseasChartSettledTTL || plan.Stale != overseasChartSettledStale {
			t.Fatalf("TTL=%v stale=%v", plan.TTL, plan.Stale)
		}
	})

	// **거래일과 비교하면 안 된다.** ET 월요일 21:00 은 거래일이 화요일이지만,
	// 그 순간 찍히는 주간거래 봉의 현지 날짜는 여전히 월요일이다. 거래일로
	// 비교하면 `to=<ET 오늘>` 을 과거로 오판해 라이브 구간을 6시간 얼린다.
	t.Run("야간 주간거래 중 to=ET오늘 은 확정이 아니다", func(t *testing.T) {
		now := etTime(t, "2026-08-03", 21, 0) // 월요일 밤 → 거래일은 화요일
		if st := ussession.At(now); st.TradingDate != "2026-08-04" || st.ETDate != "2026-08-03" {
			t.Fatalf("전제 확인 실패: %+v", st)
		}
		plan := overseasChartCachePlanFor("1m", "20260803", engineRes(2, "2026-08-04"), now)
		if plan.Tier == "settled" {
			t.Fatalf("라이브 주간거래 구간을 확정으로 굳혔다 (%s)", plan.Reason)
		}
		if plan.Tier != "live" || plan.TTL != 20*time.Second {
			t.Fatalf("tier=%q TTL=%v, want live/20s", plan.Tier, plan.TTL)
		}
	})

	// 응답 쪽 안전벨트: 상한이 과거여도 라이브 거래일 봉이 섞여 있으면 확정이 아니다.
	t.Run("라이브 봉이 섞이면 확정 아님", func(t *testing.T) {
		now := etTime(t, "2026-08-04", 10, 0)
		plan := overseasChartCachePlanFor("1m", "20260701", engineRes(2, "2026-08-04"), now)
		if plan.Tier == "settled" {
			t.Fatalf("현재 거래일 봉이 실렸는데 확정으로 굳혔다 (%s)", plan.Reason)
		}
	})

	t.Run("상한 없음/미래/파싱불가", func(t *testing.T) {
		now := etTime(t, "2026-08-04", 10, 0)
		for _, to := range []string{"", "20260804", "20260901", "banana", "2026-08-04", "202608"} {
			if plan := overseasChartCachePlanFor("D", to, engineRes(2, "2026-08-04"), now); plan.Tier == "settled" {
				t.Fatalf("to=%q 를 확정으로 봤다", to)
			}
		}
		// 대시 표기도 같은 날짜로 접힌다.
		if got := normalizeOverseasChartDateKey("2026-08-04"); got != "2026-08-04" {
			t.Fatalf("normalizeOverseasChartDateKey = %q", got)
		}
		if got := normalizeOverseasChartDateKey("20260804"); got != "2026-08-04" {
			t.Fatalf("normalizeOverseasChartDateKey = %q", got)
		}
	})
}

// 봉 0개는 오래 굳히지 않는다. 스토어 적재 직전·심볼 오타·LS 일시 결측을 6시간씩
// 캐시하면 사용자가 사유 없는 빈 차트를 반나절 본다.
func TestOverseasChartEmptyResponseCapsTheTtl(t *testing.T) {
	// 주말(정지 등급 6시간)인데 봉이 0개 → 5분/1시간으로 접힌다.
	plan := overseasChartCachePlanFor("D", "", engineRes(0, ""), etTime(t, "2026-08-08", 12, 0))
	if plan.Tier != "closed" {
		t.Fatalf("tier = %q, want closed", plan.Tier)
	}
	if plan.TTL != overseasChartEmptyTTLCap || plan.Stale != overseasChartEmptyStaleCap {
		t.Fatalf("TTL=%v stale=%v, want %v/%v", plan.TTL, plan.Stale, overseasChartEmptyTTLCap, overseasChartEmptyStaleCap)
	}
	// 확정 등급도 마찬가지 — 스토어가 아직 비어 있는 배포 초기가 정확히 이 상황이다.
	settled := overseasChartCachePlanFor("D", "20260701", engineRes(0, ""), etTime(t, "2026-08-04", 10, 0))
	if settled.Tier != "settled" || settled.TTL != overseasChartEmptyTTLCap {
		t.Fatalf("tier=%q TTL=%v", settled.Tier, settled.TTL)
	}
	// 라이브 등급은 이미 5분보다 짧으므로 상한이 작동하지 않는다.
	live := overseasChartCachePlanFor("1m", "", engineRes(0, ""), etTime(t, "2026-08-04", 10, 0))
	if live.TTL != 20*time.Second || live.Stale != overseasChartLiveMinuteStale {
		t.Fatalf("라이브 빈 응답 TTL=%v stale=%v", live.TTL, live.Stale)
	}
}

// 코어엔진 응답이 nil 이어도 등급 판정은 터지지 않는다(실패 경로 방어).
func TestOverseasChartCachePlanHandlesNilResponse(t *testing.T) {
	// 헤더가 없으면 공백을 인정하지 않으므로 정규장 시각엔 라이브다. 봉 0개라
	// 빈 응답 상한도 함께 걸리지만 라이브 20초가 이미 더 짧다.
	plan := overseasChartCachePlanFor("1m", "", nil, etTime(t, "2026-08-04", 10, 0))
	if plan.Tier != "live" || plan.TTL != 20*time.Second || plan.Stale != overseasChartLiveMinuteStale {
		t.Fatalf("nil 응답 등급이 이상하다: %+v", plan)
	}
}

// 봉 폭 환산이 주기 문자열과 어긋나면 TTL 전체가 틀린다.
func TestOverseasChartPeriodSecondsMatchesThePeriodToken(t *testing.T) {
	for period, want := range map[string]int{
		"1m": 60, "3m": 180, "15m": 900, "240m": 14400,
		"D": 0, "W": 0, "M": 0, "Y": 0,
	} {
		if got := overseasChartPeriodSeconds(period); got != want {
			t.Fatalf("overseasChartPeriodSeconds(%q) = %d, want %d", period, got, want)
		}
	}
}
