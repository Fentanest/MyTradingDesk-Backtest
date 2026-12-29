//! .kis.yaml strategy parser + AST.
//!
//! Schema mirrors the Python `strategy_core/dsl` module so existing .kis.yaml
//! files can be round-tripped without modification.

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    error::Error,
};

use serde::{Deserialize, Serialize};
use serde_yaml::Value as YamlValue;

use crate::graph_runtime::model::WATCH_BOT_GRAPH_TRIGGERS;
use crate::graph_runtime::{yaml_string, yaml_string_value};
use crate::indicator_map::resolve_indicator;

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct KisStrategy {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub watch_bot: Option<WatchBot>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ui: Option<YamlValue>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    pub metadata: Metadata,
    pub strategy: Strategy,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub risk: Option<Risk>,
}

#[derive(Debug, Serialize, Deserialize, Clone, Default)]
pub struct Metadata {
    #[serde(flatten)]
    pub extra: HashMap<String, YamlValue>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<String>,
    #[serde(default)]
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tags: Option<Vec<String>>,
}

#[derive(Debug, Serialize, Deserialize, Clone, Default)]
pub struct Strategy {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub candlesticks: Option<Vec<Candlestick>>,
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub category: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub builder_mode: Option<String>,
    /// 진입 크기 규칙(전략 기본값).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position_sizing: Option<PositionSizing>,
    /// O1: 전략 단위 주문 유형(생략 = market, 기존 동작 그대로).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub order: Option<StrategyOrder>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub param_groups: Option<YamlValue>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub params: Option<HashMap<String, YamlValue>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<StrategyState>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub graph: Option<StrategyGraph>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub indicators: Option<Vec<Indicator>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entry: Option<LogicNode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trading: Option<LogicNode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit: Option<LogicNode>,
}

/// O1: `strategy.order`. 정규화 뒤 `type` 은 소문자, `time_in_force` 는 대문자다.
#[derive(Debug, Serialize, Deserialize, Clone, Default, PartialEq)]
pub struct StrategyOrder {
    #[serde(default, rename = "type", skip_serializing_if = "Option::is_none")]
    pub order_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offset_pct: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offset_ticks: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time_in_force: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Indicator {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<String>,
    pub id: String,
    #[serde(default)]
    pub alias: String,
    #[serde(default)]
    pub params: HashMap<String, YamlValue>,
    /// beta/alpha benchmark choice. `auto` is resolved per execution symbol and
    /// the resolved value is persisted in the watch-bot execution snapshot.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub benchmark_target: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, Clone, Default)]
pub struct StrategyState {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<String>,
    #[serde(default)]
    pub variables: Vec<StateVariable>,
}

#[derive(Debug, Serialize, Deserialize, Clone, Default)]
pub struct StateVariable {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(deserialize_with = "explicit_initial_value")]
    pub initial_value: Option<YamlValue>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, Clone, Default)]
pub struct StrategyGraph {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entry_trigger: Option<String>,
    #[serde(default)]
    pub entrypoints: Vec<GraphEntrypoint>,
    #[serde(default)]
    pub nodes: Vec<GraphNode>,
    #[serde(default)]
    pub edges: Vec<GraphEdge>,
}

#[derive(Debug, Serialize, Deserialize, Clone, Default)]
pub struct GraphEntrypoint {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub trigger: String,
}

#[derive(Debug, Serialize, Deserialize, Clone, Default)]
pub struct GraphNode {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subtitle: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position: Option<GraphPosition>,
    #[serde(default)]
    pub data: HashMap<String, YamlValue>,
}

#[derive(Debug, Serialize, Deserialize, Clone, Default)]
pub struct GraphPosition {
    #[serde(default)]
    pub x: f64,
    #[serde(default)]
    pub y: f64,
}

#[derive(Debug, Serialize, Deserialize, Clone, Default)]
pub struct GraphEdge {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub target: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct LogicNode {
    /// "AND" or "OR"
    pub logic: String,
    /// NOT over the whole group. An empty group stays false even when negated.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub negate: bool,
    #[serde(default)]
    pub conditions: Vec<Condition>,
    /// Nested groups (stage group = depth 1, at most depth 4).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub groups: Vec<LogicNode>,
}

impl LogicNode {
    /// True when this group or any nested group holds at least one condition.
    pub fn has_any_condition(&self) -> bool {
        !self.conditions.is_empty() || self.groups.iter().any(LogicNode::has_any_condition)
    }

    /// Conditions of this group and every nested group, depth first.
    pub fn all_conditions(&self) -> Vec<&Condition> {
        let mut out: Vec<&Condition> = self.conditions.iter().collect();
        for group in &self.groups {
            out.extend(group.all_conditions());
        }
        out
    }

    pub fn all_conditions_mut(&mut self) -> Vec<&mut Condition> {
        let mut out: Vec<&mut Condition> = self.conditions.iter_mut().collect();
        for group in &mut self.groups {
            out.extend(group.all_conditions_mut());
        }
        out
    }

    /// Any construct the single-expression DSL cannot represent.
    pub fn uses_extended_syntax(&self) -> bool {
        self.negate
            || !self.groups.is_empty()
            || self.conditions.iter().any(Condition::uses_extended_syntax)
    }
}

#[derive(Debug, Serialize, Deserialize, Clone, Copy, Default)]
#[serde(rename_all = "snake_case")]
pub enum CandlestickSignal { Bullish, Bearish, #[default] Detected }

#[derive(Debug, Serialize, Deserialize, Clone, Default)]
pub struct Condition {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub candlestick: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signal: Option<CandlestickSignal>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compare_scalar: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compare_operation: Option<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub indicator: String,
    /// e.g. cross_above / cross_below / greater_than / less_than
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub operator: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compare_to: Option<YamlValue>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<YamlValue>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compare_output: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub series_target: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub series_timeframe: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub candle_reference: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub candle_offset_bars: Option<YamlValue>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub action: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sizing_basis: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sizing_value: Option<f64>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub negate: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compare_low: Option<YamlValue>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compare_high: Option<YamlValue>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compare_low_output: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compare_high_output: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub temporal: Option<Temporal>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lookback_bars: Option<YamlValue>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slope_bars: Option<YamlValue>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Temporal {
    pub kind: String,
    pub bars: YamlValue,
}

impl Condition {
    /// Fields and operators the DSL path cannot evaluate.
    pub fn uses_extended_syntax(&self) -> bool {
        self.negate
            || self.compare_low.is_some()
            || self.compare_high.is_some()
            || self.compare_low_output.is_some()
            || self.compare_high_output.is_some()
            || self.temporal.is_some()
            || self.lookback_bars.is_some()
            || self.slope_bars.is_some()
            || matches!(self.operator.as_str(), "between" | "rising" | "falling")
            || self.indicator.trim() == "weekday"
            || self.compare_to.as_ref().or(self.value.as_ref()).and_then(YamlValue::as_str).is_some_and(|s| s.trim() == "weekday")
    }
}

#[derive(Debug, Serialize, Deserialize, Clone, Default)]
pub struct Risk {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_position_size: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time_stop: Option<TimeStop>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entry_window: Option<EntryWindow>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profit_protect: Option<ProfitProtect>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_daily_buys_per_symbol: Option<u64>,
    /// S1 계약(실행은 S2): 청산 뒤 재진입 대기.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reentry_cooldown: Option<ReentryCooldown>,
    /// S1 계약(실행은 S2): 추가매수 횟수 한도.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_scale_in_count: Option<u64>,
    /// R2 계약(실행은 R3/R5a): 포트폴리오 위험 한도. 생략 = 비활성.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_open_positions: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub daily_loss_limit_pct: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_drawdown_limit_pct: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_cash_reserve_pct: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub volatility_target: Option<VolatilityTargetConfig>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub regime_guard: Option<RegimeGuard>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stop_loss: Option<RiskConfig>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub take_profit: Option<RiskConfig>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trailing_stop: Option<RiskConfig>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub break_even: Option<RiskConfig>,
}

/// 진입 크기 규칙. 전략 전체의 기본값이라 조건마다 적지 않는다.
///
/// 종전에는 진입이 무조건 "살 수 있는 만큼 전부"였다. 그건 리스크 관리를
/// 사용자가 표현할 방법이 아예 없다는 뜻이다 — 손절을 걸어도 한 종목에
/// 전 재산이 들어가 있으면 손절폭이 곧 계좌 낙폭이다.
#[derive(Debug, Serialize, Deserialize, Clone, Default)]
pub struct PositionSizing {
    /// equity_pct | cash_pct | fixed_cash | fixed_qty | risk_pct | atr_risk
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub basis: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<f64>,
    /// 사전에 입력한 금액. **적혀 있으면 `basis` 를 덮어쓴다** — 가장 구체적인
    /// 지시라서다. 비율로 정하다가 "이번엔 300만원만" 으로 바꾸고 싶을 때
    /// 비율 설정을 지우지 않아도 된다.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fixed_cash: Option<f64>,
    /// R2 계약(실행은 R3/R5a): `basis = atr_risk` 의 Wilder ATR 기간·배수.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub atr_period: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub atr_multiplier: Option<f64>,
}

/// R2 계약: 목표 연율 변동성으로 수량을 줄이는 직교 모디파이어.
#[derive(Debug, Serialize, Deserialize, Clone, Default)]
pub struct VolatilityTargetConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_annual_pct: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lookback_bars: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_scale: Option<f64>,
}

#[derive(Debug, Serialize, Deserialize, Clone, Default)]
pub struct RiskConfig {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bull_percent: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub activation_profit_pct: Option<f64>,
    #[serde(default)]
    pub enabled: bool,
    /// 켜진(`enabled`) 블록은 정규화가 존재를 보장한다. 생략이 무음 `0.0` 이 되지 않게 Option.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub percent: Option<f64>,
    /// 손절 기준. `entry_pct`(진입가 대비, 기본) | `equity_pct`(총자본 대비).
    /// 손절에만 의미가 있고 다른 규칙은 무시한다.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub basis: Option<String>,
    /// S1 계약(실행은 S2): `basis = atr` 의 기간·배수.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub atr_period: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub atr_multiplier: Option<f64>,
    /// S1 계약(실행은 S2): `take_profit.basis = r_multiple` 의 배수.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub r_multiple: Option<f64>,
}

#[derive(Debug, Serialize, Deserialize, Clone, Default)]
pub struct Candlestick {
    pub id: String,
    #[serde(default)]
    pub alias: String,
}

#[derive(Debug, Serialize, Deserialize, Clone, Default)]
pub struct WatchBot {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signal_timeframe: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time_window: Option<TimeWindow>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub execution_costs: Option<ExecutionCosts>,
}

#[derive(Debug, Serialize, Deserialize, Clone, Default)]
pub struct TimeWindow {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allow_entry_after_hhmm: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allow_entry_before_hhmm: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub force_exit_at_hhmm: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allow_overnight: Option<bool>,
}

#[derive(Debug, Serialize, Deserialize, Clone, Default)]
pub struct ExecutionCosts {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commission_rate_pct: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tax_rate_pct: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slippage_rate_pct: Option<f64>,
}

#[derive(Debug, Serialize, Deserialize, Clone, Default)]
pub struct TimeStop {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub force_exit_at_hhmm: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_bars: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_days: Option<u64>,
}

#[derive(Debug, Serialize, Deserialize, Clone, Default)]
pub struct ReentryCooldown {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bars: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, Clone, Default)]
pub struct EntryWindow {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allow_entry_after_hhmm: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allow_entry_before_hhmm: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allow_overnight: Option<bool>,
}

#[derive(Debug, Serialize, Deserialize, Clone, Default)]
pub struct ProfitProtect {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub activation_profit_pct: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub protect_profit_pct: Option<f64>,
}

#[derive(Debug, Serialize, Deserialize, Clone, Default)]
pub struct RegimeGuard {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub regime_lookback: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rsi_period: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trend_period: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bull_floor: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bull_sell_fraction: Option<f64>,
}

#[path = "parser_normalization.rs"]
pub(crate) mod normalization;

fn explicit_initial_value<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<YamlValue>, D::Error> {
    YamlValue::deserialize(deserializer).map(Some)
}

pub fn parse_yaml_str(text: &str) -> Result<KisStrategy, Box<dyn Error>> {
    let mut value: YamlValue = serde_yaml::from_str(text)?;
    normalization::normalize_document(&mut value)?;
    let strategy: KisStrategy = serde_yaml::from_value(value)?;
    Ok(strategy)
}

/// Serialize the AST back to YAML — used by the strategy builder export
/// pipeline. Round-trips with `parse_yaml_str`.
pub fn to_yaml_str(strategy: &KisStrategy) -> Result<String, Box<dyn Error>> {
    let mut value = serde_yaml::to_value(strategy)?;
    normalization::normalize_document(&mut value)?;
    Ok(serde_yaml::to_string(&value)?)
}

#[derive(Debug, Serialize)]
pub struct ValidationReport {
    pub valid: bool,
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
    pub summary: ValidationSummary,
}

#[derive(Debug, Serialize, Default)]
pub struct ValidationSummary {
    pub name: String,
    pub category: String,
    pub indicator_count: usize,
    pub entry_conditions: usize,
    pub trading_conditions: usize,
    pub exit_conditions: usize,
    pub graph_nodes: usize,
    pub graph_edges: usize,
    pub runtime_params: usize,
    pub state_variables: usize,
}

fn static_indicator_id(s: &KisStrategy, raw: &str) -> String {
    let trimmed = raw.trim();
    let Some(name) = trimmed
        .strip_prefix("$params.")
        .or_else(|| trimmed.strip_prefix('$'))
    else {
        return trimmed.to_string();
    };
    let Some(raw_default) = s
        .strategy
        .params
        .as_ref()
        .and_then(|params| params.get(name))
    else {
        return trimmed.to_string();
    };
    let default = match raw_default {
        YamlValue::Mapping(mapping) => mapping.get(&YamlValue::String("default".to_string())),
        other => Some(other),
    };
    default
        .and_then(YamlValue::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or(trimmed)
        .to_string()
}

fn static_indicator_params(indicator: &Indicator) -> BTreeMap<String, serde_json::Value> {
    indicator
        .params
        .iter()
        .map(|(key, value)| {
            (
                key.clone(),
                serde_json::to_value(value).unwrap_or(serde_json::Value::Null),
            )
        })
        .collect()
}

/// Schema validator — checks structural invariants that serde alone won't catch.
pub fn validate(s: &KisStrategy) -> ValidationReport {
    let mut errors = Vec::new();
    let mut warnings = Vec::new();

    let graph = s.strategy.graph.as_ref();
    if s.metadata.name.trim().is_empty() {
        errors.push("metadata.name is required".to_string());
    }
    if s.strategy.id.trim().is_empty() {
        warnings.push("strategy.id is empty — file-name will be used as fallback".to_string());
    }
    if s.strategy.entry.is_none()
        && s.strategy.trading.is_none()
        && s.strategy.exit.is_none()
        && graph.map(|graph| graph.nodes.is_empty()).unwrap_or(true)
    {
        errors.push(
            "at least one of strategy.entry / strategy.trading / strategy.exit or strategy.graph.nodes must be defined"
                .to_string(),
        );
    }

    for (index, ind) in s.strategy.indicators.iter().flatten().enumerate() {
        if ind.id.trim().is_empty() {
            errors.push("indicator.id is required".to_string());
            continue;
        }
        let indicator_id = static_indicator_id(s, &ind.id);
        if !indicator_id.starts_with('$') {
            if let Err(error) = crate::indicator_map::validate_indicator_params(
                &indicator_id,
                ind.output.as_deref().unwrap_or("value"),
                &static_indicator_params(ind),
                &format!("strategy.indicators[{index}].params"),
                true,
            ) {
                errors.push(error);
            }
        }
        if resolve_indicator(&indicator_id, "value", &static_indicator_params(ind)).is_none() {
            let alias = if ind.alias.trim().is_empty() {
                ind.id.trim()
            } else {
                ind.alias.trim()
            };
            warnings.push(format!(
                "지표 `{alias}`(`{indicator_id}`)는 현재 실행 엔진이 계산할 수 없습니다. \
                 그대로 두면 지표 계열이 통째로 비어(NaN) 조건이 항상 거짓이 됩니다."
            ));
        }
    }

    {
        let decls = s
            .strategy
            .indicators
            .iter()
            .flatten()
            .enumerate()
            .filter(|(_, ind)| !ind.id.trim().is_empty())
            .map(|(index, ind)| crate::indicator_map::SourceDecl {
                alias: if ind.alias.trim().is_empty() { ind.id.trim() } else { ind.alias.trim() },
                source: ind.params.get("source").and_then(YamlValue::as_str).filter(|v| !v.trim().starts_with('$')),
                indicator_id: ind.id.trim(),
                series: String::new(),
                series_explicit: false,
                path: format!("strategy.indicators[{index}].params"),
            })
            .collect::<Vec<_>>();
        if let Err(error) = crate::indicator_map::validate_source_graph(&decls) {
            errors.push(error);
        }
    }

    let validate_node = |label: &str, node: &LogicNode, errs: &mut Vec<String>| {
        let lg = node.logic.to_uppercase();
        if lg != "AND" && lg != "OR" {
            errs.push(format!(
                "{label}.logic must be AND or OR (got {})",
                node.logic
            ));
        }
        for c in node.all_conditions() {
            let rhs_free = matches!(c.operator.as_str(), "between" | "rising" | "falling");
            let has_candlestick =
                c.candlestick.as_deref().is_some_and(|name| !name.trim().is_empty());
            if !has_candlestick
                && (c.indicator.is_empty()
                    || c.operator.is_empty()
                    || (!rhs_free && c.compare_to.is_none() && c.value.is_none()))
            {
                errs.push(format!("{label}: incomplete condition {:?}", c));
            }
        }
    };
    if let Some(n) = &s.strategy.entry {
        validate_node("entry", n, &mut errors);
    }
    if let Some(n) = &s.strategy.trading {
        validate_node("trading", n, &mut errors);
    }
    if let Some(n) = &s.strategy.exit {
        validate_node("exit", n, &mut errors);
    }

    if let Some(risk) = &s.risk {
        for (label, config) in [
            ("risk.stop_loss", risk.stop_loss.as_ref()),
            ("risk.take_profit", risk.take_profit.as_ref()),
            ("risk.trailing_stop", risk.trailing_stop.as_ref()),
            ("risk.break_even", risk.break_even.as_ref()),
        ] {
            if let Some(cfg) = config {
                if cfg.enabled && cfg.percent.is_some_and(|p| p < 0.0) {
                    errors.push(format!(
                        "{label}.percent must be nonnegative when enabled"
                    ));
                }
            }
        }
    }

    validate_graph_contract(s, &mut errors, &mut warnings);

    ValidationReport {
        valid: errors.is_empty(),
        errors,
        warnings,
        summary: ValidationSummary {
            name: s.metadata.name.clone(),
            category: s.strategy.category.clone(),
            indicator_count: s.strategy.indicators.as_ref().map(|v| v.len()).unwrap_or(0),
            entry_conditions: s
                .strategy
                .entry
                .as_ref()
                .map(|n| n.all_conditions().len())
                .unwrap_or(0),
            trading_conditions: s
                .strategy
                .trading
                .as_ref()
                .map(|n| n.all_conditions().len())
                .unwrap_or(0),
            exit_conditions: s
                .strategy
                .exit
                .as_ref()
                .map(|n| n.all_conditions().len())
                .unwrap_or(0),
            graph_nodes: graph.map(|item| item.nodes.len()).unwrap_or(0),
            graph_edges: graph.map(|item| item.edges.len()).unwrap_or(0),
            runtime_params: s
                .strategy
                .params
                .as_ref()
                .map(|params| params.len())
                .unwrap_or(0),
            state_variables: s
                .strategy
                .state
                .as_ref()
                .map(|state| state.variables.len())
                .unwrap_or(0),
        },
    }
}

pub fn runtime_graph_limitations(s: &KisStrategy) -> Vec<String> {
    let mut warnings = Vec::new();
    let Some(graph) = s.strategy.graph.as_ref() else {
        return warnings;
    };

    let mut unsupported_triggers = 0;
    let mut unsupported_actions = 0;
    let mut unsupported_risk_nodes = 0;
    let mut unsupported_flows = 0;
    let mut loop_edges = 0;

    for node in &graph.nodes {
        match node.kind.as_str() {
            "trigger" => {
                let trigger = yaml_string(node.data.get("trigger"))
                    .unwrap_or_else(|| "bar_close".to_string());
                if !WATCH_BOT_GRAPH_TRIGGERS.contains(&trigger.as_str()) {
                    unsupported_triggers += 1;
                }
            }
            "action" => {
                let action = yaml_string(node.data.get("action")).unwrap_or_default();
                if !matches!(
                    action.as_str(),
                    "buy" | "sell" | "set_state" | "scale_in" | "scale_out"
                ) {
                    unsupported_actions += 1;
                }
            }
            "risk" => {
                let rule = yaml_string(node.data.get("rule")).unwrap_or_default();
                if !matches!(
                    rule.as_str(),
                    "stop_loss"
                        | "take_profit"
                        | "trailing_stop"
                        | "break_even"
                        | "time_stop"
                        | "time_window_guard"
                ) {
                    unsupported_risk_nodes += 1;
                }
            }
            "flow" => {
                let flow = yaml_string(node.data.get("flow")).unwrap_or_else(|| "if".to_string());
                if !matches!(flow.as_str(), "if" | "trading_window") {
                    unsupported_flows += 1;
                }
            }
            _ => {}
        }
    }

    for edge in &graph.edges {
        if edge.branch.as_deref() == Some("loop") {
            loop_edges += 1;
        }
    }

    if unsupported_triggers > 0 {
        warnings.push(format!(
            "graph contains {unsupported_triggers} unsupported trigger node(s); native runtime supports {}",
            WATCH_BOT_GRAPH_TRIGGERS.join("/")
        ));
    }
    if unsupported_actions > 0 {
        warnings.push(format!(
            "graph contains {unsupported_actions} unsupported action node(s); only buy/sell/set_state/scale_in/scale_out are native today"
        ));
    }
    if unsupported_risk_nodes > 0 {
        warnings.push(format!(
            "graph contains {unsupported_risk_nodes} unsupported risk node(s); native rules today are stop_loss/take_profit/trailing_stop/break_even/time_stop/time_window_guard"
        ));
    }
    if unsupported_flows > 0 {
        warnings.push(format!(
            "graph contains {unsupported_flows} unsupported flow node(s); only if/trading_window are native today"
        ));
    }
    if loop_edges > 0 {
        warnings.push(format!(
            "graph contains {loop_edges} loop edge(s); next-cycle loop control is still modeled as bar_close retrigger rather than native loop-edge execution"
        ));
    }

    warnings
}

fn validate_graph_contract(s: &KisStrategy, errors: &mut Vec<String>, warnings: &mut Vec<String>) {
    let Some(graph) = s.strategy.graph.as_ref() else {
        return;
    };

    if s.strategy.builder_mode.as_deref() == Some("algorithm_graph")
        && s.strategy.version != Some(2)
    {
        warnings.push(
            "strategy.builder_mode=algorithm_graph is usually expected with strategy.version=2"
                .to_string(),
        );
    }

    let param_group_ids = collect_param_group_ids(s.strategy.param_groups.as_ref(), errors);
    validate_runtime_param_groups(s.strategy.params.as_ref(), &param_group_ids, errors);
    validate_state_variables(s.strategy.state.as_ref(), errors);
    validate_graph_entrypoints(graph, errors, warnings);
    validate_graph_nodes(graph, &param_group_ids, s.strategy.state.as_ref(), errors);
    validate_graph_edges(graph, errors);
    validate_graph_risk_node_pairing(s, graph, errors);
    warnings.extend(runtime_graph_limitations(s));
}

/// #130: 그래프 `risk` 노드는 짝이 되는 설정(`risk.<rule>` 활성 또는 노드 자체 값)이 있어야 한다.
fn validate_graph_risk_node_pairing(s: &KisStrategy, graph: &StrategyGraph, errors: &mut Vec<String>) {
    let enabled = |config: Option<&RiskConfig>| {
        config.is_some_and(|c| {
            c.enabled
                && (c.percent.is_some()
                    || matches!(c.basis.as_deref().map(|b| b.trim().to_ascii_lowercase()).as_deref(), Some("atr" | "r_multiple")))
        })
    };
    let risk = s.risk.as_ref();
    // 나가는 간선이 없는 risk 노드(빌더의 표시용 `risk_rules`)는 주문을 일으키거나 막지 못한다.
    let edge_sources = graph.edges.iter().map(|e| e.source.as_str()).collect::<HashSet<_>>();
    for node in graph.nodes.iter().filter(|n| n.kind == "risk" && edge_sources.contains(n.id.as_str())) {
        let rule = yaml_string(node.data.get("rule"));
        let paired = match rule.as_deref() {
            Some("stop_loss") => enabled(risk.and_then(|r| r.stop_loss.as_ref())),
            Some("take_profit") => enabled(risk.and_then(|r| r.take_profit.as_ref())),
            Some("trailing_stop") => enabled(risk.and_then(|r| r.trailing_stop.as_ref())),
            Some("break_even") => enabled(risk.and_then(|r| r.break_even.as_ref())),
            Some("time_stop") => {
                node.data
                    .get("max_bars")
                    .and_then(YamlValue::as_f64)
                    .is_some_and(|v| v.is_finite() && v >= 1.0)
                    || risk.and_then(|r| r.time_stop.as_ref()).is_some_and(|ts| {
                        ts.max_bars.is_some_and(|v| v >= 1)
                            || ts.max_days.is_some_and(|v| v >= 1)
                    })
            }
            Some("time_window_guard") => ["after", "before"]
                .iter()
                .any(|k| yaml_string(node.data.get(*k)).is_some()),
            _ => false,
        };
        if !paired {
            errors.push(format!(
                "RISK_NODE_CONFIG_MISSING: strategy.graph.nodes.{}: rule={}",
                node.id,
                rule.as_deref().unwrap_or("<missing>")
            ));
        }
    }
}

fn collect_param_group_ids(raw: Option<&YamlValue>, errors: &mut Vec<String>) -> HashSet<String> {
    let mut out = HashSet::new();
    let Some(raw) = raw else {
        return out;
    };

    match raw {
        YamlValue::Sequence(items) => {
            for (index, item) in items.iter().enumerate() {
                let Some(id) = yaml_mapping_string(item, "id") else {
                    errors.push(format!("strategy.param_groups[{index}].id is required"));
                    continue;
                };
                if !out.insert(id.clone()) {
                    errors.push(format!("duplicate param group id: {id}"));
                }
            }
        }
        YamlValue::Mapping(mapping) => {
            for (key, value) in mapping {
                let Some(id) = yaml_string_value(key) else {
                    errors.push("strategy.param_groups mapping keys must be strings".to_string());
                    continue;
                };
                if !matches!(value, YamlValue::Mapping(_)) {
                    errors.push(format!("strategy.param_groups.{id} must be an object"));
                    continue;
                }
                if !out.insert(id.clone()) {
                    errors.push(format!("duplicate param group id: {id}"));
                }
            }
        }
        _ => errors.push("strategy.param_groups must be an array or object".to_string()),
    }

    out
}

fn validate_runtime_param_groups(
    params: Option<&HashMap<String, YamlValue>>,
    param_group_ids: &HashSet<String>,
    errors: &mut Vec<String>,
) {
    let Some(params) = params else {
        return;
    };
    for (name, value) in params {
        let Some(group_id) = yaml_mapping_string(value, "group") else {
            continue;
        };
        if !param_group_ids.contains(&group_id) {
            errors.push(format!(
                "strategy.params.{name}.group references unknown param group: {group_id}"
            ));
        }
    }
}

fn validate_state_variables(state: Option<&StrategyState>, errors: &mut Vec<String>) {
    let Some(state) = state else {
        return;
    };
    let mut seen_ids = HashSet::new();
    let mut seen_names = HashSet::new();
    for (index, variable) in state.variables.iter().enumerate() {
        if variable.id.trim().is_empty() {
            errors.push(format!("strategy.state.variables[{index}].id is required"));
        } else if !seen_ids.insert(variable.id.clone()) {
            errors.push(format!("duplicate state variable id: {}", variable.id));
        }
        if variable.name.trim().is_empty() {
            errors.push(format!(
                "strategy.state.variables[{index}].name is required"
            ));
        } else if !seen_names.insert(variable.name.clone()) {
            errors.push(format!("duplicate state variable name: {}", variable.name));
        }
    }
}

fn validate_graph_entrypoints(
    graph: &StrategyGraph,
    errors: &mut Vec<String>,
    warnings: &mut Vec<String>,
) {
    let mut entrypoint_ids = HashSet::new();
    let trigger_node_ids: HashSet<&str> = graph
        .nodes
        .iter()
        .filter(|node| node.kind == "trigger")
        .map(|node| node.id.as_str())
        .collect();

    for (index, entrypoint) in graph.entrypoints.iter().enumerate() {
        if entrypoint.id.trim().is_empty() {
            errors.push(format!(
                "strategy.graph.entrypoints[{index}].id is required"
            ));
        } else if !entrypoint_ids.insert(entrypoint.id.clone()) {
            errors.push(format!("duplicate graph entrypoint id: {}", entrypoint.id));
        }
        if entrypoint.trigger.trim().is_empty() {
            errors.push(format!(
                "strategy.graph.entrypoints[{index}].trigger is required"
            ));
        }
        if !entrypoint.id.trim().is_empty() && !trigger_node_ids.contains(entrypoint.id.as_str()) {
            warnings.push(format!(
                "graph entrypoint {} does not match a trigger node id",
                entrypoint.id
            ));
        }
    }

    if graph.nodes.iter().any(|node| node.kind == "trigger") && graph.entrypoints.is_empty() {
        warnings.push(
            "strategy.graph has trigger nodes but no graph.entrypoints; runtime will fall back to entry_trigger"
                .to_string(),
        );
    }
}

fn validate_graph_nodes(
    graph: &StrategyGraph,
    param_group_ids: &HashSet<String>,
    state: Option<&StrategyState>,
    errors: &mut Vec<String>,
) {
    let valid_kinds = HashSet::from([
        "trigger",
        "indicator",
        "condition",
        "state",
        "action",
        "risk",
        "flow",
    ]);
    let valid_state_names: HashSet<&str> = state
        .map(|state| {
            state
                .variables
                .iter()
                .map(|variable| variable.name.as_str())
                .collect()
        })
        .unwrap_or_default();
    let mut seen_ids = HashSet::new();

    for (index, node) in graph.nodes.iter().enumerate() {
        if node.id.trim().is_empty() {
            errors.push(format!("strategy.graph.nodes[{index}].id is required"));
        } else if !seen_ids.insert(node.id.clone()) {
            errors.push(format!("duplicate graph node id: {}", node.id));
        }
        if node.kind.trim().is_empty() {
            errors.push(format!("strategy.graph.nodes[{index}].kind is required"));
        } else if !valid_kinds.contains(node.kind.as_str()) {
            errors.push(format!(
                "strategy.graph.nodes[{index}].kind is invalid: {}",
                node.kind
            ));
        }

        if node.kind == "indicator" {
            if let Some(group_id) = yaml_string(node.data.get("param_group")) {
                if !param_group_ids.contains(&group_id) {
                    errors.push(format!(
                        "strategy.graph.nodes[{index}].data.param_group references unknown param group: {group_id}"
                    ));
                }
            }
        }

        let expression_field = match (node.kind.as_str(), yaml_string(node.data.get("mode")).as_deref()) {
            ("condition", Some("expression")) => Some("expression"),
            ("state", _) => Some("write_expression"),
            _ => None,
        };
        if let Some(field) = expression_field {
            if let Some(raw) = yaml_string(node.data.get(field)) {
                if let Err(error) = crate::graph_runtime::expression::validate_expression(&raw) {
                    errors.push(format!(
                        "strategy.graph.nodes[{index}] (node `{}`).data.{field} is not a valid expression: {error}",
                        node.id
                    ));
                }
            }
        }

        if node.kind == "state" {
            let variable_name = yaml_string(node.data.get("variable"));
            if let Some(variable_name) = variable_name {
                if !valid_state_names.contains(variable_name.as_str()) {
                    errors.push(format!(
                        "strategy.graph.nodes[{index}].data.variable references unknown state variable: {variable_name}"
                    ));
                }
            }
        }
    }
}

fn validate_graph_edges(graph: &StrategyGraph, errors: &mut Vec<String>) {
    let mut seen_ids = HashSet::new();
    let node_ids: HashSet<&str> = graph.nodes.iter().map(|node| node.id.as_str()).collect();
    for (index, edge) in graph.edges.iter().enumerate() {
        if edge.id.trim().is_empty() {
            errors.push(format!("strategy.graph.edges[{index}].id is required"));
        } else if !seen_ids.insert(edge.id.clone()) {
            errors.push(format!("duplicate graph edge id: {}", edge.id));
        }
        if edge.source.trim().is_empty() || edge.target.trim().is_empty() {
            errors.push(format!(
                "strategy.graph.edges[{index}] must define both source and target"
            ));
            continue;
        }
        if !node_ids.contains(edge.source.as_str()) {
            errors.push(format!(
                "strategy.graph.edges[{index}].source references unknown node: {}",
                edge.source
            ));
        }
        if !node_ids.contains(edge.target.as_str()) {
            errors.push(format!(
                "strategy.graph.edges[{index}].target references unknown node: {}",
                edge.target
            ));
        }
    }
}

fn yaml_mapping_string(value: &YamlValue, key: &str) -> Option<String> {
    let YamlValue::Mapping(mapping) = value else {
        return None;
    };
    mapping
        .get(&YamlValue::String(key.to_string()))
        .and_then(yaml_string_value)
}

pub fn scalar_to_string(value: &YamlValue) -> String {
    match value {
        YamlValue::String(s) => s.clone(),
        YamlValue::Number(n) => n.to_string(),
        YamlValue::Bool(b) => b.to_string(),
        YamlValue::Null => String::new(),
        other => serde_yaml::to_string(other)
            .unwrap_or_default()
            .trim()
            .to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::strategy::ensure_strategy_runtime_supported;

    const SAMPLE_YAML: &str = r#"
version: "1.0"
metadata:
  name: "MA Cross"
  description: "20-day MA crosses 60-day MA"
strategy:
  id: "ma_cross"
  category: "trend"
  indicators:
    - id: "ma_short"
      alias: "ma(20)"
      params: { period: 20 }
    - id: "ma_long"
      alias: "ma(60)"
      params: { period: 60 }
  entry:
    logic: "AND"
    conditions:
      - indicator: "ma(20)"
        operator: "crosses_above"
        compare_to: "ma(60)"
  exit:
    logic: "AND"
    conditions:
      - indicator: "ma(20)"
        operator: "crosses_below"
        compare_to: "ma(60)"
"#;

    #[test]
    fn contract_document_roundtrips() {
        for name in [
            "F01-basic-roundtrip",
            "F04-indicator-references",
            "F08-legacy-stage",
        ] {
            let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!(
                "../../../contracts/strategy/fixtures/{name}.kis.yaml"
            ));
            let parsed = parse_yaml_str(&std::fs::read_to_string(path).unwrap()).unwrap();
            let saved = to_yaml_str(&parsed).unwrap();
            let reloaded = parse_yaml_str(&saved).unwrap();
            assert_eq!(
                serde_json::to_value(&parsed).unwrap(),
                serde_json::to_value(&reloaded).unwrap()
            );
            assert_eq!(reloaded.version.as_deref(), Some("1.2"));
            if name.starts_with("F04") {
                let indicators = reloaded.strategy.indicators.as_ref().unwrap();
                assert_eq!(indicators[0].alias, "sma_1");
                assert_eq!(indicators[1].output.as_deref(), Some("signal"));
                assert_eq!(
                    reloaded.strategy.exit.as_ref().unwrap().conditions[0]
                        .output
                        .as_deref(),
                    Some("bear")
                );
                assert_eq!(
                    reloaded.strategy.params.as_ref().unwrap()["choice"]["type"].as_str(),
                    Some("select")
                );
            }
            if let Ok(dir) = std::env::var("P6_ROUNDTRIP_DIR") {
                std::fs::write(
                    std::path::Path::new(&dir).join(format!("rust-{name}.kis.yaml")),
                    saved,
                )
                .unwrap();
                if std::env::var_os("P6_CROSS_CHECK").is_some() {
                    for source in ["python", "builder"] {
                        let text = std::fs::read_to_string(
                            std::path::Path::new(&dir).join(format!("{source}-{name}.kis.yaml")),
                        )
                        .unwrap();
                        let mut cross = parse_yaml_str(&text).unwrap();
                        let roundtrip = parse_yaml_str(&to_yaml_str(&cross).unwrap()).unwrap();
                        assert_eq!(
                            serde_json::to_value(&cross).unwrap(),
                            serde_json::to_value(roundtrip).unwrap()
                        );
                        let mut expected = parsed.clone();
                        if name.starts_with("F08") && source == "builder" {
                            let graph = cross.strategy.graph.take().unwrap();
                            assert_eq!(graph.entrypoints[0].trigger, "bar_close");
                            assert_eq!(graph.nodes.len(), 1);
                            assert!(graph.edges.is_empty());
                            assert_eq!(
                                cross.strategy.builder_mode.take().as_deref(),
                                Some("stage_builder")
                            );
                            cross.ui = None;
                        }
                        for strategy in [&mut expected.strategy, &mut cross.strategy] {
                            for group in [
                                &mut strategy.entry,
                                &mut strategy.trading,
                                &mut strategy.exit,
                            ]
                            .into_iter()
                            .flatten()
                            {
                                for condition in &mut group.conditions {
                                    condition.series_target.get_or_insert_with(|| "self".into());
                                    condition
                                        .series_timeframe
                                        .get_or_insert_with(|| "context".into());
                                    condition
                                        .candle_reference
                                        .get_or_insert_with(|| "last_closed".into());
                                }
                            }
                        }
                        for metadata in [&mut expected.metadata, &mut cross.metadata] {
                            for date in [&mut metadata.created_at, &mut metadata.updated_at] {
                                if let Some(raw) = date {
                                    *raw = chrono::DateTime::parse_from_rfc3339(raw)
                                        .unwrap()
                                        .to_rfc3339();
                                }
                            }
                        }
                        assert_eq!(
                            serde_json::to_value(expected).unwrap(),
                            serde_json::to_value(cross).unwrap()
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn contract_rejects_output_alias_conflict() {
        let yaml = SAMPLE_YAML.replace(
            "operator: \"crosses_above\"",
            "operator: cross_above\n        output: signal\n        indicator_output: histogram",
        );
        assert!(parse_yaml_str(&yaml)
            .unwrap_err()
            .to_string()
            .contains("OUTPUT_ALIAS_CONFLICT"));
    }

    #[test]
    fn contract_rejects_unknown_execution_key() {
        let yaml = SAMPLE_YAML.replace(
            "operator: \"crosses_above\"",
            "operator: cross_above\n        typo: true",
        );
        assert!(parse_yaml_str(&yaml)
            .unwrap_err()
            .to_string()
            .contains("UNKNOWN_EXECUTION_KEY: strategy.entry.conditions[0].typo"));
    }

    #[test]
    fn contract_rejects_unknown_operator() {
        let yaml = SAMPLE_YAML.replace("crosses_above", "greater_than_or_equal");
        assert!(parse_yaml_str(&yaml)
            .unwrap_err()
            .to_string()
            .contains("OPERATOR_UNSUPPORTED"));
    }

    #[test]
    fn round_trip() {
        let s = parse_yaml_str(SAMPLE_YAML).expect("parse");
        let out = to_yaml_str(&s).expect("serialize");
        let s2 = parse_yaml_str(&out).expect("re-parse");
        assert_eq!(s.metadata.name, s2.metadata.name);
        assert_eq!(s.strategy.id, s2.strategy.id);
    }

    #[test]
    fn validate_ok() {
        let s = parse_yaml_str(SAMPLE_YAML).unwrap();
        let r = validate(&s);
        assert!(r.valid, "errors: {:?}", r.errors);
        assert_eq!(r.summary.indicator_count, 2);
        assert_eq!(r.summary.entry_conditions, 1);
        assert_eq!(r.summary.trading_conditions, 0);
    }

    #[test]
    fn validate_missing_name() {
        let mut s = parse_yaml_str(SAMPLE_YAML).unwrap();
        s.metadata.name = String::new();
        let r = validate(&s);
        assert!(!r.valid);
    }

    #[test]
    fn benchmark_indicator_has_no_registry_warning() {
        let yaml = r#"
metadata:
  name: "Unsupported indicator warning"
strategy:
  id: unsupported_indicator_warning
  indicators:
    - id: beta
      alias: probe
      params: { period: 252 }
  entry:
    logic: AND
    conditions:
      - indicator: probe
        operator: less_than
        value: 30
"#;
        let strategy = parse_yaml_str(yaml).expect("parse");
        let report = validate(&strategy);

        assert!(report.valid, "errors: {:?}", report.errors);
        assert!(!report.errors.iter().any(|message| message.contains("beta")));
        assert!(!report
            .warnings
            .iter()
            .any(|message| message.contains("beta")));
    }

    #[test]
    fn supported_indicator_has_no_registry_warning() {
        let yaml = r#"
metadata:
  name: "Supported indicator"
strategy:
  id: supported_indicator
  indicators:
    - id: sma
      alias: trend
      params: { period: 20 }
  entry:
    logic: AND
    conditions:
      - indicator: close
        operator: greater_than
        compare_to: trend
"#;
        let strategy = parse_yaml_str(yaml).expect("parse");
        let report = validate(&strategy);

        assert!(report.valid, "errors: {:?}", report.errors);
        assert!(report
            .warnings
            .iter()
            .all(|message| !message.contains("trend") && !message.contains("sma")));
    }

    fn doc_with(strategy_extra: &str, risk: &str, graph: &str) -> String {
        format!(
            r#"
version: "1.2"
metadata:
  name: "t"
strategy:
  id: "t"
  category: "test"
{strategy_extra}{graph}  entry:
    logic: "AND"
    conditions:
      - indicator: "close"
        operator: "greater_than"
        value: 0
{risk}"#
        )
    }

    fn parse_err(yaml: &str) -> String {
        match parse_yaml_str(yaml) {
            Ok(_) => panic!("expected rejection"),
            Err(err) => err.to_string(),
        }
    }

    /// #130: position_sizing 은 생략·null 만 미지정. 오타·누락·모순은 조용한 None 이 아니라 거절.
    #[test]
    fn position_sizing_is_fail_closed_when_present() {
        let ok = |extra: &str| parse_yaml_str(&doc_with(extra, "", "")).unwrap_or_else(|e| panic!("{extra}: {e}"));
        assert!(ok("").strategy.position_sizing.is_none());
        assert!(ok("  position_sizing: null\n").strategy.position_sizing.is_none());
        ok("  position_sizing:\n    basis: capital_pct\n    value: 10\n");
        ok("  position_sizing:\n    fixed_cash: 1000\n");
        for (extra, expect) in [
            ("  position_sizing: [1]\n", "EXECUTION_TYPE_MISMATCH: strategy.position_sizing: expected mapping"),
            ("  position_sizing:\n    basis: equity_percent\n    value: 10\n", "POSITION_SIZING_INVALID: strategy.position_sizing.basis"),
            ("  position_sizing:\n    basis: equity_pct\n    value: 0\n", "POSITION_SIZING_INVALID: strategy.position_sizing.value"),
            ("  position_sizing:\n    basis: equity_pct\n", "POSITION_SIZING_INVALID: strategy.position_sizing.value"),
            ("  position_sizing:\n    value: 10\n", "POSITION_SIZING_INVALID: strategy.position_sizing.basis"),
            ("  position_sizing: {}\n", "POSITION_SIZING_INVALID: strategy.position_sizing.basis"),
            ("  position_sizing:\n    fixed_cash: -5\n", "POSITION_SIZING_INVALID: strategy.position_sizing.fixed_cash"),
            ("  position_sizing:\n    fixed_cash: 1000\n    value: 5\n", "POSITION_SIZING_INVALID: strategy.position_sizing.basis"),
        ] {
            let err = parse_err(&doc_with(extra, "", ""));
            assert!(err.contains(expect), "{extra:?} -> {err}");
        }
    }

    /// #130: 존재하는 risk 블록은 enabled 필수, 켜졌으면 percent 필수, basis 는 별칭 표 안.
    #[test]
    fn risk_blocks_are_fail_closed_when_present() {
        let risk = |body: &str| doc_with("", &format!("risk:\n{body}"), "");
        parse_yaml_str(&risk("  stop_loss:\n    enabled: true\n    percent: 5\n    basis: account_pct\n")).expect("alias ok");
        parse_yaml_str(&risk("  stop_loss:\n    enabled: false\n")).expect("disabled without percent ok");
        for (body, expect) in [
            ("  stop_loss:\n    percent: 5\n", "RISK_FIELD_INVALID: risk.stop_loss.enabled"),
            ("  take_profit: {}\n", "RISK_FIELD_INVALID: risk.take_profit.enabled"),
            ("  stop_loss:\n    enabled: true\n", "RISK_FIELD_INVALID: risk.stop_loss.percent"),
            ("  trailing_stop:\n    enabled: true\n", "RISK_FIELD_INVALID: risk.trailing_stop.percent"),
            ("  break_even:\n    enabled: true\n    percent: 1\n    basis: moon\n", "RISK_FIELD_INVALID: risk.break_even.basis"),
            ("  stop_loss:\n    enabled: true\n    percent: -1\n", "RISK_FIELD_INVALID: risk.stop_loss.percent"),
        ] {
            let err = parse_err(&risk(body));
            assert!(err.contains(expect), "{body:?} -> {err}");
        }
    }

    /// S1: ATR·R배수·보유 한도·재진입 대기·추가매수 한도 왕복과 거부.
    #[test]
    fn s1_risk_extensions_roundtrip_and_reject() {
        let risk = |body: &str| doc_with("", &format!("risk:\n{body}"), "");
        let ok = "  stop_loss: {enabled: true, basis: atr, atr_period: 14, atr_multiplier: 2.5}\n  take_profit: {enabled: true, basis: r_multiple, r_multiple: 2}\n  trailing_stop: {enabled: true, basis: atr, atr_period: 10, atr_multiplier: 3}\n  time_stop: {enabled: false, max_bars: 20, max_days: 3}\n  reentry_cooldown: {enabled: true, bars: 4, after: loss_exit}\n  max_scale_in_count: 2\n";
        let parsed = parse_yaml_str(&risk(ok)).expect("S1 risk parses");
        let r = parsed.risk.as_ref().expect("risk");
        assert_eq!(r.stop_loss.as_ref().and_then(|c| c.atr_period), Some(14));
        assert_eq!(r.take_profit.as_ref().and_then(|c| c.r_multiple), Some(2.0));
        assert_eq!(r.time_stop.as_ref().and_then(|t| t.max_days), Some(3));
        assert_eq!(r.reentry_cooldown.as_ref().and_then(|c| c.bars), Some(4));
        assert_eq!(r.max_scale_in_count, Some(2));
        let again = parse_yaml_str(&serde_yaml::to_string(&parsed).unwrap()).expect("roundtrip");
        assert_eq!(again.risk.unwrap().max_scale_in_count, Some(2));
        for (body, expect) in [
            ("  stop_loss: {enabled: true, basis: atr, atr_multiplier: 2}\n", "RISK_FIELD_INVALID: risk.stop_loss.atr_period"),
            ("  stop_loss: {enabled: true, basis: atr, atr_period: 14}\n", "RISK_FIELD_INVALID: risk.stop_loss.atr_multiplier"),
            ("  stop_loss: {enabled: true, basis: atr, atr_period: 0, atr_multiplier: 2}\n", "RISK_FIELD_INVALID: risk.stop_loss.atr_period"),
            ("  stop_loss: {enabled: true, basis: atr, atr_period: 14, atr_multiplier: -1}\n", "RISK_FIELD_INVALID: risk.stop_loss.atr_multiplier"),
            ("  stop_loss: {enabled: false}\n  take_profit: {enabled: true, basis: r_multiple, r_multiple: 2}\n", "RISK_FIELD_INVALID: risk.take_profit.r_multiple"),
            ("  stop_loss: {enabled: true, percent: 3}\n  take_profit: {enabled: true, basis: r_multiple, r_multiple: 0}\n", "RISK_FIELD_INVALID: risk.take_profit.r_multiple"),
            ("  stop_loss: {enabled: true, basis: r_multiple, percent: 3}\n", "RISK_FIELD_INVALID: risk.stop_loss.basis"),
            ("  break_even: {enabled: true, basis: atr, percent: 1}\n", "RISK_FIELD_INVALID: risk.break_even.basis"),
            ("  time_stop: {enabled: false, max_bars: 0}\n", "RISK_FIELD_INVALID: risk.time_stop.max_bars"),
            ("  time_stop: {enabled: false, max_days: 0}\n", "RISK_FIELD_INVALID: risk.time_stop.max_days"),
            ("  reentry_cooldown: {enabled: true}\n", "RISK_FIELD_INVALID: risk.reentry_cooldown.bars"),
            ("  reentry_cooldown: {enabled: true, bars: 3, after: sometimes}\n", "RISK_FIELD_INVALID: risk.reentry_cooldown.after"),
            ("  max_scale_in_count: 0\n", "RISK_FIELD_INVALID: risk.max_scale_in_count"),
            ("  max_scale_in_countt: 1\n", "UNKNOWN_EXECUTION_KEY: risk.max_scale_in_countt"),
        ] {
            let err = parse_err(&risk(body));
            assert!(err.contains(expect), "{body:?} -> {err}");
        }
    }

    /// O1: `strategy.order` 정규화·왕복·거절. 생략은 market 과 같고 YAML 에 키가 생기지 않는다.
    #[test]
    fn o1_strategy_order_roundtrip_and_reject() {
        let doc = |order: &str| doc_with(&format!("  order:\n{order}"), "", "");
        let none = parse_yaml_str(&doc_with("", "", "")).expect("no order");
        assert!(none.strategy.order.is_none());
        assert!(!serde_yaml::to_string(&none).unwrap().contains("order:"));
        let ok = parse_yaml_str(&doc("    type: \" LIMIT \"\n    offset_pct: -0.5\n    time_in_force: \" day \"\n")).expect("limit parses");
        let o = ok.strategy.order.clone().expect("order");
        assert_eq!((o.order_type.as_deref(), o.offset_pct, o.time_in_force.as_deref()), (Some("limit"), Some(-0.5), Some("DAY")));
        let again = parse_yaml_str(&serde_yaml::to_string(&ok).unwrap()).expect("roundtrip");
        assert_eq!(again.strategy.order, ok.strategy.order);
        assert!(parse_yaml_str(&doc("    type: limit\n")).is_ok(), "limit without offset = 0 offset");
        assert!(parse_yaml_str(&doc("    type: market\n")).is_ok());
        assert!(parse_yaml_str(&doc("    type: stop\n    offset_ticks: 2\n    time_in_force: BAR\n")).is_ok());
        for (body, expect) in [
            ("    type: market\n    offset_pct: 1\n", "ORDER_FIELD_INVALID: strategy.order.offset_pct"),
            ("    type: market\n    time_in_force: DAY\n", "ORDER_FIELD_INVALID: strategy.order.time_in_force"),
            ("    offset_ticks: 1\n", "ORDER_FIELD_INVALID: strategy.order.offset_ticks"),
            ("    type: limit\n    offset_pct: 1\n    offset_ticks: 1\n", "ORDER_FIELD_INVALID: strategy.order.offset_ticks"),
            ("    type: stop\n", "ORDER_FIELD_INVALID: strategy.order.offset_pct"),
            ("    type: stop\n    offset_pct: 0\n", "ORDER_FIELD_INVALID: strategy.order.offset_pct"),
            ("    type: limit\n    offset_pct: 20.5\n", "ORDER_FIELD_INVALID: strategy.order.offset_pct"),
            ("    type: limit\n    offset_ticks: 501\n", "ORDER_FIELD_INVALID: strategy.order.offset_ticks"),
            ("    type: limit\n    offset_ticks: 1.5\n", "ORDER_FIELD_INVALID: strategy.order.offset_ticks"),
            ("    type: ioc\n", "ORDER_FIELD_INVALID: strategy.order.type"),
            ("    type: limit\n    time_in_force: GTC\n", "ORDER_FIELD_INVALID: strategy.order.time_in_force"),
            ("    type: limit\n    price: 3\n", "UNKNOWN_EXECUTION_KEY: strategy.order.price"),
        ] {
            let err = parse_err(&doc(body));
            assert!(err.contains(expect), "{body:?} -> {err}");
        }
    }

    /// O1: JSON 스키마(문서 계약 정본)와 파서 검사가 같은 order 를 받아들이고 거절한다.
    #[test]
    fn o1_schema_agrees_with_the_parser_on_normalized_orders() {
        let schema_accepts = |order: &str| {
            let value: serde_yaml::Value = serde_yaml::from_str(&doc_with(&format!("  order: {order}\n"), "", "")).unwrap();
            crate::strategy_check::validate_schema(&value, false).is_ok()
        };
        for ok in ["{type: market}", "{type: limit}", "{type: limit, offset_pct: -0.5, time_in_force: DAY}",
                   "{type: limit, offset_ticks: -2, time_in_force: BAR}", "{type: stop, offset_ticks: 2}", "{type: stop, offset_pct: -20}"] {
            assert!(schema_accepts(ok), "schema must accept {ok}");
            assert!(parse_yaml_str(&doc_with(&format!("  order: {ok}\n"), "", "")).is_ok(), "parser must accept {ok}");
        }
        for bad in ["{type: market, offset_pct: 1}", "{type: market, time_in_force: DAY}", "{offset_ticks: 1}", "{time_in_force: DAY}",
                    "{type: limit, offset_pct: 1, offset_ticks: 1}", "{type: stop}", "{type: stop, offset_pct: 0}", "{type: stop, offset_ticks: 0}",
                    "{type: limit, offset_pct: 20.5}", "{type: limit, offset_ticks: 501}", "{type: limit, offset_ticks: 1.5}",
                    "{type: ioc}", "{type: limit, time_in_force: GTC}", "{type: limit, price: 3}"] {
            assert!(!schema_accepts(bad), "schema must reject {bad}");
            assert!(parse_yaml_str(&doc_with(&format!("  order: {bad}\n"), "", "")).is_err(), "parser must reject {bad}");
        }
    }

    /// R2: 포트폴리오 위험 한도·atr_risk 사이징 왕복과 거부.
    #[test]
    fn r2_portfolio_risk_roundtrip_and_reject() {
        let both = |sizing: &str, risk: &str| doc_with(sizing, &format!("risk:\n{risk}"), "");
        let sizing_ok = "  position_sizing:\n    basis: atr_risk\n    value: 1\n    atr_period: 14\n    atr_multiplier: 2\n";
        let risk_ok = "  max_open_positions: 3\n  daily_loss_limit_pct: 2\n  max_drawdown_limit_pct: 10\n  min_cash_reserve_pct: 0\n  volatility_target: {enabled: true, target_annual_pct: 15, lookback_bars: 20, max_scale: 1}\n";
        let parsed = parse_yaml_str(&both(sizing_ok, risk_ok)).expect("R2 parses");
        let sizing = parsed.strategy.position_sizing.as_ref().expect("sizing");
        assert_eq!((sizing.atr_period, sizing.atr_multiplier), (Some(14), Some(2.0)));
        let r = parsed.risk.as_ref().expect("risk");
        assert_eq!((r.max_open_positions, r.min_cash_reserve_pct), (Some(3), Some(0.0)));
        assert_eq!(r.volatility_target.as_ref().and_then(|v| v.lookback_bars), Some(20));
        let again = parse_yaml_str(&serde_yaml::to_string(&parsed).unwrap()).expect("roundtrip");
        assert_eq!(again.risk.unwrap().max_drawdown_limit_pct, Some(10.0));
        for (sizing, risk, expect) in [
            ("", "  max_open_positions: 0\n", "RISK_FIELD_INVALID: risk.max_open_positions"),
            ("", "  daily_loss_limit_pct: 0\n", "RISK_FIELD_INVALID: risk.daily_loss_limit_pct"),
            ("", "  max_drawdown_limit_pct: 101\n", "RISK_FIELD_INVALID: risk.max_drawdown_limit_pct"),
            ("", "  min_cash_reserve_pct: 100\n", "RISK_FIELD_INVALID: risk.min_cash_reserve_pct"),
            ("", "  min_cash_reserve_pct: .nan\n", "RISK_FIELD_INVALID: risk.min_cash_reserve_pct"),
            ("", "  volatility_target: {enabled: true, lookback_bars: 20, max_scale: 1}\n", "RISK_FIELD_INVALID: risk.volatility_target.target_annual_pct"),
            ("", "  volatility_target: {enabled: true, target_annual_pct: 15, max_scale: 1}\n", "RISK_FIELD_INVALID: risk.volatility_target.lookback_bars"),
            ("", "  volatility_target: {enabled: false, lookback_bars: 2}\n", "RISK_FIELD_INVALID: risk.volatility_target.lookback_bars"),
            ("", "  volatility_target: {enabled: true, target_annual_pct: 15, lookback_bars: 20, max_scale: 0}\n", "RISK_FIELD_INVALID: risk.volatility_target.max_scale"),
            ("", "  volatility_target: {target_annual_pct: 15}\n", "RISK_FIELD_INVALID: risk.volatility_target.enabled"),
            ("", "  volatility_target: {enabled: false, target_pct: 15}\n", "UNKNOWN_EXECUTION_KEY: risk.volatility_target.target_pct"),
            ("  position_sizing:\n    basis: atr_risk\n    value: 1\n    atr_multiplier: 2\n", "", "POSITION_SIZING_INVALID: strategy.position_sizing.atr_period"),
            ("  position_sizing:\n    basis: atr_risk\n    value: 1\n    atr_period: 14\n", "", "POSITION_SIZING_INVALID: strategy.position_sizing.atr_multiplier"),
            ("  position_sizing:\n    basis: atr_risk\n    value: 101\n    atr_period: 14\n    atr_multiplier: 2\n", "", "POSITION_SIZING_INVALID: strategy.position_sizing.value"),
            ("  position_sizing:\n    basis: atr_risk\n    value: 1\n    atr_period: 14\n    atr_multiplier: 2\n    fixed_cash: 1000\n", "", "POSITION_SIZING_INVALID: strategy.position_sizing.fixed_cash"),
            ("  position_sizing:\n    basis: equity_pct\n    value: 10\n    atr_period: 14\n", "", "POSITION_SIZING_INVALID: strategy.position_sizing.atr_period"),
            ("  position_sizing:\n    fixed_cash: 1000\n    atr_multiplier: 2\n", "", "POSITION_SIZING_INVALID: strategy.position_sizing.atr_multiplier"),
        ] {
            let risk_block = if risk.is_empty() { "  max_open_positions: 1\n" } else { risk };
            let err = parse_err(&both(sizing, risk_block));
            assert!(err.contains(expect), "{sizing:?} {risk:?} -> {err}");
        }
    }

    /// #130: 청산 판정에 쓰이는(나가는 간선이 있는) 그래프 risk 노드는 짝 설정이 있어야 한다.
    #[test]
    fn graph_risk_nodes_require_their_pairing() {
        let graph = |rule: &str, data: &str| {
            format!(
                "  graph:\n    nodes:\n      - id: t\n        kind: trigger\n        data: {{trigger: bar_close}}\n      - id: r\n        kind: risk\n        data: {{{rule}{data}}}\n      - id: s\n        kind: action\n        data: {{action: sell}}\n    edges:\n      - {{id: e1, source: t, target: r}}\n      - {{id: e2, source: r, target: s, branch: \"true\"}}\n"
            )
        };
        let report = |risk: &str, g: &str| validate(&parse_yaml_str(&doc_with("", risk, g)).expect("parse"));
        let risk_sl = "risk:\n  stop_loss:\n    enabled: true\n    percent: 5\n";
        let paired = report(risk_sl, &graph("rule: stop_loss", ""));
        assert!(paired.valid, "paired: {:?}", paired.errors);
        let timed = report("", &graph("rule: time_stop", ", max_bars: 3"));
        assert!(timed.valid, "time_stop with max_bars: {:?}", timed.errors);
        let timed_risk_bars = report(
            "risk:\n  time_stop:\n    enabled: false\n    max_bars: 5\n",
            &graph("rule: time_stop", ""),
        );
        assert!(timed_risk_bars.valid, "time_stop paired via risk.time_stop.max_bars: {:?}", timed_risk_bars.errors);
        let timed_risk_days = report(
            "risk:\n  time_stop:\n    enabled: false\n    max_days: 3\n",
            &graph("rule: time_stop", ""),
        );
        assert!(timed_risk_days.valid, "time_stop paired via risk.time_stop.max_days: {:?}", timed_risk_days.errors);
        for (risk, g, label) in [
            ("", graph("rule: stop_loss", ""), "stop_loss unpaired"),
            ("risk:\n  break_even:\n    enabled: false\n", graph("rule: break_even", ""), "break_even disabled"),
            ("", graph("rule: time_stop", ", max_bars: 0"), "time_stop max_bars 0"),
            ("risk:\n  time_stop:\n    enabled: true\n    force_exit_at_hhmm: \"1515\"\n", graph("rule: time_stop", ""), "time_stop without bars or days"),
            ("", graph("rule: time_window_guard", ""), "guard without bounds"),
            ("", graph("rule: bogus", ""), "unknown rule"),
            ("", graph("max_bars: 3", ""), "missing rule"),
        ] {
            let r = report(risk, &g);
            assert!(!r.valid && r.errors.iter().any(|e| e.contains("RISK_NODE_CONFIG_MISSING")), "{label} -> {:?}", r.errors);
        }
    }

    /// F1: invalid expression text is rejected at validation with node id, position and token.
    #[test]
    fn f1_invalid_expressions_are_rejected_with_node_position_and_token() {
        let graph = |cond: &str, write: &str| {
            format!(
                "  graph:\n    nodes:\n      - id: t\n        kind: trigger\n        data: {{trigger: bar_close}}\n      - id: c1\n        kind: condition\n        data: {{mode: expression, expression: \"{cond}\"}}\n      - id: st1\n        kind: state\n        data: {{state_action: write, variable: v, write_expression: \"{write}\"}}\n    edges:\n      - {{id: e1, source: t, target: c1}}\n"
            )
        };
        let strategy_extra = "  state:\n    variables:\n      - {id: v, name: v, value_type: number, initial_value: 0}\n";
        let report = |g: &str| validate(&parse_yaml_str(&doc_with(strategy_extra, "", g)).expect("parse"));
        let ok = report(&graph("close > 1 and close - 1 > 0", "close-1"));
        assert!(ok.valid, "{:?}", ok.errors);
        let bad_cond = report(&graph("close > 1 foo close < 30", "close"));
        assert!(bad_cond.errors.iter().any(|e| e.contains("`c1`") && e.contains("position 10") && e.contains("`foo`")), "{:?}", bad_cond.errors);
        let bad_write = report(&graph("close > 1", "close 2"));
        assert!(bad_write.errors.iter().any(|e| e.contains("`st1`") && e.contains("write_expression") && e.contains("position")), "{:?}", bad_write.errors);
    }

    /// 운영 코드의 별칭 상수는 WTS·BT 공유 정본 contracts/strategy/defaults.json 과 100% 같아야 한다.
    #[test]
    fn alias_constants_match_the_shared_defaults_contract() {
        let defaults: serde_json::Value = serde_json::from_str(include_str!(
            "../../../../contracts/strategy/defaults.json"
        ))
        .expect("defaults.json");
        let table = |name: &str| -> std::collections::BTreeMap<String, String> {
            defaults[name].as_object().expect(name).iter()
                .map(|(k, v)| (k.clone(), v.as_str().expect("alias").to_string())).collect()
        };
        let consts = |pairs: &[(&str, &str)]| pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect::<std::collections::BTreeMap<_, _>>();
        assert_eq!(consts(normalization::POSITION_SIZING_ALIASES), table("position_sizing_aliases"));
        assert_eq!(consts(normalization::STOP_LOSS_BASIS_ALIASES), table("stop_loss_basis_aliases"));
        assert_eq!(normalization::STOP_LOSS_BASIS_DEFAULT, defaults["stop_loss_basis_default"].as_str().unwrap());
    }

    #[test]
    fn parse_disabled_risk_without_percent() {
        let yaml = r#"
version: "1.0"
metadata:
  name: "Risk Tolerant"
strategy:
  id: "risk_tolerant"
  category: "test"
  entry:
    logic: "AND"
    conditions:
      - indicator: "close"
        operator: "greater_than"
        value: 0
risk:
  stop_loss:
    enabled: false
  trailing_stop:
    enabled: false
"#;

        let parsed = parse_yaml_str(yaml).expect("parse disabled risk");
        let risk = parsed.risk.expect("risk");
        assert!(risk.stop_loss.expect("stop loss").percent.is_none());
        assert!(risk.trailing_stop.expect("trailing stop").percent.is_none());
    }

    #[test]
    fn validate_v2_graph_allows_graph_only_strategy_and_tracks_summary() {
        let yaml = r#"
version: "1.0"
metadata:
  name: "Graph Only"
strategy:
  id: "graph_only"
  category: "custom"
  version: 2
  builder_mode: algorithm_graph
  param_groups:
    trend_shared:
      title: "Trend"
  params:
    ema_period:
      type: number
      default: 20
      group: trend_shared
  state:
    variables:
      - id: state_position
        name: position_state
        value_type: string
        initial_value: flat
        scope: per_symbol
  graph:
    entry_trigger: bar_close
    entrypoints:
      - id: trigger_bar_close
        trigger: bar_close
    nodes:
      - id: trigger_bar_close
        kind: trigger
        title: "Bar"
        data:
          trigger: bar_close
      - id: indicator_trend
        kind: indicator
        title: "EMA"
        data:
          indicator_id: ema
          alias: trend_ema
          param_group: trend_shared
          params:
            period: "$params.ema_period"
    edges:
      - id: edge_trigger_trend
        source: trigger_bar_close
        target: indicator_trend
"#;

        let parsed = parse_yaml_str(yaml).expect("parse v2 graph");
        let report = validate(&parsed);
        assert!(report.valid, "errors: {:?}", report.errors);
        assert_eq!(report.summary.graph_nodes, 2);
        assert_eq!(report.summary.graph_edges, 1);
        assert_eq!(report.summary.runtime_params, 1);
        assert_eq!(report.summary.state_variables, 1);
    }

    #[test]
    fn validate_v2_graph_rejects_missing_param_group_and_unknown_state_variable() {
        let yaml = r#"
version: "1.0"
metadata:
  name: "Broken Graph"
strategy:
  id: "broken_graph"
  category: "custom"
  version: 2
  builder_mode: algorithm_graph
  params:
    ema_period:
      type: number
      default: 20
      group: trend_shared
  graph:
    nodes:
      - id: indicator_trend
        kind: indicator
        title: "EMA"
        data:
          indicator_id: ema
          param_group: trend_shared
      - id: write_state
        kind: state
        title: "State"
        data:
          variable: missing_state
          state_action: write
    edges: []
"#;

        let parsed = parse_yaml_str(yaml).expect("parse broken graph");
        let report = validate(&parsed);
        assert!(!report.valid);
        assert!(report
            .errors
            .iter()
            .any(|item| item.contains("unknown param group")));
        assert!(report
            .errors
            .iter()
            .any(|item| item.contains("unknown state variable")));
    }

    #[test]
    fn runtime_graph_limitations_detect_loop_only_after_native_state_support() {
        let yaml = r#"
version: "1.0"
metadata:
  name: "State Loop"
strategy:
  id: "state_loop"
  category: "custom"
  version: 2
  builder_mode: algorithm_graph
  state:
    variables:
      - id: highest
        name: highest_since_entry
        value_type: number
        initial_value: 0
        scope: per_symbol
  graph:
    nodes:
      - id: trigger_bar_close
        kind: trigger
        title: "Bar"
      - id: expr_gate
        kind: condition
        title: "Expr"
        data:
          mode: expression
      - id: write_state
        kind: state
        title: "State"
        data:
          variable: highest_since_entry
          state_action: write
      - id: loop_monitor
        kind: flow
        title: "Loop"
    edges:
      - id: edge_loop
        source: loop_monitor
        target: trigger_bar_close
        branch: loop
  entry:
    logic: AND
    conditions:
      - indicator: close
        operator: greater_than
        value: 0
"#;

        let parsed = parse_yaml_str(yaml).expect("parse state loop");
        let warnings = runtime_graph_limitations(&parsed);
        assert!(warnings.iter().any(|item| item.contains("loop edge")));
        assert!(!warnings
            .iter()
            .any(|item| item.contains("expression condition")));
        assert!(!warnings.iter().any(|item| item.contains("state node")));
    }

    #[test]
    fn runtime_graph_limitations_uses_the_watch_bot_trigger_contract() {
        let yaml = r#"
version: "1.0"
metadata:
  name: "All Runtime Triggers"
strategy:
  id: "all_runtime_triggers"
  category: "custom"
  builder_mode: algorithm_graph
  graph:
    nodes:
      - { id: trigger_bar, kind: trigger, title: "Bar", data: { trigger: bar_close } }
      - { id: trigger_quote, kind: trigger, title: "Quote", data: { trigger: quote_tick } }
      - { id: trigger_open, kind: trigger, title: "Open", data: { trigger: session_open } }
      - { id: trigger_close, kind: trigger, title: "Close", data: { trigger: session_close } }
      - { id: trigger_fill, kind: trigger, title: "Fill", data: { trigger: order_fill } }
      - { id: trigger_flat, kind: trigger, title: "Flat", data: { trigger: position_closed } }
    edges: []
  entry:
    logic: AND
    conditions:
      - indicator: close
        operator: greater_than
        value: 0
"#;

        let parsed = parse_yaml_str(yaml).expect("parse supported trigger graph");
        let warnings = runtime_graph_limitations(&parsed);
        assert!(
            !warnings
                .iter()
                .any(|item| item.contains("unsupported trigger")),
            "warnings: {warnings:?}"
        );

        let unsupported = yaml.replace("position_closed", "position_opened");
        let parsed = parse_yaml_str(&unsupported).expect("parse unsupported trigger graph");
        let warnings = runtime_graph_limitations(&parsed);
        assert!(
            warnings
                .iter()
                .any(|item| item.contains("unsupported trigger")),
            "warnings: {warnings:?}"
        );
    }

    #[test]
    fn runtime_graph_limitations_does_not_warn_for_convertible_legacy_trading_stage() {
        let yaml = r#"
version: "1.0"
metadata:
  name: "Trading Stage"
strategy:
  id: "trading_stage"
  category: "custom"
  entry:
    logic: AND
    conditions:
      - indicator: close
        operator: greater_than
        value: 0
  trading:
    logic: OR
    conditions:
      - indicator: close
        operator: less_than
        value: 0
  exit:
    logic: AND
    conditions:
      - indicator: close
        operator: less_than
        value: -1
"#;

        let parsed = parse_yaml_str(yaml).expect("parse trading stage");
        let report = validate(&parsed);
        assert!(report.valid, "errors: {:?}", report.errors);
        assert_eq!(report.summary.trading_conditions, 1);
        let warnings = runtime_graph_limitations(&parsed);
        assert!(warnings.is_empty(), "warnings: {warnings:?}");
    }

    #[test]
    fn curated_default_templates_parse_validate_and_runtime_guard() {
        const CURATED_TEMPLATES: [(&str, &str); 13] = [
            (
                "surge_breakout_trailing_1m",
                include_str!("../../backtester/templates/surge_breakout_trailing_1m.kis.yaml"),
            ),
            (
                "surge_breakout_breakeven_1m",
                include_str!("../../backtester/templates/surge_breakout_breakeven_1m.kis.yaml"),
            ),
            (
                "consecutive_moves",
                include_str!("../../backtester/templates/consecutive_moves.kis.yaml"),
            ),
            (
                "false_breakout",
                include_str!("../../backtester/templates/false_breakout.kis.yaml"),
            ),
            (
                "kospi_daily_breakout_15m_scale_in",
                include_str!(
                    "../../backtester/templates/kospi_daily_breakout_15m_scale_in.kis.yaml"
                ),
            ),
            (
                "ma_divergence",
                include_str!("../../backtester/templates/ma_divergence.kis.yaml"),
            ),
            (
                "momentum",
                include_str!("../../backtester/templates/momentum.kis.yaml"),
            ),
            (
                "short_term_reversal",
                include_str!("../../backtester/templates/short_term_reversal.kis.yaml"),
            ),
            (
                "sma_crossover",
                include_str!("../../backtester/templates/sma_crossover.kis.yaml"),
            ),
            (
                "strong_close",
                include_str!("../../backtester/templates/strong_close.kis.yaml"),
            ),
            (
                "trend_filter_signal",
                include_str!("../../backtester/templates/trend_filter_signal.kis.yaml"),
            ),
            (
                "volatility_breakout",
                include_str!("../../backtester/templates/volatility_breakout.kis.yaml"),
            ),
            (
                "week52_high",
                include_str!("../../backtester/templates/week52_high.kis.yaml"),
            ),
        ];

        for (template_id, yaml) in CURATED_TEMPLATES {
            let parsed = parse_yaml_str(yaml).unwrap_or_else(|err| {
                panic!("failed to parse curated template {template_id}: {err}")
            });
            let report = validate(&parsed);
            assert!(
                report.valid,
                "validation failed for {template_id}: errors={:?} warnings={:?}",
                report.errors, report.warnings
            );
            ensure_strategy_runtime_supported(&parsed).unwrap_or_else(|err| {
                panic!("runtime guard failed for curated template {template_id}: {err}")
            });
        }
    }

    #[test]
    fn validate_accepts_candlestick_conditions_and_rejects_blank_ones() {
        for pattern in ["hammer", "bullish_engulfing"] {
            let yaml = format!(
                r#"
metadata:
  name: "candle {pattern}"
strategy:
  id: candle_validate
  candlesticks:
    - {{id: {pattern}, alias: {pattern}}}
  entry:
    logic: AND
    conditions:
      - {{candlestick: {pattern}, signal: detected}}
"#
            );
            let strategy = parse_yaml_str(&yaml).expect("parse");
            let report = validate(&strategy);
            assert!(report.valid, "{pattern}: {:?}", report.errors);
        }
        let blank = r#"
metadata:
  name: "blank candle"
strategy:
  id: candle_blank
  entry:
    logic: AND
    conditions:
      - {candlestick: "   ", signal: detected}
"#;
        let report = validate(&parse_yaml_str(blank).expect("parse"));
        assert!(!report.valid);
        assert!(
            report.errors.iter().any(|error| error.contains("incomplete condition")),
            "{:?}",
            report.errors
        );
        let mut incomplete = parse_yaml_str(SAMPLE_YAML).expect("parse");
        let condition = &mut incomplete.strategy.entry.as_mut().unwrap().conditions[0];
        condition.indicator.clear();
        let report = validate(&incomplete);
        assert!(!report.valid);
        assert!(
            report.errors.iter().any(|error| error.contains("incomplete condition")),
            "{:?}",
            report.errors
        );
    }
}
