//! 설정값 탐색: 목적함수, `risk.*` 점 표기 오버라이드, 구간별 재최적화 워크포워드.
//!
//! 엔진 실행은 `backtest_api` 가 맡고, 이 모듈은 (1) 목적함수 점수, (2) 폴드 날짜 창 계획,
//! (3) 폴드 결과 연결·요약을 순수 함수로 제공한다. 폴드마다 IS 창 자료만으로 후보를
//! 평가하고, 고른 후보 하나를 OOS 창에서만 평가한다(OOS 봉이 IS 평가에 들어가지 않는다).

use std::collections::BTreeMap;

use chrono::{Duration, NaiveDate};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

use super::metrics::{self, ObjectiveScores};
use super::report::BacktestResult;
use super::{OrderedCurve, RunRequest};

/// 사용자에게 돌려주는 거절: 코드와 한국어 안내.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct OptimizationError {
    pub code: &'static str,
    pub message: String,
}

fn reject(code: &'static str, message: impl Into<String>) -> OptimizationError {
    OptimizationError { code, message: message.into() }
}

// ---------------------------------------------------------------- 목적함수

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Objective {
    Sharpe,
    Sortino,
    Calmar,
    TotalReturn,
    ProfitFactor,
}

impl Objective {
    /// 생략은 `sharpe`. 지정했는데 모르는 값이면 조용히 기본값으로 바꾸지 않고 거절한다.
    pub(crate) fn parse(raw: Option<&str>) -> Result<Self, OptimizationError> {
        let Some(raw) = raw else { return Ok(Self::Sharpe) };
        match raw.trim().to_ascii_lowercase().as_str() {
            "sharpe" => Ok(Self::Sharpe),
            "sortino" => Ok(Self::Sortino),
            "calmar" => Ok(Self::Calmar),
            "total_return" => Ok(Self::TotalReturn),
            "profit_factor" => Ok(Self::ProfitFactor),
            _ => Err(reject(
                "INVALID_OPTIMIZATION_OBJECTIVE",
                "최적화 목적함수는 sharpe, sortino, calmar, total_return, profit_factor 중에서 선택해 주세요.",
            )),
        }
    }

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Sharpe => "sharpe",
            Self::Sortino => "sortino",
            Self::Calmar => "calmar",
            Self::TotalReturn => "total_return",
            Self::ProfitFactor => "profit_factor",
        }
    }

    fn pick(self, scores: &ObjectiveScores) -> f64 {
        match self {
            Self::Sharpe => scores.sharpe,
            Self::Sortino => scores.sortino,
            Self::Calmar => scores.calmar,
            Self::TotalReturn => scores.total_return,
            Self::ProfitFactor => scores.profit_factor,
        }
    }
}

pub(crate) fn key_epoch(key: &str) -> Option<i64> {
    metrics::parse_curve_key_epoch(key)
}

fn periods_per_year(request: &RunRequest) -> f64 {
    request
        .candle_interval()
        .map(|interval| interval.periods_per_year(request.stream_minutes_per_day()))
        .unwrap_or(252.0)
}

/// 결과의 곡선·거래에서 `cutoff_epoch` 이하(없으면 전체)만 모아 점수를 낸다.
/// 계산할 수 없는 값(NaN)은 가장 나쁜 점수(`-inf`)로 둔다.
pub(crate) fn score_result(
    objective: Objective,
    result: &BacktestResult,
    request: &RunRequest,
    cutoff_epoch: Option<i64>,
) -> f64 {
    let within = |key: &str| match cutoff_epoch {
        None => true,
        Some(cutoff) => metrics::parse_curve_key_epoch(key).is_some_and(|epoch| epoch <= cutoff),
    };
    let values: Vec<f64> = result
        .equity_curve
        .iter()
        .filter(|(key, _)| within(key))
        .map(|(_, value)| *value)
        .collect();
    let profits: Vec<f64> = result
        .trades
        .iter()
        .filter(|trade| within(&trade.time))
        .filter_map(|trade| trade.profit)
        .collect();
    let scores = metrics::objective_scores(request.initial_capital, &values, &profits, periods_per_year(request));
    let score = objective.pick(&scores);
    if score.is_nan() { f64::NEG_INFINITY } else { score }
}

/// JSON 으로는 유한한 값만 내보낸다(무한대·NaN 은 null).
fn finite(value: f64) -> Option<f64> {
    value.is_finite().then_some(value)
}

// ------------------------------------------------------------ risk.* 오버라이드

const RISK_PERCENT_BLOCKS: [(&str, &str); 4] = [
    ("risk.stop_loss_pct", "stop_loss"),
    ("risk.take_profit_pct", "take_profit"),
    ("risk.trailing_stop_pct", "trailing_stop"),
    ("risk.break_even_pct", "break_even"),
];
const RISK_MAX_DAILY_BUYS: &str = "risk.max_daily_buys_per_symbol";
const RISK_PROFIT_PROTECT: [(&str, &str); 2] = [
    ("risk.profit_protect.activation_profit_pct", "activation_profit_pct"),
    ("risk.profit_protect.protect_profit_pct", "protect_profit_pct"),
];

pub(crate) fn is_risk_key(key: &str) -> bool {
    key.trim_start().starts_with("risk.")
}

fn check_risk_value(key: &str, value: &Value) -> Result<(), OptimizationError> {
    let message = |detail: &str| reject("INVALID_RISK_OVERRIDE", format!("{key}: {detail}"));
    if key == RISK_MAX_DAILY_BUYS {
        return match value.as_u64() {
            Some(_) => Ok(()),
            None => Err(message("0 이상의 정수를 입력해 주세요.")),
        };
    }
    match value.as_f64() {
        Some(number) if number.is_finite() => Ok(()),
        _ => Err(message("숫자를 입력해 주세요.")),
    }
}

/// 키 화이트리스트와 값 형식만 본다. 값의 유효 범위·상호 제약은 전략 파서가 같은 경로로 검증한다.
pub(crate) fn validate_risk_overrides<'a>(
    entries: impl Iterator<Item = (&'a String, Vec<&'a Value>)>,
) -> Result<(), OptimizationError> {
    for (key, values) in entries {
        if !is_risk_key(key) {
            continue;
        }
        let key = key.trim();
        let known = RISK_PERCENT_BLOCKS.iter().any(|(name, _)| *name == key)
            || RISK_PROFIT_PROTECT.iter().any(|(name, _)| *name == key)
            || key == RISK_MAX_DAILY_BUYS;
        if !known {
            return Err(reject(
                "INVALID_RISK_OVERRIDE",
                format!(
                    "{key}: 지원하지 않는 위험 관리 항목입니다. risk.stop_loss_pct, risk.take_profit_pct, risk.trailing_stop_pct, risk.break_even_pct, risk.max_daily_buys_per_symbol, risk.profit_protect.activation_profit_pct, risk.profit_protect.protect_profit_pct 중에서 선택해 주세요."
                ),
            ));
        }
        for value in values {
            check_risk_value(key, value)?;
        }
    }
    Ok(())
}

/// 후보 하나의 `risk.*` 키를 떼어 `(전략 파라미터, 위험 관리 패치)` 로 나눈다.
pub(crate) fn split_risk_overrides(
    params: &BTreeMap<String, Value>,
) -> Result<(BTreeMap<String, Value>, Map<String, Value>), OptimizationError> {
    let mut strategy = BTreeMap::new();
    let mut patch = Map::new();
    for (key, value) in params {
        if !is_risk_key(key) {
            strategy.insert(key.clone(), value.clone());
            continue;
        }
        let name = key.trim();
        check_risk_value(name, value)?;
        if let Some((_, block)) = RISK_PERCENT_BLOCKS.iter().find(|(path, _)| *path == name) {
            let entry = patch.entry(block.to_string()).or_insert_with(|| json!({}));
            entry["enabled"] = json!(true);
            entry["percent"] = value.clone();
        } else if let Some((_, field)) = RISK_PROFIT_PROTECT.iter().find(|(path, _)| *path == name) {
            let entry = patch.entry("profit_protect".to_string()).or_insert_with(|| json!({}));
            entry["enabled"] = json!(true);
            entry[*field] = value.clone();
        } else if name == RISK_MAX_DAILY_BUYS {
            patch.insert("max_daily_buys_per_symbol".to_string(), value.clone());
        } else {
            validate_risk_overrides(std::iter::once((key, vec![value])))?;
        }
    }
    Ok((strategy, patch))
}

/// 요청의 `risk` 위에 후보 패치를 얹는다(후보 값이 이긴다).
pub(crate) fn merge_risk_patch(
    base: Option<&Map<String, Value>>,
    patch: &Map<String, Value>,
) -> Option<Map<String, Value>> {
    if patch.is_empty() {
        return base.cloned();
    }
    let mut merged = base.cloned().unwrap_or_default();
    for (key, value) in patch {
        match (merged.get_mut(key).and_then(Value::as_object_mut), value.as_object()) {
            (Some(current), Some(fields)) => current.extend(fields.clone()),
            _ => {
                merged.insert(key.clone(), value.clone());
            }
        }
    }
    Some(merged)
}

// ------------------------------------------------------------------ 워크포워드

pub(crate) const DEFAULT_OOS_RATIO: f64 = 0.2;

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct WalkForwardRequest {
    pub mode: String,
    pub folds: usize,
    #[serde(default)]
    pub oos_ratio: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum WalkForwardMode {
    Rolling,
    Anchored,
}

impl WalkForwardMode {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Rolling => "rolling",
            Self::Anchored => "anchored",
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct WalkForwardSpec {
    pub mode: WalkForwardMode,
    pub folds: usize,
    pub oos_ratio: f64,
}

pub(crate) fn validate_walk_forward(request: &WalkForwardRequest) -> Result<WalkForwardSpec, OptimizationError> {
    let mode = match request.mode.trim().to_ascii_lowercase().as_str() {
        "rolling" => WalkForwardMode::Rolling,
        "anchored" => WalkForwardMode::Anchored,
        _ => {
            return Err(reject(
                "INVALID_WALK_FORWARD",
                "워크포워드 방식은 rolling 또는 anchored 중에서 선택해 주세요.",
            ))
        }
    };
    if !(2..=10).contains(&request.folds) {
        return Err(reject("INVALID_WALK_FORWARD", "워크포워드 폴드 수는 2개 이상 10개 이하로 입력해 주세요."));
    }
    let oos_ratio = request.oos_ratio.unwrap_or(DEFAULT_OOS_RATIO);
    if !(oos_ratio.is_finite() && (0.1..=0.5).contains(&oos_ratio)) {
        return Err(reject(
            "INVALID_WALK_FORWARD",
            "워크포워드 검증 구간 비율은 0.1 이상 0.5 이하의 숫자로 입력해 주세요.",
        ));
    }
    Ok(WalkForwardSpec { mode, folds: request.folds, oos_ratio })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FoldWindow {
    pub fold_index: usize,
    pub train_start: NaiveDate,
    pub train_end: NaiveDate,
    pub oos_start: NaiveDate,
    pub oos_end: NaiveDate,
}

/// 달력일 기준으로 폴드 창을 계획한다. OOS 창은 겹치지 않고 마지막 창이 `end` 에서 끝나며,
/// 각 폴드의 IS 창은 항상 그 폴드 OOS 시작 **이전**에서 끝난다.
/// - anchored: IS = `[start, oos_start)` (갈수록 길어진다)
/// - rolling: IS = 첫 IS 창과 같은 길이를 OOS 시작 직전부터 거슬러 올라간 창
pub(crate) fn plan_folds(
    spec: WalkForwardSpec,
    start: NaiveDate,
    end: NaiveDate,
) -> Result<Vec<FoldWindow>, OptimizationError> {
    let total = (end - start).num_days() + 1;
    let folds = spec.folds as i64;
    let width = ((total as f64) * spec.oos_ratio / folds as f64).floor() as i64;
    if width < 1 {
        return Err(reject(
            "INVALID_WALK_FORWARD",
            "백테스트 기간이 짧아 워크포워드 폴드를 만들 수 없습니다. 기간을 늘리거나 폴드 수를 줄여 주세요.",
        ));
    }
    let initial_train = total - folds * width;
    let day = |offset: i64| start + Duration::days(offset);
    Ok((0..folds)
        .map(|k| {
            let oos_start = total - (folds - k) * width;
            let train_start = match spec.mode {
                WalkForwardMode::Anchored => 0,
                WalkForwardMode::Rolling => (oos_start - initial_train).max(0),
            };
            FoldWindow {
                fold_index: (k + 1) as usize,
                train_start: day(train_start),
                train_end: day(oos_start - 1),
                oos_start: day(oos_start),
                oos_end: day(oos_start + width - 1),
            }
        })
        .collect())
}

#[derive(Debug, Clone, Serialize)]
pub struct WalkForwardFold {
    pub fold_index: usize,
    pub train_start: String,
    pub train_end: String,
    pub oos_start: String,
    pub oos_end: String,
    pub candidates_evaluated: usize,
    pub selected_params: BTreeMap<String, Value>,
    pub is_score: Option<f64>,
    pub oos_score: Option<f64>,
    pub is_return_pct: f64,
    pub oos_return_pct: f64,
    /// `(is_score - oos_score) / |is_score|`. 0 이면 열화 없음, 1 이면 IS 점수를 전부 잃음.
    /// IS 점수가 0 이거나 유한하지 않으면 null.
    pub degradation_ratio: Option<f64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct WalkForwardSummary {
    pub mode: &'static str,
    pub folds_requested: usize,
    pub oos_ratio: f64,
    pub objective: &'static str,
    pub folds: Vec<WalkForwardFold>,
    /// 폴드별 OOS 수익률을 이어 붙인 복리 수익률(%).
    pub oos_return_pct: f64,
    pub mean_degradation_ratio: Option<f64>,
    pub selection_basis: &'static str,
    pub degradation_definition: &'static str,
}

pub(crate) fn degradation(is_score: f64, oos_score: f64) -> Option<f64> {
    (is_score.is_finite() && oos_score.is_finite() && is_score.abs() > f64::EPSILON)
        .then(|| (is_score - oos_score) / is_score.abs())
}

pub(crate) fn fold_record(
    window: &FoldWindow,
    selected_params: BTreeMap<String, Value>,
    candidates_evaluated: usize,
    is_score: f64,
    oos_score: f64,
    is_result: &BacktestResult,
    oos_result: &BacktestResult,
) -> WalkForwardFold {
    let fmt = |date: NaiveDate| date.format("%Y-%m-%d").to_string();
    WalkForwardFold {
        fold_index: window.fold_index,
        train_start: fmt(window.train_start),
        train_end: fmt(window.train_end),
        oos_start: fmt(window.oos_start),
        oos_end: fmt(window.oos_end),
        candidates_evaluated,
        selected_params,
        is_score: finite(is_score),
        oos_score: finite(oos_score),
        is_return_pct: is_result.net_profit_percent,
        oos_return_pct: oos_result.net_profit_percent,
        degradation_ratio: degradation(is_score, oos_score),
    }
}

/// 폴드별 OOS 곡선을 복리로 이어 붙인다. 각 OOS 실행은 자기 초기 자본에서 시작하므로
/// 직전 폴드 끝 자본 비율로 환산한다. 창이 겹치지 않아 키는 중복되지 않는다.
fn stitch_curves(initial: f64, results: &[BacktestResult]) -> Vec<(String, f64)> {
    let mut running = initial;
    let mut stitched = Vec::new();
    for result in results {
        let base = result.initial_capital;
        if base.abs() <= f64::EPSILON {
            continue;
        }
        let mut last = running;
        for (key, value) in result.equity_curve.iter() {
            last = value / base * running;
            stitched.push((key.clone(), (last * 100.0).round() / 100.0));
        }
        running = last;
    }
    stitched
}

/// 마지막 폴드의 OOS 결과를 바탕으로, 연결된 OOS 곡선·거래·요약 지표를 가진 결과를 만든다.
/// 폴드에 걸쳐 합칠 수 없는 항목(월·연 수익률, 비교 지수, 검증 요약)은 비운다.
pub(crate) fn assemble_result(
    request: &RunRequest,
    mut oos_results: Vec<BacktestResult>,
    summary: WalkForwardSummary,
) -> Result<BacktestResult, String> {
    let stitched = stitch_curves(request.initial_capital, &oos_results);
    let first_start = oos_results.first().map(|r| r.start_date.clone()).unwrap_or_default();
    let trades: Vec<_> = oos_results.iter().flat_map(|r| r.trades.iter().cloned()).collect();
    let mut result = oos_results.pop().ok_or_else(|| "walk-forward produced no result".to_string())?;
    let values: Vec<f64> = stitched.iter().map(|(_, v)| *v).collect();
    let profits: Vec<f64> = trades.iter().filter_map(|t| t.profit).collect();
    let scores = metrics::objective_scores(request.initial_capital, &values, &profits, periods_per_year(request));
    let final_capital = values.last().copied().unwrap_or(request.initial_capital);

    result.start_date = first_start;
    result.final_capital = metrics::round2(final_capital);
    result.net_profit = metrics::round2(final_capital - request.initial_capital);
    result.net_profit_percent = metrics::round2(scores.total_return);
    let m = &mut result.metrics;
    m.basic.total_return = metrics::round2(scores.total_return);
    m.basic.annual_return = metrics::round2(scores.annual_return);
    m.basic.max_drawdown = metrics::round2(scores.max_drawdown);
    m.basic.end_equity = metrics::round2(final_capital);
    m.risk.sharpe_ratio = metrics::round4(scores.sharpe);
    m.risk.sortino_ratio = metrics::round4(scores.sortino);
    m.risk.calmar_ratio = metrics::round4(scores.calmar);
    m.trading.profit_factor = metrics::round4(scores.profit_factor);
    m.trading.total_orders = trades.len() as i64;
    let closed = profits.len();
    let pct = |count: usize| if closed == 0 { 0.0 } else { count as f64 / closed as f64 * 100.0 };
    m.trading.win_rate = metrics::round2(pct(profits.iter().filter(|p| **p > 0.0).count()));
    m.trading.loss_rate = metrics::round2(pct(profits.iter().filter(|p| **p < 0.0).count()));
    m.greeks = Default::default();
    m.benchmark = Default::default();
    result.equity_curve = OrderedCurve(stitched);
    result.trades_count = trades.len();
    result.trades = trades;
    result.benchmark_curve = None;
    result.benchmark = None;
    result.monthly_returns.clear();
    result.yearly_returns.clear();
    result.validation = None;
    result.grid_search = None;
    result.data_warnings.push(
        "워크포워드 결과: 곡선·거래·요약 지표는 폴드별 검증 구간(OOS)만 이어 붙인 값이며, 월·연 수익률과 비교 지수는 계산하지 않습니다."
            .to_string(),
    );
    result.walk_forward = Some(summary);
    Ok(result)
}

pub(crate) fn summarize(
    spec: WalkForwardSpec,
    objective: Objective,
    folds: Vec<WalkForwardFold>,
) -> WalkForwardSummary {
    let factor = folds.iter().fold(1.0_f64, |acc, fold| acc * (1.0 + fold.oos_return_pct / 100.0));
    let ratios: Vec<f64> = folds.iter().filter_map(|f| f.degradation_ratio).collect();
    WalkForwardSummary {
        mode: spec.mode.name(),
        folds_requested: spec.folds,
        oos_ratio: spec.oos_ratio,
        objective: objective.name(),
        oos_return_pct: ((factor - 1.0) * 10_000.0).round() / 100.0,
        mean_degradation_ratio: (!ratios.is_empty()).then(|| ratios.iter().sum::<f64>() / ratios.len() as f64),
        folds,
        selection_basis: "each fold selects one candidate by the objective on its in-sample window only, then evaluates that candidate on the out-of-sample window",
        degradation_definition: "(is_score - oos_score) / |is_score|",
    }
}

pub(crate) struct WalkForwardPlan {
    pub spec: WalkForwardSpec,
    pub objective: Objective,
    pub windows: Vec<FoldWindow>,
}

fn window_request(request: &RunRequest, start: NaiveDate, end: NaiveDate) -> RunRequest {
    let mut window = request.clone();
    window.start_date = start.format("%Y-%m-%d").to_string();
    window.end_date = end.format("%Y-%m-%d").to_string();
    // 창 안 실행은 후보 평가만 한다. 검증 분할·부트스트랩을 또 돌리지 않는다.
    window.oos_fraction = None;
    window.bootstrap_samples = 0;
    window
}

fn cancelled(request: &RunRequest) -> bool {
    request
        .cancel_token
        .as_ref()
        .is_some_and(|token| token.load(std::sync::atomic::Ordering::Relaxed))
}

/// 폴드마다: IS 창에서 모든 후보를 평가 → 목적함수 최고 후보 하나 선정(동점은 앞선 후보)
/// → 그 후보만 OOS 창에서 평가. `run_batch` 는 주어진 후보 번호들을 창 요청으로 실행해 같은
/// 순서의 결과를 돌려준다. OOS 창 날짜는 IS 평가 요청에 한 번도 들어가지 않는다.
pub(crate) fn run_walk_forward<R>(
    request: &RunRequest,
    plan: &WalkForwardPlan,
    candidates: &[BTreeMap<String, Value>],
    mut run_batch: R,
) -> Result<BacktestResult, String>
where
    R: FnMut(&[usize], &RunRequest) -> Result<Vec<BacktestResult>, String>,
{
    let all: Vec<usize> = (0..candidates.len()).collect();
    let mut folds = Vec::with_capacity(plan.windows.len());
    let mut oos_results = Vec::with_capacity(plan.windows.len());
    for window in &plan.windows {
        if cancelled(request) {
            return Err(super::BACKTEST_CANCELLED.to_string());
        }
        let is_request = window_request(request, window.train_start, window.train_end);
        let mut is_results = run_batch(&all, &is_request)?;
        if is_results.len() != candidates.len() || is_results.is_empty() {
            return Err("walk-forward in-sample batch returned an unexpected result count".to_string());
        }
        let scores: Vec<f64> = is_results
            .iter()
            .map(|result| score_result(plan.objective, result, &is_request, None))
            .collect();
        let best = (0..scores.len())
            .max_by(|&a, &b| scores[a].total_cmp(&scores[b]).then_with(|| b.cmp(&a)))
            .expect("non-empty candidates");
        if cancelled(request) {
            return Err(super::BACKTEST_CANCELLED.to_string());
        }
        let oos_request = window_request(request, window.oos_start, window.oos_end);
        let oos_result = run_batch(&[best], &oos_request)?
            .pop()
            .ok_or_else(|| "walk-forward out-of-sample run returned no result".to_string())?;
        let oos_score = score_result(plan.objective, &oos_result, &oos_request, None);
        let is_result = is_results.swap_remove(best);
        folds.push(fold_record(
            window,
            candidates[best].clone(),
            candidates.len(),
            scores[best],
            oos_score,
            &is_result,
            &oos_result,
        ));
        oos_results.push(oos_result);
    }
    let summary = summarize(plan.spec, plan.objective, folds);
    assemble_result(request, oos_results, summary)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2024, 1, 1).unwrap() + Duration::days(day as i64 - 1)
    }

    fn spec(mode: WalkForwardMode, folds: usize, ratio: f64) -> WalkForwardSpec {
        WalkForwardSpec { mode, folds, oos_ratio: ratio }
    }

    #[test]
    fn objective_accepts_five_and_rejects_unknown() {
        for name in ["sharpe", "sortino", "calmar", "total_return", "profit_factor"] {
            assert_eq!(Objective::parse(Some(name)).unwrap().name(), name);
        }
        assert_eq!(Objective::parse(None).unwrap(), Objective::Sharpe);
        let error = Objective::parse(Some("alpha")).unwrap_err();
        assert_eq!(error.code, "INVALID_OPTIMIZATION_OBJECTIVE");
        assert!(Objective::parse(Some("")).is_err());
    }

    #[test]
    fn risk_overrides_map_to_policy_patch_and_reject_unknown_keys() {
        let mut params = BTreeMap::new();
        params.insert("period".to_string(), json!(5));
        params.insert("risk.stop_loss_pct".to_string(), json!(3.0));
        params.insert("risk.profit_protect.activation_profit_pct".to_string(), json!(4.0));
        params.insert("risk.profit_protect.protect_profit_pct".to_string(), json!(2.0));
        params.insert("risk.max_daily_buys_per_symbol".to_string(), json!(2));
        let (strategy, patch) = split_risk_overrides(&params).unwrap();
        assert_eq!(strategy.keys().collect::<Vec<_>>(), vec!["period"]);
        assert_eq!(patch["stop_loss"], json!({"enabled": true, "percent": 3.0}));
        assert_eq!(
            patch["profit_protect"],
            json!({"enabled": true, "activation_profit_pct": 4.0, "protect_profit_pct": 2.0})
        );
        assert_eq!(patch["max_daily_buys_per_symbol"], json!(2));

        let mut bad = BTreeMap::new();
        bad.insert("risk.nonsense_pct".to_string(), json!(1.0));
        assert_eq!(split_risk_overrides(&bad).unwrap_err().code, "INVALID_RISK_OVERRIDE");
        let key = "risk.stop_loss_pct".to_string();
        let text = json!("x");
        assert!(validate_risk_overrides(std::iter::once((&key, vec![&text]))).is_err());
        let key = "risk.max_daily_buys_per_symbol".to_string();
        let fractional = json!(1.5);
        assert!(validate_risk_overrides(std::iter::once((&key, vec![&fractional]))).is_err());
    }

    #[test]
    fn merge_overrides_request_values_and_keeps_siblings() {
        let base = json!({"stop_loss": {"enabled": true, "percent": 5.0, "basis": "entry_pct"}, "x": 1});
        let patch = json!({"stop_loss": {"enabled": true, "percent": 3.0}});
        let merged =
            merge_risk_patch(base.as_object(), patch.as_object().unwrap()).unwrap();
        assert_eq!(merged["stop_loss"]["percent"], json!(3.0));
        assert_eq!(merged["stop_loss"]["basis"], json!("entry_pct"));
        assert_eq!(merged["x"], json!(1));
    }

    #[test]
    fn walk_forward_ranges_are_enforced() {
        let ok = |mode: &str, folds: usize, ratio: Option<f64>| {
            validate_walk_forward(&WalkForwardRequest { mode: mode.into(), folds, oos_ratio: ratio })
        };
        assert!(ok("rolling", 2, None).is_ok() && ok("anchored", 10, Some(0.5)).is_ok());
        assert!(ok("expanding", 3, None).is_err());
        assert!(ok("rolling", 1, None).is_err() && ok("rolling", 11, None).is_err());
        assert!(ok("rolling", 3, Some(0.09)).is_err() && ok("rolling", 3, Some(0.51)).is_err());
        assert!(ok("rolling", 3, Some(f64::NAN)).is_err());
    }

    #[test]
    fn folds_never_let_in_sample_reach_into_oos_and_oos_windows_do_not_overlap() {
        for mode in [WalkForwardMode::Rolling, WalkForwardMode::Anchored] {
            let folds = plan_folds(spec(mode, 4, 0.4), date(1), date(100)).unwrap();
            assert_eq!(folds.len(), 4);
            assert_eq!(folds.last().unwrap().oos_end, date(100));
            for fold in &folds {
                assert!(fold.train_start <= fold.train_end);
                assert!(fold.train_end < fold.oos_start, "IS must end before OOS starts");
                assert!(fold.oos_start <= fold.oos_end);
            }
            for pair in folds.windows(2) {
                assert!(pair[0].oos_end < pair[1].oos_start, "OOS windows are disjoint and ordered");
            }
        }
        let anchored = plan_folds(spec(WalkForwardMode::Anchored, 3, 0.3), date(1), date(100)).unwrap();
        assert!(anchored.iter().all(|f| f.train_start == date(1)));
        let rolling = plan_folds(spec(WalkForwardMode::Rolling, 3, 0.3), date(1), date(100)).unwrap();
        let lengths: Vec<_> = rolling.iter().map(|f| (f.train_end - f.train_start).num_days()).collect();
        assert!(lengths.windows(2).all(|pair| pair[0] == pair[1]), "rolling IS windows keep one length");
        assert!(plan_folds(spec(WalkForwardMode::Rolling, 10, 0.1), date(1), date(20)).is_err());
    }

    #[test]
    fn degradation_ratio_is_none_without_a_finite_in_sample_score() {
        assert_eq!(degradation(2.0, 1.0), Some(0.5));
        assert_eq!(degradation(0.0, 1.0), None);
        assert_eq!(degradation(f64::INFINITY, 1.0), None);
        assert_eq!(degradation(-2.0, -3.0), Some(0.5));
    }
}
