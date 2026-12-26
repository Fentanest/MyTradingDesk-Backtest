//! Shared pure divergence tail-read offset analysis (D578-XCORE-RUST-009).
//!
//! Byte-for-byte identical between WTS and BT.

use std::collections::{HashMap, HashSet};

use serde_json::{Map, Value};

use crate::graph_runtime::model::{condition_uses_indicator, RuntimeGraphNode, RuntimeGraphPlan};

fn read_nonempty_str(map: &Map<String, Value>, key: &str) -> Option<String> {
    map.get(key).and_then(Value::as_str).map(str::trim).filter(|value| !value.is_empty()).map(ToOwned::to_owned)
}

/// node id -> largest look-back offset (in bars, with one bar of margin) of every
/// `*_divergence` indicator node whose reads are fully known.
pub(crate) fn tail_read_offsets(plan: &RuntimeGraphPlan) -> HashMap<String, usize> {
    let divergence: Vec<(&RuntimeGraphNode, String)> = plan
        .nodes
        .values()
        .filter(|node| node.kind == "indicator")
        .filter(|node| {
            read_nonempty_str(&node.data, "indicator_id")
                .is_some_and(|id| id.contains("divergence"))
        })
        .filter_map(|node| read_nonempty_str(&node.data, "alias").map(|alias| (node, alias)))
        .collect();
    if divergence.is_empty() {
        return HashMap::new();
    }
    let aliases: HashSet<String> = plan
        .nodes
        .values()
        .filter(|node| node.kind == "indicator")
        .filter_map(|node| read_nonempty_str(&node.data, "alias"))
        .collect();
    let mut offsets: HashMap<String, usize> =
        divergence.iter().map(|(node, _)| (node.id.clone(), 1)).collect();
    for node in plan.nodes.values() {
        match node.kind.as_str() {
            "indicator" => {}
            "condition" => {
                let candle_offset = if read_nonempty_str(&node.data, "candle_reference").as_deref()
                    == Some("closed_offset")
                {
                    node.data
                        .get("candle_offset_bars")
                        .and_then(Value::as_u64)
                        .map(|v| usize::try_from(v).unwrap_or(usize::MAX))
                        .unwrap_or(1)
                } else {
                    0
                };
                let expression =
                    read_nonempty_str(&node.data, "mode").as_deref() == Some("expression");
                if expression {
                    let text = read_nonempty_str(&node.data, "expression").unwrap_or_default();
                    let Ok(deps) =
                        crate::graph_runtime::expression::observed_series_dependencies(
                            &text,
                            &plan.params,
                            &aliases,
                            crate::c1_preparation::requirements::LIMIT as usize,
                        )
                    else {
                        return HashMap::new();
                    };
                    for (alias, values) in deps.indicator_offsets {
                        for (indicator, name) in &divergence {
                            if *name == alias {
                                let slot = offsets.entry(indicator.id.clone()).or_default();
                                *slot = (*slot).max(
                                    candle_offset
                                        .saturating_add(values.last().copied().unwrap_or(0))
                                        .saturating_add(1),
                                );
                            }
                        }
                    }
                } else {
                    let cross = read_nonempty_str(&node.data, "operator")
                        .is_some_and(|op| op.contains("cross"));
                    let reach = crate::graph_runtime::model::condition_extra_lookback(&node.data);
                    for (indicator, _) in &divergence {
                        if condition_uses_indicator(node, indicator) {
                            let slot = offsets.entry(indicator.id.clone()).or_default();
                            *slot = (*slot).max(
                                candle_offset
                                    .saturating_add(usize::from(cross))
                                    .saturating_add(reach)
                                    .saturating_add(1),
                            );
                        }
                    }
                }
            }
            _ => {
                // set_state, sizing, actions, ...: unknown read pattern.
                let text = serde_json::to_string(&node.data).unwrap_or_default();
                if divergence.iter().any(|(_, alias)| text.contains(alias.as_str())) {
                    return HashMap::new();
                }
            }
        }
    }
    offsets
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph_runtime::model::{build_plan, RuntimeRiskSettings};
    use std::collections::BTreeMap;

    #[test]
    fn tail_read_offsets_saturates_on_u64_max_candle_offset_bars() {
        let mut ind_data = Map::new();
        ind_data.insert("indicator_id".into(), Value::String("rsi_divergence".into()));
        ind_data.insert("alias".into(), Value::String("div1".into()));

        let mut cond_data = Map::new();
        cond_data.insert(
            "candle_reference".into(),
            Value::String("closed_offset".into()),
        );
        cond_data.insert("candle_offset_bars".into(), Value::from(u64::MAX));
        cond_data.insert("left_indicator_alias".into(), Value::String("div1".into()));
        cond_data.insert("operator".into(), Value::String("cross_above".into()));
        cond_data.insert("right_operand".into(), Value::String("0".into()));

        let nodes = vec![
            RuntimeGraphNode {
                id: "ind1".into(),
                kind: "indicator".into(),
                title: "RSI Divergence".into(),
                data: ind_data,
            },
            RuntimeGraphNode {
                id: "cond1".into(),
                kind: "condition".into(),
                title: "Cond".into(),
                data: cond_data,
            },
        ];

        let plan = build_plan(
            "bar_close".into(),
            BTreeMap::new(),
            BTreeMap::new(),
            RuntimeRiskSettings::default(),
            nodes,
            Vec::new(),
        )
        .expect("plan");

        let offsets = tail_read_offsets(&plan);
        assert_eq!(offsets.get("ind1"), Some(&usize::MAX));
    }
}
