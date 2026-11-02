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
    let observe_pending = async {
        for _ in 0..100 {
            let saved = current_update_progress(&root);
            if let Some(pending) = saved
                .coordinates
                .get(&id)
                .and_then(|c| c.kis_pages.as_ref())
                .and_then(|j| j.pending.clone())
            {
                return pending;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        panic!("received response must be durably pending while the parser is held");
    };
    let (result, pending) = tokio::join!(
        kis_pages::collect(
            &state,
            &task,
            "2026-09-04",
            fixture_now(),
            &mut progress,
            true
        ),
        observe_pending,
    );
    gateway.release_parser();
    result.expect("received-page storage must outlive temporary parser contention");
    assert_eq!(gateway.calls.load(Ordering::SeqCst), 1);
    let journal = progress.coordinates[&id].kis_pages.as_ref().unwrap();
    assert_eq!((journal.calls, journal.pages.len()), (1, 1));
    assert_eq!(progress.coordinates[&id].kis_physical_calls, 1);
    assert!(journal.pending.is_none());
    assert_eq!(
        journal.cursor.termination,
        Some(kis_pages::Termination::RangeComplete)
    );
    let path = csv_path(&root, "krx", "D", "005930");
    let before = std::fs::read(&path).unwrap();
    let intent = format!("kh1:{}", pending.page.provider_document_id);
    assert!(crate::candle_wal::collection_committed(&root, &path, &intent).unwrap());

    // Simulate merge success followed by a crash before the page checkpoint.
    let journal = progress
        .coordinates
        .get_mut(&id)
        .unwrap()
        .kis_pages
        .as_mut()
        .unwrap();
    journal.cursor = pending.page.cursor_before.clone();
    journal.pages.clear();
    journal.pending = Some(pending);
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
    gateway.server.abort();
}

#[tokio::test]
async fn generation_busy_pending_exhausts_without_cursor_or_budget_change_and_other_task_advances()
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
    let pending = journal.pending.as_ref().unwrap();
    assert_eq!(
        serde_json::to_value(&journal.cursor).unwrap(),
        serde_json::to_value(&pending.page.cursor_before).unwrap()
    );
    assert_eq!(
        crate::candle_csv::sha(
            &std::fs::read(Path::new(&root).join(&pending.provider.raw_response_ref)).unwrap()
        ),
        pending.page.response_hash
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
    gateway.server.abort();
}
