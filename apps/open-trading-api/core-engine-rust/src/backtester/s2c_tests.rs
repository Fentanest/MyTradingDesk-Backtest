//! S2-C: 평균 보유기간·월/연 수익률·미청산 포지션·취소 토큰·통화 표기.
use super::{metrics, report::capacity_label, run, CancelOutcome, JobStore, RunRequest};
use crate::{
    candle::Candle,
    dsl::{Condition, Expr, Logic, Operand, RelOp},
};
use std::collections::{BTreeMap, HashMap};
use std::sync::{atomic::{AtomicBool, Ordering}, Arc};

fn day_ts(year: i32, month: u32, day: u32) -> i64 {
    chrono::NaiveDate::from_ymd_opt(year, month, day)
        .unwrap()
        .and_hms_opt(0, 0, 0)
        .unwrap()
        .and_utc()
        .timestamp()
}

fn close_cond(op: RelOp, value: f64) -> Condition {
    Condition {
        logic: Logic::And,
        exprs: vec![Expr {
            compare_scalar: None,
            compare_operation: None,
            candle_offset_bars: 0,
            left: Operand::Var("close".to_string()),
            op,
            right: Operand::Number(value),
        }],
    }
}

fn request(end: &str) -> RunRequest {
    RunRequest {
        strategy_id: "s2c".into(),
        strategy_name: "s2c".into(),
        symbols: vec!["AAPL".into()],
        start_date: "2025-12-30".into(),
        end_date: end.into(),
        interval: "1d".into(),
        market: "us".into(),
        session: Some("regular".into()),
        initial_capital: 10_000.0,
        ..Default::default()
    }
}

fn candles(rows: &[(i32, u32, u32, f64)]) -> HashMap<String, Vec<Candle>> {
    HashMap::from([(
        "AAPL".to_string(),
        rows.iter()
            .map(|&(y, m, d, p)| Candle::new(day_ts(y, m, d), p, p, p, p, 1_000_000.0))
            .collect(),
    )])
}

#[test]
fn holding_period_monthly_returns_and_open_position() {
    let data = candles(&[(2025, 12, 30, 10.0), (2025, 12, 31, 11.0), (2026, 1, 2, 13.0), (2026, 1, 5, 9.0)]);
    let buy = close_cond(RelOp::Lt, 12.0);
    let sell = close_cond(RelOp::Gt, 12.0);
    let result = run(&request("2026-01-05"), &data, Some(&buy), Some(&sell), None, None).unwrap();
    let sell_trade = result.trades.iter().find(|t| t.direction == "Sell").expect("sell");
    assert_eq!(sell_trade.entry_time.as_deref(), Some("2025-12-30"));
    assert_eq!(sell_trade.holding_bars, Some(2));
    assert_eq!(sell_trade.holding_days, Some(3.0));
    assert!(result.trades.iter().filter(|t| t.direction == "Buy").all(|t| t.holding_bars.is_none()));
    assert_eq!(result.metrics.trading.avg_holding_bars, Some(2.0));
    assert_eq!(result.metrics.trading.avg_holding_days, Some(3.0));
    // 마지막 봉(9.0)에서 재매수 → 미청산 포지션이 남는다.
    let open = result.open_positions.first().expect("open position");
    assert_eq!(open.symbol, "AAPL");
    assert!(open.quantity > 0);
    assert_eq!(open.mark_price, 9.0);
    assert!((open.market_value - open.quantity as f64 * 9.0).abs() < 0.01);
    assert_eq!(open.holding_bars, 0);
    // 월/연 버킷: 2025-12, 2026-01.
    let months: Vec<_> = result.monthly_returns.iter().map(|r| (r.year, r.month)).collect();
    assert_eq!(months, vec![(2025, 12), (2026, 1)]);
    assert_eq!(result.monthly_returns[0].start_equity, 10_000.0);
    assert_eq!(result.monthly_returns[1].start_equity, result.monthly_returns[0].end_equity);
    let years: Vec<_> = result.yearly_returns.iter().map(|r| r.year).collect();
    assert_eq!(years, vec![2025, 2026]);
    let json = serde_json::to_value(&result).unwrap();
    assert!(json["monthly_returns"].is_array() && json["open_positions"].is_array());
}

#[test]
fn zero_trades_keep_holding_averages_null_and_omit_open_lists() {
    let data = candles(&[(2025, 12, 30, 10.0), (2025, 12, 31, 11.0)]);
    let never = close_cond(RelOp::Gt, 1_000_000.0);
    let result = run(&request("2025-12-31"), &data, Some(&never), None, None, None).unwrap();
    assert!(result.trades.is_empty());
    assert_eq!(result.metrics.trading.avg_holding_bars, None);
    assert_eq!(result.metrics.trading.avg_holding_days, None);
    let json = serde_json::to_value(&result).unwrap();
    assert!(json["metrics"]["trading"]["avg_holding_days"].is_null());
    assert!(json.get("open_positions").is_none());
}

#[test]
fn period_returns_bucket_by_market_timezone() {
    use super::CandleInterval::Minute;
    // KST 자정(= 15:00Z) 직전·직후.
    let kr = BTreeMap::from([(1_769_871_540_i64, 110.0), (1_769_871_600, 121.0)]);
    let (monthly, yearly) = metrics::period_returns(&kr, 100.0, Minute(1), false);
    assert_eq!(monthly.iter().map(|r| (r.month, r.return_pct)).collect::<Vec<_>>(), vec![(1, 10.0), (2, 10.0)]);
    assert_eq!(yearly.len(), 1);
    assert_eq!(yearly[0].return_pct, 21.0);
    // ET 자정(= 05:00Z) 직전·직후.
    let us = BTreeMap::from([(1_769_921_940_i64, 110.0), (1_769_922_000, 121.0)]);
    let (monthly, _) = metrics::period_returns(&us, 100.0, Minute(1), true);
    assert_eq!(monthly.iter().map(|r| r.month).collect::<Vec<_>>(), vec![1, 2]);
    // 기준 자본 0 이하 방어.
    let (monthly, _) = metrics::period_returns(&kr, 0.0, Minute(1), false);
    assert_eq!(monthly[0].return_pct, 0.0);
}

#[test]
fn capacity_label_follows_market_currency() {
    assert_eq!(capacity_label(1_234_567.0, false), "1,234,567원");
    assert_eq!(capacity_label(1_234_567.5, true), "$1,234,567.50");
    assert_eq!(capacity_label(12.0, true), "$12.00");
}

#[test]
fn preset_cancel_token_stops_run_with_cancelled_error() {
    let data = candles(&[(2025, 12, 30, 10.0), (2025, 12, 31, 11.0)]);
    let buy = close_cond(RelOp::Gt, 0.0);
    let mut req = request("2025-12-31");
    req.cancel_token = Some(Arc::new(AtomicBool::new(true)));
    let error = run(&req, &data, Some(&buy), None, None, None).unwrap_err().to_string();
    assert!(error.contains(super::BACKTEST_CANCELLED), "{error}");
}

#[test]
fn store_cancel_sets_token_seen_by_run_and_keeps_completed_job() {
    let store = JobStore::new();
    let req = request("2025-12-31");
    store.submit(&req, "j");
    store.mark_running("j", "go");
    let mut with_token = req.clone();
    with_token.cancel_token = store.cancel_token("j");
    assert_eq!(store.cancel("j"), CancelOutcome::Cancelled);
    assert!(with_token.cancel_token.as_ref().unwrap().load(Ordering::Relaxed));
    let data = candles(&[(2025, 12, 30, 10.0)]);
    let buy = close_cond(RelOp::Gt, 0.0);
    assert!(run(&with_token, &data, Some(&buy), None, None, None).is_err());
    assert_eq!(store.status("j").unwrap().state, "cancelled");

    // 완료된 작업은 취소로 지워지거나 바뀌지 않는다.
    let done = run(&req, &data, Some(&buy), None, None, None).unwrap();
    store.submit(&req, "done");
    assert!(store.save_result_if_present("done", &done));
    assert_eq!(store.cancel("done"), CancelOutcome::NotCancellable("completed".into()));
    assert!(store.result("done").is_some());
}

#[test]
fn factsheet_capacity_line_uses_market_currency() {
    let data = candles(&[(2025, 12, 30, 10.0), (2025, 12, 31, 11.0)]);
    let buy = close_cond(RelOp::Gt, 0.0);
    let mut result = run(&request("2025-12-31"), &data, Some(&buy), None, None, None).unwrap();
    assert!(result.metrics.other.estimated_capacity > 0.0);
    let us = super::report::factsheet_lines_for_test(&result);
    assert!(us.iter().any(|l| l.starts_with("추정 수용 용량: $")), "{us:?}");
    result.assumptions.market = "kr".into();
    let kr = super::report::factsheet_lines_for_test(&result);
    assert!(kr.iter().any(|l| l.starts_with("추정 수용 용량: ") && l.ends_with('원')), "{kr:?}");
}
