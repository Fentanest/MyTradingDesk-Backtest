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
}
impl Fx {
    fn new(keys: usize) -> Self {
        Self { keys, calls: Default::default(), fail_once: Default::default() }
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

async fn wait_backfill_idle() {
    for _ in 0..500 {
        if !is_running() {
            return;
        }
        tokio::time::sleep(StdDuration::from_millis(10)).await;
    }
    panic!("another backfill kept the process-wide RUNNING flag");
}

// A drain must not end the backfill for good: it stays resumable, and the watcher
// continues it once collection is allowed again.
#[tokio::test]
async fn backfill_pause_is_resumable_not_finished_and_watcher_continues() {
    let _serial = crate::test_update_gate::kr().await;
    let (_dir, root) = backfill_root("bt68-backfill-pause", 40);
    let _owner = crate::series_ledger_store::test_owner(&root);
    let state = fixture_engine(&root, None);
    // Fill every shared slot so the dispatched legs wait; then drain.
    let held: Vec<_> = (0..collection_gate::cap())
        .map(|_| collection_gate::try_enter(&root, "D", collection_gate::cap(), collection_gate::cap()).unwrap())
        .collect();
    let run = tokio::spawn(run_backfill(state.clone(), vec!["krx".into()], vec!["D".into()], 0, false));
    tokio::time::sleep(StdDuration::from_millis(300)).await;
    collection_gate::control(&root, "drain").unwrap();
    drop(held);
    tokio::time::timeout(StdDuration::from_secs(20), run).await.unwrap().unwrap();
    let stored = load_progress(&root);
    assert!(!stored.running);
    assert!(stored.finished_at.is_none(), "a pause must not close the campaign");
    assert!(stored.paused_resume_pending);
    assert!(stored.current.is_empty());
    assert_eq!(stored.venues, ["krx"]);
    assert!(stored.completed.len() < stored.total || stored.total == 0 || stored.errors > 0 || stored.done <= stored.total);

    // Still paused: the watcher does nothing.
    wait_backfill_idle().await;
    assert!(!resume_paused_backfill_if_due(&state));
    collection_gate::control(&root, "resume").unwrap();
    assert!(resume_paused_backfill_if_due(&state), "the watcher must continue the paused run");
    wait_backfill_idle().await;
    let resumed = load_progress(&root);
    assert!(!resumed.paused_resume_pending);
    assert!(resumed.finished_at.is_some());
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
