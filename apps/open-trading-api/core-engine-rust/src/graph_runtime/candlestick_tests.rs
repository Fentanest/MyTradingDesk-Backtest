//! F07: the same YAML and independent Decimal fixture are consumed by Python codegen.
use super::*;
use crate::graph_runtime::model::{build_plan_from_strategy, RuntimeSeriesRef};

#[test]
fn candlestick_legacy_closed_offset_applied_once() {
    // Sol U10A-B1: exercise legacy metadata attachment, not just the DSL operand.
    let yaml = "metadata:\n  name: counterexample\nstrategy:\n  id: counterexample\n  candlesticks:\n    - id: doji\n      alias: p\n  entry:\n    conditions:\n      - candlestick: p\n        signal: detected\n        candle_reference: closed_offset\n        candle_offset_bars: 1\n";
    let strategy = crate::parser::parse_yaml_str(yaml).unwrap();
    let entry = crate::strategy::conditions_from_strategy_staged_with_params(
        &strategy,
        &BTreeMap::new(),
    )
    .unwrap()
    .0
    .unwrap();
    let mut bars = vec![Candle::new(0, 1.2, 1.8, 0.8, 1.7, 1.0); 10];
    bars.push(Candle::new(10, 1.2, 1.5, 1.0, 1.3, 1.0));
    bars.push(Candle::new(11, 1.2, 1.5, 1.0, 1.4, 1.0));
    let raw = crate::candlestick::signals("doji", &bars);
    let result = crate::dsl::eval_expr(&entry.exprs[0], &bars);
    println!(
        "native={:?}; cursor_offset={}; raw={raw:?}; bar12={result:?}",
        entry.exprs[0].left, entry.exprs[0].candle_offset_bars,
    );
    assert_eq!(raw[10], 1.0);
    assert_eq!(raw[11], 0.0);
    assert_eq!(result, Some(true), "bar12 must consume bar11's doji signal");
    assert_eq!(entry.exprs[0].candle_offset_bars, 0);
}

#[test]
fn candlestick_yaml_replay_codegen_scope_and_readiness() {
    let yaml = include_str!("../../../../../contracts/strategy/fixtures/f07-u10a.kis.yaml");
    let strategy = crate::parser::parse_yaml_str(yaml).unwrap();
    let plan = build_plan_from_strategy(&strategy, &BTreeMap::new())
        .unwrap()
        .unwrap();
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../../../contracts/strategy/fixtures/f07-u10a.json"
    ))
    .unwrap();
    let case = &fixture["cases"][0];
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
    let primary: Vec<_> = bars
        .iter()
        .map(|c| Candle::new(c.ts, 10.0, 11.0, 9.0, 10.4, 10.0))
        .collect();
    let context = RuntimeSeriesContext {
        base_timeframe: "1d".into(),
        series: HashMap::from([(RuntimeSeriesRef::new("kospi", "1d"), bars.clone())]),
        ..Default::default()
    };
    let node = &plan.nodes["legacy_entry_condition_1"];
    let mut cache = build_replay_indicator_cache(&plan, &primary, Some(&context));
    let mut actual = Vec::new();
    for i in 0..primary.len() {
        let value = evaluate_condition_node(
            node,
            &primary[..=i],
            cache.for_prefix(&plan, &primary[..=i], Some(&context)),
            &BTreeMap::new(),
            &plan.params,
            Some(&context),
            &BTreeMap::new(),
        )
        .unwrap();
        assert_eq!(
            value,
            i >= 10 && case["signals"][i].as_i64().unwrap() > 0,
            "bar {i}"
        );
        actual.push(value);
    }
    let replay = crate::graph_runtime::replay::replay_execute_preview_with_context(
        &plan,
        "SYNTH",
        &primary,
        Some(&context),
    )
    .unwrap();
    assert_eq!(replay.simulated_orders, 1);
    assert_eq!(replay.replayed_bars, primary.len());
    assert!(replay.position_open);
    let missing = build_indicator_cache(&plan, &primary, None);
    assert!(missing["neutral"].iter().all(|v| v.is_nan()));
    // Legacy consumes the same native signal and preserves the offset in DSL.
    let mut local = strategy.clone();
    let condition = &mut local.strategy.entry.as_mut().unwrap().conditions[0];
    condition.series_target = None;
    condition.series_timeframe = None;
    condition.candle_reference = Some("closed_offset".into());
    condition.candle_offset_bars = Some(serde_yaml::Value::from(1));
    let dsl = crate::strategy::strategy_to_stage_dsl(&local, &BTreeMap::new()).unwrap();
    let parsed = crate::dsl::parse_condition(&dsl.entry, crate::dsl::Logic::And).unwrap();
    let legacy = crate::dsl::resolve_series(&parsed.exprs[0].left, &bars);
    assert!(legacy[10].is_nan());
    assert_eq!(legacy[13], 1.0);
    let local_plan = build_plan_from_strategy(&local, &BTreeMap::new())
        .unwrap()
        .unwrap();
    let observed = entry_observed_input_slots_for_series(
        &local_plan,
        "1d",
        &bars[..14],
        &RuntimeSeriesRef::new("self", "1d"),
        &bars[..14],
    )
    .unwrap();
    assert_eq!(observed.len(), 12);
    if let Ok(path) = std::env::var("MTD_U10A_BOOL_OUTPUT") {
        std::fs::write(path, serde_json::to_vec(&actual).unwrap()).unwrap();
    }
}
