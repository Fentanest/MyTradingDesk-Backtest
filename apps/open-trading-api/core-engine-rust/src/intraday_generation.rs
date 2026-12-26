//! N16 content bindings. Only typed descriptors are encoded; raw wire additions
//! are never canonicalized. Sorting candle/page arrays or numeric revisions was
//! rejected: only the U11 source-member lists have set-like ordering.
use serde_json::{json, Value};

#[allow(unused_imports)]
pub use crate::intraday_generation_core::{encode, hash, response, rows};

pub fn source(generation: &Value) -> Option<String> {
    let mut groups = vec![];
    let mut total = 0;
    for class in ["store", "provider", "feed"] {
        let mut entries = vec![];
        for entry in generation.get(class)?.as_array()? {
            let venue = entry.get("venue")?.as_str()?.to_string();
            let id = entry.get("generation_id")?.as_str()?.to_string();
            if venue.is_empty() || id.is_empty() {
                return None;
            }
            entries.push((venue, id));
        }
        entries.sort_by(|a, b| {
            a.0.as_bytes()
                .cmp(b.0.as_bytes())
                .then(a.1.as_bytes().cmp(b.1.as_bytes()))
        });
        total += entries.len();
        groups.push(json!([class, entries]));
    }
    if total == 0 {
        None
    } else {
        hash(&json!(["intraday-source.v1", groups])).ok()
    }
}
