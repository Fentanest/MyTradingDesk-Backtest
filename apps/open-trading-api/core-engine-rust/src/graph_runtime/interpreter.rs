//! Runtime graph interpreter.
//!
//! W-A1 ④-c derives writer-receipt gating from this interpreter's concrete
//! condition cursor and timestamp alignment. Reconstructing a window from a
//! latest settled timestamp and a bar count was rejected because it observes
//! slots that `closed_offset` skips and misses visible forming/auxiliary slots.

#[cfg(test)]
pub(crate) use c1_observation::guard_observation_dependencies;

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};

use serde_json::{Map, Value};

use crate::{
    candle::Candle,
    dsl::{self, Operand},
    indicator_map::resolve_indicator,
    indicators,
    strategy::Action,
    strategy_runtime_types::WatchBotStockRuntime,
};

use super::{
    expression::{eval_to_tri, eval_to_value, ExpressionContext},
    model::{
        node_series_ref, RuntimeGraphNode, RuntimeGraphPlan, RuntimeRiskSettings,
        RuntimeSeriesContext, RuntimeSeriesRef, StopLossBasis,
    },
    state::{
        latest_atr, STATE_ENTRY_ATR, STATE_ENTRY_PRICE, STATE_ENTRY_TP_ATR, STATE_ENTRY_TIME,
        STATE_LAST_EXIT_TIME, STATE_LAST_LOSS_EXIT_TIME, STATE_SCALE_IN_COUNT,
    },
};

mod c1_observation;
mod tail_offsets;

/// Maximum number of `set_state` convergence passes the interpreter runs within a
/// single `bar_close` cycle before evaluating order actions.
///
/// This is the explicit safety cap required by Phase 1 of the graph runtime plan
/// (`event당 max iteration`). It bounds two things at once:
/// 1. how many times chained `set_state` writes are re-applied until they reach a
///    fixpoint, and
/// 2. how far a `loop` edge can propagate state inside the same bar.
///
/// Order actions (`buy`/`sell`) are evaluated exactly once *after* this loop, and
/// `loop` edges are always dropped from the order-flow traversal, so no value of
/// this cap can ever cause an order to fire more than once per bar. Raising it only
/// allows deeper state dependency chains to settle, never extra trades.
pub(crate) const MAX_GRAPH_STATE_PASSES: usize = 8;

#[derive(Debug, Clone, Default)]
struct NodeEvaluation {
    reached: bool,
    /// Boolean view for edges: `tri_state == Some(true)`.
    predicate: Option<bool>,
    /// Kleene three-valued result of condition/group nodes: `None` = unknown (NaN, missing
    /// history, empty group). `negate` never turns unknown into true.
    tri_state: Option<Option<bool>>,
}

/// How much of a position a buy/sell signal should move. `Full` is the v1
/// all-or-nothing behaviour; `Fraction`/`Quantity` come from `scale_in`/`scale_out`
/// action nodes and are resolved against the episode base quantity by the
/// execution layer (watch-bot decision / backtester portfolio).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum GraphOrderSize {
    Full,
    /// Ratio of the episode base quantity, e.g. `0.3` = 30%.
    Fraction(f64),
    /// Ratio of the quantity currently held at the decision moment.
    HoldingFraction(f64),
    /// Absolute share count.
    Quantity(u64),
}

impl Default for GraphOrderSize {
    fn default() -> Self {
        GraphOrderSize::Full
    }
}

#[derive(Debug, Clone)]
pub struct RuntimeGraphSignal {
    pub action: Action,
    pub size: GraphOrderSize,
    pub position_adjustment: bool,
    pub reason: String,
    pub immediate_state_updates: BTreeMap<String, Value>,
    pub post_fill_state_updates: BTreeMap<String, Value>,
}

/// Read the order-size directive from an action node's data.
/// `size_mode = "fraction"` reads `size_value` as a ratio (0.3 = 30% of the
/// episode base); `size_mode = "quantity"` reads it as an absolute share count.
/// Anything else (including plain `buy`/`sell`) is `Full`.
fn read_order_size(data: &Map<String, Value>, params: &BTreeMap<String, Value>) -> GraphOrderSize {
    let resolved_size = data
        .get("size_value")
        .map(|value| resolve_param_value(value, params))
        .unwrap_or(Value::Null);
    match read_string(data, "size_mode").as_deref() {
        Some("fraction") => value_as_f64(&resolved_size)
            .filter(|value| value.is_finite() && *value > 0.0)
            .map(GraphOrderSize::Fraction)
            .unwrap_or(GraphOrderSize::Full),
        Some("holding_fraction") => value_as_f64(&resolved_size)
            .filter(|value| value.is_finite() && *value > 0.0)
            .map(GraphOrderSize::HoldingFraction)
            .unwrap_or(GraphOrderSize::Full),
        Some("quantity") => value_as_f64(&resolved_size)
            .filter(|value| value.is_finite() && *value >= 1.0)
            .map(|value| GraphOrderSize::Quantity(value as u64))
            .unwrap_or(GraphOrderSize::Full),
        _ => GraphOrderSize::Full,
    }
}

fn read_string(map: &Map<String, Value>, key: &str) -> Option<String> {
    map.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToOwned::to_owned)
}

fn read_string_list(map: &Map<String, Value>, key: &str) -> Vec<String> {
    match map.get(key) {
        Some(Value::Array(items)) => items
            .iter()
            .filter_map(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(ToOwned::to_owned)
            .collect(),
        Some(Value::String(text)) => text
            .split(',')
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(ToOwned::to_owned)
            .collect(),
        _ => Vec::new(),
    }
}

fn latest_candle(candles: &[Candle]) -> Option<&Candle> {
    candles.last()
}

fn price_series(field: &str, candles: &[Candle]) -> Vec<f64> {
    candles
        .iter()
        .map(|candle| match field {
            "close" | "price" => candle.close,
            "open" => candle.open,
            "high" => candle.high,
            "low" => candle.low,
            "volume" => candle.volume,
            "change" => candle.close - candle.open,
            _ => f64::NAN,
        })
        .collect()
}

pub(crate) fn resolve_param_value(value: &Value, params: &BTreeMap<String, Value>) -> Value {
    let Some(raw) = value.as_str() else {
        return value.clone();
    };
    let trimmed = raw.trim();
    if let Some(name) = trimmed.strip_prefix("$params.") {
        return params.get(name).cloned().unwrap_or(Value::Null);
    }
    if let Some(name) = trimmed.strip_prefix('$') {
        return params.get(name).cloned().unwrap_or(Value::Null);
    }
    value.clone()
}

fn value_as_f64(value: &Value) -> Option<f64> {
    match value {
        Value::Number(number) => number.as_f64(),
        Value::String(text) => text.parse::<f64>().ok(),
        Value::Bool(flag) => Some(if *flag { 1.0 } else { 0.0 }),
        _ => None,
    }
}

fn align_series_to_base(
    source_candles: &[Candle],
    source_values: &[f64],
    base_candles: &[Candle],
) -> Vec<f64> {
    if source_candles.is_empty() || source_values.is_empty() || base_candles.is_empty() {
        return vec![f64::NAN; base_candles.len()];
    }
    let mut aligned = vec![f64::NAN; base_candles.len()];
    let mut source_index = 0usize;
    for (base_index, candle) in base_candles.iter().enumerate() {
        while source_index + 1 < source_candles.len()
            && source_candles[source_index + 1].ts <= candle.ts
        {
            source_index += 1;
        }
        if source_candles[source_index].ts <= candle.ts {
            aligned[base_index] = source_values.get(source_index).copied().unwrap_or(f64::NAN);
        }
    }
    aligned
}

/// Rolling benchmark statistics on exact timestamp intersections.
///
/// The output follows the asset candle axis.  A value is emitted only at a
/// timestamp present in both series; no last-known benchmark price is carried
/// forward. Invalid/non-positive closes are removed before returns are formed,
/// and `period` counts valid paired returns (therefore needs period+1 valid
/// intersected closes).
pub(crate) fn benchmark_indicator_series(
    asset: &[Candle],
    benchmark: &[Candle],
    period: usize,
    alpha: bool,
) -> Vec<f64> {
    let mut out = vec![f64::NAN; asset.len()];
    if period < 2 || asset.is_empty() || benchmark.is_empty() {
        return out;
    }
    let benchmark_close = benchmark
        .iter()
        .map(|candle| (candle.ts, candle.close))
        .collect::<BTreeMap<_, _>>();
    let mut previous: Option<(f64, f64)> = None;
    let mut returns: VecDeque<(f64, f64)> = VecDeque::with_capacity(period);

    for (index, candle) in asset.iter().enumerate() {
        let Some(benchmark_value) = benchmark_close.get(&candle.ts).copied() else {
            continue;
        };
        if !candle.close.is_finite()
            || !benchmark_value.is_finite()
            || candle.close <= 0.0
            || benchmark_value <= 0.0
        {
            continue;
        }
        if let Some((previous_asset, previous_benchmark)) = previous {
            let asset_return = candle.close / previous_asset - 1.0;
            let benchmark_return = benchmark_value / previous_benchmark - 1.0;
            if asset_return.is_finite() && benchmark_return.is_finite() {
                returns.push_back((asset_return, benchmark_return));
                if returns.len() > period {
                    returns.pop_front();
                }
                if returns.len() == period {
                    let count = period as f64;
                    let mean_asset = returns.iter().map(|pair| pair.0).sum::<f64>() / count;
                    let mean_benchmark = returns.iter().map(|pair| pair.1).sum::<f64>() / count;
                    let covariance = returns
                        .iter()
                        .map(|pair| (pair.0 - mean_asset) * (pair.1 - mean_benchmark))
                        .sum::<f64>()
                        / count;
                    let variance = returns
                        .iter()
                        .map(|pair| (pair.1 - mean_benchmark).powi(2))
                        .sum::<f64>()
                        / count;
                    if variance > f64::EPSILON {
                        let beta = covariance / variance;
                        out[index] = if alpha {
                            100.0 * (mean_asset - beta * mean_benchmark)
                        } else {
                            beta
                        };
                    }
                }
            }
        }
        previous = Some((candle.close, benchmark_value));
    }
    out
}

/// Resolve one indicator node against the evaluation base `candles`: the alias and
/// its value series aligned to `candles`. Returns `None` when the node has no
/// alias / indicator id (matching the skip behaviour of the cache builder).
fn indicator_node_series(
    node: &RuntimeGraphNode,
    plan_params: &BTreeMap<String, Value>,
    candles: &[Candle],
    series_context: Option<&RuntimeSeriesContext>,
) -> Option<(String, Vec<f64>)> {
    indicator_node_series_until(node, plan_params, candles, series_context, None)
}

// Replay and live auxiliary offsets bound the actual calculation input,
// not just the aligned output. Other live callers retain the full context.
fn indicator_node_series_until(
    node: &RuntimeGraphNode,
    plan_params: &BTreeMap<String, Value>,
    candles: &[Candle],
    series_context: Option<&RuntimeSeriesContext>,
    through: Option<i64>,
) -> Option<(String, Vec<f64>)> {
    indicator_node_series_with_state(node, plan_params, candles, series_context, through, None, 0)
}

/// `opening_range_*` is the one indicator whose value depends on the selected
/// session: US intraday input is a single chronological pre/regular/after line,
/// so the range must be scoped to the selected window and ET trading date. Date
/// bars (`__historical_date_bars`) and non-US selections return `None` and keep
/// the plain KST computation.
fn opening_range_session_series(
    name: &str,
    params: &[f64],
    candles: &[Candle],
    state: &BTreeMap<String, Value>,
) -> Option<Vec<f64>> {
    if state.get("__historical_date_bars").and_then(Value::as_bool) == Some(true) {
        return None;
    }
    let timezone = state.get("__n2_session_timezone").and_then(Value::as_str);
    let session = state.get("__n2_market_session").and_then(Value::as_str);
    indicators::us_opening_session_code(timezone, session)?;
    let opening_bars = (params.first().copied().unwrap_or(0.0) as usize).max(1);
    let (high, low, mid, range_pct) =
        indicators::opening_range_components_for_session(candles, opening_bars, timezone, session);
    match name.to_lowercase().as_str() {
        "opening_range_high" => Some(high),
        "opening_range_low" => Some(low),
        "opening_range_mid" => Some(mid),
        "opening_range_range_pct" => Some(range_pct),
        _ => None,
    }
}

/// `time_window_guard_*` reads a wall-clock window, so it must use the market's
/// IANA zone (DST included), not the fixed KST offset. The zone is the run's
/// `__n2_session_timezone`, else the series context's market. Date bars and runs
/// without a known zone return `None` and keep the plain KST computation.
fn time_window_guard_timezone<'a>(
    series_context: Option<&RuntimeSeriesContext>,
    state: &'a BTreeMap<String, Value>,
) -> Option<std::borrow::Cow<'a, str>> {
    use crate::indicator_context::MarketTimezone;
    if state.get("__historical_date_bars").and_then(Value::as_bool) == Some(true) {
        return None;
    }
    if let Some(zone) = state.get("__n2_session_timezone").and_then(Value::as_str) {
        return Some(std::borrow::Cow::Borrowed(zone));
    }
    series_context.and_then(|c| c.market.as_ref()).map(|m| {
        std::borrow::Cow::Borrowed(match m.tz {
            MarketTimezone::Us => "America/New_York",
            MarketTimezone::Kr => "Asia/Seoul",
        })
    })
}

fn time_window_guard_session_series(
    name: &str,
    params: &[f64],
    candles: &[Candle],
    series_context: Option<&RuntimeSeriesContext>,
    state: &BTreeMap<String, Value>,
) -> Option<Vec<f64>> {
    let zone = time_window_guard_timezone(series_context, state)?;
    let which = match name.to_lowercase().as_str() {
        "time_window_guard_allow_entry" => 0,
        "time_window_guard_force_exit" => 1,
        "time_window_guard_overnight_allowed" => 2,
        _ => return None,
    };
    let p = |i: usize| params.get(i).copied().unwrap_or(0.0).max(0.0) as usize;
    let pf = |i: usize| params.get(i).copied().unwrap_or(0.0);
    let (allow, force, overnight) = indicators::time_window_guard_components_in_tz(
        candles,
        p(0),
        p(1),
        p(2),
        pf(3) >= 0.5,
        Some(zone.as_ref()),
    );
    Some(match which {
        0 => allow,
        1 => force,
        _ => overnight,
    })
}

/// Per-series context: the market comes from the run (`__n2_*` evaluation state
/// first, else `RuntimeSeriesContext::market`); `is_intraday` comes from the
/// evaluated series' own timeframe, so a daily `obv@1d` inside a minute strategy
/// keeps the daily definition. `None` (market unknown) keeps the daily definition.
fn indicator_eval_context(
    series_context: Option<&RuntimeSeriesContext>,
    state: Option<&BTreeMap<String, Value>>,
    series_timeframe: &str,
) -> Option<crate::indicator_context::IndicatorEvalContext> {
    use crate::indicator_context::{IndicatorEvalContext, MarketTimezone};
    let tz = state
        .and_then(|s| s.get("__n2_session_timezone"))
        .and_then(Value::as_str)
        .and_then(MarketTimezone::from_zone_name)
        .or_else(|| series_context.and_then(|c| c.market.as_ref()).map(|m| m.tz))?;
    Some(IndicatorEvalContext::new(tz, series_timeframe))
}

fn indicator_node_series_with_state(
    node: &RuntimeGraphNode,
    plan_params: &BTreeMap<String, Value>,
    candles: &[Candle],
    series_context: Option<&RuntimeSeriesContext>,
    through: Option<i64>,
    state: Option<&BTreeMap<String, Value>>,
    tail_from: usize,
) -> Option<(String, Vec<f64>)> {
    let base_timeframe = series_context
        .map(|context| context.base_timeframe.as_str())
        .unwrap_or("1d");
    let alias = read_string(&node.data, "alias")?;
    let indicator_id = read_string(&node.data, "indicator_id")?;
    let output = read_string(&node.data, "output").unwrap_or_else(|| "value".to_string());
    let series_ref = node_series_ref(node, base_timeframe);
    let mut eval_ctx = indicator_eval_context(series_context, state, &series_ref.timeframe);
    let Some(source_candles) = requested_source_candles(candles, series_context, &series_ref, base_timeframe) else {
        return Some((alias, vec![f64::NAN; candles.len()]));
    };
    // The tail start indexes the evaluated base candles; any other source or a
    // bounded `through` keeps the full range.
    if let Some(ctx) = eval_ctx.as_mut() {
        if through.is_none() && std::ptr::eq(source_candles, candles) {
            ctx.eval_from = tail_from;
        }
    }
    let source_candles = match through {
        Some(end) => &source_candles[..source_candles.partition_point(|c| c.ts <= end)],
        None => source_candles,
    };
    let source_series = indicator_series_over(
        node, &indicator_id, &output, plan_params, source_candles, series_context, state, eval_ctx.as_ref(), 0,
    );
    let series = if std::ptr::eq(source_candles, candles) {
        source_series
    } else {
        align_series_to_base(source_candles, &source_series, candles)
    };
    Some((alias, series))
}

/// Series of one indicator node over `source_candles`. A node whose params carry
/// `source` (price field or an ancestor alias embedded as `source_node`) feeds that
/// series to the single-series indicator, starting at the first finite parent value.
#[allow(clippy::too_many_arguments)]
fn indicator_series_over(
    node: &RuntimeGraphNode,
    indicator_id: &str,
    output: &str,
    plan_params: &BTreeMap<String, Value>,
    source_candles: &[Candle],
    series_context: Option<&RuntimeSeriesContext>,
    state: Option<&BTreeMap<String, Value>>,
    eval_ctx: Option<&crate::indicator_context::IndicatorEvalContext>,
    depth: usize,
) -> Vec<f64> {
    let indicator_id = indicator_id.to_string();
    let output = output.to_string();
    let eval_ctx = eval_ctx.cloned();
    let params = node
        .data
        .get("params")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let named_params = params
        .iter()
        .map(|(name, value)| (name.clone(), resolve_param_value(value, plan_params)))
        .collect::<BTreeMap<_, _>>();
    let mapped = resolve_indicator(&indicator_id, &output, &named_params);
    if let Some(chained) = chained_source_series(
        node, &named_params, mapped.as_ref(), plan_params, source_candles, series_context, state, eval_ctx.as_ref(), depth,
    ) {
        return chained;
    }
    let own_series = if matches!(indicator_id.as_str(), "beta" | "alpha") {
        let period = named_params
            .get("period")
            .and_then(value_as_f64)
            .filter(|value| value.is_finite() && *value >= 2.0)
            .map(|value| value.round() as usize)
            .unwrap_or(252);
        series_context
            .and_then(|context| context.benchmarks.get(&node.id))
            .map(|benchmark| {
                benchmark_indicator_series(
                    source_candles,
                    &benchmark.candles,
                    period,
                    indicator_id == "alpha",
                )
            })
            .unwrap_or_else(|| vec![f64::NAN; source_candles.len()])
    } else if indicator_id == "price_source" {
        price_series(&output, source_candles)
    } else if let Some(mapped) = mapped {
        if matches!(
            mapped.name.as_str(),
            "open" | "high" | "low" | "close" | "volume" | "change"
        ) {
            price_series(&mapped.name, source_candles)
        } else if super::model::INVESTOR_FLOW_INDICATOR_IDS
            .iter()
            .any(|id| mapped.name.strip_suffix("_qty").or_else(|| mapped.name.strip_suffix("_consecutive")).unwrap_or(&mapped.name) == *id)
        {
            let period = mapped.params.first().copied().filter(|p| p.is_finite() && *p >= 1.0).map(|p| p as usize).unwrap_or(0);
            let base_tf = series_context.map(|c| c.base_timeframe.as_str()).unwrap_or("1d");
            let intraday = crate::indicator_context::is_intraday_timeframe(&node_series_ref(node, base_tf).timeframe);
            match series_context.and_then(|c| c.investor_flow.as_deref()) {
                Some(rows) => indicators::investor_flow_indicator_series(source_candles, intraday, rows, &mapped.name, period),
                None => vec![f64::NAN; source_candles.len()],
            }
        } else if let Some(series) = state
            .and_then(|state| opening_range_session_series(&mapped.name, &mapped.params, source_candles, state))
            .or_else(|| {
                state.and_then(|state| {
                    time_window_guard_session_series(&mapped.name, &mapped.params, source_candles, series_context, state)
                })
            })
        {
            series
        } else {
            dsl::resolve_series_with_context(
                &Operand::Indicator {
                    name: mapped.name,
                    params: mapped.params,
                },
                source_candles,
                eval_ctx.as_ref(),
            )
        }
    } else {
        dsl::resolve_series_with_context(
            &Operand::Indicator {
                name: indicator_id,
                params: Vec::new(),
            },
            source_candles,
            eval_ctx.as_ref(),
        )
    };
    own_series
}

/// `source` other than the default close: price field or a linked parent indicator.
#[allow(clippy::too_many_arguments)]
fn chained_source_series(
    node: &RuntimeGraphNode,
    named_params: &BTreeMap<String, Value>,
    mapped: Option<&crate::indicator_map::ResolvedIndicator>,
    plan_params: &BTreeMap<String, Value>,
    source_candles: &[Candle],
    series_context: Option<&RuntimeSeriesContext>,
    state: Option<&BTreeMap<String, Value>>,
    eval_ctx: Option<&crate::indicator_context::IndicatorEvalContext>,
    depth: usize,
) -> Option<Vec<f64>> {
    let mapped = mapped?;
    let indicator_id = read_string(&node.data, "indicator_id")?;
    if !crate::indicator_map::SOURCE_CAPABLE_INDICATORS.contains(&indicator_id.as_str()) {
        return None;
    }
    let source = named_params.get("source")?.as_str()?.trim().to_string();
    if source.is_empty() || source.eq_ignore_ascii_case("close") {
        return None;
    }
    let values: Vec<f64> = if crate::indicator_map::is_builtin_source(&source) {
        let field = source.to_ascii_lowercase();
        source_candles
            .iter()
            .map(|c| match field.as_str() {
                "open" => c.open,
                "high" => c.high,
                "low" => c.low,
                "volume" => c.volume,
                "hl2" => (c.high + c.low) / 2.0,
                "hlc3" => (c.high + c.low + c.close) / 3.0,
                "ohlc4" => (c.open + c.high + c.low + c.close) / 4.0,
                _ => c.close,
            })
            .collect()
    } else {
        let parent_data = node.data.get("source_node").and_then(Value::as_object);
        let (Some(parent_data), true) = (parent_data, depth < 32) else {
            return Some(vec![f64::NAN; source_candles.len()]);
        };
        let parent = RuntimeGraphNode {
            id: format!("{}::source", node.id),
            kind: "indicator".to_string(),
            title: source.clone(),
            data: parent_data.clone(),
        };
        let parent_id = read_string(&parent.data, "indicator_id").unwrap_or_default();
        let parent_output = read_string(&parent.data, "output").unwrap_or_else(|| "value".to_string());
        indicator_series_over(
            &parent, &parent_id, &parent_output, plan_params, source_candles, series_context, state, eval_ctx, depth + 1,
        )
    };
    Some(
        crate::indicators::compute_on_finite_tail(&mapped.name, &mapped.params, &values)
            .unwrap_or_else(|| vec![f64::NAN; source_candles.len()]),
    )
}

// Only the evaluation's own base series may use the current candles. A declared
// auxiliary coordinate must never calculate with another symbol/timeframe.
fn requested_source_candles<'a>(
    candles: &'a [Candle], context: Option<&'a RuntimeSeriesContext>,
    wanted: &RuntimeSeriesRef, base_timeframe: &str,
) -> Option<&'a [Candle]> {
    context.and_then(|c| c.series.get(wanted)).map(Vec::as_slice)
        .or_else(|| (wanted.target == "self" && wanted.timeframe == base_timeframe).then_some(candles))
}

pub(crate) fn missing_closed_series_messages(
    plan: &RuntimeGraphPlan, base_timeframe: &str, context: Option<&RuntimeSeriesContext>,
) -> Vec<String> {
    let mut missing = super::model::collect_historical_closed_series_refs(plan, base_timeframe)
        .into_iter()
        .filter(|r| !(r.target == "self" && r.timeframe == base_timeframe))
        .filter(|r| context.and_then(|c| c.series.get(r)).is_none_or(Vec::is_empty))
        .collect::<Vec<_>>();
    missing.sort_by(|a,b| (&a.target,&a.timeframe).cmp(&(&b.target,&b.timeframe)));
    missing.into_iter().map(|r| format!("비교 계열 {}@{} 자료 없음: 해당 조건을 값 없이 평가했습니다.",r.target,r.timeframe)).collect()
}

fn build_indicator_cache(
    plan: &RuntimeGraphPlan,
    candles: &[Candle],
    series_context: Option<&RuntimeSeriesContext>,
) -> HashMap<String, Vec<f64>> {
    build_indicator_cache_with_state(plan, candles, series_context, None)
}

/// `state` only carries the `__n2_*` market keys that pick the minute indicator
/// definitions (the evaluation's own state is not built yet at cache time).
fn build_indicator_cache_with_state(
    plan: &RuntimeGraphPlan,
    candles: &[Candle],
    series_context: Option<&RuntimeSeriesContext>,
    state: Option<&BTreeMap<String, Value>>,
) -> HashMap<String, Vec<f64>> {
    build_indicator_cache_tail(plan, candles, series_context, state, true)
}

/// The cache is read at the last candle (the evaluation cursor) and at the look-back
/// offsets the plan's conditions use, so a minute divergence only needs those bars
/// (`use_tail`); `false` computes every bar (equivalence checks).
fn build_indicator_cache_tail(
    plan: &RuntimeGraphPlan,
    candles: &[Candle],
    series_context: Option<&RuntimeSeriesContext>,
    state: Option<&BTreeMap<String, Value>>,
    use_tail: bool,
) -> HashMap<String, Vec<f64>> {
    let tails = if use_tail { tail_offsets::tail_read_offsets(plan) } else { HashMap::new() };
    let mut cache = HashMap::new();
    for node in plan.nodes.values().filter(|node| node.kind == "indicator") {
        let tail_from = tails.get(&node.id).map_or(0, |offset| tail_offsets::tail_start(candles.len(), *offset));
        if let Some((alias, series)) = indicator_node_series_with_state(
            node, &plan.params, candles, series_context, None, state, tail_from,
        ) {
            cache.insert(alias, series);
        }
    }
    cache
}

/// Whether a dsl indicator (lowercased `resolve_series` operand name) is
/// *prefix-stable*: computing it once over the full candle range and reading index
/// `i` gives bitwise the same value as computing it over the prefix `[0..=i]`.
/// This holds for every indicator whose implementation is a pure left-to-right
/// recursion or fixed lookback window (output `[i]` depends only on inputs
/// `[..=i]`, and NaN warmup guards trigger at fixed absolute indices).
///
/// Audited per indicator in `indicators.rs`:
/// - rolling windows / pointwise maps (`sma`, `bbands`, `stoch %K`, `roc`,
///   `momentum`, `ibs`, `rolling/shifted high-low`, `vwap`, `volume_*`, `ma_gap_*`,
///   `range_compression`, `lower_high/higher_low_count`, `*_level`,
///   `time_window_guard_*`) read a fixed window ending at `i`;
/// - seeded recursions (`ema`, Wilder `rsi`/`atr`/`adx`, `sar`, `macd` + signal,
///   `stoch %D`) seed from the same fixed leading bars (SMA of bars
///   `[0..period)` etc.), so the prefix recursion replays the identical
///   float-op sequence;
/// - session-scan indicators (`opening_range_*`) freeze on a forward scan;
/// - composites (`atr_trailing_stop`, `rsi_regime_*`, `adaptive_exit_*`,
///   `supercycle_*`, `ema_distance_pct`) are pointwise over the above;
/// - `higher_tf_*` only emits *completed* buckets and maps bar `i` to the last
///   bucket completed at or before `i`, so the bucket series over a prefix is a
///   prefix of the full bucket series.
///
/// NOT listed (⇒ per-prefix recompute): the divergence family
/// (`macd/rsi/stochastic_divergence_*`) — its pivot confirmation checks
/// `index + span >= values.len()`, so a pivot near the end of a prefix is not yet
/// confirmed but becomes confirmed with more data; precomputing over the full
/// range would leak future confirmation into earlier bars. Unknown names also
/// return `false` (fail-safe for indicators added later): they fall back to the
/// per-prefix path, which is always correct.
fn dsl_indicator_prefix_stable(name: &str) -> bool {
    matches!(
        name,
        "ma" | "sma"
            | "ema"
            | "ad" | "adl" | "adxr" | "adx_plus_di" | "adx_minus_di" | "cho" | "cmf"
            | "force" | "kvo" | "kvo_signal" | "mfi" | "natr" | "supertrend"
            | "kst" | "kst_signal" | "ppo" | "ppo_signal" | "ppo_hist"
            | "schaff" | "stochrsi" | "stochrsi_k" | "stochrsi_d"
            | "tsi" | "tsi_signal" | "ultosc" | "regression" | "regression_slope" | "regression_intercept"
            | "ao" | "bop" | "cmo" | "coppock" | "dpo"
            | "fisher" | "logr" | "trix" | "mass_index" | "chop"
            | "alma" | "dema" | "frama" | "hma" | "kama" | "lwma"
            | "t3" | "tema" | "trima" | "vidya" | "wma" | "zlema"
            | "rsi"
            | "roc"
            | "returns"
            | "momentum"
            | "macd"
            | "macd_signal"
            | "macd_hist"
            | "bb_upper"
            | "bb_middle"
            | "bb_lower"
            | "bb_percent_b"
            | "bb_bandwidth"
            | "session_vwap"
            | "volume_ema"
            | "turnover"
            | "foreign_net_buy" | "inst_net_buy" | "retail_net_buy"
            | "foreign_net_buy_qty" | "inst_net_buy_qty" | "retail_net_buy_qty"
            | "foreign_net_buy_consecutive" | "inst_net_buy_consecutive" | "retail_net_buy_consecutive"
            | "supertrend_direction"
            | "atr"
            | "atr_trailing_stop"
            | "adx"
            | "sar"
            | "ibs"
            | "vwap"
            | "std"
            | "variance"
            | "disparity"
            | "apo"
            | "midpoint"
            | "cci"
            | "williams_r"
            | "midprice"
            | "aroon"
            | "aroon_up"
            | "aroon_down"
            | "donchian_upper"
            | "donchian_lower"
            | "keltner_upper"
            | "keltner_middle"
            | "keltner_lower"
            | "accbands_upper"
            | "accbands_middle"
            | "accbands_lower"
            | "vortex_plus"
            | "vortex_minus"
            | "pivot_high"
            | "pivot_low"
            | "obv"
            | "vwma"
            | "eom"
            | "rvi"
            | "ichimoku_tenkan"
            | "ichimoku_kijun"
            | "ichimoku_senkou_a"
            | "ichimoku_senkou_b"
            | "ichimoku_chikou"
            | "augen"
            | "volatility_ind"
            | "consecutive_up"
            | "consecutive_down"
            | "volume_sma"
            | "volume_ratio"
            | "volume_spike"
            | "ema_distance_pct"
            | "ma_gap_pct"
            | "ma_gap_change_pct"
            | "range_compression"
            | "lower_high_count"
            | "higher_low_count"
            | "rsi_regime_bull"
            | "rsi_regime_bear"
            | "adaptive_exit_trail_level"
            | "adaptive_exit_inhibit_exit"
            | "adaptive_exit_allow_exit"
            | "adaptive_exit_overheat_exit"
            | "adaptive_exit_bull_mode"
            | "adaptive_exit_trail_pct"
            | "supercycle_regime_active"
            | "supercycle_regime_score"
            | "higher_tf_ema"
            | "higher_tf_rsi_regime_bull"
            | "higher_tf_rsi_regime_bear"
            | "stoch_k"
            | "stoch_d"
            | "highest"
            | "max"
            | "maximum"
            | "lowest"
            | "min"
            | "minimum"
            | "highest_high"
            | "lowest_low"
            | "opening_range_high"
            | "opening_range_low"
            | "opening_range_mid"
            | "opening_range_range_pct"
            | "time_window_guard_allow_entry"
            | "time_window_guard_force_exit"
            | "time_window_guard_overnight_allowed"
            | "high_pullback_level"
            | "low_rebound_level"
            | "high_breakout_level"
    )
}

/// Precomputed indicator cache for a bar-by-bar replay over a fixed candle array
/// (graph strategy preview). Instead of re-running `resolve_series` over the
/// growing prefix for every indicator on every bar (O(N²)), each series is
/// computed ONCE over the full range and indexed per bar. This is valid because
/// every interpreter read of the cache is cursor-bounded (`operand_series` /
/// `ExpressionContext::indicator_at` only read indices `<= candles.len()-1` of the
/// current prefix), so a longer-than-prefix series yields identical values as long
/// as entries at indices `<= i` match the prefix computation. Two cases:
/// - context-sourced series (external symbol/timeframe): the source candles are a
///   *fixed* full array on every bar already, and `align_series_to_base` is a
///   left-to-right scan whose output at base index `j` depends only on base
///   candles `[..=j]` — aligning once to the full base is bitwise identical;
/// - self-sourced series: precomputed only when `dsl_indicator_prefix_stable`
///   proves full-range-then-index == prefix value; otherwise (divergence family)
///   the alias is recomputed per prefix, exactly like the old code path.
pub(crate) struct ReplayIndicatorCache {
    cache: HashMap<String, Vec<f64>>,
    /// Node ids of indicator nodes whose alias must be recomputed per prefix.
    prefix_dependent: Vec<String>,
    /// Look-back offsets of minute divergence nodes (see `tail_offsets`).
    tails: HashMap<String, usize>,
}

pub(crate) fn build_replay_indicator_cache(
    plan: &RuntimeGraphPlan,
    candles: &[Candle],
    series_context: Option<&RuntimeSeriesContext>,
) -> ReplayIndicatorCache {
    build_replay_indicator_cache_with_state(plan, candles, series_context, None)
}

/// Same replay cache with the run's evaluation state (`__n2_session_timezone`,
/// `__n2_market_session`, `__historical_date_bars`). Session-scoped indicators
/// (`opening_range_*`, `time_window_guard_*`, minute `obv`/divergence/`higher_tf_*`,
/// `session_vwap`) use it instead of the session-blind defaults.
pub(crate) fn build_replay_indicator_cache_with_state(
    plan: &RuntimeGraphPlan,
    candles: &[Candle],
    series_context: Option<&RuntimeSeriesContext>,
    state: Option<&BTreeMap<String, Value>>,
) -> ReplayIndicatorCache {
    let base_timeframe = series_context
        .map(|context| context.base_timeframe.as_str())
        .unwrap_or("1d");
    // Deduplicate by alias first: with duplicate aliases the plain cache builder
    // lets the LAST node in `plan.nodes.values()` iteration order win the insert,
    // so only that winner may define the alias here as well.
    let mut winners: HashMap<String, &RuntimeGraphNode> = HashMap::new();
    for node in plan.nodes.values().filter(|node| node.kind == "indicator") {
        let Some(alias) = read_string(&node.data, "alias") else {
            continue;
        };
        if read_string(&node.data, "indicator_id").is_none() {
            continue;
        }
        winners.insert(alias, node);
    }

    let mut cache = HashMap::new();
    let mut prefix_dependent = Vec::new();
    for node in winners.into_values() {
        let indicator_id = read_string(&node.data, "indicator_id").unwrap_or_default();
        let output = read_string(&node.data, "output").unwrap_or_else(|| "value".to_string());
        let params = node
            .data
            .get("params")
            .and_then(Value::as_object)
            .map(|params| {
                params
                    .iter()
                    .map(|(name, value)| (name.clone(), resolve_param_value(value, &plan.params)))
                    .collect::<BTreeMap<_, _>>()
            })
            .unwrap_or_default();
        let runtime_name = resolve_indicator(&indicator_id, &output, &params)
            .map(|resolved| resolved.name)
            .unwrap_or_else(|| indicator_id.clone());
        let series_ref = node_series_ref(node, base_timeframe);
        let context_sourced = series_context
            .map(|context| {
                context.series.contains_key(&series_ref)
                    || context.benchmarks.contains_key(&node.id)
            })
            .unwrap_or(false);
        let stable = context_sourced
            || indicator_id == "price_source"
            || crate::candlestick::native_warmup(&runtime_name).is_some()
            || runtime_name == "change"
            || dsl_indicator_prefix_stable(&runtime_name.to_lowercase());
        let stable = stable && source_chain_prefix_stable(&node.data, &plan.params, 0);
        if stable {
            if let Some((alias, series)) =
                indicator_node_series_with_state(node, &plan.params, candles, series_context, None, state, 0)
            {
                cache.insert(alias, series);
            }
        } else {
            prefix_dependent.push(node.id.clone());
        }
    }
    ReplayIndicatorCache {
        cache,
        prefix_dependent,
        tails: tail_offsets::tail_read_offsets(plan),
    }
}

impl ReplayIndicatorCache {
    /// Refresh the prefix-dependent aliases for the prefix ending at the current
    /// bar and return the cache to evaluate against. Precomputed aliases are
    /// shared untouched across bars (O(1) per bar); prefix-dependent aliases run
    /// the exact same per-prefix computation as the plain cache builder.
    pub(crate) fn for_prefix(
        &mut self,
        plan: &RuntimeGraphPlan,
        prefix: &[Candle],
        series_context: Option<&RuntimeSeriesContext>,
    ) -> &HashMap<String, Vec<f64>> {
        self.for_prefix_with_state(plan, prefix, series_context, None)
    }

    pub(crate) fn for_prefix_with_state(
        &mut self,
        plan: &RuntimeGraphPlan,
        prefix: &[Candle],
        series_context: Option<&RuntimeSeriesContext>,
        state: Option<&BTreeMap<String, Value>>,
    ) -> &HashMap<String, Vec<f64>> {
        for node_id in &self.prefix_dependent {
            let Some(node) = plan.nodes.get(node_id) else {
                continue;
            };
            let tail_from = self
                .tails
                .get(node_id)
                .map_or(0, |offset| tail_offsets::tail_start(prefix.len(), *offset));
            if let Some((alias, series)) = indicator_node_series_with_state(
                node, &plan.params, prefix, series_context, None, state, tail_from,
            ) {
                self.cache.insert(alias, series);
            }
        }
        &self.cache
    }
}

/// A chained indicator is only as prefix-stable as every ancestor it reads.
fn source_chain_prefix_stable(data: &Map<String, Value>, plan_params: &BTreeMap<String, Value>, depth: usize) -> bool {
    let Some(parent) = data.get("source_node").and_then(Value::as_object) else {
        return true;
    };
    if depth >= 32 {
        return false;
    }
    let id = read_string(parent, "indicator_id").unwrap_or_default();
    let output = read_string(parent, "output").unwrap_or_else(|| "value".to_string());
    let params = parent
        .get("params")
        .and_then(Value::as_object)
        .map(|p| p.iter().map(|(k, v)| (k.clone(), resolve_param_value(v, plan_params))).collect::<BTreeMap<_, _>>())
        .unwrap_or_default();
    let name = resolve_indicator(&id, &output, &params).map(|r| r.name).unwrap_or(id);
    dsl_indicator_prefix_stable(&name.to_lowercase()) && source_chain_prefix_stable(parent, plan_params, depth + 1)
}

fn operand_series<'cache>(
    data: &Map<String, Value>,
    prefix: &str,
    candles: &[Candle],
    indicator_cache: &'cache HashMap<String, Vec<f64>>,
    series_context: Option<&RuntimeSeriesContext>,
    fundamentals: &BTreeMap<String, f64>,
    state: &BTreeMap<String, Value>,
) -> Cow<'cache, [f64]> {
    let operand_type = read_string(data, &format!("{prefix}_type")).unwrap_or_default();
    match operand_type.as_str() {
        // 테마 E §1.5 Layer1: a `fund.*` value/quality screen operand resolves to a
        // flat series of the fundamental (NaN when missing → condition fails closed
        // via the caller's NaN guard, so a stock without data never trades).
        "fundamental" => {
            let field =
                read_string(data, &format!("{prefix}_fundamental_field")).unwrap_or_default();
            let close = candles.last().map(|c| c.close);
            let value = super::expression::fundamental_value(&field, fundamentals, close)
                .unwrap_or(f64::NAN);
            Cow::Owned(vec![value; candles.len()])
        }
        // 당일(세션) 집계: 고가/저가/시가/거래대금/거래량/등락률 (급등주 탐색).
        "session" => {
            let field = read_string(data, &format!("{prefix}_session_field")).unwrap_or_default();
            if state.get("__historical_replay").and_then(Value::as_bool) == Some(true) {
                return Cow::Owned(super::expression::historical_session_series(candles, &field, state));
            }
            let value = super::expression::session_field_value_with_state(candles, &field, state)
                .unwrap_or(f64::NAN);
            Cow::Owned(vec![value; candles.len()])
        }
        // Trading-date weekday per bar (Mon=1..Sun=7), same date rule as `session.*`.
        "calendar" => {
            use chrono::Datelike;
            let field = read_string(data, &format!("{prefix}_calendar_field")).unwrap_or_default();
            if field != "weekday" {
                return Cow::Owned(vec![f64::NAN; candles.len()]);
            }
            Cow::Owned(
                candles
                    .iter()
                    .map(|candle| {
                        super::expression::session_trading_date(candle.ts, state)
                            .map_or(f64::NAN, |date| f64::from(date.weekday().number_from_monday()))
                    })
                    .collect(),
            )
        }
        "event" => {
            let field = read_string(data, &format!("{prefix}_event_field")).unwrap_or_default();
            let value = state
                .get(&format!("event.{field}"))
                .and_then(value_as_f64)
                .unwrap_or(f64::NAN);
            Cow::Owned(vec![value; candles.len()])
        }
        "indicator" => {
            let alias = read_string(data, &format!("{prefix}_indicator_alias")).unwrap_or_default();
            indicator_cache
                .get(&alias)
                .map(|series| Cow::Borrowed(series.as_slice()))
                .unwrap_or_else(|| Cow::Owned(vec![f64::NAN; candles.len()]))
        }
        "price" => {
            let field = read_string(data, &format!("{prefix}_price_field"))
                .unwrap_or_else(|| "close".to_string());
            let base_timeframe = series_context
                .map(|context| context.base_timeframe.as_str())
                .unwrap_or("1d");
            let target = read_string(data, &format!("{prefix}_series_target"))
                .unwrap_or_else(|| "self".to_string());
            let timeframe = read_string(data, &format!("{prefix}_series_timeframe"))
                .unwrap_or_else(|| "context".to_string());
            let series_ref = super::model::RuntimeSeriesRef {
                target: super::model::normalize_series_target(&target),
                timeframe: super::model::normalize_series_timeframe(&timeframe, base_timeframe),
            };
            let Some(source_candles) = requested_source_candles(candles, series_context, &series_ref, base_timeframe) else {
                return Cow::Owned(vec![f64::NAN; candles.len()]);
            };
            let source_series = price_series(&field, source_candles);
            Cow::Owned(if std::ptr::eq(source_candles, candles) {
                source_series
            } else {
                align_series_to_base(source_candles, &source_series, candles)
            })
        }
        "value" => {
            let value = data
                .get(&format!("{prefix}_value"))
                .and_then(value_as_f64)
                .unwrap_or(f64::NAN);
            Cow::Owned(vec![value; candles.len()])
        }
        _ => Cow::Owned(vec![f64::NAN; candles.len()]),
    }
}

fn condition_cursor_index(data: &Map<String, Value>, candles: &[Candle]) -> Option<usize> {
    if candles.is_empty() {
        return None;
    }
    let latest = candles.len() - 1;
    match read_string(data, "candle_reference").as_deref() {
        Some("closed_offset") => {
            let offset = data
                .get("candle_offset_bars")
                .and_then(value_as_f64)
                .filter(|value| value.is_finite() && *value >= 1.0)
                .map(|value| value as usize)
                .unwrap_or(1);
            latest.checked_sub(offset)
        }
        Some("forming") | Some("last_closed") | None => Some(latest),
        _ => Some(latest),
    }
}

fn entry_dependency_node_ids(plan: &RuntimeGraphPlan) -> HashSet<String> {
    let mut included = HashSet::new();
    let mut queue = plan
        .nodes
        .values()
        .filter(|node| {
            node.kind == "action"
                && node
                    .data
                    .get("action")
                    .and_then(Value::as_str)
                    .is_some_and(|action| matches!(action, "buy" | "scale_in"))
        })
        .map(|node| node.id.clone())
        .collect::<VecDeque<_>>();
    while let Some(node_id) = queue.pop_front() {
        if !included.insert(node_id.clone()) {
            continue;
        }
        for edge in plan.incoming.get(&node_id).into_iter().flatten() {
            queue.push_back(edge.source.clone());
        }
    }
    included
}

fn aligned_source_index(source_candles: &[Candle], base_ts: i64) -> Option<usize> {
    let index = source_candles.partition_point(|candle| candle.ts <= base_ts);
    index.checked_sub(1)
}

fn resolved_indicator_requirement_bars(
    node: &RuntimeGraphNode,
    plan: &RuntimeGraphPlan,
) -> Result<usize, String> {
    let indicator_id = read_string(&node.data, "indicator_id").unwrap_or_default();
    let output = read_string(&node.data, "output").unwrap_or_else(|| "value".to_string());
    let params = node
        .data
        .get("params")
        .and_then(Value::as_object)
        .map(|params| {
            params
                .iter()
                .map(|(name, value)| (name.clone(), resolve_param_value(value, &plan.params)))
                .collect::<BTreeMap<_, _>>()
        })
        .unwrap_or_default();
    let requirement =
        crate::c1_preparation::requirements::builder(&indicator_id, &output, &params, 0)
            .map_err(|error| format!("writer_receipt_requirement_unavailable:{error:?}"))?;
    usize::try_from(requirement.bars).map_err(|_| "writer_receipt_requirement_limit".to_string())
}

fn insert_price_slot(
    base_index: usize,
    base_candles: &[Candle],
    source_candles: &[Candle],
    slots: &mut BTreeSet<i64>,
) {
    let Some(base) = base_candles.get(base_index) else {
        return;
    };
    if let Some(source_index) = aligned_source_index(source_candles, base.ts) {
        slots.insert(source_candles[source_index].ts);
    }
}

fn insert_indicator_slots(
    base_index: usize,
    required_bars: usize,
    base_candles: &[Candle],
    source_candles: &[Candle],
    slots: &mut BTreeSet<i64>,
) {
    let Some(base) = base_candles.get(base_index) else {
        return;
    };
    let Some(source_end) = aligned_source_index(source_candles, base.ts) else {
        return;
    };
    let source_start = source_end.saturating_add(1).saturating_sub(required_bars);
    slots.extend(
        source_candles[source_start..=source_end]
            .iter()
            .map(|candle| candle.ts),
    );
}

/// Return the exact visible candle slots that entry-reachable conditions read
/// from one series. This deliberately shares the interpreter's cursor rules and
/// timestamp alignment instead of approximating them as a trailing bar count.
pub(crate) fn entry_observed_input_slots_for_series(
    plan: &RuntimeGraphPlan,
    base_timeframe: &str,
    base_candles: &[Candle],
    wanted: &RuntimeSeriesRef,
    source_candles: &[Candle],
) -> Result<BTreeSet<i64>, String> {
    let included = entry_dependency_node_ids(plan);
    if included.is_empty() || base_candles.is_empty() || source_candles.is_empty() {
        return Ok(BTreeSet::new());
    }
    let base_ref = RuntimeSeriesRef {
        target: "self".to_string(),
        timeframe: super::model::normalize_series_timeframe("context", base_timeframe),
    };
    let indicator_nodes = plan
        .nodes
        .values()
        .filter(|node| node.kind == "indicator")
        .filter_map(|node| read_string(&node.data, "alias").map(|alias| (alias, node)))
        .collect::<HashMap<_, _>>();
    let indicator_aliases = indicator_nodes.keys().cloned().collect::<HashSet<_>>();
    let mut slots = BTreeSet::new();

    for node in plan
        .nodes
        .values()
        .filter(|node| included.contains(&node.id) && node.kind == "condition")
    {
        let mode = read_string(&node.data, "mode").unwrap_or_else(|| "condition".to_string());
        if mode == "expression" {
            let Some(expression) = read_string(&node.data, "expression") else {
                continue;
            };
            let dependencies = super::expression::observed_series_dependencies(
                &expression,
                &plan.params,
                &indicator_aliases,
                base_candles.len(),
            )?;
            if *wanted == base_ref {
                for offset in dependencies.price_offsets {
                    if let Some(base_index) = offset
                        .checked_add(1)
                        .and_then(|count| base_candles.len().checked_sub(count))
                    {
                        insert_price_slot(base_index, base_candles, source_candles, &mut slots);
                    }
                }
            }
            for (alias, offsets) in dependencies.indicator_offsets {
                let Some(indicator) = indicator_nodes.get(&alias) else {
                    continue;
                };
                if node_series_ref(indicator, base_timeframe) != *wanted {
                    continue;
                }
                let required_bars = resolved_indicator_requirement_bars(indicator, plan)?;
                for offset in offsets {
                    if let Some(base_index) = offset
                        .checked_add(1)
                        .and_then(|count| base_candles.len().checked_sub(count))
                    {
                        insert_indicator_slots(
                            base_index,
                            required_bars,
                            base_candles,
                            source_candles,
                            &mut slots,
                        );
                    }
                }
            }
            continue;
        }

        let scoped_candles = if auxiliary_closed_offset_ref(node, base_timeframe).as_ref() == Some(wanted) {
            let end = base_candles.last().map(|c| c.ts).unwrap_or(i64::MIN);
            &source_candles[..source_candles.partition_point(|c| c.ts <= end)]
        } else {
            base_candles
        };
        let Some(cursor) = condition_cursor_index(&node.data, scoped_candles) else {
            continue;
        };
        let mut base_indices = vec![cursor];
        // Cross reads one bar before; temporal/trend/slope read `n - 1` bars before.
        let mut reach = super::model::condition_extra_lookback(&node.data);
        if read_string(&node.data, "operator")
            .is_some_and(|operator| operator.to_ascii_lowercase().contains("cross"))
        {
            reach += 1;
        }
        for back in 1..=reach {
            let Some(previous) = cursor.checked_sub(back) else { break };
            base_indices.push(previous);
        }
        for side in super::model::CONDITION_OPERANDS {
            match read_string(&node.data, &format!("{side}_type")).as_deref() {
                Some("price")
                    if condition_side_series_ref_for_receipt(node, side, base_timeframe)
                        == *wanted =>
                {
                    for base_index in &base_indices {
                        insert_price_slot(*base_index, scoped_candles, source_candles, &mut slots);
                    }
                }
                Some("indicator") => {
                    let Some(alias) = read_string(&node.data, &format!("{side}_indicator_alias"))
                    else {
                        continue;
                    };
                    let Some(indicator) = indicator_nodes.get(&alias) else {
                        continue;
                    };
                    if node_series_ref(indicator, base_timeframe) != *wanted {
                        continue;
                    }
                    let required_bars = resolved_indicator_requirement_bars(indicator, plan)?;
                    for base_index in &base_indices {
                        insert_indicator_slots(
                            *base_index,
                            required_bars,
                            scoped_candles,
                            source_candles,
                            &mut slots,
                        );
                    }
                }
                _ => {}
            }
        }
    }
    Ok(slots)
}

fn condition_side_series_ref_for_receipt(
    node: &RuntimeGraphNode,
    side: &str,
    base_timeframe: &str,
) -> RuntimeSeriesRef {
    let target = read_string(&node.data, &format!("{side}_series_target"))
        .or_else(|| read_string(&node.data, "series_target"))
        .unwrap_or_else(|| "self".to_string());
    let timeframe = read_string(&node.data, &format!("{side}_series_timeframe"))
        .or_else(|| read_string(&node.data, "series_timeframe"))
        .unwrap_or_else(|| "context".to_string());
    RuntimeSeriesRef {
        target: super::model::normalize_series_target(&target),
        timeframe: super::model::normalize_series_timeframe(&timeframe, base_timeframe),
    }
}

/// Live auxiliary offsets count completed source bars, just as replay does.
/// Same-series offsets, last_closed, forming and expressions keep their live path.
fn auxiliary_closed_offset_ref(
    node: &RuntimeGraphNode,
    base_timeframe: &str,
) -> Option<RuntimeSeriesRef> {
    if read_string(&node.data, "candle_reference").as_deref() != Some("closed_offset")
        || read_string(&node.data, "mode").as_deref() == Some("expression")
    {
        return None;
    }
    let series_ref = node_series_ref(node, base_timeframe);
    (series_ref.target != "self" || series_ref.timeframe != base_timeframe).then_some(series_ref)
}

fn evaluate_scoped_condition_node(
    node: &RuntimeGraphNode,
    plan: &RuntimeGraphPlan,
    candles: &[Candle],
    indicator_cache: &HashMap<String, Vec<f64>>,
    state: &BTreeMap<String, Value>,
    series_context: Option<&RuntimeSeriesContext>,
    fundamentals: &BTreeMap<String, f64>,
) -> Result<bool, String> {
    evaluate_scoped_condition_tri(node, plan, candles, indicator_cache, state, series_context, fundamentals)
        .map(|value| value == Some(true))
}

fn evaluate_scoped_condition_tri(
    node: &RuntimeGraphNode,
    plan: &RuntimeGraphPlan,
    candles: &[Candle],
    indicator_cache: &HashMap<String, Vec<f64>>,
    state: &BTreeMap<String, Value>,
    series_context: Option<&RuntimeSeriesContext>,
    fundamentals: &BTreeMap<String, f64>,
) -> Result<Option<bool>, String> {
    let params = &plan.params;
    let historical = state.get("__historical_replay").and_then(Value::as_bool) == Some(true);
    let base_timeframe = series_context.map(|c| c.base_timeframe.as_str()).unwrap_or("1d");
    if !historical && auxiliary_closed_offset_ref(node, base_timeframe).is_none() {
        return evaluate_condition_tri(
            node, candles, indicator_cache, state, params, series_context, fundamentals,
        );
    }
    // U9: source timestamps are completion times supplied by the replay loader.
    let end = candles.last().map(|c| c.ts).unwrap_or(i64::MIN);
    let base_candles = candles;
    let source = series_context.and_then(|context| {
        context.series.get(&node_series_ref(node, &context.base_timeframe))
    });
    // A live auxiliary offset cannot fall back to unrelated base candles.
    if !historical && source.is_none() {
        return Ok(None);
    }
    let candles = source.map(|source| {
        &source[..source.partition_point(|c| c.ts <= end)]
    }).unwrap_or(candles);
    // C2: `forming` evaluates the in-progress period aggregated from stored
    // lower-timeframe rows up to this base bar; no row -> no value for this node.
    let forming_store: Vec<Candle>;
    let forming_context: RuntimeSeriesContext;
    let (candles, series_context) = match series_context.filter(|_| {
        historical && read_string(&node.data, "candle_reference").as_deref() == Some("forming")
    }) {
        Some(context) => {
            let series_ref = node_series_ref(node, &context.base_timeframe);
            match context.forming.get(&series_ref) {
                Some(bars) => {
                    let Some(bar) = bars.binary_search_by_key(&end, |c| c.ts).ok().map(|i| bars[i]) else {
                        context.forming_missing.lock().unwrap().insert((node.id.clone(), end));
                        return Ok(None);
                    };
                    let mut closed = candles.to_vec();
                    if closed.last().is_some_and(|c| c.ts == end) {
                        closed.pop();
                    }
                    closed.push(bar);
                    forming_store = closed;
                    let inputs = super::model::condition_input_series_refs(plan, node, &context.base_timeframe);
                    forming_context = {
                        // Keep other operands, indicators and benchmark bindings intact.
                        // The forming map is only read above, never by the scoped consumers.
                        let mut scoped = RuntimeSeriesContext {
                            base_timeframe: context.base_timeframe.clone(),
                            series: context.series.clone(),
                            benchmarks: context.benchmarks.clone(),
                            benchmark_errors: context.benchmark_errors.clone(),
                            forming_missing: context.forming_missing.clone(),
                            market: context.market.clone(),
                            ..Default::default()
                        };
                        let base_ref = RuntimeSeriesRef::new("self", &context.base_timeframe);
                        if inputs.contains(&base_ref) {
                            scoped.series.entry(base_ref).or_insert_with(|| base_candles.to_vec());
                        }
                        scoped.series.insert(series_ref, forming_store.clone());
                        scoped
                    };
                    if inputs.iter().any(|r| !forming_context.series.get(r)
                            .is_some_and(|rows| rows.first().is_some_and(|c| c.ts <= end)))
                    {
                        context.forming_missing.lock().unwrap().insert((node.id.clone(), end));
                        return Ok(None);
                    }
                    (forming_store.as_slice(), Some(&forming_context))
                }
                None if series_ref == RuntimeSeriesRef::new("self", &context.base_timeframe) => (candles, series_context),
                None => {
                    context.forming_missing.lock().unwrap().insert((node.id.clone(), end));
                    return Ok(None);
                }
            }
        }
        None => (candles, series_context),
    };
    // Expressions refer to aliases directly, without left/right alias fields.
    let expression = read_string(&node.data, "mode").as_deref() == Some("expression");
    let aliases: Vec<_> = [
        "left_indicator_alias",
        "right_indicator_alias",
        "low_indicator_alias",
        "high_indicator_alias",
    ]
    .iter()
    .filter_map(|key| read_string(&node.data, key)).collect();
    let scoped_cache: HashMap<String, Vec<f64>> = plan.nodes.values()
        .filter(|n| n.kind == "indicator")
        .filter(|n| expression || read_string(&n.data, "alias").is_some_and(|a| aliases.contains(&a)))
        .filter_map(|n| indicator_node_series_with_state(n, params, candles, series_context, Some(end), Some(state), 0))
        .collect();
    evaluate_condition_tri(node, candles, &scoped_cache, state, params, series_context, fundamentals)
}

fn evaluate_condition_node(
    node: &RuntimeGraphNode,
    candles: &[Candle],
    indicator_cache: &HashMap<String, Vec<f64>>,
    state: &BTreeMap<String, Value>,
    params: &BTreeMap<String, Value>,
    series_context: Option<&RuntimeSeriesContext>,
    fundamentals: &BTreeMap<String, f64>,
) -> Result<bool, String> {
    evaluate_condition_tri(node, candles, indicator_cache, state, params, series_context, fundamentals)
        .map(|value| value == Some(true))
}

/// Kleene result: `Some(bool)` or `None` (unknown: NaN, missing history, missing data).
/// `negate` wraps the whole result including `temporal`, but unknown stays unknown, so
/// `NOT(unknown)` can never open a position.
fn evaluate_condition_tri(
    node: &RuntimeGraphNode,
    candles: &[Candle],
    indicator_cache: &HashMap<String, Vec<f64>>,
    state: &BTreeMap<String, Value>,
    params: &BTreeMap<String, Value>,
    series_context: Option<&RuntimeSeriesContext>,
    fundamentals: &BTreeMap<String, f64>,
) -> Result<Option<bool>, String> {
    let result = evaluate_condition_core(
        node, candles, indicator_cache, state, params, series_context, fundamentals,
    )?;
    let negate = node.data.get("negate").and_then(Value::as_bool) == Some(true);
    Ok(result.map(|value| value ^ negate))
}

/// Trend slope per bar over `n` bars: `(x[i] - x[i-(n-1)]) / (n-1)`; NaN until `n`
/// finite values exist (same definition as `trend_slope` in expressions).
fn slope_series(values: &[f64], n: usize) -> Vec<f64> {
    (0..values.len())
        .map(|i| {
            if i + 1 < n || values[i + 1 - n..=i].iter().any(|v| !v.is_finite()) {
                f64::NAN
            } else {
                (values[i] - values[i + 1 - n]) / (n - 1) as f64
            }
        })
        .collect()
}

fn evaluate_condition_core(
    node: &RuntimeGraphNode,
    candles: &[Candle],
    indicator_cache: &HashMap<String, Vec<f64>>,
    state: &BTreeMap<String, Value>,
    params: &BTreeMap<String, Value>,
    series_context: Option<&RuntimeSeriesContext>,
    fundamentals: &BTreeMap<String, f64>,
) -> Result<Option<bool>, String> {
    let mode = read_string(&node.data, "mode").unwrap_or_else(|| "condition".to_string());
    if mode == "expression" {
        let expression = read_string(&node.data, "expression")
            .ok_or_else(|| format!("expression node {} is missing expression", node.id))?;
        let Some(cursor) = condition_cursor_index(&node.data, candles) else {
            return Ok(None);
        };
        return eval_to_tri(
            &expression,
            &ExpressionContext {
                candles,
                state,
                params,
                indicator_series: indicator_cache,
                fundamentals,
                cursor,
            },
        );
    }
    let normalized_operator = crate::parser::normalization::operator_normalization(
        &serde_yaml::Value::from(read_string(&node.data, "operator").unwrap_or_default()), &node.id)?;
    let operator = normalized_operator.as_str().unwrap();
    if candles.is_empty() {
        return Ok(None);
    }
    let scalar_operand = |prefix: &str| -> Option<&Value> {
        match read_string(&node.data, &format!("{prefix}_type"))?.as_str() {
            "event" => {
                let field = read_string(&node.data, &format!("{prefix}_event_field"))?;
                state.get(&format!("event.{field}"))
            }
            "value" => node.data.get(&format!("{prefix}_value")),
            _ => None,
        }
    };
    let scalar_left = scalar_operand("left");
    let scalar_right = scalar_operand("right");
    let has_text_scalar = scalar_left.is_some_and(|value| value_as_f64(value).is_none())
        || scalar_right.is_some_and(|value| value_as_f64(value).is_none());
    if has_text_scalar {
        let Some(left) = scalar_left else {
            return Ok(None);
        };
        let Some(right) = scalar_right else {
            return Ok(None);
        };
        let matches = match (left.as_str(), right.as_str()) {
            (Some(left), Some(right)) => left.eq_ignore_ascii_case(right),
            _ => left == right,
        };
        return Ok(Some(match operator {
            "equal" => matches,
            "not_equal" => !matches,
            _ => false,
        }));
    }
    let series_of = |prefix: &str| {
        operand_series(
            &node.data,
            prefix,
            candles,
            indicator_cache,
            series_context,
            fundamentals,
            state,
        )
    };
    let bars_of = |key: &str| {
        node.data
            .get(key)
            .and_then(Value::as_u64)
            .map(|n| n as usize)
    };
    let left = series_of("left");
    let left: Cow<[f64]> = match bars_of("slope_bars") {
        Some(n) if n >= 2 => Cow::Owned(slope_series(&left, n)),
        _ => left,
    };
    let right = series_of("right");
    let (low, high) = if operator == "between" {
        (Some(series_of("low")), Some(series_of("high")))
    } else {
        (None, None)
    };
    let trend_bars = bars_of("lookback_bars").unwrap_or(0);
    let scale = |v| crate::parser::normalization::apply_scalar(v,
        node.data.get("compare_scalar").and_then(Value::as_f64),
        node.data.get("compare_operation").and_then(Value::as_str));
    // Predicate of the condition at one bar. Errors propagate (no silent false).
    let predicate_at = |index: usize| -> Result<Option<bool>, String> {
        let at = |series: &[f64], i: usize| series.get(i).copied().unwrap_or(f64::NAN);
        match operator {
            "rising" | "falling" => {
                if trend_bars < 2 {
                    return Err(format!("TREND_LOOKBACK_INVALID: {}", node.id));
                }
                if index + 1 < trend_bars {
                    return Ok(None);
                }
                let window = &left[index + 1 - trend_bars..=index];
                if window.iter().any(|v| !v.is_finite()) {
                    return Ok(None);
                }
                Ok(Some(window.windows(2).all(|pair| {
                    if operator == "rising" { pair[1] > pair[0] } else { pair[1] < pair[0] }
                })))
            }
            "between" => {
                let (Some(low), Some(high)) = (low.as_deref(), high.as_deref()) else {
                    return Err(format!("BETWEEN_BOUNDS_MISSING: {}", node.id));
                };
                let (lhs, lo, hi) = (at(&left, index), at(low, index), at(high, index));
                // Both ends inclusive; any non-finite operand is unknown.
                if !(lhs.is_finite() && lo.is_finite() && hi.is_finite()) {
                    return Ok(None);
                }
                Ok(Some(lhs >= lo && lhs <= hi))
            }
            _ => {
                if at(&left, index).is_nan() || at(&right, index).is_nan() {
                    return Ok(None);
                }
                let current_left = left[index];
                let current_right = scale(right[index]);
                if !current_left.is_finite() || !current_right.is_finite() { return Ok(None); }
                Ok(Some(match operator {
                    "greater_than" | "breaks" => current_left > current_right,
                    "less_than" => current_left < current_right,
                    "greater_equal" => current_left >= current_right,
                    "less_equal" => current_left <= current_right,
                    "equal" => (current_left - current_right).abs() < 1e-9,
                    "not_equal" => (current_left - current_right).abs() >= 1e-9,
                    "cross_above" => {
                        if index == 0 || !left[index - 1].is_finite() || !scale(right[index - 1]).is_finite() {
                            return Ok(None);
                        } else {
                            left[index - 1] <= scale(right[index - 1]) && current_left > current_right
                        }
                    }
                    "cross_below" => {
                        if index == 0 || !left[index - 1].is_finite() || !scale(right[index - 1]).is_finite() {
                            return Ok(None);
                        } else {
                            left[index - 1] >= scale(right[index - 1]) && current_left < current_right
                        }
                    }
                    _ => return Err(format!("OPERATOR_UNSUPPORTED: {}={operator}", node.id)),
                }))
            }
        }
    };
    let Some(index) = condition_cursor_index(&node.data, candles) else {
        return Ok(None);
    };
    let Some(kind) = read_string(&node.data, "temporal_kind") else {
        return predicate_at(index);
    };
    let bars = bars_of("temporal_bars").unwrap_or(0);
    if bars == 0 {
        return Err(format!("TEMPORAL_INVALID: {}", node.id));
    }
    // Not enough history for the whole window: unknown for both quantifiers.
    if index + 1 < bars {
        return Ok(None);
    }
    // Every bar is evaluated (no short-circuit) so an error on any bar surfaces.
    let values = (0..bars)
        .map(|k| predicate_at(index - k))
        .collect::<Result<Vec<_>, _>>()?;
    match kind.as_str() {
        "within_bars" => Ok(kleene_or(values)),
        "consecutive_bars" => Ok(kleene_and(values)),
        _ => Err(format!("TEMPORAL_INVALID: {}", node.id)),
    }
}

/// Kleene OR: any true -> true; else any unknown -> unknown; else false. Empty -> unknown.
fn kleene_or(values: impl IntoIterator<Item = Option<bool>>) -> Option<bool> {
    let mut unknown = false;
    let mut seen = false;
    for value in values {
        seen = true;
        match value {
            Some(true) => return Some(true),
            None => unknown = true,
            Some(false) => {}
        }
    }
    if !seen || unknown { None } else { Some(false) }
}

/// Kleene AND: any false -> false; else any unknown -> unknown; else true. Empty -> unknown.
fn kleene_and(values: impl IntoIterator<Item = Option<bool>>) -> Option<bool> {
    let mut unknown = false;
    let mut seen = false;
    for value in values {
        seen = true;
        match value {
            Some(false) => return Some(false),
            None => unknown = true,
            Some(true) => {}
        }
    }
    if !seen || unknown { None } else { Some(true) }
}

fn state_f64(state: &BTreeMap<String, Value>, key: &str) -> Option<f64> {
    match state.get(key) {
        Some(Value::Number(number)) => number.as_f64(),
        Some(Value::String(text)) => text.parse::<f64>().ok(),
        _ => None,
    }
}

/// Minutes elapsed in the selected session's market timezone. Legacy internal
/// tests without an N2 context retain KST; product entrypoints always inject the
/// contract timezone through `SessionEvaluationContext`.
fn minutes_of_day_selected(ts: i64, state: &BTreeMap<String, Value>) -> u32 {
    use chrono::{TimeZone, Timelike, Utc};
    let zone = state
        .get("__n2_session_timezone")
        .and_then(Value::as_str)
        .and_then(|value| value.parse::<chrono_tz::Tz>().ok())
        .unwrap_or(chrono_tz::Asia::Seoul);
    Utc.timestamp_opt(ts, 0)
        .single()
        .map(|value| {
            let local = value.with_timezone(&zone);
            local.hour() * 60 + local.minute()
        })
        .unwrap_or_default()
}

fn hhmm_to_minutes(raw: &str) -> Option<u32> {
    let (hours, minutes) = raw.trim().split_once(':')?;
    let hours: u32 = hours.trim().parse().ok()?;
    let minutes: u32 = minutes.trim().parse().ok()?;
    if hours > 23 || minutes > 59 {
        return None;
    }
    Some(hours * 60 + minutes)
}

fn within_time_window(now: u32, after: Option<&str>, before: Option<&str>) -> bool {
    let after = after.and_then(hhmm_to_minutes);
    let before = before.and_then(hhmm_to_minutes);
    match (after, before) {
        (Some(after), Some(before)) if after > before => now >= after || now <= before,
        (Some(after), Some(before)) => now >= after && now <= before,
        (Some(after), None) => now >= after,
        (None, Some(before)) => now <= before,
        (None, None) => true,
    }
}

/// Whether new entries (buy / scale_in) are allowed on the current bar given the
/// graph's entry trigger. N2 product callers provide the selected session
/// context; there is no KRX clock fallback in that path. Exits and risk remain
/// outside this entry-only gate.
fn entry_trigger_allows_bar(
    entry_trigger: &str,
    trigger_node: Option<&RuntimeGraphNode>,
    _candles: &[Candle],
    state: &BTreeMap<String, Value>,
    session_context: Option<&crate::session_evaluation::SessionEvaluationContext>,
) -> bool {
    match entry_trigger {
        "session_open" | "session_close" => {
            let Some(context) = session_context else {
                return false;
            };
            let (kind, field) = if entry_trigger == "session_open" {
                (crate::session_evaluation::BoundaryKind::Open, "open")
            } else {
                (crate::session_evaluation::BoundaryKind::Close, "close")
            };
            let override_hhmm = trigger_node.and_then(|node| read_string(&node.data, field));
            let trigger_id = trigger_node.map(|node| node.id.as_str()).unwrap_or("");
            let key = context
                .event_key(
                    &context.job_id,
                    &context.symbol,
                    trigger_id,
                    kind,
                    override_hhmm.as_deref(),
                )
                .ok();
            if key.as_ref().is_some_and(|key| {
                state
                    .get(&format!("__n2_session_event::{key}"))
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
            }) {
                return false;
            }
            context
                .boundary_due(kind, override_hhmm.as_deref())
                .unwrap_or(false)
        }
        _ => true, // bar_close: evaluate every completed bar
    }
}

fn legacy_bar_cycle_entrypoints(plan: &RuntimeGraphPlan) -> HashSet<String> {
    plan.entrypoints
        .iter()
        .filter(|entrypoint| {
            matches!(
                entrypoint.trigger.as_str(),
                "bar_close" | "session_open" | "session_close"
            )
        })
        .map(|entrypoint| entrypoint.id.clone())
        .collect()
}

fn action_trigger_ancestors(plan: &RuntimeGraphPlan, action_id: &str) -> HashSet<String> {
    let mut triggers = HashSet::new();
    let mut seen = HashSet::new();
    let mut pending = VecDeque::from([action_id.to_string()]);
    while let Some(node_id) = pending.pop_front() {
        if !seen.insert(node_id.clone()) {
            continue;
        }
        if plan
            .nodes
            .get(&node_id)
            .map(|node| node.kind == "trigger")
            .unwrap_or(false)
        {
            triggers.insert(node_id);
            continue;
        }
        if let Some(edges) = plan.incoming.get(&node_id) {
            pending.extend(
                edges
                    .iter()
                    .filter(|edge| edge.branch.as_deref() != Some("loop"))
                    .map(|edge| edge.source.clone()),
            );
        }
    }
    triggers
}

fn action_entry_allowed_on_legacy_bar(
    plan: &RuntimeGraphPlan,
    action_id: &str,
    active_entrypoints: &HashSet<String>,
    candles: &[Candle],
    state: &BTreeMap<String, Value>,
    session_context: Option<&crate::session_evaluation::SessionEvaluationContext>,
) -> bool {
    let ancestors = action_trigger_ancestors(plan, action_id);
    let candidates = plan.entrypoints.iter().filter(|entrypoint| {
        active_entrypoints.contains(&entrypoint.id)
            && (ancestors.is_empty() || ancestors.contains(&entrypoint.id))
    });
    candidates.into_iter().any(|entrypoint| {
        let trigger_node = plan.nodes.get(&entrypoint.id);
        entry_trigger_allows_bar(
            &entrypoint.trigger,
            trigger_node,
            candles,
            state,
            session_context,
        )
    })
}

fn due_session_event_updates(
    plan: &RuntimeGraphPlan,
    active_entrypoints: &HashSet<String>,
    state: &BTreeMap<String, Value>,
    context: Option<&crate::session_evaluation::SessionEvaluationContext>,
) -> BTreeMap<String, Value> {
    let Some(context) = context else {
        return BTreeMap::new();
    };
    let mut updates = BTreeMap::new();
    for entrypoint in &plan.entrypoints {
        if !active_entrypoints.contains(&entrypoint.id)
            || !matches!(
                entrypoint.trigger.as_str(),
                "session_open" | "session_close"
            )
        {
            continue;
        }
        let Some(node) = plan.nodes.get(&entrypoint.id) else {
            continue;
        };
        let (kind, field) = if entrypoint.trigger == "session_open" {
            (crate::session_evaluation::BoundaryKind::Open, "open")
        } else {
            (crate::session_evaluation::BoundaryKind::Close, "close")
        };
        let override_hhmm = read_string(&node.data, field);
        let Ok(key) = context.event_key(
            &context.job_id,
            &context.symbol,
            &entrypoint.id,
            kind,
            override_hhmm.as_deref(),
        ) else {
            continue;
        };
        let state_key = format!("__n2_session_event::{key}");
        if state
            .get(&state_key)
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            continue;
        }
        if context
            .boundary_due(kind, override_hhmm.as_deref())
            .unwrap_or(false)
        {
            updates.insert(state_key, Value::Bool(true));
        }
    }
    updates
}

/// Resolve the price an exit rule measures against. The builder can choose between
/// three anchors for stop-loss / take-profit:
/// - `first_entry`: the original entry price of the episode (survives scale-ins)
/// - `avg_entry` (default): the current volume-weighted average (`entry_price`)
/// - `episode_peak` / `peak`: the highest price seen since entry
fn anchor_base_price(node: &RuntimeGraphNode, state: &BTreeMap<String, Value>) -> Option<f64> {
    let anchor = read_string(&node.data, "anchor").unwrap_or_else(|| "avg_entry".to_string());
    match anchor.as_str() {
        "first_entry" => state_f64(state, "first_entry_price"),
        "episode_peak" | "peak" => state_f64(state, "highest_since_entry"),
        _ => state_f64(state, "entry_price"),
    }
}

/// ATR frozen at entry. Prefers the stamped state value; otherwise recomputes the
/// Wilder ATR at the entry bar (or the latest bar when no entry time is known).
/// Warm-up / NaN / `<= 0` yields `None` so a rule never fires on a bogus ATR.
fn entry_atr_for_period(
    state: &BTreeMap<String, Value>,
    key: &str,
    candles: &[Candle],
    period: usize,
) -> Option<f64> {
    if let Some(value) = state_f64(state, key).filter(|v| v.is_finite() && *v > 0.0) {
        return Some(value);
    }
    let end = match state_f64(state, STATE_ENTRY_TIME) {
        Some(entry_time) => {
            let entry_ts = entry_time as i64;
            candles.iter().rposition(|bar| bar.ts <= entry_ts)?
        }
        None => candles.len().checked_sub(1)?,
    };
    latest_atr(&candles[..=end], period)
}

/// One R (initial risk per share) behind `take_profit.basis = r_multiple`.
fn one_r_per_share(
    state: &BTreeMap<String, Value>,
    candles: &[Candle],
    risk: &RuntimeRiskSettings,
    base_price: f64,
) -> Option<f64> {
    let one_r = if let Some(rule) = risk.stop_loss_atr {
        entry_atr_for_period(state, STATE_ENTRY_ATR, candles, rule.period).map(|a| a * rule.multiplier)
    } else {
        let pct = risk.stop_loss_pct.filter(|v| v.is_finite() && *v > 0.0)?;
        match risk.stop_loss_basis {
            StopLossBasis::EntryPct => Some(base_price * pct / 100.0),
            StopLossBasis::EquityPct => {
                let qty = state_f64(state, "position_qty").filter(|v| *v > 0.0)?;
                let equity = state_f64(state, "account_equity").filter(|v| *v > 0.0)?;
                Some(equity * pct / 100.0 / qty)
            }
        }
    };
    one_r.filter(|v| v.is_finite() && *v > 0.0)
}

/// `reentry_cooldown` / `max_scale_in_count` entry gates. Only ever blocks a buy-side
/// action; exits are never routed through here.
fn entry_gate_block(
    risk: &RuntimeRiskSettings,
    candles: &[Candle],
    state: &BTreeMap<String, Value>,
) -> Option<String> {
    let flat = state
        .get("position_state")
        .and_then(Value::as_str)
        .map(|s| s == "flat")
        .unwrap_or(true);
    if flat {
        let rule = risk.reentry_cooldown?;
        let key = if rule.loss_only { STATE_LAST_LOSS_EXIT_TIME } else { STATE_LAST_EXIT_TIME };
        let exit_ts = state_f64(state, key)?.floor() as i64;
        let elapsed = candles.iter().filter(|bar| bar.ts > exit_ts).count() as u64;
        if elapsed < rule.bars {
            return Some(format!("REENTRY_COOLDOWN: {elapsed}/{} bars since last exit", rule.bars));
        }
        None
    } else {
        let limit = risk.max_scale_in_count?;
        let count = state_f64(state, STATE_SCALE_IN_COUNT).unwrap_or(0.0);
        if count >= limit as f64 {
            return Some(format!("MAX_SCALE_IN_COUNT: {count}/{limit} scale-ins used"));
        }
        None
    }
}

fn evaluate_risk_node(
    node: &RuntimeGraphNode,
    candles: &[Candle],
    state: &BTreeMap<String, Value>,
    risk: &RuntimeRiskSettings,
) -> bool {
    let Some(candle) = latest_candle(candles) else {
        return false;
    };
    let close = candle.close;
    let position_state = state
        .get("position_state")
        .and_then(Value::as_str)
        .unwrap_or("flat");
    if position_state == "flat" {
        return false;
    }
    let rule = read_string(&node.data, "rule").unwrap_or_else(|| "stop_loss".to_string());
    match rule.as_str() {
        "stop_loss" => {
            let Some(base_price) = anchor_base_price(node, state) else {
                return false;
            };
            if let Some(rule) = risk.stop_loss_atr {
                let Some(atr) = entry_atr_for_period(state, STATE_ENTRY_ATR, candles, rule.period) else {
                    return false;
                };
                return close <= base_price - atr * rule.multiplier;
            }
            let Some(percent) = risk
                .stop_loss_pct
                .filter(|value| value.is_finite() && *value >= 0.0)
            else {
                return false;
            };
            match risk.stop_loss_basis {
                StopLossBasis::EntryPct => close <= base_price * (1.0 - percent / 100.0),
                StopLossBasis::EquityPct => {
                    // 미실현 손실액이 **총자본의 N%** 에 닿으면 청산한다.
                    // 종목 비중이 작으면 같은 하락률이어도 안 터진다 — 계좌
                    // 관점의 손실 한도다.
                    //
                    // 수량·자본을 모르면(실행 문맥 밖) 판정할 수 없으므로
                    // 발동시키지 않는다 — 모르면서 자르는 쪽이 더 나쁘다.
                    let Some(qty) = state_f64(state, "position_qty").filter(|v| *v > 0.0) else {
                        return false;
                    };
                    let Some(equity) = state_f64(state, "account_equity").filter(|v| *v > 0.0)
                    else {
                        return false;
                    };
                    let loss = (base_price - close) * qty;
                    loss > 0.0 && loss >= equity * percent / 100.0
                }
            }
        }
        "take_profit" => {
            let Some(base_price) = anchor_base_price(node, state) else {
                return false;
            };
            if let Some(rule) = risk.take_profit_atr {
                let Some(atr) = entry_atr_for_period(state, STATE_ENTRY_TP_ATR, candles, rule.period) else {
                    return false;
                };
                return close >= base_price + atr * rule.multiplier;
            }
            if let Some(multiple) = risk.take_profit_r_multiple {
                let Some(one_r) = one_r_per_share(state, candles, risk, base_price) else {
                    return false;
                };
                return close >= base_price + multiple * one_r;
            }
            let Some(percent) = risk
                .take_profit_pct
                .filter(|value| value.is_finite() && *value >= 0.0)
            else {
                return false;
            };
            close >= base_price * (1.0 + percent / 100.0)
        }
        "trailing_stop" => {
            let Some(highest_since_entry) = state_f64(state, "highest_since_entry") else {
                return false;
            };
            if let Some(rule) = risk.trailing_stop_atr {
                // Warm-up / NaN / non-positive ATR never fires.
                let Some(atr) = latest_atr(candles, rule.period) else {
                    return false;
                };
                return close <= highest_since_entry - atr * rule.multiplier;
            }
            let Some(percent) = risk
                .trailing_stop_pct
                .filter(|value| value.is_finite() && *value >= 0.0)
            else {
                return false;
            };
            close <= highest_since_entry * (1.0 - percent / 100.0)
        }
        "break_even" => {
            // 본전 이동: 고점이 진입가 × (1 + pct) 이상 도달해 이익보호가 발동한 뒤에는
            // 가격이 진입가까지 되돌아오면 청산(승자를 손실로 만들지 않음).
            let Some(base_price) = anchor_base_price(node, state) else {
                return false;
            };
            let Some(percent) = risk
                .break_even_pct
                .filter(|value| value.is_finite() && *value >= 0.0)
            else {
                return false;
            };
            let Some(highest_since_entry) = state_f64(state, "highest_since_entry") else {
                return false;
            };
            highest_since_entry >= base_price * (1.0 + percent / 100.0) && close <= base_price
        }
        "time_stop" => {
            // Exit once the position has been held for at least `max_bars` bars.
            // Bars held is derived from the immutable candle history relative to the
            // stored `entry_time`, so the result is independent of how often the
            // engine polls (a watch-bot may evaluate many times per bar).
            let Some(entry_time) = state_f64(state, "entry_time") else {
                return false;
            };
            let positive = |value: f64| value.is_finite() && value >= 1.0;
            let max_bars = node
                .data
                .get("max_bars")
                .and_then(value_as_f64)
                .filter(|v| positive(*v))
                .or(risk.time_stop_max_bars.map(|v| v as f64));
            let max_days = node
                .data
                .get("max_days")
                .and_then(value_as_f64)
                .filter(|v| positive(*v))
                .or(risk.time_stop_max_days.map(|v| v as f64));
            let entry_ts = entry_time as i64;
            // Bars held counts completed bars strictly after the entry bar, so
            // `max_bars = N` exits after N bars have followed the entry bar.
            let bars_hit = max_bars.is_some_and(|max| {
                candles.iter().filter(|bar| bar.ts > entry_ts).count() as f64 >= max
            });
            let days_hit = max_days.is_some_and(|max| {
                let Some(entry_date) = super::expression::session_trading_date(entry_ts, state) else {
                    return false;
                };
                let days = candles
                    .iter()
                    .filter(|bar| bar.ts > entry_ts)
                    .filter_map(|bar| super::expression::session_trading_date(bar.ts, state))
                    .filter(|date| *date > entry_date)
                    .collect::<BTreeSet<_>>();
                days.len() as f64 >= max
            });
            bars_hit || days_hit
        }
        "time_window_guard" => {
            // Force an exit when the current bar falls outside the allowed trading
            // window (e.g. flatten before the close). With no bounds configured the
            // guard never fires.
            let after = read_string(&node.data, "after");
            let before = read_string(&node.data, "before");
            if after.is_none() && before.is_none() {
                return false;
            }
            let now = minutes_of_day_selected(candle.ts, state);
            !within_time_window(now, after.as_deref(), before.as_deref())
        }
        _ => false,
    }
}

fn evaluate_trading_window_flow(node: &RuntimeGraphNode, state: &BTreeMap<String, Value>) -> bool {
    let position_state = state
        .get("position_state")
        .and_then(Value::as_str)
        .unwrap_or("flat");
    let mut allowed_states = read_string_list(&node.data, "position_states");
    if let Some(single_state) = read_string(&node.data, "position_state") {
        allowed_states.push(single_state);
    }
    if allowed_states.is_empty() {
        return position_state != "flat";
    }
    allowed_states.iter().any(|value| value == position_state)
}

/// A cooldown flow gate passes once `bars` bars have elapsed since entry (a
/// post-entry cooldown — e.g. "do not scale in / re-act again for N bars after the
/// entry"). Bars elapsed is derived from the immutable candle history relative to the
/// stored `entry_time`, like `time_stop`, so it is independent of polling frequency.
/// While flat (no entry) or with no `bars` configured the gate passes.
fn evaluate_cooldown_flow(
    node: &RuntimeGraphNode,
    candles: &[Candle],
    state: &BTreeMap<String, Value>,
) -> bool {
    let bars = node
        .data
        .get("bars")
        .and_then(value_as_f64)
        .filter(|value| value.is_finite() && *value >= 1.0);
    let Some(bars) = bars else {
        return true;
    };
    let Some(entry_time) = state_f64(state, "entry_time") else {
        return true;
    };
    let entry_ts = entry_time as i64;
    let bars_elapsed = candles.iter().filter(|bar| bar.ts >= entry_ts).count();
    bars_elapsed as f64 >= bars
}

struct EvalSession<'a> {
    plan: &'a RuntimeGraphPlan,
    candles: &'a [Candle],
    series_context: Option<&'a RuntimeSeriesContext>,
    /// Shared, read-only indicator cache. The cache is a pure function of
    /// (plan, candles, series_context) — never of `state` — so every session of
    /// one evaluation cycle shares a single borrowed instance instead of
    /// rebuilding + deep-cloning it per state pass.
    indicator_cache: &'a HashMap<String, Vec<f64>>,
    state: &'a BTreeMap<String, Value>,
    fundamentals: &'a BTreeMap<String, f64>,
    active_entrypoints: &'a HashSet<String>,
    memo: HashMap<String, NodeEvaluation>,
}

impl<'a> EvalSession<'a> {
    fn new(
        plan: &'a RuntimeGraphPlan,
        candles: &'a [Candle],
        series_context: Option<&'a RuntimeSeriesContext>,
        indicator_cache: &'a HashMap<String, Vec<f64>>,
        state: &'a BTreeMap<String, Value>,
        fundamentals: &'a BTreeMap<String, f64>,
        active_entrypoints: &'a HashSet<String>,
    ) -> Self {
        Self {
            plan,
            candles,
            series_context,
            indicator_cache,
            state,
            fundamentals,
            active_entrypoints,
            memo: HashMap::new(),
        }
    }

    fn edge_reaches_target(&mut self, source: &NodeEvaluation, branch: Option<&str>) -> bool {
        // Condition/group nodes carry a Kleene result: `Unknown` (`Some(None)`) must
        // satisfy neither the true nor the false branch. Flow/risk nodes have no
        // tri-state and keep their boolean predicate.
        let branch_matches = |wanted: bool| match source.tri_state {
            Some(tri) => tri == Some(wanted),
            None => source.predicate == Some(wanted),
        };
        match branch.unwrap_or("default") {
            "true" => source.reached && branch_matches(true),
            "false" => source.reached && branch_matches(false),
            "loop" => false,
            _ => source.reached,
        }
    }

    fn input_reached(&mut self, node_id: &str) -> Result<bool, String> {
        let Some(edges) = self.plan.incoming.get(node_id).cloned() else {
            return Ok(true);
        };
        // Evaluate every source (no short-circuit) so an evaluation error on any
        // incoming edge is surfaced instead of depending on edge order.
        let mut reached = false;
        for edge in edges {
            let source = self.evaluate_node(&edge.source)?;
            reached |= self.edge_reaches_target(&source, edge.branch.as_deref());
        }
        Ok(reached)
    }

    fn predicate_inputs(&mut self, node_id: &str) -> Result<Vec<bool>, String> {
        let Some(edges) = self.plan.incoming.get(node_id).cloned() else {
            return Ok(Vec::new());
        };
        let mut results = Vec::new();
        for edge in edges {
            if edge.branch.as_deref() == Some("loop") {
                continue;
            }
            let source = self.evaluate_node(&edge.source)?;
            if source.reached {
                if let Some(value) = source.predicate {
                    results.push(value);
                }
            }
        }
        Ok(results)
    }

    /// Kleene inputs of a logic group: every reached source contributes its three-valued
    /// result (`None` = unknown). Sources without one (flow/risk nodes) contribute their boolean.
    fn tri_inputs(&mut self, node_id: &str) -> Result<Vec<Option<bool>>, String> {
        let Some(edges) = self.plan.incoming.get(node_id).cloned() else {
            return Ok(Vec::new());
        };
        let mut results = Vec::new();
        for edge in edges {
            if edge.branch.as_deref() == Some("loop") {
                continue;
            }
            let source = self.evaluate_node(&edge.source)?;
            if source.reached {
                if let Some(tri) = source.tri_state {
                    results.push(tri);
                } else if let Some(value) = source.predicate {
                    results.push(Some(value));
                }
            }
        }
        Ok(results)
    }

    fn evaluate_node(&mut self, node_id: &str) -> Result<NodeEvaluation, String> {
        if let Some(cached) = self.memo.get(node_id) {
            return Ok(cached.clone());
        }
        let Some(node) = self.plan.nodes.get(node_id) else {
            return Ok(NodeEvaluation::default());
        };
        let reached = if node.kind == "trigger" {
            self.active_entrypoints.contains(node_id)
        } else {
            self.input_reached(node_id)?
        };

        let evaluation = match node.kind.as_str() {
            "trigger" => NodeEvaluation {
                reached,
                predicate: None,
                tri_state: None,
            },
            "condition" => {
                let mode =
                    read_string(&node.data, "mode").unwrap_or_else(|| "condition".to_string());
                if mode == "logic_group" {
                    let inputs = self.tri_inputs(node_id)?;
                    let logic =
                        read_string(&node.data, "logic").unwrap_or_else(|| "AND".to_string());
                    // An empty group is unknown, so NOT(empty group) stays unknown (never true).
                    let base = if logic.eq_ignore_ascii_case("OR") {
                        kleene_or(inputs)
                    } else {
                        kleene_and(inputs)
                    };
                    let negate = node.data.get("negate").and_then(Value::as_bool) == Some(true);
                    let tri = base.map(|value| value ^ negate);
                    NodeEvaluation {
                        reached,
                        predicate: Some(tri == Some(true)),
                        tri_state: Some(tri),
                    }
                } else {
                    let tri = if reached {
                        evaluate_scoped_condition_tri(
                            node,
                            self.plan,
                            self.candles,
                            self.indicator_cache,
                            self.state,
                            self.series_context,
                            self.fundamentals,
                        )
                        .map_err(|error| {
                            format!("condition node `{}` evaluation failed: {error}", node.id)
                        })?
                    } else {
                        Some(false)
                    };
                    NodeEvaluation {
                        reached,
                        predicate: Some(tri == Some(true)),
                        tri_state: Some(tri),
                    }
                }
            }
            "flow" => {
                let flow = read_string(&node.data, "flow").unwrap_or_default();
                let predicate = match flow.as_str() {
                    "if" => {
                        // OR of incoming predicates (any branch true).
                        let inputs = self.predicate_inputs(node_id)?;
                        Some(inputs.into_iter().any(|value| value))
                    }
                    "gate" => {
                        // AND gate: pass only when every incoming predicate is true.
                        let inputs = self.predicate_inputs(node_id)?;
                        Some(inputs.iter().all(|value| *value))
                    }
                    "parallel" => Some(true), // fan-out: pass through to every branch
                    "merge" => {
                        // Join: pass when any incoming branch is true, or when it is a
                        // purely structural merge with no predicate inputs.
                        let inputs = self.predicate_inputs(node_id)?;
                        Some(inputs.is_empty() || inputs.into_iter().any(|value| value))
                    }
                    "trading_window" => Some(evaluate_trading_window_flow(node, self.state)),
                    "cooldown" => Some(evaluate_cooldown_flow(node, self.candles, self.state)),
                    _ => None,
                };
                NodeEvaluation { reached, predicate, tri_state: None }
            }
            "risk" => {
                let predicate = if reached {
                    Some(evaluate_risk_node(
                        node,
                        self.candles,
                        self.state,
                        &self.plan.risk,
                    ))
                } else {
                    Some(false)
                };
                NodeEvaluation { reached, predicate, tri_state: None }
            }
            _ => NodeEvaluation {
                reached,
                predicate: None,
                tri_state: None,
            },
        };
        self.memo.insert(node_id.to_string(), evaluation.clone());
        Ok(evaluation)
    }
}

fn node_state_write_value(
    node: &RuntimeGraphNode,
    candles: &[Candle],
    state: &BTreeMap<String, Value>,
    params: &BTreeMap<String, Value>,
    indicator_cache: &HashMap<String, Vec<f64>>,
    fundamentals: &BTreeMap<String, f64>,
) -> Result<Option<(String, Value)>, String> {
    if node.kind != "state" {
        return Ok(None);
    }
    let Some(variable) = read_string(&node.data, "variable") else {
        return Ok(None);
    };
    let state_action = read_string(&node.data, "state_action").unwrap_or_default();
    let expression = if state_action == "write" {
        read_string(&node.data, "write_expression")
    } else if let Some(raw_state) = read_string(&node.data, "state") {
        Some(format!(r#""{}""#, raw_state))
    } else {
        None
    };
    let Some(expression) = expression else {
        return Ok(None);
    };
    // "stamp_once" write mode: only write while the variable is still empty
    // (null/unset). Once it holds a value the write is skipped on later passes, so
    // it stays frozen until a reset node writes it back to null. This lets a builder
    // freeze e.g. a breakout anchor at the first occurrence without hand-writing a
    // `state.x ?? ...` guard around every write.
    if read_string(&node.data, "write_mode").as_deref() == Some("stamp_once")
        && state
            .get(&variable)
            .map(|existing| !existing.is_null())
            .unwrap_or(false)
    {
        return Ok(None);
    }
    let value = eval_to_value(
        &expression,
        &ExpressionContext {
            candles,
            state,
            params,
            indicator_series: indicator_cache,
            fundamentals,
            cursor: candles.len().saturating_sub(1),
        },
    )?;
    Ok(Some((variable, value)))
}

fn collect_action_state_updates(
    plan: &RuntimeGraphPlan,
    action_id: &str,
    candles: &[Candle],
    base_state: &BTreeMap<String, Value>,
    indicator_cache: &HashMap<String, Vec<f64>>,
    fundamentals: &BTreeMap<String, f64>,
) -> Result<BTreeMap<String, Value>, String> {
    let mut overlay = base_state.clone();
    let mut updates = BTreeMap::new();
    let mut queue = VecDeque::from([action_id.to_string()]);
    let mut seen = HashSet::new();

    while let Some(node_id) = queue.pop_front() {
        if !seen.insert(node_id.clone()) {
            continue;
        }
        let Some(edges) = plan.outgoing.get(&node_id) else {
            continue;
        };
        for edge in edges {
            // `loop` edges are followed here so a "트레이딩 구간 -> ... -> loop back"
            // graph can re-apply its `state` writes within the same bar. This is safe
            // because (a) the `seen` set below makes the traversal terminate on the
            // first revisit, and (b) this function only ever applies `state` node
            // writes — it never emits buy/sell intents. Order-flow traversal still
            // drops `loop` edges (see `edge_reaches_target` / `predicate_inputs`), so
            // honoring them for state never produces a repeated order.
            let Some(target) = plan.nodes.get(&edge.target) else {
                continue;
            };
            if let Some((variable, value)) = node_state_write_value(
                target,
                candles,
                &overlay,
                &plan.params,
                indicator_cache,
                fundamentals,
            )? {
                overlay.insert(variable.clone(), value.clone());
                updates.insert(variable, value);
            }
            if target.kind != "risk" {
                queue.push_back(target.id.clone());
            }
        }
    }

    Ok(updates)
}

/// Among same-side actions that fired on a bar, a full exit/entry takes precedence
/// over a partial `scale_out`/`scale_in`: if any `Full`-size action is present pick
/// it, otherwise fall back to the first (deterministic by id order).
fn pick_preferred_action<'a>(
    actions: &'a [RuntimeGraphNode],
    params: &BTreeMap<String, Value>,
) -> Option<&'a RuntimeGraphNode> {
    actions
        .iter()
        .find(|action| read_order_size(&action.data, params) == GraphOrderSize::Full)
        .or_else(|| actions.first())
}

fn merge_state_patch(
    target: &mut BTreeMap<String, Value>,
    updates: &BTreeMap<String, Value>,
) -> bool {
    let mut changed = false;
    for (key, value) in updates {
        if target.get(key) != Some(value) {
            target.insert(key.clone(), value.clone());
            changed = true;
        }
    }
    changed
}

pub fn evaluate_graph_plan_with_context(
    plan: &RuntimeGraphPlan,
    row: &WatchBotStockRuntime,
    candles: &[Candle],
    series_context: Option<&RuntimeSeriesContext>,
    fundamentals: &BTreeMap<String, f64>,
) -> Result<RuntimeGraphSignal, String> {
    // The indicator cache depends only on (plan, candles, series_context), all of
    // which are constant for this call — build it once and share it across every
    // state pass + the final order pass.
    let indicator_cache = build_indicator_cache(plan, candles, series_context);
    let active_entrypoints = legacy_bar_cycle_entrypoints(plan);
    evaluate_graph_plan_with_prepared_cache_internal(
        plan,
        row,
        candles,
        series_context,
        fundamentals,
        &indicator_cache,
        &active_entrypoints,
        &BTreeMap::new(),
        true,
        None,
    )
}

pub fn evaluate_graph_plan_with_session_context(
    plan: &RuntimeGraphPlan,
    row: &WatchBotStockRuntime,
    candles: &[Candle],
    series_context: Option<&RuntimeSeriesContext>,
    fundamentals: &BTreeMap<String, f64>,
    session_context: &crate::session_evaluation::SessionEvaluationContext,
) -> Result<RuntimeGraphSignal, String> {
    let mut market_state = BTreeMap::new();
    session_context.apply_expression_state(&mut market_state);
    let indicator_cache =
        build_indicator_cache_with_state(plan, candles, series_context, Some(&market_state));
    let active_entrypoints = legacy_bar_cycle_entrypoints(plan);
    evaluate_graph_plan_with_prepared_cache_internal(
        plan,
        row,
        candles,
        series_context,
        fundamentals,
        &indicator_cache,
        &active_entrypoints,
        &BTreeMap::new(),
        true,
        Some(session_context),
    )
}

/// Evaluate a graph plan against a prepared indicator cache. The cache must map
/// each alias to a series whose entries at indices `<= candles.len() - 1` are
/// identical to `build_indicator_cache(plan, candles, series_context)` — series
/// MAY be longer than `candles` (replay precompute over the full range); every
/// cache read in the interpreter and expression evaluator is cursor-bounded, so
/// trailing entries beyond the current bar are never observed.
/// Historical auxiliary inputs are recalculated at the evaluation cutoff below:
/// cursor bounds alone cannot undo a future-confirmed value at an earlier index.
/// `base` with every `opening_range_*` indicator alias replaced by its US
/// session-scoped series, or `None` when nothing needs replacing (no US intraday
/// session in `state`, or the plan has no `opening_range_*` node). Replacing
/// instead of mutating keeps the shared replay cache untouched.
fn session_opening_range_cache(
    plan: &RuntimeGraphPlan,
    candles: &[Candle],
    series_context: Option<&RuntimeSeriesContext>,
    state: &BTreeMap<String, Value>,
    base: &HashMap<String, Vec<f64>>,
) -> Option<HashMap<String, Vec<f64>>> {
    if state.get("__historical_date_bars").and_then(Value::as_bool) == Some(true)
        || indicators::us_opening_session_code(
            state.get("__n2_session_timezone").and_then(Value::as_str),
            state.get("__n2_market_session").and_then(Value::as_str),
        )
        .is_none()
    {
        return None;
    }
    let end = (state.get("__historical_replay").and_then(Value::as_bool) == Some(true))
        .then(|| candles.last().map(|c| c.ts))
        .flatten();
    let mut replaced: Option<HashMap<String, Vec<f64>>> = None;
    for node in plan.nodes.values().filter(|node| node.kind == "indicator") {
        let Some(indicator_id) = read_string(&node.data, "indicator_id") else {
            continue;
        };
        let output = read_string(&node.data, "output").unwrap_or_else(|| "value".to_string());
        let named_params = node
            .data
            .get("params")
            .and_then(Value::as_object)
            .map(|params| {
                params
                    .iter()
                    .map(|(name, value)| (name.clone(), resolve_param_value(value, &plan.params)))
                    .collect::<BTreeMap<_, _>>()
            })
            .unwrap_or_default();
        let is_opening_range = resolve_indicator(&indicator_id, &output, &named_params)
            .is_some_and(|resolved| resolved.name.to_lowercase().starts_with("opening_range_"));
        if !is_opening_range {
            continue;
        }
        if let Some((alias, series)) =
            indicator_node_series_with_state(node, &plan.params, candles, series_context, end, Some(state), 0)
        {
            replaced.get_or_insert_with(|| base.clone()).insert(alias, series);
        }
    }
    replaced
}

/// `base` with every `time_window_guard_*` alias recomputed in the run's market
/// zone, or `None` when the zone is unknown/KST (the default cache is already
/// KST) or the plan has no such node.
fn session_time_window_guard_cache(
    plan: &RuntimeGraphPlan,
    candles: &[Candle],
    series_context: Option<&RuntimeSeriesContext>,
    state: &BTreeMap<String, Value>,
    base: &HashMap<String, Vec<f64>>,
) -> Option<HashMap<String, Vec<f64>>> {
    let zone = time_window_guard_timezone(series_context, state)?;
    if zone.trim().parse::<chrono_tz::Tz>().ok().is_none_or(|tz| tz == chrono_tz::Asia::Seoul) {
        return None;
    }
    let end = (state.get("__historical_replay").and_then(Value::as_bool) == Some(true))
        .then(|| candles.last().map(|c| c.ts))
        .flatten();
    let mut replaced: Option<HashMap<String, Vec<f64>>> = None;
    for node in plan.nodes.values().filter(|node| node.kind == "indicator") {
        let Some(indicator_id) = read_string(&node.data, "indicator_id") else {
            continue;
        };
        let output = read_string(&node.data, "output").unwrap_or_else(|| "value".to_string());
        let named_params = node
            .data
            .get("params")
            .and_then(Value::as_object)
            .map(|params| {
                params
                    .iter()
                    .map(|(name, value)| (name.clone(), resolve_param_value(value, &plan.params)))
                    .collect::<BTreeMap<_, _>>()
            })
            .unwrap_or_default();
        let is_guard = resolve_indicator(&indicator_id, &output, &named_params)
            .is_some_and(|resolved| resolved.name.to_lowercase().starts_with("time_window_guard_"));
        if !is_guard {
            continue;
        }
        if let Some((alias, series)) =
            indicator_node_series_with_state(node, &plan.params, candles, series_context, end, Some(state), 0)
        {
            replaced.get_or_insert_with(|| base.clone()).insert(alias, series);
        }
    }
    replaced
}

pub(crate) fn evaluate_graph_plan_with_prepared_cache(
    plan: &RuntimeGraphPlan,
    row: &WatchBotStockRuntime,
    candles: &[Candle],
    series_context: Option<&RuntimeSeriesContext>,
    fundamentals: &BTreeMap<String, f64>,
    indicator_cache: &HashMap<String, Vec<f64>>,
) -> Result<RuntimeGraphSignal, String> {
    let active_entrypoints = legacy_bar_cycle_entrypoints(plan);
    evaluate_graph_plan_with_prepared_cache_internal(
        plan,
        row,
        candles,
        series_context,
        fundamentals,
        indicator_cache,
        &active_entrypoints,
        &BTreeMap::new(),
        true,
        None,
    )
}

fn evaluate_graph_plan_with_prepared_cache_internal(
    plan: &RuntimeGraphPlan,
    row: &WatchBotStockRuntime,
    candles: &[Candle],
    series_context: Option<&RuntimeSeriesContext>,
    fundamentals: &BTreeMap<String, f64>,
    indicator_cache: &HashMap<String, Vec<f64>>,
    active_entrypoints: &HashSet<String>,
    event_values: &BTreeMap<String, Value>,
    legacy_bar_cycle: bool,
    session_context: Option<&crate::session_evaluation::SessionEvaluationContext>,
) -> Result<RuntimeGraphSignal, String> {
    if active_entrypoints.is_empty() {
        return Ok(RuntimeGraphSignal {
            action: Action::Hold,
            size: GraphOrderSize::Full,
            position_adjustment: false,
            reason: "graph runtime: no entrypoint for event".to_string(),
            immediate_state_updates: BTreeMap::new(),
            post_fill_state_updates: BTreeMap::new(),
        });
    }
    let mut effective_state = plan.state_defaults.clone();
    for (key, value) in &row.graph_state {
        effective_state.insert(key.clone(), value.clone());
    }
    for (key, value) in event_values {
        effective_state.insert(format!("event.{key}"), value.clone());
    }
    if let Some(context) = session_context {
        context.apply_expression_state(&mut effective_state);
    }
    // Every historical cache consumer, including immediate and post-fill state
    // writes, must observe indicators calculated from the visible source prefix.
    // Keep the live/prepared-cache path unchanged when replay is not requested.
    let replay_indicator_cache = (series_context.is_some_and(|c|
            !c.series.is_empty() || !c.benchmarks.is_empty() || !c.forming.is_empty())
        && effective_state.get("__historical_replay").and_then(Value::as_bool) == Some(true))
    .then(|| {
        let end = candles.last().map(|c| c.ts).unwrap_or(i64::MIN);
        plan.nodes.values()
            .filter(|node| node.kind == "indicator")
            .filter_map(|node| {
                indicator_node_series_with_state(
                    node, &plan.params, candles, series_context, Some(end), Some(&effective_state), 0,
                )
            })
            .collect::<HashMap<String, Vec<f64>>>()
    });
    // The prepared/plain caches are built without the session selection. When the
    // evaluation carries a US session, re-resolve only the session-dependent
    // `opening_range_*` aliases from the current visible prefix.
    let session_indicator_cache = if replay_indicator_cache.is_some() {
        None
    } else {
        let opening = session_opening_range_cache(plan, candles, series_context, &effective_state, indicator_cache);
        let guarded = session_time_window_guard_cache(
            plan,
            candles,
            series_context,
            &effective_state,
            opening.as_ref().unwrap_or(indicator_cache),
        );
        guarded.or(opening)
    };
    let indicator_cache = replay_indicator_cache
        .as_ref()
        .or(session_indicator_cache.as_ref())
        .unwrap_or(indicator_cache);
    let mut actions = plan
        .nodes
        .values()
        .filter(|node| node.kind == "action")
        .cloned()
        .collect::<Vec<_>>();
    actions.sort_by(|left, right| left.id.cmp(&right.id));

    let mut triggered_buys = Vec::new();
    let mut triggered_sells = Vec::new();
    let mut entry_block_reason = None;
    // Session events are consumed once even when no downstream condition or
    // order matches. Their lifetime is independent from order success.
    let mut immediate_state_updates =
        due_session_event_updates(plan, active_entrypoints, &effective_state, session_context);
    for _ in 0..MAX_GRAPH_STATE_PASSES {
        let mut state_session = EvalSession::new(
            plan,
            candles,
            series_context,
            indicator_cache,
            &effective_state,
            fundamentals,
            active_entrypoints,
        );
        let mut pass_updates = BTreeMap::new();

        for action in &actions {
            let kind = read_string(&action.data, "action").unwrap_or_default();
            if kind != "set_state" || !state_session.evaluate_node(&action.id)?.reached {
                continue;
            }
            let mut overlay = effective_state.clone();
            overlay.extend(pass_updates.clone());
            let updates = collect_action_state_updates(
                plan,
                &action.id,
                candles,
                &overlay,
                indicator_cache,
                fundamentals,
            )?;
            pass_updates.extend(updates);
        }

        if pass_updates.is_empty() {
            break;
        }
        merge_state_patch(&mut effective_state, &pass_updates);
        immediate_state_updates.extend(pass_updates);
    }

    let mut session = EvalSession::new(
        plan,
        candles,
        series_context,
        indicator_cache,
        &effective_state,
        fundamentals,
        active_entrypoints,
    );

    for action in &actions {
        let kind = read_string(&action.data, "action").unwrap_or_default();
        if kind == "set_state" || !session.evaluate_node(&action.id)?.reached {
            continue;
        }
        match kind.as_str() {
            "buy" | "scale_in" => {
                if let Some(reason) = entry_gate_block(&plan.risk, candles, &effective_state) {
                    entry_block_reason = Some(reason);
                    continue;
                }
                let calendar_allows = match session_context.map(|context| context.entry_allowed()) {
                    Some(Err(reason)) => {
                        entry_block_reason = Some(reason);
                        false
                    }
                    _ => true,
                };
                if calendar_allows
                    && (!legacy_bar_cycle
                        || action_entry_allowed_on_legacy_bar(
                            plan,
                            &action.id,
                            active_entrypoints,
                            candles,
                            &effective_state,
                            session_context,
                        ))
                {
                    triggered_buys.push(action.clone());
                }
            }
            "sell" | "scale_out" => triggered_sells.push(action.clone()),
            _ => {}
        }
    }
    // Classify only risk predicates that actually reached a triggered SELL.
    // This preserves graph reachability and the risk node's original anchor.
    let mut risk_reasons = HashMap::new();
    for action in &triggered_sells {
        for edge in plan.incoming.get(&action.id).into_iter().flatten() {
            let Some(node) = plan.nodes.get(&edge.source).filter(|n| n.kind == "risk") else { continue; };
            if edge.branch.as_deref() != Some("true")
                || session.evaluate_node(&node.id)?.predicate != Some(true) { continue; }
            // Protective exits (loss limit, profit protection, trailing, holding-period cap,
            // trading-window flatten) win over a simultaneous buy. `take_profit` is
            // deliberately excluded: it is a strategy profit-taking signal, not a
            // defensive/forced exit, so a simultaneous buy still holds.
            let reason = match read_string(&node.data, "rule").as_deref().unwrap_or("stop_loss") {
                "stop_loss" => "STOP_LOSS",
                "break_even" => "BREAK_EVEN",
                "trailing_stop" => "TRAILING_STOP",
                "time_stop" => "TIME_STOP",
                "time_window_guard" => "TIME_WINDOW_GUARD",
                _ => continue,
            };
            risk_reasons.entry(action.id.clone()).or_insert(reason);
        }
    }
    drop(session);

    if !immediate_state_updates.is_empty() {
        effective_state.extend(immediate_state_updates.clone());
    }

    let full_risk_sells = triggered_sells.iter()
        .filter(|action| risk_reasons.contains_key(&action.id)).cloned().collect::<Vec<_>>();
    if !triggered_buys.is_empty() && !triggered_sells.is_empty() && full_risk_sells.is_empty() {
        return Ok(RuntimeGraphSignal {
            action: Action::Hold,
            size: GraphOrderSize::Full,
            position_adjustment: false,
            reason: "매수·매도 조건 동시 충족 — 주문 안 함".to_string(),
            immediate_state_updates,
            post_fill_state_updates: BTreeMap::new(),
        });
    }

    if let Some(action) = pick_preferred_action(&full_risk_sells, &plan.params)
        .or_else(|| pick_preferred_action(&triggered_sells, &plan.params)) {
        let size = read_order_size(&action.data, &plan.params);
        let position_adjustment =
            read_string(&action.data, "action").as_deref() == Some("scale_out");
        let mut post_fill_state_updates = collect_action_state_updates(
            plan,
            &action.id,
            candles,
            &effective_state,
            indicator_cache,
            fundamentals,
        )?;
        // Only a full exit closes the position and clears the entry timestamp so a
        // later re-entry starts its own `time_stop` clock. A partial `scale_out`
        // leaves the position (and therefore `entry_time`) intact. (Builtin sync also
        // clears this when the row actually goes flat.)
        if size == GraphOrderSize::Full {
            post_fill_state_updates.insert("entry_time".to_string(), Value::Null);
            if plan.risk.stop_loss_atr.is_some() {
                post_fill_state_updates.insert(STATE_ENTRY_ATR.to_string(), Value::Null);
            }
            if plan.risk.take_profit_atr.is_some() {
                post_fill_state_updates.insert(STATE_ENTRY_TP_ATR.to_string(), Value::Null);
            }
            if plan.risk.reentry_cooldown.is_some() {
                if let Some(candle) = latest_candle(candles) {
                    // Provisional (signal-time close); the executor overwrites it with the real fill.
                    let loss = state_f64(&effective_state, STATE_ENTRY_PRICE)
                        .is_some_and(|entry| candle.close < entry);
                    post_fill_state_updates
                        .insert(STATE_LAST_EXIT_TIME.to_string(), Value::from(candle.ts));
                    post_fill_state_updates.insert(
                        STATE_LAST_LOSS_EXIT_TIME.to_string(),
                        if loss { Value::from(candle.ts) } else { Value::Null },
                    );
                }
            }
        }
        return Ok(RuntimeGraphSignal {
            action: Action::Sell,
            size,
            position_adjustment,
            reason: risk_reasons.get(&action.id).map_or_else(|| format!("graph exit matched: {}", action.title), |reason| (*reason).to_string()),
            immediate_state_updates,
            post_fill_state_updates,
        });
    }
    if let Some(action) = pick_preferred_action(&triggered_buys, &plan.params) {
        let size = read_order_size(&action.data, &plan.params);
        let position_adjustment =
            read_string(&action.data, "action").as_deref() == Some("scale_in");
        let mut post_fill_state_updates = collect_action_state_updates(
            plan,
            &action.id,
            candles,
            &effective_state,
            indicator_cache,
            fundamentals,
        )?;
        // Stamp the entry bar only on a fresh entry (position currently flat) so the
        // `time_stop` clock measures from the first fill, not from later pyramiding.
        let is_fresh_entry = effective_state
            .get("position_state")
            .and_then(Value::as_str)
            .map(|state| state == "flat")
            .unwrap_or(true);
        if is_fresh_entry {
            if let Some(candle) = latest_candle(candles) {
                post_fill_state_updates.insert("entry_time".to_string(), Value::from(candle.ts));
                if let Some(rule) = plan.risk.stop_loss_atr {
                    post_fill_state_updates.insert(
                        STATE_ENTRY_ATR.to_string(),
                        latest_atr(candles, rule.period).map_or(Value::Null, Value::from),
                    );
                }
                if let Some(rule) = plan.risk.take_profit_atr {
                    post_fill_state_updates.insert(
                        STATE_ENTRY_TP_ATR.to_string(),
                        latest_atr(candles, rule.period).map_or(Value::Null, Value::from),
                    );
                }
            }
        }
        return Ok(RuntimeGraphSignal {
            action: Action::Buy,
            size,
            position_adjustment,
            reason: format!("graph entry matched: {}", action.title),
            immediate_state_updates,
            post_fill_state_updates,
        });
    }

    let missing_series = missing_closed_series_messages(
        plan, series_context.map(|c| c.base_timeframe.as_str()).unwrap_or("1d"), series_context,
    );
    let reason = if let Some(reason) = entry_block_reason {
        reason
    } else if !missing_series.is_empty() {
        missing_series.join(" ")
    } else if immediate_state_updates.is_empty() {
        "graph runtime: no signal".to_string()
    } else {
        "graph runtime: state updated without order".to_string()
    };
    Ok(RuntimeGraphSignal {
        action: Action::Hold,
        size: GraphOrderSize::Full,
        position_adjustment: false,
        reason,
        immediate_state_updates,
        post_fill_state_updates: BTreeMap::new(),
    })
}

#[cfg(test)]
pub fn evaluate_graph_plan(
    plan: &RuntimeGraphPlan,
    row: &WatchBotStockRuntime,
    candles: &[Candle],
) -> Result<RuntimeGraphSignal, String> {
    evaluate_graph_plan_with_context(plan, row, candles, None, &BTreeMap::new())
}

#[cfg(test)]
#[path = "interpreter_tests.rs"]
mod test_suite;

#[cfg(test)]
#[path = "source_chain_tests.rs"]
mod source_chain_tests;

#[cfg(test)]
#[path = "u2_tests.rs"]
mod u2_tests;

#[cfg(test)]
#[path = "s2_tests.rs"]
mod s2_tests;

#[cfg(test)]
#[path = "u3_tests.rs"]
mod u3_tests;

#[cfg(test)]
#[path = "s1c1_tests.rs"]
mod s1c1_tests;

#[cfg(test)]
#[path = "u5_tests.rs"]
mod u5_tests;

#[cfg(test)]
#[path = "forming_tests.rs"]
mod forming_tests;

#[cfg(test)]
#[path = "u9_tests.rs"]
mod u9_tests;

#[cfg(test)]
#[path = "u9_f1_tests.rs"]
mod u9_f1_tests;

#[cfg(test)]
#[path = "candlestick_tests.rs"]
mod candlestick_tests;

#[cfg(test)]
#[path = "candlestick_u10b_tests.rs"]
mod candlestick_u10b_tests;

#[cfg(test)]
#[path = "candlestick_u10c_tests.rs"]
mod candlestick_u10c_tests;
#[cfg(test)]
#[path = "candlestick_u10d_tests.rs"]
mod candlestick_u10d_tests;
#[cfg(test)]
#[path = "candlestick_u10e_tests.rs"]
mod candlestick_u10e_tests;
