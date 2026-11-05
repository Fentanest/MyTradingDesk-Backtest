//! U28-C synthetic loader → graph/portfolio counterexamples. No provider I/O.
use super::*;
use crate::candle_expectations::{
    tests::{engine, period_calendar},
    CalendarState,
};
use crate::graph_runtime::model::{
    build_plan, RuntimeGraphEdge, RuntimeGraphNode, RuntimeGraphPlan, RuntimeSeriesRef,
};
use serde_json::json;

fn date(s: &str) -> chrono::NaiveDate {
    chrono::NaiveDate::parse_from_str(s, "%Y%m%d").unwrap()
}
fn ts(s: &str) -> i64 {
    date(s).and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp()
}
fn at(s: &str) -> chrono::DateTime<chrono::Utc> {
    chrono::DateTime::parse_from_rfc3339(s)
        .unwrap()
        .with_timezone(&chrono::Utc)
}
fn bar(ts: i64, close: f64) -> Candle {
    Candle::new(ts, close, close, close, close, 10000.)
}

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("u28c-{}", crate::candle_wal::tx_id()));
        let calendar = period_calendar("20260824", "20260914");
        let f = Self(root);
        f.write(
            "shared/market-calendar/market-ledger.json",
            &serde_json::to_string(&json!({
                "schema_version": 2, "generated_at": "2026-09-14T12:00:00Z",
                "entries": calendar.0.values().collect::<Vec<_>>()
            }))
            .unwrap(),
        );
        f
    }
    fn root(&self) -> &str {
        self.0.to_str().unwrap()
    }
    fn write(&self, relative: &str, content: &str) {
        let path = self.0.join(relative);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, content).unwrap();
    }
    fn bars(&self, relative: &str, bars: &[Candle]) {
        self.write(
            relative,
            &bars
                .iter()
                .map(|c| crate::candle_csv::Row::legacy(*c).encode())
                .collect::<String>(),
        );
    }
    // F2: these graph fixtures exercise already-final input, including 9/14.
    // Supply the immutable reader evidence instead of bypassing its new gate.
    fn confirmed_krx_daily(&self, bars: &[Candle]) {
        use crate::candle_csv::{sha, Row};
        let coordinate = "candle-store/krx/D/005930.csv";
        let mut rows: Vec<_> = bars.iter().map(|c| {
            let mut row = Row::legacy(*c); row.source = "kis".into(); row.price_basis = "adjusted".into(); row
        }).collect();
        let hashes: Vec<_> = rows.iter().map(Row::content_hash).collect();
        let proof = crate::candle_provenance::Proof { schema_version: 3, coordinate: coordinate.into(),
            source: "kis".into(), price_basis: "adjusted".into(), provider_proofs: vec![],
            krx_finality: Some(hashes.iter().map(|h| (h.clone(), true)).collect()), row_content_hashes: hashes };
        let bytes = serde_json::to_string(&proof).unwrap();
        let id = sha(bytes.as_bytes());
        self.write(&format!("candle-ingestion/row-proofs/{id}.json"), &bytes);
        for row in &mut rows { row.proof_id = id.clone(); row.seal(); }
        self.write(coordinate, &rows.iter().map(Row::encode).collect::<String>());
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).unwrap();
    }
}

fn request(interval: &str, end: &str) -> RunRequest {
    RunRequest {
            krx_instruments: crate::backtester::krx_tick::fixture_instruments(),
        symbols: vec!["005930".into()],
        start_date: "2026-09-07".into(),
        end_date: end.into(),
        interval: interval.into(),
        venue: Some("krx".into()),
        initial_capital: 100000.,
        ..Default::default()
    }
}

fn plan(target: &str) -> RuntimeGraphPlan {
    let node = |id: &str, kind: &str, data: serde_json::Value| RuntimeGraphNode {
        id: id.into(),
        kind: kind.into(),
        title: id.into(),
        data: data.as_object().unwrap().clone(),
    };
    build_plan(
        "bar_close".into(),
        Default::default(),
        Default::default(),
        Default::default(),
        vec![
            node("trigger", "trigger", json!({"trigger":"bar_close"})),
            node(
                "gate",
                "condition",
                json!({"mode":"condition", "operator":"greater_than",
            "left_type":"price", "left_price_field":"close", "left_series_target":target,
            "left_series_timeframe":"1w", "right_type":"value", "right_value":100}),
            ),
            node("buy", "action", json!({"action":"buy"})),
        ],
        vec![
            RuntimeGraphEdge {
                source: "trigger".into(),
                target: "gate".into(),
                branch: None,
            },
            RuntimeGraphEdge {
                source: "gate".into(),
                target: "buy".into(),
                branch: Some("true".into()),
            },
        ],
    )
    .unwrap()
}

#[tokio::test]
async fn u28c_weekly_loader_filters_before_end_and_rejects_old_parquet() {
    let f = Fixture::new();
    let raw = vec![bar(ts("20260907"), 200.)];
    let path = "candle-store/krx/W/005930.csv";
    f.bars(path, &raw);
    let original = std::fs::read(f.0.join(path)).unwrap();
    let mut req = request("1w", "2026-09-10");
    let cache = cache_file_path(
        f.root(),
        "005930",
        "kr_krx_weekly",
        &req.start_date,
        &req.end_date,
    );
    std::fs::create_dir_all(cache.parent().unwrap()).unwrap();
    write_candles_parquet(&cache, &raw).unwrap();
    let err = load_candle_map(f.root(), &req)
        .await
        .unwrap_err()
        .to_string();
    assert!(
        err.contains("domestic period parquet is not admissible"),
        "{err}"
    );
    req.end_date = "2026-09-11".into();
    let loaded = load_candle_map(f.root(), &req).await.unwrap();
    let candles = &loaded.candles_by_symbol["005930"];
    assert_eq!(candles[0].ts, at("2026-09-11T20:10:00+09:00").timestamp());
    assert_eq!(candles[0].close, 200.);
    let result = crate::backtester::run(
        &req,
        &loaded.candles_by_symbol,
        None,
        None,
        Some(&plan("self")),
        None,
    )
    .unwrap();
    let buy = result.trades.iter().find(|t| t.direction == "Buy").unwrap();
    assert!(buy.time.starts_with("2026-09-11"), "{}", buy.time);
    assert_eq!(std::fs::read(f.0.join(path)).unwrap(), original);
    assert_eq!(read_candles_parquet(&cache).unwrap(), raw);
}

#[test]
fn u28c_aux_index_benchmark_graph_waits_for_settlement() {
    // Isolate the required NXT reader revision from other concurrent tests.
    if std::env::var("U28C_NXT_FIXTURE").is_err() {
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "backtester::data_loader::u28c_tests::u28c_aux_index_benchmark_graph_waits_for_settlement", "--nocapture"])
            .env("U28C_NXT_FIXTURE", "1")
            .env("IMAGE_REVISION", "u28c-fixture")
            .output().unwrap();
        assert!(
            output.status.success(),
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        println!("{}", String::from_utf8_lossy(&output.stdout));
        return;
    }
    let f = Fixture::new();
    f.write("shared/market-calendar/nxt-cutover.json", &json!({
        "watermark":"20260914", "verified_at":"2026-09-14T12:00:00Z",
        "walk_ids":["u28c-fixture"], "schema_version":3,
        "candle_slot_contract_sha256":crate::calendar_contract::Contract::load().unwrap().sha256,
        "reader_revisions":{"rust":"u28c-fixture","go":"u28c-fixture"}
    }).to_string());
    let settlement = at("2026-09-11T20:10:00+09:00").timestamp();
    let raw = vec![
        bar(ts("20260824"), 50.),
        bar(ts("20260831"), 50.),
        bar(ts("20260907"), 200.),
    ];
    f.bars("candle-store/krx/W/005930.csv", &raw);
    f.bars("candle-store/index/krx/W/001.csv", &raw);
    f.bars(
        "candle-store/krx/1m/005930.csv",
        &[bar(settlement - 60, 50.), bar(settlement, 50.)],
    );
    f.confirmed_krx_daily(
        &[
            bar(ts("20260910"), 50.),
            bar(ts("20260911"), 50.),
            bar(ts("20260914"), 50.),
        ],
    );
    let cache = crate::historical_reader::HistoricalCandleCache::new();
    let indices = HashMap::from([(RuntimeSeriesRef::new("kospi", "1w"), raw.clone())]);
    for target in ["self", "kospi"] {
        let plan = plan(target);
        let req = request("1m", "2026-09-11");
        let data =
            crate::backtester::build_graph_series(&cache, f.root(), &req, &plan, &indices).unwrap();
        let aux = &data.context_by_symbol["005930"].series[&RuntimeSeriesRef::new(target, "1w")];
        assert_eq!(aux.last().unwrap().ts, settlement); // no second +16h shift
        let labels: Vec<_> = raw.iter().map(|c| c.ts).collect();
        let lean_clock = crate::backtester::domestic_auxiliary_timestamps(
            f.root(), "1w", &labels, &req.start_date, &req.end_date).unwrap();
        assert_eq!(lean_clock[&raw.last().unwrap().ts], settlement);
        let result = crate::backtester::run_with_series(
            &req,
            &data.base_by_symbol,
            None,
            None,
            Some(&plan),
            None,
            &data.context_by_symbol,
        )
        .unwrap();
        let buys: Vec<_> = result
            .trades
            .iter()
            .filter(|t| t.direction == "Buy")
            .collect();
        assert_eq!(buys.len(), 1);
        assert_eq!(buys[0].time, "2026-09-11T11:10:00");
        let daily_req = request("1d", "2026-09-14");
        let daily =
            crate::backtester::build_graph_series(&cache, f.root(), &daily_req, &plan, &indices)
                .unwrap();
        let result = crate::backtester::run_with_series(
            &daily_req,
            &daily.base_by_symbol,
            None,
            None,
            Some(&plan),
            None,
            &daily.context_by_symbol,
        )
        .unwrap();
        let buy = result.trades.iter().find(|t| t.direction == "Buy").unwrap();
        assert!(buy.time.starts_with("2026-09-14"), "{}", buy.time);
    }
    // Exercise the actual beta/alpha benchmark entry and refresh-label consumer.
    f.write(
        "shared/catalog/kr/symbols.json",
        r#"[{"code":"005930","name":"fixture","market":"KOSPI"}]"#,
    );
    let mut benchmark_plan = plan("kospi");
    benchmark_plan.nodes.insert("beta".into(), RuntimeGraphNode {
        id: "beta".into(), kind: "indicator".into(), title: "beta".into(),
        data: json!({"indicator_id":"beta", "params":{"period":2}, "series_target":"self", "series_timeframe":"1w"}).as_object().unwrap().clone(),
    });
    for venue in ["krx", "nxt", "unified"] {
        f.bars(&format!("candle-store/{venue}/W/005930.csv"), &raw);
        let mut req = request("1w", "2026-09-11");
        req.venue = Some(venue.into());
        let data = crate::backtester::build_graph_series(
            &cache,
            f.root(),
            &req,
            &benchmark_plan,
            &indices,
        )
        .unwrap();
        let stock = &data.base_by_symbol["005930"];
        let context = &data.context_by_symbol["005930"];
        let benchmark = &context.benchmarks["beta"].candles;
        let expected = if venue == "krx" {
            settlement
        } else {
            at("2026-09-11T20:30:00+09:00").timestamp()
        };
        assert_eq!(
            crate::graph_runtime::model::valid_benchmark_intersection_count(stock, benchmark),
            3,
            "{venue}"
        );
        assert_eq!(benchmark.last().unwrap().ts, expected);
        assert_eq!(stock.last().unwrap().ts, expected);
        assert_eq!(
            context.series[&RuntimeSeriesRef::new("kospi", "1w")]
                .last()
                .unwrap()
                .ts,
            expected
        );
        let requests =
            crate::graph_runtime::model::collect_runtime_benchmark_requests(&benchmark_plan, "1w");
        assert_eq!(
            crate::backtester::required_benchmark_through_ts(
                f.root(),
                &req,
                &benchmark_plan,
                "005930",
                &requests[0],
                &indices
            )
            .unwrap(),
            Some(ts("20260907"))
        );
        println!("B2 {venue}: intersections=3, paired_available_at={expected}");
    }
    assert_eq!(indices[&RuntimeSeriesRef::new("kospi", "1w")], raw);
}

#[test]
fn u28c_calendar_authority_forming_unknown_and_unchanged_us_week() {
    let mut calendar = period_calendar("20260101", "20261231");
    for s in ["20260911", "20261231"] {
        calendar
            .0
            .get_mut(&("kr".into(), "krx".into(), date(s)))
            .unwrap()
            .state = CalendarState::ConfirmedClosed;
    }
    let e = engine(calendar.clone());
    for (tf, label, expected) in [
        ("1w", "20260907", "2026-09-10T20:10:00+09:00"),
        ("1mo", "20261201", "2026-12-30T20:10:00+09:00"),
        ("1y", "20260101", "2026-12-30T20:10:00+09:00"),
    ] {
        let raw = vec![bar(ts(label), 200.)];
        let settled = at(expected);
        let before = period_visibility(
            &e,
            settled - chrono::Duration::seconds(1),
            "krx",
            tf,
            raw.clone(),
            (i64::MIN, i64::MAX),
        )
        .unwrap();
        assert!(before.is_empty());
        let after =
            period_visibility(&e, settled, "krx", tf, raw, (i64::MIN, i64::MAX)).unwrap();
        assert_eq!(after[0].ts, settled.timestamp());
    }
    calendar
        .0
        .remove(&("kr".into(), "krx".into(), date("20260909")));
    // The unknown-calendar input still exists; D1 replaces run failure with a
    // calendar-end availability bound, while the no-lookahead check remains.
    calendar
        .0
        .remove(&("kr".into(), "krx".into(), date("20261230")));
    let e = engine(calendar);
    for (tf, label, boundary) in [
        ("1w", "20260907", "2026-09-14T00:00:00+09:00"),
        ("1mo", "20261201", "2027-01-01T00:00:00+09:00"),
        ("1y", "20260101", "2027-01-01T00:00:00+09:00"),
    ] {
        let end = at(boundary);
        let raw = vec![bar(ts(label), 200.)];
        assert!(period_visibility(
            &e,
            end - chrono::Duration::seconds(1),
            "krx",
            tf,
            raw.clone(),
            (i64::MIN, i64::MAX)
        )
        .unwrap()
        .is_empty());
        let visible =
            period_visibility(&e, end, "krx", tf, raw, (i64::MIN, i64::MAX)).unwrap();
        assert_eq!(visible[0].ts, end.timestamp());
        assert_eq!(domestic_visibility_label(tf, visible[0].ts), ts(label));
    }
    let f = Fixture::new();
    let friday = vec![bar(ts("20260911"), 200.)];
    f.bars("candle-store/us/W/AAPL.csv", &friday);
    let loader = ProvenHistoricalLoader::capture(f.root(), &request("1w", "2026-09-14")).unwrap();
    assert_eq!(
        loader.us(f.root(), "AAPL", "W", None, None).unwrap(),
        friday
    );
    assert_eq!(
        loader
            .period_visibility("krx", "1d", friday.clone())
            .unwrap(),
        friday
    );
}

#[test]
fn krus2_period_store_adapters_keep_exact_period_and_missing_proof_boundary() {
    let f = Fixture::new();
    let loader = ProvenHistoricalLoader::capture(f.root(), &request("1w", "2026-09-14")).unwrap();
    for (timeframe, period, labels) in [
        ("1d", "D", ["20260827", "20260828"]),
        ("1w", "W", ["20260827", "20260828"]),
        ("1mo", "M", ["20260827", "20260828"]),
        ("1y", "Y", ["20260827", "20260828"]),
    ] {
        let rows = vec![bar(ts(labels[0]), 100.), bar(ts(labels[1]), 200.)];
        f.bars(&format!("candle-store/krx/{period}/005930.csv"), &rows);
        f.bars(&format!("candle-store/us/{period}/AAPL.csv"), &rows);
        let kr = crate::candle_store::read_for_timeframe(f.root(), "krx", "005930", timeframe);
        let us = crate::us_candle_store::read_for_timeframe(f.root(), "AAPL", timeframe, None, None);
        assert_eq!(kr, us, "{timeframe}");
        assert_eq!(kr, if period == "D" { rows } else { vec![rows[1]] });
        // Physical aliases preserve the US identity view, including M/Y.
        assert_eq!(loader.us(f.root(), "AAPL", period, None, None).unwrap(), us);
        std::fs::remove_file(f.0.join(format!("candle-store/krx/{period}/005930.csv"))).unwrap();
        std::fs::remove_file(f.0.join(format!("candle-store/us/{period}/AAPL.csv"))).unwrap();
        assert!(crate::candle_store::read_for_timeframe(f.root(), "krx", "005930", timeframe).is_empty());
        assert!(crate::us_candle_store::read_for_timeframe(f.root(), "AAPL", timeframe, None, None).is_empty());
        assert!(loader.domestic(f.root(), "krx", "005930", timeframe).is_err());
        assert!(loader.us(f.root(), "AAPL", timeframe, None, None).is_err());
    }
}

// Opus RVC-B1a/B1b inputs, retained as the two reported operational failures.
#[tokio::test]
async fn u28c_f1_old_row_outside_warmup_and_unverified_weekday_succeed() {
    let _ = tracing_subscriber::fmt().with_test_writer().try_init();
    let f = Fixture::new();
    f.bars(
        "candle-store/krx/W/005930.csv",
        &[bar(ts("20100104"), 100.), bar(ts("20260907"), 200.)],
    );
    let req = request("1w", "2026-09-11");
    let loaded = load_candle_map(f.root(), &req).await.unwrap();
    assert_eq!(loaded.candles_by_symbol["005930"].len(), 1);
    println!("RVC-B1a: success, rows=1 (2010 row outside warmup)");
    let mut calendar = period_calendar("20260824", "20260914");
    calendar
        .0
        .get_mut(&("kr".into(), "krx".into(), date("20260826")))
        .unwrap()
        .state = CalendarState::Unverified;
    f.write(
        "shared/market-calendar/market-ledger.json",
        &serde_json::to_string(&json!({
            "schema_version": 2, "generated_at": "2026-09-14T12:00:00Z",
            "entries": calendar.0.values().collect::<Vec<_>>()
        }))
        .unwrap(),
    );
    f.bars(
        "candle-store/krx/W/005930.csv",
        &[
            bar(ts("20260824"), 100.),
            bar(ts("20260831"), 100.),
            bar(ts("20260907"), 200.),
        ],
    );
    let loaded = load_candle_map(f.root(), &req).await.unwrap();
    let candles = &loaded.candles_by_symbol["005930"];
    assert_eq!(candles.len(), 3);
    assert_eq!(candles[0].ts, at("2026-08-31T00:00:00+09:00").timestamp());
    f.confirmed_krx_daily(
        &[
            bar(ts("20260910"), 50.),
            bar(ts("20260911"), 50.),
            bar(ts("20260914"), 50.),
        ],
    );
    let cache = crate::historical_reader::HistoricalCandleCache::new();
    let daily_req = request("1d", "2026-09-14");
    let data = crate::backtester::build_graph_series(
        &cache,
        f.root(),
        &daily_req,
        &plan("self"),
        &HashMap::new(),
    )
    .unwrap();
    assert_eq!(
        data.context_by_symbol["005930"].series[&RuntimeSeriesRef::new("self", "1w")],
        *candles
    );
    println!("RVC-B1b: success, base rows=3, daily+weekly auxiliary rows=3");
}
