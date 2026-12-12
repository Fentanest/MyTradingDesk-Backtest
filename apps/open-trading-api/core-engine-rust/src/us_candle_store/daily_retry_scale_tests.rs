//! BT #67: daily retry parallelism, batched checkpoints, O(1) ledger and Notify wake-up.
use super::*;
use std::sync::atomic::AtomicUsize;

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

async fn serve(healthy: u64, delay_ms: u64, date: String, inflight: Arc<(AtomicUsize, AtomicUsize, AtomicUsize)>)
    -> (String, tokio::task::JoinHandle<()>)
{
    let app = axum::Router::new()
        .route("/v2/capabilities", axum::routing::get(move || async move {
            axum::Json(serde_json::json!({"key_pool":"v1","trs":{"g3204":{"healthy_keys":healthy,"unique_keys":healthy}}}))
        }))
        .route("/v2/execute", axum::routing::post(move |axum::Json(_): axum::Json<serde_json::Value>| {
            let inflight = inflight.clone();
            let date = date.clone();
            async move {
                inflight.2.fetch_add(1, Ordering::SeqCst);
                let now = inflight.0.fetch_add(1, Ordering::SeqCst) + 1;
                inflight.1.fetch_max(now, Ordering::SeqCst);
                tokio::time::sleep(std::time::Duration::from_millis(delay_ms)).await;
                inflight.0.fetch_sub(1, Ordering::SeqCst);
                axum::Json(serde_json::json!({"status":200,"headers":{"tr_cont":"N"},
                    "payload":{"rsp_cd":"00000","g3204OutBlock":{},"g3204OutBlock1":[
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
    after: UsUpdateState,
}

async fn run_case(tag: &str, healthy: u64, count: usize, delay_ms: u64) -> Case {
    let _gate = crate::test_update_gate::us().await;
    let root_dir = crate::test_temp::TestTempDir::new(tag);
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    let symbols: Vec<String> = (0..count).map(|i| format!("T{i:03}")).collect();
    let refs: Vec<&str> = symbols.iter().map(String::as_str).collect();
    crate::collection_targets::test_admit(&root, &[], &refs);
    // A far-future trading date is never promoted, so every retry stays in the ledger
    // and the run measures dispatch, not canonical promotion.
    let date = "2099-01-02".to_string();
    let settled = daily_storage_settled_date(Utc::now().timestamp());
    let inflight = Arc::new((AtomicUsize::new(0), AtomicUsize::new(0), AtomicUsize::new(0)));
    let (url, server) = serve(healthy, delay_ms, settled.replace('-', ""), inflight.clone()).await;
    let state = state_for(&root, &url);
    save_update_state(&root, &UsUpdateState {
        daily_retries: symbols.iter().map(|s| retry_entry(s, &date)).collect(),
        ..Default::default()
    });
    DAILY_RETRY_FLUSHES.lock().unwrap().remove(&root);
    let started = std::time::Instant::now();
    run_due_daily_retries(state, 0).await;
    let elapsed = started.elapsed();
    let flushes = DAILY_RETRY_FLUSHES.lock().unwrap().get(&root).copied().unwrap_or(0);
    let after = checked_update_state(&root, false).unwrap();
    server.abort();
    Case {
        max_inflight: inflight.1.load(Ordering::SeqCst),
        calls: inflight.2.load(Ordering::SeqCst),
        elapsed,
        flushes,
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
/// the batched checkpoint stays readable by the normal state loader.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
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
    let canary_stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let stop = canary_stop.clone();
    let canary = tokio::spawn(async move {
        let mut worst = std::time::Duration::ZERO;
        while !stop.load(Ordering::SeqCst) {
            let before = std::time::Instant::now();
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
            worst = worst.max(before.elapsed().saturating_sub(std::time::Duration::from_millis(5)));
        }
        worst
    });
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
    }
    flusher.finish(&mut ledger, &mut st).await;
    let elapsed = started.elapsed();
    canary_stop.store(true, Ordering::SeqCst);
    let worst_stall = canary.await.unwrap();
    let flushes = DAILY_RETRY_FLUSHES.lock().unwrap().get(&root).copied().unwrap();
    eprintln!("bt67 scale: state {size} bytes, 12000 changes in {elapsed:?}, flushes={flushes}, worst runtime stall={worst_stall:?}");
    assert!(worst_stall < std::time::Duration::from_millis(100), "stall={worst_stall:?}");
    assert!(elapsed < std::time::Duration::from_secs(10), "elapsed={elapsed:?}");
    assert!(flushes <= 12_000usize.div_ceil(DAILY_RETRY_FLUSH_BATCH) + 2);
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
    let inflight = Arc::new((AtomicUsize::new(0), AtomicUsize::new(0), AtomicUsize::new(0)));
    let (url, server) = serve(1, 0, "20260904".into(), inflight).await;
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
