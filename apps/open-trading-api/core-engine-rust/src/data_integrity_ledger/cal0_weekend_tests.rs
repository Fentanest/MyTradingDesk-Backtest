//! CAL-0a exact-date rule and public reader/consumer acceptance, no services.
use super::*;
use crate::candle_expectations::tests::ordinary;
use crate::candle_expectations::{DateRange, ExpectationEngine, PeriodOutcome};
use calendar_resolver::resolve_calendar_evidence;
use weekend_rules::{make, restore};

fn publish(root: &Path, entries: Vec<MarketCalendarEntry>) {
    write_market_ledger(
        root,
        &MarketCalendarLedger {
            schema_version: 2,
            writer_revision: HOLIDAY_WRITER_REVISION.into(),
            generated_at: "2026-09-27T00:00:00Z".into(),
            entries,
        },
        calendar_contract::MAX_MARKET_BYTES,
        calendar_contract::MAX_MARKET_ENTRIES,
    )
    .unwrap();
}
fn day(s: &str) -> NaiveDate {
    NaiveDate::parse_from_str(s, "%Y%m%d").unwrap()
}
fn instant(s: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc)
}
fn rule(market: &str, venue: &str, date: &str) -> MarketCalendarEntry {
    make(market, venue, date, "20230101", "20271231").unwrap()
}

#[test]
fn cal0a_rule_rejection_matrix_even_with_rehashed_material() {
    for (m, v) in [("kr", "krx"), ("kr", "nxt"), ("us", "regular")] {
        for date in ["20260905", "20260906"] {
            let valid = rule(m, v, date);
            assert_eq!(restore(&valid).unwrap(), vec![valid.clone()]);
            for case in 0..9 {
                let mut bad = valid.clone();
                match case {
                    0 => bad.date = "20260907".into(),
                    1 => bad.venue = "unified".into(),
                    2 => bad.proof.source_refs[0] = bad.proof.source_refs[0].replace("v1|", "v2|"),
                    3 => {
                        bad.proof.source_refs[0] = bad.proof.source_refs[0].replace(
                            if m == "kr" {
                                "Asia/Seoul"
                            } else {
                                "America/New_York"
                            },
                            "UTC",
                        )
                    }
                    4 => {
                        bad.proof.source_refs[0] =
                            bad.proof.source_refs[0].replace(date, "20260912")
                    }
                    5 => bad.proof.source_row_hashes[0] = "a".repeat(64),
                    6 => bad.basis = "rule_projected".into(),
                    7 => bad.state = CalendarState::ConfirmedOpen,
                    _ => {
                        bad.proof.source_refs[0] =
                            bad.proof.source_refs[0].replace("20230101", "20261001")
                    }
                }
                if matches!(case, 2 | 3 | 4 | 8) {
                    bad.proof.source_row_hashes[0] =
                        sha256_hex(bad.proof.source_refs[0].as_bytes());
                }
                bad.proof = finalize_calendar_proof(bad.proof);
                assert!(restore(&bad).is_err(), "{m}/{v}/{date}/{case}");
            }
            let mut bad = valid;
            bad.proof.proof_id = "tampered".into();
            assert!(restore(&bad).is_err());
        }
        assert!(make(m, v, "20260907", "20230101", "20271231").is_err());
    }
}

#[test]
fn cal0a_reconcile_full_coverage_includes_cutoff_and_all_axes() {
    let root = tests::temp_root("cal0a-coverage");
    cal0_weekday_tests::install(&root);
    let mut old = read_market_calendar_inputs(root.to_str().unwrap()).unwrap();
    // A sparse retained axis still defines coverage; it never proves weekdays.
    for (m, v) in [("kr", "nxt"), ("us", "regular")] {
        let mut e = rule(m, v, "20260905");
        e.state = CalendarState::Unverified;
        e.basis = "unverified".into();
        e.source = "legacy".into();
        e.proof = calendar_proof("legacy", vec![], vec![]);
        old.entries.push(e);
    }
    publish(&root, old.entries);
    let ledger =
        reconcile_market_calendar(root.to_str().unwrap(), instant("2026-09-27T12:00:00Z")).unwrap();
    for (m, v) in [("kr", "krx"), ("kr", "nxt"), ("us", "regular")] {
        for date in ["20260905", "20260906", "20260926", "20260927"] {
            let e = ledger
                .entries
                .iter()
                .find(|e| e.market == m && e.venue == v && e.date == date)
                .unwrap();
            assert_eq!(e.state, CalendarState::ConfirmedClosed);
            assert_eq!(e.source, "calendar-rule:weekend");
            assert_eq!(e.proof.kind, weekend_rules::KIND);
            assert!(restore(e).is_ok());
        }
    }
    assert_eq!(
        ledger,
        load_market_calendar(root.to_str().unwrap()).unwrap()
    );
    assert!(
        market_date_entry(root.to_str().unwrap(), "kr", "nxt", "20260905")
            .unwrap_err()
            .to_string()
            .contains("nxt_calendar_unready")
    );
    fs::remove_dir_all(root).unwrap();
}

// Install replayable exact-date US records. Used by the WAL acceptance too.
pub(crate) fn us_provider(root: &Path, date: &str, positive: bool) -> MarketCalendarEntry {
    for provider in ["kis-us", "ls-us"] {
        let kis = provider == "kis-us";
        let rows = if positive {
            vec![serde_json::json!({"date":date,"close":"10","xymd":date,"clos":"10"})]
        } else {
            vec![]
        };
        let raw = serde_json::to_vec(&if kis {
            serde_json::json!({"rt_cd":"0","output1":{},"output2":rows})
        } else {
            serde_json::json!({"rsp_cd":"00000","g3204OutBlock":{},"g3204OutBlock1":rows})
        })
        .unwrap();
        let hash = sha256_hex(&raw);
        let reference = format!("shared/market-calendar/provider-raw/{hash}.json");
        fs::create_dir_all(root.join("shared/market-calendar/provider-raw")).unwrap();
        fs::write(root.join(&reference), raw).unwrap();
        let request = if kis {
            BTreeMap::from([
                ("FID_INPUT_DATE_1".into(), date.into()),
                ("FID_INPUT_DATE_2".into(), date.into()),
            ])
        } else {
            BTreeMap::from([("sdate".into(), date.into()), ("edate".into(), date.into())])
        };
        let record = ProviderCalendarRecord {
            schema_version: 1,
            provider: if kis { "kis" } else { "ls" }.into(),
            market: "us".into(),
            venue: "regular".into(),
            date: date.into(),
            endpoint: if kis {
                "/uapi/overseas-price/v1/quotations/inquire-daily-chartprice"
            } else {
                "/overseas-stock/chart"
            }
            .into(),
            tr: if kis { "FHKST03030100" } else { "g3204" }.into(),
            tr_cont: "N".into(),
            request_hash: sha256_hex(&serde_json::to_vec(&request).unwrap()),
            request,
            response_hash: hash,
            raw_response_ref: reference,
            schema_ok: true,
            completed: true,
            end_proof: if kis {
                "exact_date_single_page"
            } else {
                "tr_cont_n"
            }
            .into(),
            exact_positive_rows: usize::from(positive),
            rows_total: usize::from(positive),
            ..Default::default()
        };
        let path = root.join(format!(
            "shared/market-calendar/provider-cache/{provider}/{date}.json"
        ));
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, serde_json::to_vec(&record).unwrap()).unwrap();
    }
    let mut entries = BTreeMap::new();
    apply_us_provider_cache(root, &mut entries).unwrap();
    entries
        .remove(&("us".into(), "regular".into(), date.into()))
        .unwrap()
}

#[test]
fn cal0a_provider_agreement_conflict_and_reader_replay_are_order_invariant() {
    let root = tests::temp_root("cal0a-union");
    for positive in [false, true] {
        let r = rule("us", "regular", "20260905");
        let p = us_provider(&root, "20260905", positive);
        let a = resolve_calendar_evidence(vec![r.clone(), p.clone()]);
        let b = resolve_calendar_evidence(vec![p, r.clone()]);
        assert_eq!(a, b);
        assert_ne!(a.proof.proof_id, r.proof.proof_id);
        assert_eq!(
            a.state,
            if positive {
                CalendarState::Unverified
            } else {
                CalendarState::ConfirmedClosed
            }
        );
        publish(&root, vec![a.clone()]);
        assert_eq!(
            load_market_calendar(root.to_str().unwrap())
                .unwrap()
                .entries,
            vec![a]
        );
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn cal0a_weekend_conflict_cache_deleted_stays_unverified() {
    weekend_conflict_cache_changed(false);
}

#[test]
fn cal0a_weekend_conflict_cache_replaced_stays_unverified() {
    weekend_conflict_cache_changed(true);
}

fn weekend_conflict_cache_changed(replace: bool) {
    let root = tests::temp_root(if replace {
        "cal0a-cache-replaced"
    } else {
        "cal0a-cache-deleted"
    });
    let date = "20260905";
    let entry = resolve_calendar_evidence(vec![
        rule("us", "regular", date),
        us_provider(&root, date, true),
    ]);
    assert_eq!(entry.state, CalendarState::Unverified);
    publish(&root, vec![entry.clone()]);
    assert_eq!(
        load_market_calendar(root.to_str().unwrap())
            .unwrap()
            .entries,
        vec![entry]
    );
    if replace {
        // Valid closed records overwrite the same paths, but are not the
        // original open evidence bound by the published conflict proof.
        assert_eq!(
            us_provider(&root, date, false).state,
            CalendarState::ConfirmedClosed
        );
    } else {
        for provider in ["kis-us", "ls-us"] {
            fs::remove_file(root.join(format!(
                "shared/market-calendar/provider-cache/{provider}/{date}.json"
            )))
            .unwrap();
        }
    }
    let replayed = load_market_calendar(root.to_str().unwrap())
        .unwrap()
        .entries
        .remove(0);
    assert_eq!(replayed.state, CalendarState::Unverified);
    assert_eq!(replayed.proof.kind, "invalid_holiday_observation");
    assert_eq!(
        market_date_entry(root.to_str().unwrap(), "us", "regular", date)
            .unwrap_err()
            .to_string(),
        "calendar_unverified"
    );
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn cal0a_rule_projection_accepts_weekend_and_rejects_weekday_or_tampering() {
    let root = tests::temp_root("cal0a-projection-kind");
    cal0_weekday_tests::install(&root);
    let path = root.join("nxt-archiver/calendar-rule-projection.json");
    let original: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    for case in ["valid", "weekday", "tampered"] {
        let mut entry = rule("kr", "krx", "20260905");
        if case == "weekday" {
            entry.date = "20260907".into();
            entry.proof.source_refs[0] = entry.proof.source_refs[0].replace("20260905", "20260907");
            entry.proof.source_row_hashes[0] = sha256_hex(entry.proof.source_refs[0].as_bytes());
            entry.proof = finalize_calendar_proof(entry.proof);
        } else if case == "tampered" {
            entry.proof.proof_id = "tampered".into();
        }
        let mut doc = original.clone();
        doc.as_object_mut().unwrap().remove("projection_revision");
        doc["entries"] = serde_json::json!([entry.clone()]);
        doc["projection_revision"] = serde_json::json!(calendar_contract::hash(
            &[serde_json::to_vec(&doc).unwrap(), vec![b'\n']].concat()
        ));
        fs::write(&path, serde_json::to_vec(&doc).unwrap()).unwrap();
        let mut entries = BTreeMap::new();
        let result = crate::calendar_rules::collect_rule_projection(&root, &mut entries);
        if case == "valid" {
            result.unwrap();
            assert_eq!(entries.into_values().collect::<Vec<_>>(), vec![entry]);
        } else {
            assert!(result.is_err(), "{case}");
            assert!(entries.is_empty(), "{case}");
        }
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn cal0a_daily_and_wmy_remove_only_weekend_waits_nxt_watermark_stays() {
    let root = tests::temp_root("cal0a-periods");
    let mut entries = Vec::new();
    let mut d = day("20230101");
    while d <= day("20231231") {
        for (m, v) in [("kr", "krx"), ("us", "regular")] {
            let mut e = ordinary(m, v, d);
            if d.weekday().number_from_monday() >= 6 {
                e.state = CalendarState::Unverified;
                e.basis = "unverified".into();
                e.boundary_overrides = None;
            }
            entries.push(e);
        }
        d = d.succ_opt().unwrap();
    }
    let range = DateRange {
        start: day("20231231"),
        end: day("20231231"),
        as_of: instant("2024-01-02T12:00:00Z"),
    };
    for phase in 0..3 {
        publish(&root, entries.clone());
        let engine = ExpectationEngine::load(&root, 0).unwrap();
        for (s, v) in [("J", "krx"), ("regular", "regular")] {
            if phase == 1 {
                let plan = crate::candle_due::BoundaryPlan::load(
                    root.to_str().unwrap(),
                    s,
                    v,
                    range.end,
                    range.as_of,
                );
                assert!(matches!(
                    plan.decisions["D"],
                    crate::candle_due::Decision::NotExpected { .. }
                ));
            }
            for tf in ["D", "W", "M", "Y"] {
                let got = engine.expected_periods(s, v, tf, range).unwrap();
                if phase == 0 || phase == 2 && tf != "D" {
                    assert!(
                        matches!(got, PeriodOutcome::Unavailable { .. }),
                        "phase={phase} {s}/{tf}: {got:?}"
                    );
                } else if tf == "D" {
                    assert!(matches!(got, PeriodOutcome::KnownClosed { .. }));
                } else {
                    assert!(
                        matches!(got, PeriodOutcome::Available { .. }),
                        "{s}/{tf}: {got:?}"
                    );
                }
            }
        }
        for e in &mut entries {
            if phase == 0 && day(&e.date).weekday().number_from_monday() >= 6 {
                *e = rule(&e.market, &e.venue, &e.date);
            }
            if phase == 1 && e.date == "20231229" {
                e.state = CalendarState::Unverified;
                e.boundary_overrides = None;
            }
        }
    }
    entries.push(rule("kr", "nxt", "20231231"));
    publish(&root, entries);
    let p = crate::candle_due::BoundaryPlan::load(
        root.to_str().unwrap(),
        "NX",
        "nxt",
        day("20231231"),
        range.as_of,
    );
    assert!(p.wait_calendar());
    assert!(matches!(
        p.decisions["D"],
        crate::candle_due::Decision::BoundaryWaitCalendar { .. }
    ));
    assert!(!p.due("D"));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn cal0a_sunday_twenty_et_keeps_monday_daytime_minutes() {
    let root = tests::temp_root("cal0a-sunday");
    for (sunday, monday, offset) in [
        ("20260906", "20260907", "-04:00"),
        ("20261206", "20261207", "-05:00"),
    ] {
        publish(
            &root,
            vec![
                rule("us", "regular", sunday),
                ordinary("us", "regular", day(monday)),
            ],
        );
        let local = day(sunday).format("%Y-%m-%d");
        for clock in ["20:00:00", "20:30:00", "23:59:00"] {
            let at = instant(&format!("{local}T{clock}{offset}")).timestamp();
            let ctx =
                crate::us_session_authority::desk_context(root.to_str().unwrap(), "NAS", at, &[])
                    .unwrap();
            assert_eq!(
                ctx.authority.trading_date,
                Some(day(monday).format("%Y-%m-%d").to_string())
            );
            assert_eq!(ctx.authority.state, "open");
            assert_eq!(ctx.authority.active_session, Some("daytime".into()));
        }
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn cal0a_rust_go_shared_weekend_reader_parity() {
    let bundle: serde_json::Value = serde_json::from_slice(
        &fs::read(
            calendar_contract::contract_dir()
                .join("fixtures/market-calendar/weekend-rule-parity.json"),
        )
        .unwrap(),
    )
    .unwrap();
    for case in bundle["cases"].as_array().unwrap() {
        let root = tests::temp_root("cal0a-parity");
        if case["nxt_fixture"] == true {
            for dir in ["calendar-raw", "calendar-proofs"] {
                let dest = root.join("nxt-archiver").join(dir);
                fs::create_dir_all(&dest).unwrap();
                for item in fs::read_dir(
                    calendar_contract::contract_dir()
                        .join("fixtures/nxt-calendar")
                        .join(dir),
                )
                .unwrap()
                {
                    let item = item.unwrap();
                    fs::copy(item.path(), dest.join(item.file_name())).unwrap();
                }
            }
        }
        for (path, raw) in case["files"].as_object().unwrap() {
            let path = root.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, raw.as_str().unwrap()).unwrap();
        }
        let e: MarketCalendarEntry = serde_json::from_value(case["entry"].clone()).unwrap();
        let got =
            calendar_resolver::replay_holiday_entry(&root, &e, HOLIDAY_WRITER_REVISION).unwrap();
        if case["expected"].is_null() {
            assert_eq!(got.state, CalendarState::Unverified, "{}", case["id"]);
            assert_eq!(got.proof.kind, "invalid_holiday_observation");
        } else {
            let expected: MarketCalendarEntry =
                serde_json::from_value(case["expected"].clone()).unwrap();
            assert_eq!(got, expected, "{}", case["id"]);
        }
        fs::remove_dir_all(root).unwrap();
    }
}

#[test]
fn cal0a_horizon_uses_market_local_today_not_process_tz() {
    let root = tests::temp_root("cal0a-local-horizon");
    publish(
        &root,
        vec![
            rule("kr", "krx", "20260905"),
            rule("us", "regular", "20260905"),
        ],
    );
    let mut acc = CalendarAccumulator::default();
    weekend_rules::collect(&root, instant("2026-09-27T00:00:00Z"), &mut acc).unwrap();
    let entries = acc.finalize();
    assert!(entries.contains_key(&("kr".into(), "krx".into(), "20260927".into())));
    assert!(entries.contains_key(&("us".into(), "regular".into(), "20260926".into())));
    assert!(!entries.contains_key(&("us".into(), "regular".into(), "20260927".into())));
    fs::remove_dir_all(root).unwrap();
}
