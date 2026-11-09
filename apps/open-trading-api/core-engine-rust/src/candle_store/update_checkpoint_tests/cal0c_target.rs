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
