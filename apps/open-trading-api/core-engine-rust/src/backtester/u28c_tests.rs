//! U28-C synthetic loader → graph/portfolio counterexamples. No provider I/O.
use super::*;
use crate::backtester::{build_graph_series, run_with_series};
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
        std::fs::create_dir_all(&root).unwrap();
        Self(root)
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
    fn confirmed_krx_daily(&self, bars: &[Candle]) {
        self.bars("candle-store/krx/D/005930.csv", bars);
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
    req.end_date = "2026-09-13".into();
    let loaded = load_candle_map(f.root(), &req).await.unwrap();
    let candles = &loaded.candles_by_symbol["005930"];
    assert_eq!(candles[0].ts, at("2026-09-13T16:00:00Z").timestamp());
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
    assert!(buy.time.starts_with("2026-09-13"), "{}", buy.time);
    assert_eq!(std::fs::read(f.0.join(path)).unwrap(), original);
    assert_eq!(read_candles_parquet(&cache).unwrap(), raw);
}

#[test]
fn u28c_aux_index_benchmark_graph_waits_for_settlement() {
    let f = Fixture::new();
    let settlement = at("2026-09-13T16:00:00Z").timestamp();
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
        let req = request("1m", "2026-09-14");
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
        assert_eq!(buys[0].time, "2026-09-14T01:00:00+09:00");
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
        let mut req = request("1w", "2026-09-13");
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
        let expected = settlement;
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
fn degate_period_clock_exposes_month_close_at_last_date_without_calendar() {
    let raw = vec![bar(ts("20261101"), 120.)];
    let end = at("2026-11-30T21:00:00Z");
    assert!(period_visibility(end - chrono::Duration::seconds(1), "us", "1mo",
        raw.clone(), i64::MAX).unwrap().is_empty());
    let rows = period_visibility(end, "us", "1mo", raw, i64::MAX).unwrap();
    assert_eq!(rows, vec![bar(end.timestamp(), 120.)]);
    let kr = at("2026-11-30T16:00:00Z");
    assert!(period_visibility(kr - chrono::Duration::seconds(1), "krx", "1mo",
        vec![bar(ts("20261101"), 120.)], i64::MAX).unwrap().is_empty());
    let rows = period_visibility(kr, "krx", "1mo", vec![bar(ts("20261101"), 120.)],
        i64::MAX).unwrap();
    assert_eq!(rows, vec![bar(kr.timestamp(), 120.)]);
    assert_eq!(domestic_visibility_label("1mo", rows[0].ts), ts("20261101"));
}

#[test]
fn degate_period_clock_week_and_year_boundaries_and_us_labels_stay_unchanged() {
    // Week 2026-11-02..11-08 and year 2026 become visible at their last date's
    // close: domestic UTC 16:00, US ET 16:00 (EST, UTC 21:00); never earlier.
    for (tf, label, kr_end, us_end) in [
        ("1w", "20261102", "2026-11-08T16:00:00Z", "2026-11-08T21:00:00Z"),
        ("1y", "20260101", "2026-12-31T16:00:00Z", "2026-12-31T21:00:00Z"),
    ] {
        let raw = vec![bar(ts(label), 120.)];
        let kr = at(kr_end);
        assert!(period_visibility(kr - chrono::Duration::seconds(1), "krx", tf, raw.clone(),
            i64::MAX).unwrap().is_empty(), "{tf}");
        let rows = period_visibility(kr, "krx", tf, raw.clone(), i64::MAX).unwrap();
        assert_eq!(rows, vec![bar(kr.timestamp(), 120.)], "{tf}");
        assert_eq!(domestic_visibility_label(tf, rows[0].ts), ts(label));
        let us_close = at(us_end);
        assert!(period_visibility(us_close - chrono::Duration::seconds(1), "us", tf, raw.clone(),
            i64::MAX).unwrap().is_empty(), "{tf}");
        let us = period_visibility(us_close, "us", tf, raw, i64::MAX).unwrap();
        assert_eq!(us, vec![bar(us_close.timestamp(), 120.)], "{tf}");
    }
    // The physical US week keeps its provider label. Replay uses the period's close.
    let f = Fixture::new();
    let friday = vec![bar(ts("20260911"), 200.)];
    f.bars("candle-store/us/W/AAPL.csv", &friday);
    let loader = ProvenHistoricalLoader::capture(f.root(), &request("1w", "2026-09-14"), &crate::historical_reader::HistoricalCandleCache::new()).unwrap();
    let stored = crate::candle_csv::read(&f.0.join("candle-store/us/W/AAPL.csv")).unwrap();
    assert_eq!(stored.into_iter().map(|row| row.candle).collect::<Vec<_>>(), friday);
    assert_eq!(loader.us(f.root(), "AAPL", "W", None, None).unwrap(),
        vec![bar(at("2026-09-13T20:00:00Z").timestamp(), 200.)]);
    let daily = vec![bar(ts("20260910"), 110.)];
    f.bars("candle-store/us/D/AAPL.csv", &daily);
    assert_eq!(loader.us(f.root(), "AAPL", "D", None, None).unwrap(), daily);
    assert_eq!(loader.period_visibility("us", "1d", daily.clone()).unwrap(), daily);
    assert_eq!(loader.period_visibility("krx", "1d", friday.clone()).unwrap(), friday);
}

#[test]
fn krus2_period_store_adapters_keep_exact_period_and_missing_proof_boundary() {
    let f = Fixture::new();
    let loader = ProvenHistoricalLoader::capture(f.root(), &request("1w", "2026-09-14"), &crate::historical_reader::HistoricalCandleCache::new()).unwrap();
    for (timeframe, period, labels) in [
        ("1d", "D", ["20250827", "20250828"]),
        ("1w", "W", ["20250827", "20250828"]),
        ("1mo", "M", ["20250827", "20250828"]),
        ("1y", "Y", ["20250827", "20250828"]),
    ] {
        let rows = vec![bar(ts(labels[0]), 100.), bar(ts(labels[1]), 200.)];
        f.bars(&format!("candle-store/krx/{period}/005930.csv"), &rows);
        f.bars(&format!("candle-store/us/{period}/AAPL.csv"), &rows);
        let kr = crate::candle_store::read_for_timeframe(f.root(), "krx", "005930", timeframe);
        let us = crate::us_candle_store::read_for_timeframe(f.root(), "AAPL", timeframe, None, None);
        assert_eq!(kr, us, "{timeframe}");
        assert_eq!(kr, if period == "D" { rows } else { vec![rows[1]] });
        // The US replay read preserves OHLCV and places W/M/Y on the C1 clock.
        let expected: Vec<_> = us.into_iter().map(|mut candle| {
            if period != "D" {
                candle.ts = crate::backtester::period_available_at(candle.ts, period, true).unwrap();
            }
            candle
        }).collect();
        assert_eq!(loader.us(f.root(), "AAPL", period, None, None).unwrap(), expected);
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
    let req = request("1w", "2026-09-13");
    let loaded = load_candle_map(f.root(), &req).await.unwrap();
    assert_eq!(loaded.candles_by_symbol["005930"].len(), 1);
    println!("RVC-B1a: success, rows=1 (2010 row outside warmup)");
    f.bars(
        "candle-store/krx/W/005930.csv",
        &[
            bar(ts("20260824"), 100.),
            bar(ts("20260831"), 100.),
            bar(ts("20260907"), 200.),
        ],
    );
    let condition = crate::dsl::parse_condition("sma(2) > 0", crate::dsl::Logic::And).unwrap();
    let requirements = preparation::strategy_requirements("1w", [Some(&condition)], None).unwrap();
    let loaded = load_candle_map_with_requirements(f.root(), &req, &requirements).await.unwrap();
    let candles = &loaded.candles_by_symbol["005930"];
    assert_eq!(candles.len(), 3);
    assert_eq!(candles[0].ts, at("2026-08-30T16:00:00Z").timestamp());
    f.confirmed_krx_daily(
        &[
            bar(ts("20260910"), 50.),
            bar(ts("20260911"), 50.),
            bar(ts("20260914"), 50.),
        ],
    );
    let cache = crate::historical_reader::HistoricalCandleCache::new();
    let daily_req = request("1d", "2026-09-14");
    let mut graph = plan("self");
    graph.nodes.insert("sma".into(), RuntimeGraphNode {
        id: "sma".into(), kind: "indicator".into(), title: "sma".into(),
        data: json!({"indicator_id":"sma","alias":"trend","params":{"period":2},
            "series_target":"self","series_timeframe":"1w"}).as_object().unwrap().clone(),
    });
    let data = crate::backtester::build_graph_series(
        &cache,
        f.root(),
        &daily_req,
        &graph,
        &HashMap::new(),
    )
    .unwrap();
    assert_eq!(
        data.context_by_symbol["005930"].series[&RuntimeSeriesRef::new("self", "1w")],
        *candles
    );
    println!("RVC-B1b: success, base rows=3, daily+weekly auxiliary rows=3");
}

#[test]
fn degate_daily_graph_sees_month_on_last_date_close_without_calendar() {
    let f = Fixture::new();
    f.bars("candle-store/us/D/AAPL.csv", &[bar(ts("20251031"), 50.)]);
    f.bars("candle-store/us/M/AAPL.csv", &[bar(ts("20251001"),120.), bar(ts("20251101"),999.)]);
    let mut p = plan("self");
    p.nodes.get_mut("gate").unwrap().data.insert("left_series_timeframe".into(), json!("1mo"));
    let req = RunRequest { market:"us".into(), session:Some("regular".into()), symbols:vec!["AAPL".into()],
        start_date:"2025-10-31".into(), end_date:"2025-10-31".into(), interval:"1d".into(),
        initial_capital:10000., ..Default::default() };
    let data = crate::backtester::build_graph_series(&crate::historical_reader::HistoricalCandleCache::new(),
        f.root(), &req, &p, &HashMap::new()).unwrap();
    let close = at("2025-10-31T20:00:00Z").timestamp();
    assert_eq!(data.base_by_symbol["AAPL"][0].ts, close);
    let operand = &data.context_by_symbol["AAPL"].series[&RuntimeSeriesRef::new("self","1mo")];
    assert_eq!(operand, &vec![bar(close,120.)]);
    let result = crate::backtester::run_with_series(&req,&data.base_by_symbol,None,None,Some(&p),None,&data.context_by_symbol).unwrap();
    assert_eq!(result.trades.iter().filter(|t| t.direction == "Buy").count(),1);
    assert_eq!(result.trades[0].time,"2025-10-31");
    assert!(!f.0.join("shared/market-calendar/market-ledger.json").exists());
}

#[test]
fn c2_loader_builds_day_forming_from_stored_minutes_without_calendar() {
    let f = Fixture::new();
    let d10 = at("2026-09-10T00:00:00Z").timestamp();
    let m = |i: i64, o: f64, h: f64, l: f64, c: f64, v: f64| Candle::new(d10 + 60 * i, o, h, l, c, v);
    let minutes = [m(0, 100., 105., 99., 102., 3.), m(1, 102., 110., 101., 108., 2.), m(2, 108., 109., 90., 95., 4.)];
    f.bars("candle-store/krx/1m/005930.csv", &minutes);
    f.confirmed_krx_daily(&[bar(ts("20260909"), 90.), bar(ts("20260910"), 120.)]);
    let node = |id: &str, kind: &str, data: serde_json::Value| RuntimeGraphNode {
        id: id.into(), kind: kind.into(), title: id.into(), data: data.as_object().unwrap().clone(),
    };
    let plan = build_plan(
        "bar_close".into(), Default::default(), Default::default(), Default::default(),
        vec![
            node("trigger", "trigger", json!({"trigger":"bar_close"})),
            node("gate", "condition", json!({"mode":"condition", "operator":"greater_than",
                "candle_reference":"forming", "series_target":"self", "series_timeframe":"1d",
                "left_type":"price", "left_price_field":"close", "left_series_target":"self",
                "left_series_timeframe":"1d", "right_type":"value", "right_value":100})),
            node("buy", "action", json!({"action":"buy"})),
        ],
        vec![
            RuntimeGraphEdge { source: "trigger".into(), target: "gate".into(), branch: None },
            RuntimeGraphEdge { source: "gate".into(), target: "buy".into(), branch: Some("true".into()) },
        ],
    ).unwrap();
    let mut req = request("1m", "2026-09-10");
    req.start_date = "2026-09-10".into();
    let data = crate::backtester::build_graph_series(
        &crate::historical_reader::HistoricalCandleCache::new(), f.root(), &req, &plan, &HashMap::new(),
    ).unwrap();
    let forming = &data.context_by_symbol["005930"].forming[&RuntimeSeriesRef::new("self", "1d")];
    let base_ts: Vec<_> = data.base_by_symbol["005930"].iter().map(|c| c.ts).collect();
    assert_eq!(base_ts, minutes.iter().map(|c| c.ts).collect::<Vec<_>>());
    assert_eq!(forming, &vec![
        m(0, 100., 105., 99., 102., 3.),
        m(1, 100., 110., 99., 108., 5.),
        m(2, 100., 110., 90., 95., 9.), // the 120 final daily close is never used
    ]);
    // 09:01 forming close 108 > 100 enters, 09:00 (102) also > 100; the run
    // completes without any calendar ledger and without a "no data" notice.
    let result = crate::backtester::run_with_series(
        &req, &data.base_by_symbol, None, None, Some(&plan), None, &data.context_by_symbol,
    ).unwrap();
    assert!(result.trades.iter().any(|t| t.direction == "Buy"));
    assert!(!result.data_warnings.iter().any(|w| w.contains("forming 자료 없음")));
}

fn c2_fix_forming_plan() -> RuntimeGraphPlan {
    let mut p = plan("self");
    let n = p.nodes.get_mut("gate").unwrap();
    for k in ["series_timeframe", "left_series_timeframe"] {
        n.data.insert(k.into(), json!("1d"));
    }
    n.data.insert("series_target".into(), json!("self"));
    n.data.insert("candle_reference".into(), json!("forming"));
    p
}
#[test]
fn c2_fix_forming_missing_upper_store_must_not_abort() {
    let f = Fixture::new();
    let t = at("2026-09-10T00:01:00Z").timestamp();
    f.bars("candle-store/krx/1m/005930.csv", &[bar(t, 110.)]);
    let mut req = request("1m", "2026-09-10");
    req.start_date = "2026-09-10".into();
    let data = crate::backtester::build_graph_series(
        &crate::historical_reader::HistoricalCandleCache::new(),
        f.root(),
        &req,
        &c2_fix_forming_plan(),
        &HashMap::new(),
    );
    let data = data.unwrap_or_else(|e| panic!("stored lower row suffices for forming: {e}"));
    assert_eq!(
        data.context_by_symbol["005930"].forming[&RuntimeSeriesRef::new("self", "1d")],
        vec![bar(t, 110.)]
    );
    let result = run_with_series(
        &req,
        &data.base_by_symbol,
        None,
        None,
        Some(&c2_fix_forming_plan()),
        None,
        &data.context_by_symbol,
    )
    .unwrap();
    assert_eq!(
        result
            .trades
            .iter()
            .filter(|t| t.direction == "Buy")
            .count(),
        1
    );
}

#[test]
fn c2_fix_closed_consumer_still_requires_upper_store() {
    let f = Fixture::new();
    f.bars(
        "candle-store/krx/1m/005930.csv",
        &[bar(at("2026-09-10T00:01:00Z").timestamp(), 110.)],
    );
    let mut p = c2_fix_forming_plan();
    let mut closed = p.nodes["gate"].clone();
    closed.id = "closed".into();
    closed
        .data
        .insert("candle_reference".into(), json!("last_closed"));
    p.nodes.insert(closed.id.clone(), closed);
    let req = request("1m", "2026-09-10");
    let error = build_graph_series(
        &crate::historical_reader::HistoricalCandleCache::new(),
        f.root(),
        &req,
        &p,
        &HashMap::new(),
    )
    .err()
    .unwrap();
    assert!(
        error.starts_with("historical_data_unavailable:")
            && error.contains("backfill request rejected"),
        "{error}"
    );
}

#[test]
fn c2_fix_missing_lower_rows_compare_false_and_emit_notice() {
    let f = Fixture::new();
    f.bars(
        "candle-store/krx/1m/005930.csv",
        &[bar(at("2026-09-10T00:01:00Z").timestamp(), 110.)],
    );
    let mut p = c2_fix_forming_plan();
    let n = p.nodes.get_mut("gate").unwrap();
    for k in ["series_target", "left_series_target"] {
        n.data.insert(k.into(), json!("000660"));
    }
    // Missing is false even for != 100; it is never the self close 110.
    n.data.insert("operator".into(), json!("not_equal"));
    let req = request("1m", "2026-09-10");
    let data = build_graph_series(
        &crate::historical_reader::HistoricalCandleCache::new(),
        f.root(),
        &req,
        &p,
        &HashMap::new(),
    )
    .unwrap();
    assert!(
        data.context_by_symbol["005930"].forming[&RuntimeSeriesRef::new("000660", "1d")].is_empty()
    );
    let result = run_with_series(
        &req,
        &data.base_by_symbol,
        None,
        None,
        Some(&p),
        None,
        &data.context_by_symbol,
    )
    .unwrap();
    assert_eq!(
        result
            .trades
            .iter()
            .filter(|t| t.direction == "Buy")
            .count(),
        0
    );
    assert_eq!(
        result
            .data_warnings
            .iter()
            .filter(|w| w.starts_with("forming 자료 없음 1회"))
            .count(),
        1,
        "{:?}",
        result.data_warnings
    );
}

#[test]
fn c2_fix_forming_at_period_close_keeps_lower_aggregate_instead_of_final() {
    let f = Fixture::new();
    f.bars("candle-store/us/D/AAPL.csv", &[bar(ts("20260930"), 95.)]);
    f.bars("candle-store/us/M/AAPL.csv", &[bar(ts("20260901"), 120.)]);
    let req = RunRequest {
        market: "us".into(),
        session: Some("regular".into()),
        symbols: vec!["AAPL".into()],
        start_date: "2026-09-30".into(),
        end_date: "2026-09-30".into(),
        interval: "1d".into(),
        initial_capital: 100000.,
        ..Default::default()
    };
    let mut p = c2_fix_forming_plan();
    for k in ["series_timeframe", "left_series_timeframe"] {
        p.nodes
            .get_mut("gate")
            .unwrap()
            .data
            .insert(k.into(), json!("1mo"));
    }
    let data = build_graph_series(
        &crate::historical_reader::HistoricalCandleCache::new(),
        f.root(),
        &req,
        &p,
        &HashMap::new(),
    )
    .unwrap();
    let end = at("2026-09-30T20:00:00Z").timestamp();
    let ctx = &data.context_by_symbol["AAPL"];
    assert_eq!(data.base_by_symbol["AAPL"], vec![bar(end, 95.)]);
    assert_eq!(
        ctx.forming[&RuntimeSeriesRef::new("self", "1mo")],
        vec![bar(end, 95.)]
    );
    assert_eq!(
        ctx.series[&RuntimeSeriesRef::new("self", "1mo")],
        vec![bar(end, 120.)]
    );
    let forming = run_with_series(
        &req,
        &data.base_by_symbol,
        None,
        None,
        Some(&p),
        None,
        &data.context_by_symbol,
    )
    .unwrap();
    assert_eq!(
        forming
            .trades
            .iter()
            .filter(|t| t.direction == "Buy")
            .count(),
        0
    );
    assert!(!forming
        .data_warnings
        .iter()
        .any(|w| w.contains("forming 자료 없음")));
    p.nodes
        .get_mut("gate")
        .unwrap()
        .data
        .insert("candle_reference".into(), json!("last_closed"));
    let closed = run_with_series(
        &req,
        &data.base_by_symbol,
        None,
        None,
        Some(&p),
        None,
        &data.context_by_symbol,
    )
    .unwrap();
    assert_eq!(
        closed
            .trades
            .iter()
            .filter(|t| t.direction == "Buy")
            .count(),
        1
    );
}


#[test]
fn w4_intraday_forming_peer_uses_stored_clock_and_missing_only_warns() {
    for (market, venue, symbol, peer, start) in [
        ("kr", "krx", "005930", "000660", "2026-09-10T00:01:00Z"),
        ("us", "us", "AAPL", "MSFT", "2026-09-10T13:30:00Z"),
    ] {
        let f = Fixture::new();
        let t = at(start).timestamp();
        f.bars(&format!("candle-store/{venue}/1m/{symbol}.csv"), &[bar(t,110.),bar(t+120,111.)]);
        let lower = format!("candle-store/{venue}/1m/{peer}.csv");
        f.bars(&lower,&[bar(t,90.),bar(t+120,150.),bar(t+180,999.)]);
        let mut p = c2_fix_forming_plan();
        let n = p.nodes.get_mut("gate").unwrap();
        for k in ["series_timeframe","left_series_timeframe"] { n.data.insert(k.into(),json!("60m")); }
        for k in ["series_target","left_series_target"] { n.data.insert(k.into(),json!(peer)); }
        let req = RunRequest { market:market.into(), venue:Some(venue.into()), session:Some("regular".into()),
            symbols:vec![symbol.into()],start_date:"2026-09-10".into(),end_date:"2026-09-10".into(),interval:"1m".into(),
            krx_instruments:crate::backtester::krx_tick::fixture_instruments(),initial_capital:100000.,..Default::default() };
        let load = || build_graph_series(&crate::historical_reader::HistoricalCandleCache::new(),f.root(),&req,&p,&HashMap::new()).unwrap();
        let data = load();
        let forming = &data.context_by_symbol[symbol].forming[&RuntimeSeriesRef::new(peer,"60m")];
        assert_eq!(forming,&vec![bar(t,90.),Candle::new(t+120,90.,150.,90.,150.,20000.)]);
        let run = |data: &crate::backtester::series_loader::GraphSeriesData| run_with_series(&req,&data.base_by_symbol,None,None,Some(&p),None,&data.context_by_symbol).unwrap();
        let result = run(&data);
        assert_eq!(result.trades.iter().filter(|t|t.direction == "Buy").count(),1);
        assert!(result.data_warnings.iter().all(|w|!w.contains("forming 자료 없음")));
        std::fs::remove_file(f.0.join(lower)).unwrap();
        let absent = load();
        assert!(absent.context_by_symbol[symbol].forming[&RuntimeSeriesRef::new(peer,"60m")].is_empty());
        let result = run(&absent);
        assert!(result.trades.is_empty());
        assert!(result.data_warnings.iter().any(|w|w == "forming 자료 없음 2회: 진행 중인 기간봉을 만들 하위 주기 저장 자료가 없어 해당 조건을 값 없이 평가했습니다."));
    }
}


#[test]
fn w4c_forming_uses_native_phase_or_lower_rows_without_closed_fallback() {
    for day in ["2024-03-06","2024-07-01"] { // EST, EDT
        for minutes in [60,120] {
            for native in [true,false] {
                if minutes == 120 && !native { continue; } // existing backing policy: native required
                let f = Fixture::new();
                let zone = chrono_tz::America::New_York;
                let date = chrono::NaiveDate::parse_from_str(day,"%Y-%m-%d").unwrap();
                let start = chrono::TimeZone::from_local_datetime(&zone,&date.and_hms_opt(9,30,0).unwrap()).unwrap().timestamp();
                let checkpoint = start + if minutes == 60 {1800} else {5400};
                let width = i64::from(minutes)*60;
                f.bars("candle-store/us/1m/AAPL.csv",&[bar(start-900,777.),Candle::new(start,10.,12.,9.,11.,2.),Candle::new(checkpoint,11.,15.,10.,14.,3.)]);
                if native {
                    let prior = date - chrono::Duration::days(if chrono::Datelike::month(&date) == 3 {1} else {3});
                    let prior_start = chrono::TimeZone::from_local_datetime(&zone,&prior.and_hms_opt(9,30,0).unwrap()).unwrap().timestamp();
                    f.bars(&format!("candle-store/us/{minutes}m/AAPL.csv"),&[bar(prior_start,900.),bar(start,900.),bar(start+width,999.)]);
                }
                let mut req = request("1m",day); req.start_date=day.into(); req.market="us".into();req.session=Some("regular".into());req.symbols=vec!["AAPL".into()];
                let mut p = c2_fix_forming_plan();
                for key in ["series_timeframe","left_series_timeframe"] {p.nodes.get_mut("gate").unwrap().data.insert(key.into(),json!(format!("{minutes}m")));}
                let data = build_graph_series(&crate::historical_reader::HistoricalCandleCache::new(),f.root(),&req,&p,&HashMap::new()).unwrap();
                let key = RuntimeSeriesRef::new("self",format!("{minutes}m"));
                let context = &data.context_by_symbol["AAPL"];
                let formed = context.forming[&key].iter().find(|bar| bar.ts == checkpoint).unwrap();
                assert_eq!((formed.open,formed.high,formed.low,formed.close,formed.volume),if native {(10.,15.,9.,14.,5.)} else {(11.,15.,10.,14.,3.)},"{day} {minutes} native={native}");
                let closed = &context.series[&key];
                if native {
                    assert!(closed.iter().any(|row| row.ts == start + width));
                } else {
                    assert!(closed.is_empty());
                }
                assert_eq!(formed.ts,checkpoint);
            }
        }
    }
}


#[test]
fn uncover_d1_closed_peer_absence_is_seen_by_preloader_before_runtime() {
    let f=Fixture::new();let t=at("2026-09-10T13:30:00Z").timestamp();
    let path="candle-store/us/1m/AAPL.csv";
    f.bars(path,&[bar(t,110.),bar(t+120,111.)]);
    let original=std::fs::read(f.0.join(path)).unwrap();
    let mut plan=c2_fix_forming_plan();let node=plan.nodes.get_mut("gate").unwrap();
    node.data.insert("candle_reference".into(),json!("last_closed"));
    for key in ["series_target","left_series_target"] {node.data.insert(key.into(),json!("MSFT"));}
    for key in ["series_timeframe","left_series_timeframe"] {node.data.insert(key.into(),json!("60m"));}
    let req=RunRequest{market:"us".into(),session:Some("regular".into()),symbols:vec!["AAPL".into()],start_date:"2026-09-10".into(),end_date:"2026-09-10".into(),interval:"1m".into(),..Default::default()};
    let failure=build_graph_series(&crate::historical_reader::HistoricalCandleCache::new(),f.root(),&req,&plan,&HashMap::new()).err().expect("closed peer must be reported absent at preload");
    assert!(failure.contains("historical_data_unavailable"),"{failure}");
    assert_eq!(std::fs::read(f.0.join(path)).unwrap(),original);
}


#[test]
fn uncover_d2_forming_final_and_lower_read_errors_are_not_empty_inputs() {
    for damaged in ["60m","1m"] {
        let f=Fixture::new();let t=at("2026-09-10T13:30:00Z").timestamp();
        f.bars("candle-store/us/1m/AAPL.csv",&[bar(t,110.),bar(t+120,111.)]);
        f.bars("candle-store/us/60m/MSFT.csv",&[bar(t,100.)]);
        f.bars("candle-store/us/1m/MSFT.csv",&[bar(t,90.),bar(t+120,150.)]);
        let mut plan=c2_fix_forming_plan();let node=plan.nodes.get_mut("gate").unwrap();
        for key in ["series_target","left_series_target"] {node.data.insert(key.into(),json!("MSFT"));}
        for key in ["series_timeframe","left_series_timeframe"] {node.data.insert(key.into(),json!("60m"));}
        let req=RunRequest{market:"us".into(),session:Some("regular".into()),symbols:vec!["AAPL".into()],
            start_date:"2026-09-10".into(),end_date:"2026-09-10".into(),interval:"1m".into(),..Default::default()};
        let read=|| build_graph_series(&crate::historical_reader::HistoricalCandleCache::new(),f.root(),&req,&plan,&HashMap::new());
        let normal=read().unwrap();
        assert_eq!(normal.context_by_symbol["AAPL"].forming[&RuntimeSeriesRef::new("MSFT","60m")].len(),2);
        let path=format!("candle-store/us/{damaged}/MSFT.csv");f.write(&path,"broken,row\n");
        let failure=read().err().expect("read error cannot become an empty forming series");
        assert!(failure.contains("invalid candle-store"),"{failure}");
        assert_eq!(std::fs::read_to_string(f.0.join(path)).unwrap(),"broken,row\n");
    }
}

#[test]
fn uncover_review_benchmark_read_failure_stops_execution_but_absence_only_marks_the_node() {
    for missing in [true, false] {
        let f = Fixture::new();
        let rows = vec![bar(ts("20260824"), 50.), bar(ts("20260831"), 100.), bar(ts("20260907"), 200.)];
        f.bars("candle-store/krx/W/005930.csv", &rows);
        f.write("shared/catalog/kr/symbols.json", r#"[{"code":"005930","name":"fixture","market":"KOSPI","security_group":"01","etf_gubun":"0","is_spac":false}]"#);
        let mut graph = plan("self");
        graph.nodes.insert("beta".into(), RuntimeGraphNode {
            id:"beta".into(),kind:"indicator".into(),title:"beta".into(),
            data:json!({"alias":"beta","indicator_id":"beta","params":{"period":2},
                "series_target":"self","series_timeframe":"1w"}).as_object().unwrap().clone(),
        });
        let benchmark = f.0.join("candle-store/index/krx/W/001.csv");
        if !missing { std::fs::create_dir_all(&benchmark).unwrap(); }
        let request = request("1w", "2026-09-13");
        let cache = crate::historical_reader::HistoricalCandleCache::new();
        let prepared = build_graph_series(&cache, f.root(), &request, &graph, &HashMap::new());
        if missing {
            let data = prepared.expect("a genuinely absent benchmark leaves only its node unavailable");
            let context = &data.context_by_symbol["005930"];
            assert!(!context.benchmarks.contains_key("beta"));
            let reason = &context.benchmark_errors["beta"];
            assert!(reason.contains("SERIES_INPUT_UNAVAILABLE") && reason.contains("0/3"), "{reason}");
            let result = run_with_series(&request, &data.base_by_symbol, None, None, Some(&graph), None,
                &data.context_by_symbol).expect("absence must not stop unrelated conditions");
            assert_eq!(result.assumptions.symbols, vec!["005930"]);
        } else {
            let error = match prepared { Err(error) => error, Ok(_) => panic!("benchmark read I/O failure was downgraded to node unavailability") };
            assert!(error.contains("001.csv"), "read error lost its source: {error}");
            assert!(!error.contains("SERIES_INPUT_UNAVAILABLE"), "read I/O was relabelled absence: {error}");
            assert!(benchmark.is_dir(), "read failure must not rewrite the input");
        }
    }
}
