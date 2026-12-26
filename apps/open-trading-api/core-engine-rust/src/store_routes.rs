//! Candle/investor-flow store route handlers — `/api/candles/*` 백필·업데이트·
//! 읽기와 `/api/investor-flow/*`(t1702 일별 축적) 백필·업데이트 킥오프/상태
//! 엔드포인트. P4b 결론: 확정 과거는 파일 스토어에서만 읽고 KRX miss/range
//! 부족은 E1 typed backfill request로 남긴다. 읽기 핸들러에서 `t8451`을 직접
//! 부르는 설계는 요청 지연과 single-writer 경계를 함께 깨므로 기각했다. 오늘
//! 미확정 `t8451`/`t8452` leg는 명시적 `include_today` 인터페이스로 격리한다.
//! P4d 결론: 지수 UI도 `/api/candles/history/*`의 같은 store-only 경계를 쓴다.
//! 종전 `/api/ls/index-*` 동기 프록시는 E3 이후 남은 우회였으므로 제거했다.
//! V1b는 `to` 표시 상한과 `required_end` 완전성 경계를 분리한다. 게이트웨이가
//! 휴장 반영 정본 캘린더로 확정한 최근 거래일은 후자에만 들어오므로 장중의
//! `to=오늘`이 거짓 store miss를 만들지 않고, 날짜 없는 분봉 요청도 동결된
//! 파일을 반드시 typed miss로 승격한다. 코어가 휴장일을 추측하는 안은 기각했다.
//! Phase A는 현재 버킷 권위를 서버에서 판정해 상태·기대 버킷·재시각·출처를 함께
//! 내보낸다. `SkippedByGuard`는 부재 증거가 아니므로 `missing_retryable`로 유지한다.
//! N0 결론: 응답은 선택 축 K/N/U와 live leg의 bars/no_row/skipped/error를 고정
//! enum으로 자술한다. unified 당일 레그의 U 확정 no-row/error를 K+N으로 대체하는
//! 안은 exact-axis 계약을 깨므로 기각했다.
//! U11 parses `window` from RawQuery; retain its serde wire name/type here without
//! a second reader, which could bypass the strict duplicate-parameter check.
//! N13-F1 gates the legacy `/api/candles` raw-store conversion behind the same
//! authority snapshot and canonical reader; unavailable proof is a typed 503.

use crate::us_master::UsMasterCollectQuery;
pub(crate) mod today;
#[cfg(test)]
mod today_tests;

use std::sync::Arc;

use axum::{
    extract::{Path, Query, RawQuery, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use chrono::{DateTime, Datelike};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::series_fetch::{
    fetch_ls_today_minute_candles, fetch_ls_unsettled_daily_candle, merge_store_and_live_daily,
    merge_store_and_live_minute, synthesize_unified_bar, synthesize_unified_minute_bar,
};
use crate::state::EngineState;
use crate::{candle_store, investor_flow_store, us_candle_store};

#[derive(Deserialize)]
pub(crate) struct HistoricalCandlesQuery {
    timeframe: Option<String>,
    from: Option<String>,
    to: Option<String>,
    required_end: Option<String>,
    limit: Option<usize>,
}

fn historical_asset(raw: &str) -> Option<crate::historical_reader::AssetClass> {
    use crate::historical_reader::AssetClass;

    match raw.trim().to_ascii_lowercase().as_str() {
        "equity_kr" => Some(AssetClass::EquityKr),
        "equity_us" => Some(AssetClass::EquityUs),
        "index_kr" => Some(AssetClass::IndexKr),
        "index_us" => Some(AssetClass::IndexUs),
        "derivative_kr" => Some(AssetClass::DerivativeKr),
        "derivative_overseas" => Some(AssetClass::DerivativeOverseas),
        "bond_security" => Some(AssetClass::BondSecurity),
        "bond_yield_indicator" => Some(AssetClass::BondYieldIndicator),
        _ => None,
    }
}

fn historical_bound(raw: Option<&str>) -> Result<Option<i64>, String> {
    let Some(value) = raw.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(None);
    };
    if value.len() == 8 && value.bytes().all(|byte| byte.is_ascii_digit()) {
        return chrono::NaiveDate::parse_from_str(value, "%Y%m%d")
            .ok()
            .and_then(|date| date.and_hms_opt(0, 0, 0))
            .map(|value| Some(value.and_utc().timestamp()))
            .ok_or_else(|| format!("invalid YYYYMMDD bound {value:?}"));
    }
    value
        .parse::<i64>()
        .ok()
        .filter(|value| *value > 0)
        .map(Some)
        .ok_or_else(|| format!("invalid positive epoch bound {value:?}"))
}

/// Provider-neutral historical reader for internal consumers. Missing or short
/// coverage creates the E1 durable request and returns a typed 503; it never
/// owns a broker client and never returns a partial range as if it were complete.
pub(crate) async fn historical_candles_read(
    State(state): State<Arc<EngineState>>,
    Path((asset, market, symbol)): Path<(String, String, String)>,
    Query(query): Query<HistoricalCandlesQuery>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    let asset_class = historical_asset(&asset).ok_or_else(|| {
        (
            StatusCode::BAD_REQUEST,
            Json(json!({"code": "unsupported_asset", "message": "unsupported historical asset"})),
        )
    })?;
    let timeframe = query
        .timeframe
        .as_deref()
        .map(crate::historical_reader::normalize_timeframe)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| {
            (
                StatusCode::BAD_REQUEST,
                Json(json!({"code": "missing_timeframe", "message": "timeframe is required"})),
            )
        })?;
    let required_start_ts = historical_bound(query.from.as_deref()).map_err(|message| {
        (
            StatusCode::BAD_REQUEST,
            Json(json!({"code": "invalid_from", "message": message})),
        )
    })?;
    let display_end_ts = historical_bound(query.to.as_deref()).map_err(|message| {
        (
            StatusCode::BAD_REQUEST,
            Json(json!({"code": "invalid_to", "message": message})),
        )
    })?;
    let required_end_ts = historical_bound(query.required_end.as_deref())
        .map_err(|message| {
            (
                StatusCode::BAD_REQUEST,
                Json(json!({"code": "invalid_required_end", "message": message})),
            )
        })?
        .or(display_end_ts);
    if required_start_ts
        .zip(display_end_ts)
        .is_some_and(|(from, to)| from > to)
        || required_start_ts
            .zip(required_end_ts)
            .is_some_and(|(from, to)| from > to)
    {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(json!({"code": "invalid_range", "message": "from must not exceed to"})),
        ));
    }

    let key = crate::historical_reader::HistoricalKey {
        asset: asset_class,
        market: market.trim().to_ascii_lowercase(),
        symbol: symbol.trim().to_ascii_uppercase(),
        timeframe: timeframe.clone(),
        physical_id: None,
        identity_map_revision: None,
    };
    // Keep the public error classes from the typed reader while binding a
    // successful response to the same physical generation as its cache proof.
    #[cfg(test)]
    let retry_limits = crate::historical_reader::retry_limits_for_blocking();
    let mut candles = tokio::task::spawn_blocking(move || {
        let load = move || -> Result<Vec<crate::candle::Candle>, (StatusCode, Json<Value>)> {
            key.store_path(&state.data_root)
                .map_err(historical_read_error_response)?;
            crate::candle_trash::require_visible(&state.data_root, key.asset.as_str(), &key.symbol)
                .map_err(historical_not_collected)?;
            let authority = crate::historical_reader::HistoricalAuthorityProof::capture(
                &state.data_root,
            )
            .map_err(|message| {
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(json!({"code": "historical_read_failed", "message": message})),
                )
            })?;
            let snapshot = crate::historical_reader::HistoricalReadSnapshot::new(authority);
            let mut reader_error = None;
            let loaded = state.historical_candles.load_required_http(
                &state.data_root,
                key.clone(),
                "history-api:raw",
                required_start_ts,
                required_end_ts,
                &snapshot,
                || {
                    crate::historical_reader::read_required_http(
                        &state.data_root,
                        key,
                        required_start_ts,
                        required_end_ts,
                        state.candle_ingestion.as_ref(),
                    )
                    .map_err(|error| {
                        let message = error.to_string();
                        reader_error = Some(error);
                        message
                    })
                },
            );
            match loaded {
                Ok(candles) => Ok(candles.to_vec()),
                Err(error) => {
                    if let crate::historical_reader::HistoricalCacheLoadError::TransientBusy(
                        reason,
                    ) = &error
                    {
                        return Err(historical_transient_busy_response(reason.clone()));
                    }
                    // The cache rechecks visibility; deletion can race the entry check.
                    if let crate::historical_reader::HistoricalCacheLoadError::Source(reason) =
                        &error
                    {
                        if matches!(reason.as_str(), "휴지통" | "휴지통 확인 불가") {
                            return Err(historical_not_collected(reason));
                        }
                    }
                    if let Some(reader_error) = reader_error {
                        return Err(historical_read_error_response(reader_error));
                    }
                    Err((
                        StatusCode::INTERNAL_SERVER_ERROR,
                        Json(
                            json!({"code": "historical_read_failed", "message": error.to_string()}),
                        ),
                    ))
                }
            }
        };
        #[cfg(test)]
        {
            retry_limits.apply(load)
        }
        #[cfg(not(test))]
        {
            load()
        }
    })
    .await
    .map_err(|error| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({"code": "historical_read_failed", "message": error.to_string()})),
        )
    })??;
    candles.retain(|candle| {
        required_start_ts.is_none_or(|from| candle.ts >= from)
            && display_end_ts.is_none_or(|to| candle.ts <= to)
    });
    let limit = query.limit.unwrap_or(5_000).clamp(1, 200_000);
    if candles.len() > limit {
        candles.drain(0..candles.len() - limit);
    }
    let data_as_of = candles.last().map(|candle| candle.ts);
    Ok(Json(json!({
        "source": "candle-store",
        "asset": asset_class.as_str(),
        "market": market.trim().to_ascii_lowercase(),
        "symbol": symbol.trim().to_ascii_uppercase(),
        "timeframe": timeframe,
        "data_as_of": data_as_of,
        "required_data_as_of": required_end_ts,
        "freshness": "fresh",
        "stale_reason": Value::Null,
        "count": candles.len(),
        "candles": candles,
    })))
}

fn historical_not_collected(reason: impl AsRef<str>) -> (StatusCode, Json<Value>) {
    (StatusCode::CONFLICT, Json(json!({"status": "not_collected", "reason": reason.as_ref()})))
}

fn historical_transient_busy_response(reason: impl Into<String>) -> (StatusCode, Json<Value>) {
    (
        StatusCode::SERVICE_UNAVAILABLE,
        Json(json!({
            "code": "storage_temporarily_busy",
            "message": reason.into(),
            "retryable": true,
        })),
    )
}

fn historical_read_error_response(
    error: crate::historical_reader::HistoricalReadError,
) -> (StatusCode, Json<Value>) {
    match error {
        crate::historical_reader::HistoricalReadError::StoreMiss(request) => (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({
                "code": "candle_store_miss",
                "message": "canonical candle-store coverage is unavailable",
                "request": request,
            })),
        ),
        // 입구 판정 거부: 결손은 그대로(fail-closed), 요청 없이 사유만 싣는다.
        crate::historical_reader::HistoricalReadError::RequestRejected(message)
            if crate::collection_targets::not_collected_in_message(&message).is_some() =>
        {
            historical_not_collected(
                crate::collection_targets::not_collected_in_message(&message).unwrap(),
            )
        }
        crate::historical_reader::HistoricalReadError::InvalidStore { reason, .. }
            if matches!(reason.as_str(), "휴지통" | "휴지통 확인 불가") =>
        {
            historical_not_collected(reason)
        }
        crate::historical_reader::HistoricalReadError::TransientBusy { reason, .. } => {
            historical_transient_busy_response(reason)
        }
        crate::historical_reader::HistoricalReadError::UnsafeComponent(value) => (
            StatusCode::BAD_REQUEST,
            Json(json!({
                "code": "unsafe_component",
                "message": format!("unsafe candle-store component {value:?}"),
            })),
        ),
        error => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({"code": "historical_read_failed", "message": error.to_string()})),
        ),
    }
}

#[derive(serde::Deserialize)]
pub(crate) struct BackfillStartQuery {
    periods: Option<String>,
    throttle_ms: Option<u64>,
    /// Comma-separated venues: krx|nxt|unified. Default for backfill = "krx,nxt".
    venue: Option<String>,
    /// `force=true` (backfill only): re-queue even keys checkpointed as
    /// completed/minute_settled within the requested venues×periods, so a stale
    /// hole (e.g. krx 1m frozen while the updater was starved) can be recovered
    /// by re-fetching the full range via t8452/t8451. Default false = resume
    /// behavior unchanged. Ignored by the update endpoint.
    force: Option<bool>,
}

/// Resolve the requested venues, defaulting to the given fallback when unspecified.
fn resolve_venues(raw: Option<&str>, default: &str) -> Vec<String> {
    candle_store::parse_venues(raw.filter(|s| !s.trim().is_empty()).unwrap_or(default))
}

/// 통합 수집 라우트의 시장 키 — `kr`/`us` 만 받는다(대소문자 무시, 공백 trim).
fn parse_ingest_market(raw: &str) -> Option<&'static str> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "kr" => Some("kr"),
        "us" => Some("us"),
        _ => None,
    }
}

fn unsupported_market() -> Response {
    (
        StatusCode::BAD_REQUEST,
        Json(json!({"error": "unsupported market"})),
    )
        .into_response()
}

fn query_from_raw<T: serde::de::DeserializeOwned>(raw: Option<String>) -> Result<Query<T>, Response> {
    let uri: axum::http::Uri = format!("/?{}", raw.unwrap_or_default())
        .parse()
        .map_err(|_| (StatusCode::BAD_REQUEST, "invalid query").into_response())?;
    Query::try_from_uri(&uri).map_err(|e| (StatusCode::BAD_REQUEST, e.to_string()).into_response())
}

#[derive(Clone, Copy)]
enum MarketJobKind {
    Backfill,
    Update,
}

async fn market_job_start(
    state: State<Arc<EngineState>>,
    market: String,
    raw: Option<String>,
    kind: MarketJobKind,
) -> Response {
    match (parse_ingest_market(&market), kind) {
        (Some("kr"), MarketJobKind::Backfill) => match query_from_raw::<BackfillStartQuery>(raw) {
            Ok(q) => candle_backfill_start(state, q).await.into_response(),
            Err(e) => e,
        },
        (Some("kr"), MarketJobKind::Update) => match query_from_raw::<BackfillStartQuery>(raw) {
            Ok(q) => candle_update_start(state, q).await.into_response(),
            Err(e) => e,
        },
        (Some(_), MarketJobKind::Backfill) => match query_from_raw::<UsBackfillStartQuery>(raw) {
            Ok(q) => us_candle_backfill_start(state, q).await.into_response(),
            Err(e) => e,
        },
        (Some(_), MarketJobKind::Update) => match query_from_raw::<UsRunQuery>(raw) {
            Ok(q) => us_candle_update_start(state, q).await.into_response(),
            Err(e) => e,
        },
        (None, _) => unsupported_market(),
    }
}

/// POST /api/candles/markets/:market/backfill/start — 기존 국장/미장 핸들러로 위임.
pub(crate) async fn market_backfill_start(
    state: State<Arc<EngineState>>,
    Path(market): Path<String>,
    RawQuery(raw): RawQuery,
) -> Response {
    market_job_start(state, market, raw, MarketJobKind::Backfill).await
}

/// GET /api/candles/markets/:market/backfill/status
pub(crate) async fn market_backfill_status(
    state: State<Arc<EngineState>>,
    Path(market): Path<String>,
) -> Response {
    match parse_ingest_market(&market) {
        Some("kr") => candle_backfill_status(state).await.into_response(),
        Some(_) => us_candle_backfill_status(state).await.into_response(),
        None => unsupported_market(),
    }
}

/// POST /api/candles/markets/:market/update
pub(crate) async fn market_update_start(
    state: State<Arc<EngineState>>,
    Path(market): Path<String>,
    RawQuery(raw): RawQuery,
) -> Response {
    market_job_start(state, market, raw, MarketJobKind::Update).await
}

/// GET /api/candles/markets/:market/update/status
///
/// `?summary=1` serves a lightweight projection containing only the scalar
/// metadata fields (never the huge coordinate/alert/failure maps) so the
/// gateway's runs-status summary stays small and fast even with a 115 MiB
/// `_update.json`.
pub(crate) async fn market_update_status(
    state: State<Arc<EngineState>>,
    Path(market): Path<String>,
    RawQuery(raw): RawQuery,
) -> Response {
    let summary = update_status_summary_requested(raw.as_deref());
    match parse_ingest_market(&market) {
        Some("kr") if summary => Json(kr_update_summary(&state.data_root).await).into_response(),
        Some("kr") => candle_update_status(state).await.into_response(),
        Some(_) if summary => Json(us_update_summary(&state.data_root).await).into_response(),
        Some(_) => us_candle_update_status(state).await.into_response(),
        None => unsupported_market(),
    }
}

fn update_status_summary_requested(raw: Option<&str>) -> bool {
    raw.is_some_and(|query| {
        query.split('&').any(|pair| {
            let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
            key == "summary" && (value == "1" || value == "true")
        })
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct UpdateSummaryStamp {
    len: u64,
    modified: Option<(u64, u32)>,
    #[cfg(unix)]
    inode: (u64, u64),
}

fn update_summary_stamp_from_metadata(metadata: &std::fs::Metadata) -> UpdateSummaryStamp {
    #[cfg(unix)]
    use std::os::unix::fs::MetadataExt;
    let modified = metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| (d.as_secs(), d.subsec_nanos()));
    UpdateSummaryStamp {
        len: metadata.len(),
        modified,
        #[cfg(unix)]
        inode: (metadata.dev(), metadata.ino()),
    }
}

fn update_summary_stamp(path: &std::path::Path) -> Option<UpdateSummaryStamp> {
    let metadata = std::fs::metadata(path).ok()?;
    Some(update_summary_stamp_from_metadata(&metadata))
}

/// Field-for-field superset of the scalar update-checkpoint fields across KR
/// `_update.json` and US `_us_update.json`. Unknown fields (notably the huge
/// `coordinates`, `alerts`, `failures`, `period_exhausted`, etc.) are skipped
/// by serde without heap allocation; there is intentionally no
/// `deny_unknown_fields`.
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
struct UpdateSummaryFile {
    running: bool,
    target_date: String,
    total: usize,
    legs_total: usize,
    done: usize,
    errors: usize,
    current: String,
    next_key: String,
    periods: Vec<String>,
    venues: Vec<String>,
    throttle_ms: u64,
    started_at: String,
    updated_at: String,
    finished_at: Option<String>,
    elapsed_seconds: i64,
    stopped_because: String,
    last_error: Option<String>,
    campaign_id: String,
    superseded_count: u64,
    legs_attempted: usize,
    cursor: String,
}

#[derive(Clone)]
struct UpdateSummaryCacheEntry {
    stamp: Option<UpdateSummaryStamp>,
    data: UpdateSummaryFile,
}

const UPDATE_SUMMARY_CACHE_CAPACITY: usize = 64;
static UPDATE_SUMMARY_CACHE: std::sync::LazyLock<
    std::sync::Mutex<std::collections::HashMap<std::path::PathBuf, UpdateSummaryCacheEntry>>,
> = std::sync::LazyLock::new(|| std::sync::Mutex::new(std::collections::HashMap::new()));
static UPDATE_SUMMARY_REFRESHING: std::sync::LazyLock<
    std::sync::Mutex<std::collections::HashSet<std::path::PathBuf>>,
> = std::sync::LazyLock::new(|| std::sync::Mutex::new(std::collections::HashSet::new()));

fn update_summary_path(market: &str, root: &str) -> std::path::PathBuf {
    let store = std::path::Path::new(root).join("candle-store");
    match market {
        "kr" => store.join("_update.json"),
        _ => store.join("_us_update.json"),
    }
}

fn parse_update_summary_file_with_stamp(
    path: &std::path::Path,
) -> Option<(Option<UpdateSummaryStamp>, UpdateSummaryFile)> {
    let file = match std::fs::File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Some((None, UpdateSummaryFile::default()))
        }
        Err(_) => return None,
    };
    let stamp = file
        .metadata()
        .ok()
        .map(|metadata| update_summary_stamp_from_metadata(&metadata));
    // Streaming reader: serde skips unknown large fields without buffering the
    // whole 115 MiB `_update.json` in memory.
    let data = serde_json::from_reader(std::io::BufReader::new(file)).ok()?;
    Some((stamp, data))
}

fn parse_update_summary_file(path: &std::path::Path) -> Option<UpdateSummaryFile> {
    parse_update_summary_file_with_stamp(path).map(|(_, data)| data)
}

fn store_update_summary_cache(
    path: std::path::PathBuf,
    stamp: Option<UpdateSummaryStamp>,
    data: UpdateSummaryFile,
) {
    let Ok(mut cache) = UPDATE_SUMMARY_CACHE.lock() else {
        return;
    };
    crate::util::LruCacheStore::insert_bounded(
        &mut cache,
        UPDATE_SUMMARY_CACHE_CAPACITY,
        path,
        UpdateSummaryCacheEntry { stamp, data },
    );
}

fn spawn_update_summary_refresh(path: std::path::PathBuf) {
    struct RefreshSlotGuard(std::path::PathBuf);
    impl Drop for RefreshSlotGuard {
        fn drop(&mut self) {
            if let Ok(mut refreshing) = UPDATE_SUMMARY_REFRESHING.lock() {
                refreshing.remove(&self.0);
            }
        }
    }
    let inserted = UPDATE_SUMMARY_REFRESHING
        .lock()
        .map(|mut set| set.insert(path.clone()))
        .unwrap_or(false);
    if !inserted {
        return;
    }
    let guard = RefreshSlotGuard(path.clone());
    tokio::spawn(async move {
        let _guard = guard;
        let p = path.clone();
        let parsed = tokio::task::spawn_blocking(move || {
            parse_update_summary_file_with_stamp(&p)
        })
        .await;
        if let Ok(Some((file_stamp, data))) = parsed {
            store_update_summary_cache(path, file_stamp, data);
        }
    });
}

async fn load_update_summary(market: &'static str, root: &str) -> UpdateSummaryFile {
    let path = update_summary_path(market, root);
    let stamp = update_summary_stamp(&path);
    let cached = UPDATE_SUMMARY_CACHE
        .lock()
        .ok()
        .and_then(|cache| cache.get(&path).cloned());
    if let Some(entry) = &cached {
        if entry.stamp == stamp {
            return entry.data.clone();
        }
        // Stale while revalidate: return the cached summary immediately while
        // one background task streams the changed file.
        spawn_update_summary_refresh(path.clone());
        return entry.data.clone();
    }
    let p = path.clone();
    let parsed = tokio::task::spawn_blocking(move || {
        let before = stamp;
        let data = parse_update_summary_file(&p);
        let after = update_summary_stamp(&p);
        if before == after {
            data
        } else {
            None
        }
    })
    .await
    .ok()
    .flatten();
    match parsed {
        Some(data) => {
            store_update_summary_cache(path, stamp, data.clone());
            data
        }
        None => {
            let p = update_summary_path(market, root);
            tokio::task::spawn_blocking(move || {
                parse_update_summary_file(&p).unwrap_or_default()
            })
            .await
            .unwrap_or_default()
        }
    }
}

async fn market_update_summary(market: &'static str, root: &str) -> Value {
    let data = load_update_summary(market, root).await;
    let task = if market == "kr" {
        crate::backfill_util::StartupTask::KrUpdate
    } else {
        crate::backfill_util::StartupTask::UsUpdate
    };
    let last_error = crate::backfill_util::memory_startup_error(root, task)
        .or_else(|| data.last_error.clone());
    let running = if market == "kr" {
        candle_store::update_is_running()
    } else {
        us_candle_store::update_is_running()
    };
    let mut out = serde_json::Map::new();
    out.insert("running".into(), json!(running));
    out.insert("checkpoint_running".into(), json!(data.running));
    out.insert("target_date".into(), json!(data.target_date));
    out.insert("done".into(), json!(data.done));
    out.insert("errors".into(), json!(data.errors));
    out.insert("current".into(), json!(data.current));
    out.insert("started_at".into(), json!(data.started_at));
    out.insert("updated_at".into(), json!(data.updated_at));
    out.insert("finished_at".into(), json!(data.finished_at));
    out.insert("stopped_because".into(), json!(data.stopped_because));
    out.insert("last_error".into(), json!(last_error));
    out.insert("campaign_id".into(), json!(data.campaign_id));
    if market == "kr" {
        out.insert("total".into(), json!(data.total));
        out.insert("next_key".into(), json!(data.next_key));
        out.insert("periods".into(), json!(data.periods));
        out.insert("venues".into(), json!(data.venues));
        out.insert("throttle_ms".into(), json!(data.throttle_ms));
    } else {
        out.insert("superseded_count".into(), json!(data.superseded_count));
        out.insert("elapsed_seconds".into(), json!(data.elapsed_seconds));
        out.insert("legs_total".into(), json!(data.legs_total));
        out.insert("legs_attempted".into(), json!(data.legs_attempted));
        out.insert("cursor".into(), json!(data.cursor));
    }
    Value::Object(out)
}

async fn kr_update_summary(root: &str) -> Value {
    market_update_summary("kr", root).await
}

async fn us_update_summary(root: &str) -> Value {
    market_update_summary("us", root).await
}

/// Kick off the slow all-symbols (KOSPI/KOSDAQ) D/W/M/Y candle backfill into the
/// on-disk store. Runs in the background; poll /status. Re-runs resume from the
/// checkpoint (already-done symbols are skipped).
pub(crate) async fn candle_backfill_start(
    State(state): State<Arc<EngineState>>,
    Query(query): Query<BackfillStartQuery>,
) -> Json<Value> {
    // Daily D/W/M/Y + minute "Nm" (default includes configured minute periods).
    let periods = candle_store::parse_periods_arg(query.periods.as_deref());
    let throttle = candle_store::normalize_backfill_throttle_ms(query.throttle_ms);
    let venues = resolve_venues(query.venue.as_deref(), "krx,nxt");
    let force = query.force.unwrap_or(false);
    if periods.is_empty() {
        return Json(json!({"status": "invalid_periods", "periods": periods}));
    }
    let outcome = candle_store::start_backfill_external_status(
        state.clone(),
        venues.clone(),
        periods.clone(),
        throttle,
        force,
    );
    let status = match outcome {
        crate::backfill_util::StartOutcome::Started => "started",
        crate::backfill_util::StartOutcome::AlreadyRunning => "already_running",
        crate::backfill_util::StartOutcome::GateRefused(reason) => reason,
    };
    Json(json!({
        "status": status,
        "venues": venues,
        "periods": periods,
        "throttle_ms": throttle,
        "force": force,
    }))
}

/// Incremental refresh: one recent-window fetch per symbol/period merged into the
/// store (fast vs a full backfill). Runs automatically once a day; this endpoint
/// triggers it on demand.
pub(crate) async fn candle_update_start(
    State(state): State<Arc<EngineState>>,
    Query(query): Query<BackfillStartQuery>,
) -> Json<Value> {
    // Daily D/W/M/Y + minute "Nm" (default includes configured minute periods).
    let periods = candle_store::parse_periods_arg(query.periods.as_deref());
    let throttle = query.throttle_ms.unwrap_or(250).clamp(50, 5000);
    let venues = resolve_venues(query.venue.as_deref(), "krx,nxt");
    if periods.is_empty() {
        return Json(json!({"status": "invalid_periods", "periods": periods}));
    }
    let started =
        candle_store::spawn_update(state.clone(), venues.clone(), periods.clone(), throttle);
    Json(json!({
        "status": if started { "started" } else { "already_running" },
        "mode": "update",
        "venues": venues,
        "periods": periods,
        "throttle_ms": throttle,
    }))
}

pub(crate) async fn candle_backfill_status(State(state): State<Arc<EngineState>>) -> Json<Value> {
    let root = state.data_root.clone();
    let (p, last_error) = tokio::task::spawn_blocking(move || {
        let p = candle_store::current_progress(&root);
        let last_error = crate::backfill_util::memory_startup_error(
            &root,
            crate::backfill_util::StartupTask::KrBackfill,
        )
        .or_else(|| p.last_error.clone());
        (p, last_error)
    })
    .await
    .unwrap_or_else(|_| (Default::default(), None));
    Json(json!({
        "running": candle_store::is_running(),
        "total": p.total,
        "done": p.done,
        "errors": p.errors,
        "current": p.current,
        "periods": p.periods,
        "venues": p.venues,
        "throttle_ms": p.throttle_ms,
        "started_at": p.started_at,
        "updated_at": p.updated_at,
        "finished_at": p.finished_at,
        "paused_resume_pending": p.paused_resume_pending,
        "startup_retry_pending": p.startup_retry_pending,
        "startup_retry_attempts": p.startup_retry_attempts,
        "startup_retry_next_at": p.startup_retry_next_at,
        "last_error": last_error,
    }))
}

/// Incremental update status is separate from deep-backfill status because the
/// two jobs intentionally run independently and persist different checkpoints.
pub(crate) async fn candle_update_status(State(state): State<Arc<EngineState>>) -> Json<Value> {
    let root = state.data_root.clone();
    let (p, last_error) = tokio::task::spawn_blocking(move || {
        let p = candle_store::current_update_progress(&root);
        let last_error = crate::backfill_util::memory_startup_error(
            &root,
            crate::backfill_util::StartupTask::KrUpdate,
        )
        .or_else(|| p.last_error.clone());
        (p, last_error)
    })
    .await
    .unwrap_or_else(|_| (Default::default(), None));
    Json(json!({
        "running": candle_store::update_is_running(),
        "checkpoint_running": p.running,
        "target_date": p.target_date,
        "total": p.total,
        "done": p.done,
        "errors": p.errors,
        "current": p.current,
        "next_key": p.next_key,
        "periods": p.periods,
        "venues": p.venues,
        "throttle_ms": p.throttle_ms,
        "started_at": p.started_at,
        "updated_at": p.updated_at,
        "finished_at": p.finished_at,
        "retry_pending": p.retry_pending,
        "breaker_retry_count": p.breaker_retry_count,
        "breaker_next_retry_at": p.breaker_next_retry_at,
        "requeued_provisional_count": p.requeued_provisional_count,
        "stopped_because": p.stopped_because,
        "last_error": last_error,
        "failures": p.failures,
        "campaign_id": p.campaign_id,
        "execution_settled": p.execution_settled,
        "coverage_complete": p.coverage_complete,
        "settled_count": p.settled_count,
        "unresolved_count": p.unresolved_count,
        "isolated_count": p.isolated_count,
        "execution_counts": p.execution_counts,
        "coverage_counts": p.coverage_counts,
        "fallback_counts": p.fallback_counts,
        "coordinates": p.coordinates,
        "scope_blocks": p.scope_blocks,
        "calendar_wait": p.calendar_wait,
        "daily_targets": p.daily_targets,
        "daily_coverage": p.daily_coverage,
        "skipped_closed_days": p.skipped_closed_days,
        "alerts": p.alerts,
        "summary_alert": p.summary_alert,
        "universe_proof_id": p.universe_proof_id,
        "roster_proof_ids": p.roster_proof_ids,
        "scheduler": crate::backfill_util::scheduler_status("kr", &state.data_root),
    }))
}

// ---------------------------------------------------------------------------
// 미장 캔들 스토어 — 국장 백필/업데이트 라우트 미러
//
// 스케줄러는 기본 OFF(`US_CANDLE_UPDATE_ENABLED`)라, 단계적 배포에서 이 엔드포인트가
// **유일한 수동 트리거**다. 기본 실행은 중앙 LS lane에 양보하면서 유한 work queue를
// 끝까지 처리한다. `max_calls`는 사용자가 명시한 실행에만 적용되는 operator 취소 가드다.
// ---------------------------------------------------------------------------

fn call_guard_json<T: serde::Serialize>(max_calls: u32, value: T) -> Value {
    if max_calls == us_candle_store::NO_CALL_GUARD {
        Value::Null
    } else {
        json!(value)
    }
}

fn call_guard_value(max_calls: u32) -> Value {
    call_guard_json(max_calls, max_calls)
}

fn call_guard_delay_value(max_calls: u32) -> Value {
    call_guard_json(max_calls, (max_calls as f64 * 1.1).round())
}

fn call_guard_left_value(max_calls: u32, calls_left: i64) -> Value {
    call_guard_json(max_calls, calls_left)
}

#[derive(serde::Deserialize)]
pub(crate) struct UsBackfillStartQuery {
    /// 받을 주기(콤마). D/W/M/Y와 period_for_timeframe 별칭, 분봉 허용.
    /// 비면 D/W/M/Y와 수집 정책에서 허용한 분봉 주기.
    periods: Option<String>,
    /// 기존 요청과 응답 호환용. 수집 정책과 백필 깊이에 영향이 없다.
    minute_days: Option<u32>,
    /// 이 런의 콜(페이지) 예산.
    max_calls: Option<u32>,
    /// 완료 체크포인트를 무시하고 다시 받는다.
    force: Option<bool>,
}

fn us_backfill_periods(raw: &str) -> Vec<String> {
    raw.split(',')
        .filter_map(|tok| {
            let t = tok.trim();
            if let Some(n) = candle_store::minute_ncnt(t) {
                Some(format!("{n}m"))
            } else {
                candle_store::period_for_timeframe(t).map(str::to_string)
            }
        })
        .collect()
}

/// POST /api/us-candles/backfill/start — 미장 유니버스 히스토리 백필.
///
/// 지정 주기는 수집 정책이 허용한 범위만 좁힌다. 모든 호출은 중앙 background lane에서 상위 우선순위 요청에 양보한다.
pub(crate) async fn us_candle_backfill_start(
    State(state): State<Arc<EngineState>>,
    Query(query): Query<UsBackfillStartQuery>,
) -> Json<Value> {
    let mut opts = us_candle_store::BackfillOptions {
        force: query.force.unwrap_or(false),
        ..Default::default()
    };
    if let Some(raw) = query.periods.as_deref().filter(|value| !value.trim().is_empty()) {
        opts.periods = us_backfill_periods(raw);
        if opts.periods.is_empty() {
            return Json(json!({"status": "invalid_periods", "periods": opts.periods}));
        }
    }
    if let Some(days) = query.minute_days {
        opts.minute_days = days.min(120);
    }
    if let Some(calls) = query.max_calls {
        opts.max_calls = calls.clamp(1, 20_000);
    }
    let periods = us_candle_store::backfill_periods(&state.data_root, &opts.periods)
        .unwrap_or_else(|_| opts.periods.clone());
    let status = match us_candle_store::spawn_backfill_outcome(state.clone(), opts.clone()) {
        crate::backfill_util::StartOutcome::Started => "started",
        crate::backfill_util::StartOutcome::AlreadyRunning => "already_running",
        crate::backfill_util::StartOutcome::GateRefused(reason) => reason,
    };
    Json(json!({
        "status": status,
        "venue": us_candle_store::VENUE_DIR,
        "periods": periods,
        "minute_days": opts.minute_days,
        "max_calls": call_guard_value(opts.max_calls),
        "operator_call_guard": opts.max_calls != us_candle_store::NO_CALL_GUARD,
        "worst_case_domestic_delay_seconds": call_guard_delay_value(opts.max_calls),
        "force": opts.force,
    }))
}

/// GET /api/us-candles/backfill/status — 국장 status 미러 + 미검증 항목 기록.
pub(crate) async fn us_candle_backfill_status(
    State(state): State<Arc<EngineState>>,
) -> Json<Value> {
    let root = state.data_root.clone();
    let (p, last_error) = tokio::task::spawn_blocking(move || {
        let p = us_candle_store::current_progress(&root);
        let last_error = crate::backfill_util::memory_startup_error(
            &root,
            crate::backfill_util::StartupTask::UsBackfill,
        )
        .or_else(|| p.last_error.clone());
        (p, last_error)
    })
    .await
    .unwrap_or_else(|_| (Default::default(), None));
    Json(json!({
        "ticker_identity": crate::us_ticker_identity::summary(),
        "running": us_candle_store::is_running(),
        "mode": p.mode,
        "total": p.total,
        "done": p.done,
        "errors": p.errors,
        "current": p.current,
        "periods": p.periods,
        "symbols": p.symbols,
        "budget_max": call_guard_value(p.budget_max),
        "budget_left": call_guard_left_value(p.budget_max, p.budget_left),
        "deprecated_call_guard": p.budget_max != us_candle_store::NO_CALL_GUARD,
        "started_at": p.started_at,
        "updated_at": p.updated_at,
        "finished_at": p.finished_at,
        "last_error": last_error,
        "stopped_because": p.stopped_because,
        // **절단된 채 끝난 키**(완료로 찍지 않았으므로 다음 런이 다시 받는다).
        // 이 목록이 없으면 "errors=0 인데 스토어가 얕다"가 조용히 성립한다.
        "truncated": p.truncated,
        // 실측으로 판정된 미검증 항목(P5). null 이면 아직 안 재 봤다는 뜻이다.
        // 판정은 서로 다른 종목 2개 이상에서 재현됐을 때만 서고,
        // POST /api/us-candles/deepen?reset_probe=1 로 되돌릴 수 있다.
        "deepen_past_edate_supported": p.deepen_past_edate_supported,
        "deepen_note": p.deepen_note,
        // "LS 가 edate 를 무시했다"로 관측된 종목·주기와 그 근거(요청 edate / 응답 봉수 /
        // 응답 최소 local_date). 판정이 무엇을 봤는지 검증 가능해야 한다.
        "deepen_edate_ignored": p.deepen_edate_ignored,
        // 히스토리 바닥에 닿아 딥닝에서 뺀 종목·주기(유니버스 전체는 계속 판다).
        "deepen_bottomed": p.deepen_bottomed,
        // 직전 딥닝이 페이지 상한에 잘려 **같은 날짜를 다시 받아야 하는** 종목·주기.
        "deepen_partial_day": p.deepen_partial_day,
    }))
}

#[derive(serde::Deserialize)]
pub(crate) struct UsRunQuery {
    max_calls: Option<u32>,
    /// 딥닝 전용 — P5 판정 래치와 바닥/절단 표식을 지우고 다시 잰다.
    reset_probe: Option<bool>,
    /// 딥닝 수동 진단 전용 — 활성 종목을 알파벳순 앞 N종으로 제한한다.
    /// 상시 스케줄러에는 이 값이 없으므로 전체 활성 유니버스를 그대로 돈다.
    probe_symbols: Option<usize>,
}

/// POST /api/us-candles/update — 방금 닫힌 거래일 증분(수동 트리거).
/// 정상 상태 비용은 25종 × 7페이지 = 175콜(3.2분)이다.
///
/// [`us_candle_store::spawn_update`] 는 **직전 갱신 런이 아직 도는 중이면 false** 를
/// 낸다(스케줄 발화가 KST 05:00/06:00 에 약 11분 돈다). 그 값을 버리고 무조건
/// `started` 를 답하면 아무것도 시작하지 않은 요청에 "22,000초짜리 런이 떴다"고
/// 답하게 되므로, 형제 라우트 [`us_candle_backfill_start`] 와 같은 계약
/// (`started` / `already_running`)으로 맞춘다. 국장 지연 상한도 실제로 시작했을
/// 때만 싣는다 — 시작 안 했으면 추가 지연은 0 이다.
pub(crate) async fn us_candle_update_start(
    State(state): State<Arc<EngineState>>,
    Query(query): Query<UsRunQuery>,
) -> Json<Value> {
    let max_calls = query
        .max_calls
        .map(|calls| calls.clamp(1, 20_000))
        .unwrap_or(us_candle_store::NO_CALL_GUARD);
    let started = us_candle_store::spawn_update(state.clone(), max_calls);
    Json(json!({
        "status": if started { "started" } else { "already_running" },
        "mode": "update",
        "venue": us_candle_store::VENUE_DIR,
        "max_calls": call_guard_value(max_calls),
        "operator_call_guard": query.max_calls.is_some(),
        "worst_case_domestic_delay_seconds": if started {
            call_guard_delay_value(max_calls)
        } else {
            json!(0.0)
        },
    }))
}

/// GET /api/us-candles/update/status — 백필 상태와 섞지 않는 미장 증분 체크포인트.
pub(crate) async fn us_candle_update_status(State(state): State<Arc<EngineState>>) -> Json<Value> {
    let root = state.data_root.clone();
    let (p, last_error) = tokio::task::spawn_blocking(move || {
        let p = us_candle_store::current_update_state(&root);
        let last_error = crate::backfill_util::memory_startup_error(
            &root,
            crate::backfill_util::StartupTask::UsUpdate,
        )
        .or_else(|| p.last_error.clone());
        (p, last_error)
    })
    .await
    .unwrap_or_else(|_| (Default::default(), None));
    let mut body = json!({
        "ticker_identity": crate::us_ticker_identity::summary(),
        "running": us_candle_store::update_is_running(),
        "checkpoint_running": p.running,
        "campaign_id": p.campaign_id,
        "superseded_count": p.superseded_count,
        "last_superseded": p.last_superseded,
        "target_date": p.target_date,
        "started_at": p.started_at,
        "started_at_et": p.started_at_et,
        "updated_at": p.updated_at,
        "finished_at": p.finished_at,
        "elapsed_seconds": p.elapsed_seconds,
        "current": p.current,
        "hot_symbols": p.hot_symbols,
        "hot_periods": p.hot_periods,
        "cold_symbols": p.cold_symbols,
        "cold_retry_symbols": p.cold_retry_symbols,
        "cold_total": p.cold_total,
        "cold_rotation_days": p.cold_rotation_days,
        "cold_rotation_calendar_days": p.cold_rotation_calendar_days,
        "cold_daily_back_days": p.cold_daily_back_days,
        "legs_total": p.legs_total,
        "legs_attempted": p.legs_attempted,
        "done": p.done,
        "errors": p.errors,
        "failed_cold": p.failed_cold,
        "daily_retry_running": p.daily_retry_running,
        "daily_retries": p.daily_retries,
        "budget_max": call_guard_value(p.budget_max),
        "budget_left": call_guard_left_value(p.budget_max, p.budget_left),
        "deprecated_call_guard": p.budget_max != us_candle_store::NO_CALL_GUARD,
        "calls_used": p.calls_used,
        "domestic_delay_seconds": p.domestic_delay_seconds,
        "cursor": p.cursor,
        "stopped_because": p.stopped_because,
    });
    body["last_error"] = json!(last_error);
    body["daily_family_busy_retry_count"] = json!(p.daily_family_busy_retry_count);
    body["daily_family_busy_since"] = json!(p.daily_family_busy_since);
    body["daily_family_busy_next_retry_at"] = json!(p.daily_family_busy_next_retry_at);
    body["daily_busy_revival_done"] = json!(p.daily_busy_revival_done);
    body["daily_busy_revived_count"] = json!(p.daily_busy_revived_count);
    body["daily_busy_revived_at"] = json!(p.daily_busy_revived_at);
    Json(body)
}

/// POST /api/us-candles/deepen — 1m 히스토리를 목표 깊이/source bottom까지 뒤로 판다.
/// 중앙 coordinator의 background lane이라 UI·실시간·주문 요청에 자동 양보하며,
/// 명시적 `max_calls`만 operator 취소 조건으로 적용된다.
pub(crate) async fn us_candle_deepen_start(
    State(state): State<Arc<EngineState>>,
    Query(query): Query<UsRunQuery>,
) -> Json<Value> {
    let max_calls = query
        .max_calls
        .map(|calls| calls.clamp(1, 20_000))
        .unwrap_or(us_candle_store::NO_CALL_GUARD);
    let reset_probe = query.reset_probe.unwrap_or(false);
    let probe_symbols = query.probe_symbols.map(|n| n.clamp(1, 25));
    let outcome = us_candle_store::spawn_deepen_outcome(
        state.clone(), max_calls, reset_probe, probe_symbols,
    );
    let status = match outcome {
        crate::backfill_util::StartOutcome::Started => "started",
        crate::backfill_util::StartOutcome::AlreadyRunning => "already_running",
        crate::backfill_util::StartOutcome::GateRefused(reason) => reason,
    };
    let started = matches!(outcome, crate::backfill_util::StartOutcome::Started);
    Json(json!({
        "status": status,
        "mode": "deepen",
        "venue": us_candle_store::VENUE_DIR,
        "max_calls": call_guard_value(max_calls),
        "operator_call_guard": query.max_calls.is_some(),
        // 한 번의 오판이 되돌릴 수 없는 상태가 되지 않게 하는 탈출구.
        "reset_probe": reset_probe,
        "probe_symbols": probe_symbols,
        "worst_case_domestic_delay_seconds": if started {
            call_guard_delay_value(max_calls)
        } else {
            json!(0.0)
        },
    }))
}

/// POST /api/us-symbols/collect — KIS 미장 마스터(NAS/NYS/AMS) 수집 → 카탈로그
/// 갱신 → `us-symbols.json` 승격. 국장 `/api/symbols/collect` 의 미장 대응물이다.
///
/// **전환기 읽기 전용 안전망** — KIS 공개 정적 배포(무인증)는 Nasdaq directory의
/// count/symbol/exchange/ETF 및 LS 표본 구독 parity가 모두 통과하기 전까지만 유지한다.
/// OAuth 시세 API가 아니므로 LS REST gate를 지나지 않지만 자동 market-data fallback으로
/// 소비해서는 안 된다. 동기 수집이며 실패해도 기존 manifest를 덮지 않는다.
pub(crate) async fn us_master_collect(
    State(state): State<Arc<EngineState>>,
    Query(query): Query<UsMasterCollectQuery>,
) -> Json<Value> {
    let force = query.force.unwrap_or(false);
    match crate::us_master::collect_and_promote(&state.data_root, force).await {
        Ok(mut out) => {
            if let Value::Object(ref mut map) = out {
                map.insert("force".into(), json!(force));
            }
            Json(out)
        }
        // 실패 시 기존 명단은 그대로다(다운로드 부분 성공/붕괴 모두 쓰기 전에 막힌다).
        Err(err) => Json(json!({
            "status": "error",
            "message": err.to_string(),
            "kept_existing": true,
        })),
    }
}

/// POST /api/us-symbols/nasdaq-parity — fetch the two official Nasdaq Trader
/// directories, write an offline parity report and keep the KIS public master
/// untouched unless every gate passes. This handler never promotes by design.
pub(crate) async fn us_nasdaq_parity(State(state): State<Arc<EngineState>>) -> Json<Value> {
    match crate::nasdaq_master::collect_parity(&state.data_root, &state.http).await {
        Ok(report) => Json(report),
        Err(error) => Json(json!({
            "status": "error",
            "promotion_allowed": false,
            "kept_existing": true,
            "message": error.to_string(),
        })),
    }
}

#[derive(serde::Deserialize)]
pub(crate) struct InvestorBackfillStartQuery {
    /// krx|nxt|unified 콤마 목록 (기본 krx — 카드 기본 market=J→exchgubun K).
    venue: Option<String>,
    throttle_ms: Option<u64>,
    /// 과거 seed 깊이(달력일). 기본 env INVESTOR_BACKFILL_DAYS(1095, 약 3년).
    days: Option<i64>,
}

/// POST /api/investor-flow/backfill/start — 전 종목 t1702 순매수(금액) 일별
/// 축적 백필. 백그라운드 실행, /status 폴링, 재실행 시 체크포인트 resume.
pub(crate) async fn investor_backfill_start(
    State(state): State<Arc<EngineState>>,
    Query(query): Query<InvestorBackfillStartQuery>,
) -> Json<Value> {
    let venues = resolve_venues(query.venue.as_deref(), "krx");
    let throttle = query.throttle_ms.unwrap_or(200).clamp(50, 5000);
    let days = query
        .days
        .filter(|d| *d > 0)
        .unwrap_or_else(investor_flow_store::default_backfill_days);
    let started =
        investor_flow_store::spawn_investor_backfill(state.clone(), venues.clone(), throttle, days);
    Json(json!({
        "status": if started { "started" } else { "already_running" },
        "venues": venues,
        "throttle_ms": throttle,
        "depth_days": days,
    }))
}

/// GET /api/investor-flow/backfill/status — candle backfill status 미러.
pub(crate) async fn investor_backfill_status(State(state): State<Arc<EngineState>>) -> Json<Value> {
    let p = investor_flow_store::current_progress(&state.data_root);
    Json(json!({
        "running": investor_flow_store::is_running(),
        "total": p.total,
        "done": p.done,
        "errors": p.errors,
        "current": p.current,
        "venues": p.venues,
        "throttle_ms": p.throttle_ms,
        "depth_days": p.depth_days,
        "started_at": p.started_at,
        "updated_at": p.updated_at,
        "finished_at": p.finished_at,
    }))
}

/// POST /api/investor-flow/update/start — 마감 후 증분(최근 N일 재조회·병합).
/// 매일 자동 실행(INVESTOR_UPDATE_AT)되며 이 엔드포인트는 수동 트리거.
pub(crate) async fn investor_update_start(
    State(state): State<Arc<EngineState>>,
    Query(query): Query<InvestorBackfillStartQuery>,
) -> Json<Value> {
    let venues = resolve_venues(query.venue.as_deref(), "krx");
    let throttle = query.throttle_ms.unwrap_or(250).clamp(50, 5000);
    let days = query.days.filter(|d| *d > 0).unwrap_or(14);
    let started =
        investor_flow_store::spawn_investor_update(state.clone(), venues.clone(), throttle, days);
    Json(json!({
        "status": if started { "started" } else { "already_running" },
        "mode": "update",
        "venues": venues,
        "throttle_ms": throttle,
        "days": days,
    }))
}

#[derive(Debug, Deserialize)]
pub(crate) struct CandlesReadQuery {
    #[serde(rename = "window")]
    _window: Option<String>,
    /// D | W | M | Y (default D).
    period: Option<String>,
    /// krx | nxt | unified (default krx).
    venue: Option<String>,
    /// Inclusive bounds, YYYYMMDD. Empty = unbounded.
    from: Option<String>,
    to: Option<String>,
    /// Cap on the most-recent rows returned (default 4000).
    limit: Option<usize>,
    /// 오늘(미확정) 봉 포함 여부. **기본 0 = 확정봉만.** 아래 참조.
    include_today: Option<String>,
}

/// `include_today` 파싱 — 기본 **false**(옵트아웃이 아니라 옵트인).
///
/// 미확정 오늘 봉은 백테스트·확정봉 전략에 새면 안 된다. 지금까지 그 경로들이
/// 안전했던 이유는 규약이 아니라 "스토어에 오늘이 없어서"였고, 오늘 봉을 붙이는
/// 순간 그 방어가 사라진다. 그래서 fail-open(플래그를 소비자가 걸러주길 기대)
/// 대신 fail-safe로 간다 — 이 파라미터를 모르는 기존 소비자(게이트웨이 일봉
/// `market_daily.go:123`, 분봉 `market_minute_candles.go:71`, LEAN 백테스터
/// `gateway_client.py:376`)는 코드 한 줄 안 고쳐도 지금까지와 똑같이 확정봉만 받는다.
fn parse_include_today(raw: Option<&str>) -> bool {
    crate::store_timeframe::parse_include_today(raw, false)
}

/// 국장·미장 공용 `include_today` 어휘. 켬(1/true/yes/on)·끔(0/false/no/off) 밖의
/// 값(빈 값 포함)은 경로별 기본값을 따른다 — 국장은 false(fail-safe), 미장은 true.
pub(crate) fn parse_include_today_or(raw: Option<&str>, default: bool) -> bool {
    crate::store_timeframe::parse_include_today(raw, default)
}

/// `empty_kind` 기계 분기용 공용 어휘 — 국장(`empty_series_verdict`)·미장(LS 차트) 공유.
pub(crate) mod empty_kind {
    pub(crate) const FETCH_FAILED: &str = "fetch_failed";
    pub(crate) const WINDOW: &str = "window";
    pub(crate) const NOT_INGESTED: &str = "not_ingested";
    pub(crate) const AXIS_EMPTY: &str = "axis_empty";
}

/// 일봉 계열(D/W/M/Y) 응답에서 **한 캘린더 버킷당 1행**만 남긴다. 대표 행은 그
/// 버킷에서 ts 가 가장 큰 행 — 스탬프 규약이 "버킷의 마지막 거래일"이기 때문이다.
///
/// D 는 `read_candles` 가 이미 ts 를 그 날짜의 UTC 자정으로 스냅해 일자당 1행을
/// 보장하므로 사실상 항등이다. 문제는 W/M/Y 다: 스탬프가 "버킷의 마지막 거래일"이라
/// 과도기 '주 시작일' 스탬프가 남은 파일에서는 같은 ISO주/월/년이 두 행으로 공존한다
/// (실측 2026-08-03 000660 W: `20250616 v=18,802,083` 와 `20250620 v=18,114,638` 가
/// 둘 다 2025년 25주). 통합 병합이 이 중복을 축마다 그대로 끌고 들어오면 같은 버킷이
/// 2~3행으로 불어나고 NXT 거래량이 여러 행에 중복 합산된다.
///
/// 분봉은 절대 시각 규약이라 대상이 아니다(호출자가 일봉 계열에서만 부른다).
fn dedup_calendar_buckets(
    candles: Vec<crate::candle::Candle>,
    period: &str,
) -> Vec<crate::candle::Candle> {
    if candle_store::minute_ncnt(period).is_some() {
        return candles;
    }
    let timeframe = crate::series_fetch::normalize_signal_timeframe(period);
    let mut by_bucket: std::collections::BTreeMap<(i32, u32, u32), crate::candle::Candle> =
        std::collections::BTreeMap::new();
    let mut passthrough: Vec<crate::candle::Candle> = Vec::new();
    for c in candles {
        match crate::series_fetch::calendar_bucket_key(c.ts, &timeframe) {
            Some(bucket) => {
                let keep = by_bucket
                    .get(&bucket)
                    .map(|existing| c.ts >= existing.ts)
                    .unwrap_or(true);
                if keep {
                    by_bucket.insert(bucket, c);
                }
            }
            // ts 가 표현 불가한 행은 버리지 않고 그대로 통과시킨다(정보 유실 금지).
            None => passthrough.push(c),
        }
    }
    let mut out: Vec<crate::candle::Candle> = by_bucket.into_values().collect();
    out.extend(passthrough);
    out.sort_by_key(|c| c.ts);
    out
}

// U28: every bucket needs authority, including historical/future buckets.
// Load once per API request; missing/closed-with-no-bar calendars cannot certify OHLCV.
#[cfg(test)]
fn domestic_period_closed<C: crate::candle_expectations::Calendar>(
    engine: &crate::candle_expectations::ExpectationEngine<C>,
    ts: i64,
    period: &str,
    venue: &str,
    now: DateTime<chrono::Utc>,
) -> bool {
    use crate::candle_expectations::{DateRange, PeriodOutcome, PeriodState};
    let Some(date) = DateTime::from_timestamp(ts, 0).map(|at| at.date_naive()) else {
        return false;
    };
    let session = match venue { "krx" => "J", "nxt" => "NX", _ => "UN" };
    matches!(engine.expected_periods(session, venue, period, DateRange {
        start: date, end: date, as_of: now,
    }), Ok(PeriodOutcome::Available { periods, .. })
        if periods.len() == 1 && periods[0].state == PeriodState::Closed
            && periods[0].settlement_at <= now.timestamp())
}

/// KRX + NXT 스토어 계열을 **통합(unified)** 계열로 합성한다.
///
/// ## 일봉 계열(D/W/M/Y) — 캘린더 버킷 키 + [`synthesize_unified_bar`]
/// 병합 키가 ts 가 아니라 **버킷**이어야 한다. W/M/Y 스탬프는 "버킷의 마지막
/// 거래일"이라 축마다 다를 수 있고, ts 로 묶으면 같은 버킷이 그대로 2~3행 남는다.
/// 실측(2026-08-03, 000660 M): ts 키 병합은 2026-06 을 `20260625`/`20260629`/
/// `20260630` 세 행으로 냈고 그중 `20260629`(v=82,263,802)는 krx 대응 행이 없는
/// **순수 NXT 봉이 '통합 6월봉'으로** 나가는 행이었다. 주봉도 (2025,25)가 두 행이고
/// 같은 NXT 주봉 거래량 5,991,603 이 두 행에 각각 합산됐다.
/// [`merge_store_and_live_daily`]가 이미 쓰는 `calendar_bucket_key` 와 **같은 키**를
/// 써서 스토어 병합과 라이브 병합의 키가 갈리지 않게 한다.
///
/// ## 분봉 — ts 키 + [`synthesize_unified_minute_bar`]
/// 분봉 ts 는 절대 시각이라 버킷이 곧 ts 다. 합성 규칙은 일봉과 **다르다** —
/// 근거는 `synthesize_unified_minute_bar` 주석(일봉의 NXT-정본 규칙은 "NXT가 KRX를
/// 시간적으로 감싼다"는 거래일 단위 논리라 1분 버킷에는 성립하지 않는다).
fn merge_unified_series(
    krx: Vec<crate::candle::Candle>,
    nxt: Vec<crate::candle::Candle>,
    period: &str,
) -> Vec<crate::candle::Candle> {
    if candle_store::minute_ncnt(period).is_some() {
        let mut by_ts: std::collections::BTreeMap<i64, crate::candle::Candle> =
            krx.into_iter().map(|c| (c.ts, c)).collect();
        for n in nxt {
            let merged = match by_ts.get(&n.ts) {
                Some(k) => synthesize_unified_minute_bar(*k, n),
                None => n,
            };
            by_ts.insert(n.ts, merged);
        }
        return by_ts.into_values().collect();
    }

    let timeframe = crate::series_fetch::normalize_signal_timeframe(period);
    // 축별로 먼저 버킷당 1행으로 접은 뒤 버킷끼리 합성한다 — 축 내부 중복이
    // 통합 쪽으로 새어 같은 거래량이 두 번 더해지는 경로를 원천 차단한다.
    let fold = |rows: Vec<crate::candle::Candle>| {
        let mut by_bucket: std::collections::BTreeMap<(i32, u32, u32), crate::candle::Candle> =
            std::collections::BTreeMap::new();
        for c in dedup_calendar_buckets(rows, period) {
            if let Some(bucket) = crate::series_fetch::calendar_bucket_key(c.ts, &timeframe) {
                by_bucket.insert(bucket, c);
            }
        }
        by_bucket
    };
    let krx_by_bucket = fold(krx);
    let mut nxt_by_bucket = fold(nxt);

    let mut out: Vec<crate::candle::Candle> = Vec::new();
    let buckets: std::collections::BTreeSet<(i32, u32, u32)> = krx_by_bucket
        .keys()
        .chain(nxt_by_bucket.keys())
        .copied()
        .collect();
    for bucket in buckets {
        let k = krx_by_bucket.get(&bucket).copied();
        let n = nxt_by_bucket.remove(&bucket);
        // 대표 ts = 그 버킷에서 두 축이 가진 최대 ts(= 버킷의 마지막 거래일).
        let ts = k.map(|c| c.ts).into_iter().chain(n.map(|c| c.ts)).max();
        if let (Some(mut merged), Some(ts)) = (synthesize_unified_bar(k, n), ts) {
            merged.ts = ts;
            out.push(merged);
        }
    }
    out.sort_by_key(|c| c.ts);
    out
}

/// Read accumulated daily/weekly/monthly/yearly candles from the DB candle store
/// (LS-sourced, venue-split, deep history). Serves the desk/backtester charts the
/// FULL history the backfill collected — the KIS quote endpoint caps at ~200 rows
/// and is KRX-only, so charts that want years of KRX/NXT bars read this instead.
pub(crate) async fn candles_read(
    State(state): State<Arc<EngineState>>,
    Path(code): Path<String>,
    RawQuery(raw): RawQuery,
    Query(query): Query<CandlesReadQuery>,
) -> Response {
    if let Err(reason) = crate::candle_trash::require_visible(&state.data_root, "equity_kr", &code) {
        return (StatusCode::CONFLICT, Json(json!({"status":"not_collected", "reason":reason}))).into_response();
    }
    match today::query(raw.as_deref()) {
        Err(error) => (StatusCode::BAD_REQUEST, Json(json!({"error":error}))).into_response(),
        Ok(Some(venue)) => {
            if code.len() != 6 || !code.bytes().all(|b| b.is_ascii_digit()) {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(json!({"error":"today requires a six-digit KR symbol"})),
                )
                    .into_response();
            }
            let mut value = today::read(
                &state,
                &code,
                &venue,
                crate::series_fetch::today_authority::utc_now(),
            )
            .await;
            crate::persistence_coverage::kr_today(&mut value, &code, &venue);
            Json(value).into_response()
        }
        Ok(None) => {
            let (mut value, authority) =
                match candles_read_legacy(State(state), Path(code), Query(query)).await {
                    Ok(answer) => answer,
                    Err((status, value)) => return (status, Json(value)).into_response(),
                };
            crate::intraday_adapter::unsupported(&mut value);
            let symbol = value
                .get("code")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            let venue = value
                .get("venue")
                .and_then(Value::as_str)
                .unwrap_or("krx")
                .to_string();
            let timeframe = value
                .get("period")
                .and_then(Value::as_str)
                .unwrap_or("D")
                .to_string();
            crate::persistence_coverage::kr_history(&mut value, &symbol, &venue, &timeframe);
            if let Some(authority) = authority {
                authority.finish(&mut value);
            }
            if value["stale"] == true {
                value["client_ttl_sec"] = json!(0);
            }
            Json(value).into_response()
        }
    }
}

async fn candles_read_legacy(
    State(state): State<Arc<EngineState>>,
    Path(code): Path<String>,
    Query(query): Query<CandlesReadQuery>,
) -> Result<
    (
        Value,
        Option<crate::series_fetch::today_authority::TodayLegAuthority>,
    ),
    (StatusCode, Value),
> {
    let code = code.trim().to_string();
    // Accept daily D/W/M/Y and minute timeframes ("1m","3m","5m","15m",…).
    // read_for_timeframe routes/aggregates: minute periods read the 1m base and
    // aggregate up to the requested interval (3/5/10/15…) when not stored directly.
    let period = query
        .period
        .as_deref()
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .unwrap_or("D")
        .to_string();
    let venue = candle_store::normalize_venue(query.venue.as_deref().unwrap_or("krx"));
    // 기본 4000(하위호환). 딥 히스토리(1m 스토어는 수만 봉) 요청을 위해 상한을
    // 20k→200k로 상향 — 게이트웨이/프론트가 limit을 전달하면 여기서 통과된다.
    let limit = query.limit.unwrap_or(4000).clamp(1, 200_000);
    let include_today = parse_include_today(query.include_today.as_deref());
    // 확정/미확정 판정 기준 시각. 한 응답 안에서 한 번만 읽어 모든 봉이 같은 "지금"으로
    // 판정되게 한다(요청 처리 중 정산 시각을 넘겨 앞뒤 봉 판정이 갈리지 않도록).
    let judged_at = crate::series_fetch::today_authority::utc_now();
    let now_kst = judged_at
        .with_timezone(&crate::util::kst_offset())
        .naive_local();

    // 경계는 **KST 하루 전체**를 덮어야 한다.
    //
    // `from` 은 그날 00:00, `to` 는 그날 23:59:59 다. `to` 도 자정으로 잡으면
    // 그날 장중 봉(09:00~15:30)이 전부 잘린다 — ts 를 절대 시각으로 정규화하기
    // 전에는 저장값도 같은 기준이라 우연히 맞았지만 이제는 아니다.
    let parse_bound = |s: &Option<String>, end_of_day: bool| -> Option<i64> {
        s.as_deref()
            .map(str::trim)
            .filter(|v| v.len() == 8)
            .and_then(|v| {
                let y: i32 = v[0..4].parse().ok()?;
                let m: u32 = v[4..6].parse().ok()?;
                let d: u32 = v[6..8].parse().ok()?;
                let (hh, mm, ss) = if end_of_day { (23, 59, 59) } else { (0, 0, 0) };
                chrono::NaiveDate::from_ymd_opt(y, m, d)?
                    .and_hms_opt(hh, mm, ss)
                    .map(crate::candle_time::kst_naive_to_epoch)
            })
    };
    let from_ts = parse_bound(&query.from, false);
    let to_ts = parse_bound(&query.to, true);
    let data_root = state.data_root.clone();
    let history_snapshot = tokio::task::spawn_blocking(move || {
        crate::historical_reader::HistoricalAuthorityProof::capture(&data_root)
            .map(crate::historical_reader::HistoricalReadSnapshot::new)
            .map(Arc::new)
    })
    .await
    .map_err(|error| error.to_string())
    .and_then(|result| result)
    .map_err(|error| {
        (
            StatusCode::SERVICE_UNAVAILABLE,
            json!({
                "code": "historical_authority_unavailable",
                "error": error,
                "candles": [],
            }),
        )
    })?;

    // 스토어 읽기는 **요청이 실제로 쓰는 창**으로 묶는다. `from`/`to` 경계가 없는
    // 요청(= 프론트 상세차트의 전부: market.ts 는 limit 만 싣는다)은 마지막 `limit`
    // 행만 있으면 되므로 꼬리 읽기로 답한다 — 1분봉 CSV(krx 4.7MB/102,810행,
    // nxt 8.2MB/182,302행)를 매 요청 전량 파싱하던 고정비를 없앤다.
    // 경계가 있으면 그 창이 파일 어디에 있을지 모르므로 전체 읽기를 유지한다.
    //
    // 여유분(`+ TAIL_SLACK`): 아래에서 미확정 봉을 걷어내거나 일자 dedup 이 몇 행을
    // 접을 수 있어, 꼭 `limit` 행이 남도록 넉넉히 읽는다.
    const TAIL_SLACK: usize = 16;
    let tail_rows =
        (from_ts.is_none() && to_ts.is_none()).then(|| limit.saturating_add(TAIL_SLACK));
    // BT #124: the store read (check_readable can wait up to 2s, and a miss runs
    // register_required) must stay off the Tokio worker thread.
    let read_series = |venue: &str| {
        let (venue, state, snapshot) = (venue.to_string(), state.clone(), history_snapshot.clone());
        let (code, period) = (code.clone(), period.clone());
        async move {
            let (read_venue, read_code, read_period) = (venue.clone(), code, period.clone());
            tokio::task::spawn_blocking(move || {
                load_domestic_store_proven(
                    &state,
                    &snapshot,
                    &read_venue,
                    &read_code,
                    &read_period,
                    (from_ts, to_ts),
                    tail_rows,
                )
            })
            .await
            .map_err(|error| error.to_string())
            .and_then(|result| result)
            .map_err(|error| -> (StatusCode, Value) {
                (
                    StatusCode::SERVICE_UNAVAILABLE,
                    json!({
                        "code": "historical_data_unavailable",
                        "error": error,
                        "venue": venue,
                        "period": period,
                        "candles": [],
                    }),
                )
            })
        }
    };
    // U28: W/M/Y (including timeframe aliases) read the official stored UN
    // series with its original labels. D/minute keep the existing merge path.
    let store_period = candle_store::period_for_timeframe(&period);
    let mut candles = if venue == "unified" && !matches!(store_period, Some("W" | "M" | "Y")) {
        let krx = read_series("krx").await?;
        let nxt = read_series("nxt").await?;
        merge_unified_series(krx, nxt, &period)
    } else {
        // 단일 축도 같은 방어선을 지난다 — 스토어 자체에 W/M/Y 중복 스탬프가 남아
        // 있기 때문이다(실측 2026-08-03 000660 W: krx 400행 중 53버킷, nxt 122행 중
        // 51버킷이 한 버킷에 2행). 응답에 같은 주/월/년 봉이 두 번 실리지 않게 한다.
        dedup_calendar_buckets(read_series(venue).await?, &period)
    };
    // KRX daily miss/range shortage is demand for the single writer, never a
    // synchronous LS request. NXT empty can be a truthful no-trade axis and is
    // adjudicated by the roster below, so it is not relabeled as a miss here.
    let daily_bound = |raw: &Option<String>| -> Option<i64> {
        raw.as_deref()
            .map(str::trim)
            .filter(|value| value.len() == 8)
            .and_then(|value| chrono::NaiveDate::parse_from_str(value, "%Y%m%d").ok())
            .and_then(|date| date.and_hms_opt(0, 0, 0))
            .map(|value| value.and_utc().timestamp())
    };
    let required_start_ts = daily_bound(&query.from);
    let required_end_ts = daily_bound(&query.to);
    let coverage_short = required_start_ts
        .is_some_and(|required| candles.first().is_none_or(|row| row.ts > required))
        || required_end_ts
            .is_some_and(|required| candles.last().is_none_or(|row| row.ts < required));
    let mut store_miss_request = None;
    let mut not_collected = None;
    if venue == "krx"
        && candle_store::minute_ncnt(&period).is_none()
        && (candles.is_empty() || coverage_short)
    {
        match crate::candle_ingestion::submit_store_miss_async(
            state.candle_ingestion.clone(),
            crate::historical_reader::HistoricalKey {
                asset: crate::historical_reader::AssetClass::EquityKr,
                market: venue.to_string(),
                symbol: code.clone(),
                timeframe: period.clone(),
                physical_id: None,
                identity_map_revision: None,
            },
            required_start_ts,
            required_end_ts,
        )
        .await
        {
            Ok(request) => store_miss_request = Some(request),
            Err(error) => {
                let message = error.to_string();
                not_collected = crate::collection_targets::not_collected_in_message(&message)
                    .map(str::to_string);
                tracing::warn!("candle-store miss request rejected: {message}");
            }
        }
        if coverage_short {
            candles.clear();
        }
    }
    // 응답 직전 일자 기준 dedup(방어선): 스토어 경로는 read_candles 가 이미
    // 정규화하지만, 위 온디맨드 LS 페치처럼 스토어를 안 거친 봉도 같은 규약
    // (그 날짜의 UTC 자정, 일자당 1행)으로 걷어 어떤 경로에서도 같은 날짜가
    // 두 번 응답에 실리지 않게 한다. 분봉은 절대 시각 규약이라 건드리지 않는다.
    if candle_store::minute_ncnt(&period).is_none() {
        let mut by_day: std::collections::BTreeMap<i64, crate::candle::Candle> =
            std::collections::BTreeMap::new();
        for mut c in candles {
            c.ts = candle_store::normalize_daily_ts(c.ts);
            by_day.insert(c.ts, c);
        }
        candles = by_day.into_values().collect();
    }

    // 오늘(미확정) 봉 — 옵트인일 때만 LS에서 받아 붙인다. 분봉이 이미
    // merge_store_and_live_minute로 하는 일의 일봉 판이며, 라이브 소스는 요청 축의
    // exchgubun으로만 만든다(unified는 K·N을 스토어와 같은 규칙으로 합성).
    // 분봉은 실시간 피드 경로가 따로 있고 절대 시각 규약이라 여기서 손대지 않는다.
    //
    // **미확정 판정은 날짜가 아니라 정산 시각 기준이다**(`is_unsettled_daily_bar`).
    // 이전 구현은 `봉 날짜 < 오늘`이라는 순수 날짜 비교라, 마감 후 업데이터가 적재한
    // **그날의 확정봉**까지 매 거래일 정산~자정 동안 통째로 버렸다(실측 근거는
    // candle_store::is_unsettled_daily_bar 주석). 반대로 장중에 백필을 수동 실행하면
    // 스토어에도 오늘 부분봉이 들어올 수 있어(candle_store.rs:562, edate=today)
    // "스토어 = 항상 확정"이라는 가정도 성립하지 않는다. 두 경우를 모두 맞히는 기준은
    // 출처가 아니라 정산 시각뿐이다.
    // 일봉 계열(D/W/M/Y)일 때만 이 규약이 적용된다. 필터와 아래 표식이 **같은 값**을
    // 쓰도록 여기서 한 번만 해석한다 — 둘이 갈리면 "걸러졌는데 표식은 확정"이 가능해진다.
    // Stored provider rows do not need a calendar's permission. The existing
    // bucket clock still distinguishes a forming period from past history.
    let unsettled = |ts, p| candle_store::is_unsettled_daily_bar(ts, p, venue, now_kst);
    let mut live_ts: Option<i64> = None;
    let mut minute_live_timestamps = std::collections::HashSet::<i64>::new();
    let mut minute_live_acquired = std::collections::HashMap::<i64, DateTime<chrono::Utc>>::new();
    // 분봉 오늘 봉 — 일봉과 **같은 옵트인**(include_today=1) 아래에서만 축별 LS
    // t8452(exchgubun=K/N/U)로 오늘 1분봉을 받아 얹는다.
    //
    // 왜 필요했나: 분봉 스토어는 일봉과 같은 스케줄로 **마감 후 1회**만 적재된다
    // (CANDLE_UPDATE_AT_KRX=20:10 / _NXT=20:30). 실시간 피드 `md:candle:{code}:1m`
    // 은 `LS_FEED_MARKET_MODE=unified` 라 코드당 통합 1계열뿐이라 게이트웨이가
    // 축 불일치 시 오버레이를 끈다(축 오염 방지). 그 결과 09:00~20:10 정규장 탭과
    // 20:30 까지의 NXT 탭은 **오늘 봉 공급원이 하나도 없었다** — 빈 차트가 아니라
    // "하루 밀린 정상처럼 보이는 차트"였다. 일봉이 이미 하는 일
    // (fetch_ls_unsettled_daily_candle)의 분봉 판이며 축 규약도 같다.
    //
    // 스토어의 마지막 봉 시각을 함께 넘긴다 — "오늘 봉이 존재할 수 없거나 스토어가
    // 이미 오늘을 덮은" 구간에서 LS 콜을 0으로 만드는 가드의 입력이다
    // (`candle_store::{daily,minute}_live_leg_needed`).
    let store_last_ts = candles.last().map(|c| c.ts);
    // 창 필터 **전** 스토어 행수 — `empty_reason` 이 "이 축에 봉이 없다"와
    // "요청 구간에만 없다"를 가르는 근거다(게이트웨이는 이 사실을 볼 수 없다).
    let store_rows_before_window = candles.len();
    // NXT 로스터 게이트(A1) — nxt 축 요청인데 스토어가 0행이고 거래소 원천 명단
    // (candle-store/nxt/_roster.json, 개장 2025-03-04~covers_to 전 거래일) 밖 코드면
    // **LS 라이브 레그를 부르지 않고** 확정 빈 축으로 즉답한다. 명단 밖 3,365종목의
    // 헛 LS 콜(콜당 페이스 게이트 1.1초) 제거. 로스터 부재/노후(NoRoster)면 게이트가
    // 조용히 꺼져 기존 동작 그대로이고, 스토어에 행이 있으면 실데이터가 우선이다
    // (규칙 15). unified/krx 요청은 조건(venue=="nxt") 밖이라 영향이 없다(규칙 11).
    let roster_gate: Option<(String, i64)> = (venue == "nxt" && store_rows_before_window == 0)
        .then(|| candle_store::nxt_roster_verdict(&state.data_root, &code))
        .and_then(|v| match v {
            candle_store::NxtRosterVerdict::NotListed {
                covers_to,
                age_days,
            } => Some((covers_to, age_days)),
            _ => None,
        });
    // 라이브 레그가 실제로 무엇을 했는지. 기본은 "안 불렀다"(옵트아웃 요청).
    let mut live_outcome = crate::series_fetch::LiveLegOutcome::SkippedByGuard;
    let mut minute_live_bars = 0usize;
    let mut authority = None;
    let mut minute_admission = serde_json::Value::Null;
    let mut minute_retry_after = None;
    if store_period.is_none() && include_today && roster_gate.is_none() {
        let raw = fetch_ls_today_minute_candles(&state, &code, venue, store_last_ts).await;
        authority = raw.authority;
        minute_retry_after = raw.retry_after.map(chrono::DateTime::<chrono::Utc>::from);
        minute_admission = json!({
            "provider_failure_reason": raw.failure_reason,
            "provider_retry_after": minute_retry_after.map(|at| at.to_rfc3339()),
            "provider_prefix_retry_after": raw.prefix_retry_after.map(|at| chrono::DateTime::<chrono::Utc>::from(at).to_rfc3339()),
            "provider_missing_range": raw.missing_range.map(|(start,end)| json!({"start_ts":start,"end_ts_exclusive":end})),
        });
        let ncnt = candle_store::minute_ncnt(&period).unwrap_or(1);
        let width = i64::from(ncnt) * 60;
        for (ts, at) in &raw.row_acquired_at {
            let bucket = (ts - 1).div_euclid(width) * width + width;
            minute_live_acquired
                .entry(bucket)
                .and_modify(|old| {
                    if *at < *old {
                        *old = *at;
                    }
                })
                .or_insert(*at);
        }
        let today_1m = raw.rows;
        live_outcome = raw.outcome;
        if !today_1m.is_empty() {
            minute_live_bars = today_1m.len();
            let live = candle_store::aggregate_stored_minutes(&today_1m, ncnt);
            minute_live_timestamps.extend(live.iter().map(|bar| bar.ts));
            candles = merge_store_and_live_minute(candles, &live, "1m");
        }
    }
    if let Some(p) = store_period {
        if include_today && roster_gate.is_none() {
            let (live, outcome, expiry) =
                fetch_ls_unsettled_daily_candle(&state, &code, &period, venue, store_last_ts).await;
            authority = expiry;
            live_outcome = outcome;
            live_ts = live.as_ref().map(|c| c.ts);
            candles = merge_store_and_live_daily(candles, live, &period);
        } else if include_today {
            // 로스터 게이트가 라이브 레그를 대신 답했다 — 스토어가 0행이라
            // 미확정 봉 필터 대상도 없다(아래 else 는 옵트아웃 요청 전용).
        } else {
            // 옵트인이 아니면 **미확정 봉은 어떤 경로로도 응답에 실리지 않는다** —
            // 진행 중인 D/W/M/Y 버킷 전부. 그래서 `unsettled_count: 0`이 참말이 된다.
            candles.retain(|c| !unsettled(c.ts, p));
        }
    }

    // 창 필터 **전** 이 축이 아는 가장 최근 봉(스토어 + 오늘 레그). 축 지연 고지의
    // 근거이고, 창을 좁게 잡은 요청 때문에 "지연됐다"고 오판하지 않도록 필터 앞에서 읽는다.
    let axis_last_ts = candles.last().map(|c| c.ts);
    candles.retain(|c| from_ts.map_or(true, |f| c.ts >= f) && to_ts.map_or(true, |t| c.ts <= t));
    // Keep the most recent `limit` rows (ascending order preserved).
    if candles.len() > limit {
        candles.drain(0..candles.len() - limit);
    }
    let file_state = candle_store::series_file_state(&state.data_root, venue, &code, &period);
    // 분봉이 비었을 때는 **같은 축의 일봉 사실**을 함께 본다. 실측 교차표: nxt/1m
    // 빈 파일 3,758개 중 1,132개는 조회 자체를 한 적이 없어(백필 미완주) "체결이
    // 없다"고 단정할 수 없고, 그중 467개는 nxt/D 에 행까지 있다 — 그 종목들에
    // 일봉과 같은 문장을 쓰면 화면이 거짓말을 한다.
    let daily_file_state = (store_period.is_none())
        .then(|| candle_store::series_file_state(&state.data_root, venue, &code, "D"));
    let facts = || EmptySeriesFacts {
        rows: candles.len(),
        store_rows_before_window,
        file_state,
        daily_file_state,
        live: &live_outcome,
        roster: roster_gate.as_ref().map(|(c, a)| (c.as_str(), *a)),
        venue,
        period: &period,
        from: query.from.as_deref(),
        to: query.to.as_deref(),
    };
    let empty_reason = empty_series_reason(facts());
    let empty_kind = empty_series_kind(facts());
    // 축 자기서술 — 미장 `store_coverage.to` 와 같은 자리. `count > 0` 인데 계열이
    // 몇 달 얼어 있는 경우(실측 nxt/D 비어있지 않은 1,903개 중 1,295개가 중앙값
    // 45일 지연)는 `empty_reason` 이 잡지 못한다. 0행이 아니기 때문이다.
    let (latest_bar_date, axis_stale_days) = axis_freshness(axis_last_ts, &period, now_kst);

    // 미확정 표식은 **봉 자체의 성질**로 계산한다 — "방금 병합한 행인가"가 아니라
    // "이 봉의 버킷이 아직 진행 중인가". 병합 출처로 판정하면 include_today=0에서
    // 진행 중인 W/M/Y 버킷 봉이 unsettled:false로 나가 거짓 음성이 된다(실측: krx/Y
    // 마지막 행이 20260625로 얼어 있는 진행 중 2026 연봉). 이제 두 경로가 같은
    // 술어를 쓰므로 표식과 include_today 필터가 어긋날 수 없다.
    // 분봉은 날짜 문자열 대신 N9의 두 독립 축(`finality`, `capture_coverage`)과
    // 행 출처만 싣는다. provider t8452 행은 완전한 보정 후보이고, 스토어 행은
    // 확정 과거다. `unsettled` 하나로 둘을 접으면 forming+complete와
    // final+partial을 구분할 수 없어 기각했다. 일봉 계열 응답은 기존 `unsettled`
    // 계약을 그대로 둔다.
    // Current minute identity is server market time, never the browser calendar.
    // Compute it before row rendering so `finality` and `capture_coverage` travel
    // independently on every row (N9-1/N9-2).
    let state_now = judged_at;
    let expected_ts = if let Some(minutes) = candle_store::minute_ncnt(&period) {
        let day_start = now_kst
            .date()
            .and_hms_opt(0, 0, 0)
            .map(crate::candle_time::kst_naive_to_epoch)
            .unwrap_or_else(|| state_now.timestamp());
        let now_ts = crate::candle_time::kst_naive_to_epoch(now_kst);
        let step = i64::from(minutes) * 60;
        Some(day_start + (now_ts - day_start).div_euclid(step) * step)
    } else {
        None
    };
    let current_bar_ts = if let Some(expected) = expected_ts {
        candles
            .iter()
            .find(|row| row.ts == expected)
            .map(|row| row.ts)
    } else {
        store_period.and_then(|p| {
            candles
                .iter()
                .rev()
                .find(|row| unsettled(row.ts, p))
                .map(|row| row.ts)
        })
    };
    let minute_provider_source = format!(
        "ls_t8452_exchgubun_{}",
        candle_store::ls_exchgubun_for_venue(venue)
    );
    let mut unsettled_count = 0usize;
    let rows: Vec<Value> = candles
        .iter()
        .map(|c| {
            let Some(p) = store_period else {
                let provider_row = minute_live_timestamps.contains(&c.ts);
                let acquired = minute_live_acquired.get(&c.ts);
                let stale = acquired.is_some_and(|at| state_now.signed_duration_since(*at).num_seconds() >= 20);
                let finality = if Some(c.ts) == current_bar_ts {
                    "forming"
                } else {
                    "final"
                };
                return json!({
                    "ts": c.ts,
                    "open": c.open,
                    "high": c.high,
                    "low": c.low,
                    "close": c.close,
                    "volume": c.volume,
                    "finality": finality,
                    "capture_coverage": if stale { "partial" } else { "complete" },
                    "stale": stale,
                    "source_acquired_at": acquired.map(DateTime::to_rfc3339),
                    "source": if provider_row { minute_provider_source.as_str() } else { "candle_store" },
                });
            };
            // ts was stored at 00:00 UTC of the calendar date (see ls_rest), so a
            // straight UTC format recovers YYYYMMDD.
            let date = DateTime::from_timestamp(c.ts, 0)
                .map(|dt| format!("{:04}{:02}{:02}", dt.year(), dt.month(), dt.day()))
                .unwrap_or_default();
            let unsettled = unsettled(c.ts, p);
            if unsettled {
                unsettled_count += 1;
            }
            json!({
                "date": date,
                "ts": c.ts,
                "open": c.open,
                "high": c.high,
                "low": c.low,
                "close": c.close,
                "volume": c.volume,
                // 미확정(진행 중) 봉 표식. 모든 행에 명시적으로 실어 소비자가
                // "필드 없음 = 확정"을 추측하지 않아도 되게 한다. 표식은 어디까지나
                // 보조 신호이고, 실제 차단선은 include_today 기본 0이다.
                "unsettled": unsettled,
            })
        })
        .collect();
    let has_stale_rows = rows.iter().any(|row| row["stale"] == true);

    // 현재 버킷 권위 상태. 브라우저가 로컬 날짜나 마지막 행만 보고 추측하지 않게
    // 서버 시장 시계와 실제 응답 행을 한 번에 판정한다.
    let current_bar_state = current_bar_state_for(
        current_bar_ts.is_some(),
        roster_gate.is_some(),
        &live_outcome,
        candle_store::venue_live_window_open(venue, now_kst),
    );
    let retry_after = if current_bar_state == "not_expected" {
        candle_store::until_next_venue_open(venue, now_kst)
    } else if current_bar_state == "present" {
        if store_period.is_some() {
            std::time::Duration::from_secs(30)
        } else {
            std::time::Duration::from_secs(45)
        }
    } else {
        std::time::Duration::ZERO
    };
    let retry_at = state_now
        + chrono::Duration::from_std(retry_after).unwrap_or_else(|_| chrono::Duration::zero());
    let expected_bucket = expected_ts
        .map(|ts| ts.to_string())
        .unwrap_or_else(|| now_kst.format("%Y%m%d").to_string());
    let current_bar_source = current_bar_ts.map(|ts| {
        if Some(ts) == live_ts {
            format!(
                "ls_t8451_exchgubun_{}",
                candle_store::ls_exchgubun_for_venue(venue)
            )
        } else if minute_live_bars > 0 {
            format!(
                "ls_t8452_exchgubun_{}",
                candle_store::ls_exchgubun_for_venue(venue)
            )
        } else {
            "candle_store".to_string()
        }
    });
    let skipped_reason = matches!(
        live_outcome,
        crate::series_fetch::LiveLegOutcome::SkippedByGuard
    )
    .then(|| {
        if !include_today {
            "include_today_disabled"
        } else if roster_gate.is_some() {
            "axis_not_listed"
        } else {
            "live_window_closed_or_store_current"
        }
    });
    let provider_error_message = live_outcome.failure().map(crate::util::redact_provider_message);
    let provider_error_class = provider_error_message.as_ref().map(|_| {
        if store_period.is_some() {
            "ls_t8451"
        } else {
            "ls_t8452"
        }
    });
    let mut response = json!({
        "code": code,
        "period": period,
        "venue": venue,
        "count": rows.len(),
        "include_today": include_today,
        "unsettled_count": unsettled_count,
        // 오늘 봉을 실제로 붙였을 때만 그 출처를 남긴다(축 확인용). unified 도 이제
        // LS `exchgubun=U`를 그대로 쓰므로 세 축이 같은 라벨 규칙이다. U가 빈 경우도
        // K·N 합성으로 내려가지 않는다 — 확정 no-row/error는 exact 축 관측이다.
        "unsettled_source": live_ts.map(|_| {
            format!("ls_t8451_exchgubun_{}", candle_store::ls_exchgubun_for_venue(venue))
        }),
        // 분봉 오늘 봉을 실제로 얹었을 때만 그 출처/개수를 남긴다 — 통합 분봉은
        // 이 경로(exchgubun=U)가 곧 정본이라, 이 값이 비어 있으면 겹치는 분 버킷에
        // KRX-open/close 근사가 쓰였다는 뜻이다(synthesize_unified_minute_bar).
        "minute_live_source": (minute_live_bars > 0).then(|| {
            format!("ls_t8452_exchgubun_{}", candle_store::ls_exchgubun_for_venue(venue))
        }),
        "minute_live_bars": minute_live_bars,
        // **왜 0행인가** — 행이 있으면 `null`. 미장 차트(`ls_overseas_chart`)와 같은
        // 이름·같은 의미이고, 게이트웨이는 이 문장을 통과만 시킨다. 이 필드가 없어서
        // 프론트는 "이 축엔 봉이 없다"(참말)와 "조회가 안 됐다"를 구분하지 못했고,
        // 그래서 NX 0행을 만나면 조용히 UN → J 로 축을 바꿨다(CLAUDE.md 11·12).
        "empty_reason": empty_reason,
        // 기계 분기용 어휘(미장과 같은 표). `axis_empty` 만 프론트 축 폴백을 멈춘다 —
        // `not_ingested` 에서 멈추면 우리 적재 결손 때문에 사용자가 보던 곡선이
        // 빈 차트로 바뀐다(규칙 15).
        "empty_kind": empty_kind,
        // 이 축이 아는 가장 최근 봉의 날짜(YYYYMMDD)와 오늘까지의 **캘린더** 일수.
        // 0행이 아니어도 계열이 얼어 있으면 화면이 그 사실을 말해야 한다.
        "latest_bar_date": latest_bar_date,
        "axis_stale_days": axis_stale_days,
        "current_bar_state": current_bar_state,
        "current_bar_ts": current_bar_ts,
        "expected_bucket": expected_bucket,
        "state_as_of": state_now.to_rfc3339(),
        "retry_at": minute_retry_after.unwrap_or(retry_at).to_rfc3339(),
        "current_bar_source": current_bar_source,
        "current_bar_finality": (store_period.is_none() && current_bar_ts.is_some()).then_some("forming"),
        // N17 proof state is independent from the compatibility/display field
        // above. t8451/t8452 do not publish a correction-end proof, so direct
        // D/W/M rows remain provisional and an open minute remains forming.
        "provider_finality": crate::provider_finality::current_provider_finality(
            current_bar_ts.is_some(),
            store_period.is_none(),
        ).as_str(),
        "provider_captured_at": current_bar_ts.map(|_| state_now.to_rfc3339()),
        "period_seed": crate::provider_finality::period_seed_scope(&period),
        "current_bar_capture_coverage": (store_period.is_none() && current_bar_ts.is_some()).then_some("complete"),
        // N0 관측성 계약. enum은 provider 문장과 독립된 고정 어휘다.
        "trading_date": now_kst.format("%Y-%m-%d").to_string(),
        "expected_source_axis": candle_store::ls_exchgubun_for_venue(venue),
        "live_leg_outcome": live_outcome.outcome(),
        "live_leg_rows": live_outcome.rows(),
        "skipped_reason": skipped_reason,
        "provider_error_class": provider_error_class,
        "provider_error_message": provider_error_message,
        // NXT 로스터 게이트가 발동했을 때 그 판정 근거의 커버 범위(YYYYMMDD).
        // 행이 있거나 게이트 미발동이면 null. covers_to 이후 상장·신규 편입은 판정
        // 밖이라는 한계를 소비자가 알 수 있게 나이를 노출한다.
        "roster_covers_to": roster_gate.as_ref().map(|(c, _)| c.clone()),
        "candles": rows,
        "stale": has_stale_rows,
        // E1 typed request echo. Null means the requested historical range was
        // served (or the NXT roster supplied a truthful empty-axis decision).
        "backfill_request": store_miss_request,
        // PLAN-v0.3 §3.2: 결손이지만 요청을 만들지 않은 사유(수집 대상 아님·휴지통·확인 불가).
        "not_collected": not_collected,
    });
    if let Some(admission) = minute_admission.as_object() {
        for (key, value) in admission {
            response[key] = value.clone();
        }
    }
    if has_stale_rows {
        response["stale_reason"] = json!("retained_prefix_expired");
    }
    Ok((response, authority))
}

fn load_domestic_store_proven(
    state: &EngineState,
    snapshot: &crate::historical_reader::HistoricalReadSnapshot,
    venue: &str,
    code: &str,
    timeframe: &str,
    required_range: (Option<i64>, Option<i64>),
    tail_rows: Option<usize>,
) -> Result<Vec<crate::candle::Candle>, String> {
    let (required_start_ts, required_end_ts) = required_range;
    let period = domestic_backing_period(&state.data_root, venue, code, timeframe)?;
    let key = crate::historical_reader::HistoricalKey {
        asset: crate::historical_reader::AssetClass::EquityKr,
        market: venue.to_string(),
        symbol: code.to_string(),
        timeframe: period,
        physical_id: None,
        identity_map_revision: None,
    };
    let view = format!("desk:{venue}:{timeframe}:tail={tail_rows:?}");
    state
        .historical_candles
        .load_required_http(
            &state.data_root,
            key.clone(),
            &view,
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
                let candles = match tail_rows {
                    Some(rows) => candle_store::read_for_timeframe_tail(
                        &state.data_root,
                        venue,
                        code,
                        timeframe,
                        rows,
                    ),
                    None => {
                        candle_store::read_for_timeframe(&state.data_root, venue, code, timeframe)
                    }
                };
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

fn domestic_backing_period(
    data_root: &str,
    venue: &str,
    code: &str,
    timeframe: &str,
) -> Result<String, String> {
    if let Some(minutes) = candle_store::minute_ncnt(timeframe) {
        let direct = format!("{minutes}m");
        let key = crate::historical_reader::HistoricalKey {
            asset: crate::historical_reader::AssetClass::EquityKr,
            market: venue.to_string(),
            symbol: code.to_string(),
            timeframe: direct.clone(),
            physical_id: None,
            identity_map_revision: None,
        };
        let direct_has_rows = key
            .store_path(data_root)
            .ok()
            .and_then(|path| std::fs::metadata(path).ok())
            .is_some_and(|metadata| metadata.len() > 0);
        return Ok(if direct_has_rows || minutes == 1 {
            direct
        } else {
            "1m".to_string()
        });
    }
    candle_store::period_for_timeframe(timeframe)
        .map(str::to_string)
        .ok_or_else(|| format!("historical_data_unavailable: unsupported timeframe {timeframe}"))
}

/// `SkippedByGuard`는 현재 봉이 없다는 관측이 아니라 조회를 생략했다는 사실이다.
/// 따라서 명시적인 로스터 제외나 닫힌 장의 실제 NoBar만 `not_expected`가 된다.
fn current_bar_state_for(
    current_exists: bool,
    roster_excluded: bool,
    live_outcome: &crate::series_fetch::LiveLegOutcome,
    venue_open: bool,
) -> &'static str {
    if current_exists {
        "present"
    } else if roster_excluded
        || (matches!(
            live_outcome,
            crate::series_fetch::LiveLegOutcome::NoBarInBucket
        ) && !venue_open)
    {
        "not_expected"
    } else {
        "missing_retryable"
    }
}

/// [`empty_series_reason`] 의 입력. 게이트웨이가 볼 수 없는 사실만 모아 둔 것이라
/// 사유 문장은 반드시 코어엔진에서 만들어져야 한다.
struct EmptySeriesFacts<'a> {
    /// 응답에 실제로 실린 행 수.
    rows: usize,
    /// 창(from/to/limit) 필터 **전** 스토어가 준 행 수.
    store_rows_before_window: usize,
    file_state: candle_store::SeriesFileState,
    /// 분봉 요청일 때만 채운다 — 같은 축 **일봉**의 파일 상태.
    daily_file_state: Option<candle_store::SeriesFileState>,
    live: &'a crate::series_fetch::LiveLegOutcome,
    /// NXT 로스터 게이트 발동 시 `(covers_to, age_days)` — 거래소 원천 명단 밖
    /// 코드라는 **단정 가능한** 근거. nxt 축 + 스토어 0행에서만 채워진다.
    roster: Option<(&'a str, i64)>,
    venue: &'a str,
    period: &'a str,
    from: Option<&'a str>,
    to: Option<&'a str>,
}

/// 축 라벨 — 화면 문구에 그대로 실린다(프론트 `AXIS_LABEL` 과 같은 어휘).
fn venue_label(venue: &str) -> &'static str {
    match candle_store::normalize_venue(venue) {
        "nxt" => "NXT",
        "unified" => "통합(KRX+NXT)",
        _ => "KRX 정규장",
    }
}

fn period_label(period: &str) -> String {
    match candle_store::period_for_timeframe(period) {
        Some("D") => "일봉".to_string(),
        Some("W") => "주봉".to_string(),
        Some("M") => "월봉".to_string(),
        Some("Y") => "년봉".to_string(),
        _ => match candle_store::minute_ncnt(period) {
            Some(n) => format!("{n}분봉"),
            None => format!("{period} 봉"),
        },
    }
}

/// **왜 0행인가**를 한 문장으로. 행이 있으면 `None`.
///
/// ## 문구가 주장할 수 있는 것의 한계 (데이터 날조 금지)
/// 우리가 아는 사실은 (a) 그 축·주기의 CSV 파일 상태, (b) 창 필터 전 행수,
/// (c) 오늘 봉 LS 프로브 결과뿐이다. 이것으로 **"이 종목은 NXT 에서 거래되지
/// 않는다"는 말할 수 없다** — 상장/거래 사실에 대한 진술이고, 실측상 nxt/D 스토어는
/// 2026-07-01 에 멈춘 갱신 결손 상태(비어 있지 않은 1,903개 중 1,295개가 같은 날짜)라
/// 빈 파일이 곧 무체결이라는 추론도 성립하지 않는다. 그래서 최대치는
/// **"이 축에 적재된/조회된 봉이 없다"** 까지다.
///
/// 우선순위(미장 `ls_overseas_chart::render` 와 같은 순서):
///  1. 라이브 레그가 실패했다 → 그 사실이 먼저다(장애를 "자료 없음"으로 접지 않는다).
///  2. 스토어에 행이 있었는데 창 필터로 비었다 → 구간 문제다.
///  3. 파일이 없다 → 아직 적재 대상이 된 적이 없다.
///  4. 파일이 있는데 0행 → 적재를 돌렸고 빈 결과를 받았다.
fn empty_series_reason(f: EmptySeriesFacts<'_>) -> Option<String> {
    empty_series_verdict(f).map(|(reason, _)| reason)
}

/// **기계 분기용 어휘.** 미장 `ls_overseas_chart::render` 와 **같은 표**를 쓴다 —
/// 한쪽에만 넣으면 그 순간 계약이 갈리고 프론트가 시장마다 다른 규칙을 갖게 된다.
///
///  - `fetch_failed` : 조회가 실패했다 → 소비자는 더 넓은 문맥으로 폴백해도 된다(규칙 13).
///  - `window`       : 요청 구간에만 없다 → 전체에는 봉이 있다.
///  - `not_ingested` : **우리가 아직 적재하지 않았다** → 우리 결손이지 시장 사실이
///    아니다. 여기서 폴백을 끊으면 사용자가 보던 곡선이 빈 차트로 바뀐다(규칙 15).
///  - `axis_empty`   : 그 축을 조회했고 자료가 없다 → **폴백을 멈추고 고지한다**.
fn empty_series_kind(f: EmptySeriesFacts<'_>) -> Option<&'static str> {
    empty_series_verdict(f).map(|(_, kind)| kind)
}

fn empty_series_verdict(f: EmptySeriesFacts<'_>) -> Option<(String, &'static str)> {
    if f.rows > 0 {
        return None;
    }
    let axis = venue_label(f.venue);
    let unit = period_label(f.period);
    if let Some(err) = f.live.failure() {
        return Some((
            format!("{axis} {unit} 오늘 봉 조회 실패 — {err}"),
            empty_kind::FETCH_FAILED,
        ));
    }
    if f.store_rows_before_window > 0 {
        let window = match (f.from, f.to) {
            (Some(a), Some(b)) if !a.is_empty() && !b.is_empty() => format!("({a}~{b})"),
            (Some(a), _) if !a.is_empty() => format!("({a}~)"),
            (_, Some(b)) if !b.is_empty() => format!("(~{b})"),
            _ => String::new(),
        };
        return Some((
            format!(
                "{axis} 요청 구간{window}에 {unit}이 없습니다 — 이 축에는 {}봉이 적재돼 있습니다",
                f.store_rows_before_window
            ),
            empty_kind::WINDOW,
        ));
    }
    // NXT 로스터 게이트(A1) — 명단 밖 코드는 **단정할 수 있다**: 거래소 공개 일별
    // 원천(개장 2025-03-04~covers_to 전 거래일)에 한 번도 체결이 집계되지 않았다.
    // "거래되지 않습니다"류 상장 사실 진술을 금지하던 위 한계는 스토어/프로브만
    // 근거일 때의 것이고, 이 분기는 거래소 원천이 근거라 예외다 — 대신 covers_to
    // 이후의 편입 가능성 한계를 반드시 함께 말한다. `axis_empty` 라 프론트 폴백이
    // 멈춘다(정확히 의도된 동작 — NXT 탭에 KRX 곡선을 그리지 않는다).
    if let Some((covers_to, _age_days)) = f.roster {
        return Some((
            format!(
                "NXT 구간에 {unit}이 없습니다 — 이 종목은 넥스트레이드 매매체결 대상이 아닙니다\
                 (거래소 공개 일별 원천, 개장 2025-03-04~{covers_to} 전 거래일 기준). \
                 {covers_to} 이후 상장·신규 편입 가능성은 반영되지 않습니다"
            ),
            empty_kind::AXIS_EMPTY,
        ));
    }
    // 분봉이 비었는데 **같은 축 일봉에는 파일이 차 있는** 경우. 분봉 백필이 미완주
    // (실측 nxt:*:1m completed 3,014 / errors 2,070)라 "체결이 없다"로 읽히는 문장을
    // 쓰면 안 된다 — 일봉 탭에 데이터가 있다는 사실까지 함께 말한다.
    if f.daily_file_state == Some(candle_store::SeriesFileState::HasBytes) {
        return Some((
            format!(
                "{axis} {unit}이 아직 적재되지 않았습니다 — 같은 축 일봉에는 데이터가 있습니다"
            ),
            empty_kind::NOT_INGESTED,
        ));
    }
    match f.file_state {
        candle_store::SeriesFileState::Missing => Some((
            format!(
                "{axis} {unit}이 아직 적재되지 않았습니다 — 이 종목·축은 캔들 적재 대상이 된 적이 없습니다"
            ),
            empty_kind::NOT_INGESTED,
        )),
        // "거래가 없다"가 아니라 "조회되지 않는다"까지만 말한다(위 한계 참조).
        // 오늘 봉을 실제로 물어 확정 답을 받았을 때만 그 사실을 덧붙인다 —
        // 가드가 LS 를 안 부른 구간(휴장·장전)에서는 근거가 하나뿐이다.
        _ if f.live.confirmed_no_bar() => Some((
            format!("{axis} 구간에 {unit}이 없습니다 — 적재된 봉이 없고 오늘 LS 조회도 0건입니다"),
            empty_kind::AXIS_EMPTY,
        )),
        _ => Some((
            format!(
                "{axis} 구간에 {unit}이 없습니다 — 이 종목의 {axis} 체결 기록이 조회되지 않습니다"
            ),
            empty_kind::AXIS_EMPTY,
        )),
    }
}

/// 축 신선도 — `(latest_bar_date, axis_stale_days)`.
///
/// **캘린더 일수**다(거래일이 아니다). 엔진에 국장 휴장 달력이 없어 거래일 지연을
/// 정확히 셀 수 없고, 없는 달력을 지어내는 것보다 단위를 밝히는 쪽이 정직하다.
/// 그래서 소비자는 주말·연휴를 흡수할 만큼 넉넉한 임계를 써야 한다.
///
/// W/M/Y 는 진행 중 버킷이 그 버킷의 마지막 거래일에 스탬프되므로 지연 계산이
/// 의미가 없다 — `None` 을 돌려 소비자가 고지하지 않게 한다.
fn axis_freshness(
    last_ts: Option<i64>,
    period: &str,
    now_kst: chrono::NaiveDateTime,
) -> (Option<String>, Option<i64>) {
    let daily = candle_store::period_for_timeframe(period);
    if matches!(daily, Some("W") | Some("M") | Some("Y")) {
        return (None, None);
    }
    let Some(ts) = last_ts else {
        return (None, None);
    };
    // 일봉 ts 는 그 날짜의 UTC 자정, 분봉 ts 는 절대 시각(KST 벽시계)이다.
    let date = if daily.is_some() {
        DateTime::from_timestamp(ts, 0).map(|dt| dt.date_naive())
    } else {
        DateTime::from_timestamp(ts, 0)
            .map(|dt| dt.with_timezone(&crate::util::kst_offset()).date_naive())
    };
    let Some(date) = date else {
        return (None, None);
    };
    (
        Some(format!(
            "{:04}{:02}{:02}",
            date.year(),
            date.month(),
            date.day()
        )),
        Some((now_kst.date() - date).num_days().max(0)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::time::{Duration, Instant};

    #[test]
    fn bt122_r2_historical_read_error_response_separates_transient_busy_from_invalid_store() {
        use crate::historical_reader::HistoricalReadError as E;
        let (status, Json(body)) = historical_read_error_response(E::TransientBusy {
            path: "x.csv".into(),
            reason: "parser occupied".into(),
        });
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(body["code"], "storage_temporarily_busy");
        assert_eq!(body["retryable"], true);
        assert!(body["message"].as_str().unwrap().contains("parser occupied"));
        let (status, Json(body)) = historical_read_error_response(E::InvalidStore {
            path: "x.csv".into(),
            line: 0,
            reason: "corrupt".into(),
        });
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(body["code"], "historical_read_failed");
        assert!(body.get("retryable").is_none());
    }

    #[test]
    fn bt151_http_recovery_pending_timeout_returns_retryable_503() {
        use crate::historical_reader::{AssetClass, HistoricalKey};
        let (_fixture, owner, root) = crate::series_ledger_store::test_empty_physical_store();
        crate::collection_targets::test_admit(std::path::Path::new(&root), &["005930"], &[]);
        let key = HistoricalKey {
            asset: AssetClass::EquityKr,
            market: "krx".into(),
            symbol: "005930".into(),
            timeframe: "D".into(),
            physical_id: None,
            identity_map_revision: None,
        };
        let path = key.store_path(&root).unwrap();
        let c = crate::candle_wal::coordinate(&root, &path).unwrap();
        owner.set_projection_pending(&c, Some("projection_incomplete"));
        let guard = owner.begin_active_commit(&c);
        let state = n7s9_2f_engine(std::path::Path::new(&root), None);
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let response = crate::historical_reader::with_retry_limits(
            Duration::from_millis(500),
            Duration::from_millis(120),
            || {
                runtime.block_on(historical_candles_read(
                    State(state),
                    Path(("equity_kr".into(), "krx".into(), "005930".into())),
                    Query(HistoricalCandlesQuery {
                        timeframe: Some("D".into()),
                        from: None,
                        to: None,
                        required_end: None,
                        limit: Some(10),
                    }),
                ))
            },
        );
        drop(guard);
        owner.set_projection_pending(&c, None);
        let error = match response {
            Ok(_) => panic!("recovery pending timeout must return HTTP 503"),
            Err(error) => error,
        };
        assert_eq!(error.0, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(error.1 .0["code"], "storage_temporarily_busy");
        assert_eq!(error.1 .0["retryable"], true);
    }

    #[tokio::test(flavor = "current_thread")]
    async fn bt124_r1b_legacy_missing_file_read_registers_off_tokio_runtime_thread() {
        let runtime_tid = std::thread::current().id();
        let root_dir = crate::test_temp::TestTempDir::new("bt124-r1b-store-routes");
        let root = root_dir.to_path_buf();
        crate::collection_targets::test_admit(&root, &["000660"], &[]);
        let state = n7s9_2f_engine(&root, None);
        let query = CandlesReadQuery { _window: None, period: Some("D".into()),
            venue: Some("krx".into()), from: None, to: None,
            limit: Some(10), include_today: Some("0".into()) };
        // No store file: read_series -> read_required -> emit_store_miss -> register_required.
        let error = candles_read_legacy(State(state), Path("000660".into()), Query(query)).await.unwrap_err();
        assert_eq!(error.0, StatusCode::SERVICE_UNAVAILABLE);
        let threads: Vec<_> = crate::candle_ingestion::REGISTER_REQUIRED_THREADS.lock().unwrap().iter()
            .filter(|(symbol, _)| symbol == "000660").map(|(_, tid)| *tid).collect();
        assert!(!threads.is_empty());
        assert!(threads.iter().all(|tid| *tid != runtime_tid));
    }

    #[tokio::test(flavor = "current_thread")]
    async fn bt124_r1_legacy_store_miss_registers_off_tokio_runtime_thread() {
        let runtime_tid = std::thread::current().id();
        let root_dir = crate::test_temp::TestTempDir::new("bt124-r1-store-routes");
        let root = root_dir.to_path_buf();
        crate::collection_targets::test_admit(&root, &["005930"], &[]);
        let path = root.join("candle-store/krx/D/005930.csv");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, "1740960000,10,12,9,11,0\n").unwrap();
        let state = n7s9_2f_engine(&root, None);
        // The stored day does not reach `to`: coverage is short, so the handler
        // itself submits the store-miss request.
        let query = CandlesReadQuery { _window: None, period: Some("D".into()),
            venue: Some("krx".into()), from: None, to: Some("20260903".into()),
            limit: Some(10), include_today: Some("0".into()) };
        let value = candles_read_legacy(State(state), Path("005930".into()), Query(query)).await.unwrap().0;
        assert_eq!(value["backfill_request"]["source"], "consumer_store_miss", "{value}");
        let threads: Vec<_> = crate::candle_ingestion::REGISTER_REQUIRED_THREADS.lock().unwrap().iter()
            .filter(|(symbol, _)| symbol == "005930").map(|(_, tid)| *tid).collect();
        assert!(!threads.is_empty());
        assert!(threads.iter().all(|tid| *tid != runtime_tid));
    }

    #[tokio::test]
    async fn degate_i_stored_values_without_calendar_match_calendar_control() {
        let root_dir = crate::test_temp::TestTempDir::new("degate-i-read");
        let root = root_dir.to_path_buf();
        let ts = 1740960060_i64; // 2025-03-03 09:01 KST
        for (period, rows) in [
            ("1m", format!("{ts},10,12,9,11,2\n{},11,15,10,14,3\n", ts + 120)),
            ("D", "1740960000,10,12,9,11,0\n".into()),
        ] {
            let path = root.join(format!("candle-store/krx/{period}/005930.csv"));
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, rows).unwrap();
        }
        let state = n7s9_2f_engine(&root, None);
        let read = |state: Arc<EngineState>, period: &str, day: Option<&str>| {
            let query = CandlesReadQuery { _window: None, period: Some(period.into()),
                venue: Some("krx".into()), from: day.map(str::to_owned), to: day.map(str::to_owned),
                limit: Some(10), include_today: Some("0".into()) };
            async move { candles_read_legacy(State(state), Path("005930".into()), Query(query)).await.unwrap().0 }
        };
        let mut before = Vec::new();
        for day in [None, Some("20250303")] {
            for (period, expected) in [
                ("1m", vec![(ts,10.,12.,9.,11.,2.), (ts+120,11.,15.,10.,14.,3.)]),
                ("3m", vec![(ts+120,10.,15.,9.,14.,5.)]),
                ("D", vec![(1740960000,10.,12.,9.,11.,0.)]),
            ] {
                let value = read(state.clone(), period, day).await;
                let actual: Vec<_> = value["candles"].as_array().unwrap().iter().map(|c|
                    (c["ts"].as_i64().unwrap(), c["open"].as_f64().unwrap(), c["high"].as_f64().unwrap(),
                    c["low"].as_f64().unwrap(), c["close"].as_f64().unwrap(), c["volume"].as_f64().unwrap())).collect();
                assert_eq!(actual, expected, "{period}/{day:?}");
                before.push((period, day, serde_json::to_vec(&value["candles"]).unwrap()));
            }
        }
        let empty = read(state.clone(), "3m", Some("20250304")).await;
        assert_eq!(empty["count"], 0);
        assert!(empty["candles"].as_array().unwrap().is_empty());
        assert!(!root.join("shared/market-calendar/market-ledger.json").exists());
        assert!(!root.join("shared/market-calendar/frozen").exists());
        assert!(!root.join("candle-ingestion/row-proofs").exists());
        let calendar = root.join("shared/market-calendar/market-ledger.json");
        std::fs::create_dir_all(calendar.parent().unwrap()).unwrap();
        let entries = crate::candle_expectations::tests::period_calendar("20250303", "20250304");
        std::fs::write(calendar, serde_json::to_vec(&json!({"schema_version":2,
            "generated_at":"2026-11-11T00:00:00Z", "entries":entries.0.values().collect::<Vec<_>>()})).unwrap()).unwrap();
        for (period, day, bytes) in before {
            assert_eq!(serde_json::to_vec(&read(state.clone(), period, day).await["candles"]).unwrap(), bytes);
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn b26_explicit_invalid_backfill_scope_does_not_start_or_reset_either_market() {
        let root_dir = crate::test_temp::TestTempDir::new("b26-invalid-periods");
        let root = root_dir.to_path_buf();
        let state = n7s9_2f_engine(&root, None);
        let spy = crate::backfill_util::test_watch_worker_starts(&state.data_root);
        let us_path = root.join("candle-store/_us_progress.json");
        let kr_path = root.join("candle-store/_progress.json");
        let update_path = root.join("candle-store/_update.json");
        let us_before = br#"{"completed":["us:AAPL:1m"],"resume_edate":{"us:AAPL:1m":"20261123"}}"#;
        let kr_before = br#"{"completed":["krx:005930:1m"],"current":"krx:005930:1m"}"#;
        let update_before = br#"{"next_key":"krx:005930:1m"}"#;
        std::fs::create_dir_all(us_path.parent().unwrap()).unwrap();
        std::fs::write(&us_path, us_before).unwrap();
        std::fs::write(&kr_path, kr_before).unwrap();
        std::fs::write(&update_path, update_before).unwrap();
        let query = json!({"periods":"bogus","force":true});
        let us = us_candle_backfill_start(State(state.clone()), Query(serde_json::from_value(query.clone()).unwrap())).await.0;
        let kr = candle_backfill_start(State(state), Query(serde_json::from_value(query).unwrap())).await.0;
        for response in [us, kr] {
            assert_eq!(response["status"], "invalid_periods");
            assert_eq!(response["periods"], json!([]));
        }
        assert!(spy.snapshot().is_empty(), "no request may reach either worker");
        assert_eq!(std::fs::read(us_path).unwrap(), us_before);
        assert_eq!(std::fs::read(kr_path).unwrap(), kr_before);
        assert_eq!(std::fs::read(update_path).unwrap(), update_before);
    }

    #[tokio::test]
    async fn bt164_memory_error_lanes_are_isolated_across_status_apis() {
        let _serial = crate::test_update_gate::kr().await;
        let _us_progress_serial = crate::us_candle_store::progress_test_guard();
        crate::us_candle_store::test_common::reset_progress_caches();
        let root_dir = crate::test_temp::TestTempDir::new("bt164-memory-lanes");
        let root = root_dir.to_path_buf();
        let root_s = root.to_str().unwrap();
        std::fs::create_dir_all(root.join("candle-store")).unwrap();
        let mut backfill = crate::candle_store::BackfillProgress::default();
        backfill.last_error = Some("krx:005930:D: basis_mismatch: real backfill failure".into());
        std::fs::write(
            root.join("candle-store/_progress.json"),
            serde_json::to_vec(&backfill).unwrap(),
        )
        .unwrap();
        let state = n7s9_2f_engine(&root, None);
        let maintenance = crate::candle_store::collection_gate::maintenance(root_s).unwrap();
        let start = candle_update_start(
            State(state.clone()),
            Query(serde_json::from_value(json!({"periods": "D"})).unwrap()),
        )
        .await
        .0;
        assert_eq!(start["status"], json!("started"), "{start}");
        while crate::candle_store::update_is_running() {
            tokio::task::yield_now().await;
        }
        drop(maintenance);

        let kr_update = candle_update_status(State(state.clone())).await.0;
        assert!(
            kr_update["last_error"].as_str().is_some_and(|reason| reason.contains("collector:")),
            "{kr_update}"
        );
        let kr_backfill = candle_backfill_status(State(state.clone())).await.0;
        assert_eq!(
            kr_backfill["last_error"],
            json!("krx:005930:D: basis_mismatch: real backfill failure"),
            "another lane's memory error must not mask the backfill file failure"
        );
        let us_backfill = us_candle_backfill_status(State(state.clone())).await.0;
        assert!(us_backfill["last_error"].is_null(), "{us_backfill}");
        let us_update = us_candle_update_status(State(state.clone())).await.0;
        assert!(us_update["last_error"].is_null(), "{us_update}");

        // KR backfill admission success clears only its own lane.
        let _owner = crate::series_ledger_store::test_owner(root_s);
        crate::backfill_util::record_memory_startup_error(
            root_s,
            crate::backfill_util::StartupTask::KrBackfill,
            "collector: kr-backfill-denied",
        );
        crate::backfill_util::record_memory_startup_error(
            root_s,
            crate::backfill_util::StartupTask::UsUpdate,
            "collector: us-update-denied",
        );
        assert!(crate::candle_store::spawn_backfill_external(
            state.clone(),
            vec!["krx".into()],
            vec!["D".into()],
            0,
            false,
        ));
        while crate::candle_store::is_running() {
            tokio::task::yield_now().await;
        }
        assert_eq!(
            crate::backfill_util::memory_startup_error(
                root_s,
                crate::backfill_util::StartupTask::KrBackfill,
            ),
            None,
            "KR backfill admitted clears its own memory reason"
        );
        assert!(crate::backfill_util::memory_startup_error(
            root_s,
            crate::backfill_util::StartupTask::KrUpdate,
        )
        .is_some(), "KR backfill admission must not clear KR update reason");
        assert!(crate::backfill_util::memory_startup_error(
            root_s,
            crate::backfill_util::StartupTask::UsUpdate,
        )
        .is_some(), "KR backfill admission must not clear US update reason");
        crate::us_candle_store::test_common::reset_progress_caches();
    }

    #[tokio::test]
    async fn bt161_gate_refusal_status_is_distinct_for_kr_and_us() {
        let root_dir = crate::test_temp::TestTempDir::new("bt161-gate-refusal");
        let root = root_dir.to_path_buf();
        let state = n7s9_2f_engine(&root, None);
        let maintenance = crate::candle_store::collection_gate::maintenance(root.to_str().unwrap()).unwrap();
        let query = json!({"periods": "D"});
        let us = us_candle_backfill_start(
            State(state.clone()),
            Query(serde_json::from_value(query.clone()).unwrap()),
        )
        .await
        .0;
        assert_eq!(us["status"], json!("collectors_paused"), "{us}");
        let kr = candle_backfill_start(
            State(state.clone()),
            Query(serde_json::from_value(query.clone()).unwrap()),
        )
        .await
        .0;
        assert_eq!(kr["status"], json!("collectors_paused"), "{kr}");
        let deepen = us_candle_deepen_start(
            State(state.clone()),
            Query(serde_json::from_value(json!({})).unwrap()),
        )
        .await
        .0;
        assert_eq!(deepen["status"], json!("collectors_paused"), "{deepen}");
        drop(maintenance);
        crate::candle_store::collection_gate::begin_shutdown(root.to_str().unwrap());
        let us = us_candle_backfill_start(
            State(state.clone()),
            Query(serde_json::from_value(query.clone()).unwrap()),
        )
        .await
        .0;
        assert_eq!(us["status"], json!("shutting_down"), "{us}");
        let kr = candle_backfill_start(
            State(state.clone()),
            Query(serde_json::from_value(query).unwrap()),
        )
        .await
        .0;
        assert_eq!(kr["status"], json!("shutting_down"), "{kr}");
        let deepen = us_candle_deepen_start(
            State(state.clone()),
            Query(serde_json::from_value(json!({})).unwrap()),
        )
        .await
        .0;
        assert_eq!(deepen["status"], json!("shutting_down"), "{deepen}");
    }

    #[tokio::test]
    async fn market_ingestion_routes_delegate_kr_us_and_reject_other_markets() {
        let root_dir = crate::test_temp::TestTempDir::new("market-ingest-dispatch");
        let root = root_dir.to_path_buf();
        let state = n7s9_2f_engine(&root, None);
        let body = |r: Response| async move {
            let status = r.status();
            let bytes = axum::body::to_bytes(r.into_body(), usize::MAX).await.unwrap();
            (status, serde_json::from_slice::<Value>(&bytes).unwrap())
        };
        for market in ["kr", " US ", "Kr"] {
            let r = market_backfill_start(
                State(state.clone()),
                Path(market.into()),
                RawQuery(Some("periods=bogus&force=true".into())),
            )
            .await;
            let (status, v) = body(r).await;
            assert_eq!(status, StatusCode::OK, "{market}");
            assert_eq!(v["status"], "invalid_periods", "{market}");
        }
        for market in ["jp", ""] {
            let r = market_backfill_start(State(state.clone()), Path(market.into()), RawQuery(None)).await;
            let (status, v) = body(r).await;
            assert_eq!(status, StatusCode::BAD_REQUEST);
            assert_eq!(v["error"], "unsupported market");
            for r in [
                market_backfill_status(State(state.clone()), Path(market.into())).await,
                market_update_start(State(state.clone()), Path(market.into()), RawQuery(None)).await,
                market_update_status(State(state.clone()), Path(market.into()), RawQuery(None)).await,
            ] {
                assert_eq!(r.status(), StatusCode::BAD_REQUEST);
            }
        }
        for market in ["kr", "us"] {
            assert_eq!(
                market_backfill_status(State(state.clone()), Path(market.into())).await.status(),
                StatusCode::OK
            );
            assert_eq!(
                market_update_status(State(state.clone()), Path(market.into()), RawQuery(None)).await.status(),
                StatusCode::OK
            );
        }
    }

    #[tokio::test]
    async fn market_update_status_summary_projects_scalars_without_large_maps() {
        let root_dir = crate::test_temp::TestTempDir::new("bt-d571-update-summary");
        let root = root_dir.to_path_buf();
        let state = n7s9_2f_engine(&root, None);
        std::fs::create_dir_all(root.join("candle-store")).unwrap();
        let update = json!({
            "running": true,
            "target_date": "2026-12-19",
            "total": 30,
            "done": 12,
            "errors": 2,
            "current": "krx:005930:D",
            "next_key": "krx:000660:D",
            "periods": ["D", "1m"],
            "venues": ["krx"],
            "throttle_ms": 250,
            "started_at": "2026-12-19T23:00:00Z",
            "updated_at": "2026-12-20T00:00:00Z",
            "finished_at": null,
            "stopped_because": "",
            "last_error": "checkpoint error",
            "campaign_id": "camp-1",
            "coordinates": {"krx:005930:D": {"bucket_id": "2026-12-19"}},
            "alerts": {"a": {"count": 1}},
            "failures": {"k": {"attempts": 2}},
            "daily_targets": {"krx": {"date": "2026-12-19"}},
        });
        std::fs::write(
            root.join("candle-store/_update.json"),
            serde_json::to_vec(&update).unwrap(),
        )
        .unwrap();
        for raw in ["summary=1", "summary=true"] {
            let response = market_update_status(
                State(state.clone()),
                Path("kr".into()),
                RawQuery(Some(raw.into())),
            )
            .await;
            assert_eq!(response.status(), StatusCode::OK);
            let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
                .await
                .unwrap();
            let body: Value = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(body["checkpoint_running"], json!(true), "{body}");
            assert_eq!(body["target_date"], json!("2026-12-19"));
            assert_eq!(body["total"], json!(30));
            assert_eq!(body["done"], json!(12));
            assert_eq!(body["errors"], json!(2));
            assert_eq!(body["current"], json!("krx:005930:D"));
            assert_eq!(body["next_key"], json!("krx:000660:D"));
            assert_eq!(body["campaign_id"], json!("camp-1"));
            assert_eq!(body["last_error"], json!("checkpoint error"));
            for key in ["coordinates", "alerts", "failures", "daily_targets"] {
                assert!(body.get(key).is_none(), "{key} leaked: {body}");
            }
        }
    }

    #[test]
    fn include_today_default_differs_per_market_but_explicit_values_are_shared() {
        assert!(!parse_include_today_or(None, false));
        assert!(parse_include_today_or(None, true));
        assert!(parse_include_today_or(Some(" On "), false));
        assert!(!parse_include_today_or(Some("OFF"), true));
        assert!(!parse_include_today_or(Some("maybe"), false));
        assert!(parse_include_today_or(Some("maybe"), true));
        assert_eq!(empty_kind::AXIS_EMPTY, "axis_empty");
        assert_eq!(empty_kind::FETCH_FAILED, "fetch_failed");
        assert_eq!(empty_kind::WINDOW, "window");
        assert_eq!(empty_kind::NOT_INGESTED, "not_ingested");
    }

    #[test]
    fn live2_f1_us_backfill_accepts_timeframe_aliases_and_preserves_minutes() {
        assert_eq!(us_backfill_periods(" 1d,weekly,1mo,yearly,1m,15M,invalid "),
            vec!["D", "W", "M", "Y", "1m", "15m"]);
        assert_eq!(us_backfill_periods("D,w,M,y"), vec!["D", "W", "M", "Y"]);
        assert!(us_backfill_periods(" ,invalid").is_empty());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn calperf_rs_replay_keeps_history_independent_and_async_workers_free() {
        let root_dir = crate::test_temp::TestTempDir::new("calperf-rs-route");
        let root = root_dir.to_path_buf();
        let ledger_path = root.join("shared/market-calendar/market-ledger.json");
        std::fs::create_dir_all(ledger_path.parent().unwrap()).unwrap();
        let mut ledger = crate::data_integrity_ledger::MarketCalendarLedger {
            schema_version: 2,
            writer_revision: "fixture".into(),
            generated_at: "2026-09-28T00:00:00Z".into(),
            entries: vec![],
        };
        std::fs::write(&ledger_path, serde_json::to_vec(&ledger).unwrap()).unwrap();
        let candle_path = root.join("candle-store/krx/D/005930.csv");
        std::fs::create_dir_all(candle_path.parent().unwrap()).unwrap();
        std::fs::write(&candle_path, "100,9,10,8,9,1\n").unwrap();
        let state = n7s9_2f_engine(&root, None);
        crate::data_integrity_ledger::replay_cache::load(root.to_str().unwrap()).unwrap();
        ledger.generated_at = "2026-09-28T00:00:01Z".into();
        let replacement = ledger_path.with_extension("replacement");
        std::fs::write(&replacement, serde_json::to_vec(&ledger).unwrap()).unwrap();
        std::fs::rename(&replacement, &ledger_path).unwrap();
        // The changed inode invalidates the warm cache. Delay its replay while
        // the write lock is held, then let both real handlers contend for it.
        let (started_rx, held) =
            crate::data_integrity_ledger::replay_cache::hold_next_replay(root.to_str().unwrap());
        let replay_root=root.clone();
        let replay=tokio::task::spawn_blocking(move || crate::data_integrity_ledger::replay_cache::load(replay_root.to_str().unwrap()));
        tokio::task::spawn_blocking(move || started_rx.recv_timeout(Duration::from_secs(2))).await.unwrap().expect("cold replay started");
        let history_state = state.clone();
        let history = tokio::spawn(async move {
            historical_candles_read(
                State(history_state),
                Path(("equity_kr".into(), "krx".into(), "005930".into())),
                Query(HistoricalCandlesQuery {
                    timeframe: Some("D".into()),
                    from: None,
                    to: None,
                    required_end: None,
                    limit: Some(10),
                }),
            )
            .await
        });
        let chart_state = state.clone();
        let chart = tokio::spawn(async move {
            candles_read_legacy(
                State(chart_state),
                Path("005930".into()),
                Query(CandlesReadQuery {
                    _window: None,
                    period: Some("D".into()),
                    venue: Some("krx".into()),
                    from: None,
                    to: None,
                    limit: Some(10),
                    include_today: Some("0".into()),
                }),
            )
            .await
        });
        tokio::task::yield_now().await;
        // Both handlers now wait on the held replay. The light timer must
        // complete while it is still held; how long it took is not judged.
        let timer_started = Instant::now();
        tokio::time::sleep(Duration::from_millis(20)).await;
        let timer_elapsed = timer_started.elapsed();
        let history=tokio::time::timeout(Duration::from_secs(2),history).await.unwrap().unwrap().unwrap();
        assert_eq!(history.0["count"],1);
        assert!(
            !held.release(),
            "light async timer ran only after the held replay was released ({timer_elapsed:?})"
        );
        tokio::time::timeout(Duration::from_secs(2),chart).await.unwrap().unwrap().unwrap();
        replay.await.unwrap().unwrap();
        std::fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn c4_f2_history_preserves_bounds_and_not_collected_error_classes() {
        let root_dir = crate::test_temp::TestTempDir::new("n13-f3-route");
        let root = root_dir.to_path_buf();
        std::fs::create_dir_all(root.join("shared/market-calendar")).unwrap();
        std::fs::write(
            root.join("shared/market-calendar/market-ledger.json"),
            "authority",
        )
        .unwrap();
        let path = root.join("candle-store/krx/D/005930.csv");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "100,9,10,8,9,0\n200,10,11,9,10,1\n").unwrap();
        crate::collection_targets::test_admit(&root, &["005930"], &[]);
        let state = n7s9_2f_engine(&root, None);
        let query = || HistoricalCandlesQuery {
            timeframe: Some("D".into()),
            from: Some("100".into()),
            to: Some("150".into()),
            required_end: Some("200".into()),
            limit: Some(10),
        };
        let read = |market: &str| {
            historical_candles_read(
                State(state.clone()),
                Path(("equity_kr".into(), market.into(), "005930".into())),
                Query(query()),
            )
        };
        let first = read("krx").await.unwrap().0;
        assert_eq!(first["count"], 1);
        assert_eq!(first["data_as_of"], 100);
        assert_eq!(first["required_data_as_of"], 200);
        assert_eq!(read("krx").await.unwrap().0, first);
        // Legacy deletion history cannot hide normal stored rows, warm or cold.
        let trash = root.join("shared/candle-trash/kr-005930.json");
        std::fs::create_dir_all(trash.parent().unwrap()).unwrap();
        std::fs::write(&trash, r#"{"market":"kr","symbol":"005930","state":"trashed"}"#).unwrap();
        assert_eq!(read("krx").await.unwrap().0, first);
        std::fs::write(&trash, r#"{"market":"kr","symbol":"005930","state":"restored"}"#).unwrap();
        assert_eq!(read("krx").await.unwrap().0, first);

        let empty = historical_candles_read(
            State(state.clone()),
            Path(("equity_kr".into(), "krx".into(), "005930".into())),
            Query(HistoricalCandlesQuery {
                from: None,
                to: Some("50".into()),
                ..query()
            }),
        )
        .await
        .unwrap()
        .0;
        assert_eq!(empty["count"], 0);
        assert!(empty["data_as_of"].is_null());
        std::fs::write(&path, "100,8,10,7,8,0\n200,10,11,9,10,1\n").unwrap();
        assert_eq!(read("krx").await.unwrap().0["candles"][0]["close"], 8.0);
        let unsafe_error = read("..").await.unwrap_err();
        assert_eq!(unsafe_error.0, StatusCode::BAD_REQUEST);
        assert_eq!(unsafe_error.1 .0["code"], "unsafe_component");
        std::fs::write(&path, "100,10,9,8,9,1\n").unwrap();
        let invalid = read("krx").await.unwrap_err();
        assert_eq!(invalid.0, StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(invalid.1 .0["code"], "historical_read_failed");
        std::fs::remove_file(&path).unwrap();
        let missing = read("krx").await.unwrap_err();
        assert_eq!(missing.0, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(missing.1 .0["code"], "candle_store_miss");
        // Explicit historical demand remains a missing-store response outside targets.
        let requests_before = state.candle_ingestion.snapshot().len();
        crate::collection_targets::set_mode(
            &root.to_string_lossy(),
            crate::collection_targets::Market::Kr,
            crate::collection_targets::Mode::List,
            |_| Ok(()),
        )
        .unwrap();
        let refused = read("krx").await.unwrap_err();
        assert_eq!(refused.0, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(refused.1 .0["code"], "candle_store_miss");
        assert_eq!(state.candle_ingestion.snapshot().len(), requests_before);
        std::fs::remove_dir_all(root).unwrap();
    }

    use crate::test_temp::dir_tree_bytes as n7s9_2f_tree_bytes;

    fn n7s9_2f_engine(
        root: &std::path::Path,
        ls_auth: Option<crate::ls_rest::LsAuth>,
    ) -> Arc<EngineState> {
        Arc::new(EngineState {
            candles: crate::candle::CandleStore::new(),
            historical_candles: crate::historical_reader::HistoricalCandleCache::new(),

            http: reqwest::Client::new(),

            ls_auth,
            candle_ingestion: Arc::new(
                crate::candle_ingestion::CandleIngestionService::open(root.to_str().unwrap())
                    .unwrap(),
            ),
            data_root: root.to_string_lossy().into_owned(),
            gateway_internal_url: "http://127.0.0.1:1".into(),

            backtest_jobs: crate::backtester::JobStore::new(),

        })
    }

    async fn n7s9_2f_response_json(response: Response) -> Value {
        let bytes = axum::body::to_bytes(response.into_body(), 2 << 20)
            .await
            .unwrap();
        serde_json::from_slice(&bytes).unwrap()
    }

    #[tokio::test]
    async fn store_routes_u28b_f1_m15_unified_reads_official_weekly_series() {
        let root_dir = crate::test_temp::TestTempDir::new("u28b-f1-m15");
        let root = root_dir.to_path_buf();
        crate::candle_due::fixtures::write_ledgers(root.to_str().unwrap(), &["005930"]);
        let ts = chrono::NaiveDate::from_ymd_opt(2025, 1, 6).unwrap()
            .and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp();
        // Distinct official UN values make a KRX/NXT synthesis observable.
        for (venue, price, volume) in [("krx", 10, 10), ("nxt", 20, 20), ("unified", 30, 7)] {
            let dir = root.join("candle-store").join(venue).join("W");
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("005930.csv"), format!("{ts},{price},{price},{price},{price},{volume}\n")).unwrap();
        }
        let engine = n7s9_2f_engine(&root, None);
        let body = n7s9_2f_response_json(candles_read(
            State(engine), Path("005930".into()),
            RawQuery(Some("period=1w&venue=unified&include_today=0".into())),
            Query(CandlesReadQuery { _window: None, period: Some("1w".into()), venue: Some("unified".into()),
                from: None, to: None, limit: Some(10), include_today: Some("0".into()) }),
        ).await).await;
        assert_eq!(body["candles"].as_array().unwrap().len(), 1, "{body}");
        assert_eq!(body["candles"][0]["ts"], ts);
        assert_eq!(body["candles"][0]["close"], 30.0);
        assert_eq!(body["candles"][0]["volume"], 7.0);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn n7s9_2f_h_routes_kr_daily_minute_and_today_call_actual_handler() {
        let root_dir = crate::test_temp::TestTempDir::new("n7s9-2f-h-kr-routes");
        let root = root_dir.to_path_buf();
        let _ = std::fs::remove_dir_all(&root);
        let worker_starts = crate::backfill_util::test_watch_worker_starts(root.to_str().unwrap());
        std::fs::create_dir_all(root.join("shared/market-calendar")).unwrap();
        let date = chrono::NaiveDate::from_ymd_opt(2025, 12, 31).unwrap();
        let ledger = crate::data_integrity_ledger::MarketCalendarLedger {
            schema_version: 2,
            writer_revision: "fixture".into(),
            generated_at: "2025-12-31T00:00:00Z".into(),
            entries: vec![crate::candle_expectations::tests::ordinary(
                "kr", "krx", date,
            )],
        };
        std::fs::write(
            root.join("shared/market-calendar/market-ledger.json"),
            serde_json::to_vec(&ledger).unwrap(),
        )
        .unwrap();
        let ts = date.and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp();
        for period in ["D", "W", "M", "Y", "1m"] {
            let directory = root.join("candle-store/krx").join(period);
            std::fs::create_dir_all(&directory).unwrap();
            std::fs::write(
                directory.join("005930.csv"),
                format!("{ts},100,110,90,105,1234\n"),
            )
            .unwrap();
        }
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
        let engine = n7s9_2f_engine(
            &root,
            Some(crate::ls_rest::LsAuth::test_fixture_at(&format!(
                "http://{address}"
            ))),
        );
        let before_files = n7s9_2f_tree_bytes(&root);
        // 고유 fixture 루트에서 시작을 시도한 워커를 동기적으로 관측한다.
        assert!(worker_starts.snapshot().is_empty());
        let before_requests = engine.candle_ingestion.snapshot();
        assert!(before_requests.is_empty());
        assert!(!engine
            .candle_ingestion
            .coordinate_retries
            .test_worker_active());
        for period in ["D", "W", "M", "Y", "1m"] {
            let raw = format!("period={period}&venue=krx&include_today=0");
            let body = n7s9_2f_response_json(
                candles_read(
                    State(engine.clone()),
                    Path("005930".into()),
                    RawQuery(Some(raw)),
                    Query(CandlesReadQuery {
                        _window: None,
                        period: Some(period.into()),
                        venue: Some("krx".into()),
                        from: None,
                        to: None,
                        limit: Some(10),
                        include_today: Some("0".into()),
                    }),
                )
                .await,
            )
            .await;
            assert_eq!(
                body["persistence_coverage"]["identity"]["timeframe"],
                period
            );
            // Calendar coverage is diagnostic; all stored provider rows survive.
            assert_eq!(body["candles"][0]["close"], 105.0);
            assert_eq!(body["persistence_coverage"]["status"], "unavailable");
            let expected = if period == "1m" {
                "minute_evidence_not_supported"
            } else {
                "history_binding_unavailable"
            };
            assert_eq!(body["persistence_coverage"]["reason"], expected);
        }

        assert_eq!(broker_calls.load(std::sync::atomic::Ordering::SeqCst),0);
        let today = n7s9_2f_response_json(
            candles_read(
                State(engine.clone()),
                Path("005930".into()),
                RawQuery(Some("window=today&period=3m&venue=krx".into())),
                Query(CandlesReadQuery {
                    _window: Some("today".into()),
                    period: Some("3m".into()),
                    venue: Some("krx".into()),
                    from: None,
                    to: None,
                    limit: None,
                    include_today: None,
                }),
            )
            .await,
        )
        .await;
        assert_eq!(today["persistence_coverage"]["identity"]["timeframe"], "3m");
        assert_eq!(today["persistence_coverage"]["status"], "empty");
        assert_eq!(today["persistence_coverage"]["reason"], "not_applicable");
        assert!(
            worker_starts.snapshot().is_empty(),
            "{:?}",
            worker_starts.snapshot()
        );
        assert_eq!(n7s9_2f_tree_bytes(&root), before_files);
        assert_eq!(engine.candle_ingestion.snapshot(), before_requests);
        assert!(!engine
            .candle_ingestion
            .coordinate_retries
            .test_worker_active());
        assert_eq!(broker_calls.load(std::sync::atomic::Ordering::SeqCst), 3);
        assert_eq!(today["source_diagnostics"]["provider_termination"],"provider_error");
        server.abort();
        drop(engine);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn historical_route_accepts_exact_assets_and_explicit_time_bounds() {
        assert_eq!(
            historical_asset("index_kr"),
            Some(crate::historical_reader::AssetClass::IndexKr)
        );
        assert_eq!(historical_asset("unknown"), None);
        assert_eq!(
            historical_bound(Some("20260825")).unwrap(),
            chrono::NaiveDate::from_ymd_opt(2026, 8, 25)
                .and_then(|date| date.and_hms_opt(0, 0, 0))
                .map(|value| value.and_utc().timestamp())
        );
        assert_eq!(
            historical_bound(Some("1787616000")).unwrap(),
            Some(1_787_616_000)
        );
        assert!(historical_bound(Some("../20260825")).is_err());
        assert!(historical_bound(Some("0")).is_err());
    }

    /// 가드 기본값 — 파라미터가 없거나 비어 있으면 **확정봉만**. 이 파라미터를 모르는
    /// 기존 소비자(게이트웨이 일봉/분봉, LEAN 백테스터)가 미확정 오늘 봉을 받는 일이
    /// 없어야 한다. 옵트인이 아니라 옵트아웃이 기본이면 이 테스트가 깨진다.
    #[test]
    fn include_today_defaults_to_off() {
        assert!(!parse_include_today(None));
        assert!(!parse_include_today(Some("")));
        assert!(!parse_include_today(Some("  ")));
        assert!(!parse_include_today(Some("0")));
        assert!(!parse_include_today(Some("false")));
        // 오타/알 수 없는 값도 안전한 쪽으로 떨어진다.
        assert!(!parse_include_today(Some("yeah")));
        assert!(!parse_include_today(Some("2")));
    }

    /// 명시적 옵트인만 켠다.
    #[test]
    fn include_today_requires_an_explicit_opt_in() {
        for raw in ["1", "true", "TRUE", "yes", "on", " true "] {
            assert!(parse_include_today(Some(raw)), "{raw} must opt in");
        }
    }

    #[test]
    fn skipped_by_guard_is_unknown_and_never_not_expected() {
        use crate::series_fetch::LiveLegOutcome;

        assert_eq!(
            current_bar_state_for(false, false, &LiveLegOutcome::SkippedByGuard, false),
            "missing_retryable",
        );
        assert_eq!(
            current_bar_state_for(false, false, &LiveLegOutcome::NoBarInBucket, false),
            "not_expected",
        );
        assert_eq!(
            current_bar_state_for(false, false, &LiveLegOutcome::NoBarInBucket, true),
            "missing_retryable",
        );
        assert_eq!(
            current_bar_state_for(true, false, &LiveLegOutcome::SkippedByGuard, true),
            "present",
        );
    }

    /// 일봉 계열 ts 규약(그 날짜의 UTC 자정)으로 테스트용 ts를 만든다.
    use crate::test_support::time::day_ts_ymd as day_ts;

    use crate::test_support::time::kst;

    /// **장중** 오늘 봉은 `include_today=0`에서 걸러진다 — 스토어 미적재 종목의
    /// 온디맨드 LS 페치(end=오늘)가 흘리던 구멍, 그리고 장중 수동 백필이 스토어에
    /// 남긴 부분봉 둘 다.
    #[test]
    fn intraday_todays_bar_is_dropped_before_settlement() {
        // 2026-08-03(월) 13:00 KST — KRX 정산(20:10) 전.
        let now = kst(2026, 8, 3, 13, 0);
        assert!(candle_store::is_unsettled_daily_bar(
            day_ts(2026, 8, 3),
            "D",
            "krx",
            now
        ));
        assert!(!candle_store::is_unsettled_daily_bar(
            day_ts(2026, 7, 31),
            "D",
            "krx",
            now
        ));
    }

    /// **마감 후** 오늘 확정봉은 `include_today=0`에서도 살아남아야 한다.
    ///
    /// 이게 이전 날짜 기반 필터가 매 거래일 정산~자정 동안 버리던 데이터다.
    /// 실측: `candle-store.bak-20260730/krx/D/000660.csv` mtime `7월 30 16:26`,
    /// 마지막 행 ts=1785369600 = 2026-07-30 당일 봉.
    #[test]
    fn settled_todays_bar_survives_after_the_venue_close() {
        // 16:30 KST — KRX 애프터마켓(16:00~20:00) 중이라 오늘 봉은 아직 미확정.
        let now = kst(2026, 8, 3, 16, 30);
        assert!(
            candle_store::is_unsettled_daily_bar(day_ts(2026, 8, 3), "D", "krx", now),
            "KRX 일봉 거래량은 하루 전체 — 20:10 전에는 형성 중"
        );
        // 20:10 KST — KRX 정산 후.
        assert!(
            !candle_store::is_unsettled_daily_bar(
                day_ts(2026, 8, 3),
                "D",
                "krx",
                kst(2026, 8, 3, 20, 10)
            ),
            "20:10 이후 KRX 오늘 봉은 확정 — 응답에서 사라지면 안 된다"
        );
        // NXT는 20:30 정산이라 16:30에는 아직 미확정이다.
        assert!(
            candle_store::is_unsettled_daily_bar(day_ts(2026, 8, 3), "D", "nxt", now),
            "NXT 애프터마켓은 20:30 정산"
        );
        // 통합은 둘 중 늦은 쪽(20:30)을 따른다.
        assert!(
            candle_store::is_unsettled_daily_bar(day_ts(2026, 8, 3), "D", "unified", now),
            "통합봉은 NXT까지 끝나야 확정"
        );
        let evening = kst(2026, 8, 3, 20, 45);
        assert!(!candle_store::is_unsettled_daily_bar(
            day_ts(2026, 8, 3),
            "D",
            "unified",
            evening
        ));
    }

    /// 진행 중인 W/M/Y 버킷은 `include_today=0`에서도 미확정으로 잡힌다 — 실측
    /// krx/Y 마지막 행(ts=20260625, 아직 2026년 진행 중)이 확정으로 나가던 거짓 음성.
    #[test]
    fn in_progress_weekly_monthly_yearly_buckets_are_unsettled() {
        let now = kst(2026, 8, 3, 16, 30);
        // 2026 연봉이 6월 스탬프로 얼어 있어도 그 버킷은 아직 진행 중이다.
        assert!(candle_store::is_unsettled_daily_bar(
            day_ts(2026, 6, 25),
            "Y",
            "krx",
            now
        ));
        // 8월 월봉(진행 중) vs 7월 월봉(확정).
        assert!(candle_store::is_unsettled_daily_bar(
            day_ts(2026, 8, 3),
            "M",
            "krx",
            now
        ));
        assert!(!candle_store::is_unsettled_daily_bar(
            day_ts(2026, 7, 31),
            "M",
            "krx",
            now
        ));
        // 이번 주(8/3~8/7)는 진행 중, 지난 주(~7/31)는 확정.
        assert!(candle_store::is_unsettled_daily_bar(
            day_ts(2026, 8, 3),
            "W",
            "krx",
            now
        ));
        assert!(!candle_store::is_unsettled_daily_bar(
            day_ts(2026, 7, 31),
            "W",
            "krx",
            now
        ));
    }

    /// 금요일 20:10에 적재된 **막 끝난 그 주 주봉**은 확정이다 — 이전 구현이 W/M/Y에
    /// 날짜 필터를 못 걸었던 이유(완성된 주봉이 월요일까지 사라짐)가 정산 기준에서는
    /// 애초에 발생하지 않는다.
    #[test]
    fn friday_evening_weekly_bar_is_settled() {
        let friday_evening = kst(2026, 7, 31, 20, 30);
        assert!(!candle_store::is_unsettled_daily_bar(
            day_ts(2026, 7, 31),
            "W",
            "krx",
            friday_evening
        ));
        // 같은 봉을 금요일 장중에 보면 아직 미확정.
        let friday_intraday = kst(2026, 7, 31, 11, 0);
        assert!(candle_store::is_unsettled_daily_bar(
            day_ts(2026, 7, 31),
            "W",
            "krx",
            friday_intraday
        ));
    }

    /// 통합봉의 시가는 **NXT 프리마켓(08:00) 첫 체결**이다 — 통합 거래일이 NXT 로
    /// 열리기 때문이다. 실측(LS t8451 000660 20260731): K o=1,697,000 / N o=1,500,000
    /// 이고 **LS U o=1,500,000** 이다.
    ///
    /// 이 테스트는 예전에 정반대(`시가는 정규장 기준`)를 못 박고 있었고, 그 규칙이
    /// 통합 차트를 정규장 차트로 만든 원인이었다(CLAUDE.md 11 위반).
    #[test]
    fn unified_bar_takes_the_nxt_premarket_open_not_the_krx_open() {
        let ts = day_ts(2026, 7, 31);
        let krx = crate::candle::Candle::new(
            ts,
            1_697_000.0,
            1_718_000.0,
            1_586_000.0,
            1_718_000.0,
            10_499_619.0,
        );
        let nxt = crate::candle::Candle::new(
            ts,
            1_500_000.0,
            1_718_000.0,
            1_491_000.0,
            1_718_000.0,
            7_899_232.0,
        );
        let unified = synthesize_unified_bar(Some(krx), Some(nxt)).expect("unified");

        assert_eq!(
            unified.open, 1_500_000.0,
            "시가는 통합 거래일 첫 체결 = NXT 프리마켓"
        );
        assert_eq!(unified.close, 1_718_000.0, "그날은 두 축 종가가 같다");
        assert_eq!(unified.high, 1_718_000.0);
        assert_eq!(unified.low, 1_491_000.0, "저가는 두 축 span");
        // 실측 LS U 거래량과 정확히 일치.
        assert_eq!(unified.volume, 18_398_851.0);
    }

    /// 통합봉의 종가는 **NXT 애프터마켓(~20:00) 마지막 체결**이다.
    /// 실측(LS t8451 000660 20260803): K c=1,567,000 / N c=1,521,000 / **U c=1,521,000**.
    /// 이게 사용자 제보 "통합인데 종가가 정규장 종가"의 정확한 지점이다 — 46,000원 차.
    #[test]
    fn unified_close_is_the_nxt_after_hours_close_not_the_krx_close() {
        let ts = day_ts(2026, 8, 3);
        let krx = crate::candle::Candle::new(
            ts,
            1_642_000.0,
            1_645_000.0,
            1_562_000.0,
            1_567_000.0,
            5_432_833.0,
        );
        let nxt = crate::candle::Candle::new(
            ts,
            1_655_000.0,
            1_692_000.0,
            1_519_000.0,
            1_521_000.0,
            3_742_161.0,
        );
        let unified = synthesize_unified_bar(Some(krx), Some(nxt)).expect("unified");

        // LS U 실측: o=1,655,000 h=1,692,000 l=1,519,000 c=1,521,000 v=9,174,994
        assert_eq!(unified.open, 1_655_000.0);
        assert_eq!(unified.close, 1_521_000.0, "종가는 NXT 시간외 마지막 체결");
        assert_eq!(unified.high, 1_692_000.0, "고가는 두 축 span");
        assert_eq!(unified.low, 1_519_000.0, "저가는 두 축 span");
        assert_eq!(unified.volume, 9_174_994.0, "거래량은 두 축 합");
    }

    /// KRX 가 두 축 span 의 극값을 쥔 날도 open/close 는 NXT 다.
    /// 실측 20260721: K h=1,889,000 l=1,732,000 / N h=1,889,000 l=1,736,000 →
    /// LS U l=1,732,000(=K), 그럼에도 U o=1,768,000(=N) c=1,872,000(=N).
    #[test]
    fn unified_spans_krx_extremes_while_open_close_stay_nxt() {
        let ts = day_ts(2026, 7, 21);
        let krx = crate::candle::Candle::new(
            ts,
            1_775_000.0,
            1_889_000.0,
            1_732_000.0,
            1_836_000.0,
            4_639_208.0,
        );
        let nxt = crate::candle::Candle::new(
            ts,
            1_768_000.0,
            1_889_000.0,
            1_736_000.0,
            1_872_000.0,
            3_273_068.0,
        );
        let unified = synthesize_unified_bar(Some(krx), Some(nxt)).expect("unified");

        assert_eq!(unified.open, 1_768_000.0);
        assert_eq!(unified.close, 1_872_000.0);
        assert_eq!(unified.low, 1_732_000.0, "저가는 KRX 쪽이 낮다");
        assert_eq!(unified.volume, 7_912_276.0);
    }

    /// NXT 무체결 종목(대조군 005945)은 N 봉이 아예 없어 `U == K` 다.
    #[test]
    fn unified_equals_krx_when_the_code_never_trades_on_nxt() {
        let ts = day_ts(2026, 8, 3);
        let krx = crate::candle::Candle::new(ts, 25_100.0, 25_350.0, 24_500.0, 24_700.0, 42_712.0);
        assert_eq!(synthesize_unified_bar(Some(krx), None), Some(krx));
    }

    /// 정규장 체결이 없는 날은 NXT 봉을 그대로 쓴다(기존 or_insert 분기와 동일).
    #[test]
    fn unified_falls_back_to_nxt_when_krx_is_absent() {
        let ts = day_ts(2026, 7, 31);
        let nxt = crate::candle::Candle::new(
            ts,
            1_500_000.0,
            1_718_000.0,
            1_491_000.0,
            1_718_000.0,
            7_899_232.0,
        );
        assert_eq!(synthesize_unified_bar(None, Some(nxt)), Some(nxt));
        assert_eq!(synthesize_unified_bar(None, None), None);
    }

    /// 분봉 ts 규약(절대 시각). KST 벽시계 분 → UTC epoch.
    use crate::test_support::time::minute_ts;

    /// **일봉 규칙을 분봉에 쓰면 안 된다.** 09:00~15:20 한 분 버킷에서는 두 축이
    /// 동시에 체결되므로 "NXT가 KRX를 시간적으로 감싼다"는 일봉 논리가 성립하지
    /// 않는다. 실측(2026-08-03 000660 1분봉): 겹치는 380버킷 중 191버킷(50.3%)이
    /// 일봉 규칙에서 NXT 종가로 바뀌었다. 09:01 은 KRX 가 그 분 거래량의 81%
    /// (254,076 / 311,281)인데도 시가가 NXT 값(1,641,000)이 됐다.
    #[test]
    fn unified_minute_bar_keeps_krx_open_close_and_spans_both_venues() {
        let ts = minute_ts(2026, 8, 3, 9, 1);
        let krx = crate::candle::Candle::new(
            ts,
            1_642_000.0,
            1_645_000.0,
            1_631_000.0,
            1_631_000.0,
            254_076.0,
        );
        let nxt = crate::candle::Candle::new(
            ts,
            1_641_000.0,
            1_642_000.0,
            1_629_000.0,
            1_631_000.0,
            57_205.0,
        );
        let unified = synthesize_unified_minute_bar(krx, nxt);

        assert_eq!(
            unified.open, 1_642_000.0,
            "분봉 시가 근사는 거래량 지배 축(KRX)"
        );
        assert_eq!(unified.close, 1_631_000.0);
        assert_eq!(unified.high, 1_645_000.0, "고가는 두 축 span");
        assert_eq!(unified.low, 1_629_000.0, "저가는 두 축 span");
        assert_eq!(unified.volume, 311_281.0, "거래량은 두 축 합");
        // 일봉 규칙과 **다른** 결과여야 한다(회귀 감시).
        let daily_rule = synthesize_unified_bar(Some(krx), Some(nxt)).expect("daily");
        assert_ne!(daily_rule.open, unified.open);
    }

    /// 통합 분봉 병합은 ts 키다. 한 축만 있는 분(프리 08:00~08:50 / 애프터
    /// 15:40~20:00)은 그 축 봉이 그대로 통합 봉이 된다 — 근사가 개입하지 않는다.
    #[test]
    fn unified_minute_series_merges_by_ts_and_keeps_single_venue_minutes() {
        let pre = minute_ts(2026, 8, 3, 8, 30);
        let mid = minute_ts(2026, 8, 3, 9, 1);
        let after = minute_ts(2026, 8, 3, 18, 0);
        let krx = vec![crate::candle::Candle::new(
            mid,
            1_642_000.0,
            1_645_000.0,
            1_631_000.0,
            1_631_000.0,
            254_076.0,
        )];
        let nxt = vec![
            crate::candle::Candle::new(
                pre,
                1_600_000.0,
                1_601_000.0,
                1_599_000.0,
                1_600_000.0,
                1_000.0,
            ),
            crate::candle::Candle::new(
                mid,
                1_641_000.0,
                1_642_000.0,
                1_629_000.0,
                1_631_000.0,
                57_205.0,
            ),
            crate::candle::Candle::new(
                after,
                1_520_000.0,
                1_522_000.0,
                1_519_000.0,
                1_521_000.0,
                2_000.0,
            ),
        ];
        let merged = merge_unified_series(krx, nxt, "1m");

        assert_eq!(merged.len(), 3, "프리/본장/애프터 세 분이 각각 1행");
        assert_eq!(merged[0].ts, pre);
        assert_eq!(merged[0].open, 1_600_000.0, "NXT 단독 분은 그대로");
        assert_eq!(merged[1].open, 1_642_000.0, "겹치는 분만 근사 합성");
        assert_eq!(merged[1].volume, 311_281.0);
        assert_eq!(merged[2].close, 1_521_000.0, "애프터 NXT 단독 분도 그대로");
    }

    /// **통합 W/M/Y 는 ts 가 아니라 캘린더 버킷으로 병합한다.** 실측(2026-08-03
    /// 000660 M 2026-06): 스토어 스탬프가 krx `20260625`/`20260630`,
    /// nxt `20260629`/`20260630` 이라 ts 키 병합은 세 행을 냈고 그중 `20260629`
    /// (v=82,263,802)는 krx 대응 행이 없는 **순수 NXT 봉이 '통합 6월봉'** 이었다.
    /// 이제 6월은 한 행이고, 대표 ts 는 버킷의 마지막 거래일, 거래량은 축별로
    /// 접힌 뒤 한 번만 합산된다.
    #[test]
    fn unified_monthly_merges_by_calendar_bucket_not_by_timestamp() {
        let krx = vec![
            crate::candle::Candle::new(
                day_ts(2026, 6, 25),
                2_700_000.0,
                2_900_000.0,
                2_600_000.0,
                2_818_000.0,
                98_603_404.0,
            ),
            crate::candle::Candle::new(
                day_ts(2026, 6, 30),
                2_700_000.0,
                2_950_000.0,
                2_550_000.0,
                2_650_000.0,
                120_577_004.0,
            ),
        ];
        let nxt = vec![
            crate::candle::Candle::new(
                day_ts(2026, 6, 29),
                2_690_000.0,
                2_880_000.0,
                2_500_000.0,
                2_550_000.0,
                82_263_802.0,
            ),
            crate::candle::Candle::new(
                day_ts(2026, 6, 30),
                2_690_000.0,
                2_940_000.0,
                2_540_000.0,
                2_640_000.0,
                85_722_631.0,
            ),
        ];
        let merged = merge_unified_series(krx, nxt, "M");

        assert_eq!(merged.len(), 1, "2026-06 은 통합 한 행이어야 한다");
        let june = merged[0];
        assert_eq!(
            june.ts,
            day_ts(2026, 6, 30),
            "대표 ts = 버킷의 마지막 거래일"
        );
        assert_eq!(june.close, 2_640_000.0, "일봉 계열 종가 정본은 NXT");
        assert_eq!(
            june.volume,
            120_577_004.0 + 85_722_631.0,
            "축 내부 중복이 접힌 뒤 한 번만 합산"
        );
    }

    /// 주봉도 같다. 실측 (2025,25): krx `20250616`/`20250620`,
    /// nxt `20250616`/`20250620` 이 각각 남아 통합이 두 행이었고, 같은 NXT 주봉
    /// 거래량 5,991,603 이 두 행에 각각 합산됐다.
    #[test]
    fn unified_weekly_collapses_duplicate_stamps_within_one_iso_week() {
        let mon = day_ts(2025, 6, 16);
        let fri = day_ts(2025, 6, 20);
        let krx = vec![
            crate::candle::Candle::new(mon, 100.0, 120.0, 90.0, 110.0, 18_802_083.0),
            crate::candle::Candle::new(fri, 100.0, 121.0, 89.0, 115.0, 18_114_638.0),
        ];
        let nxt = vec![
            crate::candle::Candle::new(mon, 101.0, 119.0, 91.0, 111.0, 5_991_603.0),
            crate::candle::Candle::new(fri, 101.0, 122.0, 88.0, 116.0, 5_991_603.0),
        ];
        let merged = merge_unified_series(krx, nxt, "W");

        assert_eq!(merged.len(), 1, "한 ISO 주 = 한 행");
        assert_eq!(merged[0].ts, fri);
        assert_eq!(
            merged[0].volume,
            18_114_638.0 + 5_991_603.0,
            "NXT 주봉 거래량이 두 번 더해지지 않는다"
        );
    }

    /// 단일 축 응답도 버킷당 1행이어야 한다 — 통합만 고치면 정규장/NXT 탭에 같은
    /// 중복이 남는다(실측: krx W 400행 중 53버킷, nxt W 122행 중 51버킷이 2행).
    #[test]
    fn single_venue_weekly_response_has_one_row_per_bucket() {
        let mon = day_ts(2025, 6, 16);
        let fri = day_ts(2025, 6, 20);
        let rows = vec![
            crate::candle::Candle::new(mon, 100.0, 120.0, 90.0, 110.0, 18_802_083.0),
            crate::candle::Candle::new(fri, 100.0, 121.0, 89.0, 115.0, 18_114_638.0),
        ];
        let deduped = dedup_calendar_buckets(rows, "W");
        assert_eq!(deduped.len(), 1);
        assert_eq!(deduped[0].ts, fri, "버킷의 마지막 거래일 행이 대표");
    }

    /// 일봉(D)은 버킷 == 날짜라 dedup 이 항등이어야 한다(기존 동작 보존).
    #[test]
    fn daily_series_is_unchanged_by_bucket_dedup() {
        let rows = vec![
            crate::candle::Candle::new(day_ts(2026, 7, 30), 1.0, 2.0, 0.5, 1.5, 10.0),
            crate::candle::Candle::new(day_ts(2026, 7, 31), 2.0, 3.0, 1.5, 2.5, 20.0),
            crate::candle::Candle::new(day_ts(2026, 8, 3), 3.0, 4.0, 2.5, 3.5, 30.0),
        ];
        assert_eq!(dedup_calendar_buckets(rows.clone(), "D"), rows);
    }

    /// 분봉은 절대 시각 규약이라 버킷 dedup 대상이 아니다 — 태우면 하루치 1분봉이
    /// 한 행으로 접힌다.
    #[test]
    fn minute_series_is_never_bucket_deduped() {
        let rows = vec![
            crate::candle::Candle::new(minute_ts(2026, 8, 3, 9, 0), 1.0, 2.0, 0.5, 1.5, 10.0),
            crate::candle::Candle::new(minute_ts(2026, 8, 3, 9, 1), 2.0, 3.0, 1.5, 2.5, 20.0),
        ];
        assert_eq!(dedup_calendar_buckets(rows.clone(), "1m").len(), rows.len());
    }

    /* ── 빈 계열 사유(`empty_reason`) ─────────────────────────────────────
     * 이 계약이 없어서 프론트는 "이 축엔 봉이 없다"(참말)와 "조회가 실패했다"를
     * 구분하지 못했고, NX 0행을 만나면 조용히 UN → J 로 축을 바꿨다(CLAUDE.md 11·12).
     * 아래 표가 그 구분을 고정한다.                                          */

    fn facts<'a>(
        rows: usize,
        store_rows_before_window: usize,
        file_state: candle_store::SeriesFileState,
        live: &'a crate::series_fetch::LiveLegOutcome,
    ) -> EmptySeriesFacts<'a> {
        EmptySeriesFacts {
            rows,
            store_rows_before_window,
            file_state,
            daily_file_state: None,
            live,
            roster: None,
            venue: "nxt",
            period: "D",
            from: None,
            to: None,
        }
    }

    /// **A1: 로스터가 명단 밖을 확인한 경우만 "매매체결 대상이 아니다"를 단정한다.**
    /// 근거(거래소 원천)와 한계(covers_to 이후 미반영)를 문장에 함께 싣고, 어휘는
    /// `axis_empty`(프론트 폴백 정지)다. 로스터 없이 같은 단정이 나가면 안 된다.
    #[test]
    fn roster_not_listed_states_the_source_and_its_limit() {
        let live = crate::series_fetch::LiveLegOutcome::SkippedByGuard;
        let mut f = facts(0, 0, candle_store::SeriesFileState::Missing, &live);
        f.roster = Some(("20260814", 3));
        let (msg, kind) = empty_series_verdict(f).expect("verdict");
        assert_eq!(kind, "axis_empty");
        assert!(msg.contains("매매체결 대상이 아닙니다"), "{msg}");
        assert!(msg.contains("20260814"), "{msg}");
        assert!(
            msg.contains("이후 상장·신규 편입 가능성은 반영되지 않습니다"),
            "{msg}"
        );
        // 로스터 없이는(기존 경로) 그 단정이 나가지 않는다.
        let plain = empty_series_reason(facts(0, 0, candle_store::SeriesFileState::Missing, &live))
            .expect("사유");
        assert!(!plain.contains("매매체결 대상이 아닙니다"), "{plain}");
        // 스토어에 행이 있으면(창 필터로 비었어도) 로스터보다 실데이터 사실이 먼저다.
        let mut windowed = facts(0, 42, candle_store::SeriesFileState::HasBytes, &live);
        windowed.roster = Some(("20260814", 3));
        windowed.from = Some("20200101");
        assert_eq!(empty_series_kind(windowed), Some("window"));
    }

    /// 행이 있으면 사유는 없다 — 미장 규약과 같다(`ls_overseas_chart` 의
    /// `if !rows.is_empty() { Value::Null }`).
    #[test]
    fn rows_present_means_no_reason() {
        let live = crate::series_fetch::LiveLegOutcome::Bars(1);
        assert_eq!(
            empty_series_reason(facts(3, 3, candle_store::SeriesFileState::HasBytes, &live)),
            None
        );
    }

    /// **장애를 "자료 없음"으로 접지 않는다.** 라이브 레그가 실패한 경우 그 사실이
    /// 1순위다 — 이걸 어기면 LS 장애 구간에 "체결 기록이 조회되지 않습니다"라는
    /// 참말처럼 보이는 거짓 고지가 나간다.
    #[test]
    fn live_failure_outranks_every_store_fact() {
        let live = crate::series_fetch::LiveLegOutcome::Failed("타임아웃".into());
        let msg = empty_series_reason(facts(0, 0, candle_store::SeriesFileState::EmptyFile, &live))
            .expect("사유");
        assert!(msg.contains("조회 실패"), "{msg}");
        assert!(msg.contains("타임아웃"), "{msg}");
        assert!(!msg.contains("체결 기록이 조회되지 않습니다"), "{msg}");
    }

    /// 스토어에 행이 있는데 창 필터로 비었으면 "구간" 문제라고 말한다.
    #[test]
    fn window_filtered_empty_says_window() {
        let live = crate::series_fetch::LiveLegOutcome::SkippedByGuard;
        let mut f = facts(0, 42, candle_store::SeriesFileState::HasBytes, &live);
        f.from = Some("20200101");
        f.to = Some("20200131");
        let msg = empty_series_reason(f).expect("사유");
        assert!(msg.contains("요청 구간"), "{msg}");
        assert!(msg.contains("20200101~20200131"), "{msg}");
    }

    /// 파일 자체가 없으면 "적재된 적 없음"이지 "체결 없음"이 아니다.
    #[test]
    fn missing_file_says_not_ingested_yet() {
        let live = crate::series_fetch::LiveLegOutcome::SkippedByGuard;
        let msg = empty_series_reason(facts(0, 0, candle_store::SeriesFileState::Missing, &live))
            .expect("사유");
        assert!(msg.contains("적재되지 않았습니다"), "{msg}");
    }

    /// **문구는 우리가 아는 것까지만 주장한다.** 0바이트 파일은 "그 종목이 NXT 에서
    /// 거래되지 않는다"의 근거가 아니다 — 실측상 nxt/D 빈 파일 2,465개는 전부
    /// mtime 2026-07-01 에 멈춘 갱신 결손 상태이기도 하다. 그래서 어떤 경로에서도
    /// "거래되지 않습니다" 같은 상장 사실 진술이 나오면 안 된다.
    #[test]
    fn empty_axis_never_claims_the_stock_is_not_traded() {
        use crate::series_fetch::LiveLegOutcome as L;
        use candle_store::SeriesFileState::*;
        for file_state in [Missing, EmptyFile, HasBytes] {
            for live in [
                L::SkippedByGuard,
                L::NoBarInBucket,
                L::Failed("x".into()),
                L::Bars(0),
            ] {
                let msg = empty_series_reason(facts(0, 0, file_state, &live)).expect("사유");
                assert!(!msg.contains("거래되지 않"), "{msg}");
                assert!(!msg.contains("상장"), "{msg}");
            }
        }
    }

    /// 가드가 LS 를 **안 부른** 경우와 물어서 0건을 받은 경우는 다른 문장이다.
    /// 묻지 않은 것을 "조회했다"로 세면 그 자체가 데이터 날조다.
    #[test]
    fn guard_skip_and_confirmed_no_bar_are_different_sentences() {
        let skipped = crate::series_fetch::LiveLegOutcome::SkippedByGuard;
        let asked = crate::series_fetch::LiveLegOutcome::NoBarInBucket;
        let a = empty_series_reason(facts(
            0,
            0,
            candle_store::SeriesFileState::EmptyFile,
            &skipped,
        ))
        .expect("사유");
        let b = empty_series_reason(facts(
            0,
            0,
            candle_store::SeriesFileState::EmptyFile,
            &asked,
        ))
        .expect("사유");
        assert_ne!(a, b);
        assert!(b.contains("오늘 LS 조회도 0건"), "{b}");
        assert!(!a.contains("LS 조회"), "{a}");
    }

    /// 분봉이 비었는데 같은 축 **일봉**에는 파일이 있으면 분봉 전용 문장을 쓴다.
    /// 실측 교차표: nxt/1m 빈 파일 3,758개 중 1,132개는 조회 자체를 한 적이 없고
    /// 그중 467개는 nxt/D 에 행까지 있다 — 그 종목들에 일봉과 같은 단정형을 쓰면
    /// 화면이 거짓말을 한다.
    #[test]
    fn minute_empty_with_daily_rows_says_minute_not_ingested() {
        let live = crate::series_fetch::LiveLegOutcome::SkippedByGuard;
        let mut f = facts(0, 0, candle_store::SeriesFileState::EmptyFile, &live);
        f.period = "3m";
        f.daily_file_state = Some(candle_store::SeriesFileState::HasBytes);
        let msg = empty_series_reason(f).expect("사유");
        assert!(msg.contains("일봉에는 데이터가 있습니다"), "{msg}");
        assert!(msg.contains("분봉"), "{msg}");
    }

    /// 축 지연은 **캘린더 일수**로 센다. W/M/Y 는 버킷 스탬프 규약 때문에 의미가
    /// 없으므로 아예 싣지 않는다(소비자가 고지하지 않도록).
    #[test]
    fn axis_freshness_reports_days_for_d_and_minutes_only() {
        let now = chrono::NaiveDate::from_ymd_opt(2026, 8, 17)
            .unwrap()
            .and_hms_opt(1, 30, 0)
            .unwrap();
        let bar_ts = chrono::NaiveDate::from_ymd_opt(2026, 6, 30)
            .unwrap()
            .and_hms_opt(0, 0, 0)
            .unwrap()
            .and_utc()
            .timestamp();
        let (date, stale) = axis_freshness(Some(bar_ts), "D", now);
        assert_eq!(date.as_deref(), Some("20260630"));
        assert_eq!(stale, Some(48));
        assert_eq!(axis_freshness(Some(bar_ts), "W", now), (None, None));
        assert_eq!(axis_freshness(None, "D", now), (None, None));
    }

    /// [`candle_store::series_file_state`] — "파일 없음"과 "0바이트 파일"을 가른다.
    /// 이 구분이 무너지면 위 문구 분기 전체가 무너진다.
    #[test]
    fn series_file_state_separates_missing_from_zero_byte() {
        let root_dir = crate::test_temp::TestTempDir::new("cs-file-state");
        let root = root_dir.to_path_buf();
        let dir = root.join("candle-store").join("nxt").join("D");
        std::fs::create_dir_all(&dir).unwrap();
        let root_s = root.to_string_lossy().to_string();
        assert_eq!(
            candle_store::series_file_state(&root_s, "nxt", "000000", "D"),
            candle_store::SeriesFileState::Missing
        );
        std::fs::write(dir.join("111111.csv"), "").unwrap();
        assert_eq!(
            candle_store::series_file_state(&root_s, "nxt", "111111", "D"),
            candle_store::SeriesFileState::EmptyFile
        );
        std::fs::write(dir.join("222222.csv"), "ts,open\n1,2\n").unwrap();
        assert_eq!(
            candle_store::series_file_state(&root_s, "nxt", "222222", "D"),
            candle_store::SeriesFileState::HasBytes
        );
        // The official UN period's absence cannot be hidden by KRX bytes.
        let krx = root.join("candle-store/krx/W");
        let unified = root.join("candle-store/unified/W");
        std::fs::create_dir_all(&krx).unwrap();
        std::fs::create_dir_all(&unified).unwrap();
        std::fs::write(krx.join("222222.csv"), "fixture").unwrap();
        assert_eq!(candle_store::series_file_state(&root_s, "unified", "222222", "W"),
            candle_store::SeriesFileState::Missing);
        std::fs::write(unified.join("222222.csv"), "official fixture").unwrap();
        assert_eq!(candle_store::series_file_state(&root_s, "unified", "222222", "1w"),
            candle_store::SeriesFileState::HasBytes);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// **국장·미장이 같은 어휘를 쓴다.** `empty_kind` 는 프론트가 "폴백할 것인가
    /// 고지할 것인가"를 가르는 기계 신호라, 두 시장이 다른 값을 내면 그 순간
    /// 프론트가 시장마다 다른 규칙을 갖게 된다.
    #[test]
    fn empty_kind_uses_the_shared_vocabulary() {
        use crate::series_fetch::LiveLegOutcome as L;
        const VOCAB: [&str; 4] = ["fetch_failed", "window", "not_ingested", "axis_empty"];

        let failed = L::Failed("x".into());
        assert_eq!(
            empty_series_kind(facts(
                0,
                0,
                candle_store::SeriesFileState::EmptyFile,
                &failed
            )),
            Some("fetch_failed")
        );
        let skipped = L::SkippedByGuard;
        let mut win = facts(0, 42, candle_store::SeriesFileState::HasBytes, &skipped);
        win.from = Some("20200101");
        assert_eq!(empty_series_kind(win), Some("window"));
        assert_eq!(
            empty_series_kind(facts(
                0,
                0,
                candle_store::SeriesFileState::Missing,
                &skipped
            )),
            Some("not_ingested")
        );
        // **적재 결손은 `axis_empty` 가 아니다.** 여기서 폴백을 끊으면 우리 결손
        // 때문에 사용자가 보던 곡선이 빈 차트로 바뀐다(규칙 15).
        let mut minute = facts(0, 0, candle_store::SeriesFileState::EmptyFile, &skipped);
        minute.period = "3m";
        minute.daily_file_state = Some(candle_store::SeriesFileState::HasBytes);
        assert_eq!(empty_series_kind(minute), Some("not_ingested"));
        // 백필이 방문했고 0행을 받은 축만 폴백을 멈춘다.
        assert_eq!(
            empty_series_kind(facts(
                0,
                0,
                candle_store::SeriesFileState::EmptyFile,
                &skipped
            )),
            Some("axis_empty")
        );
        assert_eq!(
            empty_series_kind(facts(
                3,
                3,
                candle_store::SeriesFileState::HasBytes,
                &skipped
            )),
            None
        );
        for file_state in [
            candle_store::SeriesFileState::Missing,
            candle_store::SeriesFileState::EmptyFile,
            candle_store::SeriesFileState::HasBytes,
        ] {
            for live in [
                L::SkippedByGuard,
                L::NoBarInBucket,
                L::Failed("e".into()),
                L::Bars(0),
            ] {
                let k = empty_series_kind(facts(0, 7, file_state, &live)).expect("kind");
                assert!(VOCAB.contains(&k), "미등록 어휘 {k}");
            }
        }
    }
}

#[cfg(test)]
mod u28b_tests {
    use super::*;
    use crate::candle_expectations::{tests::period_calendar, CalendarState, ExpectationEngine};

    #[test]
    fn store_routes_u28b_holiday_label_special_close_and_unknown_are_not_weekday_guesses() {
        for (period, start, end, label, before, after) in [
            ("W", "20260907", "20260913", "20260907", "2026-09-10T11:09:59Z", "2026-09-10T11:11:00Z"),
            ("Y", "20250101", "20251231", "20250101", "2025-12-30T11:09:59Z", "2025-12-30T11:11:00Z"),
        ] {
            let mut calendar = period_calendar(start, end);
            // Monday/New Year label is closed; a special closure moves the last
            // actual session to Thursday/December 30, not the guessed weekday.
            for entry in calendar.0.values_mut() {
                if entry.date == label || entry.date == if period == "W" { "20260911" } else { "20251231" } {
                    entry.state = CalendarState::ConfirmedClosed;
                }
            }
            let engine = ExpectationEngine::with_calendar(calendar.clone(), &crate::calendar_contract::contract_dir(), 0).unwrap();
            let ts = chrono::NaiveDate::parse_from_str(label, "%Y%m%d").unwrap().and_hms_opt(0,0,0).unwrap().and_utc().timestamp();
            let at = |s| DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&chrono::Utc);
            assert!(!domestic_period_closed(&engine, ts, period, "krx", at(before)));
            assert!(domestic_period_closed(&engine, ts, period, "krx", at(after)));
            assert!(!domestic_period_closed(&engine, ts + 370 * 86400, period, "krx", at(after)), "future bucket");
            calendar.0.retain(|(_, venue, _), entry| venue != "krx" || entry.date != if period == "W" { "20260909" } else { "20251229" });
            let hole = ExpectationEngine::with_calendar(calendar, &crate::calendar_contract::contract_dir(), 0).unwrap();
            assert!(!domestic_period_closed(&hole, ts, period, "krx", at(after)), "historical calendar hole");
        }
    }

    #[tokio::test]
    async fn d579_spawn_update_summary_refresh_stores_fd_stamp_in_cache() {
        let dir = crate::test_temp::TestTempDir::new("d579-summary-fd-stamp");
        let root = dir.as_str();
        let path = update_summary_path("kr", root);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, r#"{"running":true,"done":1,"total":10,"campaign_id":"c1"}"#).unwrap();

        let first = load_update_summary("kr", root).await;
        assert_eq!(first.done, 1);
        assert_eq!(first.campaign_id, "c1");

        // Atomically replace with a new inode + content; stale-while-revalidate spawns refresh.
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, r#"{"running":false,"done":10,"total":10,"campaign_id":"c2"}"#).unwrap();
        std::fs::rename(&tmp, &path).unwrap();
        let expected_stamp = update_summary_stamp(&path);

        let stale = load_update_summary("kr", root).await;
        assert_eq!(stale.campaign_id, "c1");

        // Wait for background refresh to populate cache with the open-FD stamp.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
        loop {
            let cached = UPDATE_SUMMARY_CACHE
                .lock()
                .ok()
                .and_then(|c| c.get(&path).cloned());
            if let Some(entry) = cached {
                if entry.data.campaign_id == "c2" {
                    assert_eq!(entry.stamp, expected_stamp);
                    assert_eq!(entry.data.done, 10);
                    break;
                }
            }
            assert!(
                std::time::Instant::now() < deadline,
                "spawn_update_summary_refresh did not update cache with FD stamp"
            );
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    }
}
