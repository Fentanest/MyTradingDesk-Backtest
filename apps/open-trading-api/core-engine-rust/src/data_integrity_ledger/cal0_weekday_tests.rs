//! CAL-0b: retained production rows/projection, no provider or service access.
use super::*;
use crate::candle_due::BoundaryPlan;

pub(crate) fn install(root: &Path) {
    let fixtures = calendar_contract::contract_dir().join("fixtures");
    let fixture = fixtures.join("cal0-weekday");
    for dir in [
        fixtures.join("nxt-calendar/calendar-raw"),
        fixture.join("calendar-raw"),
    ] {
        for item in fs::read_dir(dir).unwrap() {
            let item = item.unwrap();
            let target = root
                .join("nxt-archiver/calendar-raw")
                .join(item.file_name());
            fs::create_dir_all(target.parent().unwrap()).unwrap();
            fs::copy(item.path(), target).unwrap();
        }
    }
    for symbol in CALENDAR_EVIDENCE_INDEX_SYMBOLS {
        let path = root.join(format!("candle-store/index/krx/D/{symbol}.csv"));
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::copy(fixture.join(format!("{symbol}.csv")), path).unwrap();
    }
    // Reconcile requires both unrelated US seed files; empty is an explicit
    // fixture input, never an assertion about production US coverage.
    for symbol in ["SPI@SPX", "DJI@DJI"] {
        let path = root.join(format!("candle-store/index/us/D/{symbol}.csv"));
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "").unwrap();
    }
    fs::copy(
        fixture.join("calendar-rule-projection.json"),
        root.join("nxt-archiver/calendar-rule-projection.json"),
    )
    .unwrap();
    let ledger = market_ledger_path(root);
    fs::create_dir_all(ledger.parent().unwrap()).unwrap();
    fs::copy(fixture.join("market-ledger-before.json"), ledger).unwrap();
}

pub(crate) fn now() -> DateTime<Utc> {
    DateTime::parse_from_rfc3339("2026-09-23T16:20:00+09:00")
        .unwrap()
        .with_timezone(&Utc)
}

fn krx<'a>(ledger: &'a MarketCalendarLedger, date: &str) -> &'a MarketCalendarEntry {
    ledger
        .entries
        .iter()
        .find(|e| e.market == "kr" && e.venue == "krx" && e.date == date)
        .unwrap()
}

#[test]
fn cal0_production_intersection_reconciles_dates_without_confirming_hours() {
    let root = tests::temp_root("cal0-production");
    install(&root);
    let before = load_market_calendar(root.to_str().unwrap()).unwrap();
    assert_eq!(before.generated_at, "2026-09-26T15:34:50.734051666+00:00");
    let intersection = index_intersection(
        &CALENDAR_EVIDENCE_INDEX_SYMBOLS
            .map(|s| root.join(format!("candle-store/index/krx/D/{s}.csv"))),
        None,
    )
    .unwrap();
    assert_eq!(intersection.len(), 14);
    for date in intersection.keys().filter(|d| d.as_str() >= "20260907") {
        assert_eq!(krx(&before, date).state, CalendarState::RuleProjectedOpen);
    }
    let ledger = reconcile_market_calendar(root.to_str().unwrap(), now()).unwrap();
    assert_eq!(ledger.generated_at, now().to_rfc3339());
    for (date, hashes) in &intersection {
        let entry = krx(&ledger, date);
        println!(
            "CAL-0b {date}: {:?} -> {:?}",
            krx(&before, date).state,
            entry.state
        );
        assert_eq!(entry.state, CalendarState::ConfirmedOpen, "{date}");
        assert_eq!(entry.basis, "confirmed");
        assert_eq!(entry.proof.source_row_hashes, *hashes);
        assert!(entry.boundary_overrides.is_none());
        assert!(market_boundary_entry(root.to_str().unwrap(), "kr", "krx", date).is_err());
    }
    assert_eq!(
        ledger
            .entries
            .iter()
            .filter(|e| e.state == CalendarState::ConfirmedOpen)
            .count(),
        intersection.len()
    );
    for date in ["20260906", "20260912", "20260913", "20260919", "20260920"] {
        assert_eq!(krx(&ledger, date).state, CalendarState::ConfirmedClosed);
    }
    // Public reader reopens the written ledger; live still reports rule grade.
    let live =
        crate::calendar_rules::market_live_entry(root.to_str().unwrap(), "kr", "krx", "20260923")
            .unwrap();
    assert_eq!(live.basis, "rule_projected");
    assert_eq!(
        market_date_entry(root.to_str().unwrap(), "kr", "krx", "20260923")
            .unwrap()
            .state,
        CalendarState::ConfirmedOpen
    );
    assert!(market_date_entry(root.to_str().unwrap(), "kr", "nxt", "20260923").is_err());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn cal0_each_missing_index_row_stays_unconfirmed_and_invalid_inputs_retain_last_good() {
    for symbol in CALENDAR_EVIDENCE_INDEX_SYMBOLS {
        let root = tests::temp_root("cal0-missing");
        install(&root);
        let path = root.join(format!("candle-store/index/krx/D/{symbol}.csv"));
        let original = fs::read_to_string(&path).unwrap();
        let last = original.lines().last().unwrap();
        fs::write(
            &path,
            original
                .lines()
                .filter(|line| *line != last)
                .collect::<Vec<_>>()
                .join("\n")
                + "\n",
        )
        .unwrap();
        let ledger = reconcile_market_calendar(root.to_str().unwrap(), now()).unwrap();
        assert_eq!(
            krx(&ledger, "20260923").state,
            CalendarState::RuleProjectedOpen,
            "{symbol}"
        );
        assert_eq!(krx(&ledger, "20260922").state, CalendarState::ConfirmedOpen);
        let good = fs::read(market_ledger_path(&root)).unwrap();
        fs::write(&path, "invalid,row\n").unwrap();
        assert!(reconcile_market_calendar(root.to_str().unwrap(), now()).is_err());
        assert_eq!(fs::read(market_ledger_path(&root)).unwrap(), good);
        fs::remove_file(path).unwrap();
        assert!(reconcile_market_calendar(root.to_str().unwrap(), now()).is_err());
        assert_eq!(fs::read(market_ledger_path(&root)).unwrap(), good);
        fs::remove_dir_all(root).unwrap();
    }
}

// Synthetic clock perturbation of the retained rule proof; raw provenance and
// date facts stay separate. This is not a claim of an actual September notice.
fn set_rule_close(root: &Path, close: &str) {
    let path = root.join("nxt-archiver/calendar-rule-projection.json");
    let mut document: serde_json::Value =
        serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let value = document["entries"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|e| e["date"] == "20260923")
        .unwrap();
    let mut rule: MarketCalendarEntry = serde_json::from_value(value.clone()).unwrap();
    let d = NaiveDate::from_ymd_opt(2026, 9, 23).unwrap();
    let mut boundary = crate::candle_expectations::tests::ordinary("kr", "krx", d)
        .boundary_overrides
        .unwrap();
    let end = NaiveTime::parse_from_str(close, "%H:%M:%S").unwrap();
    let auction_start = (end - chrono::Duration::minutes(10))
        .format("%H:%M:%S")
        .to_string();
    for w in &mut boundary.windows {
        if w.window_code == "regular" {
            w.end = auction_start.clone();
        }
        if w.window_code == "closing_auction" {
            w.start = auction_start.clone();
            w.end = close.into();
        }
    }
    let pairs = rule
        .proof
        .source_refs
        .iter()
        .cloned()
        .zip(rule.proof.source_row_hashes.iter().cloned())
        .collect::<Vec<_>>();
    boundary.boundary_proof_id =
        calendar_contract::boundary_proof_id("kr", "krx", &rule.date, &boundary, &pairs);
    rule.boundary_overrides = Some(boundary);
    *value = serde_json::to_value(rule).unwrap();
    value["proof"]["proof_id"] = serde_json::json!("");
    value["proof"]["proof_id"] = serde_json::json!(calendar_contract::hash(
        &[serde_json::to_vec(&value["proof"]).unwrap(), vec![b'\n']].concat()
    ));
    document
        .as_object_mut()
        .unwrap()
        .remove("projection_revision");
    document["projection_revision"] = serde_json::json!(calendar_contract::hash(
        &[serde_json::to_vec(&document).unwrap(), vec![b'\n']].concat()
    ));
    fs::write(path, serde_json::to_vec(&document).unwrap()).unwrap();
}

#[test]
fn cal0_rule_early_and_late_close_drive_due_and_live_without_historical_promotion() {
    use crate::candle_expectations::ExpectationEngine;
    // KRX settlement lag = 20:10 - 15:30 (after-market, 2026-10-22), shifted with the close.
    for (close, settle) in [
        ("13:00:00", "2026-09-23T17:40:00+09:00"),
        ("16:30:00", "2026-09-23T21:10:00+09:00"),
    ] {
        let root = tests::temp_root("cal0-hours");
        install(&root);
        set_rule_close(&root, close);
        let ledger = reconcile_market_calendar(root.to_str().unwrap(), now()).unwrap();
        assert_eq!(krx(&ledger, "20260923").state, CalendarState::ConfirmedOpen);
        assert!(krx(&ledger, "20260923").boundary_overrides.is_none());
        let date = NaiveDate::from_ymd_opt(2026, 9, 23).unwrap();
        let at = DateTime::parse_from_rfc3339(settle)
            .unwrap()
            .with_timezone(&Utc);
        assert!(!BoundaryPlan::load(
            root.to_str().unwrap(),
            "J",
            "krx",
            date,
            at - chrono::Duration::seconds(1)
        )
        .due("D"));
        let due = BoundaryPlan::load(root.to_str().unwrap(), "J", "krx", date, at);
        assert!(due.due("D"), "{close}: {:?}", due.decisions);
        let live = live_snapshot::load(root.to_str().unwrap()).unwrap();
        assert_eq!(
            live.entry("kr", "krx", "20260923").unwrap().basis,
            "rule_projected"
        );
        let engine =
            ExpectationEngine::with_calendar(live.clone(), &calendar_contract::contract_dir(), 0)
                .unwrap();
        let slots = engine.expected_live_slots("J", date, "1m").unwrap();
        assert_eq!(slots.calendar_basis.as_deref(), Some("rule_projected"));
        assert_eq!(
            slots.end_ts,
            Some((at - chrono::Duration::minutes(280)).timestamp())
        );
        assert!(market_boundary_entry(root.to_str().unwrap(), "kr", "krx", "20260923").is_err());
        // A new rule generation invalidates even a still-retained ledger snapshot.
        set_rule_close(&root, "15:30:00");
        assert!(!live.is_current().unwrap());
        let fresh = live_snapshot::load(root.to_str().unwrap()).unwrap();
        assert_ne!(fresh.generation(), live.generation());
        let raw = root.join("nxt-archiver/calendar-raw/145ca9a93a9eb7cfc1822dfcabce4f84dc487f7107ea5d4c9f94de3eb07df7aa.json");
        fs::write(raw, b"tampered").unwrap();
        assert!(!fresh.is_current().unwrap());
        drop(engine);
        drop(live);
        let damaged = live_snapshot::load(root.to_str().unwrap()).unwrap();
        assert!(damaged
            .entry("kr", "krx", "20260923")
            .unwrap_err()
            .to_string()
            .contains("krx_rule_schedule_unverified"));
        fs::remove_dir_all(root).unwrap();
    }
}

#[test]
fn cal0_resolver_order_conflicts_and_confirmed_schedule_are_preserved() {
    let root = tests::temp_root("cal0-resolver");
    install(&root);
    let ledger = reconcile_market_calendar(root.to_str().unwrap(), now()).unwrap();
    let date = krx(&ledger, "20260923").clone();
    let mut rules = BTreeMap::new();
    crate::calendar_rules::collect_rule_projection(&root, &mut rules).unwrap();
    let rule = rules[&("kr".into(), "krx".into(), "20260923".into())].clone();
    assert_eq!(
        resolve_calendar_evidence(vec![date.clone(), rule.clone()]),
        resolve_calendar_evidence(vec![rule.clone(), date.clone()])
    );
    let mut closed = date.clone();
    closed.state = CalendarState::ConfirmedClosed;
    closed.source = "fixture:closed".into();
    for facts in [
        vec![date.clone(), closed.clone(), rule.clone()],
        vec![rule, closed, date],
    ] {
        let resolved = resolve_calendar_evidence(facts);
        assert_eq!(resolved.state, CalendarState::Unverified);
        assert_eq!(
            crate::calendar_rules::schedule_entry(&resolved, &rules).state,
            CalendarState::Unverified
        );
    }
    let confirmed = crate::candle_expectations::tests::ordinary(
        "kr",
        "krx",
        NaiveDate::from_ymd_opt(2026, 9, 23).unwrap(),
    );
    assert_eq!(
        crate::calendar_rules::schedule_entry(&confirmed, &rules),
        &confirmed
    );
    fs::remove_dir_all(root).unwrap();
}

/// Explicit local-snapshot gate. Run under a network-denying wrapper; do not
/// discover production roots or contact a provider when fixture inputs lack data.
#[test]
#[ignore = "requires CAL0_SNAPSHOT and CAL0_OUTPUT_ROOT read-only snapshot gate"]
fn cal0_offline_full_snapshot_reconcile() {
    let snapshot = PathBuf::from(std::env::var("CAL0_SNAPSHOT").expect("CAL0_SNAPSHOT"));
    let root = PathBuf::from(std::env::var("CAL0_OUTPUT_ROOT").expect("CAL0_OUTPUT_ROOT"));
    assert!(!root.exists(), "use a fresh isolated output root");
    install(&root);
    for symbol in CALENDAR_EVIDENCE_INDEX_SYMBOLS {
        fs::copy(
            snapshot.join(format!("{symbol}.csv")),
            root.join(format!("candle-store/index/krx/D/{symbol}.csv")),
        )
        .unwrap();
    }
    fs::copy(
        snapshot.join("calendar-rule-projection.json"),
        root.join("nxt-archiver/calendar-rule-projection.json"),
    )
    .unwrap();
    fs::copy(
        snapshot.join("market-ledger.json"),
        market_ledger_path(&root),
    )
    .unwrap();
    let before = load_market_calendar(root.to_str().unwrap()).unwrap();
    let paths = CALENDAR_EVIDENCE_INDEX_SYMBOLS
        .map(|s| root.join(format!("candle-store/index/krx/D/{s}.csv")));
    let expected = index_intersection(&paths, None).unwrap();
    let ledger = reconcile_market_calendar(
        root.to_str().unwrap(),
        DateTime::parse_from_rfc3339("2026-09-27T00:00:00Z")
            .unwrap()
            .with_timezone(&Utc),
    )
    .unwrap();
    let mut count = 0;
    for date in expected
        .keys()
        .filter(|d| "20260907" <= d.as_str() && d.as_str() <= "20260923")
    {
        let after = krx(&ledger, date);
        println!(
            "snapshot {date}: {:?} -> {:?}",
            krx(&before, date).state,
            after.state
        );
        assert_eq!(krx(&before, date).state, CalendarState::RuleProjectedOpen);
        assert_eq!(after.state, CalendarState::ConfirmedOpen);
        assert!(after.boundary_overrides.is_none());
        count += 1;
    }
    assert_eq!(count, 13);
    println!("snapshot root={} old_generated={} new_generated={} confirmed_intersection={} target_dates={count}", root.display(), before.generated_at, ledger.generated_at, expected.len());
}

#[test]
fn cal0_damaged_kr_rules_isolate_us_live_and_boundary_plan_and_recover() {
    use crate::candle_expectations::{Calendar, LedgerCalendar};
    for damage in ["hash", "raw", "raw_missing", "partial"] {
        let root = tests::temp_root("cal0-rule-isolation");
        install(&root);
        let mut ledger = reconcile_market_calendar(root.to_str().unwrap(), now()).unwrap();
        let date = NaiveDate::from_ymd_opt(2026, 9, 23).unwrap();
        let us = crate::candle_expectations::tests::ordinary("us", "regular", date);
        ledger.entries.push(us.clone());
        write_market_ledger(
            &root,
            &ledger,
            calendar_contract::MAX_MARKET_BYTES,
            calendar_contract::MAX_MARKET_ENTRIES,
        )
        .unwrap();
        let path = if matches!(damage, "raw" | "raw_missing") {
            root.join("nxt-archiver/calendar-raw/145ca9a93a9eb7cfc1822dfcabce4f84dc487f7107ea5d4c9f94de3eb07df7aa.json")
        } else {
            root.join("nxt-archiver/calendar-rule-projection.json")
        };
        let saved = fs::read(&path).unwrap();
        if damage == "raw_missing" {
            fs::remove_file(&path).unwrap();
        } else if damage == "partial" {
            let mut doc: serde_json::Value = serde_json::from_slice(&saved).unwrap();
            // Valid early rows must not leak through a later validation failure.
            let rows = doc["entries"].as_array_mut().unwrap();
            rows.last_mut().unwrap()["proof"]["proof_id"] = serde_json::json!("bad");
            doc.as_object_mut().unwrap().remove("projection_revision");
            doc["projection_revision"] = serde_json::json!(calendar_contract::hash(
                &[serde_json::to_vec(&doc).unwrap(), vec![b'\n']].concat()
            ));
            fs::write(&path, serde_json::to_vec(&doc).unwrap()).unwrap();
        } else {
            fs::write(&path, b"corrupt").unwrap();
        }
        let live = live_snapshot::load(root.to_str().unwrap()).unwrap();
        assert!(live.is_current().unwrap());
        assert_eq!(
            live.as_ref().entry("us", "regular", "20260923").unwrap(),
            us
        );
        assert!(live
            .as_ref()
            .entry("kr", "krx", "20260923")
            .unwrap_err()
            .to_string()
            .contains("krx_rule_schedule_unverified"));
        let calendar = LedgerCalendar::load(&root, Contract::load().unwrap()).unwrap();
        let fact = calendar.entry("kr", "krx", date).unwrap();
        assert_eq!(fact.state, CalendarState::ConfirmedOpen);
        assert!(calendar
            .settlement_entry(&fact)
            .unwrap_err()
            .to_string()
            .contains("krx_rule_schedule_unverified"));
        assert_eq!(calendar.settlement_entry(&us).unwrap(), us);
        // US D finality waits for the full after-session close (20:00 ET).
        let after_close = DateTime::parse_from_rfc3339("2026-09-24T01:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let plan = BoundaryPlan::load(
            root.to_str().unwrap(),
            "regular",
            "regular",
            date,
            after_close,
        );
        assert!(plan.due("D"), "{damage}: {:?}", plan.decisions);
        let kr = BoundaryPlan::load(root.to_str().unwrap(), "J", "krx", date, after_close);
        assert!(!kr.due("D"));
        assert!(format!("{:?}", kr.decisions["D"]).contains("krx_rule_schedule_unverified"));
        fs::write(&path, saved).unwrap();
        assert!(!live.is_current().unwrap());
        let recovered = live_snapshot::load(root.to_str().unwrap()).unwrap();
        assert_eq!(
            recovered
                .as_ref()
                .entry("kr", "krx", "20260923")
                .unwrap()
                .basis,
            "rule_projected"
        );
        fs::remove_dir_all(root).unwrap();
    }
}

#[test]
fn cal0_date_only_confirmation_does_not_claim_boundary_disagreement() {
    let root = tests::temp_root("cal0-mismatch");
    install(&root);
    set_rule_close(&root, "13:00:00");
    let mut rules = BTreeMap::new();
    crate::calendar_rules::collect_rule_projection(&root, &mut rules).unwrap();
    let previous = MarketCalendarLedger {
        schema_version: 2,
        writer_revision: HOLIDAY_WRITER_REVISION.into(),
        generated_at: "fixture".into(),
        entries: rules.values().cloned().collect(),
    };
    write_market_ledger(
        &root,
        &previous,
        calendar_contract::MAX_MARKET_BYTES,
        calendar_contract::MAX_MARKET_ENTRIES,
    )
    .unwrap();
    let ledger = reconcile_market_calendar(root.to_str().unwrap(), now()).unwrap();
    let mismatch = root.join("shared/market-calendar/rule-mismatches");
    assert!(!mismatch.exists() || fs::read_dir(&mismatch).unwrap().count() == 0);
    let mut closed = krx(&ledger, "20260923").clone();
    closed.state = CalendarState::ConfirmedClosed;
    let mut entries = BTreeMap::new();
    entries.insert(("kr".into(), "krx".into(), "20260923".into()), closed);
    crate::calendar_rules::record_resolved_mismatches(&root, &entries).unwrap();
    assert!(fs::read_dir(mismatch).unwrap().count() > 0);
    fs::remove_dir_all(root).unwrap();
}
