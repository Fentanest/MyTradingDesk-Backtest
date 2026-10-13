use super::{model::*, interpreter::evaluate_graph_plan_with_context, state::*};
use crate::{candle::Candle, parser, strategy_runtime_types::WatchBotStockRuntime};
use serde_json::{json, Value};
use std::collections::BTreeMap;

fn snapshot(plan: &RuntimeGraphPlan, compiled_stage: bool) -> Value {
    let mut plan = plan.clone();
    // The stage compiler (old and current) synthesizes data.stage internally.
    // Compare execution data; full saved graphs must already be normalized.
    if compiled_stage {
        for node in plan.nodes.values_mut() { node.data.remove("stage"); }
    }
    let nodes: BTreeMap<_, _> = plan.nodes.iter().map(|(id, n)| (id, json!({"kind":n.kind,"title":n.title,"data":n.data}))).collect();
    let edges = |map: &std::collections::HashMap<String, Vec<RuntimeGraphEdge>>| -> BTreeMap<String, Value> {
        map.iter().map(|(id, edges)| (id.clone(), json!(edges.iter().map(|e| json!([e.source,e.target,e.branch])).collect::<Vec<_>>()))).collect()
    };
    let mut incoming = edges(&plan.incoming);
    // Incoming edges are built through a HashMap and evaluated as any/all;
    // only outgoing edge order governs state write order and remains exact.
    for value in incoming.values_mut() {
        value.as_array_mut().unwrap().sort_by_key(Value::to_string);
    }
    json!({"nodes":nodes,"incoming":incoming,"outgoing":edges(&plan.outgoing),"params":plan.params,
        "state_defaults":plan.state_defaults,"risk":json!({"stop_loss_pct":plan.risk.stop_loss_pct,"take_profit_pct":plan.risk.take_profit_pct,"trailing_stop_pct":plan.risk.trailing_stop_pct,"break_even_pct":plan.risk.break_even_pct,"stop_loss_basis":format!("{:?}",plan.risk.stop_loss_basis)}),"position_sizing":format!("{:?}",plan.position_sizing),
        "entrypoints":plan.entrypoints.iter().map(|e| json!([e.id,e.trigger])).collect::<Vec<_>>()})
}

fn trace(plan: &RuntimeGraphPlan) -> Value {
    let mut row = WatchBotStockRuntime::default();
    seed_graph_state_defaults(&mut row, &plan.state_defaults);
    let mut bars = Vec::new();
    let mut result = Vec::new();
    for i in 0..80 {
        let close = 100.0 + (i % 20) as f64 * if (i / 20) % 2 == 0 { 1.0 } else { -1.0 };
        bars.push(Candle::new(1700000000 + i * 86400, close, close + 1.0, close - 1.0, close, 1000.0));
        let signal = evaluate_graph_plan_with_context(plan, &row, &bars, None, &BTreeMap::new()).unwrap();
        apply_graph_state_updates(&mut row, &signal.immediate_state_updates);
        apply_graph_state_updates(&mut row, &signal.post_fill_state_updates);
        result.push(json!({"action":format!("{:?}",signal.action),"state":row.graph_state}));
    }
    json!(result)
}

#[test]
fn u7_legacy_builder_presets_and_saved_graphs() {
    let spec: Value = serde_json::from_str(include_str!("../../../../../contracts/strategy/fixtures/U7-legacy-builder-decoration.json")).unwrap();
    assert_eq!(spec["cases"].as_array().unwrap().len(), 8);
    for case in spec["cases"].as_array().unwrap() {
        let doc = parser::parse_yaml_str(case["yaml"].as_str().unwrap()).unwrap();
        let yaml = build_plan_from_strategy(&doc, &BTreeMap::new()).unwrap().unwrap();
        assert_eq!(build_plan_from_builder_state(&case["builder_state"], &BTreeMap::new()).unwrap_err(), "RISK_LEGACY_KEY_REMOVED: risk.adaptive_exit");
        // The 1.1 fixture's editable default risk contains removed keys. Keep
        // its bytes, prove rejection, then test graph-decoration compatibility
        // with an explicitly authored 1.2 risk input (no automatic migration).
        let mut builder_input = case["builder_state"].clone();
        let risk = builder_input["risk"].as_object_mut().unwrap();
        risk.remove("adaptiveExit");
        risk.remove("regimeGuard");
        let builder = build_plan_from_builder_state(&builder_input, &BTreeMap::new()).unwrap().unwrap();
        for (route, plan) in [("yaml",yaml),("builder_state",builder)] {
            assert_eq!(snapshot(&plan, route == "yaml" && case["source"] == "builtin"), case["expected"][route]["plan"], "{} {route} plan",case["id"]);
            assert_eq!(trace(&plan), case["expected"][route]["trace"], "{} {route} trace",case["id"]);
            println!("U7_F2_ACCEPTED={} route={route} trace_bars=80",case["id"]);
        }
    }
}
