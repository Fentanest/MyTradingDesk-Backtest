//! BT #160: KR backfill basis holds (D/W/M/Y skip + #150 list) and D/W/M/Y
//! cap cursor preservation with the cap reason recorded.
use super::*;
use crate::candle_store::kis_pages::{self, Journal};
use sha2::{Digest, Sha256};
use std::path::PathBuf;

struct Bt160Gateway {
    url: String,
    queries: Arc<Mutex<Vec<BTreeMap<String, String>>>>,
    server: tokio::task::JoinHandle<()>,
}

async fn bt160_gateway(dates: Vec<String>) -> Bt160Gateway {
    let queries = Arc::new(Mutex::new(Vec::new()));
    let seen = queries.clone();
    let app = axum::Router::new().route(
        "/internal/candle-ingestion/domestic-equity/:code",
        axum::routing::get(
            move |axum::extract::Query(query): axum::extract::Query<
                BTreeMap<String, String>,
            >| {
                let (seen, dates) = (seen.clone(), dates.clone());
                async move {
                    seen.lock().unwrap().push(query.clone());
                    let from = query.get("from").cloned().unwrap_or_default();
                    let to = query.get("to").cloned().unwrap_or_default();
                    let rows: Vec<_> = dates
                        .iter()
                        .filter(|d| **d >= from && **d <= to)
                        .rev()
                        .map(|d| {
                            serde_json::json!({
                                "stck_bsop_date": d, "stck_oprc": "10",
                                "stck_hgpr": "11", "stck_lwpr": "9",
                                "stck_clpr": "10", "acml_vol": "5"
                            })
                        })
                        .collect();
                    let raw = serde_json::json!({
                        "rt_cd": "0", "msg_cd": "MCA00000", "msg1": "ok",
                        "output2": rows
                    })
                    .to_string();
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
    Bt160Gateway {
        url,
        queries,
        server,
    }
}

fn bt160_weekdays() -> Vec<String> {
    ["20261207", "20261208", "20261209", "20261210", "20261211"]
        .into_iter()
        .map(str::to_string)
        .collect()
}

fn bt160_setup(label: &str) -> (crate::test_temp::TestTempDir, String) {
    let dir = temp_data_root(label);
    let root = dir.as_str().to_owned();
    crate::provider_bad_rows::tests::initialize(&root);
    write_master(&root, &["005930"]);
    crate::collection_targets::test_admit(&root, &["005930"], &[]);
    use_real_writer_ledger(&root);
    (dir, root)
}

fn bt160_checkpoint_path(root: &str, period: &str) -> PathBuf {
    let key = format!("krx:005930:{period}");
    store_dir(root)
        .join("kis-backfill")
        .join(format!("{}.json", hex::encode(Sha256::digest(key.as_bytes()))))
}

fn bt160_write_checkpoint(
    root: &str,
    period: &str,
    journal: Journal,
    target_date: &str,
) -> PathBuf {
    let task = task(&format!("krx:005930:{period}"));
    let mut progress = UpdateProgress {
        target_date: target_date.into(),
        ..Default::default()
    };
    progress.coordinates.insert(
        coordinate_id(&progress, &task),
        UpdateCoordinateState {
            venue: "krx".into(),
            symbol: "005930".into(),
            timeframe: period.into(),
            bucket_id: format!("D:{target_date}"),
            kis_pages: Some(journal),
            ..Default::default()
        },
    );
    let path = bt160_checkpoint_path(root, period);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, serde_json::to_vec(&progress).unwrap()).unwrap();
    path
}

fn bt160_hold_state(period: &str, issue_kind: &str, scale: bool) -> UpdateCoordinateState {
    UpdateCoordinateState {
        market: "kr".into(),
        venue: "krx".into(),
        symbol: "005930".into(),
        timeframe: period.into(),
        bucket_id: "D:2026-12-10".into(),
        basis_change: Some(crate::basis_change::BasisChange {
            detected_at: "2026-12-16T01:00:00Z".into(),
            reference_bucket: scale.then(|| "2026-12-10".into()),
            ratio: scale.then_some(0.5),
            issue_kind: Some(issue_kind.into()),
        }),
        last_error_class: "basis_mismatch".into(),
        last_error: if scale {
            "basis_mismatch: scale mismatch — 한투 재적재(U10) 필요".into()
        } else {
            "basis_mismatch: existing basis unproved/incompatible".into()
        },
        coverage_state: UpdateCoverageState::MissingRetryable,
        execution_state: UpdateExecutionState::Settled,
        resolved_at: None,
        was_isolated: true,
        last_seen_at: "2026-12-16T01:00:00Z".into(),
        ..Default::default()
    }
}

#[tokio::test]
async fn bt160_w_backfill_basis_hold_skips_retries_lists_and_clears_on_period_reset() {
    let (_dir, root) = bt160_setup("bt160-w-hold");
    let _owner = crate::series_ledger_store::test_owner(&root);
    let _serial = crate::test_update_gate::kr().await;

    // Stored legacy W row conflicts with the KIS backfill observation.
    let bar_date = chrono::NaiveDate::from_ymd_opt(2026, 12, 7).unwrap();
    let day = bar_date.format("%Y%m%d").to_string();
    let ts = bar_date.and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp();
    let path = csv_path(&root, "krx", "W", "005930");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(
        &path,
        crate::candle_csv::Row::legacy(Candle::new(ts, 100., 101., 99., 100., 1000.)).encode(),
    )
    .unwrap();

    let gateway = bt160_gateway(vec![day]).await;
    let state = fixture_engine_with_gateway(&root, None, &gateway.url);
    run_backfill(state.clone(), vec!["krx".into()], vec!["W".into()], 0, false).await;
    let after_first = load_progress(&root);
    assert!(
        after_first.basis_markers.contains_key("krx:005930:W"),
        "failed W leg must persist a basis hold"
    );
    assert_eq!(after_first.errors, 0, "first basis hold is not a failed leg count");
    let real_hold = &after_first.basis_markers["krx:005930:W"];
    assert!(
        !real_hold.bucket_id.is_empty(),
        "real backfill hold must record its bucket_id"
    );
    let queries_after_first = gateway.queries.lock().unwrap().len();
    assert!(queries_after_first > 0);
    let recent_after_first = after_first.recent_errors.len();

    // The next pass must skip the held coordinate without calling the provider
    // or adding errors.
    run_backfill(state.clone(), vec!["krx".into()], vec!["W".into()], 0, false).await;
    assert_eq!(
        gateway.queries.lock().unwrap().len(),
        queries_after_first,
        "held coordinate must not call the provider"
    );
    let after = load_progress(&root);
    assert_eq!(after.errors, 0);
    assert_eq!(after.recent_errors.len(), recent_after_first);
    assert_eq!(after.total, 0, "held coordinates leave the progress denominator");
    assert!(after.basis_markers.contains_key("krx:005930:W"));

    // #150 summary lists the backfill hold as a W manual item.
    let fixture_state = serde_json::json!({
        "campaign_id": "campaign-current",
        "market": "kr",
        "venue": "krx",
        "symbol": "a",
        "timeframe": "D",
        "bucket_id": "D:2026-09-04",
        "execution_state": "settled",
        "coverage_state": "complete_kis",
        "resolved_at": "2026-12-15T02:00:00Z",
        "last_error_class": "",
        "last_error": "",
        "was_isolated": false,
        "last_seen_at": "2026-12-15T01:00:00Z"
    });
    crate::ingestion_observability::write_basis_summary_fixture(&root, true, &fixture_state);
    let summary = crate::ingestion_observability::summary_handler_for_test(&root).await;
    let items = summary["basis_changes"]["items"].as_array().unwrap();
    let item = items
        .iter()
        .find(|item| item["symbol"] == "005930" && item["period"] == "W")
        .unwrap_or_else(|| panic!("W hold missing from summary: {summary}"));
    assert!(item["auto_reimport"].is_null());
    assert!(item["issue_kind"].is_string(), "{item}");

    // period_reset completion clears the hold through the shared marker cleanup.
    let coordinate = "candle-store/krx/W/005930.csv";
    let receipt = serde_json::json!({
        "execution_id": "bt160-reset-1",
        "coordinate": coordinate,
        "old_sha": null,
        "wal_sha": null,
        "stage": "Settled",
        "receiving": true,
        "retirement": false
    });
    let receipt_path = Path::new(&root)
        .join("candle-ingestion/period-reset/coordinates")
        .join(format!("{}.json", crate::candle_csv::sha(coordinate.as_bytes())));
    std::fs::create_dir_all(receipt_path.parent().unwrap()).unwrap();
    std::fs::write(&receipt_path, receipt.to_string()).unwrap();
    crate::candle_store::period_reset::finish_receiving(&root, coordinate).unwrap();
    assert!(!load_progress(&root).basis_markers.contains_key("krx:005930:W"));

    gateway.server.abort();
    let _ = gateway.server.await;
}

#[test]
fn bt160_d_price_hold_enters_existing_auto_queue_and_non_price_stays_manual() {
    let (_dir, root) = bt160_setup("bt160-d-hold");
    let mut progress = BackfillProgress {
        basis_markers: BTreeMap::from([
            (
                "krx:005930:D".into(),
                bt160_hold_state("D", "kis_scale_mismatch", true),
            ),
        ]),
        ..Default::default()
    };
    save_progress(&root, &progress);
    assert_eq!(
        crate::candle_store::basis_reimport::safety_net_once(&root).unwrap(),
        1,
        "D scale hold must enter the existing auto reimport queue"
    );
    let queue: Value = serde_json::from_slice(
        &std::fs::read(Path::new(&root).join("candle-ingestion/basis-reimport/queue.json")).unwrap(),
    )
    .unwrap();
    assert!(queue["items"].get("kr:krx:005930:D").is_some(), "{queue}");
    let active = crate::basis_change::load_active_changes(&root);
    assert_eq!(active.len(), 1);
    assert_eq!(active[0].auto_reimport.as_deref(), Some("reimporting"));

    // Same D coordinate with a non-price reason stays on the manual list only.
    let (_other_dir, other_root) = bt160_setup("bt160-d-other");
    progress.basis_markers = BTreeMap::from([(
        "krx:005930:D".into(),
        bt160_hold_state("D", "basis_other", false),
    )]);
    save_progress(&other_root, &progress);
    assert_eq!(
        crate::candle_store::basis_reimport::safety_net_once(&other_root).unwrap(),
        0
    );
    let active = crate::basis_change::load_active_changes(&other_root);
    assert_eq!(active.len(), 1);
    assert_eq!(active[0].auto_reimport, None);
}

#[test]
fn bt160_period_reset_release_survives_stale_backfill_flush() {
    let (_dir, root) = bt160_setup("bt160-flush-release");
    let mut progress = BackfillProgress::default();
    progress.basis_markers.insert(
        "krx:005930:W".into(),
        bt160_hold_state("W", "basis_other", false),
    );
    save_progress(&root, &progress);
    let stale = load_progress(&root);
    assert!(stale.basis_markers.contains_key("krx:005930:W"));

    let coordinate = "candle-store/krx/W/005930.csv";
    let receipt = serde_json::json!({
        "execution_id": "bt160-flush-reset",
        "coordinate": coordinate,
        "old_sha": null,
        "wal_sha": null,
        "stage": "Settled",
        "receiving": true,
        "retirement": false
    });
    let receipt_path = Path::new(&root)
        .join("candle-ingestion/period-reset/coordinates")
        .join(format!("{}.json", crate::candle_csv::sha(coordinate.as_bytes())));
    std::fs::create_dir_all(receipt_path.parent().unwrap()).unwrap();
    std::fs::write(&receipt_path, receipt.to_string()).unwrap();
    crate::candle_store::period_reset::finish_receiving(&root, coordinate).unwrap();
    assert!(!load_progress(&root).basis_markers.contains_key("krx:005930:W"));

    // A running backfill still holds the pre-release snapshot; its next flush
    // must not resurrect the released hold.
    save_progress(&root, &stale);
    assert!(!load_progress(&root).basis_markers.contains_key("krx:005930:W"));
    assert!(crate::basis_change::load_backfill_changes(&root).is_empty());
}

#[test]
fn bt160_finished_period_reset_receipt_does_not_release_new_hold() {
    let (_dir, root) = bt160_setup("bt160-stale-receipt");
    let mut progress = BackfillProgress::default();
    progress.basis_markers.insert(
        "krx:005930:W".into(),
        bt160_hold_state("W", "kis_scale_mismatch", true),
    );
    save_progress(&root, &progress);
    let coordinate = "candle-store/krx/W/005930.csv";
    let receipt = serde_json::json!({
        "execution_id": "bt160-stale-reset",
        "coordinate": coordinate,
        "old_sha": null,
        "wal_sha": null,
        "stage": "Settled",
        "receiving": false,
        "retirement": false
    });
    let receipt_path = Path::new(&root)
        .join("candle-ingestion/period-reset/coordinates")
        .join(format!("{}.json", crate::candle_csv::sha(coordinate.as_bytes())));
    std::fs::create_dir_all(receipt_path.parent().unwrap()).unwrap();
    std::fs::write(&receipt_path, receipt.to_string()).unwrap();
    crate::candle_store::period_reset::finish_receiving(&root, coordinate).unwrap();
    assert!(
        load_progress(&root).basis_markers.contains_key("krx:005930:W"),
        "a finished reset receipt must not clear a later backfill hold"
    );
}

#[tokio::test]
async fn bt160_backfill_cap_preserves_cursor_for_d_and_w_and_records_reason() {
    let _serial = crate::test_update_gate::kr().await;
    for period in ["D", "W"] {
        let (_dir, root) = bt160_setup(&format!("bt160-cap-{period}"));
        let _owner = crate::series_ledger_store::test_owner(&root);
        let dates = bt160_weekdays();
        let gateway = bt160_gateway(dates).await;
        let state = fixture_engine_with_gateway(&root, None, &gateway.url);
        let mut journal = Journal::new(period, "20261207", "20261211").unwrap();
        journal.call_cap = 1;
        journal.calls = 1;
        let path = bt160_write_checkpoint(&root, period, journal, "2026-12-11");
        let error = backfill_symbol_period(&state, "krx", "005930", period)
            .await
            .unwrap_err();
        assert!(
            error.to_string().contains("cap_reached: range incomplete (calls)"),
            "{period}: {error:#}"
        );
        assert!(path.exists(), "{period}: cap must keep the cursor checkpoint");
        let kept: UpdateProgress = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        let kept_journal = kept
            .coordinates
            .values()
            .next()
            .and_then(|state| state.kis_pages.as_ref())
            .unwrap();
        assert_eq!(kept_journal.cap_reason.as_deref(), Some("calls"));
        assert_eq!(
            kept_journal.cursor.termination,
            Some(kis_pages::Termination::CapReached)
        );
        let resume_from = kept_journal.cursor.date(kept_journal.cursor.window_start);
        let resume_to = kept_journal.cursor.date(kept_journal.cursor.inner_end);
        assert!(gateway.queries.lock().unwrap().is_empty());

        backfill_symbol_period(&state, "krx", "005930", period)
            .await
            .unwrap();
        let queries = gateway.queries.lock().unwrap().clone();
        assert_eq!(queries.len(), 1, "{period}: one fresh-budget page");
        assert_eq!(queries[0]["from"], resume_from, "{period}: resumes window start");
        assert_eq!(queries[0]["to"], resume_to, "{period}: resumes cursor depth");
        assert!(!path.exists(), "{period}: completed walk removes checkpoint");
        gateway.server.abort();
        let _ = gateway.server.await;
    }

    // Deadline cap records its distinct reason and propagates to BackfillProgress.
    let (_dir, root) = bt160_setup("bt160-cap-deadline");
    let _owner = crate::series_ledger_store::test_owner(&root);
    let gateway = bt160_gateway(bt160_weekdays()).await;
    let state = fixture_engine_with_gateway(&root, None, &gateway.url);
    let task = task("krx:005930:D");
    let mut progress = UpdateProgress {
        target_date: "2026-12-11".into(),
        ..Default::default()
    };
    let mut journal = Journal::new("D", "20261207", "20261211").unwrap();
    journal.deadline_utc = Utc::now().timestamp() - 1;
    progress.coordinates.insert(
        coordinate_id(&progress, &task),
        UpdateCoordinateState {
            venue: "krx".into(),
            symbol: "005930".into(),
            timeframe: "D".into(),
            bucket_id: "D:2026-12-11".into(),
            kis_pages: Some(journal),
            ..Default::default()
        },
    );
    let path = bt160_checkpoint_path(&root, "D");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let error = KIS_PAGE_CHECKPOINT
        .scope(
            path.clone(),
            kis_pages::collect(&state, &task, "20261211", Utc::now(), &mut progress, false),
        )
        .await
        .unwrap_err();
    assert!(error.to_string().contains("cap_reached: range incomplete (deadline)"), "{error:#}");
    let kept: UpdateProgress = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    let journal = kept.coordinates.values().next().unwrap().kis_pages.as_ref().unwrap();
    assert_eq!(journal.cap_reason.as_deref(), Some("deadline"));
    let mut progress = BackfillProgress::default();
    apply_backfill_leg(
        &root,
        &mut progress,
        ("krx:005930:D".into(), "D".into(), Err(error)),
    );
    assert!(progress
        .last_error
        .as_deref()
        .is_some_and(|error| error.contains("cap_reached: range incomplete (deadline)")));
    assert!(progress
        .recent_errors
        .iter()
        .any(|error| error.contains("cap_reached: range incomplete (deadline)")));
    gateway.server.abort();
    let _ = gateway.server.await;
}
