//! Multi-series / multi-timeframe historical loader for graph backtests.
//!
//! The live graph runtime (watch-bot) evaluates strategies like
//! `kospi_daily_breakout_15m_scale_in` against a `RuntimeSeriesContext` — a base
//! timeframe series plus every *other* (target, timeframe) the plan references
//! (e.g. a KOSPI 일봉 regime + the stock's own 일봉 정배열 alongside a 15분 base).
//! This module builds the same context from the **persistent candle store** (self
//! series at any timeframe) plus pre-loaded index series, so the graph runtime can
//! be replayed deterministically over history — no LEAN codegen involved.
//!
//! Base bars are the finest series the plan steps over (e.g. 15분); coarser series
//! (일봉+) are read with full lookback so their indicators (MA20 …) have enough
//! history, then `align_series_to_base` forward-fills them onto the base timeline.
//! N13-F1 requires the base, benchmark, and auxiliary series to share the same
//! proven historical snapshot before any raw store conversion is admitted.
//!
//! **Intraday-vs-daily visibility**: a completed 일봉 must not be visible to the
//! *same day's* intraday bars (that would leak the day's close). When the base is
//! intraday, daily series bars are shifted past the KRX close so an intraday bar
//! on day D aligns to day D-1's completed daily bar (conservative, no lookahead).
//! Period bases and operands share the non-calendar calculation clock, so the
//! final daily bar can see a period at its last date close without a one-day delay.

use std::collections::HashMap;

use chrono::NaiveDate;

use crate::candle::Candle;
use crate::graph_runtime::model::{
    collect_indicator_series_refs, collect_runtime_benchmark_requests, normalize_series_timeframe,
    resolve_runtime_benchmark_target, RuntimeBenchmarkMarket,
    RuntimeBenchmarkSeries, RuntimeGraphPlan, RuntimeSeriesContext, RuntimeSeriesRef,
};

use super::RunRequest;
#[cfg(test)]
use crate::graph_runtime::model::RuntimeBenchmarkRequest;
use crate::c1_preparation::preparation::{self, PrerollDiagnostic};

/// Existing post-session offset for a domestic daily series read into an
/// intraday base. candle_store daily `ts` is UTC-midnight of the date; intraday `ts`
/// is a true UTC epoch, so KRX 09:00~15:30 KST lands at date+0h~date+6.5h. Shifting
/// the daily bar to date+16h keeps it invisible to that day's intraday bars while
/// still landing before the next session's 09:00 (= date+24h) — so a 15분 bar on day
/// D aligns to day D-1's 일봉.
///
/// LEAN 쪽도 **같은 16시간**을 쓴다(`generator.DAILY_VISIBILITY_SHIFT_EXPR`).
/// 두 엔진이 다른 경계를 쓰면 같은 전략이 다른 날 진입한다.
#[cfg(test)]
const DAILY_VISIBILITY_SHIFT_SECS: i64 = 16 * 3600;

pub struct GraphSeriesData {
    /// Base-timeframe bars per symbol (what the backtest steps over), window-bounded.
    pub base_by_symbol: HashMap<String, Vec<Candle>>,
    /// Per-symbol external series context for the graph runtime.
    pub context_by_symbol: HashMap<String, RuntimeSeriesContext>,
    pub preroll_diagnostics: Vec<PrerollDiagnostic>,
    /// Data-availability notices surfaced with the result (e.g. partial KIS flow coverage).
    pub data_warnings: Vec<String>,
}

#[derive(Debug)]
enum BenchmarkOperandError { Unavailable(String), Read(String) }
impl std::fmt::Display for BenchmarkOperandError {
    fn fmt(&self,f:&mut std::fmt::Formatter<'_>)->std::fmt::Result {
        f.write_str(match self {Self::Unavailable(message)|Self::Read(message)=>message})
    }
}

fn load_benchmark_operand(
    cache: &crate::historical_reader::HistoricalCandleCache, data_root: &str,
    market: &str, timeframe: &str, target: &str, minimum_bars: usize,
) -> Result<Vec<Candle>, BenchmarkOperandError> {
    let rows=crate::benchmark_store::read_optional(cache,data_root,market,timeframe,target)
        .map_err(BenchmarkOperandError::Read)?;
    // Minute index files may hold off-session flat repeats: strategy beta/alpha
    // sees only the regular session through the shared index_minute_session predicate.
    let rows = if crate::index_minute_session::timeframe_minutes(timeframe).is_some() {
        crate::index_minute_session::filter_regular_index_minute_bars(Some(data_root), market, timeframe, rows)
    } else {
        rows
    };
    if rows.len()<minimum_bars {
        return Err(BenchmarkOperandError::Unavailable(format!(
            "SERIES_INPUT_UNAVAILABLE: backtest benchmark {target}@{timeframe} store 봉이 {}/{}개라 준비되지 않았습니다",
            rows.len(),minimum_bars)));
    }
    Ok(rows)
}

fn norm_ymd(input: &str) -> String {
    input.replace('-', "")
}

fn day_bound_ts(ymd: &str, end: bool) -> i64 {
    let (h, m, s) = if end { (23, 59, 59) } else { (0, 0, 0) };
    // 조회 경계는 **KST 하루**다. 저장 ts 가 절대 시각이므로 경계도 같은
    // 기준이어야 그날 장중 봉(09:00~15:30)이 온전히 들어온다.
    NaiveDate::parse_from_str(&norm_ymd(ymd), "%Y%m%d")
        .ok()
        .and_then(|d| d.and_hms_opt(h, m, s))
        .map(crate::candle_time::kst_naive_to_epoch)
        .unwrap_or(0)
}

#[cfg(test)]
fn in_range(candles: Vec<Candle>, start_ts: i64, end_ts: i64) -> Vec<Candle> {
    let mut out: Vec<Candle> = candles
        .into_iter()
        .filter(|c| c.ts >= start_ts && c.ts <= end_ts)
        .collect();
    out.sort_by_key(|c| c.ts);
    out.dedup_by_key(|c| c.ts);
    out
}

/// Keep only bars up to `end_ts` (full lookback for indicator warm-up), sorted.
fn up_to(candles: Vec<Candle>, end_ts: i64) -> Vec<Candle> {
    let mut out: Vec<Candle> = candles.into_iter().filter(|c| c.ts <= end_ts).collect();
    out.sort_by_key(|c| c.ts);
    out.dedup_by_key(|c| c.ts);
    out
}

fn request_time_bounds(req: &RunRequest, _is_us: bool, _base_is_intraday: bool) -> (i64, i64) {
    (
        super::data_loader::request_start_bound_ts(req)
            .unwrap_or_else(|_| day_bound_ts(&req.start_date, false)),
        super::data_loader::request_end_bound_ts(req)
            .unwrap_or_else(|_| day_bound_ts(&req.end_date, true)),
    )
}

/// Latest source timestamp that a historical beta/alpha evaluation can see.
/// The async caller uses it to refresh the LS-only benchmark store before this
/// synchronous loader builds the exact timestamp intersection.
#[cfg(test)]
pub fn required_benchmark_through_ts(
    data_root: &str,
    req: &RunRequest,
    plan: &RuntimeGraphPlan,
    symbol: &str,
    request: &RuntimeBenchmarkRequest,
    index_series: &HashMap<RuntimeSeriesRef, Vec<Candle>>,
) -> Result<Option<i64>, String> {
    super::validate_series_targets(plan, &req.interval, req.market_label())?;
    let proven = super::data_loader::ProvenHistoricalLoader::capture(
        data_root,
        req,
        &crate::historical_reader::HistoricalCandleCache::new(),
    )?;
    let market = crate::series_fetch::benchmark_market_for_symbol(data_root, symbol)?;
    let is_us = market == RuntimeBenchmarkMarket::Us;
    let base_tf = normalize_series_timeframe(&req.interval, "1d");
    let base_is_intraday = req
        .candle_interval()
        .map(|interval| interval.is_intraday())
        .unwrap_or(false);
    let (_, end_ts) = request_time_bounds(req, is_us, base_is_intraday);
    let source_ref = plan
        .nodes
        .get(&request.node_id)
        .map(|node| crate::graph_runtime::model::node_series_ref(node, &base_tf))
        .unwrap_or_else(|| RuntimeSeriesRef::new("self", &base_tf));
    let other_equity = super::is_equity_series_target(&source_ref.target, req.market_label());
    let source_symbol = if other_equity { source_ref.target.as_str() } else { symbol };
    let source = if source_ref.target == "self" || other_equity {
        proven.equity(data_root, source_symbol, &source_ref.timeframe, None, None)?
    } else {
        index_operand(&proven, &source_ref, index_series, false)?
    };
    Ok(source
        .into_iter()
        .filter(|candle| candle.ts <= end_ts)
        // The refresh consumer compares canonical store labels, not replay
        // instants. Select by settlement first, then return the bucket label.
        .map(|candle| {
            if matches!(source_ref.timeframe.as_str(), "1w" | "1mo" | "1y") {
                super::data_loader::domestic_visibility_label(&source_ref.timeframe, candle.ts)
            } else {
                candle.ts
            }
        })
        .max())
}

fn index_operand(
    proven: &super::data_loader::ProvenHistoricalLoader,
    series_ref: &RuntimeSeriesRef,
    index_series: &HashMap<RuntimeSeriesRef, Vec<Candle>>,
    optional: bool,
) -> Result<Vec<Candle>, String> {
    let raw = match index_series.get(series_ref).cloned().filter(|c| !c.is_empty()) {
        Some(rows)=>rows,None if optional=>vec![],
        None=>return Err(format!("SERIES_INPUT_UNAVAILABLE: {}@{}",series_ref.target,series_ref.timeframe)),
    };
    let market = crate::series_fetch::index_target_spec(&series_ref.target).map(|spec| spec.market).unwrap_or("us");
    proven.period_visibility(market, &series_ref.timeframe, raw)
}

/// True when a timeframe is daily-or-coarser (`1d`/`1w`/`1mo`/`1y`).
fn is_daily_or_coarser(tf: &str) -> bool {
    matches!(tf, "1d" | "1w" | "1mo" | "1y")
}

/// 분봉 timeframe("15m","60m"…)의 초 단위 폭. 분봉이 아니면 None.
fn intraday_width_secs(tf: &str) -> Option<i64> {
    tf.strip_suffix('m')
        .and_then(|m| m.parse::<i64>().ok())
        .filter(|m| *m >= 1)
        .map(|m| m * 60)
}

fn timeframe_secs(tf: &str) -> Option<i64> {
    match tf {
        "1d" => Some(86_400),
        "1w" => Some(7 * 86_400),
        "1mo" => Some(31 * 86_400),
        "1y" => Some(366 * 86_400),
        _ => intraday_width_secs(tf),
    }
}

/// Calendar bucket of a row for a daily-or-coarser period series. The date is
/// the row's market-zone date (US: ET; domestic intraday: KST; date-labelled
/// rows: UTC date label).
fn period_bucket(ts: i64, series_tf: &str, is_us: bool, kr_intraday: bool) -> Option<(i32, u32, u32)> {
    use chrono::{Datelike, TimeZone};
    let at = chrono::DateTime::from_timestamp(ts, 0)?;
    let date = if is_us {
        chrono_tz::America::New_York.from_utc_datetime(&at.naive_utc()).date_naive()
    } else if kr_intraday {
        (at + chrono::Duration::hours(9)).date_naive()
    } else {
        at.date_naive()
    };
    match series_tf {
        "1d" => Some((date.year(), date.month(), date.day())),
        "1w" => Some((date.iso_week().year(), date.iso_week().week(), 0)),
        "1mo" => Some((date.year(), date.month(), 0)),
        "1y" => Some((date.year(), 0, 0)),
        _ => None,
    }
}

/// Forming bar of `series_tf` at every base bar: the rows of `sub` with
/// `ts <= base.ts` that fall in the base bar's period. O/H/L/C come from rows
/// with volume > 0 (all-zero -> last close, V = 0); V is the sum. The bar takes
/// the base bar's `ts`. Series not coarser than the base have no sub rows.
fn forming_series(
    base: &[Candle],
    sub: &[Candle],
    series_tf: &str,
    base_tf: &str,
    is_us: bool,
    kr_intraday: bool,
    native_labels: &[i64],
) -> Vec<Candle> {
    let coarser = matches!((timeframe_secs(series_tf), timeframe_secs(base_tf)), (Some(s), Some(b)) if s > b);
    if !coarser { return Vec::new(); }
    struct Acc {
        key: (i64, u32, u32),
        priced: Option<Candle>,
        last_close: f64,
        volume: f64,
    }
    let mut acc: Option<Acc> = None;
    let mut next = 0usize;
    let mut out = Vec::new();
    for bar in base {
        let width = intraday_width_secs(series_tf);
        let label = if kr_intraday { crate::minute_backing::MinuteLabel::End } else { crate::minute_backing::MinuteLabel::Start };
        // The evaluation instant is the base candle's C1 availability. Only
        // already closed native labels can establish a phase at this instant.
        let available = bar.ts + if is_us { intraday_width_secs(base_tf).unwrap_or(0) } else { 0 };
        let anchor = width.and_then(|w| {
            let count = native_labels.partition_point(|&at| at + if is_us { w } else { 0 } <= available);
            count.checked_sub(1).map(|i| native_labels[i])
        });
        let bucket = |ts| {
            if let Some(w) = width {
                let origin = anchor.unwrap_or(0);
                Some((origin + label.bucket(ts - origin, (w / 60) as u32), 0, 0))
            } else { period_bucket(ts, series_tf, is_us, kr_intraday).map(|(y,m,d)|(i64::from(y),m,d)) }
        };
        let expected = bucket(bar.ts);
        if let Some(w) = width {
            if acc.as_ref().map(|a| a.key) != expected {
                acc = None;
                let key = expected.expect("minute bucket").0;
                next = match label {
                    crate::minute_backing::MinuteLabel::Start => sub.partition_point(|row| row.ts < key),
                    crate::minute_backing::MinuteLabel::End => sub.partition_point(|row| row.ts <= key - w),
                };
            }
        }
        while next < sub.len() && sub[next].ts <= bar.ts {
            let row = sub[next];
            next += 1;
            let Some(key) = bucket(row.ts) else { continue };
            if acc.as_ref().map_or(true, |a| a.key != key) {
                acc = Some(Acc { key, priced: None, last_close: row.close, volume: 0.0 });
            }
            let a = acc.as_mut().unwrap();
            a.last_close = row.close;
            a.volume += row.volume;
            if row.volume > 0.0 {
                match &mut a.priced {
                    Some(p) => {
                        p.high = p.high.max(row.high);
                        p.low = p.low.min(row.low);
                        p.close = row.close;
                    }
                    None => a.priced = Some(row),
                }
            }
        }
        let Some(a) = acc.as_ref() else { continue };
        if bucket(bar.ts) != Some(a.key) {
            continue;
        }
        out.push(match a.priced {
            Some(p) => Candle::new(bar.ts, p.open, p.high, p.low, p.close, a.volume),
            None => Candle::new(bar.ts, a.last_close, a.last_close, a.last_close, a.last_close, 0.0),
        });
    }
    out
}

pub(super) fn shift_visibility(
    mut candles: Vec<Candle>,
    series_tf: &str,
    base_is_intraday: bool,
    is_us: bool,
    domestic_self: bool,
) -> Vec<Candle> {
    if matches!(series_tf, "1w" | "1mo" | "1y") {
        return candles; // already converted by period_visibility
    }
    if base_is_intraday && is_daily_or_coarser(series_tf) {
        for candle in &mut candles {
            candle.ts = crate::backtester::period_available_at(candle.ts, series_tf, is_us)
                .expect("validated series label");
        }
    } else if base_is_intraday && !domestic_self {
        // Only domestic equity self minutes have proven end labels. KIS index
        // minutes retain the conservative bucket-width delay until P8.
        if let Some(width) = intraday_width_secs(series_tf) {
            for c in &mut candles {
                c.ts += width;
            }
        }
    }
    candles
}

/// Build base bars + per-symbol series context for a graph backtest. `index_series`
/// supplies non-`self` targets (KOSPI/KOSDAQ …) that live outside the candle store,
/// keyed by their (target, timeframe) ref; missing targets yield an empty series
/// (the graph then holds, failing closed rather than trading on absent data).
pub fn build_graph_series(
    cache: &crate::historical_reader::HistoricalCandleCache,
    data_root: &str,
    req: &RunRequest,
    plan: &RuntimeGraphPlan,
    index_series: &HashMap<RuntimeSeriesRef, Vec<Candle>>,
) -> Result<GraphSeriesData, String> {
    super::validate_series_targets(plan, &req.interval, req.market_label())?;
    let proven = super::data_loader::ProvenHistoricalLoader::capture(data_root, req, cache)?;
    let base_tf = normalize_series_timeframe(&req.interval, "1d");
    let venue = req.venue_label();
    let base_is_intraday = req
        .candle_interval()
        .map(|ci| ci.is_intraday())
        .unwrap_or(false);
    let refs = collect_indicator_series_refs(plan, &base_tf);
    let benchmark_requests = collect_runtime_benchmark_requests(plan, &base_tf);
    let forming_refs = crate::graph_runtime::model::collect_forming_series_refs(plan, &base_tf);
    let closed_refs = crate::graph_runtime::model::collect_historical_closed_series_refs(plan, &base_tf);

    let mut base_by_symbol = HashMap::new();
    let mut context_by_symbol = HashMap::new();

    let requirements = preparation::strategy_requirements(&base_tf, [], Some(plan))?;
    let mut preroll_diagnostics = Vec::new();
    let mut data_warnings = Vec::new();
    let mut signal_count = 0;
    for symbol in &req.symbols {
        let is_us = req.is_us();
        let market = if benchmark_requests.is_empty() {
            None
        } else if is_us {
            Some(RuntimeBenchmarkMarket::Us)
        } else {
            Some(crate::series_fetch::benchmark_market_for_symbol(
                data_root, symbol,
            )?)
        };
        let (_, end_ts) = request_time_bounds(req, is_us, base_is_intraday);
        let (base, base_diagnostic) = proven.prepared_equity(
            data_root, symbol, &base_tf, "self", requirements.series("self", &base_tf),
        )?;
        signal_count += base.len() - base_diagnostic.acquired_preroll_bars;
        preroll_diagnostics.push(base_diagnostic);
        // Keep minute storage labels for the base clock and report.
        let mut base = if base_is_intraday { base } else {
            shift_visibility(base, &base_tf, true, is_us, !is_us)
        };

        let mut context = RuntimeSeriesContext {
            base_timeframe: base_tf.clone(),
            series: HashMap::new(),
            benchmarks: HashMap::new(),
            benchmark_errors: HashMap::new(),
            market: Some(crate::indicator_context::EvalMarket::new(is_us)),
            ..Default::default()
        };
        if crate::graph_runtime::model::plan_uses_investor_flow(plan) {
            let coverage = crate::investor_flow_store::validate_kis_flow_coverage(
                data_root, &venue, symbol, &req.start_date, &req.end_date,
            )?;
            if let Some(warning) = coverage.warning {
                data_warnings.push(warning);
            }
            context.investor_flow = Some(coverage.rows);
        }
        // One auxiliary-series read: raw rows -> end bound -> calculation clock.
        let load_rows = |series_ref: &RuntimeSeriesRef, lower: bool, optional: bool| -> Result<Vec<Candle>, String> {
            let other_equity = super::is_equity_series_target(&series_ref.target, req.market_label());
            let raw = if series_ref.target == "self" || other_equity {
                let symbol = if other_equity { &series_ref.target } else { symbol };
                up_to(if optional {proven.optional_equity(data_root,symbol,&series_ref.timeframe)?}
                    else {proven.equity(data_root, symbol, &series_ref.timeframe, None, None)?},end_ts)
            } else {
                up_to(index_operand(&proven, series_ref, index_series, optional)?, end_ts)
            };
            let domestic_period = crate::domestic_index_code_for_target(&series_ref.target)
                .is_some()
                && matches!(series_ref.timeframe.as_str(), "1w" | "1mo" | "1y");
            let series = if lower && base_is_intraday && (series_ref.target == "self" || other_equity) { raw } else { shift_visibility(
                raw,
                &series_ref.timeframe,
                true,
                matches!(series_ref.target.as_str(), "spx" | "comp" | "dji") || (is_us && !domestic_period),
                !is_us && (series_ref.target == "self" || other_equity),
            ) };
            Ok(up_to(series, end_ts))
        };
        for series_ref in &refs {
            if series_ref.target == "self" && series_ref.timeframe == base_tf {
                continue; // the base series itself
            }
            let other_equity = super::is_equity_series_target(&series_ref.target, req.market_label());
            let optional = forming_refs.contains(series_ref) && !closed_refs.contains(series_ref);
            let required = requirements.series(&series_ref.target, &series_ref.timeframe);
            let rows = if optional {
                load_rows(series_ref, false, true)?
            } else {
                let (rows, diagnostic) = if series_ref.target == "self" || other_equity {
                    let source = if other_equity { &series_ref.target } else { symbol };
                    proven.prepared_equity(data_root, source, &series_ref.timeframe, &series_ref.target, required)?
                } else {
                    let raw = index_series.get(series_ref).filter(|rows| !rows.is_empty())
                        .ok_or_else(|| format!("SERIES_INPUT_UNAVAILABLE: {}@{}", series_ref.target, series_ref.timeframe))?;
                    let market = crate::series_fetch::index_target_spec(&series_ref.target)
                        .map(|spec| spec.market).unwrap_or("us");
                    let (rows, diagnostic, _) = proven.select_rows(
                        raw.clone(), market, symbol, &series_ref.timeframe, &series_ref.target, required,
                    )?;
                    (rows, diagnostic)
                };
                preroll_diagnostics.push(diagnostic);
                let series_us = if series_ref.target == "self" || other_equity {
                    is_us
                } else {
                    crate::series_fetch::index_target_spec(&series_ref.target).is_some_and(|spec| spec.market == "us")
                };
                up_to(shift_visibility(rows, &series_ref.timeframe, true, series_us,
                    !is_us && (series_ref.target == "self" || other_equity)), end_ts)
            };
            context.series.insert(series_ref.clone(), rows);
        }
        // C2: an in-progress period is aggregated only from stored finer rows
        // available at each base bar (self: the base rows; others: their rows
        // at the base timeframe). No such rows -> no forming bar for that bar.
        for series_ref in forming_refs.iter().cloned() {
            let sub = if series_ref.target == "self" {
                base.clone()
            } else {
                load_rows(&RuntimeSeriesRef::new(&series_ref.target, &base_tf), intraday_width_secs(&series_ref.timeframe).is_some(), true)?
            };
            let native_labels = if intraday_width_secs(&series_ref.timeframe).is_some_and(|width| timeframe_secs(&base_tf).is_some_and(|base| width > base)) && (series_ref.target == "self" || super::is_equity_series_target(&series_ref.target,req.market_label())) {
                proven.native_minute_labels(data_root,if series_ref.target == "self" {symbol} else {&series_ref.target},&series_ref.timeframe)?
            } else { vec![] };
            let forming = forming_series(&base, &sub, &series_ref.timeframe, &base_tf, is_us, !is_us && base_is_intraday, &native_labels);
            context.forming.insert(series_ref, forming);
        }

        if let Some(market) = market {
            let selected_us_session = req.session_label();
            let session = match market {
                RuntimeBenchmarkMarket::Kospi | RuntimeBenchmarkMarket::Kosdaq => {
                    match venue.as_str() {
                        "krx" => Some("J"),
                        "nxt" => Some("NX"),
                        "unified" => Some("UN"),
                        _ => None,
                    }
                }
                RuntimeBenchmarkMarket::Us => Some(selected_us_session.as_str()),
            };
            let mut reported_benchmarks = std::collections::HashSet::new();
            let mut benchmark_depth = HashMap::<(String, &str), usize>::new();
            for request in &benchmark_requests {
                let resolved = resolve_runtime_benchmark_target(&request.requested_target, market)?;
                let depth = benchmark_depth.entry((resolved, &request.timeframe)).or_default();
                *depth = (*depth).max(requirements.benchmark(&request.requested_target, &request.timeframe));
            }
            for request in &benchmark_requests {
                crate::series_fetch::validate_benchmark_session(
                    market,
                    &request.timeframe,
                    session,
                )?;
                let resolved = resolve_runtime_benchmark_target(&request.requested_target, market)?;
                let store_market = if market == RuntimeBenchmarkMarket::Us {
                    "us"
                } else {
                    "krx"
                };
                // Benchmark data absence leaves only this beta/alpha node without a value.
                let raw=match load_benchmark_operand(cache,data_root,store_market,&request.timeframe,&resolved,0) {
                    Ok(rows)=>rows,
                    Err(BenchmarkOperandError::Unavailable(message))=>{
                        context.benchmark_errors.insert(request.node_id.clone(),message);continue;
                    }
                    Err(BenchmarkOperandError::Read(error))=>return Err(error),
                };
                let required = benchmark_depth[&(resolved.clone(), request.timeframe.as_str())];
                let (raw, diagnostic, _) = proven.select_rows(
                    raw, store_market, symbol, &request.timeframe, &resolved, required,
                )?;
                if reported_benchmarks.insert((resolved.clone(), request.timeframe.as_str())) {
                    preroll_diagnostics.push(diagnostic);
                }
                if raw.is_empty() {
                    context.benchmark_errors.insert(request.node_id.clone(), format!(
                        "SERIES_INPUT_UNAVAILABLE: backtest benchmark {resolved}@{} store 봉이 0/{}개라 준비되지 않았습니다",
                        request.timeframe, request.minimum_bars,
                    ));
                    continue;
                }
                let source_ref = plan.nodes.get(&request.node_id)
                    .map(|node| crate::graph_runtime::model::node_series_ref(node, &base_tf))
                    .unwrap_or_else(|| RuntimeSeriesRef::new("self", &base_tf));
                let candles = if !base_is_intraday {
                    shift_visibility(raw, &request.timeframe, true, is_us, false)
                } else if source_ref == RuntimeSeriesRef::new("self", &base_tf) {
                    raw
                } else {
                    shift_visibility(raw, &request.timeframe, base_is_intraday, is_us, false)
                };
                context.benchmarks.insert(
                    request.node_id.clone(),
                    RuntimeBenchmarkSeries {
                        requested_target: request.requested_target.clone(),
                        resolved_target: resolved,
                        timeframe: request.timeframe.clone(),
                        candles: up_to(candles, end_ts),
                    },
                );
            }
        }

        if !is_us {
            align_domestic_periods(&base_tf, &mut base, &mut context);
            // Pairing can postpone a row beyond the request end.
            base.retain(|c| c.ts <= end_ts);
            for series in context.series.values_mut() {
                series.retain(|c| c.ts <= end_ts);
            }
            for benchmark in context.benchmarks.values_mut() {
                benchmark.candles.retain(|c| c.ts <= end_ts);
            }
        }
        for request in &benchmark_requests {
            let Some(benchmark) = context.benchmarks.get(&request.node_id) else { continue };
            let source_ref = plan
                .nodes
                .get(&request.node_id)
                .map(|node| crate::graph_runtime::model::node_series_ref(node, &base_tf))
                .unwrap_or_else(|| RuntimeSeriesRef::new("self", &base_tf));
            let source = context.series.get(&source_ref).map(Vec::as_slice)
                .unwrap_or_else(|| if source_ref==RuntimeSeriesRef::new("self",&base_tf){base.as_slice()}else{&[]});
            let intersections = crate::graph_runtime::model::valid_benchmark_intersection_count(
                source,
                &benchmark.candles,
            );
            if intersections < request.minimum_bars {
                let error = format!(
                    "backtest benchmark {}@{} 유효 timestamp 교집합 종가가 {}/{}개입니다",
                    benchmark.resolved_target, request.timeframe, intersections, request.minimum_bars
                );
                context.benchmarks.remove(&request.node_id);
                context.benchmark_errors.insert(request.node_id.clone(), error);
            }
        }

        base_by_symbol.insert(symbol.clone(), base);
        context_by_symbol.insert(symbol.clone(), context);
    }

    if let Some(context) = &req.provider_gap_context {
        context.set_signal_count(signal_count);
        super::provider_gaps::require_signal(req, &base_by_symbol).map_err(|e| e.to_string())?;
    }
    data_warnings.extend(proven.take_data_warnings());
    data_warnings.sort();
    data_warnings.dedup();
    preroll_diagnostics.sort_by(|left, right| {
        let (left, right) = (&left.coordinate, &right.coordinate);
        (&left.symbol, &left.target, &left.timeframe).cmp(&(&right.symbol, &right.target, &right.timeframe))
    });
    Ok(GraphSeriesData {
        base_by_symbol,
        context_by_symbol,
        preroll_diagnostics,
        data_warnings,
    })
}

/// Same-period operands share their calculation instant in the bucket.
fn align_domestic_periods(base_tf: &str, base: &mut [Candle], context: &mut RuntimeSeriesContext) {
    let key = |tf: &str, ts| {
        matches!(tf, "1w" | "1mo" | "1y").then(|| {
            (
                tf.to_string(),
                super::data_loader::domestic_visibility_label(tf, ts),
            )
        })
    };
    let mut latest: HashMap<(String, i64), i64> = HashMap::new();
    for (tf, candles) in std::iter::once((base_tf, &*base))
        .chain(
            context
                .series
                .iter()
                .filter(|(r, _)| {
                    r.target == "self" || super::is_equity_series_target(&r.target, "kr")
                        || crate::domestic_index_code_for_target(&r.target).is_some()
                })
                .map(|(r, c)| (r.timeframe.as_str(), c.as_slice())),
        )
        .chain(
            context
                .benchmarks
                .values()
                .map(|b| (b.timeframe.as_str(), b.candles.as_slice())),
        )
    {
        for candle in candles {
            if let Some(key) = key(tf, candle.ts) {
                let ts = latest.entry(key).or_insert(candle.ts);
                *ts = (*ts).max(candle.ts);
            }
        }
    }
    for (tf, candles) in std::iter::once((base_tf, base))
        .chain(
            context
                .series
                .iter_mut()
                .filter(|(r, _)| {
                    r.target == "self" || super::is_equity_series_target(&r.target, "kr")
                        || crate::domestic_index_code_for_target(&r.target).is_some()
                })
                .map(|(r, c)| (r.timeframe.as_str(), c.as_mut_slice())),
        )
        .chain(
            context
                .benchmarks
                .values_mut()
                .map(|b| (b.timeframe.as_str(), b.candles.as_mut_slice())),
        )
    {
        for candle in candles {
            if let Some(key) = key(tf, candle.ts) {
                candle.ts = latest[&key];
            }
        }
    }
}

/// Read-only LEAN projection shares the calculation clock with replay.
pub fn domestic_auxiliary_timestamps(
    data_root: &str, timeframe: &str, labels: &[i64], start: &str, end: &str,
) -> Result<std::collections::BTreeMap<i64, i64>, String> {
    if !matches!(timeframe, "1w" | "1mo" | "1y") || labels.len() > 4096 {
        return Err("SERIES_INPUT_UNAVAILABLE: invalid domestic visibility scope".into());
    }
    let req = RunRequest { start_date: start.into(), end_date: end.into(),
        interval: timeframe.into(), market: "kr".into(), venue: Some("krx".into()),
        ..Default::default() };
    let proven = super::data_loader::ProvenHistoricalLoader::capture(
        data_root,
        &req,
        &crate::historical_reader::HistoricalCandleCache::new(),
    )?;
    let mut result = std::collections::BTreeMap::new();
    for label in labels {
        let input = vec![Candle::new(*label, 1., 1., 1., 1., 0.)];
        if let Some(row) = proven.period_visibility("krx", timeframe, input)?.first() {
            result.insert(*label, row.ts);
        }
    }
    Ok(result)
}

#[cfg(test)]
mod tests {

    fn c(ts: i64, o: f64, h: f64, l: f64, cl: f64, v: f64) -> Candle {
        Candle::new(ts, o, h, l, cl, v)
    }
    const D10: i64 = 1_788_998_400; // 2026-09-10T00:00:00Z (KST 09:00)

    #[test]
    fn forming_day_aggregates_only_rows_up_to_each_base_bar() {
        let base = vec![
            c(D10, 100., 105., 99., 102., 3.),
            c(D10 + 900, 102., 110., 101., 108., 2.),
            c(D10 + 86_400, 200., 201., 199., 200., 4.),
        ];
        let out = forming_series(&base, &base, "1d", "15m", false, true, &[]);
        assert_eq!(out, vec![
            c(D10, 100., 105., 99., 102., 3.),
            c(D10 + 900, 100., 110., 99., 108., 5.), // later rows never leak into earlier bars
            c(D10 + 86_400, 200., 201., 199., 200., 4.), // next day starts a new period
        ]);
    }

    #[test]
    fn forming_ignores_zero_volume_prices_and_not_coarser_series_have_none() {
        let base = vec![
            c(D10, 77., 77., 77., 77., 0.), // only a zero-volume row: flat at its close, V=0
            c(D10 + 900, 10., 12., 9., 11., 5.),
            c(D10 + 1800, 50., 50., 50., 50., 0.), // zero-volume row does not move O/H/L/C
        ];
        let out = forming_series(&base, &base, "1d", "15m", false, true, &[]);
        assert_eq!(out, vec![
            c(D10, 77., 77., 77., 77., 0.),
            c(D10 + 900, 10., 12., 9., 11., 5.),
            c(D10 + 1800, 10., 12., 9., 11., 5.),
        ]);
        assert!(forming_series(&base, &base, "15m", "15m", false, true, &[]).is_empty());
        assert!(forming_series(&base, &base, "1m", "15m", false, true, &[]).is_empty());
    }

    #[test]
    fn w4_intraday_forming_values_boundaries_and_missing() {
        for us in [false, true] {
            let start = D10 + if us { 0 } else { 60 };
            let rows = vec![c(start,77.,79.,70.,78.,0.), c(start+120,10.,12.,9.,11.,2.),
                c(start+180,11.,15.,10.,14.,3.), c(start+240,500.,500.,500.,500.,0.),
                c(D10+if us {3540} else {3600},14.,16.,12.,15.,1.),
                c(D10+if us {3600} else {3660},20.,22.,19.,21.,4.)];
            let mut base = rows.clone();
            base.push(c(D10+7260,99.,99.,99.,99.,1.));
            let expected = vec![c(start,78.,78.,78.,78.,0.), rows[1],
                c(start+180,10.,15.,9.,14.,5.), c(start+240,10.,15.,9.,14.,5.),
                c(rows[4].ts,10.,16.,9.,15.,6.), rows[5]];
            assert_eq!(forming_series(&base,&rows,"60m","1m",us,!us,&[]),expected);
            assert_eq!(forming_series(&base[2..3],&rows,"60m","1m",us,!us,&[]),expected[2..3]);
            assert!(forming_series(&base,&[],"60m","1m",us,!us,&[]).is_empty());
        }
    }

    #[test]
    fn forming_phase_uses_only_closed_native_labels_and_ignores_future_pairs() {
        let at = |hour,minute| chrono::TimeZone::with_ymd_and_hms(&chrono_tz::America::New_York,2024,7,1,hour,minute,0).unwrap().timestamp();
        let lower = vec![c(at(10,9),5.,6.,4.,5.,3.),c(at(10,34),5.,5.,5.,5.,0.)];
        let mut future = lower.clone(); future.push(c(at(10,49),500.,600.,400.,500.,99.));
        for (labels,expected) in [(vec![],c(at(10,34),5.,6.,4.,5.,3.)),(vec![at(9,30)],c(at(10,34),5.,5.,5.,5.,0.))] {
            let normal = forming_series(&lower,&lower,"60m","1m",true,false,&labels);
            let mut future_labels=labels.clone();future_labels.push(at(10,30));
            let changed = forming_series(&lower,&future,"60m","1m",true,false,&future_labels);
            assert_eq!(normal.last(),Some(&expected));
            assert_eq!(normal,changed);
        }
    }

    #[test]
    fn domestic_native_forming_extends_the_last_closed_end_label() {
        let rows=vec![c(D10+600,10.,12.,9.,11.,2.),c(D10+1800,11.,15.,10.,14.,3.)];
        let last_end=D10-1800; // 08:30 closed end => current native interval ends 09:30
        let normal=forming_series(&rows,&rows,"60m","1m",false,true,&[last_end]);
        let with_future=forming_series(&rows,&rows,"60m","1m",false,true,&[last_end,D10+1800,D10+5400]);
        assert_eq!(normal,vec![rows[0],c(D10+1800,10.,15.,9.,14.,5.)]);
        assert_eq!(normal,with_future);
    }

    #[test]
    fn forming_week_spans_days_and_resets_at_the_week_boundary() {
        // Date-labelled daily rows (UTC date label): Mon, Tue, then next Monday.
        let mon = 1_788_739_200; // 2026-09-07 (Monday)
        let base = vec![
            c(mon, 10., 15., 9., 12., 100.),
            c(mon + 86_400, 12., 20., 11., 18., 50.),
            c(mon + 7 * 86_400, 30., 31., 29., 30., 10.),
        ];
        let weekday = chrono::DateTime::from_timestamp(mon, 0).unwrap().date_naive();
        assert_eq!(chrono::Datelike::weekday(&weekday), chrono::Weekday::Mon);
        let out = forming_series(&base, &base, "1w", "1d", false, false, &[]);
        assert_eq!(out, vec![
            c(mon, 10., 15., 9., 12., 100.),
            c(mon + 86_400, 10., 20., 9., 18., 150.),
            c(mon + 7 * 86_400, 30., 31., 29., 30., 10.),
        ]);
        // Year/month use the same rule: a monthly bar on a daily base.
        let month = forming_series(&base, &base, "1mo", "1d", false, false, &[]);
        assert_eq!(month[2], c(mon + 7 * 86_400, 10., 31., 9., 30., 160.));
    }
    use super::*;
    use crate::graph_runtime::model::RuntimeSeriesRef;

    fn day_ts(y: i32, m: u32, d: u32) -> i64 {
        NaiveDate::from_ymd_opt(y, m, d)
            .and_then(|dt| dt.and_hms_opt(0, 0, 0))
            .map(|dt| dt.and_utc().timestamp())
            .unwrap()
    }

    #[test]
    fn daily_series_shifted_past_close_for_intraday_base() {
        // 일봉 D(ts = D 00:00 UTC)는 그날 장중 봉(진짜 UTC 로 D+0h~D+6.5h)보다
        // **뒤**, 다음 세션 09:00(= D+24h)보다 **앞**에 놓여야 한다.
        let d = day_ts(2026, 6, 30);
        let shifted = shift_visibility(
            vec![Candle::new(d, 1.0, 1.0, 1.0, 1.0, 1.0)],
            "1d",
            true,
            false,
            true,
        );
        assert_eq!(shifted[0].ts, d + DAILY_VISIBILITY_SHIFT_SECS);
        assert!(shifted[0].ts > d + 6 * 3600 + 1800); // 15:30 KST = D+6.5h UTC 이후
        assert!(shifted[0].ts < d + 24 * 3600); // 다음 세션 09:00 = D+24h 이전
    }

    #[test]
    fn us_daily_visibility_is_the_et_regular_close_not_krx_offset() {
        let d = day_ts(2026, 7, 1);
        let shifted = shift_visibility(
            vec![Candle::new(d, 1.0, 1.0, 1.0, 1.0, 1.0)],
            "1d",
            true,
            true,
            false,
        );
        assert_eq!(
            shifted[0].ts,
            crate::us_session::local_yyyymmdd_hhmmss_to_epoch("20260701", "160000")
        );
    }

    #[test]
    fn minute_visibility_preserves_domestic_end_and_shifts_us_start() {
        // Domestic history already exposes completion; US history starts buckets.
        let ts = 1_000_000_000;
        let shifted = shift_visibility(
            vec![Candle::new(ts, 1.0, 1.0, 1.0, 1.0, 1.0)],
            "15m",
            true,
            false,
            true,
        );
        assert_eq!(shifted[0].ts, ts);
        let hourly = shift_visibility(
            vec![Candle::new(ts, 1.0, 1.0, 1.0, 1.0, 1.0)],
            "60m",
            true,
            true,
            false,
        );
        assert_eq!(hourly[0].ts, ts + 3600);
    }

    #[test]
    fn no_shift_when_base_is_daily() {
        let d = day_ts(2026, 6, 30);
        let same = shift_visibility(
            vec![Candle::new(d, 1.0, 1.0, 1.0, 1.0, 1.0)],
            "1d",
            false,
            false,
            true,
        );
        assert_eq!(same[0].ts, d);
    }

    #[test]
    fn in_range_bounds_and_sorts() {
        let c = |ts| Candle::new(ts, 1.0, 1.0, 1.0, 1.0, 1.0);
        let out = in_range(vec![c(30), c(10), c(20), c(40)], 15, 35);
        assert_eq!(out.iter().map(|c| c.ts).collect::<Vec<_>>(), vec![20, 30]);
    }

    fn empty_plan() -> RuntimeGraphPlan {
        RuntimeGraphPlan {
            position_sizing: None, order: None,
            entrypoints: vec![crate::graph_runtime::model::RuntimeGraphEntrypoint {
                id: "trigger_bar_close".into(),
                trigger: "bar_close".into(),
            }],
            params: Default::default(),
            state_defaults: Default::default(),
            risk: Default::default(),
            nodes: Default::default(),
            incoming: Default::default(),
            outgoing: Default::default(),
        }
    }

    #[test]
    fn n13_f3_backtester_benchmark_operand_keeps_depth_and_canonical_errors() {
        let (root, path) = crate::benchmark_store::n13_fixture();
        let cache = crate::historical_reader::HistoricalCandleCache::new();
        let data_root = root.to_str().unwrap();
        std::fs::write(&path, "1704153600,100,100,100,100,10\n").unwrap();
        assert!(
            load_benchmark_operand(&cache, data_root, "krx", "1d", "kospi", 2)
                .unwrap_err()
                .to_string().contains("store 봉이 1/2개")
        );
        std::fs::write(&path, "1704153600,100,100,100,100,10\nbad,row\n").unwrap();
        assert!(
            load_benchmark_operand(&cache, data_root, "krx", "1d", "kospi", 1)
                .unwrap_err()
                .to_string().contains("invalid candle-store row")
        );
        let mut row = crate::candle_csv::Row::legacy(Candle::new(
            1_704_153_600,
            100.0,
            110.0,
            90.0,
            100.0,
            1.0,
        ));
        row.candle.close = 105.0;
        std::fs::write(&path, row.encode()).unwrap();
        assert!(
            load_benchmark_operand(&cache, data_root, "krx", "1d", "kospi", 1)
                .unwrap_err()
                .to_string().contains("row_hash mismatch")
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn p5f4_domestic_index_minute_benchmark_waits_for_bucket_completion() {
        let root_dir = crate::test_temp::TestTempDir::new("p5f4-index");
        let root = root_dir.to_path_buf();
        let day = chrono::NaiveDate::from_ymd_opt(2026, 1, 2).unwrap();
        let start = crate::candle_time::kst_naive_to_epoch(day.and_hms_opt(9, 0, 0).unwrap());
        for directory in ["shared/market-calendar", "shared/catalog/kr", "candle-store/krx/1m", "candle-store/index/krx/60m"] {
            std::fs::create_dir_all(root.join(directory)).unwrap();
        }
        std::fs::write(root.join("shared/market-calendar/market-ledger.json"), serde_json::to_vec(&serde_json::json!({
            "schema_version":2, "generated_at":"2026-01-02T00:00:00Z",
            "entries":[crate::candle_expectations::tests::ordinary("kr", "krx", day)]
        })).unwrap()).unwrap();
        std::fs::write(root.join("shared/catalog/kr/symbols.json"), r#"[{"code":"005930","name":"fixture","market":"KOSPI"}]"#).unwrap();
        let end_rows: String = [300, 3600, 7200, 10800].into_iter()
            .map(|offset| format!("{},100,100,100,100,1\n", start + offset)).collect();
        std::fs::write(root.join("candle-store/krx/1m/005930.csv"), end_rows).unwrap();
        let raw_index: String = (0..3).map(|i| format!("{},100,100,100,100,1\n", start + i * 3600)).collect();
        std::fs::write(root.join("candle-store/index/krx/60m/001.csv"), raw_index).unwrap();
        let mut plan = empty_plan();
        plan.nodes.insert("beta".into(), crate::graph_runtime::model::RuntimeGraphNode {
            id: "beta".into(), kind: "indicator".into(), title: "beta".into(),
            data: serde_json::from_value(serde_json::json!({"indicator_id":"beta", "series_target":"self", "series_timeframe":"60m", "benchmark_target":"kospi", "params":{"period":2}})).unwrap(),
        });
        let req = RunRequest { symbols: vec!["005930".into()], start_date: "2026-01-02".into(), end_date: "2026-01-02".into(), interval: "5m".into(), venue: Some("krx".into()), ..RunRequest::default() };
        let cache = crate::historical_reader::HistoricalCandleCache::new();
        let data = build_graph_series(&cache, root.to_str().unwrap(), &req, &plan, &HashMap::new()).unwrap();
        let context = &data.context_by_symbol["005930"];
        let benchmark = &context.benchmarks["beta"].candles;
        assert_eq!(benchmark[0].ts, start + 3600);
        assert!(!benchmark.iter().any(|c| c.ts <= start + 300), "09:05 must not see the 09:00 index hour");
        let own = &context.series[&RuntimeSeriesRef { target: "self".into(), timeframe: "60m".into() }];
        assert_eq!(own[0].ts, start + 3600);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn index_ref_missing_yields_empty_series() {
        // A proved base store plus no index entry yields an empty auxiliary
        // series without bypassing the N13-F1 authority boundary.
        let root_dir = crate::test_temp::TestTempDir::new("backtester-series-proof");
        let root = root_dir.to_path_buf();
        let calendar_dir = root.join("shared/market-calendar");
        let candle_dir = root.join("candle-store/krx/1m");
        std::fs::create_dir_all(&calendar_dir).unwrap();
        std::fs::create_dir_all(&candle_dir).unwrap();
        let day = chrono::NaiveDate::from_ymd_opt(2026, 1, 2).unwrap();
        let entry = crate::candle_expectations::tests::ordinary("kr", "krx", day);
        std::fs::write(
            calendar_dir.join("market-ledger.json"),
            serde_json::to_vec(&serde_json::json!({
                "schema_version": 2,
                "generated_at": "2026-01-02T00:00:00Z",
                "entries": [entry],
            }))
            .unwrap(),
        )
        .unwrap();
        let ts = crate::candle_time::kst_naive_to_epoch(day.and_hms_opt(9, 0, 0).unwrap());
        std::fs::write(candle_dir.join("005930.csv"), format!("{},1,1,1,1,1\n", ts + 60)).unwrap();

        let refs_index: HashMap<RuntimeSeriesRef, Vec<Candle>> = HashMap::new();
        let plan = empty_plan();
        let req = RunRequest {
            krx_instruments: crate::backtester::krx_tick::fixture_instruments(),
            strategy_id: "t".into(),
            strategy_name: "t".into(),
            symbols: vec!["005930".into()],
            start_date: "2026-01-01".into(),
            end_date: "2026-06-30".into(),
            interval: "15m".into(),
            venue: Some("krx".into()),
            initial_capital: 1_000_000.0,
            commission_rate: 0.0,
            tax_rate: 0.0,
            slippage: 0.0,
            ..RunRequest::default()
        };
        let cache = crate::historical_reader::HistoricalCandleCache::new();
        let data = build_graph_series(&cache, root.to_str().unwrap(), &req, &plan, &refs_index)
            .expect("series context");
        assert!(data.base_by_symbol.contains_key("005930"));
        assert!(data.context_by_symbol.contains_key("005930"));
        std::fs::remove_dir_all(root).unwrap();
    }
}
