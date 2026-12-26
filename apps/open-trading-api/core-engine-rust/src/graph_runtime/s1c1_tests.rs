//! BT #79-C1: nested groups / NOT, between, temporal, rising·falling·slope, weekday.
use super::*;
use crate::graph_runtime::model::{
    build_plan_from_strategy, condition_extra_lookback, RuntimeGraphPlan, RuntimeSeriesRef,
};
use crate::graph_runtime::state::{seed_graph_state_defaults, sync_builtin_state_from_price};
use crate::strategy::Action;
use crate::strategy_runtime_stock::WatchBotStockRuntime;
use serde_json::json;


fn doc(body: &str) -> String {
    format!("metadata:\n  name: s1c1\nstrategy:\n  id: s1c1\n{body}")
}

fn plan_of(body: &str) -> RuntimeGraphPlan {
    let strategy = crate::parser::parse_yaml_str(&doc(body)).expect("parses");
    build_plan_from_strategy(&strategy, &BTreeMap::new())
        .expect("plan builds")
        .expect("has plan")
}

fn parse_error(body: &str) -> String {
    match crate::parser::parse_yaml_str(&doc(body)) {
        Ok(strategy) => build_plan_from_strategy(&strategy, &BTreeMap::new())
            .err()
            .expect("must be rejected"),
        Err(error) => error.to_string(),
    }
}

fn bars(closes: &[f64]) -> Vec<Candle> {
    closes
        .iter()
        .enumerate()
        .map(|(i, &c)| Candle::new((i as i64 + 1) * crate::test_support::time::DAY, c, c, c, c, 1_000.0))
        .collect()
}

/// Stage `entry` buy decision per bar (flat position every bar).
fn entry_buys(body: &str, closes: &[f64]) -> Vec<bool> {
    let plan = plan_of(body);
    let candles = bars(closes);
    (0..candles.len())
        .map(|i| {
            let mut row = WatchBotStockRuntime {
                code: "T".into(),
                name: "T".into(),
                strategy_qty: Some(0),
                ..WatchBotStockRuntime::default()
            };
            seed_graph_state_defaults(&mut row, &plan.state_defaults);
            sync_builtin_state_from_price(&mut row, None);
            let signal =
                evaluate_graph_plan_with_context(&plan, &row, &candles[..=i], None, &BTreeMap::new())
                    .expect("evaluates");
            matches!(signal.action, Action::Buy)
        })
        .collect()
}

/// Per-bar truth of the first condition node of `stage` (not the whole group).
fn condition_truth(plan: &RuntimeGraphPlan, candles: &[Candle], state: &BTreeMap<String, Value>) -> Vec<bool> {
    let node = plan.nodes.get("legacy_entry_condition_1").expect("first entry condition");
    (0..candles.len())
        .map(|i| {
            let prefix = &candles[..=i];
            let cache = build_indicator_cache(plan, prefix, None);
            evaluate_condition_node(node, prefix, &cache, state, &plan.params, None, &BTreeMap::new())
                .expect("condition evaluates")
        })
        .collect()
}

fn one_condition(extra: &str, closes: &[f64]) -> Vec<bool> {
    let plan = plan_of(&format!(
        "  entry:\n    conditions:\n      - indicator: close\n{extra}"
    ));
    condition_truth(&plan, &bars(closes), &BTreeMap::new())
}

#[test]
fn nested_groups_and_or_not_evaluate() {
    // close>10 AND (close<5 OR close>12) AND NOT(close>20)
    let body = "  entry:\n    logic: AND\n    conditions:\n      - {indicator: close, operator: greater_than, value: 10}\n    groups:\n      - logic: OR\n        conditions:\n          - {indicator: close, operator: less_than, value: 5}\n          - {indicator: close, operator: greater_than, value: 12}\n      - negate: true\n        conditions:\n          - {indicator: close, operator: greater_than, value: 20}\n";
    assert_eq!(entry_buys(body, &[11.0, 13.0, 21.0, 4.0]), [false, true, false, false]);
}

#[test]
fn four_levels_accepted_five_rejected() {
    let leaf = "{indicator: close, operator: greater_than, value: 0}";
    // depth 4 = stage group + three nested levels
    let four = format!("  entry:\n    groups:\n      - groups:\n          - groups:\n              - conditions: [{leaf}]\n");
    assert_eq!(entry_buys(&four, &[1.0]), [true]);
    let five = format!("  entry:\n    groups:\n      - groups:\n          - groups:\n              - groups:\n                  - conditions: [{leaf}]\n");
    let error = parse_error(&five);
    assert!(error.contains("CONDITION_GROUP_DEPTH_EXCEEDED: strategy.entry.groups[0].groups[0].groups[0].groups[0]"), "{error}");
}

#[test]
fn empty_group_never_fires_even_when_negated() {
    for logic in ["AND", "OR"] {
        let body = format!("  entry:\n    logic: {logic}\n    conditions:\n      - {{indicator: close, operator: greater_than, value: {}}}\n    groups:\n      - negate: true\n        conditions: []\n", if logic == "AND" { "0" } else { "1000" });
        assert_eq!(entry_buys(&body, &[1.0, 2.0]), [false, false], "{logic}");
    }
}

#[test]
fn between_is_inclusive_and_works_with_indicator_bounds() {
    let truth = one_condition("        operator: between\n        compare_low: 11\n        compare_high: 12\n", &[10.0, 11.0, 12.0, 13.0]);
    assert_eq!(truth, [false, true, true, false]);
    let plan = plan_of("  indicators:\n    - {id: sma, alias: lo, params: {period: 2}}\n  entry:\n    conditions:\n      - {indicator: close, operator: between, compare_low: lo, compare_high: 100}\n");
    let candles = bars(&[10.0, 11.0, 12.0]);
    assert_eq!(condition_truth(&plan, &candles, &BTreeMap::new()), [false, true, true]);
    // negate wraps between
    let negated = one_condition("        operator: between\n        compare_low: 11\n        compare_high: 12\n        negate: true\n", &[10.0, 11.0, 12.0, 13.0]);
    assert_eq!(negated, [true, false, false, true]);
}

#[test]
fn between_and_trend_validation_errors() {
    let cond = |extra: &str| format!("  entry:\n    conditions:\n      - indicator: close\n{extra}");
    for (extra, code) in [
        ("        operator: between\n        compare_low: 1\n", "BETWEEN_BOUNDS_MISSING"),
        ("        operator: between\n        compare_low: 5\n        compare_high: 2\n", "BETWEEN_BOUNDS_INVALID"),
        ("        operator: between\n        compare_low: 1\n        compare_high: 2\n        value: 3\n", "RHS_AMBIGUOUS"),
        ("        operator: between\n        compare_low: 1\n        compare_high: 2\n        compare_scalar: 2\n", "BETWEEN_SCALAR_UNSUPPORTED"),
        ("        operator: greater_than\n        value: 1\n        compare_low: 1\n", "BETWEEN_BOUNDS_UNEXPECTED"),
        ("        operator: rising\n", "TREND_LOOKBACK_INVALID"),
        ("        operator: rising\n        lookback_bars: 1\n", "TREND_LOOKBACK_INVALID"),
        ("        operator: rising\n        lookback_bars: 3\n        value: 1\n", "RHS_UNEXPECTED"),
        ("        operator: greater_than\n        value: 1\n        lookback_bars: 3\n", "TREND_LOOKBACK_UNEXPECTED"),
        ("        operator: greater_than\n        value: 1\n        slope_bars: 1\n", "SLOPE_BARS_INVALID"),
        ("        operator: greater_than\n        value: 1\n        temporal: {kind: within_bars, bars: 0}\n", "TEMPORAL_INVALID"),
        ("        operator: greater_than\n        value: 1\n        temporal: {kind: sometimes, bars: 3}\n", "TEMPORAL_INVALID"),
        ("        operator: greater_than\n        value: 1\n        negate: yes_please\n", "EXECUTION_TYPE_MISMATCH"),
    ] {
        let error = parse_error(&cond(extra));
        assert!(error.contains(code), "{code}: {error}");
    }
}

#[test]
fn temporal_quantifiers_need_full_history_and_combine_with_between_and_negate() {
    let closes = [10.0, 11.0, 12.0, 13.0, 12.0, 11.0];
    let between = "        operator: between\n        compare_low: 11\n        compare_high: 12\n";
    // per-bar between: F T T F T T
    let consecutive = one_condition(&format!("{between}        temporal: {{kind: consecutive_bars, bars: 2}}\n"), &closes);
    assert_eq!(consecutive, [false, false, true, false, false, true]);
    let within = one_condition(&format!("{between}        temporal: {{kind: within_bars, bars: 2}}\n"), &closes);
    assert_eq!(within, [false, true, true, true, true, true]);
    // not enough history (bar 0 for 2 bars) is false for both kinds
    assert!(!within[0] && !consecutive[0]);
    // NOT wraps the temporal result
    let negated = one_condition(&format!("{between}        temporal: {{kind: within_bars, bars: 2}}\n        negate: true\n"), &closes);
    assert_eq!(&negated[1..], [false, false, false, false, false]);
}

#[test]
fn rising_falling_and_slope() {
    let closes = [1.0, 2.0, 3.0, 2.0, 1.0, 2.0, 3.0, 4.0];
    assert_eq!(
        one_condition("        operator: rising\n        lookback_bars: 3\n", &closes),
        [false, false, true, false, false, false, true, true]
    );
    assert_eq!(
        one_condition("        operator: falling\n        lookback_bars: 3\n", &closes),
        [false, false, false, false, true, false, false, false]
    );
    // slope over 3 bars: (x[i]-x[i-2])/2 = NaN NaN 1.5 1.5 0 -1  -> > 0.5
    let slope = [10.0, 11.0, 13.0, 14.0, 13.0, 12.0];
    assert_eq!(
        one_condition("        operator: greater_than\n        value: 0.5\n        slope_bars: 3\n", &slope),
        [false, false, true, true, false, false]
    );
    assert_eq!(
        one_condition("        operator: between\n        compare_low: 1\n        compare_high: 2\n        slope_bars: 3\n", &slope),
        [false, false, true, true, false, false]
    );
}

#[test]
fn between_indicator_bounds_evaluate_in_historical_replay_and_trade() {
    let body = "  indicators:\n    - {id: sma, alias: low_band, params: {period: 2}}\n    - {id: sma, alias: high_band, params: {period: 3}}\n  entry:\n    conditions:\n      - {indicator: close, operator: between, compare_low: low_band, compare_high: high_band}\n";
    let plan = plan_of(body);
    let candles = bars(&[10.0, 10.0, 10.0, 10.0]);
    let mut row = WatchBotStockRuntime {
        code: "T".into(),
        name: "T".into(),
        strategy_qty: Some(0),
        ..WatchBotStockRuntime::default()
    };
    seed_graph_state_defaults(&mut row, &plan.state_defaults);
    sync_builtin_state_from_price(&mut row, None);
    row.graph_state.insert("__historical_replay".into(), json!(true));
    let signal = evaluate_graph_plan_with_context(&plan, &row, &candles, None, &BTreeMap::new())
        .expect("historical replay evaluates");
    assert!(
        matches!(signal.action, Action::Buy),
        "between indicator bounds must evaluate: {:?}",
        signal.action
    );
    // The portfolio backtest always sets __historical_replay=true and must trade.
    let backtest_candles: Vec<Candle> = (0..4)
        .map(|i| Candle::new(1_704_153_600 + i * crate::test_support::time::DAY, 10.0, 10.0, 10.0, 10.0, 1_000.0))
        .collect();
    let req = crate::backtester::RunRequest {
        market: "us".into(),
        interval: "1d".into(),
        symbols: vec!["AAA".into()],
        start_date: "2024-01-02".into(),
        end_date: "2024-01-31".into(),
        initial_capital: 10_000.0,
        ..Default::default()
    };
    let result = crate::backtester::run(
        &req,
        &std::collections::HashMap::from([("AAA".to_string(), backtest_candles)]),
        None,
        None,
        Some(&plan),
        None,
    )
    .expect("backtest runs");
    assert!(
        result.trades.iter().any(|trade| trade.direction == "Buy"),
        "{:?}",
        result.trades
    );
}

#[test]
fn weekday_uses_the_trading_date() {
    let plan = plan_of("  entry:\n    conditions:\n      - {indicator: weekday, operator: equal, value: 1}\n");
    let day_bar = |ts: i64| vec![Candle::new(ts, 1.0, 1.0, 1.0, 1.0, 1.0)];
    let at = |ts: i64, state: BTreeMap<String, Value>| condition_truth(&plan, &day_bar(ts), &state)[0];
    // date bar: UTC date (2026-12-14 is a Monday)
    let date_state = BTreeMap::from([("__historical_date_bars".to_string(), json!(true))]);
    assert!(at(1_797_206_400, date_state.clone()));
    // KST intraday: 23:30 UTC Monday is Tuesday 08:30 KST
    assert!(!at(1_797_291_000, BTreeMap::new()));
    let tuesday = plan_of("  entry:\n    conditions:\n      - {indicator: weekday, operator: equal, value: 2}\n");
    assert!(condition_truth(&tuesday, &day_bar(1_797_291_000), &BTreeMap::new())[0]);
    // US daytime: Thu 19:59 ET stays Thursday(4); 20:00 ET rolls to Friday(5)
    let us = |session: &str| BTreeMap::from([
        ("__n2_session_timezone".to_string(), json!("America/New_York")),
        ("__n2_market_session".to_string(), json!(session)),
    ]);
    let weekday_is = |n: i64, ts: i64, state: BTreeMap<String, Value>| {
        let plan = plan_of(&format!("  entry:\n    conditions:\n      - {{indicator: weekday, operator: equal, value: {n}}}\n"));
        condition_truth(&plan, &day_bar(ts), &state)[0]
    };
    assert!(weekday_is(4, 1_797_555_540, us("daytime")));
    assert!(weekday_is(5, 1_797_555_600, us("daytime")));
    assert!(weekday_is(4, 1_797_555_600, us("regular")));
}

#[test]
fn lookback_reaches_into_preparation_and_observation() {
    let plan = plan_of("  entry:\n    conditions:\n      - {indicator: close, operator: rising, lookback_bars: 3, temporal: {kind: within_bars, bars: 5}, slope_bars: 2}\n");
    let node = plan.nodes.get("legacy_entry_condition_1").unwrap();
    // (5-1) + (3-1) + (2-1)
    assert_eq!(condition_extra_lookback(&node.data), 7);
    let requirements = crate::c1_preparation::preparation::strategy_requirements("1d", [], Some(&plan)).unwrap();
    assert!(requirements.series("self", "1d") >= 7, "{}", requirements.series("self", "1d"));
    let candles = bars(&[1.0; 20]);
    let base = RuntimeSeriesRef::new("self", "1d");
    let slots = entry_observed_input_slots_for_series(&plan, "1d", &candles, &base, &candles).unwrap();
    // cursor bar plus seven older bars
    assert_eq!(slots.len(), 8);
}

#[test]
fn params_bind_in_nested_conditions() {
    let body = "  params:\n    lb: {type: int, default: 3}\n    sb: {type: int, default: 2}\n    tb: {type: int, default: 4}\n    lo: {type: float, default: 1.5}\n    hi: {type: float, default: 2.5}\n  entry:\n    groups:\n      - groups:\n          - conditions:\n              - {indicator: close, operator: between, compare_low: $lo, compare_high: $hi, slope_bars: $sb, temporal: {kind: within_bars, bars: $tb}}\n              - {indicator: close, operator: rising, lookback_bars: $lb}\n";
    let strategy = crate::parser::parse_yaml_str(&doc(body)).unwrap();
    let plan = build_plan_from_strategy(&strategy, &BTreeMap::new()).unwrap().unwrap();
    let between = plan.nodes.get("legacy_entry_g1_g1_condition_1").unwrap();
    assert_eq!(between.data["low_value"], json!(1.5));
    assert_eq!(between.data["high_value"], json!(2.5));
    assert_eq!(between.data["slope_bars"], json!(2));
    assert_eq!(between.data["temporal_bars"], json!(4));
    assert_eq!(plan.nodes.get("legacy_entry_g1_g1_condition_2").unwrap().data["lookback_bars"], json!(3));
    // a bound value outside the range is a type mismatch, never silently clamped
    let overrides = BTreeMap::from([("lb".to_string(), json!(1))]);
    let error = build_plan_from_strategy(&strategy, &overrides).unwrap_err();
    assert!(error.contains("PARAM_TYPE_MISMATCH"), "{error}");
}

#[test]
fn nested_trading_actions_are_refused_and_dsl_path_fails_closed() {
    let trading = "  trading:\n    conditions:\n      - {indicator: close, operator: greater_than, value: 1, action: scale_in}\n    groups:\n      - conditions:\n          - {indicator: close, operator: greater_than, value: 1, action: scale_out}\n";
    assert!(parse_error(trading).contains("TRADING_NESTED_ACTION_UNSUPPORTED"));
    let strategy = crate::parser::parse_yaml_str(&doc("  entry:\n    groups:\n      - conditions:\n          - {indicator: close, operator: greater_than, value: 1}\n")).unwrap();
    let error = crate::strategy::conditions_from_strategy(&strategy).unwrap_err();
    assert!(error.contains("EXTENDED_CONDITION_UNSUPPORTED"), "{error}");
}

#[test]
fn candlestick_conditions_keep_negate_temporal_and_nesting() {
    let body = "  candlesticks:\n    - {id: doji, alias: p}\n  entry:\n    groups:\n      - conditions:\n          - {candlestick: p, signal: detected, temporal: {kind: within_bars, bars: 3}}\n";
    let mut closes = vec![1.7; 10];
    closes.extend([1.3, 1.4, 1.4, 1.7]);
    let plan_candles: Vec<Candle> = (0..14)
        .map(|i| {
            if i == 10 {
                Candle::new(i as i64 * crate::test_support::time::DAY + crate::test_support::time::DAY, 1.2, 1.5, 1.0, 1.3, 1.0)
            } else if i < 10 {
                Candle::new(i as i64 * crate::test_support::time::DAY + crate::test_support::time::DAY, 1.2, 1.8, 0.8, 1.7, 1.0)
            } else {
                Candle::new(i as i64 * crate::test_support::time::DAY + crate::test_support::time::DAY, 1.2, 1.8, 0.8, 1.7, 1.0)
            }
        })
        .collect();
    let plan = plan_of(body);
    let node = plan.nodes.get("legacy_entry_g1_condition_1").unwrap();
    assert_eq!(node.data["temporal_kind"], json!("within_bars"));
    let truth: Vec<bool> = (0..plan_candles.len())
        .map(|i| {
            let prefix = &plan_candles[..=i];
            let cache = build_indicator_cache(&plan, prefix, None);
            evaluate_condition_node(node, prefix, &cache, &BTreeMap::new(), &plan.params, None, &BTreeMap::new()).unwrap()
        })
        .collect();
    // doji only on bar 10 -> true for bars 10..=12 (3-bar window), false before/after
    assert_eq!(truth, [false, false, false, false, false, false, false, false, false, false, true, true, true, false]);
    let negated = plan_of(&body.replace("signal: detected,", "signal: detected, negate: true,"));
    assert_eq!(negated.nodes.get("legacy_entry_g1_condition_1").unwrap().data["negate"], json!(true));
}

const SMA3: &str = "  indicators:\n    - {id: sma, alias: s, params: {period: 3}}\n";

#[test]
fn not_never_turns_unknown_into_a_buy() {
    // NOT(sma3 > 70): NaN while warming up -> no buy; 50 -> buy; 80 -> no buy.
    let body = format!("{SMA3}  entry:\n    conditions:\n      - {{indicator: s, operator: greater_than, value: 70, negate: true}}\n");
    assert_eq!(entry_buys(&body, &[50.0, 50.0, 50.0, 50.0, 90.0, 90.0, 90.0]), [false, false, true, true, true, false, false]);
    // NOT(within_bars(close > 100, 3)): not enough history -> no buy; then all <= 100 -> buy.
    let body = "  entry:\n    conditions:\n      - {indicator: close, operator: greater_than, value: 100, temporal: {kind: within_bars, bars: 3}, negate: true}\n";
    assert_eq!(entry_buys(body, &[50.0; 4]), [false, false, true, true]);
    // NOT(OR(unknown, false)) is unknown; once known it is NOT(false) = true.
    let body = format!("{SMA3}  entry:\n    groups:\n      - negate: true\n        logic: OR\n        conditions:\n          - {{indicator: s, operator: greater_than, value: 70}}\n          - {{indicator: close, operator: greater_than, value: 1000}}\n");
    assert_eq!(entry_buys(&body, &[50.0; 4]), [false, false, true, true]);
    // NOT(AND(unknown, true)) is unknown; NOT(AND(false, true)) = true.
    let body = format!("{SMA3}  entry:\n    groups:\n      - negate: true\n        logic: AND\n        conditions:\n          - {{indicator: s, operator: greater_than, value: 70}}\n          - {{indicator: close, operator: greater_than, value: 0}}\n");
    assert_eq!(entry_buys(&body, &[50.0; 4]), [false, false, true, true]);
    // NOT(empty group) never fires (see also `empty_group_never_fires_even_when_negated`).
    let body = "  entry:\n    logic: OR\n    conditions:\n      - {indicator: close, operator: greater_than, value: 1000}\n    groups:\n      - negate: true\n";
    assert_eq!(entry_buys(body, &[1.0, 2.0]), [false, false]);
}
