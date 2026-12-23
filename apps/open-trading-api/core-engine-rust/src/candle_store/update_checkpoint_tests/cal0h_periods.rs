//! Offline CAL-0h campaign and transport regression fixtures.
use super::*;

// P5-i F1: successful calendar catch-up fixtures must start with a provably
// closed LS tail. Keep LS provenance; do not bypass the transition hold or
// weaken the existing isolation/alert/immutable-byte assertions.
async fn seed_closed_ls(
    root: &str, venue: &str, period: &str, code: &str, rows: &[Candle],
) -> Result<usize> {
    use chrono::Datelike;
    let last = DateTime::from_timestamp(rows.iter().map(|r| r.ts).max().unwrap(), 0)
        .unwrap().date_naive();
    let after = match period {
        "W" => last + Duration::days(7 - i64::from(last.weekday().num_days_from_monday())),
        "M" => last.with_day(1).unwrap().checked_add_months(chrono::Months::new(1)).unwrap(),
        "Y" => chrono::NaiveDate::from_ymd_opt(last.year() + 1, 1, 1).unwrap(),
        _ => last.succ_opt().unwrap(),
    };
    let raw = serde_json::to_string(rows).unwrap();
    crate::candle_provenance::scope(async {
        crate::candle_provenance::capture(crate::candle_ingestion::ProviderProof {
            provider: "ls".into(), endpoint_tr: "t8451".into(),
            request_hash: crate::candle_csv::sha(b"closed LS calendar fixture"),
            response_hash: crate::candle_csv::sha(raw.as_bytes()), raw_response: raw,
            response_at: after.and_hms_opt(9, 0, 0).unwrap().and_utc().to_rfc3339(),
            ..Default::default()
        });
        merge_write(root, venue, period, code, rows).await
    }).await
}


fn instant(raw: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(raw)
        .unwrap()
        .with_timezone(&Utc)
}

#[tokio::test]
async fn degate_kis_period_rows_are_stored_without_calendar_or_allowed_buckets() {
    let root_dir = temp_data_root("degate-period-values");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    write_master(&root, &["000001"]);
    use_real_writer_ledger(&root);
    std::fs::remove_file(Path::new(&root).join("shared/market-calendar/market-ledger.json")).unwrap();
    let supplied = Candle::new(instant("2025-01-03T00:00:00Z").timestamp(), 100., 125., 90., 112., 7.);
    let provider = provider(&root, vec![crate::candle_csv::Row::legacy(supplied)]).await;
    for period in ["W", "M", "Y"] {
        let timeframe = crate::candle_expectations::Timeframe::parse(period).unwrap();
        let (start, end) = timeframe.bounds(parse_target_date("20250103").unwrap()).unwrap();
        let task = UpdateTask {
            catch_up: Some(PeriodCompletion {
                calendar_start: None, start: start.to_string(), end: end.to_string(),
                allowed: BTreeSet::new(), missing: BTreeSet::from([timeframe.label(start)]),
            }),
            ..task(&format!("krx:000001:{period}"))
        };
        let mut progress = UpdateProgress { target_date: end.to_string(), ..Default::default() };
        progress.coordinates.insert(coordinate_id(&progress, &task), UpdateCoordinateState::default());
        kis_pages::collect(&provider.state, &task, &end.to_string(), now(), &mut progress, false).await.unwrap();
        assert_eq!(read_candles(&root, "krx", period, "000001"), vec![supplied]);
    }
    provider.server.abort();
    let _ = std::fs::remove_dir_all(root);
}

async fn run_period(
    root: &str,
    venues: &[&str],
    period: &str,
    replay: &mut Replay<'_>,
) -> UpdateProgress {
    run_update_with_executor(
        root,
        venues.iter().map(|v| v.to_string()).collect(),
        vec![period.into()],
        0,
        replay.now,
        fixture_timing(),
        replay,
    )
    .await
    .unwrap()
}

#[tokio::test]
async fn cal0h_requested_periods_run_before_and_after_settlement() {
    for (period, seed, close, at, end, next) in [
        (
            "W",
            "2026-09-04",
            "2026-09-11",
            "2026-09-11T11:10:30Z",
            "20260913",
            "2026-09-14",
        ),
        (
            "M",
            "2026-08-31",
            "2026-09-30",
            "2026-09-30T11:10:30Z",
            "20260930",
            "2026-10-01",
        ),
        (
            "Y",
            "2025-12-31",
            "2026-12-31",
            "2026-12-31T11:10:30Z",
            "20261231",
            "2027-01-04",
        ),
    ] {
        let root_dir = temp_data_root(&format!("cal0h-close-{period}"));
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        write_master(&root, &["000001"]);
        use_real_writer_ledger(&root);
        seed_closed_ls(&root, "krx", period, "000001", &[candle(seed)])
            .await
            .unwrap();
        let provider = provider(
            &root,
            [close, next]
                .into_iter()
                .map(|d| crate::candle_csv::Row::legacy(candle(d)))
                .collect(),
        )
        .await;
        let mut replay = Replay {
            state: &provider.state,
            now: instant(at) - Duration::minutes(1),
            parallel: true,
            interrupt_after_merge: None,
        };
        let pending = run_period(&root, &["krx"], period, &mut replay).await;
        assert_eq!((pending.total, pending.done, pending.errors), (1, 1, 0), "{period} before settlement");
        assert_eq!(provider.requests.lock().unwrap().len(), 1);
        replay.now = instant(at);
        let done = run_period(&root, &["krx"], period, &mut replay).await;
        assert_eq!(
            (done.total, done.done, done.errors),
            (1, 1, 0),
            "{period}: {}",
            serde_json::to_string(&done).unwrap()
        );
        assert!(done.coverage_complete);
        assert!(stored_buckets(&root, period).contains(&update_bucket_id(close, period)));
        assert!(!stored_buckets(&root, period).contains(&update_bucket_id(next, period)));
        let requests = provider.requests.lock().unwrap().clone();
        assert_eq!(requests.len(), 2);
        assert_eq!(requests[0]["to"], end);
        assert!(requests[0]
            .get("execution_window")
            .is_none_or(Value::is_null));
        // A repeated explicit request still reaches the provider.
        assert_eq!(
            run_period(&root, &["krx"], period, &mut replay).await.total,
            1
        );
        assert_eq!(provider.requests.lock().unwrap().len(), 3);
        assert!(crate::weekend_period_queue::WeekendPeriodQueue::open(&root)
            .unwrap()
            .snapshot()
            .is_empty());
        provider.server.abort();
        let _ = std::fs::remove_dir_all(root);
    }
}

#[tokio::test]
async fn cal0h_requested_period_ignores_holiday_confirmation() {
    let root_dir = temp_data_root("cal0h-holiday");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    write_master(&root, &["000001"]);
    use_real_writer_ledger(&root);
    seed_closed_ls(&root, "krx", "W", "000001", &[candle("2026-09-18")])
        .await
        .unwrap();
    for day in ["20260924", "20260925"] {
        set_calendar_state(&root, day, "rule_projected_closed");
    }
    let provider = provider(
        &root,
        vec![crate::candle_csv::Row::legacy(candle("2026-09-23"))],
    )
    .await;
    let mut replay = Replay {
        state: &provider.state,
        now: instant("2026-09-23T12:00:00Z"),
        parallel: false,
        interrupt_after_merge: None,
    };
    let wait = run_period(&root, &["krx"], "W", &mut replay).await;
    assert_eq!((wait.total, wait.done, wait.errors), (1, 1, 0));
    assert!(!wait.scope_blocks.contains_key("boundary:krx:W"));
    for day in ["20260924", "20260925"] {
        set_calendar_state(&root, day, "confirmed_closed");
    }
    replay.now += Duration::days(1);
    let done = run_period(&root, &["krx"], "W", &mut replay).await;
    assert_eq!((done.total, done.done), (1, 1));
    assert!(stored_buckets(&root, "W").contains("2026-W39"));
    assert_eq!(provider.requests.lock().unwrap().len(), 2);
    provider.server.abort();
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn cal0h_requested_range_uses_stored_floor_and_full_empty_history() {
    let root_dir = temp_data_root("cal0h-listing");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    write_master(&root, &["000001"]);
    let mut empty = vec![task("krx:000001:Y")];
    period_completion::plan(&root, &mut empty, now().date_naive(), now()).unwrap();
    assert_eq!(
        empty[0].catch_up.as_ref().unwrap().start,
        "1985-01-01"
    );
    use_real_writer_ledger(&root);
    seed_closed_ls(&root, "krx", "W", "000001", &[candle("2026-09-04")])
        .await
        .unwrap();
    let mut tasks = vec![task("krx:000001:W")];
    period_completion::plan(&root, &mut tasks, now().date_naive(), now()).unwrap();
    assert_eq!(
        tasks[0].catch_up.as_ref().unwrap().start,
        "2026-08-31"
    );
    // A historical request before the first stored bucket keeps a valid range.
    let mut earlier = vec![task("krx:000001:W")];
    period_completion::plan(&root, &mut earlier, NaiveDate::from_ymd_opt(2026, 8, 1).unwrap(), now()).unwrap();
    assert_eq!(earlier[0].catch_up.as_ref().unwrap().start, "2026-07-27");
    assert_eq!(earlier[0].catch_up.as_ref().unwrap().end, "2026-08-01");
    let provider = provider(&root, rows()).await;
    let mut replay = Replay {
        state: &provider.state,
        now: now(),
        parallel: false,
        interrupt_after_merge: None,
    };
    assert_eq!(
        run_period(&root, &["krx"], "W", &mut replay).await.errors,
        0
    );
    assert_eq!(provider.requests.lock().unwrap().len(), 1);
    assert_eq!(run_period(&root, &["krx"], "W", &mut replay).await.total, 1);
    assert_eq!(provider.requests.lock().unwrap().len(), 2);
    provider.server.abort();
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn cal0h_real_kis_period_keeps_request_end_without_expected_bucket_gate() {
    let root_dir = temp_data_root("cal0h-kis");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    write_master(&root, &["000001"]);
    use_real_writer_ledger(&root);
    let mut seed = candle("2026-09-04");
    seed.open = 10.0;
    seed.high = 11.0;
    seed.low = 9.0;
    seed.close = 10.0;
    // KIS must respect the existing LS adjusted-price proof, not a legacy
    // unattributed seed that the production provenance guard rightly rejects.
    let seed_provider = provider(&root, vec![crate::candle_csv::Row::legacy(seed)]).await;
    let seed_plan = PeriodCompletion {
        calendar_start: None,
        start: "2026-08-31".into(),
        end: "2026-09-06".into(),
        allowed: BTreeSet::from(["2026-W36".into()]),
        missing: BTreeSet::from(["2026-W36".into()]),
    };
    collect_kis_fixture_at(
        &seed_provider.state,
        "krx",
        "000001",
        "W",
        &seed_plan.end,
        false,
        None,
        now(),
        Some(&seed_plan),
    )
    .await
    .unwrap();
    seed_provider.server.abort();
    let mut tasks = vec![task("krx:000001:W")];
    period_completion::plan(&root, &mut tasks, now().date_naive(), now()).unwrap();
    let target = tasks[0].catch_up.as_ref().unwrap();
    let gateway = kis_gateway(vec![
        "20260911".into(),
        "20260925".into(),
        "20260928".into(),
    ])
    .await;
    let state = fixture_engine_with_gateway(&root, None, &gateway.url);
    let received = update_symbol_period_kis_at(
        &state,
        "krx",
        "000001",
        "W",
        &target.end,
        now(),
        Some(target),
    )
    .await
    .unwrap();
    assert!(matches!(received, UpdateProviderSuccess::Complete { rows: 4, .. }));
    assert!(stored_buckets(&root, "W").contains("2026-W40"));
    assert_eq!(gateway.queries.lock().unwrap()[0]["to"], "20261004");
    gateway.server.abort();
    // BT #147: the short verified range starts at 20260928; an empty response
    // for the requested range must remain incomplete (ls_no_data_without_proof:
    // empty period response), so this fixture supplies a row inside that range.
    let gateway = kis_gateway(vec![
        "20260928".into(),
    ])
    .await;
    let state = fixture_engine_with_gateway(&root, None, &gateway.url);
    update_symbol_period_kis_at(
        &state,
        "krx",
        "000001",
        "W",
        &target.end,
        now(),
        Some(target),
    )
    .await
    .unwrap();
    assert!(target.stored(&root, &tasks[0]));
    gateway.server.abort();
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn cal0h_venue_settlement_and_nxt_watermark_are_independent() {
    if std::env::var("CAL0H_NXT_FIXTURE").is_err() {
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "candle_store::update_checkpoint_tests::cal0h_periods::cal0h_venue_settlement_and_nxt_watermark_are_independent", "--nocapture"])
            .env("CAL0H_NXT_FIXTURE", "1").env("IMAGE_REVISION", "cal0h-fixture").output().unwrap();
        assert!(
            output.status.success(),
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        return;
    }
    let root_dir = temp_data_root("cal0h-nxt");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    write_master(&root, &["000001"]);
    write_nxt_roster(&root, "20260911", &["000001"]);
    crate::candle_due::fixtures::write_ledgers_for_venues(&root, &["000001"], &["krx", "nxt"]);
    let at = instant("2026-09-11T11:30:30Z");
    assert!(crate::candle_due::BoundaryPlan::completed_periods(
        &root,
        "NX",
        "nxt",
        "W",
        at.date_naive(),
        7,
        at
    )
    .is_empty());
    let cutover = serde_json::json!({"watermark":"20260913","verified_at":"2026-09-11T00:00:00Z",
        "walk_ids":["fixture"],"schema_version":3,
        "candle_slot_contract_sha256":crate::calendar_contract::Contract::load().unwrap().sha256,
        "reader_revisions":{"rust":"cal0h-fixture","go":"cal0h-fixture"}});
    std::fs::write(
        Path::new(&root).join("shared/market-calendar/nxt-cutover.json"),
        serde_json::to_vec(&cutover).unwrap(),
    )
    .unwrap();
    use_real_writer_ledger(&root);
    for venue in ["krx", "nxt"] {
        seed_closed_ls(&root, venue, "W", "000001", &[candle("2026-09-04")])
            .await
            .unwrap();
    }
    let provider = provider(
        &root,
        vec![crate::candle_csv::Row::legacy(candle("2026-09-11"))],
    )
    .await;
    let mut replay = Replay {
        state: &provider.state,
        now: instant("2026-09-11T11:10:30Z"),
        parallel: true,
        interrupt_after_merge: None,
    };
    let krx = run_period(&root, &["krx", "nxt"], "W", &mut replay).await;
    assert_eq!((krx.total, krx.done, krx.errors), (2, 2, 0));
    assert_eq!(provider.requests.lock().unwrap().iter().map(|q| q["venue"].as_str().unwrap().to_string()).collect::<BTreeSet<_>>(), BTreeSet::from(["J".into(), "NX".into()]));
    replay.now = at;
    let nxt = run_period(&root, &["krx", "nxt"], "W", &mut replay).await;
    assert_eq!((nxt.total, nxt.done, nxt.errors), (2, 2, 0));
    assert_eq!(provider.requests.lock().unwrap().len(), 4);
    assert!(read_candles(&root, "nxt", "W", "000001").contains(&candle("2026-09-11")));
    assert_eq!(
        run_period(&root, &["krx", "nxt"], "W", &mut replay)
            .await
            .total,
        2
    );
    provider.server.abort();
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn cal0h_corrupt_weekend_queue_cannot_stop_daily_minute_or_period_campaign() {
    let root_dir = temp_data_root("cal0h-corrupt-queue");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    setup(&root).await;
    std::fs::write(
        Path::new(&root).join("candle-store/_weekend-period-queue.json"),
        b"invalid",
    )
    .unwrap();
    let mut executor = FixtureExecutor::default();
    let p = run_update_with_executor(
        &root,
        vec!["krx".into()],
        vec!["D".into(), "1m".into(), "W".into()],
        0,
        now(),
        fixture_timing(),
        &mut executor,
    )
    .await
    .unwrap();
    assert_eq!((p.total, p.done, p.errors), (3, 3, 0));
    // D·1m priority lane: D and 1m run before W/M/Y in the same campaign.
    assert_eq!(
        executor.calls,
        ["krx:000001:D:kis", "krx:000001:1m:kis", "krx:000001:W:kis"]
    );
    assert_eq!(
        std::fs::read(Path::new(&root).join("candle-store/_weekend-period-queue.json")).unwrap(),
        b"invalid"
    );
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn cal0h_legacy_frozen_coordinate_also_bounds_its_provider_request() {
    let root_dir = temp_data_root("cal0h-legacy-plan");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    setup(&root).await;
    let provider = provider(&root, rows()).await;
    // Old manifests retain their bounded request; the mock returns only dates within it.
    collect_kis_fixture_at(
        &provider.state,
        "krx",
        "000001",
        "W",
        "2026-09-28",
        true,
        None,
        now(),
        None,
    )
    .await
    .unwrap();
    assert!(stored_buckets(&root, "W").contains("2026-W39"));
    assert!(stored_buckets(&root, "W").contains("2026-W40"));
    assert_eq!(provider.requests.lock().unwrap().len(), 1);
    assert_eq!(provider.requests.lock().unwrap()[0]["to"], "20261004");
    assert!(crate::weekend_period_queue::WeekendPeriodQueue::open(&root)
        .unwrap()
        .snapshot()
        .is_empty());
    provider.server.abort();
    let _ = std::fs::remove_dir_all(root);
}

fn now() -> DateTime<Utc> {
    DateTime::parse_from_rfc3339("2026-09-28T12:00:00Z")
        .unwrap()
        .with_timezone(&Utc)
}
fn candle(date: &str) -> Candle {
    Candle::new(
        parse_target_date(date)
            .unwrap()
            .and_hms_opt(0, 0, 0)
            .unwrap()
            .and_utc()
            .timestamp(),
        100.0,
        101.0,
        99.0,
        100.0,
        10.0,
    )
}
fn rows() -> Vec<crate::candle_csv::Row> {
    [
        "2026-08-28",
        "2026-09-04",
        "2026-09-11",
        "2026-09-18",
        "2026-09-25",
        "2026-09-28",
    ]
    .into_iter()
    .map(|d| crate::candle_csv::Row::legacy(candle(d)))
    .collect()
}
async fn setup(root: &str) {
    write_master(root, &["000001"]);
    let path = Path::new(root).join("shared/market-calendar/market-ledger.json");
    let mut ledger: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    ledger["entries"]
        .as_array_mut()
        .unwrap()
        .retain(|e| e["date"].as_str().unwrap() >= "20260801");
    std::fs::write(path, serde_json::to_vec(&ledger).unwrap()).unwrap();
    set_calendar_state(root, "20260929", "rule_projected_open");
    use_real_writer_ledger(root);
    seed_closed_ls(root, "krx", "D", "000001", &[candle("2026-09-04")])
        .await
        .unwrap();
    let seed: Vec<_> = [
        "2026-08-07",
        "2026-08-14",
        "2026-08-21",
        "2026-08-28",
        "2026-09-04",
    ]
    .into_iter()
    .map(candle)
    .collect();
    seed_closed_ls(root, "krx", "W", "000001", &seed)
        .await
        .unwrap();
}

#[derive(Clone)]
struct Replay<'a> {
    state: &'a EngineState,
    now: DateTime<Utc>,
    parallel: bool,
    interrupt_after_merge: Option<std::sync::Arc<tokio::sync::Barrier>>,
}
impl UpdateExecutor for Replay<'_> {
    fn fork(&self) -> Option<Self> {
        self.parallel.then(|| self.clone())
    }
    fn fixture_keys(&self) -> usize {
        2
    }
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
            let outcome = update_symbol_period_kis_at(
                self.state,
                &task.venue,
                &task.code,
                &task.period,
                target,
                self.now,
                task.catch_up.as_ref(),
            )
            .await
            .map_err(|e| classify_attempt_error(provider, e))?;
            if let Some(after_merge) = &self.interrupt_after_merge {
                after_merge.wait().await;
                std::future::pending::<()>().await;
            }
            Ok(outcome)
        })
    }
    fn execute_kis<'a>(
        &'a mut self,
        task: &'a UpdateTask,
        target: &'a str,
        progress: &'a mut UpdateProgress,
    ) -> Pin<
        Box<
            dyn Future<Output = std::result::Result<UpdateProviderSuccess, UpdateAttemptError>>
                + Send
                + 'a,
        >,
    > {
        Box::pin(async move {
            let outcome = kis_pages::collect(self.state, task, target, self.now, progress, true)
                .await
                .map_err(|e| classify_attempt_error(UpdateProvider::Kis, e))?;
            if let Some(after_merge) = &self.interrupt_after_merge {
                after_merge.wait().await;
                std::future::pending::<()>().await;
            }
            Ok(outcome)
        })
    }
}
async fn run_replay(root: &str, replay: &mut Replay<'_>) -> UpdateProgress {
    run_update_with_executor(
        root,
        vec!["krx".into()],
        vec!["W".into(), "M".into()],
        0,
        replay.now,
        fixture_timing(),
        replay,
    )
    .await
    .unwrap()
}

fn frozen(root: &str, p: &UpdateProgress) -> Vec<UpdateTask> {
    crate::candle_due::thaw_work(root, &p.frozen_work_ref).unwrap()
}
fn stored_buckets(root: &str, period: &str) -> BTreeSet<String> {
    read_candles(root, "krx", period, "000001")
        .iter()
        .map(|c| {
            update_bucket_id(
                &DateTime::from_timestamp(c.ts, 0)
                    .unwrap()
                    .date_naive()
                    .to_string(),
                period,
            )
        })
        .collect()
}

#[tokio::test]
async fn cal0h_weekday_three_missing_weeks_and_month_are_stored() {
    let root_dir = temp_data_root("cal0h-weekday");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    setup(&root).await;
    let provider = provider(&root, rows()).await;
    let mut replay = Replay {
        state: &provider.state,
        now: now(),
        parallel: false,
        interrupt_after_merge: None,
    };
    let p = run_replay(&root, &mut replay).await;
    assert_eq!((p.total, p.done, p.errors), (2, 2, 0));
    assert_eq!(provider.requests.lock().unwrap().len(), 12);
    assert!(stored_buckets(&root, "W").is_superset(&BTreeSet::from([
        "2026-W37".into(),
        "2026-W38".into(),
        "2026-W39".into()
    ])));
    assert_eq!(
        stored_buckets(&root, "M"),
        BTreeSet::from(["2026-08".into(), "2026-09".into()])
    );
    assert!(stored_buckets(&root, "W").contains("2026-W40"));
    assert!(!p.scope_blocks.contains_key("boundary:krx:W"));
    assert!(!p.scope_blocks.contains_key("boundary:krx:M"));
    provider.server.abort();
    let _ = std::fs::remove_dir_all(root);
}

pub(super) fn seed_past_stored(root: &str, codes: &[&str], now: DateTime<Utc>) {
    for period in ["W", "M", "Y"] {
        let rows: String = crate::candle_due::BoundaryPlan::completed_periods(
            root,
            "J",
            "krx",
            period,
            now.with_timezone(&crate::util::kst_offset()).date_naive(),
            update_window_days(period, None).0,
            now,
        )
        .iter()
        .filter(|p| p.label != update_bucket_id(&now.date_naive().to_string(), period))
        .map(|p| crate::candle_csv::Row::legacy(candle(&p.last_trading_date.to_string())).encode())
        .collect();
        for code in codes {
            let path = csv_path(root, "krx", period, code);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, &rows).unwrap();
        }
    }
}

#[tokio::test]
async fn cal0h_calendar_hole_and_absent_week_do_not_reject_received_period_rows() {
    let root_dir = temp_data_root("cal0h-hole");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    setup(&root).await;
    set_calendar_state(&root, "20260916", "unverified");
    let mut supplied = rows();
    supplied.retain(|r| r.candle.ts != candle("2026-09-11").ts);
    let provider = provider(&root, supplied).await;
    let mut replay = Replay {
        state: &provider.state,
        now: now(),
        parallel: false,
        interrupt_after_merge: None,
    };
    let p = run_replay(&root, &mut replay).await;
    let tasks = frozen(&root, &p);
    let w = tasks.iter().find(|t| t.period == "W").unwrap();
    assert!(!w.catch_up.as_ref().unwrap().allowed.contains("2026-W38"));
    assert!(stored_buckets(&root, "W").contains("2026-W38"));
    assert!(stored_buckets(&root, "W").contains("2026-W39"));
    assert!(stored_target_row(&root, w, task_target_date(&p, w)));
    assert!(p.coverage_complete);
    assert!(!stored_buckets(&root, "W").contains("2026-W37"));
    let coordinate = &p.coordinates[&coordinate_id(&p, w)];
    assert!(!coordinate.was_isolated);
    assert_eq!(coordinate.ls_attempts, 0);
    assert_eq!(coordinate.kis_attempts, 1);
    assert!(matches!(
        coordinate.coverage_state,
        UpdateCoverageState::CompleteLs | UpdateCoverageState::CompleteKis
    ));
    assert_eq!(provider.requests.lock().unwrap().len(), 12); // Full empty-series history is traversed too.
    provider.server.abort();
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn cal0h_parallel_restart_recovers_committed_buckets_and_frozen_denominator() {
    let root_dir = temp_data_root("cal0h-restart");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    setup(&root).await;
    let provider = provider(&root, rows()).await;
    let after_merge = std::sync::Arc::new(tokio::sync::Barrier::new(3));
    let mut replay = Replay {
        state: &provider.state,
        now: now(),
        parallel: true,
        interrupt_after_merge: Some(after_merge.clone()),
    };
    {
        let running = run_replay(&root, &mut replay);
        tokio::pin!(running);
        // Interrupt only after BOTH period workers have completed all pages/merges.
        // The deadline guards a hung fixture; it does not choose the crash point.
        tokio::select! {
            _ = &mut running => panic!("replay returned before the after-merge interruption"),
            reached = tokio::time::timeout(
                std::time::Duration::from_secs(60), after_merge.wait()
            ) => { reached.expect("both period workers must reach the after-merge barrier"); }
        }
    }
    let before = current_update_progress(&root);
    assert!(before.running);
    let tasks = frozen(&root, &before);
    assert!(tasks
        .iter()
        .all(|t| stored_target_row(&root, t, task_target_date(&before, t))));
    let requests = provider.requests.lock().unwrap().len();
    assert_eq!(requests, 12);
    // No replanning on restart even when calendar authority changes across midnight.
    set_calendar_state(&root, "20260911", "unverified");
    replay.now = now() + Duration::days(1);
    replay.interrupt_after_merge = None;
    let after = run_replay(&root, &mut replay).await;
    assert_eq!(after.target_date, before.target_date);
    assert_eq!(after.frozen_work_ref, before.frozen_work_ref);
    assert_eq!(
        after.denominator.as_ref().unwrap().coordinates_hash,
        before.denominator.as_ref().unwrap().coordinates_hash
    );
    assert_eq!((after.total, after.done), (2, 2));
    assert!(after.execution_settled);
    assert!(after
        .coordinates
        .values()
        .all(|c| c.execution_state == UpdateExecutionState::Settled));
    assert_eq!(provider.requests.lock().unwrap().len(), requests); // WAL recovery, no duplicate fetch.
    provider.server.abort();
    let _ = std::fs::remove_dir_all(root);
}

// Regression cases promoted from the Opus CAL-0h review reproductions.
#[tokio::test]
async fn requested_period_with_missing_calendar_and_absent_week_keeps_received_values() {
    let root_dir = temp_data_root("requested-period-no-calendar");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    setup(&root).await;
    std::fs::remove_file(Path::new(&root).join("shared/market-calendar/market-ledger.json")).unwrap();
    let mut supplied = rows();
    supplied.retain(|r| r.candle.ts != candle("2026-09-11").ts);
    let provider = provider(&root, supplied).await;
    let mut replay = Replay { state: &provider.state, now: now(), parallel: false, interrupt_after_merge: None };
    let p = run_period(&root, &["krx"], "W", &mut replay).await;
    assert_eq!((p.total, p.done, p.errors), (1, 1, 0));
    assert!(p.coverage_complete && p.execution_settled && !p.retry_pending);
    assert_eq!(p.unresolved_count, 0);
    let saved = read_candles(&root, "krx", "W", "000001");
    assert!(saved.contains(&candle("2026-09-28")));
    assert!(saved.contains(&candle("2026-09-25")));
    assert!(!saved.iter().any(|c| c.ts == candle("2026-09-11").ts));
    let tasks = frozen(&root, &p);
    let range = tasks[0].catch_up.as_ref().unwrap();
    assert_eq!((&range.start, &range.end), (&"2026-08-03".to_string(), &"2026-09-28".to_string()));
    let json = serde_json::to_value(range).unwrap();
    assert!(json.get("calendar_start").is_none());
    assert_eq!(json["missing"], serde_json::json!([]));
    assert!(p.period_exhausted.is_empty());
    *provider.last_date.lock().unwrap() = "19800101".into();
    let empty = run_period(&root, &["krx"], "W", &mut replay).await;
    assert!(!empty.coverage_complete);
    assert_eq!((empty.errors, empty.unresolved_count), (1, 1));
    assert_eq!(read_candles(&root, "krx", "W", "000001"), saved);
    provider.server.abort();
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn cal0h_legacy_coordinate_fetches_requested_range_again() {
    let root_dir = temp_data_root("rvh-legacy");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    setup(&root).await;
    let provider = provider(&root, rows()).await;
    let mut replay = Replay {
        state: &provider.state,
        now: now(),
        parallel: false,
        interrupt_after_merge: None,
    };
    run_replay(&root, &mut replay).await;
    let before = provider.requests.lock().unwrap().len();
    let result = collect_kis_fixture_at(
        &provider.state,
        "krx",
        "000001",
        "W",
        "2026-09-28",
        true,
        None,
        now(),
        None,
    )
    .await;
    assert_eq!(result.unwrap(), 9);
    assert_eq!(provider.requests.lock().unwrap().len(), before + 1);
    provider.server.abort();
    let _ = std::fs::remove_dir_all(root);
}

fn split_rows() -> Vec<crate::candle_csv::Row> {
    rows()
        .into_iter()
        .map(|mut row| {
            row.candle.open /= 2.0;
            row.candle.high /= 2.0;
            row.candle.low /= 2.0;
            row.candle.close /= 2.0;
            row
        })
        .collect()
}

fn assert_scale_hold(root: &str, p: &UpdateProgress, before: &[u8]) {
    assert!(!p.coverage_complete);
    let state = p.coordinates.values().find(|c| c.timeframe == "W").unwrap();
    assert!(state.was_isolated);
    assert_eq!(state.ls_attempts, 0);
    assert_eq!(state.last_error_class, "basis_mismatch");
    assert!(state
        .last_error
        .contains("LS 마지막 기간 봉 확정 미확인 — 한투 재적재(U10) 시 정리"));
    assert!(p.alerts.values().any(|a| a.error_class == "basis_mismatch"));
    assert_eq!(
        std::fs::read(csv_path(root, "krx", "W", "000001")).unwrap(),
        before,
        "mixed adjusted and unadjusted history must never be stored"
    );
}

#[tokio::test]
async fn cal0h_fix1_split_adjusted_history_is_rebased() {
    // Automatic LS rebase is retired: the replacement contract is a durable hold.
    let root_dir = temp_data_root("f1-split-hold");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    setup(&root).await;
    let before = std::fs::read(csv_path(&root, "krx", "W", "000001")).unwrap();
    let provider = provider(&root, split_rows()).await;
    let mut replay = Replay {
        state: &provider.state,
        now: now(),
        parallel: false,
        interrupt_after_merge: None,
    };
    let p = run_period(&root, &["krx"], "W", &mut replay).await;
    assert_scale_hold(&root, &p, &before);
    assert_scale_hold(&root, &current_update_progress(&root), &before);
    assert_eq!(provider.requests.lock().unwrap().len(), 1); // Retry uses the pending page.
    provider.server.abort();
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn cal0h_fix1_period_rebase_keeps_manual_and_partial_history_guards() {
    let root_dir = temp_data_root("f1-manual-partial-hold");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    setup(&root).await;
    let before = std::fs::read(csv_path(&root, "krx", "W", "000001")).unwrap();
    // Partial response includes one conflicting overlap and one new closed week.
    let provider = provider(
        &root,
        split_rows()
            .into_iter()
            .filter(|r| [candle("2026-09-04").ts, candle("2026-09-25").ts].contains(&r.candle.ts))
            .collect(),
    )
    .await;
    let error = update_symbol_period_kis_at(
        &provider.state,
        "krx",
        "000001",
        "W",
        "2026-09-28",
        now(),
        None,
    )
    .await
    .unwrap_err();
    assert!(error
        .to_string()
        .contains("LS 마지막 기간 봉 확정 미확인 — 한투 재적재(U10) 시 정리"));
    assert_eq!(
        std::fs::read(csv_path(&root, "krx", "W", "000001")).unwrap(),
        before
    );
    let task = task("krx:000001:W");
    let mut progress = UpdateProgress {
        target_date: "2026-09-28".into(),
        ..Default::default()
    };
    progress.coordinates.insert(
        coordinate_id(&progress, &task),
        UpdateCoordinateState {
            kis_pages: Some(kis_pages::Journal::new("W", "20260901", "20260928").unwrap()),
            ..Default::default()
        },
    );
    let error = kis_pages::collect(
        &provider.state,
        &task,
        "2026-09-28",
        now(),
        &mut progress,
        false,
    )
    .await
    .unwrap_err();
    assert!(error
        .to_string()
        .contains("LS 마지막 기간 봉 확정 미확인 — 한투 재적재(U10) 시 정리"));
    let disk = current_update_progress(&root);
    assert!(disk.failures[&task.key]
        .last_error
        .contains("LS 마지막 기간 봉 확정 미확인 — 한투 재적재(U10) 시 정리"));
    assert!(disk
        .alerts
        .values()
        .any(|a| a.error_class == "basis_mismatch"));
    assert_eq!(
        std::fs::read(csv_path(&root, "krx", "W", "000001")).unwrap(),
        before
    );
    retired_ls_sends_zero("W").await;
    provider.server.abort();
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn cal0h_fix2_rebase_preserves_history_before_calendar_coverage() {
    let root_dir = temp_data_root("f1-deep-history-hold");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    setup(&root).await;
    seed_closed_ls(&root, "krx", "W", "000001", &[candle("2025-12-26")])
        .await
        .unwrap();
    let before = std::fs::read(csv_path(&root, "krx", "W", "000001")).unwrap();
    let provider = provider(&root, split_rows()).await;
    let mut replay = Replay {
        state: &provider.state,
        now: now(),
        parallel: true,
        interrupt_after_merge: None,
    };
    let p = run_period(&root, &["krx"], "W", &mut replay).await;
    assert_scale_hold(&root, &p, &before);
    assert_eq!(
        read_candles(&root, "krx", "W", "000001")[0],
        candle("2025-12-26")
    );
    provider.server.abort();
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn cal0h_failed_rebase_preserves_values_across_requested_ranges() {
    let root_dir = temp_data_root("f1-exhausted-hold");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    setup(&root).await;
    let before = std::fs::read(csv_path(&root, "krx", "W", "000001")).unwrap();
    let provider = provider(&root, split_rows()).await;
    let mut replay = Replay {
        state: &provider.state,
        now: now(),
        parallel: false,
        interrupt_after_merge: None,
    };
    let first = run_period(&root, &["krx"], "W", &mut replay).await;
    assert_scale_hold(&root, &first, &before);
    assert_eq!(
        first.period_exhausted["krx:000001:W"].error_class,
        "basis_mismatch"
    );
    replay.now += Duration::days(1);
    let next = run_period(&root, &["krx"], "W", &mut replay).await;
    assert_eq!(next.total, 1);
    assert_scale_hold(&root, &next, &before);
    assert_eq!(
        provider.requests.lock().unwrap().len(),
        1,
        "carried basis_mismatch hold settles without another KIS request"
    );
    set_calendar_state(&root, "20260929", "confirmed_open");
    replay.now = instant("2026-10-02T12:00:00Z");
    let reopened = run_period(&root, &["krx"], "W", &mut replay).await;
    assert_eq!(reopened.total, 1);
    assert_scale_hold(&root, &reopened, &before);
    assert_eq!(provider.requests.lock().unwrap().len(), 1);
    provider.server.abort();
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn p5b_f1_backfill_keeps_received_daily_and_period_values_before_settlement() {
    let root_dir = temp_data_root("f1-backfill-closed");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    setup(&root).await;
    let provider = provider(&root, rows()).await;
    let at = instant("2026-09-28T01:00:00Z"); // 10:00 KST
    for period in ["D", "W"] {
        let task = task(&format!("krx:000001:{period}"));
        let mut p = UpdateProgress {
            target_date: "2026-09-28".into(),
            ..Default::default()
        };
        p.coordinates.insert(
            coordinate_id(&p, &task),
            UpdateCoordinateState {
                kis_pages: Some(kis_pages::Journal::new(period, "20260901", "20260928").unwrap()),
                ..Default::default()
            },
        );
        // Exact backfill collection mode, including its pre-created journal.
        kis_pages::collect(&provider.state, &task, "2026-09-28", at, &mut p, false)
            .await
            .unwrap();
        let stored = read_candles(&root, "krx", period, "000001");
        assert!(stored.iter().any(|c| c.ts == candle("2026-09-25").ts));
        assert!(stored.contains(&candle("2026-09-28")));
    }
    // A later normal observation remains an upsert of the same daily row.
    update_symbol_period_kis_at(
        &provider.state,
        "krx",
        "000001",
        "D",
        "2026-09-28",
        now(),
        None,
    )
    .await
    .unwrap();
    assert!(read_candles(&root, "krx", "D", "000001")
        .iter()
        .any(|c| c.ts == candle("2026-09-28").ts));
    provider.server.abort();
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn u28b_empty_period_uses_requested_floor_independent_of_listing_window() {
    let root_dir = temp_data_root("u28b-empty");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    write_master(&root, &["000001"]);
    use_real_writer_ledger(&root);
    seed_closed_ls(&root, "krx", "D", "000001", &[candle("2025-01-02")]).await.unwrap();
    // B1-r2: production N1 listings carry a recent reconciliation window,
    // unlike the WAL-only fixture. It must not truncate fresh W history.
    let us_catalog = Path::new(&root).join("shared/catalog/us/symbols.json");
    std::fs::create_dir_all(us_catalog.parent().unwrap()).unwrap();
    std::fs::write(us_catalog, "[]").unwrap();
    let calendar = crate::data_integrity_ledger::load_market_calendar(&root).unwrap();
    crate::data_integrity_ledger::reconcile_recent_series(
        &root, &calendar, &[], now(),
        crate::data_integrity_ledger::ReconcileLimits {
            max_series: 100, max_bytes: 10_000_000, max_entries: 100_000, max_wall_seconds: 60,
        },
    ).unwrap();
    let listing = _owner.try_read_view().unwrap().listing("kr").unwrap();
    let entry = listing.entries().iter()
        .find(|e| e.venue == "krx" && e.symbol == "000001" && e.timeframe == "D").unwrap();
    assert_eq!(entry.eligibility.eligibility_start_date, "20260829");
    let mut tasks = vec![task("krx:000001:W")];
    period_completion::plan(&root, &mut tasks, now().date_naive(), now()).unwrap();
    let plan = tasks[0].catch_up.as_ref().unwrap();
    assert_eq!(plan.allowed, plan.missing);
    assert!(plan.allowed.is_empty() && plan.missing.is_empty());
    assert_eq!(plan.start, "1984-12-31");
    assert_eq!(plan.end, "2026-09-28");

    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn u28b_pending_period_replay_preserves_forming_bucket_without_resend() {
    use super::super::kis_pages::{self, Journal};
    let root_dir = temp_data_root("u28b-pending");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    crate::provider_bad_rows::tests::initialize(&root);
    write_master(&root, &["000001"]);
    use_real_writer_ledger(&root);
    let mut task = task("krx:000001:W");
    task.catch_up = Some(PeriodCompletion {
        calendar_start: None, start: "2026-09-21".into(), end: "2026-09-27".into(),
        allowed: BTreeSet::from(["2026-W39".into()]), missing: BTreeSet::from(["2026-W39".into()]),
    });
    let gateway = kis_gateway(vec!["20260921".into(), "20260928".into()]).await;
    let state = fixture_engine_with_gateway(&root, None, &gateway.url);
    // A pending old request can include the still-forming next week.
    let mut journal = Journal::new("W", "20260923", "20260928").unwrap();
    journal.pending = Some(kis_pages::fetch(&state, &task, &journal.cursor, None).await.unwrap());
    journal.calls = 1;
    let mut p = UpdateProgress { campaign_id: "u28b".into(), target_date: "2026-09-27".into(), ..Default::default() };
    let id = coordinate_id(&p, &task);
    p.coordinates.insert(id.clone(), UpdateCoordinateState { kis_pages: Some(journal), kis_physical_calls: 1, ..Default::default() });
    save_update_progress(&root, &p).unwrap();
    gateway.server.abort();
    let before_commit = p.clone();
    p = parallel_update::load(&root).unwrap();
    kis_pages::collect(&state, &task, "2026-09-27", now(), &mut p, true).await.unwrap();
    assert_eq!(read_candles(&root, "krx", "W", "000001").iter().map(|c| c.ts).collect::<Vec<_>>(), [candle("2026-09-21").ts, candle("2026-09-28").ts]);
    save_update_progress(&root, &before_commit).unwrap();
    p = parallel_update::load(&root).unwrap();
    kis_pages::collect(&state, &task, "2026-09-27", now(), &mut p, true).await.unwrap();
    assert_eq!(gateway.queries.lock().unwrap().len(), 1);
    assert_eq!(p.coordinates[&id].kis_physical_calls, 1);
    assert_eq!(read_candles(&root, "krx", "W", "000001").len(), 2);
    std::fs::remove_dir_all(root).unwrap();
}

// Opus B1: replay the backfill's actual 1985 journal, including pages older
// than the incremental window. The three original KIS labels must be stored.
#[tokio::test]
async fn u28b_f1_backfill_1985_stores_older_requested_buckets() {
    use super::super::kis_pages::{self, Journal};
    let root_dir = temp_data_root("u28b-f1-backfill");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    crate::provider_bad_rows::tests::initialize(&root);
    write_master(&root, &["000001"]);
    use_real_writer_ledger(&root);
    seed_closed_ls(&root, "krx", "D", "000001", &[candle("2025-01-02")]).await.unwrap();
    let task = task("krx:000001:W");
    let gateway = kis_gateway(vec!["20250106".into(), "20250113".into(), "20260921".into()]).await;
    let state = fixture_engine_with_gateway(&root, None, &gateway.url);
    let mut p = UpdateProgress { target_date: "2026-09-27".into(), ..Default::default() };
    let id = coordinate_id(&p, &task);
    p.coordinates.insert(id.clone(), UpdateCoordinateState {
        kis_pages: Some(Journal::new("W", "19850101", "20260927").unwrap()), ..Default::default() });
    kis_pages::collect(&state, &task, "2026-09-27", now(), &mut p, false).await.unwrap();
    let stored: Vec<_> = read_candles(&root, "krx", "W", "000001").iter()
        .map(|c| DateTime::from_timestamp(c.ts, 0).unwrap().date_naive().to_string()).collect();
    let queries = gateway.queries.lock().unwrap().clone();
    eprintln!("B1 requests={} stored={stored:?}", queries.len());
    // W window_units=665 (~95 weeks) turns the 42-year walk into 23 pages.
    assert_eq!(queries.len(), 23);
    assert_eq!(p.coordinates[&id].kis_physical_calls, 23);
    assert!(queries.iter().any(|q| q["from"].as_str() <= "20250106" && q["to"].as_str() >= "20250106"));
    assert_eq!(stored, ["2025-01-06", "2025-01-13", "2026-09-21"]);
    // Once populated, the observed first bucket remains the floor.
    let mut tasks = vec![task];
    period_completion::plan(&root, &mut tasks, now().date_naive(), now()).unwrap();
    assert_eq!(tasks[0].catch_up.as_ref().unwrap().start, "2025-01-06");
    gateway.server.abort();
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn u28b_f1_m5_partial_pending_is_rejected_before_replay() {
    use super::super::kis_pages::{self, Journal};
    let root_dir = temp_data_root("u28b-f1-m5");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    write_master(&root, &["000001"]);
    use_real_writer_ledger(&root);
    let mut task = task("krx:000001:W");
    task.catch_up = Some(PeriodCompletion {
        calendar_start: None, start: "2026-09-21".into(), end: "2026-09-27".into(),
        allowed: BTreeSet::from(["2026-W39".into()]), missing: BTreeSet::from(["2026-W39".into()]),
    });
    let gateway = kis_gateway(vec!["20260921".into()]).await;
    let state = fixture_engine_with_gateway(&root, None, &gateway.url);
    let mut journal = Journal::new("W", "20260921", "20260927").unwrap();
    journal.pending = Some(kis_pages::fetch(&state, &task, &journal.cursor, None).await.unwrap());
    // A pre-U28 pending response has a partial bucket cursor even though the
    // top-level cursor is aligned. It must never reach parsing/merge on resume.
    journal.pending.as_mut().unwrap().page.cursor_before.inner_end -= 86400;
    journal.calls = 1;
    let mut p = UpdateProgress { target_date: "2026-09-27".into(), ..Default::default() };
    let id = coordinate_id(&p, &task);
    p.coordinates.insert(id.clone(), UpdateCoordinateState {
        kis_pages: Some(journal), kis_physical_calls: 1, ..Default::default() });
    save_update_progress(&root, &p).unwrap();
    p = parallel_update::load(&root).unwrap();
    gateway.server.abort();
    let error = kis_pages::collect(&state, &task, "2026-09-27", now(), &mut p, true).await.err().unwrap();
    assert!(error.to_string().contains("partial KIS period cursor requires from-scratch restart"), "{error:#}");
    assert!(read_candles(&root, "krx", "W", "000001").is_empty());
    assert_eq!(gateway.queries.lock().unwrap().len(), 1);
    assert_eq!(p.coordinates[&id].kis_physical_calls, 1);
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn u28b_f1_m6_unified_collects_requested_forming_period_rows() {
    use super::super::kis_pages::{self, Journal};
    let root_dir = temp_data_root("u28b-f1-m6");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    write_master(&root, &["000001"]);
    use_real_writer_ledger(&root);
    seed_closed_ls(&root, "krx", "D", "000001", &[candle("2025-01-02")]).await.unwrap();
    let task = task("unified:000001:W");
    let gateway = kis_gateway(vec!["20241230".into()]).await;
    let state = fixture_engine_with_gateway(&root, None, &gateway.url);
    let mut p = UpdateProgress { target_date: "2025-01-02".into(), ..Default::default() };
    let id = coordinate_id(&p, &task);
    p.coordinates.insert(id.clone(), UpdateCoordinateState {
        kis_pages: Some(Journal::new("W", "20250101", "20250102").unwrap()), ..Default::default() });
    crate::provider_bad_rows::tests::initialize(&root);
    kis_pages::collect(&state, &task, "2025-01-02", instant("2025-01-02T00:00:00Z"), &mut p, false).await.unwrap();
    assert_eq!(gateway.queries.lock().unwrap().len(), 1);
    assert_eq!(p.coordinates[&id].kis_physical_calls, 1);
    let rows = read_candles(&root, "unified", "W", "000001");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0], Candle { ts:candle("2024-12-30").ts, open:10.0, high:11.0, low:9.0, close:10.0, volume:5.0 });
    gateway.server.abort();
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn k2_u30_weekly_response_survives_calendar_gap_and_missing_period() {
    use crate::candle_ingestion::{Checkpoint, FetchOutcome, IngestionKey, IngestionRequest, RequestState};
    let root_dir = temp_data_root("k2-u30-weekly");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    write_master(&root, &["005930"]);
    let calendar = |start: &str, end: &str| {
        let entries: Vec<_> = crate::candle_expectations::tests::period_calendar(start, end)
            .0.into_values().collect();
        std::fs::write(Path::new(&root).join("shared/market-calendar/market-ledger.json"),
            serde_json::to_vec(&serde_json::json!({"schema_version":2,
                "generated_at":"2026-10-16T00:00:00Z", "entries":entries})).unwrap()).unwrap();
    };
    // U30 raw history started 19850104, but calendar coverage excluded old
    // buckets. Synthetic prices; preserve that observed provider date/weekly label.
    calendar("19850107", "19850113");
    let gateway = kis_gateway(vec!["19850104".into(), "19850111".into()]).await;
    let state = fixture_engine_with_gateway(&root, None, &gateway.url);
    let request = IngestionRequest {
        request_id: "k2-u30-weekly".into(),
        key: IngestionKey { asset: "equity_kr".into(), market: "krx".into(), symbol: "005930".into(), timeframe: "W".into(),
                       physical_id: None,
                       identity_map_revision: None,},
        source: "kis".into(), request_source: "consumer_store_miss".into(), seed_depth_days: 30,
        required_start_ts: Some(candle("1984-12-31").ts), required_end_ts: Some(candle("1985-01-07").ts),
        resolver: None, state: RequestState::Running, attempt: 1, progress_percent: 0,
        checkpoint: Checkpoint::default(), error: None, restarted_from: None,
        created_at: "2026-10-16T00:00:00Z".into(), updated_at: "2026-10-16T00:00:00Z".into(),
    };
    let first = super::super::kis_pages::fetch_queue(&state, &request).await.unwrap();
    let FetchOutcome::Complete { rows, .. } = first else { panic!("expected archived history") };
    assert_eq!(rows.rows.iter().map(|c| c.ts).collect::<Vec<_>>(),
        [candle("1985-01-04").ts, candle("1985-01-11").ts]);
    assert!(Path::new(&root).join("candle-ingestion/provider-raw").is_dir());

    // Calendar coverage and an absent expected week do not discard returned rows.
    let mut recent = request.clone();
    recent.required_start_ts = Some(candle("2026-09-14").ts);
    recent.required_end_ts = Some(candle("2026-09-21").ts);
    let recent_gateway = kis_gateway(vec!["20260918".into(), "20260925".into()]).await;
    let recent_state = fixture_engine_with_gateway(&root, None, &recent_gateway.url);
    let FetchOutcome::Complete { rows, .. } = super::super::kis_pages::fetch_queue(&recent_state, &recent).await.unwrap() else { panic!("expected returned rows") };
    assert_eq!(rows.rows.iter().map(|c| c.ts).collect::<Vec<_>>(), [candle("2026-09-18").ts, candle("2026-09-25").ts]);
    assert_eq!(recent.checkpoint, request.checkpoint);
    calendar("20260914", "20260927");
    let missing = kis_gateway(vec!["20260925".into()]).await;
    let missing_state = fixture_engine_with_gateway(&root, None, &missing.url);
    let FetchOutcome::Complete { rows, .. } = super::super::kis_pages::fetch_queue(&missing_state, &recent).await.unwrap() else { panic!("expected partial provider rows") };
    assert_eq!(rows.rows.iter().map(|c| c.ts).collect::<Vec<_>>(), [candle("2026-09-25").ts]);
    gateway.server.abort();
    missing.server.abort();
    recent_gateway.server.abort();
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn u28b_f1_m7_queue_preserves_supplied_period_buckets() {
    use crate::candle_ingestion::{Checkpoint, FetchOutcome, IngestionKey, IngestionRequest, RequestState};
    use chrono::Datelike;
    let root_dir = temp_data_root("u28b-f1-m7");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    write_master(&root, &["000001"]);
    let today = Utc::now().with_timezone(&crate::util::kst_offset()).date_naive();
    let monday = today - Duration::days(i64::from(today.weekday().num_days_from_monday()));
    let closed = monday - Duration::days(7);
    let unclosed = monday + Duration::days(7);
    let end = unclosed + Duration::days(6);
    let entries: Vec<_> = crate::candle_expectations::tests::period_calendar(
        &closed.format("%Y%m%d").to_string(), &end.format("%Y%m%d").to_string()).0.into_values().collect();
    std::fs::write(Path::new(&root).join("shared/market-calendar/market-ledger.json"),
        serde_json::to_vec(&serde_json::json!({"schema_version":2,"generated_at":Utc::now().to_rfc3339(),"entries":entries})).unwrap()).unwrap();
    // The intervening current week may already be closed on Friday evening.
    // Supply it too so this fixture tests formation, not a missing closed week.
    let gateway = kis_gateway(vec![closed.format("%Y%m%d").to_string(),
        monday.format("%Y%m%d").to_string(), unclosed.format("%Y%m%d").to_string()]).await;
    let state = fixture_engine_with_gateway(&root, None, &gateway.url);
    let request = IngestionRequest {
        request_id: "u28b-f1-m7".into(),
        key: IngestionKey { asset: "equity_kr".into(), market: "krx".into(), symbol: "000001".into(), timeframe: "W".into(),
                       physical_id: None,
                       identity_map_revision: None,},
        source: "kis".into(), request_source: "consumer_store_miss".into(), seed_depth_days: 30,
        required_start_ts: Some(candle(&closed.to_string()).ts), required_end_ts: Some(candle(&end.to_string()).ts),
        resolver: None, state: RequestState::Running, attempt: 1, progress_percent: 0,
        checkpoint: Checkpoint::default(), error: None, restarted_from: None,
        created_at: Utc::now().to_rfc3339(), updated_at: Utc::now().to_rfc3339(),
    };
    let result = super::super::kis_pages::fetch_queue(&state, &request).await.unwrap();
    let FetchOutcome::Complete { rows, .. } = result else { panic!("expected completed page") };
    let expected = vec![closed, monday, unclosed].iter().map(|d| candle(&d.to_string()).ts).collect::<Vec<_>>();
    assert_eq!(rows.rows.iter().map(|c| c.ts).collect::<Vec<_>>(), expected);
    assert_eq!(gateway.queries.lock().unwrap().len(), 1);
    gateway.server.abort();
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn u28d_first_partial_kis_save_keeps_entire_floor_until_range_finished() {
    let root_dir = temp_data_root("u28d-floor");
    let canonical = root_dir.join("core");
    let root = canonical.to_str().unwrap().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    write_master(&root, &["000001"]);
    use_real_writer_ledger(&root);
    seed_closed_ls(&root, "krx", "D", "000001", &[candle("2025-01-02")]).await.unwrap();
    let coordinate = "candle-store/krx/W/000001.csv";
    super::super::period_reset::reset(&root, "floor", &[coordinate.into()]).unwrap();
    let mut tasks = vec![task("krx:000001:W")];
    period_completion::plan(&root, &mut tasks, now().date_naive(), now()).unwrap();
    let initial = tasks[0].catch_up.as_ref().unwrap().clone();
    // Real attributed first-page commit, then interruption before the range ends.
    let rows = crate::candle_provenance::attribute_with(&root, coordinate,
        &[candle("2026-09-07")], "W", vec![crate::candle_ingestion::ProviderProof {
            provider: "kis".into(), endpoint_tr: "FHKST03010100".into(), request_hash: crate::candle_csv::sha(b"partial"),
            raw_response: "{}".into(), response_hash: crate::candle_csv::sha(b"{}"),
            response_at: "2026-09-14T00:00:00Z".into(), ..Default::default()
        }]).unwrap();
    crate::candle_wal::merge(&_owner.try_legacy_write().unwrap(), &root, &Path::new(&root).join(coordinate), rows, "W", crate::candle_wal::MergeMode::Upsert).unwrap();
    crate::candle_wal::recover_all(&root).unwrap();
    let mut resumed = vec![task("krx:000001:W")];
    period_completion::plan(&root, &mut resumed, now().date_naive(), now()).unwrap();
    assert_eq!(resumed[0].catch_up.as_ref().unwrap().start, initial.start);
    assert_eq!(resumed[0].catch_up.as_ref().unwrap().allowed, initial.allowed);
    assert!(super::super::period_reset::receiving(&root, coordinate).unwrap());

}

#[tokio::test]
async fn u30_archived_weekly_depth_preserves_raw_buckets_and_terminal_price_guard() {
    use crate::candle_ingestion::{Checkpoint, IngestionKey, IngestionRequest, RequestState};
    let root_dir = temp_data_root("u30-archived-depth");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    write_master(&root, &["005930"]);
    use_real_writer_ledger(&root);
    // Frozen date distribution from the 42 retained response hashes (10/16).
    // Prices/volumes below are SYNTHETIC, not a validation of live weekly prices.
    let shifted = concat!(
        "19850104 19850528 19860104 19860311 19860506 19880524 19880607 19880816 19880927 19881004 ",
        "19890104 19890208 19890718 19891004 19891010 19891226 19900103 19901005 19910103 19910924 ",
        "19920103 19920206 19930302 19930406 19940607 19940816 19940922 19941004 19950103 19950202 ",
        "19950502 19950718 19951226 19960103 19960221 19970103 19970506 19970918 19980103 19981007 ",
        "19990218 19990302 19990406 20000104 20000502 20000718 20000914 20001226 20010102 20011004 ",
        "20020102 20020214 20020702 20030506 20040302 20040406 20040930 20050607 20050816 20050920 ",
        "20051004 20060131 20060502 20060718 20061226 20070102 20070220 20070927 20080102 20080506 ",
        "20080513 20080916 20090128 20100216 20100302 20110607 20110816 20110914 20111004 20120125 ",
        "20120529 20121002 20130102 20130212 20140507 20140911 20150526 20150930 20160211 20160607 ",
        "20160816 20161004 20170131 20170502 20171010 20171226 20180102 20180508 20180927 20190102 ",
        "20190207 20190507 20200128 20200818 20210302 20210817 20210923 20211005 20211012 20220203 ",
        "20220607 20220816 20220913 20221004 20221011 20230125 20230502 20230530 20231004 20231010 ",
        "20231226 20240102 20240213 20240507 20240919 20250131 20250304 20250507 20251010 20260219 ",
        "20260303 20260526 20260818 20261006 ",
    );
    let shifted: BTreeMap<_, _> = shifted.split_whitespace().map(|label| {
        let date = NaiveDate::parse_from_str(label, "%Y%m%d").unwrap();
        (crate::candle_ingestion_fetch::index_bucket_start("W", date), label.to_string())
    }).collect();
    let mut date = NaiveDate::from_ymd_opt(1984, 12, 31).unwrap();
    let last = NaiveDate::from_ymd_opt(2026, 10, 5).unwrap();
    let mut dates = Vec::new();
    while date <= last {
        if !["1986-12-29", "1987-12-28", "2017-10-02"].contains(&date.to_string().as_str()) {
            dates.push(shifted.get(&date).cloned().unwrap_or_else(|| date.format("%Y%m%d").to_string()));
        }
        date += Duration::days(7);
    }
    dates.extend(["20030102", "20040102", "20090102"].map(str::to_string));
    dates.sort();
    assert_eq!(dates.len(), 2180);
    let expected: BTreeMap<_, _> = dates.iter().map(|d| {
        let date = NaiveDate::parse_from_str(d, "%Y%m%d").unwrap();
        (crate::candle_ingestion_fetch::index_bucket_start("W", date), d.clone())
    }).collect();
    assert_eq!(expected.len(), 2177);
    // The original backup's 2,176 buckets are these except the last supplied week.
    let original: BTreeSet<_> = expected.keys().copied().filter(|d| *d != last).collect();
    assert_eq!(original.len(), 2176);
    let entries: Vec<_> = crate::candle_expectations::tests::period_calendar("20260914", "20261012")
        .0.into_values().collect();
    std::fs::write(Path::new(&root).join("shared/market-calendar/market-ledger.json"),
        serde_json::to_vec(&serde_json::json!({"schema_version":2,"generated_at":"2026-11-02T00:00:00Z","entries":entries})).unwrap()).unwrap();
    let supplied = dates.clone();
    let app = axum::Router::new().route("/internal/candle-ingestion/domestic-equity/:symbol",
        axum::routing::get(move |axum::extract::Query(q): axum::extract::Query<BTreeMap<String, String>>| {
            let dates = supplied.clone();
            async move {
                let rows: Vec<_> = dates.iter().rev().filter(|d| **d >= q["from"] && **d <= q["to"])
                    .map(|d| {
                        let price = 100 + d.parse::<u32>().unwrap() % 23;
                        serde_json::json!({"stck_bsop_date":d,"stck_oprc":price.to_string(),
                            "stck_hgpr":(price+1).to_string(),"stck_lwpr":(price-1).to_string(),
                            "stck_clpr":price.to_string(),"acml_vol":d.parse::<u32>().unwrap().to_string()})
                    }).collect();
                let raw = serde_json::json!({"rt_cd":"0","output2":rows}).to_string();
                axum::Json(serde_json::json!({"raw_response":raw,
                    "response_sha256":crate::candle_csv::sha(raw.as_bytes()),"request":q}))
            }
        }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let state = fixture_engine_with_gateway(&root, None, &url);
    let mut request = IngestionRequest {
        request_id:"u30-depth".into(),
        key:IngestionKey { asset:"equity_kr".into(),market:"krx".into(),symbol:"005930".into(),timeframe:"W".into(),
               physical_id: None,
               identity_map_revision: None,},
        source:"kis:primary".into(),request_source:"user_registration".into(),seed_depth_days:30,
        required_start_ts:Some(candle("1984-12-31").ts),required_end_ts:Some(candle("2026-10-05").ts),
        resolver:None,state:RequestState::Running,attempt:0,progress_percent:0,checkpoint:Checkpoint::default(),
        error:None,restarted_from:None,created_at:Utc::now().to_rfc3339(),updated_at:Utc::now().to_rfc3339(),
    };
    crate::collection_targets::test_admit(Path::new(&root), &["005930"], &[]);
    let (id, _) = state.candle_ingestion.register_required(request.key.clone(), "user_registration",
        request.required_start_ts, request.required_end_ts).unwrap();
    state.candle_ingestion.start(&crate::candle_ingestion::ControlScope {
        request_id:Some(id.clone()), ..Default::default()
    }).unwrap();
    loop {
        request = state.candle_ingestion.dispatch_next().unwrap().unwrap();
        let outcome = crate::candle_ingestion::ingest_one(&state, &request).await.unwrap();
        assert!(outcome.terminal_error.is_none());
        let count = outcome.checkpoint.rows_written;
        let complete = outcome.complete;
        state.candle_ingestion.checkpoint(&id, outcome.checkpoint, if complete {100} else {0}, complete).unwrap();
        if complete { assert_eq!(count, 2177); break; }
        assert_eq!(count, 0, "partial pages must not publish a partial canonical history");
        assert!(request.attempt < 100);
    }
    assert_eq!(request.attempt, 23);
    assert_eq!(state.candle_ingestion.snapshot()[0].state, RequestState::Completed);
    assert!(!Path::new(&root).join("candle-ingestion/staging").join(format!("{id}.csv")).exists());
    let mut raw_dates = BTreeSet::new();
    let mut raw_count = 0;
    for entry in std::fs::read_dir(Path::new(&root).join("candle-ingestion/provider-raw")).unwrap() {
        let path = entry.unwrap().path();
        let bytes = std::fs::read(&path).unwrap();
        assert_eq!(path.file_stem().unwrap().to_str().unwrap(), crate::candle_csv::sha(&bytes));
        let raw: Value = serde_json::from_slice(&bytes).unwrap();
        raw_dates.extend(raw["output2"].as_array().unwrap().iter().map(|r| r["stck_bsop_date"].as_str().unwrap().to_string()));
        raw_count += 1;
    }
    assert_eq!(raw_count, 23);
    assert_eq!(raw_dates, dates.into_iter().collect());
    let path = csv_path(&root, "krx", "W", "005930");
    let rows = crate::candle_csv::read(&path).unwrap();
    let coordinate = crate::candle_wal::coordinate(&root, &path).unwrap();
    crate::candle_provenance::verify(&root, &coordinate, &rows).unwrap();
    let stored = read_candles(&root, "krx", "W", "005930");
    assert_eq!(stored.len(), 2177);
    for row in &rows {
        let date = DateTime::from_timestamp(row.candle.ts, 0).unwrap().date_naive();
        let bucket = crate::candle_ingestion_fetch::index_bucket_start("W", date);
        let label = &expected[&bucket];
        assert_eq!(date.format("%Y%m%d").to_string(), *label);
        assert_eq!(row.source, "kis");
        assert_eq!(row.candle.close, f64::from(100 + label.parse::<u32>().unwrap() % 23));
        assert_eq!(row.candle.volume, f64::from(label.parse::<u32>().unwrap()));
    }
    let stored_buckets: BTreeSet<_> = stored.iter().map(|c|
        crate::candle_ingestion_fetch::index_bucket_start("W", DateTime::from_timestamp(c.ts, 0).unwrap().date_naive())).collect();
    assert_eq!(stored_buckets, expected.keys().copied().collect());
    assert!(original.is_subset(&stored_buckets));
    assert!(stored.iter().any(|c| c.ts == candle("2025-12-29").ts));
    // Re-observing a DIFFERENT price for a protected canonical week still fails.
    let before = std::fs::read(&path).unwrap();
    let conflict = kis_gateway(vec!["20030102".into()]).await;
    let conflict_state = fixture_engine_with_gateway(&root, None, &conflict.url);
    request.checkpoint = Checkpoint::default();
    request.required_start_ts = Some(candle("2002-12-30").ts);
    request.required_end_ts = request.required_start_ts;
    request.request_id = "u30-conflict".into();
    let error = crate::candle_ingestion::ingest_one(&conflict_state, &request).await.unwrap_err();
    assert!(error.to_string().contains("basis_mismatch"), "{error:#}");
    assert_eq!(std::fs::read(&path).unwrap(), before);
    server.abort();
    conflict.server.abort();
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn bt147_daily_wm_refresh_starts_at_last_stored_bucket_and_stores_target() {
    let root_dir = temp_data_root("bt147-wm-bound");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    write_master(&root, &["000001"]);
    use_real_writer_ledger(&root);
    seed_closed_ls(&root, "krx", "W", "000001", &[
        candle("2025-01-03"),
        candle("2025-06-06"),
        candle("2026-07-03"),
        candle("2026-08-28"),
    ]).await.unwrap();
    seed_closed_ls(&root, "krx", "M", "000001", &[
        candle("2024-01-31"),
        candle("2024-06-28"),
        candle("2025-12-31"),
        candle("2026-07-31"),
    ]).await.unwrap();
    let rows = [
        "2024-01-31", "2024-06-28", "2025-01-03", "2025-06-06", "2025-12-31",
        "2026-07-03", "2026-07-31", "2026-08-28", "2026-09-04", "2026-10-02",
    ].into_iter().map(|d| crate::candle_csv::Row::legacy(candle(d))).collect();
    let mock = provider(&root, rows).await;
    // First daily update has no full-range proof: it walks the stored range to target.
    let mut replay = Replay {
        state: &mock.state,
        now: fixture_now(),
        parallel: false,
        interrupt_after_merge: None,
    };
    let p = run_replay(&root, &mut replay).await;
    assert_eq!((p.total, p.done, p.errors), (2, 2, 0));
    let requests = mock.requests.lock().unwrap().clone();
    let w: Vec<_> = requests.iter().filter(|r| r["period"] == "W").collect();
    let m: Vec<_> = requests.iter().filter(|r| r["period"] == "M").collect();
    assert_eq!(w.iter().map(|r| r["from"].as_str().unwrap()).min(), Some("20241230"), "{w:?}");
    assert_eq!(m[0]["from"], "20240101", "{m:?}");
    assert!(period_completion::verified(&root, "candle-store/krx/W/000001.csv", "W"));
    assert!(period_completion::verified(&root, "candle-store/krx/M/000001.csv", "M"));
    assert!(stored_buckets(&root, "W").contains(&update_bucket_id("2026-09-04", "W")));
    assert!(stored_buckets(&root, "M").contains(&update_bucket_id("2026-09-04", "M")));
    // After the RangeComplete proof, later daily updates only walk last stored bucket..target.
    mock.requests.lock().unwrap().clear();
    let second = DateTime::parse_from_rfc3339("2026-10-02T12:10:00Z").unwrap().with_timezone(&Utc);
    let mut replay = Replay {
        state: &mock.state,
        now: second,
        parallel: false,
        interrupt_after_merge: None,
    };
    let p = run_replay(&root, &mut replay).await;
    assert_eq!((p.total, p.done, p.errors), (2, 2, 0));
    let requests = mock.requests.lock().unwrap().clone();
    let w: Vec<_> = requests.iter().filter(|r| r["period"] == "W").collect();
    let m: Vec<_> = requests.iter().filter(|r| r["period"] == "M").collect();
    assert!((1..=2).contains(&w.len()), "W calls: {w:?}");
    assert!((1..=2).contains(&m.len()), "M calls: {m:?}");
    assert_eq!(w[0]["from"], "20260810");
    assert_eq!(w[0]["to"], "20261004");
    assert_eq!(m[0]["from"], "20260601");
    assert_eq!(m[0]["to"], "20261031");
    assert!(stored_buckets(&root, "W").contains(&update_bucket_id("2026-10-02", "W")));
    assert!(stored_buckets(&root, "M").contains(&update_bucket_id("2026-10-02", "M")));
    mock.server.abort();
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn bt147_empty_and_receiving_periods_keep_the_full_floor_walk() {
    for receiving in [false, true] {
        let root_dir = temp_data_root(if receiving { "bt147-receiving" } else { "bt147-empty" });
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        setup(&root).await;
        let coordinate = "candle-store/krx/M/000001.csv";
        if receiving {
            seed_closed_ls(&root, "krx", "M", "000001", &[candle("2026-07-31")]).await.unwrap();
            super::super::period_reset::reset(&root, "bt147-receiving", &[coordinate.into()]).unwrap();
            assert!(super::super::period_reset::receiving(&root, coordinate).unwrap());
            let rows = crate::candle_provenance::attribute_with(&root, coordinate,
                &[candle("2026-07-31")], "M", vec![crate::candle_ingestion::ProviderProof {
                    provider: "kis".into(), endpoint_tr: "FHKST03010100".into(),
                    request_hash: crate::candle_csv::sha(b"bt147-partial"),
                    raw_response: "{}".into(), response_hash: crate::candle_csv::sha(b"{}"),
                    response_at: "2026-08-01T00:00:00Z".into(), ..Default::default()
                }]).unwrap();
            crate::candle_wal::merge(&_owner.try_legacy_write().unwrap(), &root,
                &Path::new(&root).join(coordinate), rows, "M",
                crate::candle_wal::MergeMode::Upsert).unwrap();
            crate::candle_wal::recover_all(&root).unwrap();
        }
        let rows = ["2026-07-31", "2026-09-04"].into_iter()
            .map(|d| crate::candle_csv::Row::legacy(candle(d))).collect();
        let mock = provider(&root, rows).await;
        let mut replay = Replay {
            state: &mock.state,
            now: fixture_now(),
            parallel: false,
            interrupt_after_merge: None,
        };
        let p = run_period(&root, &["krx"], "M", &mut replay).await;
        assert_eq!((p.total, p.done, p.errors), (1, 1, 0), "receiving={receiving}");
        let requests = mock.requests.lock().unwrap().clone();
        assert!(requests.len() >= 10, "full M windows: {requests:?}");
        assert_eq!(requests.last().unwrap()["from"], "19850101");
        assert_eq!(requests[0]["to"], "20260930");
        assert!(stored_buckets(&root, "M").contains(&update_bucket_id("2026-09-04", "M")));
        assert!(period_completion::verified(&root, coordinate, "M"));
        if receiving {
            assert!(!super::super::period_reset::receiving(&root, coordinate).unwrap());
        }
        mock.server.abort();
        let _ = std::fs::remove_dir_all(root);
    }
}

#[tokio::test]
async fn bt147_minute_daily_refresh_includes_last_stored_day() {
    let root_dir = temp_data_root("bt147-minute-bound");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    crate::collection_targets::test_admit(&root, &["000001"], &[]);
    write_master(&root, &["000001"]);
    use_real_writer_ledger(&root);
    let last = DateTime::parse_from_rfc3339("2026-09-03T09:05:00+09:00").unwrap().timestamp();
    let coordinate = "candle-store/krx/1m/000001.csv";
    let rows = crate::candle_provenance::attribute_with(&root, coordinate,
        &[Candle::new(last, 100., 101., 99., 100., 10.)], "1m",
        vec![crate::candle_ingestion::ProviderProof {
            provider: "kis".into(), endpoint_tr: "FHKST03010230".into(),
            request_hash: crate::candle_csv::sha(b"bt147-partial-minute"),
            raw_response: "{}".into(), response_hash: crate::candle_csv::sha(b"{}"),
            response_at: "2026-09-03T07:00:00Z".into(), ..Default::default()
        }]).unwrap();
    crate::candle_wal::merge(&_owner.try_legacy_write().unwrap(), &root,
        &Path::new(&root).join(coordinate), rows, "1m",
        crate::candle_wal::MergeMode::Upsert).unwrap();
    let mock = provider(&root, Vec::new()).await;
    *mock.minute_dates.lock().unwrap() = vec!["20260903".into(), "20260904".into()];
    let mut replay = Replay {
        state: &mock.state,
        now: fixture_now(),
        parallel: false,
        interrupt_after_merge: None,
    };
    let p = run_period(&root, &["krx"], "1m", &mut replay).await;
    assert_eq!((p.total, p.done, p.errors), (1, 1, 0));
    let requests = mock.requests.lock().unwrap().clone();
    assert!(!requests.is_empty());
    assert!(requests.iter().all(|r| r["period"] == "1m"));
    assert!(requests.iter().all(|r| r["from"].as_str().unwrap() >= "20260903"), "{requests:?}");
    let froms: BTreeSet<_> = requests.iter().map(|r| r["from"].as_str().unwrap()).collect();
    assert!(froms.contains("20260903"), "partial last stored day must be requested again: {requests:?}");
    assert_eq!(requests.iter().map(|r| r["from"].as_str().unwrap()).min(), Some("20260903"));
    let stored = read_candles(&root, "krx", "1m", "000001");
    let day = |c: &Candle| DateTime::from_timestamp(c.ts, 0).unwrap()
        .with_timezone(&crate::util::kst_offset()).format("%Y%m%d").to_string();
    assert!(stored.iter().any(|c| c.ts == last));
    assert!(stored.iter().filter(|c| day(c) == "20260903").count() > 1, "partial 09-03 day must be filled");
    assert!(stored.iter().any(|c| day(c) == "20260904"));
    mock.server.abort();
    let _ = std::fs::remove_dir_all(root);
}

fn bt147_period_row(date: &str, close: f64) -> crate::candle_csv::Row {
    crate::candle_csv::Row::legacy(Candle::new(
        candle(date).ts, close, close + 1.0, close - 1.0, close, 10.0,
    ))
}

#[tokio::test]
async fn bt147_r3_closed_overlap_basis_mismatch_clears_marker_and_reset_rebuilds_it() {
    let root_dir = temp_data_root("bt147-r3-basis");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    setup(&root).await;
    let coordinate = "candle-store/krx/M/000001.csv";
    let now = DateTime::parse_from_rfc3339("2026-12-15T12:10:00Z").unwrap().with_timezone(&Utc);
    let dates = ["2026-09-30", "2026-10-30", "2026-11-30", "2026-12-15"];
    let original: Vec<_> = dates.iter().map(|d| bt147_period_row(d, 100.0)).collect();
    let mock = provider(&root, original).await;
    let mut replay = Replay {
        state: &mock.state,
        now,
        parallel: false,
        interrupt_after_merge: None,
    };
    let p = run_period(&root, &["krx"], "M", &mut replay).await;
    assert_eq!((p.total, p.done, p.errors), (1, 1, 0));
    assert!(period_completion::verified(&root, coordinate, "M"));
    mock.server.abort();
    let marker = period_completion::verification_path(&root, coordinate);
    assert!(marker.exists());

    let adjusted: Vec<_> = dates.iter().map(|d| bt147_period_row(d, 50.0)).collect();
    let mock = provider(&root, adjusted.clone()).await;
    let mut replay = Replay {
        state: &mock.state,
        now,
        parallel: false,
        interrupt_after_merge: None,
    };
    let failed = run_period(&root, &["krx"], "M", &mut replay).await;
    let task = task("krx:000001:M");
    let state = &failed.coordinates[&coordinate_id(&failed, &task)];
    assert_eq!(state.last_error_class, "basis_mismatch", "{state:#?}");
    assert!(state.was_isolated && !state.coverage_state.is_complete() && state.resolved_at.is_none());
    let detail = state.basis_change.as_ref().expect("basis change summary");
    assert!(!detail.detected_at.is_empty());
    assert_eq!(detail.ratio, Some(0.5), "{state:#?}");
    assert!(detail.reference_bucket.is_some());
    assert!(crate::basis_change::active(state));
    assert!(!marker.exists(), "basis_mismatch must clear the full-range marker");
    mock.server.abort();

    super::super::period_reset::reset(&root, "bt147-r3-reset", &[coordinate.into()]).unwrap();
    assert!(super::super::period_reset::receiving(&root, coordinate).unwrap());
    let after_reset = current_update_progress(&root);
    let state = &after_reset.coordinates[&coordinate_id(&after_reset, &task)];
    assert_eq!(state.last_error_class, "period_reset_receiving");
    assert!(state.basis_change.is_some(), "apply must preserve basis_change until finish");
    assert!(crate::basis_change::active(state));
    assert_eq!(crate::basis_change::active_change(state).unwrap().receiving, true);
    let mock = provider(&root, adjusted.clone()).await;
    let mut replay = Replay {
        state: &mock.state,
        now,
        parallel: false,
        interrupt_after_merge: None,
    };
    let rebuilt = run_period(&root, &["krx"], "M", &mut replay).await;
    assert_eq!((rebuilt.total, rebuilt.done, rebuilt.errors), (1, 1, 0));
    let requests = mock.requests.lock().unwrap().clone();
    assert!(requests.len() >= 10, "reset receiving must walk full range: {requests:?}");
    assert_eq!(requests.last().unwrap()["from"], "19850101");
    assert!(!super::super::period_reset::receiving(&root, coordinate).unwrap());
    let finished = current_update_progress(&root);
    let state = &finished.coordinates[&coordinate_id(&finished, &task)];
    assert!(state.basis_change.is_none());
    assert!(state.last_error_class.is_empty());
    assert!(state.coverage_state.is_complete());
    assert!(!crate::basis_change::active(state));
    assert!(marker.exists());
    assert!(period_completion::verified(&root, coordinate, "M"));
    let stored = read_candles(&root, "krx", "M", "000001");
    assert!(stored.iter().any(|c| c.ts == candle("2026-09-30").ts && (c.close - 50.0).abs() < 0.01));
    mock.server.abort();
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn bt154_d548_kr_daily_mismatch_enqueues_and_u10_replaces_then_clears() {
    let root_dir = temp_data_root("bt154-kr-d-auto");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    setup(&root).await;
    crate::collection_targets::test_admit(&root, &["000001"], &[]);
    let adjusted: Vec<_> = rows()
        .into_iter()
        .map(|mut r| {
            r.candle = Candle::new(r.candle.ts, 50.0, 50.0, 50.0, 50.0, 10.0);
            r
        })
        .collect();
    let mock = provider(&root, adjusted.clone()).await;
    let now = DateTime::parse_from_rfc3339("2026-09-28T12:00:00Z")
        .unwrap()
        .with_timezone(&Utc);
    let mut replay = Replay {
        state: &mock.state,
        now,
        parallel: false,
        interrupt_after_merge: None,
    };
    let failed = run_update_with_executor(
        &root,
        vec!["krx".into()],
        vec!["D".into()],
        0,
        now,
        fixture_timing(),
        &mut replay,
    )
    .await
    .unwrap();
    let d_task = task("krx:000001:D");
    let state = &failed.coordinates[&coordinate_id(&failed, &d_task)];
    assert_eq!(state.last_error_class, "basis_mismatch", "{state:#?}");
    assert!(state.basis_change.is_some() && state.was_isolated);
    let active = crate::basis_change::load_active_changes(&root);
    assert_eq!(active.len(), 1, "{active:?}");
    assert_eq!(
        (
            active[0].market.as_str(),
            active[0].venue.as_str(),
            active[0].symbol.as_str(),
            active[0].period.as_str(),
            active[0].auto_reimport.as_deref(),
        ),
        ("kr", "krx", "000001", "D", Some("reimporting"))
    );
    mock.server.abort();
    let _ = mock.server.await;
    // Worker 1회: U10 KIS FHKST03010100 전 기간 검사·백업·WAL Replace·정산.
    let u10_rows = adjusted.clone();
    let app = axum::Router::new().route(
        "/internal/candle-ingestion/domestic-equity/:code",
        axum::routing::get(
            move |axum::extract::Path(code): axum::extract::Path<String>,
                  axum::extract::Query(q): axum::extract::Query<BTreeMap<String, String>>| {
                let rows = u10_rows.clone();
                async move {
                    let raw_rows: Vec<Value> = rows
                        .iter()
                        .rev()
                        .filter_map(|r| {
                            let date = DateTime::from_timestamp(r.candle.ts, 0)
                                .unwrap()
                                .format("%Y%m%d")
                                .to_string();
                            if date < q["from"] || date > q["to"] {
                                return None;
                            }
                            Some(serde_json::json!({
                                "stck_bsop_date": date,
                                "stck_oprc": r.candle.open.to_string(),
                                "stck_hgpr": r.candle.high.to_string(),
                                "stck_lwpr": r.candle.low.to_string(),
                                "stck_clpr": r.candle.close.to_string(),
                                "acml_vol": r.candle.volume.to_string()
                            }))
                        })
                        .take(100)
                        .collect();
                    let raw = serde_json::json!({
                        "rt_cd": "0", "msg_cd": "MCA00000", "msg1": "ok", "output2": raw_rows
                    })
                    .to_string();
                    let query = serde_json::json!({
                        "FID_COND_MRKT_DIV_CODE": "J",
                        "FID_INPUT_ISCD": code,
                        "FID_INPUT_DATE_1": q["from"],
                        "FID_INPUT_DATE_2": q["to"],
                        "FID_PERIOD_DIV_CODE": q["period"],
                        "FID_ORG_ADJ_PRC": "0"
                    });
                    axum::Json(serde_json::json!({
                        "raw_response": raw,
                        "response_sha256": crate::candle_csv::sha(raw.as_bytes()),
                        "request": {
                            "method": "GET",
                            "path": "/uapi/domestic-stock/v1/quotations/inquire-daily-itemchartprice",
                            "tr_id": "FHKST03010100",
                            "query": query
                        }
                    }))
                }
            },
        ),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let worker = fixture_engine_with_gateway(&root, None, &url);
    let processed = crate::candle_store::basis_reimport::process_once_at(
        &worker,
        chrono::DateTime::parse_from_rfc3339("2026-12-16T03:00:00Z")
            .unwrap()
            .with_timezone(&chrono::Utc),
    )
    .await
    .unwrap();
    assert_eq!(processed, 1);
    let stored = read_candles(&root, "krx", "D", "000001");
    let debug_queue: Value = serde_json::from_slice(
        &std::fs::read(Path::new(&root).join("candle-ingestion/basis-reimport/queue.json"))
            .unwrap_or_default(),
    )
    .unwrap_or(Value::Null);
    assert!(stored.len() >= 2, "{stored:?} queue={debug_queue}");
    assert!(
        stored.iter().all(|c| (c.close - 50.0).abs() < 1e-9),
        "{stored:?} queue={debug_queue}"
    );
    assert!(crate::basis_change::load_active_changes(&root).is_empty());
    assert!(crate::candle_store::basis_reimport::status_snapshot(&root).is_empty());
    let queue: Value = serde_json::from_slice(
        &std::fs::read(Path::new(&root).join("candle-ingestion/basis-reimport/queue.json"))
            .unwrap(),
    )
    .unwrap();
    assert!(queue["kis_calls_used"].as_u64().is_some_and(|calls| calls > 0));
    server.abort();
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn bt150_kr_basis_marker_survives_new_campaign_with_detected_at() {
    let root_dir = temp_data_root("bt150-kr-campaign-carry");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    setup(&root).await;
    crate::collection_targets::test_admit(&root, &["000001"], &[]);
    let adjusted: Vec<_> = rows()
        .into_iter()
        .map(|mut r| {
            r.candle = Candle::new(r.candle.ts, 50.0, 50.0, 50.0, 50.0, 10.0);
            r
        })
        .collect();
    let mock = provider(&root, adjusted).await;
    let t1 = DateTime::parse_from_rfc3339("2026-09-28T12:00:00Z")
        .unwrap()
        .with_timezone(&Utc);
    let mut replay = Replay {
        state: &mock.state,
        now: t1,
        parallel: false,
        interrupt_after_merge: None,
    };
    let first = run_update_with_executor(
        &root,
        vec!["krx".into()],
        vec!["D".into()],
        0,
        t1,
        fixture_timing(),
        &mut replay,
    )
    .await
    .unwrap();
    let task = task("krx:000001:D");
    let first_state = &first.coordinates[&coordinate_id(&first, &task)];
    let detected = first_state
        .basis_change
        .as_ref()
        .expect("first campaign basis change")
        .detected_at
        .clone();
    assert!(!detected.is_empty());
    let active = crate::basis_change::load_active_changes(&root);
    assert_eq!(active.len(), 1, "{active:?}");
    assert_eq!(active[0].detected_at, detected);
    let warning = crate::basis_change::warning_text(&active[0]);
    assert!(warning.contains(&detected));

    // 다음 캠페인(새 campaign_id)에서도 basis_change/목록/경고/detected_at 유지.
    let t2 = t1 + chrono::Duration::hours(2);
    let mut replay2 = Replay {
        state: &mock.state,
        now: t2,
        parallel: false,
        interrupt_after_merge: None,
    };
    let second = run_update_with_executor(
        &root,
        vec!["krx".into()],
        vec!["D".into()],
        0,
        t2,
        fixture_timing(),
        &mut replay2,
    )
    .await
    .unwrap();
    assert_ne!(second.campaign_id, first.campaign_id);
    let second_state = &second.coordinates[&coordinate_id(&second, &task)];
    assert_eq!(second_state.last_error_class, "basis_mismatch");
    assert_eq!(
        second_state
            .basis_change
            .as_ref()
            .expect("carried basis change")
            .detected_at,
        detected,
        "new campaign must keep the original detected_at"
    );
    let active = crate::basis_change::load_active_changes(&root);
    assert_eq!(active.len(), 1, "{active:?}");
    assert_eq!(active[0].detected_at, detected);
    assert_eq!(crate::basis_change::warning_text(&active[0]), warning);
    mock.server.abort();
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn d573_kr_carried_basis_mismatch_settles_without_kis_until_reset_or_manual() {
    let root_dir = temp_data_root("d573-kr-basis-skip");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    setup(&root).await;
    let before = std::fs::read(csv_path(&root, "krx", "W", "000001")).unwrap();
    let mock = provider(&root, split_rows()).await;
    let mut replay = Replay {
        state: &mock.state,
        now: now(),
        parallel: false,
        interrupt_after_merge: None,
    };
    let first = run_period(&root, &["krx"], "W", &mut replay).await;
    assert_scale_hold(&root, &first, &before);
    let task = task("krx:000001:W");
    let first_state = &first.coordinates[&coordinate_id(&first, &task)];
    assert_eq!(first_state.last_error_class, "basis_mismatch");
    let detected = first_state
        .basis_change
        .as_ref()
        .expect("first basis change")
        .detected_at
        .clone();
    let requests_after_first = mock.requests.lock().unwrap().len();
    assert_eq!(requests_after_first, 1);

    // New nightly campaign: carried basis mismatch settles with zero KIS calls.
    replay.now += Duration::hours(2);
    let second = run_period(&root, &["krx"], "W", &mut replay).await;
    assert_eq!(second.total, 1);
    assert_scale_hold(&root, &second, &before);
    assert_eq!(
        mock.requests.lock().unwrap().len(),
        requests_after_first,
        "carried basis_mismatch hold must not call KIS"
    );
    let state = &second.coordinates[&coordinate_id(&second, &task)];
    assert_eq!(
        state
            .basis_change
            .as_ref()
            .expect("carried basis detail")
            .detected_at,
        detected
    );
    assert_eq!(state.last_error_class, "basis_mismatch");
    assert_eq!(state.execution_state, UpdateExecutionState::Settled);
    assert_eq!(state.coverage_state, UpdateCoverageState::MissingTerminal);
    assert_eq!(state.source, "kis");
    assert!(state.was_isolated);
    assert!(state.resolved_at.is_none());
    assert!(!second.basis_markers.contains_key("krx:000001:W"));
    assert!(second.failures.contains_key("krx:000001:W"));
    assert!(second
        .alerts
        .values()
        .any(|alert| alert.error_class == "basis_mismatch"));
    let active = crate::basis_change::load_active_changes(&root);
    assert_eq!(active.len(), 1, "{active:?}");
    assert_eq!(active[0].detected_at, detected);
    assert!(!active[0].receiving);

    // Manual retry still reaches KIS.
    let mut manual = fixture_timing();
    manual.manual = true;
    replay.now += Duration::hours(2);
    let manual_result = run_update_with_executor(
        &root,
        vec!["krx".into()],
        vec!["W".into()],
        0,
        replay.now,
        manual,
        &mut replay,
    )
    .await
    .unwrap();
    let manual_requests = mock.requests.lock().unwrap().len();
    assert!(
        manual_requests > requests_after_first,
        "manual retry must call KIS: {manual_requests}"
    );
    let manual_state = &manual_result.coordinates[&coordinate_id(&manual_result, &task)];
    assert_eq!(
        manual_state
            .basis_change
            .as_ref()
            .expect("manual preserves basis detail")
            .detected_at,
        detected
    );

    // period_reset receiving=true forces a full KIS reception again.
    let coordinate = "candle-store/krx/W/000001.csv";
    super::super::period_reset::reset(&root, "d573-reset", &[coordinate.into()]).unwrap();
    assert!(super::super::period_reset::receiving(&root, coordinate).unwrap());
    replay.now += Duration::hours(2);
    let reset = run_period(&root, &["krx"], "W", &mut replay).await;
    assert_eq!(reset.total, 1);
    let reset_requests = mock.requests.lock().unwrap().len();
    assert!(
        reset_requests > manual_requests,
        "reset receiving must call KIS: {reset_requests}"
    );
    mock.server.abort();
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn bt147_r3_forming_bucket_change_stays_short_without_false_positive() {
    let root_dir = temp_data_root("bt147-r3-forming");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    setup(&root).await;
    let coordinate = "candle-store/krx/M/000001.csv";
    let now = DateTime::parse_from_rfc3339("2026-12-15T12:10:00Z").unwrap().with_timezone(&Utc);
    let closed = ["2026-09-30", "2026-10-30", "2026-11-30"];
    let mut rows: Vec<_> = closed.iter().map(|d| bt147_period_row(d, 100.0)).collect();
    rows.push(bt147_period_row("2026-12-15", 100.0));
    let mock = provider(&root, rows).await;
    let mut replay = Replay {
        state: &mock.state,
        now,
        parallel: false,
        interrupt_after_merge: None,
    };
    let p = run_period(&root, &["krx"], "M", &mut replay).await;
    assert_eq!((p.total, p.done, p.errors), (1, 1, 0));
    assert!(period_completion::verified(&root, coordinate, "M"));
    mock.server.abort();

    let mut changed: Vec<_> = closed.iter().map(|d| bt147_period_row(d, 100.0)).collect();
    changed.push(bt147_period_row("2026-12-15", 200.0));
    let mock = provider(&root, changed).await;
    let mut replay = Replay {
        state: &mock.state,
        now,
        parallel: false,
        interrupt_after_merge: None,
    };
    let p = run_period(&root, &["krx"], "M", &mut replay).await;
    assert_eq!((p.total, p.done, p.errors), (1, 1, 0));
    let requests = mock.requests.lock().unwrap().clone();
    assert!((1..=2).contains(&requests.len()), "forming-only change must stay short: {requests:?}");
    assert_eq!(requests[0]["from"], "20260901");
    assert_eq!(requests[0]["to"], "20261231");
    assert!(period_completion::verified(&root, coordinate, "M"));
    let stored = read_candles(&root, "krx", "M", "000001");
    assert!(stored.iter().any(|c| c.ts == candle("2026-12-15").ts && (c.close - 200.0).abs() < 0.01));
    assert!(stored.iter().any(|c| c.ts == candle("2026-11-30").ts && (c.close - 100.0).abs() < 0.01));
    mock.server.abort();
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn bt147_r3_leg_order_d_minute_before_wmy_under_small_execution_cap() {
    let root_dir = temp_data_root("bt147-r3-order-cap");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    setup(&root).await;
    crate::collection_targets::test_admit(&root, &["000001"], &[]);
    let minute_ts = DateTime::parse_from_rfc3339("2026-09-04T09:05:00+09:00").unwrap().timestamp();
    let minute_coordinate = "candle-store/krx/1m/000001.csv";
    let minute_rows = crate::candle_provenance::attribute_with(&root, minute_coordinate,
        &[Candle::new(minute_ts, 100., 101., 99., 100., 10.)], "1m",
        vec![crate::candle_ingestion::ProviderProof {
            provider: "kis".into(), endpoint_tr: "FHKST03010230".into(),
            request_hash: crate::candle_csv::sha(b"bt147-order-minute"),
            raw_response: "{}".into(), response_hash: crate::candle_csv::sha(b"{}"),
            response_at: "2026-09-04T07:00:00Z".into(), ..Default::default()
        }]).unwrap();
    crate::candle_wal::merge(&_owner.try_legacy_write().unwrap(), &root,
        &Path::new(&root).join(minute_coordinate), minute_rows, "1m",
        crate::candle_wal::MergeMode::Upsert).unwrap();
    let mut tasks: Vec<UpdateTask> = ["1m", "D", "W", "M", "Y"]
        .into_iter().map(|p| task(&format!("krx:000001:{p}"))).collect();
    let hash = ordered_coordinates_hash(&mut tasks).unwrap();
    assert_eq!(tasks.iter().map(|t| t.period.as_str()).collect::<Vec<_>>(), ["D", "1m", "M", "W", "Y"]);
    let frozen = crate::candle_due::freeze_work(&root, &tasks).unwrap();
    assert_eq!(hash, frozen);
    let universe = load_target_symbols(&root).unwrap().proof_id;
    let listing = crate::candle_due::listing_validity_hash(&root, "kr").unwrap();
    let mut previous = UpdateProgress {
        running: true,
        campaign_id: "bt147-r3-cap".into(),
        target_date: "2026-09-04".into(),
        venues: vec!["krx".into()],
        periods: vec!["D".into(), "1m".into(), "W".into(), "M".into(), "Y".into()],
        total: tasks.len(),
        done: 0,
        next_key: tasks[0].key.clone(),
        coordinate_checkpoint: true,
        universe_proof_id: universe.clone(),
        denominator: Some(crate::candle_due::Denominator {
            frozen_at: fixture_now().to_rfc3339(),
            universe_hash: universe,
            roster_hashes: BTreeMap::new(),
            listing_validity_hash: listing,
            coordinates_hash: hash,
            coordinates_count: tasks.len(),
        }),
        frozen_work_ref: frozen,
        ..Default::default()
    };
    parallel_update::migrate(&mut previous, &tasks, 0);
    let w = tasks.iter().find(|t| t.period == "W").unwrap();
    previous.coordinates.get_mut(&coordinate_id(&previous, w)).unwrap().kis_physical_calls =
        (kis_pages::EXECUTION_CAP - 3) as u32;
    save_update_progress(&root, &previous).unwrap();

    let mock = provider(&root, vec![crate::candle_csv::Row::legacy(candle("2026-09-04"))]).await;
    *mock.minute_dates.lock().unwrap() = vec!["20260904".into()];
    struct CapReplay<'a> {
        state: &'a EngineState,
        now: DateTime<Utc>,
        calls: Arc<Mutex<Vec<(String, bool)>>>,
    }
    impl UpdateExecutor for CapReplay<'_> {
        fn fixture_keys(&self) -> usize { 2 }
        fn execute<'a>(&'a mut self, _: &'a UpdateTask, _: UpdateProvider, _: &'a str)
            -> Pin<Box<dyn Future<Output=std::result::Result<UpdateProviderSuccess, UpdateAttemptError>> + Send + 'a>> {
            Box::pin(async { panic!("KIS path must use execute_kis") })
        }
        fn execute_kis<'a>(&'a mut self, task: &'a UpdateTask, target: &'a str, progress: &'a mut UpdateProgress)
            -> Pin<Box<dyn Future<Output=std::result::Result<UpdateProviderSuccess, UpdateAttemptError>> + Send + 'a>> {
            Box::pin(async move {
                let result = kis_pages::collect(self.state, task, target, self.now, progress, true).await;
                self.calls.lock().unwrap().push((task.key.clone(), result.is_ok()));
                result.map_err(|error| classify_attempt_error(UpdateProvider::Kis, error))
            })
        }
    }
    let calls = Arc::new(Mutex::new(Vec::new()));
    let mut replay = CapReplay { state: &mock.state, now: fixture_now(), calls: calls.clone() };
    let p = run_update_with_executor(
        &root,
        vec!["krx".into()],
        vec!["D".into(), "1m".into(), "W".into(), "M".into(), "Y".into()],
        0,
        fixture_now(),
        fixture_timing(),
        &mut replay,
    )
    .await
    .unwrap();
    let calls = calls.lock().unwrap().clone();
    assert!(calls.len() >= 2, "{calls:?}");
    assert_eq!(calls[0], ("krx:000001:D".to_string(), true), "{calls:?}");
    assert_eq!(calls[1], ("krx:000001:1m".to_string(), true), "{calls:?}");
    let later: BTreeSet<_> = calls[2..].iter().map(|(key, _)| key.rsplit(':').next().unwrap().to_string()).collect();
    assert_eq!(later, BTreeSet::from(["M".into(), "W".into(), "Y".into()]), "{calls:?}");
    assert!(calls[2..].iter().all(|(_, ok)| !ok), "{calls:?}");
    for period in ["D", "1m"] {
        let t = tasks.iter().find(|t| t.period == period).unwrap();
        assert_eq!(p.coordinates[&coordinate_id(&p, t)].coverage_state, UpdateCoverageState::CompleteKis, "{period}");
    }
    for period in ["M", "W", "Y"] {
        let t = tasks.iter().find(|t| t.period == period).unwrap();
        assert_ne!(p.coordinates[&coordinate_id(&p, t)].coverage_state, UpdateCoverageState::CompleteKis, "{period}");
    }
    mock.server.abort();
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn bt147_r3_leg_order_resume_keeps_order_and_position() {
    let root_dir = temp_data_root("bt147-r3-order-resume");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    setup(&root).await;
    let mut tasks: Vec<UpdateTask> = ["Y", "W", "M", "1m", "D"]
        .into_iter().map(|p| task(&format!("krx:000001:{p}"))).collect();
    let hash = ordered_coordinates_hash(&mut tasks).unwrap();
    assert_eq!(tasks.iter().map(|t| t.period.as_str()).collect::<Vec<_>>(), ["D", "1m", "M", "W", "Y"]);
    let frozen = crate::candle_due::freeze_work(&root, &tasks).unwrap();
    assert_eq!(hash, frozen);
    let universe = load_target_symbols(&root).unwrap().proof_id;
    let listing = crate::candle_due::listing_validity_hash(&root, "kr").unwrap();
    let mut previous = UpdateProgress {
        running: true,
        campaign_id: "bt147-r3-resume".into(),
        target_date: "2026-09-04".into(),
        venues: vec!["krx".into()],
        periods: vec!["D".into(), "1m".into(), "W".into(), "M".into(), "Y".into()],
        total: tasks.len(),
        done: 1,
        next_key: tasks[1].key.clone(),
        coordinate_checkpoint: true,
        universe_proof_id: universe.clone(),
        denominator: Some(crate::candle_due::Denominator {
            frozen_at: fixture_now().to_rfc3339(),
            universe_hash: universe,
            roster_hashes: BTreeMap::new(),
            listing_validity_hash: listing,
            coordinates_hash: hash.clone(),
            coordinates_count: tasks.len(),
        }),
        frozen_work_ref: frozen.clone(),
        ..Default::default()
    };
    parallel_update::migrate(&mut previous, &tasks, 0);
    let d = tasks.iter().find(|t| t.period == "D").unwrap();
    let d_state = previous.coordinates.get_mut(&coordinate_id(&previous, d)).unwrap();
    d_state.execution_state = UpdateExecutionState::Settled;
    d_state.coverage_state = UpdateCoverageState::CompleteKis;
    save_update_progress(&root, &previous).unwrap();
    let mut executor = FixtureExecutor::default();
    let p = run_update_with_executor(
        &root,
        vec!["krx".into()],
        vec!["D".into(), "1m".into(), "W".into(), "M".into(), "Y".into()],
        0,
        fixture_now(),
        fixture_timing(),
        &mut executor,
    )
    .await
    .unwrap();
    assert_eq!(
        executor.calls,
        ["krx:000001:1m:kis", "krx:000001:M:kis", "krx:000001:W:kis", "krx:000001:Y:kis"]
    );
    assert_eq!(p.done, tasks.len());
    assert!(p.next_key.is_empty());
    assert_eq!(p.denominator.as_ref().unwrap().coordinates_hash, hash);
    assert_eq!(p.frozen_work_ref, frozen);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn bt149_csv_boundary_dates_avoids_full_scan_on_large_period_csv() {
    let root_dir = temp_data_root("bt149-csv-boundary");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    let path = csv_path(&root, "krx", "W", "000001");
    crate::backfill_util::create_parent(&path).unwrap();
    let first = NaiveDate::from_ymd_opt(2012, 1, 2).unwrap();
    let mut last = first;
    let mut body = String::new();
    for week in 0..640i64 {
        let date = first + Duration::days(7 * week);
        let ts = date.and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp();
        body.push_str(&crate::candle_csv::Row::legacy(Candle::new(ts, 1., 2., 0.5, 1.5, 10.)).encode());
        last = date;
    }
    assert!(body.len() > 8192, "fixture must exceed one boundary chunk");
    std::fs::write(&path, &body).unwrap();
    period_completion::reset_csv_boundary_scan_stats();
    assert_eq!(period_completion::csv_boundary_dates(&path), Some((first, last)));
    let (bytes_read, lines_parsed) = period_completion::csv_boundary_scan_stats();
    assert!(
        bytes_read < body.len() as u64 && bytes_read <= 2 * 8192,
        "large CSV boundary must read at most the prefix and 8KiB tail: bytes_read={bytes_read} file={}",
        body.len()
    );
    assert!(
        lines_parsed < 640,
        "middle rows must not be parsed: lines_parsed={lines_parsed}"
    );

    // plan() uses the same O(1) boundary helper instead of a full CSV read.
    period_completion::reset_csv_boundary_scan_stats();
    let target = parse_target_date("2026-12-18").unwrap();
    let mut tasks = [task("krx:000001:W")];
    period_completion::plan(&root, &mut tasks, target, Utc::now()).unwrap();
    let completion = tasks[0].catch_up.as_ref().expect("period plan");
    let expected = PeriodCompletion::for_range(first, target, "W").unwrap();
    assert_eq!(completion.start, expected.start);
    assert_eq!(completion.end, expected.end);
    let (plan_bytes, plan_lines) = period_completion::csv_boundary_scan_stats();
    assert!(
        plan_bytes < body.len() as u64 && plan_bytes <= 2 * 8192,
        "plan must not scan the whole CSV: bytes={plan_bytes} file={}",
        body.len()
    );
    assert!(plan_lines < 640, "plan parsed middle rows: {plan_lines}");
    let _ = std::fs::remove_dir_all(root);
}
