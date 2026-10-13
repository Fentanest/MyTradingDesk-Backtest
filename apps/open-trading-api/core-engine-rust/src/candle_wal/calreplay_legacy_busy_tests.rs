#[test]
fn calreplay_legacy_startup_busy_leaves_coordinate_pending_and_writes_open() {
    let root = root("calreplay-legacy-busy");
    let owner = crate::series_ledger_store::test_owner(&root);
    let path = series(&root);
    let c = coordinate(&root, &path).unwrap();
    let rows = proof_rows(&root, &path, "ls", &[candle(DAY, 100.0)]);
    merge(
        &crate::series_ledger_store::legacy_write(&root).unwrap(),
        &root,
        &path,
        rows,
        "D",
        MergeMode::Upsert,
    )
    .unwrap();
    let wal = wal_path(&root, &c);
    let bytes = fs::read(&wal).unwrap();
    let mut at = 0;
    while let Some((record, next)) = frame(&bytes, at) {
        if matches!(record, Record::Applied { .. }) {
            fs::write(&wal, &bytes[..at]).unwrap();
            break;
        }
        at = next;
    }
    assert_eq!(fs::metadata(&wal).unwrap().len() as usize, at);
    let calendar = Path::new(&root).join("shared/market-calendar/market-ledger.json");
    let mut ledger: crate::data_integrity_ledger::MarketCalendarLedger =
        serde_json::from_slice(&fs::read(&calendar).unwrap()).unwrap();
    ledger.generated_at = "invalidate-cache".into();
    let replacement = calendar.with_extension("replacement");
    fs::write(&replacement, serde_json::to_vec(&ledger).unwrap()).unwrap();
    fs::rename(&replacement, &calendar).unwrap();
    let mut steps = Vec::new();
    for _ in 0..4 {
        let (reached_tx, reached_rx) = std::sync::mpsc::channel();
        let (proceed_tx, proceed_rx) = std::sync::mpsc::channel();
        crate::data_integrity_ledger::replay_cache::pause_next_record(
            &calendar, reached_tx, proceed_rx,
        );
        steps.push((reached_rx, proceed_tx));
    }
    let worker_root = root.clone();
    let worker = std::thread::spawn(move || recover_all(&worker_root));
    for (attempt, (reached, proceed)) in steps.into_iter().enumerate() {
        reached
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("calendar replay attempt reached");
        ledger.generated_at = format!("replacement-{attempt}");
        fs::write(&replacement, serde_json::to_vec(&ledger).unwrap()).unwrap();
        fs::rename(&replacement, &calendar).unwrap();
        proceed.send(()).unwrap();
    }
    worker.join().unwrap().unwrap();
    assert_eq!(fs::metadata(&wal).unwrap().len() as usize, at);
    assert_eq!(
        owner.recovery_status()["pending_reasons"]["generation_busy"],
        1
    );
    crate::series_ledger_store::legacy_write(&root).unwrap();
    let replay_rows = proof_rows(&root, &path, "ls", &[candle(DAY, 101.0)]);
    merge(
        &crate::series_ledger_store::legacy_write(&root).unwrap(),
        &root,
        &path,
        replay_rows,
        "D",
        MergeMode::Upsert,
    )
    .unwrap();
    assert_eq!(owner.recovery_status()["pending_count"], 0);
    assert!(is_committed(&root, &c));
    fs::remove_dir_all(root).unwrap();
}
