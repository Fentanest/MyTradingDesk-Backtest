// WF-2 synthetic receipt/coverage regression; included only by cfg(test).

#[test]
fn wf2_unapplied_receipt_never_certifies_ingestion_coverage() {
    let root = std::env::temp_dir().join(format!(
        "wf2-coverage-{}-{}",
        std::process::id(),
        Utc::now().timestamp_nanos_opt().unwrap()
    ));
    let (owner, _calendar) = n7s9_2g_seed_rows(&root, &[("2026-09-18", 2)]);
    let member = n7s9_2g_member("2026-09-18");
    let root_str = root.to_str().unwrap();
    let view = owner.try_read_view().unwrap();
    let lookup = || evidence(root_str, &member, Some(&view), &mut 0).1;
    assert_eq!(lookup()["coverage_complete"], true);
    let wal = root.join("candle-ingestion/wal").join(format!(
        "{}.wal",
        crate::candle_csv::sha(member.store_ref.as_bytes())
    ));
    let bytes = std::fs::read(&wal).unwrap();
    let mut offset = 0;
    let mut last = 0;
    while offset < bytes.len() {
        last = offset;
        offset +=
            40 + u32::from_be_bytes(bytes[offset + 4..offset + 8].try_into().unwrap()) as usize;
    }
    let terminal: Value = serde_json::from_slice(&bytes[last + 40..]).unwrap();
    assert_eq!(terminal["kind"], "APPLIED");
    std::fs::write(&wal, &bytes[..last]).unwrap();
    // A present WAL with an unfinished transaction is actual recovery work.
    assert_eq!(lookup()["coverage_complete"], false);
    let settled = root.join("candle-ingestion/wal").join(format!(
        "{}.settled.json",
        terminal["tx_id"].as_str().unwrap()
    ));
    std::fs::remove_file(&settled).unwrap();
    std::fs::create_dir(&settled).unwrap();
    crate::candle_wal::recover_all(root_str).unwrap();
    assert_eq!(owner.recovery_status()["pending_count"], 1);
    assert_eq!(lookup()["coverage_complete"], false);
    assert_eq!(lookup()["reason"], "recovery_pending");
    assert!(!crate::candle_wal::readable(&root.join(&member.store_ref)));
    std::fs::remove_dir(&settled).unwrap();
    crate::candle_wal::recover_all(root_str).unwrap();
    assert_eq!(owner.recovery_status()["pending_count"], 0);
    assert_eq!(lookup()["coverage_complete"], true);
    drop(view);
    drop(owner);
    std::fs::remove_dir_all(root).unwrap();
}
