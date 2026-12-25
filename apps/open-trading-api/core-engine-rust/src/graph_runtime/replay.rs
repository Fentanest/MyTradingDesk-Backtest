use crate::{
    candle::Candle,
    graph_runtime::{
        interpreter::{
            build_replay_indicator_cache_with_state, evaluate_graph_plan_with_prepared_cache,
            GraphOrderSize, RuntimeGraphSignal,
        },
        model::{RuntimeGraphPlan, RuntimeSeriesContext},
        state::{
            apply_graph_state_updates, seed_graph_state_defaults, sync_builtin_state_from_fill,
            sync_builtin_state_from_price, STATE_POSITION_STATE,
        },
    },
    strategy_runtime_types::Side,
    strategy::Action,
    strategy_runtime_stock::WatchBotStockRuntime,
};

#[derive(Debug, Clone)]
pub struct ExecutePreviewOutcome {
    pub action: Action,
    pub reason: String,
    pub replayed_bars: usize,
    pub simulated_orders: usize,
    pub position_open: bool,
    pub position_state: Option<String>,
}

fn apply_execute_fill(
    row: &mut WatchBotStockRuntime,
    signal: &RuntimeGraphSignal,
    close: f64,
) -> bool {
    match signal.action {
        Action::Buy if row.strategy_qty.unwrap_or_default() == 0 && close > 0.0 => {
            let previous_qty = row.strategy_qty.unwrap_or_default();
            row.strategy_qty = Some(1);
            row.strategy_cost_amount = Some(close.round().max(0.0) as u64);
            row.strategy_avg_entry_price = Some(close);
            row.strategy_peak_price = Some(
                row.strategy_peak_price
                    .map(|value| value.max(close))
                    .unwrap_or(close),
            );
            row.strategy_trough_price = Some(
                row.strategy_trough_price
                    .map(|value| value.min(close))
                    .unwrap_or(close),
            );
            sync_builtin_state_from_fill(row, Side::Buy, previous_qty, close);
            apply_graph_state_updates(row, &signal.post_fill_state_updates);
            true
        }
        Action::Sell if row.strategy_qty.unwrap_or_default() > 0 && close > 0.0 => {
            let previous_qty = row.strategy_qty.unwrap_or_default();
            row.strategy_qty = Some(0);
            row.strategy_cost_amount = Some(0);
            row.strategy_avg_entry_price = None;
            row.strategy_peak_price = None;
            row.strategy_trough_price = None;
            sync_builtin_state_from_fill(row, Side::Sell, previous_qty, close);
            apply_graph_state_updates(row, &signal.post_fill_state_updates);
            true
        }
        _ => false,
    }
}

/// One non-HOLD signal produced during a replay, with whether the replay's
/// single-share fill model actually opened/closed a position on it.
#[derive(Debug, Clone)]
pub struct TracedSignal {
    pub index: usize,
    pub signal: RuntimeGraphSignal,
    pub filled: bool,
}

pub fn replay_execute_preview_with_context(
    plan: &RuntimeGraphPlan,
    symbol: &str,
    candles: &[Candle],
    series_context: Option<&RuntimeSeriesContext>,
) -> Result<ExecutePreviewOutcome, String> {
    replay_with_trace(plan, symbol, candles, series_context).map(|(outcome, _)| outcome)
}

/// Same replay as `replay_execute_preview_with_context`, additionally returning
/// every non-HOLD signal in bar order (chart signal preview).
pub fn replay_with_trace(
    plan: &RuntimeGraphPlan,
    symbol: &str,
    candles: &[Candle],
    series_context: Option<&RuntimeSeriesContext>,
) -> Result<(ExecutePreviewOutcome, Vec<TracedSignal>), String> {
    replay_with_trace_with_state(plan, symbol, candles, series_context, None)
}

/// Replay with the run's evaluation state (`__n2_session_timezone`,
/// `__n2_market_session`, `__historical_replay`, `__historical_date_bars`).
/// The state seeds `row.graph_state` for every bar and is also passed to the
/// replay indicator cache so session-scoped indicators match the live run.
pub fn replay_with_trace_with_state(
    plan: &RuntimeGraphPlan,
    symbol: &str,
    candles: &[Candle],
    series_context: Option<&RuntimeSeriesContext>,
    initial_state: Option<&std::collections::BTreeMap<String, serde_json::Value>>,
) -> Result<(ExecutePreviewOutcome, Vec<TracedSignal>), String> {
    let mut trace = Vec::new();
    let mut row = WatchBotStockRuntime {
        code: symbol.to_string(),
        name: symbol.to_string(),
        strategy_qty: Some(0),
        ..WatchBotStockRuntime::default()
    };
    seed_graph_state_defaults(&mut row, &plan.state_defaults);
    if let Some(initial_state) = initial_state {
        for (key, value) in initial_state {
            row.graph_state.insert(key.clone(), value.clone());
        }
    }

    let mut last_signal = RuntimeGraphSignal {
        action: Action::Hold,
        size: GraphOrderSize::Full,
        position_adjustment: false,
        reason: "graph runtime: no signal".to_string(),
        immediate_state_updates: Default::default(),
        post_fill_state_updates: Default::default(),
    };
    let mut simulated_orders = 0_usize;
    // O(N) replay: every prefix-stable indicator series is computed once over the
    // full candle range up front; only prefix-dependent aliases (divergence
    // family) are recomputed per bar. See `build_replay_indicator_cache` for the
    // per-indicator identity proof (bar i still only observes data <= i).
    let mut indicator_cache = build_replay_indicator_cache_with_state(
        plan,
        candles,
        series_context,
        initial_state,
    );

    for index in 0..candles.len() {
        let candle = candles[index];
        let close = candle.close.max(0.0);
        let history = &candles[..=index];
        if row.strategy_qty.unwrap_or_default() > 0 {
            row.strategy_peak_price = Some(
                row.strategy_peak_price
                    .map(|value| value.max(close))
                    .unwrap_or(close),
            );
            row.strategy_trough_price = Some(
                row.strategy_trough_price
                    .map(|value| value.min(close))
                    .unwrap_or(close),
            );
            sync_builtin_state_from_price(&mut row, Some(close));
        } else {
            sync_builtin_state_from_price(&mut row, None);
        }

        let signal = evaluate_graph_plan_with_prepared_cache(
            plan,
            &row,
            history,
            series_context,
            &std::collections::BTreeMap::new(),
            indicator_cache.for_prefix_with_state(plan, history, series_context, initial_state),
        )?;
        if !signal.immediate_state_updates.is_empty() {
            apply_graph_state_updates(&mut row, &signal.immediate_state_updates);
        }
        let filled = apply_execute_fill(&mut row, &signal, close);
        if filled {
            simulated_orders += 1;
        }
        if !matches!(signal.action, Action::Hold) {
            trace.push(TracedSignal { index, signal: signal.clone(), filled });
        }
        last_signal = signal;
    }

    let position_state = row
        .graph_state
        .get(STATE_POSITION_STATE)
        .and_then(|value| value.as_str())
        .map(ToOwned::to_owned);
    Ok((
        ExecutePreviewOutcome {
            action: last_signal.action,
            reason: last_signal.reason,
            replayed_bars: candles.len(),
            simulated_orders,
            position_open: row.strategy_qty.unwrap_or_default() > 0,
            position_state,
        },
        trace,
    ))
}

#[cfg(test)]
pub fn replay_execute_preview(
    plan: &RuntimeGraphPlan,
    symbol: &str,
    candles: &[Candle],
) -> Result<ExecutePreviewOutcome, String> {
    replay_execute_preview_with_context(plan, symbol, candles, None)
}

#[cfg(test)]
mod tests {
    use serde_json::{Map, Value};

    use super::*;
    use crate::graph_runtime::interpreter::build_replay_indicator_cache;
    use crate::graph_runtime::model::{build_plan, RuntimeGraphEdge, RuntimeGraphNode};

    fn sample_candle(ts: i64, close: f64) -> Candle {
        Candle {
            ts,
            open: close,
            high: close,
            low: close,
            close,
            volume: 1.0,
        }
    }

    #[test]
    fn replay_preview_tracks_stateful_entry_and_exit() {
        let plan = build_plan(
            "bar_close".to_string(),
            Default::default(),
            Default::default(),
            Default::default(),
            vec![
                RuntimeGraphNode {
                    id: "trigger".to_string(),
                    kind: "trigger".to_string(),
                    title: "bar_close".to_string(),
                    data: Map::from_iter([(
                        "trigger".to_string(),
                        Value::String("bar_close".to_string()),
                    )]),
                },
                RuntimeGraphNode {
                    id: "flat_gate".to_string(),
                    kind: "condition".to_string(),
                    title: "flat".to_string(),
                    data: Map::from_iter([
                        ("mode".to_string(), Value::String("expression".to_string())),
                        (
                            "expression".to_string(),
                            Value::String("state.position_state == \"flat\"".to_string()),
                        ),
                    ]),
                },
                RuntimeGraphNode {
                    id: "buy".to_string(),
                    kind: "action".to_string(),
                    title: "buy".to_string(),
                    data: Map::from_iter([("action".to_string(), Value::String("buy".to_string()))]),
                },
                RuntimeGraphNode {
                    id: "exit_gate".to_string(),
                    kind: "condition".to_string(),
                    title: "pullback".to_string(),
                    data: Map::from_iter([
                        ("mode".to_string(), Value::String("expression".to_string())),
                        (
                            "expression".to_string(),
                            Value::String(
                                "state.position_state == \"in_position\" && close <= state.highest_since_entry * 0.95"
                                    .to_string(),
                            ),
                        ),
                    ]),
                },
                RuntimeGraphNode {
                    id: "sell".to_string(),
                    kind: "action".to_string(),
                    title: "sell".to_string(),
                    data: Map::from_iter([("action".to_string(), Value::String("sell".to_string()))]),
                },
            ],
            vec![
                RuntimeGraphEdge {
                    source: "trigger".to_string(),
                    target: "flat_gate".to_string(),
                    branch: None,
                },
                RuntimeGraphEdge {
                    source: "flat_gate".to_string(),
                    target: "buy".to_string(),
                    branch: Some("true".to_string()),
                },
                RuntimeGraphEdge {
                    source: "trigger".to_string(),
                    target: "exit_gate".to_string(),
                    branch: None,
                },
                RuntimeGraphEdge {
                    source: "exit_gate".to_string(),
                    target: "sell".to_string(),
                    branch: Some("true".to_string()),
                },
            ],
        )
        .expect("plan");

        let candles = vec![
            sample_candle(1, 100.0),
            sample_candle(2, 110.0),
            sample_candle(3, 103.0),
        ];
        let preview = replay_execute_preview(&plan, "005930", &candles).expect("preview");

        assert!(matches!(preview.action, Action::Sell));
        assert_eq!(preview.simulated_orders, 2);
        assert!(!preview.position_open);
        assert_eq!(preview.position_state.as_deref(), Some("flat"));
    }

    /// Identity proof for the replay precompute at the SIGNAL level: replaying an
    /// indicator-driven strategy through the new prepared-cache path must produce,
    /// bar for bar, exactly the signals of the legacy path (per-prefix
    /// `evaluate_graph_plan_with_context`, i.e. rebuilding the indicator cache
    /// from the growing prefix on every bar).
    #[test]
    fn replay_preview_matches_legacy_per_prefix_evaluation() {
        use serde_json::json;
        use std::collections::BTreeMap;

        let indicator =
            |id: &str, alias: &str, indicator_id: &str, params: Vec<(&str, serde_json::Value)>| {
                let mut data = Map::from_iter([
                    ("alias".to_string(), Value::String(alias.to_string())),
                    (
                        "indicator_id".to_string(),
                        Value::String(indicator_id.to_string()),
                    ),
                ]);
                data.insert(
                    "params".to_string(),
                    Value::Object(Map::from_iter(
                        params.into_iter().map(|(k, v)| (k.to_string(), v)),
                    )),
                );
                RuntimeGraphNode {
                    id: id.to_string(),
                    kind: "indicator".to_string(),
                    title: alias.to_string(),
                    data,
                }
            };
        let nodes = vec![
            RuntimeGraphNode {
                id: "trigger".to_string(),
                kind: "trigger".to_string(),
                title: "bar_close".to_string(),
                data: Map::from_iter([(
                    "trigger".to_string(),
                    Value::String("bar_close".to_string()),
                )]),
            },
            // Prefix-stable indicators (precomputed once by the fast path) ...
            indicator("n_sma", "sma5", "sma", vec![("period", json!(5))]),
            indicator("n_ema", "ema3", "ema", vec![("period", json!(3))]),
            // ... and a prefix-dependent one (recomputed per prefix by the fast path).
            indicator(
                "n_div",
                "div_bull",
                "rsi_divergence_bull",
                vec![
                    ("period", json!(3)),
                    ("pivot_span", json!(1)),
                    ("lookback_bars", json!(8)),
                ],
            ),
            RuntimeGraphNode {
                id: "flat_gate".to_string(),
                kind: "condition".to_string(),
                title: "flat".to_string(),
                data: Map::from_iter([
                    ("mode".to_string(), Value::String("expression".to_string())),
                    (
                        "expression".to_string(),
                        Value::String("state.position_state == \"flat\"".to_string()),
                    ),
                ]),
            },
            // Operand condition reading the indicator cache: close crosses above sma5.
            RuntimeGraphNode {
                id: "cross_cond".to_string(),
                kind: "condition".to_string(),
                title: "cross".to_string(),
                data: Map::from_iter([
                    ("left_type".to_string(), Value::String("price".to_string())),
                    (
                        "left_price_field".to_string(),
                        Value::String("close".to_string()),
                    ),
                    (
                        "operator".to_string(),
                        Value::String("cross_above".to_string()),
                    ),
                    (
                        "right_type".to_string(),
                        Value::String("indicator".to_string()),
                    ),
                    (
                        "right_indicator_alias".to_string(),
                        Value::String("sma5".to_string()),
                    ),
                ]),
            },
            // Chained gate on the prefix-dependent alias: div_bull < 0.5.
            RuntimeGraphNode {
                id: "div_cond".to_string(),
                kind: "condition".to_string(),
                title: "no divergence".to_string(),
                data: Map::from_iter([
                    (
                        "left_type".to_string(),
                        Value::String("indicator".to_string()),
                    ),
                    (
                        "left_indicator_alias".to_string(),
                        Value::String("div_bull".to_string()),
                    ),
                    (
                        "operator".to_string(),
                        Value::String("less_than".to_string()),
                    ),
                    ("right_type".to_string(), Value::String("value".to_string())),
                    ("right_value".to_string(), Value::from(0.5)),
                ]),
            },
            RuntimeGraphNode {
                id: "buy".to_string(),
                kind: "action".to_string(),
                title: "buy".to_string(),
                data: Map::from_iter([("action".to_string(), Value::String("buy".to_string()))]),
            },
            // Exit via expression reading the ema3 alias from the cache.
            RuntimeGraphNode {
                id: "exit_gate".to_string(),
                kind: "condition".to_string(),
                title: "exit".to_string(),
                data: Map::from_iter([
                    ("mode".to_string(), Value::String("expression".to_string())),
                    (
                        "expression".to_string(),
                        Value::String(
                            "state.position_state == \"in_position\" && close < ema3".to_string(),
                        ),
                    ),
                ]),
            },
            RuntimeGraphNode {
                id: "sell".to_string(),
                kind: "action".to_string(),
                title: "sell".to_string(),
                data: Map::from_iter([("action".to_string(), Value::String("sell".to_string()))]),
            },
        ];
        let edge = |source: &str, target: &str, branch: Option<&str>| RuntimeGraphEdge {
            source: source.to_string(),
            target: target.to_string(),
            branch: branch.map(str::to_string),
        };
        let plan = build_plan(
            "bar_close".to_string(),
            Default::default(),
            Default::default(),
            Default::default(),
            nodes,
            vec![
                edge("trigger", "flat_gate", None),
                edge("flat_gate", "cross_cond", Some("true")),
                edge("cross_cond", "div_cond", Some("true")),
                edge("div_cond", "buy", Some("true")),
                edge("trigger", "exit_gate", None),
                edge("exit_gate", "sell", Some("true")),
            ],
        )
        .expect("plan");

        // Enough movement for two full entry/exit cycles.
        let closes = [
            100.0, 99.0, 98.0, 97.0, 96.0, 95.0, 94.0, 100.0, 103.0, 106.0, 104.0, 96.0, 95.0,
            94.0, 101.0, 105.0, 107.0, 106.0, 96.0, 95.0,
        ];
        let candles: Vec<Candle> = closes
            .iter()
            .enumerate()
            .map(|(i, close)| sample_candle(i as i64 + 1, *close))
            .collect();

        // Legacy per-prefix replay (the pre-optimization behaviour), tracing every
        // per-bar signal.
        let mut row = WatchBotStockRuntime {
            code: "TEST".to_string(),
            name: "TEST".to_string(),
            strategy_qty: Some(0),
            ..WatchBotStockRuntime::default()
        };
        seed_graph_state_defaults(&mut row, &plan.state_defaults);
        let mut legacy_orders = 0usize;
        let mut legacy_trace = Vec::new();
        for index in 0..candles.len() {
            let close = candles[index].close.max(0.0);
            let history = &candles[..=index];
            if row.strategy_qty.unwrap_or_default() > 0 {
                row.strategy_peak_price = Some(
                    row.strategy_peak_price
                        .map(|value| value.max(close))
                        .unwrap_or(close),
                );
                row.strategy_trough_price = Some(
                    row.strategy_trough_price
                        .map(|value| value.min(close))
                        .unwrap_or(close),
                );
                sync_builtin_state_from_price(&mut row, Some(close));
            } else {
                sync_builtin_state_from_price(&mut row, None);
            }
            let signal = crate::graph_runtime::interpreter::evaluate_graph_plan_with_context(
                &plan,
                &row,
                history,
                None,
                &BTreeMap::new(),
            )
            .expect("legacy signal");
            if !signal.immediate_state_updates.is_empty() {
                apply_graph_state_updates(&mut row, &signal.immediate_state_updates);
            }
            let filled = apply_execute_fill(&mut row, &signal, close);
            if filled {
                legacy_orders += 1;
            }
            legacy_trace.push((
                format!("{:?}", signal.action),
                signal.reason.clone(),
                signal.immediate_state_updates.clone(),
                signal.post_fill_state_updates.clone(),
                filled,
            ));
        }
        let legacy_position_state = row
            .graph_state
            .get(STATE_POSITION_STATE)
            .and_then(|value| value.as_str())
            .map(ToOwned::to_owned);
        // The scenario must actually trade (two entries + two exits).
        assert_eq!(legacy_orders, 4, "scenario should trade two round trips");

        // Fast path, traced bar-by-bar through the same loop.
        let mut fast_row = WatchBotStockRuntime {
            code: "TEST".to_string(),
            name: "TEST".to_string(),
            strategy_qty: Some(0),
            ..WatchBotStockRuntime::default()
        };
        seed_graph_state_defaults(&mut fast_row, &plan.state_defaults);
        let mut fast_trace = Vec::new();
        let mut indicator_cache = build_replay_indicator_cache(&plan, &candles, None);
        for index in 0..candles.len() {
            let close = candles[index].close.max(0.0);
            let history = &candles[..=index];
            if fast_row.strategy_qty.unwrap_or_default() > 0 {
                fast_row.strategy_peak_price = Some(
                    fast_row
                        .strategy_peak_price
                        .map(|value| value.max(close))
                        .unwrap_or(close),
                );
                fast_row.strategy_trough_price = Some(
                    fast_row
                        .strategy_trough_price
                        .map(|value| value.min(close))
                        .unwrap_or(close),
                );
                sync_builtin_state_from_price(&mut fast_row, Some(close));
            } else {
                sync_builtin_state_from_price(&mut fast_row, None);
            }
            let signal = evaluate_graph_plan_with_prepared_cache(
                &plan,
                &fast_row,
                history,
                None,
                &BTreeMap::new(),
                indicator_cache.for_prefix(&plan, history, None),
            )
            .expect("fast signal");
            if !signal.immediate_state_updates.is_empty() {
                apply_graph_state_updates(&mut fast_row, &signal.immediate_state_updates);
            }
            let filled = apply_execute_fill(&mut fast_row, &signal, close);
            fast_trace.push((
                format!("{:?}", signal.action),
                signal.reason.clone(),
                signal.immediate_state_updates.clone(),
                signal.post_fill_state_updates.clone(),
                filled,
            ));
        }
        assert_eq!(
            fast_trace, legacy_trace,
            "per-bar signals must be identical between the precomputed replay and the legacy per-prefix replay"
        );

        // And the public entry point (which uses the fast path internally) must
        // agree with the legacy outcome.
        let preview = replay_execute_preview(&plan, "TEST", &candles).expect("preview");
        assert_eq!(preview.replayed_bars, candles.len());
        assert_eq!(preview.simulated_orders, legacy_orders);
        assert_eq!(
            preview.position_open,
            row.strategy_qty.unwrap_or_default() > 0
        );
        assert_eq!(preview.position_state, legacy_position_state);
        let (last_action, last_reason, ..) = legacy_trace.last().expect("trace");
        assert_eq!(&format!("{:?}", preview.action), last_action);
        assert_eq!(&preview.reason, last_reason);
    }
}
