use super::*;
use crate::candle_expectations::{
    DateRange, ExpectationEngine, LedgerCalendar, PeriodOutcome, PeriodState, SlotOutcome,
};
use std::fs;

fn write(path: impl AsRef<Path>, v: &Value) {
    fs::create_dir_all(path.as_ref().parent().unwrap()).unwrap();
    fs::write(path, serde_json::to_vec(v).unwrap()).unwrap();
}
fn fixture() -> (std::path::PathBuf, Value, Bundle) {
    let root = std::env::temp_dir().join(format!(
        "calimp-{}-{}",
        std::process::id(),
        Utc::now().timestamp_nanos_opt().unwrap()
    ));
    let mut v: Value = serde_json::from_slice(
        &fs::read(
            calendar_contract::contract_dir()
                .join("fixtures/market-calendar/import-reader-v1.json"),
        )
        .unwrap(),
    )
    .unwrap();
    for (path, raw) in v["files"].as_object().unwrap() {
        let path = root.join(STORE).join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text(raw)).unwrap();
    }
    let b = Bundle::load(&root).unwrap();
    // First check the exact Python vectors, then move only publication clocks
    // so consumer tests do not become stale seven days after fixture creation.
    for r in arr(&v["entries"]) {
        let result = b.entry(r, timestamp(&v["now"]).unwrap());
        if r["state"] == "unverified" {
            assert!(result.is_err(), "{r}");
        } else {
            result.unwrap();
        }
    }
    let now = Utc::now();
    let checked = (now - chrono::Duration::hours(1)).to_rfc3339();
    let mut manifest = b.manifest.clone();
    for scope in manifest["scopes"].as_array_mut().unwrap() {
        scope["last_checked_at"] = json!(checked);
    }
    let raw = serde_json::to_vec(&manifest).unwrap();
    let id = hash(&raw);
    let dir = root.join(STORE).join("bundles").join(&id);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("manifest.json"), raw).unwrap();
    for f in arr(&manifest["files"]) {
        fs::copy(
            root.join(STORE)
                .join("bundles")
                .join(text(&b.state["current"]["bundle"]))
                .join(text(&f["path"])),
            dir.join(text(&f["path"])),
        )
        .unwrap();
    }
    let mut state = b.state.clone();
    state["current"]["bundle"] = json!(id);
    state["current"]["downloaded_at"] = json!(now.to_rfc3339());
    write(root.join(STORE).join("state.json"), &state);
    v["now"] = json!(now.to_rfc3339());
    for r in v["entries"].as_array_mut().unwrap() {
        if r["state"] != "unverified" {
            r["proof"]["downloaded_at"] = json!(now.to_rfc3339());
        }
    }
    let b = Bundle::load(&root).unwrap();
    (root, v, b)
}
fn ledger(entries: Vec<MarketCalendarEntry>) -> ledger::MarketCalendarLedger {
    ledger::MarketCalendarLedger {
        schema_version: 3,
        writer_revision: "source-checkout".into(),
        generated_at: "fixture".into(),
        entries,
    }
}
fn ledger_path(root: &Path) -> std::path::PathBuf {
    root.join("shared/market-calendar/market-ledger.json")
}
fn save(root: &Path, l: &ledger::MarketCalendarLedger) {
    write(ledger_path(root), &serde_json::to_value(l).unwrap());
}
fn engine(root: &Path) -> ExpectationEngine<LedgerCalendar> {
    ExpectationEngine::with_calendar(
        LedgerCalendar::load(root, Contract::load().unwrap()).unwrap(),
        &calendar_contract::contract_dir(),
        0,
    )
    .unwrap()
}
fn select(v: &Value, venue: &str, date: &str) -> Value {
    arr(&v["entries"])
        .iter()
        .find(|e| e["venue"] == venue && e["date"] == date)
        .unwrap()
        .clone()
}

#[test]
fn import_accepts_shared_python_vectors_and_consumers() {
    let (root, v, b) = fixture();
    let now = timestamp(&v["now"]).unwrap();
    let mut entries = vec![];
    for r in arr(&v["entries"]) {
        if r["state"] == "unverified" {
            assert!(b.entry(r, now).is_err(), "{r}");
            continue;
        }
        let e = b.entry(r, now).unwrap_or_else(|e| panic!("{r}: {e:#}"));
        assert!(admitted_at(&e, now));
        entries.push(e);
    }
    save(&root, &ledger(entries));
    let read = ledger::load_market_calendar(root.to_str().unwrap()).unwrap();
    assert!(read.entries.iter().all(super::super::admitted));
    assert_eq!(super::super::readiness(&root)["status"], "ready");
    assert!(
        ledger::market_date_entry(root.to_str().unwrap(), "kr", "nxt", "20260102").is_ok(),
        "new NXT proof requires no C1 binding"
    );
    assert!(
        ledger::market_boundary_entry(root.to_str().unwrap(), "us", "regular", "20261127").is_ok()
    );
    let e = engine(&root);
    for (session, day) in [
        ("J", "20260102"),
        ("NX", "20260102"),
        ("regular", "20261127"),
        ("premarket", "20261127"),
        ("after", "20261127"),
    ] {
        assert!(
            matches!(
                e.expected_slots(session, date(day).unwrap(), "1m").unwrap(),
                SlotOutcome::Available { .. }
            ),
            "{session}/{day}"
        );
    }
    assert!(matches!(
        e.expected_slots("daytime", date("20261127").unwrap(), "1m")
            .unwrap(),
        SlotOutcome::Unavailable { .. }
    ));
    let nxt = ledger::market_date_entry(root.to_str().unwrap(), "kr", "nxt", "20260102").unwrap();
    assert!(!windows(&nxt, &Contract::load().unwrap())
        .unwrap()
        .iter()
        .any(|w| w.code == "pre"));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn conversion_mismatch_and_missing_bundle_isolate_dates() {
    let (root, v, b) = fixture();
    let now = timestamp(&v["now"]).unwrap();
    let good = b.entry(&select(&v, "krx", "20261012"), now).unwrap();
    let mut bad = b.entry(&select(&v, "nxt", "20261012"), now).unwrap();
    bad.proof.official.as_mut().unwrap().entry["projection"]["windows"][0]["end"] =
        json!("08:49:00");
    // Even recomputing the local proof ID cannot hide a projection error.
    bad.proof.proof_id = sha(&bad.proof.official.as_ref().unwrap().entry);
    save(&root, &ledger(vec![good.clone(), bad]));
    let l = ledger::load_market_calendar(root.to_str().unwrap()).unwrap();
    assert_eq!(l.entries[0], good);
    assert_eq!(l.entries[1].state, CalendarState::Unverified);
    assert!(ledger::market_date_entry(root.to_str().unwrap(), "kr", "nxt", "20261012").is_err());
    // Source row hash tampering is rejected independently of file integrity.
    let mut r = select(&v, "krx", "20261012");
    r["proof"]["source_row_sha256"][0] = json!("0".repeat(64));
    assert!(b.entry(&r, now).is_err());
    fs::remove_dir_all(root.join(STORE).join("bundles")).unwrap();
    let l = ledger::load_market_calendar(root.to_str().unwrap()).unwrap();
    assert!(l
        .entries
        .iter()
        .all(|e| e.state == CalendarState::Unverified));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn import_freshness_warning_expiry_and_held_cache_invalidation() {
    let (root, v, b) = fixture();
    let now = timestamp(&v["now"]).unwrap();
    let e = b.entry(&select(&v, "krx", "20261012"), now).unwrap();
    let at = timestamp(&e.proof.official.as_ref().unwrap().entry["last_valid_checked_at"]).unwrap();
    assert_eq!(health(&e, at + chrono::Duration::hours(48))["stale"], false);
    assert_eq!(
        health(
            &e,
            at + chrono::Duration::hours(48) + chrono::Duration::seconds(1)
        )["stale"],
        true
    );
    assert!(admitted_at(&e, at + chrono::Duration::days(7)));
    assert!(!admitted_at(
        &e,
        at + chrono::Duration::days(7) + chrono::Duration::seconds(1)
    ));
    assert_eq!(expires(&e), Some(at.timestamp() + EXPIRE + 1));
    let nxt = b.entry(&select(&v, "nxt", "20261012"), now).unwrap();
    save(&root, &ledger(vec![e, nxt]));
    assert!(ledger::load_market_calendar(root.to_str().unwrap())
        .unwrap()
        .entries
        .iter()
        .all(super::super::admitted));
    let mut state = b.state.clone();
    state["pending_downgrades"]["krx-2026"] = json!({"validity":"held","included":true});
    write(root.join(STORE).join("state.json"), &state);
    let l = ledger::load_market_calendar(root.to_str().unwrap()).unwrap();
    assert_eq!(l.entries[0].state, CalendarState::Unverified);
    assert!(super::super::admitted(&l.entries[1]));
    assert_eq!(super::super::readiness(&root)["unverified"], 1);
    // A completely unchanged file set still expires a cached confirmed row.
    let mut manifest = b.manifest.clone();
    let soon = Utc::now() - chrono::Duration::days(7) + chrono::Duration::seconds(2);
    for scope in manifest["scopes"].as_array_mut().unwrap() {
        if scope["venue"] == "krx" {
            scope["last_checked_at"] = json!(soon.to_rfc3339());
        }
    }
    let raw = serde_json::to_vec(&manifest).unwrap();
    let id = hash(&raw);
    let dir = root.join(STORE).join("bundles").join(&id);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("manifest.json"), raw).unwrap();
    for f in arr(&manifest["files"]) {
        fs::copy(
            root.join(STORE)
                .join("bundles")
                .join(text(&b.state["current"]["bundle"]))
                .join(text(&f["path"])),
            dir.join(text(&f["path"])),
        )
        .unwrap();
    }
    state = b.state.clone();
    state["current"]["bundle"] = json!(id);
    write(root.join(STORE).join("state.json"), &state);
    let aged = Bundle::load(&root)
        .unwrap()
        .entry(&select(&v, "krx", "20261012"), Utc::now())
        .unwrap();
    save(&root, &ledger(vec![aged]));
    assert!(super::super::admitted(
        &ledger::load_market_calendar(root.to_str().unwrap())
            .unwrap()
            .entries[0]
    ));
    std::thread::sleep(std::time::Duration::from_secs(4));
    assert_eq!(
        ledger::load_market_calendar(root.to_str().unwrap())
            .unwrap()
            .entries[0]
            .state,
        CalendarState::Unverified
    );
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn import_period_closure_and_scheduler_boundary_wait() {
    let (root, v, b) = fixture();
    let now = timestamp(&v["now"]).unwrap();
    save(
        &root,
        &ledger(
            arr(&v["entries"])
                .iter()
                .filter(|r| r["state"] != "unverified")
                .map(|r| b.entry(r, now).unwrap())
                .collect(),
        ),
    );
    let e = engine(&root);
    let day = date("20261012").unwrap();
    let range = DateRange {
        start: day,
        end: day,
        as_of: now,
    };
    for (session, venue) in [("J", "krx"), ("NX", "nxt"), ("regular", "regular")] {
        let result = e.expected_periods(session, venue, "W", range).unwrap();
        let PeriodOutcome::Available { periods, .. } = result else {
            panic!("{result:?}")
        };
        assert_eq!(periods[0].state, PeriodState::Closed);
        assert_eq!(periods[0].last_trading_date, date("20261016").unwrap());
    }
    let mut l = ledger::load_market_calendar(root.to_str().unwrap()).unwrap();
    l.entries
        .iter_mut()
        .find(|e| e.venue == "nxt" && e.date == "20261016")
        .unwrap()
        .proof
        .proof_id = "wrong".into();
    save(&root, &l);
    let result = engine(&root)
        .expected_periods("NX", "nxt", "W", range)
        .unwrap();
    assert!(matches!(
        crate::candle_due::Decision::from_outcome(result),
        crate::candle_due::Decision::BoundaryWaitCalendar { .. }
    ));
    fs::remove_dir_all(root).unwrap();
}

fn c1_fixture() -> (std::path::PathBuf, ledger::MarketCalendarLedger) {
    let (root, p) = super::super::tests::fixture();
    let mut binding = json!({"schema_version":4,"mode":"official","producer_revision":"source-checkout",
        "reader_revisions":{"rust":"source-checkout","go":"source-checkout"},"verified_at":"2026-10-14T00:00:00Z"});
    assert_eq!(p["wire"]["producer_revision"], "source-checkout");
    for (field, file) in [
        ("candle_slot_contract_sha256", "candle-slot-contract.json"),
        ("schedule_contract_sha256", "domestic-session-contract.json"),
        ("official_schema_sha256", "official-calendar-v1.schema.json"),
    ] {
        binding[field] = json!(hash(
            &fs::read(calendar_contract::contract_dir().join(file)).unwrap()
        ));
    }
    write(
        root.join("shared/market-calendar/nxt-cutover.json"),
        &binding,
    );
    let c = OfficialCalendar::load(&root).unwrap();
    let entries = c
        .entries
        .keys()
        .filter(|(_, d)| d.as_str() >= "20250101" && d.as_str() < "20260101")
        .map(|(venue, day)| c.ledger_entry(venue, day, Utc::now()).unwrap())
        .collect();
    let l = ledger(entries);
    save(&root, &l);
    (root, l)
}
fn period_values(root: &Path) -> Vec<Value> {
    let e = engine(root);
    let d = date("20251222").unwrap();
    ["W", "M", "Y"]
        .iter()
        .map(|tf| {
            let r = e
                .expected_periods(
                    "J",
                    "krx",
                    tf,
                    DateRange {
                        start: d,
                        end: d,
                        as_of: Utc::now(),
                    },
                )
                .unwrap();
            match r {
                PeriodOutcome::Available { periods, .. } => json!(periods),
                PeriodOutcome::Unavailable { reason, .. } => json!(reason),
                other => panic!("{other:?}"),
            }
        })
        .collect()
}
#[test]
fn frozen_roundtrip_preserves_legacy_values_without_c1_or_binding() {
    if calendar_contract::revision() != "source-checkout" {
        let name="official_calendar::import::tests::frozen_roundtrip_preserves_legacy_values_without_c1_or_binding";
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", name, "--nocapture"])
            .env("IMAGE_REVISION", "source-checkout")
            .output()
            .unwrap();
        print!("{}", String::from_utf8_lossy(&output.stdout));
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        return;
    }
    let (root, original) = c1_fixture();
    let before = ledger::load_market_calendar(root.to_str().unwrap()).unwrap();
    assert_eq!(
        serde_json::to_value(&before).unwrap(),
        serde_json::to_value(&original).unwrap(),
        "P2 leaves existing wire and judgments unchanged"
    );
    let periods = period_values(&root);
    let (import_root, v, b) = fixture();
    let imported = b
        .entry(
            &select(&v, "krx", "20261012"),
            timestamp(&v["now"]).unwrap(),
        )
        .unwrap();
    let mut mixed = before.clone();
    mixed.entries.push(imported);
    previous_reader::replay(&root, &mut mixed).unwrap();
    assert_eq!(&mixed.entries[..before.entries.len()], &before.entries);
    assert_eq!(
        mixed.entries.last().unwrap().state,
        CalendarState::Unverified,
        "old replay quarantines only the imported row"
    );
    fs::remove_dir_all(import_root).unwrap();
    let original_bytes = fs::read(ledger_path(&root)).unwrap();
    let out = root.with_extension("frozen-output");
    let count = freeze(&root, &out).unwrap();
    assert_eq!(count, before.entries.len());
    assert_eq!(
        fs::read(ledger_path(&root)).unwrap(),
        original_bytes,
        "migration never writes source"
    );
    fs::copy(out.join("frozen-history.json"), root.join(FREEZE)).unwrap();
    fs::copy(out.join("market-calendar-ledger.json"), ledger_path(&root)).unwrap();
    fs::remove_dir_all(root.join("nxt-archiver")).unwrap();
    fs::remove_file(root.join("shared/market-calendar/nxt-cutover.json")).unwrap();
    let after = ledger::load_market_calendar(root.to_str().unwrap()).unwrap();
    let c = Contract::load().unwrap();
    for (a, b) in before.entries.iter().zip(&after.entries) {
        assert_eq!(
            (&a.market, &a.venue, &a.date, a.state),
            (&b.market, &b.venue, &b.date, b.state)
        );
        assert_eq!(super::super::close(a).ok(), super::super::close(b).ok());
        let win = |e| {
            super::super::windows(e, &c).ok().map(|ws| {
                ws.iter()
                    .map(|w| (&w.code, w.start, w.end, &w.emission))
                    .map(|w| format!("{w:?}"))
                    .collect::<Vec<_>>()
            })
        };
        assert_eq!(win(a), win(b), "{}/{}", a.venue, a.date);
    }
    assert_eq!(period_values(&root), periods);
    let mut previous = after.clone();
    previous_reader::replay(&root, &mut previous).unwrap();
    assert!(
        previous
            .entries
            .iter()
            .all(|e| e.state == CalendarState::Unverified),
        "previous reader withholds new frozen proofs"
    );
    // Frozen history has no freshness deadline; removing its file revokes just its rows.
    assert!(after
        .entries
        .iter()
        .filter(|e| e.state != CalendarState::Unverified)
        .all(|e| admitted_at(e, Utc::now() + chrono::Duration::days(3650))));
    fs::remove_file(root.join(FREEZE)).unwrap();
    assert!(ledger::load_market_calendar(root.to_str().unwrap())
        .unwrap()
        .entries
        .iter()
        .all(|e| e.state == CalendarState::Unverified));
    fs::remove_dir_all(root).unwrap();
    fs::remove_dir_all(out).unwrap();
}

// Freeze the previous replay algorithm, so rollback behavior is exercised rather
// than inferred from the new reader's error labels. C1 loader/helpers are unchanged.
mod previous_reader {
    use super::super::super::*;
    include!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../contracts/fixtures/market-calendar/legacy-replay-bcda3686.rs"
    ));
}
