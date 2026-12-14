//! Document normalization only; parameter resolution and evaluation remain separate.
use serde_yaml::{Mapping, Value};
use std::collections::{HashMap, HashSet};

type Result<T> = std::result::Result<T, String>;

pub(crate) fn indicator_id_normalization(id: &str) -> &str {
    match id {
        "max" | "max." | "highest" => "maximum",
        "min" | "min." | "lowest" => "minimum",
        other => other,
    }
}

fn legacy_normalization(doc: &mut Value) -> Result<()> {
    match doc.get("version").and_then(Value::as_str) {
        None if doc.get("version").is_none() => (),
        Some("1.0" | "1.1" | "1.2") => (),
        _ => {
            return Err(format!(
                "SCHEMA_VERSION_UNSUPPORTED: version={:?}",
                doc.get("version")
            ))
        }
    }
    doc["version"] = Value::String("1.2".into());
    if let Some(params) = doc["strategy"]
        .get_mut("params")
        .and_then(Value::as_mapping_mut)
    {
        for (_, value) in params.iter_mut() {
            if !value.is_mapping() {
                *value = Value::Mapping(Mapping::from_iter([(
                    Value::String("default".into()),
                    value.clone(),
                )]));
            }
        }
    }
    Ok(())
}

fn indicator_output_normalization(value: &mut Value, path: &str) -> Result<()> {
    if let Some(legacy) = value.get("indicator_output").cloned() {
        if let Some(output) = value.get("output") {
            if output != &legacy {
                return Err(format!(
                    "OUTPUT_ALIAS_CONFLICT: {path}: output={output:?}, indicator_output={legacy:?}"
                ));
            }
        }
        value["output"] = legacy;
        value
            .as_mapping_mut()
            .unwrap()
            .remove(Value::String("indicator_output".into()));
    }
    Ok(())
}

fn timeframe_normalization(value: &Value, path: &str) -> Result<()> {
    let raw = value.as_str().unwrap_or("");
    let minute = raw.strip_suffix('m').is_some_and(|n| {
        !n.starts_with('0') && !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())
    });
    let param = raw
        .strip_prefix("$params.")
        .or_else(|| raw.strip_prefix('$'))
        .is_some_and(|s| {
            !s.is_empty()
                && s.bytes().enumerate().all(|(i, b)| {
                    b == b'_' || b.is_ascii_alphabetic() || (i > 0 && b.is_ascii_digit())
                })
        });
    if minute || param || matches!(raw, "context" | "1d" | "1w" | "1mo" | "1y") {
        Ok(())
    } else {
        Err(format!("TIMEFRAME_UNSUPPORTED: {path}={value:?}"))
    }
}

pub(crate) fn operator_normalization(value: &Value, path: &str) -> Result<Value> {
    let raw = value.as_str().unwrap_or("").trim().to_lowercase();
    let operator = match raw.as_str() {
        "greater_than" | ">" | "gt" => "greater_than",
        "less_than" | "<" | "lt" => "less_than",
        "greater_equal" | ">=" | "gte" => "greater_equal",
        "less_equal" | "<=" | "lte" => "less_equal",
        "equal" | "equals" | "==" => "equal",
        "not_equal" | "!=" => "not_equal",
        "cross_above" | "crosses_above" | "crossover" | "indicator_cross_above" => "cross_above",
        "cross_below" | "crosses_below" | "crossunder" | "indicator_cross_below" => "cross_below",
        "breaks" => "breaks",
        "between" => "between",
        "rising" => "rising",
        "falling" => "falling",
        _ => return Err(format!("OPERATOR_UNSUPPORTED: {path}={value:?}")),
    };
    Ok(Value::String(operator.into()))
}

fn boolean_fields(value: &Value, keys: &str, path: &str) -> Result<()> {
    for key in keys.split_whitespace() {
        if let Some(field) = value.get(key) {
            if !field.is_bool() {
                return Err(format!(
                    "EXECUTION_TYPE_MISMATCH: {path}.{key}: expected boolean"
                ));
            }
        }
    }
    Ok(())
}

fn known_keys(value: &Value, keys: &str, path: &str) -> Result<()> {
    if let Some(map) = value.as_mapping() {
        for key in map.keys() {
            let key = key.as_str().unwrap_or("<non-string>");
            if !keys.split_whitespace().any(|known| known == key) {
                return Err(format!("UNKNOWN_EXECUTION_KEY: {path}.{key}"));
            }
        }
    }
    Ok(())
}

// legacy 캔들 장식 key 제거: only condition data, before kind-key validation.
pub(crate) const LEGACY_CANDLESTICK_DECORATION_KEYS: [&str; 3] =
    ["is_candlestick", "candlestick_alias", "candlestick_signal"];

// Same table as schema node_data.x-kind-keys; verified by contract test.
// legacy_builder_decoration_normalization: only historical generator keys.
// *_indicator_output was never read by the old graph runtime; renaming it
// to *_output would introduce a new execution override.
pub(crate) fn legacy_builder_decoration_keys(kind: &str) -> &'static str {
    match kind {
        "trigger" => "strategy",
        "indicator" => "display_name",
        "condition" => "stage left_indicator_output right_indicator_output",
        "state" => "scope",
        "action" => "stage",
        "risk" => "stop_loss take_profit trailing_stop time_stop entry_window adaptive_exit regime_guard",
        _ => "",
    }
}

pub(crate) fn node_data_keys(kind: &str, path: &str) -> Result<&'static str> {
    match kind {
        "trigger" => Ok("mode trigger open close"),
        "indicator" => Ok("mode alias indicator_id params output benchmark_target series_target series_timeframe candle_reference candle_offset_bars param_group"),
        "condition" => Ok("mode expression operator compare_scalar compare_operation logic condition_count series_target series_timeframe candle_reference candle_offset_bars left_type left_value left_price_field left_indicator_alias left_output left_fundamental_field left_session_field left_event_field left_series_target left_series_timeframe right_type right_value right_price_field right_indicator_alias right_output right_fundamental_field right_session_field right_event_field right_series_target right_series_timeframe left_calendar_field right_calendar_field low_type low_value low_price_field low_indicator_alias low_output low_fundamental_field low_session_field low_event_field low_series_target low_series_timeframe low_calendar_field high_type high_value high_price_field high_indicator_alias high_output high_fundamental_field high_session_field high_event_field high_series_target high_series_timeframe high_calendar_field negate temporal_kind temporal_bars lookback_bars slope_bars"),
        "state" => Ok("state_action variable write_expression write_mode state"),
        "action" => Ok("mode action size_mode size_value sizing_basis sizing_value"),
        "risk" => Ok("rule anchor max_bars after before"),
        "flow" => Ok("flow position_states position_state bars"),
        _ => Err(format!("UNKNOWN_EXECUTION_KEY: {path}.kind={kind}")),
    }
}

/// Stage group depth: the stage group itself is depth 1, `groups[]` children add one.
pub(crate) const MAX_CONDITION_GROUP_DEPTH: usize = 4;
pub(crate) const MAX_TEMPORAL_BARS: u64 = 2000;

fn normalize_stage_group(
    group: &mut Value,
    stage: &str,
    path: &str,
    depth: usize,
    aliases: &HashSet<String>,
    refs: &HashMap<String, Vec<String>>,
) -> Result<()> {
    if depth > MAX_CONDITION_GROUP_DEPTH {
        return Err(format!("CONDITION_GROUP_DEPTH_EXCEEDED: {path}"));
    }
    if !group.is_mapping() {
        return Err(format!("EXECUTION_TYPE_MISMATCH: {path}: expected mapping"));
    }
    known_keys(group, "logic conditions negate groups", path)?;
    boolean_fields(group, "negate", path)?;
    if group.get("logic").is_none() {
        let default = if stage == "exit" { "OR" } else { "AND" };
        group["logic"] = Value::String(default.into());
    }
    if let Some(conditions) = group["conditions"].as_sequence_mut() {
        for (i, condition) in conditions.iter_mut().enumerate() {
            normalize_stage_condition(condition, &format!("{path}.conditions[{i}]"), aliases, refs)?;
        }
    }
    if let Some(children) = group.get_mut("groups").and_then(Value::as_sequence_mut) {
        for (i, child) in children.iter_mut().enumerate() {
            normalize_stage_group(child, stage, &format!("{path}.groups[{i}]"), depth + 1, aliases, refs)?;
        }
    }
    Ok(())
}

fn normalize_stage_condition(
    condition: &mut Value,
    path: &str,
    aliases: &HashSet<String>,
    refs: &HashMap<String, Vec<String>>,
) -> Result<()> {
    indicator_output_normalization(condition, path)?;
    known_keys(condition, CONDITION_KEYS, path)?;
    validate_condition_fields(condition, path)?;
    if let Some(value) = condition.get("operator") {
        condition["operator"] = operator_normalization(value, &format!("{path}.operator"))?;
    }
    if let Some(value) = condition.get("series_timeframe") {
        timeframe_normalization(value, &format!("{path}.series_timeframe"))?;
    }
    for key in ["indicator", "compare_to", "compare_low", "compare_high", "candlestick"] {
        if let Some(reference) = condition[key].as_str() {
            if !aliases.contains(reference) {
                if let Some(targets) = refs.get(reference) {
                    if targets.len() != 1 {
                        return Err(format!("REFERENCE_AMBIGUOUS: {path}.{key}={reference}"));
                    }
                    condition[key] = Value::String(targets[0].clone());
                }
            }
        }
    }
    Ok(())
}

const CONDITION_KEYS: &str = "indicator operator compare_to value compare_low compare_high output compare_output compare_low_output compare_high_output compare_scalar compare_operation candlestick signal series_target series_timeframe candle_reference candle_offset_bars action sizing_basis sizing_value negate temporal lookback_bars slope_bars";

fn param_reference_text(value: &Value) -> bool {
    value.as_str().is_some_and(|raw| {
        raw.strip_prefix("$params.")
            .or_else(|| raw.strip_prefix('$'))
            .is_some_and(|name| {
                !name.is_empty()
                    && name
                        .bytes()
                        .enumerate()
                        .all(|(i, b)| b == b'_' || b.is_ascii_alphabetic() || (i > 0 && b.is_ascii_digit()))
            })
    })
}

/// Integer in `min..=MAX_TEMPORAL_BARS`, or a `$param` reference awaiting binding.
pub(crate) fn bars_in_range(value: &Value, min: u64) -> bool {
    param_reference_text(value)
        || value.as_u64().is_some_and(|n| (min..=MAX_TEMPORAL_BARS).contains(&n))
}

/// Condition-level extension rules shared by document normalization and the typed
/// strategy path (`strategy::validate_condition`). Fail-closed; one place only.
pub(crate) fn validate_condition_fields(condition: &Value, path: &str) -> Result<()> {
    let has = |key: &str| condition.get(key).is_some_and(|v| !v.is_null());
    if let Some(negate) = condition.get("negate") {
        if !negate.is_bool() {
            return Err(format!("EXECUTION_TYPE_MISMATCH: {path}.negate: expected boolean"));
        }
    }
    let candlestick = has("candlestick");
    let operator = condition
        .get("operator")
        .and_then(|raw| operator_normalization(raw, path).ok())
        .and_then(|v| v.as_str().map(str::to_string));
    let operator = operator.as_deref().unwrap_or("");
    let bounds_present = has("compare_low") || has("compare_high") || has("compare_low_output") || has("compare_high_output");
    if candlestick {
        if bounds_present {
            return Err(format!("BETWEEN_BOUNDS_UNEXPECTED: {path}"));
        }
        if has("lookback_bars") {
            return Err(format!("TREND_LOOKBACK_UNEXPECTED: {path}"));
        }
        if has("slope_bars") {
            return Err(format!("SLOPE_BARS_INVALID: {path}"));
        }
    } else {
        match operator {
            "between" => {
                if !has("compare_low") || !has("compare_high") {
                    return Err(format!("BETWEEN_BOUNDS_MISSING: {path}"));
                }
                if has("compare_to") || has("value") {
                    return Err(format!("RHS_AMBIGUOUS: {path}"));
                }
                if has("compare_scalar") || has("compare_operation") {
                    return Err(format!("BETWEEN_SCALAR_UNSUPPORTED: {path}"));
                }
                if has("lookback_bars") {
                    return Err(format!("TREND_LOOKBACK_UNEXPECTED: {path}"));
                }
                if let (Some(low), Some(high)) = (
                    condition["compare_low"].as_f64().filter(|n| n.is_finite()),
                    condition["compare_high"].as_f64().filter(|n| n.is_finite()),
                ) {
                    if low > high {
                        return Err(format!("BETWEEN_BOUNDS_INVALID: {path}"));
                    }
                }
            }
            "rising" | "falling" => {
                if !condition.get("lookback_bars").is_some_and(|v| bars_in_range(v, 2)) {
                    return Err(format!("TREND_LOOKBACK_INVALID: {path}"));
                }
                if ["compare_to", "value", "compare_scalar", "compare_operation"]
                    .iter()
                    .any(|key| has(key))
                    || bounds_present
                {
                    return Err(format!("RHS_UNEXPECTED: {path}"));
                }
            }
            _ => {
                match (condition.get("compare_to"), condition.get("value")) {
                    (Some(_), Some(_)) => return Err(format!("RHS_AMBIGUOUS: {path}")),
                    (None, None) => return Err(format!("RHS_MISSING: {path}")),
                    _ => {}
                }
                validate_scalar(
                    condition.get("compare_scalar").and_then(Value::as_f64),
                    condition.get("compare_operation").and_then(Value::as_str),
                    path,
                )?;
                if bounds_present {
                    return Err(format!("BETWEEN_BOUNDS_UNEXPECTED: {path}"));
                }
                if has("lookback_bars") {
                    return Err(format!("TREND_LOOKBACK_UNEXPECTED: {path}"));
                }
            }
        }
    }
    if let Some(slope) = condition.get("slope_bars").filter(|v| !v.is_null()) {
        if !bars_in_range(slope, 2) {
            return Err(format!("SLOPE_BARS_INVALID: {path}"));
        }
    }
    if let Some(temporal) = condition.get("temporal").filter(|v| !v.is_null()) {
        let kind_ok = matches!(temporal.get("kind").and_then(Value::as_str), Some("within_bars" | "consecutive_bars"));
        let keys_ok = temporal.as_mapping().is_some_and(|map| {
            map.keys().all(|key| matches!(key.as_str(), Some("kind" | "bars")))
        });
        if !kind_ok || !keys_ok || !temporal.get("bars").is_some_and(|v| bars_in_range(v, 1)) {
            return Err(format!("TEMPORAL_INVALID: {path}"));
        }
    }
    Ok(())
}

/// Graph condition nodes carry the same extension fields flattened (`temporal_kind`,
/// `temporal_bars`, `low_*`, `high_*`). Reject the combinations that would otherwise
/// evaluate to a silent constant false.
fn validate_graph_condition_data(data: &Value, path: &str) -> Result<()> {
    let has = |key: &str| data.get(key).is_some_and(|v| !v.is_null());
    if let Some(negate) = data.get("negate") {
        if !negate.is_bool() {
            return Err(format!("EXECUTION_TYPE_MISMATCH: {path}.negate: expected boolean"));
        }
    }
    match data.get("operator").and_then(Value::as_str) {
        Some("between") if !(has("low_type") && has("high_type")) => {
            return Err(format!("BETWEEN_BOUNDS_MISSING: {path}"));
        }
        Some("rising" | "falling") if !data.get("lookback_bars").is_some_and(|v| bars_in_range(v, 2)) => {
            return Err(format!("TREND_LOOKBACK_INVALID: {path}"));
        }
        _ => {}
    }
    if has("lookback_bars") && !matches!(data.get("operator").and_then(Value::as_str), Some("rising" | "falling")) {
        return Err(format!("TREND_LOOKBACK_UNEXPECTED: {path}"));
    }
    if let Some(slope) = data.get("slope_bars").filter(|v| !v.is_null()) {
        if !bars_in_range(slope, 2) {
            return Err(format!("SLOPE_BARS_INVALID: {path}"));
        }
    }
    if has("temporal_kind") != has("temporal_bars")
        || (has("temporal_kind")
            && (!matches!(data["temporal_kind"].as_str(), Some("within_bars" | "consecutive_bars"))
                || !bars_in_range(&data["temporal_bars"], 1)))
    {
        return Err(format!("TEMPORAL_INVALID: {path}"));
    }
    Ok(())
}

fn default_normalization(doc: &mut Value) {
    if let Some(metadata) = doc["metadata"].as_mapping_mut() {
        for (key, value) in [
            ("description", Value::String(String::new())),
            ("author", Value::String("user".into())),
            ("tags", Value::Sequence(vec![])),
        ] {
            metadata.entry(Value::String(key.into())).or_insert(value);
        }
    }
    if let Some(strategy) = doc["strategy"].as_mapping_mut() {
        for (key, value) in [
            ("category", Value::String("custom".into())),
            ("params", Value::Mapping(Mapping::new())),
            ("indicators", Value::Sequence(vec![])),
            ("candlesticks", Value::Sequence(vec![])),
        ] {
            strategy.entry(Value::String(key.into())).or_insert(value);
        }
    }
}

pub(super) fn normalize_document(doc: &mut Value) -> Result<()> {
    normalize_document_impl(doc, false)
}
pub(crate) fn normalize_document_strict(doc: &mut Value) -> Result<()> {
    normalize_document_impl(doc, true)
}
fn normalize_document_impl(doc: &mut Value, strict: bool) -> Result<()> {
    legacy_normalization(doc)?;
    legacy_risk_key_rejection(doc)?;
    crate::param_resolution::validate_reference_locations(doc)?;
    default_normalization(doc);
    known_keys(
        doc,
        "version metadata strategy risk watch_bot ui",
        "document",
    )?;
    let strategy = &mut doc["strategy"];
    known_keys(strategy, "id category version builder_mode position_sizing order param_groups params state graph indicators candlesticks entry trading exit", "strategy")?;
    known_keys(
        &strategy["position_sizing"],
        "basis value fixed_cash atr_period atr_multiplier",
        "strategy.position_sizing",
    )?;
    normalize_strategy_order(strategy)?;
    if let Some(params) = strategy["params"].as_mapping() {
        for (name, def) in params {
            let path = format!("strategy.params.{}", name.as_str().unwrap_or("?"));
            known_keys(
                def,
                "default type options min max step title label description runtime_input group",
                &path,
            )?;
            boolean_fields(def, "runtime_input", &path)?;
            if let Some(options) = def["options"].as_sequence() {
                for (i, option) in options.iter().enumerate() {
                    known_keys(option, "value label", &format!("{path}.options[{i}]"))?;
                }
            }
        }
    }
    let mut counts = HashMap::<String, usize>::new();
    let mut refs = HashMap::<String, Vec<String>>::new();
    let mut aliases = HashSet::new();
    for collection in ["indicators", "candlesticks"] {
        if let Some(items) = strategy
            .get_mut(collection)
            .and_then(Value::as_sequence_mut)
        {
            for (i, item) in items.iter_mut().enumerate() {
                known_keys(
                    item,
                    if collection == "indicators" {
                        "id alias name note params output benchmark_target"
                    } else {
                        "id alias"
                    },
                    &format!("strategy.{collection}[{i}]"),
                )?;
                if collection == "indicators" && item.get("output").is_none() {
                    item["output"] = Value::String("value".into());
                }
                let original = item["id"].as_str().unwrap_or("").to_string();
                let id = indicator_id_normalization(&original).to_string();
                item["id"] = Value::String(id.clone());
                let count = counts.entry(id.clone()).or_default();
                *count += 1;
                if item["alias"].as_str().is_none_or(str::is_empty) {
                    item["alias"] = Value::String(format!("{id}_{count}"));
                }
                let alias = item["alias"].as_str().unwrap_or("").to_string();
                if !aliases.insert(alias.clone()) {
                    return Err(format!(
                        "REFERENCE_AMBIGUOUS: strategy.{collection}[{i}].alias={alias}"
                    ));
                }
                for reference in HashSet::from([original, id]) {
                    refs.entry(reference).or_default().push(alias.clone());
                }
            }
        }
    }
    for stage in ["entry", "trading", "exit"] {
        if strategy.get(stage).is_none() {
            continue;
        }
        let group = &mut strategy[stage];
        normalize_stage_group(group, stage, &format!("strategy.{stage}"), 1, &aliases, &refs)?;
    }
    known_keys(&strategy["state"], "scope variables", "strategy.state")?;
    if let Some(items) = strategy["state"]["variables"].as_sequence() {
        for (i, item) in items.iter().enumerate() {
            known_keys(
                item,
                "id name value_type initial_value scope",
                &format!("strategy.state.variables[{i}]"),
            )?;
        }
    }
    if let Some(graph) = strategy.get_mut("graph") {
        known_keys(
            graph,
            "entry_trigger entrypoints nodes edges",
            "strategy.graph",
        )?;
        for (collection, keys) in [
            ("entrypoints", "id trigger"),
            ("edges", "id source target label branch"),
        ] {
            if let Some(items) = graph[collection].as_sequence() {
                for (i, item) in items.iter().enumerate() {
                    known_keys(item, keys, &format!("strategy.graph.{collection}[{i}]"))?;
                }
            }
        }
        if let Some(nodes) = graph.get_mut("nodes").and_then(Value::as_sequence_mut) {
            for (i, node) in nodes.iter_mut().enumerate() {
                let path = format!("strategy.graph.nodes[{i}]");
                known_keys(
                    node,
                    "id kind title subtitle description position data",
                    &path,
                )?;
                known_keys(&node["position"], "x y", &format!("{path}.position"))?;
                let kind = node["kind"].as_str().unwrap_or("").to_string();
                let keys = node_data_keys(&kind, &path)?;
                let Some(data) = node.get_mut("data") else {
                    continue;
                };
                if kind == "condition" {
                    if let Some(map) = data.as_mapping_mut() {
                        for key in LEGACY_CANDLESTICK_DECORATION_KEYS {
                            map.remove(Value::String(key.into()));
                        }
                    }
                }
                if let Some(map) = data.as_mapping_mut() {
                    for key in legacy_builder_decoration_keys(&kind).split_whitespace() {
                        map.remove(Value::String(key.into()));
                    }
                }
                known_keys(data, keys, &format!("{path}.data"))?;
                if let Some(value) = data.get("operator") {
                    data["operator"] =
                        operator_normalization(value, &format!("{path}.data.operator"))?;
                }
                if kind == "condition" {
                    validate_graph_condition_data(data, &format!("{path}.data"))?;
                }
                for key in [
                    "series_timeframe",
                    "left_series_timeframe",
                    "right_series_timeframe",
                    "low_series_timeframe",
                    "high_series_timeframe",
                ] {
                    if let Some(value) = data.get(key) {
                        timeframe_normalization(value, &format!("{path}.data.{key}"))?;
                    }
                }
            }
        }
    }
    let risk = &doc["risk"];
    known_keys(risk, "stop_loss take_profit trailing_stop break_even max_position_size time_stop entry_window profit_protect regime_guard max_daily_buys_per_symbol reentry_cooldown max_scale_in_count max_open_positions daily_loss_limit_pct max_drawdown_limit_pct min_cash_reserve_pct volatility_target", "risk")?;
    known_keys(&risk["volatility_target"], "enabled target_annual_pct lookback_bars max_scale", "risk.volatility_target")?;
    for (name, keys) in [
        ("stop_loss", "enabled percent basis atr_period atr_multiplier"),
        ("take_profit", "enabled percent basis atr_period atr_multiplier r_multiple"),
        ("trailing_stop", "enabled percent basis bull_percent activation_profit_pct atr_period atr_multiplier"),
        ("break_even", "enabled percent basis"),
        ("time_stop", "enabled force_exit_at_hhmm max_bars max_days"),
        ("reentry_cooldown", "enabled bars after"),
        (
            "entry_window",
            "enabled allow_entry_after_hhmm allow_entry_before_hhmm allow_overnight",
        ),
        (
            "profit_protect",
            "enabled activation_profit_pct protect_profit_pct",
        ),
        (
            "regime_guard",
            "enabled bull_floor regime_lookback rsi_period trend_period bull_sell_fraction",
        ),
    ] {
        // S0-F3 3 (SPL-S7b): a present risk block must be a mapping.
        if !risk[name].is_null() && !risk[name].is_mapping() {
            return Err(format!("EXECUTION_TYPE_MISMATCH: risk.{name}: expected mapping"));
        }
        known_keys(&risk[name], keys, &format!("risk.{name}"))?;
        boolean_fields(
            &risk[name],
            "enabled allow_overnight inhibit_exit_when_bull",
            &format!("risk.{name}"),
        )?;
    }
    let watch = &doc["watch_bot"];
    known_keys(
        watch,
        "signal_timeframe note time_window execution_costs",
        "watch_bot",
    )?;
    known_keys(
        &watch["time_window"],
        "allow_entry_after_hhmm allow_entry_before_hhmm force_exit_at_hhmm allow_overnight",
        "watch_bot.time_window",
    )?;
    known_keys(
        &watch["execution_costs"],
        "commission_rate_pct tax_rate_pct slippage_rate_pct",
        "watch_bot.execution_costs",
    )?;
    boolean_fields(
        &watch["time_window"],
        "allow_overnight",
        "watch_bot.time_window",
    )?;
    if let Some(value) = watch.get("signal_timeframe") {
        timeframe_normalization(value, "watch_bot.signal_timeframe")?;
    }
    if strict { crate::strategy_check::validate_schema(doc, true)?; }
    // S0-F3 4.0 (SPL-S7b): existing number fields, before the 1.2 fields.
    for (block, field, max) in [
        ("stop_loss", "percent", f64::INFINITY),
        ("take_profit", "percent", f64::INFINITY),
        ("trailing_stop", "percent", f64::INFINITY),
        ("break_even", "percent", f64::INFINITY),
        ("", "max_position_size", 1.0),
    ] {
        let object = if block.is_empty() { &doc["risk"] } else { &doc["risk"][block] };
        if let Some(value) = object.get(field).filter(|v| !v.is_null()) {
            if value.as_f64().is_none_or(|n| !n.is_finite() || n < 0.0 || n > max) {
                let path = if block.is_empty() { field.to_string() } else { format!("{block}.{field}") };
                return Err(format!("RISK_FIELD_INVALID: risk.{path}"));
            }
        }
    }
    validate_spl_fields(doc)?;
    validate_sizing_and_risk_blocks(doc)?;
    Ok(())
}

/// `contracts/strategy/defaults.json` 의 별칭 표(WTS·BT 공유 정본). 운영 이미지는 저장소
/// 루트 계약 폴더를 빌드 문맥에 담지 않아 상수로 두고, 계약 시험이 파일과 일치를 강제한다.
pub(crate) const STOP_LOSS_BASIS_DEFAULT: &str = "entry_pct";
pub(crate) const STOP_LOSS_BASIS_ALIASES: &[(&str, &str)] = &[
    ("entry_pct", "entry_pct"),
    ("equity_pct", "equity_pct"),
    ("capital_pct", "equity_pct"),
    ("account_pct", "equity_pct"),
];
pub(crate) const POSITION_SIZING_ALIASES: &[(&str, &str)] = &[
    ("equity_pct", "equity_pct"),
    ("capital_pct", "equity_pct"),
    ("cash_pct", "cash_pct"),
    ("available_cash_pct", "cash_pct"),
    ("fixed_cash", "fixed_cash"),
    ("fixed_amount", "fixed_cash"),
    ("fixed_qty", "fixed_qty"),
    ("fixed_quantity", "fixed_qty"),
    ("risk_pct", "risk_pct"),
    ("atr_risk", "atr_risk"),
];

fn canonical_alias(table: &'static [(&str, &str)], raw: &str) -> Option<&'static str> {
    let key = raw.trim().to_ascii_lowercase();
    table.iter().find(|(alias, _)| *alias == key).map(|(_, canonical)| *canonical)
}
pub(crate) fn canonical_sizing_basis(raw: &str) -> Option<&'static str> {
    canonical_alias(POSITION_SIZING_ALIASES, raw)
}
pub(crate) fn canonical_stop_loss_basis(raw: &str) -> Option<&'static str> {
    canonical_alias(STOP_LOSS_BASIS_ALIASES, raw)
}

/// O1: `strategy.order` 정규화(대소문자·공백)와 검사. 생략·null 은 기존 market 동작 그대로다.
/// 오류는 `ORDER_FIELD_INVALID: strategy.order.<필드>` 로 필드를 가리킨다(Python·TS 와 같은 규칙).
fn normalize_strategy_order(strategy: &mut Value) -> Result<()> {
    let Some(order) = strategy.get_mut("order") else { return Ok(()) };
    if order.is_null() { return Ok(()); }
    let invalid = |field: &str| format!("ORDER_FIELD_INVALID: strategy.order.{field}");
    let Some(map) = order.as_mapping_mut() else {
        return Err("EXECUTION_TYPE_MISMATCH: strategy.order: expected mapping".into());
    };
    known_keys_map(map, "type offset_pct offset_ticks time_in_force", "strategy.order")?;
    for (key, upper) in [("type", false), ("time_in_force", true)] {
        let Some(slot) = map.get_mut(key) else { continue };
        let Some(text) = slot.as_str() else { return Err(invalid(key)) };
        let text = text.trim();
        *slot = Value::String(if upper { text.to_ascii_uppercase() } else { text.to_ascii_lowercase() });
    }
    let kind = map.get("type").and_then(Value::as_str).unwrap_or("market").to_owned();
    if !matches!(kind.as_str(), "market" | "limit" | "stop") { return Err(invalid("type")); }
    if let Some(tif) = map.get("time_in_force") {
        if !matches!(tif.as_str(), Some("BAR" | "DAY")) { return Err(invalid("time_in_force")); }
    }
    // 계약: 2 와 2.0 모두 정수(Python·TS 와 같다). 정수값 실수는 정수로 바꿔 둔다.
    if let Some(slot) = map.get_mut("offset_ticks") {
        if let Some(n) = slot.as_f64().filter(|n| n.is_finite() && n.fract() == 0.0 && n.abs() <= 500.0) {
            *slot = Value::Number((n as i64).into());
        }
    }
    let pct = map.get("offset_pct");
    let ticks = map.get("offset_ticks");
    if let Some(v) = pct {
        if v.as_f64().is_none_or(|n| !n.is_finite() || !(-20.0..=20.0).contains(&n)) { return Err(invalid("offset_pct")); }
    }
    if let Some(v) = ticks {
        if v.as_i64().is_none_or(|n| !(-500..=500).contains(&n)) { return Err(invalid("offset_ticks")); }
    }
    if kind == "market" {
        for key in ["offset_pct", "offset_ticks", "time_in_force"] {
            if map.contains_key(key) { return Err(invalid(key)); }
        }
        return Ok(());
    }
    if pct.is_some() && ticks.is_some() { return Err(invalid("offset_ticks")); }
    if kind == "stop" {
        let zero = pct.and_then(Value::as_f64) == Some(0.0) || ticks.and_then(Value::as_i64) == Some(0);
        if (pct.is_none() && ticks.is_none()) || zero {
            return Err(invalid(if ticks.is_some() { "offset_ticks" } else { "offset_pct" }));
        }
    }
    Ok(())
}

fn known_keys_map(map: &serde_yaml::Mapping, keys: &str, path: &str) -> Result<()> {
    for key in map.keys() {
        let key = key.as_str().unwrap_or("<non-string>");
        if !keys.split_whitespace().any(|known| known == key) {
            return Err(format!("UNKNOWN_EXECUTION_KEY: {path}.{key}"));
        }
    }
    Ok(())
}

fn positive_finite(value: &Value) -> bool {
    value.as_f64().is_some_and(|n| n.is_finite() && n > 0.0)
}

/// #130: `strategy.position_sizing`·`risk.*` 블록의 누락·오타를 조용한 기본값 대신 거절한다.
/// 기존 검사(F18 순서)가 모두 끝난 뒤에만 돈다.
fn validate_sizing_and_risk_blocks(doc: &Value) -> Result<()> {
    let sizing = &doc["strategy"]["position_sizing"];
    if !sizing.is_null() {
        if !sizing.is_mapping() {
            return Err("EXECUTION_TYPE_MISMATCH: strategy.position_sizing: expected mapping".into());
        }
        let invalid = |field: &str| format!("POSITION_SIZING_INVALID: strategy.position_sizing.{field}");
        let (cash, basis, value) = (&sizing["fixed_cash"], &sizing["basis"], &sizing["value"]);
        if !cash.is_null() && !positive_finite(cash) {
            return Err(invalid("fixed_cash"));
        }
        if !basis.is_null() && !basis.as_str().is_some_and(|b| canonical_sizing_basis(b).is_some()) {
            return Err(invalid("basis"));
        }
        if !value.is_null() && !positive_finite(value) {
            return Err(invalid("value"));
        }
        // basis 와 value 는 짝이다. fixed_cash 가 있어도 한쪽만 있으면 모순이다.
        if basis.is_null() && (!value.is_null() || cash.is_null()) {
            return Err(invalid("basis"));
        }
        if value.is_null() && !basis.is_null() {
            return Err(invalid("value"));
        }
        // R2: atr_risk 는 value(≤100)·atr_period·atr_multiplier 가 모두 YAML 에 있어야 하고,
        // 그 두 필드는 atr_risk 에서만 허용한다(무음 폴백·혼용 금지). fixed_cash 최우선 계약과 함께 쓸 수 없다.
        let atr_risk = basis.as_str().and_then(canonical_sizing_basis) == Some("atr_risk");
        let (period, multiplier) = (&sizing["atr_period"], &sizing["atr_multiplier"]);
        if atr_risk {
            if !cash.is_null() { return Err(invalid("fixed_cash")); }
            if value.as_f64().is_some_and(|v| v > 100.0) { return Err(invalid("value")); }
            if !period.as_f64().is_some_and(|n| n.is_finite() && n >= 1.0 && n.fract() == 0.0) { return Err(invalid("atr_period")); }
            if !positive_finite(multiplier) { return Err(invalid("atr_multiplier")); }
        } else {
            if !period.is_null() { return Err(invalid("atr_period")); }
            if !multiplier.is_null() { return Err(invalid("atr_multiplier")); }
        }
    }
    let risk = &doc["risk"];
    for block in ["stop_loss", "take_profit", "trailing_stop", "break_even"] {
        let config = &risk[block];
        if config.is_null() {
            continue;
        }
        let invalid = |field: &str| format!("RISK_FIELD_INVALID: risk.{block}.{field}");
        let enabled = match config["enabled"].as_bool() {
            None => return Err(invalid("enabled")),
            Some(enabled) => enabled,
        };
        // S1: atr·r_multiple 은 별칭 표(defaults.json 계약) 밖의 확장 기준이다.
        let basis = &config["basis"];
        let mode = match basis.as_str().map(|b| b.trim().to_ascii_lowercase()).as_deref() {
            Some("atr") if block != "break_even" => "atr",
            Some("r_multiple") if block == "take_profit" => "r_multiple",
            _ => {
                if !basis.is_null() && !basis.as_str().is_some_and(|b| canonical_stop_loss_basis(b).is_some()) {
                    return Err(invalid("basis"));
                }
                "percent"
            }
        };
        if !config["atr_multiplier"].is_null() && !positive_finite(&config["atr_multiplier"]) {
            return Err(invalid("atr_multiplier"));
        }
        if !config["r_multiple"].is_null() && !positive_finite(&config["r_multiple"]) {
            return Err(invalid("r_multiple"));
        }
        if !enabled { continue; }
        match mode {
            "atr" => {
                if config["atr_period"].is_null() { return Err(invalid("atr_period")); }
                if config["atr_multiplier"].is_null() { return Err(invalid("atr_multiplier")); }
            }
            "r_multiple" => {
                if config["r_multiple"].is_null() || risk["stop_loss"]["enabled"].as_bool() != Some(true) {
                    return Err(invalid("r_multiple"));
                }
            }
            _ if config["percent"].is_null() => return Err(invalid("percent")),
            _ => {}
        }
    }
    let cooldown = &risk["reentry_cooldown"];
    if !cooldown.is_null() {
        if cooldown["enabled"].as_bool() == Some(true) && cooldown["bars"].is_null() {
            return Err("RISK_FIELD_INVALID: risk.reentry_cooldown.bars".into());
        }
        if !cooldown["after"].is_null() && !matches!(cooldown["after"].as_str(), Some("any_exit" | "loss_exit")) {
            return Err("RISK_FIELD_INVALID: risk.reentry_cooldown.after".into());
        }
    }
    // R2: 포트폴리오 위험 한도(실행은 R3/R5a). 존재하면 범위·유한성을 항상 검사한다.
    let bad = |path: &str| format!("RISK_FIELD_INVALID: risk.{path}");
    let finite = |v: &Value| v.as_f64().filter(|n| n.is_finite());
    let max_open = &risk["max_open_positions"];
    if !max_open.is_null() && !finite(max_open).is_some_and(|n| n >= 1.0 && n.fract() == 0.0) {
        return Err(bad("max_open_positions"));
    }
    for field in ["daily_loss_limit_pct", "max_drawdown_limit_pct"] {
        let v = &risk[field];
        if !v.is_null() && !finite(v).is_some_and(|n| n > 0.0 && n <= 100.0) {
            return Err(bad(field));
        }
    }
    let reserve = &risk["min_cash_reserve_pct"];
    if !reserve.is_null() && !finite(reserve).is_some_and(|n| (0.0..100.0).contains(&n)) {
        return Err(bad("min_cash_reserve_pct"));
    }
    let vt = &risk["volatility_target"];
    if !vt.is_null() {
        let enabled = match vt["enabled"].as_bool() {
            Some(enabled) => enabled,
            None => return Err(bad("volatility_target.enabled")),
        };
        let (target, lookback, scale) = (&vt["target_annual_pct"], &vt["lookback_bars"], &vt["max_scale"]);
        if !target.is_null() && !positive_finite(target) { return Err(bad("volatility_target.target_annual_pct")); }
        if !lookback.is_null() && !finite(lookback).is_some_and(|n| n >= 3.0 && n.fract() == 0.0) { return Err(bad("volatility_target.lookback_bars")); }
        if !scale.is_null() && !positive_finite(scale) { return Err(bad("volatility_target.max_scale")); }
        if enabled {
            for (name, v) in [("target_annual_pct", target), ("lookback_bars", lookback), ("max_scale", scale)] {
                if v.is_null() { return Err(bad(&format!("volatility_target.{name}"))); }
            }
        }
    }
    Ok(())
}

/// Four RHS operations only; shared by document, graph, and legacy preparation.
pub(crate) fn validate_scalar(scalar: Option<f64>, operation: Option<&str>, path: &str) -> Result<()> {
    if operation.is_some() && scalar.is_none()
        || operation.is_some_and(|op| !matches!(op, "mul" | "div" | "add" | "sub"))
        || scalar.is_some_and(|s| !s.is_finite())
    {
        return Err(format!("COMPARE_OPERATION_INVALID: {path}"));
    }
    if operation == Some("div") && scalar == Some(0.0) {
        return Err(format!("COMPARE_DIV_ZERO: {path}"));
    }
    Ok(())
}

pub(crate) fn apply_scalar(value: f64, scalar: Option<f64>, operation: Option<&str>) -> f64 {
    let Some(scalar) = scalar else { return value; };
    match operation.unwrap_or("mul") {
        "mul" => value * scalar,
        "div" => value / scalar,
        "add" => value + scalar,
        "sub" => value - scalar,
        _ => unreachable!("scalar operation validated before execution"),
    }
}

// 1.2 legacy rejection precedes every structural/type check, including disabled keys.
fn legacy_risk_key_rejection(doc: &Value) -> Result<()> {
    for (object, key, path) in [
        (&doc["risk"], "adaptive_exit", "risk.adaptive_exit"),
        (&doc["risk"]["regime_guard"], "inhibit_exit_when_bull", "risk.regime_guard.inhibit_exit_when_bull"),
        (&doc["risk"]["regime_guard"], "overheat_rsi", "risk.regime_guard.overheat_rsi"),
    ] {
        if object.get(key).is_some() { return Err(format!("RISK_LEGACY_KEY_REMOVED: {path}")); }
    }
    Ok(())
}

fn validate_spl_fields(doc: &mut Value) -> Result<()> {
    // S0-F3 4.1–4.8: check each field (including its cross constraint)
    // before advancing. Null is absent, and integral floats are integers.
    let risk = &mut doc["risk"];
    for (block, field) in [
        ("trailing_stop", "bull_percent"),
        ("trailing_stop", "activation_profit_pct"),
        ("trailing_stop", "bull_percent_cross"),
        ("profit_protect", "activation_profit_pct"),
        ("profit_protect", "protect_profit_pct"),
        ("regime_guard", "bull_floor"),
        ("regime_guard", "regime_lookback"),
        ("regime_guard", "rsi_period"),
        ("regime_guard", "trend_period"),
        ("regime_guard", "bull_sell_fraction"),
        ("", "max_daily_buys_per_symbol"),
        ("", "max_scale_in_count"),
        ("time_stop", "max_bars"),
        ("time_stop", "max_days"),
        ("reentry_cooldown", "bars"),
        ("stop_loss", "atr_period"),
        ("take_profit", "atr_period"),
        ("trailing_stop", "atr_period"),
    ] {
        if field == "bull_percent_cross" {
            if !risk["trailing_stop"]["bull_percent"].is_null()
                && risk["regime_guard"]["enabled"].as_bool() != Some(true)
            {
                return Err("RISK_FIELD_INVALID: risk.trailing_stop.bull_percent".into());
            }
            continue;
        }
        let object = if block.is_empty() { &*risk } else { &risk[block] };
        let value = object.get(field).filter(|v| !v.is_null());
        let required = object["enabled"].as_bool() == Some(true)
            && (block == "profit_protect"
                || (block == "regime_guard" && field != "bull_sell_fraction"));
        if value.is_none() && !required { continue; }
        let integer = matches!(field, "regime_lookback" | "rsi_period" | "trend_period" | "max_daily_buys_per_symbol" | "max_scale_in_count" | "max_bars" | "max_days" | "bars" | "atr_period");
        let number = value.and_then(Value::as_f64);
        let valid = number.is_some_and(|n| n.is_finite() && if integer {
            n >= 1.0 && n.fract() == 0.0
        } else { match field {
            "bull_floor" => (0.0..=100.0).contains(&n),
            "bull_sell_fraction" => n > 0.0 && n <= 1.0,
            "activation_profit_pct" if block == "profit_protect" => n > 0.0,
            "protect_profit_pct" => n >= 0.0 && risk["profit_protect"]["activation_profit_pct"].as_f64().is_none_or(|a| n < a),
            _ => n >= 0.0,
        }});
        if !valid {
            let path = if block.is_empty() { format!("risk.{field}") } else { format!("risk.{block}.{field}") };
            return Err(format!("RISK_FIELD_INVALID: {path}"));
        }
        if integer && value.and_then(Value::as_u64).is_none() {
            let n = number.expect("validated number");
            // Preserve typed AST bounds; never saturate an out-of-range float.
            if n >= u64::MAX as f64 {
                return Err(format!("RISK_FIELD_INVALID: risk.{}{field}", if block.is_empty() { String::new() } else { format!("{block}.") }));
            }
            let object = if block.is_empty() { &mut *risk } else { &mut risk[block] };
            object[field] = Value::from(n as u64);
        }
    }
    let state = &doc["strategy"]["state"];
    validate_scope(state, "strategy.state")?;
    if let Some(vars) = state["variables"].as_sequence() {
        for (i, var) in vars.iter().enumerate() { validate_scope(var, &format!("strategy.state.variables[{i}]"))?; }
    }
    if let Some(nodes) = doc["strategy"]["graph"]["nodes"].as_sequence() {
        for (i, node) in nodes.iter().enumerate() {
            if node["kind"].as_str() == Some("state") && node["data"].get("write_mode").is_some_and(|m| !matches!(m.as_str(), Some("overwrite" | "stamp_once"))) {
                return Err(format!("STATE_SEMANTICS_UNRESOLVED: strategy.graph.nodes[{i}].data.write_mode"));
            }
        }
    }
    Ok(())
}
fn validate_scope(value: &Value, path: &str) -> Result<()> {
    if value.get("scope").is_some_and(|s| s.as_str() != Some("per_symbol")) {
        return Err(format!("STATE_SEMANTICS_UNRESOLVED: {path}.scope"));
    }
    Ok(())
}
