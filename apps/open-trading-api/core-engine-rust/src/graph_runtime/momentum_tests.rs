//! One reference sequence per U36B indicator; reference script is evidence only.
use super::*;
use crate::graph_runtime::model::RuntimeGraphNode;
use serde_json::json;

fn reference(id: &str, named: BTreeMap<String, Value>, ready: usize, expected: [f64; 4]) {
    let candles: Vec<_> = (0..96).map(|i| {
        let ts = 86_400 * 1000 + i * 86_400;
        if i < 30 {
            let price = 100.0 + if i < 3 { i as f64 * 0.5 } else { 0.0 };
            return Candle::new(ts, price, price, price, price, 100.0);
        }
        let close = 100.0 + i as f64 * 0.375
            + ((i * 7 % 13) as f64 - 6.0) * 1.25 + (i % 4) as f64 * 0.125;
        Candle::new(ts, close - 0.25, close + 1.5 + (i % 3) as f64 * 0.25,
            close - 0.75 - (i % 5) as f64 * 0.125, close, 100.0)
    }).collect();
    let resolved = resolve_indicator(id, "value", &named).unwrap();
    assert!(resolve_indicator(id, "unknown_output", &named).is_none());
    let requirement = crate::c1_preparation::requirements::builder(id, "value", &named, 0).unwrap();
    assert_eq!(requirement.bars as usize, ready);
    assert_eq!(requirement.recursive, matches!(id, "cmo" | "fisher" | "trix" | "mass_index"));
    let condition = dsl::parse_condition(&format!("{} > -1000000", resolved.to_dsl_expr()), dsl::Logic::And).unwrap();
    let values = dsl::resolve_series(&condition.exprs[0].left, &candles);
    assert!(values[..ready - 1].iter().all(|v| v.is_nan()));
    assert!(values[ready - 1..].iter().all(|v| v.is_finite()));
    for (index, expected) in [ready - 1, 93, 94, 95].into_iter().zip(expected) {
        let actual = values[index];
        assert!((actual - expected).abs() <= 1e-9 + 1e-9 * actual.abs().max(expected.abs()),
            "{id} bar {}: {actual} != {expected}", index + 1);
    }
    let node = RuntimeGraphNode {
        id: "osc".into(), kind: "indicator".into(), title: id.into(),
        data: Map::from_iter([
            ("indicator_id".into(), json!(id)), ("alias".into(), json!(id)),
            ("output".into(), json!("value")), ("params".into(), json!(named)),
        ]),
    };
    let plan = crate::graph_runtime::model::build_plan("bar_close".into(),
        BTreeMap::new(), BTreeMap::new(), Default::default(), vec![node], Vec::new()).unwrap();
    let graph = build_indicator_cache(&plan, &candles, None);
    assert_eq!(graph[id].iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
        values.iter().map(|v| v.to_bits()).collect::<Vec<_>>());
    let mut replay = build_replay_indicator_cache(&plan, &candles, None);
    assert!(replay.prefix_dependent.is_empty());
    for end in [ready - 1, ready, candles.len()].into_iter().filter(|&end| end > 0) {
        let prefix = &candles[..end];
        let cache = replay.for_prefix(&plan, prefix, None);
        let direct = dsl::resolve_series(&condition.exprs[0].left, prefix);
        assert_eq!(cache[id][end - 1].to_bits(), direct[end - 1].to_bits());
    }
    let before = crate::strategy::evaluate_staged_observed(
        "SYNTH", Ok(&candles[..ready - 1]), Some(&condition), None, None, 0);
    assert!(matches!(before.action, Action::Hold));
    assert!(before.reason.contains("Insufficient"));
    let after = crate::strategy::evaluate_staged_observed(
        "SYNTH", Ok(&candles[..ready]), Some(&condition), None, None, 0);
    assert!(matches!(after.action, Action::Buy));
    if let Ok(dir) = std::env::var("MTD_U36B_OUTPUT_DIR") {
        std::fs::create_dir_all(&dir).unwrap();
        let values: Vec<_> = values.into_iter().map(|v| v.is_finite().then_some(v)).collect();
        std::fs::write(std::path::Path::new(&dir).join(format!("{id}.json")),
            serde_json::to_vec_pretty(&values).unwrap()).unwrap();
    }
}

#[test]
fn u36b_indicator_ao() {
    reference("ao", BTreeMap::from([("fast".into(), json!(5)), ("slow".into(), json!(34))]), 34,
        [8.4, 4.5058823529411764, 3.3551470588235293, 2.7481617647058822]);
}

#[test]
fn u36b_indicator_bop() {
    reference("bop", BTreeMap::from([]), 1,
        [0.0, 0.09523809523809523, 0.08333333333333333, 0.09090909090909091]);
}

#[test]
fn u36b_indicator_cmo() {
    reference("cmo", BTreeMap::from([("period".into(), json!(14))]), 15,
        [0.0, -1.015404326274729, 7.316909154882963, 0.5571395236802462]);
}

#[test]
fn u36b_indicator_coppock() {
    reference("coppock", BTreeMap::from([("short_roc".into(), json!(11)), ("long_roc".into(), json!(14)), ("wma".into(), json!(10))]), 24,
        [-0.07209676191499748, 6.894742248970409, 8.087433870056968, 6.764683268487978]);
}

#[test]
fn u36b_indicator_dpo() {
    reference("dpo", BTreeMap::from([("period".into(), json!(2))]), 3,
        [-0.75, -5.25, 2.375, -5.75]);
}

#[test]
fn u36b_indicator_fisher() {
    reference("fisher", BTreeMap::from([("period".into(), json!(10))]), 10,
        [-0.342828254415394, -0.05341248787209591, 0.017247301090092447, -0.09400931011559778]);
}

#[test]
fn u36b_indicator_logr() {
    reference("logr", BTreeMap::from([("period".into(), json!(3))]), 3,
        [0.00995033085316809, -0.0399672604070659, 0.0830665986986135, -0.0356176356128933]);
}

#[test]
fn u36b_indicator_trix() {
    reference("trix", BTreeMap::from([("period".into(), json!(15))]), 44,
        [0.5883673336557746, 0.3044582810095419, 0.2982786359402104, 0.28637861383984053]);
}

#[test]
fn u36b_indicator_mass_index() {
    reference("mass_index", BTreeMap::from([("ema_period".into(), json!(9)), ("sum_period".into(), json!(25))]), 41,
        [24.573256910910576, 24.998249048826445, 24.99979639972278, 25.01530045010117]);
}

#[test]
fn u36b_indicator_chop() {
    reference("chop", BTreeMap::from([("period".into(), json!(14))]), 14,
        [26.2649535037194, 71.2172876487364, 75.9968571115635, 75.1372591567744]);
}
