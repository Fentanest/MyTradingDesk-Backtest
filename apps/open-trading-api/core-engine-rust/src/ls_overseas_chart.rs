//! 미장(해외주식) 차트 REST 핸들러 — `GET /api/ls/overseas/candles/:symbol`.
//!
//! LS `g3203`(N분) / `g3204`(일·주·월·년)을 소스로 하는 자동 차트 경로다. 기존 KIS
//! generated 차트 라우트는 API explorer의 명시 호출 호환 표면으로만 남고 이 경로의
//! 실패를 메우지 않는다.
//!
//! ## 이 경로가 KIS 대비 주는 것
//! 1. **현지(ET) 시각 원문**을 그대로 실어 보낸다 — `local_date`/`local_time`.
//!    프론트가 `toKstTimestamp()` 같은 타임존 재계산을 할 필요가 없어진다
//!    (그 함수는 KIS `xhms`(현지=ET)를 `+09:00` 으로 붙여 13/14시간 어긋난다).
//! 2. **세션 라벨이 봉마다 붙는다** — 현지 시각 직접 판정이라 프리마켓/정규장/
//!    애프터/주간거래가 섞이지 않는다(CLAUDE.md 12). 판정기는 [`crate::us_session`]
//!    하나이고, 그 시간표는 `contracts/us-session-contract.json` 계약본에 묶여
//!    게이트웨이 `ussession`·`ls-market-feed`·프론트 `us-session.ts` 와 함께 검증된다.
//! 3. 페이지당 500행. KIS 해외 분봉은 `NREC` 최대 120행이라 같은 구간에 4배 콜이 든다.
//!
//! ## 봉 라벨 규약 — LS 원문은 끝, 우리가 내보내는 건 시작
//! LS `g3203` 은 봉을 **구간 끝 시각**으로 라벨한다(실측: 정규장 개장 물량이
//! `09:31` 봉, 종가 크로스가 `16:00` 봉). 반면 이 저장소의 나머지 봉 소스는 전부
//! **구간 시작** 라벨이다 — 국장/미장 공용 피드(`ls-market-feed/candles.go`
//! `minuteTsKST` = 분 floor), 게이트웨이 N분 집계(`market_minute_candles.go`
//! `b.Ts - b.Ts%step` = epoch floor), KIS 차트. 프론트
//! `desk/live/chart-bar.ts planLiveBar` 도 시작 라벨을 전제로 "진행 중인 봉"을 고른다.
//!
//! 그래서 [`relabel_minute_bars_to_interval_start`] 가 **한 곳에서** 규약을 맞춘다.
//! 그 한 곳은 이제 **라우트가 아니라 페치 경계**다
//! ([`crate::ls_rest::OverseasChartFetch::finish_minute`], `fetch_overseas_minute_chart`
//! 안). 라우트에 두면 `fetch_overseas_minute_chart` 를 직접 부르는 다른 호출자
//! (미장 캔들 스토어 라이터 [`crate::us_candle_store`])가 LS 원문 끝 라벨을 그대로
//! 저장해, 화면이 그리는 모든 것과 정확히 한 주기 어긋난 시계열이 아무 경고 없이
//! 쌓인다. 응답은 `bar_labeling:"interval_start"` 로 그 사실을 스스로 밝히고, 봉마다
//! `ts_end`/`local_time_end`(= LS 원문 라벨)를 함께 실어 대조 가능하게 남긴다.
//!
//! ## 읽기 경로 — 과거는 스토어 우선, current/store-miss는 제한된 LS leg
//! 스토어([`crate::us_candle_store`])가 실제 완료 이력을 덮으면 과거는 디스크에서
//! 읽고 LS는 진행 중 거래일만 부른다. 스토어가 범위를 못 덮으면 분봉은 요청 폭·
//! 페이지·예산 안의 g3203 leg를 먼저 평가하고, `include_today=false`의 진짜 이력
//! 결손은 E1 typed backfill request를 남긴다. 일봉 계열 store-miss는 종전처럼
//! 명시 실패한다. 과거 **전량**을 `g3203/g3204`로 동기 페치하는 경로는
//! single-writer와 호출 예산을 깨므로 기각했다.
//! N15-D는 분봉 요청을 거래일 달력으로 완료 이력/current로 먼저 나눈다. 완료 이력이
//! 없거나 스토어가 실제 필요 범위를 못 덮으면 **요청 폭·페이지·예산이 제한된 기존
//! g3203 leg**를 평가한다. 넉넉한 `sdate` 전체를 필수 스토어 범위로 삼는 안과 과거
//! 전량 동기 fallback은 모두 기각했다.
//! N15-D 검수 수리는 그 제한 leg의 성공을 곧 완결로 보지 않는다. 공급자가 끝을
//! 알렸는지, 페이지 상한 전에 요청 거래일의 앞 경계를 실제로 넘었는지, 필요한 완료
//! 거래일이 모두 있는지를 함께 검사한다. 범위 밖 봉만 온 응답은 `axis_empty`가 아니라
//! provider 범위 미확보로 남긴다. 호출 상한 확대·무한 재조회와 기각된 5일 신선도
//! 가드 복원은 모두 하지 않는다.
//!
//! 응답은 `source`/`store_rows`/`live_rows`/`store_coverage` 로 무엇을 근거로 그렸는지
//! 스스로 밝힌다(가짜 데이터 금지의 짝 — 빈 값을 조용히 메우지 않는다).
//! N13-F1부터 스토어 레그의 raw 변환은 요청 시작에 고정한 authority snapshot과
//! canonical reader가 성공한 뒤에만 허용한다. 증명이 없으면 LS fallback으로 숨기지
//! 않고 기존 오류 응답의 reason에 typed unavailable 원인을 남긴다.
//!
//! ## 현재 봉 권위와 D 전용 quote seed
//! 응답은 `current_bar_state`/`current_bar_ts`/`expected_bucket`/`state_as_of`/
//! `retry_at`을 싣는다. 날짜 없는 g3101은 정규장 안에서만 완전 OHLCV를 검증해
//! 거래일과 함께 보존하고, g3204 현재 D가 없으면 같은 날짜의 그 시드를 ET 20:00
//! 전까지 `source=quote_seed` provisional overlay로 쓴다. AFTER 신규 호출과 W/M/Y
//! 시드는 날짜·기간 누적 근거가 없어 기각했다. `missing_retryable`은 캐시하지 않고,
//! `not_expected` 캐시는 다음 정규장 경계를 넘지 않는다. D 진행 봉도 16:00 ET의
//! provisional 전환과 20:00 ET의 final 전환을 캐시가 가로지르지 않게 `retry_at`을
//! 경계에 고정한다. stale 캐시도 같은 경계에서 끊는다 — 이전 finality를 오래
//! 보여 주는 것보다 새 권위를 다시 판정하는 쪽이 맞다.
//!
//! ## 호출 비용 (CLAUDE.md 7)
//! LS 는 **계정 단위 초당 1콜**이고 그 게이트([`crate::ls_rest::LsAuth::pace`])를
//! 백필·일봉 업데이터·라이브 평가와 공유한다. 그래서 이 경로는 세 겹으로 묶는다:
//!
//! - **결과 캐시**: (거래소·종목·TR·주기·구간) 키. 분봉 45초 / 일봉 10분.
//!   세션 필터와 `limit` 은 **캐시 뒤에서** 적용하므로 세션 탭 전환은 LS 콜 0이다.
//! - **단일 비행(single-flight)**: 같은 순간 같은 종목 요청이 겹쳐도 LS 콜은 1회.
//!   전역 게이트가 어차피 직렬이라 이 잠금이 처리량을 깎지 않는다.
//! - **페이지 상한 + 예산 타임아웃**: 요청 하나가 LS 예산을 무한정 먹지 않는다.
//!
//! 워치리스트 일괄 조회는 이 경로로 하면 안 된다(25종 × 2페이지 = 55초). 배치 적재는
//! 별건이며 이번 라운드 범위 밖이다(설계서 §4 "지금은 하지 마라").
//!
//! ## 실패는 조용히 빈 배열이 되지 않는다
//! LS 실패 시 (a) 유효기간 안의 stale 캐시가 있으면 `stale:true` + `error` 로 내주고,
//! (b) 없으면 `empty_reason` 에 사유를 담는다. 빈 배열만 돌려주면 프론트가
//! "이 세션엔 봉이 없다"로 읽고 말없이 다른 세션으로 폴백한다(CLAUDE.md 11).
//!
//! ## UC-3 열람 시 대조
//! `build_chart` 는 이미 받은 g3203/g3204 응답과, API 대조 전에 반환하는 저장본
//! 부족·변환 실패 사유를 [`crate::us_chart_reconcile::dispatch`] 로 넘긴다. 비교·journal·
//! 재수집은 별도 task 라 이 경로의 응답·호출 수는 바뀌지 않는다. 재수집이 저장본을 바꾸면
//! [`invalidate_symbol_cache`] 로 이 종목의 캐시를 비운다.
//!
//! ## N15 receipt-backed 표시 조립
//! 데스크의 자체 1/3/5/10/15/30분봉은 W-A1 영수증 한 스냅샷에서 정확히 한 번
//! 증명된 1분 슬롯만 세션 시작 격자로 묶는다. 현재 버킷은 신선한 writer 권위가
//! 증명한 prefix만 forming이며 저장하거나 전략 입력으로 승격하지 않는다. 60분은
//! 별도 native receipt가 없으므로 generic 1분 집계로 대체하지 않는다.

use std::sync::Arc;

use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    Json,
};
use chrono::{Datelike, Timelike};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::ls_rest::{OverseasCandle, OverseasChartFetch};
use crate::state::EngineState;
use crate::us_session;

type ChartError = (StatusCode, Json<Value>);

// --- 예산/캐시 상수 --------------------------------------------------------

/// 분봉 캐시 TTL. 상세차트 폴 주기(프론트 60초)보다 짧게 잡아 "폴마다 최대 1회"가
/// 되게 한다(국장 `series_fetch::TODAY_MINUTE_TTL` 과 같은 근거).
const MINUTE_TTL: std::time::Duration = std::time::Duration::from_secs(45);
/// 일봉 캐시 TTL. 확정봉은 하루 1회만 바뀌고 당일 봉만 움직인다.
const DAILY_TTL: std::time::Duration = std::time::Duration::from_secs(600);
/// stale 허용 한도 — LS 가 막혔을 때 이 기간 안의 값은 `stale:true` 로 내준다.
const MINUTE_STALE: std::time::Duration = std::time::Duration::from_secs(15 * 60);
const DAILY_STALE: std::time::Duration = std::time::Duration::from_secs(12 * 3600);
/// 요청 하나가 LS 예산을 먹을 수 있는 상한. 게이트웨이 타임아웃보다 짧아야
/// 게이트웨이가 stale/사유를 붙여 응답할 여지가 남는다.
const MINUTE_BUDGET: std::time::Duration = std::time::Duration::from_secs(12);
const DAILY_BUDGET: std::time::Duration = std::time::Duration::from_secs(8);
/// 캐시 엔트리 수 상한(초과 시 오래된 것부터 버린다). 종목 수가 아니라 조회 구간
/// 조합 수라 상한이 필요하다.
const CACHE_MAX_ENTRIES: usize = 512;
/// 캐시가 들고 있을 수 있는 **총 봉 수** 상한.
///
/// 엔트리 수만 세면 **깊이 증가가 곧 메모리 증가**가 된다. 일봉 계열 `days` 미지정이
/// 스토어 전량을 뜻하게 되면서 엔트리 하나가 828봉에서 3,922봉(실측 AAPL D)으로
/// 커졌고, 하한 1985 까지 적재되면 약 10,300봉이 된다. `OverseasCandle` 하나가
/// 문자열 셋을 들고 있어 대략 240바이트이므로 512엔트리 × 10,300봉 = 1.3GB 다 —
/// 엔트리 상한만으로는 못 막는다.
///
/// 2,000,000봉이면 약 480MB 이고, 실사용(데스크 미장 14종 × 4주기 ≈ 6만 봉)의
/// 30배 여유다. 넘쳐서 버려도 스토어 히트 경로는 디스크에서 다시 읽을 뿐이라
/// **LS 콜은 0** 이다(규칙 7 위반이 아니다).
const CACHE_MAX_BARS: usize = 2_000_000;
/// 캐시 키에 박는 **응답 본문 세대**. 규약이나 조립 방식이 바뀌면 이 토큰을 올려
/// 구·신 본문이 한 캐시에 섞이지 않게 한다. 분봉 stale 창이 15분, 일봉이 12시간이라
/// 안 올리면 그 창 동안 두 세대가 섞인다.
/// `v1` = LS 원문 끝 라벨 / `v2start` = 구간 시작 라벨 / `v3store` = 스토어+라이브 병합.
/// `v4depth` = 일봉 계열에서 `days` 미지정이 **스토어 전량**을 뜻하게 되었고
///             (종전에는 1,200일 창이 걸려 월봉이 41봉으로 잘렸다), 응답에
///             `store_coverage.rows/period/used/window_*`, `truncated_reason`,
///             `limit`/`limit_truncated` 가 붙었다. 안 올리면 일봉 stale 창이
///             12시간이라 그 동안 잘린 구 본문과 전량 신 본문이 한 캐시에서 섞인다.
///
/// 게이트웨이에도 같은 축의 토큰(`market_overseas_chart.go overseasChartPayloadVersion`)
/// 이 있고 캐시는 서로 독립이라 **둘 다** 올려야 한다.
/// `v8n15d` = 분봉 store miss가 제한된 g3203 leg보다 먼저 502를 내던 분기를 제거하고,
///             실제 요청 거래일만 스토어 필수 범위/응답 범위로 삼는다.
/// `v9n15dfix` = 제한된 provider leg의 거래일 경계·완료일 검증을 추가하고, 범위 밖
///                응답을 시장 무자료와 분리한다.
const BAR_LABEL_CACHE_TOKEN: &str = "v10uc2";

/// 정규장 중 날짜를 확정할 수 있을 때만 확보한 g3101 D 시드 원장.
///
/// g3101 본문에는 거래일이 없으므로 AFTER에 새로 호출해 그 시각의 날짜를 붙일 수 없다.
/// 정규장 요청에서 검증을 통과한 봉만 이 원장에 원자적으로 보존하고, 같은 거래일의
/// 16:00~20:00 provisional overlay에서만 다시 읽는다.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct StoredRegularDailySeed {
    trading_date: String,
    captured_at: String,
    ts: i64,
    open: f64,
    high: f64,
    low: f64,
    close: f64,
    volume: f64,
    amount: f64,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct RegularDailySeedLedger {
    version: u32,
    seeds: std::collections::HashMap<String, StoredRegularDailySeed>,
}

static REGULAR_DAILY_SEED_LOCK: std::sync::LazyLock<std::sync::Mutex<()>> =
    std::sync::LazyLock::new(|| std::sync::Mutex::new(()));

struct CacheEntry {
    fresh_expires_at: std::time::SystemTime,
    stale_expires_at: std::time::SystemTime,
    data: Arc<ChartResult>,
}

static CHART_CACHE: std::sync::LazyLock<
    std::sync::Mutex<std::collections::HashMap<String, CacheEntry>>,
> = std::sync::LazyLock::new(|| std::sync::Mutex::new(std::collections::HashMap::new()));

/// 조립된 응답 본문 + **출처 기록**. 캐시에 함께 담아 캐시 히트에서도 같은
/// `source`/`store_rows`/`live_rows` 가 나가게 한다(히트마다 출처가 달라 보이면
/// 그 자체가 오해를 만든다).
struct ChartResult {
    fetch: OverseasChartFetch,
    prov: Provenance,
}

/// "이 응답을 무엇으로 그렸는가". 값을 지어내지 않고 그대로 노출한다.
#[derive(Clone, Default)]
struct Provenance {
    /// N16 unknown acquisition descriptor, frozen with the cached source rows.
    intraday: Option<Value>,
    api_observation: Option<OverseasChartFetch>,
    /// `store+live` | `store+quote_seed` | `store` | `ls_g3203` | `ls_g3204`
    source: String,
    store_rows: usize,
    live_rows: usize,
    /// 스토어 파일이 실제로 갖고 있는 구간(현지 ET 날짜 YYYYMMDD). **스토어를
    /// 쓰지 않은 응답에서도 채운다** — "이 종목을 어디까지 팠나"는 스토어를
    /// 썼는지와 무관한 사실이고, 그걸 숨기면 얕은 적재가 LS 폴백 뒤에 가려진다.
    store_from: String,
    store_to: String,
    /// 이 응답이 스토어 파일에서 실제로 읽어 온 행수(창 적용 후, 병합 전).
    /// `store_rows`(병합 뒤 화면에 남은 스토어 봉)와 다를 수 있다.
    store_read_rows: usize,
    /// 이 타임프레임을 실제로 읽어 낸 **파일 주기**. 3m 처럼 저장되지 않는 주기는
    /// `1m` 에서 집계되므로, 커버리지가 어느 파일의 것인지 밝혀야 한다.
    store_period: String,
    /// 스토어 봉을 이 응답에 실제로 썼는가. 거짓이면 `store_from`/`store_to` 는
    /// "갖고는 있지만 안 썼다"는 뜻이다(문턱 미달 또는 적재 지연).
    store_used: bool,
    /// 스토어 읽기에 요청 창(`days`)을 걸었는가. 요청이 `days` 를 명시했을 때만
    /// 참이다 — 미지정 요청은 스토어가 가진 것을 전부 준다.
    store_window_applied: bool,
    /// 그 창의 하한(YYYYMMDD). 창을 안 걸었으면 비어 있다.
    store_window_from: String,
    /// 스토어는 있는데 current leg가 실패했거나, provider가 요청 밖 봉만 반환해
    /// 범위를 확보하지 못했을 때의 사유. 전자는 **빈 배열이 아니라 과거 봉 + 사유**,
    /// 후자는 `fetch_failed`로 나간다(CLAUDE.md 11: 조용한 폴백 금지).
    live_error: Option<String>,
    /// `truncated` 가 참인 이유. 빈 문자열이면 잘리지 않았다. 화면이 "이게 전부"와
    /// "여기서 끊었다"를 구분할 수 있어야 한다.
    truncated_reason: String,
    /// 오늘(진행 중 거래일) 봉을 붙였는가.
    include_today: bool,
    current_bar_state: String,
    current_bar_ts: Option<i64>,
    expected_bucket: String,
    state_as_of: String,
    retry_at: String,
    current_bar_source: String,
    quote_seed_ts: Option<i64>,
    /// N15-R3-5: authority outcome of the regular quote seed for this D —
    /// `applied` | `no_row` | `error` | `not_applicable` (empty for other
    /// periods). A seed failure is reported, never only logged.
    quote_seed_outcome: String,
    trading_date: String,
    expected_source_axis: String,
    live_leg_outcome: String,
    live_leg_rows: usize,
    skipped_reason: String,
    provider_error_class: String,
    provider_error_message: String,
    current_bar_finality: String,
    /// N17 proof field. Never inferred from current_bar_finality or wall clock.
    provider_finality: String,
    /// Acquisition time for the provider row/seed represented by the proof.
    provider_captured_at: String,
    /// `retry_at`이 단순 TTL이 아니라 16:00/20:00 ET 권위 전환 경계인가.
    /// 직렬화하지 않는 내부 표식이며, stale 캐시도 그 경계에서 끊는 데 쓴다.
    authority_boundary_retry: bool,
}

/// **캐시 키별** 단일 비행 잠금. 잠금을 잡은 뒤 캐시를 **다시** 확인하므로, 같은 키를
/// 기다리던 요청은 앞선 요청이 채운 값을 그대로 쓰고 LS 를 다시 때리지 않는다.
///
/// # 왜 키별인가 — 전역 잠금은 서로 무관한 요청을 줄 세운다
/// 종전에는 키 없는 프로세스 전역 `Mutex<()>` 하나를 `build_chart` 전 구간에 걸쳐
/// 잡았다. "앞선 요청이 채운 값을 그대로 쓴다"는 **같은 키일 때만** 참이고, 다른 키는
/// 아무 이득 없이 줄만 섰다. 데스크 콜드 첫 로드가 정확히 그 조합이다 — 프론트가
/// `SYM|D`(차트)와 `SYM|3m`(당일 인트라데이)을 한 `Promise.all` 로 던지는데, 실측
/// (가동 컨테이너, LS 1콜씩)에서 단독이면 각각 2.3/2.4초인 두 요청이 동시에 오면
/// D 2.9초 / 3m **6.3초**가 됐다. 두 번째 요청이 첫 번째의 전 구간을 통째로 기다린
/// 것이고, 사용자가 본 "차트 첫 로드가 매우 느리다"의 절반이 이 직렬화다.
///
/// 키별로 바꾸면 유일한 직렬점은 이미 FIFO 로 공정한 계정 전역 페이스 게이트
/// (`crate::ls_rest::LS_PACE_INTERVAL`, 1.1초/콜)만 남는다 — 규칙 7(브로커 호출
/// 예산)은 그 게이트가 지키고, 이 잠금은 **중복 제거**만 담당한다.
///
/// 엔트리는 `Weak` 로 들고 있어 마지막 대기자가 사라지면 자동으로 죽고,
/// [`FETCH_GATE_PRUNE_AT`] 에서 한 번씩 쓸어 담는다(키는 종목 수가 아니라 조회 구간
/// 조합 수라 상한이 필요하다 — [`CACHE_MAX_ENTRIES`] 와 같은 이유).
static FETCH_GATES: std::sync::LazyLock<
    std::sync::Mutex<std::collections::HashMap<String, std::sync::Weak<tokio::sync::Mutex<()>>>>,
> = std::sync::LazyLock::new(|| std::sync::Mutex::new(std::collections::HashMap::new()));

/// 죽은 `Weak` 를 쓸어 담는 문턱(엔트리 수).
const FETCH_GATE_PRUNE_AT: usize = 256;

/// 이 캐시 키의 단일 비행 잠금을 가져온다(없으면 만든다).
fn fetch_gate(key: &str) -> Arc<tokio::sync::Mutex<()>> {
    let mut map = FETCH_GATES
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(alive) = map.get(key).and_then(std::sync::Weak::upgrade) {
        return alive;
    }
    if map.len() >= FETCH_GATE_PRUNE_AT {
        map.retain(|_, weak| weak.strong_count() > 0);
    }
    let gate = Arc::new(tokio::sync::Mutex::new(()));
    map.insert(key.to_string(), Arc::downgrade(&gate));
    gate
}

/// **동시에 LS 로 나갈 수 있는 서로 다른 차트 조회 수.**
///
/// # 왜 무제한이 아닌가 — 예산 타임아웃이 대기 시간을 먹는다
/// 키별 잠금만 두고 동시성을 열어 두면, 모든 요청이 곧바로 `build_chart` 에 들어가
/// **자기 예산 타임아웃**([`DAILY_BUDGET`] 8초 / [`MINUTE_BUDGET`] 12초)을 켠 채 계정
/// 전역 페이스 게이트(`crate::ls_rest::LS_PACE_INTERVAL`, 1.1초/콜) 뒤에 줄을 선다.
/// 즉 **대기 시간이 자기 예산에서 나간다** — 동시 요청이 늘면 뒤쪽은 "느리지만 성공"
/// 에서 **"빠르게 실패"** 로 바뀐다. 전역 잠금이 (엉뚱한 방식으로나마) 막아 주던 것이
/// 이것이라, 그것을 없앤 자리에 대기를 예산 시계 **밖**에 두는 지점을 하나 남긴다.
///
/// # 값의 근거 — 최악 페이지 수로 역산한다
/// 동시 `N` 개가 각각 `P` 페이지를 도는 최악에서 한 요청의 완료는 대략 `N × P × 1.1초`
/// 다. 읽기 경로의 페이지 상한은 [`minute_max_pages`] 최대 5, [`daily_max_pages`]
/// 최대 3이므로(테스트 `page_caps_stay_inside_the_ls_budget` 이 고정한다):
///
/// | 축 | N × P × 1.1 | 예산 |
/// |---|---|---|
/// | 분봉 | 2 × 5 × 1.1 = 11.0초 | 12초 |
/// | 일봉 | 2 × 3 × 1.1 = 6.6초 | 8초 |
///
/// 그래서 **2 가 두 예산을 모두 지키는 최대값**이다(3이면 분봉 16.5초 > 12초로
/// 타임아웃이 새 회귀가 된다). 이 산술은 `inflight_limit_stays_inside_the_request_budget`
/// 이 지킨다 — 페이지 상한이나 이 값이 바뀌면 테스트가 먼저 깨진다.
///
/// 종전 대비 처리량은 2배이고, 사용자가 보고한 케이스는 정확히 키 2개
/// (`SYM|D` + `SYM|3m`)라 **이 상한에 걸리지 않고 완전히 병렬**로 나간다.
/// 3개 이상이 몰리면 초과분은 여기서 기다리지만, 그 대기는 예산 밖이라 느려질 뿐
/// 실패하지 않는다(종전 전역 잠금과 같은 성질).
const FETCH_MAX_INFLIGHT: usize = 2;

/// 하한은 **컴파일 타임**에 막는다 — 1로 되돌리면 데스크 첫 로드가 던지는 키 2개
/// (`SYM|D` + `SYM|3m`)가 다시 직렬이 되고, 이번 라운드가 고친 회귀가 그대로 돌아온다.
const _: () = assert!(FETCH_MAX_INFLIGHT >= 2);

static FETCH_SLOTS: std::sync::LazyLock<tokio::sync::Semaphore> =
    std::sync::LazyLock::new(|| tokio::sync::Semaphore::new(FETCH_MAX_INFLIGHT));

// --- 파라미터 정규화 -------------------------------------------------------

/// 요청 거래소 → LS `exchcd`. 근거: DOC:7545-7595(g3101 `81:뉴욕/아멕스, 82:나스닥`)
/// 와 실사용 매핑(ls-market-feed/universe.go:246-256, handlers/symbols.go:810-817).
/// 아멕스는 별도 코드가 없고 81 로 묶인다.
pub(crate) fn normalize_exchcd(raw: Option<&str>) -> &'static str {
    match raw
        .map(str::trim)
        .map(str::to_ascii_uppercase)
        .as_deref()
        .unwrap_or("")
    {
        "81" | "NYS" | "NYSE" | "AMS" | "AMEX" | "ARCA" | "US-NYSE" | "US-AMEX" => "81",
        // 빈 값/미상은 나스닥으로 — 피드(`overseasExchange`)와 같은 기본값이라
        // 두 경로가 같은 종목을 다른 거래소로 조회하는 일이 없다.
        _ => "82",
    }
}

/// `exchcd` → 표시용 거래소 약칭. 응답이 어떤 축으로 조회됐는지 화면이 그대로
/// 고지할 수 있게 한다. 81 은 뉴욕·아멕스 공용이라 `NYS` 로 표기한다.
pub(crate) fn exchange_label(exchcd: &str) -> &'static str {
    if exchcd == "81" {
        "NYS"
    } else {
        "NAS"
    }
}

/// 요청에 `exchange` 가 실려 왔는가. 공백만 있는 값은 "안 왔다"로 본다.
fn exchange_specified(raw: Option<&str>) -> bool {
    raw.map(str::trim).is_some_and(|s| !s.is_empty())
}

/// 반대 축 — 81 ↔ 82. 미장 LS 차트 TR 의 `exchcd` 는 두 값뿐이다(DOC:7545-7595).
fn other_exchcd(exchcd: &str) -> &'static str {
    if exchcd == "81" {
        "82"
    } else {
        "81"
    }
}

/// 이 응답이 **어느 근거로** 그 거래소 축을 골랐는가. 응답에 그대로 실린다.
///
/// # 왜 필요한가 (실측 근거)
/// `normalize_exchcd` 의 기본값이 나스닥(82)이라, `exchange` 없이 부른 NYSE 종목은
/// **사유 없는 0봉**이 됐다 — 실측 `candles/IBM?period=1d&limit=200` 0봉(exchcd=82),
/// 같은 요청 `&exchange=NYS` 200봉(exchcd=81). GE·KO 도 같다. 워치리스트 미장 14종
/// 중 3종이 NYS 다. 조용한 빈 배열을 남기지 않으려면 화면이 "무슨 축으로 봤는지"를
/// 알아야 한다.
mod exchange_basis {
    /// 요청이 `exchange` 를 명시했다. 데스크 경로는 항상 이쪽이다.
    pub const QUERY: &str = "query";
    /// 요청은 비었고 유니버스 매니페스트(워치리스트/피드)가 답했다. LS 콜 0.
    pub const MANIFEST: &str = "universe_manifest";
    /// 요청도 매니페스트도 답이 없어 종전 기본값(나스닥 82)으로 갔다.
    pub const DEFAULT: &str = "default_nasdaq";
    /// 기본값 축이 "자료 없음"으로 비어 반대 축을 1회 더 조회해 **찾았다**.
    pub const RETRY_HIT: &str = "cross_axis_retry";
    /// 두 축 모두 비었다. 이 종목은 LS 미장 차트에 없다는 뜻이다.
    pub const RETRY_EMPTY: &str = "cross_axis_retry_empty";
    /// 앞선 요청의 반대 축 프로브가 알아낸 축을 **기억해서** 곧장 그리로 갔다.
    pub const PROBED: &str = "cross_axis_probed";
}

/// 반대 축 프로브로 알아낸 심볼 → `exchcd`.
///
/// # 왜 기억해야 하는가
/// 프로브 결과를 안 남기면 같은 URL 이 번갈아 다른 답을 낸다. 첫 요청은 추측 축(82)
/// 이 비어 반대 축(81)에서 200봉을 찾아 내주는데, 그 200봉은 **81 캐시 키**에 들어가고
/// 82 키에는 빈 결과가 그대로 남는다. 다음 요청은 다시 82 로 시작해 그 빈 캐시에
/// 히트하므로 0봉이 나간다. 축을 기억하면 두 번째 요청부터는 처음부터 81 키를 쓴다.
///
/// TTL 을 두는 이유는 상장 이전·티커 변경 같은 사실이 바뀔 수 있어서다. 만료되면
/// 프로브를 한 번 더 할 뿐이다(LS 콜 1회, 그것도 추측 축이 빈 경우에만).
static PROBED_EXCHCD: std::sync::LazyLock<
    std::sync::Mutex<std::collections::HashMap<String, (std::time::Instant, &'static str)>>,
> = std::sync::LazyLock::new(|| std::sync::Mutex::new(std::collections::HashMap::new()));

const PROBED_EXCHCD_TTL: std::time::Duration = std::time::Duration::from_secs(6 * 3600);

fn probed_exchcd(symbol: &str) -> Option<&'static str> {
    let memo = PROBED_EXCHCD.lock().ok()?;
    memo.get(symbol)
        .filter(|(at, _)| at.elapsed() < PROBED_EXCHCD_TTL)
        .map(|(_, exchcd)| *exchcd)
}

fn remember_probed_exchcd(symbol: &str, exchcd: &'static str) {
    if let Ok(mut memo) = PROBED_EXCHCD.lock() {
        memo.insert(symbol.to_string(), (std::time::Instant::now(), exchcd));
    }
}

/// 거래소 축 결정 — 요청값 > 유니버스 매니페스트 > 프로브 기억 > 기본값(나스닥).
fn resolve_exchcd(
    data_root: &str,
    requested: Option<&str>,
    symbol: &str,
) -> (&'static str, &'static str) {
    if exchange_specified(requested) {
        return (normalize_exchcd(requested), exchange_basis::QUERY);
    }
    if let Some(exchcd) = crate::us_candle_store::exchcd_for_symbol(data_root, symbol) {
        // 매니페스트 값도 `normalize_exchcd` 를 통과시켜 81/82 두 값으로 고정한다
        // (매니페스트에 손으로 넣은 값이 섞여도 조회 축이 흔들리지 않게).
        return (normalize_exchcd(Some(&exchcd)), exchange_basis::MANIFEST);
    }
    match probed_exchcd(symbol) {
        Some(exchcd) => (exchcd, exchange_basis::PROBED),
        None => (normalize_exchcd(None), exchange_basis::DEFAULT),
    }
}

/// 응답 본문에 거래소 축의 근거를 싣는다. `render` 인자를 하나 더 늘리지 않고
/// 조립 후에 얹는 이유는, 캐시 히트·stale 폴백까지 **모든 반환 경로**가 같은 값을
/// 달게 하려면 여기 한 곳이 가장 짧기 때문이다.
fn with_exchange_basis(mut body: Value, basis: &str) -> Value {
    if let Some(obj) = body.as_object_mut() {
        obj.insert("exchange_source".into(), json!(basis));
    }
    if basis == exchange_basis::DEFAULT || basis == exchange_basis::RETRY_EMPTY {
        crate::intraday_adapter::unavailable(&mut body, "invalid_producer_context");
    }
    body
}

/// 요청 주기 → (분봉 `ncnt`, 일봉 `period`). 분봉이면 `Some(ncnt)`.
/// `1m`/`15m`/`15`/`60min` 및 `D`/`W`/`M`/`Y` 를 받는다.
///
/// # `1M` 은 월봉, `1m` 은 1분봉 — 케이스가 구분자다
/// 데스크 토큰은 분봉이 소문자 `m`(`1m`..`240m`), 일봉 계열이 대문자
/// (`D`/`W`/`M`/`Y`)라 **대소문자 자체가 어휘의 일부**다. 종전 구현은 먼저
/// `to_ascii_uppercase()` 를 한 뒤 매칭해서 `1M` 이 목록에 없었고, 그대로 숫자
/// 폴스루(`trim_end_matches('M')` → `"1"`)로 떨어져 **월봉 요청이 1분봉**으로
/// 처리됐다(실측: `period=1M&limit=50` → `period:"1m"`, `tr:"g3203"`, 1분 간격 봉).
/// `1D`/`1W`/`1Y` 는 목록에 있는데 `1M` 만 빠진 비대칭이라 월봉만 조용히 어긋났다.
///
/// 그래서 `1M` 을 목록에 넣되 **원문이 실제로 대문자 `M` 으로 끝날 때만** 월봉으로
/// 본다. 소문자 `1m` 은 이 가드에 걸려 아래 숫자 경로로 내려가 1분봉이 된다.
/// `15M` 처럼 1이 아닌 수 + 대문자 M 은 종전대로 분봉이다 — 전부 대문자로 보내는
/// 기존 호출자를 깨지 않으려는 것이고, 월봉 어휘에는 배수 개념이 없다.
pub(crate) fn normalize_period(raw: Option<&str>) -> (Option<u32>, &'static str) {
    let raw = raw.unwrap_or("").trim();
    let v = raw.to_ascii_uppercase();
    match v.as_str() {
        "D" | "1D" | "DAY" | "DAILY" => return (None, "D"),
        "W" | "1W" | "WEEK" | "WEEKLY" => return (None, "W"),
        "M" | "1MO" | "MONTH" | "MONTHLY" => return (None, "M"),
        "Y" | "1Y" | "YEAR" | "YEARLY" => return (None, "Y"),
        "1M" if raw.ends_with('M') => return (None, "M"),
        _ => {}
    }
    let digits: String = v
        .trim_end_matches("MIN")
        .trim_end_matches('M')
        .trim()
        .to_string();
    match digits.parse::<u32>() {
        // 상한 240분 — 그보다 크면 일봉 계열로 봐야 한다(LS 도 의미가 없다).
        Ok(n) if (1..=240).contains(&n) => (Some(n), "1m"),
        _ => (Some(1), "1m"), // 기본 1분봉
    }
}

/// LS 가 한 거래일에 공급하는 N분봉 **행수** 추정.
///
/// 공급 구간은 ET 20:00~18:00(주간거래 시작~애프터 공급 종료) = 22시간 = 1,320분이다
/// (`g3203OutBlock` 실측 `s_time=200000`, `e_time=180000`). 실측 유도치와도 맞는다 —
/// AAPL 3분봉 421봉/거래일 × 3분 = 1,263분.
fn minute_rows_per_trading_day(ncnt: u32) -> u32 {
    (1320 / ncnt.max(1)).max(1)
}

/// 조회할 **현지 거래일 수**의 상한 — 주기별로 다르다.
///
/// # 왜 주기와 무관한 상한 5가 회귀였나 (실측 2026-08-07 AAPL/NAS)
/// 상한 5일은 1분봉 기준으로 잡힌 값이다. 같은 값을 굵은 주기에 그대로 쓰면
/// 240분봉이 **6봉**(실측), 120분봉이 11봉, 60분봉이 22봉으로 붕괴한다 —
/// MA20/MA60/볼린저(20)/RSI14/ATR14 가 전부 null 이 되는데 범례는 그대로 나온다.
/// 종전 KIS 경로는 `NREC=120` 이라 같은 240분봉이 100봉이었다(실측).
///
/// 굵은 주기는 **한 페이지(500행)에 수백 봉이 들어오므로 넓혀도 콜이 안 는다.**
/// 여기서는 "약 450행이 되는 거래일 수"를 상한으로 잡는다(500행 페이지 경계를
/// 넘지 않게 한 여유). 1~15분봉은 그 값이 5 이하라 종전 상한 5를 그대로 유지한다.
pub(crate) fn max_minute_days(ncnt: u32) -> u32 {
    (450 / minute_rows_per_trading_day(ncnt)).max(5)
}

/// 요청 주기에서 **화면이 쓸 만한 봉 수**가 나오는 기본 거래일 수.
///
/// 상한과 같은 산식(약 450행)이되 1일 밑으로 내려가지 않는다. 1/3/5분봉은 1일,
/// 10분 3일, 15분 5일, 30분 10일, 60분 20일, 120분 40일, 240분 90일이다.
/// 어느 주기든 결과는 **약 400~450행 = 1페이지**이고, 1분봉만 1,320행 = 3페이지다.
pub(crate) fn default_minute_days(ncnt: u32) -> u32 {
    (450 / minute_rows_per_trading_day(ncnt)).max(1)
}

/// 조회할 **현지 거래일 수**. 미지정이면 [`default_minute_days`], 상한은
/// [`max_minute_days`] 다.
fn normalize_minute_days(raw: Option<u32>, ncnt: u32) -> u32 {
    raw.unwrap_or_else(|| default_minute_days(ncnt))
        .clamp(1, max_minute_days(ncnt))
}

/// 분봉 페이지 상한 — **주기와 거래일 수에서 실제 행수를 추정해** 잡는다.
///
/// 종전 `(days*2+1).clamp(2,5)` 는 주기를 무시했다. 그래서 (a) 1거래일이면 240분봉
/// 6봉을 받으려고도 상한 3을 잡고, (b) 스토어 히트 경로가 리터럴 `minute_max_pages(2)`
/// = 5 를 써서 **스토어가 채워질수록 LS 콜이 3 → 5 로 늘었다**(계정 전역 1.1초
/// 직렬 게이트라 그만큼 국장이 밀린다). 행수 기준으로 잡으면 1분봉만 3페이지고
/// 나머지는 전부 1페이지다.
pub(crate) fn minute_max_pages(ncnt: u32, days: u32) -> u32 {
    let rows = minute_rows_per_trading_day(ncnt) as u64 * days.max(1) as u64;
    let pages = rows.div_ceil(crate::ls_rest::OVERSEAS_CHART_PAGE_ROWS as u64);
    (pages as u32).clamp(1, 5)
}

/// N15-D 분봉 요청에서 실제로 그릴 거래일과 완료 이력 범위.
///
/// `history_read_from`은 첫 완료 거래일의 전날이다. 미장 거래일은 ET 20:00부터
/// 시작하므로 그 전날 밤을 포함해야 같은 거래일의 daytime 봉을 버리지 않는다.
#[derive(Clone, Debug, PartialEq, Eq)]
struct MinuteRangePlan {
    requested_trading_dates: std::collections::BTreeSet<String>,
    completed_trading_dates: Vec<String>,
    current_trading_date: Option<String>,
    current_requested: bool,
    history_read_from: Option<String>,
    history_required_to: Option<String>,
}

/// 캔들 원장에 증명된 미장 휴장일만 읽는다. 평일 기본표와 주말 판정은 아래
/// [`minute_range_plan`] 한 곳에 있고, 원장을 못 읽었다고 차트 전체를 502로 막지
/// 않는다. 원장 오류는 readiness/deploy gate가 별도로 막고 이 읽기 경로는 제한된
/// g3203 leg로 사실을 확인한다.
pub(crate) fn known_us_closed_dates(
    data_root: &str,
) -> std::collections::HashSet<chrono::NaiveDate> {
    let ledger = match crate::data_integrity_ledger::load_market_calendar(data_root) {
        Ok(ledger) => ledger,
        Err(error) => {
            tracing::debug!("us minute calendar unavailable: {error:#}");
            return std::collections::HashSet::new();
        }
    };
    ledger
        .entries
        .into_iter()
        .filter(|entry| {
            entry.market == "us"
                && entry.venue == "regular"
                && matches!(
                    entry.state,
                    crate::data_integrity_ledger::CalendarState::ConfirmedClosed
                        | crate::data_integrity_ledger::CalendarState::RuleProjectedClosed
                )
        })
        .filter_map(|entry| chrono::NaiveDate::parse_from_str(&entry.date, "%Y%m%d").ok())
        .collect()
}

pub(crate) fn is_us_trading_date(
    date: chrono::NaiveDate,
    known_closed: &std::collections::HashSet<chrono::NaiveDate>,
) -> bool {
    !matches!(date.weekday(), chrono::Weekday::Sat | chrono::Weekday::Sun)
        && !known_closed.contains(&date)
}

/// 거래일 달력으로 요청 폭을 **완료 이력 + 지금 형성 중인 거래일**로 먼저 나눈다.
///
/// 관측 시각 `now_ts`는 호출부가 한 번만 잡아 넘긴다. 요청 `to`가 과거인데 벽시계
/// 현재 거래일을 붙이거나, 넉넉하게 확장한 `sdate`를 전부 필수 이력으로 보는 두
/// 회귀를 이 순수 판정 하나로 막는다.
fn minute_range_plan(
    edate: &str,
    days: u32,
    include_today: bool,
    now_ts: i64,
    known_closed: &std::collections::HashSet<chrono::NaiveDate>,
) -> Result<MinuteRangePlan, String> {
    let requested_end = chrono::NaiveDate::parse_from_str(edate, "%Y%m%d")
        .map_err(|_| format!("invalid minute range end: {edate}"))?;
    let now_state = us_session::at(now_ts);
    let now_et_date = chrono::NaiveDate::parse_from_str(&now_state.et_date, "%Y-%m-%d")
        .map_err(|_| "invalid observed ET date".to_string())?;
    let now_trading_date = chrono::NaiveDate::parse_from_str(&now_state.trading_date, "%Y-%m-%d")
        .map_err(|_| "invalid observed US trading date".to_string())?;

    // ET 20:00~24:00은 local date와 trading date가 다르다. 그래서 "to == 지금"은
    // trading_date가 아니라 관측한 ET local date로 판정한다.
    let observed_current_in_range = now_state.open
        && requested_end == now_et_date
        && is_us_trading_date(now_trading_date, known_closed);
    let current_requested = include_today && observed_current_in_range;
    let completed_needed = days.saturating_sub(u32::from(current_requested)) as usize;
    let mut completed = Vec::with_capacity(completed_needed);
    let mut cursor = if observed_current_in_range {
        now_trading_date.pred_opt().unwrap_or(now_trading_date)
    } else {
        requested_end
    };
    // 정상 최대 폭은 90 거래일(240m). 주말·연휴를 포함해도 3배+32일이면 충분하고,
    // 날짜 overflow에서 무한 루프가 되지 않게 명시 상한을 둔다.
    let max_scan = completed_needed.saturating_mul(3).saturating_add(32);
    for _ in 0..max_scan {
        if completed.len() >= completed_needed {
            break;
        }
        if is_us_trading_date(cursor, known_closed) {
            completed.push(cursor.format("%Y%m%d").to_string());
        }
        let Some(previous) = cursor.pred_opt() else {
            break;
        };
        cursor = previous;
    }
    if completed.len() != completed_needed {
        return Err(format!(
            "US trading calendar range insufficient: end={edate} days={days}"
        ));
    }
    completed.reverse();

    let current = current_requested.then(|| now_trading_date.format("%Y%m%d").to_string());
    let mut requested_trading_dates = completed
        .iter()
        .cloned()
        .collect::<std::collections::BTreeSet<_>>();
    if let Some(date) = &current {
        requested_trading_dates.insert(date.clone());
    }
    let history_read_from = completed.first().and_then(|date| {
        chrono::NaiveDate::parse_from_str(date, "%Y%m%d")
            .ok()
            .and_then(|date| date.pred_opt())
            .map(|date| date.format("%Y%m%d").to_string())
    });
    let history_required_to = completed.last().cloned();
    Ok(MinuteRangePlan {
        requested_trading_dates,
        completed_trading_dates: completed,
        current_trading_date: current,
        current_requested,
        history_read_from,
        history_required_to,
    })
}

/// 실제 완료 이력이 있을 때만 스토어를 읽는다. `days==1` 자체는 더 이상 스킵
/// 근거가 아니다 — 과거일·휴장일·`include_today=false`의 1일 요청에는 완료 이력이
/// 한 거래일 필요하다. 반대로 장중 기본 1일 요청은 완료 이력이 0이라 읽지 않는다.
fn minute_store_leg_usable(plan: &MinuteRangePlan, store_to: &str) -> bool {
    match plan.history_required_to.as_deref() {
        Some(required_to) => !store_to.is_empty() && store_to >= required_to,
        None => false,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MinuteLegDecision {
    StoreOnly,
    FetchLive,
    StoreMiss,
}

/// provider leg는 `include_today` 옵트인 안에서만 돈다. 그 안에서는 current가
/// 필요하거나 스토어가 실제 완료 이력을 못 덮을 때 제한된 g3203 조회를 먼저 한다.
/// 옵트아웃의 진짜 이력 결손만 기존 typed store-miss로 남긴다.
fn minute_leg_decision(
    include_today: bool,
    current_requested: bool,
    completed_history_covered: bool,
) -> MinuteLegDecision {
    if !completed_history_covered && !include_today {
        MinuteLegDecision::StoreMiss
    } else if current_requested || !completed_history_covered {
        MinuteLegDecision::FetchLive
    } else {
        MinuteLegDecision::StoreOnly
    }
}

fn minute_plan_contains(plan: &MinuteRangePlan, candle: &OverseasCandle) -> bool {
    let trading_date = minute_candle_trading_date(candle);
    plan.requested_trading_dates.contains(&trading_date)
}

fn minute_candle_trading_date(candle: &OverseasCandle) -> String {
    if candle.trading_date.is_empty() {
        candle.local_date.clone()
    } else {
        candle.trading_date.replace('-', "")
    }
}

#[derive(Debug, PartialEq, Eq)]
enum MinuteProviderIssue {
    /// 공급자는 봉을 반환했지만 요청 거래일과 겹치는 행이 하나도 없다.
    RangeUnavailable(String),
    /// 일부 요청 봉은 있으나 완료 거래일 또는 가장 이른 요청 경계를 증명하지 못했다.
    Incomplete(String),
}

#[derive(Debug)]
struct MinuteProviderAssessment {
    candles: Vec<OverseasCandle>,
    received_rows: usize,
    truncated: bool,
    issue: Option<MinuteProviderIssue>,
}

/// 제한된 g3203 leg가 **실제로 요청 범위를 완결했는지** 판정한다.
///
/// fetch의 `truncated=false`는 LS 종료 신호/요청 하한 도달 증거다. 반대로 페이지
/// 상한에서 멈췄다면 요청 거래일마다 한 봉이 있다는 사실만으로는 첫 거래일의 앞부분을
/// 다 받았다고 할 수 없다. 최신→과거 walk가 가장 이른 필요 거래일보다 과거로 넘어간
/// 행을 실제로 반환했을 때만 넓은 `sdate` 때문에 생긴 절단 표식을 지울 수 있다.
/// 완료 거래일 하나가 통째로 없으면 LS 종료 신호가 있어도 무체결인지 provider 공백인지
/// 증명할 수 없으므로 불완전으로 남긴다.
fn assess_minute_provider_fetch(
    plan: &MinuteRangePlan,
    mut candles: Vec<OverseasCandle>,
    completed_history_covered: bool,
    fetch_truncated: bool,
    max_pages: u32,
    days: u32,
) -> MinuteProviderAssessment {
    let received_rows = candles.len();
    if received_rows == 0 {
        return MinuteProviderAssessment {
            candles,
            received_rows,
            truncated: fetch_truncated,
            issue: None,
        };
    }

    let observed_dates = candles
        .iter()
        .map(minute_candle_trading_date)
        .collect::<std::collections::BTreeSet<_>>();
    let missing_completed_dates = if completed_history_covered {
        Vec::new()
    } else {
        plan.completed_trading_dates
            .iter()
            .filter(|date| !observed_dates.contains(*date))
            .cloned()
            .collect::<Vec<_>>()
    };
    let required_floor = if completed_history_covered {
        plan.current_trading_date.as_ref()
    } else {
        plan.requested_trading_dates.first()
    };
    let crossed_required_floor =
        required_floor.is_none_or(|floor| observed_dates.iter().any(|date| date < floor));

    candles.retain(|candle| minute_plan_contains(plan, candle));
    if candles.is_empty() {
        let requested = plan
            .requested_trading_dates
            .iter()
            .cloned()
            .collect::<Vec<_>>()
            .join(",");
        let observed = observed_dates.into_iter().collect::<Vec<_>>().join(",");
        let reason = format!(
            "LS g3203이 요청 거래일({requested}) 밖의 봉 {received_rows}행만 반환했다 \
             (응답 거래일: {observed}) — provider가 요청 범위를 확보하지 못했다."
        );
        return MinuteProviderAssessment {
            candles,
            received_rows,
            truncated: true,
            issue: Some(MinuteProviderIssue::RangeUnavailable(reason)),
        };
    }

    if !missing_completed_dates.is_empty() {
        let reason = format!(
            "LS g3203 응답에 요청 완료 거래일 {}이(가) 없다 — 무체결인지 provider 공백인지 \
             증명되지 않아 불완전 계열로 남긴다.",
            missing_completed_dates.join(",")
        );
        return MinuteProviderAssessment {
            candles,
            received_rows,
            truncated: true,
            issue: Some(MinuteProviderIssue::Incomplete(reason)),
        };
    }

    if fetch_truncated && !crossed_required_floor {
        let reason = format!(
            "{} 요청 범위의 가장 이른 거래일 앞 경계까지 확인하지 못했다.",
            minute_read_cap_reason(max_pages, days)
        );
        return MinuteProviderAssessment {
            candles,
            received_rows,
            truncated: true,
            issue: Some(MinuteProviderIssue::Incomplete(reason)),
        };
    }

    MinuteProviderAssessment {
        candles,
        received_rows,
        truncated: false,
        issue: None,
    }
}

/// 일봉 계열 요청 폭의 상한(캘린더 일). 요청 `days` 를 여기서 자르고, 아래
/// [`daily_default_back`] 도 이 값을 넘지 않는다. Y 500행 = 500년이 상한 밖이라
/// 실질 제약이 되는 것은 Y 하나뿐이다.
const DAILY_MAX_BACK_DAYS: i64 = 20_000;

/// `days` 미지정 요청의 **종전** 폭(캘린더 일).
///
/// 이 값은 이제 딱 한 곳, [`build_chart`] 의 **스토어 사용 문턱**에만 쓰인다 —
/// "종전 화면이 보던 폭을 스토어가 덮는가"를 묻는 자리다. 문턱을 종전 값에
/// 묶어 두어야 얕은 스토어로 갈아타면서 화면이 짧아지는 회귀가 안 생긴다.
///
/// **읽기 창으로는 더 이상 쓰지 않는다. 그게 이번 회귀의 원인이었다.**
/// 1,200 / 30.44 = 39.4 개월이라, 월봉 스토어를 188행(2011-01-31~) 갖고도
/// 화면에는 41봉(2023-04~)만 나갔다(실측 2026-08-09 AAPL M — 스토어 파일
/// `candle-store/us/M/AAPL.csv` 188행, 첫 봉 ts 1296432000 = 2011-01-31).
/// 관측된 증상은 "LS 페이지 캡이 스토어를 자른다"였지만 실제 범인은 이 창이다:
/// [`daily_max_pages`] 는 스토어 미스 경로(`build_chart` 의 `if !covered` 분기)
/// 에서만 불리고, M 은 어차피 1페이지(500개월 = 41년)라 캡에 닿을 수도 없었다.
const DAILY_LEGACY_DEFAULT_DAYS: u32 = 1_200;

/// 일봉 계열 **읽기** 페이지 상한 — [`build_chart`] 의 **스토어 미스 경로 전용**이다.
///
/// 스토어 히트 경로는 이 값을 쓰지 않고, 써서도 안 된다(요구 1). 디스크 읽기에는
/// LS 페이지가 개입하지 않으므로 페이지 캡이 스토어 깊이를 자를 근거가 없다.
///
/// 미스 경로에 캡을 남겨 두는 이유는 그쪽이 **사용자가 화면 앞에서 기다리는
/// 경로**이고 1페이지 = 1.1초(계정 전역 직렬 게이트)이기 때문이다. 대신 두 가지를
/// 함께 지킨다:
///   1. 캡에 걸리면 응답이 `truncated` + `truncated_reason` 으로 말한다 — 화면이
///      "이게 전부"라고 오해하지 않게(조용한 폴백 금지).
///   2. 그 종목·주기가 한 번 백필되면 그 다음부터는 스토어 히트라 이 캡 자체가
///      경로에서 사라진다. 항구적 천장이 아니라 "아직 백필 안 된 첫 조회" 한정
///      비용 상한이다.
///
/// `days=None` = 요청자가 폭을 지정하지 않았다. 그때는 종전 기본 창(1,200일)이
/// 쓰던 것과 **같은 페이지 수**(D 2장 / W·M·Y 1장)를 준다 — 콜 비용을 종전과
/// 정확히 같게 묶어 두기 위해서다.
pub(crate) fn daily_max_pages(period: &str, days: Option<u32>) -> u32 {
    if period != "D" {
        return 1;
    }
    let Some(days) = days else {
        // 1,200일 ≈ 828 거래일 → 500행 페이지 2장. 종전과 같은 비용.
        return 2;
    };
    // 거래일은 캘린더 일수의 약 0.69배(252/365).
    let rows = (days as f64 * 0.69).ceil() as u32;
    ((rows / 500) + 1).clamp(1, 3)
}

/// 일봉 계열 라이브 레그의 **기본** 조회 폭(캘린더 일). 진행 중 버킷 하나만 덮으면
/// 되므로 주기 길이에 맞춘 최소값이다.
fn daily_live_base_back(period: &str) -> i64 {
    match period {
        "W" => 20,
        "M" => 45,
        "Y" => 400,
        _ => 10,
    }
}

/// 일봉 계열 **1페이지(500행)가 담을 수 있는 최대 폭**(캘린더 일).
///
/// 거래일은 캘린더의 약 0.69배다. D 는 500/0.69 ≈ 724일, W 는 500주 = 3,500일,
/// M 은 500개월 ≈ 15,200일, Y 는 요청 상한(20,000일)을 넘지 않는다.
///
/// 두 곳에서 쓴다.
/// - 라이브 레그(스토어 히트): 스토어 최신일부터 오늘까지를 **1콜로** 이을 수
///   있는지의 판정. 이보다 오래 적재가 멈췄으면 스토어를 쓰지 않는다.
/// - [`daily_default_back`]: `days` 미지정 요청이 LS 에 내려갈 하한.
fn daily_live_max_back(period: &str) -> i64 {
    match period {
        "W" => 3_500,
        "M" => 15_200,
        "Y" => 20_000,
        _ => 724,
    }
}

/// `days` 미지정 요청이 **스토어 미스**일 때 LS 에 요청할 하한 폭(캘린더 일).
///
/// **우리가 고른 숫자가 아니다** — 이미 지불하기로 한 페이지
/// ([`daily_max_pages`]`(period, None)`)가 담을 수 있는 폭을 그대로 되돌린 값이고,
/// 요청 상한([`DAILY_MAX_BACK_DAYS`])에서 멈춘다. D 2장 = 1,448일, W 1장 = 3,500일,
/// M 1장 ≈ 15,200일(41년), Y 1장 = 상한.
///
/// **LS 콜 수는 종전과 같다.** 종전 기본 창(1,200일)도 D 2장 / W·M·Y 1장이었다 —
/// 달라지는 것은 그 장에 실려 오는 봉의 깊이뿐이다. 종전에는 월봉 1장에 39봉만
/// 담아 오고 나머지 461행을 비워 둔 채 같은 1.1초를 썼다.
fn daily_default_back(period: &str) -> i64 {
    let pages = daily_max_pages(period, None) as i64;
    (daily_live_max_back(period) * pages).min(DAILY_MAX_BACK_DAYS)
}

/// 일봉 계열 요청 하나가 쓰는 **세 개의 서로 다른 하한**.
///
/// 종전에는 셋이 전부 같은 값(`days.unwrap_or(1200)`)이었고, 그래서 "LS 콜을
/// 아끼려고 고른 창"이 그대로 **디스크 읽기 창**이 됐다. 그것이 이번 회귀다 —
/// 월봉 스토어 188행(2011-01-31~)을 갖고도 화면에 41봉(2023-04~)만 나갔다.
/// 셋을 갈라 두면 각각이 자기 이유를 갖는다.
#[derive(Clone, Debug, PartialEq, Eq)]
struct DailyWindows {
    /// 요청이 명시한 폭(clamp 후). 미지정이면 `None`.
    explicit_days: Option<u32>,
    /// 요청이 명시한 하한 날짜. 미지정이면 `None`.
    explicit_sdate: Option<String>,
    /// **스토어 사용 문턱.** "종전 화면이 보던 폭을 스토어가 덮는가."
    ///
    /// 미지정일 때 이 값을 [`daily_default_back`] 처럼 넓히면 안 된다 — 2011년까지
    /// 판 월봉 스토어가 "41년 전을 안 덮는다"는 이유로 매번 LS 로 떨어져 스토어가
    /// 무용지물이 된다. 반대로 좁히면 얕은 스토어로 갈아타며 화면이 짧아진다.
    /// 그래서 종전 값([`DAILY_LEGACY_DEFAULT_DAYS`])에 묶는다.
    guard_sdate: String,
    /// **스토어 미스 시 LS 하한.** 이미 지불하기로 한 페이지가 담는 만큼
    /// ([`daily_default_back`]) — 콜 수는 종전과 같고 깊이만 는다.
    fetch_sdate: String,
    /// **스토어 읽기 하한.** 요청이 명시했을 때만 존재한다(`None` = 전량).
    ///
    /// 스토어 읽기는 LS 콜이 0 이라 창으로 아낄 비용이 없고, 자르면 그만큼 화면이
    /// 얕아질 뿐이다. 15년치를 적재해 놓고 3년만 그리면 백필한 의미가 없다.
    store_floor: Option<i64>,
}

fn daily_windows(period: &str, edate: &str, days_arg: Option<u32>) -> DailyWindows {
    let explicit_days = days_arg.map(|d| d.clamp(1, DAILY_MAX_BACK_DAYS as u32));
    let explicit_sdate = explicit_days.map(|d| us_session::shift_yyyymmdd(edate, -(d as i64)));
    let guard_sdate = explicit_sdate
        .clone()
        .unwrap_or_else(|| us_session::shift_yyyymmdd(edate, -(DAILY_LEGACY_DEFAULT_DAYS as i64)));
    let fetch_sdate = explicit_sdate
        .clone()
        .unwrap_or_else(|| us_session::shift_yyyymmdd(edate, -daily_default_back(period)));
    let store_floor = explicit_sdate.as_deref().map(|s| store_floor_ts(s, false));
    DailyWindows {
        explicit_days,
        explicit_sdate,
        guard_sdate,
        fetch_sdate,
        store_floor,
    }
}

/// 스토어 미스 경로가 읽기 페이지 상한에 걸렸을 때의 사유 문장.
///
/// "그게 전부"가 아니라 "여기서 우리가 끊었다"라고 말해야 화면이 조용히
/// 완결된 척하지 않는다. 해소 방법(백필)까지 함께 적는다 — 한 번 백필되면 이
/// 종목·주기는 스토어 히트가 되어 캡 자체가 경로에서 사라진다.
#[cfg(test)]
fn daily_read_cap_reason(max_pages: u32) -> String {
    format!(
        "읽기 페이지 상한 {max_pages}p(최대 {}행)에 걸렸다 — LS 에 더 남아 있을 수 있다. \
         이 종목·주기가 백필되면 스토어에서 전량 나가고 이 상한은 경로에서 사라진다.",
        max_pages as u64 * crate::ls_rest::OVERSEAS_CHART_PAGE_ROWS as u64
    )
}

/// 분봉이 요청 폭을 못 채웠을 때의 사유 문장.
fn minute_read_cap_reason(max_pages: u32, days: u32) -> String {
    format!(
        "요청 폭 {days}거래일을 읽기 페이지 상한 {max_pages}p 안에서 못 채웠다 — \
         LS 에 더 남아 있을 수 있다."
    )
}

/// 응답 봉 수 상한(`limit`)의 **기본값** — 주기 계열마다 다르다.
///
/// 분봉은 종전 3,000 그대로다(이론 최대가 1분봉 5거래일 = 6,600행이고 데스크는
/// `days=1` 로 1,320행만 쓴다).
///
/// 일봉 계열만 20,000 으로 올린다. 스토어의 존재 이유가 깊이인데 기본값 3,000 이
/// 그것을 12년에서 자르기 때문이다 — 실측 `candle-store/us/D/AAPL.csv` 3,922행
/// (2011-01-03~). 20,000 은 하한 1985-01-01 까지의 미장 거래일 수(약 10,300)보다
/// 크므로 **어떤 정상 히스토리도 이 기본값에 걸리지 않는다**. 요청이 `limit` 을
/// 명시하면 그 값이 이긴다(상한 200,000 은 그대로).
fn default_limit(ncnt: Option<u32>) -> usize {
    if ncnt.is_some() {
        3_000
    } else {
        20_000
    }
}

/// **미장 라이브 레그를 실제로 불러야 하는가** — 국장
/// `candle_store::daily_live_leg_needed` 의 미장 판이다.
///
/// 국장 첫 로드가 4.39초 → 0.036초가 된 이유의 절반이 이 가드였다(나머지 절반은
/// 스토어 꼬리 읽기). 미장에는 같은 가드가 없어서, **스토어가 이미 마지막 거래일까지
/// 차 있고 세션도 닫혀 있는 구간**에도 요청마다 LS 1콜이 나간다. 그 1콜은 전액
/// `LsAuth::pace` 전역 게이트(계정당 1.1초)라 실측 미장 일봉 콜드 로드 1.07~1.22초의
/// 대부분이었다(스토어만 읽는 `include_today=0` 은 같은 종목 0.015~0.025초).
///
/// 판정:
/// 1. 지금 세션이 열려 있다 → 진행 중 봉이 체결마다 변하므로 **필요하다**.
/// 2. 닫혀 있다 → 봉이 존재할 수 있는 **마지막 거래일**까지 스토어가 차 있으면
///    LS 가 더할 것이 없다. 거래일은 `us_session::at().trading_date` 에서 주말을
///    거슬러 올라가 찾는다(야간 주간거래가 익일 거래일에 속하는 규약을 그대로 탄다).
///
/// **공휴일은 판정하지 않는다** — 엔진에 미장 휴장 달력이 없다. 그래서 휴장일에는
/// 가드가 통과되어 헛콜 1회가 남는다(캐시가 흡수한다). 없는 달력을 지어내 실제
/// 거래일의 오늘 봉을 잃는 쪽이 훨씬 나쁘다(국장 가드와 같은 판단).
pub(crate) fn us_live_leg_needed(store_to: &str, now_ts: i64) -> bool {
    let state = us_session::at(now_ts);
    if state.open {
        return true;
    }
    let Ok(store_date) = chrono::NaiveDate::parse_from_str(store_to, "%Y%m%d") else {
        return true;
    };
    let Ok(mut last_possible) = chrono::NaiveDate::parse_from_str(&state.trading_date, "%Y-%m-%d")
    else {
        return true;
    };
    for _ in 0..7 {
        if !matches!(
            chrono::Datelike::weekday(&last_possible),
            chrono::Weekday::Sat | chrono::Weekday::Sun
        ) {
            break;
        }
        last_possible = last_possible.pred_opt().unwrap_or(last_possible);
    }
    store_date < last_possible
}

/// g3204 `D` 현재 봉은 정규장이 열린 뒤부터 AFTER 종료까지만
/// 조회한다. daytime/premarket에 provider가 미래 거래일 라벨을 먼저
/// 돌려주더라도 공식 정규장 D로 승격하면 안 된다. W/M/Y는 기존
/// 기간 버킷 규약을 유지한다.
fn official_daily_live_leg_allowed(period: &str, now_ts: i64) -> bool {
    if period != "D" {
        return true;
    }
    matches!(
        us_session::at(now_ts).code,
        us_session::REGULAR | us_session::AFTER
    )
}

/// 두 `YYYYMMDD` 사이의 캘린더 일수(`to - from`). 형식이 아니면 `None`.
fn calendar_days_between(from: &str, to: &str) -> Option<i64> {
    let parse = |s: &str| chrono::NaiveDate::parse_from_str(s, "%Y%m%d").ok();
    let (a, b) = (parse(from)?, parse(to)?);
    Some((b - a).num_days())
}

// --- 핸들러 ----------------------------------------------------------------

#[derive(Debug, Deserialize)]
pub(crate) struct OverseasChartQuery {
    /// NAS|NYS|AMS|81|82 (기본 나스닥 82)
    exchange: Option<String>,
    /// 1m|3m|…|240m | D|W|M|Y (기본 1m)
    period: Option<String>,
    /// all|pre|regular|after|daytime (기본 all). **표시 필터일 뿐 조회 축이 아니다** —
    /// LS 해외 차트 TR 에는 세션 파라미터가 없고 `exchcd` 도 81/82 두 값뿐이다.
    session: Option<String>,
    /// 분봉: 최근 몇 거래일(주기별 기본/상한 — `default_minute_days`/`max_minute_days`).
    ///
    /// 일봉 계열: 며칠 전까지. **미지정은 "폭 제한 없음"이다** — 스토어가 있으면
    /// 가진 것 전부, 없으면 이미 지불하는 페이지가 담는 만큼(`daily_default_back`).
    /// 종전에는 미지정이 1,200일 창이었고 그 창이 스토어 읽기에까지 걸려
    /// 월봉 188행을 41봉으로 잘랐다.
    days: Option<u32>,
    /// 현지(ET) 조회 상한 YYYYMMDD. 기본 ET 오늘 — KST 오늘을 쓰면 KST 09시~자정
    /// 사이에 미장 당일이 통째로 빠지거나 하루 앞서 나간다.
    to: Option<String>,
    /// 반환 봉 수 상한(최신 우선). 기본 3000.
    limit: Option<usize>,
    /// 진행 중(오늘) 거래일 봉을 포함할지. **이 경로는 기본 ON** 이다.
    ///
    /// 국장 `/api/candles/:code` 는 기본 OFF(옵트인)인데, 그건 그 엔드포인트 하나가
    /// 차트와 백테스트를 겸해서 fail-safe 를 택한 것이다. 이 경로는 지금 **차트
    /// 전용**이고, 기본을 OFF 로 두면 스토어 도입 순간 화면에서 오늘 봉이 사라진다
    /// (요구: 중간에 화면이 깨지면 안 된다). 백테스터·워치봇이 미장 스토어를 읽기
    /// 시작하는 시점에 국장과 같은 옵트인 규약으로 맞춘다.
    include_today: Option<String>,
    /// Initial is interactive; reconnect/session transition re-enter UC budget.
    validation: Option<String>,
}

/// UC-3 테스트가 실제 라우트를 부르기 위한 최소 질의(다른 필드는 기본값).
#[cfg(test)]
pub(crate) fn uc3_test_query(
    period: &str,
    to: &str,
    days: Option<u32>,
    include_today: bool,
) -> OverseasChartQuery {
    OverseasChartQuery {

        exchange: Some("NAS".into()),
        period: Some(period.into()),
        session: Some("all".into()),
        days,
        to: Some(to.into()),
        limit: None,
        include_today: Some(if include_today { "1" } else { "0" }.into()),

        validation: None,
    }
}

/// K2-5/D14-c: 분봉 차트의 `pre`/`regular`/`after` 는 폐기된 「정규장만」 모드다.
/// 분봉은 전 세션 실제 관측 봉을 시간순 한 줄로 보여 주므로 라우트가 그 토큰을
/// `None`(응답 `session: "all"`)으로 정규화한다. `daytime` 은 자기 필터를 유지하고,
/// 일봉 계열(`ncnt.is_none()`)의 세션 필터는 기존 바이트 그대로 둔다.
fn normalize_chart_session(
    ncnt: Option<u32>,
    token: Option<&'static str>,
) -> Option<&'static str> {
    match token {
        Some(code)
            if ncnt.is_some()
                && matches!(
                    code,
                    us_session::PREMARKET | us_session::REGULAR | us_session::AFTER
                ) =>
        {
            None
        }
        _ => token,
    }
}

/// 분봉 한 칸의 끝(절대 epoch). 봉 라벨은 구간 **시작**이므로 주기만큼 더한다.
/// 세션 경계를 넘는 240m 봉(16:00~20:00)도 이 끝 시각으로 판정한다.
fn chronological_minute_end(start: i64, minutes: u32) -> i64 {
    start + i64::from(minutes.max(1)) * 60
}

/// 시간순 미장 분봉에 포함되는가 — 프리·정규·애프터로 시작하고 끝나며 같은
/// 거래일이어야 한다(WTS `is_us_chronological_minute_bar` 와 같은 계약).
/// 주간거래(`daytime`, ET 20:00~04:00) 봉은 시간순 한 줄에서 제외된다.
fn is_us_chronological_minute_bar(start: i64, minutes: u32) -> bool {
    let end = chronological_minute_end(start, minutes);
    let first = us_session::at(start);
    let last = us_session::at(end - 1);
    let chronological = |code| {
        matches!(
            code,
            us_session::PREMARKET | us_session::REGULAR | us_session::AFTER
        )
    };
    chronological(first.code) && chronological(last.code) && first.trading_date == last.trading_date
}

/// `include_today` 파싱 — 이 경로는 **기본 true**(위 필드 주석의 근거).
fn parse_include_today(raw: Option<&str>) -> bool {
    crate::store_routes::parse_include_today_or(raw, true)
}

/// GET /api/ls/overseas/candles/:symbol — LS 해외주식 차트(분/일주월년).
pub(crate) async fn ls_overseas_candles(
    state: State<Arc<EngineState>>,
    symbol: Path<String>,
    query: Query<OverseasChartQuery>,
) -> Result<Json<Value>, ChartError> {
    crate::candle_trash::require_visible(&state.data_root, "equity_us", &symbol.0)
        .map_err(|reason| (StatusCode::CONFLICT, Json(json!({"status":"not_collected", "reason":reason}))))?;
    let validation = query
        .validation
        .as_deref()
        .is_some_and(|v| matches!(v, "reconnect" | "session_transition" | "periodic"));
    let identity = crate::us_ticker_identity::annotation(&symbol.0.trim().to_ascii_uppercase());
    let answer = crate::us_chart_lane::VALIDATION
        .scope(validation, ls_overseas_candles_inner(state, symbol, query))
        .await;
    match answer {
        Ok(Json(body)) => {
            let mut body = body;
            body["ticker_identity"] = identity;
            Ok(Json(body))
        }
        Err((status, Json(mut body))) => {
            body["ticker_identity"] = identity;
            Err((status, Json(body)))
        }
    }
}

async fn ls_overseas_candles_inner(
    State(state): State<Arc<EngineState>>,
    Path(symbol): Path<String>,
    Query(q): Query<OverseasChartQuery>,
) -> Result<Json<Value>, ChartError> {
    let symbol = symbol.trim().to_ascii_uppercase();
    if symbol.is_empty() || symbol.len() > 16 {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "symbol required (1~16자)" })),
        ));
    }
    // 거래소 축은 요청값 > 유니버스 매니페스트 > 기본값(나스닥) 순으로 정한다.
    // 매니페스트 경유는 LS 콜 0 이고, 그래서 `exchange` 를 안 싣는 호출자도
    // 워치리스트/피드에 있는 NYSE 종목(GE·IBM·KO)에서 0봉을 보지 않는다.
    let (exchcd, mut exchange_basis) =
        resolve_exchcd(&state.data_root, q.exchange.as_deref(), &symbol);
    let (ncnt, period) = normalize_period(q.period.as_deref());
    // 세션 토큰 해석은 계약본 판정기에 위임한다(데스크 탭 id `pre` 와 버스 코드
    // `premarket` 을 모두 받는다). 미상/`all` 은 None = 전체.
    let session_filter = normalize_chart_session(
        ncnt,
        us_session::parse_session_token(q.session.as_deref()),
    );
    // 기본 상한은 주기 계열마다 다르다(`default_limit`) — 일봉 계열에서 종전 3,000
    // 은 15년치를 적재해 놓고 12년만 내보내는 값이었다.
    let limit = q
        .limit
        .unwrap_or_else(|| default_limit(ncnt))
        .clamp(1, 200_000);
    // 상한은 **ET 오늘**이 기본이다(위 필드 주석 참조).
    let edate =
        q.to.as_deref()
            .map(str::trim)
            .filter(|s| s.len() == 8 && s.bytes().all(|b| b.is_ascii_digit()))
            .map(str::to_string)
            .unwrap_or_else(us_session::today_local_yyyymmdd);

    let include_today = parse_include_today(q.include_today.as_deref());
    let base_include_today = include_today;
    // `include_today` 도 캐시 키에 들어간다 — 안 넣으면 옵트아웃 요청이 오늘 봉이
    // 들어 있는 캐시를 그대로 받아 "확정만"이라는 계약이 거짓말이 된다.
    let today_token = if base_include_today { "t1" } else { "t0" };
    // 캐시 키는 **거래소 축의 함수**다. 반대 축 재조회(아래 4단계)가 자기 키에
    // 따로 캐시돼야 재조회가 TTL 안에서 한 번만 나간다(규칙 7: 계정 전역 1.1초 게이트).
    let key_for = |exchcd: &str| -> String {
        let chart_namespace = "legacy";
        match ncnt {
            Some(n) => {
                let days = normalize_minute_days(q.days, n);
                format!(
                    "{exchcd}{symbol}|g3203|{n}|{days}|{edate}|{today_token}|{}|{BAR_LABEL_CACHE_TOKEN}",
                    chart_namespace
                )
            }
            None => {
                // **미지정은 `auto` 라는 자기 이름을 갖는다.** 종전처럼 `1200` 으로
                // 접어 넣으면 "폭을 지정하지 않았다"(= 스토어 전량)와 "1,200일을
                // 요청했다"(= 창 적용)가 같은 엔트리를 공유해, 한쪽의 잘린 본문이
                // 다른 쪽으로 새어 나간다.
                let days = q
                    .days
                    .map(|d| d.clamp(1, DAILY_MAX_BACK_DAYS as u32).to_string())
                    .unwrap_or_else(|| "auto".to_string());
                format!(
                    "{exchcd}{symbol}|g3204|{period}|{days}|{edate}|{today_token}|{}|{BAR_LABEL_CACHE_TOKEN}",
                    chart_namespace
                )
            }
        }
    };
    let (ttl, stale_ttl, budget) = match ncnt {
        Some(_) => (MINUTE_TTL, MINUTE_STALE, MINUTE_BUDGET),
        None => (DAILY_TTL, DAILY_STALE, DAILY_BUDGET),
    };
    let cache_key = key_for(exchcd);
    let periodic = q.validation.as_deref().map(str::trim) == Some("periodic");
    // UC-4: a periodic D/W/M/Y check re-completes only the D forming leg under
    // the UC budget; the official base keeps its cache (no extra g3204 walk).
    let bypass_cache = crate::us_chart_lane::validation() && !(periodic && ncnt.is_none());

    // 1) 신선한 캐시. 세션 필터/limit 은 캐시 뒤에 적용하므로 세션 탭 전환은 LS 콜 0.
    //    스토어 읽기(디스크 파싱)도 이 캐시가 흡수한다.
    if let Some(hit) = load_cache(&cache_key, false).filter(|_| !bypass_cache) {
        return Ok(Json(with_exchange_basis(
            render(
                        &symbol,
                        exchcd,
                        period,
                        ncnt,
                        session_filter,
                        limit,
                        &hit,
                        false,
                        None,
                    ),
            exchange_basis,
        )));
    }

    // 2) **이 캐시 키의** 단일 비행. 잠금을 잡은 뒤 캐시를 다시 확인한다 — 앞선
    //    요청이 채웠으면 끝. 다른 키는 여기서 기다리지 않는다([`FETCH_GATES`]).
    let gate = fetch_gate(&cache_key);
    let _flight = gate.lock().await;
    if let Some(hit) = load_cache(&cache_key, false).filter(|_| !bypass_cache) {
        return Ok(Json(with_exchange_basis(
            render(
                        &symbol,
                        exchcd,
                        period,
                        ncnt,
                        session_filter,
                        limit,
                        &hit,
                        false,
                        None,
                    ),
            exchange_basis,
        )));
    }

    // 2-b) 동시 비행 수 제한. **이 대기는 예산 타임아웃 시계 밖**에 있어야 하므로
    //      `build_chart` 바로 앞에서 잡는다([`FETCH_MAX_INFLIGHT`] 근거 참조).
    //      캐시 히트는 여기까지 오지 않으므로 슬롯을 쓰지 않는다.
    // The F leg may take its own permit later, so this base permit is released
    // before rendering (never nested: two waiters holding one each would
    // deadlock the two-slot limiter).
    let slot = FETCH_SLOTS.acquire().await.ok();
    // UC-3: 이 조회가 저장본을 읽기 전의 교정 세대. 조회 도중 재수집이 저장본을 바꾸면
    // 이 결과는 캐시에 게시하지 않는다(교정 전 값이 교정 뒤 fresh 로 되살아나지 않게).
    let read_epoch = symbol_cache_epoch(&symbol);

    // 3) 스토어(과거) + LS(오늘) 조립. 스토어가 비면 종전 경로 그대로다.
    let fetched = build_chart(
        &state,
        state.ls_auth.as_ref(),
        &symbol,
        exchcd,
        period,
        ncnt,
        &edate,
        q.days,
        base_include_today,
        budget,
        None,
    )
    .await;

    match fetched {
        Ok(data) => {
            let mut data = Arc::new(data);
            #[cfg(test)]
            crate::us_chart_reconcile::test_hooks::publish_pause(&state.data_root).await;
            store_cache_at_epoch(
                &symbol,
                read_epoch,
                &cache_key,
                data.clone(),
                ttl,
                stale_ttl,
            );
            let mut exchcd = exchcd;
            // 4) **반대 축 1회 재조회.** 축을 우리가 추측했고(요청도 매니페스트도
            //    답이 없었다) LS 가 "자료 없음"으로 답했을 때만 돈다. 이 조건이
            //    아니면 LS 콜은 종전과 정확히 같다 — 계정 전역 1.1초 직렬 게이트를
            //    쓰는 백필·일봉 업데이터·수급과 같은 예산이라 조건을 좁게 잡았다.
            //    결과는 두 축 모두 자기 키에 캐시되므로 TTL 안에서 한 번만 나간다.
            if exchange_basis == exchange_basis::DEFAULT && is_genuine_empty(&data) {
                let alt = other_exchcd(exchcd);
                let alt_key = key_for(alt);
                let alt_data = match load_cache(&alt_key, false) {
                    Some(hit) => Some(hit),
                    None => build_chart(
                        &state,
                        state.ls_auth.as_ref(),
                        &symbol,
                        alt,
                        period,
                        ncnt,
                        &edate,
                        q.days,
                        base_include_today,
                        budget,
                        None,
                    )
                    .await
                    .map(|d| {
                        let d = Arc::new(d);
                        store_cache_at_epoch(
                            &symbol,
                            read_epoch,
                            &alt_key,
                            d.clone(),
                            ttl,
                            stale_ttl,
                        );
                        d
                    })
                    .map_err(|reason| {
                        // 재조회 실패는 원 응답을 덮지 않는다 — 원 축의 "자료 없음"이
                        // 여전히 우리가 아는 사실이다.
                        tracing::debug!(
                            "ls overseas chart {alt_key}: 반대 축 재조회 실패({reason})"
                        );
                    })
                    .ok(),
                };
                match alt_data {
                    Some(alt_data) if !alt_data.fetch.candles.is_empty() => {
                        // 알아낸 축을 **기억한다.** 안 그러면 다음 요청이 다시 82 로
                        // 시작해 여기서 남긴 빈 캐시에 히트하고 0봉을 돌려준다.
                        remember_probed_exchcd(&symbol, alt);
                        exchcd = alt;
                        exchange_basis = exchange_basis::RETRY_HIT;
                        data = alt_data;
                    }
                    // 두 축 모두 비었다 = 이 종목은 LS 미장 차트에 없다. 기억할
                    // 것이 없으므로 남기지 않는다(다음에 다시 확인한다).
                    Some(_) => exchange_basis = exchange_basis::RETRY_EMPTY,
                    None => {}
                }
            }
            drop(slot);
            Ok(Json(with_exchange_basis(
                render(
                            &symbol,
                            exchcd,
                            period,
                            ncnt,
                            session_filter,
                            limit,
                            &data,
                            false,
                            None,
                        ),
                exchange_basis,
            )))
        }
        Err(reason) => {
            drop(slot);
            // stale 폴백 — 있으면 사유와 함께 내준다. 빈 배열로 위장하지 않는다.
            if let Some(hit) = load_cache(&cache_key, true) {
                tracing::debug!("ls overseas chart {cache_key}: stale 응답({reason})");
                return Ok(Json(with_exchange_basis(
                    render(
                                &symbol,
                                exchcd,
                                period,
                                ncnt,
                                session_filter,
                                limit,
                                &hit,
                                true,
                                Some(&reason),
                            ),
                    exchange_basis,
                )));
            }
            tracing::debug!("ls overseas chart {cache_key}: {reason}");

            Err((
                StatusCode::BAD_GATEWAY,
                Json(json!({
                    "error": reason,
                    "symbol": symbol,
                    "exchange": exchange_label(exchcd),
                    "exchcd": exchcd,
                    "exchange_source": exchange_basis,
                    "period": ncnt.map(|n| format!("{n}m")).unwrap_or_else(|| period.to_string()),
                })),
            ))
        }
    }
}

/// LS 가 **"이 종목/구간에 자료가 없다"**고 답한 빈 결과인가(실패로 인한 0행이 아니라).
/// `genuine_empty` 는 `ls_rest` 가 IGW40011/0행 응답에서 세운다.
fn is_genuine_empty(data: &ChartResult) -> bool {
    data.fetch.candles.is_empty() && data.fetch.genuine_empty
}

// --- 스토어(과거) + LS(오늘) 조립 -------------------------------------------

/// 요청 구간 하한(현지 ET 날짜)을 스토어 ts 하한으로. 분봉은 그 날 00:00 ET 의
/// 절대 epoch, 일봉 계열은 그 날짜의 UTC 자정이다(두 계열의 ts 규약이 다르다).
fn store_floor_ts(sdate: &str, minute: bool) -> i64 {
    if minute {
        us_session::local_yyyymmdd_hhmmss_to_epoch(sdate, "000000")
    } else {
        us_session::local_yyyymmdd_hhmmss_to_epoch(sdate, "")
    }
}

/// 스토어 파일이 갖고 있는 사실. **파일을 통째로 읽지 않는다** —
/// [`crate::us_candle_store::coverage`] 가 첫 줄과 꼬리 4KB 만 본다.
///
/// 스토어를 쓰기로 결정하기 **전에** 부른다. 쓰든 안 쓰든 "이 종목을 어디까지
/// 팠나"는 응답이 말해야 하는 사실이고(요구 3), 그것을 스토어 사용 여부 뒤에
/// 숨기면 적재가 얕은 종목이 LS 폴백에 가려 영영 안 보인다.
#[derive(Clone, Default)]
struct StoreFacts {
    /// 실제로 읽어 낼 파일의 주기. 요청 타임프레임과 다를 수 있다(3m → 1m 집계).
    period: String,
    /// 가장 오래된 봉 / 가장 최신 봉의 현지(ET) 날짜 YYYYMMDD.
    from: String,
    to: String,
}

fn store_facts(data_root: &str, symbol: &str, timeframe: &str) -> StoreFacts {
    let Some(period) = crate::us_candle_store::backing_period(data_root, symbol, timeframe) else {
        return StoreFacts::default();
    };
    let (from, to) =
        crate::us_candle_store::coverage(data_root, &period, symbol).unwrap_or_default();
    StoreFacts { period, from, to }
}

/// 스토어 봉 + 라이브 봉을 **ts 키**로 병합(라이브 우선). 분봉 전용 —
/// 두 소스가 같은 `interval_start` 규약이라 ts 가 같으면 같은 봉이다.
fn merge_minute_by_ts(
    store: Vec<OverseasCandle>,
    live: Vec<OverseasCandle>,
) -> Vec<OverseasCandle> {
    let mut map: std::collections::BTreeMap<i64, OverseasCandle> =
        std::collections::BTreeMap::new();
    for c in store {
        map.insert(c.ts, c);
    }
    for c in live {
        map.insert(c.ts, c); // 오늘 봉이 스토어를 덮고 확장한다
    }
    map.into_values().collect()
}

/// 스토어 봉 + 라이브 봉을 **캘린더 버킷 키**로 병합(라이브 우선). 일봉 계열 전용.
///
/// ts 키를 쓰지 않는 이유는 국장 `series_fetch::merge_store_and_live_daily` 와 같다:
/// W/M/Y 는 진행 중 버킷이 날마다 다른 ts 로 오므로 ts 로만 보면 같은 주가 두 봉으로
/// 남는다. 미장 g3204 의 W/M/Y 스탬프 규약은 아직 미검증이라, 버킷 키로 접으면
/// 어느 규약이든(버킷 시작/마지막 거래일) 중복이 생기지 않는다.
fn merge_daily_by_bucket(
    store: Vec<OverseasCandle>,
    live: Vec<OverseasCandle>,
    period: &str,
) -> Vec<OverseasCandle> {
    if live.is_empty() {
        return store;
    }
    let timeframe = crate::series_fetch::normalize_signal_timeframe(period);
    let live_buckets: std::collections::HashSet<(i32, u32, u32)> = live
        .iter()
        .filter_map(|c| crate::series_fetch::calendar_bucket_key(c.ts, &timeframe))
        .collect();
    let mut out: Vec<OverseasCandle> = store
        .into_iter()
        .filter(|c| {
            crate::series_fetch::calendar_bucket_key(c.ts, &timeframe)
                .is_none_or(|k| !live_buckets.contains(&k))
        })
        .collect();
    out.extend(live);
    out.sort_by_key(|c| c.ts);
    out.dedup_by_key(|c| c.ts);
    out
}

/// 응답 본문 조립 — 확정 과거는 스토어-only, LS는 오늘 leg 전용이다.
#[allow(clippy::too_many_arguments)]
async fn build_chart(
    state: &Arc<EngineState>,
    ls: Option<&crate::ls_rest::LsAuth>,
    symbol: &str,
    exchcd: &'static str,
    period: &'static str,
    ncnt: Option<u32>,
    edate: &str,
    days_arg: Option<u32>,
    include_today: bool,
    budget: std::time::Duration,
    live_override: Option<OverseasChartFetch>,
) -> Result<ChartResult, String> {
    let now = chrono::Utc::now().timestamp();
    // UC-3: 이 조회가 이미 받은 API 응답(또는 대조 전 반환 사유)만 넘긴다 — 추가 호출
    // 없음(G2). 비교·journal·재수집은 별도 task 라 응답을 막지 않는다.
    let reconcile = |timeframe: &str,
                     api: Option<crate::us_chart_reconcile::ApiRows>,
                     store_error: Option<String>| {
        crate::us_chart_reconcile::dispatch(
            state,
            crate::us_chart_reconcile::Observation {
                symbol: symbol.to_string(),
                exchcd: exchcd.to_string(),
                timeframe: timeframe.to_string(),
                api,
                store_error,
                now,
            },
        );
    };
    let intraday = crate::intraday_adapter::begin_us(&state.data_root, edate, days_arg, ncnt, now);
    let history_snapshot = {
        let data_root = state.data_root.clone();
        tokio::task::spawn_blocking(move || {
            crate::historical_reader::HistoricalAuthorityProof::capture(&data_root)
                .map(crate::historical_reader::HistoricalReadSnapshot::new)
        })
        .await
        .map_err(|error| format!("historical_authority_unavailable: {error}"))?
        .map(Arc::new)
        .map_err(|error| format!("historical_authority_unavailable: {error}"))?
    };

    match ncnt {
        Some(n) => {
            let days = normalize_minute_days(days_arg, n);
            let known_closed = known_us_closed_dates(&state.data_root);
            let range = minute_range_plan(edate, days, include_today, now, &known_closed)?;
            // 하한은 넉넉하게 잡는다 — 주말·연휴 때문에 캘린더 일수와 거래일 수가
            // 어긋나므로 LS에는 넓게 요청한다. 이 값은 provider walk 경계일 뿐
            // **필수 스토어 범위가 아니다** — 그 범위는 `range.history_read_from`이다.
            // 그리고 `sdate == edate` 는 절대 만들지 않는다: LS 는 그 축약형을
            // "하한 없음"으로 해석해 날짜 범위를 무시하고 최신부터 통째로 준다
            // (국장 실측 근거는 series_fetch::bucket_start_yyyymmdd 주석).
            let sdate = us_session::shift_yyyymmdd(edate, -(days as i64 * 2 + 5));
            let max_pages = minute_max_pages(n, days);
            let timeframe = format!("{n}m");
            // 커버리지 조회는 스토어를 이번에 쓸지와 **무관하게** 한다 — 첫 줄 +
            // 꼬리 4KB 만 읽는 값싼 호출이고(`us_candle_store::coverage`), "이 종목을
            // 어디까지 팠나"는 응답이 언제나 말해야 하는 사실이다.
            let facts = store_facts(&state.data_root, symbol, &timeframe);
            let (store_from, store_to) = (facts.from.clone(), facts.to.clone());
            let history_floor_ts = range
                .history_read_from
                .as_deref()
                .map(|date| store_floor_ts(date, true));
            let history_ceil_ts = range
                .history_required_to
                .as_deref()
                .map(|date| store_floor_ts(&us_session::shift_yyyymmdd(date, 1), true));
            let stored = if minute_store_leg_usable(&range, &store_to) {
                load_us_store_proven_async(
                    state,
                    &history_snapshot,
                    symbol,
                    &timeframe,
                    history_floor_ts,
                    history_ceil_ts,
                )
                .await
                .inspect_err(|error| reconcile(&timeframe, None, Some(error.clone())))?
            } else {
                vec![]
            };
            let completed_history_covered = range.completed_trading_dates.is_empty()
                || (!stored.is_empty()
                    && range.history_read_from.as_deref().is_some_and(|floor| {
                        crate::us_candle_store::timeframe_covers_since(
                            &state.data_root,
                            symbol,
                            &timeframe,
                            floor,
                        )
                    }));
            let decision = minute_leg_decision(
                include_today,
                range.current_requested,
                completed_history_covered,
            );

            if decision == MinuteLegDecision::StoreMiss {
                let request = crate::candle_ingestion::submit_store_miss_async(
                    state.candle_ingestion.clone(),
                    crate::historical_reader::HistoricalKey {
                        asset: crate::historical_reader::AssetClass::EquityUs,
                        market: "us".to_string(),
                        symbol: symbol.to_string(),
                        timeframe: timeframe.clone(),
                        physical_id: None,
                        identity_map_revision: None,
                    },
                    history_floor_ts,
                    history_ceil_ts,
                )
                .await
                .map_err(|error| error.to_string())?;
                let reason = format!(
                    "candle-store range insufficient for {symbol}/{timeframe}; backfill={}",
                    request.idempotency_key
                );
                reconcile(
                    &timeframe,
                    None,
                    Some(format!("store_insufficient: {reason}")),
                );
                return Err(reason);
            }

            // 부분 스토어는 provider 결과와 이어 붙이지 않는다. 앞뒤 사이에 구멍이
            // 생긴 시계열보다 제한된 provider 결과 + `truncated` 고지가 낫다.
            let store_read_rows = stored.len();
            let store_bars: Vec<OverseasCandle> = if completed_history_covered {
                stored
                    .iter()
                    .map(|c| crate::us_candle_store::from_store_candle(c, true))
                    .filter(|c| minute_plan_contains(&range, c))
                    .collect()
            } else {
                Vec::new()
            };
            let store_used = !store_bars.is_empty();

            let mut prov = Provenance {
                source: if store_used { "store" } else { "" }.to_string(),
                store_from,
                store_to,
                store_read_rows,
                store_period: facts.period,
                store_used,
                // 분봉은 창이 곧 요청 폭이다 — `days`(거래일 수)가 미지정이어도
                // 주기별 기본 폭이 있고, 화면은 그 폭만 그린다. 일봉 계열처럼
                // "가진 것 전부"가 기본이 아니므로 언제나 창이 걸린 상태다.
                store_window_applied: true,
                store_window_from: range.history_read_from.clone().unwrap_or_default(),
                include_today,
                ..Default::default()
            };
            let mut fetch = OverseasChartFetch {
                tr: "g3203".to_string(),
                ..Default::default()
            };
            let mut live_bars: Vec<OverseasCandle> = Vec::new();
            if decision == MinuteLegDecision::FetchLive {
                // 스토어 miss도 **같은 요청 창·같은 페이지 상한·같은 예산**의 g3203
                // leg를 탄다. 과거 전량 walk를 되살리는 경로는 없다.
                // UC-4: a periodic check already joined the prior observation with
                // its connected tail. That combined
                // observation takes the place of the provider walk; every step
                // below (assessment, merge, UC-3 comparison) is unchanged.
                let live = match (live_override, ls) {
                    (Some(joined), _) => Ok(joined),
                    (None, Some(ls)) => tokio::time::timeout(
                        budget,
                        ls.fetch_overseas_minute_chart(
                            exchcd,
                            symbol,
                            n,
                            &sdate,
                            edate,
                            max_pages,
                            Some(&sdate),
                            // 읽기 경로는 벽시계 상한을 walk 에 넘기지 않는다 — 바깥
                            // `budget` 타임아웃이 이미 사용자 대기 시간을 묶고, 이 경로는
                            // 부분 결과를 스토어에 커밋하지 않으므로 취소돼도 잃을 진전이
                            // 없다(백필 레그와 다른 점이다).
                            None,
                        ),
                    )
                    .await
                    .map_err(|_| format!("LS 예산({budget:?}) 초과"))
                    .and_then(|r| r.map_err(|e| e.to_string())),
                    (None, None) => Err(
                        "LS central egress is not configured; 분봉 provider leg를 실행할 수 없다"
                            .to_string(),
                    ),
                };
                match live {
                    Ok(mut f) => {
                        if n == 1 {
                            prov.api_observation = Some(f.clone());
                        }
                        reconcile(
                            &timeframe,
                            Some(crate::us_chart_reconcile::ApiRows::from_fetch(&f)),
                            None,
                        );
                        let assessment = assess_minute_provider_fetch(
                            &range,
                            std::mem::take(&mut f.candles),
                            completed_history_covered,
                            f.truncated,
                            max_pages,
                            days,
                        );
                        let MinuteProviderAssessment {
                            candles,
                            received_rows,
                            truncated,
                            issue,
                        } = assessment;
                        live_bars = candles;
                        f.truncated = truncated;
                        fetch = f;
                        // provider가 실제 반환한 행수와 요청 필터 뒤 화면 행수를 분리한다.
                        // 과거 `to`를 무시한 120행을 0행/no_row로 지우면 시장 무자료와
                        // provider 범위 미확보를 구분할 수 없다.
                        prov.live_leg_rows = received_rows;
                        match issue {
                            Some(MinuteProviderIssue::RangeUnavailable(reason)) => {
                                prov.live_leg_outcome = "error".to_string();
                                prov.provider_error_class = "range_unavailable".to_string();
                                prov.provider_error_message = reason.clone();
                                prov.live_error = Some(reason.clone());
                                prov.truncated_reason = reason;
                            }
                            Some(MinuteProviderIssue::Incomplete(reason)) => {
                                prov.live_leg_outcome = "bars".to_string();
                                prov.provider_error_class = "range_incomplete".to_string();
                                prov.provider_error_message = reason.clone();
                                prov.truncated_reason = reason;
                            }
                            None => {
                                prov.live_leg_outcome = if live_bars.is_empty() {
                                    "no_row"
                                } else {
                                    "bars"
                                }
                                .to_string();
                            }
                        }
                        prov.source = if store_used {
                            if live_bars.is_empty() {
                                "store"
                            } else {
                                "store+live"
                            }
                        } else {
                            "live"
                        }
                        .to_string();
                    }
                    Err(reason) => {
                        // 완료 이력이 있으면 과거 봉 + current 실패 사유를 내준다.
                        // 쓸 수 있는 스토어도 없으면 사유 없는 빈 성공을 만들지 않고
                        // provider typed 오류를 그대로 위로 보낸다.
                        if !store_used {
                            return Err(reason);
                        }
                        tracing::debug!("us chart {symbol}: 분봉 LS 조회 실패({reason})");
                        prov.provider_error_class = "ls_g3203".to_string();
                        prov.provider_error_message = redact_provider_message(&reason);
                        prov.live_leg_outcome = "error".to_string();
                        prov.live_error = Some(prov.provider_error_message.clone());
                    }
                }
            } else {
                prov.live_leg_outcome = "skipped".to_string();
                prov.skipped_reason = if !include_today {
                    "include_today_disabled"
                } else if range.current_requested {
                    "current_already_covered"
                } else {
                    "requested_history_covered"
                }
                .to_string();
            }
            // 레그별 행수는 **응답에 실제로 남은 봉** 기준으로 센다. 병합·거래일
            // 컷 전 개수를 실으면 게이트웨이 분류(`store_rows>0 && live_rows>0`
            // → "store+ls")가 화면에 없는 봉을 근거로 삼는다.
            let live_ts: std::collections::HashSet<i64> = live_bars.iter().map(|c| c.ts).collect();
            let mut merged = merge_minute_by_ts(store_bars, live_bars);
            keep_recent_trading_days(&mut merged, days as usize);
            if fetch.truncated && prov.truncated_reason.is_empty() {
                prov.truncated_reason = minute_read_cap_reason(max_pages, days);
            }
            prov.live_rows = merged.iter().filter(|c| live_ts.contains(&c.ts)).count();
            prov.store_rows = merged.len() - prov.live_rows;
            fetch.candles = merged;
            finalize_current_bar_authority(&mut prov, &fetch.candles, period, ncnt, now);
            prov.intraday = Some(intraday.finish());
            Ok(ChartResult { fetch, prov })
        }
        None => {
            let win = daily_windows(period, edate, days_arg);
            let DailyWindows {
                explicit_sdate,
                guard_sdate,
                fetch_sdate: _,
                store_floor,
                explicit_days: _,
            } = win;

            // 라이브 레그(1페이지)가 스토어 최신일부터 오늘까지를 **한 번에** 덮을 수
            // 있어야 두 레그 사이에 구멍이 안 생긴다. 일봉 계열은 1페이지가 500행이라
            // 창을 넓혀도 콜이 늘지 않으므로, `back` 을 스토어 지연만큼 늘린다.
            // 그래도 모자라면(적재가 몇 년 멈춤) 스토어를 아예 쓰지 않는다.
            let facts = store_facts(&state.data_root, symbol, period);
            let base_back = daily_live_base_back(period);
            let need_back = calendar_days_between(&facts.to, edate).map(|d| d + 2);
            let back = need_back.unwrap_or(base_back).max(base_back);
            let store_bridgeable = need_back.is_some() && back <= daily_live_max_back(period);
            let ceil_ts = store_floor_ts(edate, false);
            let stored = if store_bridgeable {
                load_us_store_proven_async(
                    state,
                    &history_snapshot,
                    symbol,
                    period,
                    store_floor,
                    Some(ceil_ts),
                )
                .await
                .inspect_err(|error| reconcile(period, None, Some(error.clone())))?
            } else {
                vec![]
            };
            let covered = !stored.is_empty()
                && crate::us_candle_store::timeframe_covers_since(
                    &state.data_root,
                    symbol,
                    period,
                    &guard_sdate,
                );

            if !covered {
                let request = crate::candle_ingestion::submit_store_miss_async(
                    state.candle_ingestion.clone(),
                    crate::historical_reader::HistoricalKey {
                        asset: crate::historical_reader::AssetClass::EquityUs,
                        market: "us".to_string(),
                        symbol: symbol.to_string(),
                        timeframe: period.to_string(),
                        physical_id: None,
                        identity_map_revision: None,
                    },
                    store_floor,
                    Some(ceil_ts),
                )
                .await
                .map_err(|error| error.to_string())?;
                let reason = format!(
                    "candle-store range insufficient for {symbol}/{period}; backfill={}",
                    request.idempotency_key
                );
                reconcile(period, None, Some(format!("store_insufficient: {reason}")));
                return Err(reason);
            }

            let store_read_rows = stored.len();
            let mut store_bars: Vec<OverseasCandle> = stored
                .iter()
                .map(|c| crate::us_candle_store::from_store_candle(c, false))
                .collect();
            if !include_today {
                store_bars
                    .retain(|c| !crate::us_candle_store::is_unsettled_daily_bar(c.ts, period, now));
            }
            let mut prov = Provenance {
                source: "store".to_string(),
                store_from: facts.from,
                store_to: facts.to,
                store_read_rows,
                store_period: facts.period,
                store_used: true,
                store_window_applied: explicit_sdate.is_some(),
                store_window_from: explicit_sdate.clone().unwrap_or_default(),
                include_today,
                ..Default::default()
            };
            let mut fetch = OverseasChartFetch {
                tr: "g3204".to_string(),
                gubun: String::new(),
                ..Default::default()
            };
            let mut live_bars: Vec<OverseasCandle> = Vec::new();
            // 분봉과 같은 가드 — 닫힌 구간 + 최신 스토어에서는 LS 콜 0.
            let daily_leg_allowed = official_daily_live_leg_allowed(period, now);
            if include_today && daily_leg_allowed && us_live_leg_needed(&prov.store_to, now) {
                // 진행 중 버킷 + 스토어 지연 구간을 1페이지(500행)로 덮는다.
                // `back` 은 위에서 스토어 최신일까지 늘려 둔 값이다.
                let live_sdate = us_session::shift_yyyymmdd(edate, -back);
                let live = match ls {
                    Some(ls) => tokio::time::timeout(
                        budget,
                        ls.fetch_overseas_daily_chart(
                            exchcd,
                            symbol,
                            period,
                            &live_sdate,
                            edate,
                            1,
                            None,
                        ),
                    )
                    .await
                    .map_err(|_| format!("LS 예산({budget:?}) 초과"))
                    .and_then(|r| r.map_err(|e| e.to_string())),
                    None => {
                        Err("LS central egress is not configured; 오늘 봉은 생략한다".to_string())
                    }
                };
                match live {
                    Ok(f) => {
                        // quote seed 는 아래에서 따로 붙으므로 여기 행은 g3204 응답뿐이다.
                        reconcile(
                            period,
                            Some(crate::us_chart_reconcile::ApiRows::from_fetch(&f)),
                            None,
                        );
                        prov.source = "store+live".to_string();
                        fetch.gubun = f.gubun.clone();
                        fetch.market_open_local = f.market_open_local.clone();
                        fetch.market_close_local = f.market_close_local.clone();
                        fetch.timediff = f.timediff.clone();
                        fetch.pages = f.pages;
                        live_bars = f.candles;
                        prov.live_leg_rows = live_bars.len();
                        prov.live_leg_outcome = if live_bars.is_empty() {
                            "no_row"
                        } else {
                            "bars"
                        }
                        .to_string();
                    }
                    Err(reason) => {
                        tracing::debug!(
                            "us chart {symbol}/{period}: 오늘 봉 LS 조회 실패({reason})"
                        );
                        prov.provider_error_class = "ls_g3204".to_string();
                        prov.provider_error_message = redact_provider_message(&reason);
                        prov.live_leg_outcome = "error".to_string();
                        prov.live_error = Some(prov.provider_error_message.clone());
                    }
                }
            } else {
                prov.live_leg_outcome = "skipped".to_string();
                prov.skipped_reason = if !include_today {
                    "include_today_disabled"
                } else if !daily_leg_allowed {
                    "official_daily_not_open"
                } else {
                    "live_leg_not_needed"
                }
                .to_string();
            }
            // g3101에는 날짜가 없으므로 **정규장 안에서만** 날짜를 부여해 보존한다.
            // g3204가 이미 당일 행을 주더라도 16:00 뒤 no-row 회귀에 대비해 최신
            // 공식 OHLCV를 덮어 쓴다. AFTER에는 LS를 새로 호출하지 않고 같은 날짜로
            // 보존된 값만 읽는다. W/M/Y는 기간 누적 계약이 없어 금지한다.
            let now_session = us_session::at(now);
            let mut captured_seed: Option<LoadedRegularDailySeed> = None;
            // N15-R3-5: a failed capture is kept as an authority outcome.
            let mut seed_capture_failed = false;
            if quote_seed_capture_allowed(period, include_today, &now_session) {
                if let Some(ls) = ls {
                    match tokio::time::timeout(
                        budget,
                        ls.fetch_overseas_quote_detail(exchcd, symbol),
                    )
                    .await
                    {
                        Ok(Ok(payload)) => {
                            if let Some(seed) =
                                quote_seed_from_g3101(&payload, &now_session.trading_date)
                            {
                                preserve_regular_daily_seed(
                                    &state.data_root,
                                    exchcd,
                                    symbol,
                                    &seed,
                                    now,
                                );
                                captured_seed = Some(LoadedRegularDailySeed {
                                    candle: seed,
                                    captured_at: rfc3339_epoch(now),
                                });
                            }
                        }
                        Ok(Err(error)) => {
                            seed_capture_failed = true;
                            tracing::debug!("us chart {symbol}/D: g3101 quote seed 실패({error})")
                        }
                        Err(_) => {
                            seed_capture_failed = true;
                            tracing::debug!(
                                "us chart {symbol}/D: g3101 quote seed 예산({budget:?}) 초과"
                            )
                        }
                    }
                } else {
                    // No LS egress: the seed source could not be asked.
                    seed_capture_failed = true;
                }
            }
            let has_current_daily = live_bars
                .iter()
                .any(|bar| bar.trading_date == now_session.trading_date);
            let expected_store_date = now_session.trading_date.replace('-', "");
            let store_promoted =
                !prov.store_to.is_empty() && prov.store_to.as_str() >= expected_store_date.as_str();
            let overlay_allowed = quote_seed_overlay_allowed(
                period,
                include_today,
                &now_session,
                has_current_daily,
                store_promoted,
            );
            let seed = if overlay_allowed {
                captured_seed.or_else(|| {
                    load_regular_daily_seed(
                        &state.data_root,
                        exchcd,
                        symbol,
                        &now_session.trading_date,
                    )
                })
            } else {
                None
            };
            prov.quote_seed_outcome =
                quote_seed_outcome(overlay_allowed, seed.is_some(), seed_capture_failed)
                    .to_string();
            if let Some(seed) = seed {
                prov.quote_seed_ts = Some(seed.candle.ts);
                prov.provider_captured_at = seed.captured_at;
                prov.source = "store+quote_seed".to_string();
                live_bars.push(seed.candle);
            }
            // 분봉과 같은 이유로 레그별 행수는 **병합 뒤 남은 봉** 기준이다.
            let live_ts: std::collections::HashSet<i64> = live_bars.iter().map(|c| c.ts).collect();
            let merged = merge_daily_by_bucket(store_bars, live_bars, period);
            prov.live_rows = merged.iter().filter(|c| live_ts.contains(&c.ts)).count();
            prov.store_rows = merged.len() - prov.live_rows;
            fetch.candles = merged;
            finalize_current_bar_authority(&mut prov, &fetch.candles, period, ncnt, now);
            prov.intraday = Some(intraday.finish());
            Ok(ChartResult { fetch, prov })
        }
    }
}

/// BT #124: `read_required` waits on same-coordinate commits (up to 2s) and a
/// miss registers a request, so async callers read on the blocking pool.
async fn load_us_store_proven_async(
    state: &Arc<EngineState>,
    snapshot: &Arc<crate::historical_reader::HistoricalReadSnapshot>,
    symbol: &str,
    timeframe: &str,
    required_start_ts: Option<i64>,
    required_end_ts: Option<i64>,
) -> Result<Vec<crate::candle::Candle>, String> {
    let (state, snapshot) = (state.clone(), snapshot.clone());
    let (symbol, timeframe) = (symbol.to_string(), timeframe.to_string());
    tokio::task::spawn_blocking(move || {
        load_us_store_proven(&state, &snapshot, &symbol, &timeframe, required_start_ts, required_end_ts)
    })
    .await
    .map_err(|error| format!("historical_data_unavailable: store read task failed: {error}"))?
}

#[cfg(test)]
static LOAD_US_STORE_THREADS: std::sync::Mutex<Vec<(String, std::thread::ThreadId)>> =
    std::sync::Mutex::new(Vec::new());

pub(crate) fn load_us_store_proven(
    state: &EngineState,
    snapshot: &crate::historical_reader::HistoricalReadSnapshot,
    symbol: &str,
    timeframe: &str,
    required_start_ts: Option<i64>,
    required_end_ts: Option<i64>,
) -> Result<Vec<crate::candle::Candle>, String> {
    #[cfg(test)]
    LOAD_US_STORE_THREADS.lock().unwrap().push((symbol.to_string(), std::thread::current().id()));
    let period = crate::us_candle_store::backing_period(&state.data_root, symbol, timeframe)
        .ok_or_else(|| {
            format!("historical_data_unavailable: no US backing period for {symbol}/{timeframe}")
        })?;
    let key = crate::historical_reader::HistoricalKey {
        asset: crate::historical_reader::AssetClass::EquityUs,
        market: "us".to_string(),
        symbol: symbol.to_string(),
        timeframe: period,
        physical_id: None,
        identity_map_revision: None,
    };
    state
        .historical_candles
        .load_required_http(
            &state.data_root,
            key.clone(),
            &format!("desk-us:{timeframe}"),
            required_start_ts,
            required_end_ts,
            snapshot,
            || {
                crate::historical_reader::read_required_http(
                    &state.data_root,
                    key,
                    None,
                    None,
                    state.candle_ingestion.as_ref(),
                )
                .map_err(|error| format!("historical_data_unavailable: {error}"))?;
                let candles = crate::us_candle_store::read_for_timeframe(
                    &state.data_root,
                    symbol,
                    timeframe,
                    required_start_ts,
                    required_end_ts,
                );
                if candles.is_empty() {
                    Err("historical_data_unavailable: proved store conversion is empty".into())
                } else {
                    Ok(candles)
                }
            },
        )
        .map(|candles| candles.to_vec())
        .map_err(|error| format!("historical_data_unavailable: {error}"))
}

fn json_f64(block: &Value, key: &str) -> f64 {
    block
        .get(key)
        .and_then(|value| {
            value.as_f64().or_else(|| {
                value
                    .as_str()
                    .and_then(|raw| raw.replace(',', "").trim().parse::<f64>().ok())
            })
        })
        .filter(|value| value.is_finite())
        .unwrap_or(0.0)
}

fn redact_provider_message(raw: &str) -> String {
    let compact = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    let lower = compact.to_ascii_lowercase();
    let cut = [
        "authorization",
        "access_token",
        "appsecret",
        "app_secret",
        "bearer ",
        "client_secret",
    ]
    .iter()
    .filter_map(|needle| lower.find(needle))
    .min()
    .unwrap_or(compact.len());
    let mut safe: String = compact[..cut].chars().take(240).collect();
    if cut < compact.len() {
        safe.push_str("[REDACTED]");
    }
    safe
}

fn regular_daily_seed_path(data_root: &str) -> std::path::PathBuf {
    std::path::Path::new(data_root)
        .join("candle-store")
        .join("_us_regular_daily_seeds.json")
}

fn regular_daily_seed_key(exchcd: &str, symbol: &str) -> String {
    format!("{}|{}", exchcd.trim(), symbol.trim().to_ascii_uppercase())
}

fn complete_daily_seed(seed: &StoredRegularDailySeed) -> bool {
    seed.close > 0.0
        && seed.open > 0.0
        && seed.high >= seed.open.max(seed.close)
        && seed.low > 0.0
        && seed.low <= seed.open.min(seed.close)
        && seed.volume > 0.0
}

fn preserve_regular_daily_seed(
    data_root: &str,
    exchcd: &str,
    symbol: &str,
    seed: &OverseasCandle,
    captured_at: i64,
) {
    let _guard = REGULAR_DAILY_SEED_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let path = regular_daily_seed_path(data_root);
    let mut ledger: RegularDailySeedLedger = crate::backfill_util::load_progress_json(&path);
    ledger.version = 1;
    ledger.seeds.insert(
        regular_daily_seed_key(exchcd, symbol),
        StoredRegularDailySeed {
            trading_date: seed.trading_date.clone(),
            captured_at: rfc3339_epoch(captured_at),
            ts: seed.ts,
            open: seed.open,
            high: seed.high,
            low: seed.low,
            close: seed.close,
            volume: seed.volume,
            amount: seed.amount,
        },
    );
    crate::backfill_util::save_progress_json(&path, &ledger);
}

struct LoadedRegularDailySeed {
    candle: OverseasCandle,
    captured_at: String,
}

fn load_regular_daily_seed(
    data_root: &str,
    exchcd: &str,
    symbol: &str,
    trading_date: &str,
) -> Option<LoadedRegularDailySeed> {
    let _guard = REGULAR_DAILY_SEED_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let ledger: RegularDailySeedLedger =
        crate::backfill_util::load_progress_json(&regular_daily_seed_path(data_root));
    let seed = ledger.seeds.get(&regular_daily_seed_key(exchcd, symbol))?;
    if seed.trading_date != trading_date || !complete_daily_seed(seed) {
        return None;
    }
    Some(LoadedRegularDailySeed {
        captured_at: seed.captured_at.clone(),
        candle: OverseasCandle {
            ts: seed.ts,
            local_date: seed.trading_date.replace('-', ""),
            local_time: String::new(),
            trading_date: seed.trading_date.clone(),
            session: None,
            open: seed.open,
            high: seed.high,
            low: seed.low,
            close: seed.close,
            volume: seed.volume,
            amount: seed.amount,
        },
    })
}

/// 날짜 없는 g3101은 공식 정규장 안에서만 같은 날 D 시드로 캡처할 수 있다.
fn quote_seed_capture_allowed(
    period: &str,
    include_today: bool,
    session: &us_session::UsSessionState,
) -> bool {
    period == "D" && include_today && session.open && session.code == us_session::REGULAR
}

/// 보존 시드는 정규장 시작부터 full-session 정산(ET 20:00) 전까지만 결손을 메운다.
/// canonical store가 이미 같은 날짜를 승격했거나 g3204가 행을 주면 쓰지 않는다.
fn quote_seed_overlay_allowed(
    period: &str,
    include_today: bool,
    session: &us_session::UsSessionState,
    has_current_daily: bool,
    store_promoted: bool,
) -> bool {
    period == "D"
        && include_today
        && matches!(session.code, us_session::REGULAR | us_session::AFTER)
        && !has_current_daily
        && !store_promoted
}

/// N15-R3-5: the seed's authority outcome for this D. `applied` = the overlay
/// used a seed; when the overlay was needed but had no seed, a failed capture
/// (provider error, budget timeout or no LS egress) is `error`, otherwise
/// `no_row` (no complete same-date seed). Not needed = `not_applicable`.
fn quote_seed_outcome(overlay_allowed: bool, applied: bool, capture_failed: bool) -> &'static str {
    match (overlay_allowed, applied, capture_failed) {
        (false, _, _) => "not_applicable",
        (true, true, _) => "applied",
        (true, false, true) => "error",
        (true, false, false) => "no_row",
    }
}

/// g3101의 강타입 정규장 스냅샷 → D 전용 quote seed. 불완전 OHLCV는 거절한다.
fn quote_seed_from_g3101(payload: &Value, trading_date: &str) -> Option<OverseasCandle> {
    let block = payload.get("g3101OutBlock")?;
    let price = json_f64(block, "price");
    let open = json_f64(block, "open");
    let high = json_f64(block, "high");
    let low = json_f64(block, "low");
    let volume = json_f64(block, "volume");
    if !(price > 0.0
        && open > 0.0
        && high >= open.max(price)
        && low > 0.0
        && low <= open.min(price)
        && volume > 0.0)
    {
        return None;
    }
    let date = chrono::NaiveDate::parse_from_str(trading_date, "%Y-%m-%d").ok()?;
    let ts = date.and_hms_opt(0, 0, 0)?.and_utc().timestamp();
    Some(OverseasCandle {
        ts,
        local_date: trading_date.replace('-', ""),
        local_time: String::new(),
        trading_date: trading_date.to_string(),
        session: None,
        open,
        high,
        low,
        close: price,
        volume,
        amount: json_f64(block, "amount"),
    })
}

fn next_us_open_after(now: i64) -> i64 {
    let mut probe = now + 60;
    let end = now + 8 * 86_400;
    while probe <= end {
        if us_session::at(probe).open {
            return probe;
        }
        probe += 60;
    }
    now + 6 * 3600
}

fn next_regular_open_after(now: i64) -> i64 {
    let mut probe = now + 60;
    let end = now + 8 * 86_400;
    while probe <= end {
        let session = us_session::at(probe);
        if session.open && session.code == us_session::REGULAR {
            return probe;
        }
        probe += 60;
    }
    now + 24 * 3600
}

fn rfc3339_epoch(ts: i64) -> String {
    chrono::DateTime::from_timestamp(ts, 0)
        .map(|value| value.to_rfc3339())
        .unwrap_or_default()
}

/// D 현재 봉의 권위 단계가 바뀌는 다음 ET 경계(평일 09:30 / 16:00 / 20:00)를
/// TTL 상한으로 돌려준다. 경계가 기본 TTL보다 멀면 다음 정상 재조회가 다시 계산하므로
/// 표식을 세우지 않는다.
fn daily_authority_retry(now: i64, ttl: std::time::Duration) -> (i64, bool) {
    let default_retry = now + ttl.as_secs() as i64;
    let local = us_session::local_naive_from_epoch(now);
    let minute = local.time().hour() * 60 + local.time().minute();
    let weekend = matches!(local.weekday(), chrono::Weekday::Sat | chrono::Weekday::Sun);
    let hour = if !weekend && minute < 9 * 60 + 30 {
        Some(9)
    } else if minute < 16 * 60 {
        Some(16)
    } else if minute < 20 * 60 {
        Some(20)
    } else {
        None
    };
    let boundary_local = hour.and_then(|hour| {
        let minute = if hour == 9 { 30 } else { 0 };
        local.date().and_hms_opt(hour, minute, 0)
    });
    let Some(boundary_local) = boundary_local else {
        return (default_retry, false);
    };
    let boundary = us_session::local_naive_to_epoch(boundary_local);
    if boundary > now && boundary < default_retry {
        (boundary, true)
    } else {
        (default_retry, false)
    }
}

fn finalize_current_bar_authority(
    prov: &mut Provenance,
    candles: &[OverseasCandle],
    period: &str,
    ncnt: Option<u32>,
    now: i64,
) {
    let session = us_session::at(now);
    prov.trading_date = session.trading_date.clone();
    prov.expected_source_axis = "official_regular".to_string();
    let expected_ts = ncnt.map(|minutes| {
        let step = i64::from(minutes) * 60;
        now.div_euclid(step) * step
    });
    let expected_daily_bucket = if ncnt.is_none() {
        chrono::NaiveDate::parse_from_str(&session.trading_date, "%Y-%m-%d")
            .ok()
            .and_then(|date| date.and_hms_opt(0, 0, 0))
            .and_then(|date| {
                crate::series_fetch::calendar_bucket_key(
                    date.and_utc().timestamp(),
                    &crate::series_fetch::normalize_signal_timeframe(period),
                )
            })
    } else {
        None
    };
    let current = candles.iter().rev().find(|bar| {
        expected_ts
            .map(|expected| bar.ts == expected)
            .unwrap_or_else(|| {
                crate::series_fetch::calendar_bucket_key(
                    bar.ts,
                    &crate::series_fetch::normalize_signal_timeframe(period),
                ) == expected_daily_bucket
            })
    });
    prov.current_bar_ts = current.map(|bar| bar.ts);
    prov.expected_bucket = expected_ts
        .map(|ts| ts.to_string())
        .unwrap_or_else(|| session.trading_date.clone());
    prov.state_as_of = rfc3339_epoch(now);
    prov.current_bar_finality = current_bar_finality(period, ncnt, current.is_some(), now);
    prov.provider_finality =
        crate::provider_finality::current_provider_finality(current.is_some(), ncnt.is_some())
            .as_str()
            .to_string();
    if current.is_some() && prov.provider_captured_at.is_empty() {
        prov.provider_captured_at = prov.state_as_of.clone();
    }
    prov.authority_boundary_retry = false;
    if current.is_some_and(|bar| Some(bar.ts) == prov.quote_seed_ts) {
        prov.current_bar_state = "seeded".to_string();
        prov.current_bar_source = "quote_seed".to_string();
        let (retry, boundary) = daily_authority_retry(now, DAILY_TTL);
        prov.retry_at = rfc3339_epoch(retry);
        prov.authority_boundary_retry = boundary;
    } else if current.is_some() {
        prov.current_bar_state = "present".to_string();
        prov.current_bar_source = if prov.source.is_empty() {
            format!("ls_{}", if ncnt.is_some() { "g3203" } else { "g3204" })
        } else {
            prov.source.clone()
        };
        let ttl = if ncnt.is_some() {
            MINUTE_TTL
        } else {
            DAILY_TTL
        };
        let (retry, boundary) = if ncnt.is_none() && period == "D" {
            daily_authority_retry(now, ttl)
        } else {
            (now + ttl.as_secs() as i64, false)
        };
        prov.retry_at = rfc3339_epoch(retry);
        prov.authority_boundary_retry = boundary;
    } else if ncnt.is_none()
        && period == "D"
        && !matches!(session.code, us_session::REGULAR | us_session::AFTER)
    {
        prov.current_bar_state = "not_expected".to_string();
        prov.retry_at = rfc3339_epoch(next_regular_open_after(now));
    } else if !session.open {
        prov.current_bar_state = "not_expected".to_string();
        prov.retry_at = rfc3339_epoch(next_us_open_after(now));
    } else {
        prov.current_bar_state = "missing_retryable".to_string();
        prov.retry_at = rfc3339_epoch(now);
    }
}

fn current_bar_finality(period: &str, ncnt: Option<u32>, exists: bool, now: i64) -> String {
    if !exists {
        return String::new();
    }
    if ncnt.is_some() || period != "D" {
        return "forming".to_string();
    }
    let local = us_session::local_naive_from_epoch(now);
    let minute = local.time().hour() * 60 + local.time().minute();
    // g3204 당일 봉은 ET 20:00 에도 야간 정산 전 부분 거래량이다(2026-12-07 실측).
    // 저장 확정은 익일 평일 09:30 ET 이므로 그 전까지 "final" 로 표기하지 않는다.
    if minute < 16 * 60 {
        "forming"
    } else {
        "provisional"
    }
    .to_string()
}

// --- 캐시 ------------------------------------------------------------------

fn load_cache(key: &str, allow_stale: bool) -> Option<Arc<ChartResult>> {
    let cache = CHART_CACHE.lock().ok()?;
    let entry = cache.get(key)?;
    let expires_at = if allow_stale {
        entry.stale_expires_at
    } else {
        entry.fresh_expires_at
    };
    (std::time::SystemTime::now() < expires_at).then(|| entry.data.clone())
}

/// 캐시가 지금 들고 있는 총 봉 수.
fn cached_bars(cache: &std::collections::HashMap<String, CacheEntry>) -> usize {
    cache.values().map(|e| e.data.fetch.candles.len()).sum()
}

/// 교정 세대 확인 없이 게시한다 — 테스트 픽스처 전용. 라우트는 [`store_cache_at_epoch`].
#[cfg(test)]
fn store_cache(
    key: &str,
    data: Arc<ChartResult>,
    fresh_ttl: std::time::Duration,
    stale_ttl: std::time::Duration,
) {
    // 장중 결손은 다음 요청이 즉시 회복할 수 있어야 하므로 전혀 저장하지 않는다.
    if data.prov.current_bar_state == "missing_retryable" {
        return;
    }
    let Ok(mut cache) = CHART_CACHE.lock() else {
        return;
    };
    insert_cache(&mut cache, key, data, fresh_ttl, stale_ttl);
}

fn insert_cache(
    cache: &mut std::collections::HashMap<String, CacheEntry>,
    key: &str,
    data: Arc<ChartResult>,
    fresh_ttl: std::time::Duration,
    stale_ttl: std::time::Duration,
) {
    // 장중 결손은 다음 요청이 즉시 회복할 수 있어야 하므로 전혀 저장하지 않는다.
    if data.prov.current_bar_state == "missing_retryable" {
        return;
    }
    let now = std::time::SystemTime::now();
    let mut fresh_expires_at = now + fresh_ttl;
    let mut stale_expires_at = now + stale_ttl;
    if data.prov.current_bar_state == "not_expected" || data.prov.authority_boundary_retry {
        if let Ok(retry) = chrono::DateTime::parse_from_rfc3339(&data.prov.retry_at) {
            let retry = std::time::UNIX_EPOCH
                + std::time::Duration::from_secs(retry.timestamp().max(0) as u64);
            fresh_expires_at = fresh_expires_at.min(retry);
            stale_expires_at = stale_expires_at.min(retry);
        }
    }
    let over = |c: &std::collections::HashMap<String, CacheEntry>| {
        c.len() >= CACHE_MAX_ENTRIES || cached_bars(c) >= CACHE_MAX_BARS
    };
    if over(cache) {
        // 먼저 만료된 것부터 걷어 낸다(정확한 LRU 가 필요할 규모가 아니다).
        cache.retain(|_, e| now < e.stale_expires_at);
    }
    // 그래도 넘치면 오래된 것부터 하나씩 버린다. 엔트리 하나가 혼자 봉 상한을
    // 넘으면 캐시가 비고 루프가 끝난다(무한 루프 없음).
    while over(cache) {
        let Some(oldest) = cache
            .iter()
            .min_by_key(|(_, e)| e.stale_expires_at)
            .map(|(k, _)| k.clone())
        else {
            break;
        };
        cache.remove(&oldest);
    }
    cache.insert(
        key.to_string(),
        CacheEntry {
            fresh_expires_at,
            stale_expires_at,
            data,
        },
    );
}

/// UC-3 종목별 교정 세대. [`invalidate_symbol_cache`] 가 올리고, 조회는 읽기 전 값을
/// 잡아 두었다가 게시 때 비교한다. 잠금 순서는 항상 `CHART_CACHE` → `CACHE_EPOCHS`.
static CACHE_EPOCHS: std::sync::LazyLock<std::sync::Mutex<std::collections::HashMap<String, u64>>> =
    std::sync::LazyLock::new(|| std::sync::Mutex::new(std::collections::HashMap::new()));

pub(crate) fn symbol_cache_epoch(symbol: &str) -> u64 {
    let _cache = CHART_CACHE.lock();
    CACHE_EPOCHS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .get(&symbol.trim().to_ascii_uppercase())
        .copied()
        .unwrap_or(0)
}

/// 조회를 시작할 때의 교정 세대가 그대로일 때만 게시한다. 교정이 끼어들었으면 이 결과는
/// 응답으로만 쓰고 캐시에 남기지 않는다. 게시했으면 참.
fn store_cache_at_epoch(
    symbol: &str,
    read_epoch: u64,
    key: &str,
    data: Arc<ChartResult>,
    fresh_ttl: std::time::Duration,
    stale_ttl: std::time::Duration,
) -> bool {
    let Ok(mut cache) = CHART_CACHE.lock() else {
        return false;
    };
    let current = CACHE_EPOCHS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .get(&symbol.trim().to_ascii_uppercase())
        .copied()
        .unwrap_or(0);
    if current != read_epoch {
        return false;
    }
    insert_cache(&mut cache, key, data, fresh_ttl, stale_ttl);
    true
}

/// UC-3 재수집이 저장본을 바꾼 뒤 이 종목의 차트 캐시를 비우고 교정 세대를 올린다(두 거래소
/// 축 모두). 키는 `{exchcd(2)}{symbol}|…` 형식이다. 지워진 엔트리 수를 돌려준다.
pub(crate) fn invalidate_symbol_cache(symbol: &str) -> usize {
    let Ok(mut cache) = CHART_CACHE.lock() else {
        return 0;
    };
    *CACHE_EPOCHS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .entry(symbol.trim().to_ascii_uppercase())
        .or_insert(0) += 1;
    let prefix = format!("{}|", symbol.trim().to_ascii_uppercase());
    let before = cache.len();
    cache.retain(|key, _| !key.get(2..).is_some_and(|rest| rest.starts_with(&prefix)));
    before - cache.len()
}

#[cfg(test)]
pub(crate) fn reset_cache_for_test() {
    if let Ok(mut cache) = CHART_CACHE.lock() {
        cache.clear();
    }
}

// --- 응답 조립 --------------------------------------------------------------

/// 받아온 봉을 **가장 최근 `days` 개 거래일**로 자른다.
///
/// 캘린더 일수로 자르지 않는 이유: 주말·미국 공휴일·조기폐장을 서버가 알 수 없고
/// (LS 에 미장 캘린더 TR 이 없다), 토스 캘린더를 필수 의존으로 걸지 않기로 했다.
/// 응답에 실제로 존재하는 거래일 집합으로 자르면 그 지식이 아예 필요 없다.
///
/// 기준이 `local_date` 가 아니라 `trading_date` 인 이유: 야간 주간거래(ET 20:00~)는
/// 익일 거래일에 속하므로, 캘린더 일자로 자르면 ET 21:00 과 다음날 01:00 이 **같은
/// 세션인데도** 다른 날로 갈라져 오버나이트 곡선이 자정에서 두 조각 난다.
pub(crate) fn keep_recent_trading_days(candles: &mut Vec<OverseasCandle>, days: usize) {
    if days == 0 || candles.is_empty() {
        return;
    }
    let key = |c: &OverseasCandle| -> String {
        if c.trading_date.is_empty() {
            c.local_date.clone()
        } else {
            c.trading_date.clone()
        }
    };
    let mut dates: Vec<String> = candles.iter().map(key).collect();
    dates.sort();
    dates.dedup();
    if dates.len() <= days {
        return;
    }
    let floor = dates[dates.len() - days].clone();
    candles.retain(|c| key(c) >= floor);
}

/// LS 가 **끝 시각으로 라벨한** 분봉을 이 저장소 규약(구간 **시작** 라벨)으로 되돌린다.
///
/// # 왜 필요한가 (실측 2026-08-07 AAPL, exchcd=82)
/// LS `g3203` 은 봉을 그 구간의 끝 시각으로 라벨한다. 거래량이 증명한다 —
/// 정규장 개장 물량(1분봉 56,235주)이 `09:30` 이 아니라 `09:31` 봉에 있고, 종가
/// 크로스(74,588주)가 `16:00` 봉에 있다. 즉 `09:31` 봉 = `[09:30, 09:31)` 이다.
///
/// 세션 창은 반열림 `[start, end)` ([`us_session`])이라 **시작 순간**을 넣어야
/// 맞는다. 끝 라벨을 그대로 넣으면 경계마다 정확히 한 봉씩 밀려서
/// 개장 물량이 프리마켓 마지막 봉으로, 종가 크로스가 애프터 첫 봉으로 간다.
/// 봉 개수는 양쪽 다 같으므로(정규장 390봉) 카운트로는 드러나지 않는다.
///
/// # 왜 페치 경계에서 한 번만 부르는가
/// [`crate::ls_rest::parse_g3203_candles`] 는 LS 원문을 **무보정으로** 옮기는
/// 계층이다. 규약 변환을 파서에도 넣으면 두 번 밀리는(= `-2*ncnt분`) 사고가 열린다.
/// 그래서 유일한 호출 지점은 [`crate::ls_rest::OverseasChartFetch::finish_minute`]
/// (= `fetch_overseas_minute_chart` 안)이고, 이 함수는 그 한 곳에서만 불린다.
///
/// 종전에는 라우트 핸들러가 불렀다. 그 위치의 문제는 `fetch_overseas_minute_chart`
/// 를 직접 부르는 **다른 호출자**(미장 캔들 스토어 라이터)가 원문 끝 라벨을 받는다는
/// 것이다 — 그 값을 저장하면 화면과 한 주기 어긋난 시계열이 조용히 쌓인다.
///
/// 가드 둘: 아래 `ls_raw_g3203_labels_are_interval_end` 가 파서 쪽 이중 보정을 막고,
/// `ls_rest` 의 `fetch_boundary_emits_interval_start_while_the_parser_stays_interval_end`
/// 가 페치 경계에서 보정이 사라지는 것을 막는다.
///
/// # 국장은 손대지 않는다
/// 국장 LS 분봉(`t8452`, `parse_ls_minute_candles`)의 라벨 규약은 **미검증**이다
/// (스펙에 시작/끝 명시 없음, 공식 예시가 연속 구간이라 판별 불가, DB 적재분은
/// 전부 KIS 출처라 대조 불가). 같은 벤더의 같은 계열 TR 이라 끝 라벨일 가능성이
/// 높다는 것은 추측이므로, 프로브 1콜(`t8452` 005930 1분 — 연속매매 마지막 봉이
/// `151900`이면 시작 라벨, `152000`이면 끝 라벨)로 확정하기 전에는 건드리지 않는다.
pub(crate) fn relabel_minute_bars_to_interval_start(candles: &mut [OverseasCandle], ncnt: u32) {
    if ncnt == 0 {
        return;
    }
    let span = ncnt as i64 * 60;
    for c in candles.iter_mut() {
        // 일봉 계열(시각 없음)과 파싱 실패분은 손대지 않는다 — 라벨 규약이 다르다.
        if c.ts <= 0 || c.local_time.is_empty() {
            continue;
        }
        let start = c.ts - span;
        // 문자열이 아니라 epoch 에서 되돌린다. 자정 넘김(00:00 → 전날 23:5x)과
        // DST 갭(03:00 EDT 의 1분 전은 02:59 가 아니라 01:59 EST)을 문자열 뺄셈으로
        // 하면 없는 벽시계를 만들어 낸다.
        let (local_date, local_time) = us_session::local_yyyymmdd_hhmmss_from_epoch(start);
        // 세션·거래일은 **시작 순간**으로 다시 판정한다. `from_local(원문)` 을 쓰면
        // 시작이 전날로 넘어가는 봉(라벨 00:00 → 시작 23:59)을 표현할 수 없다.
        let state = us_session::at(start);
        c.ts = start;
        c.local_date = local_date;
        c.local_time = local_time;
        c.trading_date = state.trading_date;
        c.session = Some(state.code);
    }
}

/// 봉 하나를 응답 JSON 으로. `ts`(시작)와 `ts_end`/`local_time_end`(= LS 원문 라벨)를
/// **함께** 실어, 소비자가 "이 라벨이 시작이냐 끝이냐"를 다시 추측하지 않게 한다.
/// 필드 이름은 게이트웨이 디코더(`market_overseas_chart.go`)와 짝이라 바꾸면 안 된다.
fn candle_json(c: &OverseasCandle, span_secs: Option<i64>, origin: Option<&str>) -> Value {
    let mut obj = serde_json::Map::new();
    obj.insert("ts".into(), json!(c.ts));
    obj.insert("local_date".into(), json!(c.local_date));
    obj.insert("local_time".into(), json!(c.local_time));
    obj.insert("trading_date".into(), json!(c.trading_date));
    obj.insert("session".into(), json!(c.session));
    // 분봉만 구간 끝을 갖는다. 일봉 계열은 구간이 "그 거래일"이라 시각이 없다.
    if let Some(span) = span_secs {
        if !c.local_time.is_empty() {
            let ts_end = c.ts + span;
            let (end_date, end_time) = us_session::local_yyyymmdd_hhmmss_from_epoch(ts_end);
            obj.insert("ts_end".into(), json!(ts_end));
            obj.insert("local_date_end".into(), json!(end_date));
            obj.insert("local_time_end".into(), json!(end_time));
        }
    }
    obj.insert("open".into(), json!(c.open));
    obj.insert("high".into(), json!(c.high));
    obj.insert("low".into(), json!(c.low));
    obj.insert("close".into(), json!(c.close));
    obj.insert("volume".into(), json!(c.volume));
    obj.insert("amount".into(), json!(c.amount));
    if let Some(origin) = origin {
        obj.insert("origin".into(), json!(origin));
    }
    Value::Object(obj)
}

/// 세션 필터 적용 + `limit` 절삭(최신 우선) 후 JSON 조립.
#[allow(clippy::too_many_arguments)]
fn render(
    symbol: &str,
    exchcd: &str,
    period: &str,
    ncnt: Option<u32>,
    session_filter: Option<&'static str>,
    limit: usize,
    result: &ChartResult,
    stale: bool,
    error: Option<&str>,
) -> Value {
    let data = &result.fetch;
    let prov = &result.prov;
    // 세션별 개수는 **필터 전** 전체 기준으로 센다 — 프론트가 탭마다 재조회하지
    // 않고도 "이 세션엔 봉이 몇 개다"를 알 수 있어야 하고, 애프터 후반(ET 18:00~
    // 20:00)처럼 실제로 비는 구간을 가짜로 채우지 않고 정직하게 0 으로 보인다.
    let mut session_counts = serde_json::Map::new();
    for code in [
        us_session::DAYTIME,
        us_session::PREMARKET,
        us_session::REGULAR,
        us_session::AFTER,
        us_session::CLOSED,
    ] {
        let n = data
            .candles
            .iter()
            .filter(|c| c.session == Some(code))
            .count();
        session_counts.insert(code.to_string(), json!(n));
    }
    let unlabeled = data.candles.iter().filter(|c| c.session.is_none()).count();

    let mut rows: Vec<&OverseasCandle> = data
        .candles
        .iter()
        .filter(|c| match session_filter {
            // 세션 필터는 **정확히 일치**할 때만 통과시킨다. 라벨이 없는 봉
            // (일봉, 또는 시각이 깨진 행)을 슬쩍 끼워 넣으면 그게 곧 세션 혼입이다.
            Some(want) => c.session == Some(want),
            // 분봉의 세션 미지정(=`all`)은 프리·정규·애프터를 시간순 한 줄로
            // 내보낸다. 주간거래 봉만 제외한다(WTS 동일 계약, D14-c).
            None => ncnt.is_none_or(|minutes| is_us_chronological_minute_bar(c.ts, minutes)),
        })
        .collect();
    // `limit` 이 가진 것보다 크면 **가진 만큼 전부** 나간다(아래 drain 은 초과분
    // 에서만 돈다). 이 사실을 응답이 스스로 말하게 `limit_truncated` 를 싣는다 —
    // 잘렸는지를 화면이 `count < total_count` 로 추론하면 세션 필터가 줄인 것과
    // 구분되지 않는다.
    let matched = rows.len();
    if rows.len() > limit {
        rows.drain(0..rows.len() - limit);
    }
    let span_secs = ncnt.map(|n| n as i64 * 60);
    let candles: Vec<Value> = rows
        .iter()
        .map(|c| {
            let mut row = candle_json(
                c,
                span_secs,
                (Some(c.ts) == prov.quote_seed_ts).then_some("quote_seed"),
            );
            if ncnt.is_some() {
                let current = Some(c.ts) == prov.current_bar_ts;
                row["finality"] = json!(if current {
                    prov.current_bar_finality.as_str()
                } else {
                    "final"
                });
                // g3203/store rows are provider-backed server authority. This
                // field is intentionally independent from finality (N9-1).
                row["capture_coverage"] = json!("complete");
            }
            row
        })
        .collect();

    // 현지 일자 기준 검증: 계산된 ts 가 미래로 크게 벗어나면 `date` 가 현지가 아니라
    // 한국 일자일 수 있다(문서에 명시가 없는 미검증 항목). 추측으로 보정하지 않고
    // **플래그만 세워** 프로브가 필요하다는 사실을 응답에 남긴다.
    let now = chrono::Utc::now().timestamp();
    let suspect_kst_date = ncnt.is_some() && data.candles.iter().any(|c| c.ts > now + 3600);
    // 지금 이 순간의 미장 세션. 프론트가 "어느 탭이 라이브인지"를 다시 계산하지
    // 않게 서버가 같은 판정기로 실어 보낸다 — 세션 탭이 표시 전용으로 남지 않으려면
    // 화면이 이 값을 알아야 한다(CLAUDE.md 12).
    let now_session = us_session::at(now);

    // `empty_reason` 은 사람이 읽는 문장, `empty_kind` 는 **기계 분기용 어휘**다.
    // 국장(`store_routes::empty_series_kind`)과 **같은 표**를 쓴다 — 한쪽에만
    // 넣으면 그 순간 계약이 갈리고, 프론트가 시장마다 다른 규칙을 갖게 된다.
    //   fetch_failed  = 조회가 실패했다 → 소비자는 폴백해도 된다.
    //   window        = 요청 구간/세션에만 없다 → 전체에는 봉이 있다.
    //   not_ingested  = 우리가 아직 적재하지 않았다 → 우리 결손이지 시장 사실이 아니다.
    //   axis_empty    = 그 축을 조회했고 자료가 없다 → **폴백을 멈추고 고지한다**.
    let (empty_reason, empty_kind): (Value, Value) = if !rows.is_empty() {
        (Value::Null, Value::Null)
    } else if let Some(err) = error {
        (json!(err), json!(crate::store_routes::empty_kind::FETCH_FAILED))
    } else if let Some(err) = prov.live_error.as_deref() {
        // 분봉은 store-miss provider가 요청 밖 봉만 돌려준 경우도 이 경로다.
        // 그 실패를 "오늘 봉"이나 시장 무자료로 좁혀 말하지 않는다.
        let label = if ncnt.is_some() {
            "분봉 LS 조회 실패"
        } else {
            "오늘 봉 LS 조회 실패"
        };
        (json!(format!("{label}: {err}")), json!(crate::store_routes::empty_kind::FETCH_FAILED))
    } else if session_filter.is_some() && !data.candles.is_empty() {
        (
            json!(format!(
                "요청 세션({})에 해당하는 봉이 없다 (전체 {}봉은 있음)",
                session_filter.unwrap_or("-"),
                data.candles.len()
            )),
            json!(crate::store_routes::empty_kind::WINDOW),
        )
    } else if data.genuine_empty {
        (
            json!("LS가 이 종목/구간에 자료 없음(IGW40011 또는 0행)으로 응답"),
            json!(crate::store_routes::empty_kind::AXIS_EMPTY),
        )
    } else if prov.store_rows == 0 && prov.live_rows == 0 {
        (json!("LS 응답에 봉이 없다"), json!(crate::store_routes::empty_kind::AXIS_EMPTY))
    } else {
        (json!("요청 구간에 남은 봉이 없다"), json!(crate::store_routes::empty_kind::WINDOW))
    };

    let mut body = json!({
        "symbol": symbol,
        "exchange": exchange_label(exchcd),
        "exchcd": exchcd,
        "keysymbol": format!("{exchcd}{symbol}"),
        "period": ncnt.map(|n| format!("{n}m")).unwrap_or_else(|| period.to_string()),
        // **무엇을 근거로 그렸는가.** `store+live` = 과거는 캔들 스토어, 오늘은 LS.
        // `store` = 오늘 봉을 못 붙였다(`include_today=0` 이거나 `live_error`).
        // `live`/`ls_g3204` = 스토어에 그 구간이 없어 제한된 LS leg에서 받았다.
        "source": if prov.source.is_empty() { format!("ls_{}", data.tr) } else { prov.source.clone() },
        "store_rows": prov.store_rows,
        "live_rows": prov.live_rows,
        // **이 종목을 어디까지 팠나.** `from` 이 최고령 봉, `to` 가 최신 봉,
        // `rows` 가 이번 응답이 스토어에서 읽어 온 행수다. 스토어를 이번에 쓰지
        // 않았어도(`used:false`) 파일이 있으면 채운다 — 적재 깊이는 LS 폴백 여부와
        // 무관한 사실이고, 숨기면 얕은 적재가 폴백 뒤에 가려진다.
        // 파일 자체가 없을 때만 `null` 이다.
        "store_coverage": if prov.store_from.is_empty() {
            Value::Null
        } else {
            json!({
                "from": prov.store_from,
                "to": prov.store_to,
                "rows": prov.store_read_rows,
                // 이 커버리지가 어느 파일의 것인가. 3m 처럼 저장되지 않는 주기는
                // 1m 에서 집계되므로 요청 주기와 다를 수 있다.
                "period": prov.store_period,
                "used": prov.store_used,
                // 요청이 `days` 를 명시해 스토어 읽기에 창을 걸었는가. 거짓이면
                // 스토어가 가진 전량을 읽었다는 뜻이다.
                "window_applied": prov.store_window_applied,
                "window_from": prov.store_window_from,
                // 안 쓴 스토어의 커버리지를 같은 필드에 싣는 이상, note 도 그 사실을
                // 말해야 한다 — 안 그러면 `from`/`to` 를 이 차트의 출처로 읽는다.
                "note": if prov.store_used {
                    // 스토어는 6컬럼(ts,OHLCV)이라 거래대금을 갖고 있지 않다. 없는
                    // 값을 지어내지 않으려고 0 으로 두고 그 사실을 여기서 고지한다.
                    "스토어 행의 amount 는 0 이다(6컬럼 CSV 규약). 실제 거래대금은 LS 라이브 행에만 있다."
                } else {
                    "이번 응답은 스토어를 쓰지 않았다(커버리지 문턱 미달 또는 적재 지연). \
                     from/to 는 이 종목의 적재 깊이일 뿐 이 차트의 출처가 아니다."
                },
            })
        },
        "include_today": prov.include_today,
        // 오늘 봉만 실패했을 때의 사유. 과거 봉은 그대로 나가고 화면이 이 값을 고지한다.
        "live_error": prov.live_error.clone().map(Value::from).unwrap_or(Value::Null),
        "tr": data.tr,
        // g3204 주기구분 — D/W/M 매핑이 미검증이라 실제로 보낸 값을 노출한다.
        "gubun": data.gubun,
        "timezone": us_session::ZONE_NAME,
        "session": session_filter.unwrap_or("all"),
        // 시간표는 계약본(contracts/us-session-contract.json)에 묶인 값 그대로다.
        "session_windows": us_session::WINDOWS,
        "session_note": us_session::SESSION_WINDOW_NOTE,
        // 서버가 판정한 "지금" 세션(계약본 판정기 us_session::at).
        "now_session": now_session,
        // 봉 라벨 규약. 이 필드가 없으면 다음 사람이 또 "시작이냐 끝이냐"를 추측한다
        // — 그 추측이 정규장 종가 크로스를 애프터로 보낸 원인이었다.
        //
        // **주기별로 답한다.** 종전에는 분봉 전용 상수를 일봉 계열 응답에도 그대로
        // 실어 W/M/Y 가 `interval_start` 라고 거짓 고지했다(실측 W 첫 봉 2011-01-07
        // = 그 주의 마지막 거래일). 프론트가 안 깨진 건 일봉 계열에서 되돌림 분기가
        // 주기 초 > 0 조건에 막혀 있었기 때문일 뿐이다 — 규약이 맞아서가 아니다.
        "bar_labeling": crate::us_candle_store::bar_labeling_for(period),
        "bar_labeling_note": crate::us_candle_store::bar_labeling_note_for(period),
        "session_counts": Value::Object(session_counts),
        // 세션 라벨이 없는 봉 수. 일봉이면 전부 여기 잡히는 게 정상이다.
        "session_unlabeled": unlabeled,
        // 버킷 격자가 세션 경계를 나누는가. 봉이 [시작, 시작+주기) 를 덮으므로
        // 경계가 격자선 위에 있으면 어떤 봉도 두 세션에 걸치지 않는다
        // (1·3·5·15·30·60분은 참, 4·7·45분은 거짓). 종전의 `ncnt == 1` 은 거짓
        // 주장이었다 — 1분봉도 끝 라벨 때문에 경계마다 한 봉씩 어긋나 있었다.
        "session_exact": ncnt.map(us_session::session_grid_exact).unwrap_or(false),
        "session_exact_basis": us_session::SESSION_EXACT_BASIS,
        // LS OutBlock 헤더 — 미장 세션 시간표 TR 이 없는 대신 그 종목·그 날의
        // 장 운영 구간이 여기 실려 온다(조기폐장 감지 등의 부분 대체재).
        "market_open_local": data.market_open_local,
        "market_close_local": data.market_close_local,
        // 헤더가 우리 주간거래 시작(ET 20:00)을 확인해 주는지. 추측이 아니라 LS 가
        // 준 값에서 왔다는 걸 응답이 스스로 말하게 한다(요구 3).
        "daytime_window_source": daytime_window_source(&data.market_open_local),
        // LS 애프터 공급 종료 고지. 우리 표의 애프터는 ET 20:00 까지인데 LS 는
        // `e_time`(실측 180000)에서 끊는다 — 화면이 이걸 말하지 않으면 사용자가
        // 18:00~20:00 공백을 결측으로 읽는다.
        "market_hours_note": market_hours_note(&data.market_open_local, &data.market_close_local),
        "timediff": data.timediff,
        "ls_pages": data.pages,
        // 페이지 상한에 걸려 더 남았을 수 있다 — "전부"라고 말하지 않게 한다.
        // **스토어 히트 경로에서는 항상 거짓이다**: 디스크 읽기에는 LS 페이지가
        // 개입하지 않으므로 캡이 스토어를 자를 수 없다(요구 1).
        "truncated": data.truncated,
        // 왜 잘렸는가. 빈 문자열이면 안 잘렸다는 뜻이다.
        "truncated_reason": prov.truncated_reason,
        "stale": stale,
        "error": error.map(Value::from).unwrap_or(Value::Null),
        "local_date_basis": if suspect_kst_date { "suspect_kst" } else { "local" },
        "count": candles.len(),
        "total_count": data.candles.len(),
        // 적용된 봉 수 상한과, 그것 때문에 실제로 잘렸는지. 요청 `limit` 이 가진
        // 것보다 크면 `limit_truncated` 는 거짓이고 `count == matched` 다.
        "limit": limit,
        "limit_truncated": matched > limit,
        "empty_reason": empty_reason,
        "candles": candles,
    });
    // `json!` 매크로 재귀 한도를 넘기지 않으려고 마지막 키는 조립 뒤에 꽂는다
    // (이 응답은 이미 40키가 넘는다). 계약상 위치는 `empty_reason` 옆이다.
    body["empty_kind"] = empty_kind;
    body["current_bar_state"] = json!(prov.current_bar_state);
    body["current_bar_ts"] = json!(prov.current_bar_ts);
    body["expected_bucket"] = json!(prov.expected_bucket);
    body["state_as_of"] = json!(prov.state_as_of);
    body["retry_at"] = json!(prov.retry_at);
    body["current_bar_source"] = json!(prov.current_bar_source);
    body["trading_date"] = json!(prov.trading_date);
    body["expected_source_axis"] = json!(prov.expected_source_axis);
    body["live_leg_outcome"] = json!(prov.live_leg_outcome);
    body["live_leg_rows"] = json!(prov.live_leg_rows);
    body["skipped_reason"] = json!(prov.skipped_reason);
    body["provider_error_class"] = json!(prov.provider_error_class);
    body["provider_error_message"] = json!(prov.provider_error_message);
    body["current_bar_finality"] = json!(prov.current_bar_finality);
    body["provider_finality"] = json!(prov.provider_finality);
    body["provider_captured_at"] = if prov.provider_captured_at.is_empty() {
        Value::Null
    } else {
        json!(prov.provider_captured_at)
    };
    body["quote_seed_outcome"] = if prov.quote_seed_outcome.is_empty() {
        Value::Null
    } else {
        json!(prov.quote_seed_outcome)
    };
    body["period_seed"] = crate::provider_finality::period_seed_scope(period);
    body["current_bar_capture_coverage"] = if ncnt.is_some() && prov.current_bar_ts.is_some() {
        json!("complete")
    } else {
        Value::Null
    };
    crate::intraday_adapter::us_chart(&mut body, prov.intraday.as_ref());
    let timeframe = body
        .get("period")
        .and_then(Value::as_str)
        .unwrap_or(period)
        .to_string();
    crate::persistence_coverage::us_history(&mut body, symbol, &timeframe);
    body
}

fn daytime_window_source(market_open_local: &str) -> Value {
    let s_time = market_open_local.trim();
    let confirmed = s_time == us_session::DAYTIME_START_LOCAL;
    json!({
        "start_local": us_session::DAYTIME_START_LOCAL,
        "basis": if confirmed { "ls_g3203_s_time" } else { "contract_table_only" },
        "ls_s_time": s_time,
        "confirmed_by_ls_header": confirmed,
        // 브로커 주문 창은 세션 표와 다른 축이다. 실측 2026-08-06~07 AAPL:
        // LS ET 20:03~03:21 / KIS BAQ ET 21:00~03:54 — KIS 가 한 시간 좁다.
        "note": "주간거래 봉은 ET 20:00(=LS s_time)부터다. KIS 주간거래(BAQ/BAY/BAA) \
                 주문 접수는 KST 10:00(≈ET 21:00 EDT / 22:00 EST) 개시라 앞 한 시간은 \
                 조회만 되고 주문은 안 된다 — 그건 브로커 주문 창이지 시장 경계가 \
                 아니라서 세션 표에 넣지 않는다(실측 2026-08-06~07 AAPL: LS ET \
                 20:03~03:21 / KIS BAQ ET 21:00~03:54).",
    })
}

/// LS 헤더의 장 운영 구간을 화면이 그대로 읽을 문장으로. 값이 비면 빈 문자열이다
/// (없는 사실을 지어내지 않는다).
fn market_hours_note(market_open_local: &str, market_close_local: &str) -> String {
    let open = market_open_local.trim();
    let close = market_close_local.trim();
    if open.is_empty() && close.is_empty() {
        return String::new();
    }
    let fmt = |v: &str| -> String {
        if v.len() == 6 {
            format!("{}:{}", &v[0..2], &v[2..4])
        } else {
            v.to_string()
        }
    };
    // 실측(2026-08-07 AAPL): s_time=200000, e_time=180000. 종료가 시작보다 이르므로
    // 한 거래일이 자정을 넘긴다는 뜻이다 — 그 사실을 문장이 직접 말하게 한다.
    let overnight = open.len() == 6 && close.len() == 6 && close < open;
    let mut note = format!(
        "LS 헤더 장 운영 구간(현지 ET): 시작 {} / 종료 {}{}.",
        if open.is_empty() {
            "-".to_string()
        } else {
            fmt(open)
        },
        if close.is_empty() {
            "-".to_string()
        } else {
            fmt(close)
        },
        if overnight { "(익일)" } else { "" }
    );
    // A header is one observation, not a provider-wide, all-date absence
    // policy. The dated g3203 policy supplies any stronger window verdict.
    note.push_str(" 헤더 밖 빈 슬롯의 원인은 별도 정책 증거가 없으면 미확인이다.");
    note
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn bt124_r1_miss_threads(symbol: &'static str, ncnt: Option<u32>, seed: Option<(&str, &str)>) -> (std::thread::ThreadId, Vec<std::thread::ThreadId>, String) {
        let runtime_tid = std::thread::current().id();
        let root_dir = crate::test_temp::TestTempDir::new(&format!("bt124-r1-{symbol}"));
        let root = root_dir.to_path_buf();
        crate::collection_targets::test_admit(&root, &[], &[symbol]);
        if let Some((period, row)) = seed {
            let path = root.join(format!("candle-store/us/{period}/{symbol}.csv"));
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, format!("{row}\n")).unwrap();
        }
        let state = Arc::new(EngineState {
            candles: crate::candle::CandleStore::new(),
            historical_candles: crate::historical_reader::HistoricalCandleCache::new(),
            http: reqwest::Client::new(),
            ls_auth: None,
            candle_ingestion: Arc::new(
                crate::candle_ingestion::CandleIngestionService::open(root.to_str().unwrap()).unwrap(),
            ),
            data_root: root.to_string_lossy().into_owned(),
            gateway_internal_url: "http://127.0.0.1:1".into(),
            backtest_jobs: crate::backtester::JobStore::new(),
        });
        let result = build_chart(
            &state, None, symbol, "82", if ncnt.is_some() { "1" } else { "D" }, ncnt,
            "20260903", None, false, std::time::Duration::from_secs(5), None,
        ).await;
        let reason = result.err().unwrap_or_default();
        let mut threads: Vec<_> = crate::candle_ingestion::REGISTER_REQUIRED_THREADS.lock().unwrap().iter()
            .filter(|(s, _)| s == symbol).map(|(_, tid)| *tid).collect();
        let loads: Vec<_> = LOAD_US_STORE_THREADS.lock().unwrap().iter()
            .filter(|(s, _)| s == symbol).map(|(_, tid)| *tid).collect();
        // A seeded store must reach the proven loader (and so read_required).
        assert_eq!(loads.is_empty(), seed.is_none(), "{symbol}: loader calls {loads:?}");
        threads.extend(loads);
        (runtime_tid, threads, reason)
    }

    // R1-b: a partial store makes the *read* (load_us_store_proven -> read_required
    // -> emit_store_miss -> register_required) run, not only the later submit.
    #[tokio::test(flavor = "current_thread")]
    async fn bt124_r1b_us_daily_partial_store_read_registers_off_tokio_runtime_thread() {
        let (runtime_tid, threads, reason) =
            bt124_r1_miss_threads("NVDA", None, Some(("D", "1788307200,10,12,9,11,5"))).await;
        assert!(reason.contains("historical_data_unavailable") || reason.contains("candle-store range insufficient"), "{reason}");
        assert!(!threads.is_empty());
        assert!(threads.iter().all(|tid| *tid != runtime_tid));
    }

    #[tokio::test(flavor = "current_thread")]
    async fn bt124_r1b_us_minute_partial_store_read_registers_off_tokio_runtime_thread() {
        let (runtime_tid, threads, reason) =
            bt124_r1_miss_threads("AMD", Some(5), Some(("5m", "1788442200,10,12,9,11,5"))).await;
        assert!(reason.contains("historical_data_unavailable") || reason.contains("candle-store range insufficient"), "{reason}");
        assert!(!threads.is_empty());
        assert!(threads.iter().all(|tid| *tid != runtime_tid));
    }

    #[tokio::test(flavor = "current_thread")]
    async fn bt124_r1_us_daily_store_miss_registers_off_tokio_runtime_thread() {
        let (runtime_tid, threads, reason) = bt124_r1_miss_threads("AAPL", None, None).await;
        assert!(reason.contains("candle-store range insufficient"), "{reason}");
        assert!(!threads.is_empty());
        assert!(threads.iter().all(|tid| *tid != runtime_tid));
    }

    #[tokio::test(flavor = "current_thread")]
    async fn bt124_r1_us_minute_store_miss_registers_off_tokio_runtime_thread() {
        let (runtime_tid, threads, reason) = bt124_r1_miss_threads("MSFT", Some(5), None).await;
        assert!(reason.contains("candle-store range insufficient"), "{reason}");
        assert!(!threads.is_empty());
        assert!(threads.iter().all(|tid| *tid != runtime_tid));
    }

    fn n7s9_2f_h_tree_bytes(
        root: &std::path::Path,
    ) -> std::collections::BTreeMap<std::path::PathBuf, Vec<u8>> {
        fn walk(
            root: &std::path::Path,
            at: &std::path::Path,
            out: &mut std::collections::BTreeMap<std::path::PathBuf, Vec<u8>>,
        ) {
            let Ok(entries) = std::fs::read_dir(at) else {
                return;
            };
            let mut entries = entries
                .filter_map(std::result::Result::ok)
                .collect::<Vec<_>>();
            entries.sort_by_key(std::fs::DirEntry::path);
            for entry in entries {
                let path = entry.path();
                if path.is_dir() {
                    walk(root, &path, out);
                } else if path.is_file() {
                    out.insert(
                        path.strip_prefix(root).unwrap().to_path_buf(),
                        std::fs::read(path).unwrap(),
                    );
                }
            }
        }
        let mut out = std::collections::BTreeMap::new();
        walk(root, root, &mut out);
        out
    }

    /// 단일 비행 잠금은 **캐시 키별**이다 — 같은 키는 하나를 공유해 중복 LS 콜을
    /// 접고, **다른 키는 서로를 기다리지 않는다.**
    ///
    /// 종전에는 키 없는 전역 잠금이라 데스크 첫 로드가 던지는 `SYM|D` 와 `SYM|3m` 이
    /// 코어엔진에서 직렬화됐다(실측: 단독 2.3/2.4초 → 동시 2.9/6.3초). 이 테스트가
    /// 깨지면 그 회귀가 돌아온 것이다.
    #[test]
    fn fetch_gate_is_per_cache_key_and_reclaims_dead_entries() {
        let a1 = fetch_gate("82AAPL|g3204|D|auto|20260816|t1|v4depth");
        let a2 = fetch_gate("82AAPL|g3204|D|auto|20260816|t1|v4depth");
        let b = fetch_gate("82AAPL|g3203|3|1|20260816|t1|v4depth");
        assert!(Arc::ptr_eq(&a1, &a2), "같은 키는 같은 잠금을 공유한다");
        assert!(
            !Arc::ptr_eq(&a1, &b),
            "다른 키가 같은 잠금을 쓰면 직렬화된다"
        );
        // 같은 키의 잠금을 잡고 있는 동안 다른 키는 즉시 잠글 수 있다(비직렬).
        let held = a1.try_lock().expect("첫 요청이 자기 키를 잡는다");
        assert!(a2.try_lock().is_err(), "같은 키 중복은 여전히 1콜로 접힌다");
        assert!(b.try_lock().is_ok(), "다른 키는 기다리지 않는다");
        drop(held);

        // 마지막 참조가 사라지면 엔트리는 죽고, 다음 요청은 새 잠금을 받는다
        // (맵이 키 수만큼 무한히 자라지 않는다).
        let key = "82ZZZZ|g3204|D|auto|20260816|t1|v4depth";
        let ptr = Arc::as_ptr(&fetch_gate(key));
        {
            let map = FETCH_GATES
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            assert_eq!(map.get(key).map(std::sync::Weak::strong_count), Some(0));
        }
        let again = fetch_gate(key);
        assert_ne!(Arc::as_ptr(&again), ptr);
    }

    /// 동시 비행 상한은 **최악 페이지 수 × 페이스 간격**이 요청 예산 안에 들도록
    /// 역산한 값이다. 이 상한이나 페이지 상한을 올리면 뒤쪽 요청이 "느리지만 성공"
    /// 에서 "예산 초과 실패"로 바뀌므로, 그 순간을 여기서 잡는다.
    #[test]
    fn inflight_limit_stays_inside_the_request_budget() {
        let pace = crate::ls_rest::LS_PACE_INTERVAL.as_secs_f64();
        let worst_minute = (1..=5u32)
            .flat_map(|days| [1u32, 3, 5, 10, 15, 30, 60, 120, 240].map(|n| (n, days)))
            .map(|(n, days)| minute_max_pages(n, days))
            .max()
            .unwrap();
        let worst_daily = ["D", "W", "M", "Y"]
            .into_iter()
            .flat_map(|p| [None, Some(20_000u32)].map(|d| daily_max_pages(p, d)))
            .max()
            .unwrap();
        let cost = |pages: u32| FETCH_MAX_INFLIGHT as f64 * pages as f64 * pace;
        assert!(
            cost(worst_minute) <= MINUTE_BUDGET.as_secs_f64(),
            "분봉 최악 {worst_minute}p × 동시 {FETCH_MAX_INFLIGHT} = {:.1}초 > 예산 {:?}",
            cost(worst_minute),
            MINUTE_BUDGET
        );
        assert!(
            cost(worst_daily) <= DAILY_BUDGET.as_secs_f64(),
            "일봉 최악 {worst_daily}p × 동시 {FETCH_MAX_INFLIGHT} = {:.1}초 > 예산 {:?}",
            cost(worst_daily),
            DAILY_BUDGET
        );
        // UC-2 own-prefix route skips the provider-D and quote-seed legs.
        let forming = 4;
        assert!(cost(forming) <= MINUTE_BUDGET.as_secs_f64());
    }

    /// Only an opted-in D request carries F. W/M/Y, minutes and the desk minute
    /// view stay free of it; legacy callers (no token) keep the old body.

    fn bar(date: &str, time: &str) -> OverseasCandle {
        let state = us_session::from_local(date, time);
        OverseasCandle {
            ts: us_session::local_yyyymmdd_hhmmss_to_epoch(date, time),
            local_date: date.to_string(),
            local_time: time.to_string(),
            trading_date: state
                .as_ref()
                .map(|s| s.trading_date.clone())
                .unwrap_or_default(),
            session: state.as_ref().map(|s| s.code),
            open: 1.0,
            high: 2.0,
            low: 0.5,
            close: 1.5,
            volume: 10.0,
            amount: 15.0,
        }
    }

    /// 조립 결과 한 개. 출처는 "스토어 없이 LS 전 구간"(= 스토어 도입 전과 같은
    /// 상태)으로 둔다 — 아래 render 테스트들은 스토어와 무관한 응답 형태를 본다.
    fn fetch_with(bars: Vec<OverseasCandle>) -> ChartResult {
        ChartResult {
            fetch: OverseasChartFetch {
                tr: "g3203".into(),
                candles: bars,
                ..Default::default()
            },
            prov: Provenance {
                source: "ls_g3203".into(),
                include_today: true,
                current_bar_state: "present".into(),
                retry_at: "2099-01-01T00:00:00Z".into(),
                ..Default::default()
            },
        }
    }

    #[tokio::test]
    async fn n7s9_2f_h_route_us_chart_calls_actual_handler() {
        let _serial = lock_chart_cache();
        reset_cache_for_test();
        let root_dir = crate::test_temp::TestTempDir::new("n7s9-2f-h-us-route");
        let root = root_dir.to_path_buf();
        let _ = std::fs::remove_dir_all(&root);
        let worker_starts = crate::backfill_util::test_watch_worker_starts(root.to_str().unwrap());
        let mut fixture = fetch_with(vec![bar("20260903", "160000")]);
        fixture.fetch.tr = "g3204".into();
        fixture.fetch.gubun = "2".into();
        fixture.prov.include_today = false;
        store_cache(
            &format!("82AAPL|g3204|D|auto|20260903|t0|legacy|{BAR_LABEL_CACHE_TOKEN}"),
            Arc::new(fixture),
            DAILY_TTL,
            DAILY_STALE,
        );
        let broker_calls = Arc::new(std::sync::atomic::AtomicU64::new(0));
        let counted = broker_calls.clone();
        let app = axum::Router::new().fallback(move || {
            let counted = counted.clone();
            async move {
                counted.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                StatusCode::INTERNAL_SERVER_ERROR
            }
        });
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let candle_ingestion = Arc::new(
            crate::candle_ingestion::CandleIngestionService::open(root.to_str().unwrap()).unwrap(),
        );
        let engine = Arc::new(EngineState {
            candles: crate::candle::CandleStore::new(),
            historical_candles: crate::historical_reader::HistoricalCandleCache::new(),

            http: reqwest::Client::new(),

            ls_auth: Some(crate::ls_rest::LsAuth::test_fixture_at(&format!(
                "http://{address}"
            ))),
            candle_ingestion,
            data_root: root.to_string_lossy().into_owned(),
            gateway_internal_url: "http://127.0.0.1:1".into(),

            backtest_jobs: crate::backtester::JobStore::new(),

        });
        let before_files = n7s9_2f_h_tree_bytes(&root);
        // fixture별 워커 시작 시도는 예약된 task가 실행되기 전에도 기록된다.
        assert!(worker_starts.snapshot().is_empty());
        let before_requests = engine.candle_ingestion.snapshot();
        assert!(before_requests.is_empty());
        assert!(!engine
            .candle_ingestion
            .coordinate_retries
            .test_worker_active());
        let Json(body) = ls_overseas_candles(
            State(engine.clone()),
            Path("AAPL".into()),
            Query(OverseasChartQuery {

                exchange: Some("NAS".into()),
                period: Some("D".into()),
                session: Some("all".into()),
                days: None,
                to: Some("20260903".into()),
                limit: Some(100),
                include_today: Some("0".into()),

                validation: None,
            }),
        )
        .await
        .expect("actual US chart handler");
        assert_eq!(body["count"], 1);
        assert_eq!(body["persistence_coverage"]["identity"]["market"], "us");
        assert_eq!(body["persistence_coverage"]["identity"]["timeframe"], "D");
        assert_eq!(body["persistence_coverage"]["status"], "unavailable");
        assert_eq!(
            body["persistence_coverage"]["reason"],
            "history_binding_unavailable"
        );
        assert!(
            worker_starts.snapshot().is_empty(),
            "{:?}",
            worker_starts.snapshot()
        );
        assert_eq!(n7s9_2f_h_tree_bytes(&root), before_files);
        assert_eq!(engine.candle_ingestion.snapshot(), before_requests);
        assert!(!engine
            .candle_ingestion
            .coordinate_retries
            .test_worker_active());
        assert_eq!(broker_calls.load(std::sync::atomic::Ordering::SeqCst), 0);
        server.abort();
        reset_cache_for_test();
        drop(engine);
        let _ = std::fs::remove_dir_all(root);
    }

    /// N15-R3-2 actual handler: the F block rides on a cached D body only when
    /// requested, is computed per response (never stored in `CHART_CACHE`), and
    /// an unavailable calendar yields an identity-less discard, not old F.
    #[tokio::test]
    // The std guard only serializes tests sharing CHART_CACHE; the
    // current-thread test runtime has no other task that could take it.
    #[allow(clippy::await_holding_lock)]
    async fn base_route_render_and_cache_identity() {
        let _serial = lock_chart_cache();
        reset_cache_for_test();
        let root_dir = crate::test_temp::TestTempDir::new("n15-r32-route");
        let root = root_dir.to_path_buf();
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        // Keep the route's date and cache fixture on one fixed axis. A forming
        // D request deliberately uses the t0 base during daytime/premarket,
        // while the legacy request uses t1; both keys must have the same base.
        let edate = "20260903";
        let mut fixture = fetch_with(vec![bar("20260903", "160000")]);
        fixture.fetch.tr = "g3204".into();
        fixture.prov.include_today = true;
        let base = Arc::new(fixture);
        let key = format!("82AAPL|g3204|D|auto|{edate}|t1|legacy|{BAR_LABEL_CACHE_TOKEN}");
        let forming_key = format!("82AAPL|g3204|D|auto|{edate}|t0|legacy|{BAR_LABEL_CACHE_TOKEN}");
        store_cache(&key, base.clone(), DAILY_TTL, DAILY_STALE);
        store_cache(&forming_key, base, DAILY_TTL, DAILY_STALE);
        let candle_ingestion = Arc::new(
            crate::candle_ingestion::CandleIngestionService::open(root.to_str().unwrap()).unwrap(),
        );
        let engine = Arc::new(EngineState {
            candles: crate::candle::CandleStore::new(),
            historical_candles: crate::historical_reader::HistoricalCandleCache::new(),

            http: reqwest::Client::new(),

            ls_auth: None,
            candle_ingestion,
            data_root: root.to_string_lossy().into_owned(),
            gateway_internal_url: "http://127.0.0.1:1".into(),

            backtest_jobs: crate::backtester::JobStore::new(),

        });
        let before_files = n7s9_2f_h_tree_bytes(&root);
        let call = |include_today: bool| {
            let engine = engine.clone();
            async move {
                let Json(body) = ls_overseas_candles(
                    State(engine),
                    Path("AAPL".into()),
                    Query(OverseasChartQuery {

                        exchange: Some("82".into()),
                        period: Some("D".into()),
                        session: None,
                        days: None,
                        to: Some("20260903".into()),
                        limit: None,
                        include_today: Some(if include_today { "1" } else { "0" }.into()),

                        validation: None,
                    }),
                )
                .await
                .expect("actual US chart handler");
                body
            }
        };
        let legacy = call(true).await;
        assert!(legacy.get("session_forming").is_none());
        assert_eq!(legacy["candles"].as_array().unwrap().len(), 1);
        let cached = load_cache(&key, false).expect("base cache hit");
        let rendered = render("AAPL", "82", "D", None, None, 10, &cached, false, None);
        assert!(rendered.get("session_forming").is_none());
        let forming_cached = load_cache(&forming_key, false).expect("forming base cache hit");
        assert!(Arc::ptr_eq(&cached, &forming_cached));
        let forming_rendered = render(
            "AAPL",
            "82",
            "D",
            None,
            None,
            10,
            &forming_cached,
            false,
            None,
        );
        assert!(forming_rendered.get("session_forming").is_none());
        let no_today_legacy = call(false).await;
        assert!(no_today_legacy.get("session_forming").is_none());
        assert_eq!(no_today_legacy["candles"], legacy["candles"]);
        assert_eq!(n7s9_2f_h_tree_bytes(&root), before_files);
        reset_cache_for_test();
        drop(engine);
        let _ = std::fs::remove_dir_all(root);
    }

    /// N15-R3-5 (F-6 (3)): the exception is the D today cell only. A forming
    /// W/M/Y bar stays the provider period bar through the actual handler, even
    /// when a caller sends the F token: no block, no seed, no own synthesis.
    #[tokio::test]
    #[allow(clippy::await_holding_lock)]
    async fn n15_f_r35_actual_route_wmy_keep_provider_period_bars_without_f() {
        let _serial = lock_chart_cache();
        reset_cache_for_test();
        let root_dir = crate::test_temp::TestTempDir::new("n15-r35-wmy");
        let root = root_dir.to_path_buf();
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let edate = us_session::today_local_yyyymmdd();
        let candle_ingestion = Arc::new(
            crate::candle_ingestion::CandleIngestionService::open(root.to_str().unwrap()).unwrap(),
        );
        let engine = Arc::new(EngineState {
            candles: crate::candle::CandleStore::new(),
            historical_candles: crate::historical_reader::HistoricalCandleCache::new(),

            http: reqwest::Client::new(),

            ls_auth: None,
            candle_ingestion,
            data_root: root.to_string_lossy().into_owned(),
            gateway_internal_url: "http://127.0.0.1:1".into(),

            backtest_jobs: crate::backtester::JobStore::new(),

        });
        let before_files = n7s9_2f_h_tree_bytes(&root);
        for period in ["W", "M", "Y"] {
            let mut provider = bar("20260903", "160000");
            provider.local_time = String::new();
            provider.session = None;
            provider.open = 90.0;
            provider.high = 99.0;
            provider.low = 88.0;
            provider.close = 97.0;
            provider.volume = 12345.0;
            let mut fixture = fetch_with(vec![provider.clone()]);
            fixture.fetch.tr = "g3204".into();
            fixture.prov.source = "store+live".into();
            fixture.prov.current_bar_ts = Some(provider.ts);
            fixture.prov.current_bar_finality = "forming".into();
            fixture.prov.quote_seed_outcome = "not_applicable".into();
            let key =
                format!("82AAPL|g3204|{period}|auto|{edate}|t1|legacy|{BAR_LABEL_CACHE_TOKEN}");
            store_cache(&key, Arc::new(fixture), DAILY_TTL, DAILY_STALE);
            let call = || {
                let engine = engine.clone();
                async move {
                    let Json(body) = ls_overseas_candles(
                        State(engine),
                        Path("AAPL".into()),
                        Query(OverseasChartQuery {

                            exchange: Some("82".into()),
                            period: Some(period.into()),
                            session: None,
                            days: None,
                            to: None,
                            limit: None,
                            include_today: Some("1".into()),

                            validation: None,
                        }),
                    )
                    .await
                    .expect("actual US chart handler");
                    body
                }
            };
            let opted = call().await;
            assert!(opted.get("session_forming").is_none(), "{period}");
            let current = &opted["candles"][0];
            assert_eq!(current["close"], 97.0, "{period}");
            assert_eq!(current["volume"], 12345.0, "{period}");
            assert!(current.get("origin").is_none(), "{period}: {current}");
            assert_eq!(opted["quote_seed_outcome"], "not_applicable");
        }
        assert_eq!(n7s9_2f_h_tree_bytes(&root), before_files);
        reset_cache_for_test();
        drop(engine);
        let _ = std::fs::remove_dir_all(root);
    }

    /// N15-R3-5 (F-6 (2)): the quote seed's outcome is an authority field of
    /// the base D, never only a debug log line.
    #[test]
    fn n15_f_r35_quote_seed_outcome_is_reported_not_logged() {
        assert_eq!(quote_seed_outcome(false, false, true), "not_applicable");
        assert_eq!(quote_seed_outcome(false, true, false), "not_applicable");
        assert_eq!(quote_seed_outcome(true, true, true), "applied");
        assert_eq!(quote_seed_outcome(true, true, false), "applied");
        assert_eq!(quote_seed_outcome(true, false, true), "error");
        assert_eq!(quote_seed_outcome(true, false, false), "no_row");
        let mut fixture = fetch_with(vec![]);
        fixture.fetch.tr = "g3204".into();
        fixture.prov.current_bar_state = "missing_retryable".into();
        fixture.prov.live_leg_outcome = "no_row".into();
        fixture.prov.quote_seed_outcome = "error".into();
        let body = render("AAPL", "82", "D", None, None, 10, &fixture, false, None);
        assert_eq!(body["quote_seed_outcome"], "error");
        assert_eq!(body["live_leg_outcome"], "no_row");
        fixture.prov.quote_seed_outcome = String::new();
        let body = render("AAPL", "82", "1m", Some(1), None, 10, &fixture, false, None);
        assert!(body["quote_seed_outcome"].is_null());
    }

    /// 거래소 별칭 정규화 — 아멕스는 별도 코드가 없고 81(뉴욕/아멕스)로 묶인다.
    #[test]
    fn exchange_aliases_map_to_ls_exchcd() {
        for raw in ["NYS", "nyse", "AMS", "amex", "81", "us-nyse"] {
            assert_eq!(normalize_exchcd(Some(raw)), "81", "{raw}");
        }
        for raw in ["NAS", "nasdaq", "82", "", "??"] {
            assert_eq!(normalize_exchcd(Some(raw)), "82", "{raw}");
        }
        assert_eq!(normalize_exchcd(None), "82");
        assert_eq!(exchange_label("81"), "NYS");
        assert_eq!(exchange_label("82"), "NAS");
    }

    /// 주기 정규화 — 분봉은 ncnt 로, 일봉 계열은 D/W/M/Y 로.
    #[test]
    fn period_normalizes_to_minute_ncnt_or_daily_code() {
        assert_eq!(normalize_period(Some("1m")), (Some(1), "1m"));
        assert_eq!(normalize_period(Some("15M")), (Some(15), "1m"));
        assert_eq!(normalize_period(Some("30")), (Some(30), "1m"));
        assert_eq!(normalize_period(Some("60min")), (Some(60), "1m"));
        assert_eq!(normalize_period(Some("D")), (None, "D"));
        assert_eq!(normalize_period(Some("weekly")), (None, "W"));
        assert_eq!(normalize_period(Some("M")), (None, "M"));
        assert_eq!(normalize_period(Some("Y")), (None, "Y"));
        // 알 수 없는 값/범위 밖은 1분봉으로 안전하게 떨어진다.
        assert_eq!(normalize_period(Some("banana")), (Some(1), "1m"));
        assert_eq!(normalize_period(Some("9999m")), (Some(1), "1m"));
        assert_eq!(normalize_period(None), (Some(1), "1m"));
    }

    /// `1M`(대문자) = 월봉, `1m`(소문자) = 1분봉. 회귀 고정.
    ///
    /// 종전에는 대문자화를 먼저 해서 `1M` 이 목록에 없었고, 숫자 폴스루로 떨어져
    /// **월봉 요청에 1분봉**이 나갔다(실측: `period=1M&limit=50` → tr g3203, 1분 간격).
    /// `1D`/`1W`/`1Y` 는 목록에 있는데 `1M` 만 빠진 비대칭이라 월봉만 조용히 어긋났다.
    #[test]
    fn uppercase_1m_is_monthly_and_lowercase_1m_is_one_minute() {
        assert_eq!(
            normalize_period(Some("1M")),
            (None, "M"),
            "대문자 1M = 월봉"
        );
        assert_eq!(
            normalize_period(Some(" 1M ")),
            (None, "M"),
            "공백은 다듬고 케이스는 지킨다"
        );
        assert_eq!(
            normalize_period(Some("1m")),
            (Some(1), "1m"),
            "소문자 1m = 1분봉"
        );
        // 나머지 월봉 어휘와 이웃 주기 별칭은 종전 그대로다.
        assert_eq!(normalize_period(Some("1MO")), (None, "M"));
        assert_eq!(normalize_period(Some("1mo")), (None, "M"));
        assert_eq!(normalize_period(Some("month")), (None, "M"));
        assert_eq!(normalize_period(Some("m")), (None, "M"));
        assert_eq!(normalize_period(Some("1D")), (None, "D"));
        assert_eq!(normalize_period(Some("1W")), (None, "W"));
        assert_eq!(normalize_period(Some("1Y")), (None, "Y"));
        // 1 이 아닌 수 + 대문자 M 은 분봉이다(전부 대문자로 보내던 호출자 보호).
        assert_eq!(normalize_period(Some("15M")), (Some(15), "1m"));
        assert_eq!(normalize_period(Some("240M")), (Some(240), "1m"));
    }

    /// 거래소 축 결정 — 요청값 > 유니버스 매니페스트 > 기본값(나스닥).
    ///
    /// 매니페스트 경유가 없으면 `exchange` 를 안 싣는 호출자에게 NYSE 종목이
    /// 사유 없는 0봉으로 나간다(실측: IBM 0봉 / `&exchange=NYS` 200봉).
    #[test]
    fn exchange_axis_prefers_query_then_manifest_then_default() {
        let fixture_dir = crate::test_temp::TestTempDir::new("ls-overseas-chart-exchcd");
        let dir = fixture_dir.to_path_buf();
        std::fs::create_dir_all(&dir).unwrap();
        let root = dir.to_string_lossy().to_string();
        std::fs::create_dir_all(
            crate::us_candle_store::manifest_path(&root)
                .parent()
                .expect("manifest parent"),
        )
        .unwrap();
        std::fs::write(
            crate::us_candle_store::manifest_path(&root),
            r#"[
              {"symbol":"IBM","exchcd":"81","exchange":"NYS","active":true,"source":["watchlist"]},
              {"symbol":"AAPL","exchcd":"82","exchange":"NAS","active":true,"source":["watchlist"]}
            ]"#,
        )
        .unwrap();

        // 1) 요청이 축을 말하면 매니페스트보다 우선한다(호출자가 옳다고 본다).
        assert_eq!(
            resolve_exchcd(&root, Some("NAS"), "IBM"),
            ("82", exchange_basis::QUERY)
        );
        // 2) 미지정이면 매니페스트가 답한다 — 이것이 GE/IBM/KO 0봉을 없앤다.
        assert_eq!(
            resolve_exchcd(&root, None, "IBM"),
            ("81", exchange_basis::MANIFEST)
        );
        assert_eq!(
            resolve_exchcd(&root, Some("  "), "IBM"),
            ("81", exchange_basis::MANIFEST),
            "공백만 있는 값은 미지정이다"
        );
        // 3) 매니페스트에도 없으면 종전 기본값이되, 그 사실을 응답이 밝힌다.
        assert_eq!(
            resolve_exchcd(&root, None, "NOPE"),
            ("82", exchange_basis::DEFAULT)
        );

        std::fs::remove_dir_all(&dir).ok();
    }

    /// 반대 축은 81 ↔ 82 두 값뿐이다(LS 해외 차트 TR 규약).
    #[test]
    fn cross_axis_flips_between_the_two_ls_exchange_codes() {
        assert_eq!(other_exchcd("82"), "81");
        assert_eq!(other_exchcd("81"), "82");
    }

    /// 프로브로 알아낸 축은 **기억되고 다음 요청이 처음부터 그 축을 쓴다.**
    ///
    /// 기억하지 않으면 같은 URL 이 번갈아 다른 답을 낸다: 첫 요청은 반대 축에서
    /// 200봉을 찾아 내주지만 그 봉은 반대 축 캐시 키에 들어가고, 추측 축 키에는
    /// 빈 결과가 남아 두 번째 요청이 캐시 히트로 0봉을 돌려준다.
    #[test]
    fn probed_exchange_axis_is_remembered_for_later_requests() {
        // 매니페스트가 없는 임시 루트 — 프로브 기억이 유일한 단서가 되게 한다.
        let root_dir = crate::test_temp::TestTempDir::new("ls-overseas-chart-probe");
        let root = root_dir.as_str().to_owned();
        let symbol = format!("PROBE{}", std::process::id());

        assert_eq!(
            resolve_exchcd(&root, None, &symbol),
            ("82", exchange_basis::DEFAULT),
            "기억 전에는 종전 기본값(추측)이고 그 사실을 밝힌다"
        );
        remember_probed_exchcd(&symbol, "81");
        assert_eq!(
            resolve_exchcd(&root, None, &symbol),
            ("81", exchange_basis::PROBED),
            "기억 후에는 곧장 맞는 축으로 간다 — 빈 캐시에 히트하지 않는다"
        );
        // 요청이 축을 명시하면 기억보다 요청이 우선이다(호출자가 옳다고 본다).
        assert_eq!(
            resolve_exchcd(&root, Some("NAS"), &symbol),
            ("82", exchange_basis::QUERY)
        );
    }

    /// 축 근거는 응답 최상위에 실린다 — 조용한 빈 배열을 남기지 않기 위한 필드다.
    #[test]
    fn exchange_basis_is_attached_to_the_payload() {
        let body = with_exchange_basis(json!({"count": 0}), exchange_basis::RETRY_EMPTY);
        assert_eq!(body["exchange_source"], json!("cross_axis_retry_empty"));
        assert_eq!(body["count"], json!(0), "기존 필드를 덮지 않는다");
    }

    /// 페이지 상한이 LS 초당1 예산 안에 머무는지 — 한 요청이 5콜(5.5초)을 넘지
    /// 않아야 게이트웨이 타임아웃 안에 끝난다.
    #[test]
    fn page_caps_stay_inside_the_ls_budget() {
        // 1분봉만 3페이지(1,320행/거래일), 나머지는 기본 폭에서 1페이지다.
        assert_eq!(minute_max_pages(1, 1), 3);
        assert_eq!(minute_max_pages(1, 5), 5);
        for ncnt in [1u32, 3, 5, 10, 15, 30, 60, 120, 240] {
            for days in 1..=max_minute_days(ncnt) {
                assert!(minute_max_pages(ncnt, days) <= 5, "{ncnt}m/{days}d");
            }
            // 주기별 **기본** 폭은 어떤 주기에서도 1분봉(3페이지)을 넘지 않는다.
            assert!(
                minute_max_pages(ncnt, default_minute_days(ncnt)) <= 3,
                "{ncnt}m 기본 폭이 3페이지를 넘는다"
            );
        }
        // 1200 캘린더일 ≈ 828 거래일 → 500행 페이지 2장.
        assert_eq!(daily_max_pages("D", Some(1200)), 2);
        assert_eq!(daily_max_pages("D", Some(20_000)), 3);
        assert_eq!(daily_max_pages("W", Some(20_000)), 1);
        assert_eq!(daily_max_pages("D", Some(100)), 1);
        // 미지정도 종전 기본 창(1,200일)과 **같은 페이지 수**다 — 깊이만 늘고
        // 콜 비용은 그대로여야 한다.
        for period in ["D", "W", "M", "Y"] {
            assert_eq!(
                daily_max_pages(period, None),
                daily_max_pages(period, Some(DAILY_LEGACY_DEFAULT_DAYS)),
                "{period} 미지정 요청이 종전보다 비싸졌다"
            );
        }
    }

    /// `days` 미지정 요청의 LS 하한은 **이미 지불하는 페이지가 담는 만큼**이다.
    ///
    /// 종전 1,200일 창은 월봉 1페이지(500행)에 39봉만 담아 오고 461행을 비운 채
    /// 같은 1.1초를 썼다. 깊이는 페이지가 정하고, 우리가 고른 숫자가 정하지 않는다.
    #[test]
    fn unspecified_days_asks_for_as_much_as_the_pages_can_carry() {
        // 페이지가 담는 폭 = daily_live_max_back × 페이지 수(요청 상한에서 멈춤).
        assert_eq!(daily_default_back("D"), 724 * 2);
        assert_eq!(daily_default_back("W"), 3_500);
        assert_eq!(daily_default_back("M"), 15_200);
        assert_eq!(daily_default_back("Y"), DAILY_MAX_BACK_DAYS);
        for period in ["D", "W", "M", "Y"] {
            // 종전 창보다 좁아지는 주기가 하나라도 있으면 그건 회귀다.
            assert!(
                daily_default_back(period) >= DAILY_LEGACY_DEFAULT_DAYS as i64,
                "{period} 기본 폭이 종전보다 좁다"
            );
            assert!(daily_default_back(period) <= DAILY_MAX_BACK_DAYS);
        }
        // 월봉 기준 41년 — 종전 39.4개월에서 실제 LS 보유(2011-01~)를 덮는 폭이 됐다.
        assert!(daily_default_back("M") as f64 / 30.44 > 480.0);
    }

    /// **이번 회귀의 핵심 규약**: 일봉 계열 `days` 미지정 요청은 스토어 읽기에
    /// 창을 걸지 않는다. 명시하면 그때만 창이 선다.
    #[test]
    fn store_read_window_exists_only_when_the_request_asked_for_one() {
        let edate = "20260809";

        // 미지정 — 읽기 하한이 아예 없다(= 스토어 전량).
        let auto = daily_windows("M", edate, None);
        assert_eq!(auto.store_floor, None, "미지정 요청에 읽기 창이 섰다");
        assert_eq!(auto.explicit_sdate, None);
        // 문턱은 종전 폭 그대로 — 넓히면 2011년까지 판 스토어가 매번 LS 로 떨어진다.
        assert_eq!(
            auto.guard_sdate,
            us_session::shift_yyyymmdd(edate, -(DAILY_LEGACY_DEFAULT_DAYS as i64))
        );
        // 미스 경로 하한만 페이지가 담는 만큼 넓다.
        assert_eq!(
            auto.fetch_sdate,
            us_session::shift_yyyymmdd(edate, -daily_default_back("M"))
        );

        // 명시 — 세 하한이 전부 같은 날짜다(요청자가 폭을 정했으므로).
        let asked = daily_windows("M", edate, Some(1200));
        let sdate = us_session::shift_yyyymmdd(edate, -1200);
        assert_eq!(asked.explicit_sdate.as_deref(), Some(sdate.as_str()));
        assert_eq!(asked.guard_sdate, sdate);
        assert_eq!(asked.fetch_sdate, sdate);
        assert_eq!(asked.store_floor, Some(store_floor_ts(&sdate, false)));

        // clamp 는 종전 그대로 1..=20,000.
        assert_eq!(daily_windows("D", edate, Some(0)).explicit_days, Some(1));
        assert_eq!(
            daily_windows("D", edate, Some(999_999)).explicit_days,
            Some(DAILY_MAX_BACK_DAYS as u32)
        );
    }

    /// 회귀 방지 — 굵은 주기가 1 거래일 상한에 묶여 MA20 조차 못 그리던 붕괴
    /// (실측 240분봉 6봉 / 120분봉 11봉 / 60분봉 22봉)를 다시 열지 않는다.
    ///
    /// 기준은 "MA120·볼린저(20)·RSI14 를 계산할 만큼의 봉"이고, 비용 기준은
    /// "기본 폭에서 1페이지"다(1분봉만 3페이지).
    #[test]
    fn coarse_minute_periods_get_enough_bars_for_ma120_in_one_page() {
        for (ncnt, min_bars) in [(60u32, 300usize), (120, 300), (240, 300)] {
            let days = default_minute_days(ncnt);
            let bars = minute_rows_per_trading_day(ncnt) as usize * days as usize;
            assert!(
                bars >= min_bars,
                "{ncnt}분봉 기본 폭 {days}거래일 = {bars}봉 (MA120 미달)"
            );
            assert_eq!(
                minute_max_pages(ncnt, days),
                1,
                "{ncnt}분봉이 1페이지를 넘는다"
            );
        }
        // 1/3/5분봉은 종전 그대로 1 거래일이다(비용 회귀 금지).
        for ncnt in [1u32, 3, 5] {
            assert_eq!(
                default_minute_days(ncnt),
                1,
                "{ncnt}분봉 기본 폭이 바뀌었다"
            );
        }
        // 상한도 주기별이다 — 1~15분봉은 종전 5일 그대로.
        for ncnt in [1u32, 3, 5, 10, 15] {
            assert_eq!(max_minute_days(ncnt), 5, "{ncnt}분봉 상한이 바뀌었다");
        }
        assert!(max_minute_days(240) >= 60);
    }

    /// **닫힌 미장 + 최신 스토어 = LS 콜 0.** 국장 `daily_live_leg_needed` 가 국장
    /// 첫 로드를 4.39초 → 0.036초로 만든 그 가드의 미장 판이다. 콜 1개당 LS 전역
    /// 페이스 1.1초이므로, 이 판정이 뒤집히면 그대로 지연으로 돌아온다.
    #[test]
    fn us_live_leg_is_skipped_only_when_the_store_already_covers_the_last_trading_day() {
        // 2026-08-16(일) 13:08 ET = 미장 CLOSED, 봉이 존재할 수 있는 마지막
        // 거래일은 금요일 2026-08-14 다.
        let sunday = us_session::local_yyyymmdd_hhmmss_to_epoch("20260816", "130800");
        assert!(!us_session::at(sunday).open, "주말은 닫혀 있어야 한다");
        assert!(
            !us_live_leg_needed("20260814", sunday),
            "금요일까지 차 있으면 주말에는 LS 가 더할 것이 없다"
        );
        assert!(
            !us_live_leg_needed("20260815", sunday),
            "스토어가 더 최신이어도 마찬가지다"
        );
        // 실측 스토어 상태(핫 25종 마지막 봉 2026-08-11)는 아직 금요일에 못 미친다
        // → 가드가 통과되고 라이브 레그가 그 공백을 메운다. 이 케이스에서 콜을
        // 없애면 8/12~8/14 확정봉 3행이 화면에서 사라진다.
        assert!(
            us_live_leg_needed("20260811", sunday),
            "스토어가 밀려 있으면 라이브 레그가 그 구간을 이어야 한다"
        );
        // 세션이 열려 있으면 스토어가 아무리 최신이어도 진행 중 봉 때문에 필요하다.
        let regular = us_session::local_yyyymmdd_hhmmss_to_epoch("20260814", "103000");
        assert!(us_session::at(regular).open);
        assert!(us_live_leg_needed("20260814", regular));
        // 파싱 불가한 커버리지(스토어 없음)는 **보수적으로 필요**로 본다.
        assert!(us_live_leg_needed("", sunday));
    }

    /// 스토어 히트 경로가 스토어 미스 경로보다 **비싼 콜을 쓰지 않는다**.
    /// (종전에는 스토어가 채워질수록 3콜 → 5콜로 늘었다.)
    #[test]
    fn store_hit_live_leg_never_costs_more_than_the_store_miss_leg() {
        // 종전 리터럴은 `minute_max_pages(2)` = **5** 였다(주기 무시). 종전 산식
        // `(days*2+1).clamp(2,5)` 도 days=1 에 3, days=2 에 5 를 냈다. 아래 실측
        // 기반 값들을 못박아 두면 둘 중 무엇이 되살아나도 여기서 깨진다.
        //
        // 행수는 [`minute_rows_per_trading_day`] = 1,320/ncnt 이고 페이지는 500행이다.
        for (ncnt, days, pages) in [
            (3u32, 1u32, 1u32), // 440행 — 데스크 기본 요청. 종전 산식이면 3.
            (3, 2, 2),          //   880행. 종전 리터럴/산식이면 5.
            (1, 1, 3),          // 1,320행 — 1분봉만 여러 페이지다.
            (1, 2, 5),          // 2,640행 → 6페이지지만 상한 5에서 잘린다.
            (240, 1, 1),        //     5행.
        ] {
            assert_eq!(minute_max_pages(ncnt, days), pages, "{ncnt}m/{days}d");
        }
        // 그리고 히트 레그가 미스 레그보다 **비싸질 수 없다**: 두 레그는 같은
        // `(ncnt, days)` 로 같은 함수를 부르므로, 이 함수가 그 두 인자 말고 다른
        // 것에 의존하지 않는다는 사실이 곧 그 보장이다(호출 순서·횟수 무관).
        for ncnt in [1u32, 3, 5, 15, 60, 240] {
            for days in 1..=max_minute_days(ncnt) {
                let first = minute_max_pages(ncnt, days);
                assert_eq!(
                    minute_max_pages(ncnt, days),
                    first,
                    "{ncnt}m/{days}d 비결정적"
                );
                assert!(first <= 5, "{ncnt}m/{days}d 가 LS 예산 상한을 넘는다");
            }
        }
        // 스토어 레그가 기여할 수 없는 폭(days=1)에서는 스토어를 읽지 않는다는 규약을
        // 산식으로 고정한다: keep_recent_trading_days(1) 이 남기는 거래일은 진행 중
        // 거래일 하나뿐이고, 그 거래일은 스토어에 절대 들어가지 않는다.
        assert_eq!(default_minute_days(1), 1);
    }

    #[test]
    fn n15_d_cache_cold_days_one_runs_live_before_any_store_miss() {
        let now = us_session::local_yyyymmdd_hhmmss_to_epoch("20260908", "103000");
        let plan =
            minute_range_plan("20260908", 1, true, now, &std::collections::HashSet::new()).unwrap();
        assert!(plan.current_requested);
        assert!(plan.completed_trading_dates.is_empty());
        assert!(!minute_store_leg_usable(&plan, ""));
        assert_eq!(
            minute_leg_decision(true, plan.current_requested, true),
            MinuteLegDecision::FetchLive
        );
    }

    #[test]
    fn n15_d_cache_hit_keeps_successful_live_provenance() {
        let _serial = lock_chart_cache();
        reset_cache_for_test();
        let key = format!("82NFLX|g3203|1|1|20260908|t1|{BAR_LABEL_CACHE_TOKEN}");
        let mut result = fetch_with(vec![bar("20260908", "103000")]);
        result.prov.source = "live".into();
        result.prov.live_rows = 1;
        result.prov.live_leg_rows = 1;
        result.prov.live_leg_outcome = "bars".into();
        store_cache(&key, Arc::new(result), MINUTE_TTL, MINUTE_STALE);
        let hit = load_cache(&key, false).expect("cache hit");
        assert_eq!(hit.prov.source, "live");
        assert_eq!(hit.prov.live_leg_outcome, "bars");
        assert_eq!(hit.fetch.candles.len(), 1);
        reset_cache_for_test();
    }

    #[test]
    fn n15_d_explicit_historical_store_miss_uses_bounded_live_leg() {
        let now = us_session::local_yyyymmdd_hhmmss_to_epoch("20260908", "103000");
        let plan =
            minute_range_plan("20260831", 3, true, now, &std::collections::HashSet::new()).unwrap();
        assert!(!plan.current_requested);
        assert_eq!(
            plan.completed_trading_dates,
            ["20260827", "20260828", "20260831"]
        );
        assert_eq!(plan.history_read_from.as_deref(), Some("20260826"));
        assert_eq!(
            minute_leg_decision(true, false, false),
            MinuteLegDecision::FetchLive
        );
        assert!(minute_plan_contains(&plan, &bar("20260831", "103000")));
        assert!(
            !minute_plan_contains(&plan, &bar("20260908", "103000")),
            "과거 edate를 무시한 최신 응답을 섞으면 안 된다"
        );
        assert_eq!(minute_max_pages(1, 3), 5, "기존 페이지 상한 유지");
    }

    #[test]
    fn n15_d_closed_and_holiday_days_read_the_last_completed_session() {
        let sunday = us_session::local_yyyymmdd_hhmmss_to_epoch("20260816", "130000");
        let weekend = minute_range_plan(
            "20260816",
            1,
            true,
            sunday,
            &std::collections::HashSet::new(),
        )
        .unwrap();
        assert!(!weekend.current_requested);
        assert_eq!(weekend.completed_trading_dates, ["20260814"]);
        assert_eq!(weekend.history_read_from.as_deref(), Some("20260813"));

        // 2026-09-07 Labor Day. 시각표만 보면 월요일이라 열려 있지만 정본 달력의
        // 휴장 증거가 current를 끄고 직전 금요일 완료 이력을 요구해야 한다.
        let holiday_now = us_session::local_yyyymmdd_hhmmss_to_epoch("20260907", "103000");
        assert!(us_session::at(holiday_now).open, "시각표 대조군");
        let closed = [chrono::NaiveDate::from_ymd_opt(2026, 9, 7).unwrap()]
            .into_iter()
            .collect();
        let holiday = minute_range_plan("20260907", 1, true, holiday_now, &closed).unwrap();
        assert!(!holiday.current_requested);
        assert_eq!(holiday.completed_trading_dates, ["20260904"]);
        assert!(minute_store_leg_usable(&holiday, "20260904"));
    }

    #[test]
    fn n15_d_current_unavailable_is_not_a_fake_empty_success() {
        let mut result = fetch_with(vec![]);
        result.fetch.genuine_empty = true;
        result.prov.source = "live".into();
        result.prov.include_today = true;
        result.prov.live_leg_outcome = "no_row".into();
        result.prov.current_bar_state = "missing_retryable".into();
        let body = render(
            "NFLX",
            "82",
            "1m",
            Some(1),
            None,
            3000,
            &Arc::new(result),
            false,
            None,
        );
        assert_eq!(body["count"], 0);
        assert_ne!(body["empty_reason"], Value::Null);
        assert_eq!(body["live_leg_outcome"], "no_row");
        assert_eq!(body["current_bar_state"], "missing_retryable");
    }

    #[test]
    fn n15_d_true_history_gap_keeps_the_typed_store_miss_decision() {
        let now = us_session::local_yyyymmdd_hhmmss_to_epoch("20260908", "103000");
        let closed = [chrono::NaiveDate::from_ymd_opt(2026, 9, 7).unwrap()]
            .into_iter()
            .collect();
        let plan = minute_range_plan("20260908", 1, false, now, &closed).unwrap();
        assert!(!plan.current_requested);
        assert_eq!(plan.completed_trading_dates, ["20260904"]);
        assert_eq!(plan.history_read_from.as_deref(), Some("20260903"));
        assert_eq!(
            minute_leg_decision(false, false, false),
            MinuteLegDecision::StoreMiss
        );
        assert_eq!(
            minute_leg_decision(false, false, true),
            MinuteLegDecision::StoreOnly
        );
    }

    /// 페이지 상한은 날짜별 한 봉으로 지울 수 없고, 중간 완료 거래일 공백도
    /// provider 종료 신호만으로 완전 이력이 되지 않는다.
    #[test]
    fn n15_d_provider_page_cap_and_middle_gap_stay_incomplete() {
        let now = us_session::local_yyyymmdd_hhmmss_to_epoch("20260908", "103000");
        let plan =
            minute_range_plan("20260831", 3, true, now, &std::collections::HashSet::new()).unwrap();

        let capped = assess_minute_provider_fetch(
            &plan,
            vec![
                bar("20260827", "042000"),
                bar("20260828", "093000"),
                bar("20260831", "093000"),
            ],
            false,
            true,
            5,
            3,
        );
        assert!(capped.truncated, "날짜별 한 봉으로 페이지 절단을 지웠다");
        assert!(matches!(
            capped.issue,
            Some(MinuteProviderIssue::Incomplete(ref reason))
                if reason.contains("앞 경계")
        ));

        let gap = assess_minute_provider_fetch(
            &plan,
            vec![bar("20260827", "093000"), bar("20260831", "093000")],
            false,
            false,
            5,
            3,
        );
        assert!(gap.truncated);
        assert!(matches!(
            gap.issue,
            Some(MinuteProviderIssue::Incomplete(ref reason))
                if reason.contains("20260828")
        ));

        // 넓힌 sdate에 못 닿았어도 최신→과거 walk가 요청 첫 거래일보다 과거로
        // 실제 넘어갔다면 요청 범위는 완결이다. 이 증거가 있어야만 절단을 지운다.
        let crossed = assess_minute_provider_fetch(
            &plan,
            vec![
                bar("20260826", "093000"),
                bar("20260827", "093000"),
                bar("20260828", "093000"),
                bar("20260831", "093000"),
            ],
            false,
            true,
            5,
            3,
        );
        assert!(!crossed.truncated);
        assert!(crossed.issue.is_none());
        assert_eq!(
            crossed.candles.len(),
            3,
            "경계 증거용 과거 봉은 응답에서 제외"
        );
    }

    #[test]
    fn w4_empty_and_partial_chart_json_preserves_rows_without_evidence_permission() {
        let now = us_session::local_yyyymmdd_hhmmss_to_epoch("20260908","103000");
        let plan = minute_range_plan("20260908",1,true,now,&std::collections::HashSet::new()).unwrap();
        let assessment = assess_minute_provider_fetch(&plan,vec![],false,false,3,1);
        assert!(assessment.issue.is_none());
        assert!(!assessment.truncated);
        assert_eq!(assessment.received_rows,0);
        let mut empty = fetch_with(vec![]);
        empty.fetch.genuine_empty = true;
        empty.prov.live_leg_outcome = "no_row".into();
        let body = render("AAPL","82","1m",Some(1),None,100,&Arc::new(empty),false,None);
        assert_eq!(body["candles"],json!([]));
        assert_eq!(body["count"],0);
        assert_eq!(body["empty_kind"],"axis_empty");
        let input = bar("20260908","093200");
        let mut partial = fetch_with(vec![input.clone()]);
        partial.fetch.truncated = true;
        partial.fetch.parse_errors = 1;
        partial.prov.intraday = Some(json!({"error":"generation_unavailable:calendar"}));
        let body = render("AAPL","82","1m",Some(1),None,100,&Arc::new(partial),false,None);
        assert_eq!(body["count"],1);
        assert_eq!(body["candles"][0]["ts"],input.ts);
        assert_eq!((body["candles"][0]["open"].as_f64(),body["candles"][0]["high"].as_f64(),body["candles"][0]["low"].as_f64(),body["candles"][0]["close"].as_f64(),body["candles"][0]["volume"].as_f64()),(Some(1.),Some(2.),Some(0.5),Some(1.5),Some(10.)));
        assert_eq!(body["intraday_evidence_result"]["error"],"generation_unavailable:calendar");
        assert_eq!(body["truncated"],true);
    }

    #[test]
    fn n15_d_out_of_range_provider_rows_are_not_axis_empty() {
        let now = us_session::local_yyyymmdd_hhmmss_to_epoch("20260908", "103000");
        let plan =
            minute_range_plan("20260831", 1, true, now, &std::collections::HashSet::new()).unwrap();
        let outside = assess_minute_provider_fetch(
            &plan,
            vec![bar("20260908", "093000"), bar("20260908", "093100")],
            false,
            false,
            3,
            1,
        );
        assert_eq!(outside.received_rows, 2, "필터 전 provider 행수를 잃었다");
        assert!(outside.candles.is_empty());
        let reason = match outside.issue {
            Some(MinuteProviderIssue::RangeUnavailable(reason)) => reason,
            other => panic!("범위 미확보 분류가 아니다: {other:?}"),
        };

        let mut result = fetch_with(vec![]);
        result.fetch.truncated = true;
        result.prov.source = "live".into();
        result.prov.live_leg_rows = outside.received_rows;
        result.prov.live_leg_outcome = "error".into();
        result.prov.live_error = Some(reason.clone());
        result.prov.provider_error_class = "range_unavailable".into();
        result.prov.provider_error_message = reason.clone();
        result.prov.truncated_reason = reason;
        let body = render(
            "NFLX",
            "82",
            "1m",
            Some(1),
            None,
            3000,
            &Arc::new(result),
            false,
            None,
        );
        assert_eq!(body["count"], 0);
        assert_eq!(body["empty_kind"], "fetch_failed");
        assert_ne!(body["empty_kind"], "axis_empty");
        assert_eq!(body["live_leg_rows"], 2);
        assert_eq!(body["live_leg_outcome"], "error");
        assert_eq!(body["provider_error_class"], "range_unavailable");
        assert!(body["empty_reason"]
            .as_str()
            .is_some_and(|text| text.contains("provider가 요청 범위를 확보하지 못했다")));
    }

    /// 일봉 계열 라이브 레그가 스토어 지연을 **1페이지 안에서** 잇는지.
    #[test]
    fn daily_live_window_bridges_the_store_lag() {
        assert_eq!(calendar_days_between("20260701", "20260807"), Some(37));
        assert_eq!(calendar_days_between("", "20260807"), None);
        // 30 거래일쯤 멈춘 스토어(≈43 캘린더일)는 D 의 1페이지 한도(724일) 안이라
        // 창을 넓혀 잇는다.
        assert!(43 + 2 <= daily_live_max_back("D"));
        // 3년 멈춘 스토어는 못 잇는다 → 스토어를 쓰지 않고 종전 LS 경로로 간다.
        assert!(1100 > daily_live_max_back("D"));
        assert!(daily_live_base_back("Y") < daily_live_max_back("Y"));
    }

    /// 캘린더가 아니라 **응답에 실제로 있는 거래일**로 자른다 — 주말/공휴일 지식이
    /// 필요 없고, 토스 캘린더 같은 외부 소스에 의존하지 않는다.
    #[test]
    fn recent_trading_days_cut_uses_dates_present_in_the_response() {
        let mut bars = vec![
            bar("20260806", "093000"),
            bar("20260806", "160000"),
            bar("20260807", "093000"),
            bar("20260807", "160000"),
        ];
        keep_recent_trading_days(&mut bars, 1);
        assert_eq!(bars.len(), 2);
        assert!(bars.iter().all(|b| b.local_date == "20260807"));

        let mut bars = vec![bar("20260806", "093000"), bar("20260807", "093000")];
        keep_recent_trading_days(&mut bars, 5);
        assert_eq!(bars.len(), 2, "요청 일수보다 적으면 그대로 둔다");
    }

    /// D14-c: 분봉의 `pre`/`regular`/`after` 는 한 줄 시간순이고, `daytime` 만
    /// 따로 남는다. 세션 필터가 정확히 일치해야 하는 것은 `daytime` 과 일봉뿐이다.
    #[test]
    fn minute_session_tokens_are_chronological_and_daytime_stays_separate() {
        // 2026-08-06 은 목요일이다. 목요일 21:30 ET 야간은 거래일이 금요일이라
        // 열려 있고(주간거래), 금요일 21:30 이었다면 거래일이 토요일이라 closed 다
        // — 계약본의 거래일 기준 주말 판정을 그대로 탄다.
        let data = Arc::new(fetch_with(vec![
            bar("20260806", "213000"), // daytime (거래일 2026-08-07)
            bar("20260807", "061500"), // premarket
            bar("20260807", "093000"), // regular
            bar("20260807", "151500"), // regular
            bar("20260807", "171500"), // after
        ]));
        for token in [
            us_session::PREMARKET,
            us_session::REGULAR,
            us_session::AFTER,
        ] {
            let filter = normalize_chart_session(Some(1), Some(token));
            assert_eq!(filter, None, "{token} 분봉 요청은 시간순으로 정규화된다");
            let out = render("AAPL", "82", "1m", Some(1), filter, 3000, &data, false, None);
            assert_eq!(out["count"], 4, "{token}");
            assert_eq!(out["session"], "all", "{token}");
            let times: Vec<_> = out["candles"]
                .as_array()
                .unwrap()
                .iter()
                .map(|c| c["local_time"].as_str().unwrap())
                .collect();
            assert_eq!(times, ["061500", "093000", "151500", "171500"], "{token}");
            for c in out["candles"].as_array().unwrap() {
                assert_ne!(c["session"], "daytime");
            }
        }
        // daytime 만 자기 필터를 유지한다.
        let filter = normalize_chart_session(Some(1), Some(us_session::DAYTIME));
        assert_eq!(filter, Some(us_session::DAYTIME));
        let daytime = render("AAPL", "82", "1m", Some(1), filter, 3000, &data, false, None);
        assert_eq!(daytime["count"], 1);
        assert_eq!(daytime["session"], "daytime");
        assert_eq!(daytime["candles"][0]["session"], "daytime");
        // 야간 봉의 거래일은 익일이다 — 이 값으로 잘라야 오버나이트 곡선이
        // 자정에서 두 조각 나지 않는다.
        assert_eq!(daytime["candles"][0]["trading_date"], "2026-08-07");
        assert_eq!(daytime["candles"][0]["local_date"], "20260806");

        let all = render("AAPL", "82", "1m", Some(1), None, 3000, &data, false, None);
        assert_eq!(all["count"], 4);
        assert_eq!(all["total_count"], 5);
        assert_eq!(all["session_counts"]["regular"], 2);
        assert_eq!(all["session_counts"]["after"], 1);
        assert_eq!(all["session_counts"]["daytime"], 1);
        assert_eq!(all["session_counts"]["closed"], 0);
        assert_eq!(all["session_unlabeled"], 0);

        // 일봉 계열의 세션 정규화는 기존 그대로다(정확 일치).
        let filter = normalize_chart_session(None, Some(us_session::REGULAR));
        assert_eq!(filter, Some(us_session::REGULAR));
        let daily = render("AAPL", "82", "D", None, filter, 3000, &data, false, None);
        assert_eq!(daily["count"], 2);
        assert_eq!(daily["session"], "regular");
    }

    /// 240m 경계 봉: 16:00 시작(애프터)은 포함, 20:00 시작(주간거래)은 제외.
    #[test]
    fn chronological_minute_filter_keeps_the_after_boundary_bar() {
        let data = Arc::new(fetch_with(vec![
            bar("20260806", "040000"), // premarket 04:00~08:00
            bar("20260806", "080000"), // premarket→regular 08:00~12:00
            bar("20260806", "160000"), // after 16:00~20:00
            bar("20260806", "200000"), // daytime 20:00~24:00
        ]));
        let out = render("AAPL", "82", "240m", Some(240), None, 3000, &data, false, None);
        let times: Vec<_> = out["candles"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c["local_time"].as_str().unwrap())
            .collect();
        assert_eq!(times, ["040000", "080000", "160000"]);
        assert_eq!(out["count"], 3);
        assert_eq!(out["session_counts"]["daytime"], 1);
    }

    /// 봉이 없을 때 **왜** 없는지가 항상 실린다. 조용한 빈 배열은 프론트가
    /// "이 세션엔 데이터가 없다"로 오독해 다른 세션으로 폴백하게 만든다.
    #[test]
    fn empty_results_always_carry_a_reason() {
        // (1) 세션 필터가 걸러낸 경우 — 전체엔 봉이 있다고 말해 준다.
        let data = Arc::new(fetch_with(vec![bar("20260807", "093000")]));
        let out = render(
            "AAPL",
            "82",
            "1m",
            Some(1),
            Some(us_session::AFTER),
            3000,
            &data,
            false,
            None,
        );
        assert_eq!(out["count"], 0);
        assert_eq!(out["total_count"], 1);
        assert!(out["empty_reason"].as_str().unwrap().contains("after"));
        // 기계 분기 어휘도 함께 — 국장(`store_routes::empty_series_kind`)과 같은 표다.
        assert_eq!(out["empty_kind"], "window");

        // (2) LS 가 자료 없음으로 답한 경우.
        let mut genuine = fetch_with(vec![]);
        genuine.fetch.genuine_empty = true;
        let out = render(
            "ZZZZ",
            "82",
            "1m",
            Some(1),
            None,
            3000,
            &Arc::new(genuine),
            false,
            None,
        );
        assert!(out["empty_reason"].as_str().unwrap().contains("IGW40011"));
        assert_eq!(out["empty_kind"], "axis_empty");

        // (3) stale 응답은 사유와 stale 표식을 함께 단다.
        let out = render(
            "AAPL",
            "82",
            "1m",
            Some(1),
            None,
            3000,
            &data,
            true,
            Some("LS 예산 초과"),
        );
        assert_eq!(out["stale"], true);
        assert_eq!(out["error"], "LS 예산 초과");

        // (4) 봉이 있으면 두 필드 모두 null — "행이 있는데 사유가 붙는" 일은 없다.
        let out = render("AAPL", "82", "1m", Some(1), None, 3000, &data, false, None);
        assert_eq!(out["count"], 1);
        assert!(out["empty_reason"].is_null());
        assert!(out["empty_kind"].is_null());
    }

    /// 응답이 현지 벽시계를 그대로 들고 나간다 — 프론트가 타임존을 다시
    /// 계산할 필요가 없어야 한다(요구사항 3). `ts`/`local_time` 은 구간 **시작**,
    /// `ts_end`/`local_time_end` 는 구간 끝(= LS 원문 라벨)이다.
    #[test]
    fn response_carries_local_wall_clock_with_both_interval_edges() {
        let data = Arc::new(fetch_with(vec![bar("20260807", "093000")]));
        let out = render("AAPL", "82", "1m", Some(1), None, 3000, &data, false, None);
        let c = &out["candles"][0];
        assert_eq!(c["local_date"], "20260807");
        assert_eq!(c["local_time"], "093000");
        assert_eq!(c["session"], "regular");
        assert_eq!(c["trading_date"], "2026-08-07");
        assert_eq!(out["bar_labeling"], us_session::BAR_LABELING);
        // 구간은 [ts, ts_end) 반열림이고 폭은 정확히 한 주기다.
        assert_eq!(c["local_time_end"], "093100");
        assert_eq!(c["local_date_end"], "20260807");
        assert_eq!(
            c["ts_end"].as_i64().unwrap() - c["ts"].as_i64().unwrap(),
            60
        );
        // ts 는 EDT(UTC-4) 기준 절대 epoch — 2026-08-07 09:30 ET = 13:30 UTC.
        assert_eq!(c["ts"].as_i64().unwrap(), 1_786_109_400);
        // KST(+9)로 해석하면(프론트 toKstTimestamp 버그) 13시간 어긋난다.
        assert_ne!(
            c["ts"].as_i64().unwrap(),
            crate::candle::kst_naive_to_epoch(
                chrono::NaiveDate::from_ymd_opt(2026, 8, 7)
                    .unwrap()
                    .and_hms_opt(9, 30, 0)
                    .unwrap()
            )
        );
        assert_eq!(out["timezone"], us_session::ZONE_NAME);
        assert_eq!(out["session_exact"], true);
        assert!(out["session_note"].as_str().unwrap().contains("귀속"));
    }

    /// `session_exact` 는 **격자가 세션 경계를 나누는가**다(주기 크기가 아니다).
    ///
    /// 종전 정의(`ncnt == 1`)는 두 방향으로 틀렸다: 1분봉도 끝 라벨 때문에 경계마다
    /// 한 봉씩 어긋나 있었고(= true 가 거짓말), 15분봉은 경계 570/960/1200/240 을
    /// 모두 나누므로 실제로는 정확한데 false 로 말하고 있었다.
    #[test]
    fn session_exactness_follows_grid_alignment_not_bucket_size() {
        let data = Arc::new(fetch_with(vec![bar("20260807", "093000")]));
        for (ncnt, want) in [(1u32, true), (3, true), (15, true), (7, false), (4, false)] {
            let out = render(
                "AAPL",
                "82",
                "1m",
                Some(ncnt),
                None,
                3000,
                &data,
                false,
                None,
            );
            assert_eq!(out["session_exact"], want, "{ncnt}분");
            assert_eq!(out["period"], format!("{ncnt}m"));
            // 추측(자정 정렬 격자 전제)임을 응답이 밝힌다.
            assert_eq!(out["session_exact_basis"], us_session::SESSION_EXACT_BASIS);
        }
        // 일봉 계열은 세션 개념이 없으므로 정확성을 주장하지 않는다.
        let out = render("AAPL", "82", "D", None, None, 3000, &data, false, None);
        assert_eq!(out["session_exact"], false);
    }

    /// 주간거래 창이 LS 헤더에서 확인됐는지를 응답이 스스로 말한다(요구 3).
    /// KIS BAQ 와의 한 시간 차이도 같은 필드에 남는다.
    #[test]
    fn daytime_window_states_its_source_and_the_kis_order_window_gap() {
        // 실측 헤더(2026-08-07 AAPL/NAS): s_time=200000, e_time=180000.
        let mut f = fetch_with(vec![bar("20260806", "213000")]);
        f.fetch.market_open_local = "200000".into();
        f.fetch.market_close_local = "180000".into();
        let out = render(
            "AAPL",
            "82",
            "1m",
            Some(1),
            None,
            3000,
            &Arc::new(f),
            false,
            None,
        );
        let src = &out["daytime_window_source"];
        assert_eq!(src["start_local"], "200000");
        assert_eq!(src["basis"], "ls_g3203_s_time");
        assert_eq!(src["confirmed_by_ls_header"], true);
        let note = src["note"].as_str().unwrap();
        assert!(note.contains("KST 10:00"), "{note}");
        assert!(note.contains("BAQ"), "{note}");
        // A header is shown as received, without promoting it to an all-date
        // supply verdict. Only a dated policy window may carry that state.
        let hours = out["market_hours_note"].as_str().unwrap();
        assert!(hours.contains("18:00"), "{hours}");
        assert!(hours.contains("미확인"), "{hours}");
        assert!(!hours.contains("공급 종료"), "{hours}");

        // 헤더가 다른 값을 주면 "계약본 표 단독"이라고 정직하게 말한다.
        let mut f = fetch_with(vec![bar("20260806", "213000")]);
        f.fetch.market_open_local = "210000".into();
        let out = render(
            "AAPL",
            "82",
            "1m",
            Some(1),
            None,
            3000,
            &Arc::new(f),
            false,
            None,
        );
        assert_eq!(out["daytime_window_source"]["basis"], "contract_table_only");
        assert_eq!(
            out["daytime_window_source"]["confirmed_by_ls_header"],
            false
        );
    }

    /// `date` 가 현지가 아니라 한국 일자였다면 ts 가 미래로 튄다 — 조용히 보정하지
    /// 않고 플래그를 세워 프로브가 필요함을 알린다(CLAUDE.md 19 추측 금지).
    #[test]
    fn future_timestamps_flag_a_suspect_date_basis() {
        let future = chrono::Utc::now().timestamp() + 30 * 3600;
        let mut b = bar("20260807", "093000");
        b.ts = future;
        let data = Arc::new(fetch_with(vec![b]));
        let out = render("AAPL", "82", "1m", Some(1), None, 3000, &data, false, None);
        assert_eq!(out["local_date_basis"], "suspect_kst");

        let sane = Arc::new(fetch_with(vec![bar("20260807", "093000")]));
        let out = render("AAPL", "82", "1m", Some(1), None, 3000, &sane, false, None);
        assert_eq!(out["local_date_basis"], "local");
    }

    /// 일봉은 세션 라벨을 지어내지 않는다.
    #[test]
    fn daily_series_have_no_invented_session_labels() {
        let daily = OverseasCandle {
            ts: us_session::local_yyyymmdd_hhmmss_to_epoch("20260807", ""),
            local_date: "20260807".into(),
            local_time: String::new(),
            trading_date: "2026-08-07".into(),
            session: None,
            open: 1.0,
            high: 2.0,
            low: 0.5,
            close: 1.5,
            volume: 10.0,
            amount: 15.0,
        };
        let mut f = fetch_with(vec![daily]);
        f.fetch.tr = "g3204".into();
        f.fetch.gubun = "2".into();
        f.prov.source = "ls_g3204".into();
        let out = render(
            "AAPL",
            "82",
            "D",
            None,
            None,
            3000,
            &Arc::new(f),
            false,
            None,
        );
        assert_eq!(out["candles"][0]["session"], Value::Null);
        assert_eq!(out["session_unlabeled"], 1);
        assert_eq!(out["period"], "D");
        assert_eq!(out["gubun"], "2");
        assert_eq!(out["source"], "ls_g3204");
    }

    /// `CHART_CACHE` 는 프로세스 전역이라 이를 만지는 테스트는 **서로 직렬화해야
    /// 한다**. cargo 는 테스트를 스레드로 병렬 실행하므로, 직렬화가 없으면 한
    /// 테스트의 `reset_cache_for_test()` 가 다른 테스트의 적재와 단언 사이에
    /// 끼어들어 간헐 실패한다(실제로 `cache_evicts_on_total_bars_...` 가
    /// `entries: 4` 를 기대하는 자리에서 `2` 를 받아 깨졌다).
    /// 잠금 자체가 검사 대상이 아니므로 poisoning 은 무시하고 통과시킨다 —
    /// 안 그러면 먼저 깨진 테스트 하나가 나머지를 전부 가짜로 실패시킨다.
    static CACHE_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn lock_chart_cache() -> std::sync::MutexGuard<'static, ()> {
        CACHE_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner())
    }


    /// Inject the prior 1m desk observation for `symbol` under the route's key.


    /// UC-3: 재수집 뒤 그 종목의 캐시만 두 거래소 축 모두 비운다(다른 종목·접두 겹침 유지).
    #[test]
    fn uc3_invalidate_symbol_cache_drops_only_that_symbol() {
        let _serial = lock_chart_cache();
        reset_cache_for_test();
        let keys = [
            format!("82AAPL|g3204|D|auto|20260925|t0|legacy|{BAR_LABEL_CACHE_TOKEN}"),
            format!("81AAPL|g3203|1|1|20260925|t1|legacy|{BAR_LABEL_CACHE_TOKEN}"),
            format!("82AAPLX|g3204|D|auto|20260925|t0|legacy|{BAR_LABEL_CACHE_TOKEN}"),
            format!("82MSFT|g3204|D|auto|20260925|t0|legacy|{BAR_LABEL_CACHE_TOKEN}"),
        ];
        for key in &keys {
            store_cache(key, Arc::new(fetch_with(vec![])), DAILY_TTL, DAILY_STALE);
        }
        assert_eq!(invalidate_symbol_cache("aapl"), 2);
        assert!(load_cache(&keys[0], true).is_none());
        assert!(load_cache(&keys[1], true).is_none());
        assert!(load_cache(&keys[2], true).is_some());
        assert!(load_cache(&keys[3], true).is_some());
        reset_cache_for_test();
    }

    /// 캐시는 (거래소·종목·TR·주기·구간)만으로 키를 만든다 — 세션/limit 이 키에
    /// 들어가면 탭을 옮길 때마다 LS 를 다시 때린다(CLAUDE.md 7).
    #[test]
    fn cache_round_trip_ignores_session_and_limit() {
        let _serial = lock_chart_cache();
        reset_cache_for_test();
        let key = format!("82AAPL|g3203|1|1|20260807|t1|{BAR_LABEL_CACHE_TOKEN}");
        assert!(load_cache(&key, false).is_none());
        store_cache(
            &key,
            Arc::new(fetch_with(vec![bar("20260807", "093000")])),
            MINUTE_TTL,
            MINUTE_STALE,
        );
        assert!(load_cache(&key, false).is_some());
        // 만료 창을 0 으로 주면 미스여야 한다(TTL 이 실제로 적용된다는 확인).
        let expired = format!("{key}|expired");
        store_cache(
            &expired,
            Arc::new(fetch_with(vec![bar("20260807", "093000")])),
            std::time::Duration::ZERO,
            std::time::Duration::ZERO,
        );
        assert!(load_cache(&expired, false).is_none());
        // 규약 세대가 키에 박혀 있어야 구·신 본문이 한 캐시에 섞이지 않는다.
        assert!(load_cache("82AAPL|g3203|1|1|20260807", false).is_none());
        // `include_today` 도 키의 일부다 — 안 그러면 옵트아웃 요청이 오늘 봉이
        // 들어 있는 캐시를 그대로 받아 "확정만"이 거짓말이 된다.
        let optout = format!("82AAPL|g3203|1|1|20260807|t0|{BAR_LABEL_CACHE_TOKEN}");
        assert!(load_cache(&optout, false).is_none());
        reset_cache_for_test();
    }

    /// 캐시가 **봉 수**로도 묶인다 — 일봉 계열이 스토어 전량을 담게 되면서
    /// 엔트리 하나가 828봉에서 수천 봉으로 커졌고, 엔트리 수만 세면 그 증가가
    /// 그대로 메모리 증가가 된다.
    #[test]
    fn cache_evicts_on_total_bars_not_only_on_entry_count() {
        let _serial = lock_chart_cache();
        reset_cache_for_test();
        // 상한을 혼자 넘는 엔트리 하나 — 캐시를 비우고 자기만 남는다(무한 루프 없음).
        let huge = std::iter::repeat_with(|| bar("20260807", "093000"))
            .take(8)
            .collect::<Vec<_>>();
        let deep = Arc::new(fetch_with(huge));
        for i in 0..4 {
            store_cache(
                &format!("bars-key-{i}"),
                deep.clone(),
                MINUTE_TTL,
                MINUTE_STALE,
            );
        }
        let (entries, bars) = {
            let cache = CHART_CACHE.lock().unwrap();
            (cache.len(), cached_bars(&cache))
        };
        // 상한(2,000,000봉)에는 한참 못 미치므로 넷 다 살아 있어야 한다 —
        // 봉 기준 축출이 정상 규모에서 과잉 동작하지 않는다는 확인.
        assert_eq!(entries, 4);
        assert_eq!(bars, 32);
        assert!(bars < CACHE_MAX_BARS);
        reset_cache_for_test();
    }

    #[test]
    fn missing_retryable_is_never_stored_in_rust_chart_cache() {
        let _serial = lock_chart_cache();
        reset_cache_for_test();
        let mut data = fetch_with(vec![bar("20260807", "093000")]);
        data.prov.current_bar_state = "missing_retryable".into();
        store_cache("missing", Arc::new(data), MINUTE_TTL, MINUTE_STALE);
        assert!(load_cache("missing", true).is_none());
    }

    #[test]
    fn not_expected_rust_cache_never_crosses_retry_at() {
        let _serial = lock_chart_cache();
        reset_cache_for_test();
        let retry_ts = chrono::Utc::now().timestamp() + 37;
        let mut data = fetch_with(vec![]);
        data.prov.current_bar_state = "not_expected".into();
        data.prov.retry_at = rfc3339_epoch(retry_ts);
        store_cache(
            "not-expected",
            Arc::new(data),
            std::time::Duration::from_secs(600),
            std::time::Duration::from_secs(12 * 3600),
        );
        let retry_at =
            std::time::UNIX_EPOCH + std::time::Duration::from_secs(retry_ts.max(0) as u64);
        let cache = CHART_CACHE.lock().unwrap();
        let entry = cache.get("not-expected").unwrap();
        assert!(entry.fresh_expires_at <= retry_at);
        assert!(entry.stale_expires_at <= retry_at);
        drop(cache);
        reset_cache_for_test();
    }

    /// g3204 D 저장 확정(익일 평일 09:30 ET) 경계를 캐시 TTL 이 가로지르지 않는다.
    #[test]
    fn daily_settlement_0930_boundary_cuts_0925_cache_and_finality_stays_provisional() {
        let et = |y, m, d, hh, mi| {
            us_session::local_naive_to_epoch(
                chrono::NaiveDate::from_ymd_opt(y, m, d)
                    .unwrap()
                    .and_hms_opt(hh, mi, 0)
                    .unwrap(),
            )
        };
        let long = std::time::Duration::from_secs(8 * 3600);
        let (retry, is_boundary) = daily_authority_retry(et(2026, 12, 7, 9, 25), long);
        assert_eq!(retry, et(2026, 12, 7, 9, 30));
        assert!(is_boundary, "09:25 ET 캐시는 09:30 ET 정산 경계에서 절단된다");
        let (retry, is_boundary) = daily_authority_retry(et(2026, 12, 7, 9, 31), long);
        assert_eq!(retry, et(2026, 12, 7, 16, 0));
        assert!(is_boundary);
        // ET 20:05 에도 당일 D 현재 봉은 부분 거래량이므로 final 이 아니다.
        assert_eq!(
            current_bar_finality("D", None, true, et(2026, 12, 7, 20, 5)),
            "provisional"
        );
    }

    #[test]
    fn current_daily_cache_never_crosses_close_or_settlement_authority_boundary() {
        let _serial = lock_chart_cache();
        for (key, now_text, boundary_text) in [
            (
                "forming-close",
                "2026-09-03T19:59:30Z",
                "2026-09-03T20:00:00Z",
            ),
            (
                "provisional-final",
                "2026-09-03T23:59:30Z",
                "2026-09-04T00:00:00Z",
            ),
        ] {
            reset_cache_for_test();
            let now = chrono::DateTime::parse_from_rfc3339(now_text)
                .unwrap()
                .timestamp();
            let boundary = chrono::DateTime::parse_from_rfc3339(boundary_text)
                .unwrap()
                .timestamp();
            let (retry, is_boundary) = daily_authority_retry(now, DAILY_TTL);
            assert_eq!(retry, boundary);
            assert!(is_boundary);

            let mut data = fetch_with(vec![bar("20260903", "160000")]);
            data.prov.current_bar_state = "present".into();
            data.prov.current_bar_finality = if key == "forming-close" {
                "forming".into()
            } else {
                "provisional".into()
            };
            data.prov.retry_at = rfc3339_epoch(retry);
            data.prov.authority_boundary_retry = true;
            store_cache(key, Arc::new(data), DAILY_TTL, DAILY_STALE);

            let cache = CHART_CACHE.lock().unwrap();
            let entry = cache.get(key).unwrap();
            let limit =
                std::time::UNIX_EPOCH + std::time::Duration::from_secs(boundary.max(0) as u64);
            assert!(entry.fresh_expires_at <= limit);
            assert!(entry.stale_expires_at <= limit);
            drop(cache);
        }
        reset_cache_for_test();
    }

    #[test]
    fn g3101_quote_seed_requires_complete_official_ohlcv() {
        let valid = json!({"g3101OutBlock": {
            "price":"105.5", "open":"100", "high":"110", "low":"99", "volume":"1234",
            "amount":"130000"
        }});
        let seed = quote_seed_from_g3101(&valid, "2026-09-03").expect("valid seed");
        assert_eq!(seed.trading_date, "2026-09-03");
        assert_eq!(seed.close, 105.5);
        assert_eq!(seed.volume, 1234.0);

        let missing_volume = json!({"g3101OutBlock": {
            "price":"105.5", "open":"100", "high":"110", "low":"99"
        }});
        assert!(quote_seed_from_g3101(&missing_volume, "2026-09-03").is_none());
    }

    #[test]
    fn g3101_quote_seed_capture_and_overlay_have_distinct_time_boundaries() {
        let regular = us_session::at(
            chrono::DateTime::parse_from_rfc3339("2026-09-03T15:33:00Z")
                .unwrap()
                .timestamp(),
        );
        assert!(quote_seed_capture_allowed("D", true, &regular));
        assert!(!quote_seed_capture_allowed("D", false, &regular));
        assert!(quote_seed_overlay_allowed(
            "D", true, &regular, false, false
        ));
        assert!(!quote_seed_overlay_allowed(
            "D", true, &regular, true, false
        ));
        assert!(!quote_seed_overlay_allowed(
            "D", true, &regular, false, true
        ));
        for period in ["W", "M", "Y"] {
            assert!(!quote_seed_capture_allowed(period, true, &regular));
            assert!(!quote_seed_overlay_allowed(
                period, true, &regular, false, false
            ));
        }

        let premarket = us_session::at(
            chrono::DateTime::parse_from_rfc3339("2026-09-03T10:00:00Z")
                .unwrap()
                .timestamp(),
        );
        assert!(!quote_seed_capture_allowed("D", true, &premarket));
        assert!(!quote_seed_overlay_allowed(
            "D", true, &premarket, false, false
        ));

        let after = us_session::at(
            chrono::DateTime::parse_from_rfc3339("2026-09-03T21:30:00Z")
                .unwrap()
                .timestamp(),
        );
        assert_eq!(after.code, us_session::AFTER);
        assert!(!quote_seed_capture_allowed("D", true, &after));
        assert!(quote_seed_overlay_allowed("D", true, &after, false, false));
    }

    #[test]
    fn official_daily_live_leg_starts_at_regular_open_and_stops_after_aftermarket() {
        let at = |text| {
            chrono::DateTime::parse_from_rfc3339(text)
                .unwrap()
                .timestamp()
        };
        assert!(!official_daily_live_leg_allowed(
            "D",
            at("2026-09-03T01:00:00Z")
        )); // daytime
        assert!(!official_daily_live_leg_allowed(
            "D",
            at("2026-09-03T12:00:00Z")
        )); // premarket
        assert!(official_daily_live_leg_allowed(
            "D",
            at("2026-09-03T14:00:00Z")
        )); // regular
        assert!(official_daily_live_leg_allowed(
            "D",
            at("2026-09-03T21:30:00Z")
        )); // after
        assert!(!official_daily_live_leg_allowed(
            "D",
            at("2026-09-04T01:00:00Z")
        )); // next daytime
        assert!(official_daily_live_leg_allowed(
            "W",
            at("2026-09-03T01:00:00Z")
        ));
    }

    #[test]
    fn regular_quote_seed_is_durably_preserved_and_reused_only_for_the_same_date() {
        let root_dir = crate::test_temp::TestTempDir::new("us-regular-seed");
        let root = root_dir.to_path_buf();
        let _ = std::fs::remove_dir_all(&root);
        let payload = json!({"g3101OutBlock": {
            "price":"105.5", "open":"100", "high":"110", "low":"99", "volume":"1234"
        }});
        let seed = quote_seed_from_g3101(&payload, "2026-09-03").unwrap();
        preserve_regular_daily_seed(
            root.to_string_lossy().as_ref(),
            "82",
            "aapl",
            &seed,
            chrono::DateTime::parse_from_rfc3339("2026-09-03T15:33:00Z")
                .unwrap()
                .timestamp(),
        );
        let restored =
            load_regular_daily_seed(root.to_string_lossy().as_ref(), "82", "AAPL", "2026-09-03")
                .expect("same-date durable seed");
        assert_eq!(restored.candle.trading_date, "2026-09-03");
        assert_eq!(restored.candle.close, 105.5);
        assert_eq!(restored.captured_at, "2026-09-03T15:33:00+00:00");
        assert!(load_regular_daily_seed(
            root.to_string_lossy().as_ref(),
            "82",
            "AAPL",
            "2026-09-04"
        )
        .is_none());
        let ledger =
            std::fs::read_to_string(regular_daily_seed_path(root.to_string_lossy().as_ref()))
                .expect("durable ledger");
        assert!(ledger.contains("captured_at"));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn current_daily_authority_distinguishes_seed_missing_and_not_expected() {
        let regular_now = chrono::DateTime::parse_from_rfc3339("2026-09-03T15:33:00Z")
            .unwrap()
            .timestamp();
        let payload = json!({"g3101OutBlock": {
            "price":"105.5", "open":"100", "high":"110", "low":"99", "volume":"1234"
        }});
        let seed = quote_seed_from_g3101(&payload, "2026-09-03").unwrap();
        let mut seeded = fetch_with(vec![seed.clone()]);
        seeded.prov.quote_seed_ts = Some(seed.ts);
        finalize_current_bar_authority(
            &mut seeded.prov,
            &seeded.fetch.candles,
            "D",
            None,
            regular_now,
        );
        assert_eq!(seeded.prov.current_bar_state, "seeded");
        assert_eq!(seeded.prov.current_bar_source, "quote_seed");
        let body = render("AAPL", "82", "D", None, None, 10, &seeded, false, None);
        assert_eq!(body["candles"][0]["origin"], "quote_seed");

        let weekly_bar = quote_seed_from_g3101(&payload, "2026-08-31").unwrap();
        let mut weekly = fetch_with(vec![weekly_bar]);
        finalize_current_bar_authority(
            &mut weekly.prov,
            &weekly.fetch.candles,
            "W",
            None,
            regular_now,
        );
        assert_eq!(
            weekly.prov.current_bar_state, "present",
            "현재 주의 공식 봉은 행 날짜가 오늘과 달라도 같은 버킷이다",
        );

        let mut missing = fetch_with(vec![]);
        finalize_current_bar_authority(
            &mut missing.prov,
            &missing.fetch.candles,
            "D",
            None,
            regular_now,
        );
        assert_eq!(missing.prov.current_bar_state, "missing_retryable");
        assert!(missing.prov.current_bar_ts.is_none());

        let after_now = chrono::DateTime::parse_from_rfc3339("2026-09-03T21:30:00Z")
            .unwrap()
            .timestamp();
        let mut provisional = fetch_with(vec![seed]);
        provisional.prov.quote_seed_ts = provisional.fetch.candles.first().map(|bar| bar.ts);
        finalize_current_bar_authority(
            &mut provisional.prov,
            &provisional.fetch.candles,
            "D",
            None,
            after_now,
        );
        assert_eq!(provisional.prov.current_bar_state, "seeded");
        assert_eq!(provisional.prov.current_bar_finality, "provisional");

        let premarket_now = chrono::DateTime::parse_from_rfc3339("2026-09-03T10:00:00Z")
            .unwrap()
            .timestamp();
        finalize_current_bar_authority(
            &mut missing.prov,
            &missing.fetch.candles,
            "D",
            None,
            premarket_now,
        );
        assert_eq!(missing.prov.current_bar_state, "not_expected");
        let daytime_now = chrono::DateTime::parse_from_rfc3339("2026-09-03T01:00:00Z")
            .unwrap()
            .timestamp();
        finalize_current_bar_authority(
            &mut missing.prov,
            &missing.fetch.candles,
            "D",
            None,
            daytime_now,
        );
        assert_eq!(missing.prov.current_bar_state, "not_expected");

        let closed_now = chrono::DateTime::parse_from_rfc3339("2026-09-05T15:33:00Z")
            .unwrap()
            .timestamp();
        finalize_current_bar_authority(
            &mut missing.prov,
            &missing.fetch.candles,
            "D",
            None,
            closed_now,
        );
        assert_eq!(missing.prov.current_bar_state, "not_expected");
    }

    /// `include_today` 파싱 — 이 경로는 기본 ON 이다(국장 `/api/candles/:code` 는
    /// 기본 OFF). 스토어를 붙였다고 화면에서 오늘 봉이 사라지면 안 되기 때문이다.
    #[test]
    fn include_today_defaults_on_for_the_chart_route() {
        assert!(parse_include_today(None));
        assert!(parse_include_today(Some("")));
        assert!(parse_include_today(Some("1")));
        for off in ["0", "false", "no", "OFF", " off "] {
            assert!(!parse_include_today(Some(off)), "{off}");
        }
    }

    /// 스토어 봉과 라이브 봉은 **ts 키**로 합쳐지고 라이브가 이긴다 — 두 소스가
    /// 같은 `interval_start` 규약이므로 ts 가 같으면 같은 봉이다.
    #[test]
    fn minute_merge_lets_live_override_the_store_on_the_same_ts() {
        let mut store = bar("20260807", "093000");
        store.close = 1.0;
        store.volume = 100.0;
        let older = bar("20260807", "092900");
        let mut live = bar("20260807", "093000");
        live.close = 2.0;
        live.volume = 200.0;
        let newer = bar("20260807", "093100");
        let merged = merge_minute_by_ts(vec![older, store], vec![live, newer]);
        assert_eq!(merged.len(), 3, "겹치는 분이 두 봉으로 남으면 안 된다");
        assert_eq!(merged[1].close, 2.0, "라이브가 스토어를 덮는다");
        assert_eq!(merged[1].volume, 200.0);
        // ts 오름차순이 유지된다.
        assert!(merged.windows(2).all(|w| w[0].ts < w[1].ts));
    }

    /// 일봉 계열은 **캘린더 버킷 키**로 합친다 — W/M/Y 는 진행 중 버킷이 날마다
    /// 다른 ts 로 오므로 ts 로만 보면 같은 주가 두 봉으로 남는다(국장 실측 근거는
    /// series_fetch::merge_store_and_live_daily 주석).
    #[test]
    fn daily_merge_collapses_the_in_progress_bucket() {
        let daily = |date: &str| OverseasCandle {
            ts: us_session::local_yyyymmdd_hhmmss_to_epoch(date, ""),
            local_date: date.to_string(),
            local_time: String::new(),
            trading_date: us_session::hyphenate_yyyymmdd(date),
            session: None,
            open: 1.0,
            high: 2.0,
            low: 0.5,
            close: 1.5,
            volume: 10.0,
            amount: 0.0,
        };
        // 스토어에 2026-08-03(월) 스탬프의 주봉이, 라이브에 같은 주 08-07(금)
        // 스탬프의 진행 중 주봉이 온다 — ts 는 다르지만 같은 ISO 주다.
        let merged = merge_daily_by_bucket(
            vec![daily("20260727"), daily("20260803")],
            vec![daily("20260807")],
            "W",
        );
        assert_eq!(merged.len(), 2, "같은 주가 두 봉으로 남으면 안 된다");
        assert_eq!(
            merged[1].local_date, "20260807",
            "라이브 봉이 그 주를 대표한다"
        );
        // D 는 버킷 == 날짜라 결국 날짜 upsert 다.
        let d = merge_daily_by_bucket(
            vec![daily("20260806"), daily("20260807")],
            vec![daily("20260807")],
            "D",
        );
        assert_eq!(d.len(), 2);
        // 라이브가 없으면 스토어 그대로(무해한 no-op).
        let none = merge_daily_by_bucket(vec![daily("20260806")], vec![], "D");
        assert_eq!(none.len(), 1);
    }

    // --- 스토어 깊이 회귀 (고정 픽스처) -----------------------------------
    //
    // 아래 픽스처는 실측 스토어 파일의 **모양**을 그대로 재현한다
    // (`data/candle-store/equity/us/{D,W,M,Y}/AAPL.csv`, 2026-08-09 실측):
    //   D 3,922행 first_ts=1294012800(2011-01-03) last_ts=1786060800(2026-08-07)
    //   W   821행 first_ts=1294358400(2011-01-07)
    //   M   188행 first_ts=1296432000(2011-01-31)
    //   Y    16행 first_ts=1325203200(2011-12-30)
    // 행수와 경계 ts 를 실측에 맞췄고 OHLCV 는 자리 채움이다 — 검증 대상이 값이
    // 아니라 **몇 행이 나오는가**이기 때문이다.

    /// 임시 데이터 루트 + 일봉 계열 픽스처 스토어.
    fn daily_store_fixture(tag: &str) -> crate::test_temp::TestTempDir {
        let root = crate::test_temp::TestTempDir::new(&format!("ls-overseas-store-{tag}"));
        for (period, bars) in [
            ("D", fixture_daily_bars()),
            ("W", fixture_weekly_bars()),
            ("M", fixture_monthly_bars()),
            ("Y", fixture_yearly_bars()),
        ] {
            let dir = crate::us_candle_store::us_store_dir(root.as_str()).join(period);
            std::fs::create_dir_all(&dir).unwrap();
            let mut buf = String::new();
            for ts in bars {
                buf.push_str(&format!("{ts},1,2,0.5,1.5,10\n"));
            }
            std::fs::write(dir.join("AAPL.csv"), buf).unwrap();
        }
        root
    }

    /// 일봉 ts = 그 ET 날짜의 UTC 자정.
    fn day_ts(y: i32, m: u32, d: u32) -> i64 {
        chrono::NaiveDate::from_ymd_opt(y, m, d)
            .unwrap()
            .and_hms_opt(0, 0, 0)
            .unwrap()
            .and_utc()
            .timestamp()
    }

    /// 2011-01-03 ~ 2026-08-07 의 평일(주말만 제외). 실측 3,922행에 가까운 규모이며,
    /// 검증에 필요한 성질은 "1,200일 창보다 훨씬 깊다"이다.
    fn fixture_daily_bars() -> Vec<i64> {
        use chrono::Datelike;
        let mut out = Vec::new();
        let mut d = chrono::NaiveDate::from_ymd_opt(2011, 1, 3).unwrap();
        let end = chrono::NaiveDate::from_ymd_opt(2026, 8, 7).unwrap();
        while d <= end {
            if d.weekday().num_days_from_monday() < 5 {
                out.push(d.and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp());
            }
            d = d.succ_opt().unwrap();
        }
        out
    }

    /// 2011-01-07 부터 매주 금요일 + 진행 중 주(2026-08-07).
    fn fixture_weekly_bars() -> Vec<i64> {
        let mut out = Vec::new();
        let mut d = chrono::NaiveDate::from_ymd_opt(2011, 1, 7).unwrap();
        let end = chrono::NaiveDate::from_ymd_opt(2026, 8, 7).unwrap();
        while d <= end {
            out.push(d.and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp());
            d += chrono::Duration::days(7);
        }
        out
    }

    /// 2011-01-31 ~ 2026-07-31 월말 187봉 + 진행 중 월(2026-08-07) = **실측 188행**.
    fn fixture_monthly_bars() -> Vec<i64> {
        let mut out = Vec::new();
        for y in 2011..=2026 {
            for m in 1..=12u32 {
                if y == 2026 && m > 7 {
                    break;
                }
                let first_next = if m == 12 {
                    chrono::NaiveDate::from_ymd_opt(y + 1, 1, 1).unwrap()
                } else {
                    chrono::NaiveDate::from_ymd_opt(y, m + 1, 1).unwrap()
                };
                let last = first_next.pred_opt().unwrap();
                out.push(last.and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp());
            }
        }
        out.push(day_ts(2026, 8, 7));
        out
    }

    /// 2011-12-30 ~ 2025-12-31 연말 15봉 + 진행 중 해(2026-08-07) = **실측 16행**.
    fn fixture_yearly_bars() -> Vec<i64> {
        let mut out = vec![day_ts(2011, 12, 30)];
        for y in 2012..=2025 {
            out.push(day_ts(y, 12, 31));
        }
        out.push(day_ts(2026, 8, 7));
        out
    }

    /// 스토어 히트 경로가 읽는 행수 — [`build_chart`] 의 일봉 스토어 레그와 **같은
    /// canonical reader 계약과 같은 파일을 읽고 동일 창을 적용한다.
    fn store_leg_rows(root: &str, period: &str, edate: &str, days: Option<u32>) -> usize {
        struct TestSink;
        impl crate::historical_reader::BackfillSink for TestSink {
            fn submit(
                &self,
                _request: crate::historical_reader::BackfillRequest,
            ) -> Result<(), String> {
                Ok(())
            }
        }
        let win = daily_windows(period, edate, days);
        let key = crate::historical_reader::HistoricalKey {
            asset: crate::historical_reader::AssetClass::EquityUs,
            market: "us".to_string(),
            symbol: "AAPL".to_string(),
            timeframe: period.to_string(),
            physical_id: None,
            identity_map_revision: None,
        };
        let mut rows =
            match crate::historical_reader::read_required(root, key, None, None, &TestSink) {
                Ok(rows) => rows,
                Err(crate::historical_reader::HistoricalReadError::StoreMiss(_)) => return 0,
                Err(error) => panic!("canonical store read failed: {error}"),
            };
        let ceil = store_floor_ts(edate, false);
        rows.retain(|row| win.store_floor.is_none_or(|floor| row.ts >= floor) && row.ts <= ceil);
        rows.len()
    }

    /// **관측된 결함의 회귀 고정.** 월봉 요청이 188행을 갖고도 41봉만 돌려줬다.
    ///
    /// 범인은 `daily_max_pages` 가 아니었다 — 그 캡은 스토어 **미스** 경로에서만
    /// 불리고, M 은 어차피 1페이지(500개월)라 닿을 수도 없다. 실제 원인은 기본
    /// `days=1200` 이 `store_floor_ts` 를 거쳐 디스크 읽기 하한이 된 것이고,
    /// 1200/30.44 = 39.4 개월이 관측된 41봉과 정확히 일치한다.
    #[test]
    fn monthly_store_hit_returns_every_stored_bar_not_a_1200_day_window() {
        let root_dir = daily_store_fixture("monthly");
        let root = root_dir.as_str();
        let edate = "20260809";

        // 픽스처가 실측 파일과 같은 규모인지 먼저 못박는다.
        assert_eq!(fixture_monthly_bars().len(), 188, "실측 M 188행");

        // 수정 전 동작(창 1,200일)을 재현 — 이것이 관측된 41봉이다.
        assert_eq!(
            store_leg_rows(root, "M", edate, Some(1200)),
            41,
            "1,200일 창은 39.4개월 = 41봉이다(관측된 증상)"
        );
        // 수정 후: 폭을 지정하지 않으면 **가진 것 전부**.
        assert_eq!(
            store_leg_rows(root, "M", edate, None),
            188,
            "스토어가 188행인데 그보다 적게 나가면 백필한 의미가 없다"
        );

    }

    /// 주기별(D/W/M/Y) 전부 — 스토어가 깊으면 깊은 만큼 다 나간다.
    #[test]
    fn every_daily_period_serves_its_full_store_depth() {
        let root_dir = daily_store_fixture("periods");
        let root = root_dir.as_str();
        let edate = "20260809";
        for (period, expected) in [
            ("D", fixture_daily_bars().len()),
            ("W", fixture_weekly_bars().len()),
            ("M", fixture_monthly_bars().len()),
            ("Y", fixture_yearly_bars().len()),
        ] {
            assert_eq!(
                store_leg_rows(root, period, edate, None),
                expected,
                "{period} 스토어 전량이 안 나온다"
            );
            // 명시 창은 종전 그대로 존중한다(호출자가 폭을 정했으면 그게 옳다).
            assert!(
                store_leg_rows(root, period, edate, Some(400)) < expected,
                "{period} 명시 창이 무시됐다"
            );
        }
    }

    /// 스토어가 없으면 읽을 것도 없다 — 종전 LS 경로로 떨어지는 조건이 그대로다.
    #[test]
    fn missing_store_reads_nothing_and_keeps_the_ls_fallback_window() {
        let root_dir = crate::test_temp::TestTempDir::new("ls-overseas-store-none");
        let missing = root_dir.join("missing");
        let root = missing.to_str().unwrap();
        assert_eq!(store_leg_rows(root, "M", "20260809", None), 0);
        assert_eq!(store_leg_rows(root, "D", "20260809", Some(1200)), 0);
        // 폴백 경로의 하한/페이지는 스토어 유무와 무관하게 정해진다.
        let win = daily_windows("D", "20260809", None);
        assert_eq!(
            win.fetch_sdate,
            us_session::shift_yyyymmdd("20260809", -daily_default_back("D"))
        );
        assert_eq!(daily_max_pages("D", win.explicit_days), 2);
    }

    /// 요청 `limit` 이 가진 것보다 크면 **가진 만큼 전부** 나간다.
    #[test]
    fn limit_larger_than_the_series_returns_everything() {
        let bars: Vec<OverseasCandle> = (1..=188)
            .map(|i| {
                let mut c = bar("20260807", "093000");
                c.ts = 1_000_000 + i as i64 * 86_400;
                c
            })
            .collect();
        let result = fetch_with(bars);

        // limit > 보유 → 전량 + "안 잘렸다".
        let body = render("AAPL", "82", "M", None, None, 20_000, &result, false, None);
        assert_eq!(body["count"], json!(188));
        assert_eq!(body["total_count"], json!(188));
        assert_eq!(body["limit_truncated"], json!(false));
        assert_eq!(body["limit"], json!(20_000));

        // limit < 보유 → 최신 우선으로 자르고 **그 사실을 밝힌다**.
        let cut = render("AAPL", "82", "M", None, None, 50, &result, false, None);
        assert_eq!(cut["count"], json!(50));
        assert_eq!(cut["total_count"], json!(188), "전체 개수는 그대로 밝힌다");
        assert_eq!(cut["limit_truncated"], json!(true));
        let first = cut["candles"][0]["ts"].as_i64().unwrap();
        assert_eq!(first, 1_000_000 + 139 * 86_400, "최신 50봉이 남아야 한다");
    }

    /// 일봉 계열 기본 `limit` 은 하한 1985-01-01 까지의 거래일 수보다 크다 —
    /// **기본값이 깊이를 자르지 않는다.** 분봉은 종전 3,000 그대로다.
    #[test]
    fn default_limit_never_caps_a_full_daily_history() {
        assert_eq!(default_limit(Some(1)), 3_000);
        assert_eq!(default_limit(Some(240)), 3_000);
        // 1985-01-01 ~ 2026 = 42년 × 약 252 거래일 ≈ 10,600행.
        assert!(default_limit(None) > 42 * 252);
        // 실측 AAPL D 3,922행이 종전 기본값 3,000 에 잘렸다.
        assert!(default_limit(None) > 3_922);
    }

    /// `store_coverage` 가 최고령 봉·최신 봉·행수를 싣는다(요구 3).
    #[test]
    fn store_coverage_reports_oldest_newest_and_row_count() {
        let mut result = fetch_with(vec![bar("20260807", "093000")]);
        result.prov = Provenance {
            source: "store+live".into(),
            store_rows: 187,
            live_rows: 1,
            store_from: "20110131".into(),
            store_to: "20260807".into(),
            store_read_rows: 188,
            store_period: "M".into(),
            store_used: true,
            store_window_applied: false,
            store_window_from: String::new(),
            include_today: true,
            ..Default::default()
        };
        let body = render("AAPL", "82", "M", None, None, 20_000, &result, false, None);
        let cov = &body["store_coverage"];
        assert_eq!(cov["from"], json!("20110131"), "가장 오래된 봉");
        assert_eq!(cov["to"], json!("20260807"), "가장 최신 봉");
        assert_eq!(cov["rows"], json!(188), "스토어에서 읽어 온 행수");
        assert_eq!(cov["period"], json!("M"), "어느 파일에서 읽었는가");
        assert_eq!(cov["used"], json!(true));
        assert_eq!(cov["window_applied"], json!(false));
        assert_eq!(body["truncated"], json!(false));
        assert_eq!(body["truncated_reason"], json!(""));
    }

    /// 스토어를 **안 쓴** 응답도 적재 깊이는 밝힌다 — 숨기면 얕은 적재가 LS 폴백
    /// 뒤에 가려져 영영 안 보인다.
    #[test]
    fn store_depth_is_reported_even_when_the_response_fell_back_to_ls() {
        let mut result = fetch_with(vec![bar("20260807", "093000")]);
        result.fetch.truncated = true;
        result.prov = Provenance {
            source: "ls_g3204".into(),
            live_rows: 1,
            store_from: "20260601".into(),
            store_to: "20260610".into(),
            store_period: "D".into(),
            store_used: false,
            truncated_reason: daily_read_cap_reason(3),
            include_today: true,
            ..Default::default()
        };
        let body = render("AAPL", "82", "D", None, None, 20_000, &result, false, None);
        let cov = &body["store_coverage"];
        assert_eq!(cov["from"], json!("20260601"));
        assert_eq!(
            cov["used"],
            json!(false),
            "이번엔 안 썼다는 사실까지 밝힌다"
        );
        assert_eq!(cov["rows"], json!(0));
        assert!(
            cov["note"].as_str().unwrap().contains("쓰지 않았다"),
            "안 쓴 커버리지를 이 차트의 출처로 읽게 두면 안 된다: {}",
            cov["note"]
        );
        assert_eq!(body["truncated"], json!(true));
        assert!(
            body["truncated_reason"]
                .as_str()
                .unwrap()
                .contains("읽기 페이지 상한 3p"),
            "왜 잘렸는지를 말해야 화면이 '이게 전부'로 읽지 않는다"
        );

        // 파일 자체가 없으면 커버리지는 null 이다(0 으로 지어내지 않는다).
        let bare = fetch_with(vec![bar("20260807", "093000")]);
        let body = render("AAPL", "82", "D", None, None, 20_000, &bare, false, None);
        assert_eq!(body["store_coverage"], Value::Null);
    }

    /// 스토어 봉을 응답 모양으로 되돌릴 때 세션/거래일이 ts 에서 복원된다 —
    /// 스토어에 세션을 저장하지 않기로 한 결정이 성립하려면 이게 참이어야 한다.
    #[test]
    fn store_rows_restore_their_session_from_the_timestamp_alone() {
        let src = bar("20260806", "213000"); // 야간 주간거래(거래일은 익일)
        let stored =
            crate::candle::Candle::new(src.ts, src.open, src.high, src.low, src.close, src.volume);
        let back = crate::us_candle_store::from_store_candle(&stored, true);
        assert_eq!(back.local_date, "20260806");
        assert_eq!(back.local_time, "213000");
        assert_eq!(back.session, Some(us_session::DAYTIME));
        assert_eq!(back.trading_date, "2026-08-07");
        // 저장하지 않은 거래대금은 0 이고, 응답이 store_coverage.note 로 고지한다.
        assert_eq!(back.amount, 0.0);
    }

    /// 가을 DST 종료 일요일(2026-11-01): 01:xx ET 끝 라벨은 재라벨 뒤에도 `closed`,
    /// 일요일 20:00 EST 개시~월요일 프리마켓 직전은 정확한 EST(UTC-5) epoch 의 `daytime`.
    #[test]
    fn fall_dst_sunday_closed_and_monday_daytime_open_relabel_correctly() {
        use crate::ls_rest::parse_g3203_candles;
        let utc = |d: u32, h: u32, m: u32| {
            chrono::NaiveDate::from_ymd_opt(2026, 11, d)
                .unwrap()
                .and_hms_opt(h, m, 0)
                .unwrap()
                .and_utc()
                .timestamp()
        };
        let build = |labels: &[(&str, &str)], ncnt: u32| {
            let rows: Vec<Value> = labels
                .iter()
                .map(|(d, t)| {
                    json!({"date": d, "loctime": t, "open": 1.0, "high": 1.0,
                           "low": 1.0, "close": 1.0, "exevol": 1, "amount": 0})
                })
                .collect();
            let raw = parse_g3203_candles(&json!({ "g3203OutBlock1": rows }));
            let mut bars = raw.clone();
            relabel_minute_bars_to_interval_start(&mut bars, ncnt);
            (raw, bars)
        };

        // 1) 일요일 01:xx 끝 라벨 → closed, 거래일 2026-11-01(일요일).
        for ncnt in [1u32, 5, 240] {
            let (raw, bars) = build(&[("20261101", "015500"), ("20261101", "020000")], ncnt);
            assert_eq!(bars.len(), 2);
            for (r, b) in raw.iter().zip(&bars) {
                assert_eq!(b.session, Some(us_session::CLOSED), "ncnt={ncnt} {}", r.local_time);
                assert_eq!(b.trading_date, "2026-11-01");
                assert_eq!(r.ts - b.ts, ncnt as i64 * 60);
            }
        }
        // 02:00 끝 라벨은 EST 로 해석된다(01:59 EST 직후) — EDT 로 1시간 어긋나지 않는다.
        let (raw, _) = build(&[("20261101", "020000")], 1);
        assert_eq!(raw[0].ts, utc(1, 7, 0));

        // 2) 월요일 거래일 주간거래 개시·자정 넘김·프리마켓 개시.
        type Case<'a> = (
            u32,
            &'a [(&'a str, &'a str)],
            &'a [(i64, &'a str, &'a str, &'a str)],
        );
        let cases: [Case; 3] = [
            (
                1,
                &[
                    ("20261101", "200100"),
                    ("20261101", "235900"),
                    ("20261102", "000000"),
                    ("20261102", "035900"),
                    ("20261102", "040000"),
                    ("20261102", "040100"),
                ],
                &[
                    (utc(2, 1, 0), "20261101", "200000", "daytime"),
                    (utc(2, 4, 58), "20261101", "235800", "daytime"),
                    (utc(2, 4, 59), "20261101", "235900", "daytime"),
                    (utc(2, 8, 58), "20261102", "035800", "daytime"),
                    (utc(2, 8, 59), "20261102", "035900", "daytime"),
                    (utc(2, 9, 0), "20261102", "040000", "premarket"),
                ],
            ),
            (
                5,
                &[("20261101", "200500"), ("20261102", "000000"), ("20261102", "040000")],
                &[
                    (utc(2, 1, 0), "20261101", "200000", "daytime"),
                    (utc(2, 4, 55), "20261101", "235500", "daytime"),
                    (utc(2, 8, 55), "20261102", "035500", "daytime"),
                ],
            ),
            (
                240,
                &[("20261102", "000000"), ("20261102", "040000")],
                &[
                    (utc(2, 1, 0), "20261101", "200000", "daytime"),
                    (utc(2, 5, 0), "20261102", "000000", "daytime"),
                ],
            ),
        ];
        for (ncnt, labels, expect) in cases {
            let (raw, bars) = build(labels, ncnt);
            assert_eq!(bars.len(), labels.len(), "ncnt={ncnt}");
            assert!(bars.windows(2).all(|w| w[0].ts < w[1].ts), "ncnt={ncnt} 오름차순");
            for (r, b) in raw.iter().zip(&bars) {
                assert_eq!(r.ts - b.ts, ncnt as i64 * 60, "ts_end - ts == ncnt*60");
                assert_eq!(b.trading_date, "2026-11-02", "ncnt={ncnt} {}", b.local_time);
            }
            for (b, (ts, d, t, sess)) in bars.iter().zip(expect.iter()) {
                assert_eq!(b.ts, *ts, "ncnt={ncnt} {d} {t} EST epoch");
                assert_eq!((b.local_date.as_str(), b.local_time.as_str()), (*d, *t));
                assert_eq!(b.session, Some(*sess), "ncnt={ncnt} {d} {t}");
            }
        }
    }
}

/// 봉 라벨 규약과 세션 경계 — **실측 고정 픽스처**로만 검증한다(실 API 의존 0).
///
/// # 픽스처 출처
/// 아래 두 상수는 2026-08-09 에 실제로 받은 `GET /api/markets/overseas/candles/AAPL`
/// (`exchcd=82`, 거래일 2026-08-07) 응답의 봉을 LS `g3203OutBlock1` 원문 스키마
/// (`date`/`loctime`/`open`/`high`/`low`/`close`/`exevol`/`amount`)로 되돌린 것이다.
/// 필드가 1:1 이라 변환에 판단이 들어가지 않았고, 경계 구간만 잘라 냈다.
/// 값은 지어내지 않았다 — 지어낸 유일한 픽스처는 DST 용이고 거기 따로 명시했다.
///
/// # 이 테스트들이 잡는 것
/// [`relabel_minute_bars_to_interval_start`] 호출을 지우면(= 수정 전 코드) 아래
/// 개장/마감/프리마켓/자정/DST 테스트가 전부 실패한다. 반대로 파서
/// (`ls_rest::parse_g3203_candles`)가 몰래 같은 보정을 시작하면
/// `ls_raw_g3203_labels_are_interval_end` 가 실패해 **이중 보정**을 막는다.
#[cfg(test)]
mod label_boundary_tests {
    use super::*;
    use crate::ls_rest::parse_g3203_candles;

    /// 2026-08-07 AAPL 1분봉(실측) — 경계 구간만. 원문 라벨은 **구간 끝**이다.
    const G3203_AAPL_20260807_1M: &str = r#"{"g3203OutBlock1": [
  {"date": "20260806", "loctime": "200100", "open": 312.69, "high": 312.73, "low": 312.48, "close": 312.73, "exevol": 114, "amount": 0},
  {"date": "20260806", "loctime": "200200", "open": 312.43, "high": 312.69, "low": 312.43, "close": 312.68, "exevol": 65, "amount": 0},
  {"date": "20260806", "loctime": "200300", "open": 312.65, "high": 312.68, "low": 312.61, "close": 312.66, "exevol": 71, "amount": 0},
  {"date": "20260806", "loctime": "235700", "open": 312.17, "high": 312.17, "low": 312.17, "close": 312.17, "exevol": 11, "amount": 0},
  {"date": "20260806", "loctime": "235900", "open": 312.17, "high": 312.17, "low": 312.17, "close": 312.17, "exevol": 11, "amount": 0},
  {"date": "20260807", "loctime": "000000", "open": 312.17, "high": 312.24, "low": 312.17, "close": 312.24, "exevol": 12, "amount": 0},
  {"date": "20260807", "loctime": "000100", "open": 312.2, "high": 312.2, "low": 312.2, "close": 312.2, "exevol": 1, "amount": 0},
  {"date": "20260807", "loctime": "000200", "open": 312.22, "high": 312.22, "low": 312.16, "close": 312.16, "exevol": 20, "amount": 0},
  {"date": "20260807", "loctime": "000300", "open": 312.15, "high": 312.15, "low": 312.15, "close": 312.15, "exevol": 2, "amount": 0},
  {"date": "20260807", "loctime": "000400", "open": 312.17, "high": 312.17, "low": 312.15, "close": 312.15, "exevol": 32, "amount": 0},
  {"date": "20260807", "loctime": "000500", "open": 312.15, "high": 312.15, "low": 312.15, "close": 312.15, "exevol": 4, "amount": 0},
  {"date": "20260807", "loctime": "032000", "open": 312.29, "high": 312.29, "low": 312.2, "close": 312.2, "exevol": 203, "amount": 0},
  {"date": "20260807", "loctime": "040100", "open": 312.59, "high": 312.65, "low": 311.9, "close": 311.9, "exevol": 1014, "amount": 0},
  {"date": "20260807", "loctime": "040200", "open": 312.17, "high": 313, "low": 311.82, "close": 312.32, "exevol": 12272, "amount": 0},
  {"date": "20260807", "loctime": "040300", "open": 312.34, "high": 312.41, "low": 312.17, "close": 312.2523, "exevol": 3468, "amount": 0},
  {"date": "20260807", "loctime": "092400", "open": 311.44, "high": 311.47, "low": 311.4, "close": 311.4, "exevol": 410, "amount": 0},
  {"date": "20260807", "loctime": "092500", "open": 311.42, "high": 311.655, "low": 311.39, "close": 311.58, "exevol": 899, "amount": 0},
  {"date": "20260807", "loctime": "092600", "open": 311.49, "high": 312.01, "low": 311.49, "close": 312, "exevol": 294, "amount": 0},
  {"date": "20260807", "loctime": "092700", "open": 312.15, "high": 312.15, "low": 311.45, "close": 311.85, "exevol": 1013, "amount": 0},
  {"date": "20260807", "loctime": "092800", "open": 312.09, "high": 312.09, "low": 311.35, "close": 311.8, "exevol": 2653, "amount": 0},
  {"date": "20260807", "loctime": "092900", "open": 311.94, "high": 311.94, "low": 311.37, "close": 311.65, "exevol": 595, "amount": 0},
  {"date": "20260807", "loctime": "093000", "open": 311.65, "high": 311.72, "low": 311.49, "close": 311.55, "exevol": 944, "amount": 0},
  {"date": "20260807", "loctime": "093100", "open": 311.37, "high": 313.42, "low": 311.135, "close": 312.7, "exevol": 56235, "amount": 0},
  {"date": "20260807", "loctime": "093200", "open": 312.7, "high": 313.81, "low": 312.66, "close": 313.69, "exevol": 31851, "amount": 0},
  {"date": "20260807", "loctime": "093300", "open": 313.61, "high": 313.7, "low": 313.01, "close": 313.35, "exevol": 20147, "amount": 0},
  {"date": "20260807", "loctime": "155500", "open": 313.57, "high": 313.595, "low": 313.22, "close": 313.5, "exevol": 22816, "amount": 0},
  {"date": "20260807", "loctime": "155600", "open": 313.5, "high": 314.18, "low": 313.5, "close": 314.12, "exevol": 54698, "amount": 0},
  {"date": "20260807", "loctime": "155700", "open": 314.11, "high": 314.11, "low": 313.835, "close": 313.89, "exevol": 35945, "amount": 0},
  {"date": "20260807", "loctime": "155800", "open": 313.88, "high": 313.975, "low": 313.79, "close": 313.86, "exevol": 37604, "amount": 0},
  {"date": "20260807", "loctime": "155900", "open": 313.86, "high": 313.86, "low": 313.65, "close": 313.67, "exevol": 49215, "amount": 0},
  {"date": "20260807", "loctime": "160000", "open": 313.67, "high": 313.76, "low": 313.33, "close": 313.37, "exevol": 74588, "amount": 0},
  {"date": "20260807", "loctime": "160100", "open": 313.37, "high": 313.58, "low": 313.22, "close": 313.44, "exevol": 35699, "amount": 0},
  {"date": "20260807", "loctime": "160200", "open": 313.3853, "high": 313.5, "low": 313.3853, "close": 313.3976, "exevol": 540, "amount": 0},
  {"date": "20260807", "loctime": "160300", "open": 313.3666, "high": 313.38, "low": 313.1568, "close": 313.25, "exevol": 405, "amount": 0},
  {"date": "20260807", "loctime": "175900", "open": 313.06, "high": 313.15, "low": 313.06, "close": 313.15, "exevol": 7, "amount": 0},
  {"date": "20260807", "loctime": "180000", "open": 313.15, "high": 313.15, "low": 313.04, "close": 313.04, "exevol": 6, "amount": 0}
]}"#;

    /// 같은 날 같은 종목의 **3분봉**(실측) — 경계 구간만. ncnt>1 격자 검증용이다.
    const G3203_AAPL_20260807_3M: &str = r#"{"g3203OutBlock1": [
  {"date": "20260807", "loctime": "092100", "open": 311.6, "high": 311.6628, "low": 311.4463, "close": 311.45, "exevol": 3027, "amount": 0},
  {"date": "20260807", "loctime": "092400", "open": 311.41, "high": 311.4929, "low": 311.4, "close": 311.4, "exevol": 826, "amount": 0},
  {"date": "20260807", "loctime": "092700", "open": 311.42, "high": 312.15, "low": 311.39, "close": 311.85, "exevol": 2206, "amount": 0},
  {"date": "20260807", "loctime": "093000", "open": 312.09, "high": 312.09, "low": 311.35, "close": 311.55, "exevol": 4192, "amount": 0},
  {"date": "20260807", "loctime": "093300", "open": 311.37, "high": 313.81, "low": 311.135, "close": 313.35, "exevol": 108233, "amount": 0},
  {"date": "20260807", "loctime": "093600", "open": 313.35, "high": 313.58, "low": 312.84, "close": 313.22, "exevol": 42216, "amount": 0},
  {"date": "20260807", "loctime": "093900", "open": 313.22, "high": 313.35, "low": 312.31, "close": 312.52, "exevol": 29227, "amount": 0},
  {"date": "20260807", "loctime": "094200", "open": 312.5, "high": 312.5, "low": 311.175, "close": 311.21, "exevol": 32085, "amount": 0},
  {"date": "20260807", "loctime": "155100", "open": 313.175, "high": 313.195, "low": 312.95, "close": 313.045, "exevol": 53877, "amount": 0},
  {"date": "20260807", "loctime": "155400", "open": 313.045, "high": 313.57, "low": 312.93, "close": 313.57, "exevol": 71375, "amount": 0},
  {"date": "20260807", "loctime": "155700", "open": 313.57, "high": 314.18, "low": 313.22, "close": 313.89, "exevol": 113459, "amount": 0},
  {"date": "20260807", "loctime": "160000", "open": 313.88, "high": 313.975, "low": 313.33, "close": 313.37, "exevol": 161407, "amount": 0},
  {"date": "20260807", "loctime": "160300", "open": 313.37, "high": 313.58, "low": 313.1568, "close": 313.25, "exevol": 36644, "amount": 0},
  {"date": "20260807", "loctime": "160600", "open": 313.2633, "high": 313.33, "low": 313.06, "close": 313.09, "exevol": 1700, "amount": 0},
  {"date": "20260807", "loctime": "160900", "open": 313.06, "high": 313.25, "low": 312.96, "close": 313.21, "exevol": 5083, "amount": 0}
]}"#;

    /// **합성 픽스처**(실측 아님). 2026 년 DST 전환일 전후의 라벨만 필요해서 만든
    /// 것이고, OHLCV 는 자리 채움 값이다 — 이 봉들이 실제로 존재한다고 주장하지
    /// 않는다. 검증 대상은 순전히 시계 산술이다:
    /// - 2026-03-06(금, EST) / 2026-03-09(월, EDT): 같은 벽시계가 다른 epoch 로 간다
    /// - 2026-03-08 03:00(봄 갭 직후): 그 1분 전은 02:59 가 아니라 **01:59 EST** 다
    /// - 2026-11-01 02:00(가을 중복 직후): 그 1분 전은 01:59 **EST**(두 번째 통과)다
    const G3203_DST_EDGES_1M: &str = r#"{"g3203OutBlock1": [
  {"date": "20260306", "loctime": "093100", "open": 1, "high": 1, "low": 1, "close": 1, "exevol": 1, "amount": 0},
  {"date": "20260308", "loctime": "030000", "open": 1, "high": 1, "low": 1, "close": 1, "exevol": 1, "amount": 0},
  {"date": "20260309", "loctime": "093100", "open": 1, "high": 1, "low": 1, "close": 1, "exevol": 1, "amount": 0},
  {"date": "20261101", "loctime": "020000", "open": 1, "high": 1, "low": 1, "close": 1, "exevol": 1, "amount": 0}
]}"#;

    /// 픽스처 → LS 원문 라벨 그대로의 봉(= 수정 전 상태).
    fn raw_bars(fixture: &str) -> Vec<OverseasCandle> {
        let payload: Value = serde_json::from_str(fixture).expect("픽스처 JSON");
        let bars = parse_g3203_candles(&payload);
        assert!(!bars.is_empty(), "픽스처가 비었다");
        bars
    }

    /// 픽스처 → 이 모듈 규약(구간 시작 라벨)으로 되돌린 봉.
    fn relabeled(fixture: &str, ncnt: u32) -> Vec<OverseasCandle> {
        let mut bars = raw_bars(fixture);
        relabel_minute_bars_to_interval_start(&mut bars, ncnt);
        bars
    }

    fn find(bars: &[OverseasCandle], date: &str, time: &str) -> OverseasCandle {
        bars.iter()
            .find(|c| c.local_date == date && c.local_time == time)
            .unwrap_or_else(|| panic!("{date} {time} 봉이 없다"))
            .clone()
    }

    fn first_of(bars: &[OverseasCandle], code: &str) -> OverseasCandle {
        bars.iter()
            .find(|c| c.session == Some(code))
            .unwrap_or_else(|| panic!("{code} 봉이 없다"))
            .clone()
    }

    fn last_of(bars: &[OverseasCandle], code: &str) -> OverseasCandle {
        bars.iter()
            .filter(|c| c.session == Some(code))
            .next_back()
            .unwrap_or_else(|| panic!("{code} 봉이 없다"))
            .clone()
    }

    /// **가드**: LS 파서는 원문(끝 라벨)을 무보정으로 옮긴다.
    ///
    /// 이 테스트가 실패한다면 `ls_rest::parse_g3203_candles` 가 몰래 같은 보정을
    /// 시작했다는 뜻이고, 그러면 이 모듈의 relabel 과 겹쳐 **두 주기만큼** 밀린다.
    /// 동시에 이 테스트는 "수정 전 코드가 무엇을 하고 있었는가"의 기록이기도 하다 —
    /// 개장 물량(56,235)이 09:31 봉에, 종가 크로스(74,588)가 16:00 봉에 있고
    /// 그 라벨을 그대로 창에 넣으면 각각 프리마켓 마지막·애프터 첫 봉이 된다.
    #[test]
    fn ls_raw_g3203_labels_are_interval_end() {
        let raw = raw_bars(G3203_AAPL_20260807_1M);
        let open_bar = find(&raw, "20260807", "093100");
        assert_eq!(open_bar.volume, 56235.0, "개장 물량은 09:31 라벨에 있다");
        assert_eq!(open_bar.session, Some(us_session::REGULAR));
        // 수정 전에는 이 봉(09:29~09:30 내용, 944주)이 정규장 첫 봉이었다.
        let mislabeled = find(&raw, "20260807", "093000");
        assert_eq!(mislabeled.volume, 944.0);
        assert_eq!(mislabeled.session, Some(us_session::REGULAR));
        // 그리고 종가 크로스가 애프터로 넘어가 있었다.
        let cross = find(&raw, "20260807", "160000");
        assert_eq!(cross.volume, 74588.0);
        assert_eq!(cross.session, Some(us_session::AFTER));
    }

    /// 요구 1-a — **정규장 개장 물량이 정규장 첫 봉에 들어간다.**
    /// 1분봉 56,235주와 3분봉 108,233주가 각각 그 세션의 첫 봉이어야 한다.
    #[test]
    fn opening_auction_volume_lands_in_the_first_regular_bar() {
        let bars = relabeled(G3203_AAPL_20260807_1M, 1);
        let first = first_of(&bars, us_session::REGULAR);
        assert_eq!(first.local_time, "093000");
        assert_eq!(
            first.volume, 56235.0,
            "개장 물량이 정규장 첫 봉에 있어야 한다"
        );
        assert_eq!(first.open, 311.37);
        // 09:29~09:30 내용(944주)은 프리마켓 마지막 봉이다.
        let last_pre = last_of(&bars, us_session::PREMARKET);
        assert_eq!(last_pre.local_time, "092900");
        assert_eq!(last_pre.volume, 944.0);

        let bars3 = relabeled(G3203_AAPL_20260807_3M, 3);
        let first3 = first_of(&bars3, us_session::REGULAR);
        assert_eq!(first3.local_time, "093000");
        assert_eq!(first3.volume, 108233.0);
        // 3분 격자는 정규장 경계(570분)를 나눈다 — 걸치는 봉이 없다.
        assert!(us_session::session_grid_exact(3));
    }

    /// 요구 1-b — **마감 물량이 정규장 마지막 봉에 들어간다.**
    /// 종가 크로스(1분 74,588 / 3분 161,407)가 애프터 첫 봉이 아니라 정규장
    /// 마지막 봉이어야 한다. 이걸 놓치면 정규장 종가가 313.37 이 아니라 313.67 이 된다.
    #[test]
    fn closing_cross_volume_lands_in_the_last_regular_bar() {
        let bars = relabeled(G3203_AAPL_20260807_1M, 1);
        let last = last_of(&bars, us_session::REGULAR);
        assert_eq!(last.local_time, "155900");
        assert_eq!(
            last.volume, 74588.0,
            "종가 크로스가 정규장 마지막 봉에 있어야 한다"
        );
        assert_eq!(last.close, 313.37, "정규장 종가");
        let first_after = first_of(&bars, us_session::AFTER);
        assert_eq!(first_after.local_time, "160000");
        assert_eq!(first_after.volume, 35699.0);

        let bars3 = relabeled(G3203_AAPL_20260807_3M, 3);
        let last3 = last_of(&bars3, us_session::REGULAR);
        assert_eq!(last3.local_time, "155700");
        assert_eq!(last3.volume, 161407.0);
        assert_eq!(last3.close, 313.37);
        assert_eq!(first_of(&bars3, us_session::AFTER).local_time, "160000");
    }

    /// 요구 1-c — **프리마켓 첫 봉 경계.** 첫 프리마켓 봉의 시작이 정확히 창의
    /// 시작(ET 04:00:00)이어야 한다. 이 경계는 실측상 04:00 정각 봉이 없어 세션
    /// **코드**는 어차피 안 바뀌지만, 라벨이 04:01 이면 그 봉이 덮는 구간을 한 분
    /// 잘못 말하는 것이다(그게 곧 x축 오차다).
    #[test]
    fn premarket_first_bar_starts_exactly_at_the_window_edge() {
        let bars = relabeled(G3203_AAPL_20260807_1M, 1);
        let first = first_of(&bars, us_session::PREMARKET);
        assert_eq!(first.local_time, "040000");
        assert_eq!(first.volume, 1014.0);
        assert_eq!(
            first.ts,
            us_session::local_yyyymmdd_hhmmss_to_epoch("20260807", "040000")
        );
        // 그 직전 봉은 아직 오버나이트(주간거래)다 — 프리마켓으로 끌려오지 않는다.
        let prev = bars
            .iter()
            .rev()
            .find(|c| c.ts < first.ts)
            .expect("직전 봉");
        assert_eq!(prev.session, Some(us_session::DAYTIME));
        assert_eq!(prev.local_time, "031900");
        // 수정 전에는 이 봉이 04:01 로 라벨돼 있었다.
        assert_eq!(
            find(&raw_bars(G3203_AAPL_20260807_1M), "20260807", "040100").volume,
            1014.0
        );
    }

    /// 요구 1-d — **자정을 걸치는 주간거래가 한 조각으로 이어진다.**
    /// 시간표상 `daytime` 은 `[20:00,24:00)` + `[00:00,04:00)` 두 줄이지만, 같은
    /// 거래일에 묶여야 오버나이트 곡선이 자정에서 끊기지 않는다(CLAUDE.md 13).
    #[test]
    fn overnight_daytime_stays_one_run_across_midnight() {
        let bars = relabeled(G3203_AAPL_20260807_1M, 1);
        let overnight: Vec<&OverseasCandle> = bars
            .iter()
            .filter(|c| c.trading_date == "2026-08-07" && c.session == Some(us_session::DAYTIME))
            .collect();
        // 20:00 부터 03:19 까지 한 덩어리 — 날짜는 두 개(08-06/08-07)지만 거래일은 하나다.
        assert_eq!(overnight.first().unwrap().local_time, "200000");
        assert_eq!(overnight.first().unwrap().local_date, "20260806");
        assert_eq!(overnight.last().unwrap().local_time, "031900");
        assert_eq!(overnight.last().unwrap().local_date, "20260807");
        assert!(overnight.iter().all(|c| c.trading_date == "2026-08-07"));
        assert!(overnight.windows(2).all(|w| w[0].ts < w[1].ts), "시간순");

        // 자정을 넘는 봉: 원문 라벨 `20260807 000000` 은 실제로 08-06 23:59~00:00
        // 구간이다. 문자열로 1분을 빼면 나올 수 없는 값이라 epoch 로 되돌린다.
        let crossing = find(&bars, "20260806", "235900");
        assert_eq!(crossing.volume, 12.0);
        assert_eq!(crossing.trading_date, "2026-08-07");
        assert_eq!(crossing.session, Some(us_session::DAYTIME));
        assert_eq!(
            crossing.ts + 60,
            us_session::local_yyyymmdd_hhmmss_to_epoch("20260807", "000000")
        );
        // 20:00 봉의 거래일은 익일(금)이다 — 목요일 밤이 금요일 거래일에 속한다.
        assert_eq!(find(&bars, "20260806", "200000").trading_date, "2026-08-07");
    }

    /// 요구 1-e — **DST 전환일 경계.** 라벨을 문자열로 빼면 존재하지 않는 벽시계를
    /// 만들거나 고정 오프셋을 굳히게 된다(CLAUDE.md 12 "KST 고정 오프셋 금지"의
    /// ET 판). epoch 로 되돌리므로 결과는 항상 실재하는 순간이다.
    #[test]
    fn dst_transition_edges_relabel_to_real_wall_clocks() {
        let bars = relabeled(G3203_DST_EDGES_1M, 1);
        let utc = |y, m, d, hh, mi| {
            chrono::NaiveDate::from_ymd_opt(y, m, d)
                .and_then(|nd| nd.and_hms_opt(hh, mi, 0))
                .unwrap()
                .and_utc()
                .timestamp()
        };

        // 봄 갭: 2026-03-08 03:00 EDT 의 1분 전은 02:59 가 **아니라** 01:59 EST 다.
        let gap = &bars[1];
        assert_eq!(
            (gap.local_date.as_str(), gap.local_time.as_str()),
            ("20260308", "015900")
        );
        assert_eq!(gap.ts, utc(2026, 3, 8, 6, 59));

        // 가을 중복: 2026-11-01 02:00 EST 의 1분 전은 01:59 EST(두 번째 통과)다.
        let fall = &bars[3];
        assert_eq!(
            (fall.local_date.as_str(), fall.local_time.as_str()),
            ("20261101", "015900")
        );
        assert_eq!(fall.ts, utc(2026, 11, 1, 6, 59));

        // 같은 벽시계(09:30)가 EST 주와 EDT 주에서 다른 UTC 로 간다.
        let est = &bars[0]; // 2026-03-06 금 (EST, UTC-5)
        let edt = &bars[2]; // 2026-03-09 월 (EDT, UTC-4)
        assert_eq!(est.local_time, "093000");
        assert_eq!(edt.local_time, "093000");
        assert_eq!(est.ts, utc(2026, 3, 6, 14, 30));
        assert_eq!(edt.ts, utc(2026, 3, 9, 13, 30));
        assert_eq!(est.session, Some(us_session::REGULAR));
        assert_eq!(edt.session, Some(us_session::REGULAR));
        // 전환 주말(일요일 새벽)은 거래일이 주말이라 닫혀 있다 — 라벨만 검증했다.
        assert_eq!(gap.session, Some(us_session::CLOSED));
    }

    /// 구조 불변식 — 싸니까 항상 켜 둔다. 판정기가 두 벌이 되면 여기서 잡힌다.
    #[test]
    fn relabeled_bars_hold_the_structural_invariants() {
        for (fixture, ncnt) in [(G3203_AAPL_20260807_1M, 1u32), (G3203_AAPL_20260807_3M, 3)] {
            let bars = relabeled(fixture, ncnt);
            for c in &bars {
                // 세션 라벨은 **시작 순간**의 판정과 일치해야 한다(판정기 이중화 방지).
                assert_eq!(c.session, Some(us_session::at(c.ts).code), "{c:?}");
                assert_eq!(c.trading_date, us_session::at(c.ts).trading_date, "{c:?}");
                // local_date/local_time 이 ts 와 같은 순간을 가리킨다.
                assert_eq!(
                    us_session::local_yyyymmdd_hhmmss_to_epoch(&c.local_date, &c.local_time),
                    c.ts,
                    "{c:?}"
                );
            }
            assert!(
                bars.windows(2).all(|w| w[0].ts < w[1].ts),
                "오름차순·중복 0"
            );
            // 정규장 봉은 전부 [09:30,16:00) 안에서 시작한다.
            for c in bars
                .iter()
                .filter(|c| c.session == Some(us_session::REGULAR))
            {
                assert!(
                    ("093000".."160000").contains(&c.local_time.as_str()),
                    "{c:?}"
                );
            }
            for c in bars.iter().filter(|c| c.session == Some(us_session::AFTER)) {
                assert!(
                    ("160000".."200000").contains(&c.local_time.as_str()),
                    "{c:?}"
                );
            }
        }
    }

    /// 응답까지 통과했을 때도 같은 답이 나오는가 — 분봉 `session=regular` 요청은
    /// D14-c 로 `all`(프리·정규·애프터 시간순)로 정규화되고, 그 안에 개장·마감
    /// 물량이 그대로 있어야 한다(요구 1 의 화면 쪽 확인).
    #[test]
    fn rendered_regular_tab_contains_both_auctions() {
        let mut fetch = OverseasChartFetch {
            tr: "g3203".into(),
            candles: relabeled(G3203_AAPL_20260807_1M, 1),
            market_open_local: "200000".into(),
            market_close_local: "180000".into(),
            ..Default::default()
        };
        fetch.candles.sort_by_key(|c| c.ts);
        let data = Arc::new(super::ChartResult {
            fetch,
            prov: super::Provenance {
                source: "ls_g3203".into(),
                include_today: true,
                ..Default::default()
            },
        });
        let session = normalize_chart_session(Some(1), Some(us_session::REGULAR));
        let out = render("AAPL", "82", "1m", Some(1), session, 3000, &data, false, None);
        assert_eq!(out["session"], "all");
        let rows = out["candles"].as_array().unwrap();
        // 주간거래(20:00~04:00) 봉은 시간순에서 빠지고 04:00 프리마켓부터 시작한다.
        assert_eq!(rows.first().unwrap()["local_time"], "040000");
        // LS 애프터 공급은 e_time(18:00 라벨)에서 끊긴다 — 마지막은 17:59 시작 봉.
        assert_eq!(rows.last().unwrap()["local_time"], "175900");
        assert!(rows.iter().all(|c| c["session"] != "daytime"));
        let row = |time: &str| {
            rows.iter()
                .find(|c| c["local_time"] == time)
                .unwrap_or_else(|| panic!("{time} 봉이 없다"))
        };
        assert_eq!(row("093000")["volume"], 56235.0);
        assert_eq!(row("155900")["volume"], 74588.0);
        assert_eq!(row("155900")["close"], 313.37);
        // 구간 끝(= LS 원문 라벨)도 함께 나가 대조가 가능하다.
        assert_eq!(row("155900")["local_time_end"], "160000");
        assert_eq!(out["bar_labeling"], "interval_start");
        assert_eq!(out["session_exact"], true);
    }

    #[test]
    fn n15_f_daytime_and_premarket_do_not_admit_official_daily_live_leg() {
        // 02:00 ET daytime and 08:00 ET premarket on a weekday.
        for instant in ["2026-09-21T06:00:00Z", "2026-09-21T12:00:00Z"] {
            let ts = chrono::DateTime::parse_from_rfc3339(instant)
                .unwrap()
                .timestamp();
            assert!(!official_daily_live_leg_allowed("D", ts));
        }
    }
}
