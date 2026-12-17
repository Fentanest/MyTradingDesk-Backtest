//! BT #163: follow-ups for backfill startup retry — deduplicate collector
//! admission warnings, notify the resumer after RUNNING clears, and keep the
//! armed retry slot when collector admission refuses at fire time.
use super::*;
use std::time::Duration as StdDuration;

fn fire() -> NaiveDate {
    fixture_now().with_timezone(&crate::util::kst_offset()).date_naive()
}
fn kst(hour: u32, minute: u32) -> chrono::NaiveDateTime {
    fire().and_hms_opt(hour, minute, 0).unwrap()
}

fn next_at_naive(value: &str) -> chrono::NaiveDateTime {
    chrono::DateTime::parse_from_rfc3339(value)
        .expect("retry deadline is RFC3339")
        .with_timezone(&crate::util::kst_offset())
        .naive_local()
}

async fn wait_backfill_idle() {
    tokio::time::timeout(StdDuration::from_secs(60), async {
        while is_running() {
            tokio::time::sleep(StdDuration::from_millis(5)).await;
        }
    })
    .await
    .expect("backfill worker ended");
}

struct ParserHold {
    release: std::sync::mpsc::Sender<()>,
    handle: Option<std::thread::JoinHandle<()>>,
}
impl ParserHold {
    fn new(owner: &Arc<crate::series_ledger_store::StoreHandle>) -> Self {
        let (ready_tx, ready_rx) = std::sync::mpsc::channel();
        let (release_tx, release_rx) = std::sync::mpsc::channel::<()>();
        let owner = owner.clone();
        let handle = std::thread::spawn(move || {
            let _parse = owner.parse.lock().unwrap();
            ready_tx.send(()).unwrap();
            let _ = release_rx.recv_timeout(StdDuration::from_secs(30));
        });
        ready_rx
            .recv_timeout(StdDuration::from_secs(5))
            .expect("parser holder acquired");
        Self { release: release_tx, handle: Some(handle) }
    }
    fn release(mut self) {
        let _ = self.release.send(());
        if let Some(handle) = self.handle.take() {
            handle.join().unwrap();
        }
    }
}
impl Drop for ParserHold {
    fn drop(&mut self) {
        let _ = self.release.send(());
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

struct HoldAfterStartupError;
impl HoldAfterStartupError {
    fn set() -> Self {
        crate::candle_store::BT163_TEST_HOLD_AFTER_STARTUP_ERROR.store(true, Ordering::SeqCst);
        Self
    }
}
impl Drop for HoldAfterStartupError {
    fn drop(&mut self) {
        crate::candle_store::BT163_TEST_HOLD_AFTER_STARTUP_ERROR.store(false, Ordering::SeqCst);
    }
}

#[derive(Clone, Default)]
struct LogCapture(Arc<Mutex<Vec<u8>>>);
impl std::io::Write for LogCapture {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[test]
fn bt163_paused_collector_admission_warn_only_on_state_change() {
    let _serial_runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let capture = LogCapture::default();
    let new_subscriber = || {
        let writer = capture.clone();
        tracing_subscriber::fmt()
            .without_time()
            .with_ansi(false)
            .with_max_level(tracing::Level::WARN)
            .with_writer(move || writer.clone())
            .finish()
    };
    // tracing-core caches callsite interest process-wide; keep a second live
    // dispatch so concurrent tests without a thread-local subscriber cannot
    // leave the shared warn callsite cached as `never`.
    let _interest_keeper = tracing::Dispatch::new(new_subscriber());
    let dispatch = tracing::Dispatch::new(new_subscriber());
    tracing::dispatcher::with_default(&dispatch, || {
        _serial_runtime.block_on(async {
            let _serial = crate::test_update_gate::kr().await;
            wait_backfill_idle().await;
            crate::candle_store::reset_progress_cache_for_tests();
            let root_dir = temp_data_root("bt163-paused-warn");
            let root = root_dir.as_str().to_owned();
            let _owner = crate::series_ledger_store::test_owner(&root);
            let state = fixture_engine(&root, None);
            crate::backfill_util::clear_memory_startup_error(
                &root,
                crate::backfill_util::StartupTask::KrBackfill,
            );
            collection_gate::control(&root, "drain").unwrap();
            let warn_count = || {
                std::str::from_utf8(&capture.0.lock().unwrap())
                    .unwrap()
                    .matches("candle backfill: collector admission deferred")
                    .count()
            };
            for _ in 0..2 {
                assert!(spawn_backfill_external(
                    state.clone(),
                    vec!["krx".into()],
                    vec!["D".into()],
                    0,
                    false,
                ));
                wait_backfill_idle().await;
            }
            assert_eq!(warn_count(), 1, "two identical refusals warn only once");
            crate::backfill_util::clear_memory_startup_error(
                &root,
                crate::backfill_util::StartupTask::KrBackfill,
            );
            assert!(spawn_backfill_external(
                state.clone(),
                vec!["krx".into()],
                vec!["D".into()],
                0,
                false,
            ));
            wait_backfill_idle().await;
            assert_eq!(
                warn_count(),
                2,
                "refusal after clear warns once again"
            );
            collection_gate::control(&root, "resume").unwrap();
            collection_gate::begin_shutdown(&root);
            crate::backfill_util::clear_memory_startup_error(
                &root,
                crate::backfill_util::StartupTask::KrBackfill,
            );
            crate::candle_store::reset_progress_cache_for_tests();
            std::fs::remove_dir_all(root).unwrap();
        });
    });
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn bt163_transient_start_failure_notifies_resumer_after_running_clears() {
    let _serial = crate::test_update_gate::kr().await;
    wait_backfill_idle().await;
    crate::candle_store::reset_progress_cache_for_tests();
    let root_dir = temp_data_root("bt163-multithread-notify");
    let root = root_dir.as_str().to_owned();
    let owner = crate::series_ledger_store::test_owner(&root);
    let state = fixture_engine(&root, None);
    save_progress(
        &root,
        &BackfillProgress {
            running: true,
            paused_resume_pending: false,
            venues: vec!["krx".into()],
            periods: vec!["D".into()],
            total: 1,
            done: 0,
            started_at: "2026-09-04T00:00:00Z".into(),
            ..Default::default()
        },
    );
    let clock = Arc::new(Mutex::new(kst(21, 0)));
    let resumer_clock = clock.clone();
    let _hold = HoldAfterStartupError::set();
    let parser = ParserHold::new(&owner);
    spawn_paused_backfill_resumer_with_clock(state.clone(), move || *resumer_clock.lock().unwrap());

    let scheduled = tokio::time::timeout(StdDuration::from_secs(1), async {
        loop {
            let progress = current_progress(&root);
            if progress.startup_retry_pending
                && progress.startup_retry_attempts == 1
                && progress.startup_retry_next_at.is_some()
            {
                return progress;
            }
            tokio::time::sleep(StdDuration::from_millis(5)).await;
        }
    })
    .await
    .unwrap_or_else(|_| {
        let p = current_progress(&root);
        panic!(
            "resumer did not arm the first retry within 1s: pending={} attempts={} next_at={:?} last_error={:?}",
            p.startup_retry_pending,
            p.startup_retry_attempts,
            p.startup_retry_next_at,
            p.last_error
        )
    });
    let next = next_at_naive(scheduled.startup_retry_next_at.as_deref().unwrap());
    assert_eq!(
        next,
        kst(21, 0) + Duration::seconds(BACKFILL_STARTUP_RETRY_BACKOFF_SECS[0] as i64)
    );
    assert!(scheduled
        .last_error
        .as_deref()
        .is_some_and(|reason| reason.contains("runtime_write:") && reason.contains("GenerationBusy")));

    parser.release();
    collection_gate::begin_shutdown(&root);
    wait_backfill_idle().await;
    crate::candle_store::reset_progress_cache_for_tests();
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn bt163_due_retry_slot_survives_collector_gate_refusal() {
    let _serial = crate::test_update_gate::kr().await;
    wait_backfill_idle().await;
    crate::candle_store::reset_progress_cache_for_tests();
    let root_dir = temp_data_root("bt163-slot-preserved");
    let root = root_dir.as_str().to_owned();
    let owner = crate::series_ledger_store::test_owner(&root);
    let state = fixture_engine(&root, None);
    let due = startup_retry_next_at_string(kst(21, 0), 0);
    save_progress(
        &root,
        &BackfillProgress {
            running: false,
            paused_resume_pending: true,
            venues: vec!["krx".into()],
            periods: vec!["D".into()],
            startup_retry_pending: true,
            startup_retry_attempts: 1,
            startup_retry_next_at: Some(due.clone()),
            last_error: Some("prior-error".into()),
            ..Default::default()
        },
    );
    {
        // Paused is not checked by writer(), only by collector(): this is the
        // exact gap where the old code cleared the slot before spawning.
        collection_gate::control(&root, "drain").unwrap();
        let before = std::fs::read(progress_path(&root)).unwrap();
        let spawns_before = BT144_BACKFILL_STARTUP_RETRY_SPAWNS.load(Ordering::SeqCst);
        let wait = service_backfill_startup_retry(&state, kst(21, 0) + Duration::seconds(5));
        assert!(wait.is_none());
        assert_eq!(
            std::fs::read(progress_path(&root)).unwrap(),
            before,
            "collector refusal must not rewrite the checkpoint"
        );
        let held = load_progress(&root);
        assert!(held.startup_retry_pending);
        assert_eq!(held.startup_retry_attempts, 1);
        assert_eq!(held.startup_retry_next_at.as_deref(), Some(due.as_str()));
        assert_eq!(held.last_error.as_deref(), Some("prior-error"));
        assert_eq!(
            BT144_BACKFILL_STARTUP_RETRY_SPAWNS.load(Ordering::SeqCst),
            spawns_before,
            "refused slot must not spawn"
        );
        assert!(!is_running());
        collection_gate::control(&root, "resume").unwrap();
    }
    let parser = ParserHold::new(&owner);
    let spawns_before = BT144_BACKFILL_STARTUP_RETRY_SPAWNS.load(Ordering::SeqCst);
    let wait = service_backfill_startup_retry(&state, kst(21, 0) + Duration::seconds(5));
    assert!(wait.is_none());
    assert_eq!(
        BT144_BACKFILL_STARTUP_RETRY_SPAWNS.load(Ordering::SeqCst),
        spawns_before + 1,
        "same due slot fires once collector is admitted"
    );
    let firing = current_progress(&root);
    assert_eq!(firing.startup_retry_attempts, 1, "slot did not consume an attempt");
    assert_eq!(firing.startup_retry_next_at, None);
    assert!(
        collection_gate::maintenance(&root).is_err(),
        "collector Writer ownership crosses the spawn gap"
    );
    wait_backfill_idle().await;
    let after = current_progress(&root);
    assert!(after.startup_retry_pending);
    assert_eq!(after.startup_retry_attempts, 1);
    assert!(after
        .last_error
        .as_deref()
        .is_some_and(|reason| reason.contains("runtime_write:") && reason.contains("GenerationBusy")));
    parser.release();
    collection_gate::begin_shutdown(&root);
    crate::candle_store::reset_progress_cache_for_tests();
    std::fs::remove_dir_all(root).unwrap();
}
