//! Requested daily collection does not require a calendar verdict.
use super::*;

struct Replay<'a>(&'a EngineState, chrono::DateTime<Utc>);
impl UpdateExecutor for Replay<'_> {
    fn execute<'a>(
        &'a mut self,
        task: &'a UpdateTask,
        provider: UpdateProvider,
        target: &'a str,
    ) -> Pin<
        Box<
            dyn Future<Output = std::result::Result<UpdateProviderSuccess, UpdateAttemptError>>
                + Send
                + 'a,
        >,
    > {
        Box::pin(async move {
            assert_eq!(provider, UpdateProvider::Kis);
            update_symbol_period_kis_at(
                self.0,
                &task.venue,
                &task.code,
                &task.period,
                target,
                self.1,
                task.catch_up.as_ref(),
            )
            .await
            .map_err(|error| classify_attempt_error(UpdateProvider::Kis, error))
        })
    }
}

async fn status_and_observed(root: &str) -> (Value, Value) {
    let state = fixture_engine(root, None);
    let axum::Json(status) =
        crate::store_routes::candle_update_status(axum::extract::State(state.clone())).await;
    let axum::Json(summary) =
        crate::ingestion_observability::summary_handler(axum::extract::State(state)).await.unwrap();
    (status, summary["ingestion_observability"]["kr_incremental"].clone())
}

#[tokio::test]
async fn requested_daily_missing_row_reports_incomplete_then_recovers() {
    let root = temp_data_root("requested-daily-gap");
    let _owner = crate::series_ledger_store::test_owner(&root);
    write_master(&root, &["000001"]);
    use_real_writer_ledger(&root);
    merge_write(&root, "krx", "D", "000001", &[
        Candle::new(1788393600, 10., 11., 9., 10., 5.),
    ]).await.unwrap();
    crate::provider_bad_rows::tests::initialize(&root);
    let gateway = kis_gateway(vec!["20260903".into()]).await;
    let state = fixture_engine_with_gateway(&root, None, &gateway.url);
    let now = fixture_now();
    let mut replay = Replay(&state, now);
    let p = run_update_with_executor(&root, vec!["krx".into()], vec!["D".into()],
        0, now, fixture_timing(), &mut replay).await.unwrap();
    assert_eq!(p.daily_targets["krx"].date, "2026-09-04");
    assert_eq!(read_candles(&root, "krx", "D", "000001"),
        [Candle::new(1788393600, 10., 11., 9., 10., 5.)]);
    assert_eq!(p.daily_coverage["krx:D"].pending, BTreeSet::from(["000001".into()]));
    assert_eq!(p.daily_coverage["krx:D"].misses["000001"], 1);
    assert!(p.execution_settled && p.retry_pending && !p.coverage_complete);
    assert_eq!(p.unresolved_count, 1);
    assert_eq!(p.coordinates.values().next().unwrap().coverage_state, UpdateCoverageState::MissingTerminal);
    let (status, observed) = status_and_observed(&root).await;
    assert_eq!(status["coverage_complete"], false);
    assert_eq!(status["daily_coverage"]["krx:D"]["pending"][0], "000001");
    assert_eq!(observed["unresolved_count"], 1);
    assert_eq!(observed["coverage_state"], "reported_incomplete");
    gateway.server.abort();
    let recovered = kis_gateway(vec!["20260903".into(), "20260904".into()]).await;
    let state = fixture_engine_with_gateway(&root, None, &recovered.url);
    let mut replay = Replay(&state, now);
    let p = run_update_with_executor(&root, vec!["krx".into()], vec!["D".into()],
        0, now, fixture_timing(), &mut replay).await.unwrap();
    assert!(p.coverage_complete);
    assert_eq!(p.unresolved_count, 0);
    assert!(p.daily_coverage["krx:D"].pending.is_empty() && p.daily_coverage["krx:D"].misses.is_empty());
    assert_eq!(read_candles(&root, "krx", "D", "000001").last().unwrap(),
        &Candle::new(1788480000, 10., 11., 9., 10., 5.));
    let (status, observed) = status_and_observed(&root).await;
    assert_eq!(status["coverage_complete"], true);
    assert_eq!(observed["coverage_state"], "reported_complete");
    recovered.server.abort();
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn requested_daily_misses_exhaust_at_existing_limit_without_crediting_coverage() {
    let root = temp_data_root("requested-daily-exhausted");
    let _owner = crate::series_ledger_store::test_owner(&root);
    write_master(&root, &["000001", "000002"]);
    let mut executor = FixtureExecutor::default();
    executor.missing_target.insert("krx:000001:D".into());
    for n in 1..=DAILY_TARGET_MAX_MISSES {
        let p = run_update_with_executor(&root, vec!["krx".into()], vec!["D".into()], 0, fixture_now(), fixture_timing(), &mut executor).await.unwrap();
        let entry = &p.daily_coverage["krx:D"];
        assert_eq!(entry.misses["000001"], n);
        assert!(!entry.misses.contains_key("000002"));
        assert!(!p.coverage_complete);
        assert_eq!(p.unresolved_count, 1);
        if n < DAILY_TARGET_MAX_MISSES {
            assert_eq!(entry.pending, BTreeSet::from(["000001".into()]));
            assert!(entry.exhausted.is_empty());
        } else {
            assert!(entry.pending.is_empty());
            assert_eq!(entry.exhausted, BTreeSet::from(["000001".into()]));
            let item = p.coordinates.values().find(|c| c.last_error_class == "retry_exhausted").unwrap();
            assert_eq!(item.coverage_state, UpdateCoverageState::MissingTerminal);
            assert!(p.alerts.values().any(|a| a.error_class == "retry_exhausted"));
        }
    }
    let (status, observed) = status_and_observed(&root).await;
    assert_eq!(status["daily_coverage"]["krx:D"]["exhausted"][0], "000001");
    assert_eq!(observed["coverage_complete"], false);
    assert_eq!(observed["unresolved_count"], 1);
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn requested_minute_missing_target_remains_pending_and_incomplete() {
    let root = temp_data_root("requested-minute-gap");
    let _owner = crate::series_ledger_store::test_owner(&root);
    write_master(&root, &["000001"]);
    let mut executor = FixtureExecutor::default();
    executor.missing_target.insert("krx:000001:1m".into());
    let p = run_update_with_executor(&root, vec!["krx".into()], vec!["1m".into()], 0, fixture_now(), fixture_timing(), &mut executor).await.unwrap();
    assert_eq!(p.daily_targets["krx"].date, "2026-09-04");
    assert_eq!(executor.calls, ["krx:000001:1m:kis", "krx:000001:1m:kis"]);
    assert_eq!(p.coverage_counts["missing_terminal"], 1);
    assert!(!p.coverage_complete);
    assert_eq!(p.unresolved_count, 1);
    assert_eq!(p.daily_coverage["krx:1m"].pending, BTreeSet::from(["000001".into()]));
    assert_eq!(p.daily_coverage["krx:1m"].misses["000001"], 1);
    let _ = std::fs::remove_dir_all(root);
}


#[tokio::test]
async fn degate_daily_plan_without_calendar_stores_rows_and_preserves_provider_failure() {
    let root = temp_data_root("degate-daily-plan");
    let _owner = crate::series_ledger_store::test_owner(&root);
    write_master(&root, &["000001"]);
    use_real_writer_ledger(&root);
    // Existing received history supplies real store metadata; no fake store_ref.
    merge_write(&root,"krx","D","000001", &[
        Candle::new(1788393600,10.,11.,9.,10.,5.)
    ]).await.unwrap();
    let calendar = Path::new(&root).join("shared/market-calendar/market-ledger.json");
    std::fs::remove_file(&calendar).unwrap();
    crate::provider_bad_rows::tests::initialize(&root);
    let gateway = kis_gateway(vec!["20260903".into(), "20260904".into()]).await;
    let state = fixture_engine_with_gateway(&root, None, &gateway.url);
    let now = fixture_now(); // Friday, after the existing scheduled settlement time.
    let mut replay = Replay(&state, now);
    let result = run_update_with_executor(
        &root, vec!["krx".into()], vec!["D".into()], 0, now, fixture_timing(), &mut replay,
    ).await.unwrap();
    assert_eq!(result.daily_targets["krx"].date, "2026-09-04");
    assert_eq!((result.total, result.done, result.errors), (1, 1, 0), "{result:#?}");
    assert!(result.execution_settled && result.coverage_complete && !result.retry_pending);
    assert!(result.boundary_plans["krx"].wait_calendar()); // Diagnostic remains truthful.
    assert!(result.scope_blocks.is_empty() && result.calendar_wait.is_empty());
    assert_eq!(result.daily_coverage["krx:D"].date, "2026-09-04");
    assert!(!calendar.exists());
    assert!(!Path::new(&root).join("candle-store/_calendar-retry.json").exists());
    let sent = gateway.queries.lock().unwrap();
    assert!(!sent.is_empty());
    assert_eq!(sent[0]["to"], "20260904");
    drop(sent);
    let path = csv_path(&root,"krx","D","000001");
    let saved = std::fs::read(&path).unwrap();
    let rows = read_candles(&root,"krx","D","000001");
    assert_eq!(rows, [
        Candle::new(1788393600,10.,11.,9.,10.,5.),
        Candle::new(1788480000,10.,11.,9.,10.,5.),
    ]);
    let mut failed = FixtureExecutor::default();
    for _ in 0..2 {
        failed.push("krx:000001:D", UpdateProvider::Kis,
            Err(fixture_error(UpdateErrorKind::Deterministic,"provider_rejected","fixture failure")));
    }
    let failure = run_update_with_executor(
        &root, vec!["krx".into()], vec!["D".into()], 0, now, fixture_timing(), &mut failed,
    ).await.unwrap();
    assert_eq!(failed.calls, ["krx:000001:D:kis", "krx:000001:D:kis"]);
    assert!(!failure.coverage_complete);
    assert_eq!(failure.unresolved_count, 1);
    assert_eq!(failure.errors, 1);
    assert_eq!(std::fs::read(path).unwrap(), saved);
    gateway.server.abort();
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn cal0c_kh1_kis_request_range_preserves_full_window_and_target() {
    for period in ["D", "W", "M", "Y"] {
        assert_eq!(
            kis_request_range(period, "19850101", "20260919", "2026-08-19"),
            ("19850101".into(), "20260919".into())
        );
        assert_eq!(
            kis_request_range(period, "20260820", "20260919", "2026-08-19"),
            ("20260819".into(), "20260919".into())
        );
    }
}

#[test]
#[ignore]
fn cal0c_probe_listing_budget_on_production_metadata_copy() {
    let root = std::env::var("MTD_PROBE_ROOT").unwrap();
    let _owner = crate::series_ledger_store::test_owner(&root);
    for market in ["kr", "us"] {
        let result = crate::candle_due::listing_validity_hash(&root, market);
        println!(
            "PROBE listing {market}: {:?}",
            result.map_err(|e| format!("{e:#}"))
        );
        let h = crate::series_ledger_store::StoreHandle::for_registered_root(std::path::Path::new(
            &root,
        ))
        .unwrap();
        let view = h.try_read_view().unwrap();
        let before = h.metadata.remaining();
        let listing = view.listing(market);
        println!(
            "PROBE budget {market}: limit={} remaining_before={before} remaining_with_listing={} ok={}",
            h.caps.max_metadata_lock_pin_cache_bytes,
            h.metadata.remaining(),
            listing.is_ok()
        );
    }
}
