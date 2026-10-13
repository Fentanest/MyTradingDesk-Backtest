//! N10 production schema 채택 전 Rust serde 크기 측정용 synthetic harness.
use serde_json::{json, to_vec, Value};

fn bytes(value: &Value) -> usize {
    to_vec(value).expect("synthetic JSON serializes").len()
}

fn main() {
    let attempt = json!({"attempt_n":5,"frame_as_of":1788503400000_i64,"series":[{"id":"primary","missing":false,"ohlcv":[101,109,97,103,1001]}],"reason":"결손".repeat(128)});
    let evaluations = (0..8)
        .map(|i| json!({"entrypoint_id":format!("ep-{i}"),"attempts":vec![attempt.clone();5]}))
        .collect::<Vec<_>>();
    let event = json!({"schema_version":1,"frame_id":"synthetic-frame","entrypoint_evaluations":evaluations});
    let job = json!({"job_id":"synthetic-job","symbols":(0..50).map(|i|format!("S{i:06}")).collect::<Vec<_>>(),"runtime_events":vec![event.clone();8]});
    let workspace = json!({"revision":1,"jobs":vec![job.clone();4],"identity_tombstones":[],"unfinished_intents":[]});
    let append_delta = json!({"op":"append_attempt","event":event});
    let terminal_delta =
        json!({"op":"terminal","outcome":"skipped_unavailable","event_id":"synthetic-frame"});
    let gc_delta = json!({"op":"gc_terminal","removed":["event-1","event-2"],"tombstones":["event-1","event-2"]});
    let compaction = json!({"checkpoint":workspace,"reachable_deltas":[terminal_delta.clone(),gc_delta.clone()]});
    println!(
        "{}",
        json!({
            "kind":"rust_serde_synthetic_measurement","production_schema_adopted":false,
            "attempt_bytes":bytes(&attempt),"event_bytes":bytes(&event),"job_bytes":bytes(&job),
            "workspace_bytes":bytes(&workspace),"append_delta_bytes":bytes(&append_delta),
            "terminal_delta_bytes":bytes(&terminal_delta),"gc_delta_bytes":bytes(&gc_delta),
            "compaction_bytes":bytes(&compaction)
        })
    );
}
