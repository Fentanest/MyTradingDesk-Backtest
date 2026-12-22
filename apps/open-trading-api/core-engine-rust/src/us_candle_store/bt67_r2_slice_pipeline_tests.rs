//! BT #67 R2: slice budget yield with alternating turns, and the LS-stage /
//! storage-stage pipeline of `run_due_daily_retries`.
use super::*;
use std::sync::atomic::AtomicUsize;

type Gates = Arc<Mutex<HashSet<String>>>;

struct Ctl {
    /// `symbol` of every request that reached `/v2/execute`, in arrival order.
    requests: Mutex<Vec<String>>,
    /// Symbols whose storage stage has started, in order.
    entered: Mutex<Vec<String>>,
    gated: Mutex<HashSet<String>>,
    open: Gates,
    row_date: String,
}

impl Ctl {
    fn new(row_date: String) -> Arc<Self> {
        Arc::new(Self {
            requests: Mutex::new(Vec::new()),
            entered: Mutex::new(Vec::new()),
            gated: Mutex::new(HashSet::new()),
            open: Arc::new(Mutex::new(HashSet::new())),
            row_date,
        })
    }
    fn requests_of(&self, symbol: &str) -> usize {
        self.requests.lock().unwrap().iter().filter(|s| *s == symbol).count()
    }
    fn entered_of(&self, symbol: &str) -> usize {
        self.entered.lock().unwrap().iter().filter(|s| *s == symbol).count()
    }
}

async fn wait_until(label: &str, mut ready: impl FnMut() -> bool) {
    tokio::time::timeout(std::time::Duration::from_secs(10), async {
        while !ready() {
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("timed out waiting for {label}"));
}

async fn serve(ctl: Arc<Ctl>, healthy: u64) -> (String, tokio::task::JoinHandle<()>) {
    let tr = collection_tr("D");
    let (out_block, out_rows, in_block) = (format!("{tr}OutBlock"), format!("{tr}OutBlock1"), format!("{tr}InBlock"));
    let app = axum::Router::new()
        .route("/v2/capabilities", axum::routing::get(move || async move {
            axum::Json(serde_json::json!({"key_pool":"v1","trs":{ tr: {"healthy_keys":healthy,"unique_keys":healthy}}}))
        }))
        .route("/v2/execute", axum::routing::post(move |axum::Json(request): axum::Json<serde_json::Value>| {
            let (out_block, out_rows) = (out_block.clone(), out_rows.clone());
            let symbol = request["body"][in_block.as_str()]["symbol"].as_str().unwrap_or("").to_owned();
            let ctl = ctl.clone();
            async move {
                ctl.requests.lock().unwrap().push(symbol);
                axum::Json(serde_json::json!({"status":200,"headers":{"tr_cont":"N"},
                    "payload":{"rsp_cd":"00000", out_block: {}, out_rows: [
                        {"date":ctl.row_date,"open":100,"high":110,"low":90,"close":105,"volume":1}]},
                    "attempts":1,"result":"success","outcome_unknown":false}))
            }
        }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    (url, tokio::spawn(async move { axum::serve(listener, app).await.unwrap() }))
}

fn state_for(root: &str, url: &str) -> Arc<EngineState> {
    Arc::new(EngineState {
        candles: crate::candle::CandleStore::new(),
        historical_candles: crate::historical_reader::HistoricalCandleCache::new(),
        http: reqwest::Client::new(),
        ls_auth: Some(crate::ls_rest::LsAuth::test_fixture_at(url)),
        candle_ingestion: Arc::new(crate::candle_ingestion::CandleIngestionService::open(root).unwrap()),
        data_root: root.to_owned(),
        gateway_internal_url: url.to_owned(),
        backtest_jobs: crate::backtester::JobStore::new(),
    })
}

fn state_without_ls_auth(root: &str, url: &str) -> Arc<EngineState> {
    Arc::new(EngineState {
        candles: crate::candle::CandleStore::new(),
        historical_candles: crate::historical_reader::HistoricalCandleCache::new(),
        http: reqwest::Client::new(),
        ls_auth: None,
        candle_ingestion: Arc::new(crate::candle_ingestion::CandleIngestionService::open(root).unwrap()),
        data_root: root.to_owned(),
        gateway_internal_url: url.to_owned(),
        backtest_jobs: crate::backtester::JobStore::new(),
    })
}

fn retry_entry(symbol: &str, date: &str) -> UsDailyRetry {
    UsDailyRetry {
        symbol: symbol.into(), exchcd: "82".into(), exchange: "NAS".into(),
        trading_date: date.into(), retry_at: "2000-01-01T00:00:00Z".into(),
        ..Default::default()
    }
}

fn settled_row_date() -> String {
    daily_storage_settled_date(Utc::now().timestamp()).replace('-', "")
}

async fn wait_update_idle() {
    wait_until("update run to release the gate", || !update_is_running()).await;
}

fn canonical(root: &str) -> std::path::PathBuf {
    crate::candle_store::collection_gate::canonical_root_path(root)
}

fn install_storage_busy_hook(root: &str, remaining: Arc<AtomicUsize>) -> HookGuard {
    let key = canonical(root);
    let hook: DailyCommitHook = Arc::new(move |_symbol: &str| {
        let busy = remaining.clone();
        Box::pin(async move {
            if busy
                .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1))
                .is_ok()
            {
                return Err(crate::series_ledger_store::StoreError::new(
                    crate::series_ledger_store::ErrorKind::GenerationBusy,
                    "fixture storage busy",
                )
                .into());
            }
            Ok(())
        })
    });
    DAILY_COMMIT_HOOKS.lock().unwrap().insert(key.clone(), hook);
    HookGuard(key)
}

struct SliceOverride(std::path::PathBuf);
impl Drop for SliceOverride {
    fn drop(&mut self) {
        DAILY_RETRY_SLICE_OVERRIDES.lock().unwrap().remove(&self.0);
    }
}

struct HookGuard(std::path::PathBuf);
impl Drop for HookGuard {
    fn drop(&mut self) {
        DAILY_COMMIT_HOOKS.lock().unwrap().remove(&self.0);
    }
}

fn install_commit_hook(root: &str, ctl: Arc<Ctl>) -> HookGuard {
    let key = canonical(root);
    let hook: DailyCommitHook = Arc::new(move |symbol: &str| {
        let (ctl, symbol) = (ctl.clone(), symbol.to_owned());
        Box::pin(async move {
            ctl.entered.lock().unwrap().push(symbol.clone());
            if ctl.gated.lock().unwrap().contains(&symbol) {
                while !ctl.open.lock().unwrap().contains(&symbol) {
                    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
                }
            }
            Ok(())
        })
    });
    DAILY_COMMIT_HOOKS.lock().unwrap().insert(key.clone(), hook);
    HookGuard(key)
}

/// Slice budget of 2 items yields after exactly two retries; the next tick gives
/// the pending period resume the first turn, and the tick after that finishes
/// the remaining daily retries.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn bt67_r2_daily_retry_yields_on_slice_budget_and_alternates_with_period_resume() {
    let _gate = crate::test_update_gate::us().await;
    DAILY_UPDATE_PENDING.store(false, Ordering::SeqCst);
    let root_dir = crate::test_temp::TestTempDir::new("bt67-r2-slice");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    crate::collection_targets::test_admit(&root, &[], &["S1", "S2", "S3", "S4"]);
    let ctl = Ctl::new(settled_row_date());
    let (url, server) = serve(ctl.clone(), 2).await;
    let state = state_for(&root, &url);
    let _slice = {
        DAILY_RETRY_SLICE_OVERRIDES.lock().unwrap().insert(
            canonical(&root),
            crate::backfill_util::UpdateSliceBudget { max_items: Some(2), max_duration: None },
        );
        SliceOverride(canonical(&root))
    };
    save_update_state(&root, &UsUpdateState {
        daily_retries: ["S1", "S2", "S3", "S4"].iter().map(|s| retry_entry(s, "2099-01-02")).collect(),
        ..Default::default()
    });
    save_update_state(&root, &UsUpdateState { period_only: true, resume_pending: true, ..Default::default() });
    let starts = crate::backfill_util::test_watch_worker_starts(&root);
    let attempts = |root: &str| -> Vec<u32> {
        checked_update_state(root, false).unwrap().daily_retries.iter().map(|e| e.attempts).collect()
    };

    // Tick 1: nothing yielded before, so the due retries run first and stop at the budget.
    assert!(daily_retry_tick(state.clone(), 0, true, Utc::now()));
    wait_update_idle().await;
    assert_eq!(starts.snapshot().get("us_daily_retry"), Some(&1));
    assert_eq!(ctl.requests.lock().unwrap().len(), 2, "exactly two retries dispatched");
    let after = checked_update_state(&root, false).unwrap();
    assert!(!after.daily_retry_running);
    assert_eq!(after.daily_retries.len(), 4, "unprocessed entries stay in the ledger");
    assert_eq!(attempts(&root).iter().filter(|a| **a == 1).count(), 2);
    assert_eq!(attempts(&root).iter().filter(|a| **a == 0).count(), 2);

    // Tick 2: the yielded turn belongs to the period resume.
    assert!(daily_retry_tick(state.clone(), 0, true, Utc::now()));
    wait_update_idle().await;
    assert_eq!(starts.snapshot().get("us_update"), Some(&1), "period resume ran on its turn");
    assert_eq!(starts.snapshot().get("us_daily_retry"), Some(&1), "daily retry did not run on the period's turn");
    assert_eq!(ctl.requests.lock().unwrap().len(), 2);

    // Tick 3: the daily retries continue and finish the two left.
    assert!(daily_retry_tick(state.clone(), 0, true, Utc::now()));
    wait_update_idle().await;
    assert_eq!(starts.snapshot().get("us_daily_retry"), Some(&2));
    assert_eq!(attempts(&root), vec![1, 1, 1, 1]);
    assert!(!checked_update_state(&root, false).unwrap().daily_retry_running);
    server.abort();
}

/// With one healthy key the LS stage of the next symbol is not held back by a
/// slow storage stage, while two dates of one symbol still run strictly in order.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn bt67_r2_fetch_and_commit_pipeline_overlaps_slow_commit_without_breaking_same_symbol_order() {
    let _gate = crate::test_update_gate::us().await;
    let root_dir = crate::test_temp::TestTempDir::new("bt67-r2-pipeline");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    crate::collection_targets::test_admit(&root, &[], &["A", "B", "C"]);
    let ctl = Ctl::new(settled_row_date());
    ctl.gated.lock().unwrap().extend(["A".to_owned(), "C".to_owned()]);
    let _hook = install_commit_hook(&root, ctl.clone());
    let (url, server) = serve(ctl.clone(), 1).await;
    let state = state_for(&root, &url);
    save_update_state(&root, &UsUpdateState {
        daily_retries: vec![
            retry_entry("A", "2099-01-02"),
            retry_entry("B", "2099-01-02"),
            retry_entry("C", "2099-01-02"),
            retry_entry("C", "2099-01-03"),
        ],
        ..Default::default()
    });
    let run = tokio::spawn(run_due_daily_retries(state.clone(), 0));

    wait_until("A storage stage", || ctl.entered_of("A") == 1).await;
    // A's storage stage is parked. The single TR slot is already free, so B's
    // LS request must arrive while A is still uncommitted.
    wait_until("B request while A is uncommitted", || ctl.requests_of("B") == 1).await;
    assert!(!ctl.open.lock().unwrap().contains("A"));

    wait_until("C(T1) storage stage", || ctl.entered_of("C") == 1).await;
    assert_eq!(ctl.requests_of("C"), 1, "C(T2) must not start before C(T1) is committed");
    let date = chrono::NaiveDate::from_ymd_opt(2099, 1, 2).unwrap();
    let c_lock = collection_lock_path(&root, "D", "C", None, date, date).with_extension("collection-lock");
    assert!(
        crate::backfill_util::file_lock(&c_lock).try_lock().is_err(),
        "the coordinate lock is held through C(T1)'s storage stage"
    );

    ctl.open.lock().unwrap().extend(["A".to_owned(), "C".to_owned()]);
    tokio::time::timeout(std::time::Duration::from_secs(20), run).await.expect("run finishes").unwrap();
    assert_eq!(ctl.requests_of("C"), 2);
    assert_eq!(ctl.entered_of("C"), 2);
    let after = checked_update_state(&root, false).unwrap();
    assert!(!after.daily_retry_running);
    // One open trading date per symbol: C(T2), committed last, replaces C(T1).
    assert_eq!(after.daily_retries.len(), 3);
    assert!(after.daily_retries.iter().all(|e| e.attempts == 1));
    let c = after.daily_retries.iter().find(|e| e.symbol == "C").unwrap();
    assert_eq!(c.trading_date, "2099-01-03");
    server.abort();
}

/// BT #159: storage-stage Busy after the settlement boundary is deferral. The
/// attempts counter stays unchanged, the received response is preserved in the
/// retry record, and the next retry stores it without another LS call.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn bt159_daily_retry_storage_busy_defers_and_reuses_received_response() {
    let _gate = crate::test_update_gate::us().await;
    let root_dir = crate::test_temp::TestTempDir::new("bt159-storage-busy");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    crate::collection_targets::test_admit(&root, &[], &["AAPL"]);
    let ctl = Ctl::new("20200102".into());
    let busy = Arc::new(AtomicUsize::new(100));
    let _hook = install_storage_busy_hook(&root, busy.clone());
    let (url, server) = serve(ctl.clone(), 1).await;
    let state = state_for(&root, &url);
    save_update_state(&root, &UsUpdateState {
        daily_retries: vec![retry_entry("AAPL", "2020-01-02")],
        ..Default::default()
    });
    run_due_daily_retries(state.clone(), 0).await;
    assert_eq!(ctl.requests_of("AAPL"), 1);
    let after = checked_update_state(&root, false).unwrap();
    assert_eq!(after.daily_retries.len(), 1);
    let entry = &after.daily_retries[0];
    assert_eq!(entry.attempts, 0, "Busy is not a provider attempt");
    assert_eq!(entry.outcome, "storage_pending");
    assert_eq!(entry.provider_error_class, "generation_busy");
    assert_eq!(entry.pending_storage.as_ref().unwrap().sym.symbol, "AAPL");
    let retry_after = chrono::DateTime::parse_from_rfc3339(&entry.retry_at).unwrap().timestamp()
        - Utc::now().timestamp();
    assert!((55..=305).contains(&retry_after), "bounded retry_at: {retry_after}");
    assert_eq!(coverage(&root, "D", "AAPL"), None, "nothing written while Busy");

    // Release storage and make the deferred entry due. The next retry must use
    // the preserved response: no second LS execute request.
    busy.store(0, Ordering::SeqCst);
    let mut due = after;
    due.daily_retries[0].retry_at = "2000-01-01T00:00:00Z".into();
    save_update_state(&root, &due);
    run_due_daily_retries(state, 0).await;
    assert_eq!(ctl.requests_of("AAPL"), 1, "no provider refetch for stored response");
    let done = checked_update_state(&root, false).unwrap();
    assert!(done.daily_retries.is_empty(), "successful promotion removes the retry");
    assert!(coverage(&root, "D", "AAPL").is_some(), "canonical row stored");
    server.abort();
}

/// BT #159 control: a real provider error after the settlement boundary still
/// exhausts the retry exactly like before.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn bt159_daily_retry_real_provider_error_still_exhausts() {
    let _gate = crate::test_update_gate::us().await;
    let root_dir = crate::test_temp::TestTempDir::new("bt159-real-error");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    crate::collection_targets::test_admit(&root, &[], &["AAPL"]);
    let ctl = Ctl::new("20991231".into());
    let (url, server) = serve(ctl.clone(), 1).await;
    let state = state_for(&root, &url);
    save_update_state(&root, &UsUpdateState {
        daily_retries: vec![retry_entry("AAPL", "2020-01-02")],
        ..Default::default()
    });
    run_due_daily_retries(state, 0).await;
    assert_eq!(ctl.requests_of("AAPL"), 1);
    let after = checked_update_state(&root, false).unwrap();
    let entry = &after.daily_retries[0];
    assert_eq!(entry.attempts, 1);
    assert_eq!(entry.outcome, "exhausted_error");
    assert_eq!(entry.provider_error_class, "ls_g3204");
    assert!(entry.retry_at.is_empty());
    assert!(entry.pending_storage.is_none());
    server.abort();
}

/// BT #159 r3: a snapshot captured before the settlement boundary
/// (`promote=false`, target 2020-01-02) is never replayed after the boundary.
/// LS is called again for the settled 2020-01-03 row and the retry promotes.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn bt159_pre_boundary_snapshot_refetches_after_boundary_and_promotes() {
    let _gate = crate::test_update_gate::us().await;
    let root_dir = crate::test_temp::TestTempDir::new("bt159-pre-boundary");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    crate::collection_targets::test_admit(&root, &[], &["AAPL"]);
    let ctl = Ctl::new("20200103".into());
    let busy = Arc::new(AtomicUsize::new(100));
    let _hook = install_storage_busy_hook(&root, busy.clone());
    let (url, server) = serve(ctl.clone(), 1).await;
    let state = state_for(&root, &url);
    save_update_state(&root, &UsUpdateState {
        daily_retries: vec![retry_entry("AAPL", "2020-01-03")],
        ..Default::default()
    });
    run_due_daily_retries(state.clone(), 0).await;
    assert_eq!(ctl.requests_of("AAPL"), 1);
    let mut st = checked_update_state(&root, false).unwrap();
    assert_eq!(st.daily_retries[0].outcome, "storage_pending");
    let now = Utc::now().timestamp();
    {
        let pending = st.daily_retries[0].pending_storage.as_mut().expect("pending");
        pending.promote = false;
        pending.target_trading_date = "2020-01-02".into();
        pending.target_row_count = 1;
        pending.observed_target_row = true;
        assert!(!pending.usable_for_replay(true, "2020-01-03", now));
        assert!(pending.usable_for_replay(false, "2020-01-02", now));
        let mut wrong_target = pending.clone();
        wrong_target.promote = true;
        assert!(
            !wrong_target.usable_for_replay(true, "2020-01-03", now),
            "target mismatch rejects replay even when promote matches"
        );
        assert!(!wrong_target.persisted_promotion("2020-01-03"));
    }
    st.daily_retries[0].retry_at = "2000-01-01T00:00:00Z".into();
    save_update_state(&root, &st);
    busy.store(0, Ordering::SeqCst);
    run_due_daily_retries(state, 0).await;
    assert_eq!(ctl.requests_of("AAPL"), 2, "pre-boundary snapshot is refetched");
    let after = checked_update_state(&root, false).unwrap();
    let stored = coverage(&root, "D", "AAPL");
    assert!(
        stored.as_ref().is_some_and(|(_, to)| to.as_str() >= "20200103"),
        "2020-01-03 row stored after boundary: {stored:?}"
    );
    assert!(after.daily_retries.is_empty(), "promotion completes: {:?}", after.daily_retries);
    server.abort();
}

/// BT #159 r3: a preserved response older than six hours is also refetched
/// instead of replayed over the current store.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn bt159_pending_storage_past_max_age_refetches_from_ls() {
    let _gate = crate::test_update_gate::us().await;
    let root_dir = crate::test_temp::TestTempDir::new("bt159-pending-expired");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    crate::collection_targets::test_admit(&root, &[], &["AAPL"]);
    let ctl = Ctl::new("20200103".into());
    let busy = Arc::new(AtomicUsize::new(100));
    let _hook = install_storage_busy_hook(&root, busy.clone());
    let (url, server) = serve(ctl.clone(), 1).await;
    let state = state_for(&root, &url);
    save_update_state(&root, &UsUpdateState {
        daily_retries: vec![retry_entry("AAPL", "2020-01-03")],
        ..Default::default()
    });
    run_due_daily_retries(state.clone(), 0).await;
    assert_eq!(ctl.requests_of("AAPL"), 1);
    let mut st = checked_update_state(&root, false).unwrap();
    let now = Utc::now().timestamp();
    {
        let pending = st.daily_retries[0].pending_storage.as_mut().expect("pending");
        assert_eq!(pending.target_trading_date, "2020-01-03");
        assert!(pending.promote);
        assert!(pending.usable_for_replay(true, "2020-01-03", now));
        pending.received_at = now - DAILY_STORAGE_PENDING_MAX_AGE_SECS - 1;
        assert!(!pending.usable_for_replay(true, "2020-01-03", now));
    }
    st.daily_retries[0].retry_at = "2000-01-01T00:00:00Z".into();
    save_update_state(&root, &st);
    busy.store(0, Ordering::SeqCst);
    run_due_daily_retries(state, 0).await;
    assert_eq!(ctl.requests_of("AAPL"), 2, "expired snapshot is refetched");
    let after = checked_update_state(&root, false).unwrap();
    let stored = coverage(&root, "D", "AAPL");
    assert!(
        stored.as_ref().is_some_and(|(_, to)| to.as_str() >= "20200103"),
        "2020-01-03 row stored after expiry: {stored:?}"
    );
    assert!(after.daily_retries.is_empty(), "promotion completes: {:?}", after.daily_retries);
    server.abort();
}

/// BT #159 M6: a successful non-promoted replay must clear the stored response
/// so a later retry fetches LS again instead of replaying an old snapshot.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn bt159_replay_success_clears_pending_storage_and_next_retry_refetches() {
    let _gate = crate::test_update_gate::us().await;
    let root_dir = crate::test_temp::TestTempDir::new("bt159-pending-cleared");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    crate::collection_targets::test_admit(&root, &[], &["AAPL"]);
    let ctl = Ctl::new(settled_row_date());
    let busy = Arc::new(AtomicUsize::new(100));
    let _hook = install_storage_busy_hook(&root, busy.clone());
    let (url, server) = serve(ctl.clone(), 1).await;
    let state = state_for(&root, &url);
    save_update_state(&root, &UsUpdateState {
        // Future trading date: replay is a normal row_seen=false observation,
        // not a promotion.
        daily_retries: vec![retry_entry("AAPL", "2099-01-02")],
        ..Default::default()
    });
    run_due_daily_retries(state.clone(), 0).await;
    assert_eq!(ctl.requests_of("AAPL"), 1);
    let staged = checked_update_state(&root, false).unwrap();
    let entry = &staged.daily_retries[0];
    assert_eq!(entry.outcome, "storage_pending");
    let pending = entry.pending_storage.as_ref().expect("pending");
    assert!(pending.raw_responses.is_empty(), "raw response stored by reference");
    let raw_dir = Path::new(&root).join("candle-ingestion/provider-raw");
    assert!(std::fs::read_dir(&raw_dir).unwrap().next().is_some());
    let disk: serde_json::Value = serde_json::from_slice(
        &std::fs::read(update_state_path(&root)).unwrap(),
    )
    .unwrap();
    assert!(
        disk["daily_retries"][0]["pending_storage"]
            .get("raw_responses")
            .is_none(),
        "large raw response must not be duplicated in the checkpoint"
    );

    busy.store(0, Ordering::SeqCst);
    let mut due = staged;
    due.daily_retries[0].retry_at = "2000-01-01T00:00:00Z".into();
    save_update_state(&root, &due);
    run_due_daily_retries(state.clone(), 0).await;
    assert_eq!(ctl.requests_of("AAPL"), 1, "replay did not call LS");
    let replayed = checked_update_state(&root, false).unwrap();
    assert_eq!(replayed.daily_retries.len(), 1);
    let entry = &replayed.daily_retries[0];
    assert_eq!(entry.attempts, 1);
    assert_eq!(entry.outcome, "no_row");
    assert!(entry.pending_storage.is_none(), "successful replay clears pending response");

    let mut due = replayed;
    due.daily_retries[0].retry_at = "2000-01-01T00:00:00Z".into();
    save_update_state(&root, &due);
    run_due_daily_retries(state, 0).await;
    assert_eq!(ctl.requests_of("AAPL"), 2, "cleared response refetches from LS");
    server.abort();
}

/// A retry entry whose target date is behind the latest settled session must
/// never preempt that session's pending daily update.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn d571_ing_p1_2_stale_target_daily_update_preempts_due_daily_retries() {
    let _gate = crate::test_update_gate::us().await;
    DAILY_UPDATE_PENDING.store(false, Ordering::SeqCst);
    let root_dir = crate::test_temp::TestTempDir::new("d571-p1-2-stale");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    crate::collection_targets::test_admit(&root, &[], &["S1"]);
    let ctl = Ctl::new(settled_row_date());
    let (url, server) = serve(ctl.clone(), 1).await;
    let state = state_without_ls_auth(&root, &url);
    let now = chrono::DateTime::parse_from_rfc3339("2026-12-22T06:00:00Z")
        .unwrap()
        .with_timezone(&Utc);
    assert_eq!(full_session_settled_date(now.timestamp()), "2026-12-21");
    save_update_state(
        &root,
        &UsUpdateState {
            target_date: "2026-12-18".into(),
            stopped_because: "period_lane_pending".into(),
            daily_retries: vec![retry_entry("S1", "2026-12-21")],
            ..Default::default()
        },
    );
    DAILY_UPDATE_PENDING.store(true, Ordering::SeqCst);
    let starts = crate::backfill_util::test_watch_worker_starts(&root);
    assert!(daily_retry_tick(state.clone(), 0, true, now));
    wait_update_idle().await;
    assert_eq!(
        starts.snapshot().get("us_update"),
        Some(&1),
        "latest-settled daily update must start"
    );
    assert!(
        !starts.snapshot().contains_key("us_daily_retry"),
        "stale-target D retry must not preempt the daily update"
    );
    server.abort();
}

/// On the same target date a slice-budgeted retry run yields its turn and the
/// next tick must run the pending daily update, not another retry slice.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn d571_ing_p1_2_yielded_daily_retry_alternates_with_pending_daily_update_on_same_day() {
    let _gate = crate::test_update_gate::us().await;
    DAILY_UPDATE_PENDING.store(false, Ordering::SeqCst);
    let root_dir = crate::test_temp::TestTempDir::new("d571-p1-2-alternate");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    crate::collection_targets::test_admit(&root, &[], &["S1", "S2", "S3", "S4"]);
    let ctl = Ctl::new(settled_row_date());
    let (url, server) = serve(ctl.clone(), 2).await;
    let state = state_for(&root, &url);
    let update_state = state_without_ls_auth(&root, &url);
    let _slice = {
        DAILY_RETRY_SLICE_OVERRIDES.lock().unwrap().insert(
            canonical(&root),
            crate::backfill_util::UpdateSliceBudget {
                max_items: Some(2),
                max_duration: None,
            },
        );
        SliceOverride(canonical(&root))
    };
    let now = chrono::DateTime::parse_from_rfc3339("2026-12-22T06:00:00Z")
        .unwrap()
        .with_timezone(&Utc);
    assert_eq!(full_session_settled_date(now.timestamp()), "2026-12-21");
    let latest = "2026-12-21".to_string();
    save_update_state(
        &root,
        &UsUpdateState {
            target_date: latest,
            stopped_because: "period_lane_pending".into(),
            daily_retries: ["S1", "S2", "S3", "S4"]
                .iter()
                .map(|s| retry_entry(s, "2099-01-02"))
                .collect(),
            ..Default::default()
        },
    );
    DAILY_UPDATE_PENDING.store(true, Ordering::SeqCst);
    let starts = crate::backfill_util::test_watch_worker_starts(&root);

    assert!(daily_retry_tick(state.clone(), 0, true, now));
    wait_update_idle().await;
    assert_eq!(starts.snapshot().get("us_daily_retry"), Some(&1));
    assert_eq!(
        ctl.requests.lock().unwrap().len(),
        2,
        "slice budget processes exactly two retries"
    );
    assert!(!starts.snapshot().contains_key("us_update"));

    assert!(daily_retry_tick(update_state, 0, true, now));
    wait_update_idle().await;
    assert_eq!(
        starts.snapshot().get("us_update"),
        Some(&1),
        "yielded turn must go to the pending daily update"
    );
    assert_eq!(
        starts.snapshot().get("us_daily_retry"),
        Some(&1),
        "daily retry must not preempt the yielded turn"
    );
    assert_eq!(
        ctl.requests.lock().unwrap().len(),
        2,
        "no more retry requests on the update turn"
    );
    server.abort();
}

/// While another update/retry holds the process-wide US gate, the tick returns
/// its keep-waiting result without parsing state or attempting skipped spawns.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn d571_ing_p1_2_tick_while_running_does_not_spam_skip_spawns() {
    struct ResetRunning;
    impl Drop for ResetRunning {
        fn drop(&mut self) {
            UPDATE_RUNNING.store(false, Ordering::SeqCst);
            DAILY_UPDATE_PENDING.store(false, Ordering::SeqCst);
        }
    }
    let _gate = crate::test_update_gate::us().await;
    DAILY_UPDATE_PENDING.store(false, Ordering::SeqCst);
    let root_dir = crate::test_temp::TestTempDir::new("d571-p1-2-running");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    let state = state_for(&root, "http://127.0.0.1:1");
    let now = Utc::now();
    save_update_state(
        &root,
        &UsUpdateState {
            target_date: full_session_settled_date(now.timestamp()),
            stopped_because: "period_lane_pending".into(),
            daily_retries: vec![retry_entry("S1", "2099-01-02")],
            ..Default::default()
        },
    );
    DAILY_UPDATE_PENDING.store(true, Ordering::SeqCst);
    UPDATE_RUNNING.store(true, Ordering::SeqCst);
    let _reset = ResetRunning;
    let starts = crate::backfill_util::test_watch_worker_starts(&root);
    let parses = daily_tick_parse_count(&root);
    assert!(daily_retry_tick(state.clone(), 17, true, now));
    assert!(daily_retry_tick(state.clone(), 17, true, now));
    assert!(
        starts.snapshot().is_empty(),
        "tick while running must not attempt any worker start: {:?}",
        starts.snapshot()
    );
    assert_eq!(
        daily_tick_parse_count(&root),
        parses,
        "tick while running must not parse the large state"
    );
    assert!(DAILY_UPDATE_PENDING.load(Ordering::SeqCst));
    DAILY_UPDATE_PENDING.store(false, Ordering::SeqCst);
    assert!(!daily_retry_tick(state.clone(), 17, false, now));
    UPDATE_RUNNING.store(false, Ordering::SeqCst);
    DAILY_UPDATE_PENDING.store(false, Ordering::SeqCst);
}

/// A storage-stage proof failure keeps the retry entry and writes nothing.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn bt67_r2_commit_failure_is_fail_closed_and_keeps_retry_entry() {
    let _gate = crate::test_update_gate::us().await;
    let root_dir = crate::test_temp::TestTempDir::new("bt67-r2-failclosed");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    crate::collection_targets::test_admit(&root, &[], &["AAPL"]);
    // The only returned row lies after the storage target: the exact target row is missing.
    let ctl = Ctl::new("20991231".into());
    let (url, server) = serve(ctl.clone(), 1).await;
    let state = state_for(&root, &url);
    save_update_state(&root, &UsUpdateState {
        daily_retries: vec![retry_entry("AAPL", "2099-01-02")],
        ..Default::default()
    });
    run_due_daily_retries(state, 0).await;
    assert_eq!(ctl.requests_of("AAPL"), 1);
    assert_eq!(coverage(&root, "D", "AAPL"), None, "no canonical row was written");
    let after = checked_update_state(&root, false).unwrap();
    assert!(!after.daily_retry_running);
    assert_eq!(after.daily_retries.len(), 1);
    let entry = &after.daily_retries[0];
    assert_eq!(entry.attempts, 1);
    assert!(
        entry.provider_error_message.contains("ls_no_data_without_proof"),
        "error recorded: {}",
        entry.provider_error_message
    );
    server.abort();
}
