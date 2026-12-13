//! Offline replay preparation. The loaders own validation and aggregation;
//! this module binds strategy requirements to the received calculation rows.
use std::collections::{BTreeMap, HashMap, HashSet};
use std::ops::Range;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::dsl::{Condition, Operand, RelOp};
use crate::graph_runtime::model::{
    condition_input_series_refs, condition_uses_indicator, is_benchmark_indicator_id,
    node_benchmark_target, node_series_ref, normalize_series_timeframe, RuntimeGraphPlan,
    RuntimeSeriesRef,
};

use super::requirements;

#[derive(Debug, Clone, Default)]
pub(crate) struct Requirements {
    series: HashMap<RuntimeSeriesRef, usize>,
    benchmarks: HashMap<RuntimeSeriesRef, usize>,
}

impl Requirements {
    pub fn series(&self, target: &str, timeframe: &str) -> usize {
        self.series
            .get(&RuntimeSeriesRef::new(target, timeframe))
            .copied()
            .unwrap_or(0)
    }

    pub fn benchmark(&self, target: &str, timeframe: &str) -> usize {
        self.benchmarks
            .get(&RuntimeSeriesRef::new(target, timeframe))
            .copied()
            .unwrap_or(0)
    }

    fn include(&mut self, series: RuntimeSeriesRef, bars: usize, benchmark: Option<String>) {
        if let Some(target) = benchmark {
            include(
                &mut self.benchmarks,
                RuntimeSeriesRef::new(target, &series.timeframe),
                bars,
            );
        }
        include(&mut self.series, series, bars);
    }
}

fn include(series: &mut HashMap<RuntimeSeriesRef, usize>, key: RuntimeSeriesRef, bars: usize) {
    let value = series.entry(key).or_default();
    *value = (*value).max(bars);
}

fn minute_tf_minutes(timeframe: &str) -> Option<u64> {
    let tf = normalize_series_timeframe(timeframe, "1d");
    if !crate::indicator_context::is_intraday_timeframe(&tf) {
        return None;
    }
    let n = tf[..tf.len() - 1].parse::<u64>().ok()?;
    Some(if tf.ends_with('h') { n * 60 } else { n })
}

/// Rejects a minute strategy whose indicators cannot be reproduced identically
/// from a bounded input window: `MAX_BARS` overflow, `higher_tf` groups longer
/// than the shortest trading day, and Legacy minute `obv`/`*_divergence`/
/// `higher_tf_*`, which carry no market context. Recursive indicators without a
/// convergence formula (`MinuteRule::Unconfirmed`) stay accepted in BT because
/// the full history computes them and shipped presets use them.
/// Daily-and-above series are not checked (daily definitions are unchanged).
pub(crate) fn validate_minute_reproducibility(
    interval: &str,
    market: &str,
    venue: Option<&str>,
    conditions: [Option<&Condition>; 2],
    graph: Option<&RuntimeGraphPlan>,
) -> Result<(), String> {
    validate_minute_reproducibility_for(false, interval, market, venue, conditions, graph)
}

/// Same rule table as the WTS watch bot: a recursive indicator without a convergence
/// formula (`MinuteRule::Unconfirmed`) is refused too, because a bounded live window
/// cannot reproduce it. Used only by the editor's WTS compatibility pre-check.
pub(crate) fn validate_minute_reproducibility_wts(
    interval: &str,
    market: &str,
    venue: Option<&str>,
    conditions: [Option<&Condition>; 2],
    graph: Option<&RuntimeGraphPlan>,
) -> Result<(), String> {
    validate_minute_reproducibility_for(true, interval, market, venue, conditions, graph)
}

fn validate_minute_reproducibility_for(
    refuse_unconfirmed: bool,
    interval: &str,
    market: &str,
    venue: Option<&str>,
    conditions: [Option<&Condition>; 2],
    graph: Option<&RuntimeGraphPlan>,
) -> Result<(), String> {
    let line = if market.eq_ignore_ascii_case("us") {
        requirements::MinuteLine::Us
    } else {
        requirements::MinuteLine::kr(venue)
    };
    let check = |name: &str, params: &[f64], tf_min: u64, legacy: bool| -> Result<(), String> {
        let lower = name.to_ascii_lowercase();
        if legacy
            && (lower == "obv" || lower.contains("divergence") || lower.starts_with("higher_tf_"))
        {
            return Err(format!(
                "분봉 전략의 {lower}는 기존 방식(조건식) 전략에서 사용할 수 없습니다. 그래프 전략으로 만들어 주세요."
            ));
        }
        match requirements::minute_reproducibility_bars(&lower, params, line, tf_min) {
            Err(requirements::MinuteRule::Reject(reason)) => {
                Err(format!("MINUTE_REPRODUCIBILITY: {reason}"))
            }
            Err(requirements::MinuteRule::Unconfirmed) if refuse_unconfirmed => Err(format!(
                "MINUTE_REPRODUCIBILITY: 분봉 {lower}는 과거 봉 한도로 같은 값을 재현할 수 없어(수렴 범위 미확인) 사용할 수 없습니다."
            )),
            Ok(_) | Err(requirements::MinuteRule::Unconfirmed) => Ok(()),
        }
    };
    if let Some(tf_min) = minute_tf_minutes(interval) {
        for condition in conditions.into_iter().flatten() {
            for expr in &condition.exprs {
                for operand in [&expr.left, &expr.right] {
                    if let Operand::Indicator { name, params } = operand {
                        check(name, params, tf_min, true)?;
                    }
                }
            }
        }
    }
    let Some(plan) = graph else { return Ok(()) };
    for node in plan.nodes.values().filter(|node| node.kind == "indicator") {
        let series = node_series_ref(node, &normalize_series_timeframe(interval, "1d"));
        let Some(tf_min) = minute_tf_minutes(&series.timeframe) else { continue };
        let id = node.data.get("indicator_id").and_then(Value::as_str).unwrap_or_default();
        if is_benchmark_indicator_id(id) || id == "price_source" {
            continue;
        }
        let output = node.data.get("output").and_then(Value::as_str).unwrap_or("value");
        let named: BTreeMap<String, Value> = node
            .data
            .get("params")
            .and_then(Value::as_object)
            .map(|params| {
                params
                    .iter()
                    .map(|(k, v)| (k.clone(), crate::graph_runtime::interpreter::resolve_param_value(v, &plan.params)))
                    .collect()
            })
            .unwrap_or_default();
        let Some(resolved) = crate::indicator_map::resolve_indicator(id, output, &named) else { continue };
        if matches!(resolved.name.as_str(), "open" | "high" | "low" | "close" | "volume" | "change") {
            continue;
        }
        check(&resolved.name, &resolved.params, tf_min, false)?;
    }
    Ok(())
}

pub(crate) fn strategy_requirements<'a>(
    timeframe: &str,
    conditions: impl IntoIterator<Item = Option<&'a Condition>>,
    graph: Option<&RuntimeGraphPlan>,
) -> Result<Requirements, String> {
    let timeframe = normalize_series_timeframe(timeframe, "1d");
    let base = RuntimeSeriesRef::new("self", &timeframe);
    let mut out = Requirements::default();
    for condition in conditions.into_iter().flatten() {
        for expr in &condition.exprs {
            let offset = expr.candle_offset_bars
                + usize::from(matches!(expr.op, RelOp::CrossAbove | RelOp::CrossBelow));
            for operand in [&expr.left, &expr.right] {
                let bars = match operand {
                    Operand::Number(_) => 0,
                    Operand::Var(_) => offset,
                    Operand::Indicator { name, params } => {
                        requirements::native(&name.to_ascii_lowercase(), params, offset as u64)
                            .map_err(|err| format!("preroll requirement for {name}: {err:?}"))?
                            .bars as usize
                    }
                };
                out.include(base.clone(), bars, None);
            }
        }
    }
    let Some(plan) = graph else { return Ok(out) };
    let indicators: Vec<_> = plan
        .nodes
        .values()
        .filter(|node| node.kind == "indicator")
        .collect();
    let aliases: HashSet<_> = indicators
        .iter()
        .filter_map(|node| {
            node.data
                .get("alias")
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
        .collect();

    let mut offsets = HashMap::<&str, usize>::new();
    for node in plan.nodes.values().filter(|node| node.kind == "condition") {
        let candle_offset =
            if node.data.get("candle_reference").and_then(Value::as_str) == Some("closed_offset") {
                node.data
                    .get("candle_offset_bars")
                    .and_then(Value::as_u64)
                    .unwrap_or(1) as usize
            } else {
                0
            };
        if let Some(expression) = node
            .data
            .get("expression")
            .and_then(Value::as_str)
            .filter(|_| node.data.get("mode").and_then(Value::as_str) == Some("expression"))
        {
            let dependencies = crate::graph_runtime::expression::observed_series_dependencies(
                expression,
                &plan.params,
                &aliases,
                requirements::LIMIT as usize,
            )?;
            if let Some(offset) = dependencies.price_offsets.last() {
                out.include(
                    node_series_ref(node, &timeframe),
                    candle_offset + offset,
                    None,
                );
            }
            for (alias, values) in dependencies.indicator_offsets {
                for indicator in indicators.iter().filter(|indicator| {
                    indicator.data.get("alias").and_then(Value::as_str) == Some(alias.as_str())
                }) {
                    let offset = offsets.entry(&indicator.id).or_default();
                    *offset = (*offset).max(candle_offset + values.last().copied().unwrap_or(0));
                }
            }
        } else {
            let cross = node
                .data
                .get("operator")
                .and_then(Value::as_str)
                .is_some_and(|op| op.contains("cross"));
            let offset = candle_offset
                + usize::from(cross)
                + crate::graph_runtime::model::condition_extra_lookback(&node.data);
            for series in condition_input_series_refs(plan, node, &timeframe) {
                // A coarser or peer series can carry its last closed price
                // across the start boundary before its first active row.
                let bars = offset + usize::from(series != base);
                out.include(series, bars, None);
            }
            for indicator in indicators
                .iter()
                .filter(|indicator| condition_uses_indicator(node, indicator))
            {
                let current = offsets.entry(&indicator.id).or_default();
                *current = (*current).max(offset);
            }
        }
    }
    for node in indicators {
        let id = node
            .data
            .get("indicator_id")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let output = node
            .data
            .get("output")
            .and_then(Value::as_str)
            .unwrap_or("value");
        let params = node
            .data
            .get("params")
            .and_then(Value::as_object)
            .into_iter()
            .flatten()
            .map(|(key, value)| {
                (
                    key.clone(),
                    crate::graph_runtime::interpreter::resolve_param_value(value, &plan.params),
                )
            })
            .collect::<BTreeMap<_, _>>();
        let offset = offsets.get(node.id.as_str()).copied().unwrap_or(0);
        let bars = requirements::builder(id, output, &params, 0)
            .map_err(|err| format!("preroll requirement for {id}.{output}: {err:?}"))?
            .bars as usize
            + source_chain_extra_bars(&node.data, &plan.params, 0)?;
        out.include(
            node_series_ref(node, &timeframe),
            bars + offset,
            is_benchmark_indicator_id(id).then(|| node_benchmark_target(node)),
        );
    }
    if let Some(regime) = &plan.risk.protection.regime {
        out.include(
            base,
            regime
                .trend_period
                .max(regime.rsi_period + regime.regime_lookback),
            None,
        );
    }
    Ok(out)
}

/// A child fed by `source = parent` first gets a value once the parent has produced
/// its first finite value, so it needs `required(parent) + required(child) - 1`
/// bars; this returns `required(parent) - 1` per chain level (recursive).
fn source_chain_extra_bars(
    data: &serde_json::Map<String, Value>,
    plan_params: &BTreeMap<String, Value>,
    depth: usize,
) -> Result<usize, String> {
    let Some(parent) = data.get("source_node").and_then(Value::as_object) else {
        return Ok(0);
    };
    if depth >= 32 {
        return Err("INDICATOR_SOURCE_CYCLE: 지표 입력 원천(source) 체인이 너무 깁니다".to_string());
    }
    let id = parent.get("indicator_id").and_then(Value::as_str).unwrap_or_default();
    let output = parent.get("output").and_then(Value::as_str).unwrap_or("value");
    let params = parent
        .get("params")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .map(|(key, value)| (key.clone(), crate::graph_runtime::interpreter::resolve_param_value(value, plan_params)))
        .collect::<BTreeMap<_, _>>();
    let own = requirements::builder(id, output, &params, 0)
        .map_err(|err| format!("preroll requirement for {id}.{output}: {err:?}"))?
        .bars as usize;
    Ok(own.saturating_sub(1) + source_chain_extra_bars(parent, plan_params, depth + 1)?)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Coordinate {
    pub market: String,
    pub symbol: String,
    pub timeframe: String,
    pub session: String,
    pub target: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct PrerollDiagnostic {
    #[serde(flatten)]
    pub coordinate: Coordinate,
    pub required_bars: usize,
    pub acquired_preroll_bars: usize,
    pub shortfall_bars: usize,
    pub affected_bars: usize,
    pub affected_start: Option<i64>,
    pub affected_end: Option<i64>,
    pub first_ready_at: Option<i64>,
    pub excluded_after_end_bars: usize,
    pub message: String,
}

/// Convert canonical period labels and minute labels to C1 instants.
pub(crate) fn availability(
    ts: i64,
    market: &str,
    timeframe: &str,
    minute_end_label: bool,
) -> Result<i64, String> {
    if let Some(minutes) = crate::candle_store::minute_ncnt(timeframe) {
        return Ok(ts
            + if minute_end_label {
                0
            } else {
                i64::from(minutes) * 60
            });
    }
    let period = crate::historical_reader::normalize_timeframe(timeframe);
    crate::backtester::period_available_at(ts, &period, market == "us")
}

#[derive(Debug, Serialize)]
pub(crate) struct Selection {
    pub range: Range<usize>,
    pub diagnostic: PrerollDiagnostic,
}

pub(crate) fn select(
    available: &[i64],
    start: i64,
    end: i64,
    as_of: i64,
    required: usize,
    coordinate: Coordinate,
) -> Result<Selection, String> {
    if start > end || available.windows(2).any(|rows| rows[0] >= rows[1]) {
        return Err("preroll requires ordered distinct rows and a valid request window".into());
    }
    let through_end = available.partition_point(|stamp| *stamp <= end);
    let stop = available.partition_point(|stamp| *stamp <= end.min(as_of));
    let active = available[..stop].partition_point(|stamp| *stamp < start);
    let prefix_start = active.saturating_sub(required);
    let acquired = active - prefix_start;
    let shortfall = required - acquired;
    // The current row also participates in calculation. Thus the last
    // missing prefix row can leave the active window completely unaffected.
    let first_ready = active.saturating_add(shortfall.saturating_sub(1)).min(stop);
    let affected_bars = first_ready - active;
    let affected_start = (affected_bars > 0).then(|| available[active]);
    let affected_end = (affected_bars > 0).then(|| available[first_ready - 1]);
    let first_ready_at = (first_ready < stop).then(|| available[first_ready]);
    let message = if shortfall == 0 {
        String::new()
    } else {
        let span = affected_start
            .zip(affected_end)
            .map(|(from, to)| {
                let date = |ts| {
                    chrono::DateTime::from_timestamp(ts, 0)
                        .map(|at| at.date_naive().to_string())
                        .unwrap_or_default()
                };
                format!(" ({} ~ {})", date(from), date(to))
            })
            .unwrap_or_default();
        format!("준비 자료 부족: {} {} {} — 시작 전 확보 {acquired} / 요구 {required}, 영향 {affected_bars}봉{span}. 준비 전 지표는 값 없음으로 계산했습니다.",
                coordinate.symbol, coordinate.target, coordinate.timeframe)
    };
    Ok(Selection {
        range: prefix_start..stop,
        diagnostic: PrerollDiagnostic {
            coordinate,
            required_bars: required,
            acquired_preroll_bars: acquired,
            shortfall_bars: shortfall,
            affected_bars,
            affected_start,
            affected_end,
            first_ready_at,
            excluded_after_end_bars: available.len() - through_end,
            message,
        },
    })
}

#[derive(Deserialize)]
#[serde(tag = "operation", rename_all = "snake_case")]
enum PrepareRequest {
    Requirements {
        strategy_yaml: String,
        #[serde(default)]
        param_overrides: BTreeMap<String, Value>,
        timeframe: String,
        market: String,
    },
    Select {
        labels: Vec<i64>,
        minute_end_label: bool,
        start: i64,
        end: i64,
        as_of: i64,
        required_bars: usize,
        coordinate: Coordinate,
    },
}

#[derive(Serialize)]
struct SeriesRequirement<'a> {
    target: &'a str,
    timeframe: &'a str,
    required_bars: usize,
}

pub(crate) fn run_cli() -> anyhow::Result<()> {
    let input = serde_json::from_reader(std::io::stdin().lock())?;
    let output = std::io::stdout().lock();
    match input {
        PrepareRequest::Requirements {
            strategy_yaml,
            param_overrides,
            timeframe,
            market,
        } => {
            let doc = crate::parser::parse_yaml_str(&strategy_yaml)
                .map_err(|error| anyhow::anyhow!("{error}"))?;
            let (buy, sell, graph) =
                crate::backtest_api::prepare_strategy(&doc, &param_overrides, &timeframe, &market)
                    .map_err(anyhow::Error::msg)?;
            let req =
                strategy_requirements(&timeframe, [buy.as_ref(), sell.as_ref()], graph.as_ref())
                    .map_err(anyhow::Error::msg)?;
            let rows = |map: &HashMap<RuntimeSeriesRef, usize>| {
                let mut rows = map
                    .iter()
                    .map(|(series, bars)| SeriesRequirement {
                        target: &series.target,
                        timeframe: &series.timeframe,
                        required_bars: *bars,
                    })
                    .collect::<Vec<_>>();
                rows.sort_by_key(|row| (row.target, row.timeframe));
                serde_json::to_value(rows)
            };
            serde_json::to_writer(
                output,
                &serde_json::json!({
                    "series": rows(&req.series)?, "benchmarks": rows(&req.benchmarks)?,
                }),
            )?;
        }
        PrepareRequest::Select {
            labels,
            minute_end_label,
            start,
            end,
            as_of,
            required_bars,
            coordinate,
        } => {
            let available = labels
                .into_iter()
                .map(|label| {
                    availability(
                        label,
                        &coordinate.market,
                        &coordinate.timeframe,
                        minute_end_label,
                    )
                })
                .collect::<Result<Vec<_>, _>>()
                .map_err(anyhow::Error::msg)?;
            let result = select(&available, start, end, as_of, required_bars, coordinate)
                .map_err(anyhow::Error::msg)?;
            serde_json::to_writer(
                output,
                &serde_json::json!({
                    "available": &available[result.range.clone()],
                    "range": result.range, "diagnostic": result.diagnostic,
                }),
            )?;
        }
    }
    Ok(())
}
