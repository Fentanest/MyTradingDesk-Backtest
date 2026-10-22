// N7-D: Accept six- and ten-column store rows before the v2 writer rollout.
// Rejecting provenance columns would silently remove persisted minute history.
package handlers

import (
	"bufio"
	"encoding/json"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/intraday"
	"io"
	"net/http"
	"net/url"
	"os"
	"path/filepath"
	"sort"
	"strconv"
	"strings"
	"time"

	"github.com/koreainvestment/open-trading-api/api-gateway-go/marketdata"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/ussession"

	"github.com/gofiber/fiber/v2"
)

// 국장 분봉 상세차트 데이터 소스: 과거는 DB 캔들스토어(LS 적재), 오늘은 LS 실시간 피드.
// KIS 분봉을 쓰지 않는다(정책상 KIS는 최후 폴백만). 스토어(과거 마감봉)와 피드(오늘
// forming 포함)를 요청 주기(period)로 정렬 병합한다. N9부터 각 행은 OHLCV와 별도로
// finality(형성/마감)·capture_coverage(수신 완전성)·source를 자기서술한다.

type minuteOutCandle struct {
	Ts               int64   `json:"ts"`
	O                float64 `json:"o"`
	H                float64 `json:"h"`
	L                float64 `json:"l"`
	C                float64 `json:"c"`
	V                float64 `json:"v"`
	CaptureCoverage  string  `json:"capture_coverage,omitempty"`
	Finality         string  `json:"finality,omitempty"`
	Source           string  `json:"source,omitempty"`
	OwnerID          string  `json:"owner_id,omitempty"`
	FlushSeq         uint64  `json:"flush_seq,omitempty"`
	Origin           string  `json:"origin,omitempty"`
	Stale            bool    `json:"stale"`
	SourceAcquiredAt *string `json:"source_acquired_at,omitempty"`
}

const (
	// minuteCandlesDefaultLimit: limit 미지정 시 기존 동작 유지(가장 최근 3000봉).
	minuteCandlesDefaultLimit = 3000
	// minuteCandlesMaxLimit: 코어엔진 /api/candles의 clamp(200k)와 동일한 상한.
	minuteCandlesMaxLimit = 200000
)

// parseMinuteLimit: ?limit= → 반환 봉 수. 없거나 잘못되면 기본 3000, 최대 200k.
func parseMinuteLimit(raw string) int {
	n, err := strconv.Atoi(strings.TrimSpace(raw))
	if err != nil || n <= 0 {
		return minuteCandlesDefaultLimit
	}
	if n > minuteCandlesMaxLimit {
		return minuteCandlesMaxLimit
	}
	return n
}

// minuteTradingDayTail: `?days=N` → **실제로 봉이 있는 마지막 N 개 날짜**만 남긴다.
//
// `days` 는 계약에는 있었지만 **어디에서도 읽히지 않았다** — 게이트웨이 핸들러가
// market/period/limit/from/to 만 봤고 엔진에도 그 이름의 파라미터가 없다. 실측
// (2026-08-17): `?period=3&days={1,5,20,없음}` 네 요청이 n=3000, KST 구간
// [2026-07-13 12:36 .. 2026-08-14 15:30] 로 완전히 동일했다. 즉 "최근 며칠만 달라"는
// 요청을 표현할 방법 자체가 없었다.
//
// **캘린더일 하한(`from=YYYYMMDD`)으로 번역하지 않는다.** 그렇게 하면 두 가지가
// 깨진다. (1) `days=1` 이 토요일·공휴일에 빈 차트가 된다 — 엔진에 국장 휴장일
// 달력이 없어 "오늘이 거래일인지"를 판정할 수 없고, 지어내면 실제 거래일의 봉을
// 잃는다. (2) `from` 이 실리면 엔진의 꼬리 읽기(`read_for_timeframe_tail`)가 꺼져
// 1분봉 CSV(krx 4.7MB/102,810행, nxt 8.2MB/182,302행)를 전량 파싱한 뒤 0행을
// 돌려주는 최악 조합이 된다.
//
// 그래서 창을 **데이터 자신에게 묻는다**: 응답 꼬리에서 KST 달력일이 바뀐 횟수를
// 세어 N 개째 경계에서 자른다. 휴장일은 애초에 봉이 없으므로 세어지지 않는다 =
// 달력 없이도 "최근 N 거래일"이 된다. 명시적 `from`/`to` 는 이 경로를 타지 않고
// 그대로 엔진에 전달된다(더 구체적인 지정이므로 그쪽이 이긴다).
//
// 상한은 `limit` 이다 — `days` 가 요구하는 날 수가 `limit` 봉에 안 들어가면 들어온
// 만큼만 남는다(종전 `limit` 계약과 동일하며, 조용히 늘리지 않는다).
func minuteTradingDayTail(bars []minuteOutCandle, daysRaw string) []minuteOutCandle {
	n, err := strconv.Atoi(strings.TrimSpace(daysRaw))
	if err != nil || n <= 0 || len(bars) == 0 {
		return bars
	}
	days, cur := 0, ""
	for i := len(bars) - 1; i >= 0; i-- {
		day := time.Unix(bars[i].Ts, 0).In(kstZone).Format("20060102")
		if day == cur {
			continue
		}
		days++
		if days > n {
			return bars[i+1:]
		}
		cur = day
	}
	return bars
}

// parsePeriodMinutes: "15m"/"1m"/"15"/"3" → 분. 기본 1분.
func parsePeriodMinutes(raw string) int {
	s := strings.ToLower(strings.TrimSpace(raw))
	s = strings.TrimSuffix(s, "m")
	if s == "" {
		return 1
	}
	n, err := strconv.Atoi(s)
	if err != nil || n <= 0 {
		return 1
	}
	return n
}

// fetchStoreMinuteCandles: 코어엔진 캔들스토어에서 요청 주기의 과거 봉을 가져온다.
// limit을 엔진에 그대로 전달해(엔진 기본 4000에 갇히지 않게) 딥 히스토리를 지원하고,
// from/to 날짜 경계도 있으면 통과시킨다.
//
// `include_today=1`은 **이 차트 경로에서만** 붙는다(일봉 선례 market_daily_live.go).
// 분봉 스토어는 마감 후 1회만 적재되므로(KRX 20:10 / NXT 20:30) 장중에는 오늘 봉이
// 통째로 비고, 피드 오버레이는 버스 축(통합)과 다른 축에서 꺼진다 — 그 구멍을 엔진이
// 축별 LS t8452(exchgubun=K/N/U)로 메운다. 백테스터/전략 평가처럼 옵트인하지 않는
// 소비자는 지금까지와 똑같이 확정 스토어 봉만 받는다.
// **여섯 실패 경로가 전부 사유 없이 `nil` 이었다.** 일봉은 같은 사고를 겪고 이미
// 고쳤는데(market_daily_live.go:117 "여기가 조용히 축을 바꾸던 자리다") 분봉만
// 수리를 못 받았다 — 응답에 `error` 키 자체가 없어서 코어엔진 장애(연결 거부·비2xx·
// 파싱 실패)와 "이 축엔 봉이 없다"가 화면에서 **완전히 같아 보였다**. 그 상태에서
// 프론트 폴백은 NX → UN 으로 내려가므로, 엔진이 죽은 장중에는 NXT 탭이 말없이
// 통합 곡선이 된다(CLAUDE.md 11·12). 이제 홉 실패는 `fetchErr`, 엔진이 준 사유는
// `facts.EmptyReason` 으로 갈라 나간다.
func fetchStoreMinuteCandles(d *Deps, code, venue, period string, limit int, from, to string) ([]minuteOutCandle, string, engineSeriesFacts) {
	var none engineSeriesFacts
	if d.RustEngine == "" {
		return nil, "core-engine 미설정", none
	}
	reqURL := strings.TrimRight(d.RustEngine, "/") + "/api/candles/" + code +
		"?period=" + period + "&venue=" + venue + "&limit=" + strconv.Itoa(limit) +
		"&include_today=1"
	if from != "" {
		reqURL += "&from=" + url.QueryEscape(from)
	}
	if to != "" {
		reqURL += "&to=" + url.QueryEscape(to)
	}
	req, err := http.NewRequest(http.MethodGet, reqURL, nil)
	if err != nil {
		return nil, "요청 생성 실패", none
	}
	client := httpClientFactory(10 * time.Second)
	resp, err := client.Do(req)
	if err != nil {
		return nil, "코어엔진 응답 실패: " + err.Error(), none
	}
	defer resp.Body.Close()
	if resp.StatusCode < http.StatusOK || resp.StatusCode >= http.StatusMultipleChoices {
		return nil, "코어엔진 HTTP " + strconv.Itoa(resp.StatusCode), none
	}
	body, err := io.ReadAll(resp.Body)
	if err != nil {
		return nil, "코어엔진 본문 읽기 실패", none
	}
	body, transport, extractErr := intraday.Extract(body)
	if extractErr != nil {
		return nil, "코어엔진 응답 파싱 실패", none
	}
	var decoded struct {
		Candles []struct {
			Ts               int64   `json:"ts"`
			Open             float64 `json:"open"`
			High             float64 `json:"high"`
			Low              float64 `json:"low"`
			Close            float64 `json:"close"`
			Volume           float64 `json:"volume"`
			CaptureCoverage  string  `json:"capture_coverage"`
			Finality         string  `json:"finality"`
			Source           string  `json:"source"`
			Stale            bool    `json:"stale"`
			SourceAcquiredAt *string `json:"source_acquired_at"`
		} `json:"candles"`
		engineSeriesFacts
	}
	if err := json.Unmarshal(body, &decoded); err != nil {
		return nil, "코어엔진 응답 파싱 실패", none
	}
	decoded.Intraday = transport.CheckIdentity(intraday.Object{"symbol": code, "market": "KR", "venue": venue})
	out := make([]minuteOutCandle, 0, len(decoded.Candles))
	for _, c := range decoded.Candles {
		if c.Ts <= 0 {
			continue
		}
		out = append(out, minuteOutCandle{
			Ts: c.Ts, O: c.Open, H: c.High, L: c.Low, C: c.Close, V: c.Volume,
			CaptureCoverage: c.CaptureCoverage, Finality: c.Finality, Source: c.Source,
			Stale: c.Stale, SourceAcquiredAt: c.SourceAcquiredAt,
		})
	}
	return out, "", decoded.engineSeriesFacts
}

// filterFeedBarsBySession: 피드 1분봉에서 요청 세션의 봉만 남긴다.
//
// 봉의 `s`(세션 코드)는 **쓰기 시점의 피드**가 붙인다. ts 에서 도출할 수 없는
// 유일한 정보라서(조기폐장은 시각만 보고 모른다) 저장돼 있고, 읽는 쪽은 한 줄로
// 규칙 12("다른 세션 봉이 섞이면 안 된다")를 강제할 수 있다.
//
// 라벨이 없는 봉(`s == ""`)은 **버린다**. 세션 라벨을 싣기 전에 적재된 봉이라
// 어느 세션인지 알 수 없고, 모르는 것을 요청 세션인 척 섞느니 비는 게 맞다.
// 몇 개를 버렸는지 돌려줘서 호출부가 "왜 비었는지"를 사용자에게 그대로 옮긴다.
func filterFeedBarsBySession(bars []marketdata.MinuteBar, session string) (kept []marketdata.MinuteBar, unlabeled int) {
	if session == "" {
		return bars, 0
	}
	kept = make([]marketdata.MinuteBar, 0, len(bars))
	for _, b := range bars {
		if b.Session == "" {
			unlabeled++
			continue
		}
		if b.Session == session {
			kept = append(kept, b)
		}
	}
	return kept, unlabeled
}

// aggregateFeedBars: 피드 1분봉을 요청 주기로 집계(ts는 진짜 UTC epoch — N*60 경계로 floor).
// 2026-07-30 정규화 이전 주석은 "KST 분-UTC epoch"였다. 경계 floor 자체는
// 오프셋과 무관하게 동작하므로 로직 변경은 없다.
func aggregateFeedBars(bars []marketdata.MinuteBar, periodMin int) []minuteOutCandle {
	base := make([]minuteOutCandle, 0, len(bars))
	for _, b := range bars {
		base = append(base, minuteOutCandle{
			Ts: b.Ts, O: b.Open, H: b.High, L: b.Low, C: b.Cls, V: b.Vol,
			CaptureCoverage: b.CaptureCoverage, Finality: b.Finality, Source: b.Source,
			OwnerID: b.OwnerID, FlushSeq: b.FlushSeq, Origin: b.Origin,
		})
	}
	return aggregateMinuteOutBars(base, periodMin)
}

// aggregateMinuteOutBars: 로컬 CSV와 피드가 같은 OHLCV 집계기를 쓰게 한다.
func aggregateMinuteOutBars(bars []minuteOutCandle, periodMin int) []minuteOutCandle {
	if periodMin <= 1 {
		return bars
	}
	step := int64(periodMin * 60)
	byBucket := map[int64]*minuteOutCandle{}
	order := make([]int64, 0, len(bars))
	for _, b := range bars {
		bk := b.Ts - (b.Ts % step)
		if cur, ok := byBucket[bk]; ok {
			if b.H > cur.H {
				cur.H = b.H
			}
			if b.L < cur.L {
				cur.L = b.L
			}
			cur.C = b.C
			cur.V += b.V
			if b.CaptureCoverage == "partial" {
				cur.CaptureCoverage = "partial"
			} else if cur.CaptureCoverage == "" {
				cur.CaptureCoverage = b.CaptureCoverage
			}
			if b.Finality == "forming" {
				cur.Finality = "forming"
			} else if cur.Finality == "" {
				cur.Finality = b.Finality
			}
			if cur.Source == "" {
				cur.Source = b.Source
			} else if b.Source != "" && cur.Source != b.Source {
				cur.Source = "mixed"
			}
		} else {
			byBucket[bk] = &minuteOutCandle{
				Ts: bk, O: b.O, H: b.H, L: b.L, C: b.C, V: b.V,
				CaptureCoverage: b.CaptureCoverage, Finality: b.Finality, Source: b.Source,
			}
			order = append(order, bk)
		}
	}
	out := make([]minuteOutCandle, 0, len(order))
	for _, bk := range order {
		out = append(out, *byBucket[bk])
	}
	return out
}

func feedMinuteBarWithProviderCorrection(provider, feed minuteOutCandle, providerFound bool) minuteOutCandle {
	if feed.CaptureCoverage != "partial" || !providerFound || provider.CaptureCoverage != "complete" {
		return feed
	}
	// Provider OHLCV repairs the missing receiver prefix/gap, while finality
	// still comes from the live bar. The axes stay independent.
	provider.Finality = feed.Finality
	if provider.Source == "" {
		provider.Source = "provider_minute_correction"
	}
	return provider
}

func hasPartialCapture(bars []minuteOutCandle) bool {
	for _, bar := range bars {
		if bar.CaptureCoverage == "partial" {
			return true
		}
	}
	return false
}

func fetchUSProviderMinuteCorrection(
	d *Deps,
	symbol, exchange, period, session string,
	limit int,
) ([]minuteOutCandle, string) {
	res, fetchErr := fetchOverseasChart(d, symbol, exchange, period, session, 1, limit, "")
	if fetchErr != "" {
		return nil, fetchErr
	}
	if res == nil {
		return nil, "LS g3203 보정 응답이 없습니다"
	}
	out := make([]minuteOutCandle, 0, len(res.Candles))
	for _, bar := range res.Candles {
		if bar.Ts <= 0 || bar.Close <= 0 {
			continue
		}
		finality := "final"
		if res.CurrentBarTs != nil && *res.CurrentBarTs == bar.Ts {
			finality = res.CurrentBarFinality
			if finality == "" {
				finality = "forming"
			}
		}
		out = append(out, minuteOutCandle{
			Ts: bar.Ts, O: bar.Open, H: bar.High, L: bar.Low, C: bar.Close, V: bar.Volume,
			CaptureCoverage: "complete", Finality: finality, Source: "ls_g3203_correction",
		})
	}
	return out, ""
}

func applyCurrentMinuteFacts(facts *engineSeriesFacts, bars []minuteOutCandle) {
	if krCacheExpired(facts.Intraday) {
		return
	}
	for index := len(bars) - 1; index >= 0; index-- {
		bar := bars[index]
		if bar.Finality != "forming" {
			continue
		}
		facts.CurrentBarState = "present"
		facts.CurrentBarTs = &bar.Ts
		facts.CurrentBarSource = bar.Source
		facts.CurrentBarFinality = bar.Finality
		facts.CurrentBarCoverage = bar.CaptureCoverage
		return
	}
}

// usMinuteCandlesRequested: `?market=` 이 미장을 가리키는가.
//
// 국장 세션 축(J/NX/UN)과 겹치지 않는 토큰만 받는다. 미장 세션은 `?session=` 으로
// 따로 받는다 — `regular` 는 국장에도 있는 말이라 `market=` 한 칸에 섞으면
// 국장 요청이 조용히 미장 경로로 새어 나간다.
func usMinuteCandlesRequested(market string) bool {
	switch strings.ToLower(strings.TrimSpace(market)) {
	case "us", "usa", "overseas", "us-nasdaq", "us-nyse", "us-amex":
		return true
	}
	return false
}

// normalizeUSSymbol: 미장 티커 정규화. normalizeStockCode 도 A 시작 티커를 보존하지만,
// 미장 전용 길이와 허용 문자 검증을 적용하려고 별도 정규화를 유지한다.
func normalizeUSSymbol(raw string) string {
	s := strings.ToUpper(strings.TrimSpace(raw))
	for _, r := range s {
		if (r >= 'A' && r <= 'Z') || (r >= '0' && r <= '9') || r == '.' || r == '-' {
			continue
		}
		return ""
	}
	if len(s) == 0 || len(s) > 12 {
		return ""
	}
	return s
}

// compactUSDateFilter: from/to를 코어엔진 미장 스토어와 같은 ET 달력일
// YYYYMMDD로 정규화한다. 빈 값은 무제한이고, 미상 형식은 조용히 무시하지 않는다.
func compactUSDateFilter(raw string) (string, bool) {
	s := strings.ReplaceAll(strings.TrimSpace(raw), "-", "")
	if s == "" {
		return "", true
	}
	if len(s) != 8 {
		return "", false
	}
	for _, r := range s {
		if r < '0' || r > '9' {
			return "", false
		}
	}
	return s, true
}

// readUSStoreMinuteCandles: 공유 데이터 볼륨의 1m CSV를 직접 읽는다.
//
// 이 경로는 HTTP/LS/KIS를 전혀 호출하지 않는다. 따라서 과거 스토어를 오늘 피드에
// 얹어도 S4의 "브로커 3→5콜" 문제와 무관하다. 저장 형식은 코어엔진과 같은
// `ts,open,high,low,close,volume` 6열·헤더 없음이며 ts는 진짜 UTC epoch다.
// 세션과 날짜는 유일한 ET 계약 `ussession.At`에서 복원한다.
func readUSStoreMinuteCandles(dataRoot, symbol, session, fromRaw, toRaw string) ([]minuteOutCandle, string, bool) {
	if strings.TrimSpace(dataRoot) == "" {
		return nil, "미장 캔들 스토어 경로가 구성되지 않았습니다", false
	}
	from, fromOK := compactUSDateFilter(fromRaw)
	to, toOK := compactUSDateFilter(toRaw)
	if !fromOK || !toOK {
		return nil, "미장 분봉 from/to는 YYYYMMDD 또는 YYYY-MM-DD여야 합니다", false
	}
	path := filepath.Join(dataRoot, "candle-store", "us", "1m", symbol+".csv")
	if _, err := os.Stat(path + ".recovery-conflict"); err == nil {
		return nil, "recovery_conflict: 격리된 캔들 좌표입니다", false
	}
	f, err := os.Open(path)
	if err != nil {
		if os.IsNotExist(err) {
			return nil, "이 종목의 미장 1분봉이 아직 적재되지 않았습니다", false
		}
		return nil, "미장 분봉 스토어 읽기 실패: " + err.Error(), false
	}
	defer f.Close()

	wanted := ussession.Code(session)
	out := make([]minuteOutCandle, 0, 4096)
	badRows := 0
	scanner := bufio.NewScanner(f)
	for scanner.Scan() {
		parts := strings.Split(scanner.Text(), ",")
		if len(parts) != 6 && len(parts) != 10 {
			badRows++
			continue
		}
		ts, tsErr := strconv.ParseInt(strings.TrimSpace(parts[0]), 10, 64)
		o, oErr := strconv.ParseFloat(strings.TrimSpace(parts[1]), 64)
		h, hErr := strconv.ParseFloat(strings.TrimSpace(parts[2]), 64)
		l, lErr := strconv.ParseFloat(strings.TrimSpace(parts[3]), 64)
		cl, cErr := strconv.ParseFloat(strings.TrimSpace(parts[4]), 64)
		v, vErr := strconv.ParseFloat(strings.TrimSpace(parts[5]), 64)
		if ts <= 0 || tsErr != nil || oErr != nil || hErr != nil || lErr != nil || cErr != nil || vErr != nil {
			badRows++
			continue
		}
		state := ussession.At(time.Unix(ts, 0))
		if session != "" && state.Code != wanted {
			continue
		}
		localDate := strings.ReplaceAll(state.ETDate, "-", "")
		if from != "" && localDate < from {
			continue
		}
		if to != "" && localDate > to {
			continue
		}
		out = append(out, minuteOutCandle{Ts: ts, O: o, H: h, L: l, C: cl, V: v})
	}
	if err := scanner.Err(); err != nil {
		return nil, "미장 분봉 스토어 읽기 실패: " + err.Error(), true
	}
	if len(out) == 0 && badRows > 0 {
		return nil, "미장 분봉 스토어의 모든 행을 파싱하지 못했습니다", true
	}
	note := ""
	if badRows > 0 {
		note = "미장 분봉 스토어의 손상 행 " + strconv.Itoa(badRows) + "개를 제외했습니다"
	}
	return out, note, true
}

// usMinuteTradingDayTail: 미장은 KST 날짜가 아니라 ET 계약의 거래일로 days를 센다.
// 주간거래 ET 20:00~24:00이 다음 거래일로 이어지는 것도 ussession이 결정한다.
func usMinuteTradingDayTail(bars []minuteOutCandle, daysRaw string) []minuteOutCandle {
	n, err := strconv.Atoi(strings.TrimSpace(daysRaw))
	if err != nil || n <= 0 || len(bars) == 0 {
		return bars
	}
	days, current := 0, ""
	for i := len(bars) - 1; i >= 0; i-- {
		day := ussession.TradingDateAt(time.Unix(bars[i].Ts, 0))
		if day == current {
			continue
		}
		days++
		if days > n {
			return bars[i+1:]
		}
		current = day
	}
	return bars
}

// usMinuteCandles: 미장 분봉은 **로컬 스토어 + LS 실시간 버스** 경로다.
//
// 깊은 과거는 여기가 아니라 `GET /api/markets/overseas/candles/:symbol`
// (market_overseas_chart.go, 코어엔진 경유 LS g3203/g3204)이 낸다. 두 경로의
// 경계: 저쪽은 브로커 호출(초당 1 예산·캐시)로 과거를, 이쪽은 **브로커 호출 0**
// 으로 오늘 실시간 봉(forming 포함)을 낸다. 세션 코드는 양쪽 다 ussession 계약본
// 을 쓰므로 값이 갈리지 않는다.
//
// `candle-store/us/1m`의 확정 과거를 먼저 읽고 오늘 피드가 같은 ts를 덮어쓴다.
// 스토어 읽기는 공유 볼륨의 로컬 CSV라 브로커 호출 예산을 늘리지 않으며, 파일이
// 없는 종목도 KIS/LS REST로 조용히 채우지 않는다(가짜 fallback 금지).
//
// venue 게이트(lsBusVenue)도 타지 않는다. 그 게이트는 국장 거래소 축(J/NX/UN)이
// 버스 축과 어긋날 때 다른 축 봉이 섞이는 걸 막는 장치인데, 미장에는 거래소 축
// 개념이 없다(LS 는 프리/정규/애프터/주간거래를 같은 GSC 채널·같은 exchcd 로
// 싣는다). 미장에서 섞임을 막는 축은 거래소가 아니라 **세션**이고, 그건
// filterFeedBarsBySession 이 봉의 `s` 로 자른다.
func usMinuteCandles(d *Deps, c *fiber.Ctx) error {
	symbol := normalizeUSSymbol(c.Params("code"))
	if symbol == "" {
		return errJSON(c, fiber.StatusBadRequest, "us symbol required")
	}
	periodMin := parsePeriodMinutes(c.Query("period", "1m"))
	periodTok := strconv.Itoa(periodMin) + "m"
	limit := parseMinuteLimit(c.Query("limit"))
	from, fromOK := compactUSDateFilter(c.Query("from"))
	to, toOK := compactUSDateFilter(c.Query("to"))
	if !fromOK || !toOK {
		return errJSON(c, fiber.StatusBadRequest, "미장 분봉 from/to는 YYYYMMDD 또는 YYYY-MM-DD여야 합니다")
	}

	// 세션 미지정이면 전 세션을 그대로 준다(종전 동작과 같은 관용).
	session := ""
	if code, ok := ussession.Parse(c.Query("session", "")); ok && code != ussession.Closed {
		session = string(code)
	}

	store1m, storeNote, storeAvailable := readUSStoreMinuteCandles(
		d.DataRoot, symbol, session, from, to,
	)
	storeBars := aggregateMinuteOutBars(store1m, periodMin)

	feedBars := []minuteOutCandle{}
	feedNote := ""
	unlabeled := 0
	feedServed := false
	if d.MarketData == nil {
		feedNote = "실시간 버스(Redis)가 구성되지 않았습니다"
	} else if bars, err := d.MarketData.BatchCandles(c.Context(), []string{symbol}); err != nil {
		feedNote = "실시간 버스 조회 실패: " + err.Error()
	} else {
		kept, dropped := filterFeedBarsBySession(bars[symbol], session)
		unlabeled = dropped
		feedBars = aggregateFeedBars(kept, periodMin)
		feedServed = true
		if len(feedBars) == 0 {
			switch {
			case unlabeled > 0:
				feedNote = "이 세션으로 라벨된 봉이 없습니다 — 세션 미상 봉 " +
					strconv.Itoa(unlabeled) + "개를 제외했습니다"
			case session != "":
				feedNote = "실시간 버스에 이 세션 체결이 없습니다"
			default:
				feedNote = "실시간 버스에 이 종목 봉이 없습니다"
			}
		}
	}
	providerCorrection := []minuteOutCandle{}
	correctionError := ""
	if hasPartialCapture(feedBars) {
		providerCorrection, correctionError = fetchUSProviderMinuteCorrection(
			d, symbol, normalizeOverseasChartExchange(c.Query("exchange", "")),
			periodTok, session, limit,
		)
	}

	// ts upsert: 확정 과거를 먼저 넣고 오늘 피드가 같은 bucket을 덮어 forming 값을
	// 반영한다. 세션 필터는 두 레그 모두 집계 전에 적용돼 경계 봉이 섞이지 않는다.
	merged := make(map[int64]minuteOutCandle, len(storeBars)+len(providerCorrection)+len(feedBars))
	for _, bar := range storeBars {
		merged[bar.Ts] = bar
	}
	for _, bar := range providerCorrection {
		merged[bar.Ts] = bar
	}
	for _, bar := range feedBars {
		provider, found := merged[bar.Ts]
		merged[bar.Ts] = feedMinuteBarWithProviderCorrection(provider, bar, found)
	}
	out := make([]minuteOutCandle, 0, len(merged))
	for _, bar := range merged {
		localDate := strings.ReplaceAll(ussession.At(time.Unix(bar.Ts, 0)).ETDate, "-", "")
		if from != "" && localDate < from {
			continue
		}
		if to != "" && localDate > to {
			continue
		}
		out = append(out, bar)
	}
	sort.Slice(out, func(i, j int) bool { return out[i].Ts < out[j].Ts })
	if len(out) > limit {
		out = out[len(out)-limit:]
	}
	if from == "" && to == "" {
		out = usMinuteTradingDayTail(out, c.Query("days"))
	}

	source := "none"
	if storeAvailable {
		source = "store"
	}
	if feedServed {
		if storeAvailable {
			source = "store+feed"
		} else {
			source = "feed"
		}
	}
	var current *minuteOutCandle
	for index := len(out) - 1; index >= 0; index-- {
		if out[index].Finality == "forming" {
			copy := out[index]
			current = &copy
			break
		}
	}
	note := ""
	if len(out) == 0 {
		note = strings.Trim(strings.Join([]string{storeNote, feedNote}, " / "), " / ")
	}
	return intradayUnavailableJSON(c, fiber.Map{
		"source":  source,
		"market":  "us",
		"venue":   "us",
		"period":  periodTok,
		"session": session,
		// 스토어는 로컬 CSV, 피드는 Redis다. 행 수와 실패 사유를 따로 내보내
		// 한 레그의 장애를 다른 레그의 "빈 데이터"로 접지 않는다.
		"store_available":           storeAvailable,
		"store_rows":                len(storeBars),
		"store_note":                storeNote,
		"feed_venue":                "us",
		"feed_overlay":              feedServed,
		"feed_rows":                 len(feedBars),
		"feed_note":                 feedNote,
		"feed_unlabeled_bars":       unlabeled,
		"provider_correction_rows":  len(providerCorrection),
		"provider_correction_error": correctionError,
		"current_bar_state": func() string {
			if current != nil {
				return "present"
			}
			return "missing_retryable"
		}(),
		"current_bar_ts": func() any {
			if current != nil {
				return current.Ts
			}
			return nil
		}(),
		"current_bar_source": func() any {
			if current != nil {
				return current.Source
			}
			return nil
		}(),
		"current_bar_finality": func() any {
			if current != nil {
				return current.Finality
			}
			return nil
		}(),
		"current_bar_capture_coverage": func() any {
			if current != nil {
				return current.CaptureCoverage
			}
			return nil
		}(),
		// Provider correction-end proof is not available on this composite
		// feed/store response. Display finality above must not be reused as proof.
		"provider_finality":    "unknown",
		"provider_captured_at": nil,
		"note":                 note,
		"candles":              out,
	})
}

func marketMinuteCandles(d *Deps) fiber.Handler {
	return func(c *fiber.Ctx) error {
		session, today, queryErr := todayQuery(string(c.Request().URI().QueryString()))
		if queryErr != nil {
			return errJSON(c, fiber.StatusBadRequest, "invalid today query")
		}
		if today {
			return marketTodayMinuteCandles(d, c, session)
		}

		// 미장은 스토어/거래소 축이 없어 경로 자체가 다르다 — 코드 정규화부터
		// 갈라야 한다(normalizeStockCode 가 미장 티커를 망가뜨린다).
		if usMinuteCandlesRequested(c.Query("market", "")) {
			return usMinuteCandles(d, c)
		}
		code := normalizeStockCode(c.Params("code"))
		if code == "" {
			return errJSON(c, fiber.StatusBadRequest, "stock code required")
		}
		venue := venueForMarket(c.Query("market", "UN"))
		periodMin := parsePeriodMinutes(c.Query("period", "1m"))
		periodTok := strconv.Itoa(periodMin) + "m"
		limit := parseMinuteLimit(c.Query("limit"))
		from := strings.TrimSpace(c.Query("from"))
		to := strings.TrimSpace(c.Query("to"))

		// ts → 봉 병합. 과거(스토어) 먼저, 오늘(피드)이 같은 ts를 덮어써 forming 봉 반영.
		merged := map[int64]minuteOutCandle{}
		storeBars, fetchError, facts := fetchStoreMinuteCandles(d, code, venue, periodTok, limit, from, to)
		for _, b := range storeBars {
			merged[b.Ts] = b
		}
		// 피드 오버레이는 **버스 축과 요청 축이 같을 때만**. `md:candle:{code}:1m` 은
		// venue 차원이 없는 단일 계열(ls-market-feed/candles.go)이라 예전엔 요청 venue
		// 와 무관하게 덮어썼고, 그 결과 배포 기본값(feed_mode=unified)에서
		// **정규장(J) 분봉에 16:00~20:00 NXT 시간외 봉이 붙었다** — 실측 000660
		// 2026-08-03: J 축 최근 480봉이 NX 축과 480/480 바이트 동일, 그 안에 NXT
		// 시간외 260봉 포함(CLAUDE.md 12 위반, 통합 데이터가 정규장 축을 덮은 케이스).
		// 이제 어긋나면 오버레이를 건너뛰고 스토어 축별 계열만 낸다 — 오늘 forming
		// 봉이 빠지는 대신 축이 섞이지 않는다. `feed_overlay` 로 그 사실을 명시한다.
		feedVenue := ""
		if !krCacheExpired(facts.Intraday) {
			feedVenue = lsBusVenue(c.Context(), d)
		}
		feedOverlay := false
		if d.MarketData != nil && feedVenue == venue {
			if bars, err := d.MarketData.BatchCandles(c.Context(), []string{code}); err == nil {
				for _, b := range aggregateFeedBars(bars[code], periodMin) {
					provider, found := merged[b.Ts]
					merged[b.Ts] = feedMinuteBarWithProviderCorrection(provider, b, found)
				}
				feedOverlay = true
			}
		}

		out := make([]minuteOutCandle, 0, len(merged))
		for _, b := range merged {
			out = append(out, b)
		}
		sort.Slice(out, func(i, j int) bool { return out[i].Ts < out[j].Ts })
		// 성능/전송량 상한: 기본 3000봉(기존 동작), ?limit=으로 최대 200k까지 확장.
		if len(out) > limit {
			out = out[len(out)-limit:]
		}
		// `days=N` 은 여기서 적용한다 — 엔진에는 경계를 안 보내야 꼬리 읽기가 살고,
		// 자를 기준(거래일 경계)은 오늘 봉 오버레이까지 합쳐진 뒤라야 정확하다.
		out = minuteTradingDayTail(out, c.Query("days"))
		source := "store"
		if feedOverlay {
			source = "store+feed"
		}
		applyCurrentMinuteFacts(&facts, out)
		payload := fiber.Map{
			"source": source,
			"venue":  venue,
			"period": periodTok,
			// 축 자기서술 — 프론트가 "지금 어느 축을 보는지" 표시하고, 오버레이가
			// 꺼진 이유(버스가 다른 축)를 사용자에게 그대로 옮길 수 있게 한다.
			"feed_venue":   feedVenue,
			"feed_overlay": feedOverlay,
			// 일봉과 **같은 모양**이라야 프론트가 한 가지 규칙으로 읽는다
			// (market_daily_live.go 의 계약 주석 참조).
			"error":   fetchError,
			"candles": out,
		}
		seriesFactsJSON(facts, payload)
		if len(out) == 0 && payload["empty_reason"] == "" && fetchError != "" {
			payload["empty_reason"] = fetchError
			payload["empty_kind"] = "fetch_failed"
		}
		return intradayJSON(c, payload)
	}
}
