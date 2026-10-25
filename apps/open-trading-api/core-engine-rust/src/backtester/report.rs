//! Backtest result/report rendering.
//!
//! Track D reads the benchmark curve only from `candle-store/index`.  The old
//! `index` and `data/index` fallbacks are rejected because they bypass the exact
//! shared-domain mount and can silently serve a private stale copy.

use std::collections::BTreeMap;

use serde::Serialize;

use super::metrics::{round2, PerformanceMetrics};
use super::validation::ValidationSummary;

#[derive(Debug, Clone, Serialize)]
pub struct GridCandidateSummary {
    pub candidate: usize,
    pub params: BTreeMap<String, serde_json::Value>,
    pub train_return_pct: f64,
    pub oos_return_pct: Option<f64>,
    pub net_profit_percent: f64,
    pub max_drawdown_pct: f64,
    pub selected: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct GridSearchSummary {
    pub selection_metric: &'static str,
    pub selected_candidate: usize,
    pub selected_params: BTreeMap<String, serde_json::Value>,
    pub candidate_count: usize,
    pub max_parallelism: usize,
    pub cancellation_contract: &'static str,
    pub result_order: &'static str,
    pub candidates: Vec<GridCandidateSummary>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct BacktestAssumptions {
    pub effective_risk_policy: Option<serde_json::Value>,
    pub symbols: Vec<String>,
    pub start_date: String,
    pub end_date: String,
    pub interval: String,
    pub market: String,
    pub session: String,
    pub venue: String,
    pub initial_capital: f64,
    /// 비용 기본값 축인 증권사 id(없으면 null).
    pub broker: Option<String>,
    /// 사용자가 입력한 수수료·매도세(없으면 null = 비용 기본표). 적용값은 아래 표.
    pub commission_rate: Option<f64>,
    pub commission_rates: BTreeMap<String, f64>,
    pub tax_rate: Option<f64>,
    /// 종목별 체결일 매도세 기간표(국장). 미장은 비어 있음.
    pub sell_tax_schedule: BTreeMap<String, Vec<super::costs::TaxPeriod>>,
    /// 미장 매도 SEC·TAF 기간표. 국장은 null.
    pub us_sell_fees: Option<super::costs::UsSellFeeSchedule>,
    pub slippage: f64,
    pub fee_schedule: Option<String>,
    pub max_volume_participation_pct: Option<f64>,
    pub fill_model: String,
    pub portfolio_allocation: String,
    pub rebalance_every_bars: Option<usize>,
    pub membership_mode: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct BacktestComparison {
    pub schema_version: u32,
    pub assumptions: BacktestAssumptions,
    pub left_run_id: String,
    pub right_run_id: String,
    pub left_strategy: String,
    pub right_strategy: String,
    pub net_profit_percent_delta: f64,
    pub max_drawdown_pct_delta: f64,
    pub sharpe_delta: f64,
    pub trade_count_delta: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct TradeInfo {
    pub reason: String,
    pub symbol: String,
    pub direction: String,
    pub quantity: i64,
    pub price: f64,
    pub time: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub profit: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub profit_percent: Option<f64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct BacktestResult {
    pub run_id: String,
    pub strategy_id: String,
    pub strategy_name: String,
    pub start_date: String,
    pub end_date: String,
    pub interval: String,
    pub assumptions: BacktestAssumptions,
    pub initial_capital: f64,
    pub final_capital: f64,
    pub net_profit: f64,
    pub net_profit_percent: f64,
    pub metrics: PerformanceMetrics,
    pub equity_curve: BTreeMap<String, f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub benchmark_curve: Option<BTreeMap<String, f64>>,
    pub trades_count: usize,
    pub trades: Vec<TradeInfo>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub validation: Option<ValidationSummary>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub grid_search: Option<GridSearchSummary>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fee_schedule: Option<String>,
    pub membership_mode: String,
    pub membership_evidence: Vec<crate::master::PointInTimeMembershipEvidence>,
    /// 데이터 품질 경고. 감자·재상장 점프(인접 종가 0.5x~2.0x 이탈)가 구간에
    /// 있으면 가격만 보는 백테스트가 그 점프를 손익으로 오인한다 — 결과를
    /// 숨기지도 조작하지도 않고 **"이 숫자는 신뢰 불가"를 명시**한다.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub data_warnings: Vec<String>,
}

pub fn compare(
    left: &BacktestResult,
    right: &BacktestResult,
) -> Result<BacktestComparison, String> {
    if left.assumptions != right.assumptions {
        return Err("실행 조건이 달라 비교할 수 없습니다. 위험 관리, 종목, 기간, 캔들 주기, 시장, 거래 시간대, 거래소, 초기 자본, 증권사와 비용(수수료·매도세·슬리피지·적용 기준표), 거래량 대비 최대 체결 비율, 체결 방식, 자본 배분 방식과 재배분 주기, 당시 종목 구성 확인 설정이 같은 결과를 선택해 주세요.".to_string());
    }
    Ok(BacktestComparison {
        schema_version: 1,
        assumptions: left.assumptions.clone(),
        left_run_id: left.run_id.clone(),
        right_run_id: right.run_id.clone(),
        left_strategy: left.strategy_name.clone(),
        right_strategy: right.strategy_name.clone(),
        net_profit_percent_delta: round2(right.net_profit_percent - left.net_profit_percent),
        max_drawdown_pct_delta: round2(
            right.metrics.basic.max_drawdown - left.metrics.basic.max_drawdown,
        ),
        sharpe_delta: round2(right.metrics.risk.sharpe_ratio - left.metrics.risk.sharpe_ratio),
        trade_count_delta: right.trades_count as i64 - left.trades_count as i64,
    })
}

fn pdf_escape(value: &str) -> String {
    value
        .chars()
        .map(|ch| if ch.is_ascii() { ch } else { '?' })
        .collect::<String>()
        .replace('\\', "\\\\")
        .replace('(', "\\(")
        .replace(')', "\\)")
}

/// Small deterministic one-page PDF factsheet. It intentionally contains no
/// wall-clock timestamp, random ID, or platform font dependency, so the exact
/// same result serializes byte-for-byte on every host.
pub fn deterministic_factsheet_pdf(result: &BacktestResult) -> Vec<u8> {
    let lines = [
        "MyTradingDesk Backtest Factsheet".to_string(),
        format!("Run: {}", result.run_id),
        format!("Strategy: {}", result.strategy_name),
        format!(
            "Window: {} to {} ({})",
            result.start_date, result.end_date, result.interval
        ),
        format!(
            "Market/session: {}/{}",
            result.assumptions.market, result.assumptions.session
        ),
        format!("Net return: {:.2}%", result.net_profit_percent),
        format!("Max drawdown: {:.2}%", result.metrics.basic.max_drawdown),
        format!("Sharpe: {:.2}", result.metrics.risk.sharpe_ratio),
        format!("Trades: {}", result.trades_count),
        format!("Fill model: {}", result.assumptions.fill_model),
        format!("Membership: {}", result.membership_mode),
    ];
    let mut stream = String::from("BT /F1 16 Tf 54 760 Td ");
    for (index, line) in lines.iter().enumerate() {
        if index > 0 {
            stream.push_str("0 -24 Td ");
        }
        stream.push('(');
        stream.push_str(&pdf_escape(line));
        stream.push_str(") Tj ");
    }
    stream.push_str("ET");
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 5 0 R >> >> /Contents 4 0 R >>".to_string(),
        format!("<< /Length {} >>\nstream\n{}\nendstream", stream.len(), stream),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_string(),
    ];
    let mut out = b"%PDF-1.4\n".to_vec();
    let mut offsets = vec![0usize];
    for (index, object) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n{}\nendobj\n", index + 1, object).as_bytes());
    }
    let xref = out.len();
    out.extend_from_slice(
        format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).as_bytes(),
    );
    for offset in offsets.iter().skip(1) {
        out.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
            objects.len() + 1
        )
        .as_bytes(),
    );
    out
}

pub fn load_benchmark_curve(
    cache: &crate::historical_reader::HistoricalCandleCache,
    data_root: &str,
    start_date: &str,
    end_date: &str,
) -> Result<Option<BTreeMap<String, f64>>, String> {
    let start = chrono::NaiveDate::parse_from_str(start_date, "%Y-%m-%d")
        .map_err(|error| format!("benchmark_curve: invalid start date: {error}"))?;
    let end = chrono::NaiveDate::parse_from_str(end_date, "%Y-%m-%d")
        .map_err(|error| format!("benchmark_curve: invalid end date: {error}"))?;
    let csv_path = crate::benchmark_store::csv_path(data_root, "krx", "1d", "kospi")
        .ok_or_else(|| "benchmark_curve: invalid canonical index coordinate".to_string())?;
    if !crate::candle_wal::readable(&csv_path) {
        return Err("benchmark_curve: recovery_conflict".into());
    }
    match std::fs::metadata(&csv_path) {
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => {
            return Err(format!(
                "benchmark_curve: canonical index metadata: {error}"
            ))
        }
    }
    let raw = crate::benchmark_store::read(cache, data_root, "krx", "1d", "kospi")?;
    let mut prices = BTreeMap::new();
    for candle in raw {
        // Canonical daily timestamps represent a date at UTC midnight. Reject
        // malformed daily coordinates instead of dropping rows from the curve.
        if candle.ts.rem_euclid(86_400) != 0 {
            return Err(format!(
                "benchmark_curve: non-midnight daily timestamp {}",
                candle.ts
            ));
        }
        let date = chrono::DateTime::from_timestamp(candle.ts, 0)
            .ok_or_else(|| format!("benchmark_curve: invalid timestamp {}", candle.ts))?
            .date_naive();
        if date < start || date > end {
            continue;
        }
        prices.insert(date, candle.close);
    }

    let Some(first_price) = prices.values().next().copied() else {
        return Ok(None);
    };

    let last_date = *prices.keys().last().expect("nonempty prices");
    if last_date < end - chrono::Duration::days(14) {
        return Ok(None);
    }

    let mut curve = BTreeMap::new();
    for (date, price) in prices {
        let pct = ((price - first_price) / first_price) * 100.0;
        let rounded = round2(pct);
        if !rounded.is_finite() {
            return Err(format!("benchmark_curve: nonfinite return for {date}"));
        }
        curve.insert(date.format("%Y-%m-%d").to_string(), rounded);
    }
    Ok(Some(curve))
}

#[cfg(test)]
mod n13_tests {
    use super::*;

    #[test]
    fn n13_f3_report_curve_rejects_invalid_day_and_conflict() {
        let (root, path) = crate::benchmark_store::n13_fixture();
        let cache = crate::historical_reader::HistoricalCandleCache::new();
        let data_root = root.to_str().unwrap();
        std::fs::write(&path, "1704153601,100,100,100,100,10\n").unwrap();
        assert!(
            load_benchmark_curve(&cache, data_root, "2024-01-02", "2024-01-04")
                .unwrap_err()
                .contains("non-midnight daily timestamp")
        );
        std::fs::write(&path, "1704153600,100,100,100,100,10\n").unwrap();
        let marker = path.with_extension("csv.recovery-conflict");
        std::fs::write(&marker, "conflict").unwrap();
        assert!(
            load_benchmark_curve(&cache, data_root, "2024-01-02", "2024-01-04")
                .unwrap_err()
                .contains("recovery_conflict")
        );
        std::fs::remove_file(marker).unwrap();
        std::fs::write(
            &path,
            "1704153600,100,100,100,100,10\n1704240000,110,110,110,110,10\n",
        )
        .unwrap();
        let curve = load_benchmark_curve(&cache, data_root, "2024-01-02", "2024-01-03")
            .unwrap()
            .unwrap();
        assert_eq!(curve.get("2024-01-03"), Some(&10.0));
        std::fs::write(
            &path,
            "1704153600,100,100,100,100,10\n1704240000,120,120,120,120,10\n",
        )
        .unwrap();
        let corrected = load_benchmark_curve(&cache, data_root, "2024-01-02", "2024-01-03")
            .unwrap()
            .unwrap();
        assert_eq!(corrected.get("2024-01-03"), Some(&20.0));
        std::fs::write(
            &path,
            "1704153600,1e-300,1e-300,1e-300,1e-300,10\n1704240000,1e308,1e308,1e308,1e308,10\n",
        )
        .unwrap();
        assert!(
            load_benchmark_curve(&cache, data_root, "2024-01-02", "2024-01-03")
                .unwrap_err()
                .contains("nonfinite return")
        );
        let mut row = crate::candle_csv::Row::legacy(crate::candle::Candle::new(
            1_704_153_600,
            100.0,
            100.0,
            100.0,
            100.0,
            1.0,
        ));
        row.proof_id = "invalid".into();
        std::fs::write(&path, row.encode()).unwrap();
        assert!(
            load_benchmark_curve(&cache, data_root, "2024-01-02", "2024-01-03")
                .unwrap_err()
                .contains("legacy row cannot claim provider proof")
        );
        std::fs::remove_dir_all(root).unwrap();
    }
}
