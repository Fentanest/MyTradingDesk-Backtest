//! KR-FIRE-LOSS: the scheduled KR update counts as done for its date only when
//! the scheduled run itself finished the full scheduled request.
//!
//! Scheduler tests go through `scheduled_fire_tick` and the real production run.
//! Without a symbol master that run stops right after admission with
//! universe_unavailable (no provider transport) and still writes its campaign,
//! so starts are proven by the saved checkpoint, never by return values.
//! The shared KR test lock serializes users of the process-wide UPDATE_RUNNING.
use super::*;

#[test]
fn restart_scheduled_fire_uses_checkpoint_and_original_fire_interval() {
    let day = NaiveDate::from_ymd_opt(2026, 10, 26).unwrap();
    let mut p = UpdateProgress {
        target_date: day.to_string(), venues: vec!["krx".into()],
        stopped_because: "collectors_paused".into(), ..Default::default()
    };
    let fire = |p: &UpdateProgress, now| scheduled_boot_fire(p, "krx", now, (20, 10));
    assert_eq!(fire(&p, day.and_hms_opt(20, 9, 0).unwrap()), None);
    assert_eq!(fire(&p, day.and_hms_opt(21, 46, 0).unwrap()), Some(day));
    let tomorrow = day + Duration::days(1);
    assert_eq!(fire(&p, tomorrow.and_hms_opt(0, 30, 0).unwrap()), Some(day));
    assert_eq!(fire(&p, tomorrow.and_hms_opt(20, 10, 0).unwrap()), Some(tomorrow));
    assert_eq!(scheduled_boot_fire(&p, "nxt", day.and_hms_opt(22, 0, 0).unwrap(), (20, 30)), None);
    p.stopped_because = "finished".into();
    assert_eq!(fire(&p, day.and_hms_opt(22, 0, 0).unwrap()), None);
    p.running = true; // abrupt process termination, not a graceful drain
    assert_eq!(fire(&p, day.and_hms_opt(22, 0, 0).unwrap()), None);
    p.stopped_because = "collectors_paused".into();
    assert_eq!(fire(&p, day.and_hms_opt(22, 0, 0).unwrap()), None);
}

#[tokio::test]
async fn restart_running_checkpoint_main_resume_keeps_one_campaign() {
    let _serial = crate::test_update_gate::kr().await;
    let root_dir = temp_data_root("restart-running-one-campaign");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    let state = fixture_engine(&root, None);
    let crashed = UpdateProgress {
        campaign_id: "crashed-scheduled".into(),
        target_date: today().to_string(),
        venues: krx(),
        periods: scheduled_periods(),
        running: true,
        ..UpdateProgress::default()
    };
    save_update_progress(&root, &crashed).unwrap();
    gate_released().await;
    let boot = scheduled_boot_fire(&parallel_update::load(&root).unwrap(), "krx", at(21, 0), (20, 10));
    // main.rs owns running-checkpoint recovery and takes UPDATE_RUNNING first.
    assert!(spawn_update(state.clone(), krx(), scheduled_periods(), 0));
    gate_released().await;
    let after_main = current_update_progress(&root);
    assert_eq!(after_main.campaign_id, "crashed-scheduled");
    assert!(!after_main.running);
    assert!(!scheduled_done(&root, "krx", today()));
    let resumed = saved(&root).unwrap();
    // Mirror the scheduler's boot decision: None waits until the next fire;
    // Some polls after main releases the gate, exposing a second campaign.
    if let Some(fire_date) = boot {
        scheduled_fire_tick(&state, "krx", &scheduled_periods(), 0, fire_date, at(21, 5), (20, 10));
        gate_released().await;
    }
    assert_eq!(current_update_progress(&root).campaign_id, "crashed-scheduled",
        "boot polling must not start a second campaign after main resumes");
    assert_eq!(saved(&root), Some(resumed));
    assert_eq!(boot, None);
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn restart_drained_campaign_after_midnight_keeps_frozen_work() {
    let root_dir = temp_data_root("restart-midnight");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    write_master(&root, &["000001"]);
    let mut e = FixtureExecutor::default();
    let mut first = run_krx(&root, fixture_now(), &mut e).await.unwrap();
    first.stopped_because = "collectors_paused".into();
    first.running = false;
    first.retry_pending = true;
    save_update_progress(&root, &first).unwrap();
    e.calls.clear();
    let midnight = fixture_now() + Duration::hours(4);
    let resumed = run_krx(&root, midnight, &mut e).await.unwrap();
    assert_eq!(resumed.campaign_id, first.campaign_id);
    assert_eq!(resumed.target_date, first.target_date);
    assert_eq!(serde_json::to_value(&resumed.denominator).unwrap(), serde_json::to_value(&first.denominator).unwrap());
    assert!(e.calls.is_empty(), "completed coordinates must not be sent again");
    // Next scheduled fire takes over a drained old campaign, as before.
    save_update_progress(&root, &first).unwrap();
    let next = run_krx(&root, fixture_now() + Duration::days(1), &mut e).await.unwrap();
    assert_ne!(next.campaign_id, first.campaign_id);
    std::fs::remove_dir_all(root).unwrap();
}

fn krx() -> Vec<String> {
    vec!["krx".to_string()]
}

fn d() -> Vec<String> {
    vec!["D".to_string()]
}

fn today() -> NaiveDate {
    Utc::now().with_timezone(&crate::util::kst_offset()).date_naive()
}

fn at(hour: u32, minute: u32) -> chrono::NaiveDateTime {
    today().and_hms_opt(hour, minute, 0).unwrap()
}

fn tick(state: &Arc<EngineState>, now: chrono::NaiveDateTime) -> bool {
    scheduled_fire_tick(state, "krx", &scheduled_periods(), 0, today(), now, (16, 10))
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

fn saved(root: &str) -> Option<Vec<u8>> {
    std::fs::read(update_progress_path(root)).ok()
}

async fn run_krx(root: &str, now: DateTime<Utc>, e: &mut FixtureExecutor) -> Result<UpdateProgress> {
    run_update_with_executor(root, krx(), d(), 0, now, fixture_timing(), e).await
}

#[tokio::test]
async fn fire_loss_rejected_admission_is_retried_then_completes() {
    let _serial = crate::test_update_gate::kr().await;
    let root_dir = temp_data_root("fire-loss-admission");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    let state = fixture_engine(&root, None);
    gate_released().await;
    let maintenance = collection_gate::maintenance(&root).unwrap();
    assert!(tick(&state, at(16, 10)));
    gate_released().await;
    assert_eq!(saved(&root), None, "rejected at admission");
    drop(maintenance);
    assert!(tick(&state, at(16, 15)));
    gate_released().await;
    let p = current_update_progress(&root);
    assert!(!p.campaign_id.is_empty());
    assert_eq!(p.periods, scheduled_periods());
    assert!(!tick(&state, at(16, 20)));
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn fire_loss_drained_manual_5m_resume_does_not_finish_scheduled_request() {
    let _serial = crate::test_update_gate::kr().await;
    let root_dir = temp_data_root("fire-loss-5m");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    let state = fixture_engine(&root, None);
    let manual = UpdateProgress {
        campaign_id: "manual-5m".into(),
        target_date: today().format("%Y-%m-%d").to_string(),
        venues: krx(),
        periods: vec!["5m".into()],
        stopped_because: "collectors_paused".into(),
        retry_pending: true,
        ..UpdateProgress::default()
    };
    save_update_progress(&root, &manual).unwrap();
    gate_released().await;
    // The scheduled run resumes the drained manual 5m campaign (same day, venue)...
    assert!(tick(&state, at(21, 0)));
    gate_released().await;
    let resumed = current_update_progress(&root);
    assert_eq!((resumed.campaign_id.as_str(), resumed.periods.clone()), ("manual-5m", vec!["5m".to_string()]));
    // ...which does not cover D/W/M/Y/minute, so the next poll runs them.
    assert!(tick(&state, at(21, 5)));
    gate_released().await;
    let scheduled = current_update_progress(&root);
    assert_ne!(scheduled.campaign_id, "manual-5m");
    assert_eq!(scheduled.periods, scheduled_periods());
    // Then it is done: no third campaign.
    assert!(!tick(&state, at(21, 10)));
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn fire_loss_busy_gate_then_one_campaign_and_late_start_exits_under_gate() {
    let _serial = crate::test_update_gate::kr().await;
    let root_dir = temp_data_root("fire-loss-gate");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    let state = fixture_engine(&root, None);
    gate_released().await;
    let (release, held) = tokio::sync::oneshot::channel::<()>();
    assert!(crate::backfill_util::spawn_exclusive(&UPDATE_RUNNING, async move {
        let _ = held.await;
    }));
    assert!(tick(&state, at(16, 10)));
    assert_eq!(saved(&root), None, "gate busy: nothing started");
    {
        let observer_root = temp_data_root("fire-loss-observer");
        let observe = super::cal0c_target::status_and_observed(observer_root.as_str());
        tokio::pin!(observe);
        assert!(futures::poll!(&mut observe).is_pending());
    }
    release.send(()).unwrap();
    gate_released().await;
    assert!(tick(&state, at(16, 20)));
    gate_released().await;
    let first = saved(&root).expect("scheduled campaign");
    // A poll that read "not done" before that run finished starts only now.
    assert!(spawn_scheduled_update(state.clone(), "krx".into(), scheduled_periods(), 0, today()));
    gate_released().await;
    assert_eq!(saved(&root), Some(first), "no second campaign");
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn fire_loss_after_next_fire_previous_fire_starts_nothing() {
    let _serial = crate::test_update_gate::kr().await;
    let root_dir = temp_data_root("fire-loss-window");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    let state = fixture_engine(&root, None);
    gate_released().await;
    let next_fire = (today() + Duration::days(1)).and_hms_opt(16, 10, 0).unwrap();
    assert!(!tick(&state, next_fire));
    assert!(!tick(&state, next_fire + Duration::hours(1)));
    gate_released().await;
    assert_eq!(saved(&root), None);
    assert!(!scheduled_done(&root, "krx", today()));
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn fire_loss_nxt_starts_after_krx_holds_gate_past_midnight() {
    let _serial = crate::test_update_gate::kr().await;
    let root_dir = temp_data_root("fire-loss-nxt");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    let state = fixture_engine(&root, None);
    let nxt_tick = |now| scheduled_fire_tick(&state, "nxt", &scheduled_periods(), 0, today(), now, (20, 30));
    gate_released().await;
    // A long KRX campaign holds the shared gate from before 20:30 past 23:30.
    let (krx_done, krx_running) = tokio::sync::oneshot::channel::<()>();
    assert!(crate::backfill_util::spawn_exclusive(&UPDATE_RUNNING, async move {
        let _ = krx_running.await;
    }));
    assert!(nxt_tick(at(20, 30)));
    assert!(nxt_tick(at(23, 35)), "still owed after 23:30");
    assert_eq!(saved(&root), None);
    // KRX finishes at 00:30; the next NXT poll starts the scheduled run.
    krx_done.send(()).unwrap();
    gate_released().await;
    let after_midnight = (today() + Duration::days(1)).and_hms_opt(0, 35, 0).unwrap();
    assert!(nxt_tick(after_midnight));
    gate_released().await;
    let p = current_update_progress(&root);
    assert_eq!(p.venues, vec!["nxt".to_string()]);
    assert_eq!(p.periods, scheduled_periods());
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn fire_loss_admitted_run_with_save_failure_is_retried() {
    let _serial = crate::test_update_gate::kr().await;
    let root_dir = temp_data_root("fire-loss-save-error");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    let state = fixture_engine(&root, None);
    // A read-only checkpoint directory makes the admitted run's save fail, so
    // the run returns an error after admission.
    use std::os::unix::fs::PermissionsExt;
    let dir = update_progress_path(&root).parent().unwrap().to_path_buf();
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o555)).unwrap();
    gate_released().await;
    assert!(tick(&state, at(16, 10)));
    gate_released().await;
    assert_eq!(saved(&root), None);
    assert!(!scheduled_done(&root, "krx", today()), "error leaves no done marker");
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(tick(&state, at(16, 15)));
    gate_released().await;
    assert_eq!(current_update_progress(&root).periods, scheduled_periods());
    assert!(scheduled_done(&root, "krx", today()));
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn fire_loss_manual_d_only_run_leaves_no_done_marker() {
    let _serial = crate::test_update_gate::kr().await;
    let root_dir = temp_data_root("fire-loss-manual");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    let state = fixture_engine(&root, None);
    let manual = run_krx(&root, fixture_now(), &mut FixtureExecutor::default()).await.unwrap();
    assert_eq!(manual.periods, d());
    gate_released().await;
    assert!(tick(&state, at(21, 0)), "scheduled request still owed");
    gate_released().await;
    let scheduled = current_update_progress(&root);
    assert_ne!(scheduled.campaign_id, manual.campaign_id);
    assert_eq!(scheduled.periods, scheduled_periods());
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn fire_loss_finished_scheduled_run_stops_polling() {
    let _serial = crate::test_update_gate::kr().await;
    let root_dir = temp_data_root("fire-loss-done");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    let state = fixture_engine(&root, None);
    gate_released().await;
    assert!(tick(&state, at(16, 10)));
    gate_released().await;
    let first = saved(&root).expect("scheduled campaign");
    assert!(!tick(&state, at(16, 15)));
    gate_released().await;
    assert_eq!(saved(&root), Some(first));
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn fire_loss_drained_campaign_resumes_same_day_other_stops_start_fresh() {
    let root_dir = temp_data_root("fire-loss-resume");
    let root = root_dir.as_str().to_owned();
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
