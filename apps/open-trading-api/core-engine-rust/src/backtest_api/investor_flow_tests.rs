//! #77 Slice C: KIS investor-flow indicators are KR-only, KIS-JSON-only and fail closed.
use super::series_target_tests::{bar, day, request, Fixture};
use super::*;

fn flow_document() -> parser::KisStrategy {
    parser::parse_yaml_str(
        r#"version: "1.1"
metadata: {name: flow}
strategy:
  id: flow
  builder_mode: stage_builder
  indicators:
    - {id: foreign_net_buy, alias: flow, params: {period: 1}}
  entry:
    logic: AND
    conditions:
      - {indicator: flow, operator: greater_than, value: 0}
  exit:
    logic: OR
    conditions:
      - {indicator: close, operator: less_than, value: 0}
"#,
    )
    .unwrap()
}

fn kis_json(rows: &[(&str, &str)]) -> String {
    let rows: serde_json::Map<String, Value> = rows
        .iter()
        .map(|(date, amount)| {
            (date.to_string(), json!({"stck_bsop_date": date, "frgn_ntby_tr_pbmn": amount, "frgn_ntby_qty": "10"}))
        })
        .collect();
    json!({"source":"kis","tr":"FHPTJ04160001","cutover_date":"20260601",
        "amount_unit":"million_KRW_documented_unverified","quantity_unit":"shares",
        "equivalence_verified":false,"rows":rows})
    .to_string()
}

fn buys(result: &backtester::BacktestResult) -> usize {
    result.trades.iter().filter(|t| t.direction == "Buy").count()
}

#[test]
fn us_market_refuses_investor_flow_in_preflight_and_execution() {
    let doc = flow_document();
    let error = prepare_strategy(&doc, &BTreeMap::new(), "1d", "us").unwrap_err();
    assert!(error.starts_with("INVESTOR_FLOW_MARKET_UNSUPPORTED:"), "{error}");
    // Execution refuses even if a plan prepared for KR is replayed under a US request.
    let plan = prepare_strategy(&doc, &BTreeMap::new(), "1d", "kr").unwrap().2.unwrap();
    let f = Fixture::new();
    let req = request("us", "AAPL", "1d");
    let error = execute_backtest(&f.state(), &req, None, None, Some(plan)).unwrap_err();
    assert!(error.starts_with("INVESTOR_FLOW_MARKET_UNSUPPORTED:"), "{error}");
}

#[test]
fn kr_flow_without_kis_json_never_falls_back_to_the_ls_csv() {
    let f = Fixture::new();
    let req = request("kr", "005930", "1d");
    f.bars("krx", "D", "005930", &[bar(day("2026-07-01"), 50.), bar(day("2026-07-02"), 50.)]);
    // A legacy LS CSV row (22 columns) exists for the symbol: it must not be read.
    f.write("investor-flow-store/krx/005930.csv",
        "20260701,50,2,0,0,1000,50000,0,0,0,0,0,0,0,0,0,0,0,0,999,999,999\n");
    let plan = prepare_strategy(&flow_document(), &BTreeMap::new(), "1d", "kr").unwrap().2.unwrap();
    let error = execute_backtest(&f.state(), &req, None, None, Some(plan.clone())).unwrap_err();
    assert!(error.starts_with("INVESTOR_FLOW_UNAVAILABLE:"), "{error}");
    // An existing KIS file with no rows is the same refusal.
    f.write("investor-flow-store/kis/krx/005930.json", &kis_json(&[]));
    let error = execute_backtest(&f.state(), &req, None, None, Some(plan)).unwrap_err();
    assert!(error.starts_with("INVESTOR_FLOW_UNAVAILABLE:"), "{error}");
}

#[test]
fn kr_flow_window_without_overlap_is_refused_in_execution() {
    let f = Fixture::new();
    let req = request("kr", "005930", "1d");
    f.bars("krx", "D", "005930", &[bar(day("2026-07-01"), 50.), bar(day("2026-07-02"), 50.)]);
    f.write("investor-flow-store/kis/krx/005930.json", &kis_json(&[("20261211", "100")]));
    let plan = prepare_strategy(&flow_document(), &BTreeMap::new(), "1d", "kr").unwrap().2.unwrap();
    let error = execute_backtest(&f.state(), &req, None, None, Some(plan)).unwrap_err();
    assert!(error.starts_with("INVESTOR_FLOW_UNAVAILABLE:"), "{error}");
    assert!(error.contains("요청 기간 2026-07-01~2026-07-02"), "{error}");
    assert!(error.contains("확보 기간: 2026-12-11~2026-12-11"), "{error}");
}

#[test]
fn kr_flow_partial_window_runs_and_reports_the_uncovered_range() {
    let f = Fixture::new();
    let req = request("kr", "005930", "1d");
    f.bars("krx", "D", "005930", &[bar(day("2026-07-01"), 50.), bar(day("2026-07-02"), 50.)]);
    f.write("investor-flow-store/kis/krx/005930.json", &kis_json(&[("20260701", "100")]));
    let plan = prepare_strategy(&flow_document(), &BTreeMap::new(), "1d", "kr").unwrap().2.unwrap();
    let result = execute_backtest(&f.state(), &req, None, None, Some(plan)).unwrap();
    assert!(
        result.data_warnings.iter().any(|warning| warning.contains("일부만 포함")
            && warning.contains("확보 기간(2026-07-01~2026-07-01)")),
        "{:?}",
        result.data_warnings
    );
}

#[test]
fn kr_flow_with_kis_json_runs_and_buys_on_positive_net_buy() {
    let f = Fixture::new();
    let req = request("kr", "005930", "1d");
    f.bars("krx", "D", "005930", &[bar(day("2026-07-01"), 50.), bar(day("2026-07-02"), 50.)]);
    f.write("investor-flow-store/kis/krx/005930.json", &kis_json(&[("20260701", "100"), ("20260702", "120")]));
    let plan = prepare_strategy(&flow_document(), &BTreeMap::new(), "1d", "kr").unwrap().2.unwrap();
    let result = execute_backtest(&f.state(), &req, None, None, Some(plan)).unwrap();
    assert!(buys(&result) >= 1, "{:?}", result.trades);
    // Negative net buy: the same plan must not buy.
    f.write("investor-flow-store/kis/krx/005930.json", &kis_json(&[("20260701", "-100"), ("20260702", "-120")]));
    let plan = prepare_strategy(&flow_document(), &BTreeMap::new(), "1d", "kr").unwrap().2.unwrap();
    let result = execute_backtest(&f.state(), &req, None, None, Some(plan)).unwrap();
    assert_eq!(buys(&result), 0, "{:?}", result.trades);
}
