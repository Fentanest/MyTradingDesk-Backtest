//! Historical-only admission rules. The WTS live evaluator does not use these.
use crate::graph_runtime::model::RuntimeGraphPlan;
use serde_json::Value;
use std::collections::BTreeMap;

fn value_reason(value: &Value, path: &str) -> Option<String> {
    match value {
        Value::Object(map) => {
            for (key, value) in map {
                if let Some(text) = value.as_str() {
                    let operand = matches!(key.as_str(), "type" | "left_type" | "right_type");
                    let source = matches!(key.as_str(), "indicator" | "compare_to");
                    let expression = matches!(key.as_str(), "expression" | "write_expression");
                    let code = if key == "candle_reference" && text == "forming" {
                        Some("HISTORICAL_FORMING_UNSUPPORTED")
                    } else if (operand && text == "fundamental")
                        || (source && text.starts_with("fund."))
                        || (expression
                            && crate::graph_runtime::expression::references_namespace(
                                text, "fund.",
                            ))
                    {
                        // Caller-supplied source/timestamps are not authenticated PIT evidence.
                        Some("HISTORICAL_FUNDAMENTAL_PIT_UNAVAILABLE")
                    } else if (operand && text == "event")
                        || (source && text.starts_with("event."))
                        || (matches!(key.as_str(), "trigger" | "entry_trigger")
                            && matches!(text, "quote_tick" | "order_fill" | "position_closed"))
                        || (expression
                            && crate::graph_runtime::expression::references_namespace(
                                text, "event.",
                            ))
                    {
                        Some("HISTORICAL_EVENT_UNSUPPORTED")
                    } else {
                        None
                    };
                    if let Some(code) = code {
                        return Some(format!("{code}: {path}.{key}"));
                    }
                }
                if let Some(reason) = value_reason(value, &format!("{path}.{key}")) {
                    return Some(reason);
                }
            }
        }
        Value::Array(items) => {
            for (index, item) in items.iter().enumerate() {
                if let Some(reason) = value_reason(item, &format!("{path}[{index}]")) {
                    return Some(reason);
                }
            }
        }
        _ => {}
    }
    None
}

pub(crate) fn validate_document(
    doc: &crate::parser::KisStrategy,
    overrides: &BTreeMap<String, Value>,
) -> Result<(), String> {
    let (resolved, _) = crate::param_resolution::resolve(doc, overrides)?;
    // WTS stores one map per stock. It has no strategy-wide state store or
    // scope reset policy. Do not invent one in historical replay.
    if let Some(state) = &resolved.strategy.state {
        if state.scope.as_deref().is_some_and(|scope| scope != "per_symbol") {
            return Err("STATE_SEMANTICS_UNRESOLVED: strategy.state.scope: WTS only stores per-symbol state".into());
        }
        let mut names = std::collections::HashSet::new();
        for (i, variable) in state.variables.iter().enumerate() {
            let path = format!("strategy.state.variables[{i}]");
            if variable.scope.as_deref().is_some_and(|scope| scope != "per_symbol") {
                return Err(format!("STATE_SEMANTICS_UNRESOLVED: {path}.scope: no WTS shared-state policy"));
            }
            if variable.name.trim().is_empty() || !names.insert(&variable.name) {
                return Err(format!("STATE_SEMANTICS_UNRESOLVED: {path}.name: empty or duplicate state key"));
            }
            if variable.value_type.as_deref().is_some_and(|kind| !matches!(kind, "number" | "string" | "boolean")) {
                return Err(format!("STATE_SEMANTICS_UNRESOLVED: {path}.value_type"));
            }
        }
    }
    if let Some(graph) = &resolved.strategy.graph {
        for (i, node) in graph.nodes.iter().enumerate().filter(|(_, node)| node.kind == "state") {
            let path = format!("strategy.graph.nodes[{i}].data");
            // Omitted mode is the existing unconditional write. WTS defines
            // only stamp_once as an explicit mode, not a family of reset modes.
            if node.data.get("write_mode").is_some_and(|mode| !matches!(mode.as_str(), Some("overwrite" | "stamp_once"))) {
                return Err(format!("STATE_SEMANTICS_UNRESOLVED: {path}.write_mode"));
            }
            if node.data.get("state_action").is_some_and(|action| !matches!(action.as_str(), Some("read" | "write"))) {
                return Err(format!("STATE_SEMANTICS_UNRESOLVED: {path}.state_action"));
            }
        }
    }
    let strategy = serde_json::to_value(&resolved.strategy).map_err(|e| e.to_string())?;
    for section in ["entry", "trading", "exit", "graph"] {
        if let Some(reason) = value_reason(&strategy[section], &format!("strategy.{section}")) {
            return Err(reason);
        }
    }
    Ok(())
}

pub(crate) fn unsupported_reason(plan: &RuntimeGraphPlan) -> Option<String> {
    if !crate::graph_runtime::model::live_only_entry_triggers(plan).is_empty() {
        return Some("HISTORICAL_EVENT_UNSUPPORTED: graph.entrypoints".into());
    }
    let mut nodes = plan.nodes.values().collect::<Vec<_>>();
    nodes.sort_by(|a, b| a.id.cmp(&b.id));
    nodes.into_iter().find_map(|node| {
        value_reason(
            &Value::Object(node.data.clone()),
            &format!("graph.nodes.{}", node.id),
        )
    })
}
