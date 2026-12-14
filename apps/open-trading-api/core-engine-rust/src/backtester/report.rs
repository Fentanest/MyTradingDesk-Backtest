//! Backtest result/report rendering.
//!
//! Track D reads the benchmark curve only from `candle-store/index`.  The old
//! `index` and `data/index` fallbacks are rejected because they bypass the exact
//! shared-domain mount and can silently serve a private stale copy.

use std::collections::BTreeMap;

use serde::Serialize;

#[path = "report_input.rs"]
pub(crate) mod input;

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
pub struct ChronologicalMinuteInput {
    pub input_minute_mode: &'static str,
    pub input_contract_version: u8,
    pub order_window: Option<&'static str>,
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
    #[serde(flatten, skip_serializing_if = "Option::is_none")]
    pub minute_input: Option<ChronologicalMinuteInput>,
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
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dynamic_universe: Option<super::dynamic_universe::DynamicUniverseConfig>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dynamic_universe_provenance: Option<super::dynamic_universe::DynamicUniverseProvenance>,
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
    pub fee: f64,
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
    /// 청산 거래에만: 그 보유분의 최초 진입 시각(`time` 과 같은 형식)·보유 봉 수·보유 일수.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub entry_time: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub holding_bars: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub holding_days: Option<f64>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct MonthlyReturnRow {
    pub year: i32,
    pub month: u32,
    pub return_pct: f64,
    pub start_equity: f64,
    pub end_equity: f64,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct YearlyReturnRow {
    pub year: i32,
    pub return_pct: f64,
    pub start_equity: f64,
    pub end_equity: f64,
}

/// 백테스트 종료 시점에 청산되지 않고 남은 보유 포지션.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct OpenPositionSummary {
    pub symbol: String,
    pub quantity: i64,
    pub avg_entry_price: f64,
    pub mark_price: f64,
    pub market_value: f64,
    pub unrealized_pnl: f64,
    pub unrealized_pnl_pct: f64,
    pub entry_time: Option<String>,
    pub holding_bars: u64,
    pub holding_days: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct ResultBenchmark {
    pub market: &'static str,
    pub id: &'static str,
    pub label: &'static str,
    pub source: &'static str,
    pub currency: &'static str,
    pub session: &'static str,
}

impl ResultBenchmark {
    pub fn for_market(market: &str) -> Self {
        if market == "us" {
            Self { market: "us", id: "spx", label: "S&P 500", source: "candle-store/index/us/D/SPI@SPX.csv", currency: "USD", session: "regular" }
        } else {
            Self { market: "kr", id: "kospi", label: "KOSPI", source: "candle-store/index/krx/D/001.csv", currency: "KRW", session: "J" }
        }
    }

    /// 요청 종목이 속한 시장의 지수. 미장은 S&P 500, 국장은 요청 종목 전부가 KOSDAQ
    /// 이면 KOSDAQ(`301`), 그 밖(KOSPI·혼합·시장 미확인)은 KOSPI(`001`).
    pub fn for_symbols(
        market: &str,
        symbols: &[String],
        krx_instruments: &BTreeMap<String, super::krx_tick::KrxInstrument>,
    ) -> Self {
        let all_kosdaq = !symbols.is_empty()
            && symbols
                .iter()
                .all(|symbol| krx_instruments.get(symbol).is_some_and(|i| i.market == "KOSDAQ"));
        if market != "us" && all_kosdaq {
            Self { market: "kr", id: "kosdaq", label: "KOSDAQ", source: "candle-store/index/krx/D/301.csv", currency: "KRW", session: "J" }
        } else {
            Self::for_market(market)
        }
    }

    fn store_market(&self) -> &str {
        if self.market == "us" { "us" } else { "krx" }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct BacktestResult {
    /// Explicit origin for new results; old JSON consumers retain the ID fallback.
    pub engine: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub input_settings: Option<serde_json::Value>,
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
    pub equity_curve: super::OrderedCurve,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub benchmark_curve: Option<BTreeMap<String, f64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub benchmark: Option<ResultBenchmark>,
    pub trades_count: usize,
    pub trades: Vec<TradeInfo>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub monthly_returns: Vec<MonthlyReturnRow>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub yearly_returns: Vec<YearlyReturnRow>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub open_positions: Vec<OpenPositionSummary>,
    /// BT #82-B: per-rebalance added/removed/kept history (dynamic universe only).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rebalance_events: Vec<super::dynamic_universe::RebalanceEvent>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub validation: Option<ValidationSummary>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub grid_search: Option<GridSearchSummary>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub walk_forward: Option<super::optimization::WalkForwardSummary>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fee_schedule: Option<String>,
    pub membership_mode: String,
    pub membership_evidence: Vec<crate::master::PointInTimeMembershipEvidence>,
    /// 데이터 품질 경고. 감자·재상장 점프(인접 종가 0.5x~2.0x 이탈)가 구간에
    /// 있으면 가격만 보는 백테스트가 그 점프를 손익으로 오인한다 — 결과를
    /// 숨기지도 조작하지도 않고 **"이 숫자는 신뢰 불가"를 명시**한다.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub data_warnings: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) preroll_diagnostics: Vec<crate::c1_preparation::preparation::PrerollDiagnostic>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub provider_gaps: Option<super::provider_gaps::ProviderGaps>,
    /// R3: 포트폴리오 위험 규칙(보유 종목 수·손실 한도·현금 유보·변동성 목표·ATR 사이징)이 켜진 실행의
    /// 서킷브레이커 발동·차단 요약. 꺼진 실행의 결과 JSON 은 그대로다.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub portfolio_risk_summary: Option<super::portfolio_risk::PortfolioRiskSummary>,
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

#[path = "report_pdf.rs"]
mod pdf;

// Keep PDF values aligned with backtest/page.tsx's display tables and fallbacks.
fn interval_label(interval: &str) -> &str {
    match interval {
        "1d" => "일봉",
        "1m" => "1분봉",
        "3m" => "3분봉",
        "5m" => "5분봉",
        "10m" => "10분봉",
        "15m" => "15분봉",
        "30m" => "30분봉",
        "60m" => "60분봉",
        "120m" => "120분봉",
        "240m" => "240분봉",
        "1w" => "주봉",
        "1mo" => "월봉",
        "1y" => "년봉",
        other => other,
    }
}

fn session_label(session: &str) -> &str {
    match session {
        "J" => "한국거래소",
        "NX" => "넥스트레이드",
        "UN" => "통합",
        "daytime" => "주간거래",
        "premarket" => "프리마켓",
        "regular" => "정규장",
        "after" => "애프터마켓",
        _ => "거래 시간대 미확인",
    }
}

fn fill_model_label(fill_model: &str) -> &str {
    match fill_model {
        "candle_close" => "캔들 종가 체결",
        "next_bar_open" => "다음 봉 시가 체결",
        "intraday_hl" => "장중 고저 체결",
        "order_book" => "호가 체결",
        "quantconnect_lean" => "주문 조건에 따른 체결",
        _ => "체결 방식 미확인",
    }
}

/// 시장 통화에 맞춘 금액 표기: 국장 `1,234원`, 미장 `$1,234.56`.
pub(crate) fn capacity_label(value: f64, is_us: bool) -> String {
    let (whole, cents) = {
        let total = (value * 100.0).round() as i128;
        (total / 100, (total % 100) as u32)
    };
    let digits = whole.to_string();
    let mut grouped = String::new();
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            grouped.push(',');
        }
        grouped.push(ch);
    }
    if is_us { format!("${grouped}.{cents:02}") } else { format!("{grouped}원") }
}

fn membership_mode_label(mode: &str) -> &str {
    match mode {
        "warn" => "증거 부족 경고",
        "strict" => "증거 부족 경고",
        "off" => "검증 끄기",
        "not_requested" => "확인 안 함",
        _ => "확인 설정 미확인",
    }
}

/// Deterministic PDF factsheet with a bundled Korean font. No wall-clock
/// timestamp, random ID, or host font is used.
pub fn deterministic_factsheet_pdf(result: &BacktestResult) -> Vec<u8> {
    pdf::render(&factsheet_lines(result))
}

#[cfg(test)]
pub(crate) fn factsheet_lines_for_test(result: &BacktestResult) -> Vec<String> {
    factsheet_lines(result)
}

fn factsheet_lines(result: &BacktestResult) -> Vec<String> {
    common_factsheet_lines(&input::ReportInput::from_rust(result))
}

pub(crate) fn common_factsheet_pdf(result: &input::ReportInput) -> Vec<u8> {
    pdf::render(&common_factsheet_lines(result))
}

fn common_factsheet_lines(result: &input::ReportInput) -> Vec<String> {
    let market = if result.assumptions["market"] == "us" { "미국 주식" } else { "국내 주식" };
    let minute_mode = result.assumption_text("input_minute_mode");
    let market_line = if matches!(minute_mode, "chronological_pre_reg_after" | "chronological_with_daytime") {
        let window = if let Some(window) = result.assumptions["order_window"].as_str() {
            session_label(window)
        } else {
            "미지정"
        };
        let sessions = if minute_mode == "chronological_with_daytime" { "전 세션 시간순 (주간 포함)" } else { "전 세션 시간순 (주간 제외)" };
        format!("시장·분봉 입력: {market} · {sessions} · 주문·진입 허용 시간대 {window}")
    } else {
        format!("시장·거래 시간대: {market} · {}", session_label(result.assumption_text("session")))
    };
    let mut lines = vec![
        "MyTradingDesk 백테스트 팩트시트".to_string(),
        format!("실행: {}", result.run_id),
        format!("전략: {}", result.strategy_name),
        format!(
            "기간: {} ~ {} ({})",
            result.start_date,
            result.end_date,
            interval_label(&result.interval)
        ),
        market_line,
    ];
    // The result screen shows these constraints above its return cards and marks
    // the run "신뢰 불가"; the exported report must carry the same warnings.
    if !result.data_warnings.is_empty() {
        lines.push(
            "데이터 경고: 가격 급변 등 데이터 문제가 발견되어 이 결과의 수익률을 신뢰할 수 없습니다."
                .to_string(),
        );
        lines.extend(result.data_warnings.iter().map(|warning| format!("- {warning}")));
    }
    lines.extend([
        format!(
            "총 수익률: {}{:.2}%",
            if result.net_profit_percent > 0.0 {
                "+"
            } else {
                ""
            },
            if result.net_profit_percent == 0.0 {
                0.0
            } else {
                result.net_profit_percent
            }
        ),
        format!(
            "최대 낙폭: {:.2}%",
            if result.metrics.basic.max_drawdown == 0.0 {
                0.0
            } else {
                -result.metrics.basic.max_drawdown.abs()
            }
        ),
        format!("샤프 비율: {:.2}", result.metrics.risk.sharpe_ratio),
        format!("체결 거래: {}", result.trades_count),
    ]);
    lines.extend([
        format!(
            "체결 방식: {}",
            fill_model_label(result.assumption_text("fill_model"))
        ),
        format!(
            "거래 당시 상장 여부 확인: {}",
            membership_mode_label(result.membership_mode())
        ),
    ]);
    if let Some(capacity) = result.metrics.other.estimated_capacity.filter(|v| v.is_finite() && *v > 0.0) {
        lines.push(format!(
            "추정 수용 용량: {}",
            capacity_label(capacity, result.assumptions["market"] == "us")
        ));
    }
    lines.extend(result.preroll_diagnostics.iter().filter(|item| item.shortfall_bars > 0)
        .map(|item| item.message.clone()));
    lines.extend(super::provider_gaps::lines(result.provider_gaps.as_ref()));
    lines
}

pub fn load_benchmark_curve(
    cache: &crate::historical_reader::HistoricalCandleCache,
    data_root: &str,
    market: &str,
    start_date: &str,
    end_date: &str,
) -> Result<Option<BTreeMap<String, f64>>, String> {
    load_benchmark_curve_for(cache, data_root, &ResultBenchmark::for_market(market), start_date, end_date)
}

pub fn load_benchmark_curve_for(
    cache: &crate::historical_reader::HistoricalCandleCache,
    data_root: &str,
    benchmark: &ResultBenchmark,
    start_date: &str,
    end_date: &str,
) -> Result<Option<BTreeMap<String, f64>>, String> {
    let start = chrono::NaiveDate::parse_from_str(start_date, "%Y-%m-%d")
        .map_err(|error| format!("benchmark_curve: invalid start date: {error}"))?;
    let end = chrono::NaiveDate::parse_from_str(end_date, "%Y-%m-%d")
        .map_err(|error| format!("benchmark_curve: invalid end date: {error}"))?;
    let csv_path = crate::benchmark_store::csv_path(data_root, benchmark.store_market(), "1d", benchmark.id)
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
    let raw = crate::benchmark_store::read(cache, data_root, benchmark.store_market(), "1d", benchmark.id)?;
    // New US curves require attributed provider rows. Keep old KR history's
    // compatibility, but never label an unattributed US seed as S&P 500.
    if benchmark.market == "us" {
        let rows = crate::candle_csv::read(&csv_path).map_err(|error| format!("benchmark_curve: {error}"))?;
        if rows.iter().any(|row| row.source != "ls" || row.price_basis != "provider_official") {
            return Ok(None);
        }
        if rows.iter().map(|row| row.candle).collect::<Vec<_>>() != raw {
            return Err("benchmark_curve: canonical index changed during read".into());
        }
    }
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
    fn factsheet_values_match_screen_labels() {
        for (value, label) in [
            ("1d", "일봉"),
            ("1m", "1분봉"),
            ("3m", "3분봉"),
            ("5m", "5분봉"),
            ("10m", "10분봉"),
            ("15m", "15분봉"),
            ("30m", "30분봉"),
            ("60m", "60분봉"),
            ("120m", "120분봉"),
            ("240m", "240분봉"),
            ("1w", "주봉"),
            ("1mo", "월봉"),
            ("1y", "년봉"),
            ("unknown", "unknown"),
        ] {
            assert_eq!(interval_label(value), label);
        }
        for (value, label) in [
            ("J", "한국거래소"),
            ("NX", "넥스트레이드"),
            ("UN", "통합"),
            ("daytime", "주간거래"),
            ("premarket", "프리마켓"),
            ("regular", "정규장"),
            ("after", "애프터마켓"),
            ("unknown", "거래 시간대 미확인"),
        ] {
            assert_eq!(session_label(value), label);
        }
        for (value, label) in [
            ("candle_close", "캔들 종가 체결"),
            ("next_bar_open", "다음 봉 시가 체결"),
            ("intraday_hl", "장중 고저 체결"),
            ("order_book", "호가 체결"),
            ("unknown", "체결 방식 미확인"),
        ] {
            assert_eq!(fill_model_label(value), label);
        }
        for (value, label) in [
            ("warn", "증거 부족 경고"),
            ("strict", "증거 부족 경고"),
            ("off", "검증 끄기"),
            ("unknown", "확인 설정 미확인"),
            ("WARN", "확인 설정 미확인"),
            ("", "확인 설정 미확인"),
        ] {
            assert_eq!(membership_mode_label(value), label);
        }

        let req = super::super::RunRequest {
            symbols: vec!["report-fixture".into()], market: "us".into(),
            start_date: "2024-01-01".into(),
            end_date: "2024-01-02".into(),
            interval: "1d".into(),
            ..Default::default()
        };
        let mut result =
            super::super::run(&req, &std::collections::HashMap::from([("report-fixture".into(), vec![crate::candle::Candle::new(
                super::super::data_loader::request_start_bound_ts(&req).unwrap(), 100., 100., 100., 100., 1.)])]), None, None, None, None).unwrap();
        result.assumptions.market = "kr".into();
        result.assumptions.session = "J".into();
        result.assumptions.fill_model = "candle_close".into();
        result.membership_mode = "warn".into();
        result.metrics.basic.max_drawdown = 12.5;
        result.net_profit_percent = 12.5;
        let lines = factsheet_lines(&result);
        assert_eq!(lines[3], "기간: 2024-01-01 ~ 2024-01-02 (일봉)");
        assert_eq!(lines[4], "시장·거래 시간대: 국내 주식 · 한국거래소");
        assert_eq!(lines[5], "총 수익률: +12.50%");
        assert_eq!(lines[6], "최대 낙폭: -12.50%");
        assert_eq!(lines[9], "체결 방식: 캔들 종가 체결");
        assert_eq!(lines[10], "거래 당시 상장 여부 확인: 증거 부족 경고");
        // Optional evidence export, using exactly the asserted factsheet input.
        if let Some(dir) = std::env::var_os("QA_B_PDF_ARTIFACT_DIR") {
            let dir = std::path::PathBuf::from(dir);
            std::fs::write(
                dir.join("factsheet.pdf"),
                deterministic_factsheet_pdf(&result),
            )
            .unwrap();
            std::fs::write(
                dir.join("factsheet-input.json"),
                serde_json::to_vec_pretty(&result).unwrap(),
            )
            .unwrap();
        }
        result.metrics.basic.max_drawdown = -12.5;
        result.assumptions.market = "us".into();
        result.assumptions.session = "regular".into();
        assert_eq!(factsheet_lines(&result)[6], "최대 낙폭: -12.50%");
        assert_eq!(
            factsheet_lines(&result)[4],
            "시장·거래 시간대: 미국 주식 · 정규장"
        );
        result.assumptions.market = "unknown".into();
        result.assumptions.session = "unknown".into();
        assert_eq!(
            factsheet_lines(&result)[4],
            "시장·거래 시간대: 국내 주식 · 거래 시간대 미확인"
        );
        result.metrics.basic.max_drawdown = 0.0;
        result.net_profit_percent = 0.0;
        result.membership_mode = "WARN".into();
        let lines = factsheet_lines(&result);
        assert_eq!(lines[5], "총 수익률: 0.00%");
        assert_eq!(lines[6], "최대 낙폭: 0.00%");
        assert_eq!(lines[10], "거래 당시 상장 여부 확인: 확인 설정 미확인");
    }

    #[test]
    fn factsheet_carries_the_data_warnings_the_screen_shows() {
        let req = super::super::RunRequest {
            symbols: vec!["report-fixture".into()], market: "us".into(),
            start_date: "2026-09-01".into(),
            end_date: "2026-10-23".into(),
            interval: "1d".into(),
            ..Default::default()
        };
        let mut result =
            super::super::run(&req, &std::collections::HashMap::from([("report-fixture".into(), vec![crate::candle::Candle::new(
                super::super::data_loader::request_start_bound_ts(&req).unwrap(), 100., 100., 100., 100., 1.)])]), None, None, None, None).unwrap();
        result.assumptions.market = "us".into();
        result.assumptions.session = "regular".into();
        result.net_profit_percent = 1.89;
        result.strategy_name = "SMA 골든/데드 크로스".into();
        result.membership_mode = "warn".into();
        let warning = "AAPL: 실행 기간의 종목 구성에 포함되었는지 확인할 수 없습니다. 종목 구성 자료를 확인해 주세요.";
        result.data_warnings = vec![warning.to_string()];
        let fixture: serde_json::Value = serde_json::from_str(include_str!("../../../../../tests/fixtures/provider-gaps.json")).unwrap();
        result.provider_gaps = Some(super::super::provider_gaps::ProviderGaps { schema_version:1, determinate:true,
            unhandled_count: fixture["expected_a"]["unhandled_count"].as_u64().unwrap() as usize,
            approved_excluded_count: 1, ..Default::default() });
        assert!(factsheet_lines(&result).contains(&"공급자 오류 미처리 빈칸 9개".into()));
        assert!(deterministic_factsheet_pdf(&result).starts_with(b"%PDF-1.4"));
        let lines = factsheet_lines(&result);
        let header = lines
            .iter()
            .position(|line| line.starts_with("데이터 경고: ") && line.contains("신뢰할 수 없습니다"))
            .expect("warning header");
        assert_eq!(lines[header + 1], format!("- {warning}"));
        let returns = lines
            .iter()
            .position(|line| line.starts_with("총 수익률: "))
            .unwrap();
        assert!(header < returns, "warning precedes the return figures");
        if let Some(dir) = std::env::var_os("QA_B_PDF_ARTIFACT_DIR") {
            std::fs::write(
                std::path::PathBuf::from(dir).join("factsheet-warnings.pdf"),
                deterministic_factsheet_pdf(&result),
            )
            .unwrap();
        }
    }

    #[test]
    fn us_benchmark_uses_only_verified_us_daily_store() {
        let (root, kr_path) = crate::benchmark_store::n13_fixture();
        let cache = crate::historical_reader::HistoricalCandleCache::new();
        let data_root = root.to_str().unwrap();
        std::fs::write(kr_path, "1704153600,100,100,100,100,10\n").unwrap();
        // A KR seed must never supply a missing US benchmark.
        assert!(load_benchmark_curve(&cache, data_root, "us", "2024-01-02", "2024-01-03").unwrap().is_none());
        let path = crate::benchmark_store::csv_path(data_root, "us", "1d", "spx").unwrap();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "1704153600,100,100,100,100,10\n").unwrap();
        assert!(load_benchmark_curve(&cache, data_root, "us", "2024-01-02", "2024-01-03").unwrap().is_none());
        let mut body = String::new();
        for (ts, close) in [(1704153600, 100.0), (1704240000, 110.0)] {
            let mut row = crate::candle_csv::Row::legacy(crate::candle::Candle::new(ts, close, close, close, close, 0.0));
            row.source = "ls".into();
            row.price_basis = "provider_official".into();
            row.proof_id = crate::candle_csv::sha(b"US benchmark fixture");
            row.seal();
            body.push_str(&row.encode());
        }
        std::fs::write(&path, &body).unwrap();
        let curve = load_benchmark_curve(&cache, data_root, "us", "2024-01-02", "2024-01-03").unwrap().unwrap();
        assert_eq!(curve, BTreeMap::from([("2024-01-02".into(), 0.0), ("2024-01-03".into(), 10.0)]));
        assert!(load_benchmark_curve(&cache, data_root, "us", "2024-01-02", "2024-02-01").unwrap().is_none());
        std::fs::write(&path, body.replacen(",100,100,100,100,", ",100,100,100,99,", 1)).unwrap();
        assert!(load_benchmark_curve(&cache, data_root, "us", "2024-01-02", "2024-01-03").unwrap_err().contains("row_hash"));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn benchmark_follows_the_market_of_the_requested_symbols() {
        let instruments = |pairs: &[(&str, &str)]| -> BTreeMap<String, super::super::krx_tick::KrxInstrument> {
            pairs.iter().map(|(s, m)| (s.to_string(), super::super::krx_tick::KrxInstrument { market: m.to_string(), product: "STOCK".into() })).collect()
        };
        let symbols = |names: &[&str]| names.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let kosdaq = instruments(&[("247540", "KOSDAQ"), ("091990", "KOSDAQ"), ("005930", "KOSPI")]);
        let id = |market, names: &[&str]| ResultBenchmark::for_symbols(market, &symbols(names), &kosdaq);
        assert_eq!(id("us", &["AAPL"]).id, "spx");
        assert_eq!(id("us", &["247540"]).id, "spx", "미장은 종목 시장 조회와 무관하게 S&P 500");
        let all_kosdaq = id("kr", &["247540", "091990"]);
        assert_eq!((all_kosdaq.id, all_kosdaq.label, all_kosdaq.source), ("kosdaq", "KOSDAQ", "candle-store/index/krx/D/301.csv"));
        assert_eq!(id("kr", &["005930"]).id, "kospi");
        assert_eq!(id("kr", &["247540", "005930"]).id, "kospi", "혼합은 KOSPI");
        assert_eq!(id("kr", &["999999"]).id, "kospi", "시장 미확인은 KOSPI");
        assert_eq!(id("kr", &[]).id, "kospi");
    }

    #[test]
    fn kosdaq_benchmark_curve_reads_the_301_index_file() {
        let (root, kospi_path) = crate::benchmark_store::n13_fixture();
        let cache = crate::historical_reader::HistoricalCandleCache::new();
        let data_root = root.to_str().unwrap();
        let kosdaq = ResultBenchmark::for_symbols("kr", &["247540".to_string()], &BTreeMap::from([
            ("247540".to_string(), super::super::krx_tick::KrxInstrument { market: "KOSDAQ".into(), product: "STOCK".into() }),
        ]));
        let path = crate::benchmark_store::csv_path(data_root, "krx", "1d", kosdaq.id).unwrap();
        assert!(path.ends_with("candle-store/index/krx/1d/301.csv") || path.ends_with("301.csv"), "{path:?}");
        assert_ne!(path, kospi_path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&kospi_path, "1704153600,100,100,100,100,10\n1704240000,110,110,110,110,10\n").unwrap();
        std::fs::write(&path, "1704153600,200,200,200,200,10\n1704240000,240,240,240,240,10\n").unwrap();
        let curve = load_benchmark_curve_for(&cache, data_root, &kosdaq, "2024-01-02", "2024-01-03").unwrap().unwrap();
        assert_eq!(curve, BTreeMap::from([("2024-01-02".into(), 0.0), ("2024-01-03".into(), 20.0)]));
        let kospi = ResultBenchmark::for_market("kr");
        let kospi_curve = load_benchmark_curve_for(&cache, data_root, &kospi, "2024-01-02", "2024-01-03").unwrap().unwrap();
        assert_eq!(kospi_curve.get("2024-01-03"), Some(&10.0));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn n13_f3_report_curve_rejects_invalid_day_and_preserves_diagnostic_marker() {
        let (root, path) = crate::benchmark_store::n13_fixture();
        let cache = crate::historical_reader::HistoricalCandleCache::new();
        let data_root = root.to_str().unwrap();
        std::fs::write(&path, "1704153601,100,100,100,100,10\n").unwrap();
        assert!(
            load_benchmark_curve(&cache, data_root, "kr", "2024-01-02", "2024-01-04")
                .unwrap_err()
                .contains("non-midnight daily timestamp")
        );
        let marker = path.with_extension("csv.recovery-conflict");
        std::fs::write(&marker, "conflict").unwrap();
        std::fs::write(
            &path,
            "1704153600,100,100,100,100,10\n1704240000,110,110,110,110,10\n",
        )
        .unwrap();
        let curve = load_benchmark_curve(&cache, data_root, "kr", "2024-01-02", "2024-01-03")
            .unwrap()
            .unwrap();
        assert_eq!(curve, BTreeMap::from([("2024-01-02".into(), 0.0), ("2024-01-03".into(), 10.0)]));
        assert_eq!(std::fs::read(&marker).unwrap(), b"conflict");
        std::fs::write(
            &path,
            "1704153600,100,100,100,100,10\n1704240000,120,120,120,120,10\n",
        )
        .unwrap();
        let corrected = load_benchmark_curve(&cache, data_root, "kr", "2024-01-02", "2024-01-03")
            .unwrap()
            .unwrap();
        assert_eq!(corrected.get("2024-01-03"), Some(&20.0));
        std::fs::write(
            &path,
            "1704153600,1e-300,1e-300,1e-300,1e-300,10\n1704240000,1e308,1e308,1e308,1e308,10\n",
        )
        .unwrap();
        assert!(
            load_benchmark_curve(&cache, data_root, "kr", "2024-01-02", "2024-01-03")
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
            load_benchmark_curve(&cache, data_root, "kr", "2024-01-02", "2024-01-03")
                .unwrap_err()
                .contains("legacy row cannot claim provider proof")
        );
        std::fs::remove_dir_all(root).unwrap();
    }
}
