//! BT #147: worker blocking work runs off the Tokio runtime while task-local
//! provenance and collection-intent context survives the blocking hop.
use super::*;
use serde_json::Value;
use std::sync::atomic::{AtomicUsize, Ordering};

#[derive(Clone)]
struct ParallelExecutor {
    root: String,
    hook: Arc<MergeBlockingHook>,
    peers_during_block: Arc<AtomicUsize>,
}

impl UpdateExecutor for ParallelExecutor {
    fn fork(&self) -> Option<Self> {
        Some(self.clone())
    }
    fn fixture_keys(&self) -> usize {
        4
    }
    fn target_row_stored(&self, _: &str, _: &UpdateTask, _: &str) -> bool {
        true
    }
    fn execute<'a>(
        &'a mut self,
        task: &'a UpdateTask,
        _provider: UpdateProvider,
        _target_date: &'a str,
    ) -> Pin<
        Box<
            dyn Future<
                    Output = std::result::Result<
                        UpdateProviderSuccess,
                        UpdateAttemptError,
                    >,
                > + Send
                + 'a,
        >,
    > {
        let root = self.root.clone();
        let hook = self.hook.clone();
        let peers_during_block = self.peers_during_block.clone();
        let venue = task.venue.clone();
        let period = task.period.clone();
        let code = task.code.clone();
        Box::pin(async move {
            if code != "000001" {
                loop {
                    let entered = hook.state.lock().unwrap().entered;
                    if entered {
                        break;
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(1)).await;
                }
            }
            let ts = NaiveDate::parse_from_str("2026-09-04", "%Y-%m-%d")
                .unwrap()
                .and_hms_opt(0, 0, 0)
                .unwrap()
                .and_utc()
                .timestamp();
            let candle = Candle::new(ts, 100., 101., 99., 100., 10.);
            merge_write(&root, &venue, &period, &code, &[candle])
                .await
                .map_err(|error| classify_attempt_error(UpdateProvider::Kis, error))?;
            if code != "000001" {
                let mut state = hook.state.lock().unwrap();
                if state.active && !state.finished {
                    state.peers_done += 1;
                    peers_during_block.fetch_add(1, Ordering::SeqCst);
                }
            }
            Ok(UpdateProviderSuccess::Complete {
                rows: 1,
                proof_ids: vec![],
            })
        })
    }
}

#[tokio::test(flavor = "current_thread")]
async fn bt147_four_parallel_workers_keep_running_while_one_blocks_in_offloaded_merge() {
    let _serial = crate::test_update_gate::kr().await;
    let root_dir = temp_data_root("bt147-mem-async-parallel");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    crate::provider_bad_rows::tests::initialize(&root);
    write_master(&root, &["000001", "000002", "000003", "000004"]);
    crate::collection_targets::test_admit(
        &root,
        &["000001", "000002", "000003", "000004"],
        &[],
    );
    use_real_writer_ledger(&root);
    std::fs::create_dir_all(Path::new(&root).join("candle-store/krx/D")).unwrap();
    let tasks = vec![
        task("krx:000001:D"),
        task("krx:000002:D"),
        task("krx:000003:D"),
        task("krx:000004:D"),
    ];
    let mut progress = UpdateProgress {
        campaign_id: "bt147-mem-async-parallel".into(),
        target_date: "2026-09-04".into(),
        periods: vec!["D".into()],
        ..Default::default()
    };
    parallel_update::migrate(&mut progress, &tasks, 0);
    let (hook, _hook_guard) = install_merge_blocking_hook(&root, "000001");
    let peers_during_block = Arc::new(AtomicUsize::new(0));
    let executor = ParallelExecutor {
        root: root.clone(),
        hook: hook.clone(),
        peers_during_block: peers_during_block.clone(),
    };
    parallel_update::run(
        &root,
        &mut progress,
        &tasks,
        &executor,
        &fixture_timing(),
        std::time::Instant::now(),
    )
    .await
    .unwrap();
    let state = hook.state.lock().unwrap();
    assert!(
        state.entered && state.finished,
        "the blocking merge path must have been entered and released"
    );
    assert_eq!(
        state.peers_done_at_release, 3,
        "all three peer workers must finish while worker 1 still blocks its OS thread"
    );
    assert_eq!(peers_during_block.load(Ordering::SeqCst), 3);
    assert_eq!(progress.done, 4);
}

#[tokio::test]
async fn bt147_kis_merge_propagation_preserves_provenance_and_collection_intent() {
    let _serial = crate::test_update_gate::kr().await;
    let root_dir = temp_data_root("bt147-mem-async-context");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    crate::provider_bad_rows::tests::initialize(&root);
    write_master(&root, &["000001"]);
    use_real_writer_ledger(&root);
    let ts = NaiveDate::parse_from_str("2026-09-04", "%Y-%m-%d")
        .unwrap()
        .and_hms_opt(0, 0, 0)
        .unwrap()
        .and_utc()
        .timestamp();
    let rows = vec![Candle::new(ts, 100., 101., 99., 100., 10.)];
    let raw = serde_json::to_string(&rows).unwrap();
    let proof = crate::candle_ingestion::ProviderProof {
        provider: "kis".into(),
        endpoint_tr: "FHKST03010100".into(),
        request_hash: crate::candle_csv::sha(b"bt147-mem-async-context-fixture"),
        response_hash: crate::candle_csv::sha(raw.as_bytes()),
        raw_response: raw,
        response_at: fixture_now().to_rfc3339(),
        http_status: 200,
        ..Default::default()
    };
    let intent = "bt147-mem-async-kis-context".to_string();
    let result = crate::candle_provenance::scope(async {
        crate::candle_provenance::capture(proof);
        with_collection_scope(
            intent.clone(),
            merge_write_kis(&root, "krx", "D", "000001", &rows),
        )
        .await
    })
    .await;
    assert_eq!(result.unwrap(), 1);
    let path = csv_path(&root, "krx", "D", "000001");
    let stored = crate::candle_csv::read(&path).unwrap();
    assert_eq!(stored.len(), 1);
    assert!(
        !stored[0].proof_id.is_empty(),
        "row provenance must be captured through the blocking merge"
    );
    let coordinate = crate::candle_wal::coordinate(&root, &path).unwrap();
    crate::candle_provenance::verify(&root, &coordinate, &stored).unwrap();
    assert!(
        crate::candle_wal::collection_committed(&root, &path, &intent).unwrap(),
        "the WAL commit transaction must carry the requested collection intent"
    );
}

async fn daily_gateway(
    dates: Vec<String>,
) -> (
    String,
    Arc<Mutex<Vec<BTreeMap<String, String>>>>,
    tokio::task::JoinHandle<()>,
) {
    let queries = Arc::new(Mutex::new(Vec::new()));
    let seen = queries.clone();
    let app = axum::Router::new().route(
        "/internal/candle-ingestion/domestic-equity/:code",
        axum::routing::get(
            move |axum::extract::Query(q): axum::extract::Query<BTreeMap<String, String>>| {
                let seen = seen.clone();
                let dates = dates.clone();
                async move {
                    seen.lock().unwrap().push(q.clone());
                    let from = q.get("from").cloned().unwrap_or_default();
                    let to = q.get("to").cloned().unwrap_or_default();
                    let rows: Vec<Value> = dates
                        .iter()
                        .filter(|d| d.as_str() >= from.as_str() && d.as_str() <= to.as_str())
                        .take(3)
                        .map(|d| {
                            serde_json::json!({
                                "stck_bsop_date": d,
                                "stck_oprc": "100",
                                "stck_hgpr": "101",
                                "stck_lwpr": "99",
                                "stck_clpr": "100",
                                "acml_vol": "5"
                            })
                        })
                        .collect();
                    let raw = serde_json::json!({
                        "rt_cd": "0",
                        "msg_cd": "MCA00000",
                        "msg1": "ok",
                        "output2": rows
                    })
                    .to_string();
                    axum::Json(serde_json::json!({
                        "request": q,
                        "response": serde_json::from_str::<Value>(&raw).unwrap(),
                        "response_sha256": crate::candle_csv::sha(raw.as_bytes()),
                        "raw_response": raw,
                    }))
                }
            },
        ),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (url, queries, server)
}

#[tokio::test]
async fn bt147_batched_collection_persists_two_coordinate_revisions_per_page() {
    let root_dir = temp_data_root("bt147-ckpt-two-saves");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    crate::provider_bad_rows::tests::initialize(&root);
    write_master(&root, &["000001"]);
    use_real_writer_ledger(&root);
    let (url, queries, server) = daily_gateway(
        ["20250110", "20250109", "20250108", "20250105", "20250102", "20250101"]
            .into_iter()
            .map(str::to_owned)
            .collect(),
    )
    .await;
    let state = fixture_engine_with_gateway(&root, None, &url);
    let task = task("krx:000001:D");
    let tasks = Arc::new(vec![task.clone()]);
    let mut progress = UpdateProgress {
        campaign_id: "bt147-ckpt-two-saves".into(),
        target_date: "2025-01-10".into(),
        total: 1,
        ..Default::default()
    };
    progress.frozen_work_ref = crate::candle_due::freeze_work(&root, tasks.as_ref()).unwrap();
    parallel_update::migrate(&mut progress, tasks.as_slice(), 0);
    let id = coordinate_id(&progress, &task);
    progress.coordinates.get_mut(&id).unwrap().kis_pages =
        Some(kis_pages::Journal::new("D", "20250101", "20250110").unwrap());
    save_update_progress(&root, &progress).unwrap();
    let shared = Arc::new(Mutex::new(progress.clone()));
    let mut local = progress;
    parallel_update::with_test_worker(
        task.clone(),
        tasks.clone(),
        shared.clone(),
        async {
            kis_pages::collect(&state, &task, "2025-01-10", fixture_now(), &mut local, true).await
        },
    )
    .await
    .unwrap();
    let fetched = queries.lock().unwrap().len();
    assert_eq!(fetched, 2, "fixture must span two pages: {:?}", *queries.lock().unwrap());
    let revision = shared.lock().unwrap().coordinate_revision;
    assert_eq!(
        revision,
        (2 * fetched + 1) as u64,
        "each page saves only its reservation and staged advance (plus one end-of-leg flush)"
    );
    assert!(
        revision < (3 * fetched) as u64,
        "pending state must not add a third save per page"
    );
    let journal = local.coordinates[&id].kis_pages.as_ref().unwrap();
    assert!(journal.staged.is_empty() && journal.pending.is_none());
    assert_eq!(journal.pages.len(), fetched);
    server.abort();
}

#[test]
fn bt147_load_pending_page_reuses_persisted_proof() {
    let root_dir = temp_data_root("bt147-pending-proof-reuse");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    crate::provider_bad_rows::tests::initialize(&root);
    let task = task("krx:000001:D");
    let journal = kis_pages::Journal::new("D", "20250101", "20250110").unwrap();
    let cursor = journal.cursor;
    let rows = vec![serde_json::json!({
        "stck_bsop_date": "20250101",
        "stck_oprc": "100",
        "stck_hgpr": "101",
        "stck_lwpr": "99",
        "stck_clpr": "100",
        "acml_vol": "5"
    })];
    let raw = serde_json::json!({"rt_cd": "0", "output2": rows}).to_string();
    let envelope = serde_json::json!({
        "raw_response": raw,
        "response_sha256": crate::candle_csv::sha(raw.as_bytes()),
    });
    let mut pending =
        kis_pages::prepare_page_inner(&root, &task, &cursor, 200, &envelope, Some(root.as_str()))
            .unwrap();
    crate::provider_bad_rows::ingestion::reset_classify_proof_persist_calls();
    let loaded = kis_pages::load_pending_page(&root, &task, &mut pending).unwrap();
    assert_eq!(
        crate::provider_bad_rows::ingestion::classify_proof_persist_calls(),
        0,
        "load_pending_page must reuse the already-persisted proof document"
    );
    assert_eq!(loaded.rows.len(), 1);
    assert_eq!(loaded.rows[0].ts, cursor.start);
    assert!(pending.page.cursor_after.finished());
}

#[tokio::test]
async fn bt147_failed_batched_load_persists_pending_for_replay_without_resend() {
    let root_dir = temp_data_root("bt147-pending-failure");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    crate::provider_bad_rows::tests::initialize(&root);
    let (url, queries, server) = daily_gateway(vec!["20250101".to_string()]).await;
    let state = fixture_engine_with_gateway(&root, None, &url);
    let task = task("krx:000001:D");
    let tasks = Arc::new(vec![task.clone()]);
    let mut progress = UpdateProgress {
        campaign_id: "bt147-pending-failure".into(),
        target_date: "2025-01-10".into(),
        total: 1,
        ..Default::default()
    };
    progress.frozen_work_ref = crate::candle_due::freeze_work(&root, tasks.as_ref()).unwrap();
    parallel_update::migrate(&mut progress, tasks.as_slice(), 0);
    let id = coordinate_id(&progress, &task);
    progress.coordinates.get_mut(&id).unwrap().kis_pages =
        Some(kis_pages::Journal::new("D", "20250101", "20250110").unwrap());
    save_update_progress(&root, &progress).unwrap();
    let shared = Arc::new(Mutex::new(progress.clone()));
    let mut local = progress;
    let error = parallel_update::with_test_worker(
        task.clone(),
        tasks.clone(),
        shared.clone(),
        async {
            halt::provider_scope(true, async {
                kis_pages::collect(&state, &task, "2025-01-10", fixture_now(), &mut local, true).await
            })
            .await
        },
    )
    .await
    .unwrap_err();
    assert!(error.to_string().contains("ls_no_data_without_proof"), "{error:#}");
    assert_eq!(queries.lock().unwrap().len(), 1);
    let loaded = parallel_update::load(&root).unwrap();
    let journal = loaded.coordinates[&id].kis_pages.as_ref().unwrap();
    assert!(
        journal.pending.is_some(),
        "failed batched load must persist the pending page"
    );
    assert_eq!(journal.calls, 1);
    assert!(!journal.cursor.finished(), "cursor must not advance before the page loads");
    assert_eq!(journal.pending.as_ref().unwrap().page.provider_document_id.len(), 64);
    let replay_shared = Arc::new(Mutex::new(loaded.clone()));
    let mut replay = loaded;
    let error = parallel_update::with_test_worker(
        task.clone(),
        tasks.clone(),
        replay_shared.clone(),
        async {
            halt::provider_scope(true, async {
                kis_pages::collect(&state, &task, "2025-01-10", fixture_now(), &mut replay, true).await
            })
            .await
        },
    )
    .await
    .unwrap_err();
    assert!(error.to_string().contains("ls_no_data_without_proof"), "{error:#}");
    assert_eq!(
        queries.lock().unwrap().len(),
        1,
        "pending replay must not send another gateway request"
    );
    assert_eq!(
        replay_shared.lock().unwrap().coordinate_revision,
        replay.coordinate_revision
    );
    server.abort();
}

#[test]
fn bt147_minute_classify_reuses_contract_and_preserves_label_unverified() {
    let root_dir = temp_data_root("bt147-contract-classify");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    crate::provider_bad_rows::tests::initialize(&root);
    let task = task("krx:005930:1m");
    let journal = kis_pages::Journal::new("1m", "20260930", "20260930").unwrap();
    let cursor = journal.cursor;
    let mut rows: Vec<Value> = (0..29)
        .map(|i| {
            let minute = 540 + i;
            serde_json::json!({
                "stck_bsop_date": "20260930",
                "stck_cntg_hour": format!("{:02}{:02}00", minute / 60, minute % 60),
                "stck_oprc": "100",
                "stck_hgpr": "101",
                "stck_lwpr": "99",
                "stck_prpr": "100",
                "cntg_vol": "2"
            })
        })
        .collect();
    rows.push(serde_json::json!({
        "stck_bsop_date": "20260930",
        "stck_cntg_hour": "160000",
        "stck_oprc": "100",
        "stck_hgpr": "101",
        "stck_lwpr": "99",
        "stck_prpr": "100",
        "cntg_vol": "2"
    }));
    let raw = serde_json::json!({"rt_cd": "0", "output2": rows}).to_string();
    let make_proof = || crate::candle_ingestion::ProviderProof {
        provider: "kis".into(),
        endpoint_tr: "FHKST03010230".into(),
        response_hash: crate::candle_csv::sha(raw.as_bytes()),
        raw_response: raw.clone(),
        response_at: "2026-09-30T07:00:00Z".into(),
        http_status: 200,
        ..Default::default()
    };
    crate::calendar_contract::reset_contract_parse_count();
    let mut proof = make_proof();
    let page = kis_pages::classify_stock_page(
        &root,
        "kis-page",
        &task,
        &cursor,
        &mut proof,
        false,
        None,
    )
    .unwrap();
    let first_parse = crate::calendar_contract::contract_parse_count();
    assert!(
        first_parse <= 1,
        "30-row page must load the contract at most once, got {first_parse}"
    );
    assert_eq!(page.rows.len(), 29);
    assert_eq!(page.held_labels, vec![cursor.start + 960 * 60]);
    assert_eq!(page.rows[0].ts, cursor.start + 541 * 60);
    assert_eq!(page.rows.last().unwrap().ts, cursor.start + 569 * 60);
    crate::calendar_contract::reset_contract_parse_count();
    let mut proof = make_proof();
    let warm = kis_pages::classify_stock_page(
        &root,
        "kis-page",
        &task,
        &cursor,
        &mut proof,
        false,
        None,
    )
    .unwrap();
    assert_eq!(
        crate::calendar_contract::contract_parse_count(),
        0,
        "warm contract cache must avoid reparsing per classify call"
    );
    assert_eq!(warm.held_labels, page.held_labels);
    assert_eq!(warm.rows.len(), page.rows.len());
}

fn snapshot_identity(path: &Path) -> (Vec<u8>, u64) {
    use std::os::unix::fs::MetadataExt;
    let metadata = std::fs::metadata(path).unwrap();
    (std::fs::read(path).unwrap(), metadata.ino())
}

#[tokio::test]
async fn bt147_worker_compaction_interval_is_1024() {
    let root_dir = temp_data_root("bt147-compaction-1024");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    let tasks = Arc::new(vec![task("krx:000001:D"), task("krx:000002:D")]);
    let mut progress = UpdateProgress {
        campaign_id: "bt147-compaction".into(),
        target_date: "2026-09-04".into(),
        total: 2,
        ..Default::default()
    };
    progress.frozen_work_ref = crate::candle_due::freeze_work(&root, tasks.as_ref()).unwrap();
    parallel_update::migrate(&mut progress, tasks.as_slice(), 0);
    save_update_progress(&root, &progress).unwrap();
    let snapshot_path = update_progress_path(&root);
    let initial = snapshot_identity(&snapshot_path);
    let shared = Arc::new(Mutex::new(progress.clone()));
    let id = coordinate_id(&progress, &tasks[0]);
    let mut local = progress;
    for i in 1..=1024u64 {
        {
            let state = local.coordinates.get_mut(&id).unwrap();
            state.execution_state = UpdateExecutionState::Settled;
            state.coverage_state = UpdateCoverageState::CompleteKis;
            state.source = "kis".into();
            state.proof_ids = vec![format!("proof-{i}")];
        }
        parallel_update::with_test_worker(
            tasks[0].clone(),
            tasks.clone(),
            shared.clone(),
            async { parallel_update::save_worker(&root, &local).unwrap().unwrap() },
        )
        .await;
        if i == 130 {
            assert_eq!(shared.lock().unwrap().coordinate_revision, 130);
            assert_eq!(
                snapshot_identity(&snapshot_path),
                initial,
                "130 worker publications must not rewrite the snapshot"
            );
            let loaded = parallel_update::load(&root).unwrap();
            assert_eq!(loaded.coordinate_revision, 130);
            assert_eq!(loaded.coordinates[&id].proof_ids, vec!["proof-130"]);
        }
        if i == 1023 {
            assert_eq!(
                snapshot_identity(&snapshot_path),
                initial,
                "no earlier interval may compact the snapshot"
            );
        }
    }
    assert_eq!(shared.lock().unwrap().coordinate_revision, 1024);
    assert_ne!(
        snapshot_identity(&snapshot_path),
        initial,
        "revision 1024 must compact the snapshot"
    );
    let loaded = parallel_update::load(&root).unwrap();
    assert_eq!(loaded.coordinate_revision, 1024);
    assert_eq!(loaded.coordinates[&id].proof_ids, vec!["proof-1024"]);
}
