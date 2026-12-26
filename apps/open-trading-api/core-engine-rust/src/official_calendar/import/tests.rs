use super::*;
use crate::candle_expectations::{
    DateRange, ExpectationEngine, LedgerCalendar, PeriodOutcome, PeriodState, SlotOutcome,
};
use std::fs;

fn write(path: impl AsRef<Path>, v: &Value) {
    fs::create_dir_all(path.as_ref().parent().unwrap()).unwrap();
    fs::write(path, serde_json::to_vec(v).unwrap()).unwrap();
}
fn fixture() -> (crate::test_temp::TestTempDir, Value, Bundle) {
    let root = crate::test_temp::TestTempDir::new("calimp");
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
    let context = crate::us_session_authority::desk_context(root.to_str().unwrap(),"NAS",
        timestamp(&json!("2026-11-27T06:00:00Z")).unwrap().timestamp(),&["2026-11-27".into()]).unwrap();
    assert_eq!(context.authority.state,"unknown");
    assert_eq!(context.authority.reason,"import_session_unverified");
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

/// Installs a new bundle whose `file_year` calendar file carries a krx row for
/// `day`. With `scope_checked`, the krx scope of `day`'s own year is made valid
/// at that time (added when the manifest has none), otherwise it is untouched.
fn install_krx_row(
    root: &Path,
    day: &str,
    file_year: i32,
    scope_checked: Option<DateTime<Utc>>,
) -> Bundle {
    let mut state: Value = serde_json::from_slice(&fs::read(root.join(STORE).join("state.json")).unwrap()).unwrap();
    let cur = root.join(STORE).join("bundles").join(text(&state["current"]["bundle"]));
    let mut manifest: Value = serde_json::from_slice(&fs::read(cur.join("manifest.json")).unwrap()).unwrap();
    let rows_of = |name: &str| -> Vec<Value> {
        fs::read(cur.join(name)).map(|raw| serde_json::from_slice(&raw).unwrap()).unwrap_or_default()
    };
    let mut row = rows_of("calendar-2026.json")
        .into_iter()
        .find(|r| r["venue"] == "krx" && r["date"] == "20261012")
        .unwrap();
    row["date"] = json!(day);
    let name = format!("calendar-{file_year}.json");
    let mut rows = rows_of(&name);
    rows.push(row);
    let raw = serde_json::to_vec(&rows).unwrap();
    let files = manifest["files"].as_array_mut().unwrap();
    match files.iter_mut().find(|f| f["path"] == name.as_str()) {
        Some(f) => f["sha256"] = json!(hash(&raw)),
        None => files.push(json!({"path": name, "year": file_year, "sha256": hash(&raw)})),
    }
    if let Some(checked) = scope_checked {
        let year: i32 = day[..4].parse().unwrap();
        let scopes = manifest["scopes"].as_array_mut().unwrap();
        if !scopes.iter().any(|s| s["venue"] == "krx" && s["year"] == year) {
            let mut s = scopes.iter().find(|s| s["venue"] == "krx").unwrap().clone();
            s["year"] = json!(year);
            scopes.push(s);
        }
        for s in scopes.iter_mut().filter(|s| s["venue"] == "krx" && s["year"] == year) {
            s["last_checked_at"] = json!(checked.to_rfc3339());
        }
    }
    let manifest_raw = serde_json::to_vec(&manifest).unwrap();
    let id = hash(&manifest_raw);
    let dir = root.join(STORE).join("bundles").join(&id);
    fs::create_dir_all(&dir).unwrap();
    for f in arr(&manifest["files"]) {
        let path = text(&f["path"]);
        if path != name {
            fs::copy(cur.join(path), dir.join(path)).unwrap();
        }
    }
    fs::write(dir.join(&name), &raw).unwrap();
    fs::write(dir.join("manifest.json"), manifest_raw).unwrap();
    state["current"]["bundle"] = json!(id);
    state["current"]["files"][&name] = json!(hash(&raw));
    write(root.join(STORE).join("state.json"), &state);
    Bundle::load(root).unwrap()
}

/// Rebuilds the shared v1 reader fixture as a v2 publication: rows drop
/// `sources`, scopes drop the v1-only evidence fields and gain `basis`, and the
/// manifest carries the v2 library/cross-check evidence. Installs it through the
/// producer path, so the reader accepts the real v2 envelope.
fn install_v2_bundle(root: &Path, generation: &str) -> Bundle {
    let state: Value =
        serde_json::from_slice(&fs::read(root.join(STORE).join("state.json")).unwrap()).unwrap();
    let cur = root.join(STORE).join("bundles").join(text(&state["current"]["bundle"]));
    let mut manifest: Value =
        serde_json::from_slice(&fs::read(cur.join("manifest.json")).unwrap()).unwrap();
    manifest["schema_version"] = json!(2);
    manifest["generation_id"] = json!(generation);
    manifest["library_versions"] = json!({"holidays": "0.60.0"});
    manifest["cross_check"] = json!({"venues": ["nyse", "nasdaq"], "result": "agree"});
    for scope in manifest["scopes"].as_array_mut().unwrap() {
        let s = scope.as_object_mut().unwrap();
        for key in [
            "evidence_generation",
            "unpublished",
            "unpublished_evidence",
            "annual_evidence",
            "source_manifest_sha256",
        ] {
            s.remove(key);
        }
        s.insert("basis".into(), json!("library_rules"));
    }
    let mut files = BTreeMap::new();
    for f in arr(&manifest["files"]) {
        let name = text(&f["path"]).to_string();
        let mut rows: Vec<Value> =
            serde_json::from_slice(&fs::read(cur.join(&name)).unwrap()).unwrap();
        for row in rows.iter_mut() {
            row.as_object_mut().unwrap().remove("sources");
        }
        files.insert(name, serde_json::to_vec(&rows).unwrap());
    }
    for f in manifest["files"].as_array_mut().unwrap() {
        f["sha256"] = json!(hash(&files[text(&f["path"])]));
    }
    let raw = serde_json::to_vec(&manifest).unwrap();
    let now = Utc::now();
    let mut state = json!({"schema_version":1});
    producer::record_manifest(&mut state, &manifest, &raw, now);
    producer::install(root, &mut state, &manifest, &raw, &files, now).unwrap();
    Bundle::load(root).unwrap()
}

#[test]
fn import_accepts_v2_and_keeps_v1_while_rejecting_other_schema_versions() {
    let (root, v, b) = fixture();
    let now = timestamp(&v["now"]).unwrap();
    // The retained v1 bundle keeps replaying exactly as before.
    assert!(b.entry(&select(&v, "krx", "20261012"), now).is_ok());
    // Only integer versions 1|2 are accepted by the reader.
    let mut v3 = b.manifest.clone();
    v3["schema_version"] = json!(3);
    let raw = serde_json::to_vec(&v3).unwrap();
    let id = hash(&raw);
    let dir = root.join(STORE).join("bundles").join(&id);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("manifest.json"), &raw).unwrap();
    let mut state = b.state.clone();
    state["current"]["bundle"] = json!(id);
    assert!(Bundle::with_state(&root, state).is_err());
    // v2 install publishes and replays; the scope basis becomes source grades.
    let v2 = install_v2_bundle(&root, "G2-v2");
    let at = Utc::now();
    let (row, _) = v2.projection("kr", "krx", "20261012", at).unwrap();
    assert_eq!(row["proof"]["source_grades"], json!({"krx": "library_rules"}));
    let e = v2.entry(&row, at).unwrap();
    assert!(admitted_at(&e, at));
    save(&root, &ledger(vec![e]));
    let read = ledger::load_market_calendar(root.to_str().unwrap()).unwrap();
    assert_eq!(read.entries[0].state, CalendarState::ConfirmedOpen);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn import_v2_us_held_without_unpublished_fails_closed() {
    let (root, _v, _b) = fixture();
    install_v2_bundle(&root, "G2-held");
    let b = Bundle::load(&root).unwrap();
    // A v2 annual hold omits `unpublished`, so the published peer must not be
    // used: the US date stays unverified instead of borrowing NYSE.
    let err = b
        .projection("us", "regular", "20270105", Utc::now())
        .unwrap_err()
        .to_string();
    assert!(err.contains("held/stale/absent"), "{err}");
    let read = ledger::load_market_calendar(root.to_str().unwrap()).unwrap();
    let held = read
        .entries
        .iter()
        .find(|e| e.market == "us" && e.date == "20270105")
        .unwrap();
    assert_eq!(held.state, CalendarState::Unverified);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn import_freshness_warning_expiry_and_held_cache_invalidation() {
    let (root, v, b) = fixture();
    let now = timestamp(&v["now"]).unwrap();
    let mut e = b.entry(&select(&v, "krx", "20261012"), now).unwrap();
    e.date = (now + chrono::Duration::days(30)).format("%Y%m%d").to_string();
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
    assert!(expires(&e).is_some_and(|expiry| expiry > now.timestamp() && expiry <= at.timestamp() + EXPIRE + 1));
    e.date = "20261012".into();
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
    // Use a future coordinate for expiration; past rows now have no deadline.
    let day = (Utc::now() + chrono::Duration::days(30)).format("%Y%m%d").to_string();
    let day_year: i32 = day[..4].parse().unwrap();
    let aged_bundle = install_krx_row(&root, &day, day_year, Some(soon));
    let (row, _) = aged_bundle.projection("kr", "krx", &day, Utc::now()).unwrap();
    let aged = aged_bundle.entry(&row, Utc::now()).unwrap();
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

fn c1_fixture() -> (crate::test_temp::TestTempDir, ledger::MarketCalendarLedger) {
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

#[test]
fn producer_switch_failure_retention_and_legacy_reconcile_guard() {
    let (root, v, b) = fixture();
    let now = timestamp(&v["now"]).unwrap();
    let mut frozen = json!({"kind":FROZEN,"cutoff":"20260101","migrated_at":now.to_rfc3339(),
        "original_binding_raw":"{}","original_binding_sha256":hash(b"{}"),
        "slot_contract_sha256":Contract::load().unwrap().sha256,
        "entries":[{"kind":FROZEN,"projection":{"market":"kr","venue":"nxt","date":"20251231","state":"confirmed_closed"},
        "resolved_windows":[],"resolved_close":null}]});
    frozen["content_sha256"]=json!(sha(&frozen)); write(root.join(FREEZE),&frozen);
    let mut m = b.manifest.clone();
    let mut files = BTreeMap::new();
    for f in arr(&m["files"]) {
        files.insert(text(&f["path"]).to_string(),fs::read(root.join(STORE).join("bundles").join(text(&b.state["current"]["bundle"])).join(text(&f["path"]))).unwrap());
    }
    // Full domestic year composition: one known open week, all other dates closed.
    let mut rows: Vec<Value> = serde_json::from_slice(&files["calendar-2026.json"]).unwrap();
    let mut day = date("20260101").unwrap();
    while day.year() == 2026 {
        let d=day.format("%Y%m%d").to_string();
        for venue in ["krx","nxt"] {
            if !rows.iter().any(|r|r["venue"]==venue && r["date"]==d) {
                rows.push(json!({"date":d,"venue":venue,"status":"closed","sessions":[]}));
            }
        }
        day=day.succ_opt().unwrap();
    }
    files.insert("calendar-2026.json".into(),serde_json::to_vec(&rows).unwrap());
    for f in m["files"].as_array_mut().unwrap() { f["sha256"]=json!(hash(&files[text(&f["path"])])); }
    m["generation_id"]=json!("P3-new");
    let raw=serde_json::to_vec(&m).unwrap(); let mut state=b.state.clone();
    producer::record_manifest(&mut state,&m,&raw,now);
    producer::install(&root,&mut state,&m,&raw,&files,now).unwrap();
    let first=fs::read(ledger_path(&root)).unwrap();
    let clock=state["current"]["downloaded_at"].clone();
    producer::install(&root,&mut state,&m,&raw,&files,now+chrono::Duration::minutes(1)).unwrap();
    assert_eq!(state["current"]["downloaded_at"],clock,"C3 redownload proof stable");
    let old=ledger::load_market_calendar(root.to_str().unwrap()).unwrap();
    assert!(old.entries.iter().filter(|e|e.venue=="krx").all(super::super::admitted));
    let bytes=fs::read(ledger_path(&root)).unwrap();
    ledger::reconcile_market_calendar(root.to_str().unwrap(),now).unwrap();
    assert_eq!(fs::read(ledger_path(&root)).unwrap(),bytes,"C2 no legacy writes");
    let rt=tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    for (frame,label) in [("W","20261012"),("M","20261001"),("Y","20260101")] {
        let response=crate::market_calendar_response(root.to_str().unwrap(),&crate::MarketCalendarQuery {
            market:"kr".into(),venue:Some("krx".into()),date:label.into(),timeframe:Some(frame.into())},
            timestamp(&json!("2026-12-31T23:00:00Z")).unwrap());
        let raw=rt.block_on(axum::body::to_bytes(response.into_body(),1<<20)).unwrap();
        let value:Value=serde_json::from_slice(&raw).unwrap();
        assert_eq!(value["target_period_closed"],true,"{frame}: {value}");
    }
    let current=state["current"].clone();
    m["generation_id"]=json!("P3-broken");m["scopes"][0]["validity"]=json!("held");
    let raw=serde_json::to_vec(&m).unwrap();producer::record_manifest(&mut state,&m,&raw,now);
    write(root.join(STORE).join("state.json"),&state);
    files.insert("calendar-2026.json".into(),b"corrupt".to_vec());
    assert!(producer::install(&root,&mut state,&m,&raw,&files,now).is_err());
    assert_eq!(state["current"],current);assert_eq!(fs::read(ledger_path(&root)).unwrap(),bytes);
    assert!(ledger::market_date_entry(root.to_str().unwrap(),"kr","krx","20261012").is_err());
    assert!(ledger::market_date_entry(root.to_str().unwrap(),"kr","nxt","20261012").is_ok());
    assert!(first.len()>1000);
    let base=timestamp(&json!("2026-10-18T21:29:00Z")).unwrap();
    assert_eq!(producer::next_fetch(base),base+chrono::Duration::minutes(5));
    // Optional read-only public bundle input; all writes stay in the isolated output.
    if let Ok(store)=std::env::var("CALIMP_TEST_PUBLIC_STORE") {
        let store=std::path::PathBuf::from(store);
        let source:Value=serde_json::from_slice(&fs::read(store.join("state.json")).unwrap()).unwrap();
        let dir=store.join("bundles").join(text(&source["current"]["bundle"]));
        let raw=fs::read(dir.join("manifest.json")).unwrap();
        let manifest:Value=serde_json::from_slice(&raw).unwrap();
        let files=arr(&manifest["files"]).iter().map(|f| {
            (text(&f["path"]).to_string(),fs::read(dir.join(text(&f["path"]))).unwrap())
        }).collect();
        let out=std::path::PathBuf::from(std::env::var("CALIMP_TEST_EXPORT").unwrap());
        assert!(!out.exists(),"isolated export must be new");
        assert!(!out.join(FREEZE).exists());
        let mut state=json!({"schema_version":1});
        producer::record_manifest(&mut state,&manifest,&raw,now);
        producer::install(&out,&mut state,&manifest,&raw,&files,now).unwrap();
        let replay=ledger::load_market_calendar(out.to_str().unwrap()).unwrap();
        let summary=json!({"generation":state["current"],"rows":replay.entries.len(),
            "admitted":replay.entries.iter().filter(|e|super::super::admitted(e)).count(),
            "readiness":super::super::readiness(&out)});
        write(out.join("isolated-result.json"),&summary);
        write(out.join("rust-readiness.json"),&super::super::readiness(&out));
        println!("public isolated replay: {summary}");
    }
    fs::remove_dir_all(root).unwrap();
}

fn empty_history(root: &Path) {
    let mut f = json!({"kind":FROZEN,"cutoff":"20260101","migrated_at":"2026-01-01T00:00:00Z",
        "original_binding_raw":"{}","original_binding_sha256":hash(b"{}"),
        "slot_contract_sha256":Contract::load().unwrap().sha256,"entries":[]});
    f["content_sha256"] = json!(sha(&f));
    write(root.join(FREEZE), &f);
}

mod f1;
mod f2;
mod bootstrap;

#[test]
fn import_year_rollover_requires_next_year_scope_with_fixed_clock() {
    use chrono::TimeZone;
    let now = Utc.with_ymd_and_hms(2026, 12, 3, 0, 0, 0).unwrap();
    let day = "20270102";
    // Each case gets a fresh fixture; the download clock is pinned too so
    // nothing depends on the wall clock.
    let pinned = || {
        let (root, _v, b) = fixture();
        let state_path = root.join(STORE).join("state.json");
        let mut state: Value = serde_json::from_slice(&fs::read(&state_path).unwrap()).unwrap();
        state["current"]["downloaded_at"] = json!(now.to_rfc3339());
        write(&state_path, &state);
        (root, b)
    };
    // The 2027 row sits in the 2026 file and krx-2027 has no scope: fail closed.
    let (root, b) = pinned();
    let held = install_krx_row(&root, day, 2026, None);
    let err = held.projection("kr", "krx", day, now).unwrap_err().to_string();
    assert!(err.contains("held/stale/absent"), "{err}");
    assert!(b.projection("kr", "krx", day, now).is_err());
    fs::remove_dir_all(root).unwrap();
    // calendar-2027.json plus a valid krx-2027 scope admits it, then it expires.
    let (root, _b) = pinned();
    let ok = install_krx_row(&root, day, 2027, Some(now));
    let (row, _) = ok.projection("kr", "krx", day, now).unwrap();
    assert!(ok.entry(&row, now).is_ok());
    let later = Utc.with_ymd_and_hms(2026, 12, 10, 0, 0, 5).unwrap();
    let err = ok.projection("kr", "krx", day, later).unwrap_err().to_string();
    assert!(err.contains("expired"), "{err}");
    fs::remove_dir_all(root).unwrap();
}
