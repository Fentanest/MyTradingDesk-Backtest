// U28-A synthetic WAL/reconcile/coverage fixture; no production raw access.
#[test]
fn u28a_holiday_label_reconcile_replay_and_coverage() {
    use crate::candle_expectations::{
        tests::{ordinary, period_calendar},
        CalendarState,
    };
    use crate::data_integrity_ledger as ledger;
    let root = std::env::temp_dir().join(format!(
        "u28a-{}-{}",
        std::process::id(),
        Utc::now().timestamp_nanos_opt().unwrap()
    ));
    let root_s = root.to_str().unwrap();
    let owner = crate::series_ledger_store::test_owner(&root);
    n7s9_2g_write(root.join("shared/catalog/kr/symbols.json"), b"[]");
    n7s9_2g_write(root.join("shared/catalog/us/symbols.json"), b"[]");
    let store_ref = "candle-store/krx/W/005930.csv";
    let path = root.join(store_ref);
    let monday = NaiveDate::from_ymd_opt(2026, 9, 7).unwrap();
    let now = chrono::DateTime::parse_from_rfc3339("2026-09-13T12:00:00Z")
        .unwrap()
        .with_timezone(&Utc);
    let mut calendar = n7s9_2g_calendar(&[]);
    calendar.entries = period_calendar("20260907", "20260913")
        .0
        .into_values()
        .map(|e| {
            if e.date == "20260907" {
                let mut e = e;
                e.state = CalendarState::ConfirmedClosed;
                e
            } else if e.state.is_open() {
                ordinary(
                    &e.market,
                    &e.venue,
                    NaiveDate::parse_from_str(&e.date, "%Y%m%d").unwrap(),
                )
            } else {
                e
            }
        })
        .collect();
    n7s9_2g_write(
        root.join("shared/market-calendar/market-ledger.json"),
        &serde_json::to_vec(&calendar).unwrap(),
    );
    let raw = "holiday-Monday original label";
    let rows = crate::candle_provenance::attribute_with(
        root_s,
        store_ref,
        &[crate::candle::Candle::new(
            monday.and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp(),
            100.,
            110.,
            90.,
            105.,
            1000.,
        )],
        "W",
        vec![crate::candle_ingestion::ProviderProof {
            provider: "kis".into(),
            endpoint_tr: "FHKST03010100".into(),
            request_date_start: "20260907".into(),
            request_date_end: "20260913".into(),
            response_hash: crate::candle_csv::sha(raw.as_bytes()),
            raw_response: raw.into(),
            ..Default::default()
        }],
    )
    .unwrap();
    let expected_hash = sha(rows[0].row_hash.as_bytes());
    let permit = owner.try_legacy_write().unwrap();
    crate::candle_wal::test_committed_unapplied(&permit, root_s, &path, &rows).unwrap();
    crate::candle_wal::recover_coordinate(&permit, root_s, &path).unwrap();
    drop(permit);
    let original_csv = std::fs::read(&path).unwrap();
    let read_legacy = || {
        serde_json::from_slice::<ledger::SeriesDateLedger>(
            &std::fs::read(root.join("candle-ingestion/series-date-ledger.json")).unwrap(),
        )
        .unwrap()
    };
    let legacy = read_legacy().series.remove(0);
    assert_eq!(legacy.dates.len(), 1);
    assert_eq!(legacy.dates[0].trading_date, "20260907");
    assert_eq!(legacy.dates[0].state, ledger::SeriesDateState::Complete);
    assert_eq!(legacy.dates[0].observed_rows_hash, expected_hash);
    ledger::reconcile_recent_series(
        root_s,
        &calendar,
        &[],
        now + chrono::Duration::days(25),
        ledger::ReconcileLimits {
            max_series: 10,
            max_bytes: 1_000_000,
            max_entries: 100,
            max_wall_seconds: 60,
        },
    )
    .unwrap();
    let reconciled = read_legacy().series.remove(0);
    assert_eq!(reconciled.eligibility.eligibility_start_date, "20260908");
    assert_eq!(reconciled.dates.len(), 1);
    assert_eq!(reconciled.dates[0].observed_rows_hash, expected_hash);
    assert_eq!(reconciled.dates[0].state, ledger::SeriesDateState::Complete);
    // A committed legacy image must map identically when replayed into v2.
    let permit = owner.try_legacy_write().unwrap();
    crate::candle_wal::test_committed_unapplied(&permit, root_s, &path, &rows).unwrap();
    drop(permit);
    drop(owner);
    let owner = n7s9_2g_activate_period_store(&root, &[], "W");
    crate::candle_wal::recover_all(root_s).unwrap();
    let view = owner.try_read_view().unwrap();
    let replayed = view.coordinate(store_ref).unwrap().envelope.logical.clone();
    assert_eq!(replayed.dates.len(), 1);
    assert_eq!(replayed.dates[0].trading_date, legacy.dates[0].trading_date);
    assert_eq!(replayed.dates[0].state, legacy.dates[0].state);
    assert_eq!(replayed.dates[0].expected, legacy.dates[0].expected);
    assert_eq!(replayed.dates[0].observed_rows_hash, expected_hash);
    assert_eq!(
        replayed.dates[0].calendar_proof_id,
        legacy.dates[0].calendar_proof_id
    );
    drop(view);
    let permit = owner.try_new_write().unwrap();
    crate::candle_wal::commit_new(&permit, root_s, &path, &rows).unwrap();
    drop(permit);
    assert_eq!(std::fs::read(&path).unwrap(), original_csv);
    let view = owner.try_read_view().unwrap();
    assert_eq!(
        view.coordinate(store_ref).unwrap().envelope.logical.dates,
        replayed.dates
    );
    let mut member = n7s9_2g_member("2026-09-07");
    member.timeframe = "W".into();
    member.bucket_id = "2026-W37".into();
    member.store_ref = store_ref.into();
    let engine = crate::candle_expectations::ExpectationEngine::with_calendar(
        crate::candle_expectations::LedgerCalendar::from_ledger(
            &root,
            crate::calendar_contract::Contract::load().unwrap(),
            &calendar,
        )
        .unwrap(),
        &crate::calendar_contract::contract_dir(),
        0,
    )
    .unwrap();
    member._boundary = Some(crate::candle_due::Decision::from_outcome(
        engine
            .expected_periods(
                "J",
                "krx",
                "W",
                crate::candle_expectations::DateRange {
                    start: monday,
                    end: monday,
                    as_of: now,
                },
            )
            .unwrap(),
    ));
    let (_, coverage) = evidence(root_s, &member, Some(&view), &mut 0);
    assert_eq!(coverage["coverage_complete"], true, "{coverage}");
    let mut hole = calendar.clone();
    hole.entries.retain(|e| e.date != "20260909");
    let (_, coverage) = evidence(root_s, &member, Some(&view), &mut 0);
    assert_eq!(coverage["coverage_complete"], true);
    assert_eq!(coverage["reason"], Value::Null);
    // Calendar holes do not change received rows or their processing state.
    let unavailable =
        ledger::project_wal_coordinate_with_calendar(root_s, store_ref, None, &rows, None, &hole)
            .unwrap();
    assert!(!unavailable.dates[0].expected);
    assert_eq!(unavailable.dates[0].state, ledger::SeriesDateState::Complete);
    assert_eq!(
        unavailable.dates[0].calendar_proof_id,
        ""
    );
    // Existing Friday Retry slots collapse into the same canonical bucket
    // under both the normal and F2 replacement projection entrance.
    let mut old = legacy.clone();
    old.dates[0].trading_date = "20260911".into();
    old.dates.push(legacy.dates[0].clone());
    let normal = ledger::project_wal_coordinate_with_calendar(
        root_s,
        store_ref,
        Some(old.clone()),
        &rows,
        None,
        &calendar,
    )
    .unwrap();
    let replaced = ledger::project_wal_image_with_calendar(
        root_s,
        store_ref,
        Some(old),
        &rows,
        None,
        &calendar,
        true,
    )
    .unwrap();
    assert_eq!(normal.dates, legacy.dates);
    assert_eq!(replaced.dates, normal.dates);
    let duplicate = ledger::project_wal_coordinate_with_calendar(
        root_s,
        store_ref,
        None,
        &[rows[0].clone(), rows[0].clone()],
        None,
        &calendar,
    )
    .unwrap();
    assert_eq!(duplicate.dates[0].state, ledger::SeriesDateState::Complete);
    assert_eq!(duplicate.dates[0].observed_rows,2); // Supplied projection observations, not read permission.
    // The real writer normalizes an identical provider replay to one physical bar.
    let permit=crate::series_ledger_store::runtime_write(root_s).unwrap();
    crate::candle_wal::merge_runtime(&permit,root_s,&path,
        vec![rows[0].clone(),rows[0].clone()],"W",crate::candle_wal::MergeMode::Upsert).unwrap();
    drop(permit);
    let saved=crate::candle_csv::read(&path).unwrap();
    assert_eq!(saved.len(),1);
    assert_eq!(saved[0].candle,rows[0].candle);
    let published=owner.try_read_view().unwrap().coordinate(store_ref).unwrap().envelope.logical;
    assert_eq!(published.dates[0].observed_rows,1);
    assert_eq!(published.dates[0].state,ledger::SeriesDateState::Complete);

    drop(view);
    drop(owner);
    std::fs::remove_dir_all(root).unwrap();
}

// F1 regressions adapted from Opus X1/X2/X2b/X5/X6; synthetic authority only.
fn u28a_f1_calendar() -> crate::data_integrity_ledger::MarketCalendarLedger {
    use crate::candle_expectations::tests::{ordinary, period_calendar};
    let mut calendar = n7s9_2g_calendar(&[]);
    calendar.entries = period_calendar("20260831", "20260913")
        .0
        .into_values()
        .map(|e| {
            if e.state.is_open() {
                ordinary(
                    &e.market,
                    &e.venue,
                    NaiveDate::parse_from_str(&e.date, "%Y%m%d").unwrap(),
                )
            } else {
                e
            }
        })
        .collect();
    calendar
}

fn u28a_f1_rows(root: &Path, coordinate: &str, dates: &[&str]) -> Vec<crate::candle_csv::Row> {
    crate::candle_provenance::attribute_with(
        root.to_str().unwrap(),
        coordinate,
        &dates
            .iter()
            .map(|date| {
                crate::candle::Candle::new(
                    NaiveDate::parse_from_str(date, "%Y%m%d")
                        .unwrap()
                        .and_hms_opt(0, 0, 0)
                        .unwrap()
                        .and_utc()
                        .timestamp(),
                    100.,
                    110.,
                    90.,
                    105.,
                    1000.,
                )
            })
            .collect::<Vec<_>>(),
        if coordinate.contains("/W/") { "W" } else { "D" },
        vec![crate::candle_ingestion::ProviderProof {
            provider: "kis".into(),
            endpoint_tr: "FHKST03010100".into(),
            request_date_start: "20260831".into(),
            request_date_end: "20260913".into(),
            raw_response: "u28a-f1 synthetic rows".into(),
            response_hash: crate::candle_csv::sha(b"u28a-f1 synthetic rows"),
            ..Default::default()
        }],
    )
    .unwrap()
}

#[test]
fn u28a_f1_unavailable_bucket_does_not_block_wal_image() {
    use crate::{candle_expectations::CalendarState, data_integrity_ledger as ledger};
    let root = std::env::temp_dir().join(format!("u28a-f1-wal-{}", crate::candle_wal::tx_id()));
    let _owner = crate::series_ledger_store::test_owner(&root);
    let root_s = root.to_str().unwrap();
    let coordinate = "candle-store/krx/W/005930.csv";
    let calendar = u28a_f1_calendar();
    let rows = u28a_f1_rows(&root, coordinate, &["20260831", "20260907"]);
    let old = ledger::project_wal_coordinate_with_calendar(
        root_s, coordinate, None, &rows, None, &calendar,
    )
    .unwrap();
    // X1's two reported sources of the same historical calendar hole.
    for absent in [true, false] {
        let mut hole = calendar.clone();
        if absent {
            hole.entries.retain(|e| e.date != "20260902");
        } else {
            for e in hole.entries.iter_mut().filter(|e| e.date == "20260902") {
                e.state = CalendarState::RuleProjectedClosed;
            }
        }
        let result = ledger::project_wal_coordinate_with_calendar(
            root_s,
            coordinate,
            Some(old.clone()),
            &rows,
            None,
            &hole,
        )
        .unwrap();
        assert_eq!(result.dates.len(), 2);
        assert_eq!(result.dates[0].state, ledger::SeriesDateState::Complete);
        assert!(!result.dates[0].expected);
        assert_eq!(
            result.dates[0].calendar_proof_id,
            ""
        );
        assert_eq!(result.dates[1], old.dates[1]);
    }
    // X6: missing NXT cutover remains unavailable without rejecting storage.
    let coordinate = "candle-store/nxt/W/005930.csv";
    let rows = u28a_f1_rows(&root, coordinate, &["20260831"]);
    let result = ledger::project_wal_coordinate_with_calendar(
        root_s, coordinate, None, &rows, None, &calendar,
    )
    .unwrap();
    assert!(!result.dates[0].expected);
    assert_eq!(result.dates[0].state, ledger::SeriesDateState::Complete);
    assert_eq!(
        result.dates[0].calendar_proof_id,
        ""
    );
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn u28a_f1_current_bucket_does_not_block_bootstrap_or_reconcile() {
    use crate::{candle_expectations::CalendarState, data_integrity_ledger as ledger};
    let root =
        std::env::temp_dir().join(format!("u28a-f1-reconcile-{}", crate::candle_wal::tx_id()));
    let owner = crate::series_ledger_store::test_owner(&root);
    let root_s = root.to_str().unwrap();
    n7s9_2g_write(
        root.join("shared/catalog/kr/symbols.json"),
        br#"[{"code":"005930"}]"#,
    );
    n7s9_2g_write(root.join("shared/catalog/us/symbols.json"), b"[]");
    let mut calendar = u28a_f1_calendar();
    for e in calendar
        .entries
        .iter_mut()
        .filter(|e| e.market == "kr" && e.date == "20260907")
    {
        e.state = CalendarState::ConfirmedClosed;
        e.boundary_overrides = None;
    }
    n7s9_2g_write(
        root.join("shared/market-calendar/market-ledger.json"),
        &serde_json::to_vec(&calendar).unwrap(),
    );
    for (coordinate, dates) in [
        (
            "candle-store/krx/W/005930.csv",
            vec!["20260831", "20260907"],
        ),
        ("candle-store/krx/D/005930.csv", vec!["20260904"]),
        ("candle-store/us/D/AAPL.csv", vec!["20260904"]),
    ] {
        let rows = u28a_f1_rows(&root, coordinate, &dates);
        // Reconcile recognizes attributed rows only after their WAL is applied.
        let permit = owner.try_legacy_write().unwrap();
        crate::candle_wal::test_committed_unapplied(&permit, root_s, &root.join(coordinate), &rows)
            .unwrap();
        crate::candle_wal::recover_coordinate(&permit, root_s, &root.join(coordinate)).unwrap();
    }
    // Simulate NoStore bootstrap with the committed synthetic CSVs retained.
    std::fs::remove_file(root.join("candle-ingestion/series-date-ledger.json")).unwrap();
    let limits = || ledger::ReconcileLimits {
        max_series: 10,
        max_bytes: 1_000_000,
        max_entries: 100,
        max_wall_seconds: 60,
    };
    let monday = chrono::DateTime::parse_from_rfc3339("2026-09-07T03:00:00Z")
        .unwrap()
        .with_timezone(&Utc);
    let check = || {
        let result: ledger::SeriesDateLedger = serde_json::from_slice(
            &std::fs::read(root.join("candle-ingestion/series-date-ledger.json")).unwrap(),
        )
        .unwrap();
        assert!(result.scan_complete);
        assert_eq!(result.series.len(), 3);
        let weekly = result.series.iter().find(|s| s.timeframe == "W").unwrap();
        let old = weekly
            .dates
            .iter()
            .find(|d| d.trading_date == "20260831")
            .unwrap();
        assert_eq!(old.state, ledger::SeriesDateState::Complete);
        let current = weekly
            .dates
            .iter()
            .find(|d| d.trading_date == "20260907")
            .unwrap();
        assert!(!current.expected);
        assert_eq!(current.state, ledger::SeriesDateState::Complete);
        for daily in result.series.iter().filter(|s| s.timeframe == "D") {
            let date = daily
                .dates
                .iter()
                .find(|d| d.trading_date == "20260904")
                .unwrap();
            assert_eq!(date.state, ledger::SeriesDateState::Complete);
        }
    };
    ledger::bootstrap_recent_series(root_s, &calendar, &[], monday, limits()).unwrap();
    check();
    // X2b: the trading Tuesday still has only a rule-projected open entry.
    for e in calendar
        .entries
        .iter_mut()
        .filter(|e| e.market == "kr" && e.date == "20260908")
    {
        e.state = CalendarState::RuleProjectedOpen;
    }
    let tuesday = monday + chrono::Duration::days(1);
    ledger::reconcile_recent_series(root_s, &calendar, &[], tuesday, limits()).unwrap();
    check();
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn u28a_f1_tuesday_wal_label_maps_to_monday_bucket() {
    use crate::{candle_expectations::CalendarState, data_integrity_ledger as ledger};
    let root = std::env::temp_dir().join(format!("u28a-f1-label-{}", crate::candle_wal::tx_id()));
    let _owner = crate::series_ledger_store::test_owner(&root);
    let mut calendar = u28a_f1_calendar();
    for e in calendar
        .entries
        .iter_mut()
        .filter(|e| e.market == "kr" && e.date == "20260907")
    {
        e.state = CalendarState::ConfirmedClosed;
        e.boundary_overrides = None;
    }
    let coordinate = "candle-store/krx/W/005930.csv";
    let rows = u28a_f1_rows(&root, coordinate, &["20260908"]);
    let result = ledger::project_wal_coordinate_with_calendar(
        root.to_str().unwrap(),
        coordinate,
        None,
        &rows,
        None,
        &calendar,
    )
    .unwrap();
    assert_eq!(result.dates.len(), 1);
    assert_eq!(result.dates[0].trading_date, "20260907");
    assert_eq!(result.dates[0].state, ledger::SeriesDateState::Complete);
    assert_eq!(
        result.dates[0].observed_rows_hash,
        sha(rows[0].row_hash.as_bytes())
    );
    std::fs::remove_dir_all(root).unwrap();
}
