//! BT #121: KR backfill — bounded batch commits that keep per-page provenance and
//! crash replay, visible leg failures, and the single backfill throttle contract.
use super::*;
use super::super::kis_pages::{self, Journal};
use sha2::{Digest, Sha256};
use std::path::PathBuf;

struct Gateway {
    url: String,
    queries: Arc<Mutex<Vec<BTreeMap<String, String>>>>,
    server: tokio::task::JoinHandle<()>,
}

/// Daily KIS mock. `hang_at` makes that 1-based request never answer, so a test
/// can drop the walk while earlier pages are durable but not yet merged.
async fn gateway(dates: Vec<String>, hang_at: Option<usize>) -> Gateway {
    let queries = Arc::new(Mutex::new(Vec::new()));
    let seen = queries.clone();
    let app = axum::Router::new().route(
        "/internal/candle-ingestion/domestic-equity/:code",
        axum::routing::get(
            move |axum::extract::Query(query): axum::extract::Query<BTreeMap<String, String>>| {
                let (seen, dates) = (seen.clone(), dates.clone());
                async move {
                    let number = {
                        let mut seen = seen.lock().unwrap();
                        seen.push(query.clone());
                        seen.len()
                    };
                    if hang_at == Some(number) {
                        std::future::pending::<()>().await;
                    }
                    let from = query.get("from").cloned().unwrap_or_default();
                    let to = query.get("to").cloned().unwrap_or_default();
                    let rows: Vec<_> = dates
                        .iter()
                        .filter(|d| **d >= from && **d <= to)
                        .rev()
                        .map(|d| serde_json::json!({"stck_bsop_date": d, "stck_oprc": "10",
                            "stck_hgpr": "11", "stck_lwpr": "9", "stck_clpr": "10", "acml_vol": "5"}))
                        .collect();
                    let raw = serde_json::json!({"rt_cd":"0","msg_cd":"MCA00000","msg1":"ok","output2":rows}).to_string();
                    axum::Json(serde_json::json!({
                        "request": {"from": from, "to": to},
                        "response": serde_json::from_str::<Value>(&raw).unwrap(),
                        "response_sha256": crate::candle_csv::sha(raw.as_bytes()),
                        "raw_response": raw,
                    }))
                }
            },
        ),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    Gateway { url, queries, server }
}

fn weekdays(from: &str, to: &str) -> Vec<String> {
    use chrono::Datelike;
    let mut day = chrono::NaiveDate::parse_from_str(from, "%Y%m%d").unwrap();
    let last = chrono::NaiveDate::parse_from_str(to, "%Y%m%d").unwrap();
    let mut out = vec![];
    while day <= last {
        if day.weekday().number_from_monday() <= 5 {
            out.push(day.format("%Y%m%d").to_string());
        }
        day = day.succ_opt().unwrap();
    }
    out
}

fn row_pages(queries: &[BTreeMap<String, String>], dates: &[String]) -> usize {
    queries
        .iter()
        .filter(|q| dates.iter().any(|d| *d >= q["from"] && *d <= q["to"]))
        .count()
}

/// Every merge seals one immutable row-proof document.
fn merge_count(root: &str) -> usize {
    std::fs::read_dir(Path::new(root).join("candle-ingestion/row-proofs")).map_or(0, |d| d.count())
}

fn stored_rows_verify(root: &str, task: &UpdateTask, expected: usize) {
    let path = csv_path(root, &task.venue, &task.period, &task.code);
    let rows = crate::candle_csv::read(&path).unwrap();
    assert_eq!(rows.len(), expected);
    let coordinate = crate::candle_wal::coordinate(root, &path).unwrap();
    crate::candle_provenance::verify(root, &coordinate, &rows).unwrap();
    assert!(rows.iter().all(|r| !r.proof_id.is_empty()));
}

fn setup(label: &str) -> (crate::test_temp::TestTempDir, String) {
    let root_dir = temp_data_root(label);
    let root = root_dir.as_str().to_owned();
    crate::provider_bad_rows::tests::initialize(&root);
    write_master(&root, &["000001"]);
    use_real_writer_ledger(&root);
    (root_dir, root)
}

fn progress_for(task: &UpdateTask, start: &str, end: &str) -> (UpdateProgress, String) {
    let mut p = UpdateProgress { target_date: "2026-09-27".into(), ..Default::default() };
    let id = coordinate_id(&p, task);
    p.coordinates.insert(id.clone(), UpdateCoordinateState {
        kis_pages: Some(Journal::new("D", start, end).unwrap()), ..Default::default() });
    (p, id)
}

#[tokio::test]
async fn bt121_backfill_batches_kis_pages_into_bounded_wal_merges_with_full_provenance() {
    let (_dir, root) = setup("bt121-batch");
    let _owner = crate::series_ledger_store::test_owner(&root);
    let dates = weekdays("20050103", "20260925");
    let gateway = gateway(dates.clone(), None).await;
    let state = fixture_engine_with_gateway(&root, None, &gateway.url);
    let task = task("krx:000001:D");
    let (mut p, id) = progress_for(&task, "20050101", "20260927");
    kis_pages::collect(&state, &task, "2026-09-27", fixture_now(), &mut p, false).await.unwrap();
    let queries = gateway.queries.lock().unwrap().clone();
    let with_rows = row_pages(&queries, &dates);
    let merges = merge_count(&root);
    eprintln!("BT121 requests={} row_pages={with_rows} merges={merges}", queries.len());
    assert!(with_rows >= 64, "fixture must span at least 64 row-bearing pages");
    // One page per commit would seal `with_rows` proofs.
    assert!(merges >= 1 && merges <= queries.len() / 16 + 1,
        "{merges} merges for {} pages", queries.len());
    stored_rows_verify(&root, &task, dates.len());
    let journal = p.coordinates[&id].kis_pages.as_ref().unwrap();
    assert!(journal.staged.is_empty() && journal.pending.is_none());
    assert_eq!(journal.pages.len(), queries.len());
    gateway.server.abort();
}

#[tokio::test]
async fn bt121_staged_batch_crash_replays_without_refetching_kis() {
    let (_dir, root) = setup("bt121-crash");
    let _owner = crate::series_ledger_store::test_owner(&root);
    let dates = weekdays("20250103", "20260925");
    let first = gateway(dates.clone(), Some(6)).await;
    let state = fixture_engine_with_gateway(&root, None, &first.url);
    let task = task("krx:000001:D");
    let (mut p, id) = progress_for(&task, "20250101", "20260927");
    let checkpoint = Path::new(&root).join("bt121-checkpoint.json");
    // Drop the walk while request 6 is in flight: five pages are staged.
    tokio::select! {
        _ = KIS_PAGE_CHECKPOINT.scope(checkpoint.clone(),
            kis_pages::collect(&state, &task, "2026-09-27", fixture_now(), &mut p, false)) => panic!("walk must hang"),
        _ = async { while first.queries.lock().unwrap().len() < 6 { tokio::time::sleep(std::time::Duration::from_millis(5)).await } } => {}
    }
    first.server.abort();
    let mut resumed: UpdateProgress = serde_json::from_slice(&std::fs::read(&checkpoint).unwrap()).unwrap();
    let journal = resumed.coordinates[&id].kis_pages.as_ref().unwrap();
    assert_eq!((journal.staged.len(), journal.pending.is_none()), (5, true));
    assert!(read_candles(&root, "krx", "D", "000001").is_empty(), "staged rows are not merged yet");
    let resume_to = journal.cursor.date(journal.cursor.inner_end);
    let second = gateway(dates.clone(), None).await;
    let state = fixture_engine_with_gateway(&root, None, &second.url);
    KIS_PAGE_CHECKPOINT.scope(checkpoint.clone(),
        kis_pages::collect(&state, &task, "2026-09-27", fixture_now(), &mut resumed, false)).await.unwrap();
    let queries = second.queries.lock().unwrap().clone();
    assert_eq!(queries[0]["to"], resume_to, "the walk continues after the staged pages");
    assert!(queries.iter().all(|q| q["to"] <= resume_to), "no staged page was bought again");
    stored_rows_verify(&root, &task, dates.len());
    assert!(resumed.coordinates[&id].kis_pages.as_ref().unwrap().staged.is_empty());
    second.server.abort();
}

#[test]
fn bt121_backfill_leg_failure_records_error_reason_and_handles_shutdown_cleanly() {
    let mut progress = BackfillProgress::default();
    let root = "";
    let failed = |key: &str, message: &str| (key.to_string(), "1m".to_string(), Err(anyhow::anyhow!(message.to_string())));
    apply_backfill_leg(root, &mut progress, failed("krx:005930:1m", "KIS backfill ended with provider gap: rows=3 unhandled=1 excluded=0"));
    assert_eq!(progress.errors, 1);
    let last = progress.last_error.clone().unwrap();
    assert!(last.contains("krx:005930:1m") && last.contains("provider gap"), "{last}");
    assert_eq!(progress.recent_errors, vec![last]);
    assert!(progress.completed.is_empty());
    apply_backfill_leg(root, &mut progress, ("krx:000660:1m".into(), "1m".into(), Err(collection_gate::ShuttingDown.into())));
    apply_backfill_leg(root, &mut progress, ("krx:000660:1m".into(), "1m".into(), Err(MinuteCollectionUnavailable.into())));
    assert_eq!(progress.errors, 1, "shutdown and not-admitted legs are resumable, not failures");
    for n in 0..40 {
        apply_backfill_leg(root, &mut progress, failed(&format!("krx:{n:06}:D"), "boom"));
    }
    assert_eq!(progress.recent_errors.len(), 32);
    assert!(progress.recent_errors.last().unwrap().starts_with("krx:000039:D"));
    // Checkpoints written before the fields existed still load, and stay compact.
    let old: BackfillProgress = serde_json::from_str(r#"{"running":false,"total":1,"done":0,"errors":0,
        "current":"","periods":[],"throttle_ms":0,"started_at":"","updated_at":"","finished_at":null}"#).unwrap();
    assert!(old.last_error.is_none() && old.recent_errors.is_empty());
    let encoded = serde_json::to_string(&old).unwrap();
    assert!(!encoded.contains("last_error") && !encoded.contains("recent_errors"));
}

#[test]
fn bt121_backfill_throttle_default_and_resume_remove_400ms_floor() {
    assert_eq!(DEFAULT_BACKFILL_THROTTLE_MS, 0);
    assert_eq!(normalize_backfill_throttle_ms(None), 0);
    assert_eq!(normalize_backfill_throttle_ms(Some(0)), 0);
    assert_eq!(normalize_backfill_throttle_ms(Some(250)), 250);
    assert_eq!(normalize_backfill_throttle_ms(Some(60_000)), 5000);
    assert_eq!(resumed_backfill_throttle_ms(400), 0, "the old hard-coded default is not carried forward");
    assert_eq!(resumed_backfill_throttle_ms(0), 0);
    assert_eq!(resumed_backfill_throttle_ms(750), 750);
}

/// KRX minute mock: a weekday request returns 30 regular-session minutes of the
/// requested KST day (a short page, so the walk sees `short_seen` at once);
/// weekends return nothing.
async fn minute_gateway() -> Gateway {
    use chrono::Datelike;
    let queries = Arc::new(Mutex::new(Vec::new()));
    let seen = queries.clone();
    let app = axum::Router::new().route(
        "/internal/candle-ingestion/domestic-equity/:code",
        axum::routing::get(
            move |axum::extract::Query(query): axum::extract::Query<BTreeMap<String, String>>| {
                let seen = seen.clone();
                async move {
                    seen.lock().unwrap().push(query.clone());
                    let day = query["from"].clone();
                    let weekday = chrono::NaiveDate::parse_from_str(&day, "%Y%m%d")
                        .unwrap().weekday().number_from_monday() <= 5;
                    let rows: Vec<_> = (1..=30u32).filter(|_| weekday).rev()
                        .map(|m| serde_json::json!({"stck_bsop_date": day,
                            "stck_cntg_hour": format!("09{m:02}00"), "stck_oprc": "10",
                            "stck_hgpr": "11", "stck_lwpr": "9", "stck_prpr": "10", "cntg_vol": "5"}))
                        .collect();
                    let raw = serde_json::json!({"rt_cd":"0","msg_cd":"MCA00000","msg1":"ok","output2":rows}).to_string();
                    axum::Json(serde_json::json!({
                        "request": {"from": query["from"], "to": query["to"]},
                        "response": serde_json::from_str::<Value>(&raw).unwrap(),
                        "response_sha256": crate::candle_csv::sha(raw.as_bytes()),
                        "raw_response": raw,
                    }))
                }
            },
        ),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    Gateway { url, queries, server }
}

/// Write the saved minute-backfill checkpoint for `krx:005930:1m`.
fn minute_checkpoint(root: &str, journal: Journal) -> (UpdateTask, PathBuf) {
    let task = task("krx:005930:1m");
    let mut checkpoint = UpdateProgress { target_date: "2026-09-10".into(), ..Default::default() };
    checkpoint.coordinates.insert(coordinate_id(&checkpoint, &task), UpdateCoordinateState {
        venue: "krx".into(), symbol: "005930".into(), timeframe: "1m".into(),
        bucket_id: "2026-09-10".into(), kis_pages: Some(journal), ..Default::default() });
    let path = super::super::store_dir(root).join("minute-backfill")
        .join(format!("{}.json", hex::encode(Sha256::digest(task.key.as_bytes()))));
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, serde_json::to_vec(&checkpoint).unwrap()).unwrap();
    (task, path)
}

fn minute_root(label: &str) -> (crate::test_temp::TestTempDir, String) {
    let root_dir = temp_data_root(label);
    let root = root_dir.as_str().to_owned();
    crate::provider_bad_rows::tests::initialize(&root);
    write_master(&root, &["005930"]);
    crate::collection_targets::test_admit(&root, &["005930"], &[]);
    use_real_writer_ledger(&root);
    (root_dir, root)
}

#[tokio::test]
async fn bt121_range_unverified_cap_keeps_the_cursor_and_the_next_run_completes() {
    let (_dir, root) = minute_root("bt121-range-unverified");
    let _owner = crate::series_ledger_store::test_owner(&root);
    let gateway = minute_gateway().await;
    let state = fixture_engine_with_gateway(&root, None, &gateway.url);
    // Four trading days, two pages per run: the cap hits after a short page,
    // which is how every real minute walk reaches it (`RangeUnverified`).
    let mut journal = Journal::new("1m", "20260908", "20260911").unwrap();
    journal.call_cap = 2;
    let (task, path) = minute_checkpoint(&root, journal);

    let error = backfill_symbol_period(&state, "krx", "005930", "1m").await.unwrap_err();
    assert!(error.to_string().contains("cap_reached"), "{error:#}");
    let kept: UpdateProgress = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    let journal = kept.coordinates.values().next().unwrap().kis_pages.as_ref().unwrap();
    assert_eq!(journal.cursor.termination, Some(kis_pages::Termination::RangeUnverified));
    assert!(journal.cursor.short_seen);
    assert_eq!(gateway.queries.lock().unwrap().len(), 2);
    let resume_to = journal.cursor.date(journal.cursor.inner_end);

    backfill_symbol_period(&state, "krx", "005930", "1m").await.unwrap();
    let queries = gateway.queries.lock().unwrap().clone();
    assert_eq!(queries.len(), 4, "the second run sends only the two remaining days");
    assert_eq!(queries[2]["to"], resume_to, "it resumes at the preserved depth");
    assert!(queries[2..].iter().all(|q| q["to"] <= resume_to));
    assert!(!path.exists(), "a completed walk removes its checkpoint");
    let path = csv_path(&root, "krx", "1m", &task.code);
    let rows = crate::candle_csv::read(&path).unwrap();
    assert_eq!(rows.len(), 4 * 30);
    let coordinate = crate::candle_wal::coordinate(&root, &path).unwrap();
    crate::candle_provenance::verify(&root, &coordinate, &rows).unwrap();
    gateway.server.abort();
}

#[tokio::test]
async fn bt121_minute_backfill_batches_pages_with_full_provenance() {
    let (_dir, root) = minute_root("bt121-minute-batch");
    let _owner = crate::series_ledger_store::test_owner(&root);
    let gateway = minute_gateway().await;
    let state = fixture_engine_with_gateway(&root, None, &gateway.url);
    // 71 KST days = 71 pages (weekends answer with an empty page).
    let (task, path) = minute_checkpoint(&root, Journal::new("1m", "20260701", "20260909").unwrap());
    backfill_symbol_period(&state, "krx", "005930", "1m").await.unwrap();
    let requests = gateway.queries.lock().unwrap().len();
    let merges = merge_count(&root);
    eprintln!("BT121 minute requests={requests} merges={merges}");
    assert!(requests >= 64);
    assert!(merges >= 1 && merges <= requests / 16 + 1, "{merges} merges for {requests} pages");
    let weekdays = weekdays("20260701", "20260909").len();
    stored_rows_verify(&root, &task, weekdays * 30);
    assert!(!path.exists());
    gateway.server.abort();
}
