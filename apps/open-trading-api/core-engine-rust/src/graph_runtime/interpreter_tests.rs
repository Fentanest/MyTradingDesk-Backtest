use super::*;
#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use serde_json::json;

    use super::*;
    use crate::graph_runtime::model::{
        build_plan, RuntimeGraphEdge, RuntimeGraphNode, RuntimeRiskSettings,
    };
    use crate::graph_runtime::state::apply_graph_state_updates;

    /// A unix-seconds timestamp `n` whole days into a fixed positive epoch. Used to
    /// build contiguous daily bars where only ordering and bar count matter.
    fn day_minute_ts(n: i64) -> i64 {
        86_400 * 1000 + n * 86_400
    }

    /// A unix-seconds timestamp whose KST (UTC+9) time-of-day is exactly `hh:mm`.
    fn kst_hhmm_ts(hh: i64, mm: i64) -> i64 {
        (hh * 3600 + mm * 60) - 9 * 3600 + 86_400 * 1000
    }

    fn session_context(
        market_session: &str,
        evaluation_at: i64,
    ) -> crate::session_evaluation::SessionEvaluationContext {
        let definition = crate::session_evaluation::SessionContracts::load()
            .unwrap()
            .session(market_session)
            .unwrap()
            .clone();
        let trading_date = definition.trading_date(evaluation_at).unwrap();
        let axis = definition.axis.clone();
        crate::session_evaluation::SessionEvaluationContext::injected(
            definition,
            trading_date,
            crate::session_evaluation::SessionCalendarState::KnownOpen { axes: vec![] },
            evaluation_at,
            kst_hhmm_ts(8, 0),
            Some(crate::session_evaluation::BoundaryEvidence {
                axis,
                completed_at: evaluation_at,
                available_at: evaluation_at,
                source: "fixture_1m".to_string(),
            }),
        )
        .scoped("fixture-job", "005930")
    }

    fn closes(values: &[(i64, f64)]) -> Vec<Candle> {
        values
            .iter()
            .map(|(ts, close)| Candle::new(*ts, *close, *close, *close, *close, 0.0))
            .collect()
    }

    #[test]
    fn spl_s7c_port_auxiliary_offset_uses_source_axis_across_callers() {
        let yaml = "metadata:\n  name: auxiliary offset boundary\nstrategy:\n  id: aux_offset\n  indicators:\n    - id: sma\n      alias: average\n      params: {period: 2}\n  entry:\n    conditions:\n      - indicator: average\n        operator: crosses_above\n        value: 225\n        series_target: kospi\n        series_timeframe: 1d\n        candle_reference: closed_offset\n        candle_offset_bars: 1\n";
        let strategy = crate::parser::parse_yaml_str(yaml).unwrap();
        let plan = crate::graph_runtime::model::build_plan_from_strategy(&strategy, &BTreeMap::new())
            .unwrap().unwrap();
        let source = closes(&[(10, 100.), (20, 200.), (30, 300.), (40, 400.), (50, 900.)]);
        let base = closes(&[(41, 10.), (42, 20.), (43, 30.)]);
        let wanted = RuntimeSeriesRef::new("kospi", "1d");
        let context = RuntimeSeriesContext {
            base_timeframe: "15m".into(),
            series: HashMap::from([(wanted.clone(), source.clone())]),
            ..Default::default()
        };
        let mut row = WatchBotStockRuntime {
            graph_state: BTreeMap::from([("position_state".into(), json!("flat"))]),
            ..Default::default()
        };
        let live = evaluate_graph_plan_with_context(&plan, &row, &base, Some(&context), &BTreeMap::new()).unwrap();
        row.graph_state.insert("__historical_replay".into(), json!(true));
        let historical = evaluate_graph_plan_with_context(&plan, &row, &base, Some(&context), &BTreeMap::new()).unwrap();
        let preview = crate::graph_runtime::replay::replay_execute_preview_with_context(
            &plan, "TEST", &base, Some(&context),
        ).unwrap();
        let slots = entry_observed_input_slots_for_series(&plan, "15m", &base, &wanted, &source).unwrap();
        eprintln!("historical={:?}, live={:?}, preview_orders={}, slots={slots:?}",
            historical.action, live.action, preview.simulated_orders);
        // Offset 1 reads source ts=30: SMA 250 crosses 225 from 150 at ts=20.
        // Base ts=42 instead sees SMA 350 twice; future source ts=50 is invisible.
        assert!(matches!(historical.action, Action::Buy));
        assert!(matches!(live.action, Action::Buy));
        assert_eq!(preview.simulated_orders, 1);
        assert_eq!(slots, BTreeSet::from([10, 20, 30]));
    }

    #[test]
    fn beta_and_per_bar_alpha_use_population_returns_on_exact_intersections() {
        let benchmark = closes(&[(1, 100.0), (2, 110.0), (3, 99.0), (4, 118.8)]);
        // asset_return = 2 * benchmark_return + 0.01 for all three samples.
        let asset = closes(&[(1, 50.0), (2, 60.5), (3, 49.005), (4, 69.09705)]);
        let beta = benchmark_indicator_series(&asset, &benchmark, 3, false);
        let alpha = benchmark_indicator_series(&asset, &benchmark, 3, true);
        assert!((beta[3] - 2.0).abs() < 1e-12, "{}", beta[3]);
        assert!((alpha[3] - 1.0).abs() < 1e-12, "{}", alpha[3]);
        assert!(beta[..3].iter().all(|value| value.is_nan()));
    }

    #[test]
    fn benchmark_alignment_never_forward_fills_and_zero_variance_is_unavailable() {
        let asset = closes(&[(1, 10.0), (2, 11.0), (3, 12.0), (4, 13.0)]);
        let missing = closes(&[(1, 100.0), (3, 101.0), (4, 102.0)]);
        let values = benchmark_indicator_series(&asset, &missing, 2, false);
        assert!(
            values[1].is_nan(),
            "missing timestamp must not be forward-filled"
        );
        assert!(values[3].is_finite());

        let flat = closes(&[(1, 100.0), (2, 100.0), (3, 100.0), (4, 100.0)]);
        assert!(benchmark_indicator_series(&asset, &flat, 3, false)[3].is_nan());
    }

    #[test]
    fn beta_alpha_match_the_shared_python_fixture_and_are_prefix_stable() {
        let mut asset = Vec::new();
        let mut benchmark = Vec::new();
        for line in include_str!("../../../tests/fixtures/beta-alpha-runtime.csv")
            .lines()
            .skip(1)
        {
            let columns = line.split(',').collect::<Vec<_>>();
            let ts = columns[0].parse::<i64>().expect("fixture timestamp");
            let asset_close = columns[1].parse::<f64>().expect("fixture asset close");
            asset.push(Candle::new(
                ts,
                asset_close,
                asset_close,
                asset_close,
                asset_close,
                0.0,
            ));
            if let Ok(benchmark_close) = columns[2].parse::<f64>() {
                benchmark.push(Candle::new(
                    ts,
                    benchmark_close,
                    benchmark_close,
                    benchmark_close,
                    benchmark_close,
                    0.0,
                ));
            }
        }

        let beta = benchmark_indicator_series(&asset, &benchmark, 3, false);
        let alpha = benchmark_indicator_series(&asset, &benchmark, 3, true);
        assert!((beta[4] - -0.6285714285714287).abs() < 1e-9);
        assert!((alpha[4] - 8.42857142857143).abs() < 1e-9);
        assert!(beta[5].is_nan());
        assert!((beta[6] - -0.3666666666666667).abs() < 1e-9);
        assert!((alpha[6] - 8.166666666666666).abs() < 1e-9);

        for prefix_len in 1..=asset.len() {
            let prefix = benchmark_indicator_series(&asset[..prefix_len], &benchmark, 3, false);
            assert_eq!(
                prefix[prefix_len - 1].to_bits(),
                beta[prefix_len - 1].to_bits(),
                "benchmark result changed when future asset bars were present at prefix {prefix_len}",
            );
        }
    }

    #[test]
    fn stamp_once_write_mode_holds_until_reset() {
        // Candle high = 14 (ts, open, high, low, close, volume).
        let candles = vec![Candle::new(1, 10.0, 14.0, 9.0, 12.0, 100.0)];
        let params = BTreeMap::new();
        let cache: HashMap<String, Vec<f64>> = HashMap::new();
        let node = RuntimeGraphNode {
            id: "stamp".to_string(),
            kind: "state".to_string(),
            title: "anchor".to_string(),
            data: Map::from_iter([
                ("variable".to_string(), Value::String("anchor".to_string())),
                (
                    "state_action".to_string(),
                    Value::String("write".to_string()),
                ),
                (
                    "write_expression".to_string(),
                    Value::String("high".to_string()),
                ),
                (
                    "write_mode".to_string(),
                    Value::String("stamp_once".to_string()),
                ),
            ]),
        };

        // Empty state → stamps the high.
        let empty = BTreeMap::new();
        assert_eq!(
            node_state_write_value(
                &node,
                &candles,
                &empty,
                &params,
                &cache,
                &std::collections::BTreeMap::new()
            )
            .unwrap(),
            Some(("anchor".to_string(), Value::from(14.0)))
        );

        // Already holding a non-null value → write is skipped (frozen).
        let mut held = BTreeMap::new();
        held.insert("anchor".to_string(), Value::from(99.0));
        assert_eq!(
            node_state_write_value(
                &node,
                &candles,
                &held,
                &params,
                &cache,
                &std::collections::BTreeMap::new()
            )
            .unwrap(),
            None
        );

        // Reset to null → re-stamps on the next pass.
        let mut cleared = BTreeMap::new();
        cleared.insert("anchor".to_string(), Value::Null);
        assert_eq!(
            node_state_write_value(
                &node,
                &candles,
                &cleared,
                &params,
                &cache,
                &std::collections::BTreeMap::new()
            )
            .unwrap(),
            Some(("anchor".to_string(), Value::from(14.0)))
        );

        // Without the stamp_once flag a held value is overwritten as usual.
        let mut plain = node.clone();
        plain.data.remove("write_mode");
        assert_eq!(
            node_state_write_value(
                &plain,
                &candles,
                &held,
                &params,
                &cache,
                &std::collections::BTreeMap::new()
            )
            .unwrap(),
            Some(("anchor".to_string(), Value::from(14.0)))
        );
    }

    fn sample_plan() -> RuntimeGraphPlan {
        let nodes = vec![
            RuntimeGraphNode {
                id: "trigger".to_string(),
                kind: "trigger".to_string(),
                title: "bar_close".to_string(),
                data: Map::from_iter([("trigger".to_string(), Value::String("bar_close".to_string()))]),
            },
            RuntimeGraphNode {
                id: "gate".to_string(),
                kind: "condition".to_string(),
                title: "gate".to_string(),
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
                title: "Entry".to_string(),
                data: Map::from_iter([
                    ("mode".to_string(), Value::String("logic_group".to_string())),
                    ("logic".to_string(), Value::String("AND".to_string())),
                ]),
            },
            RuntimeGraphNode {
                id: "buy".to_string(),
                kind: "action".to_string(),
                title: "Buy".to_string(),
                data: Map::from_iter([("action".to_string(), Value::String("buy".to_string()))]),
            },
            RuntimeGraphNode {
                id: "set_long".to_string(),
                kind: "state".to_string(),
                title: "long".to_string(),
                data: Map::from_iter([
                    ("variable".to_string(), Value::String("position_state".to_string())),
                    ("state_action".to_string(), Value::String("write".to_string())),
                    (
                        "write_expression".to_string(),
                        Value::String(r#""long""#.to_string()),
                    ),
                ]),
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
        ];
        crate::graph_runtime::model::build_plan(
            "bar_close".to_string(),
            BTreeMap::from([("rebound_pct".to_string(), json!(5.0))]),
            BTreeMap::from([(
                "position_state".to_string(),
                Value::String("flat".to_string()),
            )]),
            Default::default(),
            nodes,
            edges,
        )
        .expect("plan")
    }

    #[test]
    fn f1_condition_evaluation_error_is_propagated_not_swallowed() {
        let mut plan = sample_plan();
        plan.nodes.get_mut("gate").expect("gate").data.insert(
            "expression".to_string(),
            Value::String("no_such_function(close) > 0".to_string()),
        );
        let row = WatchBotStockRuntime::default();
        let candles = vec![
            Candle::new(1, 10.0, 10.0, 9.0, 10.0, 100.0),
            Candle::new(2, 10.0, 12.0, 9.5, 11.0, 120.0),
        ];
        let error = evaluate_graph_plan(&plan, &row, &candles).expect_err("must not become Hold");
        assert!(error.contains("gate") && error.contains("no_such_function"), "{error}");
    }

    #[test]
    fn f1_exit_condition_evaluation_error_is_propagated_while_holding() {
        let node = |id: &str, kind: &str, data: Vec<(&str, &str)>| RuntimeGraphNode {
            id: id.to_string(),
            kind: kind.to_string(),
            title: id.to_string(),
            data: Map::from_iter(data.into_iter().map(|(k, v)| (k.to_string(), Value::String(v.to_string())))),
        };
        let edge = |source: &str, target: &str, branch: Option<&str>| RuntimeGraphEdge {
            source: source.to_string(),
            target: target.to_string(),
            branch: branch.map(str::to_string),
        };
        let plan = crate::graph_runtime::model::build_plan(
            "bar_close".to_string(),
            BTreeMap::new(),
            BTreeMap::new(),
            RuntimeRiskSettings::default(),
            vec![
                node("trigger", "trigger", vec![("trigger", "bar_close")]),
                node("exit_cond", "condition", vec![("mode", "expression"), ("expression", "no_such_function(close) > 0")]),
                node("sell", "action", vec![("action", "sell")]),
            ],
            vec![edge("trigger", "exit_cond", None), edge("exit_cond", "sell", Some("true"))],
        )
        .expect("plan");
        let mut row = WatchBotStockRuntime::default();
        row.holding_qty = Some(10);
        row.graph_state = BTreeMap::from([(
            "position_state".to_string(),
            Value::String("long".to_string()),
        )]);
        let candles = vec![
            Candle::new(1, 10.0, 10.0, 9.0, 10.0, 100.0),
            Candle::new(2, 10.0, 12.0, 9.5, 11.0, 120.0),
        ];
        let error = evaluate_graph_plan(&plan, &row, &candles).expect_err("must not become Hold");
        assert!(error.contains("exit_cond") && error.contains("no_such_function"), "{error}");
    }

    #[test]
    fn graph_plan_generates_buy_and_state_update() {
        let plan = sample_plan();
        let row = WatchBotStockRuntime::default();
        let candles = vec![
            Candle::new(1, 10.0, 10.0, 9.0, 10.0, 100.0),
            Candle::new(2, 10.0, 12.0, 9.5, 11.0, 120.0),
        ];

        let signal = evaluate_graph_plan(&plan, &row, &candles).expect("signal");

        assert!(matches!(signal.action, Action::Buy));
        assert_eq!(
            signal.post_fill_state_updates.get("position_state"),
            Some(&Value::String("long".to_string()))
        );
    }

    #[test]
    fn graph_plan_triggers_trailing_stop_risk_node() {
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
                id: "risk".to_string(),
                kind: "risk".to_string(),
                title: "Trailing Stop".to_string(),
                data: Map::from_iter([(
                    "rule".to_string(),
                    Value::String("trailing_stop".to_string()),
                )]),
            },
            RuntimeGraphNode {
                id: "sell".to_string(),
                kind: "action".to_string(),
                title: "Sell".to_string(),
                data: Map::from_iter([("action".to_string(), Value::String("sell".to_string()))]),
            },
        ];
        let edges = vec![
            RuntimeGraphEdge {
                source: "trigger".to_string(),
                target: "risk".to_string(),
                branch: None,
            },
            RuntimeGraphEdge {
                source: "risk".to_string(),
                target: "sell".to_string(),
                branch: Some("true".to_string()),
            },
        ];
        let plan = crate::graph_runtime::model::build_plan(
            "bar_close".to_string(),
            BTreeMap::new(),
            BTreeMap::new(),
            RuntimeRiskSettings {
                trailing_stop_pct: Some(5.0),
                ..RuntimeRiskSettings::default()
            },
            nodes,
            edges,
        )
        .expect("plan");
        let mut row = WatchBotStockRuntime::default();
        row.graph_state = BTreeMap::from([
            (
                "position_state".to_string(),
                Value::String("in_position".to_string()),
            ),
            ("highest_since_entry".to_string(), Value::from(120.0)),
        ]);
        let candles = vec![
            Candle::new(1, 100.0, 100.0, 99.0, 100.0, 100.0),
            Candle::new(2, 110.0, 120.0, 109.0, 110.0, 100.0),
        ];

        let signal = evaluate_graph_plan(&plan, &row, &candles).expect("signal");
        assert!(matches!(signal.action, Action::Sell));
    }

    #[test]
    fn graph_plan_trading_window_flow_respects_position_state_filters() {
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
                id: "trading_window".to_string(),
                kind: "flow".to_string(),
                title: "Trading Window".to_string(),
                data: Map::from_iter([
                    (
                        "flow".to_string(),
                        Value::String("trading_window".to_string()),
                    ),
                    (
                        "position_states".to_string(),
                        Value::String("long,waiting_rebound".to_string()),
                    ),
                ]),
            },
            RuntimeGraphNode {
                id: "sell".to_string(),
                kind: "action".to_string(),
                title: "Sell".to_string(),
                data: Map::from_iter([("action".to_string(), Value::String("sell".to_string()))]),
            },
        ];
        let edges = vec![
            RuntimeGraphEdge {
                source: "trigger".to_string(),
                target: "trading_window".to_string(),
                branch: None,
            },
            RuntimeGraphEdge {
                source: "trading_window".to_string(),
                target: "sell".to_string(),
                branch: Some("true".to_string()),
            },
        ];
        let plan = crate::graph_runtime::model::build_plan(
            "bar_close".to_string(),
            BTreeMap::new(),
            BTreeMap::new(),
            Default::default(),
            nodes,
            edges,
        )
        .expect("plan");
        let candles = vec![Candle::new(1, 100.0, 101.0, 99.0, 100.0, 100.0)];

        let flat_signal = evaluate_graph_plan(&plan, &WatchBotStockRuntime::default(), &candles)
            .expect("flat signal");
        assert!(matches!(flat_signal.action, Action::Hold));

        let mut long_row = WatchBotStockRuntime::default();
        long_row.graph_state = BTreeMap::from([(
            "position_state".to_string(),
            Value::String("long".to_string()),
        )]);
        let long_signal = evaluate_graph_plan(&plan, &long_row, &candles).expect("long signal");
        assert!(matches!(long_signal.action, Action::Sell));
    }

    #[test]
    fn graph_plan_gate_flow_requires_all_inputs() {
        // gate = AND of its incoming predicates: buy only when BOTH conditions hold.
        let cond = |id: &str, expr: &str| RuntimeGraphNode {
            id: id.to_string(),
            kind: "condition".to_string(),
            title: id.to_string(),
            data: Map::from_iter([
                ("mode".to_string(), Value::String("expression".to_string())),
                ("expression".to_string(), Value::String(expr.to_string())),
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
            cond("cond_a", "close > 50"),
            cond("cond_b", "close > 200"),
            RuntimeGraphNode {
                id: "gate".to_string(),
                kind: "flow".to_string(),
                title: "Gate".to_string(),
                data: Map::from_iter([("flow".to_string(), Value::String("gate".to_string()))]),
            },
            RuntimeGraphNode {
                id: "buy".to_string(),
                kind: "action".to_string(),
                title: "Buy".to_string(),
                data: Map::from_iter([("action".to_string(), Value::String("buy".to_string()))]),
            },
        ];
        let edge = |source: &str, target: &str, branch: Option<&str>| RuntimeGraphEdge {
            source: source.to_string(),
            target: target.to_string(),
            branch: branch.map(str::to_string),
        };
        let edges = vec![
            edge("trigger", "cond_a", None),
            edge("trigger", "cond_b", None),
            edge("cond_a", "gate", None),
            edge("cond_b", "gate", None),
            edge("gate", "buy", Some("true")),
        ];
        let plan = crate::graph_runtime::model::build_plan(
            "bar_close".to_string(),
            BTreeMap::new(),
            BTreeMap::new(),
            Default::default(),
            nodes,
            edges,
        )
        .expect("plan");

        // close=100: cond_a true, cond_b false -> gate false -> hold.
        let one_true = vec![Candle::new(1, 100.0, 100.0, 100.0, 100.0, 100.0)];
        let s = evaluate_graph_plan(&plan, &WatchBotStockRuntime::default(), &one_true).expect("s");
        assert!(matches!(s.action, Action::Hold));

        // close=300: both true -> gate true -> buy.
        let both_true = vec![Candle::new(1, 300.0, 300.0, 300.0, 300.0, 100.0)];
        let s =
            evaluate_graph_plan(&plan, &WatchBotStockRuntime::default(), &both_true).expect("s");
        assert!(matches!(s.action, Action::Buy { .. }));
    }

    #[test]
    fn graph_plan_cooldown_flow_gates_on_bars_since_entry() {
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
                id: "cooldown".to_string(),
                kind: "flow".to_string(),
                title: "Cooldown".to_string(),
                data: Map::from_iter([
                    ("flow".to_string(), Value::String("cooldown".to_string())),
                    ("bars".to_string(), json!(3)),
                ]),
            },
            RuntimeGraphNode {
                id: "buy".to_string(),
                kind: "action".to_string(),
                title: "Buy".to_string(),
                data: Map::from_iter([("action".to_string(), Value::String("buy".to_string()))]),
            },
        ];
        let edges = vec![
            RuntimeGraphEdge {
                source: "trigger".to_string(),
                target: "cooldown".to_string(),
                branch: None,
            },
            RuntimeGraphEdge {
                source: "cooldown".to_string(),
                target: "buy".to_string(),
                branch: Some("true".to_string()),
            },
        ];
        let plan = crate::graph_runtime::model::build_plan(
            "bar_close".to_string(),
            BTreeMap::new(),
            BTreeMap::from([("entry_time".to_string(), json!(1))]),
            Default::default(),
            nodes,
            edges,
        )
        .expect("plan");
        let mut row = WatchBotStockRuntime::default();
        row.graph_state = BTreeMap::from([("entry_time".to_string(), json!(1))]);

        // 2 bars elapsed since entry (< 3) -> cooldown blocks -> hold.
        let two = vec![
            Candle::new(1, 100.0, 100.0, 100.0, 100.0, 100.0),
            Candle::new(2, 100.0, 100.0, 100.0, 100.0, 100.0),
        ];
        let s = evaluate_graph_plan(&plan, &row, &two).expect("s");
        assert!(matches!(s.action, Action::Hold));

        // 3 bars elapsed -> cooldown elapsed -> buy.
        let three = vec![
            Candle::new(1, 100.0, 100.0, 100.0, 100.0, 100.0),
            Candle::new(2, 100.0, 100.0, 100.0, 100.0, 100.0),
            Candle::new(3, 100.0, 100.0, 100.0, 100.0, 100.0),
        ];
        let s = evaluate_graph_plan(&plan, &row, &three).expect("s");
        assert!(matches!(s.action, Action::Buy { .. }));
    }

    #[test]
    fn graph_plan_session_open_trigger_gates_entries_not_exits() {
        let trigger = RuntimeGraphNode {
            id: "trigger".to_string(),
            kind: "trigger".to_string(),
            title: "session_open".to_string(),
            data: Map::from_iter([(
                "trigger".to_string(),
                Value::String("session_open".to_string()),
            )]),
        };
        let act = |a: &str| RuntimeGraphNode {
            id: "act".to_string(),
            kind: "action".to_string(),
            title: a.to_string(),
            data: Map::from_iter([("action".to_string(), Value::String(a.to_string()))]),
        };
        let make = |a: &str| {
            crate::graph_runtime::model::build_plan(
                "session_open".to_string(),
                BTreeMap::new(),
                BTreeMap::new(),
                Default::default(),
                vec![trigger.clone(), act(a)],
                vec![RuntimeGraphEdge {
                    source: "trigger".to_string(),
                    target: "act".to_string(),
                    branch: None,
                }],
            )
            .expect("plan")
        };
        let bar =
            |hh: i64, mm: i64| Candle::new(kst_hhmm_ts(hh, mm), 100.0, 100.0, 100.0, 100.0, 100.0);
        let definition = crate::session_evaluation::SessionContracts::load()
            .unwrap()
            .session("J")
            .unwrap()
            .clone();
        let date = definition.trading_date(kst_hhmm_ts(9, 0)).unwrap();
        let open_at = definition
            .boundary_epoch(date, crate::session_evaluation::BoundaryKind::Open)
            .unwrap();
        let context = |evaluation_at: i64, available_at: i64| {
            crate::session_evaluation::SessionEvaluationContext::injected(
                definition.clone(),
                date,
                crate::session_evaluation::SessionCalendarState::KnownOpen { axes: vec![] },
                evaluation_at,
                open_at - 1,
                Some(crate::session_evaluation::BoundaryEvidence {
                    axis: "krx".to_string(),
                    completed_at: available_at,
                    available_at,
                    source: "fixture_1m".to_string(),
                }),
            )
            .scoped("job", "005930")
        };

        // mid-session bars (10:00 -> 10:05): not the open bar -> buy gated.
        let mid = vec![bar(10, 0), bar(10, 5)];
        let buy_plan = make("buy");
        let s = evaluate_graph_plan_with_session_context(
            &buy_plan,
            &WatchBotStockRuntime::default(),
            &mid,
            None,
            &BTreeMap::new(),
            &context(kst_hhmm_ts(10, 5), kst_hhmm_ts(10, 5)),
        )
        .expect("s");
        assert!(
            matches!(s.action, Action::Hold),
            "buy must be gated off-open"
        );

        // open bar (08:55 -> 09:00) crosses the 09:00 open -> buy fires.
        let open = vec![bar(8, 55), bar(9, 0)];
        let s = evaluate_graph_plan_with_session_context(
            &buy_plan,
            &WatchBotStockRuntime::default(),
            &open,
            None,
            &BTreeMap::new(),
            &context(open_at + 60, open_at + 60),
        )
        .expect("s");
        assert!(
            matches!(s.action, Action::Buy { .. }),
            "buy must fire on the open bar"
        );
        let mut fired = WatchBotStockRuntime::default();
        apply_graph_state_updates(&mut fired, &s.immediate_state_updates);
        let duplicate = evaluate_graph_plan_with_session_context(
            &buy_plan,
            &fired,
            &open,
            None,
            &BTreeMap::new(),
            &context(open_at + 60, open_at + 60),
        )
        .expect("duplicate");
        assert!(matches!(duplicate.action, Action::Hold));

        // exits are never gated: a sell fires even mid-session.
        let sell_plan = make("sell");
        let s = evaluate_graph_plan_with_session_context(
            &sell_plan,
            &WatchBotStockRuntime::default(),
            &mid,
            None,
            &BTreeMap::new(),
            &context(kst_hhmm_ts(10, 5), kst_hhmm_ts(10, 5)),
        )
        .expect("s");
        assert!(
            matches!(s.action, Action::Sell),
            "sell must not be gated by session_open"
        );
    }

    #[test]
    fn n18_a1f_legacy_session_close_without_close_reloads_at_1530() {
        let stored = json!({
            "algorithm": { "graph": {
                "entryTrigger": "session_close",
                "nodes": [
                    { "id": "trigger", "kind": "trigger", "title": "session_close", "data": { "trigger": "session_close" } },
                    { "id": "buy", "kind": "action", "title": "Buy", "data": { "action": "buy" } }
                ],
                "edges": [{ "source": "trigger", "target": "buy" }]
            }}
        });
        let encoded = serde_json::to_string(&stored).expect("serialize legacy graph");
        let reloaded: Value = serde_json::from_str(&encoded).expect("reload legacy graph");
        assert!(reloaded["algorithm"]["graph"]["nodes"][0]["data"]
            .get("close")
            .is_none());

        let build = |value: &Value| {
            crate::graph_runtime::model::build_plan_from_builder_state(value, &BTreeMap::new())
                .expect("valid stored graph")
                .expect("runtime graph plan")
        };
        let before = build(&stored);
        let after = build(&reloaded);
        let bars = [(15, 29), (15, 30), (16, 1), (20, 0)]
            .map(|(hh, mm)| Candle::new(kst_hhmm_ts(hh, mm), 100.0, 100.0, 100.0, 100.0, 100.0));
        let backtest_trace = |plan: &RuntimeGraphPlan| {
            (1..=bars.len())
                .map(|end| {
                    let signal = evaluate_graph_plan_with_session_context(
                        plan,
                        &WatchBotStockRuntime::default(),
                        &bars[..end],
                        None,
                        &BTreeMap::new(),
                        &session_context("J", bars[end - 1].ts),
                    )
                    .expect("legacy backtest step");
                    matches!(signal.action, Action::Buy { .. })
                })
                .collect::<Vec<_>>()
        };

        assert_eq!(backtest_trace(&before), vec![false, true, false, false]);
        assert_eq!(backtest_trace(&after), backtest_trace(&before));
    }

    #[test]
    fn n18_a1f_explicit_session_close_override_survives_reload() {
        let stored = json!({
            "algorithm": { "graph": {
                "entryTrigger": "session_close",
                "nodes": [
                    { "id": "trigger", "kind": "trigger", "title": "session_close", "data": { "trigger": "session_close", "close": "16:01" } },
                    { "id": "buy", "kind": "action", "title": "Buy", "data": { "action": "buy" } }
                ],
                "edges": [{ "source": "trigger", "target": "buy" }]
            }}
        });
        let reloaded: Value = serde_json::from_str(
            &serde_json::to_string(&stored).expect("serialize explicit close graph"),
        )
        .expect("reload explicit close graph");
        let plan =
            crate::graph_runtime::model::build_plan_from_builder_state(&reloaded, &BTreeMap::new())
                .expect("valid stored graph")
                .expect("runtime graph plan");
        let bars = [(15, 29), (15, 30), (16, 1), (20, 0)]
            .map(|(hh, mm)| Candle::new(kst_hhmm_ts(hh, mm), 100.0, 100.0, 100.0, 100.0, 100.0));
        let trace = (1..=bars.len())
            .map(|end| {
                matches!(
                    evaluate_graph_plan_with_session_context(
                        &plan,
                        &WatchBotStockRuntime::default(),
                        &bars[..end],
                        None,
                        &BTreeMap::new(),
                        // N2 §4: 16:01 is outside J but valid on the selected
                        // UN axis; an override never changes the session axis.
                        &session_context("UN", bars[end - 1].ts),
                    )
                    .expect("explicit close backtest step")
                    .action,
                    Action::Buy { .. }
                )
            })
            .collect::<Vec<_>>();

        assert_eq!(trace, vec![false, false, true, false]);
    }

    #[test]
    fn stage_condition_compares_read_only_event_text_without_numeric_coercion() {
        let node = RuntimeGraphNode {
            id: "is_sell".to_string(),
            kind: "condition".to_string(),
            title: "sell fill".to_string(),
            data: Map::from_iter([
                ("mode".to_string(), Value::String("condition".to_string())),
                ("left_type".to_string(), Value::String("event".to_string())),
                (
                    "left_event_field".to_string(),
                    Value::String("side".to_string()),
                ),
                ("operator".to_string(), Value::String("equals".to_string())),
                ("right_type".to_string(), Value::String("value".to_string())),
                ("right_value".to_string(), Value::String("SELL".to_string())),
            ]),
        };
        let candles = vec![Candle::new(1, 100.0, 100.0, 100.0, 100.0, 1.0)];
        let state = BTreeMap::from([("event.side".to_string(), Value::String("sell".to_string()))]);
        assert!(evaluate_condition_node(
            &node,
            &candles,
            &HashMap::new(),
            &state,
            &BTreeMap::new(),
            None,
            &BTreeMap::new(),
        )
        .unwrap());
    }

    #[test]
    fn graph_plan_applies_set_state_updates_before_exit_actions() {
        let nodes = vec![
            RuntimeGraphNode {
                id: "trigger".to_string(),
                kind: "trigger".to_string(),
                title: "bar_close".to_string(),
                data: Map::from_iter([("trigger".to_string(), Value::String("bar_close".to_string()))]),
            },
            RuntimeGraphNode {
                id: "trading_window".to_string(),
                kind: "flow".to_string(),
                title: "Trading Window".to_string(),
                data: Map::from_iter([
                    ("flow".to_string(), Value::String("trading_window".to_string())),
                    ("position_states".to_string(), Value::String("long".to_string())),
                ]),
            },
            RuntimeGraphNode {
                id: "manage".to_string(),
                kind: "action".to_string(),
                title: "Manage".to_string(),
                data: Map::from_iter([("action".to_string(), Value::String("set_state".to_string()))]),
            },
            RuntimeGraphNode {
                id: "update_highest".to_string(),
                kind: "state".to_string(),
                title: "Update Highest".to_string(),
                data: Map::from_iter([
                    ("variable".to_string(), Value::String("highest_since_entry".to_string())),
                    ("state_action".to_string(), Value::String("write".to_string())),
                    (
                        "write_expression".to_string(),
                        Value::String("max(state.highest_since_entry ?? high, high)".to_string()),
                    ),
                ]),
            },
            RuntimeGraphNode {
                id: "exit_condition".to_string(),
                kind: "condition".to_string(),
                title: "Exit".to_string(),
                data: Map::from_iter([
                    ("mode".to_string(), Value::String("expression".to_string())),
                    (
                        "expression".to_string(),
                        Value::String(
                            r#"state.position_state == "long" && close <= state.highest_since_entry * 0.95"#.to_string(),
                        ),
                    ),
                ]),
            },
            RuntimeGraphNode {
                id: "sell".to_string(),
                kind: "action".to_string(),
                title: "Sell".to_string(),
                data: Map::from_iter([("action".to_string(), Value::String("sell".to_string()))]),
            },
        ];
        let edges = vec![
            RuntimeGraphEdge {
                source: "trigger".to_string(),
                target: "trading_window".to_string(),
                branch: None,
            },
            RuntimeGraphEdge {
                source: "trading_window".to_string(),
                target: "manage".to_string(),
                branch: Some("true".to_string()),
            },
            RuntimeGraphEdge {
                source: "manage".to_string(),
                target: "update_highest".to_string(),
                branch: None,
            },
            RuntimeGraphEdge {
                source: "trigger".to_string(),
                target: "exit_condition".to_string(),
                branch: None,
            },
            RuntimeGraphEdge {
                source: "exit_condition".to_string(),
                target: "sell".to_string(),
                branch: Some("true".to_string()),
            },
        ];
        let plan = crate::graph_runtime::model::build_plan(
            "bar_close".to_string(),
            BTreeMap::new(),
            BTreeMap::new(),
            Default::default(),
            nodes,
            edges,
        )
        .expect("plan");
        let mut row = WatchBotStockRuntime::default();
        row.graph_state = BTreeMap::from([
            (
                "position_state".to_string(),
                Value::String("long".to_string()),
            ),
            ("highest_since_entry".to_string(), Value::from(100.0)),
        ]);
        let candles = vec![Candle::new(1, 115.0, 120.0, 109.0, 110.0, 100.0)];

        let signal = evaluate_graph_plan(&plan, &row, &candles).expect("signal");
        assert!(matches!(signal.action, Action::Sell));
        assert_eq!(
            signal.immediate_state_updates.get("highest_since_entry"),
            Some(&Value::from(120.0))
        );
    }

    fn risk_sell_plan(rule: &str, risk_data: Vec<(&str, Value)>) -> RuntimeGraphPlan {
        let mut risk_node = RuntimeGraphNode {
            id: "risk".to_string(),
            kind: "risk".to_string(),
            title: rule.to_string(),
            data: Map::from_iter([("rule".to_string(), Value::String(rule.to_string()))]),
        };
        for (key, value) in risk_data {
            risk_node.data.insert(key.to_string(), value);
        }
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
            risk_node,
            RuntimeGraphNode {
                id: "sell".to_string(),
                kind: "action".to_string(),
                title: "Sell".to_string(),
                data: Map::from_iter([("action".to_string(), Value::String("sell".to_string()))]),
            },
        ];
        let edges = vec![
            RuntimeGraphEdge {
                source: "trigger".to_string(),
                target: "risk".to_string(),
                branch: None,
            },
            RuntimeGraphEdge {
                source: "risk".to_string(),
                target: "sell".to_string(),
                branch: Some("true".to_string()),
            },
        ];
        crate::graph_runtime::model::build_plan(
            "bar_close".to_string(),
            BTreeMap::new(),
            BTreeMap::new(),
            Default::default(),
            nodes,
            edges,
        )
        .expect("plan")
    }

    /// #129: 보호성 위험 청산(STOP_LOSS·BREAK_EVEN·TRAILING_STOP·TIME_STOP·TIME_WINDOW_GUARD) 매도는 동시 충족한 매수보다 우선한다(take_profit 제외).
    /// 공용 대조 픽스처 F20 (BT 저장소에 바이트 동일 복사).
    #[test]
    fn f20_risk_exit_priority_fixture_matches_expected_output() {
        let fixture: Value = serde_json::from_str(include_str!(
            "../../../../../contracts/strategy/fixtures/F20-risk-exit-priority.json"
        ))
        .expect("F20 json");
        let cases = fixture["cases"].as_array().expect("cases");
        assert_eq!(cases.len(), 12);
        for case in cases {
            let id = case["id"].as_str().unwrap();
            let nodes = case["graph"]["nodes"].as_array().unwrap().iter().map(|n| RuntimeGraphNode {
                id: n["id"].as_str().unwrap().to_string(),
                kind: n["kind"].as_str().unwrap().to_string(),
                title: n["title"].as_str().unwrap().to_string(),
                data: n["data"].as_object().unwrap().clone(),
            }).collect::<Vec<_>>();
            let edges = case["graph"]["edges"].as_array().unwrap().iter().map(|e| RuntimeGraphEdge {
                source: e["source"].as_str().unwrap().to_string(),
                target: e["target"].as_str().unwrap().to_string(),
                branch: e["branch"].as_str().map(str::to_string),
            }).collect::<Vec<_>>();
            let risk_json = case["risk"].as_object().unwrap();
            let risk = RuntimeRiskSettings {
                stop_loss_pct: risk_json.get("stop_loss_pct").and_then(Value::as_f64),
                break_even_pct: risk_json.get("break_even_pct").and_then(Value::as_f64),
                trailing_stop_pct: risk_json.get("trailing_stop_pct").and_then(Value::as_f64),
                take_profit_pct: risk_json.get("take_profit_pct").and_then(Value::as_f64),
                ..RuntimeRiskSettings::default()
            };
            let plan = crate::graph_runtime::model::build_plan(
                "bar_close".to_string(), BTreeMap::new(), BTreeMap::new(), risk, nodes, edges,
            ).unwrap_or_else(|| panic!("{id}: plan"));
            let candles = case["candles"].as_array().unwrap().iter().map(|c| {
                let c = c.as_array().unwrap();
                Candle::new(c[0].as_i64().unwrap(), c[1].as_f64().unwrap(), c[2].as_f64().unwrap(),
                    c[3].as_f64().unwrap(), c[4].as_f64().unwrap(), c[5].as_f64().unwrap())
            }).collect::<Vec<_>>();
            let mut row = WatchBotStockRuntime::default();
            row.graph_state = case["graph_state"].as_object().unwrap().iter()
                .map(|(k, v)| (k.clone(), v.clone())).collect();
            let signal = evaluate_graph_plan(&plan, &row, &candles).unwrap_or_else(|e| panic!("{id}: {e}"));
            let expected = &case["expected"];
            assert_eq!(serde_json::to_value(&signal.action).unwrap(), expected["action"], "{id} action");
            assert_eq!(expected["size"], "full", "{id} expected size");
            assert!(matches!(signal.size, GraphOrderSize::Full), "{id} size");
            assert_eq!(signal.position_adjustment, expected["position_adjustment"].as_bool().unwrap(), "{id} adj");
            assert_eq!(signal.reason, expected["reason"].as_str().unwrap(), "{id} reason");
            let post: serde_json::Map<String, Value> =
                signal.post_fill_state_updates.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
            assert_eq!(Value::Object(post), expected["post_fill_state_updates"], "{id} post_fill");
        }
    }

    #[test]
    fn graph_plan_time_stop_risk_node_exits_after_max_bars() {
        let plan = risk_sell_plan("time_stop", vec![("max_bars", Value::from(3))]);
        // Five contiguous daily bars; entry stamped on the first one.
        let candles = vec![
            Candle::new(day_minute_ts(0), 100.0, 101.0, 99.0, 100.0, 100.0),
            Candle::new(day_minute_ts(1), 100.0, 101.0, 99.0, 100.0, 100.0),
            Candle::new(day_minute_ts(2), 100.0, 101.0, 99.0, 100.0, 100.0),
            Candle::new(day_minute_ts(3), 100.0, 101.0, 99.0, 100.0, 100.0),
        ];
        let mut row = WatchBotStockRuntime::default();
        row.graph_state = BTreeMap::from([
            (
                "position_state".to_string(),
                Value::String("in_position".to_string()),
            ),
            ("entry_time".to_string(), Value::from(day_minute_ts(0))),
        ]);

        // S2 (N-1 fix): max_bars=3 needs 3 completed bars *after* the entry bar
        // (entry + 3 = 4 bars) -> Sell, and the exit clears entry_time for the next position.
        let signal = evaluate_graph_plan(&plan, &row, &candles).expect("signal");
        assert!(matches!(signal.action, Action::Sell));
        assert_eq!(
            signal.post_fill_state_updates.get("entry_time"),
            Some(&Value::Null)
        );

        // Only two bars after the entry bar so far -> still holding.
        let early = evaluate_graph_plan(&plan, &row, &candles[..3]).expect("signal");
        assert!(matches!(early.action, Action::Hold));
    }

    #[test]
    fn graph_plan_take_profit_respects_exit_anchor_choice() {
        // Episode where the average entry (110) has drifted above the original first
        // entry (100) after scaling in. A 5% take-profit anchored to first_entry fires
        // at 105; anchored to avg_entry it would need 115.5. Same bar (close 106) must
        // give opposite outcomes depending on the chosen anchor.
        let build = |anchor: &str| {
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
                    id: "risk".to_string(),
                    kind: "risk".to_string(),
                    title: "Take Profit".to_string(),
                    data: Map::from_iter([
                        ("rule".to_string(), Value::String("take_profit".to_string())),
                        ("anchor".to_string(), Value::String(anchor.to_string())),
                    ]),
                },
                RuntimeGraphNode {
                    id: "sell".to_string(),
                    kind: "action".to_string(),
                    title: "Sell".to_string(),
                    data: Map::from_iter([(
                        "action".to_string(),
                        Value::String("sell".to_string()),
                    )]),
                },
            ];
            let edges = vec![
                RuntimeGraphEdge {
                    source: "trigger".to_string(),
                    target: "risk".to_string(),
                    branch: None,
                },
                RuntimeGraphEdge {
                    source: "risk".to_string(),
                    target: "sell".to_string(),
                    branch: Some("true".to_string()),
                },
            ];
            crate::graph_runtime::model::build_plan(
                "bar_close".to_string(),
                BTreeMap::new(),
                BTreeMap::new(),
                RuntimeRiskSettings {
                    take_profit_pct: Some(5.0),
                    ..RuntimeRiskSettings::default()
                },
                nodes,
                edges,
            )
            .expect("plan")
        };

        let mut row = WatchBotStockRuntime::default();
        row.graph_state = BTreeMap::from([
            (
                "position_state".to_string(),
                Value::String("in_position".to_string()),
            ),
            ("first_entry_price".to_string(), Value::from(100.0)),
            ("entry_price".to_string(), Value::from(110.0)),
        ]);
        let candles = vec![Candle::new(1, 105.0, 107.0, 104.0, 106.0, 100.0)];

        let first_entry_signal =
            evaluate_graph_plan(&build("first_entry"), &row, &candles).expect("signal");
        assert!(matches!(first_entry_signal.action, Action::Sell));

        let avg_signal = evaluate_graph_plan(&build("avg_entry"), &row, &candles).expect("signal");
        assert!(matches!(avg_signal.action, Action::Hold));
    }

    #[test]
    fn graph_plan_time_window_guard_forces_exit_outside_window() {
        let plan = risk_sell_plan(
            "time_window_guard",
            vec![
                ("after", Value::String("09:00".to_string())),
                ("before", Value::String("15:00".to_string())),
            ],
        );
        let mut row = WatchBotStockRuntime::default();
        row.graph_state = BTreeMap::from([(
            "position_state".to_string(),
            Value::String("in_position".to_string()),
        )]);

        // 15:20 KST is past the 15:00 cutoff -> force exit.
        let outside = vec![Candle::new(
            kst_hhmm_ts(15, 20),
            100.0,
            101.0,
            99.0,
            100.0,
            100.0,
        )];
        assert!(matches!(
            evaluate_graph_plan(&plan, &row, &outside)
                .expect("signal")
                .action,
            Action::Sell
        ));

        // 11:00 KST is inside the window -> keep holding.
        let inside = vec![Candle::new(
            kst_hhmm_ts(11, 0),
            100.0,
            101.0,
            99.0,
            100.0,
            100.0,
        )];
        assert!(matches!(
            evaluate_graph_plan(&plan, &row, &inside)
                .expect("signal")
                .action,
            Action::Hold
        ));
    }

    #[test]
    fn graph_plan_scale_out_emits_partial_sell_size() {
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
                id: "trading_window".to_string(),
                kind: "flow".to_string(),
                title: "Trading Window".to_string(),
                data: Map::from_iter([
                    (
                        "flow".to_string(),
                        Value::String("trading_window".to_string()),
                    ),
                    (
                        "position_states".to_string(),
                        Value::String("long".to_string()),
                    ),
                ]),
            },
            RuntimeGraphNode {
                id: "scale_out".to_string(),
                kind: "action".to_string(),
                title: "Scale Out".to_string(),
                data: Map::from_iter([
                    ("action".to_string(), Value::String("scale_out".to_string())),
                    (
                        "size_mode".to_string(),
                        Value::String("fraction".to_string()),
                    ),
                    ("size_value".to_string(), Value::from(0.3)),
                ]),
            },
        ];
        let edges = vec![
            RuntimeGraphEdge {
                source: "trigger".to_string(),
                target: "trading_window".to_string(),
                branch: None,
            },
            RuntimeGraphEdge {
                source: "trading_window".to_string(),
                target: "scale_out".to_string(),
                branch: Some("true".to_string()),
            },
        ];
        let plan = crate::graph_runtime::model::build_plan(
            "bar_close".to_string(),
            BTreeMap::new(),
            BTreeMap::new(),
            Default::default(),
            nodes,
            edges,
        )
        .expect("plan");
        let mut row = WatchBotStockRuntime::default();
        row.graph_state = BTreeMap::from([
            (
                "position_state".to_string(),
                Value::String("long".to_string()),
            ),
            ("entry_time".to_string(), Value::from(1_000_i64)),
        ]);
        let candles = vec![Candle::new(1, 100.0, 101.0, 99.0, 100.0, 100.0)];

        let signal = evaluate_graph_plan(&plan, &row, &candles).expect("signal");
        assert!(matches!(signal.action, Action::Sell));
        assert_eq!(signal.size, GraphOrderSize::Fraction(0.3));
        // A partial scale-out must NOT clear the entry timestamp (position stays open).
        assert!(signal.post_fill_state_updates.get("entry_time").is_none());
    }

    #[test]
    fn graph_plan_full_exit_takes_precedence_over_partial_scale_out() {
        // Both a partial scale_out and a full exit fire on the same bar; the full
        // exit must win so the position is actually closed.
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
                id: "trading_window".to_string(),
                kind: "flow".to_string(),
                title: "Trading Window".to_string(),
                data: Map::from_iter([
                    (
                        "flow".to_string(),
                        Value::String("trading_window".to_string()),
                    ),
                    (
                        "position_states".to_string(),
                        Value::String("long".to_string()),
                    ),
                ]),
            },
            // id "a_scale_out" sorts before "z_exit" so .first() would pick the
            // partial — precedence must still choose the Full exit.
            RuntimeGraphNode {
                id: "a_scale_out".to_string(),
                kind: "action".to_string(),
                title: "Scale Out".to_string(),
                data: Map::from_iter([
                    ("action".to_string(), Value::String("scale_out".to_string())),
                    (
                        "size_mode".to_string(),
                        Value::String("fraction".to_string()),
                    ),
                    ("size_value".to_string(), Value::from(0.5)),
                ]),
            },
            RuntimeGraphNode {
                id: "z_exit".to_string(),
                kind: "action".to_string(),
                title: "Exit".to_string(),
                data: Map::from_iter([("action".to_string(), Value::String("sell".to_string()))]),
            },
        ];
        let edges = vec![
            RuntimeGraphEdge {
                source: "trigger".to_string(),
                target: "trading_window".to_string(),
                branch: None,
            },
            RuntimeGraphEdge {
                source: "trading_window".to_string(),
                target: "a_scale_out".to_string(),
                branch: Some("true".to_string()),
            },
            RuntimeGraphEdge {
                source: "trading_window".to_string(),
                target: "z_exit".to_string(),
                branch: Some("true".to_string()),
            },
        ];
        let plan = crate::graph_runtime::model::build_plan(
            "bar_close".to_string(),
            BTreeMap::new(),
            BTreeMap::new(),
            Default::default(),
            nodes,
            edges,
        )
        .expect("plan");
        let mut row = WatchBotStockRuntime::default();
        row.graph_state = BTreeMap::from([(
            "position_state".to_string(),
            Value::String("long".to_string()),
        )]);
        let candles = vec![Candle::new(1, 100.0, 101.0, 99.0, 100.0, 100.0)];

        let signal = evaluate_graph_plan(&plan, &row, &candles).expect("signal");
        assert!(matches!(signal.action, Action::Sell));
        assert_eq!(signal.size, GraphOrderSize::Full);
    }

    #[test]
    fn graph_plan_loop_edge_propagates_state_without_repeating_orders() {
        // trigger -> trading_window(long) -> manage(set_state) -> writeA
        // writeA --loop--> writeB   (state must still propagate across the loop edge)
        // writeA --loop--> sell     (an order must NOT fire from a loop edge)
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
                id: "trading_window".to_string(),
                kind: "flow".to_string(),
                title: "Trading Window".to_string(),
                data: Map::from_iter([
                    (
                        "flow".to_string(),
                        Value::String("trading_window".to_string()),
                    ),
                    (
                        "position_states".to_string(),
                        Value::String("long".to_string()),
                    ),
                ]),
            },
            RuntimeGraphNode {
                id: "manage".to_string(),
                kind: "action".to_string(),
                title: "Manage".to_string(),
                data: Map::from_iter([(
                    "action".to_string(),
                    Value::String("set_state".to_string()),
                )]),
            },
            RuntimeGraphNode {
                id: "write_a".to_string(),
                kind: "state".to_string(),
                title: "Write A".to_string(),
                data: Map::from_iter([
                    (
                        "variable".to_string(),
                        Value::String("highest_since_entry".to_string()),
                    ),
                    (
                        "state_action".to_string(),
                        Value::String("write".to_string()),
                    ),
                    (
                        "write_expression".to_string(),
                        Value::String("max(state.highest_since_entry ?? high, high)".to_string()),
                    ),
                ]),
            },
            RuntimeGraphNode {
                id: "write_b".to_string(),
                kind: "state".to_string(),
                title: "Write B".to_string(),
                data: Map::from_iter([
                    (
                        "variable".to_string(),
                        Value::String("loop_marker".to_string()),
                    ),
                    (
                        "state_action".to_string(),
                        Value::String("write".to_string()),
                    ),
                    (
                        "write_expression".to_string(),
                        Value::String("1".to_string()),
                    ),
                ]),
            },
            RuntimeGraphNode {
                id: "sell".to_string(),
                kind: "action".to_string(),
                title: "Sell".to_string(),
                data: Map::from_iter([("action".to_string(), Value::String("sell".to_string()))]),
            },
        ];
        let edges = vec![
            RuntimeGraphEdge {
                source: "trigger".to_string(),
                target: "trading_window".to_string(),
                branch: None,
            },
            RuntimeGraphEdge {
                source: "trading_window".to_string(),
                target: "manage".to_string(),
                branch: Some("true".to_string()),
            },
            RuntimeGraphEdge {
                source: "manage".to_string(),
                target: "write_a".to_string(),
                branch: None,
            },
            RuntimeGraphEdge {
                source: "write_a".to_string(),
                target: "write_b".to_string(),
                branch: Some("loop".to_string()),
            },
            RuntimeGraphEdge {
                source: "write_a".to_string(),
                target: "sell".to_string(),
                branch: Some("loop".to_string()),
            },
        ];
        let plan = crate::graph_runtime::model::build_plan(
            "bar_close".to_string(),
            BTreeMap::new(),
            BTreeMap::new(),
            Default::default(),
            nodes,
            edges,
        )
        .expect("plan");
        let mut row = WatchBotStockRuntime::default();
        row.graph_state = BTreeMap::from([
            (
                "position_state".to_string(),
                Value::String("long".to_string()),
            ),
            ("highest_since_entry".to_string(), Value::from(100.0)),
        ]);
        let candles = vec![Candle::new(1, 115.0, 120.0, 109.0, 110.0, 100.0)];

        let signal = evaluate_graph_plan(&plan, &row, &candles).expect("signal");

        // State propagated across the loop edge ...
        assert_eq!(
            signal.immediate_state_updates.get("highest_since_entry"),
            Some(&Value::from(120.0))
        );
        assert_eq!(
            signal.immediate_state_updates.get("loop_marker"),
            Some(&Value::from(1.0))
        );
        // ... but the loop edge into `sell` must never produce an order.
        assert!(matches!(signal.action, Action::Hold));
    }

    #[test]
    fn graph_plan_state_pre_pass_is_bounded_by_cap() {
        // A self-referential counter never reaches a fixpoint, so it exercises the
        // hard iteration cap: it must increment exactly MAX_GRAPH_STATE_PASSES times
        // and then stop, instead of looping forever.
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
                id: "trading_window".to_string(),
                kind: "flow".to_string(),
                title: "Trading Window".to_string(),
                data: Map::from_iter([
                    (
                        "flow".to_string(),
                        Value::String("trading_window".to_string()),
                    ),
                    (
                        "position_states".to_string(),
                        Value::String("long".to_string()),
                    ),
                ]),
            },
            RuntimeGraphNode {
                id: "manage".to_string(),
                kind: "action".to_string(),
                title: "Manage".to_string(),
                data: Map::from_iter([(
                    "action".to_string(),
                    Value::String("set_state".to_string()),
                )]),
            },
            RuntimeGraphNode {
                id: "tick".to_string(),
                kind: "state".to_string(),
                title: "Tick".to_string(),
                data: Map::from_iter([
                    (
                        "variable".to_string(),
                        Value::String("tick_count".to_string()),
                    ),
                    (
                        "state_action".to_string(),
                        Value::String("write".to_string()),
                    ),
                    (
                        "write_expression".to_string(),
                        Value::String("(state.tick_count ?? 0) + 1".to_string()),
                    ),
                ]),
            },
        ];
        let edges = vec![
            RuntimeGraphEdge {
                source: "trigger".to_string(),
                target: "trading_window".to_string(),
                branch: None,
            },
            RuntimeGraphEdge {
                source: "trading_window".to_string(),
                target: "manage".to_string(),
                branch: Some("true".to_string()),
            },
            RuntimeGraphEdge {
                source: "manage".to_string(),
                target: "tick".to_string(),
                branch: None,
            },
        ];
        let plan = crate::graph_runtime::model::build_plan(
            "bar_close".to_string(),
            BTreeMap::new(),
            BTreeMap::new(),
            Default::default(),
            nodes,
            edges,
        )
        .expect("plan");
        let mut row = WatchBotStockRuntime::default();
        row.graph_state = BTreeMap::from([(
            "position_state".to_string(),
            Value::String("long".to_string()),
        )]);
        let candles = vec![Candle::new(1, 100.0, 101.0, 99.0, 100.0, 100.0)];

        let signal = evaluate_graph_plan(&plan, &row, &candles).expect("signal");
        assert_eq!(
            signal.immediate_state_updates.get("tick_count"),
            Some(&Value::from(MAX_GRAPH_STATE_PASSES as f64))
        );
        assert!(matches!(signal.action, Action::Hold));
    }

    fn indicator_node(
        id: &str,
        alias: &str,
        indicator_id: &str,
        output: Option<&str>,
        params: &[(&str, Value)],
    ) -> RuntimeGraphNode {
        let mut data = Map::from_iter([
            ("alias".to_string(), Value::String(alias.to_string())),
            (
                "indicator_id".to_string(),
                Value::String(indicator_id.to_string()),
            ),
        ]);
        if let Some(output) = output {
            data.insert("output".to_string(), Value::String(output.to_string()));
        }
        if !params.is_empty() {
            data.insert(
                "params".to_string(),
                Value::Object(Map::from_iter(
                    params
                        .iter()
                        .map(|(key, value)| (key.to_string(), value.clone())),
                )),
            );
        }
        RuntimeGraphNode {
            id: id.to_string(),
            kind: "indicator".to_string(),
            title: alias.to_string(),
            data,
        }
    }

    // One synthetic sequence per U36A indicator. Fixed samples come from the
    // independent LEAN 17744 Decimal translation in .sol-logs/SPLIT/u36a/.
    // HMA(7) exercises Math.Round; ZLEMA(6) has IsReady != WarmUpPeriod.
    fn u36a_indicator_reference(id: &str, period: usize, ready: usize, expected: [f64; 4]) {
        let candles: Vec<_> = (0..96).map(|i| {
            let close = 100.0 + i as f64 * 0.375
                + ((i * 7 % 13) as f64 - 6.0) * 1.25 + (i % 4) as f64 * 0.125;
            Candle::new(day_minute_ts(i), close - 0.25,
                close + 1.5 + (i % 3) as f64 * 0.25,
                close - 0.75 - (i % 5) as f64 * 0.125, close, 100.0)
        }).collect();
        let mut named = BTreeMap::from([("period".to_string(), json!(period))]);
        if id == "alma" {
            named.insert("sigma".into(), json!(6));
            named.insert("offset".into(), json!(0.58));
        }
        if id == "t3" { named.insert("volume_factor".into(), json!(0.7)); }
        let resolved = resolve_indicator(id, "value", &named).unwrap();
        assert!(resolve_indicator(id, "unknown_output", &named).is_none());
        let requirement = crate::c1_preparation::requirements::builder(id, "value", &named, 0).unwrap();
        assert_eq!(requirement.bars as usize, ready);
        assert_eq!(requirement.recursive, !matches!(id, "alma" | "hma" | "lwma" | "trima"));
        let condition = dsl::parse_condition(&format!("{} > 0", resolved.to_dsl_expr()), dsl::Logic::And).unwrap();
        let values = dsl::resolve_series(&condition.exprs[0].left, &candles);
        assert!(values[..ready - 1].iter().all(|v| v.is_nan()));
        assert!(values[ready - 1..].iter().all(|v| v.is_finite()));
        for (index, expected) in [ready - 1, 93, 94, 95].into_iter().zip(expected) {
            let actual = values[index];
            assert!((actual - expected).abs() <= 1e-9 + 1e-9 * actual.abs().max(expected.abs()),
                "{id} bar {}: {actual} != {expected}", index + 1);
        }
        // Graph and replay use the same named parameters and preserve missing.
        let params: Vec<_> = named.iter().map(|(k,v)| (k.as_str(), v.clone())).collect();
        let plan = crate::graph_runtime::model::build_plan("bar_close".into(),
            BTreeMap::new(), BTreeMap::new(), Default::default(),
            vec![indicator_node("ma", id, id, Some("value"), &params)], Vec::new()).unwrap();
        let graph = build_indicator_cache(&plan, &candles, None);
        assert_eq!(graph[id].iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
            values.iter().map(|v| v.to_bits()).collect::<Vec<_>>());
        let mut replay = build_replay_indicator_cache(&plan, &candles, None);
        assert!(replay.prefix_dependent.is_empty());
        for end in [ready - 1, ready, candles.len()] {
            let prefix = &candles[..end];
            let cache = replay.for_prefix(&plan, prefix, None);
            let direct = dsl::resolve_series(&condition.exprs[0].left, prefix);
            assert_eq!(cache[id][end - 1].to_bits(), direct[end - 1].to_bits());
        }
        let before = crate::strategy::evaluate_staged_observed(
            "SYNTH", Ok(&candles[..ready - 1]), Some(&condition), None, None, 0);
        assert!(matches!(before.action, Action::Hold));
        assert!(before.reason.contains("Insufficient"));
        let after = crate::strategy::evaluate_staged_observed(
            "SYNTH", Ok(&candles[..ready]), Some(&condition), None, None, 0);
        assert!(matches!(after.action, Action::Buy));
        if let Ok(dir) = std::env::var("MTD_U36A_OUTPUT_DIR") {
            std::fs::create_dir_all(&dir).unwrap();
            let values: Vec<_> = values.into_iter().map(|v| v.is_finite().then_some(v)).collect();
            std::fs::write(std::path::Path::new(&dir).join(format!("{id}.json")),
                serde_json::to_vec_pretty(&values).unwrap()).unwrap();
        }
    }

    #[test]
    fn u36a_indicator_alma() { u36a_indicator_reference("alma", 51, 51,
        [111.02381922333198, 127.13703976934505, 127.51743288996684, 127.88190396053506]); }
    #[test]
    fn u36a_indicator_dema() { u36a_indicator_reference("dema", 20, 39,
        [116.01294062211048, 134.04179075555345, 135.02041685883853, 134.57869884489423]); }
    #[test]
    fn u36a_indicator_frama() { u36a_indicator_reference("frama", 16, 16,
        [100.125, 125.57307037592666, 126.06578463727145, 126.21136710335529]); }
    #[test]
    fn u36a_indicator_hma() { u36a_indicator_reference("hma", 7, 9,
        [103.75119047619047, 130.81875, 132.13690476190476, 132.82291666666666]); }
    #[test]
    fn u36a_indicator_kama() { u36a_indicator_reference("kama", 10, 11,
        [109.61366853642859, 120.30734716947558, 120.65650381816984, 120.78222756532398]); }
    #[test]
    fn u36a_indicator_lwma() { u36a_indicator_reference("lwma", 20, 20,
        [104.36309523809524, 132.2202380952381, 132.83928571428572, 132.77380952380952]); }
    #[test]
    fn u36a_indicator_t3() { u36a_indicator_reference("t3", 10, 55,
        [119.42974820760247, 133.9751757554135, 134.15249790750195, 134.2393425996062]); }
    #[test]
    fn u36a_indicator_tema() { u36a_indicator_reference("tema", 20, 58,
        [121.01756516349045, 133.46303200964505, 134.7805478164606, 134.02084601180047]); }
    #[test]
    fn u36a_indicator_trima() { u36a_indicator_reference("trima", 20, 20,
        [103.88636363636364, 131.5, 131.90681818181818, 132.3181818181818]); }
    #[test]
    fn u36a_indicator_vidya() { u36a_indicator_reference("vidya", 14, 15,
        [97.65249457700651, 109.80130513464735, 110.073107253325, 110.08779026426073]); }
    #[test]
    fn u36a_indicator_wma() { u36a_indicator_reference("wma", 14, 14,
        [102.07142857142857, 129.8524113476099, 130.43438196563775, 130.4747832538065]); }
    #[test]
    fn u36a_indicator_zlema() { u36a_indicator_reference("zlema", 6, 8,
        [103.375, 131.68667129530346, 134.13333663950246, 133.88095474250176]); }

    /// Deterministic zig-zag intraday candles (same UTC/KST day) with enough
    /// texture to exercise warmups, pivots and higher-timeframe grouping.
    fn varied_candles(n: usize) -> Vec<Candle> {
        (0..n)
            .map(|i| {
                let base =
                    100.0 + ((i % 3) as f64) * 4.0 - ((i % 7) as f64) * 2.0 + (i as f64) * 0.1;
                Candle::new(
                    86_400 * 1000 + (i as i64) * 60,
                    base - 1.0,
                    base + 2.0,
                    base - 3.0,
                    base,
                    100.0 + ((i % 5) as f64) * 10.0,
                )
            })
            .collect()
    }

    /// Identity proof for the replay precompute (graph preview O(N²) → O(N)):
    /// for EVERY prefix length, the replay cache must be bitwise identical to the
    /// per-prefix `build_indicator_cache` (the pre-optimization behaviour) at all
    /// indices inside the prefix — including NaN warmup bits — across the
    /// prefix-stable whitelist (sma/ema/rsi/macd/stoch/bbands/higher_tf/price)
    /// AND the prefix-dependent divergence fallback.
    #[test]
    fn replay_indicator_cache_matches_per_prefix_computation_bitwise() {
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
            indicator_node("n_sma", "sma5", "sma", None, &[("period", json!(5))]),
            indicator_node("n_ema", "ema5", "ema", None, &[("period", json!(5))]),
            indicator_node("n_rsi", "rsi5", "rsi", None, &[("period", json!(5))]),
            indicator_node(
                "n_macd",
                "macd_sig",
                "macd",
                Some("signal"),
                &[
                    ("fast_period", json!(3)),
                    ("slow_period", json!(6)),
                    ("signal_period", json!(3)),
                ],
            ),
            indicator_node(
                "n_stoch",
                "stk",
                "stochastic",
                Some("k"),
                &[("k_period", json!(5)), ("d_period", json!(3))],
            ),
            indicator_node(
                "n_bb",
                "bbu",
                "bb_upper",
                None,
                &[("period", json!(5)), ("std", json!(2.0))],
            ),
            indicator_node(
                "n_htf",
                "htf",
                "higher_tf_ema",
                None,
                &[("group_bars", json!(2)), ("period", json!(3))],
            ),
            indicator_node("n_px", "pxc", "price_source", Some("close"), &[]),
            // Prefix-dependent (pivot confirmation looks at series length): must be
            // classified into the per-prefix fallback, not precomputed.
            indicator_node(
                "n_div",
                "div_bull",
                "rsi_divergence_bull",
                None,
                &[
                    ("a_period", json!(3)),
                    ("b_span", json!(1)),
                    ("c_lookback", json!(8)),
                ],
            ),
        ];
        let plan = crate::graph_runtime::model::build_plan(
            "bar_close".to_string(),
            BTreeMap::new(),
            BTreeMap::new(),
            Default::default(),
            nodes,
            Vec::new(),
        )
        .expect("plan");
        let candles = varied_candles(40);

        let mut replay_cache = build_replay_indicator_cache(&plan, &candles, None);
        for prefix_len in 1..=candles.len() {
            let prefix = &candles[..prefix_len];
            let reference = build_indicator_cache(&plan, prefix, None);
            let fast = replay_cache.for_prefix(&plan, prefix, None);
            assert_eq!(
                fast.len(),
                reference.len(),
                "alias sets must match at prefix {prefix_len}"
            );
            for (alias, expected) in &reference {
                let got = fast
                    .get(alias)
                    .unwrap_or_else(|| panic!("missing alias {alias}"));
                assert!(got.len() >= expected.len());
                for i in 0..expected.len() {
                    assert_eq!(
                        got[i].to_bits(),
                        expected[i].to_bits(),
                        "alias {alias} bar {i} prefix {prefix_len}: replay cache diverged from per-prefix computation"
                    );
                }
            }
        }

        // The divergence node must be classified into the per-prefix fallback, not
        // the precompute set.
        assert_eq!(replay_cache.prefix_dependent, vec!["n_div".to_string()]);
    }

    #[test]
    fn all_g4_runtime_series_are_prefix_stable_bitwise() {
        let cases: &[(&str, &[f64])] = &[
            ("vwap", &[14.0]),
            ("std", &[20.0]),
            ("variance", &[20.0]),
            ("disparity", &[20.0]),
            ("apo", &[12.0, 26.0]),
            ("midpoint", &[14.0]),
            ("cci", &[20.0]),
            ("williams_r", &[14.0]),
            ("midprice", &[14.0]),
            ("aroon", &[25.0, 25.0]),
            ("aroon_up", &[25.0]),
            ("aroon_down", &[25.0]),
            ("donchian_upper", &[20.0]),
            ("donchian_lower", &[20.0]),
            ("keltner_upper", &[20.0, 2.0]),
            ("keltner_middle", &[20.0, 2.0]),
            ("keltner_lower", &[20.0, 2.0]),
            ("accbands_upper", &[20.0, 4.0]),
            ("accbands_middle", &[20.0, 4.0]),
            ("accbands_lower", &[20.0, 4.0]),
            ("vortex_plus", &[14.0]),
            ("vortex_minus", &[14.0]),
            ("pivot_high", &[5.0, 5.0]),
            ("pivot_low", &[5.0, 5.0]),
            ("obv", &[]),
            ("vwma", &[20.0]),
            ("eom", &[14.0, 10_000.0]),
            ("rvi", &[10.0]),
            ("ichimoku_tenkan", &[9.0, 26.0, 52.0]),
            ("ichimoku_kijun", &[9.0, 26.0, 52.0]),
            ("ichimoku_senkou_a", &[9.0, 26.0, 52.0]),
            ("ichimoku_senkou_b", &[9.0, 26.0, 52.0]),
            ("ichimoku_chikou", &[9.0, 26.0, 52.0]),
            ("augen", &[3.0]),
            ("volatility_ind", &[10.0]),
            ("consecutive_up", &[]),
            ("consecutive_down", &[]),
        ];
        let candles = varied_candles(70);

        for (name, params) in cases {
            assert!(
                dsl_indicator_prefix_stable(name),
                "{name} missing from whitelist"
            );
            let operand = Operand::Indicator {
                name: (*name).to_string(),
                params: params.to_vec(),
            };
            let full = dsl::resolve_series(&operand, &candles);
            for prefix_len in 1..=candles.len() {
                let prefix = dsl::resolve_series(&operand, &candles[..prefix_len]);
                assert_eq!(
                    full[prefix_len - 1].to_bits(),
                    prefix[prefix_len - 1].to_bits(),
                    "{name} differs at prefix {prefix_len}"
                );
            }
        }
    }

    /// No divergence value may depend on a later bar: a pivot low at bar 5 is only
    /// *confirmed* by bar 6, so bar 5's flag must be the same whether or not bar 6
    /// exists. (The daily rsi/stochastic loops used to search pivots up to `i`, so the
    /// full-range series confirmed pivot 5 with the future bar and flipped the flag to
    /// 1.0 while the prefix said 0.0; all three divergence kinds now stop at
    /// `i - pivot_span`.) `dsl_indicator_prefix_stable` still lists the family as
    /// prefix-dependent: that second guard stays.
    #[test]
    fn divergence_indicator_never_reads_a_later_bar() {
        // closes 10,8,9,7,9,6,9 → pivot lows at 1(8), 3(7), 5(6).
        let closes = [10.0, 8.0, 9.0, 7.0, 9.0, 6.0, 9.0];
        let candles: Vec<Candle> = closes
            .iter()
            .enumerate()
            .map(|(i, close)| Candle::new(i as i64 + 1, *close, *close, *close, *close, 100.0))
            .collect();
        for (name, params) in [
            ("rsi_divergence_bull", vec![2.0, 1.0, 4.0]),
            ("stochastic_divergence_bull", vec![2.0, 1.0, 1.0, 4.0]),
        ] {
            let op = Operand::Indicator { name: name.to_string(), params };
            let full = dsl::resolve_series(&op, &candles);
            for prefix_len in 1..=candles.len() {
                let prefix = dsl::resolve_series(&op, &candles[..prefix_len]);
                assert_eq!(
                    full[prefix_len - 1].to_bits(),
                    prefix[prefix_len - 1].to_bits(),
                    "{name} bar {} reads a later bar",
                    prefix_len - 1
                );
            }
            // bar 5 sees only pivot 3 in its confirmed window → fewer than two pivots → 0.0
            assert_eq!(full[5].to_bits(), 0.0_f64.to_bits(), "{name}");
        }
    }

#[test]
    fn n7f_graph_fresh_baseline() {
        let builder = serde_json::json!({"algorithm":{"graph":{
            "entryTrigger":"bar_close",
            "nodes":[
                {"id":"trigger","kind":"trigger","data":{"trigger":"bar_close"}},
                {"id":"buy","kind":"action","title":"fixture-entry","data":{"action":"buy"}}
            ],
            "edges":[{"source":"trigger","target":"buy"}]
        }}});
        let plan =
            crate::graph_runtime::model::build_plan_from_builder_state(&builder, &BTreeMap::new())
                .unwrap()
                .unwrap();
        let candles = vec![
            crate::candle::Candle::new(1788483600, 100.0, 101.0, 99.0, 100.0, 10.0),
            crate::candle::Candle::new(1788483660, 100.0, 101.0, 99.0, 100.0, 10.0),
        ];
        let signal = crate::graph_runtime::interpreter::evaluate_graph_plan(
            &plan,
            &WatchBotStockRuntime::default(),
            &candles,
        )
        .unwrap();
        assert_eq!(usize::from(matches!(signal.action, crate::strategy::Action::Buy)), 1);
    }

use chrono::TimeZone;
    fn six_entrypoint_builder_state() -> serde_json::Value {
        let definitions = [
            (
                "on_bar",
                "bar_close",
                "z_bar_action",
                "periodic-bar-close",
                "buy",
            ),
            (
                "on_open",
                "session_open",
                "a_open_action",
                "periodic-session-open",
                "buy",
            ),
            (
                "on_close",
                "session_close",
                "b_close_action",
                "periodic-session-close",
                "buy",
            ),
            (
                "on_quote",
                "quote_tick",
                "event_quote_action",
                "event-quote-tick",
                "buy",
            ),
            (
                "on_fill",
                "order_fill",
                "event_fill_action",
                "event-order-fill",
                "sell",
            ),
            (
                "on_flat",
                "position_closed",
                "event_flat_action",
                "event-position-closed",
                "buy",
            ),
        ];
        let entrypoints = definitions
			.iter()
			.map(|(trigger_id, trigger, _, _, _)| {
				serde_json::json!({"id": trigger_id, "trigger": trigger})
			})
			.collect::<Vec<_>>();
        let nodes = definitions
            .iter()
            .flat_map(|(trigger_id, trigger, action_id, title, action)| {
                [
                    serde_json::json!({
                        "id": trigger_id, "kind": "trigger", "title": trigger,
                        "data": {"trigger": trigger}
                    }),
                    serde_json::json!({
                        "id": action_id, "kind": "action", "title": title,
                        "data": {"action": action}
                    }),
                ]
            })
            .collect::<Vec<_>>();
        let edges = definitions
			.iter()
			.map(|(trigger_id, _, action_id, _, _)| {
				serde_json::json!({"source": trigger_id, "target": action_id})
			})
			.collect::<Vec<_>>();
        serde_json::json!({
            "algorithm": {"graph": {
                "entryTrigger": "bar_close",
                "entrypoints": entrypoints,
                "nodes": nodes,
                "edges": edges
            }}
        })
    }
    fn kst_bar(hour: u32, minute: u32) -> Candle {
        let kst = chrono::FixedOffset::east_opt(9 * 3600).expect("KST offset");
        let ts = kst
            .with_ymd_and_hms(2026, 9, 3, hour, minute, 0)
            .single()
            .expect("valid KST bar")
            .timestamp();
        Candle::new(ts, 100.0, 101.0, 99.0, 100.0, 10.0)
    }
    fn j_session_context(
        evaluation_at: i64,
    ) -> crate::session_evaluation::SessionEvaluationContext {
        let definition = crate::session_evaluation::SessionContracts::load()
            .unwrap()
            .session("J")
            .unwrap()
            .clone();
        let trading_date = definition.trading_date(evaluation_at).unwrap();
        crate::session_evaluation::SessionEvaluationContext::injected(
            definition,
            trading_date,
            crate::session_evaluation::SessionCalendarState::KnownOpen { axes: vec![] },
            evaluation_at,
            kst_bar(8, 0).ts,
            Some(crate::session_evaluation::BoundaryEvidence {
                axis: "krx".to_string(),
                completed_at: evaluation_at,
                available_at: evaluation_at,
                source: "fixture_1m".to_string(),
            }),
        )
        .scoped("fixture-job", "005930")
    }
    fn assert_signal(
        signal: crate::graph_runtime::interpreter::RuntimeGraphSignal,
        action: Action,
        title: &str,
    ) {
        assert_eq!(
            std::mem::discriminant(&signal.action),
            std::mem::discriminant(&action),
            "{}",
            signal.reason
        );
        assert!(signal.reason.contains(title), "{}", signal.reason);
    }
#[test]
    fn six_entrypoint_graph_keeps_periodic_dispatch() {
        let builder_state = six_entrypoint_builder_state();
        let plan =
            crate::graph_runtime::model::build_plan_from_builder_state(&builder_state, &std::collections::BTreeMap::new())
                .expect("six-entrypoint builder graph is valid")
                .expect("graph plan");
        let triggers = plan
            .entrypoints
            .iter()
            .map(|entrypoint| entrypoint.trigger.as_str())
            .collect::<std::collections::BTreeSet<_>>();
        assert_eq!(
            triggers,
            std::collections::BTreeSet::from([
                "bar_close",
                "order_fill",
                "position_closed",
                "quote_tick",
                "session_close",
                "session_open",
            ])
        );

        let row = WatchBotStockRuntime::default();
        for (candles, title) in [
            (vec![kst_bar(10, 0), kst_bar(10, 5)], "periodic-bar-close"),
            (vec![kst_bar(8, 55), kst_bar(9, 0)], "periodic-session-open"),
            (
                vec![kst_bar(15, 25), kst_bar(15, 30)],
                "periodic-session-close",
            ),
        ] {
            let context = j_session_context(candles.last().unwrap().ts);
            assert_signal(
                evaluate_graph_plan_with_session_context(
                    &plan,
                    &row,
                    &candles,
                    None,
                    &std::collections::BTreeMap::new(),
                    &context,
                )
                .expect("periodic dispatch"),
                Action::Buy,
                title,
            );
        }


    }

    #[test]
    fn uncover_d1_missing_named_indicator_never_uses_primary_prices() {
        let yaml="metadata:\n  name: missing comparison\nstrategy:\n  id: missing_compare\n  indicators:\n    - id: sma\n      alias: foreign\n      params: {period: 2}\n  entry:\n    conditions:\n      - indicator: foreign\n        operator: greater_than\n        value: 50\n        series_target: kospi\n        series_timeframe: 1d\n";
        let strategy=crate::parser::parse_yaml_str(yaml).unwrap();
        let plan=crate::graph_runtime::model::build_plan_from_strategy(&strategy,&BTreeMap::new()).unwrap().unwrap();
        let primary=closes(&[(10,1000.),(20,2000.)]);
        let row=WatchBotStockRuntime{graph_state:BTreeMap::from([("position_state".into(),json!("flat"))]),..Default::default()};
        let signal=evaluate_graph_plan(&plan,&row,&primary).unwrap();
        assert!(matches!(signal.action,Action::Hold));
        assert!(signal.reason.contains("kospi@1d") && signal.reason.contains("자료 없음"));
        let indicator=plan.nodes.values().find(|n|n.kind=="indicator" && n.data.get("indicator_id")==Some(&json!("sma")) && node_series_ref(n,"1d")==RuntimeSeriesRef::new("kospi","1d")).unwrap();
        assert!(indicator_node_series(indicator,&plan.params,&primary,None).unwrap().1.iter().all(|v|v.is_nan()));
        let mut context=RuntimeSeriesContext{base_timeframe:"1d".into(),..Default::default()};
        context.series.insert(RuntimeSeriesRef::new("kospi","1d"),closes(&[(10,10.),(20,20.)]));
        assert!(matches!(evaluate_graph_plan_with_context(&plan,&row,&primary,Some(&context),&BTreeMap::new()).unwrap().action,Action::Hold));
        context.series.insert(RuntimeSeriesRef::new("kospi","1d"),closes(&[(10,100.),(20,200.)]));
        assert!(matches!(evaluate_graph_plan_with_context(&plan,&row,&primary,Some(&context),&BTreeMap::new()).unwrap().action,Action::Buy));
    }

    #[test]
    fn uncover_d1_missing_price_operand_and_wrong_self_timeframe_are_unavailable() {
        let mut plan=sample_plan();
        plan.nodes.get_mut("gate").unwrap().data=serde_json::from_value(json!({
            "mode":"condition","left_type":"price","left_price_field":"close",
            "left_series_target":"kospi","left_series_timeframe":"1d",
            "operator":"greater_than","right_type":"value","right_value":50
        })).unwrap();
        let primary=closes(&[(10,1000.),(20,2000.)]);
        let row=WatchBotStockRuntime::default();
        let result=evaluate_graph_plan(&plan,&row,&primary).unwrap();
        assert!(matches!(result.action,Action::Hold));
        assert!(result.reason.contains("kospi@1d"));
        let mut context=RuntimeSeriesContext{base_timeframe:"1m".into(),..Default::default()};
        let node=plan.nodes.get_mut("gate").unwrap();
        node.data.insert("left_series_target".into(),json!("self"));
        assert!(matches!(evaluate_graph_plan_with_context(&plan,&row,&primary,Some(&context),&BTreeMap::new()).unwrap().action,Action::Hold));
        plan.nodes.get_mut("gate").unwrap().data.insert("left_series_timeframe".into(),json!("context"));
        assert!(matches!(evaluate_graph_plan_with_context(&plan,&row,&primary,Some(&context),&BTreeMap::new()).unwrap().action,Action::Buy));
        context.series.insert(RuntimeSeriesRef::new("self","1d"),closes(&[(10,1.),(20,2.)]));
        plan.nodes.get_mut("gate").unwrap().data.insert("left_series_timeframe".into(),json!("1d"));
        assert!(matches!(evaluate_graph_plan_with_context(&plan,&row,&primary,Some(&context),&BTreeMap::new()).unwrap().action,Action::Hold));
    }


    #[test]
    fn us_session_state_rescopes_opening_range_aliases_only() {
        use chrono::TimeZone;
        let et = |day: u32, h: u32, m: u32| {
            chrono_tz::America::New_York.with_ymd_and_hms(2024, 7, day, h, m, 0).unwrap().timestamp()
        };
        // 04:00..09:25 premarket (high 500+i), then 09:30.. regular (high 100+i).
        let mut candles: Vec<Candle> = (0..66)
            .map(|i| Candle::new(et(1, 4, 0) + 300 * i, 1.0, 500.0 + i as f64, 400.0, 1.0, 1.0))
            .collect();
        candles.extend((0..6).map(|i| {
            Candle::new(et(1, 9, 30) + 300 * i, 1.0, 100.0 + i as f64, 90.0 + i as f64, 1.0, 1.0)
        }));
        let plan = crate::graph_runtime::model::build_plan("bar_close".into(),
            BTreeMap::new(), BTreeMap::new(), Default::default(),
            vec![
                indicator_node("n1", "orb", "opening_range", Some("high"), &[("opening_bars", json!(3))]),
                indicator_node("n2", "sma3", "sma", Some("value"), &[("period", json!(3))]),
            ], Vec::new()).unwrap();
        let base = build_indicator_cache(&plan, &candles, None);
        // The session-blind cache groups by KST date and folds premarket into the range.
        assert_eq!(base["orb"][2], 502.0);
        let us = |session: &str| BTreeMap::from([
            ("__n2_session_timezone".to_string(), json!("America/New_York")),
            ("__n2_market_session".to_string(), json!(session)),
        ]);
        let replaced = session_opening_range_cache(&plan, &candles, None, &us("regular"), &base).unwrap();
        assert!(replaced["orb"][..68].iter().all(|v| v.is_nan()));
        assert_eq!(replaced["orb"][68], 102.0);
        assert_eq!(replaced["orb"][71], 102.0);
        // Other aliases are carried over untouched.
        assert_eq!(replaced["sma3"][10].to_bits(), base["sma3"][10].to_bits());
        let premarket = session_opening_range_cache(&plan, &candles, None, &us("premarket"), &base).unwrap();
        assert_eq!(premarket["orb"][2], 502.0);
        assert!(premarket["orb"][66].is_nan());
        // Non-US selections and date bars keep the plain cache.
        let kr = BTreeMap::from([
            ("__n2_session_timezone".to_string(), json!("Asia/Seoul")),
            ("__n2_market_session".to_string(), json!("J")),
        ]);
        assert!(session_opening_range_cache(&plan, &candles, None, &kr, &base).is_none());
        let mut date_bars = us("regular");
        date_bars.insert("__historical_date_bars".into(), json!(true));
        assert!(session_opening_range_cache(&plan, &candles, None, &date_bars, &base).is_none());
        assert!(session_opening_range_cache(&plan, &candles, None, &BTreeMap::new(), &base).is_none());
    }

    fn guard_plan(output: &str, action: &str, extra: Vec<RuntimeGraphNode>, expr: &str) -> RuntimeGraphPlan {
        let mut nodes = vec![
            RuntimeGraphNode {
                id: "trigger".to_string(),
                kind: "trigger".to_string(),
                title: "bar_close".to_string(),
                data: Map::from_iter([("trigger".to_string(), Value::String("bar_close".to_string()))]),
            },
            indicator_node(
                "n_guard",
                "guard",
                "time_window_guard",
                Some(output),
                &[
                    ("allow_entry_after_hhmm", json!(930)),
                    ("allow_entry_before_hhmm", json!(1530)),
                    ("force_exit_at_hhmm", json!(1550)),
                    ("allow_overnight", json!(0)),
                ],
            ),
            RuntimeGraphNode {
                id: "cond".to_string(),
                kind: "condition".to_string(),
                title: "cond".to_string(),
                data: Map::from_iter([
                    ("mode".to_string(), Value::String("expression".to_string())),
                    ("expression".to_string(), Value::String(expr.to_string())),
                ]),
            },
            RuntimeGraphNode {
                id: "act".to_string(),
                kind: "action".to_string(),
                title: action.to_string(),
                data: Map::from_iter([("action".to_string(), Value::String(action.to_string()))]),
            },
        ];
        nodes.extend(extra);
        let edge = |s: &str, t: &str, b: Option<&str>| RuntimeGraphEdge {
            source: s.to_string(),
            target: t.to_string(),
            branch: b.map(str::to_string),
        };
        crate::graph_runtime::model::build_plan(
            "bar_close".to_string(),
            BTreeMap::new(),
            BTreeMap::new(),
            Default::default(),
            nodes,
            vec![edge("trigger", "cond", None), edge("cond", "act", Some("true"))],
        )
        .expect("plan")
    }

    fn et_row(zone: Option<&str>) -> WatchBotStockRuntime {
        let mut row = WatchBotStockRuntime::default();
        row.graph_state = BTreeMap::from([("position_state".to_string(), json!("in_position"))]);
        if let Some(zone) = zone {
            row.graph_state.insert("__n2_session_timezone".to_string(), json!(zone));
            row.graph_state.insert("__n2_market_session".to_string(), json!("regular"));
        }
        row
    }

    fn guard_signals(zone: Option<&str>) -> (Action, Action, Action) {
        let utc = |h: u32, m: u32| {
            chrono::NaiveDate::from_ymd_opt(2026, 1, 15).unwrap().and_hms_opt(h, m, 0).unwrap().and_utc().timestamp()
        };
        let candle = |t: i64| vec![Candle::new(t, 100.0, 101.0, 99.0, 100.0, 100.0)];
        let buy = guard_plan("value", "buy", Vec::new(), "guard >= 1");
        let sell = guard_plan("force_exit", "sell", Vec::new(), "guard >= 1");
        let row = et_row(zone);
        // 14:30 UTC = 09:30 EST = 23:30 KST; 20:55 UTC = 15:55 EST = 05:55 KST.
        let open_buy = evaluate_graph_plan(&buy, &row, &candle(utc(14, 30))).unwrap().action;
        let late_sell = evaluate_graph_plan(&sell, &row, &candle(utc(20, 55))).unwrap().action;
        let early_sell = evaluate_graph_plan(&sell, &row, &candle(utc(14, 30))).unwrap().action;
        (open_buy, late_sell, early_sell)
    }

    #[test]
    fn time_window_guard_indicator_uses_us_market_zone_in_graph_evaluation() {
        let (open_buy, late_sell, early_sell) = guard_signals(Some("America/New_York"));
        assert!(matches!(open_buy, Action::Buy), "09:30 EST must pass allow_entry(930..1530)");
        assert!(matches!(late_sell, Action::Sell), "15:55 EST must trip force_exit(1550)");
        assert!(matches!(early_sell, Action::Hold), "09:30 EST must not force exit");
        // Without a market zone the same instants are read as KST (23:30 / 05:55).
        let (open_buy, late_sell, _) = guard_signals(None);
        assert!(matches!(open_buy, Action::Hold));
        assert!(matches!(late_sell, Action::Hold));
    }

    #[test]
    fn time_window_guard_and_opening_range_both_follow_us_session() {
        use chrono::TimeZone;
        let et = |h: u32, m: u32| chrono_tz::America::New_York.with_ymd_and_hms(2024, 7, 1, h, m, 0).unwrap().timestamp();
        let mut candles: Vec<Candle> = (0..66)
            .map(|i| Candle::new(et(4, 0) + 300 * i, 1.0, 500.0 + i as f64, 400.0, 1.0, 1.0))
            .collect();
        candles.extend((0..6).map(|i| Candle::new(et(9, 30) + 300 * i, 1.0, 100.0 + i as f64, 90.0, 1.0, 1.0)));
        let plan = crate::graph_runtime::model::build_plan(
            "bar_close".into(),
            BTreeMap::new(),
            BTreeMap::new(),
            Default::default(),
            vec![
                indicator_node("n1", "orb", "opening_range", Some("high"), &[("opening_bars", json!(3))]),
                indicator_node(
                    "n2",
                    "guard",
                    "time_window_guard",
                    Some("allow_entry"),
                    &[("allow_entry_after_hhmm", json!(930)), ("allow_entry_before_hhmm", json!(1530))],
                ),
            ],
            Vec::new(),
        )
        .unwrap();
        let base = build_indicator_cache(&plan, &candles, None);
        // Session-blind (KST) cache: 04:00 ET premarket bars land at 17:00 KST -> 0.
        assert_eq!(base["guard"][0], 0.0);
        let state = BTreeMap::from([
            ("__n2_session_timezone".to_string(), json!("America/New_York")),
            ("__n2_market_session".to_string(), json!("regular")),
        ]);
        let opening = session_opening_range_cache(&plan, &candles, None, &state, &base).unwrap();
        let guarded = session_time_window_guard_cache(&plan, &candles, None, &state, &opening).unwrap();
        // Chained: opening range stays session-scoped AND the guard is ET-based.
        assert_eq!(guarded["orb"][68], 102.0);
        assert_eq!(guarded["guard"][0], 0.0); // 04:00 ET < 09:30
        assert_eq!(guarded["guard"][66], 1.0); // 09:30 ET
        // KST / unknown zone / date bars keep the default cache untouched.
        let kr = BTreeMap::from([("__n2_session_timezone".to_string(), json!("Asia/Seoul"))]);
        assert!(session_time_window_guard_cache(&plan, &candles, None, &kr, &base).is_none());
        assert!(session_time_window_guard_cache(&plan, &candles, None, &BTreeMap::new(), &base).is_none());
        let mut date_bars = state.clone();
        date_bars.insert("__historical_date_bars".into(), json!(true));
        assert!(session_time_window_guard_cache(&plan, &candles, None, &date_bars, &base).is_none());
    }

    fn operand_condition(
        left_type: &str,
        left_key: &str,
        left_value: &str,
        operator: &str,
        right_value: f64,
    ) -> Map<String, Value> {
        Map::from_iter([
            ("mode".into(), Value::String("condition".into())),
            ("left_type".into(), Value::String(left_type.into())),
            (left_key.into(), Value::String(left_value.into())),
            ("operator".into(), Value::String(operator.into())),
            ("right_type".into(), Value::String("value".into())),
            ("right_value".into(), Value::from(right_value)),
        ])
    }

    fn indicator_condition(alias: &str, operator: &str, right_value: f64) -> Map<String, Value> {
        operand_condition(
            "indicator",
            "left_indicator_alias",
            alias,
            operator,
            right_value,
        )
    }

    fn price_condition(operator: &str, right_value: f64) -> Map<String, Value> {
        operand_condition("price", "left_price_field", "close", operator, right_value)
    }

    fn branch_condition_plan(condition: Map<String, Value>, include_sma: bool) -> RuntimeGraphPlan {
        let mut nodes = vec![
            RuntimeGraphNode {
                id: "trigger".into(),
                kind: "trigger".into(),
                title: "bar_close".into(),
                data: Map::from_iter([("trigger".into(), Value::String("bar_close".into()))]),
            },
            RuntimeGraphNode {
                id: "cond".into(),
                kind: "condition".into(),
                title: "cond".into(),
                data: condition,
            },
            RuntimeGraphNode {
                id: "buy".into(),
                kind: "action".into(),
                title: "buy".into(),
                data: Map::from_iter([("action".into(), Value::String("buy".into()))]),
            },
            RuntimeGraphNode {
                id: "sell".into(),
                kind: "action".into(),
                title: "sell".into(),
                data: Map::from_iter([("action".into(), Value::String("sell".into()))]),
            },
        ];
        if include_sma {
            nodes.push(indicator_node(
                "n_sma",
                "sma5",
                "sma",
                Some("value"),
                &[("period", json!(5))],
            ));
        }
        let edges = vec![
            RuntimeGraphEdge { source: "trigger".into(), target: "cond".into(), branch: None },
            RuntimeGraphEdge {
                source: "cond".into(),
                target: "buy".into(),
                branch: Some("true".into()),
            },
            RuntimeGraphEdge {
                source: "cond".into(),
                target: "sell".into(),
                branch: Some("false".into()),
            },
        ];
        build_plan(
            "bar_close".into(),
            BTreeMap::new(),
            BTreeMap::new(),
            Default::default(),
            nodes,
            edges,
        )
        .expect("plan")
    }

    fn logic_group_branch_plan(
        logic: &str,
        condition: Map<String, Value>,
        include_sma: bool,
    ) -> RuntimeGraphPlan {
        let mut nodes = vec![
            RuntimeGraphNode {
                id: "trigger".into(),
                kind: "trigger".into(),
                title: "bar_close".into(),
                data: Map::from_iter([("trigger".into(), Value::String("bar_close".into()))]),
            },
            RuntimeGraphNode {
                id: "child".into(),
                kind: "condition".into(),
                title: "child".into(),
                data: condition,
            },
            RuntimeGraphNode {
                id: "group".into(),
                kind: "condition".into(),
                title: "group".into(),
                data: Map::from_iter([
                    ("mode".into(), Value::String("logic_group".into())),
                    ("logic".into(), Value::String(logic.into())),
                ]),
            },
            RuntimeGraphNode {
                id: "buy".into(),
                kind: "action".into(),
                title: "buy".into(),
                data: Map::from_iter([("action".into(), Value::String("buy".into()))]),
            },
            RuntimeGraphNode {
                id: "sell".into(),
                kind: "action".into(),
                title: "sell".into(),
                data: Map::from_iter([("action".into(), Value::String("sell".into()))]),
            },
        ];
        if include_sma {
            nodes.push(indicator_node(
                "n_sma",
                "sma5",
                "sma",
                Some("value"),
                &[("period", json!(5))],
            ));
        }
        let edges = vec![
            RuntimeGraphEdge { source: "trigger".into(), target: "child".into(), branch: None },
            RuntimeGraphEdge { source: "child".into(), target: "group".into(), branch: None },
            RuntimeGraphEdge {
                source: "group".into(),
                target: "buy".into(),
                branch: Some("true".into()),
            },
            RuntimeGraphEdge {
                source: "group".into(),
                target: "sell".into(),
                branch: Some("false".into()),
            },
        ];
        build_plan(
            "bar_close".into(),
            BTreeMap::new(),
            BTreeMap::new(),
            Default::default(),
            nodes,
            edges,
        )
        .expect("plan")
    }

    #[test]
    fn unknown_three_valued_condition_does_not_fire_false_branch() {
        let row = WatchBotStockRuntime::default();
        let one_candle = vec![Candle::new(1, 50.0, 50.0, 50.0, 50.0, 1.0)];
        let unknown = branch_condition_plan(indicator_condition("sma5", "greater_than", 0.0), true);
        let signal =
            evaluate_graph_plan_with_context(&unknown, &row, &one_candle, None, &BTreeMap::new())
                .unwrap();
        assert!(
            matches!(signal.action, Action::Hold),
            "Unknown must not fire either branch: {:?}",
            signal.action
        );
        let confirmed_false =
            branch_condition_plan(price_condition("greater_than", 100.0), false);
        let signal = evaluate_graph_plan_with_context(
            &confirmed_false,
            &row,
            &one_candle,
            None,
            &BTreeMap::new(),
        )
        .unwrap();
        assert!(
            matches!(signal.action, Action::Sell),
            "confirmed false must fire false branch: {:?}",
            signal.action
        );
        let confirmed_true = branch_condition_plan(price_condition("greater_than", 10.0), false);
        let signal = evaluate_graph_plan_with_context(
            &confirmed_true,
            &row,
            &one_candle,
            None,
            &BTreeMap::new(),
        )
        .unwrap();
        assert!(
            matches!(signal.action, Action::Buy),
            "confirmed true must fire true branch: {:?}",
            signal.action
        );
    }

    #[test]
    fn unknown_logic_group_does_not_fire_false_branch() {
        let row = WatchBotStockRuntime::default();
        let one_candle = vec![Candle::new(1, 50.0, 50.0, 50.0, 50.0, 1.0)];
        for logic in ["AND", "OR"] {
            let unknown = logic_group_branch_plan(
                logic,
                indicator_condition("sma5", "greater_than", 0.0),
                true,
            );
            let signal = evaluate_graph_plan_with_context(
                &unknown,
                &row,
                &one_candle,
                None,
                &BTreeMap::new(),
            )
            .unwrap();
            assert!(
                matches!(signal.action, Action::Hold),
                "{logic}: Unknown must not fire either branch: {:?}",
                signal.action
            );
            let confirmed_false = logic_group_branch_plan(
                logic,
                price_condition("greater_than", 100.0),
                false,
            );
            let signal = evaluate_graph_plan_with_context(
                &confirmed_false,
                &row,
                &one_candle,
                None,
                &BTreeMap::new(),
            )
            .unwrap();
            assert!(
                matches!(signal.action, Action::Sell),
                "{logic}: confirmed false must fire false branch: {:?}",
                signal.action
            );
            let confirmed_true = logic_group_branch_plan(
                logic,
                price_condition("greater_than", 10.0),
                false,
            );
            let signal = evaluate_graph_plan_with_context(
                &confirmed_true,
                &row,
                &one_candle,
                None,
                &BTreeMap::new(),
            )
            .unwrap();
            assert!(
                matches!(signal.action, Action::Buy),
                "{logic}: confirmed true must fire true branch: {:?}",
                signal.action
            );
        }
    }

    #[test]
    fn text_scalar_not_equal_matches_equal_semantics() {
        let node = |operator: &str| RuntimeGraphNode {
            id: "text_cmp".into(),
            kind: "condition".into(),
            title: "text".into(),
            data: Map::from_iter([
                ("mode".into(), Value::String("condition".into())),
                ("left_type".into(), Value::String("event".into())),
                ("left_event_field".into(), Value::String("side".into())),
                ("operator".into(), Value::String(operator.into())),
                ("right_type".into(), Value::String("value".into())),
                ("right_value".into(), Value::String("BUY".into())),
            ]),
        };
        let candles = vec![Candle::new(1, 100.0, 100.0, 100.0, 100.0, 1.0)];
        let eval = |operator: &str, side: &str| {
            let state =
                BTreeMap::from([("event.side".to_string(), Value::String(side.to_string()))]);
            evaluate_condition_node(
                &node(operator),
                &candles,
                &HashMap::new(),
                &state,
                &BTreeMap::new(),
                None,
                &BTreeMap::new(),
            )
            .unwrap()
        };
        assert!(eval("not_equal", "SELL"));
        assert!(!eval("not_equal", "BUY"));
        assert!(!eval("not_equal", "buy"));
        assert!(eval("equal", "buy"));
        assert!(!eval("equal", "SELL"));
    }

    #[test]
    fn expression_node_applies_closed_offset_cursor() {
        let node = |reference: Option<&str>, offset: Option<u64>| {
            let mut data = Map::from_iter([
                ("mode".to_string(), Value::String("expression".to_string())),
                ("expression".to_string(), Value::String("close > 25".to_string())),
            ]);
            if let Some(reference) = reference {
                data.insert("candle_reference".into(), Value::String(reference.into()));
            }
            if let Some(offset) = offset {
                data.insert("candle_offset_bars".into(), Value::from(offset));
            }
            RuntimeGraphNode {
                id: "expr".into(),
                kind: "condition".into(),
                title: "expr".into(),
                data,
            }
        };
        let candles = closes(&[(1, 10.0), (2, 20.0), (3, 30.0)]);
        let empty_cache = HashMap::new();
        let empty_state = BTreeMap::new();
        let empty_fundamentals = BTreeMap::new();
        let eval = |node: &RuntimeGraphNode| {
            evaluate_condition_tri(
                node,
                &candles,
                &empty_cache,
                &empty_state,
                &empty_state,
                None,
                &empty_fundamentals,
            )
            .unwrap()
        };
        assert_eq!(eval(&node(None, None)), Some(true));
        assert_eq!(eval(&node(Some("closed_offset"), Some(1))), Some(false));
        assert_eq!(eval(&node(Some("closed_offset"), Some(5))), None);
    }
}

#[path = "momentum_tests.rs"]
mod momentum_tests;

#[path = "selected_tests.rs"]
mod selected_tests;

#[path = "volume_tests.rs"]
mod volume_tests;
