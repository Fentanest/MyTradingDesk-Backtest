//! Strategy executor — takes a parsed strategy + per-stock candles and emits
//! buy/sell/hold signals using the DSL evaluator.

#[cfg(test)]
pub use observation::evaluate_staged_observed;

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use serde_yaml::Value as YamlValue;

use crate::candle::Candle;
use crate::dsl::{self, Condition, Logic};
use crate::indicator_map::resolve_indicator;
use crate::parser::KisStrategy;

mod observation;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum Action {
    #[serde(rename = "BUY")]
    Buy,
    #[serde(rename = "SELL")]
    Sell,
    #[serde(rename = "HOLD")]
    Hold,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SignalResult {
    pub code: String,
    pub name: String,
    pub action: Action,
    pub strength: f64,
    pub reason: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StrategyStageDsl {
    pub entry: String,
    pub trading: String,
    pub exit: String,
}

fn json_string(value: Option<&Value>) -> Option<&str> {
    value
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
}

pub fn unsupported_algorithm_runtime_features_from_builder_state(state: &Value) -> Vec<String> {
    let mut warnings = Vec::new();
    let Some(nodes) = state
        .get("algorithm")
        .and_then(|value| value.get("graph"))
        .and_then(|value| value.get("nodes"))
        .and_then(Value::as_array)
    else {
        return warnings;
    };
    let edges = state
        .get("algorithm")
        .and_then(|value| value.get("graph"))
        .and_then(|value| value.get("edges"))
        .and_then(Value::as_array);

    let mut expression_nodes = 0;
    let mut state_nodes = 0;
    let mut action_nodes = 0;
    let mut risk_nodes = 0;
    let mut flow_nodes = 0;
    let mut loop_edges = 0;

    for node in nodes {
        let kind = json_string(node.get("kind")).unwrap_or_default();
        match kind {
            "condition"
                if json_string(node.get("data").and_then(|value| value.get("mode")))
                    == Some("expression") =>
            {
                expression_nodes += 1;
            }
            "state" => state_nodes += 1,
            "action" => action_nodes += 1,
            "risk" => risk_nodes += 1,
            "flow" => flow_nodes += 1,
            _ => {}
        }
    }

    for edge in edges.into_iter().flatten() {
        if json_string(edge.get("branch")) == Some("loop") {
            loop_edges += 1;
        }
    }

    if expression_nodes > 0 {
        warnings.push(format!(
            "builder algorithm graph contains {expression_nodes} expression condition node(s); current Rust execute/watch-bot/backtest runtime still relies on legacy entry/exit projection"
        ));
    }
    if state_nodes > 0 {
        warnings.push(format!(
            "builder algorithm graph contains {state_nodes} state node(s); current Rust execute/watch-bot/backtest runtime does not natively execute graph state memory yet"
        ));
    }
    if action_nodes > 0 || risk_nodes > 0 || flow_nodes > 0 || loop_edges > 0 {
        warnings.push(format!(
            "builder algorithm graph contains unsupported runtime control nodes/actions (action={action_nodes}, risk={risk_nodes}, flow={flow_nodes}, loop_edges={loop_edges}); runtime execution still follows legacy entry/exit summary"
        ));
    }

    warnings
}

pub fn ensure_builder_state_runtime_supported(state: &Value) -> Result<(), String> {
    let warnings = unsupported_algorithm_runtime_features_from_builder_state(state);
    if warnings.is_empty() {
        return Ok(());
    }
    Err(format!(
        "algorithm graph runtime not fully supported yet: {}",
        warnings.join(" / ")
    ))
}

pub fn ensure_strategy_runtime_supported(strategy: &KisStrategy) -> Result<(), String> {
    let warnings = crate::parser::runtime_graph_limitations(strategy);
    if warnings.is_empty() {
        return Ok(());
    }
    Err(format!(
        "strategy graph runtime not fully supported yet: {}",
        warnings.join(" / ")
    ))
}

#[derive(Debug, Clone)]
struct BuilderIndicator {
    indicator_id: String,
    output: Option<String>,
    params: BTreeMap<String, Value>,
}

#[cfg(test)]
pub fn builder_state_to_dsl(state: &Value) -> Result<(String, String), String> {
    let staged = builder_state_to_stage_dsl(state)?;
    Ok((staged.entry, staged.exit))
}

pub fn builder_state_to_stage_dsl(state: &Value) -> Result<StrategyStageDsl, String> {
    let indicators = collect_builder_indicators(state);
    let entry = state
        .get("entry")
        .or_else(|| state.get("buy_conditions"))
        .map(|node| builder_group_to_dsl(node, &indicators)).transpose()?
        .unwrap_or_default();
    let trading = state
        .get("trading")
        .map(|node| builder_group_to_dsl(node, &indicators)).transpose()?
        .unwrap_or_default();
    let exit = state
        .get("exit")
        .or_else(|| state.get("sell_conditions"))
        .map(|node| builder_group_to_dsl(node, &indicators)).transpose()?
        .unwrap_or_default();
    Ok(StrategyStageDsl { entry, trading, exit })
}

pub fn conditions_from_builder_state(state: &Value) -> Result<(Option<Condition>, Option<Condition>), String> {
    let (entry, _, exit) = conditions_from_builder_state_staged(state)?;
    Ok((entry, exit))
}

type StageConditions = (Option<Condition>, Option<Condition>, Option<Condition>);

pub fn conditions_from_builder_state_staged(state: &Value) -> Result<StageConditions, String> {
    let staged = builder_state_to_stage_dsl(state)?;
    let mut conditions = conditions_from_stage_dsl(&staged)?;
    for (group, parsed) in [
        (state.get("entry").or_else(|| state.get("buy_conditions")), &mut conditions.0),
        (state.get("trading"), &mut conditions.1),
        (state.get("exit").or_else(|| state.get("sell_conditions")), &mut conditions.2),
    ] {
        if let (Some(items), Some(parsed)) = (group.and_then(|g| g.get("conditions")).and_then(Value::as_array), parsed) {
            for (raw, expr) in items.iter().zip(&mut parsed.exprs) {
                expr.compare_scalar = raw.get("compareScalar").and_then(Value::as_f64);
                expr.compare_operation = raw.get("compareOperation").and_then(Value::as_str).map(str::to_string);
                if raw["candleScope"]["reference"].as_str() == Some("closed_offset") {
                    expr.candle_offset_bars = raw["candleScope"]["offsetBars"].as_u64().unwrap_or(1).max(1) as usize;
                }
            }
        }
    }
    Ok(conditions)
}

fn conditions_from_stage_dsl(staged: &StrategyStageDsl) -> Result<StageConditions, String> {
    let parse = |text: &str, logic| {
        if text.trim().is_empty() { Ok(None) }
        else { dsl::parse_condition(text, logic).map(Some).map_err(|e| e.to_string()) }
    };
    let conditions = (parse(&staged.entry, Logic::And)?, parse(&staged.trading, Logic::And)?, parse(&staged.exit, Logic::Or)?);
    for (stage, condition) in [("entry", &conditions.0), ("trading", &conditions.1), ("exit", &conditions.2)] {
        for (i, expr) in condition.iter().flat_map(|c| &c.exprs).enumerate() {
            for (side, operand) in [("left", &expr.left), ("right", &expr.right)] {
                if let dsl::Operand::Indicator { name, params } = operand {
                    crate::c1_preparation::requirements::validate_u36_native(name, params,
                        &format!("strategy.{stage}.conditions[{i}].{side}"))?;
                }
            }
        }
    }
    Ok(conditions)
}

/// Evaluate buy/sell conditions on a single stock's candle history.
pub fn evaluate(
    code: &str,
    candles: &[Candle],
    buy: Option<&Condition>,
    sell: Option<&Condition>,
) -> SignalResult {
    let buy_hit = buy
        .and_then(|c| dsl::eval_condition(c, candles))
        .unwrap_or(false);
    let sell_hit = sell
        .and_then(|c| dsl::eval_condition(c, candles))
        .unwrap_or(false);
    let (action, reason) = match (buy_hit, sell_hit) {
        (true, false) => (Action::Buy, "buy condition matched".to_string()),
        (false, true) => (Action::Sell, "sell condition matched".to_string()),
        (true, true) => (
            Action::Hold,
            "buy and sell both matched — conflict".to_string(),
        ),
        (false, false) => {
            let reason = if buy.is_none() && sell.is_none() {
                "no conditions defined".to_string()
            } else if candles.is_empty() {
                "no candle data".to_string()
            } else {
                "no signal".to_string()
            };
            (Action::Hold, reason)
        }
    };
    SignalResult {
        code: code.to_string(),
        name: code.to_string(),
        action,
        strength: if buy_hit {
            1.0
        } else if sell_hit {
            -1.0
        } else {
            0.0
        },
        reason,
    }
}

/// Evaluate entry/trading/exit stage conditions. Exit has priority while a
/// position is open; trading is evaluated only after entry and before exit.
pub fn evaluate_staged(
    code: &str,
    candles: &[Candle],
    entry: Option<&Condition>,
    trading: Option<&Condition>,
    exit: Option<&Condition>,
    holding_qty: u64,
) -> SignalResult {
    let entry_hit = entry
        .and_then(|c| dsl::eval_condition(c, candles))
        .unwrap_or(false);
    let trading_hit = trading
        .and_then(|c| dsl::eval_condition(c, candles))
        .unwrap_or(false);
    let exit_hit = exit
        .and_then(|c| dsl::eval_condition(c, candles))
        .unwrap_or(false);
    let has_position = holding_qty > 0;

    let (action, strength, reason) = if has_position && exit_hit {
        (
            Action::Sell,
            -1.0,
            "exit stage condition matched".to_string(),
        )
    } else if has_position && trading_hit {
        (
            Action::Buy,
            1.0,
            "trading stage scale-in condition matched".to_string(),
        )
    } else if !has_position && entry_hit {
        (
            Action::Buy,
            1.0,
            "entry stage condition matched".to_string(),
        )
    } else {
        let reason = if entry.is_none() && trading.is_none() && exit.is_none() {
            "no stage conditions defined".to_string()
        } else if candles.is_empty() {
            "no candle data".to_string()
        } else if has_position {
            "position open; no trading/exit signal".to_string()
        } else {
            "no entry signal".to_string()
        };
        (Action::Hold, 0.0, reason)
    };

    SignalResult {
        code: code.to_string(),
        name: code.to_string(),
        action,
        strength,
        reason,
    }
}

/// Default-only convenience wrapper used by the graph/legacy parity tests.
#[cfg(test)]
pub fn conditions_from_strategy(s: &KisStrategy) -> Result<(Option<Condition>, Option<Condition>), String> {
    conditions_from_strategy_with_params(s, &BTreeMap::new())
}

pub fn conditions_from_strategy_with_params(s: &KisStrategy, overrides: &BTreeMap<String, Value>) -> Result<(Option<Condition>, Option<Condition>), String> {
    let (entry, _, exit) = conditions_from_strategy_staged_with_params(s, overrides)?;
    Ok((entry, exit))
}

pub fn conditions_from_strategy_staged_with_params(s: &KisStrategy, overrides: &BTreeMap<String, Value>) -> Result<StageConditions, String> {
    let (resolved, _) = crate::param_resolution::resolve(s, overrides)?;
    let s = &resolved;
    validate_indicator_parameters(s)?;
    let staged = strategy_to_stage_dsl(s, overrides)?;
    let mut conditions = conditions_from_stage_dsl(&staged)?;
    for (raw, parsed) in [(&s.strategy.entry, &mut conditions.0), (&s.strategy.trading, &mut conditions.1), (&s.strategy.exit, &mut conditions.2)] {
        if let (Some(raw), Some(parsed)) = (raw, parsed) {
            for (raw, expr) in raw.conditions.iter().zip(&mut parsed.exprs) {
                expr.compare_scalar = raw.compare_scalar;
                expr.compare_operation = raw.compare_operation.clone();
                // Candlestick lowering already shifts the native source series.
                // Only other conditions still need the expression cursor offset.
                if raw.candlestick.is_none() && raw.candle_reference.as_deref() == Some("closed_offset") {
                    expr.candle_offset_bars = raw.candle_offset_bars.as_ref().and_then(YamlValue::as_u64).unwrap_or(1).max(1) as usize;
                }
            }
        }
    }
    Ok(conditions)
}

pub(crate) fn validate_indicator_parameters(s: &KisStrategy) -> Result<(), String> {
    for (i, indicator) in s.strategy.indicators.iter().flatten().enumerate() {
        let params = indicator.params.iter()
            .map(|(key, value)| (key.clone(), yaml_scalar_to_json(value))).collect();
        let output = indicator.output.as_deref().unwrap_or("value");
        crate::indicator_map::validate_indicator_params(
            &indicator.id, output, &params, &format!("strategy.indicators[{i}].params"), false)?;
        crate::c1_preparation::requirements::validate_u36_builder(
            &indicator.id, output, &params,
            &format!("strategy.indicators[{i}].params"))?;
    }
    // Explicit series coordinates come only from conditions that name them.
    let mut scopes: BTreeMap<String, String> = BTreeMap::new();
    for node in [&s.strategy.entry, &s.strategy.trading, &s.strategy.exit].into_iter().flatten() {
        for condition in node.all_conditions() {
            let has_scope = [&condition.series_target, &condition.series_timeframe]
                .iter()
                .any(|v| v.as_deref().is_some_and(|t| !t.trim().is_empty()));
            if !has_scope {
                continue;
            }
            let key = format!(
                "{}@{}",
                crate::graph_runtime::model::normalize_series_target(condition.series_target.as_deref().unwrap_or("")),
                crate::graph_runtime::model::normalize_series_timeframe(condition.series_timeframe.as_deref().unwrap_or(""), ""),
            );
            let operands = [condition.compare_to.as_ref().or(condition.value.as_ref()), condition.compare_low.as_ref(), condition.compare_high.as_ref()];
            for alias in std::iter::once(condition.indicator.trim().to_string())
                .chain(operands.into_iter().filter_map(|o| o.and_then(YamlValue::as_str).map(|a| a.trim().to_string())))
            {
                scopes.entry(alias).or_insert_with(|| key.clone());
            }
        }
    }
    let decls = s.strategy.indicators.iter().flatten().enumerate().map(|(i, indicator)| {
        let alias = if indicator.alias.trim().is_empty() { indicator.id.trim() } else { indicator.alias.trim() };
        crate::indicator_map::SourceDecl {
            alias,
            source: indicator.params.get("source").and_then(YamlValue::as_str),
            indicator_id: indicator.id.trim(),
            series: scopes.get(alias).cloned().unwrap_or_else(|| "self@".to_string()),
            series_explicit: scopes.contains_key(alias),
            path: format!("strategy.indicators[{i}].params"),
        }
    }).collect::<Vec<_>>();
    crate::indicator_map::validate_source_graph(&decls)?;
    Ok(())
}

pub(crate) fn validate_condition(cond: &crate::parser::Condition, path: &str) -> Result<(), String> {
    // One rule set for documents and typed callers (negate/between/temporal/trend/slope + RHS).
    let raw = serde_yaml::to_value(cond).map_err(|e| e.to_string())?;
    if cond.candlestick.is_some() {
        return crate::parser::normalization::validate_condition_fields(&raw, path);
    }
    // Operator spelling is checked first, as before.
    crate::parser::normalization::operator_normalization(&YamlValue::from(cond.operator.as_str()), "condition.operator")?;
    crate::parser::normalization::validate_condition_fields(&raw, path)
}

#[cfg(test)]
pub fn strategy_to_dsl(s: &KisStrategy, overrides: &BTreeMap<String, Value>) -> Result<(String, String), String> {
    let staged = strategy_to_stage_dsl(s, overrides)?;
    Ok((staged.entry, staged.exit))
}

pub fn strategy_to_stage_dsl(
    s: &KisStrategy,
    overrides: &BTreeMap<String, Value>,
) -> Result<StrategyStageDsl, String> {
    let resolved = if s.strategy.candlesticks.is_some() {
        Some(crate::param_resolution::resolve(s, overrides)?.0)
    } else { None };
    let lowered = crate::candlestick::lower(resolved.as_ref().unwrap_or(s))?;
    let s = &lowered;
    let param_values = collect_strategy_param_values(s, overrides);
    let indicators = collect_strategy_indicators(s, &param_values);
    for (alias, indicator) in &indicators {
        validate_operand_output(alias, indicator.output.as_deref(), &indicators)?;
    }
    let entry = s
        .strategy
        .entry
        .as_ref()
        .map(|node| strategy_group_to_dsl(node, &indicators, &param_values)).transpose()?
        .unwrap_or_default();
    let trading = s
        .strategy
        .trading
        .as_ref()
        .map(|node| strategy_group_to_dsl(node, &indicators, &param_values)).transpose()?
        .unwrap_or_default();
    let exit = s
        .strategy
        .exit
        .as_ref()
        .map(|node| strategy_group_to_dsl(node, &indicators, &param_values)).transpose()?
        .unwrap_or_default();
    Ok(StrategyStageDsl { entry, trading, exit })
}

fn collect_strategy_param_values(
    s: &KisStrategy,
    overrides: &BTreeMap<String, Value>,
) -> BTreeMap<String, Value> {
    let mut out = BTreeMap::new();
    for (name, def) in s.strategy.params.iter().flatten() {
        let value = overrides
            .get(name)
            .cloned()
            .unwrap_or_else(|| param_default_value(def));
        out.insert(name.clone(), value);
    }
    out
}

fn param_default_value(def: &YamlValue) -> Value {
    if let YamlValue::Mapping(map) = def {
        if let Some(default) = map.get(&YamlValue::String("default".to_string())) {
            return yaml_scalar_to_json(default);
        }
    }
    yaml_scalar_to_json(def)
}

fn yaml_scalar_to_json(value: &YamlValue) -> Value {
    match value {
        YamlValue::Bool(v) => Value::Bool(*v),
        YamlValue::Number(v) => serde_json::to_value(v).unwrap_or(Value::Null),
        YamlValue::String(v) => Value::String(v.clone()),
        YamlValue::Null => Value::Null,
        other => serde_json::to_value(other).unwrap_or(Value::Null),
    }
}

fn collect_strategy_indicators(
    s: &KisStrategy,
    params: &BTreeMap<String, Value>,
) -> BTreeMap<String, BuilderIndicator> {
    let mut out = BTreeMap::new();
    let Some(items) = s.strategy.indicators.as_ref() else {
        return out;
    };
    for item in items {
        let alias = if item.alias.trim().is_empty() {
            item.id.trim()
        } else {
            item.alias.trim()
        };
        if alias.is_empty() {
            continue;
        }
        let resolved = item
            .params
            .iter()
            .map(|(key, value)| (key.clone(), resolve_yaml_reference(value, params)))
            .collect();
        // Resolve `id` through the same `$param` mechanism as params so the MA
        // *type* (e.g. `id: $signal_ma_type` -> "sma"/"ema") can be user-selected.
        // Falls back to the literal id for non-`$` ids or unresolved refs.
        let resolved_id = match resolve_yaml_reference(&YamlValue::String(item.id.clone()), params)
        {
            Value::String(s) if !s.trim().is_empty() && !s.starts_with('$') => s,
            _ => item.id.clone(),
        };
        out.insert(
            alias.to_string(),
            BuilderIndicator {
                output: item.output.clone(),
                indicator_id: resolved_id,
                params: resolved,
            },
        );
    }
    out
}

fn resolve_yaml_reference(value: &YamlValue, params: &BTreeMap<String, Value>) -> Value {
    match value {
        YamlValue::String(raw) => {
            if let Some(name) = raw.strip_prefix("$params.") {
                return params
                    .get(name)
                    .cloned()
                    .unwrap_or_else(|| Value::String(raw.clone()));
            }
            if let Some(name) = raw.strip_prefix('$') {
                return params
                    .get(name)
                    .cloned()
                    .unwrap_or_else(|| Value::String(raw.clone()));
            }
            Value::String(raw.clone())
        }
        other => yaml_scalar_to_json(other),
    }
}

fn strategy_group_to_dsl(
    node: &crate::parser::LogicNode,
    indicators: &BTreeMap<String, BuilderIndicator>,
    params: &BTreeMap<String, Value>,
) -> Result<String, String> {
    let logic = node.logic.to_uppercase();
    let connector = if logic == "OR" { " OR " } else { " AND " };
    let mut parts = Vec::new();
    // The single-expression DSL cannot express NOT, nested groups, between, trend,
    // slope, temporal or calendar operands; never evaluate them as a flat group.
    for cond in node.all_conditions() {
        validate_condition(cond, "legacy.condition")?;
    }
    if node.uses_extended_syntax() {
        return Err("EXTENDED_CONDITION_UNSUPPORTED: nested groups, negate, between, rising/falling, temporal, slope_bars and weekday need the graph engine".into());
    }
    for cond in &node.conditions {
        validate_condition(cond, "legacy.condition")?;
        validate_operand_output(&cond.indicator, cond.output.as_deref(), indicators)?;
        if let Some(YamlValue::String(alias)) = cond.compare_to.as_ref().or(cond.value.as_ref()) {
            validate_operand_output(alias, cond.compare_output.as_deref(), indicators)?;
        }
        let left = strategy_condition_operand_expr(
            &cond.indicator,
            cond.output.as_deref().or_else(|| indicators.get(&cond.indicator).and_then(|i| i.output.as_deref())).unwrap_or("value"),
            indicators,
        );
        let right = cond
            .compare_to
            .as_ref()
            .or(cond.value.as_ref())
            .map(|value| {
                if let Some(compare_output) = cond.compare_output.as_deref() {
                    if let YamlValue::String(raw) = value {
                        return strategy_condition_operand_expr(raw, compare_output, indicators);
                    }
                }
                strategy_yaml_expr(value, indicators, params)
            })
            .unwrap_or_default();
        let op = map_operator(&cond.operator)?;
        if !left.is_empty() && !right.is_empty() {
            parts.push(format!("{left} {op} {right}"));
        }
    }
    Ok(parts.join(connector))
}

fn strategy_yaml_expr(
    value: &YamlValue,
    indicators: &BTreeMap<String, BuilderIndicator>,
    params: &BTreeMap<String, Value>,
) -> String {
    match value {
        YamlValue::String(raw) => {
            if let Some(name) = raw.strip_prefix("$params.") {
                return params
                    .get(name)
                    .map(value_to_string)
                    .filter(|v| !v.is_empty())
                    .unwrap_or_default();
            }
            if let Some(name) = raw.strip_prefix('$') {
                return params
                    .get(name)
                    .map(value_to_string)
                    .filter(|v| !v.is_empty())
                    .unwrap_or_default();
            }
            strategy_operand_expr(raw, indicators)
        }
        YamlValue::Number(_) | YamlValue::Bool(_) | YamlValue::Null => {
            crate::parser::scalar_to_string(value)
        }
        YamlValue::Sequence(items) => items
            .iter()
            .map(|item| strategy_yaml_expr(item, indicators, params))
            .filter(|item| !item.is_empty())
            .collect::<Vec<_>>()
            .join(","),
        YamlValue::Mapping(_) => crate::parser::scalar_to_string(value),
        _ => String::new(),
    }
}

fn validate_operand_output(
    alias: &str,
    output: Option<&str>,
    indicators: &BTreeMap<String, BuilderIndicator>,
) -> Result<(), String> {
    if let Some(ind) = indicators.get(alias) {
        let output = output.or(ind.output.as_deref()).unwrap_or("value");
        crate::c1_preparation::requirements::validate_u36_builder(
            &ind.indicator_id, output, &ind.params, &format!("indicators.{alias}.params"))?;
        // Unknown indicator IDs may still use the existing executable DSL alias
        // fallback. A known indicator's invalid output must never take it.
        if resolve_indicator(&ind.indicator_id, output, &ind.params).is_none()
            && resolve_indicator(&ind.indicator_id, "value", &ind.params).is_some()
        {
            return Err(format!("OUTPUT_UNSUPPORTED: indicators.{alias}.output={output}"));
        }
    }
    Ok(())
}

fn strategy_condition_operand_expr(
    alias: &str,
    output: &str,
    indicators: &BTreeMap<String, BuilderIndicator>,
) -> String {
    let Some(ind) = indicators.get(alias) else {
        return alias.to_string();
    };
    let generated = builder_indicator_expr(alias, output, indicators);
    if resolve_indicator(&ind.indicator_id, output, &ind.params).is_none() && alias.contains('(') {
        alias.to_string()
    } else {
        generated
    }
}

fn strategy_operand_expr(alias: &str, indicators: &BTreeMap<String, BuilderIndicator>) -> String {
    strategy_condition_operand_expr(alias, indicators.get(alias).and_then(|i| i.output.as_deref()).unwrap_or("value"), indicators)
}

fn collect_builder_indicators(state: &Value) -> BTreeMap<String, BuilderIndicator> {
    let mut out = BTreeMap::new();
    let Some(items) = state.get("indicators").and_then(|v| v.as_array()) else {
        return out;
    };
    for item in items {
        let Some(alias) = item.get("alias").and_then(|v| v.as_str()) else {
            continue;
        };
        let indicator_id = item
            .get("indicatorId")
            .or_else(|| item.get("id"))
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string();
        let params = item
            .get("params")
            .and_then(|v| v.as_object())
            .map(|m| m.iter().map(|(k, v)| (k.clone(), v.clone())).collect())
            .unwrap_or_default();
        out.insert(
            alias.to_string(),
            BuilderIndicator {
                output: item.get("output").and_then(Value::as_str).map(str::to_string),
                indicator_id,
                params,
            },
        );
    }
    out
}

fn builder_group_to_dsl(node: &Value, indicators: &BTreeMap<String, BuilderIndicator>) -> Result<String, String> {
    let logic = node
        .get("logic")
        .and_then(|v| v.as_str())
        .unwrap_or("AND")
        .to_uppercase();
    let Some(conditions) = node.get("conditions").and_then(|v| v.as_array()) else {
        return Ok(String::new());
    };
    let connector = if logic == "OR" { " OR " } else { " AND " };
    let mut parts = Vec::new();
    for cond in conditions {
        crate::parser::normalization::validate_scalar(cond.get("compareScalar").and_then(Value::as_f64),
            cond.get("compareOperation").and_then(Value::as_str), "builder.condition")?;
        if cond
            .get("isCandlestick")
            .and_then(|v| v.as_bool())
            .unwrap_or(false)
        {
            if let Some(alias) = cond.get("candlestickAlias").and_then(|v| v.as_str()) {
                let suffix = match cond
                    .get("candlestickSignal")
                    .and_then(|v| v.as_str())
                    .unwrap_or("detected")
                {
                    "bullish" => " > 0",
                    "bearish" => " < 0",
                    _ => " != 0",
                };
                let indicator = indicators.get(alias).ok_or_else(|| format!("CANDLESTICK_UNKNOWN: {alias}"))?;
                if crate::candlestick::warmup(&indicator.indicator_id).is_none() {
                    return Err(format!("CANDLESTICK_UNSUPPORTED: {}", indicator.indicator_id));
                }
                let expression = builder_indicator_expr(alias, "value", indicators);
                parts.push(format!("{expression}{suffix}"));
            }
            continue;
        }
        let left = format_builder_operand(cond.get("left"), indicators);
        let right = format_builder_operand(cond.get("right"), indicators);
        let op = map_operator(
            cond.get("operator")
                .and_then(|v| v.as_str())
                .unwrap_or(""),
        )?;
        if !left.is_empty() && !right.is_empty() {
            parts.push(format!("{left} {op} {right}"));
        }
    }
    Ok(parts.join(connector))
}

fn format_builder_operand(
    node: Option<&Value>,
    indicators: &BTreeMap<String, BuilderIndicator>,
) -> String {
    let Some(node) = node else {
        return String::new();
    };
    match node
        .get("type")
        .and_then(|v| v.as_str())
        .unwrap_or_default()
    {
        "indicator" => {
            let alias = node
                .get("indicatorAlias")
                .and_then(|v| v.as_str())
                .unwrap_or_default();
            let output = node
                .get("indicatorOutput")
                .and_then(|v| v.as_str())
                .unwrap_or("value");
            builder_indicator_expr(alias, output, indicators)
        }
        "price" => node
            .get("priceField")
            .and_then(|v| v.as_str())
            .unwrap_or("close")
            .to_string(),
        "value" => {
            let raw = node.get("value").cloned().unwrap_or(Value::Null);
            match raw {
                Value::Number(n) => n.to_string(),
                Value::String(s) => s,
                _ => "0".to_string(),
            }
        }
        _ => String::new(),
    }
}

fn map_operator(op: &str) -> Result<&'static str, String> {
    let normalized = crate::parser::normalization::operator_normalization(&YamlValue::from(op), "condition.operator")?;
    Ok(match normalized.as_str().unwrap() {
        "greater_than" | "breaks" => ">", "less_than" => "<",
        "greater_equal" => ">=", "less_equal" => "<=",
        "cross_above" => "crosses_above", "cross_below" => "crosses_below",
        "equal" => "==", "not_equal" => "!=",
        other => return Err(format!("EXTENDED_CONDITION_UNSUPPORTED: operator {other} needs the graph engine")),
    })
}

fn builder_indicator_expr(
    alias: &str,
    output: &str,
    indicators: &BTreeMap<String, BuilderIndicator>,
) -> String {
    let Some(ind) = indicators.get(alias) else {
        return alias.to_string();
    };
    let p_int = |key: &str, default: i64| -> i64 {
        ind.params
            .get(key)
            .and_then(value_to_i64)
            .unwrap_or(default)
    };
    if let Some(resolved) = resolve_indicator(&ind.indicator_id, output, &ind.params) {
        return resolved.to_dsl_expr();
    }
    match ind.indicator_id.as_str() {
        "beta" => format!("beta({})", p_int("period", 252)),
        "alpha" => format!("alpha({})", p_int("period", 252)),
        other => {
            let params = ind
                .params
                .values()
                .map(value_to_string)
                .filter(|v| !v.is_empty())
                .collect::<Vec<_>>()
                .join(",");
            if params.is_empty() {
                other.to_string()
            } else {
                format!("{other}({params})")
            }
        }
    }
}

fn value_to_i64(v: &Value) -> Option<i64> {
    match v {
        Value::Number(n) => n.as_i64().or_else(|| n.as_f64().map(|f| f as i64)),
        Value::String(s) => s.parse().ok(),
        _ => None,
    }
}

fn value_to_string(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::candle::Candle;

    fn c(v: f64) -> Candle {
        Candle {
            ts: 0,
            open: v,
            high: v,
            low: v,
            close: v,
            volume: 0.0,
        }
    }

    #[test]
    fn evaluates_simple_buy() {
        let buy = dsl::parse_condition("close > 100", Logic::And).unwrap();
        let candles: Vec<Candle> = vec![c(50.0), c(150.0)];
        let r = evaluate("005930", &candles, Some(&buy), None);
        assert!(matches!(r.action, Action::Buy));
    }

    #[test]
    fn no_conditions_hold() {
        let r = evaluate("005930", &[c(1.0)], None, None);
        assert!(matches!(r.action, Action::Hold));
    }

    #[test]
    fn maximum_minimum_source_routes_to_high_low_dsl() {
        let mut indicators = BTreeMap::new();
        indicators.insert(
            "m_close".to_string(),
            BuilderIndicator {
                output: None,
                indicator_id: "maximum".to_string(),
                params: BTreeMap::from([("period".to_string(), Value::from(10))]),
            },
        );
        indicators.insert(
            "m_high".to_string(),
            BuilderIndicator {
                output: None,
                indicator_id: "maximum".to_string(),
                params: BTreeMap::from([
                    ("period".to_string(), Value::from(10)),
                    ("source".to_string(), Value::from("high")),
                ]),
            },
        );
        indicators.insert(
            "n_low".to_string(),
            BuilderIndicator {
                output: None,
                indicator_id: "minimum".to_string(),
                params: BTreeMap::from([
                    ("period".to_string(), Value::from(10)),
                    ("source".to_string(), Value::from("low")),
                ]),
            },
        );

        // default/close → close-based rolling extreme; high/low → the price-field
        // rolling extreme with offset 0 (current bar included).
        assert_eq!(
            builder_indicator_expr("m_close", "value", &indicators),
            "highest(10)"
        );
        assert_eq!(
            builder_indicator_expr("m_high", "value", &indicators),
            "highest_high(10,0)"
        );
        assert_eq!(
            builder_indicator_expr("n_low", "value", &indicators),
            "lowest_low(10,0)"
        );
    }

    #[test]
    fn builder_dsl_uses_the_same_indicator_mapping_as_graph_runtime() {
        for (id, output) in [
            ("bollinger", "upper"),
            ("volume_ratio", "value"),
            ("high_breakout_level", "value"),
            ("higher_tf_rsi_regime", "bear"),
            ("time_window_guard", "force_exit"),
        ] {
            let params = BTreeMap::new();
            let indicators = BTreeMap::from([(
                "probe".to_string(),
                BuilderIndicator {
                    output: None,
                    indicator_id: id.to_string(),
                    params: params.clone(),
                },
            )]);
            assert_eq!(
                builder_indicator_expr("probe", output, &indicators),
                resolve_indicator(id, output, &params)
                    .unwrap()
                    .to_dsl_expr(),
                "{id}/{output}"
            );
        }
    }

    #[test]
    fn unresolved_builder_indicator_keeps_the_legacy_expression_alias_fallback() {
        // DEMA is implemented by U36A; this fixture must remain unresolved.
        assert!(resolve_indicator("unimplemented_fixture", "value", &BTreeMap::new()).is_none());
        let indicators = BTreeMap::from([(
            "rsi(14)".to_string(),
            BuilderIndicator {
                output: None,
                indicator_id: "unimplemented_fixture".to_string(),
                params: BTreeMap::from([("period".to_string(), Value::from(252))]),
            },
        )]);

        assert_eq!(
            strategy_condition_operand_expr("rsi(14)", "value", &indicators),
            "rsi(14)"
        );
    }

    #[test]
    fn builder_state_round_trip() {
        let js = serde_json::json!({
            "indicators": [
                {"alias": "fast", "indicatorId": "sma", "params": {"period": 5}},
                {"alias": "slow", "indicatorId": "sma", "params": {"period": 20}}
            ],
            "entry": {
                "logic": "AND",
                "conditions": [
                    {
                        "left": {"type": "indicator", "indicatorAlias": "fast", "indicatorOutput": "value"},
                        "operator": "cross_above",
                        "right": {"type": "indicator", "indicatorAlias": "slow", "indicatorOutput": "value"}
                    }
                ]
            },
            "exit": {
                "logic": "OR",
                "conditions": [
                    {
                        "left": {"type": "price", "priceField": "close"},
                        "operator": "less_than",
                        "right": {"type": "value", "value": 100}
                    }
                ]
            }
        });
        let (buy_dsl, sell_dsl) = builder_state_to_dsl(&js).unwrap();
        assert_eq!(buy_dsl, "ma(5) crosses_above ma(20)");
        assert_eq!(sell_dsl, "close < 100");
        let (buy, sell) = conditions_from_builder_state(&js).unwrap();
        assert!(buy.is_some());
        assert!(sell.is_some());
    }

    #[test]
    fn builder_state_runtime_guard_rejects_expression_and_state_loops() {
        let js = serde_json::json!({
            "algorithm": {
                "graph": {
                    "nodes": [
                        {"id": "trigger_bar_close", "kind": "trigger"},
                        {"id": "expr_gate", "kind": "condition", "data": {"mode": "expression"}},
                        {"id": "write_state", "kind": "state", "data": {"variable": "highest_since_entry", "state_action": "write"}},
                        {"id": "loop_monitor", "kind": "flow"}
                    ],
                    "edges": [
                        {"id": "edge_loop", "source": "loop_monitor", "target": "trigger_bar_close", "branch": "loop"}
                    ]
                }
            }
        });

        let message = ensure_builder_state_runtime_supported(&js).expect_err("unsupported graph");
        assert!(message.contains("algorithm graph runtime not fully supported yet"));
        assert!(message.contains("expression condition"));
        assert!(message.contains("state node"));
    }

    #[test]
    fn closed_offset_clamps_zero_to_one_builder_state() {
        let mk = |n: u64| {
            serde_json::json!({
                "indicators": [{"alias": "fast", "indicatorId": "sma", "params": {"period": 5}}],
                "entry": {"logic": "AND", "conditions": [{
                    "left": {"type": "indicator", "indicatorAlias": "fast", "indicatorOutput": "value"},
                    "operator": "greater_than",
                    "right": {"type": "value", "value": 1},
                    "candleScope": {"reference": "closed_offset", "offsetBars": n}
                }]}
            })
        };
        for (input, want) in [(0u64, 1usize), (1, 1), (2, 2)] {
            let (entry, _, _) = conditions_from_builder_state_staged(&mk(input)).unwrap();
            assert_eq!(entry.unwrap().exprs[0].candle_offset_bars, want, "offsetBars={input}");
        }
    }

    #[test]
    fn closed_offset_clamps_zero_to_one_strategy_yaml() {
        let yaml = |n: u64| format!(
            r#"
metadata:
  name: "Offset"
strategy:
  id: offset
  indicators:
    - id: sma
      alias: fast
      params:
        period: 5
  entry:
    logic: AND
    conditions:
      - indicator: fast
        operator: greater_than
        value: 1
        candle_reference: closed_offset
        candle_offset_bars: {n}
"#
        );
        for (input, want) in [(0u64, 1usize), (1, 1), (2, 2)] {
            let strategy = crate::parser::parse_yaml_str(&yaml(input)).unwrap();
            let (entry, _, _) = conditions_from_strategy_staged_with_params(&strategy, &BTreeMap::new()).unwrap();
            assert_eq!(entry.unwrap().exprs[0].candle_offset_bars, want, "candle_offset_bars={input}");
        }
    }

    #[test]
    fn strategy_yaml_resolves_aliases_and_param_overrides() {
        let yaml = r#"
metadata:
  name: "SMA Cross"
strategy:
  id: sma_cross
  params:
    fast_period:
      default: 5
      min: 2
      max: 20
    slow_period:
      default: 20
      min: 10
      max: 60
  indicators:
    - id: sma
      alias: fast
      params:
        period: $fast_period
    - id: sma
      alias: slow
      params:
        period: $slow_period
  entry:
    logic: AND
    conditions:
      - indicator: fast
        operator: cross_above
        compare_to: slow
  exit:
    logic: OR
    conditions:
      - indicator: close
        operator: less_than
        value: 100
"#;
        let strategy = crate::parser::parse_yaml_str(yaml).unwrap();
        let mut overrides = BTreeMap::new();
        overrides.insert("fast_period".to_string(), serde_json::json!(7));
        let (buy_dsl, sell_dsl) = strategy_to_dsl(&strategy, &overrides).unwrap();
        assert_eq!(buy_dsl, "ma(7) crosses_above ma(20)");
        assert_eq!(sell_dsl, "close < 100");
        let (buy, sell) = conditions_from_strategy_with_params(&strategy, &overrides).unwrap();
        assert!(buy.is_some());
        assert!(sell.is_some());
    }

    #[test]
    fn strategy_yaml_resolves_indicator_type_and_period_params() {
        // "사용할 이평선": both the MA *type* (indicator id) and period are
        // user-selectable via `$param`. Default keeps SMA -> ma(); overriding the
        // type param switches to ema() end-to-end, and period overrides still apply.
        let yaml = r#"
metadata:
  name: "MA Type/Period Selectable"
strategy:
  id: ma_type_period_selectable
  params:
    ma_type:
      type: select
      default: sma
      options:
        - { value: sma, label: "SMA" }
        - { value: ema, label: "EMA" }
    fast_period:
      default: 5
    slow_period:
      default: 20
  indicators:
    - id: $ma_type
      alias: fast
      params:
        period: $fast_period
    - id: $ma_type
      alias: slow
      params:
        period: $slow_period
  entry:
    logic: AND
    conditions:
      - indicator: fast
        operator: cross_above
        compare_to: slow
"#;
        let strategy = crate::parser::parse_yaml_str(yaml).unwrap();
        // Default type = sma -> ma(...)
        let (buy_default, _) = strategy_to_dsl(&strategy, &BTreeMap::new()).unwrap();
        assert_eq!(buy_default, "ma(5) crosses_above ma(20)");
        // Override type -> ema and a period; both `id` and `period` resolve.
        let mut overrides = BTreeMap::new();
        overrides.insert("ma_type".to_string(), serde_json::json!("ema"));
        overrides.insert("fast_period".to_string(), serde_json::json!(9));
        let (buy_ema, _) = strategy_to_dsl(&strategy, &overrides).unwrap();
        assert_eq!(buy_ema, "ema(9) crosses_above ema(20)");
    }

    #[test]
    fn strategy_yaml_resolves_params_dot_notation() {
        let yaml = r#"
metadata:
  name: "SMA Cross Dot Params"
strategy:
  id: sma_cross_dot_params
  params:
    fast_period:
      default: 5
    slow_period:
      default: 20
  indicators:
    - id: sma
      alias: fast
      params:
        period: $params.fast_period
    - id: sma
      alias: slow
      params:
        period: $params.slow_period
  entry:
    logic: AND
    conditions:
      - indicator: fast
        operator: cross_above
        compare_to: slow
"#;
        let strategy = crate::parser::parse_yaml_str(yaml).unwrap();
        let (buy_dsl, _) = strategy_to_dsl(&strategy, &BTreeMap::new()).unwrap();
        assert_eq!(buy_dsl, "ma(5) crosses_above ma(20)");
    }

    #[test]
    fn strategy_to_stage_dsl_keeps_intermediate_trading_stage() {
        let yaml = r#"
metadata:
  name: "Stage DSL"
strategy:
  id: stage_dsl
  params:
    rebound_pct:
      default: 2.5
  indicators:
    - id: sma
      alias: fast
      params:
        period: 5
  entry:
    logic: AND
    conditions:
      - indicator: close
        operator: greater_than
        compare_to: fast
  trading:
    logic: OR
    conditions:
      - indicator: close
        operator: less_than
        compare_to: $params.rebound_pct
  exit:
    logic: AND
    conditions:
      - indicator: close
        operator: less_than
        value: 100
"#;
        let strategy = crate::parser::parse_yaml_str(yaml).unwrap();
        let staged = strategy_to_stage_dsl(&strategy, &BTreeMap::new()).unwrap();
        assert_eq!(staged.entry, "close > ma(5)");
        assert_eq!(staged.trading, "close < 2.5");
        assert_eq!(staged.exit, "close < 100");
    }

    #[test]
    fn strategy_runtime_guard_accepts_legacy_trading_stage_when_graph_can_be_synthesized() {
        let yaml = r#"
metadata:
  name: "Trading Stage Guard"
strategy:
  id: trading_stage_guard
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
        operator: less_than
        value: 10
  exit:
    logic: AND
    conditions:
      - indicator: close
        operator: less_than
        value: -1
"#;
        let strategy = crate::parser::parse_yaml_str(yaml).expect("parse trading stage");
        ensure_strategy_runtime_supported(&strategy).expect("runtime guard");
    }

    #[test]
    fn strategy_runtime_guard_accepts_supported_stateful_graph_runtime_nodes() {
        let yaml = r#"
metadata:
  name: "State Loop"
strategy:
  id: state_loop
  category: custom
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
      - id: expr_gate
        kind: condition
        data:
          mode: expression
      - id: write_state
        kind: state
        data:
          variable: highest_since_entry
          state_action: write
  entry:
    logic: AND
    conditions:
      - indicator: close
        operator: greater_than
        value: 0
"#;

        let strategy = crate::parser::parse_yaml_str(yaml).expect("parse state loop");
        ensure_strategy_runtime_supported(&strategy).expect("supported runtime guard");
    }
}
