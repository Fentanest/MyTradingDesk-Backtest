use super::{interpreter::evaluate_graph_plan_with_context, model::build_plan_from_strategy, state::*};
use crate::{candle::Candle, parser, strategy_runtime_types::WatchBotStockRuntime};
use serde_json::{json, Value};
use std::collections::BTreeMap;

fn fixture() -> Value {
    serde_json::from_str(include_str!("../../../../../contracts/strategy/fixtures/F10-state-graph.json")).unwrap()
}

#[test]
fn u7_legacy_candlestick_decoration_preserves_wts_plan_and_trace() {
    // Sol r1 B1's exact saved builder, including its non-consumed decorations.
    let spec: Value = serde_json::from_str(include_str!("../../../../../contracts/strategy/fixtures/U7-legacy-candlestick-decoration.json")).unwrap();
    let builder = &spec["builder_state"];
    let live = super::model::build_plan_from_builder_state(builder, &BTreeMap::new()).unwrap().unwrap();
    let doc = parser::parse_yaml_str(&serde_yaml::to_string(&spec["document"]).unwrap()).unwrap();
    let yaml = build_plan_from_strategy(&doc, &BTreeMap::new()).unwrap().unwrap();
    for plan in [live, yaml] {
        assert_eq!(plan.nodes["check"].data, serde_json::from_value::<serde_json::Map<String, Value>>(json!({"mode":"expression","expression":"state.anchor == 0 && close > 100"})).unwrap());
        let mut row = WatchBotStockRuntime::default();
        seed_graph_state_defaults(&mut row, &plan.state_defaults);
        let mut bars = Vec::new();
        let mut trace = Vec::new();
        for bar in spec["bars"].as_array().unwrap() {
            let close = bar["close"].as_f64().unwrap();
            bars.push(Candle::new(bar["ts"].as_i64().unwrap(), close, close, close, close, 1.0));
            let signal = evaluate_graph_plan_with_context(&plan, &row, &bars, None, &BTreeMap::new()).unwrap();
            apply_graph_state_updates(&mut row, &signal.immediate_state_updates);
            trace.push(json!({"action":format!("{:?}",signal.action),"anchor":row.graph_state["anchor"]}));
            row = serde_json::from_value(serde_json::to_value(&row).unwrap()).unwrap();
            seed_graph_state_defaults(&mut row, &plan.state_defaults);
        }
        assert_eq!(json!(trace), spec["expected"]);
    }
    let mut invalid = builder.clone();
    invalid["algorithm"]["graph"]["nodes"][3]["data"]["typo"] = json!(true);
    assert_eq!(super::model::build_plan_from_builder_state(&invalid, &BTreeMap::new()).unwrap_err(), "UNKNOWN_EXECUTION_KEY: builder_state.algorithm.graph.nodes[3].data.typo");
}

#[test]
fn u7_f10_wts_and_replay_state_trace() {
    let spec = fixture();
    let doc = parser::parse_yaml_str(&serde_yaml::to_string(&spec["document"]).unwrap()).unwrap();
    let plan = build_plan_from_strategy(&doc, &BTreeMap::new()).unwrap().unwrap();
    let mut traces = Vec::new();
    for historical in [false, true] {
        let mut row = WatchBotStockRuntime::default();
        seed_graph_state_defaults(&mut row, &plan.state_defaults);
        if historical { row.graph_state.insert("__historical_replay".into(), json!(true)); }
        let mut candles = Vec::new();
        let mut trace = Vec::new();
        for bar in spec["bars"].as_array().unwrap() {
            let close = bar["close"].as_f64().unwrap();
            candles.push(Candle::new(bar["ts"].as_i64().unwrap(), close, close, close, close, 1.0));
            let signal = evaluate_graph_plan_with_context(&plan, &row, &candles, None, &BTreeMap::new()).unwrap();
            apply_graph_state_updates(&mut row, &signal.immediate_state_updates);
            assert_eq!(row.graph_state["filled"], json!(!trace.is_empty()));
            // The caller applies this patch only after successful fill.
            apply_graph_state_updates(&mut row, &signal.post_fill_state_updates);
            trace.push(json!({"action": format!("{:?}", signal.action), "anchor": row.graph_state["anchor"], "filled": row.graph_state["filled"]}));
            // WTS persisted row round-trip: restart must not replace the stamp.
            row = serde_json::from_value(serde_json::to_value(&row).unwrap()).unwrap();
            seed_graph_state_defaults(&mut row, &plan.state_defaults);
        }
        assert_eq!(json!(trace), spec["expected"]);
        traces.push(trace);
    }
    assert_eq!(traces[0], traces[1]);
    println!("F10_TRACE={}", json!(traces));
}

#[test]
fn u7_unknown_and_wrong_kind_keys_have_paths() {
    for key in ["typo", "write_expression"] {
        let mut document = fixture()["document"].clone();
        document["strategy"]["graph"]["nodes"][0]["data"][key] = json!("close");
        let error = parser::parse_yaml_str(&serde_yaml::to_string(&document).unwrap()).unwrap_err();
        assert!(error.to_string().contains(&format!("UNKNOWN_EXECUTION_KEY: strategy.graph.nodes[0].data.{key}")), "{error}");
    }
}

#[test]
fn u7_unresolved_scope_rejected_for_all_consumers() {
    let mut document = fixture()["document"].clone();
    document["strategy"]["state"]["scope"] = json!("strategy");
    let error = parser::parse_yaml_str(&serde_yaml::to_string(&document).unwrap()).unwrap_err();
    assert_eq!(error.to_string(), "STATE_SEMANTICS_UNRESOLVED: strategy.state.scope");
}

#[test]
fn u7_preset_422_prepare_inventory() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let semantics = std::fs::read_to_string(root.join("contracts/strategy/semantics.md")).unwrap();
    let paths = semantics.lines().filter_map(|line| {
        line.strip_prefix("| `C:").or_else(|| line.strip_prefix("| `C/W:"))
            .and_then(|line| line.split(":1`").next())
    }).collect::<std::collections::BTreeSet<_>>();
    assert_eq!(paths.len(), 422);
    let mut failures = Vec::new();
    for path in &paths {
        let source = std::fs::read_to_string(root.join(path)).unwrap();
        let result = parser::parse_yaml_str(&source).map_err(|error| error.to_string()).and_then(|doc| {
            let interval = doc.watch_bot.as_ref().and_then(|w| w.signal_timeframe.as_deref()).unwrap_or("1d");
            crate::backtest_api::prepare_strategy(&doc, &BTreeMap::new(), interval, "kr").map(|_| ())
        });
        if let Err(error) = result { failures.push(json!({"path": path, "error": error})); }
    }
    println!("U7_PRESETS={}", json!({"total": paths.len(), "accepted": paths.len()-failures.len(), "failures": failures}));
    assert!(failures.is_empty(), "{failures:?}");
    if let Ok(path) = std::env::var("U7_BUILDER_INPUT") {
        let doc = parser::parse_yaml_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        let live = build_plan_from_strategy(&doc, &BTreeMap::new()).unwrap().unwrap();
        assert!(!live.nodes.is_empty());
        crate::backtest_api::prepare_strategy(&doc, &BTreeMap::new(), "1d", "kr").unwrap();
        println!("U7_BUILDER_PREPARE=accepted (WTS and replay)");
    }
}
