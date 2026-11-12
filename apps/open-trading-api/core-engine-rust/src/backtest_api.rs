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

use crate::state::EngineState;
use crate::{
    backtester, dsl, graph_plan_requires_external_series, graph_runtime, load_strategy_doc,
    new_backtest_job_id, parser, strategy,
};

#[derive(Debug, Deserialize)]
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
    let message = match code.and_then(|code| table.codes.get(code)) {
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

fn preflight_rejection(reason: &str) -> Json<Value> {
    rejection(reason, ErrorPath::Preflight)
}

fn strategy_read_rejection(reason: &str) -> Json<Value> {
    rejection(reason, ErrorPath::StrategyRead)
}

fn fail_job(state: &EngineState, job_id: &str, reason: &str) {
    warn!(reason, "backtest job failed");
    let (code, message) = user_error(reason, ErrorPath::Job);
    state.backtest_jobs.fail(job_id, code.as_deref(), &message);
}

pub(crate) async fn backtest_run(
    State(state): State<Arc<EngineState>>,
    Json(req): Json<BacktestRunRequest>,
) -> Json<Value> {
    // Only user-visible simulation inputs; legacy access_token/mode are excluded.
    let input_settings = json!({
        "strategy_id": req.strategy_id, "yaml_content": req.yaml_content,
        "symbols": req.symbols, "start_date": req.start_date, "end_date": req.end_date,
        "interval": req.interval, "initial_capital": req.initial_capital,
        "market": req.market, "session": req.session, "venue": req.venue,
        "broker": req.broker, "commission_rate": req.commission_rate,
        "tax_rate": req.tax_rate, "slippage": req.slippage,
        "param_overrides": req.param_overrides, "parameter_grid": req.parameter_grid,
        "oos_fraction": req.oos_fraction, "bootstrap_samples": req.bootstrap_samples,
        "validation_seed": req.validation_seed, "max_volume_participation_pct": req.max_volume_participation_pct,
        "membership_mode": req.membership_mode, "portfolio_allocation": req.portfolio_allocation,
        "rebalance_every_bars": req.rebalance_every_bars
    });
    let market = if req.market.trim().is_empty() {
        "kr"
    } else {
        req.market.trim()
    };
    if !matches!(market.to_ascii_lowercase().as_str(), "kr" | "us") {
        return Json(json!({"success": false, "message": "국내 주식 또는 미국 주식을 선택해 주세요."}));
    }
    let Some(selected_session) = req
        .session
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    else {
        return Json(json!({
            "success": false,
            "message": "거래 시간대를 선택해 주세요."
        }));
    };
    let definition = match crate::session_evaluation::SessionContracts::load()
        .map_err(|error| error.to_string())
        .and_then(|contracts| contracts.session(selected_session).cloned())
    {
        Ok(definition) => definition,
        Err(_message) => return Json(json!({"success":false,"message":"거래 시간대 정보를 확인할 수 없습니다. 시간대를 다시 선택하고, 계속 실패하면 운영자 런북에 따라 코어 엔진 상태를 점검해 주세요."})),
    };
    if definition.is_us() != market.eq_ignore_ascii_case("us") {
        return Json(json!({
            "success": false,
            "message": "시장과 거래 시간대가 맞지 않습니다. 실행 조건을 확인해 주세요."
        }));
    }
    if market.eq_ignore_ascii_case("us") {
        let Some(session) = crate::us_session::parse_session_token(req.session.as_deref()) else {
            return Json(json!({
                "success": false,
                "message": "미국 주식 거래 시간대를 선택해 주세요."
            }));
        };
        if session == crate::us_session::CLOSED {
            return Json(json!({"success": false, "message": "장 마감 시간대에는 백테스트할 수 없습니다. 거래 시간대를 선택해 주세요."}));
        }
        let interval = match backtester::CandleInterval::parse(&req.interval) {
            Ok(interval) => interval,
            Err(_error) => return Json(json!({"success": false, "message": "지원하지 않는 캔들 주기입니다. 주기를 다시 선택해 주세요."})),
        };
        // D/W/M/Y always consume official US regular-session bars. The stored
        // job session still supplies graph timezone/trading-date semantics.
        if let backtester::CandleInterval::Minute(minutes) = interval {
            if !crate::us_session::session_grid_exact(minutes) {
                return Json(json!({
                    "success": false,
                    "message": format!(
                        "미국 주식 {minutes}분봉은 거래 시간대 경계를 넘습니다. 1·3·5·10·15·30분봉 중 선택해 주세요."
                    )
                }));
            }
        }
    } else {
        let session = selected_session;
        let expected =
            match crate::candle_store::normalize_venue(req.venue.as_deref().unwrap_or("krx")) {
                "nxt" => "NX",
                "unified" => "UN",
                _ => "J",
            };
        if !session.trim().eq_ignore_ascii_case(expected) {
            return Json(json!({
                "success": false,
                "message": "국내 주식 거래소와 거래 시간대가 맞지 않습니다. 실행 조건을 확인해 주세요."
            }));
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
    if !matches!(req.fill_model.as_str(), "candle_close" | "order_book") {
        return Json(
            json!({"success": false, "message": "체결 방식을 캔들 종가 또는 호가 기준으로 선택해 주세요."}),
        );
    }
    if req.fill_model == "order_book" && req.book_snapshots.is_empty() {
        return Json(json!({
            "success": false,
            "message": "호가 기준 체결에는 시각별 호가 데이터가 필요합니다. 데이터를 추가하거나 체결 방식을 변경해 주세요."
        }));
    }
    if !matches!(
        req.portfolio_allocation.as_str(),
        "equal_static" | "equal_rebalance"
    ) {
        return Json(
            json!({"success": false, "message": "자본 배분 방식을 균등 고정 또는 주기적 균등 재배분으로 선택해 주세요."}),
        );
    }
    if req.portfolio_allocation == "equal_rebalance"
        && req.rebalance_every_bars.unwrap_or_default() == 0
    {
        return Json(
            json!({"success": false, "message": "재배분 주기는 1개 이상의 캔들로 설정해 주세요."}),
        );
    }
    let costs = match resolve_request_costs(&state, &req, market) {
        Ok(costs) => costs,
        Err(message) => return preflight_rejection(&message),
    };
    let yaml_content = req.yaml_content.trim();
    if yaml_content.is_empty() && req.strategy_id.trim().is_empty() {
        return Json(json!({
            "success": false,
            "message": "전략을 선택하거나 전략 파일을 올려 주세요.",
        }));
    }
    let membership_evidence = match crate::master::point_in_time_membership_evidence(
        &state.data_root,
        &req.symbols,
        &req.start_date,
        &req.end_date,
        &req.membership_mode,
    ) {
        Ok(evidence) => evidence,
        Err(error) => {
            warn!("backtest membership evidence unavailable: {error}");
            req.symbols.iter().map(|symbol| crate::master::PointInTimeMembershipEvidence {
                symbol: symbol.clone(),
                status: "ledger_unavailable".into(),
                reason: "membership evidence could not be read".into(),
                generation: None,
                requested_start: req.start_date.clone(), requested_end: req.end_date.clone(),
                source: None, first_observed_date: None, last_observed_date: None,
                terminal_position_policy: None,
            }).collect()
        }
    };

    if !yaml_content.is_empty() {
        if !req.parameter_grid.is_empty() {
            return Json(json!({
                "success": false,
                "message": "설정값 탐색에는 저장된 전략이 필요합니다. 저장된 전략을 선택해 주세요."
            }));
        }
        let strategy_doc = match parser::parse_yaml_str(req.yaml_content.as_str()) {
            Ok(doc) => doc,
            Err(err) => return strategy_read_rejection(&err.to_string()),
        };
        let (buy, sell, graph_plan) = match prepare_risk_strategy(&strategy_doc, &req.param_overrides, &req.interval, &req.risk_policy, &market.to_ascii_lowercase()) {
            Ok(prepared) => prepared,
            Err(message) => return preflight_rejection(&message),
        };

        let request = backtester::RunRequest {
        provider_gap_context: None,
            bar_settlements: BTreeMap::new(),
            krx_instruments: BTreeMap::new(),
            strategy_id: if req.strategy_id.trim().is_empty() {
                format!("inline:{}", strategy_doc.metadata.name)
            } else {
                req.strategy_id.trim().to_string()
            },
            strategy_name: strategy_doc.metadata.name.clone(),
            symbols: req.symbols.clone(),
            start_date: req.start_date.clone(),
            end_date: req.end_date.clone(),
            interval: req.interval.clone(),
            market: market.to_ascii_lowercase(),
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
            portfolio_allocation: req.portfolio_allocation.clone(),
            rebalance_every_bars: req.rebalance_every_bars,
            membership_mode: req.membership_mode.clone(),
            membership_evidence: membership_evidence.clone(),
            feature_observations: req.feature_observations.clone(),
        };
        return enqueue_backtest_job(state, request, buy, sell, graph_plan, input_settings);
    }

    let strategy_doc = match load_strategy_doc(&state, &req.strategy_id) {
        Ok(doc) => doc,
        Err(err) => return strategy_read_rejection(&err.to_string()),
    };
    let candidate_params = match expand_parameter_grid(
        &req.param_overrides,
        &req.parameter_grid,
        req.max_grid_candidates,
    ) {
        Ok(rows) => rows,
        Err(message) => return preflight_rejection(&message),
    };
    if candidate_params.len() > 1 {
        if req.oos_fraction.is_none() {
            return Json(json!({
                "success": false,
                "message": "설정값 탐색에 사용할 검증 구간 비율을 지정해 주세요."
            }));
        }
        let mut prepared = Vec::with_capacity(candidate_params.len());
        for params in candidate_params {
            let (buy, sell, graph_plan) = match prepare_risk_strategy(&strategy_doc, &params, &req.interval, &req.risk_policy, &market.to_ascii_lowercase()) {
                Ok(prepared) => prepared,
                Err(message) => return preflight_rejection(&message),
            };
            prepared.push((params, buy, sell, graph_plan));
        }
        let request = backtester::RunRequest {
        provider_gap_context: None,
            bar_settlements: BTreeMap::new(),
            krx_instruments: BTreeMap::new(),
            strategy_id: req.strategy_id.trim().to_string(),
            strategy_name: strategy_doc.metadata.name.clone(),
            symbols: req.symbols.clone(),
            start_date: req.start_date.clone(),
            end_date: req.end_date.clone(),
            interval: req.interval.clone(),
            market: market.to_ascii_lowercase(),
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
            membership_mode: req.membership_mode.clone(),
            fill_model: req.fill_model.clone(),
            book_snapshots: req.book_snapshots.clone(),
            portfolio_allocation: req.portfolio_allocation.clone(),
            rebalance_every_bars: req.rebalance_every_bars,
            membership_evidence,
            feature_observations: req.feature_observations.clone(),
        };
        return enqueue_backtest_grid_job(
            state,
            request,
            prepared,
            req.max_grid_parallelism.clamp(1, 4),
            input_settings,
        );
    }
    let params = candidate_params.into_iter().next().unwrap_or_default();
    let (buy, sell, graph_plan) = match prepare_risk_strategy(&strategy_doc, &params, &req.interval, &req.risk_policy, &market.to_ascii_lowercase()) {
        Ok(prepared) => prepared,
        Err(message) => return preflight_rejection(&message),
    };
    let request = backtester::RunRequest {
        provider_gap_context: None,
            bar_settlements: BTreeMap::new(),
            krx_instruments: BTreeMap::new(),
        strategy_id: req.strategy_id.trim().to_string(),
        strategy_name: strategy_doc.metadata.name.clone(),
        symbols: req.symbols.clone(),
        start_date: req.start_date.clone(),
        end_date: req.end_date.clone(),
        interval: req.interval.clone(),
        market: market.to_ascii_lowercase(),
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
        portfolio_allocation: req.portfolio_allocation.clone(),
        rebalance_every_bars: req.rebalance_every_bars,
        membership_mode: req.membership_mode.clone(),
        membership_evidence,
        feature_observations: req.feature_observations.clone(),
    };
    enqueue_backtest_job(state, request, buy, sell, graph_plan, input_settings)
}

/// 요청 비용을 비용 기본표로 해석한다. 정할 수 없으면 작업을 만들기 전에 거부한다.
fn resolve_request_costs(
    state: &EngineState,
    req: &BacktestRunRequest,
    market: &str,
) -> Result<backtester::costs::ResolvedCosts, String> {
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
    backtester::costs::resolve(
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
    )
}

// Shared preflight for raw YAML, saved documents and each grid candidate.
type PreparedStrategy = (Option<dsl::Condition>, Option<dsl::Condition>, Option<graph_runtime::model::RuntimeGraphPlan>);
pub(crate) fn prepare_strategy(doc: &parser::KisStrategy, overrides: &BTreeMap<String, Value>, interval: &str, market: &str) -> Result<PreparedStrategy, String> {
    backtester::validate_historical_document(doc, overrides)?;
    let plan = graph_runtime::model::build_plan_from_strategy(doc, overrides)?;
    if let Some(error) = historical_replay_unsupported_reason(plan.as_ref(), interval, market) { return Err(error); }
    let (buy, sell) = if plan.is_some() { (None, None) } else {
        strategy::ensure_strategy_runtime_supported(doc)?;
        strategy::conditions_from_strategy_with_params(doc, overrides)?
    };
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

pub(crate) async fn backtest_result(
    State(state): State<Arc<EngineState>>,
    Path(job_id): Path<String>,
) -> Json<Value> {
    match state.backtest_jobs.result(&job_id) {
        Some(result) => Json(json!({"success": true, "job_id": job_id, "data": result})),
        None => match state.backtest_jobs.status(&job_id) {
            Some(status) => Json(json!({
                "success": false,
                "message": "백테스트 결과가 아직 준비되지 않았습니다. 작업 상태를 확인해 주세요.",
                "status": status,
            })),
            None => Json(json!({"success": false, "message": "백테스트 작업을 찾을 수 없습니다. 실행 목록을 새로고침해 주세요."})),
        },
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
    let body = if let Some(original) = state.backtest_jobs.result(&job_id) {
        backtester::deterministic_factsheet_pdf(&original)
    } else {
        backtester::report::common_factsheet_pdf(&result)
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

    let state_for_task = Arc::clone(&state);
    let request_for_task = request.clone();
    let job_id_for_task = job_id.clone();
    tokio::spawn(async move {
        state_for_task.backtest_jobs.mark_running(
            &job_id_for_task,
            format!("종목 시세 데이터 준비 중 ({}개)", request_for_task.symbols.len()),
        );
        match execute_backtest(&state_for_task, &request_for_task, buy, sell, graph_plan).await {
            Ok(mut result) => {
                result.run_id = job_id_for_task.clone();
                result.input_settings = Some(input_settings);
                state_for_task
                    .backtest_jobs
                    .mark_running(&job_id_for_task, "백테스트 연산 완료. 결과를 저장하고 있습니다.");
                state_for_task
                    .backtest_jobs
                    .save_result(&job_id_for_task, &result);
            }
            Err(err) => fail_job(&state_for_task, &job_id_for_task, &err),
        }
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
    max_parallelism: usize,
    input_settings: Value,
) -> Json<Value> {
    let job_id = new_backtest_job_id();
    let candidate_count = candidates.len();
    state.backtest_jobs.submit(&request, &job_id);
    let state_for_task = Arc::clone(&state);
    let request_for_task = request.clone();
    let job_id_for_task = job_id.clone();
    tokio::spawn(async move {
        state_for_task.backtest_jobs.mark_running(
            &job_id_for_task,
            format!(
                "설정값 검증 중 ({}개 조합, 최대 {}개 동시 실행)",
                candidates.len(),
                max_parallelism
            ),
        );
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
                running.spawn(async move {
                    let result =
                        execute_backtest(&child_state, &child_request, buy, sell, graph_plan).await;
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
        let score = |result: &backtester::BacktestResult| {
            result
                .validation
                .as_ref()
                .and_then(|summary| summary.rolling_oos.as_ref())
                .map(|oos| oos.train_return_pct)
                .unwrap_or(f64::NEG_INFINITY)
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
            selection_metric: "expanding_train_return_pct",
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
            .save_result(&job_id_for_task, &selected);
    });
    Json(
        json!({"success": true, "job_id": job_id, "status": "pending", "grid_candidates": candidate_count}),
    )
}

/// 지수 계열 워밍업 여유(달력일). 일봉 MA200 도 익을 만큼 넉넉하게 잡는다.
/// 남으면 백테스트 구간 밖이라 무해하고, 모자라면 구간 앞머리에서 지표가
/// 안 익어 조건이 조용히 거짓이 된다.
const INDEX_SERIES_LOOKBACK_DAYS: i64 = 420;

/// 백테스트용 지수 계열. E2의 canonical index store가 요청 창을 모두 덮어야
/// 하고, 부족하면 E1 `consumer_store_miss`를 남기고 명시 실패한다.
#[allow(clippy::too_many_arguments)]
/// Keep a reason's own code; add `code` only to an uncoded reason (LEAN `with_code`).
fn with_code(code: &str, reason: String) -> String {
    if reason_code(&reason).0.is_some() { reason } else { format!("{code}: {reason}") }
}

fn series_input_error(error: String) -> String {
    with_code("SERIES_INPUT_UNAVAILABLE", error)
}

async fn load_backtest_index_series(
    state: &Arc<EngineState>,
    spec: crate::series_fetch::IndexTargetSpec,
    target: &str,
    timeframe: &str,
    request: &backtester::RunRequest,
) -> Result<Vec<crate::candle::Candle>, String> {
    let to_ymd = |value: &str| value.replace('-', "");
    let end = to_ymd(&request.end_date);
    let start = chrono::NaiveDate::parse_from_str(&to_ymd(&request.start_date), "%Y%m%d")
        .ok()
        .and_then(|d| d.checked_sub_signed(chrono::Duration::days(INDEX_SERIES_LOOKBACK_DAYS)))
        .map(|d| d.format("%Y%m%d").to_string())
        .unwrap_or_else(|| to_ymd(&request.start_date));

    let inputs = spec.backtest_inputs();
    // Range-bound daily reads and store reads are input adapters. Both resolve
    // to the same canonical proof-bearing index store; neither invokes a broker.
    let candles = if let Some(code) = spec.domestic_code.filter(|_| timeframe == "1d") {
        crate::series_fetch::load_domestic_index_series_range(state, code, timeframe, &start, &end).await
    } else {
        crate::benchmark_store::read(&state.historical_candles, &state.data_root, spec.market, timeframe, target)
    }.map_err(|e| if inputs.preserved_error_prefix.is_some_and(|prefix| e.starts_with(prefix)) { e }
        else { format!("SERIES_INPUT_UNAVAILABLE: {target}@{timeframe}: {e}") })?;
    validate_backtest_index_series(&candles, target, timeframe)?;
    info!(
        "backtest index series {target}@{timeframe}: candle-store {} bars ({start}~{end})",
        candles.len()
    );
    Ok(candles)
}

async fn load_optional_backtest_index_series(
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

async fn execute_backtest(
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
    if !request.is_us() {
        resolved_request.krx_instruments = backtester::krx_tick::load_instruments(&state.data_root, &request.symbols, &request.start_date, &request.end_date).map_err(|e| e.to_string())?;
    }
    let request = &resolved_request;
    // The comparison curve is optional: a missing/unreadable benchmark only drops
    // the curve and adds a notice; it never rejects the backtest itself.
    let mut benchmark_notice: Option<String> = None;
    let benchmark_curve = request
        .candle_interval()
        .ok()
        .filter(|interval| interval.supports_benchmark())
        .map(|_| {
            backtester::load_benchmark_curve(
                &state.historical_candles,
                &state.data_root,
                request.market_label(),
                &request.start_date,
                &request.end_date,
            )
        })
        .transpose()
        .unwrap_or_else(|error| {
            warn!("benchmark curve unavailable: {error}");
            benchmark_notice = Some("비교 지수 자료를 읽지 못해 비교 곡선 없이 실행했습니다.".into());
            None
        })
        .flatten();
    if benchmark_curve.is_none() && benchmark_notice.is_none()
        && request.candle_interval().is_ok_and(|interval| interval.supports_benchmark())
    {
        benchmark_notice = Some("비교 지수 자료가 없어 비교 곡선 없이 실행했습니다.".into());
    }
    let with_notice = |result: Result<backtester::BacktestResult, String>| {
        result.map(|mut result| {
            result.data_warnings.extend(benchmark_notice.clone());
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
                    load_optional_backtest_index_series(state,spec,&series_ref.target,&series_ref.timeframe).await?
                } else {
                    load_backtest_index_series(state,spec,&series_ref.target,&series_ref.timeframe,request).await?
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
                let candles=load_optional_backtest_index_series(state,spec,&series_ref.target,&source_ref.timeframe).await?;
                index_map.insert(source_ref,candles);
            }
        }
        // beta/alpha benchmark series are a separate LS-only capability. Seed
        // their persistent store before the synchronous replay loader reads it.
        let benchmark_requests =
            graph_runtime::model::collect_runtime_benchmark_requests(plan, &base_tf);
        for symbol in request
            .symbols
            .iter()
            .filter(|_| !benchmark_requests.is_empty())
        {
            let market = if request.is_us() {
                graph_runtime::model::RuntimeBenchmarkMarket::Us
            } else {
                crate::series_fetch::benchmark_market_for_symbol(&state.data_root, symbol).map_err(series_input_error)?
            };
            let selected_session = request.session_label();
            let session = match market {
                graph_runtime::model::RuntimeBenchmarkMarket::Kospi
                | graph_runtime::model::RuntimeBenchmarkMarket::Kosdaq => {
                    match request.venue_label().as_str() {
                        "krx" => Some("J"),
                        "nxt" => Some("NX"),
                        "unified" => Some("UN"),
                        _ => None,
                    }
                }
                graph_runtime::model::RuntimeBenchmarkMarket::Us => Some(selected_session.as_str()),
            };
            for benchmark in &benchmark_requests {
                // Benchmark data absence is not a run failure: the beta/alpha
                // node alone is left without a value (see build_graph_series).
                let Ok(required_through_ts) = backtester::required_benchmark_through_ts(
                    &state.data_root,
                    request,
                    plan,
                    symbol,
                    benchmark,
                    &index_map,
                ) else { continue };
                crate::series_fetch::validate_benchmark_session(
                    market,
                    &benchmark.timeframe,
                    session,
                )?;
                let target = graph_runtime::model::resolve_runtime_benchmark_target(
                    &benchmark.requested_target,
                    market,
                )?;
                if benchmark.timeframe == "1y" {
                    let spec = crate::series_fetch::index_target_spec(&target)
                        .ok_or_else(|| format!("SERIES_TARGET_UNSUPPORTED: series_target={target}"))?;
                    if let Err(error) =
                        load_backtest_index_series(state, spec, &target, &benchmark.timeframe, request).await
                    {
                        warn!("benchmark {target}@{} unavailable: {error}", benchmark.timeframe);
                    }
                    continue;
                }
                if let Err(error) = crate::series_fetch::load_or_fetch_runtime_benchmark(
                    state,
                    market,
                    &target,
                    &benchmark.timeframe,
                    benchmark.minimum_bars,
                    required_through_ts,
                )
                .await
                {
                    warn!("benchmark {target}@{} unavailable: {error}", benchmark.timeframe);
                }
            }
        }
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
        .map_err(|err| err.to_string()));
    }

    let load_summary = backtester::load_candle_map(&state.data_root, request)
        .await
        .map_err(|err| err.to_string())?;
    info!(
        "backtest candles loaded: symbols={} cache_hits={} cache_misses={}",
        load_summary.candles_by_symbol.len(),
        load_summary.cache_hits,
        load_summary.cache_misses
    );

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
    backtester::domestic_auxiliary_timestamps(&state.data_root, &req.timeframe, &req.labels,
        &req.start_date, &req.end_date)
        .map(|timestamps| Json(json!({"timestamps": timestamps})))
        .map_err(|e| (StatusCode::UNPROCESSABLE_ENTITY,
            Json(json!({"error": format!("SERIES_INPUT_UNAVAILABLE: {e}")}))))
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
            let root=std::env::temp_dir().join(format!("uncover-d2-index-{}",crate::candle_wal::tx_id()));
            std::fs::create_dir_all(&root).unwrap();
            let state=std::sync::Arc::new(crate::series_fetch::tests::n7f_test_state(&root,"http://127.0.0.1:1"));
            let spec=crate::series_fetch::index_target_spec(target).unwrap();
            assert!(super::load_optional_backtest_index_series(&state,spec,target,timeframe).await.unwrap().is_empty());
            let source_tf=if target=="spx" {"1mo"}else{timeframe};
            let path=crate::benchmark_store::csv_path(root.to_str().unwrap(),spec.market,source_tf,target).unwrap();
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path,"broken,row\n").unwrap();
            let failure=super::load_optional_backtest_index_series(&state,spec,target,timeframe).await.unwrap_err();
            assert!(failure.contains("invalid candle-store"),"{failure}");
            assert_eq!(std::fs::read_to_string(&path).unwrap(),"broken,row\n");
            std::fs::remove_dir_all(root).unwrap();
        }
    }

    #[tokio::test]
    async fn krus_external_index_loader_keeps_received_rows_and_actual_errors() {
        for (target, timeframe) in [("kospi", "1d"), ("spx", "1d"), ("kospi", "1w"), ("spx", "1w")] {
            let root = std::env::temp_dir().join(format!("krus-index-api-{}", crate::candle_wal::tx_id()));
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
            let rows = super::load_backtest_index_series(&state, spec, target, timeframe, &req).await.unwrap();
            assert_eq!(rows, timestamps.iter().map(|ts| crate::candle::Candle::new(*ts,10.,12.,9.,11.,2.)).collect::<Vec<_>>());
            let old = ts - 60*86400;
            std::fs::write(&path, format!("{old},10,12,9,11,2\n")).unwrap();
            let loaded = super::load_backtest_index_series(&state, spec, target, timeframe, &req).await;
            if target == "kospi" && timeframe == "1d" {
                // This range reader has no row inside its actual requested range.
                assert_eq!(loaded.unwrap_err(), format!("SERIES_INPUT_UNAVAILABLE: {target}@{timeframe}: candle-store miss index_kr:krx:001:D"));
            } else {
                assert_eq!(loaded.unwrap(), vec![crate::candle::Candle::new(old,10.,12.,9.,11.,2.)]);
            }
            std::fs::remove_file(&path).unwrap();
            assert!(super::load_backtest_index_series(&state, spec, target, timeframe, &req).await.unwrap_err()
                .starts_with("SERIES_INPUT_UNAVAILABLE:"));
            std::fs::write(&path, "broken,row\n").unwrap();
            assert!(super::load_backtest_index_series(&state, spec, target, timeframe, &req).await.unwrap_err()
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
            let root = std::env::temp_dir().join(format!("krus3-year-{}", crate::candle_wal::tx_id()));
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
                .await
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
                    .await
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
                    .await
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
            let missing_year = super::load_backtest_index_series(&state, spec, target, "1y", &gap_req)
                .await.unwrap();
            assert_eq!(missing_year.iter().map(|c| c.ts).collect::<Vec<_>>(), vec![day(2023, 1), day(2025, 1)]);
            std::fs::remove_file(&path).unwrap();
            assert!(
                super::load_backtest_index_series(&state, spec, target, "1y", &req)
                    .await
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
                    assert_eq!(indicator.data["params"]["nested"], json!([42, {"enabled": false}]));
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
                    let mut high = values.clone(); high.insert("p".into(), json!(241));
                    assert!(super::prepare_strategy(&doc, &high, "1d", "kr").unwrap_err().starts_with("DAILY_MA_PERIOD_EXCEEDED"));
                    for interval in ["15m", "1w", "1mo"] { assert!(super::prepare_strategy(&doc, &high, interval, "kr").is_ok()); }
                    high.insert("tf".into(), json!("1d"));
                    assert!(super::prepare_strategy(&doc, &high, "15m", "kr").unwrap_err().starts_with("DAILY_MA_PERIOD_EXCEEDED"));
                }
            }
        }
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
    let effective_doc = job.apply(doc)?;
    let policy = graph_runtime::risk_policy::EffectiveRiskPolicy::resolve(doc, job);
    let intraday = backtester::CandleInterval::parse(interval).map_err(|e| e.to_string())?.is_intraday();
    policy.validate(intraday)?;
    let (buy, sell, mut plan) = prepare_strategy(&effective_doc, overrides, interval, market)?;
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
        let root = std::env::temp_dir().join(format!("qa-b-fix-t-f1-{}", crate::candle_wal::tx_id()));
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
        let root = std::env::temp_dir().join(format!("qa-b-fix-t-f3-{}", crate::candle_wal::tx_id()));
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

}

#[cfg(test)]
#[path = "backtest_api/series_target_tests.rs"]
mod series_target_tests;
