//! One synthetic sequence per U36C indicator, including every manifest output.
//! Anchors: independent C# 17744 Decimal translation in .sol-logs/SPLIT/u36c.
use super::*;
use crate::graph_runtime::model::RuntimeGraphNode;
use serde_json::json;

fn reference(id: &str, ready: usize, outputs: &[(&str, [f64; 4])]) {
    let candles: Vec<_> = (0..120).map(|i| {
        let ts = 86_400 * 1000 + i * 86_400;
        if i < 40 { return Candle::new(ts, 100.0, 100.0, 100.0, 100.0, 100.0); }
        let close = 100.0 + i as f64 * 0.375
            + ((i * 7 % 13) as f64 - 6.0) * 1.25 + (i % 4) as f64 * 0.125;
        Candle::new(ts, close - 0.25, close + 1.5 + (i % 3) as f64 * 0.25,
            close - 0.75 - (i % 5) as f64 * 0.125, close, 100.0)
    }).collect();
    let named = BTreeMap::new();
    assert!(resolve_indicator(id, "unknown_output", &named).is_none());
    for (output, expected) in outputs {
        let resolved = resolve_indicator(id, output, &named).unwrap();
        let requirement = crate::c1_preparation::requirements::builder(id, output, &named, 0).unwrap();
        assert_eq!(requirement.bars as usize, ready);
        assert_eq!(requirement.recursive, (!matches!(id, "kst" | "regression") || (id == "kst" && *output == "signal")));
        let condition = dsl::parse_condition(&format!("{} > -1000000", resolved.to_dsl_expr()), dsl::Logic::And).unwrap();
        let values = dsl::resolve_series(&condition.exprs[0].left, &candles);
        assert!(values[..ready - 1].iter().all(|v| v.is_nan()));
        assert!(values[ready - 1..].iter().all(|v| v.is_finite()));
        for (index, expected) in [ready - 1, 117, 118, 119].into_iter().zip(expected) {
            let actual = values[index];
            assert!((actual - expected).abs() <= 1e-9 + 1e-9 * actual.abs().max(expected.abs()),
                "{id}/{output} bar {}: {actual} != {expected}", index + 1);
        }
        let node = RuntimeGraphNode {
            id: "osc".into(), kind: "indicator".into(), title: id.into(),
            data: Map::from_iter([
                ("indicator_id".into(), json!(id)), ("alias".into(), json!(id)),
                ("output".into(), json!(output)), ("params".into(), json!(named)),
            ]),
        };
        let plan = crate::graph_runtime::model::build_plan("bar_close".into(),
            BTreeMap::new(), BTreeMap::new(), Default::default(), vec![node], Vec::new()).unwrap();
        let graph = build_indicator_cache(&plan, &candles, None);
        assert_eq!(graph[id].iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
            values.iter().map(|v| v.to_bits()).collect::<Vec<_>>());
        let before = crate::strategy::evaluate_staged_observed("SYNTH", Ok(&candles[..ready - 1]), Some(&condition), None, None, 0);
        assert!(matches!(before.action, Action::Hold));
        assert!(before.reason.contains("unavailable"));
        let after = crate::strategy::evaluate_staged_observed("SYNTH", Ok(&candles[..ready]), Some(&condition), None, None, 0);
        assert!(matches!(after.action, Action::Buy));
        if let Ok(dir) = std::env::var("MTD_U36C_OUTPUT_DIR") {
            std::fs::create_dir_all(&dir).unwrap();
            let values: Vec<_> = values.into_iter().map(|v| v.is_finite().then_some(v)).collect();
            std::fs::write(std::path::Path::new(&dir).join(format!("{id}-{output}.json")),
                serde_json::to_vec_pretty(&values).unwrap()).unwrap();
        }
    }
}

#[test]
fn u36c_indicator_kst() {
    reference("kst", 50, &[
        ("value", [95.05128205128206, 38.8357428459774, 38.791232891863125, 37.914016934766316]),
        ("signal", [53.83290214369758, 41.489498219952935, 41.46909279887189, 41.342823053439886]),
    ]);
}

#[test]
fn u36c_indicator_ppo() {
    reference("ppo", 51, &[
        ("value", [5.201024235532128, 1.7986840387078458, 1.8803617930054988, 1.5292816547976378]),
        ("signal", [1.6301822742838799, 2.8085646992035205, 2.795312910602334, 2.746581505361604]),
        ("histogram", [4.120776047370456, -0.3016159496318697, -0.16564735751483245, -0.6091425655091202]),
    ]);
}

#[test]
fn u36c_indicator_schaff() {
    reference("schaff", 59, &[
        ("value", [23.62955085105497, 77.15198582365808, 60.34967665052581, 38.506591469084725]),
    ]);
}

#[test]
fn u36c_indicator_stochrsi() {
    reference("stochrsi", 31, &[
        ("value", [100.0, 136.5, 145.75, 138.75]),
        ("k", [100.0, 49.01679137943296, 36.155735074379855, 24.672719221470448]),
        ("d", [100.0, 63.44520630395814, 49.4606201848551, 36.615081891761086]),
    ]);
}

#[test]
fn u36c_indicator_tsi() {
    reference("tsi", 38, &[
        ("value", [0.0, 4.4736492559769445, 4.673541037997097, 3.831820276383861]),
        ("signal", [0.0, 5.092009435099854, 4.987392335824165, 4.698499320964089]),
    ]);
}

#[test]
fn u36c_indicator_ultosc() {
    reference("ultosc", 29, &[
        ("value", [50.0, 48.18266451967373, 49.92534399309911, 48.81058374540107]),
    ]);
}

#[test]
fn u36c_indicator_regression() {
    reference("regression", 14, &[
        ("value", [100.0, 145.37857142857143, 145.21428571428572, 144.16428571428574]),
        ("slope", [0.0, 0.6626373626373626, 0.4807692307692308, 0.3412087912087912]),
        ("intercept", [100.0, 136.10164835164835, 138.4835164835165, 139.38736263736266]),
    ]);
}
