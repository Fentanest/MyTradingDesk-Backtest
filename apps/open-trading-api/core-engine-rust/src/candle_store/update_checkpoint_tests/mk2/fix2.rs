use super::*;

struct Cleanup(String);
impl Drop for Cleanup {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn journal(root: &str, campaign: &str) -> PathBuf {
    store_dir(root)
        .join("update-coordinates")
        .join(hex::encode(Sha256::digest(campaign.as_bytes())))
}

fn seed_history(root: &str) {
    for campaign in ["past-a", "past-b", "past-c"] {
        let dir = journal(root, campaign);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("old.json"), "obsolete record").unwrap();
        std::fs::write(dir.join("old.json.123-0.tmp"), "partial write").unwrap();
    }
}

fn campaign_dirs(root: &str) -> usize {
    std::fs::read_dir(store_dir(root).join("update-coordinates"))
        .unwrap()
        .filter(|entry| entry.as_ref().unwrap().file_type().unwrap().is_dir())
        .count()
}

#[tokio::test]
async fn mk2_fix2_campaign_journals_do_not_accumulate() {
    let root_dir = temp_data_root("mk2-fix2-retention");
    let root = root_dir.as_str().to_owned();
    let _cleanup = Cleanup(root.clone());
    let _owner = crate::series_ledger_store::test_owner(&root);
    seed_history(&root);
    let mut counts = vec![campaign_dirs(&root)];
    for campaign in ["new-a", "new-b", "new-c"] {
        let (mut p, tasks) = setup(&root, 2);
        p.campaign_id = campaign.into();
        p.coordinates.clear();
        parallel_update::migrate(&mut p, &tasks, 0);
        save_update_progress(&root, &p).unwrap();
        let exec = ParallelFixture::new(&root, 2);
        parallel_update::run(
            &root,
            &mut p,
            &tasks,
            &exec,
            &fixture_timing(),
            Instant::now(),
        )
        .await
        .unwrap();
        save_update_progress(&root, &p).unwrap();
        assert_eq!((p.done, p.settled_count), (2, 2));
        assert_eq!(
            std::fs::read_dir(journal(&root, campaign)).unwrap().count(),
            2
        );
        counts.push(campaign_dirs(&root));
    }
    println!("B5 campaign directory counts: {counts:?}");
    assert_eq!(counts, vec![3, 1, 1, 1]);
    let mut completed = parallel_update::load(&root).unwrap();
    completed.running = false;
    save_update_progress(&root, &completed).unwrap();
    seed_history(&root);
    let snapshot = std::fs::read(update_progress_path(&root)).unwrap();
    cleanup_update_journals_at_startup(&root);
    assert_eq!(
        campaign_dirs(&root),
        1,
        "completed campaign also cleans at boot"
    );
    assert_eq!(
        std::fs::read(update_progress_path(&root)).unwrap(),
        snapshot
    );
    assert_eq!(parallel_update::load(&root).unwrap().settled_count, 2);
}

#[tokio::test(start_paused = true)]
async fn mk2_fix2_cleanup_crash_replays_current_and_retries_history() {
    const TEST: &str = "candle_store::update_checkpoint_tests::mk2::fix2::mk2_fix2_cleanup_crash_replays_current_and_retries_history";
    if let Ok(root) = std::env::var("MK2_FIX2_CRASH_ROOT") {
        let p: UpdateProgress = serde_json::from_slice(
            &std::fs::read(PathBuf::from(&root).join("new-snapshot.json")).unwrap(),
        )
        .unwrap();
        save_update_progress(&root, &p).unwrap();
        panic!("cleanup crash hook was not reached");
    }
    let root_dir = temp_data_root("mk2-fix2-crash");
    let root = root_dir.as_str().to_owned();
    let _cleanup = Cleanup(root.clone());
    let _owner = crate::series_ledger_store::test_owner(&root);
    let (mut p, tasks) = setup(&root, 2);
    let snapshot = std::fs::read(update_progress_path(&root)).unwrap();
    let mut exec = ParallelFixture::new(&root, 2);
    exec.hold_first = true;
    assert!(tokio::time::timeout(
        StdDuration::from_millis(200),
        parallel_update::run(
            &root,
            &mut p,
            &tasks,
            &exec,
            &fixture_timing(),
            Instant::now()
        )
    )
    .await
    .is_err());
    let current = journal(&root, &p.campaign_id);
    let records: BTreeMap<_, _> = std::fs::read_dir(&current)
        .unwrap()
        .map(|e| {
            let path = e.unwrap().path();
            let bytes = std::fs::read(&path).unwrap();
            (path, bytes)
        })
        .collect();
    assert_eq!(records.len(), 2);
    seed_history(&root);
    let temp = current.join("interrupted.json.123-0.tmp");
    std::fs::write(&temp, "partial write").unwrap();
    let snapshot_temp = store_dir(&root).join("_update.json.123-0.tmp");
    std::fs::write(&snapshot_temp, "partial snapshot").unwrap();
    std::fs::write(PathBuf::from(&root).join("new-snapshot.json"), &snapshot).unwrap();
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args([TEST, "--exact", "--nocapture"])
        .env("MK2_FIX2_CRASH_ROOT", &root)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(86), "{output:?}");
    assert_eq!(
        campaign_dirs(&root),
        3,
        "only one of three past dirs removed"
    );
    // The snapshot landed before deletion, but the newer peer completion still
    // lives only in the current journal and must survive the process loss.
    assert_eq!(
        std::fs::read(update_progress_path(&root)).unwrap(),
        snapshot
    );
    for (path, bytes) in &records {
        assert_eq!(&std::fs::read(path).unwrap(), bytes);
    }
    let mut disk = parallel_update::load(&root).unwrap();
    assert_eq!((disk.done, disk.settled_count), (0, 1));
    assert_eq!(disk.next_key, tasks[0].key);
    assert!(disk.coordinate_revision > 0);
    assert_eq!(
        disk.coordinates[&coordinate_id(&disk, &tasks[1])].proof_ids,
        vec!["000002"]
    );
    assert!(disk.coordinates[&coordinate_id(&disk, &tasks[0])]
        .commit_intent
        .is_some());
    // Boot retries cleanup before any new snapshot or worker is required.
    cleanup_update_journals_at_startup(&root);
    assert_eq!(
        std::fs::read(update_progress_path(&root)).unwrap(),
        snapshot
    );
    assert_eq!(campaign_dirs(&root), 1);
    assert!(!temp.exists());
    assert!(!snapshot_temp.exists());
    for (path, bytes) in &records {
        assert_eq!(&std::fs::read(path).unwrap(), bytes);
    }
    save_update_progress(&root, &disk).unwrap();
    exec.hold_first = false;
    parallel_update::run(
        &root,
        &mut disk,
        &tasks,
        &exec,
        &fixture_timing(),
        Instant::now(),
    )
    .await
    .unwrap();
    save_update_progress(&root, &disk).unwrap();
    let disk = parallel_update::load(&root).unwrap();
    assert_eq!((disk.done, disk.settled_count), (2, 2));
    assert!(disk.next_key.is_empty());
    let calls = exec.calls.lock().unwrap();
    assert_eq!(calls.iter().filter(|key| **key == tasks[0].key).count(), 2);
    assert_eq!(calls.iter().filter(|key| **key == tasks[1].key).count(), 1);
    println!("B5 crash: exit=86 dirs=4->3->1; settled=1->2; duplicate peer=0 missing=0");
}

#[test]
fn mk2_fix2_failed_snapshot_never_deletes_history() {
    let root_dir = temp_data_root("mk2-fix2-snapshot-failure");
    let root = root_dir.as_str().to_owned();
    let _cleanup = Cleanup(root.clone());
    let (mut p, _) = setup(&root, 2);
    seed_history(&root);
    let path = update_progress_path(&root);
    let old = std::fs::read(&path).unwrap();
    // Force atomic rename failure without changing permissions or global hooks.
    std::fs::remove_file(&path).unwrap();
    std::fs::create_dir(&path).unwrap();
    p.campaign_id = "next-campaign".into();
    assert!(save_update_progress(&root, &p).is_err());
    cleanup_update_journals_at_startup(&root);
    assert_eq!(campaign_dirs(&root), 3);
    for campaign in ["past-a", "past-b", "past-c"] {
        assert_eq!(
            std::fs::read(journal(&root, campaign).join("old.json")).unwrap(),
            b"obsolete record"
        );
    }
    std::fs::remove_dir(&path).unwrap();
    std::fs::write(&path, old).unwrap();
    save_update_progress(&root, &p).unwrap();
    assert_eq!(campaign_dirs(&root), 0);
    assert!(!std::fs::read_dir(store_dir(&root)).unwrap().any(|e| {
        let name = e.unwrap().file_name();
        let name = name.to_string_lossy();
        name.starts_with("_update.json.") && name.ends_with(".tmp")
    }));
}

#[tokio::test]
async fn mk2_fix2_cleanup_failure_warns_and_campaign_continues() {
    let root_dir = temp_data_root("mk2-fix2-cleanup-failure");
    let root = root_dir.as_str().to_owned();
    let _cleanup = Cleanup(root.clone());
    let _owner = crate::series_ledger_store::test_owner(&root);
    let (mut p, tasks) = setup(&root, 2);
    seed_history(&root);
    // remove_file must fail on a directory, including when tests run as root.
    let blocked = journal(&root, &p.campaign_id).join("blocked.tmp");
    std::fs::create_dir_all(&blocked).unwrap();
    let log_path = PathBuf::from(&root).join("cleanup-warning.log");
    let log = std::fs::File::create(&log_path).unwrap();
    let subscriber = tracing_subscriber::fmt()
        .with_ansi(false)
        .with_max_level(tracing::Level::WARN)
        .with_writer(move || log.try_clone().unwrap())
        .finish();
    tracing::subscriber::with_default(subscriber, || save_update_progress(&root, &p).unwrap());
    assert!(std::fs::read_to_string(&log_path)
        .unwrap()
        .contains("update_journal_cleanup_failed"));
    assert_eq!(
        campaign_dirs(&root),
        1,
        "other obsolete directories still cleaned"
    );
    let exec = ParallelFixture::new(&root, 2);
    parallel_update::run(
        &root,
        &mut p,
        &tasks,
        &exec,
        &fixture_timing(),
        Instant::now(),
    )
    .await
    .unwrap();
    assert_eq!((p.done, p.settled_count), (2, 2));
    assert_eq!(exec.calls.lock().unwrap().len(), 2);
    // A later snapshot retries residual cleanup after the failure is removed.
    std::fs::remove_dir(&blocked).unwrap();
    std::fs::write(&blocked, "now removable").unwrap();
    save_update_progress(&root, &p).unwrap();
    assert!(!blocked.exists());
    assert_eq!(parallel_update::load(&root).unwrap().settled_count, 2);
}
