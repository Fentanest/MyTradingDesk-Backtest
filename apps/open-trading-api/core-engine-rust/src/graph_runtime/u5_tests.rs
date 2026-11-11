use super::*;
use crate::graph_runtime::model::build_plan_from_strategy;
use crate::{backtester, parser};
use serde_json::json;

fn spec() -> Value {
    serde_json::from_str(include_str!(
        "../../../../../contracts/strategy/fixtures/F11-session-fund.json"
    ))
    .unwrap()
}

fn plan(document: &Value) -> RuntimeGraphPlan {
    build_plan_from_strategy(
        &parser::parse_yaml_str(&serde_yaml::to_string(document).unwrap()).unwrap(),
        &BTreeMap::new(),
    )
    .unwrap()
    .unwrap()
}

#[test]
fn u5_f11_session_values_signals_and_replay() {
    let spec = spec();
    let plan = plan(&spec["strategy"]);
    let mut traces = Vec::new();
    for case in spec["cases"].as_array().unwrap() {
        let mut candles = Vec::new();
        let state = BTreeMap::from([
            ("__historical_replay".into(), json!(true)),
            ("__n2_session_timezone".into(), case["timezone"].clone()),
            ("__n2_market_session".into(), case["session"].clone()),
        ]);
        let mut trace = Vec::new();
        for (i, row) in case["bars"].as_array().unwrap().iter().enumerate() {
            let v = row["ohlcv"]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v.as_f64().unwrap())
                .collect::<Vec<_>>();
            candles.push(Candle::new(
                row["ts"].as_i64().unwrap(),
                v[0],
                v[1],
                v[2],
                v[3],
                v[4],
            ));
            let values = spec["fields"]
                .as_array()
                .unwrap()
                .iter()
                .enumerate()
                .map(|(f, field)| {
                    let data = serde_json::from_value(
                        json!({"left_type":"session", "left_session_field":field}),
                    )
                    .unwrap();
                    let cache = HashMap::new();
                    let series = operand_series(
                        &data,
                        "left",
                        &candles,
                        &cache,
                        None,
                        &BTreeMap::new(),
                        &state,
                    );
                    // This also proves the previous aggregate remains its own bar's value.
                    for (j, value) in series.iter().enumerate() {
                        let expected = case["expected_values"][j][f].as_f64().unwrap();
                        assert!(
                            (value - expected).abs()
                                <= 1e-9 + 1e-9 * value.abs().max(expected.abs()),
                            "{} {i} {j} {field}",
                            case["id"]
                        );
                    }
                    series[i]
                })
                .collect::<Vec<_>>();
            let signals = ["entry", "exit"].map(|stage| {
                let node = plan
                    .nodes
                    .values()
                    .find(|n| n.id.ends_with(&format!("{stage}_condition_1")))
                    .unwrap();
                evaluate_condition_node(
                    node,
                    &candles,
                    &HashMap::new(),
                    &state,
                    &plan.params,
                    None,
                    &BTreeMap::new(),
                )
                .unwrap()
            });
            assert_eq!(json!(signals), case["expected_signals"][i]);
            trace.push(json!({"values":values,"signals":signals}));
        }
        let req = backtester::RunRequest {
            krx_instruments: BTreeMap::from([("fixture".into(), crate::backtester::krx_tick::KrxInstrument { market: "KOSPI".into(), product: "STOCK".into() })]),
            strategy_id: "f11".into(),
            symbols: vec!["fixture".into()],
            interval: "1m".into(),
            market: if case["market"] == "us" { "us" } else { "kr" }.into(),
            session: case["session"].as_str().map(str::to_string),
            venue: Some(
                if case["session"] == "NX" {
                    "nxt"
                } else {
                    "krx"
                }
                .into(),
            ),
            start_date: "2026-07-01".into(),
            end_date: "2026-07-03".into(),
            initial_capital: 100_000.0,
            ..Default::default()
        };
        let result = backtester::run(
            &req,
            &HashMap::from([("fixture".into(), candles.clone())]),
            None,
            None,
            Some(&plan),
            None,
        )
        .unwrap();
        assert!(
            !result.trades.is_empty(),
            "replay must consume the session cross"
        );
        // Without the replay flag, WTS keeps its existing snapshot-series meaning.
        let mut live_state = state.clone();
        live_state.remove("__historical_replay");
        let data =
            serde_json::from_value(json!({"left_type":"session","left_session_field":"volume"}))
                .unwrap();
        assert_eq!(
            operand_series(
                &data,
                "left",
                &candles,
                &HashMap::new(),
                None,
                &BTreeMap::new(),
                &live_state
            )
            .as_ref(),
            &[25.0; 4]
        );
        traces.push(json!({"id":case["id"],"trace":trace}));
    }
    if let Ok(dir) = std::env::var("P6_U5_TRACE_DIR") {
        std::fs::write(
            std::path::Path::new(&dir).join("rust-f11.json"),
            serde_json::to_string_pretty(&traces).unwrap(),
        )
        .unwrap();
    }
}

#[test]
fn u5_fund_rejected_even_with_caller_claimed_snapshots() {
    let spec = spec();
    let mut doc = spec["strategy"].clone();
    doc["strategy"]["entry"]["conditions"][0]["indicator"] = json!("fund.roe");
    let plan = plan(&doc);
    let reason =
        crate::backtest_api::historical_replay_unsupported_reason(Some(&plan), "1m", "kr").unwrap();
    assert!(reason.starts_with(spec["fund"]["expected_error"].as_str().unwrap()));
    let rows = spec["fund"]["snapshots"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| {
            let mut v = v.clone();
            v["field"] = spec["fund"]["field"].clone();
            serde_json::from_value(v).unwrap()
        })
        .collect();
    let req = backtester::RunRequest {
            krx_instruments: BTreeMap::from([("fixture".into(), crate::backtester::krx_tick::KrxInstrument { market: "KOSPI".into(), product: "STOCK".into() })]),
        feature_observations: BTreeMap::from([("fixture".into(), rows)]),
        ..Default::default()
    };
    let error = backtester::run(&req, &HashMap::new(), None, None, Some(&plan), None).unwrap_err();
    assert!(error
        .to_string()
        .starts_with("HISTORICAL_FUNDAMENTAL_PIT_UNAVAILABLE"));
}

#[test]
fn u5_u33_rust_preflight_rejects_unreproducible_inputs() {
    let spec = spec();
    // Each is a distinct required U33 source/trigger, not a combinatorial matrix.
    for (key, value, code) in [("indicator", "event.price", "HISTORICAL_EVENT_UNSUPPORTED")] {
        let mut doc = spec["strategy"].clone();
        doc["strategy"]["entry"]["conditions"][0][key] = json!(value);
        let document = parser::parse_yaml_str(&serde_yaml::to_string(&doc).unwrap()).unwrap();
        assert!(
            crate::backtest_api::prepare_strategy(&document, &BTreeMap::new(), "1m", "kr")
                .unwrap_err()
                .starts_with(code)
        );
        // Also exercise the engine entry with a runtime operand, independent of document synthesis.
        let mut plan = plan(&spec["strategy"]);
        let node = plan
            .nodes
            .values_mut()
            .find(|n| n.id.ends_with("entry_condition_1"))
            .unwrap();
        if key == "indicator" {
            node.data.insert("left_type".into(), json!("event"));
        } else {
            node.data.insert(key.into(), json!(value));
        }
        assert!(
            crate::backtest_api::historical_replay_unsupported_reason(Some(&plan), "1m", "kr")
                .unwrap()
                .starts_with(code)
        );
        assert!(backtester::run(
            &Default::default(),
            &HashMap::new(),
            None,
            None,
            Some(&plan),
            None
        )
        .unwrap_err()
        .to_string()
        .starts_with(code));
    }
    // `forming` is admitted: it is evaluated from stored lower-timeframe rows (C2).
    let mut doc = spec["strategy"].clone();
    doc["strategy"]["entry"]["conditions"][0]["candle_reference"] = json!("forming");
    let document = parser::parse_yaml_str(&serde_yaml::to_string(&doc).unwrap()).unwrap();
    assert!(crate::backtest_api::prepare_strategy(&document, &BTreeMap::new(), "1m", "kr").is_ok());
    assert!(crate::backtest_api::historical_replay_unsupported_reason(Some(&plan(&doc)), "1m", "kr").is_none());
    for trigger in ["quote_tick", "order_fill", "position_closed"] {
        let mut plan = plan(&spec["strategy"]);
        plan.entrypoints[0].trigger = trigger.into();
        assert!(
            crate::backtest_api::historical_replay_unsupported_reason(Some(&plan), "1m", "kr")
                .unwrap()
                .starts_with("HISTORICAL_EVENT_UNSUPPORTED")
        );
    }
}
