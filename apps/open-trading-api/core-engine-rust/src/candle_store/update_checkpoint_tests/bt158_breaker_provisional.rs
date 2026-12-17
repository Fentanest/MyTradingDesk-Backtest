//! BT #158: provisional daily rows are revisited at the settlement boundary,
//! and transient errors stay coordinate-local while real breakers auto-retry.
use super::super::{kis_pages, merge_write_kis};
use super::*;

fn utc(raw: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(raw)
        .unwrap()
        .with_timezone(&Utc)
}

fn kst_date() -> NaiveDate {
    Utc::now()
        .with_timezone(&crate::util::kst_offset())
        .date_naive()
}

fn compact(date: NaiveDate) -> String {
    date.format("%Y%m%d").to_string()
}

fn iso(date: NaiveDate) -> String {
    date.format("%Y-%m-%d").to_string()
}

#[derive(Clone, Default)]
struct NoopFork {
    calls: Arc<Mutex<Vec<String>>>,
}

impl UpdateExecutor for NoopFork {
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
        Box::pin(async move {
            self.calls.lock().unwrap().push(task.key.clone());
            Ok(UpdateProviderSuccess::Complete {
                rows: 1,
                proof_ids: vec![task.code.clone()],
            })
        })
    }
}

#[derive(Clone)]
struct FirstTransientFork {
    forkable: bool,
    seen: Arc<Mutex<std::collections::HashSet<String>>>,
    calls: Arc<Mutex<Vec<String>>>,
}

impl FirstTransientFork {
    fn new(forkable: bool) -> Self {
        Self {
            forkable,
            seen: Arc::new(Mutex::new(std::collections::HashSet::new())),
            calls: Arc::new(Mutex::new(Vec::new())),
        }
    }
}

impl UpdateExecutor for FirstTransientFork {
    fn fork(&self) -> Option<Self> {
        self.forkable.then(|| self.clone())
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
        provider: UpdateProvider,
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
        Box::pin(async move {
            self.calls
                .lock()
                .unwrap()
                .push(format!("{}:{}", task.key, provider.as_str()));
            if provider == UpdateProvider::Kis
                && self.seen.lock().unwrap().insert(task.key.clone())
            {
                Err(fixture_error(
                    UpdateErrorKind::Transient,
                    "provider_transient",
                    "KIS page gateway transport: operation timed out",
                ))
            } else {
                Ok(UpdateProviderSuccess::Complete {
                    rows: 1,
                    proof_ids: Vec::new(),
                })
            }
        })
    }
}

#[derive(Clone)]
struct KisFork {
    state: Arc<EngineState>,
    now: DateTime<Utc>,
    calls: Arc<Mutex<Vec<String>>>,
}

impl UpdateExecutor for KisFork {
    fn fork(&self) -> Option<Self> {
        Some(self.clone())
    }
    fn fixture_keys(&self) -> usize {
        4
    }
    fn execute<'a>(
        &'a mut self,
        _task: &'a UpdateTask,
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
        Box::pin(async {
            Err(UpdateAttemptError {
                kind: UpdateErrorKind::Deterministic,
                error_class: "provider_response_invalid".into(),
                message: "fixture uses execute_kis".into(),
                retry_after_secs: None,
                proof_ids: vec![],
                basis_change: None,
            })
        })
    }
    fn execute_kis<'a>(
        &'a mut self,
        task: &'a UpdateTask,
        target: &'a str,
        progress: &'a mut UpdateProgress,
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
        self.calls.lock().unwrap().push(task.key.clone());
        Box::pin(async move {
            kis_pages::collect(&self.state, task, target, self.now, progress, true)
                .await
                .map_err(|error| classify_attempt_error(UpdateProvider::Kis, error))
        })
    }
}

struct DynamicGateway {
    url: String,
    seen: Arc<Mutex<Vec<String>>>,
    close: Arc<Mutex<f64>>,
    server: tokio::task::JoinHandle<()>,
}

async fn dynamic_gateway(close: f64, dates: Vec<String>) -> DynamicGateway {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let close_state = Arc::new(Mutex::new(close));
    let handler_seen = seen.clone();
    let handler_close = close_state.clone();
    let app = axum::Router::new().route(
        "/internal/candle-ingestion/domestic-equity/:code",
        axum::routing::get(
            move |axum::extract::Path(code): axum::extract::Path<String>,
                  axum::extract::Query(query): axum::extract::Query<BTreeMap<String, String>>| {
                let seen = handler_seen.clone();
                let close_state = handler_close.clone();
                let dates = dates.clone();
                async move {
                    seen.lock().unwrap().push(code);
                    let close = *close_state.lock().unwrap();
                    let from = query.get("from").cloned().unwrap_or_default();
                    let to = query.get("to").cloned().unwrap_or_default();
                    let rows: Vec<_> = dates
                        .iter()
                        .filter(|d| **d >= from && **d <= to)
                        .rev()
                        .map(|d| {
                            serde_json::json!({
                                "stck_bsop_date": d,
                                "stck_oprc": close.to_string(),
                                "stck_hgpr": (close + 1.0).to_string(),
                                "stck_lwpr": (close - 1.0).to_string(),
                                "stck_clpr": close.to_string(),
                                "acml_vol": "10"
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
                    (
                        axum::http::StatusCode::OK,
                        axum::Json(serde_json::json!({
                            "request": query,
                            "response_sha256": crate::candle_csv::sha(raw.as_bytes()),
                            "raw_response": raw,
                        })),
                    )
                }
            },
        ),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    DynamicGateway {
        url,
        seen,
        close: close_state,
        server,
    }
}

async fn seed_kis_daily_row(
    root: &str,
    code: &str,
    date: &str,
    close: f64,
    response_at: &str,
) {
    let ts = NaiveDate::parse_from_str(date, "%Y%m%d")
        .unwrap()
        .and_hms_opt(0, 0, 0)
        .unwrap()
        .and_utc()
        .timestamp();
    let candle = Candle::new(ts, close, close + 1.0, close - 1.0, close, 10.0);
    let raw = serde_json::json!({
        "rt_cd": "0",
        "output2": [{
            "stck_bsop_date": date,
            "stck_oprc": close.to_string(),
            "stck_hgpr": (close + 1.0).to_string(),
            "stck_lwpr": (close - 1.0).to_string(),
            "stck_clpr": close.to_string(),
            "acml_vol": "10"
        }]
    })
    .to_string();
    crate::candle_provenance::scope(async {
        crate::candle_provenance::capture(crate::candle_ingestion::ProviderProof {
            provider: "kis".into(),
            endpoint_tr: "FHKST03010100".into(),
            response_at: response_at.into(),
            raw_response: raw.clone(),
            response_hash: crate::candle_csv::sha(raw.as_bytes()),
            http_status: 200,
            ..Default::default()
        });
        merge_write_kis(root, "krx", "D", code, &[candle])
            .await
            .unwrap();
    })
    .await;
}

async fn prepare_campaign_checkpoint(root: &str, code: &str) {
    let mut noop = NoopFork::default();
    let progress = run_update_with_executor(
        root,
        vec!["krx".into()],
        vec!["D".into()],
        0,
        utc("2026-12-15T06:08:00Z"), // 15:08 KST
        fixture_timing(),
        &mut noop,
    )
    .await
    .unwrap();
    assert_eq!(progress.target_date, "2026-12-15");
    assert!(progress
        .coordinates
        .values()
        .any(|state| state.symbol == code));
    let mut running = parallel_update::load(root).unwrap();
    running.running = true;
    running.stopped_because.clear();
    running.finished_at = None;
    save_update_progress(root, &running).unwrap();
}

async fn resume_at_settlement(
    root: &str,
    gateway: &str,
    code: &str,
) -> (UpdateProgress, Vec<String>) {
    let state = fixture_engine_with_gateway(root, None, gateway);
    let calls = Arc::new(Mutex::new(Vec::new()));
    let mut executor = KisFork {
        state: state.clone(),
        now: utc("2026-12-15T11:15:00Z"), // 20:15 KST
        calls: calls.clone(),
    };
    let mut admitted = false;
    let progress = run_update_admitted(
        root,
        vec!["krx".into()],
        vec!["D".into()],
        0,
        utc("2026-12-15T11:15:00Z"),
        fixture_timing(),
        &mut executor,
        &mut admitted,
        Some(NaiveDate::from_ymd_opt(2026, 12, 15).unwrap()),
    )
    .await
    .unwrap();
    assert!(progress
        .coordinates
        .values()
        .any(|state| state.symbol == code));
    let called = calls.lock().unwrap().clone();
    (progress, called)
}

#[tokio::test]
async fn settlement_resume_revisits_provisional_daily_coordinate_and_replaces_it() {
    let root_dir = temp_data_root("bt158-provisional");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    write_master(&root, &["000001"]);
    use_real_writer_ledger(&root);
    crate::provider_bad_rows::tests::initialize(&root);
    seed_kis_daily_row(
        &root,
        "000001",
        "20261215",
        100.0,
        "2026-12-15T06:08:00Z", // observation before 20:10 -> provisional
    )
    .await;
    prepare_campaign_checkpoint(&root, "000001").await;
    let before = read_candles(&root, "krx", "D", "000001");
    assert_eq!(before.last().unwrap().close, 100.0);

    let gateway = dynamic_gateway(105.0, vec!["20261215".into()]).await;
    let (progress, called) = resume_at_settlement(&root, &gateway.url, "000001").await;
    assert!(
        called.iter().any(|key| key == "krx:000001:D"),
        "{called:?}"
    );
    assert!(
        progress
            .coordinates
            .values()
            .any(|state| state.symbol == "000001"
                && state.coverage_state == UpdateCoverageState::CompleteKis),
        "{:?}",
        progress.coordinates
    );
    let after = read_candles(&root, "krx", "D", "000001");
    assert_eq!(after.last().unwrap().close, 105.0);
    assert_eq!(progress.requeued_provisional_count, 1);
    let status = status_json(&fixture_engine(&root, None)).await;
    assert_eq!(status["requeued_provisional_count"], 1);
    let summary =
        crate::ingestion_observability::campaign_summary_for_test(&root, "kr_incremental");
    assert_eq!(summary["requeued_provisional_count"], 1);
    gateway.server.abort();
}

#[tokio::test]
async fn post_settlement_observed_row_is_not_revisited() {
    let root_dir = temp_data_root("bt158-post-settlement");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    write_master(&root, &["000001"]);
    use_real_writer_ledger(&root);
    crate::provider_bad_rows::tests::initialize(&root);
    seed_kis_daily_row(
        &root,
        "000001",
        "20261215",
        100.0,
        "2026-12-15T11:12:00Z", // 20:12 KST, after KRX 20:10 settlement
    )
    .await;
    prepare_campaign_checkpoint(&root, "000001").await;
    let gateway = dynamic_gateway(105.0, vec!["20261215".into()]).await;
    let (progress, called) = resume_at_settlement(&root, &gateway.url, "000001").await;
    assert!(
        called.is_empty(),
        "post-settlement row was revisited: {called:?}"
    );
    assert_eq!(progress.requeued_provisional_count, 0);
    assert_eq!(
        read_candles(&root, "krx", "D", "000001")
            .last()
            .unwrap()
            .close,
        100.0
    );
    gateway.server.abort();
}

#[tokio::test]
async fn nxt_merge_does_not_refetch_post_settlement_krx_daily() {
    let _serial = crate::test_update_gate::kr().await;
    let root_dir = temp_data_root("bt158-nxt-merge");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    write_master(&root, &["000001", "000002"]);
    write_nxt_roster(&root, "20261215", &["000001"]);
    use_real_writer_ledger(&root);
    crate::provider_bad_rows::tests::initialize(&root);
    for code in ["000001", "000002"] {
        seed_kis_daily_row(
            &root,
            code,
            "20261215",
            100.0,
            "2026-12-15T11:12:00Z", // 20:12 KST, after KRX 20:10 settlement
        )
        .await;
    }
    let calls = Arc::new(Mutex::new(Vec::new()));
    let mut executor = NoopFork {
        calls: calls.clone(),
    };
    let mut admitted = false;
    let fire = Some(NaiveDate::from_ymd_opt(2026, 12, 15).unwrap());
    let first = run_update_admitted(
        &root,
        vec!["krx".into()],
        vec!["D".into()],
        0,
        utc("2026-12-15T11:15:00Z"), // 20:15 KST
        fixture_timing(),
        &mut executor,
        &mut admitted,
        fire,
    )
    .await
    .unwrap();
    assert_eq!(first.venues, vec!["krx"]);
    assert_eq!(first.target_date, "2026-12-15");
    assert_eq!(calls.lock().unwrap().len(), 2);
    calls.lock().unwrap().clear();
    let merged = run_update_admitted(
        &root,
        vec!["nxt".into()],
        vec!["D".into()],
        0,
        utc("2026-12-15T11:35:00Z"), // 20:35 KST, NXT joins the same fire
        fixture_timing(),
        &mut executor,
        &mut admitted,
        fire,
    )
    .await
    .unwrap();
    assert_eq!(merged.campaign_id, first.campaign_id);
    assert_eq!(merged.venues, vec!["krx", "nxt"]);
    assert_eq!(merged.requeued_provisional_count, 0);
    let merged_calls = calls.lock().unwrap().clone();
    assert!(
        merged_calls.iter().all(|call| !call.starts_with("krx:")),
        "post-settlement KRX rows were refetched: {merged_calls:?}"
    );
    assert!(
        merged_calls.iter().any(|call| call == "nxt:000001:D"),
        "{merged_calls:?}"
    );
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn recovered_first_transient_does_not_open_breaker() {
    for forkable in [false, true] {
        let root_dir = temp_data_root("bt158-recovered-transient");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        write_master(
            &root,
            &["000001", "000002", "000003", "000004", "000005"],
        );
        let mut executor = FirstTransientFork::new(forkable);
        let progress = run_update_with_executor(
            &root,
            vec!["krx".into()],
            vec!["D".into()],
            0,
            fixture_now(),
            fixture_timing(),
            &mut executor,
        )
        .await
        .unwrap();
        assert_ne!(
            progress.stopped_because, "provider_breaker",
            "forkable={forkable}"
        );
        assert_eq!(progress.breaker_retry_count, 0);
        assert_eq!(progress.done, 5);
        assert!(
            progress
                .coordinates
                .values()
                .all(|state| state.coverage_state == UpdateCoverageState::CompleteKis),
            "forkable={forkable}: {:?}",
            progress.coordinates
        );
        assert!(!progress
            .alerts
            .values()
            .any(|alert| alert.error_class == "provider_global"));
        let _ = std::fs::remove_dir_all(root);
    }
}

#[tokio::test]
async fn manual_breaker_resume_requires_today_target() {
    let root_dir = temp_data_root("bt158-manual-target");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    write_master(&root, &["000001"]);
    let mut executor = FixtureExecutor::default();
    executor.push(
        "krx:000001:D",
        UpdateProvider::Kis,
        Err(fixture_error(
            UpdateErrorKind::Global,
            "provider_global",
            "fixture global",
        )),
    );
    let breaker = run_update_with_executor(
        &root,
        vec!["krx".into()],
        vec!["D".into()],
        0,
        fixture_now(),
        fixture_timing(),
        &mut executor,
    )
    .await
    .unwrap();
    assert_eq!(breaker.stopped_because, "provider_breaker");
    assert_eq!(breaker.target_date, "2026-09-04");

    // A manual run on a later day starts a fresh campaign instead of resuming
    // the old breaker campaign.
    let mut executor = FixtureExecutor::default();
    let manual = run_update_with_executor(
        &root,
        vec!["krx".into()],
        vec!["D".into()],
        0,
        utc("2026-09-07T12:10:00Z"), // 2026-09-07 21:10 KST
        fixture_timing(),
        &mut executor,
    )
    .await
    .unwrap();
    assert_ne!(manual.campaign_id, breaker.campaign_id);
    assert_eq!(manual.target_date, "2026-09-07");
    assert_eq!(manual.breaker_retry_count, 0);
    assert_eq!(manual.requeued_provisional_count, 0);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn scheduled_breaker_result_is_not_a_finished_fire() {
    let periods = vec!["D".to_string()];
    let breaker = UpdateProgress {
        stopped_because: "provider_breaker".into(),
        venues: vec!["krx".into()],
        periods: periods.clone(),
        ..UpdateProgress::default()
    };
    assert!(!scheduled_run_finished(
        true,
        Some(&breaker),
        "krx",
        &periods
    ));
    let finished = UpdateProgress {
        stopped_because: String::new(),
        ..breaker
    };
    assert!(scheduled_run_finished(
        true,
        Some(&finished),
        "krx",
        &periods
    ));
}

#[tokio::test]
async fn settlement_resume_does_not_revisit_confirmed_daily_coordinate() {
    let root_dir = temp_data_root("bt158-confirmed");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    write_master(&root, &["000001"]);
    use_real_writer_ledger(&root);
    crate::provider_bad_rows::tests::initialize(&root);
    seed_kis_daily_row(
        &root,
        "000001",
        "20261215",
        100.0,
        "2026-12-16T11:10:00Z", // next-day 20:10 confirmation
    )
    .await;
    prepare_campaign_checkpoint(&root, "000001").await;
    let gateway = dynamic_gateway(105.0, vec!["20261215".into()]).await;
    let (_progress, called) = resume_at_settlement(&root, &gateway.url, "000001").await;
    assert!(called.is_empty(), "confirmed coordinate was revisited: {called:?}");
    assert_eq!(
        read_candles(&root, "krx", "D", "000001")
            .last()
            .unwrap()
            .close,
        100.0
    );
    gateway.server.abort();
}

#[tokio::test]
async fn transient_gateway_timeout_is_coordinate_local_and_retried() {
    let root_dir = temp_data_root("bt158-transient");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    write_master(&root, &["000001", "000002"]);
    let timeout = classify_attempt_error(
        UpdateProvider::Kis,
        anyhow::anyhow!("KIS page gateway transport: operation timed out"),
    );
    assert_eq!(timeout.kind, UpdateErrorKind::Transient);
    assert_eq!(timeout.error_class, "provider_transient");
    let mut executor = FixtureExecutor::default();
    executor.push("krx:000001:D", UpdateProvider::Kis, Err(timeout.clone()));
    let progress = run_update_with_executor(
        &root,
        vec!["krx".into()],
        vec!["D".into()],
        0,
        fixture_now(),
        fixture_timing(),
        &mut executor,
    )
    .await
    .unwrap();
    assert_eq!(
        executor
            .calls
            .iter()
            .filter(|call| call.as_str() == "krx:000001:D:kis")
            .count(),
        2,
        "{:?}",
        executor.calls
    );
    assert!(executor
        .calls
        .iter()
        .any(|call| call.starts_with("krx:000002")));
    assert_ne!(progress.stopped_because, "provider_breaker");
    assert!(progress.coverage_complete);
    assert!(!progress
        .alerts
        .values()
        .any(|alert| alert.error_class == "provider_global"));
    let _ = std::fs::remove_dir_all(root);

    // A persistent timeout on one coordinate still stays local: three attempts
    // settle it retryable and the tail coordinate runs.
    let root_dir = temp_data_root("bt158-transient-persistent");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    write_master(&root, &["000001", "000002"]);
    let mut executor = FixtureExecutor::default();
    for _ in 0..3 {
        executor.push("krx:000001:D", UpdateProvider::Kis, Err(timeout.clone()));
    }
    let progress = run_update_with_executor(
        &root,
        vec!["krx".into()],
        vec!["D".into()],
        0,
        fixture_now(),
        fixture_timing(),
        &mut executor,
    )
    .await
    .unwrap();
    assert_eq!(
        executor
            .calls
            .iter()
            .filter(|call| call.as_str() == "krx:000001:D:kis")
            .count(),
        3
    );
    assert!(executor
        .calls
        .iter()
        .any(|call| call.starts_with("krx:000002")));
    assert_ne!(progress.stopped_because, "provider_breaker");
    assert!(!progress
        .alerts
        .values()
        .any(|alert| alert.error_class == "provider_global"));
    assert_eq!(
        progress
            .coordinates
            .values()
            .find(|state| state.symbol == "000001")
            .unwrap()
            .coverage_state,
        UpdateCoverageState::MissingRetryable
    );
    let _ = std::fs::remove_dir_all(root);
}

async fn status_json(state: &Arc<EngineState>) -> Value {
    let axum::Json(status) =
        crate::store_routes::candle_update_status(axum::extract::State(state.clone())).await;
    status
}

#[tokio::test]
async fn consecutive_provider_outage_breaker_auto_resumes_and_exposes_fields() {
    let _serial = crate::test_update_gate::kr().await;
    let root_dir = temp_data_root("bt158-breaker-resume");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    let target = kst_date();
    let target_compact = compact(target);
    let target_iso = iso(target);
    write_master(&root, &["000001", "000002", "000003", "000004"]);
    use_real_writer_ledger(&root);
    crate::provider_bad_rows::tests::initialize(&root);
    seed_kis_daily_row(
        &root,
        "000004",
        &target_compact,
        10.0,
        &Utc::now().to_rfc3339(),
    )
    .await;
    let gateway = dynamic_gateway(10.0, vec![target_compact]).await;
    let state = fixture_engine_with_gateway(&root, None, &gateway.url);

    let mut executor = FixtureExecutor::default();
    for code in ["000001", "000002", "000003"] {
        for _ in 0..3 {
            executor.push(
                &format!("krx:{code}:D"),
                UpdateProvider::Kis,
                Err(fixture_error(
                    UpdateErrorKind::Transient,
                    "provider_transient",
                    "KIS page gateway transport: operation timed out",
                )),
            );
        }
    }
    let breaker = run_update_with_executor(
        &root,
        vec!["krx".into()],
        vec!["D".into()],
        0,
        Utc::now(),
        fixture_timing(),
        &mut executor,
    )
    .await
    .unwrap();
    assert_eq!(breaker.stopped_because, "provider_breaker");
    assert_eq!(breaker.breaker_retry_count, 1);
    let due = DateTime::parse_from_rfc3339(breaker.breaker_next_retry_at.as_deref().unwrap())
        .unwrap()
        .with_timezone(&Utc);
    assert!(due > Utc::now());
    assert_eq!(breaker.done, 3);
    assert_eq!(breaker.next_key, "krx:000004:D");
    let status = status_json(&state).await;
    assert_eq!(status["stopped_because"], "provider_breaker");
    assert_eq!(status["retry_pending"], true);
    assert_eq!(status["breaker_retry_count"], 1);
    assert_eq!(
        status["breaker_next_retry_at"],
        breaker.breaker_next_retry_at.clone().unwrap()
    );
    let summary =
        crate::ingestion_observability::campaign_summary_for_test(&root, "kr_incremental");
    assert_eq!(summary["breaker_retry_count"], 1);
    assert!(summary["breaker_next_retry_at"].is_string(), "{summary}");

    // Fixed-clock gate: not due early, retried without human action once due.
    assert!(!resume_breaker_update_if_due_at(
        &state,
        due - chrono::Duration::seconds(1)
    ));
    assert!(!update_is_running());
    let mut persisted = parallel_update::load(&root).unwrap();
    persisted.breaker_next_retry_at =
        Some((Utc::now() - chrono::Duration::seconds(1)).to_rfc3339());
    save_update_progress(&root, &persisted).unwrap();
    schedule_breaker_retry_if_needed(&state, &persisted);

    let after = tokio::time::timeout(std::time::Duration::from_secs(20), async {
        loop {
            let progress = parallel_update::load(&root).unwrap();
            if !update_is_running()
                && breaker_timer_count_for(&root) == 0
                && progress.stopped_because != "provider_breaker"
                && progress.breaker_next_retry_at.is_none()
            {
                return progress;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("provider breaker retried automatically");
    assert_eq!(after.campaign_id, breaker.campaign_id);
    assert_eq!(after.target_date, target_iso);
    assert_ne!(after.stopped_because, "provider_breaker");
    assert_eq!(after.done, 4);
    assert_eq!(after.total, 4);
    assert!(after.execution_settled);
    assert!(!after.coverage_complete);
    assert_eq!(after.breaker_retry_count, 1);
    assert!(after.breaker_next_retry_at.is_none());
    assert!(gateway.seen.lock().unwrap().iter().any(|code| code == "000004"));
    let status = status_json(&state).await;
    assert_eq!(status["breaker_retry_count"], 1);
    assert!(status["breaker_next_retry_at"].is_null());
    gateway.server.abort();
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn scheduled_fire_poll_waits_while_provider_breaker_pending() {
    let _serial = crate::test_update_gate::kr().await;
    let root_dir = temp_data_root("bt158-poll-waits-breaker");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    write_master(&root, &["000001"]);
    let mut executor = FixtureExecutor::default();
    executor.push(
        "krx:000001:D",
        UpdateProvider::Kis,
        Err(fixture_error(
            UpdateErrorKind::Global,
            "provider_global",
            "fixture global outage",
        )),
    );
    let breaker = run_update_with_executor(
        &root,
        vec!["krx".into()],
        vec!["D".into()],
        0,
        fixture_now(),
        fixture_timing(),
        &mut executor,
    )
    .await
    .unwrap();
    assert_eq!(breaker.stopped_because, "provider_breaker");
    assert_eq!(breaker.done, 0);
    assert_eq!(breaker.target_date, "2026-09-04");
    let due = (Utc::now() + chrono::Duration::minutes(5)).to_rfc3339();
    let mut persisted = parallel_update::load(&root).unwrap();
    persisted.breaker_next_retry_at = Some(due.clone());
    save_update_progress(&root, &persisted).unwrap();

    let state = fixture_engine(&root, None);
    let fire_date = NaiveDate::from_ymd_opt(2026, 9, 4).unwrap();
    let periods = vec!["D".to_string()];
    let now_kst = fire_date.and_hms_opt(21, 20, 0).unwrap();
    let polling = scheduled_fire_tick(
        &state,
        "krx",
        &periods,
        0,
        fire_date,
        now_kst,
        (20, 10),
    );
    assert!(polling, "breaker fire stays pending while timer owns retry");
    assert!(
        !update_is_running(),
        "scheduled poll must not resume a breaker campaign"
    );
    let after = parallel_update::load(&root).unwrap();
    assert_eq!(after.campaign_id, breaker.campaign_id);
    assert_eq!(after.stopped_because, "provider_breaker");
    assert!(after.retry_pending);
    assert_eq!(after.breaker_retry_count, 1);
    assert_eq!(after.breaker_next_retry_at, Some(due));
    assert_eq!(after.done, 0);
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn breaker_timer_resume_marks_scheduled_fire_done_and_poll_does_not_rerun() {
    let _serial = crate::test_update_gate::kr().await;
    let root_dir = temp_data_root("bt158-timer-fire-done");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    let target = kst_date();
    let target_compact = compact(target);
    let target_iso = iso(target);
    write_master(&root, &["000001"]);
    use_real_writer_ledger(&root);
    crate::provider_bad_rows::tests::initialize(&root);
    seed_kis_daily_row(
        &root,
        "000001",
        &target_compact,
        10.0,
        &Utc::now().to_rfc3339(),
    )
    .await;
    let gateway = dynamic_gateway(10.0, vec![target_compact]).await;
    let state = fixture_engine_with_gateway(&root, None, &gateway.url);

    let mut executor = FixtureExecutor::default();
    executor.push(
        "krx:000001:Y",
        UpdateProvider::Kis,
        Err(fixture_error(
            UpdateErrorKind::Global,
            "provider_global",
            "fixture global outage",
        )),
    );
    let mut admitted = false;
    let breaker = run_update_admitted(
        &root,
        vec!["krx".into()],
        scheduled_periods(),
        0,
        Utc::now(),
        fixture_timing(),
        &mut executor,
        &mut admitted,
        Some(target),
    )
    .await
    .unwrap();
    assert_eq!(breaker.stopped_because, "provider_breaker");
    assert_eq!(breaker.target_date, target_iso);
    assert_eq!(breaker.periods, scheduled_periods());
    assert_eq!(
        breaker.scheduled_fire,
        Some(ScheduledFireOrigin {
            venue: "krx".into(),
            fire_date: target_iso.clone(),
        })
    );
    assert_eq!(breaker.next_key, "krx:000001:Y");
    assert!(!scheduled_done(&root, "krx", target));

    let mut persisted = parallel_update::load(&root).unwrap();
    persisted.breaker_next_retry_at =
        Some((Utc::now() - chrono::Duration::seconds(1)).to_rfc3339());
    save_update_progress(&root, &persisted).unwrap();
    schedule_breaker_retry_if_needed(&state, &persisted);
    let after = tokio::time::timeout(std::time::Duration::from_secs(30), async {
        loop {
            let progress = parallel_update::load(&root).unwrap();
            if !update_is_running()
                && breaker_timer_count_for(&root) == 0
                && progress.execution_settled
                && progress.stopped_because != "provider_breaker"
            {
                return progress;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("breaker timer resume completes scheduled campaign");
    assert_eq!(after.campaign_id, breaker.campaign_id);
    assert_eq!(after.target_date, target_iso);
    assert!(after.breaker_next_retry_at.is_none());
    assert!(
        scheduled_done(&root, "krx", target),
        "scheduled-origin timer auto-resume that finishes scheduled periods marks the fire done"
    );

    let seen_before = gateway.seen.lock().unwrap().len();
    let now_kst = target.and_hms_opt(21, 20, 0).unwrap();
    let polling = scheduled_fire_tick(
        &state,
        "krx",
        &scheduled_periods(),
        0,
        target,
        now_kst,
        (20, 10),
    );
    assert!(!polling, "completed fire stops polling");
    assert!(!update_is_running(), "finished fire must not restart work");
    let current = parallel_update::load(&root).unwrap();
    assert_eq!(current.campaign_id, breaker.campaign_id);
    assert_eq!(
        gateway.seen.lock().unwrap().len(),
        seen_before,
        "scheduled poll after breaker timer completion makes no gateway calls"
    );
    gateway.server.abort();
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn breaker_timer_survives_maintenance_until_admission() {
    let _serial = crate::test_update_gate::kr().await;
    let root_dir = temp_data_root("bt158-timer-maintenance");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    let target = kst_date();
    let target_compact = compact(target);
    let target_iso = iso(target);
    write_master(&root, &["000001"]);
    use_real_writer_ledger(&root);
    crate::provider_bad_rows::tests::initialize(&root);
    seed_kis_daily_row(
        &root,
        "000001",
        &target_compact,
        10.0,
        &Utc::now().to_rfc3339(),
    )
    .await;
    let gateway = dynamic_gateway(10.0, vec![target_compact]).await;
    let state = fixture_engine_with_gateway(&root, None, &gateway.url);
    let mut executor = FixtureExecutor::default();
    executor.push(
        "krx:000001:D",
        UpdateProvider::Kis,
        Err(fixture_error(
            UpdateErrorKind::Global,
            "provider_global",
            "fixture global outage",
        )),
    );
    let breaker = run_update_with_executor(
        &root,
        vec!["krx".into()],
        vec!["D".into()],
        0,
        Utc::now(),
        fixture_timing(),
        &mut executor,
    )
    .await
    .unwrap();
    assert_eq!(breaker.stopped_because, "provider_breaker");
    assert_eq!(breaker.done, 0);
    assert_eq!(breaker.next_key, "krx:000001:D");

    let mut persisted = parallel_update::load(&root).unwrap();
    persisted.breaker_next_retry_at =
        Some((Utc::now() - chrono::Duration::seconds(1)).to_rfc3339());
    save_update_progress(&root, &persisted).unwrap();

    let maintenance = collection_gate::maintenance(&root).unwrap();
    schedule_breaker_retry_if_needed(&state, &persisted);
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    assert_eq!(breaker_timer_count_for(&root), 1);
    assert!(!update_is_running());
    let waiting = parallel_update::load(&root).unwrap();
    assert_eq!(waiting.stopped_because, "provider_breaker");
    assert_eq!(waiting.breaker_next_retry_at, persisted.breaker_next_retry_at);

    drop(maintenance);
    let after = tokio::time::timeout(std::time::Duration::from_secs(20), async {
        loop {
            if !update_is_running() && breaker_timer_count_for(&root) == 0 {
                let progress = parallel_update::load(&root).unwrap();
                if progress.stopped_because != "provider_breaker"
                    && progress.breaker_next_retry_at.is_none()
                {
                    return progress;
                }
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("maintenance release must let the breaker timer resume the campaign");
    assert_eq!(after.campaign_id, breaker.campaign_id);
    assert_eq!(after.target_date, target_iso);
    assert_eq!(after.done, 1);
    assert_ne!(after.stopped_because, "provider_breaker");
    assert_eq!(after.breaker_retry_count, 1);
    assert!(after.breaker_next_retry_at.is_none());
    gateway.server.abort();
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn stale_breaker_campaign_yields_to_next_fire() {
    let _serial = crate::test_update_gate::kr().await;
    let root_dir = temp_data_root("bt158-stale-breaker-fire");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    write_master(&root, &["000001"]);
    use_real_writer_ledger(&root);
    crate::provider_bad_rows::tests::initialize(&root);
    seed_kis_daily_row(
        &root,
        "000001",
        "20260904",
        10.0,
        "2026-09-04T12:10:00Z",
    )
    .await;
    let mut executor = FixtureExecutor::default();
    executor.push(
        "krx:000001:D",
        UpdateProvider::Kis,
        Err(fixture_error(
            UpdateErrorKind::Global,
            "provider_global",
            "fixture global outage",
        )),
    );
    let breaker = run_update_with_executor(
        &root,
        vec!["krx".into()],
        vec!["D".into()],
        0,
        fixture_now(), // target 2026-09-04
        fixture_timing(),
        &mut executor,
    )
    .await
    .unwrap();
    assert_eq!(breaker.stopped_because, "provider_breaker");
    assert_eq!(breaker.target_date, "2026-09-04");
    let mut persisted = parallel_update::load(&root).unwrap();
    persisted.breaker_next_retry_at =
        Some((Utc::now() + chrono::Duration::minutes(5)).to_rfc3339());
    save_update_progress(&root, &persisted).unwrap();

    let gateway = dynamic_gateway(10.0, vec!["20260907".into()]).await;
    let state = fixture_engine_with_gateway(&root, None, &gateway.url);
    let fire_date = NaiveDate::from_ymd_opt(2026, 9, 7).unwrap();
    let periods = vec!["D".to_string()];
    let polling = scheduled_fire_tick(
        &state,
        "krx",
        &periods,
        0,
        fire_date,
        fire_date.and_hms_opt(20, 10, 0).unwrap(),
        (20, 10),
    );
    assert!(polling, "09-07 fire starts instead of waiting on stale breaker");
    let after = tokio::time::timeout(std::time::Duration::from_secs(20), async {
        loop {
            let progress = parallel_update::load(&root).unwrap();
            if !update_is_running()
                && progress.target_date == "2026-09-07"
                && progress.campaign_id != breaker.campaign_id
            {
                return progress;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("09-07 scheduled fire takes over the stale breaker checkpoint");
    assert_eq!(after.target_date, "2026-09-07");
    assert_ne!(after.campaign_id, breaker.campaign_id);
    assert_eq!(after.done, 1);
    assert_ne!(after.stopped_because, "provider_breaker");
    assert!(scheduled_done(&root, "krx", fire_date));
    assert!(
        !scheduled_fire_tick(
            &state,
            "krx",
            &periods,
            0,
            fire_date,
            fire_date.and_hms_opt(20, 40, 0).unwrap(),
            (20, 10),
        ),
        "completed 09-07 fire stops polling"
    );
    gateway.server.abort();
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn stale_breaker_timer_does_not_resume_after_next_fire() {
    let _serial = crate::test_update_gate::kr().await;
    let root_dir = temp_data_root("bt158-stale-breaker-timer");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    write_master(&root, &["000001"]);
    let mut executor = FixtureExecutor::default();
    executor.push(
        "krx:000001:D",
        UpdateProvider::Kis,
        Err(fixture_error(
            UpdateErrorKind::Global,
            "provider_global",
            "fixture global outage",
        )),
    );
    let breaker = run_update_with_executor(
        &root,
        vec!["krx".into()],
        vec!["D".into()],
        0,
        fixture_now(), // target 2026-09-04; next fire 2026-09-05 20:10 already passed
        fixture_timing(),
        &mut executor,
    )
    .await
    .unwrap();
    assert_eq!(breaker.stopped_because, "provider_breaker");
    let due = (Utc::now() - chrono::Duration::seconds(1)).to_rfc3339();
    let mut persisted = parallel_update::load(&root).unwrap();
    persisted.breaker_next_retry_at = Some(due.clone());
    save_update_progress(&root, &persisted).unwrap();

    let state = fixture_engine(&root, None);
    assert!(
        !resume_breaker_update_if_due_at(&state, Utc::now()),
        "expired breaker campaign must not resume"
    );
    schedule_breaker_retry_if_needed(&state, &persisted);
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    assert_eq!(breaker_timer_count_for(&root), 0);
    assert!(!update_is_running());
    let after = parallel_update::load(&root).unwrap();
    assert_eq!(after.campaign_id, breaker.campaign_id);
    assert_eq!(after.target_date, "2026-09-04");
    assert_eq!(after.stopped_because, "provider_breaker");
    assert_eq!(after.breaker_next_retry_at, Some(due));
    assert_eq!(after.breaker_retry_count, 1);
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn manual_breaker_timer_does_not_complete_scheduled_fire() {
    let _serial = crate::test_update_gate::kr().await;
    let root_dir = temp_data_root("bt158-manual-timer-no-fire-done");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    let target = kst_date();
    let target_compact = compact(target);
    let target_iso = iso(target);
    write_master(&root, &["000001"]);
    use_real_writer_ledger(&root);
    crate::provider_bad_rows::tests::initialize(&root);
    seed_kis_daily_row(
        &root,
        "000001",
        &target_compact,
        10.0,
        &Utc::now().to_rfc3339(),
    )
    .await;
    let gateway = dynamic_gateway(10.0, vec![target_compact]).await;
    let state = fixture_engine_with_gateway(&root, None, &gateway.url);

    let mut executor = FixtureExecutor::default();
    executor.push(
        "krx:000001:D",
        UpdateProvider::Kis,
        Err(fixture_error(
            UpdateErrorKind::Global,
            "provider_global",
            "fixture global outage",
        )),
    );
    let breaker = run_update_with_executor(
        &root,
        vec!["krx".into()],
        vec!["D".into()],
        0,
        Utc::now(),
        fixture_timing(),
        &mut executor,
    )
    .await
    .unwrap();
    assert_eq!(breaker.stopped_because, "provider_breaker");
    assert_eq!(breaker.target_date, target_iso);
    assert_eq!(breaker.periods, vec!["D".to_string()]);
    assert_eq!(breaker.scheduled_fire, None);

    let mut persisted = parallel_update::load(&root).unwrap();
    persisted.breaker_next_retry_at =
        Some((Utc::now() - chrono::Duration::seconds(1)).to_rfc3339());
    save_update_progress(&root, &persisted).unwrap();
    schedule_breaker_retry_if_needed(&state, &persisted);
    let after = tokio::time::timeout(std::time::Duration::from_secs(30), async {
        loop {
            let progress = parallel_update::load(&root).unwrap();
            if !update_is_running()
                && breaker_timer_count_for(&root) == 0
                && progress.execution_settled
                && progress.stopped_because != "provider_breaker"
            {
                return progress;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("manual breaker timer resume completes");
    assert_eq!(after.campaign_id, breaker.campaign_id);
    assert_eq!(after.target_date, target_iso);
    assert_eq!(after.scheduled_fire, None);
    assert_eq!(after.done, 1);
    assert!(
        !scheduled_done(&root, "krx", target),
        "manual campaign completion must not mark the scheduled fire done"
    );

    let polling = scheduled_fire_tick(
        &state,
        "krx",
        &["D".to_string()],
        0,
        target,
        target.and_hms_opt(21, 20, 0).unwrap(),
        (20, 10),
    );
    assert!(polling, "scheduled fire still runs after manual campaign");
    let scheduled = tokio::time::timeout(std::time::Duration::from_secs(30), async {
        loop {
            let progress = parallel_update::load(&root).unwrap();
            if !update_is_running()
                && progress.campaign_id != breaker.campaign_id
                && progress.target_date == target_iso
            {
                return progress;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("scheduled campaign runs instead of being skipped");
    assert_eq!(scheduled.target_date, target_iso);
    assert_ne!(scheduled.campaign_id, breaker.campaign_id);
    assert_eq!(
        scheduled.scheduled_fire,
        Some(ScheduledFireOrigin {
            venue: "krx".into(),
            fire_date: target_iso,
        })
    );
    gateway.server.abort();
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn scheduled_takeover_of_manual_full_period_campaign_records_origin_and_finishes_once() {
    let _serial = crate::test_update_gate::kr().await;
    let root_dir = temp_data_root("bt158-takeover-manual-full");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    let target = kst_date();
    let target_compact = compact(target);
    let target_iso = iso(target);
    write_master(&root, &["000001"]);
    use_real_writer_ledger(&root);
    crate::provider_bad_rows::tests::initialize(&root);
    seed_kis_daily_row(
        &root,
        "000001",
        &target_compact,
        10.0,
        &Utc::now().to_rfc3339(),
    )
    .await;
    let gateway = dynamic_gateway(10.0, vec![target_compact]).await;
    let state = fixture_engine_with_gateway(&root, None, &gateway.url);

    // Manual full-period campaign stops mid-way with one remaining coordinate.
    let mut executor = FixtureExecutor::default();
    executor.push(
        "krx:000001:Y",
        UpdateProvider::Kis,
        Err(fixture_error(
            UpdateErrorKind::Global,
            "provider_global",
            "fixture global outage",
        )),
    );
    let mut admitted = false;
    let manual = run_update_admitted(
        &root,
        vec!["krx".into()],
        scheduled_periods(),
        0,
        Utc::now(),
        fixture_timing(),
        &mut executor,
        &mut admitted,
        None,
    )
    .await
    .unwrap();
    assert_eq!(manual.stopped_because, "provider_breaker");
    assert_eq!(manual.periods, scheduled_periods());
    assert_eq!(manual.scheduled_fire, None);
    assert_eq!(manual.next_key, "krx:000001:Y");

    // Make it the manual campaign a 20:10 scheduled fire takes over, then the
    // scheduled takeover hits the breaker again.
    let mut paused_manual = parallel_update::load(&root).unwrap();
    paused_manual.stopped_because = "collectors_paused".into();
    paused_manual.running = false;
    paused_manual.retry_pending = true;
    paused_manual.execution_settled = false;
    paused_manual.breaker_retry_count = 0;
    paused_manual.breaker_next_retry_at = None;
    save_update_progress(&root, &paused_manual).unwrap();
    let mut executor = FixtureExecutor::default();
    executor.push(
        "krx:000001:Y",
        UpdateProvider::Kis,
        Err(fixture_error(
            UpdateErrorKind::Global,
            "provider_global",
            "fixture global outage",
        )),
    );
    let mut admitted = false;
    let resumed = run_update_admitted(
        &root,
        vec!["krx".into()],
        scheduled_periods(),
        0,
        Utc::now(),
        fixture_timing(),
        &mut executor,
        &mut admitted,
        Some(target),
    )
    .await
    .unwrap();
    assert_eq!(resumed.campaign_id, manual.campaign_id);
    assert_eq!(resumed.stopped_because, "provider_breaker");
    assert_eq!(resumed.periods, scheduled_periods());
    assert_eq!(
        resumed.scheduled_fire,
        Some(ScheduledFireOrigin {
            venue: "krx".into(),
            fire_date: target_iso.clone(),
        })
    );

    // Timer completion marks the fire done, and the scheduled poll does not
    // rerun the same target.
    let mut persisted = parallel_update::load(&root).unwrap();
    persisted.breaker_next_retry_at =
        Some((Utc::now() - chrono::Duration::seconds(1)).to_rfc3339());
    save_update_progress(&root, &persisted).unwrap();
    schedule_breaker_retry_if_needed(&state, &persisted);
    let after = tokio::time::timeout(std::time::Duration::from_secs(30), async {
        loop {
            let progress = parallel_update::load(&root).unwrap();
            if !update_is_running()
                && breaker_timer_count_for(&root) == 0
                && progress.execution_settled
                && progress.stopped_because != "provider_breaker"
            {
                return progress;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("scheduled-origin breaker timer resumes the taken-over manual campaign");
    assert_eq!(after.campaign_id, manual.campaign_id);
    assert_eq!(after.target_date, target_iso);
    assert!(scheduled_done(&root, "krx", target));

    let seen_before = gateway.seen.lock().unwrap().len();
    let polling = scheduled_fire_tick(
        &state,
        "krx",
        &scheduled_periods(),
        0,
        target,
        target.and_hms_opt(21, 20, 0).unwrap(),
        (20, 10),
    );
    assert!(!polling, "completed fire must not rerun");
    assert!(!update_is_running());
    assert_eq!(
        parallel_update::load(&root).unwrap().campaign_id,
        manual.campaign_id
    );
    assert_eq!(gateway.seen.lock().unwrap().len(), seen_before);
    gateway.server.abort();
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn scheduled_takeover_of_manual_d_only_campaign_keeps_no_origin_and_runs_separately() {
    let _serial = crate::test_update_gate::kr().await;
    let root_dir = temp_data_root("bt158-takeover-manual-d");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    let target = kst_date();
    let target_iso = iso(target);
    write_master(&root, &["000001"]);

    let mut executor = FixtureExecutor::default();
    executor.push(
        "krx:000001:D",
        UpdateProvider::Kis,
        Err(fixture_error(
            UpdateErrorKind::Global,
            "provider_global",
            "fixture global outage",
        )),
    );
    let mut admitted = false;
    let manual = run_update_admitted(
        &root,
        vec!["krx".into()],
        vec!["D".into()],
        0,
        Utc::now(),
        fixture_timing(),
        &mut executor,
        &mut admitted,
        None,
    )
    .await
    .unwrap();
    assert_eq!(manual.stopped_because, "provider_breaker");
    assert_eq!(manual.scheduled_fire, None);
    let mut paused_manual = parallel_update::load(&root).unwrap();
    paused_manual.stopped_because = "collectors_paused".into();
    paused_manual.running = false;
    paused_manual.retry_pending = true;
    paused_manual.execution_settled = false;
    paused_manual.breaker_retry_count = 0;
    paused_manual.breaker_next_retry_at = None;
    save_update_progress(&root, &paused_manual).unwrap();

    // A scheduled invocation resumes the manual D-only campaign but must not
    // claim it as the scheduled fire's campaign.
    let mut executor = FixtureExecutor::default();
    let mut admitted = false;
    let resumed = run_update_admitted(
        &root,
        vec!["krx".into()],
        scheduled_periods(),
        0,
        Utc::now(),
        fixture_timing(),
        &mut executor,
        &mut admitted,
        Some(target),
    )
    .await
    .unwrap();
    assert_eq!(resumed.campaign_id, manual.campaign_id);
    assert_eq!(resumed.periods, vec!["D".to_string()]);
    assert_eq!(resumed.scheduled_fire, None);
    assert!(!scheduled_run_finished(
        admitted,
        Some(&resumed),
        "krx",
        &scheduled_periods()
    ));
    assert!(!scheduled_done(&root, "krx", target));

    // The scheduled fire runs separately with its full scheduled periods.
    let mut executor = FixtureExecutor::default();
    let mut admitted = false;
    let separate = run_update_admitted(
        &root,
        vec!["krx".into()],
        scheduled_periods(),
        0,
        Utc::now(),
        fixture_timing(),
        &mut executor,
        &mut admitted,
        Some(target),
    )
    .await
    .unwrap();
    assert_ne!(separate.campaign_id, manual.campaign_id);
    assert_eq!(separate.target_date, target_iso);
    assert_eq!(separate.periods, scheduled_periods());
    assert_eq!(
        separate.scheduled_fire,
        Some(ScheduledFireOrigin {
            venue: "krx".into(),
            fire_date: target_iso,
        })
    );
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn krx_scheduled_resume_of_nxt_only_manual_campaign_does_not_claim_krx_origin() {
    let _serial = crate::test_update_gate::kr().await;
    let root_dir = temp_data_root("bt158-nxt-manual-krx-resume");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    let target = kst_date();
    let target_compact = compact(target);
    let target_iso = iso(target);
    write_master(&root, &["000001"]);
    write_nxt_roster(&root, &target_compact, &["000001"]);

    // Manual full-period campaign limited to NXT stops while still running.
    let mut executor = FixtureExecutor::default();
    let mut admitted = false;
    let manual = run_update_admitted(
        &root,
        vec!["nxt".into()],
        scheduled_periods(),
        0,
        Utc::now(),
        fixture_timing(),
        &mut executor,
        &mut admitted,
        None,
    )
    .await
    .unwrap();
    assert_eq!(manual.venues, vec!["nxt"]);
    assert_eq!(manual.periods, scheduled_periods());
    assert_eq!(manual.scheduled_fire, None);
    let mut running_manual = parallel_update::load(&root).unwrap();
    running_manual.running = true;
    running_manual.stopped_because.clear();
    running_manual.finished_at = None;
    save_update_progress(&root, &running_manual).unwrap();

    // A KRX scheduled fire resumes the interrupted NXT-only campaign, but KRX
    // is not one of the campaign's venues so it must not be attributed to it.
    let mut executor = FixtureExecutor::default();
    let mut admitted = false;
    let resumed = run_update_admitted(
        &root,
        vec!["krx".into()],
        scheduled_periods(),
        0,
        Utc::now(),
        fixture_timing(),
        &mut executor,
        &mut admitted,
        Some(target),
    )
    .await
    .unwrap();
    assert_eq!(resumed.campaign_id, manual.campaign_id);
    assert_eq!(resumed.target_date, target_iso);
    assert_eq!(resumed.venues, vec!["nxt"]);
    assert_eq!(resumed.scheduled_fire, None);
    assert!(!scheduled_done(&root, "krx", target));
    let _ = std::fs::remove_dir_all(root);
}
