//! BT #144: a transient startup failure (GenerationBusy / parser occupied) after
//! collectors resume is retried by the real resumer loop with a bounded
//! deterministic backoff, preserving the checkpoint. Persistent/non-transient
//! failures still stop at once with `last_error` (#141).
use super::*;
use std::time::Duration as StdDuration;

fn fire() -> NaiveDate {
    fixture_now().with_timezone(&crate::util::kst_offset()).date_naive()
}
fn kst(hour: u32, minute: u32) -> chrono::NaiveDateTime {
    fire().and_hms_opt(hour, minute, 0).unwrap()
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

fn next_at_naive(value: &str) -> chrono::NaiveDateTime {
    chrono::DateTime::parse_from_rfc3339(value)
        .expect("retry deadline is RFC3339")
        .with_timezone(&crate::util::kst_offset())
        .naive_local()
}

async fn wait_progress(
    root: &str,
    label: &str,
    mut predicate: impl FnMut(&BackfillProgress) -> bool,
) -> BackfillProgress {
    tokio::time::timeout(StdDuration::from_secs(30), async {
        loop {
            let progress = current_progress(root);
            if predicate(&progress) {
                return progress;
            }
            tokio::time::sleep(StdDuration::from_millis(5)).await;
        }
    })
    .await
    .unwrap_or_else(|_| {
        let p = current_progress(root);
        panic!(
            "timed out waiting for {label}: pending={} attempts={} next_at={:?} last_error={:?}",
            p.startup_retry_pending,
            p.startup_retry_attempts,
            p.startup_retry_next_at,
            p.last_error
        )
    })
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

async fn wait_retry_spawns(at_least: usize) {
    tokio::time::timeout(StdDuration::from_secs(30), async {
        while BT144_BACKFILL_STARTUP_RETRY_SPAWNS.load(Ordering::SeqCst) < at_least {
            tokio::time::sleep(StdDuration::from_millis(5)).await;
        }
    })
    .await
    .expect("startup retry spawned");
}

fn wait_resumer_until(
    clock: &Arc<Mutex<chrono::NaiveDateTime>>,
    at: chrono::NaiveDateTime,
    changed: &Arc<tokio::sync::Notify>,
) {
    *clock.lock().unwrap() = at;
    changed.notify_waiters();
}

fn backoff_secs(attempt: u32) -> i64 {
    BACKFILL_STARTUP_RETRY_BACKOFF_SECS[(attempt - 1) as usize] as i64
}

#[tokio::test]
async fn bt144_transient_generation_busy_retries_and_resumes_checkpoint() {
    let _serial = crate::test_update_gate::kr().await;
    wait_backfill_idle().await;
    let root_dir = temp_data_root("bt144-transient-resume");
    let root = root_dir.as_str().to_owned();
    let owner = crate::series_ledger_store::test_owner(&root);
    let _owner = owner.clone();
    write_master(&root, &["000001", "000002"]);
    use_real_writer_ledger(&root);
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
        total: 2,
        done: 1,
        completed: HashSet::from(["krx:000001:D".to_string()]),
        started_at: "2026-09-04T00:00:00Z".into(),
        ..Default::default()
    });
    let clock = Arc::new(Mutex::new(kst(21, 0)));
    let resumer_clock = clock.clone();
    let retry_spawns = &BT144_BACKFILL_STARTUP_RETRY_SPAWNS;
    let retry_before = retry_spawns.load(Ordering::SeqCst);
    let changed = collection_gate::changed(&root);
    // runtime_write sees the parser mutex held -> GenerationBusy: parser occupied.
    let parser = ParserHold::new(&owner);
    spawn_paused_backfill_resumer_with_clock(state.clone(), move || *resumer_clock.lock().unwrap());

    let first = wait_progress(&root, "first transient failure scheduled", |p| {
        p.startup_retry_pending
            && p.startup_retry_attempts == 1
            && p.startup_retry_next_at.is_some()
            && p.last_error
                .as_deref()
                .is_some_and(|reason| reason.contains("runtime_write:")
                    && reason.contains("GenerationBusy")
                    && reason.contains("parser occupied"))
    })
    .await;
    let first_next = next_at_naive(first.startup_retry_next_at.as_deref().unwrap());
    assert_eq!(first_next, kst(21, 0) + Duration::seconds(backoff_secs(1)));
    let axum::Json(status) =
        crate::store_routes::candle_backfill_status(axum::extract::State(state.clone())).await;
    assert_eq!(status["startup_retry_pending"], serde_json::json!(true));
    assert_eq!(status["startup_retry_attempts"], serde_json::json!(1));
    assert_eq!(status["startup_retry_next_at"], serde_json::json!(first.startup_retry_next_at));
    assert_eq!(status["last_error"], serde_json::json!(first.last_error));

    // Second failure at the first deadline schedules the second slot (+15s).
    wait_resumer_until(&clock, first_next, &changed);
    let second = wait_progress(&root, "second transient failure scheduled", |p| {
        p.startup_retry_pending && p.startup_retry_attempts == 2 && p.startup_retry_next_at.is_some()
    })
    .await;
    let second_next = next_at_naive(second.startup_retry_next_at.as_deref().unwrap());
    assert_eq!(second_next, first_next + Duration::seconds(backoff_secs(2)));

    // Contention clears: the next retry starts the backfill and resumes done=1 + key.
    parser.release();
    wait_resumer_until(&clock, second_next, &changed);
    let finished = tokio::time::timeout(StdDuration::from_secs(180), async {
        loop {
            let progress = current_progress(&root);
            if !is_running()
                && !progress.running
                && !progress.paused_resume_pending
                && !progress.startup_retry_pending
                && progress.done == 2
            {
                return progress;
            }
            tokio::time::sleep(StdDuration::from_millis(10)).await;
        }
    })
    .await
    .expect("transient startup retry resumed and finished the backfill");
    assert_eq!(finished.total, 2);
    assert_eq!(finished.done, 2, "seeded completed key kept and remaining leg added");
    assert!(finished.completed.contains("krx:000001:D"));
    assert!(finished.completed.contains("krx:000002:D"));
    assert_eq!(finished.startup_retry_attempts, 0);
    assert_eq!(finished.startup_retry_next_at, None);
    assert_eq!(finished.last_error, None);
    assert_eq!(retry_spawns.load(Ordering::SeqCst) - retry_before, 2);
    let axum::Json(status) =
        crate::store_routes::candle_backfill_status(axum::extract::State(state.clone())).await;
    assert_eq!(status["startup_retry_pending"], serde_json::json!(false));
    assert_eq!(status["startup_retry_attempts"], serde_json::json!(0));
    assert_eq!(status["startup_retry_next_at"], serde_json::Value::Null);
    collection_gate::begin_shutdown(&root);
    gateway.server.abort();
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn bt144_running_checkpoint_transient_generation_busy_retries_and_resumes() {
    let _serial = crate::test_update_gate::kr().await;
    wait_backfill_idle().await;
    let root_dir = temp_data_root("bt144-running-resume");
    let root = root_dir.as_str().to_owned();
    let owner = crate::series_ledger_store::test_owner(&root);
    let _owner = owner.clone();
    write_master(&root, &["000001"]);
    use_real_writer_ledger(&root);
    crate::provider_bad_rows::tests::initialize(&root);
    let mut bar_day = crate::util::today_kst_date() - Duration::days(45);
    while bar_day.weekday().number_from_monday() > 5 {
        bar_day -= Duration::days(1);
    }
    let gateway = kis_gateway(vec![bar_day.format("%Y%m%d").to_string()]).await;
    let state = fixture_engine_with_gateway(&root, None, &gateway.url);
    // BT #139 boot-paused shape: checkpoint running=true, no paused marker.
    save_progress(&root, &BackfillProgress {
        running: true,
        paused_resume_pending: false,
        venues: vec!["krx".into()],
        periods: vec!["D".into()],
        total: 1,
        done: 0,
        started_at: "2026-09-04T00:00:00Z".into(),
        ..Default::default()
    });
    let clock = Arc::new(Mutex::new(kst(21, 0)));
    let resumer_clock = clock.clone();
    let retry_spawns = &BT144_BACKFILL_STARTUP_RETRY_SPAWNS;
    let retry_before = retry_spawns.load(Ordering::SeqCst);
    let changed = collection_gate::changed(&root);
    let parser = ParserHold::new(&owner);
    spawn_paused_backfill_resumer_with_clock(state.clone(), move || *resumer_clock.lock().unwrap());

    let failed = wait_progress(&root, "#139 running checkpoint retry scheduled", |p| {
        p.startup_retry_pending
            && p.startup_retry_attempts == 1
            && p.startup_retry_next_at.is_some()
            && p.last_error.as_deref().is_some_and(|reason| {
                reason.contains("runtime_write:") && reason.contains("GenerationBusy")
            })
    })
    .await;
    // The running checkpoint is not a paused checkpoint, but the retry still owns
    // the next start and the pending marker is revived per BT #144.
    assert!(failed.running);
    let next = next_at_naive(failed.startup_retry_next_at.as_deref().unwrap());

    parser.release();
    wait_resumer_until(&clock, next, &changed);
    let finished = tokio::time::timeout(StdDuration::from_secs(120), async {
        loop {
            let progress = current_progress(&root);
            if !is_running()
                && !progress.running
                && !progress.paused_resume_pending
                && !progress.startup_retry_pending
                && progress.done == 1
            {
                return progress;
            }
            tokio::time::sleep(StdDuration::from_millis(10)).await;
        }
    })
    .await
    .expect("#139 running checkpoint retried and finished");
    assert_eq!(finished.done, 1);
    assert_eq!(finished.last_error, None);
    assert_eq!(retry_spawns.load(Ordering::SeqCst) - retry_before, 1);
    collection_gate::begin_shutdown(&root);
    gateway.server.abort();
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn bt144_persistent_generation_busy_stops_at_cap_with_last_error_and_no_spin() {
    let _serial = crate::test_update_gate::kr().await;
    wait_backfill_idle().await;
    let root_dir = temp_data_root("bt144-cap");
    let root = root_dir.as_str().to_owned();
    let owner = crate::series_ledger_store::test_owner(&root);
    let _owner = owner.clone();
    let state = fixture_engine(&root, None);
    save_progress(&root, &BackfillProgress {
        running: false,
        paused_resume_pending: true,
        venues: vec!["krx".into()],
        periods: vec!["D".into()],
        started_at: "2026-09-04T00:00:00Z".into(),
        ..Default::default()
    });
    let clock = Arc::new(Mutex::new(kst(21, 0)));
    let resumer_clock = clock.clone();
    let retry_spawns = &BT144_BACKFILL_STARTUP_RETRY_SPAWNS;
    let retry_before = retry_spawns.load(Ordering::SeqCst);
    let resume_spawns = &BT139_BACKFILL_RESUME_SPAWNS;
    let resume_before = resume_spawns.load(Ordering::SeqCst);
    let changed = collection_gate::changed(&root);
    let parser = ParserHold::new(&owner);
    spawn_paused_backfill_resumer_with_clock(state.clone(), move || *resumer_clock.lock().unwrap());

    let mut now = kst(21, 0);
    for attempt in 1..=BACKFILL_STARTUP_RETRY_BACKOFF_SECS.len() as u32 {
        let scheduled = wait_progress(&root, "retry scheduled", |p| {
            p.startup_retry_pending
                && p.startup_retry_attempts == attempt
                && p.startup_retry_next_at.is_some()
        })
        .await;
        let next = next_at_naive(scheduled.startup_retry_next_at.as_deref().unwrap());
        assert_eq!(next, now + Duration::seconds(backoff_secs(attempt)), "delay slot {attempt}");
        wait_resumer_until(&clock, next, &changed);
        now = next;
    }
    // The sixth retry failed while still busy: no seventh slot, stop + last_error.
    let stopped = wait_progress(&root, "retry cap stop", |p| {
        !p.startup_retry_pending
            && p.startup_retry_attempts == BACKFILL_STARTUP_RETRY_BACKOFF_SECS.len() as u32
            && p.startup_retry_next_at.is_none()
            && p.last_error
                .as_deref()
                .is_some_and(|reason| reason.contains("runtime_write:")
                    && reason.contains("GenerationBusy"))
    })
    .await;
    wait_backfill_idle().await;
    let attempts_at_stop = stopped.startup_retry_attempts;
    let retry_spawns_at_stop = retry_spawns.load(Ordering::SeqCst);
    assert_eq!(retry_spawns_at_stop - retry_before, 6);
    assert_eq!(resume_spawns.load(Ordering::SeqCst) - resume_before, 1, "only boot attempt");
    assert!(stopped.paused_resume_pending, "checkpoint stays resumable (#141)");
    let axum::Json(status) =
        crate::store_routes::candle_backfill_status(axum::extract::State(state.clone())).await;
    assert_eq!(status["startup_retry_pending"], serde_json::json!(false));
    assert_eq!(status["startup_retry_attempts"], serde_json::json!(6));
    assert_eq!(status["startup_retry_next_at"], serde_json::Value::Null);
    assert_eq!(status["last_error"], serde_json::json!(stopped.last_error));

    // Collection events, clock movement, and poll-sized idle time must not spin.
    for step in 1..=20i64 {
        *clock.lock().unwrap() = now + Duration::seconds(step * 60);
        changed.notify_waiters();
        tokio::task::yield_now().await;
        tokio::time::sleep(StdDuration::from_millis(5)).await;
    }
    tokio::time::sleep(StdDuration::from_millis(50)).await;
    assert_eq!(retry_spawns.load(Ordering::SeqCst), retry_spawns_at_stop, "no retry spin after cap");
    assert_eq!(
        resume_spawns.load(Ordering::SeqCst) - resume_before,
        1,
        "no resume spin after cap"
    );
    let after = current_progress(&root);
    assert_eq!(after.startup_retry_attempts, attempts_at_stop);
    assert!(!after.startup_retry_pending);
    assert!(after.last_error.is_some());
    parser.release();
    collection_gate::begin_shutdown(&root);
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn bt144_non_transient_startup_failure_stops_immediately_without_retry() {
    let _serial = crate::test_update_gate::kr().await;
    wait_backfill_idle().await;
    let root_dir = temp_data_root("bt144-nontransient");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    crate::provider_bad_rows::tests::initialize(&root);
    let state = fixture_engine(&root, None);
    // No master/targets: load_target_symbols returns a durable (non-transient) error.
    save_progress(&root, &BackfillProgress {
        running: false,
        paused_resume_pending: true,
        venues: vec!["krx".into()],
        periods: vec!["D".into()],
        ..Default::default()
    });
    let clock = Arc::new(Mutex::new(kst(21, 0)));
    let resumer_clock = clock.clone();
    let retry_spawns = &BT144_BACKFILL_STARTUP_RETRY_SPAWNS;
    let retry_before = retry_spawns.load(Ordering::SeqCst);
    let resume_spawns = &BT139_BACKFILL_RESUME_SPAWNS;
    let resume_before = resume_spawns.load(Ordering::SeqCst);
    let changed = collection_gate::changed(&root);
    spawn_paused_backfill_resumer_with_clock(state.clone(), move || *resumer_clock.lock().unwrap());

    let failed = wait_progress(&root, "non-transient startup failure", |p| {
        p.last_error.as_deref().is_some_and(|reason| reason.contains("load_target_symbols:"))
    })
    .await;
    wait_backfill_idle().await;
    assert!(!failed.startup_retry_pending);
    assert_eq!(failed.startup_retry_attempts, 0);
    assert_eq!(failed.startup_retry_next_at, None);
    assert!(failed.paused_resume_pending);
    assert_eq!(retry_spawns.load(Ordering::SeqCst) - retry_before, 0);
    assert_eq!(resume_spawns.load(Ordering::SeqCst) - resume_before, 1);

    for step in 1..=10i64 {
        *clock.lock().unwrap() = kst(21, 0) + Duration::seconds(step * 30);
        changed.notify_waiters();
        tokio::task::yield_now().await;
        tokio::time::sleep(StdDuration::from_millis(5)).await;
    }
    tokio::time::sleep(StdDuration::from_millis(50)).await;
    assert_eq!(retry_spawns.load(Ordering::SeqCst) - retry_before, 0, "no transient retry");
    assert_eq!(resume_spawns.load(Ordering::SeqCst) - resume_before, 1, "no respawn spin");
    let axum::Json(status) =
        crate::store_routes::candle_backfill_status(axum::extract::State(state.clone())).await;
    assert_eq!(status["startup_retry_pending"], serde_json::json!(false));
    assert_eq!(status["startup_retry_attempts"], serde_json::json!(0));
    assert_eq!(status["startup_retry_next_at"], serde_json::Value::Null);
    assert!(status["last_error"].as_str().is_some_and(|reason| reason.contains("load_target_symbols:")));
    collection_gate::begin_shutdown(&root);
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn bt144_owner_mismatch_is_not_retried() {
    let _serial = crate::test_update_gate::kr().await;
    wait_backfill_idle().await;
    let root_dir = temp_data_root("bt144-owner-mismatch");
    let root = root_dir.as_str().to_owned();
    // Deliberately no registered store owner: runtime_write returns OwnerMismatch.
    let state = fixture_engine(&root, None);
    save_progress(&root, &BackfillProgress {
        running: false,
        paused_resume_pending: true,
        venues: vec!["krx".into()],
        periods: vec!["D".into()],
        ..Default::default()
    });
    let clock = Arc::new(Mutex::new(kst(21, 0)));
    let resumer_clock = clock.clone();
    let retry_spawns = &BT144_BACKFILL_STARTUP_RETRY_SPAWNS;
    let retry_before = retry_spawns.load(Ordering::SeqCst);
    let resume_spawns = &BT139_BACKFILL_RESUME_SPAWNS;
    let resume_before = resume_spawns.load(Ordering::SeqCst);
    let changed = collection_gate::changed(&root);
    spawn_paused_backfill_resumer_with_clock(state.clone(), move || *resumer_clock.lock().unwrap());

    let failed = wait_progress(&root, "OwnerMismatch startup failure", |p| {
        p.last_error.as_deref().is_some_and(|reason| {
            reason.contains("runtime_write:") && reason.contains("OwnerMismatch")
        })
    })
    .await;
    wait_backfill_idle().await;
    assert!(!failed.startup_retry_pending);
    assert_eq!(failed.startup_retry_attempts, 0);
    assert_eq!(failed.startup_retry_next_at, None);
    assert!(failed.paused_resume_pending);
    for step in 1..=10i64 {
        *clock.lock().unwrap() = kst(21, 0) + Duration::seconds(step * 30);
        changed.notify_waiters();
        tokio::task::yield_now().await;
        tokio::time::sleep(StdDuration::from_millis(5)).await;
    }
    tokio::time::sleep(StdDuration::from_millis(50)).await;
    assert_eq!(retry_spawns.load(Ordering::SeqCst) - retry_before, 0, "OwnerMismatch is not transient");
    assert_eq!(resume_spawns.load(Ordering::SeqCst) - resume_before, 1, "no respawn spin");
    let axum::Json(status) =
        crate::store_routes::candle_backfill_status(axum::extract::State(state.clone())).await;
    assert_eq!(status["startup_retry_pending"], serde_json::json!(false));
    assert_eq!(status["startup_retry_attempts"], serde_json::json!(0));
    assert_eq!(status["startup_retry_next_at"], serde_json::Value::Null);
    assert!(status["last_error"]
        .as_str()
        .is_some_and(|reason| reason.contains("OwnerMismatch")));
    collection_gate::begin_shutdown(&root);
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn bt144_after_cap_next_boot_replenishes_retry_budget() {
    let _serial = crate::test_update_gate::kr().await;
    wait_backfill_idle().await;
    let root_dir = temp_data_root("bt144-after-cap");
    let root = root_dir.as_str().to_owned();
    let owner = crate::series_ledger_store::test_owner(&root);
    let _owner = owner.clone();
    write_master(&root, &["000001"]);
    use_real_writer_ledger(&root);
    crate::provider_bad_rows::tests::initialize(&root);
    let mut bar_day = crate::util::today_kst_date() - Duration::days(45);
    while bar_day.weekday().number_from_monday() > 5 {
        bar_day -= Duration::days(1);
    }
    let gateway = kis_gateway(vec![bar_day.format("%Y%m%d").to_string()]).await;
    let state = fixture_engine_with_gateway(&root, None, &gateway.url);
    // A previous window exhausted the cap and left attempts=6 on disk. This is
    // the next boot/pause->resume cycle and must get a fresh budget.
    save_progress(&root, &BackfillProgress {
        running: false,
        paused_resume_pending: true,
        venues: vec!["krx".into()],
        periods: vec!["D".into()],
        total: 1,
        done: 0,
        startup_retry_pending: false,
        startup_retry_attempts: BACKFILL_STARTUP_RETRY_BACKOFF_SECS.len() as u32,
        startup_retry_next_at: None,
        started_at: "2026-09-04T00:00:00Z".into(),
        ..Default::default()
    });
    let clock = Arc::new(Mutex::new(kst(21, 0)));
    let resumer_clock = clock.clone();
    let retry_spawns = &BT144_BACKFILL_STARTUP_RETRY_SPAWNS;
    let retry_before = retry_spawns.load(Ordering::SeqCst);
    let changed = collection_gate::changed(&root);
    let parser = ParserHold::new(&owner);
    spawn_paused_backfill_resumer_with_clock(state.clone(), move || *resumer_clock.lock().unwrap());

    let scheduled = wait_progress(&root, "fresh retry window after cap", |p| {
        p.startup_retry_pending
            && p.startup_retry_attempts == 1
            && p.startup_retry_next_at.is_some()
            && p.last_error.as_deref().is_some_and(|reason| {
                reason.contains("runtime_write:") && reason.contains("GenerationBusy")
            })
    })
    .await;
    assert_eq!(scheduled.startup_retry_attempts, 1, "cap must not leak into the next window");
    let next = next_at_naive(scheduled.startup_retry_next_at.as_deref().unwrap());
    parser.release();
    wait_resumer_until(&clock, next, &changed);
    let finished = tokio::time::timeout(StdDuration::from_secs(120), async {
        loop {
            let progress = current_progress(&root);
            if !is_running()
                && !progress.running
                && !progress.paused_resume_pending
                && !progress.startup_retry_pending
                && progress.done == 1
            {
                return progress;
            }
            tokio::time::sleep(StdDuration::from_millis(10)).await;
        }
    })
    .await
    .expect("the post-cap window retried and finished");
    assert_eq!(finished.last_error, None);
    assert_eq!(retry_spawns.load(Ordering::SeqCst) - retry_before, 1);
    collection_gate::begin_shutdown(&root);
    gateway.server.abort();
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn bt144_manual_start_failure_keeps_finished_checkpoint_unpaused() {
    let _serial = crate::test_update_gate::kr().await;
    wait_backfill_idle().await;
    let root_dir = temp_data_root("bt144-external-finished");
    let root = root_dir.as_str().to_owned();
    let owner = crate::series_ledger_store::test_owner(&root);
    let _owner = owner.clone();
    let state = fixture_engine(&root, None);
    save_progress(&root, &BackfillProgress {
        running: false,
        paused_resume_pending: false,
        venues: vec!["krx".into()],
        periods: vec!["D".into()],
        startup_retry_pending: false,
        startup_retry_attempts: BACKFILL_STARTUP_RETRY_BACKOFF_SECS.len() as u32,
        ..Default::default()
    });
    let parser = ParserHold::new(&owner);
    let retry_before = BT144_BACKFILL_STARTUP_RETRY_SPAWNS.load(Ordering::SeqCst);
    assert!(spawn_backfill_external(
        state.clone(),
        vec!["krx".into()],
        vec!["D".into()],
        0,
        true,
    ));
    wait_backfill_idle().await;
    let failed = current_progress(&root);
    assert!(failed
        .last_error
        .as_deref()
        .is_some_and(|reason| reason.contains("runtime_write:") && reason.contains("GenerationBusy")));
    assert!(!failed.paused_resume_pending, "finished checkpoint must not become paused");
    assert!(!failed.startup_retry_pending, "manual start is not replayed from checkpoint scope");
    assert_eq!(failed.startup_retry_attempts, 0);
    assert_eq!(failed.startup_retry_next_at, None);
    for _ in 0..10 {
        collection_gate::changed(&root).notify_waiters();
        tokio::task::yield_now().await;
        tokio::time::sleep(StdDuration::from_millis(5)).await;
    }
    assert_eq!(BT144_BACKFILL_STARTUP_RETRY_SPAWNS.load(Ordering::SeqCst), retry_before);
    parser.release();
    collection_gate::begin_shutdown(&root);
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn bt144_external_start_does_not_clear_armed_resume_retry_slot() {
    let _serial = crate::test_update_gate::kr().await;
    wait_backfill_idle().await;
    let root_dir = temp_data_root("bt144-external-armed");
    let root = root_dir.as_str().to_owned();
    let owner = crate::series_ledger_store::test_owner(&root);
    let _owner = owner.clone();
    let state = fixture_engine(&root, None);
    let armed_next = startup_retry_next_at_string(kst(21, 0) + Duration::seconds(60), 0);
    save_progress(&root, &BackfillProgress {
        running: false,
        paused_resume_pending: true,
        venues: vec!["krx".into()],
        periods: vec!["D".into()],
        startup_retry_pending: true,
        startup_retry_attempts: 2,
        startup_retry_next_at: Some(armed_next.clone()),
        ..Default::default()
    });
    let parser = ParserHold::new(&owner);
    // Reseed tick / manual start while a resume retry is armed: the external
    // attempt records its own failure but must not erase the next slot or budget.
    assert!(spawn_backfill_external(
        state.clone(),
        vec!["krx".into()],
        vec!["D".into()],
        0,
        false,
    ));
    wait_backfill_idle().await;
    let failed = current_progress(&root);
    assert!(failed.last_error.as_deref().is_some_and(|reason| reason.contains("runtime_write:")));
    assert!(failed.startup_retry_pending, "armed resume retry stays armed");
    assert_eq!(failed.startup_retry_attempts, 2);
    assert_eq!(failed.startup_retry_next_at.as_deref(), Some(armed_next.as_str()));
    parser.release();
    collection_gate::begin_shutdown(&root);
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn bt144_retry_waits_while_paused_fires_on_resume_and_stops_on_shutdown() {
    let _serial = crate::test_update_gate::kr().await;
    wait_backfill_idle().await;
    let root_dir = temp_data_root("bt144-pause-shutdown");
    let root = root_dir.as_str().to_owned();
    let owner = crate::series_ledger_store::test_owner(&root);
    let _owner = owner.clone();
    let state = fixture_engine(&root, None);
    save_progress(&root, &BackfillProgress {
        running: false,
        paused_resume_pending: true,
        venues: vec!["krx".into()],
        periods: vec!["D".into()],
        started_at: "2026-09-04T00:00:00Z".into(),
        ..Default::default()
    });
    let clock = Arc::new(Mutex::new(kst(21, 0)));
    let resumer_clock = clock.clone();
    let retry_spawns = &BT144_BACKFILL_STARTUP_RETRY_SPAWNS;
    let retry_before = retry_spawns.load(Ordering::SeqCst);
    let changed = collection_gate::changed(&root);
    let parser = ParserHold::new(&owner);
    spawn_paused_backfill_resumer_with_clock(state.clone(), move || *resumer_clock.lock().unwrap());

    let first = wait_progress(&root, "first retry armed", |p| {
        p.startup_retry_pending && p.startup_retry_attempts == 1 && p.startup_retry_next_at.is_some()
    })
    .await;
    let first_next = next_at_naive(first.startup_retry_next_at.as_deref().unwrap());
    collection_gate::control(&root, "drain").unwrap();
    *clock.lock().unwrap() = first_next + Duration::seconds(60);
    changed.notify_waiters();
    tokio::time::sleep(StdDuration::from_millis(100)).await;
    assert_eq!(retry_spawns.load(Ordering::SeqCst), retry_before, "paused: no retry fires");
    let still_paused = current_progress(&root);
    assert!(still_paused.startup_retry_pending);
    assert_eq!(still_paused.startup_retry_attempts, 1);

    // resume wakes the resumer immediately; the overdue slot fires without
    // waiting for the 30s poll tick.
    collection_gate::control(&root, "resume").unwrap();
    wait_retry_spawns(retry_before + 1).await;
    let second = wait_progress(&root, "second retry armed after resume", |p| {
        p.startup_retry_pending && p.startup_retry_attempts == 2 && p.startup_retry_next_at.is_some()
    })
    .await;
    let second_next = next_at_naive(second.startup_retry_next_at.as_deref().unwrap());

    collection_gate::begin_shutdown(&root);
    *clock.lock().unwrap() = second_next + Duration::seconds(60);
    changed.notify_waiters();
    tokio::time::sleep(StdDuration::from_millis(100)).await;
    assert_eq!(
        retry_spawns.load(Ordering::SeqCst),
        retry_before + 1,
        "shutdown: no further retry fires"
    );
    assert_eq!(current_progress(&root).startup_retry_attempts, 2);
    parser.release();
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn bt144_maintenance_holds_armed_retry_slot_then_fires_after_release() {
    let _serial = crate::test_update_gate::kr().await;
    wait_backfill_idle().await;
    let root_dir = temp_data_root("bt144-maintenance");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    let state = fixture_engine(&root, None);
    let due = startup_retry_next_at_string(kst(21, 0), 0);
    save_progress(&root, &BackfillProgress {
        running: false,
        paused_resume_pending: false,
        venues: vec!["krx".into()],
        periods: vec!["D".into()],
        startup_retry_pending: true,
        startup_retry_attempts: 1,
        startup_retry_next_at: Some(due.clone()),
        last_error: Some("prior-error".into()),
        ..Default::default()
    });
    let before = std::fs::read(progress_path(&root)).unwrap();
    let clock = Arc::new(Mutex::new(kst(21, 0) + Duration::seconds(5)));
    let resumer_clock = clock.clone();
    let retry_before = BT144_BACKFILL_STARTUP_RETRY_SPAWNS.load(Ordering::SeqCst);
    let maintenance = collection_gate::maintenance(&root).unwrap();
    spawn_paused_backfill_resumer_with_clock(state, move || *resumer_clock.lock().unwrap());
    for _ in 0..5 {
        collection_gate::changed(&root).notify_waiters();
        tokio::task::yield_now().await;
        tokio::time::sleep(StdDuration::from_millis(10)).await;
    }
    assert_eq!(
        BT144_BACKFILL_STARTUP_RETRY_SPAWNS.load(Ordering::SeqCst),
        retry_before,
        "maintenance: armed slot must not fire"
    );
    assert_eq!(
        std::fs::read(progress_path(&root)).unwrap(),
        before,
        "maintenance: armed retry slot must not rewrite _progress.json"
    );
    let held = load_progress(&root);
    assert!(held.startup_retry_pending);
    assert_eq!(held.startup_retry_attempts, 1);
    assert_eq!(held.startup_retry_next_at.as_deref(), Some(due.as_str()));
    assert_eq!(held.last_error.as_deref(), Some("prior-error"));

    // Maintenance::drop notifies changed; the same overdue slot must fire well
    // before the 30s poll fallback.
    drop(maintenance);
    tokio::time::timeout(StdDuration::from_secs(5), async {
        while BT144_BACKFILL_STARTUP_RETRY_SPAWNS.load(Ordering::SeqCst) < retry_before + 1 {
            tokio::time::sleep(StdDuration::from_millis(5)).await;
        }
    })
    .await
    .expect("maintenance release wakes and fires the same retry slot");
    wait_backfill_idle().await;
    collection_gate::begin_shutdown(&root);
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn bt165_pending_auto_maintenance_rejects_start_without_checkpoint_write() {
    let _serial = crate::test_update_gate::kr().await;
    wait_backfill_idle().await;
    let root_dir = temp_data_root("bt165-pending-no-write");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    let state = fixture_engine(&root, None);
    save_progress(&root, &BackfillProgress {
        running: false,
        paused_resume_pending: false,
        venues: vec!["krx".into()],
        periods: vec!["D".into()],
        startup_retry_pending: false,
        startup_retry_attempts: BACKFILL_STARTUP_RETRY_BACKOFF_SECS.len() as u32,
        last_error: Some("existing-error".into()),
        ..Default::default()
    });
    let before = std::fs::read(progress_path(&root)).unwrap();
    let request = collection_gate::request_auto_maintenance(
        &root,
        "2026-12-16T03:00:00Z".into(),
        "auto_basis_reimport",
        1,
    )
    .unwrap();
    assert!(spawn_backfill_external(
        state.clone(),
        vec!["krx".into()],
        vec!["D".into()],
        0,
        true,
    ));
    wait_backfill_idle().await;
    assert_eq!(
        std::fs::read(progress_path(&root)).unwrap(),
        before,
        "pending auto maintenance: rejected start must not rewrite _progress.json"
    );
    let p = load_progress(&root);
    assert_eq!(p.last_error.as_deref(), Some("existing-error"));
    assert!(!p.paused_resume_pending);
    drop(request);
    collection_gate::begin_shutdown(&root);
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn bt161_kr_collector_admission_failure_is_visible_in_status_without_checkpoint_write() {
    let _serial = crate::test_update_gate::kr().await;
    crate::candle_store::reset_progress_cache_for_tests();
    wait_backfill_idle().await;
    let root_dir = temp_data_root("bt161-kr-gate-error");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    let state = fixture_engine(&root, None);
    save_progress(&root, &BackfillProgress {
        running: false,
        paused_resume_pending: false,
        venues: vec!["krx".into()],
        periods: vec!["D".into()],
        last_error: Some("existing-error".into()),
        ..Default::default()
    });
    let before = std::fs::read(progress_path(&root)).unwrap();
    let maintenance = collection_gate::maintenance(&root).unwrap();
    assert!(spawn_backfill_external(state.clone(), vec!["krx".into()], vec!["D".into()], 0, false));
    wait_backfill_idle().await;
    let axum::Json(status) =
        crate::store_routes::candle_backfill_status(axum::extract::State(state.clone())).await;
    assert!(
        status["last_error"].as_str().is_some_and(|reason| reason.contains("collector:")
            && reason.contains("collectors_paused_or_maintenance")),
        "{status}"
    );
    assert_eq!(
        std::fs::read(progress_path(&root)).unwrap(),
        before,
        "collector gate refusal must not rewrite _progress.json"
    );
    drop(maintenance);
    collection_gate::begin_shutdown(&root);
    crate::candle_store::reset_progress_cache_for_tests();
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn bt144_external_start_under_maintenance_or_drain_does_not_write_checkpoint() {
    let _serial = crate::test_update_gate::kr().await;
    wait_backfill_idle().await;
    let root_dir = temp_data_root("bt144-external-no-write");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    let state = fixture_engine(&root, None);
    save_progress(&root, &BackfillProgress {
        running: false,
        paused_resume_pending: false,
        venues: vec!["krx".into()],
        periods: vec!["D".into()],
        startup_retry_pending: false,
        startup_retry_attempts: BACKFILL_STARTUP_RETRY_BACKOFF_SECS.len() as u32,
        last_error: Some("existing-error".into()),
        ..Default::default()
    });
    let before = std::fs::read(progress_path(&root)).unwrap();
    {
        let _maintenance = collection_gate::maintenance(&root).unwrap();
        assert!(spawn_backfill_external(
            state.clone(),
            vec!["krx".into()],
            vec!["D".into()],
            0,
            true,
        ));
        wait_backfill_idle().await;
        assert_eq!(
            std::fs::read(progress_path(&root)).unwrap(),
            before,
            "maintenance: manual start must not rewrite _progress.json"
        );
        let p = load_progress(&root);
        assert_eq!(p.last_error.as_deref(), Some("existing-error"));
        assert_eq!(
            p.startup_retry_attempts,
            BACKFILL_STARTUP_RETRY_BACKOFF_SECS.len() as u32
        );
    }
    collection_gate::control(&root, "drain").unwrap();
    assert!(start_reseed_backfill(state.clone()));
    wait_backfill_idle().await;
    assert_eq!(
        std::fs::read(progress_path(&root)).unwrap(),
        before,
        "drained reseed tick must not rewrite _progress.json"
    );
    let p = load_progress(&root);
    assert_eq!(p.last_error.as_deref(), Some("existing-error"));
    assert!(!p.paused_resume_pending);
    collection_gate::begin_shutdown(&root);
    std::fs::remove_dir_all(root).unwrap();
}
