//! Graph auxiliary equities use the request market, canonical evidence and clock.
use super::*;
use crate::candle::Candle;
use crate::graph_runtime::model::RuntimeSeriesRef;
use std::collections::HashMap;
use std::path::PathBuf;

pub(super) struct Fixture {
    root: PathBuf,
    _owner: Arc<crate::series_ledger_store::StoreHandle>,
}
impl Fixture {
    pub(super) fn new() -> Self {
        let root = std::env::temp_dir().join(format!("krus4-target-{}", crate::candle_wal::tx_id()));
        let owner = crate::series_ledger_store::test_owner(&root);
        let f = Self { root, _owner: owner };
        let calendar = crate::candle_expectations::tests::period_calendar("20260701", "20260703");
        f.write("shared/market-calendar/market-ledger.json", &json!({"schema_version":2,
            "generated_at":"2026-07-03T22:00:00Z", "entries":calendar.0.values().collect::<Vec<_>>()}).to_string());
        f.write("shared/provider-bad-rows/state.json", &json!({"schema_version":2,"revision":1,
            "approval_revision":0,"seed_migration":{"version":1,"seed_sha256":"0".repeat(64),"count":0},
            "items":{},"events":[],"recheck_progress":null}).to_string());
        f.write("shared/catalog/kr/symbols.json", r#"[{"code":"005930","name":"삼성전자","market":"KOSPI","security_group":"01","etf_gubun":"0","is_spac":false}]"#);
        f
    }
    pub(super) fn root(&self) -> &str { self.root.to_str().unwrap() }
    pub(super) fn write(&self, path: &str, text: &str) {
        let path = self.root.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    pub(super) fn bars(&self, market: &str, period: &str, symbol: &str, bars: &[Candle]) {
        self.write(&format!("candle-store/{market}/{period}/{symbol}.csv"),
            &bars.iter().map(|c| crate::candle_csv::Row::legacy(*c).encode()).collect::<String>());
    }
    pub(super) fn state(&self) -> Arc<EngineState> {
        Arc::new(crate::series_fetch::tests::n7f_test_state(&self.root, "http://127.0.0.1:9"))
    }
}
impl Drop for Fixture {
    fn drop(&mut self) { std::fs::remove_dir_all(&self.root).unwrap(); }
}
pub(super) fn day(date: &str) -> i64 {
    chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d").unwrap()
        .and_hms_opt(0,0,0).unwrap().and_utc().timestamp()
}
pub(super) fn bar(ts: i64, close: f64) -> Candle { Candle::new(ts, close, close, close, close, 1000.) }
fn document(target: &str) -> parser::KisStrategy {
    parser::parse_yaml_str(&serde_yaml::to_string(&json!({
        "version":"1.1", "metadata":{"name":"auxiliary equity"}, "strategy":{
            "id":"auxiliary_equity", "builder_mode":"stage_builder",
            "entry":{"logic":"AND","conditions":[{"indicator":"close","operator":"greater_than",
                "value":100,"series_target":target,"series_timeframe":"1d","candle_reference":"last_closed"}]},
            "exit":{"logic":"OR","conditions":[{"indicator":"close","operator":"less_than","value":0}]}
        }
    })).unwrap()).unwrap()
}
fn prepared(target: &str, market: &str, interval: &str) -> graph_runtime::model::RuntimeGraphPlan {
    prepare_risk_strategy(&document(target), &BTreeMap::new(), interval, &Default::default(), market)
        .unwrap().2.unwrap()
}
pub(super) fn request(market: &str, symbol: &str, interval: &str) -> backtester::RunRequest {
    backtester::RunRequest { market: market.into(), symbols: vec![symbol.into()],
        start_date:"2026-07-01".into(), end_date:"2026-07-02".into(), interval:interval.into(),
        venue:Some(if market == "us" { "us" } else { "krx" }.into()),
        session:Some(if market == "us" { "regular" } else { "J" }.into()),
        initial_capital:100000., ..Default::default() }
}

#[tokio::test]
async fn krus4_target_actual_rust_jobs_use_auxiliary_equity_in_both_markets() {
    for (market, store, symbol, target) in [("us","us","AAPL","QQQ"),("kr","krx","005930","000660")] {
        let f = Fixture::new();
        let primary = [bar(day("2026-07-01"), 50.), bar(day("2026-07-02"), 50.)];
        let auxiliary = [bar(day("2026-07-01"), 200.), bar(day("2026-07-02"), 200.)];
        f.bars(store, "D", symbol, &primary);
        f.bars(store, "D", target, &auxiliary);
        // The other market contains a contradictory operand; it must never be read.
        f.bars(if store == "us" { "krx" } else { "us" }, "D", target, &primary);
        let state = f.state();
        let req: BacktestRunRequest = serde_json::from_value(json!({
            "yaml_content":serde_yaml::to_string(&document(target)).unwrap(),"symbols":[symbol],
            "start_date":"2026-07-01","end_date":"2026-07-02","initial_capital":100000,
            "market":market,"session":if market == "us" {"regular"} else {"J"},
            "venue":store,"broker":"ls","interval":"1d","membership_mode":"warn"
        })).unwrap();
        let response = backtest_run(State(state.clone()), Json(req)).await.0;
        assert_eq!(response["success"], true, "{response}");
        let job = response["job_id"].as_str().unwrap();
        assert!(job.starts_with("bt-"), "actual Rust job: {response}");
        let status = tokio::time::timeout(std::time::Duration::from_secs(10), async {
            loop {
                let status = state.backtest_jobs.status(job).unwrap();
                if matches!(status.state.as_str(), "completed" | "failed") { break status; }
                tokio::task::yield_now().await;
            }
        }).await.unwrap();
        assert_eq!(status.state, "completed", "{status:?}");
        let result = state.backtest_jobs.result(job).unwrap();
        assert_eq!(result.assumptions.market, market);
        assert_eq!(result.trades.iter().filter(|t| t.direction == "Buy").count(), 1,
            "auxiliary close=200 buys; primary close=50 cannot: {:?}", result.trades);
        println!("{market}: Rust job {job} completed, {symbol}+{target}, buys=1");
    }
}

#[tokio::test]
async fn krus4_target_missing_auxiliary_store_is_reported_and_received_rows_need_no_proof_or_calendar() {
    let f = Fixture::new();
    let req = request("us", "AAPL", "1d");
    f.bars("us", "D", "AAPL", &[bar(day("2026-07-01"), 50.)]);
    // Even a same-named file in the other market cannot satisfy the request.
    f.bars("krx", "D", "QQQ", &[bar(day("2026-07-01"), 200.)]);
    let plan = prepared("QQQ", "us", "1d");
    let state = f.state();
    // A genuinely absent auxiliary store is reported as such.
    let missing = execute_backtest(&state, &req, None, None, Some(plan.clone())).unwrap_err();
    assert!(missing.starts_with("historical_data_unavailable:")
        && missing.contains("backfill request rejected"), "{missing}");
    // A received row is used as it is: no row proof and no calendar ledger needed.
    let buys = |result: &backtester::BacktestResult| result.trades.iter().filter(|t| t.direction == "Buy").count();
    let mut row = crate::candle_csv::Row::legacy(bar(day("2026-07-01"), 200.));
    row.source = "ls".into(); row.price_basis = "provider_official".into();
    row.proof_id = "a".repeat(64); row.seal();
    f.write("candle-store/us/D/QQQ.csv", &row.encode());
    let unproved = execute_backtest(&state, &req, None, None, Some(plan.clone())).unwrap();
    assert_eq!(buys(&unproved), 1, "auxiliary close=200 buys; primary close=50 cannot: {:?}", unproved.trades);
    std::fs::remove_file(f.root.join("shared/market-calendar/market-ledger.json")).unwrap();
    let no_calendar = execute_backtest(&state, &req, None, None, Some(plan)).unwrap();
    assert_eq!(buys(&no_calendar), 1, "{:?}", no_calendar.trades);
}

#[tokio::test]
async fn degate_unreadable_comparison_benchmark_only_drops_the_curve_with_a_notice() {
    let f = Fixture::new();
    let req = request("us", "AAPL", "1d");
    f.bars("us", "D", "AAPL", &[bar(day("2026-07-01"), 50.), bar(day("2026-07-02"), 50.)]);
    f.bars("us", "D", "QQQ", &[bar(day("2026-07-01"), 200.), bar(day("2026-07-02"), 200.)]);
    // The S&P 500 comparison index has a malformed (non-midnight) daily row: the curve cannot be built.
    f.bars("us", "D", "AAPL", &[bar(day("2026-07-01"), 50.), bar(day("2026-07-02"), 50.)]);
    let mut row = crate::candle_csv::Row::legacy(bar(day("2026-07-01") + 3600, 100.));
    row.source = "ls".into(); row.price_basis = "provider_official".into(); row.seal();
    f.write("candle-store/index/us/D/SPI@SPX.csv", &row.encode());
    let state = f.state();
    let result = execute_backtest(&state, &req, None, None, Some(prepared("QQQ", "us", "1d"))).unwrap();
    assert_eq!(result.trades.iter().filter(|t| t.direction == "Buy").count(), 1);
    assert!(result.benchmark_curve.is_none());
    assert!(result.data_warnings.iter().any(|w| w.contains("비교 곡선 없이 실행")), "{:?}", result.data_warnings);
    // No benchmark file at all: also runs, without a curve.
    std::fs::remove_file(f.root.join("candle-store/index/us/D/SPI@SPX.csv")).unwrap();
    let none = execute_backtest(&state, &req, None, None, Some(prepared("QQQ", "us", "1d"))).unwrap();
    assert_eq!(none.trades.iter().filter(|t| t.direction == "Buy").count(), 1);
    assert!(none.benchmark_curve.is_none());
    assert_eq!(none.data_warnings.iter().filter(|w|w.contains("비교 곡선 없이 실행")).count(),1,"{:?}",none.data_warnings);
}

#[tokio::test]
async fn minute_run_names_the_missing_minute_benchmark_instead_of_borrowing_the_daily_index() {
    let f = Fixture::new();
    // A readable daily S&P 500 index exists, but a minute run must not use it.
    let mut index = Vec::new();
    for (i, close) in [100.0, 101.0].iter().enumerate() {
        let mut row = crate::candle_csv::Row::legacy(bar(day("2026-07-01") + i as i64 * 86_400, *close));
        row.source = "ls".into(); row.price_basis = "provider_official".into(); row.seal();
        index.push(row.encode());
    }
    f.write("candle-store/index/us/D/SPI@SPX.csv", &index.concat());
    let open = chrono::DateTime::parse_from_rfc3339("2026-07-01T13:30:00Z").unwrap().timestamp();
    f.bars("us", "5m", "AAPL", &(0..6).map(|i| bar(open + i * 300, 50.0 + i as f64)).collect::<Vec<_>>());
    let req = request("us", "AAPL", "5m");
    let result = execute_backtest(&f.state(), &req, None, None, None).unwrap();
    assert!(result.benchmark_curve.is_none() && result.benchmark.is_none());
    assert_eq!(result.metrics.greeks.alpha, None);
    assert!(result.data_warnings.iter().any(|w| w.starts_with("분봉 벤치마크 없음:")), "{:?}", result.data_warnings);
    assert!(result.data_warnings.iter().all(|w| !w.contains("비교 곡선 없이 실행")), "{:?}", result.data_warnings);
}

#[test]
fn krus4_target_market_grammar_and_closed_bar_clock_are_shared() {
    for (market, target) in [("us","QQQ"),("us","BRK.B"),("us","BRK-B"),("us","qqq"),("kr","000660")] {
        assert!(prepare_strategy(&document(target), &BTreeMap::new(), "15m", market).is_ok(), "{market}/{target}");
    }
    for (market, target) in [("us","005930"),("kr","QQQ"),("us","../QQQ"),("us","QQQ/ABC"),
        ("us","QQQ..A"),("us","QQQ-"),("us","QQQ_A")] {
        assert!(prepare_strategy(&document(target), &BTreeMap::new(), "15m", market).unwrap_err()
            .starts_with("SERIES_TARGET_UNSUPPORTED:"), "{market}/{target}");
    }
    for (market, store, symbol, target) in [("us","us","AAPL","QQQ"),("kr","krx","005930","000660")] {
        let f = Fixture::new();
        let req = request(market, symbol, "15m");
        let base_ts = if market == "us" {
            crate::us_session::local_yyyymmdd_hhmmss_to_epoch("20260701", "154500")
        } else { day("2026-07-01") + 6*3600 };
        let source_period = if market == "kr" { "1m" } else { "15m" };
        f.bars(store, source_period, symbol, &[bar(base_ts,50.)]);
        f.bars(store, "D", target, &[bar(day("2026-07-01"),200.)]);
        let data = backtester::build_graph_series(&f.state().historical_candles, f.root(), &req,
            &prepared(target, market, "15m"), &HashMap::new()).unwrap();
        let aux = &data.context_by_symbol[symbol].series[&RuntimeSeriesRef::new(target,"1d")];
        let expected = if market == "us" {
            crate::us_session::local_yyyymmdd_hhmmss_to_epoch("20260701", "160000")
        } else { day("2026-07-01") + 16*3600 };
        assert_eq!(aux[0].ts, expected);
        assert!(aux[0].ts > data.base_by_symbol[symbol][0].ts, "same day's close stays invisible");
        let cross = if market == "us" { "000660" } else { "QQQ" };
        let cross_plan = prepared(cross, if market == "us" { "kr" } else { "us" }, "15m");
        assert!(backtester::build_graph_series(&f.state().historical_candles, f.root(), &req,
            &cross_plan, &HashMap::new()).err().unwrap().starts_with("SERIES_TARGET_UNSUPPORTED:"));
    }
}

#[tokio::test]
async fn c2_fix_missing_comparison_must_emit_notice() {
    let f = Fixture::new();
    let req = request("us", "AAPL", "1d");
    f.bars(
        "us",
        "D",
        "AAPL",
        &[bar(day("2026-07-01"), 50.), bar(day("2026-07-02"), 50.)],
    );
    f.bars(
        "us",
        "D",
        "QQQ",
        &[bar(day("2026-07-01"), 200.), bar(day("2026-07-02"), 200.)],
    );
    let result = execute_backtest(
        &f.state(),
        &req,
        None,
        None,
        Some(prepared("QQQ", "us", "1d")),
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
    assert!(result.benchmark_curve.is_none());
    assert!(
        result
            .data_warnings
            .iter()
            .any(|w| w.contains("비교 곡선 없이 실행")),
        "missing benchmark notice absent: {:?}",
        result.data_warnings
    );
}

#[tokio::test]
async fn degate_e20_unverified_or_unreadable_membership_runs_selected_symbol_with_result_information() {
    let mut execution = None;
    for (case, status) in [("unverified", "unknown_or_inactive"), ("unreadable", "ledger_unavailable"), ("verified", "verified")] {
        let f = Fixture::new();
        f.bars("krx", "D", "005930", &[bar(day("2026-07-01"), 200.), bar(day("2026-07-02"), 201.)]);
        if case == "unreadable" {
            f.write("shared/catalog/kr/symbol-lifecycle.json", "{broken");
        } else {
            f.write("shared/catalog/kr/symbol-lifecycle.json", &json!({
                "schema_version":1, "updated_at":"2026-07-02T00:00:00Z", "symbols": {
                    "005930":{"code":"005930","generations":[{
                        "generation":1,"name":"fixture","market":"KOSPI","etf_gubun":"0",
                        "security_group":"01","is_spac":false,
                        "first_observed_at":if case == "verified" {"2026-01-01T00:00:00Z"} else {"2026-07-02T00:00:00Z"},
                        "last_observed_at":"2026-07-02T00:00:00Z"
                    }]}
                }
            }).to_string());
        }
        let state = f.state();
        let req: BacktestRunRequest = serde_json::from_value(json!({
            "yaml_content":serde_yaml::to_string(&document("self")).unwrap(),"symbols":["005930"],
            "start_date":"2026-07-01","end_date":"2026-07-02","initial_capital":100000,
            "market":"kr","session":"J","venue":"krx","broker":"ls","interval":"1d",
            "membership_mode":"strict"
        })).unwrap();
        let response = backtest_run(State(state.clone()), Json(req)).await.0;
        assert_eq!(response["success"], true, "{case}: {response}");
        let job = response["job_id"].as_str().unwrap();
        let status_row = tokio::time::timeout(std::time::Duration::from_secs(10), async {
            loop {
                let row = state.backtest_jobs.status(job).unwrap();
                if matches!(row.state.as_str(), "completed" | "failed") { break row; }
                tokio::task::yield_now().await;
            }
        }).await.unwrap();
        assert_eq!(status_row.state, "completed", "{case}: {status_row:?}");
        let result = state.backtest_jobs.result(job).unwrap();
        assert_eq!(result.assumptions.symbols, vec!["005930"]);
        let buys: Vec<_> = result.trades.iter().filter(|t| t.direction == "Buy").collect();
        assert_eq!(buys.len(), 1, "{case}: {:?}", result.trades);
        assert_eq!(buys[0].symbol, "005930");
        assert_eq!(result.membership_mode, "strict");
        assert_eq!(result.membership_evidence.len(), 1);
        let evidence = &result.membership_evidence[0];
        assert_eq!(evidence.symbol, "005930");
        assert_eq!(evidence.status, status);
        assert_eq!(evidence.requested_start, "2026-07-01");
        assert_eq!(evidence.requested_end, "2026-07-02");
        let warnings: Vec<_> = result.data_warnings.iter().map(String::as_str).filter(|w| w.contains("실행 기간의 종목 구성")).collect();
        if case == "verified" {
            assert_eq!(serde_json::to_value(evidence).unwrap(), json!({
                "symbol":"005930","status":"verified","reason":"one observed active generation covers the requested window",
                "generation":1,"requested_start":"2026-07-01","requested_end":"2026-07-02"
            }));
            assert!(warnings.is_empty());
        } else if case == "unreadable" {
            assert!(warnings.is_empty(), "read failure must not become absent/unverified membership");
            assert!(evidence.generation.is_none());
            assert!(evidence.reason.contains("symbol-lifecycle.json"), "{}", evidence.reason);
            assert!(evidence.reason.contains("parse"), "{}", evidence.reason);
            assert!(result.data_warnings.iter().any(|warning| warning.contains("구성 이력 읽기 실패")
                && warning.contains(&evidence.reason)
                && warning.contains("이 결과는 구성 이력을 읽지 못한 채 계산됐습니다.")));
        } else {
            assert_eq!(warnings, vec!["005930: 실행 기간의 종목 구성에 포함되었는지 확인할 수 없습니다. 종목 구성 자료를 확인해 주세요."]);
            assert!(evidence.generation.is_none());
            assert_eq!(evidence.reason, "request begins before observed membership or inside an inactive gap");
        }
        let values = json!({"trades":&result.trades,"curve":&result.equity_curve,"final_capital":result.final_capital});
        if let Some(expected) = &execution { assert_eq!(&values, expected, "membership must not change execution: {case}"); }
        else { execution = Some(values); }
    }
}

fn f06_plan(p: i64, base: &str, market: &str) -> graph_runtime::model::RuntimeGraphPlan {
    f06_plan_tf(p, base, market, None)
}
fn f06_plan_tf(p: i64, base: &str, market: &str, tf: Option<&str>) -> graph_runtime::model::RuntimeGraphPlan {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../contracts/strategy/fixtures/F06-daily-ma-limit.backtest.kis.yaml");
    let doc = parser::parse_yaml_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let mut values = BTreeMap::from([("p".to_string(), json!(p))]);
    if let Some(tf) = tf { values.insert("tf".to_string(), json!(tf)); }
    prepare_strategy(&doc, &values, base, market).unwrap().2.unwrap()
}

/// 실제 실행 진입점(`execute_backtest`)이 확보한 확정 봉 수로 일봉 MA 기간을 판정한다.
#[test]
fn daily_ma_period_is_checked_against_available_bars_in_the_real_run_path() {
    let f = Fixture::new();
    let dates = ["2026-06-16","2026-06-17","2026-06-18","2026-06-19","2026-06-22","2026-06-23",
        "2026-06-24","2026-06-25","2026-06-26","2026-06-29","2026-06-30","2026-07-01"];
    let bars: Vec<Candle> = dates.iter().map(|d| bar(day(d), 100.)).collect();
    f.bars("krx", "D", "005930", &bars);
    let mut req = request("kr", "005930", "1d");
    req.start_date = "2026-06-16".into();
    req.end_date = "2026-07-01".into();
    let state = f.state();
    // 단일 계열: 확보 12봉
    let ok = execute_backtest(&state, &req, None, None, Some(f06_plan(12, "1d", "kr")));
    assert!(ok.is_ok(), "{ok:?}");
    let err = execute_backtest(&state, &req, None, None, Some(f06_plan(13, "1d", "kr"))).unwrap_err();
    assert!(err.starts_with("DAILY_MA_PERIOD_EXCEEDED") && err.contains("봉 부족(확보 12봉)"), "{err}");
}

/// 15분 기준 + 일봉 보조 MA: 보조 일봉 확정 행 수로 판정한다. 일봉 저장이 없으면 확보 봉 수를 모른다.
#[test]
fn daily_ma_period_is_checked_against_auxiliary_daily_bars_in_multi_series_run() {
    let f = Fixture::new();
    let dates = ["2026-06-16","2026-06-17","2026-06-18","2026-06-19","2026-06-22","2026-06-23",
        "2026-06-24","2026-06-25","2026-06-26","2026-06-29","2026-06-30","2026-07-01"];
    f.bars("krx", "D", "005930", &dates.iter().map(|d| bar(day(d), 100.)).collect::<Vec<_>>());
    f.bars("krx", "1m", "005930", &[bar(day("2026-07-02") + 6 * 3600, 100.)]);
    let req = request("kr", "005930", "15m");
    let state = f.state();
    let ok = execute_backtest(&state, &req, None, None, Some(f06_plan_tf(12, "15m", "kr", Some("1d"))));
    if let Err(e) = &ok { assert!(!e.starts_with("DAILY_MA_PERIOD_EXCEEDED"), "{e}"); }
    let err = execute_backtest(&state, &req, None, None, Some(f06_plan_tf(13, "15m", "kr", Some("1d")))).unwrap_err();
    assert!(err.starts_with("DAILY_MA_PERIOD_EXCEEDED") && err.contains("봉 부족(확보 12봉)"), "{err}");
}
