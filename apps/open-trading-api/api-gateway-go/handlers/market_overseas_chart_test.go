package handlers

import (
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"strings"
	"sync/atomic"
	"testing"
	"time"

	"github.com/koreainvestment/open-trading-api/api-gateway-go/ussession"

	"github.com/gofiber/fiber/v2"
)

// engineStub: 코어엔진 `/api/ls/overseas/candles/:symbol` 대역. 마지막 요청 URI를
// 기록해 파라미터가 어떻게 넘어갔는지 검증한다.
func engineStub(t *testing.T, status int, body string) (*httptest.Server, *atomic.Value) {
	t.Helper()
	seen := &atomic.Value{}
	seen.Store("")
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		seen.Store(r.URL.RequestURI())
		w.Header().Set("Content-Type", "application/json")
		w.WriteHeader(status)
		_, _ = w.Write([]byte(body))
	}))
	t.Cleanup(server.Close)
	return server, seen
}

// overseasChartOKBody: 코어엔진 정상 응답 대역.
//
// 봉 두 개는 2026-08-07 AAPL 실측 경계값이다(라벨은 **구간 시작**):
// `09:29` 프리마켓 마지막 봉 944주 / `09:30` 정규장 첫 봉 56,235주(개장 물량).
// 헤더 `market_open_local` 은 LS 가 실제로 주는 `200000`(= ET 20:00 주간거래 개시)
// 이고 `market_close_local` 은 `180000`(LS 애프터 공급 종료)이다.
const overseasChartOKBody = `{
  "symbol":"AAPL","exchange":"NAS","exchcd":"82","keysymbol":"82AAPL",
  "period":"1m","source":"ls_g3203","tr":"g3203","gubun":"",
  "timezone":"America/New_York","session":"all",
  "session_windows":[{"code":"premarket","label":"프리마켓","start_min":240,"end_min":570}],
  "session_note":"세션은 현지(ET) 시각 창으로만 자른다.",
  "now_session":{"code":"regular","label":"정규장","open":true,
    "et_date":"2026-08-07","et_time":"09:35:00","trading_date":"2026-08-07"},
  "bar_labeling":"interval_start",
  "bar_labeling_note":"봉의 ts/local_time 은 구간 시작 시각이다.",
  "session_counts":{"daytime":0,"premarket":1,"regular":1,"after":0,"closed":0},
  "session_unlabeled":0,"session_exact":true,
  "session_exact_basis":"grid_alignment(assumed_midnight_anchor)",
  "market_open_local":"200000","market_close_local":"180000","timediff":"-13",
  "daytime_window_source":{"start_local":"200000","basis":"ls_g3203_s_time",
    "ls_s_time":"200000","confirmed_by_ls_header":true,
    "note":"주간거래 봉은 ET 20:00(=LS s_time)부터다. KIS 주간거래(BAQ/BAY/BAA) 주문 접수는 KST 10:00(≈ET 21:00 EDT) 개시라 앞 한 시간은 조회만 되고 주문은 안 된다."},
  "market_hours_note":"LS 헤더 장 운영 구간(현지 ET): 시작 20:00 / 종료 18:00(익일). 헤더 밖 빈 슬롯의 원인은 별도 정책 증거가 없으면 미확인이다.",
  "ls_pages":2,"truncated":false,"stale":false,"error":null,
  "local_date_basis":"local","count":2,"total_count":2,"empty_reason":null,
  "candles":[
    {"ts":1786109340,"local_date":"20260807","local_time":"092900",
     "ts_end":1786109400,"local_date_end":"20260807","local_time_end":"093000",
     "trading_date":"2026-08-07",
     "session":"premarket","open":311.94,"high":311.94,"low":311.37,"close":311.65,"volume":595,"amount":0},
    {"ts":1786109400,"local_date":"20260807","local_time":"093000",
     "ts_end":1786109460,"local_date_end":"20260807","local_time_end":"093100",
     "trading_date":"2026-08-07",
     "session":"regular","open":311.37,"high":313.42,"low":311.135,"close":312.7,"volume":56235,"amount":0}
  ]}`

// overseasChartStoreBody: **스토어 레그가 붙은** 코어엔진 응답 대역.
//
// 같은 두 봉이지만 앞의 09:29 봉은 캔들 스토어 CSV(`candle-store/us/1m/AAPL.csv`)
// 에서, 뒤의 09:30 봉은 방금 LS 에서 받은 오늘 봉에서 나왔다. `source` 가
// `store+ls_g3203` 으로 바뀌고 행수·커버리지·봉 단위 origin 이 함께 온다.
const overseasChartStoreBody = `{
  "symbol":"AAPL","exchange":"NAS","exchcd":"82","keysymbol":"82AAPL",
  "period":"1m","source":"store+ls_g3203","tr":"g3203","gubun":"",
  "timezone":"America/New_York","session":"all",
  "bar_labeling":"interval_start",
  "bar_labeling_note":"봉의 ts/local_time 은 구간 시작 시각이다.",
  "market_open_local":"200000","market_close_local":"180000","timediff":"-13",
  "store_rows":1,"live_rows":1,
  "store_coverage":{"from":"20240102","to":"20260806"},
  "count":2,"total_count":2,
  "candles":[
    {"ts":1786109340,"local_date":"20260807","local_time":"092900",
     "ts_end":1786109400,"trading_date":"2026-08-07","session":"premarket",
     "open":311.94,"high":311.94,"low":311.37,"close":311.65,"volume":595,"amount":0,
     "origin":"store"},
    {"ts":1786109400,"local_date":"20260807","local_time":"093000",
     "ts_end":1786109460,"trading_date":"2026-08-07","session":"regular",
     "open":311.37,"high":313.42,"low":311.135,"close":312.7,"volume":56235,"amount":0,
     "origin":"ls"}
  ]}`

// overseasChartExchangeResolvedBody: **요청이 거래소를 지정하지 않아** 코어엔진이
// 유니버스 매니페스트로 축을 해석한 응답 대역(NYSE 종목 IBM → exchcd 81).
// 종전에는 게이트웨이가 미지정을 82 로 접어 버려 이 경로 자체가 없었고, IBM 은
// 나스닥 축으로 조회돼 0봉이 됐다(실측).
const overseasChartExchangeResolvedBody = `{
  "symbol":"IBM","exchange":"NYS","exchcd":"81","exchange_source":"universe_manifest",
  "keysymbol":"81IBM","period":"D","source":"ls_g3204","tr":"g3204","gubun":"2",
  "timezone":"America/New_York","session":"all",
  "bar_labeling":"interval_start",
  "count":1,"total_count":1,
  "candles":[
    {"ts":1786104000,"local_date":"20260807","local_time":"",
     "trading_date":"2026-08-07","session":"",
     "open":311.0,"high":313.0,"low":310.0,"close":312.0,"volume":1000,"amount":0}
  ]}`

// pinOverseasChartClock: 등급 판정 시계를 고정한다. 세션 경계 동작은 벽시계에
// 달려 있어 실시각으로는 재현이 불가능하다.
func pinOverseasChartClock(t *testing.T, at time.Time) {
	t.Helper()
	prev := overseasChartNow
	overseasChartNow = func() time.Time { return at }
	t.Cleanup(func() { overseasChartNow = prev })
}

// callOverseasChart: 핸들러를 한 번 태우고 디코드된 본문을 돌려준다.
func callOverseasChart(t *testing.T, deps *Deps, target string) map[string]any {
	t.Helper()
	app := fiber.New()
	RegisterOverseasChart(app.Group("/api/markets/overseas"), deps)
	req := httptest.NewRequest(http.MethodGet, target, nil)
	resp, err := app.Test(req, -1)
	if err != nil {
		t.Fatalf("app.Test: %v", err)
	}
	defer resp.Body.Close()
	var out map[string]any
	if err := json.NewDecoder(resp.Body).Decode(&out); err != nil {
		t.Fatalf("decode: %v", err)
	}
	return out
}

// 거래소 별칭이 하나의 LS `exchcd` 로 접힌다 — 별칭마다 캐시 엔트리가 갈라지면
// 같은 종목에 LS 콜이 몇 배로 든다(CLAUDE.md 7).
//
// **미지정은 82 가 아니라 ""(미상)이다.** 종전에는 82(나스닥)로 접어서, `exchange`
// 없이 부른 NYSE 종목이 나스닥 축으로 조회돼 사유 없는 0봉이 됐다(실측: IBM 0봉 /
// `&exchange=NYS` 200봉). 미상을 그대로 흘려보내야 코어엔진이 심볼→거래소를 해석한다.
func TestOverseasChartExchangeAliasesFoldToOneExchcd(t *testing.T) {
	for _, raw := range []string{"NYS", "nyse", "AMS", "amex", "81", "us-nyse"} {
		if got := normalizeOverseasChartExchange(raw); got != "81" {
			t.Fatalf("normalizeOverseasChartExchange(%q) = %q, want 81", raw, got)
		}
	}
	for _, raw := range []string{"NAS", "nasdaq", "82", "NASD"} {
		if got := normalizeOverseasChartExchange(raw); got != "82" {
			t.Fatalf("normalizeOverseasChartExchange(%q) = %q, want 82", raw, got)
		}
	}
	for _, raw := range []string{"", "  ", "???"} {
		if got := normalizeOverseasChartExchange(raw); got != "" {
			t.Fatalf("normalizeOverseasChartExchange(%q) = %q, want \"\"(미상)", raw, got)
		}
	}
}

// 거래소 미지정이면 코어엔진 URL 에 `exchange` 를 싣지 않는다 — 실어 버리면
// 코어엔진이 유니버스 매니페스트로 축을 해석할 기회 자체가 사라진다.
func TestOverseasChartEngineURLOmitsUnspecifiedExchange(t *testing.T) {
	got := buildOverseasChartEngineURL("http://e", "IBM", "", "D", "all", 0, 3000, "")
	if strings.Contains(got, "exchange=") {
		t.Fatalf("거래소 미지정인데 URL 에 실렸다: %s", got)
	}
	got = buildOverseasChartEngineURL("http://e", "IBM", "81", "D", "all", 0, 3000, "")
	if !strings.Contains(got, "exchange=81") {
		t.Fatalf("exchange=81 이 URL 에 없다: %s", got)
	}
}

// 코어엔진이 밝힌 거래소 축 근거가 홉을 건너 살아남는다. 이 값이 없으면 화면은
// "왜 이 축으로 봤는지"를 말할 수 없고, 빈 배열이 다시 조용해진다.
func TestOverseasChartCarriesExchangeSourceThroughTheHop(t *testing.T) {
	server, _ := engineStub(t, http.StatusOK, overseasChartExchangeResolvedBody)
	out := callOverseasChart(t, &Deps{RustEngine: server.URL},
		"/api/markets/overseas/candles/IBM?period=D")
	if out["exchange_source"] != "universe_manifest" {
		t.Fatalf("exchange_source 가 유실됐다: %v", out["exchange_source"])
	}
	if out["exchcd"] != "81" {
		t.Fatalf("코어엔진이 해석한 축이 유실됐다: %v", out["exchcd"])
	}

	// 구버전 코어엔진(필드 없음)은 `unknown` 이다 — 빈 문자열로 흘리면 프론트가
	// "필드가 없다"와 "모른다"를 구분하지 못한다.
	legacy, _ := engineStub(t, http.StatusOK, overseasChartOKBody)
	out = callOverseasChart(t, &Deps{RustEngine: legacy.URL},
		"/api/markets/overseas/candles/AAPL?period=1m")
	if out["exchange_source"] != "unknown" {
		t.Fatalf("구버전 응답의 exchange_source = %v, want unknown", out["exchange_source"])
	}
}

func TestOverseasChartCarriesN0AuthorityEnumsThroughTheHop(t *testing.T) {
	// N17: this pass-through fixture is acquired before its real retry deadline.
	pinOverseasChartClock(t, time.Date(2026, 8, 7, 21, 30, 0, 0, time.UTC))
	body := strings.Replace(overseasChartOKBody, `"candles":`, `
  "current_bar_state":"present","current_bar_ts":1786109400,
  "expected_bucket":"2026-08-07","state_as_of":"2026-08-07T21:30:00Z",
  "retry_at":"2026-08-07T21:40:00Z","current_bar_source":"store+live",
  "trading_date":"2026-08-07","expected_source_axis":"official_regular",
  "live_leg_outcome":"no_row","live_leg_rows":0,"skipped_reason":"",
  "provider_error_class":"","provider_error_message":"",
  "current_bar_finality":"provisional","candles":`, 1)
	server, _ := engineStub(t, http.StatusOK, body)
	out := callOverseasChart(t, &Deps{RustEngine: server.URL},
		"/api/markets/overseas/candles/AAPL?period=D&exchange=NAS")

	want := map[string]any{
		"trading_date": "2026-08-07", "expected_source_axis": "official_regular",
		"live_leg_outcome": "no_row", "live_leg_rows": float64(0),
		"skipped_reason": "", "provider_error_class": "",
		"provider_error_message": "", "current_bar_finality": "provisional",
	}
	for key, expected := range want {
		if out[key] != expected {
			t.Fatalf("%s pass-through = %#v, want %#v", key, out[key], expected)
		}
	}
}

// 주기 정규화는 코어엔진과 같은 규칙이어야 왕복해도 값이 흔들리지 않는다.
func TestOverseasChartPeriodNormalization(t *testing.T) {
	for raw, want := range map[string]string{
		"":       "1m",
		"1m":     "1m",
		"15M":    "15m",
		"30":     "30m",
		"60min":  "60m",
		"banana": "1m",
		"9999m":  "1m",
		"0m":     "1m",
		"d":      "D",
		"1D":     "D",
		"weekly": "W",
		"M":      "M",
		"Y":      "Y",
	} {
		if got := normalizeOverseasChartPeriod(raw); got != want {
			t.Fatalf("normalizeOverseasChartPeriod(%q) = %q, want %q", raw, got, want)
		}
	}
	if !isOverseasChartMinutePeriod("15m") || isOverseasChartMinutePeriod("D") {
		t.Fatal("분봉/일봉 계열 판정이 어긋난다")
	}
}

// `1M`(대문자) = 월봉, `1m`(소문자) = 1분봉. 회귀 고정.
//
// 종전에는 ToUpper 를 먼저 해서 `1M` 이 어느 목록에도 안 걸리고 숫자 폴스루
// (`TrimSuffix(v,"M")` → "1")로 떨어져 **월봉 요청에 1분봉**이 나갔다
// (실측: `?period=1M&limit=50` → period "1m", tr g3203, 1분 간격 봉).
// `1D`/`1W`/`1Y` 는 목록에 있는데 `1M` 만 빠진 비대칭이라 월봉만 조용히 어긋났다.
func TestOverseasChartMonthlyTokenIsCaseSensitive(t *testing.T) {
	for raw, want := range map[string]string{
		"1M":   "M", // 대문자 M = 월봉
		" 1M ": "M",
		"1m":   "1m", // 소문자 m = 1분봉
		"1MO":  "M",
		"1mo":  "M",
		"m":    "M",
		"1W":   "W",
		"1Y":   "Y",
		"15M":  "15m", // 1 이 아닌 수 + 대문자 M 은 종전대로 분봉
		"240M": "240m",
	} {
		if got := normalizeOverseasChartPeriod(raw); got != want {
			t.Fatalf("normalizeOverseasChartPeriod(%q) = %q, want %q", raw, got, want)
		}
	}
	// 코어엔진과 **같은 어휘**여야 왕복해도 값이 흔들리지 않는다: 월봉은 분봉
	// 계열로 분류되지 않아야 조회 폭/페이지 상한이 일봉 산식을 탄다.
	if isOverseasChartMinutePeriod(normalizeOverseasChartPeriod("1M")) {
		t.Fatal("1M(월봉)이 분봉 계열로 분류됐다 — days/페이지 상한이 분봉 산식을 탄다")
	}
}

// 세션 별칭은 계약본 해석기(ussession.Parse)가 흡수하고, 알 수 없는 값은
// all(전체)로 안전하게 떨어진다. 데스크 탭 id("pre")도 계약본 코드로 접힌다.
func TestOverseasChartSessionNormalizationDelegatesToTheContractParser(t *testing.T) {
	for raw, want := range map[string]string{
		"premarket":    "premarket",
		"PRE":          "premarket",
		"pre-market":   "premarket",
		"after-market": "after",
		" regular ":    "regular",
		"day":          "daytime",
		"overnight":    "daytime",
		"all":          "all",
		"":             "all",
		"nonsense":     "all",
	} {
		if got := normalizeOverseasChartSession(raw); got != want {
			t.Fatalf("normalizeOverseasChartSession(%q) = %q, want %q", raw, got, want)
		}
	}
	// 게이트웨이가 두 번째 표를 만들지 않았는지 — 계약본 해석기와 결과가 같아야 한다.
	for _, raw := range []string{"pre", "premarket", "regular", "after", "daytime", "closed"} {
		code, ok := ussession.Parse(raw)
		if !ok {
			t.Fatalf("ussession.Parse(%q) 가 실패했다", raw)
		}
		if got := normalizeOverseasChartSession(raw); got != string(code) {
			t.Fatalf("%q: 게이트웨이 %q != 계약본 %q", raw, got, code)
		}
	}
}

// 분봉 일수 상한이 LS 초당1 예산을 지킨다 — 상한이 풀리면 요청 하나가 게이트를
// 수십 초 점유한다.
func TestOverseasChartDaysClampProtectsTheLsBudget(t *testing.T) {
	// 분봉 기본은 **0 = 미지정**이다 — 주기별 기본 폭은 코어엔진
	// `default_minute_days` 하나가 정본이고, 게이트웨이가 두 번째 벌을 만들지 않는다.
	if got := parseOverseasChartDays("", true, "1m"); got != 0 {
		t.Fatalf("분봉 기본 일수 = %d, want 0(미지정)", got)
	}
	if got := parseOverseasChartDays("999", true, "1m"); got != 5 {
		t.Fatalf("1분봉 일수 상한 = %d, want 5", got)
	}
	if got := parseOverseasChartDays("-3", true, "1m"); got != 0 {
		t.Fatalf("잘못된 입력 = %d, want 0(미지정)", got)
	}
	// 일봉 계열 기본도 **0 = 미지정**이다. 종전 1200 은 코어엔진에서 스토어 읽기
	// 하한이 되어 월봉 188행을 41봉으로 잘랐다(1200/30.44 = 39.4개월, 실측
	// 2026-08-09 AAPL M). 미지정을 그대로 흘려보내야 코어엔진이 "폭 제한 없음"을
	// 보고 스토어 전량을 준다.
	if got := parseOverseasChartDays("", false, "D"); got != 0 {
		t.Fatalf("일봉 기본 일수 = %d, want 0(미지정)", got)
	}
	for _, period := range []string{"D", "W", "M", "Y"} {
		if got := parseOverseasChartDays("", false, period); got != 0 {
			t.Fatalf("%s 기본 일수 = %d, want 0(미지정)", period, got)
		}
	}
	// 명시한 폭은 종전 그대로 존중하고 상한도 그대로다.
	if got := parseOverseasChartDays("1200", false, "D"); got != 1200 {
		t.Fatalf("명시한 일수가 무시됐다 = %d, want 1200", got)
	}
	if got := parseOverseasChartDays("999999", false, "D"); got != 20000 {
		t.Fatalf("일봉 일수 상한 = %d, want 20000", got)
	}
}

// 반환 봉 수 기본 상한이 스토어 깊이를 자르지 않는다.
//
// 종전 기본값 3,000 은 실측 `candle-store/us/D/AAPL.csv` 3,922행(2011-01-03~)을
// 12년에서 잘랐다. 일봉 계열만 올리고 분봉은 종전 그대로다 — 1분봉 5거래일이
// 6,600행이라 분봉까지 올리면 페이로드만 커지고 화면이 쓰지도 않는다.
func TestOverseasChartLimitDefaultDoesNotCapStoreDepth(t *testing.T) {
	if got := parseOverseasChartLimit("", true); got != 3000 {
		t.Fatalf("분봉 기본 limit = %d, want 3000", got)
	}
	if got := parseOverseasChartLimit("", false); got != 20000 {
		t.Fatalf("일봉 기본 limit = %d, want 20000", got)
	}
	// 1985-01-01 하한까지의 미장 거래일 수(약 10,300)보다 커야 기본값이 깊이를
	// 자르지 않는다.
	if got := parseOverseasChartLimit("", false); got <= 42*252 {
		t.Fatalf("일봉 기본 limit %d 가 1985 하한 히스토리를 자른다", got)
	}
	// 요청이 명시하면 그 값이 이기고, 상한은 종전 그대로다.
	if got := parseOverseasChartLimit("500", false); got != 500 {
		t.Fatalf("명시한 limit 이 무시됐다 = %d, want 500", got)
	}
	if got := parseOverseasChartLimit("999999", false); got != overseasChartMaxLimit {
		t.Fatalf("limit 상한 = %d, want %d", got, overseasChartMaxLimit)
	}
}

// 굵은 분봉 주기의 거래일 상한이 5에 묶여 커버리지가 붕괴하지 않는다.
//
// 실측(2026-08-07 AAPL/NAS, days=1): 240분봉 6봉 / 120분봉 11봉 / 60분봉 22봉.
// MA20·MA60·MA120·볼린저(20)·RSI14 가 전부 null 이 되는데 패널 범례는 그대로였다.
// 굵은 주기는 한 페이지(500행)에 수백 봉이 들어와 넓혀도 LS 콜이 안 늘므로
// 상한을 주기별로 잡는다. 산식은 코어엔진 `max_minute_days` 와 같아야 한다.
func TestOverseasChartMinuteDayCapScalesWithPeriod(t *testing.T) {
	for _, tc := range []struct {
		period string
		want   int
	}{
		{"1m", 5}, {"3m", 5}, {"5m", 5}, {"10m", 5}, {"15m", 5},
		{"30m", 10}, {"60m", 20}, {"120m", 40}, {"240m", 90},
	} {
		ncnt := overseasChartMinuteNcnt(tc.period)
		if got := overseasChartMinuteDayCap(ncnt); got != tc.want {
			t.Fatalf("%s 상한 = %d, want %d", tc.period, got, tc.want)
		}
		// 상한까지 요청해도 대략 한 페이지 안이다(LS 초당1 예산 보호).
		if rows := overseasChartMinuteRowsPerDay(ncnt) * tc.want; ncnt >= 30 && rows > 500 {
			t.Fatalf("%s 상한 %d거래일 = %d행 — 1페이지를 넘는다", tc.period, tc.want, rows)
		}
	}
	// 240분봉은 상한까지 요청하면 MA120 을 그릴 만큼 봉이 나온다.
	if bars := overseasChartMinuteRowsPerDay(240) * overseasChartMinuteDayCap(240); bars < 300 {
		t.Fatalf("240분봉 상한에서 %d봉 — MA120 미달", bars)
	}
	if got := parseOverseasChartDays("999", true, "240m"); got != 90 {
		t.Fatalf("240분봉 일수 상한 = %d, want 90", got)
	}
}

// days 미지정(0)이면 코어엔진 URL 에 days 를 싣지 않는다 — 0 을 실으면 코어엔진이
// 그것을 값으로 받아 주기별 기본 폭을 못 쓴다.
func TestOverseasChartEngineURLOmitsUnspecifiedDays(t *testing.T) {
	got := buildOverseasChartEngineURL("http://e", "AAPL", "82", "240m", "all", 0, 3000, "")
	if strings.Contains(got, "days=") {
		t.Fatalf("days 미지정인데 URL 에 실렸다: %s", got)
	}
	got = buildOverseasChartEngineURL("http://e", "AAPL", "82", "240m", "all", 90, 3000, "")
	if !strings.Contains(got, "days=90") {
		t.Fatalf("days=90 이 URL 에 없다: %s", got)
	}
}

// 요청 파라미터가 코어엔진까지 그대로 간다. 세션·거래소가 도중에 바뀌면 다른 세션
// 봉이 화면에 섞인다(CLAUDE.md 12).
func TestOverseasChartForwardsNormalizedParamsToTheEngine(t *testing.T) {
	server, seen := engineStub(t, http.StatusOK, overseasChartOKBody)
	callOverseasChart(t, &Deps{RustEngine: server.URL},
		"/api/markets/overseas/candles/aapl?exchange=nyse&period=15M&session=premarket&days=99&limit=50&to=20260807")

	uri := seen.Load().(string)
	for _, want := range []string{
		"/api/ls/overseas/candles/AAPL",
		"exchange=81",
		"period=15m",
		"session=premarket",
		"days=5", // 상한으로 접힌다
		"limit=50",
		"to=20260807",
	} {
		if !strings.Contains(uri, want) {
			t.Fatalf("engine URI %q 에 %q 가 없다", uri, want)
		}
	}
}

func TestN15DeskChartRequiresActualExchangeAndForwardsOptIn(t *testing.T) {
	server, seen := engineStub(t, http.StatusOK, strings.Replace(
		overseasChartOKBody,
		`"candles":`,
		`"desk_chart":{"schema_version":1,"view":"desk_all_sessions_v1","state":"unavailable","reason":"evidence_unavailable","request_generation":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","content_generation":"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb","rows":[],"observed_rows":[],"forming":null},"candles":`,
		1,
	))
	out := callOverseasChart(t, &Deps{RustEngine: server.URL},
		"/api/markets/overseas/candles/AAPL?view=desk_all_sessions_v1&exchange=NAS&period=3m&session=all&days=1&limit=7777&include_today=true")
	uri := seen.Load().(string)
	for _, want := range []string{
		"exchange=NAS", "period=3m", "session=all", "view=desk_all_sessions_v1", "include_today=true",
	} {
		if !strings.Contains(uri, want) {
			t.Fatalf("engine URI %q 에 %q 가 없다", uri, want)
		}
	}
	desk, ok := out["desk_chart"].(map[string]any)
	if !ok || desk["schema_version"] != float64(1) || desk["reason"] != "evidence_unavailable" {
		t.Fatalf("desk_chart additive envelope lost: %#v", out["desk_chart"])
	}

	app := fiber.New()
	RegisterOverseasChart(app.Group("/api/markets/overseas"), &Deps{RustEngine: server.URL})
	for _, target := range []string{
		"/api/markets/overseas/candles/AAPL?view=desk_all_sessions_v1&period=3m&session=all",
		"/api/markets/overseas/candles/AAPL?view=desk_all_sessions_v1&exchange=NAS&period=D&session=all",
		"/api/markets/overseas/candles/AAPL?view=desk_all_sessions_v1&exchange=NAS&period=3m&session=regular",
	} {
		resp, err := app.Test(httptest.NewRequest(http.MethodGet, target, nil), -1)
		if err != nil {
			t.Fatal(err)
		}
		_ = resp.Body.Close()
		if resp.StatusCode != fiber.StatusBadRequest {
			t.Fatalf("invalid desk request %q status=%d", target, resp.StatusCode)
		}
	}
}

func TestN15SupplyWindowDTOForwardsPolicyAndObservedBoundary(t *testing.T) {
	const revision = "n15-e-supply-v1-nflx-20260806-07"
	const desk = `"desk_chart":{"schema_version":1,"generations":{"policy":"` + revision + `"},"supply_windows":[{"id":"nflx-20260806-after","state":"supply_unavailable","reason":"g3203_preserved_sample_after_supply_gap","start_ts":1786053600,"end_ts_exclusive":1786060740,"expected_slots":119,"policy_revision":"` + revision + `"}],"observed_rows":[{"ts":1786060740,"attribution":"unconfirmed"}]},"candles":`
	server, _ := engineStub(t, http.StatusOK, strings.Replace(overseasChartOKBody, `"candles":`, desk, 1))
	out := callOverseasChart(t, &Deps{RustEngine: server.URL},
		"/api/markets/overseas/candles/NFLX?view=desk_all_sessions_v1&exchange=NAS&period=1m&session=all&days=1&include_today=false")
	chart, ok := out["desk_chart"].(map[string]any)
	if !ok {
		t.Fatalf("desk chart DTO absent: %#v", out["desk_chart"])
	}
	windows, ok := chart["supply_windows"].([]any)
	if !ok || len(windows) != 1 {
		t.Fatalf("supply windows lost: %#v", chart["supply_windows"])
	}
	window := windows[0].(map[string]any)
	if window["state"] != "supply_unavailable" || window["expected_slots"] != float64(119) || window["policy_revision"] != revision {
		t.Fatalf("supply policy changed across gateway: %#v", window)
	}
	boundary := chart["observed_rows"].([]any)[0].(map[string]any)
	if boundary["ts"] != float64(1786060740) || boundary["attribution"] != "unconfirmed" {
		t.Fatalf("19:59 observed boundary lost: %#v", boundary)
	}
}

func TestN15DeskChartExpiryWithdrawsOnlyCurrentBinding(t *testing.T) {
	raw := json.RawMessage(`{"schema_version":1,"state":"available","reason":"verified_prefix","request_generation":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","content_generation":"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb","rows":[{"ts":10}],"observed_rows":[{"base_index":0}],"forming":{"row_index":0},"valid_until":20}`)
	expired := overseasDeskChartExpired(raw)
	encoded, err := json.Marshal(expired)
	if err != nil {
		t.Fatal(err)
	}
	var got map[string]any
	if err := json.Unmarshal(encoded, &got); err != nil {
		t.Fatal(err)
	}
	if got["state"] != "stale" || got["reason"] != "authority_expired" || got["forming"] != nil {
		t.Fatalf("current binding was not withdrawn: %#v", got)
	}
	if len(got["rows"].([]any)) != 1 || len(got["observed_rows"].([]any)) != 1 || got["content_generation"] == nil {
		t.Fatalf("historical observations/generation changed: %#v", got)
	}
}

// 현지 벽시계 원문과 세션 라벨이 홉을 건너 살아남는다 — 프론트가 타임존을 다시
// 계산하지 않아도 되게 하는 것이 이 경로의 존재 이유다.
func TestOverseasChartCarriesLocalWallClockAndSessionThroughTheHop(t *testing.T) {
	server, _ := engineStub(t, http.StatusOK, overseasChartOKBody)
	out := callOverseasChart(t, &Deps{RustEngine: server.URL},
		"/api/markets/overseas/candles/AAPL?period=1m")

	if out["timezone"] != "America/New_York" {
		t.Fatalf("timezone 이 유실됐다: %v", out["timezone"])
	}
	if out["source"] != "ls_g3203" || out["tr"] != "g3203" {
		t.Fatalf("source/tr 이 유실됐다: %v / %v", out["source"], out["tr"])
	}
	candles, ok := out["candles"].([]any)
	if !ok || len(candles) != 2 {
		t.Fatalf("봉 2개를 기대했다: %#v", out["candles"])
	}
	first := candles[0].(map[string]any)
	if first["local_date"] != "20260807" || first["local_time"] != "092900" {
		t.Fatalf("현지 벽시계가 유실됐다: %#v", first)
	}
	if first["session"] != "premarket" {
		t.Fatalf("세션 라벨이 유실됐다: %#v", first)
	}
	// 거래일은 야간 세션이 자정에서 쪼개지지 않게 하는 그룹핑 키다 — 홉을 건너
	// 살아남아야 한다.
	if first["trading_date"] != "2026-08-07" {
		t.Fatalf("trading_date 가 유실됐다: %#v", first)
	}
	if first["ts"].(float64) != 1786109340 {
		t.Fatalf("ts 가 변조됐다: %#v", first["ts"])
	}
	// OHLCV 는 축약 키로 나가되 값이 보존돼야 한다.
	if first["o"].(float64) != 311.94 || first["v"].(float64) != 595 {
		t.Fatalf("OHLCV 매핑이 어긋난다: %#v", first)
	}
	if out["session_exact"] != true {
		t.Fatalf("session_exact 가 유실됐다: %v", out["session_exact"])
	}
	// 세션 시간표는 코어엔진 정본이 원문 그대로 통과해야 한다(두 번째 벌 금지).
	windows, ok := out["session_windows"].([]any)
	if !ok || len(windows) != 1 {
		t.Fatalf("session_windows 통과 실패: %#v", out["session_windows"])
	}
	// LS 헤더는 s_time=200000(주간거래 개시) / e_time=180000(애프터 공급 종료)다.
	if out["market_open_local"] != "200000" || out["market_close_local"] != "180000" ||
		out["timediff"] != "-13" {
		t.Fatalf("LS 장운영 헤더가 유실됐다: %#v", out)
	}
}

// 봉 라벨 규약과 구간 끝(= LS 원문 라벨)이 홉을 건너 살아남는다.
//
// 이 두 값이 없으면 프론트가 "이 라벨이 구간 시작이냐 끝이냐"를 다시 추측하게 되고,
// 그 추측이 바로 정규장 종가 크로스를 애프터로 보낸 원인이었다(개장 물량 56,235주가
// 정규장 첫 봉이 아니라 프리마켓 마지막 봉에 들어가 있었다).
func TestOverseasChartCarriesBarLabelingAndIntervalEndThroughTheHop(t *testing.T) {
	server, _ := engineStub(t, http.StatusOK, overseasChartOKBody)
	// days 를 달리 줘서 다른 테스트의 응답 캐시를 타지 않게 한다(캐시 키 구성 요소).
	out := callOverseasChart(t, &Deps{RustEngine: server.URL},
		"/api/markets/overseas/candles/AAPL?period=1m&days=2")

	if out["bar_labeling"] != "interval_start" {
		t.Fatalf("bar_labeling 이 유실됐다: %v", out["bar_labeling"])
	}
	if s, _ := out["bar_labeling_note"].(string); s == "" {
		t.Fatal("bar_labeling_note 가 유실됐다")
	}
	if out["session_exact_basis"] != "grid_alignment(assumed_midnight_anchor)" {
		t.Fatalf("session_exact_basis 가 유실됐다: %v", out["session_exact_basis"])
	}
	candles := out["candles"].([]any)
	open := candles[1].(map[string]any)
	// 정규장 첫 봉은 09:30 시작 / 09:31 끝이고 개장 물량 56,235주를 담는다.
	if open["local_time"] != "093000" || open["local_time_end"] != "093100" {
		t.Fatalf("구간 시작/끝이 유실됐다: %#v", open)
	}
	if open["session"] != "regular" || open["v"].(float64) != 56235 {
		t.Fatalf("개장 물량이 정규장 첫 봉에 있어야 한다: %#v", open)
	}
	if open["ts_end"].(float64)-open["ts"].(float64) != 60 {
		t.Fatalf("구간 폭이 한 주기가 아니다: %#v", open)
	}
}

// 서버가 찍은 "지금" 세션과 주간거래 창 출처가 홉을 건너 살아남는다.
//
// now_session 은 종전에 코어엔진이 보내는데도 게이트웨이에 필드가 없어 통째로
// 버려졌다 — 미장 세션 탭이 표시 전용에서 벗어나려면 화면이 이 값을 알아야 한다.
func TestOverseasChartCarriesNowSessionAndDaytimeWindowSource(t *testing.T) {
	server, _ := engineStub(t, http.StatusOK, overseasChartOKBody)
	out := callOverseasChart(t, &Deps{RustEngine: server.URL},
		"/api/markets/overseas/candles/AAPL?period=1m&days=3")

	now, ok := out["now_session"].(map[string]any)
	if !ok || now["code"] != "regular" || now["trading_date"] != "2026-08-07" {
		t.Fatalf("now_session 이 유실됐다: %#v", out["now_session"])
	}
	src, ok := out["daytime_window_source"].(map[string]any)
	if !ok || src["start_local"] != "200000" || src["basis"] != "ls_g3203_s_time" {
		t.Fatalf("daytime_window_source 가 유실됐다: %#v", out["daytime_window_source"])
	}
	// KIS BAQ 와의 한 시간 차이를 사용자가 화면에서 알 수 있어야 한다(요구 3).
	note, _ := src["note"].(string)
	if !strings.Contains(note, "KST 10:00") || !strings.Contains(note, "BAQ") {
		t.Fatalf("KIS 주문 창 고지가 유실됐다: %q", note)
	}
	// 헤더 시각은 전달하되 공백의 원인은 정책 증거 없이는 단정하지 않는다.
	hours, _ := out["market_hours_note"].(string)
	if !strings.Contains(hours, "18:00") || !strings.Contains(hours, "미확인") {
		t.Fatalf("장 운영 구간 고지가 유실됐다: %q", hours)
	}
}

// 코어엔진이 규약을 말하지 않으면 게이트웨이도 **주장하지 않는다**.
// "interval_start" 로 채워 넣으면 끝 라벨 봉을 시작 라벨이라고 말하는 셈이 된다.
func TestOverseasChartDoesNotInventABarLabelingClaim(t *testing.T) {
	legacy := `{"symbol":"AAPL","period":"1m","source":"ls_g3203","tr":"g3203",
	  "count":0,"total_count":0,"candles":[]}`
	server, _ := engineStub(t, http.StatusOK, legacy)
	out := callOverseasChart(t, &Deps{RustEngine: server.URL},
		"/api/markets/overseas/candles/AAPL?period=1m&days=4")
	if out["bar_labeling"] != "unknown" {
		t.Fatalf("규약 미상인데 %v 라고 주장했다", out["bar_labeling"])
	}
	// 객체 필드는 null 이 아니라 빈 객체로 나가 프론트가 존재 검사를 반복하지 않게 한다.
	if _, ok := out["now_session"].(map[string]any); !ok {
		t.Fatalf("now_session 이 객체가 아니다: %#v", out["now_session"])
	}
	if _, ok := out["daytime_window_source"].(map[string]any); !ok {
		t.Fatalf("daytime_window_source 가 객체가 아니다: %#v", out["daytime_window_source"])
	}
}

// **금지된 실패 모드**: 업스트림 실패가 사유 없는 빈 배열로 나가면 프론트가
// "이 세션엔 봉이 없다"로 읽고 말없이 다른 세션으로 폴백한다
// (market_daily_live.go 가 고친 것과 같은 함정).
func TestOverseasCandlesFailureNeverBecomesASilentEmptyArray(t *testing.T) {
	t.Run("engine 502", func(t *testing.T) {
		server, _ := engineStub(t, http.StatusBadGateway, `{"error":"ls g3203 throttled/errored persistently"}`)
		out := callOverseasChart(t, &Deps{RustEngine: server.URL},
			"/api/markets/overseas/candles/AAPL?period=1m&days=1&limit=10")
		if arr, _ := out["candles"].([]any); len(arr) != 0 {
			t.Fatalf("실패 응답에 봉이 실렸다: %#v", out["candles"])
		}
		msg, _ := out["error"].(string)
		if !strings.Contains(msg, "throttled") {
			t.Fatalf("업스트림 사유가 삼켜졌다: %#v", out["error"])
		}
		if reason, _ := out["empty_reason"].(string); reason == "" {
			t.Fatal("empty_reason 이 비었다 — 빈 배열이 왜 비었는지 말해야 한다")
		}
	})

	t.Run("core-engine 미설정", func(t *testing.T) {
		out := callOverseasChart(t, &Deps{RustEngine: ""},
			"/api/markets/overseas/candles/AAPL?period=1m&days=1&limit=11")
		if msg, _ := out["error"].(string); !strings.Contains(msg, "core-engine") {
			t.Fatalf("설정 누락 사유가 없다: %#v", out["error"])
		}
	})

	t.Run("본문 파싱 실패", func(t *testing.T) {
		server, _ := engineStub(t, http.StatusOK, `not json`)
		out := callOverseasChart(t, &Deps{RustEngine: server.URL},
			"/api/markets/overseas/candles/AAPL?period=1m&days=1&limit=12")
		if msg, _ := out["error"].(string); !strings.Contains(msg, "파싱") {
			t.Fatalf("파싱 실패 사유가 없다: %#v", out["error"])
		}
	})
}

// 코어엔진이 "봉 0개 + 사유"를 주면 그 사유가 그대로 화면까지 간다 — 실패와
// 진짜 데이터 없음을 구분할 수 있어야 한다.
func TestOverseasChartPassesThroughGenuineEmptyReason(t *testing.T) {
	body := `{"symbol":"ZZZZ","exchange":"NAS","exchcd":"82","period":"1m","source":"ls_g3203",
	  "tr":"g3203","timezone":"America/New_York","session":"all","count":0,"total_count":0,
	  "empty_reason":"LS가 이 종목/구간에 자료 없음(IGW40011 또는 0행)으로 응답","candles":[]}`
	server, _ := engineStub(t, http.StatusOK, body)
	out := callOverseasChart(t, &Deps{RustEngine: server.URL},
		"/api/markets/overseas/candles/ZZZZ?period=1m&days=1&limit=13")

	if msg, _ := out["error"].(string); msg != "" {
		t.Fatalf("진짜 데이터 없음인데 실패 사유가 붙었다: %q", msg)
	}
	if reason, _ := out["empty_reason"].(string); !strings.Contains(reason, "IGW40011") {
		t.Fatalf("자료 없음 사유가 유실됐다: %#v", out["empty_reason"])
	}
}

// 같은 질의는 캐시에서 나가고 코어엔진을 다시 때리지 않는다(HTTP 홉 절감, 규칙 7).
func TestOverseasChartCachesRepeatedQueries(t *testing.T) {
	var hits int32
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		atomic.AddInt32(&hits, 1)
		w.Header().Set("Content-Type", "application/json")
		_, _ = w.Write([]byte(overseasChartOKBody))
	}))
	defer server.Close()

	deps := &Deps{RustEngine: server.URL}
	// limit 을 이 테스트 전용 값으로 둬서 다른 테스트의 캐시 엔트리와 겹치지 않게 한다.
	target := "/api/markets/overseas/candles/AAPL?period=1m&days=1&limit=4242"
	callOverseasChart(t, deps, target)
	callOverseasChart(t, deps, target)
	if got := atomic.LoadInt32(&hits); got != 1 {
		t.Fatalf("코어엔진 호출 %d회 — 캐시가 안 먹었다", got)
	}
	// 세션만 바꾸면 캐시 키가 갈라져 다시 조회한다(세션별 결과가 다르므로 정상).
	// 그래도 LS 콜은 코어엔진 캐시가 흡수한다.
	callOverseasChart(t, deps, target+"&session=regular")
	if got := atomic.LoadInt32(&hits); got != 2 {
		t.Fatalf("세션 전환 후 호출 %d회, want 2", got)
	}
}

// 스토어+LS 병합 응답의 **출처가 화면까지 간다**. 사용자가 "이 구간이 어디서
// 왔는지" 알 수 있어야 한다(요구 1) — 구간 단위는 store_coverage, 봉 단위는
// candle.origin, 요약은 provenance.kind 가 말한다.
func TestOverseasChartCarriesStoreProvenanceThroughTheHop(t *testing.T) {
	pinOverseasChartClock(t, etTime(t, "2026-08-07", 9, 35))
	server, _ := engineStub(t, http.StatusOK, overseasChartStoreBody)
	out := callOverseasChart(t, &Deps{RustEngine: server.URL},
		"/api/markets/overseas/candles/AAPL?period=1m&days=1&limit=5001")

	// 원문 source 는 그대로 흐른다 — 코어엔진이 뭐라고 했는지 지우지 않는다.
	if out["source"] != "store+ls_g3203" {
		t.Fatalf("원문 source 가 바뀌었다: %v", out["source"])
	}
	prov, ok := out["provenance"].(map[string]any)
	if !ok {
		t.Fatalf("provenance 가 없다: %#v", out["provenance"])
	}
	if prov["kind"] != "store+ls" || prov["reported"] != true {
		t.Fatalf("provenance 요약이 어긋난다: %#v", prov)
	}
	if prov["source"] != "store+ls_g3203" {
		t.Fatalf("provenance.source 가 유실됐다: %#v", prov)
	}
	if out["store_rows"].(float64) != 1 || out["live_rows"].(float64) != 1 {
		t.Fatalf("행수 고지가 유실됐다: store=%v live=%v", out["store_rows"], out["live_rows"])
	}
	cov, ok := out["store_coverage"].(map[string]any)
	if !ok || cov["from"] != "20240102" || cov["to"] != "20260806" {
		t.Fatalf("store_coverage 가 유실됐다: %#v", out["store_coverage"])
	}
	// 봉 단위 출처 — 화면의 이 봉 한 칸이 스토어인지 방금 LS 인지 되짚을 수 있어야 한다.
	candles := out["candles"].([]any)
	if candles[0].(map[string]any)["origin"] != "store" {
		t.Fatalf("스토어 봉의 origin 이 유실됐다: %#v", candles[0])
	}
	if candles[1].(map[string]any)["origin"] != "ls" {
		t.Fatalf("라이브 봉의 origin 이 유실됐다: %#v", candles[1])
	}
}

// **스토어가 비어 있는 동안에도 기존 동작이 그대로다**(요구 3).
//
// 코어엔진에 아직 스토어 레그가 없으면(= 지금 배포 상태) 응답은 종전과 같은 값을
// 그대로 실어야 하고, 게이트웨이는 **스토어 출처를 지어내지 않는다** — store_rows
// 를 0 으로 채우면 화면이 "스토어가 비었다"로 오독한다. 실제로는 "코어엔진이
// 아직 보고하지 않는다"이며 그 둘은 다른 사실이다.
func TestOverseasChartDoesNotInventStoreProvenanceWhenTheStoreLegIsAbsent(t *testing.T) {
	pinOverseasChartClock(t, etTime(t, "2026-08-07", 9, 35))
	server, _ := engineStub(t, http.StatusOK, overseasChartOKBody)
	out := callOverseasChart(t, &Deps{RustEngine: server.URL},
		"/api/markets/overseas/candles/AAPL?period=1m&days=1&limit=5002")

	if _, present := out["store_rows"]; present {
		t.Fatalf("보고되지 않은 store_rows 를 지어냈다: %#v", out["store_rows"])
	}
	if _, present := out["live_rows"]; present {
		t.Fatalf("보고되지 않은 live_rows 를 지어냈다: %#v", out["live_rows"])
	}
	prov := out["provenance"].(map[string]any)
	if prov["reported"] != false {
		t.Fatalf("보고 안 된 상태를 reported=true 로 말했다: %#v", prov)
	}
	// source 가 "ls_g3203" 이라고 **스스로 말했으므로** 그건 읽어도 된다.
	if prov["kind"] != "ls" {
		t.Fatalf("provenance.kind = %v, want ls", prov["kind"])
	}
	// 객체 필드는 null 이 아니라 빈 객체 — 프론트가 존재 검사를 반복하지 않게 한다.
	if cov, ok := out["store_coverage"].(map[string]any); !ok || len(cov) != 0 {
		t.Fatalf("store_coverage 가 빈 객체가 아니다: %#v", out["store_coverage"])
	}
	// 그리고 종전 계약이 한 글자도 안 바뀌었는지 — 이게 "화면이 안 깨진다"의 내용이다.
	if out["bar_labeling"] != "interval_start" || out["session_exact"] != true ||
		out["market_open_local"] != "200000" || out["timezone"] != "America/New_York" {
		t.Fatalf("스토어 없는 경로의 기존 계약이 흔들렸다: %#v", out)
	}
	candles := out["candles"].([]any)
	if len(candles) != 2 {
		t.Fatalf("봉 수가 바뀌었다: %d", len(candles))
	}
	// origin 은 코어엔진이 안 밝혔으므로 **키 자체가 없어야 한다**(빈 문자열 금지).
	if _, present := candles[0].(map[string]any)["origin"]; present {
		t.Fatalf("밝히지 않은 봉 출처를 채웠다: %#v", candles[0])
	}
}

// 출처 미상 — 코어엔진이 source 로도 행수로도 아무 말을 안 하면 "unknown" 이다.
// 여기서 "ls" 라고 채워 넣으면 스토어에서 온 봉을 LS 라고 말하게 된다.
func TestOverseasChartProvenanceStaysUnknownWithoutEvidence(t *testing.T) {
	pinOverseasChartClock(t, etTime(t, "2026-08-07", 9, 35))
	server, _ := engineStub(t, http.StatusOK,
		`{"symbol":"AAPL","period":"1m","source":"","count":0,"total_count":0,"candles":[]}`)
	out := callOverseasChart(t, &Deps{RustEngine: server.URL},
		"/api/markets/overseas/candles/AAPL?period=1m&days=1&limit=5003")
	prov := out["provenance"].(map[string]any)
	if prov["kind"] != "unknown" || prov["reported"] != false {
		t.Fatalf("근거 없이 출처를 주장했다: %#v", prov)
	}

	// 반대로 두 레그 모두 0행이라고 **보고했으면** 그건 "빈 구간"이라는 사실이다.
	server2, _ := engineStub(t, http.StatusOK,
		`{"symbol":"ZZZZ","period":"1m","source":"store","store_rows":0,"live_rows":0,
		  "empty_reason":"스토어·LS 모두 이 구간에 봉이 없음","count":0,"total_count":0,"candles":[]}`)
	out2 := callOverseasChart(t, &Deps{RustEngine: server2.URL},
		"/api/markets/overseas/candles/ZZZZ?period=1m&days=1&limit=5004")
	prov2 := out2["provenance"].(map[string]any)
	if prov2["kind"] != "empty" || prov2["reported"] != true {
		t.Fatalf("0행 보고를 못 읽었다: %#v", prov2)
	}
	if out2["store_rows"].(float64) != 0 {
		t.Fatalf("보고된 0행이 유실됐다: %#v", out2["store_rows"])
	}
}

// **부분 실패**(과거는 스토어에서 나왔는데 오늘 봉 LS 조회만 실패)가 화면까지 간다.
//
// 이 값을 삼키면 사용자는 "어제까지만 그려진 차트"를 정상으로 읽는다. 전체 실패
// (`error`)와는 다른 사실이고, 봉이 실려 있으므로 빈 배열 방어망에도 안 걸린다.
func TestOverseasChartCarriesPartialLiveFailureAndDoesNotFreezeIt(t *testing.T) {
	// 주말 = 정지 등급(원래라면 6시간). 오늘 봉 실패가 겹치면 5분으로 접혀야 한다.
	pinOverseasChartClock(t, etTime(t, "2026-08-08", 12, 0))
	body := `{"symbol":"AAPL","exchange":"NAS","exchcd":"82","period":"D",
	  "source":"store","tr":"g3204","timezone":"America/New_York","session":"all",
	  "market_open_local":"200000","market_close_local":"180000",
	  "store_rows":2,"live_rows":0,
	  "store_coverage":{"from":"20240102","to":"20260806",
	    "note":"스토어 행의 amount 는 0 이다(6컬럼 CSV 규약)."},
	  "include_today":true,
	  "live_error":"오늘 봉 LS 조회 실패: 예산 초과",
	  "count":2,"total_count":2,
	  "candles":[
	    {"ts":1785974400,"local_date":"20260805","trading_date":"2026-08-05","open":1,"high":2,"low":1,"close":2,"volume":10},
	    {"ts":1786060800,"local_date":"20260806","trading_date":"2026-08-06","open":2,"high":3,"low":2,"close":3,"volume":11}
	  ]}`
	server, _ := engineStub(t, http.StatusOK, body)
	out := callOverseasChart(t, &Deps{RustEngine: server.URL},
		"/api/markets/overseas/candles/AAPL?period=D&days=1200&limit=5050")

	if msg, _ := out["live_error"].(string); !strings.Contains(msg, "예산 초과") {
		t.Fatalf("오늘 봉 실패 사유가 삼켜졌다: %#v", out["live_error"])
	}
	if out["include_today"] != true {
		t.Fatalf("include_today 가 유실됐다: %v", out["include_today"])
	}
	// 전체 실패가 아니므로 error 는 비어 있고 봉은 그대로 실려 있어야 한다.
	if msg, _ := out["error"].(string); msg != "" {
		t.Fatalf("부분 실패가 전체 실패로 승격됐다: %q", msg)
	}
	if len(out["candles"].([]any)) != 2 {
		t.Fatalf("과거 봉까지 버렸다: %#v", out["candles"])
	}
	// 스토어 커버리지의 amount 고지가 살아 있어야 한다 — 6컬럼 CSV 라 거래대금이 0 이다.
	cov := out["store_coverage"].(map[string]any)
	if note, _ := cov["note"].(string); !strings.Contains(note, "amount") {
		t.Fatalf("스토어 amount 고지가 유실됐다: %#v", cov)
	}
	// **오늘 봉이 실패한 응답을 몇 시간 굳히면 안 된다.**
	cache := out["cache"].(map[string]any)
	if cache["ttl_sec"].(float64) != overseasChartEmptyTTLCap.Seconds() {
		t.Fatalf("부분 실패인데 TTL=%v 로 굳혔다 (%v)", cache["ttl_sec"], cache["reason"])
	}
	if prov := out["provenance"].(map[string]any); prov["kind"] != "store" {
		t.Fatalf("출처 요약 = %v, want store(오늘 봉 0행)", prov["kind"])
	}
}

// 코어엔진이 `store_coverage: null` 을 보내도(스토어 미사용) 프론트는 객체를 받는다.
// RawMessage 의 null 은 4바이트라 길이 검사만으로는 안 걸린다.
func TestOverseasChartFoldsNullStoreCoverageToAnEmptyObject(t *testing.T) {
	pinOverseasChartClock(t, etTime(t, "2026-08-07", 9, 35))
	body := `{"symbol":"AAPL","period":"1m","source":"ls_g3203","tr":"g3203",
	  "store_rows":0,"live_rows":2,"store_coverage":null,"include_today":true,
	  "count":0,"total_count":0,"candles":[]}`
	server, _ := engineStub(t, http.StatusOK, body)
	out := callOverseasChart(t, &Deps{RustEngine: server.URL},
		"/api/markets/overseas/candles/AAPL?period=1m&days=1&limit=5060")
	cov, ok := out["store_coverage"].(map[string]any)
	if !ok || len(cov) != 0 {
		t.Fatalf("store_coverage 가 빈 객체가 아니다: %#v", out["store_coverage"])
	}
	// 스토어 0행 + LS 2행 → 전 구간 LS.
	if prov := out["provenance"].(map[string]any); prov["kind"] != "ls" || prov["reported"] != true {
		t.Fatalf("출처 요약이 어긋난다: %#v", prov)
	}
}

// overseasChartDeepStoreBody: **깊은 일봉 스토어**가 붙은 코어엔진 응답 대역.
//
// 실측 `candle-store/us/M/AAPL.csv`(2026-08-09: 188행, 첫 봉 ts 1296432000 =
// 2011-01-31)를 그대로 반영했다. 종전에는 여기서 41봉만 왔다 — 게이트웨이가
// `days=1200` 을 실어 보냈고 코어엔진이 그것을 디스크 읽기 하한으로 썼기 때문이다.
const overseasChartDeepStoreBody = `{
  "symbol":"AAPL","exchange":"NAS","exchcd":"82","keysymbol":"82AAPL",
  "period":"M","source":"store+live","tr":"g3204","gubun":"2",
  "timezone":"America/New_York","session":"all",
  "bar_labeling":"interval_start",
  "store_rows":187,"live_rows":1,
  "store_coverage":{"from":"20110131","to":"20260807","rows":188,"period":"M",
    "used":true,"window_applied":false,"window_from":"",
    "note":"스토어 행의 amount 는 0 이다(6컬럼 CSV 규약)."},
  "truncated":false,"truncated_reason":"",
  "limit":20000,"limit_truncated":false,
  "count":188,"total_count":188,
  "candles":[
    {"ts":1296432000,"local_date":"20110131","local_time":"",
     "trading_date":"2011-01-31","session":"",
     "open":1,"high":2,"low":0.5,"close":1.5,"volume":10,"amount":0,"origin":"store"},
    {"ts":1786060800,"local_date":"20260807","local_time":"",
     "trading_date":"2026-08-07","session":"",
     "open":1,"high":2,"low":0.5,"close":1.5,"volume":10,"amount":0,"origin":"ls"}
  ]}`

// **회귀 고정**: 일봉 계열 요청이 `days` 를 지정하지 않으면 게이트웨이가 폭을
// 지어내지 않는다.
//
// 종전에는 `days=1200` 을 실어 보냈고, 코어엔진이 그 값을 **스토어 읽기 하한**
// 으로도 쓰기 때문에 월봉 스토어 188행(2011-01~)이 41봉(2023-04~)으로 잘렸다
// (1200/30.44 = 39.4개월, 실측 2026-08-09 AAPL M). 데스크는 일봉 계열에서 days 를
// 아예 보내지 않으므로(`desk/live/us.ts loadUsChart`) 이 기본값이 곧 화면 깊이였다.
func TestOverseasChartDailyRequestWithoutDaysDoesNotInventAWindow(t *testing.T) {
	for _, period := range []string{"D", "W", "M", "Y"} {
		server, seen := engineStub(t, http.StatusOK, overseasChartDeepStoreBody)
		callOverseasChart(t, &Deps{RustEngine: server.URL},
			"/api/markets/overseas/candles/AAPL?period="+period)
		uri := seen.Load().(string)
		if strings.Contains(uri, "days=") {
			t.Fatalf("%s: days 미지정인데 게이트웨이가 폭을 지어냈다: %s", period, uri)
		}
		// 기본 limit 도 깊이를 자르지 않는 값이어야 한다.
		if !strings.Contains(uri, "limit=20000") {
			t.Fatalf("%s: 기본 limit 이 깊이를 자른다: %s", period, uri)
		}
	}
	// 요청이 폭을 명시하면 종전 그대로 실어 보낸다(호출자가 옳다고 본다).
	server, seen := engineStub(t, http.StatusOK, overseasChartDeepStoreBody)
	callOverseasChart(t, &Deps{RustEngine: server.URL},
		"/api/markets/overseas/candles/AAPL?period=M&days=1200")
	if uri := seen.Load().(string); !strings.Contains(uri, "days=1200") {
		t.Fatalf("명시한 폭이 유실됐다: %s", uri)
	}
}

// 깊이 고지가 홉을 건너 살아남는다 — "어디까지 팠고 왜 멈췄나"가 화면까지 가야
// 한다(요구 3). 스토어 최고령/최신 봉, 읽은 행수, 절단 사유, limit 절단 여부.
func TestOverseasChartCarriesStoreDepthAndTruncationReasonThroughTheHop(t *testing.T) {
	pinOverseasChartClock(t, etTime(t, "2026-08-07", 9, 35))
	server, _ := engineStub(t, http.StatusOK, overseasChartDeepStoreBody)
	out := callOverseasChart(t, &Deps{RustEngine: server.URL},
		"/api/markets/overseas/candles/AAPL?period=M")

	cov, ok := out["store_coverage"].(map[string]any)
	if !ok {
		t.Fatalf("store_coverage 가 유실됐다: %#v", out["store_coverage"])
	}
	if cov["from"] != "20110131" || cov["to"] != "20260807" {
		t.Fatalf("스토어 최고령/최신 봉이 유실됐다: %#v", cov)
	}
	if cov["rows"].(float64) != 188 {
		t.Fatalf("스토어 행수가 유실됐다: %#v", cov["rows"])
	}
	if cov["used"] != true || cov["window_applied"] != false {
		t.Fatalf("스토어 사용/창 고지가 유실됐다: %#v", cov)
	}
	if out["truncated"] != false || out["truncated_reason"] != "" {
		t.Fatalf("절단 고지가 어긋난다: %v / %v", out["truncated"], out["truncated_reason"])
	}
	if out["limit"].(float64) != 20000 || out["limit_truncated"] != false {
		t.Fatalf("limit 고지가 유실됐다: %v / %v", out["limit"], out["limit_truncated"])
	}
	// 스토어 전량이 화면까지 온다 — 41봉이 아니라 188봉이다.
	if out["total_count"].(float64) != 188 {
		t.Fatalf("total_count = %v, want 188", out["total_count"])
	}
}

// 스토어 미스 + 읽기 페이지 상한에 걸린 응답은 **왜 끊겼는지**를 말한다.
// 그리고 스토어를 안 썼어도 갖고 있는 구간(적재 깊이)은 그대로 밝힌다.
func TestOverseasChartSurfacesTheReadCapReasonAndShallowStoreDepth(t *testing.T) {
	pinOverseasChartClock(t, etTime(t, "2026-08-07", 9, 35))
	body := `{"symbol":"NEWCO","period":"D","source":"ls_g3204","tr":"g3204",
	  "store_rows":0,"live_rows":1500,
	  "store_coverage":{"from":"20260601","to":"20260610","rows":0,"period":"D",
	    "used":false,"window_applied":false,"window_from":""},
	  "truncated":true,
	  "truncated_reason":"읽기 페이지 상한 3p(최대 1500행)에 걸렸다 — LS 에 더 남아 있을 수 있다.",
	  "limit":20000,"limit_truncated":false,
	  "count":1,"total_count":1500,
	  "candles":[{"ts":1786104000,"local_date":"20260807","trading_date":"2026-08-07",
	    "open":1,"high":1,"low":1,"close":1,"volume":1,"amount":0}]}`
	server, _ := engineStub(t, http.StatusOK, body)
	out := callOverseasChart(t, &Deps{RustEngine: server.URL},
		"/api/markets/overseas/candles/NEWCO?period=D")

	if out["truncated"] != true {
		t.Fatalf("절단 사실이 유실됐다: %v", out["truncated"])
	}
	reason, _ := out["truncated_reason"].(string)
	if !strings.Contains(reason, "읽기 페이지 상한") {
		t.Fatalf("절단 사유가 유실됐다: %q", reason)
	}
	cov := out["store_coverage"].(map[string]any)
	if cov["used"] != false || cov["from"] != "20260601" {
		t.Fatalf("안 쓴 스토어의 적재 깊이가 유실됐다: %#v", cov)
	}
}

// 구버전 코어엔진(깊이 고지 없음)에 대고 **주장하지 않는다**.
// `limit_truncated:false` 를 지어내면 "가진 것 전부"라는 거짓 보증이 된다.
func TestOverseasChartDoesNotInventLimitClaimsForAnOlderEngine(t *testing.T) {
	pinOverseasChartClock(t, etTime(t, "2026-08-07", 9, 35))
	server, _ := engineStub(t, http.StatusOK, overseasChartOKBody)
	out := callOverseasChart(t, &Deps{RustEngine: server.URL},
		"/api/markets/overseas/candles/AAPL?period=1m&days=1")
	if _, ok := out["limit"]; ok {
		t.Fatalf("구버전 코어엔진인데 limit 을 지어냈다: %v", out["limit"])
	}
	if _, ok := out["limit_truncated"]; ok {
		t.Fatalf("구버전 코어엔진인데 limit_truncated 를 지어냈다: %v", out["limit_truncated"])
	}
	// 절단 사유는 문자열이라 빈 값이 "안 잘렸다"와 같은 뜻이다 — 항상 실어도 안전하다.
	if out["truncated_reason"] != "" {
		t.Fatalf("없는 절단 사유가 생겼다: %v", out["truncated_reason"])
	}
}

// 캐시 등급이 응답에 실린다 — 배포 후 **응답만 보고** TTL 개편이 먹는지 확인할 수
// 있어야 한다(요구 2의 수치를 현장에서 대조하는 수단).
func TestOverseasChartSurfacesTheCacheTierAndHit(t *testing.T) {
	t.Run("라이브 분봉", func(t *testing.T) {
		pinOverseasChartClock(t, etTime(t, "2026-08-04", 10, 0)) // 화요일 정규장
		server, _ := engineStub(t, http.StatusOK, overseasChartOKBody)
		out := callOverseasChart(t, &Deps{RustEngine: server.URL},
			"/api/markets/overseas/candles/AAPL?period=1m&days=1&limit=5010")
		cache := out["cache"].(map[string]any)
		if cache["tier"] != "live" || cache["ttl_sec"].(float64) != 20 {
			t.Fatalf("라이브 등급이 어긋난다: %#v", cache)
		}
		if cache["hit"] != false || cache["age_sec"].(float64) != 0 {
			t.Fatalf("첫 응답인데 캐시 히트로 표기됐다: %#v", cache)
		}
		// 프론트가 자기 TTL·폴 하한을 여기서 읽는다 — 종전 3중 캐시가 폴 주기보다
		// 짧아 전부 헛돌던 문제의 해소 지점이다.
		if cache["client_ttl_sec"].(float64) != 20 {
			t.Fatalf("client_ttl_sec 이 없다: %#v", cache)
		}
		if s, _ := cache["reason"].(string); s == "" {
			t.Fatal("등급 근거가 비었다")
		}
	})

	t.Run("공급 정지 구간은 다음 개시까지 굳는다", func(t *testing.T) {
		// 화요일 18:30 ET — 세션은 애프터지만 LS 공급은 18:00 에 끝났다.
		pinOverseasChartClock(t, etTime(t, "2026-08-04", 18, 30))
		server, _ := engineStub(t, http.StatusOK, overseasChartOKBody)
		out := callOverseasChart(t, &Deps{RustEngine: server.URL},
			"/api/markets/overseas/candles/AAPL?period=1m&days=1&limit=5011")
		cache := out["cache"].(map[string]any)
		if cache["tier"] != "closed" {
			t.Fatalf("tier = %v, want closed (%v)", cache["tier"], cache["reason"])
		}
		if cache["ttl_sec"].(float64) != 80*60 {
			t.Fatalf("ttl_sec = %v, want 4800(=80분, 20:00 ET 를 안 넘긴다)", cache["ttl_sec"])
		}
	})
}

// 캐시 히트는 `hit:true` + 실제 경과 초로 표기되고, **캐시 원본은 오염되지
// 않는다** — cloneMarketPayload 는 얕은 복사라 nested map 을 제자리에서 고치면
// 다음 요청이 남의 age 를 본다.
//
// 참고: 게이트웨이 캐시 만료 자체는 공용 `market_cache.go` 가 실시각으로 판정하므로
// `overseasChartNow` 로는 못 앞당긴다. 여기서 고정 시계가 좌우하는 것은 **등급
// 판정과 나이 표기**뿐이고, 만료 동작은 아래 stale 테스트가 따로 덮는다.
func TestOverseasChartCacheHitReportsAgeWithoutMutatingTheStoredPayload(t *testing.T) {
	base := etTime(t, "2026-08-04", 10, 0)
	pinOverseasChartClock(t, base)

	var hits int32
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		atomic.AddInt32(&hits, 1)
		w.Header().Set("Content-Type", "application/json")
		_, _ = w.Write([]byte(overseasChartOKBody))
	}))
	defer server.Close()

	deps := &Deps{RustEngine: server.URL}
	target := "/api/markets/overseas/candles/AAPL?period=1m&days=1&limit=5020"
	first := callOverseasChart(t, deps, target)
	if first["cache"].(map[string]any)["hit"] != false {
		t.Fatalf("첫 응답이 히트로 표기됐다: %#v", first["cache"])
	}

	overseasChartNow = func() time.Time { return base.Add(12 * time.Second) }
	second := callOverseasChart(t, deps, target)
	if atomic.LoadInt32(&hits) != 1 {
		t.Fatalf("코어엔진 호출 %d회 — 20초 TTL 안에서 캐시가 안 먹었다", hits)
	}
	cache2 := second["cache"].(map[string]any)
	if cache2["hit"] != true || cache2["age_sec"].(float64) != 12 {
		t.Fatalf("캐시 나이 표기가 어긋난다: %#v", cache2)
	}
	// 등급 블록의 나머지는 저장 시점 값 그대로여야 한다(히트가 등급을 바꾸지 않는다).
	if cache2["tier"] != "live" || cache2["ttl_sec"].(float64) != 20 {
		t.Fatalf("히트가 등급을 바꿨다: %#v", cache2)
	}

	// 세 번째: 원본이 오염됐다면 age 가 12 에서 안 움직인다.
	overseasChartNow = func() time.Time { return base.Add(18 * time.Second) }
	third := callOverseasChart(t, deps, target)
	if age := third["cache"].(map[string]any)["age_sec"].(float64); age != 18 {
		t.Fatalf("age_sec = %v, want 18 — 캐시 원본이 오염됐다", age)
	}
}

// 실패 응답도 출처·등급 블록을 갖는다. 없으면 프론트가 "출처 미상"과 "출처 필드
// 자체가 없음"을 구분하지 못하고, 실패를 캐시로 굳혀서도 안 된다.
func TestOverseasChartFailureCarriesProvenanceAndIsNotCached(t *testing.T) {
	pinOverseasChartClock(t, etTime(t, "2026-08-04", 10, 0))
	var hits int32
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		atomic.AddInt32(&hits, 1)
		w.Header().Set("Content-Type", "application/json")
		w.WriteHeader(http.StatusBadGateway)
		_, _ = w.Write([]byte(`{"error":"ls g3203 throttled"}`))
	}))
	defer server.Close()

	deps := &Deps{RustEngine: server.URL}
	target := "/api/markets/overseas/candles/AAPL?period=1m&days=1&limit=5030"
	out := callOverseasChart(t, deps, target)
	prov, ok := out["provenance"].(map[string]any)
	if !ok || prov["kind"] != "unknown" || prov["reported"] != false {
		t.Fatalf("실패 응답에 출처 블록이 없다: %#v", out["provenance"])
	}
	cache, ok := out["cache"].(map[string]any)
	if !ok || cache["tier"] != "error" {
		t.Fatalf("실패 등급이 없다: %#v", out["cache"])
	}
	// TTL 0 = "이건 캐시가 아니다". 프론트도 이 값을 보고 다음 폴에서 바로 재시도한다.
	if cache["ttl_sec"].(float64) != 0 || cache["client_ttl_sec"].(float64) != 0 {
		t.Fatalf("실패 응답이 캐시 가능하다고 말했다: %#v", cache)
	}
	// 실패는 굳히지 않는다 — 다음 폴이 즉시 재시도해야 한다.
	callOverseasChart(t, deps, target)
	if atomic.LoadInt32(&hits) != 2 {
		t.Fatalf("실패를 캐시했다 — 코어엔진 호출 %d회, want 2", hits)
	}
}

// 업스트림이 막히면 stale 사본이 나가고, 그 사본도 캐시 나이를 정직하게 말한다.
// 정지/확정 등급의 긴 유예(48시간·7일)가 실제로 이 경로를 살린다.
//
// 합성 취득시각의 절대기한으로 저장한 뒤 같은 시계를 전진시킨다. 공용 duration
// store의 별도 벽시계로 엔트리를 심으면 N17 전용 reader의 시각축과 어긋난다.
func TestOverseasChartStaleFallbackKeepsProvenanceAndSaysItIsStale(t *testing.T) {
	base := etTime(t, "2026-08-04", 10, 0)
	pinOverseasChartClock(t, base)

	var res overseasChartEngineResponse
	if err := json.Unmarshal([]byte(overseasChartStoreBody), &res); err != nil {
		t.Fatalf("대역 본문 파싱: %v", err)
	}
	cached := renderOverseasChartPayload(&res)
	cached["cache"] = overseasChartCacheBlock(overseasChartCachePlan{
		Tier: "live", TTL: 20 * time.Second, Stale: overseasChartLiveMinuteStale,
		Reason: "테스트 고정 등급",
	}, base)
	// 캐시 키는 핸들러가 만드는 것과 같은 구성이어야 한다. 요청이 `exchange` 를
	// 안 실었으므로 축 토큰은 82 가 아니라 `auto` 다 — 미지정을 나스닥으로 접지
	// 않는 것이 이번 수정의 요지이고, 그 결정이 캐시 키에도 드러나야 한다.
	key := marketCacheKey("ls-overseas-chart", overseasChartPayloadVersion,
		overseasChartExchangeAuto, "AAPL", "1m", "all", "1", "5040", "", "", "true")
	if !storeOverseasChartCacheUntil(key, "ls-overseas-chart", cached, base.Add(20*time.Second), base.Add(overseasChartLiveMinuteStale)) {
		t.Fatal("synthetic absolute entry rejected before expiry")
	}

	server, _ := engineStub(t, http.StatusBadGateway, `{"error":"코어엔진 재기동 중"}`)
	deps := &Deps{RustEngine: server.URL}
	target := "/api/markets/overseas/candles/AAPL?period=1m&days=1&limit=5040"

	// TTL 은 지났지만 stale 창(15분) 안이다.
	overseasChartNow = func() time.Time { return base.Add(3 * time.Minute) }
	out := callOverseasChart(t, deps, target)
	if out["stale"] != true {
		t.Fatalf("stale 표기가 없다: %#v", out["stale"])
	}
	if msg, _ := out["error"].(string); !strings.Contains(msg, "재기동") {
		t.Fatalf("실패 사유가 삼켜졌다: %#v", out["error"])
	}
	// 봉과 출처는 살아 있어야 한다 — 여기서 빈 배열이 나가면 화면이 세션 폴백을 탄다.
	if len(out["candles"].([]any)) != 2 {
		t.Fatalf("stale 사본에 봉이 없다: %#v", out["candles"])
	}
	if out["provenance"].(map[string]any)["kind"] != "store+ls" {
		t.Fatalf("stale 사본의 출처가 유실됐다: %#v", out["provenance"])
	}
	cache := out["cache"].(map[string]any)
	if cache["hit"] != true || cache["age_sec"].(float64) != 180 {
		t.Fatalf("stale 사본이 나이를 숨겼다: %#v", cache)
	}
}

// 빈/과길이 심볼은 400 — 코어엔진과 LS 예산을 낭비하지 않는다.
func TestOverseasChartRejectsBadSymbols(t *testing.T) {
	app := fiber.New()
	RegisterOverseasChart(app.Group("/api/markets/overseas"), &Deps{RustEngine: "http://unused"})
	req := httptest.NewRequest(http.MethodGet,
		"/api/markets/overseas/candles/"+strings.Repeat("A", 17), nil)
	resp, err := app.Test(req, -1)
	if err != nil {
		t.Fatalf("app.Test: %v", err)
	}
	defer resp.Body.Close()
	if resp.StatusCode != fiber.StatusBadRequest {
		t.Fatalf("status = %d, want 400", resp.StatusCode)
	}
}
