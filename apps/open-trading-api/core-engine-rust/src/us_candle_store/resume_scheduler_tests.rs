//! Offline daily admission regressions sharing the process-wide US update gate.
use super::*;
use std::collections::BTreeSet;

struct Fixture {
    state: Arc<EngineState>,
    _owner: Arc<crate::series_ledger_store::StoreHandle>,
    _root: crate::test_temp::TestTempDir,
    before: UsUpdateState,
}
impl Fixture {
    fn new(interrupted: bool) -> Self {
        DAILY_UPDATE_PENDING.store(false, Ordering::SeqCst);
        let root_dir = crate::test_temp::TestTempDir::new("p8-us-resume");
        let root = root_dir.as_str().to_owned();
        let owner = crate::series_ledger_store::test_owner(&root);
        let symbol = UsSymbol {
            security_key: None,
            symbol: "AAPL".into(),
            exchcd: "82".into(),
            exchange: "NAS".into(),
            active: true,
            source: vec!["fixture".into()],
            extra: BTreeMap::new(),
        };
        let plan = target_plan(vec![symbol]);
        let mut boundary = crate::candle_due::BoundaryPlan::load(
            &root,
            "regular",
            "regular",
            NaiveDate::from_ymd_opt(2026, 10, 16).unwrap(),
            at(6),
        );
        boundary.decisions.retain(|tf, _| tf == "D");
        let mut legs = build_requested_update_legs(&plan, NaiveDate::from_ymd_opt(2026, 10, 16).unwrap(), &[]);
        legs.retain(|leg| leg.period == "D");
        assert_eq!(legs.len(), 1);
        let mut before = UsUpdateState {
            campaign_id: "p8-frozen".into(),
            target_date: "2026-10-16".into(),
            running: interrupted,
            resume_pending: interrupted,
            execution_settled: !interrupted,
            coverage_complete: !interrupted,
            stopped_because: if interrupted { "" } else { "finished" }.into(),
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
            next_leg: 1,
            done: 1,
            legs_total: 1,
            legs_attempted: 1,
            budget_max: 17,
            ..Default::default()
        };
        // Crash after the last durable completion, before the campaign settles.
        // Resuming must keep that proof and its consumed physical attempt budget.
        let mut item = incremental::fresh(&before, &legs[0]);
        item.state.ls_attempts = 2;
        item.state.coverage_state = crate::candle_store::UpdateCoverageState::CompleteLs;
        item.state.execution_state = crate::candle_store::UpdateExecutionState::Settled;
        item.state.was_isolated = true;
        let id = incremental::key(&item.leg);
        before.isolated.insert(id.clone(), item);
        before.journal.campaign = before.campaign_id.clone();
        before.journal.settled.insert(id, true);
        save_update_state(&root, &before);
        // Period execution is outside these daily admission fixtures.
        std::fs::write(native_update_path(&root, true), b"invalid-period-fixture").unwrap();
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
            data_root: root,
            gateway_internal_url: "http://127.0.0.1:1".into(),
            backtest_jobs: crate::backtester::JobStore::new(),
        });
        Self {
            state,
            _owner: owner,
            _root: root_dir,
            before,
        }
    }
    fn bytes(&self) -> Vec<u8> {
        std::fs::read(update_state_path(&self.state.data_root)).unwrap()
    }
    fn assert_preserved(&self) {
        let after = checked_update_state(&self.state.data_root, false).unwrap();
        assert_eq!(after.campaign_id, self.before.campaign_id);
        assert_eq!(after.frozen_work_ref, self.before.frozen_work_ref);
        assert_eq!(
            serde_json::to_value(&after.denominator).unwrap(),
            serde_json::to_value(&self.before.denominator).unwrap()
        );
        assert_eq!(after.done, 1);
        assert_eq!(after.next_leg, 1);
        assert_eq!(after.journal.settled, self.before.journal.settled);
        assert_eq!(
            serde_json::to_value(&after.isolated).unwrap(),
            serde_json::to_value(&self.before.isolated).unwrap()
        );
        assert!(after.execution_settled);
        assert!(!after.running);
        assert!(!DAILY_UPDATE_PENDING.load(Ordering::SeqCst));
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        DAILY_UPDATE_PENDING.store(false, Ordering::SeqCst);
        let _ = std::fs::remove_dir_all(&self.state.data_root);
    }
}
fn at(hour: u32) -> chrono::DateTime<Utc> {
    use chrono::TimeZone;
    chrono_tz::Asia::Seoul
        .with_ymd_and_hms(2026, 10, 18, hour, 0, 0)
        .unwrap()
        .with_timezone(&Utc)
}

#[tokio::test]
async fn requested_daily_run_freezes_date_and_minute_legs_without_due_calendar() {
    let _serial = crate::test_update_gate::us().await;
    let f = Fixture::new(false);
    let root = &f.state.data_root;
    crate::collection_targets::test_admit(root, &[], &["AAPL"]);
    // This admission test needs a real readable listing snapshot, unlike the
    // resume-only fixture whose frozen denominator needs no listing read.
    let listing = Path::new(root).join("candle-ingestion/series-date-ledger.json");
    std::fs::create_dir_all(listing.parent().unwrap()).unwrap();
    std::fs::write(&listing, serde_json::json!({"series":[{
        "asset":"equity", "market":"us", "venue":"regular", "symbol":"AAPL", "timeframe":"D",
        "eligibility":{"listing_start_date":"20260101", "listing_start_proof":"fixture",
            "eligibility_start_date":"20260101", "eligibility_start_proof":"fixture",
            "listing_end_date":null, "listing_end_proof":"",
            "eligibility_end_date":null, "eligibility_end_proof":""}
    }]}).to_string()).unwrap();
    std::fs::remove_file(update_state_path(root)).unwrap();
    std::fs::remove_file(Path::new(root).join("shared/market-calendar/market-ledger.json")).unwrap();
    // Only admission/assembly is under test. The loopback transport has no broker.
    let _ = tokio::time::timeout(std::time::Duration::from_secs(2),
        run_daily_update(f.state.clone(), 1, at(6))).await;
    let st = checked_update_state(root, false).unwrap();
    assert!(!st.frozen_work_ref.is_empty(), "assembly did not run: {st:#?}");
    let (_, legs): (UpdatePlan, Vec<UpdateLeg>) =
        crate::candle_due::thaw_work(root, &st.frozen_work_ref).unwrap();
    assert!(st.boundary_plan.wait_calendar());
    assert!(!st.boundary_plan.due("D"));
    assert!(!legs.is_empty());
    // 주말 런(2026-10-17(토) 17:00 ET) 의 분봉 목표일은 방금 닫힌 금요일이지만,
    // D 저장 확정은 다음 평일 09:30 ET 이므로 D 레그는 목요일을 대상으로 한다.
    for leg in &legs {
        let expected = if leg.period == "D" { "2026-10-15" } else { "2026-10-16" };
        assert_eq!(leg.target_date, expected, "{} {}", leg.symbol.symbol, leg.period);
        assert_eq!(leg.bucket_id, expected, "{} {}", leg.symbol.symbol, leg.period);
    }
    assert_eq!(legs.iter().map(|leg| leg.period.clone()).collect::<BTreeSet<_>>(),
        update_periods().into_iter().filter(|tf| !matches!(tf.as_str(), "W" | "M" | "Y"))
            .collect::<BTreeSet<_>>());
    assert_eq!(st.denominator.unwrap().coordinates_count, legs.len());
}
async fn finished() {
    tokio::time::timeout(std::time::Duration::from_secs(10), async {
        while update_is_running() {
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("daily task releases shared gate");
}

#[tokio::test]
async fn boot_retry_preemption_then_daily_resumes_without_duplicate_or_lost_proof() {
    let _serial = crate::test_update_gate::us().await;
    let f = Fixture::new(true);
    let original = f.bytes();
    // Use the real immediate retry task and shared gate. Its empty retry queue
    // completes without transport, leaving the interrupted main daily untouched.
    assert!(spawn_due_daily_retries(f.state.clone(), 17));
    assert!(!spawn_update_with_trigger_at(
        f.state.clone(),
        17,
        "restart_daily",
        at(6)
    ));
    assert!(DAILY_UPDATE_PENDING.load(Ordering::SeqCst));
    await_retry(&f, &original).await;
    assert!(spawn_pending_daily_update(f.state.clone(), 999, at(6)));
    assert!(
        !spawn_pending_daily_update(f.state.clone(), 999, at(6)),
        "no concurrent daily"
    );
    finished().await;
    f.assert_preserved();
    assert_eq!(current_update_state(&f.state.data_root).budget_max, 17);
    assert!(
        !spawn_pending_daily_update(f.state.clone(), 999, at(6)),
        "request consumed once"
    );
}
async fn await_retry(f: &Fixture, original: &[u8]) {
    finished().await;
    assert_eq!(f.bytes(), original);
}

#[tokio::test]
async fn scheduled_fire_waits_for_maintenance_then_resumes() {
    let _serial = crate::test_update_gate::us().await;
    let f = Fixture::new(false);
    let original = f.bytes();
    let maintenance =
        crate::candle_store::collection_gate::maintenance(&f.state.data_root).unwrap();
    assert!(spawn_update_with_trigger_at(
        f.state.clone(),
        17,
        "scheduled_et",
        at(6)
    ));
    finished().await;
    assert_eq!(
        f.bytes(),
        original,
        "admission failure cannot rewrite checkpoint"
    );
    assert!(DAILY_UPDATE_PENDING.load(Ordering::SeqCst));
    drop(maintenance);
    assert!(spawn_pending_daily_update(f.state.clone(), 17, at(6)));
    finished().await;
    f.assert_preserved();
    assert_eq!(
        current_update_state(&f.state.data_root).stopped_because,
        "target_already_complete"
    );
    assert!(!spawn_pending_daily_update(f.state.clone(), 17, at(6)));
}

/// NB1(PLAN-v0.3 §3.3): 미장 자동 수집에 KST 창 제한이 없다 — 기동 재개 요청은 몇 시든
/// 바로 돌고 한 번만 소비된다.
#[tokio::test]
async fn pending_daily_resumes_at_any_kst_hour() {
    let _serial = crate::test_update_gate::us().await;
    let f = Fixture::new(true);
    assert!(spawn_update_with_trigger_at(
        f.state.clone(),
        17,
        "restart_daily",
        at(9)
    ));
    finished().await;
    f.assert_preserved();
    assert!(
        !spawn_pending_daily_update(f.state.clone(), 17, at(13)),
        "request consumed once"
    );
}

/// 재개 요청이 같은 틱의 D 재시도보다 먼저다. 요청을 소비하면 스케줄 OFF 루프는 끝난다.
#[tokio::test]
async fn pending_daily_precedes_due_retry_and_off_stops_after_resume() {
    let _serial = crate::test_update_gate::us().await;
    let mut f = Fixture::new(true);
    f.before.daily_retries.push(UsDailyRetry {
        symbol: "AAPL".into(),
        exchcd: "82".into(),
        exchange: "NAS".into(),
        trading_date: "2026-10-16".into(),
        retry_at: "2000-01-01T00:00:00Z".into(),
        ..Default::default()
    });
    save_update_state(&f.state.data_root, &f.before);
    DAILY_UPDATE_PENDING.store(true, Ordering::SeqCst);
    let starts = crate::backfill_util::test_watch_worker_starts(&f.state.data_root);
    assert!(daily_retry_tick(f.state.clone(), 17, false, at(9)));
    finished().await;
    assert_eq!(starts.snapshot().get("us_update"), Some(&1));
    assert!(!starts.snapshot().contains_key("us_daily_retry"));
    f.assert_preserved();
    assert!(!daily_retry_tick(f.state.clone(), 17, false, at(9)));
    // 스케줄 ON 이면 대기 요청이 없을 때 같은 틱이 D 재시도를 시작한다. 정비 잠금이
    // 공급자 호출 없이 쓰기 입장에서 멈춘다.
    let maintenance =
        crate::candle_store::collection_gate::maintenance(&f.state.data_root).unwrap();
    assert!(daily_retry_tick(f.state.clone(), 17, true, at(9)));
    finished().await;
    assert_eq!(starts.snapshot().get("us_daily_retry"), Some(&1));
    drop(maintenance);
}

#[tokio::test]
async fn paused_tick_reads_no_state_and_starts_no_worker() {
    let _serial = crate::test_update_gate::us().await;
    let mut f = Fixture::new(false);
    f.before.daily_retries.push(UsDailyRetry {
        symbol: "AAPL".into(),
        exchcd: "82".into(),
        exchange: "NAS".into(),
        trading_date: "2026-10-16".into(),
        retry_at: "2000-01-01T00:00:00Z".into(),
        ..Default::default()
    });
    f.before.running = true;
    f.before.resume_pending = true;
    save_update_state(&f.state.data_root, &f.before);
    let mut period = f.before.clone();
    period.period_only = true;
    period.resume_pending = true;
    save_update_state(&f.state.data_root, &period);
    DAILY_UPDATE_PENDING.store(true, Ordering::SeqCst);
    shutdown_gate::control(&f.state.data_root, "drain").unwrap();
    let parses = daily_tick_parse_count(&f.state.data_root);
    let starts = crate::backfill_util::test_watch_worker_starts(&f.state.data_root);
    assert!(daily_retry_tick(f.state.clone(), 17, true, at(9)));
    assert_eq!(daily_tick_parse_count(&f.state.data_root), parses);
    assert!(starts.snapshot().is_empty());
    assert!(DAILY_UPDATE_PENDING.load(Ordering::SeqCst));
    shutdown_gate::control(&f.state.data_root, "resume").unwrap();
    DAILY_UPDATE_PENDING.store(false, Ordering::SeqCst);
}

#[tokio::test]
async fn unchanged_update_state_skips_the_large_reparse() {
    let _serial = crate::test_update_gate::us().await;
    let f = Fixture::new(false);
    let period = UsUpdateState {
        period_only: true,
        ..Default::default()
    };
    save_update_state(&f.state.data_root, &period);
    DAILY_UPDATE_PENDING.store(false, Ordering::SeqCst);
    let parses = daily_tick_parse_count(&f.state.data_root);
    assert!(daily_retry_tick(f.state.clone(), 17, true, at(9)));
    assert_eq!(daily_tick_parse_count(&f.state.data_root), parses + 2); // current + period
    assert!(daily_retry_tick(f.state.clone(), 17, true, at(9)));
    assert_eq!(
        daily_tick_parse_count(&f.state.data_root),
        parses + 2,
        "unchanged tick must use the cached summary"
    );
    let mut changed = f.before.clone();
    changed.daily_retries.push(UsDailyRetry {
        symbol: "AAPL".into(),
        exchcd: "82".into(),
        exchange: "NAS".into(),
        trading_date: "2026-10-16".into(),
        retry_at: "2000-01-01T00:00:00Z".into(),
        ..Default::default()
    });
    save_update_state(&f.state.data_root, &changed);
    let starts = crate::backfill_util::test_watch_worker_starts(&f.state.data_root);
    assert!(daily_retry_tick(f.state.clone(), 17, true, at(9)));
    finished().await;
    assert_eq!(daily_tick_parse_count(&f.state.data_root), parses + 3);
    assert_eq!(starts.snapshot().get("us_daily_retry"), Some(&1));
}


fn legacy_csv_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            legacy_csv_files(&path, out);
        } else if path.extension().is_some_and(|ext| ext == "csv") {
            out.push(path);
        }
    }
}

/// BT #15: a list→all switch while collectors are drained records the newly
/// admitted symbol durably but sends nothing; after a restart (volatile flag
/// gone) resume + the reseed tick entry reach the first real US collection leg.
#[tokio::test]
async fn bt15_target_mode_switch_while_paused_resumes_into_first_us_leg() {
    use crate::collection_targets::{self as targets, Market, Mode};
    let _progress = crate::us_candle_store::progress_test_guard();
    let _serial = crate::test_update_gate::us().await;
    let root_dir = crate::test_temp::TestTempDir::new("bt15-us-mode-switch");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    TARGET_CAMPAIGN_PENDING.store(false, Ordering::SeqCst);
    targets::test_admit(&root, &[], &["AAPL", "MSFT"]);
    // Start from a list-mode doc that already holds AAPL only.
    let policy = targets::path(&root, Market::Us);
    let mut doc: serde_json::Value = serde_json::from_slice(&std::fs::read(&policy).unwrap()).unwrap();
    doc["mode"] = serde_json::json!("list");
    doc["symbols"] = serde_json::json!([{"code":"AAPL","exchange":"NAS","added_at":"2026-10-01T00:00:00Z"}]);
    doc["minute_periods"] = serde_json::json!(["1m"]);
    std::fs::write(&policy, serde_json::to_vec(&doc).unwrap()).unwrap();
    assert_eq!(targets::load(&root, Market::Us).unwrap().mode, Mode::List);

    let requests = Arc::new(std::sync::Mutex::new(Vec::<(String, String)>::new()));
    let seen = requests.clone();
    let app = axum::Router::new()
        .route("/v2/capabilities", axum::routing::get(|| async {
            axum::Json(serde_json::json!({"key_pool":"v1","trs":{"g3204":{"healthy_keys":1,"unique_keys":1}}}))
        }))
        .route("/v2/execute", axum::routing::post(
            move |axum::Json(request): axum::Json<serde_json::Value>| {
                let seen = seen.clone();
                async move {
                    let tr = request["tr"].as_str().unwrap().to_owned();
                    let key = request["body"][format!("{tr}InBlock")]["keysymbol"].as_str().unwrap_or("").to_owned();
                    seen.lock().unwrap().push((tr, key));
                    axum::Json(serde_json::json!({
                        "status":200,"headers":{"tr_cont":"N"},"payload":{"rsp_cd":"00000",
                        "g3203OutBlock1":[],"g3204OutBlock1":[]},
                        "attempts":1,"result":"success","outcome_unknown":false,
                    }))
                }
            }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let state = Arc::new(EngineState {
        candles: crate::candle::CandleStore::new(),
        historical_candles: crate::historical_reader::HistoricalCandleCache::new(),
        http: reqwest::Client::new(),
        ls_auth: Some(crate::ls_rest::LsAuth::test_fixture_at(&url)),
        candle_ingestion: Arc::new(crate::candle_ingestion::CandleIngestionService::open(&root).unwrap()),
        data_root: root.clone(),
        gateway_internal_url: url.clone(),
        backtest_jobs: crate::backtester::JobStore::new(),
    });
    let api = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let api_url = format!("http://{}", api.local_addr().unwrap());
    let router = targets::routes::<()>(state.clone());
    let api_server = tokio::spawn(async move { axum::serve(api, router).await.unwrap() });

    shutdown_gate::control(&root, "drain").unwrap();
    let response = reqwest::Client::new()
        .put(format!("{api_url}/api/collection-targets/us/mode"))
        .json(&serde_json::json!({"mode":"all"}))
        .send().await.unwrap();
    assert_eq!(response.status(), 200);
    let body: serde_json::Value = response.json().await.unwrap();
    assert_eq!(body["changed"], true, "{body}");
    assert_eq!(body["campaign_started"], false, "{body}");
    assert_eq!(targets::reseed_pending(&root, Market::Us).unwrap(),
        BTreeSet::from(["MSFT".to_string()]), "only the newly admitted symbol is recorded");
    assert!(requests.lock().unwrap().is_empty(), "paused switch must not call the provider");

    // Restart boundary: the volatile pending flag is gone; the durable reseed file is not.
    TARGET_CAMPAIGN_PENDING.store(false, Ordering::SeqCst);
    shutdown_gate::control(&root, "resume").unwrap();
    assert!(targets::start_reseed(&state, Market::Us), "durable reseed must start the first US leg");
    tokio::time::timeout(std::time::Duration::from_secs(60), async {
        while RUNNING.load(Ordering::SeqCst) {
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("campaign finishes");
    {
        let seen = requests.lock().unwrap();
        assert!(!seen.is_empty(), "no collection leg reached the provider");
        assert!(seen.iter().any(|(_, key)| key.contains("MSFT")), "MSFT leg missing: {seen:?}");
    }
    assert!(!load_progress(&root).running);
    let mut csv = Vec::new();
    for period in ["D", "W", "M", "Y", "1m"] {
        legacy_csv_files(&Path::new(&root).join("candle-store/us").join(period), &mut csv);
    }
    assert!(csv.is_empty(), "legacy CSV written: {csv:?}");

    shutdown_gate::control(&root, "resume").unwrap();
    TARGET_CAMPAIGN_PENDING.store(false, Ordering::SeqCst);
    api_server.abort();
    let _ = api_server.await;
    server.abort();
    let _ = server.await;
}
