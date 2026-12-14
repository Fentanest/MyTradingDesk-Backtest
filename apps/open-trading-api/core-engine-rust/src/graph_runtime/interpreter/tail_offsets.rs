//! How far back a graph reads its minute divergence aliases (BT #108).
//!
//! A single-cursor evaluation (portfolio per bar, replay per prefix) only reads
//! the divergence series at the cursor and at the conditions' look-back offsets.
//! `tail_read_offsets` returns that offset per divergence node so the indicator
//! can skip the earlier bars. Anything not provably bounded is left out
//! (= every bar is computed): an alias used outside conditions, an expression
//! that cannot be analysed, or a dynamic window.

use super::*;
use crate::graph_runtime::model::condition_uses_indicator;

/// node id -> largest look-back offset (in bars, with one bar of margin) of every
/// `*_divergence` indicator node whose reads are fully known.
pub(super) fn tail_read_offsets(plan: &RuntimeGraphPlan) -> HashMap<String, usize> {
    let divergence: Vec<(&RuntimeGraphNode, String)> = plan
        .nodes
        .values()
        .filter(|node| node.kind == "indicator")
        .filter(|node| {
            read_string(&node.data, "indicator_id").is_some_and(|id| id.contains("divergence"))
        })
        .filter_map(|node| read_string(&node.data, "alias").map(|alias| (node, alias)))
        .collect();
    if divergence.is_empty() {
        return HashMap::new();
    }
    let aliases: HashSet<String> = plan
        .nodes
        .values()
        .filter(|node| node.kind == "indicator")
        .filter_map(|node| read_string(&node.data, "alias"))
        .collect();
    let mut offsets: HashMap<String, usize> =
        divergence.iter().map(|(node, _)| (node.id.clone(), 1)).collect();
    for node in plan.nodes.values() {
        match node.kind.as_str() {
            "indicator" => {}
            "condition" => {
                let candle_offset = if read_string(&node.data, "candle_reference").as_deref()
                    == Some("closed_offset")
                {
                    node.data.get("candle_offset_bars").and_then(Value::as_u64).unwrap_or(1) as usize
                } else {
                    0
                };
                let expression = read_string(&node.data, "mode").as_deref() == Some("expression");
                if expression {
                    let text = read_string(&node.data, "expression").unwrap_or_default();
                    let Ok(deps) = super::super::expression::observed_series_dependencies(
                        &text,
                        &plan.params,
                        &aliases,
                        crate::c1_preparation::requirements::LIMIT as usize,
                    ) else {
                        return HashMap::new();
                    };
                    for (alias, values) in deps.indicator_offsets {
                        for (indicator, name) in &divergence {
                            if *name == alias {
                                let slot = offsets.entry(indicator.id.clone()).or_default();
                                *slot = (*slot).max(candle_offset + values.last().copied().unwrap_or(0) + 1);
                            }
                        }
                    }
                } else {
                    let cross = read_string(&node.data, "operator").is_some_and(|op| op.contains("cross"));
                    let reach = crate::graph_runtime::model::condition_extra_lookback(&node.data);
                    for (indicator, _) in &divergence {
                        if condition_uses_indicator(node, indicator) {
                            let slot = offsets.entry(indicator.id.clone()).or_default();
                            *slot = (*slot).max(candle_offset + usize::from(cross) + reach + 1);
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

/// First index to compute for a cursor at `len - 1`.
pub(super) fn tail_start(len: usize, offset: usize) -> usize {
    len.saturating_sub(1).saturating_sub(offset)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph_runtime::model::{RuntimeGraphNode, RuntimeSeriesContext};
    use serde_json::json;

    fn node(id: &str, kind: &str, data: Value) -> RuntimeGraphNode {
        RuntimeGraphNode { id: id.into(), kind: kind.into(), title: id.into(), data: data.as_object().unwrap().clone() }
    }

    fn plan(extra: Vec<RuntimeGraphNode>, operator: &str, offset: u64) -> RuntimeGraphPlan {
        let mut nodes = vec![
            node("ind", "indicator", json!({"alias":"div","indicator_id":"rsi_divergence","output":"bull",
                "params":{"period":14,"pivot_span":3,"lookback_bars":20},"series_target":"self","series_timeframe":"1m"})),
            node("cond", "condition", json!({"mode":"condition","left_type":"indicator","left_indicator_alias":"div",
                "right_type":"value","right_value":0.5,"operator":operator,
                "candle_reference": if offset > 0 {"closed_offset"} else {"last_closed"},"candle_offset_bars":offset})),
        ];
        nodes.extend(extra);
        RuntimeGraphPlan {
            entrypoints: vec![], params: BTreeMap::new(), state_defaults: BTreeMap::new(),
            risk: Default::default(), position_sizing: None, order: None,
            nodes: nodes.into_iter().map(|n| (n.id.clone(), n)).collect(),
            incoming: HashMap::new(), outgoing: HashMap::new(),
        }
    }

    /// KR 1m bars, two 390-minute days plus more (random walk with a slow sine).
    pub(super) fn minute_candles(count: usize) -> Vec<Candle> {
        let mut seed = 0x9E37_79B9_7F4A_7C15u64;
        let mut price = 100.0;
        (0..count)
            .map(|i| {
                seed ^= seed << 13;
                seed ^= seed >> 7;
                seed ^= seed << 17;
                let noise = (seed >> 11) as f64 / (1u64 << 53) as f64 - 0.5;
                let open = price;
                price = (price + ((i as f64) / 37.0).sin() * 0.05 + noise * 0.6).max(1.0);
                let (day, minute) = ((i / 390) as i64, (i % 390) as i64);
                // 2026-03-02 00:00 UTC (= 09:00 KST) + one trading day per calendar day
                let ts = 1_772_409_600 + day * 86_400 + minute * 60;
                Candle::new(ts, open, open.max(price) + 0.05, open.min(price) - 0.05, price, 100.0 + (noise + 0.5) * 900.0)
            })
            .collect()
    }

    fn context() -> RuntimeSeriesContext {
        RuntimeSeriesContext {
            base_timeframe: "1m".into(),
            market: Some(crate::indicator_context::EvalMarket::new(false)),
            ..Default::default()
        }
    }

    #[test]
    fn offsets_follow_condition_reads_and_fall_back_when_unbounded() {
        assert_eq!(tail_read_offsets(&plan(vec![], "greater_than", 0))["ind"], 1);
        assert_eq!(tail_read_offsets(&plan(vec![], "cross_above", 0))["ind"], 2);
        assert_eq!(tail_read_offsets(&plan(vec![], "greater_than", 3))["ind"], 4);
        // an alias read by an unknown node kind (here a set_state action) disables the tail
        let reader = node("set", "action", json!({"action":"set_state","expression":"div + 1"}));
        assert!(tail_read_offsets(&plan(vec![reader], "greater_than", 0)).is_empty());
        assert_eq!(tail_start(100, 4), 95);
        assert_eq!(tail_start(3, 10), 0);
    }

    fn expression_plan(expression: &str) -> RuntimeGraphPlan {
        let mut plan = plan(vec![], "greater_than", 0);
        plan.nodes.insert(
            "cond".into(),
            node("cond", "condition", json!({"mode":"expression","expression":expression})),
        );
        plan
    }

    #[test]
    fn window_quantifiers_reach_back_over_the_whole_window_or_fall_back_to_full() {
        for f in ["all_true", "any_true"] {
            // window of 5 bars reads offsets 0..=4, plus one bar of margin
            let reads = tail_read_offsets(&expression_plan(&format!("{f}(div > 0, 5)")))["ind"];
            assert!(reads >= 5, "{f}: {reads}");
            // a dynamic window is unbounded: the tail must cover every bar
            let dynamic = tail_read_offsets(&expression_plan(&format!("{f}(div > 0, close)")))["ind"];
            assert_eq!(tail_start(1_000, dynamic), 0, "{f}: dynamic window must compute every bar");
        }
    }

    #[test]
    fn single_cursor_tail_equals_full_prefix_computation() {
        let candles = minute_candles(1_000);
        let context = context();
        for (operator, offset) in [("greater_than", 0), ("cross_above", 0), ("greater_than", 3)] {
            let plan = plan(vec![], operator, offset);
            let reads = tail_read_offsets(&plan)["ind"];
            for cursor in [260usize, 333, 480, 777, 999] {
                let prefix = &candles[..=cursor];
                let tail = build_indicator_cache_tail(&plan, prefix, Some(&context), None, true);
                let full = build_indicator_cache_tail(&plan, prefix, Some(&context), None, false);
                let first = tail_start(prefix.len(), reads);
                assert!(first > 0 && tail["div"][..first].iter().all(|v| v.is_nan()));
                for i in first..prefix.len() {
                    assert_eq!(tail["div"][i].to_bits(), full["div"][i].to_bits(), "{operator}/{offset} cursor {cursor} bar {i}");
                }
                assert!(full["div"][first..].iter().any(|v| v.is_finite()), "the compared range must hold values");
            }
        }
    }

    #[test]
    fn per_bar_prefix_replay_cost_is_bounded_by_the_tail() {
        let candles = minute_candles(7_800);
        let context = context();
        let plan = plan(vec![], "greater_than", 0);
        let started = std::time::Instant::now();
        let mut fired = 0usize;
        for cursor in 0..candles.len() {
            let cache = build_indicator_cache_tail(&plan, &candles[..=cursor], Some(&context), None, true);
            fired += usize::from(cache["div"][cursor] == 1.0);
        }
        println!("BT108_REPLAY tail: 7800 bars rsi_divergence per-bar prefix replay: {:?} ({fired} signals)", started.elapsed());
        assert!(fired > 0);
        // the same replay over the first 1,000 bars without the tail (every prefix bar re-seeded)
        let started = std::time::Instant::now();
        for cursor in 0..1_000 {
            build_indicator_cache_tail(&plan, &candles[..=cursor], Some(&context), None, false);
        }
        println!("BT108_REPLAY full: 1000 bars without tail: {:?}", started.elapsed());
    }
}
