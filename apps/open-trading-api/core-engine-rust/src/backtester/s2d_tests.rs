//! S2-D: 구간별 재최적화 워크포워드의 무누출·취소·결과 연결 시험.
use super::optimization::{
    plan_folds, run_walk_forward, Objective, WalkForwardMode, WalkForwardPlan, WalkForwardSpec,
};
use super::{run, RunRequest};
use crate::{
    candle::Candle,
    dsl::{Condition, Expr, Logic, Operand, RelOp},
};
use chrono::{Duration, NaiveDate};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};
use std::sync::{atomic::AtomicBool, Arc};

fn first_day() -> NaiveDate {
    NaiveDate::from_ymd_opt(2025, 1, 1).unwrap()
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

/// 1~70일째는 오르고, 이후 30일은 내리는 가격.
fn price(day: i64) -> f64 {
    if day <= 70 { 100.0 + day as f64 } else { 170.0 - (day - 70) as f64 * 3.0 }
}

fn all_candles() -> Vec<(NaiveDate, Candle)> {
    (1..=100)
        .map(|day| {
            let date = first_day() + Duration::days(day - 1);
            let p = price(day);
            let ts = date.and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp();
            (date, Candle::new(ts, p, p, p, p, 1_000_000.0))
        })
        .collect()
}

fn base_request() -> RunRequest {
    RunRequest {
        strategy_id: "s2d".into(),
        strategy_name: "s2d".into(),
        symbols: vec!["AAPL".into()],
        start_date: "2025-01-01".into(),
        end_date: "2025-04-10".into(),
        interval: "1d".into(),
        market: "us".into(),
        session: Some("regular".into()),
        initial_capital: 10_000.0,
        ..Default::default()
    }
}

fn parse(date: &str) -> NaiveDate {
    NaiveDate::parse_from_str(date, "%Y-%m-%d").unwrap()
}

#[test]
fn walk_forward_selects_on_in_sample_only_and_scores_the_selected_candidate_on_oos() {
    let spec = WalkForwardSpec { mode: WalkForwardMode::Anchored, folds: 2, oos_ratio: 0.4 };
    let request = base_request();
    let windows = plan_folds(spec, parse("2025-01-01"), parse("2025-04-10")).unwrap();
    let plan = WalkForwardPlan { spec, objective: Objective::TotalReturn, windows: windows.clone() };
    // 후보 0: 매매하지 않음. 후보 1: 늘 보유. IS 구간(상승)에서는 후보 1이, OOS(하락 포함)에서는 후보 0이 낫다.
    let params: Vec<BTreeMap<String, Value>> = vec![
        BTreeMap::from([("mode".to_string(), json!("flat"))]),
        BTreeMap::from([("mode".to_string(), json!("hold"))]),
    ];
    let conditions = [close_cond(RelOp::Gt, 1.0e9), close_cond(RelOp::Gt, 0.0)];
    let candles = all_candles();
    let mut calls: Vec<(Vec<usize>, String, String)> = Vec::new();
    let result = run_walk_forward(&request, &plan, &params, |indices, window| {
        calls.push((indices.to_vec(), window.start_date.clone(), window.end_date.clone()));
        let (start, end) = (parse(&window.start_date), parse(&window.end_date));
        // 로더처럼 요청 창 밖 봉은 엔진에 주지 않는다.
        let rows: Vec<Candle> = candles
            .iter()
            .filter(|(date, _)| *date >= start && *date <= end)
            .map(|(_, candle)| *candle)
            .collect();
        let data = HashMap::from([("AAPL".to_string(), rows)]);
        indices
            .iter()
            .map(|&index| {
                run(window, &data, Some(&conditions[index]), None, None, None).map_err(|e| e.to_string())
            })
            .collect()
    })
    .expect("walk-forward runs");

    // 폴드마다 IS 일괄(후보 전부) → OOS 단건(선정 후보 하나) 순서로 호출된다.
    assert_eq!(calls.len(), windows.len() * 2);
    for (k, window) in windows.iter().enumerate() {
        let (is_indices, is_start, is_end) = &calls[k * 2];
        assert_eq!(is_indices, &vec![0, 1]);
        assert_eq!(parse(is_start), window.train_start);
        assert_eq!(parse(is_end), window.train_end);
        assert!(parse(is_end) < window.oos_start, "IS 요청 창이 OOS 시작 전에 끝나야 한다");
        let (oos_indices, oos_start, oos_end) = &calls[k * 2 + 1];
        assert_eq!(oos_indices, &vec![1], "IS 에서 이긴 후보만 OOS 를 평가한다");
        assert_eq!(parse(oos_start), window.oos_start);
        assert_eq!(parse(oos_end), window.oos_end);
    }

    let summary = result.walk_forward.as_ref().expect("walk_forward section");
    assert_eq!(summary.mode, "anchored");
    assert_eq!(summary.folds.len(), 2);
    for fold in &summary.folds {
        assert_eq!(fold.selected_params["mode"], json!("hold"));
        assert!(fold.is_score.unwrap() > 0.0, "IS 는 상승 구간");
    }
    // 마지막 폴드 OOS 는 하락 구간이라 선정 후보가 손실 → 열화율이 양수.
    let last = summary.folds.last().unwrap();
    assert!(last.oos_return_pct < 0.0, "{last:?}");
    assert!(last.degradation_ratio.unwrap() > 1.0, "{last:?}");
    // 연결 곡선은 OOS 창 날짜만 담고 순서가 유지된다.
    let first_oos = windows[0].oos_start;
    let last_oos = windows.last().unwrap().oos_end;
    let keys: Vec<&String> = result.equity_curve.keys().collect();
    assert!(!keys.is_empty());
    assert!(keys.iter().all(|k| parse(k) >= first_oos && parse(k) <= last_oos), "{keys:?}");
    assert!(keys.windows(2).all(|pair| pair[0] < pair[1]));
    assert_eq!(result.start_date, windows[0].oos_start.format("%Y-%m-%d").to_string());
    assert!(result.validation.is_none() && result.grid_search.is_none());
    let json = serde_json::to_value(&result).unwrap();
    assert_eq!(json["walk_forward"]["folds"].as_array().unwrap().len(), 2);
}

#[test]
fn walk_forward_stops_before_running_anything_when_cancelled() {
    let spec = WalkForwardSpec { mode: WalkForwardMode::Rolling, folds: 2, oos_ratio: 0.4 };
    let windows = plan_folds(spec, parse("2025-01-01"), parse("2025-04-10")).unwrap();
    let plan = WalkForwardPlan { spec, objective: Objective::Sharpe, windows };
    let mut request = base_request();
    request.cancel_token = Some(Arc::new(AtomicBool::new(true)));
    let mut calls = 0;
    let error = run_walk_forward(&request, &plan, &[BTreeMap::new()], |_, _| {
        calls += 1;
        Err("must not run".to_string())
    })
    .unwrap_err();
    assert!(error.contains(super::BACKTEST_CANCELLED), "{error}");
    assert_eq!(calls, 0);
}

#[test]
fn all_five_objectives_score_a_real_run() {
    use super::optimization::score_result;
    let candles = all_candles();
    let data = HashMap::from([("AAPL".to_string(), candles.iter().map(|(_, c)| *c).collect::<Vec<_>>())]);
    let buy = close_cond(RelOp::Gt, 0.0);
    let sell = close_cond(RelOp::Gt, 160.0);
    let request = base_request();
    let result = run(&request, &data, Some(&buy), Some(&sell), None, None).unwrap();
    for name in ["sharpe", "sortino", "calmar", "total_return", "profit_factor"] {
        let objective = Objective::parse(Some(name)).unwrap();
        let score = score_result(objective, &result, &request, None);
        assert!(!score.is_nan(), "{name}");
    }
    let total = score_result(Objective::TotalReturn, &result, &request, None);
    assert!((total - result.metrics.basic.total_return).abs() < 0.01, "{total}");
}
