//! Dependency-local graph guard for C1 unavailable inputs. A blocked data node
//! and every node downstream of it are made unreachable before set_state passes;
//! independent risk, exit and constant branches remain executable.

use super::*;

fn block_downstream(plan: &RuntimeGraphPlan, initial: HashSet<String>) -> RuntimeGraphPlan {
    let mut guarded = plan.clone();
    let mut blocked = initial;
    let mut queue = blocked.iter().cloned().collect::<VecDeque<_>>();
    while let Some(id) = queue.pop_front() {
        for edge in plan.outgoing.get(&id).into_iter().flatten() {
            if blocked.insert(edge.target.clone()) {
                queue.push_back(edge.target.clone());
            }
        }
    }
    // Keeping the original edges prevents a now-orphaned action from becoming
    // an implicit root. A trigger node has no predicate or state side effect.
    for id in blocked {
        if let Some(node) = guarded.nodes.get_mut(&id) {
            node.kind = "trigger".to_string();
            guarded.entrypoints.retain(|entry| entry.id != id);
        }
    }
    guarded
}

pub(crate) fn guard_observation_dependencies(
    plan: &RuntimeGraphPlan,
    base_timeframe: &str,
    primary_rows: Option<&[Candle]>,
) -> RuntimeGraphPlan {
    let mut blocked = HashSet::new();
    let mut expression_requirements = HashMap::new();
    for node in plan.nodes.values() {
        if node.kind == "indicator" {
            let source = crate::graph_runtime::model::node_series_ref(node, base_timeframe);
            let is_benchmark = node
                .data
                .get("indicator_id")
                .and_then(Value::as_str)
                .is_some_and(crate::graph_runtime::model::is_benchmark_indicator_id);
            // All current non-self targets and benchmark sources are index
            // families. Their anchor policy remains an explicit user decision.
            let indicator_id = node
                .data
                .get("indicator_id")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let output = node
                .data
                .get("output")
                .and_then(Value::as_str)
                .unwrap_or("value");
            let params = node
                .data
                .get("params")
                .and_then(Value::as_object)
                .map(|params| {
                    params
                        .iter()
                        .map(|(name, value)| {
                            (name.clone(), resolve_param_value(value, &plan.params))
                        })
                        .collect::<BTreeMap<_, _>>()
                })
                .unwrap_or_default();
            let requirement =
                crate::c1_preparation::requirements::builder(indicator_id, output, &params, 0);
            let requirement_available = requirement.as_ref().is_ok_and(|requirement| {
                !requirement.window_authority
                    && primary_rows.is_some_and(|rows| rows.len() >= requirement.bars as usize)
            });
            let unbound_self_aux = source.target == "self"
                && source.timeframe
                    != crate::graph_runtime::model::normalize_series_timeframe(
                        base_timeframe,
                        base_timeframe,
                    );
            if source.target != "self" || unbound_self_aux || is_benchmark || !requirement_available
            {
                blocked.insert(node.id.clone());
            } else if let (Some(alias), Ok(requirement)) =
                (node.data.get("alias").and_then(Value::as_str), requirement)
            {
                expression_requirements.insert(alias.to_string(), requirement.bars);
            }
            continue;
        }
        if node.kind == "condition" {
            let has_index_operand = crate::graph_runtime::model::CONDITION_OPERANDS.into_iter().any(|side| {
                node.data
                    .get(&format!("{side}_series_target"))
                    .and_then(Value::as_str)
                    .map(crate::graph_runtime::model::normalize_series_target)
                    .is_some_and(|target| target != "self")
            });
            let has_unbound_aux = crate::graph_runtime::model::CONDITION_OPERANDS.into_iter().any(|side| {
                let target = node
                    .data
                    .get(&format!("{side}_series_target"))
                    .and_then(Value::as_str)
                    .map(crate::graph_runtime::model::normalize_series_target)
                    .unwrap_or_else(|| "self".into());
                let timeframe = node
                    .data
                    .get(&format!("{side}_series_timeframe"))
                    .and_then(Value::as_str)
                    .map(|value| {
                        crate::graph_runtime::model::normalize_series_timeframe(
                            value,
                            base_timeframe,
                        )
                    })
                    .unwrap_or_else(|| {
                        crate::graph_runtime::model::normalize_series_timeframe(
                            base_timeframe,
                            base_timeframe,
                        )
                    });
                target == "self"
                    && timeframe
                        != crate::graph_runtime::model::normalize_series_timeframe(
                            base_timeframe,
                            base_timeframe,
                        )
            });
            let mode = node
                .data
                .get("mode")
                .and_then(Value::as_str)
                .unwrap_or("condition");
            let candle_operand = crate::graph_runtime::model::CONDITION_OPERANDS.into_iter().any(|side| {
                !matches!(
                    node.data
                        .get(&format!("{side}_type"))
                        .and_then(Value::as_str)
                        .unwrap_or("price"),
                    "value" | "state" | "parameter" | "event" | "fundamental"
                )
            });
            let cross_needs_previous = node
                .data
                .get("operator")
                .and_then(Value::as_str)
                .is_some_and(|operator| operator.to_ascii_lowercase().contains("cross"));
            if has_index_operand
                || has_unbound_aux
                || (mode != "expression"
                    && candle_operand
                    && primary_rows
                        .is_none_or(|rows| rows.len() < if cross_needs_previous { 2 } else { 1 }))
            {
                blocked.insert(node.id.clone());
            }
        }
    }

    // Evaluate actual expression ASTs for availability before the interpreter's
    // boolean traversal or set_state convergence passes. Missing requirements,
    // nested windows, bars_since and session authority remain typed errors;
    // actual short-circuit order still permits an independent known branch.
    let empty_state = BTreeMap::<String, Value>::new();
    let empty_fundamentals = BTreeMap::<String, f64>::new();
    let rows = primary_rows.unwrap_or(&[]);
    let cache = build_indicator_cache(plan, rows, None);
    // ADX/ADXR readiness is data-dependent, not just the minimum warmup count.
    // Block descendants before boolean traversal can treat missing as false.
    for node in plan.nodes.values().filter(|node| node.kind == "indicator") {
        if node.data.get("indicator_id").and_then(Value::as_str)
            .is_some_and(|id| matches!(id, "adx" | "adx_plus_di" | "adx_minus_di" | "adxr"))
        {
            let alias = node.data.get("alias").and_then(Value::as_str).unwrap_or(&node.id);
            if cache.get(alias).and_then(|values| values.last()).is_none_or(|value| !value.is_finite()) {
                blocked.insert(node.id.clone());
            }
        }
    }
    let cursor = rows.len().saturating_sub(1);
    let context = ExpressionContext {
        candles: rows,
        state: &empty_state,
        params: &plan.params,
        indicator_series: &cache,
        fundamentals: &empty_fundamentals,
        cursor,
    };
    let mut facts = crate::graph_runtime::expression::c1_checked::Facts::new(cursor);
    facts.requirements = expression_requirements;
    for node in plan.nodes.values() {
        let expression = if node.kind == "condition"
            && node.data.get("mode").and_then(Value::as_str) == Some("expression")
        {
            node.data.get("expression").and_then(Value::as_str)
        } else if node.kind == "state" {
            node.data.get("write_expression").and_then(Value::as_str)
        } else {
            None
        };
        if expression.is_some_and(|expression| {
            crate::graph_runtime::expression::c1_checked::evaluate(expression, &context, &facts)
                .is_err()
        }) {
            blocked.insert(node.id.clone());
        }
    }
    block_downstream(plan, blocked)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph_runtime::model::{
        RuntimeGraphEdge, RuntimeGraphEntrypoint, RuntimeGraphNode, RuntimeRiskSettings,
    };
    use serde_json::json;

    fn node(id: &str, kind: &str, data: Value) -> RuntimeGraphNode {
        RuntimeGraphNode {
            id: id.into(),
            kind: kind.into(),
            title: id.into(),
            data: data.as_object().unwrap().clone(),
        }
    }

    fn fixture(target: &str) -> RuntimeGraphPlan {
        let nodes = vec![
            node("trigger", "trigger", json!({"trigger":"bar_close"})),
            node(
                "indicator",
                "indicator",
                json!({
                    "indicator_id":"sma", "alias":"sma20", "output":"value",
                    "params":{"period":20}, "series_target":target
                }),
            ),
            node("buy", "action", json!({"action":"buy"})),
            node("risk", "risk", json!({"rule":"stop_loss"})),
            node("sell", "action", json!({"action":"sell"})),
        ];
        let mut plan = RuntimeGraphPlan {
            entrypoints: vec![RuntimeGraphEntrypoint {
                id: "trigger".into(),
                trigger: "bar_close".into(),
            }],
            params: BTreeMap::new(),
            state_defaults: BTreeMap::new(),
            risk: RuntimeRiskSettings {
                stop_loss_pct: Some(5.0),
                ..Default::default()
            },
            position_sizing: None, order: None,
            nodes: nodes
                .into_iter()
                .map(|node| (node.id.clone(), node))
                .collect(),
            incoming: HashMap::new(),
            outgoing: HashMap::new(),
        };
        for (source, target, branch) in [
            ("trigger", "indicator", None),
            ("indicator", "buy", None),
            ("trigger", "risk", None),
            ("risk", "sell", Some("true")),
        ] {
            let edge = RuntimeGraphEdge {
                source: source.into(),
                target: target.into(),
                branch: branch.map(str::to_string),
            };
            plan.incoming
                .entry(target.into())
                .or_default()
                .push(edge.clone());
            plan.outgoing.entry(source.into()).or_default().push(edge);
        }
        plan
    }

    #[test]
    fn c1_unavailable_branch_cannot_buy_or_mutate_independent_protection() {
        let candle = Candle::new(1, 90.0, 91.0, 89.0, 90.0, 1.0);
        let rows = [candle];
        for target in ["self", "kospi"] {
            let plan = guard_observation_dependencies(&fixture(target), "1m", Some(&rows));
            let held: WatchBotStockRuntime = serde_json::from_value(json!({
                "code":"SYNTH",
                "graph_state":{
                    "position_state":"long", "entry_price":100.0,
                    "highest_since_entry":100.0
                }
            }))
            .unwrap();
            let signal = evaluate_graph_plan(&plan, &held, &rows).unwrap();
            assert!(matches!(signal.action, Action::Sell));

            let flat: WatchBotStockRuntime =
                serde_json::from_value(json!({"code":"SYNTH"})).unwrap();
            let signal = evaluate_graph_plan(&plan, &flat, &rows).unwrap();
            assert!(!matches!(signal.action, Action::Buy));
        }
    }
}
