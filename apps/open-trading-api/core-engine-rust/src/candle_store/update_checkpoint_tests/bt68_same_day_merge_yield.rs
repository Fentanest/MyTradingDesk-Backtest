//! BT #68: cooperative same-day venue merge yield (20:10 KRX -> 20:30 NXT),
//! crash-safe boot/resume of the yielded checkpoint, and secondary starvation
//! prevention order for same-day merged manifests.
use super::*;

/// Executor whose `block_key` coordinate parks until the test releases it.
#[derive(Clone)]
struct YieldExec {
    calls: Arc<Mutex<Vec<String>>>,
    block_key: Option<String>,
    started: Arc<tokio::sync::Notify>,
    release: Arc<tokio::sync::Semaphore>,
}
impl YieldExec {
    fn new(block_key: Option<&str>) -> Self {
        Self {
            calls: Default::default(),
            block_key: block_key.map(str::to_string),
            started: Default::default(),
            release: Arc::new(tokio::sync::Semaphore::new(0)),
        }
    }
    fn calls(&self) -> Vec<String> {
        self.calls.lock().unwrap().clone()
    }
}
impl UpdateExecutor for YieldExec {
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
            if self.block_key.as_deref() == Some(task.key.as_str()) {
                self.started.notify_one();
                self.release.acquire().await.expect("gate").forget();
            }
            Ok(UpdateProviderSuccess::Complete {
                rows: 1,
                proof_ids: vec![task.code.clone()],
            })
        })
    }
}

fn d() -> Vec<String> {
    vec!["D".to_string()]
}
fn fire() -> NaiveDate {
    fixture_now().with_timezone(&crate::util::kst_offset()).date_naive()
}
fn kst(hour: u32, minute: u32) -> chrono::NaiveDateTime {
    fire().and_hms_opt(hour, minute, 0).unwrap()
}
fn sched(root: &str) -> Value {
    crate::backfill_util::scheduler_status("kr", root)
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
fn settled(p: &UpdateProgress, venue: &str, symbol: &str) -> bool {
    p.coordinates.values().any(|c| {
        c.venue.eq_ignore_ascii_case(venue)
            && c.symbol == symbol
            && c.timeframe == "D"
            && c.execution_state == UpdateExecutionState::Settled
    })
}

#[tokio::test]
async fn bt68_krx_live_run_yields_for_same_day_nxt_merge_and_both_fires_complete() {
    let _serial = crate::test_update_gate::kr().await;
    let root_dir = temp_data_root("bt68-merge-yield");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    let state = fixture_engine(&root, None);
    write_master(&root, &["000001", "000002", "000003"]);
    let fire_date = fire();
    write_nxt_roster(
        &root,
        &fire_date.format("%Y%m%d").to_string(),
        &["000001", "000002"],
    );

    // A live same-day KRX run holds UPDATE_RUNNING; coordinate 2 parks in flight.
    let krx_exec = YieldExec::new(Some("krx:000002:D"));
    let krx_for_run = krx_exec.clone();
    let root_for_run = root.clone();
    assert!(crate::backfill_util::spawn_exclusive(
        &UPDATE_RUNNING,
        async move {
            let mut exec = krx_for_run;
            let mut admitted = false;
            run_update_admitted(
                &root_for_run,
                vec!["krx".into()],
                d(),
                0,
                fixture_now(),
                fixture_timing(),
                &mut exec,
                &mut admitted,
                Some(fire_date),
            )
            .await
            .unwrap();
        }
    ));
    krx_exec.started.notified().await;
    let krx_campaign = sched(&root)["active_campaign_id"]
        .as_str()
        .expect("active campaign")
        .to_string();
    assert!(!krx_campaign.is_empty());
    assert_eq!(sched(&root)["active_target_date"], fire_date.to_string());

    // 20:30 NXT fire: the same-day KRX run is asked to checkpoint and yield.
    let step = scheduled_fire_step(&state, "nxt", &d(), 0, fire_date, kst(20, 30), (20, 30));
    assert!(matches!(step, FireStep::WaitRelease));
    let status = sched(&root);
    assert_eq!(status["last_deferred"]["reason"], "merging_same_day");
    assert_eq!(status["last_deferred"]["venue"], "nxt");
    assert_eq!(
        status["last_deferred"]["active_campaign_id"],
        krx_campaign.as_str()
    );
    assert_eq!(
        status["last_deferred"]["active_target_date"],
        fire_date.to_string()
    );
    assert!(
        status["last_takeover"].is_null(),
        "same-day merge is not an overdue takeover"
    );
    assert_eq!(status["takeover_requested"], false);
    assert_eq!(status["merge_yield_requested"], true);
    assert_eq!(status["active_venues"], serde_json::json!(["krx"]));
    assert!(!scheduled_done(&root, "krx", fire_date));
    assert!(!scheduled_done(&root, "nxt", fire_date));

    krx_exec.release.add_permits(1);
    released().await;
    let yielded = parallel_update::load(&root).unwrap();
    assert_eq!(yielded.campaign_id, krx_campaign);
    assert_eq!(yielded.target_date, fire_date.to_string());
    assert_eq!(yielded.venues, ["krx"]);
    assert_eq!(yielded.stopped_because, "yielded:same_day_merge");
    assert!(!yielded.running && yielded.retry_pending);
    assert!(!yielded.execution_settled && !yielded.coverage_complete);
    assert_eq!((yielded.total, yielded.done), (3, 2));
    assert_eq!(
        krx_exec.calls(),
        ["krx:000001:D", "krx:000002:D"],
        "no new coordinate starts after the yield request"
    );
    assert!(settled(&yielded, "krx", "000001"));
    assert!(settled(&yielded, "krx", "000002"));
    assert!(!settled(&yielded, "krx", "000003"));
    let krx_coordinates: Vec<(String, Value)> = yielded
        .coordinates
        .iter()
        .filter(|(_, state)| state.execution_state == UpdateExecutionState::Settled)
        .map(|(id, state)| (id.clone(), serde_json::to_value(state).unwrap()))
        .collect();
    assert_eq!(krx_coordinates.len(), 2);

    // Yielded work is neither a finished scheduled fire nor a done venue.
    assert!(!scheduled_run_finished(true, Some(&yielded), "krx", &d()));
    assert!(!scheduled_run_finished(true, Some(&yielded), "nxt", &d()));
    if scheduled_run_finished(true, Some(&yielded), "krx", &d()) {
        mark_campaign_venues_done(&root, "krx", &yielded, fire_date);
    }
    assert!(!scheduled_done(&root, "krx", fire_date));
    assert!(!scheduled_done(&root, "nxt", fire_date));

    // The NXT fire now acquires the just-released gate and extends the campaign.
    let nxt_exec = YieldExec::new(Some("nxt:000002:D"));
    let nxt_for_run = nxt_exec.clone();
    let root_for_merge = root.clone();
    let (tx, rx) = tokio::sync::oneshot::channel();
    assert!(
        crate::backfill_util::spawn_exclusive(&UPDATE_RUNNING, async move {
            let mut exec = nxt_for_run;
            let mut admitted = false;
            let result = run_update_admitted(
                &root_for_merge,
                vec!["nxt".into()],
                d(),
                0,
                fixture_now() + Duration::minutes(20),
                fixture_timing(),
                &mut exec,
                &mut admitted,
                Some(fire_date),
            )
            .await;
            let _ = tx.send((admitted, result));
        }),
        "NXT must acquire the released update gate"
    );
    nxt_exec.started.notified().await;

    // Polling KRX while the merged campaign runs must not trigger another yield.
    let krx_poll = scheduled_fire_step(&state, "krx", &d(), 0, fire_date, kst(20, 40), (20, 10));
    assert!(matches!(krx_poll, FireStep::Poll));
    let status = sched(&root);
    assert_eq!(status["active_campaign_id"], krx_campaign.as_str());
    assert_eq!(status["active_venues"], serde_json::json!(["krx", "nxt"]));
    assert_eq!(status["last_deferred"]["venue"], "krx");
    assert_eq!(status["last_deferred"]["reason"], "gate_busy");
    assert_eq!(status["takeover_requested"], false);
    assert_eq!(
        status["merge_yield_requested"], false,
        "an already merged venue never requests another yield"
    );
    assert!(status["last_takeover"].is_null());

    nxt_exec.release.add_permits(1);
    let (admitted, result) = tokio::time::timeout(std::time::Duration::from_secs(20), rx)
        .await
        .expect("merged NXT run finished")
        .expect("merge result channel");
    released().await;
    assert!(admitted);
    let merged = result.unwrap();
    assert_eq!(merged.campaign_id, krx_campaign, "one campaign for the trading day");
    assert_eq!(merged.venues, ["krx", "nxt"]);
    assert_eq!(merged.target_date, fire_date.to_string());
    assert_eq!((merged.total, merged.done), (5, 5));
    assert!(
        merged.stopped_because.starts_with("settled"),
        "{}",
        merged.stopped_because
    );
    assert_eq!(
        nxt_exec.calls(),
        ["krx:000003:D", "nxt:000001:D", "nxt:000002:D"],
        "already-settled KRX coordinates are not re-run; the remaining KRX daily leg stays first"
    );
    for (id, before) in &krx_coordinates {
        let after = merged
            .coordinates
            .get(id)
            .unwrap_or_else(|| panic!("preserved KRX coordinate {id}"));
        assert_eq!(
            &serde_json::to_value(after).unwrap(),
            before,
            "settled KRX coordinate {id} must stay byte-identical"
        );
    }
    assert!(settled(&merged, "krx", "000001") && settled(&merged, "krx", "000002"));
    assert!(settled(&merged, "nxt", "000001") && settled(&merged, "nxt", "000002"));

    let finished = scheduled_run_finished(admitted, Some(&merged), "nxt", &d());
    assert!(finished);
    if finished {
        mark_campaign_venues_done(&root, "nxt", &merged, fire_date);
    }
    assert!(
        scheduled_done(&root, "krx", fire_date),
        "the merged campaign finished KRX's fire too"
    );
    assert!(scheduled_done(&root, "nxt", fire_date));
    assert!(!scheduled_fire_tick(&state, "krx", &d(), 0, fire_date, kst(20, 45), (20, 10)));
    assert!(!scheduled_fire_tick(&state, "nxt", &d(), 0, fire_date, kst(20, 45), (20, 30)));
    assert!(sched(&root)["last_takeover"].is_null());
}

#[test]
fn yielded_same_day_merge_checkpoint_boots_both_venue_fires() {
    let fire_date = fire();
    let progress = UpdateProgress {
        running: false,
        target_date: fire_date.to_string(),
        venues: vec!["krx".into()],
        stopped_because: "yielded:same_day_merge".into(),
        ..Default::default()
    };
    let now = kst(21, 0);
    assert_eq!(
        scheduled_boot_fire(&progress, "krx", now, (20, 10)),
        Some(fire_date)
    );
    assert_eq!(
        scheduled_boot_fire(&progress, "nxt", now, (20, 30)),
        Some(fire_date),
        "the later venue whose fire asked for the merge also recovers"
    );
    let next_day = fire_date + Duration::days(1);
    let next_evening = next_day.and_hms_opt(21, 0, 0).unwrap();
    assert_eq!(
        scheduled_boot_fire(&progress, "krx", next_evening, (20, 10)),
        Some(next_day)
    );
    assert_eq!(
        scheduled_boot_fire(&progress, "nxt", next_evening, (20, 30)),
        Some(next_day)
    );
}

#[tokio::test]
async fn krx_restart_on_yielded_same_day_merge_checkpoint_resumes_settled_campaign() {
    let _serial = crate::test_update_gate::kr().await;
    let root_dir = temp_data_root("bt68-merge-yield-resume");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    write_master(&root, &["000001", "000002"]);
    let fire_date = fire();
    let mut exec = FixtureExecutor::default();
    let mut admitted = false;
    let first = run_update_admitted(
        &root,
        vec!["krx".into()],
        d(),
        0,
        fixture_now(),
        fixture_timing(),
        &mut exec,
        &mut admitted,
        Some(fire_date),
    )
    .await
    .unwrap();
    assert!(
        first.stopped_because.starts_with("settled"),
        "{}",
        first.stopped_because
    );
    assert_eq!(first.total, 2);
    let campaign = first.campaign_id.clone();
    let coordinates_before = serde_json::to_value(&first.coordinates).unwrap();

    // The checkpoint a process kill leaves right after the cooperative yield.
    let mut yielded = parallel_update::load(&root).unwrap();
    assert_eq!(yielded.campaign_id, campaign);
    yielded.running = false;
    yielded.stopped_because = "yielded:same_day_merge".into();
    yielded.retry_pending = true;
    yielded.execution_settled = false;
    yielded.coverage_complete = false;
    save_update_progress(&root, &yielded).unwrap();

    exec.calls.clear();
    let mut admitted_again = false;
    let resumed = run_update_admitted(
        &root,
        vec!["krx".into()],
        d(),
        0,
        fixture_now() + Duration::minutes(5),
        fixture_timing(),
        &mut exec,
        &mut admitted_again,
        Some(fire_date),
    )
    .await
    .unwrap();
    assert!(admitted_again);
    assert_eq!(
        resumed.campaign_id, campaign,
        "KRX restart resumes the yielded campaign instead of replacing it"
    );
    assert_eq!(resumed.venues, ["krx"]);
    assert_eq!(resumed.target_date, fire_date.to_string());
    assert_eq!((resumed.total, resumed.done), (2, 2));
    assert!(
        resumed.stopped_because.starts_with("settled"),
        "{}",
        resumed.stopped_because
    );
    assert!(
        exec.calls.is_empty(),
        "settled KRX coordinates must not re-run: {:?}",
        exec.calls
    );
    assert_eq!(
        serde_json::to_value(&resumed.coordinates).unwrap(),
        coordinates_before
    );
}

#[test]
fn priority_order_keeps_krx_daily_first_and_runs_nxt_before_krx_for_minute_and_period_legs() {
    let periods = ["D", "1m", "W", "M", "Y"];
    let mut tasks: Vec<UpdateTask> = periods
        .iter()
        .flat_map(|period| {
            ["krx", "nxt"].into_iter().map(move |venue| {
                task(&format!("{venue}:000001:{period}"))
            })
        })
        .collect();
    prioritize_daily_family(&mut tasks);
    assert_eq!(
        tasks.iter().map(|task| task.key.as_str()).collect::<Vec<_>>(),
        [
            "krx:000001:D",
            "nxt:000001:D",
            "nxt:000001:1m",
            "krx:000001:1m",
            "nxt:000001:M",
            "nxt:000001:W",
            "nxt:000001:Y",
            "krx:000001:M",
            "krx:000001:W",
            "krx:000001:Y",
        ]
    );
    assert!(update_venue_rank("D", "krx") < update_venue_rank("D", "nxt"));
    assert!(update_venue_rank("1m", "nxt") < update_venue_rank("1m", "krx"));
    assert!(update_venue_rank("W", "nxt") < update_venue_rank("W", "krx"));
}

#[test]
fn merge_same_day_venues_keeps_settled_prefix_and_secondary_starvation_venue_order() {
    let root_dir = temp_data_root("bt68-merge-order");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    write_master(&root, &["000001", "000002"]);
    crate::candle_due::fixtures::write_ledgers_for_venues(
        &root,
        &["000001", "000002"],
        &["krx", "nxt"],
    );
    let fire_date = fire();
    write_nxt_roster(
        &root,
        &fire_date.format("%Y%m%d").to_string(),
        &["000001", "000002"],
    );
    let periods: Vec<String> = ["D", "1m", "W", "M", "Y"]
        .into_iter()
        .map(str::to_string)
        .collect();
    let codes = ["000001", "000002"];
    let krx_tasks: Vec<UpdateTask> = codes
        .iter()
        .flat_map(|code| {
            periods
                .iter()
                .map(move |period| task(&format!("krx:{code}:{period}")))
        })
        .collect();
    let mut progress = UpdateProgress {
        target_date: fire_date.to_string(),
        venues: vec!["krx".into()],
        periods: periods.clone(),
        campaign_id: "bt68-merge-order-campaign".into(),
        coordinate_checkpoint: true,
        total: krx_tasks.len(),
        denominator: Some(crate::candle_due::Denominator {
            frozen_at: fixture_now().to_rfc3339(),
            universe_hash: String::new(),
            roster_hashes: BTreeMap::new(),
            listing_validity_hash: String::new(),
            coordinates_hash: String::new(),
            coordinates_count: krx_tasks.len(),
        }),
        ..Default::default()
    };
    progress.frozen_work_ref = crate::candle_due::freeze_work(&root, &krx_tasks).unwrap();
    let settled_task = task("krx:000001:D");
    let settled_id = coordinate_id(&progress, &settled_task);
    progress.coordinates.insert(
        settled_id,
        UpdateCoordinateState {
            venue: "krx".into(),
            symbol: "000001".into(),
            timeframe: "D".into(),
            bucket_id: task_bucket_id(&progress, &settled_task),
            execution_state: UpdateExecutionState::Settled,
            ..Default::default()
        },
    );

    merge_same_day_venues(
        &root,
        &mut progress,
        &["nxt".to_string()],
        &periods,
        fixture_now(),
        false,
    )
    .unwrap();
    let order: Vec<String> = progress
        .frozen_tasks
        .iter()
        .map(|task| task.key.clone())
        .collect();
    assert_eq!(
        order,
        [
            // Already-settled coordinates stay in the settled prefix.
            "krx:000001:D",
            // Unsettled D: krx before nxt.
            "krx:000002:D",
            "nxt:000001:D",
            "nxt:000002:D",
            // Unsettled 1m: smaller nxt venue before krx.
            "nxt:000001:1m",
            "nxt:000002:1m",
            "krx:000001:1m",
            "krx:000002:1m",
            // W/M/Y: nxt venue group before krx venue group.
            "nxt:000001:M",
            "nxt:000001:W",
            "nxt:000001:Y",
            "nxt:000002:M",
            "nxt:000002:W",
            "nxt:000002:Y",
            "krx:000001:M",
            "krx:000001:W",
            "krx:000001:Y",
            "krx:000002:M",
            "krx:000002:W",
            "krx:000002:Y",
        ]
    );
    let thawed: Vec<UpdateTask> =
        crate::candle_due::thaw_work(&root, &progress.frozen_work_ref).unwrap();
    assert_eq!(
        thawed.iter().map(|task| task.key.clone()).collect::<Vec<_>>(),
        order,
        "frozen manifest and its denominator hash cover the same order"
    );
    let denominator = progress.denominator.as_ref().unwrap();
    assert_eq!(denominator.coordinates_count, order.len());
    assert_eq!(denominator.coordinates_hash, progress.frozen_work_ref);
}
