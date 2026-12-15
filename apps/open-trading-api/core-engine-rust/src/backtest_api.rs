//! Backtest HTTP handlers + job runner.
//!
//! Extracted from `main.rs`. Thin adapters over `EngineState::backtester` plus
//! the strategy/graph parsing pipeline. Shared helpers that also serve other
//! routes (`graph_plan_requires_external_series`, `new_backtest_job_id`) stay in
//! `main.rs` and are imported here. P4b makes index replay store-only: the old
//! context DB then LS fallback was rejected because the same backtest could use
//! a different index series from every other consumer.

use std::collections::BTreeMap;
use std::sync::Arc;

use axum::{
    body::Body,
    extract::{Path, State},
    http::{header, HeaderValue, StatusCode},
    response::Response,
    Json,
};
use serde::Deserialize;
use serde_json::{json, Value};
use tracing::{info, warn};

use crate::screener;
use crate::state::EngineState;
use crate::{
    backtester, dsl, graph_plan_requires_external_series, graph_runtime, load_strategy_doc,
    new_backtest_job_id, parser, strategy,
};

#[derive(Debug, Deserialize, Clone)]
pub(crate) struct BacktestRunRequest {
    #[serde(flatten)]
    pub(crate) risk_policy: graph_runtime::risk_policy::JobRiskPolicy,
    #[serde(default)]
    pub(crate) strategy_id: String,
    #[serde(default)]
    pub(crate) yaml_content: String,
    pub(crate) symbols: Vec<String>,
    pub(crate) start_date: String,
    pub(crate) end_date: String,
    pub(crate) initial_capital: f64,
    /// 비용: 생략 = 비용 기본표(`backtester::costs`), 값(0 포함) = 사용자 입력.
    /// 수수료 기본값은 `broker`(증권사 id)가 있어야 정해진다. 슬리피지 생략 = 0.
    #[serde(default)]
    pub(crate) broker: Option<String>,
    #[serde(default)]
    pub(crate) commission_rate: Option<f64>,
    #[serde(default)]
    pub(crate) tax_rate: Option<f64>,
    #[serde(default)]
    pub(crate) slippage: Option<f64>,
    #[serde(default)]
    pub(crate) oos_fraction: Option<f64>,
    #[serde(default)]
    pub(crate) bootstrap_samples: u32,
    #[serde(default = "default_validation_seed")]
    pub(crate) validation_seed: u64,
    #[serde(default = "default_ruin_fraction")]
    pub(crate) ruin_fraction: f64,
    #[serde(default)]
    pub(crate) max_volume_participation_pct: Option<f64>,
    /// 하위 호환으로 받되 무시한다 — 결과의 fee_schedule 은 실제 적용한 비용에서 정한다.
    #[serde(default, rename = "fee_schedule")]
    pub(crate) _fee_schedule: Option<String>,
    #[serde(default = "default_fill_model")]
    pub(crate) fill_model: String,
    #[serde(default)]
    pub(crate) book_snapshots:
        BTreeMap<String, BTreeMap<String, backtester::HistoricalBookSnapshot>>,
    #[serde(default = "default_portfolio_allocation")]
    pub(crate) portfolio_allocation: String,
    #[serde(default)]
    pub(crate) rebalance_every_bars: Option<usize>,
    /// BT #82-B: periodically re-screened (point-in-time) universe. Replaces `symbols`.
    #[serde(default)]
    pub(crate) dynamic_universe: Option<backtester::dynamic_universe::DynamicUniverseConfig>,
    #[serde(default)]
    pub(crate) feature_observations:
        BTreeMap<String, Vec<backtester::HistoricalFeatureObservation>>,
    #[serde(default = "default_membership_mode")]
    pub(crate) membership_mode: String,
    #[serde(default = "default_backtest_interval")]
    pub(crate) interval: String,
    /// kr(default) | us. Required to keep store/bounds/session independent of
    /// whether the graph happens to request a benchmark.
    #[serde(default)]
    pub(crate) market: String,
    /// 비교 지수. 생략·`auto` = 시장별 기본. kospi/kospi200/kosdaq(국장), spx/comp(미장).
    #[serde(default)]
    pub(crate) benchmark_target: Option<String>,
    #[serde(default)]
    pub(crate) session: Option<String>,
    /// Trading venue for historical bars: krx(default) | nxt | unified.
    #[serde(default)]
    pub(crate) venue: Option<String>,
    #[serde(default)]
    pub(crate) param_overrides: BTreeMap<String, Value>,
    /// Deterministic Cartesian parameter grid. Empty keeps a single run.
    #[serde(default)]
    pub(crate) parameter_grid: BTreeMap<String, Vec<Value>>,
    /// sharpe(기본) | sortino | calmar | total_return | profit_factor. 모르는 값은 거절한다.
    #[serde(default)]
    pub(crate) optimization_objective: Option<String>,
    /// 구간별 재최적화 워크포워드. 생략하면 켜지지 않는다.
    #[serde(default)]
    pub(crate) walk_forward: Option<backtester::optimization::WalkForwardRequest>,
    #[serde(default = "default_grid_candidates")]
    pub(crate) max_grid_candidates: usize,
    #[serde(default = "default_grid_parallelism")]
    pub(crate) max_grid_parallelism: usize,
    // Legacy fields remain wire-compatible but are deliberately ignored. Backtest
    // data preparation must not depend on KIS mode or an access token.
    #[serde(default, rename = "mode")]
    pub(crate) _mode: String,
    #[serde(default, rename = "access_token")]
    pub(crate) _access_token: Option<String>,
}

fn default_backtest_interval() -> String {
    "1d".to_string()
}

fn default_validation_seed() -> u64 {
    42
}
fn default_ruin_fraction() -> f64 {
    0.5
}
fn default_membership_mode() -> String {
    "warn".to_string()
}
fn default_fill_model() -> String {
    "candle_close".to_string()
}
fn default_portfolio_allocation() -> String {
    "equal_static".to_string()
}
fn default_grid_candidates() -> usize {
    32
}
fn default_grid_parallelism() -> usize {
    2
}

fn expand_parameter_grid(
    base: &BTreeMap<String, Value>,
    grid: &BTreeMap<String, Vec<Value>>,
    maximum: usize,
) -> Result<Vec<BTreeMap<String, Value>>, String> {
    if grid.is_empty() {
        return Ok(vec![base.clone()]);
    }
    let maximum = maximum.clamp(1, 64);
    let mut rows = vec![base.clone()];
    for (name, values) in grid {
        if name.trim().is_empty() || values.is_empty() {
            return Err("탐색할 설정 항목과 값을 하나 이상 입력해 주세요.".to_string());
        }
        let mut next = Vec::new();
        for row in &rows {
            for value in values {
                let mut candidate = row.clone();
                candidate.insert(name.clone(), value.clone());
                next.push(candidate);
                if next.len() > maximum {
                    return Err(format!("탐색할 설정 조합은 최대 {maximum}개입니다. 범위를 줄여 주세요."));
                }
            }
        }
        rows = next;
    }
    Ok(rows)
}

/// 백테스트로 **검증할 수 없는** 조합을 막는 공용 가드.
///
/// `strategy_id` 경로와 `yaml_content` 경로가 각자 가드를 들고 있다가 갈라졌다.
/// yaml 쪽만 "다중 시계열은 Rust 그래프 런타임이 네이티브로 돌린다"로 갱신되고
/// strategy_id 쪽은 옛 거부문이 남아, **같은 전략이 파일로 넣으면 되고 저장된 id 로
/// 넣으면 안 되는** 상태였다.
/// 두 경로가 같은 답을 내도록 한 곳에 모은다.
pub(crate) fn historical_replay_unsupported_reason(
    plan: Option<&graph_runtime::model::RuntimeGraphPlan>,
    base_timeframe: &str,
    market: &str,
) -> Option<String> {
    if let Some(plan) = plan {
        if market.eq_ignore_ascii_case("us") && graph_runtime::model::plan_uses_investor_flow(plan) {
            return Some(graph_runtime::model::INVESTOR_FLOW_MARKET_UNSUPPORTED.to_string());
        }
        if let Err(error) = backtester::validate_series_targets(plan, base_timeframe, market) {
            return Some(error);
        }
        if let Err(error) = graph_runtime::model::validate_daily_moving_average_periods(plan, base_timeframe) {
            return Some(error);
        }
    }

    if let Some(reason) = plan.and_then(backtester::historical_unsupported_reason) {
        return Some(reason);
    }
    None
}

// 사용자 안내 규칙과 문구의 정본은 LEAN 과 같은 파일 하나다(규칙 설명은 그 파일의 policy).
const USER_ERRORS_JSON: &str = include_str!("../../backtester/lean_backend/backtest_user_errors.json");

#[derive(Deserialize)]
struct UserErrors {
    job_prefix: String,
    generic: BTreeMap<String, String>,
    codes: BTreeMap<String, String>,
}

fn user_errors() -> &'static UserErrors {
    static TABLE: std::sync::OnceLock<UserErrors> = std::sync::OnceLock::new();
    TABLE.get_or_init(|| serde_json::from_str(USER_ERRORS_JSON).expect("backtest_user_errors.json"))
}

/// Where an uncoded reason surfaces; picks the generic guidance.
#[derive(Clone, Copy)]
pub(crate) enum ErrorPath {
    Preflight,
    StrategyRead,
    Job,
}

/// Split `CODE: detail`. A symbol prefix such as `005930:` or `AAPL:` is not a code.
fn reason_code(reason: &str) -> (Option<&str>, &str) {
    let (prefix, detail) = reason.split_once(':').unwrap_or((reason, ""));
    let upper_code = prefix.split('_').count() > 1
        && prefix.starts_with(|c: char| c.is_ascii_uppercase())
        && prefix.split('_').all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit()));
    if upper_code || user_errors().codes.contains_key(prefix) {
        (Some(prefix), detail.trim())
    } else {
        (None, reason.trim())
    }
}

fn is_user_sentence(text: &str) -> bool {
    let body = match text.split_once(": ") {
        Some((symbol, rest))
            if (1..=12).contains(&symbol.len())
                && symbol.starts_with(|c: char| c.is_ascii_uppercase() || c.is_ascii_digit())
                && symbol.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'.' || b == b'-') => rest,
        _ => text,
    };
    body.starts_with(|c: char| ('가'..='힣').contains(&c)) && !has_internal_trace(body)
}

/// Internal diagnostics inside Korean text (same rule as LEAN `_has_internal_trace`):
/// codes/snake_case keys, paths, file names, stack or exception markers, URLs.
fn has_internal_trace(text: &str) -> bool {
    const MARKERS: [&str; 8] = ["`", "://", "Traceback", "Error", "Exception", "panicked", "()", "line "];
    const FILE_SUFFIXES: [&str; 8] = [".py", ".rs", ".yaml", ".yml", ".json", ".csv", ".parquet", ".log"];
    if MARKERS.iter().any(|marker| text.contains(marker)) {
        return true;
    }
    text.split_whitespace().any(|token| {
        let bare = token.trim_matches(|c: char| "()[]{}<>\"',.:;".contains(c));
        bare.starts_with('/')
            || bare.matches('/').count() >= 2
            || FILE_SUFFIXES.iter().any(|suffix| bare.ends_with(suffix))
            || token
                .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
                .any(|word| word.contains('_') && word.chars().any(|c| c.is_ascii_alphabetic()))
    })
}

/// (error_code, message) shown to the user; same rule and table as LEAN `user_error`.
pub(crate) fn user_error(reason: &str, path: ErrorPath) -> (Option<String>, String) {
    let table = user_errors();
    let (code, detail) = reason_code(reason);
    let generic = &table.generic[match path {
        ErrorPath::Preflight => "preflight",
        ErrorPath::StrategyRead => "strategy_read",
        ErrorPath::Job => "job",
    }];
    let message = if code == Some("INVESTOR_FLOW_UNAVAILABLE") && is_user_sentence(detail) {
        // Period coverage guidance (requested vs stored) is already user-facing;
        // keep it instead of replacing it with the fixed table sentence.
        if matches!(path, ErrorPath::Job) {
            format!("{}{detail}", table.job_prefix)
        } else {
            detail.to_string()
        }
    } else {
        match code.and_then(|code| table.codes.get(code)) {
            Some(template) => {
                let message = if matches!(code, Some("KRX_FINALITY_PENDING" | "KRX_REIMPORT_REQUIRED" | "KRX_PROOF_UNAVAILABLE")) {
                    let Some((symbol, day)) = detail.split_once(": ").filter(|(symbol, day)|
                        symbol.len() == 6 && symbol.bytes().all(|c| c.is_ascii_alphanumeric())
                        && day.len() == 10 && chrono::NaiveDate::parse_from_str(day, "%Y-%m-%d")
                            .is_ok_and(|date| date.to_string() == *day)) else {
                        return (code.map(str::to_string), generic.clone());
                    };
                    template.replace("{symbol}", symbol).replace("{date}", day)
                } else { template.clone() };
                if matches!(path, ErrorPath::Job) { format!("{}{message}", table.job_prefix) } else { message }
            },
            None if is_user_sentence(detail) => detail.to_string(),
            None => generic.clone(),
        }
    };
    (code.map(str::to_string), message)
}

fn rejection(reason: &str, path: ErrorPath) -> Json<Value> {
    warn!(reason, "backtest preflight rejected");
    let (code, message) = user_error(reason, path);
    let mut payload = json!({"success": false, "message": message});
    if let Some(code) = code { payload["error_code"] = json!(code); }
    Json(payload)
}

const INTRADAY_BENCHMARK_NOTICE: &str =
    "분봉 벤치마크 없음: 요청 구간의 분봉 지수 데이터가 없어 알파·베타 및 비교 곡선을 산출하지 않습니다.";

fn preflight_rejection(reason: &str) -> Json<Value> {
    rejection(reason, ErrorPath::Preflight)
}

fn strategy_read_rejection(reason: &str) -> Json<Value> {
    rejection(reason, ErrorPath::StrategyRead)
}

fn fail_job(state: &EngineState, job_id: &str, reason: &str) {
    // 사용자 취소로 중단된 작업은 `cancelled` 로 이미 확정됐다. 실패로 바꾸지 않는다.
    if reason.contains(backtester::BACKTEST_CANCELLED) {
        return;
    }
    warn!(reason, "backtest job failed");
    let (code, message) = user_error(reason, ErrorPath::Job);
    state.backtest_jobs.fail(job_id, code.as_deref(), &message);
}

pub(crate) async fn backtest_run(
    State(state): State<Arc<EngineState>>,
    Json(mut req): Json<BacktestRunRequest>,
) -> Json<Value> {
    // Only user-visible simulation inputs; legacy access_token/mode are excluded.
    let input_settings = json!({
        "strategy_id": req.strategy_id, "yaml_content": req.yaml_content,
        "symbols": req.symbols, "start_date": req.start_date, "end_date": req.end_date,
        "interval": req.interval, "initial_capital": req.initial_capital,
        "market": req.market, "session": req.session, "venue": req.venue,
        "benchmark_target": req.benchmark_target,
        "broker": req.broker, "commission_rate": req.commission_rate,
        "tax_rate": req.tax_rate, "slippage": req.slippage,
        "param_overrides": req.param_overrides, "parameter_grid": req.parameter_grid,
        "optimization_objective": req.optimization_objective, "walk_forward": req.walk_forward,
        "oos_fraction": req.oos_fraction, "bootstrap_samples": req.bootstrap_samples,
        "validation_seed": req.validation_seed, "max_volume_participation_pct": req.max_volume_participation_pct,
        "membership_mode": req.membership_mode, "portfolio_allocation": req.portfolio_allocation,
        "rebalance_every_bars": req.rebalance_every_bars, "dynamic_universe": req.dynamic_universe
    });
    let market = if req.market.trim().is_empty() {
        "kr"
    } else {
        req.market.trim()
    };
    if !matches!(market.to_ascii_lowercase().as_str(), "kr" | "us") {
        return Json(json!({"success": false, "message": "국내 주식 또는 미국 주식을 선택해 주세요."}));
    }
    let us = market.eq_ignore_ascii_case("us");
    // 다른 시장·모르는 비교 지수는 조용히 기본값으로 바꾸지 않고 거절한다.
    if let Err(message) = backtester::ResultBenchmark::resolve(
        if us { "us" } else { "kr" },
        &[],
        &BTreeMap::new(),
        backtester::CandleInterval::Daily,
        req.benchmark_target.as_deref(),
    ) {
        let text = message.trim_start_matches("BENCHMARK_TARGET_INVALID: ").to_string();
        return Json(json!({"success": false, "error_code": "BENCHMARK_TARGET_INVALID", "message": format!("비교 지수를 확인해 주세요. {text}")}));
    }
    let mut dynamic_membership = None;
    if let Some(config) = req.dynamic_universe.clone() {
        match resolve_dynamic_universe(&state.data_root, &req, config, market, us).await {
            Ok((pool, handle)) => {
                req.symbols = pool;
                dynamic_membership = Some(handle);
            }
            Err(message) => {
                return Json(json!({"success": false, "error_code": "DYNAMIC_UNIVERSE_REJECTED", "message": message}));
            }
        }
    }
    // A dynamic pool is capped by MAX_DYNAMIC_CANDIDATES (checked in preflight).
    let symbol_cap = if dynamic_membership.is_some() { backtester::dynamic_universe::MAX_DYNAMIC_CANDIDATES } else { MAX_BACKTEST_SYMBOLS };
    if let Err(message) = validate_backtest_inputs_capped(
        &req.symbols,
        symbol_cap,
        req.initial_capital,
        &req.start_date,
        &req.end_date,
        us,
    ) {
        return Json(json!({"success": false, "message": message}));
    }
    let interval = if us {
        match backtester::CandleInterval::parse(&req.interval) {
            Ok(interval) => Some(interval),
            Err(_error) => return Json(json!({"success": false, "message": "지원하지 않는 캔들 주기입니다. 주기를 다시 선택해 주세요."})),
        }
    } else {
        None
    };
    let selected_session = req.session.as_deref().map(str::trim);
    if selected_session.is_none() && !interval.is_some_and(backtester::CandleInterval::is_intraday) {
        return Json(json!({"success": false, "message": "거래 시간대를 선택해 주세요."}));
    }
    if let Some(session) = selected_session {
        let session_name = session.to_string();
        let definition = match tokio::task::spawn_blocking(move || {
            crate::session_evaluation::SessionContracts::load()
                .map_err(|error| error.to_string())
                .and_then(|contracts| contracts.session(&session_name).cloned())
        })
        .await
        {
            Ok(Ok(definition)) => definition,
            Ok(Err(_)) | Err(_) => return Json(json!({"success":false,"message":"거래 시간대 정보를 확인할 수 없습니다. 시간대를 다시 선택하고, 계속 실패하면 운영자 런북에 따라 코어 엔진 상태를 점검해 주세요."})),
        };
        if definition.is_us() != us {
            return Json(json!({
                "success": false,
                "message": "시장과 거래 시간대가 맞지 않습니다. 실행 조건을 확인해 주세요."
            }));
        }
        if us {
            use crate::us_session::{AFTER, DAYTIME, PREMARKET, REGULAR};
            if !matches!(crate::us_session::parse_session_token(Some(session)), Some(REGULAR | PREMARKET | AFTER | DAYTIME)) {
                return Json(json!({"success": false, "message": "미국 주식 거래 시간대를 선택해 주세요."}));
            }
        } else {
            let expected =
                match crate::candle_store::normalize_venue(req.venue.as_deref().unwrap_or("krx")) {
                    "nxt" => "NX",
                    "unified" => "UN",
                    _ => "J",
                };
            if !session.eq_ignore_ascii_case(expected) {
                return Json(json!({
                    "success": false,
                    "message": "국내 주식 거래소와 거래 시간대가 맞지 않습니다. 실행 조건을 확인해 주세요."
                }));
            }
        }
    }
    for (symbol, rows) in &req.feature_observations {
        if symbol.trim().is_empty() {
            return Json(
                json!({"success": false, "message": "추가 지표 데이터의 종목이 비어 있습니다. 종목을 지정해 주세요."}),
            );
        }
        for row in rows {
            if row.field.trim().is_empty()
                || row.source.trim().is_empty()
                || !row.value.is_finite()
                || row.published_at <= 0
                || row.available_at < row.published_at
            {
                return Json(json!({
                    "success": false,
                    "message": format!(
                        "{symbol}: 추가 지표 데이터의 값이나 공개 시각이 올바르지 않습니다. 데이터를 확인해 주세요."
                    )
                }));
            }
        }
    }
    if !matches!(req.fill_model.as_str(), "" | "candle_close" | "next_bar_open" | "intraday_hl" | "order_book") {
        return Json(
            json!({"success": false, "message": "체결 방식을 캔들 종가·다음 봉 시가·장중 고저·호가 기준 중에서 선택해 주세요."}),
        );
    }
    if req.fill_model == "order_book" && req.book_snapshots.is_empty() {
        return Json(json!({
            "success": false,
            "message": "호가 기준 체결에는 시각별 호가 데이터가 필요합니다. 데이터를 추가하거나 체결 방식을 변경해 주세요."
        }));
    }
    if !matches!(req.portfolio_allocation.as_str(), "equal_static" | "equal_rebalance" | "shared_cash" | "dynamic_universe") {
        return Json(
            json!({"success": false, "message": "자본 배분 방식을 균등 고정, 주기적 균등 리밸런싱, 공유 현금 중에서 선택해 주세요."}),
        );
    }
    if let Some(fraction) = req.oos_fraction {
        if !valid_oos_fraction(fraction) {
            return Json(json!({"success": false, "message": OOS_FRACTION_INVALID}));
        }
    }
    let objective = match backtester::optimization::Objective::parse(req.optimization_objective.as_deref()) {
        Ok(objective) => objective,
        Err(error) => return optimization_rejection(error),
    };
    let walk_forward = match req.walk_forward.as_ref().map(backtester::optimization::validate_walk_forward).transpose() {
        Ok(spec) => spec,
        Err(error) => return optimization_rejection(error),
    };
    if let Err(error) = backtester::optimization::validate_risk_overrides(
        req.param_overrides
            .iter()
            .map(|(key, value)| (key, vec![value]))
            .chain(req.parameter_grid.iter().map(|(key, values)| (key, values.iter().collect()))),
    ) {
        return optimization_rejection(error);
    }
    if req.portfolio_allocation == "dynamic_universe" && req.dynamic_universe.is_none() {
        return Json(json!({"success": false, "error_code": "DYNAMIC_UNIVERSE_REJECTED", "message": "동적 유니버스 설정(dynamic_universe)이 필요합니다."}));
    }
    if req.portfolio_allocation == "equal_rebalance"
        && req.rebalance_every_bars.unwrap_or_default() == 0
    {
        return Json(
            json!({"success": false, "message": "재배분 주기는 1개 이상의 캔들로 설정해 주세요."}),
        );
    }
    let (costs, krx_instruments) = {
        let state_for_costs = Arc::clone(&state);
        let req_for_costs = req.clone();
        let market_for_costs = market.to_string();
        match tokio::task::spawn_blocking(move || {
            resolve_request_costs(&state_for_costs, &req_for_costs, &market_for_costs)
        })
        .await
        {
            Ok(Ok(resolved)) => resolved,
            Ok(Err(message)) => return preflight_rejection(&message),
            Err(_) => return Json(json!({
                "success": false,
                "message": "비용 기본표를 읽는 중 작업이 중단되었습니다. 잠시 후 다시 시도해 주세요."
            })),
        }
    };
    let yaml_content = req.yaml_content.trim();
    if yaml_content.is_empty() && req.strategy_id.trim().is_empty() {
        return Json(json!({
            "success": false,
            "message": "전략을 선택하거나 전략 파일을 올려 주세요.",
        }));
    }
    let membership_evidence = {
        let data_root = state.data_root.clone();
        let symbols = req.symbols.clone();
        let start = req.start_date.clone();
        let end = req.end_date.clone();
        let mode = req.membership_mode.clone();
        let us_market = us;
        match tokio::task::spawn_blocking(move || {
            membership_evidence_for_market(us_market, &data_root, &symbols, &start, &end, &mode)
        })
        .await
        {
            Ok(Ok(evidence)) => evidence,
            Ok(Err(error)) => {
                warn!("backtest membership evidence unavailable: {error}");
                membership_unavailable_evidence(
                    &req.symbols,
                    &req.start_date,
                    &req.end_date,
                    format!("{error:#}"),
                )
            }
            Err(error) => {
                warn!("backtest membership evidence worker failed: {error}");
                membership_unavailable_evidence(
                    &req.symbols,
                    &req.start_date,
                    &req.end_date,
                    format!("membership worker failed: {error}"),
                )
            }
        }
    };

    // 인라인 YAML 과 저장 전략은 같은 탐색 경로(그리드·risk.* 오버라이드·워크포워드)를 탄다.
    let strategy_doc = if !yaml_content.is_empty() {
        let yaml_for_parse = req.yaml_content.clone();
        match tokio::task::spawn_blocking(move || {
            parser::parse_yaml_str(&yaml_for_parse).map_err(|err| err.to_string())
        })
        .await
        {
            Ok(Ok(doc)) => doc,
            Ok(Err(message)) => return strategy_read_rejection(&message),
            Err(error) => return Json(json!({
                "success": false,
                "message": format!("전략 파일을 읽는 중 작업이 중단되었습니다. 잠시 후 다시 시도해 주세요. ({error})")
            })),
        }
    } else {
        let state_for_strategy = Arc::clone(&state);
        let strategy_id_for_read = req.strategy_id.clone();
        match tokio::task::spawn_blocking(move || {
            load_strategy_doc(&state_for_strategy, &strategy_id_for_read).map_err(|err| err.to_string())
        })
        .await
        {
            Ok(Ok(doc)) => doc,
            Ok(Err(message)) => return strategy_read_rejection(&message),
            Err(error) => return Json(json!({
                "success": false,
                "message": format!("전략 파일을 읽는 중 작업이 중단되었습니다. 잠시 후 다시 시도해 주세요. ({error})")
            })),
        }
    };
    let strategy_id = if !req.strategy_id.trim().is_empty() {
        req.strategy_id.trim().to_string()
    } else {
        format!("inline:{}", strategy_doc.metadata.name)
    };
    let candidate_params = match expand_parameter_grid(
        &req.param_overrides,
        &req.parameter_grid,
        req.max_grid_candidates,
    ) {
        Ok(rows) => rows,
        Err(message) => return preflight_rejection(&message),
    };
    let search = walk_forward.is_some() || candidate_params.len() > 1;
    if search && walk_forward.is_none() && req.oos_fraction.is_none() {
        return Json(json!({
            "success": false,
            "message": "설정값 탐색에 사용할 검증 구간 비율을 지정해 주세요."
        }));
    }
    let mut prepared = Vec::with_capacity(candidate_params.len());
    for params in candidate_params {
        let (buy, sell, graph_plan) = match prepare_candidate(&strategy_doc, &params, &req.interval, &req.risk_policy, &market.to_ascii_lowercase(), req.venue.as_deref()) {
            Ok(prepared) => prepared,
            Err(message) => return preflight_rejection(&message),
        };
        if let Some(message) = session_context_rejection(graph_plan.as_ref(), req.session.as_deref()) {
            return Json(json!({"success": false, "message": message}));
        }
        // 포트폴리오 위험 규칙은 단일 현금 풀 원장에서만 지킬 수 있다. 여러 종목을 종목별 독립 자본(균등 고정)으로
        // 돌리면 한도가 조용히 무시되므로 명시적으로 거절한다(엔진 `run` 이 같은 규칙을 한 번 더 막는다).
        if req.dynamic_universe.is_none()
            && req.symbols.len() >= 2
            && req.portfolio_allocation == "equal_static"
            && graph_plan.as_ref().is_some_and(|plan| plan.has_portfolio_risk_rules())
        {
            return preflight_rejection(backtester::PORTFOLIO_RISK_NEEDS_SHARED_CASH);
        }
        prepared.push((params, buy, sell, graph_plan));
    }
    let request = backtester::RunRequest {
        provider_gap_context: None,
        bar_settlements: BTreeMap::new(),
        krx_instruments: krx_instruments.clone(),
        strategy_id,
        strategy_name: strategy_doc.metadata.name.clone(),
        symbols: req.symbols.clone(),
        start_date: req.start_date.clone(),
        end_date: req.end_date.clone(),
        interval: req.interval.clone(),
        market: market.to_ascii_lowercase(),
        benchmark_target: backtester::ResultBenchmark::normalize_target(req.benchmark_target.as_deref()),
        session: req.session.clone(),
        venue: req.venue.clone(),
        initial_capital: req.initial_capital,
        commission_rate: 0.0,
        tax_rate: 0.0,
        slippage: costs.slippage,
        costs: Some(costs.clone()),
        oos_fraction: req.oos_fraction,
        bootstrap_samples: req.bootstrap_samples,
        validation_seed: req.validation_seed,
        ruin_fraction: req.ruin_fraction,
        max_volume_participation_pct: req.max_volume_participation_pct,
        fee_schedule: Some(costs.fee_schedule.clone()),
        fill_model: req.fill_model.clone(),
        book_snapshots: req.book_snapshots.clone(),
        portfolio_allocation: if req.dynamic_universe.is_some() { "dynamic_universe".into() } else { req.portfolio_allocation.clone() },
        rebalance_every_bars: req.rebalance_every_bars,
        dynamic_universe: req.dynamic_universe.clone(),
        dynamic_membership,
        membership_mode: req.membership_mode.clone(),
        membership_evidence,
        feature_observations: req.feature_observations.clone(),
        cancel_token: None,
    };
    if let Some(spec) = walk_forward {
        let (Some(start), Some(end)) = (parse_backtest_date(&req.start_date), parse_backtest_date(&req.end_date)) else {
            return Json(json!({"success": false, "message": "시작일과 종료일을 올바른 날짜로 입력해 주세요."}));
        };
        let windows = match backtester::optimization::plan_folds(spec, start, end) {
            Ok(windows) => windows,
            Err(error) => return optimization_rejection(error),
        };
        return enqueue_walk_forward_job(
            state,
            request,
            prepared,
            WalkForwardPlan { spec, objective, windows },
            req.max_grid_parallelism.clamp(1, 4),
            input_settings,
        );
    }
    if search {
        return enqueue_backtest_grid_job(
            state,
            request,
            prepared,
            objective,
            req.max_grid_parallelism.clamp(1, 4),
            input_settings,
        );
    }
    let (_, buy, sell, graph_plan) = prepared.into_iter().next().expect("one candidate");
    enqueue_backtest_job(state, request, buy, sell, graph_plan, input_settings)
}

/// BT #82-B preflight: validates the config, resolves the candidate pool (hard
/// capped) and builds the point-in-time membership proof. Every failure is an
/// explicit rejection; nothing falls back to a non-PIT universe.
async fn resolve_dynamic_universe(
    data_root: &str,
    req: &BacktestRunRequest,
    config: backtester::dynamic_universe::DynamicUniverseConfig,
    market: &str,
    us: bool,
) -> Result<(Vec<String>, backtester::dynamic_universe::MembershipHandle), String> {
    if req.portfolio_allocation == "equal_rebalance" {
        return Err("동적 유니버스는 정적 주기 리밸런싱(equal_rebalance)과 함께 쓸 수 없습니다.".into());
    }
    if req.portfolio_allocation == "shared_cash" {
        return Err("동적 유니버스는 자체 주기 재선정 원장을 쓰므로 공유 현금 배분과 함께 선택할 수 없습니다.".into());
    }
    let requested: Vec<String> = req.symbols.iter().map(|s| s.trim().to_string()).collect();
    if !matches!(backtester::CandleInterval::parse(&req.interval), Ok(backtester::CandleInterval::Daily)) {
        return Err("DYNAMIC_UNIVERSE_INTERVAL: 동적 유니버스는 일봉(1d)에서만 지원합니다.".into());
    }
    config.validate(market)?;
    let start = parse_backtest_date(&req.start_date)
        .ok_or_else(|| "시작일 형식이 올바르지 않습니다(YYYY-MM-DD).".to_string())?;
    let end = parse_backtest_date(&req.end_date)
        .ok_or_else(|| "종료일 형식이 올바르지 않습니다(YYYY-MM-DD).".to_string())?;
    if start > end {
        return Err("시작일은 종료일보다 늦을 수 없습니다.".to_string());
    }
    let root = data_root.to_string();
    tokio::task::spawn_blocking(move || {
        // `symbols` and `candidate_symbols` both name the candidate pool; when both
        // are present they must agree. Neither = the period-overlapping historical ledger pool (hard capped).
        let listed: Option<Vec<String>> = config.candidate_symbols.as_ref().map(|symbols| symbols.iter().map(|s| s.trim().to_string()).collect());
        let (pool, user_selected): (Vec<String>, bool) = match (listed, requested.is_empty()) {
            (Some(listed), true) => (listed, true),
            (None, false) => (requested, true),
            (Some(listed), false) => {
                let (a, b): (std::collections::BTreeSet<_>, std::collections::BTreeSet<_>) = (listed.iter().collect(), requested.iter().collect());
                if a != b {
                    return Err("symbols와 dynamic_universe.candidate_symbols가 서로 다릅니다. 한쪽만 지정해 주세요.".to_string());
                }
                (listed, true)
            }
            (None, true) => (screener::dynamic_candidate_pool(&root, !us, start, end)?, false),
        };
        if pool.is_empty() {
            return Err("DYNAMIC_UNIVERSE_EMPTY_POOL: 후보 종목이 없습니다. candidate_symbols를 지정해 주세요.".to_string());
        }
        if pool.len() > backtester::dynamic_universe::MAX_DYNAMIC_CANDIDATES {
            return Err(format!(
                "DYNAMIC_UNIVERSE_CANDIDATE_LIMIT: 후보 종목은 최대 {}개입니다({}개). candidate_symbols로 줄여 주세요.",
                backtester::dynamic_universe::MAX_DYNAMIC_CANDIDATES,
                pool.len()
            ));
        }
        let (proof, mut provenance) = screener::pit_membership_proof(&root, !us, &pool)?;
        if user_selected {
            provenance.candidate_pool_source = "user_selected".into();
            let user_caveat = "사용자가 직접 지정한 후보군으로만 선별했습니다. 당시 상장돼 있었으나 후보군에 빠진 종목(상장폐지 종목 포함)은 반영되지 않아 생존 편향이 남을 수 있습니다.";
            provenance.survivorship_note = Some(match provenance.survivorship_note.take() {
                Some(existing) => format!("{user_caveat} {existing}"),
                None => user_caveat.to_string(),
            });
        }
        Ok((pool, backtester::dynamic_universe::MembershipHandle::with_provenance(proof, provenance)))
    })
    .await
    .map_err(|e| format!("동적 유니버스 준비 작업이 중단되었습니다: {e}"))?
}

fn optimization_rejection(error: backtester::optimization::OptimizationError) -> Json<Value> {
    warn!(code = error.code, message = %error.message, "backtest optimization request rejected");
    Json(json!({"success": false, "message": error.message, "error_code": error.code}))
}

/// 후보 하나의 `risk.*` 오버라이드를 위험 관리 정책에 얹고 전략 파라미터와 분리해 준비한다.
fn prepare_candidate(
    doc: &parser::KisStrategy,
    params: &BTreeMap<String, Value>,
    interval: &str,
    base: &graph_runtime::risk_policy::JobRiskPolicy,
    market: &str,
    venue: Option<&str>,
) -> Result<PreparedStrategy, String> {
    let (strategy_params, risk_patch) =
        backtester::optimization::split_risk_overrides(params).map_err(|e| format!("{}: {}", e.code, e.message))?;
    let mut policy = base.clone();
    policy.risk = backtester::optimization::merge_risk_patch(base.risk.as_ref(), &risk_patch);
    prepare_risk_strategy_on(doc, &strategy_params, interval, &policy, market, venue)
}

const OOS_FRACTION_INVALID: &str = "검증 구간 비율은 0.05 이상 0.9 이하의 숫자로 입력해 주세요.";
pub(crate) const SESSION_CONTEXT_REQUIRED: &str = "거래 시간대 조건을 사용하는 전략은 거래 시간대를 선택해 주세요.";

fn valid_oos_fraction(value: f64) -> bool {
    value.is_finite() && (0.05..=0.9).contains(&value)
}

/// 거래 시간대가 필요한 전략인데 선택된 시간대가 없으면 거절 문구를 돌려준다.
fn session_context_rejection(
    plan: Option<&graph_runtime::model::RuntimeGraphPlan>,
    session: Option<&str>,
) -> Option<&'static str> {
    let missing = session.map(str::trim).is_none_or(str::is_empty);
    (missing && plan.is_some_and(|plan| plan.requires_session_context())).then_some(SESSION_CONTEXT_REQUIRED)
}

/// 프리플라이트 입력 상한. 목록·자본·기간을 실행 전에 거부해 무의미한 작업을 막는다.
const MAX_BACKTEST_SYMBOLS: usize = 100;

fn parse_backtest_date(value: &str) -> Option<chrono::NaiveDate> {
    chrono::NaiveDate::parse_from_str(value.trim(), "%Y-%m-%d")
        .ok()
        .or_else(|| chrono::NaiveDate::parse_from_str(value.trim(), "%Y%m%d").ok())
}

fn validate_backtest_inputs(
    symbols: &[String],
    initial_capital: f64,
    start_date: &str,
    end_date: &str,
    us: bool,
) -> Result<(), String> {
    validate_backtest_inputs_capped(symbols, MAX_BACKTEST_SYMBOLS, initial_capital, start_date, end_date, us)
}

fn validate_backtest_inputs_capped(
    symbols: &[String],
    max_symbols: usize,
    initial_capital: f64,
    start_date: &str,
    end_date: &str,
    us: bool,
) -> Result<(), String> {
    if symbols.is_empty() {
        return Err("백테스트할 종목을 하나 이상 선택해 주세요.".to_string());
    }
    if symbols.len() > max_symbols {
        return Err(format!(
            "백테스트 종목은 최대 {max_symbols}개까지 선택할 수 있습니다."
        ));
    }
    let mut seen = std::collections::BTreeSet::new();
    for symbol in symbols {
        let key = if us {
            symbol.trim().to_ascii_uppercase()
        } else {
            symbol.trim().to_string()
        };
        if key.is_empty() {
            return Err("종목 코드가 비어 있습니다. 종목을 다시 선택해 주세요.".to_string());
        }
        if !seen.insert(key) {
            return Err("같은 종목이 두 번 들어 있습니다. 종목을 다시 선택해 주세요.".to_string());
        }
    }
    if !initial_capital.is_finite() || initial_capital <= 0.0 || initial_capital > 1e15 {
        return Err("초기 자본금은 0보다 큰 유한한 값으로 입력해 주세요.".to_string());
    }
    let start = parse_backtest_date(start_date)
        .ok_or_else(|| "시작일 형식이 올바르지 않습니다(YYYY-MM-DD).".to_string())?;
    let end = parse_backtest_date(end_date)
        .ok_or_else(|| "종료일 형식이 올바르지 않습니다(YYYY-MM-DD).".to_string())?;
    if start > end {
        return Err("시작일은 종료일보다 늦을 수 없습니다.".to_string());
    }
    Ok(())
}

/// 구성 이력을 읽지 못했을 때의 종목별 표시. 실행 자체는 계속한다(경고).
/// US requests are attributed by the US identity map only; the KR ledgers are
/// never opened for them.
pub(crate) fn membership_evidence_for_market(
    us: bool,
    data_root: &str,
    symbols: &[String],
    start: &str,
    end: &str,
    mode: &str,
) -> anyhow::Result<Vec<crate::master::PointInTimeMembershipEvidence>> {
    if us {
        crate::master::us_point_in_time_membership_evidence(data_root, symbols, start, end, mode)
    } else {
        crate::master::point_in_time_membership_evidence(data_root, symbols, start, end, mode)
    }
}

fn membership_unavailable_evidence(
    symbols: &[String],
    start_date: &str,
    end_date: &str,
    reason: String,
) -> Vec<crate::master::PointInTimeMembershipEvidence> {
    symbols
        .iter()
        .map(|symbol| crate::master::PointInTimeMembershipEvidence {
            symbol: symbol.clone(),
            status: "ledger_unavailable".into(),
            reason: reason.clone(),
            generation: None,
            requested_start: start_date.to_string(),
            requested_end: end_date.to_string(),
            source: None,
            first_observed_date: None,
            last_observed_date: None,
            terminal_position_policy: None,
        })
        .collect()
}

/// 요청 비용을 비용 기본표로 해석한다. 정할 수 없으면 작업을 만들기 전에 거부한다.
fn resolve_request_costs(
    state: &EngineState,
    req: &BacktestRunRequest,
    market: &str,
) -> Result<(backtester::costs::ResolvedCosts, BTreeMap<String, backtester::krx_tick::KrxInstrument>), String> {
    let is_us = market.eq_ignore_ascii_case("us");
    let instruments = if is_us {
        BTreeMap::new()
    } else {
        backtester::krx_tick::load_instruments(&state.data_root, &req.symbols, &req.start_date, &req.end_date)
            .map_err(|e| e.to_string())?
    };
    let venue = crate::candle_store::normalize_venue(req.venue.as_deref().unwrap_or("krx"));
    // 미장 상품(ETF·ETN 분리)은 SEC·TAF 적용 상태를 정한다. 카탈로그가 없으면
    // 모든 종목이 미확인 → 비용은 붙이고 「예상 비용」으로 표시(면제·거부 아님).
    let us_catalog = if is_us { backtester::costs::load_us_catalog(&state.data_root) } else { BTreeMap::new() };
    let costs = backtester::costs::resolve(
        is_us,
        venue,
        &req.symbols,
        &instruments,
        &us_catalog,
        &req.start_date,
        &req.end_date,
        &backtester::costs::CostInputs {
            broker: req.broker.clone(),
            commission_rate: req.commission_rate,
            tax_rate: req.tax_rate,
            slippage: req.slippage,
        },
    )?;
    Ok((costs, instruments))
}

// Shared preflight for raw YAML, saved documents and each grid candidate.
type PreparedStrategy = (Option<dsl::Condition>, Option<dsl::Condition>, Option<graph_runtime::model::RuntimeGraphPlan>);
pub(crate) fn prepare_strategy(doc: &parser::KisStrategy, overrides: &BTreeMap<String, Value>, interval: &str, market: &str) -> Result<PreparedStrategy, String> {
    prepare_strategy_on(doc, overrides, interval, market, None)
}
/// `venue` (`krx` | `nxt` | `unified`) selects the Korean minute line of the reproducibility rule.
pub(crate) fn prepare_strategy_on(doc: &parser::KisStrategy, overrides: &BTreeMap<String, Value>, interval: &str, market: &str, venue: Option<&str>) -> Result<PreparedStrategy, String> {
    backtester::validate_historical_document(doc, overrides)?;
    let plan = graph_runtime::model::build_plan_from_strategy(doc, overrides)?;
    if let Some(error) = historical_replay_unsupported_reason(plan.as_ref(), interval, market) { return Err(error); }
    let (buy, sell) = if plan.is_some() { (None, None) } else {
        strategy::ensure_strategy_runtime_supported(doc)?;
        strategy::conditions_from_strategy_with_params(doc, overrides)?
    };
    crate::c1_preparation::preparation::validate_minute_reproducibility(interval, market, venue, [buy.as_ref(), sell.as_ref()], plan.as_ref())?;
    Ok((buy, sell, plan))
}

pub(crate) async fn backtest_jobs(State(state): State<Arc<EngineState>>) -> Json<Value> {
    Json(json!({
        "success": true,
        "data": state.backtest_jobs.list(),
    }))
}

pub(crate) async fn backtest_status(
    State(state): State<Arc<EngineState>>,
    Path(job_id): Path<String>,
) -> Json<Value> {
    match state.backtest_jobs.status(&job_id) {
        Some(status) => Json(json!({"success": true, "data": status})),
        None => Json(json!({"success": false, "message": "백테스트 작업을 찾을 수 없습니다. 실행 목록을 새로고침해 주세요."})),
    }
}

/// 성공 응답. `serde_json::Value`/`json!` 를 거치면 `serde_json::Map`(BTreeMap)이
/// `OrderedCurve` 의 epoch 오름차순 키를 사전순으로 뒤집으므로(11월 DST 폴백에서
/// `01:05-04:00 < 01:05-05:00 < 01:30-04:00` 로 섞인다) 타입 그대로 직렬화한다.
#[derive(serde::Serialize)]
struct BacktestResultResponse {
    success: bool,
    job_id: String,
    data: backtester::BacktestResult,
}

pub(crate) async fn backtest_result(
    State(state): State<Arc<EngineState>>,
    Path(job_id): Path<String>,
) -> Response {
    use axum::response::IntoResponse;
    match state.backtest_jobs.result(&job_id) {
        Some(data) => Json(BacktestResultResponse { success: true, job_id, data }).into_response(),
        None => Json(match state.backtest_jobs.status(&job_id) {
            Some(status) => json!({
                "success": false,
                "message": "백테스트 결과가 아직 준비되지 않았습니다. 작업 상태를 확인해 주세요.",
                "status": status,
            }),
            None => json!({"success": false, "message": "백테스트 작업을 찾을 수 없습니다. 실행 목록을 새로고침해 주세요."}),
        })
        .into_response(),
    }
}

pub(crate) async fn backtest_delete(
    State(state): State<Arc<EngineState>>,
    Path(job_id): Path<String>,
) -> Json<Value> {
    if state.backtest_jobs.remove(&job_id) {
        Json(json!({"success": true, "job_id": job_id}))
    } else {
        Json(json!({"success": false, "message": "백테스트 작업을 찾을 수 없습니다. 실행 목록을 새로고침해 주세요."}))
    }
}

/// `POST /api/backtest/:job_id/cancel` — 진행 중(`pending`/`running`) 작업만 취소한다.
/// 완료·실패·기취소 작업은 삭제·변경 없이 409, 없는 작업은 404.
pub(crate) async fn backtest_cancel(
    State(state): State<Arc<EngineState>>,
    Path(job_id): Path<String>,
) -> Response {
    use axum::response::IntoResponse;
    let (status, body) = match state.backtest_jobs.cancel(&job_id) {
        backtester::CancelOutcome::Cancelled => (
            StatusCode::OK,
            json!({"success": true, "job_id": job_id, "status": "cancelled"}),
        ),
        backtester::CancelOutcome::NotCancellable(state_name) => (
            StatusCode::CONFLICT,
            json!({"success": false, "job_id": job_id, "status": state_name, "message": "이미 끝난 백테스트는 취소할 수 없습니다. 실행 목록에서 상태를 확인해 주세요."}),
        ),
        backtester::CancelOutcome::NotFound => (
            StatusCode::NOT_FOUND,
            json!({"success": false, "message": "백테스트 작업을 찾을 수 없습니다. 실행 목록을 새로고침해 주세요."}),
        ),
    };
    (status, Json(body)).into_response()
}

#[derive(Debug, Deserialize)]
pub(crate) struct BacktestCompareRequest {
    left_job_id: String,
    right_job_id: String,
}

pub(crate) async fn backtest_compare(
    State(state): State<Arc<EngineState>>,
    Json(request): Json<BacktestCompareRequest>,
) -> Json<Value> {
    if let (Some(left), Some(right)) = (
        state.backtest_jobs.result(request.left_job_id.trim()),
        state.backtest_jobs.result(request.right_job_id.trim()),
    ) {
        return match backtester::compare(&left, &right) {
            Ok(comparison) => Json(json!({"success": true, "data": comparison})),
            Err(_) => Json(json!({"success": false, "message": "실행 조건이 달라 비교할 수 없습니다. 같은 조건의 결과를 선택해 주세요."})),
        };
    }
    let Some(left) = backtester::report::input::load(&state, request.left_job_id.trim()).await else {
        return Json(json!({"success": false, "message": "첫 번째 비교 결과를 찾을 수 없습니다. 완료된 작업을 선택해 주세요."}));
    };
    let Some(right) = backtester::report::input::load(&state, request.right_job_id.trim()).await else {
        return Json(json!({"success": false, "message": "두 번째 비교 결과를 찾을 수 없습니다. 완료된 작업을 선택해 주세요."}));
    };
    match backtester::report::input::compare(&left, &right) {
        Ok(comparison) => Json(json!({"success": true, "data": comparison})),
        Err(message) => Json(json!({"success": false, "message": message})),
    }
}

pub(crate) async fn backtest_factsheet(
    State(state): State<Arc<EngineState>>,
    Path(job_id): Path<String>,
) -> Response {
    let Some(result) = backtester::report::input::load(&state, &job_id).await else {
        return Response::builder()
            .status(StatusCode::NOT_FOUND)
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                "{\"success\":false,\"message\":\"완료된 백테스트 결과를 찾을 수 없습니다. 작업 상태를 확인해 주세요.\"}",
            ))
            .unwrap();
    };
    let original = state.backtest_jobs.result(&job_id);
    let body = match tokio::task::spawn_blocking(move || match original {
        Some(original) => backtester::deterministic_factsheet_pdf(&original),
        None => backtester::report::common_factsheet_pdf(&result),
    })
    .await
    {
        Ok(body) => body,
        Err(error) => {
            warn!("backtest factsheet worker failed: {error}");
            return Response::builder()
                .status(StatusCode::INTERNAL_SERVER_ERROR)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    "{\"success\":false,\"message\":\"리포트 생성 중 작업이 중단되었습니다. 잠시 후 다시 시도해 주세요.\"}",
                ))
                .unwrap();
        }
    };
    let mut response = Response::new(Body::from(body));
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/pdf"),
    );
    response.headers_mut().insert(
        header::CONTENT_DISPOSITION,
        HeaderValue::from_static("attachment; filename=backtest-factsheet.pdf"),
    );
    response
}

/// Spawns the monitoring task that awaits a blocking worker. A panic or abort
/// surfaces as `JoinError`, which transitions the job to `failed` instead of
/// leaving it stuck in `running`.
fn spawn_backtest_worker<W>(
    state: Arc<EngineState>,
    job_id: String,
    work: W,
) -> tokio::task::AbortHandle
where
    W: FnOnce() -> Result<backtester::BacktestResult, String> + Send + 'static,
{
    let state_for_task = Arc::clone(&state);
    let job_id_for_task = job_id.clone();
    let handle = tokio::spawn(async move {
        match tokio::task::spawn_blocking(work).await {
            Ok(Ok(result)) => {
                state_for_task
                    .backtest_jobs
                    .save_result_if_present(&job_id_for_task, &result);
            }
            Ok(Err(err)) => fail_job(&state_for_task, &job_id_for_task, &err),
            Err(join_error) => fail_job(
                &state_for_task,
                &job_id_for_task,
                &format!("backtest worker failed: {join_error}"),
            ),
        }
    });
    let abort = handle.abort_handle();
    state.backtest_jobs.register_cancel(&job_id, abort.clone());
    abort
}

fn enqueue_backtest_job(
    state: Arc<EngineState>,
    request: backtester::RunRequest,
    buy: Option<dsl::Condition>,
    sell: Option<dsl::Condition>,
    graph_plan: Option<graph_runtime::model::RuntimeGraphPlan>,
    input_settings: Value,
) -> Json<Value> {
    let job_id = new_backtest_job_id();
    state.backtest_jobs.submit(&request, &job_id);
    let mut request = request;
    request.cancel_token = state.backtest_jobs.cancel_token(&job_id);
    state.backtest_jobs.mark_running(
        &job_id,
        format!("종목 시세 데이터 준비 중 ({}개)", request.symbols.len()),
    );

    let state_for_execute = Arc::clone(&state);
    let request_for_task = request.clone();
    let job_id_for_task = job_id.clone();
    spawn_backtest_worker(Arc::clone(&state), job_id.clone(), move || {
        let mut result = execute_backtest(
            &state_for_execute,
            &request_for_task,
            buy,
            sell,
            graph_plan,
        )?;
        result.run_id = job_id_for_task.clone();
        result.input_settings = Some(input_settings);
        state_for_execute.backtest_jobs.mark_running(
            &job_id_for_task,
            "백테스트 연산 완료. 결과를 저장하고 있습니다.",
        );
        Ok(result)
    });

    Json(json!({
        "success": true,
        "job_id": job_id,
        "status": "pending",
    }))
}

type PreparedGridCandidate = (
    BTreeMap<String, Value>,
    Option<dsl::Condition>,
    Option<dsl::Condition>,
    Option<graph_runtime::model::RuntimeGraphPlan>,
);

fn enqueue_backtest_grid_job(
    state: Arc<EngineState>,
    request: backtester::RunRequest,
    candidates: Vec<PreparedGridCandidate>,
    objective: backtester::optimization::Objective,
    max_parallelism: usize,
    input_settings: Value,
) -> Json<Value> {
    let job_id = new_backtest_job_id();
    let candidate_count = candidates.len();
    state.backtest_jobs.submit(&request, &job_id);
    let mut request = request;
    request.cancel_token = state.backtest_jobs.cancel_token(&job_id);
    state.backtest_jobs.mark_running(
        &job_id,
        format!(
            "설정값 검증 중 ({}개 조합, 최대 {}개 동시 실행)",
            candidates.len(),
            max_parallelism
        ),
    );
    let state_for_task = Arc::clone(&state);
    let request_for_task = request.clone();
    let job_id_for_task = job_id.clone();
    let handle = tokio::spawn(async move {
        let mut pending = candidates.into_iter().enumerate();
        let mut running = tokio::task::JoinSet::new();
        let mut completed = Vec::with_capacity(candidate_count);
        loop {
            while running.len() < max_parallelism {
                let Some((index, (params, buy, sell, graph_plan))) = pending.next() else {
                    break;
                };
                if state_for_task
                    .backtest_jobs
                    .status(&job_id_for_task)
                    .is_none()
                {
                    return;
                }
                let child_state = Arc::clone(&state_for_task);
                let child_request = request_for_task.clone();
                running.spawn_blocking(move || {
                    let result =
                        execute_backtest(&child_state, &child_request, buy, sell, graph_plan);
                    (index, params, result)
                });
            }
            let Some(joined) = running.join_next().await else {
                break;
            };
            match joined {
                Ok((index, params, Ok(result))) => completed.push((index, params, result)),
                Ok((_index, _params, Err(error))) => {
                    running.abort_all();
                    fail_job(&state_for_task, &job_id_for_task, &error);
                    return;
                }
                Err(error) => {
                    running.abort_all();
                    fail_job(&state_for_task, &job_id_for_task, &format!("grid worker failed: {error}"));
                    return;
                }
            }
        }
        if state_for_task
            .backtest_jobs
            .status(&job_id_for_task)
            .is_none()
        {
            return;
        }
        completed.sort_by_key(|row| row.0);
        // 선택은 학습 구간(OOS 앞쪽) 곡선·거래만으로 목적함수를 계산한다. OOS 값은 보지 않는다.
        let score = |result: &backtester::BacktestResult| {
            let Some(train_end) = result
                .validation
                .as_ref()
                .and_then(|summary| summary.rolling_oos.as_ref())
                .and_then(|oos| backtester::optimization::key_epoch(&oos.train_end))
            else {
                return f64::NEG_INFINITY;
            };
            backtester::optimization::score_result(objective, result, &request_for_task, Some(train_end))
        };
        let Some(selected_position) = completed
            .iter()
            .enumerate()
            .max_by(|(_, left), (_, right)| {
                score(&left.2)
                    .total_cmp(&score(&right.2))
                    .then_with(|| right.0.cmp(&left.0))
            })
            .map(|(position, _)| position)
        else {
            fail_job(&state_for_task, &job_id_for_task, "grid produced no result");
            return;
        };
        let selected_candidate = completed[selected_position].0;
        let selected_params = completed[selected_position].1.clone();
        let summaries = completed
            .iter()
            .map(|(index, params, result)| {
                let rolling = result
                    .validation
                    .as_ref()
                    .and_then(|v| v.rolling_oos.as_ref());
                backtester::GridCandidateSummary {
                    candidate: *index,
                    params: params.clone(),
                    train_return_pct: rolling.map(|v| v.train_return_pct).unwrap_or_default(),
                    oos_return_pct: rolling.map(|v| v.oos_return_pct),
                    net_profit_percent: result.net_profit_percent,
                    max_drawdown_pct: result.metrics.basic.max_drawdown,
                    selected: *index == selected_candidate,
                }
            })
            .collect();
        let mut selected = completed.swap_remove(selected_position).2;
        selected.run_id = job_id_for_task.clone();
        selected.input_settings = Some(input_settings);
        if let Some(rolling) = selected
            .validation
            .as_mut()
            .and_then(|v| v.rolling_oos.as_mut())
        {
            rolling.selection_mode = "grid_train_best_then_untouched_oos".to_string();
        }
        selected.grid_search = Some(backtester::GridSearchSummary {
            selection_metric: objective.name(),
            selected_candidate,
            selected_params,
            candidate_count,
            max_parallelism,
            cancellation_contract: "DELETE stops queued candidates and suppresses result; active bounded workers abort on peer failure",
            result_order: "canonical Cartesian BTreeMap key order then input value order",
            candidates: summaries,
        });
        state_for_task
            .backtest_jobs
            .save_result_if_present(&job_id_for_task, &selected);
    });
    let abort = handle.abort_handle();
    state.backtest_jobs.register_cancel(&job_id, abort.clone());
    Json(
        json!({"success": true, "job_id": job_id, "status": "pending", "grid_candidates": candidate_count}),
    )
}

pub(crate) use backtester::optimization::WalkForwardPlan;

/// 워크포워드 작업: 폴드마다 IS 재최적화 → OOS 평가. 후보 실행은 동시성 상한 안에서 병렬로 한다.
fn enqueue_walk_forward_job(
    state: Arc<EngineState>,
    request: backtester::RunRequest,
    candidates: Vec<PreparedGridCandidate>,
    plan: WalkForwardPlan,
    max_parallelism: usize,
    input_settings: Value,
) -> Json<Value> {
    let job_id = new_backtest_job_id();
    state.backtest_jobs.submit(&request, &job_id);
    let mut request = request;
    request.cancel_token = state.backtest_jobs.cancel_token(&job_id);
    state.backtest_jobs.mark_running(
        &job_id,
        format!(
            "워크포워드 검증 중 ({}개 폴드, 폴드마다 {}개 조합 재최적화)",
            plan.windows.len(),
            candidates.len()
        ),
    );
    let fold_count = plan.windows.len();
    let state_for_task = Arc::clone(&state);
    let job_id_for_task = job_id.clone();
    spawn_backtest_worker(Arc::clone(&state), job_id.clone(), move || {
        let params: Vec<BTreeMap<String, Value>> = candidates.iter().map(|c| c.0.clone()).collect();
        let mut result = backtester::optimization::run_walk_forward(
            &request,
            &plan,
            &params,
            |indices, window_request| {
                let mut results = Vec::with_capacity(indices.len());
                for chunk in indices.chunks(max_parallelism.max(1)) {
                    let batch: Result<Vec<_>, String> = std::thread::scope(|scope| {
                        let handles: Vec<_> = chunk
                            .iter()
                            .map(|&index| {
                                let (_, buy, sell, graph_plan) = &candidates[index];
                                let (buy, sell, graph_plan) = (buy.clone(), sell.clone(), graph_plan.clone());
                                let state = &state_for_task;
                                scope.spawn(move || execute_backtest(state, window_request, buy, sell, graph_plan))
                            })
                            .collect();
                        handles
                            .into_iter()
                            .map(|handle| {
                                handle
                                    .join()
                                    .unwrap_or_else(|_| Err("walk-forward worker panicked".to_string()))
                            })
                            .collect()
                    });
                    results.extend(batch?);
                }
                Ok(results)
            },
        )?;
        result.run_id = job_id_for_task.clone();
        result.input_settings = Some(input_settings);
        state_for_task.backtest_jobs.mark_running(
            &job_id_for_task,
            "워크포워드 연산 완료. 결과를 저장하고 있습니다.",
        );
        Ok(result)
    });
    Json(json!({"success": true, "job_id": job_id, "status": "pending", "walk_forward_folds": fold_count}))
}

/// Keep a reason's own code; add `code` only to an uncoded reason (LEAN `with_code`).
fn with_code(code: &str, reason: String) -> String {
    if reason_code(&reason).0.is_some() { reason } else { format!("{code}: {reason}") }
}

fn series_input_error(error: String) -> String {
    with_code("SERIES_INPUT_UNAVAILABLE", error)
}

fn load_backtest_index_series(
    state: &Arc<EngineState>,
    spec: crate::series_fetch::IndexTargetSpec,
    target: &str,
    timeframe: &str,
    _request: &backtester::RunRequest,
) -> Result<Vec<crate::candle::Candle>, String> {
    let inputs = spec.backtest_inputs();
    // The proved index store supplies all received rows. Preparation performs
    // the per-series selection after resolving the strategy's actual depth.
    let candles = crate::benchmark_store::read(
        &state.historical_candles, &state.data_root, spec.market, timeframe, target,
    ).map_err(|e| if inputs.preserved_error_prefix.is_some_and(|prefix| e.starts_with(prefix)) { e }
        else { format!("SERIES_INPUT_UNAVAILABLE: {target}@{timeframe}: {e}") })?;
    validate_backtest_index_series(&candles, target, timeframe)?;
    info!("backtest index series {target}@{timeframe}: candle-store {} bars", candles.len());
    Ok(candles)
}

fn load_optional_backtest_index_series(
    state: &Arc<EngineState>, spec: crate::series_fetch::IndexTargetSpec,
    target: &str, timeframe: &str,
) -> Result<Vec<crate::candle::Candle>, String> {
    // Forming inputs apply their own source bucket and request end in the
    // synchronous loader; older rows cannot be substituted for a missing bucket.
    crate::benchmark_store::read_optional(&state.historical_candles,&state.data_root,spec.market,timeframe,target)
}

fn validate_backtest_index_series(
    candles: &[crate::candle::Candle], target: &str, timeframe: &str,
) -> Result<(), String> {
    if candles.is_empty() {
        return Err(format!("SERIES_INPUT_UNAVAILABLE: {target}@{timeframe}: no received rows"));
    }
    Ok(())
}

fn execute_backtest(
    state: &Arc<EngineState>,
    request: &backtester::RunRequest,
    buy: Option<dsl::Condition>,
    sell: Option<dsl::Condition>,
    graph_plan: Option<graph_runtime::model::RuntimeGraphPlan>,
) -> Result<backtester::BacktestResult, String> {
    if let Some(message) =
        historical_replay_unsupported_reason(graph_plan.as_ref(), &request.interval, request.market_label())
    {
        return Err(message);
    }
    let mut resolved_request = request.clone();
    resolved_request.provider_gap_context = Some(std::sync::Arc::new(
        backtester::provider_gaps::GapContext::capture(&state.data_root).map_err(|e| e.to_string())?));
    if !request.is_us() && resolved_request.krx_instruments.is_empty() {
        resolved_request.krx_instruments = backtester::krx_tick::load_instruments(&state.data_root, &request.symbols, &request.start_date, &request.end_date).map_err(|e| e.to_string())?;
    }
    let request = &resolved_request;
    // The comparison curve is optional: a missing/unreadable benchmark only drops
    // the curve and adds a notice; it never rejects the backtest itself.
    let mut benchmark_notice: Option<String> = None;
    let candle_interval = request.candle_interval().ok();
    let intraday_run = candle_interval.is_some_and(|interval| interval.is_intraday());
    let result_benchmark = match candle_interval {
        Some(interval) if interval.supports_benchmark() => backtester::ResultBenchmark::resolve(
            request.market_label(),
            &request.symbols,
            &request.krx_instruments,
            interval,
            request.benchmark_target.as_deref(),
        )
        .map_err(|error| warn!("benchmark target rejected late: {error}"))
        .ok()
        .flatten(),
        _ => None,
    };
    let benchmark_curve = match (candle_interval, result_benchmark.as_ref()) {
        (Some(interval), Some(benchmark)) => backtester::load_benchmark_curve_for_interval(
            &state.historical_candles,
            &state.data_root,
            benchmark,
            interval,
            &request.start_date,
            &request.end_date,
        )
        .unwrap_or_else(|error| {
            warn!("benchmark curve unavailable: {error}");
            benchmark_notice = Some("비교 지수 자료를 읽지 못해 비교 곡선 없이 실행했습니다.".into());
            None
        }),
        _ => None,
    };
    if benchmark_curve.is_none() && benchmark_notice.is_none() {
        if intraday_run {
            // 분봉 비교 지수가 없는 경우(미장 S&P 500 분봉 미제공·미수집 구간 포함)를 밝힌다.
            benchmark_notice = Some(INTRADAY_BENCHMARK_NOTICE.into());
        } else if candle_interval.is_some_and(|interval| interval.supports_benchmark()) {
            benchmark_notice = Some("비교 지수 자료가 없어 비교 곡선 없이 실행했습니다.".into());
        }
    }
    let with_notice = |result: Result<backtester::BacktestResult, String>| {
        result.map(|mut result| {
            let mut notice = benchmark_notice.clone();
            // 곡선을 읽었어도 equity_curve 와 겹치는 분봉이 2개 미만이면 엔진이 곡선을 비운다.
            if notice.is_none() && intraday_run && result.benchmark_curve.is_none() {
                notice = Some(INTRADAY_BENCHMARK_NOTICE.into());
            }
            result.data_warnings.extend(notice);
            result
        })
    };

    // Multi-series / index graph strategies (KOSPI 일봉 regime + 종목 15분 scale_in 류):
    // replay the live graph runtime over the persistent candle store instead of the
    // single-series candle-store/parquet path. LEAN stays for simple strategies (Phase 4 routing).
    let multi_series = graph_plan.as_ref().map_or(false, |plan| {
        graph_plan_requires_external_series(plan, &request.interval)
    });

    if multi_series {
        let plan = graph_plan
            .as_ref()
            .expect("multi_series implies a graph plan");
        let base_tf = graph_runtime::model::normalize_series_timeframe(&request.interval, "1d");
        // Preload index operands once; equity operands use the same proved market loader as self.
        let mut index_map: std::collections::HashMap<
            graph_runtime::model::RuntimeSeriesRef,
            Vec<crate::candle::Candle>,
        > = std::collections::HashMap::new();
        let series_refs = graph_runtime::model::collect_indicator_series_refs(plan, &base_tf);
        let forming_refs = graph_runtime::model::collect_forming_series_refs(plan, &base_tf);
        let closed_refs = graph_runtime::model::collect_historical_closed_series_refs(plan, &base_tf);
        for series_ref in series_refs {
            if series_ref.target == "self" || index_map.contains_key(&series_ref) {
                continue;
            }
            if let Some(spec) = crate::series_fetch::index_target_spec(&series_ref.target) {
                let candles=if forming_refs.contains(&series_ref) && !closed_refs.contains(&series_ref) {
                    load_optional_backtest_index_series(state,spec,&series_ref.target,&series_ref.timeframe)?
                } else {
                    load_backtest_index_series(state,spec,&series_ref.target,&series_ref.timeframe,request)?
                };
                index_map.insert(series_ref, candles);
            } else if !backtester::is_equity_series_target(&series_ref.target, request.market_label()) {
                return Err(format!("SERIES_TARGET_UNSUPPORTED: series_target={}", series_ref.target));
            }
        }
        // C2: an index series referenced as `forming` is aggregated from that index's
        // rows at the base timeframe. Only absent input leaves the forming bar
        // unavailable; a present source's read/parse failure is returned.
        for series_ref in graph_runtime::model::collect_forming_series_refs(plan, &base_tf) {
            let source_ref = graph_runtime::model::RuntimeSeriesRef::new(&series_ref.target, &base_tf);
            if index_map.contains_key(&source_ref) {
                continue;
            }
            if let Some(spec) = crate::series_fetch::index_target_spec(&series_ref.target) {
                let candles=load_optional_backtest_index_series(state,spec,&series_ref.target,&source_ref.timeframe)?;
                index_map.insert(source_ref,candles);
            }
        }
        // Runtime beta/alpha reads the canonical benchmark store in the
        // synchronous loader. A short prefix must not enqueue collection.
        let data = backtester::build_graph_series(
            &state.historical_candles,
            &state.data_root,
            request,
            plan,
            &index_map,
        ).map_err(series_input_error)?;
        // 봉 **개수**까지 찍는다. 종전에는 계열 개수만 찍어서, 지수 로드가
        // 빈 배열을 돌려줘도 `index_series=1` 로 보였다. 그러면 지표가 영영
        // 안 익어 조건이 조용히 거짓이 되고 거래 0건이 나오는데 로그만으로는
        // 데이터가 있는 것처럼 읽힌다.
        let index_detail: Vec<String> = index_map
            .iter()
            .map(|(series_ref, candles)| {
                format!(
                    "{}@{}={}",
                    series_ref.target,
                    series_ref.timeframe,
                    candles.len()
                )
            })
            .collect();
        info!(
            "multi-series backtest: symbols={} index_series=[{}] base_tf={}",
            data.base_by_symbol.len(),
            index_detail.join(" "),
            base_tf
        );
        for (series_ref, candles) in &index_map {
            if candles.is_empty() {
                warn!(
                    "multi-series backtest: index series {}@{} loaded 0 bars — 이 계열을 쓰는 조건은 평가되지 않는다",
                    series_ref.target, series_ref.timeframe
                );
            }
        }
        // 형성 중 봉은 제외하고 실제 확보한 확정 행만 센다. base 는 `prepared_equity` 가 이미
        // 확정 봉만 고른 결과이고, 보조 계열은 가시 시각(ts)이 지금 이전인 행만 센다.
        let now_ts = chrono::Utc::now().timestamp();
        for symbol in &request.symbols {
            let mut available = std::collections::HashMap::new();
            if let Some(base) = data.base_by_symbol.get(symbol) {
                available.insert(graph_runtime::model::RuntimeSeriesRef::new("self", &base_tf), base.len());
            }
            if let Some(ctx) = data.context_by_symbol.get(symbol) {
                for (series_ref, candles) in &ctx.series {
                    available.insert(series_ref.clone(), candles.iter().filter(|c| c.ts <= now_ts).count());
                }
            }
            graph_runtime::model::validate_daily_moving_average_periods_with_bars(plan, &base_tf, &available)?;
        }
        let execution_request = backtester::prepare_bar_settlements(
            &state.data_root, request, &data.base_by_symbol, graph_plan.as_ref(),
        )?;
        return with_notice(backtester::run_with_series(
            &execution_request,
            &data.base_by_symbol,
            buy.as_ref(),
            sell.as_ref(),
            graph_plan.as_ref(),
            benchmark_curve.as_ref(),
            &data.context_by_symbol,
        )
        .map(|mut result| {
            result.preroll_diagnostics = data.preroll_diagnostics;
            result.data_warnings.extend(data.data_warnings);
            result
        })
        .map_err(|err| err.to_string()));
    }

    let requirements = crate::c1_preparation::preparation::strategy_requirements(
        &request.interval, [buy.as_ref(), sell.as_ref()], graph_plan.as_ref(),
    )?;
    let load_summary = backtester::load_candle_map_with_cache(
        &state.data_root,
        request,
        &requirements,
        &state.historical_candles,
    )
    .map_err(|err| err.to_string())?;
    info!(
        "backtest candles loaded: symbols={} cache_hits={} cache_misses={}",
        load_summary.candles_by_symbol.len(),
        load_summary.cache_hits,
        load_summary.cache_misses
    );

    // `load_candle_map_with_cache` 는 `preparation::select` 로 이미 확정 봉만 골랐다(형성 중 봉 제외).
    if let Some(plan) = graph_plan.as_ref() {
        let base_tf = graph_runtime::model::normalize_series_timeframe(&request.interval, "1d");
        for symbol in &request.symbols {
            let mut available = std::collections::HashMap::new();
            if let Some(candles) = load_summary.candles_by_symbol.get(symbol) {
                available.insert(graph_runtime::model::RuntimeSeriesRef::new("self", &base_tf), candles.len());
            }
            graph_runtime::model::validate_daily_moving_average_periods_with_bars(plan, &base_tf, &available)?;
        }
    }
    let execution_request = backtester::prepare_bar_settlements(
        &state.data_root, request, &load_summary.candles_by_symbol, graph_plan.as_ref(),
    )?;
    with_notice(backtester::run(
        &execution_request,
        &load_summary.candles_by_symbol,
        buy.as_ref(),
        sell.as_ref(),
        graph_plan.as_ref(),
        benchmark_curve.as_ref(),
    )
    .map(|mut result| {
        result.preroll_diagnostics = load_summary.preroll_diagnostics;
        result.data_warnings.extend(load_summary.data_warnings);
        result
    })
    .map_err(|err| err.to_string()))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct AuxiliaryVisibilityRequest {
    timeframe: String,
    labels: Vec<i64>,
    start_date: String,
    end_date: String,
}

/// Calendar-only read: no source collection, candle writes, or backtest execution.
pub(crate) async fn auxiliary_visibility(
    State(state): State<Arc<EngineState>>,
    Json(req): Json<AuxiliaryVisibilityRequest>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    let data_root = state.data_root.clone();
    let timeframe = req.timeframe;
    let labels = req.labels;
    let start_date = req.start_date;
    let end_date = req.end_date;
    let joined = tokio::task::spawn_blocking(move || {
        backtester::domestic_auxiliary_timestamps(
            &data_root, &timeframe, &labels, &start_date, &end_date,
        )
    })
    .await;
    match joined {
        Ok(Ok(timestamps)) => Ok(Json(json!({"timestamps": timestamps}))),
        Ok(Err(e)) => Err((StatusCode::UNPROCESSABLE_ENTITY,
            Json(json!({"error": format!("SERIES_INPUT_UNAVAILABLE: {e}")})))),
        Err(error) => Err((StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({"error": format!("SERIES_INPUT_UNAVAILABLE: visibility worker failed: {error}")})))),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, HashMap};

    use super::{expand_parameter_grid, historical_replay_unsupported_reason};
    use crate::graph_runtime::model::{
        RuntimeGraphEntrypoint, RuntimeGraphPlan, RuntimeRiskSettings,
    };

    #[tokio::test]
    async fn uncover_d2_optional_index_prefetch_distinguishes_missing_and_broken_sources() {
        for (target,timeframe) in [("kospi","1d"),("spx","1y")] {
            let root_dir = crate::test_temp::TestTempDir::new("uncover-d2-index");
            let root = root_dir.to_path_buf();
            std::fs::create_dir_all(&root).unwrap();
            let state=std::sync::Arc::new(crate::series_fetch::tests::n7f_test_state(&root,"http://127.0.0.1:1"));
            let spec=crate::series_fetch::index_target_spec(target).unwrap();
            assert!(super::load_optional_backtest_index_series(&state,spec,target,timeframe).unwrap().is_empty());
            let source_tf=if target=="spx" {"1mo"}else{timeframe};
            let path=crate::benchmark_store::csv_path(root.to_str().unwrap(),spec.market,source_tf,target).unwrap();
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path,"broken,row\n").unwrap();
            let failure=super::load_optional_backtest_index_series(&state,spec,target,timeframe).unwrap_err();
            assert!(failure.contains("invalid candle-store"),"{failure}");
            assert_eq!(std::fs::read_to_string(&path).unwrap(),"broken,row\n");
            std::fs::remove_dir_all(root).unwrap();
        }
    }

    #[tokio::test]
    async fn krus_external_index_loader_keeps_received_rows_and_actual_errors() {
        for (target, timeframe) in [("kospi", "1d"), ("spx", "1d"), ("kospi", "1w"), ("spx", "1w")] {
            let root_dir = crate::test_temp::TestTempDir::new("krus-index-api");
            let root = root_dir.to_path_buf();
            std::fs::create_dir_all(root.join("shared/market-calendar")).unwrap();
            std::fs::write(root.join("shared/market-calendar/market-ledger.json"), "authority").unwrap();
            let state = std::sync::Arc::new(crate::series_fetch::tests::n7f_test_state(&root, "http://127.0.0.1:9"));
            let spec = crate::series_fetch::index_target_spec(target).unwrap();
            let path = crate::benchmark_store::csv_path(root.to_str().unwrap(), spec.market, timeframe, target).unwrap();
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            let req = crate::backtester::RunRequest { start_date: "2026-07-01".into(), end_date: "2026-07-08".into(), ..Default::default() };
            let ts = chrono::NaiveDate::from_ymd_opt(2026,7,6).unwrap().and_hms_opt(0,0,0).unwrap().and_utc().timestamp();
            let timestamps = if timeframe == "1d" {
                vec![ts - (420 + 5)*86400, ts, ts + 2*86400]
            } else { vec![ts] };
            let csv = timestamps.iter().map(|ts| format!("{ts},10,12,9,11,2\n")).collect::<String>();
            std::fs::write(&path, csv).unwrap();
            let rows = super::load_backtest_index_series(&state, spec, target, timeframe, &req).unwrap();
            assert_eq!(rows, timestamps.iter().map(|ts| crate::candle::Candle::new(*ts,10.,12.,9.,11.,2.)).collect::<Vec<_>>());
            let old = ts - 60*86400;
            std::fs::write(&path, format!("{old},10,12,9,11,2\n")).unwrap();
            let loaded = super::load_backtest_index_series(&state, spec, target, timeframe, &req);
            // The entire received series is eligible for row-count preparation.
            assert_eq!(loaded.unwrap(), vec![crate::candle::Candle::new(old,10.,12.,9.,11.,2.)]);
            std::fs::remove_file(&path).unwrap();
            assert!(super::load_backtest_index_series(&state, spec, target, timeframe, &req).unwrap_err()
                .starts_with("SERIES_INPUT_UNAVAILABLE:"));
            std::fs::write(&path, "broken,row\n").unwrap();
            assert!(super::load_backtest_index_series(&state, spec, target, timeframe, &req).unwrap_err()
                .contains("invalid candle-store row"));
            std::fs::remove_dir_all(root).unwrap();
        }
    }

    #[test]
    fn krus2_received_index_rows_need_no_request_end_coverage() {
        let day = |value| chrono::NaiveDate::parse_from_str(value, "%Y-%m-%d").unwrap()
            .and_hms_opt(0,0,0).unwrap().and_utc().timestamp();
        let bar = |date| crate::candle::Candle::new(day(date), 10., 12., 9., 11., 2.);
        // Missing years or a request tail never discard received rows.
        let weekly = [bar("2026-07-06")];
        assert!(super::validate_backtest_index_series(&weekly, "kospi", "1w").is_ok());
        assert!(super::validate_backtest_index_series(&weekly, "spx", "1w").is_ok());
        // Received years are used as they are: an unreceived earlier year is not a rejection.
        let yearly = [bar("2025-01-01")];
        assert!(super::validate_backtest_index_series(&yearly, "kospi", "1y").is_ok());
        assert!(super::validate_backtest_index_series(&yearly, "spx", "1y").is_ok());
    }

    #[test]
    fn w3c_received_year_needs_no_request_end_coverage() {
        let ts=chrono::NaiveDate::from_ymd_opt(2023,1,1).unwrap().and_hms_opt(0,0,0).unwrap().and_utc().timestamp();
        let rows=[crate::candle::Candle::new(ts,100.,125.,99.,120.,7.)];
        for target in ["spx","kospi"] {
            assert!(super::validate_backtest_index_series(&rows,target,"1y").is_ok(),"{target}");
        }
    }

    #[tokio::test]
    async fn krus3_year_loader_keeps_canonical_source_and_market_coverage() {
        let day = |year, month| {
            chrono::NaiveDate::from_ymd_opt(year, month, 1)
                .unwrap()
                .and_hms_opt(0, 0, 0)
                .unwrap()
                .and_utc()
                .timestamp()
        };
        for target in ["kospi", "spx"] {
            let root_dir = crate::test_temp::TestTempDir::new("krus3-year");
            let root = root_dir.to_path_buf();
            std::fs::create_dir_all(root.join("shared/market-calendar")).unwrap();
            std::fs::write(
                root.join("shared/market-calendar/market-ledger.json"),
                "authority",
            )
            .unwrap();
            let state = std::sync::Arc::new(crate::series_fetch::tests::n7f_test_state(
                &root,
                "http://127.0.0.1:9",
            ));
            let spec = crate::series_fetch::index_target_spec(target).unwrap();
            // KR reads direct Y; US must derive closed Y from proven M, never a Y file.
            let path = crate::benchmark_store::csv_path(
                root.to_str().unwrap(),
                spec.market,
                if spec.market == "us" { "1mo" } else { "1y" },
                target,
            )
            .unwrap();
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            let write_years = |years: &[i32]| {
                let mut rows = Vec::new();
                for &year in years {
                    for month in 1..=if spec.market == "us" { 12 } else { 1 } {
                        let mut row = crate::candle_csv::Row::legacy(crate::candle::Candle::new(
                            day(year, month),
                            10.,
                            12.,
                            9.,
                            11.,
                            2.,
                        ));
                        row.source = "ls".into();
                        row.price_basis = "adjusted".into();
                        rows.push(row);
                    }
                }
                let raw_hash = crate::candle_csv::sha(b"{}");
                let raw_ref = format!("candle-ingestion/provider-raw/{raw_hash}.json");
                std::fs::create_dir_all(root.join("candle-ingestion/provider-raw")).unwrap();
                std::fs::write(root.join(&raw_ref), "{}").unwrap();
                let proof = crate::candle_provenance::Proof {
                    schema_version: 2,
                    coordinate: crate::candle_wal::coordinate(root.to_str().unwrap(), &path).unwrap(),
                    source: "ls".into(),
                    price_basis: "adjusted".into(),
                    krx_finality: None,
                    migrated_from_proof_id: None,
                    migration_plan_sha256: None,
                    provider_proofs: vec![crate::candle_ingestion::ProviderProof {
                        provider: "ls".into(),
                        endpoint_tr: if spec.market == "us" {
                            "t3518"
                        } else {
                            "t8429"
                        }
                        .into(),
                        http_status: 200,
                        response_at: "2026-01-02T00:00:00Z".into(),
                        response_hash: raw_hash,
                        raw_response_ref: raw_ref,
                        end_proof: Some(crate::candle_ingestion::EndProof::ShortPage {
                            rows: rows.len(),
                            requested: 100,
                        }),
                        ..Default::default()
                    }],
                    row_content_hashes: rows.iter().map(|r| r.content_hash()).collect(),
                };
                let bytes = serde_json::to_vec(&proof).unwrap();
                let proof_id = crate::candle_csv::sha(&bytes);
                let proof_path = crate::candle_provenance::path(root.to_str().unwrap(), &proof_id);
                std::fs::create_dir_all(proof_path.parent().unwrap()).unwrap();
                std::fs::write(proof_path, bytes).unwrap();
                let body: String = rows
                    .iter_mut()
                    .map(|r| {
                        r.proof_id = proof_id.clone();
                        r.seal();
                        r.encode()
                    })
                    .collect();
                std::fs::write(&path, body).unwrap();
                proof_id
            };
            let req = crate::backtester::RunRequest {
                start_date: "2024-01-01".into(),
                end_date: "2025-12-31".into(),
                ..Default::default()
            };
            let proof_id = write_years(&[2024, 2025]);
            let loaded = super::load_backtest_index_series(&state, spec, target, "1y", &req)
                .unwrap();
            assert_eq!(
                loaded,
                [2024, 2025]
                    .iter()
                    .map(|year| crate::candle::Candle::new(
                        day(*year, 1),
                        10.,
                        12.,
                        9.,
                        11.,
                        if spec.market == "us" { 24. } else { 2. }
                    ))
                    .collect::<Vec<_>>()
            );
            if spec.market == "us" {
                // Received monthly rows need no proof: removing it changes nothing.
                std::fs::remove_file(crate::candle_provenance::path(
                    root.to_str().unwrap(),
                    &proof_id,
                ))
                .unwrap();
                let again = super::load_backtest_index_series(&state, spec, target, "1y", &req)
                    .unwrap();
                assert_eq!(again, loaded);
            } else {
                // Direct KR benchmark reads retain v2 codec/hash validation.
                let body = std::fs::read_to_string(&path).unwrap();
                std::fs::write(&path, body.replacen(",11,", ",10,", 1)).unwrap();
                let state = std::sync::Arc::new(crate::series_fetch::tests::n7f_test_state(
                    &root,
                    "http://127.0.0.1:9",
                ));
                let error = super::load_backtest_index_series(&state, spec, target, "1y", &req)
                    .unwrap_err();
                assert!(error.starts_with("SERIES_INPUT_UNAVAILABLE:"), "{error}");
            }
            let state = std::sync::Arc::new(crate::series_fetch::tests::n7f_test_state(
                &root,
                "http://127.0.0.1:9",
            ));
            // Both endpoints are present; the intermediate year must not disappear.
            write_years(&[2023, 2025]);
            let gap_req = crate::backtester::RunRequest {
                start_date: "2023-01-01".into(),
                ..req.clone()
            };
            let missing_year = super::load_backtest_index_series(&state, spec, target, "1y", &gap_req).unwrap();
            assert_eq!(missing_year.iter().map(|c| c.ts).collect::<Vec<_>>(), vec![day(2023, 1), day(2025, 1)]);
            std::fs::remove_file(&path).unwrap();
            assert!(
                super::load_backtest_index_series(&state, spec, target, "1y", &req)
                    .is_err()
            );
            std::fs::remove_dir_all(root).unwrap();
        }
    }

    #[test]
    fn param_u4_raw_saved_grid_preflight() {
        use serde_json::json;
        for name in ["F03-param-resolution", "F06-daily-ma-limit.backtest"] {
            let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../../../contracts/strategy/fixtures/{name}.kis.yaml"));
            let yaml = std::fs::read_to_string(&path).unwrap();
            let raw: serde_yaml::Value = serde_yaml::from_str(&yaml).unwrap();
            let overrides: BTreeMap<String, serde_json::Value> = serde_yaml::from_value(raw["metadata"]["u4"]["overrides"].clone()).unwrap();
            let grid = BTreeMap::from([("p".to_string(), vec![overrides["p"].clone()])]);
            let candidate = expand_parameter_grid(&overrides, &grid, 10).unwrap().remove(0);
            for (mode, source, values) in [("raw", yaml.clone(), overrides.clone()), ("saved", std::fs::read_to_string(&path).unwrap(), overrides.clone()), ("grid", yaml.clone(), candidate)] {
                let doc = crate::parser::parse_yaml_str(&source).unwrap();
                let (_, _, plan) = super::prepare_strategy(&doc, &values, "1d", "kr").unwrap();
                let plan = plan.unwrap();
                for (key, expected) in &overrides { assert_eq!(&plan.params[key], expected, "{mode} {key}"); }
                let indicator = plan.nodes.values().find(|n| n.kind == "indicator").unwrap();
                assert_eq!(indicator.data["params"]["period"], values["p"]);
                if name.starts_with("F03") {
                    assert_eq!(indicator.data["indicator_id"], json!("ema"));
                    assert_eq!(plan.state_defaults["nested_check"], json!([42, {"enabled": false}]));
                    assert_eq!(indicator.data["series_timeframe"], json!("15m"));
                    let (resolved, _) = crate::param_resolution::resolve(&doc, &values).unwrap();
                    assert_eq!(resolved.strategy.entry.unwrap().conditions[0].value.as_ref().unwrap().as_i64(), Some(42));
                }
                let mut invalid = doc.clone();
                invalid.strategy.indicators.as_mut().unwrap()[0].params.insert("period".into(), serde_yaml::Value::String("$missing".into()));
                assert!(super::prepare_strategy(&invalid, &values, "1d", "kr").unwrap_err().starts_with("PARAM_UNDEFINED"));
                let mut wrong = values.clone(); wrong.insert("p".into(), json!("241"));
                assert!(super::prepare_strategy(&doc, &wrong, "1d", "kr").unwrap_err().starts_with("PARAM_TYPE_MISMATCH"));
                if name.starts_with("F06") {
                    for p in [241, 265, 300] {
                        let mut high = values.clone(); high.insert("p".into(), json!(p));
                        for interval in ["1d", "15m", "1w", "1mo"] { assert!(super::prepare_strategy(&doc, &high, interval, "kr").is_ok(), "p={p} {interval}"); }
                        high.insert("tf".into(), json!("1d"));
                        assert!(super::prepare_strategy(&doc, &high, "15m", "kr").is_ok(), "p={p} aux 1d");
                    }
                    // `$params.p` must be substituted before the period check (0/-5/1.5 are rejected).
                    for bad in [json!(0), json!(-5), json!(1.5)] {
                        let mut v = values.clone(); v.insert("p".into(), bad.clone());
                        let mut v_aux = v.clone(); v_aux.insert("tf".into(), json!("1d"));
                        let r = super::prepare_strategy(&doc, &v_aux, "15m", "kr");
                        assert!(r.is_err(), "p={bad} must be rejected: {r:?}");
                        let (_, _, plan) = match super::prepare_strategy(&doc, &v, "1d", "kr") { Ok(x) => x, Err(_) => continue };
                        let plan = plan.unwrap();
                        assert!(crate::graph_runtime::model::validate_daily_moving_average_periods(&plan, "1d").is_err(), "p={bad}");
                    }
                }
            }
        }
    }

    #[test]
    fn daily_ma_with_bars_dynamic_limit() {
        use crate::graph_runtime::model::{validate_daily_moving_average_periods_with_bars, RuntimeSeriesRef};
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../contracts/strategy/fixtures/F06-daily-ma-limit.backtest.kis.yaml");
        let doc = crate::parser::parse_yaml_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        let build = |p: i64| {
            let values = BTreeMap::from([("p".to_string(), serde_json::json!(p))]);
            super::prepare_strategy(&doc, &values, "1d", "kr").unwrap().2.unwrap()
        };
        let key = RuntimeSeriesRef { target: "self".into(), timeframe: "1d".into() };
        let bars = std::collections::HashMap::from([(key, 265usize)]);
        assert!(validate_daily_moving_average_periods_with_bars(&build(265), "1d", &bars).is_ok());
        let err = validate_daily_moving_average_periods_with_bars(&build(266), "1d", &bars).unwrap_err();
        assert!(err.starts_with("DAILY_MA_PERIOD_EXCEEDED") && err.contains("봉 부족(확보 265봉)"), "{err}");
    }

    fn plan_with_triggers(triggers: &[&str]) -> RuntimeGraphPlan {
        RuntimeGraphPlan {
            entrypoints: triggers
                .iter()
                .enumerate()
                .map(|(index, trigger)| RuntimeGraphEntrypoint {
                    id: format!("trigger_{index}"),
                    trigger: (*trigger).to_string(),
                })
                .collect(),
            params: BTreeMap::new(),
            state_defaults: BTreeMap::new(),
            risk: RuntimeRiskSettings::default(),
            position_sizing: None,
            order: None,
            nodes: HashMap::new(),
            incoming: HashMap::new(),
            outgoing: HashMap::new(),
        }
    }

    #[test]
    fn backtest_route_rejects_live_only_entry_trigger() {
        let quote = plan_with_triggers(&["quote_tick"]);
        let reason = historical_replay_unsupported_reason(Some(&quote), "1m", "kr")
            .expect("quote_tick must be rejected by the route guard");
        assert!(reason.starts_with("HISTORICAL_EVENT_UNSUPPORTED:"));

        let mixed = plan_with_triggers(&["bar_close", "order_fill"]);
        let reason = historical_replay_unsupported_reason(Some(&mixed), "1d", "kr")
            .expect("a mixed graph remains live-only when any entrypoint is live-only");
        assert!(reason.starts_with("HISTORICAL_EVENT_UNSUPPORTED:"));

        for trigger in ["bar_close", "session_open", "session_close"] {
            let historical = plan_with_triggers(&[trigger]);
            assert_eq!(
                historical_replay_unsupported_reason(Some(&historical), "1d", "kr"),
                None,
                "{trigger} is reproducible from historical candles"
            );
        }
    }

    #[test]
    fn parameter_grid_is_bounded_and_deterministic() {
        let grid = BTreeMap::from([
            (
                "fast".to_string(),
                vec![serde_json::json!(5), serde_json::json!(10)],
            ),
            (
                "slow".to_string(),
                vec![serde_json::json!(20), serde_json::json!(40)],
            ),
        ]);
        let base = BTreeMap::from([("fixed".to_string(), serde_json::json!(1))]);
        let expanded = expand_parameter_grid(&base, &grid, 8).expect("valid grid");
        assert_eq!(expanded.len(), 4);
        assert_eq!(expanded[0]["fast"], serde_json::json!(5));
        assert_eq!(expanded[0]["slow"], serde_json::json!(20));
        assert_eq!(expanded[3]["fast"], serde_json::json!(10));
        assert_eq!(expanded[3]["slow"], serde_json::json!(40));
        assert_eq!(expanded, expand_parameter_grid(&base, &grid, 8).unwrap());
        assert!(expand_parameter_grid(&base, &grid, 3)
            .unwrap_err()
            .contains("최대 3개"));

        let empty_axis = BTreeMap::from([("fast".to_string(), Vec::new())]);
        assert!(expand_parameter_grid(&base, &empty_axis, 8).is_err());
    }
}

#[cfg(test)]
#[test]
fn reviewer_bound_indicator_alias() {
    let source = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../contracts/strategy/fixtures/F03-param-resolution.kis.yaml"
    ))
    .unwrap();
    let doc = crate::parser::parse_yaml_str(&source).unwrap();
    let overrides = BTreeMap::from([("kind".into(), json!("max."))]);
    let (resolved, effective) = crate::param_resolution::resolve(&doc, &overrides).unwrap();
    let bound = prepare_strategy(&doc, &overrides, "15m", "kr");
    let literal_doc =
        crate::parser::parse_yaml_str(&source.replace("id: $kind", "id: max.")).unwrap();
    let literal = prepare_strategy(&literal_doc, &BTreeMap::new(), "15m", "kr");
    println!(
        "bound effective kind={} resolved id={} preflight={:?}",
        effective["kind"],
        resolved.strategy.indicators.as_ref().unwrap()[0].id,
        bound.as_ref().map(|_| "ok")
    );
    println!(
        "literal resolved id={} preflight={:?}",
        literal_doc.strategy.indicators.as_ref().unwrap()[0].id,
        literal.as_ref().map(|_| "ok")
    );
    assert!(literal.is_ok());
    assert!(
        bound.is_ok(),
        "contract alias max. must behave as maximum after binding"
    );
}

// U8 wrapper keeps the U5 historical preflight unchanged.
pub(crate) fn prepare_risk_strategy(doc: &parser::KisStrategy, overrides: &BTreeMap<String, Value>, interval: &str, job: &graph_runtime::risk_policy::JobRiskPolicy, market: &str) -> Result<PreparedStrategy, String> {
    prepare_risk_strategy_on(doc, overrides, interval, job, market, None)
}
pub(crate) fn prepare_risk_strategy_on(doc: &parser::KisStrategy, overrides: &BTreeMap<String, Value>, interval: &str, job: &graph_runtime::risk_policy::JobRiskPolicy, market: &str, venue: Option<&str>) -> Result<PreparedStrategy, String> {
    let effective_doc = job.apply(doc)?;
    let policy = graph_runtime::risk_policy::EffectiveRiskPolicy::resolve(doc, job);
    let intraday = backtester::CandleInterval::parse(interval).map_err(|e| e.to_string())?.is_intraday();
    policy.validate(intraday)?;
    let (buy, sell, mut plan) = prepare_strategy_on(&effective_doc, overrides, interval, market, venue)?;
    if let Some(plan) = &mut plan { plan.risk.policy = policy; }
    Ok((buy, sell, plan))
}

#[cfg(test)]
#[path = "backtest_api/u36_preflight_tests.rs"]
mod u36_preflight_tests;


#[cfg(test)]
mod response_tests {
    use super::*;

    async fn rejected_response(overrides: Value) -> Value {
        let root_dir = crate::test_temp::TestTempDir::new("qa-b-fix-t-f1");
        let root = root_dir.to_path_buf();
        std::fs::create_dir_all(&root).unwrap();
        let state = Arc::new(EngineState {
            candles: crate::candle::CandleStore::new(),
            historical_candles: crate::historical_reader::HistoricalCandleCache::new(),
            http: reqwest::Client::builder().no_proxy().build().unwrap(),
            ls_auth: None,
            candle_ingestion: Arc::new(crate::candle_ingestion::CandleIngestionService::open(root.to_str().unwrap()).unwrap()),
            data_root: root.to_str().unwrap().into(),
            gateway_internal_url: "http://127.0.0.1:9".into(),
            backtest_jobs: backtester::JobStore::new(),
        });
        let mut payload = json!({
            "symbols": ["AAPL"], "market": "us", "session": "regular",
            "start_date": "2026-01-02", "end_date": "2026-03-31",
            "initial_capital": 10000.0, "yaml_content": "unused: costs reject first"
        });
        payload.as_object_mut().unwrap().extend(overrides.as_object().unwrap().clone());
        let response = backtest_run(State(state.clone()), Json(serde_json::from_value(payload).unwrap())).await.0;
        assert!(state.backtest_jobs.list().is_empty(), "preflight must not enqueue a job");
        drop(state);
        std::fs::remove_dir_all(root).unwrap();
        response
    }

    #[tokio::test]
    async fn bt116_other_market_or_unknown_benchmark_target_is_rejected_not_defaulted() {
        for (market, target) in [("us", "kospi"), ("us", "ndx"), ("kr", "comp"), ("kr", "spx")] {
            let session = if market == "us" { "regular" } else { "J" };
            let response = rejected_response(json!({"market": market, "session": session, "benchmark_target": target})).await;
            assert_eq!(response["success"], false, "{market}/{target}: {response}");
            assert_eq!(response["error_code"], "BENCHMARK_TARGET_INVALID", "{market}/{target}: {response}");
        }
    }

    const SMA_YAML: &str = include_str!("../../backtester/templates/sma_crossover.kis.yaml");

    /// 비용 거절을 피해 작업 등록까지 가는 요청. 등록된 작업은 바로 취소한다.
    async fn accepted_response(overrides: Value) -> Value {
        let root_dir = crate::test_temp::TestTempDir::new("s2d-accept");
        let root = root_dir.to_path_buf();
        std::fs::create_dir_all(&root).unwrap();
        let state = Arc::new(EngineState {
            candles: crate::candle::CandleStore::new(),
            historical_candles: crate::historical_reader::HistoricalCandleCache::new(),
            http: reqwest::Client::builder().no_proxy().build().unwrap(),
            ls_auth: None,
            candle_ingestion: Arc::new(crate::candle_ingestion::CandleIngestionService::open(root.to_str().unwrap()).unwrap()),
            data_root: root.to_str().unwrap().into(),
            gateway_internal_url: "http://127.0.0.1:9".into(),
            backtest_jobs: backtester::JobStore::new(),
        });
        let mut payload = json!({
            "symbols": ["AAPL"], "market": "us", "session": "regular", "interval": "1d",
            "start_date": "2025-01-02", "end_date": "2025-12-31", "initial_capital": 10000.0,
            "commission_rate": 0.0, "tax_rate": 0.0, "slippage": 0.0, "yaml_content": SMA_YAML
        });
        payload.as_object_mut().unwrap().extend(overrides.as_object().unwrap().clone());
        let response = backtest_run(State(state.clone()), Json(serde_json::from_value(payload).unwrap())).await.0;
        if let Some(job) = response["job_id"].as_str() {
            state.backtest_jobs.cancel(job);
        }
        response
    }

    #[tokio::test]
    async fn s2d_inline_yaml_accepts_parameter_grid_risk_overrides_and_walk_forward() {
        let grid = accepted_response(json!({
            "parameter_grid": {"fast_period": [3, 5], "risk.stop_loss_pct": [3.0, 7.0]},
            "oos_fraction": 0.3, "optimization_objective": "sortino"
        })).await;
        assert_eq!(grid["success"], true, "{grid}");
        assert_eq!(grid["grid_candidates"], 4, "{grid}");
        let walk = accepted_response(json!({
            "parameter_grid": {"risk.take_profit_pct": [5.0, 10.0]},
            "walk_forward": {"mode": "anchored", "folds": 3, "oos_ratio": 0.3}
        })).await;
        assert_eq!(walk["success"], true, "{walk}");
        assert_eq!(walk["walk_forward_folds"], 3, "{walk}");
    }

    /// R3: 여러 종목에 포트폴리오 위험 한도를 균등 고정(종목별 독립 자본)으로 돌리면 한도가 조용히 무시되므로
    /// 사전 점검에서 거절하고, 공유 현금과 한 종목 실행은 받아들인다.
    #[tokio::test]
    async fn r3_portfolio_risk_needs_the_shared_cash_pool_for_several_symbols() {
        let risk = json!({"max_open_positions": 1});
        let refused = accepted_response(json!({
            "symbols": ["AAPL", "MSFT"], "portfolio_allocation": "equal_static", "risk": risk
        })).await;
        assert_eq!(refused["success"], false, "{refused}");
        let message = refused["message"].as_str().unwrap();
        assert!(message.contains("공유 현금") && !message.contains('_'), "{message}");
        for (symbols, allocation) in [(json!(["AAPL", "MSFT"]), "shared_cash"), (json!(["AAPL"]), "equal_static")] {
            let accepted = accepted_response(json!({
                "symbols": symbols, "portfolio_allocation": allocation, "risk": risk
            })).await;
            assert_eq!(accepted["success"], true, "{allocation}: {accepted}");
        }
        // 위험 규칙이 없으면 종전대로 균등 고정을 받아들인다.
        let plain = accepted_response(json!({"symbols": ["AAPL", "MSFT"], "portfolio_allocation": "equal_static"})).await;
        assert_eq!(plain["success"], true, "{plain}");
    }

    #[tokio::test]
    async fn s2d_unknown_objective_walk_forward_and_risk_keys_are_refused_explicitly() {
        for objective in ["alpha", "", "SHARPE2"] {
            let refused = rejected_response(json!({"optimization_objective": objective})).await;
            assert_eq!(refused["error_code"], "INVALID_OPTIMIZATION_OBJECTIVE", "{objective}: {refused}");
            assert_eq!(refused["success"], false);
        }
        for walk in [
            json!({"mode": "expanding", "folds": 3}),
            json!({"mode": "rolling", "folds": 1}),
            json!({"mode": "rolling", "folds": 11}),
            json!({"mode": "rolling", "folds": 3, "oos_ratio": 0.6}),
            json!({"mode": "rolling", "folds": 3, "oos_ratio": 0.05}),
        ] {
            let refused = rejected_response(json!({"walk_forward": walk})).await;
            assert_eq!(refused["error_code"], "INVALID_WALK_FORWARD", "{walk}: {refused}");
        }
        let in_grid = rejected_response(json!({"parameter_grid": {"risk.leverage_pct": [1.0, 2.0]}, "oos_fraction": 0.3})).await;
        assert_eq!(in_grid["error_code"], "INVALID_RISK_OVERRIDE", "{in_grid}");
        let in_overrides = rejected_response(json!({"param_overrides": {"risk.nope": 1.0}})).await;
        assert_eq!(in_overrides["error_code"], "INVALID_RISK_OVERRIDE", "{in_overrides}");
        let wrong_type = rejected_response(json!({"parameter_grid": {"risk.stop_loss_pct": ["x"]}, "oos_fraction": 0.3})).await;
        assert_eq!(wrong_type["error_code"], "INVALID_RISK_OVERRIDE", "{wrong_type}");
    }

    #[test]
    fn s2d_risk_overrides_reach_the_effective_policy_and_out_of_range_values_are_refused() {
        let doc = parser::parse_yaml_str(SMA_YAML).unwrap();
        let base = graph_runtime::risk_policy::JobRiskPolicy::default();
        let stop_loss_percent = |value: f64| {
            let params = BTreeMap::from([("risk.stop_loss_pct".to_string(), json!(value))]);
            prepare_candidate(&doc, &params, "1d", &base, "kr", None)
        };
        // 전략 YAML 의 손절 5.0 위에 후보 값이 이긴다. 제한 범위 밖 값은 전략 파서 검증에 막힌다.
        let (_, _, plan) = stop_loss_percent(3.0).expect("valid override");
        let snapshot = plan.expect("graph plan").risk.policy.snapshot;
        assert_eq!(snapshot["stop_loss"]["percent"], json!(3.0), "{snapshot}");
        let (_, _, plan) = stop_loss_percent(7.0).expect("valid override");
        assert_eq!(plan.unwrap().risk.policy.snapshot["stop_loss"]["percent"], json!(7.0));
        assert!(stop_loss_percent(-1.0).is_err());
        let protect = BTreeMap::from([
            ("risk.profit_protect.activation_profit_pct".to_string(), json!(4.0)),
            ("risk.profit_protect.protect_profit_pct".to_string(), json!(2.0)),
        ]);
        let (_, _, plan) = prepare_candidate(&doc, &protect, "1d", &base, "kr", None).expect("profit protect");
        assert_eq!(plan.unwrap().risk.policy.snapshot["profit_protect"]["activation_profit_pct"], json!(4.0));
    }

    #[tokio::test]
    async fn bt150_rust_result_carries_canonical_basis_warning_only_while_active() {
        let root_dir = crate::test_temp::TestTempDir::new("bt150-basis-warning");
        let root = root_dir.to_path_buf();
        std::fs::create_dir_all(&root).unwrap();
        let _owner = crate::series_ledger_store::test_owner(&root);
        let state = Arc::new(EngineState {
            candles: crate::candle::CandleStore::new(),
            historical_candles: crate::historical_reader::HistoricalCandleCache::new(),
            http: reqwest::Client::builder().no_proxy().build().unwrap(),
            ls_auth: None,
            candle_ingestion: Arc::new(crate::candle_ingestion::CandleIngestionService::open(root.to_str().unwrap()).unwrap()),
            data_root: root.to_str().unwrap().into(),
            gateway_internal_url: "http://127.0.0.1:9".into(),
            backtest_jobs: backtester::JobStore::new(),
        });
        let rows = ["2026-01-02", "2026-01-05"].into_iter()
            .map(|day| {
                let ts = chrono::NaiveDate::parse_from_str(day, "%Y-%m-%d").unwrap()
                    .and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp();
                crate::candle_csv::Row::legacy(crate::candle::Candle::new(ts, 100., 101., 99., 100., 1000.)).encode()
            })
            .collect::<String>();
        let csv = root.join("candle-store/us/D/AAPL.csv");
        std::fs::create_dir_all(csv.parent().unwrap()).unwrap();
        std::fs::write(&csv, rows).unwrap();
        let checkpoint = root.join("candle-store/_us_update.json");
        let make_checkpoint = |active: bool| {
            let state = json!({
                "campaign_id": "c1", "asset": "equity", "market": "us", "venue": "regular",
                "symbol": "AAPL", "timeframe": "D", "bucket_id": "D:2026-01-05",
                "execution_state": "settled",
                "coverage_state": if active { "missing_retryable" } else { "complete_ls" },
                "ls_attempts": 1, "kis_attempts": 0, "source": "ls",
                "first_seen_at": "2026-01-05T01:00:00Z", "last_seen_at": "2026-01-05T01:00:00Z",
                "next_retry_at": null,
                "last_error_class": if active { "basis_mismatch" } else { "" },
                "last_error": if active { "basis_mismatch: scale mismatch — 한투 재적재(U10) 필요" } else { "" },
                "proof_ids": [], "resolved_at": if active { Value::Null } else { json!("2026-01-06T01:00:00Z") },
                "was_isolated": true,
                "basis_change": if active { json!({
                    "detected_at": "2026-01-05T01:00:00Z",
                    "reference_bucket": "2026-01-02",
                    "ratio": 0.5,
                    "issue_kind": "kis_scale_mismatch"
                }) } else { Value::Null },
            });
            json!({"isolated": {"us:regular:AAPL:D:2026-01-05": {"state": state}}})
        };
        std::fs::write(&checkpoint, make_checkpoint(true).to_string()).unwrap();
        let request = backtester::RunRequest {
            market: "us".into(), session: Some("regular".into()), venue: Some("us".into()),
            symbols: vec!["AAPL".into()], interval: "1d".into(),
            start_date: "2026-01-02".into(), end_date: "2026-01-05".into(),
            initial_capital: 100_000.0, ..Default::default()
        };
        let expected = "AAPL D: 소급 변경 감지 — 옛 배율 이력 포함 가능 (감지 2026-01-05T01:00:00Z). 다시 받기 전까지 옛 배율 이력이 포함될 수 있습니다.";
        let result = execute_backtest(&state, &request, None, None, None).unwrap();
        assert!(result.data_warnings.iter().any(|warning| warning == expected), "{:?}", result.data_warnings);

        std::fs::write(&checkpoint, make_checkpoint(false).to_string()).unwrap();
        let resolved = execute_backtest(&state, &request, None, None, None).unwrap();
        assert!(resolved.data_warnings.iter().all(|warning| warning != expected), "{:?}", resolved.data_warnings);
        drop(state);
    }

    #[tokio::test]
    async fn backtest_run_accepts_direct_us_minutes_and_existing_order_windows() {
        for (interval, session) in [("60m", json!("regular")), ("120m", json!("daytime")), ("240m", Value::Null)] {
            let response = rejected_response(json!({"interval": interval, "session": session, "broker": "unknown"})).await;
            assert_eq!(response["error_code"], "COST_INPUT_INVALID", "{response}");
        }
        for session in ["closed", "all_extended"] {
            let response = rejected_response(json!({"interval": "60m", "session": session, "broker": "unknown"})).await;
            assert_eq!(response["success"], false);
            assert!(response.get("error_code").is_none(), "{response}");
        }
    }

    #[tokio::test]
    async fn result_http_bytes_keep_us_dst_fall_back_curve_in_epoch_order() {
        let root_dir = crate::test_temp::TestTempDir::new("bt91-dst-wire");
        let root = root_dir.to_path_buf();
        std::fs::create_dir_all(&root).unwrap();
        let state = Arc::new(EngineState {
            candles: crate::candle::CandleStore::new(),
            historical_candles: crate::historical_reader::HistoricalCandleCache::new(),
            http: reqwest::Client::builder().no_proxy().build().unwrap(),
            ls_auth: None,
            candle_ingestion: Arc::new(crate::candle_ingestion::CandleIngestionService::open(root.to_str().unwrap()).unwrap()),
            data_root: root.to_str().unwrap().into(),
            gateway_internal_url: "http://127.0.0.1:9".into(),
            backtest_jobs: backtester::JobStore::new(),
        });
        // 2026-11-01 US fall-back: 01:05/01:30 EDT, then 01:05/01:30 EST.
        let at = |s: &str| chrono::DateTime::parse_from_rfc3339(s).unwrap().timestamp();
        let candles = std::collections::HashMap::from([("AAPL".to_string(), [
            "2026-11-01T05:05:00Z", "2026-11-01T05:30:00Z", "2026-11-01T06:05:00Z", "2026-11-01T06:30:00Z",
        ].iter().enumerate().map(|(i, t)| crate::candle::Candle::new(at(t), 100.0 + i as f64, 100.0 + i as f64, 100.0 + i as f64, 100.0 + i as f64, 1_000.0)).collect::<Vec<_>>())]);
        let req = backtester::RunRequest {
            market: "us".into(), symbols: vec!["AAPL".into()], interval: "5m".into(),
            start_date: "2026-11-01".into(), end_date: "2026-11-01".into(), initial_capital: 10_000.0,
            ..Default::default()
        };
        let result = backtester::run(&req, &candles, None, None, None, None).unwrap();
        let keys: Vec<&str> = result.equity_curve.keys().map(String::as_str).collect();
        assert_eq!(keys, ["2026-11-01T01:05:00-04:00", "2026-11-01T01:30:00-04:00", "2026-11-01T01:05:00-05:00", "2026-11-01T01:30:00-05:00"]);
        state.backtest_jobs.save_result("job-dst", &result);
        let response = backtest_result(State(state.clone()), Path("job-dst".to_string())).await;
        let body = axum::body::to_bytes(response.into_body(), usize::MAX).await.unwrap();
        let text = std::str::from_utf8(&body).unwrap();
        let positions: Vec<usize> = keys.iter().map(|k| text.find(&format!("\"{k}\":")).expect(k)).collect();
        assert!(positions.windows(2).all(|w| w[0] < w[1]), "wire order must be epoch order: {positions:?}");
        drop(state);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn backtest_run_response_preserves_known_reason_code() {
        let response = rejected_response(json!({"broker": "unknown"})).await;
        assert_eq!(response, json!({
            "success": false, "error_code": "COST_INPUT_INVALID",
            "message": "비용 입력값이 올바르지 않습니다. 증권사, 수수료, 매도세와 슬리피지를 확인해 주세요."
        }));
    }

    #[tokio::test]
    async fn backtest_run_response_uses_known_code_before_korean_detail() {
        let response = rejected_response(json!({"tax_rate": 0.01})).await;
        assert_eq!(response, json!({
            "success": false, "error_code": "COST_INPUT_INVALID",
            "message": "비용 입력값이 올바르지 않습니다. 증권사, 수수료, 매도세와 슬리피지를 확인해 주세요."
        }));
    }

    #[tokio::test]
    async fn invalid_rebalance_period_and_validation_fraction_are_refused_in_plain_korean() {
        for message in [OOS_FRACTION_INVALID, SESSION_CONTEXT_REQUIRED] {
            assert!(is_user_sentence(message), "{message}");
        }
        let zero = rejected_response(json!({"portfolio_allocation": "equal_rebalance", "rebalance_every_bars": 0, "commission_rate": 0.0})).await;
        assert_eq!(zero, json!({"success": false, "message": "재배분 주기는 1개 이상의 캔들로 설정해 주세요."}));
        let unknown = rejected_response(json!({"portfolio_allocation": " equal_rebalance ", "rebalance_every_bars": 5})).await;
        assert_eq!(unknown["success"], json!(false));
        assert!(unknown["message"].as_str().unwrap().contains("자본 배분 방식"));
        for fraction in [0.0, 0.04, 0.91, 1.5, -0.1] {
            let refused = rejected_response(json!({"oos_fraction": fraction, "commission_rate": 0.0})).await;
            assert_eq!(refused, json!({"success": false, "message": OOS_FRACTION_INVALID}), "{fraction}");
        }
    }

    #[tokio::test]
    async fn dynamic_universe_preflight_rejects_every_non_pit_or_oversized_request() {
        let dynamic = |extra: Value| {
            let mut config = json!({"rebalance_schedule": "monthly", "top_n": 3, "market": "us", "rank_by": "return_pct", "filters": {"return_days": 5}});
            config.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
            config
        };
        let pool = |n: usize| json!((0..n).map(|i| format!("S{i}")).collect::<Vec<_>>());
        let cases = [
            (json!({"symbols": [], "dynamic_universe": dynamic(json!({"candidate_symbols": pool(201)}))}), "DYNAMIC_UNIVERSE_CANDIDATE_LIMIT"),
            (json!({"symbols": [], "dynamic_universe": dynamic(json!({"top_n": 51}))}), "DYNAMIC_UNIVERSE_TOP_N_LIMIT"),
            (json!({"symbols": [], "dynamic_universe": dynamic(json!({"filters": {"return_days": 5, "industry_code": "530"}}))}), "PIT_UNSUPPORTED_FILTER"),
            (json!({"symbols": [], "interval": "5m", "dynamic_universe": dynamic(json!({"candidate_symbols": ["AAPL"]}))}), "DYNAMIC_UNIVERSE_INTERVAL"),
            (json!({"symbols": [], "portfolio_allocation": "equal_rebalance", "rebalance_every_bars": 5, "dynamic_universe": dynamic(json!({"candidate_symbols": ["AAPL"]}))}), "equal_rebalance"),
            (json!({"symbols": [], "portfolio_allocation": "shared_cash", "dynamic_universe": dynamic(json!({"candidate_symbols": ["AAPL"]}))}), "공유 현금"),
            (json!({"symbols": ["AAPL"], "dynamic_universe": dynamic(json!({"candidate_symbols": ["MSFT"]}))}), "서로 다릅니다"),
            // A store without the by-id identity proof cannot prove PIT membership: fail closed.
            (json!({"symbols": [], "dynamic_universe": dynamic(json!({"candidate_symbols": ["AAPL"]}))}), "PIT_MEMBERSHIP_UNPROVEN"),
        ];
        for (overrides, expected) in cases {
            let mut overrides = overrides;
            overrides["commission_rate"] = json!(0.0);
            let response = rejected_response(overrides.clone()).await;
            assert_eq!(response["success"], json!(false), "{overrides}");
            assert_eq!(response["error_code"], json!("DYNAMIC_UNIVERSE_REJECTED"), "{overrides}");
            assert!(response["message"].as_str().unwrap().contains(expected), "{expected}: {response}");
        }
        let missing = rejected_response(json!({"portfolio_allocation": "dynamic_universe", "commission_rate": 0.0})).await;
        assert_eq!(missing["error_code"], json!("DYNAMIC_UNIVERSE_REJECTED"));
    }

    #[test]
    fn oos_fraction_bounds_are_inclusive_and_finite() {
        assert!(valid_oos_fraction(0.05) && valid_oos_fraction(0.9) && valid_oos_fraction(0.3));
        assert!(!valid_oos_fraction(0.049) && !valid_oos_fraction(0.901));
        assert!(!valid_oos_fraction(f64::NAN) && !valid_oos_fraction(f64::INFINITY));
    }

    #[test]
    fn session_trigger_strategy_needs_a_selected_session() {
        let plan = graph_runtime::model::RuntimeGraphPlan {
            entrypoints: vec![graph_runtime::model::RuntimeGraphEntrypoint { id: "t".into(), trigger: "session_open".into() }],
            params: BTreeMap::new(),
            state_defaults: BTreeMap::new(),
            risk: Default::default(),
            position_sizing: None,
            order: None,
            nodes: Default::default(),
            incoming: Default::default(),
            outgoing: Default::default(),
        };
        assert_eq!(session_context_rejection(Some(&plan), None), Some(SESSION_CONTEXT_REQUIRED));
        assert_eq!(session_context_rejection(Some(&plan), Some("  ")), Some(SESSION_CONTEXT_REQUIRED));
        assert_eq!(session_context_rejection(Some(&plan), Some("J")), None);
        assert_eq!(session_context_rejection(None, None), None);
    }

    #[test]
    fn user_error_inventory_rows() {
        // Same rows as LEAN tests/test_lean_http_error_contract.py::test_user_error_inventory_row.
        let fixture: Value = serde_json::from_str(include_str!(
            "../../backtester/tests/fixtures/backtest_user_error_inventory.json"
        ))
        .unwrap();
        let rows = fixture["rows"].as_array().unwrap();
        assert!(!rows.is_empty());
        for row in rows {
            let path = match row["path"].as_str().unwrap() {
                // http literals are returned as-is, so they must already be user sentences.
                "preflight" | "http" => ErrorPath::Preflight,
                "strategy_read" => ErrorPath::StrategyRead,
                "job" => ErrorPath::Job,
                // LEAN request-model validators (HTTP 422); asserted by the LEAN test only.
                "request" => continue,
                other => panic!("unknown path {other}"),
            };
            let reason = row["reason"].as_str().unwrap().to_string();
            let reason = match row["wrap"].as_str() {
                Some(code) => with_code(code, reason),
                None => reason,
            };
            let (code, message) = user_error(&reason, path);
            assert_eq!(
                (json!(code), json!(message)),
                (row["error_code"].clone(), row["message"].clone()),
                "{}",
                row["id"]
            );
        }
    }

    #[test]
    fn failed_job_status_keeps_code_and_job_guidance() {
        let root_dir = crate::test_temp::TestTempDir::new("qa-b-fix-t-f3");
        let root = root_dir.to_path_buf();
        std::fs::create_dir_all(&root).unwrap();
        let state = EngineState {
            candles: crate::candle::CandleStore::new(),
            historical_candles: crate::historical_reader::HistoricalCandleCache::new(),
            http: reqwest::Client::builder().no_proxy().build().unwrap(),
            ls_auth: None,
            candle_ingestion: Arc::new(crate::candle_ingestion::CandleIngestionService::open(root.to_str().unwrap()).unwrap()),
            data_root: root.to_str().unwrap().into(),
            gateway_internal_url: "http://127.0.0.1:9".into(),
            backtest_jobs: backtester::JobStore::new(),
        };
        let request = backtester::RunRequest {
        provider_gap_context: None, symbols: vec!["005930".into()], ..Default::default() };
        state.backtest_jobs.submit(&request, "job-1");
        fail_job(&state, "job-1", "SERIES_INPUT_UNAVAILABLE: kospi@1d: coverage through 20260331");
        let status = serde_json::to_value(state.backtest_jobs.status("job-1").unwrap()).unwrap();
        assert_eq!(status["error_code"], "SERIES_INPUT_UNAVAILABLE");
        assert_eq!(status["error"], "백테스트 실행 중 실패했습니다. 비교에 필요한 캔들이 부족합니다. 캔들 관리에서 종목과 기간을 확인해 주세요.");
        drop(state);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn backtest_run_strategy_read_failures_use_file_guidance() {
        for overrides in [
            json!({"yaml_content": "metadata: [골든크로스", "commission_rate": 0.0}),
            json!({"yaml_content": "", "strategy_id": "없는전략", "commission_rate": 0.0}),
        ] {
            let response = rejected_response(overrides).await;
            assert_eq!(response, json!({"success": false,
                "message": "전략 파일을 읽을 수 없습니다. 전략 목록을 새로고침하거나 파일 내용을 확인한 뒤 다시 선택해 주세요."}));
        }
    }

    #[tokio::test]
    async fn bt92_preflight_rejects_invalid_symbols_capital_and_dates() {
        for (overrides, label) in [
            (json!({"symbols": []}), "empty-symbols"),
            (json!({"symbols": ["AAPL", " aapl "]}), "duplicate-symbols"),
            (json!({"initial_capital": 0.0}), "zero-capital"),
            (json!({"initial_capital": -5.0}), "negative-capital"),
            (json!({"start_date": "2026-03-31", "end_date": "2026-01-02"}), "start-after-end"),
            (json!({"start_date": "2026-13-01"}), "invalid-date"),
        ] {
            let response = rejected_response(overrides).await;
            assert_eq!(response["success"], false, "{label}: {response}");
            assert!(response.get("error_code").is_none(), "{label}: {response}");
        }
    }

    #[test]
    fn bt92_preflight_bounds_reject_oversized_and_nonfinite_inputs() {
        use super::{validate_backtest_inputs, MAX_BACKTEST_SYMBOLS};
        let symbols = vec!["AAPL".to_string()];
        assert!(validate_backtest_inputs(&symbols, f64::NAN, "2026-01-02", "2026-01-02", true).is_err());
        assert!(validate_backtest_inputs(&symbols, f64::INFINITY, "2026-01-02", "2026-01-02", true).is_err());
        assert!(validate_backtest_inputs(&symbols, 1e16, "2026-01-02", "2026-01-02", true).is_err());
        let too_many = (0..=MAX_BACKTEST_SYMBOLS).map(|i| format!("S{i}")).collect::<Vec<_>>();
        assert!(validate_backtest_inputs(&too_many, 1_000., "2026-01-02", "2026-01-02", true).is_err());
        assert!(validate_backtest_inputs(&symbols, 1_000., "20260102", "20261231", true).is_ok());
        assert!(validate_backtest_inputs(&symbols, 1_000., "2026-01-02", "2026-01-02", true).is_ok());
    }

    #[tokio::test]
    async fn bt92_worker_panic_fails_the_job_instead_of_sticking_running() {
        let root_dir = crate::test_temp::TestTempDir::new("bt92-worker-panic");
        let root = root_dir.to_path_buf();
        std::fs::create_dir_all(&root).unwrap();
        let state = Arc::new(EngineState {
            candles: crate::candle::CandleStore::new(),
            historical_candles: crate::historical_reader::HistoricalCandleCache::new(),
            http: reqwest::Client::builder().no_proxy().build().unwrap(),
            ls_auth: None,
            candle_ingestion: Arc::new(crate::candle_ingestion::CandleIngestionService::open(root.to_str().unwrap()).unwrap()),
            data_root: root.to_str().unwrap().into(),
            gateway_internal_url: "http://127.0.0.1:9".into(),
            backtest_jobs: backtester::JobStore::new(),
        });
        let request = backtester::RunRequest {
            symbols: vec!["AAPL".into()], ..Default::default()
        };
        state.backtest_jobs.submit(&request, "panic-job");
        state.backtest_jobs.mark_running("panic-job", "started");
        super::spawn_backtest_worker(Arc::clone(&state), "panic-job".into(), || {
            panic!("simulated backtest worker panic")
        });
        let mut status = None;
        for _ in 0..300 {
            status = state.backtest_jobs.status("panic-job");
            if status.as_ref().is_some_and(|status| status.state == "failed") {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        let status = status.expect("job remains in the store");
        assert_eq!(status.state, "failed", "panic must not leave the job running");
        assert!(status.error.is_some(), "{status:?}");
        drop(state);
        std::fs::remove_dir_all(root).unwrap();
    }

}

#[cfg(test)]
#[path = "backtest_api/series_target_tests.rs"]
mod series_target_tests;
#[cfg(test)]
#[path = "backtest_api/investor_flow_tests.rs"]
mod investor_flow_tests;
