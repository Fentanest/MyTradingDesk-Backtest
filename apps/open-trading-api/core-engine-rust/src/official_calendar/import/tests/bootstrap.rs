use super::*;

fn inputs(root: &Path, b: &Bundle) -> (Value, Vec<u8>, BTreeMap<String, Vec<u8>>) {
    let m = b.manifest.clone();
    let raw = serde_json::to_vec(&m).unwrap();
    let files = arr(&m["files"]).iter().map(|f| {
        let name = text(&f["path"]);
        (name.to_string(), fs::read(root.join(STORE).join("bundles")
            .join(text(&b.state["current"]["bundle"])).join(name)).unwrap())
    }).collect();
    (m, raw, files)
}
fn assert_consumers(root: &Path) {
    let l = ledger::load_market_calendar(root.to_str().unwrap()).unwrap();
    for (market, venue, day, session) in [("kr","krx","20261012","J"),
        ("kr","nxt","20260102","NX"),("us","regular","20261127","regular")] {
        let e = ledger::market_boundary_entry(root.to_str().unwrap(),market,venue,day).unwrap();
        assert_eq!(e.proof.kind, IMPORT);
        assert!(matches!(engine(root).expected_slots(session,date(day).unwrap(),"1m").unwrap(), SlotOutcome::Available{..}));
    }
    // Exercise the existing WAL calendar preflight with synthetic domestic bars.
    for day in ["20261012"] {
        let row = crate::candle_csv::Row::legacy(crate::candle::Candle {
            ts: date(day).unwrap().and_hms_opt(0,0,0).unwrap().and_utc().timestamp(),
            open:100.0,high:101.0,low:99.0,close:100.0,volume:10.0 });
        let result = ledger::project_wal_coordinate_with_calendar(root.to_str().unwrap(),
            "candle-store/krx/D/005930.csv",None,&[row],None,&l);
        assert!(result.is_ok(),"{day}: {result:?}");
    }
    assert!(ledger::market_date_entry(root.to_str().unwrap(),"kr","krx","20250102").is_err());
    assert!(matches!(engine(root).expected_slots("J",date("20250102").unwrap(),"1m").unwrap(),SlotOutcome::Unavailable{..}));
    let range=DateRange { start:date("20250102").unwrap(),end:date("20250102").unwrap(),as_of:Utc::now() };
    assert!(matches!(engine(root).expected_periods("J","krx","W",range).unwrap(),PeriodOutcome::Unavailable{..}));
}

#[test]
fn bootstrap_without_history_and_repeat_publication() {
    let (root, v, b) = fixture();
    let now = timestamp(&v["now"]).unwrap();
    let (m, raw, files) = inputs(&root,&b);
    fs::remove_file(root.join(STORE).join("state.json")).unwrap();
    assert!(!root.join(FREEZE).exists() && !ledger_path(&root).exists());
    let mut state = json!({"schema_version":1});
    producer::record_manifest(&mut state,&m,&raw,now);
    producer::install(&root,&mut state,&m,&raw,&files,now).unwrap();
    assert_consumers(&root);
    let first = json_file(ledger_path(&root)).unwrap();
    let current = state["current"].clone();
    // Also recover a state/ledger interruption: same-bundle installs must rebuild.
    fs::remove_file(ledger_path(&root)).unwrap();
    producer::install(&root,&mut state,&m,&raw,&files,now+chrono::Duration::minutes(1)).unwrap();
    assert_eq!(json_file(ledger_path(&root)).unwrap()["entries"],first["entries"]);
    assert_eq!(state["current"],current);
    assert!(!root.join(FREEZE).exists());
    assert!(!root.join("shared/market-calendar/nxt-cutover.json").exists());
    if let Some(out) = std::env::var("CALIMP_TEST_EXPORT").ok().filter(|_| std::env::var_os("CALIMP_TEST_PUBLIC_STORE").is_none()) {
        let out = std::path::PathBuf::from(out);
        assert!(!out.exists());
        for (name,bytes) in &files { fs::create_dir_all(out.join("public")).unwrap(); fs::write(out.join("public").join(name),bytes).unwrap(); }
        fs::write(out.join("public/manifest.json"),&raw).unwrap();
        write(out.join("shared/market-calendar/market-ledger.json"),&json_file(ledger_path(&root)).unwrap());
        write(out.join(STORE).join("state.json"),&state);
        let dir = out.join(STORE).join("bundles").join(hash(&raw));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("manifest.json"),&raw).unwrap();
        for (name,bytes) in &files { fs::write(dir.join(name),bytes).unwrap(); }
        write(out.join("rust-readiness.json"),&super::super::super::readiness(&root));
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn bootstrap_without_ledger_rejects_corrupt_archive() {
    let (root, v, b) = fixture();
    let now = timestamp(&v["now"]).unwrap();
    let (m, raw, files) = inputs(&root, &b);
    fs::remove_file(root.join(STORE).join("state.json")).unwrap();
    assert!(!ledger_path(&root).exists());
    fs::write(root.join(FREEZE), b"broken").unwrap();
    let mut state = json!({"schema_version":1});
    producer::record_manifest(&mut state, &m, &raw, now);

    assert!(producer::install(&root, &mut state, &m, &raw, &files, now).is_err());
    assert!(!ledger_path(&root).exists());
    assert!(state.get("current").is_none());
    assert!(!root.join(STORE).join("state.json").exists());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn existing_mixed_history_survives_and_missing_or_damaged_archive_blocks() {
    let (root,v,b) = fixture();
    let now = timestamp(&v["now"]).unwrap();
    let record = json!({"kind":FROZEN,"projection":{"market":"kr","venue":"nxt","date":"20251230","state":"rule_projected_open"},
        "resolved_windows":[{"code":"main","start":32430,"end":55200,"emission":"Continuous"}],"resolved_close":55200});
    let mut f = json!({"kind":FROZEN,"cutoff":"20260101","migrated_at":now,
        "original_binding_raw":"{}","original_binding_sha256":hash(b"{}"),
        "slot_contract_sha256":Contract::load().unwrap().sha256,"entries":[record]});
    f["content_sha256"]=json!(sha(&f)); write(root.join(FREEZE),&f);
    let historical = make_entry(record,text(&f["content_sha256"])).unwrap();
    let legacy = |market: &str, venue: &str| {
        let mut e=historical.clone();
        e.market=market.into(); e.venue=venue.into(); e.date="20251229".into();
        e.state=CalendarState::Unverified; e.basis="unverified".into(); e.source="fixture".into();
        e.proof.kind="none".into(); e.proof.proof_id=String::new(); e.proof.official=None;
        e.boundary_overrides=None;
        e
    };
    let retained = b.entry(&select(&v,"krx","20260102"),now).unwrap();
    save(&root,&ledger(vec![historical.clone(),legacy("us","regular"),legacy("kr","index"),retained]));
    let (mut m,_,mut files)=inputs(&root,&b);
    // Omit one past row from the new bundle, retaining its original proof/bundle.
    let mut rows:Vec<Value>=serde_json::from_slice(&files["calendar-2026.json"]).unwrap();
    rows.retain(|r| !(r["venue"]=="krx" && r["date"]=="20260102"));
    files.insert("calendar-2026.json".into(),serde_json::to_vec(&rows).unwrap());
    for f in m["files"].as_array_mut().unwrap() { f["sha256"]=json!(hash(&files[text(&f["path"])])); }
    let raw=serde_json::to_vec(&m).unwrap();
    let before=json_file(ledger_path(&root)).unwrap()["entries"].clone();
    let frozen_bytes=fs::read(root.join(FREEZE)).unwrap();
    let mut state=b.state.clone();
    producer::install(&root,&mut state,&m,&raw,&files,now).unwrap();
    let first=json_file(ledger_path(&root)).unwrap();
    for e in arr(&before) { assert!(arr(&first["entries"]).contains(e),"lost {e}"); }
    let e=ledger::market_boundary_entry(root.to_str().unwrap(),"kr","nxt","20251230").unwrap();
    assert_eq!(super::super::super::close(&e).unwrap(),55200);
    assert_eq!(windows(&e,&Contract::load().unwrap()).unwrap()[0].start,32430);
    let current=state["current"].clone();
    let bytes=fs::read(ledger_path(&root)).unwrap();
    fs::write(root.join(FREEZE),b"broken").unwrap();
    assert!(producer::install(&root,&mut state,&m,&raw,&files,now).is_err());
    fs::remove_file(root.join(FREEZE)).unwrap();
    assert!(producer::install(&root,&mut state,&m,&raw,&files,now).is_err());
    assert_eq!(state["current"],current); assert_eq!(fs::read(ledger_path(&root)).unwrap(),bytes);
    fs::write(root.join(FREEZE),&frozen_bytes).unwrap();
    producer::install(&root,&mut state,&m,&raw,&files,now+chrono::Duration::minutes(1)).unwrap();
    assert_eq!(state["current"],current);
    assert_eq!(json_file(ledger_path(&root)).unwrap()["entries"],first["entries"]);
    assert_eq!(fs::read(root.join(FREEZE)).unwrap(),frozen_bytes);
    let keys:BTreeSet<_>=arr(&first["entries"]).iter().map(|e| (e["market"].clone().to_string(),e["venue"].clone().to_string(),e["date"].clone().to_string())).collect();
    assert_eq!(keys.len(),arr(&first["entries"]).len());
    println!("mixed compatibility: {} rows; frozen sha256 {}; original entries sha256 {}",keys.len(),hash(&frozen_bytes),sha(&before));
    fs::remove_dir_all(root).unwrap();
}
