//! C2: historical `forming` references aggregate stored lower-timeframe rows;
//! a missing row means no value for that node (never closed/future values).
use super::*;
use crate::graph_runtime::model::{build_plan, RuntimeGraphEdge};
use serde_json::json;

fn node(id: &str, kind: &str, data: Value) -> RuntimeGraphNode {
    RuntimeGraphNode { id: id.into(), kind: kind.into(), title: id.into(), data: data.as_object().unwrap().clone() }
}
fn plan(reference: &str) -> RuntimeGraphPlan {
    build_plan(
        "bar_close".into(), Default::default(), Default::default(), Default::default(),
        vec![
            node("trigger", "trigger", json!({"trigger":"bar_close"})),
            node("gate", "condition", json!({"mode":"condition", "operator":"greater_than",
                "candle_reference": reference,
                "series_target":"self", "series_timeframe":"1d",
                "left_type":"price", "left_price_field":"close", "left_series_target":"self",
                "left_series_timeframe":"1d", "right_type":"value", "right_value":100})),
            node("buy", "action", json!({"action":"buy"})),
        ],
        vec![
            RuntimeGraphEdge { source: "trigger".into(), target: "gate".into(), branch: None },
            RuntimeGraphEdge { source: "gate".into(), target: "buy".into(), branch: Some("true".into()) },
        ],
    ).unwrap()
}
const T1: i64 = 1_788_999_900; // 2026-09-10 00:25:00Z (KST 09:25)
const T2: i64 = T1 + 900;
fn base(ts: &[i64]) -> Vec<Candle> {
    ts.iter().map(|ts| Candle::new(*ts, 50., 50., 50., 50., 10.)).collect()
}
fn eval(plan: &RuntimeGraphPlan, name: &str, base: &[Candle], context: &RuntimeSeriesContext) -> bool {
    evaluate_scoped_condition_node(
        &plan.nodes["gate"], plan, base, &HashMap::new(),
        &BTreeMap::from([("__historical_replay".into(), json!(true))]),
        Some(context), &BTreeMap::new(),
    ).unwrap_or_else(|e| panic!("{name}: {e}"))
}

#[test]
fn forming_uses_aggregated_row_closed_uses_last_closed_and_missing_is_counted_not_replaced() {
    // The previous day closed at 200 (visible at T1), the day's final close is
    // 120 and must never be used; the aggregated forming rows are 110 at T1 and
    // nothing for T2.
    let closed = vec![Candle::new(T1 - 3600, 190., 210., 180., 200., 1000.)];
    let future_final = Candle::new(T1 + 86_400, 100., 130., 90., 120., 5000.);
    let context = RuntimeSeriesContext {
        base_timeframe: "15m".into(),
        series: HashMap::from([(RuntimeSeriesRef::new("self", "1d"), closed.clone())]),
        forming: HashMap::from([(
            RuntimeSeriesRef::new("self", "1d"),
            vec![Candle::new(T1, 100., 112., 99., 95., 7.), future_final],
        )]),
        ..Default::default()
    };
    let base = base(&[T1, T2]);
    let forming = plan("forming");
    let last_closed = plan("last_closed");
    // Same context: the closed reference sees 200 (> 100), forming sees 95 (<= 100).
    assert!(eval(&last_closed, "closed", &base[..1], &context));
    assert!(!eval(&forming, "forming", &base[..1], &context));
    assert!(context.forming_missing.lock().unwrap().is_empty());
    // No forming row at T2: no value (false) although closed would be 200 and a
    // later final bar exists. One missing evaluation, counted once even if the
    // same node is evaluated again on the same bar.
    assert!(!eval(&forming, "missing", &base, &context));
    assert!(!eval(&forming, "missing again", &base, &context));
    assert_eq!(context.forming_missing.lock().unwrap().len(), 1);
    // A forming close above the threshold is used as the value.
    let high = RuntimeSeriesContext {
        forming: HashMap::from([(
            RuntimeSeriesRef::new("self", "1d"),
            vec![Candle::new(T1, 100., 112., 99., 110., 7.)],
        )]),
        ..context.clone()
    };
    assert!(eval(&forming, "forming high", &base[..1], &high));
}

#[test]
fn backtest_run_reports_forming_missing_count_and_keeps_running() {
    let closed = vec![Candle::new(T1 - 3600, 190., 210., 180., 200., 1000.)];
    let context = RuntimeSeriesContext {
        base_timeframe: "15m".into(),
        series: HashMap::from([(RuntimeSeriesRef::new("self", "1d"), closed)]),
        // Only the second bar has aggregated rows.
        forming: HashMap::from([(
            RuntimeSeriesRef::new("self", "1d"),
            vec![Candle::new(T2, 100., 112., 99., 110., 7.)],
        )]),
        ..Default::default()
    };
    let req = crate::backtester::RunRequest {
        krx_instruments: BTreeMap::from([("fixture".into(), crate::backtester::krx_tick::KrxInstrument { market: "KOSPI".into(), product: "STOCK".into() })]),
        symbols: vec!["fixture".into()],
        interval: "15m".into(),
        start_date: "2026-09-01".into(),
        end_date: "2026-09-30".into(),
        initial_capital: 100000.,
        ..Default::default()
    };
    let result = crate::backtester::run_with_series(
        &req,
        &HashMap::from([("fixture".into(), base(&[T1, T2]))]),
        None, None, Some(&plan("forming")), None,
        &HashMap::from([("fixture".into(), context)]),
    ).unwrap();
    assert!(result.data_warnings.iter().any(|w| w.starts_with("forming 자료 없음 1회")), "{:?}", result.data_warnings);
}

#[test]
fn c2_fix_forming_keeps_other_operand_series_in_context() {
    let mut p = plan("forming");
    let gate = p.nodes.get_mut("gate").unwrap();
    gate.data.insert("operator".into(), json!("equal"));
    gate.data.insert("right_type".into(), json!("price"));
    gate.data.insert("right_price_field".into(), json!("close"));
    gate.data.insert("right_series_target".into(), json!("qqq"));
    gate.data
        .insert("right_series_timeframe".into(), json!("1d"));
    let context = RuntimeSeriesContext {
        base_timeframe: "15m".into(),
        series: HashMap::from([
            (
                RuntimeSeriesRef::new("self", "1d"),
                vec![Candle::new(T1 - 1, 90., 90., 90., 90., 1.)],
            ),
            (
                RuntimeSeriesRef::new("qqq", "1d"),
                vec![Candle::new(T1 - 1, 200., 200., 200., 200., 1.)],
            ),
        ]),
        forming: HashMap::from([
            (
                RuntimeSeriesRef::new("self", "1d"),
                vec![Candle::new(T1, 110., 110., 110., 110., 1.)],
            ),
            (
                RuntimeSeriesRef::new("qqq", "1d"),
                vec![Candle::new(T1, 210., 210., 210., 210., 1.)],
            ),
        ]),
        ..Default::default()
    };
    assert!(crate::backtester::validate_series_targets(&p, "15m", "us").is_ok());
    assert!(
        !eval(
            &p,
            "self forming 110 is not other target 200/210",
            &base(&[T1]),
            &context
        ),
        "right operand was replaced with left forming value instead of its qqq series"
    );
    // Both the price operand and an indicator alias retain QQQ's closed 200.
    p.nodes
        .get_mut("gate")
        .unwrap()
        .data
        .insert("operator".into(), json!("less_than"));
    assert!(eval(&p, "110 < QQQ closed 200", &base(&[T1]), &context));
    p.nodes.insert("qqq_close".into(),node("qqq_close","indicator",json!({
  "alias":"qclose","indicator_id":"price_source","output":"close","series_target":"qqq","series_timeframe":"1d"})));
    let gate = p.nodes.get_mut("gate").unwrap();
    gate.data.insert("right_type".into(), json!("indicator"));
    gate.data
        .insert("right_indicator_alias".into(), json!("qclose"));
    assert!(eval(&p, "110 < QQQ indicator 200", &base(&[T1]), &context));
    // A separate QQQ forming condition uses its own aggregate 210.
    let mut q = plan("forming");
    let gate = q.nodes.get_mut("gate").unwrap();
    for k in ["series_target", "left_series_target"] {
        gate.data.insert(k.into(), json!("qqq"));
    }
    gate.data.insert("operator".into(), json!("equal"));
    gate.data.insert("right_value".into(), json!(210));
    assert!(eval(&q, "QQQ forming 210", &base(&[T1]), &context));
    // A truly missing other operand cannot borrow self's candles or QQQ forming.
    let mut missing = context.clone();
    missing.series.remove(&RuntimeSeriesRef::new("qqq", "1d"));
    assert!(!eval(&p, "missing QQQ indicator", &base(&[T1]), &missing));
    p.nodes
        .get_mut("gate")
        .unwrap()
        .data
        .insert("right_type".into(), json!("price"));
    assert!(!eval(&p, "missing QQQ price", &base(&[T1]), &missing));
    assert_eq!(missing.forming_missing.lock().unwrap().len(), 1);
}
