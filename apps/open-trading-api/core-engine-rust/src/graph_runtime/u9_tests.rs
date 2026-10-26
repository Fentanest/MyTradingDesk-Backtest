use super::*;
use serde_json::json;

fn fixture(name: &str) -> Value {
    let body = match name {
        "F13" => include_str!("../../../../../contracts/strategy/fixtures/F13-series.json"),
        _ => include_str!("../../../../../contracts/strategy/fixtures/F14-index-year.json"),
    };
    serde_json::from_str(body).unwrap()
}
fn bar(row: &Value, ts: i64) -> Candle {
    let v = row["ohlcv"].as_array().unwrap();
    Candle::new(
        ts,
        v[0].as_f64().unwrap(),
        v[1].as_f64().unwrap(),
        v[2].as_f64().unwrap(),
        v[3].as_f64().unwrap(),
        v[4].as_f64().unwrap(),
    )
}
fn save(name: &str, value: Value) {
    if let Ok(dir) = std::env::var("P6_U9_TRACE_DIR") {
        std::fs::write(
            std::path::Path::new(&dir).join(name),
            serde_json::to_string_pretty(&value).unwrap(),
        )
        .unwrap();
    }
}
#[test]
fn u9_f13_source_cursor_values_and_replay() {
    let spec = fixture("F13");
    let mut traces = vec![];
    for case in spec["cases"].as_array().unwrap() {
        let mut document = spec["strategy"].clone();
        for stage in ["entry", "exit"] {
            document["strategy"][stage]["conditions"][0]["series_target"] = case["target"].clone();
            document["strategy"][stage]["conditions"][0]["series_timeframe"] =
                case["timeframe"].clone();
        }
        let strategy =
            crate::parser::parse_yaml_str(&serde_yaml::to_string(&document).unwrap()).unwrap();
        let plan = super::super::model::build_plan_from_strategy(&strategy, &BTreeMap::new())
            .unwrap()
            .unwrap();
        let source: Vec<_> = case["bars"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| {
                let ts = r["ts"].as_i64().unwrap();
                let visible = if case["timeframe"] == "1d" {
                    ts + 16 * 3600
                } else {
                    crate::index_year::visible_at(ts, case["timeframe"].as_str().unwrap())
                };
                assert_eq!(visible, r["visible_at"].as_i64().unwrap());
                bar(r, visible)
            })
            .collect();
        let context = RuntimeSeriesContext {
            base_timeframe: "15m".into(),
            series: HashMap::from([(
                RuntimeSeriesRef::new(
                    case["target"].as_str().unwrap(),
                    case["timeframe"].as_str().unwrap(),
                ),
                source.clone(),
            )]),
            ..Default::default()
        };
        let mut base = vec![];
        let mut trace = vec![];
        for (i, stamp) in case["probes"].as_array().unwrap().iter().enumerate() {
            let ts = stamp.as_i64().unwrap();
            base.push(Candle::new(ts, 999., 999., 999., 999., 1000.));
            let indicator = plan.nodes.values().find(|n| n.kind == "indicator").unwrap();
            let (_, values) =
                indicator_node_series(indicator, &plan.params, &base, Some(&context)).unwrap();
            let value = values.last().copied().unwrap();
            let signals = ["entry", "exit"].map(|stage| {
                let node = plan
                    .nodes
                    .values()
                    .find(|n| n.id.ends_with(&format!("{stage}_condition_1")))
                    .unwrap();
                evaluate_scoped_condition_node(
                    node,
                    &plan,
                    &base,
                    &HashMap::new(),
                    &BTreeMap::from([("__historical_replay".into(), json!(true))]),
                    Some(&context),
                    &BTreeMap::new(),
                )
                .unwrap()
            });
            let actual = json!({"source_ts":source.iter().filter(|r| r.ts <= ts).next_back().map(|r| r.ts), "value":value, "signals":signals});
            assert_eq!(actual, case["expected"][i], "{} probe {i}", case["id"]);
            // S7c: the live auxiliary closed_offset uses the same F13 exit oracle.
            let exit = plan.nodes.values().find(|n| n.id.ends_with("exit_condition_1")).unwrap();
            let live_exit = evaluate_scoped_condition_node(
                exit, &plan, &base, &HashMap::new(), &BTreeMap::new(),
                Some(&context), &BTreeMap::new(),
            ).unwrap();
            assert_eq!(json!(live_exit), case["expected"][i]["signals"][1], "{} live exit probe {i}", case["id"]);
            trace.push(actual);
        }
        let req = crate::backtester::RunRequest {
            krx_instruments: BTreeMap::from([("fixture".into(), crate::backtester::krx_tick::KrxInstrument { market: "KOSPI".into(), product: "STOCK".into() })]),
            symbols: vec!["fixture".into()],
            interval: "15m".into(),
            start_date: "2025-01-01".into(),
            end_date: "2026-02-01".into(),
            initial_capital: 100000.,
            ..Default::default()
        };
        let result = crate::backtester::run_with_series(
            &req,
            &HashMap::from([("fixture".into(), base)]),
            None,
            None,
            Some(&plan),
            None,
            &HashMap::from([("fixture".into(), context)]),
        )
        .unwrap();
        assert!(!result.trades.is_empty());
        traces.push(json!({"id":case["id"],"trace":trace}));
    }
    save("rust-f13.json", json!(traces));
}

#[test]
fn u9_f14_year_errors_benchmark_and_targets() {
    use super::super::model::{resolve_runtime_benchmark_target, RuntimeBenchmarkMarket};
    let spec = fixture("F14");
    let rows: Vec<_> = spec["months"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| {
            let mut row = crate::candle_csv::Row::legacy(bar(r, r["ts"].as_i64().unwrap()));
            row.source = r["source"].as_str().unwrap().into();
            row.price_basis = r["price_basis"].as_str().unwrap().into();
            row.proof_id = r["proof_id"].as_str().unwrap().into();
            row.seal();
            row
        })
        .collect();
    let as_of = spec["as_of"].as_i64().unwrap();
    let years = crate::index_year::closed_years(&rows, as_of).unwrap();
    let actual: Vec<_> = years
        .iter()
        .map(|r| json!({"ts":r.ts,"ohlcv":[r.open,r.high,r.low,r.close,r.volume]}))
        .collect();
    assert_eq!(json!(actual), spec["expected"]);
    for case in spec["negative_cases"].as_array().unwrap() {
        let mut bad = rows[..12].to_vec();
        let mut now = as_of;
        match case["id"].as_str().unwrap() {
            "eleven_months" => {
                bad.pop();
            }
            "duplicate_month" => bad.push(bad[0].clone()),
            "forming_year" => now = bad[11].candle.ts,
            _ => bad[0].source = "legacy_unattributed".into(),
        }
        assert!(crate::index_year::closed_years(&bad, now)
            .unwrap_err()
            .starts_with(case["error"].as_str().unwrap()));
    }
    // Exercise the canonical consumer with actual content-addressed row/raw proofs.
    let root = std::env::temp_dir().join(format!("p6-u9-{}", crate::candle_wal::tx_id()));
    let root_s = root.to_str().unwrap();
    let path = crate::benchmark_store::csv_path(root_s, "us", "1mo", "spx").unwrap();
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::create_dir_all(root.join("shared/market-calendar")).unwrap();
    std::fs::write(
        root.join("shared/market-calendar/market-ledger.json"),
        "authority",
    )
    .unwrap();
    let raw_hash = crate::candle_csv::sha(b"{}");
    let raw_ref = format!("candle-ingestion/provider-raw/{raw_hash}.json");
    std::fs::create_dir_all(root.join("candle-ingestion/provider-raw")).unwrap();
    std::fs::write(root.join(&raw_ref), "{}").unwrap();
    let page = crate::candle_ingestion::ProviderProof {
        provider: "ls".into(),
        endpoint_tr: "t3518".into(),
        http_status: 200,
        response_at: "2025-01-02T00:00:00Z".into(),
        response_hash: raw_hash,
        raw_response_ref: raw_ref,
        end_proof: Some(crate::candle_ingestion::EndProof::ShortPage {
            rows: 36,
            requested: 100,
        }),
        ..Default::default()
    };
    let proof = crate::candle_provenance::Proof {
                krx_finality: None,
        schema_version: 2,
        coordinate: crate::candle_wal::coordinate(root_s, &path).unwrap(),
        source: "ls".into(),
        price_basis: "adjusted".into(),
        provider_proofs: vec![page],
        row_content_hashes: rows.iter().map(|r| r.content_hash()).collect(),
    };
    let bytes = serde_json::to_vec(&proof).unwrap();
    let proof_id = crate::candle_csv::sha(&bytes);
    let proof_path = crate::candle_provenance::path(root_s, &proof_id);
    std::fs::create_dir_all(proof_path.parent().unwrap()).unwrap();
    std::fs::write(proof_path, bytes).unwrap();
    let body: String = rows
        .iter()
        .cloned()
        .map(|mut r| {
            r.proof_id = proof_id.clone();
            r.seal();
            r.encode()
        })
        .collect();
    std::fs::write(&path, &body).unwrap();
    assert_eq!(
        crate::index_year::read(root_s, "spx", as_of).unwrap(),
        years
    );
    assert_eq!(
        crate::benchmark_store::read(
            &crate::historical_reader::HistoricalCandleCache::new(),
            root_s,
            "us",
            "1y",
            "spx"
        )
        .unwrap(),
        years
    );
    assert_eq!(std::fs::read_to_string(&path).unwrap(), body);
    assert!(!path.parent().unwrap().parent().unwrap().join("Y").exists());
    std::fs::remove_dir_all(root).unwrap();
    let mut source = years.clone();
    for (c, close) in source.iter_mut().zip([110., 130., 150.]) {
        c.close = close;
    }
    let beta = benchmark_indicator_series(&source, &years, 2, false);
    assert!(beta[0].is_nan() && beta[1].is_nan());
    let expected = spec["expected_beta"][2].as_f64().unwrap();
    assert!((beta[2] - expected).abs() <= 1e-9 + 1e-9 * expected.abs());
    for (market, target) in [
        (RuntimeBenchmarkMarket::Kospi, "kospi"),
        (RuntimeBenchmarkMarket::Kosdaq, "kosdaq"),
        (RuntimeBenchmarkMarket::Us, "spx"),
    ] {
        assert_eq!(
            resolve_runtime_benchmark_target("auto", market).unwrap(),
            target
        );
        assert_eq!(
            resolve_runtime_benchmark_target(target, market).unwrap(),
            target
        );
    }
    assert!(
        resolve_runtime_benchmark_target("ndx", RuntimeBenchmarkMarket::Us)
            .unwrap_err()
            .starts_with("SERIES_TARGET_UNSUPPORTED")
    );
    save("rust-f14.json", json!({"years":actual,"beta":beta}));
}
