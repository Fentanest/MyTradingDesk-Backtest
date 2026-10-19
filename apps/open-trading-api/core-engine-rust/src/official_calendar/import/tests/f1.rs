use super::*;

fn at(s: &str) -> DateTime<Utc> {
    timestamp(&json!(s)).unwrap()
}
fn empty_history(root: &Path) {
    let mut f = json!({"kind":FROZEN,"cutoff":"20260101","migrated_at":"2026-01-01T00:00:00Z",
        "original_binding_raw":"{}","original_binding_sha256":hash(b"{}"),
        "slot_contract_sha256":Contract::load().unwrap().sha256,"entries":[]});
    f["content_sha256"] = json!(sha(&f));
    write(root.join(FREEZE), &f);
}
fn publication(rows: Vec<Value>, checked: &str) -> (Value, BTreeMap<String, Vec<u8>>) {
    let mut years: BTreeMap<i32, Vec<Value>> = BTreeMap::new();
    let mut scopes = BTreeSet::new();
    for r in rows {
        let y = date(text(&r["date"])).unwrap().year();
        scopes.insert((text(&r["venue"]).to_string(), y));
        years.entry(y).or_default().push(r);
    }
    let files: BTreeMap<_, _> = years
        .into_iter()
        .map(|(y, r)| {
            (
                format!("calendar-{y}.json"),
                serde_json::to_vec(&r).unwrap(),
            )
        })
        .collect();
    let m = json!({"schema_version":1,"generation_id":checked,
        "files":files.iter().map(|(n,r)| json!({"path":n,"year":n[9..13].parse::<i32>().unwrap(),"sha256":hash(r)})).collect::<Vec<_>>(),
        "scopes":scopes.iter().map(|(v,y)| json!({"venue":v,"year":y,"included":true,"validity":"valid","last_checked_at":checked})).collect::<Vec<_>>()});
    (m, files)
}
fn row(venue: &str, day: &str) -> Value {
    json!({"venue":venue,"date":day,"status":"closed","sessions":[]})
}
fn publish_at(
    root: &Path,
    state: &mut Value,
    m: &Value,
    files: &BTreeMap<String, Vec<u8>>,
    now: DateTime<Utc>,
) {
    let raw = serde_json::to_vec(m).unwrap();
    // Fixed-clock build seam: the live writer validates against wall time, so
    // write the synthetic publication here without changing that production guard.
    let id = hash(&raw);
    let dir = root.join(STORE).join("bundles").join(&id);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("manifest.json"), raw).unwrap();
    for (name, raw) in files {
        fs::write(dir.join(name), raw).unwrap();
    }
    producer::record_manifest(state, m, &serde_json::to_vec(m).unwrap(), now);
    state["current"] = json!({"bundle":id,"generation_id":m["generation_id"],"downloaded_at":now,
        "files":files.iter().map(|(name, raw)|(name.clone(),json!(hash(raw)))).collect::<serde_json::Map<String,Value>>()});
    write(root.join(STORE).join("state.json"), state);
    let l = producer::build(root, Bundle::load(root).unwrap(), now).unwrap();
    save(root, &l);
}
fn root() -> std::path::PathBuf {
    let root = std::env::temp_dir().join(format!(
        "calimp-f1-{}-{}",
        std::process::id(),
        Utc::now().timestamp_nanos_opt().unwrap()
    ));
    empty_history(&root);
    root
}
#[test]
fn past_and_future_freshness() {
    let root = root();
    let mut state = json!({});
    let (m, f) = publication(
        vec![row("krx", "20261230"), row("krx", "20270110")],
        "2026-12-30T00:00:00Z",
    );
    publish_at(&root, &mut state, &m, &f, at("2026-12-30T00:00:00Z"));
    let b = Bundle::load(&root).unwrap();
    let now = at("2027-01-08T00:00:00Z");
    let (r, _) = b.projection("kr", "krx", "20261230", now).unwrap();
    let e = b.entry(&r, now).unwrap();
    assert!(admitted_at(&e, now));
    assert_eq!(health(&e, now)["stale"], false);
    assert!(b.projection("kr", "krx", "20270110", now).is_err());
    let future = b
        .entry(
            &b.projection("kr", "krx", "20270110", at("2026-12-30T00:00:00Z"))
                .unwrap()
                .0,
            at("2026-12-30T00:00:00Z"),
        )
        .unwrap();
    assert!(!admitted_at(&future, now));
    assert_eq!(health(&future, at("2027-01-02T00:00:00Z"))["stale"], true);
    fs::remove_dir_all(root).unwrap();
}
#[test]
fn market_midnight_boundary() {
    let root = root();
    let mut state = json!({});
    let (m, f) = publication(
        vec![
            row("krx", "20270107"),
            row("nyse", "20270107"),
            row("nasdaq", "20270107"),
        ],
        "2026-12-31T06:00:00Z",
    );
    publish_at(&root, &mut state, &m, &f, at("2026-12-31T06:00:00Z"));
    let b = Bundle::load(&root).unwrap();
    let before = at("2027-01-08T04:59:59Z");
    let after = at("2027-01-08T05:00:00Z");
    assert!(b.projection("kr", "krx", "20270107", before).is_ok());
    assert!(b.projection("us", "regular", "20270107", before).is_err());
    let (r, _) = b.projection("us", "regular", "20270107", after).unwrap();
    assert!(admitted_at(&b.entry(&r, after).unwrap(), after));
    fs::remove_dir_all(root).unwrap();
}
#[test]
fn past_held_revocation() {
    let root = root();
    let mut state = json!({});
    let (m, f) = publication(vec![row("krx", "20260102")], "2026-01-02T00:00:00Z");
    publish_at(&root, &mut state, &m, &f, at("2026-01-02T00:00:00Z"));
    state["pending_downgrades"] = json!({"krx-2026":{"validity":"held","included":true}});
    write(root.join(STORE).join("state.json"), &state);
    assert!(Bundle::load(&root)
        .unwrap()
        .projection("kr", "krx", "20260102", at("2027-01-08T00:00:00Z"))
        .is_err());
    // An installed bundle omitting the revoked year must not release that hold.
    let (m, f) = publication(vec![row("krx", "20270110")], "2026-10-01T00:00:00Z");
    producer::install(
        &root,
        &mut state,
        &m,
        &serde_json::to_vec(&m).unwrap(),
        &f,
        Utc::now(),
    )
    .unwrap();
    let mut l = ledger::read_market_calendar_inputs(root.to_str().unwrap()).unwrap();
    assert_eq!(
        l.entries
            .iter()
            .find(|e| e.date == "20260102")
            .unwrap()
            .state,
        CalendarState::Unverified
    );
    replay(&root, &mut l);
    assert_eq!(
        l.entries
            .iter()
            .find(|e| e.date == "20260102")
            .unwrap()
            .state,
        CalendarState::Unverified
    );
    fs::remove_dir_all(root).unwrap();
}
#[test]
fn omitted_year_preserves_past_proof_only() {
    for now in ["2026-10-01T00:00:00Z", "2027-01-08T00:00:00Z"] {
        let root = root();
        let mut state = json!({});
        let (m, f) = publication(
            vec![
                row("krx", "20260102"),
                row("krx", "20261230"),
                row("krx", "20270110"),
            ],
            "2026-01-02T00:00:00Z",
        );
        publish_at(&root, &mut state, &m, &f, at("2026-01-02T00:00:00Z"));
        let old = ledger::read_market_calendar_inputs(root.to_str().unwrap()).unwrap();
        let id = text(&state["current"]["bundle"]).to_string();
        let (m, f) = publication(vec![row("krx", "20270110")], "2026-10-01T00:00:00Z");
        publish_at(&root, &mut state, &m, &f, at(now));
        let l = ledger::read_market_calendar_inputs(root.to_str().unwrap()).unwrap();
        for day in ["20260102", "20261230"] {
            if past("kr", day, at(now)) {
                let e = l
                    .entries
                    .iter()
                    .find(|e| e.date == day)
                    .expect("past missing");
                if day == "20261230" {
                    assert_eq!(e.state, CalendarState::Unverified, "outside last valid day + 7");
                    continue;
                }
                assert_eq!(
                    serde_json::to_value(e).unwrap(),
                    serde_json::to_value(old.entries.iter().find(|e| e.date == day).unwrap())
                        .unwrap()
                );
                let b = Bundle::load(&root).unwrap();
                let mut cache = BTreeMap::new();
                let source = b.for_entry(&root, e, at(now), &mut cache).unwrap();
                let want = source
                    .entry(
                        &e.proof.official.as_ref().unwrap().entry["projection"],
                        at(now),
                    )
                    .unwrap();
                assert_eq!(
                    serde_json::to_value(want).unwrap(),
                    serde_json::to_value(e).unwrap()
                );
            } else {
                assert!(l.entries.iter().all(|e| e.date != day));
            }
        }
        // Actual cached reader at wall time can replay the retained January row.
        let read = ledger::load_market_calendar(root.to_str().unwrap()).unwrap();
        assert!(super::super::super::admitted(
            read.entries.iter().find(|e| e.date == "20260102").unwrap()
        ));
        assert!(root.join(STORE).join("bundles").join(id).exists());
        fs::remove_dir_all(root).unwrap();
    }
}
#[test]
fn cleanup_retains_references_and_recent_three() {
    let root = root();
    let mut state = json!({});
    let (m, f) = publication(vec![row("krx", "20260102")], "2026-01-02T00:00:00Z");
    publish_at(&root, &mut state, &m, &f, at("2026-01-02T00:00:00Z"));
    let historical = text(&state["current"]["bundle"]).to_string();
    let (m, f) = publication(vec![row("krx", "20270110")], "2026-10-01T00:00:00Z");
    publish_at(&root, &mut state, &m, &f, at("2026-10-01T00:00:00Z"));
    let current = text(&state["current"]["bundle"]).to_string();
    let dir = root.join(STORE).join("bundles");
    // Deterministic filesystem mtimes, no timing sleeps.
    for (i, id) in [
        historical.clone(),
        current.clone(),
        format!("{:064x}", 1),
        format!("{:064x}", 2),
        format!("{:064x}", 3),
        format!("{:064x}", 4),
    ]
    .iter()
    .enumerate()
    {
        fs::create_dir_all(dir.join(id)).unwrap();
        fs::File::open(dir.join(id))
            .unwrap()
            .set_times(
                fs::FileTimes::new()
                    .set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(i as u64)),
            )
            .unwrap();
    }
    producer::prune(&root).unwrap();
    assert!(
        dir.join(historical).exists(),
        "historical reference deleted"
    );
    assert!(dir.join(current).exists(), "state reference deleted");
    assert!(!dir.join(format!("{:064x}", 1)).exists());
    for i in 2..=4 {
        assert!(dir.join(format!("{i:064x}")).exists());
    }
    // A corrupt ledger stops cleanup before any deletion; publication is separate.
    let extra = dir.join(format!("{:064x}", 5));
    fs::create_dir_all(&extra).unwrap();
    fs::write(ledger_path(&root), b"broken").unwrap();
    assert!(producer::prune(&root).is_err());
    assert!(extra.exists());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn f2_stopped_scope_horizon() {
    let root = root();
    let mut state = json!({});
    let checked = at("2026-10-18T11:00:00Z");
    let now = at("2027-01-19T00:00:00Z");
    let (m, f) = publication(
        vec![row("krx", "20261025"), row("krx", "20261026")],
        "2026-10-18T11:00:00Z",
    );
    publish_at(&root, &mut state, &m, &f, checked);
    let b = Bundle::load(&root).unwrap();
    let covered = b
        .entry(
            &b.projection("kr", "krx", "20261025", checked).unwrap().0,
            checked,
        )
        .unwrap();
    let uncovered = b
        .entry(
            &b.projection("kr", "krx", "20261026", checked).unwrap().0,
            checked,
        )
        .unwrap();
    assert!(b.projection("kr", "krx", "20261025", now).is_ok());
    assert!(
        b.projection("kr", "krx", "20261026", now).is_err(),
        "stopped scope gate"
    );
    assert!(admitted_at(&covered, now));
    assert!(!admitted_at(&uncovered, now), "stopped scope admission");
    assert_eq!(health(&covered, now)["stale"], false);
    assert_eq!(health(&uncovered, now)["stale"], true);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn f2_published_unknown_stays_unknown() {
    let root = root();
    let mut state = json!({});
    let (m, f) = publication(vec![row("krx", "20260108")], "2026-01-01T11:00:00Z");
    // Still Jan 8 in Seoul, but more than 7 * 24 hours since confirmation.
    publish_at(&root, &mut state, &m, &f, at("2026-01-08T12:00:00Z"));
    let mut l = ledger::read_market_calendar_inputs(root.to_str().unwrap()).unwrap();
    assert_eq!(l.entries[0].state, CalendarState::Unverified);
    assert!(Bundle::load(&root)
        .unwrap()
        .projection("kr", "krx", "20260108", Utc::now())
        .is_ok());
    replay(&root, &mut l);
    assert_eq!(
        l.entries[0].state,
        CalendarState::Unverified,
        "published unknown promoted"
    );
    let cached = ledger::load_market_calendar(root.to_str().unwrap()).unwrap();
    assert_eq!(cached.entries[0].state, CalendarState::Unverified);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn f2_damaged_retained_row_does_not_stop_install() {
    let root = root();
    let mut state = json!({});
    let (m, f) = publication(
        vec![row("krx", "20260102"), row("krx", "20260103")],
        "2026-01-02T00:00:00Z",
    );
    publish_at(&root, &mut state, &m, &f, at("2026-01-02T00:00:00Z"));
    let mut l = ledger::read_market_calendar_inputs(root.to_str().unwrap()).unwrap();
    l.entries
        .iter_mut()
        .find(|e| e.date == "20260102")
        .unwrap()
        .proof
        .official
        .as_mut()
        .unwrap()
        .entry["projection"]["reason"] = json!("damaged");
    save(&root, &l);
    let checked = Utc::now().to_rfc3339();
    let (m, f) = publication(vec![row("krx", "20270110")], &checked);
    producer::install(
        &root,
        &mut state,
        &m,
        &serde_json::to_vec(&m).unwrap(),
        &f,
        Utc::now(),
    )
    .unwrap();
    assert_eq!(state["current"]["generation_id"], checked);
    let published = ledger::read_market_calendar_inputs(root.to_str().unwrap()).unwrap();
    let loaded = ledger::load_market_calendar(root.to_str().unwrap()).unwrap();
    for l in [&published, &loaded] {
        assert_eq!(l.entries.len(), 3);
        for e in &l.entries {
            assert_eq!(
                e.state,
                if e.date == "20260102" {
                    CalendarState::Unverified
                } else {
                    CalendarState::ConfirmedClosed
                },
                "{}",
                e.date
            );
        }
    }
    fs::remove_dir_all(root).unwrap();
}
