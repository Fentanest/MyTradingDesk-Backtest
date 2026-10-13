// Sol independent.rs inputs; expectations now assert the repaired contract.
use super::*;
use serde_json::json;
fn node(id: &str, kind: &str, data: Value) -> RuntimeGraphNode {
    RuntimeGraphNode {
        id: id.into(),
        kind: kind.into(),
        title: id.into(),
        data: data.as_object().unwrap().clone(),
    }
}
fn plan(nodes: Vec<RuntimeGraphNode>) -> RuntimeGraphPlan {
    RuntimeGraphPlan {
        entrypoints: vec![],
        params: BTreeMap::new(),
        state_defaults: BTreeMap::new(),
        risk: Default::default(),
        position_sizing: None,
        nodes: nodes.into_iter().map(|n| (n.id.clone(), n)).collect(),
        incoming: HashMap::new(),
        outgoing: HashMap::new(),
    }
}
fn bar(ts: i64, close: f64) -> Candle {
    Candle::new(ts, close, close, close, close, 10.)
}
fn ctx(source: Vec<Candle>) -> RuntimeSeriesContext {
    RuntimeSeriesContext {
        base_timeframe: "1m".into(),
        series: HashMap::from([(RuntimeSeriesRef::new("kospi", "5m"), source)]),
        ..Default::default()
    }
}
#[test]
fn u9_f1_reviewer_future_suffix_changes_past_aux_signal() {
    let p = plan(vec![
        node(
            "indicator",
            "indicator",
            json!({"alias":"div","indicator_id":"rsi_divergence","output":"bull","params":{"period":2,"pivot_span":1,"lookback_bars":6},"series_target":"kospi","series_timeframe":"5m"}),
        ),
        node(
            "condition",
            "condition",
            json!({"left_type":"indicator","left_indicator_alias":"div","right_type":"value","right_value":0.5,"operator":"greater_than","series_target":"kospi","series_timeframe":"5m","candle_reference":"last_closed"}),
        ),
    ]);
    let rows: Vec<_> = [100., 110., 100., 90., 110., 85., 100.]
        .iter()
        .enumerate()
        .map(|(i, x)| bar((i as i64 + 1) * 300, *x))
        .collect();
    let base = vec![bar(1800, 1.)];
    let prefix = ctx(rows[..6].to_vec());
    let full = ctx(rows);
    let cond = &p.nodes["condition"];
    let replay = BTreeMap::from([("__historical_replay".into(), json!(true))]);
    let a = evaluate_scoped_condition_node(
        cond,
        &p,
        &base,
        &HashMap::new(),
        &replay,
        Some(&prefix),
        &BTreeMap::new(),
    )
    .unwrap();
    let b = evaluate_scoped_condition_node(
        cond,
        &p,
        &base,
        &HashMap::new(),
        &replay,
        Some(&full),
        &BTreeMap::new(),
    )
    .unwrap();
    println!("REVIEW future_suffix base_ts=1800 future_ts=2100 prefix_signal={a} full_signal={b}");
    assert!(!a);
    assert_eq!(a, b, "future suffix must not change the past signal");
    let confirmed = evaluate_scoped_condition_node(
        cond,
        &p,
        &[bar(2100, 1.)],
        &HashMap::new(),
        &replay,
        Some(&full),
        &BTreeMap::new(),
    )
    .unwrap();
    println!("REVIEW pivot confirmed_at=2100 signal={confirmed}");
    assert!(confirmed);
    // The same auxiliary alias also has a real state-write consumer.
    let mut nodes:Vec<_>=p.nodes.values().cloned().collect();
    nodes.extend([
        node("t","trigger",json!({"trigger":"bar_close"})),
        node("manage","action",json!({"action":"set_state"})),
        node("stamp","state",json!({"variable":"leaked","state_action":"write","write_expression":"div"})),
        node("gate","condition",json!({"mode":"expression","expression":"state.leaked > 0.5"})),
        node("buy","action",json!({"action":"buy","size_mode":"full"}))
    ]);
    let edges=[("t","manage"),("manage","stamp"),("t","gate"),("gate","buy")].into_iter().map(|(a,b)|crate::graph_runtime::model::RuntimeGraphEdge{source:a.into(),target:b.into(),branch:if a=="gate"{Some("true".into())}else{None}}).collect();
    let graph=crate::graph_runtime::model::build_plan("bar_close".into(),BTreeMap::new(),BTreeMap::new(),Default::default(),nodes,edges).unwrap();
    let mut row=crate::strategy_runtime_types::WatchBotStockRuntime::default();
    row.graph_state.insert("__historical_replay".into(),json!(true));
    let sa=evaluate_graph_plan_with_context(&graph,&row,&base,Some(&prefix),&BTreeMap::new()).unwrap();
    let sb=evaluate_graph_plan_with_context(&graph,&row,&base,Some(&full),&BTreeMap::new()).unwrap();
    println!("REVIEW state_write_future_suffix base_ts=1800 prefix_state={:?} full_state={:?} prefix_action={:?} full_action={:?}",sa.immediate_state_updates.get("leaked"),sb.immediate_state_updates.get("leaked"),sa.action,sb.action);
    assert_eq!(format!("{:?}",sa.action),format!("{:?}",sb.action),"historical state-write consumer must not advance future auxiliary information");
    assert_eq!(sa.immediate_state_updates.get("leaked"), Some(&json!(0.0)));
    assert_eq!(sa.immediate_state_updates, sb.immediate_state_updates);
    assert!(matches!(sa.action, Action::Hold));
}
#[test]
fn u9_f1_reviewer_wts_cross_and_expression_change_without_replay_flag() {
    let cond = node(
        "condition",
        "condition",
        json!({"left_type":"price","left_price_field":"close","left_series_target":"kospi","left_series_timeframe":"5m","right_type":"value","right_value":1.5,"operator":"cross_above","series_target":"kospi","series_timeframe":"5m","candle_reference":"last_closed"}),
    );
    let expression = node(
        "expression",
        "condition",
        json!({"mode":"expression","expression":"v > 1.5","series_target":"kospi","series_timeframe":"5m"}),
    );
    let p = plan(vec![
        cond.clone(),
        expression.clone(),
        node(
            "indicator",
            "indicator",
            json!({"alias":"v","indicator_id":"price_source","output":"close","series_target":"kospi","series_timeframe":"5m"}),
        ),
    ]);
    let base: Vec<_> = [300, 360, 420, 480, 600, 660]
        .iter()
        .map(|t| bar(*t, 999.))
        .collect();
    let context = ctx(vec![bar(300, 1.), bar(600, 2.)]);
    let cache = build_indicator_cache(&p, &base, Some(&context));
    let old = evaluate_condition_node(
        &cond,
        &base,
        &cache,
        &BTreeMap::new(),
        &p.params,
        Some(&context),
        &BTreeMap::new(),
    )
    .unwrap();
    let new = evaluate_scoped_condition_node(
        &cond,
        &p,
        &base,
        &cache,
        &BTreeMap::new(),
        Some(&context),
        &BTreeMap::new(),
    )
    .unwrap();
    let old_expr = evaluate_condition_node(
        &expression,
        &base,
        &cache,
        &BTreeMap::new(),
        &p.params,
        Some(&context),
        &BTreeMap::new(),
    )
    .unwrap();
    let new_expr = evaluate_scoped_condition_node(
        &expression,
        &p,
        &base,
        &cache,
        &BTreeMap::new(),
        Some(&context),
        &BTreeMap::new(),
    )
    .unwrap();
    println!("REVIEW WTS no_historical_flag old_cross={old} new_cross={new} old_expression={old_expr} new_expression={new_expr}");
    assert!(!old);
    assert_eq!(old, new);
    assert!(old_expr);
    assert_eq!(old_expr, new_expr);
    let replay = BTreeMap::from([("__historical_replay".into(), json!(true))]);
    assert!(evaluate_scoped_condition_node(
        &expression,
        &p,
        &base,
        &cache,
        &replay,
        Some(&context),
        &BTreeMap::new()
    )
    .unwrap());
}
#[test]
fn u9_f1_reviewer_year_requested_coverage() {
    use chrono::TimeZone;
    // Same 2020 monthly input and 2017..2022 request as independent.py.
    let rows: Vec<_> = (1..=12)
        .map(|m| crate::candle_csv::Row {
            candle: Candle::new(
                chrono::Utc
                    .with_ymd_and_hms(2020, m, 1, 0, 0, 0)
                    .unwrap()
                    .timestamp(),
                10. + m as f64,
                30. + m as f64,
                5.,
                20. + m as f64,
                m as f64,
            ),
            source: "ls".into(),
            price_basis: "adjusted".into(),
            proof_id: "a".repeat(64),
            row_hash: String::new(),
        })
        .collect();
    let years = crate::index_year::closed_years(
        &rows,
        chrono::Utc
            .with_ymd_and_hms(2022, 1, 1, 0, 0, 0)
            .unwrap()
            .timestamp(),
    )
    .unwrap();
    let error = crate::index_year::require_coverage(
        &years,
        chrono::NaiveDate::from_ymd_opt(2017, 1, 1).unwrap(),
        chrono::NaiveDate::from_ymd_opt(2022, 12, 31).unwrap(),
    )
    .unwrap_err();
    println!("REVIEW YEAR requested=2017..2022 returned=[2020] error={error}");
    assert!(error.starts_with("SERIES_INPUT_UNAVAILABLE"));
}
