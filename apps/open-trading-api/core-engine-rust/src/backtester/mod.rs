//! Backtester orchestration types and the intentionally exported engine surface.
//!
//! Blanket unused-import suppression on re-exports is rejected: only names used by
//! the binary or regression tests belong in this private module's public facade.

use std::collections::BTreeMap;

use anyhow::{bail, Result};
use serde::{Deserialize, Serialize};

pub(crate) mod costs;
mod data_loader;
mod engine;
mod historical;
mod job_manager;
pub(crate) mod krx_tick;
mod metrics;
mod portfolio;
mod portfolio_risk;
pub mod dynamic_universe;
pub(crate) mod report;
pub(crate) mod provider_gaps;
mod series_loader;
mod validation;
pub(crate) mod optimization;

#[cfg(test)]
pub(crate) use data_loader::load_candle_map;
pub(crate) use data_loader::load_candle_map_with_cache;
pub(crate) use data_loader::prepare_bar_settlements;
pub use engine::{run, run_with_series};
pub(crate) use historical::{unsupported_reason as historical_unsupported_reason, validate_document as validate_historical_document};
pub use job_manager::{CancelOutcome, JobStore};

/// 여러 종목에 포트폴리오 위험 규칙을 쓰려면 단일 현금 풀이 필요하다는 안내(사용자에게 그대로 보인다).
pub(crate) const PORTFOLIO_RISK_NEEDS_SHARED_CASH: &str = "여러 종목에 최대 동시 보유 종목 수·일/누적 손실 한도·최소 현금 유보·변동성 목표·ATR 위험 사이징을 쓰려면 자본 배분을 '공유 현금'으로 선택해 주세요. 균등 고정은 종목별로 자본을 나눠 쓰므로 이 한도를 지킬 수 없습니다.";

/// 실행 취소로 봉 루프가 중단됐음을 알리는 오류 문자열.
pub(crate) const BACKTEST_CANCELLED: &str = "BACKTEST_CANCELLED";
pub use report::{
    ResultBenchmark, compare, deterministic_factsheet_pdf, load_benchmark_curve_for_interval, BacktestResult,
    GridCandidateSummary, GridSearchSummary,
};
pub use series_loader::{build_graph_series, domestic_auxiliary_timestamps};
#[cfg(test)]
pub use series_loader::required_benchmark_through_ts;
#[cfg(test)]
pub use report::load_benchmark_curve;

/// 곡선 키 삽입 순서(epoch 오름차순)를 그대로 JSON object 로 내보내는 곡선.
/// `serde_json::Map`(BTreeMap)이나 `Value` 를 거치면 키가 사전순으로 뒤집히므로
/// 이 타입은 항상 직접 직렬화해야 한다. 장중 키는 시장 오프셋이 붙은 ISO-8601.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct OrderedCurve(pub Vec<(String, f64)>);

#[allow(dead_code)] // 곡선 소비자 호환 메서드 전부 제공(기존 BTreeMap 시험·후속 소비자)
impl OrderedCurve {
    /// epoch 곡선을 시장 시각 키로 바꾼다. 입력은 epoch 오름차순이다.
    pub fn from_epoch_curve(curve: BTreeMap<i64, f64>, interval: CandleInterval, is_us: bool) -> Self {
        Self(
            curve
                .into_iter()
                .map(|(ts, value)| (metrics::candle_time_key_for_market(ts, interval, is_us), value))
                .collect(),
        )
    }
    pub fn is_empty(&self) -> bool { self.0.is_empty() }
    pub fn len(&self) -> usize { self.0.len() }
    pub fn contains_key(&self, key: &str) -> bool { self.0.iter().any(|(k, _)| k == key) }
    pub fn get(&self, key: &str) -> Option<&f64> { self.0.iter().find(|(k, _)| k == key).map(|(_, v)| v) }
    pub fn iter(&self) -> impl Iterator<Item = (&String, &f64)> { self.0.iter().map(|(k, v)| (k, v)) }
    pub fn keys(&self) -> impl Iterator<Item = &String> { self.0.iter().map(|(k, _)| k) }
    pub fn values(&self) -> impl Iterator<Item = &f64> { self.0.iter().map(|(_, v)| v) }
    pub fn first(&self) -> Option<(&String, &f64)> { self.0.first().map(|(k, v)| (k, v)) }
    pub fn last(&self) -> Option<(&String, &f64)> { self.0.last().map(|(k, v)| (k, v)) }
}

impl Serialize for OrderedCurve {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        let mut map = serializer.serialize_map(Some(self.0.len()))?;
        for (key, value) in &self.0 {
            map.serialize_entry(key, value)?;
        }
        map.end()
    }
}

impl<'de> Deserialize<'de> for OrderedCurve {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Visitor;
        impl<'de> serde::de::Visitor<'de> for Visitor {
            type Value = OrderedCurve;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("a JSON object of curve key to equity")
            }
            fn visit_map<A: serde::de::MapAccess<'de>>(self, mut map: A) -> Result<OrderedCurve, A::Error> {
                let mut out = Vec::with_capacity(map.size_hint().unwrap_or(0));
                while let Some((key, value)) = map.next_entry::<String, f64>()? {
                    out.push((key, value));
                }
                Ok(OrderedCurve(out))
            }
        }
        deserializer.deserialize_map(Visitor)
    }
}

/// Calculation availability of a provider date label, independent of calendar proof.
/// W/M/Y become visible at the last date's daily clock, including weekends.
pub(crate) fn period_available_at(ts: i64, timeframe: &str, is_us: bool) -> Result<i64, String> {
    use chrono::{Datelike, Duration, TimeZone};
    let date = chrono::DateTime::from_timestamp(ts, 0)
        .ok_or("invalid period timestamp")?.date_naive();
    let last = match timeframe {
        "W" | "1w" => date + Duration::days(6 - i64::from(date.weekday().num_days_from_monday())),
        "M" | "1mo" => chrono::NaiveDate::from_ymd_opt(date.year(), date.month(), 1)
            .and_then(|d| d.checked_add_months(chrono::Months::new(1)))
            .and_then(|d| d.pred_opt()).ok_or("period overflow")?,
        "Y" | "1y" => chrono::NaiveDate::from_ymd_opt(date.year(), 12, 31).ok_or("period overflow")?,
        "D" | "1d" => date,
        _ => return Ok(ts),
    };
    if is_us {
        chrono_tz::America::New_York.from_local_datetime(&last.and_hms_opt(16, 0, 0).unwrap())
            .single().map(|at| at.timestamp()).ok_or("invalid US period clock".into())
    } else {
        Ok(last.and_hms_opt(16, 0, 0).unwrap().and_utc().timestamp())
    }
}

/// Same symbol grammar as LEAN's is_equity_series_target; reserved graph aliases
/// keep their self/index interpretation before equity storage is selected.
pub(crate) fn is_equity_series_target(target: &str, market: &str) -> bool {
    if target == "self" || crate::series_fetch::index_target_spec(target).is_some() {
        return false;
    }
    match market {
        "kr" | "krx" => target.len() == 6 && target.bytes().all(|b| b.is_ascii_digit()),
        "us" => target.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
            && target.split(['.', '-']).all(|part| !part.is_empty()
                && part.bytes().all(|b| b.is_ascii_alphanumeric())),
        _ => false,
    }
}

pub(crate) fn validate_series_targets(
    plan: &crate::graph_runtime::model::RuntimeGraphPlan,
    base_timeframe: &str,
    market: &str,
) -> Result<(), String> {
    for series in crate::graph_runtime::model::collect_indicator_series_refs(plan, base_timeframe) {
        if series.target != "self"
            && crate::series_fetch::index_target_spec(&series.target).is_none()
            && !is_equity_series_target(&series.target, market)
        {
            return Err(format!("SERIES_TARGET_UNSUPPORTED: series_target={}", series.target));
        }
    }
    Ok(())
}

#[derive(Debug, Clone, Default)]
pub struct RunRequest {
    pub provider_gap_context: Option<std::sync::Arc<provider_gaps::GapContext>>,
    pub krx_instruments: BTreeMap<String, krx_tick::KrxInstrument>,
    /// Bar label → calculation instant from the non-calendar replay clock.
    pub bar_settlements: BTreeMap<i64, i64>,
    pub strategy_id: String,
    pub strategy_name: String,
    pub symbols: Vec<String>,
    pub start_date: String,
    pub end_date: String,
    pub interval: String,
    /// kr(default) | us. This axis is independent of benchmark usage.
    pub market: String,
    /// Comparison index: kospi|kospi200|kosdaq (KR), spx|comp (US). `None` = auto.
    pub benchmark_target: Option<String>,
    /// KR: J/NX/UN, US: daytime/premarket/regular/after.
    pub session: Option<String>,
    /// Trading venue for historical bars: krx(default) | nxt | unified.
    pub venue: Option<String>,
    pub initial_capital: f64,
    pub commission_rate: f64,
    pub tax_rate: f64,
    pub slippage: f64,
    /// HTTP 요청에서 비용 기본표로 해석한 비용. `Some` 이면 수수료는 종목별
    /// `commission_rates`, 매도세는 체결일 기간표, 미장은 SEC·TAF 를 더한다(위
    /// `commission_rate`·`tax_rate` 무시, `slippage` 는 같은 값). `None` 은 직접 만든
    /// 시험 요청(위 세 값을 그대로).
    pub costs: Option<costs::ResolvedCosts>,
    /// OOS tail fraction (0.05..=0.90). Absent keeps the legacy single-window report.
    pub oos_fraction: Option<f64>,
    /// Deterministic realised-trade bootstrap count. Zero disables it.
    pub bootstrap_samples: u32,
    pub validation_seed: u64,
    /// Equity fraction treated as ruin in bootstrap paths (default 0.5).
    pub ruin_fraction: f64,
    /// Cap each simulated fill to this fraction of that candle's volume.
    pub max_volume_participation_pct: Option<f64>,
    /// Explicit broker/fee schedule label carried into the result. Numeric rates
    /// above remain the calculation source of truth.
    pub fee_schedule: Option<String>,
    /// candle_close (default) | order_book. The latter requires a timestamped
    /// snapshot for every fill; missing depth means no fill, never fallback.
    pub fill_model: String,
    pub book_snapshots: BTreeMap<String, BTreeMap<String, HistoricalBookSnapshot>>,
    /// equal_static (independent capital sleeves) | equal_rebalance | shared_cash
    /// (one shared cash pool, no rebalancing — the only mode that can enforce portfolio risk limits).
    pub portfolio_allocation: String,
    pub rebalance_every_bars: Option<usize>,
    /// BT #82-B: when set, `symbols` is the candidate pool and the held universe
    /// is re-screened point-in-time on the configured schedule.
    pub dynamic_universe: Option<dynamic_universe::DynamicUniverseConfig>,
    pub dynamic_membership: Option<dynamic_universe::MembershipHandle>,
    /// off | warn | strict. Evidence is resolved once before the async job is
    /// queued so the result preserves the exact lifecycle decision it ran with.
    pub membership_mode: String,
    pub membership_evidence: Vec<crate::master::PointInTimeMembershipEvidence>,
    /// Point-in-time feature observations keyed by symbol. A value is visible to
    /// replay only at/after `available_at`; `published_at` is provenance, not the
    /// admission clock. This prevents revised fundamentals/news from leaking
    /// backwards into older bars.
    pub feature_observations: BTreeMap<String, Vec<HistoricalFeatureObservation>>,
    /// 작업 저장소가 소유하는 실행 취소 플래그. 봉 루프가 매 봉마다 읽는다.
    pub cancel_token: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct HistoricalFeatureObservation {
    pub field: String,
    pub value: f64,
    pub source: String,
    pub published_at: i64,
    pub available_at: i64,
}

pub(crate) fn point_in_time_features(
    rows: &[HistoricalFeatureObservation],
    evaluation_ts: i64,
) -> BTreeMap<String, f64> {
    let mut admitted = BTreeMap::<String, (i64, f64)>::new();
    for row in rows {
        if row.field.trim().is_empty()
            || row.source.trim().is_empty()
            || !row.value.is_finite()
            || row.published_at <= 0
            || row.available_at < row.published_at
            || row.available_at > evaluation_ts
        {
            continue;
        }
        let key = row.field.trim().to_ascii_lowercase();
        let replace = admitted
            .get(&key)
            .map(|(available_at, _)| row.available_at > *available_at)
            .unwrap_or(true);
        if replace {
            admitted.insert(key, (row.available_at, row.value));
        }
    }
    admitted
        .into_iter()
        .map(|(field, (_, value))| (field, value))
        .collect()
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct HistoricalBookSnapshot {
    #[serde(default)]
    pub bids: Vec<HistoricalBookLevel>,
    #[serde(default)]
    pub asks: Vec<HistoricalBookLevel>,
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub observed_at: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct HistoricalBookLevel {
    pub price: f64,
    pub quantity: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CandleInterval {
    Daily,
    Weekly,
    Monthly,
    Yearly,
    Minute(u32),
}

impl CandleInterval {
    pub fn parse(raw: &str) -> Result<Self> {
        let normalized = raw.trim().to_ascii_lowercase();
        match normalized.as_str() {
            "" | "1d" | "d" | "day" | "daily" => Ok(Self::Daily),
            "1w" | "w" | "week" | "weekly" => Ok(Self::Weekly),
            "1mo" | "month" | "monthly" => Ok(Self::Monthly),
            "1y" | "year" | "yearly" => Ok(Self::Yearly),
            "1m" => Ok(Self::Minute(1)),
            "3m" => Ok(Self::Minute(3)),
            "5m" => Ok(Self::Minute(5)),
            "10m" => Ok(Self::Minute(10)),
            "15m" => Ok(Self::Minute(15)),
            "30m" => Ok(Self::Minute(30)),
            "60m" | "1h" => Ok(Self::Minute(60)),
            "120m" => Ok(Self::Minute(120)),
            "240m" => Ok(Self::Minute(240)),
            _ => bail!("unsupported backtest interval: {raw}"),
        }
    }

    pub fn cache_label(self) -> String {
        match self {
            Self::Daily => "daily".to_string(),
            Self::Weekly => "weekly".to_string(),
            Self::Monthly => "monthly".to_string(),
            Self::Yearly => "yearly".to_string(),
            Self::Minute(minutes) => format!("{minutes}m"),
        }
    }

    /// 연환산 기간 수. 분봉은 실제 곡선에 적재되는 일일 봉 스트림의 거래 분 수
    /// (`RunRequest::stream_minutes_per_day`)를 봉 길이로 나눠 252 거래일에 곱한다.
    pub fn periods_per_year(self, stream_minutes_per_day: f64) -> f64 {
        match self {
            Self::Daily => 252.0,
            Self::Weekly => 52.0,
            Self::Monthly => 12.0,
            Self::Yearly => 1.0,
            Self::Minute(minutes) => 252.0 * (stream_minutes_per_day / minutes as f64),
        }
    }

    pub fn is_intraday(self) -> bool {
        matches!(self, Self::Minute(_))
    }

    pub fn supports_benchmark(self) -> bool {
        matches!(self, Self::Daily | Self::Minute(1 | 3 | 5 | 10 | 15 | 30 | 60 | 120 | 240))
    }
}

impl RunRequest {
    pub fn candle_interval(&self) -> Result<CandleInterval> {
        CandleInterval::parse(&self.interval)
    }

    /// Normalized venue (krx|nxt|unified, default krx).
    pub fn venue_label(&self) -> String {
        crate::candle_store::normalize_venue(self.venue.as_deref().unwrap_or("krx")).to_string()
    }

    pub fn market_label(&self) -> &str {
        if self.market.eq_ignore_ascii_case("us") {
            "us"
        } else {
            "kr"
        }
    }

    pub fn is_us(&self) -> bool {
        self.market_label() == "us"
    }

    /// 이 종목의 수수료율(매수·매도). 비용표가 요청 종목을 덮지 않으면 오류.
    pub fn commission_rate_for(&self, symbol: &str) -> Result<f64, String> {
        match &self.costs {
            Some(costs) => costs
                .commission_rates
                .get(symbol)
                .copied()
                .ok_or_else(|| format!("COMMISSION_RATE_UNAVAILABLE: {symbol}")),
            None => Ok(self.commission_rate),
        }
    }

    /// 이 종목·체결일 매도의 세금·규제 비용(원장 단위): 국장은 증권거래세·농특세
    /// 각각 절사, 미장은 SEC + TAF(센트 올림). 기간표를 벗어나면 오류.
    pub fn sell_charge_units(&self, symbol: &str, trading_date: &str, gross_units: i64, quantity: i64, scale: i64) -> Result<i64, String> {
        match &self.costs {
            Some(costs) if costs.us_sell_fees.is_some() => costs.us_sell_fee_units(symbol, trading_date, gross_units, quantity, scale),
            Some(costs) => {
                let (securities, rural) = costs.sell_taxes(symbol, trading_date)?;
                Ok(portfolio::ledger_charge(gross_units, securities) + portfolio::ledger_charge(gross_units, rural))
            }
            None => Ok(portfolio::ledger_charge(gross_units, self.tax_rate)),
        }
    }

    /// The legacy US session field carries the order window, separate from minute input.
    pub fn order_window(&self) -> Option<&'static str> {
        crate::us_session::parse_session_token(self.session.as_deref())
            .filter(|value| *value != crate::us_session::CLOSED)
    }

    /// US minute input mode (D528). A `daytime` order window feeds the 주간거래 bars
    /// into the indicators too; every other window keeps pre/regular/after only.
    pub fn us_minute_input_mode(&self) -> &'static str {
        if self.order_window() == Some(crate::us_session::DAYTIME) {
            "chronological_with_daytime"
        } else {
            "chronological_pre_reg_after"
        }
    }

    /// 하루에 곡선으로 흘러드는 분봉 스트림의 거래 분 수(연환산 기준).
    /// KR `J` 390, KR `NX`/`UN` 720, US 장전·정규·장후 960, US 주간거래 포함 1440.
    pub fn stream_minutes_per_day(&self) -> f64 {
        if self.is_us() {
            if self.us_minute_input_mode() == "chronological_with_daytime" {
                1440.0
            } else {
                960.0
            }
        } else if self.venue_label() == "krx" {
            390.0
        } else {
            720.0
        }
    }

    pub fn session_label(&self) -> String {
        if self.is_us() {
            self.order_window()
                .unwrap_or(crate::us_session::REGULAR)
                .to_string()
        } else {
            match self.venue_label().as_str() {
                "nxt" => "NX",
                "unified" => "UN",
                _ => "J",
            }
            .to_string()
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, HashMap};

    use super::*;
    use crate::candle::Candle;
    use crate::dsl::{Condition, Expr, Logic, Operand, RelOp};
    use crate::graph_runtime::model::{build_plan, RuntimeGraphEdge, RuntimeGraphNode};
    use serde_json::{Map, Value};

    fn day_ts(year: i32, month: u32, day: u32) -> i64 {
        chrono::NaiveDate::from_ymd_opt(year, month, day)
            .and_then(|date| date.and_hms_opt(0, 0, 0))
            .map(|datetime| datetime.and_utc().timestamp())
            .unwrap()
    }

    #[test]
    fn runs_simple_backtest() {
        let buy = Condition {
            logic: Logic::And,
            exprs: vec![Expr {
                compare_scalar: None, compare_operation: None, candle_offset_bars: 0,
                left: Operand::Var("close".to_string()),
                op: RelOp::Gt,
                right: Operand::Number(0.0),
            }],
        };
        let candles = vec![
            Candle::new(1782864000, 10.0, 10.0, 10.0, 10.0, 100.0),
            Candle::new(1782864060, 11.0, 11.0, 11.0, 11.0, 100.0),
        ];
        let mut map = HashMap::new();
        map.insert("005930".to_string(), candles);
        let req = RunRequest {
            krx_instruments: crate::backtester::krx_tick::fixture_instruments(),
            strategy_id: "test".to_string(),
            strategy_name: "한글 전략 삼성전자 AAPL 005930 (수익률 12.34%) \\ 검증".to_string(),
            symbols: vec!["005930".to_string()],
            start_date: "2026-07-01".to_string(),
            end_date: "2026-07-02".to_string(),
            interval: "1d".to_string(),
            venue: None,
            initial_capital: 100_000.0,
            commission_rate: 0.0,
            tax_rate: 0.0,
            slippage: 0.0,
            ..RunRequest::default()
        };

        let result = run(&req, &map, Some(&buy), None, None, None).unwrap();
        assert!(result.final_capital >= req.initial_capital);
        assert_eq!(result.strategy_name, req.strategy_name);
        assert!(!result.equity_curve.is_empty());
        let pdf = deterministic_factsheet_pdf(&result);
        assert!(pdf.starts_with(b"%PDF-1.4"));
        let pdf_text = String::from_utf8_lossy(&pdf);
        let cmap = pdf_text.split_once("begincmap\n").unwrap().1.split_once("endcmap").unwrap().0;
        assert!(cmap.contains("> <D55C>\n") && !cmap.contains("> <003F>\n"));
        assert_eq!(pdf, deterministic_factsheet_pdf(&result));
        // Optional evidence export; normal unit tests do not write artifacts.
        if let Some(dir) = std::env::var_os("QA_B_PDF_ARTIFACT_DIR") {
            let dir = std::path::PathBuf::from(dir);
            std::fs::write(dir.join("mixed-first.pdf"), &pdf).unwrap();
            std::fs::write(dir.join("mixed-second.pdf"), deterministic_factsheet_pdf(&result)).unwrap();
            std::fs::write(dir.join("mixed-result.json"), serde_json::to_vec_pretty(&result).unwrap()).unwrap();
        }
        let mut right = result.clone();
        right.run_id = "right".to_string();
        right.strategy_name = "other".to_string();
        assert!(compare(&result, &right).is_ok());
        right.assumptions.slippage = 0.123;
        assert!(compare(&result, &right).unwrap_err().contains("실행 조건이 달라 비교할 수 없습니다."));
    }

    #[test]
    fn job_store_persists_completed_result() {
        let buy = Condition {
            logic: Logic::And,
            exprs: vec![Expr {
                compare_scalar: None, compare_operation: None, candle_offset_bars: 0,
                left: Operand::Var("close".to_string()),
                op: RelOp::Gt,
                right: Operand::Number(0.0),
            }],
        };
        let candles = vec![
            Candle::new(1782864000, 10.0, 10.0, 10.0, 10.0, 100.0),
            Candle::new(1782864060, 11.0, 11.0, 11.0, 11.0, 100.0),
        ];
        let mut map = HashMap::new();
        map.insert("005930".to_string(), candles);
        let req = RunRequest {
            krx_instruments: crate::backtester::krx_tick::fixture_instruments(),
            strategy_id: "test".to_string(),
            strategy_name: "test".to_string(),
            symbols: vec!["005930".to_string()],
            start_date: "2026-07-01".to_string(),
            end_date: "2026-07-02".to_string(),
            interval: "1d".to_string(),
            venue: None,
            initial_capital: 100_000.0,
            commission_rate: 0.0,
            tax_rate: 0.0,
            slippage: 0.0,
            ..RunRequest::default()
        };

        let mut result = run(&req, &map, Some(&buy), None, None, None).unwrap();
        let store = JobStore::new();
        let pending = serde_json::to_value(store.submit(&req, "job-1")).unwrap();
        assert!(pending.get("data_warnings_count").is_none());
        assert!(pending.get("membership_ledger_unavailable").is_none());
        store.mark_running("job-1", "fetching candles");
        result.data_warnings = vec!["구성 이력 읽기 실패".into(), "가격 급변".into()];
        result.membership_evidence = vec![crate::master::PointInTimeMembershipEvidence {
            symbol: "005930".into(),
            status: "ledger_unavailable".into(),
            reason: "구성 이력 읽기 실패".into(),
            requested_start: req.start_date.clone(),
            requested_end: req.end_date.clone(),
            generation: None,
            source: None,
            first_observed_date: None,
            last_observed_date: None,
            terminal_position_policy: None,
        }];
        store.save_result("job-1", &result);

        let listed = store.list();
        assert_eq!(listed.len(), 1);
        let status = store.status("job-1").expect("status");
        assert_eq!(status.state, "completed");
        assert!(status.result_available);
        assert!(status.error.is_none());
        let listed_json = serde_json::to_value(&listed[0]).unwrap();
        assert_eq!(listed_json["data_warnings_count"], 2);
        assert_eq!(listed_json["membership_ledger_unavailable"], true);
        assert!(store.result("job-1").is_some());
        assert!(store.remove("job-1"));

        result.data_warnings.clear();
        store.save_result("unsubmitted", &result);
        let ledger_only = serde_json::to_value(&store.list()[0]).unwrap();
        assert!(ledger_only.get("data_warnings_count").is_none());
        assert_eq!(ledger_only["membership_ledger_unavailable"], true);

        result.membership_evidence.clear();
        store.save_result("unsubmitted", &result);
        let clean = serde_json::to_value(&store.list()[0]).unwrap();
        assert!(clean.get("data_warnings_count").is_none());
        assert!(clean.get("membership_ledger_unavailable").is_none());
    }

    #[test]
    #[ignore = "explicit local snapshot and artifact directory required; no collection or service calls"]
    fn us_benchmark_local_snapshot_result() {
        let data_root = std::env::var("BT_US_BENCHMARK_DATA_ROOT").expect("local snapshot");
        let output = std::env::var("BT_US_BENCHMARK_RESULT").expect("local artifact");
        let cache = crate::historical_reader::HistoricalCandleCache::new();
        let curve = load_benchmark_curve(&cache, &data_root, "us", "2026-10-01", "2026-10-30").unwrap().unwrap();
        assert_eq!(curve.len(), 22);
        let candles = curve.keys().enumerate().map(|(i, label)| {
            let ts = chrono::NaiveDate::parse_from_str(label, "%Y-%m-%d").unwrap().and_hms_opt(0,0,0).unwrap().and_utc().timestamp();
            let price = 200.0 + i as f64;
            Candle::new(ts, price, price, price, price, 10000.0)
        }).collect();
        let req = RunRequest {
            strategy_name: "미장 기준 곡선 로컬 검증 (종목 시세는 합성)".into(),
            symbols: vec!["AAPL".into()], market: "us".into(), session: Some("regular".into()),
            start_date: "2026-10-01".into(), end_date: "2026-10-30".into(), interval: "1d".into(),
            initial_capital: 10000.0, commission_rate: 0.0, tax_rate: 0.0, slippage: 0.0,
            ..Default::default()
        };
        let buy = Condition { logic: Logic::And, exprs: vec![Expr {
            compare_scalar: None, compare_operation: None, candle_offset_bars: 0,
            left: Operand::Var("close".into()), op: RelOp::Gt, right: Operand::Number(0.0),
        }] };
        let result = run(&req, &HashMap::from([("AAPL".into(), candles)]), Some(&buy), None, None, Some(&curve)).unwrap();
        let identity = result.benchmark.as_ref().unwrap();
        assert_eq!((identity.market, identity.id, identity.currency, identity.session), ("us", "spx", "USD", "regular"));
        assert_eq!(result.benchmark_curve.as_ref().unwrap(), &curve);
        std::fs::write(output, serde_json::to_vec_pretty(&result).unwrap()).unwrap();
    }

    #[test]
    fn loads_benchmark_curve_from_csv() {
        let cache = crate::historical_reader::HistoricalCandleCache::new();
        let base_dir = crate::test_temp::TestTempDir::new("open-trading-api-benchmark");
        let base = base_dir.to_path_buf();
        let dir = base.join("candle-store/index/krx/D");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::create_dir_all(base.join("shared/market-calendar")).unwrap();
        std::fs::write(
            base.join("shared/market-calendar/market-ledger.json"),
            "authority",
        )
        .unwrap();
        let csv_path = dir.join("001.csv");
        std::fs::write(
            &csv_path,
            "1704153600,100,100,100,100,10\n1704240000,110,110,110,110,10\n1704326400,120,120,120,120,10\n",
        )
        .unwrap();

        let curve =
            load_benchmark_curve(&cache, base.to_str().unwrap(), "kr", "2024-01-02", "2024-01-04")
                .expect("canonical benchmark")
                .expect("benchmark curve");
        assert_eq!(curve.get("2024-01-02"), Some(&0.0));
        assert_eq!(curve.get("2024-01-04"), Some(&20.0));

        std::fs::write(&csv_path, "1704153600,100,100,100,100,10\nbad,row\n").unwrap();
        assert!(
            load_benchmark_curve(&cache, base.to_str().unwrap(), "kr", "2024-01-02", "2024-01-04")
                .unwrap_err()
                .contains("invalid candle-store row")
        );

        let _ = std::fs::remove_dir_all(base);
    }

    /// 비용 기본표 반례: 국장 ETF 매도에는 거래세가 없고, 미장 매도에는 국장
    /// 매도세 대신 SEC·TAF(센트 올림)만 붙는다. 슬리피지는 입력이 없으면 0.
    #[test]
    fn resolved_costs_skip_etf_tax_and_charge_us_sec_only() {
        let rule = |op: RelOp, value: f64| Condition {
            logic: Logic::And,
            exprs: vec![Expr {
                compare_scalar: None, compare_operation: None, candle_offset_bars: 0,
                left: Operand::Var("close".to_string()),
                op,
                right: Operand::Number(value),
            }],
        };
        let run_case = |symbol: &str, market: &str, prices: [f64; 2], capital: f64, instruments| {
            let symbols = vec![symbol.to_string()];
            let inputs = costs::CostInputs { broker: Some("kiwoom".into()), ..costs::CostInputs::default() };
            let catalog = BTreeMap::from([("AAPL".to_string(), costs::UsCatalogRow { security_type: "2".into(), classification: String::new() })]);
            let costs = costs::resolve(market == "us", "krx", &symbols, &instruments, &catalog, "2026-09-01", "2026-09-02", &inputs).unwrap();
            let candles = vec![
                Candle::new(day_ts(2026, 9, 1), prices[0], prices[0], prices[0], prices[0], 1e6),
                Candle::new(day_ts(2026, 9, 2), prices[1], prices[1], prices[1], prices[1], 1e6),
            ];
            let req = RunRequest {
                krx_instruments: instruments,
                strategy_id: "cost".into(),
                strategy_name: "cost".into(),
                symbols,
                start_date: "2026-09-01".into(),
                end_date: "2026-09-02".into(),
                interval: "1d".into(),
                market: market.into(),
                initial_capital: capital,
                slippage: costs.slippage,
                costs: Some(costs),
                ..RunRequest::default()
            };
            let map = HashMap::from([(symbol.to_string(), candles)]);
            run(&req, &map, Some(&rule(RelOp::Lt, prices[1])), Some(&rule(RelOp::Gt, prices[0])), None, None).unwrap()
        };
        let etf = BTreeMap::from([("069500".to_string(), krx_tick::KrxInstrument { market: "KOSPI".into(), product: "ETF".into() })]);
        let result = run_case("069500", "kr", [10_000.0, 11_000.0], 1_000_000.0, etf);
        // 99주: 매수 990,000 + 수수료 148, 매도 1,089,000 − 수수료 163 − 거래세 0.
        assert_eq!(result.trades.len(), 2);
        assert_eq!(result.final_capital, 1_000_000.0 - 990_148.0 + 1_088_837.0);
        assert_eq!(result.assumptions.commission_rates["069500"], 0.00015);
        assert_eq!(result.assumptions.sell_tax_schedule["069500"][0].securities_tax, 0.0);
        assert_eq!(result.assumptions.slippage, 0.0);

        let result = run_case("AAPL", "us", [100.0, 110.0], 10_000.0, BTreeMap::new());
        // 99주: 매수 9,900 + 24.75, 매도 10,890 − 27.225 − SEC 0.23(0.224334 올림)
        // − TAF 0.02(99×0.000195=0.019305 올림).
        assert_eq!(result.trades.len(), 2);
        let expected = 10_000.0 - 9_924.75 + (10_890.0 - 27.225 - 0.23 - 0.02);
        assert!((result.final_capital - expected).abs() < 0.006, "{}", result.final_capital);
        assert_eq!(result.assumptions.us_sell_fees.as_ref().unwrap().sec[0].rate, 0.0000206);
        assert_eq!(result.assumptions.tax_rate, None);
    }

    /// 기간 종료 시 잔여 포지션은 청산하지 않는다 — LEAN 과 같은 정의다.
    /// 평가금액으로만 반영되므로 매도 거래도, 거래세도 생기지 않는다.
    #[test]
    fn open_position_at_end_is_valued_not_liquidated() {
        let buy = Condition {
            logic: Logic::And,
            exprs: vec![Expr {
                compare_scalar: None, compare_operation: None, candle_offset_bars: 0,
                left: Operand::Var("close".to_string()),
                op: RelOp::Gt,
                right: Operand::Number(0.0),
            }],
        };
        let candles = vec![
            Candle::new(day_ts(2024, 1, 2), 10.0, 10.0, 10.0, 10.0, 100.0),
            Candle::new(day_ts(2024, 1, 3), 11.0, 11.0, 11.0, 11.0, 100.0),
        ];
        let mut map = HashMap::new();
        map.insert("005930".to_string(), candles);
        let req = RunRequest {
            krx_instruments: crate::backtester::krx_tick::fixture_instruments(),
            strategy_id: "test".to_string(),
            strategy_name: "test".to_string(),
            symbols: vec!["005930".to_string()],
            start_date: "2024-01-02".to_string(),
            end_date: "2024-01-03".to_string(),
            interval: "1d".to_string(),
            venue: None,
            initial_capital: 100.0,
            commission_rate: 0.10,
            tax_rate: 0.0,
            slippage: 0.0,
            ..RunRequest::default()
        };

        let result = run(&req, &map, Some(&buy), None, None, None).unwrap();
        // 자본 100, 종가 10, 수수료 10% → 단가 11 → 9주 매수(총 99), 현금 1.
        // 다음날 종가 11 → 평가 1 + 9×11 = 100.
        assert_eq!(result.final_capital, 100.0);
        // 매수 한 건뿐 — 일어나지 않은 청산을 거래로 남기지 않는다.
        assert_eq!(result.trades_count, 1);
        assert_eq!(result.trades[0].direction, "Buy");
    }

    #[test]
    fn official_terminal_membership_liquidates_and_ignores_later_stale_rows() {
        let buy = Condition {
            logic: Logic::And,
            exprs: vec![Expr {
                compare_scalar: None, compare_operation: None, candle_offset_bars: 0,
                left: Operand::Var("close".to_string()),
                op: RelOp::Gt,
                right: Operand::Number(0.0),
            }],
        };
        let candles = vec![
            Candle::new(day_ts(2024, 1, 2), 10.0, 10.0, 10.0, 10.0, 100.0),
            Candle::new(day_ts(2024, 1, 3), 11.0, 11.0, 11.0, 11.0, 100.0),
            // A stale local row after official membership ended must not revive
            // the position or create another entry.
            Candle::new(day_ts(2024, 1, 4), 99.0, 99.0, 99.0, 99.0, 100.0),
        ];
        let mut map = HashMap::new();
        map.insert("OLD".to_string(), candles);
        let req = RunRequest {
            krx_instruments: crate::backtester::krx_tick::fixture_instruments(),
            strategy_id: "terminal".to_string(),
            strategy_name: "terminal".to_string(),
            symbols: vec!["OLD".to_string()],
            start_date: "2024-01-02".to_string(),
            end_date: "2024-01-04".to_string(),
            interval: "1d".to_string(),
            initial_capital: 100.0,
            membership_mode: "strict".to_string(),
            membership_evidence: vec![crate::master::PointInTimeMembershipEvidence {
                symbol: "OLD".to_string(),
                status: "verified_terminal".to_string(),
                reason: "fixture".to_string(),
                generation: None,
                requested_start: "2024-01-02".to_string(),
                requested_end: "2024-01-04".to_string(),
                source: Some("fixture".to_string()),
                first_observed_date: Some("20240102".to_string()),
                last_observed_date: Some("20240103".to_string()),
                terminal_position_policy: Some("liquidate_at_last_observed_close".to_string()),
            }],
            ..RunRequest::default()
        };
        let result = run(&req, &map, Some(&buy), None, None, None).unwrap();
        assert_eq!(result.trades.len(), 2);
        assert_eq!(result.trades[0].direction, "Buy");
        assert_eq!(result.trades[1].direction, "Sell");
        assert!(result.trades[1].time.starts_with("2024-01-03"));
        assert!(!result.equity_curve.contains_key("2024-01-04"));
        assert!(result
            .data_warnings
            .iter()
            .any(|warning| warning.contains("마지막 관측 종가")));
    }

    #[test]
    fn missing_symbol_keeps_uninvested_allocation_in_curve() {
        let buy = Condition {
            logic: Logic::And,
            exprs: vec![Expr {
                compare_scalar: None, compare_operation: None, candle_offset_bars: 0,
                left: Operand::Var("close".to_string()),
                op: RelOp::Gt,
                right: Operand::Number(0.0),
            }],
        };
        let candles = vec![
            Candle::new(day_ts(2024, 1, 2), 10.0, 10.0, 10.0, 10.0, 100.0),
            Candle::new(day_ts(2024, 1, 3), 10.0, 10.0, 10.0, 10.0, 100.0),
        ];
        let mut map = HashMap::new();
        map.insert("005930".to_string(), candles);
        let req = RunRequest {
            krx_instruments: crate::backtester::krx_tick::fixture_instruments(),
            strategy_id: "test".to_string(),
            strategy_name: "test".to_string(),
            symbols: vec!["005930".to_string(), "000660".to_string()],
            start_date: "2024-01-02".to_string(),
            end_date: "2024-01-03".to_string(),
            interval: "1d".to_string(),
            venue: None,
            initial_capital: 100.0,
            commission_rate: 0.0,
            tax_rate: 0.0,
            slippage: 0.0,
            ..RunRequest::default()
        };

        let result = run(&req, &map, Some(&buy), None, None, None).unwrap();
        assert_eq!(result.final_capital, 100.0);
        assert_eq!(result.equity_curve.get("2024-01-02"), Some(&100.0));
        assert_eq!(result.equity_curve.get("2024-01-03"), Some(&100.0));
    }

    #[test]
    fn aggregate_curve_carries_forward_other_symbol_equity_on_missing_dates() {
        let candles_a = vec![
            Candle::new(day_ts(2024, 1, 1), 10.0, 10.0, 10.0, 10.0, 100.0),
            Candle::new(day_ts(2024, 1, 3), 10.0, 10.0, 10.0, 10.0, 100.0),
        ];
        let candles_b = vec![
            Candle::new(day_ts(2024, 1, 2), 10.0, 10.0, 10.0, 10.0, 100.0),
            Candle::new(day_ts(2024, 1, 3), 10.0, 10.0, 10.0, 10.0, 100.0),
        ];
        let mut map = HashMap::new();
        map.insert("005930".to_string(), candles_a);
        map.insert("000660".to_string(), candles_b);
        let req = RunRequest {
            krx_instruments: crate::backtester::krx_tick::fixture_instruments(),
            strategy_id: "test".to_string(),
            strategy_name: "test".to_string(),
            symbols: vec!["005930".to_string(), "000660".to_string()],
            start_date: "2024-01-01".to_string(),
            end_date: "2024-01-03".to_string(),
            interval: "1d".to_string(),
            venue: None,
            initial_capital: 100.0,
            commission_rate: 0.0,
            tax_rate: 0.0,
            slippage: 0.0,
            ..RunRequest::default()
        };

        let result = run(&req, &map, None, None, None, None).unwrap();
        assert_eq!(result.equity_curve.get("2024-01-01"), Some(&100.0));
        assert_eq!(result.equity_curve.get("2024-01-02"), Some(&100.0));
        assert_eq!(result.equity_curve.get("2024-01-03"), Some(&100.0));
    }

    #[test]
    fn graph_backtest_replays_pullback_exit_and_reentry_loop() {
        let nodes = vec![
            RuntimeGraphNode {
                id: "trigger".to_string(),
                kind: "trigger".to_string(),
                title: "bar_close".to_string(),
                data: Map::from_iter([(
                    "trigger".to_string(),
                    Value::String("bar_close".to_string()),
                )]),
            },
            RuntimeGraphNode {
                id: "entry_gate".to_string(),
                kind: "condition".to_string(),
                title: "entry gate".to_string(),
                data: Map::from_iter([
                    ("mode".to_string(), Value::String("expression".to_string())),
                    (
                        "expression".to_string(),
                        Value::String(
                            r#"state.position_state == "flat" || (state.position_state == "waiting_rebound" && close >= state.last_exit_price * (1 + $rebound_pct / 100))"#.to_string(),
                        ),
                    ),
                ]),
            },
            RuntimeGraphNode {
                id: "entry_group".to_string(),
                kind: "condition".to_string(),
                title: "entry".to_string(),
                data: Map::from_iter([
                    ("mode".to_string(), Value::String("logic_group".to_string())),
                    ("logic".to_string(), Value::String("AND".to_string())),
                ]),
            },
            RuntimeGraphNode {
                id: "buy".to_string(),
                kind: "action".to_string(),
                title: "buy".to_string(),
                data: Map::from_iter([(
                    "action".to_string(),
                    Value::String("buy".to_string()),
                )]),
            },
            RuntimeGraphNode {
                id: "set_long".to_string(),
                kind: "state".to_string(),
                title: "set long".to_string(),
                data: Map::from_iter([
                    (
                        "variable".to_string(),
                        Value::String("position_state".to_string()),
                    ),
                    (
                        "state_action".to_string(),
                        Value::String("write".to_string()),
                    ),
                    (
                        "write_expression".to_string(),
                        Value::String(r#""long""#.to_string()),
                    ),
                ]),
            },
            RuntimeGraphNode {
                id: "exit_gate".to_string(),
                kind: "condition".to_string(),
                title: "exit gate".to_string(),
                data: Map::from_iter([
                    ("mode".to_string(), Value::String("expression".to_string())),
                    (
                        "expression".to_string(),
                        Value::String(
                            "state.position_state == \"long\" && close <= state.highest_since_entry * (1 - $pullback_pct / 100)"
                                .to_string(),
                        ),
                    ),
                ]),
            },
            RuntimeGraphNode {
                id: "exit_group".to_string(),
                kind: "condition".to_string(),
                title: "exit".to_string(),
                data: Map::from_iter([
                    ("mode".to_string(), Value::String("logic_group".to_string())),
                    ("logic".to_string(), Value::String("AND".to_string())),
                ]),
            },
            RuntimeGraphNode {
                id: "sell".to_string(),
                kind: "action".to_string(),
                title: "sell".to_string(),
                data: Map::from_iter([(
                    "action".to_string(),
                    Value::String("sell".to_string()),
                )]),
            },
            RuntimeGraphNode {
                id: "set_waiting".to_string(),
                kind: "state".to_string(),
                title: "set waiting".to_string(),
                data: Map::from_iter([
                    (
                        "variable".to_string(),
                        Value::String("position_state".to_string()),
                    ),
                    (
                        "state_action".to_string(),
                        Value::String("write".to_string()),
                    ),
                    (
                        "write_expression".to_string(),
                        Value::String(r#""waiting_rebound""#.to_string()),
                    ),
                ]),
            },
        ];
        let edges = vec![
            RuntimeGraphEdge {
                source: "trigger".to_string(),
                target: "entry_gate".to_string(),
                branch: None,
            },
            RuntimeGraphEdge {
                source: "entry_gate".to_string(),
                target: "entry_group".to_string(),
                branch: None,
            },
            RuntimeGraphEdge {
                source: "entry_group".to_string(),
                target: "buy".to_string(),
                branch: Some("true".to_string()),
            },
            RuntimeGraphEdge {
                source: "buy".to_string(),
                target: "set_long".to_string(),
                branch: None,
            },
            RuntimeGraphEdge {
                source: "trigger".to_string(),
                target: "exit_gate".to_string(),
                branch: None,
            },
            RuntimeGraphEdge {
                source: "exit_gate".to_string(),
                target: "exit_group".to_string(),
                branch: None,
            },
            RuntimeGraphEdge {
                source: "exit_group".to_string(),
                target: "sell".to_string(),
                branch: Some("true".to_string()),
            },
            RuntimeGraphEdge {
                source: "sell".to_string(),
                target: "set_waiting".to_string(),
                branch: None,
            },
        ];
        let graph_plan = build_plan(
            "bar_close".to_string(),
            BTreeMap::from([
                ("pullback_pct".to_string(), Value::from(5.0)),
                ("rebound_pct".to_string(), Value::from(1.0)),
            ]),
            BTreeMap::from([(
                "position_state".to_string(),
                Value::String("flat".to_string()),
            )]),
            Default::default(),
            nodes,
            edges,
        )
        .expect("graph plan");

        let candles = vec![
            Candle::new(day_ts(2024, 1, 2), 100.0, 100.0, 100.0, 100.0, 100.0),
            Candle::new(day_ts(2024, 1, 3), 105.0, 105.0, 105.0, 105.0, 100.0),
            Candle::new(day_ts(2024, 1, 4), 112.0, 112.0, 112.0, 112.0, 100.0),
            Candle::new(day_ts(2024, 1, 5), 106.0, 106.0, 106.0, 106.0, 100.0),
            Candle::new(day_ts(2024, 1, 8), 108.0, 108.0, 108.0, 108.0, 100.0),
            Candle::new(day_ts(2024, 1, 9), 110.0, 110.0, 110.0, 110.0, 100.0),
        ];
        let mut map = HashMap::new();
        map.insert("005930".to_string(), candles);
        let req = RunRequest {
            krx_instruments: crate::backtester::krx_tick::fixture_instruments(),
            strategy_id: "graph".to_string(),
            strategy_name: "graph".to_string(),
            symbols: vec!["005930".to_string()],
            start_date: "2024-01-02".to_string(),
            end_date: "2024-01-09".to_string(),
            interval: "1d".to_string(),
            venue: None,
            initial_capital: 1_000.0,
            commission_rate: 0.0,
            tax_rate: 0.0,
            slippage: 0.0,
            ..RunRequest::default()
        };

        let result = run(&req, &map, None, None, Some(&graph_plan), None).unwrap();
        // 매수 → 눌림 청산 → 재진입. 마지막 포지션은 기간 종료 시점에 열려
        // 있으므로 청산 거래가 생기지 않고 평가금액으로만 반영된다.
        assert_eq!(result.trades_count, 3);
        assert_eq!(result.trades[0].direction, "Buy");
        assert_eq!(result.trades[1].direction, "Sell");
        assert_eq!(result.trades[2].direction, "Buy");
        assert!(result.final_capital > req.initial_capital);
    }

    /// Phase 1/2: a graph whose entry gate compares a *daily* (self, 1d) price against
    /// a threshold, backtested on a 15분 base. The daily series lives only in the
    /// per-symbol `RuntimeSeriesContext`, so `run_with_series` must consult it — while
    /// the plain `run` (no context) falls back to the base bars and reaches the opposite
    /// decision. This proves the multi-series context is threaded end-to-end.
    #[test]
    fn multi_series_context_gates_entry_on_daily_series() {
        use crate::graph_runtime::model::{RuntimeSeriesContext, RuntimeSeriesRef};

        let nodes = vec![
            RuntimeGraphNode {
                id: "trigger".to_string(),
                kind: "trigger".to_string(),
                title: "bar_close".to_string(),
                data: Map::from_iter([(
                    "trigger".to_string(),
                    Value::String("bar_close".to_string()),
                )]),
            },
            // Entry gate: daily (self,1d) close > 100. The 15분 base closes are all 50,
            // so only the daily series in the context can make this true.
            RuntimeGraphNode {
                id: "gate".to_string(),
                kind: "condition".to_string(),
                title: "daily regime".to_string(),
                data: Map::from_iter([
                    ("mode".to_string(), Value::String("condition".to_string())),
                    (
                        "operator".to_string(),
                        Value::String("greater_than".to_string()),
                    ),
                    ("left_type".to_string(), Value::String("price".to_string())),
                    (
                        "left_price_field".to_string(),
                        Value::String("close".to_string()),
                    ),
                    (
                        "left_series_target".to_string(),
                        Value::String("self".to_string()),
                    ),
                    (
                        "left_series_timeframe".to_string(),
                        Value::String("1d".to_string()),
                    ),
                    ("right_type".to_string(), Value::String("value".to_string())),
                    ("right_value".to_string(), Value::from(100.0)),
                ]),
            },
            RuntimeGraphNode {
                id: "buy".to_string(),
                kind: "action".to_string(),
                title: "buy".to_string(),
                data: Map::from_iter([("action".to_string(), Value::String("buy".to_string()))]),
            },
        ];
        let edges = vec![
            RuntimeGraphEdge {
                source: "trigger".to_string(),
                target: "gate".to_string(),
                branch: None,
            },
            RuntimeGraphEdge {
                source: "gate".to_string(),
                target: "buy".to_string(),
                branch: Some("true".to_string()),
            },
        ];
        let plan = build_plan(
            "bar_close".to_string(),
            BTreeMap::new(),
            BTreeMap::new(),
            Default::default(),
            nodes,
            edges,
        )
        .expect("graph plan");

        // 15분 base bars (close 50, below the 100 threshold).
        let base_ts = |i: i64| day_ts(2024, 1, 2) + 9 * 3600 + i * 900;
        let base = vec![
            Candle::new(base_ts(0), 50.0, 50.0, 50.0, 50.0, 1000.0),
            Candle::new(base_ts(1), 50.0, 50.0, 50.0, 50.0, 1000.0),
            Candle::new(base_ts(2), 50.0, 50.0, 50.0, 50.0, 1000.0),
        ];
        let mut map = HashMap::new();
        map.insert("005930".to_string(), base);

        // Daily (self,1d) series with close 110 (> 100), dated before the base bars so it
        // aligns onto every 15분 bar.
        let daily = vec![Candle::new(
            day_ts(2024, 1, 1),
            108.0,
            112.0,
            107.0,
            110.0,
            5000.0,
        )];
        let mut context = RuntimeSeriesContext {
            base_timeframe: "15m".to_string(),
            series: HashMap::new(),
            benchmarks: HashMap::new(),
            benchmark_errors: HashMap::new(),
            ..Default::default()
        };
        context
            .series
            .insert(RuntimeSeriesRef::new("self", "1d"), daily);
        let mut context_by_symbol = HashMap::new();
        context_by_symbol.insert("005930".to_string(), context);

        let req = RunRequest {
            krx_instruments: crate::backtester::krx_tick::fixture_instruments(),
            strategy_id: "multi-series".to_string(),
            strategy_name: "multi-series".to_string(),
            symbols: vec!["005930".to_string()],
            start_date: "2024-01-02".to_string(),
            end_date: "2024-01-02".to_string(),
            interval: "15m".to_string(),
            venue: None,
            initial_capital: 1_000.0,
            commission_rate: 0.0,
            tax_rate: 0.0,
            slippage: 0.0,
            ..RunRequest::default()
        };

        // With the daily context: gate true → buys (plus the forced end-of-run exit).
        let with_ctx = run_with_series(
            &req,
            &map,
            None,
            None,
            Some(&plan),
            None,
            &context_by_symbol,
        )
        .unwrap();
        assert!(
            with_ctx.trades.iter().any(|t| t.direction == "Buy"),
            "daily-series context should open a position"
        );

        // Without context: the (self,1d) price falls back to the base bars (close 50),
        // 50 > 100 is false → no entry, no trades.
        let no_ctx = run(&req, &map, None, None, Some(&plan), None).unwrap();
        assert_eq!(
            no_ctx.trades_count, 0,
            "without the daily context the gate must stay closed"
        );
    }

    #[test]
    fn graph_backtest_executes_partial_scale_out_and_scale_in() {
        // Full entry, then a 30%/50% partial scale-out and a partial scale-in, both
        // sized off the episode base quantity (first_entry_qty), then a final
        // liquidation. Verifies the backtester now tracks partial positions instead
        // of all-or-nothing.
        let cond = |id: &str, expr: &str| RuntimeGraphNode {
            id: id.to_string(),
            kind: "condition".to_string(),
            title: id.to_string(),
            data: Map::from_iter([
                ("mode".to_string(), Value::String("expression".to_string())),
                ("expression".to_string(), Value::String(expr.to_string())),
            ]),
        };
        let scale_action = |id: &str, action: &str, fraction: f64| RuntimeGraphNode {
            id: id.to_string(),
            kind: "action".to_string(),
            title: id.to_string(),
            data: Map::from_iter([
                ("action".to_string(), Value::String(action.to_string())),
                (
                    "size_mode".to_string(),
                    Value::String("fraction".to_string()),
                ),
                ("size_value".to_string(), Value::from(fraction)),
            ]),
        };
        let nodes = vec![
            RuntimeGraphNode {
                id: "trigger".to_string(),
                kind: "trigger".to_string(),
                title: "bar_close".to_string(),
                data: Map::from_iter([(
                    "trigger".to_string(),
                    Value::String("bar_close".to_string()),
                )]),
            },
            cond("cond_buy", "state.position_state == \"flat\""),
            RuntimeGraphNode {
                id: "buy".to_string(),
                kind: "action".to_string(),
                title: "buy".to_string(),
                data: Map::from_iter([("action".to_string(), Value::String("buy".to_string()))]),
            },
            cond(
                "cond_so",
                "state.position_state != \"flat\" && close >= 90 && close <= 95",
            ),
            scale_action("scale_out", "scale_out", 0.5),
            cond("cond_si", "state.position_state != \"flat\" && close < 90"),
            scale_action("scale_in", "scale_in", 0.5),
        ];
        let edges = vec![
            RuntimeGraphEdge {
                source: "trigger".to_string(),
                target: "cond_buy".to_string(),
                branch: None,
            },
            RuntimeGraphEdge {
                source: "cond_buy".to_string(),
                target: "buy".to_string(),
                branch: Some("true".to_string()),
            },
            RuntimeGraphEdge {
                source: "trigger".to_string(),
                target: "cond_so".to_string(),
                branch: None,
            },
            RuntimeGraphEdge {
                source: "cond_so".to_string(),
                target: "scale_out".to_string(),
                branch: Some("true".to_string()),
            },
            RuntimeGraphEdge {
                source: "trigger".to_string(),
                target: "cond_si".to_string(),
                branch: None,
            },
            RuntimeGraphEdge {
                source: "cond_si".to_string(),
                target: "scale_in".to_string(),
                branch: Some("true".to_string()),
            },
        ];
        let graph_plan = build_plan(
            "bar_close".to_string(),
            BTreeMap::new(),
            BTreeMap::from([(
                "position_state".to_string(),
                Value::String("flat".to_string()),
            )]),
            Default::default(),
            nodes,
            edges,
        )
        .expect("graph plan");

        let candles = vec![
            Candle::new(day_ts(2024, 1, 2), 100.0, 100.0, 100.0, 100.0, 100.0),
            Candle::new(day_ts(2024, 1, 3), 94.0, 94.0, 94.0, 94.0, 100.0),
            Candle::new(day_ts(2024, 1, 4), 88.0, 88.0, 88.0, 88.0, 100.0),
        ];
        let mut map = HashMap::new();
        map.insert("005930".to_string(), candles);
        let req = RunRequest {
            krx_instruments: crate::backtester::krx_tick::fixture_instruments(),
            strategy_id: "graph_scale".to_string(),
            strategy_name: "graph_scale".to_string(),
            symbols: vec!["005930".to_string()],
            start_date: "2024-01-02".to_string(),
            end_date: "2024-01-04".to_string(),
            interval: "1d".to_string(),
            venue: None,
            initial_capital: 100_000.0,
            commission_rate: 0.0,
            tax_rate: 0.0,
            slippage: 0.0,
            ..RunRequest::default()
        };

        let result = run(&req, &map, None, None, Some(&graph_plan), None).unwrap();
        // Buy 1000 (full) -> scale_out 500 (0.5 of base) -> scale_in 500.
        // 최종 1000주는 기간 종료 시점에 그대로 보유 중이므로 청산 거래가
        // 생기지 않는다 — 평가금액으로만 반영된다.
        assert_eq!(result.trades_count, 3);
        assert_eq!(result.trades[0].direction, "Buy");
        assert_eq!(result.trades[0].quantity, 1000);
        assert_eq!(result.trades[1].direction, "Sell");
        assert_eq!(result.trades[1].quantity, 500);
        assert_eq!(result.trades[2].direction, "Buy");
        assert_eq!(result.trades[2].quantity, 500);
    }

    #[test]
    fn point_in_time_features_never_admit_future_or_invalid_observations() {
        let rows = vec![
            HistoricalFeatureObservation {
                field: "roe".into(),
                value: 8.0,
                source: "filing-v1".into(),
                published_at: 100,
                available_at: 110,
            },
            HistoricalFeatureObservation {
                field: "roe".into(),
                value: 12.0,
                source: "filing-v2".into(),
                published_at: 150,
                available_at: 170,
            },
            HistoricalFeatureObservation {
                field: "future_news".into(),
                value: 1.0,
                source: "news".into(),
                published_at: 200,
                available_at: 200,
            },
        ];
        assert!(point_in_time_features(&rows, 109).is_empty());
        assert_eq!(point_in_time_features(&rows, 160)["roe"], 8.0);
        let at_200 = point_in_time_features(&rows, 200);
        assert_eq!(at_200["roe"], 12.0);
        assert_eq!(at_200["future_news"], 1.0);

        let invalid = HistoricalFeatureObservation {
            field: "eps".into(),
            value: 1.0,
            source: "filing".into(),
            published_at: 300,
            available_at: 299,
        };
        assert!(point_in_time_features(&[invalid], 999).is_empty());
    }
}

#[cfg(test)]
mod u8_tests;
#[cfg(test)]
mod s2c_tests;
#[cfg(test)]
mod s2d_tests;

#[cfg(test)]
mod spl_tests;
#[cfg(test)]
mod dynamic_universe_tests;
