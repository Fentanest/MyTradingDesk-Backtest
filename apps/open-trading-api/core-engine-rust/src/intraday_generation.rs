//! N16 content bindings. Only typed descriptors are encoded; raw wire additions
//! are never canonicalized. Sorting candle/page arrays or numeric revisions was
//! rejected: only the U11 source-member lists have set-like ordering.
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

pub fn encode(value: &Value, out: &mut Vec<u8>) -> Result<(), &'static str> {
    match value {
        Value::Null => out.extend_from_slice(b"N;"),
        Value::Bool(b) => out.extend_from_slice(if *b { b"B1;" } else { b"B0;" }),
        Value::Number(n) => {
            let n = n
                .as_f64()
                .filter(|v| v.is_finite())
                .ok_or("invalid_binding_number")?;
            let bits = if n == 0.0 { 0 } else { n.to_bits() };
            out.extend_from_slice(format!("D{bits:016x};").as_bytes());
        }
        Value::String(s) => {
            out.extend_from_slice(format!("S{}:", s.len()).as_bytes());
            out.extend_from_slice(s.as_bytes());
            out.push(b';');
        }
        Value::Array(a) => {
            out.extend_from_slice(format!("A{}:", a.len()).as_bytes());
            for v in a {
                encode(v, out)?;
            }
            out.push(b';');
        }
        Value::Object(o) => {
            out.extend_from_slice(format!("O{}:", o.len()).as_bytes());
            let mut keys: Vec<_> = o.keys().collect();
            keys.sort_by(|a, b| a.as_bytes().cmp(b.as_bytes()));
            for key in keys {
                encode(&json!(key), out)?;
                encode(&o[key], out)?;
            }
            out.push(b';');
        }
    }
    Ok(())
}
pub fn hash(value: &Value) -> Result<String, &'static str> {
    let mut bytes = vec![];
    encode(value, &mut bytes)?;
    Ok(Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect())
}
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
pub fn rows(rows: &Value) -> Result<String, &'static str> {
    let rows = rows.as_array().ok_or("invalid_binding_rows")?;
    let mut digest = Sha256::new();
    let mut bytes = b"A2:".to_vec();
    encode(&json!("intraday-rows.v1"), &mut bytes)?;
    bytes.extend_from_slice(format!("A{}:", rows.len()).as_bytes());
    digest.update(&bytes);
    for row in rows {
        let mut tuple = vec![];
        for (short, long) in [
            ("ts", "ts"),
            ("o", "open"),
            ("h", "high"),
            ("l", "low"),
            ("c", "close"),
            ("v", "volume"),
        ] {
            let value = row
                .get(short)
                .or_else(|| row.get(long))
                .ok_or("invalid_binding_row")?;
            let n = value
                .as_f64()
                .filter(|n| n.is_finite())
                .ok_or("invalid_binding_row")?;
            if short == "ts" && (n <= 0.0 || n.fract() != 0.0 || n > 9_007_199_254_740_991.0) {
                return Err("invalid_binding_row");
            }
            tuple.push(value.clone());
        }
        let mut metadata = serde_json::Map::new();
        for key in [
            "ts_end",
            "date",
            "local_date",
            "local_time",
            "session",
            "source",
            "finality",
            "capture_coverage",
            "unsettled",
        ] {
            if let Some(v) = row.get(key) {
                metadata.insert(key.into(), v.clone());
            }
        }
        tuple.push(Value::Object(metadata));
        bytes.clear();
        encode(&Value::Array(tuple), &mut bytes)?;
        digest.update(&bytes);
    }
    digest.update(b";;");
    Ok(digest
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect())
}
pub fn response(kind: &str, evidence: &Value, rows_hash: &str) -> Result<String, &'static str> {
    let g = &evidence["generation"];
    hash(&json!([
        "intraday-response.v1",
        kind,
        evidence["identity"],
        [
            g["calendar"],
            g["slot_contract"],
            g["source"],
            g["evidence"],
            g["policy"]
        ],
        rows_hash,
        evidence["fetch"],
        [
            evidence["as_of_ts"],
            evidence["data_as_of_ts"],
            evidence["fetched_at_ts"],
            evidence["fresh_until_ts"],
            evidence["retry_after_ts"]
        ],
        evidence["observation"],
        [
            evidence["status"],
            evidence["reason"],
            evidence["slots"],
            evidence["proofs"],
            evidence["coverage"],
            evidence["truncated"],
            evidence["next_from_ts"]
        ]
    ]))
}
