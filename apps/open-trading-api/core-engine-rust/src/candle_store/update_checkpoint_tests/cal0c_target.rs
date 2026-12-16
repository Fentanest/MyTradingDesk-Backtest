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

pub(super) async fn status_and_observed(root: &str) -> (Value, Value) {
    let _update_gate = crate::test_update_gate::kr().await;
    let state = fixture_engine(root, None);
    let axum::Json(status) =
        crate::store_routes::candle_update_status(axum::extract::State(state.clone())).await;
    assert_eq!(status["running"], false);
    let axum::Json(summary) =
        crate::ingestion_observability::summary_handler(axum::extract::State(state)).await.unwrap();
    (status, summary["ingestion_observability"]["kr_incremental"].clone())
}

#[tokio::test]
async fn requested_daily_missing_row_reports_incomplete_then_recovers() {
    let root_dir = temp_data_root("requested-daily-gap");
    let root = root_dir.as_str().to_owned();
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
    assert_eq!(p.stopped_because, "settled_with_gaps");
    assert_eq!(p.summary_alert.as_ref().unwrap().error_class, "unresolved_summary");
    assert_eq!(p.summary_alert.as_ref().unwrap().count, 1);
    assert_eq!(p.coverage_counts.get("complete_kis").copied().unwrap_or(0), 0);
    assert_eq!(p.fallback_counts["kis_failed"], 1);
    let coordinate = p.coordinates.values().next().unwrap();
    assert_eq!(coordinate.last_error_class, "provider_empty");
    assert_eq!(coordinate.coverage_state, UpdateCoverageState::MissingTerminal);
    assert!(p.failures["krx:000001:D"].last_error.contains("target_date_missing"));
    let (status, observed) = status_and_observed(&root).await;
    assert_eq!(status["coverage_complete"], false);
    assert_eq!(status["daily_coverage"]["krx:D"]["pending"][0], "000001");
    assert_eq!(observed["unresolved_count"], 1);
    assert_eq!(observed["coverage_state"], "reported_incomplete");
    assert_eq!(status["stopped_because"], "settled_with_gaps");
    assert_eq!(status["summary_alert"]["error_class"], "unresolved_summary");
    gateway.server.abort();
    let recovered = kis_gateway(vec!["20260903".into(), "20260904".into()]).await;
    let state = fixture_engine_with_gateway(&root, None, &recovered.url);
    let mut replay = Replay(&state, now);
    let p = run_update_with_executor(&root, vec!["krx".into()], vec!["D".into()],
        0, now, fixture_timing(), &mut replay).await.unwrap();
    assert!(p.coverage_complete);
    assert_eq!(p.unresolved_count, 0);
    assert!(p.summary_alert.is_none());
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
    let root_dir = temp_data_root("requested-daily-exhausted");
    let root = root_dir.as_str().to_owned();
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
    let later = run_update_with_executor(&root, vec!["krx".into()], vec!["D".into()], 0,
        fixture_now(), fixture_timing(), &mut executor).await.unwrap();
    assert!(!later.coverage_complete);
    assert_eq!(later.unresolved_count, 1);
    assert_eq!(later.daily_coverage["krx:D"].exhausted, BTreeSet::from(["000001".into()]));
    assert_eq!(later.coverage_counts.get("missing_retryable").copied().unwrap_or(0), 0);
    assert_eq!(later.coverage_counts["missing_terminal"], 1);
    assert!(later.summary_alert.is_some());
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn requested_minute_missing_target_remains_pending_and_incomplete() {
    let root_dir = temp_data_root("requested-minute-gap");
    let root = root_dir.as_str().to_owned();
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
    let root_dir = temp_data_root("degate-daily-plan");
    let root = root_dir.as_str().to_owned();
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

#[tokio::test]
async fn uncover_partial_period_run_never_credits_another_period() {
    let root_dir = temp_data_root("uncover-period-isolation");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    write_master(&root, &["000001"]);
    let mut executor = FixtureExecutor::default();
    let minute = run_update_with_executor(&root, vec!["krx".into()], vec!["1m".into()], 0,
        fixture_now(), fixture_timing(), &mut executor).await.unwrap();
    assert_eq!(executor.calls, ["krx:000001:1m:kis"]);
    assert!(minute.coverage_complete);
    assert!(!minute.daily_coverage.contains_key("krx:D"));
    executor.calls.clear();
    let daily = run_update_with_executor(&root, vec!["krx".into()], vec!["D".into()], 0,
        fixture_now(), fixture_timing(), &mut executor).await.unwrap();
    assert_eq!(executor.calls, ["krx:000001:D:kis"]);
    assert!(daily.coverage_complete);
    assert_eq!(daily.daily_coverage["krx:D"].date, "2026-09-04");
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn uncover_exhausted_target_actual_recollection_clears_failure_state() {
    let root_dir = temp_data_root("uncover-exhausted-recollected");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    write_master(&root, &["000001"]);
    let mut executor = FixtureExecutor::default();
    executor.missing_target.insert("krx:000001:D".into());
    for _ in 0..DAILY_TARGET_MAX_MISSES {
        run_update_with_executor(&root, vec!["krx".into()], vec!["D".into()], 0,
            fixture_now(), fixture_timing(), &mut executor).await.unwrap();
    }
    let exhausted = current_update_progress(&root);
    assert_eq!(exhausted.daily_coverage["krx:D"].exhausted, BTreeSet::from(["000001".into()]));
    assert!(!exhausted.coverage_complete);
    assert_eq!(exhausted.unresolved_count, 1);
    use_real_writer_ledger(&root);
    let received = Candle::new(1788480000, 100., 125., 90., 112., 7.);
    merge_write(&root, "krx", "D", "000001", &[received]).await.unwrap();
    executor.missing_target.clear();
    let recovered = run_update_with_executor(&root, vec!["krx".into()], vec!["D".into()], 0,
        fixture_now(), fixture_timing(), &mut executor).await.unwrap();
    assert_eq!(read_candles(&root, "krx", "D", "000001"), [received]);
    assert!(recovered.coverage_complete);
    assert_eq!(recovered.unresolved_count, 0);
    let entry = &recovered.daily_coverage["krx:D"];
    assert!(entry.pending.is_empty() && entry.misses.is_empty() && entry.exhausted.is_empty());
    assert!(recovered.summary_alert.is_none());
    let (status, observed) = status_and_observed(&root).await;
    assert_eq!(status["coverage_complete"], true);
    assert_eq!(observed["unresolved_count"], 0);
    std::fs::remove_dir_all(root).unwrap();
}

fn uncover_replay_from_start(root: &str, progress: &mut UpdateProgress) {
    // A pre-coordinate checkpoint, as after a process interruption. The real
    // frozen work file remains authoritative; only its unfinished cursor moves.
    progress.running = true;
    progress.coordinate_checkpoint = false;
    progress.done = 0;
    progress.next_key = "krx:000001:1m".into();
    progress.coordinates.clear();
    progress.execution_counts.clear();
    progress.coverage_counts.clear();
    progress.fallback_counts.clear();
    progress.daily_coverage.clear();
    save_update_progress(root, progress).unwrap();
}

#[tokio::test]
async fn uncover_minute_partial_rows_and_midnight_resume_keep_requested_target() {
    let root_dir = temp_data_root("uncover-minute-replay");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    crate::collection_targets::test_admit(&root, &["000001"], &[]);
    write_master(&root, &["000001"]);
    let mut scripted = FixtureExecutor::default();
    let mut checkpoint = run_update_with_executor(&root, vec!["krx".into()], vec!["1m".into()], 0,
        fixture_now(), fixture_timing(), &mut scripted).await.unwrap();
    let campaign = checkpoint.campaign_id.clone();
    uncover_replay_from_start(&root, &mut checkpoint);
    use_real_writer_ledger(&root);
    let provider = provider(&root, Vec::new()).await;
    *provider.minute_dates.lock().unwrap() = vec!["20260907".into(), "20260914".into()];
    let monday = DateTime::parse_from_rfc3339("2026-09-14T07:10:30Z").unwrap().with_timezone(&Utc);
    let mut replay = Replay(&provider.state, monday);
    let mut partial = run_update_with_executor(&root, vec!["krx".into()], vec!["1m".into()], 0,
        monday, fixture_timing(), &mut replay).await.unwrap();
    assert_eq!(partial.campaign_id, campaign);
    assert_eq!(partial.daily_targets["krx"].date, "2026-09-04");
    assert!(!partial.coverage_complete);
    assert_eq!(partial.daily_coverage["krx:1m"].pending, BTreeSet::from(["000001".into()]));
    assert_eq!(partial.fallback_counts["kis_queued"],1);
    assert_eq!(partial.coordinates.values().next().unwrap().last_error_class,"provider_empty");
    assert!(partial.failures["krx:000001:1m"].last_error.contains("target_date_missing"));
    let stored = read_candles(&root, "krx", "1m", "000001");
    assert_eq!(stored.len(), 4);
    assert!(stored.iter().all(|c| (c.open,c.high,c.low,c.close,c.volume)==(100.,101.,99.,100.,10.)));
    let dates = |bars: &[Candle]| bars.iter().map(|c| DateTime::from_timestamp(c.ts,0).unwrap()
        .with_timezone(&crate::util::kst_offset()).format("%Y%m%d").to_string()).collect::<BTreeSet<_>>();
    assert_eq!(dates(&stored), BTreeSet::from(["20260907".into(),"20260914".into()]));
    let sent = provider.requests.lock().unwrap().clone();
    assert!(!sent.is_empty());
    assert_eq!(sent.first().unwrap()["to"], "20260914", "{sent:#?}");
    assert_eq!(sent.last().unwrap()["from"], "20260904", "{sent:#?}");
    assert!(sent.iter().all(|q| q["period"]=="1m"
        && q["from"].as_str().unwrap()>="20260904" && q["to"].as_str().unwrap()<="20260914"));

    // When the frozen target finally arrives, a midnight resume retains its
    // range and stores its actual values rather than crediting the later rows.
    *provider.minute_dates.lock().unwrap() = vec!["20260904".into(),"20260907".into(),"20260914".into()];
    uncover_replay_from_start(&root, &mut partial);
    provider.requests.lock().unwrap().clear();
    let midnight = DateTime::parse_from_rfc3339("2026-09-14T15:10:00Z").unwrap().with_timezone(&Utc);
    let mut replay = Replay(&provider.state, midnight);
    let complete = run_update_with_executor(&root, vec!["krx".into()], vec!["1m".into()], 0,
        midnight, fixture_timing(), &mut replay).await.unwrap();
    assert_eq!(complete.campaign_id, campaign);
    assert_eq!(complete.daily_targets["krx"].date, "2026-09-04");
    assert!(complete.coverage_complete);
    assert_eq!(complete.fallback_counts["kis_succeeded"],1);
    assert_eq!(complete.coverage_counts["complete_kis"],1);
    assert_eq!(complete.coordinates.values().next().unwrap().ls_attempts,0);

    let stored = read_candles(&root,"krx","1m","000001");
    assert_eq!(stored.len(),6);
    assert_eq!(dates(&stored),BTreeSet::from(["20260904".into(),"20260907".into(),"20260914".into()]));
    assert!(!dates(&stored).contains("20260903"));
    let sent = provider.requests.lock().unwrap().clone();
    assert!(!sent.is_empty());
    assert_eq!(sent.first().unwrap()["to"], "20260915", "{sent:#?}");
    assert_eq!(sent.last().unwrap()["from"], "20260904", "{sent:#?}");
    assert!(sent.iter().all(|q| q["period"]=="1m"
        && q["from"].as_str().unwrap()>="20260904" && q["to"].as_str().unwrap()<="20260915"));

    provider.requests.lock().unwrap().clear();
    collect_kis_fixture_at(&provider.state,"krx","000001","1m","2026-09-14",true,None,monday,None).await.unwrap();
    // BT #147: only the target day after the last stored date is requested.
    assert_eq!(provider.requests.lock().unwrap().last().unwrap()["from"],"20260914");
    provider.server.abort();
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn uncover_daily_midnight_resume_widens_moving_window_for_frozen_target() {
    let root_dir = temp_data_root("uncover-daily-window-edge");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    write_master(&root, &["000001"]);
    let original = DateTime::parse_from_rfc3339("2026-08-19T12:10:00Z").unwrap().with_timezone(&Utc);
    let mut scripted = FixtureExecutor::default();
    let mut checkpoint = run_update_with_executor(&root, vec!["krx".into()], vec!["D".into()], 0,
        original, fixture_timing(), &mut scripted).await.unwrap();
    let campaign = checkpoint.campaign_id.clone();
    use_real_writer_ledger(&root);
    crate::provider_bad_rows::tests::initialize(&root);
    let provider = kis_gateway(vec!["20260819".into(), "20260918".into()]).await;
    let state = fixture_engine_with_gateway(&root, None, &provider.url);
    for (clock, window_start, expected_end) in [
        ("2026-09-18T14:50:00Z", "20260819", "20260918"),
        ("2026-09-18T15:10:00Z", "20260820", "20260919"),
    ] {
        checkpoint.running = true;
        checkpoint.coordinate_checkpoint = false;
        checkpoint.done = 0;
        checkpoint.next_key = "krx:000001:D".into();
        checkpoint.coordinates.clear();
        checkpoint.execution_counts.clear();
        checkpoint.coverage_counts.clear();
        checkpoint.fallback_counts.clear();
        checkpoint.daily_coverage.clear();
        save_update_progress(&root, &checkpoint).unwrap();
        let now = DateTime::parse_from_rfc3339(clock).unwrap().with_timezone(&Utc);
        assert_eq!(update_window_start_at("D",now), window_start);
        provider.queries.lock().unwrap().clear();
        let mut replay = Replay(&state, now);
        checkpoint = run_update_with_executor(&root,vec!["krx".into()],vec!["D".into()],0,
            now,fixture_timing(),&mut replay).await.unwrap();
        assert_eq!(checkpoint.campaign_id,campaign);
        assert_eq!(checkpoint.target_date,"2026-08-19");
        assert_eq!(checkpoint.daily_targets["krx"].date,"2026-08-19");
        assert!(checkpoint.coverage_complete);
        assert_eq!(checkpoint.coverage_counts["complete_kis"],1);
        let queries = provider.queries.lock().unwrap();
        assert_eq!(queries[0]["from"],"20260819");
        assert_eq!(queries[0]["to"],expected_end);
        assert!(queries.iter().all(|q| q["period"]=="D"));
        drop(queries);
        let rows=read_candles(&root,"krx","D","000001");
        let target=rows.iter().find(|c| DateTime::from_timestamp(c.ts,0).unwrap().format("%Y%m%d").to_string()=="20260819").unwrap();
        assert_eq!((target.open,target.high,target.low,target.close,target.volume),(10.,11.,9.,10.,5.));
    }
    provider.server.abort();
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn uncover_c_legacy_checkpoint_without_daily_targets_preserves_both_buckets() {
    let legacy: UpdateProgress = serde_json::from_str(
        r#"{"running":true,"target_date":"2026-09-26","campaign_id":"legacy"}"#).unwrap();
    assert!(legacy.daily_targets.is_empty());
    for period in ["D","1m"] {
        let task=task(&format!("krx:005930:{period}"));
        assert_eq!(task_target_date(&legacy,&task),"2026-09-26");
        assert_eq!(task_bucket_id(&legacy,&task),"2026-09-26");
    }
}

// C480~487: coordinator choice A retires calendar catch-up-only pending filters.
// Fresh requests re-read successful symbols too, so forming bars can refresh.
#[tokio::test]
async fn uncover_c_provider_failure_then_fresh_scope_preserves_and_refreshes_actual_rows() {
    struct Received<'a> { root: &'a str, fail: bool, changed: bool, calls: Vec<String> }
    impl UpdateExecutor for Received<'_> {
        fn execute<'a>(&'a mut self, task: &'a UpdateTask, provider: UpdateProvider, _: &'a str)
            -> Pin<Box<dyn Future<Output=std::result::Result<UpdateProviderSuccess,UpdateAttemptError>>+Send+'a>> {
            assert_eq!(provider,UpdateProvider::Kis);
            self.calls.push(format!("{}:{}",task.key,provider.as_str()));
            Box::pin(async move {
                if self.fail && task.code=="000001" {
                    return Err(fixture_error(UpdateErrorKind::Deterministic,"nonpositive_price","rejected"));
                }
                let close=if task.code=="000001" {20.} else if self.changed {30.} else {10.};
                let row=Candle::new(1788480000,close,close+1.,close-1.,close,5.);
                let count=merge_write(self.root,&task.venue,&task.period,&task.code,&[row]).await
                    .map_err(|e|classify_attempt_error(provider,e))?;
                Ok(UpdateProviderSuccess::Complete{rows:count,proof_ids:vec![]})
            })
        }
    }
    let root_dir = temp_data_root("uncover-c-provider-retry-values");
    let root = root_dir.as_str().to_owned();
    let _owner=crate::series_ledger_store::test_owner(&root);
    write_master(&root,&["000001","000002"]);
    use_real_writer_ledger(&root);
    let history=Candle::new(1788393600,8.,9.,7.,8.,2.);
    let old=Candle::new(1788480000,10.,11.,9.,10.,5.);
    for code in ["000001","000002"] {merge_write(&root,"krx","D",code,&[history]).await.unwrap();}
    merge_write(&root,"krx","D","000002",&[old]).await.unwrap();
    let saved2=std::fs::read(csv_path(&root,"krx","D","000002")).unwrap();
    let mut executor=Received{root:&root,fail:true,changed:false,calls:vec![]};
    let first=run_update_with_executor(&root,vec!["krx".into()],vec!["D".into()],0,
        fixture_now(),fixture_timing(),&mut executor).await.unwrap();
    assert_eq!(executor.calls,["krx:000001:D:kis","krx:000001:D:kis","krx:000002:D:kis"]);
    assert!(first.retry_pending && !first.coverage_complete);
    assert_eq!(first.daily_coverage["krx:D"].pending,BTreeSet::from(["000001".into()]));
    assert_eq!(first.coverage_counts["complete_kis"],1);
    assert_eq!((first.total,first.done,first.errors,first.unresolved_count),(2,2,1,1));
    assert_eq!(first.denominator.as_ref().unwrap().coordinates_count,2);
    assert_eq!(read_candles(&root,"krx","D","000001"),[history]);
    assert_eq!(std::fs::read(csv_path(&root,"krx","D","000002")).unwrap(),saved2);

    executor.fail=false;executor.calls.clear();
    let second=run_update_with_executor(&root,vec!["krx".into()],vec!["D".into()],0,
        fixture_now(),fixture_timing(),&mut executor).await.unwrap();
    // Full requested scope, not the retired calendar catch-up pending-only scope.
    assert_eq!(executor.calls,["krx:000001:D:kis","krx:000002:D:kis"]);
    assert_eq!(second.periods,["D"]);
    assert_eq!(second.denominator.as_ref().unwrap().coordinates_count,2);
    assert_eq!((second.total,second.done,second.errors,second.unresolved_count),(2,2,0,0));
    assert_eq!(second.coverage_counts["complete_kis"],2);
    assert!(second.coverage_complete && !second.retry_pending);
    assert!(second.daily_coverage["krx:D"].pending.is_empty());
    assert!(second.failures.is_empty() && second.summary_alert.is_none());
    let recovered=Candle::new(1788480000,20.,21.,19.,20.,5.);
    assert_eq!(read_candles(&root,"krx","D","000001"),[history,recovered]);
    assert_eq!(std::fs::read(csv_path(&root,"krx","D","000002")).unwrap(),saved2);

    let saved1=std::fs::read(csv_path(&root,"krx","D","000001")).unwrap();
    executor.changed=true;executor.calls.clear();
    let refreshed=run_update_with_executor(&root,vec!["krx".into()],vec!["D".into()],0,
        fixture_now(),fixture_timing(),&mut executor).await.unwrap();
    assert_eq!(executor.calls,["krx:000001:D:kis","krx:000002:D:kis"]);
    assert_eq!(read_candles(&root,"krx","D","000002"),
        [history,Candle::new(1788480000,30.,31.,29.,30.,5.)]);
    assert_eq!(std::fs::read(csv_path(&root,"krx","D","000001")).unwrap(),saved1);
    assert_eq!((refreshed.total,refreshed.done,refreshed.errors),(2,2,0));
    assert!(refreshed.coverage_complete);
    // write_master seeds a planning-only ledger too; a live catalog update must
    // keep the real writer's existing ledger, CSVs and provider history intact.
    let mut symbols=load_symbols(&root);
    symbols.push(Symbol{code:"000003".into(),name:"fixture-000003".into(),market:"KOSPI".into()});
    std::fs::write(Path::new(&root).join("shared/catalog/kr/symbols.json"),serde_json::to_vec(&symbols).unwrap()).unwrap();
    executor.calls.clear();
    let expanded=run_update_with_executor(&root,vec!["krx".into()],vec!["D".into()],0,
        fixture_now(),fixture_timing(),&mut executor).await.unwrap();
    assert_eq!(executor.calls,["krx:000001:D:kis","krx:000002:D:kis","krx:000003:D:kis"]);
    assert_eq!(expanded.denominator.as_ref().unwrap().coordinates_count,3);
    assert_eq!((expanded.total,expanded.done,expanded.errors),(3,3,0));
    assert_eq!(expanded.coverage_counts["complete_kis"],3);
    assert_eq!(read_candles(&root,"krx","D","000003"),[Candle::new(1788480000,30.,31.,29.,30.,5.)]);
    assert!(expanded.coverage_complete);
    println!("C fresh-request calls: initial failed A=2/B=1; retry A=1/B=1 (old catch-up A=1/B=0); refresh A=1/B=1; expanded A/B/C=1 each");
    std::fs::remove_dir_all(root).unwrap();
}
