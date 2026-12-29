//! Runtime graph planning and validation.
//!
//! `entrypoints` is the canonical trigger surface. A second stored
//! `entry_trigger` mirror was rejected once repo-wide consumers reached zero.

use std::collections::{BTreeMap, HashMap, HashSet};

use serde_json::{Map, Value};
use serde_yaml::Value as YamlValue;

use crate::candle::Candle;
use crate::indicator_map::resolve_indicator;
use crate::parser::{Condition, Indicator, KisStrategy, LogicNode, StateVariable};

const EMPTY_INDICATOR_SERIES_RISK: &str =
    "그대로 두면 지표 계열이 통째로 비어(NaN) 조건이 항상 거짓이 됩니다.";

pub const WATCH_BOT_GRAPH_TRIGGERS: [&str; 6] = [
    "bar_close",
    "quote_tick",
    "session_open",
    "session_close",
    "order_fill",
    "position_closed",
];

pub fn live_only_entry_triggers(plan: &RuntimeGraphPlan) -> Vec<String> {
    let mut triggers = plan
        .entrypoints
        .iter()
        .filter(|entrypoint| {
            matches!(
                entrypoint.trigger.as_str(),
                "quote_tick" | "order_fill" | "position_closed"
            )
        })
        .map(|entrypoint| entrypoint.trigger.clone())
        .collect::<Vec<_>>();
    triggers.sort();
    triggers.dedup();
    triggers
}

#[derive(Debug, Clone)]
pub struct RuntimeGraphPlan {
    pub entrypoints: Vec<RuntimeGraphEntrypoint>,
    pub params: BTreeMap<String, Value>,
    pub state_defaults: BTreeMap<String, Value>,
    pub risk: RuntimeRiskSettings,
    /// 전략 기본 진입 크기. 없으면 종전대로 "살 수 있는 만큼 전부".
    pub position_sizing: Option<PositionSizingRule>,
    /// O1: 전략 단위 지정가·스톱 주문 규칙. `None` = market(기존 동작 그대로).
    pub order: Option<StrategyOrderRule>,
    pub nodes: HashMap<String, RuntimeGraphNode>,
    pub incoming: HashMap<String, Vec<RuntimeGraphEdge>>,
    pub outgoing: HashMap<String, Vec<RuntimeGraphEdge>>,
}

impl RuntimeGraphPlan {
    /// 공유 현금 원장이 있어야 지킬 수 있는 포트폴리오 위험 규칙(R3)이 하나라도 켜져 있는가.
    /// 한도(`max_open_positions`·손실 한도·현금 유보·변동성 목표)나 `atr_risk` 사이징이 해당한다.
    pub fn has_portfolio_risk_rules(&self) -> bool {
        self.risk.policy.has_portfolio_risk_limits()
            || matches!(self.position_sizing, Some(PositionSizingRule::AtrRisk { .. }))
    }

    /// A plan whose result depends on the market clock cannot be evaluated
    /// without a selected trading session.
    pub(crate) fn requires_session_context(&self) -> bool {
        self.risk.policy.needs_clock()
            || self
                .entrypoints
                .iter()
                .any(|e| matches!(e.trigger.as_str(), "session_open" | "session_close"))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeGraphEntrypoint {
    pub id: String,
    pub trigger: String,
}

#[derive(Debug, Clone)]
pub struct RuntimeGraphNode {
    pub id: String,
    pub kind: String,
    pub title: String,
    pub data: Map<String, Value>,
}

#[derive(Debug, Clone)]
pub struct RuntimeGraphEdge {
    pub source: String,
    pub target: String,
    pub branch: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct RuntimeSeriesRef {
    pub target: String,
    pub timeframe: String,
}

impl RuntimeSeriesRef {
    pub fn new(target: impl Into<String>, timeframe: impl Into<String>) -> Self {
        Self {
            target: normalize_series_target(&target.into()),
            timeframe: normalize_series_timeframe(&timeframe.into(), "1d"),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct RuntimeSeriesContext {
    pub base_timeframe: String,
    pub series: HashMap<RuntimeSeriesRef, Vec<Candle>>,
    /// Benchmark candles are bound to the indicator node id after `auto` has
    /// been resolved for the concrete execution symbol.  Keeping this separate
    /// from `series` prevents ordinary index operands (which may use the legacy
    /// KIS fallback) from silently becoming a beta/alpha benchmark.
    pub benchmarks: HashMap<String, RuntimeBenchmarkSeries>,
    /// A benchmark failure makes only the corresponding indicator unavailable.
    /// Live activation performs the same checks up front and reports these
    /// messages as a capability error.
    pub benchmark_errors: HashMap<String, String>,
    /// Historical replay only: per auxiliary series, the in-progress period bar
    /// aggregated from stored lower-timeframe rows up to each base bar (candle
    /// `ts` = that base bar's `ts`). A base bar without a row is absent — the
    /// forming reference then has no value and is counted in `forming_missing`.
    pub forming: HashMap<RuntimeSeriesRef, Vec<Candle>>,
    /// (node id, base bar `ts`) pairs evaluated without a forming bar; a node
    /// evaluated again on the same bar (state passes) is counted once.
    pub forming_missing: std::sync::Arc<std::sync::Mutex<std::collections::BTreeSet<(String, i64)>>>,
    /// Market of the evaluated candles. Minute `obv`/`*_divergence`/`higher_tf_*`
    /// need it for the trading-day boundary; `None` keeps the daily definition.
    pub market: Option<crate::indicator_context::EvalMarket>,
    /// KIS FHPTJ04160001 daily investor-flow rows (date ascending) for the
    /// evaluated symbol; `None` = no source loaded (indicators stay NaN).
    pub investor_flow: Option<Vec<RuntimeInvestorFlowRow>>,
}

/// One KIS daily investor-flow row. Amounts are million KRW, quantities shares;
/// missing/non-finite fields are `NAN`.
#[derive(Debug, Clone)]
pub struct RuntimeInvestorFlowRow {
    pub date: String,
    pub foreign_amount: f64,
    pub foreign_qty: f64,
    pub inst_amount: f64,
    pub inst_qty: f64,
    pub retail_amount: f64,
    pub retail_qty: f64,
}

pub const INVESTOR_FLOW_INDICATOR_IDS: [&str; 3] = ["foreign_net_buy", "inst_net_buy", "retail_net_buy"];

/// Whether any indicator node needs the KIS investor-flow series.
pub fn plan_uses_investor_flow(plan: &RuntimeGraphPlan) -> bool {
    plan.nodes.values().filter(|node| node.kind == "indicator").any(|node| {
        read_json_string(node.data.get("indicator_id"))
            .is_some_and(|id| INVESTOR_FLOW_INDICATOR_IDS.contains(&id.as_str()))
    })
}

pub const INVESTOR_FLOW_MARKET_UNSUPPORTED: &str = "INVESTOR_FLOW_MARKET_UNSUPPORTED: 투자자 수급 지표(외국인·기관·개인 순매수)는 국내(KR) 시장 전용입니다. 미국(US) 시장은 투자자별 수급 원천을 제공하지 않습니다.";

#[derive(Debug, Clone)]
pub struct RuntimeBenchmarkSeries {
    pub requested_target: String,
    pub resolved_target: String,
    pub timeframe: String,
    pub candles: Vec<Candle>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeBenchmarkRequest {
    pub node_id: String,
    pub requested_target: String,
    pub timeframe: String,
    pub minimum_bars: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuntimeBenchmarkMarket {
    Kospi,
    Kosdaq,
    Us,
}

pub fn valid_benchmark_intersection_count(asset: &[Candle], benchmark: &[Candle]) -> usize {
    let valid_benchmark = benchmark
        .iter()
        .filter(|candle| candle.close.is_finite() && candle.close > 0.0)
        .map(|candle| candle.ts)
        .collect::<std::collections::HashSet<_>>();
    asset
        .iter()
        .filter(|candle| {
            candle.close.is_finite() && candle.close > 0.0 && valid_benchmark.contains(&candle.ts)
        })
        .count()
}

/// 진입 크기 규칙(전략 기본값). 두 엔진이 **같은 공식**을 써야 한다 —
/// LEAN 코드젠(`generator._generate_sizing_helper`)과 짝이다.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PositionSizingRule {
    /// 총자산(현금 + 평가금액)의 N% 만큼. 복리로 커진다.
    EquityPct(f64),
    /// **보유 현금**의 N% 만큼. 이미 다른 종목에 물려 있으면 그만큼 적게 들어간다.
    CashPct(f64),
    /// 매번 같은 금액.
    FixedCash(f64),
    /// 매번 같은 주식 수.
    FixedQty(f64),
    /// 손절폭 기준: 총자산의 N% 를 잃는 선에서 수량을 역산한다.
    /// 손절이 설정돼 있어야 성립한다.
    RiskPct(f64),
    /// 변동성(Wilder ATR) 기준: 총자산의 `risk_pct`% 를 `ATR × 배수` 만큼의 주당 위험으로 나눈 수량.
    /// ATR 이 없거나 0 이하이면 진입하지 않는다(고정 수량 폴백 없음).
    AtrRisk { risk_pct: f64, atr_period: usize, atr_multiplier: f64 },
}

impl PositionSizingRule {
    pub fn parse(basis: &str, value: f64) -> Option<Self> {
        if !value.is_finite() || value <= 0.0 {
            return None;
        }
        match crate::parser::normalization::canonical_sizing_basis(basis)? {
            "equity_pct" => Some(Self::EquityPct(value)),
            "cash_pct" => Some(Self::CashPct(value)),
            "fixed_cash" => Some(Self::FixedCash(value)),
            "fixed_qty" => Some(Self::FixedQty(value)),
            "risk_pct" => Some(Self::RiskPct(value)),
            _ => None,
        }
    }
}

/// `basis: atr` rule parameters (Wilder ATR period and multiplier).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AtrRule {
    pub period: usize,
    pub multiplier: f64,
}

/// `risk.reentry_cooldown`: bars to wait after a full exit (`loss_only` = only after a loss exit).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ReentryCooldownRule {
    pub bars: u64,
    pub loss_only: bool,
}

#[derive(Debug, Clone, Default)]
pub struct RuntimeRiskSettings {
    pub protection: super::protection::ProtectConfig,
    pub max_daily_buys_per_symbol: Option<u64>,
    pub policy: super::risk_policy::EffectiveRiskPolicy,
    pub stop_loss_pct: Option<f64>,
    pub take_profit_pct: Option<f64>,
    pub trailing_stop_pct: Option<f64>,
    /// Break-even ("본전 이동") protection: once the position's peak reaches
    /// entry × (1 + pct/100), a subsequent fall back to the entry price exits the
    /// trade — locking the winner at break-even instead of trailing from the peak.
    pub break_even_pct: Option<f64>,
    /// 손절을 무엇에 대비해 재는가.
    pub stop_loss_basis: StopLossBasis,
    pub stop_loss_atr: Option<AtrRule>,
    pub take_profit_atr: Option<AtrRule>,
    pub take_profit_r_multiple: Option<f64>,
    pub trailing_stop_atr: Option<AtrRule>,
    pub time_stop_max_bars: Option<u64>,
    pub time_stop_max_days: Option<u64>,
    pub reentry_cooldown: Option<ReentryCooldownRule>,
    pub max_scale_in_count: Option<u64>,
}

fn read_json_string(value: Option<&Value>) -> Option<String> {
    super::json_string(value).map(ToOwned::to_owned)
}

pub fn normalize_series_target(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "" | "context" | "symbol" | "stock" | "self" => "self".to_string(),
        "kospi" | "0001" => "kospi".to_string(),
        "kosdaq" | "1001" => "kosdaq".to_string(),
        "kospi200" | "2001" => "kospi200".to_string(),
        "spx" | "s&p500" | "s&p_500" => "spx".to_string(),
        "dji" | "dow" | "dowjones" => "dji".to_string(),
        "comp" | "nasdaq" | "nasdaq_composite" => "comp".to_string(),
        "ndx" | "nasdaq100" | "nasdaq_100" => "ndx".to_string(),
        other => other.to_string(),
    }
}

pub fn normalize_series_timeframe(raw: &str, base_timeframe: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("context") {
        return base_timeframe.trim().to_ascii_lowercase();
    }
    match trimmed.to_ascii_lowercase().as_str() {
        "d" | "daily" | "day" => "1d".to_string(),
        "w" | "weekly" | "week" => "1w".to_string(),
        "m" | "monthly" | "month" | "mo" => "1mo".to_string(),
        "y" | "yearly" | "year" => "1y".to_string(),
        "1h" => "60m".to_string(),
        other => other.to_string(),
    }
}

pub fn node_series_ref(node: &RuntimeGraphNode, base_timeframe: &str) -> RuntimeSeriesRef {
    let target =
        read_json_string(node.data.get("series_target")).unwrap_or_else(|| "self".to_string());
    let timeframe = read_json_string(node.data.get("series_timeframe"))
        .unwrap_or_else(|| "context".to_string());
    RuntimeSeriesRef {
        target: normalize_series_target(&target),
        timeframe: normalize_series_timeframe(&timeframe, base_timeframe),
    }
}

/// Save/activation checks validate the period, not history availability.
/// Execution must additionally call `_with_bars` after history admission.
pub fn validate_daily_moving_average_periods(
    plan: &RuntimeGraphPlan,
    base_timeframe: &str,
) -> Result<(), String> {
    validate_daily_moving_average_periods_impl(plan, base_timeframe, None)
}

/// Counts must come from the bars actually secured for this run (pre-roll included).
/// A missing coordinate is unverified; an explicit zero is an empty series.
pub fn validate_daily_moving_average_periods_with_bars(
    plan: &RuntimeGraphPlan,
    base_timeframe: &str,
    available_bars: &HashMap<RuntimeSeriesRef, usize>,
) -> Result<(), String> {
    validate_daily_moving_average_periods_impl(plan, base_timeframe, Some(available_bars))
}

pub(crate) fn is_daily_moving_average_node(node: &RuntimeGraphNode, base_timeframe: &str) -> bool {
    let id = read_json_string(node.data.get("indicator_id")).unwrap_or_default();
    node.kind == "indicator"
        && node_series_ref(node, base_timeframe).timeframe == "1d"
        && matches!(
            id.as_str(),
            "sma" | "ema" | "dema" | "tema" | "hma" | "kama" | "alma" | "lwma" | "trima"
                | "t3" | "zlema" | "wma" | "frama" | "vidya"
        )
}

fn validate_daily_moving_average_periods_impl(
    plan: &RuntimeGraphPlan,
    base_timeframe: &str,
    available_bars: Option<&HashMap<RuntimeSeriesRef, usize>>,
) -> Result<(), String> {
    for node in plan
        .nodes
        .values()
        .filter(|node| is_daily_moving_average_node(node, base_timeframe))
    {
        let id = read_json_string(node.data.get("indicator_id")).unwrap_or_default();
        let params = node
            .data
            .get("params")
            .and_then(Value::as_object)
            .map(|params| {
                params
                    .iter()
                    .map(|(key, value)| {
                        (
                            key.clone(),
                            super::interpreter::resolve_param_value(value, &plan.params),
                        )
                    })
                    .collect::<BTreeMap<_, _>>()
            })
            .unwrap_or_default();
        // Resolve omitted defaults with the same registry as the calculator.
        let period = resolve_indicator(&id, "value", &params)
            .and_then(|resolved| resolved.params.first().copied())
            .ok_or_else(|| format!("{}: 기간 미확인", node.title))?;
        if !period.is_finite() || period < 1.0 || period.fract() != 0.0 {
            return Err(format!("{}: 기간은 1 이상의 정수여야 합니다", node.title));
        }
        let Some(available_bars) = available_bars else { continue };
        let count = available_bars
            .get(&node_series_ref(node, base_timeframe))
            .ok_or_else(|| format!("{}: 확보 봉 수 미확인", node.title))?;
        if period > *count as f64 {
            return Err(format!(
                "DAILY_MA_PERIOD_EXCEEDED: {}: 봉 부족(확보 {count}봉)",
                node.title
            ));
        }
    }
    Ok(())
}

pub fn is_benchmark_indicator_id(indicator_id: &str) -> bool {
    matches!(
        indicator_id.trim().to_ascii_lowercase().as_str(),
        "beta" | "alpha"
    )
}

pub fn node_benchmark_target(node: &RuntimeGraphNode) -> String {
    read_json_string(node.data.get("benchmark_target"))
        .map(|target| normalize_series_target(&target))
        .unwrap_or_else(|| "auto".to_string())
}

pub fn collect_runtime_benchmark_requests(
    plan: &RuntimeGraphPlan,
    base_timeframe: &str,
) -> Vec<RuntimeBenchmarkRequest> {
    let mut out = plan
        .nodes
        .values()
        .filter(|node| node.kind == "indicator")
        .filter_map(|node| {
            let indicator_id = read_json_string(node.data.get("indicator_id"))?;
            is_benchmark_indicator_id(&indicator_id).then(|| {
                let raw_period = node
                    .data
                    .get("params")
                    .and_then(Value::as_object)
                    .and_then(|params| params.get("period"));
                let resolved_period = raw_period.and_then(|value| {
                    value_as_f64(Some(value)).or_else(|| {
                        value.as_str().and_then(|name| {
                            let key = name
                                .trim()
                                .strip_prefix("$params.")
                                .or_else(|| name.trim().strip_prefix('$'))?;
                            value_as_f64(plan.params.get(key))
                        })
                    })
                });
                RuntimeBenchmarkRequest {
                    node_id: node.id.clone(),
                    requested_target: node_benchmark_target(node),
                    timeframe: node_series_ref(node, base_timeframe).timeframe,
                    minimum_bars: resolved_period
                        .filter(|period| period.is_finite() && *period >= 2.0)
                        .map(|period| period.round() as usize + 1)
                        .unwrap_or(253),
                }
            })
        })
        .collect::<Vec<_>>();
    out.sort_by(|left, right| left.node_id.cmp(&right.node_id));
    out
}

/// Resolve the user-facing benchmark choice inside one market family.  `auto`
/// deliberately needs a concrete market; no symbol-shape guessing happens here.
pub fn resolve_runtime_benchmark_target(
    requested_target: &str,
    market: RuntimeBenchmarkMarket,
) -> Result<String, String> {
    let requested = normalize_series_target(requested_target);
    let resolved = match (market, requested.as_str()) {
        (RuntimeBenchmarkMarket::Kospi, "auto" | "kospi") => "kospi",
        (RuntimeBenchmarkMarket::Kospi, "kospi200") => "kospi200",
        (RuntimeBenchmarkMarket::Kosdaq, "auto" | "kosdaq") => "kosdaq",
        (RuntimeBenchmarkMarket::Us, "auto" | "spx") => "spx",
        (RuntimeBenchmarkMarket::Us, "comp") => "comp",
        (RuntimeBenchmarkMarket::Us, "dji") => "dji",
        (_, "ndx") => {
            return Err(
                "SERIES_TARGET_UNSUPPORTED: indicators.benchmark_target: NASDAQ 100(ndx)은 LS t3518 지원 목록에 없어 benchmark로 사용할 수 없습니다"
                    .to_string(),
            )
        }
        (RuntimeBenchmarkMarket::Kospi, other) => {
            return Err(format!(
                "SERIES_TARGET_UNSUPPORTED: indicators.benchmark_target: KOSPI 종목 benchmark는 auto/kospi/kospi200만 허용됩니다: {other}"
            ))
        }
        (RuntimeBenchmarkMarket::Kosdaq, other) => {
            return Err(format!(
                "SERIES_TARGET_UNSUPPORTED: indicators.benchmark_target: KOSDAQ 종목 benchmark는 auto/kosdaq만 허용됩니다: {other}"
            ))
        }
        (RuntimeBenchmarkMarket::Us, other) => {
            return Err(format!(
                "SERIES_TARGET_UNSUPPORTED: indicators.benchmark_target: 미국 종목 benchmark는 auto/spx/comp/dji만 허용됩니다: {other}"
            ))
        }
    };
    Ok(resolved.to_string())
}

pub fn collect_indicator_series_refs(
    plan: &RuntimeGraphPlan,
    base_timeframe: &str,
) -> Vec<RuntimeSeriesRef> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for node in plan.nodes.values() {
        if node.kind == "indicator" {
            let series_ref = node_series_ref(node, base_timeframe);
            if seen.insert(series_ref.clone()) {
                out.push(series_ref);
            }
            continue;
        }

        if node.kind != "condition" {
            continue;
        }

        let mode =
            read_json_string(node.data.get("mode")).unwrap_or_else(|| "condition".to_string());
        if mode != "condition" {
            continue;
        }

        for side in ["left", "right"] {
            let operand_type =
                read_json_string(node.data.get(&format!("{side}_type"))).unwrap_or_default();
            if operand_type != "price" {
                continue;
            }
            let target = read_json_string(node.data.get(&format!("{side}_series_target")))
                .unwrap_or_else(|| "self".to_string());
            let timeframe = read_json_string(node.data.get(&format!("{side}_series_timeframe")))
                .unwrap_or_else(|| "context".to_string());
            let series_ref = RuntimeSeriesRef {
                target: normalize_series_target(&target),
                timeframe: normalize_series_timeframe(&timeframe, base_timeframe),
            };
            if seen.insert(series_ref.clone()) {
                out.push(series_ref);
            }
        }
    }
    out
}

/// 보조 계열의 봉 가시성 — `candle_reference` 가 정하는 사용자 선택이다.
#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SeriesVisibility {
    /// 완성 봉만(기본, `last_closed`/`closed_offset`/미지정). 형성 중 버킷의
    /// 부분값은 보이지 않는다 — 백테스트의 가시성 시프트와 같은 의미.
    ClosedOnly,
    /// 형성 중 버킷 포함(`forming`). 실시간 경로 전용 — 백테스트는 이 함수를
    /// 쓰지 않고 `RuntimeSeriesContext::forming`(저장된 하위 행 집계)을 쓴다.
    Forming,
}

/// Series actually consumed by one condition, including its indicator aliases.
/// The node's primary series also supplies the condition cursor.
pub fn condition_input_series_refs(
    plan: &RuntimeGraphPlan,
    node: &RuntimeGraphNode,
    base_timeframe: &str,
) -> Vec<RuntimeSeriesRef> {
    let mut refs = vec![node_series_ref(node, base_timeframe)];
    for side in CONDITION_OPERANDS {
        if read_json_string(node.data.get(&format!("{side}_type"))).as_deref() == Some("price") {
            refs.push(RuntimeSeriesRef::new(
                read_json_string(node.data.get(&format!("{side}_series_target")))
                    .unwrap_or_else(|| "self".into()),
                &normalize_series_timeframe(
                    &read_json_string(node.data.get(&format!("{side}_series_timeframe")))
                        .unwrap_or_else(|| "context".into()),
                    base_timeframe,
                ),
            ));
        }
    }
    for indicator in plan.nodes.values().filter(|n| n.kind == "indicator") {
        if condition_uses_indicator(node, indicator) {
            refs.push(node_series_ref(indicator, base_timeframe));
        }
    }
    refs.sort_by(|a, b| (&a.target, &a.timeframe).cmp(&(&b.target, &b.timeframe)));
    refs.dedup();
    refs
}

pub(crate) fn condition_uses_indicator(condition: &RuntimeGraphNode, indicator: &RuntimeGraphNode) -> bool {
    let Some(alias) = read_json_string(indicator.data.get("alias")) else {
        return false;
    };
    read_json_string(condition.data.get("mode")).as_deref() == Some("expression")
        || CONDITION_OPERANDS
            .iter()
            .any(|side| {
                read_json_string(condition.data.get(&format!("{side}_indicator_alias"))).as_deref() == Some(alias.as_str())
            })
}

/// Operand slots of a graph condition node: `between` reads `low`/`high` instead of `right`.
pub(crate) const CONDITION_OPERANDS: [&str; 4] = ["left", "right", "low", "high"];

fn bars_field(data: &Map<String, Value>, key: &str) -> usize {
    data.get(key).and_then(Value::as_u64).unwrap_or(0) as usize
}

/// Extra older bars one condition reads beyond its cursor: temporal window, trend
/// look-back and slope window each reach `n - 1` bars back (they nest, so they add).
pub(crate) fn condition_extra_lookback(data: &Map<String, Value>) -> usize {
    bars_field(data, "temporal_bars").saturating_sub(1)
        + bars_field(data, "lookback_bars").saturating_sub(1)
        + bars_field(data, "slope_bars").saturating_sub(1)
}

/// A forming primary series may lack final rows; any closed consumer still
/// requires its real store. Other operands keep their own closed-series input.
pub fn collect_historical_closed_series_refs(
    plan: &RuntimeGraphPlan,
    base_timeframe: &str,
) -> HashSet<RuntimeSeriesRef> {
    let mut refs = HashSet::new();
    for node in plan.nodes.values().filter(|n| n.kind == "condition") {
        let primary = node_series_ref(node, base_timeframe);
        let forming =
            read_json_string(node.data.get("candle_reference")).as_deref() == Some("forming");
        refs.extend(
            condition_input_series_refs(plan, node, base_timeframe)
                .into_iter()
                .filter(|r| !forming || *r != primary),
        );
    }
    // Preserve the existing loading contract for unused indicator nodes too.
    for indicator in plan.nodes.values().filter(|n| n.kind == "indicator") {
        if !plan
            .nodes
            .values()
            .any(|n| n.kind == "condition" && condition_uses_indicator(n, indicator))
        {
            refs.insert(node_series_ref(indicator, base_timeframe));
        }
    }
    refs
}

/// Auxiliary series referenced by a condition with `candle_reference: forming`
/// (the base series itself is evaluated on its own bars and is excluded).
pub fn collect_forming_series_refs(
    plan: &RuntimeGraphPlan,
    base_timeframe: &str,
) -> Vec<RuntimeSeriesRef> {
    let base = normalize_series_timeframe("context", base_timeframe);
    let mut out: Vec<RuntimeSeriesRef> = plan
        .nodes
        .values()
        .filter(|node| {
            node.kind == "condition"
                && read_json_string(node.data.get("candle_reference")).as_deref() == Some("forming")
        })
        .map(|node| node_series_ref(node, base_timeframe))
        .filter(|series_ref| !(series_ref.target == "self" && series_ref.timeframe == base))
        .collect();
    out.sort_by(|a, b| (&a.target, &a.timeframe).cmp(&(&b.target, &b.timeframe)));
    out.dedup();
    out
}

/// 계열별 가시성 수집.
///
/// `candle_reference` 는 조건별 스위치인데 계열 캐시는 계열당 한 벌이라,
/// 같은 계열을 forming 과 완성 봉으로 **섞어 참조하면 표현할 수 없다** —
/// 조용히 한쪽을 고르면 나머지 조건이 사용자가 고르지 않은 봉으로 평가되므로
/// 에러를 낸다.
#[cfg(test)]
pub fn collect_series_visibility(
    plan: &RuntimeGraphPlan,
    base_timeframe: &str,
) -> Result<HashMap<RuntimeSeriesRef, SeriesVisibility>, String> {
    let mut out: HashMap<RuntimeSeriesRef, SeriesVisibility> = HashMap::new();
    let base = normalize_series_timeframe("context", base_timeframe);
    for node in plan.nodes.values() {
        if node.kind != "condition" {
            continue;
        }
        let series_ref = node_series_ref(node, base_timeframe);
        if series_ref.target == "self" && series_ref.timeframe == base {
            continue;
        }
        let visibility = match read_json_string(node.data.get("candle_reference")).as_deref() {
            Some("forming") => SeriesVisibility::Forming,
            _ => SeriesVisibility::ClosedOnly,
        };
        match out.get(&series_ref) {
            None => {
                out.insert(series_ref, visibility);
            }
            Some(existing) if *existing != visibility => {
                return Err(format!(
                    "보조 계열 {} {} 을(를) `forming` 과 완성 봉으로 섞어 참조할 수 없습니다 —                      조건들의 `candle_reference` 를 한쪽으로 통일하세요.",
                    series_ref.target, series_ref.timeframe
                ));
            }
            Some(_) => {}
        }
    }
    Ok(out)
}

/// 완성 봉만 남긴다 — `now` 시점에 아직 닫히지 않은 마지막 버킷(들) 제거.
///
/// 분봉 버킷은 시작 라벨이라 `ts + 폭 <= now` 여야 완성이다. 일봉 계열은
/// 백테스트 가시성 시프트와 **같은 16시간** 규칙을 쓴다(장 마감 뒤 확정) —
/// 두 경로가 다른 경계를 쓰면 같은 전략이 실시간과 백테스트에서 다른 날
/// 반응한다. 주/월/년은 기간 폭 근사 + 16시간(보수적 — 늦게 포함될지언정
/// 형성 중 값을 보여주지는 않는다).
pub fn retain_completed_bars(
    candles: Vec<crate::candle::Candle>,
    timeframe: &str,
    now_ts: i64,
) -> Vec<crate::candle::Candle> {
    let completion_secs: i64 = if let Some(minutes) = timeframe
        .strip_suffix('m')
        .and_then(|m| m.parse::<i64>().ok())
        .filter(|m| *m >= 1)
    {
        minutes * 60
    } else {
        match timeframe {
            "1d" => 16 * 3600,
            "1w" => 7 * 86_400 + 16 * 3600,
            "1mo" => 31 * 86_400 + 16 * 3600,
            "1y" => 366 * 86_400 + 16 * 3600,
            _ => 16 * 3600,
        }
    };
    candles
        .into_iter()
        .filter(|c| c.ts + completion_secs <= now_ts)
        .collect()
}

fn yaml_to_json(value: &YamlValue) -> Value {
    serde_json::to_value(value).unwrap_or(Value::Null)
}

fn json_object(value: Option<&Value>) -> Map<String, Value> {
    value
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default()
}

fn collect_builder_params(
    state: &Value,
    overrides: &BTreeMap<String, Value>,
) -> BTreeMap<String, Value> {
    let mut params = BTreeMap::new();
    let runtime_params = state
        .get("algorithm")
        .and_then(|value| value.get("runtimeParams"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    for param in runtime_params {
        let name = read_json_string(param.get("name").or_else(|| param.get("id")));
        let Some(name) = name else {
            continue;
        };
        let default_value = param.get("defaultValue").cloned().unwrap_or(Value::Null);
        let value = overrides.get(&name).cloned().unwrap_or(default_value);
        params.insert(name, value);
    }
    for (key, value) in overrides {
        params.insert(key.clone(), value.clone());
    }
    params
}

fn collect_builder_state_defaults(state: &Value) -> BTreeMap<String, Value> {
    let mut defaults = BTreeMap::new();
    let variables = state
        .get("algorithm")
        .and_then(|value| value.get("stateVariables"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    for variable in variables {
        let name = read_json_string(variable.get("name").or_else(|| variable.get("id")));
        let Some(name) = name else {
            continue;
        };
        defaults.insert(
            name,
            variable.get("initialValue").cloned().unwrap_or(Value::Null),
        );
    }
    defaults
}

fn collect_strategy_state_defaults(variables: &[StateVariable]) -> BTreeMap<String, Value> {
    let mut defaults = BTreeMap::new();
    for variable in variables {
        if variable.name.trim().is_empty() {
            continue;
        }
        defaults.insert(
            variable.name.clone(),
            variable
                .initial_value
                .as_ref()
                .map(yaml_to_json)
                .unwrap_or(Value::Null),
        );
    }
    defaults
}

fn value_as_f64(value: Option<&Value>) -> Option<f64> {
    // Numeric settings keep rejecting booleans; conversion shares `util::value_as_f64`.
    value
        .filter(|value| !value.is_boolean())
        .and_then(crate::util::value_as_f64)
}

fn collect_builder_risk_settings(state: &Value) -> Result<RuntimeRiskSettings, String> {
    let Some(risk) = state.get("risk").and_then(Value::as_object) else { return Ok(RuntimeRiskSettings::default()); };
    let mut normalized = Map::new();
    for (key, value) in risk {
        let canonical = match key.as_str() {
            "stopLoss" => "stop_loss", "takeProfit" => "take_profit", "trailingStop" => "trailing_stop",
            "breakEven" => "break_even", "timeStop" => "time_stop", "entryWindow" => "entry_window",
            "adaptiveExit" => "adaptive_exit", "profitProtect" => "profit_protect", "regimeGuard" => "regime_guard",
            "maxDailyBuysPerSymbol" => "max_daily_buys_per_symbol", "maxPositionSize" => "max_position_size",
            "reentryCooldown" => "reentry_cooldown", "maxScaleInCount" => "max_scale_in_count",
            "maxOpenPositions" => "max_open_positions", "dailyLossLimitPct" => "daily_loss_limit_pct", "maxDrawdownLimitPct" => "max_drawdown_limit_pct",
            "minCashReservePct" => "min_cash_reserve_pct", "volatilityTarget" => "volatility_target", other => other,
        };
        let fields = if let Some(fields) = value.as_object() {
            Value::Object(fields.iter().map(|(k,v)| {
                let k = match k.as_str() {
                    "bullPercent" => "bull_percent", "activationProfitPct" => "activation_profit_pct", "protectProfitPct" => "protect_profit_pct",
                    "bullFloor" => "bull_floor", "regimeLookback" => "regime_lookback", "rsiPeriod" => "rsi_period", "trendPeriod" => "trend_period", "bullSellFraction" => "bull_sell_fraction",
                    "inhibitExitWhenBull" => "inhibit_exit_when_bull", "overheatRsi" => "overheat_rsi",
                    "forceExitAtHhmm" => "force_exit_at_hhmm", "allowEntryAfterHhmm" => "allow_entry_after_hhmm", "allowEntryBeforeHhmm" => "allow_entry_before_hhmm", "allowOvernight" => "allow_overnight",
                    "atrPeriod" => "atr_period", "atrMultiplier" => "atr_multiplier", "rMultiple" => "r_multiple",
                    "maxBars" => "max_bars", "maxDays" => "max_days",
                    "targetAnnualPct" => "target_annual_pct", "lookbackBars" => "lookback_bars", "maxScale" => "max_scale", other => other,
                };
                (k.to_string(),v.clone())
            }).collect())
        } else { value.clone() };
        normalized.insert(canonical.to_string(), fields);
    }
    let doc = serde_json::json!({"version":"1.2","metadata":{"name":"builder risk"},"strategy":{"id":"builder"},"risk":normalized});
    let doc = crate::parser::parse_yaml_str(&serde_yaml::to_string(&doc).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    collect_strategy_risk_settings(&doc)
}

/// Single entry for every risk-config rule the parser enforces; usable on a
/// `KisStrategy` that never went through the parser.
pub(crate) fn validate_strategy_risk_configs(strategy: &KisStrategy) -> Result<(), String> {
    collect_strategy_risk_settings(strategy).map(|_| ())
}

pub(crate) fn collect_strategy_risk_settings(strategy: &KisStrategy) -> Result<RuntimeRiskSettings, String> {
    let Some(risk) = strategy.risk.as_ref() else {
        return Ok(RuntimeRiskSettings::default());
    };
    // Same rules as parser_normalization::validate_spl_fields, enforced again here
    // so a KisStrategy built without the parser is rejected instead of panicking.
    let invalid = |path: &str| format!("RISK_FIELD_INVALID: risk.{path}");
    // `basis: atr` (손절·익절·추적손절)와 `basis: r_multiple`(익절)은 %가 아니라 자기 파라미터로 판정한다.
    let ext_basis = |block: &str, config: &crate::parser::RiskConfig| -> Option<&'static str> {
        match config.basis.as_deref().map(|b| b.trim().to_ascii_lowercase()).as_deref() {
            Some("atr") if block != "break_even" => Some("atr"),
            Some("r_multiple") if block == "take_profit" => Some("r_multiple"),
            _ => None,
        }
    };
    for (block, config) in [
        ("stop_loss", &risk.stop_loss), ("take_profit", &risk.take_profit),
        ("trailing_stop", &risk.trailing_stop), ("break_even", &risk.break_even),
    ] {
        let Some(config) = config else { continue };
        if config.percent.is_some_and(|n| !n.is_finite() || n < 0.0) {
            return Err(invalid(&format!("{block}.percent")));
        }
        if ext_basis(block, config).is_some() {
            continue;
        }
        if config.enabled && config.percent.is_none() {
            return Err(invalid(&format!("{block}.percent")));
        }
        if config.basis.as_deref().is_some_and(|b| crate::parser::normalization::canonical_stop_loss_basis(b).is_none()) {
            return Err(invalid(&format!("{block}.basis")));
        }
    }
    let atr_rule = |block: &str, config: &Option<crate::parser::RiskConfig>| -> Result<Option<AtrRule>, String> {
        let Some(config) = config.as_ref().filter(|c| c.enabled && ext_basis(block, c) == Some("atr")) else {
            return Ok(None);
        };
        let period = config.atr_period.filter(|n| *n >= 1).ok_or_else(|| invalid(&format!("{block}.atr_period")))?;
        let multiplier = config.atr_multiplier.filter(|n| n.is_finite() && *n > 0.0)
            .ok_or_else(|| invalid(&format!("{block}.atr_multiplier")))?;
        Ok(Some(AtrRule { period: period as usize, multiplier }))
    };
    let stop_loss_atr = atr_rule("stop_loss", &risk.stop_loss)?;
    let take_profit_atr = atr_rule("take_profit", &risk.take_profit)?;
    let trailing_stop_atr = atr_rule("trailing_stop", &risk.trailing_stop)?;
    let take_profit_r_multiple = match risk.take_profit.as_ref().filter(|c| c.enabled && ext_basis("take_profit", c) == Some("r_multiple")) {
        Some(c) => Some(c.r_multiple.filter(|n| n.is_finite() && *n > 0.0).ok_or_else(|| invalid("take_profit.r_multiple"))?),
        None => None,
    };
    if take_profit_r_multiple.is_some() && !risk.stop_loss.as_ref().is_some_and(|c| c.enabled) {
        return Err(invalid("take_profit.r_multiple"));
    }
    if risk.time_stop.as_ref().is_some_and(|t| t.max_bars == Some(0)) {
        return Err(invalid("time_stop.max_bars"));
    }
    if risk.time_stop.as_ref().is_some_and(|t| t.max_days == Some(0)) {
        return Err(invalid("time_stop.max_days"));
    }
    if risk.max_scale_in_count == Some(0) {
        return Err(invalid("max_scale_in_count"));
    }
    let percent_of = |config: &Option<crate::parser::RiskConfig>, block: &str| -> Option<f64> {
        config.as_ref().filter(|c| c.enabled && ext_basis(block, c).is_none()).and_then(|c| c.percent)
    };
    let protect = match risk.profit_protect.as_ref().filter(|c| c.enabled == Some(true)) {
        Some(c) => {
            let activation = c.activation_profit_pct.filter(|n| n.is_finite() && *n > 0.0)
                .ok_or_else(|| invalid("profit_protect.activation_profit_pct"))?;
            let floor = c.protect_profit_pct.filter(|n| n.is_finite() && *n >= 0.0 && *n < activation)
                .ok_or_else(|| invalid("profit_protect.protect_profit_pct"))?;
            Some(super::protection::ProfitConfig { activation_profit_pct: activation, protect_profit_pct: floor })
        }
        None => None,
    };
    let regime = match risk.regime_guard.as_ref().filter(|c| c.enabled == Some(true)) {
        Some(c) => Some(super::protection::RegimeConfig {
            bull_floor: c.bull_floor.filter(|n| n.is_finite() && (0.0..=100.0).contains(n))
                .ok_or_else(|| invalid("regime_guard.bull_floor"))?,
            regime_lookback: c.regime_lookback.filter(|n| *n >= 1)
                .ok_or_else(|| invalid("regime_guard.regime_lookback"))?,
            rsi_period: c.rsi_period.filter(|n| *n >= 1)
                .ok_or_else(|| invalid("regime_guard.rsi_period"))?,
            trend_period: c.trend_period.filter(|n| *n >= 1)
                .ok_or_else(|| invalid("regime_guard.trend_period"))?,
            bull_sell_fraction: c.bull_sell_fraction,
        }),
        None => None,
    };
    Ok(RuntimeRiskSettings {
        protection: super::protection::ProtectConfig {
            trail: match trailing_stop_atr {
                Some(rule) => risk.trailing_stop.as_ref().map(|c| super::protection::TrailConfig {
                    percent: 0.0, bull_percent: None, activation_profit_pct: c.activation_profit_pct,
                    atr_period: Some(rule.period), atr_multiplier: Some(rule.multiplier),
                }),
                None => risk.trailing_stop.as_ref().filter(|c| c.enabled).and_then(|c| Some(super::protection::TrailConfig {
                    percent: c.percent?, bull_percent: c.bull_percent, activation_profit_pct: c.activation_profit_pct,
                    atr_period: None, atr_multiplier: None,
                })),
            },
            protect,
            regime,
        },
        max_daily_buys_per_symbol: risk.max_daily_buys_per_symbol,
        policy: super::risk_policy::EffectiveRiskPolicy::default(),
        stop_loss_pct: percent_of(&risk.stop_loss, "stop_loss"),
        take_profit_pct: percent_of(&risk.take_profit, "take_profit"),
        trailing_stop_pct: percent_of(&risk.trailing_stop, "trailing_stop"),
        break_even_pct: percent_of(&risk.break_even, "break_even"),
        stop_loss_basis: StopLossBasis::parse(
            risk.stop_loss
                .as_ref()
                .and_then(|config| config.basis.as_deref()),
        ),
        stop_loss_atr,
        take_profit_atr,
        take_profit_r_multiple,
        trailing_stop_atr,
        time_stop_max_bars: risk.time_stop.as_ref().and_then(|t| t.max_bars),
        time_stop_max_days: risk.time_stop.as_ref().and_then(|t| t.max_days),
        reentry_cooldown: match risk.reentry_cooldown.as_ref().filter(|c| c.enabled == Some(true)) {
            Some(c) => Some(ReentryCooldownRule {
                bars: c.bars.filter(|n| *n >= 1).ok_or_else(|| invalid("reentry_cooldown.bars"))?,
                loss_only: c.after.as_deref() == Some("loss_exit"),
            }),
            None => None,
        },
        max_scale_in_count: risk.max_scale_in_count,
    })
}

fn runtime_node(id: impl Into<String>, kind: &str, title: impl Into<String>) -> RuntimeGraphNode {
    RuntimeGraphNode {
        id: id.into(),
        kind: kind.to_string(),
        title: title.into(),
        data: Map::new(),
    }
}

fn runtime_edge(
    source: impl Into<String>,
    target: impl Into<String>,
    branch: Option<&str>,
) -> RuntimeGraphEdge {
    RuntimeGraphEdge {
        source: source.into(),
        target: target.into(),
        branch: branch.map(ToOwned::to_owned),
    }
}

fn alias_or_id(indicator: &Indicator) -> Option<String> {
    let alias = indicator.alias.trim();
    if !alias.is_empty() {
        return Some(alias.to_string());
    }
    let id = indicator.id.trim();
    if !id.is_empty() {
        Some(id.to_string())
    } else {
        None
    }
}

#[derive(Debug, Clone, Default)]
struct LegacyIndicatorMetadata {
    series_target: Option<String>,
    series_timeframe: Option<String>,
}

fn trimmed_non_empty(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToOwned::to_owned)
}

fn merge_optional_metadata(
    alias: &str,
    field: &str,
    current: &mut Option<String>,
    next: Option<String>,
) -> Result<(), String> {
    let Some(next) = next else {
        return Ok(());
    };
    if let Some(existing) = current.as_ref() {
        if existing != &next {
            return Err(format!(
                "legacy indicator alias `{alias}` is used with conflicting {field}: `{existing}` vs `{next}`"
            ));
        }
        return Ok(());
    }
    *current = Some(next);
    Ok(())
}

fn merge_legacy_indicator_metadata(
    metadata: &mut HashMap<String, LegacyIndicatorMetadata>,
    alias: &str,
    condition: &Condition,
) -> Result<(), String> {
    let entry = metadata.entry(alias.to_string()).or_default();
    merge_optional_metadata(
        alias,
        "series_target",
        &mut entry.series_target,
        trimmed_non_empty(condition.series_target.as_deref()),
    )?;
    merge_optional_metadata(
        alias,
        "series_timeframe",
        &mut entry.series_timeframe,
        trimmed_non_empty(condition.series_timeframe.as_deref()),
    )?;
    Ok(())
}

fn collect_legacy_indicator_metadata(
    strategy: &KisStrategy,
    indicator_aliases: &HashSet<String>,
) -> Result<HashMap<String, LegacyIndicatorMetadata>, String> {
    let mut metadata = HashMap::new();
    for logic_node in [
        strategy.strategy.entry.as_ref(),
        strategy.strategy.trading.as_ref(),
        strategy.strategy.exit.as_ref(),
    ]
    .into_iter()
    .flatten()
    {
        for condition in logic_node.all_conditions() {
            if indicator_aliases.contains(condition.indicator.trim()) {
                merge_legacy_indicator_metadata(
                    &mut metadata,
                    condition.indicator.trim(),
                    condition,
                )?;
            }
            for operand in [
                condition.compare_to.as_ref().or(condition.value.as_ref()),
                condition.compare_low.as_ref(),
                condition.compare_high.as_ref(),
            ] {
                if let Some(alias) = super::yaml_string(operand)
                    .filter(|alias| indicator_aliases.contains(alias.as_str()))
                {
                    merge_legacy_indicator_metadata(&mut metadata, &alias, condition)?;
                }
            }
        }
    }
    Ok(metadata)
}

fn insert_operand_from_string(
    data: &mut Map<String, Value>,
    prefix: &str,
    raw: &str,
    indicator_aliases: &HashSet<String>,
    params: &BTreeMap<String, Value>,
) -> Result<(), String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(format!("{prefix} operand is empty"));
    }
    if let Some(name) = trimmed
        .strip_prefix("$params.")
        .or_else(|| trimmed.strip_prefix('$'))
    {
        let value = params
            .get(name)
            .cloned()
            .ok_or_else(|| format!("unknown runtime param reference: {trimmed}"))?;
        data.insert(format!("{prefix}_type"), Value::String("value".to_string()));
        data.insert(format!("{prefix}_value"), value);
        return Ok(());
    }
    if super::is_price_field(trimmed) {
        data.insert(format!("{prefix}_type"), Value::String("price".to_string()));
        data.insert(
            format!("{prefix}_price_field"),
            Value::String(trimmed.to_string()),
        );
        return Ok(());
    }
    // 테마 E §1.5 Layer1: `fund.<field>` → a fundamental operand resolved from the
    // per-symbol financials (value/quality screens), not an indicator alias.
    if let Some(field) = trimmed.strip_prefix("fund.") {
        let field = field.trim();
        if !field.is_empty() {
            data.insert(
                format!("{prefix}_type"),
                Value::String("fundamental".to_string()),
            );
            data.insert(
                format!("{prefix}_fundamental_field"),
                Value::String(field.to_string()),
            );
            return Ok(());
        }
    }
    // 급등주 탐색: `session.<field>` → 당일 세션 집계 operand(고가/거래대금 등).
    if let Some(field) = trimmed.strip_prefix("session.") {
        let field = field.trim();
        if !field.is_empty() {
            data.insert(
                format!("{prefix}_type"),
                Value::String("session".to_string()),
            );
            data.insert(
                format!("{prefix}_session_field"),
                Value::String(field.to_string()),
            );
            return Ok(());
        }
    }
    // S1-5: stage-builder fill conditions expose only the stable, read-only
    // event fields that the common broker envelope guarantees. Other envelope
    // metadata remains available to advanced expression nodes.
    if let Some(field) = trimmed.strip_prefix("event.") {
        let field = field.trim();
        if matches!(field, "side" | "fill_qty" | "fill_price" | "order_id") {
            data.insert(format!("{prefix}_type"), Value::String("event".to_string()));
            data.insert(
                format!("{prefix}_event_field"),
                Value::String(field.to_string()),
            );
            return Ok(());
        }
    }
    if indicator_aliases.contains(trimmed) {
        data.insert(
            format!("{prefix}_type"),
            Value::String("indicator".to_string()),
        );
        data.insert(
            format!("{prefix}_indicator_alias"),
            Value::String(trimmed.to_string()),
        );
        return Ok(());
    }
    // Trading-date weekday (Mon=1..Sun=7); an indicator alias of the same name wins above.
    if trimmed == "weekday" {
        data.insert(format!("{prefix}_type"), Value::String("calendar".to_string()));
        data.insert(format!("{prefix}_calendar_field"), Value::String("weekday".to_string()));
        return Ok(());
    }
    if let Ok(number) = trimmed.parse::<f64>() {
        data.insert(format!("{prefix}_type"), Value::String("value".to_string()));
        data.insert(format!("{prefix}_value"), Value::from(number));
        return Ok(());
    }
    Err(format!("unsupported {prefix} operand reference: {trimmed}"))
}

fn insert_operand_from_yaml(
    data: &mut Map<String, Value>,
    prefix: &str,
    raw: &YamlValue,
    indicator_aliases: &HashSet<String>,
    params: &BTreeMap<String, Value>,
) -> Result<(), String> {
    match raw {
        YamlValue::String(text) => {
            insert_operand_from_string(data, prefix, text, indicator_aliases, params)
        }
        YamlValue::Number(_) | YamlValue::Bool(_) => {
            data.insert(format!("{prefix}_type"), Value::String("value".to_string()));
            data.insert(format!("{prefix}_value"), yaml_to_json(raw));
            Ok(())
        }
        YamlValue::Null => Err(format!("{prefix} operand cannot be null")),
        _ => Err(format!("{prefix} operand uses unsupported YAML shape")),
    }
}

fn insert_condition_right_operand(
    data: &mut Map<String, Value>,
    raw: &YamlValue,
    indicator_aliases: &HashSet<String>,
    params: &BTreeMap<String, Value>,
) -> Result<(), String> {
    let text_event = data_string(data, "left_type").as_deref() == Some("event")
        && matches!(
            data_string(data, "left_event_field").as_deref(),
            Some("side" | "order_id")
        );
    if text_event {
        if let YamlValue::String(value) = raw {
            data.insert("right_type".to_string(), Value::String("value".to_string()));
            data.insert("right_value".to_string(), Value::String(value.clone()));
            return Ok(());
        }
    }
    insert_operand_from_yaml(data, "right", raw, indicator_aliases, params)
}

fn condition_title(condition: &Condition) -> String {
    let right = condition
        .compare_to
        .as_ref()
        .or(condition.value.as_ref())
        .map(|value| match value {
            YamlValue::String(text) => text.clone(),
            _ => crate::parser::scalar_to_string(value),
        })
        .unwrap_or_else(|| "value".to_string());
    format!("{} {} {}", condition.indicator, condition.operator, right)
}

fn data_string(data: &Map<String, Value>, key: &str) -> Option<String> {
    data.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToOwned::to_owned)
}

fn apply_condition_scope_metadata(data: &mut Map<String, Value>, condition: &Condition) {
    if let Some(target) = trimmed_non_empty(condition.series_target.as_deref()) {
        data.insert("series_target".to_string(), Value::String(target.clone()));
        for prefix in CONDITION_OPERANDS {
            if data_string(data, &format!("{prefix}_type")).as_deref() == Some("price") {
                data.insert(
                    format!("{prefix}_series_target"),
                    Value::String(target.clone()),
                );
            }
        }
    }
    if let Some(timeframe) = trimmed_non_empty(condition.series_timeframe.as_deref()) {
        data.insert(
            "series_timeframe".to_string(),
            Value::String(timeframe.clone()),
        );
        for prefix in CONDITION_OPERANDS {
            if data_string(data, &format!("{prefix}_type")).as_deref() == Some("price") {
                data.insert(
                    format!("{prefix}_series_timeframe"),
                    Value::String(timeframe.clone()),
                );
            }
        }
    }
    if let Some(reference) = trimmed_non_empty(condition.candle_reference.as_deref()) {
        data.insert("candle_reference".to_string(), Value::String(reference));
    }
    if let Some(offset) = &condition.candle_offset_bars {
        // U1 preserves parameter declarations; U4 owns their resolution.
        let value = if let Some(number) = offset.as_u64() {
            Value::from(number.max(1))
        } else {
            serde_json::to_value(offset).expect("YAML parameter declaration is serializable")
        };
        data.insert("candle_offset_bars".to_string(), value);
    }
}

fn normalize_stage_action(raw: Option<&str>) -> Option<String> {
    match raw
        .map(str::trim)
        .unwrap_or_default()
        .to_ascii_lowercase()
        .as_str()
    {
        "scale_in" | "buy_more" | "add_buy" => Some("scale_in".to_string()),
        "scale_out" | "partial_sell" | "reduce" => Some("scale_out".to_string()),
        _ => None,
    }
}

fn trading_stage_action_groups(logic_node: &LogicNode) -> Result<BTreeMap<String, LogicNode>, String> {
    // scale_in/scale_out are chosen from the stage's own conditions. An action inside a
    // nested group would be dropped silently, so it is refused instead.
    for (index, child) in logic_node.groups.iter().enumerate() {
        if child.all_conditions().iter().any(|c| normalize_stage_action(c.action.as_deref()).is_some()) {
            return Err(format!("TRADING_NESTED_ACTION_UNSUPPORTED: strategy.trading.groups[{index}]"));
        }
    }
    let mut groups = BTreeMap::<String, LogicNode>::new();
    let mut common_conditions = Vec::new();
    for condition in &logic_node.conditions {
        if let Some(action) = normalize_stage_action(condition.action.as_deref()) {
            groups
                .entry(action)
                .or_insert_with(|| LogicNode {
                    logic: logic_node.logic.clone(),
                    negate: logic_node.negate,
                    conditions: Vec::new(),
                    groups: logic_node.groups.clone(),
                })
                .conditions
                .push(condition.clone());
        } else {
            common_conditions.push(condition.clone());
        }
    }

    if !common_conditions.is_empty() && !groups.is_empty() {
        for group in groups.values_mut() {
            let mut conditions = common_conditions.clone();
            conditions.append(&mut group.conditions);
            group.conditions = conditions;
        }
    }

    Ok(groups)
}

fn apply_stage_action_sizing(data: &mut Map<String, Value>, condition: &Condition) {
    let Some(basis) = trimmed_non_empty(condition.sizing_basis.as_deref()) else {
        return;
    };
    data.insert("sizing_basis".to_string(), Value::String(basis.clone()));
    if let Some(value) = condition.sizing_value {
        data.insert("sizing_value".to_string(), Value::from(value));
    }
    let Some(value) = condition
        .sizing_value
        .filter(|value| value.is_finite() && *value > 0.0)
    else {
        return;
    };
    match basis.as_str() {
        "fixed_quantity" => {
            data.insert(
                "size_mode".to_string(),
                Value::String("quantity".to_string()),
            );
            data.insert(
                "size_value".to_string(),
                Value::from(value.round().max(1.0)),
            );
        }
        "entry_quantity_pct" => {
            data.insert(
                "size_mode".to_string(),
                Value::String("fraction".to_string()),
            );
            data.insert("size_value".to_string(), Value::from(value / 100.0));
        }
        "holding_quantity_pct" => {
            data.insert(
                "size_mode".to_string(),
                Value::String("holding_fraction".to_string()),
            );
            data.insert("size_value".to_string(), Value::from(value / 100.0));
        }
        _ => {}
    }
}

fn append_strategy_logic_stage(
    stage: &str,
    group_key: Option<&str>,
    logic_node: &LogicNode,
    gate_source: Option<&str>,
    action_target: &str,
    indicator_aliases: &HashSet<String>,
    params: &BTreeMap<String, Value>,
    nodes: &mut Vec<RuntimeGraphNode>,
    edges: &mut Vec<RuntimeGraphEdge>,
) -> Result<(), String> {
    if !logic_node.has_any_condition() {
        return Ok(());
    }

    let id_prefix = group_key
        .map(|key| format!("legacy_{stage}_{key}"))
        .unwrap_or_else(|| format!("legacy_{stage}"));
    let group_id = append_logic_group(
        stage,
        &id_prefix,
        &format!("Legacy {} Logic", stage.to_uppercase()),
        logic_node,
        gate_source,
        indicator_aliases,
        params,
        nodes,
        edges,
    )?;
    edges.push(runtime_edge(&group_id, action_target, Some("true")));
    Ok(())
}

/// One `logic_group` node plus its conditions; nested `groups[]` become child
/// `logic_group` nodes wired into the parent. A group without any condition or
/// child group is still emitted so that it evaluates to false (even when negated).
fn append_logic_group(
    stage: &str,
    id_prefix: &str,
    title: &str,
    logic_node: &LogicNode,
    gate_source: Option<&str>,
    indicator_aliases: &HashSet<String>,
    params: &BTreeMap<String, Value>,
    nodes: &mut Vec<RuntimeGraphNode>,
    edges: &mut Vec<RuntimeGraphEdge>,
) -> Result<String, String> {
    let group_id = format!("{id_prefix}_group");
    let mut group = runtime_node(&group_id, "condition", title.to_string());
    group
        .data
        .insert("mode".to_string(), Value::String("logic_group".to_string()));
    group
        .data
        .insert("stage".to_string(), Value::String(stage.to_string()));
    group.data.insert(
        "logic".to_string(),
        Value::String(logic_node.logic.to_uppercase()),
    );
    group.data.insert(
        "condition_count".to_string(),
        Value::from(logic_node.conditions.len() as i64),
    );
    if logic_node.negate {
        group.data.insert("negate".to_string(), Value::Bool(true));
    }
    nodes.push(group);

    for (index, condition) in logic_node.conditions.iter().enumerate() {
        let condition_id = format!("{id_prefix}_condition_{}", index + 1);
        let mut node = runtime_node(&condition_id, "condition", condition_title(condition));
        node.data
            .insert("mode".to_string(), Value::String("condition".to_string()));
        node.data
            .insert("stage".to_string(), Value::String(stage.to_string()));
        insert_operand_from_string(
            &mut node.data,
            "left",
            &condition.indicator,
            indicator_aliases,
            params,
        )?;
        match condition.operator.as_str() {
            "between" => {
                let (Some(low), Some(high)) = (condition.compare_low.as_ref(), condition.compare_high.as_ref()) else {
                    return Err(format!("BETWEEN_BOUNDS_MISSING: legacy {stage} condition {}", index + 1));
                };
                insert_operand_from_yaml(&mut node.data, "low", low, indicator_aliases, params)?;
                insert_operand_from_yaml(&mut node.data, "high", high, indicator_aliases, params)?;
            }
            "rising" | "falling" => {}
            _ => {
                if let Some(compare_to) = condition.compare_to.as_ref().or(condition.value.as_ref()) {
                    insert_condition_right_operand(&mut node.data, compare_to, indicator_aliases, params)?;
                } else {
                    return Err(format!(
                        "legacy {stage} condition {} is missing compare_to/value",
                        index + 1
                    ));
                }
            }
        }
        node.data.insert(
            "operator".to_string(),
            Value::String(condition.operator.clone()),
        );
        for (prefix, output) in [
            ("left", &condition.output),
            ("right", &condition.compare_output),
            ("low", &condition.compare_low_output),
            ("high", &condition.compare_high_output),
        ] {
            if let Some(output) = output { node.data.insert(format!("{prefix}_output"), Value::from(output.clone())); }
        }
        if let Some(scalar) = condition.compare_scalar {
            node.data.insert("compare_scalar".into(), Value::from(scalar));
        }
        if let Some(operation) = &condition.compare_operation {
            node.data.insert("compare_operation".into(), Value::from(operation.clone()));
        }
        if condition.negate {
            node.data.insert("negate".into(), Value::Bool(true));
        }
        if let Some(temporal) = &condition.temporal {
            node.data.insert("temporal_kind".into(), Value::from(temporal.kind.clone()));
            node.data.insert("temporal_bars".into(), yaml_to_json(&temporal.bars));
        }
        for (key, value) in [("lookback_bars", &condition.lookback_bars), ("slope_bars", &condition.slope_bars)] {
            if let Some(value) = value {
                node.data.insert(key.into(), yaml_to_json(value));
            }
        }
        apply_condition_scope_metadata(&mut node.data, condition);
        nodes.push(node);
        if let Some(source) = gate_source {
            edges.push(runtime_edge(source, &condition_id, Some("true")));
        }
        edges.push(runtime_edge(&condition_id, &group_id, None));
    }

    for (index, child) in logic_node.groups.iter().enumerate() {
        // An empty child (no conditions, no groups) has no inputs of its own; gate it so it
        // is not an entry-less node that counts as reached when the gate is false.
        let empty_child = child.conditions.is_empty() && child.groups.is_empty();
        let child_id = append_logic_group(
            stage,
            &format!("{id_prefix}_g{}", index + 1),
            &format!("Legacy {} Group {}", stage.to_uppercase(), index + 1),
            child,
            gate_source,
            indicator_aliases,
            params,
            nodes,
            edges,
        )?;
        if empty_child {
            if let Some(source) = gate_source {
                edges.push(runtime_edge(source, &child_id, Some("true")));
            }
        }
        edges.push(runtime_edge(&child_id, &group_id, None));
    }
    Ok(group_id)
}

/// `id: $signal_ma_type` 처럼 지표 종류를 파라미터로 고른 표기를 실제 지표 id 로 푼다.
///
/// 값을 못 찾으면 원문(`$...`)을 그대로 돌려준다 — 호출부가 그걸 보고 오류로 알리게
/// 해서, 알 수 없는 지표가 조용히 NaN 계열이 되는 길을 막는다.
fn resolve_indicator_id(raw: &str, params: &BTreeMap<String, Value>) -> String {
    let trimmed = raw.trim();
    let Some(name) = trimmed
        .strip_prefix("$params.")
        .or_else(|| trimmed.strip_prefix('$'))
    else {
        return trimmed.to_string();
    };
    match params.get(name) {
        Some(Value::String(text)) if !text.trim().is_empty() => text.trim().to_string(),
        _ => trimmed.to_string(),
    }
}

fn legacy_alias_expression_is_executable(alias: &str) -> bool {
    let Some((name, _)) = alias.trim().split_once('(') else {
        return false;
    };
    !name.trim().is_empty() && resolve_indicator(name.trim(), "value", &BTreeMap::new()).is_some()
}

fn build_plan_from_legacy_strategy(
    strategy: &KisStrategy,
    params: &BTreeMap<String, Value>,
    state_defaults: &BTreeMap<String, Value>,
    risk: &RuntimeRiskSettings,
) -> Result<Option<RuntimeGraphPlan>, String> {
    let has_entry = strategy
        .strategy
        .entry
        .as_ref()
        .map(LogicNode::has_any_condition)
        .unwrap_or(false);
    let has_trading = strategy
        .strategy
        .trading
        .as_ref()
        .map(LogicNode::has_any_condition)
        .unwrap_or(false);
    let has_exit = strategy
        .strategy
        .exit
        .as_ref()
        .map(LogicNode::has_any_condition)
        .unwrap_or(false);
    let has_time_stop = risk.time_stop_max_bars.is_some() || risk.time_stop_max_days.is_some();
    let has_native_risk = risk.stop_loss_pct.is_some() || risk.stop_loss_atr.is_some()
        || risk.take_profit_pct.is_some() || risk.take_profit_atr.is_some() || risk.take_profit_r_multiple.is_some()
        || risk.break_even_pct.is_some()
        || has_time_stop
        || (risk.trailing_stop_pct.is_some() && risk.protection.trail.is_none());
    let has_risk = risk.stop_loss_pct.is_some() || risk.stop_loss_atr.is_some()
        || risk.take_profit_pct.is_some() || risk.take_profit_atr.is_some() || risk.take_profit_r_multiple.is_some()
        || risk.trailing_stop_pct.is_some() || risk.trailing_stop_atr.is_some()
        || risk.break_even_pct.is_some()
        || has_time_stop || risk.reentry_cooldown.is_some() || risk.max_scale_in_count.is_some()
        || risk.protection.enabled() || risk.protection.regime.is_some() || risk.max_daily_buys_per_symbol.is_some();

    if !has_entry && !has_trading && !has_exit && !has_risk {
        return Ok(None);
    }

    let mut nodes = Vec::new();
    let mut edges = Vec::new();

    let mut trigger = runtime_node("trigger_bar_close", "trigger", "Bar Close Trigger");
    trigger.data.insert(
        "trigger".to_string(),
        Value::String("bar_close".to_string()),
    );
    nodes.push(trigger);

    let indicators = strategy
        .strategy
        .indicators
        .as_ref()
        .cloned()
        .unwrap_or_default();
    let indicator_aliases = indicators
        .iter()
        .filter_map(alias_or_id)
        .collect::<HashSet<_>>();
    let indicator_metadata = collect_legacy_indicator_metadata(strategy, &indicator_aliases)?;
    for indicator in indicators {
        let Some(alias) = alias_or_id(&indicator) else {
            continue;
        };
        let mut node = runtime_node(format!("indicator_{alias}"), "indicator", alias.clone());
        node.data
            .insert("alias".to_string(), Value::String(alias.clone()));
        // 지표 **종류 자체**를 파라미터로 고른 경우(`id: $signal_ma_type` -> sma/ema)를
        // 여기서 풀어 넣는다. 종전에는 원문 `$...` 를 그대로 노드에 박아, 인터프리터의
        // `resolve_series` 가 알 수 없는 지표로 보고 전 구간 NaN 계열을 돌려줬다 —
        // 그 별칭을 쓰는 조건은 비교마다 조용히 거짓이 되어 진입/청산이 영원히 안 났다
        // (DSL 경로(`strategy.rs`)는 이미 풀고 있어 두 경로가 갈렸다).
        let indicator_id = resolve_indicator_id(&indicator.id, params);
        if indicator_id.starts_with('$') {
            return Err(format!(
                "지표 `{alias}` 의 종류가 파라미터 `{}` 로 지정됐지만 값을 찾을 수 없습니다. \
                 {EMPTY_INDICATOR_SERIES_RISK}",
                indicator_id.trim_start_matches('$'),
            ));
        }
        let output = indicator.output.as_deref().unwrap_or("value");
        let resolved_params = indicator
            .params
            .iter()
            .map(|(key, value)| (key.clone(), yaml_to_json(value)))
            .collect::<BTreeMap<_, _>>();
        if resolve_indicator(&indicator_id, output, &resolved_params).is_none() {
            if resolve_indicator(&indicator_id, "value", &resolved_params).is_some() {
                return Err(format!("OUTPUT_UNSUPPORTED: indicators.{alias}.output={output}"));
            }
            // 오래된 전략은 `id: ma_short`, `alias: ma(20)`처럼 실행 가능한 DSL
            // 식을 alias에 직접 넣기도 한다. 그 경우에는 기존 DSL 폴백으로 보내되,
            // alias까지 실행 불가능한 지표는 조립 단계에서 반드시 막는다.
            if legacy_alias_expression_is_executable(&alias) {
                return Err(format!(
                    "legacy indicator alias fallback required for `{alias}` (`{indicator_id}`)"
                ));
            }
            return Err(format!(
                "INDICATOR_UNSUPPORTED: 지표 `{alias}`(`{indicator_id}`)는 현재 실행 엔진이 계산할 수 없습니다. \
                 {EMPTY_INDICATOR_SERIES_RISK}"
            ));
        }
        node.data
            .insert("indicator_id".to_string(), Value::String(indicator_id));
        node.data.insert(
            "params".to_string(),
            Value::Object(
                indicator
                    .params
                    .iter()
                    .map(|(key, value)| (key.clone(), yaml_to_json(value)))
                    .collect(),
            ),
        );
        node.data
            .insert("output".to_string(), Value::String(output.to_string()));
        if is_benchmark_indicator_id(
            node.data
                .get("indicator_id")
                .and_then(Value::as_str)
                .unwrap_or_default(),
        ) {
            node.data.insert(
                "benchmark_target".to_string(),
                Value::String(
                    indicator
                        .benchmark_target
                        .as_deref()
                        .map(normalize_series_target)
                        .unwrap_or_else(|| "auto".to_string()),
                ),
            );
        }
        if let Some(metadata) = indicator_metadata.get(&alias) {
            if let Some(target) = metadata.series_target.as_ref() {
                node.data
                    .insert("series_target".to_string(), Value::String(target.clone()));
            }
            if let Some(timeframe) = metadata.series_timeframe.as_ref() {
                node.data.insert(
                    "series_timeframe".to_string(),
                    Value::String(timeframe.clone()),
                );
            }
        }
        nodes.push(node);
        edges.push(runtime_edge(
            "trigger_bar_close",
            format!("indicator_{alias}"),
            None,
        ));
    }

    if has_entry {
        let mut entry_gate =
            runtime_node("entry_position_gate", "condition", "Entry Position Gate");
        entry_gate
            .data
            .insert("mode".to_string(), Value::String("expression".to_string()));
        entry_gate.data.insert(
            "expression".to_string(),
            Value::String("state.position_state == \"flat\"".to_string()),
        );
        entry_gate
            .data
            .insert("stage".to_string(), Value::String("entry".to_string()));
        nodes.push(entry_gate);
        nodes.push(runtime_node("action_buy", "action", "Buy"));
        if let Some(node) = nodes.last_mut() {
            node.data
                .insert("action".to_string(), Value::String("buy".to_string()));
            node.data
                .insert("stage".to_string(), Value::String("entry".to_string()));
        }
        append_strategy_logic_stage(
            "entry",
            None,
            strategy.strategy.entry.as_ref().expect("entry checked"),
            Some("entry_position_gate"),
            "action_buy",
            &indicator_aliases,
            params,
            &mut nodes,
            &mut edges,
        )?;
    }

    if has_trading || has_exit || has_risk {
        let mut node = runtime_node("trading_window", "flow", "Trading Window");
        node.data.insert(
            "flow".to_string(),
            Value::String("trading_window".to_string()),
        );
        nodes.push(node);
        edges.push(runtime_edge("trigger_bar_close", "trading_window", None));
    }

    if has_trading {
        let trading_logic = strategy.strategy.trading.as_ref().expect("trading checked");
        let action_groups = trading_stage_action_groups(trading_logic)?;
        if action_groups.is_empty() {
            let mut manage = runtime_node("action_manage", "action", "Manage");
            manage
                .data
                .insert("action".to_string(), Value::String("set_state".to_string()));
            manage
                .data
                .insert("stage".to_string(), Value::String("trading".to_string()));
            nodes.push(manage);
            append_strategy_logic_stage(
                "trading",
                None,
                trading_logic,
                Some("trading_window"),
                "action_manage",
                &indicator_aliases,
                params,
                &mut nodes,
                &mut edges,
            )?;
        } else {
            for (action, action_logic) in action_groups {
                let action_id = format!("action_{action}");
                let sizing_condition = action_logic
                    .conditions
                    .iter()
                    .find(|condition| {
                        normalize_stage_action(condition.action.as_deref()).as_deref()
                            == Some(action.as_str())
                    })
                    .expect("action group contains at least one action condition");
                let mut action_node = runtime_node(
                    &action_id,
                    "action",
                    if action == "scale_out" {
                        "Scale Out"
                    } else {
                        "Scale In"
                    },
                );
                action_node
                    .data
                    .insert("action".to_string(), Value::String(action.clone()));
                action_node
                    .data
                    .insert("stage".to_string(), Value::String("trading".to_string()));
                apply_stage_action_sizing(&mut action_node.data, sizing_condition);
                nodes.push(action_node);
                append_strategy_logic_stage(
                    "trading",
                    Some(&action),
                    &action_logic,
                    Some("trading_window"),
                    &action_id,
                    &indicator_aliases,
                    params,
                    &mut nodes,
                    &mut edges,
                )?;
            }
        }
    }

    if has_exit || has_native_risk {
        let mut sell = runtime_node("action_sell", "action", "Sell");
        sell.data
            .insert("action".to_string(), Value::String("sell".to_string()));
        sell.data
            .insert("stage".to_string(), Value::String("exit".to_string()));
        nodes.push(sell);
    }

    if has_exit {
        append_strategy_logic_stage(
            "exit",
            None,
            strategy.strategy.exit.as_ref().expect("exit checked"),
            Some("trading_window"),
            "action_sell",
            &indicator_aliases,
            params,
            &mut nodes,
            &mut edges,
        )?;
    }

    for (rule, enabled) in [
        ("stop_loss", risk.stop_loss_pct.is_some() || risk.stop_loss_atr.is_some()),
        ("take_profit", risk.take_profit_pct.is_some() || risk.take_profit_atr.is_some() || risk.take_profit_r_multiple.is_some()),
        ("trailing_stop", risk.trailing_stop_pct.is_some() && risk.protection.trail.is_none()),
        ("break_even", risk.break_even_pct.is_some()),
        ("time_stop", has_time_stop),
    ] {
        if !enabled {
            continue;
        }
        let risk_id = format!("risk_{rule}");
        let mut node = runtime_node(&risk_id, "risk", format!("{rule} risk"));
        node.data
            .insert("rule".to_string(), Value::String(rule.to_string()));
        nodes.push(node);
        edges.push(runtime_edge("trading_window", &risk_id, Some("true")));
        edges.push(runtime_edge(&risk_id, "action_sell", Some("true")));
    }

    let entrypoints = single_entrypoint_for_nodes("bar_close", &nodes);
    prepare_condition_outputs(&mut nodes)?;
    validate_watch_bot_nodes(params, "bar_close", &entrypoints, &nodes, &edges, risk)?;
    Ok(build_plan(
        "bar_close".to_string(),
        params.clone(),
        state_defaults.clone(),
        risk.clone(),
        nodes,
        edges,
    ))
}

pub(crate) fn build_plan(
    entry_trigger: String,
    params: BTreeMap<String, Value>,
    state_defaults: BTreeMap<String, Value>,
    risk: RuntimeRiskSettings,
    nodes: Vec<RuntimeGraphNode>,
    edges: Vec<RuntimeGraphEdge>,
) -> Option<RuntimeGraphPlan> {
    let entrypoints = single_entrypoint_for_nodes(&entry_trigger, &nodes);
    build_plan_with_entrypoints(
        entry_trigger,
        entrypoints,
        params,
        state_defaults,
        risk,
        nodes,
        edges,
    )
}

fn single_entrypoint_for_nodes(
    entry_trigger: &str,
    nodes: &[RuntimeGraphNode],
) -> Vec<RuntimeGraphEntrypoint> {
    let trigger_node_id = nodes
        .iter()
        .find(|node| {
            node.kind == "trigger"
                && read_json_string(node.data.get("trigger"))
                    .as_deref()
                    .unwrap_or(entry_trigger)
                    .eq_ignore_ascii_case(entry_trigger.trim())
        })
        .or_else(|| nodes.iter().find(|node| node.kind == "trigger"))
        .map(|node| node.id.clone())
        .unwrap_or_else(|| "trigger_bar_close".to_string());
    vec![RuntimeGraphEntrypoint {
        id: trigger_node_id,
        trigger: entry_trigger.to_string(),
    }]
}

pub(crate) fn build_plan_with_entrypoints(
    entry_trigger: String,
    entrypoints: Vec<RuntimeGraphEntrypoint>,
    params: BTreeMap<String, Value>,
    state_defaults: BTreeMap<String, Value>,
    risk: RuntimeRiskSettings,
    nodes: Vec<RuntimeGraphNode>,
    edges: Vec<RuntimeGraphEdge>,
) -> Option<RuntimeGraphPlan> {
    if nodes.is_empty() {
        return None;
    }

    let mut node_map = HashMap::new();
    let mut incoming = HashMap::<String, Vec<RuntimeGraphEdge>>::new();
    let mut outgoing = HashMap::<String, Vec<RuntimeGraphEdge>>::new();

    for node in nodes {
        node_map.insert(node.id.clone(), node);
    }
    for edge in edges {
        incoming
            .entry(edge.target.clone())
            .or_default()
            .push(edge.clone());
        outgoing.entry(edge.source.clone()).or_default().push(edge);
    }
    link_indicator_sources(&mut node_map, &params);

    let entry_trigger = if entry_trigger.trim().is_empty() {
        "bar_close".to_string()
    } else {
        entry_trigger.trim().to_ascii_lowercase()
    };
    let entrypoints = if entrypoints.is_empty() {
        vec![RuntimeGraphEntrypoint {
            id: "trigger_bar_close".to_string(),
            trigger: entry_trigger.clone(),
        }]
    } else {
        entrypoints
            .into_iter()
            .map(|entrypoint| RuntimeGraphEntrypoint {
                id: entrypoint.id.trim().to_string(),
                trigger: entrypoint.trigger.trim().to_ascii_lowercase(),
            })
            .collect()
    };

    Some(RuntimeGraphPlan {
        entrypoints,
        params,
        state_defaults,
        risk,
        // 전략 기본 진입 크기는 조립 뒤 `build_plan_from_strategy` 가 채운다 —
        // `build_plan` 은 그래프 조각만 알고 전략 문서를 모른다.
        position_sizing: None,
        order: None,
        nodes: node_map,
        incoming,
        outgoing,
    })
}

fn validate_graph_trigger(trigger: &str) -> Result<(), String> {
    let normalized = trigger.trim().to_ascii_lowercase();
    if !WATCH_BOT_GRAPH_TRIGGERS.contains(&normalized.as_str()) {
        return Err(format!(
            "watch-bot graph runtime does not support trigger `{trigger}`; supported triggers: {}",
            WATCH_BOT_GRAPH_TRIGGERS.join(", ")
        ));
    }
    Ok(())
}

fn prepare_condition_outputs(nodes: &mut Vec<RuntimeGraphNode>) -> Result<(), String> {
    let sources: HashMap<_, _> = nodes.iter().filter(|n| n.kind == "indicator")
        .filter_map(|n| data_string(&n.data, "alias").map(|alias| (alias, n.clone()))).collect();
    let mut selected = Vec::new();
    for node in nodes.iter_mut().filter(|n| n.kind == "condition") {
        for prefix in CONDITION_OPERANDS {
            if data_string(&node.data, &format!("{prefix}_type")).as_deref() != Some("indicator") { continue; }
            let alias = data_string(&node.data, &format!("{prefix}_indicator_alias")).unwrap_or_default();
            let Some(source) = sources.get(&alias) else { return Err(format!("REFERENCE_UNKNOWN: {}.{prefix}={alias}", node.id)); };
            let Some(output) = data_string(&node.data, &format!("{prefix}_output")) else { continue; };
            if source.data.get("output").and_then(Value::as_str).unwrap_or("value") == output { continue; }
            let id = data_string(&source.data, "indicator_id").unwrap_or_default();
            let params = source.data.get("params").and_then(Value::as_object).map(|p| p.iter().map(|(k,v)| (k.clone(),v.clone())).collect()).unwrap_or_default();
            if resolve_indicator(&id, &output, &params).is_none() { return Err(format!("OUTPUT_UNSUPPORTED: {}.{prefix}_output={output}", node.id)); }
            let mut variant = source.clone();
            // Do not overwrite a user alias with a selected-output cache entry.
            let cache_alias = format!("{alias}:{output}");
            if sources.contains_key(&cache_alias) { return Err(format!("REFERENCE_AMBIGUOUS: {cache_alias}")); }
            variant.id = format!("{}:{output}", source.id);
            variant.data.insert("alias".into(), Value::from(cache_alias.clone()));
            variant.data.insert("output".into(), Value::from(output));
            node.data.insert(format!("{prefix}_indicator_alias"), Value::from(cache_alias));
            if !selected.iter().any(|n: &RuntimeGraphNode| n.id == variant.id) { selected.push(variant); }
        }
    }
    nodes.extend(selected);
    Ok(())
}

/// #130: 그래프 `risk` 노드는 짝이 되는 설정이 있어야 한다. 설정이 없으면 노드가 조용히
/// 영원히 거짓(청산 안 함)이 되므로 조립 단계에서 거절한다.
fn validate_risk_node_pairing(node: &RuntimeGraphNode, risk: &RuntimeRiskSettings) -> Result<(), String> {
    let missing = |what: &str| format!("RISK_NODE_CONFIG_MISSING: graph.nodes.{}: {what}", node.id);
    let Some(rule) = read_json_string(node.data.get("rule")) else {
        return Err(missing("data.rule"));
    };
    let configured = match rule.as_str() {
        "stop_loss" => risk.stop_loss_pct.is_some() || risk.stop_loss_atr.is_some(),
        "take_profit" => risk.take_profit_pct.is_some() || risk.take_profit_atr.is_some() || risk.take_profit_r_multiple.is_some(),
        "trailing_stop" => risk.trailing_stop_pct.is_some() || risk.trailing_stop_atr.is_some(),
        "break_even" => risk.break_even_pct.is_some(),
        "time_stop" => ["max_bars", "max_days"].iter().any(|k| value_as_f64(node.data.get(*k)).is_some_and(|v| v.is_finite() && v >= 1.0))
            || risk.time_stop_max_bars.is_some() || risk.time_stop_max_days.is_some(),
        "time_window_guard" => ["after", "before"].iter().any(|k| read_json_string(node.data.get(*k)).is_some()),
        _ => return Err(missing("data.rule")),
    };
    if configured { Ok(()) } else { Err(missing(&format!("rule={rule}"))) }
}

fn node_source_param(node: &RuntimeGraphNode, effective_params: &BTreeMap<String, Value>) -> Option<String> {
    node.data
        .get("params")
        .and_then(Value::as_object)
        .and_then(|params| params.get("source"))
        .map(|value| super::interpreter::resolve_param_value(value, effective_params))
        .and_then(|value| value.as_str().map(|text| text.trim().to_string()))
        .filter(|text| !text.is_empty())
}

/// Unknown / cross-series / cyclic indicator `source` aliases fail the plan.
fn validate_indicator_node_sources(
    effective_params: &BTreeMap<String, Value>,
    nodes: &[RuntimeGraphNode],
) -> Result<(), String> {
    let indicators = nodes.iter().filter(|node| node.kind == "indicator").collect::<Vec<_>>();
    let aliases = indicators
        .iter()
        .map(|node| read_json_string(node.data.get("alias")).unwrap_or_else(|| node.id.clone()))
        .collect::<Vec<_>>();
    let ids = indicators
        .iter()
        .map(|node| read_json_string(node.data.get("indicator_id")).unwrap_or_default())
        .collect::<Vec<_>>();
    let sources = indicators
        .iter()
        .map(|node| node_source_param(node, effective_params))
        .collect::<Vec<_>>();
    let decls = indicators
        .iter()
        .enumerate()
        .map(|(i, node)| {
            let series = node_series_ref(node, "");
            crate::indicator_map::SourceDecl {
                alias: aliases[i].as_str(),
                source: sources[i].as_deref(),
                indicator_id: ids[i].as_str(),
                series_explicit: ["series_target", "series_timeframe"]
                    .iter()
                    .any(|key| read_json_string(node.data.get(*key)).is_some_and(|v| !v.trim().is_empty())),
                series: format!("{}@{}", series.target, series.timeframe),
                path: format!("graph.nodes.{}.data.params", node.id),
            }
        })
        .collect::<Vec<_>>();
    crate::indicator_map::validate_source_graph(&decls)
}

/// Embeds each source parent (recursively) into the child's `source_node` so the
/// interpreter can evaluate chains from the child alone, in dependency order,
/// without a shared mutable cache (replay prefix paths included). Chains were
/// validated acyclic by `validate_indicator_node_sources`.
fn link_indicator_sources(node_map: &mut HashMap<String, RuntimeGraphNode>, params: &BTreeMap<String, Value>) {
    fn embed(
        alias: &str,
        by_alias: &HashMap<String, Map<String, Value>>,
        params: &BTreeMap<String, Value>,
        depth: usize,
    ) -> Option<Map<String, Value>> {
        if depth > 32 {
            return None;
        }
        let mut data = by_alias.get(alias)?.clone();
        let parent = data
            .get("params")
            .and_then(Value::as_object)
            .and_then(|p| p.get("source"))
            .map(|value| super::interpreter::resolve_param_value(value, params))
            .and_then(|value| value.as_str().map(|text| text.trim().to_string()))
            .filter(|text| !text.is_empty() && !crate::indicator_map::is_builtin_source(text));
        if let Some(parent) = parent {
            if let Some(parent_data) = embed(&parent, by_alias, params, depth + 1) {
                data.insert("source_node".to_string(), Value::Object(parent_data));
            }
        }
        Some(data)
    }
    let by_alias = node_map
        .values()
        .filter(|node| node.kind == "indicator")
        .filter_map(|node| Some((read_json_string(node.data.get("alias"))?, node.data.clone())))
        .collect::<HashMap<_, _>>();
    for node in node_map.values_mut().filter(|node| node.kind == "indicator") {
        let Some(alias) = read_json_string(node.data.get("alias")) else { continue };
        if let Some(mut linked) = embed(&alias, &by_alias, params, 0) {
            if let Some(parent) = linked.remove("source_node") {
                node.data.insert("source_node".to_string(), parent);
            }
        }
    }
}

fn validate_watch_bot_nodes(
    effective_params: &BTreeMap<String, Value>,
    entry_trigger: &str,
    entrypoints: &[RuntimeGraphEntrypoint],
    nodes: &[RuntimeGraphNode],
    edges: &[RuntimeGraphEdge],
    risk: &RuntimeRiskSettings,
) -> Result<(), String> {
    validate_graph_trigger(entry_trigger)?;
    validate_indicator_node_sources(effective_params, nodes)?;
    let node_ids = nodes.iter().map(|node| node.id.as_str()).collect::<HashSet<_>>();
    for edge in edges {
        if !node_ids.contains(edge.source.as_str()) || !node_ids.contains(edge.target.as_str()) {
            return Err(format!(
                "GRAPH_EDGE_ENDPOINT_MISSING: {} -> {}",
                edge.source, edge.target
            ));
        }
    }
    let edge_sources = edges.iter().map(|edge| edge.source.as_str()).collect::<HashSet<_>>();
    let trigger_nodes = nodes
        .iter()
        .filter(|node| node.kind == "trigger")
        .map(|node| (node.id.as_str(), node))
        .collect::<HashMap<_, _>>();
    let mut seen_entrypoints = HashSet::new();
    for entrypoint in entrypoints {
        if entrypoint.id.trim().is_empty() {
            return Err("watch-bot graph entrypoint id is required".to_string());
        }
        if !seen_entrypoints.insert(entrypoint.id.as_str()) {
            return Err(format!(
                "watch-bot graph entrypoint id `{}` is duplicated",
                entrypoint.id
            ));
        }
        validate_graph_trigger(&entrypoint.trigger)?;
        let Some(node) = trigger_nodes.get(entrypoint.id.as_str()) else {
            return Err(format!(
                "watch-bot graph entrypoint `{}` does not match a trigger node id",
                entrypoint.id
            ));
        };
        let node_trigger = read_json_string(node.data.get("trigger"))
            .unwrap_or_else(|| entrypoint.trigger.clone());
        if !node_trigger.eq_ignore_ascii_case(&entrypoint.trigger) {
            return Err(format!(
                "watch-bot graph entrypoint `{}` declares `{}` but its trigger node declares `{}`",
                entrypoint.id, entrypoint.trigger, node_trigger
            ));
        }
    }
    for node in nodes {
        match node.kind.as_str() {
            "trigger" => {
                let trigger = read_json_string(node.data.get("trigger"))
                    .unwrap_or_else(|| entry_trigger.to_string());
                validate_graph_trigger(&trigger)?;
            }
            // 나가는 간선이 없는 risk 노드(빌더의 표시용 `risk_rules`)는 어떤 주문도 일으키거나
            // 막지 못한다("runtime reads the top-level risk"). 청산 판정에 쓰이는 노드만 짝을 본다.
            "risk" if edge_sources.contains(node.id.as_str()) => validate_risk_node_pairing(node, risk)?,
            "risk" => {}
            // 지표 노드가 **실행 가능한지** 조립 단계에서 확인한다.
            //
            // 레거시(스테이지) 경로는 노드를 만들기 전에 이미 같은 검사를 하지만,
            // `build_plan_from_builder_state` 와 명시적 `strategy.graph` 로 들어온
            // 그래프에는 여기가 유일한 관문이다. 통과시키면 인터프리터의
            // `dsl::resolve_series` 가 모르는 이름에 전 구간 NaN 을 돌려주고, 그
            // 별칭을 쓰는 조건이 비교마다 조용히 거짓이 되어 진입·청산이 영원히
            // 안 난다(2026-08-18 워치봇 15,228 사이클 0주문의 그 실패형).
            "indicator" => {
                let alias =
                    read_json_string(node.data.get("alias")).unwrap_or_else(|| node.id.clone());
                let indicator_id =
                    read_json_string(node.data.get("indicator_id")).unwrap_or_default();
                if indicator_id.is_empty() {
                    return Err(format!(
                        "지표 노드 `{alias}` 에 indicator_id 가 없습니다. \
                         {EMPTY_INDICATOR_SERIES_RISK}"
                    ));
                }
                let output = read_json_string(node.data.get("output"))
                    .unwrap_or_else(|| "value".to_string());
                // Validate the same effective values used by the interpreter before activation.
                let params = node
                    .data
                    .get("params")
                    .and_then(Value::as_object)
                    .map(|map| {
                        map.iter()
                            .map(|(key, value)| (key.clone(),
                                super::interpreter::resolve_param_value(value, effective_params)))
                            .collect::<BTreeMap<_, _>>()
                    })
                    .unwrap_or_default();
                crate::indicator_map::validate_indicator_params(
                    &indicator_id, &output, &params, &format!("graph.nodes.{}.data.params", node.id), false)?;
                crate::c1_preparation::requirements::validate_u36_builder(
                    &indicator_id, &output, &params, &format!("graph.nodes.{}.data.params", node.id))?;
                if resolve_indicator(&indicator_id, &output, &params).is_none() {
                    let reason = if resolve_indicator(&indicator_id, "value", &params).is_some() { "OUTPUT_UNSUPPORTED" } else { "INDICATOR_UNSUPPORTED" };
                    return Err(format!(
                        "{reason}: 지표 `{alias}`(`{indicator_id}`)는 현재 실행 엔진이 계산할 수 없습니다. \
                         {EMPTY_INDICATOR_SERIES_RISK}"
                    ));
                }
            }
            "condition" => {
                let mode = read_json_string(node.data.get("mode"))
                    .unwrap_or_else(|| "condition".to_string());
                if mode == "condition" {
                    crate::parser::normalization::operator_normalization(
                        &serde_yaml::Value::from(read_json_string(node.data.get("operator")).unwrap_or_default()),
                        &format!("graph.nodes.{}.operator", node.id))?;
                    if node.data.get("compare_scalar").is_some_and(|v| !v.is_number())
                        || node.data.get("compare_operation").is_some_and(|v| !v.is_string()) {
                        return Err(format!("COMPARE_OPERATION_INVALID: graph.nodes.{}", node.id));
                    }
                    crate::parser::normalization::validate_scalar(
                        node.data.get("compare_scalar").and_then(Value::as_f64),
                        node.data.get("compare_operation").and_then(Value::as_str), &node.id)?;
                }
                if mode == "expression" {
                    if let Some(raw) = read_json_string(node.data.get("expression")) {
                        super::expression::validate_expression(&raw).map_err(|error| {
                            format!("node `{}` data.expression is not a valid expression: {error}", node.id)
                        })?;
                    }
                }
                if !matches!(mode.as_str(), "condition" | "expression" | "logic_group") {
                    return Err(format!(
                        "watch-bot graph runtime does not support condition mode `{mode}` on node {}",
                        node.id
                    ));
                }
            }
            "flow" => {
                let flow =
                    read_json_string(node.data.get("flow")).unwrap_or_else(|| "if".to_string());
                if !matches!(
                    flow.as_str(),
                    "if" | "gate" | "parallel" | "merge" | "trading_window" | "cooldown" | "loop"
                ) {
                    return Err(format!(
                        "watch-bot graph runtime does not support flow `{flow}` on node {}",
                        node.id
                    ));
                }
            }
            "action" => {
                let action = read_json_string(node.data.get("action")).unwrap_or_default();
                if !matches!(
                    action.as_str(),
                    "buy" | "sell" | "set_state" | "scale_in" | "scale_out"
                ) {
                    return Err(format!(
                        "watch-bot graph runtime does not support action `{action}` on node {}",
                        node.id
                    ));
                }
            }
            "state" => {
                let state_action = read_json_string(node.data.get("state_action"));
                if let Some(raw) = read_json_string(node.data.get("write_expression")) {
                    super::expression::validate_expression(&raw).map_err(|error| {
                        format!("node `{}` data.write_expression is not a valid expression: {error}", node.id)
                    })?;
                }
                let has_legacy_state = node.data.get("state").is_some();
                if state_action.as_deref() == Some("read")
                    || state_action.as_deref() == Some("write")
                    || has_legacy_state
                {
                    continue;
                }
                return Err(format!(
                    "watch-bot graph runtime expects state node {} to declare state_action or legacy state value",
                    node.id
                ));
            }
            other => {
                return Err(format!(
                    "watch-bot graph runtime does not support node kind `{other}` on node {}",
                    node.id
                ));
            }
        }
    }
    Ok(())
}

fn validate_node_data_keys<'a>(kind: &str, keys: impl Iterator<Item = &'a String>, path: &str) -> Result<(), String> {
    let allowed = crate::parser::normalization::node_data_keys(kind, path)?;
    for key in keys {
        if !allowed.split_whitespace().any(|known| known == key) {
            return Err(format!("UNKNOWN_EXECUTION_KEY: {path}.data.{key}"));
        }
    }
    Ok(())
}

pub fn build_plan_from_builder_state(
    state: &Value,
    overrides: &BTreeMap<String, Value>,
) -> Result<Option<RuntimeGraphPlan>, String> {
    // BuilderState keeps YAML strategy.state.scope at top-level `stateScope`
    // (frontend types/builder.ts); there is no algorithm.scope field.
    if state.get("stateScope").filter(|s| !s.is_null()).is_some_and(|s| s.as_str() != Some("per_symbol")) {
        return Err("STATE_SEMANTICS_UNRESOLVED: builder_state.stateScope".into());
    }
    if let Some(variables) = state["algorithm"]["stateVariables"].as_array() {
        for (i,var) in variables.iter().enumerate() {
            if var.get("scope").is_some_and(|s| s.as_str() != Some("per_symbol")) {
                return Err(format!("STATE_SEMANTICS_UNRESOLVED: builder_state.algorithm.stateVariables[{i}].scope"));
            }
        }
    }
    let graph = state
        .get("algorithm")
        .and_then(|value| value.get("graph"))
        .and_then(Value::as_object)
        .ok_or_else(|| "builder_state.algorithm.graph is missing".to_string())?;
    let mut nodes = graph
        .get("nodes")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|node| {
            let id = read_json_string(node.get("id"))?;
            let kind = read_json_string(node.get("kind")).unwrap_or_default();
            let title = read_json_string(node.get("title")).unwrap_or_else(|| id.clone());
            Some(RuntimeGraphNode {
                id,
                kind,
                title,
                data: json_object(node.get("data")),
            })
        })
        .collect::<Vec<_>>();
    for (i, node) in nodes.iter_mut().enumerate() {
        // legacy_candlestick_decoration_normalization (legacy 캔들 장식 key 제거).
        if node.kind == "condition" {
            for key in crate::parser::normalization::LEGACY_CANDLESTICK_DECORATION_KEYS {
                node.data.remove(key);
            }
        }
        for key in crate::parser::normalization::legacy_builder_decoration_keys(&node.kind).split_whitespace() {
            node.data.remove(key);
        }
        validate_node_data_keys(&node.kind, node.data.keys(), &format!("builder_state.algorithm.graph.nodes[{i}]"))?;
        if node.kind == "state" && node.data.get("write_mode").is_some_and(|m| !matches!(m.as_str(), Some("overwrite" | "stamp_once"))) {
            return Err(format!("STATE_SEMANTICS_UNRESOLVED: builder_state.algorithm.graph.nodes[{i}].data.write_mode"));
        }
    }
    let mut edges = graph
        .get("edges")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|edge| {
            let source = read_json_string(edge.get("source"))?;
            let target = read_json_string(edge.get("target"))?;
            Some(RuntimeGraphEdge {
                source,
                target,
                branch: read_json_string(edge.get("branch")),
            })
        })
        .collect::<Vec<_>>();
    let entry_trigger =
        read_json_string(graph.get("entryTrigger")).unwrap_or_else(|| "bar_close".to_string());
    if !nodes.iter().any(|node| node.kind == "trigger") {
        let trigger_id = format!("trigger_{}", entry_trigger.trim().to_ascii_lowercase());
        let targets = edges
            .iter()
            .map(|edge| edge.target.as_str())
            .collect::<HashSet<_>>();
        let roots = nodes
            .iter()
            .filter(|node| !targets.contains(node.id.as_str()))
            .map(|node| node.id.clone())
            .collect::<Vec<_>>();
        nodes.push(RuntimeGraphNode {
            id: trigger_id.clone(),
            kind: "trigger".to_string(),
            title: entry_trigger.clone(),
            data: Map::from_iter([("trigger".to_string(), Value::String(entry_trigger.clone()))]),
        });
        edges.extend(roots.into_iter().map(|target| RuntimeGraphEdge {
            source: trigger_id.clone(),
            target,
            branch: None,
        }));
    }
    let mut entrypoints = graph
        .get("entrypoints")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|entrypoint| {
            Some(RuntimeGraphEntrypoint {
                id: read_json_string(entrypoint.get("id"))?,
                trigger: read_json_string(entrypoint.get("trigger"))?,
            })
        })
        .collect::<Vec<_>>();
    if entrypoints.is_empty() {
        entrypoints = single_entrypoint_for_nodes(&entry_trigger, &nodes);
    }
    prepare_condition_outputs(&mut nodes)?;
    let params = collect_builder_params(state, overrides);
    let risk = collect_builder_risk_settings(state)?;
    validate_watch_bot_nodes(&params, &entry_trigger, &entrypoints, &nodes, &edges, &risk)?;
    Ok(build_plan_with_entrypoints(
        entry_trigger,
        entrypoints,
        params,
        collect_builder_state_defaults(state),
        risk,
        nodes,
        edges,
    ))
}

/// O1: 지정가·스톱의 가격 오프셋.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum OrderOffset { Pct(f64), Ticks(i64) }

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum StrategyOrderKind { Limit, Stop }

/// O1: `strategy.order`(limit·stop). market·생략은 규칙이 없다(`None`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StrategyOrderRule {
    pub kind: StrategyOrderKind,
    pub offset: OrderOffset,
    /// `time_in_force: DAY` 면 같은 거래일 안의 다음 봉으로 이월, 아니면(BAR) 다음 1봉만 유효.
    pub day: bool,
}

/// O1: 직접 만든 `KisStrategy`도 파서와 같은 규칙으로 검사한다(조용히 market 으로 내리지 않는다).
pub fn validate_strategy_order(strategy: &KisStrategy) -> Result<Option<StrategyOrderRule>, String> {
    let Some(order) = strategy.strategy.order.as_ref() else { return Ok(None) };
    let invalid = |field: &str| format!("ORDER_FIELD_INVALID: strategy.order.{field}");
    let kind = order.order_type.as_deref().map(|v| v.trim().to_ascii_lowercase()).unwrap_or_else(|| "market".into());
    let tif = order.time_in_force.as_deref().map(|v| v.trim().to_ascii_uppercase());
    if let Some(pct) = order.offset_pct {
        if !pct.is_finite() || !(-20.0..=20.0).contains(&pct) { return Err(invalid("offset_pct")); }
    }
    if let Some(ticks) = order.offset_ticks {
        if !(-500..=500).contains(&ticks) { return Err(invalid("offset_ticks")); }
    }
    if tif.as_deref().is_some_and(|v| !matches!(v, "BAR" | "DAY")) { return Err(invalid("time_in_force")); }
    let kind = match kind.as_str() {
        "market" => {
            if order.offset_pct.is_some() { return Err(invalid("offset_pct")); }
            if order.offset_ticks.is_some() { return Err(invalid("offset_ticks")); }
            if tif.is_some() { return Err(invalid("time_in_force")); }
            return Ok(None);
        }
        "limit" => StrategyOrderKind::Limit,
        "stop" => StrategyOrderKind::Stop,
        _ => return Err(invalid("type")),
    };
    if order.offset_pct.is_some() && order.offset_ticks.is_some() { return Err(invalid("offset_ticks")); }
    let offset = match (order.offset_pct, order.offset_ticks) {
        (Some(pct), None) => OrderOffset::Pct(pct),
        (None, Some(ticks)) => OrderOffset::Ticks(ticks),
        _ => OrderOffset::Pct(0.0),
    };
    if kind == StrategyOrderKind::Stop {
        let missing_or_zero = matches!(offset, OrderOffset::Pct(p) if p == 0.0) || matches!(offset, OrderOffset::Ticks(0));
        if missing_or_zero {
            return Err(invalid(if order.offset_ticks.is_some() { "offset_ticks" } else { "offset_pct" }));
        }
    }
    Ok(Some(StrategyOrderRule { kind, offset, day: tif.as_deref() == Some("DAY") }))
}

/// 전략 문서의 `position_sizing` 을 검증해 진입 크기 규칙으로 바꾼다(#130).
/// 생략·null 만 `None`(미지정, 주문 가능 전액)이다. 존재하는데 유효하지 않으면
/// 조용히 `None` 으로 삼키지 않고 오류를 돌려준다.
pub fn validate_position_sizing(strategy: &KisStrategy) -> Result<Option<PositionSizingRule>, String> {
    let Some(sizing) = strategy.strategy.position_sizing.as_ref() else {
        return Ok(None);
    };
    let invalid = |field: &str| format!("POSITION_SIZING_INVALID: strategy.position_sizing.{field}");
    let positive = |v: f64| v.is_finite() && v > 0.0;
    if sizing.fixed_cash.is_some_and(|v| !positive(v)) {
        return Err(invalid("fixed_cash"));
    }
    if sizing.value.is_some_and(|v| !positive(v)) {
        return Err(invalid("value"));
    }
    let basis = sizing.basis.as_deref();
    if basis.is_some_and(|b| crate::parser::normalization::canonical_sizing_basis(b).is_none()) {
        return Err(invalid("basis"));
    }
    match (basis, sizing.value) {
        (None, Some(_)) => return Err(invalid("basis")),
        (Some(_), None) => return Err(invalid("value")),
        (None, None) if sizing.fixed_cash.is_none() => return Err(invalid("basis")),
        _ => {}
    }
    // atr_risk: 파서와 같은 규칙(value ≤ 100, atr_period ≥ 1, atr_multiplier > 0, fixed_cash 혼용 금지)을
    // 파서를 안 거친 문서에도 다시 적용한다. 값이 없으면 기본값으로 메우지 않고 거절한다.
    if basis.is_some_and(|b| crate::parser::normalization::canonical_sizing_basis(b) == Some("atr_risk")) {
        if sizing.fixed_cash.is_some() {
            return Err(invalid("fixed_cash"));
        }
        let Some(risk_pct) = sizing.value.filter(|v| *v <= 100.0) else {
            return Err(invalid("value"));
        };
        let atr_period = sizing.atr_period.filter(|n| *n >= 1).ok_or_else(|| invalid("atr_period"))?;
        let atr_multiplier = sizing.atr_multiplier.filter(|n| positive(*n)).ok_or_else(|| invalid("atr_multiplier"))?;
        return Ok(Some(PositionSizingRule::AtrRisk { risk_pct, atr_period: atr_period as usize, atr_multiplier }));
    }
    if sizing.atr_period.is_some() {
        return Err(invalid("atr_period"));
    }
    if sizing.atr_multiplier.is_some() {
        return Err(invalid("atr_multiplier"));
    }
    // 명시 금액이 가장 구체적인 지시라 비율 설정을 이긴다.
    if let Some(cash) = sizing.fixed_cash {
        return Ok(Some(PositionSizingRule::FixedCash(cash)));
    }
    let (Some(basis), Some(value)) = (basis, sizing.value) else {
        return Err(invalid("basis"));
    };
    PositionSizingRule::parse(basis, value).map(Some).ok_or_else(|| invalid("basis"))
}

fn apply_stage_entrypoints(
    plan: RuntimeGraphPlan,
    graph: &crate::parser::StrategyGraph,
) -> Result<RuntimeGraphPlan, String> {
    let entrypoints = graph
        .entrypoints
        .iter()
        .filter(|entrypoint| {
            !entrypoint.id.trim().is_empty() && !entrypoint.trigger.trim().is_empty()
        })
        .map(|entrypoint| RuntimeGraphEntrypoint {
            id: entrypoint.id.trim().to_string(),
            trigger: entrypoint.trigger.trim().to_ascii_lowercase(),
        })
        .collect::<Vec<_>>();
    if entrypoints.is_empty() {
        return Ok(plan);
    }
    for entrypoint in &entrypoints {
        validate_graph_trigger(&entrypoint.trigger)?;
    }

    let old_trigger_ids = plan
        .nodes
        .values()
        .filter(|node| node.kind == "trigger")
        .map(|node| node.id.clone())
        .collect::<HashSet<_>>();
    let downstream = old_trigger_ids
        .iter()
        .flat_map(|id| plan.outgoing.get(id).into_iter().flatten())
        .filter(|edge| edge.branch.as_deref() != Some("loop"))
        .cloned()
        .collect::<Vec<_>>();
    let mut edges = plan
        .outgoing
        .values()
        .flatten()
        .filter(|edge| {
            !old_trigger_ids.contains(&edge.source) && !old_trigger_ids.contains(&edge.target)
        })
        .cloned()
        .collect::<Vec<_>>();
    for entrypoint in &entrypoints {
        edges.extend(downstream.iter().map(|edge| RuntimeGraphEdge {
            source: entrypoint.id.clone(),
            target: edge.target.clone(),
            branch: edge.branch.clone(),
        }));
    }

    let mut nodes = plan
        .nodes
        .into_values()
        .filter(|node| node.kind != "trigger")
        .collect::<Vec<_>>();
    nodes.extend(entrypoints.iter().map(|entrypoint| RuntimeGraphNode {
        id: entrypoint.id.clone(),
        kind: "trigger".to_string(),
        title: entrypoint.trigger.clone(),
        data: Map::from_iter([(
            "trigger".to_string(),
            Value::String(entrypoint.trigger.clone()),
        )]),
    }));
    validate_watch_bot_nodes(&plan.params, &entrypoints[0].trigger, &entrypoints, &nodes, &edges, &plan.risk)?;
    let position_sizing = plan.position_sizing;
    let order = plan.order;
    let rebuilt = build_plan_with_entrypoints(
        entrypoints[0].trigger.clone(),
        entrypoints,
        plan.params,
        plan.state_defaults,
        plan.risk,
        nodes,
        edges,
    )
    .ok_or_else(|| "stage-builder graph has no runtime nodes".to_string())?;
    Ok(RuntimeGraphPlan {
        position_sizing,
        order,
        ..rebuilt
    })
}

/// 손절 기준. 생략만 `EntryPct`(계약 기본값)이고, 알 수 없는 문자열은 정규화가 거절한다.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum StopLossBasis {
    /// 진입가 대비 N% 하락(현행).
    #[default]
    EntryPct,
    /// 미실현 손실액이 **총자본의 N%** 에 닿으면. 종목 비중이 작으면 같은
    /// 하락률이어도 안 터진다 — 계좌 관점의 손실 한도다.
    EquityPct,
}

impl StopLossBasis {
    pub fn parse(raw: Option<&str>) -> Self {
        match raw.and_then(crate::parser::normalization::canonical_stop_loss_basis) {
            Some("equity_pct") => Self::EquityPct,
            _ => Self::EntryPct,
        }
    }
}

pub fn build_plan_from_strategy(
    strategy: &KisStrategy,
    overrides: &BTreeMap<String, Value>,
) -> Result<Option<RuntimeGraphPlan>, String> {
    let validated = crate::parser::parse_yaml_str(&serde_yaml::to_string(strategy).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    let strategy = &validated;
    if let Some(graph) = &strategy.strategy.graph {
        for (i, node) in graph.nodes.iter().enumerate() {
            validate_node_data_keys(&node.kind, node.data.keys(), &format!("strategy.graph.nodes[{i}]"))?;
        }
    }
    let (resolved, params) = crate::param_resolution::resolve(strategy, overrides)?;
    let lowered = crate::candlestick::lower(&resolved)?;
    let strategy = &lowered;
    crate::strategy::validate_indicator_parameters(strategy)?;
    for (stage, group) in [("entry", &strategy.strategy.entry), ("trading", &strategy.strategy.trading), ("exit", &strategy.strategy.exit)] {
        for (i, condition) in group.iter().flat_map(|g| g.all_conditions()).enumerate() {
            crate::strategy::validate_condition(condition, &format!("strategy.{stage}.conditions[{i}]"))?;
        }
    }
    let state_defaults = collect_strategy_state_defaults(
        &strategy
            .strategy
            .state
            .as_ref()
            .map(|state| state.variables.clone())
            .unwrap_or_default(),
    );
    validate_strategy_risk_configs(strategy)?;
    let risk = collect_strategy_risk_settings(strategy)?;
    let sizing = validate_position_sizing(strategy)?;
    let order = validate_strategy_order(strategy)?;
    if strategy.strategy.builder_mode.as_deref() == Some("stage_builder") {
        let mut plan = build_plan_from_legacy_strategy(strategy, &params, &state_defaults, &risk)?;
        if let Some(graph) = strategy.strategy.graph.as_ref() {
            if let Some(current) = plan.take() {
                plan = Some(apply_stage_entrypoints(current, graph)?);
            }
        }
        return Ok(plan.map(|mut plan| {
            plan.position_sizing = sizing;
            plan.order = order;
            plan
        }));
    }
    let Some(graph) = strategy.strategy.graph.as_ref() else {
        return match build_plan_from_legacy_strategy(strategy, &params, &state_defaults, &risk) {
            Ok(plan) => Ok(plan.map(|mut plan| {
                plan.position_sizing = sizing;
                plan.order = order;
                plan
            })),
            Err(message) => {
                let requires_native_synthesis = strategy
                    .strategy
                    .trading
                    .as_ref()
                    .map(LogicNode::has_any_condition)
                    .unwrap_or(false)
                    || risk.stop_loss_pct.is_some() || risk.stop_loss_atr.is_some()
                    || risk.take_profit_pct.is_some() || risk.take_profit_atr.is_some() || risk.take_profit_r_multiple.is_some()
                    || risk.trailing_stop_pct.is_some()
                    || risk.break_even_pct.is_some()
                    || risk.time_stop_max_bars.is_some() || risk.time_stop_max_days.is_some()
                    || risk.reentry_cooldown.is_some() || risk.max_scale_in_count.is_some()
                    || order.is_some()
        || risk.protection.enabled() || risk.protection.regime.is_some() || risk.max_daily_buys_per_symbol.is_some();
                if requires_native_synthesis || message.contains(EMPTY_INDICATOR_SERIES_RISK)
                    || message.starts_with("OUTPUT_UNSUPPORTED:")
                    || message.starts_with("INDICATOR_PARAMETER_INVALID:") {
                    Err(message)
                } else {
                    Ok(None)
                }
            }
        };
    };
    let mut nodes = graph
        .nodes
        .iter()
        .filter(|node| !node.id.trim().is_empty())
        .map(|node| RuntimeGraphNode {
            id: node.id.clone(),
            kind: node.kind.clone(),
            title: if node.title.trim().is_empty() {
                node.id.clone()
            } else {
                node.title.clone()
            },
            data: node
                .data
                .iter()
                .map(|(key, value)| (key.clone(), yaml_to_json(value)))
                .collect(),
        })
        .collect::<Vec<_>>();
    let edges = graph
        .edges
        .iter()
        .filter(|edge| !edge.source.trim().is_empty() && !edge.target.trim().is_empty())
        .map(|edge| RuntimeGraphEdge {
            source: edge.source.clone(),
            target: edge.target.clone(),
            branch: edge.branch.clone(),
        })
        .collect::<Vec<_>>();
    let entry_trigger = graph
        .entry_trigger
        .clone()
        .or_else(|| {
            graph
                .entrypoints
                .iter()
                .find(|entrypoint| !entrypoint.trigger.trim().is_empty())
                .map(|entrypoint| entrypoint.trigger.clone())
        })
        .unwrap_or_else(|| "bar_close".to_string());
    let mut entrypoints = graph
        .entrypoints
        .iter()
        .filter(|entrypoint| {
            !entrypoint.id.trim().is_empty() && !entrypoint.trigger.trim().is_empty()
        })
        .map(|entrypoint| RuntimeGraphEntrypoint {
            id: entrypoint.id.clone(),
            trigger: entrypoint.trigger.clone(),
        })
        .collect::<Vec<_>>();
    if entrypoints.is_empty() {
        entrypoints = single_entrypoint_for_nodes(&entry_trigger, &nodes);
    }
    prepare_condition_outputs(&mut nodes)?;
    validate_watch_bot_nodes(&params, &entry_trigger, &entrypoints, &nodes, &edges, &risk)?;
    Ok(build_plan_with_entrypoints(
        entry_trigger,
        entrypoints,
        params,
        state_defaults,
        risk,
        nodes,
        edges,
    )
    .map(|mut plan| {
        plan.position_sizing = sizing;
        plan.order = order;
        plan
    }))
}

#[cfg(test)]
mod tests {
    #[test]
    fn daily_ma_period_resolves_params_reference() {
        use serde_json::json;
        let plan_with = |p: Value| {
            let node = RuntimeGraphNode {
                id: "ma".into(), kind: "indicator".into(), title: "ma".into(),
                data: Map::from_iter([
                    ("indicator_id".to_string(), json!("sma")),
                    ("series_timeframe".to_string(), json!("1d")),
                    ("params".to_string(), json!({"period": "$params.p"})),
                ]),
            };
            RuntimeGraphPlan {
                entrypoints: vec![],
                params: BTreeMap::from([("p".to_string(), p)]),
                state_defaults: BTreeMap::new(),
                risk: RuntimeRiskSettings::default(),
                position_sizing: None,
                order: None,
                nodes: HashMap::from([("ma".to_string(), node)]),
                incoming: HashMap::new(),
                outgoing: HashMap::new(),
            }
        };
        for ok in [241, 265, 300] {
            assert!(validate_daily_moving_average_periods(&plan_with(json!(ok)), "15m").is_ok(), "p={ok}");
        }
        for bad in [json!(0), json!(-5), json!(1.5)] {
            let err = validate_daily_moving_average_periods(&plan_with(bad.clone()), "15m").unwrap_err();
            assert!(err.contains("1 이상의 정수"), "p={bad}: {err}");
        }
    }

    #[test]
    fn f1_validate_watch_bot_nodes_rejects_invalid_expressions() {
        for (kind, field, extra) in [
            ("condition", "expression", ("mode", "expression")),
            ("state", "write_expression", ("state_action", "write")),
        ] {
            let mut data = Map::new();
            data.insert(extra.0.to_string(), Value::String(extra.1.to_string()));
            data.insert(field.to_string(), Value::String("close > 1 2".to_string()));
            let node = RuntimeGraphNode { id: "n1".into(), kind: kind.into(), title: "n".into(), data };
            let trigger = RuntimeGraphNode {
                id: "t".into(), kind: "trigger".into(), title: "t".into(),
                data: Map::from_iter([("trigger".to_string(), Value::String("bar_close".into()))]),
            };
            let nodes = vec![trigger, node];
            let entrypoints = single_entrypoint_for_nodes("bar_close", &nodes);
            let error = validate_watch_bot_nodes(
                &BTreeMap::new(), "bar_close", &entrypoints, &nodes, &[], &RuntimeRiskSettings::default(),
            )
            .expect_err(field);
            assert!(error.contains("`n1`") && error.contains(field) && error.contains("position 10"), "{error}");
        }
    }

    fn strategy_with_risk(risk: crate::parser::Risk) -> KisStrategy {
        let mut doc = crate::parser::parse_yaml_str("version: \"1.2\"\nmetadata:\n  name: t\nstrategy:\n  id: t\n").expect("base strategy");
        doc.risk = Some(risk);
        doc
    }

    #[test]
    fn direct_risk_settings_reject_missing_or_bad_fields_without_panic() {
        use crate::parser::{ProfitProtect, RegimeGuard, Risk as RiskConfig};
        use crate::parser::Risk;
        let pp = |a: Option<f64>, p: Option<f64>| RiskConfig {
            profit_protect: Some(ProfitProtect { enabled: Some(true), activation_profit_pct: a, protect_profit_pct: p }),
            ..Default::default()
        };
        let rg = |f: fn(&mut RegimeGuard)| {
            let mut g = RegimeGuard { enabled: Some(true), regime_lookback: Some(20), rsi_period: Some(14), trend_period: Some(50), bull_floor: Some(60.0), bull_sell_fraction: None };
            f(&mut g);
            RiskConfig { regime_guard: Some(g), ..Default::default() }
        };
        let cases: Vec<(RiskConfig, &str)> = vec![
            (pp(None, Some(1.0)), "risk.profit_protect.activation_profit_pct"),
            (pp(Some(f64::NAN), Some(1.0)), "risk.profit_protect.activation_profit_pct"),
            (pp(Some(5.0), None), "risk.profit_protect.protect_profit_pct"),
            (pp(Some(5.0), Some(5.0)), "risk.profit_protect.protect_profit_pct"),
            (rg(|g| g.bull_floor = None), "risk.regime_guard.bull_floor"),
            (rg(|g| g.bull_floor = Some(f64::INFINITY)), "risk.regime_guard.bull_floor"),
            (rg(|g| g.regime_lookback = None), "risk.regime_guard.regime_lookback"),
            (rg(|g| g.regime_lookback = Some(0)), "risk.regime_guard.regime_lookback"),
            (rg(|g| g.rsi_period = None), "risk.regime_guard.rsi_period"),
            (rg(|g| g.trend_period = None), "risk.regime_guard.trend_period"),
            (rg(|g| g.trend_period = Some(0)), "risk.regime_guard.trend_period"),
        ];
        for (risk, path) in cases {
            let err = collect_strategy_risk_settings(&strategy_with_risk(risk)).expect_err(path);
            assert_eq!(err, format!("RISK_FIELD_INVALID: {path}"));
        }
        let sl = |enabled, percent, basis: Option<&str>| {
            let mut r = Risk::default();
            r.stop_loss = Some(crate::parser::RiskConfig { enabled, percent, basis: basis.map(String::from), ..Default::default() });
            r
        };
        for (risk, path) in [
            (sl(true, None, None), "risk.stop_loss.percent"),
            (sl(true, Some(f64::NAN), None), "risk.stop_loss.percent"),
            (sl(false, Some(-1.0), None), "risk.stop_loss.percent"),
            (sl(true, Some(5.0), Some("moon")), "risk.stop_loss.basis"),
        ] {
            let err = validate_strategy_risk_configs(&strategy_with_risk(risk)).expect_err(path);
            assert_eq!(err, format!("RISK_FIELD_INVALID: {path}"));
        }
        assert!(validate_strategy_risk_configs(&strategy_with_risk(sl(true, Some(5.0), Some("entry_pct")))).is_ok());
        // disabled blocks and fully valid blocks still succeed
        let off = RiskConfig {
            profit_protect: Some(ProfitProtect { enabled: Some(false), activation_profit_pct: None, protect_profit_pct: None }),
            regime_guard: Some(RegimeGuard { enabled: None, ..Default::default() }),
            ..Default::default()
        };
        let settings = collect_strategy_risk_settings(&strategy_with_risk(off)).expect("disabled ok");
        assert!(settings.protection.protect.is_none() && settings.protection.regime.is_none());
        let ok = pp(Some(5.0), Some(2.0));
        assert!(collect_strategy_risk_settings(&strategy_with_risk(ok)).expect("valid").protection.protect.is_some());
        assert!(collect_strategy_risk_settings(&strategy_with_risk(rg(|_| {}))).expect("valid").protection.regime.is_some());
    }

    #[test]
    fn retain_completed_bars_drops_forming_bucket() {
        let c = |ts| crate::candle::Candle::new(ts, 1.0, 1.0, 1.0, 1.0, 1.0);
        // 60분 버킷: 완성 = ts + 3600. now=10_000 이면 ts=6_400 까지만 완성.
        let out = retain_completed_bars(vec![c(3_000), c(6_400), c(6_500)], "60m", 10_000);
        assert_eq!(
            out.iter().map(|c| c.ts).collect::<Vec<_>>(),
            vec![3_000, 6_400]
        );
        // 일봉: 백테스트 가시성 시프트와 같은 16시간 — 오늘 봉(형성 중)은 빠진다.
        let day = 86_400;
        let out = retain_completed_bars(vec![c(0), c(day)], "1d", day + 16 * 3600 - 1);
        assert_eq!(out.len(), 1);
    }

    use std::collections::BTreeMap;

    use serde_json::Value;

    use super::*;
    use crate::{
        candle::Candle, graph_runtime::interpreter::evaluate_graph_plan, parser::parse_yaml_str,
        strategy::Action, strategy_runtime_stock::WatchBotStockRuntime,
    };

    #[test]
    fn session_context_is_required_by_session_triggers_and_clock_policy() {
        let plan = |triggers: &[&str], needs_clock: bool| {
            let mut plan = RuntimeGraphPlan {
                entrypoints: triggers.iter().map(|t| RuntimeGraphEntrypoint { id: (*t).into(), trigger: (*t).into() }).collect(),
                params: BTreeMap::new(),
                state_defaults: BTreeMap::new(),
                risk: RuntimeRiskSettings::default(),
                position_sizing: None,
                order: None,
                nodes: HashMap::new(),
                incoming: HashMap::new(),
                outgoing: HashMap::new(),
            };
            if needs_clock { plan.risk.policy.entry_after = Some(9 * 60); }
            plan
        };
        assert!(!plan(&["bar_close"], false).requires_session_context());
        assert!(plan(&["session_open"], false).requires_session_context());
        assert!(plan(&["bar_close", "session_close"], false).requires_session_context());
        assert!(plan(&["bar_close"], true).requires_session_context());
    }

    #[test]
    fn fund_operand_string_synthesizes_to_fundamental_type() {
        // 테마 E §1.5: a `fund.<field>` operand becomes a fundamental operand (not a
        // missing indicator alias), so value/quality screens resolve in the
        // operand-condition path.
        let mut data = Map::new();
        let aliases = HashSet::new();
        let params = BTreeMap::new();
        insert_operand_from_string(&mut data, "left", "fund.roe", &aliases, &params).unwrap();
        assert_eq!(
            data.get("left_type").and_then(Value::as_str),
            Some("fundamental")
        );
        assert_eq!(
            data.get("left_fundamental_field").and_then(Value::as_str),
            Some("roe")
        );
        // A plain price field is still a price operand (no regression).
        let mut price = Map::new();
        insert_operand_from_string(&mut price, "left", "close", &aliases, &params).unwrap();
        assert_eq!(
            price.get("left_type").and_then(Value::as_str),
            Some("price")
        );
    }

    #[test]
    fn event_operand_and_text_literal_synthesize_for_stage_conditions() {
        let mut data = Map::new();
        let aliases = HashSet::new();
        let params = BTreeMap::new();
        insert_operand_from_string(&mut data, "left", "event.side", &aliases, &params).unwrap();
        insert_condition_right_operand(
            &mut data,
            &YamlValue::String("SELL".to_string()),
            &aliases,
            &params,
        )
        .unwrap();
        assert_eq!(data.get("left_type").and_then(Value::as_str), Some("event"));
        assert_eq!(
            data.get("left_event_field").and_then(Value::as_str),
            Some("side")
        );
        assert_eq!(
            data.get("right_type").and_then(Value::as_str),
            Some("value")
        );
        assert_eq!(
            data.get("right_value").and_then(Value::as_str),
            Some("SELL")
        );
        assert!(insert_operand_from_string(
            &mut Map::new(),
            "left",
            "event.account",
            &aliases,
            &params,
        )
        .is_err());
    }

    /// #130: 구조체가 직접 만들어져 파서를 거치지 않아도 잘못된 position_sizing 은 None 으로 삼켜지지 않는다.
    #[test]
    fn validate_position_sizing_never_swallows_invalid_rules() {
        use crate::parser::{KisStrategy, PositionSizing};
        let base = parse_yaml_str("version: \"1.2\"\nmetadata:\n  name: t\nstrategy:\n  id: t\n  category: test\n")
            .expect("base");
        let with = |sizing: Option<PositionSizing>| {
            let mut doc: KisStrategy = base.clone();
            doc.strategy.position_sizing = sizing;
            validate_position_sizing(&doc)
        };
        let sizing = |basis: Option<&str>, value: Option<f64>, cash: Option<f64>| {
            Some(PositionSizing { basis: basis.map(str::to_string), value, fixed_cash: cash, ..Default::default() })
        };
        assert_eq!(with(None), Ok(None));
        assert_eq!(with(sizing(Some("capital_pct"), Some(10.0), None)), Ok(Some(PositionSizingRule::EquityPct(10.0))));
        assert_eq!(with(sizing(None, None, Some(1000.0))), Ok(Some(PositionSizingRule::FixedCash(1000.0))));
        for bad in [
            sizing(Some("equity_percent"), Some(10.0), None),
            sizing(Some("equity_pct"), Some(0.0), None),
            sizing(Some("equity_pct"), None, None),
            sizing(None, Some(10.0), None),
            sizing(None, None, None),
            sizing(None, None, Some(-1.0)),
            sizing(Some("equity_pct"), Some(f64::NAN), None),
        ] {
            assert!(with(bad.clone()).is_err(), "{bad:?}");
        }
    }

    /// #130: 청산 판정에 쓰이는 그래프 risk 노드는 짝 설정 없이는 플랜 조립이 거절한다.
    #[test]
    fn graph_risk_node_without_pairing_is_rejected_at_plan_build() {
        let yaml = |risk: &str| format!(
            r#"
version: "1.2"
metadata:
  name: t
strategy:
  id: t
  category: test
  graph:
    entry_trigger: bar_close
    nodes:
      - id: trigger
        kind: trigger
        data: {{trigger: bar_close}}
      - id: risk
        kind: risk
        data: {{rule: stop_loss}}
      - id: sell
        kind: action
        data: {{action: sell}}
    edges:
      - {{id: e1, source: trigger, target: risk}}
      - {{id: e2, source: risk, target: sell, branch: "true"}}
{risk}"#
        );
        let build = |risk: &str| {
            let strategy = parse_yaml_str(&yaml(risk)).expect("parse");
            build_plan_from_strategy(&strategy, &BTreeMap::new())
        };
        let err = build("").expect_err("unpaired risk node must be rejected");
        assert!(err.contains("RISK_NODE_CONFIG_MISSING"), "{err}");
        build("risk:\n  stop_loss:\n    enabled: true\n    percent: 5\n").expect("paired risk node builds");
    }

    #[test]
    fn build_plan_from_strategy_synthesizes_legacy_trading_and_risk_runtime() {
        let yaml = r#"
metadata:
  name: "Legacy Trading Risk"
strategy:
  id: legacy_trading_risk
  indicators:
    - id: ema
      alias: trend_ema
      params:
        period: 3
  entry:
    logic: AND
    conditions:
      - indicator: close
        operator: greater_than
        compare_to: trend_ema
  trading:
    logic: AND
    conditions:
      - indicator: close
        operator: greater_than
        value: 0
  exit:
    logic: AND
    conditions:
      - indicator: close
        operator: less_than
        value: -1
risk:
  stop_loss:
    enabled: true
    percent: 5
"#;

        let strategy = parse_yaml_str(yaml).expect("parse strategy");
        let plan = build_plan_from_strategy(&strategy, &BTreeMap::new())
            .expect("build plan")
            .expect("synthesized plan");

        assert!(plan.nodes.contains_key("trading_window"));
        assert!(plan.nodes.contains_key("action_manage"));
        assert!(plan.nodes.contains_key("risk_stop_loss"));
        assert!(plan.nodes.contains_key("action_sell"));
    }

    #[test]
    fn legacy_trading_stage_splits_mixed_scale_actions() {
        let yaml = r#"
metadata:
  name: "Mixed Trading Actions"
strategy:
  id: mixed_trading_actions
  indicators:
    - id: ma
      alias: ma20
      params:
        period: 20
    - id: ma
      alias: ma10
      params:
        period: 10
  trading:
    logic: OR
    conditions:
      - indicator: close
        operator: greater_than
        value: 0
      - indicator: close
        operator: cross_above
        compare_to: ma20
        action: scale_in
        sizing_basis: fixed_quantity
        sizing_value: 3
      - indicator: close
        operator: cross_below
        compare_to: ma10
        action: scale_out
        sizing_basis: holding_quantity_pct
        sizing_value: 50
"#;

        let strategy = parse_yaml_str(yaml).expect("parse strategy");
        let plan = build_plan_from_strategy(&strategy, &BTreeMap::new())
            .expect("build plan")
            .expect("mixed trading action plan");

        assert!(plan.nodes.contains_key("legacy_trading_scale_in_group"));
        assert!(plan.nodes.contains_key("legacy_trading_scale_out_group"));
        assert!(plan
            .nodes
            .contains_key("legacy_trading_scale_in_condition_1"));
        assert!(plan
            .nodes
            .contains_key("legacy_trading_scale_out_condition_1"));
        assert!(plan
            .nodes
            .contains_key("legacy_trading_scale_in_condition_2"));
        assert!(plan
            .nodes
            .contains_key("legacy_trading_scale_out_condition_2"));
        assert_eq!(
            plan.nodes
                .get("legacy_trading_scale_in_group")
                .and_then(|node| node.data.get("condition_count"))
                .and_then(Value::as_i64),
            Some(2)
        );
        assert_eq!(
            plan.nodes
                .get("legacy_trading_scale_out_group")
                .and_then(|node| node.data.get("condition_count"))
                .and_then(Value::as_i64),
            Some(2)
        );
        assert_eq!(
            plan.nodes
                .get("action_scale_in")
                .and_then(|node| node.data.get("size_mode"))
                .and_then(Value::as_str),
            Some("quantity")
        );
        assert_eq!(
            plan.nodes
                .get("action_scale_out")
                .and_then(|node| node.data.get("size_mode"))
                .and_then(Value::as_str),
            Some("holding_fraction")
        );
        assert_eq!(
            plan.nodes
                .get("action_scale_out")
                .and_then(|node| node.data.get("size_value"))
                .and_then(Value::as_f64),
            Some(0.5)
        );
        assert!(plan
            .outgoing
            .get("legacy_trading_scale_in_group")
            .is_some_and(|edges| edges.iter().any(|edge| edge.target == "action_scale_in")));
        assert!(plan
            .outgoing
            .get("legacy_trading_scale_out_group")
            .is_some_and(|edges| edges.iter().any(|edge| edge.target == "action_scale_out")));
    }

    #[test]
    fn synthesized_legacy_risk_plan_triggers_sell() {
        let yaml = r#"
metadata:
  name: "Legacy Stop"
strategy:
  id: legacy_stop
  entry:
    logic: AND
    conditions:
      - indicator: close
        operator: greater_than
        value: 0
  trading:
    logic: AND
    conditions:
      - indicator: close
        operator: greater_than
        value: 0
risk:
  stop_loss:
    enabled: true
    percent: 5
"#;

        let strategy = parse_yaml_str(yaml).expect("parse strategy");
        let plan = build_plan_from_strategy(&strategy, &BTreeMap::new())
            .expect("build plan")
            .expect("synthesized plan");
        let mut row = WatchBotStockRuntime::default();
        row.graph_state = BTreeMap::from([
            (
                "position_state".to_string(),
                Value::String("in_position".to_string()),
            ),
            ("entry_price".to_string(), Value::from(100.0)),
            ("highest_since_entry".to_string(), Value::from(100.0)),
        ]);
        let candles = vec![Candle::new(1, 94.0, 95.0, 93.0, 94.0, 100.0)];

        let signal = evaluate_graph_plan(&plan, &row, &candles).expect("signal");
        assert!(matches!(signal.action, Action::Sell));
    }

    #[test]
    fn legacy_entry_exit_only_strategy_still_buys_then_sells_through_synthesis() {
        // Regression guard: a plain graph-less `entry`/`exit` legacy strategy (no
        // `trading`, no `risk`) is the most common stored shape. The synthesis path
        // must keep producing the same buy-when-flat / sell-on-exit semantics it had
        // under the legacy evaluator, otherwise existing presets silently change.
        let yaml = r#"
metadata:
  name: "Legacy Entry Exit"
strategy:
  id: legacy_entry_exit
  entry:
    logic: AND
    conditions:
      - indicator: close
        operator: greater_than
        value: 100
  exit:
    logic: AND
    conditions:
      - indicator: close
        operator: less_than
        value: 90
"#;

        let strategy = parse_yaml_str(yaml).expect("parse strategy");
        let plan = build_plan_from_strategy(&strategy, &BTreeMap::new())
            .expect("build plan")
            .expect("synthesized plan");

        // Flat + entry condition satisfied (close 105 > 100) -> Buy.
        // The runtime seeds `position_state = "flat"` for flat rows before evaluation
        // (graph_runtime::state::sync_builtin_state_from_price), so mirror that here.
        let mut flat_row = WatchBotStockRuntime::default();
        flat_row.graph_state = BTreeMap::from([(
            "position_state".to_string(),
            Value::String("flat".to_string()),
        )]);
        let entry_candle = vec![Candle::new(1, 104.0, 106.0, 103.0, 105.0, 100.0)];
        let entry_signal =
            evaluate_graph_plan(&plan, &flat_row, &entry_candle).expect("entry signal");
        assert!(matches!(entry_signal.action, Action::Buy));

        // Holding + exit condition satisfied (close 85 < 90) -> Sell.
        let mut long_row = WatchBotStockRuntime::default();
        long_row.graph_state = BTreeMap::from([
            (
                "position_state".to_string(),
                Value::String("long".to_string()),
            ),
            ("entry_price".to_string(), Value::from(105.0)),
        ]);
        let exit_candle = vec![Candle::new(2, 88.0, 89.0, 84.0, 85.0, 100.0)];
        let exit_signal = evaluate_graph_plan(&plan, &long_row, &exit_candle).expect("exit signal");
        assert!(matches!(exit_signal.action, Action::Sell));
    }

    #[test]
    fn unsupported_trigger_graph_is_rejected_not_silently_ignored() {
        // The graph runtime supports bar_close / session_open / session_close.
        // Any other entry trigger must
        // surface a clear error so the job is blocked, never silently downgraded.
        let yaml = r#"
metadata:
  name: "Opened Trigger"
strategy:
  id: opened_trigger
  graph:
    entry_trigger: position_opened
    nodes:
      - id: trigger
        kind: trigger
        title: Opened
        data:
          trigger: position_opened
      - id: buy
        kind: action
        title: Buy
        data:
          action: buy
    edges:
      - source: trigger
        target: buy
"#;

        let strategy = parse_yaml_str(yaml).expect("parse strategy");
        let error = build_plan_from_strategy(&strategy, &BTreeMap::new())
            .expect_err("unsupported trigger must be rejected");
        assert!(
            error.contains("position_opened") && error.contains("trigger"),
            "error should name the unsupported trigger, got: {error}"
        );
    }

    #[test]
    fn all_runtime_triggers_are_accepted() {
        for trigger in [
            "bar_close",
            "quote_tick",
            "session_open",
            "session_close",
            "order_fill",
            "position_closed",
        ] {
            let yaml = format!(
                r#"
metadata:
  name: "T"
strategy:
  id: t
  graph:
    entry_trigger: {trigger}
    nodes:
      - id: trigger
        kind: trigger
        title: T
        data:
          trigger: {trigger}
      - id: buy
        kind: action
        title: Buy
        data:
          action: buy
    edges:
      - source: trigger
        target: buy
"#
            );
            let strategy = parse_yaml_str(&yaml).expect("parse strategy");
            build_plan_from_strategy(&strategy, &BTreeMap::new())
                .unwrap_or_else(|err| panic!("{trigger} should build, got: {err}"));
        }
    }

    #[test]
    fn every_declared_entrypoint_is_preserved_instead_of_taking_the_first() {
        let yaml = r#"
metadata:
  name: "Multiple entrypoints"
strategy:
  id: multiple_entrypoints
  graph:
    entry_trigger: bar_close
    entrypoints:
      - id: on_bar
        trigger: bar_close
      - id: on_fill
        trigger: order_fill
      - id: on_closed
        trigger: position_closed
    nodes:
      - id: on_bar
        kind: trigger
        title: Bar
        data:
          trigger: bar_close
      - id: on_fill
        kind: trigger
        title: Fill
        data:
          trigger: order_fill
      - id: on_closed
        kind: trigger
        title: Closed
        data:
          trigger: position_closed
    edges: []
"#;
        let strategy = parse_yaml_str(&yaml).expect("parse strategy");
        let plan = build_plan_from_strategy(&strategy, &BTreeMap::new())
            .expect("multiple entrypoints are supported")
            .expect("plan");
        assert_eq!(
            plan.entrypoints,
            vec![
                RuntimeGraphEntrypoint {
                    id: "on_bar".into(),
                    trigger: "bar_close".into(),
                },
                RuntimeGraphEntrypoint {
                    id: "on_fill".into(),
                    trigger: "order_fill".into(),
                },
                RuntimeGraphEntrypoint {
                    id: "on_closed".into(),
                    trigger: "position_closed".into(),
                },
            ]
        );
    }

    #[test]
    fn mismatched_entrypoint_node_contract_is_rejected() {
        let yaml = r#"
metadata:
  name: "Mismatch"
strategy:
  id: mismatch
  graph:
    entrypoints:
      - id: on_fill
        trigger: order_fill
    nodes:
      - id: on_fill
        kind: trigger
        title: Wrong
        data:
          trigger: quote_tick
    edges: []
"#;
        let strategy = parse_yaml_str(yaml).expect("parse strategy");
        let error = build_plan_from_strategy(&strategy, &BTreeMap::new())
            .expect_err("mismatched trigger declaration must fail closed");
        assert!(
            error.contains("on_fill") && error.contains("quote_tick"),
            "{error}"
        );
    }

    #[test]
    fn sample_multi_timeframe_template_is_stage_builder_with_scope_metadata() {
        let yaml = include_str!(
            "../../../backtester/templates/kospi_daily_breakout_15m_scale_in.kis.yaml"
        );
        let strategy = parse_yaml_str(yaml).expect("parse sample strategy");
        assert_eq!(strategy.strategy.id, "kospi_daily_breakout_15m_scale_in");
        assert_eq!(
            strategy.strategy.builder_mode.as_deref(),
            Some("stage_builder")
        );

        let staged = crate::strategy::strategy_to_stage_dsl(&strategy, &BTreeMap::new()).unwrap();
        assert!(staged.entry.contains("ma_gap_change_pct(60,120,5) > 0"));
        assert!(staged.trading.contains("close crosses_above ma(20)"));
        assert!(staged.exit.contains("close crosses_below ma(10)"));

        let entry_conditions = &strategy.strategy.entry.as_ref().unwrap().conditions;
        assert!(entry_conditions.iter().any(|condition| {
            condition.series_target.as_deref() == Some("kospi")
                && condition.series_timeframe.as_deref() == Some("1d")
        }));
        let trading_condition = &strategy.strategy.trading.as_ref().unwrap().conditions[0];
        assert_eq!(trading_condition.series_timeframe.as_deref(), Some("15m"));
        assert_eq!(trading_condition.action.as_deref(), Some("scale_in"));

        let plan = build_plan_from_strategy(&strategy, &BTreeMap::new())
            .expect("build plan")
            .expect("stage-builder sample should synthesize runtime plan");
        let kospi_ma = plan
            .nodes
            .get("indicator_kospi_day_ma20")
            .expect("kospi ma indicator");
        assert_eq!(
            kospi_ma.data.get("series_target").and_then(Value::as_str),
            Some("kospi")
        );
        assert_eq!(
            kospi_ma
                .data
                .get("series_timeframe")
                .and_then(Value::as_str),
            Some("1d")
        );
        let stock_15m_ma = plan
            .nodes
            .get("indicator_stock_15m_ma20")
            .expect("15m ma indicator");
        assert_eq!(
            stock_15m_ma
                .data
                .get("series_timeframe")
                .and_then(Value::as_str),
            Some("15m")
        );
        let ma_gap = plan
            .nodes
            .get("indicator_stock_day_gap_60_120:change_pct")
            .expect("ma gap indicator");
        assert_eq!(
            ma_gap.data.get("output").and_then(Value::as_str),
            Some("change_pct")
        );
        let trading_condition_node = plan
            .nodes
            .get("legacy_trading_scale_in_condition_1")
            .expect("trading condition node");
        assert_eq!(
            trading_condition_node
                .data
                .get("left_series_timeframe")
                .and_then(Value::as_str),
            Some("15m")
        );
        let scale_in = plan
            .nodes
            .get("action_scale_in")
            .expect("scale-in action node");
        assert_eq!(
            scale_in.data.get("action").and_then(Value::as_str),
            Some("scale_in")
        );
    }

    /// **회귀 고정: 지표 종류를 파라미터로 고른 표기(`id: $stock_daily_ma_type`)는
    /// 플랜에 실제 지표 id 로 박혀야 한다.**
    ///
    /// 되돌리면 인터프리터가 `$stock_daily_ma_type` 을 알 수 없는 지표로 보고 전
    /// 구간 NaN 계열을 돌려주며, 이 템플릿의 이평 조건 6개가 전부 조용히 거짓이
    /// 되어 워치봇이 몇 주를 돌아도 HOLD 만 낸다(실측: 15,228 사이클 0주문).
    #[test]
    fn parameterized_indicator_type_resolves_to_a_real_indicator_id() {
        let yaml = include_str!(
            "../../../backtester/templates/kospi_daily_breakout_15m_scale_in.kis.yaml"
        );
        let strategy = parse_yaml_str(yaml).expect("parse sample strategy");

        // (a) 기본값 — select 파라미터의 default(sma)로 풀린다.
        let plan = build_plan_from_strategy(&strategy, &BTreeMap::new())
            .expect("build plan")
            .expect("plan");
        for alias in [
            "kospi_day_ma20",
            "stock_day_ma5",
            "stock_day_ma20",
            "stock_day_ma60",
            "stock_day_ma120",
            "stock_day_ma10",
            "stock_15m_ma20",
        ] {
            let id = plan
                .nodes
                .get(&format!("indicator_{alias}"))
                .and_then(|node| node.data.get("indicator_id"))
                .and_then(Value::as_str)
                .unwrap_or_default();
            assert_eq!(id, "sma", "{alias} 의 indicator_id 가 풀리지 않았다");
        }

        // (b) 사용자가 고른 값 — override 가 우선한다.
        let overrides = BTreeMap::from([
            (
                "stock_daily_ma_type".to_string(),
                Value::String("ema".to_string()),
            ),
            (
                "signal_ma_type".to_string(),
                Value::String("ema".to_string()),
            ),
        ]);
        let plan = build_plan_from_strategy(&strategy, &overrides)
            .expect("build plan")
            .expect("plan");
        assert_eq!(
            plan.nodes
                .get("indicator_stock_day_ma20")
                .and_then(|node| node.data.get("indicator_id"))
                .and_then(Value::as_str),
            Some("ema")
        );
        assert_eq!(
            plan.nodes
                .get("indicator_stock_15m_ma20")
                .and_then(|node| node.data.get("indicator_id"))
                .and_then(Value::as_str),
            Some("ema")
        );
        // 코스피 레짐 이평은 별도 파라미터라 기본값 유지.
        assert_eq!(
            plan.nodes
                .get("indicator_kospi_day_ma20")
                .and_then(|node| node.data.get("indicator_id"))
                .and_then(Value::as_str),
            Some("sma")
        );
    }

    /// **회귀 고정: 명시적 그래프·빌더 상태 경로도 미지 지표를 막는다.**
    ///
    /// 레거시(스테이지) 경로만 막던 시절, `strategy.graph` 나 `builder_state` 로
    /// 들어온 그래프는 검증을 통째로 우회해 미지 지표가 전 구간 NaN 이 되고
    /// 조건이 조용히 거짓이 됐다. 되돌리면 아래 두 단언이 깨진다.
    #[test]
    fn explicit_graph_paths_reject_unrunnable_indicators() {
        let yaml = r#"
metadata:
  name: "Explicit graph with unknown indicator"
strategy:
  id: explicit_graph_unknown_indicator
  graph:
    nodes:
      - id: trig
        kind: trigger
        data:
          trigger: bar_close
      - id: ind
        kind: indicator
        data:
          alias: probe
          indicator_id: 존재하지않는지표
          output: value
          params:
            period: 14
      - id: gate
        kind: condition
        data:
          mode: expression
          expression: 'probe < 30'
      - id: buy
        kind: action
        data:
          action: buy
    edges:
      - {source: trig, target: ind}
      - {source: ind, target: gate}
      - {source: gate, target: buy, branch: "true"}
"#;
        let strategy = parse_yaml_str(yaml).expect("parse");
        let error = build_plan_from_strategy(&strategy, &BTreeMap::new())
            .expect_err("명시적 그래프의 미지 지표는 조립 오류여야 한다");
        assert!(error.contains("존재하지않는지표"), "{error}");
        assert!(error.contains("계산할 수 없습니다"), "{error}");

        // 같은 그래프를 빌더 상태로 넣어도 같은 자리에서 막혀야 한다.
        let builder_state = serde_json::json!({
            "algorithm": {
                "graph": {
                    "entryTrigger": "bar_close",
                    "nodes": [
                        {"id": "ind", "kind": "indicator", "data": {
                            "alias": "probe",
                            "indicator_id": "존재하지않는지표",
                            "output": "value",
                            "params": {"period": 14}
                        }}
                    ],
                    "edges": []
                }
            }
        });
        let error = build_plan_from_builder_state(&builder_state, &BTreeMap::new())
            .expect_err("빌더 상태의 미지 지표는 조립 오류여야 한다");
        assert!(error.contains("존재하지않는지표"), "{error}");
    }

    /// 실행 가능한 지표(그리고 인터프리터가 특수취급하는 `price_source`)는 통과한다.
    #[test]
    fn explicit_graph_accepts_runnable_indicators() {
        let builder_state = serde_json::json!({
            "algorithm": {
                "graph": {
                    "entryTrigger": "bar_close",
                    "nodes": [
                        {"id": "a", "kind": "indicator", "data": {
                            "alias": "ma20", "indicator_id": "sma",
                            "output": "value", "params": {"period": 20}}},
                        {"id": "b", "kind": "indicator", "data": {
                            "alias": "band", "indicator_id": "bollinger",
                            "output": "upper", "params": {"period": 20, "std": 2}}},
                        {"id": "c", "kind": "indicator", "data": {
                            "alias": "px", "indicator_id": "price_source",
                            "output": "close", "params": {}}}
                    ],
                    "edges": []
                }
            }
        });
        let plan = build_plan_from_builder_state(&builder_state, &BTreeMap::new()).unwrap().unwrap();
        assert_eq!(plan.nodes.len(), 4); // Three indicators plus implicit bar_close trigger.
        assert_eq!(plan.nodes["a"].data["params"]["period"], serde_json::json!(20));
        assert_eq!(plan.nodes["b"].data["output"], serde_json::json!("upper"));
        assert_eq!(plan.nodes["b"].data["params"]["std"], serde_json::json!(2));
        assert_eq!(plan.nodes["c"].data["output"], serde_json::json!("close"));
    }

    /// 풀 수 없는 `$지표종류` 는 조용한 NaN 이 아니라 오류로 드러나야 한다.
    #[test]
    fn unresolvable_indicator_type_is_reported_not_silently_nan() {
        let yaml = r#"
metadata:
  name: "Unresolvable indicator type"
strategy:
  id: unresolvable_indicator_type
  indicators:
    - id: $missing_ma_type
      alias: trend_ma
      params:
        period: 20
  entry:
    logic: AND
    conditions:
      - indicator: close
        operator: greater_than
        compare_to: trend_ma
  trading:
    logic: AND
    conditions:
      - indicator: close
        operator: greater_than
        value: 0
"#;
        let strategy = parse_yaml_str(yaml).expect("parse");
        let error = build_plan_from_strategy(&strategy, &BTreeMap::new())
            .expect_err("풀 수 없는 지표 종류는 오류여야 한다");
        assert!(error.contains("missing_ma_type"), "{error}");
    }

    #[test]
    fn benchmark_indicator_builds_with_an_explicit_runtime_request() {
        let yaml = r#"
metadata:
  name: "Unsupported indicator"
strategy:
  id: unsupported_indicator
  indicators:
    - id: beta
      alias: probe
      params:
        period: 252
  entry:
    logic: AND
    conditions:
      - indicator: probe
        operator: less_than
        value: 30
"#;
        let strategy = parse_yaml_str(yaml).expect("parse");
        let plan = build_plan_from_strategy(&strategy, &BTreeMap::new())
            .expect("beta는 지원 지표")
            .expect("graph plan");
        let requests = collect_runtime_benchmark_requests(&plan, "1d");
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].requested_target, "auto");
        assert_eq!(requests[0].minimum_bars, 253);
    }

    #[test]
    fn supported_indicator_still_builds_a_runtime_plan() {
        let yaml = r#"
metadata:
  name: "Supported indicator"
strategy:
  id: supported_indicator
  indicators:
    - id: sma
      alias: trend
      params:
        period: 20
  entry:
    logic: AND
    conditions:
      - indicator: close
        operator: greater_than
        compare_to: trend
"#;
        let strategy = parse_yaml_str(yaml).expect("parse");
        let plan = build_plan_from_strategy(&strategy, &BTreeMap::new())
            .expect("지원 지표는 조립돼야 한다")
            .expect("runtime plan");

        assert!(plan.nodes.contains_key("indicator_trend"));
    }

    #[test]
    fn benchmark_mapping_is_market_scoped_and_ndx_is_rejected() {
        assert_eq!(
            resolve_runtime_benchmark_target("auto", RuntimeBenchmarkMarket::Kospi).unwrap(),
            "kospi"
        );
        assert_eq!(
            resolve_runtime_benchmark_target("kospi200", RuntimeBenchmarkMarket::Kospi).unwrap(),
            "kospi200"
        );
        assert_eq!(
            resolve_runtime_benchmark_target("auto", RuntimeBenchmarkMarket::Kosdaq).unwrap(),
            "kosdaq"
        );
        assert_eq!(
            resolve_runtime_benchmark_target("auto", RuntimeBenchmarkMarket::Us).unwrap(),
            "spx"
        );
        assert!(resolve_runtime_benchmark_target("spx", RuntimeBenchmarkMarket::Kospi).is_err());
        assert!(resolve_runtime_benchmark_target("kospi", RuntimeBenchmarkMarket::Us).is_err());
        assert!(resolve_runtime_benchmark_target("ndx", RuntimeBenchmarkMarket::Us).is_err());
    }

    #[test]
    fn d579_value_as_f64_rejects_booleans() {
        assert_eq!(value_as_f64(Some(&Value::Bool(true))), None);
        assert_eq!(value_as_f64(Some(&Value::Bool(false))), None);
        assert_eq!(value_as_f64(Some(&serde_json::json!(42.5))), Some(42.5));
        assert_eq!(value_as_f64(Some(&serde_json::json!("12.5"))), Some(12.5));
        assert_eq!(value_as_f64(None), None);
    }
}
