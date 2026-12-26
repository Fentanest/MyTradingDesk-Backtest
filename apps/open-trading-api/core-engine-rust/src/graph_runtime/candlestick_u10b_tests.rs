//! One shared YAML exercises graph replay, actual legacy lowering, and LEAN codegen.
use super::*;
use crate::graph_runtime::model::build_plan_from_strategy;

pub(super) fn assert_candlestick_codegen_bool(
    strategy_yaml: &str,
    fixture_json: &str,
    expected_id: &str,
    output_env: &str,
) {
    let strategy = crate::parser::parse_yaml_str(strategy_yaml).unwrap();
    let fixture: Value = serde_json::from_str(fixture_json).unwrap();
    let case = &fixture["cases"][0];
    assert_eq!(case["id"], expected_id);
    let bars: Vec<_> = case["ohlc"]
        .as_array()
        .unwrap()
        .iter()
        .enumerate()
        .map(|(i, v)| {
            Candle::new(
                86_400 * (1000 + i as i64),
                v[0].as_f64().unwrap(),
                v[1].as_f64().unwrap(),
                v[2].as_f64().unwrap(),
                v[3].as_f64().unwrap(),
                10.0,
            )
        })
        .collect();
    let plan = build_plan_from_strategy(&strategy, &BTreeMap::new())
        .unwrap()
        .unwrap();
    let legacy =
        crate::strategy::conditions_from_strategy_staged_with_params(&strategy, &BTreeMap::new())
            .unwrap()
            .0
            .unwrap();
    assert_eq!(
        legacy.exprs[0].candle_offset_bars, 0,
        "offset belongs to the source series exactly once"
    );
    let node = &plan.nodes["legacy_entry_condition_1"];
    let mut cache = build_replay_indicator_cache(&plan, &bars, None);
    let mut graph_bools = Vec::new();
    let mut legacy_bools = Vec::new();
    for i in 0..bars.len() {
        let prefix = &bars[..=i];
        let graph = evaluate_condition_node(
            node,
            prefix,
            cache.for_prefix(&plan, prefix, None),
            &BTreeMap::new(),
            &plan.params,
            None,
            &BTreeMap::new(),
        )
        .unwrap();
        let old = crate::dsl::eval_expr(&legacy.exprs[0], prefix).unwrap_or(false);
        let expected = i >= case["first_ready"].as_u64().unwrap() as usize
            && case["signals"][i - 1].as_i64().unwrap() > 0;
        assert_eq!(graph, expected, "graph bar {i}");
        assert_eq!(old, expected, "legacy bar {i}");
        graph_bools.push(graph);
        legacy_bools.push(old);
    }
    let replay = crate::graph_runtime::replay::replay_execute_preview_with_context(
        &plan, "SYNTH", &bars, None,
    )
    .unwrap();
    assert_eq!(replay.replayed_bars, bars.len());
    assert_eq!(replay.simulated_orders, 1);
    assert!(replay.position_open);
    if let Ok(path) = std::env::var(output_env) {
        std::fs::write(
            path,
            serde_json::to_vec(&serde_json::json!({
                "graph":graph_bools, "legacy":legacy_bools
            }))
            .unwrap(),
        )
        .unwrap();
    }
}

#[test]
fn candlestick_u10b_yaml_graph_legacy_codegen_bool() {
    assert_candlestick_codegen_bool(
        include_str!("../../../../../contracts/strategy/fixtures/f07-u10b.kis.yaml"),
        include_str!("../../../../../contracts/strategy/fixtures/f07-u10b.json"),
        "engulfing",
        "MTD_U10B_BOOL_OUTPUT",
    );
}
