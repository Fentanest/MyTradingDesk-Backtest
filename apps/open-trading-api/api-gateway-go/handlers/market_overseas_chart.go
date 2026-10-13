// N17: cache hit와 지연 성공·실패는 응답 시점에 같은 절대기한을 검사한다.
// 현재 권위 두 층만 철회하며 원천 OHLCV/취득사실/보관 raw를 바꾸지 않는다.
package handlers

import (
	"bytes"
	"encoding/json"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/intraday"
	"io"
	"net/http"
	"net/url"
	"strconv"
	"strings"
	"time"

	"github.com/koreainvestment/open-trading-api/api-gateway-go/ussession"

	"github.com/gofiber/fiber/v2"
)

// 미장(해외주식) 차트 — LS `g3203`(N분) / `g3204`(일·주·월·년) 경로.
//
// 기존 KIS generated 차트 라우트는 API explorer의 명시 호출 호환 표면으로만 남는다.
// 자동 UI·worker·분석 소비자는 이 LS 경로만 사용하며, 코어엔진/LS 실패를 KIS로
// 되돌리지 않는다.
//
// ## 왜 LS 를 직접 부르지 않고 코어엔진을 경유하는가
// LS 는 **계정 단위 초당 1콜**이고, 그 게이트(`core-engine-rust/src/ls_rest.rs`
// `LsAuth::pace`)는 코어엔진 프로세스 안에만 있다. 게이트웨이의 `ls/client.go`
// 모든 LS REST 발신은 중앙 egress가 담당한다. 이 화면 경로는 저장소/세션 문맥을
// 소유한 코어엔진 API를 사용하고, Gateway에서 같은 차트 TR을 중복 발신하지 않는다.
//
// ## 호출 절감 (CLAUDE.md 7)
// 코어엔진이 LS 결과를 (거래소·종목·TR·주기·구간) 단위로 캐시하고, 여기서는 그
// **렌더된 응답**을 한 번 더 캐시해 HTTP 홉 자체를 줄인다. 세션 탭을 옮겨도 LS 콜은
// 0이다(세션 필터는 코어엔진 캐시 뒤에서 적용된다).
//
// ## 실패는 조용한 빈 배열이 되지 않는다
// 코어엔진/LS 가 막히면 (a) 유효한 stale 캐시를 `stale:true` + `error` 로 내주고,
// (b) 없으면 빈 배열 + `error`/`empty_reason` 을 함께 싣는다. 사유 없는 빈 배열은
// 프론트가 "이 세션엔 봉이 없다"로 읽고 말없이 다른 세션으로 폴백하게 만든다
// (CLAUDE.md 11 · market_daily_live.go 의 같은 규약).
//
// Phase A 결론: 코어의 현재 봉 권위 필드를 그대로 통과시키고 missing_retryable은
// 저장하지 않는다. 캐시 응답은 절대 expires_at과 잔여 client_ttl_sec를 내보내
// 프론트 두 캐시가 매 홉마다 TTL을 다시 시작하지 못하게 한다.
// N0 결론: 공식 정규장 D는 16:00~20:00 provisional, 20:00 뒤 canonical 승격이다.
// 날짜 없는 g3101을 AFTER에 호출해 거래일을 붙이는 안은 기각하고, 정규장 중 서버가
// 보존한 같은 날짜의 완전 OHLCV만 quote_seed로 통과시킨다.
// N15-D 결론: 코어가 store miss에서 제한된 g3203 leg를 평가하도록 조립 순서를
// 고쳤다. 게이트웨이는 코어의 typed 오류/empty_reason을 그대로 전달하며 200 빈
// 성공으로 재해석하지 않는다. 구 조립 응답을 재사용하지 않도록 캐시 세대만 올린다.
// N15-D 검수 수리: 코어가 provider 완료 거래일·페이지 경계를 검증하고 범위 밖 응답을
// fetch_failed로 분리한다. 게이트웨이는 그 truncated_reason/typed 필드를 그대로
// 통과시키며 추가 조회나 폴백을 만들지 않고, 구 완전응답 캐시만 세대로 격리한다.

// overseasChartCandle: 코어엔진이 준 봉을 그대로 옮긴다. `local_date`/`local_time`
// 은 현지(ET) 벽시계라 프론트가 타임존을 다시 계산할 필요가 없다 — 지금
// `overseas-market.ts:383-396 toKstTimestamp()` 가 KIS `xhms`(현지=ET)를 `+09:00`
// 으로 붙여 13/14시간 어긋나는데, 이 경로에는 그 계산 자체가 없다.
//
// **라벨은 구간 시작이다**(응답 최상위 `bar_labeling`). LS g3203 원문은 구간 **끝**
// 라벨이라 코어엔진이 한 주기 되돌려 보내고, 원문 끝 라벨은
// `ts_end`/`local_time_end` 로 함께 온다. 여기서는 그 값을 통과만 시킨다 —
// 게이트웨이가 시각을 다시 만지면 그 순간 규약이 두 벌이 된다.
type overseasChartCandle struct {
	Ts        int64  `json:"ts"`
	LocalDate string `json:"local_date"`
	LocalTime string `json:"local_time"`
	// 구간 끝(= LS 원문 라벨). 구간은 [Ts, TsEnd) 반열림이고 폭은 한 주기다.
	// 일봉 계열은 시각이 없어 0/빈 문자열이며 그때는 필드가 빠진다.
	TsEnd        int64  `json:"ts_end,omitempty"`
	LocalDateEnd string `json:"local_date_end,omitempty"`
	LocalTimeEnd string `json:"local_time_end,omitempty"`
	// 거래일(YYYY-MM-DD). 야간 주간거래(ET 20:00~)는 **익일 거래일**이라
	// LocalDate 와 다를 수 있다 — 오버나이트 곡선을 자정에서 쪼개지 않으려면
	// 날짜 그룹핑은 이 값으로 해야 한다(계약본 trading_date 규약).
	TradingDate string  `json:"trading_date"`
	Session     string  `json:"session"`
	O           float64 `json:"o"`
	H           float64 `json:"h"`
	L           float64 `json:"l"`
	C           float64 `json:"c"`
	V           float64 `json:"v"`
	Amount      float64 `json:"amount"`
	// Origin: 이 봉 한 줄이 어디서 왔는가 — 코어엔진이 봉 단위로 밝힐 때만 실린다
	// ("store" = 캔들 스토어 CSV / "ls" = 방금 LS 에서 받은 오늘 봉). 구간 단위
	// 출처는 최상위 `provenance`/`store_coverage` 가 말하고, 이 필드는 "화면의
	// 이 봉"까지 되짚을 수 있게 한다. 코어엔진이 안 밝히면 필드 자체가 빠진다 —
	// 빈 문자열로라도 채우면 "출처 미상"이 "출처 없음"처럼 보인다.
	Origin          string `json:"origin,omitempty"`
	Finality        string `json:"finality,omitempty"`
	CaptureCoverage string `json:"capture_coverage,omitempty"`
}

type overseasChartEngineCandle struct {
	Ts              int64   `json:"ts"`
	LocalDate       string  `json:"local_date"`
	LocalTime       string  `json:"local_time"`
	TsEnd           int64   `json:"ts_end"`
	LocalDateEnd    string  `json:"local_date_end"`
	LocalTimeEnd    string  `json:"local_time_end"`
	TradingDate     string  `json:"trading_date"`
	Session         string  `json:"session"`
	Open            float64 `json:"open"`
	High            float64 `json:"high"`
	Low             float64 `json:"low"`
	Close           float64 `json:"close"`
	Volume          float64 `json:"volume"`
	Amount          float64 `json:"amount"`
	Origin          string  `json:"origin"`
	Finality        string  `json:"finality"`
	CaptureCoverage string  `json:"capture_coverage"`
}

// overseasChartEngineResponse: 코어엔진 `/api/ls/overseas/candles/:symbol` 응답.
// 스칼라는 타입으로 받고, 세션 시간표는 원문 그대로(RawMessage) 통과시켜 시간표가
// **코어엔진 한 곳에서만** 정의되도록 한다(게이트웨이가 두 번째 벌을 만들지 않는다).
type overseasChartEngineResponse struct {
	Intraday            intraday.Transport `json:"-"`
	PersistenceCoverage json.RawMessage    `json:"persistence_coverage"`
	// DeskChart is an additive N15 envelope.
	DeskChart        json.RawMessage `json:"desk_chart"`
	ChartObservation json.RawMessage `json:"chart_observation"`
	// SessionForming is the N15-R3-2 display-only D forming block. Old cores
	// omit it; the gateway then reports the missing capability instead.
	SessionForming json.RawMessage `json:"session_forming"`
	BaseUnchanged  bool            `json:"base_unchanged"`
	Symbol         string          `json:"symbol"`
	Exchange       string          `json:"exchange"`
	ExchCD         string          `json:"exchcd"`
	// ExchangeSource: 그 `exchcd` 를 무엇을 근거로 골랐는가.
	// `query`(요청 명시) | `universe_manifest`(워치리스트/피드) |
	// `default_nasdaq`(추측) | `cross_axis_retry`(반대 축에서 찾음) |
	// `cross_axis_retry_empty`(두 축 모두 비었음).
	// 구버전 코어엔진이면 빈 문자열이고, 그때는 **주장하지 않는다**.
	ExchangeSource string          `json:"exchange_source"`
	KeySymbol      string          `json:"keysymbol"`
	Period         string          `json:"period"`
	Source         string          `json:"source"`
	TR             string          `json:"tr"`
	Gubun          string          `json:"gubun"`
	Timezone       string          `json:"timezone"`
	Session        string          `json:"session"`
	SessionWindows json.RawMessage `json:"session_windows"`
	SessionNote    string          `json:"session_note"`
	// NowSession: 코어엔진이 같은 판정기로 찍은 "지금" 세션. 종전에는 코어엔진이
	// 보내는데 게이트웨이가 필드를 안 두어 통째로 버려졌다 — 미장 세션 탭이
	// 표시 전용에서 벗어나려면 화면이 이 값을 알아야 한다(CLAUDE.md 12).
	NowSession       json.RawMessage `json:"now_session"`
	SessionCounts    map[string]int  `json:"session_counts"`
	SessionUnlabeled int             `json:"session_unlabeled"`
	SessionExact     bool            `json:"session_exact"`
	// SessionExactBasis: SessionExact 가 무엇을 근거로 나왔는지(격자 정합 판정이며
	// LS N분 격자가 ET 자정에 정렬된다는 미확정 전제를 깔고 있다).
	SessionExactBasis string `json:"session_exact_basis"`
	// BarLabeling: 봉 라벨이 구간 시작인지 끝인지. "interval_start" 가 이 경로의 값이다.
	BarLabeling     string `json:"bar_labeling"`
	BarLabelingNote string `json:"bar_labeling_note"`
	MarketOpenLocal string `json:"market_open_local"`
	// MarketCloseLocal: LS `e_time`. 실측 180000(ET 18:00)이라 우리 애프터 창
	// (~20:00)보다 이르다 — 그 뒤 공백은 결측이 아니라 공급 종료다.
	MarketCloseLocal string `json:"market_close_local"`
	// DaytimeWindowSource: 주간거래 시작이 LS 헤더(s_time)에서 확인됐는지 + KIS
	// 주간거래 주문 접수 창(KST 10:00)과의 한 시간 차이 고지.
	DaytimeWindowSource json.RawMessage `json:"daytime_window_source"`
	MarketHoursNote     string          `json:"market_hours_note"`
	TimeDiff            string          `json:"timediff"`
	LsPages             int             `json:"ls_pages"`
	Truncated           bool            `json:"truncated"`
	// TruncatedReason: 왜 잘렸는가. `Truncated` 만으로는 화면이 "LS 에 그만큼밖에
	// 없다"와 "우리가 읽기 페이지 상한에서 끊었다"를 구분할 수 없다. 스토어 히트
	// 응답에서는 항상 비어 있다(디스크 읽기에는 페이지 상한이 없다).
	TruncatedReason string `json:"truncated_reason"`
	Stale           bool   `json:"stale"`
	Error           string `json:"error"`
	LocalDateBasis  string `json:"local_date_basis"`
	Count           int    `json:"count"`
	TotalCount      int    `json:"total_count"`
	// Limit/LimitTruncated: 적용된 봉 수 상한과 그것 때문에 실제로 잘렸는지.
	// `Count < TotalCount` 로 추론하면 세션 필터가 줄인 것과 구분되지 않는다.
	// 포인터인 이유는 `0`(구버전 코어엔진의 무응답)과 실제 값을 구분하기 위해서다.
	Limit          *int   `json:"limit"`
	LimitTruncated *bool  `json:"limit_truncated"`
	EmptyReason    string `json:"empty_reason"`
	// EmptyKind: 사유의 **기계 분기 어휘**(fetch_failed|window|not_ingested|axis_empty).
	// 국장 `/api/candles` 와 같은 표를 쓴다 — 한쪽에만 넣으면 그 순간 계약이 갈리고
	// 프론트가 시장마다 다른 규칙을 갖게 된다.
	EmptyKind string `json:"empty_kind"`
	// StoreRows/LiveRows: 이 응답이 캔들 스토어에서 몇 행, 방금 LS 페치에서 몇 행
	// 나왔는가. **포인터인 이유**는 `0` 과 "코어엔진이 아직 보고하지 않음"을
	// 구분해야 하기 때문이다 — 스토어 레그가 없던 코어엔진에 대고 "스토어 0행"
	// 이라고 말하면 스토어가 비었다는 **거짓 근거**가 화면에 뜬다.
	StoreRows *int `json:"store_rows"`
	LiveRows  *int `json:"live_rows"`
	// StoreCoverage: 스토어가 실제로 덮은 현지(ET) 날짜 구간 `{from,to,note}`.
	// 원문 통과 — 게이트웨이가 구간을 다시 계산하면 정본이 두 벌이 된다.
	// 스토어를 안 썼으면 코어엔진이 JSON `null` 을 보낸다.
	StoreCoverage json.RawMessage `json:"store_coverage"`
	// IncludeToday: 오늘(진행 중 거래일) 봉을 붙였는가. 확정봉만 필요한 소비자가
	// 마지막 봉을 버릴지 결정하는 근거다.
	IncludeToday bool `json:"include_today"`
	// LiveError: **과거는 스토어에서 나왔는데 오늘 봉 LS 조회만 실패한** 경우의 사유.
	// 이때 응답은 빈 배열이 아니라 "과거 봉 + 사유"다. 게이트웨이가 이 값을 삼키면
	// 화면은 오늘 봉이 없는 차트를 정상으로 읽고 조용히 어제까지만 그린다
	// (CLAUDE.md 11 조용한 폴백 금지).
	LiveError            string                      `json:"live_error"`
	CurrentBarState      string                      `json:"current_bar_state"`
	CurrentBarTs         *int64                      `json:"current_bar_ts"`
	ExpectedBucket       string                      `json:"expected_bucket"`
	StateAsOf            string                      `json:"state_as_of"`
	RetryAt              string                      `json:"retry_at"`
	CurrentBarSource     string                      `json:"current_bar_source"`
	TradingDate          string                      `json:"trading_date"`
	ExpectedSourceAxis   string                      `json:"expected_source_axis"`
	LiveLegOutcome       string                      `json:"live_leg_outcome"`
	LiveLegRows          int                         `json:"live_leg_rows"`
	SkippedReason        string                      `json:"skipped_reason"`
	ProviderErrorClass   string                      `json:"provider_error_class"`
	ProviderErrorMessage string                      `json:"provider_error_message"`
	CurrentBarFinality   string                      `json:"current_bar_finality"`
	ProviderFinality     string                      `json:"provider_finality"`
	ProviderCapturedAt   string                      `json:"provider_captured_at"`
	PeriodSeed           json.RawMessage             `json:"period_seed"`
	CurrentBarCoverage   string                      `json:"current_bar_capture_coverage"`
	Candles              []overseasChartEngineCandle `json:"candles"`
}

const (
	// overseasChartEngineTimeout: 코어엔진 대기 상한. 코어엔진 자체 LS 예산이
	// 분봉 12초라 그보다 넉넉해야 "예산 초과" 사유가 여기까지 올라온다.
	overseasChartEngineTimeout = 20 * time.Second
	// 캐시 TTL 은 더 이상 분봉/일봉 두 갈래가 아니다 — "이 응답이 앞으로 변할 수
	// 있는가"로 등급을 나눈다(market_overseas_chart_cache.go
	// `overseasChartCachePlanFor`). 종전 30초/5분 고정은 LS 공급이 멈춘 주 58시간
	// 동안에도 폴마다 사슬 끝까지 갔다(열린 차트 1개당 주 10,440 LS 콜 = 게이트
	// 3.19시간). 등급별 수치와 산출 근거는 그 파일 상단에 있다.
	//
	// 실패 응답은 등급이 `error` 이고 TTL 0 이다 — 캐시에 넣지 않으며, 프론트도
	// `cache.client_ttl_sec:0` 을 보고 다음 폴에서 즉시 재시도하면 된다.
	// 반환 봉 수 상한의 **기본값**. 코어엔진 `default_limit` 과 같은 값이어야
	// 게이트웨이가 코어엔진보다 먼저 잘라 버리지 않는다.
	//
	// 분봉 3,000 은 종전 그대로다(이론 최대가 1분봉 5거래일 = 6,600행이고 데스크는
	// days=1 로 1,320행만 쓴다). 일봉 계열만 20,000 으로 올린다 — 스토어의 존재
	// 이유가 깊이인데 3,000 이 그것을 12년에서 자른다(실측 `candle-store/us/D/
	// AAPL.csv` 3,922행 = 2011-01-03~). 20,000 은 하한 1985-01-01 까지의 거래일
	// 수(약 10,300)보다 크므로 어떤 정상 히스토리도 기본값에 걸리지 않는다.
	overseasChartMinuteDefaultLimit = 3000
	overseasChartDailyDefaultLimit  = 20000
	overseasChartMaxLimit           = 200000
	// overseasChartPayloadVersion: 캐시 키에 박는 **본문 규약 세대**.
	// v2start = 구간 시작 라벨(v1 은 LS 원문 끝 라벨).
	// v3store = 거기에 출처 고지(`provenance`/`store_*`/봉 `origin`)와 캐시 등급
	//           블록(`cache`)이 붙었고, TTL 이 등급제로 바뀌었다.
	// v4exch  = 거래소 축 고지(`exchange_source`)가 붙었다. 그리고 거래소 미지정이
	//           82 로 접히지 않고 `auto` 로 캐시되므로, 구 세대 키에 남아 있는
	//           "미지정 = 나스닥" 본문과 섞이지 않게 세대를 갈라야 한다.
	// v5depth = 일봉 계열 `days` 미지정이 `auto` 로 내려가 **스토어 전량**을 뜻하게
	//           됐고(종전 1,200일 창이 월봉을 41봉으로 잘랐다), 기본 `limit` 이
	//           일봉 계열 20,000 으로 올랐으며, 본문에 `truncated_reason`/
	//           `limit`/`limit_truncated` 와 확장된 `store_coverage`
	//           (`rows`/`period`/`used`/`window_*`)가 붙었다.
	// v8n15d = 분봉 store miss가 제한된 g3203 provider leg보다 먼저 502를 내던
	//           코어 조립 회귀를 수리했다. 구 세대 성공/stale 본문과 섞지 않는다.
	// v9n15dfix = 제한 leg의 완료일/경계 검증과 provider 범위 미확보 분류를 반영한다.
	// 안 올리면 확정 등급 stale 창이 7일이라 배포 후 일주일간 출처 없는 구
	// 본문과 새 본문이 한 캐시에서 뒤섞인다.
	overseasChartPayloadVersion = "v10uc2"
)

// overseasChartExchangeAuto: "요청이 거래소를 지정하지 않았다"는 캐시 키 토큰.
// 실제 축은 코어엔진이 심볼→거래소로 해석하므로 여기서 81/82 중 하나로 미리
// 접어 버리면 그 해석 기회가 사라진다.
const overseasChartExchangeAuto = "auto"

// normalizeOverseasChartExchange: 요청 거래소 → LS `exchcd`(81 뉴욕·아멕스 /
// 82 나스닥). 근거: DOC:7545-7595(g3101), handlers/symbols.go:810-817 의 같은 매핑,
// ls-market-feed/universe.go:246-256 의 실사용. 아멕스는 별도 코드가 없어 81 에 묶인다.
// 코어엔진도 같은 정규화를 하지만 여기서 한 번 접어야 **캐시 키가 별칭마다 갈라지지
// 않는다**(NAS/nasdaq/82 가 서로 다른 캐시 엔트리가 되면 LS 콜이 3배가 된다).
//
// **미지정은 ""** 다(종전에는 82 로 접었다). 종전 동작에서는 `exchange` 없이 부른
// NYSE 종목이 나스닥 축으로 조회돼 사유 없는 0봉이 됐다 — 실측 `candles/IBM?period=1d`
// 0봉, 같은 요청 `&exchange=NYS` 200봉. 워치리스트 미장 14종 중 GE·IBM·KO 3종이 NYS 다.
// 미지정을 그대로 흘려보내면 코어엔진이 유니버스 매니페스트(LS 콜 0)로 축을 해석하고,
// 그것도 없으면 반대 축 1회 재조회 + `exchange_source` 고지까지 한다.
func normalizeOverseasChartExchange(raw string) string {
	switch strings.ToUpper(strings.TrimSpace(raw)) {
	case "81", "NYS", "NYSE", "AMS", "AMEX", "ARCA", "US-NYSE", "US-AMEX":
		return "81"
	case "82", "NAS", "NASD", "NASDAQ", "US-NASDAQ":
		return "82"
	default:
		// 빈 값도, 해석 못 한 별칭도 여기다 — 둘 다 "우리는 모른다"이고,
		// 모르는 것을 나스닥이라고 단정하는 것이 애초의 버그였다.
		return ""
	}
}

func normalizeDeskChartExchange(raw string) (string, bool) {
	value := strings.ToUpper(strings.TrimSpace(raw))
	return value, value == "NAS" || value == "NYS" || value == "AMS"
}

func normalizeOverseasIncludeToday(raw string) string {
	switch strings.ToLower(strings.TrimSpace(raw)) {
	case "0", "false", "no", "off":
		return "false"
	default:
		return "true"
	}
}

// normalizeOverseasChartPeriod: "1m"/"15"/"60min" → "15m" 꼴, "d"/"weekly" → D/W/M/Y.
// 코어엔진과 같은 규칙이라 왕복해도 값이 흔들리지 않는다.
//
// `1M`(대문자)은 월봉, `1m`(소문자)은 1분봉이다 — 데스크 어휘가 분봉을 소문자 m,
// 일봉 계열을 대문자로 쓰므로 **케이스가 곧 구분자**다. 종전에는 ToUpper 를 먼저
// 해서 `1M` 이 어느 목록에도 안 걸리고 숫자 폴스루로 떨어져 월봉 요청이 1분봉으로
// 처리됐다(실측 재현). 근거·설계는 코어엔진 `normalize_period` 문서 주석과 동일.
func normalizeOverseasChartPeriod(raw string) string {
	trimmed := strings.TrimSpace(raw)
	v := strings.ToUpper(trimmed)
	switch v {
	case "D", "1D", "DAY", "DAILY":
		return "D"
	case "W", "1W", "WEEK", "WEEKLY":
		return "W"
	case "M", "1MO", "MONTH", "MONTHLY":
		return "M"
	case "Y", "1Y", "YEAR", "YEARLY":
		return "Y"
	case "1M":
		// 원문이 대문자 M 으로 끝날 때만 월봉. 소문자 `1m` 은 아래 숫자 경로로.
		if strings.HasSuffix(trimmed, "M") {
			return "M"
		}
	}
	digits := strings.TrimSpace(strings.TrimSuffix(strings.TrimSuffix(v, "MIN"), "M"))
	n, err := strconv.Atoi(digits)
	if err != nil || n < 1 || n > 240 {
		return "1m"
	}
	return strconv.Itoa(n) + "m"
}

// overseasChartExchangeSourceOrUnknown: 코어엔진이 축 근거를 말하지 않았으면
// `unknown`. 빈 문자열로 흘리면 프론트가 "필드가 없다"와 "모른다"를 구분하지 못한다.
func overseasChartExchangeSourceOrUnknown(raw string) string {
	if s := strings.TrimSpace(raw); s != "" {
		return s
	}
	return "unknown"
}

// overseasChartFailureExchangeSource: 코어엔진에 닿지도 못한 실패 응답의
// `exchange_source`. 요청이 축을 지정했으면 그 사실은 참이고(`query`), 미지정이면
// 해석할 기회 자체가 없었다(`unresolved`). 코어엔진이 답한 경우의 어휘
// (`universe_manifest` / `default_nasdaq` / `cross_axis_retry`)는 그쪽이 채운다.
func overseasChartFailureExchangeSource(exchcd string) string {
	if exchcd == "" {
		return "unresolved"
	}
	return "query"
}

// isOverseasChartMinutePeriod: 정규화된 주기가 분봉 계열인가.
func isOverseasChartMinutePeriod(period string) bool {
	return strings.HasSuffix(period, "m")
}

// normalizeOverseasChartSession: 세션 질의값 → 계약본 세션 코드.
//
// **해석기를 여기서 새로 만들지 않는다.** `ussession.Parse` 가 데스크 탭 id("pre")와
// 버스 코드("premarket")를 이미 같은 표로 흡수하고, 그 표는
// `contracts/us-session-contract.json` 에 묶여 Go(gateway·ls-market-feed)·TS·Rust
// 네 구현이 함께 검증된다(CLAUDE.md 12 "시간표는 한 곳에만 정의한다").
// 미상·빈값은 "all"(전체) — 세션 미지정으로 부르던 기존 소비자의 동작을 유지한다.
//
// **표시 필터일 뿐 조회 축이 아니다** — LS 해외 차트 TR 에는 세션 파라미터가 없고
// `exchcd` 도 81/82 두 값뿐이라, 세션은 현지 시각 창으로만 갈린다.
func normalizeOverseasChartSession(raw string) string {
	code, ok := ussession.Parse(raw)
	if !ok {
		return "all"
	}
	return string(code)
}

// parseOverseasChartLimit: 반환 봉 수 상한. 기본값은 **주기 계열마다 다르다** —
// 일봉 계열은 스토어 깊이를 자르지 않을 만큼 크고(20,000), 분봉은 종전 3,000 이다.
//
// 요청이 명시하면 그 값이 이긴다. 코어엔진도 같은 기본값을 쓰므로 어느 쪽이
// 먼저 잘라도 결과가 같다.
func parseOverseasChartLimit(raw string, minute bool) int {
	def := overseasChartDailyDefaultLimit
	if minute {
		def = overseasChartMinuteDefaultLimit
	}
	n, err := strconv.Atoi(strings.TrimSpace(raw))
	if err != nil || n <= 0 {
		return def
	}
	if n > overseasChartMaxLimit {
		return overseasChartMaxLimit
	}
	return n
}

// overseasChartMinuteRowsPerDay: LS 가 한 거래일에 공급하는 N분봉 행수 추정.
// 공급 구간은 ET 20:00~18:00 = 22시간 = 1,320분이다(`g3203OutBlock` 실측
// s_time=200000 / e_time=180000). 코어엔진 `minute_rows_per_trading_day` 와 같은 값.
func overseasChartMinuteRowsPerDay(ncnt int) int {
	if ncnt < 1 {
		ncnt = 1
	}
	if rows := 1320 / ncnt; rows > 0 {
		return rows
	}
	return 1
}

// overseasChartMinuteDayCap: 분봉 조회 거래일 **상한**. 주기마다 다르다.
//
// 종전에는 주기와 무관하게 5였다. 그 값은 1분봉 기준(하루 1,320행)으로 잡힌
// 것이라 굵은 주기에 그대로 쓰면 240분봉이 6봉, 120분봉이 11봉, 60분봉이 22봉으로
// 붕괴한다(실측 2026-08-07 AAPL/NAS) — MA20/MA60/볼린저/RSI14 가 전부 null 이 되고,
// 종전 KIS 경로(NREC=120 → 100봉)보다 짧아지는 회귀다.
//
// 굵은 주기는 한 페이지(500행)에 수백 봉이 들어오므로 넓혀도 LS 콜이 늘지 않는다.
// 코어엔진 `max_minute_days` 와 **같은 산식**이어야 게이트웨이가 코어엔진보다
// 먼저 잘라 버리는 일이 없다.
func overseasChartMinuteDayCap(ncnt int) int {
	cap := 450 / overseasChartMinuteRowsPerDay(ncnt)
	if cap < 5 {
		return 5
	}
	return cap
}

// overseasChartMinuteNcnt: 정규화된 분봉 주기("240m")에서 분 수를 뽑는다.
func overseasChartMinuteNcnt(period string) int {
	n, err := strconv.Atoi(strings.TrimSuffix(period, "m"))
	if err != nil || n < 1 {
		return 1
	}
	return n
}

// parseOverseasChartDays: 조회 일수. 분봉은 최근 거래일 수(주기별 상한 —
// `overseasChartMinuteDayCap`), 일봉 계열은 며칠 전까지.
//
// **기본값은 두 계열 모두 비운다**(0 = 안 싣는다). 폭 산식이 게이트웨이와 코어엔진
// 두 벌이 되면 갈라지기 때문이고, 분봉은 종전부터 그랬다.
//
// 일봉 계열 기본값을 1200 에서 뺀 것이 이번 회귀 수정이다. 코어엔진은 `days` 를
// **스토어 읽기 하한으로도** 쓰는데, 여기서 1200 을 실어 보내는 한 코어엔진은
// "요청자가 폭을 지정하지 않았다"를 볼 수 없다. 그 1,200일이 39.4개월이라
// 월봉 스토어 188행(2011-01~)이 41봉(2023-04~)으로 잘려 나갔다(실측 2026-08-09
// AAPL M). 미지정을 그대로 흘려보내면 코어엔진이 스토어 전량을 주고, 스토어가
// 없으면 종전과 **같은 페이지 수**로 LS 를 조회한다.
func parseOverseasChartDays(raw string, minute bool, period string) int {
	def, max := 0, 20000
	if minute {
		max = overseasChartMinuteDayCap(overseasChartMinuteNcnt(period))
	}
	n, err := strconv.Atoi(strings.TrimSpace(raw))
	if err != nil || n <= 0 {
		return def
	}
	if n > max {
		return max
	}
	return n
}

// buildOverseasChartEngineURL: 코어엔진 질의 URL.
//
// `exchcd` 가 빈 문자열이면 **파라미터 자체를 싣지 않는다** — 코어엔진이 그것을
// "요청이 거래소를 지정하지 않았다"로 읽고 심볼→거래소 해석을 한다. `exchange=`
// 로 빈 값을 실어도 같은 뜻이지만, 안 싣는 쪽이 URL 만 봐도 의도가 분명하다.
type overseasChartRequestOptions struct {
	Validation   string
	View         string
	IncludeToday string
	// UC is D-only; AX opts D/W/M/Y into a display-only extension.
	Forming         string
	ListingExchange string
	FormingClientID string
}

func buildOverseasChartEngineURL(engine, symbol, exchcd, period, session string, days, limit int, to string, optional ...overseasChartRequestOptions) string {
	u := strings.TrimRight(engine, "/") + "/api/ls/overseas/candles/" + url.PathEscape(symbol) +
		"?period=" + url.QueryEscape(period) +
		"&session=" + url.QueryEscape(session)
	if exchcd != "" {
		u += "&exchange=" + url.QueryEscape(exchcd)
	}
	// days<=0 = "요청자가 폭을 지정하지 않았다". 0 을 실어 보내면 코어엔진이 그것을
	// 값으로 받아 주기별 기본 폭(`default_minute_days`)을 못 쓴다.
	if days > 0 {
		u += "&days=" + strconv.Itoa(days)
	}
	u += "&limit=" + strconv.Itoa(limit)
	if to != "" {
		u += "&to=" + url.QueryEscape(to)
	}
	if len(optional) > 0 {
		if optional[0].Validation != "" {
			u += "&validation=" + url.QueryEscape(optional[0].Validation)
		}
		if optional[0].View != "" {
			u += "&view=" + url.QueryEscape(optional[0].View)
		}
		if optional[0].IncludeToday != "" {
			u += "&include_today=" + url.QueryEscape(optional[0].IncludeToday)
		}
		if optional[0].Forming != "" {
			u += "&forming=" + url.QueryEscape(optional[0].Forming)
		}
		if optional[0].ListingExchange != "" {
			u += "&listing_exchange=" + url.QueryEscape(optional[0].ListingExchange)
		}
		if optional[0].FormingClientID != "" {
			u += "&forming_client_id=" + url.QueryEscape(optional[0].FormingClientID)
		}
	}
	return u
}

// N15-R3-2 D forming capability. The UI activates the display only when the
// core block carries overseasSessionFormingContract AND this gateway stamps
// the same value with served_at (end-to-end capability). An old core yields
// an explicit unavailable block; an old gateway yields no block at all.
const (
	overseasSessionFormingRequestToken = "uc2_v1"
	overseasSessionFormingRenewToken   = "uc4_renew_v1"
	overseasSessionFormingContract     = "uc2_session_forming_v1"
)

// overseasSessionFormingFields is the approved minimal response shape. It is
// the same key set as the core's identity-less failure envelope
// (core-engine-rust us_forming_response.rs `failure`) and the UI decoder's
// SESSION_FORMING_FIELDS; tests pin all three to this list.
var overseasSessionFormingFields = []string{
	"contract", "schema_version", "identity", "identity_key", "discard_previous", "as_of",
	"active_session", "session_state", "trading_date", "next_boundary_ts", "attachment",
	"forming_bar", "state", "reason", "bar_kind", "price_basis", "window_start", "window_end",
	"observed_one_minute_count", "verified_no_trade_count", "required_prefix_count",
	"evidence_generation", "data_as_of", "data_as_of_reason", "observed_at", "valid_until",
	"retry_at", "calendar_generation", "slot_generation", "diagnostics",
	// N15-R3-3: source TR (g3203 own feed / g3204 provider D) and the dated
	// supply-policy statement. The gateway passes it through untouched.
	"supply",
}

// overseasSessionFormingUnavailable: identity-less replacement. It discards
// any previous F on the client (never a merge target). Every minimal field is
// present; unknown values are explicit nulls.
func overseasSessionFormingUnavailable(reason string, now time.Time) map[string]any {
	retry := now.Add(overseasSessionFormingFailureTTL).Unix()
	block := make(map[string]any, len(overseasSessionFormingFields))
	for _, field := range overseasSessionFormingFields {
		block[field] = nil
	}
	block["contract"] = overseasSessionFormingContract
	block["schema_version"] = 1
	block["discard_previous"] = true
	block["as_of"] = now.Unix()
	block["attachment"] = "identity_unavailable"
	block["state"] = "unavailable"
	block["reason"] = reason
	block["data_as_of_reason"] = "identity_unavailable"
	block["valid_until"] = retry
	block["retry_at"] = retry
	return block
}

// overseasSessionFormingFailureTTL matches the core's identity-less block.
const overseasSessionFormingFailureTTL = 30 * time.Second

// overseasSessionFormingFresh: a cached F may be served fresh only strictly
// before its server valid_until. The base cache tier itself is unchanged.
func overseasSessionFormingFresh(block any, now time.Time) bool {
	deadline, ok := overseasSessionFormingValidUntil(block)
	return ok && now.Before(deadline)
}

// overseasSessionFormingFromCore decodes the core block without trusting an
// unknown contract. Missing/mismatched/invalid blocks never pass through.
func overseasSessionFormingFromCore(raw json.RawMessage, now time.Time) map[string]any {
	trimmed := bytes.TrimSpace(raw)
	if len(trimmed) == 0 || string(trimmed) == "null" {
		return overseasSessionFormingUnavailable("core_capability_missing", now)
	}
	var block map[string]any
	if json.Unmarshal(trimmed, &block) != nil {
		return overseasSessionFormingUnavailable("core_block_invalid", now)
	}
	if block["contract"] != overseasSessionFormingContract {
		return overseasSessionFormingUnavailable("core_contract_mismatch", now)
	}
	if _, ok := overseasSessionFormingValidUntil(block); !ok {
		return overseasSessionFormingUnavailable("core_block_invalid", now)
	}
	return block
}

// overseasSessionFormingValidUntil reads the server-issued F deadline.
func overseasSessionFormingValidUntil(block any) (time.Time, bool) {
	m, ok := block.(map[string]any)
	if !ok {
		return time.Time{}, false
	}
	switch value := m["valid_until"].(type) {
	case float64:
		return time.Unix(int64(value), 0), true
	case int64:
		return time.Unix(value, 0), true
	case int:
		return time.Unix(int64(value), 0), true
	}
	return time.Time{}, false
}

// overseasSessionFormingAtServe stamps the end-to-end capability and the
// serve time on a copy (cache entries stay immutable). At or after the
// server's valid_until the F value is withdrawn on every path: fresh hit,
// stale fallback and delayed success. The UI derives its local lifetime from
// valid_until - served_at, so browser clock skew cannot extend or shorten it.
func overseasSessionFormingAtServe(block any, now time.Time) any {
	m, ok := block.(map[string]any)
	if !ok {
		return block
	}
	out := make(map[string]any, len(m)+2)
	for k, v := range m {
		out[k] = v
	}
	out["served_at"] = now.Unix()
	// Millisecond serve instant: the UI subtracts it from valid_until, so the
	// floored served_at alone would add up to 999 ms of lifetime (R32-01).
	out["served_at_ms"] = now.UnixMilli()
	if overseasAXBlock(m) {
		return overseasAXAtServe(out, now)
	}
	out["gateway_contract"] = overseasSessionFormingContract
	if deadline, ok := overseasSessionFormingValidUntil(m); !ok || !now.Before(deadline) {
		out["forming_bar"] = nil
		out["data_as_of"] = nil
		if m["identity"] != nil {
			out["state"] = "stale"
			out["reason"] = "authority_expired"
			out["data_as_of_reason"] = "authority_expired"
		}
	}
	return out
}

// fetchOverseasChart: 코어엔진에서 LS 해외 차트를 받아 온다. 두 번째 반환값은
// **실패 사유**다 — 비어 있지 않으면 봉이 없더라도 "데이터 없음"이 아니라 "가져오다
// 실패"라는 뜻이며, 호출부가 그대로 응답에 실어야 한다.
func fetchOverseasChart(d *Deps, symbol, exchcd, period, session string, days, limit int, to string, optional ...overseasChartRequestOptions) (*overseasChartEngineResponse, string) {
	if d.RustEngine == "" {
		return nil, "core-engine 미설정(RUST_ENGINE_URL)"
	}
	reqURL := buildOverseasChartEngineURL(d.RustEngine, symbol, exchcd, period, session, days, limit, to, optional...)
	req, err := http.NewRequest(http.MethodGet, reqURL, nil)
	if err != nil {
		return nil, "요청 생성 실패: " + err.Error()
	}
	resp, err := httpClientFactory(overseasChartEngineTimeout).Do(req)
	if err != nil {
		return nil, "코어엔진 응답 실패: " + err.Error()
	}
	defer resp.Body.Close()
	body, readErr := io.ReadAll(resp.Body)
	if readErr != nil {
		return nil, "코어엔진 본문 읽기 실패: " + readErr.Error()
	}
	if resp.StatusCode < http.StatusOK || resp.StatusCode >= http.StatusMultipleChoices {
		// 코어엔진은 LS 실패를 502 + {"error": "..."} 로 준다. 그 사유를 삼키지 않고
		// 그대로 올린다 — "LS 예산 초과"와 "종목 없음"은 화면이 달리 말해야 한다.
		var errBody struct {
			Error string `json:"error"`
		}
		if json.Unmarshal(body, &errBody) == nil && strings.TrimSpace(errBody.Error) != "" {
			return nil, "코어엔진 HTTP " + strconv.Itoa(resp.StatusCode) + ": " + errBody.Error
		}
		return nil, "코어엔진 HTTP " + strconv.Itoa(resp.StatusCode)
	}
	body, transport, extractErr := intraday.Extract(body)
	if extractErr != nil {
		return nil, "코어엔진 응답 파싱 실패"
	}
	var decoded overseasChartEngineResponse
	if err := json.Unmarshal(body, &decoded); err != nil {
		return nil, "코어엔진 응답 파싱 실패: " + err.Error()
	}
	want := intraday.Object{"symbol": symbol, "market": "US", "source_period": period}
	if session != "all" && session != "" {
		want["venue"] = session
	}
	decoded.Intraday = transport.CheckIdentity(want)
	return &decoded, ""
}

// overseasChartProvenance: "이 구간이 어디서 왔는가"를 한 덩어리로 정규화한다.
//
// 원문 `source`("live" / "store" / "store+live" …)는 최상위에 그대로 두고,
// 여기서는 **화면이 문자열 매칭을 하지 않아도 되는** 거친 분류만 만든다.
//
// 규칙: 코어엔진이 행수를 보고했으면 그 수로 판정하고, 안 했으면 `source` 가
// **스스로 말한 것**만 읽는다. 어느 쪽으로도 근거가 없으면 `"unknown"` 이다 —
// 여기서 "ls" 라고 채워 넣으면 스토어에서 온 봉을 LS 라고 말하게 된다
// (`bar_labeling` 을 지어내지 않는 것과 같은 규율).
//
// `kind` 의 어휘는 `store` | `store+ls` | `ls` | `empty` | `unknown` 다섯 개로
// 고정한다. 코어엔진 원문은 라이브 레그를 `live` 로 부르지만(`store+live`),
// 원문은 `source`/`provenance.source` 에 그대로 남으므로 정보 손실은 없다 —
// 화면이 분기할 어휘를 하나로 고정하는 쪽이 문자열 매칭보다 안전하다.
func overseasChartProvenance(res *overseasChartEngineResponse) (fiber.Map, bool) {
	reported := res.StoreRows != nil || res.LiveRows != nil
	kind := "unknown"
	if reported {
		store, live := 0, 0
		if res.StoreRows != nil {
			store = *res.StoreRows
		}
		if res.LiveRows != nil {
			live = *res.LiveRows
		}
		switch {
		case store > 0 && live > 0:
			kind = "store+ls"
		case store > 0:
			kind = "store"
		case live > 0:
			kind = "ls"
		default:
			// 두 레그 모두 0행 — 실패가 아니라 "그 구간에 봉이 없다"이며,
			// 사유는 최상위 `empty_reason` 이 말한다.
			kind = "empty"
		}
	} else {
		// 코어엔진이 실제로 쓰는 값: "store+live" | "store" | "live" | "ls_g3204".
		// 라이브 레그를 "live" 로도 "ls" 로도 쓰므로 둘 다 읽는다.
		src := strings.ToLower(strings.TrimSpace(res.Source))
		hasStore := strings.Contains(src, "store")
		hasLs := strings.Contains(src, "ls") || strings.Contains(src, "live")
		switch {
		case hasStore && hasLs:
			kind = "store+ls"
		case hasStore:
			kind = "store"
		case hasLs:
			kind = "ls"
		}
	}
	out := fiber.Map{
		"kind": kind,
		// reported=false 는 "코어엔진에 아직 스토어 레그가 없다"는 뜻이다.
		// 그 상태에서 store_rows 를 0 으로 보내면 화면이 "스토어가 비었다"로
		// 오독한다 — 그래서 필드 자체를 빼고 이 불리언으로 구분한다.
		"reported": reported,
		"source":   res.Source,
	}
	return out, reported
}

// overseasChartObjectOrEmpty: 원문 통과 객체 필드를 항상 **객체**로 만든다.
//
// 없거나 JSON `null` 이면 빈 객체다 — 프론트가 `.from`/`.code` 접근 전에 존재
// 검사를 반복하지 않게 하려는 것이다. `json.RawMessage` 로 받은 null 은 "null"
// 4바이트라 길이 검사만으로는 안 걸린다(코어엔진은 스토어를 안 썼을 때
// `store_coverage: null` 을 보낸다).
func overseasChartObjectOrEmpty(raw json.RawMessage) json.RawMessage {
	trimmed := bytes.TrimSpace(raw)
	if len(trimmed) == 0 || string(trimmed) == "null" {
		return json.RawMessage("{}")
	}
	return raw
}

// renderOverseasChartPayload: 코어엔진 응답 → 게이트웨이 응답 본문.
func renderOverseasChartPayload(res *overseasChartEngineResponse) fiber.Map {
	candles := make([]overseasChartCandle, 0, len(res.Candles))
	for _, c := range res.Candles {
		candles = append(candles, overseasChartCandle{
			Ts: c.Ts, LocalDate: c.LocalDate, LocalTime: c.LocalTime,
			TsEnd: c.TsEnd, LocalDateEnd: c.LocalDateEnd, LocalTimeEnd: c.LocalTimeEnd,
			TradingDate: c.TradingDate, Session: c.Session,
			O: c.Open, H: c.High, L: c.Low, C: c.Close, V: c.Volume, Amount: c.Amount,
			Origin: c.Origin, Finality: c.Finality, CaptureCoverage: c.CaptureCoverage,
		})
	}
	counts := res.SessionCounts
	if counts == nil {
		counts = map[string]int{}
	}
	windows := res.SessionWindows
	if len(windows) == 0 {
		windows = json.RawMessage("[]")
	}
	// 객체 필드는 없으면 null 이 아니라 빈 객체로 — 프론트가 `.code` 접근 전에
	// 매번 존재 검사를 하지 않아도 되게 한다(빈 객체면 값이 undefined 로 떨어진다).
	nowSession := overseasChartObjectOrEmpty(res.NowSession)
	daytimeSource := overseasChartObjectOrEmpty(res.DaytimeWindowSource)
	barLabeling := res.BarLabeling
	if barLabeling == "" {
		// 코어엔진이 구버전이면 규약을 **주장하지 않는다**. "interval_start" 로
		// 채워 넣으면 끝 라벨 봉을 시작 라벨이라고 말하는 셈이 된다.
		barLabeling = "unknown"
	}
	provenance, reported := overseasChartProvenance(res)
	// 스토어가 덮은 구간. 코어엔진은 스토어를 안 썼을 때 JSON `null` 을 보낸다.
	storeCoverage := overseasChartObjectOrEmpty(res.StoreCoverage)
	payload := fiber.Map{
		"persistence_coverage": normalizePersistenceCoverage(res.PersistenceCoverage),
		// 원문 출처 문자열. 코어엔진이 스토어 레그를 붙이면 여기가
		// "store"/"store+ls_g3203" 등으로 바뀌고, 게이트웨이는 그걸 **그대로**
		// 흘린다(정규화된 분류는 아래 provenance.kind).
		"source":   res.Source,
		"tr":       res.TR,
		"gubun":    res.Gubun,
		"symbol":   res.Symbol,
		"exchange": res.Exchange,
		"exchcd":   res.ExchCD,
		// 거래소 축의 근거. 구버전 코어엔진이면 빈 문자열이 아니라 `unknown` 을
		// 실어, "축을 어떻게 정했는지 모른다"와 "필드가 아예 없다"를 구분한다
		// (bar_labeling 과 같은 규율 — 모르는 것을 그럴듯하게 채우지 않는다).
		"exchange_source": overseasChartExchangeSourceOrUnknown(res.ExchangeSource),
		"keysymbol":       res.KeySymbol,
		"period":          res.Period,
		// 현지 벽시계의 타임존. 프론트는 이 값을 보고 "봉의 local_time 이 어느 존인지"를
		// 추측하지 않아도 된다.
		"timezone": res.Timezone,
		"session":  res.Session,
		// 세션 시간표는 contracts/us-session-contract.json 계약본이 정본이고
		// 코어엔진 us_session.rs 가 그 사본이다. 여기서는 원문 통과만 한다 —
		// 게이트웨이가 두 번째 벌을 만들면 그 순간 갈라진다.
		"session_windows": windows,
		"session_note":    res.SessionNote,
		// 서버가 같은 판정기로 찍은 "지금" 세션. 화면이 어느 탭이 라이브인지
		// 다시 계산하지 않게 한다 — 세션 탭이 표시 전용에 머무르지 않으려면 필요하다.
		"now_session": nowSession,
		// 봉 라벨 규약. 이 필드가 없으면 다음 소비자가 또 "시작이냐 끝이냐"를 추측한다.
		"bar_labeling":      barLabeling,
		"bar_labeling_note": res.BarLabelingNote,
		"session_counts":    counts,
		"session_unlabeled": res.SessionUnlabeled,
		// 버킷 격자가 세션 경계를 나누는가(주기 크기가 아니다). 1·3·5·15·30분은 참,
		// 4·7·45·60분은 09:30 을 봉 한가운데 두므로 거짓이다.
		"session_exact":       res.SessionExact,
		"session_exact_basis": res.SessionExactBasis,
		// LS OutBlock 헤더 — 미장 세션 시간표 TR 이 없는 대신 그 종목·그 날의 장 운영
		// 구간이 여기 실려 온다(조기폐장 감지 등의 부분 대체재).
		"market_open_local":  res.MarketOpenLocal,
		"market_close_local": res.MarketCloseLocal,
		// 주간거래 창의 출처 + KIS BAQ 와의 한 시간 차이. 화면이 "20:00 ET~ ·
		// 주문 10:00 KST~" 를 근거 있게 말할 수 있어야 한다.
		"daytime_window_source": daytimeSource,
		"market_hours_note":     res.MarketHoursNote,
		"timediff":              res.TimeDiff,
		"ls_pages":              res.LsPages,
		"truncated":             res.Truncated,
		// 왜 잘렸는가. 빈 문자열이면 안 잘렸다는 뜻이고, 스토어 히트 응답은 항상
		// 비어 있다 — 디스크 읽기에는 LS 페이지 상한이 걸리지 않는다.
		"truncated_reason": res.TruncatedReason,
		"stale":            res.Stale,
		"local_date_basis": res.LocalDateBasis,
		"count":            len(candles),
		"total_count":      res.TotalCount,
		"error":            res.Error,
		"empty_reason":     res.EmptyReason,
		"empty_kind":       res.EmptyKind,
		// 출처 고지 — "이 구간이 어디서 왔는지" 사용자가 알 수 있어야 한다.
		// `provenance.reported=false` 면 코어엔진에 아직 스토어 레그가 없다는 뜻이고,
		// 그때는 store_rows/live_rows 키 자체가 응답에 없다.
		"provenance":     provenance,
		"store_coverage": storeCoverage,
		// 오늘(진행 중 거래일) 봉을 붙였는가. 확정봉만 필요한 소비자의 판단 근거.
		"include_today": res.IncludeToday,
		// **과거는 스토어에서 나왔는데 오늘 봉만 실패**했을 때의 사유.
		// 이걸 삼키면 화면이 "어제까지만 그려진 차트"를 정상으로 읽는다 —
		// 전체 실패(`error`)와 부분 실패는 다른 사실이고 다르게 보여야 한다.
		"live_error":             res.LiveError,
		"current_bar_state":      res.CurrentBarState,
		"current_bar_ts":         res.CurrentBarTs,
		"expected_bucket":        res.ExpectedBucket,
		"state_as_of":            res.StateAsOf,
		"retry_at":               res.RetryAt,
		"current_bar_source":     res.CurrentBarSource,
		"trading_date":           res.TradingDate,
		"expected_source_axis":   res.ExpectedSourceAxis,
		"live_leg_outcome":       res.LiveLegOutcome,
		"live_leg_rows":          res.LiveLegRows,
		"skipped_reason":         res.SkippedReason,
		"provider_error_class":   res.ProviderErrorClass,
		"provider_error_message": res.ProviderErrorMessage,
		"current_bar_finality":   res.CurrentBarFinality,
		"provider_finality":      normalizeProviderFinality(res.ProviderFinality),
		"provider_captured_at": func() any {
			if strings.TrimSpace(res.ProviderCapturedAt) == "" {
				return nil
			}
			return res.ProviderCapturedAt
		}(),
		"current_bar_capture_coverage": res.CurrentBarCoverage,
		"candles":                      candles,
	}
	if len(bytes.TrimSpace(res.PeriodSeed)) > 0 && string(bytes.TrimSpace(res.PeriodSeed)) != "null" {
		payload["period_seed"] = res.PeriodSeed
	} else {
		payload["period_seed"] = nil
	}
	if reported {
		store, live := 0, 0
		if res.StoreRows != nil {
			store = *res.StoreRows
		}
		if res.LiveRows != nil {
			live = *res.LiveRows
		}
		payload["store_rows"] = store
		payload["live_rows"] = live
	}
	// 봉 수 상한 고지. 구버전 코어엔진은 이 필드를 안 보내므로 그때는 **주장하지
	// 않는다** — `limit_truncated:false` 를 지어내면 "가진 것 전부"라는 거짓 보증이
	// 된다(bar_labeling 을 지어내지 않는 것과 같은 규율).
	if res.Limit != nil {
		payload["limit"] = *res.Limit
	}
	if res.LimitTruncated != nil {
		payload["limit_truncated"] = *res.LimitTruncated
	}
	intraday.Attach(payload, res.Intraday)
	if len(bytes.TrimSpace(res.DeskChart)) > 0 && string(bytes.TrimSpace(res.DeskChart)) != "null" {
		payload["desk_chart"] = res.DeskChart
		if len(res.ChartObservation) > 0 {
			payload["chart_observation"] = res.ChartObservation
		}
	}
	return payload
}

// overseasChartWithCacheMeta: 응답에 캐시 등급 블록을 붙인다.
//
// `hit` 은 이 응답이 게이트웨이 캐시에서 나왔는지, `age_sec` 은 그 본문이 만들어진
// 뒤 흐른 초다. 등급제 TTL 이 실제로 먹는지 배포 후에 **응답만 보고** 확인할 수
// 있어야 해서 싣는다(요구 2의 수치를 현장에서 대조하는 수단).
//
// 캐시에 들어간 payload 의 nested map 을 **제자리에서 고치지 않는다** —
// `cloneMarketPayload` 는 얕은 복사라 nested map 을 건드리면 캐시 원본이 오염돼
// 다음 요청이 남의 age 를 본다.
// N17: one response-owned downgrade covers delayed success, cache hit and stale
// failure. Keep acquisition facts/rows/raw cache entries; never relabel expired
// current authority as fresh or manufacture a provider failure.
func overseasChartWithCacheMeta(payload fiber.Map, hit bool, now, expiresAt time.Time) fiber.Map {
	out := cloneMarketPayload(payload)
	meta := fiber.Map{}
	if stored, ok := payload["cache"].(fiber.Map); ok {
		for k, v := range stored {
			meta[k] = v
		}
	}
	meta["hit"] = hit
	age := 0
	if storedAt, ok := meta["stored_at"].(int64); ok && storedAt > 0 {
		if delta := now.Unix() - storedAt; delta > 0 {
			age = int(delta)
		}
	}
	meta["age_sec"] = age
	remaining := expiresAt.Sub(now)
	if remaining < 0 {
		remaining = 0
	}
	meta["expires_at"] = expiresAt.Unix()
	meta["client_ttl_sec"] = int(remaining.Seconds())
	out["cache"] = meta
	if block, ok := out["session_forming"]; ok {
		out["session_forming"] = overseasSessionFormingAtServe(block, now)
	}
	if !now.Before(expiresAt) {
		out["stale"] = true
		out["current_bar_state"] = "missing_retryable"
		out["current_bar_finality"] = nil
		out["provider_finality"] = "unknown"
		out["current_bar_capture_coverage"] = nil
		out["current_bar_ts"] = nil
		out["expected_bucket"] = ""
		out["stale_reason"] = overseasChartAppendReason(out["stale_reason"], "cache_authority_expired")
		meta["reason"] = overseasChartAppendReason(meta["reason"], "cache_authority_expired")
		intraday.Attach(out, intraday.Unavailable("cache_authority_expired"))
		if desk, ok := out["desk_chart"]; ok {
			out["desk_chart"] = overseasDeskChartExpired(desk)
		}
	}
	return out
}

// Expiry withdraws only current-use authority. Historical observation bytes
// and their generations remain available for audit and display.
func overseasDeskChartExpired(raw any) any {
	var encoded []byte
	switch value := raw.(type) {
	case json.RawMessage:
		encoded = value
	case []byte:
		encoded = value
	default:
		var err error
		encoded, err = json.Marshal(value)
		if err != nil {
			return raw
		}
	}
	var envelope map[string]any
	if json.Unmarshal(encoded, &envelope) != nil {
		return raw
	}
	envelope["state"] = "stale"
	envelope["reason"] = "authority_expired"
	envelope["forming"] = nil
	envelope["api_observation"] = nil
	next, err := json.Marshal(envelope)
	if err != nil {
		return raw
	}
	return json.RawMessage(next)
}

func overseasChartAppendReason(existing any, reason string) string {
	prior, _ := existing.(string)
	if prior == "" {
		return reason
	}
	if strings.Contains(prior, reason) {
		return prior
	}
	return prior + " · " + reason
}

// overseasChartCacheBlock: 캐시 등급을 응답 블록으로.
//
// `client_ttl_sec` 은 **프론트에 주는 권고값**이다. 종전에 3중 캐시(프론트 45초 /
// 게이트웨이 30초 / 코어엔진 45초)가 전부 폴 주기(60초)보다 짧아 폴마다 사슬
// 끝까지 갔는데, 바깥 층이 "지금 이 응답이 앞으로 변할 수 있는가"를 몰라서 생긴
// 일이다. 이 값을 캐시 TTL 겸 폴 간격 하한으로 쓰면 정지/확정 구간에서 폴 자체가
// 멈춘다 — 그게 낭비가 실제로 사라지는 지점이다.
func overseasChartCacheBlock(plan overseasChartCachePlan, now time.Time) fiber.Map {
	expiresAt := now.Add(plan.TTL)
	return fiber.Map{
		"tier":           plan.Tier,
		"ttl_sec":        int(plan.TTL.Seconds()),
		"stale_sec":      int(plan.Stale.Seconds()),
		"client_ttl_sec": int(plan.TTL.Seconds()),
		"expires_at":     expiresAt.Unix(),
		"reason":         plan.Reason,
		"stored_at":      now.Unix(),
	}
}

// RegisterOverseasChart wires GET /api/markets/overseas/candles/:symbol.
// 추가 전용 경로다 — 기존 KIS 해외 차트 라우트는 그대로 살아 있다.
func RegisterOverseasChart(g fiber.Router, d *Deps) {
	g.Get("/candles/:symbol", overseasChartCandles(d))
}

// overseasChartCandles: LS 해외주식 차트(분/일주월년). 오름차순
// `{ts,local_date,local_time,session,o,h,l,c,v,amount}`.
func overseasChartCandles(d *Deps) fiber.Handler {
	return func(c *fiber.Ctx) error {
		symbol := strings.ToUpper(strings.TrimSpace(c.Params("symbol")))
		if symbol == "" || len(symbol) > 16 {
			return errJSON(c, fiber.StatusBadRequest, "overseas symbol required (1~16자)")
		}
		view := strings.TrimSpace(c.Query("view"))
		if view != "" && view != "desk_all_sessions_v1" {
			return errJSON(c, fiber.StatusBadRequest, "unsupported chart view")
		}
		exchcd := normalizeOverseasChartExchange(c.Query("exchange"))
		period := normalizeOverseasChartPeriod(c.Query("period", "1m"))
		session := normalizeOverseasChartSession(c.Query("session"))
		minute := isOverseasChartMinutePeriod(period)
		if view == "desk_all_sessions_v1" {
			if !minute {
				return errJSON(c, fiber.StatusBadRequest, "desk_all_sessions_v1 is minute-only")
			}
			actualExchange, ok := normalizeDeskChartExchange(c.Query("exchange"))
			if !ok {
				return errJSON(c, fiber.StatusBadRequest, "desk chart requires actual NAS/NYS/AMS exchange")
			}
			if strings.ToLower(strings.TrimSpace(c.Query("session"))) != "all" {
				return errJSON(c, fiber.StatusBadRequest, "desk chart requires session=all")
			}
			// Preserve AMS as the selected listing identity even though LS transport
			// later maps NYS/AMS onto the shared 81 axis.
			exchcd = actualExchange
			session = "all"
		}
		days := parseOverseasChartDays(c.Query("days"), minute, period)
		limit := parseOverseasChartLimit(c.Query("limit"), minute)
		to := strings.TrimSpace(c.Query("to"))
		includeToday := normalizeOverseasIncludeToday(c.Query("include_today"))
		// UC remains D-only. Only the AX capability widens this to W/M/Y.
		validation := strings.TrimSpace(c.Query("validation"))
		if validation != "" && validation != "reconnect" && validation != "session_transition" && validation != "periodic" {
			return c.Status(400).JSON(fiber.Map{"error": "invalid_validation_intent"})
		}
		forming := strings.TrimSpace(c.Query("forming"))
		axRequested := overseasAXToken(forming) && view == "" && !minute
		axRenewal := axRequested && forming == overseasAXRenewToken
		formingRequested := forming != "" && view == "" && (period == "D" || axRequested)
		clientID := c.Query("forming_client_id")
		listing, listingOK := normalizeDeskChartExchange(c.Query("exchange"))

		now := overseasChartNow()
		// 미지정(`""`)은 캐시 키에서 `auto` 라는 **자기 이름**을 갖는다. 81/82 중
		// 하나로 접어 넣으면 "코어엔진이 해석한 축"과 "요청이 지정한 축"이 같은
		// 엔트리를 공유해, 한쪽 결과가 다른 쪽으로 새어 나간다.
		exchcdKey := exchcd
		if exchcdKey == "" {
			exchcdKey = overseasChartExchangeAuto
		}
		// `days=0` = "요청자가 폭을 지정하지 않았다". 키에서도 `auto` 라는 자기
		// 이름을 준다 — `0` 으로 두면 다음 사람이 그것을 값으로 읽는다.
		daysKey := "auto"
		if days > 0 {
			daysKey = strconv.Itoa(days)
		}
		keyParts := []string{
			"ls-overseas-chart", overseasChartPayloadVersion, exchcdKey, symbol, period, session,
			daysKey, strconv.Itoa(limit), to, view, includeToday,
		}
		queryCacheKey := ""
		if formingRequested {
			// The contract version is part of the key: a rollback/roll-forward
			// never reads an F entry of another contract, and the listing
			// (NYS vs AMS share LS axis 81) keeps authority labels apart.
			listingKey := "unresolved"
			if listingOK {
				listingKey = listing
			}
			formingKeyIndex := len(keyParts)
			keyParts = append(keyParts, "forming="+forming, overseasSessionFormingContract, listingKey)
			if axRequested {
				keyParts = append(keyParts, overseasAXGatewayVersion, overseasAXContract, "capability="+overseasAXContract, "client="+url.QueryEscape(clientID))
				if axRenewal {
					queryParts := append([]string(nil), keyParts...)
					queryParts[formingKeyIndex] = "forming=" + overseasAXContract
					queryCacheKey = marketCacheKey(queryParts...)
				}
			}
		}
		cacheKey := marketCacheKey(keyParts...)
		var renewalBase marketCacheEntry
		if axRenewal {
			// Snapshot for withdrawal only; renewal still never serves base data
			// from the gateway or fetches provider evidence.
			renewalBase, _ = loadOverseasFormingCache(queryCacheKey, true)
		}
		if !axRequested {
			if entry, ok := loadOverseasChartCache(cacheKey, false); ok &&
				(validation == "") && forming != overseasSessionFormingRenewToken &&
				(!formingRequested || overseasSessionFormingFresh(entry.payload["session_forming"], overseasChartNow())) {
				return intradayJSON(c, overseasChartWithCacheMeta(entry.payload, true, overseasChartNow(), entry.expiresAt))
			}
		}

		options := overseasChartRequestOptions{Validation: validation}
		if view != "" {
			options.View = view
			options.IncludeToday = includeToday
		}
		if formingRequested {
			options.Forming = forming
			options.IncludeToday = includeToday
			if axRequested {
				options.FormingClientID = clientID
			}
			if listingOK {
				options.ListingExchange = listing
			}
		}
		res, fetchErr := fetchOverseasChart(d, symbol, exchcd, period, session, days, limit, to, options)
		if fetchErr != "" {
			// stale 폴백 — 사유를 덧붙여 내준다. 조용히 신선한 척하지 않는다.
			// 등급제 덕에 `settled` 는 7일, `closed` 는 48시간까지 유예가 있어
			// 주말·야간 코어엔진 재기동 중에도 과거 구간 차트가 살아남는다.
			if !axRenewal {
				if entry, ok := loadOverseasFormingCache(cacheKey, axRequested); ok {
					payload := overseasChartWithCacheMeta(entry.payload, true, overseasChartNow(), entry.expiresAt)
					payload["stale"] = true
					payload["error"] = overseasChartAppendReason(payload["error"], fetchErr)
					return intradayJSON(c, payload)
				}
			}
			// 캐시도 없으면 **빈 배열 + 사유**. 사유 없는 빈 배열은 프론트가
			// "이 세션엔 봉이 없다"로 오독해 다른 세션으로 폴백한다(CLAUDE.md 11).
			failure := fiber.Map{
				"source":   "ls-overseas-chart",
				"symbol":   symbol,
				"exchange": exchcd,
				"exchcd":   exchcd,
				// 거래소 축의 근거. 미지정이면 코어엔진까지 못 갔으니 해석도
				// 없었다는 뜻이라 `unresolved` 다 — 82 라고 적으면 거짓말이 된다.
				"exchange_source": overseasChartFailureExchangeSource(exchcd),
				"period":          period,
				"session":         session,
				"stale":           false,
				// 실패 응답에도 출처 블록을 둔다 — 없으면 프론트가 매번 존재 검사를
				// 하고, "출처 미상"과 "출처 필드 자체가 없음"이 구분되지 않는다.
				"provenance": fiber.Map{
					"kind": "unknown", "reported": false, "source": "ls-overseas-chart",
				},
				"store_coverage": fiber.Map{},
				"count":          0,
				"total_count":    0,
				"error":          fetchErr,
				"empty_reason":   fetchErr,
				// 홉 실패는 언제나 `fetch_failed` — 소비자는 폴백해도 된다.
				"empty_kind": "fetch_failed",
				"candles":    []overseasChartCandle{},
			}
			// 실패는 캐시에 굳히지 않는다(다음 폴이 즉시 재시도해야 한다). 다만
			// 등급 블록은 붙여 화면이 "이건 캐시가 아니다"를 알 수 있게 한다.
			if formingRequested {
				failure["session_forming"] = overseasSessionFormingUnavailable("core_unreachable", now)
				if axRequested {
					failure["session_forming"] = overseasAXUnavailable("core_unreachable", now)
				}
			}
			if axRenewal {
				failure["base_unchanged"] = true
				delete(failure, "candles")
			}
			failure["cache"] = overseasChartCacheBlock(overseasChartCachePlan{
				Tier: "error", TTL: 0, Stale: 0,
				Reason: "코어엔진/LS 실패 — 캐시하지 않는다(다음 폴에서 즉시 재시도): " + fetchErr,
			}, now)
			return intradayJSON(c, overseasChartWithCacheMeta(failure, false, overseasChartNow(), now))
		}

		// 캐시 등급은 **응답 내용**으로 정한다(분봉/일봉 두 갈래가 아니다).
		// 근거·수치는 market_overseas_chart_cache.go 상단.
		plan := overseasChartCachePlanFor(period, to, res, now)
		payload := renderOverseasChartPayload(res)
		if formingRequested {
			// Never cached past its own valid_until: the fresh-hit gate above
			// refetches, and every serve strips an expired F value.
			payload["session_forming"] = overseasSessionFormingFromCore(res.SessionForming, now)
			if axRequested {
				payload["session_forming"] = overseasAXFromCore(res.SessionForming, now)
				if axRenewal {
					withdrawOverseasAXCache(queryCacheKey, renewalBase, payload["session_forming"])
				}
			}
		}
		if axRequested && res.BaseUnchanged {
			payload["base_unchanged"] = true
			delete(payload, "candles")
		}
		payload["cache"] = overseasChartCacheBlock(plan, now)
		expiresAt, staleUntil := overseasChartCacheDeadlines(period, plan, res, now)
		payload["cache"].(fiber.Map)["expires_at"] = expiresAt.Unix()
		if res.CurrentBarState != "missing_retryable" && !axRenewal {
			if axRequested {
				storeOverseasAXCache(cacheKey, payload, expiresAt, staleUntil)
			} else {
				storeOverseasChartCacheUntil(cacheKey, "ls-overseas-chart", payload, expiresAt, staleUntil)
			}
		}
		return intradayJSON(c, overseasChartWithCacheMeta(payload, false, overseasChartNow(), expiresAt))
	}
}
