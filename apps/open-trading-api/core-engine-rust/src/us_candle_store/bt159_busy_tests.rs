//! BT #159: GenerationBusy is deferral, not a failed attempt or campaign stop.
use super::*;
use crate::us_candle_store::test_common::hold_parser;
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};


/// `open_read_view_with_retry` budget: 4 attempts x 100ms
/// `PARSE_WAIT_TIMEOUT` + [10, 20, 40]ms backoff = ~470ms. Hold for 1000ms
/// (>2x the budget) so the pre-check deterministically expires as Busy while
/// ordinary legs still finish after release.
const BT159_PRECHECK_BUSY_HOLD_MS: u64 = 1000;

/// Holds the parser past the pre-check Busy retry budget, then releases it so
/// ordinary legs can finish in the same run.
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
    crate::us_candle_store::test_common::us_symbol(symbol, false, "fixture")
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
    let parser = hold_parser_for(&root, BT159_PRECHECK_BUSY_HOLD_MS);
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
    crate::test_support::wait_until(std::time::Duration::from_secs(15), || !update_is_running()).await;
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
    item.busy_retry_count = 5;
    st.isolated.insert(busy_id.clone(), item);
    save_update_state(&root, &st);

    // Frozen empty period campaign resumes cleanly and records completion.
    let period_plan = target_plan(Vec::new());
    let period_legs: Vec<UpdateLeg> = Vec::new();
    let period_state = UsUpdateState {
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
    };
    save_update_state(&root, &period_state);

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
    let parser = hold_parser_for(&root, BT159_PRECHECK_BUSY_HOLD_MS);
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
    let leg_retry_at = chrono::DateTime::parse_from_rfc3339(
        after.isolated[&busy_id]
            .state
            .next_retry_at
            .as_deref()
            .expect("leg retry"),
    )
    .unwrap()
    .with_timezone(&Utc);
    assert!(
        next_at.timestamp() >= leg_retry_at.timestamp(),
        "daily-family retry must not wake before the isolated leg: {next_at} < {leg_retry_at}"
    );
    assert!(DAILY_UPDATE_PENDING.load(Ordering::SeqCst));
    assert_eq!(after.journal.settled.get(&busy_id), Some(&false));
    assert!(after.next_leg >= minute_start, "cursor not pinned: {}", after.next_leg);
    let kept = &after.isolated[&busy_id];
    assert_eq!(kept.state.commit_intent.as_deref(), Some("busy-intent"));
    assert_eq!(kept.state.last_error_class, "generation_busy");
    let period = period_update_state(&root);
    assert!(period.finished_at.is_some(), "period lane ran: {}", period.stopped_because);

    // Next 30s tick resumes after the bounded delay and actually completes the
    // deferred AAA/D leg through the next run, clearing the Busy accounting.
    // Make the leg timer due for the real worker clock (the tick clock advances
    // only the daily-family gate).
    let mut due_state = current_update_state(&root);
    due_state
        .isolated
        .get_mut(&busy_id)
        .unwrap()
        .state
        .next_retry_at = Some(retry_rfc3339(Utc::now().timestamp() - 1));
    save_update_state(&root, &due_state);
    save_update_state(&root, &period_state);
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
    let finished = current_update_state(&root);
    assert_eq!(
        finished.journal.settled.get(&busy_id),
        Some(&true),
        "deferred AAA/D leg completed on resume: {}",
        finished.stopped_because
    );
    assert_eq!(finished.daily_family_busy_retry_count, 0);
    assert!(finished.daily_family_busy_since.is_empty());
    assert!(finished.daily_family_busy_next_retry_at.is_none());
    assert!(
        requests.lock().unwrap().iter().any(|symbol| symbol == "AAA"),
        "resumed run fetched the deferred leg"
    );
    DAILY_UPDATE_PENDING.store(false, Ordering::SeqCst);
    server.abort();
}

/// BT #159 r3: with a GenerationBusy leg present, pause/breaker/window/guard/
/// failed/shutdown endings keep their stop reason and do not increment the
/// daily-family Busy retry counter.
#[test]
fn bt159_busy_rearm_guard_keeps_non_normal_stop_reasons() {
    let leg = day_leg("AAA");
    let id = incremental::key(&leg);
    let make_state = |reason: &str, settled: bool| {
        let mut st = UsUpdateState {
            campaign_id: "bt159-guard".into(),
            target_date: "2026-09-04".into(),
            execution_settled: settled,
            stopped_because: reason.into(),
            ..Default::default()
        };
        st.journal.campaign = st.campaign_id.clone();
        let mut item = incremental::fresh(&st, &leg);
        item.state.coverage_state = crate::candle_store::UpdateCoverageState::MissingRetryable;
        item.state.last_error_class = "generation_busy".into();
        item.state.next_retry_at = Some(retry_rfc3339(1_900_000_032));
        st.isolated.insert(id.clone(), item);
        st
    };
    let now = 1_900_000_000i64;
    for reason in [
        "collectors_paused",
        "provider_breaker",
        "window_exceeded",
        "runaway_guard",
        "update_failed:boom",
        "shutdown",
    ] {
        for settled in [false, true] {
            let mut st = make_state(reason, settled);
            let rearmed =
                rearm_daily_family_busy_after_run(&mut st, &[leg.clone()], true, false, now);
            assert!(rearmed.is_none(), "{reason} settled={settled}");
            assert_eq!(st.stopped_because, reason);
            assert_eq!(st.daily_family_busy_retry_count, 0, "{reason}");
            assert!(st.daily_family_busy_since.is_empty(), "{reason}");
            assert!(st.daily_family_busy_next_retry_at.is_none(), "{reason}");
        }
    }
    for (run_ok, shutting_down) in [(true, true), (false, false)] {
        let mut st = make_state("partial_failures", true);
        let rearmed =
            rearm_daily_family_busy_after_run(&mut st, &[leg.clone()], run_ok, shutting_down, now);
        assert!(rearmed.is_none());
        assert_eq!(st.stopped_because, "partial_failures");
        assert_eq!(st.daily_family_busy_retry_count, 0);
        assert!(st.daily_family_busy_next_retry_at.is_none());
    }

    // A normally settled run with a Busy leg arms the bounded retry, but not
    // before the leg's own next_retry_at.
    let mut st = make_state("partial_failures", true);
    let rearmed = rearm_daily_family_busy_after_run(&mut st, &[leg], true, false, now);
    assert_eq!(rearmed, Some(true));
    assert_eq!(
        st.stopped_because,
        "daily_family_pending:GenerationBusy"
    );
    assert_eq!(st.daily_family_busy_retry_count, 1);
    let expected_retry_at = retry_rfc3339(1_900_000_032);
    assert_eq!(
        st.daily_family_busy_next_retry_at.as_deref(),
        Some(expected_retry_at.as_str())
    );
}

/// BT #159 r3: a real provider_breaker run end with a GenerationBusy leg keeps
/// the breaker stop reason and does not arm the daily-family Busy counter.
#[tokio::test]
async fn bt159_busy_provider_breaker_end_is_not_overwritten() {
    let _serial = crate::test_update_gate::us().await;
    DAILY_UPDATE_PENDING.store(false, Ordering::SeqCst);
    let dir = crate::test_temp::TestTempDir::new("bt159-busy-breaker");
    let root = dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    let anchor = Path::new(&root).join("candle-store/us/D/SEED.csv");
    std::fs::create_dir_all(anchor.parent().unwrap()).unwrap();
    std::fs::write(&anchor, "1786060800,1,2,0.5,1.5,10\n").unwrap();
    crate::collection_targets::test_admit(&root, &[], &["AAA", "BBB"]);

    let now = Utc::now();
    let target = full_session_settled_date(now.timestamp());
    let date = NaiveDate::parse_from_str(&target, "%Y-%m-%d").unwrap();
    let plan = target_plan(vec![us_symbol("AAA"), us_symbol("BBB")]);
    let mut legs = build_update_legs_for_periods(&plan, date, &[], &[], now.timestamp());
    legs.retain(|leg| leg.period == "D");
    assert_eq!(legs.len(), 2);
    let busy_leg = legs[0].clone();
    let busy_id = incremental::key(&busy_leg);
    let mut st = UsUpdateState {
        campaign_id: "bt159-breaker".into(),
        target_date: target,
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
    st.journal.settled.insert(busy_id.clone(), false);
    let mut item = incremental::fresh(&st, &busy_leg);
    item.state.coverage_state = crate::candle_store::UpdateCoverageState::MissingRetryable;
    item.state.last_error_class = "generation_busy".into();
    item.state.next_retry_at = Some(retry_rfc3339(now.timestamp() + 3600));
    st.isolated.insert(busy_id.clone(), item);
    save_update_state(&root, &st);

    let tr = collection_tr("D");
    let in_block = format!("{tr}InBlock");
    let requests = Arc::new(Mutex::new(Vec::new()));
    let seen = requests.clone();
    let app = axum::Router::new()
        .route(
            "/v2/capabilities",
            axum::routing::get(move || async move {
                axum::Json(serde_json::json!({
                    "key_pool":"v1",
                    "trs":{"g3204":{"healthy_keys":1,"unique_keys":1}}
                }))
            }),
        )
        .route(
            "/v2/execute",
            axum::routing::post(move |axum::Json(request): axum::Json<serde_json::Value>| {
                let in_block = in_block.clone();
                let seen = seen.clone();
                async move {
                    let symbol = request["body"][in_block.as_str()]["symbol"]
                        .as_str()
                        .unwrap_or("")
                        .to_owned();
                    seen.lock().unwrap().push(symbol);
                    (
                        axum::http::StatusCode::OK,
                        axum::Json(serde_json::json!({
                            "status":401, "headers":{}, "payload":{},
                            "attempts":1, "result":"credential_unavailable",
                            "all_eligible_unavailable":true, "outcome_unknown":false
                        })),
                    )
                }
            }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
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
    tokio::time::timeout(
        std::time::Duration::from_secs(20),
        run_daily_update(state, 17, now),
    )
    .await
    .expect("run_daily_update finishes");
    let after = current_update_state(&root);
    assert_eq!(after.stopped_because, "provider_breaker");
    assert_eq!(after.daily_family_busy_retry_count, 0);
    assert!(after.daily_family_busy_since.is_empty());
    assert!(after.daily_family_busy_next_retry_at.is_none());
    assert_eq!(after.journal.settled.get(&busy_id), Some(&false));
    let sent = requests.lock().unwrap().clone();
    assert!(sent.iter().any(|symbol| symbol == "BBB"), "{sent:?}");
    assert!(!sent.iter().any(|symbol| symbol == "AAA"), "{sent:?}");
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

/// BT #159 follow-up: a readable listing snapshot for `listing_validity_hash`.
fn bt159_seed_us_listing(root: &str, symbols: &[&str]) {
    let path = Path::new(root).join("candle-ingestion/series-date-ledger.json");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let series: Vec<_> = symbols
        .iter()
        .map(|symbol| {
            serde_json::json!({
                "asset": "equity", "market": "us", "venue": "regular",
                "symbol": symbol, "timeframe": "D",
                "store_ref": format!("candle-store/us/D/{symbol}.csv"),
                "dates": [],
                "eligibility": {
                    "listing_start_date": "20260101", "listing_start_proof": "fixture",
                    "eligibility_start_date": "20260101", "eligibility_start_proof": "fixture",
                    "listing_end_date": null, "listing_end_proof": "",
                    "eligibility_end_date": null, "eligibility_end_proof": ""
                }
            })
        })
        .collect();
    std::fs::write(
        &path,
        serde_json::to_vec(&serde_json::json!({
            "schema_version": 1,
            "reconciled_at": "2026-01-01T00:00:00Z",
            "window_start": "20250101",
            "window_end": "20261231",
            "scan_complete": false,
            "stats": {
                "files_discovered": 0, "series_scanned": 0, "bytes_read": 0,
                "entries_written": 0,
                "limits": {
                    "max_series": 20000, "max_bytes": 100000000,
                    "max_entries": 100000, "max_wall_seconds": 60
                }
            },
            "series": series
        }))
        .unwrap(),
    )
    .unwrap();
}

fn bt159_listing_state(root: &str, url: &str) -> Arc<EngineState> {
    crate::us_candle_store::test_common::state_for(root, url)
}

async fn bt159_serve_daily_rows(
    row_dates: Vec<String>,
    requests: Arc<Mutex<Vec<String>>>,
) -> (String, tokio::task::JoinHandle<()>) {
    let rows: Vec<serde_json::Value> = row_dates
        .iter()
        .map(|date| {
            serde_json::json!({
                "date": date, "open": 100, "high": 110, "low": 90,
                "close": 105, "volume": 1
            })
        })
        .collect();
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
                let (out_block, out_rows, rows) =
                    (out_block.clone(), out_rows.clone(), rows.clone());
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
                            out_rows: rows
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

/// BT #159 follow-up: a listing-validity `GenerationBusy` at campaign entry is
/// a bounded deferral, not a permanent `listing_validity_unavailable` stop. It
/// re-arms `DAILY_UPDATE_PENDING`, waits for the bounded next retry, and the
/// resumed campaign clears all Busy accounting on normal completion.
#[tokio::test]
async fn bt159_listing_validity_generation_busy_defers_and_rearms_pending() {
    let _serial = crate::test_update_gate::us().await;
    let _progress = progress_test_guard();
    DAILY_UPDATE_PENDING.store(false, Ordering::SeqCst);
    let dir = crate::test_temp::TestTempDir::new("bt159-listing-busy");
    let root = dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    crate::collection_targets::test_admit(&root, &[], &["AAPL"]);
    crate::collection_targets::test_set_minute_default(
        &root,
        crate::collection_targets::Market::Us,
        false,
    );
    bt159_seed_us_listing(&root, &["AAPL"]);
    let now = Utc::now();
    let target = full_session_settled_date(now.timestamp());
    let date = NaiveDate::parse_from_str(&target, "%Y-%m-%d").unwrap();
    let row_dates: Vec<String> = (0..6)
        .map(|back| {
            (date - Duration::days(back))
                .format("%Y%m%d")
                .to_string()
        })
        .collect();
    let requests = Arc::new(Mutex::new(Vec::new()));
    let (url, server) = bt159_serve_daily_rows(row_dates, requests.clone()).await;
    let state = bt159_listing_state(&root, &url);

    let parser = hold_parser(&root);
    run_daily_update(state.clone(), 20, now).await;
    drop(parser);
    let after = current_update_state(&root);
    assert!(
        after.stopped_because.starts_with("daily_family_pending:"),
        "Busy listing validity must defer: {}",
        after.stopped_because
    );
    assert!(after.finished_at.is_none(), "not permanently finished");
    assert!(after.last_error.is_none(), "not a durable startup error");
    assert!(
        after.daily_family_busy_next_retry_at.is_some(),
        "bounded retry scheduled"
    );
    assert_eq!(after.daily_family_busy_retry_count, 1);
    assert!(DAILY_UPDATE_PENDING.load(Ordering::SeqCst), "pending re-armed");
    assert!(requests.lock().unwrap().is_empty(), "no provider call while Busy");

    // The pending tick must not spin before the scheduled retry time.
    let next_at = chrono::DateTime::parse_from_rfc3339(
        after
            .daily_family_busy_next_retry_at
            .as_deref()
            .expect("next retry"),
    )
    .unwrap()
    .with_timezone(&Utc);
    let starts = crate::backfill_util::test_watch_worker_starts(&root);
    let _ = daily_retry_tick(
        state.clone(),
        20,
        false,
        next_at - chrono::Duration::seconds(1),
    );
    assert!(starts.snapshot().get("us_update").is_none(), "not due yet");

    // Once due and the parser is free, the campaign runs and clears Busy state.
    run_daily_update(
        state.clone(),
        20,
        next_at + chrono::Duration::seconds(1),
    )
    .await;
    let finished = current_update_state(&root);
    assert!(
        requests.lock().unwrap().iter().any(|symbol| symbol == "AAPL"),
        "resumed campaign reached the provider"
    );
    assert_eq!(
        finished.stopped_because, "finished",
        "campaign completed normally: {finished:?}"
    );
    assert_eq!(finished.daily_family_busy_retry_count, 0);
    assert!(finished.daily_family_busy_since.is_empty());
    assert!(finished.daily_family_busy_next_retry_at.is_none());
    assert!(!DAILY_UPDATE_PENDING.load(Ordering::SeqCst));
    DAILY_UPDATE_PENDING.store(false, Ordering::SeqCst);
    server.abort();
    let _ = server.await;
}

/// BT #159 follow-up: repeated listing-validity Busy beyond the 24h cap becomes
/// the visible `daily_family_busy_exhausted` stop and stays fail-closed.
#[tokio::test]
async fn bt159_listing_validity_generation_busy_exhausted_stops_after_24h() {
    let _serial = crate::test_update_gate::us().await;
    let _progress = progress_test_guard();
    DAILY_UPDATE_PENDING.store(false, Ordering::SeqCst);
    let dir = crate::test_temp::TestTempDir::new("bt159-listing-24h");
    let root = dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    crate::collection_targets::test_admit(&root, &[], &["AAPL"]);
    crate::collection_targets::test_set_minute_default(
        &root,
        crate::collection_targets::Market::Us,
        false,
    );
    bt159_seed_us_listing(&root, &["AAPL"]);
    save_update_state(
        &root,
        &UsUpdateState {
            daily_family_busy_retry_count: 1,
            daily_family_busy_since: retry_rfc3339(
                Utc::now().timestamp() - DAILY_FAMILY_BUSY_MAX_CONSECUTIVE_SECS - 1,
            ),
            ..Default::default()
        },
    );
    let state = bt159_listing_state(&root, "http://127.0.0.1:1");
    let parser = hold_parser(&root);
    run_daily_update(state.clone(), 20, Utc::now()).await;
    drop(parser);
    let after = current_update_state(&root);
    assert!(
        after
            .stopped_because
            .starts_with("daily_family_busy_exhausted:"),
        "{}",
        after.stopped_because
    );
    assert!(after.finished_at.is_some(), "exhausted stop is terminal");
    assert!(after.daily_family_busy_next_retry_at.is_none());
    assert!(
        after
            .last_error
            .as_deref()
            .is_some_and(|reason| reason.starts_with("daily_family_busy_exhausted:")),
        "{:?}",
        after.last_error
    );
    assert!(
        !DAILY_UPDATE_PENDING.load(Ordering::SeqCst),
        "exhausted stop does not re-arm pending"
    );
}

/// BT #159 follow-up: a non-Busy listing-validity failure keeps its existing
/// immediate fail-closed `listing_validity_unavailable` behavior.
#[tokio::test]
async fn bt159_listing_validity_non_busy_error_fails_closed() {
    let _serial = crate::test_update_gate::us().await;
    let _progress = progress_test_guard();
    DAILY_UPDATE_PENDING.store(true, Ordering::SeqCst);
    let dir = crate::test_temp::TestTempDir::new("bt159-listing-invalid");
    let root = dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    crate::collection_targets::test_admit(&root, &[], &["AAPL"]);
    crate::collection_targets::test_set_minute_default(
        &root,
        crate::collection_targets::Market::Us,
        false,
    );
    let listing = Path::new(&root).join("candle-ingestion/series-date-ledger.json");
    std::fs::create_dir_all(listing.parent().unwrap()).unwrap();
    std::fs::write(&listing, b"{not valid json").unwrap();
    let state = bt159_listing_state(&root, "http://127.0.0.1:1");
    let started = Utc::now();
    run_daily_update(state.clone(), 20, started).await;
    let after = current_update_state(&root);
    assert!(
        after.stopped_because.starts_with("listing_validity_unavailable:"),
        "{}",
        after.stopped_because
    );
    assert!(after.finished_at.is_some());
    assert_eq!(after.daily_family_busy_retry_count, 0);
    assert!(after.daily_family_busy_since.is_empty());
    assert!(after.daily_family_busy_next_retry_at.is_none());
    assert!(
        !DAILY_UPDATE_PENDING.load(Ordering::SeqCst),
        "non-Busy error fails closed"
    );
    DAILY_UPDATE_PENDING.store(false, Ordering::SeqCst);
}

fn bt138_us_symbol(symbol: &str) -> UsSymbol {
    crate::us_candle_store::test_common::us_symbol(symbol, true, "fixture")
}

fn bt138_engine(root: &str) -> Arc<EngineState> {
    crate::us_candle_store::test_common::state_for(root, "http://127.0.0.1:1")
}

fn bt138_empty_period_state(root: &str, campaign: &str) -> UsUpdateState {
    let period_plan = target_plan(Vec::new());
    let period_legs: Vec<UpdateLeg> = Vec::new();
    UsUpdateState {
        campaign_id: campaign.into(),
        target_date: "2026-12-18".into(),
        period_only: true,
        running: true,
        resume_pending: true,
        stopped_because: "update_failed:GenerationBusy: parser occupied".into(),
        frozen_work_ref: crate::candle_due::freeze_work(root, &(&period_plan, &period_legs))
            .unwrap(),
        denominator: Some(crate::candle_due::Denominator {
            coordinates_count: 0,
            coordinates_hash: crate::calendar_contract::hash(
                &serde_json::to_vec(&period_legs).unwrap(),
            ),
            ..Default::default()
        }),
        ..Default::default()
    }
}

fn bt138_daily_fixture(
    root: &str,
) -> (Vec<UpdateLeg>, usize, crate::candle_due::Denominator, String, String) {
    crate::collection_targets::test_admit(root, &[], &["AAA"]);
    let now = Utc::now();
    let target = full_session_settled_date(now.timestamp());
    let date = NaiveDate::parse_from_str(&target, "%Y-%m-%d").unwrap();
    let row_date = daily_storage_settled_date(now.timestamp()).replace('-', "");
    let plan = target_plan(vec![bt138_us_symbol("AAA")]);
    let mut legs = build_update_legs_for_periods(
        &plan,
        date,
        &plan.hot,
        &["1m".into()],
        now.timestamp(),
    );
    legs.retain(|leg| leg.symbol.symbol == "AAA" && matches!(leg.period.as_str(), "D" | "1m"));
    legs.sort_by_key(|leg| leg.period != "D");
    assert_eq!(legs.len(), 2, "{legs:?}");
    let minute_start = legs.iter().position(|leg| leg.period == "1m").unwrap();
    let denominator = crate::candle_due::Denominator {
        coordinates_count: legs.len(),
        coordinates_hash: crate::calendar_contract::hash(
            &serde_json::to_vec(&legs).unwrap(),
        ),
        ..Default::default()
    };
    (legs, minute_start, denominator, target, row_date)
}

fn bt138_daily_state(
    root: &str,
    legs: &[UpdateLeg],
    minute_start: usize,
    target: &str,
) -> UsUpdateState {
    let plan = target_plan(vec![bt138_us_symbol("AAA")]);
    let mut st = UsUpdateState {
        campaign_id: "bt138-daily-campaign".into(),
        target_date: target.to_owned(),
        running: true,
        resume_pending: true,
        regular_zero_scope_checked: true,
        frozen_work_ref: crate::candle_due::freeze_work(root, &(&plan, legs)).unwrap(),
        denominator: Some(crate::candle_due::Denominator {
            coordinates_count: legs.len(),
            coordinates_hash: crate::calendar_contract::hash(
                &serde_json::to_vec(legs).unwrap(),
            ),
            ..Default::default()
        }),
        next_leg: 0,
        done: 1,
        legs_total: legs.len(),
        daily_retries: vec![UsDailyRetry {
            symbol: "AAA".into(),
            exchcd: "82".into(),
            exchange: "NAS".into(),
            trading_date: target.to_owned(),
            attempts: 2,
            retry_at: "2020-01-01T00:00:00Z".into(),
            outcome: "error".into(),
            ..Default::default()
        }],
        ..Default::default()
    };
    st.journal.campaign = st.campaign_id.clone();
    st.journal
        .settled
        .insert(incremental::key(&legs[minute_start]), true);
    st
}

#[tokio::test]
async fn bt138_us_period_resume_reconciles_provider_empty_and_runs_daily_despite_overdue_retries() {
    let _serial = crate::test_update_gate::us().await;
    let _progress = progress_test_guard();
    DAILY_UPDATE_PENDING.store(false, Ordering::SeqCst);
    let dir = crate::test_temp::TestTempDir::new("bt138-period-resume");
    let root = dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);

    let p_sym = bt138_us_symbol("AAA");
    let completion = || crate::candle_store::period_completion::PeriodCompletion {
        calendar_start: None,
        start: "2025-01-01".into(),
        end: "2026-12-31".into(),
        allowed: Default::default(),
        missing: Default::default(),
    };
    let mut period_legs = Vec::new();
    for period in ["W", "M"] {
        period_legs.push(UpdateLeg {
            symbol: p_sym.clone(),
            period: period.into(),
            security_key: None,
            tier: UpdateTier::BoundaryCold,
            daily_back_days: 0,
            target_date: "2026-12-18".into(),
            bucket_id: "2026-12-18".into(),
            completion: Some(completion()),
        });
        let path = csv_path(&root, period, "AAA");
        let mut row = crate::candle_csv::Row::legacy(Candle::new(
            NaiveDate::from_ymd_opt(2026, 3, 2)
                .unwrap()
                .and_hms_opt(0, 0, 0)
                .unwrap()
                .and_utc()
                .timestamp(),
            1.0,
            2.0,
            0.5,
            1.5,
            10.0,
        ));
        row.proof_id = "a".repeat(64);
        row.source = "ls".into();
        row.price_basis = "adjusted".into();
        row.seal();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, row.encode()).unwrap();
    }
    let period_plan = target_plan(vec![p_sym]);
    let mut period = UsUpdateState {
        campaign_id: "bt138-period-campaign".into(),
        target_date: "2026-12-18".into(),
        period_only: true,
        running: true,
        resume_pending: true,
        stopped_because: "update_failed:GenerationBusy: parser occupied".into(),
        frozen_work_ref: crate::candle_due::freeze_work(&root, &(&period_plan, &period_legs))
            .unwrap(),
        denominator: Some(crate::candle_due::Denominator {
            coordinates_count: period_legs.len(),
            coordinates_hash: crate::calendar_contract::hash(
                &serde_json::to_vec(&period_legs).unwrap(),
            ),
            ..Default::default()
        }),
        ..Default::default()
    };
    for leg in &period_legs {
        let mut item = incremental::fresh(&period, leg);
        item.state.execution_state = crate::candle_store::UpdateExecutionState::Settled;
        item.state.coverage_state = crate::candle_store::UpdateCoverageState::MissingTerminal;
        item.state.last_error_class = "provider_empty".into();
        item.state.last_error =
            "ls_no_data_without_proof: no stored period rows in requested range".into();
        item.state.was_isolated = true;
        item.state.next_retry_at = Some("2026-03-20T00:00:00Z".into());
        item.state.ls_attempts = 2;
        period.isolated.insert(incremental::key(leg), item);
    }
    parallel_update::sync_isolated_summary(&mut period);
    assert_eq!(period.unresolved_count, 2);
    for leg in &period_legs {
        let proofs = period_completion::verify_stored_complete(&root, leg).unwrap();
        assert_eq!(proofs, vec!["a".repeat(64)]);
        assert!(period.isolated.contains_key(&incremental::key(leg)));
    }
    save_update_state(&root, &period);

    let (legs, minute_start, denominator, target, row_date) =
        bt138_daily_fixture(&root);
    let mut daily = bt138_daily_state(&root, &legs, minute_start, &target);
    daily.denominator = Some(denominator);
    save_update_state(&root, &daily);

    let requests = Arc::new(Mutex::new(Vec::new()));
    let (url, server) = serve_d_rows(row_date, requests.clone()).await;
    let mut state = bt138_engine(&root);
    Arc::get_mut(&mut state).unwrap().ls_auth =
        Some(crate::ls_rest::LsAuth::test_fixture_at(&url));
    let now = Utc::now();
    tokio::time::timeout(std::time::Duration::from_secs(20), run_daily_update(state, 17, now))
        .await
        .expect("daily update finishes");

    let after_period = period_update_state(&root);
    assert_eq!(after_period.rotation_window_seconds, 15);
    assert!(!after_period.resume_pending, "{after_period:?}");
    assert_eq!(after_period.stopped_because, "finished");
    assert_eq!(after_period.unresolved_count, 0);
    for leg in &period_legs {
        let item = &after_period.isolated[&incremental::key(leg)];
        assert_eq!(
            item.state.coverage_state,
            crate::candle_store::UpdateCoverageState::CompleteLs
        );
    }
    assert_eq!(
        requests.lock().unwrap().clone(),
        vec!["AAA".to_string()],
        "period reconcile promotes stored rows with zero provider calls; only daily D runs"
    );
    let after_daily = current_update_state(&root);
    assert_eq!(
        after_daily.journal.settled.get(&incremental::key(&legs[0])),
        Some(&true)
    );
    assert!(after_daily.next_leg >= minute_start);
    assert_eq!(after_daily.stopped_because, "finished");
    DAILY_UPDATE_PENDING.store(false, Ordering::SeqCst);
    server.abort();
    let _ = server.await;
}

#[tokio::test]
async fn bt138_us_period_busy_backoff_then_resume_and_24h_exhaustion_does_not_block_d() {
    let _serial = crate::test_update_gate::us().await;
    let _progress = progress_test_guard();
    DAILY_UPDATE_PENDING.store(false, Ordering::SeqCst);
    let dir = crate::test_temp::TestTempDir::new("bt138-period-busy-backoff");
    let root = dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    save_update_state(&root, &bt138_empty_period_state(&root, "bt138-busy-backoff"));
    save_update_state(
        &root,
        &UsUpdateState {
            stopped_because: "boundary_not_due".into(),
            ..Default::default()
        },
    );
    let state = bt138_engine(&root);
    let handle = hold_parser_for(&root, 3000);
    let result = period_completion::run_campaign(&state, 17).await;
    let _ = handle.join();
    assert!(result.is_err(), "parser hold must surface GenerationBusy");
    assert!(
        result
            .as_ref()
            .unwrap_err()
            .chain()
            .any(|cause| cause
                .downcast_ref::<crate::series_ledger_store::StoreError>()
                .is_some_and(|error| error.kind
                    == crate::series_ledger_store::ErrorKind::GenerationBusy)),
        "{result:?}"
    );
    let busy = period_update_state(&root);
    assert_eq!(busy.daily_family_busy_retry_count, 1);
    assert!(
        busy.stopped_because
            .starts_with("daily_family_pending:GenerationBusy"),
        "{}",
        busy.stopped_because
    );
    assert!(busy.resume_pending);
    assert!(!busy.running);
    assert!(!busy.daily_family_busy_since.is_empty());
    let next_at = chrono::DateTime::parse_from_rfc3339(
        busy.daily_family_busy_next_retry_at
            .as_deref()
            .expect("busy retry scheduled"),
    )
    .unwrap()
    .with_timezone(&Utc);
    let now_ts = Utc::now().timestamp();
    assert!(!period_resume_due(&root, now_ts));
    assert!(!period_resume_due(&root, next_at.timestamp() - 1));
    assert!(period_resume_due(&root, next_at.timestamp() + 1));

    // Re-entry during backoff is skipped without rewriting state.
    let before = std::fs::read(native_update_path(&root, true)).unwrap();
    super::run_period_after_daily(&state, 17).await;
    assert_eq!(std::fs::read(native_update_path(&root, true)).unwrap(), before);

    // Expiry (modeled by an elapsed due timestamp) resumes and clears Busy.
    let mut due = period_update_state(&root);
    due.daily_family_busy_next_retry_at = Some(retry_rfc3339(Utc::now().timestamp() - 1));
    save_update_state(&root, &due);
    assert!(period_resume_due(&root, Utc::now().timestamp()));
    super::run_period_after_daily(&state, 17).await;
    let resumed = period_update_state(&root);
    assert!(!resumed.resume_pending);
    assert!(resumed.execution_settled);
    assert_eq!(resumed.daily_family_busy_retry_count, 0);
    assert!(resumed.daily_family_busy_since.is_empty());
    assert!(resumed.daily_family_busy_next_retry_at.is_none());

    // 24h exhaustion fails closed in the period checkpoint; D still advances.
    let dir2 = crate::test_temp::TestTempDir::new("bt138-period-busy-24h");
    let root2 = dir2.as_str().to_owned();
    let _owner2 = crate::series_ledger_store::test_owner(&root2);
    let (legs, minute_start, denominator, target, row_date) =
        bt138_daily_fixture(&root2);
    let mut daily = bt138_daily_state(&root2, &legs, minute_start, &target);
    daily.denominator = Some(denominator);
    save_update_state(&root2, &daily);
    let mut old = bt138_empty_period_state(&root2, "bt138-busy-24h");
    old.daily_family_busy_retry_count = 1;
    old.daily_family_busy_since =
        retry_rfc3339(Utc::now().timestamp() - DAILY_FAMILY_BUSY_MAX_CONSECUTIVE_SECS - 1);
    old.daily_family_busy_next_retry_at =
        Some(retry_rfc3339(Utc::now().timestamp() - 1));
    save_update_state(&root2, &old);
    let requests = Arc::new(Mutex::new(Vec::new()));
    let (url, server) = serve_d_rows(row_date, requests.clone()).await;
    let mut state2 = bt138_engine(&root2);
    Arc::get_mut(&mut state2).unwrap().ls_auth =
        Some(crate::ls_rest::LsAuth::test_fixture_at(&url));
    let parser = hold_parser_for(&root2, 1000);
    tokio::time::timeout(
        std::time::Duration::from_secs(20),
        run_daily_update(state2.clone(), 17, Utc::now()),
    )
    .await
    .expect("daily update finishes during exhausted period");
    let _ = parser.join();
    let exhausted = period_update_state(&root2);
    assert!(
        exhausted
            .stopped_because
            .starts_with("daily_family_busy_exhausted:"),
        "{}",
        exhausted.stopped_because
    );
    assert!(!exhausted.resume_pending);
    assert!(!exhausted.running);
    assert!(exhausted.daily_family_busy_next_retry_at.is_none());
    assert!(!period_resume_due(&root2, Utc::now().timestamp()));
    let mut daily_after = current_update_state(&root2);
    assert_eq!(
        daily_after.journal.settled.get(&incremental::key(&legs[0])),
        Some(&true),
        "exhausted period must not block the D lane: {}",
        daily_after.stopped_because
    );
    assert!(daily_after.next_leg >= minute_start);
    assert!(requests.lock().unwrap().iter().any(|s| s == "AAA"));
    daily_after.daily_retries.clear();
    save_update_state(&root2, &daily_after);
    let starts = crate::backfill_util::test_watch_worker_starts(&root2);
    let _ = daily_retry_tick(state2, 17, true, Utc::now());
    assert!(starts.snapshot().get("us_update").is_none());
    assert!(starts.snapshot().get("us_daily_retry").is_none());
    assert!(!update_is_running());
    wait_update_idle().await;
    DAILY_UPDATE_PENDING.store(false, Ordering::SeqCst);
    server.abort();
    let _ = server.await;
}

#[tokio::test]
async fn bt138_us_period_resume_respects_pause_and_shutdown_gates() {
    let _serial = crate::test_update_gate::us().await;
    let _progress = progress_test_guard();
    let dir = crate::test_temp::TestTempDir::new("bt138-period-paused");
    let root = dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    save_update_state(&root, &bt138_empty_period_state(&root, "bt138-paused"));
    save_update_state(
        &root,
        &UsUpdateState {
            stopped_because: "boundary_not_due".into(),
            ..Default::default()
        },
    );
    let state = bt138_engine(&root);
    let before = std::fs::read(native_update_path(&root, true)).unwrap();
    shutdown_gate::control(&root, "drain").unwrap();
    assert!(!period_resume_due(&root, Utc::now().timestamp()));
    super::run_period_after_daily(&state, 17).await;
    assert_eq!(std::fs::read(native_update_path(&root, true)).unwrap(), before);
    shutdown_gate::control(&root, "resume").unwrap();
    assert!(period_resume_due(&root, Utc::now().timestamp()));
    shutdown_gate::begin_shutdown(&root);
    assert!(!period_resume_due(&root, Utc::now().timestamp()));
    super::run_period_after_daily(&state, 17).await;
    assert_eq!(std::fs::read(native_update_path(&root, true)).unwrap(), before);
}

#[tokio::test]
async fn bt138_run_period_after_daily_resumes_period_lane_pending_and_window_exceeded_d_complete(
) {
    let _serial = crate::test_update_gate::us().await;
    let _progress = progress_test_guard();
    let dir = crate::test_temp::TestTempDir::new("bt138-period-after-daily");
    let root = dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    crate::collection_targets::test_admit(&root, &[], &["AAA"]);
    let plan = target_plan(vec![bt138_us_symbol("AAA")]);
    let now = Utc::now();
    let target = full_session_settled_date(now.timestamp());
    let date = NaiveDate::parse_from_str(&target, "%Y-%m-%d").unwrap();
    let mut daily_legs = build_update_legs_for_periods(
        &plan,
        date,
        &plan.hot,
        &["1m".into()],
        now.timestamp(),
    );
    daily_legs.retain(|leg| leg.symbol.symbol == "AAA" && matches!(leg.period.as_str(), "D" | "1m"));
    daily_legs.sort_by_key(|leg| leg.period != "D");
    assert_eq!(daily_legs.len(), 2);
    let minute_start = daily_legs.iter().position(|leg| leg.period == "1m").unwrap();
    let denominator = crate::candle_due::Denominator {
        coordinates_count: daily_legs.len(),
        coordinates_hash: crate::calendar_contract::hash(
            &serde_json::to_vec(&daily_legs).unwrap(),
        ),
        ..Default::default()
    };
    let frozen = crate::candle_due::freeze_work(&root, &(&plan, &daily_legs)).unwrap();
    let state = bt138_engine(&root);

    let daily_state = |stopped: &str, settled: bool, next_leg: usize| UsUpdateState {
        campaign_id: "bt138-after-daily".into(),
        target_date: target.clone(),
        running: true,
        resume_pending: true,
        execution_settled: settled,
        regular_zero_scope_checked: true,
        frozen_work_ref: frozen.clone(),
        denominator: Some(denominator.clone()),
        next_leg,
        legs_total: daily_legs.len(),
        stopped_because: stopped.into(),
        ..Default::default()
    };

    // period_lane_pending allows the period resume even though daily is not settled.
    save_update_state(&root, &daily_state("period_lane_pending", false, 0));
    save_update_state(&root, &bt138_empty_period_state(&root, "bt138-lane"));
    super::run_period_after_daily(&state, 17).await;
    let resumed = period_update_state(&root);
    assert!(!resumed.resume_pending);
    assert!(resumed.execution_settled);

    // partial_failures with D incomplete must not resume the period lane.
    save_update_state(&root, &daily_state("partial_failures", false, 0));
    save_update_state(&root, &bt138_empty_period_state(&root, "bt138-partial"));
    let before = std::fs::read(native_update_path(&root, true)).unwrap();
    super::run_period_after_daily(&state, 17).await;
    assert_eq!(std::fs::read(native_update_path(&root, true)).unwrap(), before);
    assert!(period_update_state(&root).resume_pending);

    // window_exceeded resumes only after the D lane is complete.
    save_update_state(&root, &daily_state("window_exceeded", false, 0));
    save_update_state(&root, &bt138_empty_period_state(&root, "bt138-window-pending"));
    let before_window = std::fs::read(native_update_path(&root, true)).unwrap();
    super::run_period_after_daily(&state, 17).await;
    assert_eq!(
        std::fs::read(native_update_path(&root, true)).unwrap(),
        before_window
    );
    save_update_state(&root, &daily_state("window_exceeded", false, minute_start));
    save_update_state(&root, &bt138_empty_period_state(&root, "bt138-window-ready"));
    super::run_period_after_daily(&state, 17).await;
    let window_resumed = period_update_state(&root);
    assert!(!window_resumed.resume_pending);
    assert!(window_resumed.execution_settled);
}

fn bt_ui_12_time(value: &str) -> chrono::DateTime<Utc> {
    chrono::DateTime::parse_from_rfc3339(value)
        .unwrap()
        .with_timezone(&Utc)
}

fn bt_ui_12_empty_resume_state(
    root: &str,
    campaign: &str,
    period_only: bool,
    started_at: String,
    frozen_at: String,
) -> UsUpdateState {
    let plan = target_plan(Vec::new());
    let legs: Vec<UpdateLeg> = Vec::new();
    let mut st = UsUpdateState {
        campaign_id: campaign.into(),
        target_date: full_session_settled_date(Utc::now().timestamp()),
        period_only,
        running: true,
        resume_pending: true,
        regular_zero_scope_checked: true,
        frozen_work_ref: crate::candle_due::freeze_work(root, &(&plan, &legs)).unwrap(),
        denominator: Some(crate::candle_due::Denominator {
            frozen_at,
            coordinates_count: legs.len(),
            coordinates_hash: crate::calendar_contract::hash(
                &serde_json::to_vec(&legs).unwrap(),
            ),
            ..Default::default()
        }),
        started_at_et: et_wall_clock(bt_ui_12_time(&started_at).timestamp()),
        started_at: started_at.clone(),
        updated_at: started_at,
        ..Default::default()
    };
    st.journal.campaign = st.campaign_id.clone();
    st
}

fn bt_ui_12_assert_updated_recently(updated_at: &str, run_started: chrono::DateTime<Utc>, old: &str) {
    let updated = bt_ui_12_time(updated_at);
    assert_ne!(updated_at, old, "updated_at must not stay at the old campaign start");
    assert!(
        updated >= run_started - chrono::Duration::seconds(1)
            && updated <= Utc::now() + chrono::Duration::seconds(1),
        "updated_at must be this invocation's time: {updated_at}"
    );
}

#[tokio::test]
async fn d573_d_lane_slice_yields_to_due_daily_retry_then_update_alternates() {
    let _serial = crate::test_update_gate::us().await;
    DAILY_UPDATE_PENDING.store(false, Ordering::SeqCst);
    let dir = crate::test_temp::TestTempDir::new("d573-d-lane-yield");
    let root = dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    crate::collection_targets::test_admit(&root, &[], &["AAA"]);
    let now = Utc::now();
    let target = full_session_settled_date(now.timestamp());
    let retry_date = daily_storage_settled_date(now.timestamp());
    let row_date = retry_date.replace('-', "");
    let date = NaiveDate::parse_from_str(&target, "%Y-%m-%d").unwrap();
    let plan = target_plan(vec![us_symbol("AAA")]);
    let mut legs = build_update_legs_for_periods(
        &plan,
        date,
        &plan.hot,
        &["1m".into()],
        now.timestamp(),
    );
    legs.retain(|leg| leg.symbol.symbol == "AAA" && matches!(leg.period.as_str(), "D" | "1m"));
    legs.sort_by_key(|leg| leg.period != "D");
    let minute_start = legs
        .iter()
        .position(|leg| leg.period == "1m")
        .expect("minute leg");
    assert!(minute_start > 0);
    let mut st = UsUpdateState {
        campaign_id: "d573-d-lane".into(),
        target_date: target.clone(),
        running: true,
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
        daily_retries: vec![UsDailyRetry {
            symbol: "AAA".into(),
            exchcd: "82".into(),
            exchange: "NAS".into(),
            trading_date: retry_date.clone(),
            retry_at: "2000-01-01T00:00:00Z".into(),
            ..Default::default()
        }],
        ..Default::default()
    };
    st.journal.campaign = st.campaign_id.clone();
    let minute_id = incremental::key(&legs[minute_start]);
    st.journal.settled.insert(minute_id, true);
    save_update_state(&root, &st);
    let period_plan = target_plan(Vec::new());
    let period_legs: Vec<UpdateLeg> = Vec::new();
    let period_state = UsUpdateState {
        period_only: true,
        campaign_id: "d573-d-lane-period".into(),
        target_date: target,
        resume_pending: true,
        stopped_because: "daily_family_busy_exhausted".into(),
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
    };
    save_update_state(&root, &period_state);

    let requests = Arc::new(Mutex::new(Vec::new()));
    let (url, server) = serve_d_rows(row_date.clone(), requests.clone()).await;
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
    struct LaneSliceGuard(std::path::PathBuf);
    impl Drop for LaneSliceGuard {
        fn drop(&mut self) {
            D_LANE_SLICE_OVERRIDES.lock().unwrap().remove(&self.0);
        }
    }
    let canonical_root = crate::candle_store::collection_gate::canonical_root_path(&root);
    D_LANE_SLICE_OVERRIDES.lock().unwrap().insert(canonical_root.clone(), 0);
    let slice_guard = LaneSliceGuard(canonical_root);

    let starts = crate::backfill_util::test_watch_worker_starts(&root);
    tokio::time::timeout(
        std::time::Duration::from_secs(20),
        run_daily_update(state.clone(), 20, now),
    )
    .await
    .expect("run_daily_update yields at the D slice boundary");
    let after = checked_update_state(&root, false).unwrap();
    assert_eq!(after.stopped_because, "window_exceeded");
    assert!(!after.running);
    assert!(after.resume_pending);
    assert!(DAILY_UPDATE_PENDING.load(Ordering::SeqCst));
    assert!(requests.lock().unwrap().is_empty(), "D slice made no provider call");

    // First tick runs the due daily retry and promotes the settled observed row.
    assert!(daily_retry_tick(state.clone(), 20, true, now));
    wait_update_idle().await;
    assert_eq!(starts.snapshot().get("us_daily_retry"), Some(&1));
    let after_retry = checked_update_state(&root, false).unwrap();
    assert!(
        after_retry.daily_retries.is_empty(),
        "promoted retry must be removed: {:?}",
        after_retry.daily_retries
    );
    assert!(
        coverage(&root, "D", "AAA")
            .is_some_and(|(_, to)| to >= row_date),
        "settled observed row must be stored: {:?}",
        coverage(&root, "D", "AAA")
    );

    // Next tick fairly hands the gate back to the pending daily update.
    drop(slice_guard);
    assert!(daily_retry_tick(state.clone(), 20, true, Utc::now()));
    wait_update_idle().await;
    assert_eq!(starts.snapshot().get("us_update"), Some(&1));
    assert_eq!(starts.snapshot().get("us_daily_retry"), Some(&1));
    server.abort();
    let _ = server.await;
}

#[tokio::test]
async fn bt_ui_12_us_period_and_daily_resume_preserve_campaign_started_at() {
    let _serial = crate::test_update_gate::us().await;
    let _progress = progress_test_guard();
    DAILY_UPDATE_PENDING.store(false, Ordering::SeqCst);
    let now = Utc::now();
    let frozen = now - chrono::Duration::days(8);
    let slice = now - chrono::Duration::seconds(30);

    // us_period: a resumed slice keeps the original campaign start, and an old
    // overwritten checkpoint recovers it from denominator.frozen_at.
    for (tag, started_at, expected_start) in [
        (
            "bt-ui-12-period-preserve",
            frozen.to_rfc3339(),
            frozen,
        ),
        ("bt-ui-12-period-recover", slice.to_rfc3339(), frozen),
    ] {
        let dir = crate::test_temp::TestTempDir::new(tag);
        let root = dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        save_update_state(
            &root,
            &UsUpdateState {
                stopped_because: "boundary_not_due".into(),
                ..Default::default()
            },
        );
        let state = bt_ui_12_empty_resume_state(
            &root,
            tag,
            true,
            started_at.clone(),
            frozen.to_rfc3339(),
        );
        save_update_state(&root, &state);
        let run_started = Utc::now();
        let engine = bt138_engine(&root);
        period_completion::run_campaign(&engine, 17)
            .await
            .unwrap();
        let after = period_update_state(&root);
        assert_eq!(
            bt_ui_12_time(&after.started_at),
            expected_start,
            "{tag}: started_at must stay the campaign start"
        );
        assert_eq!(
            after.started_at_et,
            et_wall_clock(expected_start.timestamp()),
            "{tag}: started_at_et must follow the campaign start"
        );
        bt_ui_12_assert_updated_recently(&after.updated_at, run_started, &started_at);
        assert!(!after.resume_pending, "{tag}: {}", after.stopped_because);
    }

    // us_daily: the same contract, and updated_at must use this invocation's
    // time rather than the preserved started_at.
    for (tag, started_at, expected_start) in [
        ("bt-ui-12-daily-preserve", frozen.to_rfc3339(), frozen),
        ("bt-ui-12-daily-recover", slice.to_rfc3339(), frozen),
    ] {
        let dir = crate::test_temp::TestTempDir::new(tag);
        let root = dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        let state = bt_ui_12_empty_resume_state(
            &root,
            tag,
            false,
            started_at.clone(),
            frozen.to_rfc3339(),
        );
        save_update_state(&root, &state);
        let run_started = Utc::now();
        let engine = bt138_engine(&root);
        tokio::time::timeout(
            std::time::Duration::from_secs(20),
            run_daily_update(engine, 17, run_started),
        )
        .await
        .expect("daily resume finishes");
        let after = current_update_state(&root);
        assert_eq!(
            bt_ui_12_time(&after.started_at),
            expected_start,
            "{tag}: started_at must stay the campaign start"
        );
        let expected_et = et_wall_clock(expected_start.timestamp());
        assert_eq!(after.started_at_et, expected_et, "{tag}");
        bt_ui_12_assert_updated_recently(&after.updated_at, run_started, &started_at);
    }
    DAILY_UPDATE_PENDING.store(false, Ordering::SeqCst);
}

#[tokio::test]
async fn d579_d_lane_yields_without_minute_work_and_retry_budget_exhaustion_marks_yielded_turn() {
    let _serial = crate::test_update_gate::us().await;
    DAILY_UPDATE_PENDING.store(false, Ordering::SeqCst);
    let dir = crate::test_temp::TestTempDir::new("d579-d-lane-no-min");
    let root = dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    crate::collection_targets::test_admit(&root, &[], &["AAA", "BBB"]);
    let now = Utc::now();
    let target = full_session_settled_date(now.timestamp());
    let retry_date = daily_storage_settled_date(now.timestamp());
    let row_date = retry_date.replace('-', "");
    let date = NaiveDate::parse_from_str(&target, "%Y-%m-%d").unwrap();
    let plan = target_plan(vec![us_symbol("AAA")]);
    // No minute legs at all -> has_minute_work == false.
    let mut legs = build_update_legs_for_periods(
        &plan,
        date,
        &plan.hot,
        &[],
        now.timestamp(),
    );
    legs.retain(|leg| leg.symbol.symbol == "AAA" && leg.period == "D");
    assert_eq!(legs.len(), 1);
    let mut st = UsUpdateState {
        campaign_id: "d579-d-only".into(),
        target_date: target.clone(),
        running: true,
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
        daily_retries: vec![
            UsDailyRetry {
                symbol: "AAA".into(),
                exchcd: "82".into(),
                exchange: "NAS".into(),
                trading_date: retry_date.clone(),
                retry_at: "2000-01-01T00:00:00Z".into(),
                ..Default::default()
            },
            UsDailyRetry {
                symbol: "BBB".into(),
                exchcd: "82".into(),
                exchange: "NAS".into(),
                trading_date: retry_date.clone(),
                retry_at: "2000-01-01T00:00:00Z".into(),
                ..Default::default()
            },
        ],
        ..Default::default()
    };
    st.journal.campaign = st.campaign_id.clone();
    save_update_state(&root, &st);

    let requests = Arc::new(Mutex::new(Vec::new()));
    let (url, server) = serve_d_rows(row_date.clone(), requests.clone()).await;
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
    struct LaneSliceGuard(std::path::PathBuf);
    impl Drop for LaneSliceGuard {
        fn drop(&mut self) {
            D_LANE_SLICE_OVERRIDES.lock().unwrap().remove(&self.0);
        }
    }
    let canonical_root = crate::candle_store::collection_gate::canonical_root_path(&root);
    D_LANE_SLICE_OVERRIDES.lock().unwrap().insert(canonical_root.clone(), 0);
    let _slice_guard = LaneSliceGuard(canonical_root);

    // Defect A: D-only campaign (no minute work) still yields at slice boundary.
    tokio::time::timeout(
        std::time::Duration::from_secs(20),
        run_daily_update(state.clone(), 20, now),
    )
    .await
    .expect("D-only update yields at slice boundary");
    let after = checked_update_state(&root, false).unwrap();
    assert_eq!(after.stopped_because, "window_exceeded");
    assert!(after.resume_pending);
    assert!(DAILY_UPDATE_PENDING.load(Ordering::SeqCst));
    assert!(requests.lock().unwrap().is_empty(), "D-only slice yielded before provider call");

    // Defect B: run_due_daily_retries with max_calls=1 exhausts budget while BBB remains pending
    // and must mark_yielded_turn so the next tick alternates back to us_update.
    let starts = crate::backfill_util::test_watch_worker_starts(&root);
    assert!(daily_retry_tick(state.clone(), 1, true, now));
    wait_update_idle().await;
    assert_eq!(starts.snapshot().get("us_daily_retry"), Some(&1));
    let after_retry = checked_update_state(&root, false).unwrap();
    assert_eq!(
        after_retry.daily_retries.len(),
        1,
        "one retry must remain pending after max_calls=1 budget exhaustion"
    );
    assert!(daily_retry_tick(state.clone(), 20, true, Utc::now()));
    wait_update_idle().await;
    assert_eq!(
        starts.snapshot().get("us_update"),
        Some(&1),
        "next tick must alternate to us_update after budget-exhausted daily retry yielded turn"
    );
    server.abort();
    let _ = server.await;
    DAILY_UPDATE_PENDING.store(false, Ordering::SeqCst);
}
