//! One synthetic sequence per U36D indicator, including every manifest output.
//! Anchors: independent C# 17744 Decimal translation in .sol-logs/SPLIT/u36d.
use super::*;
use crate::graph_runtime::model::RuntimeGraphNode;
use serde_json::json;

fn reference(id: &str, required: usize, ready: usize, outputs: &[(&str, [f64; 4])]) {
    let candles: Vec<_> = (0..120)
        .map(|i| {
            let ts = 86_400 * 1000 + i * 86_400;
            if i < 20 {
                return Candle::new(ts, 100.0, 100.0, 100.0, 100.0, 0.0);
            }
            let close = 100.0
                + i as f64 * 0.375
                + ((i * 7 % 13) as f64 - 6.0) * 1.25
                + (i % 4) as f64 * 0.125;
            let (high, low) = if i % 19 == 0 {
                (close, close)
            } else {
                (
                    close + 1.5 + (i % 3) as f64 * 0.25,
                    close - 0.75 - (i % 5) as f64 * 0.125,
                )
            };
            let volume = if i % 17 == 0 {
                0.0
            } else {
                (100 + i * 31 % 97) as f64 * 1.25
            };
            Candle::new(ts, close - 0.25, high, low, close, volume)
        })
        .collect();
    let named = BTreeMap::new();
    assert!(resolve_indicator(id, "unknown_output", &named).is_none());
    for (output, expected) in outputs {
        let resolved = resolve_indicator(id, output, &named).unwrap();
        let requirement =
            crate::c1_preparation::requirements::builder(id, output, &named, 0).unwrap();
        assert_eq!(requirement.bars as usize, required);
        assert_eq!(requirement.recursive, id != "cmf");
        let condition = dsl::parse_condition(
            &format!("{} > -1000000", resolved.to_dsl_expr()),
            dsl::Logic::And,
        )
        .unwrap();
        let values = dsl::resolve_series(&condition.exprs[0].left, &candles);
        assert!(values[..ready - 1].iter().all(|v| v.is_nan()));
        assert!(values[ready - 1..].iter().all(|v| v.is_finite()));
        for (index, expected) in [ready - 1, 117, 118, 119].into_iter().zip(expected) {
            let actual = values[index];
            assert!(
                (actual - expected).abs() <= 1e-9 + 1e-9 * actual.abs().max(expected.abs()),
                "{id}/{output} bar {}: {actual} != {expected}",
                index + 1
            );
        }
        let node = RuntimeGraphNode {
            id: "osc".into(),
            kind: "indicator".into(),
            title: id.into(),
            data: Map::from_iter([
                ("indicator_id".into(), json!(id)),
                ("alias".into(), json!(id)),
                ("output".into(), json!(output)),
                ("params".into(), json!(named)),
            ]),
        };
        let plan = crate::graph_runtime::model::build_plan(
            "bar_close".into(),
            BTreeMap::new(),
            BTreeMap::new(),
            Default::default(),
            vec![node],
            Vec::new(),
        )
        .unwrap();
        let graph = build_indicator_cache(&plan, &candles, None);
        let unavailable = guard_observation_dependencies(&plan, "1d", Some(&candles[..ready - 1]));
        assert_eq!(unavailable.nodes["osc"].kind, "trigger");
        let available = guard_observation_dependencies(&plan, "1d", Some(&candles[..ready]));
        assert_eq!(available.nodes["osc"].kind, "indicator");
        assert_eq!(
            graph[id].iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
            values.iter().map(|v| v.to_bits()).collect::<Vec<_>>()
        );
        let prefix = dsl::resolve_series(&condition.exprs[0].left, &candles[..ready]);
        assert_eq!(prefix[ready - 1].to_bits(), values[ready - 1].to_bits());
        let before = crate::strategy::evaluate_staged_observed(
            "SYNTH",
            Ok(&candles[..ready - 1]),
            Some(&condition),
            None,
            None,
            0,
        );
        assert!(matches!(before.action, Action::Hold));
        assert!(before.reason.contains("unavailable"));
        let after = crate::strategy::evaluate_staged_observed(
            "SYNTH",
            Ok(&candles[..ready]),
            Some(&condition),
            None,
            None,
            0,
        );
        assert!(matches!(after.action, Action::Buy));
        if let Ok(dir) = std::env::var("MTD_U36D_OUTPUT_DIR") {
            std::fs::create_dir_all(&dir).unwrap();
            let values: Vec<_> = values
                .into_iter()
                .map(|v| v.is_finite().then_some(v))
                .collect();
            std::fs::write(
                std::path::Path::new(&dir).join(format!("{id}-{output}.json")),
                serde_json::to_vec_pretty(&values).unwrap(),
            )
            .unwrap();
        }
    }
}

#[test]
fn u36d_indicator_ad() {
    reference(
        "ad",
        1,
        1,
        &[(
            "value",
            [
                0.0,
                -4546.403255154457,
                -4592.327168197935,
                -4592.327168197935,
            ],
        )],
    );
}

#[test]
fn u36d_indicator_adl() {
    reference(
        "adl",
        1,
        1,
        &[(
            "value",
            [
                0.0,
                -4546.403255154457,
                -4592.327168197935,
                -4592.327168197935,
            ],
        )],
    );
}

#[test]
fn u36d_indicator_adxr() {
    reference(
        "adxr",
        41,
        47,
        &[(
            "value",
            [
                18.696115086783315,
                5.835197351582366,
                5.9100071382764625,
                5.560611678255308,
            ],
        )],
    );
}

#[test]
fn u36d_indicator_cho() {
    reference(
        "cho",
        10,
        10,
        &[(
            "value",
            [
                0.0,
                -164.2624851104381,
                -163.03718736495867,
                -147.71436670862994,
            ],
        )],
    );
}

#[test]
fn u36d_indicator_cmf() {
    reference(
        "cmf",
        20,
        20,
        &[(
            "value",
            [
                0.0,
                -0.2694836960552143,
                -0.26592506270487676,
                -0.27642991169743597,
            ],
        )],
    );
}

#[test]
fn u36d_indicator_force() {
    reference(
        "force",
        14,
        14,
        &[(
            "value",
            [
                0.0,
                -127.22585885395738,
                170.1010495537508,
                145.8008996175007,
            ],
        )],
    );
}

#[test]
fn u36d_indicator_kvo() {
    reference(
        "kvo",
        57,
        57,
        &[
            (
                "value",
                [
                    -164.6338552307808,
                    -1161.1233941161393,
                    -580.0532294230499,
                    -471.66628595801154,
                ],
            ),
            (
                "signal",
                [
                    -23.519122175825828,
                    -630.2180149511731,
                    -623.0516170185841,
                    -601.425141152788,
                ],
            ),
        ],
    );
}

#[test]
fn u36d_indicator_mfi() {
    reference(
        "mfi",
        14,
        14,
        &[(
            "value",
            [
                100.0,
                45.24857927706216,
                52.33557372240431,
                48.53494834656686,
            ],
        )],
    );
}

#[test]
fn u36d_indicator_natr() {
    reference(
        "natr",
        15,
        15,
        &[(
            "value",
            [
                0.0,
                6.7835654274566215,
                6.438342000010671,
                6.704786874913884,
            ],
        )],
    );
}

#[test]
fn u36d_indicator_supertrend() {
    reference(
        "supertrend",
        10,
        10,
        &[(
            "value",
            [
                100.0,
                123.07689803011007,
                123.07689803011007,
                123.07689803011007,
            ],
        )],
    );
}

#[test]
fn u36d_indicator_adx() {
    reference(
        "adx",
        28,
        34,
        &[
            (
                "value",
                [
                    23.919355985777454,
                    5.836429813088492,
                    5.984282793758329,
                    5.638360789766575,
                ],
            ),
            (
                "plus_di",
                [
                    49.934709008169364,
                    43.52580058260004,
                    47.11262043897675,
                    44.12830171130416,
                ],
            ),
            (
                "minus_di",
                [
                    36.32543401645997,
                    43.88300663476052,
                    40.20867443087387,
                    43.13233089463116,
                ],
            ),
        ],
    );
}
