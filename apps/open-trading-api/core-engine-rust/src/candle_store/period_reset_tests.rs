use super::*;
const C: &str = "candle-store/krx/W/005930.csv";
// U28-E: every reset fixture owns its sibling backup directory too.
pub(super) fn cleanup(root: &str) {
    let sibling = bundle_root(root).unwrap().parent().unwrap().to_path_buf();
    if sibling.exists() { fs::remove_dir_all(sibling).unwrap(); }
    fs::remove_dir_all(root).unwrap();
}
pub(super) fn fixture() -> (
    crate::test_temp::TestTempDir,
    String,
    Arc<crate::series_ledger_store::StoreHandle>,
) {
    let fixture = crate::test_temp::TestTempDir::new("u28d");
    let root = fixture.join("core");
    let owner = crate::series_ledger_store::test_owner(&root);
    let root = root.to_str().unwrap().to_string();
    // C3: U30 기간 초기화는 수집 대상 equity 좌표만 받는다.
    crate::collection_targets::test_admit(&root, &["005930", "000660", "000001"], &[]);
    let rows = kis_rows(&root);
    crate::candle_wal::merge(
        &owner.try_legacy_write().unwrap(),
        &root,
        &Path::new(&root).join(C),
        rows,
        "W",
        crate::candle_wal::MergeMode::Upsert,
    )
    .unwrap();
    (fixture, root, owner)
}
fn kis_rows(root: &str) -> Vec<crate::candle_csv::Row> {
    crate::candle_provenance::attribute_with(
        root,
        C,
        &[Candle::new(1788739200, 100., 101., 99., 100., 10.)],
        "W",
        vec![crate::candle_ingestion::ProviderProof {
            provider: "kis".into(),
            endpoint_tr: "FHKST03010100".into(),
            request_hash: crate::candle_csv::sha(b"u28d request"),
            raw_response: "{}".into(),
            response_hash: crate::candle_csv::sha(b"{}"),
            response_at: "2026-09-14T00:00:00Z".into(),
            ..Default::default()
        }],
    )
    .unwrap()
}

#[test]
fn u30_followup_intent_snapshot_reads_only_its_metadata_page() {
    use crate::series_ledger_store::paths::READ_TRACE;
    let (_fixture, root, owner) = fixture();
    let logical = owner.try_read_view().unwrap().legacy_full().unwrap();
    crate::series_ledger_store::test_materialize_physical(Path::new(&root), &logical);
    let path = Path::new(&root).join(C);
    let wal = crate::candle_wal::wal_path(&root, C);
    let r = Reset { execution_id: "snapshot-scope".into(), coordinate: C.into(),
        old_sha: hash(&path).unwrap(), wal_sha: hash(&wal).unwrap(),
        stage: Stage::Intent, retirement: false, receiving: true };
    save(&root, &r).unwrap();
    let error = reset_steps(&root, &r.execution_id, &[C.into()], |stage| {
        if stage == "intent" { READ_TRACE.with(|reads| reads.borrow_mut().clear()); }
        anyhow::ensure!(stage != "before_delete", "scope stop before deletion");
        Ok(())
    }).unwrap_err();
    assert_eq!(error.to_string(), "scope stop before deletion");
    let pages: Vec<_> = READ_TRACE.with(|reads| reads.borrow().iter()
        .filter(|p| p.contains("/pages/")).cloned().collect());
    assert_eq!(pages.len(), 1, "a one-coordinate snapshot must not scan the full listing");
    assert_eq!(hash(&path).unwrap(), r.old_sha);
    assert_eq!(hash(&wal).unwrap(), r.wal_sha);
    assert_eq!(read_reset(&root, C).unwrap().unwrap().stage, Stage::Copied);
    let saved = bundle_root(&root).unwrap().join(&r.execution_id)
        .join(crate::candle_csv::sha(C.as_bytes())).join("ledger.json");
    let snapshot: Value = serde_json::from_slice(&fs::read(saved).unwrap()).unwrap();
    assert_eq!(snapshot["logical"], serde_json::to_value(logical.series.iter()
        .find(|s| s.store_ref == C).unwrap()).unwrap());
    cleanup(&root);
}

#[test]
fn u30_followup_real_v2_snapshot_retries_only_transient_busy() {
    use crate::series_ledger_store::{ErrorKind, StoreError};
    let (_fixture, root, owner) = fixture();
    let logical = owner.try_read_view().unwrap().legacy_full().unwrap();
    crate::series_ledger_store::test_materialize_physical(Path::new(&root), &logical);
    let path = Path::new(&root).join(C);
    let wal = crate::candle_wal::wal_path(&root, C);
    let mut r = Reset { execution_id: "bounded-busy".into(), coordinate: C.into(),
        old_sha: hash(&path).unwrap(), wal_sha: hash(&wal).unwrap(),
        stage: Stage::Intent, retirement: false, receiving: true };
    save(&root, &r).unwrap();
    let maintenance = collection_gate::maintenance(&root).unwrap();
    maintenance.sync_scope(|| {
        let permit = crate::series_ledger_store::runtime_write(&root).unwrap();
        assert!(matches!(permit, RuntimeWritePermit::New(_)));
        let foreign = owner.parse.lock().unwrap();
        let mut attempts = 0;
        let error = retry_snapshot(|| {
            attempts += 1;
            read_snapshot(&root, C, &permit)
        }).unwrap_err();
        assert_eq!(attempts, 4);
        assert_eq!(error.downcast_ref::<StoreError>().unwrap().kind, ErrorKind::GenerationBusy);
        drop(foreign);
        let mut foreign = Some(owner.parse.lock().unwrap());
        attempts = 0;
        // Release after a real failed read, not a wall-clock sleep or a fake
        // Busy result. Exercise the exact retry/read pair used by settle.
        let snapshot = retry_snapshot(|| {
            attempts += 1;
            let result = read_snapshot(&root, C, &permit);
            if attempts == 1 {
                assert_eq!(result.as_ref().unwrap_err().downcast_ref::<StoreError>().unwrap().kind,
                    ErrorKind::GenerationBusy);
                drop(foreign.take());
            }
            result
        }).unwrap().unwrap();
        assert_eq!(attempts, 2);
        assert_eq!(snapshot["logical"]["store_ref"], C);
        assert_eq!(hash(&path).unwrap(), r.old_sha);
        assert_eq!(hash(&wal).unwrap(), r.wal_sha);
        assert_eq!(read_reset(&root, C).unwrap().unwrap().stage, Stage::Intent);
        settle(&root, &mut r, &permit, None, &mut |_| Ok(())).unwrap();
        assert_eq!(r.stage, Stage::Settled);
    });
    drop(maintenance);
    cleanup(&root);
}

#[test]
fn u30_followup_snapshot_absence_and_authority_errors_are_not_busy() {
    use crate::series_ledger_store::{paths, ErrorKind, StoreError};
    let (_fixture, root, owner) = fixture();
    let logical = owner.try_read_view().unwrap().legacy_full().unwrap();
    crate::series_ledger_store::test_materialize_physical(Path::new(&root), &logical);
    let permit = crate::series_ledger_store::runtime_write(&root).unwrap();
    assert!(matches!(permit, RuntimeWritePermit::New(_)));
    assert!(read_snapshot(&root, "candle-store/krx/W/000660.csv", &permit).unwrap().is_none());
    let view = owner.try_read_view().unwrap();
    let bucket = usize::from_str_radix(&crate::candle_csv::sha(C.as_bytes())[..2], 16).unwrap();
    let page_ref = view.root().unwrap().pages[bucket].path.clone();
    drop(view);
    let namespace = Path::new(&root).join(paths::NAMESPACE);
    // Actual read fault, target-page digest mismatch and owner mismatch are
    // terminal on the first attempt. None may be treated as absent metadata.
    for (file, fault, kind) in [
        (page_ref.as_str(), true, ErrorKind::StorageUnavailable),
        (page_ref.as_str(), false, ErrorKind::InvalidFormat),
        ("OWNER.json", false, ErrorKind::OwnerMismatch),
    ] {
        let path = namespace.join(file);
        let before = fs::read(&path).unwrap();
        if fault {
            paths::READ_FAULT.with(|f| *f.borrow_mut() = Some((file.into(), libc::EIO)));
        } else {
            let mut altered = before.clone(); altered.push(b' ');
            fs::write(&path, altered).unwrap();
        }
        let mut attempts = 0;
        let result = retry_snapshot(|| { attempts += 1; read_snapshot(&root, C, &permit) });
        paths::READ_FAULT.with(|f| *f.borrow_mut() = None);
        if !fault { fs::write(&path, before).unwrap(); }
        assert_eq!(attempts, 1);
        assert_eq!(result.unwrap_err().downcast_ref::<StoreError>().unwrap().kind, kind);
    }
    assert!(read_snapshot(&root, C, &permit).unwrap().is_some());
    cleanup(&root);
}

#[test]
fn u30_runtime_v2_intent_snapshot_and_retry() {
    let (_fixture, root, owner) = fixture();
    let logical = owner.try_read_view().unwrap().legacy_full().unwrap();
    crate::series_ledger_store::test_materialize_physical(Path::new(&root), &logical);
    let canonical = Path::new(&root).join(C);
    let wal = crate::candle_wal::wal_path(&root, C);
    let before = fs::read(&canonical).unwrap();
    let before_wal = fs::read(&wal).unwrap();
    // Reproduce the retained Intent, using the real runtime New permit. No
    // foreign reader is running; this distinguishes self-reentry from contention.
    let r = Reset {
        execution_id: "v2-intent".into(), coordinate: C.into(),
        old_sha: hash(&canonical).unwrap(), wal_sha: hash(&wal).unwrap(),
        stage: Stage::Intent, retirement: false, receiving: true,
    };
    save(&root, &r).unwrap();
    assert!(matches!(crate::series_ledger_store::runtime_write(&root).unwrap(), RuntimeWritePermit::New(_)));
    reset_steps(&root, "v2-intent", &[C.into()], |stage| {
        anyhow::ensure!(stage != "before_delete", "offline before_delete stop");
        Ok(())
    }).unwrap_err();
    assert_eq!(read_reset(&root, C).unwrap().unwrap().stage, Stage::Copied);
    assert_eq!(fs::read(&canonical).unwrap(), before);
    assert_eq!(fs::read(&wal).unwrap(), before_wal);
    let image = bundle_root(&root).unwrap().join("v2-intent")
        .join(crate::candle_csv::sha(C.as_bytes()));
    let snapshot: Value = serde_json::from_slice(&fs::read(image.join("ledger.json")).unwrap()).unwrap();
    assert_eq!(snapshot["logical"]["store_ref"], C);
    assert_eq!(snapshot["logical"]["dates"], serde_json::to_value(&logical.series.iter().find(|s| s.store_ref == C).unwrap().dates).unwrap());
    reset(&root, "v2-intent", &[C.into()]).unwrap();
    assert_eq!(read_reset(&root, C).unwrap().unwrap().stage, Stage::Settled);
    assert!(!canonical.exists());
    assert!(!wal.exists());
    assert_eq!(fs::read(image.join("canonical.csv")).unwrap(), before);
    assert_eq!(fs::read(image.join("retired.wal")).unwrap(), before_wal);
    let view = owner.try_read_view().unwrap();
    let after = view.coordinate(C).unwrap();
    assert!(after.envelope.logical.dates.is_empty());
    assert!(after.envelope.projection_receipt.is_none());
    drop((after, view));
    reset(&root, "v2-intent", &[C.into()]).unwrap();
    cleanup(&root);
}

#[test]
fn u30_runtime_v2_foreign_parser_blocks_intent_without_deletion() {
    let (_fixture, root, owner) = fixture();
    let logical = owner.try_read_view().unwrap().legacy_full().unwrap();
    crate::series_ledger_store::test_materialize_physical(Path::new(&root), &logical);
    let path = Path::new(&root).join(C);
    let wal = crate::candle_wal::wal_path(&root, C);
    let before = (fs::read(&path).unwrap(), fs::read(&wal).unwrap());
    let mut r = Reset { execution_id: "foreign-parser".into(), coordinate: C.into(),
        old_sha: hash(&path).unwrap(), wal_sha: hash(&wal).unwrap(),
        stage: Stage::Intent, retirement: false, receiving: true };
    save(&root, &r).unwrap();
    let maintenance = collection_gate::maintenance(&root).unwrap();
    maintenance.sync_scope(|| {
        let permit = crate::series_ledger_store::runtime_write(&root).unwrap();
        assert!(matches!(permit, RuntimeWritePermit::New(_)));
        let foreign = owner.parse.lock().unwrap();
        let error = settle(&root, &mut r, &permit, None, &mut |_| Ok(())).unwrap_err();
        assert_eq!(error.to_string(), "GenerationBusy: parser occupied");
        assert_eq!(r.stage, Stage::Intent);
        assert_eq!(read_reset(&root, C).unwrap().unwrap().stage, Stage::Intent);
        assert_eq!((fs::read(&path).unwrap(), fs::read(&wal).unwrap()), before);
        drop(foreign);
        settle(&root, &mut r, &permit, None, &mut |_| Ok(())).unwrap();
        assert_eq!(r.stage, Stage::Settled);
    });
    drop(maintenance);
    cleanup(&root);
}
#[test]
fn u28d_copy_failure_keeps_original_and_rejects_other_coordinates() {
    let (_fixture, root, _owner) = fixture();
    let path = Path::new(&root).join(C);
    let before = fs::read(&path).unwrap();
    let dest = bundle_root(&root)
        .unwrap()
        .join("copy-fail")
        .join(crate::candle_csv::sha(C.as_bytes()));
    crate::backfill_util::create_parent(&dest).unwrap();
    fs::write(&dest, b"not a directory").unwrap();
    assert!(reset(&root, "copy-fail", &[C.into()]).is_err());
    assert_eq!(fs::read(path).unwrap(), before);
    for c in [
        "candle-store/krx/D/005930.csv",
        "candle-store/nasdaq/W/AAPL.csv",
        "candle-store/krx/1m/005930.csv",
        "candle-store/investor-flow/W/005930.csv",
        "candle-store/krx/W/../005930.csv",
    ] {
        assert!(reset(&root, "reject", &[c.into()]).is_err());
    }
    assert!(validate_coordinate("candle-store/index/krx/Y/999.csv").is_ok());
    cleanup(&root);
}
#[test]
fn u28d_legacy_restart_before_after_delete_and_projection_failure() {
    for stop in ["before_delete", "after_delete", "projection"] {
        let (_fixture, root, owner) = fixture();
        let canonical = Path::new(&root).join(C);
        let bytes = fs::read(&canonical).unwrap();
        assert!(reset_steps(&root, "restart", &[C.into()], |s| {
            if s == stop {
                anyhow::bail!("injected {stop}")
            }
            Ok(())
        })
        .is_err());
        assert_eq!(canonical.exists(), stop == "before_delete");
        assert!(check_ready(&root, C).is_err());
        assert!(
            crate::candle_wal::for_each_migration_recovery(&root, 1_000_000, 10, |_| Ok(()))
                .is_err()
        );
        crate::candle_wal::recover_all(&root).unwrap();
        assert!(!canonical.exists());
        assert!(!crate::candle_wal::wal_path(&root, C).exists());
        let view = owner.try_read_view().unwrap();
        assert!(view
            .legacy_full()
            .unwrap()
            .series
            .iter()
            .find(|s| s.store_ref == C)
            .unwrap()
            .dates
            .is_empty());
        drop(view);
        assert_eq!(
            fs::read(
                bundle_root(&root)
                    .unwrap()
                    .join("restart")
                    .join(crate::candle_csv::sha(C.as_bytes()))
                    .join("canonical.csv")
            )
            .unwrap(),
            bytes
        );
        // Completed reset must never delete a later KIS commit or its WAL.
        crate::candle_wal::merge(
            &owner.try_legacy_write().unwrap(),
            &root,
            &canonical,
            kis_rows(&root),
            "W",
            crate::candle_wal::MergeMode::Upsert,
        )
        .unwrap();
        let new_wal = fs::read(crate::candle_wal::wal_path(&root, C)).unwrap();
        reset(&root, "restart", &[C.into()]).unwrap();
        crate::candle_wal::recover_all(&root).unwrap();
        assert_eq!(fs::read(&canonical).unwrap(), bytes);
        assert_eq!(
            fs::read(crate::candle_wal::wal_path(&root, C)).unwrap(),
            new_wal
        );
        cleanup(&root);
    }
}
#[test]
fn u28d_old_queue_and_journal_invalidated_without_budget_or_d_changes() {
    let (_fixture, root, _owner) = fixture();
    let mut progress = UpdateProgress {
        coordinate_checkpoint: true,
        campaign_id: "old".into(),
        kis_calls_used: 40,
        ..Default::default()
    };
    let mut old = UpdateCoordinateState {
        venue: "krx".into(),
        symbol: "005930".into(),
        timeframe: "W".into(),
        kis_pages: Some(kis_pages::Journal::new("W", "20260901", "20260930").unwrap()),
        kis_physical_calls: 17,
        ..Default::default()
    };
    old.kis_pages.as_mut().unwrap().cursor.start += 86400; // pre-U28 partial-bucket journal
    progress.coordinates.insert("old-w".into(), old.clone());
    let tasks = vec![UpdateTask {
        venue: "krx".into(),
        code: "005930".into(),
        period: "W".into(),
        key: "krx:005930:W".into(),
        catch_up: None,
    }];
    progress.frozen_work_ref = crate::candle_due::freeze_work(&root, &tasks).unwrap();
    let journal = store_dir(&root)
        .join("update-coordinates")
        .join(crate::candle_csv::sha(b"old"))
        .join("old.json");
    crate::backfill_util::write_atomic(
        &journal,
        &serde_json::json!({
            "revision": 3, "id": "old-w", "state": old, "task_key": "krx:005930:W", "failure": null,
            "alerts": {}, "fallback_counts": {}, "stopped_because": "", "updated_at": ""
        })
        .to_string(),
    )
    .unwrap();
    let d = UpdateCoordinateState {
        timeframe: "D".into(),
        kis_physical_calls: 23,
        ..Default::default()
    };
    progress.coordinates.insert("other-d".into(), d.clone());
    crate::backfill_util::write_atomic(
        &update_progress_path(&root),
        &serde_json::to_string(&progress).unwrap(),
    )
    .unwrap();
    let service = crate::candle_ingestion::CandleIngestionService::open(&root).unwrap();
    let key = crate::data_integrity_ledger::wal_ingestion_key(&root, C).unwrap();
    crate::collection_targets::test_admit(&root, &["005930"], &[]);
    service.register(key, "consumer_store_miss").unwrap();
    let requests_path = Path::new(&root).join("candle-ingestion/requests.json");
    let mut queued: serde_json::Value =
        serde_json::from_slice(&fs::read(&requests_path).unwrap()).unwrap();
    queued["requests"][0]["checkpoint"]["cursor"] = "old-partial-window".into();
    queued["requests"][0]["attempt"] = 9.into();
    let id = queued["requests"][0]["request_id"].as_str().unwrap();
    let staging = Path::new(&root)
        .join("candle-ingestion/staging")
        .join(format!("{id}.csv"));
    crate::backfill_util::write_atomic(&staging, "old LS staging").unwrap();
    crate::backfill_util::write_atomic(&requests_path, &queued.to_string()).unwrap();
    reset(&root, "state", &[C.into()]).unwrap();
    let after = parallel_update::load(&root).unwrap();
    assert!(after.coordinates["old-w"].kis_pages.is_none());
    assert_eq!(after.coordinate_revision, 3);
    assert!(!staging.exists());
    assert!(
        crate::candle_due::thaw_work::<Vec<UpdateTask>>(&root, &after.frozen_work_ref)
            .unwrap()
            .is_empty()
    );
    assert_eq!(after.coordinates["old-w"].kis_physical_calls, 17);
    assert_eq!(after.kis_calls_used, 40);
    assert_eq!(
        serde_json::to_value(&after.coordinates["other-d"]).unwrap(),
        serde_json::to_value(d).unwrap()
    );
    let reopened = crate::candle_ingestion::CandleIngestionService::open(&root).unwrap();
    let requests = reopened.snapshot();
    assert_eq!(
        requests[0].state,
        crate::candle_ingestion::RequestState::Failed
    );
    assert!(!requests[0].error.as_ref().unwrap().resumable);
    assert!(requests[0].checkpoint.cursor.is_empty());
    assert_eq!(requests[0].attempt, 9);
    let (new_id, _) = reopened
        .register(requests[0].key.clone(), "consumer_store_miss")
        .unwrap();
    assert_ne!(new_id, requests[0].request_id);
    cleanup(&root);
}

#[test]
fn u28d_f1_bundle_uses_reimport_volume_and_shared_state_once() {
    let (_fixture, root, _owner) = fixture();
    let canonical_root = fs::canonicalize(&root).unwrap();
    let volume = canonical_root.with_file_name(format!(
        "{}-kis-reimport", canonical_root.file_name().unwrap().to_str().unwrap()
    ));
    assert_eq!(bundle_root(&root).unwrap(), volume.join("period-reset"));
    assert!(!bundle_root(&root).unwrap().starts_with(canonical_root.join("candle-store")));
    let compose = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../docker-compose.yml"));
    assert!(compose.contains("DATA_ROOT: /app/data"));
    assert!(compose.contains("${KIS_REIMPORT_DATA_DIR:-./data/kis-reimport}:/app/data-kis-reimport"));
    let update = serde_json::to_string(&UpdateProgress::default()).unwrap();
    let backfill = serde_json::to_string(&BackfillProgress::default()).unwrap();
    let requests = "{\"schema_version\":3,\"requests\":[]}";
    let requests_path = Path::new(&root).join("candle-ingestion/requests.json");
    for (path, body) in [(update_progress_path(&root), update.as_str()),
        (progress_path(&root), backfill.as_str()), (requests_path, requests)] {
        crate::backfill_util::write_atomic(&path, body).unwrap();
    }
    let other = "candle-store/krx/W/000660.csv";
    reset(&root, "shared", &[C.into(), other.into()]).unwrap();
    let run = bundle_root(&root).unwrap().join("shared");
    let saved = fs::read(run.join("shared.json")).unwrap();
    let files: BTreeMap<String, String> = serde_json::from_slice(&saved).unwrap();
    assert_eq!(files.len(), 4);
    assert_eq!(files["update.json"], update);
    assert_eq!(files["backfill.json"], backfill);
    assert_eq!(files["requests.json"], requests);
    for c in [C, other] {
        let dir = run.join(crate::candle_csv::sha(c.as_bytes()));
        for name in files.keys() { assert!(!dir.join(name).exists()); }
    }
    crate::backfill_util::write_atomic(&update_progress_path(&root), "{}").unwrap();
    reset(&root, "shared", &[C.into(), other.into()]).unwrap();
    assert_eq!(fs::read(run.join("shared.json")).unwrap(), saved);
    cleanup(&root);
    assert!(!volume.exists());
}

#[test]
fn u28d_f1_copy_hash_mismatch_preserves_original() {
    let (_fixture, root, _owner) = fixture();
    let path = Path::new(&root).join(C);
    let original = fs::read(&path).unwrap();
    let tmp = bundle_root(&root).unwrap().join("hash")
        .join(crate::candle_csv::sha(C.as_bytes())).join("canonical.copying");
    let error = reset_steps(&root, "hash", &[C.into()], |s| {
        if s == "after_copy" && tmp.exists() { fs::write(&tmp, b"torn copy")?; }
        Ok(())
    }).unwrap_err();
    assert!(error.to_string().contains("reset copy hash mismatch"), "{error}");
    assert_eq!(fs::read(path).unwrap(), original);
    assert_eq!(read_reset(&root, C).unwrap().unwrap().stage, Stage::Intent);
    cleanup(&root);
}

#[test]
fn u28d_f1_copied_conflict_preserves_new_canonical() {
    let (_fixture, root, _owner) = fixture();
    let path = Path::new(&root).join(C);
    assert!(reset_steps(&root, "conflict", &[C.into()], |s| {
        anyhow::ensure!(s != "before_delete", "injected before_delete");
        Ok(())
    }).is_err());
    assert_eq!(read_reset(&root, C).unwrap().unwrap().stage, Stage::Copied);
    fs::write(&path, b"new canonical must survive").unwrap();
    let error = reset(&root, "conflict", &[C.into()]).unwrap_err();
    assert!(error.to_string().contains("reset canonical conflict"), "{error}");
    assert_eq!(fs::read(path).unwrap(), b"new canonical must survive");
    assert_eq!(read_reset(&root, C).unwrap().unwrap().stage, Stage::Copied);
    cleanup(&root);
}

#[test]
fn u28d_f1_unsettled_reset_only_skips_its_coordinate() {
    // Opus B2 experiment: a failed projection must not abort the whole plan.
    let (_fixture, root, _owner) = fixture();
    let now = DateTime::parse_from_rfc3339("2026-09-28T12:00:00Z").unwrap().with_timezone(&Utc);
    let mk = |code: &str| UpdateTask { venue: "krx".into(), code: code.into(),
        period: "W".into(), key: format!("krx:{code}:W"), catch_up: None };
    let mut both = vec![mk("000660"), mk("005930")];
    period_completion::plan(&root, &mut both, now.date_naive(), now).unwrap();
    let healthy = both[0].catch_up.as_ref().unwrap().clone();
    assert!(both[1].catch_up.is_some());
    assert!(reset_steps(&root, "stuck", &[C.into()], |s| {
        anyhow::ensure!(s != "projection", "injected projection");
        Ok(())
    }).is_err());
    // Reuse the tasks to also prove a stale plan for the blocked coordinate clears.
    period_completion::plan(&root, &mut both, now.date_naive(), now).unwrap();
    assert!(both[1].catch_up.is_none());
    let after = both[0].catch_up.as_ref().unwrap();
    assert_eq!(after.start, healthy.start);
    assert_eq!(after.allowed, healthy.allowed);
    assert!(check_ready(&root, C).is_err());
    cleanup(&root);
}

/// Explicit reset accepts an existing coordinate independently of automatic selection.
#[test]
fn c3_explicit_reset_accepts_non_target_coordinate() {
    let (_fixture, root, _owner) = fixture();
    operator::ensure_recollection_supported(&root, C).unwrap();
    crate::collection_targets::set_mode(
        &root,
        crate::collection_targets::Market::Kr,
        crate::collection_targets::Mode::List,
        |_| Ok(()),
    )
    .unwrap();
    operator::ensure_recollection_supported(&root, C).unwrap();
    assert!(Path::new(&root).join(C).exists(), "원본 보존");
    cleanup(&root);
}

#[test]
fn c4_retirement_interrupted_delete_settles_before_wal_replay_keeps_identity() {
    let (_fixture, root, owner) = fixture();
    let before=owner.try_read_view().unwrap().legacy_full().unwrap();
    let identity=before.series.iter().find(|s|s.store_ref==C).unwrap().symbol.clone();
    let maintenance=collection_gate::maintenance(&root).unwrap();
    let result=maintenance.sync_scope(|| retire_steps(&root,"trash-interrupt",&[C.into()],None,|step| {
        anyhow::ensure!(step!="after_delete","injected retirement interruption"); Ok(())
    }));
    assert!(result.is_err()); assert!(!Path::new(&root).join(C).exists()); drop(maintenance);
    crate::candle_wal::recover_all(&root).unwrap();
    assert!(!Path::new(&root).join(C).exists()); assert!(!crate::candle_wal::wal_path(&root,C).exists());
    let after=owner.try_read_view().unwrap().legacy_full().unwrap();
    let retained=after.series.iter().find(|s|s.store_ref==C).unwrap();
    assert_eq!(retained.symbol,identity); assert!(retained.dates.is_empty());
    assert!(read_reset(&root,C).unwrap().unwrap().retirement);
    assert!(!receiving(&root,C).unwrap());
    cleanup(&root);
}

#[test]
fn c4_f1_startup_recovers_prior_reset_before_trash_settlement() {
    let (_fixture, root, _owner) = fixture();
    save(&root, &Reset { execution_id:"prior-u30".into(), coordinate:C.into(),
        old_sha:hash(&Path::new(&root).join(C)).unwrap(),
        wal_sha:hash(&crate::candle_wal::wal_path(&root,C)).unwrap(),
        stage:Stage::Intent, receiving:true, retirement:false }).unwrap();
    let trash = Path::new(&root).join("shared/candle-trash/kr-005930.json");
    fs::create_dir_all(trash.parent().unwrap()).unwrap();
    fs::write(&trash, serde_json::json!({"id":"trash-startup","market":"kr","symbol":"005930",
        "coordinates":[C],"deleted_at":"2026-10-01T00:00:00Z","expires_at":"2026-10-08T00:00:00Z",
        "state":"deleting","retired_at":"2026-10-09T00:00:00Z"}).to_string()).unwrap();
    // Automatic pause cannot prevent recovery of an explicit durable deletion.
    collection_gate::control(&root,"drain").unwrap();
    crate::candle_wal::recover_all(&root).unwrap();
    assert_eq!(read_reset(&root,C).unwrap().unwrap().stage, Stage::Settled);
    assert!(collection_gate::paused(&root));
    crate::candle_wal::recover_all(&root).unwrap();
    assert_eq!(read_reset(&root,C).unwrap().unwrap().execution_id,"trash-startup");
    assert_eq!(serde_json::from_slice::<Value>(&fs::read(trash).unwrap()).unwrap()["state"],"deleted");
    assert!(!Path::new(&root).join(C).exists());
    cleanup(&root);
}

#[test]
fn bt150_receiving_completion_clears_kr_basis_on_progress_and_providergap_settlement() {
    let (_fixture, root, _owner) = fixture();
    let state = |class: &str| UpdateCoordinateState {
        market: "kr".into(),
        venue: "krx".into(),
        symbol: "005930".into(),
        timeframe: "W".into(),
        bucket_id: "2026-W38".into(),
        basis_change: Some(crate::basis_change::BasisChange {
            detected_at: "2026-09-18T01:00:00Z".into(),
            reference_bucket: Some("2026-09-18".into()),
            ratio: Some(0.5),
            issue_kind: Some("basis_other".into()),
        }),
        last_error_class: class.into(),
        last_error: "basis_mismatch".into(),
        coverage_state: UpdateCoverageState::MissingRetryable,
        execution_state: UpdateExecutionState::Settled,
        resolved_at: None,
        was_isolated: true,
        ..Default::default()
    };
    let task = UpdateTask {
        venue: "krx".into(),
        code: "005930".into(),
        period: "W".into(),
        key: "krx:005930:W".into(),
        catch_up: None,
    };
    let mut progress = UpdateProgress {
        campaign_id: "campaign".into(),
        target_date: "2026-09-18".into(),
        ..Default::default()
    };
    let id = crate::candle_store::coordinate_id(&progress, &task);
    progress.coordinates.insert(id.clone(), state("period_reset_receiving"));
    progress.basis_markers.insert(
        crate::candle_store::basis_marker_key("krx", "005930", "W"),
        state("basis_mismatch"),
    );
    save_update_progress(&root, &progress).unwrap();
    save(
        &root,
        &Reset {
            execution_id: "bt150-receiving".into(),
            coordinate: C.into(),
            old_sha: Some("old".into()),
            wal_sha: None,
            stage: Stage::Settled,
            receiving: true,
            retirement: false,
        },
    )
    .unwrap();
    assert!(receiving(&root, C).unwrap());
    assert!(crate::basis_change::active(&progress.coordinates[&id]));

    // KIS worker path: complete cursor with an unhandled ProviderGap returns
    // incomplete coverage, so resolution must clear the receiving marker before
    // that early return (and must not depend on settle_task's complete branch).
    finish_receiving_progress(&root, C, &mut progress).unwrap();
    assert!(!receiving(&root, C).unwrap());
    let cleared = &progress.coordinates[&id];
    assert!(cleared.basis_change.is_none());
    assert!(cleared.last_error_class.is_empty());
    assert!(progress.basis_markers.is_empty());
    crate::candle_store::settle_task(
        &mut progress,
        &task,
        UpdateCoverageState::ProviderGapUnhandled,
        "kis",
        &[],
        "2026-09-18T02:00:00Z",
    );
    let settled = &progress.coordinates[&id];
    assert!(!settled.coverage_state.is_complete());
    assert!(settled.basis_change.is_none());
    assert!(settled.last_error_class.is_empty());
    assert!(progress.basis_markers.is_empty());
    save_update_progress(&root, &progress).unwrap();
    assert!(crate::basis_change::load_active_changes(&root).is_empty());

    // Disk helper used by the manual receive path also clears receiving rows.
    progress.coordinates.insert(id.clone(), state("period_reset_receiving"));
    progress
        .basis_markers
        .insert(crate::candle_store::basis_marker_key("krx", "005930", "W"), state("basis_mismatch"));
    save_update_progress(&root, &progress).unwrap();
    save(
        &root,
        &Reset {
            execution_id: "bt150-receiving-disk".into(),
            coordinate: C.into(),
            old_sha: Some("old".into()),
            wal_sha: None,
            stage: Stage::Settled,
            receiving: true,
            retirement: false,
        },
    )
    .unwrap();
    finish_receiving(&root, C).unwrap();
    assert!(!receiving(&root, C).unwrap());
    let disk = crate::candle_store::parallel_update::load(&root).unwrap();
    assert!(disk.coordinates[&id].basis_change.is_none());
    assert!(disk.coordinates[&id].last_error_class.is_empty());
    assert!(disk.basis_markers.is_empty());
    cleanup(&root);
}
