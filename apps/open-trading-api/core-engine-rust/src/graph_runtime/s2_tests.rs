//! BT #80 / WTS #139 S2: ATR / R-multiple exits, time_stop N bars / N days, re-entry
//! cooldown and scale-in cap — executed through the real plan builder and evaluator.
use std::collections::BTreeMap;

use serde_json::Value;

use super::*;
use crate::graph_runtime::model::build_plan_from_strategy;

const T0: i64 = 1_800_000_000; // a UTC midnight-aligned day boundary is not required here

fn plan(risk_yaml: &str, entry_always: bool) -> RuntimeGraphPlan {
    let entry = if entry_always { "{indicator: close, operator: greater_than, value: 0}" } else { "{indicator: close, operator: greater_than, value: 1000000}" };
    let doc = format!(
        "version: \"1.2\"\nmetadata: {{name: t}}\nstrategy:\n  id: t\n  entry: {{logic: AND, conditions: [{entry}]}}\n  exit: {{logic: OR, conditions: [{{indicator: close, operator: less_than, value: 0}}]}}\nrisk:\n{risk_yaml}"
    );
    let strategy = crate::parser::parse_yaml_str(&doc).expect("parse");
    build_plan_from_strategy(&strategy, &BTreeMap::new()).expect("build").expect("plan")
}

/// Bars with a constant 2.0 range and flat closes, so Wilder ATR is exactly 2.0.
fn flat_bars(n: usize, step: i64, close: f64) -> Vec<Candle> {
    (0..n)
        .map(|i| Candle::new(T0 + i as i64 * step, close, close + 1.0, close - 1.0, close, 100.0))
        .collect()
}

fn row(pairs: &[(&str, Value)]) -> WatchBotStockRuntime {
    let mut row = WatchBotStockRuntime::default();
    row.graph_state = pairs.iter().map(|(k, v)| (k.to_string(), v.clone())).collect();
    row
}

fn held(entry_ts: i64) -> Vec<(&'static str, Value)> {
    vec![
        ("position_state", Value::from("in_position")),
        ("entry_price", Value::from(100.0)),
        ("highest_since_entry", Value::from(100.0)),
        ("entry_time", Value::from(entry_ts)),
    ]
}

fn run(plan: &RuntimeGraphPlan, state: &[(&str, Value)], candles: &[Candle]) -> RuntimeGraphSignal {
    evaluate_graph_plan(plan, &row(state), candles).expect("signal")
}

#[test]
fn atr_stop_loss_uses_entry_atr_and_never_fires_during_warmup() {
    let p = plan("  stop_loss: {enabled: true, basis: atr, atr_period: 3, atr_multiplier: 2}\n", false);
    let mut bars = flat_bars(6, 60, 100.0);
    // ATR = 2.0 -> stop = 100 - 2*2 = 96. Close 97 holds, 96 exits.
    bars.push(Candle::new(T0 + 6 * 60, 100.0, 100.0, 97.0, 97.0, 1.0));
    let state = held(T0 + 5 * 60);
    assert!(matches!(run(&p, &state, &bars).action, Action::Hold));
    bars.push(Candle::new(T0 + 7 * 60, 97.0, 97.0, 96.0, 96.0, 1.0));
    let sig = run(&p, &state, &bars);
    assert!(matches!(sig.action, Action::Sell));
    assert_eq!(sig.reason, "STOP_LOSS");
    // Warm-up: fewer bars than the period -> ATR unknown -> never fires, even far below entry.
    let short = vec![Candle::new(T0, 100.0, 100.0, 50.0, 50.0, 1.0), Candle::new(T0 + 60, 50.0, 50.0, 40.0, 40.0, 1.0)];
    assert!(matches!(run(&p, &held(T0), &short).action, Action::Hold));
    // A stamped entry ATR is authoritative and frozen: a NaN/0 stamp falls back to recompute.
    let mut stamped = held(T0 + 5 * 60);
    stamped.push(("entry_atr", Value::from(10.0)));
    assert!(matches!(run(&p, &stamped, &bars).action, Action::Hold), "stop at 80 with stamped ATR 10");
}

#[test]
fn r_multiple_take_profit_is_never_a_protective_exit_and_needs_valid_one_r() {
    let p = plan(
        "  stop_loss: {enabled: true, basis: atr, atr_period: 3, atr_multiplier: 2}\n  take_profit: {enabled: true, basis: r_multiple, r_multiple: 2}\n",
        false,
    );
    // 1R = 2*2 = 4 -> target 108.
    let mut bars = flat_bars(6, 60, 100.0);
    bars.push(Candle::new(T0 + 6 * 60, 100.0, 108.0, 100.0, 107.0, 1.0));
    let state = held(T0 + 5 * 60);
    assert!(matches!(run(&p, &state, &bars).action, Action::Hold));
    bars.push(Candle::new(T0 + 7 * 60, 107.0, 109.0, 107.0, 108.0, 1.0));
    let sig = run(&p, &state, &bars);
    assert!(matches!(sig.action, Action::Sell));
    // take_profit stays a general sell (manual approval), never a protective reason.
    assert!(!matches!(sig.reason.as_str(), "STOP_LOSS" | "BREAK_EVEN" | "TRAILING_STOP" | "TIME_STOP" | "TIME_WINDOW_GUARD"), "{}", sig.reason);
    // ATR unknown (warm-up) -> 1R unknown -> no take-profit.
    let short = vec![Candle::new(T0, 100.0, 200.0, 100.0, 200.0, 1.0)];
    assert!(matches!(run(&p, &held(T0), &short).action, Action::Hold));
    // %-stop based 1R.
    let p2 = plan("  stop_loss: {enabled: true, percent: 5}\n  take_profit: {enabled: true, basis: r_multiple, r_multiple: 2}\n", false);
    let c = |close: f64| vec![Candle::new(T0, close, close, close, close, 1.0), Candle::new(T0 + 60, close, close, close, close, 1.0)];
    assert!(matches!(run(&p2, &held(T0), &c(109.0)).action, Action::Hold));
    assert!(matches!(run(&p2, &held(T0), &c(110.0)).action, Action::Sell));
}

#[test]
fn atr_take_profit_uses_its_own_period() {
    let p = plan("  take_profit: {enabled: true, basis: atr, atr_period: 3, atr_multiplier: 3}\n", false);
    let mut bars = flat_bars(6, 60, 100.0);
    bars.push(Candle::new(T0 + 6 * 60, 100.0, 105.0, 100.0, 105.0, 1.0));
    assert!(matches!(run(&p, &held(T0 + 5 * 60), &bars).action, Action::Hold)); // target 106
    bars.push(Candle::new(T0 + 7 * 60, 105.0, 107.0, 105.0, 106.0, 1.0));
    assert!(matches!(run(&p, &held(T0 + 5 * 60), &bars).action, Action::Sell));
}

#[test]
fn time_stop_max_bars_counts_bars_after_entry_and_max_days_counts_trading_days() {
    let p = plan("  time_stop: {enabled: false, max_bars: 3}\n", false);
    let bars = flat_bars(5, 60, 100.0);
    let state = held(bars[0].ts);
    // 3 bars after the entry bar needed -> 3 bars total (2 after) holds, 4 total exits.
    assert!(matches!(run(&p, &state, &bars[..3]).action, Action::Hold));
    let sig = run(&p, &state, &bars[..4]);
    assert!(matches!(sig.action, Action::Sell));
    assert_eq!(sig.reason, "TIME_STOP");

    let p = plan("  time_stop: {enabled: false, max_days: 2}\n", false);
    // Daily bars (UTC date keyed) -> unique later trading days.
    let mut state = held(T0);
    state.push(("__historical_date_bars", Value::from(true)));
    let days = flat_bars(4, crate::test_support::time::DAY, 100.0);
    assert!(matches!(run(&p, &state, &days[..2]).action, Action::Hold));
    let sig = run(&p, &state, &days[..3]);
    assert!(matches!(sig.action, Action::Sell));
    assert_eq!(sig.reason, "TIME_STOP");
    // Many intraday bars on the entry day never count as a later day.
    let mut state = held(T0);
    state.push(("__historical_date_bars", Value::from(true)));
    let same_day = flat_bars(10, 60, 100.0);
    assert!(matches!(run(&p, &state, &same_day).action, Action::Hold));
}

#[test]
fn reentry_cooldown_blocks_only_new_entries_and_loss_only_ignores_profit_exits() {
    let any = plan("  reentry_cooldown: {enabled: true, bars: 3}\n", true);
    let bars = flat_bars(6, 60, 100.0);
    fn flat<'a>(pairs: &[(&'a str, Value)]) -> Vec<(&'a str, Value)> {
        let mut v = vec![("position_state", Value::from("flat"))];
        v.extend(pairs.iter().cloned());
        v
    }
    let exit_ts = bars[2].ts;
    // 2 bars after the exit -> blocked; 3 bars -> allowed.
    let sig = run(&any, &flat(&[("last_exit_time", Value::from(exit_ts))]), &bars[..5]);
    assert!(matches!(sig.action, Action::Hold));
    assert!(sig.reason.starts_with("REENTRY_COOLDOWN"), "{}", sig.reason);
    assert!(matches!(run(&any, &flat(&[("last_exit_time", Value::from(exit_ts))]), &bars[..6]).action, Action::Buy));
    // No exit recorded -> entry allowed.
    assert!(matches!(run(&any, &flat(&[]), &bars[..2]).action, Action::Buy));
    // loss_exit: a profit exit (last_loss_exit_time Null) never blocks.
    let loss = plan("  reentry_cooldown: {enabled: true, bars: 3, after: loss_exit}\n", true);
    let profit_exit = flat(&[("last_exit_time", Value::from(exit_ts)), ("last_loss_exit_time", Value::Null)]);
    assert!(matches!(run(&loss, &profit_exit, &bars[..4]).action, Action::Buy));
    let loss_exit = flat(&[("last_exit_time", Value::from(exit_ts)), ("last_loss_exit_time", Value::from(exit_ts))]);
    assert!(matches!(run(&loss, &loss_exit, &bars[..4]).action, Action::Hold));
}

#[test]
fn max_scale_in_count_gates_only_adds_while_held_and_never_exits() {
    let risk = |limit: u64| RuntimeRiskSettings { max_scale_in_count: Some(limit), ..RuntimeRiskSettings::default() };
    let bars = flat_bars(3, 60, 100.0);
    let state = |pairs: &[(&str, Value)]| row(pairs).graph_state;
    let held_with = |count: u64| {
        let mut v = held(bars[0].ts);
        v.push(("scale_in_count", Value::from(count)));
        state(&v)
    };
    assert_eq!(entry_gate_block(&risk(1), &bars, &held_with(0)), None);
    let blocked = entry_gate_block(&risk(1), &bars, &held_with(1)).expect("blocked at the cap");
    assert!(blocked.starts_with("MAX_SCALE_IN_COUNT"), "{blocked}");
    // A fresh (flat) entry is never a scale-in.
    assert_eq!(entry_gate_block(&risk(1), &bars, &state(&[("position_state", Value::from("flat"))])), None);
    // A protective exit is never routed through the gate.
    let p = plan("  max_scale_in_count: 1\n  stop_loss: {enabled: true, percent: 5}\n", true);
    let crash = vec![Candle::new(bars[0].ts, 100.0, 100.0, 90.0, 90.0, 1.0), Candle::new(bars[0].ts + 60, 90.0, 90.0, 90.0, 90.0, 1.0)];
    let mut at_cap = held(bars[0].ts);
    at_cap.push(("scale_in_count", Value::from(1)));
    let sig = run(&p, &at_cap, &crash);
    assert!(matches!(sig.action, Action::Sell));
    assert_eq!(sig.reason, "STOP_LOSS");
}

#[test]
fn entry_stamps_and_full_exit_clears_follow_the_configured_rules() {
    let p = plan("  stop_loss: {enabled: true, basis: atr, atr_period: 3, atr_multiplier: 2}\n  reentry_cooldown: {enabled: true, bars: 2}\n", true);
    let bars = flat_bars(6, 60, 100.0);
    let sig = run(&p, &[("position_state", Value::from("flat"))], &bars);
    assert!(matches!(sig.action, Action::Buy));
    assert_eq!(sig.post_fill_state_updates.get("entry_atr"), Some(&Value::from(2.0)));
    let sell = plan("  stop_loss: {enabled: true, basis: atr, atr_period: 3, atr_multiplier: 2}\n  reentry_cooldown: {enabled: true, bars: 2}\n", false);
    let crash = vec![
        Candle::new(T0, 100.0, 101.0, 99.0, 100.0, 1.0),
        Candle::new(T0 + 60, 100.0, 101.0, 99.0, 100.0, 1.0),
        Candle::new(T0 + 120, 100.0, 101.0, 99.0, 100.0, 1.0),
        Candle::new(T0 + 180, 90.0, 90.0, 90.0, 90.0, 1.0),
    ];
    let sig = run(&sell, &held(T0 + 120), &crash);
    assert!(matches!(sig.action, Action::Sell));
    assert_eq!(sig.post_fill_state_updates.get("entry_atr"), Some(&Value::Null));
    assert_eq!(sig.post_fill_state_updates.get("last_exit_time"), Some(&Value::from(T0 + 180)));
    assert_eq!(sig.post_fill_state_updates.get("last_loss_exit_time"), Some(&Value::from(T0 + 180)));
}

#[test]
fn explicit_graph_atr_trailing_stop_node_fires_and_is_warmup_safe() {
    let p = plan("  trailing_stop: {enabled: true, basis: atr, atr_period: 3, atr_multiplier: 2}\n", false);
    let node = RuntimeGraphNode {
        id: "r".into(), kind: "risk".into(), title: "t".into(),
        data: serde_json::Map::from_iter([("rule".to_string(), Value::from("trailing_stop"))]),
    };
    let eval = |state: &[(&str, Value)], candles: &[Candle]| {
        evaluate_risk_node(&node, candles, &row(state).graph_state, &p.risk)
    };
    let mut state = held(T0);
    state.push(("highest_since_entry", Value::from(110.0)));
    // Wilder ATR(3) after the 107 bar ~3.67 -> line ~102.7 (107 holds); after the 100 bar ~4.78 -> ~100.4.
    let mut bars = flat_bars(6, 60, 100.0);
    bars.push(Candle::new(T0 + 6 * 60, 107.0, 107.0, 107.0, 107.0, 1.0));
    assert!(!eval(&state, &bars));
    bars.push(Candle::new(T0 + 7 * 60, 100.0, 100.0, 100.0, 100.0, 1.0));
    assert!(eval(&state, &bars));
    // Warm-up (fewer bars than the period): never fires.
    assert!(!eval(&state, &[Candle::new(T0, 50.0, 50.0, 50.0, 50.0, 1.0)]));
}

#[test]
fn directly_built_risk_settings_reject_invalid_s2_values() {
    let build = |risk_yaml: &str, tamper: &str| -> Result<(), String> {
        let doc = format!("version: \"1.2\"\nmetadata: {{name: t}}\nstrategy:\n  id: t\nrisk:\n{risk_yaml}");
        let mut strategy = crate::parser::parse_yaml_str(&doc).map_err(|e| e.to_string())?;
        // Bypass the parser: tamper the structs directly.
        let risk = strategy.risk.get_or_insert_with(Default::default);
        match tamper {
            "no_stop" => risk.stop_loss = None,
            "zero_bars" => risk.time_stop = Some(crate::parser::TimeStop { max_bars: Some(0), ..Default::default() }),
            "zero_days" => risk.time_stop = Some(crate::parser::TimeStop { max_days: Some(0), ..Default::default() }),
            _ => risk.max_scale_in_count = Some(0),
        }
        crate::graph_runtime::model::collect_strategy_risk_settings(&strategy).map(|_| ())
    };
    let tp = "  stop_loss: {enabled: true, percent: 3}\n  take_profit: {enabled: true, basis: r_multiple, r_multiple: 2}\n";
    assert!(build(tp, "no_stop").unwrap_err().contains("risk.take_profit.r_multiple"));
    let base = "  stop_loss: {enabled: true, percent: 3}\n";
    assert!(build(base, "zero_bars").unwrap_err().contains("risk.time_stop.max_bars"));
    assert!(build(base, "zero_days").unwrap_err().contains("risk.time_stop.max_days"));
    assert!(build(base, "zero_scale").unwrap_err().contains("risk.max_scale_in_count"));
}
