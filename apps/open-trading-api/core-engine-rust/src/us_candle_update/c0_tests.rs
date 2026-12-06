//! C0 regressions from independent preparation harness SHA
//! efa2c2ff9dc780069a5c212023b7b0efed326cc8a70611f77d205d51fde66d31.
//! The eight original assertions are retained; only fixture paths/lifetime changed.
//! Real freeze/thaw/progress and runners use a credential-free mock executor.

use super::*;
struct FixtureCleanup(
    std::path::PathBuf,
    #[allow(dead_code)] std::sync::Arc<crate::series_ledger_store::StoreHandle>,
);
impl Drop for FixtureCleanup {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
fn fixture_root(label: &str) -> (String, FixtureCleanup) {
    static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let p = std::env::temp_dir().join(format!(
        "us-zero-scope-{}-{}-{label}",
        std::process::id(),
        SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&p).unwrap();
    let owner = crate::series_ledger_store::test_owner(&p);
    (p.to_str().unwrap().into(), FixtureCleanup(p, owner))
}
fn symbol(name: &str) -> UsSymbol {
    UsSymbol {
        security_key: None,
        symbol: name.into(),
        exchcd: "82".into(),
        exchange: "NAS".into(),
        active: true,
        source: vec!["synthetic-c0".into()],
        extra: BTreeMap::new(),
    }
}
fn leg(name: &str, period: &str, date: &str) -> UpdateLeg {
    UpdateLeg {
        security_key: None,
        completion: None,
        symbol: symbol(name),
        period: period.into(),
        tier: UpdateTier::Hot,
        daily_back_days: 7,
        target_date: date.into(),
        bucket_id: date.into(),
    }
}
fn policy() -> Policy {
    Policy {
        deadline: None,
        delays: [StdDuration::ZERO; 2],
    }
}
fn bind(root: &str, legs: &[UpdateLeg], legacy: Option<&str>) -> UsUpdateState {
    let symbols: Vec<_> = legs.iter().map(|leg| leg.symbol.symbol.as_str()).collect();
    crate::collection_targets::test_admit(root, &[], &symbols);
    let mut st: UsUpdateState = legacy
        .map(|s| serde_json::from_str(s).unwrap())
        .unwrap_or_default();
    st.target_date = legs[0].target_date.clone();
    st.campaign_id = "c0-synthetic-frozen".into();
    st.started_at = "2026-09-05T01:00:00Z".into();
    st.boundary_plan = crate::candle_due::fixtures::boundary(
        NaiveDate::parse_from_str(&st.target_date, "%Y-%m-%d").unwrap(),
        "regular",
        "regular",
    );
    let symbols: Vec<_> = legs
        .iter()
        .map(|l| (l.symbol.symbol.clone(), l.symbol.clone()))
        .collect::<BTreeMap<_, _>>()
        .into_values()
        .collect();
    let plan = UpdatePlan {
        hot: symbols.clone(),
        retry: vec![],
        cold: vec![],
        boundary_cold: vec![],
        cold_total: 0,
        rotation_days: 1,
    };
    let entries:Vec<_>=legs.iter().map(|l|serde_json::json!({"asset":"equity","market":"us","venue":"regular","symbol":l.symbol.symbol,"timeframe":l.period,"eligibility":serde_json::json!({"listing_start_date":null,"listing_start_proof":"","listing_end_date":null,"listing_end_proof":"","eligibility_start_date":"2026-01-01","eligibility_start_proof":"synthetic-listing","eligibility_end_date":null,"eligibility_end_proof":""})})).collect();
    let path = Path::new(root).join("candle-ingestion/series-date-ledger.json");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(
        path,
        serde_json::to_vec(&serde_json::json!({"series":entries})).unwrap(),
    )
    .unwrap();
    st.denominator = Some(crate::candle_due::Denominator {
        frozen_at: st.started_at.clone(),
        universe_hash: crate::calendar_contract::hash(&serde_json::to_vec(&symbols).unwrap()),
        roster_hashes: BTreeMap::new(),
        listing_validity_hash: crate::candle_due::listing_validity_hash(root, "us").unwrap(),
        coordinates_hash: crate::calendar_contract::hash(&serde_json::to_vec(legs).unwrap()),
        coordinates_count: legs.len(),
    });
    st.frozen_work_ref = crate::candle_due::freeze_work(root, &(&plan, legs)).unwrap();
    st.frozen_plan = Some(plan);
    st.frozen_legs = legs.to_vec();
    save_update_state(root, &st);
    std::fs::copy(
        update_state_path(root),
        Path::new(root).join("legacy-bound-input.json"),
    )
    .unwrap();
    let bytes = std::fs::read(
        Path::new(root)
            .join("candle-store/update-campaigns")
            .join(format!("{}.json", st.frozen_work_ref)),
    )
    .unwrap();
    assert_eq!(crate::calendar_contract::hash(&bytes), st.frozen_work_ref);
    println!(
        "fixture={root} frozen_work_ref={} coordinates_hash={} count={}",
        st.frozen_work_ref,
        st.denominator.as_ref().unwrap().coordinates_hash,
        legs.len()
    );
    st
}
fn reload(root: &str) -> (UsUpdateState, Vec<UpdateLeg>) {
    let st = current_update_state(root);
    let (_, legs) =
        crate::candle_due::thaw_work::<(UpdatePlan, Vec<UpdateLeg>)>(root, &st.frozen_work_ref)
            .unwrap();
    assert_eq!(
        st.denominator.as_ref().unwrap().coordinates_count,
        legs.len()
    );
    assert_eq!(
        st.denominator.as_ref().unwrap().coordinates_hash,
        crate::calendar_contract::hash(&serde_json::to_vec(&legs).unwrap())
    );
    (st, legs)
}
fn daily(date: &str, zero: bool) -> OverseasChartFetch {
    OverseasChartFetch {
        tr: "g3204".into(),
        end_signal: Some(EndSignal::TrContN),
        candles: vec![OverseasCandle {
            ts: NaiveDate::parse_from_str(date, "%Y-%m-%d")
                .unwrap()
                .and_hms_opt(0, 0, 0)
                .unwrap()
                .and_utc()
                .timestamp(),
            local_date: date.replace('-', ""),
            local_time: "".into(),
            trading_date: date.into(),
            session: None,
            open: 100.,
            high: 103.,
            low: 99.,
            close: 102.,
            volume: if zero { 0. } else { 10. },
            amount: 0.,
        }],
        ..Default::default()
    }
}
struct Mock {
    calls: Vec<String>,
    zero: bool,
    bad_minute: bool,
    premarket: Vec<Candle>,
    disable_minutes_after_daily: Option<std::path::PathBuf>,
}
impl Mock {
    fn new(zero: bool) -> Self {
        let ts = chrono::DateTime::parse_from_rfc3339("2026-09-04T08:00:00-04:00")
            .unwrap()
            .timestamp();
        Self {
            calls: vec![],
            zero,
            bad_minute: false,
            disable_minutes_after_daily: None,
            premarket: vec![Candle::new(ts, 100., 103., 99., 102., 10.)],
        }
    }
}
impl Executor for Mock {
    fn execute<'a>(
        &'a mut self,
        l: &'a UpdateLeg,
        p: Provider,
        b: &'a mut RunBudget,
        _max_physical_attempts: Option<u8>,
    ) -> Pin<Box<dyn Future<Output = Result<UpdatePeriodOutcome>> + Send + 'a>> {
        self.calls
            .push(format!("{}:{}:{:?}", l.symbol.symbol, l.period, p));
        b.spend_calls(1);
        if l.period == "D" {
            if let Some(path) = self.disable_minutes_after_daily.take() {
                let mut doc: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
                doc["minute_collection_default"] = serde_json::json!(false);
                std::fs::write(path, serde_json::to_vec(&doc).unwrap()).unwrap();
            }
        }
        let zero = self.zero;
        let bad = self.bad_minute && l.period == "1m";
        let pre = self.premarket.clone();
        Box::pin(async move {
            if bad {
                anyhow::bail!("nonpositive price fixture");
            }
            if l.period == "1m" {
                assert_eq!(crate::us_session::at(pre[0].ts).code, "premarket");
                assert!(pre[0].volume > 0.);
            }
            Ok(UpdatePeriodOutcome {
                stored_rows: 1,
                proof_ids: vec![format!("fixture:{}:{}", l.symbol.symbol, l.period)],
                verified_target_zero_volume: l.period == "D"
                    && verified_daily_zero(&daily(&l.target_date, zero), &l.target_date),
                ..Default::default()
            })
        })
    }
}
async fn drive(root: &str, st: &mut UsUpdateState, legs: &[UpdateLeg], mock: &mut Mock, max: u32) {
    run(root, st, legs, mock, &mut RunBudget::new(max), &policy())
        .await
        .unwrap();
    println!(
        "calls={:?} done={} next={} coverage={} stop={}",
        mock.calls, st.done, st.next_leg, st.coverage_complete, st.stopped_because
    );
}
#[tokio::test]
async fn b26_frozen_minute_policy_off_then_on_resumes_legacy_key_without_resending_daily() {
    use crate::collection_targets::{self as targets, Market};
    let (root, _cleanup) = fixture_root("b26-minute-policy-restart");
    let legs = vec![leg("AAPL", "D", "2026-09-04"), leg("AAPL", "5m", "2026-09-04")];
    let mut st = bind(&root, &legs, None);
    let path = targets::path(&root, Market::Us);
    let mut mock = Mock::new(false);
    mock.disable_minutes_after_daily = Some(path.clone());
    drive(&root, &mut st, &legs, &mut mock, 10).await;
    assert_eq!(mock.calls, ["AAPL:D:Ls"]);
    assert_eq!((st.done, st.next_leg, st.legs_total), (1, 2, 2));
    let (mut st, legs) = reload(&root);
    let id = "us:regular:AAPL:5m:2026-09-04";
    assert!(st.isolated[id].policy_retired_execution.is_some());
    assert_eq!(st.isolated[id].state.ls_attempts, 0);
    let frozen = st.frozen_work_ref.clone();
    let mut policy: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    policy["minute_collection_default"] = serde_json::json!(true);
    std::fs::write(&path, serde_json::to_vec(&policy).unwrap()).unwrap();
    drive(&root, &mut st, &legs, &mut mock, 10).await;
    assert_eq!(mock.calls, ["AAPL:D:Ls", "AAPL:5m:Ls"]);
    assert_eq!(st.frozen_work_ref, frozen);
    assert_eq!((st.done, st.next_leg, st.legs_total), (2, 2, 2));
}

const RESUME: &str = include_str!("fixtures/legacy-regular-zero-resume.json");
const NEXT: &str = include_str!("fixtures/legacy-next-trading-date.json");
#[tokio::test]
async fn n16c0_regular_zero_must_fetch_positive_premarket() {
    let (root, _cleanup) = fixture_root("fresh-zero");
    let legs = vec![
        leg("AAPL", "D", "2026-09-04"),
        leg("AAPL", "1m", "2026-09-04"),
    ];
    let mut st = bind(&root, &legs, None);
    let mut m = Mock::new(true);
    drive(&root, &mut st, &legs, &mut m, 10).await;
    assert!(st.daily_no_trade_skips.contains(&"AAPL:2026-09-04".into()));
    assert!(
        m.calls.iter().any(|s| s == "AAPL:1m:Ls"),
        "regular D0 erased positive premarket without requesting minute"
    );
}
#[tokio::test]
async fn n16c0_legacy_resume_at_minute_requires_call() {
    let (root, _cleanup) = fixture_root("resume-before-minute");
    let legs = vec![
        leg("AAPL", "D", "2026-09-04"),
        leg("AAPL", "1m", "2026-09-04"),
    ];
    bind(&root, &legs, Some(RESUME));
    let (mut st, legs) = reload(&root);
    let mut m = Mock::new(true);
    drive(&root, &mut st, &legs, &mut m, 10).await;
    assert_eq!(
        m.calls,
        vec!["AAPL:1m:Ls"],
        "legacy regular proof was promoted after thaw"
    );
}
#[tokio::test]
async fn n16c0_legacy_cursor_past_minute_cannot_claim_complete() {
    let (root, _cleanup) = fixture_root("resume-past-minute");
    let legs = vec![
        leg("AAPL", "D", "2026-09-04"),
        leg("AAPL", "1m", "2026-09-04"),
        leg("MSFT", "D", "2026-09-04"),
    ];
    let mut st = bind(&root, &legs, Some(RESUME));
    st.next_leg = 2;
    st.done = 2;
    save_update_state(&root, &st);
    std::fs::copy(
        update_state_path(&root),
        Path::new(&root).join("legacy-bound-input.json"),
    )
    .unwrap();
    let (mut st, legs) = reload(&root);
    let mut m = Mock::new(false);
    drive(&root, &mut st, &legs, &mut m, 10).await;
    assert!(
        !st.coverage_complete || m.calls.iter().any(|s| s == "AAPL:1m:Ls"),
        "passed cursor preserved fake minute completion"
    );
    assert!(
        !m.calls.iter().any(|s| s == "AAPL:D:Ls"),
        "unrelated D success repeated"
    );
}
fn engine(root: &str) -> Arc<EngineState> {
    Arc::new(EngineState {
        candles: crate::candle::CandleStore::new(),
        historical_candles: crate::historical_reader::HistoricalCandleCache::new(),

        http: reqwest::Client::builder().no_proxy().build().unwrap(),

        ls_auth: None,
        candle_ingestion: Arc::new(
            crate::candle_ingestion::CandleIngestionService::open(root).unwrap(),
        ),
        data_root: root.into(),
        gateway_internal_url: "http://broker-forbidden.invalid".into(),

        backtest_jobs: crate::backtester::JobStore::new(),
    })
}
#[tokio::test]
async fn n16c0_finished_legacy_actual_run_update_must_not_dedup() {
    let (root, _cleanup) = fixture_root("finished");
    let now = Utc::now();
    let target = full_session_settled_date(now.timestamp());
    let legs = vec![leg("AAPL", "D", &target), leg("AAPL", "1m", &target)];
    let mut st = bind(&root, &legs, Some(NEXT));
    st.daily_no_trade_skips = vec![format!("AAPL:{target}")];
    let calendar = crate::candle_expectations::tests::period_calendar("20250101", "20271231");
    let entries: Vec<_> = calendar
        .0
        .into_values()
        .filter(|e| e.market == "us")
        .collect();
    let path = Path::new(&root).join("shared/market-calendar/market-ledger.json");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path,serde_json::to_vec(&serde_json::json!({"schema_version":2,"generated_at":now.to_rfc3339(),"entries":entries})).unwrap()).unwrap();
    st.boundary_plan = crate::candle_due::BoundaryPlan::load(
        &root,
        "regular",
        "regular",
        NaiveDate::parse_from_str(&target, "%Y-%m-%d").unwrap(),
        now,
    );
    assert!(
        !st.boundary_plan.wait_calendar(),
        "finished fixture calendar is not valid"
    );
    save_update_state(&root, &st);
    std::fs::copy(
        update_state_path(&root),
        Path::new(&root).join("legacy-bound-input.json"),
    )
    .unwrap();
    run_update(engine(&root), 10).await;
    let result = current_update_state(&root);
    println!(
        "actual run_update target={target} stop={} old_marker_count={} new_marker_count={}",
        result.stopped_because,
        st.daily_no_trade_skips.len(),
        result.daily_no_trade_skips.len()
    );
    assert_ne!(
        result.stopped_because, "target_already_complete",
        "finished legacy regular-only run suppressed minute reevaluation"
    );
}
#[tokio::test]
async fn n16c0_next_trading_date_does_not_reuse_zero() {
    let (root, _cleanup) = fixture_root("next-date");
    let legs = vec![leg("AAPL", "1m", "2026-09-08")];
    let mut st = bind(&root, &legs, Some(NEXT));
    st.next_leg = 0;
    st.done = 0;
    save_update_state(&root, &st);
    std::fs::copy(
        update_state_path(&root),
        Path::new(&root).join("legacy-bound-input.json"),
    )
    .unwrap();
    let (mut st, legs) = reload(&root);
    let mut m = Mock::new(false);
    drive(&root, &mut st, &legs, &mut m, 10).await;
    assert_eq!(m.calls, vec!["AAPL:1m:Ls"]);
    assert!(!update_target_already_complete(
        "2026-09-04",
        "finished",
        0,
        "2026-09-08"
    ));
}
#[tokio::test]
async fn n16c0_positive_premarket_control_and_unrelated_success_preserved() {
    let (root, _cleanup) = fixture_root("positive-control");
    let legs = vec![
        leg("MSFT", "D", "2026-09-04"),
        leg("AAPL", "1m", "2026-09-04"),
    ];
    let mut st = bind(&root, &legs, None);
    st.next_leg = 1;
    st.done = 1;
    save_update_state(&root, &st);
    let (mut st, legs) = reload(&root);
    let mut m = Mock::new(false);
    drive(&root, &mut st, &legs, &mut m, 10).await;
    assert_eq!(m.calls, vec!["AAPL:1m:Ls"]);
    assert!(st.coverage_complete);
}
#[tokio::test]
async fn n16c0_fail_isolate_and_call_cap_preserved() {
    let (root, _cleanup) = fixture_root("fail-isolate");
    let legs = vec![
        leg("AAPL", "1m", "2026-09-04"),
        leg("MSFT", "D", "2026-09-04"),
    ];
    let mut st = bind(&root, &legs, None);
    let mut m = Mock::new(false);
    m.bad_minute = true;
    drive(&root, &mut st, &legs, &mut m, 3).await;
    assert_eq!(m.calls, vec!["AAPL:1m:Ls", "MSFT:D:Ls"]);
    assert_eq!(st.unresolved_count, 1);
    assert_eq!(st.done, 1);
    assert!(!st.coverage_complete);
    assert_eq!(st.calls_used, 2);
    let (root, _cleanup) = fixture_root("cap");
    let mut st = bind(&root, &legs, None);
    let mut m = Mock::new(false);
    m.bad_minute = true;
    drive(&root, &mut st, &legs, &mut m, 1).await;
    assert_eq!(m.calls.len(), 1);
    assert!(st.resume_pending);
    assert!(!st.coverage_complete);
}
#[tokio::test]
async fn n16c0_real_completed_isolation_is_not_requeried() {
    let (root, _cleanup) = fixture_root("complete-isolation");
    let legs = vec![leg("MSFT", "D", "2026-09-04")];
    let mut st = bind(&root, &legs, None);
    let mut i = fresh(&st, &legs[0]);
    i.state.coverage_state = Coverage::CompleteLs;
    i.state.proof_ids = vec!["fixture-committed-real-daily".into()];
    i.state.execution_state = Execution::Settled;
    st.isolated.insert(key(&legs[0]), i);
    save_update_state(&root, &st);
    let (mut st, legs) = reload(&root);
    let mut m = Mock::new(false);
    drive(&root, &mut st, &legs, &mut m, 1).await;
    assert!(m.calls.is_empty());
    assert!(st.coverage_complete);
}

#[tokio::test]
async fn n16c0_recheck_budget_restart_and_commit_boundary_are_idempotent() {
    let (root, _cleanup) = fixture_root("recheck-resume");
    let legs = vec![
        leg("AAPL", "D", "2026-09-04"),
        leg("AAPL", "1m", "2026-09-04"),
        leg("AAPL", "3m", "2026-09-04"),
        leg("MSFT", "D", "2026-09-04"),
    ];
    let mut st = bind(&root, &legs, Some(RESUME));
    st.next_leg = 3;
    st.done = 3;
    let denominator = serde_json::to_vec(&st.denominator).unwrap();
    let frozen = st.frozen_work_ref.clone();
    let mut m = Mock::new(false);
    drive(&root, &mut st, &legs, &mut m, 1).await;
    assert_eq!(m.calls, ["AAPL:1m:Ls"]);
    assert_eq!(
        (st.next_leg, st.done, st.regular_zero_rechecks.len()),
        (3, 2, 1)
    );
    assert!(st.resume_pending);
    assert_eq!(st.inflight.as_ref().unwrap().leg.period, "3m");
    let (mut st, legs) = reload(&root);
    let mut m = Mock::new(false);
    drive(&root, &mut st, &legs, &mut m, 2).await;
    assert_eq!(m.calls, ["AAPL:3m:Ls", "MSFT:D:Ls"]);
    assert_eq!((st.next_leg, st.done), (4, 4));
    assert!(st.coverage_complete);
    assert_eq!(st.frozen_work_ref, frozen);
    assert_eq!(serde_json::to_vec(&st.denominator).unwrap(), denominator);
    // Simulate a crash after one() durably saved the coordinate's success but
    // before the queue-pop/done checkpoint: recovery must not send it again.
    let (root, _cleanup) = fixture_root("recheck-after-success");
    let legs = vec![
        leg("AAPL", "D", "2026-09-04"),
        leg("AAPL", "1m", "2026-09-04"),
    ];
    let mut st = bind(&root, &legs, Some(RESUME));
    st.next_leg = 2;
    st.done = 2;
    admit_regular_zero_scope(&mut st, &legs).unwrap();
    let id = st.regular_zero_rechecks[0].clone();
    let item = st.isolated.get_mut(&id).unwrap();
    item.state.coverage_state = Coverage::CompleteLs;
    item.state.execution_state = Execution::Settled;
    item.state.proof_ids = vec!["independent-minute-committed".into()];
    save_update_state(&root, &st);
    let (mut st, legs) = reload(&root);
    let mut m = Mock::new(false);
    drive(&root, &mut st, &legs, &mut m, 1).await;
    assert!(m.calls.is_empty());
    assert_eq!(st.done, 2);
    assert!(st.coverage_complete);
    let (mut st, legs) = reload(&root);
    drive(&root, &mut st, &legs, &mut m, 1).await;
    assert_eq!(st.done, 2);
    assert!(m.calls.is_empty());
}

#[tokio::test]
async fn n16c0_failed_recheck_does_not_pin_unrelated_members() {
    let (root, _cleanup) = fixture_root("failed-recheck");
    let legs = vec![
        leg("AAPL", "D", "2026-09-04"),
        leg("AAPL", "1m", "2026-09-04"),
        leg("MSFT", "D", "2026-09-04"),
    ];
    let mut st = bind(&root, &legs, Some(RESUME));
    st.next_leg = 2;
    st.done = 2;
    let mut m = Mock::new(false);
    m.bad_minute = true;
    drive(&root, &mut st, &legs, &mut m, 3).await;
    assert_eq!(m.calls, ["AAPL:1m:Ls", "MSFT:D:Ls"]);
    assert_eq!(st.done, 2);
    assert_eq!(st.unresolved_count, 1);
    assert!(!st.coverage_complete);
    assert!(st.execution_settled);
    assert!(st.regular_zero_rechecks.is_empty());
    assert_eq!(st.stopped_because, "partial_failures");
}

#[tokio::test]
async fn n16c0_independent_minute_completion_survives_daily_marker() {
    let (root, _cleanup) = fixture_root("independent-minute");
    let legs = vec![
        leg("AAPL", "D", "2026-09-04"),
        leg("AAPL", "1m", "2026-09-04"),
    ];
    let mut st = bind(&root, &legs, Some(RESUME));
    st.next_leg = 2;
    st.done = 2;
    let mut item = fresh(&st, &legs[1]);
    item.state.coverage_state = Coverage::CompleteLs;
    item.state.execution_state = Execution::Settled;
    item.state.proof_ids = vec!["minute-own-proof".into()];
    st.isolated.insert(key(&legs[1]), item);
    save_update_state(&root, &st);
    let (mut st, legs) = reload(&root);
    let mut m = Mock::new(false);
    drive(&root, &mut st, &legs, &mut m, 1).await;
    assert!(m.calls.is_empty());
    assert_eq!(st.done, 2);
    assert!(st.coverage_complete);
    assert_eq!(st.daily_no_trade_skips, ["AAPL:2026-09-04"]);
}

#[tokio::test]
async fn n16c0_missing_corrupt_and_mismatched_frozen_work_never_complete() {
    for scenario in [
        "missing_ref",
        "missing_file",
        "corrupt_file",
        "denominator",
        "pending_without_ref",
    ] {
        let (root, _cleanup) = fixture_root(scenario);
        let legs = vec![
            leg("AAPL", "D", "2026-09-04"),
            leg("AAPL", "1m", "2026-09-04"),
        ];
        let mut st = bind(&root, &legs, Some(NEXT));
        st.coverage_complete = true;
        st.execution_settled = true;
        let path = Path::new(&root)
            .join("candle-store/update-campaigns")
            .join(format!("{}.json", st.frozen_work_ref));
        match scenario {
            "missing_ref" => st.frozen_work_ref.clear(),
            "missing_file" => std::fs::remove_file(path).unwrap(),
            "corrupt_file" => std::fs::write(path, b"{}").unwrap(),
            "denominator" => st.denominator.as_mut().unwrap().coordinates_count += 1,
            "pending_without_ref" => {
                admit_regular_zero_scope(&mut st, &legs).unwrap();
                st.frozen_work_ref.clear();
            }
            _ => unreachable!(),
        }
        save_update_state(&root, &st);
        run_update(engine(&root), 1).await;
        let st = current_update_state(&root);
        assert!(
            st.stopped_because
                .starts_with("campaign_manifest_unavailable:"),
            "{scenario}: {}",
            st.stopped_because
        );
        assert!(!st.coverage_complete);
        assert!(!st.execution_settled);
        assert_eq!(st.daily_no_trade_skips, ["AAPL:2026-09-04"]);
    }
}

#[tokio::test]
async fn n16c0_legacy_unvisited_inflight_intent_survives_recheck() {
    let (root, _cleanup) = fixture_root("legacy-inflight");
    let legs = vec![
        leg("AAPL", "D", "2026-09-04"),
        leg("AAPL", "1m", "2026-09-04"),
        leg("MSFT", "D", "2026-09-04"),
    ];
    let mut st = bind(&root, &legs, Some(RESUME));
    st.next_leg = 2;
    st.done = 2;
    let mut inflight = fresh(&st, &legs[2]);
    inflight.state.ls_attempts = 1;
    inflight.state.execution_state = Execution::LsInflight;
    st.inflight = Some(inflight);
    save_update_state(&root, &st);
    let (mut st, legs) = reload(&root);
    let mut m = Mock::new(false);
    drive(&root, &mut st, &legs, &mut m, 2).await;
    assert_eq!(m.calls, ["AAPL:1m:Ls", "MSFT:D:Ls"]);
    assert_eq!(
        st.isolated[&key(&legs[2])].state.ls_attempts,
        2,
        "legacy attempt was reset by minute recheck"
    );
    assert_eq!(st.done, 3);
    assert!(st.coverage_complete);
}

// Independent C0 review: old finished progress with genuine minute proof must
// survive a credential-free admission without forgetting unrelated successes.
#[tokio::test]
async fn n16c0_review_finished_independent_proof_survives_no_credentials() {
    for marker in [false, true] {
        let (root, _cleanup) = fixture_root("review-finished-proven");
        let now = Utc::now();
        let target = full_session_settled_date(now.timestamp());
        let legs = vec![leg("AAPL", "D", &target), leg("AAPL", "1m", &target)];
        let mut st = bind(&root, &legs, Some(NEXT));
        st.next_leg = 2;
        st.done = 2;
        st.daily_no_trade_skips = if marker {
            vec![format!("AAPL:{target}")]
        } else {
            vec![]
        };
        let mut item = fresh(&st, &legs[1]);
        item.state.coverage_state = Coverage::CompleteLs;
        item.state.execution_state = Execution::Settled;
        item.state.proof_ids = vec!["independent-minute-proof".into()];
        st.isolated.insert(key(&legs[1]), item);
        let calendar = crate::candle_expectations::tests::period_calendar("20250101", "20271231");
        let entries: Vec<_> = calendar
            .0
            .into_values()
            .filter(|e| e.market == "us")
            .collect();
        let path = Path::new(&root).join("shared/market-calendar/market-ledger.json");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, serde_json::to_vec(&serde_json::json!({"schema_version":2,"generated_at":now.to_rfc3339(),"entries":entries})).unwrap()).unwrap();
        st.boundary_plan = crate::candle_due::BoundaryPlan::load(
            &root,
            "regular",
            "regular",
            NaiveDate::parse_from_str(&target, "%Y-%m-%d").unwrap(),
            now,
        );
        assert!(!st.boundary_plan.wait_calendar());
        save_update_state(&root, &st);
        run_update(engine(&root), 1).await;
        let first = current_update_state(&root);
        run_update(engine(&root), 1).await;
        let second = current_update_state(&root);
        eprintln!("marker={marker}, first stop={} done={} next={} queue={}, second stop={} done={} next={}",first.stopped_because,first.done,first.next_leg,first.regular_zero_rechecks.len(),second.stopped_because,second.done,second.next_leg);
        assert_eq!(second.stopped_because, "target_already_complete", "a finished run with independent minute proof lost target dedup solely because of regular D marker");
    }
}

#[tokio::test]
async fn n16c0_review_daily_isolation_cannot_be_minute_completion() {
    let (root, _cleanup) = fixture_root("review-wrong-isolation");
    let legs = vec![
        leg("AAPL", "D", "2026-09-04"),
        leg("AAPL", "1m", "2026-09-04"),
    ];
    let mut st = bind(&root, &legs, Some(RESUME));
    st.next_leg = 2;
    st.done = 2;
    let mut daily = fresh(&st, &legs[0]);
    daily.state.coverage_state = Coverage::NoTradeProved;
    daily.state.execution_state = Execution::Settled;
    daily.state.proof_ids = vec!["regular-daily-only".into()];
    st.isolated.insert(key(&legs[1]), daily);
    save_update_state(&root, &st);
    let (mut st, legs) = reload(&root);
    let mut m = Mock::new(false);
    let result = run(
        &root,
        &mut st,
        &legs,
        &mut m,
        &mut RunBudget::new(1),
        &policy(),
    )
    .await;
    eprintln!(
        "mismatched D isolation: result={:?}, calls={:?}, complete={}",
        result, m.calls, st.coverage_complete
    );
    assert!(
        result.is_err() || !st.coverage_complete || m.calls == ["AAPL:1m:Ls"],
        "regular D isolation under minute key is not an independent minute proof"
    );
}

#[tokio::test]
async fn n16c0_review_actual_success_checkpoint_replays_without_send() {
    let (root, _cleanup) = fixture_root("review-real-checkpoint");
    let legs = vec![
        leg("AAPL", "D", "2026-09-04"),
        leg("AAPL", "1m", "2026-09-04"),
    ];
    let mut st = bind(&root, &legs, Some(RESUME));
    st.next_leg = 2;
    st.done = 2;
    let frozen = st.frozen_work_ref.clone();
    let denominator = serde_json::to_vec(&st.denominator).unwrap();
    admit_regular_zero_scope(&mut st, &legs).unwrap();
    let mut budget = RunBudget::new(1);
    persist(&root, &mut st, &budget).unwrap();
    let disk = current_update_state(&root);
    assert!(disk.regular_zero_scope_checked);
    assert_eq!(
        (disk.done, disk.next_leg, disk.regular_zero_rechecks.len()),
        (1, 2, 1)
    );
    let mut m = Mock::new(false);
    assert!(matches!(
        one(&root, &mut st, &legs[1], &mut m, &mut budget, &policy())
            .await
            .unwrap(),
        Disposition::Settled(true)
    ));
    assert_eq!(m.calls, ["AAPL:1m:Ls"]);
    // one itself saved success; do not perform run's queue-pop/done checkpoint.
    let (mut recovered, legs) = reload(&root);
    assert_eq!(
        (recovered.done, recovered.regular_zero_rechecks.len()),
        (1, 1)
    );
    let mut replay = Mock::new(false);
    drive(&root, &mut recovered, &legs, &mut replay, 1).await;
    assert!(replay.calls.is_empty());
    assert_eq!(recovered.done, 2);
    assert!(recovered.regular_zero_rechecks.is_empty());
    assert!(recovered.coverage_complete);
    assert_eq!(recovered.frozen_work_ref, frozen);
    assert_eq!(
        serde_json::to_vec(&recovered.denominator).unwrap(),
        denominator
    );
}

#[tokio::test]
async fn n16c0_review_checkpoint_failure_has_zero_transport() {
    let (root, _cleanup) = fixture_root("review-checkpoint-failure");
    let legs = vec![
        leg("AAPL", "D", "2026-09-04"),
        leg("AAPL", "1m", "2026-09-04"),
    ];
    let mut st = bind(&root, &legs, Some(RESUME));
    st.next_leg = 2;
    st.done = 2;
    let path = update_state_path(&root);
    std::fs::remove_file(&path).unwrap();
    std::fs::create_dir(&path).unwrap();
    let mut m = Mock::new(false);
    assert!(run(
        &root,
        &mut st,
        &legs,
        &mut m,
        &mut RunBudget::new(1),
        &policy()
    )
    .await
    .is_err());
    assert!(m.calls.is_empty());
    assert!(!st.coverage_complete);
}

#[tokio::test]
async fn n16c0_review_inflight_attempt_limit_survives_budget_restart() {
    let (root, _cleanup) = fixture_root("review-inflight-limit");
    let legs = vec![
        leg("AAPL", "D", "2026-09-04"),
        leg("AAPL", "1m", "2026-09-04"),
        leg("MSFT", "D", "2026-09-04"),
    ];
    let mut st = bind(&root, &legs, Some(RESUME));
    st.next_leg = 2;
    st.done = 2;
    let mut intent = fresh(&st, &legs[2]);
    intent.state.ls_attempts = 2;
    intent.state.execution_state = Execution::LsInflight;
    st.inflight = Some(intent);
    save_update_state(&root, &st);
    let (mut st, legs) = reload(&root);
    let mut first = Mock::new(false);
    drive(&root, &mut st, &legs, &mut first, 1).await;
    assert_eq!(first.calls, ["AAPL:1m:Ls"]);
    let (mut st, legs) = reload(&root);
    let mut second = Mock::new(false);
    drive(&root, &mut st, &legs, &mut second, 1).await;
    assert!(second.calls.is_empty());
    assert_eq!(st.done, 2);
    assert_eq!(st.isolated[&key(&legs[2])].state.ls_attempts, 2);
    assert_eq!(st.isolated[&key(&legs[2])].state.kis_attempts, 0);
    assert!(!st.coverage_complete);
}

#[tokio::test]
async fn n16c0_review_isolation_identity_matrix() {
    let mut violations = Vec::new();
    for scenario in [
        "valid",
        "no_proof",
        "leg_symbol",
        "leg_period",
        "leg_target",
        "leg_bucket",
        "state_symbol",
        "state_period",
        "state_bucket",
        "state_market",
        "state_venue",
        "state_campaign",
        "empty_proof_id",
    ] {
        let (root, _cleanup) = fixture_root(scenario);
        let legs = vec![
            leg("AAPL", "D", "2026-09-04"),
            leg("AAPL", "1m", "2026-09-04"),
        ];
        let mut st = bind(&root, &legs, Some(RESUME));
        st.next_leg = 2;
        st.done = 2;
        let mut item = fresh(&st, &legs[1]);
        item.state.coverage_state = Coverage::CompleteLs;
        item.state.execution_state = Execution::Settled;
        item.state.proof_ids = vec!["independent-minute-proof".into()];
        match scenario {
            "valid" => {}
            "no_proof" => item.state.proof_ids.clear(),
            "leg_symbol" => item.leg.symbol.symbol = "MSFT".into(),
            "leg_period" => item.leg.period = "D".into(),
            "leg_target" => item.leg.target_date = "2026-09-03".into(),
            "leg_bucket" => item.leg.bucket_id = "2026-09-03".into(),
            "state_symbol" => item.state.symbol = "MSFT".into(),
            "state_period" => item.state.timeframe = "D".into(),
            "state_bucket" => item.state.bucket_id = "2026-09-03".into(),
            "state_market" => item.state.market = "kr".into(),
            "state_venue" => item.state.venue = "krx".into(),
            "state_campaign" => item.state.campaign_id = "other-campaign".into(),
            "empty_proof_id" => item.state.proof_ids = vec![String::new()],
            _ => unreachable!(),
        }
        st.isolated.insert(key(&legs[1]), item);
        save_update_state(&root, &st);
        let (mut st, legs) = reload(&root);
        let mut m = Mock::new(false);
        let result = run(
            &root,
            &mut st,
            &legs,
            &mut m,
            &mut RunBudget::new(1),
            &policy(),
        )
        .await;
        // A historical campaign ID alone does not invalidate same-coordinate proof.
        let ok = if scenario == "valid" || scenario == "state_campaign" {
            result.is_ok() && st.coverage_complete && m.calls.is_empty()
        } else {
            result.is_err() || !st.coverage_complete || m.calls == ["AAPL:1m:Ls"]
        };
        eprintln!(
            "isolation_matrix {scenario} pass={ok} calls={:?} complete={} error={:?}",
            m.calls,
            st.coverage_complete,
            result.err()
        );
        if !ok {
            violations.push(scenario)
        }
    }
    assert!(
        violations.is_empty(),
        "independent minute identity violations: {:?}",
        violations
    );
}

// Repair boundary: exercise one directly, including inflight, so admission's
// validation cannot conceal a second unsafe reuse path. Synthetic evidence only.
#[tokio::test]
async fn n16c0_repair_one_reuse_binds_leg_state_and_proof() {
    for inflight in [false, true] {
        for scenario in [
            "valid",
            "campaign",
            "leg_target",
            "leg_exchange",
            "leg_exchcd",
            "state_asset",
            "state_market",
            "state_venue",
            "state_symbol",
            "state_period",
            "state_bucket",
            "no_proof",
            "empty_proof",
            "mixed_proof",
        ] {
            let (root, _cleanup) = fixture_root("one-reuse-boundary");
            let target = leg("AAPL", "1m", "2026-09-04");
            let mut st = bind(&root, &[target.clone()], None);
            let mut item = fresh(&st, &target);
            item.state.coverage_state = Coverage::CompleteLs;
            item.state.execution_state = Execution::Settled;
            item.state.proof_ids = vec!["synthetic-independent-minute".into()];
            match scenario {
                "valid" => (),
                "campaign" => item.state.campaign_id = "older-campaign".into(),
                "leg_target" => item.leg.target_date = "2026-09-03".into(),
                "leg_exchange" => item.leg.symbol.exchange = "NYS".into(),
                "leg_exchcd" => item.leg.symbol.exchcd = "81".into(),
                "state_asset" => item.state.asset = "fund".into(),
                "state_market" => item.state.market = "kr".into(),
                "state_venue" => item.state.venue = "krx".into(),
                "state_symbol" => item.state.symbol = "MSFT".into(),
                "state_period" => item.state.timeframe = "D".into(),
                "state_bucket" => item.state.bucket_id = "2026-09-03".into(),
                "no_proof" => item.state.proof_ids.clear(),
                "empty_proof" => item.state.proof_ids = vec![String::new()],
                "mixed_proof" => item.state.proof_ids.push(String::new()),
                _ => unreachable!(),
            }
            if inflight {
                st.inflight = Some(item);
            } else {
                st.isolated.insert(key(&target), item);
            }
            let before = serde_json::to_vec(&(&st.inflight, &st.isolated)).unwrap();
            let mut executor = Mock::new(false);
            let result = one(
                &root,
                &mut st,
                &target,
                &mut executor,
                &mut RunBudget::new(1),
                &policy(),
            )
            .await;
            if matches!(scenario, "valid" | "campaign") {
                assert!(matches!(result.unwrap(), Disposition::Settled(true)));
            } else {
                assert!(result.is_err(), "inflight={inflight}, case={scenario}");
                assert_eq!(
                    serde_json::to_vec(&(&st.inflight, &st.isolated)).unwrap(),
                    before
                );
            }
            assert!(executor.calls.is_empty());
        }
    }
}

#[tokio::test]
async fn n16c0_repair_admitted_queue_rechecks_frozen_coordinate() {
    for scenario in ["leg_target", "state_period", "state_market"] {
        let (root, _cleanup) = fixture_root("queued-coordinate");
        let legs = vec![
            leg("AAPL", "D", "2026-09-04"),
            leg("AAPL", "1m", "2026-09-04"),
        ];
        let mut st = bind(&root, &legs, Some(RESUME));
        st.next_leg = 2;
        st.done = 2;
        admit_regular_zero_scope(&mut st, &legs).unwrap();
        let item = st.isolated.get_mut(&key(&legs[1])).unwrap();
        match scenario {
            "leg_target" => item.leg.target_date = "2026-09-03".into(),
            "state_period" => item.state.timeframe = "D".into(),
            "state_market" => item.state.market = "kr".into(),
            _ => unreachable!(),
        }
        save_update_state(&root, &st);
        let (mut st, legs) = reload(&root);
        let mut executor = Mock::new(false);
        let result = run(
            &root,
            &mut st,
            &legs,
            &mut executor,
            &mut RunBudget::new(1),
            &policy(),
        )
        .await;
        assert!(result.is_err());
        assert!(!st.coverage_complete);
        assert_eq!(
            (st.done, st.next_leg, st.regular_zero_rechecks.len()),
            (1, 2, 1)
        );
        assert!(executor.calls.is_empty());
    }
}

#[tokio::test]
async fn cal0_pre_runner_exits_emit_reasons_without_run_start() {
    use tracing::instrument::WithSubscriber;
    for admission_pending in [false, true] {
        let (root, cleanup) = fixture_root("cal0-early-exit");
        let state = engine(&root);
        let mut st = UsUpdateState::default();
        st.daily_no_trade_skips
            .push("synthetic-private-coordinate".into());
        save_update_state(&root, &st);
        if admission_pending {
            cleanup
                .1
                .block_startup_writes("synthetic-private-admission-error".into());
        }
        let events = update_metrics::capture::Events::default();
        run_update(state, 0)
            .with_subscriber(events.subscriber())
            .await;
        let captured = events.0.lock().unwrap();
        assert_eq!(captured.len(), 1);
        assert_eq!(captured[0]["event"], "us_update_early_exit");
        assert_eq!(
            captured[0]["reason_code"],
            if admission_pending {
                "ledger_admission_pending"
            } else {
                "legacy_regular_zero_manifest_unavailable"
            }
        );
        assert!(!serde_json::to_string(&*captured)
            .unwrap()
            .contains("synthetic-private"));
    }
}

// Opus I1: the scheduler's period-only trigger must preserve a settled D,
// including a frozen campaign with a gap. No credentials are needed to prove
// that neither the daily runner nor its early-exit checkpoint writes occurred.
#[tokio::test]
async fn cal0i_fix1_period_resume_preserves_settled_partial_daily() {
    use tracing::instrument::WithSubscriber;
    let (root, _cleanup) = fixture_root("cal0i-fix1-resume");
    let target = full_session_settled_date(Utc::now().timestamp());
    let legs = vec![leg("AAPL", "D", &target), leg("MSFT", "D", &target)];
    let mut st = bind(&root, &legs, None);
    st.next_leg = 2;
    st.done = 1;
    st.errors = 1;
    st.execution_settled = true;
    st.running = false;
    st.resume_pending = false;
    st.stopped_because = "partial_failures".into();
    let mut failed = fresh(&st, &legs[1]);
    failed.state.coverage_state = Coverage::MissingTerminal;
    failed.state.execution_state = Execution::Settled;
    failed.state.ls_attempts = 2;
    failed.state.kis_attempts = 1;
    st.isolated.insert(key(&legs[1]), failed);
    save_update_state(&root, &st);
    let before = std::fs::read(update_state_path(&root)).unwrap();
    let frozen_before: serde_json::Value =
        crate::candle_due::thaw_work(&root, &st.frozen_work_ref).unwrap();
    let period = UsUpdateState {
        period_only: true,
        resume_pending: true,
        ..Default::default()
    };
    std::fs::write(
        native_update_path(&root, true),
        serde_json::to_vec(&period).unwrap(),
    )
    .unwrap();
    let events = update_metrics::capture::Events::default();
    for _ in 0..2 {
        run_update_with_trigger(engine(&root), 1, "period_resume_after_daily")
            .with_subscriber(events.subscriber())
            .await;
        assert_eq!(
            std::fs::read(update_state_path(&root)).unwrap(),
            before,
            "period resume must not reopen or overwrite settled D"
        );
    }
    let frozen_after: serde_json::Value =
        crate::candle_due::thaw_work(&root, &st.frozen_work_ref).unwrap();
    assert_eq!(frozen_after, frozen_before);
    assert!(
        events.0.lock().unwrap().is_empty(),
        "daily runner must not start or exit early"
    );
}

#[tokio::test]
async fn cal0i_fix1_period_resume_advances_only_after_daily_settles() {
    let (root, _cleanup) = fixture_root("cal0i-fix1-period-progress");
    let legs = vec![leg("AAPL", "D", "2026-09-25")];
    let mut daily = bind(&root, &legs, None);
    daily.errors = 1;
    daily.stopped_because = "partial_failures".into();
    daily.resume_pending = false;
    let (plan, _): (UpdatePlan, Vec<UpdateLeg>) =
        crate::candle_due::thaw_work(&root, &daily.frozen_work_ref).unwrap();
    let empty = Vec::<UpdateLeg>::new();
    let mut period = daily.clone();
    period.period_only = true;
    period.campaign_id = "independent-period-frozen".into();
    period.resume_pending = true;
    period.frozen_work_ref = crate::candle_due::freeze_work(&root, &(&plan, &empty)).unwrap();
    let denom = period.denominator.as_mut().unwrap();
    denom.coordinates_count = 0;
    denom.coordinates_hash = crate::calendar_contract::hash(&serde_json::to_vec(&empty).unwrap());
    std::fs::write(
        native_update_path(&root, true),
        serde_json::to_vec(&period).unwrap(),
    )
    .unwrap();
    let mut state = engine(&root);
    // A zero-leg continuation needs no transport. Any accidental daily dispatch
    // would reach the closed loopback fixture or mutate its checkpoint.
    Arc::get_mut(&mut state).unwrap().ls_auth = Some(crate::ls_rest::LsAuth::test_fixture_at(
        "http://127.0.0.1:1",
    ));
    for settled in [false, true] {
        daily.execution_settled = settled;
        save_update_state(&root, &daily);
        let before = std::fs::read(update_state_path(&root)).unwrap();
        run_update_with_trigger(state.clone(), 1, "period_resume_after_daily").await;
        assert_eq!(std::fs::read(update_state_path(&root)).unwrap(), before);
        let after = period_update_state(&root);
        assert_eq!(after.execution_settled, settled);
        assert_eq!(after.resume_pending, !settled);
        assert_eq!(after.campaign_id, period.campaign_id);
        assert_eq!(after.frozen_work_ref, period.frozen_work_ref);
        assert_eq!(
            serde_json::to_value(after.denominator).unwrap(),
            serde_json::to_value(&period.denominator).unwrap()
        );
    }
}

// Opus K1 reproduction promoted to a preservation regression.
#[tokio::test]
async fn cal0k_fix1_load_failure_preserves_checkpoint() {
    // First callsite registration on another test thread can overwrite the
    // scoped subscriber's interest cache. Keep this event-count assertion in a
    // fresh process, as with calreplay_projection_warning_limits_unknown_variant_value.
    if std::env::var_os("FLAKY_USALERT_CAPTURE_CHILD").is_none() {
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "us_candle_store::incremental::c0_tests::cal0k_fix1_load_failure_preserves_checkpoint",
                "--nocapture",
            ])
            .env("FLAKY_USALERT_CAPTURE_CHILD", "1")
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success() && stdout.contains("test result: ok. 1 passed; 0 failed;"),
            "isolated alert capture failed: {stdout}{}",
            String::from_utf8_lossy(&output.stderr)
        );
        print!("{stdout}");
        return;
    }
    use tracing::instrument::WithSubscriber;
    for scenario in [
        "corrupt_record",
        "bad_identity",
        "bad_proof",
        "directory",
        "missing_manifest",
        "checkpoint",
    ] {
        let (root, _cleanup) = fixture_root(&format!("rv-k-{scenario}"));
        let legs = vec![
            leg("AAPL", "D", "2026-09-04"),
            leg("MSFT", "D", "2026-09-04"),
        ];
        let mut st = bind(&root, &legs, None);
        st.running = true;
        st.journal.campaign = st.campaign_id.clone();
        st.cursor = "MNTS".into();
        st.daily_retries = (0..7)
            .map(|i| UsDailyRetry {
                symbol: format!("R{i}"),
                trading_date: "2026-09-04".into(),
                attempts: 2,
                retry_at: "2020-01-01T00:00:00Z".into(),
                outcome: "error".into(),
                ..Default::default()
            })
            .collect();
        st.failed_cold = vec!["ZZZ".into()];
        st.superseded_count = 3;
        st.isolated.insert(key(&legs[1]), fresh(&st, &legs[1]));
        save_update_state(&root, &st);
        let original = std::fs::read(update_state_path(&root)).unwrap();
        let manifest = Path::new(&root)
            .join("candle-store/update-campaigns")
            .join(format!("{}.json", st.frozen_work_ref));
        let manifest_bytes = std::fs::read(&manifest).unwrap();
        let dir = Path::new(&root)
            .join("candle-store/us-update-coordinates/daily")
            .join(crate::calendar_contract::hash(st.campaign_id.as_bytes()));
        match scenario {
            "missing_manifest" => std::fs::remove_file(&manifest).unwrap(),
            "checkpoint" => std::fs::write(update_state_path(&root), b"{bad").unwrap(),
            "directory" => {
                std::fs::create_dir_all(dir.parent().unwrap()).unwrap();
                std::fs::write(&dir, b"not a directory").unwrap();
            }
            _ => {
                std::fs::create_dir_all(&dir).unwrap();
                let mut item = fresh(&st, &legs[0]);
                if scenario == "bad_proof" {
                    item.state.coverage_state = Coverage::CompleteLs;
                }
                let record = serde_json::json!({"revision":1, "id":if scenario == "bad_identity" { "wrong".into() } else { key(&legs[0]) }, "item":item,
                    "errors":0,"calls":0,"done":0,"failed_legs":[],"daily_retries":[],"no_trade":[],"stopped":""});
                std::fs::write(
                    dir.join("bad.json"),
                    if scenario == "corrupt_record" {
                        "{not json".into()
                    } else {
                        record.to_string()
                    },
                )
                .unwrap();
            }
        }
        let before = std::fs::read(update_state_path(&root)).unwrap();
        let journal_before = if dir.is_dir() {
            Some(std::fs::read(dir.join("bad.json")).unwrap())
        } else {
            None
        };
        // Any provider admission is observable at this loopback listener; the
        // production entry points have usable fixture LS and gateway endpoints.
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let endpoint = format!("http://{}", listener.local_addr().unwrap());
        let mut state = engine(&root);
        Arc::get_mut(&mut state).unwrap().ls_auth =
            Some(crate::ls_rest::LsAuth::test_fixture_at(&endpoint));
        Arc::get_mut(&mut state).unwrap().gateway_internal_url = endpoint;
        let events = update_metrics::capture::Events::default();
        for _ in 0..2 {
            let status = tracing::subscriber::with_default(events.subscriber(), || {
                current_update_state(&root)
            });
            assert!(status.load_error.is_some(), "{scenario}");
            save_update_state(&root, &status); // observation cannot overwrite authority
            run_update(state.clone(), 1)
                .with_subscriber(events.subscriber())
                .await;
            run_due_daily_retries(state.clone(), 1).await;
            assert!(period_completion::run_campaign(&state, 1).await.is_err());
            assert_eq!(
                std::fs::read(update_state_path(&root)).unwrap(),
                before,
                "{scenario}: checkpoint bytes"
            );
            if let Some(bytes) = &journal_before {
                assert_eq!(&std::fs::read(dir.join("bad.json")).unwrap(), bytes);
            }
        }
        assert!(
            tokio::time::timeout(StdDuration::from_millis(10), listener.accept())
                .await
                .is_err(),
            "{scenario}: zero sends"
        );
        assert_eq!(
            events
                .0
                .lock()
                .unwrap()
                .iter()
                .filter(|e| e["event"] == "us_update_state_unavailable")
                .count(),
            1,
            "{scenario}: only the first failure alerts"
        );
        // Fixture repair preserves the campaign and all durable bookkeeping.
        if dir.is_dir() {
            std::fs::remove_file(dir.join("bad.json")).unwrap();
        } else if dir.is_file() {
            std::fs::remove_file(&dir).unwrap();
        }
        std::fs::write(&manifest, manifest_bytes).unwrap();
        std::fs::write(update_state_path(&root), &original).unwrap();
        let resumed = tracing::subscriber::with_default(events.subscriber(), || {
            checked_update_state(&root, false).unwrap()
        });
        assert!(events
            .0
            .lock()
            .unwrap()
            .iter()
            .any(|e| e["event"] == "us_update_state_recovered"));
        assert_eq!(
            serde_json::to_value(&resumed).unwrap(),
            serde_json::to_value(&st).unwrap()
        );
        println!(
            "CAL0K_FIX1 {scenario}: blocked twice, sends=0, overwrites=0, repaired load restored"
        );
    }
}

#[tokio::test]
async fn b37_legacy_kis_checkpoint_settles_without_sending_or_spending() {
    let (root, _cleanup) = fixture_root("b37-legacy-kis");
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mut state = engine(&root);
    Arc::get_mut(&mut state).unwrap().gateway_internal_url =
        format!("http://{}", listener.local_addr().unwrap());
    let leg = leg("AAPL", "D", "2026-09-04");
    let mut st = bind(&root, std::slice::from_ref(&leg), None);
    let mut item = fresh(&st, &leg);
    item.state.execution_state = Execution::KisQueued;
    item.state.coverage_state = Coverage::MissingRetryable;
    item.state.ls_attempts = 2;
    item.state.source = "ls".into();
    item.state.last_error_class = "provider_empty".into();
    item.state.last_error = "ls_no_data_without_proof: LS empty response".into();
    item.state.proof_ids = vec!["ls-empty-proof".into()];
    item.state.next_retry_at = Some((Utc::now() + Duration::days(1)).to_rfc3339());
    st.isolated.insert(key(&leg), item.clone());
    save_update_state(&root, &st);
    let mut st = checked_update_state(&root, false).unwrap();
    assert_eq!(st.isolated[&key(&leg)].state.execution_state, Execution::KisQueued);
    let mut executor = Production {
        state: &state,
        regular_target: leg.target_date.clone(),
        weekend_now: None,
    };
    let mut budget = RunBudget::new(1);
    assert_eq!(
        one(&root, &mut st, &leg, &mut executor, &mut budget, &Policy::production(1))
            .await.unwrap(),
        Disposition::Settled(false)
    );
    let reloaded = checked_update_state(&root, false).unwrap();
    let saved = &reloaded.isolated[&key(&leg)].state;
    assert_eq!(saved.execution_state, Execution::Settled);
    assert_eq!(saved.coverage_state, Coverage::MissingTerminal);
    assert_eq!((saved.ls_attempts, saved.kis_attempts, budget.used), (2, 0, 0));
    assert_eq!(saved.source, item.state.source);
    assert_eq!(saved.last_error_class, item.state.last_error_class);
    assert_eq!(saved.last_error, item.state.last_error);
    assert_eq!(saved.proof_ids, item.state.proof_ids);
    assert!(
        tokio::time::timeout(StdDuration::from_millis(30), listener.accept())
            .await
            .is_err()
    );
}

#[tokio::test]
async fn cal0k_fix1_period_journal_blocks_then_resumes_after_repair() {
    let (root, _cleanup) = fixture_root("period-journal-repair");
    let legs = vec![leg("AAPL", "D", "2026-09-04")];
    let mut daily = bind(&root, &legs, None);
    daily.execution_settled = true;
    save_update_state(&root, &daily);
    let (plan, _): (UpdatePlan, Vec<UpdateLeg>) =
        crate::candle_due::thaw_work(&root, &daily.frozen_work_ref).unwrap();
    let empty = Vec::<UpdateLeg>::new();
    let mut period = daily.clone();
    period.period_only = true;
    period.execution_settled = false;
    period.resume_pending = true;
    period.campaign_id = "period-repair".into();
    period.journal.campaign = period.campaign_id.clone();
    period.frozen_work_ref = crate::candle_due::freeze_work(&root, &(plan, &empty)).unwrap();
    let denom = period.denominator.as_mut().unwrap();
    denom.coordinates_count = 0;
    denom.coordinates_hash = crate::calendar_contract::hash(&serde_json::to_vec(&empty).unwrap());
    save_update_state(&root, &period);
    let directory =
        store_dir(&root)
            .join("us-update-coordinates/period")
            .join(crate::calendar_contract::hash(
                period.campaign_id.as_bytes(),
            ));
    std::fs::create_dir_all(&directory).unwrap();
    let bad = directory.join("bad.json");
    std::fs::write(&bad, b"{broken").unwrap();
    let before = std::fs::read(native_update_path(&root, true)).unwrap();
    let daily_before = std::fs::read(update_state_path(&root)).unwrap();
    let mut state = engine(&root);
    Arc::get_mut(&mut state).unwrap().ls_auth = Some(crate::ls_rest::LsAuth::test_fixture_at(
        "http://127.0.0.1:1",
    ));
    for _ in 0..2 {
        run_period_after_daily(&state, 1).await;
        assert_eq!(
            std::fs::read(native_update_path(&root, true)).unwrap(),
            before
        );
        assert_eq!(std::fs::read(&bad).unwrap(), b"{broken");
    }
    std::fs::remove_file(&bad).unwrap();
    run_period_after_daily(&state, 1).await;
    let after = checked_update_state(&root, true).unwrap();
    assert!(after.execution_settled);
    assert!(!after.resume_pending);
    assert_eq!(after.campaign_id, period.campaign_id);
    assert_eq!(after.frozen_work_ref, period.frozen_work_ref);
    assert_eq!(
        std::fs::read(update_state_path(&root)).unwrap(),
        daily_before
    );
}
