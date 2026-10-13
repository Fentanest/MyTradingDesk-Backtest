// CAL-0d synthetic timing inputs, not operational measurements. Included inside
// the existing tests module to reuse its approved offline executor/WAL fixtures.
#[test]
fn cal0_candidate_time_models_are_not_an_operational_cause_verdict() {
    let production = Policy::production(14_400);
    assert_eq!(production.delays.map(|d| d.as_secs()), [60, 300]);
    let retry_seconds: u64 = production.delays.iter().map(|d| d.as_secs()).sum();
    // Same four-hour window. Half the legs transient-fail twice, then succeed:
    // the real retry policy contributes 180s/leg; three sends on failed legs.
    // Other independent fixtures can produce the same ~77-leg symptom.
    let cases = [
        (
            "normal_single_page",
            14_400_000u64,
            1_100u64,
            0u64,
            0u64,
            0u64,
        ),
        (
            "serial_backoff_half_transient",
            14_400_000,
            2_200,
            retry_seconds * 500,
            0,
            0,
        ),
        ("kis_fallback_slow", 14_400_000, 2_200, 60_000, 124_000, 0),
        ("coordinator_wait", 14_400_000, 1_100, 0, 0, 185_000),
        ("late_start", 85_000, 1_100, 0, 0, 0),
    ];
    let mut counts = vec![];
    for (name, window, communication, backoff, kis, permit) in cases {
        let per_leg = communication + backoff + kis + permit;
        let progress = window / per_leg;
        println!(
            "CAL0_MODEL {}",
            serde_json::json!({
                "scenario":name,"available_ms":window,"communication_ms_per_leg":communication,
                "backoff_ms_per_leg":backoff,"kis_gateway_ms_per_leg":kis,
                "permit_ms_per_leg":permit,"legs":progress,"operational_measurement":false
            })
        );
        counts.push(progress);
    }
    assert_eq!(counts, [13090, 79, 77, 77, 77]);
    // A counterfactual removes ONLY retry wait, keeping identical send cost.
    assert_eq!(14_400_000 / 2_200, 6545);
    // Cursor size/remaining work does not participate in the actual window predicate.
    assert!(production.permits(StdDuration::from_secs(300)));
    assert!(!Policy::production(0).permits(StdDuration::ZERO));
    for (utc, seconds) in [
        ("2026-09-25T20:00:00Z", 14_400), // 9/26 KST 05:00
        ("2026-09-25T20:30:00Z", 12_600), // 9/26 KST 05:30
        ("2026-09-26T00:00:00Z", 0),      // 9/26 KST 09:00
    ] {
        assert_eq!(
            remaining_update_window_seconds(
                chrono::DateTime::parse_from_rfc3339(utc)
                    .unwrap()
                    .with_timezone(&Utc)
            ),
            seconds
        );
    }
}

#[tokio::test]
async fn cal0_actual_serial_retry_and_fallback_are_timed_without_state_changes() {
    let root = root("cal0-backoff");
    let _owner = crate::series_ledger_store::test_owner(&root);
    let mut st = state();
    let mut fixture = Fixture {
        fail_symbol: Some(leg(0).symbol.symbol),
        ..Default::default()
    };
    let policy = Policy {
        deadline: None,
        delays: [StdDuration::from_secs(1); 2],
    };
    let mut budget = RunBudget::new(0);
    let (result, metrics) = update_metrics::scope(run_inner(
        &root,
        &mut st,
        &[leg(0), leg(1)],
        &mut fixture,
        &mut budget,
        &policy,
    ))
    .await;
    result.unwrap();
    // Two deterministic LS failures + one KIS failure, then a later LS success.
    assert_eq!(
        fixture.calls.iter().map(|(_, p)| *p).collect::<Vec<_>>(),
        [Provider::Ls, Provider::Ls, Provider::Ls]
    );
    assert_eq!((metrics.ls_executions, metrics.kis_executions), (3, 0));
    assert_eq!(metrics.updater_error_nonpositive_price, 2);
    assert_eq!(metrics.retry_after_absent, 2);
    assert!(metrics.backoff_ms >= 15, "{metrics:?}");
    assert!(metrics.elapsed_ms >= metrics.backoff_ms);
    assert_eq!((st.next_leg, st.done, st.unresolved_count), (2, 1, 1));
    assert!(st.execution_settled && !st.resume_pending && !st.coverage_complete);
    println!("CAL0_ACTUAL {}", serde_json::to_string(&metrics).unwrap());
    let stored: UsUpdateState =
        serde_json::from_slice(&std::fs::read(update_state_path(&root)).unwrap()).unwrap();
    assert_eq!(
        serde_json::to_value(stored).unwrap(),
        serde_json::to_value(st).unwrap()
    );
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn cal0_window_rejection_preserves_retry_evidence_and_sends_nothing() {
    let root = root("cal0-window");
    let _owner = crate::series_ledger_store::test_owner(&root);
    let l = leg(0);
    let mut st = state();
    let mut item = fresh(&st, &l);
    item.state.ls_attempts = 1;
    item.state.execution_state = Execution::LsRetryWait;
    item.state.next_retry_at = Some((Utc::now() + Duration::seconds(300)).to_rfc3339());
    st.inflight = Some(item.clone());
    let mut fixture = Fixture::default();
    let (result, metrics) = update_metrics::scope(run_inner(
        &root,
        &mut st,
        &[l],
        &mut fixture,
        &mut RunBudget::new(0),
        &Policy::production(60),
    ))
    .await;
    result.unwrap();
    assert_eq!(metrics.ls_executions + metrics.kis_executions, 0);
    assert!(fixture.calls.is_empty());
    assert_eq!(st.next_leg, 0);
    assert!(!st.execution_settled && st.resume_pending);
    assert_eq!(
        serde_json::to_value(st.inflight.as_ref().unwrap()).unwrap(),
        serde_json::to_value(item).unwrap()
    );
    assert_eq!(st.stopped_because, "window_exceeded");
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn cal0_settlement_allows_next_target_and_direct_daily_catchup() {
    let root = root("cal0-catchup");
    let _owner = crate::series_ledger_store::test_owner(&root);
    let mut st = state();
    st.boundary_plan.decisions.insert(
        "W".into(),
        crate::candle_due::Decision::BoundaryWaitCalendar {
            reason: "synthetic weekday unknown".into(),
        },
    );
    let mut fixture = Fixture {
        fail_symbol: Some(leg(0).symbol.symbol),
        ..Default::default()
    };
    run(
        &root,
        &mut st,
        &[leg(0)],
        &mut fixture,
        &mut RunBudget::new(0),
        &policy(),
    )
    .await
    .unwrap();
    assert!(st.execution_settled && !st.resume_pending);
    assert_eq!(st.unresolved_count, 1);
    assert_eq!(st.stopped_because, "boundary_wait_calendar");
    // This is the exact run_update resume/target predicate; unresolved/calendar
    // coverage does not hold a completed campaign's target back.
    let resume_requested = st.running || st.resume_pending || !st.regular_zero_rechecks.is_empty();
    assert!(!resume_requested);
    let now = chrono::DateTime::parse_from_rfc3339("2026-09-26T00:00:00Z")
        .unwrap()
        .timestamp();
    let next_target = full_session_settled_date(now);
    assert_eq!(next_target, "2026-09-25");
    let mut next = leg(1);
    // Seed the old row, then exercise the production fetch-range and actual
    // direct-provider merge/provenance/WAL path with a synthetic response.
    let old = envelope(&next, "110");
    crate::candle_provenance::scope(seed_legacy_kis_fixture(&root, &next, &old))
        .await
        .unwrap();
    let old_to = coverage(&root, "D", &next.symbol.symbol).unwrap().1;
    let (back, over_cap) = catch_up_back_days(1, Some(&old_to), "20260925");
    assert!(!over_cap && back >= 21);
    // Replay the complete synthetic weekday gap through the existing direct
    // KIS row adapter and WAL. The fixture declares these dates open; no real
    // calendar or broker is accessed, and no daily bar is synthesized.
    let mut expected = std::collections::BTreeSet::new();
    let end = NaiveDate::parse_from_str(&next_target, "%Y-%m-%d").unwrap();
    let mut day = NaiveDate::from_ymd_opt(2026, 9, 7).unwrap();
    while day <= end {
        if !matches!(day.weekday(), Weekday::Sat | Weekday::Sun) {
            next.target_date = day.to_string();
            next.bucket_id = next.target_date.clone();
            let date = day.format("%Y%m%d").to_string();
            let mut response = envelope(&next, "112");
            let raw = response["raw_response"]
                .as_str()
                .unwrap()
                .replace("20260904", &date);
            response["raw_response"] = serde_json::json!(raw);
            response["response_sha256"] = serde_json::json!(crate::candle_csv::sha(raw.as_bytes()));
            response["request"]["query"]["BYMD"] = serde_json::json!(date);
            let outcome =
                crate::candle_provenance::scope(seed_legacy_kis_fixture(&root, &next, &response))
                    .await
                    .unwrap();
            assert!(outcome.stored_rows > 0 && !outcome.proof_ids.is_empty());
            expected.insert(day.and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp());
        }
        day = day.succ_opt().unwrap();
    }
    assert_eq!(
        coverage(&root, "D", &next.symbol.symbol).unwrap().1,
        "20260925"
    );
    let rows = crate::candle_csv::read(&csv_path(&root, "D", &next.symbol.symbol)).unwrap();
    let actual: std::collections::BTreeSet<_> = rows.iter().map(|r| r.candle.ts).collect();
    assert_eq!(expected.len(), 15);
    assert_eq!(rows.len(), 16); // preserve the 9/4 row as well
    assert_eq!(expected.difference(&actual).count(), 0);
    assert!(rows
        .iter()
        .all(|r| r.source == "kis" && !r.proof_id.is_empty()));
    assert!(
        !committed_target_proofs(&root, "D", &next.symbol.symbol, "2026-09-25")
            .unwrap()
            .is_empty()
    );
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn cal0_run_tracing_contract_captures_start_end_fields_and_private_error() {
    use tracing::instrument::WithSubscriber;
    for failed in [false, true] {
        let root = root("cal0-log-synthetic-private-path");
        let owner = crate::series_ledger_store::test_owner(&root);
        let mut st = state();
        st.started_at = Utc::now().to_rfc3339();
        st.current = "synthetic-private-state".into();
        save_update_state(&root, &st);
        let start_bytes = std::fs::metadata(update_state_path(&root)).unwrap().len();
        if failed {
            owner.block_startup_writes("synthetic-private-error".into());
        }
        let events = update_metrics::capture::Events::default();
        let result = run(
            &root,
            &mut st,
            &[leg(0)],
            &mut Fixture::default(),
            &mut RunBudget::new(0),
            &Policy::production(60),
        )
        .with_subscriber(events.subscriber())
        .await;
        assert_eq!(result.is_err(), failed);
        let captured = events.0.lock().unwrap();
        assert_eq!(
            captured.len(),
            2,
            "exactly one start/end pair even on failure"
        );
        let (start, end) = (&captured[0], &captured[1]);
        assert_eq!(start["event"], "us_update_run_start");
        assert_eq!(end["event"], "us_update_run_end");
        fn keys(m: &serde_json::Map<String, Value>) -> std::collections::BTreeSet<&str> {
            m.keys().map(String::as_str).collect()
        }
        assert_eq!(keys(start), "event schema started_at invocation_started_at campaign_id target_date available_ms policy_ms preparation_ms next_leg legs_total state_file_bytes state_file_size_known".split_whitespace().collect());
        assert_eq!(keys(end), "event schema started_at deadline available_ms policy_ms preparation_ms stop_code metrics cursor_delta completed_delta errors_delta calls_delta next_leg legs_total unresolved pending_rechecks inflight execution_settled provider_breaker failed state_file_bytes state_file_size_known".split_whitespace().collect());
        assert_eq!(start["schema"], 1);
        assert_eq!(end["schema"], 1);
        assert_eq!(start["started_at"], end["started_at"]);
        for time in [
            &start["started_at"],
            &start["invocation_started_at"],
            &end["deadline"],
        ] {
            chrono::DateTime::parse_from_rfc3339(time.as_str().unwrap()).unwrap();
        }
        assert_eq!(start["state_file_bytes"], start_bytes);
        assert_eq!(
            end["state_file_bytes"],
            std::fs::metadata(update_state_path(&root)).unwrap().len()
        );
        assert_eq!(start["state_file_size_known"], true);
        assert_eq!(end["state_file_size_known"], true);
        assert_eq!(end["failed"], failed);
        let metrics: Value = serde_json::from_str(end["metrics"].as_str().unwrap()).unwrap();
        let metrics = metrics.as_object().unwrap();
        assert!(metrics.values().all(Value::is_u64));
        // Explicit schema expectation, independent of Metrics serialization.
        assert_eq!(keys(metrics), METRICS_FIELDS.split_whitespace().collect());
        assert_eq!(metrics["ls_executions"], u64::from(!failed));
        let output = serde_json::to_string(&*captured).unwrap();
        for secret in [
            "synthetic-private-path",
            "synthetic-private-state",
            "synthetic-private-error",
        ] {
            assert!(
                !output.contains(secret),
                "diagnostics must not include {secret}"
            );
        }
        std::fs::remove_dir_all(root).unwrap();
    }
}

const METRICS_FIELDS: &str = "ls_pages peak_inflight checkpoint_bytes checkpoint_writes wal_csv_ms calendar_projection_ms walk_throttle_sleep_ms walk_throttle_retries coordinator_result_success coordinator_result_throttle coordinator_result_http_5xx coordinator_result_transport_error coordinator_result_queued_outside_window coordinator_result_other coordinator_http_5xx updater_error_storage_pending updater_error_generation_busy updater_error_recovery_conflict updater_error_basis_mismatch updater_error_provider_global updater_error_provider_response_invalid updater_error_provider_transient updater_error_credential_unavailable updater_error_nonpositive_price updater_error_provider_empty updater_error_integrity_rejected updater_error_other retry_after_absent retry_after_zero retry_after_1_60s retry_after_61_300s retry_after_over_300s max_retry_after_s elapsed_ms executor_ms backoff_ms retry_wait_requested_ms window_rejected_wait_ms checkpoint_ms merge_ms storage_lock_ms coordinator_rpc_ms coordinator_rpc_attempts coordinator_responses coordinator_unobserved last_attempt_permit_ms last_attempt_broker_ms coordinator_timing_missing g3203_sends_reported g3204_sends_reported kis_gateway_ms kis_gateway_requests ls_executions kis_executions";

// Actual provider adapter -> existing physical coordinate -> WAL -> campaign.
struct Cal0ProjectionExecutor {
    root: String,
    calls: Vec<String>,
    fail_publication: bool,
}
impl Executor for Cal0ProjectionExecutor {
    fn execute<'a>(
        &'a mut self,
        leg: &'a UpdateLeg,
        _provider: Provider,
        budget: &'a mut RunBudget,
        _max_physical_attempts: Option<u8>,
    ) -> Pin<Box<dyn Future<Output = Result<UpdatePeriodOutcome>> + Send + 'a>> {
        self.calls.push(leg.symbol.symbol.clone());
        budget.spend_calls(1);
        Box::pin(async move {
            use crate::series_ledger_store::paths;
            let coordinate = format!("candle-store/us/D/{}.csv", leg.symbol.symbol);
            if self.fail_publication {
                paths::WRITE_FAULT.with(|f| {
                    *f.borrow_mut() = Some((
                        "rename".into(),
                        paths::payload_ref(&"a".repeat(64), &coordinate),
                    ));
                });
            }
            let outcome = crate::candle_provenance::scope(seed_legacy_kis_fixture(
                &self.root,
                leg,
                &envelope(leg, "112"),
            ))
            .await;
            paths::WRITE_FAULT.with(|f| *f.borrow_mut() = None);
            outcome
        })
    }
}

async fn cal0_seed_old_coordinate(root: &str, leg: &UpdateLeg) {
    let calendar_path = Path::new(root).join("shared/market-calendar/market-ledger.json");
    let mut calendar: Value =
        serde_json::from_slice(&std::fs::read(&calendar_path).unwrap()).unwrap();
    let mut entry = calendar["entries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["market"] == "us")
        .unwrap()
        .clone();
    entry["date"] = "20120116".into();
    entry["proof"]["proof_id"] = "fixture-old-date".into();
    calendar["entries"].as_array_mut().unwrap().push(entry);
    std::fs::write(&calendar_path, serde_json::to_vec(&calendar).unwrap()).unwrap();
    let mut old = leg.clone();
    old.target_date = "2012-01-16".into();
    old.bucket_id = old.target_date.clone();
    let mut response = envelope(&old, "110");
    let raw = response["raw_response"]
        .as_str()
        .unwrap()
        .replace("20260904", "20120116");
    response["response_sha256"] = crate::candle_csv::sha(raw.as_bytes()).into();
    response["raw_response"] = raw.into();
    response["request"]["query"]["BYMD"] = "20120116".into();
    crate::candle_provenance::scope(seed_legacy_kis_fixture(root, &old, &response))
        .await
        .unwrap();
}

#[tokio::test]
async fn cal0_missing_historical_calendar_isolates_before_prepare_and_resumes_next() {
    for before_coverage in [false, true] {
        let (_data, owner, root) = crate::series_ledger_store::test_empty_physical_store();
        let legs = [leg(0), leg(1)];
        cal0_seed_old_coordinate(&root, &legs[0]).await;
        let path = csv_path(&root, "D", &legs[0].symbol.symbol);
        let before = std::fs::read(&path).unwrap();
        let calendar_path = Path::new(&root).join("shared/market-calendar/market-ledger.json");
        let mut calendar: Value =
            serde_json::from_slice(&std::fs::read(&calendar_path).unwrap()).unwrap();
        calendar["entries"].as_array_mut().unwrap().retain(|e| {
            e["date"] != "20120116"
                && (!before_coverage || e["date"].as_str().unwrap() >= "20260101")
        });
        if !before_coverage {
            // A sparse axis starting before 2012: missing proof is NOT before coverage.
            let mut start = calendar["entries"]
                .as_array()
                .unwrap()
                .iter()
                .find(|e| e["market"] == "us")
                .unwrap()
                .clone();
            start["date"] = "20120103".into();
            start["proof"]["proof_id"] = "fixture-coverage-start".into();
            calendar["entries"].as_array_mut().unwrap().push(start);
        }
        std::fs::write(&calendar_path, serde_json::to_vec(&calendar).unwrap()).unwrap();
        let mut st = state();
        st.frozen_legs = legs.to_vec();
        st.frozen_work_ref = crate::candle_due::freeze_work(&root, &st.frozen_legs).unwrap();
        let mut executor = Cal0ProjectionExecutor {
            root: root.clone(),
            calls: vec![],
            fail_publication: false,
        };
        run(
            &root,
            &mut st,
            &legs,
            &mut executor,
            &mut RunBudget::new(20),
            &policy(),
        )
        .await
        .unwrap();
        assert_eq!(executor.calls, ["C00", "C01"]);
        assert_eq!(st.next_leg, 2);
        assert_eq!(st.done, if before_coverage { 2 } else { 1 });
        assert_eq!(st.unresolved_count, usize::from(!before_coverage));
        assert!(st.execution_settled && !st.resume_pending);
        let rows = crate::candle_csv::read(&path).unwrap();
        assert_eq!(
            rows[0].candle.ts,
            NaiveDate::from_ymd_opt(2012, 1, 16)
                .unwrap()
                .and_hms_opt(0, 0, 0)
                .unwrap()
                .and_utc()
                .timestamp()
        );
        if before_coverage {
            assert_eq!(rows.len(), 2);
            let view = owner.try_read_view().unwrap();
            let coordinate = view.coordinate("candle-store/us/D/C00.csv").unwrap();
            assert_eq!(
                coordinate.envelope.logical.dates[0].calendar_proof_id,
                crate::data_integrity_ledger::CALENDAR_BEFORE_COVERAGE
            );
        } else {
            assert_eq!(std::fs::read(&path).unwrap(), before);
            let item = st.isolated.get(&key(&legs[0])).unwrap();
            assert_eq!(item.state.coverage_state, Coverage::MissingRetryable);
            assert_eq!(
                item.state.last_error_class,
                "calendar_projection_unavailable_before_prepare"
            );
            assert!(item.state.last_error.contains("20120116"));
            assert!(item.state.last_error.contains("committed=false"));
            assert!(item.state.next_retry_at.is_some());
        }
        // Reopen owner and persisted campaign; no replay/send at the blocked coordinate.
        drop(owner);
        let _owner = crate::series_ledger_store::test_recover_physical_store(&root);
        let mut restored: UsUpdateState =
            serde_json::from_slice(&std::fs::read(update_state_path(&root)).unwrap()).unwrap();
        // These fields deliberately live in the immutable manifest, not status JSON.
        restored.frozen_legs =
            crate::candle_due::thaw_work(&root, &restored.frozen_work_ref).unwrap();
        assert_eq!(restored.frozen_work_ref, st.frozen_work_ref);
        executor.calls.clear();
        run(
            &root,
            &mut restored,
            &legs,
            &mut executor,
            &mut RunBudget::new(20),
            &policy(),
        )
        .await
        .unwrap();
        assert!(executor.calls.is_empty());
        assert_eq!(restored.next_leg, 2);
        assert_eq!(restored.frozen_legs.len(), 2);
        if !before_coverage {
            // Crash after isolation checkpoint but before cursor advancement.
            // Restore that prefix: the isolated leg must not send or count done.
            restored.next_leg = 0;
            restored.done = 0;
            restored.resume_pending = true;
            run(
                &root,
                &mut restored,
                &legs,
                &mut executor,
                &mut RunBudget::new(20),
                &policy(),
            )
            .await
            .unwrap();
            assert_eq!(executor.calls, ["C01"]);
            assert_eq!((restored.next_leg, restored.done), (2, 1));
        }
    }
}

#[tokio::test]
async fn cal0_committed_projection_failure_stops_with_reason_and_limited_redo() {
    let (_data, owner, root) = crate::series_ledger_store::test_empty_physical_store();
    let legs = [leg(0), leg(1)];
    let mut st = state();
    let mut executor = Cal0ProjectionExecutor {
        root: root.clone(),
        calls: vec![],
        fail_publication: true,
    };
    let error = run(
        &root,
        &mut st,
        &legs,
        &mut executor,
        &mut RunBudget::new(20),
        &policy(),
    )
    .await
    .unwrap_err();
    assert!(format!("{error:#}").contains("committed=true"));
    assert_eq!(executor.calls, ["C00"]);
    assert_eq!((st.next_leg, st.done), (0, 0));
    assert!(st.isolated.is_empty());
    assert!(st.running && !st.execution_settled && st.resume_pending);
    assert!(st.stopped_because.contains("committed=true"));
    assert!(st.finished_at.is_some());
    assert_eq!(st.inflight.as_ref().unwrap().state.ls_attempts, 1);
    let saved: UsUpdateState =
        serde_json::from_slice(&std::fs::read(update_state_path(&root)).unwrap()).unwrap();
    assert_eq!(saved.stopped_because, st.stopped_because);
    assert!(saved.inflight.is_some());
    let path = csv_path(&root, "D", "C00");
    let canonical = std::fs::read(&path).unwrap();
    assert!(!crate::candle_wal::is_committed(
        &root,
        "candle-store/us/D/C00.csv"
    ));
    drop(owner);
    let _owner = crate::series_ledger_store::test_recover_physical_store(&root);
    assert!(crate::candle_wal::is_committed(
        &root,
        "candle-store/us/D/C00.csv"
    ));
    assert_eq!(canonical, std::fs::read(path).unwrap());
}

#[tokio::test]
async fn cal0_missing_calendar_axis_remains_safety_stop() {
    let (_data, _owner, root) = crate::series_ledger_store::test_empty_physical_store();
    let calendar_path = Path::new(&root).join("shared/market-calendar/market-ledger.json");
    let mut calendar: Value =
        serde_json::from_slice(&std::fs::read(&calendar_path).unwrap()).unwrap();
    calendar["entries"] = serde_json::json!([]);
    std::fs::write(calendar_path, serde_json::to_vec(&calendar).unwrap()).unwrap();
    let mut st = state();
    let mut executor = Cal0ProjectionExecutor {
        root: root.clone(),
        calls: vec![],
        fail_publication: false,
    };
    let error = run(
        &root,
        &mut st,
        &[leg(0), leg(1)],
        &mut executor,
        &mut RunBudget::new(20),
        &policy(),
    )
    .await
    .unwrap_err();
    assert!(format!("{error:#}").contains("market calendar proof axis absent"));
    assert_eq!(executor.calls, ["C00"]);
    assert_eq!(st.next_leg, 0);
    assert!(st.isolated.is_empty());
    assert!(st.inflight.is_some());
    assert!(st
        .stopped_because
        .contains("market calendar proof axis absent"));
}

#[tokio::test]
async fn cal0_fix2_failure_preserves_boot_resume() {
    let (_data, _owner, root) = crate::series_ledger_store::test_empty_physical_store();
    let mut st = state();
    let mut executor = Cal0ProjectionExecutor {
        root: root.clone(),
        calls: vec![],
        fail_publication: true,
    };
    run(
        &root,
        &mut st,
        &[leg(0), leg(1)],
        &mut executor,
        &mut RunBudget::new(20),
        &policy(),
    )
    .await
    .unwrap_err();
    let saved = current_update_state(&root);
    assert!(
        saved.running,
        "main.rs boot resume consumes durable running"
    );
    assert!(saved.resume_pending && !saved.execution_settled);
    assert!(saved.stopped_because.contains("committed=true"));
    assert!(saved.finished_at.is_some());
    assert_eq!(executor.calls, ["C00"]);
}

struct Cal0QueueFailureExecutor {
    root: String,
    projection_error: Option<anyhow::Error>,
    durable_intent: Option<Value>,
    calls: usize,
}
impl Executor for Cal0QueueFailureExecutor {
    fn execute<'a>(
        &'a mut self,
        _leg: &'a UpdateLeg,
        _provider: Provider,
        _budget: &'a mut RunBudget,
        _max_physical_attempts: Option<u8>,
    ) -> Pin<Box<dyn Future<Output = Result<UpdatePeriodOutcome>> + Send + 'a>> {
        self.calls += 1;
        self.durable_intent = Some(
            serde_json::from_slice(&std::fs::read(update_state_path(&self.root)).unwrap()).unwrap(),
        );
        // Real non-StoreError read failure after the provider intent was saved.
        std::fs::create_dir(Path::new(&self.root).join("candle-store/_weekend-period-queue.json"))
            .unwrap();
        let error = self.projection_error.take();
        Box::pin(async move {
            match error {
                Some(error) => Err(error),
                None => Ok(UpdatePeriodOutcome {
                    stored_rows: 1,
                    proof_ids: vec!["fixture-committed-target".into()],
                    ..Default::default()
                }),
            }
        })
    }
}

#[tokio::test]
async fn cal0_fix2_queue_io_preserves_durable_intent_and_only_stop_fields_change() {
    for isolation_path in [false, true] {
        let (_data, _owner, root) = crate::series_ledger_store::test_empty_physical_store();
        let projection_error = if isolation_path {
            cal0_seed_old_coordinate(&root, &leg(0)).await;
            let path = Path::new(&root).join("shared/market-calendar/market-ledger.json");
            let mut calendar: Value =
                serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
            // Keep axis start before the historical gap.
            let entry = calendar["entries"]
                .as_array_mut()
                .unwrap()
                .iter_mut()
                .find(|e| e["date"] == "20120116")
                .unwrap();
            entry["date"] = "20120103".into();
            std::fs::write(path, serde_json::to_vec(&calendar).unwrap()).unwrap();
            Some(
                crate::candle_provenance::scope(seed_legacy_kis_fixture(
                    &root,
                    &leg(0),
                    &envelope(&leg(0), "112"),
                ))
                .await
                .unwrap_err(),
            )
        } else {
            None
        };
        let mut st = state();
        let mut first = weekend_leg(0, "W");
        first.symbol.exchange = "other-period-consumer".into();
        let mut item = fresh(&st, &first);
        item.state.manual_retry_id = Some("fixture-reservation".into());
        item.state.manual_retry_total_remaining = Some(27);
        item.state.manual_retry_ls_remaining = Some(24);
        item.state.manual_retry_kis_remaining = Some(3);
        st.inflight = Some(item);
        let mut executor = Cal0QueueFailureExecutor {
            root: root.clone(),
            projection_error,
            durable_intent: None,
            calls: 0,
        };
        let error = run(
            &root,
            &mut st,
            &[first, leg(1)],
            &mut executor,
            &mut RunBudget::new(20),
            &policy(),
        )
        .await
        .unwrap_err();
        assert!(error
            .downcast_ref::<crate::series_ledger_store::StoreError>()
            .is_none());
        assert!(format!("{error:#}").contains("read weekend period queue"));
        let mut saved: Value =
            serde_json::from_slice(&std::fs::read(update_state_path(&root)).unwrap()).unwrap();
        let mut intent = executor.durable_intent.unwrap();
        assert_eq!(
            saved["inflight"], intent["inflight"],
            "isolation_path={isolation_path}"
        );
        assert_eq!(
            saved["inflight"]["state"]["manual_retry_total_remaining"],
            19
        );
        assert!(saved["stopped_because"]
            .as_str()
            .unwrap()
            .contains("read weekend period queue"));
        assert!(saved["finished_at"].is_string());
        assert_eq!(saved["resume_pending"], true);
        for field in ["stopped_because", "finished_at", "resume_pending"] {
            saved.as_object_mut().unwrap().remove(field);
            intent.as_object_mut().unwrap().remove(field);
        }
        assert_eq!(
            saved, intent,
            "failure must update only the three stop fields"
        );
        assert_eq!(executor.calls, 1);
    }
}

#[tokio::test]
async fn cal0_fix2_missing_target_calendar_stops_first_coordinate() {
    let (_data, _owner, root) = crate::series_ledger_store::test_empty_physical_store();
    let path = Path::new(&root).join("shared/market-calendar/market-ledger.json");
    let mut calendar: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    calendar["entries"]
        .as_array_mut()
        .unwrap()
        .retain(|e| !(e["market"] == "us" && e["date"] == "20260904"));
    std::fs::write(path, serde_json::to_vec(&calendar).unwrap()).unwrap();
    let mut st = state();
    let mut executor = Cal0ProjectionExecutor {
        root: root.clone(),
        calls: vec![],
        fail_publication: false,
    };
    let error = run(
        &root,
        &mut st,
        &[leg(0), leg(1)],
        &mut executor,
        &mut RunBudget::new(20),
        &policy(),
    )
    .await
    .unwrap_err();
    assert!(format!("{error:#}").contains("market calendar proof absent"));
    assert_eq!(executor.calls, ["C00"]);
    assert_eq!((st.next_leg, st.done), (0, 0));
    let saved = current_update_state(&root);
    assert!(saved.isolated.is_empty());
    assert!(saved.stopped_because.contains("20260904"));
    assert!(saved.inflight.is_some());
    assert!(!csv_path(&root, "D", "C00").exists());
}

#[tokio::test]
async fn cal0_fix2_commit_append_failure_after_rename_stops() {
    let (_data, _owner, root) = crate::series_ledger_store::test_empty_physical_store();
    let mut cause = crate::series_ledger_store::StoreError::new(
        crate::series_ledger_store::ErrorKind::StorageUnavailable,
        "market calendar proof absent for us:regular on 20120116",
    );
    // Even an otherwise isolatable typed date must stop after WAL starts.
    cause.missing_calendar_date = NaiveDate::from_ymd_opt(2012, 1, 16);
    crate::candle_wal::COMMIT_FAULT.with(|slot| {
        *slot.borrow_mut() = Some((Path::new(&root).to_path_buf(), cause));
    });
    let mut st = state();
    let mut executor = Cal0ProjectionExecutor {
        root: root.clone(),
        calls: vec![],
        fail_publication: false,
    };
    let result = run(
        &root,
        &mut st,
        &[leg(0), leg(1)],
        &mut executor,
        &mut RunBudget::new(20),
        &policy(),
    )
    .await;
    assert!(
        crate::candle_wal::COMMIT_FAULT
            .with(|slot| slot.borrow_mut().take())
            .is_none(),
        "COMMIT append fault must have fired"
    );
    let error = result.unwrap_err();
    assert!(format!("{error:#}").contains("committed=false"));
    assert!(error
        .downcast_ref::<crate::candle_wal::CalendarProjectionPreflight>()
        .is_none());
    assert_eq!(executor.calls, ["C00"]);
    assert_eq!((st.next_leg, st.done), (0, 0));
    let saved = current_update_state(&root);
    assert!(saved.running && saved.resume_pending);
    assert!(saved.isolated.is_empty());
    assert!(saved.stopped_because.contains("committed=false"));
    assert_eq!(saved.inflight.as_ref().unwrap().state.ls_attempts, 1);
    // Canonical rename happened, but COMMIT and projection publication did not.
    assert_eq!(
        crate::candle_csv::read(&csv_path(&root, "D", "C00"))
            .unwrap()
            .len(),
        1
    );
    assert!(!crate::candle_wal::is_committed(
        &root,
        "candle-store/us/D/C00.csv"
    ));
}
