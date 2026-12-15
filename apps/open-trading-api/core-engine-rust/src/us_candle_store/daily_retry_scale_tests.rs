//! BT #67: daily retry parallelism, batched checkpoints, O(1) ledger and Notify wake-up.
use super::*;
use std::sync::atomic::AtomicUsize;

/// (in flight, max in flight, total calls, per-symbol (in flight, max in flight))
type Stats = (AtomicUsize, AtomicUsize, AtomicUsize, Mutex<HashMap<String, (usize, usize)>>);
fn new_stats() -> Arc<Stats> {
    Arc::new((AtomicUsize::new(0), AtomicUsize::new(0), AtomicUsize::new(0), Mutex::new(HashMap::new())))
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

/// Deterministic overlap barrier for `same_symbol_two_trading_dates_never_overlap`.
/// The first XSAME request completes normally; the second trading date of XSAME
/// (which can only be dispatched after the first releases the coordinate lock)
/// and YOTHER must both be in the `/v2/execute` handler before either finishes.
struct OverlapBarrier {
    xsames: AtomicUsize,
    yothers: AtomicUsize,
    changed: tokio::sync::watch::Sender<(usize, usize)>,
    timed_out: std::sync::atomic::AtomicBool,
    root: std::sync::OnceLock<String>,
    unlocked_xsame: std::sync::atomic::AtomicBool,
}

impl OverlapBarrier {
    fn new() -> Arc<Self> {
        let (changed, _) = tokio::sync::watch::channel((0usize, 0usize));
        Arc::new(Self {
            xsames: AtomicUsize::new(0),
            yothers: AtomicUsize::new(0),
            changed,
            timed_out: std::sync::atomic::AtomicBool::new(false),
            root: std::sync::OnceLock::new(),
            unlocked_xsame: std::sync::atomic::AtomicBool::new(false),
        })
    }

    fn bind_root(&self, root: &str) {
        let _ = self.root.set(root.to_owned());
    }

    fn observe_xsame_lock(&self) {
        if let Some(root) = self.root.get() {
            // Resolve the lock path against the layout as it is now, the same way the
            // worker does: the first XSAME commit can turn an empty store into `by-id`.
            let date = chrono::NaiveDate::from_ymd_opt(2099, 1, 2).unwrap();
            let security_key = match crate::us_ticker_identity::coords::detect_layout(root) {
                Ok(crate::us_ticker_identity::coords::UsStoreLayout::ByIdV1 { .. }) => {
                    crate::us_ticker_identity::coords::resolve_us_coordinate(root, "XSAME", None, date, date)
                        .ok()
                        .map(|resolved| resolved.security_key().as_str().to_owned())
                }
                _ => None,
            };
            let path = collection_lock_path(root, "D", "XSAME", security_key.as_deref(), date, date)
                .with_extension("collection-lock");
            // The worker holds the coordinate lock for the whole request; the same
            // in-process lock cannot be acquired again while XSAME is in flight.
            if crate::backfill_util::file_lock(&path).try_lock().is_ok() {
                self.unlocked_xsame.store(true, Ordering::SeqCst);
            }
        }
    }

    fn snapshot(&self) -> (usize, usize) {
        (
            self.xsames.load(Ordering::SeqCst),
            self.yothers.load(Ordering::SeqCst),
        )
    }

    fn publish(&self) {
        let _ = self.changed.send(self.snapshot());
    }

    async fn wait_for(&self, symbol: &str) {
        if symbol == "XSAME" {
            let arrival = self.xsames.fetch_add(1, Ordering::SeqCst) + 1;
            self.publish();
            if arrival < 2 {
                return;
            }
            self.await_condition("YOTHER entry after the second XSAME request", |x, y| x >= 2 && y >= 1)
                .await;
        } else if symbol == "YOTHER" {
            self.yothers.fetch_add(1, Ordering::SeqCst);
            self.publish();
            self.await_condition("second XSAME request while YOTHER is in flight", |x, y| x >= 2 && y >= 1)
                .await;
        }
    }

    async fn await_condition(&self, label: &str, ready: impl Fn(usize, usize) -> bool) {
        let mut rx = self.changed.subscribe();
        let waited = async {
            loop {
                let (x, y) = *rx.borrow();
                if ready(x, y) {
                    return;
                }
                if rx.changed().await.is_err() {
                    return;
                }
            }
        };
        if tokio::time::timeout(std::time::Duration::from_secs(10), waited).await.is_err() {
            self.timed_out.store(true, Ordering::SeqCst);
            let (x, y) = self.snapshot();
            panic!("overlap barrier timed out after 10s waiting for {label} (xsame={x}, yother={y})");
        }
    }
}

async fn serve(
    healthy: u64,
    delay_ms: u64,
    date: String,
    inflight: Arc<Stats>,
    barrier: Option<Arc<OverlapBarrier>>,
) -> (String, tokio::task::JoinHandle<()>) {
    let tr = collection_tr("D");
    let (out_block, out_rows, in_block) = (format!("{tr}OutBlock"), format!("{tr}OutBlock1"), format!("{tr}InBlock"));
    let app = axum::Router::new()
        .route("/v2/capabilities", axum::routing::get(move || async move {
            axum::Json(serde_json::json!({"key_pool":"v1","trs":{ tr: {"healthy_keys":healthy,"unique_keys":healthy}}}))
        }))
        .route("/v2/execute", axum::routing::post(move |axum::Json(request): axum::Json<serde_json::Value>| {
            let (out_block, out_rows) = (out_block.clone(), out_rows.clone());
            let symbol = request["body"][in_block.as_str()]["symbol"].as_str().unwrap_or("").to_owned();
            let inflight = inflight.clone();
            let date = date.clone();
            let barrier = barrier.clone();
            async move {
                inflight.2.fetch_add(1, Ordering::SeqCst);
                {
                    let mut by = inflight.3.lock().unwrap();
                    let entry = by.entry(symbol.clone()).or_default();
                    entry.0 += 1;
                    entry.1 = entry.1.max(entry.0);
                }
                let now = inflight.0.fetch_add(1, Ordering::SeqCst) + 1;
                inflight.1.fetch_max(now, Ordering::SeqCst);
                if let Some(barrier) = &barrier {
                    if symbol == "XSAME" {
                        barrier.observe_xsame_lock();
                    }
                    barrier.wait_for(&symbol).await;
                }
                if delay_ms > 0 {
                    tokio::time::sleep(std::time::Duration::from_millis(delay_ms)).await;
                }
                inflight.0.fetch_sub(1, Ordering::SeqCst);
                inflight.3.lock().unwrap().get_mut(&symbol).unwrap().0 -= 1;
                axum::Json(serde_json::json!({"status":200,"headers":{"tr_cont":"N"},
                    "payload":{"rsp_cd":"00000", out_block: {}, out_rows: [
                        {"date":date,"open":100,"high":110,"low":90,"close":105,"volume":1}]},
                    "attempts":1,"result":"success","outcome_unknown":false}))
            }
        }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    (url, tokio::spawn(async move { axum::serve(listener, app).await.unwrap() }))
}

fn retry_entry(symbol: &str, date: &str) -> UsDailyRetry {
    UsDailyRetry {
        symbol: symbol.into(), exchcd: "82".into(), exchange: "NAS".into(),
        trading_date: date.into(), retry_at: "2000-01-01T00:00:00Z".into(),
        provider_error_message: "x".repeat(200), ..Default::default()
    }
}

struct Case {
    max_inflight: usize,
    calls: usize,
    elapsed: std::time::Duration,
    flushes: usize,
    max_per_symbol: usize,
    after: UsUpdateState,
}

async fn run_case(tag: &str, healthy: u64, count: usize, delay_ms: u64) -> Case {
    let symbols: Vec<String> = (0..count).map(|i| format!("T{i:03}")).collect();
    let entries = symbols.iter().map(|s| (s.clone(), "2099-01-02".to_string())).collect();
    run_entries(tag, healthy, entries, delay_ms, 0, None).await
}

async fn run_entries(
    tag: &str,
    healthy: u64,
    entries: Vec<(String, String)>,
    delay_ms: u64,
    max_calls: u32,
    barrier: Option<Arc<OverlapBarrier>>,
) -> Case {
    let _gate = crate::test_update_gate::us().await;
    let root_dir = crate::test_temp::TestTempDir::new(tag);
    let root = root_dir.as_str().to_owned();
    if let Some(barrier) = &barrier {
        barrier.bind_root(&root);
    }
    let _owner = crate::series_ledger_store::test_owner(&root);
    let mut symbols: Vec<&str> = entries.iter().map(|(s, _)| s.as_str()).collect();
    symbols.dedup();
    crate::collection_targets::test_admit(&root, &[], &symbols);
    // Far-future trading dates are never promoted, so every retry stays in the ledger
    // and the run measures dispatch, not canonical promotion.
    let settled = daily_storage_settled_date(Utc::now().timestamp());
    let inflight = new_stats();
    let (url, server) = serve(healthy, delay_ms, settled.replace('-', ""), inflight.clone(), barrier).await;
    let state = state_for(&root, &url);
    save_update_state(&root, &UsUpdateState {
        daily_retries: entries.iter().map(|(s, d)| retry_entry(s, d)).collect(),
        ..Default::default()
    });
    DAILY_RETRY_FLUSHES.lock().unwrap().remove(&root);
    let started = std::time::Instant::now();
    run_due_daily_retries(state, max_calls).await;
    let elapsed = started.elapsed();
    let flushes = DAILY_RETRY_FLUSHES.lock().unwrap().get(&root).copied().unwrap_or(0);
    let after = checked_update_state(&root, false).unwrap();
    server.abort();
    let max_per_symbol = inflight.3.lock().unwrap().values().map(|v| v.1).max().unwrap_or(0);
    Case {
        max_inflight: inflight.1.load(Ordering::SeqCst),
        calls: inflight.2.load(Ordering::SeqCst),
        elapsed,
        flushes,
        max_per_symbol,
        after,
    }
}

/// Two healthy keys run two retries at once and checkpoints are batched. Wall-clock
/// speed-up is reported but not asserted: it is not reproducible on a loaded host,
/// whereas the observed concurrency is deterministic.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn two_keys_run_in_parallel_with_batched_checkpoints() {
    let case = run_case("bt67-parallel", 2, 60, 100).await;
    eprintln!("bt67 parallel: 60 retries in {:?}, max_inflight={}, calls={}, flushes={}",
        case.elapsed, case.max_inflight, case.calls, case.flushes);
    assert_eq!(case.max_inflight, 2);
    assert_eq!(case.calls, 60);
    assert_eq!(case.after.daily_retries.len(), 60);
    assert!(case.after.daily_retries.iter().all(|e| e.attempts == 1), "each retry ran exactly once");
    assert!(!case.after.daily_retry_running);
    // Count batches plus at most one interval flush per 5s of wall time.
    let bound = 60usize.div_ceil(DAILY_RETRY_FLUSH_BATCH) + 2 + (case.elapsed.as_secs() / 5) as usize;
    assert!(case.flushes <= bound, "flushes={} bound={bound}", case.flushes);
}

/// One healthy key keeps the original serial behaviour (the provider_breaker
/// contract relies on exactly one retry in flight).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn one_key_stays_serial() {
    let case = run_case("bt67-serial", 1, 6, 20).await;
    assert_eq!(case.max_inflight, 1);
    assert_eq!(case.calls, 6);
    assert!(case.after.daily_retries.iter().all(|e| e.attempts == 1));
}

/// Production-scale ledger: 12,000 retries, promotions and upserts are O(1) and
/// the batched checkpoint stays readable by the normal state loader. Asserted
/// deterministically (no wall-clock bound): every real checkpoint write runs off the
/// runtime thread, the write count is batched, and a concurrent task keeps running.
#[tokio::test(flavor = "current_thread")]
async fn twelve_thousand_retries_ledger_scales_and_stays_readable() {
    let root_dir = crate::test_temp::TestTempDir::new("bt67-scale");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    let date = "2026-09-04";
    let mut st = UsUpdateState {
        daily_retries: (0..12_000).map(|i| retry_entry(&format!("S{i:05}"), date)).collect(),
        ..Default::default()
    };
    save_update_state(&root, &st);
    let size = std::fs::metadata(native_update_path(&root, false)).unwrap().len();
    let mut ledger = DailyRetryLedger::new(&st.daily_retries);
    let mut flusher = DailyRetryFlusher::new(&root);
    DAILY_RETRY_FLUSHES.lock().unwrap().remove(&root);
    DAILY_RETRY_SAVE_THREADS.lock().unwrap().remove(&root);
    let runtime_tid = std::thread::current().id();
    let ticks = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let heartbeat = {
        let (ticks, stop) = (ticks.clone(), stop.clone());
        tokio::spawn(async move {
            while !stop.load(Ordering::SeqCst) {
                ticks.fetch_add(1, Ordering::SeqCst);
                tokio::task::yield_now().await;
            }
        })
    };
    let started = std::time::Instant::now();
    for i in 0..12_000 {
        let symbol = format!("S{i:05}");
        if i % 2 == 0 {
            ledger.remove(&symbol, date);
        } else {
            let sym = UsSymbol { security_key: None, symbol, exchcd: "82".into(), exchange: "NAS".into(),
                active: true, source: vec![], extra: BTreeMap::new() };
            ledger.upsert(&mut st, &sym, date, false, None, 1_788_000_000);
        }
        flusher.changed(&mut ledger, &mut st).await;
        tokio::task::yield_now().await;
    }
    flusher.finish(&mut ledger, &mut st).await;
    let elapsed = started.elapsed();
    stop.store(true, Ordering::SeqCst);
    heartbeat.await.unwrap();
    let heartbeat_ticks = ticks.load(Ordering::SeqCst);
    let flushes = DAILY_RETRY_FLUSHES.lock().unwrap().get(&root).copied().unwrap();
    let saves = DAILY_RETRY_SAVE_THREADS.lock().unwrap().get(&root).cloned().unwrap_or_default();
    eprintln!("bt67 scale: state {size} bytes, 12000 changes in {elapsed:?}, flushes={flushes}, saves={}, heartbeat_ticks={heartbeat_ticks}", saves.len());
    assert!(!saves.is_empty());
    assert!(saves.len() <= 12_000usize.div_ceil(DAILY_RETRY_FLUSH_BATCH) + 2, "saves={}", saves.len());
    assert_eq!(saves.len(), flushes);
    assert!(saves.iter().all(|tid| *tid != runtime_tid), "a checkpoint write ran on the runtime thread");
    assert!(heartbeat_ticks > 0, "the runtime made no progress while checkpoints were written");
    let loaded = checked_update_state(&root, false).unwrap();
    assert_eq!(loaded.daily_retries.len(), 6_000);
    assert!(loaded.daily_retries.iter().all(|e| e.attempts == 1 && e.outcome == "no_row"));
    assert_eq!(loaded.daily_retries[0].symbol, "S00001", "order preserved");
}

/// A released slot wakes the waiter immediately; four concurrent contenders neither
/// deadlock nor lose a slot.
#[tokio::test]
async fn released_slot_wakes_waiter_immediately_and_four_way_contention_completes() {
    let _gate = crate::test_update_gate::us().await;
    let root_dir = crate::test_temp::TestTempDir::new("bt67-notify");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    let inflight = new_stats();
    let (url, server) = serve(1, 0, "20260904".into(), inflight, None).await;
    let state = state_for(&root, &url);
    let held = collection_gate::Ticket::new(&root, "D").enter(1).expect("first slot");
    let waiter = {
        let state = state.clone();
        tokio::spawn(async move {
            let slot = collection_gate::enter(&state, "D").await.unwrap();
            let at = std::time::Instant::now();
            drop(slot);
            at
        })
    };
    tokio::time::sleep(std::time::Duration::from_millis(150)).await;
    let released = std::time::Instant::now();
    drop(held);
    let entered = tokio::time::timeout(std::time::Duration::from_secs(5), waiter).await.unwrap().unwrap();
    let wake = entered.saturating_duration_since(released);
    eprintln!("bt67 notify wake latency: {wake:?}");
    assert!(wake < std::time::Duration::from_millis(100), "wake={wake:?}");

    let done = Arc::new(AtomicUsize::new(0));
    let tasks: Vec<_> = (0..4).map(|_| {
        let (state, done) = (state.clone(), done.clone());
        tokio::spawn(async move {
            for _ in 0..5 {
                let slot = collection_gate::enter(&state, "D").await.unwrap();
                tokio::time::sleep(std::time::Duration::from_millis(15)).await;
                drop(slot);
                done.fetch_add(1, Ordering::SeqCst);
            }
        })
    }).collect();
    tokio::time::timeout(std::time::Duration::from_secs(10), async {
        for task in tasks { task.await.unwrap(); }
    }).await.expect("no deadlock");
    assert_eq!(done.load(Ordering::SeqCst), 20);
    server.abort();
}

/// Wait times only count strictly-future retry times; a retry already due is woken by
/// a finishing worker or a released slot, never by a timer (no 10ms busy loop).
#[test]
fn retry_wait_ignores_due_entries_and_returns_remaining_future_time() {
    use std::time::Duration;
    let now: chrono::DateTime<Utc> = "2026-09-05T00:00:00Z".parse().unwrap();
    let at = |secs: i64| (now + chrono::Duration::milliseconds(secs)).fixed_offset();
    let wait = |times: Vec<chrono::DateTime<chrono::FixedOffset>>| parallel_update::retry_wait_duration(times, now);
    assert_eq!(wait(vec![]), Duration::from_secs(1));
    assert_eq!(wait(vec![at(-5_000), at(0)]), Duration::from_secs(1), "already due: no timer");
    assert_eq!(wait(vec![at(-5_000), at(300)]), Duration::from_millis(300));
    assert_eq!(wait(vec![at(60_000), at(450)]), Duration::from_millis(450));
    assert_eq!(wait(vec![at(60_000)]), Duration::from_secs(1));
    assert_eq!(wait(vec![at(2)]), Duration::from_millis(10));
}

/// Two trading dates of one symbol are due together; the coordinate lock keeps that
/// symbol to one request at a time even with two healthy keys. Overlap of the other
/// symbol is synchronized with a barrier instead of a wall-clock sleep: the first
/// XSAME request holds the coordinate lock, the second XSAME request is queued behind
/// it, and after the first completes the second XSAME request and YOTHER must both be
/// inside `/v2/execute` at the same time before either is allowed to return.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn same_symbol_two_trading_dates_never_overlap() {
    let entries = vec![
        ("XSAME".to_string(), "2099-01-02".to_string()),
        ("XSAME".to_string(), "2099-01-03".to_string()),
        ("YOTHER".to_string(), "2099-01-02".to_string()),
    ];
    let barrier = OverlapBarrier::new();
    let case = run_entries(
        "bt67-same-symbol",
        2,
        entries,
        0,
        0,
        Some(barrier.clone()),
    )
    .await;
    assert!(
        !barrier.timed_out.load(Ordering::SeqCst),
        "overlap barrier timed out (xsame={}, yother={})",
        barrier.xsames.load(Ordering::SeqCst),
        barrier.yothers.load(Ordering::SeqCst)
    );
    assert!(
        !barrier.unlocked_xsame.load(Ordering::SeqCst),
        "XSAME reached /v2/execute without holding the coordinate lock"
    );
    assert!(case.calls >= 3);
    assert_eq!(barrier.xsames.load(Ordering::SeqCst), 2);
    assert_eq!(barrier.yothers.load(Ordering::SeqCst), 1);
    assert_eq!(case.max_per_symbol, 1);
    assert_eq!(case.max_inflight, 2, "different symbols still overlap");
}

/// A finite call budget is split between workers and never exceeded.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn finite_call_budget_is_not_exceeded_with_two_keys() {
    let entries = (0..12).map(|i| (format!("B{i:02}"), "2099-01-02".to_string())).collect();
    let case = run_entries("bt67-budget", 2, entries, 20, 5, None).await;
    assert!(case.calls >= 1 && case.calls <= 5, "calls={}", case.calls);
}
