//! UC-3 — 미장 차트 열람 시 API 최신 구간과 캔들스토어의 대조 + 긴급 재수집 intent.
//!
//! 승인: `uc-us-chart-overhaul-plan-20260927.md` v3 UC-3 행, G2(대조는 최초 조회 응답
//! 재사용·재수집은 기존 background ingestion lane), G4(저장본 전용 행은 원본·읽기 유지 +
//! journal `store_only_unresolved`). 이 모듈은 **응답을 막지 않는다** — 차트 라우트는
//! 관측([`Observation`])을 넘기고 곧바로 응답하며, 비교·journal·재수집은 별도 task 다.
//!
//! ## 비교 규약(정규화 다섯 축)
//! - **주기**: 요청 주기가 저장 파일 주기와 같을 때만 비교한다(`3m` 을 `1m` 에서 집계해
//!   읽는 경우는 비교하지 않는다 — 집계 봉과 공급자 네이티브 봉의 차이는 저장 결함이 아니다).
//! - **시간 라벨**: 분봉은 구간 시작 epoch(페치 경계에서 이미 맞춘 값), 일봉 계열은
//!   `normalize_daily_ts` 뒤 달력 버킷(D=일, W=ISO 주, M=월, Y=해). 과도기 KST 자정 스탬프나
//!   부분 버킷 라벨이 섞여도 같은 봉으로 맞춘다.
//! - **가격 조정 기준**: g3203 은 `provider_intraday`, g3204 는 `adjusted`(provenance 가
//!   행에 새기는 값과 같다). 저장 행의 기준이 다르면 값 비교를 하지 않고 `price_basis`
//!   차이로 분류한다. 6열 legacy 행(`unknown`)은 기준 미확인 표식과 함께 값으로 비교한다.
//! - **원천**: 저장 행의 `ls`/`kis`/`legacy_unattributed` 를 기록한다. 원천이 달라도 기준이
//!   같으면 값으로 비교한다(원천 차이만으로 결함 판정 금지).
//! - **확정 여부**: 최신 확정 거래일(ET 20:00 정산, 달력 휴장 반영)보다 뒤인 봉 — 현재봉 —
//!   은 비교·교정 입력에서 뺀다. 표시 추정 봉(UC-5)·quote seed·UC-2 오늘 칸은 호출부가
//!   애초에 넘기지 않는다. 연속조회가 끝을 알리지 않은 분봉 응답의 가장 이른 거래일과
//!   W/M/Y 의 가장 이른 버킷은 부분일 수 있어 비교 창에서 뺀다.
//!
//! ## 다섯 분류
//! `price_mismatch`(값·기준 차이) / `api_only` / `store_only` / `read_failed`(저장본을 이
//! 창에서 읽지 못함: 읽기 오류·변환 0행·범위 부족) / `no_overlap`(API 확정 창이 없거나
//! 저장본이 그 창보다 앞에서 끝남). 저장본 부족·변환 실패로 라우트가 API 대조 전에
//! 반환하는 경로도 같은 분류기에 `read_failed` 로 도달한다 — 그 경로에서 비교만을 위한
//! 추가 호출은 하지 않는다(G2).
//!
//! ## 재수집 intent
//! 창은 **거래일**(달력) 기준: 끝 = 최신 확정 거래일, 시작 = 가장 이른 차이 거래일
//! (상한 x 거래일). 저장본이 뒤처진 경우(`read_failed`/`no_overlap`)는 저장 끝 다음
//! 거래일부터여야 구멍이 생기지 않으므로, 그 시작이 상한 밖이면 부분 적재로 구멍을
//! 만들지 않고 `deferred_beyond_cap`(기존 갱신기·E1 백필 소유)으로 남긴다. 저장 파일이
//! 아예 없으면 `deferred_no_store`. 재수집은 `OverseasWalkGuard` 를 달아
//! `background-repair/backfill` lane 으로 나가며(UC 검증 예산 밖), 같은 (종목·주기)
//! intent 는 진행 중이면 창을 합치거나 억제하고, 끝난 뒤에는 재시도 대기(cooldown)로
//! 폭주를 막는다. 결과는 `merge_write`(원장·proof·WAL) 로만 쓰고, 쓰고 나면 차트 캐시를
//! 비운 뒤 proven reader 로 다시 읽어 수리 좌표의 일치를 journal 에 남긴다.
//! W/M/Y work keeps one active history item per symbol/period. New observations
//! merge obligations under the queue lock; the driver uses ordinary transport
//! on every weekday. Actual unresolved attempts retain their existing bounded
//! retry/isolation accounting; user-stopped automatic work waits without sending.
//! (UC-4 주기 점검의 API 간 차이도 같은 journal 에 `event:"periodic_correction"` 으로
//! 남는다 — `us_chart_periodic`.)
//!
//! ## 기각
//! - 저장본 전용 행 삭제/새 격리 계약: API 부재만으로 잘못된 행을 확정할 수 없다(G4).
//!   기존 quarantine 은 신규 쓰기 배치용이라 canonical 행을 reader 에서 빼지 못한다.
//! - 비교를 응답 경로에서 동기로 수행: 파일 창 읽기·재수집이 사용자 대기에 들어간다.
//! - 실패 경로에서 비교만을 위한 g3204/g3203 추가 호출: G2 위반.
//! - E1 `consumer_store_miss` 재사용: 이미 행이 있는 범위는 coverage 로 완료 판정돼
//!   값 교정이 일어나지 않고, 발송 시점도 장 마감 뒤로 미뤄진다.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, Mutex};

use chrono::NaiveDate;
use serde::Serialize;
use serde_json::{json, Value};

use crate::ls_rest::{OverseasCandle, OverseasChartFetch, OverseasWalkGuard};
use crate::state::EngineState;
use crate::us_session;

pub(crate) const JOURNAL_CONTRACT: &str = "uc3_reconcile_journal_v1";
const JOURNAL_FILE: &str = "_us_reconcile_journal.jsonl";
const JOURNAL_ROTATE_BYTES: u64 = 16 * 1024 * 1024;
const JOURNAL_FINDINGS_CAP: usize = 50;
const JOURNAL_KEYS_CAP: usize = 200;
const MEMO_MAX: usize = 4096;
const RECOLLECT_WALK: std::time::Duration = std::time::Duration::from_secs(600);
const RECOLLECT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(780);

/// 분봉 재수집 창 상한(거래일). 1m 1거래일 ≈ 3페이지라 5거래일 ≈ 17페이지.
fn minute_cap_days() -> u32 {
    env_u32("US_CHART_RECONCILE_MINUTE_TRADING_DAYS", 5).clamp(1, 20)
}
/// 일봉 계열 재수집 창 상한(거래일). 1페이지(500행) 안이라 호출 수는 창과 무관하다.
fn daily_cap_days() -> u32 {
    env_u32("US_CHART_RECONCILE_DAILY_TRADING_DAYS", 60).clamp(1, 400)
}
/// 한 intent 가 끝난 뒤(성공·실패 모두) 같은 (종목·주기)를 다시 받기까지의 대기.
fn cooldown_secs() -> i64 {
    i64::from(env_u32("US_CHART_RECONCILE_RETRY_SECONDS", 600))
}
fn env_u32(name: &str, default: u32) -> u32 {
    std::env::var(name)
        .ok()
        .and_then(|value| value.trim().parse().ok())
        .unwrap_or(default)
}

// --- 입력 -------------------------------------------------------------------

/// 차트 라우트가 **이미 받은** 공급자 응답(추가 호출 없음). quote seed·UC-2 표시 봉은
/// 포함하지 않는다.
#[derive(Clone, Debug, Default)]
pub(crate) struct ApiRows {
    pub tr: String,
    pub candles: Vec<OverseasCandle>,
    pub end_signal: bool,
    pub truncated: bool,
    pub parse_errors: usize,
    pub request_generation: u64,
    pub first_page_requested_at: Option<i64>,
    pub completed_at: Option<i64>,
}

impl ApiRows {
    pub(crate) fn from_fetch(fetch: &OverseasChartFetch) -> Self {
        Self {
            tr: fetch.tr.clone(),
            candles: fetch.candles.clone(),
            end_signal: fetch.end_signal.is_some(),
            truncated: fetch.truncated,
            parse_errors: fetch.parse_errors,
            request_generation: fetch.request_generation,
            first_page_requested_at: fetch.first_page_requested_at,
            completed_at: fetch.completed_at,
        }
    }
}

/// 한 차트 조회가 남기는 대조 입력.
#[derive(Clone, Debug)]
pub(crate) struct Observation {
    pub symbol: String,
    pub exchcd: String,
    /// 요청 주기(`1m`, `3m`, `D` …).
    pub timeframe: String,
    pub api: Option<ApiRows>,
    /// 라우트가 API 대조 전에 반환한 저장본 사유(부족·변환 실패·읽기 오류).
    pub store_error: Option<String>,
    pub now: i64,
}

// --- 정규화 봉 ----------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Serialize)]
pub(crate) struct Bar {
    /// 정규화 키: 분봉 = 구간 시작 epoch, 일봉 계열 = 버킷 YYYYMMDD 부호화.
    pub key: i64,
    pub ts: i64,
    /// 거래일(분봉) 또는 봉 날짜(일봉 계열) YYYYMMDD.
    pub trading_date: String,
    pub open: f64,
    pub high: f64,
    pub low: f64,
    pub close: f64,
    pub volume: f64,
    pub source: String,
    pub price_basis: String,
}

fn is_minute(period: &str) -> bool {
    crate::candle_store::minute_ncnt(period).is_some()
}

/// provenance 가 공급자 행에 새기는 기준과 같은 값(`candle_provenance::attribute_with`).
pub(crate) fn api_basis(period: &str) -> &'static str {
    if is_minute(period) {
        "provider_intraday"
    } else {
        "adjusted"
    }
}

fn daily_key(ts: i64, period: &str) -> Option<i64> {
    let normalized = crate::candle_store::normalize_daily_ts(ts);
    let (y, m, d) = crate::series_fetch::calendar_bucket_key(
        normalized,
        &crate::series_fetch::normalize_signal_timeframe(period),
    )?;
    Some(i64::from(y) * 10_000 + i64::from(m) * 100 + i64::from(d))
}

fn daily_date(ts: i64) -> String {
    chrono::DateTime::from_timestamp(crate::candle_store::normalize_daily_ts(ts), 0)
        .map(|dt| dt.format("%Y%m%d").to_string())
        .unwrap_or_default()
}

fn minute_trading_date(ts: i64) -> String {
    us_session::at(ts).trading_date.replace('-', "")
}

fn api_bar(candle: &OverseasCandle, period: &str) -> Option<Bar> {
    let (key, trading_date) = if is_minute(period) {
        let date = if candle.trading_date.is_empty() {
            candle.local_date.clone()
        } else {
            candle.trading_date.replace('-', "")
        };
        (candle.ts, date)
    } else {
        (daily_key(candle.ts, period)?, daily_date(candle.ts))
    };
    Some(Bar {
        key,
        ts: candle.ts,
        trading_date,
        open: candle.open,
        high: candle.high,
        low: candle.low,
        close: candle.close,
        volume: candle.volume,
        source: "ls".into(),
        price_basis: api_basis(period).into(),
    })
}

/// Daily/period labels are UTC dates; minute rows use the ET date, matching the
/// shared row-attribution rule.
fn reconcile_row_date(period: &str, ts: i64) -> Option<NaiveDate> {
    let time = chrono::DateTime::from_timestamp(ts, 0)?;
    Some(if is_minute(period) {
        use chrono::TimeZone;
        chrono_tz::America::New_York
            .timestamp_opt(ts, 0)
            .single()?
            .date_naive()
    } else {
        time.date_naive()
    })
}

fn store_bar(row: &crate::candle_csv::Row, period: &str) -> Option<Bar> {
    let c = row.candle;
    let (key, ts, trading_date) = if is_minute(period) {
        (c.ts, c.ts, minute_trading_date(c.ts))
    } else {
        let ts = crate::candle_store::normalize_daily_ts(c.ts);
        (daily_key(ts, period)?, ts, daily_date(ts))
    };
    Some(Bar {
        key,
        ts,
        trading_date,
        open: c.open,
        high: c.high,
        low: c.low,
        close: c.close,
        volume: c.volume,
        source: row.source.clone(),
        price_basis: row.price_basis.clone(),
    })
}

// --- 거래일 달력 ---------------------------------------------------------------

fn parse_date(raw: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(&raw.replace('-', ""), "%Y%m%d").ok()
}
fn fmt_date(date: NaiveDate) -> String {
    date.format("%Y%m%d").to_string()
}

/// 달력(주말 + 원장 휴장)으로 본 거래일 도우미.
#[derive(Clone, Debug, Default)]
pub(crate) struct TradingCalendar {
    closed: HashSet<NaiveDate>,
}

impl TradingCalendar {
    pub(crate) fn load(data_root: &str) -> Self {
        Self {
            closed: crate::ls_overseas_chart::known_us_closed_dates(data_root),
        }
    }
    #[cfg(test)]
    pub(crate) fn with_closed(closed: impl IntoIterator<Item = NaiveDate>) -> Self {
        Self {
            closed: closed.into_iter().collect(),
        }
    }
    fn is_trading(&self, date: NaiveDate) -> bool {
        crate::ls_overseas_chart::is_us_trading_date(date, &self.closed)
    }
    /// ET 20:00 정산 기준 최신 확정 거래일.
    pub(crate) fn latest_settled(&self, now: i64) -> Option<NaiveDate> {
        let mut date = parse_date(&crate::us_candle_store::full_session_settled_date(now))?;
        for _ in 0..40 {
            if self.is_trading(date) {
                return Some(date);
            }
            date = date.pred_opt()?;
        }
        None
    }
    /// 주기별 저장 확정 거래일. 분봉 거래일은 ET 20:00, 기간봉(D/W/M/Y)은
    /// `next_weekday(bucket_end) 09:30 ET` 다(`us-daily-settlement-contract.json`).
    pub(crate) fn latest_settled_for_period(&self, period: &str, now: i64) -> Option<NaiveDate> {
        if crate::candle_store::minute_ncnt(period).is_none() {
            let mut date = parse_date(&crate::us_candle_store::daily_storage_settled_date(now))?;
            for _ in 0..40 {
                if self.is_trading(date) {
                    return Some(date);
                }
                date = date.pred_opt()?;
            }
            return None;
        }
        self.latest_settled(now)
    }
    fn next_trading_after(&self, date: NaiveDate) -> Option<NaiveDate> {
        let mut next = date.succ_opt()?;
        for _ in 0..40 {
            if self.is_trading(next) {
                return Some(next);
            }
            next = next.succ_opt()?;
        }
        None
    }
    /// `end` 를 포함해 `days` 거래일 창의 첫 날.
    pub(crate) fn window_start(&self, end: NaiveDate, days: u32) -> NaiveDate {
        let mut count = 0;
        let mut cursor = end;
        let mut first = end;
        for _ in 0..(days as usize * 3 + 40) {
            if self.is_trading(cursor) {
                first = cursor;
                count += 1;
                if count >= days {
                    break;
                }
            }
            match cursor.pred_opt() {
                Some(previous) => cursor = previous,
                None => break,
            }
        }
        first
    }
    fn trading_days_between(&self, from: NaiveDate, to: NaiveDate) -> u32 {
        let mut count = 0;
        let mut cursor = from;
        while cursor <= to && count < 1_000 {
            if self.is_trading(cursor) {
                count += 1;
            }
            match cursor.succ_opt() {
                Some(next) => cursor = next,
                None => break,
            }
        }
        count
    }
}

// --- API 확정 창 ---------------------------------------------------------------

/// API 응답 가운데 비교에 쓸 수 있는 확정 봉과 그 거래일 창.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct ApiWindow {
    pub bars: Vec<Bar>,
    /// (가장 이른, 가장 늦은) 거래일 YYYYMMDD.
    pub range: Option<(String, String)>,
    pub excluded_current: usize,
    pub dropped_partial: Option<String>,
}

pub(crate) fn api_window(api: &ApiRows, period: &str, now: i64, settled: NaiveDate) -> ApiWindow {
    let settled_s = fmt_date(settled);
    let mut excluded_current = 0;
    let mut by_key: BTreeMap<i64, Bar> = BTreeMap::new();
    for candle in &api.candles {
        let Some(bar) = api_bar(candle, period) else {
            continue;
        };
        let settled_bar = if is_minute(period) {
            bar.trading_date.as_str() <= settled_s.as_str()
        } else {
            !crate::us_candle_store::is_unsettled_daily_bar(bar.ts, period, now)
                && (period != "D" || bar.trading_date.as_str() <= settled_s.as_str())
        };
        if !settled_bar {
            excluded_current += 1;
            continue;
        }
        by_key.insert(bar.key, bar);
    }
    let mut bars: Vec<Bar> = by_key.into_values().collect();
    let mut dropped_partial = None;
    let drop_oldest = if is_minute(period) {
        !api.end_signal
    } else {
        period != "D"
    };
    if drop_oldest {
        if let Some(oldest) = bars.iter().map(|b| b.trading_date.clone()).min() {
            let oldest_key = bars.iter().map(|b| b.key).min().unwrap_or_default();
            if is_minute(period) {
                bars.retain(|b| b.trading_date != oldest);
            } else {
                bars.retain(|b| b.key != oldest_key);
            }
            dropped_partial = Some(oldest);
        }
    }
    let range = match (
        bars.iter().map(|b| b.trading_date.clone()).min(),
        bars.iter().map(|b| b.trading_date.clone()).max(),
    ) {
        (Some(from), Some(to)) => Some((from, to)),
        _ => None,
    };
    ApiWindow {
        bars,
        range,
        excluded_current,
        dropped_partial,
    }
}

// --- 저장본 창 읽기 ---------------------------------------------------------------

pub(crate) fn store_path(
    data_root: &str,
    period: &str,
    symbol: &str,
) -> Option<std::path::PathBuf> {
    let symbol = crate::us_candle_store::normalize_symbol(symbol)?;
    if matches!(
        crate::us_ticker_identity::coords::detect_layout(data_root),
        Ok(crate::us_ticker_identity::coords::UsStoreLayout::ByIdV1 { .. })
    ) {
        // The `by-id` coordinate needs an identity resolution; no caller may
        // fall back to the legacy `{symbol}.csv` path here.
        return None;
    }
    Some(
        crate::us_candle_store::us_store_dir(data_root)
            .join(period)
            .join(format!("{symbol}.csv")),
    )
}

fn store_generation(data_root: &str, period: &str, symbol: &str) -> String {
    if matches!(
        crate::us_ticker_identity::coords::detect_layout(data_root),
        Ok(crate::us_ticker_identity::coords::UsStoreLayout::ByIdV1 { .. })
    ) {
        // No window here: bind the memo key to the layout/identity generation
        // so a map revision bump cannot reuse a stale reconciliation result.
        let generation = |path: std::path::PathBuf| {
            std::fs::metadata(path).ok().map_or_else(
                || "absent".to_string(),
                |meta| {
                    let modified = meta
                        .modified()
                        .ok()
                        .and_then(|value| value.duration_since(std::time::UNIX_EPOCH).ok())
                        .map(|value| value.as_nanos())
                        .unwrap_or_default();
                    format!("{}:{modified}", meta.len())
                },
            )
        };
        let marker = generation(crate::us_ticker_identity::coords::layout_marker_path(
            data_root,
        ));
        let identity_map = generation(
            crate::us_ticker_identity::coords::identity_dir(data_root)
                .join("identity-map.json"),
        );
        let by_id_period = crate::us_candle_store::us_store_dir(data_root)
            .join("by-id")
            .join(period);
        let by_id = generation(by_id_period.clone());
        let commit = crate::candle_wal::commit_generation(&by_id_period);
        return format!("by-id:{marker}:{identity_map}:{by_id}:{commit}");
    }
    store_path(data_root, period, symbol)
        .and_then(|path| std::fs::metadata(path).ok())
        .map(|meta| {
            let modified = meta
                .modified()
                .ok()
                .and_then(|m| m.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_nanos())
                .unwrap_or_default();
            format!("{}:{modified}", meta.len())
        })
        .unwrap_or_else(|| "absent".into())
}

/// 행 단위(원천·기준 포함)로 창만 읽는다. 창 밖 줄은 ts 만 보고 넘긴다.
pub(crate) fn read_store_window(
    data_root: &str,
    period: &str,
    symbol: &str,
    from_date: &str,
    to_date: &str,
) -> Result<Vec<Bar>, String> {
    use std::io::{BufRead, BufReader};
    let layout = crate::us_ticker_identity::coords::detect_layout(data_root)
        .map_err(|error| format!("{error:#}"))?;
    let (path, identity) = match layout {
        crate::us_ticker_identity::coords::UsStoreLayout::ByIdV1 { .. } => {
            // `by-id` reads always resolve one immutable security key first;
            // legacy `{symbol}.csv` is never consulted.
            let from = parse_date(from_date).ok_or("store_symbol_invalid")?;
            let to = parse_date(to_date).ok_or("store_symbol_invalid")?;
            let resolved = crate::us_ticker_identity::coords::resolve_us_coordinate(
                data_root, symbol, None, from, to,
            )
            .map_err(|error| error.to_string())?;
            let path = crate::us_ticker_identity::coords::by_id_csv_path(
                data_root,
                period,
                resolved.security_key(),
            )
            .map_err(|error| format!("{error:#}"))?;
            (path, Some(resolved))
        }
        _ => (
            store_path(data_root, period, symbol).ok_or("store_symbol_invalid")?,
            None,
        ),
    };
    let case3 = identity.as_ref().is_some_and(|resolved| {
        resolved
            .warnings
            .contains(&crate::us_ticker_identity::coords::ResolveWarning::HistoricalLifecycleSelected)
    });
    let file = match std::fs::File::open(&path) {
        Ok(file) => {
            if case3 && std::fs::metadata(&path).map_or(true, |meta| meta.len() == 0) {
                return Err(
                    "historical_data_unavailable: ticker_lifecycle_unproven".into(),
                );
            }
            file
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            if case3 {
                return Err(
                    "historical_data_unavailable: ticker_lifecycle_unproven".into(),
                );
            }
            return Ok(vec![]);
        }
        Err(error) => return Err(format!("store_read_error: {error}")),
    };
    let minute = is_minute(period);
    let pad = match period {
        "W" => 8,
        "M" => 32,
        "Y" => 367,
        _ => 1,
    };
    let from_ts = us_session::local_yyyymmdd_hhmmss_to_epoch(
        &us_session::shift_yyyymmdd(from_date, -pad),
        if minute { "000000" } else { "" },
    );
    let to_ts = us_session::local_yyyymmdd_hhmmss_to_epoch(
        &us_session::shift_yyyymmdd(to_date, 2),
        if minute { "000000" } else { "" },
    );
    let (from_key, to_key) = if minute {
        (i64::MIN, i64::MAX)
    } else {
        let key = |date: &str| {
            daily_key(us_session::local_yyyymmdd_hhmmss_to_epoch(date, ""), period)
                .unwrap_or_default()
        };
        (key(from_date), key(to_date))
    };
    let mut by_key: BTreeMap<i64, Bar> = BTreeMap::new();
    for (index, line) in BufReader::new(file).lines().enumerate() {
        let line = line.map_err(|error| format!("store_read_error: {error}"))?;
        let Some(raw_ts) = line.split(',').next().and_then(|t| t.parse::<i64>().ok()) else {
            return Err(format!("store_row_invalid: line {}", index + 1));
        };
        let ts = if minute {
            raw_ts
        } else {
            crate::candle_store::normalize_daily_ts(raw_ts)
        };
        if ts < from_ts || ts > to_ts {
            continue;
        }
        let row = crate::candle_csv::Row::parse(&line)
            .map_err(|error| format!("store_row_invalid: line {}: {error}", index + 1))?;
        if let Some(resolved) = &identity {
            use crate::us_ticker_identity::coords::{self, RowAttribution};
            if !matches!(
                coords::classify_row_for_record(data_root, &resolved.record, period, &row.candle)
                    .map_err(|error| format!("{error:#}"))?,
                RowAttribution::Keep
            ) {
                continue;
            }
            let Some(date) = reconcile_row_date(period, row.candle.ts) else {
                continue;
            };
            if date < resolved.effective_start || date > resolved.effective_end {
                continue;
            }
        }
        let Some(bar) = store_bar(&row, period) else {
            continue;
        };
        let inside = if minute {
            bar.trading_date.as_str() >= from_date && bar.trading_date.as_str() <= to_date
        } else {
            bar.key >= from_key && bar.key <= to_key
        };
        if !inside {
            continue;
        }
        // 같은 버킷의 늦은 라벨이 더 완성된 봉이다(`fold_daily_buckets` 와 같은 규약).
        if by_key.get(&bar.key).is_none_or(|prior| bar.ts >= prior.ts) {
            by_key.insert(bar.key, bar);
        }
    }
    Ok(by_key.into_values().collect())
}

// --- 분류 ---------------------------------------------------------------------

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, serde::Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Kind {
    PriceMismatch,
    ApiOnly,
    StoreOnly,
    ReadFailed,
    NoOverlap,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub(crate) struct Finding {
    pub kind: Kind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub key: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trading_date: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub fields: Vec<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub api: Option<Bar>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub store: Option<Bar>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// 저장 행 기준이 `unknown`(6열 legacy)이라 값만 비교했다.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub basis_unverified: bool,
}

impl Finding {
    fn whole(kind: Kind, reason: &str) -> Self {
        Self {
            kind,
            key: None,
            trading_date: None,
            fields: vec![],
            api: None,
            store: None,
            reason: Some(reason.to_string()),
            basis_unverified: false,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub(crate) struct Counts {
    pub matched: usize,
    pub price_mismatch: usize,
    pub api_only: usize,
    pub store_only: usize,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub(crate) struct Comparison {
    /// `compared` | `read_failed` | `no_overlap`
    pub outcome: &'static str,
    pub window: Option<(String, String)>,
    pub counts: Counts,
    pub findings: Vec<Finding>,
    /// 가격 차이·API 전용 중 가장 이른 거래일.
    pub earliest_repair: Option<String>,
    /// 저장본이 API 창보다 뒤처졌거나 이 창을 읽지 못했다(저장 끝 다음 거래일부터 필요).
    pub store_behind: bool,
    pub repair_keys: Vec<i64>,
    pub store_only_keys: Vec<i64>,
    /// 저장본 전용 좌표의 거래일(키와 같은 순서) — 재수집 뒤 유지 확인용.
    pub store_only_dates: Vec<String>,
}

/// 최초 비교가 정한 교정 의무 — 가격 차이·API 전용 좌표. 재수집 응답에서 빠지거나
/// 재조회가 어긋나면 명시적 미해결로 남고, 후속 intent 로 넘어간다.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, serde::Deserialize)]
pub(crate) struct Obligation {
    pub key: i64,
    pub trading_date: String,
    pub kind: Kind,
    /// 관측 지문 — 비교된 API 봉 값·가격 기준·원천의 해시(수리 8). 같은 좌표라도 지문이
    /// 다르면 다른 의무다. 해결은 재조회·검증한 지문과 같을 때(또는 실행 시작 전에 알던
    /// 의무일 때)만 한다. 과거 형식은 빈 문자열.
    #[serde(default)]
    pub fingerprint: String,
}

impl Obligation {
    fn id(&self) -> (i64, &str) {
        (self.key, self.fingerprint.as_str())
    }
}

/// API 봉의 관측 지문(값·기준·원천). 관측 비교와 재수집 검증이 같은 함수를 쓴다.
pub(crate) fn bar_fingerprint(bar: &Bar) -> String {
    let full = sha(format!(
        "{}|{}|{}|{}|{}|{}|{}|{}",
        bar.key, bar.open, bar.high, bar.low, bar.close, bar.volume, bar.price_basis, bar.source
    )
    .as_bytes());
    full[..16].to_string()
}

impl Comparison {
    pub(crate) fn obligations(&self) -> Vec<Obligation> {
        self.findings
            .iter()
            .filter(|f| matches!(f.kind, Kind::PriceMismatch | Kind::ApiOnly))
            .filter_map(|f| {
                Some(Obligation {
                    key: f.key?,
                    trading_date: f.trading_date.clone()?,
                    kind: f.kind,
                    fingerprint: f.api.as_ref().map(bar_fingerprint).unwrap_or_default(),
                })
            })
            .collect()
    }
    fn store_only_pairs(&self) -> Vec<(i64, String)> {
        self.store_only_keys
            .iter()
            .copied()
            .zip(self.store_only_dates.iter().cloned())
            .collect()
    }
}

/// 의무 병합 — 같은 (좌표, 지문)만 중복이다. 같은 좌표의 새 관측값은 새 의무다(수리 8).
fn merge_obligations(into: &mut Vec<Obligation>, more: impl IntoIterator<Item = Obligation>) {
    for obligation in more {
        if !into.iter().any(|o| o.id() == obligation.id()) {
            into.push(obligation);
        }
    }
    into.sort_by(|a, b| {
        a.key
            .cmp(&b.key)
            .then_with(|| a.fingerprint.cmp(&b.fingerprint))
    });
}

fn close_enough(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-9 * a.abs().max(b.abs()).max(1.0)
}

fn differing_fields(api: &Bar, store: &Bar) -> (Vec<&'static str>, bool) {
    let unverified = store.price_basis == "unknown" || store.price_basis.is_empty();
    if !unverified && api.price_basis != store.price_basis {
        return (vec!["price_basis"], false);
    }
    let mut fields = Vec::new();
    for (name, a, b) in [
        ("open", api.open, store.open),
        ("high", api.high, store.high),
        ("low", api.low, store.low),
        ("close", api.close, store.close),
        ("volume", api.volume, store.volume),
    ] {
        if !close_enough(a, b) {
            fields.push(name);
        }
    }
    (fields, unverified)
}

/// 순수 분류기. `store` 가 `Err` 면 저장본을 이 창에서 읽지 못한 것이다.
pub(crate) fn classify(
    api: &ApiWindow,
    store: Result<&[Bar], &str>,
    store_last_date: Option<&str>,
) -> Comparison {
    let mut out = Comparison {
        outcome: "compared",
        window: api.range.clone(),
        counts: Counts::default(),
        findings: vec![],
        earliest_repair: None,
        store_behind: false,
        repair_keys: vec![],
        store_only_keys: vec![],
        store_only_dates: vec![],
    };
    let store_rows = match store {
        Err(reason) => {
            out.outcome = "read_failed";
            out.store_behind = true;
            out.findings.push(Finding::whole(Kind::ReadFailed, reason));
            return out;
        }
        Ok(rows) => rows,
    };
    let Some((from, _)) = api.range.clone() else {
        out.outcome = "no_overlap";
        out.findings
            .push(Finding::whole(Kind::NoOverlap, "api_settled_window_empty"));
        return out;
    };
    if store_rows.is_empty() && store_last_date.is_none_or(|last| last < from.as_str()) {
        out.outcome = "no_overlap";
        out.store_behind = true;
        out.findings.push(Finding::whole(
            Kind::NoOverlap,
            if store_last_date.is_some() {
                "store_ends_before_api_window"
            } else {
                "store_absent"
            },
        ));
        return out;
    }
    let api_map: BTreeMap<i64, &Bar> = api.bars.iter().map(|b| (b.key, b)).collect();
    let store_map: BTreeMap<i64, &Bar> = store_rows.iter().map(|b| (b.key, b)).collect();
    let keys: std::collections::BTreeSet<i64> =
        api_map.keys().chain(store_map.keys()).copied().collect();
    for key in keys {
        match (api_map.get(&key), store_map.get(&key)) {
            (Some(a), Some(s)) => {
                let (fields, unverified) = differing_fields(a, s);
                if fields.is_empty() {
                    out.counts.matched += 1;
                    continue;
                }
                out.counts.price_mismatch += 1;
                out.repair_keys.push(key);
                note_earliest(&mut out.earliest_repair, &a.trading_date);
                out.findings.push(Finding {
                    kind: Kind::PriceMismatch,
                    key: Some(key),
                    trading_date: Some(a.trading_date.clone()),
                    fields,
                    api: Some((*a).clone()),
                    store: Some((*s).clone()),
                    reason: None,
                    basis_unverified: unverified,
                });
            }
            (Some(a), None) => {
                out.counts.api_only += 1;
                out.repair_keys.push(key);
                note_earliest(&mut out.earliest_repair, &a.trading_date);
                out.findings.push(Finding {
                    kind: Kind::ApiOnly,
                    key: Some(key),
                    trading_date: Some(a.trading_date.clone()),
                    fields: vec![],
                    api: Some((*a).clone()),
                    store: None,
                    reason: None,
                    basis_unverified: false,
                });
            }
            (None, Some(s)) => {
                out.counts.store_only += 1;
                out.store_only_keys.push(key);
                out.store_only_dates.push(s.trading_date.clone());
                out.findings.push(Finding {
                    kind: Kind::StoreOnly,
                    key: Some(key),
                    trading_date: Some(s.trading_date.clone()),
                    fields: vec![],
                    api: None,
                    store: Some((*s).clone()),
                    reason: Some("store_only_unresolved".into()),
                    basis_unverified: false,
                });
            }
            (None, None) => {}
        }
    }
    out
}

fn note_earliest(slot: &mut Option<String>, date: &str) {
    if slot.as_deref().is_none_or(|current| date < current) {
        *slot = Some(date.to_string());
    }
}

// --- 재수집 창 판정 ---------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "decision", rename_all = "snake_case")]
pub(crate) enum Decision {
    NotNeeded,
    Recollect {
        from: String,
        to: String,
        trading_days: u32,
        /// 가장 이른 차이가 상한 밖이라 그 부분은 이번 창에서 고치지 않는다.
        beyond_cap_unrepaired: Option<String>,
    },
    DeferredBeyondCap {
        needed_from: String,
        cap_from: String,
    },
    DeferredNoStore,
    DeferredTailFresh,
    SkippedNoCalendar,
}

/// 재수집 창의 가장 이른 허용 거래일(끝 = 최신 확정 거래일에서 `cap_days` 거래일).
/// `plan` 과 후속 창 합류가 같은 값을 쓴다.
pub(crate) fn cap_floor(calendar: &TradingCalendar, end: NaiveDate, cap_days: u32) -> NaiveDate {
    calendar.window_start(end, cap_days)
}

/// 교정 의무를 창 시작(`floor`) 기준으로 나눈다 — (재수집 의무, 상한 밖 미수리).
pub(crate) fn split_by_floor(
    obligations: Vec<Obligation>,
    floor: &str,
) -> (Vec<Obligation>, Vec<Obligation>) {
    obligations
        .into_iter()
        .partition(|o| o.trading_date.as_str() >= floor)
}

pub(crate) fn plan(
    cmp: &Comparison,
    store_last_date: Option<&str>,
    calendar: &TradingCalendar,
    settled: Option<NaiveDate>,
    cap_days: u32,
) -> Decision {
    let in_overlap = cmp.counts.price_mismatch + cmp.counts.api_only > 0;
    if !in_overlap && !cmp.store_behind {
        return Decision::NotNeeded;
    }
    let Some(end) = settled else {
        return Decision::SkippedNoCalendar;
    };
    let cap_from = cap_floor(calendar, end, cap_days);
    let recollect = |from: NaiveDate, beyond: Option<String>| Decision::Recollect {
        from: fmt_date(from),
        to: fmt_date(end),
        trading_days: calendar.trading_days_between(from, end),
        beyond_cap_unrepaired: beyond,
    };
    if in_overlap {
        let earliest = cmp
            .earliest_repair
            .as_deref()
            .and_then(parse_date)
            .unwrap_or(end);
        if earliest < cap_from {
            return recollect(cap_from, Some(fmt_date(earliest)));
        }
        return recollect(earliest.min(end), None);
    }
    // 저장본 뒤처짐 — 저장 끝 다음 거래일부터 이어야 구멍이 생기지 않는다.
    let Some(last) = store_last_date.and_then(parse_date) else {
        return Decision::DeferredNoStore;
    };
    let Some(needed) = calendar.next_trading_after(last) else {
        return Decision::SkippedNoCalendar;
    };
    if needed > end {
        return Decision::DeferredTailFresh;
    }
    if needed < cap_from {
        return Decision::DeferredBeyondCap {
            needed_from: fmt_date(needed),
            cap_from: fmt_date(cap_from),
        };
    }
    recollect(needed, None)
}

// --- intent 레지스트리(중복 억제) ---------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "submit", rename_all = "snake_case")]
pub(crate) enum Submit {
    Submitted,
    SuppressedDuplicate,
    MergedFollowup,
    SuppressedCooldown { retry_after: i64 },
}

#[derive(Debug)]
struct IntentEntry {
    running: bool,
    window: (String, String),
    followup: Option<(String, String)>,
    /// 진행 중 시도가 맡은 교정 의무.
    obligations: Vec<Obligation>,
    /// 진행 중 intent 에 합류한 관측의 교정 의무. 후속 창과 함께 넘어간다.
    followup_obligations: Vec<Obligation>,
    /// 재수집 창 시작의 하한(거래일 상한). 후속 창도 이보다 앞으로 넓히지 않는다.
    floor: String,
    retry_after: i64,
}

/// 진행 중 intent 에 합류했던 후속 교정. `beyond_cap` 은 상한 밖이라 창에 넣지 않은
/// 미해결 의무다(명시적으로 journal 에 남긴다).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct FollowUp {
    pub window: (String, String),
    pub obligations: Vec<Obligation>,
    pub beyond_cap: Vec<Obligation>,
}

static INTENTS: std::sync::LazyLock<Mutex<HashMap<String, IntentEntry>>> =
    std::sync::LazyLock::new(|| Mutex::new(HashMap::new()));

fn contains(outer: &(String, String), inner: &(String, String)) -> bool {
    outer.0 <= inner.0 && inner.1 <= outer.1
}
fn union(a: &(String, String), b: &(String, String)) -> (String, String) {
    (a.0.clone().min(b.0.clone()), a.1.clone().max(b.1.clone()))
}

pub(crate) fn intent_key(symbol: &str, period: &str) -> String {
    format!("{symbol}|{period}")
}

/// 제출 없이 지금 이 intent 가 막혀 있는지만 본다(진행 중·재시도 대기).
pub(crate) fn intent_gate(key: &str, now: i64) -> Option<Submit> {
    let map = INTENTS.lock().unwrap_or_else(|e| e.into_inner());
    let entry = map.get(key)?;
    if entry.running {
        return Some(Submit::SuppressedDuplicate);
    }
    (now < entry.retry_after).then_some(Submit::SuppressedCooldown {
        retry_after: entry.retry_after,
    })
}

/// 진행 중 intent 에 합류해 아직 소비되지 않은 후속 창·의무.
pub(crate) fn submit(
    key: &str,
    window: (String, String),
    obligations: &[Obligation],
    floor: &str,
    now: i64,
) -> Submit {
    let mut map = INTENTS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(entry) = map.get_mut(key) {
        if entry.running {
            // 가장 최근 관측의 상한이 후속 창에 적용된다(시간이 지나면 하한도 앞으로 간다).
            if floor > entry.floor.as_str() {
                entry.floor = floor.to_string();
            }
            // 같은 창이라도 새 교정 의무는 후속으로 넘겨 잃지 않는다.
            let known = |o: &Obligation| {
                entry
                    .obligations
                    .iter()
                    .chain(&entry.followup_obligations)
                    .any(|f| f.id() == o.id())
            };
            let covered = contains(&entry.window, &window)
                || entry
                    .followup
                    .as_ref()
                    .is_some_and(|f| contains(f, &window));
            if covered && obligations.iter().all(known) {
                return Submit::SuppressedDuplicate;
            }
            entry.followup = Some(match &entry.followup {
                Some(existing) => union(existing, &window),
                None => window,
            });
            merge_obligations(&mut entry.followup_obligations, obligations.iter().cloned());
            return Submit::MergedFollowup;
        }
        if now < entry.retry_after {
            return Submit::SuppressedCooldown {
                retry_after: entry.retry_after,
            };
        }
    }
    map.insert(
        key.to_string(),
        IntentEntry {
            running: true,
            window,
            followup: None,
            obligations: obligations.to_vec(),
            followup_obligations: vec![],
            floor: floor.to_string(),
            retry_after: 0,
        },
    );
    Submit::Submitted
}

/// 진행 중 intent 하나가 끝났다. 합쳐진 후속 창이 있으면 그 창과 교정 의무(이번 시도의
/// 미해결 의무 포함)를 돌려준다. 후속 창은 `plan` 과 같은 거래일 상한(`floor`) 안에서만
/// 넓히고, 상한 밖 의무는 창에 넣지 않고 `beyond_cap` 으로 돌려준다. 없으면 재시도 대기.
pub(crate) fn finish(key: &str, now: i64, unresolved: Vec<Obligation>) -> Option<FollowUp> {
    let mut map = INTENTS.lock().unwrap_or_else(|e| e.into_inner());
    let entry = map.get_mut(key)?;
    if let Some(mut next) = entry.followup.take() {
        let mut obligations = std::mem::take(&mut entry.followup_obligations);
        merge_obligations(&mut obligations, unresolved);
        let (obligations, beyond_cap) = split_by_floor(obligations, &entry.floor);
        if next.0.as_str() < entry.floor.as_str() {
            next.0 = entry.floor.clone();
        }
        if let Some(earliest) = obligations.iter().map(|o| o.trading_date.clone()).min() {
            next.0 = next.0.min(earliest);
        }
        entry.window = next.clone();
        entry.obligations = obligations.clone();
        return Some(FollowUp {
            window: next,
            obligations,
            beyond_cap,
        });
    }
    entry.running = false;
    entry.obligations.clear();
    entry.followup_obligations.clear();
    entry.retry_after = now + cooldown_secs();
    None
}

// --- 메모(같은 입력의 반복 비교·journal 억제) ---------------------------------------

/// (지문, 교정 조치가 아직 남았는가). journal 중복 억제용이지 재시도 자격이 아니다 —
/// 조치가 남은 입력은 같은 지문이어도 막지 않고 intent 레지스트리(진행 중·재시도 대기)가
/// 재제출 여부를 정한다.
static MEMO: std::sync::LazyLock<Mutex<HashMap<String, (String, bool)>>> =
    std::sync::LazyLock::new(|| Mutex::new(HashMap::new()));

fn memo_get(key: &str) -> Option<(String, bool)> {
    MEMO.lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(key)
        .cloned()
}

fn memo_put(key: &str, fingerprint: &str, needs_action: bool) {
    let mut memo = MEMO.lock().unwrap_or_else(|e| e.into_inner());
    if memo.len() >= MEMO_MAX && !memo.contains_key(key) {
        memo.clear();
    }
    memo.insert(key.to_string(), (fingerprint.to_string(), needs_action));
}

fn sha(bytes: &[u8]) -> String {
    crate::candle_csv::sha(bytes)
}

// --- journal -----------------------------------------------------------------

static JOURNAL_LOCK: Mutex<()> = Mutex::new(());

pub(crate) fn journal_path(data_root: &str) -> std::path::PathBuf {
    std::path::Path::new(data_root)
        .join("candle-store")
        .join(JOURNAL_FILE)
}

pub(crate) fn append_journal(data_root: &str, entry: &Value) -> std::io::Result<()> {
    use std::io::Write;
    let _guard = JOURNAL_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let path = journal_path(data_root);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    if std::fs::metadata(&path).is_ok_and(|meta| meta.len() >= JOURNAL_ROTATE_BYTES) {
        std::fs::rename(&path, path.with_extension("jsonl.1"))?;
    }
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)?;
    let mut line = serde_json::to_string(entry).unwrap_or_default();
    line.push('\n');
    file.write_all(line.as_bytes())?;
    file.sync_data()
}

fn rfc3339(ts: i64) -> String {
    chrono::DateTime::from_timestamp(ts, 0)
        .map(|dt| dt.to_rfc3339())
        .unwrap_or_default()
}

fn capped_keys(keys: &[i64]) -> Value {
    json!({
        "count": keys.len(),
        "keys": keys.iter().take(JOURNAL_KEYS_CAP).collect::<Vec<_>>(),
        "truncated": keys.len() > JOURNAL_KEYS_CAP,
    })
}

#[allow(clippy::too_many_arguments)]
fn comparison_entry(
    obs: &Observation,
    period: &str,
    api: Option<&ApiRows>,
    window: &ApiWindow,
    store_rows: usize,
    store_last: Option<&str>,
    cmp: &Comparison,
    decision: &Decision,
    submit: Option<&Submit>,
    id: &str,
) -> Value {
    json!({
        "contract": JOURNAL_CONTRACT,
        "event": "comparison",
        "id": id,
        "recorded_at": rfc3339(chrono::Utc::now().timestamp()),
        "observed_at": rfc3339(obs.now),
        "symbol": obs.symbol,
        "exchcd": obs.exchcd,
        "request_timeframe": obs.timeframe,
        "period": period,
        "api": api.map(|api| json!({
            "tr": api.tr,
            "source": "ls",
            "price_basis": api_basis(period),
            "request_generation": api.request_generation,
            "first_page_requested_at": api.first_page_requested_at.map(rfc3339),
            "completed_at": api.completed_at.map(rfc3339),
            "rows": api.candles.len(),
            "settled_rows": window.bars.len(),
            "excluded_current": window.excluded_current,
            "dropped_partial": window.dropped_partial,
            "end_signal": api.end_signal,
            "truncated": api.truncated,
        })),
        "store": {
            "period": period,
            "rows_in_window": store_rows,
            "last_date": store_last,
            "read_error": obs.store_error,
        },
        "outcome": cmp.outcome,
        "window": cmp.window.as_ref().map(|(from, to)| json!({"from": from, "to": to})),
        "counts": cmp.counts,
        "findings": cmp.findings.iter().take(JOURNAL_FINDINGS_CAP).collect::<Vec<_>>(),
        "findings_truncated": cmp.findings.len() > JOURNAL_FINDINGS_CAP,
        "store_only_unresolved": capped_keys(&cmp.store_only_keys),
        "recollection": {
            "plan": decision,
            "intent": submit,
        },
    })
}

// --- 재수집 ---------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct Unresolved {
    pub key: i64,
    pub trading_date: String,
    /// `missing_from_response` | `store_mismatch_after_merge` |
    /// `basis_or_source_mismatch` | `store_only_missing` | `reader_error`
    pub reason: &'static str,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub(crate) struct Verify {
    pub checked: usize,
    pub matched: usize,
    pub mismatched: usize,
    pub basis_or_source_mismatched: usize,
    pub obligations: usize,
    pub obligations_resolved: usize,
    pub store_only_retained: usize,
    pub store_only_missing: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub read_error: Option<String>,
    /// 교정 의무·재수집 행 가운데 재조회로 확인하지 못한 좌표.
    pub unresolved: Vec<Unresolved>,
}

impl Verify {
    /// 완료 판정은 실제 재조회 결과로만 한다.
    fn clean(&self) -> bool {
        self.read_error.is_none()
            && self.mismatched == 0
            && self.basis_or_source_mismatched == 0
            && self.store_only_missing == 0
            && self.unresolved.is_empty()
            && self.obligations_resolved == self.obligations
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub(crate) struct RecollectReport {
    pub provider_bad_rows:Vec<String>,
    pub provider_gap_keys:Vec<i64>,
    pub unhandled_gaps:usize,
    pub excluded_gaps:usize,
    pub from: String,
    pub to: String,
    /// `succeeded`(병합 + 재조회 검증 통과) | `unresolved`(병합했으나 교정 의무·검증 미해결)
    /// | `failed`(병합 전 실패)
    pub outcome: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    pub lane: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub execution_window: Option<(i64, i64)>,
    pub pages: u32,
    pub fetched_rows: usize,
    pub merged_rows: usize,
    pub stored_rows: usize,
    pub excluded_current: usize,
    pub cache_entries_invalidated: usize,
    pub verify: Verify,
    /// 병합 뒤 proven 재조회가 응답과 일치한 좌표와 그 지문(수리 8 해결 판정 근거).
    pub verified: Vec<(i64, String)>,
}

impl RecollectReport {
    pub(crate) fn succeeded(&self) -> bool {
        self.outcome == "succeeded"
    }
    /// 이번 시도가 풀지 못한 교정 의무(후속 intent 로 넘긴다).
    fn unresolved_obligations(&self, spec: &RecollectSpec) -> Vec<Obligation> {
        if self.succeeded() {
            return vec![];
        }
        if self.outcome == "failed" || self.verify.read_error.is_some() {
            return spec.obligations.clone();
        }
        spec.obligations
            .iter()
            .filter(|o|!self.provider_gap_keys.contains(&o.key))
            .filter(|o| self.verify.unresolved.iter().any(|u| u.key == o.key))
            .cloned()
            .collect()
    }
}

#[derive(Clone, Debug)]
pub(crate) struct RecollectSpec {
    pub symbol: String,
    pub exchcd: String,
    pub period: String,
    pub from: String,
    pub to: String,
    /// 최초 비교(와 합류한 후속 관측)가 정한 교정 의무.
    pub obligations: Vec<Obligation>,
    /// (키, 거래일) — 재수집이 지우지 않았는지 확인한다(G4).
    pub store_only: Vec<(i64, String)>,
    /// Legacy signed-window input is retained as transport metadata only.
    pub execution_window: Option<crate::ls_coordinator::ExecutionWindow>,
}

fn fetch_bounds(period: &str, from: &str, to: &str) -> (String, String, String) {
    // LS 는 sdate==edate 를 "하한 없음"으로 읽는다 — 항상 edate 보다 앞선 sdate 를 둔다.
    let pad = match period {
        "W" => 14,
        "M" => 62,
        "Y" => 400,
        _ => 3,
    };
    let sdate = us_session::shift_yyyymmdd(from, -pad);
    let stop_before = us_session::shift_yyyymmdd(from, -1);
    (sdate, to.to_string(), stop_before)
}

/// 일봉 계열 봉의 버킷 마지막 거래일이 `to`(요청 종료일) 이하인가. D 는 항상 참(봉=일).
fn bucket_complete_by(bar: &Bar, period: &str, to: &str) -> bool {
    let (Some(date), Some(to)) = (parse_date(&bar.trading_date), parse_date(to)) else {
        return false;
    };
    crate::candle_store::bucket_final_trading_day(date, period) <= to
}

fn is_period_bucket(period: &str) -> bool {
    matches!(period, "W" | "M" | "Y")
}

/// 수집 대상 입구 판정이 거부하면 `not_collected: <사유>`.
fn not_collected(state: &EngineState, symbol: &str) -> Option<String> {
    crate::collection_targets::automatic_admission(
        &state.data_root,
        crate::collection_targets::Market::Us,
        symbol,
    )
    .refusal()
    .map(|reason| format!("not_collected: {reason}"))
}

pub(crate) async fn recollect(
    state: &Arc<EngineState>,
    spec: &RecollectSpec,
    now: i64,
) -> RecollectReport {
    let mut report = RecollectReport {
        from: spec.from.clone(),
        to: spec.to.clone(),
        outcome: "failed".into(),
        lane: "background-repair/backfill",
        execution_window: spec
            .execution_window
            .map(|window| (window.start_utc, window.end_utc)),
        ..Default::default()
    };
    let Some(ls) = state.ls_auth.as_ref() else {
        report.error = Some("ls_unavailable".into());
        return report;
    };
    // PLAN-v0.3 §2-7: 수집 대상 밖·휴지통 종목은 차트 대조로도 저장소에 재수집하지 않는다.
    if let Some(reason) = not_collected(state, &spec.symbol) {
        report.error = Some(reason);
        return report;
    }
    let period = spec.period.as_str();
    let (sdate, edate, stop_before) = fetch_bounds(period, &spec.from, &spec.to);
    let _permit=match crate::series_ledger_store::runtime_write(&state.data_root) {
        Ok(permit)=>permit,Err(_)=>{report.error=Some("storage_unavailable".into());return report;}
    };
    let from_date = parse_date(&spec.from);
    let days = from_date
        .zip(parse_date(&spec.to))
        .map(|(from, to)| (to - from).num_days().max(0) as u32 + 1)
        .unwrap_or(1);
    let max_pages = if is_minute(period) {
        (days * 3 + 2).clamp(3, 60)
    } else {
        2
    };
    let meter = Arc::new(std::sync::atomic::AtomicU32::new(0));
    let guard = OverseasWalkGuard {
        deadline: Some(std::time::Instant::now() + RECOLLECT_WALK),
        calls: Some(meter.clone()),
        max_calls: Some(max_pages * 4),
    };
    let from_key = if is_minute(period) {
        i64::MIN
    } else {
        daily_key(
            us_session::local_yyyymmdd_hhmmss_to_epoch(&spec.from, ""),
            period,
        )
        .unwrap_or(i64::MIN)
    };
    let root = state.data_root.clone();
    let symbol = spec.symbol.clone();
    let result: Result<(OverseasChartFetch, Vec<OverseasCandle>, usize, usize), String> =
        crate::candle_provenance::scope(async {
            let fetched = tokio::time::timeout(RECOLLECT_TIMEOUT, async {
                if let Some(ncnt) = crate::candle_store::minute_ncnt(period) {
                    ls.fetch_overseas_minute_chart(
                        &spec.exchcd,
                        &symbol,
                        ncnt,
                        &sdate,
                        &edate,
                        max_pages,
                        Some(&stop_before),
                        Some(&guard),
                    )
                    .await
                } else if let Some(window) = spec.execution_window {
                    ls.fetch_overseas_daily_chart_windowed(
                        &spec.exchcd,
                        &symbol,
                        period,
                        &sdate,
                        &edate,
                        max_pages,
                        Some(&guard),
                        window,
                    )
                    .await
                } else {
                    ls.fetch_overseas_daily_chart(
                        &spec.exchcd,
                        &symbol,
                        period,
                        &sdate,
                        &edate,
                        max_pages,
                        Some(&guard),
                    )
                    .await
                }
            })
            .await
            .map_err(|_| "recollect_timeout".to_string())?
            .map_err(|error| format!("provider_error: {error}"))?;
            if fetched.truncated {
                return Err("provider_walk_truncated".into());
            }
            let badrows=crate::provider_bad_rows::ingestion::captured_ls(&root,&symbol,period)
                .map_err(|_|"provider_row_evidence_unavailable".to_string())?;
            let explained=crate::provider_bad_rows::ingestion::explained_ls_parse_errors(&badrows);
            if fetched.parse_errors > explained {
                return Err(format!("provider_parse_errors: {}", fetched.parse_errors));
            }
            let mut excluded = 0;
            let mut rows: Vec<OverseasCandle> = fetched
                .candles
                .iter()
                .filter(|candle| {
                    let Some(bar) = api_bar(candle, period) else {
                        return false;
                    };
                    // 분봉·D 는 거래일, W/M/Y 는 시작일이 속한 버킷부터.
                    let in_window = if is_minute(period) || period == "D" {
                        bar.trading_date.as_str() >= spec.from.as_str()
                    } else {
                        bar.key >= from_key
                    };
                    // 확정 여부는 **요청 종료일(spec.to = g3204 edate)** 기준이다. 실행 시각이
                    // 늦어도 edate 에서 잘린 W/M/Y 버킷(기간 끝 > spec.to)은 부분 봉이다.
                    let settled = bar.trading_date.as_str() <= spec.to.as_str()
                        && (is_minute(period)
                            || (bucket_complete_by(&bar, period, &spec.to)
                                && !crate::us_candle_store::is_unsettled_daily_bar(
                                    bar.ts, period, now,
                                )));
                    if in_window && !settled {
                        excluded += 1;
                    }
                    in_window && settled
                })
                .cloned()
                .collect();
            if rows.is_empty() && !badrows.labels.iter().any(|l|l.bad_item_id.is_some()) {
                return Err("provider_window_empty".into());
            }
            rows.retain(|row|!badrows.labels.iter().any(|l|l.bad_item_id.is_some() && l.timestamp==row.ts));
            let bars = crate::us_candle_store::to_store_candles(&rows);
            let stored = crate::us_candle_store::merge_write(&root, period, &symbol, &bars)
                .await
                .map_err(|error| format!("merge_write: {error:#}"))?;
            Ok((fetched, rows, stored, excluded))
        })
        .await;
    report.pages = meter.load(std::sync::atomic::Ordering::Relaxed);
    let (fetched, rows, stored, excluded) = match result {
        Ok(value) => value,
        Err(error) => {
            report.error = Some(error);
            return report;
        }
    };
    report.fetched_rows = fetched.candles.len();
    report.merged_rows = rows.len();
    report.stored_rows = stored;
    report.excluded_current = excluded;
    report.cache_entries_invalidated =
        crate::ls_overseas_chart::invalidate_symbol_cache(&spec.symbol);
    report.verify = verify_after(state, spec, &rows).await;
    if report.verify.read_error.is_none() {
        let bad: HashSet<i64> = report.verify.unresolved.iter().map(|u| u.key).collect();
        report.verified = rows
            .iter()
            .filter_map(|c| api_bar(c, period))
            .filter(|b| !bad.contains(&b.key))
            .map(|b| (b.key, bar_fingerprint(&b)))
            .collect();
    }
    report.outcome = if report.verify.clean() {
        "succeeded"
    } else {
        "unresolved"
    }
    .into();
    if crate::provider_bad_rows::path(&state.data_root).exists() {
        match crate::us_candle_store::provider_gaps_in_range(&state.data_root, &spec.symbol, period, &spec.from, &spec.to) {
            Ok(gaps)=>{
                report.unhandled_gaps=gaps.unhandled;report.excluded_gaps=gaps.excluded;report.provider_bad_rows=gaps.item_ids;
                if !report.provider_bad_rows.is_empty() {
                    if let Ok(doc)=crate::provider_bad_rows::load(&state.data_root) {
                        report.provider_gap_keys=report.provider_bad_rows.iter().filter_map(|id|doc.items.get(id)?.observation.timestamp)
                            .filter_map(|ts|if is_minute(period) {Some(ts)} else {daily_key(ts,period)}).collect();
                    }
                    report.outcome=if gaps.unhandled>0 {"provider_gap_unhandled"} else {"provider_gap_excluded"}.into();
                }
            }
            Err(_)=>{report.outcome="failed".into();report.error=Some("provider_row_evidence_unavailable".into());}
        }
    }
    report
}

fn obligation_ts(obligation: &Obligation, period: &str) -> i64 {
    if is_minute(period) {
        obligation.key
    } else {
        us_session::local_yyyymmdd_hhmmss_to_epoch(&obligation.trading_date, "")
    }
}

/// 교정 뒤 **원장·proof·캐시를 거친 reader**로 다시 읽어 대조한다. 기대 집합은 이번
/// 재수집 응답 행 ∪ 최초 교정 의무다 — 응답에서 빠진 의무 좌표는 검사 대상에서
/// 사라지지 않고 `missing_from_response` 로 남는다.
async fn verify_after(
    state: &Arc<EngineState>,
    spec: &RecollectSpec,
    rows: &[OverseasCandle],
) -> Verify {
    let period = spec.period.clone();
    let mut verify = Verify {
        obligations: spec.obligations.len(),
        ..Default::default()
    };
    let api: BTreeMap<i64, Bar> = rows
        .iter()
        .filter_map(|c| api_bar(c, &period))
        .map(|b| (b.key, b))
        .collect();
    for obligation in &spec.obligations {
        if !api.contains_key(&obligation.key) {
            verify.unresolved.push(Unresolved {
                key: obligation.key,
                trading_date: obligation.trading_date.clone(),
                reason: "missing_from_response",
            });
        }
    }
    let span = |ts: i64| {
        if is_minute(&period) {
            ts
        } else {
            crate::candle_store::normalize_daily_ts(ts)
        }
    };
    let bounds = api.values().map(|b| span(b.ts)).chain(
        spec.obligations
            .iter()
            .map(|o| span(obligation_ts(o, &period))),
    );
    let (Some(from_ts), Some(to_ts)) = (bounds.clone().min(), bounds.max()) else {
        return verify;
    };
    let state2 = state.clone();
    let spec_symbol = spec.symbol.clone();
    let period2 = period.clone();
    #[cfg(test)]
    let forced = test_hooks::forced_reader_error(&state.data_root);
    #[cfg(not(test))]
    let forced: Option<String> = None;
    let proven = match forced {
        Some(error) => Err(error),
        None => tokio::task::spawn_blocking(move || {
            let snapshot = crate::historical_reader::HistoricalReadSnapshot::new(
                crate::historical_reader::HistoricalAuthorityProof::capture(&state2.data_root)?,
            );
            crate::ls_overseas_chart::load_us_store_proven(
                &state2,
                &snapshot,
                &spec_symbol,
                &period2,
                Some(from_ts),
                Some(to_ts),
            )
        })
        .await
        .map_err(|error| error.to_string())
        .and_then(|result| result),
    };
    let proven = match proven {
        Ok(candles) => candles,
        Err(error) => {
            for obligation in &spec.obligations {
                if !verify.unresolved.iter().any(|u| u.key == obligation.key) {
                    verify.unresolved.push(Unresolved {
                        key: obligation.key,
                        trading_date: obligation.trading_date.clone(),
                        reason: "reader_error",
                    });
                }
            }
            verify.read_error = Some(error);
            return verify;
        }
    };
    let proven_map: BTreeMap<i64, crate::candle::Candle> = proven
        .into_iter()
        .filter_map(|c| {
            let key = if is_minute(&period) {
                Some(c.ts)
            } else {
                daily_key(c.ts, &period)
            }?;
            Some((key, c))
        })
        .collect();
    for (key, bar) in &api {
        verify.checked += 1;
        match proven_map.get(key) {
            Some(c)
                if close_enough(c.open, bar.open)
                    && close_enough(c.high, bar.high)
                    && close_enough(c.low, bar.low)
                    && close_enough(c.close, bar.close)
                    && close_enough(c.volume, bar.volume) =>
            {
                verify.matched += 1
            }
            _ => {
                verify.mismatched += 1;
                verify.unresolved.push(Unresolved {
                    key: *key,
                    trading_date: bar.trading_date.clone(),
                    reason: "store_mismatch_after_merge",
                });
            }
        }
    }
    // 원천·기준은 proven reader 가 버리므로 행 단위로 한 번 더 본다. 저장본 전용 좌표는
    // 지워지지 않고 남아야 한다(G4).
    let dates = spec
        .store_only
        .iter()
        .map(|(_, date)| date.as_str())
        .chain(spec.obligations.iter().map(|o| o.trading_date.as_str()))
        .chain([spec.from.as_str(), spec.to.as_str()]);
    let read_from = dates
        .clone()
        .min()
        .unwrap_or(spec.from.as_str())
        .to_string();
    let read_to = dates.max().unwrap_or(spec.to.as_str()).to_string();
    let rows = read_store_window(
        &state.data_root,
        &period,
        &spec.symbol,
        &read_from,
        &read_to,
    );
    match rows {
        Ok(rows) => {
            let by_key: HashMap<i64, &Bar> = rows.iter().map(|b| (b.key, b)).collect();
            for (key, bar) in &api {
                let ok = by_key
                    .get(key)
                    .is_some_and(|row| row.source == "ls" && row.price_basis == api_basis(&period));
                if !ok {
                    verify.basis_or_source_mismatched += 1;
                    verify.unresolved.push(Unresolved {
                        key: *key,
                        trading_date: bar.trading_date.clone(),
                        reason: "basis_or_source_mismatch",
                    });
                }
            }
            for (key, date) in &spec.store_only {
                if by_key.contains_key(key) {
                    verify.store_only_retained += 1;
                } else {
                    verify.store_only_missing += 1;
                    verify.unresolved.push(Unresolved {
                        key: *key,
                        trading_date: date.clone(),
                        reason: "store_only_missing",
                    });
                }
            }
        }
        Err(error) => verify.read_error = Some(error),
    }
    verify.unresolved.sort_by_key(|u| (u.key, u.reason));
    verify.unresolved.dedup_by_key(|u| (u.key, u.reason));
    verify.obligations_resolved = spec
        .obligations
        .iter()
        .filter(|o| !verify.unresolved.iter().any(|u| u.key == o.key))
        .count();
    verify
}

/// 상한 밖이라 재수집 창에 넣지 않은 교정 의무 — 명시적 미해결로 남긴다.
fn journal_beyond_cap(
    root: &str,
    spec: &RecollectSpec,
    comparison_id: &str,
    beyond_cap: &[Obligation],
    now: i64,
) {
    if beyond_cap.is_empty() {
        return;
    }
    let _ = append_journal(
        root,
        &json!({
            "contract": JOURNAL_CONTRACT,
            "event": "beyond_cap_unrepaired",
            "comparison_id": comparison_id,
            "recorded_at": rfc3339(now),
            "symbol": spec.symbol,
            "exchcd": spec.exchcd,
            "period": spec.period,
            "obligations": beyond_cap,
        }),
    );
}

fn recollection_entry(
    symbol: &str,
    exchcd: &str,
    period: &str,
    comparison_id: &str,
    report: &RecollectReport,
) -> Value {
    json!({
        "contract": JOURNAL_CONTRACT,
        "event": "recollection",
        "comparison_id": comparison_id,
        "recorded_at": rfc3339(chrono::Utc::now().timestamp()),
        "symbol": symbol,
        "exchcd": exchcd,
        "period": period,
        "window": {"from": report.from, "to": report.to},
        "report": report,
    })
}

// --- W/M/Y: N14-D 서명된 주말 창 큐(종목·주기당 활성 항목 하나) ---------------------------
//
// 수리 7(구조 단순화): 세대 사슬을 없앴다. UC-3 W/M/Y 교정은 (venue=`uc3:{exchcd}`, 종목,
// 주기)마다 큐 항목 **하나**이고 신원에 날짜 창·세대가 없다. 새 관측·합류는 큐 잠금 안에서
// 그 항목의 창(합집합, 상한 하한 적용)과 의무에 병합하고, 완료·격리된 항목은 다시 연다.
// 실행 중 들어온 병합은 `revision` 으로 알아채고, 실행이 끝나면 잠금 안에서 남은 의무와
// 비교해 같은 항목을 다시 Queued 로 되돌리거나(시도·격리 규칙 유지) 완료한다. 구동기는
// 프로세스마다 항목당 하나(`DRIVERS`), 재기동 복구는 활성 항목만 본다.

const WEEKEND_SOURCE: &str = "uc3_reconcile";
const WEEKEND_BUCKET: &str = "uc3-reconcile";
/// 수리 6 까지의 세대 키(`uc3-reconcile:{from}-{to}[:{세대}]`) — 재기동 때 이관만 한다.
const LEGACY_BUCKET_PREFIX: &str = "uc3-reconcile:";
const WEEKEND_SCHEMA: u32 = 2;
/// 실패(미해결)로 끝난 창 수가 이 값에 이르면 격리해 큐 머리를 막지 않는다.
const WEEKEND_MAX_ATTEMPTS: u32 = 3;
/// 활성 항목의 `eligibility_snapshot`(스키마 2). 모든 쓰기는 큐 잠금 안에서 한다.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, serde::Deserialize)]
pub(crate) struct WeekendState {
    pub schema: u32,
    pub exchcd: String,
    pub from: String,
    pub to: String,
    /// 거래일 상한 하한 — 병합해도 창을 이보다 앞으로 넓히지 않는다(가장 늦은 값 유지).
    pub floor: String,
    /// 아직 확인되지 않은 교정 의무(실행 중 합류분 포함).
    pub obligations: Vec<Obligation>,
    pub store_only: Vec<(i64, String)>,
    /// 내용이 바뀔 때마다 오른다 — 실행 중 병합 감지용.
    pub revision: u64,
    pub comparison_id: String,
}

impl WeekendState {
    fn content_eq(&self, other: &Self) -> bool {
        self.from == other.from
            && self.to == other.to
            && self.floor == other.floor
            && self.obligations == other.obligations
            && self.store_only == other.store_only
    }
    fn parse(raw: &str) -> Option<Self> {
        serde_json::from_str::<Self>(raw)
            .ok()
            .filter(|state| state.schema == WEEKEND_SCHEMA)
    }
    fn encode(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }
}

/// 병합: 창 합집합(하한 적용), 의무·저장본 전용 병합, 하한은 가장 늦은 값. 하한 밖 의무는
/// 창에 넣지 않는다(관측 단계에서 이미 `beyond_cap_obligations` 로 기록).
pub(crate) fn merge_weekend_state(
    existing: Option<&WeekendState>,
    incoming: &WeekendState,
) -> WeekendState {
    let Some(existing) = existing else {
        let mut state = incoming.clone();
        state.schema = WEEKEND_SCHEMA;
        state.revision = 1;
        return state;
    };
    let mut merged = existing.clone();
    merged.floor = existing.floor.clone().max(incoming.floor.clone());
    merged.from = existing.from.clone().min(incoming.from.clone());
    merged.to = existing.to.clone().max(incoming.to.clone());
    merge_obligations(
        &mut merged.obligations,
        incoming.obligations.iter().cloned(),
    );
    merged
        .obligations
        .retain(|o| o.trading_date.as_str() >= merged.floor.as_str());
    for pair in &incoming.store_only {
        if !merged.store_only.contains(pair) {
            merged.store_only.push(pair.clone());
        }
    }
    merged.store_only.sort();
    if merged.from.as_str() < merged.floor.as_str() {
        merged.from = merged.floor.clone();
    }
    if !merged.content_eq(existing) {
        merged.revision = existing.revision + 1;
        merged.comparison_id = incoming.comparison_id.clone();
    }
    merged
}

pub(crate) fn weekend_key(
    exchcd: &str,
    symbol: &str,
    period: &str,
) -> crate::weekend_period_queue::PeriodQueueKey {
    crate::weekend_period_queue::PeriodQueueKey {
        market: "us".into(),
        venue: format!("uc3:{exchcd}"),
        symbol: symbol.to_string(),
        period: period.to_string(),
        bucket_id: WEEKEND_BUCKET.to_string(),
    }
}

fn weekend_template(
    key: &crate::weekend_period_queue::PeriodQueueKey,
    state: &WeekendState,
    now: i64,
) -> crate::weekend_period_queue::PeriodQueueItem {
    let digest = |kind: &str| {
        sha(format!(
            "{kind}|{}|{}|{}|{}|{}",
            key.market, key.venue, key.symbol, key.period, key.bucket_id
        )
        .as_bytes())
    };
    crate::weekend_period_queue::PeriodQueueItem {
        key: key.clone(),
        plan: crate::weekend_period_queue::FrozenPeriodPlan {
            target_manifest_hash: digest("target"),
            calendar_manifest_hash: digest("calendar"),
            eligibility_manifest_hash: digest("eligibility"),
        },
        due_at: now,
        next_attempt_at: now,
        attempts: 0,
        state: crate::weekend_period_queue::PeriodQueueState::Queued,
        exact_target: state.to.clone(),
        physical_ts: Some(us_session::local_yyyymmdd_hhmmss_to_epoch(&state.to, "")),
        calendar_snapshot: "America/New_York:uc3_reconcile".into(),
        eligibility_snapshot: String::new(),
        source_cursor: WEEKEND_SOURCE.into(),
        execution_cursor: state.exchcd.clone(),
        failure_count: 0,
        failed_at: None,
        retry_count: 0,
        isolated: false,
        isolated_at: None,
        committed_at: None,
        reason: None,
    }
}

fn upsert_submit(outcome: crate::weekend_period_queue::UpsertOutcome) -> Submit {
    use crate::weekend_period_queue::UpsertOutcome as U;
    match outcome {
        U::Created | U::Reopened => Submit::Submitted,
        U::Merged => Submit::MergedFollowup,
        U::Unchanged => Submit::SuppressedDuplicate,
    }
}

/// 관측을 활성 항목에 병합한다(없으면 만들고, 완료·격리됐으면 다시 연다). 큐 잠금 안의
/// 단일 연산이다. 결과와 journal 용 상태를 돌려주고, 항목이 활성이면 구동기를 보장한다.
pub(crate) async fn weekend_upsert(
    state: &Arc<EngineState>,
    symbol: &str,
    period: &str,
    incoming: &WeekendState,
    now: i64,
) -> (Submit, Value) {
    let key = weekend_key(&incoming.exchcd, symbol, period);
    #[cfg(test)]
    test_hooks::upsert_pause(&state.data_root).await;
    let merge = |existing: Option<&str>| {
        let existing = existing.and_then(WeekendState::parse);
        merge_weekend_state(existing.as_ref(), incoming).encode()
    };
    let result = crate::weekend_period_queue::upsert_merging(
        &state.data_root,
        weekend_template(&key, incoming, now),
        &merge,
        now,
    );
    match result {
        Ok(outcome) => {
            ensure_driver(state, &key);
            let item = crate::weekend_period_queue::item_copy(&state.data_root, &key)
                .ok()
                .flatten();
            (
                upsert_submit(outcome),
                json!({
                    "state": "queued",
                    "upsert": format!("{outcome:?}").to_ascii_lowercase(),
                    "bucket_id": key.bucket_id,
                    "venue": key.venue,
                    "window": item
                        .as_ref()
                        .and_then(|item| WeekendState::parse(&item.eligibility_snapshot))
                        .map(|s| json!({"from": s.from, "to": s.to, "obligations": s.obligations.len(), "revision": s.revision})),
                }),
            )
        }
        Err(error) => (
            Submit::SuppressedDuplicate,
            json!({"state": "weekend_queue_failed", "bucket_id": key.bucket_id, "error": error.to_string()}),
        ),
    }
}

// 프로세스 안의 구동기(항목당 하나). 잠금 순서: DRIVERS → 큐(역방향 중첩 없음).
static DRIVERS: std::sync::LazyLock<Mutex<HashSet<String>>> =
    std::sync::LazyLock::new(|| Mutex::new(HashSet::new()));

fn driver_id(key: &crate::weekend_period_queue::PeriodQueueKey) -> String {
    format!(
        "{}|{}|{}|{}",
        key.venue, key.symbol, key.period, key.bucket_id
    )
}

fn item_active(data_root: &str, key: &crate::weekend_period_queue::PeriodQueueKey) -> bool {
    matches!(
        crate::weekend_period_queue::item_copy(data_root, key),
        Ok(Some(item)) if item.state == crate::weekend_period_queue::PeriodQueueState::Queued
    )
}

/// 활성 항목에 구동기가 없으면 띄운다.
fn ensure_driver(state: &Arc<EngineState>, key: &crate::weekend_period_queue::PeriodQueueKey) {
    #[cfg(test)]
    if !test_hooks::live(&state.data_root) {
        return;
    }
    let mut drivers = DRIVERS.lock().unwrap_or_else(|e| e.into_inner());
    if item_active(&state.data_root, key) && drivers.insert(driver_id(key)) {
        tokio::spawn(drive_weekend(state.clone(), key.clone()));
    }
}

/// 구동기 한 박자의 결과.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum WeekendTick {
    /// 이 시각 이후 다시 본다.
    Wait(i64),
    /// 바로 다음 박자를 돈다(실행 뒤 같은 항목이 다시 Queued).
    Next,
    /// 항목이 활성이 아니다(완료·격리·없음).
    Done,
}

/// 실행 뒤 잠금 안 판정 결과.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Finalized {
    Completed,
    /// 성공했지만 실행 중 병합이 남았다 — 같은 항목을 곧바로 다시 Queued.
    Requeued,
    /// Unresolved: retry under the existing attempt budget and broker pacing.
    Retry,
    Isolated,
}

fn journal_weekend(
    state: &Arc<EngineState>,
    key: &crate::weekend_period_queue::PeriodQueueKey,
    event: &str,
    body: Value,
) {
    let mut entry = json!({
        "contract": JOURNAL_CONTRACT,
        "event": event,
        "recorded_at": rfc3339(chrono::Utc::now().timestamp()),
        "symbol": key.symbol,
        "venue": key.venue,
        "period": key.period,
    });
    if let (Some(entry), Some(body)) = (entry.as_object_mut(), body.as_object()) {
        for (k, v) in body {
            entry.insert(k.clone(), v.clone());
        }
    }
    let _ = append_journal(&state.data_root, &entry);
}

/// 항목을 잠금 안에서 격리하고 남은 의무를 명시적 미해결로 journal 에 남긴다.
fn isolate_weekend(
    state: &Arc<EngineState>,
    key: &crate::weekend_period_queue::PeriodQueueKey,
    now: i64,
    reason: &str,
) {
    let mut remaining = Vec::new();
    let _ = crate::weekend_period_queue::update_item_locked(&state.data_root, key, &mut |item| {
        if item.state != crate::weekend_period_queue::PeriodQueueState::Queued {
            return false;
        }
        remaining = WeekendState::parse(&item.eligibility_snapshot)
            .map(|s| s.obligations)
            .unwrap_or_default();
        item.state = crate::weekend_period_queue::PeriodQueueState::Isolated;
        item.isolated = true;
        item.isolated_at = Some(now);
        item.failed_at = Some(now);
        item.failure_count = item.failure_count.saturating_add(1);
        item.reason = Some(reason.to_string());
        true
    });
    journal_weekend(
        state,
        key,
        "weekend_isolated",
        json!({"reason": reason, "unresolved": remaining}),
    );
}

/// 실행 뒤 잠금 안에서 처리 결과와 현재 의무를 비교해 전이한다.
pub(crate) fn finalize_weekend(
    data_root: &str,
    key: &crate::weekend_period_queue::PeriodQueueKey,
    ran: &WeekendState,
    report: &RecollectReport,
    spec: &RecollectSpec,
    now: i64,
) -> Finalized {
    let succeeded = report.succeeded();
    let unresolved: HashSet<i64> = report
        .unresolved_obligations(spec)
        .iter()
        .map(|o| o.key)
        .collect();
    // 실행 시작 때 알던 의무 중 이번 실행이 해결한 것(지문 포함 신원).
    let resolved_known: HashSet<(i64, String)> = ran
        .obligations
        .iter()
        .filter(|o| !unresolved.contains(&o.key))
        .map(|o| (o.key, o.fingerprint.clone()))
        .collect();
    // 실제로 재조회·검증한 값의 지문 — 실행 중 합류한 의무는 이것과 같을 때만 해결이다.
    let verified: HashMap<i64, String> = report.verified.iter().cloned().collect();
    let mut outcome = Finalized::Completed;
    let _ = crate::weekend_period_queue::update_item_locked(data_root, key, &mut |item| {
        let Some(mut current) = WeekendState::parse(&item.eligibility_snapshot) else {
            return false;
        };
        current.obligations.retain(|o| {
            let known = resolved_known.contains(&(o.key, o.fingerprint.clone()));
            let exact = verified.get(&o.key) == Some(&o.fingerprint);
            !(known || exact)
        });
        let window_covered = ran.from <= current.from && current.to <= ran.to;
        outcome = if succeeded {
            if current.obligations.is_empty() && window_covered {
                Finalized::Completed
            } else {
                Finalized::Requeued
            }
        } else if item.attempts.saturating_add(1) >= WEEKEND_MAX_ATTEMPTS {
            Finalized::Isolated
        } else {
            Finalized::Retry
        };
        match outcome {
            Finalized::Completed => {
                item.state = crate::weekend_period_queue::PeriodQueueState::Completed;
                item.committed_at = Some(now);
                item.reason = None;
            }
            Finalized::Requeued => {
                // 실행 중 병합분 — 같은 창 안에서 곧바로 다시 실행한다.
                item.next_attempt_at = now;
                item.attempts = 0;
                item.reason = Some("uc3_reconcile_merged_during_run".into());
            }
            Finalized::Retry => {
                item.attempts = item.attempts.saturating_add(1);
                item.retry_count = item.retry_count.saturating_add(1);
                item.failure_count = item.failure_count.saturating_add(1);
                item.failed_at = Some(now);
                item.next_attempt_at = now;
                item.reason = Some("uc3_reconcile_unresolved".into());
            }
            Finalized::Isolated => {
                item.attempts = item.attempts.saturating_add(1);
                item.state = crate::weekend_period_queue::PeriodQueueState::Isolated;
                item.isolated = true;
                item.isolated_at = Some(now);
                item.failed_at = Some(now);
                item.failure_count = item.failure_count.saturating_add(1);
                item.reason = Some("uc3_reconcile_attempts_exhausted".into());
            }
        }
        item.eligibility_snapshot = current.encode();
        true
    });
    outcome
}

/// 구동기 한 박자(시각 주입 가능 — 운영은 [`drive_weekend`]).
pub(crate) async fn weekend_tick(
    state: &Arc<EngineState>,
    key: &crate::weekend_period_queue::PeriodQueueKey,
    now: i64,
) -> WeekendTick {
    use crate::candle_store::collection_gate as gate;
    let Ok(_recollection) = gate::enter_named_writer(&state.data_root, "chart_reconcile") else {
        return WeekendTick::Done;
    };
    let Ok(Some(item)) = crate::weekend_period_queue::item_copy(&state.data_root, key) else {
        return WeekendTick::Done;
    };
    if item.state != crate::weekend_period_queue::PeriodQueueState::Queued {
        return WeekendTick::Done;
    }
    let Some(ran) = WeekendState::parse(&item.eligibility_snapshot) else {
        isolate_weekend(state, key, now, "uc3_reconcile_unreadable_snapshot");
        return WeekendTick::Done;
    };
    let Some(ls) = state.ls_auth.as_ref() else {
        isolate_weekend(state, key, now, "uc3_reconcile_gave_up: ls_unavailable");
        return WeekendTick::Done;
    };
    // 큐에 들어간 뒤 수집 대상에서 빠졌으면 재시도 소진이 아니라 그 사유로 닫는다.
    if let Some(reason) = not_collected(state, &key.symbol) {
        isolate_weekend(state, key, now, &format!("uc3_reconcile_{reason}"));
        return WeekendTick::Done;
    }
    if crate::candle_store::collection_gate::paused(&state.data_root) {
        return WeekendTick::Wait(now + 30);
    }
    let capability = tokio::select! {
        _ = gate::wait_for_shutdown(&state.data_root) => return WeekendTick::Done,
        capability = ls.weekend_transport_capability() => capability,
    };
    let admission = match crate::weekend_period_queue::admit_existing_at(
        &state.data_root,
        key,
        capability,
        now,
    ) {
        Ok(admission) => admission,
        Err(error) => {
            let text = error.to_string();
            if text.contains("weekend_period_queue_not_due") {
                return WeekendTick::Wait(item.next_attempt_at.max(now + 30));
            }
            isolate_weekend(state, key, now, &format!("uc3_reconcile_gave_up: {text}"));
            return WeekendTick::Done;
        }
    };
    let spec = RecollectSpec {
        symbol: key.symbol.clone(),
        exchcd: ran.exchcd.clone(),
        period: key.period.clone(),
        from: ran.from.clone(),
        to: ran.to.clone(),
        obligations: ran.obligations.clone(),
        store_only: ran.store_only.clone(),
        execution_window: admission.as_ref().map(|a| a.transport_window()),
    };
    let report = recollect(state, &spec, now).await;
    let _ = append_journal(
        &state.data_root,
        &recollection_entry(
            &key.symbol,
            &ran.exchcd,
            &key.period,
            &ran.comparison_id,
            &report,
        ),
    );
    #[cfg(test)]
    test_hooks::finalize_pause(&state.data_root).await;
    match finalize_weekend(&state.data_root, key, &ran, &report, &spec, now) {
        Finalized::Completed => WeekendTick::Done,
        Finalized::Isolated => {
            let remaining = crate::weekend_period_queue::item_copy(&state.data_root, key)
                .ok()
                .flatten()
                .and_then(|item| WeekendState::parse(&item.eligibility_snapshot))
                .map(|s| s.obligations)
                .unwrap_or_default();
            journal_weekend(
                state,
                key,
                "weekend_isolated",
                json!({"reason": "uc3_reconcile_attempts_exhausted", "unresolved": remaining}),
            );
            WeekendTick::Done
        }
        Finalized::Requeued | Finalized::Retry => WeekendTick::Next,
    }
}

/// 운영 구동기. 항목이 활성이 아니게 되면, DRIVERS 잠금 아래에서 한 번 더 확인하고 끝난다
/// (그 사이 다시 열린 항목에 구동기가 없어지는 경합 방지).
pub(crate) async fn drive_weekend(
    state: Arc<EngineState>,
    key: crate::weekend_period_queue::PeriodQueueKey,
) {
    use crate::candle_store::collection_gate as gate;
    while !gate::is_shutting_down(&state.data_root) {
        let now = chrono::Utc::now().timestamp();
        match weekend_tick(&state, &key, now).await {
            WeekendTick::Wait(at) => {
                let secs = (at - now).clamp(30, 8 * 86_400) as u64;
                tokio::select! {
                    _ = gate::wait_for_shutdown(&state.data_root) => break,
                    _ = tokio::time::sleep(std::time::Duration::from_secs(secs)) => {}
                }
            }
            WeekendTick::Next => {}
            WeekendTick::Done => {
                let mut drivers = DRIVERS.lock().unwrap_or_else(|e| e.into_inner());
                if !item_active(&state.data_root, &key) {
                    drivers.remove(&driver_id(&key));
                    return;
                }
            }
        }
    }
}

/// 수리 6 까지의 세대 키 payload(이관 전용).
#[derive(serde::Deserialize)]
struct LegacyWeekendPayload {
    comparison_id: String,
    obligations: Vec<Obligation>,
    store_only: Vec<(i64, String)>,
    #[serde(default)]
    floor: String,
    #[serde(default)]
    followup: Option<LegacyFollowUp>,
}

#[derive(serde::Deserialize)]
struct LegacyFollowUp {
    from: String,
    to: String,
    obligations: Vec<Obligation>,
}

fn legacy_state(item: &crate::weekend_period_queue::PeriodQueueItem) -> Option<WeekendState> {
    let rest = item.key.bucket_id.strip_prefix(LEGACY_BUCKET_PREFIX)?;
    let range = rest.split_once(':').map_or(rest, |(range, _)| range);
    let (from, to) = range.split_once('-')?;
    let payload: LegacyWeekendPayload = serde_json::from_str(&item.eligibility_snapshot).ok()?;
    let mut state = WeekendState {
        schema: WEEKEND_SCHEMA,
        exchcd: item.execution_cursor.clone(),
        from: from.to_string(),
        to: to.to_string(),
        floor: if payload.floor.is_empty() {
            from.to_string()
        } else {
            payload.floor
        },
        obligations: payload.obligations,
        store_only: payload.store_only,
        revision: 0,
        comparison_id: payload.comparison_id,
    };
    if let Some(followup) = payload.followup {
        state.from = state.from.min(followup.from);
        state.to = state.to.max(followup.to);
        merge_obligations(&mut state.obligations, followup.obligations);
    }
    Some(state)
}

/// 재기동 복구: UC-3 활성 항목마다 구동기를 띄운다. 과거 세대 키 항목은 (종목·주기)의
/// 단일 항목으로 병합 이관하고 원래 항목은 이관 사유로 격리한다. 읽을 수 없는 항목은 격리.
pub(crate) fn resume_weekend_intents(state: &Arc<EngineState>) -> usize {
    let items = match crate::weekend_period_queue::queued_items_from_source(
        &state.data_root,
        WEEKEND_SOURCE,
    ) {
        Ok(items) => items,
        Err(error) => {
            tracing::warn!("uc3 weekend queue 재개 실패: {error:#}");
            return 0;
        }
    };
    let now = chrono::Utc::now().timestamp();
    let mut keys: Vec<crate::weekend_period_queue::PeriodQueueKey> = Vec::new();
    for item in &items {
        if item.key.bucket_id == WEEKEND_BUCKET {
            if WeekendState::parse(&item.eligibility_snapshot).is_none() {
                isolate_weekend(state, &item.key, now, "uc3_reconcile_unreadable_snapshot");
                continue;
            }
            if !keys.contains(&item.key) {
                keys.push(item.key.clone());
            }
            continue;
        }
        // 과거 세대 형식 → 단일 항목으로 이관.
        match legacy_state(item) {
            Some(legacy) => {
                let key = weekend_key(&legacy.exchcd, &item.key.symbol, &item.key.period);
                let merge = |existing: Option<&str>| {
                    let existing = existing.and_then(WeekendState::parse);
                    merge_weekend_state(existing.as_ref(), &legacy).encode()
                };
                match crate::weekend_period_queue::upsert_merging(
                    &state.data_root,
                    weekend_template(&key, &legacy, item.due_at),
                    &merge,
                    item.due_at,
                ) {
                    Ok(_) => {
                        isolate_weekend(
                            state,
                            &item.key,
                            now,
                            "uc3_reconcile_migrated_to_single_item",
                        );
                        if !keys.contains(&key) {
                            keys.push(key);
                        }
                    }
                    Err(error) => tracing::warn!("uc3 weekend 이관 실패: {error:#}"),
                }
            }
            None => isolate_weekend(state, &item.key, now, "uc3_reconcile_unreadable_snapshot"),
        }
    }
    let mut resumed = 0;
    for key in keys {
        if item_active(&state.data_root, &key) {
            ensure_driver(state, &key);
            resumed += 1;
        }
    }
    resumed
}

// --- 진입점 ---------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub(crate) struct Report {
    pub skipped: Option<String>,
    pub deduplicated: bool,
    pub period: String,
    pub comparison: Option<Comparison>,
    pub decision: Option<Decision>,
    pub submit: Option<Submit>,
    /// W/M/Y 주말 창 큐 상태(실제로 큐에 넣은 결과).
    pub weekend: Option<Value>,
    pub recollections: Vec<RecollectReport>,
    pub journal_error: Option<String>,
}

/// 차트 라우트의 호출점. 응답을 막지 않도록 별도 task 로 넘긴다.
pub(crate) fn dispatch(state: &Arc<EngineState>, obs: Observation) {
    #[cfg(test)]
    if !test_hooks::live(&state.data_root) {
        test_hooks::record(&state.data_root, obs);
        return;
    }
    let state = state.clone();
    tokio::spawn(async move {
        let report = observe_now(state, obs).await;
        if let Some(error) = report.journal_error {
            tracing::warn!("us chart reconcile journal 실패: {error}");
        }
    });
}

/// 비교 → journal → (필요 시) 재수집까지 한 번에. 테스트와 `dispatch` 가 같은 경로를 쓴다.
pub(crate) async fn observe_now(state: Arc<EngineState>, obs: Observation) -> Report {
    // 재시도 대기는 재수집이 끝난 시점부터 센다. 기준은 관측 시계(`obs.now`)에 이 호출의
    // 경과 시간을 더한 값 — 운영에서는 벽시계와 같고, 시험의 고정 시각 주입과도 일관된다.
    let started = std::time::Instant::now();
    let mut report = Report::default();
    let root = state.data_root.clone();
    // PLAN-v0.3 §2-7: 수집 대상 밖·휴지통 종목은 대조·재수집하지 않는다(사유를 남기고 건너뜀).
    if let Some(reason) = not_collected(&state, &obs.symbol) {
        report.skipped = Some(reason);
        return report;
    }
    let Some(period) = crate::us_candle_store::backing_period(&root, &obs.symbol, &obs.timeframe)
    else {
        report.skipped = Some("no_backing_period".into());
        return report;
    };
    report.period = period.clone();
    let requested = crate::candle_store::minute_ncnt(&obs.timeframe)
        .map(|n| format!("{n}m"))
        .unwrap_or_else(|| obs.timeframe.trim().to_ascii_uppercase());
    if requested != period {
        report.skipped = Some("period_not_native".into());
        return report;
    }
    if let Some(api) = &obs.api {
        if api.parse_errors > 0 {
            report.skipped = Some("api_parse_errors".into());
            return report;
        }
    }
    if obs.api.is_none() && obs.store_error.is_none() {
        report.skipped = Some("nothing_to_compare".into());
        return report;
    }
    let calendar = TradingCalendar::load(&root);
    let settled = calendar.latest_settled_for_period(&period, obs.now);
    let window = match (&obs.api, settled) {
        (Some(api), Some(settled)) => api_window(api, &period, obs.now, settled),
        _ => ApiWindow::default(),
    };
    let store_last =
        crate::us_candle_store::coverage(&root, &period, &obs.symbol).map(|(_, to)| to);
    let generation = store_generation(&root, &period, &obs.symbol);
    let key = intent_key(&obs.symbol, &period);
    let pre = sha(format!(
        "pre|{key}|{generation}|{:?}|{:?}|{:?}",
        obs.store_error,
        window.range,
        window
            .bars
            .iter()
            .map(|b| (b.key, b.open, b.high, b.low, b.close, b.volume))
            .collect::<Vec<_>>()
    )
    .as_bytes());
    let pre_key = format!("pre|{key}");
    match memo_get(&pre_key) {
        // 같은 입력이고 남은 조치가 없으면 다시 읽지 않는다.
        Some((prior, false)) if prior == pre => {
            report.deduplicated = true;
            return report;
        }
        // 같은 입력이지만 조치가 남았다 — 재시도 자격은 intent 레지스트리가 정한다.
        Some((prior, true)) if prior == pre => {
            if let Some(blocked) = intent_gate(&key, obs.now) {
                report.deduplicated = true;
                report.submit = Some(blocked);
                return report;
            }
        }
        _ => {}
    }
    let (store_rows, cmp) = {
        let (root2, period2, symbol2, range, error) = (
            root.clone(),
            period.clone(),
            obs.symbol.clone(),
            window.range.clone(),
            obs.store_error.clone(),
        );
        let read = tokio::task::spawn_blocking(move || match (error, range) {
            (Some(error), _) => Err(error),
            (None, Some((from, to))) => read_store_window(&root2, &period2, &symbol2, &from, &to),
            (None, None) => Ok(vec![]),
        })
        .await
        .unwrap_or_else(|error| Err(format!("store_read_error: {error}")));
        let rows = read.as_ref().map(Vec::len).unwrap_or_default();
        let cmp = classify(
            &window,
            read.as_deref().map_err(String::as_str),
            store_last.as_deref(),
        );
        (rows, cmp)
    };
    let cap_days = if is_minute(&period) {
        minute_cap_days()
    } else {
        daily_cap_days()
    };
    let decision = plan(&cmp, store_last.as_deref(), &calendar, settled, cap_days);
    report.comparison = Some(cmp.clone());
    report.decision = Some(decision.clone());
    let actionable = matches!(decision, Decision::Recollect { .. });
    // 조치가 필요한 입력은 성공이 확인될 때까지 "조치 남음"으로 둔다(아래에서 갱신).
    memo_put(&pre_key, &pre, actionable);
    let clean = cmp.outcome == "compared" && cmp.findings.is_empty();
    if clean {
        return report;
    }
    let fingerprint = sha(format!(
        "post|{key}|{generation}|{}|{:?}",
        cmp.outcome,
        cmp.findings
            .iter()
            .map(|f| {
                let values = |bar: &Option<Bar>| {
                    bar.as_ref()
                        .map(|b| (b.open, b.high, b.low, b.close, b.volume))
                };
                (
                    f.kind,
                    f.key,
                    f.fields.clone(),
                    f.reason.clone(),
                    values(&f.api),
                    values(&f.store),
                )
            })
            .collect::<Vec<_>>()
    )
    .as_bytes());
    let post_key = format!("post|{key}");
    let seen_post = memo_get(&post_key).is_some_and(|(prior, _)| prior == fingerprint);
    memo_put(&post_key, &fingerprint, actionable);
    // 상한 밖 의무는 재수집 의무에 넣지 않는다(comparison journal 의
    // `beyond_cap_obligations`·`beyond_cap_unrepaired` 로만 남김 — `write_comparison`).
    let (obligations, _beyond_cap) = match &decision {
        Decision::Recollect { from, .. } => split_by_floor(cmp.obligations(), from),
        _ => (cmp.obligations(), vec![]),
    };
    let floor = settled
        .map(|end| fmt_date(cap_floor(&calendar, end, cap_days)))
        .unwrap_or_default();
    let id = sha(format!("{fingerprint}|{}", obs.now).as_bytes());
    // W/M/Y: 종목·주기당 활성 큐 항목 하나에 큐 잠금 안에서 병합한다(세대 없음).
    let weekend = match &decision {
        Decision::Recollect { from, to, .. } if is_period_bucket(&period) => {
            let incoming = WeekendState {
                schema: WEEKEND_SCHEMA,
                exchcd: obs.exchcd.clone(),
                from: from.clone(),
                to: to.clone(),
                floor: floor.clone(),
                obligations: obligations.clone(),
                store_only: cmp.store_only_pairs(),
                revision: 0,
                comparison_id: id.clone(),
            };
            Some(weekend_upsert(&state, &obs.symbol, &period, &incoming, obs.now).await)
        }
        _ => None,
    };
    let submit_result = match (&decision, &weekend) {
        (_, Some((outcome, _))) => Some(outcome.clone()),
        (Decision::Recollect { from, to, .. }, None) => Some(submit(
            &key,
            (from.clone(), to.clone()),
            &obligations,
            &floor,
            obs.now,
        )),
        _ => None,
    };
    report.submit = submit_result.clone();
    let submitted = matches!(
        submit_result,
        Some(Submit::Submitted | Submit::MergedFollowup)
    ) && weekend.is_some()
        || submit_result == Some(Submit::Submitted);
    // journal 은 새 관측이거나 실제 (재)제출일 때만 쓴다 — 재시도 자격과 분리된 중복 억제.
    if seen_post && !submitted {
        report.deduplicated = true;
        return report;
    }
    let Decision::Recollect { from, to, .. } = decision.clone() else {
        write_comparison(
            &root,
            &mut report,
            &obs,
            &period,
            &window,
            store_rows,
            &store_last,
            &cmp,
            &decision,
            submit_result.as_ref(),
            None,
            &id,
        );
        return report;
    };
    let base_spec = RecollectSpec {
        symbol: obs.symbol.clone(),
        exchcd: obs.exchcd.clone(),
        period: period.clone(),
        from,
        to,
        obligations,
        store_only: cmp.store_only_pairs(),
        execution_window: None,
    };
    if let Some((_, weekend)) = weekend {
        report.weekend = Some(weekend.clone());
        write_comparison(
            &root,
            &mut report,
            &obs,
            &period,
            &window,
            store_rows,
            &store_last,
            &cmp,
            &decision,
            submit_result.as_ref(),
            Some(weekend),
            &id,
        );
        let _ = base_spec;
        return report;
    }
    write_comparison(
        &root,
        &mut report,
        &obs,
        &period,
        &window,
        store_rows,
        &store_last,
        &cmp,
        &decision,
        submit_result.as_ref(),
        None,
        &id,
    );
    if !submitted {
        return report;
    }
    let mut spec = base_spec;
    while let Ok(_recollection) = crate::candle_store::collection_gate::enter_named_writer(&root, "chart_reconcile") {
        let result = recollect(&state, &spec, obs.now).await;
        if let Err(error) = append_journal(
            &root,
            &recollection_entry(&obs.symbol, &obs.exchcd, &period, &id, &result),
        ) {
            report.journal_error = Some(error.to_string());
        }
        let unresolved = result.unresolved_obligations(&spec);
        let done = result.succeeded();
        report.recollections.push(result);
        let finished_at = obs
            .now
            .saturating_add(i64::try_from(started.elapsed().as_secs()).unwrap_or(i64::MAX));
        match finish(&key, finished_at, unresolved) {
            Some(follow) => {
                journal_beyond_cap(&root, &spec, &id, &follow.beyond_cap, obs.now);
                spec.from = follow.window.0;
                spec.to = follow.window.1;
                spec.obligations = follow.obligations;
            }
            None => {
                if done {
                    memo_put(&pre_key, &pre, false);
                }
                break;
            }
        }
    }
    report
}

#[allow(clippy::too_many_arguments)]
fn write_comparison(
    root: &str,
    report: &mut Report,
    obs: &Observation,
    period: &str,
    window: &ApiWindow,
    store_rows: usize,
    store_last: &Option<String>,
    cmp: &Comparison,
    decision: &Decision,
    submit: Option<&Submit>,
    weekend: Option<Value>,
    id: &str,
) {
    let mut entry = comparison_entry(
        obs,
        period,
        obs.api.as_ref(),
        window,
        store_rows,
        store_last.as_deref(),
        cmp,
        decision,
        submit,
        id,
    );
    let (obligations, beyond_cap) = match decision {
        Decision::Recollect { from, .. } => split_by_floor(cmp.obligations(), from),
        _ => (cmp.obligations(), vec![]),
    };
    entry["recollection"]["obligations"] = json!(obligations.len());
    entry["recollection"]["beyond_cap_obligations"] = json!(beyond_cap);
    if let Some(weekend) = weekend {
        entry["recollection"]["weekend"] = weekend;
    }
    if let Err(error) = append_journal(root, &entry) {
        report.journal_error = Some(error.to_string());
    }
}

#[cfg(test)]
pub(crate) mod test_hooks {
    use super::Observation;
    use std::collections::{HashMap, HashSet};
    use std::sync::Mutex;

    static LIVE: std::sync::LazyLock<Mutex<HashSet<String>>> =
        std::sync::LazyLock::new(|| Mutex::new(HashSet::new()));
    static RECORDED: std::sync::LazyLock<Mutex<HashMap<String, Vec<Observation>>>> =
        std::sync::LazyLock::new(|| Mutex::new(HashMap::new()));

    /// 이 data_root 에서는 운영과 같이 task 로 실행한다(그 밖의 테스트는 기록만 한다 —
    /// 무관한 라우트 테스트가 배경 LS 호출을 만들지 않게).
    pub(crate) fn set_live(root: &str) {
        LIVE.lock().unwrap().insert(root.to_string());
    }
    pub(crate) fn live(root: &str) -> bool {
        LIVE.lock().unwrap().contains(root)
    }
    pub(crate) fn record(root: &str, obs: Observation) {
        RECORDED
            .lock()
            .unwrap()
            .entry(root.to_string())
            .or_default()
            .push(obs);
    }
    pub(crate) fn take(root: &str) -> Vec<Observation> {
        RECORDED.lock().unwrap().remove(root).unwrap_or_default()
    }

    type Pause = std::sync::Arc<(tokio::sync::Notify, tokio::sync::Semaphore)>;
    static PAUSES: std::sync::LazyLock<Mutex<HashMap<(String, String), Pause>>> =
        std::sync::LazyLock::new(|| Mutex::new(HashMap::new()));

    /// 이 data_root 의 다음 `point` 통과를 한 번 멈춘다(경합 재현용).
    fn arm(point: &str, root: &str) -> Pause {
        let pause: Pause =
            std::sync::Arc::new((tokio::sync::Notify::new(), tokio::sync::Semaphore::new(0)));
        PAUSES
            .lock()
            .unwrap()
            .insert((point.to_string(), root.to_string()), pause.clone());
        pause
    }
    async fn point(point: &str, root: &str) {
        let pause = PAUSES
            .lock()
            .unwrap()
            .remove(&(point.to_string(), root.to_string()));
        if let Some(pause) = pause {
            pause.0.notify_one();
            let _permit = pause.1.acquire().await;
        }
    }
    /// 차트 조회를 캐시 게시 직전에 멈춘다.
    pub(crate) fn arm_publish_pause(root: &str) -> Pause {
        arm("publish", root)
    }
    pub(crate) async fn publish_pause(root: &str) {
        point("publish", root).await
    }
    /// 관측의 주말 큐 병합(upsert)을 큐 호출 직전에 멈춘다.
    pub(crate) fn arm_upsert_pause(root: &str) -> Pause {
        arm("upsert", root)
    }
    pub(crate) async fn upsert_pause(root: &str) {
        point("upsert", root).await
    }
    /// 주말 재수집 실행 뒤, 잠금 안 판정(finalize) 직전에 멈춘다(실행 중 합류 재현).
    pub(crate) fn arm_finalize_pause(root: &str) -> Pause {
        arm("finalize", root)
    }
    pub(crate) async fn finalize_pause(root: &str) {
        point("finalize", root).await
    }

    static READER_ERRORS: std::sync::LazyLock<Mutex<HashSet<String>>> =
        std::sync::LazyLock::new(|| Mutex::new(HashSet::new()));

    /// 이 data_root 의 교정 뒤 proven 재조회를 실패시킨다(검증 실패 판정 회귀용).
    pub(crate) fn force_reader_error(root: &str, on: bool) {
        let mut roots = READER_ERRORS.lock().unwrap();
        if on {
            roots.insert(root.to_string());
        } else {
            roots.remove(root);
        }
    }
    pub(crate) fn forced_reader_error(root: &str) -> Option<String> {
        READER_ERRORS
            .lock()
            .unwrap()
            .contains(root)
            .then(|| "historical_data_unavailable: forced by test".to_string())
    }
}

#[cfg(test)]
#[path = "us_chart_reconcile/tests.rs"]
mod tests;
