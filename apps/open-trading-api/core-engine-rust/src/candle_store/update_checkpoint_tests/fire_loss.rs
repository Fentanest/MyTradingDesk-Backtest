//! KR-FIRE-LOSS: a scheduled fire is consumed only by an admitted run.
use super::*;

fn krx() -> Vec<String> {
    vec!["krx".to_string()]
}

fn d() -> Vec<String> {
    vec!["D".to_string()]
}

fn fire_date() -> NaiveDate {
    fixture_now()
        .with_timezone(&crate::util::kst_offset())
        .date_naive()
}

fn kst_at(date: NaiveDate, hour: u32, minute: u32) -> chrono::NaiveDateTime {
    date.and_hms_opt(hour, minute, 0).unwrap()
}

// The durable drain latch written by POST /collectors/drain.
fn pause_file(root: &str) -> PathBuf {
    Path::new(root).join("candle-ingestion/collectors-paused.json")
}

async fn run_krx(root: &str, now: DateTime<Utc>, e: &mut FixtureExecutor) -> Result<UpdateProgress> {
    run_update_with_executor(root, krx(), vec!["D".into()], 0, now, fixture_timing(), e).await
}

#[tokio::test]
async fn fire_loss_drained_fire_stays_pending_and_retries_after_resume() {
    let root = temp_data_root("fire-loss-drain");
    let _owner = crate::series_ledger_store::test_owner(&root);
    write_master(&root, &["000001"]);
    std::fs::create_dir_all(pause_file(&root).parent().unwrap()).unwrap();
    std::fs::write(pause_file(&root), "{}").unwrap();

    // Scheduled fire during the drain: admission rejects, nothing is consumed.
    mark_fire_pending(&root, &krx(), &d());
    let mut e = FixtureExecutor::default();
    let error = run_krx(&root, fixture_now(), &mut e).await.unwrap_err();
    assert!(error.to_string().contains("collectors_paused_or_maintenance"));
    assert!(fire_pending(&root, "krx"));
    assert!(!update_progress_path(&root).exists());
    assert!(e.calls.is_empty());

    let mut spawned = 0;
    // Still drained: no retry start, keep polling.
    assert!(pending_fire_tick(&root, "krx", fire_date(), kst_at(fire_date(), 21, 15), (23, 30), || {
        spawned += 1;
        true
    }));
    assert_eq!(spawned, 0);

    // Resumed inside the window: the pending fire is retried once.
    std::fs::remove_file(pause_file(&root)).unwrap();
    assert!(pending_fire_tick(&root, "krx", fire_date(), kst_at(fire_date(), 21, 20), (23, 30), || {
        spawned += 1;
        true
    }));
    assert_eq!(spawned, 1);

    // The retried run is admitted and consumes the fire.
    let p = run_krx(&root, fixture_now(), &mut e).await.unwrap();
    assert!(p.coverage_complete);
    assert_eq!(e.calls.len(), 1);
    assert!(!fire_pending(&root, "krx"));
    assert!(pending_fire_tick(&root, "krx", fire_date(), kst_at(fire_date(), 21, 25), (23, 30), || {
        spawned += 1;
        true
    }));
    assert_eq!(spawned, 1, "consumed fire is not retried again");
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn fire_loss_outside_window_is_not_replayed_and_next_fire_consumes() {
    let root = temp_data_root("fire-loss-window");
    let _owner = crate::series_ledger_store::test_owner(&root);
    write_master(&root, &["000001"]);
    mark_fire_pending(&root, &krx(), &d());
    let mut spawned = 0;
    let next_day = fire_date() + Duration::days(1);
    for now in [kst_at(fire_date(), 23, 31), kst_at(next_day, 16, 0)] {
        assert!(!pending_fire_tick(&root, "krx", fire_date(), now, (23, 30), || {
            spawned += 1;
            true
        }));
    }
    assert_eq!(spawned, 0);
    // Not consumed: no run happened and no state was written.
    assert!(fire_pending(&root, "krx"));
    assert!(!update_progress_path(&root).exists());

    // The next scheduled fire marks again and its admitted run consumes it once.
    mark_fire_pending(&root, &krx(), &d());
    let mut e = FixtureExecutor::default();
    let p = run_krx(&root, fixture_now(), &mut e).await.unwrap();
    assert!(p.coverage_complete);
    assert_eq!(e.calls.len(), 1);
    assert!(!fire_pending(&root, "krx"));
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn fire_loss_normal_admission_matches_unscheduled_run() {
    let (scheduled, plain) = (temp_data_root("fire-loss-normal"), temp_data_root("fire-loss-plain"));
    let _owners = [
        crate::series_ledger_store::test_owner(&scheduled),
        crate::series_ledger_store::test_owner(&plain),
    ];
    write_master(&scheduled, &["000001", "000002"]);
    write_master(&plain, &["000001", "000002"]);
    mark_fire_pending(&scheduled, &krx(), &d());
    let (mut a, mut b) = (FixtureExecutor::default(), FixtureExecutor::default());
    let with_fire = run_krx(&scheduled, fixture_now(), &mut a).await.unwrap();
    let without = run_krx(&plain, fixture_now(), &mut b).await.unwrap();
    assert!(!fire_pending(&scheduled, "krx"));
    assert_eq!(a.calls, b.calls);
    assert_eq!(with_fire.stopped_because, without.stopped_because);
    assert_eq!(with_fire.campaign_id, without.campaign_id);
    assert_eq!((with_fire.total, with_fire.done), (without.total, without.done));
    assert_eq!(with_fire.coverage_complete, without.coverage_complete);
    for root in [scheduled, plain] {
        let _ = std::fs::remove_dir_all(root);
    }
}

#[tokio::test]
async fn fire_loss_drained_campaign_resumes_same_day_other_stops_start_fresh() {
    let root = temp_data_root("fire-loss-resume");
    let _owner = crate::series_ledger_store::test_owner(&root);
    write_master(&root, &["000001"]);
    let mut e = FixtureExecutor::default();
    let first = run_krx(&root, fixture_now(), &mut e).await.unwrap();
    let later = fixture_now() + Duration::seconds(1);
    for (stopped, resumes) in [("collectors_paused", true), ("window_exceeded", false)] {
        let mut ended = first.clone();
        ended.running = false;
        ended.retry_pending = true;
        ended.stopped_because = stopped.into();
        save_update_progress(&root, &ended).unwrap();
        e.calls.clear();
        let next = run_krx(&root, later, &mut e).await.unwrap();
        assert_eq!(next.campaign_id == first.campaign_id, resumes, "{stopped}");
        assert_eq!(e.calls.is_empty(), resumes, "{stopped}");
    }
    let _ = std::fs::remove_dir_all(root);
}

async fn gate_released() {
    tokio::time::timeout(std::time::Duration::from_secs(10), async {
        while update_is_running() {
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("update task releases the shared gate");
}

// Real scheduler fire during a drain: the production run is rejected at admission.
async fn drained_scheduled_fire(root: &str) -> Arc<EngineState> {
    let state = fixture_engine(root, None);
    write_master(root, &["000001"]);
    std::fs::create_dir_all(pause_file(root).parent().unwrap()).unwrap();
    std::fs::write(pause_file(root), "{}").unwrap();
    gate_released().await;
    assert!(fire_scheduled(&state, "krx", &scheduled_periods(), 0));
    gate_released().await;
    assert!(fire_pending(root, "krx"));
    assert!(!update_progress_path(root).exists());
    std::fs::remove_file(pause_file(root)).unwrap();
    state
}

#[tokio::test]
async fn fire_loss_narrower_admitted_run_keeps_scheduled_fire_pending() {
    let root = temp_data_root("fire-loss-narrow");
    let _owner = crate::series_ledger_store::test_owner(&root);
    let state = drained_scheduled_fire(&root).await;
    // After resume a krx D-only manual run is admitted first.
    let mut e = FixtureExecutor::default();
    let manual = run_krx(&root, fixture_now(), &mut e).await.unwrap();
    assert_eq!(manual.periods, d());
    assert!(fire_pending(&root, "krx"), "W/M/Y/minute of the fire are still owed");
    // The scheduler poll therefore still retries the full scheduled request.
    // Maintenance stops that production run at admission (no transport).
    let maintenance = collection_gate::maintenance(&root).unwrap();
    let now = kst_at(fire_date(), 21, 20);
    assert!(scheduled_retry_tick(&state, "krx", &scheduled_periods(), 0, fire_date(), now, (23, 30)));
    assert!(update_is_running(), "pending fire retry acquired the gate");
    gate_released().await;
    assert!(fire_pending(&root, "krx"));
    drop(maintenance);
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn fire_loss_poll_rechecks_pending_under_gate_no_duplicate_campaign() {
    let root = temp_data_root("fire-loss-race");
    let _owner = crate::series_ledger_store::test_owner(&root);
    let state = drained_scheduled_fire(&root).await;
    let now = kst_at(fire_date(), 21, 20);
    let mut competitor = None;
    // The poll has read pending=true; before it starts, another admitted run
    // (calendar retry / manual) consumes the fire and finishes.
    let started = pending_fire_tick(&root, "krx", fire_date(), now, (23, 30), || {
        let mut e = FixtureExecutor::default();
        let run = tokio::task::block_in_place(|| {
            tokio::runtime::Handle::current().block_on(run_update_with_executor(
                &root,
                krx(),
                scheduled_periods(),
                0,
                fixture_now(),
                fixture_timing(),
                &mut e,
            ))
        });
        competitor = Some(run.unwrap());
        assert!(!fire_pending(&root, "krx"));
        spawn_pending_fire_update(state.clone(), "krx".into(), scheduled_periods(), 0)
    });
    assert!(started);
    let before = std::fs::read(update_progress_path(&root)).unwrap();
    gate_released().await;
    let after = current_update_progress(&root);
    assert_eq!(after.campaign_id, competitor.unwrap().campaign_id, "no second campaign");
    assert_eq!(std::fs::read(update_progress_path(&root)).unwrap(), before);
    let _ = std::fs::remove_dir_all(root);
}
