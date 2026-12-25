//! `POST /api/strategy/signal-preview` — 차트 위 지표·진입/청산 신호 미리보기.
//!
//! 백테스트·워치봇과 같은 `graph_runtime` 계획 조립기·해석기·리플레이(`replay_with_trace`)를
//! 그대로 호출한다. 별도 약식 조건 평가기는 없다. 봉은 백테스트와 같은 증명 로더로 읽기 전용
//! 조회하며 외부 증권사 API 를 부르지 않는다. 오류는 삼키지 않고 400/422 로 사유를 돌려준다.
use std::{collections::BTreeMap, sync::Arc};

use axum::{extract::State, http::StatusCode, Json};
use chrono::{DateTime, NaiveDate};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::{
    backtester::{self, RunRequest},
    candle::Candle,
    graph_runtime::{
        self,
        model::{normalize_series_timeframe, RuntimeSeriesContext, RuntimeGraphPlan},
        replay::replay_with_trace_with_state,
    },
    state::EngineState,
    strategy::Action,
};

const DEFAULT_MAX_BARS: usize = 500;
const MAX_BARS_LIMIT: usize = 2000;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PreviewRequest {
    strategy_yaml: String,
    market: String,
    symbol: String,
    #[serde(default = "default_timeframe")]
    timeframe: String,
    start_date: String,
    end_date: String,
    #[serde(default)]
    max_bars: Option<usize>,
    #[serde(default)]
    session: Option<String>,
    #[serde(default)]
    venue: Option<String>,
}

fn default_timeframe() -> String {
    "1d".to_string()
}

#[derive(Debug)]
pub(crate) struct PreviewError {
    status: StatusCode,
    code: &'static str,
    message: String,
}

fn bad_request(code: &'static str, message: impl Into<String>) -> PreviewError {
    PreviewError { status: StatusCode::BAD_REQUEST, code, message: message.into() }
}

fn unprocessable(code: &'static str, message: impl Into<String>) -> PreviewError {
    PreviewError { status: StatusCode::UNPROCESSABLE_ENTITY, code, message: message.into() }
}

pub(crate) async fn handler(
    State(state): State<Arc<EngineState>>,
    Json(req): Json<PreviewRequest>,
) -> (StatusCode, Json<Value>) {
    let outcome = tokio::task::spawn_blocking(move || {
        build_preview(&state.data_root, &state.historical_candles, &req)
    })
    .await;
    match outcome {
        Ok(Ok(body)) => (StatusCode::OK, Json(body)),
        Ok(Err(error)) => (
            error.status,
            Json(json!({"status": "error", "code": error.code, "message": error.message})),
        ),
        Err(join) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({"status": "error", "code": "PREVIEW_PANIC", "message": join.to_string()})),
        ),
    }
}

fn validate_request(req: &PreviewRequest) -> Result<(String, usize), PreviewError> {
    let market = req.market.trim().to_ascii_lowercase();
    if market != "kr" && market != "us" {
        return Err(bad_request("MARKET_INVALID", "market 은 kr 또는 us 여야 합니다."));
    }
    if req.symbol.trim().is_empty() {
        return Err(bad_request("SYMBOL_REQUIRED", "symbol 이 비었습니다."));
    }
    for (name, value) in [("start_date", &req.start_date), ("end_date", &req.end_date)] {
        if NaiveDate::parse_from_str(value, "%Y-%m-%d").is_err() {
            return Err(bad_request("DATE_INVALID", format!("{name} 는 YYYY-MM-DD 형식이어야 합니다.")));
        }
    }
    if req.start_date > req.end_date {
        return Err(bad_request("DATE_RANGE_INVALID", "start_date 가 end_date 보다 늦습니다."));
    }
    let max_bars = req.max_bars.unwrap_or(DEFAULT_MAX_BARS);
    if max_bars == 0 || max_bars > MAX_BARS_LIMIT {
        return Err(bad_request(
            "MAX_BARS_INVALID",
            format!("max_bars 는 1 이상 {MAX_BARS_LIMIT} 이하여야 합니다."),
        ));
    }
    Ok((market, max_bars))
}

pub(crate) fn build_preview(
    data_root: &str,
    cache: &crate::historical_reader::HistoricalCandleCache,
    req: &PreviewRequest,
) -> Result<Value, PreviewError> {
    let (market, max_bars) = validate_request(req)?;
    let doc = crate::strategy_check::document(&req.strategy_yaml)
        .map_err(|message| unprocessable("STRATEGY_INVALID", message))?;
    let (_, _, plan) = crate::backtest_api::prepare_strategy_on(
        &doc,
        &BTreeMap::new(),
        &req.timeframe,
        &market,
        req.venue.as_deref(),
    )
    .map_err(|message| unprocessable("STRATEGY_UNSUPPORTED", message))?;
    let plan = plan.ok_or_else(|| {
        unprocessable("STRATEGY_NOT_GRAPH", "그래프 전략만 차트 신호를 미리볼 수 있습니다.")
    })?;
    if plan.requires_session_context() && req.session.is_none() {
        return Err(unprocessable(
            "SESSION_REQUIRED",
            crate::backtest_api::SESSION_CONTEXT_REQUIRED,
        ));
    }
    if crate::series_fetch::graph_plan_requires_external_market_series(&plan, &req.timeframe) {
        return Err(unprocessable(
            "EXTERNAL_SERIES_UNSUPPORTED",
            "지수·다른 종목·벤치마크를 참조하는 전략은 차트 미리보기를 지원하지 않습니다.",
        ));
    }

    let run = RunRequest {
        strategy_id: doc.strategy.id.clone(),
        strategy_name: doc.metadata.name.clone(),
        symbols: vec![req.symbol.trim().to_string()],
        start_date: req.start_date.clone(),
        end_date: req.end_date.clone(),
        interval: req.timeframe.clone(),
        market: market.clone(),
        session: req.session.clone(),
        venue: req.venue.clone(),
        ..RunRequest::default()
    };
    let requirements = crate::c1_preparation::preparation::strategy_requirements(
        &run.interval, [None, None], Some(&plan),
    )
    .map_err(|message| unprocessable("STRATEGY_UNSUPPORTED", message))?;
    let summary =
        backtester::load_candle_map_with_cache(data_root, &run, &requirements, cache)
            .map_err(|error| unprocessable("CANDLES_UNAVAILABLE", error.to_string()))?;
    let candles = summary
        .candles_by_symbol
        .get(run.symbols[0].as_str())
        .filter(|rows| !rows.is_empty())
        .ok_or_else(|| {
            unprocessable("CANDLES_UNAVAILABLE", format!("{} 의 요청 구간 봉이 없습니다.", run.symbols[0]))
        })?;
    let intraday = run
        .candle_interval()
        .map_err(|e| bad_request("TIMEFRAME_INVALID", e.to_string()))?
        .is_intraday();
    let start = window_bound(&market, intraday, &req.start_date, false)?;
    let end = window_bound(&market, intraday, &req.end_date, true)?;
    let mut warnings = summary.data_warnings.clone();
    let mut context = preview_series_context(&run);
    if graph_runtime::model::plan_uses_investor_flow(&plan) {
        let coverage = crate::investor_flow_store::validate_kis_flow_coverage(
            data_root,
            &run.venue_label(),
            &run.symbols[0],
            &req.start_date,
            &req.end_date,
        )
        .map_err(|message| unprocessable("INVESTOR_FLOW_UNAVAILABLE", message))?;
        if let Some(warning) = coverage.warning {
            warnings.push(warning);
        }
        context.investor_flow = Some(coverage.rows);
    }
    let state = preview_eval_state(&run, intraday)
        .map_err(|message| unprocessable("SESSION_INVALID", message))?;
    assemble_with_context(
        &plan,
        &run,
        candles,
        Some(&context),
        &state,
        start,
        end,
        max_bars,
        &mut warnings,
    )
    .map_err(|message| unprocessable("PREVIEW_EVALUATION_FAILED", message))
}

fn preview_series_context(run: &RunRequest) -> RuntimeSeriesContext {
    RuntimeSeriesContext {
        base_timeframe: normalize_series_timeframe(&run.interval, "1d"),
        market: Some(crate::indicator_context::EvalMarket::new(run.is_us())),
        ..Default::default()
    }
}

/// Session/evaluation keys shared by the backtest portfolio replay and preview.
fn preview_eval_state(
    run: &RunRequest,
    intraday: bool,
) -> Result<BTreeMap<String, Value>, String> {
    let (timezone, session) = match run.session.as_deref() {
        Some(session) => {
            let contracts = crate::session_evaluation::SessionContracts::load()
                .map_err(|error| error.to_string())?;
            let definition = contracts.session(session)?;
            (definition.timezone.name().to_string(), definition.code.clone())
        }
        None if run.is_us() => ("America/New_York".to_string(), "regular".to_string()),
        None => ("Asia/Seoul".to_string(), "J".to_string()),
    };
    Ok(BTreeMap::from([
        ("__n2_session_timezone".to_string(), Value::String(timezone)),
        ("__n2_market_session".to_string(), Value::String(session)),
        ("__historical_replay".to_string(), Value::Bool(true)),
        ("__historical_date_bars".to_string(), Value::Bool(!intraday)),
    ]))
}

/// 표시 구간 경계. 일봉 이상은 날짜 라벨(UTC 자정), 분봉은 시장 현지 벽시계(KST/ET)다.
fn window_bound(market: &str, intraday: bool, date: &str, end: bool) -> Result<i64, PreviewError> {
    let day = NaiveDate::parse_from_str(date, "%Y-%m-%d")
        .map_err(|_| bad_request("DATE_INVALID", "날짜는 YYYY-MM-DD 형식이어야 합니다."))?;
    let (h, m, s) = if end { (23, 59, 59) } else { (0, 0, 0) };
    let naive = day.and_hms_opt(h, m, s).expect("valid time");
    Ok(match (intraday, market) {
        (false, _) => naive.and_utc().timestamp(),
        (true, "us") => crate::us_session::local_naive_to_epoch(naive),
        (true, _) => crate::candle_time::kst_naive_to_epoch(naive),
    })
}

fn is_overlay_series(indicator_id: &str, output: &str) -> bool {
    let id = indicator_id.trim().to_ascii_lowercase();
    let raw_output = output.trim().to_ascii_lowercase();
    let out = if raw_output.is_empty() { "value" } else { raw_output.as_str() };
    if matches!(
        id.as_str(),
        "sma"
            | "ma"
            | "ema"
            | "wma"
            | "dema"
            | "tema"
            | "hma"
            | "kama"
            | "alma"
            | "lwma"
            | "trima"
            | "t3"
            | "zlema"
            | "frama"
            | "vidya"
            | "higher_tf_ema"
            | "vwap"
            | "session_vwap"
            | "vwma"
            | "ichimoku"
            | "sar"
            | "psar"
            | "keltner"
            | "donchian"
            | "accbands"
            | "envelope"
            | "atr_trailing_stop"
            | "maximum"
            | "max"
            | "highest"
            | "highest_high"
            | "minimum"
            | "min"
            | "lowest"
            | "lowest_low"
            | "high_pullback_level"
            | "low_rebound_level"
            | "high_breakout_level"
            | "recent_extrema_band"
            | "midpoint"
            | "midprice"
            | "pivot"
            | "bb_upper"
            | "bb_middle"
            | "bb_lower"
            | "opening_range_high"
            | "opening_range_low"
            | "opening_range_mid"
            | "adaptive_exit_trail_level"
            | "regression_intercept"
    ) {
        return true;
    }
    match id.as_str() {
        "bollinger" | "bb" => matches!(out, "upper" | "middle" | "lower" | "value"),
        "supertrend" => out == "value",
        "price_source" => matches!(out, "close" | "price" | "open" | "high" | "low" | "value"),
        "adaptive_exit" => matches!(out, "trail_level" | "value"),
        "opening_range" => matches!(out, "high" | "low" | "mid" | "value"),
        "regression" => matches!(out, "value" | "intercept"),
        _ => false,
    }
}

fn local_label(ts: i64, market: &str, intraday: bool) -> (String, String) {
    let Some(at) = DateTime::from_timestamp(ts, 0) else {
        return (String::new(), String::new());
    };
    if !intraday {
        // 일·주·월·연봉 라벨은 날짜 자체다(UTC 자정 라벨).
        let date = at.date_naive().to_string();
        return (date.clone(), date);
    }
    let zone = if market == "us" { chrono_tz::America::New_York } else { chrono_tz::Asia::Seoul };
    let local = at.with_timezone(&zone);
    (local.date_naive().to_string(), local.format("%Y-%m-%d %H:%M").to_string())
}

fn finite(value: f64) -> Value {
    if value.is_finite() { json!(value) } else { Value::Null }
}

/// 순수 조립부: 읽은 봉 → 응답. 무거래 봉을 만들지 않고 지표 결측은 `null` 로 둔다.
pub(crate) fn assemble(
    plan: &RuntimeGraphPlan,
    run: &RunRequest,
    candles: &[Candle],
    start: i64,
    end: i64,
    max_bars: usize,
    warnings: &mut Vec<String>,
) -> Result<Value, String> {
    let intraday = run.candle_interval().map_err(|e| e.to_string())?.is_intraday();
    let context = preview_series_context(run);
    let state = preview_eval_state(run, intraday)?;
    assemble_with_context(
        plan,
        run,
        candles,
        Some(&context),
        &state,
        start,
        end,
        max_bars,
        warnings,
    )
}

/// Same assembly with an explicit series context (including investor flow) and
/// session evaluation state, so preview shares backtest indicator semantics.
#[allow(clippy::too_many_arguments)]
pub(crate) fn assemble_with_context(
    plan: &RuntimeGraphPlan,
    run: &RunRequest,
    candles: &[Candle],
    series_context: Option<&RuntimeSeriesContext>,
    state: &BTreeMap<String, Value>,
    start: i64,
    end: i64,
    max_bars: usize,
    warnings: &mut Vec<String>,
) -> Result<Value, String> {
    let intraday = run.candle_interval().map_err(|e| e.to_string())?.is_intraday();
    let market = run.market_label();
    let (_, trace) = replay_with_trace_with_state(
        plan,
        &run.symbols[0],
        candles,
        series_context,
        Some(state),
    )?;
    let mut cache = graph_runtime::interpreter::build_replay_indicator_cache_with_state(
        plan,
        candles,
        series_context,
        Some(state),
    );
    let series_by_alias = cache
        .for_prefix_with_state(plan, candles, series_context, Some(state))
        .clone();

    let visible: Vec<usize> = (0..candles.len())
        .filter(|&i| candles[i].ts >= start && candles[i].ts <= end)
        .collect();
    if visible.is_empty() {
        return Err("요청 구간에 표시할 봉이 없습니다.".to_string());
    }
    let total = visible.len();
    let truncated = total > max_bars;
    let visible = if truncated { visible[total - max_bars..].to_vec() } else { visible };
    if truncated {
        warnings.push(format!(
            "봉이 {total}개라 최신 {max_bars}개만 표시합니다(max_bars={max_bars})."
        ));
    }
    let first_shown = visible[0];

    let candle_rows: Vec<Value> = visible
        .iter()
        .map(|&i| {
            let c = candles[i];
            let (date, label) = local_label(c.ts, market, intraday);
            json!({"ts": c.ts, "date": date, "label": label, "open": c.open,
                   "high": c.high, "low": c.low, "close": c.close, "volume": c.volume})
        })
        .collect();

    let mut indicators = Vec::new();
    let mut nodes: Vec<_> = plan.nodes.values().filter(|n| n.kind == "indicator").collect();
    nodes.sort_by(|a, b| a.id.cmp(&b.id));
    for node in nodes {
        let Some(alias) = node.data.get("alias").and_then(Value::as_str) else { continue };
        let Some(series) = series_by_alias.get(alias) else {
            warnings.push(format!("지표 {alias} 의 시계열을 계산하지 못해 표시하지 않습니다."));
            continue;
        };
        if series.len() != candles.len() {
            warnings.push(format!("지표 {alias} 의 길이가 봉 수와 달라 표시하지 않습니다."));
            continue;
        }
        let indicator_id = node.data.get("indicator_id").and_then(Value::as_str).unwrap_or("");
        let output = node.data.get("output").and_then(Value::as_str).unwrap_or("value");
        let pane = if is_overlay_series(indicator_id, output) { "price" } else { "separate" };
        let points: Vec<Value> = visible
            .iter()
            .map(|&i| json!({"ts": candles[i].ts, "value": finite(series[i])}))
            .collect();
        indicators.push(json!({"alias": alias, "indicator_id": indicator_id, "pane": pane, "series": points}));
    }

    let signals: Vec<Value> = trace
        .iter()
        .filter(|t| t.index >= first_shown && candles[t.index].ts <= end)
        .map(|t| {
            let adjust = t.signal.position_adjustment;
            let action = match (&t.signal.action, adjust) {
                (Action::Buy, false) => "BUY",
                (Action::Buy, true) => "SCALE_IN",
                (Action::Sell, false) => "SELL",
                (Action::Sell, true) => "SCALE_OUT",
                (Action::Hold, _) => "HOLD",
            };
            json!({"ts": candles[t.index].ts, "action": action, "reason": t.signal.reason,
                   "price": candles[t.index].close, "filled": t.filled})
        })
        .collect();

    let timezone = if market == "us" { "America/New_York" } else { "Asia/Seoul" };
    Ok(json!({
        "status": "success",
        "candles": candle_rows,
        "indicators": indicators,
        "signals": signals,
        "meta": {
            "market": market, "symbol": run.symbols[0], "timeframe": run.interval,
            "timezone": timezone, "bar_count": candle_rows_len(&visible),
            "truncated": truncated, "warnings": warnings,
        },
    }))
}

fn candle_rows_len(visible: &[usize]) -> usize {
    visible.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: i64 = 86_400;
    const YAML: &str = r#"
metadata:
  name: "preview test"
strategy:
  id: preview_test
  indicators:
    - id: sma
      alias: fast
      params:
        period: 2
  entry:
    logic: AND
    conditions:
      - indicator: close
        operator: greater_than
        compare_to: fast
  exit:
    logic: AND
    conditions:
      - indicator: close
        operator: less_than
        compare_to: fast
"#;

    fn run_request(timeframe: &str) -> RunRequest {
        RunRequest {
            symbols: vec!["005930".into()],
            start_date: "2026-01-01".into(),
            end_date: "2026-12-31".into(),
            interval: timeframe.into(),
            market: "kr".into(),
            ..RunRequest::default()
        }
    }

    fn plan_for(yaml: &str) -> graph_runtime::model::RuntimeGraphPlan {
        let doc = crate::strategy_check::document(yaml).expect("document");
        let (_, _, plan) = crate::backtest_api::prepare_strategy_on(&doc, &BTreeMap::new(), "1d", "kr", None)
            .expect("prepare");
        plan.expect("graph plan")
    }

    // 2026-01-01 UTC 자정부터 하루 단위, 주말 자리(+2,+3)는 일부러 비워 무거래 봉을 만들지 않는지 본다.
    fn sample_candles() -> Vec<Candle> {
        let base = 1_767_225_600_i64;
        let closes = [10.0, 11.0, 12.0, 9.0, 8.0, 13.0, 14.0, 7.0];
        let offsets = [0, 1, 4, 5, 6, 7, 8, 11];
        closes
            .iter()
            .zip(offsets)
            .map(|(close, off)| Candle::new(base + off * DAY, *close, *close + 1.0, *close - 1.0, *close, 100.0))
            .collect()
    }

    #[test]
    fn signals_come_from_the_graph_runtime_and_gaps_are_not_filled() {
        let plan = plan_for(YAML);
        let candles = sample_candles();
        let run = run_request("1d");
        let mut warnings = Vec::new();
        let body = assemble(&plan, &run, &candles, 0, i64::MAX, 100, &mut warnings).unwrap();
        assert_eq!(body["candles"].as_array().unwrap().len(), candles.len());
        assert_eq!(body["meta"]["bar_count"], candles.len());
        let actions: Vec<&str> =
            body["signals"].as_array().unwrap().iter().map(|s| s["action"].as_str().unwrap()).collect();
        assert!(actions.contains(&"BUY"), "{actions:?}");
        assert!(actions.contains(&"SELL"), "{actions:?}");
        let ind = &body["indicators"][0];
        assert_eq!(ind["alias"], "fast");
        assert_eq!(ind["pane"], "price");
        assert_eq!(ind["series"].as_array().unwrap().len(), candles.len());
        assert!(ind["series"][0]["value"].is_null(), "워밍업 결측은 null 이어야 한다");
    }

    #[test]
    fn max_bars_truncates_to_latest_with_explicit_warning() {
        let plan = plan_for(YAML);
        let candles = sample_candles();
        let mut warnings = Vec::new();
        let body = assemble(&plan, &run_request("1d"), &candles, 0, i64::MAX, 3, &mut warnings).unwrap();
        assert_eq!(body["candles"].as_array().unwrap().len(), 3);
        assert_eq!(body["meta"]["truncated"], true);
        assert!(!body["meta"]["warnings"].as_array().unwrap().is_empty());
        assert_eq!(body["candles"][2]["ts"], candles[7].ts);
    }

    #[test]
    fn invalid_requests_fail_closed() {
        let mut req = PreviewRequest {
            strategy_yaml: "not: [valid".into(),
            market: "kr".into(),
            symbol: "005930".into(),
            timeframe: "1d".into(),
            start_date: "2026-01-01".into(),
            end_date: "2026-02-01".into(),
            max_bars: None,
            session: None,
            venue: None,
        };
        let cache = crate::historical_reader::HistoricalCandleCache::new();
        let err = build_preview("/nonexistent-root", &cache, &req).unwrap_err();
        assert_eq!(err.status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(err.code, "STRATEGY_INVALID");
        req.max_bars = Some(MAX_BARS_LIMIT + 1);
        assert_eq!(build_preview("/nonexistent-root", &cache, &req).unwrap_err().code, "MAX_BARS_INVALID");
        req.max_bars = None;
        req.market = "jp".into();
        assert_eq!(build_preview("/nonexistent-root", &cache, &req).unwrap_err().status, StatusCode::BAD_REQUEST);
    }

    #[test]
    fn missing_symbol_data_is_an_explicit_error() {
        let dir = std::env::temp_dir().join(format!("mtd-preview-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let req = PreviewRequest {
            strategy_yaml: YAML.into(),
            market: "kr".into(),
            symbol: "000000".into(),
            timeframe: "1d".into(),
            start_date: "2026-01-01".into(),
            end_date: "2026-02-01".into(),
            max_bars: None,
            session: None,
            venue: None,
        };
        let cache = crate::historical_reader::HistoricalCandleCache::new();
        let result = build_preview(dir.to_str().unwrap(), &cache, &req);
        std::fs::remove_dir_all(&dir).ok();
        let err = result.unwrap_err();
        assert_eq!(err.status, StatusCode::UNPROCESSABLE_ENTITY);
    }

    fn plan_for_market(yaml: &str, interval: &str, market: &str) -> graph_runtime::model::RuntimeGraphPlan {
        let doc = crate::strategy_check::document(yaml).expect("document");
        let (_, _, plan) =
            crate::backtest_api::prepare_strategy_on(&doc, &BTreeMap::new(), interval, market, None)
                .expect("prepare");
        plan.expect("graph plan")
    }

    #[test]
    fn preview_injects_investor_flow_series_and_signals() {
        let yaml = r#"
metadata:
  name: "flow preview"
strategy:
  id: flow_preview
  indicators:
    - id: foreign_net_buy
      alias: flow
      params:
        period: 1
  entry:
    logic: AND
    conditions:
      - indicator: flow
        operator: greater_than
        value: 0
  exit:
    logic: AND
    conditions:
      - indicator: flow
        operator: less_than
        value: 0
"#;
        let plan = plan_for(yaml);
        let day = |d: u32| {
            chrono::NaiveDate::from_ymd_opt(2026, 1, d)
                .unwrap()
                .and_hms_opt(0, 0, 0)
                .unwrap()
                .and_utc()
                .timestamp()
        };
        let candles = vec![
            Candle::new(day(2), 100.0, 101.0, 99.0, 100.0, 1000.0),
            Candle::new(day(5), 100.0, 101.0, 99.0, 100.0, 1000.0),
            Candle::new(day(6), 100.0, 101.0, 99.0, 100.0, 1000.0),
        ];
        let run = RunRequest {
            symbols: vec!["005930".into()],
            start_date: "2026-01-01".into(),
            end_date: "2026-01-31".into(),
            interval: "1d".into(),
            market: "kr".into(),
            ..RunRequest::default()
        };
        let flow_row = |date: &str, amount: f64| {
            crate::graph_runtime::model::RuntimeInvestorFlowRow {
                date: date.to_string(),
                foreign_amount: amount,
                foreign_qty: amount,
                inst_amount: 0.0,
                inst_qty: 0.0,
                retail_amount: 0.0,
                retail_qty: 0.0,
            }
        };
        let mut context = preview_series_context(&run);
        context.investor_flow = Some(vec![
            flow_row("20260102", 10.0),
            flow_row("20260105", -5.0),
            flow_row("20260106", 20.0),
        ]);
        let state = preview_eval_state(&run, false).unwrap();
        let mut warnings = Vec::new();
        let body = assemble_with_context(
            &plan,
            &run,
            &candles,
            Some(&context),
            &state,
            0,
            i64::MAX,
            100,
            &mut warnings,
        )
        .unwrap();
        let indicator = &body["indicators"][0];
        assert_eq!(indicator["alias"], "flow");
        let values: Vec<_> = indicator["series"]
            .as_array()
            .unwrap()
            .iter()
            .map(|point| point["value"].as_f64())
            .collect();
        assert_eq!(values, vec![Some(10.0), Some(-5.0), Some(20.0)]);
        let actions: Vec<&str> = body["signals"]
            .as_array()
            .unwrap()
            .iter()
            .map(|signal| signal["action"].as_str().unwrap())
            .collect();
        assert!(actions.contains(&"BUY"), "{actions:?}");
        assert!(actions.contains(&"SELL"), "{actions:?}");
    }

    #[test]
    fn preview_intraday_obv_uses_session_reset_definition() {
        let yaml = r#"
metadata:
  name: "obv preview"
strategy:
  id: obv_preview
  indicators:
    - id: obv
      alias: obv5
  entry:
    logic: AND
    conditions:
      - indicator: obv5
        operator: greater_than
        value: 0
"#;
        let plan = plan_for_market(yaml, "5m", "kr");
        let kst = |day: u32, hour: u32, minute: u32| {
            chrono::NaiveDate::from_ymd_opt(2026, 1, day)
                .unwrap()
                .and_hms_opt(hour, minute, 0)
                .unwrap()
                .and_utc()
                .timestamp()
                - crate::util::KST_OFFSET_SECS
        };
        let candles = vec![
            Candle::new(kst(2, 9, 0), 10.0, 10.0, 10.0, 10.0, 100.0),
            Candle::new(kst(2, 9, 5), 10.0, 11.0, 10.0, 11.0, 50.0),
            Candle::new(kst(5, 9, 0), 12.0, 12.0, 12.0, 12.0, 70.0),
        ];
        let run = RunRequest {
            symbols: vec!["005930".into()],
            start_date: "2026-01-01".into(),
            end_date: "2026-01-31".into(),
            interval: "5m".into(),
            market: "kr".into(),
            ..RunRequest::default()
        };
        let context = preview_series_context(&run);
        let state = preview_eval_state(&run, true).unwrap();
        let mut warnings = Vec::new();
        let body = assemble_with_context(
            &plan,
            &run,
            &candles,
            Some(&context),
            &state,
            0,
            i64::MAX,
            100,
            &mut warnings,
        )
        .unwrap();
        let values: Vec<_> = body["indicators"][0]["series"]
            .as_array()
            .unwrap()
            .iter()
            .map(|point| point["value"].as_f64())
            .collect();
        assert_eq!(
            values,
            vec![Some(0.0), Some(50.0), Some(0.0)],
            "minute obv must reset at the market-local trading-day boundary"
        );
    }

    #[test]
    fn preview_us_intraday_uses_market_timezone_and_selected_session() {
        use chrono::TimeZone;
        let yaml = r#"
metadata:
  name: "us session preview"
strategy:
  id: us_session_preview
  indicators:
    - id: session_vwap
      alias: sv
    - id: opening_range
      alias: orb
      output: high
      params:
        opening_bars: 3
    - id: time_window_guard
      alias: guard
      output: allow_entry
      params:
        allow_entry_after_hhmm: 930
        allow_entry_before_hhmm: 1530
  entry:
    logic: AND
    conditions:
      - indicator: close
        operator: greater_than
        value: 0
"#;
        let plan = plan_for_market(yaml, "5m", "us");
        let et = |hour: u32, minute: u32| {
            chrono_tz::America::New_York
                .with_ymd_and_hms(2026, 1, 5, hour, minute, 0)
                .unwrap()
                .timestamp()
        };
        let mut candles: Vec<Candle> = (0..66)
            .map(|i| {
                let high = 500.0 + i as f64;
                Candle::new(
                    et(4, 0) + 300 * i,
                    high - 1.0,
                    high,
                    high - 2.0,
                    high - 0.5,
                    1.0,
                )
            })
            .collect();
        // Regular session 09:30..10:00 ET: 10:00 ET is already Tuesday 00:00 KST.
        candles.extend((0..7).map(|i| {
            let high = 100.0 + i as f64;
            Candle::new(
                et(9, 30) + 300 * i,
                high - 0.5,
                high,
                high - 1.0,
                high - 0.25,
                2.0,
            )
        }));
        let run = RunRequest {
            symbols: vec!["AAPL".into()],
            start_date: "2026-01-01".into(),
            end_date: "2026-01-31".into(),
            interval: "5m".into(),
            market: "us".into(),
            session: Some("regular".into()),
            ..RunRequest::default()
        };
        let context = preview_series_context(&run);
        let state = preview_eval_state(&run, true).unwrap();
        assert_eq!(state["__n2_session_timezone"], "America/New_York");
        assert_eq!(state["__n2_market_session"], "regular");
        assert_eq!(state["__historical_replay"], true);
        assert_eq!(state["__historical_date_bars"], false);
        let mut warnings = Vec::new();
        let body = assemble_with_context(
            &plan,
            &run,
            &candles,
            Some(&context),
            &state,
            0,
            i64::MAX,
            200,
            &mut warnings,
        )
        .unwrap();
        let series = |alias: &str| -> Vec<Option<f64>> {
            body["indicators"]
                .as_array()
                .unwrap()
                .iter()
                .find(|indicator| indicator["alias"] == alias)
                .unwrap_or_else(|| panic!("missing indicator {alias}"))["series"]
                .as_array()
                .unwrap()
                .iter()
                .map(|point| point["value"].as_f64())
                .collect()
        };
        let orb = series("orb");
        assert!(orb[..68].iter().all(Option::is_none), "{:?}", &orb[..68]);
        assert_eq!(orb[68], Some(102.0), "regular opening range ignores premarket");
        let guard = series("guard");
        assert_eq!(guard[0], Some(0.0), "04:00 ET is before 09:30");
        assert_eq!(guard[66], Some(1.0), "09:30 ET enters the allow-entry window");
        let sv = series("sv");
        let total_pv: f64 = candles
            .iter()
            .map(|c| ((c.high + c.low + c.close) / 3.0) * c.volume)
            .sum();
        let total_vol: f64 = candles.iter().map(|c| c.volume).sum();
        let expected_sv = total_pv / total_vol;
        assert!(
            (sv[72].unwrap() - expected_sv).abs() < 1e-9,
            "session_vwap must stay on the ET trading date across KST midnight: {:?} vs {expected_sv}",
            sv[72]
        );
    }

    #[test]
    fn preview_us_intraday_weekday_uses_market_timezone() {
        use chrono::TimeZone;
        let yaml = r#"
metadata:
  name: "us weekday preview"
strategy:
  id: us_weekday_preview
  entry:
    logic: AND
    conditions:
      - indicator: weekday
        operator: equal
        value: 1
"#;
        let plan = plan_for_market(yaml, "5m", "us");
        // Monday 10:00 ET is Tuesday 00:00 KST.
        let ts = chrono_tz::America::New_York
            .with_ymd_and_hms(2026, 1, 5, 10, 0, 0)
            .unwrap()
            .timestamp();
        let candles = vec![Candle::new(ts, 100.0, 101.0, 99.0, 100.0, 100.0)];
        let run = RunRequest {
            symbols: vec!["AAPL".into()],
            start_date: "2026-01-01".into(),
            end_date: "2026-01-31".into(),
            interval: "5m".into(),
            market: "us".into(),
            session: Some("regular".into()),
            ..RunRequest::default()
        };
        let context = preview_series_context(&run);
        let state = preview_eval_state(&run, true).unwrap();
        let mut warnings = Vec::new();
        let body = assemble_with_context(
            &plan,
            &run,
            &candles,
            Some(&context),
            &state,
            0,
            i64::MAX,
            100,
            &mut warnings,
        )
        .unwrap();
        let signals = body["signals"].as_array().unwrap();
        assert!(
            signals
                .iter()
                .any(|signal| signal["ts"].as_i64() == Some(ts) && signal["action"] == "BUY"),
            "Monday 10:00 ET must be weekday 1, not KST Tuesday: {signals:?}"
        );
    }

    #[test]
    fn preview_state_rejects_unknown_session() {
        let mut run = run_request("1d");
        run.session = Some("no_such_session".into());
        assert!(preview_eval_state(&run, false).is_err());
    }

    #[test]
    fn overlay_series_classification_matrix_is_output_aware() {
        let always_overlay = [
            "sma", "ma", "ema", "wma", "dema", "tema", "hma", "kama", "alma", "lwma",
            "trima", "t3", "zlema", "frama", "vidya", "higher_tf_ema", "vwap",
            "session_vwap", "vwma", "ichimoku", "sar", "keltner", "donchian",
            "accbands", "envelope", "atr_trailing_stop", "maximum", "max", "highest",
            "highest_high", "minimum", "min", "lowest", "lowest_low",
            "high_pullback_level", "low_rebound_level", "high_breakout_level",
            "recent_extrema_band", "midpoint", "midprice", "pivot", "bb_upper",
            "bb_middle", "bb_lower", "opening_range_high", "opening_range_low",
            "opening_range_mid", "adaptive_exit_trail_level", "regression_intercept",
        ];
        for id in always_overlay {
            assert!(is_overlay_series(id, "value"), "{id}.value must overlay price");
            assert!(is_overlay_series(id, "any_output"), "{id} always overlays price");
        }

        let fixed_overlay_outputs = [
            ("kama", "value"),
            ("alma", "value"),
            ("lwma", "value"),
            ("trima", "value"),
            ("t3", "value"),
            ("zlema", "value"),
            ("frama", "value"),
            ("vidya", "value"),
            ("ichimoku", "tenkan"),
            ("ichimoku", "kijun"),
            ("ichimoku", "senkou_a"),
            ("ichimoku", "senkou_b"),
            ("ichimoku", "chikou"),
            ("session_vwap", "value"),
            ("vwma", "value"),
            ("atr_trailing_stop", "value"),
            ("adaptive_exit", "trail_level"),
            ("accbands", "upper"),
            ("accbands", "middle"),
            ("accbands", "lower"),
            ("maximum", "value"),
            ("minimum", "value"),
            ("high_pullback_level", "value"),
            ("low_rebound_level", "value"),
            ("high_breakout_level", "value"),
            ("recent_extrema_band", "high_ref"),
            ("recent_extrema_band", "low_ref"),
            ("recent_extrema_band", "high_trigger"),
            ("recent_extrema_band", "low_trigger"),
            ("opening_range", "high"),
            ("opening_range", "low"),
            ("opening_range", "mid"),
            ("midpoint", "value"),
            ("midprice", "value"),
            ("regression", "value"),
            ("regression", "intercept"),
            ("pivot", "high"),
            ("pivot", "low"),
            ("higher_tf_ema", "value"),
        ];
        for (id, output) in fixed_overlay_outputs {
            assert!(is_overlay_series(id, output), "{id}.{output} must overlay price");
        }

        let price_overlay_cases = [
            ("bollinger", "upper"),
            ("bollinger", "middle"),
            ("bollinger", "lower"),
            ("bollinger", "value"),
            ("bollinger", ""),
            ("supertrend", "value"),
            ("price_source", "close"),
            ("price_source", "price"),
            ("price_source", "open"),
            ("price_source", "high"),
            ("price_source", "low"),
            ("price_source", "value"),
            ("adaptive_exit", "trail_level"),
            ("adaptive_exit", "value"),
            ("opening_range", "high"),
            ("opening_range", "low"),
            ("opening_range", "mid"),
            ("opening_range", "value"),
            ("regression", "value"),
            ("regression", "intercept"),
        ];
        for (id, output) in price_overlay_cases {
            assert!(is_overlay_series(id, output), "{id}.{output} must overlay price");
        }

        let separate_cases = [
            ("supertrend", "direction"),
            ("ema_distance_pct", "value"),
            ("ma_gap_pct", "gap_pct"),
            ("ma_gap_pct", "change_pct"),
            ("ma_gap_change_pct", "value"),
            ("supertrend_direction", "value"),
            ("bollinger", "percent_b"),
            ("bollinger", "bandwidth"),
            ("bb_percent_b", "value"),
            ("bb_bandwidth", "value"),
            ("opening_range", "range_pct"),
            ("opening_range_range_pct", "value"),
            ("regression", "slope"),
            ("regression_slope", "value"),
            ("price_source", "volume"),
            ("price_source", "change"),
            ("adaptive_exit", "inhibit_exit"),
            ("adaptive_exit", "allow_exit"),
            ("adaptive_exit", "overheat_exit"),
            ("adaptive_exit", "bull_mode"),
            ("adaptive_exit", "trail_pct"),
            ("higher_tf_rsi_regime", "bull"),
            ("higher_tf_rsi_regime", "bear"),
            ("higher_tf_rsi_regime", "value"),
            ("time_window_guard", "allow_entry"),
            ("time_window_guard", "value"),
            ("atr", "value"),
            ("natr", "value"),
            ("std", "value"),
            ("variance", "value"),
            ("rsi", "value"),
            ("macd", "value"),
            ("foreign_net_buy", "value"),
            ("foreign_net_buy", "qty"),
            ("foreign_net_buy", "consecutive_days"),
            ("inst_net_buy", "value"),
            ("inst_net_buy", "qty"),
            ("inst_net_buy", "consecutive_days"),
            ("retail_net_buy", "value"),
            ("retail_net_buy", "qty"),
            ("retail_net_buy", "consecutive_days"),
        ];
        for (id, output) in separate_cases {
            assert!(!is_overlay_series(id, output), "{id}.{output} must use separate pane");
        }
    }

    #[test]
    fn assemble_reports_pane_by_indicator_and_output() {
        let yaml = r#"
metadata:
  name: "pane classification"
strategy:
  id: pane_classification
  indicators:
    - id: bollinger
      alias: band_upper
      output: upper
      params:
        period: 2
        std: 2.0
    - id: bollinger
      alias: band_percent_b
      output: percent_b
      params:
        period: 2
        std: 2.0
    - id: ichimoku
      alias: cloud_tenkan
      output: tenkan
    - id: ema_distance_pct
      alias: ed_pct
      params:
        period: 2
  entry:
    logic: AND
    conditions:
      - indicator: close
        operator: greater_than
        value: 0
"#;
        let plan = plan_for(yaml);
        let candles = sample_candles();
        let run = run_request("1d");
        let mut warnings = Vec::new();
        let body = assemble(&plan, &run, &candles, 0, i64::MAX, 100, &mut warnings).unwrap();
        let indicators = body["indicators"].as_array().unwrap();
        let pane_of = |alias: &str| -> String {
            indicators
                .iter()
                .find(|ind| ind["alias"] == alias)
                .and_then(|ind| ind["pane"].as_str())
                .unwrap_or("")
                .to_string()
        };
        assert_eq!(pane_of("band_upper"), "price");
        assert_eq!(pane_of("band_percent_b"), "separate");
        assert_eq!(pane_of("cloud_tenkan"), "price");
        assert_eq!(pane_of("ed_pct"), "separate");
    }

    fn preview_request_for(yaml: &str) -> PreviewRequest {
        PreviewRequest {
            strategy_yaml: yaml.to_string(),
            market: "kr".into(),
            symbol: "005930".into(),
            timeframe: "1d".into(),
            start_date: "2026-01-01".into(),
            end_date: "2026-02-01".into(),
            max_bars: None,
            session: None,
            venue: None,
        }
    }

    fn investor_flow_yaml(indicator_id: &str, output: &str) -> String {
        format!(
            r#"metadata:
  name: "flow preview gate"
strategy:
  id: flow_preview_gate
  indicators:
    - id: {indicator_id}
      alias: flow
      output: {output}
      params:
        period: 1
  entry:
    logic: AND
    conditions:
      - indicator: flow
        operator: greater_than
        value: 0
  exit:
    logic: AND
    conditions:
      - indicator: flow
        operator: less_than
        value: 0
"#
        )
    }

    #[test]
    fn investor_flow_outputs_reach_candle_loader_in_preview() {
        let cache = crate::historical_reader::HistoricalCandleCache::new();
        for indicator_id in ["foreign_net_buy", "inst_net_buy", "retail_net_buy"] {
            for output in ["value", "qty", "consecutive_days"] {
                let yaml = investor_flow_yaml(indicator_id, output);
                let plan = plan_for(&yaml);
                assert!(graph_runtime::model::plan_uses_investor_flow(&plan));
                assert!(
                    !crate::series_fetch::graph_plan_requires_external_market_series(&plan, "1d"),
                    "{indicator_id}.{output} uses no external market series"
                );
                assert!(
                    crate::series_fetch::graph_plan_requires_external_series(&plan, "1d"),
                    "{indicator_id}.{output} still keeps historical external-series routing"
                );
                let err = build_preview(
                    "/nonexistent-root",
                    &cache,
                    &preview_request_for(&yaml),
                )
                .unwrap_err();
                assert_ne!(
                    err.code, "EXTERNAL_SERIES_UNSUPPORTED",
                    "{indicator_id}.{output} must not be blocked as external series"
                );
                assert_eq!(err.status, StatusCode::UNPROCESSABLE_ENTITY);
                assert_eq!(
                    err.code, "CANDLES_UNAVAILABLE",
                    "{indicator_id}.{output}: {}",
                    err.message
                );
            }
        }
    }

    #[test]
    fn external_series_and_benchmarks_remain_rejected_in_preview() {
        let cache = crate::historical_reader::HistoricalCandleCache::new();
        let kospi_yaml = r#"
metadata:
  name: "kospi reference preview"
strategy:
  id: kospi_reference_preview
  indicators:
    - id: sma
      alias: kospi_ma
      params:
        period: 2
  entry:
    logic: AND
    conditions:
      - indicator: close
        operator: greater_than
        compare_to: kospi_ma
        series_target: kospi
        series_timeframe: 1d
"#;
        let kospi_plan = plan_for_market(kospi_yaml, "1d", "kr");
        assert!(crate::series_fetch::graph_plan_requires_external_market_series(&kospi_plan, "1d"));
        assert!(crate::series_fetch::graph_plan_requires_external_series(&kospi_plan, "1d"));
        let err = build_preview("/nonexistent-root", &cache, &preview_request_for(kospi_yaml))
            .unwrap_err();
        assert_eq!(err.status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(err.code, "EXTERNAL_SERIES_UNSUPPORTED");

        for indicator_id in ["beta", "alpha"] {
            let yaml = format!(
                r#"metadata:
  name: "benchmark preview"
strategy:
  id: benchmark_preview
  indicators:
    - id: {indicator_id}
      alias: probe
      params:
        period: 252
  entry:
    logic: AND
    conditions:
      - indicator: probe
        operator: less_than
        value: 30
"#
            );
            let plan = plan_for_market(&yaml, "1d", "kr");
            assert!(
                crate::series_fetch::graph_plan_requires_external_market_series(&plan, "1d"),
                "{indicator_id} requires benchmark series"
            );
            assert!(
                crate::series_fetch::graph_plan_requires_external_series(&plan, "1d"),
                "{indicator_id} keeps external-series routing"
            );
            let err = build_preview("/nonexistent-root", &cache, &preview_request_for(&yaml))
                .unwrap_err();
            assert_eq!(err.status, StatusCode::UNPROCESSABLE_ENTITY, "{indicator_id}");
            assert_eq!(err.code, "EXTERNAL_SERIES_UNSUPPORTED", "{indicator_id}");
        }
    }
}
