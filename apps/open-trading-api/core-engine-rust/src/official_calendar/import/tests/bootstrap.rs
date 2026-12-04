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
    // Keep one pre-import early close whose open evidence depends on index CSVs.
    let parity = json_file(calendar_contract::contract_dir().join("fixtures/market-calendar/reader-parity.json")).unwrap();
    for (path, raw) in parity["files"].as_object().unwrap() {
        let path = root.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text(raw)).unwrap();
    }
    let case = arr(&parity["cases"]).iter().find(|c| c["name"] == "early_valid").unwrap();
    let mut early: MarketCalendarEntry = serde_json::from_value(case["ledger"]["entries"][0].clone()).unwrap();
    early.date = "20251224".into();
    let record = json_file(root.join(&early.proof.provider_record_refs[0])).unwrap();
    early.holiday_observation = Some(serde_json::from_value(record["holiday_observations"][&early.date].clone()).unwrap());
    let line = format!("{},10,11,9,10,1", date(&early.date).unwrap().and_hms_opt(0,0,0).unwrap().and_utc().timestamp());
    for symbol in ["SPI@SPX", "DJI@DJI"] {
        fs::write(root.join(format!("candle-store/index/us/D/{symbol}.csv")),format!("{line}\n")).unwrap();
    }
    early.proof.source_row_hashes = vec![hash(line.as_bytes())];
    early.proof.proof_id.clear();
    early.proof.proof_id = hash(&serde_json::to_vec(&early.proof).unwrap());
    let retained = b.entry(&select(&v,"krx","20260102"),now).unwrap();
    let mut initial = ledger(vec![historical.clone(),legacy("us","regular"),legacy("kr","index"),retained,early.clone()]);
    initial.writer_revision = ledger::HOLIDAY_WRITER_REVISION.into();
    save(&root, &initial);
    assert!(ledger::load_market_calendar(root.to_str().unwrap()).unwrap().entries.contains(&early), "legacy early close must replay");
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
    producer::record_manifest(&mut state,&m,&raw,now);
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
    if let Some(out) = std::env::var("CALIMP_TEST_EXPORT").ok().filter(|_| std::env::var_os("CALIMP_TEST_PUBLIC_STORE").is_none()) {
        fn copy_fixture(source: &Path, target: &Path) {
            fs::create_dir_all(target).unwrap();
            for item in fs::read_dir(source).unwrap() {
                let path = item.unwrap().path();
                let dest = target.join(path.file_name().unwrap());
                if path.is_dir() { copy_fixture(&path, &dest); }
                else { fs::copy(path, dest).unwrap(); }
            }
        }
        let out = std::path::PathBuf::from(format!("{out}.mixed"));
        assert!(!out.exists());
        copy_fixture(&root, &out);
        write(out.join("rust-readiness.json"), &super::super::super::readiness(&root));
    }
    println!("mixed compatibility: {} rows; frozen sha256 {}; original entries sha256 {}",keys.len(),hash(&frozen_bytes),sha(&before));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn historical_projection_from_public_bundle() {
    let root = std::env::temp_dir().join(format!(
        "calimp-l7-d-{}-{}",
        std::process::id(),
        Utc::now().timestamp_nanos_opt().unwrap()
    ));
    let fixture = json_file(
        calendar_contract::contract_dir()
            .join("fixtures/market-calendar/projection-history-test.json"),
    )
    .unwrap();
    let now = timestamp(&fixture["now"]).unwrap();
    let mut files: BTreeMap<_, _> = fixture["files"]
        .as_object()
        .unwrap()
        .iter()
        .map(|(name, contents)| (name.clone(), text(contents).as_bytes().to_vec()))
        .collect();
    let raw = files.remove("manifest.json").unwrap();
    let m: Value = serde_json::from_slice(&raw).unwrap();
    let mut state = json!({"schema_version":1});
    producer::record_manifest(&mut state, &m, &raw, now);
    producer::install(&root, &mut state, &m, &raw, &files, now).unwrap();
    let l = ledger::load_market_calendar(root.to_str().unwrap()).unwrap();
    for case in arr(&fixture["cases"]) {
        let e = l
            .entries
            .iter()
            .find(|e| {
                e.market == case["market"] && e.venue == case["venue"] && e.date == case["date"]
            })
            .unwrap();
        assert_eq!(
            serde_json::to_value(e.state).unwrap(),
            case["state"],
            "{case}"
        );
        if e.state == CalendarState::Unverified {
            assert!(!admitted_at(e, now));
            continue;
        }
        assert!(admitted_at(e, now), "{case}");
        let p = &e.proof.official.as_ref().unwrap().entry["projection"];
        assert_eq!(p["proof"]["source_grades"], case["source_grades"], "{case}");
        assert_eq!(
            text(&p["regular_break"]),
            text(&case["regular_break"]),
            "{case}"
        );
        if let Some(expected) = case.get("unverified_windows") {
            assert_eq!(&p["unverified_windows"], expected, "{case}");
        }
        let overrides = &p["boundary_overrides"]["windows"];
        assert_eq!(
            Value::Array(arr(overrides).to_vec()),
            case["windows"],
            "{case}"
        );
    }
    println!(
        "{} historical projection cases passed",
        arr(&fixture["cases"]).len()
    );
    for (clock, state, session) in [
        ("13:59:59", "open", Some("regular")),
        ("14:00:00", "unknown", None),
        ("15:00:00", "unknown", None),
        ("15:59:59", "unknown", None),
        ("16:00:00", "unknown", None),
        ("17:00:00", "unknown", None),
    ] {
        let at = DateTime::parse_from_rfc3339(&format!("2026-11-25T{clock}-05:00"))
            .unwrap()
            .timestamp();
        let context = crate::us_session_authority::desk_context(
            root.to_str().unwrap(), "NAS", at, &["2026-11-25".into()]
        ).unwrap();
        assert_eq!(context.authority.state, state, "{clock}");
        assert_eq!(context.authority.active_session.as_deref(), session, "{clock}");
    }
    // The previous producer-owned year must win over public additions and overlaps.
    let mut previous = l.clone();
    let e = previous
        .entries
        .iter_mut()
        .find(|e| e.date == "19851226")
        .unwrap();
    e.state = CalendarState::ConfirmedClosed;
    e.basis = "confirmed".into();
    e.boundary_overrides = None;
    e.proof.kind = "fixture-legacy".into();
    e.proof.official = None;
    e.source = "fixture-legacy".into();
    let existing = e.clone();
    previous
        .entries
        .retain(|e| &e.date[..4] != "1985" || e.date == "19851226");
    save(&root, &previous);
    producer::install(&root, &mut state, &m, &raw, &files, now).unwrap();
    let retained = ledger::read_market_calendar_inputs(root.to_str().unwrap()).unwrap();
    assert!(retained.entries.contains(&existing));
    assert!(!retained.entries.iter().any(|e| e.date == "19851228"));
    assert!(retained.entries.iter().any(|e| e.date == "19981118"));

    // Model a full-history publication that fits the byte budget in compact
    // JSON. The same budget still rejects overflow without changing the ledger.
    let replayed = ledger::load_market_calendar(root.to_str().unwrap()).unwrap();
    let entry_limit = replayed.entries.len();
    ledger::write_market_ledger(
        &root,
        &replayed,
        calendar_contract::MAX_MARKET_BYTES,
        entry_limit,
    )
    .unwrap();
    let previous_bytes = fs::read(ledger_path(&root)).unwrap();
    let compact_limit = serde_json::to_vec(&replayed).unwrap().len() as u64 + 1;
    assert!(previous_bytes.len() as u64 > compact_limit);
    let result = ledger::write_market_ledger(&root, &replayed, compact_limit - 1, entry_limit);
    assert_eq!(
        result.unwrap_err().to_string(),
        "market ledger byte cap exceeded"
    );
    assert_eq!(fs::read(ledger_path(&root)).unwrap(), previous_bytes);
    ledger::write_market_ledger(&root, &replayed, compact_limit, entry_limit).unwrap();
    let compact_bytes = fs::read(ledger_path(&root)).unwrap();
    assert_eq!(compact_bytes.len() as u64, compact_limit);
    assert_eq!(
        serde_json::from_slice::<Value>(&compact_bytes).unwrap(),
        serde_json::from_slice::<Value>(&previous_bytes).unwrap(),
    );
    fs::remove_dir_all(root).unwrap();
}
