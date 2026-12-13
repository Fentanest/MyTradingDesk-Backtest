//! CALIMP-P3-F2: revoked/omitted year recovery and frozen-history authority.
use super::*;

fn empty_history(root: &Path) {
    let mut f = json!({"kind":FROZEN,"cutoff":"20260101","migrated_at":"2026-01-01T00:00:00Z",
        "original_binding_raw":"{}","original_binding_sha256":hash(b"{}"),
        "slot_contract_sha256":Contract::load().unwrap().sha256,"entries":[]});
    f["content_sha256"] = json!(sha(&f));
    write(root.join(FREEZE), &f);
}

const KST: &str = "Asia/Seoul";
const ET: &str = "America/New_York";

fn checked(now: DateTime<Utc>, hours: i64) -> String {
    (now - chrono::Duration::hours(hours)).to_rfc3339()
}

fn krx_weekday() -> Vec<Value> {
    vec![
        json!({"code":"opening_auction","start":"08:30:00","end":"09:00:00","tz":KST}),
        json!({"code":"regular","start":"09:00:00","end":"15:30:00","tz":KST}),
        json!({"code":"closing_auction","start":"15:20:00","end":"15:30:00","tz":KST}),
    ]
}

// Year-open style: the opening auction opens at 09:30 and regular at 10:00, so
// the published windows differ from the ordinary contract and need overrides.
fn krx_special() -> Vec<Value> {
    vec![
        json!({"code":"opening_auction","start":"09:30:00","end":"10:00:00","tz":KST}),
        json!({"code":"regular","start":"10:00:00","end":"15:30:00","tz":KST}),
        json!({"code":"closing_auction","start":"15:20:00","end":"15:30:00","tz":KST}),
    ]
}

fn us_regular() -> Vec<Value> {
    vec![json!({"code":"regular","start":"09:30:00","end":"16:00:00","tz":ET})]
}

fn row(venue: &str, day: &str, sessions: Vec<Value>) -> Value {
    json!({"venue":venue,"date":day,"status":"open","sessions":sessions})
}

fn scope(venue: &str, year: i32, checked: &str) -> Value {
    json!({"venue":venue,"year":year,"included":true,"validity":"valid",
        "last_checked_at":checked,"basis":"library_rules"})
}

fn held(venue: &str, year: i32) -> Value {
    json!({"venue":venue,"year":year,"included":true,"validity":"held",
        "last_checked_at":"2026-01-01T00:00:00Z","reason":"annual_recheck"})
}

fn publication(
    rows: Vec<Value>,
    scopes: Vec<Value>,
    generation: &str,
) -> (Value, BTreeMap<String, Vec<u8>>) {
    let mut years: BTreeMap<i32, Vec<Value>> = BTreeMap::new();
    for r in rows {
        let y = date(text(&r["date"])).unwrap().year();
        years.entry(y).or_default().push(r);
    }
    let files: BTreeMap<String, Vec<u8>> = years
        .into_iter()
        .map(|(y, r)| (format!("calendar-{y}.json"), serde_json::to_vec(&r).unwrap()))
        .collect();
    let m = json!({"schema_version":2,"generation_id":generation,
        "files":files.iter().map(|(n,r)| json!({"path":n,"year":n[9..13].parse::<i32>().unwrap(),"sha256":hash(r)})).collect::<Vec<_>>(),
        "scopes":scopes});
    (m, files)
}

fn install_at(
    root: &Path,
    state: &mut Value,
    m: &Value,
    files: &BTreeMap<String, Vec<u8>>,
    now: DateTime<Utc>,
) {
    let raw = serde_json::to_vec(m).unwrap();
    producer::record_manifest(state, m, &raw, now);
    producer::install(root, state, m, &raw, files, now).unwrap();
}

fn find<'a>(
    l: &'a ledger::MarketCalendarLedger,
    venue: &str,
    day: &str,
) -> &'a MarketCalendarEntry {
    l.entries
        .iter()
        .find(|e| e.venue == venue && e.date == day)
        .unwrap_or_else(|| {
            panic!(
                "missing {venue}/{day}; have {:?}",
                l.entries.iter().map(|e| (&e.venue, &e.date)).collect::<Vec<_>>()
            )
        })
}

fn find_group<'a>(
    l: &'a ledger::MarketCalendarLedger,
    market: &str,
    venue: &str,
    day: &str,
) -> &'a MarketCalendarEntry {
    l.entries
        .iter()
        .find(|e| e.market == market && e.venue == venue && e.date == day)
        .unwrap_or_else(|| panic!("missing {market}/{venue}/{day}"))
}

fn unverified_row(e: &MarketCalendarEntry) {
    assert_eq!(e.state, CalendarState::Unverified, "{}/{}", e.venue, e.date);
    assert_eq!(e.basis, "unverified");
    assert!(e.boundary_overrides.is_none());
}

#[test]
fn f2_held_revoked_year_omitted_then_republished_recovers_krx() {
    let root = crate::test_temp::TestTempDir::new("calimp-f2-a-kr");
    empty_history(&root);
    let now = Utc::now();
    let b1c = checked(now, 3);
    let b2c = checked(now, 2);
    let b3c = checked(now, 1);
    let mut state = json!({"schema_version":1});
    let (m1, f1) = publication(
        vec![
            row("krx", "20261116", krx_weekday()),
            row("krx", "20261117", krx_special()),
            json!({"venue":"krx","date":"20261118","status":"closed","sessions":[]}),
        ],
        vec![scope("krx", 2026, &b1c)],
        "G1",
    );
    install_at(&root, &mut state, &m1, &f1, now);
    let first = ledger::read_market_calendar_inputs(root.to_str().unwrap()).unwrap();
    let special = find(&first, "krx", "20261117");
    assert_eq!(special.state, CalendarState::ConfirmedOpen);
    assert_eq!(special.basis, "confirmed");
    let boundary = special.boundary_overrides.as_ref().expect("special overrides");
    assert_eq!(boundary.windows.len(), 3);
    assert_eq!(
        special.proof.official.as_ref().unwrap().entry["projection"]["proof"]["source_grades"],
        json!({"krx":"library_rules"})
    );
    assert_eq!(
        timestamp(&special.proof.official.as_ref().unwrap().entry["last_valid_checked_at"]).unwrap(),
        timestamp(&json!(b1c)).unwrap()
    );
    let generation1 = text(&state["current"]["bundle"]).to_string();
    assert_eq!(
        special.proof.official.as_ref().unwrap().generation_sha256,
        generation1
    );

    // The hold is already published; the next bundle omits 2026 entirely.
    state["pending_downgrades"] = json!({"krx-2026": held("krx", 2026)});
    write(root.join(STORE).join("state.json"), &state);
    let (m2, f2) = publication(
        vec![row("krx", "20270104", krx_weekday())],
        vec![scope("krx", 2027, &b2c)],
        "G2",
    );
    install_at(&root, &mut state, &m2, &f2, now);
    let revoked = ledger::read_market_calendar_inputs(root.to_str().unwrap()).unwrap();
    unverified_row(find(&revoked, "krx", "20261116"));
    unverified_row(find(&revoked, "krx", "20261117"));
    unverified_row(find(&revoked, "krx", "20261118"));
    // Omission alone cannot release the earlier explicit revocation.
    assert_eq!(
        state["pending_downgrades"]["krx-2026"]["validity"],
        json!("held")
    );
    // Rust replay agrees: a missing downgraded year stays unverified.
    let mut replayed = revoked.clone();
    replay(&root, &mut replayed).unwrap();
    unverified_row(find(&replayed, "krx", "20261116"));
    unverified_row(find(&replayed, "krx", "20261117"));
    unverified_row(find(&replayed, "krx", "20261118"));
    assert!(!find(&replayed, "krx", "20261117")
        .proof
        .official
        .as_ref()
        .unwrap()
        .verified);

    // Re-publish the same year as valid with a new clock and generation.
    let (m3, f3) = publication(
        vec![
            row("krx", "20261116", krx_weekday()),
            row("krx", "20261117", krx_special()),
            json!({"venue":"krx","date":"20261118","status":"closed","sessions":[]}),
            row("krx", "20270104", krx_weekday()),
        ],
        vec![scope("krx", 2026, &b3c), scope("krx", 2027, &b3c)],
        "G3",
    );
    install_at(&root, &mut state, &m3, &f3, now);
    let generation3 = text(&state["current"]["bundle"]).to_string();
    assert!(state["pending_downgrades"].get("krx-2026").is_none());
    let recovered = ledger::read_market_calendar_inputs(root.to_str().unwrap()).unwrap();
    for day in ["20261116", "20261117"] {
        let e = find(&recovered, "krx", day);
        assert_eq!(e.state, CalendarState::ConfirmedOpen, "{day}");
        assert_eq!(e.basis, "confirmed");
        let proof = e.proof.official.as_ref().unwrap();
        assert_eq!(proof.generation_sha256, generation3);
        assert_eq!(
            timestamp(&proof.entry["last_valid_checked_at"]).unwrap(),
            timestamp(&json!(b3c)).unwrap()
        );
        assert_eq!(
            proof.entry["projection"]["proof"]["source_grades"],
            json!({"krx":"library_rules"})
        );
    }
    assert_eq!(find(&recovered, "krx", "20261118").state, CalendarState::ConfirmedClosed);
    let special = find(&recovered, "krx", "20261117");
    let boundary = special.boundary_overrides.as_ref().expect("restored overrides");
    assert_eq!(
        boundary.windows.iter().map(|w| w.window_code.as_str()).collect::<Vec<_>>(),
        vec!["opening_auction", "regular", "closing_auction"]
    );
    assert_eq!(boundary.windows[1].start, "10:00:00");
    assert_eq!(boundary.windows[1].end, "15:20:00");
    // Both layers verify the recovered ledger without a false unverified row.
    let mut replayed = recovered.clone();
    replay(&root, &mut replayed).unwrap();
    for day in ["20261116", "20261117", "20270104"] {
        let e = find(&replayed, "krx", day);
        assert_eq!(e.state, CalendarState::ConfirmedOpen, "{day}");
        assert!(admitted_at(e, now));
    }
    assert_eq!(find(&replayed, "krx", "20261118").state, CalendarState::ConfirmedClosed);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn f2_us_peer_partial_recovery_stays_fail_closed_until_both_venues_valid() {
    let root = crate::test_temp::TestTempDir::new("calimp-f2-a-us");
    empty_history(&root);
    let now = Utc::now();
    let b1c = checked(now, 3);
    let b2c = checked(now, 2);
    let b3c = checked(now, 1);
    let b4c = checked(now, 0);
    let mut state = json!({"schema_version":1});
    let (m1, f1) = publication(
        vec![
            row("nyse", "20261116", us_regular()),
            row("nasdaq", "20261116", us_regular()),
        ],
        vec![scope("nyse", 2026, &b1c), scope("nasdaq", 2026, &b1c)],
        "G1",
    );
    install_at(&root, &mut state, &m1, &f1, now);
    let first = ledger::read_market_calendar_inputs(root.to_str().unwrap()).unwrap();
    let us = find_group(&first, "us", "regular", "20261116");
    assert_eq!(us.state, CalendarState::ConfirmedOpen);
    assert!(us.boundary_overrides.is_none());

    let (m2, f2) = publication(
        vec![row("nyse", "20270104", us_regular()), row("nasdaq", "20270104", us_regular())],
        vec![
            held("nyse", 2026),
            held("nasdaq", 2026),
            scope("nyse", 2027, &b2c),
            scope("nasdaq", 2027, &b2c),
        ],
        "G2",
    );
    install_at(&root, &mut state, &m2, &f2, now);
    let revoked = ledger::read_market_calendar_inputs(root.to_str().unwrap()).unwrap();
    unverified_row(find_group(&revoked, "us", "regular", "20261116"));

    // Only NYSE recovers; NASDAQ is still held without unpublished evidence.
    let (m3, f3) = publication(
        vec![
            row("nyse", "20261116", us_regular()),
            row("nyse", "20270104", us_regular()),
            row("nasdaq", "20270104", us_regular()),
        ],
        vec![
            scope("nyse", 2026, &b3c),
            held("nasdaq", 2026),
            scope("nyse", 2027, &b3c),
            scope("nasdaq", 2027, &b3c),
        ],
        "G3",
    );
    install_at(&root, &mut state, &m3, &f3, now);
    assert!(state["pending_downgrades"].get("nyse-2026").is_none());
    assert_eq!(state["pending_downgrades"]["nasdaq-2026"]["validity"], json!("held"));
    let partial = ledger::read_market_calendar_inputs(root.to_str().unwrap()).unwrap();
    unverified_row(find_group(&partial, "us", "regular", "20261116"));
    let mut replayed = partial.clone();
    replay(&root, &mut replayed).unwrap();
    unverified_row(find_group(&replayed, "us", "regular", "20261116"));

    // Both peers valid: the exact US date returns.
    let (m4, f4) = publication(
        vec![
            row("nyse", "20261116", us_regular()),
            row("nasdaq", "20261116", us_regular()),
            row("nyse", "20270104", us_regular()),
            row("nasdaq", "20270104", us_regular()),
        ],
        vec![
            scope("nyse", 2026, &b4c),
            scope("nasdaq", 2026, &b4c),
            scope("nyse", 2027, &b4c),
            scope("nasdaq", 2027, &b4c),
        ],
        "G4",
    );
    install_at(&root, &mut state, &m4, &f4, now);
    let generation4 = text(&state["current"]["bundle"]).to_string();
    assert!(state["pending_downgrades"].as_object().unwrap().is_empty());
    let mut recovered = ledger::read_market_calendar_inputs(root.to_str().unwrap()).unwrap();
    replay(&root, &mut recovered).unwrap();
    let us = find_group(&recovered, "us", "regular", "20261116");
    assert_eq!(us.state, CalendarState::ConfirmedOpen);
    assert!(us.boundary_overrides.is_none());
    assert_eq!(
        us.proof.official.as_ref().unwrap().generation_sha256,
        generation4
    );
    assert_eq!(
        us.proof.official.as_ref().unwrap().entry["projection"]["us_source"],
        json!(["nyse", "nasdaq"])
    );
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn f2_normal_omitted_year_survives_many_prunes_with_exact_v2_projection() {
    let root = crate::test_temp::TestTempDir::new("calimp-f2-b");
    empty_history(&root);
    let now = Utc::now();
    let b1c = checked(now, 3);
    let mut state = json!({"schema_version":1});
    let (m1, f1) = publication(
        vec![
            row("krx", "20261116", krx_weekday()),
            row("krx", "20261117", krx_special()),
            row("krx", "20270104", krx_weekday()),
        ],
        vec![scope("krx", 2026, &b1c), scope("krx", 2027, &b1c)],
        "G1",
    );
    install_at(&root, &mut state, &m1, &f1, now);
    let generation1 = text(&state["current"]["bundle"]).to_string();
    let original = ledger::read_market_calendar_inputs(root.to_str().unwrap()).unwrap();
    let kept: Vec<Value> = ["20261116", "20261117"]
        .iter()
        .map(|d| serde_json::to_value(find(&original, "krx", d)).unwrap())
        .collect();
    let dir = root.join(STORE).join("bundles").join(&generation1);
    assert!(dir.exists());

    // Four successive publications omit 2026, each installing and pruning.
    for i in 2..=5 {
        let generation = format!("G{i}");
        let (m, f) = publication(
            vec![row("krx", "20270104", krx_weekday())],
            vec![scope("krx", 2027, &checked(now, 1))],
            &generation,
        );
        install_at(&root, &mut state, &m, &f, now);
        producer::prune(&root).unwrap();
        assert!(dir.exists(), "prune deleted referenced {generation1} at G{i}");
        let l = ledger::read_market_calendar_inputs(root.to_str().unwrap()).unwrap();
        for (d, want) in ["20261116", "20261117"].iter().zip(&kept) {
            let got = serde_json::to_value(find(&l, "krx", d)).unwrap();
            assert_eq!(&got, want, "G{i} changed retained v2 row {d}");
            let e = find(&l, "krx", d);
            let proof = e.proof.official.as_ref().unwrap();
            assert_eq!(proof.generation_sha256, generation1, "G{i}/{d}");
            assert_eq!(
                proof.entry["projection"]["proof"]["source_grades"],
                json!({"krx":"library_rules"}),
                "G{i}/{d}"
            );
        }
        let special = find(&l, "krx", "20261117");
        assert!(special.boundary_overrides.is_some(), "G{i} lost special overrides");
        let mut replayed = l.clone();
        replay(&root, &mut replayed).unwrap();
        for d in ["20261116", "20261117"] {
            assert_eq!(
                find(&replayed, "krx", d).state,
                CalendarState::ConfirmedOpen,
                "G{i}/{d}"
            );
        }
    }
    fs::remove_dir_all(root).unwrap();
}

fn frozen_record(market: &str, venue: &str, day: &str, state: &str, resolved: Vec<Value>) -> Value {
    let close = resolved.last().map(|w| w["end"].clone()).unwrap_or(Value::Null);
    json!({"kind":FROZEN,
        "projection":{"market":market,"venue":venue,"date":day,"state":state},
        "resolved_windows":resolved,"resolved_close":close})
}

fn window38(code: &str, start: i64, end: i64) -> Value {
    json!({"code":code,"start":start,"end":end,"emission":"Continuous"})
}

#[test]
fn f2_frozen_history_wins_over_excluded_and_conflicting_public_2025() {
    let root = crate::test_temp::TestTempDir::new("calimp-f2-c");
    let mut frozen = json!({"kind":FROZEN,"cutoff":"20260101","migrated_at":"2026-01-01T00:00:00Z",
        "original_binding_raw":"{}","original_binding_sha256":hash(b"{}"),
        "slot_contract_sha256":Contract::load().unwrap().sha256,
        "entries":[
            frozen_record("kr","krx","20251230","confirmed_open",vec![window38("regular",32400,55800)]),
            frozen_record("kr","nxt","20250818","confirmed_closed",vec![]),
            frozen_record("us","regular","20251230","confirmed_open",vec![window38("regular",34200,57600)]),
        ]});
    frozen["content_sha256"] = json!(sha(&frozen));
    let content = text(&frozen["content_sha256"]).to_string();
    write(root.join(FREEZE), &frozen);
    let now = Utc::now();
    let b1c = checked(now, 3);
    let b2c = checked(now, 1);
    let mut state = json!({"schema_version":1});

    // Public bundle excludes 2025 entirely.
    let (m1, f1) = publication(
        vec![row("krx", "20261116", krx_weekday())],
        vec![scope("krx", 2026, &b1c)],
        "G1",
    );
    install_at(&root, &mut state, &m1, &f1, now);
    let l = ledger::read_market_calendar_inputs(root.to_str().unwrap()).unwrap();
    let old: Vec<_> = l.entries.iter().filter(|e| e.date.as_str() < "20260101").collect();
    assert_eq!(old.len(), 3, "absent 2025 must not be promoted");
    for (venue, day, state_name) in [
        ("krx", "20251230", CalendarState::ConfirmedOpen),
        ("nxt", "20250818", CalendarState::ConfirmedClosed),
        ("regular", "20251230", CalendarState::ConfirmedOpen),
    ] {
        let e = old
            .iter()
            .find(|e| e.venue == venue && e.date == day)
            .unwrap_or_else(|| panic!("missing frozen {venue}/{day}"));
        assert_eq!(e.proof.kind, FROZEN);
        assert_eq!(e.state, state_name, "{venue}/{day}");
        assert!(e.boundary_overrides.is_none());
        let proof = e.proof.official.as_ref().unwrap();
        assert_eq!(proof.generation_sha256, content);
        assert_eq!(proof.entry["kind"], json!(FROZEN));
    }

    // Public bundle re-publishes 2025 with conflicting content.
    let (m2, f2) = publication(
        vec![
            json!({"venue":"krx","date":"20251230","status":"closed","sessions":[]}),
            json!({"venue":"nxt","date":"20250818","status":"open","sessions":krx_weekday()}),
            row("krx", "20261116", krx_weekday()),
        ],
        vec![
            scope("krx", 2025, &b2c),
            scope("nxt", 2025, &b2c),
            scope("krx", 2026, &b2c),
        ],
        "G2",
    );
    install_at(&root, &mut state, &m2, &f2, now);
    let l = ledger::read_market_calendar_inputs(root.to_str().unwrap()).unwrap();
    let old: Vec<_> = l.entries.iter().filter(|e| e.date.as_str() < "20260101").collect();
    assert_eq!(old.len(), 3);
    assert_eq!(find(&l, "krx", "20251230").state, CalendarState::ConfirmedOpen);
    assert_eq!(find(&l, "nxt", "20250818").state, CalendarState::ConfirmedClosed);
    for e in old {
        assert_eq!(e.proof.kind, FROZEN);
        assert_eq!(e.proof.official.as_ref().unwrap().generation_sha256, content);
    }
    // Replay keeps the frozen authority and never adopts the public 2025 rows.
    let mut replayed = l.clone();
    replay(&root, &mut replayed).unwrap();
    assert_eq!(find(&replayed, "krx", "20251230").state, CalendarState::ConfirmedOpen);
    assert_eq!(find(&replayed, "nxt", "20250818").state, CalendarState::ConfirmedClosed);
    assert_eq!(
        find_group(&replayed, "us", "regular", "20251230").proof.kind,
        FROZEN
    );

    // A public past year absent from frozen history that the bundle omits is not
    // promoted: a retained proof whose immutable bundle is gone stays unverified.
    let orphan = make_entry(
        json!({"kind":IMPORT,"projection":{"market":"kr","venue":"krx","date":"20241230",
            "state":"confirmed_open","reason":"external_open","special":false,
            "windows":[{"window_code":"regular","start":"09:00:00","end":"15:30:00"}],
            "boundary_overrides":null,
            "proof":{"kind":IMPORT,"generation_id":"Gone","file_sha256":[],
                "source_row_sha256":[],"converter_version":"calimp-p1-v1","downloaded_at":b2c}},
            "last_valid_checked_at":b2c}),
        &"0".repeat(64),
    )
    .unwrap();
    let mut seeded = l.clone();
    seeded.entries.push(orphan);
    save(&root, &seeded);
    install_at(&root, &mut state, &m2, &f2, now);
    let final_l = ledger::read_market_calendar_inputs(root.to_str().unwrap()).unwrap();
    unverified_row(find(&final_l, "krx", "20241230"));
    fs::remove_dir_all(root).unwrap();
}
