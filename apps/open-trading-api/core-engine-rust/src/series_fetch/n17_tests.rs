//! N17 real cached fetch and registered HTTP regressions. Only local synthetic
//! roots and provider closures are used; constructing configured EngineState or
//! replacing provider outcomes with a clock failure would invalidate the test.
use super::*;

// N13-F1 requires the legacy HTTP reader to prove both its calendar generation
// and a non-empty canonical history store. These fixtures seed that real read
// path; bypassing the proof in product code would invalidate the contract under
// test. The historical row predates the live leg asserted below.
use chrono::{DateTime, Utc};
use serde_json::{json, Value};
use std::{
    cell::RefCell,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    },
    time::Duration,
};

#[derive(Clone)]
pub(super) struct Mock {
    rows: Vec<candle::Candle>,
    delay: u64,
    fail: bool,
    boundary_proven: bool,
    termination: &'static str,
    calls: Arc<AtomicUsize>,
}
thread_local! {static MOCK: RefCell<Option<Mock>>=const {RefCell::new(None)};}
struct MockGuard;
impl Drop for MockGuard {
    fn drop(&mut self) {
        MOCK.with(|m| *m.borrow_mut() = None);
    }
}
fn install(mock: Mock) -> MockGuard {
    MOCK.with(|m| {
        assert!(m.borrow().is_none());
        *m.borrow_mut() = Some(mock)
    });
    MockGuard
}
pub(super) fn minute_mock() -> Option<Mock> {
    MOCK.with(|m| m.borrow().clone())
}
pub(super) fn daily_reply() -> Option<(Option<candle::Candle>, LiveLegOutcome)> {
    let m = minute_mock()?;
    m.calls.fetch_add(1, Ordering::SeqCst);
    today_authority::test_advance(Duration::from_secs(m.delay));
    Some((
        m.rows.first().copied(),
        if m.fail {
            LiveLegOutcome::Failed("fixture failure".into())
        } else if m.rows.is_empty() {
            LiveLegOutcome::NoBarInBucket
        } else {
            LiveLegOutcome::Bars(1)
        },
    ))
}
impl Mock {
    pub async fn run(
        self,
        _since: i64,
        progress: crate::ls_rest::MinuteWalkProgress,
    ) -> anyhow::Result<crate::ls_rest::MinuteWalk> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        today_authority::test_advance(Duration::from_secs(self.delay));
        let walk = crate::ls_rest::MinuteWalk {
            rows: self.rows,
            pages: 1,
            termination: self.termination.into(),
            generation_id: "synthetic-acquisition".into(),
            boundary_proven: self.boundary_proven,
        };
        if self.fail {
            *progress.lock().unwrap() = Some(walk);
            anyhow::bail!("fixture failure");
        }
        Ok(walk)
    }
}
fn at(s: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc)
}
fn clock() -> DateTime<Utc> {
    at("2026-09-04T09:03:00+09:00")
}
static HTTP_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
struct Root(std::path::PathBuf, std::sync::MutexGuard<'static, ()>);
impl Root {
    fn new() -> Self {
        let guard = HTTP_TEST_LOCK.lock().unwrap();
        TODAY_DAILY_CACHE
            .lock()
            .unwrap()
            .retain(|k, _| !k.contains(":005930:"));
        TODAY_MINUTE_CACHE.remove_symbol_for_test("005930");
        static ID: AtomicUsize = AtomicUsize::new(0);
        let p = std::env::temp_dir().join(format!(
            "n17-rust-fixture-{}-{}",
            std::process::id(),
            ID.fetch_add(1, Ordering::SeqCst)
        ));
        std::fs::create_dir_all(&p).unwrap();
        Self(p, guard)
    }
    fn root(&self) -> &str {
        let _guard = &self.1;
        self.0.to_str().unwrap()
    }
    fn calendar(&self) {
        let p = self.0.join("shared/market-calendar/market-ledger.json");
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        let ledger = crate::data_integrity_ledger::MarketCalendarLedger {
            schema_version: 2,
            writer_revision: crate::data_integrity_ledger::HOLIDAY_WRITER_REVISION.into(),
            generated_at: "n17-synthetic".into(),
            entries: vec![crate::candle_expectations::tests::ordinary(
                "kr",
                "krx",
                clock().with_timezone(&chrono_tz::Asia::Seoul).date_naive(),
            )],
        };
        std::fs::write(p, serde_json::to_vec(&ledger).unwrap()).unwrap();
    }
    fn state(&self) -> Arc<EngineState> {
        Arc::new(EngineState {
            candles: crate::candle::CandleStore::new(),
            historical_candles: crate::historical_reader::HistoricalCandleCache::new(),

            http: reqwest::Client::builder().no_proxy().build().unwrap(),

            ls_auth: None,
            candle_ingestion: Arc::new(
                crate::candle_ingestion::CandleIngestionService::open(self.root()).unwrap(),
            ),
            data_root: self.root().into(),
            gateway_internal_url: "http://127.0.0.1:1".into(),

            backtest_jobs: crate::backtester::JobStore::new(),

        })
    }
}

fn write_history(root: &str) {
    for timeframe in ["D", "W", "1m"] {
        let key = crate::historical_reader::HistoricalKey {
            asset: crate::historical_reader::AssetClass::EquityKr,
            market: "krx".into(),
            symbol: "005930".into(),
            timeframe: timeframe.into(),
            physical_id: None,
            identity_map_revision: None,
        };
        let path = key.store_path(root).unwrap();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "1788307200,99,101,98,100,10\n").unwrap();
    }
}
impl Drop for Root {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).unwrap();
    }
}
fn rows() -> Vec<candle::Candle> {
    (1..=3)
        .map(|n| {
            candle::Candle::new(
                clock().timestamp() - 180 + n * 60,
                100.,
                103.,
                99.,
                102.,
                10.,
            )
        })
        .collect()
}
fn mock(delay: u64, fail: bool, rows: Vec<candle::Candle>) -> Mock {
    Mock {
        rows,
        delay,
        fail,
        boundary_proven: true,
        termination: "previous_day",
        calls: Arc::new(AtomicUsize::new(0)),
    }
}
fn expired(p: &Value) {
    assert_eq!(p["current_bar_state"], "missing_retryable");
    assert!(p["current_bar_ts"].is_null());
    assert_eq!(p["client_ttl_sec"], 0);
    assert_eq!(
        p["intraday_evidence_result"]["error"],
        "cache_authority_expired"
    );
    assert_eq!(p["stale"], true);
}
async fn http(state: Arc<EngineState>, query: &str) -> Vec<u8> {
    let ledger = crate::data_integrity_ledger::MarketCalendarLedger {
        schema_version: 2,
        writer_revision: crate::data_integrity_ledger::HOLIDAY_WRITER_REVISION.into(),
        generated_at: "n17-synthetic".into(),
        entries: vec![crate::candle_expectations::tests::ordinary(
            "kr",
            "krx",
            clock().with_timezone(&chrono_tz::Asia::Seoul).date_naive(),
        )],
    };
    let calendar =
        std::path::Path::new(&state.data_root).join("shared/market-calendar/market-ledger.json");
    std::fs::create_dir_all(calendar.parent().unwrap()).unwrap();
    std::fs::write(calendar, serde_json::to_vec(&ledger).unwrap()).unwrap();
    write_history(&state.data_root);
    let app = axum::Router::new()
        .route(
            "/api/candles/:code",
            axum::routing::get(crate::store_routes::candles_read),
        )
        .with_state(state);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let task = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let response = reqwest::Client::builder()
        .no_proxy()
        .build()
        .unwrap()
        .get(format!("http://{address}/api/candles/005930?{query}"))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), 200);
    let bytes = response.bytes().await.unwrap().to_vec();
    task.abort();
    let _ = task.await;
    bytes
}
#[tokio::test]
async fn n17_rust_cache_daily_http_deadline_and_rows() {
    let r = Root::new();
    let c = today_authority::TestClock::at(clock());
    let day = clock()
        .date_naive()
        .and_hms_opt(0, 0, 0)
        .unwrap()
        .and_utc()
        .timestamp();
    let m = mock(
        31,
        false,
        vec![candle::Candle::new(day, 100., 103., 99., 102., 10.)],
    );
    let calls = m.calls.clone();
    let _guard = install(m);
    let bytes = http(r.state(), "venue=krx&period=D&include_today=true").await;
    export("daily", &bytes);
    let p: Value = serde_json::from_slice(&bytes).unwrap();
    expired(&p);
    assert_eq!(p["live_leg_outcome"], "bars");
    assert_eq!(p["candles"].as_array().unwrap().len(), 2);
    assert_eq!(p["candles"][0]["ts"], 1788307200_i64);
    assert_eq!(p["candles"][0]["close"], 100.0);
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert!(today_daily_cache_get("krx:005930:D:2026-09-04").is_none());
    c.advance(Duration::from_secs(1));
}
#[tokio::test]
async fn n17_rust_cache_minute_http_and_golden() {
    let r = Root::new();
    r.calendar();
    let _clock = today_authority::TestClock::at(clock());
    let m = mock(46, false, rows());
    let calls = m.calls.clone();
    let _guard = install(m);
    let bytes = http(r.state(), "venue=krx&period=3m&window=today").await;
    let p: Value = serde_json::from_slice(&bytes).unwrap();
    expired(&p);
    assert_eq!(p["candles"].as_array().unwrap().len(), 1, "{p}");
    assert_eq!(p["coverage_status"], "partial");
    assert_eq!(p["day_final"], false);
    assert_eq!(
        p["source_diagnostics"]["provider_termination"],
        "previous_day"
    );
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    if let Ok(path) = std::env::var("N17_RUST_GOLDEN_OUT") {
        std::fs::write(path, &bytes).unwrap();
    }
}
#[tokio::test]
async fn n15_e_today_route_retains_partial_rows_and_fetches_tail_during_prefix_cooldown() {
    let r = Root::new();
    r.calendar();
    let at = clock() + chrono::Duration::seconds(60);
    let virtual_clock = today_authority::TestClock::at(at);
    let all = rows();
    let mut partial = mock(0, false, all[..2].to_vec());
    partial.termination = "page_cap";
    partial.boundary_proven = false;
    let first_calls = partial.calls.clone();
    {
        let _mock = install(partial);
        let first =
            crate::store_routes::today::read_sources(r.root(), None, "005930", "krx", at).await;
        assert_eq!(
            first["source_diagnostics"]["provider_termination"],
            "page_cap"
        );
        assert_eq!(first_calls.load(Ordering::SeqCst), 1);
        assert!(
            first["provider_missing_range"]["end_ts_exclusive"]
                .as_i64()
                .unwrap()
                > first["provider_missing_range"]["start_ts"]
                    .as_i64()
                    .unwrap()
        );
        assert_eq!(
            first["provider_prefix_retry_after"],
            serde_json::json!((at + chrono::Duration::seconds(300)).to_rfc3339())
        );
    }
    virtual_clock.advance(Duration::from_secs(20));
    let tail = mock(0, false, all[2..].to_vec());
    let tail_calls = tail.calls.clone();
    {
        let _mock = install(tail);
        let second = crate::store_routes::today::read_sources(
            r.root(),
            None,
            "005930",
            "krx",
            at + chrono::Duration::seconds(20),
        )
        .await;
        assert_eq!(
            second["source_diagnostics"]["provider_termination"],
            "page_cap_cooldown_tail"
        );
        assert_eq!(tail_calls.load(Ordering::SeqCst), 1);
        assert!(
            second["provider_missing_range"]["end_ts_exclusive"]
                .as_i64()
                .unwrap()
                > second["provider_missing_range"]["start_ts"]
                    .as_i64()
                    .unwrap()
        );
        assert_eq!(
            second["provider_prefix_retry_after"],
            serde_json::json!((at + chrono::Duration::seconds(300)).to_rfc3339())
        );
        assert_eq!(second["candles"].as_array().unwrap().len(), 1, "{second}");
        assert_eq!(second["coverage"]["observed_count"], 0, "{second}");
        assert_eq!(second["coverage_status"], "partial");
        assert_eq!(second["candles"][0]["stale"], true);
        assert_eq!(second["candles"][0]["capture_coverage"], "partial");
        assert_eq!(second["client_ttl_sec"], 0);
    }
}
#[tokio::test]
async fn n15_e_retained_prefix_stale_and_new_tail_fresh_in_today_and_legacy() {
    let r = Root::new();
    r.calendar();
    write_history(r.root());
    let at = clock() + chrono::Duration::seconds(60);
    let virtual_clock = today_authority::TestClock::at(at);
    let mut partial = mock(0, false, rows());
    partial.termination = "page_cap";
    partial.boundary_proven = false;
    {
        let _mock = install(partial);
        let _ = crate::store_routes::today::read_sources(r.root(), None, "005930", "krx", at).await;
    }
    virtual_clock.advance(Duration::from_secs(40));
    let tail_row = candle::Candle::new(clock().timestamp() + 60, 100., 103., 99., 102., 10.);
    {
        let _mock = install(mock(0, false, vec![tail_row]));
        let p = crate::store_routes::today::read_sources(
            r.root(),
            None,
            "005930",
            "krx",
            at + chrono::Duration::seconds(40),
        )
        .await;
        let candles = p["candles"].as_array().unwrap();
        assert!(
            candles
                .iter()
                .any(|c| c["stale"] == true && c["capture_coverage"] == "partial"),
            "{p}"
        );
        assert!(candles.iter().any(|c| c["stale"] == false), "{p}");
        assert_eq!(p["stale"], true);
        assert_eq!(p["client_ttl_sec"], 0);
    }
    let _mock = install(mock(0, false, vec![tail_row]));
    let p: Value =
        serde_json::from_slice(&http(r.state(), "venue=krx&period=1m&include_today=true").await)
            .unwrap();
    let candles = p["candles"].as_array().unwrap();
    assert!(
        candles
            .iter()
            .any(|c| c["stale"] == true && c["capture_coverage"] == "partial"),
        "{p}"
    );
    assert!(candles.iter().any(|c| c["stale"] == false), "{p}");
    assert_eq!(p["client_ttl_sec"], 0);
}
#[tokio::test]
async fn n16_d1_real_calendar_or_store_change_releases_prefix_cooldown_in_today_route() {
    for changed in ["calendar", "store"] {
        let r = Root::new();
        r.calendar();
        let at = clock() + chrono::Duration::seconds(60);
        let virtual_clock = today_authority::TestClock::at(at);
        let mut partial = mock(0, false, rows());
        partial.termination = "page_cap";
        partial.boundary_proven = false;
        {
            let _mock = install(partial);
            let _ =
                crate::store_routes::today::read_sources(r.root(), None, "005930", "krx", at).await;
        }
        virtual_clock.advance(Duration::from_secs(20));
        if changed == "calendar" {
            r.calendar();
        } else {
            write_history(r.root());
        }
        let next = mock(0, false, rows());
        let calls = next.calls.clone();
        {
            let _mock = install(next);
            let p = crate::store_routes::today::read_sources(
                r.root(),
                None,
                "005930",
                "krx",
                at + chrono::Duration::seconds(20),
            )
            .await;
            assert_eq!(
                p["source_diagnostics"]["provider_termination"], "previous_day",
                "{changed}: {p}"
            );
            assert_eq!(calls.load(Ordering::SeqCst), 1);
        }
    }
}
#[tokio::test]
async fn n17_rust_cache_minute_legacy_wrapper() {
    let r = Root::new();
    let _clock = today_authority::TestClock::at(clock());
    let _guard = install(mock(46, false, rows()));
    let bytes = http(r.state(), "venue=krx&period=3m&include_today=true").await;
    export("minute", &bytes);
    let p: Value = serde_json::from_slice(&bytes).unwrap();
    expired(&p);
    assert_eq!(p["live_leg_outcome"], "bars");
    assert_eq!(p["live_leg_rows"], 3);
}
#[tokio::test]
async fn n17_rust_cache_failure_preserves_partial_acquisition() {
    for delay in [0, 46] {
        let _clock = today_authority::TestClock::at(clock());
        let m = mock(delay, true, rows());
        let raw =
            fetch_today_minute_cached(&format!("fail{delay}"), "krx", clock(), true, |s, p| {
                m.run(s, p)
            })
            .await;
        assert_eq!(raw.rows.len(), 3);
        assert!(raw.outcome.failure().is_some());
        assert_eq!(raw.pages, 1);
        assert_eq!(raw.termination, "provider_error");
        assert!(!raw.boundary_proven);
        assert_eq!(
            today_authority::now() >= raw.authority.unwrap().expires_at,
            delay > 0
        );
        let selector = today_minute_selector(
            &format!("fail{delay}"),
            "krx",
            clock().with_timezone(&chrono_tz::Asia::Seoul).date_naive(),
        );
        assert!(TODAY_MINUTE_CACHE
            .get_current(&selector, today_authority::now())
            .is_err());
    }
}
#[tokio::test]
async fn n17_rust_cache_final_metadata_fence() {
    let r = Root::new();
    r.calendar();
    let _clock = today_authority::TestClock::at(clock());
    let _guard = install(mock(0, false, rows()));
    let _hook = crate::intraday_adapter::kr_test_hook(Box::new(|_, phase| {
        if phase == "after_evidence" {
            today_authority::test_advance(Duration::from_secs(45));
        }
    }));
    let p =
        crate::store_routes::today::read_sources(r.root(), None, "999971", "krx", clock()).await;
    expired(&p);
    assert_eq!(p["candles"].as_array().unwrap().len(), 1);
    let selector = today_minute_selector(
        "999971",
        "krx",
        clock().with_timezone(&chrono_tz::Asia::Seoul).date_naive(),
    );
    assert!(TODAY_MINUTE_CACHE
        .get_current(&selector, today_authority::now())
        .is_err());
}
#[test]
fn n17_rust_cache_absolute_equality_and_day_boundary() {
    static CACHE: TodayLegCache<u8> =
        std::sync::LazyLock::new(|| std::sync::Mutex::new(std::collections::HashMap::new()));
    let c = today_authority::TestClock::at(clock());
    let a = TodayLegAuthority::new(clock(), Duration::from_secs(30));
    assert!(today_leg_cache_put(&CACHE, "edge".into(), 1, a.expires_at));
    c.advance(Duration::from_secs(29));
    assert_eq!(today_leg_cache_get(&CACHE, "edge"), Some(1));
    c.advance(Duration::from_secs(1));
    assert_eq!(today_leg_cache_get(&CACHE, "edge"), None);
    assert!(!today_leg_cache_put(
        &CACHE,
        "equal".into(),
        1,
        a.expires_at
    ));
    let late = at("2026-09-04T23:59:59+09:00");
    assert_eq!(
        TodayLegAuthority::new(late, Duration::from_secs(45)).expires_at,
        std::time::SystemTime::from(at("2026-09-05T00:00:00+09:00"))
    );
}
#[tokio::test]
async fn n17_rust_cache_fresh_daily_hit_and_expiry_requery() {
    let r = Root::new();
    let c = today_authority::TestClock::at(clock());
    let m = mock(0, false, rows());
    let calls = m.calls.clone();
    let _guard = install(m);
    let p: Value =
        serde_json::from_slice(&http(r.state(), "venue=krx&period=D&include_today=true").await)
            .unwrap();
    assert_eq!(p["current_bar_state"], "present");
    let expiry = p["retry_at"].clone();
    let key = "krx:005930:D:2026-09-04";
    let entry = today_daily_cache_get(key).unwrap();
    assert_eq!(
        json!(DateTime::<Utc>::from(entry.2.unwrap().expires_at).to_rfc3339()),
        expiry
    );
    c.advance(Duration::from_secs(29));
    let hit: Value =
        serde_json::from_slice(&http(r.state(), "venue=krx&period=D&include_today=true").await)
            .unwrap();
    assert_eq!(hit["retry_at"], expiry);
    assert_eq!(hit["client_ttl_sec"], 1);
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    c.advance(Duration::from_secs(1));
    let next: Value =
        serde_json::from_slice(&http(r.state(), "venue=krx&period=D&include_today=true").await)
            .unwrap();
    assert_ne!(next["retry_at"], expiry);
    assert_eq!(calls.load(Ordering::SeqCst), 2);
}
#[tokio::test]
async fn n17_rust_cache_closed_no_row_and_guard_are_distinct() {
    let r = Root::new();
    let start = at("2026-09-03T23:59:59+09:00");
    let _c = today_authority::TestClock::at(start);
    let m = mock(2, false, vec![]);
    let calls = m.calls.clone();
    let _guard = install(m);
    let p: Value =
        serde_json::from_slice(&http(r.state(), "venue=krx&period=D&include_today=true").await)
            .unwrap();
    expired(&p);
    assert_eq!(p["live_leg_outcome"], "no_row");
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    let next: Value =
        serde_json::from_slice(&http(r.state(), "venue=krx&period=D&include_today=true").await)
            .unwrap();
    assert_eq!(next["live_leg_outcome"], "skipped");
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert_ne!(
        next["intraday_evidence_result"]["error"],
        "cache_authority_expired"
    );
    assert_eq!(next["trading_date"], "2026-09-04");
}
#[test]
fn n17_rust_cache_put_checks_after_mutex_wait() {
    static CACHE: TodayLegCache<u8> =
        std::sync::LazyLock::new(|| std::sync::Mutex::new(std::collections::HashMap::new()));
    let c = today_authority::TestClock::at(clock());
    let shared = c.shared();
    let a = TodayLegAuthority::new(clock(), Duration::from_secs(30));
    let held = CACHE.lock().unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    let worker = std::thread::spawn(move || {
        let _clock = today_authority::TestClock::attach(shared);
        tx.send(()).unwrap();
        today_leg_cache_put(&CACHE, "lock".into(), 1, a.expires_at)
    });
    rx.recv().unwrap();
    c.advance(Duration::from_secs(30));
    drop(held);
    assert!(!worker.join().unwrap());
    assert!(CACHE.lock().unwrap().is_empty());
}
#[tokio::test]
async fn n17_rust_cache_gate_wait_keeps_original_deadline() {
    let c = today_authority::TestClock::at(clock());
    let key = "krx:999972:2026-09-04";
    let gate = today_leg_gate(key);
    let held = gate.lock().await;
    let m = mock(0, false, rows());
    let calls = m.calls.clone();
    let worker = tokio::spawn(async move {
        fetch_today_minute_cached("999972", "krx", clock(), true, |s, p| m.run(s, p)).await
    });
    tokio::task::yield_now().await;
    c.advance(Duration::from_secs(45));
    drop(held);
    let raw = worker.await.unwrap();
    assert_eq!(raw.rows.len(), 3);
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    let selector = today_minute_selector(
        "999972",
        "krx",
        clock().with_timezone(&chrono_tz::Asia::Seoul).date_naive(),
    );
    assert!(TODAY_MINUTE_CACHE
        .get_current(&selector, today_authority::now())
        .is_err());
    let mut p = json!({"candles":[]});
    raw.authority.unwrap().finish(&mut p);
    expired(&p);
}

fn export(kind: &str, bytes: &[u8]) {
    if let Ok(dir) = std::env::var("N17_RUST_GOLDEN_DIR") {
        std::fs::write(
            std::path::Path::new(&dir).join(format!("rust-{kind}-expired.json")),
            bytes,
        )
        .unwrap();
    }
}

#[tokio::test]
async fn n17_rust_cache_closed_weekly_opening_bound() {
    let r = Root::new();
    let opening = at("2026-09-04T00:00:00+09:00")
        + chrono::Duration::minutes(i64::from(crate::domestic_session::venue_first_trade_minute("krx")));
    let before = opening - chrono::Duration::seconds(1);
    let _clock = today_authority::TestClock::at(before);
    let m = mock(2, false, vec![]);
    let calls = m.calls.clone();
    let _guard = install(m);
    let bytes = http(r.state(), "venue=krx&period=W&include_today=true").await;
    let p: Value = serde_json::from_slice(&bytes).unwrap();
    expired(&p);
    assert_eq!(p["live_leg_outcome"], "no_row");
    assert_eq!(p["retry_at"], opening.to_rfc3339());
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert!(today_daily_cache_get("krx:005930:W:2026-09-04").is_none());
}

#[tokio::test]
async fn n17_rust_cache_absent_leg_store_final_and_calendar_guards() {
    let r = Root::new();
    let m = mock(46, false, rows());
    let calls = m.calls.clone();
    let unknown = {
        let _clock = today_authority::TestClock::at(clock());
        let _guard = install(m);
        crate::store_routes::today::read_sources(r.root(), None, "005930", "krx", clock()).await
    };
    assert_eq!(unknown["calendar_state"], "Unknown");
    assert_eq!(unknown["candles"].as_array().unwrap().len(),1);
    let value = &unknown["candles"][0];
    assert_eq!(value["ts"],clock().timestamp()-180);
    assert_eq!(["open","high","low","close","volume"].map(|key|value[key].as_f64().unwrap()),[100.,103.,99.,102.,30.]);
    assert_eq!(unknown["intraday_evidence_result"]["error"],"cache_authority_expired");
    assert_eq!(calls.load(Ordering::SeqCst),1);
    r.calendar();
    let before = crate::store_routes::today::read_sources(
        r.root(),
        None,
        "005930",
        "krx",
        at("2026-09-04T00:00:00+09:00"),
    )
    .await;
    assert_eq!(before["current_bar_state"], "not_expected");
    assert!(before.get("stale_reason").is_none());
    let e = crate::candle_expectations::ExpectationEngine::load(&r.0, 0).unwrap();
    let grid = e
        .expected_live_slots("J", clock().date_naive(), "1m")
        .unwrap();
    let path = r.0.join("candle-store/krx/1m/005930.csv");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let mut body = String::new();
    for slot in &grid.slots {
        let mut row = crate::candle_csv::Row {
            candle: candle::Candle::new(slot.ts_end, 100., 103., 99., 102., 10.),
            source: "ls".into(),
            price_basis: "adjusted".into(),
            proof_id: "a".repeat(64),
            row_hash: String::new(),
        };
        row.seal();
        body.push_str(&row.encode());
    }
    std::fs::write(path, body).unwrap();
    let final_day = crate::store_routes::today::read_sources(
        r.root(),
        None,
        "005930",
        "krx",
        at("2026-09-04T23:00:00+09:00"),
    )
    .await;
    assert_eq!(final_day["day_final"], true, "{final_day}");
    assert_eq!(final_day["coverage_status"], "complete");
    assert_eq!(
        final_day["source_diagnostics"]["provider_termination"],
        "skipped_by_guard"
    );
    assert!(final_day.get("stale_reason").is_none());
    assert_ne!(
        final_day["intraday_evidence_result"]["error"],
        "cache_authority_expired"
    );
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn n17_rust_cache_r1_legacy_retry_preserves_no_row_and_negative_cooldown() {
    for period in ["D", "3m"] {
        for failed in [false, true] {
            let r = Root::new();
            let _clock = today_authority::TestClock::at(clock());
            let m = mock(0, failed, vec![]);
            let calls = m.calls.clone();
            let _guard = install(m);
            let bytes = http(
                r.state(),
                &format!("venue=krx&period={period}&include_today=true"),
            )
            .await;
            let p: Value = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(
                p["live_leg_outcome"],
                if failed { "error" } else { "no_row" }
            );
            assert_eq!(p["current_bar_state"], "missing_retryable");
            let negative = period == "3m" && failed;
            let retry = clock() + chrono::Duration::seconds(if negative { 5 } else { 0 });
            assert_eq!(
                p["retry_at"],
                retry.to_rfc3339(),
                "{period} failed={failed}: {p}"
            );
            assert_eq!(p["client_ttl_sec"], if negative { 5 } else { 0 });
            assert!(
                p.get("stale_reason").is_none(),
                "retry timing is not source expiry"
            );
            assert_eq!(p["candles"].as_array().unwrap().len(), 1);
            assert_eq!(p["candles"][0]["ts"], 1788307200_i64);
            assert_eq!(p["candles"][0]["close"], 100.0);
            assert_eq!(calls.load(Ordering::SeqCst), 1);
        }
    }
}

#[tokio::test]
async fn p5f4_store_routes_minute_acquisition_uses_completed_bucket_end() {
    let root = Root::new();
    let _clock = today_authority::TestClock::at(clock());
    let _mock = install(mock(0, false, rows()[..2].to_vec()));
    let body: Value = serde_json::from_slice(&http(root.state(), "venue=krx&period=3m&include_today=true").await).unwrap();
    let bar = body["candles"].as_array().unwrap().iter()
        .find(|bar| bar["ts"] == clock().timestamp()).expect("09:03 end bucket");
    assert_eq!(bar["source_acquired_at"], clock().to_rfc3339());
}

#[tokio::test]
async fn p5f4_store_routes_minute_live_merge_keeps_right_closed_volume() {
    let root = Root::new();
    let _clock = today_authority::TestClock::at(clock());
    let _mock = install(mock(0, false, rows()));
    let body: Value = serde_json::from_slice(&http(root.state(), "venue=krx&period=3m&include_today=true").await).unwrap();
    let live: Vec<_> = body["candles"].as_array().unwrap().iter()
        .filter(|bar| bar["ts"].as_i64().unwrap() >= clock().timestamp() - 180).collect();
    assert_eq!(live.len(), 1, "{body}");
    assert_eq!(live[0]["ts"], clock().timestamp());
    assert_eq!(live[0]["volume"], 30.0); // 09:01, 09:02, 09:03 all belong to 09:03
}

#[tokio::test]
async fn today_without_calendar_keeps_provider_rows() {
    let r = Root::new(); // deliberately no calendar or stored rows
    let at = at("2026-11-02T09:04:00+09:00");
    let _clock = today_authority::TestClock::at(at);
    let first = at.timestamp() - 180;
    let m = mock(0,false,vec![candle::Candle::new(first,10.,12.,9.,11.,2.),candle::Candle::new(first+120,11.,15.,10.,14.,3.)]);
    let calls = m.calls.clone();
    let _guard = install(m);
    let body = crate::store_routes::today::read_sources(r.root(),None,"005930","krx",at).await;
    assert_eq!(calls.load(Ordering::SeqCst),1);
    assert_eq!(body["candles"].as_array().unwrap().len(),1,"{body}");
    let bar = &body["candles"][0];
    assert_eq!(bar["ts"],first-60);
    assert_eq!(["open","high","low","close","volume"].map(|key|bar[key].as_f64().unwrap()),[10.,15.,9.,14.,5.]);
    assert_eq!(body["calendar_state"],"Unknown");
    assert_eq!(body["expected_slots"],json!([]));
}
