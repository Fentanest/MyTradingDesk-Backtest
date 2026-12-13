//! BT #72 structural regression guards.
//!
//! Each guard asserts a deterministic structural fact, never a tight wall-clock
//! budget. Measured latencies are printed for the operator and are not gates.
//! Synthetic ledger writes go through the production `StoreHandle` admission
//! and projection API only; this file owns no raw ledger access.

use std::sync::{
    atomic::{AtomicBool, AtomicU64, Ordering},
    Arc,
};
use std::time::{Duration, Instant};

use chrono::Timelike;
use serde_json::{json, Value};

use crate::candle_csv::sha;
use crate::candle_store::collection_gate;
use crate::series_ledger_store::writer::HotCommit;

const DAY: i64 = 1_788_307_200; // 2026-09-02T00:00:00Z, present in the fixture calendar.

fn fixture_rows(root: &str, coordinate: &str, tag: &str) -> Vec<crate::candle_csv::Row> {
    let body = format!("{{\"bt72-fixture\":\"{tag}\"}}");
    crate::candle_provenance::attribute_with(
        root,
        coordinate,
        &[crate::candle::Candle::new(
            DAY, 100.0, 101.0, 99.0, 100.5, 10.0,
        )],
        "D",
        vec![crate::candle_ingestion::ProviderProof {
            provider: "ls".into(),
            endpoint_tr: "bt72_fixture".into(),
            response_hash: sha(body.as_bytes()),
            request_hash: sha(format!("bt72-request:{tag}").as_bytes()),
            raw_response: body.clone(),
            end_proof: Some(crate::candle_ingestion::EndProof::TrContN),
            ..Default::default()
        }],
    )
    .unwrap()
}

fn commit_coordinate(
    handle: &Arc<crate::series_ledger_store::StoreHandle>,
    root: &str,
    coordinate: &str,
    sequence: usize,
) -> HotCommit {
    let rows = fixture_rows(root, coordinate, coordinate);
    let image: String = rows.iter().map(crate::candle_csv::Row::encode).collect();
    let permit = handle.try_new_write().expect("new-store write permit");
    crate::series_ledger_store::writer::apply_wal_rows(
        root,
        coordinate,
        &rows,
        None,
        &format!("bt72:{sequence}:{coordinate}"),
        &sha(image.as_bytes()),
        &permit,
    )
    .unwrap_or_else(|error| panic!("projection {coordinate}: {error:?}"))
}

#[test]
fn bt72_wf1_warm_commit_metadata_page_reads_at_most_3() {
    let (guard, handle, root) = crate::series_ledger_store::test_empty_physical_store();
    for index in 0..24 {
        let coordinate = format!("candle-store/us/D/BT{index:03}.csv");
        commit_coordinate(&handle, &root, &coordinate, index);
    }

    // A warm commit must not rescan every metadata page. The direct metrics of
    // every sample are asserted; the process-wide `last` snapshot is compared
    // only when no other synthetic commit interleaved (it is a global counter).
    let mut observed = None;
    let mut last_measured = None;
    for attempt in 0..32 {
        let before = crate::series_ledger_store::writer::wf1_metrics_snapshot();
        let coordinate = format!("candle-store/us/D/WA{attempt:03}.csv");
        let commit = commit_coordinate(&handle, &root, &coordinate, 100 + attempt);
        let after = crate::series_ledger_store::writer::wf1_metrics_snapshot();
        let measured = commit.metrics.metadata_page_reads as u64;
        last_measured = Some(measured);
        assert!(
            measured <= 3,
            "warm commit reread {measured} metadata pages (limit 3)"
        );
        assert!(
            after.commits_total > before.commits_total,
            "WF-1 commit counter did not advance"
        );
        if after.commits_total == before.commits_total + 1 {
            observed = Some((measured, after));
            break;
        }
    }
    match observed {
        Some((measured, snapshot)) => {
            eprintln!(
                "bt72_wf1 warm_commit_metadata_page_reads={measured} snapshot={:?} commits_total={}",
                snapshot, snapshot.commits_total
            );
            assert_eq!(snapshot.last_initial_metadata_page_reads, measured);
            assert!(
                snapshot.last_initial_metadata_page_reads <= 3,
                "warm commit reread {} metadata pages (limit 3)",
                snapshot.last_initial_metadata_page_reads
            );
        }
        None => eprintln!(
            "bt72_wf1 no uncontended sample after 32 attempts; direct warm reads stayed <=3 (measured={last_measured:?})"
        ),
    }
    drop(handle);
    drop(guard);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn bt72_blocking_work_does_not_starve_tokio_heartbeat_and_health_ready() {
    let ticks = Arc::new(AtomicU64::new(0));
    let release = Arc::new(AtomicBool::new(false));
    let heartbeat = {
        let ticks = ticks.clone();
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_millis(5)).await;
                ticks.fetch_add(1, Ordering::Relaxed);
            }
        })
    };
    let started = tokio::time::timeout(Duration::from_secs(5), async {
        while ticks.load(Ordering::Relaxed) == 0 {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    })
    .await;
    started.expect("heartbeat task must start");
    ticks.store(0, Ordering::Relaxed);

    // 20,000 calendar rows: the same shape as a checkpoint-scale synchronous
    // parse. It runs on the blocking pool, so the async workers stay free.
    let payload: Vec<Value> = (0..20_000)
        .map(|index| {
            json!({
                "date":format!("2026-09-{:02}", index % 28 + 1),
                "state":"confirmed_open",
                "index":index,
            })
        })
        .collect();
    let blocking = {
        let release = release.clone();
        tokio::task::spawn_blocking(move || {
            let encoded = serde_json::to_string(&payload).unwrap();
            while !release.load(Ordering::Relaxed) {
                let parsed: Vec<Value> = serde_json::from_str(&encoded).unwrap();
                std::hint::black_box(parsed);
            }
            encoded.len()
        })
    };

    let root = crate::test_temp::TestTempDir::new("bt72-ready-root");
    let ready_root = root.as_str().to_owned();
    let ready_started = Instant::now();
    let ready = tokio::time::timeout(
        Duration::from_secs(10),
        tokio::task::spawn_blocking(move || {
            crate::series_ledger_store::Startup::acquire(&ready_root).readiness()
        }),
    )
    .await
    .expect("/health/ready equivalent must answer while blocking work runs")
    .expect("readiness task");
    let ready_ms = ready_started.elapsed().as_millis();

    let observed = tokio::time::timeout(Duration::from_secs(5), async {
        while ticks.load(Ordering::Relaxed) < 8 {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    })
    .await;
    let ticks_observed = ticks.load(Ordering::Relaxed);
    release.store(true, Ordering::Relaxed);
    blocking.await.expect("blocking work");
    heartbeat.abort();
    eprintln!("bt72_heartbeat ticks={ticks_observed} ready_ms={ready_ms}");

    observed.expect("heartbeat must keep ticking while blocking work runs");
    assert!(
        ticks_observed >= 5,
        "heartbeat ticked only {ticks_observed} times under blocking work"
    );
    assert_eq!(ready["ready"], json!(true));
}

#[test]
fn bt72_empty_store_and_paused_collectors_block_all_broker_calls() {
    let base = crate::test_temp::TestTempDir::new("bt72-empty-paused");
    let root = base.join("data");
    std::fs::create_dir_all(&root).unwrap();
    // compose bind-mounts this empty sibling even on a fresh installation.
    std::fs::create_dir_all(base.join("data-kis-reimport")).unwrap();
    let root_str = root.to_str().unwrap().to_owned();
    std::fs::create_dir_all(root.join("candle-ingestion")).unwrap();
    std::fs::write(
        root.join("candle-ingestion/collectors-paused.json"),
        br#"{"paused": true, "reason": "bt72-test"}"#,
    )
    .unwrap();

    // A genuinely empty root must select the new physical-v2 store without
    // error; no legacy checkpoint is synthesized.
    let owner = crate::series_ledger_store::open_owner(&root).unwrap();
    assert!(crate::series_ledger_store::initialize_empty_new_store(
        &root,
        chrono::Utc::now(),
        crate::data_integrity_ledger::ReconcileLimits::from_env(),
    )
    .unwrap());
    let selection = owner.try_read_view().unwrap().selection();
    assert_eq!(selection, crate::series_ledger_store::StoreSelection::New);

    assert!(collection_gate::paused(&root_str));
    let collector = collection_gate::collector(&root_str)
        .err()
        .expect("paused gate must refuse collectors");
    assert!(
        collector.to_string().contains("collectors_paused_or_maintenance"),
        "{collector}"
    );
    let campaign = collection_gate::us_campaign(&root_str, None)
        .err()
        .expect("paused gate must refuse US campaigns");
    assert!(
        campaign.to_string().contains("collectors_paused_or_maintenance"),
        "{campaign}"
    );
    // The status endpoint path returns success with paused=true, so a caller
    // observes 200 (never 503) and no transport is constructed or used.
    let status = collection_gate::control(&root_str, "status").unwrap();
    assert_eq!(status["paused"], json!(true));
    assert_eq!(status["writers"], json!(0));
}

// ── TZ boundaries ───────────────────────────────────────────────────────────
// Explicit instants only: no host clock and no `Local` conversion is consulted.

fn utc(year: i32, month: u32, day: u32, hour: u32, minute: u32) -> i64 {
    chrono::NaiveDate::from_ymd_opt(year, month, day)
        .unwrap()
        .and_hms_opt(hour, minute, 0)
        .unwrap()
        .and_utc()
        .timestamp()
}

/// KST wall clock for an explicit instant (KST has no DST). The value is a
/// naive wall clock, exactly what the venue window contract consumes.
fn kst(year: i32, month: u32, day: u32, hour: u32, minute: u32) -> chrono::NaiveDateTime {
    chrono::NaiveDate::from_ymd_opt(year, month, day)
        .unwrap()
        .and_hms_opt(hour, minute, 0)
        .unwrap()
}

/// 2026-09-10 is a Thursday in EDT (UTC-4), so ET 09:30 is 13:30Z and ET 20:00
/// is 00:00Z on 09-11.
#[test]
fn bt72_tz_boundaries_are_independent_of_container_tz() {
    use crate::us_session;

    assert_eq!(us_session::at(utc(2026, 9, 10, 13, 29)).code, us_session::PREMARKET);
    assert_eq!(us_session::at(utc(2026, 9, 10, 13, 30)).code, us_session::REGULAR);
    assert_eq!(us_session::at(utc(2026, 9, 10, 23, 59)).code, us_session::AFTER);
    assert_eq!(us_session::at(utc(2026, 9, 11, 0, 0)).code, us_session::DAYTIME);

    // ET 20:00 advances the settled regular session; ET 09:30 advances storage.
    assert_eq!(
        crate::us_candle_store::full_session_settled_date(utc(2026, 9, 10, 23, 59)),
        "2026-09-09"
    );
    assert_eq!(
        crate::us_candle_store::full_session_settled_date(utc(2026, 9, 11, 0, 0)),
        "2026-09-10"
    );
    assert_eq!(
        crate::us_candle_store::daily_storage_settled_date(utc(2026, 9, 10, 13, 29)),
        "2026-09-08"
    );
    assert_eq!(
        crate::us_candle_store::daily_storage_settled_date(utc(2026, 9, 10, 13, 30)),
        "2026-09-09"
    );

    // KRX first trade is the 08:30 contract boundary (KST).
    assert!(!crate::candle_store::venue_live_window_open(
        "krx",
        kst(2026, 9, 10, 0, 0)
    ));
    assert!(!crate::candle_store::venue_live_window_open(
        "krx",
        kst(2026, 9, 10, 8, 29)
    ));
    assert!(crate::candle_store::venue_live_window_open(
        "krx",
        kst(2026, 9, 10, 8, 30)
    ));
    assert!(crate::candle_store::venue_live_window_open(
        "krx",
        kst(2026, 9, 10, 8, 59)
    ));
    assert!(!crate::candle_store::venue_live_window_open(
        "krx",
        kst(2026, 9, 12, 9, 0)
    ));
    assert_eq!(kst(2026, 9, 10, 0, 0).hour(), 0);
}
