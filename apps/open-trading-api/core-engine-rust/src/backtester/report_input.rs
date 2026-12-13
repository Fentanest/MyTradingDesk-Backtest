//! Read-only artifact adapter. No strategy execution or changes to saved results.
use serde::Deserialize;
use serde_json::{json, Value};

use super::BacktestResult;

#[derive(Debug, Deserialize)]
pub(crate) struct ReportInput {
    pub run_id: String,
    pub strategy_name: String,
    pub start_date: String,
    pub end_date: String,
    pub interval: String,
    #[serde(default)]
    pub assumptions: Value,
    pub net_profit_percent: f64,
    pub metrics: ReportMetrics,
    pub trades_count: usize,
    #[serde(default)]
    membership_mode: String,
    #[serde(default)]
    pub data_warnings: Vec<String>,
    #[serde(default)]
    pub preroll_diagnostics: Vec<crate::c1_preparation::preparation::PrerollDiagnostic>,
    pub provider_gaps: Option<super::super::provider_gaps::ProviderGaps>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct ReportMetrics {
    pub basic: ReportBasic,
    pub risk: ReportRisk,
    #[serde(default)]
    pub other: ReportOther,
}
#[derive(Debug, Default, Deserialize)]
pub(crate) struct ReportOther {
    /// 시장 통화(국장 원·미장 달러) 기준 추정 수용 용량. 저장 결과에 없으면 `None`.
    pub estimated_capacity: Option<f64>,
}
#[derive(Debug, Deserialize)]
pub(crate) struct ReportBasic {
    pub max_drawdown: f64,
}
#[derive(Debug, Deserialize)]
pub(crate) struct ReportRisk {
    pub sharpe_ratio: f64,
}

impl ReportInput {
    pub fn from_rust(result: &BacktestResult) -> Self {
        Self {
            run_id: result.run_id.clone(), strategy_name: result.strategy_name.clone(),
            start_date: result.start_date.clone(), end_date: result.end_date.clone(),
            interval: result.interval.clone(),
            assumptions: serde_json::to_value(&result.assumptions).expect("serialize assumptions"),
            net_profit_percent: result.net_profit_percent,
            metrics: ReportMetrics {
                basic: ReportBasic { max_drawdown: result.metrics.basic.max_drawdown },
                risk: ReportRisk { sharpe_ratio: result.metrics.risk.sharpe_ratio },
                other: ReportOther { estimated_capacity: Some(result.metrics.other.estimated_capacity) },
            },
            trades_count: result.trades_count, membership_mode: result.membership_mode.clone(),
            data_warnings: result.data_warnings.clone(), preroll_diagnostics: result.preroll_diagnostics.clone(),
            provider_gaps: result.provider_gaps.clone(),
        }
    }

    pub fn assumption_text(&self, key: &str) -> &str {
        self.assumptions[key].as_str().unwrap_or("")
    }

    pub fn membership_mode(&self) -> &str {
        if self.membership_mode.is_empty() {
            match self.assumption_text("membership_mode") {
                "off" => "not_requested",
                mode => mode,
            }
        } else {
            &self.membership_mode
        }
    }
}

/// Read LEAN through its existing result API, via the configured gateway. The
/// gateway owns engine routing and non-completed results never enter this model.
pub(crate) async fn load(state: &crate::state::EngineState, job: &str) -> Option<ReportInput> {
    if let Some(result) = state.backtest_jobs.result(job) {
        return Some(ReportInput::from_rust(&result));
    }
    // IDs are a path segment, never an arbitrary URL or filesystem path.
    if !job.starts_with("lean-") || job.len() > 128
        || !job.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
    {
        return None;
    }
    let response: Value = state.http.get(format!(
        "{}/api/backtest/{job}/result", state.gateway_internal_url.trim_end_matches('/')
    )).send().await.ok()?.error_for_status().ok()?.json().await.ok()?;
    if response["success"] != true || response["data"]["run_id"] != job {
        return None;
    }
    serde_json::from_value(response["data"].clone()).ok()
}

pub(crate) fn compare(left: &ReportInput, right: &ReportInput) -> Result<Value, &'static str> {
    // Missing conditions cannot establish equivalence, even on both sides.
    const REQUIRED: &[&str] = &[
        "symbols", "start_date", "end_date", "interval", "market", "session", "venue",
        "initial_capital", "broker", "commission_rate", "commission_rates", "tax_rate",
        "sell_tax_schedule", "us_sell_fees", "slippage", "fee_schedule",
        "max_volume_participation_pct", "fill_model", "portfolio_allocation",
        "rebalance_every_bars", "membership_mode", "effective_risk_policy",
    ];
    if REQUIRED.iter().any(|key| left.assumptions.get(key).is_none() || right.assumptions.get(key).is_none()) {
        return Err("실행 조건 기록이 부족해 비교할 수 없습니다. 다른 결과를 선택해 주세요.");
    }
    if left.assumptions != right.assumptions {
        return Err("실행 조건이 달라 비교할 수 없습니다. 같은 조건의 결과를 선택해 주세요.");
    }
    Ok(json!({
        "schema_version": 1,
        "assumptions": left.assumptions,
        "left_run_id": left.run_id, "right_run_id": right.run_id,
        "left_strategy": left.strategy_name, "right_strategy": right.strategy_name,
        "net_profit_percent_delta": super::super::metrics::round2(right.net_profit_percent - left.net_profit_percent),
        "max_drawdown_pct_delta": super::super::metrics::round2(right.metrics.basic.max_drawdown - left.metrics.basic.max_drawdown),
        "sharpe_delta": super::super::metrics::round2(right.metrics.risk.sharpe_ratio - left.metrics.risk.sharpe_ratio),
        "trade_count_delta": right.trades_count as i64 - left.trades_count as i64,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{extract::{Path, State}, routing::get, Router};
    use std::{collections::BTreeMap, sync::Arc};

    fn result(market: &str, run: &str) -> Value {
        let mut assumptions = json!({
            "symbols": ["SAMPLE"], "start_date": "2026-01-02", "end_date": "2026-01-05",
            "interval": "1d", "market": market, "session": "regular", "venue": market,
            "initial_capital": 1000, "broker": null, "commission_rate": 0.0,
            "commission_rates": {}, "tax_rate": 0.0, "sell_tax_schedule": {},
            "us_sell_fees": null, "slippage": 0.0, "fee_schedule": null,
            "max_volume_participation_pct": null, "fill_model": "quantconnect_lean",
            "portfolio_allocation": "single_series", "rebalance_every_bars": null,
            "membership_mode": "off", "effective_risk_policy": null
        });
        if market == "kr" { assumptions["session"] = json!("J"); }
        json!({"success": true, "data": {
            "run_id": run, "strategy_name": "저장 전략", "start_date": "2026-01-02",
            "end_date": "2026-01-05", "interval": "1d", "assumptions": assumptions,
            "net_profit_percent": 1.5, "metrics": {"basic":{"max_drawdown":2.0},"risk":{"sharpe_ratio":0.5}},
            "trades_count": 2
        }})
    }

    #[tokio::test]
    async fn completed_results_report_and_compare_through_common_adapter() {
        let ids = ["lean-20261105094834-242b00e5", "lean-20261105094738-c41c02fb"];
        let evidence = std::env::var_os("BT_REPORT_EVIDENCE").map(std::path::PathBuf::from);
        let mut results = BTreeMap::new();
        for (market, id) in ["kr", "us"].into_iter().zip(ids) {
            let payload = if let Some(dir) = &evidence {
                serde_json::from_slice(&std::fs::read(dir.join(format!("{id}.json"))).unwrap()).unwrap()
            } else { result(market, id) };
            results.insert(id.to_string(), payload);
        }
        let app = Router::new().route("/api/backtest/:job/result", get(
            |State(results): State<Arc<BTreeMap<String, Value>>>, Path(job): Path<String>| async move {
                axum::Json(results.get(&job).cloned().unwrap_or(json!({"success": false})))
            }
        )).with_state(Arc::new(results));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let gateway = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let root_dir = crate::test_temp::TestTempDir::new("bt-report");
        let root = root_dir.to_path_buf();
        std::fs::create_dir_all(&root).unwrap();
        let state = Arc::new(crate::state::EngineState {
            candles: crate::candle::CandleStore::new(),
            historical_candles: crate::historical_reader::HistoricalCandleCache::new(),
            http: reqwest::Client::builder().no_proxy().build().unwrap(), ls_auth: None,
            candle_ingestion: Arc::new(crate::candle_ingestion::CandleIngestionService::open(root.to_str().unwrap()).unwrap()),
            data_root: root.to_string_lossy().into(), gateway_internal_url: gateway,
            backtest_jobs: crate::backtester::JobStore::new(),
        });
        for (market, id) in ["kr", "us"].into_iter().zip(ids) {
            let response = crate::backtest_api::backtest_factsheet(State(state.clone()), Path(id.into())).await;
            assert_eq!(response.status(), 200);
            assert_eq!(response.headers()["content-type"], "application/pdf");
            let bytes = axum::body::to_bytes(response.into_body(), usize::MAX).await.unwrap();
            assert!(bytes.starts_with(b"%PDF-1.4"));
            let left = load(&state, id).await.unwrap();
            let same = compare(&left, &load(&state, id).await.unwrap()).unwrap();
            assert_eq!(same["net_profit_percent_delta"], 0.0);
            assert_eq!(same["trade_count_delta"], 0);
            assert!(super::super::common_factsheet_lines(&left).iter().all(|line| !line.contains("LEAN") && !line.contains("Rust") && !line.contains("검증")));
            if let Some(dir) = &evidence {
                std::fs::write(dir.join(format!("{market}-factsheet.pdf")), bytes).unwrap();
                std::fs::write(dir.join(format!("{market}-comparison.json")), json!({"success":true,"data":same}).to_string()).unwrap();
            }
        }
        let left = load(&state, ids[0]).await.unwrap();
        let mut right = load(&state, ids[1]).await.unwrap();
        let different = compare(&left, &right).unwrap_err();
        if let Some(dir) = &evidence {
            std::fs::write(dir.join("different-comparison.json"), json!({"success":false,"message":different}).to_string()).unwrap();
        }
        right.assumptions = Value::Null;
        assert!(compare(&right, &right).unwrap_err().contains("기록이 부족"));
        let missing = crate::backtest_api::backtest_factsheet(State(state.clone()), Path("lean-missing".into())).await;
        assert_eq!(missing.status(), 404);
        assert!(load(&state, "lean-../secret").await.is_none());
        assert!(load(&state, "lean-missing").await.is_none());
        server.abort(); drop(state); std::fs::remove_dir_all(root).unwrap();
    }
}
