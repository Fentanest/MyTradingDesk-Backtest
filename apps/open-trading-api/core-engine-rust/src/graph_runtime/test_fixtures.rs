//! Shared graph-runtime test fixtures (nodes, candles, entrypoint builder state).
use crate::candle::Candle;
use crate::strategy::Action;
use crate::graph_runtime::interpreter::RuntimeGraphSignal;
use crate::graph_runtime::model::RuntimeGraphNode;
use serde_json::{json, Value};

pub(crate) fn c(v: f64) -> Candle {
    Candle {
        ts: 0,
        open: v,
        high: v,
        low: v,
        close: v,
        volume: 0.0,
    }
}

pub(crate) fn bar(ts: i64, close: f64) -> Candle {
    Candle::new(ts, close, close, close, close, 10.0)
}

pub(crate) fn node(id: &str, kind: &str, data: Value) -> RuntimeGraphNode {
    RuntimeGraphNode {
        id: id.into(),
        kind: kind.into(),
        title: id.into(),
        data: data.as_object().unwrap().clone(),
    }
}

pub(crate) fn six_entrypoint_builder_state() -> Value {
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
            json!({"id": trigger_id, "trigger": trigger})
        })
        .collect::<Vec<_>>();
    let nodes = definitions
        .iter()
        .flat_map(|(trigger_id, trigger, action_id, title, action)| {
            [
                json!({
                    "id": trigger_id, "kind": "trigger", "title": trigger,
                    "data": {"trigger": trigger}
                }),
                json!({
                    "id": action_id, "kind": "action", "title": title,
                    "data": {"action": action}
                }),
            ]
        })
        .collect::<Vec<_>>();
    let edges = definitions
        .iter()
        .map(|(trigger_id, _, action_id, _, _)| {
            json!({"source": trigger_id, "target": action_id})
        })
        .collect::<Vec<_>>();
    json!({
        "algorithm": {"graph": {
            "entryTrigger": "bar_close",
            "entrypoints": entrypoints,
            "nodes": nodes,
            "edges": edges
        }}
    })
}

pub(crate) fn kst_bar(hour: u32, minute: u32) -> Candle {
    use chrono::TimeZone;
    let kst = chrono::FixedOffset::east_opt(9 * 3600).expect("KST offset");
    let ts = kst
        .with_ymd_and_hms(2026, 9, 3, hour, minute, 0)
        .single()
        .expect("valid KST bar")
        .timestamp();
    Candle::new(ts, 100.0, 101.0, 99.0, 100.0, 10.0)
}

pub(crate) fn j_session_context(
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

pub(crate) fn assert_signal(signal: RuntimeGraphSignal, action: Action, title: &str) {
    assert_eq!(
        std::mem::discriminant(&signal.action),
        std::mem::discriminant(&action),
        "{}",
        signal.reason
    );
    assert!(signal.reason.contains(title), "{}", signal.reason);
}
