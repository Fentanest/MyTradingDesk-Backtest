use super::*;
mod fix2;
mod fix3;
use std::sync::atomic::AtomicUsize;
use std::time::{Duration as StdDuration, Instant};

#[derive(Clone)]
struct ParallelFixture {
    keys: usize,
    calls: Arc<Mutex<Vec<String>>>,
    active: Arc<AtomicUsize>,
    peak: Arc<AtomicUsize>,
    hold_first: bool,
    breaker_first: bool,
    write_then_hold: bool,
    delay: StdDuration,
    root: String,
}
impl ParallelFixture {
    fn new(root: &str, keys: usize) -> Self {
        Self {
            keys,
            calls: Default::default(),
            active: Default::default(),
            peak: Default::default(),
            hold_first: false,
            breaker_first: false,
            write_then_hold: false,
            delay: StdDuration::from_millis(30),
            root: root.into(),
        }
    }
}
struct Active(Arc<AtomicUsize>);
impl Drop for Active {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}
impl UpdateExecutor for ParallelFixture {
    fn fork(&self) -> Option<Self> {
        Some(self.clone())
    }
    fn fixture_keys(&self) -> usize {
        self.keys
    }
    fn target_row_stored(&self, _: &str, _: &UpdateTask, _: &str) -> bool {
        true
    }
    fn execute<'a>(
        &'a mut self,
        task: &'a UpdateTask,
        provider: UpdateProvider,
        _: &'a str,
    ) -> Pin<
        Box<
            dyn Future<Output = std::result::Result<UpdateProviderSuccess, UpdateAttemptError>>
                + Send
                + 'a,
        >,
    > {
        Box::pin(async move {
            assert_eq!(provider, UpdateProvider::Kis);
            self.calls.lock().unwrap().push(task.key.clone());
            let n = self.active.fetch_add(1, Ordering::SeqCst) + 1;
            self.peak.fetch_max(n, Ordering::SeqCst);
            let _active = Active(self.active.clone());
            if self.breaker_first && task.code == "000001" {
                tokio::time::sleep(StdDuration::from_millis(30)).await;
                return Err(fixture_error(
                    UpdateErrorKind::Global,
                    "provider_global",
                    "fixture breaker",
                ));
            }
            if self.write_then_hold {
                let rows = attributed(&self.root, task);
                let permit = crate::series_ledger_store::legacy_write(&self.root).unwrap();
                crate::candle_wal::commit(
                    &permit,
                    &self.root,
                    &csv_path(&self.root, &task.venue, &task.period, &task.code),
                    &rows,
                )
                .unwrap();
                std::future::pending::<()>().await;
            }
            if self.hold_first && task.code == "000001" {
                std::future::pending::<()>().await;
            }
            tokio::time::sleep(self.delay).await;
            Ok(UpdateProviderSuccess::Complete {
                rows: 1,
                proof_ids: vec![task.code.clone()],
            })
        })
    }
}
fn mk2_fixture_date() -> chrono::NaiveDate {
    use chrono::Datelike;
    // Must stay older than the 30-day default daily update window and inside
    // the 89-day KIS cursor window, so one page completes the range (KST days,
    // independent of the host TZ).
    let today_kst = Utc::now().with_timezone(&crate::util::kst_offset()).date_naive();
    let mut d = today_kst - chrono::Duration::days(45);
    while d.weekday().number_from_monday() > 5 {
        d -= chrono::Duration::days(1);
    }
    d
}
fn attributed(root: &str, task: &UpdateTask) -> Vec<crate::candle_csv::Row> {
    let path = csv_path(root, &task.venue, &task.period, &task.code);
    use chrono::Datelike;
    let fixture_date = mk2_fixture_date();
    let ts = Utc
        .with_ymd_and_hms(fixture_date.year(), fixture_date.month(), fixture_date.day(), 0, 0, 0)
        .unwrap()
        .timestamp();
    let ymd = fixture_date.format("%Y%m%d").to_string();
    let raw = format!("{{\"fixture\":\"{}\"}}", task.code);
    crate::candle_provenance::attribute_with(
        root,
        &crate::candle_wal::coordinate(root, &path).unwrap(),
        &[Candle::new(ts, 100., 101., 99., 100., 10.)],
        &task.period,
        vec![crate::candle_ingestion::ProviderProof {
            provider: "ls".into(),
            endpoint_tr: "t8451".into(),
            request_date_start: ymd.clone(),
            request_date_end: ymd.clone(),
            request_hash: hex::encode(Sha256::digest(task.code.as_bytes())),
            response_hash: hex::encode(Sha256::digest(raw.as_bytes())),
            raw_response: raw,
            end_proof: Some(crate::candle_ingestion::EndProof::TrContN),
            ..Default::default()
        }],
    )
    .unwrap()
}
fn setup(root: &str, count: usize) -> (UpdateProgress, Vec<UpdateTask>) {
    let tasks = (1..=count)
        .map(|i| task(&format!("krx:{i:06}:D")))
        .collect::<Vec<_>>();
    let mut p = UpdateProgress {
        running: true,
        campaign_id: "mk2-campaign".into(),
        target_date: mk2_fixture_date().format("%Y-%m-%d").to_string(),
        total: count,
        ..Default::default()
    };
    p.frozen_work_ref = crate::candle_due::freeze_work(root, &tasks).unwrap();
    parallel_update::migrate(&mut p, &tasks, 0);
    save_update_progress(root, &p).unwrap();
    (p, tasks)
}
// Fixture delays and collection windows use the runtime-local clock; host
// scheduling and synchronous checkpoint IO must not consume virtual deadlines.
#[tokio::test(start_paused = true)]
async fn mk2_out_of_order_crash_keeps_a_and_does_not_repeat_b() {
    let root_dir = temp_data_root("mk2-prefix");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    let (mut p, tasks) = setup(&root, 2);
    let mut exec = ParallelFixture::new(&root, 2);
    exec.hold_first = true;
    assert!(tokio::time::timeout(
        StdDuration::from_millis(150),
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
    let mut disk = current_update_progress(&root);
    assert_eq!(disk.done, 0);
    assert_eq!(disk.next_key, tasks[0].key);
    assert_eq!(disk.settled_count, 1);
    assert_eq!(
        disk.coordinates[&coordinate_id(&disk, &tasks[1])].proof_ids,
        vec!["000002"]
    );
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
    assert_eq!(disk.done, 2);
    assert_eq!(disk.settled_count, 2);
    assert_eq!(disk.coverage_counts["complete_kis"], 2);
    let calls = exec.calls.lock().unwrap();
    assert_eq!(calls.iter().filter(|s| **s == tasks[0].key).count(), 2);
    assert_eq!(calls.iter().filter(|s| **s == tasks[1].key).count(), 1);
    assert_eq!(exec.active.load(Ordering::SeqCst), 0);
}
#[tokio::test(start_paused = true)]
async fn mk2_wal_commit_before_checkpoint_recovers_exact_intent_without_second_save() {
    let root_dir = temp_data_root("mk2-wal");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    let (mut p, tasks) = setup(&root, 1);
    let mut exec = ParallelFixture::new(&root, 1);
    exec.write_then_hold = true;
    assert!(tokio::time::timeout(
        StdDuration::from_millis(100),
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
    let path = csv_path(&root, "krx", "D", "000001");
    let before = crate::candle_wal::file_commit_generation(&path);
    let mut disk = current_update_progress(&root);
    assert_eq!(disk.done, 0);
    exec.write_then_hold = false;
    exec.keys = 0; // WAL recovery cannot depend on provider health.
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
    assert_eq!(disk.done, 1);
    assert_eq!(disk.settled_count, 1);
    assert_eq!(exec.calls.lock().unwrap().len(), 1);
    assert_eq!(crate::candle_wal::file_commit_generation(&path), before);
    assert_eq!(crate::candle_csv::read(&path).unwrap().len(), 1);
    // The same canonical bytes from a different attempt cannot settle a task.
    assert!(!crate::candle_wal::collection_committed(&root, &path, "other-intent").unwrap());
}
#[tokio::test(start_paused = true)]
async fn mk2_shared_health_cap_one_is_serial_zero_sends_none() {
    for keys in [0, 1, 2] {
        let root_dir = temp_data_root(&format!("mk2-cap-{keys}"));
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        let (mut p, tasks) = setup(&root, 4);
        let exec = ParallelFixture::new(&root, keys);
        let timing = UpdateTiming {
            window: Some(StdDuration::from_millis(if keys == 0 { 30 } else { 2000 })),
            ..fixture_timing()
        };
        parallel_update::run(&root, &mut p, &tasks, &exec, &timing, tokio::time::Instant::now().into_std())
            .await
            .unwrap();
        assert_eq!(exec.peak.load(Ordering::SeqCst), keys);
        if keys == 0 {
            assert!(exec.calls.lock().unwrap().is_empty());
            assert_eq!(p.done, 0);
        } else {
            assert_eq!(p.done, 4);
        }
    }
    let root_dir = temp_data_root("mk2-shared");
    let root = root_dir.as_str().to_owned();
    std::fs::create_dir_all(&root).unwrap();
    let updater = collection_gate::try_enter(&root, "D", 2, 2).unwrap();
    let backfill = collection_gate::try_enter(&root, "D", 2, 2).unwrap();
    assert!(collection_gate::try_enter(&root, "D", 2, 2).is_none());
    assert!(collection_gate::try_enter(&root, "1m", 2, 2).is_none()); // global cap, even another TR
    drop(updater);
    drop(backfill);
    assert!(collection_gate::try_enter(&root, "D", 0, 2).is_none());
    let one = collection_gate::try_enter(&root, "D", 1, 4).unwrap();
    assert!(collection_gate::try_enter(&root, "1m", 1, 4).is_none());
    drop(one);
}
#[tokio::test(start_paused = true)]
async fn mk2_window_closes_with_two_inflight_drains_and_stops_dispatch() {
    let root_dir = temp_data_root("mk2-drain");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    let (mut p, tasks) = setup(&root, 5);
    let mut exec = ParallelFixture::new(&root, 2);
    exec.delay = StdDuration::from_millis(400);
    let timing = UpdateTiming {
        window: Some(StdDuration::from_millis(200)),
        ..fixture_timing()
    };
    let mut run = Box::pin(parallel_update::run(
        &root, &mut p, &tasks, &exec, &timing, tokio::time::Instant::now().into_std(),
    ));
    for _ in 0..100_000 {
        if exec.calls.lock().unwrap().len() == 2 {
            break;
        }
        assert!(futures::poll!(&mut run).is_pending());
        tokio::task::yield_now().await;
    }
    assert_eq!(exec.calls.lock().unwrap().len(), 2, "both legs entered before expiry");
    assert_eq!(exec.active.load(Ordering::SeqCst), 2);
    tokio::time::advance(StdDuration::from_millis(200)).await;
    assert!(futures::poll!(&mut run).is_pending(), "expiry must drain active legs");
    assert_eq!(exec.calls.lock().unwrap().len(), 2, "no dispatch after expiry");
    assert_eq!(exec.active.load(Ordering::SeqCst), 2);
    tokio::time::advance(StdDuration::from_millis(200)).await;
    run.await.unwrap();
    assert_eq!(exec.calls.lock().unwrap().len(), 2);
    assert_eq!(exec.active.load(Ordering::SeqCst), 0);
    assert_eq!(p.done, 2);
    assert_eq!(p.settled_count, 2);
    assert_eq!(p.stopped_because, "window_exceeded");
    assert_eq!(current_update_progress(&root).done, 2);
}
#[test]
fn mk2_legacy_checkpoint_migration_preserves_identity_targets_and_budgets() {
    let root_dir = temp_data_root("mk2-legacy");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    let (mut p, tasks) = setup(&root, 3);
    p.coordinate_checkpoint = false;
    let id = coordinate_id(&p, &tasks[1]);
    let mut exception = p.coordinates[&id].clone();
    exception.ls_attempts = 2;
    exception.kis_attempts = 1;
    exception.manual_retry_total_remaining = Some(7);
    p.coordinates.clear();
    p.coordinates.insert(id.clone(), exception.clone());
    p.done = 1;
    p.next_key = tasks[1].key.clone();
    p.frozen_work_ref = crate::candle_due::freeze_work(&root, &tasks).unwrap();
    let frozen = p.frozen_work_ref.clone();
    let campaign = p.campaign_id.clone();
    let target = p.target_date.clone();
    save_update_progress(&root, &p).unwrap();
    let mut disk = current_update_progress(&root);
    let thawed: Vec<UpdateTask> =
        crate::candle_due::thaw_work(&root, &disk.frozen_work_ref).unwrap();
    parallel_update::migrate(&mut disk, &thawed, 1);
    assert_eq!(disk.done, 1);
    assert_eq!(disk.settled_count, 1);
    assert_eq!(disk.campaign_id, campaign);
    assert_eq!(disk.target_date, target);
    assert_eq!(disk.frozen_work_ref, frozen);
    assert_eq!(
        serde_json::to_value(&disk.coordinates[&id]).unwrap(),
        serde_json::to_value(exception).unwrap()
    );
    parallel_update::migrate(&mut disk, &thawed, 3); // new cursor never overrides coordinate authority
    assert_eq!(disk.done, 1);
    assert_eq!(disk.settled_count, 1);
}
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn mk2_worker_checkpoint_collision_preserves_both_coordinates() {
    let root_dir = temp_data_root("mk2-checkpoint");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    let (mut p, tasks) = setup(&root, 12);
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
    let disk = current_update_progress(&root);
    assert_eq!(disk.done, 12);
    assert_eq!(disk.settled_count, 12);
    for task in &tasks {
        assert_eq!(
            disk.coordinates[&coordinate_id(&disk, task)].proof_ids,
            vec![task.code.clone()]
        );
    }
    assert_eq!(exec.calls.lock().unwrap().len(), 12);
}

async fn provider(
    root: &str,
    keys: usize,
) -> (
    Arc<EngineState>,
    Arc<AtomicUsize>,
    Arc<AtomicUsize>,
    tokio::task::JoinHandle<()>,
    tokio::sync::mpsc::UnboundedReceiver<usize>,
    Arc<tokio::sync::Semaphore>,
) {
    // Unit 2: KIS stock pages always read the bad-row state (boot runs ensure_migrated).
    crate::provider_bad_rows::tests::initialize(root);
    // Each HTTP handler reports entry, then waits for an explicit test release.
    let (entered, requests) = tokio::sync::mpsc::unbounded_channel();
    let release = Arc::new(tokio::sync::Semaphore::new(0));
    let gate = release.clone();
    let sends = Arc::new(AtomicUsize::new(0));
    let active = Arc::new(AtomicUsize::new(0));
    let peak = Arc::new(AtomicUsize::new(0));
    let seen = sends.clone();
    let high = peak.clone();
    let app=axum::Router::new().route("/v2/capabilities",axum::routing::get(move || async move {
        axum::Json(serde_json::json!({"key_pool":"v1","trs":{"t8451":{"unique_keys":keys,"healthy_keys":keys}}}))
    })).route("/v2/execute", axum::routing::post(|| async { panic!("LS KR ingestion must send zero"); #[allow(unreachable_code)] "" }))
    .route("/internal/candle-ingestion/domestic-equity/:code",axum::routing::get(move |axum::extract::Query(q):axum::extract::Query<BTreeMap<String,String>>| {
        let seen=seen.clone();let active=active.clone();let high=high.clone();
        let entered=entered.clone();let gate=gate.clone();async move {
            let request=seen.fetch_add(1,Ordering::SeqCst)+1;
            let n=active.fetch_add(1,Ordering::SeqCst)+1; high.fetch_max(n,Ordering::SeqCst);
            let _guard=Active(active);
            let _ = entered.send(request);
            gate.acquire().await.unwrap().forget();
            let ymd = mk2_fixture_date().format("%Y%m%d").to_string();
            let rows:Vec<Value> = if q["from"].as_str() <= ymd.as_str() && q["to"].as_str() >= ymd.as_str() { vec![serde_json::json!({"stck_bsop_date":ymd,"stck_oprc":"100","stck_hgpr":"101","stck_lwpr":"99","stck_clpr":"100","acml_vol":"10"})] } else { vec![] };
            let raw=serde_json::json!({"rt_cd":"0","output2":rows}).to_string();
            axum::Json(serde_json::json!({"request":q,"raw_response":raw,"response_sha256":crate::candle_csv::sha(raw.as_bytes())}))
        }
    }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (
        fixture_engine_with_gateway(
            root,
            Some(crate::ls_rest::LsAuth::test_fixture_at(&format!(
                "http://{address}"
            ))),
            &format!("http://{address}"),
        ),
        sends,
        peak,
        server,
        requests,
        release,
    )
}
#[tokio::test]
async fn mk2_production_updater_and_backfill_same_coordinate_share_writer() {
    // Exercise both ownership orders; neither path may reserve capacity while
    // waiting for the other's coordinate, nor acquire the coordinate twice.
    for updater_first in [false, true] {
        let root_dir = temp_data_root("mk2-writer");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        let (state, sends, peak, server, mut entered, release) = provider(&root, 1).await;
        let (mut p, tasks) = setup(&root, 1);
        let executor = ProductionUpdateExecutor {
            state: &state,
            allow_rebase: true,
            max_physical_attempts: None,
        };
        let lock = collection_gate::coordinate_lock(&root, "krx", "D", "000001");
        let held = lock.lock().await;
        let timing = fixture_timing();
        let mut update = Box::pin(parallel_update::run(
            &root, &mut p, &tasks, &executor, &timing, Instant::now(),
        ));
        let mut backfill = Box::pin(backfill_symbol_period(&state, "krx", "000001", "D"));
        assert!(futures::poll!(&mut update).is_pending());
        assert!(futures::poll!(&mut backfill).is_pending());
        assert_eq!(sends.load(Ordering::SeqCst), 0, "held coordinate forbids sends");
        if updater_first {
            // Cancel the queued coordinate waiter before selecting this order.
            drop(backfill);
            backfill = Box::pin(backfill_symbol_period(&state, "krx", "000001", "D"));
        }
        drop(held);
        if updater_first {
            // The updater was waiting on the gate notification/refresh timer,
            // not the coordinate mutex. Wake it before polling the competitor.
            collection_gate::changed(&root).notify_waiters();
            assert!(futures::poll!(&mut update).is_pending());
        } else {
            assert!(futures::poll!(&mut backfill).is_pending());
        }
        assert!(lock.try_lock().is_err(), "selected consumer must own the coordinate before its peer is polled");
        let mut work = Box::pin(async { tokio::join!(update, backfill) });
        tokio::select! {
            result = &mut work => panic!("completed before first HTTP release: {result:?}"),
            request = entered.recv() => assert_eq!(request, Some(1)),
        }
        assert!(lock.try_lock().is_err(), "first writer retains coordinate over HTTP");
        assert!(futures::poll!(&mut work).is_pending());
        assert_eq!(collection_gate::control(&root, "status").unwrap()["inflight"], 1);
        assert_eq!(sends.load(Ordering::SeqCst), 1);
        release.add_permits(1);
        let (update, backfill) = loop {
            tokio::select! {
                result = &mut work => break result,
                request = entered.recv() => {
                    request.expect("provider remains alive");
                    assert_eq!(peak.load(Ordering::SeqCst), 1);
                    release.add_permits(1);
                }
            }
        };
        drop(work);
        update.unwrap();
        assert_eq!(backfill.unwrap(), 1);
        assert_eq!(p.done, 1);
        assert_eq!(peak.load(Ordering::SeqCst), 1);
        assert!(lock.try_lock().is_ok());
        assert_eq!(collection_gate::control(&root, "status").unwrap()["inflight"], 0);
        let rows = crate::candle_csv::read(&csv_path(&root, "krx", "D", "000001")).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].source, "kis");
        println!("writer updater_first={updater_first}: pages={} done={} peak=1", sends.load(Ordering::SeqCst), p.done);
        server.abort();
    }
}
#[tokio::test]
async fn mk2_zero_health_production_capabilities_only_no_execute() {
    let root_dir = temp_data_root("mk2-zero-http");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    let (state, sends, _, server, _, release) = provider(&root, 0).await;
    release.add_permits(1);
    let (mut p, tasks) = setup(&root, 1);
    let executor = ProductionUpdateExecutor {
        state: &state,
        allow_rebase: true,
        max_physical_attempts: None,
    };
    let timing = fixture_timing();
    parallel_update::run(&root, &mut p, &tasks, &executor, &timing, Instant::now())
        .await
        .unwrap();
    assert_eq!(sends.load(Ordering::SeqCst), 1);
    assert_eq!(p.done, 1);
    assert!(p
        .coordinates
        .values()
        .all(|s| s.ls_attempts == 0 && s.kis_attempts == 1));
    server.abort();
}
#[tokio::test]
async fn mk2_full_campaign_old_checkpoint_resumes_with_frozen_work() {
    let root_dir = temp_data_root("mk2-full-resume");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    write_master(&root, &["000001", "000002", "000003"]);
    let mut initial = FixtureExecutor::default();
    let mut p = run_update_with_executor(
        &root,
        vec!["krx".into()],
        vec!["W".into()],
        0,
        fixture_now(),
        fixture_timing(),
        &mut initial,
    )
    .await
    .unwrap();
    p.running = true;
    p.done = 1;
    p.next_key = "krx:000002:W".into();
    p.execution_counts.insert("settled".into(), 1);
    p.coverage_counts.insert("complete_ls".into(), 1);
    p.coordinates.clear();
    let campaign = p.campaign_id.clone();
    let frozen = p.frozen_work_ref.clone();
    let target = p.target_date.clone();
    let denominator = serde_json::to_value(&p.denominator).unwrap();
    save_update_progress(&root, &p).unwrap();
    write_master(&root, &["000001", "999999"]); // live universe changes cannot alter frozen work
    let mut exec = ParallelFixture::new(&root, 2);
    let result = run_update_with_executor(
        &root,
        vec!["nxt".into()],
        vec!["D".into()],
        0,
        fixture_now() + Duration::days(1),
        fixture_timing(),
        &mut exec,
    )
    .await
    .unwrap();
    assert_eq!(result.total, 3);
    assert_eq!(result.done, 3);
    assert_eq!(result.settled_count, 3);
    assert_eq!(result.campaign_id, campaign);
    assert_eq!(result.frozen_work_ref, frozen);
    assert_eq!(result.target_date, target);
    assert_eq!(result.venues, ["krx"]);
    assert_eq!(result.periods, ["W"]);
    assert_eq!(serde_json::to_value(&result.denominator).unwrap(), denominator);
    assert_eq!(exec.calls.lock().unwrap().iter().cloned().collect::<BTreeSet<_>>(),
        BTreeSet::from(["krx:000002:W".into(), "krx:000003:W".into()]));
}

#[tokio::test]
async fn mk2_production_parallel_health_and_provenance_are_per_coordinate() {
    for keys in [1, 2] {
        let root_dir = temp_data_root(&format!("mk2-real-{keys}"));
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        let (state, sends, peak, server, mut entered, release) = provider(&root, keys).await;
        let (mut p, tasks) = setup(&root, 3);
        let executor = ProductionUpdateExecutor {
            state: &state,
            allow_rebase: true,
            max_physical_attempts: None,
        };
        let timing = fixture_timing();
        let run = parallel_update::run(&root, &mut p, &tasks, &executor, &timing, Instant::now());
        let (result, ()) = tokio::join!(run, async {
            for _ in 0..3 { entered.recv().await.expect("three coordinate entries"); }
            assert_eq!(peak.load(Ordering::SeqCst), 3);
            release.add_permits(3);
        });
        result.unwrap();
        assert_eq!(p.done, 3);
        assert_eq!(p.settled_count, 3);
        assert_eq!(sends.load(Ordering::SeqCst), 3);
        assert_eq!(peak.load(Ordering::SeqCst), 3); // core cap; numbered KIS key pacing belongs to gateway
        let mut ids = BTreeSet::new();
        for task in &tasks {
            let path = csv_path(&root, &task.venue, &task.period, &task.code);
            let rows = crate::candle_csv::read(&path).unwrap();
            assert_eq!(rows.len(), 1);
            let coord = crate::candle_wal::coordinate(&root, &path).unwrap();
            crate::candle_provenance::verify(&root, &coord, &rows).unwrap();
            let proof: Value = serde_json::from_slice(
                &std::fs::read(crate::candle_provenance::path(&root, &rows[0].proof_id)).unwrap(),
            )
            .unwrap();
            assert_eq!(proof["coordinate"], coord);
            ids.insert(rows[0].proof_id.clone());
            assert_eq!(crate::candle_wal::file_commit_generation(&path), 1);
        }
        assert_eq!(ids.len(), 3);
        server.abort();
    }
}

#[tokio::test(start_paused = true)]
async fn mk2_breaker_drains_peer_without_dispatching_tail() {
    let root_dir = temp_data_root("mk2-breaker");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    let (mut p, tasks) = setup(&root, 5);
    let mut exec = ParallelFixture::new(&root, 2);
    exec.breaker_first = true;
    exec.delay = StdDuration::from_millis(100);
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
    assert_eq!(exec.calls.lock().unwrap().len(), 2);
    assert_eq!(exec.active.load(Ordering::SeqCst), 0);
    assert_eq!(p.done, 0);
    assert_eq!(p.settled_count, 1);
    assert_eq!(p.stopped_because, "provider_breaker");
    assert_eq!(
        p.coordinates[&coordinate_id(&p, &tasks[1])].execution_state,
        UpdateExecutionState::Settled
    );
    assert_eq!(p.coordinates[&coordinate_id(&p, &tasks[2])].ls_attempts, 0);
}

#[tokio::test(start_paused = true)]
async fn mk2_busy_coordinate_does_not_block_other_coordinates() {
    let root_dir = temp_data_root("mk2-locked-prefix");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    let (mut p, tasks) = setup(&root, 2);
    let exec = ParallelFixture::new(&root, 1);
    let lock = collection_gate::coordinate_lock(&root, "krx", "D", "000001");
    let guard = lock.lock().await;
    let timing = fixture_timing();
    let mut run = Box::pin(parallel_update::run(
        &root,
        &mut p,
        &tasks,
        &exec,
        &timing,
        Instant::now(),
    ));
    assert!(
        tokio::time::timeout(StdDuration::from_millis(150), &mut run)
            .await
            .is_err()
    );
    let disk = current_update_progress(&root);
    assert_eq!(disk.done, 0);
    assert_eq!(disk.settled_count, 1);
    assert_eq!(*exec.calls.lock().unwrap(), vec![tasks[1].key.clone()]);
    drop(guard);
    run.await.unwrap();
    assert_eq!(p.done, 2);
    assert_eq!(exec.calls.lock().unwrap().len(), 2);
}
#[tokio::test(start_paused = true)]
async fn mk2_drain_finishing_entire_campaign_is_completion_not_retry() {
    let root_dir = temp_data_root("mk2-full-drain");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    let (mut p, tasks) = setup(&root, 2);
    let mut exec = ParallelFixture::new(&root, 2);
    exec.delay = StdDuration::from_millis(400);
    let timing = UpdateTiming {
        window: Some(StdDuration::from_millis(200)),
        ..fixture_timing()
    };
    let mut run = Box::pin(parallel_update::run(
        &root, &mut p, &tasks, &exec, &timing, tokio::time::Instant::now().into_std(),
    ));
    for _ in 0..100_000 {
        if exec.calls.lock().unwrap().len() == 2 {
            break;
        }
        assert!(futures::poll!(&mut run).is_pending());
        tokio::task::yield_now().await;
    }
    assert_eq!(exec.calls.lock().unwrap().len(), 2, "both legs entered before expiry");
    assert_eq!(exec.active.load(Ordering::SeqCst), 2);
    tokio::time::advance(StdDuration::from_millis(200)).await;
    assert!(futures::poll!(&mut run).is_pending(), "expiry must drain active legs");
    assert_eq!(exec.calls.lock().unwrap().len(), 2, "no dispatch after expiry");
    assert_eq!(exec.active.load(Ordering::SeqCst), 2);
    tokio::time::advance(StdDuration::from_millis(200)).await;
    run.await.unwrap();
    assert_eq!(p.done, 2);
    assert_eq!(p.settled_count, 2);
    assert!(p.stopped_because.is_empty());
}

#[tokio::test]
async fn mk2_manual_recompletion_projects_counts_instead_of_double_credit() {
    let root_dir = temp_data_root("mk2-manual-count");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    let (mut p, tasks) = setup(&root, 2);
    let settled_at = format!("{}T10:00:00Z", mk2_fixture_date().format("%Y-%m-%d"));
    settle_task(
        &mut p,
        &tasks[0],
        UpdateCoverageState::MissingRetryable,
        "ls",
        &[],
        &settled_at,
    );
    settle_task(
        &mut p,
        &tasks[1],
        UpdateCoverageState::CompleteKis,
        "ls",
        &[],
        &settled_at,
    );
    parallel_update::project(&mut p, &tasks);
    assert_eq!(p.settled_count, 2);
    let id = coordinate_id(&p, &tasks[0]);
    let state = p.coordinates.get_mut(&id).unwrap();
    state.manual_retry_id = Some("manual-mk2".into());
    state.manual_retry_ls_remaining = Some(24);
    state.manual_retry_kis_remaining = Some(3);
    state.manual_retry_total_remaining = Some(27);
    save_update_progress(&root, &p).unwrap();
    let mut exec = FixtureExecutor::default();
    run_one_update_task(
        &root,
        &mut p,
        &tasks[0],
        &mut exec,
        &fixture_timing(),
        Instant::now(),
    )
    .await
    .unwrap();
    save_update_progress(&root, &p).unwrap();
    let disk = current_update_progress(&root);
    assert_eq!(disk.done, 2);
    assert_eq!(disk.settled_count, 2);
    assert_eq!(disk.coverage_counts["complete_kis"], 2);
    assert_eq!(disk.coordinates[&id].manual_retry_total_remaining, Some(26));
}

mod fix1;
