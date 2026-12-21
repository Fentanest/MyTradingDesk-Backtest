//! BT #68: KR throughput — backfill pause/resume + bounded parallelism, same-day
//! KRX→NXT campaign merge (producer == consumer), retry-wait slot release and the
//! coordinate-record read cache.
use super::*;
use std::sync::atomic::AtomicUsize;
use std::time::{Duration as StdDuration, Instant};

#[derive(Clone)]
struct Fx {
    keys: usize,
    calls: Arc<Mutex<Vec<String>>>,
    fail_once: Arc<Mutex<HashSet<String>>>,
    global_fail: Arc<Mutex<HashSet<String>>>,
}
impl Fx {
    fn new(keys: usize) -> Self {
        Self { keys, calls: Default::default(), fail_once: Default::default(), global_fail: Default::default() }
    }
}
impl UpdateExecutor for Fx {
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
            if self.global_fail.lock().unwrap().contains(&task.key) {
                return Err(fixture_error(
                    UpdateErrorKind::Global,
                    "provider_global",
                    "fixture breaker",
                ));
            }
            if self.fail_once.lock().unwrap().remove(&task.key) {
                return Err(fixture_error(
                    UpdateErrorKind::Transient,
                    "provider_transient",
                    "fixture transient",
                ));
            }
            Ok(UpdateProviderSuccess::Complete { rows: 1, proof_ids: vec![task.code.clone()] })
        })
    }
}

// A coordinate in retry wait must give back its slot: with ONE shared slot the
// peer completes while the first coordinate waits for its persisted retry time.
#[tokio::test]
async fn retry_wait_releases_slot_and_peer_overtakes() {
    let root_dir = temp_data_root("bt68-retry-wait");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    let tasks = vec![task("krx:000001:D"), task("krx:000002:D")];
    let mut p = UpdateProgress {
        running: true,
        campaign_id: "bt68-retry".into(),
        target_date: "2026-09-04".into(),
        total: 2,
        ..Default::default()
    };
    p.frozen_work_ref = crate::candle_due::freeze_work(&root, &tasks).unwrap();
    parallel_update::migrate(&mut p, &tasks, 0);
    save_update_progress(&root, &p).unwrap();
    let exec = Fx::new(1);
    exec.fail_once.lock().unwrap().insert("krx:000001:D".into());
    let timing = UpdateTiming {
        transient_retry: [StdDuration::from_millis(300); 2],
        ..fixture_timing()
    };
    let begun = Instant::now();
    parallel_update::run(&root, &mut p, &tasks, &exec, &timing, begun).await.unwrap();
    assert_eq!(p.done, 2);
    assert!(p.stopped_because.is_empty(), "{}", p.stopped_because);
    assert_eq!(
        *exec.calls.lock().unwrap(),
        ["krx:000001:D", "krx:000002:D", "krx:000001:D"],
        "the peer must overtake the waiting coordinate on the single slot"
    );
    assert!(begun.elapsed() >= StdDuration::from_millis(300), "the retry still honours its delay");
}

fn codes(count: usize) -> Vec<String> {
    (1..=count).map(|n| format!("{n:06}")).collect()
}
fn borrowed(codes: &[String]) -> Vec<&str> {
    codes.iter().map(String::as_str).collect()
}
fn names(values: &[String]) -> Vec<&str> {
    values.iter().map(String::as_str).collect()
}

// Production scale: 4,308 KRX + 601 NXT. The NXT fire (20:30) on the SAME KST day
// extends the KRX campaign (20:10) instead of replacing it, and every consumer of
// `_update.json` reads the merged campaign with one definition.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn same_day_nxt_fire_extends_krx_campaign_at_production_scale_and_consumers_agree() {
    let _serial = crate::test_update_gate::kr().await;
    let root_dir = temp_data_root("bt68-merge");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    let all = codes(4308);
    let today = fixture_now().with_timezone(&crate::util::kst_offset()).format("%Y%m%d").to_string();
    let nxt_codes = all[..601].to_vec();

    // KRX 20:10 fire: a real run on a small master creates the campaign (plans,
    // denominator, proofs); it is then widened to the production KRX universe with
    // every KRX coordinate settled. (A full-size KRX run costs ~3 coordinates/s in
    // this debug build because `parallel_update::run` clones and re-projects the
    // whole checkpoint per completion — reported separately, not the object here.)
    write_master(&root, &["000001", "000002"]);
    let exec = Fx::new(4);
    let mut krx_exec = exec.clone();
    let mut seeded = run_update_with_executor(
        &root, vec!["krx".into()], vec!["D".into()], 0, fixture_now(), fixture_timing(), &mut krx_exec,
    )
    .await
    .unwrap();
    let mut krx_tasks: Vec<UpdateTask> = all.iter().map(|code| task(&format!("krx:{code}:D"))).collect();
    seeded.denominator.as_mut().unwrap().coordinates_hash = ordered_coordinates_hash(&mut krx_tasks).unwrap();
    seeded.denominator.as_mut().unwrap().coordinates_count = krx_tasks.len();
    seeded.frozen_work_ref = crate::candle_due::freeze_work(&root, &krx_tasks).unwrap();
    seeded.frozen_tasks.clear();
    seeded.coordinates.clear();
    seeded.coordinate_checkpoint = false;
    parallel_update::migrate(&mut seeded, &krx_tasks, krx_tasks.len());
    seeded.total = krx_tasks.len();
    seeded.running = false;
    seeded.stopped_because.clear();
    save_update_progress(&root, &seeded).unwrap();
    exec.calls.lock().unwrap().clear();
    write_master(&root, &borrowed(&all));
    write_nxt_roster(&root, &today, &borrowed(&nxt_codes));
    let first = parallel_update::load(&root).unwrap();
    assert_eq!((first.total, first.done), (4308, 4308));
    let before = parallel_update::load(&root).unwrap();
    let krx_before: BTreeMap<_, _> = before
        .coordinates
        .iter()
        .map(|(id, s)| (id.clone(), serde_json::to_string(s).unwrap()))
        .collect();
    assert_eq!(krx_before.len(), 4308);

    let mut nxt_exec = exec.clone();
    let merged = run_update_with_executor(
        &root,
        vec!["nxt".into()],
        vec!["D".into()],
        0,
        fixture_now() + Duration::minutes(20),
        fixture_timing(),
        &mut nxt_exec,
    )
    .await
    .unwrap();
    let merged = {
        let loaded = parallel_update::load(&root).unwrap();
        assert_eq!(loaded.campaign_id, merged.campaign_id);
        loaded
    };
    assert_eq!(merged.campaign_id, before.campaign_id, "one campaign for the trading day");
    assert_eq!(merged.started_at, before.started_at);
    assert_eq!(names(&merged.venues), ["krx", "nxt"]);
    assert_eq!(merged.total, 4308 + 601);
    assert_eq!(merged.done, merged.total);
    assert_eq!(merged.coordinates.len(), 4308 + 601);
    for key in ["krx", "nxt"] {
        assert!(merged.boundary_plans.contains_key(key), "boundary plan {key}");
        assert!(merged.daily_targets.contains_key(key), "daily target {key}");
    }
    assert!(merged.roster_proof_ids.contains_key("nxt"));
    for (key, value) in &before.roster_proof_ids {
        assert_eq!(merged.roster_proof_ids.get(key), Some(value));
    }
    let denominator = merged.denominator.as_ref().unwrap();
    assert_eq!(denominator.coordinates_count, 4308 + 601);
    // Zero KRX coordinates overwritten.
    let overwritten = krx_before
        .iter()
        .filter(|(id, state)| {
            merged.coordinates.get(*id).map(|s| serde_json::to_string(s).unwrap()).as_ref() != Some(*state)
        })
        .count();
    assert_eq!(overwritten, 0);
    let frozen: Vec<UpdateTask> = crate::candle_due::thaw_work(&root, &merged.frozen_work_ref).unwrap();
    assert_eq!(frozen.len(), 4308 + 601);
    assert_eq!(exec.calls.lock().unwrap().len(), 601, "only the NXT coordinates were fetched");

    // Producer == consumer: the persisted file is read by every consumer path.
    let path = update_progress_path(&root);
    let (checkpoint, _) = crate::ingestion_observability::checkpoint::read(
        &path,
        crate::ingestion_observability::checkpoint::READ_CAP,
    )
    .unwrap_or_else(|failure| panic!("ingestion_checkpoint::read failed: {} {}", failure.0, failure.1));
    assert!(checkpoint.is_object());
    let summary = crate::ingestion_observability::campaign_summary_for_test(&root, "kr_incremental");
    assert!(
        !matches!(
            summary["availability"].as_str(),
            Some("absent" | "malformed_checkpoint" | "inconsistent_checkpoint" | "too_large" | "io_error")
        ),
        "observability summary: {summary}"
    );
    crate::ingestion_coordinates::test_current_retry_descriptors(&root, "kr_incremental")
        .expect("ingestion_coordinates expected-coordinate load");
    for code in ["000001", "004308"] {
        let id = format!("krx:{code}:D");
        assert!(
            !matches!(
                recover_manual_retry(&root, &coordinate_id(&merged, &task(&id)), "none"),
                crate::coordinate_retry::NativeRetryRecovery::Unknown
            ),
            "recover_manual_retry could not read the merged checkpoint"
        );
    }
    let nxt_id = coordinate_id(&merged, &task("nxt:000001:D"));
    assert!(merged.coordinates.contains_key(&nxt_id));

    // Read cache: unchanged coordinate records are not parsed again.
    parallel_update::RECORD_PARSES.store(0, Ordering::SeqCst);
    let first_load = Instant::now();
    let a = parallel_update::load(&root).unwrap();
    let cold = first_load.elapsed();
    let parses_cold = parallel_update::RECORD_PARSES.load(Ordering::SeqCst);
    parallel_update::RECORD_PARSES.store(0, Ordering::SeqCst);
    let second_load = Instant::now();
    let b = parallel_update::load(&root).unwrap();
    let warm = second_load.elapsed();
    assert_eq!(parallel_update::RECORD_PARSES.load(Ordering::SeqCst), 0, "warm load re-parsed records");
    assert_eq!(serde_json::to_string(&a).unwrap(), serde_json::to_string(&b).unwrap());
    eprintln!("BT68 load cold={cold:?} (parses {parses_cold}) warm={warm:?}");
}

// A venue that is already in the campaign never starts a second one, and a paused
// merged campaign resumes as one (no fresh overwrite on a subset request).
#[tokio::test]
async fn paused_merged_campaign_resumes_for_a_subset_request_without_replacement() {
    let _serial = crate::test_update_gate::kr().await;
    let root_dir = temp_data_root("bt68-subset-resume");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    write_master(&root, &["000001", "000002"]);
    let today = fixture_now().with_timezone(&crate::util::kst_offset()).format("%Y%m%d").to_string();
    write_nxt_roster(&root, &today, &["000001"]);
    let mut e = Fx::new(2);
    run_update_with_executor(&root, vec!["krx".into()], vec!["D".into()], 0, fixture_now(), fixture_timing(), &mut e)
        .await
        .unwrap();
    let merged = run_update_with_executor(
        &root, vec!["nxt".into()], vec!["D".into()], 0, fixture_now() + Duration::minutes(20), fixture_timing(), &mut e,
    )
    .await
    .unwrap();
    assert_eq!(names(&merged.venues), ["krx", "nxt"]);
    let mut paused = parallel_update::load(&root).unwrap();
    paused.running = false;
    paused.stopped_because = "collectors_paused".into();
    save_update_progress(&root, &paused).unwrap();
    let resumed = run_update_with_executor(
        &root, vec!["krx".into()], vec!["D".into()], 0, fixture_now() + Duration::minutes(30), fixture_timing(), &mut e,
    )
    .await
    .unwrap();
    assert_eq!(resumed.campaign_id, merged.campaign_id);
    assert_eq!(names(&resumed.venues), ["krx", "nxt"]);
    assert_eq!(resumed.total, 3);
}

fn backfill_root(label: &str, symbols: usize) -> (crate::test_temp::TestTempDir, String) {
    let dir = temp_data_root(label);
    let root = dir.as_str().to_owned();
    let all = codes(symbols);
    write_master(&root, &borrowed(&all));
    (dir, root)
}
// Real-fetch backfill stores rows through the real ledger, so it must not sit on
// the synthetic ledger fixtures `write_master` lays down for planning tests.
fn backfill_root_real_store(label: &str, symbols: usize) -> (crate::test_temp::TestTempDir, String) {
    let dir = temp_data_root(label);
    let root = dir.as_str().to_owned();
    crate::collection_targets::ensure_migrated(&root).expect("collection targets");
    let path = Path::new(&root).join("shared/catalog/kr/symbols.json");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let list: Vec<Symbol> = codes(symbols)
        .into_iter()
        .map(|code| Symbol { name: format!("fixture-{code}"), code, market: "KOSPI".to_string() })
        .collect();
    std::fs::write(path, serde_json::to_vec(&list).unwrap()).unwrap();
    (dir, root)
}

async fn wait_backfill_idle() {
    // Slow host filesystems can spend tens of ms per checkpoint fsync while
    // the remaining legs drain; wait for the background task to release RUNNING.
    for _ in 0..12_000 {
        if !is_running() {
            return;
        }
        tokio::time::sleep(StdDuration::from_millis(10)).await;
    }
    panic!("another backfill kept the process-wide RUNNING flag");
}

// Legs run concurrently: with one coordinate blocked the other workers keep
// finishing legs, and the checkpoint is written in batches, not twice per leg.
#[tokio::test]
async fn backfill_legs_run_in_parallel_and_checkpoint_is_batched() {
    let _serial = crate::test_update_gate::kr().await;
    let legs = 100usize;
    let (_dir, root) = backfill_root("bt68-backfill-parallel", legs);
    let _owner = crate::series_ledger_store::test_owner(&root);
    let state = fixture_engine(&root, None);
    let blocked = collection_gate::coordinate_lock(&root, "krx", "D", "000001");
    let guard = blocked.lock().await;
    TEST_BACKFILL_SAVES_BY_ROOT.lock().unwrap().remove(&root);
    let begun = Instant::now();
    let run = tokio::spawn(run_backfill(state.clone(), vec!["krx".into()], vec!["D".into()], 0, false));
    let mut finished_while_blocked = 0;
    for _ in 0..600 {
        tokio::time::sleep(StdDuration::from_millis(50)).await;
        let progress = current_progress(&root);
        finished_while_blocked = progress.errors + progress.completed.len();
        if finished_while_blocked >= 32 {
            break;
        }
    }
    assert!(
        finished_while_blocked >= 32,
        "other workers must finish legs while one coordinate is blocked ({finished_while_blocked})"
    );
    drop(guard);
    tokio::time::timeout(StdDuration::from_secs(60), run).await.unwrap().unwrap();
    let elapsed = begun.elapsed();
    let saves = *TEST_BACKFILL_SAVES_BY_ROOT.lock().unwrap().get(&root).unwrap();
    eprintln!("BT68 backfill legs={legs} elapsed={elapsed:?} checkpoint_writes={saves} rate={:.1}/s", legs as f64 / elapsed.as_secs_f64());
    assert!(saves < legs, "checkpoint writes ({saves}) must be far below 2 per leg ({})", 2 * legs);
    assert!(load_progress(&root).finished_at.is_some());
}

#[test]
fn legacy_backfill_checkpoint_without_the_new_field_still_loads() {
    let old = r#"{"running":false,"total":1,"done":1,"errors":0,"current":"","periods":["D"],"throttle_ms":1,"started_at":"","updated_at":"","finished_at":"x"}"#;
    let p: BackfillProgress = serde_json::from_str(old).unwrap();
    assert!(!p.paused_resume_pending);
    let _ = AtomicUsize::new(0);
}

fn update_bytes(root: &str) -> Vec<u8> {
    std::fs::read(update_progress_path(root)).unwrap()
}
fn fire_day() -> NaiveDate {
    fixture_now().with_timezone(&crate::util::kst_offset()).date_naive()
}
fn kst_at(hour: u32, minute: u32) -> chrono::NaiveDateTime {
    fire_day().and_hms_opt(hour, minute, 0).unwrap()
}
async fn krx_then_nxt_merged(root: &str, e: &mut Fx) -> UpdateProgress {
    write_master(root, &["000001", "000002"]);
    let today = fixture_now().with_timezone(&crate::util::kst_offset()).format("%Y%m%d").to_string();
    write_nxt_roster(root, &today, &["000001"]);
    run_update_with_executor(root, vec!["krx".into()], vec!["D".into()], 0, fixture_now(), fixture_timing(), e)
        .await
        .unwrap();
    let mut paused = parallel_update::load(root).unwrap();
    paused.running = false;
    paused.stopped_because = "collectors_paused".into();
    save_update_progress(root, &paused).unwrap();
    run_update_with_executor(
        root, vec!["nxt".into()], vec!["D".into()], 0, fixture_now() + Duration::minutes(20), fixture_timing(), e,
    )
    .await
    .unwrap()
}

// B1 (a): KRX was drained, NXT's fire runs first and finishes the merged campaign.
// The campaign covers KRX too, so KRX's own poll must see its fire as done instead
// of starting a single-venue campaign over the merged `_update.json`.
#[tokio::test]
async fn nxt_fire_finishing_a_merged_campaign_completes_krx_fire_and_krx_poll_keeps_the_file() {
    let _serial = crate::test_update_gate::kr().await;
    let root_dir = temp_data_root("bt68-b1-a");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    let state = fixture_engine(&root, None);
    let mut e = Fx::new(2);
    let merged = krx_then_nxt_merged(&root, &mut e).await;
    assert_eq!(names(&merged.venues), ["krx", "nxt"]);
    assert!(!scheduled_done(&root, "krx", fire_day()));
    mark_campaign_venues_done(&root, "nxt", &merged, fire_day());
    assert!(scheduled_done(&root, "nxt", fire_day()));
    assert!(scheduled_done(&root, "krx", fire_day()), "the merged campaign finished KRX's fire too");
    let before = update_bytes(&root);
    assert!(!scheduled_fire_tick(&state, "krx", &["D".to_string()], 0, fire_day(), kst_at(20, 40), (20, 10)));
    assert_eq!(update_bytes(&root), before, "KRX's poll must not replace the merged campaign");
    assert_eq!(parallel_update::load(&root).unwrap().campaign_id, merged.campaign_id);
}

// B1 (b): a merged campaign restarts paused; both venues' boot fires are due.
// Whichever finishes the campaign first closes both fires; the other poll is a
// no-op and the file is never replaced.
#[tokio::test]
async fn merged_paused_restart_converges_to_one_campaign_for_both_venues() {
    let _serial = crate::test_update_gate::kr().await;
    let root_dir = temp_data_root("bt68-b1-b");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    let state = fixture_engine(&root, None);
    let mut e = Fx::new(2);
    let merged = krx_then_nxt_merged(&root, &mut e).await;
    let mut paused = parallel_update::load(&root).unwrap();
    paused.running = false;
    paused.stopped_because = "collectors_paused".into();
    save_update_progress(&root, &paused).unwrap();
    let now = kst_at(21, 30);
    assert_eq!(scheduled_boot_fire(&paused, "krx", now, (20, 10)), Some(fire_day()));
    assert_eq!(scheduled_boot_fire(&paused, "nxt", now, (20, 30)), Some(fire_day()));
    // KRX's poll wins the race and resumes the merged campaign for its request.
    let resumed = run_update_with_executor(
        &root, vec!["krx".into()], vec!["D".into()], 0, fixture_now() + Duration::minutes(40), fixture_timing(), &mut e,
    )
    .await
    .unwrap();
    assert_eq!(resumed.campaign_id, merged.campaign_id);
    assert_eq!(names(&resumed.venues), ["krx", "nxt"]);
    mark_campaign_venues_done(&root, "krx", &resumed, fire_day());
    let before = update_bytes(&root);
    assert!(!scheduled_fire_tick(&state, "nxt", &["D".to_string()], 0, fire_day(), kst_at(21, 35), (20, 30)));
    assert_eq!(update_bytes(&root), before, "NXT's poll must not replace the merged campaign");
}

// B2: a merge that cannot plan the added venue fails BEFORE touching the saved
// campaign, so the previous KRX checkpoint stays exactly as consumers last read it.
#[tokio::test]
async fn merge_that_cannot_plan_the_added_venue_leaves_the_checkpoint_untouched_and_readable() {
    let _serial = crate::test_update_gate::kr().await;
    let root_dir = temp_data_root("bt68-b2");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    write_master(&root, &["000001", "000002"]);
    let today = fixture_now().with_timezone(&crate::util::kst_offset()).format("%Y%m%d").to_string();
    write_nxt_roster(&root, &today, &["000001"]);
    let mut e = Fx::new(2);
    let first = run_update_with_executor(
        &root, vec!["krx".into()], vec!["D".into()], 0, fixture_now(), fixture_timing(), &mut e,
    )
    .await
    .unwrap();
    let before = update_bytes(&root);
    std::fs::write(Path::new(&root).join("shared/catalog/kr/symbols.json"), b"{not json").unwrap();
    let outcome = run_update_with_executor(
        &root, vec!["nxt".into()], vec!["D".into()], 0, fixture_now() + Duration::minutes(20), fixture_timing(), &mut e,
    )
    .await;
    assert!(outcome.is_err(), "an unplannable added venue is a failed (retryable) fire, not a finished one");
    assert_eq!(update_bytes(&root), before, "the KRX campaign must not be rewritten");
    let loaded = parallel_update::load(&root).unwrap();
    assert_eq!((loaded.total, loaded.done), (first.total, first.done));
    let summary = crate::ingestion_observability::campaign_summary_for_test(&root, "kr_incremental");
    assert!(
        !matches!(
            summary["availability"].as_str(),
            Some("absent" | "malformed_checkpoint" | "inconsistent_checkpoint" | "too_large" | "io_error")
        ),
        "{summary}"
    );
}

struct MockGateway {
    url: String,
    hits: Arc<AtomicUsize>,
    peak: Arc<AtomicUsize>,
    server: tokio::task::JoinHandle<()>,
}
struct InFlight(Arc<AtomicUsize>);
impl Drop for InFlight {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}
fn fixture_bar_date() -> NaiveDate {
    let mut day = Utc::now().with_timezone(&crate::util::kst_offset()).date_naive() - Duration::days(45);
    while day.weekday().number_from_monday() > 5 {
        day -= Duration::days(1);
    }
    day
}
// Local KIS gateway answering every domestic-equity page after `delay_ms`.
async fn mock_gateway(delay_ms: u64) -> MockGateway {
    let hits = Arc::new(AtomicUsize::new(0));
    let peak = Arc::new(AtomicUsize::new(0));
    let active = Arc::new(AtomicUsize::new(0));
    let (h, pk, ac) = (hits.clone(), peak.clone(), active.clone());
    let app = axum::Router::new()
        .route(
            "/v2/capabilities",
            axum::routing::get(|| async {
                axum::Json(serde_json::json!({"key_pool":"v1","trs":{"t8451":{"unique_keys":4,"healthy_keys":4}}}))
            }),
        )
        .route(
            "/internal/candle-ingestion/domestic-equity/:code",
            axum::routing::get(move |axum::extract::Query(q): axum::extract::Query<BTreeMap<String, String>>| {
                let (h, pk, ac) = (h.clone(), pk.clone(), ac.clone());
                async move {
                    h.fetch_add(1, Ordering::SeqCst);
                    let now = ac.fetch_add(1, Ordering::SeqCst) + 1;
                    pk.fetch_max(now, Ordering::SeqCst);
                    let _guard = InFlight(ac);
                    tokio::time::sleep(StdDuration::from_millis(delay_ms)).await;
                    let ymd = fixture_bar_date().format("%Y%m%d").to_string();
                    let rows: Vec<Value> = if q["from"].as_str() <= ymd.as_str() && q["to"].as_str() >= ymd.as_str() {
                        vec![serde_json::json!({"stck_bsop_date":ymd,"stck_oprc":"100","stck_hgpr":"101","stck_lwpr":"99","stck_clpr":"100","acml_vol":"10"})]
                    } else {
                        vec![]
                    };
                    let raw = serde_json::json!({"rt_cd":"0","output2":rows}).to_string();
                    axum::Json(serde_json::json!({"request":q,"raw_response":raw,"response_sha256":crate::candle_csv::sha(raw.as_bytes())}))
                }
            }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    MockGateway { url, hits, peak, server }
}
fn gateway_engine(root: &str, gateway: &MockGateway) -> Arc<EngineState> {
    crate::provider_bad_rows::tests::initialize(root);
    fixture_engine_with_gateway(root, Some(crate::ls_rest::LsAuth::test_fixture_at(&gateway.url)), &gateway.url)
}

// A drain mid-run keeps the campaign resumable (not finished); the watcher then
// completes every remaining key once collection is allowed again.
#[tokio::test]
async fn backfill_pause_keeps_remaining_keys_and_resume_completes_all_of_them() {
    let _serial = crate::test_update_gate::kr().await;
    // One daily leg walks ~170 KIS windows back to the 1985 floor, so a leg is
    // many gateway calls; 8 legs keep the run bounded.
    let total = 12usize;
    let (_dir, root) = backfill_root_real_store("bt68-backfill-pause-real", total);
    let _owner = crate::series_ledger_store::test_owner(&root);
    let gateway = mock_gateway(10).await;
    let state = gateway_engine(&root, &gateway);
    let run = tokio::spawn(run_backfill(state.clone(), vec!["krx".into()], vec!["D".into()], 0, false));
    // Drain once the first wave of 4 legs (~172 calls each) is done and the next
    // wave is in flight: legs already started still finish, the rest stay queued.
    let began = Instant::now();
    while gateway.hits.load(Ordering::SeqCst) < 4 * 172 + 100 {
        assert!(began.elapsed() < StdDuration::from_secs(1500), "the run never got going");
        tokio::time::sleep(StdDuration::from_millis(20)).await;
    }
    collection_gate::control(&root, "drain").unwrap();
    tokio::time::timeout(StdDuration::from_secs(1500), run).await.unwrap().unwrap();
    let paused = load_progress(&root);
    assert!(!paused.running);
    assert!(paused.finished_at.is_none(), "a pause must not close the campaign");
    assert!(paused.paused_resume_pending);
    assert!(paused.current.is_empty());
    assert_eq!(paused.total, total);
    assert!(!paused.completed.is_empty() && paused.completed.len() < total, "completed before pause: {}", paused.completed.len());
    assert_eq!(paused.done, paused.completed.len());

    wait_backfill_idle().await;
    let state_ref = state.clone();
    assert!(!resume_paused_backfill_if_due(&state_ref), "still paused: the watcher must wait");
    collection_gate::control(&root, "resume").unwrap();
    assert!(resume_paused_backfill_if_due(&state_ref));
    wait_backfill_idle().await;
    let resumed = load_progress(&root);
    assert!(!resumed.paused_resume_pending);
    assert!(resumed.finished_at.is_some());
    assert!(!resumed.running);
    assert_eq!((resumed.done, resumed.total, resumed.errors), (total, total, 0));
    assert_eq!(resumed.completed.len(), total);
    gateway.server.abort();
}

// Effective throughput (gateway calls per second, the unit the KIS rate limit is
// written in) against a local gateway with 10 ms per call and 4 workers.
#[tokio::test]
async fn backfill_throughput_against_a_local_gateway_meets_three_calls_per_second() {
    let _serial = crate::test_update_gate::kr().await;
    let legs = 8usize;
    let (_dir, root) = backfill_root_real_store("bt68-backfill-rps", legs);
    let _owner = crate::series_ledger_store::test_owner(&root);
    let gateway = mock_gateway(10).await;
    let state = gateway_engine(&root, &gateway);
    TEST_BACKFILL_SAVES_BY_ROOT.lock().unwrap().remove(&root);
    let begun = Instant::now();
    run_backfill(state.clone(), vec!["krx".into()], vec!["D".into()], 0, false).await;
    let elapsed = begun.elapsed();
    let calls = gateway.hits.load(Ordering::SeqCst);
    let rate = calls as f64 / elapsed.as_secs_f64();
    let saves = *TEST_BACKFILL_SAVES_BY_ROOT.lock().unwrap().get(&root).unwrap();
    let progress = load_progress(&root);
    eprintln!(
        "BT68 rps legs={legs} elapsed={elapsed:?} rate={rate:.1}/s peak_inflight={} calls={} checkpoint_writes={saves}",
        gateway.peak.load(Ordering::SeqCst),
        gateway.hits.load(Ordering::SeqCst)
    );
    assert_eq!((progress.done, progress.errors), (legs, 0));
    assert!(rate >= 3.0, "{rate:.2} gateway calls/s");
    assert!(gateway.peak.load(Ordering::SeqCst) >= 2, "legs must overlap");
    assert!(saves <= 2 + legs / BACKFILL_FLUSH_BATCH + 2 && saves < legs, "checkpoint writes {saves} for {legs} legs");
    gateway.server.abort();
}

// C1: a provider breaker raised while retired minutes resume (no worker running)
// must keep both its stop reason and its critical alert through the end-of-run sync.
#[tokio::test]
async fn breaker_during_retired_minute_resume_keeps_the_critical_alert() {
    let _serial = crate::test_update_gate::kr().await;
    let root_dir = temp_data_root("bt68-c1");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    write_master(&root, &["005930"]);
    use_real_writer_ledger(&root);
    let seed_day = NaiveDate::from_ymd_opt(2026, 8, 3).unwrap();
    merge_write(&root, "krx", "D", "005930", &[Candle::new(
        seed_day.and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp(), 1., 2., 0.9, 1.5, 1.,
    )]).await.unwrap();
    merge_write(&root, "krx", "1m", "005930", &[Candle::new(
        seed_day.and_hms_opt(12, 0, 0).unwrap().and_utc().timestamp() - 9 * 3600, 1., 2., 0.9, 1.5, 1.,
    )]).await.unwrap();
    // A previous campaign retired this minute coordinate while collection was OFF.
    let previous_task = task("krx:005930:1m");
    let mut previous = UpdateProgress {
        campaign_id: "retired-campaign".into(),
        target_date: "2026-09-03".into(),
        periods: vec!["D".into(), "1m".into()],
        venues: vec!["krx".into()],
        stopped_because: "settled_with_gaps".into(),
        ..Default::default()
    };
    previous.coordinates.insert(
        coordinate_id(&previous, &previous_task),
        UpdateCoordinateState {
            campaign_id: previous.campaign_id.clone(),
            asset: "equity".into(),
            market: "kr".into(),
            venue: "krx".into(),
            symbol: "005930".into(),
            timeframe: "1m".into(),
            bucket_id: previous.target_date.clone(),
            execution_state: UpdateExecutionState::Settled,
            minute_policy_execution: Some(UpdateExecutionState::Settled),
            kis_pages: Some(kis_pages::Journal::new("1m", "20260903", "20260903").unwrap()),
            ..Default::default()
        },
    );
    save_update_progress(&root, &previous).unwrap();
    let mut exec = Fx::new(2);
    exec.global_fail.lock().unwrap().insert("krx:005930:1m".into());
    let returned = run_update_with_executor(
        &root, vec!["krx".into()], vec!["D".into(), "1m".into()], 0, fixture_now(), fixture_timing(), &mut exec,
    )
    .await
    .unwrap();
    for progress in [returned, parallel_update::load(&root).unwrap()] {
        assert_eq!(progress.stopped_because, "provider_breaker");
        assert!(
            progress.alerts.values().any(|a| a.error_class == "provider_global" && a.severity == "critical"),
            "alerts lost: {:?}",
            progress.alerts
        );
    }
}
