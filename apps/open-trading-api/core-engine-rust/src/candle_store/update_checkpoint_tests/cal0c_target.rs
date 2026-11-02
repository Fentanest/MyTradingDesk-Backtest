//! CAL-0c (E3·H4·H6): the KR updater's D target is the latest confirmed
//! trading day, never a closed/unconfirmed KST date. Loopback fixtures only; no
//! broker, service, production root or Redis.
use super::*;
use crate::candle_due::Decision;
use chrono::TimeZone as _;

fn kst_at(y: i32, m: u32, d: u32, hh: u32, mi: u32, ss: u32) -> chrono::DateTime<Utc> {
    crate::util::kst_offset()
        .with_ymd_and_hms(y, m, d, hh, mi, ss)
        .single()
        .unwrap()
        .with_timezone(&Utc)
}

fn ymd(y: i32, m: u32, d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, d).unwrap()
}

fn set_state(root: &str, venue: &str, date: &str, state: &str) {
    let path = Path::new(root).join("shared/market-calendar/market-ledger.json");
    let mut ledger: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    let mut hit = false;
    for entry in ledger["entries"].as_array_mut().unwrap() {
        if entry["market"] == "kr" && entry["venue"] == venue && entry["date"] == date {
            entry["state"] = serde_json::json!(state);
            hit = true;
        }
    }
    assert!(hit, "fixture date {venue}:{date}");
    std::fs::write(path, serde_json::to_vec(&ledger).unwrap()).unwrap();
}

async fn run(
    root: &str,
    venues: &[&str],
    periods: &[&str],
    now: chrono::DateTime<Utc>,
    executor: &mut FixtureExecutor,
) -> UpdateProgress {
    run_update_with_executor(
        root,
        venues.iter().map(|v| v.to_string()).collect(),
        periods.iter().map(|p| p.to_string()).collect(),
        0,
        now,
        fixture_timing(),
        executor,
    )
    .await
    .unwrap()
}

fn marker(root: &str, venue: &str) -> CalendarRetry {
    load_calendar_retry(root)
        .unwrap()
        .get(venue)
        .cloned()
        .unwrap_or_default()
}

fn retry_window(venue: &str) -> CalendarRetryWindow<'_> {
    CalendarRetryWindow {
        venue,
        start: crate::candle_store::KR_DAILY_SETTLE_FLOOR,
        until: (23, 30),
        max_attempts: 12,
        gate_free: true,
    }
}

fn target(date: &str, basis: &str, today: &str) -> DailyTarget {
    DailyTarget {
        date: date.into(),
        basis: basis.into(),
        today: today.into(),
        ..DailyTarget::default()
    }
}

fn settled(date: &str, today: &str, periods: &[&str]) -> DailyTarget {
    DailyTarget {
        settled_periods: periods.iter().map(|p| p.to_string()).collect(),
        ..target(date, "settled", today)
    }
}

/// The durable coverage date of one `venue:period`.
fn covered(progress: &UpdateProgress, key: &str) -> String {
    progress.daily_coverage[key].date.clone()
}

fn bucket_of(progress: &UpdateProgress, key: &str) -> String {
    task_bucket_id(progress, &task(key))
}

/// Pure H4 table: every row, plus "unconfirmed dates are skipped, never promoted".
#[test]
fn cal0c_h4_resolver_table_rows() {
    let fri = ymd(2026, 9, 4);
    let sat = ymd(2026, 9, 5);
    let due =
        |d: NaiveDate| crate::candle_due::fixtures::boundary(d, "J", "krx").decisions["D"].clone();
    let wait = || Decision::BoundaryWaitCalendar {
        reason: "calendar_unverified".into(),
    };
    let closed = crate::candle_due::fixtures::boundary(sat, "J", "krx").decisions["D"].clone();
    assert!(due(fri).is_due());
    assert!(matches!(closed, Decision::NotExpected { .. }));

    // ① today confirmed open and settled: today, with no lookback at all.
    let (t, planned) = resolve_daily_target(fri, &due(fri), || panic!("no lookback"));
    assert_eq!(t, target("2026-09-04", "today_due", "due"));
    assert!(planned.unwrap().is_due());

    // ② today unverified: an unverified yesterday is skipped, not promoted.
    let lookback = vec![
        (ymd(2026, 9, 3), wait()),
        (ymd(2026, 9, 2), due(ymd(2026, 9, 2))),
    ];
    let (t, planned) = resolve_daily_target(fri, &wait(), || lookback.clone());
    assert_eq!(t, target("2026-09-02", "catch_up", "wait"));
    assert!(planned.unwrap().is_due());

    // ③ today confirmed closed: previous confirmed trading day.
    let lookback = vec![(fri, due(fri))];
    let (t, planned) = resolve_daily_target(sat, &closed, || lookback.clone());
    assert_eq!(t, target("2026-09-04", "catch_up", "closed"));
    assert!(planned.is_some());

    // F01 skip rule: same target + same universe/roster proofs only.
    let entry = DailyCoverage {
        date: "2026-09-04".into(),
        universe_proof_id: "u".into(),
        roster_proof_id: String::new(),
        pending: BTreeSet::from(["000002".to_string()]),
        exhausted: BTreeSet::from(["000003".to_string()]),
        ..DailyCoverage::default()
    };
    assert_eq!(catch_up_pending(None, "2026-09-04", "u", ""), None);
    assert_eq!(
        catch_up_pending(Some(&entry), "2026-09-04", "u", ""),
        Some(BTreeSet::from(["000002".to_string()]))
    );
    assert_eq!(catch_up_pending(Some(&entry), "2026-09-07", "u", ""), None);
    assert_eq!(
        catch_up_pending(Some(&entry), "2026-09-04", "changed", ""),
        None
    );
    assert_eq!(catch_up_pending(Some(&entry), "2026-09-04", "u", "r"), None);

    // Confirmed open but before settlement: never today's D.
    let forming = Decision::Forming {
        reason: crate::candle_expectations::FormingReason::SettlementPending,
    };
    let (t, _) = resolve_daily_target(fri, &forming, || {
        vec![(ymd(2026, 9, 3), due(ymd(2026, 9, 3)))]
    });
    assert_eq!(t, target("2026-09-03", "catch_up", "forming"));

    // Nothing confirmed in the D window: no D target, no promotion.
    let (t, planned) = resolve_daily_target(sat, &closed, || {
        vec![(fri, wait()), (ymd(2026, 9, 3), closed.clone())]
    });
    assert_eq!(t, target("", "none", "closed"));
    assert!(planned.is_none());
}

/// ① (plus settlement): confirmed open today is due only once settled.
#[tokio::test]
async fn cal0c_h4_1_today_confirmed_open_is_due_at_settlement() {
    let root = temp_data_root("cal0c-h4-1");
    let _owner = crate::series_ledger_store::test_owner(&root);
    write_master(&root, &["000001"]);
    let mut executor = FixtureExecutor::default();
    // 16:05 KST: confirmed open but not settled (KRX settle 20:10) -> yesterday.
    let early = run(
        &root,
        &["krx"],
        &["D"],
        kst_at(2026, 9, 4, 16, 5, 0),
        &mut executor,
    )
    .await;
    assert_eq!(early.target_date, "2026-09-04");
    assert_eq!(
        early.daily_targets["krx"],
        target("2026-09-03", "catch_up", "forming")
    );
    assert_eq!(executor.calls, ["krx:000001:D:kis"]);
    assert_eq!(covered(&early, "krx:D"), "2026-09-03");
    assert!(!early.scope_blocks.contains_key("boundary:krx:D"));
    executor.calls.clear();
    let settled = run(&root, &["krx"], &["D"], fixture_now(), &mut executor).await;
    assert_eq!(
        settled.daily_targets["krx"],
        target("2026-09-04", "today_due", "due")
    );
    assert_eq!(executor.calls, ["krx:000001:D:kis"]);
    assert_eq!(bucket_of(&settled, "krx:000001:D"), "2026-09-04");
    assert_eq!(covered(&settled, "krx:D"), "2026-09-04");
    assert!(settled.coverage_complete);
    let _ = std::fs::remove_dir_all(root);
}

/// ②: today's wait marker survives a past-target catch-up that runs beside it;
/// the catch-up has its own bucket; the same-day KR-2 retry still collects today.
#[tokio::test]
async fn cal0c_h4_2_today_unverified_keeps_marker_and_catch_up_is_separate() {
    let root = temp_data_root("cal0c-h4-2");
    let _owner = crate::series_ledger_store::test_owner(&root);
    write_master(&root, &["000001"]);
    set_state(&root, "krx", "20260904", "unverified");
    let mut executor = FixtureExecutor::default();
    // Materialize the catch-up coordinate so its bucket is observable.
    let dirty = fixture_error(
        UpdateErrorKind::Deterministic,
        "nonpositive_price",
        "rejected",
    );
    executor.push("krx:000001:D", UpdateProvider::Kis, Err(dirty));
    let first = run(&root, &["krx"], &["D"], fixture_now(), &mut executor).await;
    assert_eq!(first.target_date, "2026-09-04");
    assert_eq!(
        first.daily_targets["krx"],
        target("2026-09-03", "catch_up", "wait")
    );
    assert_eq!(executor.calls, ["krx:000001:D:kis", "krx:000001:D:kis"]);
    assert!(first.scope_blocks.contains_key("boundary:krx:D"));
    let coordinate = first.coordinates.values().next().unwrap();
    assert_eq!(coordinate.bucket_id, "2026-09-03");
    assert!(first
        .coordinates
        .keys()
        .all(|key| key.ends_with(":krx:000001:D:2026-09-03")));
    // The N7 projection reads the same bucket; the manual window keeps the
    // campaign evaluation date.
    let descriptors =
        crate::ingestion_coordinates::test_current_retry_descriptors(&root, "kr_incremental")
            .unwrap();
    assert_eq!(descriptors.len(), 1);
    assert_eq!(descriptors[0].bucket_id, "2026-09-03");
    assert_eq!(
        descriptors[0].native_key,
        *first.coordinates.keys().next().unwrap()
    );
    assert_eq!(descriptors[0].target_date, "2026-09-04");
    // Today's wait is untouched by the past target's success.
    let today_marker = marker(&root, "krx");
    assert_eq!(today_marker.date, "2026-09-04");
    assert!(!today_marker.waiting_since.is_empty());
    assert_eq!(today_marker.last_stopped_because, "boundary_wait_calendar");
    assert!(first.calendar_wait.contains_key("krx"));
    // LS failed twice but KIS completed the coordinate: credited as covered.
    assert_eq!(covered(&first, "krx:D"), "2026-09-03");
    assert!(first.daily_coverage["krx:D"].pending.is_empty());
    // A second same-day run does not repeat the covered catch-up.
    executor.calls.clear();
    let again = run(&root, &["krx"], &["D"], fixture_now(), &mut executor).await;
    assert_eq!(
        again.daily_targets["krx"],
        settled("2026-09-03", "wait", &["D"])
    );
    assert!(executor.calls.is_empty());
    assert_eq!(again.stopped_because, "boundary_wait_calendar");
    assert_eq!(
        marker(&root, "krx").waiting_since,
        today_marker.waiting_since
    );

    // Calendar confirms later the same day -> KR-2 retry collects today's D.
    set_state(&root, "krx", "20260904", "confirmed_open");
    let local = fixture_now()
        .with_timezone(&crate::util::kst_offset())
        .naive_local();
    let plan =
        crate::candle_due::BoundaryPlan::load(&root, "J", "krx", local.date(), fixture_now());
    assert!(calendar_retry_due(
        &load_calendar_retry(&root).unwrap(),
        &plan,
        local.date(),
        local,
        retry_window("krx")
    ));
    let retried = run(&root, &["krx"], &["D"], fixture_now(), &mut executor).await;
    assert_eq!(
        retried.daily_targets["krx"],
        target("2026-09-04", "today_due", "due")
    );
    assert_eq!(executor.calls, ["krx:000001:D:kis"]);
    assert!(marker(&root, "krx").waiting_since.is_empty());
    assert!(!retried.calendar_wait.contains_key("krx"));
    assert_eq!(covered(&retried, "krx:D"), "2026-09-04");
    let _ = std::fs::remove_dir_all(root);
}

/// ③: a confirmed closed day catches D up to the previous confirmed trading day
/// once, and still evaluates W/M/Y at the evaluation date (no campaign skip).
#[tokio::test]
async fn cal0c_h4_3_weekend_catches_up_daily_and_still_evaluates_periods() {
    let root = temp_data_root("cal0c-h4-3");
    let _owner = crate::series_ledger_store::test_owner(&root);
    write_master(&root, &["000001"]);
    let mut executor = FixtureExecutor::default();
    let saturday = kst_at(2026, 9, 5, 16, 10, 30);
    cal0h_periods::seed_past_stored(&root, &["000001"], saturday);
    let p = run(
        &root,
        &["krx"],
        &["D", "W", "M", "Y"],
        saturday,
        &mut executor,
    )
    .await;
    assert_eq!(p.target_date, "2026-09-05");
    assert_eq!(
        p.daily_targets["krx"],
        target("2026-09-04", "catch_up", "closed")
    );
    assert_eq!(executor.calls, ["krx:000001:D:kis", "krx:000001:W:kis"]);
    assert_eq!(bucket_of(&p, "krx:000001:D"), "2026-09-04");
    assert_eq!(bucket_of(&p, "krx:000001:W"), "2026-W36");
    assert!(matches!(
        p.boundary_plans["krx"].decisions["D"],
        Decision::Due { .. }
    ));
    assert!(p.scope_blocks.is_empty());
    assert!(!load_calendar_retry(&root).unwrap().contains_key("krx"));
    assert_eq!(p.stopped_because, "settled_coverage_complete");
    // Sunday: D already executed for Friday -> only the weekly evaluation runs.
    executor.calls.clear();
    let sunday = kst_at(2026, 9, 6, 16, 10, 30);
    let p = run(
        &root,
        &["krx"],
        &["D", "W", "M", "Y"],
        sunday,
        &mut executor,
    )
    .await;
    assert_eq!(
        p.daily_targets["krx"],
        settled("2026-09-04", "closed", &["D"])
    );
    assert_eq!(executor.calls, ["krx:000001:W:kis"]);
    assert!(matches!(
        p.boundary_plans["krx"].decisions["D"],
        Decision::NotExpected { .. }
    ));
    let _ = std::fs::remove_dir_all(root);
}

/// ④ + restart across midnight: an interrupted campaign keeps its evaluation
/// date, D target, frozen membership and denominator.
#[tokio::test]
async fn cal0c_h4_4_restart_across_midnight_keeps_target_frozen_and_denominator() {
    let root = temp_data_root("cal0c-h4-4");
    let _owner = crate::series_ledger_store::test_owner(&root);
    write_master(&root, &["000001", "000002"]);
    let mut executor = FixtureExecutor::default();
    let saturday = kst_at(2026, 9, 5, 23, 50, 0);
    let mut checkpoint = run(&root, &["krx"], &["D", "W"], saturday, &mut executor).await;
    assert_eq!(executor.calls.len(), 4);
    let frozen = serde_json::to_value(&checkpoint.denominator).unwrap();
    let work = checkpoint.frozen_work_ref.clone();
    let campaign = checkpoint.campaign_id.clone();
    checkpoint.running = true;
    checkpoint.done = 1;
    checkpoint.next_key = "krx:000001:W".into();
    checkpoint.daily_coverage.clear();
    save_update_progress(&root, &checkpoint).unwrap();
    write_master(&root, &["000001", "999999"]);
    executor.calls.clear();
    // Crash + restart after midnight with a different request.
    let sunday = kst_at(2026, 9, 6, 0, 10, 0);
    let p = run(&root, &["nxt"], &["D"], sunday, &mut executor).await;
    assert_eq!(
        executor.calls,
        ["krx:000001:W:kis", "krx:000002:D:kis", "krx:000002:W:kis"]
    );
    assert_eq!(p.campaign_id, campaign);
    assert_eq!(p.target_date, "2026-09-05");
    assert_eq!(
        p.daily_targets["krx"],
        target("2026-09-04", "catch_up", "closed")
    );
    assert_eq!(p.frozen_work_ref, work);
    assert_eq!(serde_json::to_value(&p.denominator).unwrap(), frozen);
    assert_eq!(p.venues, ["krx"]);
    assert_eq!(covered(&p, "krx:D"), "2026-09-04");
    // Legacy interrupted checkpoints (no daily_targets) keep the old bucket.
    let legacy: UpdateProgress = serde_json::from_str(
        r#"{"running":true,"target_date":"2026-09-26","campaign_id":"legacy"}"#,
    )
    .unwrap();
    assert_eq!(bucket_of(&legacy, "krx:005930:D"), "2026-09-26");
    assert_eq!(bucket_of(&legacy, "krx:005930:1m"), "2026-09-26");
    let _ = std::fs::remove_dir_all(root);
}

/// Midnight crossing: an unconfirmed Friday wait is not overwritten by the
/// closed Saturday, and is settled once Friday itself is caught up.
#[tokio::test]
async fn cal0c_midnight_crossing_keeps_unconfirmed_friday_marker_until_caught_up() {
    let root = temp_data_root("cal0c-midnight");
    let _owner = crate::series_ledger_store::test_owner(&root);
    write_master(&root, &["000001"]);
    cal0h_periods::seed_past_stored(&root, &["000001"], kst_at(2026, 9, 4, 23, 0, 0));
    set_state(&root, "krx", "20260904", "unverified");
    seed_daily_settled(&root, "krx", "2026-09-03");
    let mut executor = FixtureExecutor::default();
    let friday = run(
        &root,
        &["krx"],
        &["D", "W"],
        kst_at(2026, 9, 4, 23, 0, 0),
        &mut executor,
    )
    .await;
    assert!(executor.calls.is_empty());
    assert_eq!(friday.stopped_because, "boundary_wait_calendar");
    let waiting = marker(&root, "krx");
    assert_eq!(waiting.date, "2026-09-04");
    let after_midnight = kst_at(2026, 9, 5, 0, 10, 0);
    let saturday = run(&root, &["krx"], &["D", "W"], after_midnight, &mut executor).await;
    assert!(executor.calls.is_empty());
    assert_eq!(
        saturday.daily_targets["krx"],
        settled("2026-09-03", "closed", &["D"])
    );
    assert!(saturday.scope_blocks.contains_key("boundary:krx:W"));
    assert!(!saturday.scope_blocks.contains_key("boundary:krx:D"));
    assert_eq!(marker(&root, "krx"), waiting);
    // 수리 2: a still-unconfirmed past wait keeps its progress streak too.
    assert!(saturday.calendar_wait.contains_key("krx"));
    let local = after_midnight
        .with_timezone(&crate::util::kst_offset())
        .naive_local();
    let plan =
        crate::candle_due::BoundaryPlan::load(&root, "J", "krx", local.date(), after_midnight);
    assert!(!calendar_retry_due(
        &load_calendar_retry(&root).unwrap(),
        &plan,
        local.date(),
        local,
        retry_window("krx")
    ));
    // Friday confirms over the weekend: the next run catches it up and settles it.
    set_state(&root, "krx", "20260904", "confirmed_open");
    let p = run(
        &root,
        &["krx"],
        &["D", "W"],
        kst_at(2026, 9, 5, 16, 10, 30),
        &mut executor,
    )
    .await;
    assert_eq!(
        p.daily_targets["krx"],
        target("2026-09-04", "catch_up", "closed")
    );
    assert_eq!(executor.calls, ["krx:000001:D:kis", "krx:000001:W:kis"]);
    assert!(marker(&root, "krx").waiting_since.is_empty());
    assert!(!p.calendar_wait.contains_key("krx"));
    let _ = std::fs::remove_dir_all(root);
}

/// Month-end and year-end holidays: D catches up, M/Y settle in the same bucket.
#[tokio::test]
async fn cal0c_month_end_and_year_end_holidays() {
    for (closed, now, want_calls, want_d, want_extra) in [
        (
            "20260930",
            kst_at(2026, 9, 30, 16, 10, 30),
            vec!["krx:000001:D:kis", "krx:000001:M:kis"],
            "2026-09-29",
            vec![("krx:000001:M", "2026-09")],
        ),
        (
            "20261231",
            kst_at(2026, 12, 31, 16, 10, 30),
            vec!["krx:000001:D:kis", "krx:000001:M:kis", "krx:000001:Y:kis"],
            "2026-12-30",
            vec![("krx:000001:M", "2026-12"), ("krx:000001:Y", "2026")],
        ),
    ] {
        let root = temp_data_root("cal0c-period-end");
        let _owner = crate::series_ledger_store::test_owner(&root);
        write_master(&root, &["000001"]);
        set_state(&root, "krx", closed, "confirmed_closed");
        cal0h_periods::seed_past_stored(&root, &["000001"], now);
        let mut executor = FixtureExecutor::default();
        let p = run(&root, &["krx"], &["D", "W", "M", "Y"], now, &mut executor).await;
        assert_eq!(executor.calls, want_calls, "{closed}");
        assert_eq!(p.daily_targets["krx"], target(want_d, "catch_up", "closed"));
        assert_eq!(bucket_of(&p, "krx:000001:D"), want_d);
        for (key, bucket) in want_extra {
            assert_eq!(bucket_of(&p, key), bucket, "{closed} {key}");
        }
        assert!(p.coverage_complete);
        let _ = std::fs::remove_dir_all(root);
    }
}

/// ⑤ + middle NXT run: targets and markers are per venue.
#[tokio::test]
async fn cal0c_h4_5_venue_targets_and_middle_nxt_run_keep_krx_state() {
    let root = temp_data_root("cal0c-h4-5");
    let _owner = crate::series_ledger_store::test_owner(&root);
    write_master(&root, &["000001"]);
    write_nxt_roster(&root, "20260904", &["000001"]);
    set_state(&root, "krx", "20260904", "unverified");
    let mut executor = FixtureExecutor::default();
    // One request, two venues whose calendars disagree (NXT stays behind its
    // watermark contract: no cutover -> nxt_calendar_unready).
    let both = run(&root, &["krx", "nxt"], &["D"], fixture_now(), &mut executor).await;
    assert_eq!(
        both.daily_targets["krx"],
        target("2026-09-03", "catch_up", "wait")
    );
    assert_eq!(both.daily_targets["nxt"], target("", "none", "wait"));
    assert_eq!(executor.calls, ["krx:000001:D:kis"]);
    let krx = marker(&root, "krx");
    assert_eq!(krx.date, "2026-09-04");
    assert!(!krx.waiting_since.is_empty());
    assert_eq!(marker(&root, "nxt").date, "2026-09-04");
    // Middle NXT-only run: KRX marker, streak and settled state are untouched.
    executor.calls.clear();
    let middle = run(
        &root,
        &["nxt"],
        &["D"],
        kst_at(2026, 9, 4, 20, 30, 0),
        &mut executor,
    )
    .await;
    assert!(executor.calls.is_empty());
    assert!(!middle.daily_targets.contains_key("krx"));
    assert_eq!(covered(&middle, "krx:D"), "2026-09-03");
    assert_eq!(middle.calendar_wait["krx"], both.calendar_wait["krx"]);
    assert_eq!(marker(&root, "krx"), krx);
    // KRX confirms: its retry clears only its own marker.
    set_state(&root, "krx", "20260904", "confirmed_open");
    let p = run(&root, &["krx"], &["D"], fixture_now(), &mut executor).await;
    assert_eq!(
        p.daily_targets["krx"],
        target("2026-09-04", "today_due", "due")
    );
    assert!(marker(&root, "krx").waiting_since.is_empty());
    assert!(!marker(&root, "nxt").waiting_since.is_empty());
    // Distinct non-empty venue targets bucket each venue's D independently while
    // W/M/Y keep the evaluation date.
    let mut split = p.clone();
    split
        .daily_targets
        .insert("nxt".into(), target("2026-09-03", "catch_up", "wait"));
    assert!(coordinate_id(&split, &task("krx:000001:D")).ends_with(":krx:000001:D:2026-09-04"));
    assert!(coordinate_id(&split, &task("nxt:000001:D")).ends_with(":nxt:000001:D:2026-09-03"));
    assert!(coordinate_id(&split, &task("nxt:000001:1m")).ends_with(":nxt:000001:1m:2026-09-03"));
    assert!(coordinate_id(&split, &task("nxt:000001:W")).ends_with(":nxt:000001:W:2026-W36"));
    let _ = std::fs::remove_dir_all(root);
}

// ---------------------------------------------------------------- H6 fixtures

/// Real LS request/merge path. KIS is not wired in these fixtures: it answers
/// with a deterministic empty result unless `ReplayKis` supplies rows.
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

/// `Replay` plus a KIS supplement that commits `kis_rows` through the same
/// writer (`merge_write`) the production KIS adapter uses.
struct ReplayKis<'a> {
    ls: Replay<'a>,
    kis_rows: Vec<Candle>,
    kis_calls: usize,
}
impl UpdateExecutor for ReplayKis<'_> {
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
        if provider == UpdateProvider::Ls {
            return self.ls.execute(task, provider, target);
        }
        self.kis_calls += 1;
        Box::pin(async move {
            let rows = merge_write(
                &self.ls.0.data_root,
                &task.venue,
                &task.period,
                &task.code,
                &self.kis_rows,
            )
            .await
            .map_err(|error| classify_attempt_error(UpdateProvider::Kis, error))?;
            Ok(UpdateProviderSuccess::Complete {
                rows,
                proof_ids: vec![],
            })
        })
    }
}

fn confirmed_open_ts(
    ledger: &crate::data_integrity_ledger::MarketCalendarLedger,
    from: &str,
    through: &str,
) -> std::collections::BTreeSet<i64> {
    ledger
        .entries
        .iter()
        .filter(|e| {
            e.market == "kr"
                && e.venue == "krx"
                && e.state == crate::data_integrity_ledger::CalendarState::ConfirmedOpen
                && e.date.as_str() >= from
                && e.date.as_str() <= through
        })
        .map(|e| {
            NaiveDate::parse_from_str(&e.date, "%Y%m%d")
                .unwrap()
                .and_hms_opt(0, 0, 0)
                .unwrap()
                .and_utc()
                .timestamp()
        })
        .collect()
}

fn stored_ts(root: &str) -> std::collections::BTreeSet<i64> {
    read_candles(root, "krx", "D", "000001")
        .iter()
        .map(|c| c.ts)
        .collect()
}

/// H6 + legacy operational files: the 2026-09-26 (Sat) `_update.json` target and
/// `_calendar-retry.json` markers from C1 recover through reconcile ->
/// BoundaryPlan -> catch-up D request -> merge, with expected - actual = 0.
#[tokio::test]
async fn cal0c_h6_legacy_saturday_state_recovers_through_request_and_merge() {
    let root = temp_data_root("cal0c-h6-legacy");
    let _owner = crate::series_ledger_store::test_owner(&root);
    let rows = install_cal0_fixture(&root).await;
    // C1 shapes (field names as written by the pre-CAL-0c updater).
    let store = Path::new(&root).join("candle-store");
    std::fs::write(
        store.join("_update.json"),
        serde_json::to_vec(&serde_json::json!({
            "running": false, "target_date": "2026-09-26", "total": 0, "done": 0,
            "stopped_because": "boundary_wait_calendar", "retry_pending": true,
            "campaign_id": "kr-equity-2026-09-26-1790406600000",
            "calendar_wait": {"krx": {"since_target_date": "2026-09-05", "open_days": 14}},
            "venues": ["krx"], "periods": ["D","W","M","Y","1m"]
        }))
        .unwrap(),
    )
    .unwrap();
    std::fs::write(
        store.join("_calendar-retry.json"),
        serde_json::to_vec(&serde_json::json!({
            "krx": {"date":"2026-09-26","waiting_since":"2026-09-26T07:10:01+00:00","attempts":0,"last_stopped_because":"boundary_wait_calendar"},
            "nxt": {"date":"2026-09-25","waiting_since":"2026-09-25T11:30:01+00:00","attempts":0,"last_stopped_because":"boundary_wait_calendar"}
        }))
        .unwrap(),
    )
    .unwrap();
    let now = kst_at(2026, 9, 26, 16, 10, 30);
    let calendar = crate::data_integrity_ledger::reconcile_market_calendar(&root, now).unwrap();
    let state = |date: &str| {
        calendar
            .entries
            .iter()
            .find(|e| e.market == "kr" && e.venue == "krx" && e.date == date)
            .map(|e| e.state)
    };
    assert_eq!(
        state("20260923"),
        Some(crate::data_integrity_ledger::CalendarState::ConfirmedOpen)
    );
    let saturday = state("20260926");
    println!(
        "CAL-0c H6 ledger 20260924={:?} 20260925={:?} 20260926={saturday:?}",
        state("20260924"),
        state("20260925")
    );

    let provider = provider(&root, rows).await;
    let mut replay = Replay(&provider.state, now);
    let p = run_update_with_executor(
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
    assert_eq!(p.target_date, "2026-09-26");
    assert_eq!(p.daily_targets["krx"].date, "2026-09-23");
    assert_eq!(p.daily_targets["krx"].basis, "catch_up");
    assert_eq!((p.total, p.done, p.errors), (1, 1, 0));
    assert!(p.coverage_complete);
    let sent = provider.requests.lock().unwrap().clone();
    assert_daily_suffix_then_empty_prefix(&sent, "20260827", "20260926", "20260904");
    let expected = confirmed_open_ts(&calendar, "20260827", "20260923");
    let actual = stored_ts(&root);
    let missing: Vec<_> = expected.difference(&actual).collect();
    assert!(missing.is_empty(), "{missing:?}");
    assert_eq!(actual.difference(&expected).count(), 0);
    println!(
        "CAL-0c H6 legacy Saturday -> catch-up 2026-09-23 -> t8451 -> merge: expected={} actual={} missing={}",
        expected.len(),
        actual.len(),
        missing.len()
    );
    // Legacy markers: the KRX Saturday wait is moot once Saturday is confirmed
    // closed, otherwise it is superseded by today's own wait; NXT is untouched.
    let krx = marker(&root, "krx");
    if matches!(
        saturday,
        Some(crate::data_integrity_ledger::CalendarState::ConfirmedClosed)
    ) {
        assert!(krx.waiting_since.is_empty(), "{krx:?}");
    } else {
        assert_eq!(krx.date, "2026-09-26");
    }
    assert_eq!(marker(&root, "nxt").date, "2026-09-25");
    assert!(!marker(&root, "nxt").waiting_since.is_empty());
    // Sunday: nothing new is confirmed -> no repeated catch-up request.
    let sunday = kst_at(2026, 9, 27, 16, 10, 30);
    let mut replay = Replay(&provider.state, sunday);
    let p = run_update_with_executor(
        &root,
        vec!["krx".into()],
        vec!["D".into()],
        0,
        sunday,
        fixture_timing(),
        &mut replay,
    )
    .await
    .unwrap();
    assert_eq!(p.daily_targets["krx"].basis, "settled");
    assert_eq!(*provider.requests.lock().unwrap(), sent, "settled Sunday sends no additional page");
    provider.server.abort();
    let _ = std::fs::remove_dir_all(root);
}

/// H6 same-day boundary: at the 20:10 KRX update (after the 16:00~20:00 KRX
/// after-market) today is unconfirmed (one index row missing) -> the past confirmed
/// day is caught up while today's marker waits; 20:20 the row arrives, reconcile
/// confirms today, KR-2 retries and collects today's D.
#[tokio::test]
async fn cal0c_h6_2010_unconfirmed_then_2020_confirmed_collects_today_via_kr2() {
    let root = temp_data_root("cal0c-h6-2010");
    let _owner = crate::series_ledger_store::test_owner(&root);
    let rows = install_cal0_fixture(&root).await;
    let index = Path::new(&root).join("candle-store/index/krx/D/301.csv");
    let original = std::fs::read_to_string(&index).unwrap();
    let last = original.lines().last().unwrap().to_string();
    std::fs::write(
        &index,
        original
            .lines()
            .filter(|l| *l != last)
            .collect::<Vec<_>>()
            .join("\n")
            + "\n",
    )
    .unwrap();
    let at_2010 = kst_at(2026, 9, 23, 20, 10, 30);
    let calendar = crate::data_integrity_ledger::reconcile_market_calendar(&root, at_2010).unwrap();
    let provider = provider(&root, rows).await;
    *provider.last_date.lock().unwrap() = "20260922".into();
    let mut replay = Replay(&provider.state, at_2010);
    let first = run_update_with_executor(
        &root,
        vec!["krx".into()],
        vec!["D".into()],
        0,
        at_2010,
        fixture_timing(),
        &mut replay,
    )
    .await
    .unwrap();
    assert_eq!(
        first.daily_targets["krx"],
        target("2026-09-22", "catch_up", "wait")
    );
    assert_daily_suffix_then_empty_prefix(&provider.requests.lock().unwrap(),
        "20260824", "20260923", "20260904");
    let waiting = marker(&root, "krx");
    assert_eq!(waiting.date, "2026-09-23");
    assert!(!waiting.waiting_since.is_empty());
    assert_eq!(
        confirmed_open_ts(&calendar, "20260824", "20260923")
            .difference(&stored_ts(&root))
            .count(),
        0,
        "every date confirmed at 20:10 is stored"
    );
    let today_ts = ymd(2026, 9, 23)
        .and_hms_opt(0, 0, 0)
        .unwrap()
        .and_utc()
        .timestamp();
    assert!(!stored_ts(&root).contains(&today_ts));

    // 20:20: the missing index row arrives; reconcile confirms 09-23.
    std::fs::write(&index, &original).unwrap();
    *provider.last_date.lock().unwrap() = "99999999".into();
    let at_2020 = kst_at(2026, 9, 23, 20, 20, 0);
    let calendar = crate::data_integrity_ledger::reconcile_market_calendar(&root, at_2020).unwrap();
    let local = at_2020
        .with_timezone(&crate::util::kst_offset())
        .naive_local();
    let plan = crate::candle_due::BoundaryPlan::load(&root, "J", "krx", local.date(), at_2020);
    assert!(calendar_retry_due(
        &load_calendar_retry(&root).unwrap(),
        &plan,
        local.date(),
        local,
        retry_window("krx")
    ));
    let mut replay = Replay(&provider.state, at_2020);
    let second = run_update_with_executor(
        &root,
        vec!["krx".into()],
        vec!["D".into()],
        0,
        at_2020,
        fixture_timing(),
        &mut replay,
    )
    .await
    .unwrap();
    assert_eq!(
        second.daily_targets["krx"],
        target("2026-09-23", "today_due", "due")
    );
    let sent = provider.requests.lock().unwrap().clone();
    assert_eq!(sent.len(), 4);
    for walk in sent.chunks_exact(2) {
        assert_daily_suffix_then_empty_prefix(walk, "20260824", "20260923", "20260904");
    }
    assert!(marker(&root, "krx").waiting_since.is_empty());
    let expected = confirmed_open_ts(&calendar, "20260824", "20260923");
    assert!(expected.contains(&today_ts));
    let actual = stored_ts(&root);
    assert_eq!(expected.difference(&actual).count(), 0);
    assert_eq!(actual.difference(&expected).count(), 0);
    println!(
        "CAL-0c H6 20:10 wait -> 20:20 KR-2: expected={} actual={} missing=0",
        expected.len(),
        actual.len()
    );
    provider.server.abort();
    let _ = std::fs::remove_dir_all(root);
}

// ------------------------------------------------------- 수리 1 (Astra F01·F02)

/// F01: a partial-period campaign (1m only) never covers another period (D)
/// of the same target; each period is credited only for itself.
#[tokio::test]
async fn cal0c_f01_partial_period_run_does_not_cover_other_periods() {
    let root = temp_data_root("cal0c-f01-partial");
    let _owner = crate::series_ledger_store::test_owner(&root);
    write_master(&root, &["000001"]);
    let mut executor = FixtureExecutor::default();
    let saturday = kst_at(2026, 9, 5, 16, 10, 30);
    let minute = run(&root, &["krx"], &["1m"], saturday, &mut executor).await;
    assert_eq!(executor.calls, ["krx:000001:1m:kis"]);
    assert_eq!(covered(&minute, "krx:1m"), "2026-09-04");
    assert!(!minute.daily_coverage.contains_key("krx:D"));
    executor.calls.clear();
    let daily = run(&root, &["krx"], &["D"], saturday, &mut executor).await;
    assert_eq!(executor.calls, ["krx:000001:D:kis"]);
    assert_eq!(
        daily.daily_targets["krx"],
        target("2026-09-04", "catch_up", "closed")
    );
    // Both periods requested now: both covered -> no work, per-period record.
    executor.calls.clear();
    let both = run(&root, &["krx"], &["D", "1m"], saturday, &mut executor).await;
    assert!(executor.calls.is_empty());
    assert_eq!(
        both.daily_targets["krx"],
        settled("2026-09-04", "closed", &["D", "1m"])
    );
    let _ = std::fs::remove_dir_all(root);
}

/// F01: a catch-up whose LS and KIS attempts all fail stays pending; the next
/// campaign retries exactly the failed symbol, and a universe change reruns all.
#[tokio::test]
async fn cal0c_f01_failed_catch_up_is_retried_by_next_campaign() {
    let root = temp_data_root("cal0c-f01-failed");
    let _owner = crate::series_ledger_store::test_owner(&root);
    write_master(&root, &["000001", "000002"]);
    let mut executor = FixtureExecutor::default();
    let bad = fixture_error(
        UpdateErrorKind::Deterministic,
        "nonpositive_price",
        "rejected",
    );
    executor.push("krx:000001:D", UpdateProvider::Kis, Err(bad.clone()));
    executor.push("krx:000001:D", UpdateProvider::Kis, Err(bad.clone()));

    let saturday = kst_at(2026, 9, 5, 16, 10, 30);
    let first = run(&root, &["krx"], &["D"], saturday, &mut executor).await;
    assert!(!first.coverage_complete);
    assert!(first.retry_pending);
    assert_eq!(
        first.daily_coverage["krx:D"].pending,
        BTreeSet::from(["000001".to_string()])
    );
    executor.calls.clear();
    let second = run(&root, &["krx"], &["D"], saturday, &mut executor).await;
    assert_eq!(executor.calls, ["krx:000001:D:kis"]);
    assert_eq!(second.daily_targets["krx"].retry_periods, ["D"]);
    assert_eq!(second.denominator.as_ref().unwrap().coordinates_count, 1);
    assert!(second.daily_coverage["krx:D"].pending.is_empty());
    assert!(second.coverage_complete);
    // Same target, different frozen universe: nothing is assumed covered.
    write_master(&root, &["000001", "000002", "000003"]);
    executor.calls.clear();
    let third = run(
        &root,
        &["krx"],
        &["D"],
        kst_at(2026, 9, 6, 16, 10, 30),
        &mut executor,
    )
    .await;
    assert_eq!(
        executor.calls,
        ["krx:000001:D:kis", "krx:000002:D:kis", "krx:000003:D:kis"]
    );
    assert_eq!(third.daily_targets["krx"].basis, "catch_up");
    let _ = std::fs::remove_dir_all(root);
}

/// Writer-ledger root plus a KRX calendar whose latest confirmed trading day
/// before 2026-09-14 (Mon) is 2026-09-04 — ten days back, beyond the 7-day
/// minute window.
async fn old_target_root(
    label: &str,
) -> (
    String,
    std::sync::Arc<crate::series_ledger_store::StoreHandle>,
) {
    let root = temp_data_root(label);
    let owner = crate::series_ledger_store::test_owner(&root);
    write_master(&root, &["000001"]);
    for date in [
        "20260907", "20260908", "20260909", "20260910", "20260911", "20260914",
    ] {
        set_state(&root, "krx", date, "unverified");
    }
    use_real_writer_ledger(&root);
    let seed = ymd(2026, 9, 1)
        .and_hms_opt(0, 0, 0)
        .unwrap()
        .and_utc()
        .timestamp();
    merge_write(
        &root,
        "krx",
        "D",
        "000001",
        &[Candle::new(seed, 1.0, 1.0, 1.0, 1.0, 1.0)],
    )
    .await
    .unwrap();
    (root, owner)
}

fn minute_dates_from(first: NaiveDate, last: NaiveDate) -> Vec<String> {
    let mut out = Vec::new();
    let mut day = first;
    while day <= last {
        if !matches!(day.weekday(), Weekday::Sat | Weekday::Sun) {
            out.push(day.format("%Y%m%d").to_string());
        }
        day += Duration::days(1);
    }
    out
}

fn stored_minute_dates(root: &str) -> BTreeSet<String> {
    read_candles(root, "krx", "1m", "000001")
        .iter()
        .map(|c| {
            chrono::DateTime::from_timestamp(c.ts, 0)
                .unwrap()
                .with_timezone(&crate::util::kst_offset())
                .format("%Y%m%d")
                .to_string()
        })
        .collect()
}

/// F02: a minute catch-up target older than 7 days is inside the sent t8452
/// range and stored; a campaign resumed after midnight keeps the same range.
#[tokio::test]
async fn cal0c_f02_minute_catch_up_range_contains_old_target_and_survives_midnight_resume() {
    let (root, _owner) = old_target_root("cal0c-f02-range").await;
    let provider = provider(&root, Vec::new()).await;
    *provider.minute_dates.lock().unwrap() = minute_dates_from(ymd(2026, 8, 31), ymd(2026, 9, 14));
    let monday = kst_at(2026, 9, 14, 16, 10, 30);
    let mut replay = Replay(&provider.state, monday);
    let mut first = run_update_with_executor(
        &root,
        vec!["krx".into()],
        vec!["1m".into()],
        0,
        monday,
        fixture_timing(),
        &mut replay,
    )
    .await
    .unwrap();
    assert_eq!(
        first.daily_targets["krx"],
        target("2026-09-04", "catch_up", "wait")
    );
    assert_eq!(bucket_of(&first, "krx:000001:1m"), "2026-09-04");
    {
        let sent = provider.requests.lock().unwrap();
        assert_eq!(sent.len(), 11);
        assert_eq!(minute_request_sdate(sent.last().unwrap()), "20260904");
    }
    let stored = stored_minute_dates(&root);
    assert!(stored.contains("20260904"), "{stored:?}");
    assert!(!stored.contains("20260903"));
    assert_eq!(covered(&first, "krx:1m"), "2026-09-04");

    // Crash mid-campaign, restart after midnight: same target, same range.
    first.running = true;
    first.done = 0;
    first.next_key = "krx:000001:1m".into();
    first.daily_coverage.clear();
    save_update_progress(&root, &first).unwrap();
    let after_midnight = kst_at(2026, 9, 15, 0, 10, 0);
    let mut replay = Replay(&provider.state, after_midnight);
    let resumed = run_update_with_executor(
        &root,
        vec!["krx".into()],
        vec!["1m".into()],
        0,
        after_midnight,
        fixture_timing(),
        &mut replay,
    )
    .await
    .unwrap();
    assert_eq!(resumed.campaign_id, first.campaign_id);
    assert_eq!(resumed.daily_targets["krx"].date, "2026-09-04");
    let sent = provider.requests.lock().unwrap().clone();
    assert_eq!(sent.len(), 23);
    assert_eq!(minute_request_sdate(sent.last().unwrap()), "20260904");
    assert!(stored_minute_dates(&root).contains("20260904"));
    println!(
        "CAL-0c F02 minute target=2026-09-04 now=2026-09-14/15 sdate={} stored_dates={}",
        minute_request_sdate(&sent[1]),
        stored_minute_dates(&root).len()
    );
    provider.server.abort();
    let _ = std::fs::remove_dir_all(root);
}

/// F02: a successful minute response without any bar on the past target date
/// is not reported as covered (rows are still merged, the target stays pending).
#[tokio::test]
async fn cal0c_f02_minute_response_missing_target_date_is_not_covered() {
    let (root, _owner) = old_target_root("cal0c-f02-missing").await;
    let provider = provider(&root, Vec::new()).await;
    *provider.minute_dates.lock().unwrap() = minute_dates_from(ymd(2026, 9, 7), ymd(2026, 9, 14));
    let monday = kst_at(2026, 9, 14, 16, 10, 30);
    let error = collect_kis_fixture_at(
        &provider.state,
        "krx",
        "000001",
        "1m",
        "2026-09-04",
        true,
        None,
        monday,
        None,
    )
    .await
    .unwrap_err();
    assert!(
        format!("{error:#}").contains("target_date_missing"),
        "{error:#}"
    );
    let class = classify_attempt_error(UpdateProvider::Kis, error);
    assert_eq!(class.error_class, "provider_empty");
    assert!(stored_minute_dates(&root).contains("20260907"));
    assert_eq!(
        minute_request_sdate(provider.requests.lock().unwrap().last().unwrap()),
        "20260904"
    );
    // Today-target (no catch-up) keeps the pre-existing behaviour.
    collect_kis_fixture_at(
        &provider.state,
        "krx",
        "000001",
        "1m",
        "2026-09-14",
        true,
        None,
        monday,
        None,
    )
    .await
    .unwrap();
    assert_eq!(
        minute_request_sdate(provider.requests.lock().unwrap().last().unwrap()),
        "20260907"
    );
    provider.server.abort();
    let _ = std::fs::remove_dir_all(root);
}

// ------------------------------------------------------- 수리 2 (Astra r2 F01·F02)

/// r2 F01: a non-empty "successful" D response without the target row is not
/// coverage; the next campaign of the same target retries and, once the
/// provider recovers, stores the row and credits it (real store, loopback LS).
#[tokio::test]
async fn cal0c_r2_f01_target_row_missing_success_stays_pending_until_provider_recovers() {
    let root = temp_data_root("cal0c-r2-f01-store");
    let _owner = crate::series_ledger_store::test_owner(&root);
    let rows = install_cal0_fixture(&root).await;
    let saturday = kst_at(2026, 9, 26, 16, 10, 30);
    crate::data_integrity_ledger::reconcile_market_calendar(&root, saturday).unwrap();
    let provider = provider(&root, rows).await;
    *provider.last_date.lock().unwrap() = "20260922".into();
    let mut replay = Replay(&provider.state, saturday);
    let first = run_update_with_executor(
        &root,
        vec!["krx".into()],
        vec!["D".into()],
        0,
        saturday,
        fixture_timing(),
        &mut replay,
    )
    .await
    .unwrap();
    assert_eq!(first.daily_targets["krx"].date, "2026-09-23");
    // Two target-less attempts each exhaust their suffix + empty prefix.
    // The target still stays pending; extra page traversal is not coverage.
    assert_eq!((first.done, first.errors), (1, 1));
    let failed_requests = provider.requests.lock().unwrap().clone();
    assert_eq!(failed_requests.len(), 4);
    for walk in failed_requests.chunks_exact(2) {
        assert_daily_suffix_then_empty_prefix(walk, "20260827", "20260926", "20260904");
    }
    assert_eq!(first.fallback_counts["kis_queued"], 1);
    let entry = &first.daily_coverage["krx:D"];
    assert_eq!(entry.pending, BTreeSet::from(["000001".to_string()]));
    assert_eq!(entry.misses["000001"], 1);
    let target_ts = ymd(2026, 9, 23)
        .and_hms_opt(0, 0, 0)
        .unwrap()
        .and_utc()
        .timestamp();
    assert!(!stored_ts(&root).contains(&target_ts));

    // Provider recovers: the next campaign retries only that symbol and stores it.
    *provider.last_date.lock().unwrap() = "99999999".into();
    let sunday = kst_at(2026, 9, 27, 16, 10, 30);
    let mut replay = Replay(&provider.state, sunday);
    let second = run_update_with_executor(
        &root,
        vec!["krx".into()],
        vec!["D".into()],
        0,
        sunday,
        fixture_timing(),
        &mut replay,
    )
    .await
    .unwrap();
    assert_eq!(second.daily_targets["krx"].retry_periods, ["D"]);
    let recovered_requests = provider.requests.lock().unwrap().clone();
    assert_eq!(recovered_requests.len(), 6);
    assert_eq!(recovered_requests[..4], failed_requests);
    assert_daily_suffix_then_empty_prefix(&recovered_requests[4..],
        "20260828", "20260927", "20260904");
    assert!(stored_ts(&root).contains(&target_ts));
    assert!(second.daily_coverage["krx:D"].pending.is_empty());
    assert!(second.daily_coverage["krx:D"].misses.is_empty());
    // Covered now: the third campaign sends no additional page.
    let mut replay = Replay(&provider.state, sunday);
    let third = run_update_with_executor(
        &root,
        vec!["krx".into()],
        vec!["D".into()],
        0,
        sunday,
        fixture_timing(),
        &mut replay,
    )
    .await
    .unwrap();
    assert_eq!(third.daily_targets["krx"].basis, "settled");
    assert_eq!(*provider.requests.lock().unwrap(), recovered_requests);
    provider.server.abort();
    let _ = std::fs::remove_dir_all(root);
}

/// r2 F01 bound: a symbol whose target row never arrives (e.g. halted) is
/// retried by at most DAILY_TARGET_MAX_MISSES campaigns of that target, then
/// parked as exhausted — never credited, never rerun, others unaffected.
#[tokio::test]
async fn cal0c_r2_f01_permanent_target_miss_is_bounded_and_never_covered() {
    let root = temp_data_root("cal0c-r2-f01-bound");
    let _owner = crate::series_ledger_store::test_owner(&root);
    write_master(&root, &["000001", "000002"]);
    let mut executor = FixtureExecutor::default();
    executor.missing_target.insert("krx:000001:D".into());
    let saturday = kst_at(2026, 9, 5, 16, 10, 30);
    let mut calls = Vec::new();
    for _ in 0..DAILY_TARGET_MAX_MISSES + 1 {
        executor.calls.clear();
        let p = run(&root, &["krx"], &["D"], saturday, &mut executor).await;
        calls.push(executor.calls.clone());
        println!(
            "CAL-0c r2 bound: calls={:?} coverage={:?}",
            executor.calls, p.daily_coverage["krx:D"]
        );
    }
    // Each campaign spends the ordinary budget: LS x2 then one KIS supplement.
    let budget = ["krx:000001:D:kis", "krx:000001:D:kis"];
    assert_eq!(calls[0], [&budget[..], &["krx:000002:D:kis"]].concat());
    assert_eq!(calls[1], budget);
    assert_eq!(calls[2], budget);
    assert!(calls[3].is_empty());
    let p = current_update_progress(&root);
    let entry = &p.daily_coverage["krx:D"];
    assert!(entry.pending.is_empty());
    assert_eq!(entry.exhausted, BTreeSet::from(["000001".to_string()]));
    assert_eq!(entry.misses["000001"], DAILY_TARGET_MAX_MISSES);
    assert_eq!(p.daily_targets["krx"].basis, "settled");
    // A newer target starts fresh: the parked symbol is planned again.
    executor.calls.clear();
    set_state(&root, "krx", "20260907", "confirmed_open");
    let p = run(
        &root,
        &["krx"],
        &["D"],
        kst_at(2026, 9, 8, 16, 5, 0),
        &mut executor,
    )
    .await;
    assert_eq!(p.daily_targets["krx"].date, "2026-09-07");
    assert_eq!(
        executor.calls,
        [&budget[..], &["krx:000002:D:kis"]].concat()
    );
    let _ = std::fs::remove_dir_all(root);
}

/// r2 F02: a wait resolved by a confirmed closed day clears the progress
/// streak too, on a W-only run and on the empty-task path; a different venue's
/// wait is preserved.
#[tokio::test]
async fn cal0c_r2_f02_moot_wait_clears_progress_streak_without_daily_task() {
    for periods in [vec!["D", "W"], vec!["D"]] {
        let root = temp_data_root("cal0c-r2-f02");
        let _owner = crate::series_ledger_store::test_owner(&root);
        write_master(&root, &["000001"]);
        set_state(&root, "krx", "20260904", "unverified");
        seed_daily_settled(&root, "krx", "2026-09-03");
        let mut executor = FixtureExecutor::default();
        let friday = run(
            &root,
            &["krx"],
            &periods,
            kst_at(2026, 9, 4, 23, 0, 0),
            &mut executor,
        )
        .await;
        assert!(friday.calendar_wait.contains_key("krx"));
        assert_eq!(marker(&root, "krx").date, "2026-09-04");
        // Another venue's wait, untouched by a KRX-only campaign.
        let mut progress = current_update_progress(&root);
        progress.calendar_wait.insert(
            "nxt".into(),
            CalendarWait {
                since_target_date: "2026-09-04".into(),
                open_days: 0,
            },
        );
        save_update_progress(&root, &progress).unwrap();
        record_calendar_wait(&root, "nxt", "2026-09-04", kst_at(2026, 9, 4, 23, 0, 0)).unwrap();
        // Friday is later confirmed closed (holiday): the wait is moot.
        set_state(&root, "krx", "20260904", "confirmed_closed");
        executor.calls.clear();
        let saturday = run(
            &root,
            &["krx"],
            &periods,
            kst_at(2026, 9, 5, 16, 10, 30),
            &mut executor,
        )
        .await;
        let want: Vec<String> = if periods.contains(&"W") {
            vec!["krx:000001:W:kis".into()]
        } else {
            vec![]
        };
        assert_eq!(executor.calls, want, "{periods:?}");
        assert_eq!(saturday.daily_targets["krx"].basis, "settled");
        assert!(marker(&root, "krx").waiting_since.is_empty());
        assert!(!saturday.calendar_wait.contains_key("krx"), "{periods:?}");
        let persisted = current_update_progress(&root);
        assert!(!persisted.calendar_wait.contains_key("krx"));
        assert!(persisted.calendar_wait.contains_key("nxt"));
        assert!(!marker(&root, "nxt").waiting_since.is_empty());
        let _ = std::fs::remove_dir_all(root);
    }
}

// ------------------------------------------------------- 수리 3 (Astra r3 F01)

async fn status_and_observed(root: &str) -> (Value, Value) {
    let state = fixture_engine(root, None);
    let axum::Json(status) =
        crate::store_routes::candle_update_status(axum::extract::State(state.clone())).await;
    let axum::Json(summary) =
        crate::ingestion_observability::summary_handler(axum::extract::State(state))
            .await
            .unwrap();
    (
        status,
        summary["ingestion_observability"]["kr_incremental"].clone(),
    )
}

/// r3 F01: a stored-target gap is an unresolved, incomplete coordinate in the
/// campaign itself — status API, N7 observability summary and summary alert —
/// and it clears once the provider recovers.
#[tokio::test]
async fn cal0c_r3_target_gap_is_unresolved_in_status_and_observability() {
    let root = temp_data_root("cal0c-r3-gap");
    let _owner = crate::series_ledger_store::test_owner(&root);
    let rows = install_cal0_fixture(&root).await;
    let saturday = kst_at(2026, 9, 26, 16, 10, 30);
    crate::data_integrity_ledger::reconcile_market_calendar(&root, saturday).unwrap();
    let provider = provider(&root, rows).await;
    *provider.last_date.lock().unwrap() = "20260922".into();
    let mut replay = Replay(&provider.state, saturday);
    let p = run_update_with_executor(
        &root,
        vec!["krx".into()],
        vec!["D".into()],
        0,
        saturday,
        fixture_timing(),
        &mut replay,
    )
    .await
    .unwrap();
    assert!(!p.coverage_complete);
    assert!(p.execution_settled);
    assert_eq!(p.unresolved_count, 1);
    assert!(p.retry_pending);
    assert_eq!(p.stopped_because, "settled_with_gaps");
    assert!(p.summary_alert.is_some());
    assert_eq!(
        p.coverage_counts.get("complete_ls").copied().unwrap_or(0),
        0
    );
    // 수리 4: LS x2 (target-less success = provider_empty) -> KIS (fixture has
    // nothing) -> the existing isolated terminal state for this campaign.
    assert_eq!(p.coverage_counts["missing_terminal"], 1);
    assert_eq!(p.fallback_counts["kis_failed"], 1);
    let coordinate = p.coordinates.values().next().unwrap();
    assert_eq!(
        coordinate.coverage_state,
        UpdateCoverageState::MissingTerminal
    );
    assert_eq!(coordinate.last_error_class, "provider_empty");
    assert_eq!(coordinate.ls_attempts, 0);
    assert_eq!(coordinate.kis_attempts, 2);
    assert!(p.failures["krx:000001:D"]
        .last_error
        .contains("target_date_missing"));
    assert_eq!(coordinate.bucket_id, "2026-09-23");
    let (status, observed) = status_and_observed(&root).await;
    assert_eq!(status["coverage_complete"], false);
    assert_eq!(status["unresolved_count"], 1);
    assert_eq!(status["daily_coverage"]["krx:D"]["pending"][0], "000001");
    assert_eq!(observed["coverage_complete"], false);
    assert_eq!(observed["unresolved_count"], 1);
    assert_eq!(observed["coverage_state"], "reported_incomplete");

    // Provider recovers: the retry campaign is complete again.
    *provider.last_date.lock().unwrap() = "99999999".into();
    let sunday = kst_at(2026, 9, 27, 16, 10, 30);
    crate::data_integrity_ledger::reconcile_market_calendar(&root, sunday).unwrap();
    let mut replay = Replay(&provider.state, sunday);
    let p = run_update_with_executor(
        &root,
        vec!["krx".into()],
        vec!["D".into()],
        0,
        sunday,
        fixture_timing(),
        &mut replay,
    )
    .await
    .unwrap();
    assert!(p.coverage_complete);
    assert_eq!(p.unresolved_count, 0);
    assert!(p.summary_alert.is_none());
    let (status, observed) = status_and_observed(&root).await;
    assert_eq!(status["coverage_complete"], true);
    assert_eq!(observed["coverage_state"], "reported_complete");
    provider.server.abort();
    let _ = std::fs::remove_dir_all(root);
}

/// r3 F01: an exhausted (given-up) symbol is terminal and visibly "abandoned":
/// `missing_terminal` + `retry_exhausted` in the campaign that gives up,
/// and a `target_exhausted` scope block in later campaigns that skip it —
/// never coverage complete while that target is current.
#[tokio::test]
async fn cal0c_r3_exhausted_target_is_reported_abandoned_not_complete() {
    let root = temp_data_root("cal0c-r3-exhausted");
    let _owner = crate::series_ledger_store::test_owner(&root);
    write_master(&root, &["000001", "000002"]);
    let mut executor = FixtureExecutor::default();
    executor.missing_target.insert("krx:000001:D".into());
    let saturday = kst_at(2026, 9, 5, 16, 10, 30);
    let mut runs = Vec::new();
    for _ in 0..DAILY_TARGET_MAX_MISSES + 1 {
        runs.push(run(&root, &["krx"], &["D"], saturday, &mut executor).await);
    }
    for retrying in &runs[..2] {
        assert!(!retrying.coverage_complete);
        assert_eq!(retrying.coverage_counts["missing_terminal"], 1);
        assert_eq!(retrying.unresolved_count, 1);
        let state = retrying.coordinates.values().next().unwrap();
        assert_eq!(state.last_error_class, "provider_empty");
    }
    let gave_up = &runs[2];
    assert!(!gave_up.coverage_complete);
    assert_eq!(gave_up.unresolved_count, 1);
    assert_eq!(gave_up.coverage_counts["missing_terminal"], 1);
    assert_eq!(
        gave_up
            .coverage_counts
            .get("missing_retryable")
            .copied()
            .unwrap_or(0),
        0
    );
    let state = gave_up.coordinates.values().next().unwrap();
    assert_eq!(state.coverage_state, UpdateCoverageState::MissingTerminal);
    assert_eq!(state.last_error_class, "retry_exhausted");
    assert!(gave_up
        .alerts
        .values()
        .any(|a| a.error_class == "retry_exhausted"));
    let later = &runs[3];
    assert_eq!(later.daily_targets["krx"].basis, "settled");
    assert!(!later.coverage_complete);
    assert_eq!(later.unresolved_count, 1);
    let block = &later.scope_blocks["daily_target:krx:D"];
    assert_eq!(block.reason, "target_exhausted:date=2026-09-04,count=1");
    assert_eq!(block.proof_ids, ["000001"]);
    let (status, observed) = status_and_observed(&root).await;
    assert_eq!(status["coverage_complete"], false);
    assert_eq!(
        status["scope_blocks"]["daily_target:krx:D"]["reason"],
        "target_exhausted:date=2026-09-04,count=1"
    );
    assert_eq!(status["daily_coverage"]["krx:D"]["exhausted"][0], "000001");
    assert_eq!(observed["coverage_complete"], false);
    assert_eq!(observed["unresolved_count"], 1);
    // A newer target: the parked symbol is planned again and the block is gone.
    set_state(&root, "krx", "20260907", "confirmed_open");
    executor.missing_target.clear();
    let p = run(
        &root,
        &["krx"],
        &["D"],
        kst_at(2026, 9, 8, 16, 5, 0),
        &mut executor,
    )
    .await;
    assert!(p.scope_blocks.is_empty());
    assert!(p.coverage_complete);
    let _ = std::fs::remove_dir_all(root);
}

// ------------------------------------------------------- 수리 4 (Astra r4 F01·F02)

/// r4 F01: a target-less LS success goes through the ordinary LS retry and
/// KIS supplement; a KIS row for the target completes the coordinate. Past
/// LS rows stay merged.
#[tokio::test]
async fn cal0c_r4_f01_target_less_ls_success_is_supplemented_by_kis() {
    let root = temp_data_root("cal0c-r4-f01");
    let _owner = crate::series_ledger_store::test_owner(&root);
    let rows = install_cal0_fixture(&root).await;
    let saturday = kst_at(2026, 9, 26, 16, 10, 30);
    crate::data_integrity_ledger::reconcile_market_calendar(&root, saturday).unwrap();
    let target_ts = ymd(2026, 9, 23)
        .and_hms_opt(0, 0, 0)
        .unwrap()
        .and_utc()
        .timestamp();
    let kis_rows: Vec<Candle> = rows
        .iter()
        .map(|r| r.candle)
        .filter(|c| c.ts == target_ts)
        .collect();
    assert_eq!(kis_rows.len(), 1);
    let prior_row = rows
        .iter()
        .find(|r| {
            r.candle.ts
                == ymd(2026, 9, 22)
                    .and_hms_opt(0, 0, 0)
                    .unwrap()
                    .and_utc()
                    .timestamp()
        })
        .unwrap()
        .candle;
    merge_write(&root, "krx", "D", "000001", &[prior_row])
        .await
        .unwrap();
    let provider = provider(&root, rows).await;
    *provider.last_date.lock().unwrap() = "20260922".into();
    let mut executor = ReplayKis {
        ls: Replay(&provider.state, saturday),
        kis_rows,
        kis_calls: 0,
    };
    let p = run_update_with_executor(
        &root,
        vec!["krx".into()],
        vec!["D".into()],
        0,
        saturday,
        fixture_timing(),
        &mut executor,
    )
    .await
    .unwrap();
    assert!(
        provider.requests.lock().unwrap().is_empty(),
        "retired LS path must not be invoked"
    );
    assert_eq!(executor.kis_calls, 1);
    assert!(p.coverage_complete);
    assert_eq!(p.coverage_counts["complete_kis"], 1);
    assert_eq!(p.fallback_counts["kis_succeeded"], 1);
    let state = p.coordinates.values().next().unwrap();
    assert_eq!(state.coverage_state, UpdateCoverageState::CompleteKis);
    assert_eq!(state.ls_attempts, 0);
    let stored = stored_ts(&root);
    assert!(stored.contains(&target_ts));
    let prior = ymd(2026, 9, 22)
        .and_hms_opt(0, 0, 0)
        .unwrap()
        .and_utc()
        .timestamp();
    assert!(stored.contains(&prior), "past LS rows stay merged");
    assert!(p.daily_coverage["krx:D"].pending.is_empty());
    provider.server.abort();
    let _ = std::fs::remove_dir_all(root);
}

/// r4 F01 minute contract: a target-less minute success retries LS and then
/// settles as fallback_unsupported (no KIS call), leaving the symbol pending.
#[tokio::test]
async fn cal0c_r4_f01_minute_target_miss_keeps_kis_unsupported() {
    let root = temp_data_root("cal0c-r4-minute");
    let _owner = crate::series_ledger_store::test_owner(&root);
    write_master(&root, &["000001"]);
    let mut executor = FixtureExecutor::default();
    executor.missing_target.insert("krx:000001:1m".into());
    let p = run(
        &root,
        &["krx"],
        &["1m"],
        kst_at(2026, 9, 5, 16, 10, 30),
        &mut executor,
    )
    .await;
    assert_eq!(executor.calls, ["krx:000001:1m:kis", "krx:000001:1m:kis"]);
    assert_eq!(p.coverage_counts["missing_terminal"], 1);
    assert!(!p.coverage_complete);
    assert_eq!(
        p.daily_coverage["krx:1m"].pending,
        BTreeSet::from(["000001".to_string()])
    );
    let _ = std::fs::remove_dir_all(root);
}

/// r4 F02: a same-target re-collection that proves the store row removes the
/// symbol from exhausted/misses/pending, so a later catch-up is not blocked.
#[tokio::test]
async fn cal0c_r4_f02_recollected_symbol_leaves_exhausted() {
    let root = temp_data_root("cal0c-r4-f02");
    let _owner = crate::series_ledger_store::test_owner(&root);
    write_master(&root, &["000001", "000002"]);
    let mut executor = FixtureExecutor::default();
    executor.missing_target.insert("krx:000001:D".into());
    // today_due (Fri 21:10 KST) plans the full universe every run.
    for _ in 0..DAILY_TARGET_MAX_MISSES {
        run(&root, &["krx"], &["D"], fixture_now(), &mut executor).await;
    }
    let entry = current_update_progress(&root).daily_coverage["krx:D"].clone();
    assert_eq!(entry.exhausted, BTreeSet::from(["000001".to_string()]));
    executor.missing_target.clear();
    let p = run(&root, &["krx"], &["D"], fixture_now(), &mut executor).await;
    assert!(p.coverage_complete);
    let entry = &p.daily_coverage["krx:D"];
    assert!(entry.exhausted.is_empty(), "{entry:?}");
    assert!(entry.misses.is_empty());
    assert!(entry.pending.is_empty());
    // The following closed day: covered, no abandoned-target block.
    executor.calls.clear();
    let saturday = run(
        &root,
        &["krx"],
        &["D"],
        kst_at(2026, 9, 5, 16, 10, 30),
        &mut executor,
    )
    .await;
    assert_eq!(saturday.daily_targets["krx"].basis, "settled");
    assert!(executor.calls.is_empty());
    assert!(saturday.scope_blocks.is_empty());
    assert!(saturday.coverage_complete || saturday.total == 0);
    let _ = std::fs::remove_dir_all(root);
}

// ------------------------------------------------------- 수리 5 (Astra r5 F01)

/// LS always fails deterministically; KIS runs the real supplement adapter
/// (`update_symbol_period_kis_at`) against a loopback gateway at `now`.
struct LsFailsRealKis<'a> {
    state: &'a EngineState,
    now: chrono::DateTime<Utc>,
}
impl UpdateExecutor for LsFailsRealKis<'_> {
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
            if provider == UpdateProvider::Ls {
                return Err(fixture_error(
                    UpdateErrorKind::Deterministic,
                    "provider_empty",
                    "fixture LS has no rows",
                ));
            }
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
            .map_err(|error| classify_attempt_error(UpdateProvider::Kis, error))
        })
    }
}

/// r5 F01: a D target picked at the D-window edge (now - 30 days) stays the
/// target of a campaign resumed after midnight; after LS fails, the KIS
/// supplement requests from that target (not from the moved window start)
/// and stores it. LS D uses the same start rule.
#[tokio::test]
async fn cal0c_r5_resumed_window_edge_target_is_in_kis_supplement_range() {
    let root = temp_data_root("cal0c-r5-kis-edge");
    let owner = crate::series_ledger_store::test_owner(&root);
    write_master(&root, &["000001"]);
    crate::provider_bad_rows::tests::initialize(&root);
    // Latest confirmed trading day before Fri 2026-09-18 is Wed 2026-08-19,
    // exactly 30 days back (the default D window / lookback).
    let mut day = ymd(2026, 8, 20);
    while day <= ymd(2026, 9, 18) {
        if !matches!(day.weekday(), Weekday::Sat | Weekday::Sun) {
            set_state(
                &root,
                "krx",
                &day.format("%Y%m%d").to_string(),
                "unverified",
            );
        }
        day += Duration::days(1);
    }
    // Real writer ledger seeded by one KIS-attributed row written through the
    // real adapter (an unattributed seed would be a KIS basis mismatch).
    use_real_writer_ledger(&root);
    let seed_gateway = kis_gateway(vec!["20260803".into()]).await;
    let seed_state = fixture_engine_with_gateway(&root, None, &seed_gateway.url);
    update_symbol_period_kis_at(
        &seed_state,
        "krx",
        "000001",
        "D",
        "2026-08-03",
        kst_at(2026, 8, 10, 16, 10, 0),
        None,
    )
    .await
    .unwrap();
    seed_gateway.server.abort();
    let friday = kst_at(2026, 9, 18, 23, 50, 0);
    let mut plain = FixtureExecutor::default();
    let mut first = run(&root, &["krx"], &["D"], friday, &mut plain).await;
    assert_eq!(first.daily_targets["krx"].date, "2026-08-19");
    assert_eq!(update_window_start_at("D", friday), "20260819");
    // Crash before the coordinate ran; restart after midnight.
    first.running = true;
    first.done = 0;
    first.next_key = "krx:000001:D".into();
    first.coordinates.clear();
    first.coverage_counts.clear();
    first.execution_counts.clear();
    first.daily_coverage.clear();
    save_update_progress(&root, &first).unwrap();
    let saturday = kst_at(2026, 9, 19, 0, 10, 0);
    assert_eq!(update_window_start_at("D", saturday), "20260820");
    assert_eq!(
        update_request_start_at("D", saturday, "2026-08-19"),
        "20260819"
    );
    let gateway = kis_gateway(vec![
        "20260818".into(),
        "20260819".into(),
        "20260820".into(),
    ])
    .await;
    let state = fixture_engine_with_gateway(&root, None, &gateway.url);
    let mut executor = LsFailsRealKis {
        state: &state,
        now: saturday,
    };
    let p = run_update_with_executor(
        &root,
        vec!["krx".into()],
        vec!["D".into()],
        0,
        saturday,
        fixture_timing(),
        &mut executor,
    )
    .await
    .unwrap();
    assert_eq!(p.campaign_id, first.campaign_id);
    assert_eq!(p.daily_targets["krx"].date, "2026-08-19");
    let queries = gateway.queries.lock().unwrap().clone();
    assert_eq!(queries.len(), 1);
    assert_eq!(queries[0]["from"], "20260819");
    // 수리 6: the gateway accepts at most 30 days; the range keeps the target
    // and ends 30 days later (20260919 would be 31 days and rejected).
    assert_eq!(queries[0]["to"], "20260919");
    assert_eq!(queries[0]["period"], "D");
    let target_ts = ymd(2026, 8, 19)
        .and_hms_opt(0, 0, 0)
        .unwrap()
        .and_utc()
        .timestamp();
    assert!(stored_ts(&root).contains(&target_ts));
    // The only open item is Friday's own calendar wait (evaluation date).
    assert_eq!(p.coverage_counts["complete_kis"], 1);
    assert_eq!(
        p.scope_blocks.keys().collect::<Vec<_>>(),
        ["boundary:krx:D"]
    );
    assert_eq!(p.unresolved_count, 1);
    assert!(p.daily_coverage["krx:D"].pending.is_empty());
    println!(
        "CAL-0c r5 KIS from={} to={} target=2026-08-19",
        queries[0]["from"], queries[0]["to"]
    );
    gateway.server.abort();
    drop(owner);
    let _ = std::fs::remove_dir_all(root);
}

// KH-1 replaces the gateway span restriction; the frozen target remains covered.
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

/// 수리 6 운영 재현 보조(기본 제외): 운영 series-ledger-v2 metadata 의
/// 읽기 전용 사본(ACTIVE/OWNER/root/pages)을 `MTD_PROBE_ROOT` 에 두고
/// `--ignored` 로 실행한다. 수리 전에는 kr·us 모두 "CapacityExceeded:
/// retained memory budget", 수리 뒤에는 hash 가 나온다. 운영 경로는 읽지 않는다.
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

/// 수리 6 운영 형태: the 2026-09-27 16:39 KST manual run's state files
/// (`_update.json` evaluation date 2026-09-27 with the previous campaign's
/// `universe:listing_validity` block, `_calendar-retry.json` krx cleared /
/// nxt waiting), venues krx+nxt, periods D/W/M/Y/1m, Sunday after the
/// 9/24-25 holiday. KRX W/M/Y waits and NXT unready must not stop the KRX D
/// and minute catch-up coordinates for 2026-09-23.
#[tokio::test]
async fn cal0c_r6_production_shaped_state_plans_krx_daily_catch_up() {
    let root = temp_data_root("cal0c-r6-prod-shape");
    let _owner = crate::series_ledger_store::test_owner(&root);
    install_cal0_fixture(&root).await;
    let store = Path::new(&root).join("candle-store");
    std::fs::write(
        store.join("_update.json"),
        serde_json::to_vec(&serde_json::json!({
            "running": false, "target_date": "2026-09-27", "total": 0, "done": 0,
            "periods": ["D","W","M","Y","1m"], "venues": ["krx","nxt"],
            "stopped_because": "boundary_wait_calendar", "retry_pending": true,
            "campaign_id": "kr-equity-2026-09-27-1790494778484",
            "execution_settled": false, "coverage_complete": false,
            "daily_targets": {
                "krx": {"date":"2026-09-23","basis":"catch_up","today":"closed","settled_periods":[],"retry_periods":[]},
                "nxt": {"date":"","basis":"none","today":"wait","settled_periods":[],"retry_periods":[]}
            },
            "daily_coverage": {},
            "calendar_wait": {"nxt": {"since_target_date":"2026-09-25","open_days":0}},
            "scope_blocks": {
                "boundary:krx:W": {"scope":"boundary:krx:W","reason":"boundary_wait_calendar:calendar_incomplete","proof_ids":[]},
                "universe:listing_validity": {"scope":"universe:listing_validity","reason":"listing_validity_unavailable:CapacityExceeded: retained memory budget","proof_ids":[]},
                "venue:nxt": {"scope":"venue:nxt","reason":"roster_unavailable","proof_ids":[]}
            },
            "denominator": null, "frozen_work_ref": null
        }))
        .unwrap(),
    )
    .unwrap();
    std::fs::write(
        store.join("_calendar-retry.json"),
        br#"{"krx":{"date":"2026-09-26","waiting_since":"","attempts":0,"last_stopped_because":""},"nxt":{"date":"2026-09-27","waiting_since":"2026-09-27T07:39:38.484398249+00:00","attempts":0,"last_stopped_because":"boundary_wait_calendar"}}"#,
    )
    .unwrap();
    let now = kst_at(2026, 9, 27, 16, 39, 38);
    crate::data_integrity_ledger::reconcile_market_calendar(&root, now).unwrap();
    let mut executor = FixtureExecutor::default();
    let p = run(
        &root,
        &["krx", "nxt"],
        &["D", "W", "M", "Y", "1m"],
        now,
        &mut executor,
    )
    .await;
    assert_eq!(p.daily_targets["krx"].date, "2026-09-23");
    assert_eq!(p.daily_targets["krx"].basis, "catch_up");
    assert!(
        !p.scope_blocks.contains_key("universe:listing_validity"),
        "{:?}",
        p.scope_blocks.keys()
    );
    assert!(p.scope_blocks.contains_key("boundary:krx:W"));
    // CAL-0h runs the proved historical W beside D/minute without a weekend queue.
    assert_eq!(
        executor.calls,
        ["krx:000001:1m:kis", "krx:000001:D:kis", "krx:000001:W:kis"]
    );
    assert_eq!(p.total, 3);
    assert!(p.denominator.is_some());
    assert_eq!(bucket_of(&p, "krx:000001:D"), "2026-09-23");
    println!(
        "CAL-0c r6 prod-shape: total={} calls={:?} blocks={:?}",
        p.total,
        executor.calls,
        p.scope_blocks.keys().collect::<Vec<_>>()
    );
    let _ = std::fs::remove_dir_all(root);
}
