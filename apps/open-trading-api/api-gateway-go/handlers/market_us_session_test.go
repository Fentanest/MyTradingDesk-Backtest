package handlers

import (
	"encoding/json"
	"fmt"
	"net/http/httptest"
	"os"
	"path/filepath"
	"testing"
	"time"

	"github.com/gofiber/fiber/v2"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/marketdata"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/ussession"
)

// 전부 **고정 시각 주입**이다. time.Now() 에 의존하는 테스트는 계절이 바뀌면
// 조용히 다른 경로를 타서 회귀를 놓친다(이 파일이 고치는 버그가 정확히 그거였다).
func atET(y int, m time.Month, d, h, min int) time.Time {
	return time.Date(y, m, d, h, min, 0, 0, ussession.Location())
}

func atKST(y int, m time.Month, d, h, min int) time.Time {
	return time.Date(y, m, d, h, min, 0, 0, time.FixedZone("KST", 9*3600))
}

// ★ 종전 구현의 확정 버그: weekday 는 ET, minutes 는 KST 로 기준이 섞여 있어서
// 한국 월요일 주간거래(= ET 일요일 저녁)가 weekday==Sunday 에 걸려 통째로
// 누락됐다. 30초마다 도는 레코더가 매주 월요일 오전을 통째로 빠뜨렸다는 뜻이다.
func TestOverseasTrendSessionCoversKoreanMondayDaytime(t *testing.T) {
	cases := []struct {
		why  string
		now  time.Time
		code ussession.Code
		date string
	}{
		{"한국 월요일 09:00 KST (= ET 일요일 20:00) 주간거래 개시", atKST(2026, 8, 10, 9, 0), ussession.Daytime, "2026-08-10"},
		{"한국 월요일 10:00 KST (= ET 일요일 21:00)", atKST(2026, 8, 10, 10, 0), ussession.Daytime, "2026-08-10"},
		{"한국 월요일 13:00 KST (= ET 월요일 00:00) — 자정을 넘겨도 같은 거래일", atKST(2026, 8, 10, 13, 0), ussession.Daytime, "2026-08-10"},
		{"한국 월요일 17:00 KST (= ET 월요일 04:00) 프리마켓", atKST(2026, 8, 10, 17, 0), ussession.Premarket, "2026-08-10"},
	}
	for _, tc := range cases {
		t.Run(tc.why, func(t *testing.T) {
			got := overseasTrendSession(tc.now)
			if got.Code != tc.code {
				t.Fatalf("code = %q, want %q (ET %s %s)", got.Code, tc.code, got.ETDate, got.ETTime)
			}
			if !got.Open {
				t.Fatal("열려 있어야 한다")
			}
			if got.TradingDate != tc.date {
				t.Fatalf("trading_date = %q, want %q", got.TradingDate, tc.date)
			}
		})
	}
}

func TestUSMinuteCandlesMergesLocalStoreWithoutBrokerCallAndKeepsSessionPure(t *testing.T) {
	root := t.TempDir()
	dir := filepath.Join(root, "candle-store", "us", "1m")
	if err := os.MkdirAll(dir, 0o755); err != nil {
		t.Fatal(err)
	}
	et := ussession.Location()
	row := func(hour, minute int, open, close, volume float64) string {
		ts := time.Date(2026, 8, 7, hour, minute, 0, 0, et).Unix()
		return fmt.Sprintf("%d,%g,%g,%g,%g,%g\n", ts, open, open+1, open-1, close, volume)
	}
	// 09:29 프리마켓 봉은 regular 요청에서 제외돼야 한다. 09:30~09:32는
	// 3분봉 하나로 합쳐지고, Redis가 없어도 로컬 스토어만으로 응답해야 한다.
	raw := row(9, 29, 9, 9.5, 10) +
		row(9, 30, 10, 10.5, 20) +
		row(9, 31, 11, 11.5, 30) +
		row(9, 32, 12, 12.5, 40)
	if err := os.WriteFile(filepath.Join(dir, "AAPL.csv"), []byte(raw), 0o644); err != nil {
		t.Fatal(err)
	}

	app := fiber.New()
	deps := &Deps{DataRoot: root} // MarketData=nil: 외부/Redis 호출 경로 자체가 없다.
	app.Get("/minute/:code", marketMinuteCandles(deps))
	resp, err := app.Test(httptest.NewRequest(
		"GET", "/minute/AAPL?market=us&period=3m&session=regular&limit=100", nil,
	))
	if err != nil {
		t.Fatal(err)
	}
	defer resp.Body.Close()
	if resp.StatusCode != 200 {
		t.Fatalf("status=%d", resp.StatusCode)
	}
	var got struct {
		Source         string            `json:"source"`
		StoreAvailable bool              `json:"store_available"`
		StoreRows      int               `json:"store_rows"`
		FeedOverlay    bool              `json:"feed_overlay"`
		Candles        []minuteOutCandle `json:"candles"`
	}
	if err := json.NewDecoder(resp.Body).Decode(&got); err != nil {
		t.Fatal(err)
	}
	if got.Source != "store" || !got.StoreAvailable || got.StoreRows != 1 || got.FeedOverlay {
		t.Fatalf("provenance=%+v", got)
	}
	if len(got.Candles) != 1 {
		t.Fatalf("candles=%+v", got.Candles)
	}
	c := got.Candles[0]
	if c.O != 10 || c.H != 13 || c.L != 9 || c.C != 12.5 || c.V != 90 {
		t.Fatalf("3m=%+v", c)
	}
	if state := ussession.At(time.Unix(c.Ts, 0)); state.Code != ussession.Regular {
		t.Fatalf("세션 오염: %+v", state)
	}
}

func TestUSMinuteTradingDayTailUsesETTradingDateAcrossDaytimeMidnight(t *testing.T) {
	et := ussession.Location()
	bar := func(y int, m time.Month, d, h int) minuteOutCandle {
		return minuteOutCandle{Ts: time.Date(y, m, d, h, 0, 0, 0, et).Unix()}
	}
	bars := []minuteOutCandle{
		bar(2026, time.August, 5, 19), // 08-05 거래일
		bar(2026, time.August, 5, 20), // 08-06 주간거래 시작
		bar(2026, time.August, 6, 1),  // 같은 08-06 거래일
	}
	got := usMinuteTradingDayTail(bars, "1")
	if len(got) != 2 || got[0].Ts != bars[1].Ts {
		t.Fatalf("최근 ET 거래일 1개 = %+v", got)
	}
}

// 반대쪽: 금요일 밤 이후는 진짜로 닫혀 있어야 한다. "일요일이면 무조건 닫기" 를
// "거래일이 주말이면 닫기" 로 바꾼 것이지, 주말을 연 것이 아니다.
func TestOverseasTrendSessionClosedOverWeekend(t *testing.T) {
	closed := []struct {
		why string
		now time.Time
	}{
		{"ET 금요일 20:00 — 거래일이 토요일", atET(2026, 8, 7, 20, 0)},
		{"ET 토요일 02:00", atET(2026, 8, 8, 2, 0)},
		{"ET 토요일 10:00", atET(2026, 8, 8, 10, 0)},
		{"ET 일요일 19:59 — 야간 개시 1분 전", atET(2026, 8, 9, 19, 59)},
	}
	for _, tc := range closed {
		t.Run(tc.why, func(t *testing.T) {
			if got := overseasTrendSession(tc.now); got.Open {
				t.Fatalf("열렸다: %+v", got)
			}
		})
	}
}

// ★ 두 번째 확정 버그: DST 분기가 regularStart 에만 빠져 있어서 겨울(EST)에는
// 정규장이 ET 08:30 에 열린 것으로 판정됐다. ET 기준이면 계절과 무관해야 한다.
func TestOverseasTrendSessionIsSeasonStable(t *testing.T) {
	cases := []struct {
		why  string
		now  time.Time
		code ussession.Code
	}{
		{"EST(겨울) ET 08:30 — 종전엔 정규장이라 했다", atET(2026, 3, 6, 8, 30), ussession.Premarket},
		{"EST(겨울) ET 09:30", atET(2026, 3, 6, 9, 30), ussession.Regular},
		{"EDT(여름) ET 08:30", atET(2026, 8, 7, 8, 30), ussession.Premarket},
		{"EDT(여름) ET 09:30", atET(2026, 8, 7, 9, 30), ussession.Regular},
		{"DST 전환 다음날(EDT) ET 09:30", atET(2026, 3, 9, 9, 30), ussession.Regular},
		{"DST 종료 다음날(EST) ET 09:30", atET(2026, 11, 2, 9, 30), ussession.Regular},
	}
	for _, tc := range cases {
		t.Run(tc.why, func(t *testing.T) {
			if got := overseasTrendSession(tc.now); got.Code != tc.code {
				t.Fatalf("code = %q, want %q", got.Code, tc.code)
			}
		})
	}
}

// 세션 경계 각 1분 전후.
func TestOverseasTrendSessionBoundaries(t *testing.T) {
	cases := []struct {
		hour   int
		minute int
		code   ussession.Code
	}{
		{3, 59, ussession.Daytime}, {4, 0, ussession.Premarket},
		{9, 29, ussession.Premarket}, {9, 30, ussession.Regular},
		{15, 59, ussession.Regular}, {16, 0, ussession.After},
		{19, 59, ussession.After}, {20, 0, ussession.Daytime},
	}
	for _, tc := range cases {
		// 2026-08-06 은 목요일 — 20:00 야간이 금요일 거래일로 이어져 열려 있다.
		now := atET(2026, 8, 6, tc.hour, tc.minute)
		if got := overseasTrendSession(now); got.Code != tc.code {
			t.Fatalf("ET %02d:%02d = %q, want %q", tc.hour, tc.minute, got.Code, tc.code)
		}
	}
}

// 주간거래 창은 KIS 조회 거래소(BAQ/BAY/BAA) 선택에만 쓰인다.
func TestIsOverseasDaytimeWindow(t *testing.T) {
	if !isOverseasDaytimeWindow(atET(2026, 8, 10, 23, 0)) {
		t.Fatal("ET 월요일 23:00 이 주간거래가 아니라고 나왔다")
	}
	if !isOverseasDaytimeWindow(atET(2026, 8, 11, 3, 59)) {
		t.Fatal("ET 화요일 03:59 이 주간거래가 아니라고 나왔다")
	}
	if isOverseasDaytimeWindow(atET(2026, 8, 11, 4, 0)) {
		t.Fatal("ET 04:00 프리마켓이 주간거래로 나왔다")
	}
	if isOverseasDaytimeWindow(atET(2026, 8, 7, 20, 30)) {
		t.Fatal("금요일 밤(거래일 토요일)이 주간거래로 나왔다")
	}
	if overseasDaytimeExchange("NYS") != "BAY" || overseasDaytimeExchange("AMS") != "BAA" ||
		overseasDaytimeExchange("NAS") != "BAQ" {
		t.Fatal("주간거래 거래소 매핑이 바뀌었다")
	}
}

// 세션 없이 부르면 **종전 동작**이어야 한다 — 구 데스크(OverseasStocksPage)가
// session 파라미터 없이 부른다.
func TestNormalizeTrendSessionOverseasBackCompat(t *testing.T) {
	for _, token := range []string{"", "   ", "integrated", "nxt", "정규장"} {
		if got := normalizeTrendSession("overseas", token); got != "" {
			t.Fatalf("normalizeTrendSession(overseas, %q) = %q, want \"\"", token, got)
		}
	}
	// 신규: 데스크 탭 id 든 버스 코드든 살아난다(종전에는 전부 "" 로 죽었다).
	cases := map[string]string{
		"pre": "premarket", "premarket": "premarket",
		"regular": "regular", "after": "after",
		"daytime": "daytime", "DAY": "daytime",
	}
	for token, want := range cases {
		if got := normalizeTrendSession("overseas", token); got != want {
			t.Fatalf("normalizeTrendSession(overseas, %q) = %q, want %q", token, got, want)
		}
	}
	// 국장은 한 글자도 바뀌지 않는다.
	if normalizeTrendSession("domestic", "") != "integrated" ||
		normalizeTrendSession("domestic", "regular") != "regular" ||
		normalizeTrendSession("domestic", "nxt") != "nxt" ||
		normalizeTrendSession("domestic", "pre") != "integrated" {
		t.Fatal("국장 세션 정규화가 바뀌었다")
	}
}

// 날짜 키: 레거시(세션 없음)는 ET 달력일, 세션별은 거래일.
func TestOverseasTrendDate(t *testing.T) {
	// ET 월요일 23:30 — 달력일은 8/10, 거래일은 8/11.
	now := atET(2026, 8, 10, 23, 30)
	if got := overseasTrendDate(now, ""); got != "2026-08-10" {
		t.Fatalf("레거시 날짜 = %q, want 2026-08-10 (종전 동작이 바뀌었다)", got)
	}
	if got := overseasTrendDate(now, "daytime"); got != "2026-08-11" {
		t.Fatalf("세션 날짜 = %q, want 2026-08-11", got)
	}
	// 자정을 넘긴 같은 세션은 같은 파일이어야 한다 — 곡선이 두 조각 나지 않게.
	if overseasTrendDate(atET(2026, 8, 11, 0, 30), "daytime") != overseasTrendDate(now, "daytime") {
		t.Fatal("자정을 넘기며 주간거래 계열이 두 날짜로 갈라졌다")
	}
}

/* ── 계열 파일 경로 ─────────────────────────────────────────────────── */

// 미장 경로는 종전에 session 을 통째로 무시했다. 세션별 기록을 시작하면서 그대로
// 뒀다면 레거시 계열과 세션 계열이 **같은 파일**을 서로 덮어썼을 것이다.
func TestOverseasSeriesPathSeparatesSessionsWithoutMovingLegacy(t *testing.T) {
	r := &MarketTrendRecorder{
		root:   t.TempDir(),
		config: map[string]marketTrendWatchlistConfig{},
		cache:  map[string]marketTrendSeriesFile{},
	}
	legacy := r.seriesPath("u", "prod", "overseas", "", "NAS", "AAPL", "2026-08-10")
	session := r.seriesPath("u", "prod", "overseas", "regular", "NAS", "AAPL", "2026-08-10")

	if legacy == session {
		t.Fatal("레거시 계열과 세션 계열이 같은 파일을 가리킨다(덮어쓴다)")
	}
	// 레거시 경로는 종전과 한 바이트도 달라지면 안 된다 — 구 데스크가 이걸 읽는다.
	wantLegacy := filepath.Join(r.root, "series", "u", "prod", "overseas", "NAS", "AAPL", "2026-08-10.json")
	if legacy != wantLegacy {
		t.Fatalf("레거시 경로가 움직였다:\n got %s\nwant %s", legacy, wantLegacy)
	}
	wantSession := filepath.Join(r.root, "series", "u", "prod", "overseas", "NAS", "AAPL", "sessions", "regular", "2026-08-10.json")
	if session != wantSession {
		t.Fatalf("세션 경로:\n got %s\nwant %s", session, wantSession)
	}
	// 서로 다른 세션끼리도 갈라져야 한다.
	if r.seriesPath("u", "prod", "overseas", "daytime", "NAS", "AAPL", "2026-08-10") == session {
		t.Fatal("daytime 과 regular 이 같은 파일이다")
	}

	// 실제로 둘 다 쓰고 읽어서 서로를 지우지 않는지 본다.
	write := func(sess, date string, price float64) {
		t.Helper()
		if err := r.storeSeriesFile("u", "prod", marketTrendSeriesFile{
			Market: "overseas", Session: sess, Symbol: "AAPL", Exchange: "NAS", Date: date,
			Points: []MarketTrendPoint{{Timestamp: 1, Price: price}},
		}); err != nil {
			t.Fatal(err)
		}
	}
	write("", "2026-08-10", 100)
	write("regular", "2026-08-10", 200)
	r.cache = map[string]marketTrendSeriesFile{} // 디스크에서 다시 읽게 한다

	got, ok := r.loadSeriesFile("u", "prod", "overseas", "", "NAS", "AAPL", "2026-08-10")
	if !ok || got.Points[0].Price != 100 {
		t.Fatalf("레거시 계열이 세션 계열에 덮였다: %+v", got)
	}
	got, ok = r.loadSeriesFile("u", "prod", "overseas", "regular", "NAS", "AAPL", "2026-08-10")
	if !ok || got.Points[0].Price != 200 {
		t.Fatalf("세션 계열 = %+v", got)
	}

	// availableDates 는 디렉터리를 건너뛴다 — 레거시 목록에 "sessions" 가 섞이면
	// 히스토리 드롭다운에 가짜 날짜가 뜬다.
	dates, err := r.availableDates("u", "prod", "overseas", "", "NAS", "AAPL")
	if err != nil {
		t.Fatal(err)
	}
	if len(dates) != 1 || dates[0] != "2026-08-10" {
		t.Fatalf("레거시 날짜 목록 = %v", dates)
	}
	dates, err = r.availableDates("u", "prod", "overseas", "regular", "NAS", "AAPL")
	if err != nil {
		t.Fatal(err)
	}
	if len(dates) != 1 || dates[0] != "2026-08-10" {
		t.Fatalf("세션 날짜 목록 = %v", dates)
	}
}

/* ── 분봉 세션 필터 ─────────────────────────────────────────────────── */

func TestFilterFeedBarsBySession(t *testing.T) {
	bars := []marketdata.MinuteBar{
		{Ts: 100, Cls: 1, Session: "premarket"},
		{Ts: 160, Cls: 2, Session: "regular"},
		{Ts: 220, Cls: 3, Session: "regular"},
		{Ts: 280, Cls: 4, Session: "after"},
		{Ts: 340, Cls: 5}, // 세션 라벨 이전에 적재된 봉
	}
	// 세션 미지정이면 전량 그대로(종전 동작).
	all, unlabeled := filterFeedBarsBySession(bars, "")
	if len(all) != len(bars) || unlabeled != 0 {
		t.Fatalf("미지정 = %d봉/%d미상", len(all), unlabeled)
	}
	// 요청 세션만 남고, 라벨 없는 봉은 **추측하지 않고 버린다**.
	got, unlabeled := filterFeedBarsBySession(bars, "regular")
	if len(got) != 2 || got[0].Ts != 160 || got[1].Ts != 220 {
		t.Fatalf("regular 필터 결과 = %+v", got)
	}
	if unlabeled != 1 {
		t.Fatalf("미상 봉 수 = %d, want 1", unlabeled)
	}
	// 다른 세션 봉이 하나라도 섞이면 규칙 12 위반이다.
	for _, b := range got {
		if b.Session != "regular" {
			t.Fatalf("다른 세션 봉이 섞였다: %+v", b)
		}
	}
	empty, unlabeled := filterFeedBarsBySession(bars, "daytime")
	if len(empty) != 0 || unlabeled != 1 {
		t.Fatalf("daytime = %d봉/%d미상 (없으면 빈 상태여야 한다)", len(empty), unlabeled)
	}
}

func TestUSMinuteCandlesRouting(t *testing.T) {
	for _, m := range []string{"us", "US", "us-nasdaq", "overseas", " us-nyse "} {
		if !usMinuteCandlesRequested(m) {
			t.Fatalf("market=%q 가 미장으로 안 잡혔다", m)
		}
	}
	// 국장 축이 미장 경로로 새면 안 된다.
	for _, m := range []string{"", "J", "NX", "UN", "unified", "regular", "nxt"} {
		if usMinuteCandlesRequested(m) {
			t.Fatalf("market=%q 가 미장으로 잡혔다", m)
		}
	}
}

// normalizeUSSymbol 은 normalizeStockCode 와 별개로 미장 허용 문자와 길이를 검증한다.
func TestNormalizeUSSymbol(t *testing.T) {
	cases := map[string]string{
		"aapl": "AAPL", " TSLA ": "TSLA", "BRK.B": "BRK.B", "AAPL": "AAPL",
	}
	for in, want := range cases {
		if got := normalizeUSSymbol(in); got != want {
			t.Fatalf("normalizeUSSymbol(%q) = %q, want %q", in, got, want)
		}
	}
	for _, bad := range []string{"", "  ", "AA PL", "../etc", "TOOLONGSYMBOL1"} {
		if got := normalizeUSSymbol(bad); got != "" {
			t.Fatalf("normalizeUSSymbol(%q) = %q, want \"\"", bad, got)
		}
	}
}
