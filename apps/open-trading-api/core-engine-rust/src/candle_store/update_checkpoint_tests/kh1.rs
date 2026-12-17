use super::super::kis_pages::{self, Journal, Termination};
use super::*;

async fn minute_gateway(
    fail_at: usize,
    legacy: bool,
) -> (
    String,
    Arc<Mutex<Vec<BTreeMap<String, String>>>>,
    tokio::task::JoinHandle<()>,
) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let captured = seen.clone();
    let app = axum::Router::new().route("/internal/candle-ingestion/domestic-equity/:code", axum::routing::get(
        move |axum::extract::Query(q): axum::extract::Query<BTreeMap<String,String>>| {
            let captured = captured.clone();
            async move {
                let n = { let mut c = captured.lock().unwrap(); c.push(q.clone()); c.len() };
                if legacy || n == fail_at { return (axum::http::StatusCode::BAD_REQUEST, axum::Json(serde_json::json!({"error":"fixture failure"}))); }
                let end = q["time"].clone();
                let rows: Vec<Value> = (0..380).map(|i| 540+i).chain(std::iter::once(930)).chain(960..1200).rev().map(|m| { format!("{:02}{:02}00", m/60,m%60) })
                    .filter(|t| *t <= end).take(120).map(|t| serde_json::json!({"stck_bsop_date":"20260930", "stck_cntg_hour":t,
                        "stck_oprc":"100", "stck_hgpr":"101", "stck_lwpr":"99", "stck_prpr":"100", "cntg_vol":"2"})).collect();
                let raw = serde_json::json!({"rt_cd":"0", "output2":rows}).to_string();
                (axum::http::StatusCode::OK, axum::Json(serde_json::json!({"request":q,"response_sha256":crate::candle_csv::sha(raw.as_bytes()), "raw_response":raw})))
            }
        }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let handle = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (format!("http://{address}"), seen, handle)
}
fn progress(t: &UpdateTask) -> UpdateProgress {
    let mut p = UpdateProgress {
        campaign_id: "kh1-fixture".into(),
        target_date: "2026-09-30".into(),
        ..Default::default()
    };
    p.coordinates.insert(
        coordinate_id(&p, t),
        UpdateCoordinateState {
            kis_pages: Some(Journal::new("1m", "20260930", "20260930").unwrap()),
            ..Default::default()
        },
    );
    p
}

#[tokio::test]
async fn kh1_page_failure_restart_matches_uninterrupted_and_budget_is_durable() {
    let mut outputs = Vec::new();
    for fail_at in [2, usize::MAX] {
        let root_dir = temp_data_root("kh1-resume");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        crate::collection_targets::test_admit(&root, &["005930"], &[]);
        let (url, seen, handle) = minute_gateway(fail_at, false).await;
        let state = fixture_engine_with_gateway(&root, None, &url);
        let task = task("krx:005930:1m");
        let mut p = progress(&task);
        let id = coordinate_id(&p, &task);
        let now = Utc::now();
        let first = kis_pages::collect(&state, &task, "2026-09-30", now, &mut p, true).await;
        if fail_at == 2 {
            assert!(first.is_err());
            eprintln!("first failure: {:#}", first.unwrap_err());
            assert_eq!(seen.lock().unwrap().len(), 2, "no hidden gateway resend");
            p = parallel_update::load(&root).unwrap();
            let journal = p.coordinates[&id].kis_pages.as_ref().unwrap();
            assert_eq!(journal.calls, 2);
            assert_eq!(journal.pages.len(), 1);
            assert_eq!(
                crate::candle_csv::read(&csv_path(&root, "krx", "1m", "005930"))
                    .unwrap()
                    .len(),
                0 // first page is exclusively unverified after-market rows
            );
            kis_pages::collect(&state, &task, "2026-09-30", now, &mut p, true)
                .await
                .unwrap_err();
            let queries = seen.lock().unwrap();
            assert_eq!(
                queries[1], queries[2],
                "resume starts at failed inner cursor"
            );
            assert_ne!(queries[0], queries[2]);
        } else {
            assert!(first.unwrap_err().to_string().contains("label_unverified"));
        }
        let p = parallel_update::load(&root).unwrap();
        let j = p.coordinates[&id].kis_pages.as_ref().unwrap();
        assert_eq!(j.cursor.termination, Some(Termination::RangeComplete));
        assert_eq!(j.pages.len(), 6);
        assert_eq!(j.calls, if fail_at == 2 { 7 } else { 6 });
        assert!(j.cursor.label_unverified);
        assert!(j.pending.is_none());
        assert!(j.pages[0].reason.contains("라벨 미확인 보류 krx/005930/1m date=20260930"));
        let before = seen.lock().unwrap().len();
        let mut resumed = p.clone();
        let error = kis_pages::collect(&state, &task, "2026-09-30", now, &mut resumed, true).await.unwrap_err();
        assert_eq!(classify_attempt_error(UpdateProvider::Kis, error).error_class, "label_unverified");
        assert_eq!(seen.lock().unwrap().len(), before, "held completed traversal never buys the same page");
        recompute_update_totals(&mut resumed);
        assert_eq!(resumed.kis_range_counts.get("label_unverified"), Some(&1));
        // BT #147 B: the leg's row-bearing pages (after-market-only pages have
        // no retained rows) merge once under the batch commit intent.
        let joined = j
            .pages
            .iter()
            .filter(|page| {
                let raw = std::fs::read_to_string(
                    Path::new(&root).join(format!(
                        "candle-ingestion/provider-raw/{}.json",
                        page.response_hash
                    )),
                )
                .unwrap();
                let payload: Value = serde_json::from_str(&raw).unwrap();
                payload["output2"].as_array().unwrap().iter().any(|row| {
                    row["stck_cntg_hour"]
                        .as_str()
                        .is_some_and(|time| time >= "090000" && time <= "153000")
                })
            })
            .map(|page| page.provider_document_id.as_str())
            .collect::<Vec<_>>()
            .join(",");
        let intent = format!("kh1:batch:{}", crate::candle_csv::sha(joined.as_bytes()));
        assert!(crate::candle_wal::collection_committed(&root, &csv_path(&root, "krx", "1m", "005930"), &intent).unwrap());
        let coordinate = resumed.coordinates.get_mut(&id).unwrap();
        coordinate.execution_state = UpdateExecutionState::KisInflight;
        coordinate.commit_intent = Some(intent);
        assert!(!parallel_update::recover_committed(&root, &mut resumed, &task).unwrap());
        assert!(j
            .pages
            .iter()
            .all(|p| p.response_hash.len() == 64 && !p.reason.is_empty()));
        let rows = crate::candle_csv::read(&csv_path(&root, "krx", "1m", "005930")).unwrap();
        assert_eq!(rows.len(), 381);
        for row in &rows {
            crate::candle_provenance::verify(
                &root,
                &crate::candle_wal::coordinate(&root, &csv_path(&root, "krx", "1m", "005930"))
                    .unwrap(),
                std::slice::from_ref(row),
            )
            .unwrap();
        }
        outputs.push(rows.iter().map(|r| r.candle.ts).collect::<Vec<_>>());
        handle.abort();
    }
    assert_eq!(outputs[0], outputs[1]);
}

#[tokio::test]
async fn kh1_new_core_old_gateway_rejects_once_without_downgrade() {
    let root_dir = temp_data_root("kh1-old-gw");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    crate::collection_targets::test_admit(&root, &["005930"], &[]);
    let (url, seen, handle) = minute_gateway(usize::MAX, true).await;
    let state = fixture_engine_with_gateway(&root, None, &url);
    let task = task("krx:005930:1m");
    let mut p = progress(&task);
    assert!(
        kis_pages::collect(&state, &task, "2026-09-30", Utc::now(), &mut p, true)
            .await
            .is_err()
    );
    assert_eq!(seen.lock().unwrap().len(), 1);
    assert_eq!(
        p.coordinates[&coordinate_id(&p, &task)].kis_physical_calls,
        1
    );
    assert!(p.coordinates[&coordinate_id(&p, &task)]
        .kis_pages
        .as_ref()
        .unwrap()
        .pages
        .is_empty());
    handle.abort();
}

#[tokio::test]
async fn kh1_pending_response_and_merge_before_checkpoint_replay_without_send() {
    let root_dir = temp_data_root("kh1-pending");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    crate::provider_bad_rows::tests::initialize(&root);
    let (url, seen, handle) = minute_gateway(usize::MAX, false).await;
    let state = fixture_engine_with_gateway(&root, None, &url);
    let task = task("krx:005930:1m");
    let mut p = progress(&task);
    let id = coordinate_id(&p, &task);
    let j = p
        .coordinates
        .get_mut(&id)
        .unwrap()
        .kis_pages
        .as_mut()
        .unwrap();
    j.cursor.inner_end = j.cursor.start + 599 * 60;
    let pending = kis_pages::fetch(&state, &task, &j.cursor, None)
        .await
        .unwrap();
    j.calls = 1;
    j.pending = Some(pending);
    p.coordinates.get_mut(&id).unwrap().kis_physical_calls = 1;
    save_update_progress(&root, &p).unwrap();
    let before_commit = p.clone();
    handle.abort();
    p = parallel_update::load(&root).unwrap();
    kis_pages::collect(&state, &task, "2026-09-30", Utc::now(), &mut p, true)
        .await
        .unwrap();
    let path = csv_path(&root, "krx", "1m", "005930");
    let first = std::fs::read(&path).unwrap();
    assert_eq!(crate::candle_csv::read(&path).unwrap().len(), 60);
    // Simulate loss of only the post-commit checkpoint; immutable raw + pending
    // page survives, and replay is idempotent even though the server is gone.
    save_update_progress(&root, &before_commit).unwrap();
    p = parallel_update::load(&root).unwrap();
    kis_pages::collect(&state, &task, "2026-09-30", Utc::now(), &mut p, true)
        .await
        .unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), first);
    assert_eq!(seen.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn kh1_persisted_call_cap_and_same_run_time_limit_send_nothing() {
    for time_cap in [false, true] {
        let root_dir = temp_data_root("kh1-cap");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        crate::collection_targets::test_admit(&root, &["005930"], &[]);
        let (url, seen, handle) = minute_gateway(usize::MAX, false).await;
        let state = fixture_engine_with_gateway(&root, None, &url);
        let task = task("krx:005930:1m");
        let mut p = progress(&task);
        let id = coordinate_id(&p, &task);
        let j = p
            .coordinates
            .get_mut(&id)
            .unwrap()
            .kis_pages
            .as_mut()
            .unwrap();
        if time_cap {
            j.deadline_utc = 0
        } else {
            j.calls = j.call_cap
        }
        save_update_progress(&root, &p).unwrap();
        if !time_cap {
            p = parallel_update::load(&root).unwrap();
        }
        assert!(
            kis_pages::collect(&state, &task, "2026-09-30", Utc::now(), &mut p, true)
                .await
                .unwrap_err()
                .to_string()
                .contains("cap_reached")
        );
        assert!(seen.lock().unwrap().is_empty());
        assert_eq!(
            p.coordinates[&id]
                .kis_pages
                .as_ref()
                .unwrap()
                .cursor
                .termination,
            Some(Termination::CapReached)
        );
        handle.abort();
    }
}

#[tokio::test]
async fn kh1_gateway_redirect_is_not_a_second_page_send() {
    let root_dir = temp_data_root("kh1-redirect");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    crate::collection_targets::test_admit(&root, &["005930"], &[]);
    let count = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let observed = count.clone();
    let app = axum::Router::new().route(
        "/internal/candle-ingestion/domestic-equity/:code",
        axum::routing::get(move || {
            let observed = observed.clone();
            async move {
                observed.fetch_add(1, Ordering::SeqCst);
                (
                    axum::http::StatusCode::TEMPORARY_REDIRECT,
                    [(
                        "location",
                        "/internal/candle-ingestion/domestic-equity/005930",
                    )],
                )
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let handle = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let state = fixture_engine_with_gateway(&root, None, &format!("http://{address}"));
    let task = task("krx:005930:1m");
    let mut p = progress(&task);
    assert!(
        kis_pages::collect(&state, &task, "2026-09-30", Utc::now(), &mut p, true)
            .await
            .unwrap_err()
            .to_string()
            .contains("307")
    );
    assert_eq!(count.load(Ordering::SeqCst), 1);
    handle.abort();
}

#[tokio::test]
async fn u10_alphanumeric_uses_kis_for_daily_and_minute() {
    for period in ["D", "1m"] {
        let root_dir = temp_data_root("kh1-alphanumeric");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        if period == "1m" {
            crate::collection_targets::test_admit(&root, &["0000A1"], &[]);
        }
        let task = task(&format!("krx:0000A1:{period}"));
        let mut p = UpdateProgress {
            campaign_id: "kh1-alpha".into(),
            target_date: "2026-09-30".into(),
            ..Default::default()
        };
        let mut executor = FixtureExecutor::default();
        for _ in 0..2 {
            executor.push(
                &task.key,
                UpdateProvider::Kis,
                Err(fixture_error(
                    UpdateErrorKind::Deterministic,
                    "provider_empty",
                    "fixture no data",
                )),
            );
        }
        run_one_update_task(
            &root,
            &mut p,
            &task,
            &mut executor,
            &fixture_timing(),
            std::time::Instant::now(),
        )
        .await
        .unwrap();
        assert_eq!(p.coordinates[&coordinate_id(&p, &task)].ls_attempts, 0);
        assert!(p.coordinates[&coordinate_id(&p, &task)].kis_attempts > 0);
        assert!(!p.fallback_counts.contains_key("invalid_domestic_equity_code"));
    }
}

#[tokio::test]
async fn kh1_restart_refreshes_deadline_once_and_preserves_physical_budgets() {
    let root_dir = temp_data_root("kh1-deadline-restart");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    crate::collection_targets::test_admit(&root, &["005930"], &[]);
    let (url, seen, handle) = minute_gateway(1, false).await;
    let state = fixture_engine_with_gateway(&root, None, &url);
    let task = task("krx:005930:1m");
    let mut p = progress(&task);
    let id = coordinate_id(&p, &task);
    let c = p.coordinates.get_mut(&id).unwrap();
    c.kis_physical_calls = 7;
    let j = c.kis_pages.as_mut().unwrap();
    j.calls = 7;
    j.call_cap = 17;
    j.execution_cap = 1234;
    j.deadline_utc = 0;
    save_update_progress(&root, &p).unwrap();
    p = parallel_update::load(&root).unwrap();
    let start = Utc::now().timestamp();
    // A failed first page still spends one reservation in the renewed run.
    let error = kis_pages::collect(&state, &task, "2026-09-30", Utc::now(), &mut p, true)
        .await
        .unwrap_err();
    assert!(error.to_string().contains("status=400"), "{error:#}");
    assert_eq!(seen.lock().unwrap().len(), 1);
    let c = &p.coordinates[&id];
    let j = c.kis_pages.as_ref().unwrap();
    assert_eq!(
        (j.calls, c.kis_physical_calls, j.call_cap, j.execution_cap),
        (8, 8, 17, 1234)
    );
    assert!((start + 300..=Utc::now().timestamp() + 300).contains(&j.deadline_utc));
    let deadline = j.deadline_utc;
    assert!(kis_pages::collect(&state, &task, "2026-09-30", Utc::now(), &mut p, true)
        .await
        .unwrap_err().to_string().contains("label_unverified"));
    assert_eq!(
        p.coordinates[&id].kis_pages.as_ref().unwrap().deadline_utc,
        deadline
    );
    assert_eq!(p.coordinates[&id].kis_physical_calls, 14); // prior 7 + failed 1 + six pages
    assert_eq!(seen.lock().unwrap().len(), 7);
    handle.abort();
}

struct Kh1HaltRealKis<'a> {
    state: &'a EngineState,
    status: &'static str,
    status_calls: usize,
    kis_classes: Vec<String>,
}
impl UpdateExecutor for Kh1HaltRealKis<'_> {
    fn execute<'a>(
        &'a mut self,
        _: &'a UpdateTask,
        provider: UpdateProvider,
        _: &'a str,
    ) -> Pin<
        Box<
            dyn Future<Output = std::result::Result<UpdateProviderSuccess, UpdateAttemptError>>
                + Send
                + 'a,
        >,
    > {
        assert!(matches!(provider, UpdateProvider::Kis));
        Box::pin(async {
            Err(fixture_error(
                UpdateErrorKind::Deterministic,
                "provider_response_invalid",
                "LS non-empty isolation fixture",
            ))
        })
    }
    fn execute_kis<'a>(
        &'a mut self,
        task: &'a UpdateTask,
        target: &'a str,
        progress: &'a mut UpdateProgress,
    ) -> Pin<
        Box<
            dyn Future<Output = std::result::Result<UpdateProviderSuccess, UpdateAttemptError>>
                + Send
                + 'a,
        >,
    > {
        Box::pin(async move {
            let result = kis_pages::collect(
                self.state,
                task,
                target,
                DateTime::parse_from_rfc3339("2026-09-04T11:11:00Z")
                    .unwrap()
                    .with_timezone(&Utc),
                progress,
                true,
            )
            .await
            .map_err(|e| classify_attempt_error(UpdateProvider::Kis, e));
            if let Err(e) = &result {
                self.kis_classes.push(e.error_class.clone());
            }
            result
        })
    }
    fn halt_status<'a>(
        &'a mut self,
        _: &'a str,
        _: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<halt::Check>> + Send + 'a>> {
        self.status_calls += 1;
        Box::pin(async move {
            Ok(halt::Check {
                status: self.status.into(),
                attempts: 1,
                proof_ids: vec!["fixture-status-proof".into()],
            })
        })
    }
}

#[tokio::test]
async fn kh1_legacy_without_kis_target_is_provider_empty_and_runs_halt_classification() {
    for (status, target_present) in [
        ("halted", false),
        ("not_halted", false),
        ("unverified", false),
        ("halted", true),
    ] {
        let root_dir = temp_data_root("kh1-halt-legacy");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        crate::provider_bad_rows::tests::initialize(&root);
        // A published target can count as stored only after calendar settlement.
        crate::candle_due::fixtures::write_ledgers(&root, &["005930"]);
        use_real_writer_ledger(&root);
        let path = csv_path(&root, "krx", "D", "005930");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let legacy = "1788220800,100,101,99,100,2\n"; // 2026-09-01, no provenance columns.
        std::fs::write(&path, legacy).unwrap();
        let seen = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let observed = seen.clone();
        let requests = Arc::new(Mutex::new(Vec::<Value>::new()));
        let captured = requests.clone();
        let app = axum::Router::new().route("/internal/candle-ingestion/domestic-equity/:code",
            axum::routing::get(move |axum::extract::Query(q): axum::extract::Query<BTreeMap<String, String>>| {
                let observed = observed.clone(); let captured = captured.clone(); async move {
                observed.fetch_add(1, Ordering::SeqCst);
                let mut dates = vec!["20260902", "20260903"];
                if target_present { dates.push("20260904"); }
                let rows: Vec<_> = dates.into_iter()
                    .filter(|date| *date >= q["from"].as_str() && *date <= q["to"].as_str())
                    .map(|date| serde_json::json!({"stck_bsop_date":date,
                    "stck_oprc":"100", "stck_hgpr":"101", "stck_lwpr":"99", "stck_clpr":"100", "acml_vol":"2"})).collect();
                let mut request = serde_json::to_value(&q).unwrap();
                request["returned_dates"] = serde_json::json!(rows.iter()
                    .map(|row| row["stck_bsop_date"].clone()).collect::<Vec<_>>());
                captured.lock().unwrap().push(request);
                let raw = serde_json::json!({"rt_cd":"0", "output2":rows}).to_string();
                axum::Json(serde_json::json!({"request":{}, "response_sha256":crate::candle_csv::sha(raw.as_bytes()), "raw_response":raw}))
            }}));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let handle = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let state = fixture_engine_with_gateway(&root, None, &url);
        let task = task("krx:005930:D");
        let mut p: UpdateProgress = serde_json::from_value(serde_json::json!({
            "campaign_id":"kh1-halt", "target_date":"2026-09-04",
            "halt":{"source":"kis", "date":"2026-09-04", "complete":true}
        }))
        .unwrap();
        let mut executor = Kh1HaltRealKis {
            state: &state,
            status,
            status_calls: 0,
            kis_classes: vec![],
        };
        run_one_update_task(
            &root,
            &mut p,
            &task,
            &mut executor,
            &fixture_timing(),
            std::time::Instant::now(),
        )
        .await
        .unwrap();
        if target_present {
            let c = &p.coordinates[&coordinate_id(&p, &task)];
            assert_eq!(c.coverage_state, UpdateCoverageState::CompleteKis);
            assert_eq!(c.ls_attempts, 0);
            assert_eq!(executor.status_calls, 0);
            assert!(executor.kis_classes.is_empty());
            assert_daily_suffix_then_empty_prefix(&requests.lock().unwrap(),
                "20260805", "20260904", "20260902");
            let journal = c.kis_pages.as_ref().unwrap();
            assert_eq!(journal.calls, 2);
            assert_eq!(c.kis_physical_calls, 2);
            assert_eq!(journal.cursor.termination, Some(Termination::RangeComplete));
            assert!(journal.pending.is_none());
            assert_eq!(journal.pages.len(), 2);
            let rows = crate::candle_csv::read(&path).unwrap();
            assert_eq!(rows[0].source, "legacy_unattributed");
            assert_eq!(rows[0].candle.ts, 1788220800);
            assert_eq!(rows[0].candle.close, 100.);
            assert!(rows.iter().any(|r| r.source == "kis"));
            handle.abort();
            continue;
        }
        let sent = requests.lock().unwrap().clone();
        assert_eq!(sent.len(), 1); // target absence is rejected before paging/merge
        assert_daily_chart_request(&sent[0], "20260805", "20260904");
        assert_eq!(sent[0]["returned_dates"], serde_json::json!(["20260902", "20260903"]));
        let expected = "provider_empty";
        assert_eq!(
            executor.kis_classes,
            vec![expected; if status == "halted" { 1 } else { 2 }]
        );
        assert_eq!(executor.status_calls, usize::from(!target_present));
        let id = coordinate_id(&p, &task);
        let c = &p.coordinates[&id];
        assert_eq!(
            c.coverage_state,
            if status == "halted" && !target_present {
                UpdateCoverageState::NotExpected
            } else {
                UpdateCoverageState::MissingTerminal
            }
        );
        assert_eq!(c.ls_attempts, 0);
        assert_eq!(c.kis_physical_calls, 1);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), legacy);
        let j = c.kis_pages.as_ref().unwrap();
        assert_eq!(j.calls, 1);
        assert!(j.pages.is_empty()); // rejected page was never committed/advanced
        let pending = j.pending.as_ref().unwrap();
        assert_eq!(pending.page.response_hash.len(), 64);
        assert!(Path::new(&root)
            .join(&pending.provider.raw_response_ref)
            .is_file());
        // Recovery reuses the exact response, preserving the same error class.
        save_update_progress(&root, &p).unwrap();
        let mut resumed = parallel_update::load(&root).unwrap();
        let error = halt::provider_scope(
            true,
            kis_pages::collect(&state, &task, "2026-09-04", Utc::now(), &mut resumed, true),
        )
        .await
        .unwrap_err();
        assert_eq!(
            classify_attempt_error(UpdateProvider::Kis, error).error_class,
            expected
        );
        assert_eq!(seen.load(Ordering::SeqCst), 1);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), legacy);
        handle.abort();
    }
}

#[tokio::test]
async fn degate_weekday_daily_without_calendar_stores_received_today() {
    let root_dir = temp_data_root("degate-daily");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    // The shared legacy test owner seeds a calendar; remove that fixture so this
    // scenario exercises actual absence throughout the provider/write path.
    std::fs::remove_file(Path::new(&root).join("shared/market-calendar/market-ledger.json")).unwrap();
    crate::provider_bad_rows::tests::initialize(&root);
    let seen = Arc::new(Mutex::new(Vec::<BTreeMap<String, String>>::new()));
    let captured = seen.clone();
    let app = axum::Router::new().route("/internal/candle-ingestion/domestic-equity/:code",
        axum::routing::get(move |axum::extract::Query(q): axum::extract::Query<BTreeMap<String,String>>| {
            captured.lock().unwrap().push(q.clone());
            async move {
                let rows: Vec<_> = ["20261109", "20261110"].into_iter()
                    .filter(|date| *date >= q["from"].as_str() && *date <= q["to"].as_str())
                    .map(|date| serde_json::json!({"stck_bsop_date":date,
                        "stck_oprc":"100", "stck_hgpr":"112", "stck_lwpr":"99",
                        "stck_clpr":"110", "acml_vol":"7"})).collect();
                let raw = serde_json::json!({"rt_cd":"0","output2":rows}).to_string();
                axum::Json(serde_json::json!({"request":q,
                    "response_sha256":crate::candle_csv::sha(raw.as_bytes()), "raw_response":raw}))
            }
        }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let state = fixture_engine_with_gateway(&root, None, &url);
    let task = task("krx:005930:D");
    let mut p = UpdateProgress { campaign_id:"degate-daily".into(),
        target_date:"2026-11-10".into(), ..Default::default() };
    p.coordinates.insert(coordinate_id(&p,&task), UpdateCoordinateState {
        kis_pages:Some(Journal::new("D","20261109","20261110").unwrap()),
        ..Default::default()
    });
    let now = chrono::DateTime::parse_from_rfc3339("2026-11-10T01:00:00Z").unwrap().with_timezone(&Utc);
    assert!(!Path::new(&root).join("shared/market-calendar/market-ledger.json").exists());
    let result = kis_pages::collect(&state,&task,"2026-11-10",now,&mut p,true).await.unwrap();
    assert!(matches!(result,UpdateProviderSuccess::Complete{rows:2,..}));
    let rows = crate::candle_csv::read(&csv_path(&root,"krx","D","005930")).unwrap();
    assert_eq!(rows.iter().map(|r|r.candle).collect::<Vec<_>>(), vec![
        Candle::new(1794182400,100.,112.,99.,110.,7.),
        Candle::new(1794268800,100.,112.,99.,110.,7.),
    ]);
    assert_eq!(seen.lock().unwrap().len(),1);
    assert!(!Path::new(&root).join("shared/market-calendar/market-ledger.json").exists());
    server.abort();
    let _ = std::fs::remove_dir_all(root);
}
