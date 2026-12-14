//! BT #131: an overdue campaign yields to the next scheduled fire (checkpoint kept),
//! a same-day run is never preempted, expired crash checkpoints are not resumed,
//! and a proven closed day (`NotExpected`) drops D/1m while a missing calendar
//! never blocks collection (DEGATE).
use super::*;
use std::sync::atomic::AtomicUsize;

/// Executor whose `block_key` coordinate parks until the test releases it.
#[derive(Clone)]
struct Gx {
    calls: Arc<Mutex<Vec<String>>>,
    block_key: Option<String>,
    started: Arc<tokio::sync::Notify>,
    release: Arc<tokio::sync::Semaphore>,
    count: Arc<AtomicUsize>,
}
impl Gx {
    fn new(block_key: Option<&str>) -> Self {
        Self {
            calls: Default::default(),
            block_key: block_key.map(str::to_string),
            started: Default::default(),
            release: Arc::new(tokio::sync::Semaphore::new(0)),
            count: Default::default(),
        }
    }
    fn calls(&self) -> Vec<String> {
        self.calls.lock().unwrap().clone()
    }
}
impl UpdateExecutor for Gx {
    fn fork(&self) -> Option<Self> {
        Some(self.clone())
    }
    fn fixture_keys(&self) -> usize {
        1
    }
    fn target_row_stored(&self, _: &str, _: &UpdateTask, _: &str) -> bool {
        true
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
            self.calls.lock().unwrap().push(task.key.clone());
            self.count.fetch_add(1, Ordering::SeqCst);
            if self.block_key.as_deref() == Some(task.key.as_str()) {
                self.started.notify_one();
                self.release.acquire().await.expect("gate").forget();
            }
            Ok(UpdateProviderSuccess::Complete { rows: 1, proof_ids: vec![task.code.clone()] })
        })
    }
}

fn krx() -> Vec<String> {
    vec!["krx".to_string()]
}
fn d() -> Vec<String> {
    vec!["D".to_string()]
}
fn fire() -> NaiveDate {
    fixture_now().with_timezone(&crate::util::kst_offset()).date_naive()
}
fn yesterday_now() -> DateTime<Utc> {
    fixture_now() - Duration::days(1)
}
fn kst(hour: u32, minute: u32) -> chrono::NaiveDateTime {
    fire().and_hms_opt(hour, minute, 0).unwrap()
}
async fn released() {
    tokio::time::timeout(std::time::Duration::from_secs(10), async {
        while update_is_running() {
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("update gate released");
}
fn sched(root: &str) -> Value {
    crate::backfill_util::scheduler_status("kr", root)
}
/// Hold UPDATE_RUNNING with a production-shaped admitted run on `exec`.
fn hold_gate(root: &str, venues: &[&str], now: DateTime<Utc>, exec: Gx) {
    let root = root.to_string();
    let venues: Vec<String> = venues.iter().map(|v| v.to_string()).collect();
    assert!(crate::backfill_util::spawn_exclusive(&UPDATE_RUNNING, async move {
        let mut exec = exec;
        let mut admitted = false;
        run_update_admitted(
            &root, venues, vec!["D".into()], 0, now, fixture_timing(), &mut exec, &mut admitted, None,
        )
        .await
        .unwrap();
    }));
}

#[tokio::test]
async fn bt131_overdue_campaign_preempted_preserving_checkpoint_and_next_fire_starts() {
    let _serial = crate::test_update_gate::kr().await;
    let root_dir = temp_data_root("bt131-preempt");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    let state = fixture_engine(&root, None);
    write_master(&root, &["000001", "000002", "000003"]);
    let old = Gx::new(Some("krx:000002:D"));
    hold_gate(&root, &["krx"], yesterday_now(), old.clone());
    old.started.notified().await; // coordinate 1 settled, coordinate 2 is in flight
    let old_campaign = sched(&root)["active_campaign_id"].as_str().unwrap().to_string();
    assert_eq!(sched(&root)["active_target_date"], (fire() - Duration::days(1)).to_string());

    // The next fire arrives while the old campaign holds the gate.
    let step = scheduled_fire_step(&state, "krx", &d(), 0, fire(), kst(21, 0), (20, 10));
    assert!(matches!(step, FireStep::WaitRelease));
    assert_eq!(sched(&root)["takeover_requested"], true);
    assert_eq!(sched(&root)["last_deferred"]["reason"], "preempting_overdue");
    old.release.add_permits(1);
    released().await;

    let saved_old = parallel_update::load(&root).unwrap();
    assert_eq!(saved_old.campaign_id, old_campaign);
    assert_eq!(saved_old.stopped_because, "superseded:next_scheduled_fire");
    assert!(!saved_old.running && saved_old.retry_pending && !saved_old.execution_settled);
    assert_eq!(old.calls(), ["krx:000001:D", "krx:000002:D"], "no new coordinate after the request");
    let settled = |id: &str| saved_old.coordinates.values().any(|c| c.symbol == id
        && c.execution_state == UpdateExecutionState::Settled);
    assert!(settled("000001") && settled("000002"), "in-flight work drained and kept");
    // The scheduled-run completion rule must not mark a superseded campaign done.
    assert!(!scheduled_run_finished(true, Some(&saved_old), "krx", &d()));
    let mut settled_copy = saved_old.clone();
    settled_copy.stopped_because = "settled_coverage_complete".into();
    assert!(scheduled_run_finished(true, Some(&settled_copy), "krx", &d()));
    settled_copy.stopped_because = "collectors_paused".into();
    assert!(!scheduled_run_finished(true, Some(&settled_copy), "krx", &d()));
    assert!(!scheduled_run_finished(false, Some(&saved_old), "krx", &d()));

    // The next fire now starts its own campaign and the takeover is reported complete.
    let fresh = Gx::new(None);
    let mut exec = fresh.clone();
    let mut admitted = false;
    let new = run_update_admitted(
        &root, krx(), d(), 0, fixture_now(), fixture_timing(), &mut exec, &mut admitted, Some(fire()),
    )
    .await
    .unwrap();
    assert_ne!(new.campaign_id, old_campaign);
    assert_eq!(new.target_date, fire().to_string());
    let status = sched(&root);
    assert_eq!(status["last_takeover"]["superseded_campaign_id"], old_campaign.as_str());
    assert!(status["last_takeover"]["completed_at"].is_string());
    assert_eq!(status["takeover_requested"], false);
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn bt131_same_day_running_campaign_not_preempted_and_deferral_visible_in_status() {
    let _serial = crate::test_update_gate::kr().await;
    let root_dir = temp_data_root("bt131-same-day");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    let state = fixture_engine(&root, None);
    write_master(&root, &["000001", "000002"]);
    write_nxt_roster(&root, &fire().format("%Y%m%d").to_string(), &["000001"]);
    let krx_run = Gx::new(Some("krx:000002:D"));
    hold_gate(&root, &["krx"], fixture_now(), krx_run.clone());
    krx_run.started.notified().await;

    let step = scheduled_fire_step(&state, "nxt", &d(), 0, fire(), kst(21, 0), (20, 30));
    assert!(matches!(step, FireStep::Poll));
    let status = sched(&root);
    assert_eq!(status["takeover_requested"], false, "a same-day run is never preempted");
    assert_eq!(status["last_deferred"]["reason"], "gate_busy");
    assert_eq!(status["last_deferred"]["venue"], "nxt");
    krx_run.release.add_permits(1);
    released().await;
    let first = parallel_update::load(&root).unwrap();
    assert!(first.stopped_because.starts_with("settled"), "{}", first.stopped_because);

    let mut e = Gx::new(None);
    let merged = run_update_with_executor(
        &root, vec!["nxt".into()], d(), 0, fixture_now() + Duration::minutes(20), fixture_timing(), &mut e,
    )
    .await
    .unwrap();
    assert_eq!(merged.campaign_id, first.campaign_id, "same-day merge extends the campaign");
    assert_eq!(merged.venues, ["krx", "nxt"]);
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn bt131_boot_recovery_supersedes_expired_running_checkpoint() {
    let _serial = crate::test_update_gate::kr().await;
    let root_dir = temp_data_root("bt131-boot");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    write_master(&root, &["000001"]);
    let yesterday = fire() - Duration::days(1);
    let mut e = Gx::new(None);
    let mut crashed = run_update_with_executor(
        &root, krx(), d(), 0, yesterday_now(), fixture_timing(), &mut e,
    )
    .await
    .unwrap();
    crashed.running = true; // process died mid-run
    crashed.stopped_because.clear();
    save_update_progress(&root, &crashed).unwrap();

    assert!(!is_checkpoint_superseded_at(&crashed, kst(20, 9)));
    assert!(is_checkpoint_superseded_at(&crashed, kst(20, 10)));
    let same_day = UpdateProgress { target_date: fire().to_string(), ..crashed.clone() };
    assert!(!is_checkpoint_superseded_at(&same_day, kst(22, 0)), "today's crash still resumes");
    // The scheduler starts the latest fire for an expired checkpoint, on every venue.
    assert_eq!(scheduled_boot_fire(&crashed, "krx", kst(21, 0), (20, 10)), Some(fire()));
    assert_eq!(scheduled_boot_fire(&crashed, "nxt", kst(21, 0), (20, 30)), Some(fire()));
    assert_eq!(scheduled_boot_fire(&same_day, "krx", kst(21, 0), (20, 10)), None);

    assert!(!supersede_expired_checkpoint(&root, kst(20, 9)));
    assert!(parallel_update::load(&root).unwrap().running);
    assert!(supersede_expired_checkpoint(&root, kst(21, 0)));
    let converted = parallel_update::load(&root).unwrap();
    assert!(!converted.running && converted.retry_pending);
    assert_eq!(converted.stopped_because, "superseded:next_scheduled_fire");
    assert_eq!(converted.campaign_id, crashed.campaign_id);
    assert_eq!(
        serde_json::to_value(&converted.coordinates).unwrap(),
        serde_json::to_value(&crashed.coordinates).unwrap()
    );
    assert_eq!(converted.target_date, yesterday.to_string());
    // Order contract: once converted first, the scheduler reads `superseded` and
    // starts the latest fire for every venue.
    assert_eq!(scheduled_boot_fire(&converted, "krx", kst(21, 0), (20, 10)), Some(fire()));
    assert_eq!(scheduled_boot_fire(&converted, "nxt", kst(21, 0), (20, 30)), Some(fire()));
    // A legacy checkpoint without venues is judged with the default venues.
    let legacy = UpdateProgress { venues: vec![], ..crashed.clone() };
    assert!(is_checkpoint_superseded_at(&legacy, kst(20, 10)));
    assert!(!is_checkpoint_superseded_at(&legacy, kst(20, 9)));

    // A scheduled fire never resumes a still-`running` expired checkpoint either.
    save_update_progress(&root, &crashed).unwrap();
    let mut exec = Gx::new(None);
    let mut admitted = false;
    let fresh = run_update_admitted(
        &root, krx(), d(), 0, fixture_now(), fixture_timing(), &mut exec, &mut admitted, Some(fire()),
    )
    .await
    .unwrap();
    assert_ne!(fresh.campaign_id, crashed.campaign_id);
    assert_eq!(fresh.target_date, fire().to_string());
    assert!(sched(&root)["last_takeover"]["completed_at"].is_string());
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn bt131_closed_day_not_expected_skips_daily_and_minute_keeps_wmy_and_degate_calendar_missing() {
    let _serial = crate::test_update_gate::kr().await;
    let root_dir = temp_data_root("bt131-closed");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    write_master(&root, &["000001"]);
    let day = fire().format("%Y%m%d").to_string();

    // (a) a confirmed closed day: no D call, boundary_not_due.
    set_calendar_state(&root, &day, "confirmed_closed");
    let mut e = Gx::new(None);
    let closed = run_update_with_executor(
        &root, krx(), d(), 0, fixture_now(), fixture_timing(), &mut e,
    )
    .await
    .unwrap();
    assert_eq!(closed.stopped_because, "boundary_not_due");
    assert_eq!((closed.total, closed.done), (0, 0));
    assert!(e.calls().is_empty(), "closed day made provider calls: {:?}", e.calls());

    // The filter drops D and every minute leg but never W/M/Y, for both call sites.
    let plan = crate::candle_due::BoundaryPlan::load(
        &root, update_session("krx"), "krx", fire(), fixture_now(),
    );
    assert!(matches!(plan.decisions.get("D"), Some(crate::candle_due::Decision::NotExpected { .. })));
    let mut progress = UpdateProgress::default();
    progress.boundary_plans.insert("krx".into(), plan);
    let mut tasks: Vec<UpdateTask> =
        ["krx:000001:D", "krx:000001:1m", "krx:000001:W", "krx:000001:M"].iter().map(|k| task(k)).collect();
    drop_closed_daily_family(&progress, &mut tasks);
    assert_eq!(tasks.iter().map(|t| t.key.as_str()).collect::<Vec<_>>(), ["krx:000001:W", "krx:000001:M"]);

    // (b) calendar file missing: DEGATE — D still runs.
    std::fs::remove_file(Path::new(&root).join("shared/market-calendar/market-ledger.json")).unwrap();
    let mut missing = Gx::new(None);
    let ran = run_update_with_executor(
        &root, krx(), d(), 0, fixture_now() + Duration::minutes(1), fixture_timing(), &mut missing,
    )
    .await
    .unwrap();
    assert_eq!(missing.calls(), ["krx:000001:D"], "{}", ran.stopped_because);
    let plan = crate::candle_due::BoundaryPlan::load(
        &root, update_session("krx"), "krx", fire(), fixture_now(),
    );
    assert!(!matches!(plan.decisions.get("D"), Some(crate::candle_due::Decision::NotExpected { .. })));
    let mut progress = UpdateProgress::default();
    progress.boundary_plans.insert("krx".into(), plan);
    let mut tasks = vec![task("krx:000001:D"), task("krx:000001:1m")];
    drop_closed_daily_family(&progress, &mut tasks);
    assert_eq!(tasks.len(), 2, "no verdict, no exclusion");
    std::fs::remove_dir_all(root).unwrap();
}

/// Boot recovery must settle the expired checkpoint BEFORE the scheduler starts:
/// both read `_update.json`, and a late conversion would overwrite a fire that
/// already started and delete its coordinate journals.
#[test]
fn bt131_main_converts_expired_checkpoint_before_starting_the_scheduler() {
    let main = include_str!("../../main.rs");
    let supersede = main.find("candle_store::supersede_expired_checkpoint(").expect("supersede call");
    let scheduler = main.find("candle_store::spawn_daily_updater(").expect("scheduler start");
    let resume = main.find("candle_store::spawn_update(").expect("main resume");
    assert!(supersede < scheduler, "expired checkpoint must be converted before the scheduler starts");
    assert!(scheduler < resume, "resume of an unexpired crash stays after the scheduler start");
}

// NXT calendars need an official import to be provable closed, so the closed
// venue added by the merge is KRX (the NXT-first campaign covers the day already).
#[tokio::test]
async fn bt131_merge_of_a_closed_day_venue_adds_no_daily_or_minute_work() {
    let _serial = crate::test_update_gate::kr().await;
    let root_dir = temp_data_root("bt131-merge-closed");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    write_master(&root, &["000001", "000002"]);
    let day = fire().format("%Y%m%d").to_string();
    write_nxt_roster(&root, &day, &["000001"]);
    let mut e = Gx::new(None);
    let first = run_update_with_executor(
        &root, vec!["nxt".into()], d(), 0, fixture_now(), fixture_timing(), &mut e,
    )
    .await
    .unwrap();
    assert_eq!(first.total, 1);
    set_calendar_state(&root, &day, "confirmed_closed");
    let before_calls = e.calls().len();
    let merged = run_update_with_executor(
        &root, krx(), d(), 0, fixture_now() + Duration::minutes(20), fixture_timing(), &mut e,
    )
    .await
    .unwrap();
    assert_eq!(merged.campaign_id, first.campaign_id);
    assert_eq!(merged.venues, ["krx", "nxt"]);
    assert_eq!(merged.daily_targets["krx"].today, "closed");
    assert_eq!(merged.total, first.total, "no KRX coordinate was added");
    assert_eq!(
        merged.denominator.as_ref().unwrap().coordinates_count,
        first.denominator.as_ref().unwrap().coordinates_count
    );
    assert_eq!(e.calls().len(), before_calls, "no provider call for the closed venue");
    assert_eq!(
        serde_json::to_value(&merged.coordinates).unwrap(),
        serde_json::to_value(&first.coordinates).unwrap(),
        "existing coordinates are untouched"
    );
    std::fs::remove_dir_all(root).unwrap();
}
