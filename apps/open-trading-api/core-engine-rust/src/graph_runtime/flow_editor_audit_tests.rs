use std::collections::{BTreeMap, HashMap};

use serde_json::Value;

use super::expression::{eval_to_bool, eval_to_value, validate_expression, ExpressionContext};
use super::interpreter::evaluate_graph_plan_with_context;
use super::model::build_plan_from_strategy;
use super::state::{apply_graph_state_updates, seed_graph_state_defaults, sync_builtin_state_from_fill};
use crate::candle::Candle;
use crate::parser::parse_yaml_str;
use crate::strategy::Action;
use crate::strategy_runtime_stock::WatchBotStockRuntime;
use crate::strategy_runtime_types::Side;

#[test]
fn position_fields_resolve_while_holding_and_null_while_flat() {
    let bars = vec![
        Candle::new(100, 100.0, 102.0, 99.0, 100.0, 100.0),
        Candle::new(200, 100.0, 106.0, 100.0, 105.0, 100.0),
        Candle::new(300, 105.0, 112.0, 104.0, 110.0, 100.0),
    ];
    let params = BTreeMap::new();
    let indicators = HashMap::new();
    let fundamentals = BTreeMap::new();

    // Flat state: all position.* fields resolve to null, and comparisons return false
    let flat_state = BTreeMap::from([("position_state".to_string(), Value::String("flat".into()))]);
    let flat_ctx = ExpressionContext {
        candles: &bars,
        state: &flat_state,
        params: &params,
        indicator_series: &indicators,
        fundamentals: &fundamentals,
        cursor: 2,
    };
    for field in [
        "position.pnl_pct",
        "position.bars_held",
        "position.entry_price",
        "position.first_entry_price",
        "position.quantity",
        "position.highest_price",
        "position.lowest_price",
    ] {
        assert_eq!(eval_to_value(field, &flat_ctx).unwrap(), Value::Null, "flat field: {field}");
    }
    for expr in [
        "position.pnl_pct >= -999",
        "position.bars_held >= 0",
        "position.entry_price > 0",
        "position.quantity > 0",
        "position.highest_price > 0",
        "position.lowest_price > 0",
    ] {
        assert!(!eval_to_bool(expr, &flat_ctx).unwrap(), "flat expr: {expr}");
    }

    // Holding state entered at ts=100, avg=100, qty=10, current close=110 (pnl=+10%, bars_held=2)
    let hold_state = BTreeMap::from([
        ("position_state".to_string(), Value::String("in_position".into())),
        ("entry_price".to_string(), Value::from(100.0)),
        ("first_entry_price".to_string(), Value::from(98.0)),
        ("position_qty".to_string(), Value::from(10.0)),
        ("highest_since_entry".to_string(), Value::from(112.0)),
        ("lowest_since_entry".to_string(), Value::from(99.0)),
        ("entry_time".to_string(), Value::from(100)),
    ]);
    let hold_ctx = ExpressionContext {
        candles: &bars,
        state: &hold_state,
        params: &params,
        indicator_series: &indicators,
        fundamentals: &fundamentals,
        cursor: 2,
    };
    assert!(eval_to_bool("position.pnl_pct >= 9.99 && position.pnl_pct <= 10.01", &hold_ctx).unwrap());
    assert!(eval_to_bool("position.bars_held == 2", &hold_ctx).unwrap());
    assert!(eval_to_bool("position.entry_price == 100", &hold_ctx).unwrap());
    assert!(eval_to_bool("position.first_entry_price == 98", &hold_ctx).unwrap());
    assert!(eval_to_bool("position.quantity == 10", &hold_ctx).unwrap());
    assert!(eval_to_bool("position.highest_price == 112", &hold_ctx).unwrap());
    assert!(eval_to_bool("position.lowest_price == 99", &hold_ctx).unwrap());
    assert!(!eval_to_bool("position.pnl_pct < 5", &hold_ctx).unwrap());

    // Unknown position.* field is rejected by validate_expression
    assert!(validate_expression("position.pnl_pct >= 5").is_ok());
    assert!(validate_expression("position.bogus > 0").unwrap_err().contains("UNKNOWN_POSITION_FIELD"));
    assert!(validate_expression("position.unknown_field[0] > 0").unwrap_err().contains("UNKNOWN_POSITION_FIELD"));
}

#[test]
fn dangling_graph_edge_is_rejected() {
    let yaml = r#"
version: "1.2"
metadata: { name: dangling_test }
strategy:
  id: dangling_test
  builder_mode: algorithm_graph
  graph:
    entry_trigger: bar_close
    entrypoints: [{ id: trigger_bar_close, trigger: bar_close }]
    nodes:
      - { id: trigger_bar_close, kind: trigger, data: { trigger: bar_close } }
      - { id: action_buy, kind: action, data: { action: buy } }
    edges:
      - { id: e1, source: entry_group, target: action_buy, branch: "true" }
"#;
    let doc = parse_yaml_str(yaml).expect("yaml parses");
    let err = build_plan_from_strategy(&doc, &BTreeMap::new()).unwrap_err();
    assert!(err.contains("GRAPH_EDGE_ENDPOINT_MISSING"), "unexpected error: {err}");
}

#[test]
fn algorithm_graph_matches_stage_builder_stop_loss_and_wires_post_buy_state() {
    let stage_yaml = r#"
version: "1.2"
metadata: { name: sl_stage }
strategy:
  id: sl_stage
  builder_mode: stage_builder
  entry:
    logic: AND
    conditions:
      - { indicator: close, operator: greater_than, value: 100.5 }
  exit:
    logic: OR
    conditions: []
risk:
  stop_loss: { enabled: true, percent: 5, basis: entry_pct }
"#;
    let graph_yaml = r#"
version: "1.2"
metadata: { name: sl_graph }
strategy:
  id: sl_graph
  builder_mode: algorithm_graph
  state:
    scope: per_symbol
    variables:
      - { id: state_flag, name: flag, value_type: number, initial_value: 0, scope: per_symbol }
  graph:
    entry_trigger: bar_close
    entrypoints: [{ id: trigger_bar_close, trigger: bar_close }]
    nodes:
      - { id: trigger_bar_close, kind: trigger, data: { mode: trigger, trigger: bar_close } }
      - { id: entry_position_gate, kind: condition, data: { mode: expression, expression: 'state.position_state == "flat"' } }
      - { id: condition_entry_group, kind: condition, data: { mode: logic_group, logic: AND, condition_count: 1 } }
      - { id: entry_condition_1, kind: condition, data: { mode: condition, left_type: price, left_price_field: close, operator: greater_than, right_type: value, right_value: 100.5 } }
      - { id: action_buy, kind: action, data: { mode: action, action: buy } }
      - { id: state_write_entry_flag, kind: state, data: { state_action: write, variable: flag, write_mode: overwrite, write_expression: "1" } }
      - { id: state_position, kind: state, data: { state: in_position, variable: position_state } }
      - { id: trading_window, kind: flow, data: { flow: trading_window } }
      - { id: risk_stop_loss, kind: risk, data: { rule: stop_loss } }
      - { id: action_sell, kind: action, data: { mode: action, action: sell } }
    edges:
      - { id: e1, source: trigger_bar_close, target: entry_position_gate, branch: default }
      - { id: e2, source: entry_position_gate, target: entry_condition_1, branch: "true" }
      - { id: e3, source: entry_condition_1, target: condition_entry_group, branch: default }
      - { id: e4, source: condition_entry_group, target: action_buy, branch: "true" }
      - { id: e5, source: action_buy, target: state_write_entry_flag, branch: default }
      - { id: e6, source: action_buy, target: state_position, branch: default }
      - { id: e7, source: trigger_bar_close, target: trading_window, branch: default }
      - { id: e8, source: trading_window, target: risk_stop_loss, branch: "true" }
      - { id: e9, source: risk_stop_loss, target: action_sell, branch: "true" }
risk:
  stop_loss: { enabled: true, percent: 5, basis: entry_pct }
"#;
    let closes = [100.0, 100.0, 100.0, 101.0, 102.0, 90.0, 89.0];
    let run = |yaml: &str| {
        let doc = parse_yaml_str(yaml).expect("parse");
        let plan = build_plan_from_strategy(&doc, &BTreeMap::new()).expect("build").expect("plan");
        let mut row = WatchBotStockRuntime::default();
        row.graph_state.insert("position_state".to_string(), Value::String("flat".into()));
        seed_graph_state_defaults(&mut row, &plan.state_defaults);
        let mut bars = Vec::new();
        let mut actions = Vec::new();
        let mut flag_after_buy = None;
        for (i, c) in closes.iter().enumerate() {
            bars.push(Candle::new(1_700_000_000 + i as i64 * 86_400, *c, *c, *c, *c, 100.0));
            let sig = evaluate_graph_plan_with_context(&plan, &row, &bars, None, &BTreeMap::new()).expect("eval");
            apply_graph_state_updates(&mut row, &sig.immediate_state_updates);
            if matches!(sig.action, Action::Buy) && row.strategy_qty.unwrap_or(0) == 0 {
                row.strategy_qty = Some(10);
                row.strategy_avg_entry_price = Some(*c);
                row.strategy_peak_price = Some(*c);
                sync_builtin_state_from_fill(&mut row, Side::Buy, 0, *c);
                apply_graph_state_updates(&mut row, &sig.post_fill_state_updates);
                flag_after_buy = row.graph_state.get("flag").cloned();
                actions.push((i, "BUY"));
            } else if matches!(sig.action, Action::Sell) && row.strategy_qty.unwrap_or(0) > 0 {
                row.strategy_qty = Some(0);
                sync_builtin_state_from_fill(&mut row, Side::Sell, 10, *c);
                apply_graph_state_updates(&mut row, &sig.post_fill_state_updates);
                actions.push((i, "SELL"));
            }
        }
        (actions, flag_after_buy)
    };

    let (stage_actions, _) = run(stage_yaml);
    let (graph_actions, flag_after_buy) = run(graph_yaml);
    assert_eq!(stage_actions, vec![(3, "BUY"), (5, "SELL")]);
    assert_eq!(graph_actions, stage_actions);
    assert_eq!(flag_after_buy, Some(Value::from(1.0)));
}

#[test]
fn sequential_else_if_halts_on_wait_and_runs_second_branch_when_first_false() {
    let make_yaml = |first_expr: &str| {
        format!(
            r#"
version: "1.2"
metadata: {{ name: else_chain }}
strategy:
  id: else_chain
  builder_mode: algorithm_graph
  graph:
    entry_trigger: bar_close
    entrypoints: [{{ id: trigger_bar_close, trigger: bar_close }}]
    nodes:
      - {{ id: trigger_bar_close, kind: trigger, data: {{ mode: trigger, trigger: bar_close }} }}
      - {{ id: entry_position_gate, kind: condition, data: {{ mode: expression, expression: 'state.position_state == "flat"' }} }}
      - {{ id: condition_entry_group, kind: condition, data: {{ mode: logic_group, logic: AND, condition_count: 1 }} }}
      - {{ id: entry_condition_1, kind: condition, data: {{ mode: condition, left_type: price, left_price_field: close, operator: greater_than, right_type: value, right_value: 9999 }} }}
      - {{ id: action_buy, kind: action, data: {{ mode: action, action: buy }} }}
      - {{ id: else_cond_entry_1, kind: condition, data: {{ mode: expression, expression: "{first_expr}" }} }}
      - {{ id: else_cond_entry_2, kind: condition, data: {{ mode: expression, expression: "close > 50" }} }}
      - {{ id: else_act_entry_2, kind: action, data: {{ action: buy }} }}
    edges:
      - {{ id: e1, source: trigger_bar_close, target: entry_position_gate, branch: default }}
      - {{ id: e2, source: entry_position_gate, target: entry_condition_1, branch: "true" }}
      - {{ id: e3, source: entry_condition_1, target: condition_entry_group, branch: default }}
      - {{ id: e4, source: condition_entry_group, target: action_buy, branch: "true" }}
      - {{ id: e5, source: condition_entry_group, target: else_cond_entry_1, branch: "false" }}
      - {{ id: e6, source: else_cond_entry_1, target: else_cond_entry_2, branch: "false" }}
      - {{ id: e7, source: else_cond_entry_2, target: else_act_entry_2, branch: "true" }}
"#
        )
    };
    let bars = vec![Candle::new(1_700_000_000, 100.0, 100.0, 100.0, 100.0, 100.0)];
    let mut row = WatchBotStockRuntime::default();
    row.graph_state.insert("position_state".to_string(), Value::String("flat".into()));

    let wait_doc = parse_yaml_str(&make_yaml("close > 10")).unwrap();
    let wait_plan = build_plan_from_strategy(&wait_doc, &BTreeMap::new()).unwrap().unwrap();
    let wait_sig = evaluate_graph_plan_with_context(&wait_plan, &row, &bars, None, &BTreeMap::new()).unwrap();
    assert!(matches!(wait_sig.action, Action::Hold));

    let fallthrough_doc = parse_yaml_str(&make_yaml("close > 500")).unwrap();
    let fallthrough_plan = build_plan_from_strategy(&fallthrough_doc, &BTreeMap::new()).unwrap().unwrap();
    let fallthrough_sig = evaluate_graph_plan_with_context(&fallthrough_plan, &row, &bars, None, &BTreeMap::new()).unwrap();
    assert!(matches!(fallthrough_sig.action, Action::Buy));
}

#[test]
fn all_six_triggers_build_valid_plans_when_matching_trigger_node() {
    for trigger in [
        "bar_close",
        "session_open",
        "session_close",
        "quote_tick",
        "order_fill",
        "position_closed",
    ] {
        let yaml = format!(
            r#"
version: "1.2"
metadata: {{ name: trig_{trigger} }}
strategy:
  id: trig_{trigger}
  builder_mode: algorithm_graph
  graph:
    entry_trigger: {trigger}
    entrypoints: [{{ id: trigger_{trigger}, trigger: {trigger} }}]
    nodes:
      - {{ id: trigger_{trigger}, kind: trigger, data: {{ mode: trigger, trigger: {trigger} }} }}
      - {{ id: entry_position_gate, kind: condition, data: {{ mode: expression, expression: 'state.position_state == "flat"' }} }}
      - {{ id: action_buy, kind: action, data: {{ mode: action, action: buy }} }}
    edges:
      - {{ id: e1, source: trigger_{trigger}, target: entry_position_gate, branch: default }}
      - {{ id: e2, source: entry_position_gate, target: action_buy, branch: "true" }}
"#
        );
        let doc = parse_yaml_str(&yaml).unwrap_or_else(|e| panic!("parse {trigger}: {e}"));
        let plan = build_plan_from_strategy(&doc, &BTreeMap::new())
            .unwrap_or_else(|e| panic!("build {trigger}: {e}"))
            .expect("plan");
        assert_eq!(plan.entrypoints[0].id, format!("trigger_{trigger}"));
        assert_eq!(plan.entrypoints[0].trigger, trigger);
    }
}
