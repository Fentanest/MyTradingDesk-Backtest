//! Offline daily admission regressions. Run with --test-threads=1: the production
//! UPDATE_RUNNING / pending flags deliberately remain process-wide.
use super::*;
static TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

struct Fixture {
    state: Arc<EngineState>,
    _owner: Arc<crate::series_ledger_store::StoreHandle>,
    before: UsUpdateState,
}
impl Fixture {
    fn new(interrupted: bool) -> Self {
        assert!(!update_is_running());
        DAILY_UPDATE_PENDING.store(false, Ordering::SeqCst);
        let root = std::env::temp_dir()
            .join(format!(
                "p8-us-resume-{}-{}",
                std::process::id(),
                crate::candle_wal::tx_id()
            ))
            .to_string_lossy()
            .into_owned();
        let owner = crate::series_ledger_store::test_owner(&root);
        let symbol = UsSymbol {
            symbol: "AAPL".into(),
            exchcd: "82".into(),
            exchange: "NAS".into(),
            active: true,
            source: vec!["fixture".into()],
            extra: BTreeMap::new(),
        };
        let plan = plan_update_universe(&[symbol], "", 1, 1, &[]);
        let mut boundary = crate::candle_due::BoundaryPlan::load(
            &root,
            "regular",
            "regular",
            NaiveDate::from_ymd_opt(2026, 10, 16).unwrap(),
            at(6),
        );
        boundary.decisions.retain(|tf, _| tf == "D");
        let legs = build_update_legs_due(&plan, &boundary, &[]);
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
            fundamentals: crate::fundamentals::FundamentalsStore::new(),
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
    let _serial = TEST_LOCK.lock().unwrap();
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
async fn scheduled_fire_waits_for_maintenance_then_resumes_in_window() {
    let _serial = TEST_LOCK.lock().unwrap();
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

#[tokio::test]
async fn pending_daily_does_not_retry_outside_four_to_nine_kst() {
    let _serial = TEST_LOCK.lock().unwrap();
    let f = Fixture::new(true);
    let original = f.bytes();
    assert!(!spawn_update_with_trigger_at(
        f.state.clone(),
        17,
        "restart_daily",
        at(9)
    ));
    assert!(!spawn_pending_daily_update(f.state.clone(), 17, at(9)));
    assert!(!spawn_pending_daily_update(
        f.state.clone(),
        17,
        at(4) - chrono::Duration::seconds(1)
    ));
    assert!(DAILY_UPDATE_PENDING.load(Ordering::SeqCst));
    assert!(!update_is_running());
    assert_eq!(f.bytes(), original);
    assert!(spawn_pending_daily_update(f.state.clone(), 17, at(4)));
    finished().await;
    f.assert_preserved();
}

#[tokio::test]
async fn outside_window_pending_allows_due_retry_and_off_waits_for_boot_resume() {
    let _serial = TEST_LOCK.lock().unwrap();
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
    // The real retry worker must start; maintenance stops it at writer
    // admission so this scheduling regression needs no provider transport.
    let maintenance =
        crate::candle_store::collection_gate::maintenance(&f.state.data_root).unwrap();

    assert!(daily_retry_tick(f.state.clone(), 17, true, at(9)));
    assert!(update_is_running(), "due retry acquired the shared gate");
    finished().await;
    assert_eq!(starts.snapshot().get("us_daily_retry"), Some(&1));
    assert!(!starts.snapshot().contains_key("us_update"));
    assert_eq!(current_update_state(&f.state.data_root).daily_retries, f.before.daily_retries);
    assert!(DAILY_UPDATE_PENDING.load(Ordering::SeqCst));
    drop(maintenance);

    let original = f.bytes();
    assert!(daily_retry_tick(f.state.clone(), 17, false, at(9)));
    assert!(!update_is_running(), "schedule OFF waits without a retry worker");
    assert_eq!(f.bytes(), original);
    assert_eq!(starts.snapshot().get("us_daily_retry"), Some(&1));
    assert!(daily_retry_tick(f.state.clone(), 17, false, at(4)));
    finished().await;
    f.assert_preserved();
    assert!(!daily_retry_tick(f.state.clone(), 17, false, at(4)));
}
