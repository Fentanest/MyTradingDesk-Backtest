//! BT #159: GenerationBusy is deferral, not a failed attempt or campaign stop.
use super::*;
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

struct ParserHold {
    release: Option<std::sync::mpsc::Sender<()>>,
    thread: Option<std::thread::JoinHandle<()>>,
}
impl Drop for ParserHold {
    fn drop(&mut self) {
        drop(self.release.take());
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}
fn hold_parser(root: &str) -> ParserHold {
    let owner =
        crate::series_ledger_store::StoreHandle::for_registered_root(Path::new(root)).unwrap();
    *owner.root_cache.lock().unwrap() = None;
    let (ready, started) = std::sync::mpsc::channel();
    let (release, released) = std::sync::mpsc::channel();
    let thread = std::thread::spawn(move || {
        let _guard = owner.parse.lock().unwrap();
        ready.send(()).unwrap();
        let _ = released.recv();
    });
    started.recv().unwrap();
    ParserHold {
        release: Some(release),
        thread: Some(thread),
    }
}

/// Holds the parser only long enough for the pre-check Busy retries to expire,
/// then releases it so ordinary legs can finish in the same run.
fn hold_parser_for(root: &str, duration_ms: u64) -> std::thread::JoinHandle<()> {
    let owner =
        crate::series_ledger_store::StoreHandle::for_registered_root(Path::new(root)).unwrap();
    *owner.root_cache.lock().unwrap() = None;
    let (ready, started) = std::sync::mpsc::channel();
    let thread = std::thread::spawn(move || {
        let _guard = owner.parse.lock().unwrap();
        ready.send(()).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(duration_ms));
    });
    started.recv().unwrap();
    thread
}

fn us_symbol(symbol: &str) -> UsSymbol {
    UsSymbol {
        security_key: None,
        symbol: symbol.into(),
        exchcd: "82".into(),
        exchange: "NAS".into(),
        active: false,
        source: vec!["fixture".into()],
        extra: BTreeMap::new(),
    }
}

fn day_leg(symbol: &str) -> UpdateLeg {
    UpdateLeg {
        symbol: us_symbol(symbol),
        period: "D".into(),
        security_key: None,
        tier: UpdateTier::Hot,
        daily_back_days: 30,
        target_date: "2026-09-04".into(),
        bucket_id: "2026-09-04".into(),
        completion: None,
    }
}

#[derive(Clone)]
struct ManyOk {
    calls: Arc<Mutex<Vec<String>>>,
}
impl incremental::Executor for ManyOk {
    fn fork(&self) -> Option<Self> {
        Some(self.clone())
    }
    fn healthy_keys(&self, _: &str) -> Pin<Box<dyn Future<Output = usize> + Send + '_>> {
        Box::pin(async { 2 })
    }
    fn execute<'a>(
        &'a mut self,
        leg: &'a UpdateLeg,
        _provider: crate::candle_store::UpdateProvider,
        _budget: &'a mut RunBudget,
        _: Option<u8>,
    ) -> Pin<Box<dyn Future<Output = Result<UpdatePeriodOutcome>> + Send + 'a>> {
        let calls = self.calls.clone();
        let symbol = leg.symbol.symbol.clone();
        Box::pin(async move {
            calls.lock().unwrap().push(symbol.clone());
            Ok(UpdatePeriodOutcome {
                stored_rows: 1,
                proof_ids: vec![format!("proof-{symbol}")],
                observed_target_row: true,
                ..Default::default()
            })
        })
    }
}

/// ① A Busy pre-check skips only that leg (keeping isolation and commit
/// intent), normal legs finish, and the skipped leg is judged again later.
#[tokio::test]
async fn bt159_busy_precheck_skips_one_leg_without_stopping_the_campaign() {
    let dir = crate::test_temp::TestTempDir::new("bt159-busy-precheck");
    let root = dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    let anchor = Path::new(&root).join("candle-store/us/D/SEED.csv");
    std::fs::create_dir_all(anchor.parent().unwrap()).unwrap();
    std::fs::write(&anchor, "1786060800,1,2,0.5,1.5,10\n").unwrap();
    crate::collection_targets::test_admit(&root, &[], &["AAA", "BBB"]);

    let busy_leg = day_leg("AAA");
    let normal_leg = day_leg("BBB");
    let busy_id = incremental::key(&busy_leg);
    let normal_id = incremental::key(&normal_leg);
    let mut st = UsUpdateState {
        campaign_id: "bt159-busy".into(),
        target_date: "2026-09-04".into(),
        ..Default::default()
    };
    st.journal.campaign = st.campaign_id.clone();
    let mut item = incremental::fresh(&st, &busy_leg);
    item.state.execution_state = crate::candle_store::UpdateExecutionState::LsInflight;
    item.state.coverage_state = crate::candle_store::UpdateCoverageState::MissingRetryable;
    item.state.commit_intent = Some("busy-intent".into());
    item.state.ls_attempts = 1;
    st.isolated.insert(busy_id.clone(), item);

    let calls = Arc::new(Mutex::new(Vec::new()));
    let mut executor = ManyOk {
        calls: calls.clone(),
    };
    let legs = [busy_leg, normal_leg];
    let mut budget = RunBudget::new(0);
    let policy = incremental::Policy::unbounded();
    let parser = hold_parser_for(&root, 400);
    tokio::time::timeout(
        std::time::Duration::from_secs(15),
        parallel_update::run(&root, &mut st, &legs, &[], &mut executor, &mut budget, &policy),
    )
    .await
    .expect("run does not hang")
    .expect("Busy leg is deferred, not a campaign error");
    parser.join().unwrap();
    assert_eq!(*calls.lock().unwrap(), vec!["BBB".to_string()]);
    assert_eq!(st.stopped_because, "");
    assert_eq!(st.journal.settled.get(&normal_id), Some(&true));
    assert_eq!(st.journal.settled.get(&busy_id), Some(&false));
    assert_eq!(st.next_leg, legs.len(), "cursor advances past the Busy leg");
    let kept = &st.isolated[&busy_id];
    assert_eq!(kept.state.commit_intent.as_deref(), Some("busy-intent"));
    assert_eq!(kept.state.last_error_class, "generation_busy");
    assert!(!kept.state.coverage_state.is_complete());

    // The next visit re-judges the preserved intent and finishes the leg.
    st.isolated.get_mut(&busy_id).unwrap().state.next_retry_at = None;
    tokio::time::timeout(
        std::time::Duration::from_secs(15),
        incremental::run(&root, &mut st, &legs, &mut executor, &mut budget, &policy),
    )
    .await
    .expect("second run does not hang")
    .expect("skipped leg is retried on the next run");
    assert!(calls.lock().unwrap().iter().any(|symbol| symbol == "AAA"));
    assert_eq!(st.journal.settled.get(&busy_id), Some(&true));
}

struct MinuteFixture {
    _dir: crate::test_temp::TestTempDir,
    _owner: Arc<crate::series_ledger_store::StoreHandle>,
    state: Arc<EngineState>,
    root: String,
}

fn minute_fixture(tag: &str) -> MinuteFixture {
    DAILY_UPDATE_PENDING.store(false, Ordering::SeqCst);
    let dir = crate::test_temp::TestTempDir::new(tag);
    let root = dir.as_str().to_owned();
    let owner = crate::series_ledger_store::test_owner(&root);
    crate::collection_targets::test_admit(&root, &[], &["AAPL"]);
    let now = Utc::now();
    let target = full_session_settled_date(now.timestamp());
    let date = NaiveDate::parse_from_str(&target, "%Y-%m-%d").unwrap();
    let plan = target_plan(vec![us_symbol("AAPL")]);
    let mut legs = build_requested_update_legs(
        &plan,
        date,
        &[us_symbol("AAPL")],
    );
    legs.retain(|leg| leg.period == "1m");
    assert_eq!(legs.len(), 1);
    let mut boundary = crate::candle_due::BoundaryPlan::load(
        &root,
        "regular",
        "regular",
        date,
        now,
    );
    boundary.decisions.retain(|tf, _| tf == "D");
    let mut st = UsUpdateState {
        campaign_id: "bt159-minute".into(),
        target_date: target,
        running: false,
        resume_pending: true,
        execution_settled: false,
        coverage_complete: false,
        stopped_because: String::new(),
        regular_zero_scope_checked: true,
        boundary_plan: boundary,
        frozen_work_ref: crate::candle_due::freeze_work(&root, &(&plan, &legs)).unwrap(),
        denominator: Some(crate::candle_due::Denominator {
            coordinates_count: legs.len(),
            coordinates_hash: crate::calendar_contract::hash(
                &serde_json::to_vec(&legs).unwrap(),
            ),
            ..Default::default()
        }),
        next_leg: 0,
        legs_total: legs.len(),
        ..Default::default()
    };
    st.journal.campaign = st.campaign_id.clone();
    save_update_state(&root, &st);
    let state = Arc::new(EngineState {
        candles: crate::candle::CandleStore::new(),
        historical_candles: crate::historical_reader::HistoricalCandleCache::new(),
        http: reqwest::Client::new(),
        ls_auth: Some(crate::ls_rest::LsAuth::test_fixture_at(
            "http://127.0.0.1:1",
        )),
        candle_ingestion: Arc::new(
            crate::candle_ingestion::CandleIngestionService::open(&root).unwrap(),
        ),
        data_root: root.clone(),
        gateway_internal_url: "http://127.0.0.1:1".into(),
        backtest_jobs: crate::backtester::JobStore::new(),
    });
    MinuteFixture {
        _dir: dir,
        _owner: owner,
        state,
        root,
    }
}

async fn wait_update_idle() {
    tokio::time::timeout(std::time::Duration::from_secs(15), async {
        while update_is_running() {
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("update releases gate");
}

async fn serve_d_rows(
    row_date: String,
    requests: Arc<Mutex<Vec<String>>>,
) -> (String, tokio::task::JoinHandle<()>) {
    let tr = collection_tr("D");
    let out_block = format!("{tr}OutBlock");
    let out_rows = format!("{tr}OutBlock1");
    let in_block = format!("{tr}InBlock");
    let app = axum::Router::new()
        .route(
            "/v2/capabilities",
            axum::routing::get(|| async {
                axum::Json(serde_json::json!({
                    "key_pool":"v1",
                    "trs":{"g3204":{"healthy_keys":1,"unique_keys":1}}
                }))
            }),
        )
        .route(
            "/v2/execute",
            axum::routing::post(move |axum::Json(request): axum::Json<serde_json::Value>| {
                let (out_block, out_rows) = (out_block.clone(), out_rows.clone());
                let symbol = request["body"][in_block.as_str()]["symbol"]
                    .as_str()
                    .unwrap_or("")
                    .to_owned();
                let requests = requests.clone();
                async move {
                    requests.lock().unwrap().push(symbol);
                    axum::Json(serde_json::json!({
                        "status":200,
                        "headers":{"tr_cont":"N"},
                        "payload":{
                            "rsp_cd":"00000",
                            out_block: {},
                            out_rows: [{"date":row_date,"open":100,"high":110,"low":90,"close":105,"volume":1}]
                        },
                        "attempts":1,"result":"success","outcome_unknown":false
                    }))
                }
            }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    (
        url,
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() }),
    )
}

/// ② blocker: one Busy pre-check leg is isolated by a worker (cursor moves on),
/// normal D and the period lane run in the same invocation, and the run end
/// re-arms the B backoff so the next 30s tick resumes.
#[tokio::test]
async fn bt159_busy_precheck_leg_isolated_period_lane_runs_and_rearms_resume() {
    let _serial = crate::test_update_gate::us().await;
    DAILY_UPDATE_PENDING.store(false, Ordering::SeqCst);
    let dir = crate::test_temp::TestTempDir::new("bt159-busy-period-lane");
    let root = dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    let anchor = Path::new(&root).join("candle-store/us/D/SEED.csv");
    std::fs::create_dir_all(anchor.parent().unwrap()).unwrap();
    std::fs::write(&anchor, "1786060800,1,2,0.5,1.5,10\n").unwrap();
    crate::collection_targets::test_admit(&root, &[], &["AAA", "BBB", "CCC"]);

    let now = Utc::now();
    let target = full_session_settled_date(now.timestamp());
    let date = NaiveDate::parse_from_str(&target, "%Y-%m-%d").unwrap();
    let row_date = daily_storage_settled_date(now.timestamp()).replace('-', "");
    let plan = target_plan(vec![
        us_symbol("AAA"),
        us_symbol("BBB"),
        us_symbol("CCC"),
    ]);
    let mut legs = build_update_legs_for_periods(
        &plan,
        date,
        &plan.hot,
        &["1m".into()],
        now.timestamp(),
    );
    legs.retain(|leg| {
        (matches!(leg.symbol.symbol.as_str(), "AAA" | "BBB") && leg.period == "D")
            || (leg.symbol.symbol == "CCC" && leg.period == "1m")
    });
    legs.sort_by_key(|leg| leg.period != "D");
    assert_eq!(legs.len(), 3);
    let minute_start = legs
        .iter()
        .position(|leg| leg.period == "1m")
        .expect("minute leg");
    let busy_leg = legs[0].clone();
    let busy_id = incremental::key(&busy_leg);
    let minute_id = incremental::key(&legs[minute_start]);
    let mut st = UsUpdateState {
        campaign_id: "bt159-lane".into(),
        target_date: target.clone(),
        running: false,
        resume_pending: true,
        execution_settled: false,
        coverage_complete: false,
        regular_zero_scope_checked: true,
        frozen_work_ref: crate::candle_due::freeze_work(&root, &(&plan, &legs)).unwrap(),
        denominator: Some(crate::candle_due::Denominator {
            coordinates_count: legs.len(),
            coordinates_hash: crate::calendar_contract::hash(
                &serde_json::to_vec(&legs).unwrap(),
            ),
            ..Default::default()
        }),
        next_leg: 0,
        legs_total: legs.len(),
        ..Default::default()
    };
    st.journal.campaign = st.campaign_id.clone();
    // Minute member already settled so this invocation focuses on D isolation
    // and the period lane.
    st.journal.settled.insert(minute_id, true);
    let mut item = incremental::fresh(&st, &busy_leg);
    item.state.execution_state = crate::candle_store::UpdateExecutionState::LsInflight;
    item.state.coverage_state = crate::candle_store::UpdateCoverageState::MissingRetryable;
    item.state.commit_intent = Some("busy-intent".into());
    item.state.ls_attempts = 1;
    item.state.next_retry_at =
        Some((now + chrono::Duration::seconds(3600)).to_rfc3339());
    item.busy_retry_count = 5;
    st.isolated.insert(busy_id.clone(), item);
    save_update_state(&root, &st);

    // Frozen empty period campaign resumes cleanly and records completion.
    let period_plan = target_plan(Vec::new());
    let period_legs: Vec<UpdateLeg> = Vec::new();
    save_update_state(
        &root,
        &UsUpdateState {
            period_only: true,
            campaign_id: "bt159-period".into(),
            target_date: target,
            resume_pending: true,
            frozen_work_ref: crate::candle_due::freeze_work(
                &root,
                &(&period_plan, &period_legs),
            )
            .unwrap(),
            denominator: Some(crate::candle_due::Denominator {
                coordinates_count: 0,
                coordinates_hash: crate::calendar_contract::hash(
                    &serde_json::to_vec(&period_legs).unwrap(),
                ),
                ..Default::default()
            }),
            ..Default::default()
        },
    );

    let requests = Arc::new(Mutex::new(Vec::new()));
    let (url, server) = serve_d_rows(row_date, requests.clone()).await;
    let state = Arc::new(EngineState {
        candles: crate::candle::CandleStore::new(),
        historical_candles: crate::historical_reader::HistoricalCandleCache::new(),
        http: reqwest::Client::new(),
        ls_auth: Some(crate::ls_rest::LsAuth::test_fixture_at(&url)),
        candle_ingestion: Arc::new(
            crate::candle_ingestion::CandleIngestionService::open(&root).unwrap(),
        ),
        data_root: root.clone(),
        gateway_internal_url: url,
        backtest_jobs: crate::backtester::JobStore::new(),
    });
    let parser = hold_parser_for(&root, 400);
    tokio::time::timeout(
        std::time::Duration::from_secs(20),
        run_daily_update(state.clone(), 17, now),
    )
    .await
    .expect("run_daily_update finishes");
    parser.join().unwrap();
    let sent = requests.lock().unwrap().clone();
    assert!(sent.iter().any(|symbol| symbol == "BBB"), "normal D ran: {sent:?}");
    assert!(!sent.iter().any(|symbol| symbol == "AAA"), "Busy leg not fetched: {sent:?}");
    let after = current_update_state(&root);
    assert!(
        after.stopped_because.starts_with("daily_family_pending:GenerationBusy"),
        "{}",
        after.stopped_because
    );
    assert_eq!(after.daily_family_busy_retry_count, 1);
    let next_at = chrono::DateTime::parse_from_rfc3339(
        after
            .daily_family_busy_next_retry_at
            .as_deref()
            .expect("next retry"),
    )
    .unwrap()
    .with_timezone(&Utc);
    assert!(DAILY_UPDATE_PENDING.load(Ordering::SeqCst));
    assert_eq!(after.journal.settled.get(&busy_id), Some(&false));
    assert!(after.next_leg >= minute_start, "cursor not pinned: {}", after.next_leg);
    let kept = &after.isolated[&busy_id];
    assert_eq!(kept.state.commit_intent.as_deref(), Some("busy-intent"));
    assert_eq!(kept.state.last_error_class, "generation_busy");
    let period = period_update_state(&root);
    assert!(period.finished_at.is_some(), "period lane ran: {}", period.stopped_because);

    // Next 30s tick resumes after the bounded delay.
    std::fs::write(native_update_path(&root, true), b"{invalid").unwrap();
    let starts = crate::backfill_util::test_watch_worker_starts(&root);
    let _ = daily_retry_tick(
        state.clone(),
        17,
        false,
        next_at - chrono::Duration::seconds(1),
    );
    assert!(starts.snapshot().get("us_update").is_none());
    assert!(daily_retry_tick(
        state.clone(),
        17,
        false,
        next_at + chrono::Duration::seconds(1)
    ));
    wait_update_idle().await;
    assert_eq!(starts.snapshot().get("us_update"), Some(&1));
    DAILY_UPDATE_PENDING.store(false, Ordering::SeqCst);
    server.abort();
}

/// ② A Busy-family stop re-arms the 30s pending flag with a bounded next time,
/// and the next 30s tick resumes the daily run automatically.
#[tokio::test]
async fn bt159_busy_stop_rearms_auto_resume_on_the_next_tick() {
    let _serial = crate::test_update_gate::us().await;
    let fixture = minute_fixture("bt159-busy-resume");
    let (state, root) = (fixture.state.clone(), fixture.root.clone());
    let parser = hold_parser(&root);
    run_daily_update(state.clone(), 17, Utc::now()).await;
    drop(parser);
    let after = current_update_state(&root);
    assert!(
        after.stopped_because.starts_with("daily_family_pending:"),
        "{}",
        after.stopped_because
    );
    assert_eq!(after.daily_family_busy_retry_count, 1);
    assert!(!after.daily_family_busy_since.is_empty());
    let next_at = chrono::DateTime::parse_from_rfc3339(
        after.daily_family_busy_next_retry_at.as_deref().expect("next retry"),
    )
    .unwrap()
    .with_timezone(&Utc);
    assert!(DAILY_UPDATE_PENDING.load(Ordering::SeqCst));
    // Avoid a real provider path on the resumed run: period state becomes an
    // ordinary non-Busy stop, enough to prove the tick starts the worker.
    std::fs::write(native_update_path(&root, true), b"{invalid").unwrap();
    let starts = crate::backfill_util::test_watch_worker_starts(&root);
    let _ = daily_retry_tick(
        state.clone(),
        17,
        false,
        next_at - chrono::Duration::seconds(1),
    );
    assert!(starts.snapshot().get("us_update").is_none());
    assert!(daily_retry_tick(
        state.clone(),
        17,
        false,
        next_at + chrono::Duration::seconds(1)
    ));
    wait_update_idle().await;
    assert_eq!(starts.snapshot().get("us_update"), Some(&1));
    DAILY_UPDATE_PENDING.store(false, Ordering::SeqCst);
}

/// ② Consecutive Busy stops beyond 24 hours become a visible failure and stop
/// auto-resuming.
#[tokio::test]
async fn bt159_busy_stop_after_24h_is_a_visible_failure() {
    let _serial = crate::test_update_gate::us().await;
    let fixture = minute_fixture("bt159-busy-24h");
    let (state, root) = (fixture.state.clone(), fixture.root.clone());
    let mut st = current_update_state(&root);
    st.daily_family_busy_since = retry_rfc3339(
        Utc::now().timestamp() - DAILY_FAMILY_BUSY_MAX_CONSECUTIVE_SECS - 1,
    );
    save_update_state(&root, &st);
    let parser = hold_parser(&root);
    run_daily_update(state.clone(), 17, Utc::now()).await;
    drop(parser);
    let after = current_update_state(&root);
    assert!(
        after
            .stopped_because
            .starts_with("daily_family_busy_exhausted:"),
        "{}",
        after.stopped_because
    );
    assert!(after.daily_family_busy_next_retry_at.is_none());
    assert!(!DAILY_UPDATE_PENDING.load(Ordering::SeqCst));
    let starts = crate::backfill_util::test_watch_worker_starts(&root);
    assert!(!daily_retry_tick(
        state,
        17,
        false,
        Utc::now() + chrono::Duration::seconds(3600)
    ));
    assert!(starts.snapshot().is_empty());
}

fn exhausted_retry(symbol: &str, message: &str) -> UsDailyRetry {
    UsDailyRetry {
        symbol: symbol.into(),
        exchcd: "82".into(),
        exchange: "NAS".into(),
        trading_date: "2026-12-14".into(),
        attempts: 2,
        outcome: "exhausted_error".into(),
        provider_error_class: "ls_g3204".into(),
        provider_error_message: message.into(),
        ..Default::default()
    }
}

/// ⑤ Startup revival restores only Busy/WAL exhausted entries, records the
/// count, and never repeats on a second boot.
#[test]
fn bt159_boot_revival_filters_by_reason_and_runs_once() {
    let dir = crate::test_temp::TestTempDir::new("bt159-revival");
    let root = dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    let now = 1_900_000_000i64;
    save_update_state(
        &root,
        &UsUpdateState {
            daily_retries: vec![
                exhausted_retry("BUSY", "GenerationBusy: parser occupied"),
                exhausted_retry("WAL", "target WAL not committed/applied for coordinate"),
                exhausted_retry("PROV", "ls g3204 response missing expected g3204OutBlock"),
            ],
            ..Default::default()
        },
    );
    assert_eq!(revive_exhausted_busy_daily_retries(&root, now).unwrap(), 2);
    let after = current_update_state(&root);
    assert!(after.daily_busy_revival_done);
    assert_eq!(after.daily_busy_revived_count, 2);
    assert_eq!(after.daily_busy_revived_at, retry_rfc3339(now));
    let by_symbol = |symbol: &str| {
        after
            .daily_retries
            .iter()
            .find(|entry| entry.symbol == symbol)
            .unwrap()
    };
    assert_eq!(by_symbol("BUSY").retry_at, retry_rfc3339(now));
    assert_eq!(by_symbol("WAL").retry_at, retry_rfc3339(now + 1));
    for symbol in ["BUSY", "WAL"] {
        let entry = by_symbol(symbol);
        assert_eq!(entry.outcome, "error", "{symbol}");
        assert_eq!(entry.attempts, 2, "{symbol}");
    }
    let provider = by_symbol("PROV");
    assert_eq!(provider.outcome, "exhausted_error");
    assert!(provider.retry_at.is_empty());

    // A second boot does not revive even a newly exhausted Busy entry.
    let mut next = after;
    next.daily_retries.push(exhausted_retry(
        "LATE",
        "GenerationBusy: parser occupied",
    ));
    save_update_state(&root, &next);
    assert_eq!(revive_exhausted_busy_daily_retries(&root, now + 60).unwrap(), 0);
    let second = current_update_state(&root);
    let late = second
        .daily_retries
        .iter()
        .find(|entry| entry.symbol == "LATE")
        .unwrap();
    assert_eq!(late.outcome, "exhausted_error");
    assert!(late.retry_at.is_empty());
    assert_eq!(second.daily_busy_revived_count, 2);
}
