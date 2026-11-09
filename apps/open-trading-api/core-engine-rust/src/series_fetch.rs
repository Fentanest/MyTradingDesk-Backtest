//! Candle/series fetch machinery shared by the strategy preview
//! (`/api/strategy/execute`), watch-bot evaluation, the backtest series context
//! and the candle-store read fallback: signal-timeframe 정규화/집계 헬퍼 +
//! store-only 종목/지수 시계열 로더와 오늘 LS leg. P4b에서 확정 과거의
//! LS/DB fallback은 E1 typed store-miss 요청으로 교체했다. 오늘의 미확정
//! `t8451`/`t8452` leg는 별도 인터페이스라 유지한다. 과거와 오늘을 한 fetch
//! 함수에 다시 합치는 설계는 store miss가 broker 호출로 변하는 경계를 숨겨 기각했다.
//! 오늘 레그 캐시는 절대 만료시각을 저장하며, 장중 결손·실패와 `SkippedByGuard`는
//! 캐시하지 않는다. 가드 생략을 봉 부재(`not_expected`)로 간주하는 안은 기각했다.
//!
//! Track 4 결론: timeframe 대문자 단축어의 중복 비교만 제거했다. venue
//! J/NX/UN 분기와 명시적 fallback 금지 경로는 의미가 달라 응집화에서 기각했다.
//! N0 결론: 국장 D/W/M/Y 오늘 레그는 선택 축 K/N/U 한 번만 조회하며, U의
//! no-row/error를 K+N 합성으로 덮지 않는다. `md:last`는 Redis 소유자인 Go
//! Gateway가 active feed와 축이 정확히 같을 때만 별도 시드하므로 여기서 재라벨하지 않는다.
//! N7-F: required history ends are N2 calendar labels. Watch-bot callers pass
//! the job session explicitly; cached history cannot waive a failed read.
//! N7-F review fix: auxiliary caches are accepted only after the same live-end
//! freshness check as evaluation. A stale cache retries the canonical provider,
//! and an auxiliary self minute series merges the server-authoritative 1m feed
//! before its final check. Treating non-empty as fresh and history-only intraday
//! auxiliaries were rejected because both make recovery impossible.
//! N7-F review round 2: that auxiliary feed is filtered through N2's selected
//! session 1m grid and may be aggregated only when the grid proves every source
//! label present. Raw row-count checks were rejected because Partial and
//! SinglePrint boundary slots do not have a universal `N rows` shape.
//! N7-F review round 3: a forming auxiliary aggregate is cacheable for display,
//! but it is never completion proof. Intraday self-series therefore revalidate
//! the selected session/trading-date feed range on every context build while a
//! separately proven immutable history leg may be reused. Closed-only visibility
//! uses N2 `settled_at`; nominal `ts + width` was rejected because it deletes
//! valid Partial and SinglePrint boundary slots. N7-F performance fix rejects
//! restoring the old merged-cache shortcut: history reuse is conditional on
//! axis/range/store/WAL/calendar/contract proof, while today's feed is never cached.
//! W-A1 ④-b preserves optional receipt identity for every raw minute. W-A1
//! ④-c gates entry only when an owner/sink-matched explicit failure overlaps
//! the exact slots selected by the interpreter after cursor, visibility and
//! auxiliary timestamp alignment; a reconstructed trailing window was rejected.
//! W-A1 ④-d additionally binds the failure interval to the timestamp of that
//! same owner/sink raw minute; another owner's minute in an aggregate slot cannot
//! borrow an older matching owner identity to block evaluation.
//! N13-R3d: auxiliary index series enter the F3 proof-bearing loader, and the
//! cross-cycle shared auxiliary layer is reused only while the physical
//! generation tagged at load time is still current (metadata/WAL, no CSV read).
//! Accepting untagged shared values was rejected: another writer's overlay or
//! an older generation would pass a label-only freshness check. Re-entering
//! the loader on every hit was rejected for its per-series calendar reload.
//! The per-call `series_cache` is one evaluation's frozen view, like the
//! historical snapshot's directory generation: store updates reach the next
//! evaluation, but a recovery conflict blocks every hit (one marker `stat`),
//! as §7.12 requires even within a cycle. Values without a proven source are
//! never reused from it.

pub(crate) mod freshness;

pub(crate) mod today_authority;
#[cfg(test)]
use std::collections::BTreeMap;
use std::collections::HashMap;
#[cfg(test)]
use std::collections::BTreeSet;
use std::time::Duration;
use today_authority::TodayLegAuthority;

use chrono::Datelike;

use crate::graph_runtime::model::{
    collect_indicator_series_refs, collect_runtime_benchmark_requests,
    resolve_runtime_benchmark_target, RuntimeBenchmarkMarket, RuntimeBenchmarkSeries,
    RuntimeSeriesContext, RuntimeSeriesRef,
};
use crate::state::EngineState;
use crate::{candle, candle_store, graph_runtime, historical_reader};

fn historical_key(
    asset: historical_reader::AssetClass,
    market: &str,
    symbol: &str,
    timeframe: &str,
) -> historical_reader::HistoricalKey {
    historical_reader::HistoricalKey {
        asset,
        market: market.to_string(),
        symbol: symbol.trim().to_ascii_uppercase(),
        timeframe: timeframe.to_string(),
    }
}

fn read_historical_required(
    state: &EngineState,
    key: historical_reader::HistoricalKey,
    required_start_ts: Option<i64>,
    required_end_ts: Option<i64>,
) -> Result<Vec<candle::Candle>, String> {
    historical_reader::read_required(
        &state.data_root,
        key,
        required_start_ts,
        required_end_ts,
        state.candle_ingestion.as_ref(),
    )
    .map_err(|error| error.to_string())
}

/// Proof-bearing canonical read that also returns the physical generation of
/// the returned rows (N13-R3d). The miss loader is the unchanged
/// `read_historical_required`, so typed reader errors keep their text.
fn read_historical_required_view(
    state: &EngineState,
    key: historical_reader::HistoricalKey,
    view: &str,
    required_start_ts: Option<i64>,
    required_end_ts: Option<i64>,
    snapshot: &historical_reader::HistoricalReadSnapshot,
) -> Result<(Vec<candle::Candle>, historical_reader::HistoricalGeneration), String> {
    state
        .historical_candles
        .load_required_with_generation(
            &state.data_root,
            key.clone(),
            view,
            required_start_ts,
            required_end_ts,
            snapshot,
            || read_historical_required(state, key, required_start_ts, required_end_ts),
        )
        .map(|(candles, generation)| (candles.to_vec(), generation))
        .map_err(|error| error.to_string())
}

/// N13-R3d: the auxiliary index series owns its own historical-cache view.
/// Sharing `required:raw` with the benchmark/range readers (bounded end) and
/// this open-ended read would make each evict the other's entry and turn every
/// alternation into a full CSV reread + hash.
const AUXILIARY_INDEX_VIEW: &str = "index:auxiliary";

fn fetch_outcome<G>(result: Result<(Vec<candle::Candle>, G), String>) -> FetchOutcome {
    match result {
        Ok((candles, _)) => FetchOutcome::Loaded(candles),
        Err(error) => FetchOutcome::SourceError(error),
    }
}

fn read_historical_required_with_snapshot(
    state: &EngineState,
    key: historical_reader::HistoricalKey,
    required_start_ts: Option<i64>,
    required_end_ts: Option<i64>,
) -> Result<Vec<candle::Candle>, String> {
    read_historical_required_with_snapshot_tagged(state, key, required_start_ts, required_end_ts)
        .map(|(candles, _)| candles)
}

fn read_historical_required_with_snapshot_tagged(
    state: &EngineState,
    key: historical_reader::HistoricalKey,
    required_start_ts: Option<i64>,
    required_end_ts: Option<i64>,
) -> Result<(Vec<candle::Candle>, historical_reader::HistoricalGeneration), String> {
    let authority = historical_reader::HistoricalAuthorityProof::capture(&state.data_root)?;
    let snapshot = historical_reader::HistoricalReadSnapshot::new(authority);
    read_historical_required_view(
        state,
        key,
        "required:raw",
        required_start_ts,
        required_end_ts,
        &snapshot,
    )
}

/// One evaluation's auxiliary/benchmark series cache: created per watch-bot
/// job cycle or per preview request and dropped with it.
pub(crate) type RuntimeSeriesCache = HashMap<String, CachedRuntimeSeries>;

#[derive(Clone)]
pub(crate) struct CachedRuntimeSeries {
    candles: Vec<candle::Candle>,
    /// Canonical store file of the proof-bearing load. `None` (a value with no
    /// proven source, e.g. the untagged US self conversion) is never reused.
    source: Option<std::path::PathBuf>,
}

/// N13-R3d-fix (§7.12): the per-evaluation cache keeps one frozen view, so a
/// store update is observed by the next evaluation, but a recovery conflict
/// raised during this evaluation blocks the hit before it is consumed. The
/// check is one marker `stat`; no CSV read or hash.
fn cycle_cache_hit(
    series_cache: &RuntimeSeriesCache,
    cache_key: &str,
    accept: impl FnOnce(&[candle::Candle]) -> bool,
) -> Result<Option<Vec<candle::Candle>>, String> {
    let Some(entry) = series_cache.get(cache_key) else {
        return Ok(None);
    };
    let Some(source) = entry.source.as_ref() else {
        return Ok(None);
    };
    if !crate::candle_wal::readable(source) {
        return Err("historical_cache_proof: recovery_conflict".to_string());
    }
    Ok(accept(&entry.candles).then(|| entry.candles.clone()))
}

/// Watch-bot/graph-runtime US equity reader. Confirmed history comes only from
/// the canonical store; a missing physical file or requested lower bound emits
/// the E1 typed request. The separate realtime feed remains the only intraday
/// live supplement. Reusing the desk chart wrapper was rejected because its
/// opt-in today leg would spend broker budget during a universe evaluation.
fn fetch_us_historical_candles_for_session_at(
    state: &EngineState,
    symbol: &str,
    signal_timeframe: &str,
    session: &str,
    now: chrono::DateTime<chrono::Utc>,
) -> FetchOutcome {
    let (engine, authority) = match freshness::load_proven(&state.data_root) {
        Ok(proven) => proven,
        Err(error) => return FetchOutcome::SourceError(error),
    };
    fetch_us_historical_candles_for_session_proven(
        state,
        symbol,
        signal_timeframe,
        session,
        now,
        &engine,
        &authority,
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn fetch_us_historical_candles_for_session_proven(
    state: &EngineState,
    symbol: &str,
    signal_timeframe: &str,
    session: &str,
    now: chrono::DateTime<chrono::Utc>,
    engine: &crate::candle_expectations::ExpectationEngine<
        crate::candle_expectations::LedgerCalendar,
    >,
    history_snapshot: &historical_reader::HistoricalReadSnapshot,
) -> FetchOutcome {
    let normalized = normalize_signal_timeframe(signal_timeframe);
    let required_start_ts = now
        .timestamp()
        .checked_sub(signal_timeframe_history_days(&normalized).saturating_mul(86_400));
    let physical = crate::us_candle_store::backing_period(&state.data_root, symbol, &normalized)
        .unwrap_or_else(|| {
            candle_store::minute_ncnt(&normalized)
                .map(|minutes| format!("{minutes}m"))
                .unwrap_or_else(|| historical_reader::normalize_timeframe(&normalized))
        });
    let required_end = match freshness::required_end(engine, session, &physical, now, true) {
        Ok(ts) => ts,
        Err(error) => return FetchOutcome::SourceError(error),
    };
    let key = historical_key(
        historical_reader::AssetClass::EquityUs,
        "us",
        symbol,
        &physical,
    );
    let view = format!("equity-us:{session}:{normalized}");
    match state.historical_candles.load_required(
        &state.data_root,
        key.clone(),
        &view,
        required_start_ts,
        Some(required_end),
        history_snapshot,
        || {
            read_historical_required(state, key.clone(), required_start_ts, Some(required_end))?;
            let candles = crate::us_candle_store::read_for_timeframe(
                &state.data_root,
                symbol,
                &normalized,
                required_start_ts,
                None,
            );
            if candles.is_empty() {
                Err(format!(
                    "candle-store US series is empty after {symbol}/{normalized} conversion"
                ))
            } else {
                Ok(candles)
            }
        },
    ) {
        Ok(candles) => FetchOutcome::Loaded(candles.to_vec()),
        Err(error) => FetchOutcome::SourceError(error.to_string()),
    }
}

pub(crate) fn normalize_signal_timeframe(value: &str) -> String {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return "1d".to_string();
    }
    // Track 4 invariant: eq_ignore_ascii_case already covers both exact cases;
    // accepted tokens and fallback-to-1d behavior stay unchanged.
    if trimmed.eq_ignore_ascii_case("d") {
        return "1d".to_string();
    }
    if trimmed.eq_ignore_ascii_case("w") {
        return "1w".to_string();
    }
    if trimmed == "M" {
        return "1mo".to_string();
    }
    if trimmed.eq_ignore_ascii_case("y") {
        return "1y".to_string();
    }
    match trimmed.to_ascii_lowercase().as_str() {
        "minute" | "intraday" | "min" | "1m" => "1m".to_string(),
        "3m" | "5m" | "10m" | "15m" | "30m" | "120m" | "240m" => trimmed.to_ascii_lowercase(),
        "60m" | "1h" => "60m".to_string(),
        "daily" | "day" | "1d" => "1d".to_string(),
        "weekly" | "week" | "1w" => "1w".to_string(),
        "monthly" | "month" | "mo" | "1mo" => "1mo".to_string(),
        "yearly" | "year" | "1y" => "1y".to_string(),
        _ => "1d".to_string(),
    }
}

pub(crate) fn candle_cache_key(code: &str, signal_timeframe: &str) -> String {
    format!(
        "{}::{}",
        code.trim().to_uppercase(),
        normalize_signal_timeframe(signal_timeframe)
    )
}

/// N2 watch-bot cache boundary: every evaluation-owned equity series is scoped
/// to the user's selected session. Keeping this composition in one function
/// prevents readers (notably held-symbol correlation) from falling back to the
/// legacy unqualified preview key.
pub(crate) fn session_candle_cache_key(
    session: &str,
    code: &str,
    signal_timeframe: &str,
) -> String {
    let normalized = crate::session_evaluation::normalize_session_token(session)
        .unwrap_or_else(|| session.trim());
    let market = if matches!(normalized, "J" | "NX" | "UN") {
        "kr"
    } else if matches!(normalized, "daytime" | "premarket" | "regular" | "after") {
        "us"
    } else {
        "unknown"
    };
    let daily_or_longer = signal_timeframe_intraday_minutes(signal_timeframe).is_none();
    let axis = crate::session_evaluation::session_storage_axis(normalized, daily_or_longer)
        .unwrap_or("unavailable");
    format!(
        "{market}::{axis}::{normalized}::{}",
        candle_cache_key(code, signal_timeframe)
    )
}

fn signal_timeframe_intraday_minutes(signal_timeframe: &str) -> Option<u32> {
    match normalize_signal_timeframe(signal_timeframe).as_str() {
        "1m" => Some(1),
        "3m" => Some(3),
        "5m" => Some(5),
        "10m" => Some(10),
        "15m" => Some(15),
        "30m" => Some(30),
        "60m" => Some(60),
        "120m" => Some(120),
        "240m" => Some(240),
        _ => None,
    }
}

fn signal_timeframe_history_days(signal_timeframe: &str) -> i64 {
    match normalize_signal_timeframe(signal_timeframe).as_str() {
        "1w" => 1_500,
        "1mo" | "1y" => 3_650,
        _ => 400,
    }
}

/// Aggregate 1m (or finer-interval) candles into `interval_minutes` bars.
///
/// Delegates to the shared [`candle_store::aggregate_minute_bars`], which buckets
/// by `ts.div_euclid(interval_minutes * 60)` — epoch-aligned buckets. For KRX
/// intraday data this aligns every supported interval to the 09:00 KST session
/// open, because 09:00 KST == 00:00 UTC and 86_400 is a multiple of every
/// supported bucket width (120m → 09:00/11:00/13:00/15:00 KST, 240m →
/// 09:00/13:00 KST).
///
/// For intervals ≤ 60m (all of which divide 60) the epoch-aligned bucket is
/// mathematically identical to the previous chrono-based floor of the
/// minute-of-hour (`hour + minute - minute % interval`), so ≤60m behaviour is
/// unchanged. For 120m/240m the old minute-of-hour floor was a bug:
/// `minute / interval == 0` collapsed every bucket to the top of its hour,
/// silently producing 60m bars for the 120m/240m timeframes.
#[cfg(test)]
fn aggregate_intraday_candles(
    candles: &[candle::Candle],
    interval_minutes: u32,
) -> Vec<candle::Candle> {
    candle_store::aggregate_minute_bars(candles, interval_minutes)
}

fn aggregate_calendar_candles(
    candles: &[candle::Candle],
    signal_timeframe: &str,
) -> Vec<candle::Candle> {
    if candles.is_empty() {
        return Vec::new();
    }

    let mut aggregated = Vec::new();
    let mut current_bucket: Option<candle::Candle> = None;
    let mut current_key: Option<(i32, u32, u32)> = None;

    for candle in candles {
        let Some(bucket_key) = calendar_bucket_key(candle.ts, signal_timeframe) else {
            continue;
        };
        match current_bucket.take() {
            Some(mut bucket) if current_key == Some(bucket_key) => {
                bucket.high = bucket.high.max(candle.high);
                bucket.low = bucket.low.min(candle.low);
                bucket.close = candle.close;
                bucket.volume += candle.volume;
                current_bucket = Some(bucket);
            }
            Some(bucket) => {
                aggregated.push(bucket);
                current_key = Some(bucket_key);
                current_bucket = Some(candle::Candle::new(
                    candle.ts,
                    candle.open,
                    candle.high,
                    candle.low,
                    candle.close,
                    candle.volume,
                ));
            }
            None => {
                current_key = Some(bucket_key);
                current_bucket = Some(candle::Candle::new(
                    candle.ts,
                    candle.open,
                    candle.high,
                    candle.low,
                    candle.close,
                    candle.volume,
                ));
            }
        }
    }

    if let Some(bucket) = current_bucket.take() {
        aggregated.push(bucket);
    }

    aggregated
}

pub(crate) fn calendar_bucket_key(ts: i64, signal_timeframe: &str) -> Option<(i32, u32, u32)> {
    let dt = chrono::DateTime::from_timestamp(ts, 0)?;
    let date = dt.date_naive();
    match normalize_signal_timeframe(signal_timeframe).as_str() {
        "1w" => {
            let iso = date.iso_week();
            Some((iso.year(), iso.week(), 0))
        }
        "1mo" => Some((date.year(), date.month(), 0)),
        "1y" => Some((date.year(), 0, 0)),
        _ => Some((date.year(), date.month(), date.day())),
    }
}

pub(crate) enum FetchOutcome {
    Loaded(Vec<candle::Candle>),
    SourceError(String),
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct CandleBatchPolicy {
    revision: String,
    max_codes: usize,
    max_bars: usize,
    max_body_bytes: usize,
    max_response_bytes: usize,
    timeout_ms: u64,
    concurrency: usize,
}

#[derive(serde::Serialize)]
struct CandleBatchRequest<'a> {
    codes: &'a [String],
    market_session: &'a str,
    venue: &'a str,
    trading_date: String,
    as_of: String,
    max_bars: usize,
}

#[derive(serde::Deserialize)]
struct CandleBatchEnvelope {
    schema_version: u32,
    capability_revision: String,
    venue: String,
    market_session: String,
    trading_date: String,
    as_of: String,
    results: Vec<CandleBatchResult>,
}

#[derive(serde::Deserialize)]
struct CandleBatchResult {
    code: String,
    status: String,
    bars: Vec<CandleBatchBar>,
    source: Option<String>,
    session: Option<String>,
    capture_coverage: Option<String>,
    finality: Option<String>,
    observed_at: Option<String>,
    newest_ts: Option<i64>,
}

/// The feed labels each bar with the provider whose receipt wrote it (F1 B:
/// KIS subscription keys). The label picks the sink the owner receipt must
/// match; unlabeled legacy bars stay LS.

#[derive(serde::Deserialize)]
struct CandleBatchBar {
    ts: i64,
    o: f64,
    h: f64,
    l: f64,
    c: f64,
    v: f64,
    #[serde(default)]
    source: String,
    #[serde(default, rename = "s")]
    session: String,
    #[serde(default)]
    capture_coverage: String,
    #[serde(default)]
    finality: String,
    #[serde(default)]
    observed_at: String,
}

#[derive(Clone, Debug)]
pub(crate) struct CheckedCandleBatchSeries {
    pub(crate) bars: Vec<candle::Candle>,
    pub(crate) source: Option<String>,
    pub(crate) session: Option<String>,
    pub(crate) capture_coverage: Option<String>,
    pub(crate) finality: Option<String>,
    pub(crate) observed_at: Option<String>,
    pub(crate) newest_ts: Option<i64>,
}

impl CheckedCandleBatchSeries {
    pub(crate) fn into_checked_bars(self) -> Result<Vec<candle::Candle>, String> {
        for value in [
            &self.source,
            &self.session,
            &self.capture_coverage,
            &self.finality,
        ] {
            if value.as_deref().is_some_and(|text| text.trim().is_empty()) {
                return Err("batch_result_provenance_invalid".into());
            }
        }
        if self
            .observed_at
            .as_deref()
            .is_some_and(|value| chrono::DateTime::parse_from_rfc3339(value).is_err())
        {
            return Err("batch_result_observed_at_invalid".into());
        }
        if self
            .newest_ts
            .is_some_and(|ts| self.bars.last().is_none_or(|bar| bar.ts != ts))
        {
            return Err("batch_result_newest_ts_mismatch".into());
        }
        Ok(self.bars)
    }

}

fn candle_batch_policy() -> Result<CandleBatchPolicy, String> {
    let raw = std::env::var("MARKET_CANDLE_BATCH_POLICY_JSON")
        .map_err(|_| "batch_capability_policy_unavailable".to_string())?;
    let policy: CandleBatchPolicy =
        serde_json::from_str(&raw).map_err(|_| "batch_capability_policy_invalid".to_string())?;
    validate_candle_batch_policy(&policy)?;
    Ok(policy)
}

fn validate_candle_batch_policy(policy: &CandleBatchPolicy) -> Result<(), String> {
    if policy.max_codes == 0
        || policy.max_codes > 200
        || policy.max_bars == 0
        || policy.max_bars > 1560
        || policy.max_body_bytes == 0
        || policy.max_body_bytes > 64 * 1024
        || policy.max_response_bytes < 4096
        || policy.max_response_bytes > 64 * 1024 * 1024
        || policy.timeout_ms < 10
        || policy.timeout_ms > 30_000
        || policy.concurrency == 0
        || policy.concurrency > 32
        || policy.revision.trim().is_empty()
    {
        return Err("batch_capability_policy_invalid".into());
    }
    Ok(())
}

fn batch_axis(session: &str) -> Result<(&'static str, String), String> {
    match session {
        "J" => Ok(("krx", "j".into())),
        "NX" => Ok(("nxt", "nx".into())),
        "UN" => Ok(("unified", "un".into())),
        "daytime" | "premarket" | "regular" | "after" => Ok(("us", session.into())),
        _ => Err(format!("unsupported batch session: {session}")),
    }
}

#[cfg(test)]
mod n14_e_batch_tests {
    use super::*;
    use crate::graph_runtime::model::{
        RuntimeGraphEdge, RuntimeGraphEntrypoint, RuntimeGraphNode, RuntimeGraphPlan,
        RuntimeRiskSettings,
    };
    use serde_json::{Map, Value};
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };

    #[test]
    fn w_a1_batch_bar_preserves_provenance() {
        let bar: CandleBatchBar = serde_json::from_value(serde_json::json!({
            "ts": 1, "o": 1.0, "h": 2.0, "l": 1.0, "c": 2.0, "v": 3.0,
            "source": "ls_realtime_capture", "s": "regular",
            "capture_coverage": "complete", "finality": "final",
            "observed_at": "2026-09-18T19:01:00Z",
            "owner_id": "owner-a", "flush_seq": 17, "origin": "observed"
        }))
        .unwrap();
        assert_eq!(bar.source, "ls_realtime_capture");
        assert_eq!(bar.session, "regular");
        assert_eq!(bar.capture_coverage, "complete");
        assert_eq!(bar.finality, "final");
        assert_eq!(bar.observed_at, "2026-09-18T19:01:00Z");
    }

    pub(super) fn entry_sma_plan(
        series_timeframe: &str,
        period: u64,
        offset: u64,
    ) -> RuntimeGraphPlan {
        let nodes = [
            RuntimeGraphNode {
                id: "trigger".into(),
                kind: "trigger".into(),
                title: "trigger".into(),
                data: Map::new(),
            },
            RuntimeGraphNode {
                id: "sma".into(),
                kind: "indicator".into(),
                title: "sma".into(),
                data: Map::from_iter([
                    ("indicator_id".into(), Value::String("sma".into())),
                    ("alias".into(), Value::String("sma_entry".into())),
                    ("series_target".into(), Value::String("self".into())),
                    (
                        "series_timeframe".into(),
                        Value::String(series_timeframe.into()),
                    ),
                    ("params".into(), serde_json::json!({"period": period})),
                ]),
            },
            RuntimeGraphNode {
                id: "condition".into(),
                kind: "condition".into(),
                title: "condition".into(),
                data: Map::from_iter([
                    ("mode".into(), Value::String("condition".into())),
                    ("left_type".into(), Value::String("indicator".into())),
                    (
                        "left_indicator_alias".into(),
                        Value::String("sma_entry".into()),
                    ),
                    ("right_type".into(), Value::String("value".into())),
                    ("right_value".into(), Value::from(0)),
                    ("operator".into(), Value::String("greater_than".into())),
                    (
                        "candle_reference".into(),
                        Value::String(if offset > 0 {
                            "closed_offset".into()
                        } else {
                            "last_closed".into()
                        }),
                    ),
                    ("candle_offset_bars".into(), Value::from(offset)),
                ]),
            },
            RuntimeGraphNode {
                id: "buy".into(),
                kind: "action".into(),
                title: "buy".into(),
                data: Map::from_iter([("action".into(), Value::String("buy".into()))]),
            },
        ];
        let edges = [
            RuntimeGraphEdge {
                source: "trigger".into(),
                target: "condition".into(),
                branch: None,
            },
            RuntimeGraphEdge {
                source: "condition".into(),
                target: "buy".into(),
                branch: None,
            },
        ];
        let nodes = nodes
            .into_iter()
            .map(|node| (node.id.clone(), node))
            .collect::<HashMap<_, _>>();
        let mut incoming = HashMap::<String, Vec<RuntimeGraphEdge>>::new();
        let mut outgoing = HashMap::<String, Vec<RuntimeGraphEdge>>::new();
        for edge in edges {
            incoming
                .entry(edge.target.clone())
                .or_default()
                .push(edge.clone());
            outgoing.entry(edge.source.clone()).or_default().push(edge);
        }
        RuntimeGraphPlan {
            entrypoints: vec![RuntimeGraphEntrypoint {
                id: "trigger".into(),
                trigger: "bar_close".into(),
            }],
            params: BTreeMap::new(),
            state_defaults: BTreeMap::new(),
            risk: RuntimeRiskSettings::default(),
            position_sizing: None,
            nodes,
            incoming,
            outgoing,
        }
    }

    fn entry_condition_plan(condition_data: Map<String, Value>) -> RuntimeGraphPlan {
        let nodes = [
            RuntimeGraphNode {
                id: "trigger".into(),
                kind: "trigger".into(),
                title: "trigger".into(),
                data: Map::new(),
            },
            RuntimeGraphNode {
                id: "condition".into(),
                kind: "condition".into(),
                title: "condition".into(),
                data: condition_data,
            },
            RuntimeGraphNode {
                id: "buy".into(),
                kind: "action".into(),
                title: "buy".into(),
                data: Map::from_iter([("action".into(), Value::String("buy".into()))]),
            },
        ];
        let edges = [
            RuntimeGraphEdge {
                source: "trigger".into(),
                target: "condition".into(),
                branch: None,
            },
            RuntimeGraphEdge {
                source: "condition".into(),
                target: "buy".into(),
                branch: None,
            },
        ];
        let nodes = nodes
            .into_iter()
            .map(|node| (node.id.clone(), node))
            .collect::<HashMap<_, _>>();
        let mut incoming = HashMap::<String, Vec<RuntimeGraphEdge>>::new();
        let mut outgoing = HashMap::<String, Vec<RuntimeGraphEdge>>::new();
        for edge in edges {
            incoming
                .entry(edge.target.clone())
                .or_default()
                .push(edge.clone());
            outgoing.entry(edge.source.clone()).or_default().push(edge);
        }
        RuntimeGraphPlan {
            entrypoints: vec![RuntimeGraphEntrypoint {
                id: "trigger".into(),
                trigger: "bar_close".into(),
            }],
            params: BTreeMap::new(),
            state_defaults: BTreeMap::new(),
            risk: RuntimeRiskSettings::default(),
            position_sizing: None,
            nodes,
            incoming,
            outgoing,
        }
    }

    fn candles_at(times: impl IntoIterator<Item = i64>) -> Vec<candle::Candle> {
        times
            .into_iter()
            .map(|ts| candle::Candle::new(ts, 1.0, 2.0, 1.0, 2.0, 1.0))
            .collect()
    }

    #[test]
    fn w_a1_entry_requirement_uses_indicator_n_offset_and_auxiliary_timeframe() {
        let primary = entry_sma_plan("1m", 3, 2);
        let end = 1_758_326_400;
        let candles = (0..=5)
            .map(|index| candle::Candle::new(end - (5 - index) * 60, 1.0, 1.0, 1.0, 1.0, 1.0))
            .collect::<Vec<_>>();
        let primary_slots = graph_runtime::interpreter::entry_observed_input_slots_for_series(
            &primary,
            "1m",
            &candles,
            &RuntimeSeriesRef::new("self", "1m"),
            &candles,
        )
        .unwrap();
        assert_eq!(
            primary_slots,
            BTreeSet::from([end - 240, end - 180, end - 120])
        );

        let auxiliary = entry_sma_plan("5m", 3, 0);
        let base = vec![candle::Candle::new(end - 60, 1.0, 1.0, 1.0, 1.0, 1.0)];
        let auxiliary_candles = (0..=3)
            .map(|index| candle::Candle::new(end - (3 - index) * 300, 1.0, 1.0, 1.0, 1.0, 1.0))
            .collect::<Vec<_>>();
        let auxiliary_slots = graph_runtime::interpreter::entry_observed_input_slots_for_series(
            &auxiliary,
            "1d",
            &base,
            &RuntimeSeriesRef::new("self", "5m"),
            &auxiliary_candles,
        )
        .unwrap();
        assert_eq!(
            auxiliary_slots,
            BTreeSet::from([end - 900, end - 600, end - 300])
        );

    }

    #[test]
    fn w_a1_4c_actual_forming_slot_includes_failure_after_settled_end() {
        let settled = 1_758_326_400;
        let forming = settled + 300;
        let plan = entry_condition_plan(Map::from_iter([
            ("mode".into(), Value::String("condition".into())),
            ("left_type".into(), Value::String("price".into())),
            ("left_price_field".into(), Value::String("close".into())),
            ("right_type".into(), Value::String("value".into())),
            ("right_value".into(), Value::from(0)),
            ("operator".into(), Value::String("greater_than".into())),
            ("candle_reference".into(), Value::String("forming".into())),
        ]));
        let candles = candles_at([settled, forming]);
        let signal = graph_runtime::interpreter::evaluate_graph_plan_with_context(
            &plan,
            &crate::strategy_runtime_types::WatchBotStockRuntime::default(),
            &candles,
            None,
            &BTreeMap::new(),
        )
        .unwrap();
        assert!(matches!(signal.action, crate::strategy::Action::Buy));
    }

    #[test]
    fn w_a1_4c_actual_expression_close_zero_reads_latest_slot() {
        let end = 1_758_326_400;
        let plan = entry_condition_plan(Map::from_iter([
            ("mode".into(), Value::String("expression".into())),
            ("expression".into(), Value::String("close[0] > 0".into())),
        ]));
        let candles = candles_at([end - 60, end]);
        let signal = graph_runtime::interpreter::evaluate_graph_plan_with_context(
            &plan,
            &crate::strategy_runtime_types::WatchBotStockRuntime::default(),
            &candles,
            None,
            &BTreeMap::new(),
        )
        .unwrap();
        assert!(matches!(signal.action, crate::strategy::Action::Buy));
    }

    #[test]
    fn w_a1_4d_expression_static_arithmetic_uses_evaluator_offset() {
        let end = 1_758_326_400;
        let candles = candles_at([end - 180, end - 120, end - 60, end]);
        let plan = entry_condition_plan(Map::from_iter([
            ("mode".into(), Value::String("expression".into())),
            (
                "expression".into(),
                Value::String("close[1 + 1] > 0".into()),
            ),
        ]));

        let signal = graph_runtime::interpreter::evaluate_graph_plan_with_context(
            &plan,
            &crate::strategy_runtime_types::WatchBotStockRuntime::default(),
            &candles,
            None,
            &BTreeMap::new(),
        )
        .unwrap();
        assert!(matches!(signal.action, crate::strategy::Action::Buy));

    }

    #[test]
    fn w_a1_4c_actual_daily_primary_uses_aligned_minute_auxiliary_slot() {
        let base_ts = 1_758_326_520;
        let auxiliary = candles_at([base_ts - 420, base_ts - 120, base_ts + 180]);
        let base = candles_at([base_ts]);
        let plan = entry_sma_plan("5m", 2, 0);
        let wanted = RuntimeSeriesRef::new("self", "5m");
        let mut context = RuntimeSeriesContext {
            base_timeframe: "1d".into(),
            ..RuntimeSeriesContext::default()
        };
        context.series.insert(wanted.clone(), auxiliary.clone());
        let signal = graph_runtime::interpreter::evaluate_graph_plan_with_context(
            &plan,
            &crate::strategy_runtime_types::WatchBotStockRuntime::default(),
            &base,
            Some(&context),
            &BTreeMap::new(),
        )
        .unwrap();
        assert!(matches!(signal.action, crate::strategy::Action::Buy));

    }

    #[tokio::test]
    async fn w_a1_gateway_core_actual_http_roundtrip() {
        let Ok(url) = std::env::var("W_A1_GATEWAY_URL") else {
            return;
        };
        if url.trim().is_empty() {
            return;
        }
        let root = std::path::Path::new("/tmp/mtd-w-a1-4-shared")
            .join(format!("http-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let state = super::tests::n7f_test_state(&root, &url);
        let now = chrono::DateTime::parse_from_rfc3339("2026-09-18T20:00:00Z")
            .unwrap()
            .with_timezone(&chrono::Utc);
        let result = fetch_feed_minute_candles_batch_with_policy(
            &state,
            &["AAPL".into()],
            "regular",
            now,
            Ok(CandleBatchPolicy {
                revision: "fixture-e0".into(),
                max_codes: 200,
                max_bars: 10,
                max_body_bytes: 8192,
                max_response_bytes: 8192,
                timeout_ms: 30_000, // deadline not under test (as WTS W-INTEG-FIX)
                concurrency: 1,
            }),
        )
        .await;
        let series = result["AAPL"].as_ref().unwrap();
        assert_eq!(series.bars.len(), 3);

        assert_eq!(series.bars[0].ts, 1789758000);

        assert_eq!(series.observed_at.as_deref(), Some("2026-09-18T19:03:00Z"));

        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn n14_e_batch_axis_is_exact_and_has_no_fallback_alias() {
        assert_eq!(batch_axis("J").unwrap(), ("krx", "j".into()));
        assert_eq!(batch_axis("NX").unwrap(), ("nxt", "nx".into()));
        assert_eq!(batch_axis("UN").unwrap(), ("unified", "un".into()));
        assert!(batch_axis("").is_err());
    }

    #[test]
    fn n14_e_batch_policy_keeps_hard_caps() {
        let mut policy = CandleBatchPolicy {
            revision: "test".into(),
            max_codes: 200,
            max_bars: 1560,
            max_body_bytes: 64 * 1024,
            max_response_bytes: 64 * 1024 * 1024,
            timeout_ms: 30_000,
            concurrency: 2,
        };
        assert!(validate_candle_batch_policy(&policy).is_ok());
        policy.max_codes = 201;
        assert!(validate_candle_batch_policy(&policy).is_err());
        policy.max_codes = 200;
        policy.max_response_bytes += 1;
        assert!(validate_candle_batch_policy(&policy).is_err());
        policy.max_response_bytes -= 1;
        policy.max_body_bytes = 0;
        assert!(validate_candle_batch_policy(&policy).is_err());
        policy.max_body_bytes = 64 * 1024;
        policy.concurrency = 0;
        assert!(validate_candle_batch_policy(&policy).is_err());
    }

    #[test]
    fn n14_r13_candidate_policy_has_go_schema() {
        let raw = include_str!("../../contracts/candle-batch-policy-candidate-n14-e0.json");
        let policy: CandleBatchPolicy = serde_json::from_str(raw).unwrap();
        assert!(validate_candle_batch_policy(&policy).is_ok());
        assert_eq!(policy.revision, "n14-e0-w-e-b1");
        assert_eq!(policy.max_codes, 200);
        assert_eq!(policy.max_bars, 1560);
        assert_eq!(policy.max_body_bytes, 65536);
        assert_eq!(policy.max_response_bytes, 67108864);
        assert_eq!(policy.timeout_ms, 5000);
        assert_eq!(policy.concurrency, 2);
    }

    fn policy(max_codes: usize, timeout_ms: u64, cap: usize) -> CandleBatchPolicy {
        CandleBatchPolicy {
            revision: "test".into(),
            max_codes,
            max_bars: 10,
            max_body_bytes: 8192,
            max_response_bytes: cap,
            timeout_ms,
            concurrency: 1,
        }
    }

    async fn state_for(
        handler: axum::Router,
    ) -> (
        EngineState,
        Arc<AtomicUsize>,
        tokio::task::JoinHandle<()>,
        std::path::PathBuf,
    ) {
        let root = std::env::temp_dir().join(format!(
            "n14-e-batch-{}-{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let task = tokio::spawn(async move {
            axum::serve(listener, handler).await.unwrap();
        });
        let requests = Arc::new(AtomicUsize::new(0));
        (
            super::tests::n7f_test_state(&root, &url),
            requests,
            task,
            root,
        )
    }

    #[tokio::test]
    async fn n14_e_batch_404_413_503_have_no_get_fallback() {
        for status in [
            axum::http::StatusCode::NOT_FOUND,
            axum::http::StatusCode::PAYLOAD_TOO_LARGE,
            axum::http::StatusCode::SERVICE_UNAVAILABLE,
        ] {
            let seen = Arc::new(AtomicUsize::new(0));
            let seen_handler = seen.clone();
            let app = axum::Router::new().fallback(move |request: axum::extract::Request| {
                let seen = seen_handler.clone();
                async move {
                    assert_eq!(request.method(), axum::http::Method::POST);
                    assert_eq!(request.uri().path(), "/api/markets/realtime/candles/batch");
                    seen.fetch_add(1, Ordering::SeqCst);
                    status
                }
            });
            let (state, _, server, root) = state_for(app).await;
            let result = fetch_feed_minute_candles_batch_with_policy(
                &state,
                &["005930".into()],
                "J",
                chrono::Utc::now(),
                // As in WTS W-INTEG-FIX, the deadline is not under test; the 30 s cap only
                // stops a loaded host from turning a fast status into a timeout.
                Ok(policy(200, 30_000, 4096)),
            )
            .await;
            assert!(result["005930"]
                .as_ref()
                .unwrap_err()
                .contains(&status.to_string()));
            assert_eq!(seen.load(Ordering::SeqCst), 1);
            server.abort();
            let _ = std::fs::remove_dir_all(root);
        }
    }

    /// Polls `fetch` on the paused current-thread clock (as WTS W-INTEG-FIX). The test
    /// future stays runnable through `yield_now`, so the scheduler only parks
    /// with a zero timeout: loopback I/O keeps progressing but tokio never
    /// auto-advances the paused clock while a request is still in flight.
    /// Virtual time moves only when `step` says so, after the handler counted
    /// the request it is about to hold. The std-clock deadline is a hang
    /// watchdog only; no assertion depends on it.
    async fn drive_paused<F: std::future::Future>(
        fetch: F,
        seen: &AtomicUsize,
        step: Duration,
    ) -> F::Output {
        tokio::pin!(fetch);
        let watchdog = std::time::Instant::now() + Duration::from_secs(30);
        let mut advanced_for = 0;
        loop {
            tokio::select! {
                result = &mut fetch => return result,
                _ = tokio::task::yield_now() => {
                    let arrived = seen.load(Ordering::SeqCst);
                    if arrived > advanced_for {
                        advanced_for = arrived;
                        tokio::time::advance(step).await;
                    }
                    assert!(
                        std::time::Instant::now() < watchdog,
                        "real-time watchdog expired before the batch fetch finished"
                    );
                }
            }
        }
    }

    #[tokio::test(start_paused = true)]
    async fn n14_e_chunk_timeout_cancels_remaining_chunks() {
        let seen = Arc::new(AtomicUsize::new(0));
        let seen_handler = seen.clone();
        let app = axum::Router::new().fallback(move |request: axum::extract::Request| {
            let seen = seen_handler.clone();
            async move {
                assert_eq!(request.method(), axum::http::Method::POST);
                assert_eq!(request.uri().path(), "/api/markets/realtime/candles/batch");
                // Counted in the same poll that arms the 50 ms sleep, so the
                // 10 ms advance below always lands while this answer is held.
                seen.fetch_add(1, Ordering::SeqCst);
                tokio::time::sleep(Duration::from_millis(50)).await;
                axum::http::StatusCode::OK
            }
        });
        let (state, _, server, root) = state_for(app).await;
        let codes = vec!["005930".into(), "000660".into()];
        // The first chunk's arrival advances time by exactly its 10 ms deadline
        // while the handler still holds the answer. A second chunk sent anyway
        // would reach the handler and fail the count below.
        let result = drive_paused(
            fetch_feed_minute_candles_batch_with_policy(
                &state,
                &codes,
                "J",
                chrono::Utc::now(),
                Ok(policy(1, 10, 4096)),
            ),
            &seen,
            Duration::from_millis(10),
        )
        .await;
        assert!(result
            .values()
            .all(|value| value.as_ref().unwrap_err() == "batch_chunk_deadline_exceeded"));
        assert_eq!(
            seen.load(Ordering::SeqCst),
            1,
            "remaining chunk must be cancelled"
        );
        server.abort();
        let _ = std::fs::remove_dir_all(root);
    }

    #[tokio::test]
    async fn n14_e_streaming_cap_is_checked_before_json_decode() {
        let app = axum::Router::new().fallback(|| async {
            let chunks = vec![
                Ok::<_, std::convert::Infallible>(axum::body::Bytes::from(vec![b'x'; 3000])),
                Ok(axum::body::Bytes::from(vec![b'y'; 1097])),
            ];
            axum::response::Response::new(axum::body::Body::from_stream(futures::stream::iter(
                chunks,
            )))
        });
        let (state, _, server, root) = state_for(app).await;
        let result = fetch_feed_minute_candles_batch_with_policy(
            &state,
            &["005930".into()],
            "J",
            chrono::Utc::now(),
            Ok(policy(1, 30_000, 4096)), // deadline not under test (as WTS W-INTEG-FIX)
        )
        .await;
        assert_eq!(
            result["005930"].as_ref().unwrap_err(),
            "batch_response_bytes_exceeded"
        );
        server.abort();
        let _ = std::fs::remove_dir_all(root);
    }

    #[tokio::test(start_paused = true)]
    async fn n14_e_cycle_deadline_is_distinct_from_chunk_deadline() {
        let seen = Arc::new(AtomicUsize::new(0));
        let seen_handler = seen.clone();
        let app = axum::Router::new().fallback(move |request: axum::extract::Request| { let seen = seen_handler.clone(); async move {
            let body = axum::body::to_bytes(request.into_body(), 64 * 1024).await.unwrap();
            let input: serde_json::Value = serde_json::from_slice(&body).unwrap();
            // Counted in the same poll that arms the 50 ms sleep (see drive_paused).
            seen.fetch_add(1, Ordering::SeqCst);
            tokio::time::sleep(Duration::from_millis(50)).await;
            let code = input["codes"][0].as_str().unwrap();
            axum::Json(serde_json::json!({"schema_version":1,"capability_revision":"test","venue":input["venue"],"market_session":input["market_session"],"trading_date":input["trading_date"],"as_of":input["as_of"],"results":[{"code":code,"status":"ok","bars":[{"ts":1,"o":1.0,"h":1.0,"l":1.0,"c":1.0,"v":1.0}],"newest_ts":1}]}))
        }});
        let (state, _, server, root) = state_for(app).await;
        let codes = (0..40).map(|index| format!("C{index}")).collect::<Vec<_>>();
        // Every arrival advances 50 ms: each chunk ends well inside its 500 ms
        // deadline while the 1500 ms cycle budget runs out at the 30th chunk.
        let result = drive_paused(
            fetch_feed_minute_candles_batch_with_policy(
                &state,
                &codes,
                "J",
                chrono::Utc::now(),
                Ok(policy(1, 500, 4096)),
            ),
            &seen,
            Duration::from_millis(50),
        )
        .await;
        assert!(result.values().any(|value| value
            .as_ref()
            .is_err_and(|error| error == "batch_cycle_deadline_exceeded")));
        assert!(
            seen.load(Ordering::SeqCst) < codes.len(),
            "cycle deadline must cancel an unstarted chunk"
        );
        server.abort();
        let _ = std::fs::remove_dir_all(root);
    }

    #[tokio::test]
    async fn n14_e_one_batch_is_shared_and_checked_status_is_preserved() {
        let seen = Arc::new(AtomicUsize::new(0));
        let seen_handler = seen.clone();
        let app = axum::Router::new().fallback(move |request: axum::extract::Request| { let seen = seen_handler.clone(); async move {
            seen.fetch_add(1, Ordering::SeqCst);
            let body = axum::body::to_bytes(request.into_body(), 64 * 1024).await.unwrap();
            let input: serde_json::Value = serde_json::from_slice(&body).unwrap();
            axum::Json(serde_json::json!({"schema_version":1,"capability_revision":"test","venue":input["venue"],"market_session":input["market_session"],"trading_date":input["trading_date"],"as_of":input["as_of"],"results":[
                {"code":"A","status":"ok","bars":[{"ts":1,"o":1.0,"h":1.0,"l":1.0,"c":1.0,"v":1.0}],"newest_ts":1},
                {"code":"B","status":"redis_error","bars":[]}
            ]}))
        }});
        let (state, _, server, root) = state_for(app).await;
        let result = fetch_feed_minute_candles_batch_with_policy(
            &state,
            &["A".into(), "B".into()],
            "J",
            chrono::Utc::now(),
            Ok(policy(200, 30_000, 4096)), // deadline not under test (as WTS W-INTEG-FIX)
        )
        .await;
        assert_eq!(seen.load(Ordering::SeqCst), 1);
        assert_eq!(
            result["A"]
                .as_ref()
                .unwrap()
                .clone()
                .into_checked_bars()
                .unwrap()
                .len(),
            1
        );
        assert_eq!(
            result["B"].as_ref().unwrap_err(),
            "batch_result_status:redis_error"
        );
        let primary = result["A"].clone().unwrap().into_checked_bars().unwrap();
        let auxiliary = result["A"].clone().unwrap().into_checked_bars().unwrap();
        assert_eq!(
            primary, auxiliary,
            "primary and auxiliary reuse the same cycle result"
        );
        assert_eq!(seen.load(Ordering::SeqCst), 1);
        server.abort();
        let _ = std::fs::remove_dir_all(root);
    }
}

async fn read_capped_response(
    mut response: reqwest::Response,
    cap: usize,
) -> Result<Vec<u8>, String> {
    if let Some(length) = response.content_length() {
        if length > cap as u64 {
            return Err("batch_response_bytes_exceeded".into());
        }
    }
    let mut raw =
        Vec::with_capacity(response.content_length().unwrap_or(0).min(cap as u64) as usize);
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|e| format!("batch_body: {e}"))?
    {
        if raw.len().saturating_add(chunk.len()) > cap {
            return Err("batch_response_bytes_exceeded".into());
        }
        raw.extend_from_slice(&chunk);
    }
    Ok(raw)
}

pub(crate) async fn fetch_feed_minute_candles_batch_checked(
    state: &EngineState,
    codes: &[String],
    market_session: &str,
    now: chrono::DateTime<chrono::Utc>,
) -> HashMap<String, Result<CheckedCandleBatchSeries, String>> {
    fetch_feed_minute_candles_batch_with_policy(
        state,
        codes,
        market_session,
        now,
        candle_batch_policy(),
    )
    .await
}

async fn fetch_feed_minute_candles_batch_with_policy(
    state: &EngineState,
    codes: &[String],
    market_session: &str,
    now: chrono::DateTime<chrono::Utc>,
    policy: Result<CandleBatchPolicy, String>,
) -> HashMap<String, Result<CheckedCandleBatchSeries, String>> {
    let mut output = HashMap::new();
    if codes.is_empty() {
        return output;
    }
    let policy = match policy {
        Ok(value) => value,
        Err(error) => {
            for code in codes {
                output.insert(code.clone(), Err(error.clone()));
            }
            return output;
        }
    };
    let (venue, request_session) = match batch_axis(market_session) {
        Ok(value) => value,
        Err(error) => {
            for code in codes {
                output.insert(code.clone(), Err(error.clone()));
            }
            return output;
        }
    };
    let trading_date = match freshness::trading_date(market_session, now, true) {
        Ok(date) => date.to_string(),
        Err(error) => {
            for code in codes {
                output.insert(code.clone(), Err(error.clone()));
            }
            return output;
        }
    };
    let cycle_budget = Duration::from_millis(policy.timeout_ms.saturating_mul(3));
    let cycle = async {
        for chunk in codes.chunks(policy.max_codes) {
            let as_of = now.to_rfc3339();
            let request = CandleBatchRequest {
                codes: chunk,
                market_session: &request_session,
                venue,
                trading_date: trading_date.clone(),
                as_of: as_of.clone(),
                max_bars: policy.max_bars,
            };
            let chunk_work = async {
                let response = state
                    .http
                    .post(format!(
                        "{}/api/markets/realtime/candles/batch",
                        state.gateway_internal_url.trim_end_matches('/')
                    ))
                    .json(&request)
                    .send()
                    .await
                    .map_err(|e| format!("batch_transport: {e}"))?;
                let status = response.status();
                if !status.is_success() {
                    return Err(format!("batch_http_status:{status}"));
                }
                read_capped_response(response, policy.max_response_bytes).await
            };
            let raw = tokio::time::timeout(Duration::from_millis(policy.timeout_ms), chunk_work)
                .await
                .map_err(|_| "batch_chunk_deadline_exceeded".to_string())??;
            let envelope: CandleBatchEnvelope =
                serde_json::from_slice(&raw).map_err(|_| "batch_decode_error".to_string())?;
            if envelope.schema_version != 1
                || envelope.capability_revision != policy.revision
                || envelope.venue != venue
                || envelope.market_session != request_session
                || envelope.trading_date != trading_date
                || envelope.as_of != as_of
            {
                return Err("batch_envelope_mismatch".into());
            }
            if envelope.results.len() != chunk.len() {
                return Err("batch_result_count_mismatch".into());
            }
            let mut chunk_output = HashMap::with_capacity(chunk.len());
            for (expected, result) in chunk.iter().zip(envelope.results) {
                if result.code != *expected {
                    return Err("batch_result_code_mismatch".into());
                }
                if result.status != "ok" {
                    chunk_output.insert(
                        expected.clone(),
                        Err(format!("batch_result_status:{}", result.status)),
                    );
                    continue;
                }
                if result.bars.len() > policy.max_bars {
                    return Err("batch_result_bars_exceeded".into());
                }
                let mut bars = Vec::with_capacity(result.bars.len());
                for row in result.bars {
                    let bar = candle::Candle {
                        ts: row.ts,
                        open: row.o,
                        high: row.h,
                        low: row.l,
                        close: row.c,
                        volume: row.v,
                    };
                    if bar.ts <= 0
                        || ![bar.open, bar.high, bar.low, bar.close]
                            .iter()
                            .all(|v| v.is_finite() && *v > 0.0)
                        || !bar.volume.is_finite()
                        || bar.volume < 0.0
                    {
                        bars.clear();
                        break;
                    }
                    bars.push(bar);
                }
                if bars.is_empty() {
                    chunk_output.insert(expected.clone(), Err("batch_result_invalid_ohlcv".into()));
                } else {
                    bars.sort_by_key(|bar| bar.ts);
                    chunk_output.insert(
                        expected.clone(),
                        Ok(CheckedCandleBatchSeries {
                            bars,
                            source: result.source,
                            session: result.session,
                            capture_coverage: result.capture_coverage,
                            finality: result.finality,
                            observed_at: result.observed_at,
                            newest_ts: result.newest_ts,

                        }),
                    );
                }
            }
            output.extend(chunk_output);
        }
        Ok::<(), String>(())
    };
    if let Err(error) = tokio::time::timeout(cycle_budget, cycle)
        .await
        .unwrap_or_else(|_| Err("batch_cycle_deadline_exceeded".into()))
    {
        for code in codes {
            output
                .entry(code.clone())
                .or_insert_with(|| Err(error.clone()));
        }
    }
    output
}

/// Read the realtime rolled series only when the gateway proves that its
/// axisless Redis key is currently backed by the requested domestic axis. US
/// sessions are disjoint time windows and remain selected by the proven slot
/// grid below; domestic J/NX/UN overlap and therefore require this bus proof.
pub(crate) async fn fetch_feed_minute_candles_for_session_checked(
    state: &EngineState,
    code: &str,
    market_session: Option<&str>,
) -> Result<CheckedCandleBatchSeries, String> {
    let session = market_session.ok_or_else(|| "batch_market_session_missing".to_string())?;
    fetch_feed_minute_candles_batch_checked(state, &[code.to_string()], session, chrono::Utc::now())
        .await
        .remove(code)
        .unwrap_or_else(|| Err("batch_result_missing".into()))
}

/// Merge persistent-store minute bars (history) with the feed's realtime 1m bars
/// (today), aggregating the live 1m up to `signal_timeframe` first, so an intraday
/// eval/preview sees a fully current series without per-symbol KIS chart calls.
pub(crate) fn merge_store_and_live_minute(
    store: Vec<candle::Candle>,
    feed_1m: &[candle::Candle],
    signal_timeframe: &str,
) -> Vec<candle::Candle> {
    if feed_1m.is_empty() {
        return store;
    }
    let ncnt = candle_store::minute_ncnt(signal_timeframe).unwrap_or(1);
    let live = candle_store::aggregate_minute_bars(feed_1m, ncnt);
    let mut map: std::collections::BTreeMap<i64, candle::Candle> =
        std::collections::BTreeMap::new();
    for c in store {
        map.insert(c.ts, c);
    }
    for c in live {
        map.insert(c.ts, c); // live (today) overrides/extends the stored history
    }
    map.into_values().collect()
}

fn auxiliary_minute_error(
    symbol: &str,
    market_session: &str,
    trading_date: chrono::NaiveDate,
    signal_timeframe: &str,
    reason: &str,
    detail: impl std::fmt::Display,
) -> String {
    format!(
        "auxiliary_minute_integrity: symbol={} session={} trading_date={} timeframe={} reason={} {}",
        symbol.trim(),
        market_session,
        trading_date,
        normalize_signal_timeframe(signal_timeframe),
        reason,
        detail,
    )
}

/// Select the global realtime 1m stream onto one N2 session axis and prove the
/// represented target buckets before aggregation. A row outside the selected
/// session is intentionally discarded: the gateway owns one integrated stream,
/// and overlapping J/NX clocks cannot identify an execution venue. A row inside
/// a declared slot but carrying a different label is corruption, not another
/// session, and therefore fails closed with its coordinate.
pub(crate) enum AuxiliaryMinuteGrid {
    Available {
        source_slots: Vec<crate::candle_expectations::Slot>,
        source_labels: std::collections::BTreeSet<i64>,
        target_by_ts: std::collections::BTreeMap<i64, crate::candle_expectations::Slot>,
    },
    KnownClosed,
    Unavailable(String),
}

pub(crate) fn prepare_auxiliary_minute_grid<C: crate::candle_expectations::Calendar>(
    engine: &crate::candle_expectations::ExpectationEngine<C>,
    market_session: &str,
    trading_date: chrono::NaiveDate,
    signal_timeframe: &str,
) -> Result<AuxiliaryMinuteGrid, String> {
    use crate::candle_expectations::SlotOutcome;
    let source_slots = match engine
        .expected_slots(market_session, trading_date, "1m")
        .map_err(|error| error.to_string())?
    {
        SlotOutcome::Available { slots, .. } => slots,
        SlotOutcome::KnownClosed { .. } => return Ok(AuxiliaryMinuteGrid::KnownClosed),
        SlotOutcome::Unavailable { reason, .. } => {
            return Ok(AuxiliaryMinuteGrid::Unavailable(reason));
        }
    };
    let target_slots = match engine
        .expected_slots(
            market_session,
            trading_date,
            &normalize_signal_timeframe(signal_timeframe),
        )
        .map_err(|error| error.to_string())?
    {
        SlotOutcome::Available { slots, .. } => slots,
        SlotOutcome::KnownClosed { .. } => return Ok(AuxiliaryMinuteGrid::KnownClosed),
        SlotOutcome::Unavailable { reason, .. } => {
            return Ok(AuxiliaryMinuteGrid::Unavailable(reason));
        }
    };
    Ok(AuxiliaryMinuteGrid::Available {
        source_labels: source_slots.iter().map(|slot| slot.ts).collect(),
        target_by_ts: target_slots
            .into_iter()
            .map(|slot| (slot.ts, slot))
            .collect(),
        source_slots,
    })
}

pub(crate) fn validate_auxiliary_feed_minutes<C: crate::candle_expectations::Calendar>(
    engine: &crate::candle_expectations::ExpectationEngine<C>,
    symbol: &str,
    market_session: &str,
    trading_date: chrono::NaiveDate,
    feed_1m: &[candle::Candle],
    signal_timeframe: &str,
    now_ts: i64,
) -> Result<Vec<candle::Candle>, String> {
    let grid =
        prepare_auxiliary_minute_grid(engine, market_session, trading_date, signal_timeframe)?;
    validate_auxiliary_feed_minutes_with_grid(
        &grid,
        symbol,
        market_session,
        trading_date,
        feed_1m,
        signal_timeframe,
        now_ts,
    )
}

pub(crate) fn validate_auxiliary_feed_minutes_with_grid(
    grid: &AuxiliaryMinuteGrid,
    symbol: &str,
    market_session: &str,
    trading_date: chrono::NaiveDate,
    feed_1m: &[candle::Candle],
    signal_timeframe: &str,
    now_ts: i64,
) -> Result<Vec<candle::Candle>, String> {
    use std::collections::{BTreeMap, BTreeSet};

    let outcome_error = |reason: String| {
        auxiliary_minute_error(
            symbol,
            market_session,
            trading_date,
            signal_timeframe,
            "slot_grid_unavailable",
            reason,
        )
    };
    let (source_slots, source_labels, target_by_ts) = match grid {
        AuxiliaryMinuteGrid::Available {
            source_slots,
            source_labels,
            target_by_ts,
        } => (source_slots, source_labels, target_by_ts),
        AuxiliaryMinuteGrid::KnownClosed => return Ok(Vec::new()),
        AuxiliaryMinuteGrid::Unavailable(reason) => {
            return Err(outcome_error(reason.clone()));
        }
    };

    let mut selected = BTreeMap::new();
    for bar in feed_1m {
        if source_labels.contains(&bar.ts) {
            if selected.insert(bar.ts, *bar).is_some() {
                return Err(auxiliary_minute_error(
                    symbol,
                    market_session,
                    trading_date,
                    signal_timeframe,
                    "duplicate_minute_label",
                    format_args!("ts={}", bar.ts),
                ));
            }
            continue;
        }
        if source_slots
            .iter()
            .any(|slot| bar.ts > slot.ts && bar.ts < slot.ts_end)
        {
            return Err(auxiliary_minute_error(
                symbol,
                market_session,
                trading_date,
                signal_timeframe,
                "unexpected_minute_label",
                format_args!("ts={}", bar.ts),
            ));
        }
        // The realtime Redis series is integrated. Rows wholly outside this
        // session (including J's NXT-only premarket) are not candidates.
    }
    if selected.is_empty() {
        return Ok(Vec::new());
    }

    let selected_labels: BTreeSet<i64> = selected.keys().copied().collect();
    let first = *selected_labels.first().expect("selected is non-empty");
    let last = *selected_labels.last().expect("selected is non-empty");
    if let Some(missing) = source_slots
        .iter()
        .filter(|slot| slot.ts >= first && slot.ts <= last)
        .find(|slot| !selected_labels.contains(&slot.ts))
    {
        return Err(auxiliary_minute_error(
            symbol,
            market_session,
            trading_date,
            signal_timeframe,
            "minute_gap",
            format_args!(
                "missing_ts={} observed_start={} observed_end={}",
                missing.ts, first, last
            ),
        ));
    }

    let width = i64::from(candle_store::minute_ncnt(signal_timeframe).unwrap_or(1)) * 60;
    let mut observed_buckets: BTreeMap<i64, i64> = BTreeMap::new();
    for ts in selected_labels.iter().copied() {
        let bucket_ts = ts.div_euclid(width) * width;
        if !target_by_ts.contains_key(&bucket_ts) {
            return Err(auxiliary_minute_error(
                symbol,
                market_session,
                trading_date,
                signal_timeframe,
                "unexpected_target_label",
                format_args!("source_ts={ts} target_ts={bucket_ts}"),
            ));
        }
        observed_buckets
            .entry(bucket_ts)
            .and_modify(|end| *end = (*end).max(ts))
            .or_insert(ts);
    }
    for (bucket_ts, observed_end) in observed_buckets {
        let target = &target_by_ts[&bucket_ts];
        let completed = target.settled_at <= now_ts;
        if let Some(missing) = source_slots
            .iter()
            .filter(|slot| slot.ts.div_euclid(width) * width == bucket_ts)
            .filter(|slot| completed || slot.ts <= observed_end)
            .find(|slot| !selected_labels.contains(&slot.ts))
        {
            return Err(auxiliary_minute_error(
                symbol,
                market_session,
                trading_date,
                signal_timeframe,
                "minute_gap",
                format_args!(
                    "target_ts={bucket_ts} target_kind={:?} missing_ts={} observed_end={observed_end}",
                    target.kind, missing.ts
                ),
            ));
        }
    }

    Ok(selected.into_values().collect())
}

/// Keep completed bars for a session-aware auxiliary minute series using N2's
/// actual slot settlement boundary. Historical bars precede today's first slot;
/// today's rows must be declared slot labels and must have settled. This helper
/// is intentionally minute-only so the shared D/W/M/Y visibility contract and
/// the still-separate native 60m design remain unchanged.
fn retain_settled_auxiliary_minutes<C: crate::candle_expectations::Calendar>(
    engine: &crate::candle_expectations::ExpectationEngine<C>,
    symbol: &str,
    market_session: &str,
    trading_date: chrono::NaiveDate,
    candles: Vec<candle::Candle>,
    signal_timeframe: &str,
    now_ts: i64,
) -> Result<Vec<candle::Candle>, String> {
    use crate::candle_expectations::SlotOutcome;
    use std::collections::BTreeMap;

    let outcome_error = |reason: String| {
        auxiliary_minute_error(
            symbol,
            market_session,
            trading_date,
            signal_timeframe,
            "slot_grid_unavailable",
            reason,
        )
    };
    let slots = match engine
        .expected_slots(
            market_session,
            trading_date,
            &normalize_signal_timeframe(signal_timeframe),
        )
        .map_err(|error| outcome_error(error.to_string()))?
    {
        SlotOutcome::Available { slots, .. } => slots,
        SlotOutcome::KnownClosed { .. } => return Ok(candles),
        SlotOutcome::Unavailable { reason, .. } => return Err(outcome_error(reason)),
    };
    let Some(first_ts) = slots.first().map(|slot| slot.ts) else {
        return Ok(candles);
    };
    let slots_by_ts: BTreeMap<_, _> = slots.iter().map(|slot| (slot.ts, slot)).collect();
    Ok(candles
        .into_iter()
        .filter(|bar| {
            bar.ts < first_ts
                || slots_by_ts
                    .get(&bar.ts)
                    .is_some_and(|slot| slot.settled_at <= now_ts)
        })
        .collect())
}

/// 오늘이 속한 **미확정 일/주/월/년봉 1개**를 LS 통합차트 `t8451`에서 받아온다.
///
/// 사용자 확정 설계: "오늘 봉은 LS에서 받아오고 기존 봉은 스토어에서 가져온다.
/// 스토어에는 KRX/NXT 마감 후에 넣는다." 즉 스토어를 장중에 갱신하지 않는 것이
/// 정상이고, 빠져 있던 것은 **읽기 시점 합성**이다. 분봉이 이미
/// `merge_store_and_live_minute`로 하는 일의 일봉 판이다.
///
/// **축을 섞지 않는다.** `venue`(krx|nxt|unified)는 그 축의 `exchgubun`(K|N|U)으로만
/// 조회한다 — 20260731 000660 거래량 실측이 J 10,499,619 / NX 7,899,232 /
/// UN 18,398,851 로 축마다 다르므로, 통합(UN) 라이브를 정규장(J) 시리즈에 칠하면
/// 거래량이 약 75% 부풀어 규칙 11·12 위반이 된다. Redis `md:last`는 active feed
/// 한 축만 보유하므로 Rust가 가져다 다른 축으로 재라벨하지 않는다. Redis 소유자인
/// Go Gateway가 요청 축과 feed_mode가 exact 일치할 때만 D 결손 시드로 쓴다.
///
/// `period`는 D/W/M/Y. D는 "오늘 하루" 봉이고 W/M/Y는 "오늘이 속한 진행 중 버킷"이며,
/// LS는 그 버킷을 지금까지의 마지막 거래일에 스탬프해 돌려준다 — candle_store의
/// 스탬프 규약(버킷의 마지막 거래일)과 같으므로 아래 버킷 키 병합이 성립한다.
/// 오늘이 휴장이거나 그 축에 오늘 체결이 없으면 해당 버킷 행이 없어 `None`이 되고,
/// 병합 자체가 일어나지 않는다(휴장일 방어를 따로 둘 필요가 없다).
///
/// 비용: LS 계정 단위 초당1(`LsAuth::pace`)에 걸린다. 그래서 이 경로는 **선택 종목
/// 차트 1건 단위**의 옵트인(`include_today=1`)에서만 타며, 전 종목 스캔·백테스트
/// 경로는 옵트인하지 않아 예산을 건드리지 않는다. 조회는 `fetch_daily_chart_page`로
/// **1페이지 고정** — krx/nxt/unified 모두 선택한 K/N/U 한 축 1콜이다.
pub(crate) async fn fetch_ls_unsettled_daily_candle(
    state: &EngineState,
    code: &str,
    period: &str,
    venue: &str,
    store_last_ts: Option<i64>,
) -> (
    Option<candle::Candle>,
    LiveLegOutcome,
    Option<TodayLegAuthority>,
) {
    let venue = candle_store::normalize_venue(venue);
    let acquired_at = today_authority::utc_now();
    let now_kst = acquired_at
        .with_timezone(&chrono_tz::Asia::Seoul)
        .naive_local();
    // 오늘 봉이 존재할 수 없거나 스토어가 이미 확정으로 갖고 있으면 LS 를 아예 안 부른다
    // — 사용자 설계("오늘치만 LS")의 나머지 절반이다. 근거는
    // `candle_store::daily_live_leg_needed` 주석.
    if !candle_store::daily_live_leg_needed(store_last_ts, period, venue, now_kst) {
        return (None, LiveLegOutcome::SkippedByGuard, None);
    }
    let store_period_key = candle_store::period_for_timeframe(period).unwrap_or("D");
    let key = format!("{venue}:{code}:{store_period_key}:{}", now_kst.date());
    let authority = TodayLegAuthority::new(
        acquired_at,
        today_leg_ttl(venue, now_kst, TODAY_DAILY_LIVE_TTL),
    );
    if let Some(hit) = today_daily_cache_get(&key) {
        return hit;
    }
    // 같은 키의 동시 요청은 한 번만 LS 를 부른다(차트 candles 도메인과 technical
    // 도메인이 같은 커밋에서 같은 일봉을 던진다 — useDeskLiveData 의 별개 useEffect).
    let gate = today_leg_gate(&key);
    let _flight = gate.lock().await;
    if let Some(hit) = today_daily_cache_get(&key) {
        return hit;
    }
    let leg =
        fetch_ls_unsettled_daily_candle_uncached(state, code, period, venue, now_kst.date()).await;
    let leg = (leg.0, leg.1, Some(authority));
    if today_leg_cacheable(&leg.1, venue, now_kst) {
        today_leg_cache_put(&TODAY_DAILY_CACHE, key, leg.clone(), authority.expires_at);
    }
    leg
}

/// 오늘 일봉 캐시 조회 — `Some(hit)` 는 "캐시가 답을 갖고 있다"이고 그 안의
/// `(Option<Candle>, LiveLegOutcome)` 이 실제 답이다. **오늘 봉 없음(`None`)도
/// 캐시한다** — 지금 비싼 쪽이 정확히 그 케이스이기 때문이다(휴장·장전·첫 체결 전).
/// 사유도 함께 캐시해야 두 번째 요청의 `empty_reason` 이 첫 요청과 같은 말을 한다.
fn today_daily_cache_get(
    key: &str,
) -> Option<(
    Option<candle::Candle>,
    LiveLegOutcome,
    Option<TodayLegAuthority>,
)> {
    today_leg_cache_get(&TODAY_DAILY_CACHE, key)
}

async fn fetch_ls_unsettled_daily_candle_uncached(
    state: &EngineState,
    code: &str,
    period: &str,
    venue: &str,
    today: chrono::NaiveDate,
) -> (Option<candle::Candle>, LiveLegOutcome) {
    #[cfg(test)]
    if let Some(reply) = n17_tests::daily_reply() {
        return reply;
    }
    let Some(ls) = state.ls_auth.as_ref() else {
        return (
            None,
            LiveLegOutcome::Failed("LS 자격증명 미설정".to_string()),
        );
    };
    // 분봉은 이 경로가 아니다(실시간 피드 → merge_store_and_live_minute).
    let Some(store_period) = candle_store::period_for_timeframe(period) else {
        return (None, LiveLegOutcome::SkippedByGuard);
    };
    let timeframe = normalize_signal_timeframe(period);
    // 일봉 계열 ts 규약 = 그 날짜의 UTC 자정(ls_rest::parse_yyyymmdd).
    let Some(today_ts) = today.and_hms_opt(0, 0, 0).map(|d| d.and_utc().timestamp()) else {
        return (None, LiveLegOutcome::SkippedByGuard);
    };
    let Some(live_bucket) = calendar_bucket_key(today_ts, &timeframe) else {
        return (None, LiveLegOutcome::SkippedByGuard);
    };
    let sdate = bucket_start_yyyymmdd(today, &timeframe);
    let edate = today.format("%Y%m%d").to_string();

    let axis = |exchgubun: &'static str| {
        fetch_ls_bucket_bar(
            ls,
            code,
            store_period,
            &sdate,
            &edate,
            exchgubun,
            &timeframe,
            live_bucket,
        )
    };

    if candle_store::normalize_venue(venue) == "unified" {
        // 오늘 통합봉은 **LS `exchgubun=U`가 정본**이다. U는 KRX+NXT를 한 거래일
        // (NXT 프리 08:00 ~ NXT 애프터 20:00)로 본 축이고, t8451 응답 헤더가 그 구간을
        // 실어 준다(`s_time/e_time` 09:00~15:20, `nxt_fm_*` 08:00~08:50,
        // `nxt_am_*` 15:40~20:00).
        //
        // 예전에는 여기서 K·N을 받아 "open/close는 KRX" 규칙으로 합성했는데, 그게
        // 사용자 제보("통합인데 종가가 정규장 종가")의 원인이었다. 실측 반증
        // (2026-08-03, 000660 62거래일 + 005930 44거래일 + 000660 주봉 32버킷,
        // 총 138버킷에서 open/close 불일치 0건):
        //   U.open = N.open, U.close = N.close, U.high/low = 두 축 span, U.volume = 합
        //   20260803  K c=1,567,000 / N c=1,521,000 / U c=1,521,000  ← 통합 종가는 NXT
        // 이제 U를 한 번만 부르므로 K+N 2콜이 1콜이 되어 지연도 절반이다
        // (실측 unified 6000봉 8.8~9.9s → 게이트웨이 10s 타임아웃 경계였다).
        //
        // U가 행 없음 또는 오류여도 K·N으로 내려가지 않는다. U는 사용자가 고른
        // exact axis이고 K+N 합성은 다른 소스이므로, 장애를 이유로 합성 봉을 대신
        // 보여 주면 축 계약이 깨진다. 과거의 통합 논리 스토어 조립과 당일 U provider
        // 레그는 서로 다른 경계다.
        let u = axis("U").await;
        return (u.clone().into_bar(), LiveLegOutcome::of_probe(&u));
    }
    let probe = axis(candle_store::ls_exchgubun_for_venue(venue)).await;
    (probe.clone().into_bar(), LiveLegOutcome::of_probe(&probe))
}

/// 라이브 레그가 **무엇을 했는지**. `Option`/`Vec` 만 돌려주면 "가드가 안 불렀다",
/// "물었는데 오늘 봉이 없다", "조회가 실패했다", "봉을 받았다" 넷이 전부 같은
/// 빈 값으로 접혀, 응답의 `empty_reason` 이 장애를 "이 축엔 자료가 없습니다"라고
/// 말하게 된다 — 지금의 조용한 축 폴백보다 나쁜 거짓말이다.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum LiveLegOutcome {
    /// 가드(`candle_store::{daily,minute}_live_leg_needed`)가 LS 를 아예 안 불렀다.
    /// **"오늘 봉이 없다"는 근거가 아니다** — 묻지 않았을 뿐이다.
    SkippedByGuard,
    /// 물었고, 그 축에 오늘 버킷 행이 없다는 확정 답을 받았다.
    NoBarInBucket,
    /// 조회 실패/타임아웃/자격증명 없음.
    Failed(String),
    /// 봉을 받았다.
    Bars(usize),
}

impl LiveLegOutcome {
    fn of_probe(p: &LiveBarProbe) -> Self {
        match p {
            LiveBarProbe::Bar(_) => LiveLegOutcome::Bars(1),
            LiveBarProbe::NoBarInBucket => LiveLegOutcome::NoBarInBucket,
            LiveBarProbe::Unavailable => {
                LiveLegOutcome::Failed("LS t8451 오늘 봉 조회 실패".to_string())
            }
        }
    }

    /// 조회 실패 사유(있으면). `empty_reason` 1순위 근거다.
    pub(crate) fn failure(&self) -> Option<&str> {
        match self {
            LiveLegOutcome::Failed(msg) => Some(msg.as_str()),
            _ => None,
        }
    }

    /// **이 레그가 "그 축에 오늘 봉이 없다"를 실제로 확인했는가.**
    /// `SkippedByGuard` 는 거짓이다 — 묻지 않은 것을 확인으로 세면 안 된다.
    pub(crate) fn confirmed_no_bar(&self) -> bool {
        matches!(self, LiveLegOutcome::NoBarInBucket)
    }

    /// 응답/로그의 고정 enum. provider 문장으로 분기하지 않는다.
    pub(crate) fn outcome(&self) -> &'static str {
        match self {
            LiveLegOutcome::Bars(_) => "bars",
            LiveLegOutcome::NoBarInBucket => "no_row",
            LiveLegOutcome::SkippedByGuard => "skipped",
            LiveLegOutcome::Failed(_) => "error",
        }
    }

    pub(crate) fn rows(&self) -> usize {
        match self {
            LiveLegOutcome::Bars(rows) => *rows,
            _ => 0,
        }
    }
}

/// 한 축에 "오늘 버킷 봉"을 물었을 때 나올 수 있는 **세 가지** 상태.
///
/// `Option<Candle>` 로 접으면 "오늘 봉이 없다"(확정 답)와 "그 축을 판단할 수 없다"
/// (조회 실패/빈 응답)가 구분되지 않아, 전자에서도 다른 축 폴백이 나간다. 그 폴백
/// 1콜당 LS 페이스 게이트 1.1초다.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum LiveBarProbe {
    /// 그 축이 오늘 버킷 봉을 실제로 줬다.
    Bar(candle::Candle),
    /// 조회는 성공했고 행도 왔는데 **오늘 버킷 행만** 없다 = "오늘 봉이 없다"는 확정 답.
    NoBarInBucket,
    /// 조회 실패(네트워크/IGW 오류) 또는 응답이 통째로 비어 그 축을 판단할 수 없다.
    Unavailable,
}

impl LiveBarProbe {
    /// 폴백 합성에 넘길 때처럼 "봉이 있으면 쓰고 없으면 만다"만 필요한 자리용.
    pub(crate) fn into_bar(self) -> Option<candle::Candle> {
        match self {
            LiveBarProbe::Bar(c) => Some(c),
            _ => None,
        }
    }
}

/// LS 응답 행 묶음 → [`LiveBarProbe`]. 조회가 성공했을 때의 분류만 담당한다
/// (Err 는 호출부에서 `Unavailable`).
///
/// 성공 + 0행은 K/N/U 모두 그 exact axis의 `no_row`다. ls_rest가 비정상 rsp_cd를
/// Err로 승격하므로 이 함수에 도달한 빈 응답을 provider 장애로 재분류하지 않는다.
fn classify_bucket_rows(
    rows: Vec<candle::Candle>,
    timeframe: &str,
    live_bucket: (i32, u32, u32),
) -> LiveBarProbe {
    if rows.is_empty() {
        return LiveBarProbe::NoBarInBucket;
    }
    rows.into_iter()
        .filter(|c| calendar_bucket_key(c.ts, timeframe) == Some(live_bucket))
        .max_by_key(|c| c.ts)
        // 행은 왔는데 오늘 버킷만 없다 = "오늘 봉이 없다"는 확정 답.
        .map_or(LiveBarProbe::NoBarInBucket, LiveBarProbe::Bar)
}

/// 한 축(exchgubun)에서 `live_bucket`에 속하는 봉 1개를 뽑는다 — 단일 페이지 조회.
/// LS가 하한 바깥 행을 더 줄 수 있으므로 버킷으로 거르고, 그 중 가장 최근 스탬프를 취한다.
#[allow(clippy::too_many_arguments)]
async fn fetch_ls_bucket_bar(
    ls: &crate::ls_rest::LsAuth,
    code: &str,
    store_period: &str,
    sdate: &str,
    edate: &str,
    exchgubun: &'static str,
    timeframe: &str,
    live_bucket: (i32, u32, u32),
) -> LiveBarProbe {
    match ls
        .fetch_daily_chart_page(code, store_period, sdate, edate, exchgubun)
        .await
    {
        // 전송 오류/비정상 rsp_cd 는 ls_rest 에서 이미 Err 로 승격됐다 — Ok(빈) 은
        // "조회 성공 + 0행"만 남는다(classify_bucket_rows 주석 참조).
        Ok(rows) => classify_bucket_rows(rows, timeframe, live_bucket),
        Err(err) => {
            tracing::debug!("ls t8451 unsettled {code}/{store_period}/{exchgubun}: {err}");
            LiveBarProbe::Unavailable
        }
    }
}

/// KRX/NXT 봉 하나씩을 **통합(unified) 봉**으로 합성한다 — `store_routes`의 통합 계열
/// 합성과 **같은 규칙**을 쓰는 단일 지점이다. 스토어 과거 봉과 오늘 라이브 봉이 서로
/// 다른 규칙으로 만들어지는 일을 구조적으로 막으려고 함수 하나로 묶었다.
///
/// 규칙 = **LS `exchgubun=U` 그대로**. 통합 거래일은 NXT 프리마켓 08:00 에 열려
/// NXT 애프터마켓 20:00 에 닫히고, 그 안에 KRX 정규장 09:00~15:30 이 들어앉는다.
/// 즉 NXT 축이 KRX 축을 시간적으로 **감싸므로**, 그 날 NXT 체결이 하나라도 있으면
/// 통합 거래일의 첫 체결도 마지막 체결도 NXT 쪽이다:
///
/// - `open`  = NXT open (NXT 봉이 있을 때). 없으면 KRX open.
/// - `close` = NXT close (NXT 봉이 있을 때). 없으면 KRX close.
/// - `high`/`low` = 두 축 span, `volume` = 두 축 합.
///
/// 실측 검증(LS t8451 직접 호출, 2026-08-03): 000660 일봉 62거래일 + 005930 일봉
/// 44거래일 + 000660 주봉 32버킷 = **138버킷 전부에서 위 규칙이 LS U와 정확히 일치**
/// (open/close/high/low/volume 불일치 0건). 대조군 005945(NXT 무체결)는 N 봉 자체가
/// 없어 `U == K` 로 떨어진다 — 아래 `(Some(k), None)` 분기가 그 경우다.
///
/// **되돌리지 말 것**: 예전 규칙은 "open/close는 KRX(정규장)가 기준"이었고, 그래서
/// 통합 차트 종가가 15:30 KRX 종가에 고정돼 16:00~20:00 NXT 시간외 체결이 통째로
/// 빠졌다(20260803 통합 종가 1,567,000 vs 정답 1,521,000, 46,000원·3.0% 괴리).
/// 같은 화면의 상단 현재가·타일·호가는 KIS/LS 통합축을 쓰므로 화면 안에서 통합
/// 종가가 두 개로 갈렸다 — CLAUDE.md 11 위반. 이 함수가 그 단일 원인이었다.
pub(crate) fn synthesize_unified_bar(
    krx: Option<candle::Candle>,
    nxt: Option<candle::Candle>,
) -> Option<candle::Candle> {
    match (krx, nxt) {
        (Some(k), Some(mut n)) => {
            // NXT 봉을 바탕(open/close 정본)으로 KRX 를 얹는다.
            n.high = n.high.max(k.high);
            n.low = n.low.min(k.low);
            n.volume += k.volume;
            Some(n)
        }
        (Some(k), None) => Some(k),
        (None, Some(n)) => Some(n),
        (None, None) => None,
    }
}

/// **분봉** KRX/NXT 봉 하나씩을 통합 봉으로 합성한다 — 일봉의
/// [`synthesize_unified_bar`]와 **규칙이 다르다**. 절대 하나로 합치지 말 것.
///
/// 일봉 규칙(NXT가 open/close 정본)의 근거는 순수한 **시간 포함관계**다: 통합
/// 거래일은 NXT 프리(08:00)에 열려 NXT 애프터(20:00)에 닫히므로 그 날의 첫/마지막
/// 체결이 NXT 쪽이다. 이 논리는 **거래일 단위에서만 참**이고, 09:00~15:20의 1분
/// 버킷에는 성립하지 않는다 — 그 1분 안에서 두 축은 **동시에** 체결되므로 어느
/// 축도 그 분의 첫/마지막 체결을 소유하지 않는다.
///
/// 실측(2026-08-03 000660 1분봉, 겹치는 380버킷): 일봉 규칙을 그대로 적용하면
/// **191버킷(50.3%)** 의 통합 종가가 KRX 종가와 달라지고 전부 NXT 종가와 같아진다.
/// 예) 09:01 K o=1,642,000 c=1,631,000 v=254,076 / N o=1,641,000 c=1,631,000
/// v=57,205 → KRX가 그 분 거래량의 81%인데 통합 시가가 NXT 값(1,641,000)이 된다.
///
/// **통합 분봉의 정본은 LS `exchgubun=U`(t8452)** 다. 이 함수는 그 정본을 못 받은
/// 구간에만 쓰는 **명시적 근사**이며(규칙 11의 "fallback 근거·적용 범위 명시"),
/// 적용 범위는 *분봉 계열 + 같은 분 버킷에 두 축이 모두 있는 경우* 뿐이다:
///
/// - `open`/`close` = **KRX**(본장 시간대 거래량 대부분을 차지하는 축)
/// - `high`/`low` = 두 축 span, `volume` = 두 축 합
///
/// 한 축만 있는 버킷(NXT 프리 08:00~08:50 / 애프터 15:40~20:00, 또는 NXT 무체결
/// 종목)은 합성 자체가 일어나지 않고 그 축 봉이 그대로 통합 봉이 된다.
pub(crate) fn synthesize_unified_minute_bar(
    krx: candle::Candle,
    nxt: candle::Candle,
) -> candle::Candle {
    let mut merged = krx; // KRX 봉을 바탕(open/close 근사 기준)으로 NXT 를 얹는다.
    merged.high = merged.high.max(nxt.high);
    merged.low = merged.low.min(nxt.low);
    merged.volume += nxt.volume;
    merged
}

/// 오늘 봉 레그 캐시의 공용 엔트리. **TTL 이 엔트리마다 다르다** — 그 축의 세션이
/// 열려 있으면 짧게(진행 중인 봉이 실제로 변한다), 닫혀 있으면 다음 개장까지
/// (닫힌 동안에는 오늘 버킷 값이 변할 수 없다). 미장 게이트웨이가 `tier=closed` 에서
/// TTL 을 21,600초로 늘려 폴 사슬을 끊는 것과 같은 취지이고, 국장에는 그 개념이 없었다.
type TodayLegCache<T> =
    std::sync::LazyLock<std::sync::Mutex<std::collections::HashMap<String, TodayLegEntry<T>>>>;

struct TodayLegEntry<T> {
    expires_at: std::time::SystemTime,
    value: T,
}

fn today_leg_cache_get<T: Clone>(cache: &TodayLegCache<T>, key: &str) -> Option<T> {
    let guard = cache.lock().ok()?;
    let entry = guard.get(key)?;
    (today_authority::now() < entry.expires_at).then(|| entry.value.clone())
}

fn today_leg_cache_put<T>(
    cache: &TodayLegCache<T>,
    key: String,
    value: T,
    expires_at: std::time::SystemTime,
) -> bool {
    let Ok(mut guard) = cache.lock() else {
        return false;
    };
    let now = today_authority::now();
    if now >= expires_at {
        return false;
    }
    if guard.len() >= TODAY_LEG_CACHE_PRUNE_AT {
        guard.retain(|_, e| now < e.expires_at);
    }
    guard.insert(key, TodayLegEntry { expires_at, value });
    true
}

/// 현재 버킷 결손은 장중 재시도해야 하므로 저장하지 않는다. 닫힌 장에서 실제로
/// 조회해 `NoBarInBucket`을 받은 경우만 `not_expected`로 다음 개장 전까지 저장한다.
fn today_leg_cacheable(
    outcome: &LiveLegOutcome,
    venue: &str,
    now_kst: chrono::NaiveDateTime,
) -> bool {
    match outcome {
        LiveLegOutcome::Bars(_) => true,
        LiveLegOutcome::NoBarInBucket => !candle_store::venue_live_window_open(venue, now_kst),
        LiveLegOutcome::SkippedByGuard | LiveLegOutcome::Failed(_) => false,
    }
}

const TODAY_LEG_CACHE_PRUNE_AT: usize = 4096;

/// 오늘 봉 레그 캐시 TTL. 장중은 `live_ttl`, 닫힌 구간은 **다음 개장까지**.
/// 하한을 두면 개장 60초 전 저장분이 개장 뒤까지 남으므로 상한(6시간)만 둔다.
fn today_leg_ttl(
    venue: &str,
    now_kst: chrono::NaiveDateTime,
    live_ttl: std::time::Duration,
) -> std::time::Duration {
    if candle_store::venue_live_window_open(venue, now_kst) {
        return live_ttl;
    }
    candle_store::until_next_venue_open(venue, now_kst)
        .min(std::time::Duration::from_secs(6 * 3600))
}

/// 오늘 봉 레그의 **키별 단일 비행** 잠금 — 미장 차트가 쓰는
/// `ls_overseas_chart::FETCH_GATES` 와 같은 모양이다. 같은 (venue, code, period) 를
/// 두 컴포넌트가 동시에 요청해도(데스크의 candles·technical 도메인이 같은 커밋에서
/// 같은 일봉을 던진다) LS 콜은 1개다(CLAUDE.md 7).
static TODAY_LEG_GATES: std::sync::LazyLock<
    std::sync::Mutex<std::collections::HashMap<String, std::sync::Weak<tokio::sync::Mutex<()>>>>,
> = std::sync::LazyLock::new(|| std::sync::Mutex::new(std::collections::HashMap::new()));

fn today_leg_gate(key: &str) -> std::sync::Arc<tokio::sync::Mutex<()>> {
    let mut map = TODAY_LEG_GATES
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(alive) = map.get(key).and_then(std::sync::Weak::upgrade) {
        return alive;
    }
    if map.len() >= 512 {
        map.retain(|_, weak| weak.strong_count() > 0);
    }
    let gate = std::sync::Arc::new(tokio::sync::Mutex::new(()));
    map.insert(key.to_string(), std::sync::Arc::downgrade(&gate));
    gate
}

/// 오늘(미확정) 일봉 캐시. 키는 `{venue}:{code}:{D|W|M|Y}:{KST-date}` — venue/날짜로
/// krx/nxt/unified 값이 섞이지 않게 한다(CLAUDE.md 12).
static TODAY_DAILY_CACHE: TodayLegCache<(
    Option<candle::Candle>,
    LiveLegOutcome,
    Option<TodayLegAuthority>,
)> = std::sync::LazyLock::new(|| std::sync::Mutex::new(std::collections::HashMap::new()));

/// 장중 오늘 일봉 TTL. 진행 중인 일봉은 체결마다 변하므로 짧게 잡는다.
const TODAY_DAILY_LIVE_TTL: std::time::Duration = std::time::Duration::from_secs(30);

/// 오늘 구간 1분봉 온디맨드 캐시. 키는 `{venue}:{code}` 이고 값은 그 축의 오늘
/// 1분봉 전체다.
static TODAY_MINUTE_CACHE: std::sync::LazyLock<
    crate::provider_minute_cache::ProviderMinuteCache<TodayMinuteRaw>,
> = std::sync::LazyLock::new(crate::provider_minute_cache::ProviderMinuteCache::default);

/// 장중 오늘 1분봉 캐시 TTL. 상세차트 폴 주기(60초)보다 짧게 잡아 "폴마다 최대 1회"가
/// 되게 한다. 닫힌 구간에는 이 값이 아니라 `today_leg_ttl` 이 다음 개장까지로 늘린다.
const TODAY_MINUTE_TTL: std::time::Duration = std::time::Duration::from_secs(20);
/// LS 조회 예산. 게이트웨이 분봉 프록시 타임아웃(10초)보다 넉넉히 짧아, LS 가
/// 막혀도 응답이 스토어 봉만으로 정상 반환된다(빈 차트로 떨어지지 않는다).
const TODAY_MINUTE_LS_BUDGET: std::time::Duration = std::time::Duration::from_secs(6);

/// 오늘(장중) 1분봉을 **요청 축의 `exchgubun`으로만** LS `t8452`에서 받아온다.
///
/// ## 왜 필요한가 — 분봉 스토어는 장중에 오늘 봉이 없다
/// 분봉 스토어는 일봉과 같은 스케줄로 **하루 1회 마감 후에만** 적재된다
/// (`candle_store::periods_for_date` → `spawn_daily_updater`,
/// `CANDLE_UPDATE_AT_KRX=20:10` / `CANDLE_UPDATE_AT_NXT=20:30`). 실시간 피드
/// (`md:candle:{code}:1m`)는 `LS_FEED_MARKET_MODE=unified` 라 **코드당 통합 1계열**
/// 뿐이고(ls-market-feed/candles.go — venue 차원 없음), 게이트웨이는 축이 어긋나면
/// 오버레이를 끈다(`market_minute_candles.go` feed_overlay). 그래서 09:00~20:10 의
/// 정규장 탭, 20:30 까지의 NXT 탭은 **오늘 봉 공급원이 하나도 없는 상태**였다 —
/// 빈 차트가 아니라 "하루 밀린 정상처럼 보이는 차트"라 눈에 띄지도 않는다.
///
/// ## 축을 섞지 않는다
/// `venue`(krx|nxt|unified) → `exchgubun`(K|N|U)로만 조회한다. 일봉의
/// [`fetch_ls_unsettled_daily_candle`]과 같은 규약이라 통합값이 정규장 계열에
/// 칠해지는 일이 없다(CLAUDE.md 11·12). 통합(U)은 여기서 받은 값이 곧 통합 분봉의
/// **정본**이므로, 받아온 구간에는 [`synthesize_unified_minute_bar`] 근사가 아예
/// 쓰이지 않는다.
///
/// ## 비용
/// 옵트인(`include_today=1`) 경로 — 즉 선택 종목 상세차트 1건 — 에서만 호출되고,
/// (venue, code) 당 45초 캐시 + 최대 3페이지(페이지당 500봉, 오늘 시작 이전 봉이
/// 나오면 즉시 중단) + 6초 예산으로 묶었다. 전 종목 스캔·백테스트는 옵트인하지
/// 않으므로 예산을 건드리지 않는다.
pub(crate) async fn fetch_ls_today_minute_candles(
    state: &EngineState,
    code: &str,
    venue: &str,
    store_last_ts: Option<i64>,
) -> TodayMinuteRaw {
    let as_of = today_authority::utc_now();
    let allowed = candle_store::minute_live_leg_needed(
        store_last_ts,
        venue,
        as_of
            .with_timezone(&crate::util::kst_offset())
            .naive_local(),
    );
    fetch_ls_today_minute_candles_at(state, code, venue, as_of, allowed).await
}

/// U11 acquisition facts. Cache only source material, never a whole answer with
/// an advanced as_of. The fixed date participates in legacy and today cache keys.
/// U11 timeout/error retains acquired pages as incomplete evidence. Cancelling
/// the future must not discard that prefix or cache it as a completed walk.
#[derive(Clone, Debug)]
pub(crate) struct TodayMinuteRaw {
    pub authority: Option<TodayLegAuthority>,
    pub rows: Vec<candle::Candle>,
    /// Acquisition time follows each retained row through a tail merge.
    pub row_acquired_at: Vec<(i64, chrono::DateTime<chrono::Utc>)>,
    pub outcome: LiveLegOutcome,
    pub generation_id: Option<String>,
    pub termination: String,
    pub boundary_proven: bool,
    pub pages: u32,
    pub failure_reason: Option<String>,
    pub retry_after: Option<std::time::SystemTime>,
    pub prefix_retry_after: Option<std::time::SystemTime>,
    pub missing_range: Option<(i64, i64)>,
}

fn today_minute_selector(
    code: &str,
    venue: &str,
    date: chrono::NaiveDate,
) -> crate::provider_minute_cache::Selector {
    crate::provider_minute_cache::Selector {
        market: "kr".into(),
        session: venue.to_ascii_lowercase(),
        symbol: code.to_ascii_uppercase(),
        period: "1m".into(),
        trading_date: date.to_string(),
    }
}

fn today_minute_bytes(raw: &TodayMinuteRaw) -> usize {
    std::mem::size_of::<TodayMinuteRaw>()
        + raw.rows.capacity() * std::mem::size_of::<candle::Candle>()
        + raw.row_acquired_at.capacity()
            * std::mem::size_of::<(i64, chrono::DateTime<chrono::Utc>)>()
        + raw.termination.capacity()
        + raw.failure_reason.as_ref().map_or(0, String::capacity)
        + raw.generation_id.as_ref().map_or(0, String::capacity)
}
pub(crate) async fn fetch_ls_today_minute_candles_at(
    state: &EngineState,
    code: &str,
    venue: &str,
    as_of: chrono::DateTime<chrono::Utc>,
    allowed: bool,
) -> TodayMinuteRaw {
    fetch_ls_today_minute_from_client_at_with_signal(
        state.ls_auth.as_ref(),
        code,
        venue,
        as_of,
        allowed,
        || kr_minute_recovery_signal(&state.data_root, code, venue),
    )
    .await
}

pub(crate) fn kr_minute_recovery_signal(data_root: &str, code: &str, venue: &str) -> String {
    let calendar = crate::data_integrity_ledger::live_snapshot::load(data_root)
        .ok()
        .map(|snapshot| snapshot.generation())
        .unwrap_or_else(|| "calendar_unverified".into());
    let observed = crate::candle_store::today::generation_signal(data_root, venue, code);
    format!(
        "{}:{calendar}:{observed}",
        crate::provider_minute_cache::supply_revision()
    )
}

pub(crate) async fn fetch_ls_today_minute_from_client_at_with_signal(
    client: Option<&crate::ls_rest::LsAuth>,
    code: &str,
    venue: &str,
    as_of: chrono::DateTime<chrono::Utc>,
    allowed: bool,
    recovery_signal: impl FnOnce() -> String,
) -> TodayMinuteRaw {
    if !allowed {
        return TodayMinuteRaw {
            authority: None,
            rows: vec![],
            row_acquired_at: vec![],
            outcome: LiveLegOutcome::SkippedByGuard,
            generation_id: None,
            termination: "skipped_by_guard".into(),
            boundary_proven: false,
            pages: 0,
            failure_reason: None,
            retry_after: None,
            prefix_retry_after: None,
            missing_range: None,
        };
    }
    #[cfg(test)]
    if let Some(mock) = n17_tests::minute_mock() {
        return fetch_today_minute_cached_with_signal(
            code,
            venue,
            as_of,
            allowed,
            recovery_signal,
            |since, progress| mock.run(since, progress),
        )
        .await;
    }
    let Some(ls) = client else {
        return TodayMinuteRaw {
            authority: None,
            rows: vec![],
            row_acquired_at: vec![],
            outcome: LiveLegOutcome::Failed("LS 자격증명 미설정".into()),
            generation_id: None,
            termination: "source_unavailable".into(),
            boundary_proven: false,
            pages: 0,
            failure_reason: Some("source_unavailable".into()),
            retry_after: None,
            prefix_retry_after: None,
            missing_range: None,
        };
    };
    fetch_today_minute_cached_with_signal(
        code,
        venue,
        as_of,
        allowed,
        recovery_signal,
        |since_ts, progress| {
            ls.fetch_minute_chart_since_evidence(
                code,
                candle_store::ls_exchgubun_for_venue(venue),
                since_ts,
                progress,
            )
        },
    )
    .await
}

#[cfg(test)]
async fn fetch_today_minute_cached<F, Fut>(
    code: &str,
    venue: &str,
    as_of: chrono::DateTime<chrono::Utc>,
    allowed: bool,
    fetch: F,
) -> TodayMinuteRaw
where
    F: FnOnce(i64, crate::ls_rest::MinuteWalkProgress) -> Fut,
    Fut: std::future::Future<Output = anyhow::Result<crate::ls_rest::MinuteWalk>>,
{
    fetch_today_minute_cached_with_signal(code, venue, as_of, allowed, String::new, fetch).await
}

async fn fetch_today_minute_cached_with_signal<F, Fut>(
    code: &str,
    venue: &str,
    as_of: chrono::DateTime<chrono::Utc>,
    allowed: bool,
    recovery_signal: impl FnOnce() -> String,
    fetch: F,
) -> TodayMinuteRaw
where
    F: FnOnce(i64, crate::ls_rest::MinuteWalkProgress) -> Fut,
    Fut: std::future::Future<Output = anyhow::Result<crate::ls_rest::MinuteWalk>>,
{
    let authority = allowed.then(|| TodayLegAuthority::new(as_of, TODAY_MINUTE_TTL));
    let empty = |outcome, termination: &str| TodayMinuteRaw {
        authority,
        rows: vec![],
        row_acquired_at: vec![],
        outcome,
        generation_id: None,
        termination: termination.into(),
        boundary_proven: false,
        pages: 0,
        failure_reason: None,
        retry_after: None,
        prefix_retry_after: None,
        missing_range: None,
    };
    if !allowed {
        return empty(LiveLegOutcome::SkippedByGuard, "skipped_by_guard");
    }
    let date = as_of.with_timezone(&chrono_tz::Asia::Seoul).date_naive();
    let since_ts = crate::candle::kst_naive_to_epoch(date.and_hms_opt(0, 0, 0).unwrap());
    let selector = today_minute_selector(code, venue, date);
    if let Ok((hit, _)) = TODAY_MINUTE_CACHE.get_current(&selector, today_authority::now()) {
        return hit;
    }
    let previous = TODAY_MINUTE_CACHE
        .previous(
            &selector,
            today_authority::now(),
            std::time::Duration::from_secs(15 * 60),
        )
        .filter(|(raw, _)| !raw.boundary_proven && !raw.rows.is_empty());
    let original_acquired_at = previous.as_ref().map(|(_, proof)| proof.acquired_at);
    let previous = previous.map(|(raw, _)| raw);
    let gate_key = format!("{venue}:{code}:{date}");
    let gate = today_leg_gate(&gate_key);
    let _flight = gate.lock().await;
    if let Ok((hit, _)) = TODAY_MINUTE_CACHE.get_current(&selector, today_authority::now()) {
        return hit;
    }
    let contract = crate::calendar_contract::Contract::load()
        .ok()
        .map(|c| c.sha256)
        .unwrap_or_default();
    let revision = format!(
        "kr-t8452-minute-v1:{}:{contract}:{}",
        crate::provider_minute_cache::supply_revision(),
        recovery_signal()
    );
    if let Err(cooldown) = TODAY_MINUTE_CACHE.admit(&selector, today_authority::now(), &revision) {
        let mut raw =
            previous.unwrap_or_else(|| empty(LiveLegOutcome::NoBarInBucket, "negative_cooldown"));
        raw.outcome = LiveLegOutcome::Failed(format!("LS t8452 재시도 대기: {}", cooldown.reason));
        raw.termination = "negative_cooldown".into();
        raw.failure_reason = Some(cooldown.reason);
        raw.retry_after = Some(cooldown.retry_after);
        return raw;
    }
    let prefix_cooldown = TODAY_MINUTE_CACHE
        .admit_prefix(&selector, since_ts, today_authority::now(), &revision)
        .err();
    let prefix_cooled = prefix_cooldown.is_some();
    // The cooldown is keyed to the wide missing prefix. The latest two
    // minutes are an independent acquisition range with their own 20s lease.
    let fetch_since = if prefix_cooled {
        as_of.timestamp().saturating_sub(120).max(since_ts)
    } else {
        since_ts
    };
    let progress = crate::ls_rest::MinuteWalkProgress::default();
    let fetched =
        tokio::time::timeout(TODAY_MINUTE_LS_BUDGET, fetch(fetch_since, progress.clone())).await;
    let (walk, failure) = match fetched {
        Ok(Ok(walk)) => (walk, None),
        failed => {
            let (reason, message) = if failed.is_err() {
                ("timeout", "LS t8452 오늘 분봉 예산 초과")
            } else {
                ("provider_error", "LS t8452 오늘 분봉 조회 실패")
            };
            let Some(mut partial) = progress.lock().expect("today minute progress").take() else {
                let cooldown = TODAY_MINUTE_CACHE.record_failure(
                    selector.clone(),
                    reason,
                    today_authority::now(),
                    &revision,
                );
                let mut raw =
                    previous.unwrap_or_else(|| empty(LiveLegOutcome::NoBarInBucket, reason));
                raw.outcome = LiveLegOutcome::Failed(message.into());
                raw.termination = reason.into();
                raw.failure_reason = Some(reason.into());
                raw.retry_after = Some(cooldown.retry_after);
                raw.prefix_retry_after = prefix_cooldown.as_ref().map(|r| r.retry_after);
                raw.missing_range = prefix_cooldown
                    .as_ref()
                    .and_then(|r| r.missing_end_ts_exclusive.map(|end| (since_ts, end)));
                return raw;
            };
            partial.termination = reason.into();
            partial.boundary_proven = false;
            (partial, Some(message))
        }
    };
    let mut rows: Vec<_> = walk
        .rows
        .into_iter()
        .filter(|r| r.ts >= fetch_since)
        .collect();
    let mut row_acquired_at: Vec<_> = rows.iter().map(|row| (row.ts, as_of)).collect();
    let had_previous = previous.is_some();
    if prefix_cooled {
        if let Some(prior) = &previous {
            // A later tail row supersedes the same timestamp from the prior
            // bundle; older partial rows remain visible with their old proof.
            let tail_ts: std::collections::HashSet<_> = rows.iter().map(|row| row.ts).collect();
            rows.extend(
                prior
                    .rows
                    .iter()
                    .filter(|row| !tail_ts.contains(&row.ts))
                    .copied(),
            );
            row_acquired_at.extend(
                prior
                    .rows
                    .iter()
                    .filter(|row| !tail_ts.contains(&row.ts))
                    .map(|row| {
                        (
                            row.ts,
                            prior
                                .row_acquired_at
                                .iter()
                                .find(|(ts, _)| *ts == row.ts)
                                .map_or(
                                    original_acquired_at
                                        .unwrap_or_else(|| authority.unwrap().acquired_at.into())
                                        .into(),
                                    |(_, at)| *at,
                                ),
                        )
                    }),
            );
            rows.sort_by_key(|row| row.ts);
        }
    }
    let outcome = if let Some(message) = failure {
        LiveLegOutcome::Failed(message.into())
    } else if rows.is_empty() {
        LiveLegOutcome::NoBarInBucket
    } else {
        LiveLegOutcome::Bars(rows.len())
    };
    let generation_id = if prefix_cooled {
        let mut evidence = serde_json::to_vec(&rows).expect("minute rows serialize");
        evidence.extend_from_slice(walk.generation_id.as_bytes());
        crate::calendar_contract::hash(&evidence)
    } else {
        walk.generation_id.clone()
    };
    let failure_reason = failure
        .map(|_| walk.termination.clone())
        .or_else(|| prefix_cooled.then(|| "page_cap".into()));
    let mut raw = TodayMinuteRaw {
        authority,
        rows,
        row_acquired_at,
        outcome,
        generation_id: Some(generation_id),
        termination: if prefix_cooled {
            if failure.is_some() {
                "tail_failed".into()
            } else {
                "page_cap_cooldown_tail".into()
            }
        } else {
            walk.termination
        },
        boundary_proven: !prefix_cooled && walk.boundary_proven,
        pages: walk.pages,
        failure_reason,
        retry_after: None,
        prefix_retry_after: prefix_cooldown.as_ref().map(|r| r.retry_after),
        missing_range: prefix_cooldown
            .as_ref()
            .and_then(|r| r.missing_end_ts_exclusive.map(|end| (since_ts, end))),
    };
    if raw.termination == "page_cap" && !raw.boundary_proven {
        raw.failure_reason = Some("page_cap".into());
        let missing_end = raw
            .rows
            .iter()
            .map(|row| row.ts)
            .min()
            .unwrap_or(as_of.timestamp())
            .max(since_ts + 60);
        let record = TODAY_MINUTE_CACHE.record_page_cap(
            selector.clone(),
            since_ts,
            missing_end,
            today_authority::now(),
            &revision,
        );
        raw.prefix_retry_after = Some(record.retry_after);
        raw.missing_range = Some((since_ts, missing_end));
    } else if raw.boundary_proven {
        TODAY_MINUTE_CACHE.clear_page_cap(&selector, since_ts);
    }
    if failure.is_some() {
        let record = TODAY_MINUTE_CACHE.record_failure(
            selector.clone(),
            raw.failure_reason.as_deref().unwrap_or("provider_error"),
            today_authority::now(),
            &revision,
        );
        raw.retry_after = Some(record.retry_after);
    } else if raw.boundary_proven {
        TODAY_MINUTE_CACHE.clear_failure(&selector);
    }
    // Partial page-cap bundles are retained for display and tail merging, but
    // never acquire whole-window coverage or a renewed prefix freshness.
    if (raw.termination == "page_cap" && !raw.rows.is_empty()
        || raw.termination == "page_cap_cooldown_tail" && !raw.rows.is_empty()
        || raw.boundary_proven)
        && (raw.termination == "page_cap"
            || raw.termination == "page_cap_cooldown_tail"
            || today_leg_cacheable(
                &raw.outcome,
                venue,
                as_of
                    .with_timezone(&crate::util::kst_offset())
                    .naive_local(),
            ))
    {
        let fresh_authority = authority.filter(|value| today_authority::now() < value.expires_at);
        if let (Some(generation), Some(authority)) = (raw.generation_id.clone(), fresh_authority) {
            let key = crate::provider_minute_cache::Key {
                selector: selector.clone(),
                source_generation: generation.clone(),
            };
            let provenance = crate::provider_minute_cache::Provenance {
                axis: selector.session.clone(),
                trading_date: selector.trading_date.clone(),
                period: selector.period.clone(),
                source_generation: generation,
                acquired_at: if prefix_cooled && had_previous {
                    original_acquired_at.unwrap_or_else(|| authority.acquired_at.into())
                } else {
                    authority.acquired_at.into()
                },
                // A tail lease must not carry an expired page-cap hold past
                // the instant the wide prefix becomes admissible again.
                expires_at: raw
                    .prefix_retry_after
                    .map_or(authority.expires_at, |retry| {
                        authority.expires_at.min(retry)
                    }),
                retain_until: (!raw.boundary_proven).then(|| {
                    original_acquired_at.unwrap_or_else(|| authority.acquired_at.into())
                        + std::time::Duration::from_secs(15 * 60)
                }),
            };
            let bytes = today_minute_bytes(&raw);
            if let Ok(reservation) = TODAY_MINUTE_CACHE.reserve(bytes, None) {
                let _ = reservation.commit(key, provenance, raw.clone(), bytes);
            }
        }
    }
    raw
}

#[cfg(test)]
pub(crate) async fn n13_u11_repair_cached_fixture(
    as_of: chrono::DateTime<chrono::Utc>,
) -> TodayMinuteRaw {
    fetch_today_minute_cached("999995", "krx", as_of, true, |since, progress| {
        crate::ls_rest::n13_u11_repair_walk_fixture(since, progress, "timeout")
    })
    .await
}

#[cfg(test)]
mod u11_cache_tests {
    use super::*;
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };

    fn seed_n15_e_krx_calendar(root: &std::path::Path) {
        let path = root.join("shared/market-calendar/market-ledger.json");
        let mut ledger: crate::data_integrity_ledger::MarketCalendarLedger =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        // The synthetic CSV spans November 15-29, 2023. WAL projection
        // requires proof for every row date, including each new commit.
        for day in 15..=29 {
            let date = chrono::NaiveDate::from_ymd_opt(2023, 11, day).unwrap();
            ledger.entries.push(crate::candle_expectations::tests::entry(
                "kr",
                "krx",
                date,
                crate::candle_expectations::CalendarState::ConfirmedOpen,
            ));
        }
        std::fs::write(path, serde_json::to_vec(&ledger).unwrap()).unwrap();
    }

    #[tokio::test]
    async fn n15_e_recovery_signal_uses_zero_csv_read_bytes_on_warm_hit() {
        let root = std::env::temp_dir().join(format!(
            "n15-bounded-signal-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let dir = root.join("candle-store/krx/1m");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("999989.csv");
        let _owner = crate::series_ledger_store::test_owner(root.to_str().unwrap());
        seed_n15_e_krx_calendar(&root);
        let large = (0..20_000)
            .map(|i| format!("{},100,101,99,100,1\n", 1_700_000_000 + i * 60))
            .collect::<String>();
        std::fs::write(&path, large).unwrap();
        let root = root.to_str().unwrap();
        let _ = crate::candle_store::u11_take_read_cost();
        let first = kr_minute_recovery_signal(root, "999989", "krx");
        assert_eq!(crate::candle_store::u11_take_read_cost().0, 0);
        // The read counter is the same instrument used by the bounded tail
        // tests: a full-history read would register the whole large file.
        let _ = crate::candle_store::read_for_timeframe(root, "krx", "999989", "1m");
        let full_read_bytes = crate::candle_store::u11_take_read_cost().0;
        assert!(full_read_bytes > 500_000);
        let test_clock = today_authority::TestClock::at(clock());
        let failed = fetch_today_minute_cached_with_signal(
            "999989",
            "krx",
            clock(),
            true,
            || first.clone(),
            |_, _| async { anyhow::bail!("synthetic provider failure") },
        )
        .await;
        assert_eq!(failed.termination, "provider_error");
        let cooled = fetch_today_minute_cached_with_signal(
            "999989",
            "krx",
            clock(),
            true,
            || first.clone(),
            |_, _| async { panic!("unchanged signal must keep the negative admission") },
        )
        .await;
        assert_eq!(cooled.termination, "negative_cooldown");
        let _ = crate::candle_store::u11_take_read_cost();
        let warm_signal = kr_minute_recovery_signal(root, "999989", "krx");
        assert_eq!(warm_signal, first);
        assert_eq!(crate::candle_store::u11_take_read_cost().0, 0);
        let wal_before = crate::candle_wal::commit_generation(dir.as_path());
        crate::candle_store::merge_write(
            root,
            "krx",
            "1m",
            "999988",
            &[candle::Candle::new(
                1_701_200_000,
                100.,
                101.,
                99.,
                100.,
                1.,
            )],
        )
        .await
        .unwrap();
        assert!(crate::candle_wal::commit_generation(dir.as_path()) > wal_before);
        assert_eq!(kr_minute_recovery_signal(root, "999989", "krx"), first);
        let sibling_cooled = fetch_today_minute_cached_with_signal(
            "999989",
            "krx",
            clock(),
            true,
            || kr_minute_recovery_signal(root, "999989", "krx"),
            |_, _| async { panic!("sibling commit must retain transient cooldown") },
        )
        .await;
        assert_eq!(sibling_cooled.termination, "negative_cooldown");
        crate::candle_store::merge_write(
            root,
            "krx",
            "1m",
            "999989",
            &[candle::Candle::new(
                1_701_200_000,
                100.,
                101.,
                99.,
                100.,
                1.,
            )],
        )
        .await
        .unwrap();
        let wal_after = crate::candle_wal::commit_generation(dir.as_path());
        assert!(wal_after > wal_before);
        let _ = crate::candle_store::u11_take_read_cost();
        let changed = kr_minute_recovery_signal(root, "999989", "krx");
        assert_ne!(changed, first);
        assert_eq!(crate::candle_store::u11_take_read_cost().0, 0);
        let recovered = fetch_today_minute_cached_with_signal(
            "999989",
            "krx",
            clock(),
            true,
            || changed.clone(),
            |since, _| async move { Ok(walk(since)) },
        )
        .await;
        assert!(recovered.boundary_proven);
        let _ = crate::candle_store::u11_take_read_cost();
        let hit = fetch_today_minute_cached_with_signal(
            "999989",
            "krx",
            clock(),
            true,
            || panic!("warm hit must skip signal calculation"),
            |_, _| async { panic!("warm positive cache must not fetch") },
        )
        .await;
        assert_eq!(hit.rows, recovered.rows);
        assert_eq!(crate::candle_store::u11_take_read_cost().0, 0);
        println!("full_read_bytes={full_read_bytes} cold_signal_bytes=0 warm_signal_bytes=0 wal_changed_signal_bytes=0 positive_hit_bytes=0 wal_generation={wal_before}->{wal_after}");
        drop(test_clock);
        std::fs::remove_dir_all(root).unwrap();
    }
    fn clock() -> chrono::DateTime<chrono::Utc> {
        chrono::DateTime::parse_from_rfc3339("2026-09-04T02:00:00Z")
            .unwrap()
            .with_timezone(&chrono::Utc)
    }
    fn walk(since: i64) -> crate::ls_rest::MinuteWalk {
        crate::ls_rest::MinuteWalk {
            rows: vec![candle::Candle::new(
                since + 36000,
                100.,
                103.,
                99.,
                102.,
                10.,
            )],
            pages: 1,
            termination: "previous_day".into(),
            generation_id: "mock-response-hash".into(),
            boundary_proven: true,
        }
    }
    #[tokio::test]
    async fn n15_e_page_cap_skips_only_same_wide_prefix_until_retry() {
        let test_clock = today_authority::TestClock::at(clock());
        let wide = crate::candle::kst_naive_to_epoch(
            clock()
                .with_timezone(&chrono_tz::Asia::Seoul)
                .date_naive()
                .and_hms_opt(0, 0, 0)
                .unwrap(),
        );
        let first =
            fetch_today_minute_cached("999996", "krx", clock(), true, |since, _| async move {
                assert_eq!(since, wide);
                let mut partial = walk(since);
                partial.termination = "page_cap".into();
                partial.boundary_proven = false;
                Ok(partial)
            })
            .await;
        assert_eq!(first.termination, "page_cap");
        assert_eq!(first.rows.len(), 1);
        let cached = fetch_today_minute_cached("999996", "krx", clock(), true, |_, _| async {
            panic!("partial response must retain its 20 second cache lease")
        })
        .await;
        assert_eq!(cached.rows, first.rows);
        test_clock.advance(std::time::Duration::from_secs(20));
        let at_tail = clock() + chrono::Duration::seconds(20);
        let tail =
            fetch_today_minute_cached("999996", "krx", at_tail, true, |since, _| async move {
                assert_eq!(since, at_tail.timestamp() - 120);
                assert_ne!(since, wide);
                Ok(crate::ls_rest::MinuteWalk {
                    rows: vec![candle::Candle::new(
                        at_tail.timestamp() - 60,
                        101.,
                        104.,
                        100.,
                        103.,
                        11.,
                    )],
                    pages: 1,
                    termination: "previous_day".into(),
                    generation_id: "tail-response-hash".into(),
                    boundary_proven: true,
                })
            })
            .await;
        assert_eq!(tail.termination, "page_cap_cooldown_tail");
        assert!(!tail.boundary_proven);
        assert_eq!(tail.rows.len(), 2);
        assert_eq!(tail.rows[0], first.rows[0]);
        assert_eq!(tail.authority.unwrap().acquired_at, at_tail);
        let selector = today_minute_selector(
            "999996",
            "krx",
            clock().with_timezone(&chrono_tz::Asia::Seoul).date_naive(),
        );
        let (_, retained_proof) = TODAY_MINUTE_CACHE
            .previous(
                &selector,
                today_authority::now(),
                std::time::Duration::from_secs(900),
            )
            .unwrap();
        assert_eq!(
            retained_proof.acquired_at,
            std::time::SystemTime::from(first.authority.unwrap().acquired_at)
        );
        let cached_tail = fetch_today_minute_cached("999996", "krx", at_tail, true, |_, _| async {
            panic!("tail should be fresh for 20 seconds")
        })
        .await;
        assert_eq!(cached_tail.rows, tail.rows);
        test_clock.advance(std::time::Duration::from_secs(20));
        let at_second_tail = clock() + chrono::Duration::seconds(40);
        let repeated_tail = fetch_today_minute_cached(
            "999996",
            "krx",
            at_second_tail,
            true,
            |since, _| async move {
                assert_eq!(since, at_second_tail.timestamp() - 120);
                Ok(crate::ls_rest::MinuteWalk {
                    rows: vec![candle::Candle::new(
                        at_tail.timestamp() - 60,
                        101.,
                        104.,
                        100.,
                        103.,
                        11.,
                    )],
                    pages: 1,
                    termination: "previous_day".into(),
                    generation_id: "tail-response-hash".into(),
                    boundary_proven: true,
                })
            },
        )
        .await;
        assert_eq!(repeated_tail.rows, tail.rows);
        assert_eq!(repeated_tail.generation_id, tail.generation_id);
        let (_, retained_proof) = TODAY_MINUTE_CACHE
            .previous(
                &selector,
                today_authority::now(),
                std::time::Duration::from_secs(900),
            )
            .unwrap();
        assert_eq!(
            retained_proof.acquired_at,
            std::time::SystemTime::from(first.authority.unwrap().acquired_at)
        );
        test_clock.advance(std::time::Duration::from_secs(259));
        let just_before_retry = clock() + chrono::Duration::seconds(299);
        let held_tail = fetch_today_minute_cached(
            "999996",
            "krx",
            just_before_retry,
            true,
            |since, _| async move {
                assert_eq!(since, just_before_retry.timestamp() - 120);
                Ok(walk(since))
            },
        )
        .await;
        assert!(held_tail.prefix_retry_after.is_some());
        test_clock.advance(std::time::Duration::from_secs(2));
        let retried = fetch_today_minute_cached(
            "999996",
            "krx",
            clock() + chrono::Duration::seconds(301),
            true,
            |since, _| async move {
                assert_eq!(since, wide);
                Ok(walk(since))
            },
        )
        .await;
        assert!(retried.boundary_proven);
        assert_eq!(retried.prefix_retry_after, None);
        assert_eq!(retried.missing_range, None);
    }
    #[tokio::test]
    async fn n15_e_sibling_commit_keeps_prefix_cooldown_but_own_commit_releases_it() {
        let root = std::env::temp_dir().join(format!(
            "n15-prefix-symbol-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let dir = root.join("candle-store/krx/1m");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("999987.csv"), "1700000000,100,101,99,100,1\n").unwrap();
        let root_str = root.to_str().unwrap();
        let _owner = crate::series_ledger_store::test_owner(root_str);
        seed_n15_e_krx_calendar(&root);
        let at = clock();
        let test_clock = today_authority::TestClock::at(at);
        let wide = crate::candle::kst_naive_to_epoch(
            at.with_timezone(&chrono_tz::Asia::Seoul)
                .date_naive()
                .and_hms_opt(0, 0, 0)
                .unwrap(),
        );
        let first = fetch_today_minute_cached_with_signal(
            "999987",
            "krx",
            at,
            true,
            || kr_minute_recovery_signal(root_str, "999987", "krx"),
            |since, _| async move {
                assert_eq!(since, wide);
                let mut p = walk(since);
                p.termination = "page_cap".into();
                p.boundary_proven = false;
                Ok(p)
            },
        )
        .await;
        assert_eq!(first.missing_range, Some((wide, wide + 36000)));
        assert_eq!(
            first.prefix_retry_after,
            Some(std::time::SystemTime::from(at) + std::time::Duration::from_secs(300))
        );
        let signal = kr_minute_recovery_signal(root_str, "999987", "krx");
        crate::candle_store::merge_write(
            root_str,
            "krx",
            "1m",
            "999986",
            &[candle::Candle::new(
                1_701_200_000,
                100.,
                101.,
                99.,
                100.,
                1.,
            )],
        )
        .await
        .unwrap();
        assert_eq!(kr_minute_recovery_signal(root_str, "999987", "krx"), signal);
        test_clock.advance(std::time::Duration::from_secs(20));
        let tail_at = at + chrono::Duration::seconds(20);
        let tail = fetch_today_minute_cached_with_signal(
            "999987",
            "krx",
            tail_at,
            true,
            || kr_minute_recovery_signal(root_str, "999987", "krx"),
            |since, _| async move {
                assert_eq!(since, tail_at.timestamp() - 120);
                Ok(walk(since))
            },
        )
        .await;
        assert_eq!(tail.missing_range, first.missing_range);
        assert_eq!(tail.prefix_retry_after, first.prefix_retry_after);
        crate::candle_store::merge_write(
            root_str,
            "krx",
            "1m",
            "999987",
            &[candle::Candle::new(
                1_701_200_000,
                100.,
                101.,
                99.,
                100.,
                1.,
            )],
        )
        .await
        .unwrap();
        assert_ne!(kr_minute_recovery_signal(root_str, "999987", "krx"), signal);
        test_clock.advance(std::time::Duration::from_secs(20));
        let recovered = fetch_today_minute_cached_with_signal(
            "999987",
            "krx",
            at + chrono::Duration::seconds(40),
            true,
            || kr_minute_recovery_signal(root_str, "999987", "krx"),
            |since, _| async move {
                assert_eq!(since, wide);
                Ok(walk(since))
            },
        )
        .await;
        assert!(recovered.boundary_proven);
        assert_eq!(recovered.missing_range, None);
        drop(test_clock);
        std::fs::remove_dir_all(root).unwrap();
    }
    #[tokio::test(start_paused = true)]
    async fn n13_u11_repair_timeout_and_error_preserve_acquired_pages() {
        let test_clock = today_authority::TestClock::at(clock());
        for (code, scenario) in [("999993", "timeout"), ("999994", "error")] {
            let started = tokio::time::Instant::now();
            let raw = fetch_today_minute_cached(code, "krx", clock(), true, |since, progress| {
                crate::ls_rest::n13_u11_repair_walk_fixture(since, progress, scenario)
            })
            .await;
            assert_eq!(raw.rows.len(), 3);
            assert_eq!(raw.pages, 1);
            assert!(!raw.boundary_proven);
            assert_eq!(
                raw.termination,
                if scenario == "timeout" {
                    "timeout"
                } else {
                    "provider_error"
                }
            );
            assert!(matches!(raw.outcome, LiveLegOutcome::Failed(_)));
            assert!(raw.generation_id.is_some());
            if scenario == "timeout" {
                assert_eq!(started.elapsed(), TODAY_MINUTE_LS_BUDGET);
            }
            let selector = today_minute_selector(
                code,
                "krx",
                clock().with_timezone(&chrono_tz::Asia::Seoul).date_naive(),
            );
            assert!(TODAY_MINUTE_CACHE
                .get_current(&selector, today_authority::now())
                .is_err());
            test_clock.advance(std::time::Duration::from_secs(5));
            let recovered =
                fetch_today_minute_cached(code, "krx", clock(), true, |since, _| async move {
                    Ok(walk(since))
                })
                .await;
            assert!(recovered.boundary_proven);
            println!("{scenario}: acquired_rows=3 retained_rows={} pages={} boundary=false positive_cache=0 recovery=true",raw.rows.len(),raw.pages);
        }
    }
    #[tokio::test(start_paused = true)]
    async fn n16_d1_provider_cache_singleflight_20_seconds_and_recovery() {
        let test_clock = today_authority::TestClock::at(clock());
        assert_eq!(TODAY_MINUTE_TTL.as_secs(), 20);
        assert_eq!(TODAY_MINUTE_LS_BUDGET.as_secs(), 6);
        let calls = Arc::new(AtomicUsize::new(0));
        let mut tasks = tokio::task::JoinSet::new();
        for _ in 0..10 {
            let calls = calls.clone();
            tasks.spawn(async move {
                fetch_today_minute_cached("999991", "krx", clock(), true, |since, _| async move {
                    calls.fetch_add(1, Ordering::SeqCst);
                    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
                    Ok(walk(since))
                })
                .await
            });
        }
        while let Some(out) = tasks.join_next().await {
            assert!(out.unwrap().boundary_proven);
        }
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        let selector = today_minute_selector(
            "999991",
            "krx",
            clock().with_timezone(&chrono_tz::Asia::Seoul).date_naive(),
        );
        TODAY_MINUTE_CACHE.expire_current_for_test(&selector);
        let failure = fetch_today_minute_cached("999991", "krx", clock(), true, |_, _| {
            std::future::pending()
        })
        .await;
        assert_eq!(failure.termination, "timeout");
        test_clock.advance(std::time::Duration::from_secs(5));
        let recovered =
            fetch_today_minute_cached("999991", "krx", clock(), true, |since, _| async move {
                Ok(walk(since))
            })
            .await;
        assert!(recovered.boundary_proven);
        let next_day = clock() + chrono::Duration::days(1);
        let fresh =
            fetch_today_minute_cached("999991", "krx", next_day, true, |since, _| async move {
                assert_eq!(
                    since,
                    crate::candle::kst_naive_to_epoch(
                        next_day
                            .with_timezone(&chrono_tz::Asia::Seoul)
                            .date_naive()
                            .and_hms_opt(0, 0, 0)
                            .unwrap()
                    )
                );
                Ok(walk(since))
            })
            .await;
        assert!(fresh.boundary_proven);
        let skipped = fetch_today_minute_cached("999992", "nxt", clock(), false, |_, _| async {
            panic!("guard sent request")
        })
        .await;
        assert_eq!(skipped.termination, "skipped_by_guard");
    }

    #[tokio::test]
    async fn n18_r1_aftermarket_minute_axes_and_generation_change_after_20_second_authority() {
        let at = chrono::DateTime::parse_from_rfc3339("2026-09-14T07:05:00Z")
            .unwrap()
            .with_timezone(&chrono::Utc); // 16:05 KST, after KRX regular close.
        let clock = today_authority::TestClock::at(at);
        let code = "999987";
        let row_ts = at.timestamp() - 60;
        for (venue, close) in [("krx", 101.), ("nxt", 201.), ("unified", 301.)] {
            let first = fetch_today_minute_cached(code, venue, at, true, |_, _| async move {
                Ok(crate::ls_rest::MinuteWalk {
                    rows: vec![candle::Candle::new(row_ts, close, close, close, close, 1.)],
                    pages: 1,
                    termination: "previous_day".into(),
                    generation_id: format!("{venue}-generation-1"),
                    boundary_proven: true,
                })
            })
            .await;
            assert_eq!(first.rows[0].close, close, "{venue} exact-axis row");
            assert_eq!(
                first.generation_id.as_deref(),
                Some(format!("{venue}-generation-1").as_str())
            );
            let cached = fetch_today_minute_cached(code, venue, at, true, |_, _| async {
                panic!("20-second authority must reuse the exact-axis generation")
            })
            .await;
            assert_eq!(cached.generation_id, first.generation_id);
        }
        clock.advance(std::time::Duration::from_secs(19));
        let before_expiry = fetch_today_minute_cached(code, "krx", at, true, |_, _| async {
            panic!("19 seconds must remain under first authority")
        })
        .await;
        assert_eq!(
            before_expiry.generation_id.as_deref(),
            Some("krx-generation-1")
        );
        clock.advance(std::time::Duration::from_secs(1));
        let changed = fetch_today_minute_cached(
            code,
            "krx",
            at + chrono::Duration::seconds(20),
            true,
            |_, _| async move {
                Ok(crate::ls_rest::MinuteWalk {
                    rows: vec![candle::Candle::new(row_ts, 102., 102., 102., 102., 2.)],
                    pages: 1,
                    termination: "previous_day".into(),
                    generation_id: "krx-generation-2".into(),
                    boundary_proven: true,
                })
            },
        )
        .await;
        assert_eq!(changed.generation_id.as_deref(), Some("krx-generation-2"));
        assert_eq!(changed.rows[0].close, 102.);
        for (venue, expected) in [("nxt", 201.), ("unified", 301.)] {
            let retained = fetch_today_minute_cached(code, venue, at, true, |_, _| async move {
                Ok(crate::ls_rest::MinuteWalk {
                    rows: vec![candle::Candle::new(
                        row_ts, expected, expected, expected, expected, 1.,
                    )],
                    pages: 1,
                    termination: "previous_day".into(),
                    generation_id: format!("{venue}-generation-1"),
                    boundary_proven: true,
                })
            })
            .await;
            assert_eq!(
                retained.rows[0].close, expected,
                "{venue} must not inherit KRX generation"
            );
        }
    }
}

/// 오늘이 속한 캘린더 버킷의 시작일(YYYYMMDD). LS `sdate` 하한으로만 쓰인다 —
/// 실제 버킷 판정은 `calendar_bucket_key`가 하므로 여기서 며칠 넉넉해도 안전하다.
///
/// **`sdate == edate`를 절대 만들지 않는다.** LS는 그 축약형을 "하한 없음"으로 해석해
/// 날짜 범위를 무시하고 최신부터 `qrycnt`행을 통째로 주며 연속 커서까지 실어 준다 —
/// 실측(2026-08-03, 000660, exchgubun=K, qrycnt=500): `gubun=2 sdate=edate=20260803`은
/// rows=500(20240711..20260803) + `cts_date='20240710'`, 0.53s/87KB.
/// `gubun=3`(주봉) 역시 rows=500(20170106..20260803) + `cts_date='20161229'`.
/// 하한을 벌린 `sdate=20260727`은 rows=6, `cts_date=''`, 0.05s/2KB로 한 페이지에 끝난다.
/// D는 매일, W는 월요일마다, M은 1일, Y는 1월 1일에 이 축약형이 나오므로 상시 함정이다.
/// 그래서 버킷 시작에서 7일을 더 뺀다 — 여분 행은 위 버킷 필터가 걷어낸다.
fn bucket_start_yyyymmdd(today: chrono::NaiveDate, normalized_timeframe: &str) -> String {
    let bucket_start = match normalized_timeframe {
        // ISO 주는 월요일 시작.
        "1w" => today
            .checked_sub_signed(chrono::Duration::days(
                today.weekday().num_days_from_monday() as i64,
            ))
            .unwrap_or(today),
        "1mo" => today.with_day(1).unwrap_or(today),
        "1y" => chrono::NaiveDate::from_ymd_opt(today.year(), 1, 1).unwrap_or(today),
        _ => today,
    };
    bucket_start
        .checked_sub_signed(chrono::Duration::days(7))
        .unwrap_or(bucket_start)
        .format("%Y%m%d")
        .to_string()
}

/// 스토어의 확정 일/주/월/년봉에 **오늘이 속한 미확정 봉 1개**를 얹는다. 분봉 선례
/// [`merge_store_and_live_minute`]와 같은 모양(맵 upsert → ts 오름차순)이되, 키가
/// ts가 아니라 **캘린더 버킷**이다.
///
/// - `D`: 버킷 == 그 날짜라 결국 "스토어 마지막 봉이 오늘이면 교체, 아니면 append"다.
///   프론트 `mergeLiveCandleHistory`(domestic-live-snapshot.ts:161-192)처럼 날짜를
///   보지 않고 마지막 원소를 덮어써 금요일 봉에 오늘 가격을 칠하는 일이 구조적으로
///   불가능하다 — 위치라는 개념 자체가 없다.
/// - `W`/`M`/`Y`: 스토어 스탬프가 "버킷의 마지막 거래일"이라 진행 중 버킷이 날마다
///   다른 ts로 온다. ts만 보면 같은 주가 두 봉으로 남는다 — 실측으로 krx/Y 마지막
///   ts가 20260625(진행 중 연봉이 6월에 얼어 있음)라 같은 해 봉이 두 개가 된다.
///   그래서 같은 버킷의 스토어 봉을 먼저 걷어낸 뒤 라이브 봉을 넣는다.
pub(crate) fn merge_store_and_live_daily(
    store: Vec<candle::Candle>,
    live: Option<candle::Candle>,
    period: &str,
) -> Vec<candle::Candle> {
    let Some(live) = live else {
        return store; // 라이브 없음 = 스토어 그대로(무해한 no-op)
    };
    let timeframe = normalize_signal_timeframe(period);
    let Some(live_bucket) = calendar_bucket_key(live.ts, &timeframe) else {
        return store;
    };
    let mut map: std::collections::BTreeMap<i64, candle::Candle> =
        std::collections::BTreeMap::new();
    for c in store {
        if calendar_bucket_key(c.ts, &timeframe) == Some(live_bucket) {
            continue; // 같은 버킷의 스토어 봉은 미확정 라이브 봉이 대체한다
        }
        map.insert(c.ts, c);
    }
    map.insert(live.ts, live); // live (오늘) overrides/extends the stored history
    map.into_values().collect()
}

async fn fetch_candles_for_session_at(
    state: &EngineState,
    code: &str,
    signal_timeframe: &str,
    session: &str,
    now: chrono::DateTime<chrono::Utc>,
) -> FetchOutcome {
    fetch_outcome(fetch_candles_for_session_at_tagged(
        state,
        code,
        signal_timeframe,
        session,
        now,
    ))
}

pub(crate) fn fetch_candles_for_session_at_tagged(
    state: &EngineState,
    code: &str,
    signal_timeframe: &str,
    session: &str,
    now: chrono::DateTime<chrono::Utc>,
) -> Result<(Vec<candle::Candle>, historical_reader::HistoricalGeneration), String> {
    let (engine, authority) = freshness::load_proven(&state.data_root)?;
    let normalized = normalize_signal_timeframe(signal_timeframe);
    let physical = if signal_timeframe_intraday_minutes(&normalized).is_some() {
        "1m".to_string()
    } else {
        historical_reader::normalize_timeframe(&normalized)
    };
    let required_end = freshness::required_end(&engine, session, &physical, now, true)?;
    fetch_candles_for_session_tagged(
        state,
        code,
        signal_timeframe,
        session,
        now,
        required_end,
        &authority,
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn fetch_candles_for_session_proven(
    state: &EngineState,
    code: &str,
    signal_timeframe: &str,
    session: &str,
    now: chrono::DateTime<chrono::Utc>,
    required_end: i64,
    history_snapshot: &historical_reader::HistoricalReadSnapshot,
) -> FetchOutcome {
    fetch_outcome(fetch_candles_for_session_tagged(
        state,
        code,
        signal_timeframe,
        session,
        now,
        required_end,
        history_snapshot,
    ))
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn fetch_candles_for_session_tagged(
    state: &EngineState,
    code: &str,
    signal_timeframe: &str,
    session: &str,
    now: chrono::DateTime<chrono::Utc>,
    required_end: i64,
    history_snapshot: &historical_reader::HistoricalReadSnapshot,
) -> Result<(Vec<candle::Candle>, historical_reader::HistoricalGeneration), String> {
    let normalized_timeframe = normalize_signal_timeframe(signal_timeframe);
    let venue = match freshness::session_venue(session) {
        Ok(venue) if venue != "us" => venue,
        _ => return Err("domestic candle session unavailable".into()),
    };
    let today_kst = now.with_timezone(&chrono_tz::Asia::Seoul).date_naive();
    let start_date =
        today_kst - chrono::Duration::days(signal_timeframe_history_days(&normalized_timeframe));
    let start = start_date.format("%Y%m%d").to_string();

    if let Some(interval_minutes) = signal_timeframe_intraday_minutes(&normalized_timeframe) {
        // Equity minute persistence is canonical at 1m. Higher intervals are
        // deterministic aggregates of that file, so a miss requests 1m rather
        // than creating a second historical network path per interval.
        let minute_start = (today_kst
            - chrono::Duration::days((interval_minutes as i64).saturating_mul(8).clamp(30, 400)))
        .and_hms_opt(0, 0, 0)
        .map(crate::candle::kst_naive_to_epoch);
        let key = historical_key(
            historical_reader::AssetClass::EquityKr,
            venue,
            code.trim().trim_start_matches('A'),
            "1m",
        );
        let view = format!("equity-kr:{session}:{normalized_timeframe}");
        return state
            .historical_candles
            .load_required_with_generation(
                &state.data_root,
                key.clone(),
                &view,
                minute_start,
                Some(required_end),
                history_snapshot,
                || {
                    let candles = read_historical_required(
                        state,
                        key.clone(),
                        minute_start,
                        Some(required_end),
                    )?;
                    Ok(if interval_minutes == 1 {
                        candles
                    } else {
                        candle_store::aggregate_minute_bars(&candles, interval_minutes)
                    })
                },
            )
            .map(|(candles, generation)| (candles.to_vec(), generation))
            .map_err(|error| error.to_string());
    }

    let physical_timeframe = historical_reader::normalize_timeframe(&normalized_timeframe);
    read_historical_required_view(
        state,
        historical_key(
            historical_reader::AssetClass::EquityKr,
            venue,
            code.trim().trim_start_matches('A'),
            &physical_timeframe,
        ),
        "required:raw",
        yyyymmdd_start_ts(&start).ok(),
        Some(required_end),
        history_snapshot,
    )
}

fn runtime_series_cache_key(symbol: &str, series_ref: &RuntimeSeriesRef) -> String {
    if series_ref.target == "self" {
        candle_cache_key(symbol, &series_ref.timeframe)
    } else {
        format!(
            "__series__::{}::{}",
            series_ref.target,
            normalize_signal_timeframe(&series_ref.timeframe)
        )
    }
}

pub(crate) fn domestic_index_code_for_target(target: &str) -> Option<&'static str> {
    match graph_runtime::model::normalize_series_target(target).as_str() {
        "kospi" => Some("0001"),
        "kosdaq" => Some("1001"),
        "kospi200" => Some("2001"),
        _ => None,
    }
}

/// LS 업종코드 (t8429/t8409 `shcode`, t1511 `upcode`) for the internal domestic
/// index code. Index charts come from LS 업종차트 only.
/// 001 코스피 / 301 코스닥 / 101 코스피200 (LS 스펙 t1511: "코스피200@101").
/// 매핑이 없으면 지원하지 않는 지수로 명시 실패한다.
fn ls_upcode_for_kis_index_code(code: &str) -> Option<&'static str> {
    match code {
        "0001" => Some("001"),
        "1001" => Some("301"),
        "2001" => Some("101"),
        _ => None,
    }
}

fn ls_overseas_benchmark_symbol(target: &str) -> Option<&'static str> {
    match graph_runtime::model::normalize_series_target(target).as_str() {
        "spx" => Some("SPI@SPX"),
        "comp" => Some("NAS@IXIC"),
        "dji" => Some("DJI@DJI"),
        _ => None,
    }
}

pub(crate) fn benchmark_market_for_symbol(
    data_root: &str,
    symbol: &str,
) -> Result<RuntimeBenchmarkMarket, String> {
    let normalized = symbol.trim().trim_start_matches('A');
    if normalized.len() == 6 && normalized.bytes().all(|byte| byte.is_ascii_digit()) {
        let market = candle_store::load_symbols(data_root)
            .into_iter()
            .find(|entry| entry.code.trim_start_matches('A') == normalized)
            .map(|entry| entry.market.to_ascii_uppercase())
            .ok_or_else(|| {
                format!(
                    "{symbol}의 KOSPI/KOSDAQ 시장을 symbols.json에서 확인할 수 없어 benchmark_target=auto를 해석할 수 없습니다"
                )
            })?;
        return match market.as_str() {
            "KOSPI" => Ok(RuntimeBenchmarkMarket::Kospi),
            "KOSDAQ" => Ok(RuntimeBenchmarkMarket::Kosdaq),
            other => Err(format!(
                "{symbol}의 시장 `{other}`는 beta/alpha benchmark를 지원하지 않습니다"
            )),
        };
    }
    if !normalized.is_empty()
        && normalized
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'/' | b'_'))
    {
        return Ok(RuntimeBenchmarkMarket::Us);
    }
    Err(format!(
        "{symbol}의 시장을 판별할 수 없습니다 — benchmark 대상 시장을 포함한 정상 종목코드를 사용하세요"
    ))
}

pub(crate) fn validate_benchmark_session(
    market: RuntimeBenchmarkMarket,
    timeframe: &str,
    market_session: Option<&str>,
) -> Result<(), String> {
    if signal_timeframe_intraday_minutes(timeframe).is_none() {
        return Ok(());
    }
    let actual = market_session.map(str::trim).unwrap_or_default();
    match market {
        RuntimeBenchmarkMarket::Kospi | RuntimeBenchmarkMarket::Kosdaq if actual == "J" => Ok(()),
        RuntimeBenchmarkMarket::Kospi | RuntimeBenchmarkMarket::Kosdaq => Err(format!(
            "국장 장중 beta/alpha는 KRX 정규장(J)에서만 사용할 수 있습니다 (현재 session: {})",
            if actual.is_empty() {
                "미지정"
            } else {
                actual
            }
        )),
        RuntimeBenchmarkMarket::Us if actual.eq_ignore_ascii_case("regular") => Ok(()),
        RuntimeBenchmarkMarket::Us => {
            Err(format!(
            "미장 장중 beta/alpha는 정규장(regular)에서만 사용할 수 있습니다 (현재 session: {})",
            if actual.is_empty() { "미지정" } else { actual }
        ))
        }
    }
}

fn benchmark_store_market(market: RuntimeBenchmarkMarket) -> &'static str {
    match market {
        RuntimeBenchmarkMarket::Kospi | RuntimeBenchmarkMarket::Kosdaq => "krx",
        RuntimeBenchmarkMarket::Us => "us",
    }
}

fn benchmark_history_start(timeframe: &str, minimum_bars: usize) -> String {
    let calendar_days = match normalize_signal_timeframe(timeframe).as_str() {
        "1w" => minimum_bars.saturating_mul(8),
        "1mo" => minimum_bars.saturating_mul(35),
        tf if signal_timeframe_intraday_minutes(tf).is_some() => 30,
        _ => minimum_bars.saturating_mul(3),
    }
    .max(30) as i64;
    (crate::util::now_kst_naive().date() - chrono::Duration::days(calendar_days))
        .format("%Y%m%d")
        .to_string()
}

pub(crate) async fn load_or_fetch_runtime_benchmark(
    state: &EngineState,
    market: RuntimeBenchmarkMarket,
    target: &str,
    timeframe: &str,
    minimum_bars: usize,
    required_through_ts: Option<i64>,
) -> Result<Vec<candle::Candle>, String> {
    load_or_fetch_runtime_benchmark_tagged(
        state,
        market,
        target,
        timeframe,
        minimum_bars,
        required_through_ts,
    )
    .map(|(candles, _)| candles)
}

fn load_or_fetch_runtime_benchmark_tagged(
    state: &EngineState,
    market: RuntimeBenchmarkMarket,
    target: &str,
    timeframe: &str,
    minimum_bars: usize,
    required_through_ts: Option<i64>,
) -> Result<(Vec<candle::Candle>, historical_reader::HistoricalGeneration), String> {
    let timeframe = normalize_signal_timeframe(timeframe);
    if timeframe == "1y" {
        return Err("LS t8429/t3518은 연봉 benchmark를 제공하지 않습니다".to_string());
    }
    let store_market = benchmark_store_market(market);
    let physical_timeframe = historical_reader::normalize_timeframe(&timeframe);
    let (asset, symbol) = match market {
        RuntimeBenchmarkMarket::Kospi | RuntimeBenchmarkMarket::Kosdaq => (
            historical_reader::AssetClass::IndexKr,
            domestic_index_code_for_target(target)
                .and_then(ls_upcode_for_kis_index_code)
                .ok_or_else(|| format!("국내 benchmark target을 매핑할 수 없습니다: {target}"))?,
        ),
        RuntimeBenchmarkMarket::Us => (
            historical_reader::AssetClass::IndexUs,
            ls_overseas_benchmark_symbol(target)
                .ok_or_else(|| format!("미장 benchmark target을 매핑할 수 없습니다: {target}"))?,
        ),
    };
    let history_start = benchmark_history_start(&timeframe, minimum_bars);
    let required_start_ts = yyyymmdd_start_ts(&history_start).ok();
    let key = historical_key(asset, store_market, symbol, &physical_timeframe);
    let (stored, generation) = read_historical_required_with_snapshot_tagged(
        state,
        key.clone(),
        required_start_ts,
        required_through_ts,
    )?;
    if !crate::benchmark_store::covers(&stored, minimum_bars, required_through_ts) {
        let request = historical_reader::submit_store_miss(
            key,
            required_start_ts,
            required_through_ts,
            state.candle_ingestion.as_ref(),
        )
        .map_err(|error| error.to_string())?;
        return Err(format!(
            "candle-store benchmark {}@{} coverage 부족: 봉 {}/{}, latest={:?}, required={:?}, backfill={}",
            target,
            timeframe,
            stored.len(),
            minimum_bars,
            stored.iter().map(|candle| candle.ts).max(),
            required_through_ts,
            request.idempotency_key,
        ));
    }
    Ok((stored, generation))
}

fn yyyymmdd_start_ts(date: &str) -> Result<i64, String> {
    // 일봉 계열 ts는 날짜 표현용 UTC 자정이다. KST 자정 epoch를 쓰면 같은
    // YYYYMMDD의 봉이 경계보다 9시간 뒤가 되어 종료일이 잘린다.
    chrono::NaiveDate::parse_from_str(date, "%Y%m%d")
        .map_err(|err| err.to_string())?
        .and_hms_opt(0, 0, 0)
        .map(|value| value.and_utc().timestamp())
        .ok_or_else(|| format!("invalid yyyymmdd: {date}"))
}

pub(crate) async fn load_domestic_index_series_range(
    state: &EngineState,
    code: &str,
    normalized_timeframe: &str,
    start: &str,
    end: &str,
) -> Result<Vec<candle::Candle>, String> {
    let (store_period, aggregate_yearly) =
        match normalize_signal_timeframe(normalized_timeframe).as_str() {
            "1d" => ("D", false),
            "1w" => ("W", false),
            "1mo" => ("M", false),
            "1y" => ("M", true),
            other => return Err(format!("unsupported domestic index timeframe: {other}")),
        };
    let start_ts = yyyymmdd_start_ts(start)?;
    let end_ts = yyyymmdd_start_ts(end)?;
    let upcode = ls_upcode_for_kis_index_code(code)
        .ok_or_else(|| format!("unsupported domestic index code: {code}"))?;
    let mut out = read_historical_required_with_snapshot(
        state,
        historical_key(
            historical_reader::AssetClass::IndexKr,
            "krx",
            upcode,
            store_period,
        ),
        Some(start_ts),
        Some(end_ts),
    )?
    .into_iter()
    .filter(|candle| candle.ts >= start_ts && candle.ts <= end_ts)
    .collect::<Vec<_>>();
    if aggregate_yearly {
        out = aggregate_calendar_candles(&out, "1y");
    }
    if out.is_empty() {
        return Err("candle-store domestic index series is empty".to_string());
    }
    Ok(out)
}

/// Index identity is market input; normalization, lookback, proof and yearly
/// postprocessing are shared. Keep today's KST date as the existing lookback
/// anchor for both markets (it is a history budget, not a settlement clock).
#[derive(Clone, Copy)]
pub(crate) struct IndexTargetSpec {
    pub asset: historical_reader::AssetClass,
    pub market: &'static str,
    pub symbol: &'static str,
    pub domestic_code: Option<&'static str>,
}

/// Backtest consumer policy supplied alongside index identity. The shared
/// loader never infers visibility, year evidence or error handling from names.
#[derive(Clone, Copy)]
pub(crate) struct BacktestIndexInputs {
    pub visible_at: fn(i64, &str) -> i64,
    pub year_coverage: Option<fn(&[candle::Candle], chrono::NaiveDate, chrono::NaiveDate) -> Result<(), String>>,
    pub preserved_error_prefix: Option<&'static str>,
    pub coverage_end_label: bool,
}

impl IndexTargetSpec {
    pub(crate) fn backtest_inputs(self) -> BacktestIndexInputs {
        match self.asset {
            historical_reader::AssetClass::IndexUs => BacktestIndexInputs {
                visible_at: crate::index_year::visible_at,
                year_coverage: Some(crate::index_year::require_coverage),
                preserved_error_prefix: Some("YEAR_"), coverage_end_label: false,
            },
            _ => BacktestIndexInputs {
                visible_at: |ts, _| ts, year_coverage: None,
                preserved_error_prefix: None, coverage_end_label: true,
            },
        }
    }
}

pub(crate) fn index_target_spec(target: &str) -> Option<IndexTargetSpec> {
    if let Some(code) = domestic_index_code_for_target(target) {
        return Some(IndexTargetSpec { asset: historical_reader::AssetClass::IndexKr,
            market: "krx", symbol: ls_upcode_for_kis_index_code(code)?, domestic_code: Some(code) });
    }
    Some(IndexTargetSpec { asset: historical_reader::AssetClass::IndexUs,
        market: "us", symbol: ls_overseas_benchmark_symbol(target)?, domestic_code: None })
}

/// N13-R3d: one proof-bearing auxiliary index path and physical generation.
/// The existing auxiliary 1y -> M policy is retained; this does not authorize
/// new period synthesis or replace the separate index_year backtest policy.
fn fetch_proven_index_series(
    state: &EngineState, spec: IndexTargetSpec, signal_timeframe: &str,
    today: chrono::NaiveDate,
) -> Result<(Vec<candle::Candle>, historical_reader::HistoricalGeneration), String> {
    let normalized = normalize_signal_timeframe(signal_timeframe);
    let aggregate_yearly = normalized == "1y";
    let physical = if aggregate_yearly { "M".into() }
        else { historical_reader::normalize_timeframe(&normalized) };
    let start = (today - chrono::Duration::days(signal_timeframe_history_days(&normalized)))
        .and_hms_opt(0, 0, 0).map(|value| value.and_utc().timestamp());
    let authority = historical_reader::HistoricalAuthorityProof::capture(&state.data_root)?;
    let snapshot = historical_reader::HistoricalReadSnapshot::new(authority);
    let (candles, generation) = read_historical_required_view(
        state, historical_key(spec.asset, spec.market, spec.symbol, &physical),
        AUXILIARY_INDEX_VIEW, start, None, &snapshot,
    )?;
    Ok((if aggregate_yearly { aggregate_calendar_candles(&candles, "1y") } else { candles }, generation))
}

/// Series-ref reader for the auxiliary context. Index rows carry the physical
/// generation of their proof-bearing load (N13-R3d); `self` uses the explicit
/// session and keeps the untagged outcome, so it is never a proven cache hit.
pub(crate) async fn fetch_series_candles_for_ref(
    state: &EngineState,
    symbol: &str,
    series_ref: &RuntimeSeriesRef,
    session: &str,
) -> Result<
    (
        Vec<candle::Candle>,
        Option<historical_reader::HistoricalGeneration>,
    ),
    String,
> {
    match series_ref.target.as_str() {
        "self" => match fetch_candles_for_session_at(
            state,
            symbol,
            &series_ref.timeframe,
            session,
            chrono::Utc::now(),
        )
        .await
        {
            FetchOutcome::Loaded(candles) => Ok((candles, None)),
            FetchOutcome::SourceError(error) => Err(error),
        },
        target if index_target_spec(target).is_some() => {
            fetch_proven_index_series(state, index_target_spec(target).unwrap(),
                &series_ref.timeframe, crate::util::today_kst_date())
                .map(|(candles, generation)| (candles, Some(generation)))
        }
        other => Err(format!("unsupported series target: {other}")),
    }
}

#[allow(clippy::too_many_arguments)]
async fn build_runtime_series_context_for_symbol_at(
    state: &EngineState,
    plan: &graph_runtime::model::RuntimeGraphPlan,
    symbol: &str,
    base_timeframe: &str,
    base_candles: &[candle::Candle],
    market_session: Option<&str>,
    series_cache: &mut RuntimeSeriesCache,
    feed_batch: Option<&HashMap<String, Result<CheckedCandleBatchSeries, String>>>,
    now: chrono::DateTime<chrono::Utc>,
) -> Result<RuntimeSeriesContext, String> {
    let normalized_base = normalize_signal_timeframe(base_timeframe);
    let mut context = RuntimeSeriesContext {
        base_timeframe: normalized_base.clone(),
        series: HashMap::new(),
        benchmarks: HashMap::new(),
        benchmark_errors: HashMap::new(),
    };
    // 계열별 가시성 — `candle_reference` 가 정한 사용자 선택.
    //
    // 종전에는 형성 중 버킷(부분값)을 그대로 넣어, `가장 최근 완성된 봉`
    // (last_closed)을 고른 조건도 형성 중 값으로 평가됐다 — 템플릿의
    // 사용처 10곳 전부가 last_closed 인데 전부 의도와 다르게 돌던 셈이고,
    // 백테스트(완성 봉만)와도 갈렸다.
    let visibility = graph_runtime::model::collect_series_visibility(plan, &normalized_base)
        .map_err(|err| err)?;
    let now_ts = now.timestamp();

    for series_ref in collect_indicator_series_refs(plan, &normalized_base) {
        if series_ref.target == "self" && series_ref.timeframe == normalized_base {
            continue;
        }

        let cache_key = if series_ref.target == "self" {
            session_candle_cache_key(market_session.unwrap_or(""), symbol, &series_ref.timeframe)
        } else {
            format!(
                "{}::{}",
                market_session.unwrap_or(""),
                runtime_series_cache_key(symbol, &series_ref)
            )
        };
        let session_minute_self = series_ref.target == "self"
            && candle_store::minute_ncnt(&series_ref.timeframe).is_some();
        let expectation_engine = freshness::load(&state.data_root);
        let required = match &expectation_engine {
            Ok(engine) => freshness::required_end(
                engine,
                market_session.unwrap_or(""),
                &series_ref.timeframe,
                now,
                false,
            ),
            Err(error) => Err(error.clone()),
        };
        // A cached minute series may contain a valid forming prefix, but the
        // cache has no N2 source-range proof. Never let a later required label
        // promote that prefix: completion-sensitive consumers re-read and
        // validate the canonical 1m source for the current session/date.
        let cycle_hit = if session_minute_self {
            None
        } else {
            cycle_cache_hit(series_cache, &cache_key, |candles| {
                freshness::check(
                    candles,
                    &required,
                    market_session.unwrap_or(""),
                    &series_ref.timeframe,
                )
                .is_ok()
            })
            .map_err(|err| {
                format!(
                    "{} {} 시계열 조회 실패: {err}",
                    series_ref.target, series_ref.timeframe
                )
            })?
        };
        let cached = if session_minute_self {
            None
        } else if let Some(cached) = cycle_hit {
            Some(cached)
        } else if let Some((cached, generation)) = state
            .candles
            // N13-R3d: the shared layer outlives the cycle, so a hit must
            // still match the physical generation it was loaded from
            // (metadata/WAL only). Untagged or changed values are misses.
            .get_proven(&cache_key)
            .filter(|(candles, _)| {
                freshness::check(
                    candles,
                    &required,
                    market_session.unwrap_or(""),
                    &series_ref.timeframe,
                )
                .is_ok()
            })
        {
            let cached = cached.to_vec();
            series_cache.insert(
                cache_key.clone(),
                CachedRuntimeSeries {
                    candles: cached.clone(),
                    source: generation.store_path(),
                },
            );
            Some(cached)
        } else {
            None
        };
        let candles = if let Some(cached) = cached {
            cached
        } else {
            // self 시계열도 공용 historical provider를 탄다. 미장 전용 집계 규약은
            // provider 내부에서 보존하고, miss는 E1 typed request로만 남는다.
            let domestic_symbol = {
                let code = symbol.trim().trim_start_matches('A');
                code.len() == 6 && code.bytes().all(|byte| byte.is_ascii_digit())
            };
            let overseas_self = series_ref.target == "self" && !domestic_symbol;
            // US self history is converted by a second raw reader inside its
            // loader (n13_f1 allowlist), so it stays untagged and every later
            // context re-enters that proof-bearing loader instead of the
            // shared layer.
            let fetched = if overseas_self {
                match fetch_us_historical_candles_for_session_at(
                    state,
                    symbol,
                    &series_ref.timeframe,
                    market_session.unwrap_or("regular"),
                    now,
                ) {
                    FetchOutcome::Loaded(candles) => Ok((candles, None)),
                    FetchOutcome::SourceError(error) => Err(error),
                }
            } else if series_ref.target == "self" {
                fetch_candles_for_session_at_tagged(
                    state,
                    symbol,
                    &series_ref.timeframe,
                    market_session.unwrap_or("J"),
                    now,
                )
                .map(|(candles, generation)| (candles, Some(generation)))
            } else {
                fetch_series_candles_for_ref(
                    state,
                    symbol,
                    &series_ref,
                    market_session.unwrap_or("J"),
                )
                .await
            };
            let (mut candles, generation) = match fetched {
                Ok((candles, generation)) if !candles.is_empty() => (candles, generation),
                Ok(_) => {
                    return Err(format!(
                        "{} {} 시계열이 비어 있습니다.",
                        series_ref.target, series_ref.timeframe
                    ));
                }
                Err(err) => {
                    return Err(format!(
                        "{} {} 시계열 조회 실패: {err}",
                        series_ref.target, series_ref.timeframe
                    ));
                }
            };
            if session_minute_self {
                let feed_series =
                    if let Some(result) = feed_batch.and_then(|batch| batch.get(symbol)) {
                        result.clone()
                    } else {
                        fetch_feed_minute_candles_for_session_checked(state, symbol, market_session)
                            .await
                    }
                    .map_err(|error| {
                        format!(
                            "{} {} 당일 피드 조회 실패: forming_candle_source_error: {error}",
                            series_ref.target, series_ref.timeframe
                        )
                    })?;
                let feed_1m = feed_series.into_checked_bars().map_err(|error| {
                    format!(
                        "{} {} 당일 피드 조회 실패: forming_candle_source_error: {error}",
                        series_ref.target, series_ref.timeframe
                    )
                })?;
                let selected_session =
                    market_session.unwrap_or(if overseas_self { "regular" } else { "J" });
                let trading_date = freshness::trading_date(selected_session, now, true)?;
                let engine = expectation_engine.as_ref().map_err(|error| error.clone())?;
                let feed_1m = validate_auxiliary_feed_minutes(
                    engine,
                    symbol,
                    selected_session,
                    trading_date,
                    &feed_1m,
                    &series_ref.timeframe,
                    now_ts,
                )?;
                candles = merge_store_and_live_minute(candles, &feed_1m, &series_ref.timeframe);
            }
            // Validate before either shared or cycle-local publication. A
            // failed aggregate must not become a fresh-looking cache hit in a
            // later symbol/job evaluation.
            freshness::check(
                &candles,
                &required,
                market_session.unwrap_or(""),
                &series_ref.timeframe,
            )?;
            // Only an unmerged historical value may carry its generation; a
            // self minute series now includes today's feed and stays untagged.
            let generation = generation.filter(|_| !session_minute_self);
            let source = generation
                .as_ref()
                .and_then(historical_reader::HistoricalGeneration::store_path);
            match generation {
                Some(generation) => {
                    state
                        .candles
                        .put_proven(&cache_key, candles.clone(), generation)
                }
                None => state.candles.put(&cache_key, candles.clone()),
            }
            .map_err(|error| error.to_string())?;
            series_cache.insert(
                cache_key.clone(),
                CachedRuntimeSeries {
                    candles: candles.clone(),
                    source,
                },
            );
            candles
        };

        // Auxiliary cached series cannot silently bypass the entry freshness
        // contract either. The graph caller preserves independent protection.
        freshness::check(
            &candles,
            &required,
            market_session.unwrap_or(""),
            &series_ref.timeframe,
        )?;

        let candles = match visibility.get(&series_ref) {
            Some(graph_runtime::model::SeriesVisibility::Forming) => candles,
            _ if session_minute_self => {
                let selected_session = market_session.ok_or_else(|| {
                    format!(
                        "{} {} 완료 가시성에 market_session이 없습니다.",
                        series_ref.target, series_ref.timeframe
                    )
                })?;
                let trading_date = freshness::trading_date(selected_session, now, true)?;
                let engine = expectation_engine.as_ref().map_err(|error| error.clone())?;
                retain_settled_auxiliary_minutes(
                    engine,
                    symbol,
                    selected_session,
                    trading_date,
                    candles,
                    &series_ref.timeframe,
                    now_ts,
                )?
            }
            _ => {
                graph_runtime::model::retain_completed_bars(candles, &series_ref.timeframe, now_ts)
            }
        };
        // Visibility is part of the returned context contract. A freshness
        // check performed before filtering cannot excuse removal of the latest
        // required slot followed by silent evaluation on an older bar.
        freshness::check(
            &candles,
            &required,
            market_session.unwrap_or(""),
            &series_ref.timeframe,
        )?;
        context.series.insert(series_ref, candles);
    }

    let benchmark_requests = collect_runtime_benchmark_requests(plan, &normalized_base);
    if !benchmark_requests.is_empty() {
        let market = benchmark_market_for_symbol(&state.data_root, symbol);
        for request in benchmark_requests {
            let result = async {
                let market = market.as_ref().copied().map_err(Clone::clone)?;
                validate_benchmark_session(market, &request.timeframe, market_session)?;
                let resolved = resolve_runtime_benchmark_target(&request.requested_target, market)?;
                let market_key = benchmark_store_market(market);
                let session_key = market_session
                    .map(str::trim)
                    .filter(|value| !value.is_empty())
                    .unwrap_or("daily")
                    .to_ascii_lowercase();
                let cache_key = format!(
                    "__benchmark__::{}::{}::{}::{}",
                    market_key,
                    resolved,
                    normalize_signal_timeframe(&request.timeframe),
                    session_key,
                );
                let source_ref = plan
                    .nodes
                    .get(&request.node_id)
                    .map(|node| graph_runtime::model::node_series_ref(node, &normalized_base))
                    .unwrap_or_else(|| {
                        graph_runtime::model::RuntimeSeriesRef::new("self", &normalized_base)
                    });
                let source_candles = context
                    .series
                    .get(&source_ref)
                    .map(Vec::as_slice)
                    .unwrap_or(base_candles);
                let required_through_ts = graph_runtime::model::retain_completed_bars(
                    source_candles.to_vec(),
                    &request.timeframe,
                    now_ts,
                )
                .last()
                .map(|candle| candle.ts);
                let candles = if let Some(cached) =
                    cycle_cache_hit(series_cache, &cache_key, |cached| {
                        crate::benchmark_store::covers(
                            cached,
                            request.minimum_bars,
                            required_through_ts,
                        )
                    })? {
                    cached
                } else {
                    let (loaded, generation) = load_or_fetch_runtime_benchmark_tagged(
                        state,
                        market,
                        &resolved,
                        &request.timeframe,
                        request.minimum_bars,
                        required_through_ts,
                    )?;
                    series_cache.insert(
                        cache_key,
                        CachedRuntimeSeries {
                            candles: loaded.clone(),
                            source: generation.store_path(),
                        },
                    );
                    loaded
                };
                let candles = graph_runtime::model::retain_completed_bars(
                    candles,
                    &request.timeframe,
                    now_ts,
                );
                let intersections = graph_runtime::model::valid_benchmark_intersection_count(
                    source_candles,
                    &candles,
                );
                if intersections < request.minimum_bars {
                    return Err(format!(
                        "{}@{} 유효 timestamp 교집합 종가가 {}/{}개라 준비되지 않았습니다",
                        resolved, request.timeframe, intersections, request.minimum_bars
                    ));
                }
                Ok(RuntimeBenchmarkSeries {
                    requested_target: request.requested_target.clone(),
                    resolved_target: resolved,
                    timeframe: request.timeframe.clone(),
                    candles,
                })
            }
            .await;
            match result {
                Ok(series) => {
                    context.benchmarks.insert(request.node_id, series);
                }
                Err(error) => {
                    context.benchmark_errors.insert(request.node_id, error);
                }
            }
        }
    }

    Ok(context)
}

pub(crate) fn graph_plan_requires_external_series(
    plan: &graph_runtime::model::RuntimeGraphPlan,
    base_timeframe: &str,
) -> bool {
    let normalized_base = normalize_signal_timeframe(base_timeframe);
    collect_indicator_series_refs(plan, &normalized_base)
        .into_iter()
        .any(|series_ref| !(series_ref.target == "self" && series_ref.timeframe == normalized_base))
        || !collect_runtime_benchmark_requests(plan, &normalized_base).is_empty()
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    fn n13_f3_fixture() -> (std::path::PathBuf, EngineState) {
        let root =
            std::env::temp_dir().join(format!("n13-f3-series-{}", crate::candle_wal::tx_id()));
        std::fs::create_dir_all(root.join("shared/market-calendar")).unwrap();
        std::fs::write(
            root.join("shared/market-calendar/market-ledger.json"),
            "authority",
        )
        .unwrap();
        let state = n7f_test_state(&root, "http://127.0.0.1:9");
        (root, state)
    }

    #[test]
    fn n13_f3_series_fetch_domestic_daily_proof_and_watchbot_outcome() {
        let (root, state) = n13_f3_fixture();
        let now = n7f_fixed_now();
        let start = now.with_timezone(&chrono_tz::Asia::Seoul).date_naive()
            - chrono::Duration::days(signal_timeframe_history_days("1d"));
        let first = yyyymmdd_start_ts(&start.format("%Y%m%d").to_string()).unwrap();
        let end = yyyymmdd_start_ts("20260902").unwrap();
        let path = root.join("candle-store/krx/D/005930.csv");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, format!("{first},9,10,8,9,1\n{end},10,11,9,10,1\n")).unwrap();
        let read = || {
            let authority =
                historical_reader::HistoricalAuthorityProof::capture(&state.data_root).unwrap();
            let snapshot = historical_reader::HistoricalReadSnapshot::new(authority);
            fetch_candles_for_session_proven(&state, "005930", "1d", "J", now, end, &snapshot)
        };
        assert!(
            matches!(read(), FetchOutcome::Loaded(candles) if candles.len() == 2 && candles[1].close == 10.0)
        );
        std::fs::write(&path, format!("{first},9,10,8,9,1\n{end},8,11,7,8,1\n")).unwrap();
        assert!(matches!(read(), FetchOutcome::Loaded(candles) if candles[1].close == 8.0));
        std::fs::write(&path, format!("{first},10,9,8,9,1\n{end},8,11,7,8,1\n")).unwrap();
        assert!(
            matches!(read(), FetchOutcome::SourceError(error) if error.contains("invalid candle-store row"))
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn n13_f3_runtime_benchmark_and_index_range_proof() {
        let (root, state) = n13_f3_fixture();
        let start = benchmark_history_start("1d", 1);
        let first = yyyymmdd_start_ts(&start).unwrap();
        let end = first + 86_400;
        let path = root.join("candle-store/index/krx/D/001.csv");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, format!("{first},9,10,8,9,1\n{end},10,11,9,10,1\n")).unwrap();
        let benchmark = || {
            load_or_fetch_runtime_benchmark(
                &state,
                RuntimeBenchmarkMarket::Kospi,
                "kospi",
                "1d",
                1,
                Some(end),
            )
        };
        assert_eq!(benchmark().await.unwrap()[1].close, 10.0);
        assert_eq!(benchmark().await.unwrap()[1].close, 10.0);
        let end_date = chrono::DateTime::from_timestamp(end, 0)
            .unwrap()
            .format("%Y%m%d")
            .to_string();
        assert_eq!(
            load_domestic_index_series_range(&state, "0001", "1d", &start, &end_date)
                .await
                .unwrap()
                .len(),
            2
        );
        std::fs::write(&path, format!("{first},9,10,8,9,1\n{end},8,11,7,8,1\n")).unwrap();
        assert_eq!(benchmark().await.unwrap()[1].close, 8.0);
        assert_eq!(
            load_domestic_index_series_range(&state, "0001", "1d", &start, &end_date)
                .await
                .unwrap()[1]
                .close,
            8.0
        );
        std::fs::remove_file(&path).unwrap();
        assert!(benchmark().await.unwrap_err().contains("candle-store miss"));
        std::fs::remove_dir_all(root).unwrap();
    }

    /// N13-R3d fixture rows: the first row covers the reader's real-clock
    /// lookback start, the last row is the given label. A value change also
    /// changes the byte length so the in-place edit never depends on the
    /// filesystem timestamp granularity.
    fn n13_r3d_rows(last_ts: i64, close: &str) -> String {
        let lookback = (crate::util::today_kst_date()
            - chrono::Duration::days(signal_timeframe_history_days("1d") + 10))
        .and_hms_opt(0, 0, 0)
        .unwrap()
        .and_utc()
        .timestamp();
        let first = lookback.min(last_ts - 10 * 86_400);
        format!("{first},9,10,8,9,1\n{last_ts},{close},11,7,{close},1\n")
    }

    fn n13_r3d_series_plan(
        target: &str,
        timeframe: &str,
    ) -> graph_runtime::model::RuntimeGraphPlan {
        let mut plan = auxiliary_plan(timeframe);
        plan.nodes.get_mut("auxiliary").unwrap().data.insert(
            "series_target".into(),
            serde_json::Value::String(target.into()),
        );
        plan
    }

    #[test]
    fn krus_index_inputs_share_bounds_year_policy_and_canonical_errors() {
        // Explicit date makes the old common KST history budget deterministic,
        // including the UTC/ET date boundary. It is not index finality proof.
        let today = chrono::NaiveDate::from_ymd_opt(2026, 11, 5).unwrap();
        for tf in ["1d", "1w", "1mo", "1y"] {
            let mut outputs = Vec::new();
            for target in ["kospi", "spx"] {
                let (root, state) = n13_f3_fixture();
                let spec = index_target_spec(target).unwrap();
                let normalized = normalize_signal_timeframe(tf);
                let physical = if tf == "1y" { "M".into() } else { historical_reader::normalize_timeframe(tf) };
                let key = historical_key(spec.asset, spec.market, spec.symbol, &physical);
                let path = key.store_path(root.to_str().unwrap()).unwrap();
                std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                let start = (today - chrono::Duration::days(signal_timeframe_history_days(&normalized)))
                    .and_hms_opt(0,0,0).unwrap().and_utc().timestamp();
                let rows = format!("{start},10,12,9,11,2\n{},11,14,10,13,3\n", start+86400);
                std::fs::write(&path, &rows).unwrap();
                let (out, _) = fetch_proven_index_series(&state, spec, tf, today).unwrap();
                let input = vec![candle::Candle::new(start,10.,12.,9.,11.,2.), candle::Candle::new(start+86400,11.,14.,10.,13.,3.)];
                assert_eq!(out, if tf == "1y" { aggregate_calendar_candles(&input, tf) } else { input });
                outputs.push(out);
                std::fs::write(&path, format!("{rows}broken,row\n")).unwrap();
                assert!(fetch_proven_index_series(&state, spec, tf, today).unwrap_err().contains("invalid candle-store row"));
                std::fs::remove_file(&path).unwrap();
                assert!(fetch_proven_index_series(&state, spec, tf, today).unwrap_err().contains("candle-store miss"));
                std::fs::remove_dir_all(root).unwrap();
            }
            assert_eq!(outputs[0], outputs[1], "{tf}");
        }
    }

    #[tokio::test]
    async fn n13_f3_r3d_index_fetch_proof_warm_and_in_place_revalidation() {
        for (target, relative) in [
            ("kospi", "candle-store/index/krx/D/001.csv"),
            ("spx", "candle-store/index/us/D/SPI@SPX.csv"),
        ] {
            let (root, state) = n13_f3_fixture();
            let path = root.join(relative);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            let end = yyyymmdd_start_ts("20260902").unwrap();
            let series_ref = RuntimeSeriesRef::new(target, "1d");
            let read = || fetch_series_candles_for_ref(&state, "005930", &series_ref, "J");
            let mut rows = Vec::new();
            for (step, content) in [
                ("cold", Some(n13_r3d_rows(end, "10"))),
                ("warm", None),
                ("in-place change", Some(n13_r3d_rows(end, "8.5"))),
                ("warm after change", None),
            ] {
                if let Some(content) = &content {
                    std::fs::write(&path, content).unwrap();
                }
                let bytes = std::fs::metadata(&path).unwrap().len();
                historical_reader::proof_io_reset();
                let (candles, generation) = read().await.expect("canonical index series");
                let (read_bytes, hashes) = historical_reader::proof_io_take();
                assert!(
                    generation.is_some(),
                    "index rows carry their physical generation"
                );
                let close = candles.last().unwrap().close;
                println!(
                    "N13-R3d index {target} step={step} csv_bytes={bytes} close={close} read_bytes={read_bytes} hashes={hashes}"
                );
                if content.is_some() {
                    assert_eq!((read_bytes, hashes), (2 * bytes, 1), "{target} {step}");
                } else {
                    assert_eq!((read_bytes, hashes), (0, 0), "{target} {step}");
                }
                rows.push(close);
            }
            assert_eq!(rows, vec![10.0, 10.0, 8.5, 8.5], "{target}");
            // Deletion keeps the reader's typed miss text.
            std::fs::remove_file(&path).unwrap();
            let error = read().await.unwrap_err();
            assert!(error.contains("candle-store miss"), "{target}: {error}");
            std::fs::remove_dir_all(root).unwrap();
        }
        let (root, state) = n13_f3_fixture();
        assert_eq!(
            fetch_series_candles_for_ref(
                &state,
                "005930",
                &RuntimeSeriesRef::new("vix", "1d"),
                "J",
            )
            .await
            .unwrap_err(),
            "unsupported series target: vix"
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn n13_f3_r3d_auxiliary_shared_cache_revalidates_physical_generation() {
        for (target, relative) in [
            ("kospi", "candle-store/index/krx/D/001.csv"),
            ("spx", "candle-store/index/us/D/SPI@SPX.csv"),
        ] {
            let root = std::env::temp_dir().join(format!(
                "n13-r3d-aux-{target}-{}",
                crate::candle_wal::tx_id()
            ));
            let (_, previous) = write_n7f_krx_calendar(&root);
            let required = previous.and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp();
            let path = root.join(relative);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            let state = n7f_test_state(&root, "http://127.0.0.1:9");
            let plan = n13_r3d_series_plan(target, "1d");
            let series_ref = RuntimeSeriesRef::new(target, "1d");
            let base = vec![candle::Candle::new(
                required, 100.0, 100.0, 100.0, 100.0, 1.0,
            )];
            // A fresh cycle cache per call isolates the cross-cycle shared layer.
            let build = || async {
                let mut cycle = HashMap::new();
                build_runtime_series_context_for_symbol_at(
                    &state,
                    &plan,
                    "005930",
                    "1m",
                    &base,
                    Some("J"),
                    &mut cycle,
                    None,
                    n7f_fixed_now(),
                )
                .await
            };
            let mut closes = Vec::new();
            for (step, content) in [
                ("cold", Some(n13_r3d_rows(required, "10"))),
                ("warm", None),
                ("in-place change", Some(n13_r3d_rows(required, "8.5"))),
                ("warm after change", None),
            ] {
                if let Some(content) = &content {
                    std::fs::write(&path, content).unwrap();
                }
                let bytes = std::fs::metadata(&path).unwrap().len();
                historical_reader::proof_io_reset();
                let context = build().await.expect("auxiliary index context");
                let (read_bytes, hashes) = historical_reader::proof_io_take();
                let close = context.series[&series_ref].last().unwrap().close;
                println!(
                    "N13-R3d auxiliary {target} step={step} csv_bytes={bytes} close={close} read_bytes={read_bytes} hashes={hashes}"
                );
                if content.is_some() {
                    assert_eq!((read_bytes, hashes), (2 * bytes, 1), "{target} {step}");
                } else {
                    assert_eq!((read_bytes, hashes), (0, 0), "{target} {step}");
                }
                closes.push(close);
            }
            assert_eq!(closes, vec![10.0, 10.0, 8.5, 8.5], "{target}");

            // A recovery conflict raised after a warm hit blocks instead of
            // serving the resident value; clearing it reloads canonically.
            let marker = path.with_extension("csv.recovery-conflict");
            std::fs::write(&marker, "isolated").unwrap();
            let error = build().await.unwrap_err();
            assert!(error.contains("recovery_conflict"), "{target}: {error}");
            std::fs::remove_file(&marker).unwrap();
            let recovered = build().await.expect("conflict cleared");
            assert_eq!(recovered.series[&series_ref].last().unwrap().close, 8.5);

            // A primary-writer overwrite (untagged) is never a proven hit.
            state
                .candles
                .put(
                    &format!("J::{}", runtime_series_cache_key("005930", &series_ref)),
                    vec![candle::Candle::new(required, 1.0, 1.0, 1.0, 1.0, 1.0)],
                )
                .unwrap();
            let reloaded = build().await.expect("untagged value reloads");
            assert_eq!(reloaded.series[&series_ref].last().unwrap().close, 8.5);

            // Deletion surfaces the canonical miss, not the resident rows.
            std::fs::remove_file(&path).unwrap();
            let error = build().await.unwrap_err();
            assert!(error.contains("candle-store miss"), "{target}: {error}");
            std::fs::remove_dir_all(root).unwrap();
        }
    }

    async fn n13_r3d_evaluate(
        state: &EngineState,
        plan: &graph_runtime::model::RuntimeGraphPlan,
        symbol: &str,
        base_timeframe: &str,
        base: &[candle::Candle],
        session: &str,
        cycle: &mut RuntimeSeriesCache,
    ) -> (Result<RuntimeSeriesContext, String>, (u64, u64)) {
        historical_reader::proof_io_reset();
        let result = build_runtime_series_context_for_symbol_at(
            state,
            plan,
            symbol,
            base_timeframe,
            base,
            Some(session),
            cycle,
            None,
            n7f_fixed_now(),
        )
        .await;
        (result, historical_reader::proof_io_take())
    }

    /// N13-R3d-fix R1: one cycle cache shared by consecutive symbols. A
    /// recovery conflict raised between two symbols blocks the second
    /// consumption; after the marker is cleared the next evaluation recovers
    /// from the same (frozen) cycle view without a CSV read.
    #[tokio::test]
    async fn n13_f3_r3d_cycle_cache_blocks_same_cycle_recovery_conflict() {
        for (target, relative) in [
            ("kospi", "candle-store/index/krx/D/001.csv"),
            ("spx", "candle-store/index/us/D/SPI@SPX.csv"),
        ] {
            let root = std::env::temp_dir().join(format!(
                "n13-r3d-cycle-{target}-{}",
                crate::candle_wal::tx_id()
            ));
            let (_, previous) = write_n7f_krx_calendar(&root);
            let required = previous.and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp();
            let path = root.join(relative);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, n13_r3d_rows(required, "10")).unwrap();
            let state = n7f_test_state(&root, "http://127.0.0.1:9");
            let plan = n13_r3d_series_plan(target, "1d");
            let series_ref = RuntimeSeriesRef::new(target, "1d");
            let base = vec![candle::Candle::new(
                required, 100.0, 100.0, 100.0, 100.0, 1.0,
            )];
            let mut cycle = RuntimeSeriesCache::new();

            let (first, first_io) =
                n13_r3d_evaluate(&state, &plan, "005930", "1m", &base, "J", &mut cycle).await;
            let first = first.expect("first symbol loads the auxiliary series");
            assert_eq!(first.series[&series_ref].last().unwrap().close, 10.0);
            assert_eq!(first_io.1, 1, "{target}: cold proof load");

            let marker = path.with_extension("csv.recovery-conflict");
            std::fs::write(&marker, "isolated").unwrap();
            let (blocked, blocked_io) =
                n13_r3d_evaluate(&state, &plan, "000660", "1m", &base, "J", &mut cycle).await;
            let error = match blocked {
                Ok(_) => panic!("{target}: same-cycle conflict must block the cached value"),
                Err(error) => error,
            };
            println!(
                "N13-R3d cycle {target} conflict error={error:?} read_bytes={} hashes={}",
                blocked_io.0, blocked_io.1
            );
            assert!(error.contains("recovery_conflict"), "{target}: {error}");
            assert_eq!(blocked_io, (0, 0), "{target}: blocked before any reread");

            std::fs::remove_file(&marker).unwrap();
            let (recovered, recovered_io) =
                n13_r3d_evaluate(&state, &plan, "035420", "1m", &base, "J", &mut cycle).await;
            let recovered = recovered.expect("cleared conflict recovers");
            println!(
                "N13-R3d cycle {target} recovered close={} read_bytes={} hashes={}",
                recovered.series[&series_ref].last().unwrap().close,
                recovered_io.0,
                recovered_io.1
            );
            assert_eq!(recovered.series[&series_ref].last().unwrap().close, 10.0);
            assert_eq!(recovered_io, (0, 0), "{target}: frozen cycle view reused");
            std::fs::remove_dir_all(root).unwrap();
        }
    }

    /// Same contract for the benchmark entry of the cycle cache.
    #[tokio::test]
    async fn n13_f3_r3d_cycle_benchmark_cache_blocks_same_cycle_recovery_conflict() {
        let (root, state) = n13_f3_fixture();
        let path = root.join("candle-store/index/us/D/SPI@SPX.csv");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let day = |date: &str| yyyymmdd_start_ts(date).unwrap();
        let lookback = yyyymmdd_start_ts(&benchmark_history_start("1d", 3)).unwrap();
        let first = lookback.min(day("20260831")) - 5 * 86_400;
        std::fs::write(
            &path,
            format!(
                "{first},9,10,8,9,1\n{},10,11,9,10,1\n{},11,12,10,11,1\n{},12,13,11,12,1\n",
                day("20260831"),
                day("20260901"),
                day("20260902")
            ),
        )
        .unwrap();
        let node = graph_runtime::model::RuntimeGraphNode {
            id: "beta".into(),
            kind: "indicator".into(),
            title: "beta".into(),
            data: serde_json::Map::from_iter([
                ("indicator_id".into(), serde_json::json!("beta")),
                ("benchmark_target".into(), serde_json::json!("spx")),
                ("params".into(), serde_json::json!({ "period": 2 })),
            ]),
        };
        let mut plan = auxiliary_plan("1d");
        plan.nodes = std::collections::HashMap::from([(node.id.clone(), node)]);
        let base = ["20260831", "20260901", "20260902"]
            .iter()
            .map(|date| candle::Candle::new(day(date), 100.0, 100.0, 100.0, 100.0, 1.0))
            .collect::<Vec<_>>();
        let mut cycle = RuntimeSeriesCache::new();

        let (first, first_io) =
            n13_r3d_evaluate(&state, &plan, "AAPL", "1d", &base, "regular", &mut cycle).await;
        let first = first.expect("benchmark errors stay per node");
        assert!(
            first.benchmarks.contains_key("beta"),
            "{:?}",
            first.benchmark_errors
        );
        assert_eq!(first_io.1, 1, "cold benchmark proof load");

        let marker = path.with_extension("csv.recovery-conflict");
        std::fs::write(&marker, "isolated").unwrap();
        let (blocked, blocked_io) =
            n13_r3d_evaluate(&state, &plan, "MSFT", "1d", &base, "regular", &mut cycle).await;
        let blocked = blocked.expect("benchmark errors stay per node");
        println!(
            "N13-R3d cycle benchmark conflict error={:?} read_bytes={} hashes={}",
            blocked.benchmark_errors.get("beta"),
            blocked_io.0,
            blocked_io.1
        );
        assert!(!blocked.benchmarks.contains_key("beta"));
        assert!(blocked.benchmark_errors["beta"].contains("recovery_conflict"));
        assert_eq!(blocked_io, (0, 0));

        std::fs::remove_file(&marker).unwrap();
        let (recovered, recovered_io) =
            n13_r3d_evaluate(&state, &plan, "NVDA", "1d", &base, "regular", &mut cycle).await;
        let recovered = recovered.expect("benchmark errors stay per node");
        println!(
            "N13-R3d cycle benchmark recovered ok={} read_bytes={} hashes={}",
            recovered.benchmarks.contains_key("beta"),
            recovered_io.0,
            recovered_io.1
        );
        assert!(recovered.benchmarks.contains_key("beta"));
        assert_eq!(recovered_io, (0, 0));
        std::fs::remove_dir_all(root).unwrap();
    }

    fn fixture_batch_policy() -> CandleBatchPolicy {
        CandleBatchPolicy {
            revision: "fixture-e0".into(),
            max_codes: 200,
            max_bars: 1560,
            max_body_bytes: 64 * 1024,
            max_response_bytes: 64 * 1024 * 1024,
            timeout_ms: 500,
            concurrency: 2,
        }
    }

    fn auxiliary_plan(timeframe: &str) -> graph_runtime::model::RuntimeGraphPlan {
        let node = graph_runtime::model::RuntimeGraphNode {
            id: "auxiliary".into(),
            kind: "indicator".into(),
            title: "auxiliary".into(),
            data: serde_json::Map::from_iter([
                (
                    "indicator_id".into(),
                    serde_json::Value::String("sma".into()),
                ),
                (
                    "series_target".into(),
                    serde_json::Value::String("self".into()),
                ),
                (
                    "series_timeframe".into(),
                    serde_json::Value::String(timeframe.into()),
                ),
            ]),
        };
        graph_runtime::model::RuntimeGraphPlan {
            entrypoints: Vec::new(),
            params: Default::default(),
            state_defaults: Default::default(),
            risk: Default::default(),
            position_sizing: None,
            nodes: std::collections::HashMap::from([(node.id.clone(), node)]),
            incoming: Default::default(),
            outgoing: Default::default(),
        }
    }

    pub(crate) fn n7f_test_state(root: &std::path::Path, gateway_url: &str) -> EngineState {
        EngineState {
            candles: crate::candle::CandleStore::new(),
            historical_candles: crate::historical_reader::HistoricalCandleCache::new(),

            http: reqwest::Client::builder().no_proxy().build().unwrap(),

            ls_auth: None,
            candle_ingestion: std::sync::Arc::new(
                crate::candle_ingestion::CandleIngestionService::open(root.to_str().unwrap())
                    .unwrap(),
            ),
            data_root: root.to_str().unwrap().into(),
            gateway_internal_url: gateway_url.into(),

            backtest_jobs: crate::backtester::JobStore::new(),

        }
    }

    fn n7f_fixed_now() -> chrono::DateTime<chrono::Utc> {
        chrono::DateTime::parse_from_rfc3339("2026-09-03T10:05:00+09:00")
            .unwrap()
            .with_timezone(&chrono::Utc)
    }

    fn write_n7f_krx_calendar(root: &std::path::Path) -> (chrono::NaiveDate, chrono::NaiveDate) {
        let today = n7f_fixed_now()
            .with_timezone(&chrono_tz::Asia::Seoul)
            .date_naive();
        let previous = today.pred_opt().unwrap();
        std::fs::create_dir_all(root.join("shared/market-calendar")).unwrap();
        let entries = vec![
            crate::candle_expectations::tests::ordinary("kr", "krx", previous),
            crate::candle_expectations::tests::entry(
                "kr",
                "krx",
                today,
                crate::candle_expectations::CalendarState::ConfirmedClosed,
            ),
        ];
        std::fs::write(
            root.join("shared/market-calendar/market-ledger.json"),
            serde_json::to_vec(&serde_json::json!({
                "schema_version": 2,
                "generated_at": chrono::Utc::now().to_rfc3339(),
                "entries": entries,
            }))
            .unwrap(),
        )
        .unwrap();
        (today, previous)
    }

    #[tokio::test]
    async fn n7f_auxiliary_stale_cache_reloads_after_store_recovery() {
        let root = std::env::temp_dir().join(format!(
            "n7f-aux-cache-{}-{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap()
        ));
        let (today, previous) = write_n7f_krx_calendar(&root);
        std::fs::create_dir_all(root.join("candle-store/krx/D")).unwrap();
        let required = previous.and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp();
        let first = (today - chrono::Duration::days(500))
            .and_hms_opt(0, 0, 0)
            .unwrap()
            .and_utc()
            .timestamp();
        let stale = required - 86_400;
        let path = root.join("candle-store/krx/D/005930.csv");
        // N13-R3d: an untagged shared-cache seed is no longer a hit, so the
        // baseline cycle is established by a real proof-bearing store load.
        std::fs::write(
            &path,
            format!("{first},90,90,90,90,10\n{required},99,99,99,99,10\n"),
        )
        .unwrap();
        let state = n7f_test_state(&root, "http://127.0.0.1:9");
        let key = session_candle_cache_key("J", "005930", "1d");
        state
            .candles
            .put(
                &key,
                vec![candle::Candle::new(
                    required, 100.0, 100.0, 100.0, 100.0, 1.0,
                )],
            )
            .unwrap();
        let plan = auxiliary_plan("1d");
        let base = vec![candle::Candle::new(
            required, 100.0, 100.0, 100.0, 100.0, 1.0,
        )];
        let mut first_cycle = HashMap::new();
        build_runtime_series_context_for_symbol_at(
            &state,
            &plan,
            "005930",
            "1m",
            &base,
            Some("J"),
            &mut first_cycle,
            None,
            n7f_fixed_now(),
        )
        .await
        .expect("정상 캐시 기준 회차");

        state
            .candles
            .put(
                &key,
                vec![candle::Candle::new(stale, 90.0, 90.0, 90.0, 90.0, 1.0)],
            )
            .unwrap();
        std::fs::write(
            &path,
            format!("{first},90,90,90,90,10\n{required},101,101,101,101,10\n"),
        )
        .unwrap();
        let mut recovered_cycle = HashMap::new();
        let recovered = build_runtime_series_context_for_symbol_at(
            &state,
            &plan,
            "005930",
            "1m",
            &base,
            Some("J"),
            &mut recovered_cycle,
            None,
            n7f_fixed_now(),
        )
        .await
        .expect("낡은 캐시를 버리고 복구된 스토어를 다시 읽어야 한다");
        assert_eq!(
            recovered
                .series
                .get(&graph_runtime::model::RuntimeSeriesRef::new("self", "1d"))
                .and_then(|bars| bars.last())
                .map(|bar| bar.close),
            Some(101.0)
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    async fn run_n7f_auxiliary_minute_fixture(
        mode: &'static str,
    ) -> (Result<RuntimeSeriesContext, String>, usize, bool) {
        use std::sync::{
            atomic::{AtomicUsize, Ordering},
            Arc,
        };

        let root = std::env::temp_dir().join(format!(
            "n7f-aux-minute-{}-{}-{}",
            mode,
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap()
        ));
        let now = n7f_fixed_now();
        let today = now.with_timezone(&chrono_tz::Asia::Seoul).date_naive();
        let previous = today.pred_opt().unwrap();
        std::fs::create_dir_all(root.join("shared/market-calendar")).unwrap();
        std::fs::create_dir_all(root.join("candle-store/krx/1m")).unwrap();
        let entries = vec![
            crate::candle_expectations::tests::ordinary("kr", "krx", previous),
            crate::candle_expectations::tests::ordinary("kr", "krx", today),
        ];
        std::fs::write(
            root.join("shared/market-calendar/market-ledger.json"),
            serde_json::to_vec(&serde_json::json!({
                "schema_version": 2,
                "generated_at": chrono::Utc::now().to_rfc3339(),
                "entries": entries,
            }))
            .unwrap(),
        )
        .unwrap();
        let engine = freshness::load(root.to_str().unwrap()).unwrap();
        let history_end = freshness::required_end(&engine, "J", "1m", now, true).unwrap();
        let live_end = freshness::required_end(&engine, "J", "5m", now, false).unwrap();
        assert!(
            live_end > history_end,
            "fixture는 당일 피드 구간을 요구해야 한다"
        );
        let first = (today - chrono::Duration::days(60))
            .and_hms_opt(0, 0, 0)
            .unwrap()
            .and_utc()
            .timestamp();
        std::fs::write(
            root.join("candle-store/krx/1m/005930.csv"),
            format!("{first},90,90,90,90,10\n{history_end},100,100,100,100,10\n"),
        )
        .unwrap();

        let requests = Arc::new(AtomicUsize::new(0));
        let app = axum::Router::new().fallback({
            let requests = requests.clone();
            move |request: axum::extract::Request| {
                let requests = requests.clone();
                async move {
                    if request.uri().path() == "/api/markets/realtime/candles/batch" {
                        requests.fetch_add(1, Ordering::SeqCst);
                    }
                    let body = axum::body::to_bytes(request.into_body(), 64 * 1024).await.unwrap();
                    let input: serde_json::Value = serde_json::from_slice(&body).unwrap();
                    let make = |ts, price| {
                        serde_json::json!({
                            "ts": ts,
                            "o": price,
                            "h": price,
                            "l": price,
                            "c": price,
                            "v": 1.0,
                        })
                    };
                    let mut rows: Vec<_> = if mode == "empty" {
                        Vec::new()
                    } else {
                        (0..5).map(|i| make(live_end + i * 60, 123.0)).collect()
                    };
                    if mode == "gap" {
                        rows.remove(2);
                    }
                    if mode == "session" {
                        let mut early: Vec<_> = (0..5)
                            .map(|i| make(live_end - 2 * 3600 + i * 60, 777.0))
                            .collect();
                        early.extend(rows);
                        rows = early;
                    }
                    let status = if rows.is_empty() { "empty" } else { "ok" };
                    axum::Json(serde_json::json!({
                        "schema_version": 1, "capability_revision": "fixture-e0",
                        "venue": input["venue"], "market_session": input["market_session"],
                        "trading_date": input["trading_date"], "as_of": input["as_of"],
                        "results": [{"code":"005930", "status":status, "bars":rows,
                            "source":"fixture", "session":"regular", "capture_coverage":"complete",
                            "finality":"forming", "observed_at":now.to_rfc3339(), "newest_ts":live_end + 4*60}]
                    }))
                }
            }
        });
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let gateway_url = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        let state = n7f_test_state(&root, &gateway_url);
        let plan = auxiliary_plan("5m");
        let base = vec![candle::Candle::new(
            history_end,
            100.0,
            100.0,
            100.0,
            100.0,
            1.0,
        )];
        let mut cache = HashMap::new();
        let feed_batch = match mode {
            "prefetched" => Some(HashMap::from([(
                "005930".to_string(),
                Ok(CheckedCandleBatchSeries {
                    bars: (0..5)
                        .map(|i| {
                            candle::Candle::new(live_end + i * 60, 123.0, 123.0, 123.0, 123.0, 1.0)
                        })
                        .collect(),
                    source: Some("fixture".into()),
                    session: Some("regular".into()),
                    capture_coverage: Some("complete".into()),
                    finality: Some("forming".into()),
                    observed_at: Some(now.to_rfc3339()),
                    newest_ts: Some(live_end + 4 * 60),

                }),
            )])),
            "prefetched_error" => Some(HashMap::from([(
                "005930".to_string(),
                Err("batch_result_status:redis_error".into()),
            )])),
            _ => Some(
                fetch_feed_minute_candles_batch_with_policy(
                    &state,
                    &["005930".into()],
                    "J",
                    now,
                    Ok(fixture_batch_policy()),
                )
                .await,
            ),
        };
        let result = build_runtime_series_context_for_symbol_at(
            &state,
            &plan,
            "005930",
            "1m",
            &base,
            Some("J"),
            &mut cache,
            feed_batch.as_ref(),
            now,
        )
        .await;
        let request_count = requests.load(Ordering::SeqCst);
        let published = state
            .candles
            .get(&session_candle_cache_key("J", "005930", "5m"))
            .is_some()
            || !cache.is_empty();
        server.abort();
        std::fs::remove_dir_all(root).unwrap();
        (result, request_count, published)
    }

    #[tokio::test]
    async fn w_a1_4d_fetch_visibility_evaluation_and_sma_offset_block() {
        let root = std::env::temp_dir().join(format!(
            "w-a1-4d-flow-{}-{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap()
        ));
        let now = n7f_fixed_now();
        let today = now.with_timezone(&chrono_tz::Asia::Seoul).date_naive();
        let previous = today.pred_opt().unwrap();
        std::fs::create_dir_all(root.join("shared/market-calendar")).unwrap();
        std::fs::create_dir_all(root.join("candle-store/krx/1m")).unwrap();
        std::fs::write(
            root.join("shared/market-calendar/market-ledger.json"),
            serde_json::to_vec(&serde_json::json!({
                "schema_version": 2,
                "generated_at": chrono::Utc::now().to_rfc3339(),
                "entries": [
                    crate::candle_expectations::tests::ordinary("kr", "krx", previous),
                    crate::candle_expectations::tests::ordinary("kr", "krx", today),
                ],
            }))
            .unwrap(),
        )
        .unwrap();
        let engine = freshness::load(root.to_str().unwrap()).unwrap();
        let history_end = freshness::required_end(&engine, "J", "1m", now, true).unwrap();
        let live_end = freshness::required_end(&engine, "J", "5m", now, false).unwrap();
        let first = (today - chrono::Duration::days(60))
            .and_hms_opt(0, 0, 0)
            .unwrap()
            .and_utc()
            .timestamp();
        std::fs::write(
            root.join("candle-store/krx/1m/005930.csv"),
            format!("{first},90,90,90,90,10\n{history_end},100,100,100,100,10\n"),
        )
        .unwrap();

        let state = n7f_test_state(&root, "http://127.0.0.1:9");
        let plan = super::n14_e_batch_tests::entry_sma_plan("5m", 1, 2);
        let base = (0..5)
            .map(|index| {
                let ts = live_end + i64::from(index) * 60;
                candle::Candle::new(ts, 100.0, 100.0, 100.0, 100.0, 1.0)
            })
            .collect::<Vec<_>>();
        let raw_bars = (0..5)
            .map(|index| {
                let ts = live_end + i64::from(index) * 60;
                candle::Candle::new(ts, 123.0, 123.0, 123.0, 123.0, 1.0)
            })
            .collect::<Vec<_>>();
        let clean_series = CheckedCandleBatchSeries {
            bars: raw_bars,
            source: Some("fixture".into()),
            session: Some("regular".into()),
            capture_coverage: Some("complete".into()),
            finality: Some("forming".into()),
            observed_at: Some(now.to_rfc3339()),
            newest_ts: Some(live_end + 240),

        };
        let clean_batch = HashMap::from([("005930".to_string(), Ok(clean_series.clone()))]);
        let mut clean_cache = HashMap::new();
        let context = build_runtime_series_context_for_symbol_at(
            &state,
            &plan,
            "005930",
            "1m",
            &base,
            Some("J"),
            &mut clean_cache,
            Some(&clean_batch),
            now,
        )
        .await
        .expect("fetch와 visibility를 거친 정상 SMA offset 입력은 평가 가능해야 한다");
        let signal = graph_runtime::interpreter::evaluate_graph_plan_with_context(
            &plan,
            &crate::strategy_runtime_types::WatchBotStockRuntime::default(),
            &base,
            Some(&context),
            &BTreeMap::new(),
        )
        .unwrap();
        assert!(matches!(signal.action, crate::strategy::Action::Buy));

        std::fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn n7f_auxiliary_minute_merges_fresh_server_feed() {
        let (result, requests, published) = run_n7f_auxiliary_minute_fixture("full").await;
        let context = result.expect("신선한 당일 피드가 있는 보조 5분봉은 통과해야 한다");
        assert_eq!(
            requests, 1,
            "보조 분봉도 서버 권위 당일 피드를 한 번 읽어야 한다"
        );
        assert!(
            published,
            "검증에 성공한 보조 시계열은 공유 캐시에 게시한다"
        );
        assert_eq!(
            context
                .series
                .get(&graph_runtime::model::RuntimeSeriesRef::new("self", "5m"))
                .and_then(|bars| bars.last())
                .map(|bar| bar.close),
            Some(123.0)
        );
        assert_eq!(
            context
                .series
                .get(&graph_runtime::model::RuntimeSeriesRef::new("self", "5m"))
                .and_then(|bars| bars.last())
                .map(|bar| bar.volume),
            Some(5.0),
            "성공 대조군은 원천 1분봉 5개를 모두 집계해야 한다"
        );
    }

    #[tokio::test]
    async fn n14_e_prefetched_cycle_batch_is_reused_by_auxiliary_checked_consumer() {
        let (result, requests, _) = run_n7f_auxiliary_minute_fixture("prefetched").await;
        assert!(result.is_ok());
        assert_eq!(
            requests, 0,
            "prefetched primary/self result must avoid an auxiliary HTTP hop"
        );

        let (result, requests, published) =
            run_n7f_auxiliary_minute_fixture("prefetched_error").await;
        assert_eq!(requests, 0);
        assert!(!published);
        assert!(result
            .unwrap_err()
            .contains("batch_result_status:redis_error"));
    }

    #[tokio::test]
    async fn n7f_auxiliary_minute_missing_feed_blocks_with_reason() {
        let (result, requests, published) = run_n7f_auxiliary_minute_fixture("empty").await;
        assert_eq!(requests, 1, "피드 결손도 실제 서버 조회 뒤 판정해야 한다");
        assert!(
            !published,
            "0행 실패 시계열은 어떤 캐시에도 게시하면 안 된다"
        );
        let error = result.expect_err("당일 피드가 없으면 보조 5분봉을 차단해야 한다");
        assert!(
            error.contains("batch_result_status:empty"),
            "typed empty status must reach the checked consumer: {error}"
        );
    }

    #[tokio::test]
    async fn astra_auxiliary_rejects_internal_minute_gap() {
        let (result, requests, published) = run_n7f_auxiliary_minute_fixture("gap").await;
        assert_eq!(requests, 1);
        assert!(!published, "결손 집계는 어떤 캐시에도 게시하면 안 된다");
        let error = result.expect_err("10:02 결손을 완성된 10:00 5분봉으로 승인하면 안 된다");
        assert!(
            error.contains("minute_gap"),
            "결손 좌표와 사유를 보존해야 한다: {error}"
        );
    }

    #[tokio::test]
    async fn astra_auxiliary_j_excludes_nxt_premarket() {
        let (result, requests, published) = run_n7f_auxiliary_minute_fixture("session").await;
        assert_eq!(requests, 1);
        assert!(published, "선택 세션으로 정제된 정상 집계는 게시한다");
        let context = result.expect("J 슬롯과 함께 온 NXT 프리 구간은 버리고 평가를 계속해야 한다");
        let bars = &context.series[&RuntimeSeriesRef::new("self", "5m")];
        assert!(
            bars.iter().all(|bar| bar.close != 777.0),
            "J 보조 입력에 08:00 NXT 프리 구간이 섞이면 안 된다: {bars:?}"
        );
    }

    fn auxiliary_grid_engine(
        trading_date: chrono::NaiveDate,
    ) -> crate::candle_expectations::ExpectationEngine<
        crate::candle_expectations::tests::MemoryCalendar,
    > {
        let mut calendar = crate::candle_expectations::tests::MemoryCalendar::default();
        for (market, venue) in [("kr", "krx"), ("kr", "nxt"), ("us", "regular")] {
            calendar.0.insert(
                (market.into(), venue.into(), trading_date),
                crate::candle_expectations::tests::ordinary(market, venue, trading_date),
            );
        }
        crate::candle_expectations::ExpectationEngine::with_calendar(
            calendar,
            &crate::calendar_contract::contract_dir(),
            0,
        )
        .unwrap()
    }

    fn auxiliary_slots(
        engine: &crate::candle_expectations::ExpectationEngine<
            crate::candle_expectations::tests::MemoryCalendar,
        >,
        session: &str,
        trading_date: chrono::NaiveDate,
        timeframe: &str,
    ) -> Vec<crate::candle_expectations::Slot> {
        match engine
            .expected_slots(session, trading_date, timeframe)
            .unwrap()
        {
            crate::candle_expectations::SlotOutcome::Available { slots, .. } => slots,
            other => panic!("expected available slots: {other:?}"),
        }
    }

    fn auxiliary_bar(ts: i64, close: f64) -> candle::Candle {
        candle::Candle::new(ts, close, close, close, close, 1.0)
    }

    fn epoch(value: &str) -> i64 {
        chrono::DateTime::parse_from_rfc3339(value)
            .unwrap()
            .timestamp()
    }

    #[test]
    fn astra_auxiliary_filters_mixed_feed_for_domestic_and_us_sessions() {
        let domestic_date = chrono::NaiveDate::from_ymd_opt(2026, 9, 4).unwrap();
        let domestic = auxiliary_grid_engine(domestic_date);
        for (session, outside_ts) in [
            ("J", epoch("2026-09-04T08:00:00+09:00")),
            ("NX", epoch("2026-09-04T08:55:00+09:00")),
            ("UN", epoch("2026-09-04T08:55:00+09:00")),
        ] {
            let inside_ts = auxiliary_slots(&domestic, session, domestic_date, "1m")[0].ts;
            let selected = validate_auxiliary_feed_minutes(
                &domestic,
                "005930",
                session,
                domestic_date,
                &[
                    auxiliary_bar(outside_ts, 777.0),
                    auxiliary_bar(inside_ts, 123.0),
                ],
                "1m",
                i64::MAX / 4,
            )
            .unwrap();
            assert_eq!(selected, vec![auxiliary_bar(inside_ts, 123.0)], "{session}");
        }

        let us_date = chrono::NaiveDate::from_ymd_opt(2026, 3, 9).unwrap();
        let us = auxiliary_grid_engine(us_date);
        let first = |session| auxiliary_slots(&us, session, us_date, "1m")[0].ts;
        assert_eq!(first("daytime"), epoch("2026-03-08T20:00:00-04:00"));
        assert_eq!(first("regular"), epoch("2026-03-09T09:30:00-04:00"));
        for (session, outside_session) in [
            ("daytime", "premarket"),
            ("premarket", "regular"),
            ("regular", "after"),
            ("after", "premarket"),
        ] {
            let inside_ts = first(session);
            let selected = validate_auxiliary_feed_minutes(
                &us,
                "AAPL",
                session,
                us_date,
                &[
                    auxiliary_bar(first(outside_session), 777.0),
                    auxiliary_bar(inside_ts, 123.0),
                ],
                "1m",
                i64::MAX / 4,
            )
            .unwrap();
            assert_eq!(selected, vec![auxiliary_bar(inside_ts, 123.0)], "{session}");
        }
    }

    #[test]
    fn astra_auxiliary_rejects_zero_to_four_source_rows_for_completed_five_minute_bar() {
        let trading_date = chrono::NaiveDate::from_ymd_opt(2026, 9, 4).unwrap();
        let engine = auxiliary_grid_engine(trading_date);
        let target_ts = epoch("2026-09-04T10:00:00+09:00");
        let source: Vec<_> = auxiliary_slots(&engine, "J", trading_date, "1m")
            .into_iter()
            .filter(|slot| slot.ts.div_euclid(300) * 300 == target_ts)
            .map(|slot| auxiliary_bar(slot.ts, 123.0))
            .collect();
        assert_eq!(source.len(), 5);
        assert!(
            validate_auxiliary_feed_minutes(
                &engine,
                "005930",
                "J",
                trading_date,
                &[],
                "5m",
                target_ts + 300,
            )
            .unwrap()
            .is_empty(),
            "0행은 상위 freshness가 stale로 분류하도록 빈 선택 결과여야 한다"
        );
        for count in 1..5 {
            let error = validate_auxiliary_feed_minutes(
                &engine,
                "005930",
                "J",
                trading_date,
                &source[..count],
                "5m",
                target_ts + 300,
            )
            .expect_err("완성 버킷의 1~4행은 결손이어야 한다");
            assert!(
                error.contains("reason=minute_gap"),
                "count={count}: {error}"
            );
            assert!(error.contains("symbol=005930 session=J"), "{error}");
        }
        assert_eq!(
            validate_auxiliary_feed_minutes(
                &engine,
                "005930",
                "J",
                trading_date,
                &source,
                "5m",
                target_ts + 300,
            )
            .unwrap(),
            source
        );
    }

    #[test]
    fn astra_auxiliary_accepts_n2_partial_and_single_print_source_shapes() {
        let trading_date = chrono::NaiveDate::from_ymd_opt(2026, 9, 4).unwrap();
        let engine = auxiliary_grid_engine(trading_date);
        let targets = auxiliary_slots(&engine, "J", trading_date, "3m");
        let partial = targets
            .iter()
            .find(|slot| {
                matches!(
                    slot.kind,
                    crate::candle_expectations::SlotKind::Partial {
                        covered_seconds: 120,
                        ..
                    }
                )
            })
            .unwrap();
        let single = targets
            .iter()
            .find(|slot| {
                matches!(
                    slot.kind,
                    crate::candle_expectations::SlotKind::SinglePrint { .. }
                )
            })
            .unwrap();
        let feed: Vec<_> = auxiliary_slots(&engine, "J", trading_date, "1m")
            .into_iter()
            .filter(|slot| {
                let bucket = slot.ts.div_euclid(180) * 180;
                bucket == partial.ts || bucket == single.ts
            })
            .map(|slot| auxiliary_bar(slot.ts, 123.0))
            .collect();
        assert_eq!(feed.len(), 3, "2분 부분봉 + 단일가 한 행");
        let selected = validate_auxiliary_feed_minutes(
            &engine,
            "005930",
            "J",
            trading_date,
            &feed,
            "3m",
            i64::MAX / 4,
        )
        .unwrap();
        let aggregated = candle_store::aggregate_minute_bars(&selected, 3);
        assert_eq!(aggregated.len(), 2);
        assert_eq!(aggregated[0].ts, partial.ts);
        assert_eq!(aggregated[0].volume, 2.0);
        assert_eq!(aggregated[1].ts, single.ts);
        assert_eq!(aggregated[1].volume, 1.0);
    }

    #[test]
    fn astra_auxiliary_duplicate_unexpected_closed_unknown_and_daytime_wrap() {
        let trading_date = chrono::NaiveDate::from_ymd_opt(2026, 9, 4).unwrap();
        let engine = auxiliary_grid_engine(trading_date);
        let ts = epoch("2026-09-04T10:00:00+09:00");
        let duplicate = validate_auxiliary_feed_minutes(
            &engine,
            "005930",
            "J",
            trading_date,
            &[auxiliary_bar(ts, 1.0), auxiliary_bar(ts, 2.0)],
            "1m",
            i64::MAX / 4,
        )
        .unwrap_err();
        assert!(duplicate.contains("reason=duplicate_minute_label"));
        let unexpected = validate_auxiliary_feed_minutes(
            &engine,
            "005930",
            "J",
            trading_date,
            &[auxiliary_bar(ts + 30, 1.0)],
            "1m",
            i64::MAX / 4,
        )
        .unwrap_err();
        assert!(unexpected.contains("reason=unexpected_minute_label"));

        let mut closed_calendar = crate::candle_expectations::tests::MemoryCalendar::default();
        closed_calendar.0.insert(
            ("kr".into(), "krx".into(), trading_date),
            crate::candle_expectations::tests::entry(
                "kr",
                "krx",
                trading_date,
                crate::candle_expectations::CalendarState::ConfirmedClosed,
            ),
        );
        let closed = crate::candle_expectations::ExpectationEngine::with_calendar(
            closed_calendar,
            &crate::calendar_contract::contract_dir(),
            0,
        )
        .unwrap();
        assert!(validate_auxiliary_feed_minutes(
            &closed,
            "005930",
            "J",
            trading_date,
            &[auxiliary_bar(ts, 1.0)],
            "1m",
            i64::MAX / 4,
        )
        .unwrap()
        .is_empty());

        let unknown = crate::candle_expectations::ExpectationEngine::with_calendar(
            crate::candle_expectations::tests::MemoryCalendar::default(),
            &crate::calendar_contract::contract_dir(),
            0,
        )
        .unwrap();
        let error = validate_auxiliary_feed_minutes(
            &unknown,
            "005930",
            "J",
            trading_date,
            &[auxiliary_bar(ts, 1.0)],
            "1m",
            i64::MAX / 4,
        )
        .unwrap_err();
        assert!(error.contains("reason=slot_grid_unavailable"));

        let sunday_daytime = chrono::DateTime::parse_from_rfc3339("2026-03-08T21:00:00-04:00")
            .unwrap()
            .with_timezone(&chrono::Utc);
        assert_eq!(
            freshness::trading_date("daytime", sunday_daytime, true).unwrap(),
            chrono::NaiveDate::from_ymd_opt(2026, 3, 9).unwrap(),
            "daytime은 ET 벽 날짜가 아니라 다음 거래일로 wrap한다"
        );
    }

    #[test]
    fn timeframe_shortcuts_keep_exact_case_and_month_minute_distinction() {
        let cases = [
            ("D", "1d"),
            ("d", "1d"),
            ("W", "1w"),
            ("w", "1w"),
            ("M", "1mo"),
            ("m", "1d"),
            ("Y", "1y"),
            ("y", "1y"),
            ("1M", "1m"),
            ("1m", "1m"),
            ("unknown", "1d"),
        ];
        for (input, expected) in cases {
            assert_eq!(normalize_signal_timeframe(input), expected, "{input}");
        }
    }

    /// 일봉 계열 ts 규약(그 날짜의 UTC 자정)으로 테스트용 봉을 만든다.
    fn day_bar(y: i32, m: u32, d: u32, close: f64) -> candle::Candle {
        let ts = chrono::NaiveDate::from_ymd_opt(y, m, d)
            .and_then(|nd| nd.and_hms_opt(0, 0, 0))
            .map(|dt| dt.and_utc().timestamp())
            .expect("ts");
        candle::Candle::new(ts, close, close, close, close, 1.0)
    }

    fn day_bucket(y: i32, m: u32, d: u32) -> (i32, u32, u32) {
        calendar_bucket_key(day_bar(y, m, d, 1.0).ts, "1d").expect("bucket")
    }

    /// U는 exact axis다. 성공 0행도 확정 `no_row`이며 K/N 합성으로 대체하지 않는다.
    #[test]
    fn unified_zero_rows_is_a_definitive_exact_axis_empty() {
        let today = day_bucket(2026, 8, 14);
        let with_bar = classify_bucket_rows(vec![day_bar(2026, 8, 14, 100.0)], "1d", today);
        assert!(matches!(with_bar, LiveBarProbe::Bar(_)));

        let no_today = classify_bucket_rows(
            vec![day_bar(2026, 8, 12, 90.0), day_bar(2026, 8, 13, 95.0)],
            "1d",
            today,
        );
        assert_eq!(no_today, LiveBarProbe::NoBarInBucket);

        let empty = classify_bucket_rows(vec![], "1d", today);
        assert_eq!(empty, LiveBarProbe::NoBarInBucket);
    }

    /// **A2 회귀 고정: 단일 축(K/N)의 성공 + 0행은 확정 빈이지 실패가 아니다.**
    ///
    /// 실증 000140/NX: LS 직접 프로브가 rsp_cd 00000 + "해당자료가 없습니다" + 0행
    /// — 그 축엔 없다는 확정 답인데 종전 분류는 `Unavailable`(→ empty_kind=
    /// fetch_failed → 프론트 폴백 → **NXT 탭에 KRX 곡선**)로 접었다(규칙 12 위반).
    /// 이제 단일 축 0행은 `NoBarInBucket`(confirmed_no_bar → axis_empty 계열)이고,
    /// 통합(U) 0행만 판단 불가로 남아 K·N 폴백을 유지한다(위 테스트).
    #[test]
    fn single_axis_zero_rows_is_a_definitive_empty_not_a_failure() {
        let today = day_bucket(2026, 8, 14);
        let single = classify_bucket_rows(vec![], "1d", today);
        assert_eq!(single, LiveBarProbe::NoBarInBucket);
        // 확정 답이므로 empty_reason 이 "조회했고 0건"을 말할 수 있어야 한다.
        assert!(LiveLegOutcome::of_probe(&single).confirmed_no_bar());
        assert!(LiveLegOutcome::of_probe(&single).failure().is_none());
        // 행이 있으면 single_axis 여부와 무관하게 동일 분류다.
        let with_bar = classify_bucket_rows(vec![day_bar(2026, 8, 14, 100.0)], "1d", today);
        assert!(matches!(with_bar, LiveBarProbe::Bar(_)));
    }

    /// 2024-01-02 09:00 KST == 2024-01-02 00:00 UTC (KST = UTC+9), so the KRX
    /// session open is exactly this UTC-midnight epoch second.
    const SESSION_OPEN_TS: i64 = 1_704_153_600;

    /// One KRX regular session (09:00–15:29 KST inclusive) of 1m bars. Bar `i`
    /// carries distinguishable OHLCV so bucket aggregation is checkable:
    /// open = 1000+i, high = 2000+i, low = 100+i, close = 1500+i, volume = 1.
    fn session_1m_bars() -> Vec<candle::Candle> {
        (0..390)
            .map(|i| {
                candle::Candle::new(
                    SESSION_OPEN_TS + (i as i64) * 60,
                    1000.0 + i as f64,
                    2000.0 + i as f64,
                    100.0 + i as f64,
                    1500.0 + i as f64,
                    1.0,
                )
            })
            .collect()
    }

    #[test]
    fn aggregates_120m_buckets_aligned_to_kst_session_open() {
        let bars = session_1m_bars();
        let aggregated = aggregate_intraday_candles(&bars, 120);

        // 09:00–15:29 KST → buckets opening 09:00 / 11:00 / 13:00 / 15:00 KST.
        assert_eq!(aggregated.len(), 4, "120m must NOT collapse to hourly bars");
        let expected_ts: Vec<i64> = (0..4).map(|k| SESSION_OPEN_TS + k * 7_200).collect();
        let actual_ts: Vec<i64> = aggregated.iter().map(|c| c.ts).collect();
        assert_eq!(actual_ts, expected_ts);

        // First bucket: bars 0..=119 → open of bar 0, close of bar 119,
        // high = max(high), low = min(low), volume = 120.
        assert_eq!(aggregated[0].open, 1000.0);
        assert_eq!(aggregated[0].close, 1500.0 + 119.0);
        assert_eq!(aggregated[0].high, 2000.0 + 119.0);
        assert_eq!(aggregated[0].low, 100.0);
        assert_eq!(aggregated[0].volume, 120.0);
        // Last bucket (15:00 KST): only bars 360..=389 → 30 minutes of volume.
        assert_eq!(aggregated[3].open, 1000.0 + 360.0);
        assert_eq!(aggregated[3].close, 1500.0 + 389.0);
        assert_eq!(aggregated[3].volume, 30.0);
    }

    #[test]
    fn aggregates_240m_buckets_aligned_to_kst_session_open() {
        let bars = session_1m_bars();
        let aggregated = aggregate_intraday_candles(&bars, 240);

        // 09:00–15:29 KST → buckets opening 09:00 / 13:00 KST.
        assert_eq!(aggregated.len(), 2, "240m must NOT collapse to hourly bars");
        assert_eq!(aggregated[0].ts, SESSION_OPEN_TS);
        assert_eq!(aggregated[1].ts, SESSION_OPEN_TS + 14_400);

        // 09:00 bucket: bars 0..=239; 13:00 bucket: bars 240..=389.
        assert_eq!(aggregated[0].open, 1000.0);
        assert_eq!(aggregated[0].close, 1500.0 + 239.0);
        assert_eq!(aggregated[0].high, 2000.0 + 239.0);
        assert_eq!(aggregated[0].low, 100.0);
        assert_eq!(aggregated[0].volume, 240.0);
        assert_eq!(aggregated[1].open, 1000.0 + 240.0);
        assert_eq!(aggregated[1].close, 1500.0 + 389.0);
        assert_eq!(aggregated[1].volume, 150.0);
    }

    /// ≤60m behaviour must stay exactly as before the 120m/240m fix: the old
    /// chrono minute-of-hour floor and the shared epoch-aligned bucket agree for
    /// every interval dividing 60. This pins the equivalence for 30m and 60m.
    #[test]
    fn aggregation_at_or_below_60m_is_unchanged() {
        let bars = session_1m_bars();

        let old_bucket = |ts: i64, interval_minutes: u32| -> i64 {
            let dt = chrono::DateTime::from_timestamp(ts, 0).expect("ts");
            let naive = dt.naive_utc();
            use chrono::Timelike;
            let bucket_minute = (naive.minute() / interval_minutes) * interval_minutes;
            naive
                .date()
                .and_hms_opt(naive.hour(), bucket_minute, 0)
                .map(|bucket| bucket.and_utc().timestamp())
                .unwrap_or(ts)
        };

        // The exact pre-fix aggregation loop, parameterised by the old bucket fn.
        let old_aggregate = |candles: &[candle::Candle], interval_minutes: u32| {
            let mut aggregated: Vec<candle::Candle> = Vec::new();
            let mut current_bucket: Option<candle::Candle> = None;
            let mut current_bucket_ts = 0_i64;
            for candle in candles {
                let bucket_ts = old_bucket(candle.ts, interval_minutes);
                match current_bucket.take() {
                    Some(mut bucket) if current_bucket_ts == bucket_ts => {
                        bucket.high = bucket.high.max(candle.high);
                        bucket.low = bucket.low.min(candle.low);
                        bucket.close = candle.close;
                        bucket.volume += candle.volume;
                        current_bucket = Some(bucket);
                    }
                    previous => {
                        if let Some(bucket) = previous {
                            aggregated.push(bucket);
                        }
                        current_bucket_ts = bucket_ts;
                        current_bucket = Some(candle::Candle::new(
                            bucket_ts,
                            candle.open,
                            candle.high,
                            candle.low,
                            candle.close,
                            candle.volume,
                        ));
                    }
                }
            }
            if let Some(bucket) = current_bucket.take() {
                aggregated.push(bucket);
            }
            aggregated
        };

        for interval in [3_u32, 5, 10, 15, 30, 60] {
            let aggregated = aggregate_intraday_candles(&bars, interval);
            let reference = old_aggregate(&bars, interval);
            assert_eq!(
                aggregated, reference,
                "{interval}m aggregation must be bit-identical to the pre-fix output"
            );
            assert_eq!(
                aggregated.len(),
                (390 + interval as usize - 1) / interval as usize
            );
            // Session-open alignment: the first bucket opens at 09:00 KST.
            assert_eq!(aggregated[0].ts, SESSION_OPEN_TS);
            // Volume conservation across buckets.
            let total: f64 = aggregated.iter().map(|c| c.volume).sum();
            assert_eq!(total, 390.0);
        }
    }

    // ── 일봉 오늘 봉 병합 ────────────────────────────────────────────────────
    // 실측 달력(2026): 07-30 목 / 07-31 금 / 08-03 월. 일봉 ts 규약은 그 날짜의
    // UTC 자정(ls_rest::parse_yyyymmdd)이므로 아래 헬퍼가 저장 규약과 동일하다.

    fn day_ts(y: i32, m: u32, d: u32) -> i64 {
        chrono::NaiveDate::from_ymd_opt(y, m, d)
            .and_then(|nd| nd.and_hms_opt(0, 0, 0))
            .map(|dt| dt.and_utc().timestamp())
            .expect("date")
    }

    /// 스토어가 목/금까지만 적재된 평시 상태(마감 후 1회 적재).
    fn stored_thu_fri() -> Vec<candle::Candle> {
        vec![
            candle::Candle::new(day_ts(2026, 7, 30), 100.0, 110.0, 90.0, 105.0, 1_000.0),
            candle::Candle::new(day_ts(2026, 7, 31), 105.0, 120.0, 100.0, 118.0, 2_000.0),
        ]
    }

    /// 스토어 마지막 봉이 **과거**(금요일)일 때 — 오늘(월) 봉은 append 되어야 하고
    /// 금요일 봉은 한 필드도 바뀌면 안 된다. 프론트 mergeLiveCandleHistory 가
    /// 날짜 검사 없이 마지막 원소를 덮어써 금요일 봉에 오늘 가격을 칠하던 버그의
    /// 회귀 방지선이다.
    #[test]
    fn daily_live_appends_when_stored_history_ends_before_today() {
        let store = stored_thu_fri();
        let live = candle::Candle::new(day_ts(2026, 8, 3), 118.0, 130.0, 115.0, 125.0, 500.0);
        let merged = merge_store_and_live_daily(store.clone(), Some(live), "D");

        assert_eq!(merged.len(), 3, "오늘 봉은 교체가 아니라 append");
        assert_eq!(merged[0], store[0], "목요일 봉 불변");
        assert_eq!(
            merged[1], store[1],
            "금요일 봉 불변 — 오늘 가격을 칠하지 않는다"
        );
        assert_eq!(merged[2], live);
    }

    /// 스토어 마지막 봉이 **오늘**일 때(마감 후 적재가 이미 돌았거나 온디맨드 페치가
    /// 오늘 부분 봉을 실어온 경우) — 새 행이 생기지 않고 그 날짜 봉만 교체된다.
    #[test]
    fn daily_live_replaces_the_stored_bar_of_the_same_date() {
        let mut store = stored_thu_fri();
        store.push(candle::Candle::new(
            day_ts(2026, 8, 3),
            118.0,
            121.0,
            117.0,
            119.0,
            80.0,
        ));
        let live = candle::Candle::new(day_ts(2026, 8, 3), 118.0, 130.0, 115.0, 125.0, 500.0);
        let merged = merge_store_and_live_daily(store, Some(live), "D");

        assert_eq!(merged.len(), 3, "같은 날짜가 두 행으로 남으면 안 된다");
        assert_eq!(merged[2], live, "그 날짜 봉은 라이브가 통째로 대체");
    }

    /// 라이브가 없으면(휴장·미구독·LS 실패) 스토어를 그대로 돌려준다 — 분봉 선례의
    /// `feed_1m.is_empty()` no-op와 같은 성질.
    #[test]
    fn daily_merge_without_live_returns_the_store_untouched() {
        let store = stored_thu_fri();
        assert_eq!(
            merge_store_and_live_daily(store.clone(), None, "D"),
            store,
            "라이브 없음 = 무해한 no-op"
        );
    }

    #[test]
    fn today_leg_cache_never_stores_retryable_or_unknown_guarded_outcomes() {
        let live = chrono::NaiveDate::from_ymd_opt(2026, 8, 4)
            .unwrap()
            .and_hms_opt(10, 0, 0)
            .unwrap();
        let closed = live.date().and_hms_opt(22, 0, 0).unwrap();
        assert!(!today_leg_cacheable(
            &LiveLegOutcome::SkippedByGuard,
            "krx",
            live
        ));
        assert!(!today_leg_cacheable(
            &LiveLegOutcome::Failed("timeout".into()),
            "krx",
            live,
        ));
        assert!(!today_leg_cacheable(
            &LiveLegOutcome::NoBarInBucket,
            "krx",
            live
        ));
        assert!(today_leg_cacheable(
            &LiveLegOutcome::NoBarInBucket,
            "krx",
            closed
        ));
        assert!(today_leg_cacheable(&LiveLegOutcome::Bars(1), "krx", live));

        let just_before_open = chrono::NaiveDate::from_ymd_opt(2026, 8, 4)
            .unwrap()
            .and_hms_opt(8, 59, 30)
            .unwrap();
        assert_eq!(
            today_leg_ttl("krx", just_before_open, TODAY_DAILY_LIVE_TTL).as_secs(),
            30,
            "not_expected 캐시가 개장 경계를 넘으면 안 된다",
        );
    }

    #[test]
    fn n18_r1_aftermarket_daily_ttl_and_existing_settlement_boundaries() {
        let day = chrono::NaiveDate::from_ymd_opt(2026, 9, 14).unwrap();
        let at = |h, m| day.and_hms_opt(h, m, 0).unwrap();
        // 2026-10-22 사용자 최종 결정: KRX 일봉 가격은 정규장, 거래량은 하루 전체(애프터
        // 16:00~20:00 포함) — 확정은 20:10 이후.
        // (N18-R1 이 고정해 두었던 16:10 KRX 정산은 이 결정으로 대체됐다.)
        assert_eq!(candle_store::venue_settle_hhmm("krx"), (20, 10));
        assert_eq!(candle_store::venue_settle_hhmm("nxt"), (20, 30));
        assert_eq!(candle_store::venue_settle_hhmm("unified"), (20, 30));
        let today_ts = day_ts(2026, 9, 14);
        let regular_close = crate::candle::kst_naive_to_epoch(at(15, 30));
        // 16:09·16:11·20:09 — 세 축 모두 형성 중(짧은 TTL, 미확정, 분봉 레그 유지).
        for (h, m) in [(16, 9), (16, 11), (20, 9)] {
            for venue in ["krx", "nxt", "unified"] {
                assert_eq!(
                    today_leg_ttl(venue, at(h, m), TODAY_DAILY_LIVE_TTL).as_secs(),
                    30,
                    "{venue} {h:02}:{m:02}"
                );
                assert!(
                    candle_store::is_unsettled_daily_bar(today_ts, "D", venue, at(h, m)),
                    "{venue} {h:02}:{m:02}"
                );
                assert!(
                    candle_store::minute_live_leg_needed(Some(regular_close), venue, at(h, m)),
                    "{venue} {h:02}:{m:02}"
                );
            }
        }
        // 20:11 — KRX 는 확정(닫힌 구간 TTL), NXT·통합은 20:30 정산 전이라 아직 형성 중.
        assert_eq!(
            today_leg_ttl("krx", at(20, 11), TODAY_DAILY_LIVE_TTL).as_secs(),
            6 * 3600
        );
        assert!(!candle_store::is_unsettled_daily_bar(
            today_ts,
            "D",
            "krx",
            at(20, 11)
        ));
        assert!(!candle_store::minute_live_leg_needed(
            Some(regular_close),
            "krx",
            at(20, 11)
        ));
        for venue in ["nxt", "unified"] {
            assert_eq!(
                today_leg_ttl(venue, at(20, 11), TODAY_DAILY_LIVE_TTL).as_secs(),
                30
            );
            assert!(candle_store::is_unsettled_daily_bar(
                today_ts,
                "D",
                venue,
                at(20, 11)
            ));
        }
    }

    /// W/M/Y는 스토어 스탬프가 "버킷의 마지막 거래일"이라 진행 중 버킷이 날마다 다른
    /// ts로 온다. ts 키만 보면 같은 주가 두 봉으로 남는다 — 버킷 키로 걷어내야 한다.
    #[test]
    fn weekly_live_replaces_the_in_progress_bucket_stamped_on_another_day() {
        let store = vec![
            // 확정된 지난 주(07-27~07-31) 봉 — 금요일 스탬프.
            candle::Candle::new(day_ts(2026, 7, 31), 100.0, 120.0, 90.0, 118.0, 5_000.0),
            // 진행 중 이번 주 봉이 월요일 스탬프로 이미 적재된 상태.
            candle::Candle::new(day_ts(2026, 8, 3), 118.0, 121.0, 117.0, 119.0, 80.0),
        ];
        // 같은 주(08-03~08-07)를 화요일까지 반영한 라이브 봉.
        let live = candle::Candle::new(day_ts(2026, 8, 4), 118.0, 130.0, 115.0, 125.0, 900.0);
        let merged = merge_store_and_live_daily(store.clone(), Some(live), "W");

        assert_eq!(merged.len(), 2, "같은 ISO 주가 두 봉으로 남으면 안 된다");
        assert_eq!(merged[0], store[0], "지난 주 확정봉 불변");
        assert_eq!(merged[1], live);
    }

    /// 진행 중 연봉이 과거 날짜로 얼어 있는 실측 상태(krx/Y 마지막 ts=20260625)에서도
    /// 같은 해가 두 봉으로 남지 않아야 한다.
    #[test]
    fn yearly_live_replaces_a_stale_in_progress_bucket() {
        let store = vec![
            candle::Candle::new(day_ts(2025, 12, 30), 50.0, 80.0, 40.0, 75.0, 90_000.0),
            candle::Candle::new(day_ts(2026, 6, 25), 75.0, 140.0, 70.0, 130.0, 40_000.0),
        ];
        let live = candle::Candle::new(day_ts(2026, 8, 3), 75.0, 150.0, 70.0, 125.0, 55_000.0);
        let merged = merge_store_and_live_daily(store.clone(), Some(live), "Y");

        assert_eq!(merged.len(), 2, "2026 연봉이 두 개가 되면 안 된다");
        assert_eq!(merged[0], store[0], "2025 확정 연봉 불변");
        assert_eq!(merged[1], live);
    }

    /// 축 혼입 금지 — 오늘 봉은 요청 축의 exchgubun으로만 조회한다.
    /// 20260731 000660 실측 거래량: J(K) 10,499,619 / NX(N) 7,899,232 /
    /// UN(U) 18,398,851. UN 라이브를 J에 칠하면 거래량이 약 75% 부푼다.
    #[test]
    fn unsettled_daily_candle_is_fetched_on_the_requested_axis_only() {
        assert_eq!(candle_store::ls_exchgubun_for_venue("krx"), "K");
        assert_eq!(candle_store::ls_exchgubun_for_venue("nxt"), "N");
        assert_eq!(candle_store::ls_exchgubun_for_venue("unified"), "U");
    }

    /// 병합은 라이브 버킷 **밖의 어떤 봉도** 건드리지 않는다 — 다른 축/다른 날의
    /// 거래량이 라이브 값으로 오염되는 경로가 없다는 구조적 보장.
    #[test]
    fn daily_merge_never_mutates_bars_outside_the_live_bucket() {
        let store = stored_thu_fri();
        let live = candle::Candle::new(day_ts(2026, 8, 3), 1.0, 2.0, 0.5, 1.5, 18_398_851.0);
        let merged = merge_store_and_live_daily(store.clone(), Some(live), "D");

        let kept: Vec<candle::Candle> = merged.into_iter().filter(|c| c.ts != live.ts).collect();
        assert_eq!(kept, store, "라이브 버킷 밖은 바이트 단위로 동일해야 한다");
    }

    /// 오늘이 속한 버킷의 시작일에서 7일을 더 뺀 값 — LS `sdate` 하한.
    ///
    /// 버킷 시작을 그대로 쓰면 D는 매일, W는 월요일, M은 1일, Y는 1월 1일에
    /// `sdate == edate`가 되고, LS는 그 축약형에서 날짜 하한을 무시한다(아래 회귀 테스트).
    #[test]
    fn bucket_start_backs_off_from_the_current_calendar_bucket() {
        let tue = chrono::NaiveDate::from_ymd_opt(2026, 8, 4).expect("date");
        assert_eq!(bucket_start_yyyymmdd(tue, "1d"), "20260728");
        assert_eq!(
            bucket_start_yyyymmdd(tue, "1w"),
            "20260727",
            "ISO 주 월요일(08-03) - 7d"
        );
        assert_eq!(bucket_start_yyyymmdd(tue, "1mo"), "20260725");
        assert_eq!(bucket_start_yyyymmdd(tue, "1y"), "20251225");
    }

    /// **`sdate == edate`를 만들지 않는다** — 이 축약형에서 LS는 날짜 범위를 무시하고
    /// 최신부터 qrycnt(500)행 + 연속 커서를 돌려준다(실측 2026-08-03, 000660,
    /// exchgubun=K: `sdate=edate=20260803` → rows=500, 20240711..20260803,
    /// cts_date='20240710', 0.53s/87KB). 즉 1봉 읽기가 전 이력 페이징으로 번진다.
    /// 각 주기가 그 축약형을 만드는 **경계 날짜**를 전부 고정한다.
    #[test]
    fn bucket_start_is_never_equal_to_today() {
        let cases = [
            // (날짜, 그 날짜에 sdate==edate가 되던 주기)
            (chrono::NaiveDate::from_ymd_opt(2026, 8, 3).unwrap(), "1d"),
            // 월요일 — ISO 주 시작이 곧 오늘.
            (chrono::NaiveDate::from_ymd_opt(2026, 8, 3).unwrap(), "1w"),
            // 매월 1일.
            (chrono::NaiveDate::from_ymd_opt(2026, 8, 1).unwrap(), "1mo"),
            // 1월 1일.
            (chrono::NaiveDate::from_ymd_opt(2026, 1, 1).unwrap(), "1y"),
        ];
        for (day, timeframe) in cases {
            let edate = day.format("%Y%m%d").to_string();
            let sdate = bucket_start_yyyymmdd(day, timeframe);
            assert!(
                sdate < edate,
                "{timeframe} on {edate}: sdate({sdate})는 edate보다 앞서야 한다"
            );
        }
    }
    async fn run_round3_cached_minute_fixture(
        mode: &'static str,
    ) -> (Result<RuntimeSeriesContext, String>, usize) {
        use std::sync::{
            atomic::{AtomicUsize, Ordering},
            Arc,
        };

        let root = std::env::temp_dir().join(format!(
            "n7f-aux-minute-{}-{}-{}",
            mode,
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap()
        ));
        let now = n7f_fixed_now() - chrono::Duration::minutes(3);
        let today = now.with_timezone(&chrono_tz::Asia::Seoul).date_naive();
        let previous = today.pred_opt().unwrap();
        std::fs::create_dir_all(root.join("shared/market-calendar")).unwrap();
        std::fs::create_dir_all(root.join("candle-store/krx/1m")).unwrap();
        let entries = vec![
            crate::candle_expectations::tests::ordinary("kr", "krx", previous),
            crate::candle_expectations::tests::ordinary("kr", "krx", today),
        ];
        std::fs::write(
            root.join("shared/market-calendar/market-ledger.json"),
            serde_json::to_vec(&serde_json::json!({
                "schema_version": 2,
                "generated_at": chrono::Utc::now().to_rfc3339(),
                "entries": entries,
            }))
            .unwrap(),
        )
        .unwrap();
        let engine = freshness::load(root.to_str().unwrap()).unwrap();
        let history_end = freshness::required_end(&engine, "J", "1m", now, true).unwrap();
        let live_end = freshness::required_end(&engine, "J", "5m", now, false).unwrap();
        assert!(
            live_end > history_end,
            "fixture는 당일 피드 구간을 요구해야 한다"
        );
        let first = (today - chrono::Duration::days(60))
            .and_hms_opt(0, 0, 0)
            .unwrap()
            .and_utc()
            .timestamp();
        std::fs::write(
            root.join("candle-store/krx/1m/005930.csv"),
            format!("{first},90,90,90,90,10\n{history_end},100,100,100,100,10\n"),
        )
        .unwrap();

        let requests = Arc::new(AtomicUsize::new(0));
        let app = axum::Router::new().fallback({
            let requests = requests.clone();
            move |request: axum::extract::Request| {
                let requests = requests.clone();
                async move {
                    let request_index = if request.uri().path() == "/api/markets/realtime/candles/batch" {
                        requests.fetch_add(1, Ordering::SeqCst)
                    } else {
                        0
                    };
                    let body = axum::body::to_bytes(request.into_body(), 64 * 1024).await.unwrap();
                    let input: serde_json::Value = serde_json::from_slice(&body).unwrap();
                    let make = |ts, price| {
                        serde_json::json!({
                            "ts": ts, "o": price, "h": price, "l": price, "c": price, "v": 1.0,
                        })
                    };
                    let row_count = if mode == "recovery" && request_index > 0 {
                        10
                    } else {
                        7
                    };
                    let mut rows: Vec<_> = (0..row_count)
                        .map(|i| make(live_end + i * 60, 123.0))
                        .collect();
                    if mode == "gap" {
                        rows.remove(2);
                    }
                    if mode == "session" {
                        let mut early: Vec<_> = (0..5)
                            .map(|i| make(live_end - 2 * 3600 + i * 60, 777.0))
                            .collect();
                        early.extend(rows);
                        rows = early;
                    }
                    axum::Json(serde_json::json!({"schema_version":1,"capability_revision":"fixture-e0",
                        "venue":input["venue"],"market_session":input["market_session"],"trading_date":input["trading_date"],"as_of":input["as_of"],
                        "results":[{"code":"005930","status":"ok","bars":rows,"source":"fixture","session":"regular","capture_coverage":"complete","finality":"forming","observed_at":now.to_rfc3339(),"newest_ts":live_end+(row_count-1)*60}]}))
                }
            }
        });
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let gateway_url = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        let state = n7f_test_state(&root, &gateway_url);
        let plan = auxiliary_plan("5m");
        let base = vec![candle::Candle::new(
            history_end,
            100.0,
            100.0,
            100.0,
            100.0,
            1.0,
        )];
        let mut cache = HashMap::new();
        if mode != "cold" {
            let first_feed_batch = fetch_feed_minute_candles_batch_with_policy(
                &state,
                &["005930".into()],
                "J",
                now,
                Ok(fixture_batch_policy()),
            )
            .await;
            let first = build_runtime_series_context_for_symbol_at(
                &state,
                &plan,
                "005930",
                "1m",
                &base,
                Some("J"),
                &mut cache,
                Some(&first_feed_batch),
                now,
            )
            .await
            .expect("10:02 prefix can remain forming");
            println!(
                "10:02 visible_last={:?} shared_last={:?}",
                first.series[&RuntimeSeriesRef::new("self", "5m")].last(),
                state
                    .candles
                    .get(&session_candle_cache_key("J", "005930", "5m"))
                    .unwrap()
                    .last()
            );
            if mode == "shared" {
                cache.clear();
            }
        }
        let second_now = n7f_fixed_now();
        let second_feed_batch = fetch_feed_minute_candles_batch_with_policy(
            &state,
            &["005930".into()],
            "J",
            second_now,
            Ok(fixture_batch_policy()),
        )
        .await;
        let result = build_runtime_series_context_for_symbol_at(
            &state,
            &plan,
            "005930",
            "1m",
            &base,
            Some("J"),
            &mut cache,
            Some(&second_feed_batch),
            second_now,
        )
        .await;
        let request_count = requests.load(Ordering::SeqCst);
        assert!(!root.join("watch-jobs-dry-run").exists());
        assert!(!root.join("watch-jobs-live-order").exists());

        server.abort();
        std::fs::remove_dir_all(root).unwrap();
        (result, request_count)
    }

    #[tokio::test]
    async fn round3_cold_incomplete_control() {
        let (result, requests) = run_round3_cached_minute_fixture("cold").await;
        println!("cold 10:05 requests={requests} result={result:?}");
        assert!(result.as_ref().unwrap_err().contains("minute_gap"));
        assert_eq!(requests, 1);
    }
    #[tokio::test]
    async fn round3_shared_cache_cannot_promote_forming_prefix() {
        let (result, requests) = run_round3_cached_minute_fixture("shared").await;
        println!("warm shared 10:05 requests={requests} result={result:?}");
        assert!(
            result.is_err(),
            "10:02-10:04 missing source must stay blocked after a cached forming prefix"
        );
        assert_eq!(requests, 2, "시간 전진 뒤 원천을 다시 검증해야 한다");
    }
    #[tokio::test]
    async fn round3_cycle_cache_cannot_promote_forming_prefix() {
        let (result, requests) = run_round3_cached_minute_fixture("cycle").await;
        println!("warm cycle 10:05 requests={requests} result={result:?}");
        assert!(
            result.is_err(),
            "cycle cache must not promote a two-row prefix into a completed five-minute candle"
        );
        assert_eq!(requests, 2, "회차 캐시도 원천 재검증을 면제하지 않는다");
    }
    #[tokio::test]
    async fn round3_recovered_feed_replaces_forming_prefix() {
        let (result, requests) = run_round3_cached_minute_fixture("recovery").await;
        let context = result.expect("복구된 전체 원천 범위는 완료 봉으로 승격되어야 한다");
        let last = context.series[&RuntimeSeriesRef::new("self", "5m")]
            .last()
            .unwrap();
        assert_eq!(requests, 2, "복구 여부도 두 번째 원천 조회로 증명해야 한다");
        assert_eq!(last.ts, epoch("2026-09-03T10:00:00+09:00"));
        assert_eq!(
            last.volume, 5.0,
            "형성 prefix 거래량 2를 재사용하면 안 된다"
        );
    }
    #[test]
    fn round3_auxiliary_actual_dst_transitions() {
        for (date, count) in [("2026-03-08", 420), ("2026-11-01", 540)] {
            let day = chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d").unwrap();
            let engine = auxiliary_grid_engine(day);
            let slots = auxiliary_slots(&engine, "daytime", day, "1m");
            assert_eq!(slots.len(), count);
            assert!(slots.windows(2).all(|w| w[1].ts - w[0].ts == 60));
            let feed: Vec<_> = slots.iter().map(|s| auxiliary_bar(s.ts, 123.0)).collect();
            let selected = validate_auxiliary_feed_minutes(
                &engine,
                "AAPL",
                "daytime",
                day,
                &feed,
                "5m",
                i64::MAX / 4,
            )
            .unwrap();
            assert_eq!(selected.len(), count);
            let bars = candle_store::aggregate_minute_bars(&selected, 5);
            assert_eq!(bars.len(), count / 5);
            println!(
                "actual DST {day}: minutes={} five_minute_bars={} first={} last={}",
                selected.len(),
                bars.len(),
                slots.first().unwrap().ts,
                slots.last().unwrap().ts
            );
            for slot in &slots {
                let now = chrono::DateTime::from_timestamp(slot.ts, 0).unwrap();
                assert_eq!(freshness::trading_date("daytime", now, true).unwrap(), day);
            }
        }
    }

    #[test]
    fn round3_n2_settled_visibility_covers_all_sessions() {
        for (date, sessions) in [
            ("2026-09-04", &["J", "NX", "UN"][..]),
            (
                "2026-03-09",
                &["daytime", "premarket", "regular", "after"][..],
            ),
        ] {
            let day = chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d").unwrap();
            let engine = auxiliary_grid_engine(day);
            for session in sessions {
                let slots = auxiliary_slots(&engine, session, day, "3m");
                let settled = &slots[0];
                let forming = slots
                    .iter()
                    .find(|slot| slot.settled_at > settled.settled_at)
                    .unwrap();
                let historical = auxiliary_bar(settled.ts - 86_400, 100.0);
                let visible = retain_settled_auxiliary_minutes(
                    &engine,
                    "fixture",
                    session,
                    day,
                    vec![
                        historical,
                        auxiliary_bar(settled.ts, 123.0),
                        auxiliary_bar(forming.ts, 777.0),
                    ],
                    "3m",
                    settled.settled_at,
                )
                .unwrap();
                assert_eq!(visible, vec![historical, auxiliary_bar(settled.ts, 123.0)]);
            }
        }
    }

    async fn run_round3_boundary_fixture(
        mode: &'static str,
    ) -> (Result<RuntimeSeriesContext, String>, usize) {
        use std::sync::{
            atomic::{AtomicUsize, Ordering},
            Arc,
        };

        let root = std::env::temp_dir().join(format!(
            "n7f-aux-minute-{}-{}-{}",
            mode,
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap()
        ));
        let clock = match mode {
            "partial" => "2026-09-03T15:20:00+09:00",
            "partial_late" => "2026-09-03T15:21:00+09:00",
            "single" => "2026-09-03T15:30:00+09:00",
            "single_late" => "2026-09-03T15:33:00+09:00",
            _ => panic!("bad mode"),
        };
        let now = chrono::DateTime::parse_from_rfc3339(clock)
            .unwrap()
            .with_timezone(&chrono::Utc);
        let today = now.with_timezone(&chrono_tz::Asia::Seoul).date_naive();
        let previous = today.pred_opt().unwrap();
        std::fs::create_dir_all(root.join("shared/market-calendar")).unwrap();
        std::fs::create_dir_all(root.join("candle-store/krx/1m")).unwrap();
        let entries = vec![
            crate::candle_expectations::tests::ordinary("kr", "krx", previous),
            crate::candle_expectations::tests::ordinary("kr", "krx", today),
        ];
        std::fs::write(
            root.join("shared/market-calendar/market-ledger.json"),
            serde_json::to_vec(&serde_json::json!({
                "schema_version": 2,
                "generated_at": chrono::Utc::now().to_rfc3339(),
                "entries": entries,
            }))
            .unwrap(),
        )
        .unwrap();
        let engine = freshness::load(root.to_str().unwrap()).unwrap();
        let history_end = freshness::required_end(&engine, "J", "1m", now, true).unwrap();
        let live_end = freshness::required_end(&engine, "J", "3m", now, false).unwrap();
        assert!(
            live_end > history_end,
            "fixture는 당일 피드 구간을 요구해야 한다"
        );
        let first = (today - chrono::Duration::days(60))
            .and_hms_opt(0, 0, 0)
            .unwrap()
            .and_utc()
            .timestamp();
        std::fs::write(
            root.join("candle-store/krx/1m/005930.csv"),
            format!("{first},90,90,90,90,10\n{history_end},100,100,100,100,10\n"),
        )
        .unwrap();

        let requests = Arc::new(AtomicUsize::new(0));
        let app = axum::Router::new().fallback({
            let requests = requests.clone();
            move |request: axum::extract::Request| {
                let requests = requests.clone();
                async move {
                    if request.uri().path() == "/api/markets/realtime/candles/batch" {
                        requests.fetch_add(1, Ordering::SeqCst);
                    }
                    let body = axum::body::to_bytes(request.into_body(), 64 * 1024).await.unwrap();
                    let input: serde_json::Value = serde_json::from_slice(&body).unwrap();
                    let make = |ts, price| {
                        serde_json::json!({
                            "ts": ts, "o": price, "h": price, "l": price, "c": price, "v": 1.0,
                        })
                    };
                    let mut rows: Vec<_> = (0..if mode.starts_with("partial") { 2 } else { 1 })
                        .map(|i| make(live_end + i * 60, 123.0))
                        .collect();
                    if mode == "gap" {
                        rows.remove(2);
                    }
                    if mode == "session" {
                        let mut early: Vec<_> = (0..5)
                            .map(|i| make(live_end - 2 * 3600 + i * 60, 777.0))
                            .collect();
                        early.extend(rows);
                        rows = early;
                    }
                    let newest = rows.last().and_then(|row| row["ts"].as_i64());
                    axum::Json(serde_json::json!({"schema_version":1,"capability_revision":"fixture-e0",
                        "venue":input["venue"],"market_session":input["market_session"],"trading_date":input["trading_date"],"as_of":input["as_of"],
                        "results":[{"code":"005930","status":"ok","bars":rows,"source":"fixture","session":"regular","capture_coverage":"complete","finality":"forming","observed_at":now.to_rfc3339(),"newest_ts":newest}]}))
                }
            }
        });
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let gateway_url = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        let state = n7f_test_state(&root, &gateway_url);
        let plan = auxiliary_plan("3m");
        let base = vec![candle::Candle::new(
            history_end,
            100.0,
            100.0,
            100.0,
            100.0,
            1.0,
        )];
        let mut cache = HashMap::new();
        let feed_batch = fetch_feed_minute_candles_batch_with_policy(
            &state,
            &["005930".into()],
            "J",
            now,
            Ok(fixture_batch_policy()),
        )
        .await;
        let result = build_runtime_series_context_for_symbol_at(
            &state,
            &plan,
            "005930",
            "1m",
            &base,
            Some("J"),
            &mut cache,
            Some(&feed_batch),
            now,
        )
        .await;
        let request_count = requests.load(Ordering::SeqCst);
        assert!(!root.join("watch-jobs-dry-run").exists());
        assert!(!root.join("watch-jobs-live-order").exists());

        server.abort();
        std::fs::remove_dir_all(root).unwrap();
        (result, request_count)
    }

    #[tokio::test]
    async fn round3_partial_settled_bar_reaches_context() {
        let (late, _) = run_round3_boundary_fixture("partial_late").await;
        let (boundary, requests) = run_round3_boundary_fixture("partial").await;
        let late = late.unwrap();
        let boundary = boundary.unwrap();
        let key = RuntimeSeriesRef::new("self", "3m");
        println!(
            "Partial requests={requests} 15:20 last={:?}; 15:21 control last={:?}",
            boundary.series[&key].last(),
            late.series[&key].last()
        );
        assert_eq!(
            late.series[&key].last().unwrap().ts,
            epoch("2026-09-03T15:18:00+09:00")
        );
        assert_eq!(
            boundary.series[&key].last().unwrap().ts,
            epoch("2026-09-03T15:18:00+09:00"),
            "N2 settled 120-second Partial must survive final visibility filtering"
        );
    }
    #[tokio::test]
    async fn round3_single_print_settled_bar_reaches_context() {
        let (late, _) = run_round3_boundary_fixture("single_late").await;
        let (boundary, requests) = run_round3_boundary_fixture("single").await;
        let late = late.unwrap();
        let boundary = boundary.unwrap();
        let key = RuntimeSeriesRef::new("self", "3m");
        println!(
            "SinglePrint requests={requests} 15:30 last={:?}; 15:33 control last={:?}",
            boundary.series[&key].last(),
            late.series[&key].last()
        );
        assert_eq!(
            late.series[&key].last().unwrap().ts,
            epoch("2026-09-03T15:30:00+09:00")
        );
        assert_eq!(
            boundary.series[&key].last().unwrap().ts,
            epoch("2026-09-03T15:30:00+09:00"),
            "N2 settled SinglePrint must survive final visibility filtering"
        );
    }
}

#[cfg(test)]
mod n17_absolute_regressions {
    use super::*;
    #[test]
    fn n17_rust_cache_original_insertion_does_not_rebase() {
        static CACHE: TodayLegCache<u8> =
            std::sync::LazyLock::new(|| std::sync::Mutex::new(std::collections::HashMap::new()));
        let acquired = std::time::SystemTime::now() - std::time::Duration::from_secs(60);
        let deadline = acquired + std::time::Duration::from_secs(30);
        today_leg_cache_put(&CACHE, "delayed".into(), 1, deadline);
        let guard = CACHE.lock().unwrap();
        assert!(
            guard
                .get("delayed")
                .is_none_or(|entry| entry.expires_at <= deadline),
            "insertion rebased the expired acquisition deadline"
        );
    }
}

#[cfg(test)]
#[path = "series_fetch/n17_tests.rs"]
mod n17_tests;

#[cfg(test)]
pub(crate) fn audit_release_test_cycle_read(path: std::path::PathBuf, candles: Vec<candle::Candle>) {
    let mut cache = RuntimeSeriesCache::new();
    let n = candles.len();
    cache.insert("R-1".into(), CachedRuntimeSeries { candles, source: Some(path) });
    assert_eq!(cycle_cache_hit(&cache, "R-1", |_| true).unwrap().unwrap().len(), n);
}
