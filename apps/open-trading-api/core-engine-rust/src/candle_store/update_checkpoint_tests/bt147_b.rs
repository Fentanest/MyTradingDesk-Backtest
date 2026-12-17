//! BT #147 B: end-of-leg batched commits, leg timing events, and #153 follow-ups.
use super::*;
use serde_json::{Map, Value};
use std::path::Path;
use tracing_subscriber::{layer::Context, prelude::*, Layer};

fn day_candle(date: &str) -> Candle {
    let ts = NaiveDate::parse_from_str(date, "%Y-%m-%d")
        .unwrap()
        .and_hms_opt(0, 0, 0)
        .unwrap()
        .and_utc()
        .timestamp();
    Candle::new(ts, 100., 101., 99., 100., 10.)
}

fn bt_row(date: &str, close: f64) -> crate::candle_csv::Row {
    let ts = NaiveDate::parse_from_str(date, "%Y-%m-%d")
        .unwrap()
        .and_hms_opt(0, 0, 0)
        .unwrap()
        .and_utc()
        .timestamp();
    crate::candle_csv::Row::legacy(Candle::new(ts, close, close + 1.0, close - 1.0, close, 10.0))
}

async fn seed_closed_ls(root: &str, venue: &str, period: &str, code: &str, rows: &[Candle]) -> Result<usize> {
    use chrono::Datelike;
    let last = DateTime::from_timestamp(rows.iter().map(|r| r.ts).max().unwrap(), 0)
        .unwrap()
        .date_naive();
    let after = match period {
        "W" => last + Duration::days(7 - i64::from(last.weekday().num_days_from_monday())),
        "M" => last.with_day(1).unwrap().checked_add_months(chrono::Months::new(1)).unwrap(),
        "Y" => NaiveDate::from_ymd_opt(last.year() + 1, 1, 1).unwrap(),
        _ => last.succ_opt().unwrap(),
    };
    let raw = serde_json::to_string(rows).unwrap();
    crate::candle_provenance::scope(async {
        crate::candle_provenance::capture(crate::candle_ingestion::ProviderProof {
            provider: "ls".into(),
            endpoint_tr: "t8451".into(),
            request_hash: crate::candle_csv::sha(b"closed LS period fixture"),
            response_hash: crate::candle_csv::sha(raw.as_bytes()),
            raw_response: raw,
            response_at: after.and_hms_opt(9, 0, 0).unwrap().and_utc().to_rfc3339(),
            ..Default::default()
        });
        merge_write(root, venue, period, code, rows).await
    })
    .await
}

struct Gateway {
    url: String,
    queries: Arc<Mutex<Vec<BTreeMap<String, String>>>>,
    server: tokio::task::JoinHandle<()>,
}

async fn gateway(dates: Vec<String>, hang_at: Option<usize>) -> Gateway {
    let queries = Arc::new(Mutex::new(Vec::new()));
    let seen = queries.clone();
    let app = axum::Router::new().route(
        "/internal/candle-ingestion/domestic-equity/:code",
        axum::routing::get(
            move |axum::extract::Query(query): axum::extract::Query<BTreeMap<String, String>>| {
                let (seen, dates) = (seen.clone(), dates.clone());
                async move {
                    let number = {
                        let mut seen = seen.lock().unwrap();
                        seen.push(query.clone());
                        seen.len()
                    };
                    if hang_at == Some(number) {
                        std::future::pending::<()>().await;
                    }
                    let from = query.get("from").cloned().unwrap_or_default();
                    let to = query.get("to").cloned().unwrap_or_default();
                    let rows: Vec<_> = dates
                        .iter()
                        .filter(|d| **d >= from && **d <= to)
                        .rev()
                        .map(|d| serde_json::json!({"stck_bsop_date": d, "stck_oprc": "10",
                            "stck_hgpr": "11", "stck_lwpr": "9", "stck_clpr": "10", "acml_vol": "5"}))
                        .collect();
                    let raw = serde_json::json!({"rt_cd":"0","msg_cd":"MCA00000","msg1":"ok","output2":rows}).to_string();
                    axum::Json(serde_json::json!({
                        "request": {"from": from, "to": to},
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
    Gateway { url, queries, server }
}

async fn priced_gateway(rows: Vec<(String, String)>) -> Gateway {
    let queries = Arc::new(Mutex::new(Vec::new()));
    let seen = queries.clone();
    let app = axum::Router::new().route(
        "/internal/candle-ingestion/domestic-equity/:code",
        axum::routing::get(
            move |axum::extract::Query(query): axum::extract::Query<BTreeMap<String, String>>| {
                let (seen, rows) = (seen.clone(), rows.clone());
                async move {
                    seen.lock().unwrap().push(query.clone());
                    let from = query.get("from").cloned().unwrap_or_default();
                    let to = query.get("to").cloned().unwrap_or_default();
                    let payload: Vec<_> = rows
                        .iter()
                        .filter(|(date, _)| date.as_str() >= from.as_str() && date.as_str() <= to.as_str())
                        .rev()
                        .map(|(date, close)| {
                            serde_json::json!({
                                "stck_bsop_date": date,
                                "stck_oprc": close,
                                "stck_hgpr": close,
                                "stck_lwpr": close,
                                "stck_clpr": close,
                                "acml_vol": "5"
                            })
                        })
                        .collect();
                    let raw = serde_json::json!({
                        "rt_cd": "0", "msg_cd": "MCA00000", "msg1": "ok", "output2": payload
                    })
                    .to_string();
                    axum::Json(serde_json::json!({
                        "request": {"from": from, "to": to},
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
    Gateway { url, queries, server }
}

struct Fields(Map<String, Value>);
impl tracing::field::Visit for Fields {
    fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
        self.0.insert(field.name().into(), Value::from(value));
    }
    fn record_u64(&mut self, field: &tracing::field::Field, value: u64) {
        self.0.insert(field.name().into(), Value::from(value));
    }
    fn record_i64(&mut self, field: &tracing::field::Field, value: i64) {
        self.0.insert(field.name().into(), Value::from(value));
    }
    fn record_bool(&mut self, field: &tracing::field::Field, value: bool) {
        self.0.insert(field.name().into(), Value::from(value));
    }
    fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
        self.0.insert(field.name().into(), Value::from(format!("{value:?}")));
    }
}
struct EventLayer {
    captured: Arc<Mutex<Vec<Map<String, Value>>>>,
}
impl<S: tracing::Subscriber> Layer<S> for EventLayer {
    fn on_event(&self, event: &tracing::Event<'_>, _: Context<'_, S>) {
        let mut fields = Fields(Map::new());
        event.record(&mut fields);
        if fields.0.get("event").and_then(Value::as_str) == Some("kr_update_leg_timing") {
            self.captured.lock().unwrap().push(fields.0);
        }
    }
}

fn capture_leg_timing<T>(f: impl FnOnce() -> T) -> (T, Vec<Map<String, Value>>) {
    let captured = Arc::new(Mutex::new(Vec::new()));
    let new_subscriber = || {
        tracing_subscriber::registry().with(EventLayer {
            captured: captured.clone(),
        })
    };
    // tracing-core caches callsite interest process-wide; keep a second live
    // dispatch so concurrent tests hitting emit_leg_timing without a thread-local
    // subscriber still evaluate the shared callsite as enabled.
    let _interest_keeper = tracing::Dispatch::new(new_subscriber());
    let subscriber = new_subscriber();
    let result = tracing::subscriber::with_default(subscriber, f);
    let events = captured.lock().unwrap().clone();
    (result, events)
}

async fn prepare_w_root(root: &str) {
    crate::provider_bad_rows::tests::initialize(root);
    write_master(root, &["000001", "000002"]);
    use_real_writer_ledger(root);
    merge_write(root, "krx", "D", "000001", &[day_candle("2026-09-04")])
        .await
        .unwrap();
}

#[test]
fn bt147_b_multipage_regular_leg_merges_once_and_emits_timing() {
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let root_dir = temp_data_root("bt147-b-w-batch");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    let (mock, state, task, mut progress, id) = runtime.block_on(async {
        prepare_w_root(&root).await;
        let mock = gateway(vec![
        "20240301".into(),
        "20240906".into(),
        "20250307".into(),
        "20250905".into(),
        "20260306".into(),
        "20260904".into(),
    ], None).await;
        let state = fixture_engine_with_gateway(&root, None, &mock.url);
        let task = task("krx:000002:W");
        let mut progress = UpdateProgress { target_date: "2026-09-04".into(), ..Default::default() };
        let id = coordinate_id(&progress, &task);
        progress.coordinates.insert(id.clone(), UpdateCoordinateState::default());
        (mock, state, task, progress, id)
    });
    crate::candle_wal::test_merge_runtime_reset();
    let (result, captured) = capture_leg_timing(|| {
        runtime.block_on(kis_pages::collect(
            &state,
            &task,
            "2026-09-04",
            fixture_now(),
            &mut progress,
            true,
        ))
    });
    result.unwrap();
    let queries = mock.queries.lock().unwrap().len();
    assert!(queries > 1, "W full history must span multiple pages: {queries}");
    assert_eq!(crate::candle_wal::test_merge_runtime_count(), 1, "one end-of-leg merge");
    let journal = progress.coordinates[&id].kis_pages.as_ref().unwrap();
    assert!(journal.staged.is_empty() && journal.pending.is_none());
    assert_eq!(journal.pages.len(), queries);
    let stored = read_candles(&root, "krx", "W", "000002");
    assert_eq!(stored.len(), 6, "multiple non-empty pages merged into one leg");
    assert!(stored.iter().any(|row| row.ts == day_candle("2026-09-04").ts));
    assert_eq!(captured.len(), 1, "one timing event per leg: {captured:#?}");
    let event = &captured[0];
    assert_eq!(event["mode"], "update");
    assert_eq!(event["coordinate"], "krx:000002:W");
    assert_eq!(event["period"], "W");
    assert_eq!(event["calls"].as_u64(), Some(queries as u64));
    for field in [
        "kis_wait_ms", "raw_save_ms", "merge_wal_ms", "coordinate_write_ms", "lock_slot_wait_ms",
    ] {
        assert!(event.contains_key(field), "missing {field}: {event:?}");
    }
    mock.server.abort();
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn bt147_b_leg_timing_marks_backfill_mode() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let root_dir = temp_data_root("bt147-b-backfill-mode");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    let (mock, state, task, mut progress) = runtime.block_on(async {
        prepare_w_root(&root).await;
        let mock = gateway(vec!["20260904".into()], None).await;
        let state = fixture_engine_with_gateway(&root, None, &mock.url);
        let task = task("krx:000002:W");
        let mut progress = UpdateProgress {
            target_date: "2026-09-04".into(),
            ..Default::default()
        };
        let id = coordinate_id(&progress, &task);
        progress
            .coordinates
            .insert(id, UpdateCoordinateState::default());
        (mock, state, task, progress)
    });
    let (result, captured) = capture_leg_timing(|| {
        runtime.block_on(kis_pages::collect(
            &state,
            &task,
            "2026-09-04",
            fixture_now(),
            &mut progress,
            false,
        ))
    });
    result.unwrap();
    assert_eq!(captured.len(), 1, "backfill emits one timing event: {captured:#?}");
    assert_eq!(captured[0]["mode"], "backfill");
    assert_eq!(captured[0]["coordinate"], "krx:000002:W");
    mock.server.abort();
    let _ = std::fs::remove_dir_all(&root);
}

#[tokio::test]
async fn bt147_b_interrupted_multipage_leg_resumes_without_repurchase_or_changed_rows() {
    let root_dir = temp_data_root("bt147-b-resume");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    prepare_w_root(&root).await;
    let dates: Vec<String> = [
        "20240301", "20240906", "20250307", "20250905", "20260306", "20260904",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    let first = gateway(dates.clone(), Some(6)).await;
    let state = fixture_engine_with_gateway(&root, None, &first.url);
    let task = task("krx:000002:W");
    let mut progress = UpdateProgress { target_date: "2026-09-04".into(), ..Default::default() };
    let id = coordinate_id(&progress, &task);
    progress.coordinates.insert(id.clone(), UpdateCoordinateState::default());
    let checkpoint = Path::new(&root).join("bt147-b-checkpoint.json");
    tokio::select! {
        _ = KIS_PAGE_CHECKPOINT.scope(checkpoint.clone(),
            kis_pages::collect(&state, &task, "2026-09-04", fixture_now(), &mut progress, true)) => panic!("walk must hang"),
        _ = async { while first.queries.lock().unwrap().len() < 6 { tokio::time::sleep(std::time::Duration::from_millis(5)).await } } => {}
    }
    first.server.abort();
    let mut resumed: UpdateProgress = serde_json::from_slice(&std::fs::read(&checkpoint).unwrap()).unwrap();
    let journal = resumed.coordinates[&id].kis_pages.as_ref().unwrap();
    assert_eq!(journal.staged.len(), 5);
    assert!(journal.pending.is_none());
    assert!(read_candles(&root, "krx", "W", "000002").is_empty());
    let resume_to = journal.cursor.date(journal.cursor.inner_end);
    let second = gateway(dates.clone(), None).await;
    let state2 = fixture_engine_with_gateway(&root, None, &second.url);
    crate::candle_wal::test_merge_runtime_reset();
    KIS_PAGE_CHECKPOINT.scope(checkpoint.clone(),
        kis_pages::collect(&state2, &task, "2026-09-04", fixture_now(), &mut resumed, true))
        .await
        .unwrap();
    let queries = second.queries.lock().unwrap().clone();
    assert!(!queries.is_empty());
    assert_eq!(queries[0]["to"], resume_to, "resume continues after staged pages");
    assert!(
        queries.iter().all(|q| q["to"].as_str() <= resume_to.as_str()),
        "staged pages must not be bought again: {queries:?}"
    );
    assert_eq!(crate::candle_wal::test_merge_runtime_count(), 1, "resumed leg merges once");
    assert!(resumed.coordinates[&id].kis_pages.as_ref().unwrap().staged.is_empty());
    let resumed_rows = read_candles(&root, "krx", "W", "000002");
    assert_eq!(resumed_rows.len(), 6);
    second.server.abort();

    let base_dir = temp_data_root("bt147-b-baseline");
    let base_root = base_dir.as_str().to_owned();
    let _base_owner = crate::series_ledger_store::test_owner(&base_root);
    prepare_w_root(&base_root).await;
    let baseline_gateway = gateway(dates, None).await;
    let baseline_state = fixture_engine_with_gateway(&base_root, None, &baseline_gateway.url);
    let mut baseline_progress = UpdateProgress { target_date: "2026-09-04".into(), ..Default::default() };
    baseline_progress.coordinates.insert(id.clone(), UpdateCoordinateState::default());
    kis_pages::collect(&baseline_state, &task, "2026-09-04", fixture_now(), &mut baseline_progress, true)
        .await
        .unwrap();
    assert_eq!(resumed_rows, read_candles(&base_root, "krx", "W", "000002"));
    baseline_gateway.server.abort();
    let _ = std::fs::remove_dir_all(root);
    let _ = std::fs::remove_dir_all(base_root);
}

#[tokio::test]
async fn bt147_b_batched_commit_keeps_basis_mismatch_rejection() {
    let root_dir = temp_data_root("bt147-b-basis");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    crate::provider_bad_rows::tests::initialize(&root);
    write_master(&root, &["000001"]);
    use_real_writer_ledger(&root);
    seed_closed_ls(&root, "krx", "W", "000001", &[
        day_candle("2025-01-03"),
        day_candle("2025-06-06"),
        day_candle("2026-07-03"),
        day_candle("2026-08-28"),
    ]).await.unwrap();
    let dates = ["2025-01-03", "2025-06-06", "2026-07-03", "2026-08-28", "2026-09-04"];
    let adjusted: Vec<_> = dates.iter().map(|d| bt_row(d, 50.0)).collect();
    let mock = provider(&root, adjusted).await;
    let task = task("krx:000001:W");
    let mut progress = UpdateProgress { target_date: "2026-09-04".into(), ..Default::default() };
    let id = coordinate_id(&progress, &task);
    progress.coordinates.insert(id.clone(), UpdateCoordinateState::default());
    crate::candle_wal::test_merge_runtime_reset();
    let error = kis_pages::collect(&mock.state, &task, "2026-09-04", fixture_now(), &mut progress, true)
        .await
        .unwrap_err();
    assert!(error.to_string().contains("basis_mismatch"), "{error:#}");
    assert_eq!(mock.requests.lock().unwrap().len(), 2, "two pages in one batched commit");
    assert_eq!(crate::candle_wal::test_merge_runtime_count(), 1);
    let stored = read_candles(&root, "krx", "W", "000001");
    assert!(stored.iter().all(|row| (row.close - 100.0).abs() < 0.01), "rejected batch preserves stored rows");
    assert!(progress.coordinates[&id].kis_pages.as_ref().is_some_and(|j| !j.staged.is_empty()));
    mock.server.abort();
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn bt147_b_marker_delete_failure_preserves_original_error() {
    let root_dir = temp_data_root("bt147-b-marker-fail");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    write_master(&root, &["000001"]);
    use_real_writer_ledger(&root);
    seed_closed_ls(&root, "krx", "W", "000001", &[
        day_candle("2025-01-03"),
        day_candle("2025-06-06"),
        day_candle("2026-07-03"),
        day_candle("2026-08-28"),
    ]).await.unwrap();
    // Mark the coordinate as previously full-range verified.
    let coordinate = "candle-store/krx/W/000001.csv";
    let dates = ["2025-01-03", "2025-06-06", "2026-07-03", "2026-08-28", "2026-09-04"];
    let original: Vec<_> = dates.iter().map(|d| bt_row(d, 100.0)).collect();
    let mock = provider(&root, original).await;
    let task = task("krx:000001:W");
    let mut progress = UpdateProgress { target_date: "2026-09-04".into(), ..Default::default() };
    let id = coordinate_id(&progress, &task);
    progress.coordinates.insert(id.clone(), UpdateCoordinateState::default());
    kis_pages::collect(&mock.state, &task, "2026-09-04", fixture_now(), &mut progress, true)
        .await
        .unwrap();
    mock.server.abort();
    let marker = period_completion::verification_path(&root, coordinate);
    assert!(marker.exists());
    std::fs::remove_file(&marker).unwrap();
    std::fs::create_dir(&marker).unwrap();

    let adjusted: Vec<_> = dates.iter().map(|d| bt_row(d, 50.0)).collect();
    let mock = provider(&root, adjusted).await;
    let mut progress = UpdateProgress { target_date: "2026-09-04".into(), ..Default::default() };
    progress.coordinates.insert(id.clone(), UpdateCoordinateState::default());
    let error = kis_pages::collect(&mock.state, &task, "2026-09-04", fixture_now(), &mut progress, true)
        .await
        .unwrap_err();
    assert!(error.to_string().contains("basis_mismatch"), "marker deletion failure must not replace original error: {error:#}");
    assert!(marker.is_dir(), "the failed marker path remains a directory");
    mock.server.abort();
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn bt147_b_lock_contention_requeues_d_before_other_periods() {
    let root_dir = temp_data_root("bt147-b-lock");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    write_master(&root, &["000001"]);
    crate::collection_targets::test_admit(&root, &["000001"], &[]);
    for period in ["D", "1m", "W", "M"] {
        std::fs::create_dir_all(Path::new(&root).join(format!("candle-store/krx/{period}")))
            .unwrap();
    }
    let tasks = vec![
        task("krx:000001:D"),
        task("krx:000001:1m"),
        task("krx:000001:W"),
        task("krx:000001:M"),
    ];
    let mut progress = UpdateProgress {
        campaign_id: "bt147-b-lock".into(),
        target_date: "2026-09-04".into(),
        periods: vec!["D".into(), "1m".into(), "W".into(), "M".into()],
        ..Default::default()
    };
    parallel_update::migrate(&mut progress, &tasks, 0);
    #[derive(Clone)]
    struct Recorder {
        calls: Arc<Mutex<Vec<String>>>,
    }
    impl UpdateExecutor for Recorder {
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
                dyn Future<
                        Output = std::result::Result<
                            UpdateProviderSuccess,
                            UpdateAttemptError,
                        >,
                    > + Send
                    + 'a,
            >,
        > {
            Box::pin(async move {
                self.calls.lock().unwrap().push(task.key.clone());
                Ok(UpdateProviderSuccess::Complete {
                    rows: 1,
                    proof_ids: vec![],
                })
            })
        }
    }
    let recorder = Recorder {
        calls: Arc::new(Mutex::new(Vec::new())),
    };
    let calls = recorder.calls.clone();
    let d = tasks.iter().find(|t| t.period == "D").unwrap();
    let m = tasks.iter().find(|t| t.period == "M").unwrap();
    let d_lock = collection_gate::coordinate_lock(&root, &d.venue, &d.period, &d.code);
    let d_guard = d_lock.lock().await;
    let m_lock = collection_gate::coordinate_lock(&root, &m.venue, &m.period, &m.code);
    let m_guard = m_lock.lock().await;
    let hold_started = tokio::time::Instant::now();
    let timing = fixture_timing();
    let started = std::time::Instant::now();
    let run = parallel_update::run(&root, &mut progress, &tasks, &recorder, &timing, started);
    tokio::pin!(run);
    tokio::select! {
        result = &mut run => panic!("run must wait while D/M coordinate locks are held: {result:?}"),
        _ = async {
            let deadline = hold_started + std::time::Duration::from_secs(4);
            loop {
                let calls = calls.lock().unwrap().clone();
                if calls.iter().any(|key| key == "krx:000001:1m")
                    && calls.iter().any(|key| key == "krx:000001:W")
                    && hold_started.elapsed() >= std::time::Duration::from_secs(2)
                {
                    break;
                }
                assert!(
                    tokio::time::Instant::now() < deadline,
                    "peers must progress while D lock is held: {calls:?}"
                );
                tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            }
        } => {}
    }
    {
        let calls = calls.lock().unwrap();
        assert!(calls.iter().any(|key| key == "krx:000001:1m"), "{calls:?}");
        assert!(calls.iter().any(|key| key == "krx:000001:W"), "{calls:?}");
        assert!(!calls.iter().any(|key| key == "krx:000001:D"), "{calls:?}");
        assert!(!calls.iter().any(|key| key == "krx:000001:M"), "{calls:?}");
    }
    drop(d_guard);
    drop(m_guard);
    collection_gate::changed(&root).notify_waiters();
    run.as_mut().await.unwrap();
    let calls = calls.lock().unwrap().clone();
    let d_pos = calls
        .iter()
        .position(|key| key == "krx:000001:D")
        .unwrap_or_else(|| panic!("D missing after release: {calls:?}"));
    let m_pos = calls
        .iter()
        .position(|key| key == "krx:000001:M")
        .unwrap_or_else(|| panic!("M missing after release: {calls:?}"));
    assert!(d_pos < m_pos, "D must run before pending M immediately after release: {calls:?}");
    assert_eq!(calls.len(), 4, "{calls:?}");
    drop(run);
    let _ = std::fs::remove_dir_all(&root);
}

#[tokio::test]
async fn bt147_b_batched_merge_latest_label_wins_inside_same_bucket() {
    let root_dir = temp_data_root("bt147-b-bucket-label");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    prepare_w_root(&root).await;
    let mock = priced_gateway(vec![
        ("20250905".into(), "50".into()),
        ("20260901".into(), "100.0".into()),
        ("20260904".into(), "100.4".into()),
    ])
    .await;
    let state = fixture_engine_with_gateway(&root, None, &mock.url);
    let task = task("krx:000002:W");
    let mut progress = UpdateProgress {
        target_date: "2026-09-04".into(),
        ..Default::default()
    };
    let id = coordinate_id(&progress, &task);
    progress
        .coordinates
        .insert(id.clone(), UpdateCoordinateState::default());
    crate::candle_wal::test_merge_runtime_reset();
    kis_pages::collect(
        &state,
        &task,
        "2026-09-04",
        fixture_now(),
        &mut progress,
        true,
    )
    .await
    .unwrap();
    let queries = mock.queries.lock().unwrap().len();
    assert!(queries > 1, "same-bucket rows share a multi-page leg: {queries}");
    assert_eq!(crate::candle_wal::test_merge_runtime_count(), 1, "one batched merge");
    let stored = read_candles(&root, "krx", "W", "000002");
    assert_eq!(stored.len(), 2, "one row per W bucket: {stored:?}");
    let latest = stored
        .iter()
        .find(|row| row.ts == day_candle("2026-09-04").ts)
        .expect("latest label of the 2026-W36 bucket");
    assert!((latest.close - 100.4).abs() < 0.01, "latest label must win in one batch: {stored:?}");
    assert!(
        stored.iter().all(|row| row.ts != day_candle("2026-09-01").ts),
        "older same-bucket label must be collapsed: {stored:?}"
    );
    assert!(stored
        .iter()
        .any(|row| row.ts == day_candle("2025-09-05").ts && (row.close - 50.0).abs() < 0.01));
    mock.server.abort();
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn bt147_b_parallel_worker_lock_slot_wait_includes_scheduler_wait() {
    let root_dir = temp_data_root("bt147-b-scheduler-wait");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    write_master(&root, &["000001", "000002"]);
    crate::collection_targets::test_admit(&root, &["000001", "000002"], &[]);
    std::fs::create_dir_all(Path::new(&root).join("candle-store/krx/D")).unwrap();
    let tasks = vec![task("krx:000001:D"), task("krx:000002:D")];
    let mut progress = UpdateProgress {
        campaign_id: "bt147-b-scheduler-wait".into(),
        target_date: "2026-09-04".into(),
        periods: vec!["D".into()],
        ..Default::default()
    };
    parallel_update::migrate(&mut progress, &tasks, 0);
    #[derive(Clone)]
    struct Recorder {
        calls: Arc<Mutex<Vec<String>>>,
        waits: Arc<Mutex<BTreeMap<String, u64>>>,
    }
    impl UpdateExecutor for Recorder {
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
                dyn Future<
                        Output = std::result::Result<
                            UpdateProviderSuccess,
                            UpdateAttemptError,
                        >,
                    > + Send
                    + 'a,
            >,
        > {
            Box::pin(async move {
                let mut wait_ms = 0;
                crate::candle_store::leg_timing(|timing| {
                    wait_ms = timing.lock_slot_wait_ms();
                });
                self.waits
                    .lock()
                    .unwrap()
                    .insert(task.key.clone(), wait_ms);
                self.calls.lock().unwrap().push(task.key.clone());
                if task.code == "000001" {
                    tokio::time::sleep(std::time::Duration::from_millis(150)).await;
                }
                Ok(UpdateProviderSuccess::Complete {
                    rows: 1,
                    proof_ids: vec![],
                })
            })
        }
    }
    let recorder = Recorder {
        calls: Arc::new(Mutex::new(Vec::new())),
        waits: Arc::new(Mutex::new(BTreeMap::new())),
    };
    let calls = recorder.calls.clone();
    let waits = recorder.waits.clone();
    let timing = fixture_timing();
    parallel_update::run(
        &root,
        &mut progress,
        &tasks,
        &recorder,
        &timing,
        std::time::Instant::now(),
    )
    .await
    .unwrap();
    let calls = calls.lock().unwrap().clone();
    assert_eq!(calls.len(), 2, "{calls:?}");
    let waits = waits.lock().unwrap();
    let second_wait = *waits
        .get("krx:000002:D")
        .expect("second parallel worker timing captured");
    assert!(
        second_wait >= 100,
        "parallel worker lock_slot_wait_ms must include scheduler wait: {waits:?}"
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[tokio::test]
async fn bt147_b_same_day_merge_does_not_shrink_done_display() {
    let root_dir = temp_data_root("bt147-b-done");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    write_master(&root, &["000001", "000002"]);
    write_nxt_roster(&root, "20260904", &["000001"]);
    #[derive(Clone)]
    struct FirstExecutor;
    impl UpdateExecutor for FirstExecutor {
        fn fork(&self) -> Option<Self> {
            Some(self.clone())
        }
        fn fixture_keys(&self) -> usize {
            2
        }
        fn target_row_stored(&self, _: &str, _: &UpdateTask, _: &str) -> bool {
            true
        }
        fn execute<'a>(&'a mut self, _: &'a UpdateTask, _: UpdateProvider, _: &'a str)
            -> Pin<Box<dyn Future<Output = std::result::Result<UpdateProviderSuccess, UpdateAttemptError>> + Send + 'a>> {
            Box::pin(async { Ok(UpdateProviderSuccess::Complete { rows: 1, proof_ids: vec![] }) })
        }
    }
    let mut first_exec = FirstExecutor;
    let first = run_update_with_executor(
        &root,
        vec!["nxt".into()],
        vec!["D".into()],
        0,
        fixture_now(),
        fixture_timing(),
        &mut first_exec,
    )
    .await
    .unwrap();
    assert_eq!(first.done, 1);
    struct StopExecutor;
    impl UpdateExecutor for StopExecutor {
        fn target_row_stored(&self, _: &str, _: &UpdateTask, _: &str) -> bool {
            true
        }
        fn execute<'a>(&'a mut self, _: &'a UpdateTask, _: UpdateProvider, _: &'a str)
            -> Pin<Box<dyn Future<Output = std::result::Result<UpdateProviderSuccess, UpdateAttemptError>> + Send + 'a>> {
            Box::pin(async {
                Err(UpdateAttemptError {
                    kind: UpdateErrorKind::Deterministic,
                    error_class: "core_engine_shutting_down".into(),
                    message: "stop".into(),
                    retry_after_secs: None,
                    proof_ids: vec![],
                    basis_change: None,
                })
            })
        }
    }
    let mut stop = StopExecutor;
    let merged = run_update_with_executor(
        &root,
        vec!["krx".into()],
        vec!["D".into()],
        0,
        fixture_now() + Duration::minutes(20),
        fixture_timing(),
        &mut stop,
    )
    .await
    .unwrap();
    assert!(merged.done >= first.done, "done must not shrink after same_day_merge: first={} merged={}", first.done, merged.done);
    assert_eq!(merged.done, first.done);
    assert_eq!(merged.denominator.as_ref().unwrap().coordinates_hash, merged.frozen_work_ref);
    let _ = std::fs::remove_dir_all(root);
}
