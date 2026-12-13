//! Execution-only parameter binding. Document round-trips retain the original bindings.
use std::collections::BTreeMap;
use serde_json::Value as Json;
use serde_yaml::Value;
use crate::parser::KisStrategy;

// Numeric consumers in indicator_map; allow_overnight retains its boolean meaning.
const NUMERIC_INDICATOR_PARAMS: &str = "af_max af_start af_step allow_entry_after_hhmm allow_entry_before_hhmm anchor_percent atr_long_period atr_period base_trail_pct baseline_window_bars bear_ceiling breakout_pct bull_floor bull_trail_pct d_period down_period fast fast_period force_exit_at_hhmm group_bars k_period kijun left_bars lookback_bars min_atr_ratio min_score min_volume_ratio multiplier offset_bars opening_bars other_side_percent other_side_ratio overheat_rsi period pivot_span pullback_pct rebound_pct regime_lookback right_bars rsi_period scale senkou_b signal slope_lookback slow slow_period std tenkan threshold_ratio trend_period up_period volume_period width window_bars";

type Result<T> = std::result::Result<T, String>;

fn reference(raw: &str) -> Option<&str> {
    let name = raw.strip_prefix("$params.").or_else(|| raw.strip_prefix('$'))?;
    (!name.is_empty() && name.bytes().enumerate().all(|(i, b)|
        b == b'_' || b.is_ascii_alphabetic() || (i > 0 && b.is_ascii_digit())))
        .then_some(name)
}

/// `strategy.<stage>(.groups[])*.conditions[].<key>` -> `<key>` (any group depth).
fn stage_condition_key(path: &str) -> Option<&str> {
    let mut rest = ["entry", "trading", "exit"]
        .iter()
        .find_map(|stage| path.strip_prefix(&format!("strategy.{stage}")))?;
    while let Some(next) = rest.strip_prefix(".groups[]") {
        rest = next;
    }
    rest.strip_prefix(".conditions[].")
}

fn allowed(path: &str) -> bool {
    path == "strategy.indicators[].id"
        || path.starts_with("strategy.indicators[].params.")
        || path.starts_with("strategy.state.variables[].initial_value")
        || stage_condition_key(path).is_some_and(|key|
            "indicator compare_to compare_low compare_high value series_target series_timeframe candle_reference candle_offset_bars lookback_bars slope_bars temporal.bars".split_whitespace().any(|k| k == key))
        || path.strip_prefix("strategy.graph.nodes[].data.").is_some_and(|key|
            key.starts_with("params.") || "indicator_id params left_value right_value low_value high_value series_target series_timeframe candle_reference candle_offset_bars size_value write_expression lookback_bars slope_bars temporal_bars".split_whitespace().any(|k| k == key))
}

fn finite(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Number(n) => n.as_f64().is_some_and(f64::is_finite),
        Value::Sequence(items) => items.iter().all(finite),
        Value::Mapping(items) => items.values().all(finite),
        _ => true,
    }
}
fn kind(value: &Value) -> &'static str {
    match value {
        Value::Number(_) => "number", Value::Bool(_) => "boolean", Value::String(_) => "string",
        Value::Sequence(_) => "array", Value::Mapping(_) => "object", _ => "null",
    }
}

pub(crate) fn effective_params(doc: &Value, overrides: &BTreeMap<String, Json>) -> Result<BTreeMap<String, Value>> {
    let mut params = BTreeMap::new();
    if let Some(definitions) = doc["strategy"]["params"].as_mapping() {
        for (name, definition) in definitions {
            let name = name.as_str().unwrap_or("");
            let default = definition.get("default").unwrap_or(definition);
            let value = match overrides.get(name) {
                Some(value) => serde_yaml::to_value(value).map_err(|e| e.to_string())?,
                None => default.clone(),
            };
            let declared = definition.get("type").and_then(Value::as_str).unwrap_or("");
            let expected = match declared { "bool" => "boolean", "int" | "float" => "number", "select" | "" => kind(default), other => other };
            if !finite(&value) || kind(&value) != expected || (declared == "int" && value.as_i64().is_none() && value.as_u64().is_none()) {
                return Err(format!("PARAM_TYPE_MISMATCH: strategy.params.{name}: expected {expected}"));
            }
            params.insert(name.to_string(), value);
        }
    }
    // Existing Rust user path accepts extra overrides, but these do not define references.
    Ok(params)
}

fn validate_bound(value: &Value, path: &str) -> Result<()> {
    let key = path.rsplit('.').next().unwrap_or("");
    let indicator_param = path.contains(".params.");
    let numeric = (indicator_param && NUMERIC_INDICATOR_PARAMS.split_whitespace().any(|k| k == key)) || matches!(key, "candle_offset_bars" | "size_value");
    let string = (indicator_param && matches!(key, "direction" | "source" | "anchor_side" | "other_side_mode")) || matches!(key, "id" | "indicator_id" | "indicator" | "series_target" | "series_timeframe" | "candle_reference");
    let rhs = matches!(key, "value" | "compare_to" | "compare_low" | "compare_high" | "left_value" | "right_value" | "low_value" | "high_value");
    // Condition extension integers; `bars` is only a reference location under `temporal`.
    let min_bars = match key {
        "lookback_bars" | "slope_bars" if !path.contains(".params.") => Some(2),
        "temporal_bars" => Some(1),
        "bars" if path.contains(".temporal.") => Some(1),
        _ => None,
    };
    if let Some(min) = min_bars {
        let ok = value.as_u64().is_some_and(|n| (min..=crate::parser::normalization::MAX_TEMPORAL_BARS).contains(&n));
        if !ok {
            return Err(format!("PARAM_TYPE_MISMATCH: {path}: expected integer {min}..={}", crate::parser::normalization::MAX_TEMPORAL_BARS));
        }
    }
    if !finite(value) || (numeric && !value.is_number()) || (string && !value.is_string())
        || (rhs && !(value.is_number() || value.is_string()))
        || (rhs && value.as_str().is_some_and(|s| s.parse::<f64>().is_ok())) {
        return Err(format!("PARAM_TYPE_MISMATCH: {path}"));
    }
    if key == "series_timeframe" {
        let s = value.as_str().unwrap_or("");
        let minute = s.strip_suffix('m').is_some_and(|n| !n.is_empty() && !n.starts_with('0') && n.bytes().all(|c| c.is_ascii_digit()));
        if !minute && !matches!(s, "context" | "1d" | "1w" | "1mo" | "1y") {
            return Err(format!("PARAM_TYPE_MISMATCH: {path}: invalid timeframe"));
        }
    }
    if key == "candle_reference" && !matches!(value.as_str(), Some("last_closed" | "closed_offset" | "forming")) {
        return Err(format!("PARAM_TYPE_MISMATCH: {path}: invalid candle reference"));
    }
    if key == "candle_offset_bars" && value.as_u64().is_none() {
        return Err(format!("PARAM_TYPE_MISMATCH: {path}: expected nonnegative integer"));
    }
    Ok(())
}

fn walk(value: &mut Value, schema_path: &str, path: &str, params: Option<&BTreeMap<String, Value>>) -> Result<()> {
    // These fields are display/editor data, never templates. Expressions retain their own language.
    let key = schema_path.rsplit('.').next().unwrap_or("");
    let display = matches!(schema_path,
        "watch_bot.note" | "strategy.indicators[].name" | "strategy.indicators[].note"
        | "strategy.graph.nodes[].title" | "strategy.graph.nodes[].subtitle"
        | "strategy.graph.nodes[].description" | "strategy.graph.nodes[].position");
    if schema_path == "metadata" || schema_path == "ui" || schema_path == "strategy.params"
        || schema_path == "strategy.param_groups" || display
        || schema_path == "strategy.graph.nodes[].data.expression" {
        return Ok(());
    }
    match value {
        Value::String(raw) if raw.contains('$') => {
            if key == "write_expression" && reference(raw).is_none() { return Ok(()); }
            let name = reference(raw).ok_or_else(|| format!("PARAM_REFERENCE_INVALID: {path}"))?;
            if !allowed(schema_path) { return Err(format!("PARAM_REFERENCE_INVALID: {path}")); }
            if let Some(params) = params {
                *value = params.get(name).cloned().ok_or_else(|| format!("PARAM_UNDEFINED: {path}: ${name}"))?;
                validate_bound(value, path)?;
                // Bound IDs use the same canonical aliases as literal parser inputs.
                if matches!(schema_path, "strategy.indicators[].id" | "strategy.graph.nodes[].data.indicator_id") {
                    if let Value::String(id) = value {
                        *id = crate::parser::normalization::indicator_id_normalization(id).to_string();
                    }
                }
                if key == "write_expression" {
                    // The consumer parses an expression; encode a scalar literal, not a new template language.
                    if !matches!(value, Value::Number(_) | Value::String(_) | Value::Bool(_)) {
                        return Err(format!("PARAM_TYPE_MISMATCH: {path}: expected expression scalar"));
                    }
                    *value = Value::String(serde_json::to_string(value).map_err(|e| e.to_string())?);
                }
            }
        }
        Value::Mapping(map) => for (key, child) in map {
            let key = key.as_str().unwrap_or("");
            let next = if path.is_empty() { key.to_string() } else { format!("{path}.{key}") };
            let schema = if schema_path.is_empty() { key.to_string() } else { format!("{schema_path}.{key}") };
            walk(child, &schema, &next, params)?;
        },
        Value::Sequence(items) => for (i, child) in items.iter_mut().enumerate() {
            walk(child, &format!("{schema_path}[]"), &format!("{path}[{i}]"), params)?;
        },
        _ => (),
    }
    if params.is_some() && allowed(schema_path) && key == "period" {
        validate_bound(value, path)?;
    }
    Ok(())
}

pub(crate) fn validate_reference_locations(doc: &mut Value) -> Result<()> {
    walk(doc, "", "", None)
}

pub(crate) fn resolve(strategy: &KisStrategy, overrides: &BTreeMap<String, Json>) -> Result<(KisStrategy, BTreeMap<String, Json>)> {
    let mut doc = serde_yaml::to_value(strategy).map_err(|e| e.to_string())?;
    let params = effective_params(&doc, overrides)?;
    walk(&mut doc, "", "", Some(&params))?;
    for (i, variable) in doc["strategy"]["state"]["variables"].as_sequence().into_iter().flatten().enumerate() {
        if let (Some(expected), Some(initial)) = (variable["value_type"].as_str(), variable.get("initial_value")) {
            // Legacy builder numeric state starts unset; null is not a typed value.
            if !initial.is_null() && (!finite(initial) || kind(initial) != expected) {
                return Err(format!("PARAM_TYPE_MISMATCH: strategy.state.variables[{i}].initial_value: expected {expected}"));
            }
        }
    }
    let mut effective = overrides.clone();
    for (key, value) in params { effective.insert(key, serde_json::to_value(value).map_err(|e| e.to_string())?); }
    Ok((serde_yaml::from_value(doc).map_err(|e| format!("PARAM_TYPE_MISMATCH: {e}"))?, effective))
}

#[cfg(test)]
#[path = "param_resolution_tests.rs"]
mod tests;
