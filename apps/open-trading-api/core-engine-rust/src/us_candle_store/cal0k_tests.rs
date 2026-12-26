//! Offline scheduler/byte equivalence fixture; no broker endpoint is reachable.
use super::*;
use crate::us_candle_store::test_common::{hold_parser, ParserHold as ParserBlock};
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Mutex,
};

async fn with_retry_clock(future: impl Future<Output = ()>) {
    let utc = Utc::now();
    RETRY_CLOCK
        .scope((utc, tokio::time::Instant::now()), future)
        .await;
}
#[derive(Clone)]
struct Profile {
    root: String,
    parallel: bool,
    keys: Arc<AtomicUsize>,
    calls: Arc<Mutex<Vec<String>>>,
    active: Arc<AtomicUsize>,
    peak: Arc<AtomicUsize>,
    wait_for_peer_commits: usize,
    pause_before_store: bool,
    busy_first: bool,
    global_first: bool,
    exhaust_first: bool,
    transient_first: bool,
    crash_after_store: bool,
    hard_exit: bool,
    stored: Arc<tokio::sync::Notify>,
    completed: Arc<Mutex<Vec<String>>>,
    check_daily_barrier: bool,
    parser_busy_on_dispatch: bool,
    pause_collectors_on_dispatch: bool,
    parser: Arc<Mutex<Option<ParserBlock>>>,
    parser_busy_started: Arc<std::sync::atomic::AtomicBool>,
}
impl Profile {
    fn new(root: &str, keys: usize, parallel: bool) -> Self {
        Self {
            root: root.into(),
            parallel,
            keys: Arc::new(AtomicUsize::new(keys)),
            calls: Default::default(),
            active: Default::default(),
            peak: Default::default(),
            wait_for_peer_commits: 0,
            pause_before_store: false,
            busy_first: false,
            global_first: false,
            exhaust_first: false,
            transient_first: false,
            crash_after_store: false,
            hard_exit: false,
            stored: Default::default(),
            completed: Default::default(),
            check_daily_barrier: false,
            parser_busy_on_dispatch: false,
            pause_collectors_on_dispatch: false,
            parser: Default::default(),
            parser_busy_started: Default::default(),
        }
    }
}
impl Executor for Profile {
    fn fork(&self) -> Option<Self> {
        self.parallel.then(|| self.clone())
    }
    fn healthy_keys(&self, _: &str) -> Pin<Box<dyn Future<Output = usize> + Send + '_>> {
        if self.parser_busy_on_dispatch && !self.parser_busy_started.swap(true, Ordering::SeqCst) {
            *self.parser.lock().unwrap() = Some(hold_parser(&self.root));
        }
        if self.pause_collectors_on_dispatch
            && !self.parser_busy_started.swap(true, Ordering::SeqCst)
        {
            let pause = std::path::Path::new(&self.root)
                .join("candle-ingestion/collectors-paused.json");
            std::fs::create_dir_all(pause.parent().unwrap()).unwrap();
            std::fs::write(&pause, b"{}").unwrap();
        }
        Box::pin(async { self.keys.load(Ordering::SeqCst) })
    }
    fn execute<'a>(
        &'a mut self,
        leg: &'a UpdateLeg,
        provider: Provider,
        budget: &'a mut RunBudget,
        _: Option<u8>,
    ) -> Pin<Box<dyn Future<Output = Result<UpdatePeriodOutcome>> + Send + 'a>> {
        Box::pin(async move {
            if self.check_daily_barrier && leg.period == "1m" {
                assert_eq!(
                    self.completed
                        .lock()
                        .unwrap()
                        .iter()
                        .filter(|s| s.ends_with(":D"))
                        .count(),
                    2
                );
            }
            self.calls
                .lock()
                .unwrap()
                .push(format!("{}:{provider:?}", key(leg)));
            let active = self.active.fetch_add(1, Ordering::SeqCst) + 1;
            self.peak.fetch_max(active, Ordering::SeqCst);
            struct Running(Arc<AtomicUsize>);
            impl Drop for Running {
                fn drop(&mut self) {
                    self.0.fetch_sub(1, Ordering::SeqCst);
                }
            }
            let _running = Running(self.active.clone());
            let timer = update_metrics::timer(update_metrics::Phase::CoordinatorRpc);
            let first = leg.symbol.symbol == "C00";
            if first {
                // Crash/barrier fixtures wait for durable peers, not a wall-clock
                // head start that can expire before the observer is scheduled.
                tokio::time::timeout(StdDuration::from_secs(15), async {
                    while self.wait_for_peer_commits > 0
                        && parallel_update::load(&self.root, false)?.done
                            < self.wait_for_peer_commits
                    {
                        tokio::time::sleep(StdDuration::from_millis(10)).await;
                    }
                    Ok::<_, anyhow::Error>(())
                })
                .await
                .expect("peer commits did not reach the fixture barrier")?;
                if self.pause_before_store {
                    std::future::pending::<()>().await;
                }
            }
            tokio::time::sleep(StdDuration::from_millis(40)).await;
            update_metrics::coordinator(
                collection_tr(&leg.period),
                1,
                Some(25),
                Some(15),
                "success",
            );
            drop(timer);
            budget.spend_calls(1);
            update_metrics::pages(1);
            if first && self.busy_first {
                return Err(crate::series_ledger_store::StoreError::new(
                    crate::series_ledger_store::ErrorKind::GenerationBusy,
                    "fixture Busy",
                )
                .into());
            }
            if first && self.global_first {
                anyhow::bail!("status=401: fixture credential rejected");
            }
            if first
                && self.transient_first
                && self
                    .calls
                    .lock()
                    .unwrap()
                    .iter()
                    .filter(|call| call.starts_with(&key(leg)))
                    .count()
                    <= 2
            {
                anyhow::bail!("status=503: fixture temporarily unavailable");
            }
            if first && self.exhaust_first {
                anyhow::bail!("ls_no_data_without_proof: fixture empty");
            }
            let mut ts = NaiveDate::parse_from_str(&leg.target_date, "%Y-%m-%d")
                .unwrap()
                .and_hms_opt(0, 0, 0)
                .unwrap()
                .and_utc()
                .timestamp();
            if leg.period == "1m" {
                ts += 16 * 3600;
            }
            let bars = [Candle::new(ts, 100., 101., 99., 100., 1.)];
            let stored_rows = crate::candle_provenance::scope(async {
                crate::candle_provenance::capture(crate::candle_ingestion::ProviderProof {
                    provider: "ls".into(),
                    endpoint_tr: collection_tr(&leg.period).into(),
                    // Unit 2: merge_write classifies the captured raw response.
                    raw_response: CAL0K_RAW.into(),
                    response_hash: crate::candle_csv::sha(CAL0K_RAW.as_bytes()),
                    request_hash: crate::candle_csv::sha(key(leg).as_bytes()),
                    ..Default::default()
                });
                merge_write(&self.root, &leg.period, &leg.symbol.symbol, &bars).await
            })
            .await?;
            if self.hard_exit && first {
                std::process::exit(86);
            }
            if self.crash_after_store && first {
                self.stored.notify_one();
                std::future::pending::<()>().await;
            }
            self.completed
                .lock()
                .unwrap()
                .push(format!("{}:{}", leg.symbol.symbol, leg.period));
            Ok(UpdatePeriodOutcome {
                stored_rows,
                proof_ids: committed_target_proofs(
                    &self.root,
                    &leg.period,
                    &leg.symbol.symbol,
                    &leg.target_date,
                )?,
                ..Default::default()
            })
        })
    }
}
const CAL0K_RAW: &str = "{\"rsp_cd\":\"00000\",\"g3203OutBlock1\":[],\"g3204OutBlock1\":[]}";
struct Store {
    root: String,
    _owner: Arc<crate::series_ledger_store::StoreHandle>,
    _temp: crate::test_temp::TestTempDir,
}
impl Store {
    fn new() -> Self {
        let temp = crate::test_temp::TestTempDir::new("cal0k");
        let root = temp.as_str().to_owned();
        let owner = crate::series_ledger_store::test_owner(&root);
        crate::provider_bad_rows::tests::initialize(&root);
        // These are legacy-coordinate scheduler/WAL fixtures; an existing
        // legacy CSV keeps the store on `LegacyV0` (D511 only auto-initializes
        // a completely empty store).
        let anchor = std::path::Path::new(&root).join("candle-store/us/D/SEED.csv");
        std::fs::create_dir_all(anchor.parent().unwrap()).unwrap();
        std::fs::write(&anchor, "1786060800,1,2,0.5,1.5,10\n").unwrap();
        Self {
            root,
            _owner: owner,
            _temp: temp,
        }
    }
}

fn campaign(root: &str, legs: &[UpdateLeg]) -> UsUpdateState {
    let minute_symbols: Vec<_> = legs.iter()
        .filter(|leg| crate::candle_store::minute_ncnt(&leg.period).is_some())
        .map(|leg| leg.symbol.symbol.as_str())
        .collect();
    if !minute_symbols.is_empty() {
        crate::collection_targets::test_admit(root, &[], &minute_symbols);
    }
    let plan = target_plan(legs.iter().map(|l| l.symbol.clone()).collect::<Vec<_>>());
    UsUpdateState {
        campaign_id: "profile".into(),
        target_date: "2026-09-04".into(),
        frozen_work_ref: crate::candle_due::freeze_work(root, &(plan, legs)).unwrap(),
        denominator: Some(crate::candle_due::Denominator {
            coordinates_count: legs.len(),
            coordinates_hash: crate::calendar_contract::hash(&serde_json::to_vec(legs).unwrap()),
            ..Default::default()
        }),
        ..Default::default()
    }
}
fn summary(st: &UsUpdateState) -> serde_json::Value {
    let mut failures = st.failed_legs.clone();
    failures.sort();
    serde_json::json!([
        st.done,
        st.next_leg,
        st.errors,
        st.unresolved_count,
        st.execution_settled,
        st.coverage_complete,
        st.stopped_because,
        st.denominator,
        st.daily_no_trade_skips,
        st.failed_cold,
        failures
    ])
}
#[tokio::test]
async fn cal0k_profile_and_serial_parallel_bytes_denominator_summary() {
    let legs: Vec<_> = (0..24)
        .map(|i| {
            let mut leg = super::tests::leg(i);
            if i >= 12 {
                leg.period = "1m".into();
            }
            leg
        })
        .collect();
    let mut baseline = None;
    for (keys, parallel) in [(1, false), (1, true), (2, true), (4, true)] {
        let f = Store::new();
        let mut st = campaign(&f.root, &legs);
        let mut executor = Profile::new(&f.root, keys, parallel);
        let cpu_start = cpu_ms();
        let (result, metrics) = update_metrics::scope(run_inner(
            &f.root,
            &mut st,
            &legs,
            &mut executor,
            &mut RunBudget::new(0),
            &crate::us_candle_store::test_common::policy(),
        ))
        .await;
        result.unwrap();
        assert_eq!((st.done, st.next_leg), (24, 24));
        assert!(
            st.isolated.is_empty(),
            "ordinary completion is not isolation"
        );
        if parallel {
            assert_eq!(st.journal.settled.len(), 24);
        }
        assert_eq!(executor.peak.load(Ordering::SeqCst), keys);
        let bytes: Vec<_> = legs
            .iter()
            .map(|l| std::fs::read(csv_path(&f.root, &l.period, &l.symbol.symbol)).unwrap())
            .collect();
        let observed = (bytes, summary(&st));
        if let Some(expected) = &baseline {
            assert_eq!(&observed, expected);
        } else {
            baseline = Some(observed);
        }
        println!(
            "CAL0K_PROFILE keys={keys} parallel={parallel} cpu_ms={} {}",
            cpu_ms() - cpu_start,
            serde_json::to_string(&metrics).unwrap()
        );
        assert_eq!(executor.calls.lock().unwrap().len(), 24);
    }
}
#[tokio::test(start_paused = true)]
async fn cal0k_restart_uses_out_of_order_journal_and_wal_without_duplicate_send() {
    for after_store in [false, true] {
        let f = Store::new();
        let legs: Vec<_> = (0..4).map(super::tests::leg).collect();
        let mut st = campaign(&f.root, &legs);
        let mut executor = Profile::new(&f.root, 2, true);
        executor.wait_for_peer_commits = 3;
        executor.pause_before_store = !after_store;
        executor.crash_after_store = after_store;
        let notify = executor.stored.clone();
        let mut budget = RunBudget::new(0);
        let policy = crate::us_candle_store::test_common::policy();
        {
            let run = run_inner(&f.root, &mut st, &legs, &mut executor, &mut budget, &policy);
            tokio::pin!(run);
            tokio::select! {
                _ = &mut run => panic!("fixture should still own the first coordinate"),
                _ = tokio::time::sleep(StdDuration::from_secs(15)) => panic!("restart checkpoint was not observed"),
                _ = async { if after_store { notify.notified().await; } else { loop {
                    tokio::time::sleep(StdDuration::from_millis(10)).await;
                    if parallel_update::load(&f.root, false).unwrap().done == 3 { break; }
                } } } => {},
            }
        }
        let mut recovered = parallel_update::load(&f.root, false).unwrap();
        assert_eq!(
            recovered.next_leg, 0,
            "later completions cannot cross the first hole"
        );
        assert!(
            recovered.done > 0,
            "out of order journal survives without a snapshot"
        );
        assert!(chrono::DateTime::parse_from_rfc3339(&recovered.updated_at).is_ok());
        let calls_before = executor.calls.lock().unwrap().clone();
        executor.wait_for_peer_commits = 0;
        executor.pause_before_store = false;
        executor.crash_after_store = false;
        run_inner(
            &f.root,
            &mut recovered,
            &legs,
            &mut executor,
            &mut RunBudget::new(0),
            &policy,
        )
        .await
        .unwrap();
        assert_eq!((recovered.next_leg, recovered.done), (4, 4));
        let calls = executor.calls.lock().unwrap();
        for leg in &legs[1..] {
            let id = key(leg);
            assert_eq!(calls.iter().filter(|v| v.starts_with(&id)).count(), 1);
        }
        if after_store {
            assert_eq!(*calls, calls_before, "committed WAL intent cannot resend");
        }
    }
}
#[tokio::test]
async fn cal0k_busy_exhaustion_and_breaker_match_serial() {
    for mode in ["busy", "exhaust"] {
        let legs: Vec<_> = (0..4).map(super::tests::leg).collect();
        let mut baseline = None;
        for keys in [1, 2, 4] {
            let f = Store::new();
            let mut st = campaign(&f.root, &legs);
            let mut e = Profile::new(&f.root, keys, keys != 1);
            e.busy_first = mode == "busy";
            e.exhaust_first = mode == "exhaust";
            run_inner(
                &f.root,
                &mut st,
                &legs,
                &mut e,
                &mut RunBudget::new(0),
                &crate::us_candle_store::test_common::policy(),
            )
            .await
            .unwrap();
            let observed = summary(&st);
            if let Some(expected) = &baseline {
                assert_eq!(&observed, expected);
            } else {
                baseline = Some(observed);
            }
            let item = &st.isolated[&key(&legs[0])];
            assert_eq!(item.busy_retry_count, u32::from(mode == "busy"));
            assert!(item.state.next_retry_at.is_some());
        }
    }
}
#[tokio::test(start_paused = true)]
async fn usbusy_admission_once_retries_without_provider_resend() {
    let f = Store::new();
    let leg = super::tests::leg(0);
    let mut st = campaign(&f.root, std::slice::from_ref(&leg));
    let mut e = Profile::new(&f.root, 1, false);
    let calls = e.calls.clone();
    let mut budget = RunBudget::new(0);
    let parser = hold_parser(&f.root);
    let policy = crate::us_candle_store::test_common::policy();
    {
        let run = incremental::one(&f.root, &mut st, &leg, &mut e, &mut budget, &policy);
        tokio::pin!(run);
        assert!(futures::poll!(&mut run).is_pending());
        assert!(calls.lock().unwrap().is_empty());
        drop(parser);
        assert_eq!(run.await.unwrap(), incremental::Disposition::Settled(true));
    }
    assert_eq!(e.calls.lock().unwrap().len(), 1);
    assert_eq!(budget.used, 1);
    assert!(st.isolated.is_empty());
}

#[tokio::test]
async fn usbusy_persistent_admission_isolates_and_replays_coordinate() {
    let f = Store::new();
    let leg = super::tests::leg(0);
    let mut st = campaign(&f.root, std::slice::from_ref(&leg));
    let denominator = st.denominator.clone();
    let frozen = st.frozen_work_ref.clone();
    let mut e = Profile::new(&f.root, 1, false);
    let mut budget = RunBudget::new(0);
    let parser = hold_parser(&f.root);
    assert_eq!(
        incremental::one(
            &f.root,
            &mut st,
            &leg,
            &mut e,
            &mut budget,
            &crate::us_candle_store::test_common::policy()
        )
        .await
        .unwrap(),
        incremental::Disposition::Settled(false)
    );
    assert!(e.calls.lock().unwrap().is_empty());
    assert_eq!(budget.used, 0);
    assert!(!csv_path(&f.root, &leg.period, &leg.symbol.symbol).exists());
    let item = &st.isolated[&key(&leg)];
    assert_eq!(
        item.state.coverage_state,
        crate::candle_store::UpdateCoverageState::MissingRetryable
    );
    assert_eq!(item.state.last_error_class, "generation_busy");
    assert_eq!(item.state.ls_attempts, 0);
    assert_eq!(item.state.kis_attempts, 0);
    assert_eq!(
        serde_json::to_value(&st.denominator).unwrap(),
        serde_json::to_value(&denominator).unwrap()
    );
    assert_eq!(st.frozen_work_ref, frozen);
    drop(parser);
    // Reopen the durable retry on the next campaign entry, without replacing
    // its frozen work or inventing another provider request.
    let mut recovered = parallel_update::load(&f.root, false).unwrap();
    recovered
        .isolated
        .get_mut(&key(&leg))
        .unwrap()
        .state
        .next_retry_at = Some((Utc::now() - Duration::seconds(1)).to_rfc3339());
    incremental::persist(&f.root, &mut recovered, &budget).unwrap();
    run_inner(
        &f.root,
        &mut recovered,
        &[],
        &mut e,
        &mut budget,
        &crate::us_candle_store::test_common::policy(),
    )
    .await
    .unwrap();
    assert_eq!(e.calls.lock().unwrap().len(), 1);
    assert_eq!(budget.used, 1);
    assert_eq!(
        serde_json::to_value(&recovered.denominator).unwrap(),
        serde_json::to_value(&denominator).unwrap()
    );
    assert_eq!(recovered.frozen_work_ref, frozen);
}

#[tokio::test]
async fn usbusy_admission_preserves_interrupted_provider_intent() {
    let f = Store::new();
    let leg = super::tests::leg(0);
    let mut st = campaign(&f.root, std::slice::from_ref(&leg));
    let mut item = incremental::fresh(&st, &leg);
    item.state.execution_state = crate::candle_store::UpdateExecutionState::LsInflight;
    item.state.commit_intent = Some("interrupted-intent".into());
    item.state.ls_attempts = 1;
    st.inflight = Some(item);
    let mut e = Profile::new(&f.root, 1, false);
    let mut budget = RunBudget::new(0);
    let _parser = hold_parser(&f.root);
    assert_eq!(
        incremental::one(
            &f.root,
            &mut st,
            &leg,
            &mut e,
            &mut budget,
            &crate::us_candle_store::test_common::policy()
        )
        .await
        .unwrap(),
        incremental::Disposition::Settled(false)
    );
    let held = &st.isolated[&key(&leg)];
    assert_eq!(
        held.state.execution_state,
        crate::candle_store::UpdateExecutionState::LsInflight
    );
    assert_eq!(
        held.state.commit_intent.as_deref(),
        Some("interrupted-intent")
    );
    assert_eq!(held.state.ls_attempts, 1);
    assert!(e.calls.lock().unwrap().is_empty());
    assert_eq!(budget.used, 0);
}

#[tokio::test]
async fn usbusy_non_busy_admission_error_keeps_inflight_intent() {
    let f = Store::new();
    let leg = super::tests::leg(0);
    let mut st = campaign(&f.root, std::slice::from_ref(&leg));
    let mut item = incremental::fresh(&st, &leg);
    item.state.execution_state = crate::candle_store::UpdateExecutionState::LsInflight;
    item.state.commit_intent = Some("durable-intent".into());
    st.inflight = Some(item);
    f._owner
        .block_startup_writes("fixture storage error".into());
    let mut e = Profile::new(&f.root, 1, false);
    let mut budget = RunBudget::new(0);
    let result = incremental::one(
        &f.root,
        &mut st,
        &leg,
        &mut e,
        &mut budget,
        &crate::us_candle_store::test_common::policy(),
    )
    .await;
    assert!(result.is_err());
    assert_eq!(
        st.inflight.as_ref().unwrap().state.commit_intent.as_deref(),
        Some("durable-intent")
    );
    assert!(e.calls.lock().unwrap().is_empty());
    assert_eq!(budget.used, 0);
}

#[tokio::test(start_paused = true)]
async fn usbusy_four_parallel_workers_isolate_without_duplicate_writes() {
    let f = Store::new();
    let legs: Vec<_> = (0..4).map(super::tests::leg).collect();
    let mut st = campaign(&f.root, &legs);
    let denominator = st.denominator.clone();
    let frozen = st.frozen_work_ref.clone();
    let mut e = Profile::new(&f.root, 4, true);
    e.parser_busy_on_dispatch = true;
    let mut budget = RunBudget::new(0);
    run_inner(
        &f.root,
        &mut st,
        &legs,
        &mut e,
        &mut budget,
        &crate::us_candle_store::test_common::policy(),
    )
    .await
    .unwrap();
    assert_eq!((st.next_leg, st.done, st.errors), (4, 0, 4));
    assert_eq!(st.stopped_because, "partial_failures");
    assert!(e.calls.lock().unwrap().is_empty());
    assert_eq!(budget.used, 0);
    assert_eq!(
        serde_json::to_value(&st.denominator).unwrap(),
        serde_json::to_value(&denominator).unwrap()
    );
    assert_eq!(st.frozen_work_ref, frozen);
    for leg in &legs {
        let item = &st.isolated[&key(leg)];
        assert_eq!(
            item.state.coverage_state,
            crate::candle_store::UpdateCoverageState::MissingRetryable
        );
        assert!(!csv_path(&f.root, &leg.period, &leg.symbol.symbol).exists());
    }
    let mut recovered = parallel_update::load(&f.root, false).unwrap();
    for item in recovered.isolated.values_mut() {
        item.state.next_retry_at = Some((Utc::now() - Duration::seconds(1)).to_rfc3339());
    }
    drop(e.parser.lock().unwrap().take());
    for leg in &legs {
        assert_eq!(
            incremental::one(
                &f.root,
                &mut recovered,
                leg,
                &mut e,
                &mut budget,
                &crate::us_candle_store::test_common::policy()
            )
            .await
            .unwrap(),
            incremental::Disposition::Settled(true)
        );
    }
    let calls = e.calls.lock().unwrap();
    assert_eq!(calls.len(), 4);
    for leg in &legs {
        assert_eq!(
            calls
                .iter()
                .filter(|call| call.starts_with(&key(leg)))
                .count(),
            1
        );
        assert_eq!(
            crate::candle_csv::read(&csv_path(&f.root, &leg.period, &leg.symbol.symbol))
                .unwrap()
                .len(),
            1
        );
    }
}

#[tokio::test(start_paused = true)]
async fn usbusy_two_parallel_workers_continue_after_simultaneous_busy() {
    let f = Store::new();
    let legs: Vec<_> = (0..2).map(super::tests::leg).collect();
    let mut st = campaign(&f.root, &legs);
    let mut e = Profile::new(&f.root, 2, true);
    e.parser_busy_on_dispatch = true;
    let parser = e.parser.clone();
    let calls = e.calls.clone();
    let mut budget = RunBudget::new(0);
    let policy = crate::us_candle_store::test_common::policy();
    {
        let run = run_inner(&f.root, &mut st, &legs, &mut e, &mut budget, &policy);
        tokio::pin!(run);
        // Paused Tokio time keeps both workers in their first admission wait,
        // even if filesystem work or host scheduling takes longer than 650ms.
        assert!(futures::poll!(&mut run).is_pending());
        assert!(parser.lock().unwrap().is_some());
        assert!(calls.lock().unwrap().is_empty());
        let ticket = collection_gate::Ticket::new(&f.root, "D");
        assert!(
            ticket.enter(2).is_none(),
            "both worker slots must be occupied"
        );
        drop(ticket);
        drop(parser.lock().unwrap().take());
        run.await.unwrap();
    }
    assert_eq!((st.next_leg, st.done, st.errors), (2, 2, 0));
    assert_eq!(st.stopped_because, "finished");
    assert!(st.isolated.is_empty());
    assert_eq!(budget.used, 2);
    let calls = e.calls.lock().unwrap();
    assert_eq!(calls.len(), 2);
    for leg in &legs {
        assert_eq!(
            calls
                .iter()
                .filter(|call| call.starts_with(&key(leg)))
                .count(),
            1
        );
        assert_eq!(
            crate::candle_csv::read(&csv_path(&f.root, &leg.period, &leg.symbol.symbol))
                .unwrap()
                .len(),
            1
        );
    }
}
#[tokio::test(start_paused = true)]
async fn cal0k_health_zero_one_two_and_fifo_cancel() {
    let f = Store::new();
    let legs: Vec<_> = (0..8).map(super::tests::leg).collect();
    let mut st = campaign(&f.root, &legs);
    let mut e = Profile::new(&f.root, 0, true);
    let keys = e.keys.clone();
    let calls = e.calls.clone();
    let control = async {
        tokio::time::sleep(StdDuration::from_millis(80)).await;
        assert!(calls.lock().unwrap().is_empty());
        keys.store(1, Ordering::SeqCst);
        tokio::time::sleep(StdDuration::from_millis(1050)).await;
        keys.store(2, Ordering::SeqCst);
    };
    let mut budget = RunBudget::new(0);
    let policy = crate::us_candle_store::test_common::policy();
    let (result, ()) = tokio::join!(
        run_inner(&f.root, &mut st, &legs, &mut e, &mut budget, &policy),
        control
    );
    result.unwrap();
    assert_eq!(st.done, 8);
    assert_eq!(e.peak.load(Ordering::SeqCst), 2);
    let a = collection_gate::Ticket::new(&f.root, "D");
    let b = collection_gate::Ticket::new(&f.root, "D");
    assert!(b.enter(2).is_none());
    drop(a);
    let slot = b.enter(1).unwrap();
    let c = collection_gate::Ticket::new(&f.root, "D");
    assert!(c.enter(0).is_none());
    assert!(c.enter(1).is_none());
    drop(slot);
    assert!(c.enter(1).is_some());
}

fn cpu_ms() -> u64 {
    let stat = std::fs::read_to_string("/proc/self/stat").unwrap();
    let fields: Vec<_> = stat
        .rsplit_once(')')
        .unwrap()
        .1
        .split_whitespace()
        .collect();
    let ticks: u64 = fields[11].parse::<u64>().unwrap() + fields[12].parse::<u64>().unwrap();
    // Linux reports these fields in USER_HZ (sysconf), independently of wall TZ.
    let hz = unsafe { libc::sysconf(libc::_SC_CLK_TCK) } as u64;
    ticks * 1000 / hz
}
#[tokio::test]
async fn cal0k_parallel_breaker_and_shared_finite_budget_are_bounded() {
    for max in [0, 5] {
        let f = Store::new();
        let legs: Vec<_> = (0..20).map(super::tests::leg).collect();
        let mut st = campaign(&f.root, &legs);
        let mut e = Profile::new(&f.root, 4, true);
        e.global_first = max == 0;
        let mut budget = RunBudget::new(max);
        run_inner(
            &f.root,
            &mut st,
            &legs,
            &mut e,
            &mut budget,
            &crate::us_candle_store::test_common::policy(),
        )
        .await
        .unwrap();
        if max == 0 {
            assert_eq!(st.stopped_because, "provider_breaker");
            assert!(e.calls.lock().unwrap().len() <= 4);
            assert!(e.calls.lock().unwrap().iter().all(|v| !v.ends_with("Kis")));
        } else {
            assert_eq!(budget.used, 5);
            assert_eq!(budget.remaining, 0);
            assert_eq!(st.done, 5);
        }
        assert!(!st.execution_settled);
        assert_eq!(st.denominator.as_ref().unwrap().coordinates_count, 20);
    }
}
#[tokio::test]
async fn cal0k_period_exhaustion_legacy_normalization_and_supersession() {
    let f = Store::new();
    let mut legs: Vec<_> = (0..4).map(super::tests::leg).collect();
    for leg in &mut legs {
        leg.period = "W".into();
        leg.bucket_id = "2026-W36".into();
        leg.completion = Some(crate::candle_store::period_completion::PeriodCompletion {
            calendar_start: None,
            start: "2026-09-01".into(),
            end: "2026-09-04".into(),
            allowed: ["2026-W36".into()].into(),
            missing: ["2026-W36".into()].into(),
        });
    }
    let mut st = campaign(&f.root, &legs);
    st.period_only = true;
    let mut e = Profile::new(&f.root, 2, true);
    e.exhaust_first = true;
    run_inner(
        &f.root,
        &mut st,
        &legs,
        &mut e,
        &mut RunBudget::new(0),
        &crate::us_candle_store::test_common::policy(),
    )
    .await
    .unwrap();
    assert_eq!(st.period_exhausted.len(), 1);
    assert_eq!(st.done, 3);
    assert_eq!(period_update_state(&f.root).period_exhausted.len(), 1);
    let mut legacy: Vec<_> = (0..4).map(super::tests::leg).collect();
    for leg in &mut legacy {
        leg.target_date.clear();
        leg.bucket_id.clear();
    }
    let mut st = campaign(&f.root, &legacy);
    st.campaign_id = "legacy".into();
    e.exhaust_first = false;
    run_inner(
        &f.root,
        &mut st,
        &legacy,
        &mut e,
        &mut RunBudget::new(0),
        &crate::us_candle_store::test_common::policy(),
    )
    .await
    .unwrap();
    assert_eq!(st.done, 4);
    assert!(st.journal.settled.keys().all(|k| k.contains("2026-09-04")));
    let before = std::fs::read(csv_path(&f.root, "D", "C00")).unwrap();
    st.execution_settled = false;
    st.resume_pending = true;
    let now = chrono::DateTime::parse_from_rfc3339("2026-09-28T20:00:00Z")
        .unwrap()
        .with_timezone(&Utc);
    assert!(!prepare_daily_target(&f.root, &mut st, true, now).unwrap());
    assert_eq!(st.last_superseded.as_ref().unwrap().done, 4);
    assert_eq!(st.target_date, "2026-09-25");
    assert_eq!(st.next_leg, 0);
    assert_eq!(
        std::fs::read(csv_path(&f.root, "D", "C00")).unwrap(),
        before
    );
    assert!(prepare_daily_target(&f.root, &mut st, true, now).unwrap());
    assert_eq!(st.superseded_count, 1);
}

#[tokio::test]
async fn cal0k_slow_daily_finishes_before_minute_stage() {
    let f = Store::new();
    let mut legs: Vec<_> = (0..4).map(super::tests::leg).collect();
    for leg in &mut legs[2..] {
        leg.period = "1m".into();
    }
    let mut st = campaign(&f.root, &legs);
    let mut e = Profile::new(&f.root, 4, true);
    e.wait_for_peer_commits = 1;
    e.check_daily_barrier = true;
    run_inner(
        &f.root,
        &mut st,
        &legs,
        &mut e,
        &mut RunBudget::new(0),
        &crate::us_candle_store::test_common::policy(),
    )
    .await
    .unwrap();
    assert_eq!(st.done, 4);
}

#[tokio::test]
async fn cal0k_checkpoint_write_amplification_with_carried_isolations() {
    let mut measured = Vec::new();
    for parallel in [false, true] {
        let f = Store::new();
        let legs: Vec<_> = (0..24).map(super::tests::leg).collect();
        let mut st = campaign(&f.root, &legs);
        for i in 100..228 {
            let leg = super::tests::leg(i);
            let mut item = fresh(&st, &leg);
            item.state.execution_state = Execution::Settled;
            item.state.was_isolated = true;
            item.state.next_retry_at = Some("2099-01-01T00:00:00Z".into());
            st.isolated.insert(key(&leg), item);
        }
        let mut e = Profile::new(&f.root, 2, parallel);
        let cpu = cpu_ms();
        let (result, metrics) = update_metrics::scope(run_inner(
            &f.root,
            &mut st,
            &legs,
            &mut e,
            &mut RunBudget::new(0),
            &crate::us_candle_store::test_common::policy(),
        ))
        .await;
        result.unwrap();
        assert_eq!(st.done, 24);
        assert_eq!(st.unresolved_count, 128);
        println!(
            "CAL0K_WRITES parallel={parallel} carry=128 cpu_ms={} {}",
            cpu_ms() - cpu,
            serde_json::to_string(&metrics).unwrap()
        );
        measured.push(metrics.checkpoint_bytes);
    }
    assert!(
        measured[1] * 3 < measured[0],
        "coordinate records must avoid rewriting the carried map on each intent"
    );
}

#[tokio::test(start_paused = true)]
#[ignore = "CAL-0k subprocess helper; invoked by hard-restart test"]
async fn cal0k_crash_child() {
    let root = std::env::var("CAL0K_CRASH_ROOT").expect("subprocess fixture root");
    let _owner = crate::series_ledger_store::test_owner(&root);
    let legs: Vec<_> = (0..4).map(super::tests::leg).collect();
    let mut st = campaign(&root, &legs);
    let mut e = Profile::new(&root, 2, true);
    e.wait_for_peer_commits = 3;
    e.hard_exit = true;
    run_inner(
        &root,
        &mut st,
        &legs,
        &mut e,
        &mut RunBudget::new(0),
        &crate::us_candle_store::test_common::policy(),
    )
    .await
    .unwrap();
    panic!("fixture did not exit at the WAL/checkpoint gap");
}
#[tokio::test(start_paused = true)]
async fn cal0k_hard_process_restart_has_zero_duplicate_sends() {
    let root_dir = crate::test_temp::TestTempDir::new("cal0k-hard");
    let root = root_dir.as_str().to_owned();
    // Child and parent share this legacy-coordinate fixture; the anchor keeps
    // the store on `LegacyV0` across the subprocess boundary.
    let anchor = root_dir.to_path_buf().join("candle-store/us/D/SEED.csv");
    std::fs::create_dir_all(anchor.parent().unwrap()).unwrap();
    std::fs::write(&anchor, "1786060800,1,2,0.5,1.5,10\n").unwrap();
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "us_candle_store::incremental::cal0k_tests::cal0k_crash_child",
            "--ignored",
            "--nocapture",
        ])
        .env("CAL0K_CRASH_ROOT", &root)
        .output()
        .unwrap();
    assert_eq!(
        output.status.code(),
        Some(86),
        "{}",
        String::from_utf8_lossy(&output.stdout)
    );
    let _owner = crate::series_ledger_store::test_owner(&root);
    let legs: Vec<_> = (0..4).map(super::tests::leg).collect();
    let mut st = parallel_update::load(&root, false).unwrap();
    assert_eq!((st.done, st.next_leg), (3, 0));
    let saved: Vec<_> = legs
        .iter()
        .map(|l| std::fs::read(csv_path(&root, &l.period, &l.symbol.symbol)).unwrap())
        .collect();
    let mut e = Profile::new(&root, 0, true);
    tokio::time::timeout(
        StdDuration::from_secs(3),
        run_inner(
            &root,
            &mut st,
            &legs,
            &mut e,
            &mut RunBudget::new(0),
            &crate::us_candle_store::test_common::policy(),
        ),
    )
    .await
    .expect("committed WAL recovery cannot wait for healthy keys")
    .unwrap();
    assert_eq!((st.done, st.next_leg), (4, 4));
    assert!(e.calls.lock().unwrap().is_empty());
    for (l, bytes) in legs.iter().zip(saved) {
        assert_eq!(
            std::fs::read(csv_path(&root, &l.period, &l.symbol.symbol)).unwrap(),
            bytes
        );
    }
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn cal0k_fix1_12k_poll_reads_and_cached_corruption() {
    // READ_CACHE holds four roots process-wide. Other tests may evict this
    // fixture between warm-cache measurements; use the existing subprocess
    // pattern so the I/O assertions measure this root's updates, not eviction.
    if std::env::var("CAL0K_CACHE_CHILD").as_deref() != Ok("1") {
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "us_candle_store::incremental::cal0k_tests::cal0k_fix1_12k_poll_reads_and_cached_corruption",
                "--nocapture",
            ])
            .env("CAL0K_CACHE_CHILD", "1")
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success()
                && stdout.lines().any(|line| line == "running 1 test")
                && stdout.lines().any(|line| line.starts_with(
                    "test result: ok. 1 passed; 0 failed; 0 ignored;"
                )),
            "cache fixture child failed: {}\n{}",
            stdout,
            String::from_utf8_lossy(&output.stderr)
        );
        return;
    }
    let f = Store::new();
    let legs: Vec<_> = (0..12_000).map(super::tests::leg).collect();
    let mut st = campaign(&f.root, &legs);
    st.journal.campaign = st.campaign_id.clone();
    st.journal.revision = 12_000;
    save_update_state(&f.root, &st);
    let directory = store_dir(&f.root)
        .join("us-update-coordinates/daily")
        .join(crate::calendar_contract::hash(st.campaign_id.as_bytes()));
    std::fs::create_dir_all(&directory).unwrap();
    for (index, leg) in legs.iter().enumerate() {
        let body = serde_json::json!({
            "revision": index + 1, "id": key(leg), "item": fresh(&st, leg),
            "errors": 0, "calls": 0, "done": 0, "failed_legs": [],
            "daily_retries": [], "no_trade": [], "stopped": ""
        });
        std::fs::write(directory.join(format!("{index}.json")), body.to_string()).unwrap();
    }
    let mut cold = parallel_update::LoadIo::default();
    parallel_update::load_measured(&f.root, false, &mut cold).unwrap();
    assert_eq!((cold.file_reads, cold.record_reads), (12_002, 12_000));
    for poll in 1..=3 {
        let mut io = parallel_update::LoadIo::default();
        parallel_update::load_measured(&f.root, false, &mut io).unwrap();
        println!("CAL0K_FIX1_12K poll={poll} {io:?}");
        assert_eq!(
            (io.file_reads, io.record_reads, io.record_stats),
            (2, 0, 12_000)
        );
    }
    let path = directory.join("0.json");
    let mut record: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    record["revision"] = 12_001.into();
    record["errors"] = 1.into();
    crate::backfill_util::write_atomic(&path, &record.to_string()).unwrap();
    let mut changed = parallel_update::LoadIo::default();
    let recovered = parallel_update::load_measured(&f.root, false, &mut changed).unwrap();
    assert_eq!(recovered.errors, 1);
    assert_eq!((changed.file_reads, changed.record_reads), (3, 1));
    println!("CAL0K_FIX1_12K cold={cold:?} one_changed={changed:?}");
    // In-place corruption of a cached file, even with identical byte length.
    let bytes = std::fs::read(&path).unwrap();
    std::fs::write(&path, vec![b'x'; bytes.len()]).unwrap();
    assert!(parallel_update::load(&f.root, false).is_err());
    std::fs::write(&path, bytes).unwrap();
    assert_eq!(parallel_update::load(&f.root, false).unwrap().errors, 1);
}

// Astra R1 counterexamples retained as offline regressions.
#[tokio::test(start_paused = true)]
async fn review_usbusy_resume_uses_frozen_campaign_dispatch() {
    let f = Store::new();
    let legs: Vec<_> = (0..8).map(super::tests::leg).collect();
    let mut st = campaign(&f.root, &legs);
    let mut e = Profile::new(&f.root, 4, true);
    e.parser_busy_on_dispatch = true;
    let keys = e.keys.clone();
    let policy = crate::us_candle_store::test_common::policy();
    let mut budget = RunBudget::new(0);
    {
        let run = run_inner(&f.root, &mut st, &legs, &mut e, &mut budget, &policy);
        tokio::pin!(run);
        assert!(futures::poll!(&mut run).is_pending());
        // Admit exactly the first wave; interrupt after its durable isolation.
        // No wall-clock deadline can expire before those workers are dispatched.
        keys.store(0, Ordering::SeqCst);
        tokio::select! {
            _ = &mut run => panic!("remaining frozen members must wait for healthy keys"),
            _ = tokio::time::sleep(StdDuration::from_secs(15)) => panic!("Busy isolation checkpoint was not observed"),
            _ = async {
                loop {
                    if parallel_update::load(&f.root, false).unwrap().errors == 4 {
                        break;
                    }
                    tokio::time::sleep(StdDuration::from_millis(100)).await;
                }
            } => {}
        }
    }
    let mut recovered = parallel_update::load(&f.root, false).unwrap();
    assert_eq!(
        (recovered.next_leg, recovered.done, recovered.errors),
        (4, 0, 4)
    );
    assert!(e.calls.lock().unwrap().is_empty());
    assert!(recovered.resume_pending && !recovered.execution_settled);
    for item in recovered.isolated.values_mut() {
        item.state.next_retry_at = Some((Utc::now() - Duration::seconds(1)).to_rfc3339());
    }
    drop(e.parser.lock().unwrap().take());
    keys.store(4, Ordering::SeqCst);
    // The real resume path thaws this same manifest, not [] or direct one().
    let (_, frozen_legs): (UpdatePlan, Vec<UpdateLeg>) =
        crate::candle_due::thaw_work(&f.root, &recovered.frozen_work_ref).unwrap();
    run_inner(
        &f.root,
        &mut recovered,
        &frozen_legs,
        &mut e,
        &mut RunBudget::new(0),
        &crate::us_candle_store::test_common::policy(),
    )
    .await
    .unwrap();
    eprintln!(
        "resume calls={} next_leg={} unresolved={} settled={:?}",
        e.calls.lock().unwrap().len(),
        recovered.next_leg,
        recovered.unresolved_count,
        recovered.journal.settled
    );
    assert_eq!(
        e.calls.lock().unwrap().len(),
        8,
        "due Busy coordinates must be selected by campaign resume"
    );
}

#[tokio::test]
async fn review_usbusy_admission_keeps_exhausted_ls_budget() {
    let f = Store::new();
    let leg = super::tests::leg(0);
    let mut st = campaign(&f.root, std::slice::from_ref(&leg));
    let mut item = incremental::fresh(&st, &leg);
    item.state.execution_state = crate::candle_store::UpdateExecutionState::KisQueued;
    item.state.ls_attempts = 3;
    item.state.was_isolated = true;
    st.isolated.insert(key(&leg), item);
    let mut e = Profile::new(&f.root, 1, false);
    let mut budget = RunBudget::new(0);
    let parser = hold_parser(&f.root);
    incremental::one(
        &f.root,
        &mut st,
        &leg,
        &mut e,
        &mut budget,
        &crate::us_candle_store::test_common::policy(),
    )
    .await
    .unwrap();
    assert_eq!(budget.used, 0);
    assert_eq!(st.isolated[&key(&leg)].state.ls_attempts, 3);
    drop(parser);
    st.isolated.get_mut(&key(&leg)).unwrap().state.next_retry_at =
        Some((Utc::now() - Duration::seconds(1)).to_rfc3339());
    incremental::one(
        &f.root,
        &mut st,
        &leg,
        &mut e,
        &mut budget,
        &crate::us_candle_store::test_common::policy(),
    )
    .await
    .unwrap();
    eprintln!("provider calls after Busy: {:?}", e.calls.lock().unwrap());
    assert!(
        e.calls.lock().unwrap().is_empty(),
        "writer contention must not reset exhausted LS attempts and resend LS"
    );
}

#[tokio::test(start_paused = true)]
async fn review_usbusy_period_entry_retries_one_busy() {
    let f = Store::new();
    let state = review_usbusy_engine(&f);
    let parser = hold_parser(&f.root);
    let run = period_completion::run_campaign(&state, 0);
    tokio::pin!(run);
    assert!(futures::poll!(&mut run).is_pending());
    drop(parser);
    let result = run.await;
    eprintln!("period entry: {result:?}");
    assert!(
        !result.unwrap_err().chain().any(|e| e
            .downcast_ref::<crate::series_ledger_store::StoreError>()
            .is_some_and(|e| e.kind == crate::series_ledger_store::ErrorKind::GenerationBusy)),
        "one transient Busy must be retried before failing period campaign admission"
    );
}

fn review_usbusy_engine(f: &Store) -> Arc<EngineState> {
    Arc::new(EngineState {
        candles: crate::candle::CandleStore::new(),
        historical_candles: crate::historical_reader::HistoricalCandleCache::new(),

        http: reqwest::Client::new(),

        ls_auth: None,
        candle_ingestion: Arc::new(
            crate::candle_ingestion::CandleIngestionService::open(&f.root).unwrap(),
        ),
        data_root: f.root.clone(),
        gateway_internal_url: "http://127.0.0.1:1".into(),

        backtest_jobs: crate::backtester::JobStore::new(),
    })
}

#[tokio::test(start_paused = true)]
async fn review_usbusy_manual_preflight_retries_and_bounds_persistent_busy() {
    let _update_gate = crate::test_update_gate::us().await;
    let f = Store::new();
    let mut state = review_usbusy_engine(&f);
    let descriptor = crate::ingestion_coordinates::RetryDescriptor {
        owner: "us_period_incremental".into(),
        campaign: "fixture".into(),
        coordinate_id: "fixture".into(),
        revision: "fixture".into(),
        native_key: "fixture".into(),
        target_date: "2026-09-04".into(),
        venue: "regular".into(),
        symbol: "C00".into(),
        timeframe: "W".into(),
        bucket_id: "2026-W36".into(),
        listing_exchange: Some("NAS".into()),
        attempts_ls: 3,
        attempts_kis: 1,
        not_before: None,
        execution_state: "settled".into(),
        coverage_state: "missing_terminal".into(),
        error_class: "provider_response_invalid".into(),
        request_binding: serde_json::json!({}),
    };
    let at = chrono::DateTime::parse_from_rfc3339("2026-10-02T22:00:00Z")
        .unwrap()
        .with_timezone(&Utc);
    assert_eq!(
        manual_retry_preflight_at(&state, &descriptor, at).await.unwrap_err().to_string(),
        "provider_unavailable"
    );
    Arc::get_mut(&mut state).unwrap().ls_auth =
        Some(crate::ls_rest::LsAuth::test_fixture_at("http://127.0.0.1:1"));
    for transient in [true, false] {
        let parser = hold_parser(&f.root);
        let run = manual_retry_preflight_at(&state, &descriptor, at);
        tokio::pin!(run);
        assert!(futures::poll!(&mut run).is_pending());
        if transient {
            drop(parser);
            let result = run.await;
            assert!(result.is_ok(), "transient preflight Busy: {result:?}");
        } else {
            assert_eq!(run.await.unwrap_err().to_string(), "storage_unavailable");
            drop(parser);
        }
        assert!(!native_update_path(&f.root, true).exists());
    }
}

#[tokio::test]
async fn review_usbusy_preserves_provider_wait_states_and_reservations() {
    use crate::candle_store::UpdateExecutionState as Execution;
    for phase in [
        Execution::Queued,
        Execution::LsRetryWait,
        Execution::LsInflight,
        Execution::KisQueued,
        Execution::KisRetryWait,
        Execution::KisInflight,
    ] {
        let f = Store::new();
        let leg = super::tests::leg(0);
        let mut st = campaign(&f.root, std::slice::from_ref(&leg));
        let mut item = incremental::fresh(&st, &leg);
        item.state.execution_state = phase;
        item.state.ls_attempts = 2;
        item.state.kis_attempts = 1;
        item.state.last_error_class = "provider_transient".into();
        item.state.last_error = "LS response status=503".into();
        item.state.proof_ids = vec!["ls-transient-proof".into()];
        item.state.next_retry_at = Some("2020-01-01T00:00:00Z".into());
        item.state.manual_retry_id = Some("fixture-command".into());
        item.state.manual_retry_ls_remaining = Some(8);
        item.state.manual_retry_kis_remaining = Some(2);
        item.state.manual_retry_total_remaining = Some(10);
        item.state.commit_intent = Some("uncommitted-fixture".into());
        let before = serde_json::to_value(&item.state).unwrap();
        st.isolated.insert(key(&leg), item);
        let mut e = Profile::new(&f.root, 1, false);
        let mut budget = RunBudget::new(10);
        let parser = hold_parser(&f.root);
        incremental::one(
            &f.root,
            &mut st,
            &leg,
            &mut e,
            &mut budget,
            &crate::us_candle_store::test_common::policy(),
        )
        .await
        .unwrap();
        assert!(e.calls.lock().unwrap().is_empty());
        assert_eq!((budget.used, budget.remaining), (0, 10));
        let mut recovered = parallel_update::load(&f.root, false).unwrap();
        let item = recovered.isolated.get_mut(&key(&leg)).unwrap();
        let after = serde_json::to_value(&item.state).unwrap();
        for field in [
            "execution_state",
            "ls_attempts",
            "kis_attempts",
            "commit_intent",
            "last_error",
            "proof_ids",
            "manual_retry_ls_remaining",
            "manual_retry_kis_remaining",
            "manual_retry_total_remaining",
        ] {
            assert_eq!(after[field], before[field], "{phase:?}: {field}");
        }
        assert_eq!(
            item.busy_provider_error.as_deref(),
            Some("provider_transient")
        );
        assert_eq!(
            item.busy_provider_retry_at.as_deref(),
            Some("2020-01-01T00:00:00Z")
        );
        drop(parser);
        item.state.next_retry_at = Some("2020-01-01T00:00:00Z".into());
        incremental::one(
            &f.root,
            &mut recovered,
            &leg,
            &mut e,
            &mut budget,
            &crate::us_candle_store::test_common::policy(),
        )
        .await
        .unwrap();
        let calls = e.calls.lock().unwrap();
        let kis = matches!(
            phase,
            Execution::KisQueued | Execution::KisRetryWait | Execution::KisInflight
        );
        assert_eq!(calls.len(), usize::from(!kis), "{phase:?}");
        assert!(calls.iter().all(|c| c.ends_with(":Ls")));
        let saved = &recovered.isolated[&key(&leg)].state;
        if kis {
            assert_eq!(saved.execution_state, Execution::Settled);
            assert_eq!(saved.coverage_state, crate::candle_store::UpdateCoverageState::MissingTerminal);
            assert_eq!(saved.last_error_class, "provider_transient");
            assert_eq!(saved.last_error, "LS response status=503");
            assert_eq!(saved.proof_ids, ["ls-transient-proof"]);
            assert_eq!(saved.manual_retry_total_remaining, Some(10));
        }
        assert_eq!(saved.ls_attempts, 2 + u32::from(!kis));
        assert_eq!(saved.kis_attempts, 1); // historical reservation retained; no new KIS call
    }
}

#[tokio::test]
async fn review_usbusy_serial_and_period_frozen_members_retry_once() {
    for period in ["D", "W", "M", "Y"] {
        let f = Store::new();
        let mut leg = super::tests::leg(0);
        leg.period = period.into();
        let legs = [leg];
        let mut st = campaign(&f.root, &legs);
        let denominator = serde_json::to_value(&st.denominator).unwrap();
        let manifest = st.frozen_work_ref.clone();
        let mut e = Profile::new(&f.root, 1, false);
        e.busy_first = true;
        run_inner(
            &f.root,
            &mut st,
            &legs,
            &mut e,
            &mut RunBudget::new(10),
            &crate::us_candle_store::test_common::policy(),
        )
        .await
        .unwrap();
        assert_eq!((st.next_leg, st.done), (1, 0), "{period}");
        assert!(
            st.resume_pending,
            "{period}: visited Busy remains resumable"
        );
        let mut recovered = parallel_update::load(&f.root, false).unwrap();
        recovered
            .isolated
            .get_mut(&key(&legs[0]))
            .unwrap()
            .state
            .next_retry_at = Some("2020-01-01T00:00:00Z".into());
        e.busy_first = false;
        let (_, frozen): (UpdatePlan, Vec<UpdateLeg>) =
            crate::candle_due::thaw_work(&f.root, &manifest).unwrap();
        run_inner(
            &f.root,
            &mut recovered,
            &frozen,
            &mut e,
            &mut RunBudget::new(10),
            &crate::us_candle_store::test_common::policy(),
        )
        .await
        .unwrap();
        assert_eq!(
            (
                recovered.next_leg,
                recovered.done,
                recovered.unresolved_count
            ),
            (1, 1, 0),
            "{period}"
        );
        assert_eq!(
            serde_json::to_value(&recovered.denominator).unwrap(),
            denominator
        );
        assert_eq!(recovered.frozen_work_ref, manifest);
        assert_eq!(e.calls.lock().unwrap().len(), 2);
        run_inner(
            &f.root,
            &mut recovered,
            &frozen,
            &mut e,
            &mut RunBudget::new(10),
            &crate::us_candle_store::test_common::policy(),
        )
        .await
        .unwrap();
        assert_eq!(
            e.calls.lock().unwrap().len(),
            2,
            "{period}: no completed resend"
        );
        assert_eq!(recovered.done, 1);
    }
}

#[tokio::test]
async fn review_usbusy_resumed_intent_survives_another_slice_and_crash() {
    use crate::candle_store::UpdateExecutionState as Execution;
    let f = Store::new();
    let leg = super::tests::leg(0);
    let legs = [leg];
    let mut st = campaign(&f.root, &legs);
    st.next_leg = 1;
    st.journal.campaign = st.campaign_id.clone();
    st.journal.settled.insert(key(&legs[0]), false);
    let mut item = incremental::fresh(&st, &legs[0]);
    // Crash after a Busy retry has restored provider state and persisted a
    // new intent, before its WAL commit. The visited entry still says false.
    item.state.was_isolated = true;
    item.state.execution_state = Execution::LsInflight;
    item.state.coverage_state = crate::candle_store::UpdateCoverageState::MissingRetryable;
    item.state.last_error_class = "provider_transient".into();
    item.state.ls_attempts = 3;
    item.state.kis_attempts = 1;
    item.state.commit_intent = Some("uncommitted-after-busy".into());
    st.isolated.insert(key(&legs[0]), item);
    let mut e = Profile::new(&f.root, 1, true);
    let mut empty = RunBudget::new(1);
    empty.remaining = 0;
    run_inner(
        &f.root,
        &mut st,
        &legs,
        &mut e,
        &mut empty,
        &crate::us_candle_store::test_common::policy(),
    )
    .await
    .unwrap();
    assert!(
        st.resume_pending,
        "another deferred slice must remain resumable"
    );
    assert!(e.calls.lock().unwrap().is_empty());
    let mut recovered = parallel_update::load(&f.root, false).unwrap();
    let (_, frozen): (UpdatePlan, Vec<UpdateLeg>) =
        crate::candle_due::thaw_work(&f.root, &recovered.frozen_work_ref).unwrap();
    run_inner(
        &f.root,
        &mut recovered,
        &frozen,
        &mut e,
        &mut RunBudget::new(10),
        &crate::us_candle_store::test_common::policy(),
    )
    .await
    .unwrap();
    let calls = e.calls.lock().unwrap();
    assert!(calls.is_empty());
    assert_eq!(
        (
            recovered.next_leg,
            recovered.done,
            recovered.unresolved_count
        ),
        (1, 0, 1)
    );
    assert_eq!(recovered.journal.settled[&key(&legs[0])], false);
}

// UB-F1: production one() checkpoints completion before carry credits its journal.
#[tokio::test]
async fn review_fix1_crash_after_carry_success_checkpoint() {
    let f = Store::new();
    let leg = super::tests::leg(0);
    let legs = [leg];
    let mut st = campaign(&f.root, &legs);
    st.next_leg = 1;
    st.journal.campaign = st.campaign_id.clone();
    st.journal.settled.insert(key(&legs[0]), false);
    let mut item = incremental::fresh(&st, &legs[0]);
    item.state.was_isolated = true;
    item.state.coverage_state = crate::candle_store::UpdateCoverageState::MissingRetryable;
    item.state.last_error_class = "generation_busy".into();
    item.busy_provider_error = Some(String::new());
    item.state.next_retry_at = Some("2020-01-01T00:00:00Z".into());
    st.isolated.insert(key(&legs[0]), item);
    let mut e = Profile::new(&f.root, 1, true);
    // Exactly the production carry call; reload its final persisted checkpoint
    // before the caller's done/journal update (process termination boundary).
    assert_eq!(
        incremental::one(
            &f.root,
            &mut st,
            &legs[0],
            &mut e,
            &mut RunBudget::new(10),
            &crate::us_candle_store::test_common::policy()
        )
        .await
        .unwrap(),
        incremental::Disposition::Settled(true)
    );
    let mut recovered = parallel_update::load(&f.root, false).unwrap();
    assert!(recovered.isolated[&key(&legs[0])]
        .state
        .coverage_state
        .is_complete());
    assert_eq!(recovered.journal.settled[&key(&legs[0])], false);
    let (_, frozen): (UpdatePlan, Vec<UpdateLeg>) =
        crate::candle_due::thaw_work(&f.root, &recovered.frozen_work_ref).unwrap();
    for _ in 0..2 {
        run_inner(
            &f.root,
            &mut recovered,
            &frozen,
            &mut e,
            &mut RunBudget::new(10),
            &crate::us_candle_store::test_common::policy(),
        )
        .await
        .unwrap();
        recovered = parallel_update::load(&f.root, false).unwrap();
    }
    eprintln!(
        "carry checkpoint crash: calls={} done={} unresolved={} journal={:?} resume={} complete={}",
        e.calls.lock().unwrap().len(),
        recovered.done,
        recovered.unresolved_count,
        recovered.journal.settled,
        recovered.resume_pending,
        recovered.coverage_complete
    );
    assert_eq!(e.calls.lock().unwrap().len(), 1, "no provider resend");
    assert_eq!(
        recovered.done, 1,
        "durably completed carry must credit frozen completion after restart"
    );
    assert_eq!(recovered.journal.settled[&key(&legs[0])], true);
    assert!(recovered.coverage_complete);
}

#[test]
fn review_fix1_legacy_isolation_and_journal_roundtrip() {
    let f = Store::new();
    let leg = super::tests::leg(0);
    let st = campaign(&f.root, std::slice::from_ref(&leg));
    let mut value = serde_json::to_value(incremental::fresh(&st, &leg)).unwrap();
    value.as_object_mut().unwrap().remove("busy_provider_error");
    value
        .as_object_mut()
        .unwrap()
        .remove("busy_provider_retry_at");
    let item: incremental::Isolation = serde_json::from_value(value).unwrap();
    assert!(item.busy_provider_error.is_none());
    assert!(item.busy_provider_retry_at.is_none());
    let old =
        serde_json::json!({"campaign":"fixture", "revision":7, "settled":{"a":false,"b":true}});
    let journal: parallel_update::Journal = serde_json::from_value(old.clone()).unwrap();
    assert_eq!(serde_json::to_value(journal).unwrap(), old);
}

#[tokio::test]
async fn review_fix1_completed_carry_recovery_checks_identity_and_proof() {
    for invalid in ["coordinate", "proof"] {
        let f = Store::new();
        let leg = super::tests::leg(0);
        let mut st = campaign(&f.root, std::slice::from_ref(&leg));
        st.next_leg = 1;
        st.journal.campaign = st.campaign_id.clone();
        st.journal.settled.insert(key(&leg), false);
        let mut item = fresh(&st, &leg);
        item.state.was_isolated = true;
        item.state.execution_state = Execution::Settled;
        item.state.coverage_state = crate::candle_store::UpdateCoverageState::CompleteLs;
        item.state.proof_ids = vec!["fixture-committed-target".into()];
        if invalid == "coordinate" {
            item.state.bucket_id = "another-bucket".into();
        } else {
            item.state.proof_ids.clear();
        }
        st.isolated.insert(key(&leg), item);
        let mut e = Profile::new(&f.root, 1, true);
        let error = run_inner(
            &f.root,
            &mut st,
            std::slice::from_ref(&leg),
            &mut e,
            &mut RunBudget::new(10),
            &crate::us_candle_store::test_common::policy(),
        )
        .await
        .unwrap_err();
        assert!(error.to_string().contains(if invalid == "coordinate" {
            "campaign_coordinate_mismatch"
        } else {
            "campaign_completion_proof_missing"
        }));
        let recovered = parallel_update::load(&f.root, false).unwrap();
        assert_eq!(recovered.done, 0);
        assert!(!recovered.journal.settled[&key(&leg)]);
        assert!(e.calls.lock().unwrap().is_empty());
    }
}

#[tokio::test]
async fn review_fix1_completed_carry_recovery_is_frozen_and_idempotent() {
    for parallel in [false, true] {
        for period in ["D", "W", "M", "Y"] {
            let f = Store::new();
            let mut leg = super::tests::leg(0);
            leg.period = period.into();
            let mut other = super::tests::leg(1);
            other.period = period.into();
            let legs = [leg];
            let mut st = campaign(&f.root, &legs);
            let manifest = st.frozen_work_ref.clone();
            let denominator = serde_json::to_value(&st.denominator).unwrap();
            st.next_leg = 1;
            st.journal.campaign = st.campaign_id.clone();
            for leg in [&legs[0], &other] {
                let mut item = fresh(&st, leg);
                item.state.was_isolated = true;
                item.state.execution_state = Execution::Settled;
                item.state.coverage_state = crate::candle_store::UpdateCoverageState::CompleteLs;
                item.state.proof_ids = vec!["fixture-committed-target".into()];
                st.isolated.insert(key(leg), item);
                st.journal.settled.insert(key(leg), false);
            }
            persist(&f.root, &mut st, &RunBudget::new(10)).unwrap();
            let (_, frozen): (UpdatePlan, Vec<UpdateLeg>) =
                crate::candle_due::thaw_work(&f.root, &manifest).unwrap();
            let mut e = Profile::new(&f.root, 1, parallel);
            for _ in 0..2 {
                let mut recovered = parallel_update::load(&f.root, false).unwrap();
                let mut budget = RunBudget::new(10);
                run_inner(
                    &f.root,
                    &mut recovered,
                    &frozen,
                    &mut e,
                    &mut budget,
                    &crate::us_candle_store::test_common::policy(),
                )
                .await
                .unwrap();
                let saved = parallel_update::load(&f.root, false).unwrap();
                assert_eq!(
                    (saved.next_leg, saved.done, saved.unresolved_count),
                    (1, 1, 0)
                );
                assert!(saved.journal.settled[&key(&legs[0])]);
                assert!(
                    !saved.journal.settled[&key(&other)],
                    "nonmember must not be credited"
                );
                assert!(saved.coverage_complete);
                assert_eq!(saved.frozen_work_ref, manifest);
                assert_eq!(
                    serde_json::to_value(&saved.denominator).unwrap(),
                    denominator
                );
                assert_eq!(budget.used, 0);
                assert!(e.calls.lock().unwrap().is_empty());
            }
        }
    }
}

#[tokio::test(start_paused = true)]
async fn us_update_speed_retry_wait_releases_slot_and_preserves_cycle() {
    with_retry_clock(async {
        use crate::candle_store::UpdateExecutionState as Execution;
        let f = Store::new();
        let legs = [super::tests::leg(0), super::tests::leg(1)];
        let mut st = campaign(&f.root, &legs);
        let mut executor = Profile::new(&f.root, 1, true);
        executor.transient_first = true;
        let calls = executor.calls.clone();
        let completed = executor.completed.clone();
        let policy = Policy {
            deadline: None,
            delays: [StdDuration::from_secs(2); 2],
        };
        let mut budget = RunBudget::new(8);
        tokio::time::timeout(StdDuration::from_secs(15), async {
            let running = run(&f.root, &mut st, &legs, &mut executor, &mut budget, &policy);
            tokio::pin!(running);
            tokio::select! {
                result = &mut running => panic!("campaign ended before backoff observation: {result:?}"),
                _ = async {
                    while !completed.lock().unwrap().contains(&"C01:D".to_string()) {
                        tokio::time::sleep(StdDuration::from_millis(10)).await;
                    }
                } => {}
            }
            assert_eq!(calls.lock().unwrap().len(), 2, "healthy peer must overtake retry");
            let saved = parallel_update::load(&f.root, false).unwrap();
            let pending = &saved.isolated[&key(&legs[0])];
            assert_eq!(pending.state.execution_state, Execution::LsRetryWait);
            assert_eq!(pending.state.ls_attempts, 1);
            assert_eq!(pending.state.last_error_class, "provider_transient");
            assert!(pending.state.commit_intent.is_some());
            assert!(pending.state.next_retry_at.is_some());
            assert!(!saved.journal.settled.contains_key(&key(&legs[0])));
            assert_eq!(saved.done, 1);
            let ticket = collection_gate::Ticket::new(&f.root, "D");
            let slot = ticket.enter(1).expect("retry backoff must release admission");
            drop(slot);
            drop(ticket);
            // Both 503 waits retain their durable attempt count; the third send
            // succeeds instead of restarting a fresh retry cycle on each admission.
            running.await.unwrap();
        }).await.unwrap();
        let calls = calls.lock().unwrap();
        assert_eq!(calls.len(), 4);
        assert!(calls[0].contains("C00") && calls[1].contains("C01"));
        assert_eq!(st.isolated[&key(&legs[0])].state.ls_attempts, 3);
        assert_eq!(st.errors, 2);
        assert_eq!(budget.used, 4);
        assert!(st.coverage_complete);
    }).await;
}

#[tokio::test]
async fn us_update_speed_historical_isolation_follows_current_campaign() {
    use crate::candle_store::{UpdateCoverageState as Coverage, UpdateExecutionState as Execution};
    let f = Store::new();
    let legs = [super::tests::leg(1)];
    let mut st = campaign(&f.root, &legs);
    let old = super::tests::leg(0);
    let mut item = incremental::fresh(&st, &old);
    item.state.execution_state = Execution::Settled;
    item.state.coverage_state = Coverage::FallbackUnsupported;
    item.state.was_isolated = true;
    item.state.ls_attempts = 2;
    item.state.next_retry_at = Some("2026-01-01T00:00:00Z".into());
    st.isolated.insert(key(&old), item);
    let mut executor = Profile::new(&f.root, 1, true);
    run(
        &f.root,
        &mut st,
        &legs,
        &mut executor,
        &mut RunBudget::new(8),
        &crate::us_candle_store::test_common::policy(),
    )
    .await
    .unwrap();
    let calls = executor.calls.lock().unwrap();
    assert_eq!(calls.len(), 2);
    assert!(calls[0].contains("C01") && calls[1].contains("C00"));
    assert_eq!(
        st.done, 1,
        "old isolation is outside the frozen denominator"
    );
    assert!(st.isolated[&key(&old)].state.coverage_state.is_complete());
}

#[tokio::test(start_paused = true)]
async fn us_update_speed_due_retry_precedes_fresh() {
    with_retry_clock(async {
        let f = Store::new();
        let legs: Vec<_> = (0..4).map(super::tests::leg).collect();
        let mut st = campaign(&f.root, &legs);
        let mut executor = Profile::new(&f.root, 1, true);
        executor.transient_first = true;
        // Each send takes 40ms of virtual time. C00 retries at 90ms; C01
        // finishes at 80ms and C02 at 120ms. The fourth send must be C00,
        // ahead of fresh C03. A fixed send budget replaces the real deadline.
        let policy = Policy {
            deadline: None,
            delays: [StdDuration::from_millis(50); 2],
        };
        let mut budget = RunBudget::new(4);
        tokio::time::timeout(
            StdDuration::from_secs(15),
            run(&f.root, &mut st, &legs, &mut executor, &mut budget, &policy),
        )
        .await
        .expect("retry priority fixture did not settle")
        .unwrap();
        let calls = executor.calls.lock().unwrap();
        let expected: Vec<_> = [0, 1, 2, 0]
            .iter()
            .map(|&index| format!("{}:{:?}", key(&legs[index]), Provider::Ls))
            .collect();
        assert_eq!(*calls, expected, "due retry must precede fresh C03");
        assert_eq!(st.isolated[&key(&legs[0])].state.ls_attempts, 2);
        assert_eq!(budget.used, 4);
        assert_eq!(st.stopped_because, "runaway_guard");
        assert!(!csv_path(&f.root, "D", "C03").exists());
    })
    .await;
}

#[test]
fn bt28_intermediate_snapshot_projects_prefix_and_isolated_summary() {
    let f = Store::new();
    let legs: Vec<_> = (0..6).map(super::tests::leg).collect();
    let mut st = campaign(&f.root, &legs);
    st.frozen_legs = legs.clone();
    st.journal.campaign = st.campaign_id.clone();
    for leg in &legs[..3] {
        st.journal.settled.insert(key(leg), true);
    }
    for i in 100..103 {
        let leg = super::tests::leg(i);
        st.isolated.insert(key(&leg), fresh(&st, &leg));
    }
    parallel_update::snapshot(&f.root, &st).unwrap();
    let saved: serde_json::Value =
        serde_json::from_slice(&std::fs::read(native_update_path(&f.root, false)).unwrap()).unwrap();
    assert_eq!(saved["next_leg"], 3);
    assert_eq!(saved["legs_attempted"], 3);
    assert_eq!(saved["unresolved_count"], 3);
    assert_eq!(saved["isolated"].as_object().unwrap().len(), 3);
}

#[test]
fn bt28_snapshot_prunes_only_old_unvisited_minute_carry() {
    let f = Store::new();
    let mut minute = super::tests::leg(0);
    minute.period = "1m".into();
    minute.bucket_id = "2026-09-03".into();
    let mut st = campaign(&f.root, &[super::tests::leg(0)]);
    st.target_date = "2026-09-04".into();
    st.journal.campaign = st.campaign_id.clone();
    let mut kept = Vec::new();
    for i in 0..10 {
        let mut leg = minute.clone();
        leg.symbol.symbol = format!("M{i:02}");
        let mut item = fresh(&st, &leg);
        match i {
            0 => item.state.was_isolated = true,
            1 => item.state.ls_attempts = 1,
            2 => item.state.last_error_class = "transient".into(),
            _ => {}
        }
        if i < 3 { kept.push(key(&leg)); }
        st.isolated.insert(key(&leg), item);
    }
    let daily = super::tests::leg(100);
    kept.push(key(&daily));
    st.isolated.insert(key(&daily), fresh(&st, &daily));
    parallel_update::snapshot(&f.root, &st).unwrap();
    let saved: serde_json::Value =
        serde_json::from_slice(&std::fs::read(native_update_path(&f.root, false)).unwrap()).unwrap();
    let mut got: Vec<_> = saved["isolated"].as_object().unwrap().keys().cloned().collect();
    kept.sort();
    got.sort();
    assert_eq!(got, kept);
    assert_eq!(saved["unresolved_count"], kept.len());
}

#[test]
fn bt28_load_prunes_legacy_unvisited_minute_carry_in_memory() {
    let f = Store::new();
    let mut st = campaign(&f.root, &[super::tests::leg(0)]);
    st.target_date = "2026-09-04".into();
    let mut minute = super::tests::leg(0);
    minute.period = "1m".into();
    minute.bucket_id = "2026-09-03".into();
    let mut kept = Vec::new();
    for i in 0..6 {
        let mut leg = minute.clone();
        leg.symbol.symbol = format!("M{i:02}");
        let mut item = fresh(&st, &leg);
        if i == 0 {
            item.state.ls_attempts = 1;
            kept.push(key(&leg));
        }
        st.isolated.insert(key(&leg), item);
    }
    let daily = super::tests::leg(100);
    kept.push(key(&daily));
    st.isolated.insert(key(&daily), fresh(&st, &daily));
    let path = native_update_path(&f.root, false);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, serde_json::to_vec(&st).unwrap()).unwrap();
    let loaded = parallel_update::load(&f.root, false).unwrap();
    let mut got: Vec<_> = loaded.isolated.keys().cloned().collect();
    kept.sort();
    got.sort();
    assert_eq!(got, kept);
    assert_eq!(loaded.unresolved_count, kept.len());
}

#[tokio::test]
async fn bt147_resumed_parallel_period_slice_writes_at_most_one_snapshot_and_fewer_bytes() {
    let f = Store::new();
    let legs: Vec<_> = (0..5).map(super::tests::leg).collect();
    let mut st = campaign(&f.root, &legs);
    st.campaign_id = "bt147-resumed-period".into();
    st.period_only = true;
    st.journal.campaign = st.campaign_id.clone();
    // Carried isolated entries and a journal entry that are already durable:
    // an unchanged resumed slice must not rewrite this state at entry.
    for i in 100..220 {
        let leg = super::tests::leg(i);
        let mut item = fresh(&st, &leg);
        item.state.execution_state = crate::candle_store::UpdateExecutionState::LsInflight;
        item.state.coverage_state =
            crate::candle_store::UpdateCoverageState::MissingRetryable;
        item.state.last_error_class = "provider_transient".into();
        item.state.was_isolated = true;
        item.state.ls_attempts = 1;
        item.state.commit_intent = Some(format!("carry-{i}"));
        item.state.next_retry_at = Some("2099-01-01T00:00:00Z".into());
        st.isolated.insert(key(&leg), item);
    }
    st.journal
        .settled
        .insert(key(&super::tests::leg(100)), true);
    st.resume_pending = true;
    st.legs_total = legs.len();
    st.next_leg = 0;
    parallel_update::project(&mut st, &legs);
    save_update_state(&f.root, &st);
    let state_len = std::fs::metadata(native_update_path(&f.root, true))
        .unwrap()
        .len();
    let stored = parallel_update::load(&f.root, true).unwrap();
    assert_eq!(stored.next_leg, 0);
    assert!(stored.resume_pending);
    assert_eq!(stored.isolated.len(), 120);

    let mut executor = Profile::new(&f.root, 2, true);
    parallel_update::test_reset_write_counts();
    let (result, metrics) = update_metrics::scope(run_inner(
        &f.root,
        &mut st,
        &legs,
        &mut executor,
        &mut RunBudget::new(0),
        &crate::us_candle_store::test_common::policy(),
    ))
    .await;
    result.unwrap();
    let (snapshots, coordinates) = parallel_update::test_write_counts();
    assert_eq!(snapshots, 1, "only the run-end snapshot may remain on disk");
    assert!(snapshots <= 1, "resumed period slice wrote {snapshots} full snapshots (old: 4)");
    assert!(coordinates >= legs.len(), "{coordinates} coordinate journal writes");
    assert_eq!(
        metrics.checkpoint_writes as usize,
        snapshots + coordinates
    );
    assert!(
        metrics.checkpoint_bytes < state_len * 2,
        "checkpoint_bytes={} state_len={state_len}",
        metrics.checkpoint_bytes
    );
}

#[tokio::test]
async fn bt147_resumed_period_slice_mid_slice_journals_restore_inflight_and_settled() {
    use crate::candle_store::UpdateExecutionState as Execution;
    let f = Store::new();
    let legs: Vec<_> = (0..4).map(super::tests::leg).collect();
    let mut st = campaign(&f.root, &legs);
    st.campaign_id = "bt147-mid-slice".into();
    st.period_only = true;
    st.journal.campaign = st.campaign_id.clone();
    let carry_leg = super::tests::leg(100);
    let mut carry = fresh(&st, &carry_leg);
    carry.state.execution_state = Execution::LsInflight;
    carry.state.coverage_state = crate::candle_store::UpdateCoverageState::MissingRetryable;
    carry.state.last_error_class = "provider_transient".into();
    carry.state.was_isolated = true;
    carry.state.commit_intent = Some("carried-inflight".into());
    carry.state.next_retry_at = Some("2099-01-01T00:00:00Z".into());
    st.isolated.insert(key(&carry_leg), carry);
    st.resume_pending = true;
    st.legs_total = legs.len();
    st.next_leg = 0;
    parallel_update::project(&mut st, &legs);
    save_update_state(&f.root, &st);

    let mut executor = Profile::new(&f.root, 3, true);
    executor.pause_before_store = true;
    let policy = crate::us_candle_store::test_common::policy();
    let recovered = {
        let mut budget = RunBudget::new(0);
        let run = run_inner(&f.root, &mut st, &legs, &mut executor, &mut budget, &policy);
        tokio::pin!(run);
        let c00 = key(&legs[0]);
        let carry_id = key(&carry_leg);
        tokio::time::timeout(StdDuration::from_secs(10), async {
            loop {
                let loaded = parallel_update::load(&f.root, true).unwrap();
                let c00_inflight = loaded.isolated.get(&c00).is_some_and(|item| {
                    item.state.execution_state == Execution::LsInflight
                        && item.state.commit_intent.is_some()
                });
                let settled = loaded
                    .journal
                    .settled
                    .values()
                    .filter(|value| **value)
                    .count();
                let carry_ok = loaded
                    .isolated
                    .get(&carry_id)
                    .is_some_and(|item| item.state.execution_state == Execution::LsInflight);
                if c00_inflight && carry_ok && settled == legs.len() - 1 {
                    return loaded;
                }
                tokio::select! {
                    biased;
                    _ = &mut run => panic!("slice finished before mid-slice journal state was observed"),
                    _ = tokio::time::sleep(StdDuration::from_millis(10)) => {}
                }
            }
        })
        .await
        .expect("mid-slice coordinate journal recovery")
    };
    let c00 = key(&legs[0]);
    let c00_item = &recovered.isolated[&c00];
    assert_eq!(
        c00_item.state.execution_state,
        Execution::LsInflight,
        "paused worker's inflight intent must survive losslessly"
    );
    assert!(c00_item.state.commit_intent.is_some());
    assert_eq!(recovered.journal.settled.values().filter(|v| **v).count(), legs.len() - 1);
    for leg in &legs[1..] {
        assert_eq!(recovered.journal.settled.get(&key(leg)), Some(&true));
    }
    assert_eq!(
        recovered.isolated[&key(&carry_leg)].state.execution_state,
        Execution::LsInflight
    );
}

#[tokio::test]
async fn bt147_zero_budget_worker_settle_writes_coordinate_journal_once() {
    let f = Store::new();
    let legs: Vec<_> = (0..2).map(super::tests::leg).collect();
    let mut st = campaign(&f.root, &legs);
    st.campaign_id = "bt147-zero-budget".into();
    st.period_only = true;
    st.journal.campaign = st.campaign_id.clone();
    for leg in &legs {
        st.isolated.insert(key(leg), fresh(&st, leg));
    }
    st.resume_pending = true;
    st.legs_total = legs.len();
    st.next_leg = 0;
    parallel_update::project(&mut st, &legs);
    save_update_state(&f.root, &st);

    let mut executor = Profile::new(&f.root, 2, true);
    executor.pause_collectors_on_dispatch = true;
    parallel_update::test_reset_write_counts();
    let (result, metrics) = update_metrics::scope(run_inner(
        &f.root,
        &mut st,
        &legs,
        &mut executor,
        &mut RunBudget::new(0),
        &crate::us_candle_store::test_common::policy(),
    ))
    .await;
    result.unwrap();
    let (snapshots, coordinates) = parallel_update::test_write_counts();
    assert_eq!(snapshots, 1);
    assert_eq!(
        coordinates, 2,
        "a worker whose one() already persisted with 0 budget must not duplicate its journal write"
    );
    assert_eq!(
        metrics.checkpoint_writes as usize,
        snapshots + coordinates
    );
}

#[tokio::test]
async fn bt147_daily_parallel_run_writes_entry_and_exit_snapshots_only() {
    let f = Store::new();
    let legs: Vec<_> = (0..4).map(super::tests::leg).collect();
    let mut st = campaign(&f.root, &legs);
    st.campaign_id = "bt147-daily".into();
    st.journal.campaign = st.campaign_id.clone();
    st.resume_pending = true;
    st.legs_total = legs.len();
    st.period_only = false;
    st.next_leg = 0;
    parallel_update::project(&mut st, &legs);
    save_update_state(&f.root, &st);

    let mut executor = Profile::new(&f.root, 2, true);
    executor.wait_for_peer_commits = 1;
    parallel_update::test_reset_write_counts();
    let mut budget = RunBudget::new(0);
    let policy = crate::us_candle_store::test_common::policy();
    let mut saw_running_before_finish = false;
    {
        let run = run_inner(&f.root, &mut st, &legs, &mut executor, &mut budget, &policy);
        tokio::pin!(run);
        let mut completed = false;
        for _ in 0..2000 {
            tokio::select! {
                biased;
                result = &mut run => {
                    result.unwrap();
                    completed = true;
                    break;
                }
                _ = tokio::time::sleep(StdDuration::from_millis(5)) => {
                    if let Ok(bytes) = std::fs::read(update_state_path(&f.root)) {
                        if let Ok(saved) = serde_json::from_slice::<UsUpdateState>(&bytes) {
                            if saved.running {
                                saw_running_before_finish = true;
                            }
                        }
                    }
                }
            }
        }
        if !completed {
            (&mut run).await.unwrap();
        }
    }
    assert!(
        saw_running_before_finish,
        "entry snapshot must make running=true observable before workers finish"
    );
    let (snapshots, coordinates) = parallel_update::test_write_counts();
    assert_eq!(snapshots, 2, "daily parallel run must write only entry and exit snapshots");
    assert!(coordinates >= legs.len());
}
