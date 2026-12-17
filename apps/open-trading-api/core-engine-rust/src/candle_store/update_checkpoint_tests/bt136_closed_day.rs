//! BT #136 (D544): scheduled confirmed-closed-day D/1m skip, with DEGATE
//! non-skip boundaries and next-day catch-up.
use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};

fn at(raw: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(raw)
        .expect("fixture time")
        .with_timezone(&Utc)
}

fn fire_of(now: DateTime<Utc>) -> NaiveDate {
    now.with_timezone(&crate::util::kst_offset()).date_naive()
}

fn closed_weekday() -> &'static str {
    "2026-09-07"
}

struct MockKis {
    url: String,
    queries: Arc<Mutex<Vec<BTreeMap<String, String>>>>,
    server: tokio::task::JoinHandle<()>,
}

async fn mock_kis(daily_dates: Vec<String>, minute_dates: Vec<String>) -> MockKis {
    let queries = Arc::new(Mutex::new(Vec::new()));
    let seen = queries.clone();
    let app = axum::Router::new().route(
        "/internal/candle-ingestion/domestic-equity/:code",
        axum::routing::get(
            move |axum::extract::Query(q): axum::extract::Query<BTreeMap<String, String>>| {
                let (seen, daily, minutes) =
                    (seen.clone(), daily_dates.clone(), minute_dates.clone());
                async move {
                    let from = q.get("from").cloned().unwrap_or_default();
                    let to = q.get("to").cloned().unwrap_or_default();
                    let payload: Vec<Value> = if q.get("period").map(String::as_str) == Some("1m") {
                        minutes
                            .iter()
                            .filter(|d| **d >= from && **d <= to)
                            .flat_map(|date| {
                                ["090000", "151500"].map(|time| {
                                    serde_json::json!({
                                        "stck_bsop_date": date,
                                        "stck_cntg_hour": time,
                                        "stck_oprc": "100",
                                        "stck_hgpr": "101",
                                        "stck_lwpr": "99",
                                        "stck_prpr": "100",
                                        "cntg_vol": "10"
                                    })
                                })
                            })
                            .collect()
                    } else {
                        daily
                            .iter()
                            .filter(|d| **d >= from && **d <= to)
                            .rev()
                            .map(|d| {
                                serde_json::json!({
                                    "stck_bsop_date": d,
                                    "stck_oprc": "100",
                                    "stck_hgpr": "101",
                                    "stck_lwpr": "99",
                                    "stck_clpr": "100",
                                    "acml_vol": "10"
                                })
                            })
                            .collect()
                    };
                    seen.lock().unwrap().push(q.clone());
                    let raw = serde_json::json!({
                        "rt_cd": "0",
                        "msg_cd": "MCA00000",
                        "msg1": "ok",
                        "output2": payload
                    })
                    .to_string();
                    axum::Json(serde_json::json!({
                        "request": q,
                        "response_sha256": crate::candle_csv::sha(raw.as_bytes()),
                        "raw_response": raw
                    }))
                }
            },
        ),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    MockKis {
        url,
        queries,
        server,
    }
}

struct KisReplay<'a> {
    state: &'a EngineState,
    now: DateTime<Utc>,
    calls: Arc<AtomicUsize>,
}

impl UpdateExecutor for KisReplay<'_> {
    fn execute<'a>(
        &'a mut self,
        task: &'a UpdateTask,
        provider: UpdateProvider,
        target: &'a str,
    ) -> Pin<
        Box<
            dyn Future<
                    Output = std::result::Result<UpdateProviderSuccess, UpdateAttemptError>,
                > + Send
                + 'a,
        >,
    > {
        self.calls.fetch_add(1, Ordering::SeqCst);
        Box::pin(async move {
            assert_eq!(provider, UpdateProvider::Kis);
            update_symbol_period_kis_at(
                self.state,
                &task.venue,
                &task.code,
                &task.period,
                target,
                self.now,
                task.catch_up.as_ref(),
            )
            .await
            .map_err(|e| classify_attempt_error(provider, e))
        })
    }
}

#[derive(Clone, Default)]
struct ForkFixture {
    calls: Arc<Mutex<Vec<String>>>,
    halt_prepares: Arc<AtomicUsize>,
}

impl UpdateExecutor for ForkFixture {
    fn fork(&self) -> Option<Self> {
        Some(self.clone())
    }
    fn prepare_halt<'a>(
        &'a mut self,
        _date: &'a str,
    ) -> Pin<Box<dyn Future<Output = Option<halt::Snapshot>> + Send + 'a>> {
        self.halt_prepares.fetch_add(1, Ordering::SeqCst);
        Box::pin(async { None })
    }
    fn target_row_stored(&self, _: &str, _: &UpdateTask, _: &str) -> bool {
        true
    }
    fn execute<'a>(
        &'a mut self,
        task: &'a UpdateTask,
        _provider: UpdateProvider,
        _target: &'a str,
    ) -> Pin<
        Box<
            dyn Future<
                    Output = std::result::Result<UpdateProviderSuccess, UpdateAttemptError>,
                > + Send
                + 'a,
        >,
    > {
        self.calls.lock().unwrap().push(task.key.clone());
        Box::pin(async {
            Ok(UpdateProviderSuccess::Complete {
                rows: 1,
                proof_ids: vec![],
            })
        })
    }
}

async fn status_json(root: &str) -> Value {
    let state = fixture_engine(root, None);
    let axum::Json(status) =
        crate::store_routes::candle_update_status(axum::extract::State(state)).await;
    status
}

#[tokio::test]
async fn bt136_scheduled_confirmed_closed_day_skips_d_and_minute_and_exposes_reason() {
    for (label, date, state) in [
        ("holiday", closed_weekday(), Some("confirmed_closed")),
        ("weekend", "2026-09-05", None),
    ] {
        let root_dir = temp_data_root(&format!("bt136-skip-{label}"));
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        write_master(&root, &["000001"]);
        if let Some(state) = state {
            set_calendar_state(&root, &date.replace('-', ""), state);
        }
        // A previous daily_coverage entry must survive the closed-day skip.
        let mut previous = UpdateProgress::default();
        previous.daily_coverage.insert(
            "krx:D".into(),
            DailyCoverage {
                date: "2026-09-04".into(),
                ..DailyCoverage::default()
            },
        );
        save_update_progress(&root, &previous).unwrap();

        let now = at(&format!("{date}T12:10:00Z"));
        let fire = fire_of(now);
        assert_eq!(fire.to_string(), date);
        let periods = vec!["D".to_string(), "1m".to_string()];
        let mut executor = FixtureExecutor::default();
        let mut admitted = false;
        let progress = run_update_admitted(
            &root,
            vec!["krx".into()],
            periods.clone(),
            0,
            now,
            fixture_timing(),
            &mut executor,
            &mut admitted,
            Some(fire),
        )
        .await
        .unwrap();
        assert!(executor.calls.is_empty(), "{label}: {:?}", executor.calls);
        assert_eq!(
            executor.halt_prepares.load(Ordering::SeqCst),
            0,
            "{label}: halt::refresh_selection must not run without krx D/1m tasks"
        );
        assert_eq!(progress.stopped_because, "scheduled_confirmed_closed_day");
        assert!(!progress.retry_pending);
        assert!(progress.execution_settled);
        assert!(progress.coverage_complete);
        assert_eq!((progress.total, progress.done), (0, 0));
        assert!(scheduled_run_finished(
            admitted,
            Some(&progress),
            "krx",
            &periods
        ));
        assert_eq!(progress.daily_coverage["krx:D"].date, "2026-09-04");
        assert!(!progress.daily_coverage.contains_key("krx:1m"));
        let skip = &progress.skipped_closed_days[0];
        assert_eq!(skip.venue, "krx");
        assert_eq!(skip.date, date);
        assert_eq!(skip.periods, ["D", "1m"]);
        assert_eq!(skip.reason, "scheduled_confirmed_closed_day");
        assert!(!skip.proof.proof_id.is_empty());
        assert!(!skip.proof.dates.is_empty());
        assert!(!skip.proof.date_proof_ids.is_empty());
        let status = status_json(&root).await;
        assert_eq!(status["stopped_because"], "scheduled_confirmed_closed_day");
        assert_eq!(status["retry_pending"], false);
        assert_eq!(status["execution_settled"], true);
        assert_eq!(status["coverage_complete"], true);
        assert_eq!(status["skipped_closed_days"][0]["venue"], "krx");
        assert_eq!(status["skipped_closed_days"][0]["date"], date);
        assert_eq!(
            status["skipped_closed_days"][0]["reason"],
            "scheduled_confirmed_closed_day"
        );
        assert_eq!(
            status["skipped_closed_days"][0]["periods"],
            serde_json::json!(["D", "1m"])
        );
        assert!(status["skipped_closed_days"][0]["proof"]["proof_id"]
            .as_str()
            .is_some_and(|id| !id.is_empty()));
        let summary =
            crate::ingestion_observability::campaign_summary_for_test(&root, "kr_incremental");
        assert_eq!(summary["availability"], "available", "{summary}");
        assert_eq!(summary["stopped_reason"], "scheduled_confirmed_closed_day");
        assert_eq!(summary["coverage_complete"], true);
        assert_eq!(summary["coverage_state"], "reported_complete");
        let page =
            crate::ingestion_coordinates::test_expected_page_for_owner(&root, "kr_incremental")
                .unwrap_or_else(|error| panic!("{label}: coordinates rejected: {error}"));
        assert_eq!(page["total"], 0);
        assert_eq!(page["returned_count"], 0);
        assert_eq!(page["rows"], serde_json::json!([]));
        // Arbitrary zero-task checkpoints are still rejected fail-closed.
        let progress_path = update_progress_path(&root);
        let valid_bytes = std::fs::read(&progress_path).unwrap();
        for (key, value) in [
            ("skipped_closed_days", serde_json::json!([])),
            ("stopped_because", serde_json::json!("settled_coverage_complete")),
        ] {
            let mut corrupted: Value = serde_json::from_slice(&valid_bytes).unwrap();
            corrupted[key] = value;
            std::fs::write(&progress_path, serde_json::to_vec(&corrupted).unwrap()).unwrap();
            let bad_summary = crate::ingestion_observability::campaign_summary_for_test(
                &root,
                "kr_incremental",
            );
            assert_eq!(bad_summary["availability"], "invalid", "{key}: {bad_summary}");
            assert_eq!(bad_summary["reason"], "inconsistent_checkpoint", "{key}");
            let bad_page = crate::ingestion_coordinates::test_expected_page_for_owner(
                &root,
                "kr_incremental",
            );
            assert_eq!(bad_page.unwrap_err(), "inconsistent_checkpoint", "{key}");
        }
        std::fs::write(&progress_path, valid_bytes).unwrap();
        let _ = std::fs::remove_dir_all(root);
    }
}

#[tokio::test]
async fn bt136_delayed_prior_day_fire_after_midnight_does_not_skip_trading_day() {
    let root_dir = temp_data_root("bt136-delayed-fire");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    write_master(&root, &["000001"]);
    let now = at("2026-09-04T15:10:00Z"); // Saturday 2026-09-05 00:10 KST
    assert_eq!(fire_of(now).to_string(), "2026-09-05");
    let fire = NaiveDate::from_ymd_opt(2026, 9, 4).unwrap();
    let periods = vec!["D".to_string(), "1m".to_string()];
    let mut executor = FixtureExecutor::default();
    let mut admitted = false;
    let progress = run_update_admitted(
        &root,
        vec!["krx".into()],
        periods,
        0,
        now,
        fixture_timing(),
        &mut executor,
        &mut admitted,
        Some(fire),
    )
    .await
    .unwrap();
    assert_eq!(progress.target_date, "2026-09-04");
    assert!(
        matches!(
            progress.boundary_plans["krx"].decisions.get("D"),
            Some(crate::candle_due::Decision::Due { .. })
        ),
        "{:?}",
        progress.boundary_plans["krx"].decisions.get("D")
    );
    assert!(progress.skipped_closed_days.is_empty());
    assert!(executor.calls.iter().any(|call| call.contains(":D:")), "{:?}", executor.calls);
    assert!(executor.calls.iter().any(|call| call.contains(":1m:")), "{:?}", executor.calls);
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn bt136_delayed_prior_day_fire_after_midnight_on_confirmed_closed_day_skips() {
    let root_dir = temp_data_root("bt136-delayed-closed");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    write_master(&root, &["000001"]);
    set_calendar_state(&root, "20260907", "confirmed_closed");
    let now = at("2026-09-07T15:10:00Z"); // Tuesday 2026-09-08 00:10 KST
    assert_eq!(fire_of(now).to_string(), "2026-09-08");
    let fire = NaiveDate::from_ymd_opt(2026, 9, 7).unwrap();
    let periods = vec!["D".to_string(), "1m".to_string()];
    let mut executor = FixtureExecutor::default();
    let mut admitted = false;
    let progress = run_update_admitted(
        &root,
        vec!["krx".into()],
        periods,
        0,
        now,
        fixture_timing(),
        &mut executor,
        &mut admitted,
        Some(fire),
    )
    .await
    .unwrap();
    assert_eq!(progress.target_date, "2026-09-07");
    assert!(
        matches!(
            progress.boundary_plans["krx"].decisions.get("D"),
            Some(crate::candle_due::Decision::NotExpected { .. })
        ),
        "{:?}",
        progress.boundary_plans["krx"].decisions.get("D")
    );
    assert!(executor.calls.is_empty(), "{:?}", executor.calls);
    assert_eq!(progress.stopped_because, "scheduled_confirmed_closed_day");
    assert_eq!(progress.skipped_closed_days.len(), 1);
    let skip = &progress.skipped_closed_days[0];
    assert_eq!(skip.venue, "krx");
    assert_eq!(skip.date, "2026-09-07");
    assert_eq!(skip.periods, ["D", "1m"]);
    assert_eq!(skip.reason, "scheduled_confirmed_closed_day");
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn bt136_wmy_still_run_and_skip_reason_is_exposed() {
    let root_dir = temp_data_root("bt136-wmy");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    write_master(&root, &["000001"]);
    set_calendar_state(&root, "20260907", "confirmed_closed");
    let now = at("2026-09-07T12:10:00Z");
    let fire = fire_of(now);
    let periods = vec![
        "D".to_string(),
        "W".to_string(),
        "M".to_string(),
        "Y".to_string(),
        "1m".to_string(),
    ];
    let mut executor = FixtureExecutor::default();
    let mut admitted = false;
    let progress = run_update_admitted(
        &root,
        vec!["krx".into()],
        periods.clone(),
        0,
        now,
        fixture_timing(),
        &mut executor,
        &mut admitted,
        Some(fire),
    )
    .await
    .unwrap();
    assert!(
        !executor.calls.is_empty()
            && executor
                .calls
                .iter()
                .all(|call| call.contains(":W:") || call.contains(":M:") || call.contains(":Y:")),
        "{:?}",
        executor.calls
    );
    assert!(executor.calls.iter().any(|call| call.contains(":W:")));
    assert!(executor.calls.iter().any(|call| call.contains(":M:")));
    assert!(executor.calls.iter().any(|call| call.contains(":Y:")));
    assert_eq!(executor.halt_prepares.load(Ordering::SeqCst), 0);
    assert!(!progress.skipped_closed_days.is_empty());
    assert_eq!(progress.skipped_closed_days[0].venue, "krx");
    assert_eq!(progress.skipped_closed_days[0].periods, ["D", "1m"]);
    assert!(!progress.daily_coverage.contains_key("krx:D"));
    assert!(scheduled_run_finished(admitted, Some(&progress), "krx", &periods));
    let status = status_json(&root).await;
    assert_eq!(status["skipped_closed_days"][0]["venue"], "krx");
    assert_eq!(
        status["skipped_closed_days"][0]["reason"],
        "scheduled_confirmed_closed_day"
    );
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn bt136_manual_resume_and_backfill_never_skip_confirmed_closed_day() {
    let date = closed_weekday();
    let now = at(&format!("{date}T12:10:00Z"));
    let fire = fire_of(now);
    let periods = vec!["D".to_string(), "1m".to_string()];

    // 1. Manual run (`scheduled_fire_date = None`) still executes.
    let root_dir = temp_data_root("bt136-manual");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    write_master(&root, &["000001"]);
    set_calendar_state(&root, "20260907", "confirmed_closed");
    let mut manual_exec = FixtureExecutor::default();
    let manual = run_update_with_executor(
        &root,
        vec!["krx".into()],
        periods.clone(),
        0,
        now,
        fixture_timing(),
        &mut manual_exec,
    )
    .await
    .unwrap();
    assert!(manual.skipped_closed_days.is_empty());
    assert!(manual_exec.calls.iter().any(|call| call.contains(":D:")));
    assert!(manual_exec.calls.iter().any(|call| call.contains(":1m:")));
    let _ = std::fs::remove_dir_all(root);

    // 2. A scheduled fire that resumes an interrupted campaign still executes.
    let root_dir = temp_data_root("bt136-resume");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    write_master(&root, &["000001"]);
    set_calendar_state(&root, "20260907", "confirmed_closed");
    let previous = UpdateProgress {
        campaign_id: "bt136-resumed-closed".into(),
        target_date: date.into(),
        venues: vec!["krx".into()],
        periods: periods.clone(),
        running: true,
        started_at: now.to_rfc3339(),
        updated_at: now.to_rfc3339(),
        ..Default::default()
    };
    save_update_progress(&root, &previous).unwrap();
    let mut resume_exec = FixtureExecutor::default();
    let mut admitted = false;
    let resumed = run_update_admitted(
        &root,
        vec!["krx".into()],
        periods.clone(),
        0,
        now,
        fixture_timing(),
        &mut resume_exec,
        &mut admitted,
        Some(fire),
    )
    .await
    .unwrap();
    assert_eq!(resumed.campaign_id, "bt136-resumed-closed");
    assert!(resumed.skipped_closed_days.is_empty());
    assert!(resume_exec.calls.iter().any(|call| call.contains(":D:")));
    assert!(resume_exec.calls.iter().any(|call| call.contains(":1m:")));
    let _ = std::fs::remove_dir_all(root);

    // 3. Backfill ignores the calendar and actually reaches the provider on D.
    let root_dir = temp_data_root("bt136-backfill");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    let _serial = crate::test_update_gate::kr().await;
    write_master(&root, &["000001"]);
    set_calendar_state(&root, "20260907", "confirmed_closed");
    use_real_writer_ledger(&root);
    crate::provider_bad_rows::tests::initialize(&root);
    let gateway = mock_kis(vec!["20260907".into()], Vec::new()).await;
    let state = fixture_engine_with_gateway(&root, None, &gateway.url);
    run_backfill(
        state.clone(),
        vec!["krx".into()],
        vec!["D".into()],
        0,
        false,
    )
    .await;
    assert!(
        !gateway.queries.lock().unwrap().is_empty(),
        "backfill must not be skipped by a confirmed closed day"
    );
    assert!(read_candles(&root, "krx", "D", "000001")
        .iter()
        .any(|c| {
            chrono::DateTime::from_timestamp(c.ts, 0)
                .is_some_and(|at| at.date_naive().to_string() == "2026-09-07")
        }));
    gateway.server.abort();
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn bt136_uncertain_calendar_verdicts_never_skip_scheduled_daily_minute() {
    // BoundaryWaitCalendar: missing or corrupt calendar.
    for (label, corrupt) in [("missing", false), ("corrupt", true)] {
        let root_dir = temp_data_root(&format!("bt136-wait-{label}"));
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        write_master(&root, &["000001"]);
        let calendar = Path::new(&root).join("shared/market-calendar/market-ledger.json");
        if corrupt {
            std::fs::write(&calendar, b"{not-json").unwrap();
        } else {
            std::fs::remove_file(&calendar).unwrap();
        }
        let now = at("2026-09-07T12:10:00Z");
        let fire = fire_of(now);
        let periods = vec!["D".to_string(), "1m".to_string()];
        let mut executor = FixtureExecutor::default();
        let mut admitted = false;
        let progress = run_update_admitted(
            &root,
            vec!["krx".into()],
            periods.clone(),
            0,
            now,
            fixture_timing(),
            &mut executor,
            &mut admitted,
            Some(fire),
        )
        .await
        .unwrap();
        assert!(
            matches!(
                progress.boundary_plans["krx"].decisions.get("D"),
                Some(crate::candle_due::Decision::BoundaryWaitCalendar { .. })
            ),
            "{label}: {:?}",
            progress.boundary_plans["krx"].decisions.get("D")
        );
        assert!(progress.skipped_closed_days.is_empty(), "{label}");
        assert!(executor.calls.iter().any(|call| call.contains(":D:")), "{label}");
        assert!(executor.calls.iter().any(|call| call.contains(":1m:")), "{label}");
        let _ = std::fs::remove_dir_all(root);
    }

    // Forming: open weekday before its settlement time.
    let root_dir = temp_data_root("bt136-forming");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    write_master(&root, &["000001"]);
    let now = at("2026-09-04T08:00:00Z"); // 17:00 KST, before the daily settle floor.
    let fire = fire_of(now);
    let periods = vec!["D".to_string(), "1m".to_string()];
    let mut executor = FixtureExecutor::default();
    let mut admitted = false;
    let progress = run_update_admitted(
        &root,
        vec!["krx".into()],
        periods.clone(),
        0,
        now,
        fixture_timing(),
        &mut executor,
        &mut admitted,
        Some(fire),
    )
    .await
    .unwrap();
    assert!(
        matches!(
            progress.boundary_plans["krx"].decisions.get("D"),
            Some(crate::candle_due::Decision::Forming { .. })
        ),
        "{:?}",
        progress.boundary_plans["krx"].decisions.get("D")
    );
    assert!(progress.skipped_closed_days.is_empty());
    assert!(executor.calls.iter().any(|call| call.contains(":D:")));
    assert!(executor.calls.iter().any(|call| call.contains(":1m:")));
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn bt136_venue_isolation_and_same_day_merge_skip_only_confirmed_closed_venue() {
    let now = at("2026-09-05T12:10:00Z");
    let fire = fire_of(now);
    let periods = vec!["D".to_string(), "1m".to_string()];
    let root_dir = temp_data_root("bt136-isolation");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    write_master(&root, &["000001"]);
    crate::candle_due::fixtures::write_ledgers_for_venues(&root, &["000001"], &["krx", "nxt"]);
    write_nxt_roster(&root, "20260905", &["000001"]);
    let mut executor = FixtureExecutor::default();
    let mut admitted = false;
    let progress = run_update_admitted(
        &root,
        vec!["krx".into(), "nxt".into()],
        periods.clone(),
        0,
        now,
        fixture_timing(),
        &mut executor,
        &mut admitted,
        Some(fire),
    )
    .await
    .unwrap();
    assert!(
        !executor.calls.is_empty()
            && executor.calls.iter().all(|call| call.starts_with("nxt:")),
        "{:?}",
        executor.calls
    );
    assert!(executor.calls.iter().any(|call| call.contains(":D:")));
    assert!(executor.calls.iter().any(|call| call.contains(":1m:")));
    assert_eq!(progress.skipped_closed_days.len(), 1);
    assert_eq!(progress.skipped_closed_days[0].venue, "krx");
    assert!(
        matches!(
            progress.boundary_plans["nxt"].decisions.get("D"),
            Some(crate::candle_due::Decision::BoundaryWaitCalendar { reason })
                if reason == "nxt_calendar_unready"
        ),
        "{:?}",
        progress.boundary_plans["nxt"].decisions.get("D")
    );
    let _ = std::fs::remove_dir_all(root);

    // Same-day merge: krx scheduled closed run adds no D/1m work; the later nxt
    // scheduled fire extends the campaign and still runs its D/1m (wait verdict).
    let root_dir = temp_data_root("bt136-merge");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    write_master(&root, &["000001"]);
    crate::candle_due::fixtures::write_ledgers_for_venues(&root, &["000001"], &["krx", "nxt"]);
    write_nxt_roster(&root, "20260905", &["000001"]);
    let periods = vec!["D".to_string(), "W".to_string()];
    let mut first_exec = ForkFixture::default();
    let mut admitted = false;
    let first = run_update_admitted(
        &root,
        vec!["krx".into()],
        periods.clone(),
        0,
        now,
        fixture_timing(),
        &mut first_exec,
        &mut admitted,
        Some(fire),
    )
    .await
    .unwrap();
    assert_eq!(first.skipped_closed_days[0].venue, "krx");
    let first_calls = first_exec.calls.lock().unwrap().clone();
    assert!(
        first_calls.iter().all(|call| call.ends_with(":W")),
        "first calls: {:?}, stopped={}, boundary={:?}",
        first_calls,
        first.stopped_because,
        first.boundary_plans
    );
    first_exec.calls.lock().unwrap().clear();
    let mut second_exec = ForkFixture::default();
    let mut admitted = false;
    let merged = run_update_admitted(
        &root,
        vec!["nxt".into()],
        periods.clone(),
        0,
        now + Duration::minutes(20),
        fixture_timing(),
        &mut second_exec,
        &mut admitted,
        Some(fire),
    )
    .await
    .unwrap();
    assert_eq!(merged.campaign_id, first.campaign_id);
    assert_eq!(merged.venues, ["krx", "nxt"]);
    let second_calls = second_exec.calls.lock().unwrap().clone();
    assert!(
        second_calls.iter().all(|call| call.starts_with("nxt:")),
        "{second_calls:?}"
    );
    assert!(
        second_calls.iter().any(|call| call.ends_with(":D")),
        "{second_calls:?}"
    );
    assert_eq!(merged.skipped_closed_days.len(), 1);
    assert_eq!(merged.skipped_closed_days[0].venue, "krx");
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn bt136_zero_task_closed_skip_merges_same_day_nxt_without_losing_skip() {
    let now = at("2026-09-05T12:10:00Z");
    let fire = fire_of(now);
    let periods = vec!["D".to_string(), "1m".to_string()];
    let root_dir = temp_data_root("bt136-zero-merge");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    write_master(&root, &["000001"]);
    crate::candle_due::fixtures::write_ledgers_for_venues(&root, &["000001"], &["krx", "nxt"]);
    write_nxt_roster(&root, "20260905", &["000001"]);
    let mut first_exec = FixtureExecutor::default();
    let mut admitted = false;
    let first = run_update_admitted(
        &root,
        vec!["krx".into()],
        periods.clone(),
        0,
        now,
        fixture_timing(),
        &mut first_exec,
        &mut admitted,
        Some(fire),
    )
    .await
    .unwrap();
    assert!(first_exec.calls.is_empty());
    assert_eq!(first.stopped_because, "scheduled_confirmed_closed_day");
    assert!(first.coordinate_checkpoint);
    assert!(first.frozen_work_ref.len() == 64);
    assert_eq!(first.denominator.as_ref().unwrap().coordinates_count, 0);
    assert_eq!(first.skipped_closed_days.len(), 1);
    assert_eq!(first.skipped_closed_days[0].venue, "krx");

    let mut second_exec = FixtureExecutor::default();
    let mut admitted = false;
    let merged = run_update_admitted(
        &root,
        vec!["nxt".into()],
        periods,
        0,
        now + Duration::minutes(20),
        fixture_timing(),
        &mut second_exec,
        &mut admitted,
        Some(fire),
    )
    .await
    .unwrap();
    assert_eq!(merged.campaign_id, first.campaign_id);
    assert_eq!(merged.venues, ["krx", "nxt"]);
    assert_eq!(merged.skipped_closed_days.len(), 1);
    assert_eq!(merged.skipped_closed_days[0].venue, "krx");
    assert!(
        !second_exec.calls.is_empty()
            && second_exec.calls.iter().all(|call| call.starts_with("nxt:")),
        "{:?}",
        second_exec.calls
    );
    assert!(second_exec.calls.iter().any(|call| call.contains(":D:")));
    assert!(second_exec.calls.iter().any(|call| call.contains(":1m:")));
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn bt136_zero_task_both_venues_closed_same_day_merge_settles_and_consumers_accept() {
    if std::env::var("BT136_NXT_FIXTURE").is_err() {
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "candle_store::update_checkpoint_tests::bt136_closed_day::bt136_zero_task_both_venues_closed_same_day_merge_settles_and_consumers_accept",
                "--nocapture",
            ])
            .env("BT136_NXT_FIXTURE", "1")
            .env("IMAGE_REVISION", "bt136-fixture")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        return;
    }
    let now = at("2026-09-05T12:10:00Z");
    let fire = fire_of(now);
    let periods = vec!["D".to_string(), "1m".to_string()];
    let root_dir = temp_data_root("bt136-both-closed-merge");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    write_master(&root, &["000001"]);
    crate::candle_due::fixtures::write_ledgers_for_venues(&root, &["000001"], &["krx", "nxt"]);
    write_nxt_roster(&root, "20260905", &["000001"]);
    let cutover = serde_json::json!({
        "watermark": "20260905",
        "verified_at": "2026-09-05T00:00:00Z",
        "walk_ids": ["fixture"],
        "schema_version": 3,
        "candle_slot_contract_sha256": crate::calendar_contract::Contract::load().unwrap().sha256,
        "reader_revisions": {"rust": "bt136-fixture", "go": "bt136-fixture"}
    });
    std::fs::write(
        Path::new(&root).join("shared/market-calendar/nxt-cutover.json"),
        serde_json::to_vec(&cutover).unwrap(),
    )
    .unwrap();

    let mut first_exec = ForkFixture::default();
    let mut admitted = false;
    let first = run_update_admitted(
        &root,
        vec!["krx".into()],
        periods.clone(),
        0,
        now,
        fixture_timing(),
        &mut first_exec,
        &mut admitted,
        Some(fire),
    )
    .await
    .unwrap();
    assert!(first_exec.calls.lock().unwrap().is_empty());
    assert_eq!(first.stopped_because, "scheduled_confirmed_closed_day");
    assert_eq!(first.skipped_closed_days.len(), 1);
    assert_eq!(first.skipped_closed_days[0].venue, "krx");

    let mut second_exec = ForkFixture::default();
    let mut admitted = false;
    let merged = run_update_admitted(
        &root,
        vec!["nxt".into()],
        periods,
        0,
        now + Duration::minutes(20),
        fixture_timing(),
        &mut second_exec,
        &mut admitted,
        Some(fire),
    )
    .await
    .unwrap();
    let second_calls = second_exec.calls.lock().unwrap().clone();
    assert!(
        second_calls.is_empty(),
        "calls={second_calls:?} stopped={} skipped={:?} boundary={:?} venues={:?} campaign={} first_campaign={}",
        merged.stopped_because,
        merged.skipped_closed_days,
        merged.boundary_plans,
        merged.venues,
        merged.campaign_id,
        first.campaign_id
    );
    assert_eq!(merged.campaign_id, first.campaign_id);
    assert_eq!(merged.venues, ["krx", "nxt"]);
    assert!(
        matches!(
            merged.boundary_plans["nxt"].decisions.get("D"),
            Some(crate::candle_due::Decision::NotExpected { .. })
        ),
        "{:?}",
        merged.boundary_plans["nxt"].decisions.get("D")
    );
    let skipped_venues: BTreeSet<&str> = merged
        .skipped_closed_days
        .iter()
        .map(|skip| skip.venue.as_str())
        .collect();
    assert_eq!(skipped_venues, BTreeSet::from(["krx", "nxt"]));
    assert_eq!(merged.stopped_because, "scheduled_confirmed_closed_day");
    assert!(!merged.retry_pending);
    assert!(merged.execution_settled);
    assert!(merged.coverage_complete);
    assert!(merged.coordinate_checkpoint);
    assert_eq!(merged.frozen_work_ref.len(), 64);
    assert_eq!(merged.denominator.as_ref().unwrap().coordinates_count, 0);

    let status = status_json(&root).await;
    let status_venues: BTreeSet<&str> = status["skipped_closed_days"]
        .as_array()
        .unwrap()
        .iter()
        .map(|skip| skip["venue"].as_str().unwrap())
        .collect();
    assert_eq!(status_venues, BTreeSet::from(["krx", "nxt"]));
    assert_eq!(status["stopped_because"], "scheduled_confirmed_closed_day");
    let summary =
        crate::ingestion_observability::campaign_summary_for_test(&root, "kr_incremental");
    assert_eq!(summary["availability"], "available", "{summary}");
    assert_eq!(summary["stopped_reason"], "scheduled_confirmed_closed_day");
    assert_eq!(summary["coverage_complete"], true);
    assert_eq!(summary["coverage_state"], "reported_complete");
    let page =
        crate::ingestion_coordinates::test_expected_page_for_owner(&root, "kr_incremental")
            .unwrap_or_else(|error| panic!("coordinates rejected: {error}"));
    assert_eq!(page["total"], 0);
    assert_eq!(page["returned_count"], 0);
    assert_eq!(page["rows"], serde_json::json!([]));
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn bt136_wrong_closed_calendar_recovers_prior_day_via_next_day_catch_up() {
    let wrong_day = "2026-09-07";
    let next_day = "2026-09-08";
    let root_dir = temp_data_root("bt136-catchup");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    write_master(&root, &["000001"]);
    use_real_writer_ledger(&root);
    crate::provider_bad_rows::tests::initialize(&root);
    let seed_ts = NaiveDate::from_ymd_opt(2026, 9, 4)
        .unwrap()
        .and_hms_opt(0, 0, 0)
        .unwrap()
        .and_utc()
        .timestamp();
    merge_write(
        &root,
        "krx",
        "D",
        "000001",
        &[Candle::new(seed_ts, 10., 11., 9., 10., 5.)],
    )
    .await
    .unwrap();
    merge_write(
        &root,
        "krx",
        "1m",
        "000001",
        &[Candle::new(seed_ts, 10., 11., 9., 10., 5.)],
    )
    .await
    .unwrap();
    set_calendar_state(&root, "20260907", "confirmed_closed");
    let gateway = mock_kis(
        vec!["20260907".into(), "20260908".into()],
        vec!["20260907".into(), "20260908".into()],
    )
    .await;
    let state = fixture_engine_with_gateway(&root, None, &gateway.url);
    let periods = vec!["D".to_string(), "1m".to_string()];

    // T is wrongly marked closed: the scheduled run skips with zero provider calls.
    let now = at("2026-09-07T12:10:00Z");
    let calls = Arc::new(AtomicUsize::new(0));
    let mut replay = KisReplay {
        state: &state,
        now,
        calls: calls.clone(),
    };
    let mut admitted = false;
    let wrong = run_update_admitted(
        &root,
        vec!["krx".into()],
        periods.clone(),
        0,
        now,
        fixture_timing(),
        &mut replay,
        &mut admitted,
        Some(fire_of(now)),
    )
    .await
    .unwrap();
    assert_eq!(wrong.stopped_because, "scheduled_confirmed_closed_day");
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    assert!(gateway.queries.lock().unwrap().is_empty());
    assert!(!wrong.daily_coverage.contains_key("krx:D"));

    // T+1 is a normal trading day: its scheduled catch-up fills both T and T+1.
    let next = at("2026-09-08T12:10:00Z");
    let calls = Arc::new(AtomicUsize::new(0));
    let mut replay = KisReplay {
        state: &state,
        now: next,
        calls: calls.clone(),
    };
    let mut admitted = false;
    let recovered = run_update_admitted(
        &root,
        vec!["krx".into()],
        periods.clone(),
        0,
        next,
        fixture_timing(),
        &mut replay,
        &mut admitted,
        Some(fire_of(next)),
    )
    .await
    .unwrap();
    assert!(
        calls.load(Ordering::SeqCst) > 0,
        "stopped={} scope={:?} skipped={:?} boundary={:?} target={} periods={:?}",
        recovered.stopped_because,
        recovered.scope_blocks,
        recovered.skipped_closed_days,
        recovered.boundary_plans,
        recovered.target_date,
        recovered.periods
    );
    assert!(recovered.skipped_closed_days.is_empty());
    assert_eq!(recovered.daily_coverage["krx:D"].date, next_day);
    let daily = read_candles(&root, "krx", "D", "000001");
    for day in [wrong_day, next_day] {
        let wanted = NaiveDate::parse_from_str(day, "%Y-%m-%d").unwrap();
        assert!(
            daily.iter().any(|c| {
                DateTime::from_timestamp(c.ts, 0)
                    .is_some_and(|at| at.date_naive() == wanted)
            }),
            "daily catch-up missing {day}: {daily:?}"
        );
    }
    let minute = read_candles(&root, "krx", "1m", "000001");
    let kst = crate::util::kst_offset();
    for day in [wrong_day, next_day] {
        let wanted = NaiveDate::parse_from_str(day, "%Y-%m-%d").unwrap();
        assert!(
            minute.iter().any(|c| {
                DateTime::from_timestamp(c.ts, 0)
                    .is_some_and(|at| at.with_timezone(&kst).date_naive() == wanted)
            }),
            "minute catch-up missing {day}: {minute:?}"
        );
    }
    gateway.server.abort();
    let _ = std::fs::remove_dir_all(root);
}
