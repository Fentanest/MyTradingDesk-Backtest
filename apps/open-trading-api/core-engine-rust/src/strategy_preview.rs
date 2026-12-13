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
    graph_runtime::{self, replay::replay_with_trace},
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
    if crate::series_fetch::graph_plan_requires_external_series(&plan, &req.timeframe) {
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
    assemble(&plan, &run, candles, start, end, max_bars, &mut warnings)
        .map_err(|message| unprocessable("PREVIEW_EVALUATION_FAILED", message))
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
        (true, _) => crate::candle::kst_naive_to_epoch(naive),
    })
}

fn is_overlay_indicator(indicator_id: &str) -> bool {
    let id = indicator_id.to_ascii_lowercase();
    ["sma", "ema", "wma", "dema", "tema", "hma", "ma", "vwap", "bollinger", "keltner",
     "donchian", "supertrend", "sar", "price_source", "highest", "lowest", "envelope"]
        .iter()
        .any(|prefix| id == *prefix || id.starts_with(&format!("{prefix}_")) || id.starts_with(prefix) && prefix.len() > 3)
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
    plan: &graph_runtime::model::RuntimeGraphPlan,
    run: &RunRequest,
    candles: &[Candle],
    start: i64,
    end: i64,
    max_bars: usize,
    warnings: &mut Vec<String>,
) -> Result<Value, String> {
    let intraday = run.candle_interval().map_err(|e| e.to_string())?.is_intraday();
    let market = run.market_label();
    let (_, trace) = replay_with_trace(plan, &run.symbols[0], candles, None)?;
    let mut cache = graph_runtime::interpreter::build_replay_indicator_cache(plan, candles, None);
    let series_by_alias = cache.for_prefix(plan, candles, None).clone();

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
        let pane = if is_overlay_indicator(indicator_id) { "price" } else { "separate" };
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
}
