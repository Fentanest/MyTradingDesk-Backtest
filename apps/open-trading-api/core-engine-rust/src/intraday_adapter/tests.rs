//! Production contract fixtures only. Temporary roots never construct workers
//! or access the live data directory; IDs map to production-manifest.json.
use super::*;
use std::fs;
struct Temporary(std::path::PathBuf);
impl Temporary {
    fn new() -> Self {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let p = std::env::temp_dir().join(format!(
            "n160a-production-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        fs::create_dir(&p).unwrap();
        Self(p)
    }
    fn path(&self) -> &Path {
        &self.0
    }
}
impl Drop for Temporary {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

fn fixture(id: &str) -> Value {
    let p = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../contracts/fixtures/intraday-evidence-v1/production")
        .join(format!("{id}.json"));
    serde_json::from_slice(&fs::read(p).unwrap()).unwrap()
}
fn unknown() -> Value {
    fixture("P01")["wire"].clone()
}
fn invoke(mut e: Value) -> ProducerResult {
    let codec = load_bundle(&crate::calendar_contract::contract_dir()).unwrap();
    e["generation"]["policy"] = json!(crate::generated_intraday_bundle::POLICY_GENERATION);
    produce(
        &codec,
        "fixture",
        e["identity"].clone(),
        e["generation"].clone(),
        ProducerClock {
            as_of: e["as_of_ts"].as_i64().unwrap(),
            fetched_at: None,
        },
        e["fetch"].clone(),
        &json!([fixture("P01")["row"]]),
    )
}
#[test]
fn n160a_production_bindings() {
    for id in ["B01", "B02", "B03", "B04", "B05", "B06", "B07", "B08"] {
        let f = fixture(id);
        let mut out = vec![];
        binding::encode(&f["input"], &mut out).unwrap();
        assert_eq!(
            out.iter().map(|b| format!("{b:02x}")).collect::<String>(),
            f["encoding_hex"],
            "{id}"
        );
        assert_eq!(binding::hash(&f["input"]).unwrap(), f["hash"], "{id}");
    }
    let mut g = fixture("B03")["input"].clone();
    let first = binding::source(&g);
    g["store"].as_array_mut().unwrap().reverse();
    assert_eq!(binding::source(&g), first);
    let extra = g["store"][0].clone();
    g["store"].as_array_mut().unwrap().push(extra);
    assert_ne!(binding::source(&g), first);
    let mut rows = fixture("B05")["input"].clone();
    let first = binding::rows(&rows).unwrap();
    rows.as_array_mut().unwrap().reverse();
    assert_ne!(binding::rows(&rows).unwrap(), first);
}
#[test]
fn n160a_production_p01_unknown_content_bound() {
    let a = invoke(unknown());
    assert!(a.error.is_none(), "{:?}", a);
    let e = a.evidence.unwrap();
    assert_eq!(e["capabilities"], json!([]));
    assert_eq!(e["coverage"]["window_complete"], false);
    assert_eq!(
        e["generation"]["policy"],
        crate::generated_intraday_bundle::POLICY_GENERATION
    );
    let b = invoke(unknown()).evidence.unwrap();
    assert_eq!(e["generation"]["response"], b["generation"]["response"]);
    let mut changed = unknown();
    changed["as_of_ts"] = json!(changed["as_of_ts"].as_i64().unwrap() + 1);
    assert_ne!(
        invoke(changed).evidence.unwrap()["generation"]["response"],
        e["generation"]["response"]
    );
}
#[test]
fn n160a_production_p02_missing_generation() {
    for key in ["calendar", "slot_contract"] {
        let mut e = unknown();
        e["generation"][key] = Value::Null;
        let r = invoke(e);
        assert_eq!(r.error, Some(format!("generation_unavailable:{key}")));
        assert!(r.evidence.is_none());
    }
}
#[test]
fn n160a_production_p03_source_null() {
    let mut e = unknown();
    e["generation"]["source"] = Value::Null;
    let result = invoke(e);
    assert!(result.error.is_none(), "{:?}", result);
    assert_eq!(
        result.evidence.unwrap()["generation"]["source"],
        Value::Null
    );
}
#[test]
fn n160a_production_p04_actual_kr_and_changed() {
    let p = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../api-gateway-go/handlers/testdata/n13-u11-today-J.json");
    let mut v: Value = serde_json::from_slice(&fs::read(p).unwrap()).unwrap();
    let original = v["candles"].clone();
    kr_today(&mut v, true);
    assert!(
        v.get("intraday_evidence").is_some(),
        "{:?}",
        v["intraday_evidence_result"]
    );
    assert_eq!(v["candles"],original);
    assert_eq!(v["intraday_evidence"]["slots"],json!([]));
    assert_eq!(v["intraday_evidence"]["status"],"unavailable");
    let generation = v["intraday_evidence"]["generation"].clone();
    assert!(!generation["source"].is_null());
    kr_today(&mut v, false);
    assert_eq!(v["candles"], original);
    assert!(v.get("intraday_evidence").is_none());
    assert_eq!(v["intraday_evidence_result"]["error"], "generation_changed");
    v["calendar_state"] = json!("Unknown");
    v["calendar_proof"] = Value::Null;
    kr_today(&mut v,true);
    assert_eq!(v["candles"],original);
    assert_eq!(v["intraday_evidence_result"]["error"],"generation_unavailable:calendar");
}
#[test]
fn n160a_production_p05_us_range() {
    let p = begin_us("does-not-exist", "20260909", Some(2), Some(1), 1788960720).finish();
    assert_eq!(p["error"], "range_not_supported");
    let mut body = json!({"candles":[fixture("P05")["row"]]});
    us_chart(&mut body, Some(&p));
    assert_eq!(
        body["intraday_evidence_result"]["error"],
        "range_not_supported"
    );
    assert_eq!(body["candles"].as_array().unwrap().len(), 1);
}
#[test]
fn n160a_production_p06_bundle_missing() {
    let dir = Temporary::new();
    assert!(load_bundle(dir.path()).is_err());
}
#[tokio::test]
async fn n160a_production_r01_actual_today_read() {
    let dir = Temporary::new();
    let at = chrono::DateTime::parse_from_rfc3339("2026-09-09T00:04:00Z")
        .unwrap()
        .with_timezone(&chrono::Utc);
    let csv = dir.path().join("candle-store/krx/1m/005930.csv");
    fs::create_dir_all(csv.parent().unwrap()).unwrap();
    let mut row = crate::candle_csv::Row {candle:crate::candle::Candle::new(at.timestamp()-180,10.,15.,9.,14.,5.),source:"ls".into(),price_basis:"adjusted".into(),proof_id:"a".repeat(64),row_hash:String::new()};
    row.seal();
    fs::write(csv,row.encode()).unwrap();
    let v = crate::store_routes::today::read_sources(
        dir.path().to_str().unwrap(),
        None,
        "005930",
        "krx",
        at,
    )
    .await;
    assert_eq!(v["window_status"], "calendar_unavailable");
    assert_eq!(
        v["intraday_evidence_result"]["error"],
        "generation_unavailable:calendar"
    );
    assert_eq!(v["candles"].as_array().unwrap().len(),1,"{v}");
    assert_eq!(v["candles"][0]["ts"],at.timestamp()-240);
    assert_eq!(["open","high","low","close","volume"].map(|key|v["candles"][0][key].as_f64().unwrap()),[10.,15.,9.,14.,5.]);
    assert_eq!(v["calendar_proof"],Value::Null);
    assert_eq!(v["expected_slots"],json!([]));
}
#[test]
fn n160a_production_r02_legacy_preserved() {
    let mut v = json!({"period":"D","candles":[fixture("R02")["row"]],"error":"old","empty_reason":"old_reason"});
    let before = v.clone();
    unsupported(&mut v);
    for key in ["period", "candles", "error", "empty_reason"] {
        assert_eq!(v[key], before[key]);
    }
    assert_eq!(
        v["intraday_evidence_result"]["error"],
        "range_not_supported"
    );
}
#[test]
fn n160a_production_source_metadata_replacement() {
    let dir = Temporary::new();
    let path = dir.path().join("candle-store/krx/1m/005930.csv");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, "1788960600,1,2,1,2,4\n").unwrap();
    let root = dir.path().to_str().unwrap();
    let raw = crate::candle_store::today::read(root, "krx", "005930", 1788960000, 1788970000);
    assert!(crate::candle_store::today::generation_is_current(
        root, "krx", "005930", &raw
    ));
    let new = path.with_extension("replacement");
    fs::write(&new, "1788960600,1,2,1,2,4\n").unwrap();
    fs::rename(new, path).unwrap();
    assert!(!crate::candle_store::today::generation_is_current(
        root, "krx", "005930", &raw
    ));
}
#[test]
fn n160a_production_us_actual_calendar_acquisition_and_cache() {
    let dir = Temporary::new();
    let day = chrono::NaiveDate::from_ymd_opt(2026, 9, 9).unwrap();
    let entry = crate::candle_expectations::tests::ordinary("us", "regular", day);
    let ledger = crate::data_integrity_ledger::MarketCalendarLedger {
        schema_version: 2,
        writer_revision: crate::data_integrity_ledger::HOLIDAY_WRITER_REVISION.into(),
        generated_at: "n160a-fixture".into(),
        entries: vec![entry],
    };
    let path = dir.path().join("shared/market-calendar/market-ledger.json");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, serde_json::to_vec(&ledger).unwrap()).unwrap();
    let a = begin_us(
        dir.path().to_str().unwrap(),
        "20260909",
        Some(1),
        Some(1),
        1788960720,
    )
    .finish();
    assert!(a.get("error").is_none(), "{a}");
    let body = json!({"session":"regular","exchcd":"82","symbol":"TEST","period":"1m","bar_labeling":"interval_start","live_leg_outcome":"skipped","candles":[fixture("P01")["row"]]});
    let mut first = body.clone();
    us_chart(&mut first, Some(&a));
    assert!(
        first.get("intraday_evidence").is_some(),
        "{}",
        first["intraday_evidence_result"]
    );
    let mut second = body;
    us_chart(&mut second, Some(&a));
    assert_eq!(first["intraday_evidence"], second["intraday_evidence"]);
    let row_hash = binding::rows(&first["candles"]).unwrap();
    assert_eq!(
        first["intraday_evidence"]["generation"]["response"],
        binding::response("us_chart", &first["intraday_evidence"], &row_hash).unwrap()
    );
    assert_eq!(
        first["intraday_evidence"]["generation"]["source"],
        Value::Null
    );
    let pending = begin_us(
        dir.path().to_str().unwrap(),
        "20260909",
        Some(1),
        Some(1),
        1788960720,
    );
    fs::write(&path, b"broken").unwrap();
    assert_eq!(pending.finish()["error"], "generation_changed");
}
#[test]
fn n160a_production_fetch_facts_and_policy_absence() {
    let codec = load_bundle(&crate::calendar_contract::contract_dir()).unwrap();
    for state in ["not_attempted", "returned", "failed", "unknown"] {
        let mut e = unknown();
        e["fetch"] = json!({"state":state,"stop_reason":"actual-stop","page_chain_hash":null});
        let r = invoke(e.clone()).evidence.unwrap();
        assert_eq!(r["fetch"], e["fetch"]);
    }
    let mut e = unknown();
    e["generation"]["policy"] = Value::Null;
    let result = produce(
        &codec,
        "fixture",
        e["identity"].clone(),
        e["generation"].clone(),
        ProducerClock {
            as_of: e["as_of_ts"].as_i64().unwrap(),
            fetched_at: None,
        },
        e["fetch"].clone(),
        &json!([]),
    );
    assert_eq!(
        result.error.as_deref(),
        Some("generation_unavailable:policy")
    );
}

#[tokio::test]
async fn n160a_production_actual_read_sources_retry_bounds() {
    use std::{
        collections::BTreeMap,
        sync::{Arc, Mutex},
    };
    for scenario in [
        "control",
        "stable_before",
        "stable_after",
        "double_after",
        "source",
        "calendar",
    ] {
        let dir = Temporary::new();
        let root = dir.path().to_str().unwrap();
        let day = chrono::NaiveDate::from_ymd_opt(2026, 9, 9).unwrap();
        let ledger = crate::data_integrity_ledger::MarketCalendarLedger {
            schema_version: 2,
            writer_revision: crate::data_integrity_ledger::HOLIDAY_WRITER_REVISION.into(),
            generated_at: "retry-fixture".into(),
            entries: vec![crate::candle_expectations::tests::ordinary(
                "kr", "krx", day,
            )],
        };
        let calendar = dir.path().join("shared/market-calendar/market-ledger.json");
        fs::create_dir_all(calendar.parent().unwrap()).unwrap();
        fs::write(&calendar, serde_json::to_vec(&ledger).unwrap()).unwrap();
        let csv = dir.path().join("candle-store/krx/1m/005930.csv");
        fs::create_dir_all(csv.parent().unwrap()).unwrap();
        let mut body = String::new();
        let start = chrono::DateTime::parse_from_rfc3339("2026-09-09T09:00:00+09:00")
            .unwrap()
            .timestamp();
        for n in 1..=3 {
            let mut row = crate::candle_csv::Row {
                candle: crate::candle::Candle {
                    ts: start + n * 60,
                    open: 100.,
                    high: 103.,
                    low: 99.,
                    close: 102.,
                    volume: 10.,
                },
                source: "ls".into(),
                price_basis: "adjusted".into(),
                proof_id: "a".repeat(64),
                row_hash: String::new(),
            };
            row.seal();
            body.push_str(&row.encode());
        }
        fs::write(&csv, &body).unwrap();
        let at = chrono::DateTime::parse_from_rfc3339("2026-09-09T12:00:00+09:00")
            .unwrap()
            .with_timezone(&chrono::Utc);
        let mut baseline =
            crate::store_routes::today::read_sources(root, None, "005930", "krx", at).await;
        assert_eq!(
            baseline["candles"].as_array().unwrap().len(),
            1,
            "{baseline}"
        );
        let acquired_source = baseline["source_generation"].clone();
        let counts = Arc::new(Mutex::new(BTreeMap::<String, usize>::new()));
        let capture = counts.clone();
        let guard = kr_test_hook(Box::new(move |_, phase| {
            let mut counts = capture.lock().unwrap();
            let count = counts.entry(phase.to_owned()).or_default();
            *count += 1;
            let replace = (phase == "before_evidence"
                && matches!(scenario, "stable_before" | "source" | "calendar"))
                || (phase == "after_evidence"
                    && (scenario == "double_after" || scenario == "stable_after" && *count == 1));
            if replace {
                let (path, bytes) = if scenario == "source" {
                    (&csv, body.as_bytes().to_vec())
                } else {
                    let mut changed = ledger.clone();
                    changed.generated_at = format!("replacement-{phase}-{count}");
                    if scenario == "calendar" {
                        changed.entries.clear();
                    }
                    (&calendar, serde_json::to_vec(&changed).unwrap())
                };
                let next = path.with_extension("replacement");
                fs::write(&next, bytes).unwrap();
                fs::rename(next, path).unwrap();
            }
        }));
        let mut result =
            crate::store_routes::today::read_sources(root, None, "005930", "krx", at).await;
        drop(guard);
        let positive = matches!(scenario, "control" | "stable_before" | "stable_after");
        assert_eq!(
            result.get("intraday_evidence").is_some(),
            positive,
            "{scenario}: {result}"
        );
        if !positive {
            assert_eq!(
                result["intraday_evidence_result"]["error"], "generation_changed",
                "{scenario}"
            );
        }
        assert_eq!(result["source_generation"], acquired_source, "{scenario}");
        for p in [&mut baseline, &mut result] {
            p.as_object_mut().unwrap().remove("intraday_evidence");
            p.as_object_mut()
                .unwrap()
                .remove("intraday_evidence_result");
        }
        assert_eq!(result, baseline, "base changed in {scenario}");
        let counts = counts.lock().unwrap();
        assert_eq!(counts.get("raw_read"), Some(&1), "{scenario}");
        assert_eq!(counts.get("provider_fetch"), Some(&1), "{scenario}");
        assert_eq!(
            counts.get("metadata_reload").copied().unwrap_or(0),
            usize::from(scenario != "control")
        );
        let expected = match scenario {
            "control" | "source" => 2,
            "stable_before" => 3,
            "calendar" => 1,
            _ => 4,
        };
        assert_eq!(counts.get("metadata_check"), Some(&expected), "{scenario}");
        eprintln!("retry_fixture={scenario} raw_read=1 provider_entry=1 actual_broker_send=0 reload={} metadata_checks={expected}", usize::from(scenario!="control"));
    }
}
