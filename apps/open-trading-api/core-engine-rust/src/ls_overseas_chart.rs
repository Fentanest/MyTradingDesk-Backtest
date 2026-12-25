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
pub(crate) use crate::us_minute_core::{
    is_us_chronological_minute_bar, relabel_minute_bars_to_interval_start,
};

mod params;
mod native;
mod seed;
mod render;

pub(crate) use self::params::*;
pub(crate) use self::native::*;
pub(crate) use self::seed::*;
pub(crate) use self::render::*;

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
pub(crate) struct ChartResult {
    fetch: OverseasChartFetch,
    prov: Provenance,
}

/// "이 응답을 무엇으로 그렸는가". 값을 지어내지 않고 그대로 노출한다.
#[derive(Clone, Default)]
pub(crate) struct Provenance {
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


#[cfg(test)]
#[path = "ls_overseas_chart/tests/chart.rs"]
mod tests;
#[cfg(test)]
#[path = "ls_overseas_chart/tests/label_boundary.rs"]
mod label_boundary_tests;
