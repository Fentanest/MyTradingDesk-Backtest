//! One deterministic sequence per U38 pattern, shared YAML and Decimal fixture.
use super::*;
use crate::graph_runtime::model::build_plan_from_strategy;

#[test]
fn candlestick_u10e_nine_sequences_yaml_trace() {
    let strategy = crate::parser::parse_yaml_str(include_str!(
        "../../../../../contracts/strategy/fixtures/f07-u10e.kis.yaml"
    )).unwrap();
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../../../contracts/strategy/fixtures/f07-u10e.json"
    )).unwrap();
    let cases = fixture["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 9);
    let plan = build_plan_from_strategy(&strategy, &BTreeMap::new()).unwrap().unwrap();
    let mut traces = serde_json::Map::new();
    for (index, case) in cases.iter().enumerate() {
        let id = case["id"].as_str().unwrap();
        let bars: Vec<_> = case["ohlc"].as_array().unwrap().iter().enumerate().map(|(i, v)| {
            Candle::new(86_400 * (1000 + i as i64), v[0].as_f64().unwrap(),
                v[1].as_f64().unwrap(), v[2].as_f64().unwrap(), v[3].as_f64().unwrap(), 10.0)
        }).collect();
        let expected: Vec<f64> = case["signals"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
        let signals = crate::candlestick::signals(id, &bars);
        assert_eq!(signals, expected, "{id}");
        let native = format!("candle_{id}");
        let series = crate::dsl::resolve_series(&crate::dsl::Operand::Indicator {
            name: native.clone(), params: vec![],
        }, &bars);
        let ready = series.iter().position(|v| v.is_finite()).unwrap() + 1;
        assert_eq!(ready, case["first_ready"].as_u64().unwrap() as usize, "{id}");
        assert_eq!(&series[ready-1..], &expected[ready-1..], "{id}");
        assert_eq!(crate::c1_preparation::requirements::builder(&native, "value", &Default::default(), 0).unwrap().bars as usize, ready);
        let node = &plan.nodes[&format!("legacy_entry_condition_{}", index+1)];
        let mut cache = build_replay_indicator_cache(&plan, &bars, None);
        let mut bools = Vec::new();
        for i in 0..bars.len() {
            let prefix = &bars[..=i];
            let actual = evaluate_condition_node(node, prefix, cache.for_prefix(&plan, prefix, None),
                &BTreeMap::new(), &plan.params, None, &BTreeMap::new()).unwrap();
            assert_eq!(actual, i+1 >= ready && expected[i] != 0.0, "{id} bar {i}");
            bools.push(actual);
        }
        traces.insert(id.into(), serde_json::json!({"signals":signals,"first_ready":ready,"bools":bools}));
    }
    if let Ok(path) = std::env::var("MTD_U10E_TRACE_OUTPUT") {
        std::fs::write(path, serde_json::to_vec_pretty(&traces).unwrap()).unwrap();
    }
}
