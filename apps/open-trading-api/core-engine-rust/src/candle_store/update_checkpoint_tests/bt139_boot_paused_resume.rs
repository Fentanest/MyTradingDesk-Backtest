//! BT #139: a restart that boots collectors-paused leaves `running=true` daily-update
//! and backfill checkpoints; `collectors/resume` must continue them (an expired
//! campaign is handed to the next fire), and `same_day_merge` never persists a
//! denominator-inconsistent intermediate checkpoint.
use super::*;
use std::sync::atomic::AtomicUsize;
use std::time::Duration as StdDuration;

fn fire() -> NaiveDate {
    fixture_now().with_timezone(&crate::util::kst_offset()).date_naive()
}
fn kst(hour: u32, minute: u32) -> chrono::NaiveDateTime {
    fire().and_hms_opt(hour, minute, 0).unwrap()
}
async fn update_released() {
    tokio::time::timeout(StdDuration::from_secs(30), async {
        while update_is_running() {
            tokio::time::sleep(StdDuration::from_millis(5)).await;
        }
    })
    .await
    .expect("update gate released");
}

/// (denominator count, total, coordinates, observability availability, reason).
type Seen = (usize, usize, usize, String, String);

#[derive(Clone, Default)]
struct Px {
    prepares: Arc<AtomicUsize>,
    /// Disk state read at each prepare_halt.
    seen: Arc<Mutex<Vec<Seen>>>,
    root: String,
}
impl UpdateExecutor for Px {
    fn fork(&self) -> Option<Self> {
        Some(self.clone())
    }
    fn fixture_keys(&self) -> usize {
        1
    }
    fn target_row_stored(&self, _: &str, _: &UpdateTask, _: &str) -> bool {
        true
    }
    fn prepare_halt<'a>(
        &'a mut self,
        date: &'a str,
    ) -> Pin<Box<dyn Future<Output = Option<halt::Snapshot>> + Send + 'a>> {
        self.prepares.fetch_add(1, Ordering::SeqCst);
        let disk = parallel_update::load(&self.root).unwrap();
        let summary = crate::ingestion_observability::campaign_summary_for_test(&self.root, "kr_incremental");
        self.seen.lock().unwrap().push((
            disk.denominator.as_ref().map(|d| d.coordinates_count).unwrap_or(usize::MAX),
            disk.total,
            disk.coordinates.len(),
            summary["availability"].as_str().unwrap_or_default().to_string(),
            summary["reason"].as_str().unwrap_or_default().to_string(),
        ));
        let date = date.to_string();
        Box::pin(async move {
            Some(
                serde_json::from_value(serde_json::json!({"source":"kis","reason":"fixture","date":date,
                    "complete":true,"proof_ids":["bt139"],"entries":{}}))
                .unwrap(),
            )
        })
    }
    fn execute<'a>(
        &'a mut self,
        task: &'a UpdateTask,
        _: UpdateProvider,
        _: &'a str,
    ) -> Pin<
        Box<
            dyn Future<Output = std::result::Result<UpdateProviderSuccess, UpdateAttemptError>>
                + Send
                + 'a,
        >,
    > {
        Box::pin(async move {
            Ok(UpdateProviderSuccess::Complete { rows: 1, proof_ids: vec![task.code.clone()] })
        })
    }
}

/// A same-day crashed (`running=true`) KRX daily-update checkpoint on disk.
async fn crashed_today(root: &str) -> UpdateProgress {
    write_master(root, &["000001"]);
    let mut e = Px { root: root.into(), ..Default::default() };
    let mut p = run_update_with_executor(
        root, vec!["krx".into()], vec!["D".into()], 0, fixture_now(), fixture_timing(), &mut e,
    )
    .await
    .unwrap();
    // New-start path: the halt refresh saved an intermediate checkpoint that the
    // ingestion consumers must already accept.
    let (.., availability, reason) = e.seen.lock().unwrap()[0].clone();
    assert_eq!(availability, "available", "reason: {reason}");
    assert_ne!(reason, "inconsistent_checkpoint");
    p.running = true;
    p.stopped_because.clear();
    save_update_progress(root, &p).unwrap();
    p
}

#[tokio::test]
async fn bt139_resumer_continues_boot_paused_running_update_after_collectors_resume() {
    let _serial = crate::test_update_gate::kr().await;
    let root_dir = temp_data_root("bt139-update");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    let state = fixture_engine(&root, None);
    let crashed = crashed_today(&root).await;
    collection_gate::control(&root, "drain").unwrap();
    assert!(!resume_interrupted_update_if_due_at(&state, kst(21, 0)), "paused: nothing starts");
    assert!(parallel_update::load(&root).unwrap().running, "paused: checkpoint untouched");

    collection_gate::control(&root, "resume").unwrap();
    assert!(resume_interrupted_update_if_due_at(&state, kst(21, 0)), "resume continues the campaign");
    update_released().await;
    let after = parallel_update::load(&root).unwrap();
    assert_eq!(after.campaign_id, crashed.campaign_id, "same campaign, not a fresh one");
    assert!(!after.running, "the continued run ended: {}", after.stopped_because);
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn bt139_resumer_task_wakes_immediately_on_collectors_resume() {
    let _serial = crate::test_update_gate::kr().await;
    let root_dir = temp_data_root("bt139-wake");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    let state = fixture_engine(&root, None);
    let crashed = crashed_today(&root).await;
    collection_gate::control(&root, "drain").unwrap();
    spawn_paused_backfill_resumer_with_clock(state.clone(), || kst(21, 0));
    // Several event-loop turns while paused: nothing may start.
    for _ in 0..20 {
        tokio::time::sleep(StdDuration::from_millis(10)).await;
    }
    assert!(!update_is_running());
    assert!(parallel_update::load(&root).unwrap().running, "paused: checkpoint kept");

    // Far below PAUSED_BACKFILL_POLL_SECS: only the `changed` notification can wake it.
    collection_gate::control(&root, "resume").unwrap();
    let began = std::time::Instant::now();
    tokio::time::timeout(StdDuration::from_secs(5), async {
        loop {
            let p = parallel_update::load(&root).unwrap();
            if !p.running && !update_is_running() {
                return p;
            }
            tokio::time::sleep(StdDuration::from_millis(5)).await;
        }
    })
    .await
    .map(|p| assert_eq!(p.campaign_id, crashed.campaign_id))
    .expect("the resumer woke on resume and finished the same campaign");
    assert!(began.elapsed() < StdDuration::from_secs(PAUSED_BACKFILL_POLL_SECS));
    collection_gate::begin_shutdown(&root);
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn bt165_resumers_resume_after_auto_maintenance_request_release() {
    let _serial = crate::test_update_gate::kr().await;
    let root_dir = temp_data_root("bt165-auto-resume");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    write_master(&root, &["000001"]);
    let state = fixture_engine(&root, None);
    let crashed = crashed_today(&root).await;
    let mut request = collection_gate::request_auto_maintenance(
        &root,
        "2026-12-16T03:00:00Z".into(),
        "auto_basis_reimport",
        1,
    )
    .unwrap();
    assert!(!resume_interrupted_update_if_due_at(&state, kst(21, 0)), "pending: nothing starts");
    assert!(parallel_update::load(&root).unwrap().running, "pending: checkpoint untouched");
    spawn_paused_backfill_resumer_with_clock(state.clone(), || kst(21, 0));
    tokio::time::sleep(StdDuration::from_millis(30)).await;
    assert!(!update_is_running());
    // applying까지 automatic_collection_paused가 유지되어 내부 Writer::drop의
    // changed 알림에도 resumer가 플래그를 소진하지 않아야 한다.
    let maintenance = request
        .try_acquire()
        .unwrap()
        .expect("drained auto request transitions to maintenance");
    maintenance.sync_scope(|| {
        let _writer = collection_gate::writer(&root).unwrap();
    });
    tokio::time::sleep(StdDuration::from_millis(30)).await;
    assert!(!update_is_running(), "applying: resumer must remain paused");
    drop(maintenance);
    tokio::time::timeout(StdDuration::from_secs(5), async {
        loop {
            let p = parallel_update::load(&root).unwrap();
            if !p.running && !update_is_running() {
                break;
            }
            tokio::time::sleep(StdDuration::from_millis(5)).await;
        }
    })
    .await
    .expect("maintenance release wakes the daily-update resumer immediately");
    assert_eq!(parallel_update::load(&root).unwrap().campaign_id, crashed.campaign_id);
    collection_gate::begin_shutdown(&root);
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn bt165_backfill_resumer_waits_during_auto_maintenance_request_and_resumes() {
    let _serial = crate::test_update_gate::kr().await;
    let root_dir = temp_data_root("bt165-auto-resume-backfill");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    write_master(&root, &["000001"]);
    let state = fixture_engine(&root, None);
    save_progress(&root, &BackfillProgress {
        running: true,
        paused_resume_pending: false,
        venues: vec!["krx".into()],
        periods: vec!["D".into()],
        started_at: "2026-09-04T00:00:00Z".into(),
        ..Default::default()
    });
    let mut request = collection_gate::request_auto_maintenance(
        &root,
        "2026-12-16T03:00:00Z".into(),
        "auto_basis_reimport",
        1,
    )
    .unwrap();
    assert!(!resume_paused_backfill_if_due(&state), "pending: the watcher waits");
    spawn_paused_backfill_resumer_with_clock(state.clone(), || kst(21, 0));
    tokio::time::sleep(StdDuration::from_millis(30)).await;
    assert!(!is_running(), "pending: no backfill worker starts");
    let maintenance = request
        .try_acquire()
        .unwrap()
        .expect("drained auto request transitions to maintenance");
    maintenance.sync_scope(|| {
        let _writer = collection_gate::writer(&root).unwrap();
    });
    tokio::time::sleep(StdDuration::from_millis(30)).await;
    assert!(!is_running(), "applying: backfill resumer must remain paused");
    drop(maintenance);
    tokio::time::timeout(StdDuration::from_secs(5), async {
        loop {
            if !is_running() && !current_progress(&root).running {
                break;
            }
            tokio::time::sleep(StdDuration::from_millis(10)).await;
        }
    })
    .await
    .expect("maintenance release wakes the backfill resumer");
    assert!(!current_progress(&root).running);
    collection_gate::begin_shutdown(&root);
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn bt139_resumer_does_not_reload_update_checkpoint_on_collection_events() {
    let _serial = crate::test_update_gate::kr().await;
    let root_dir = temp_data_root("bt139-noreload");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    let state = fixture_engine(&root, None);
    let crashed = crashed_today(&root).await;
    // A finished checkpoint, collectors running.
    let mut done = crashed.clone();
    done.running = false;
    done.stopped_because = "settled_coverage_complete".into();
    save_update_progress(&root, &done).unwrap();
    let loads = &BT139_INTERRUPTED_UPDATE_LOADS;
    let before = loads.load(Ordering::SeqCst);
    spawn_paused_backfill_resumer_with_clock(state.clone(), || kst(21, 0));
    let after_boot = tokio::time::timeout(StdDuration::from_secs(5), async {
        loop {
            let n = loads.load(Ordering::SeqCst);
            if n > before {
                return n;
            }
            tokio::time::sleep(StdDuration::from_millis(5)).await;
        }
    })
    .await
    .expect("the boot check ran");
    assert_eq!(after_boot, before + 1);

    // Ordinary collection events wake the loop but must not re-read the checkpoint.
    let changed = collection_gate::changed(&root);
    for _ in 0..10 {
        changed.notify_waiters();
        tokio::task::yield_now().await;
        tokio::time::sleep(StdDuration::from_millis(5)).await;
    }
    assert_eq!(loads.load(Ordering::SeqCst), after_boot, "no reload on collection events");

    // A pause -> resume transition checks once and continues the interrupted run.
    collection_gate::control(&root, "drain").unwrap();
    changed.notify_waiters();
    tokio::time::sleep(StdDuration::from_millis(50)).await;
    save_update_progress(&root, &crashed).unwrap();
    collection_gate::control(&root, "resume").unwrap();
    let after = tokio::time::timeout(StdDuration::from_secs(5), async {
        loop {
            let p = parallel_update::load(&root).unwrap();
            if !p.running && !update_is_running() && loads.load(Ordering::SeqCst) > after_boot {
                return p;
            }
            tokio::time::sleep(StdDuration::from_millis(5)).await;
        }
    })
    .await
    .expect("resume continued the interrupted run");
    assert_eq!(after.campaign_id, crashed.campaign_id);
    assert_eq!(loads.load(Ordering::SeqCst), after_boot + 1);
    collection_gate::begin_shutdown(&root);
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn bt139_expired_supersede_skips_when_update_is_already_running() {
    let _serial = crate::test_update_gate::kr().await;
    let root_dir = temp_data_root("bt139-cas");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    let crashed = crashed_today(&root).await;
    let later = (fire() + Duration::days(1)).and_hms_opt(20, 11, 0).unwrap();
    // A scheduled fire / manual run holds the gate.
    assert!(UPDATE_RUNNING.compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst).is_ok());
    {
        let _held = crate::backfill_util::AtomicFlagGuard::new(&UPDATE_RUNNING);
        assert!(prepare_interrupted_update_resume(&root, later).is_none());
        let saved = parallel_update::load(&root).unwrap();
        assert!(saved.running, "the running campaign's checkpoint is untouched");
        assert_eq!(saved.stopped_because, "");
        assert_eq!(saved.campaign_id, crashed.campaign_id);
        assert!(update_is_running(), "the helper must not release a gate it did not take");
    }
    // Free gate: the expired checkpoint is handed to the next fire.
    assert!(prepare_interrupted_update_resume(&root, later).is_none());
    assert_eq!(parallel_update::load(&root).unwrap().stopped_because, "superseded:next_scheduled_fire");
    assert!(!update_is_running(), "the helper releases the gate it took");
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn bt139_running_backfill_immediate_error_does_not_spin_resumer() {
    let _serial = crate::test_update_gate::kr().await;
    let root_dir = temp_data_root("bt139-spin");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    let state = fixture_engine(&root, None);
    // No master/targets: the run fails at once and leaves `running` set.
    save_progress(&root, &BackfillProgress {
        running: true,
        paused_resume_pending: false,
        venues: vec!["krx".into()],
        periods: vec!["D".into()],
        started_at: "2026-09-04T00:00:00Z".into(),
        ..Default::default()
    });
    let spawns = &BT139_BACKFILL_RESUME_SPAWNS;
    let before = spawns.load(Ordering::SeqCst);
    spawn_paused_backfill_resumer_with_clock(state.clone(), || kst(21, 0));
    let idle = || async {
        tokio::time::timeout(StdDuration::from_secs(5), async {
            while is_running() {
                tokio::time::sleep(StdDuration::from_millis(5)).await;
            }
        })
        .await
        .expect("the failed backfill ended");
    };
    tokio::time::timeout(StdDuration::from_secs(5), async {
        while spawns.load(Ordering::SeqCst) == before {
            tokio::time::sleep(StdDuration::from_millis(5)).await;
        }
    })
    .await
    .expect("the boot attempt ran");
    idle().await;
    assert_eq!(spawns.load(Ordering::SeqCst), before + 1);

    let changed = collection_gate::changed(&root);
    for _ in 0..10 {
        changed.notify_waiters();
        tokio::task::yield_now().await;
        tokio::time::sleep(StdDuration::from_millis(5)).await;
    }
    tokio::time::sleep(StdDuration::from_millis(50)).await;
    assert_eq!(spawns.load(Ordering::SeqCst), before + 1, "no self-sustained respawn");

    collection_gate::control(&root, "drain").unwrap();
    changed.notify_waiters();
    tokio::time::sleep(StdDuration::from_millis(50)).await;
    collection_gate::control(&root, "resume").unwrap();
    tokio::time::timeout(StdDuration::from_secs(5), async {
        while spawns.load(Ordering::SeqCst) < before + 2 {
            tokio::time::sleep(StdDuration::from_millis(5)).await;
        }
    })
    .await
    .expect("one attempt after the pause -> resume transition");
    idle().await;
    tokio::time::sleep(StdDuration::from_millis(50)).await;
    assert_eq!(spawns.load(Ordering::SeqCst), before + 2);
    collection_gate::begin_shutdown(&root);
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn bt139_resumer_supersedes_expired_running_update_instead_of_resuming() {
    let _serial = crate::test_update_gate::kr().await;
    let root_dir = temp_data_root("bt139-expired");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    let state = fixture_engine(&root, None);
    crashed_today(&root).await;
    collection_gate::control(&root, "drain").unwrap();
    collection_gate::control(&root, "resume").unwrap();
    // The next scheduled fire (tomorrow 20:10) passed while paused.
    let later = (fire() + Duration::days(1)).and_hms_opt(20, 11, 0).unwrap();
    assert!(!resume_interrupted_update_if_due_at(&state, later));
    assert!(!update_is_running());
    let saved = parallel_update::load(&root).unwrap();
    assert!(!saved.running);
    assert_eq!(saved.stopped_because, "superseded:next_scheduled_fire");
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn bt139_resumer_continues_boot_paused_running_backfill_after_collectors_resume() {
    let _serial = crate::test_update_gate::kr().await;
    let root_dir = temp_data_root("bt139-backfill");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    write_master(&root, &["000001"]);
    let state = fixture_engine(&root, None);
    // Booted paused: the checkpoint says running, no pause-resume marker, no worker.
    save_progress(&root, &BackfillProgress {
        running: true,
        paused_resume_pending: false,
        venues: vec!["krx".into()],
        periods: vec!["D".into()],
        started_at: "2026-09-04T00:00:00Z".into(),
        ..Default::default()
    });
    collection_gate::control(&root, "drain").unwrap();
    assert!(!resume_paused_backfill_if_due(&state), "paused: the watcher waits");
    collection_gate::control(&root, "resume").unwrap();
    assert!(resume_paused_backfill_if_due(&state), "resume continues the running checkpoint");
    for _ in 0..3000 {
        if !is_running() {
            break;
        }
        tokio::time::sleep(StdDuration::from_millis(10)).await;
    }
    assert!(!is_running());
    assert!(!current_progress(&root).running, "the continued backfill ended");
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn bt141_paused_resume_pending_immediate_failure_does_not_spin_and_exposes_reason() {
    let _serial = crate::test_update_gate::kr().await;
    let spawns = &BT139_BACKFILL_RESUME_SPAWNS;
    let idle = || async {
        tokio::time::timeout(StdDuration::from_secs(5), async {
            while is_running() {
                tokio::time::sleep(StdDuration::from_millis(5)).await;
            }
        })
        .await
        .expect("the failed backfill ended");
    };

    // Case A: load_target_symbols fails at startup (no master/targets).
    let root_dir = temp_data_root("bt141-spin-load");
    let root = root_dir.as_str().to_owned();
    // One short page instead of ~168 (BT #143): the resumed backfill must not depend on
    // walking to FLOOR_DATE within the 30 s wait.
    let _floor = TestBackfillFloorGuard::set(
        &root,
        (crate::util::today_kst_date() - Duration::days(60)).format("%Y%m%d").to_string(),
    );
    let _owner = crate::series_ledger_store::test_owner(&root);
    crate::provider_bad_rows::tests::initialize(&root);
    let mut bar_day = crate::util::today_kst_date() - Duration::days(45);
    while bar_day.weekday().number_from_monday() > 5 {
        bar_day -= Duration::days(1);
    }
    let gateway = kis_gateway(vec![bar_day.format("%Y%m%d").to_string()]).await;
    let state = fixture_engine_with_gateway(&root, None, &gateway.url);
    save_progress(&root, &BackfillProgress {
        running: false,
        paused_resume_pending: true,
        venues: vec!["krx".into()],
        periods: vec!["D".into()],
        ..Default::default()
    });
    let before = spawns.load(Ordering::SeqCst);
    let changed = collection_gate::changed(&root);
    spawn_paused_backfill_resumer_with_clock(state.clone(), || kst(21, 0));
    tokio::time::timeout(StdDuration::from_secs(5), async {
        while spawns.load(Ordering::SeqCst) == before {
            tokio::time::sleep(StdDuration::from_millis(5)).await;
        }
    })
    .await
    .expect("the boot attempt ran");
    idle().await;
    assert_eq!(spawns.load(Ordering::SeqCst), before + 1);
    for _ in 0..10 {
        changed.notify_waiters();
        tokio::task::yield_now().await;
        tokio::time::sleep(StdDuration::from_millis(5)).await;
    }
    tokio::time::sleep(StdDuration::from_millis(50)).await;
    assert_eq!(spawns.load(Ordering::SeqCst), before + 1, "immediate failure must not respawn");
    let progress = current_progress(&root);
    assert!(progress.paused_resume_pending);
    assert!(!progress.running);
    let reason = progress.last_error.clone().expect("startup failure reason recorded");
    assert!(reason.contains("load_target_symbols:"), "reason: {reason}");
    let axum::Json(status) =
        crate::store_routes::candle_backfill_status(axum::extract::State(state.clone())).await;
    assert_eq!(status["paused_resume_pending"], serde_json::json!(true));
    assert_eq!(status["last_error"], serde_json::json!(reason));

    // One more attempt per explicit pause -> resume transition, then stopped again.
    collection_gate::control(&root, "drain").unwrap();
    changed.notify_waiters();
    tokio::time::sleep(StdDuration::from_millis(50)).await;
    collection_gate::control(&root, "resume").unwrap();
    tokio::time::timeout(StdDuration::from_secs(5), async {
        while spawns.load(Ordering::SeqCst) < before + 2 {
            tokio::time::sleep(StdDuration::from_millis(5)).await;
        }
    })
    .await
    .expect("one attempt after the pause -> resume transition");
    idle().await;
    tokio::time::sleep(StdDuration::from_millis(50)).await;
    assert_eq!(spawns.load(Ordering::SeqCst), before + 2);

    // A valid master lets the same pause -> resume transition finish normally.
    write_master(&root, &["000001"]);
    use_real_writer_ledger(&root);
    collection_gate::control(&root, "drain").unwrap();
    changed.notify_waiters();
    tokio::time::sleep(StdDuration::from_millis(50)).await;
    collection_gate::control(&root, "resume").unwrap();
    tokio::time::timeout(StdDuration::from_secs(30), async {
        loop {
            let p = current_progress(&root);
            if spawns.load(Ordering::SeqCst) >= before + 3
                && !is_running()
                && !p.running
                && !p.paused_resume_pending
            {
                return p;
            }
            tokio::time::sleep(StdDuration::from_millis(10)).await;
        }
    })
    .await
    .map(|p| {
        assert_eq!(p.last_error, None, "successful retry clears the startup failure reason");
    })
    .expect("the resumed backfill completed");
    gateway.server.abort();
    collection_gate::begin_shutdown(&root);
    std::fs::remove_dir_all(root).unwrap();

    // Case B: runtime_write fails (unregistered/owner-less root), still one attempt.
    let root_dir = temp_data_root("bt141-spin-runtime");
    let root = root_dir.as_str().to_owned();
    let state = fixture_engine(&root, None);
    save_progress(&root, &BackfillProgress {
        running: false,
        paused_resume_pending: true,
        venues: vec!["krx".into()],
        periods: vec!["D".into()],
        ..Default::default()
    });
    let before = spawns.load(Ordering::SeqCst);
    let changed = collection_gate::changed(&root);
    spawn_paused_backfill_resumer_with_clock(state.clone(), || kst(21, 0));
    tokio::time::timeout(StdDuration::from_secs(5), async {
        while spawns.load(Ordering::SeqCst) == before {
            tokio::time::sleep(StdDuration::from_millis(5)).await;
        }
    })
    .await
    .expect("the boot attempt ran");
    idle().await;
    for _ in 0..10 {
        changed.notify_waiters();
        tokio::task::yield_now().await;
        tokio::time::sleep(StdDuration::from_millis(5)).await;
    }
    tokio::time::sleep(StdDuration::from_millis(50)).await;
    assert_eq!(spawns.load(Ordering::SeqCst), before + 1, "runtime_write failure must not respawn");
    let progress = current_progress(&root);
    assert!(progress.paused_resume_pending);
    assert!(progress
        .last_error
        .as_deref()
        .is_some_and(|reason| reason.contains("runtime_write:")));
    collection_gate::begin_shutdown(&root);
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn bt139_same_day_merge_persists_consistent_checkpoint_before_halt_refresh_and_recovers_interrupted_halt() {
    let _serial = crate::test_update_gate::kr().await;
    let root_dir = temp_data_root("bt139-merge");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    write_master(&root, &["000001", "000002"]);
    write_nxt_roster(&root, &fire().format("%Y%m%d").to_string(), &["000001"]);
    let mut nxt = Px { root: root.clone(), ..Default::default() };
    let first = run_update_with_executor(
        &root, vec!["nxt".into()], vec!["D".into()], 0, fixture_now(), fixture_timing(), &mut nxt,
    )
    .await
    .unwrap();
    assert_eq!(nxt.prepares.load(Ordering::SeqCst), 0, "no KRX coordinate, no halt refresh");

    let mut krx = Px { root: root.clone(), ..Default::default() };
    let merged = run_update_with_executor(
        &root, vec!["krx".into()], vec!["D".into()], 0, fixture_now() + Duration::minutes(20),
        fixture_timing(), &mut krx,
    )
    .await
    .unwrap();
    assert_eq!(merged.campaign_id, first.campaign_id, "same-day merge");
    assert_eq!(krx.prepares.load(Ordering::SeqCst), 1);
    let (count, total, coords, availability, reason) = krx.seen.lock().unwrap()[0].clone();
    assert!(count == total && total == coords, "denominator {count} total {total} coordinates {coords}");
    assert_eq!(availability, "available", "reason: {reason}");
    assert_ne!(reason, "inconsistent_checkpoint");

    // A halt refresh interrupted after its marker save: the restart observes again.
    let mut p = parallel_update::load(&root).unwrap();
    p.running = true;
    p.stopped_because.clear();
    p.halt = Some(halt::Snapshot {
        date: p.target_date.clone(),
        reason: "initialization_interrupted_unverified".into(),
        ..Default::default()
    });
    save_update_progress(&root, &p).unwrap();
    let mut again = Px { root: root.clone(), ..Default::default() };
    run_update_with_executor(
        &root, vec!["krx".into()], vec!["D".into()], 0, fixture_now() + Duration::minutes(21),
        fixture_timing(), &mut again,
    )
    .await
    .unwrap();
    assert_eq!(again.prepares.load(Ordering::SeqCst), 1, "interrupted halt is observed again");
    std::fs::remove_dir_all(root).unwrap();
}
