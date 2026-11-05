use super::*;
use crate::{backtest_api::historical_replay_unsupported_reason, parser};
use crate::graph_runtime::model::build_plan_from_strategy;

fn fixture(name: &str) -> String {
    std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../contracts/strategy/fixtures").join(name)).unwrap()
}

#[test]
fn u3_f08_stage_trace_and_replay_acceptance() {
    let spec: Value = serde_json::from_str(&fixture("U3-acceptance.json")).unwrap();
    let mut traces = Vec::new();
    let mut risks = Vec::new();
    for name in ["F08-legacy-stage.kis.yaml", "F08-builder-stage.kis.yaml"] {
        let document = parser::parse_yaml_str(&fixture(name)).unwrap();
        let plan = build_plan_from_strategy(&document, &BTreeMap::new()).unwrap().unwrap();
        assert!(historical_replay_unsupported_reason(Some(&plan), "1d", "kr").is_none());
        assert_eq!(plan.entrypoints.len(), 1);
        assert_eq!(plan.entrypoints[0].trigger, "bar_close");
        risks.push(format!("{:?}", plan.risk));
        let mut candles = Vec::new();
        let mut trace = Vec::new();
        for (bar, close) in spec["trace"]["close"].as_array().unwrap().iter().enumerate() {
            let close = close.as_f64().unwrap();
            candles.push(Candle::new((bar as i64 + 1) * 86400, close, close, close, close, 100.0));
            let cache = build_indicator_cache(&plan, &candles, None);
            let mut signals = Vec::new();
            for stage in ["entry", "exit"] {
                let node = plan.nodes.values().find(|n| n.id.ends_with(&format!("{stage}_condition_1"))).unwrap();
                signals.push(evaluate_condition_node(node, &candles, &cache, &BTreeMap::new(),
                    &plan.params, None, &BTreeMap::new()).unwrap());
            }
            assert_eq!(serde_json::json!(signals), spec["trace"]["expected_signals"][bar], "{name} bar={bar}");
            trace.push(signals);
        }
        traces.push(trace);
    }
    assert_eq!(traces[0], traces[1]);
    assert_eq!(risks[0], risks[1]);
    if let Ok(dir) = std::env::var("P6_U3_TRACE_DIR") {
        std::fs::write(std::path::Path::new(&dir).join("rust-f08-trace.json"),
            serde_json::to_string_pretty(&serde_json::json!({"before":traces[0],"after":traces[1],"risk":risks[0]})).unwrap()).unwrap();
    }
    for case in spec["cases"].as_array().unwrap().iter().skip(2) {
        let Some(accepts) = case["rust_accepts"].as_bool() else { continue };
        let mut doc: Value = serde_yaml::from_str(&fixture("F08-legacy-stage.kis.yaml")).unwrap();
        for (key,value) in case["strategy"].as_object().unwrap() { doc["strategy"][key] = value.clone(); }
        let document = parser::parse_yaml_str(&serde_yaml::to_string(&doc).unwrap()).unwrap();
        let plan = build_plan_from_strategy(&document, &BTreeMap::new()).unwrap().unwrap();
        let reason = historical_replay_unsupported_reason(Some(&plan), "1d", "kr");
        assert_eq!(reason.is_none(), accepts, "{}: {:?}", case["id"], reason);
    }
}
