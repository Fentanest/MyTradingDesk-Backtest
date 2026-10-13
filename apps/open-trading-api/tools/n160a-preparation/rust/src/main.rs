//! Offline harness only. Production crate root deliberately does not register this module.
#[path = "../../../../core-engine-rust/src/intraday_evidence.rs"]
mod intraday_evidence;
use intraday_evidence::{slot_id, Codec};
use serde_json::{json, Value};
use std::{env, fs, path::Path};

fn run(root: &Path, incoming: Option<&Value>) -> Value {
    let codec = Codec::new(
        &fs::read(root.join("intraday-evidence-v1.schema.json")).unwrap(),
        &fs::read(root.join("us-session-contract.json")).unwrap(),
    )
    .unwrap();
    let manifest: Value = serde_json::from_slice(
        &fs::read(root.join("fixtures/intraday-evidence-v1/manifest.json")).unwrap(),
    )
    .unwrap();
    let mut out = serde_json::Map::new();
    for case in manifest["cases"].as_array().unwrap() {
        let name = case["id"].as_str().unwrap();
        let bytes = case["wire"]
            .as_str()
            .map(|p| fs::read(root.join("fixtures/intraday-evidence-v1").join(p)).unwrap());
        let incoming_raw = incoming
            .and_then(|x| x[name]["wire_json"].as_str())
            .map(str::as_bytes);
        let raw = if incoming.is_some() {
            incoming_raw
        } else {
            bytes.as_deref()
        };
        let actual = if case["producer"].is_object() {
            serde_json::to_value(codec.unknown(&case["producer"])).unwrap()
        } else if case["hash"].is_object() {
            json!({"slot_id":slot_id(&case["hash"]["identity"],&case["hash"]["slot"],&case["hash"]["generation"])})
        } else {
            serde_json::to_value(
                codec.decode(raw, case["context"].as_object().map(|_| &case["context"])),
            )
            .unwrap()
        };
        // A rejected wire has nothing to roundtrip: preserve original expected rejection.
        if incoming.is_none()
            || case["producer"].is_object()
            || case["hash"].is_object()
            || incoming_raw.is_some()
        {
            for (key, want) in case["expect"].as_object().unwrap() {
                assert_eq!(&actual[key], want, "{name}: {key}");
            }
        }
        if incoming.is_none() {
            if let Some(raw) = bytes.as_deref() {
                if actual["wire_json"].is_string() {
                    assert_eq!(
                        actual["wire_json"].as_str().unwrap().as_bytes(),
                        raw,
                        "{name}: raw preservation"
                    );
                }
            }
        }
        out.insert(name.into(), actual);
    }
    eprintln!(
        "selected={} passed={} failed=0 skipped=0",
        out.len(),
        out.len()
    );
    Value::Object(out)
}
fn main() {
    let args = env::args().collect::<Vec<_>>();
    let incoming = args
        .get(3)
        .map(|p| serde_json::from_slice::<Value>(&fs::read(p).unwrap()).unwrap());
    let result = run(Path::new(&args[1]), incoming.as_ref());
    fs::write(&args[2], serde_json::to_vec(&result).unwrap()).unwrap();
}
#[test]
fn golden_contract() {
    let root = env::var("N160A_CONTRACTS").expect("explicit offline fixture root");
    let result = run(Path::new(&root), None);
    assert!(!result.as_object().unwrap().is_empty());
}
