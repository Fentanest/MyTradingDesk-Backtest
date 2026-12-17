use super::*;

struct ParserGateway {
    url: String,
    calls: Arc<std::sync::atomic::AtomicUsize>,
    release: std::sync::mpsc::Sender<()>,
    holder: Arc<Mutex<Option<std::thread::JoinHandle<()>>>>,
    server: tokio::task::JoinHandle<()>,
}

impl ParserGateway {
    fn release_parser(&self) {
        let _ = self.release.send(());
        self.holder.lock().unwrap().take().unwrap().join().unwrap();
    }
}

async fn parser_gateway(
    owner: Arc<crate::series_ledger_store::StoreHandle>,
    persistent: bool,
) -> ParserGateway {
    let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let observed = calls.clone();
    let (release, receiver) = std::sync::mpsc::channel();
    let receiver = Arc::new(Mutex::new(Some(receiver)));
    let holder = Arc::new(Mutex::new(None));
    let thread_slot = holder.clone();
    let app = axum::Router::new().route(
        "/internal/candle-ingestion/domestic-equity/:code",
        axum::routing::get(move || {
            let (owner, receiver, holder, calls) = (
                owner.clone(),
                receiver.clone(),
                thread_slot.clone(),
                observed.clone(),
            );
            async move {
                if calls.fetch_add(1, Ordering::SeqCst) == 0 {
                    let receiver = receiver.lock().unwrap().take().unwrap();
                    let (ready, acquired) = std::sync::mpsc::channel();
                    *holder.lock().unwrap() = Some(std::thread::spawn(move || {
                        let _parser = owner.parse.lock().unwrap();
                        ready.send(()).unwrap();
                        if persistent {
                            let _ = receiver.recv_timeout(std::time::Duration::from_secs(15));
                        } else {
                            // Longer than the existing merge admission's 525ms;
                            // only a retry of the received page can then succeed.
                            let _ = receiver.recv_timeout(std::time::Duration::from_millis(1500));
                        }
                    }));
                    acquired
                        .recv_timeout(std::time::Duration::from_secs(5))
                        .unwrap();
                }
                let raw = serde_json::json!({"rt_cd":"0","output2":[{
                    "stck_bsop_date":"20260904","stck_oprc":"100","stck_hgpr":"101",
                    "stck_lwpr":"99","stck_clpr":"100","acml_vol":"2"
                }]})
                .to_string();
                axum::Json(serde_json::json!({"request":{},
                    "response_sha256":crate::candle_csv::sha(raw.as_bytes()),"raw_response":raw}))
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    ParserGateway {
        url,
        calls,
        release,
        holder,
        server,
    }
}

fn pending_progress(tasks: &[UpdateTask]) -> UpdateProgress {
    let mut progress: UpdateProgress = serde_json::from_value(serde_json::json!({
        "campaign_id":"generation-busy-pending","target_date":"2026-09-04",
        "halt":{"source":"kis","date":"2026-09-04","complete":true}
    }))
    .unwrap();
    for task in tasks {
        progress.coordinates.insert(
            coordinate_id(&progress, task),
            UpdateCoordinateState {
                kis_pages: Some(kis_pages::Journal::new("D", "20260904", "20260904").unwrap()),
                ..Default::default()
            },
        );
    }
    progress
}

#[tokio::test]
async fn generation_busy_pending_releases_without_refetch_and_replays_committed_page() {
    let (_data, owner, root) = crate::series_ledger_store::test_empty_physical_store();
    write_master(&root, &["005930"]);
    use_real_writer_ledger(&root);
    crate::provider_bad_rows::tests::initialize(&root);
    let gateway = parser_gateway(owner, false).await;
    let state = fixture_engine_with_gateway(&root, None, &gateway.url);
    let task = task("krx:005930:D");
    let mut progress = pending_progress(&[task.clone()]);
    let id = coordinate_id(&progress, &task);
    let observe_staged = async {
        for _ in 0..100 {
            let saved = current_update_progress(&root);
            if let Some(staged) = saved
                .coordinates
                .get(&id)
                .and_then(|c| c.kis_pages.as_ref())
                .and_then(|j| j.staged.first().cloned())
            {
                return staged;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        panic!("received response must be durably staged while the parser is held");
    };
    let (result, staged) = tokio::join!(
        kis_pages::collect(
            &state,
            &task,
            "2026-09-04",
            fixture_now(),
            &mut progress,
            true
        ),
        observe_staged,
    );
    gateway.release_parser();
    result.expect("received-page storage must outlive temporary parser contention");
    assert_eq!(gateway.calls.load(Ordering::SeqCst), 1);
    let journal = progress.coordinates[&id].kis_pages.as_ref().unwrap();
    assert_eq!((journal.calls, journal.pages.len(), journal.staged.len()), (1, 1, 0));
    assert_eq!(progress.coordinates[&id].kis_physical_calls, 1);
    assert!(journal.pending.is_none());
    assert_eq!(
        journal.cursor.termination,
        Some(kis_pages::Termination::RangeComplete)
    );
    assert_eq!(
        crate::candle_csv::sha(
            &std::fs::read(Path::new(&root).join(&staged.provider.raw_response_ref)).unwrap()
        ),
        staged.page.response_hash
    );
    let path = csv_path(&root, "krx", "D", "005930");
    let before = std::fs::read(&path).unwrap();
    let intent = format!("kh1:{}", staged.page.provider_document_id);
    assert!(crate::candle_wal::collection_committed(&root, &path, &intent).unwrap());

    // Simulate merge success followed by a crash before the staged cleanup.
    let journal = progress
        .coordinates
        .get_mut(&id)
        .unwrap()
        .kis_pages
        .as_mut()
        .unwrap();
    journal.cursor = staged.page.cursor_after.clone();
    journal.pages.clear();
    journal.staged = vec![staged.clone()];
    journal.pending = None;
    save_update_progress(&root, &progress).unwrap();
    let mut resumed = parallel_update::load(&root).unwrap();
    kis_pages::collect(
        &state,
        &task,
        "2026-09-04",
        fixture_now(),
        &mut resumed,
        true,
    )
    .await
    .unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), before);
    assert!(crate::candle_wal::collection_committed(&root, &path, &intent).unwrap());
    assert_eq!(gateway.calls.load(Ordering::SeqCst), 1);
    assert_eq!(resumed.coordinates[&id].kis_physical_calls, 1);
    let journal = resumed.coordinates[&id].kis_pages.as_ref().unwrap();
    assert!(journal.staged.is_empty() && journal.pages.len() == 1 && journal.pending.is_none());
    gateway.server.abort();
}

#[tokio::test]
async fn generation_busy_pending_exhausts_keeps_staged_and_budget_and_allows_other_task_and_replay()
{
    let (_data, owner, root) = crate::series_ledger_store::test_empty_physical_store();
    write_master(&root, &["005930", "005931"]);
    use_real_writer_ledger(&root);
    crate::provider_bad_rows::tests::initialize(&root);
    let gateway = parser_gateway(owner, true).await;
    let state = fixture_engine_with_gateway(&root, None, &gateway.url);
    let first = task("krx:005930:D");
    let next = task("krx:005931:D");
    let mut progress = pending_progress(&[first.clone(), next.clone()]);
    let id = coordinate_id(&progress, &first);
    let mut executor = ProductionUpdateExecutor {
        state: &state,
        allow_rebase: false,
        max_physical_attempts: None,
    };
    let result = tokio::time::timeout(
        std::time::Duration::from_secs(8),
        run_one_update_task(
            &root,
            &mut progress,
            &first,
            &mut executor,
            &fixture_timing(),
            std::time::Instant::now(),
        ),
    )
    .await;
    gateway.release_parser();
    result
        .expect("persistent contention must remain bounded")
        .unwrap();
    assert_eq!(
        progress.coordinates[&id].last_error_class,
        "generation_busy"
    );
    assert!(progress.coordinates[&id]
        .last_error
        .contains("parser occupied"));
    let journal = progress.coordinates[&id].kis_pages.as_ref().unwrap();
    assert_eq!(journal.calls, 1);
    assert_eq!(progress.coordinates[&id].kis_physical_calls, 1);
    assert!(journal.pages.is_empty());
    assert!(journal.pending.is_none());
    assert_eq!(journal.staged.len(), 1);
    let staged = &journal.staged[0];
    assert_eq!(
        serde_json::to_value(&journal.cursor).unwrap(),
        serde_json::to_value(&staged.page.cursor_after).unwrap()
    );
    assert_eq!(
        crate::candle_csv::sha(
            &std::fs::read(Path::new(&root).join(&staged.provider.raw_response_ref)).unwrap()
        ),
        staged.page.response_hash
    );
    assert_eq!(gateway.calls.load(Ordering::SeqCst), 1);

    // The actual production executor can advance the next coordinate after isolation.
    run_one_update_task(
        &root,
        &mut progress,
        &next,
        &mut executor,
        &fixture_timing(),
        std::time::Instant::now(),
    )
    .await
    .unwrap();
    assert_eq!(
        progress.coordinates[&id].coverage_state,
        UpdateCoverageState::MissingRetryable
    );
    assert!(progress.coordinates[&id].was_isolated);
    assert_eq!(progress.failures[&first.key].attempts, 1);
    assert_eq!(
        progress.coordinates[&coordinate_id(&progress, &next)].coverage_state,
        UpdateCoverageState::CompleteKis
    );
    assert_eq!(progress.coordinates[&id].kis_physical_calls, 1);
    assert_eq!(
        progress.coordinates[&coordinate_id(&progress, &next)].kis_physical_calls,
        1
    );
    assert_eq!(gateway.calls.load(Ordering::SeqCst), 2);
    assert_eq!(
        progress.coordinates[&id]
            .kis_pages
            .as_ref()
            .unwrap()
            .staged
            .len(),
        1
    );

    // Retrying the isolated coordinate replays staged data without refetching.
    run_one_update_task(
        &root,
        &mut progress,
        &first,
        &mut executor,
        &fixture_timing(),
        std::time::Instant::now(),
    )
    .await
    .unwrap();
    assert_eq!(
        progress.coordinates[&id].coverage_state,
        UpdateCoverageState::CompleteKis
    );
    let journal = progress.coordinates[&id].kis_pages.as_ref().unwrap();
    assert_eq!(journal.calls, 1);
    assert_eq!(journal.pages.len(), 1);
    assert!(journal.staged.is_empty() && journal.pending.is_none());
    assert_eq!(progress.coordinates[&id].kis_physical_calls, 1);
    assert_eq!(gateway.calls.load(Ordering::SeqCst), 2);
    gateway.server.abort();
}

#[tokio::test]
async fn kis_pages_daily_stops_before_next_page_on_shutdown() {
    let (_data, _owner, root) = crate::series_ledger_store::test_empty_physical_store();
    write_master(&root, &["005930"]);
    use_real_writer_ledger(&root);
    crate::provider_bad_rows::tests::initialize(&root);
    let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let (observed, gate_root) = (calls.clone(), root.clone());
    // A full 100-row daily page that leaves the range unfinished; SIGTERM lands
    // while it is in flight.
    let app = axum::Router::new().route(
        "/internal/candle-ingestion/domestic-equity/:code",
        axum::routing::get(move || {
            let (observed, gate_root) = (observed.clone(), gate_root.clone());
            async move {
                observed.fetch_add(1, Ordering::SeqCst);
                crate::candle_store::collection_gate::begin_shutdown(&gate_root);
                let mut day = chrono::NaiveDate::from_ymd_opt(2026, 9, 4).unwrap();
                let mut rows = Vec::new();
                while rows.len() < 100 {
                    if chrono::Datelike::weekday(&day).num_days_from_monday() < 5 {
                        rows.push(serde_json::json!({
                            "stck_bsop_date": day.format("%Y%m%d").to_string(),
                            "stck_oprc":"100","stck_hgpr":"101","stck_lwpr":"99",
                            "stck_clpr":"100","acml_vol":"2"
                        }));
                    }
                    day = day.pred_opt().unwrap();
                }
                let raw = serde_json::json!({"rt_cd":"0","output2":rows}).to_string();
                axum::Json(serde_json::json!({"request":{},
                    "response_sha256":crate::candle_csv::sha(raw.as_bytes()),"raw_response":raw}))
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let state = fixture_engine_with_gateway(&root, None, &url);
    let task = task("krx:005930:D");
    let mut progress = pending_progress(&[task.clone()]);
    let id = coordinate_id(&progress, &task);
    progress.coordinates.get_mut(&id).unwrap().kis_pages =
        Some(kis_pages::Journal::new("D", "20250101", "20260904").unwrap());
    let error = kis_pages::collect(&state, &task, "2026-09-04", fixture_now(), &mut progress, true)
        .await
        .err()
        .expect("shutdown must stop the multi-page range");
    server.abort();
    assert!(error.is::<crate::candle_store::collection_gate::ShuttingDown>(), "{error:#}");
    assert_eq!(calls.load(Ordering::SeqCst), 1, "page 2 must not be requested");
    let journal = progress.coordinates[&id].kis_pages.as_ref().unwrap();
    assert!(!journal.cursor.finished());
    // Page 2's durable call reservation is returned, not burned on a send that
    // shutdown forbids.
    assert_eq!(journal.calls, 1);
    assert_eq!(progress.coordinates[&id].kis_physical_calls, 1);
    // The shutdown error classifies as a deferral, never a provider failure.
    let class = classify_attempt_error(UpdateProvider::Kis, error);
    assert_eq!(class.error_class, "core_engine_shutting_down");
}

#[tokio::test]
async fn kis_pages_empty_first_page_then_shutdown_sends_no_second_page() {
    let (_data, _owner, root) = crate::series_ledger_store::test_empty_physical_store();
    write_master(&root, &["005930"]);
    use_real_writer_ledger(&root);
    crate::provider_bad_rows::tests::initialize(&root);
    let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let (observed, gate_root) = (calls.clone(), root.clone());
    // An empty first page stores nothing (no writer admission), so only the page
    // loop's own shutdown checks can stop page 2. SIGTERM lands during page 1.
    let app = axum::Router::new().route(
        "/internal/candle-ingestion/domestic-equity/:code",
        axum::routing::get(move || {
            let (observed, gate_root) = (observed.clone(), gate_root.clone());
            async move {
                observed.fetch_add(1, Ordering::SeqCst);
                crate::candle_store::collection_gate::begin_shutdown(&gate_root);
                let rows: Vec<serde_json::Value> = Vec::new();
                let raw = serde_json::json!({"rt_cd":"0","output2":rows}).to_string();
                axum::Json(serde_json::json!({"request":{},
                    "response_sha256":crate::candle_csv::sha(raw.as_bytes()),"raw_response":raw}))
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let state = fixture_engine_with_gateway(&root, None, &url);
    let task = task("krx:005930:D");
    let mut progress = pending_progress(&[task.clone()]);
    let id = coordinate_id(&progress, &task);
    progress.coordinates.get_mut(&id).unwrap().kis_pages =
        Some(kis_pages::Journal::new("D", "20250101", "20260904").unwrap());
    let error = kis_pages::collect(&state, &task, "2026-09-04", fixture_now(), &mut progress, true)
        .await
        .err()
        .expect("shutdown must stop before page 2");
    server.abort();
    assert!(error.is::<crate::candle_store::collection_gate::ShuttingDown>(), "{error:#}");
    assert_eq!(calls.load(Ordering::SeqCst), 1, "page 2 must not be requested");
    let journal = progress.coordinates[&id].kis_pages.as_ref().unwrap();
    assert!(!journal.cursor.finished());
    // Page 2's durable call reservation is returned, not burned on a send that
    // shutdown forbids.
    assert_eq!(journal.calls, 1);
    assert_eq!(progress.coordinates[&id].kis_physical_calls, 1);
    // The shutdown error classifies as a deferral, never a provider failure.
    let class = classify_attempt_error(UpdateProvider::Kis, error);
    assert_eq!(class.error_class, "core_engine_shutting_down");
}

#[tokio::test]
async fn shutdown_error_defers_task_without_failure_or_attempt() {
    let owned_dir = temp_data_root("shutdown-defer");
    let root = owned_dir.as_str();
    let _owner = crate::series_ledger_store::test_owner(root);
    let task = UpdateTask {
        key: "krx:006380:D".into(), venue: "krx".into(), code: "006380".into(),
        period: "D".into(), catch_up: None,
    };
    let mut p: UpdateProgress = serde_json::from_value(serde_json::json!({
        "campaign_id":"shutdown-defer", "target_date":"2026-09-04",
        "halt": {"source":"kis", "date":"2026-09-04", "complete":true}
    })).unwrap();
    p.frozen_work_ref = crate::candle_due::freeze_work(root, &[task.clone()]).unwrap();
    parallel_update::migrate(&mut p, &[task.clone()], 0);
    let mut e = FixtureExecutor::default();
    e.push(
        &task.key,
        UpdateProvider::Kis,
        Err(fixture_error(
            UpdateErrorKind::Transient,
            "core_engine_shutting_down",
            "core_engine_shutting_down",
        )),
    );
    // Shutdown begins after the task was admitted, so the entry guard is not hit.
    let disposition = run_one_update_task(
        root, &mut p, &task, &mut e, &fixture_timing(), std::time::Instant::now(),
    )
    .await
    .unwrap();
    assert!(matches!(disposition, TaskDisposition::WindowDeferred));
    assert_eq!(e.calls, ["krx:006380:D:kis"]);
    let state = &p.coordinates[&coordinate_id(&p, &task)];
    assert_eq!(state.kis_attempts, 0, "reserved attempt must be returned");
    assert!(matches!(state.execution_state, UpdateExecutionState::KisQueued));
    assert!(p.failures.is_empty());
}
