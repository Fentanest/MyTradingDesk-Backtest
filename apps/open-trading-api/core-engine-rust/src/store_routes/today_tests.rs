//! U11 deterministic calendar/raw fixtures. These tests never construct an
//! EngineState, start workers, or contact a provider. Old 3m is not an OHLCV oracle.
//! The Sources argument bundle preserves the same fixture expressions and flags.
use super::today::*;
use crate::candle_expectations::{
    tests::{ordinary, MemoryCalendar},
    *,
};
use crate::{candle::Candle, candle_store};
use chrono::{DateTime, NaiveDate, TimeZone, Utc};
use serde_json::{json, Value};
use std::{fs, path::PathBuf};

fn day() -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 9, 4).unwrap()
}
fn clock(time: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(&format!("2026-09-04T{time}+09:00"))
        .unwrap()
        .with_timezone(&Utc)
}
fn calendar() -> MemoryCalendar {
    let mut c = MemoryCalendar::default();
    for v in ["krx", "nxt"] {
        c.0.insert(("kr".into(), v.into(), day()), ordinary("kr", v, day()));
    }
    c
}
fn engine(c: MemoryCalendar) -> ExpectationEngine<MemoryCalendar> {
    ExpectationEngine::with_calendar(c, &crate::calendar_contract::contract_dir(), 0).unwrap()
}
fn grid(m: &str) -> (LiveSlots, LiveSlots) {
    let e = engine(calendar());
    (
        e.expected_live_slots(m, day(), "3m").unwrap(),
        e.expected_live_slots(m, day(), "1m").unwrap(),
    )
}
fn input(slot: &Slot) -> Input {
    Input {
        candle: Candle::new(slot.ts_end, 100., 103., 99., 102., 10.),
        source: "ls_fixture".into(),
        generation_id: Some("actual-fixture-generation".into()),
        end_label: true,
        observed_until: Some(slot.ts_end),
        complete: true,
        acquired_at: None,
    }
}
fn packet(m: &str, at: DateTime<Utc>) -> Value {
    let (g, s) = grid(m);
    let v = match m {
        "J" => "krx",
        "NX" => "nxt",
        _ => "unified",
    };
    project(
        "005930",
        v,
        at,
        &g,
        &s,
        Sources {
            inputs: s
                .slots
                .iter()
                .filter(|s| s.ts_end <= at.timestamp())
                .map(input)
                .collect(),
            generation: json!({"store":[],"provider":[{"venue":v,"generation_id":"fixture-generation"}],"feed":[]}),
            failed: false,
            incomplete: false,
        },
    )
}

#[test]
fn today_closed_bucket_preserves_partial_and_conflict_free_values() {
    let (grid, source_grid) = grid("J");
    let bucket = grid
        .slots
        .iter()
        .find(|slot| slot.ts == clock("09:00:00").timestamp())
        .unwrap();
    let constituents: Vec<_> = source_grid
        .slots
        .iter()
        .filter(|slot| slot.ts >= bucket.ts && slot.ts < bucket.ts_end)
        .collect();
    assert_eq!(constituents.len(), 3);
    let as_of = clock("09:04:00");
    let fresh = clock("09:03:50");
    let stale = clock("09:03:30");

    for (case, missing, conflict, expected_bar, expected_stale) in [
        ("complete_fresh", false, false, true, false),
        ("complete_one_stale", false, false, true, true),
        ("missing_one_stale", true, false, true, true),
        ("conflict_one_stale", false, true, true, true),
    ] {
        let mut inputs: Vec<_> = constituents
            .iter()
            .enumerate()
            .filter(|(index, _)| !missing || *index != 1)
            .map(|(index, slot)| {
                let mut row = input(slot);
                row.candle.volume = (index as f64 + 1.) * 10.;
                row.acquired_at = Some(if case == "complete_fresh" || index != 0 {
                    fresh
                } else {
                    stale
                });
                row
            })
            .collect();
        if conflict {
            let mut duplicate = input(constituents[1]);
            duplicate.candle.close = 101.;
            duplicate.acquired_at = Some(fresh);
            inputs.push(duplicate);
        }
        let result = project(
            "005930",
            "krx",
            as_of,
            &grid,
            &source_grid,
            Sources {
                inputs,
                generation: json!({}),
                failed: false,
                incomplete: false,
            },
        );
        let bar = result["candles"]
            .as_array()
            .unwrap()
            .iter()
            .find(|bar| bar["ts"] == bucket.ts);
        assert_eq!(bar.is_some(), expected_bar, "{case}");
        if let Some(bar) = bar {
            assert_eq!(bar["volume"], if missing || conflict { 40.0 } else { 60.0 }, "{case}");
            assert_eq!((bar["open"].as_f64(),bar["high"].as_f64(),bar["low"].as_f64(),bar["close"].as_f64()),(Some(100.),Some(103.),Some(99.),Some(102.)));
            assert_eq!(bar["stale"], expected_stale, "{case}");
            assert_eq!(
                bar["finality"],
                if expected_stale { "forming" } else { "final" },
                "{case}"
            );
            assert_eq!(
                bar["capture_coverage"],
                if expected_stale {
                    "partial"
                } else {
                    "complete"
                },
                "{case}"
            );
        }
        assert_eq!(
            result["coverage"]["observed_count"],
            if case == "complete_fresh" { 1 } else { 0 },
            "{case}"
        );
        if missing || conflict {
            assert!(
                result["coverage"]["missing_slots"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|slot| slot["ts"] == bucket.ts
                        && slot["reason"] == "missing_required_source_slot"),
                "{case}"
            );
        }
        if conflict {
            assert!(
                result["coverage"]["rejected_rows"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|row| row["reason"] == "source_conflict"),
                "{case}"
            );
        }
    }
}

#[test]
fn today_preserves_provider_zero_volume_prices_without_relaxing_bad_positive_volume() {
    let (g,s) = grid("J");
    let mut row = input(&s.slots[0]);
    row.candle = Candle::new(row.candle.ts,102235.,102235.,102235.,102250.,0.);
    let packet = |row| project("005930","krx",clock("09:04:00"),&g,&s,Sources {inputs:vec![row],generation:json!({}),failed:false,incomplete:false});
    let accepted = packet(row.clone());
    assert_eq!(accepted["candles"].as_array().unwrap().len(),1);
    assert_eq!(accepted["candles"][0]["close"],102250.);
    assert_eq!(accepted["candles"][0]["volume"],0.);
    row.candle.volume = 1.;
    let rejected = packet(row);
    assert_eq!(rejected["candles"],json!([]));
    assert_eq!(rejected["coverage"]["rejected_rows"][0]["reason"],"invalid_ohlcv");
}

#[tokio::test(start_paused = true)]
async fn n13_u11_repair_actual_provider_conflicts_reach_projection() {
    let (g, s) = grid("J");
    for (scenario, expected_rows, expected_bars) in [("equal", 3, 1), ("conflict", 4, 1)] {
        let walk = crate::ls_rest::n13_u11_repair_walk_fixture(0, Default::default(), scenario)
            .await
            .unwrap();
        assert_eq!(walk.rows.len(), expected_rows);
        assert_eq!(walk.pages, 1);
        let inputs = walk
            .rows
            .iter()
            .map(|c| Input {
                candle: *c,
                source: "ls_fixture".into(),
                generation_id: Some(walk.generation_id.clone()),
                end_label: true,
                observed_until: Some(c.ts),
                complete: true,
                acquired_at: None,
            })
            .collect();
        let p = project(
            "005930",
            "krx",
            clock("09:03:00"),
            &g,
            &s,
            Sources {
                inputs,
                generation: json!({"store":[],"provider":[{"venue":"krx","generation_id":walk.generation_id}],"feed":[]}),
                failed: false,
                incomplete: false,
            },
        );
        assert_eq!(p["candles"].as_array().unwrap().len(), expected_bars);
        if scenario == "conflict" {
            let bar = &p["candles"][0];
            // The conflicting 09:01 end-labelled pair is isolated. Only the
            // 09:02 and 09:03 provider rows contribute (10 + 10).
            assert_eq!(bar["volume"],20.);
            assert_eq!((bar["open"].as_f64(),bar["high"].as_f64(),bar["low"].as_f64(),bar["close"].as_f64()),(Some(100.),Some(103.),Some(99.),Some(102.)));
            assert!(p["coverage"]["rejected_rows"]
                .as_array()
                .unwrap()
                .iter()
                .any(|r| r["reason"] == "source_conflict"));
            assert_eq!(p["day_final"], false);
        }
        println!(
            "{scenario}: walker rows={expected_rows}, projected bars={expected_bars}, coverage={}",
            p["coverage_status"]
        );
    }
    let at = clock("11:00:00");
    let raw = crate::series_fetch::n13_u11_repair_cached_fixture(at).await;
    let inputs = raw
        .rows
        .iter()
        .map(|c| Input {
            candle: *c,
            source: "ls_fixture".into(),
            generation_id: raw.generation_id.clone(),
            end_label: true,
            observed_until: Some(c.ts),
            complete: true,
            acquired_at: None,
        })
        .collect();
    let p = project(
        "005930",
        "krx",
        at,
        &g,
        &s,
        Sources {
            inputs,
            generation: json!({"store":[],"provider":[{"venue":"krx","generation_id":raw.generation_id}],"feed":[]}),
            failed: true,
            incomplete: true,
        },
    );
    assert_eq!(p["candles"].as_array().unwrap().len(), 1);
    assert_eq!(p["coverage_status"], "partial");
    assert_eq!(p["day_final"], false);
    assert_eq!(p["coverage"]["observed_count"], 1);
    assert!(!p["coverage"]["missing_slots"]
        .as_array()
        .unwrap()
        .is_empty());
    println!("timeout actual walker→cache→project: retained_bar=1 coverage=partial observed=1 missing>0 day_final=false");
}

#[test]
fn n13_u11_live_grid_preserves_calendar_basis() {
    let mut c = calendar();
    let key = ("kr".into(), "nxt".into(), day());
    c.0.get_mut(&key).unwrap().state = CalendarState::RuleProjectedOpen;
    c.0.get_mut(&key).unwrap().basis = "rule_projected".into();
    let e = engine(c.clone());
    let live = e.expected_live_slots("UN", day(), "3m").unwrap();
    assert_eq!(live.calendar_basis.as_deref(), Some("mixed"));
    assert_eq!(live.slots.len(), 232);
    assert!(matches!(
        e.expected_slots("UN", day(), "3m").unwrap(),
        SlotOutcome::Unavailable { .. }
    ));
    c.0.remove(&key);
    let unknown = engine(c).expected_live_slots("UN", day(), "3m").unwrap();
    assert_eq!(unknown.calendar_state, "Unknown");
    assert!(unknown.slots.is_empty());
    assert_eq!(unknown.calendar_axes.len(), 2);
    let mut c = calendar();
    let e = c.0.get_mut(&key).unwrap();
    e.state = CalendarState::RuleProjectedClosed;
    e.basis = "rule_projected".into();
    assert_eq!(
        engine(c)
            .expected_live_slots("UN", day(), "3m")
            .unwrap()
            .slots
            .len(),
        128
    );
}
#[test]
fn n13_u11_live_window_uses_effective_candle_windows() {
    for (m, n, open, end) in [
        ("J", 128, "09:00:00", "15:30:00"),
        ("NX", 231, "08:00:00", "20:00:00"),
        ("UN", 232, "08:00:00", "20:00:00"),
    ] {
        let (g, _) = grid(m);
        assert_eq!(g.slots.len(), n);
        assert_eq!(g.start_ts, Some(clock(open).timestamp()));
        assert_eq!(g.end_ts, Some(clock(end).timestamp()));
    }
    let (g, _) = grid("NX");
    let p = g
        .slots
        .iter()
        .find(|s| s.ts == clock("09:00:00").timestamp())
        .unwrap();
    assert!(matches!(
        p.kind,
        SlotKind::Partial {
            covered_seconds: 150,
            ..
        }
    ));
    assert!(g
        .execution_windows
        .iter()
        .any(|w| w.start_ts == clock("09:00:30").timestamp()));
    assert!(g
        .execution_windows
        .iter()
        .any(|w| w.start_ts == clock("15:40:00").timestamp()));
    let mut fixture: Vec<MarketCalendarEntry> = serde_json::from_str(include_str!(
        "../../../contracts/fixtures/nxt-calendar/boundary-fixtures.json"
    ))
    .unwrap();
    for e in fixture.drain(..) {
        let date = NaiveDate::parse_from_str(&e.date, "%Y%m%d").unwrap();
        let mut c = MemoryCalendar::default();
        c.0.insert((e.market.clone(), e.venue.clone(), date), e);
        let x = engine(c).expected_live_slots("NX", date, "3m").unwrap();
        assert_ne!(x.calendar_state, "Unknown");
    }
}
#[test]
fn n13_u11_normalizes_end_labels_before_aggregation() {
    let raw: Value = serde_json::from_str(include_str!(
        "../../../contracts/fixtures/candle-slots/ls-t8452-005930-K-20260904-1m-response.json"
    ))
    .unwrap();
    let source = crate::ls_rest::parse_t8452_candles(&raw["payload"]);
    assert_eq!(source.len(), 381);
    let (g, s) = grid("J");
    let inputs: Vec<_> = source
        .iter()
        .map(|c| Input {
            candle: *c,
            source: "ls_t8452_exchgubun_K".into(),
            generation_id: Some("retained-1m-fixture".into()),
            end_label: true,
            observed_until: Some(c.ts),
            complete: true,
            acquired_at: None,
        })
        .collect();
    let result = project(
        "005930",
        "krx",
        clock("20:00:00"),
        &g,
        &s,
        Sources {
            inputs: inputs.clone(),
            generation: json!({"store":[],"provider":[{"venue":"krx","generation_id":"retained-1m-fixture"}],"feed":[]}),
            failed: false,
            incomplete: false,
        },
    );
    assert_eq!(result["candles"].as_array().unwrap().len(), 128);
    assert_eq!(result["coverage_status"], "complete");
    assert_eq!(result["latest_bar_date"], "20260904");
    let first = &result["candles"][0];
    assert_eq!(first["ts"], clock("09:00:00").timestamp());
    assert_eq!(
        first["volume"].as_f64().unwrap(),
        source[..3].iter().map(|r| r.volume).sum::<f64>()
    );
    assert_eq!(first["open"].as_f64().unwrap(), source[0].open);
    assert_eq!(first["close"].as_f64().unwrap(), source[2].close);
    assert_eq!(result["candles"][126]["volume"], 91144.0);
    assert_eq!(result["candles"][127]["volume"], 1534621.0);
    let mut missing = inputs.clone();
    missing.remove(1);
    let result_missing = project(
        "005930",
        "krx",
        clock("20:00:00"),
        &g,
        &s,
        Sources {
            inputs: missing,
            generation: json!({}),
            failed: false,
            incomplete: false,
        },
    );
    assert_eq!(result_missing["candles"].as_array().unwrap().len(), 128);
    let partial = &result_missing["candles"][0];
    assert_eq!(partial["ts"],clock("09:00:00").timestamp());
    assert_eq!(partial["volume"].as_f64().unwrap(),source[0].volume+source[2].volume);
    assert_eq!(partial["open"].as_f64().unwrap(),source[0].open);
    assert_eq!(partial["close"].as_f64().unwrap(),source[2].close);
    assert_eq!(result_missing["coverage_status"], "partial");
    let mut corrupt = inputs;
    corrupt[2].candle.close += 1.;
    let changed = project(
        "005930",
        "krx",
        clock("20:00:00"),
        &g,
        &s,
        Sources {
            inputs: corrupt,
            generation: json!({}),
            failed: false,
            incomplete: false,
        },
    );
    assert_ne!(changed["candles"][0]["close"], first["close"]);
    let nx = packet("NX", clock("20:00:00"));
    assert_eq!(
        nx["candles"].as_array().unwrap().last().unwrap()["ts"],
        clock("19:57:00").timestamp()
    );
    if let Some(path) = std::env::var_os("N13_U11_FIXTURE_OUT") {
        fs::write(&path, serde_json::to_vec_pretty(&result).unwrap()).unwrap();
        for m in ["NX", "UN"] {
            fs::write(
                format!("{}-{m}", path.to_string_lossy()),
                serde_json::to_vec_pretty(&packet(m, clock("20:00:00"))).unwrap(),
            )
            .unwrap();
        }
    }
}
fn temp() -> PathBuf {
    let p = std::env::temp_dir().join(format!(
        "n13-u11-raw-{}-{}",
        std::process::id(),
        Utc::now().timestamp_nanos_opt().unwrap()
    ));
    fs::create_dir_all(p.join("candle-store/krx/1m")).unwrap();
    p
}
#[test]
fn n13_u11_bounded_reader_and_source_budget() {
    let root = temp();
    let path = root.join("candle-store/krx/1m/005930.csv");
    let from = clock("00:00:00").timestamp();
    let line = |ts| format!("{ts},100,103,99,102,10\n");
    fs::write(&path, format!("{}{}", line(from - 60), line(from + 60))).unwrap();
    let read =
        || candle_store::today::read(root.to_str().unwrap(), "krx", "005930", from, from + 86400);
    let out = read();
    assert_eq!(out.termination, "previous_day");
    assert_eq!(out.rows.len(), 1);
    assert_eq!(out.rows_parsed, 2);
    fs::write(&path, line(from + 60)).unwrap();
    assert_eq!(read().termination, "eof");
    fs::write(&path, format!("{}broken", line(from + 60))).unwrap();
    assert_eq!(read().termination, "partial_write");
    fs::write(&path, format!("{}{}", line(from + 120), line(from + 60))).unwrap();
    assert_eq!(read().termination, "reverse_order");
    fs::write(&path, (0..1502).map(|i| line(from + i)).collect::<String>()).unwrap();
    let out = read();
    assert_eq!(out.termination, "row_cap");
    assert_eq!(out.rows.len(), 1500);
    assert!(out.rows_parsed <= 1501);
    fs::write(
        &path,
        format!("{}\n", "x".repeat(candle_store::today::MAX_BYTES + 1)),
    )
    .unwrap();
    let out = read();
    assert_eq!(out.bytes_read, candle_store::today::MAX_BYTES);
    assert!(!out.boundary_proven());
    fs::remove_dir_all(root).unwrap();
    for q in [
        "window=today&period=3m&venue=krx&limit=",
        "window=today&period=3m&venue=krx&venue=nxt",
        "window=today&period=3m&venue=us",
    ] {
        assert!(query(Some(q)).is_err());
    }
    assert_eq!(
        query(Some("window=today&period=3m&venue=unified"))
            .unwrap()
            .as_deref(),
        Some("unified")
    );
    assert!(query(Some("period=3m&limit=130")).unwrap().is_none());
}
#[test]
fn n13_u11_fixed_clock_midnight_and_settlement() {
    for m in ["J", "NX", "UN"] {
        for t in [
            "07:59:59", "08:50:00", "09:00:30", "15:20:00", "15:30:00", "15:40:00", "20:00:00",
            "23:59:59",
        ] {
            let p = packet(m, clock(t));
            assert_eq!(p["trading_date"], "2026-09-04");
            assert!(p["candles"]
                .as_array()
                .unwrap()
                .iter()
                .all(|c| c["ts"].as_i64().unwrap() <= clock(t).timestamp()));
        }
    }
    let p = packet("J", clock("16:57:36"));
    assert_eq!(p["current_bar_state"], "not_expected");
    assert_eq!(p["expected_bucket"], Value::Null);
    assert_eq!(p["day_final"], true);
    assert_eq!(
        packet("NX", clock("07:59:59"))["window_status"],
        "before_open"
    );
    let e = engine(calendar());
    let next = day().succ_opt().unwrap();
    let grid = e.expected_live_slots("UN", next, "3m").unwrap();
    assert_eq!(grid.calendar_state, "Unknown");
    let fixed = chrono_tz::Asia::Seoul
        .with_ymd_and_hms(2026, 9, 4, 23, 59, 59)
        .unwrap()
        .with_timezone(&Utc);
    assert_eq!(fixed, clock("23:59:59"));
}

#[test]
fn n13_u11_cost_old130_against_whole_day_cold_and_warm() {
    use std::time::Instant;
    let root = temp();
    let from = clock("00:00:00").timestamp();
    let calendar_dir = root.join("shared/market-calendar");
    fs::create_dir_all(&calendar_dir).unwrap();
    let ledger = crate::data_integrity_ledger::MarketCalendarLedger {
        schema_version: 2,
        writer_revision: crate::data_integrity_ledger::HOLIDAY_WRITER_REVISION.into(),
        generated_at: "cost-fixture".into(),
        entries: calendar().0.into_values().collect(),
    };
    fs::write(
        calendar_dir.join("market-ledger.json"),
        serde_json::to_vec(&ledger).unwrap(),
    )
    .unwrap();
    for (m, venue) in [("J", "krx"), ("NX", "nxt"), ("UN", "unified")] {
        let (g, s) = grid(m);
        let dir = root.join(format!("candle-store/{venue}/1m"));
        fs::create_dir_all(&dir).unwrap();
        let mut file = String::new();
        for ts in (from - 100_000 * 60..from).step_by(60) {
            file.push_str(&format!("{ts},100,103,99,102,10\n"));
        }
        for slot in &s.slots {
            let mut row = crate::candle_csv::Row {
                candle: input(slot).candle,
                source: "ls".into(),
                price_basis: "adjusted".into(),
                proof_id: "a".repeat(64),
                row_hash: String::new(),
            };
            row.seal();
            file.push_str(&row.encode());
        }
        fs::write(dir.join("005930.csv"), file).unwrap();
        for consumers in [1usize, 10] {
            for mode in ["old130", "today"] {
                // Every market/consumer/mode cohort starts with a new application
                // root, including a genuinely cold calendar snapshot identity.
                let case_root = temp();
                let case_calendar = case_root.join("shared/market-calendar");
                let case_csv = case_root.join(format!("candle-store/{venue}/1m"));
                fs::create_dir_all(&case_calendar).unwrap();
                fs::create_dir_all(&case_csv).unwrap();
                fs::copy(
                    calendar_dir.join("market-ledger.json"),
                    case_calendar.join("market-ledger.json"),
                )
                .unwrap();
                fs::copy(dir.join("005930.csv"), case_csv.join("005930.csv")).unwrap();
                let root = case_root;
                let mut times = Vec::new();
                let mut measurements = Vec::new();
                for _ in 0..21 {
                    let begun = Instant::now();
                    let costs = std::thread::scope(|scope| {
                        let handles: Vec<_> = (0..consumers)
                            .map(|_| {
                                let (root, g, s) = (&root, &g, &s);
                                scope.spawn(move || {
                                    if mode == "old130" {
                                        candle_store::u11_take_read_cost();
                                        let bars = candle_store::read_for_timeframe_tail(
                                            root.to_str().unwrap(),
                                            venue,
                                            "005930",
                                            "3m",
                                            130,
                                        );
                                        let cost = candle_store::u11_take_read_cost();
                                        let bytes = serde_json::to_vec(
                                            &json!({"candles":bars,"period":"3m","venue":venue}),
                                        )
                                        .unwrap()
                                        .len();
                                        (cost.0, cost.1, 0usize, bytes, bars.len())
                                    } else {
                                        let runtime = tokio::runtime::Builder::new_current_thread()
                                            .enable_all()
                                            .build()
                                            .unwrap();
                                        let answer = runtime.block_on(read_sources(
                                            root.to_str().unwrap(),
                                            None,
                                            "005930",
                                            venue,
                                            clock("21:00:00"),
                                        ));
                                        let count = answer["candles"].as_array().unwrap().len();
                                        let bytes = serde_json::to_vec(&answer).unwrap().len();
                                        assert_eq!(count, g.slots.len());
                                        assert_eq!(answer["coverage_status"], "complete");
                                        (
                                            answer["source_diagnostics"]["csv_bytes_read"]
                                                .as_u64()
                                                .unwrap()
                                                as usize,
                                            answer["source_diagnostics"]["csv_rows_parsed"]
                                                .as_u64()
                                                .unwrap()
                                                as usize,
                                            answer["source_diagnostics"]["provider_pages"]
                                                .as_u64()
                                                .unwrap()
                                                as usize,
                                            bytes,
                                            count,
                                        )
                                    }
                                })
                            })
                            .collect();
                        handles
                            .into_iter()
                            .map(|h| h.join().unwrap())
                            .collect::<Vec<_>>()
                    });
                    times.push(begun.elapsed().as_secs_f64() * 1000.);
                    measurements.push(costs);
                }
                let cold = times.remove(0);
                let warm_chronological = times.clone();
                times.sort_by(f64::total_cmp);
                println!(
                    "N13_U11_COST {}",
                    json!({"market":m,"consumers":consumers,"mode":mode,"build":"debug","clock":"2026-09-04T12:00:00Z","cold_application_ms":cold,"warm_samples":20,"warm_batch_ms":warm_chronological,"warm_batch_p50_ms":times[9],"warm_batch_p95_ms":times[18],"per_request_csv_bytes_rows_source_requests_response_bytes_rows":measurements[0],"all_samples":measurements,"scope":"real old reader vs today read_sources + snapshot + JSON; new root per cohort; provider guard skips complete stored day; page cache not evicted"})
                );
                fs::remove_dir_all(root).unwrap();
            }
        }
    }
    fs::remove_dir_all(root).unwrap();
}


#[tokio::test]
async fn p5f4_store_routes_today_accepts_kis_stored_end_labels() {
    let root = temp();
    let calendar_dir = root.join("shared/market-calendar");
    fs::create_dir_all(&calendar_dir).unwrap();
    fs::write(calendar_dir.join("market-ledger.json"), serde_json::to_vec(&json!({
        "schema_version": 2, "generated_at": "2026-09-04T00:00:00Z",
        "entries": calendar().0.into_values().collect::<Vec<_>>()
    })).unwrap()).unwrap();
    let (_, source) = grid("J");
    let path = root.join("candle-store/krx/1m/005930.csv");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let mut csv = String::new();
    for slot in source.slots.iter().filter(|s| s.ts_end <= clock("09:03:00").timestamp()) {
        let mut row = crate::candle_csv::Row {
            candle: input(slot).candle, source: "kis".into(), price_basis: "raw".into(),
            proof_id: "a".repeat(64), row_hash: String::new(),
        };
        row.seal();
        csv.push_str(&row.encode());
    }
    fs::write(path, csv).unwrap();
    let answer = read_sources(root.to_str().unwrap(), None, "005930", "krx", clock("09:04:00")).await;
    let bars = answer["candles"].as_array().unwrap();
    assert_eq!(bars.len(), 1, "{answer}");
    assert_eq!(bars[0]["volume"], 30.0);
    fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn today_calendar_diagnostics_preserve_received_rows_and_labels() {
    let date = NaiveDate::from_ymd_opt(2026,11,2).unwrap();
    let at = |time: &str| DateTime::parse_from_rfc3339(&format!("2026-11-02T{time}+09:00")).unwrap().with_timezone(&Utc);
    let as_of = at("15:31:00");
    let rows = [
        Candle::new(at("09:01:00").timestamp(),10.,12.,9.,11.,2.),
        Candle::new(at("09:03:00").timestamp(),11.,15.,10.,14.,3.),
        Candle::new(at("09:06:00").timestamp(),102235.,102235.,102235.,102250.,0.),
        Candle::new(at("12:01:00").timestamp(),100.,103.,99.,102.,1.),
        Candle::new(at("12:01:00").timestamp(),100.,103.,99.,101.,1.), // conflicting pair
        Candle::new(at("13:01:00").timestamp(),100.,100.,100.,101.,1.), // damaged V>0
        Candle::new(at("15:19:00").timestamp(),20.,22.,19.,21.,4.), // partial boundary
        Candle::new(at("15:30:00").timestamp(),30.,35.,29.,34.,7.), // SinglePrint
        Candle::new(at("16:01:00").timestamp(),999.,999.,999.,999.,99.), // future
    ];
    let values = |body: &Value| body["candles"].as_array().unwrap().iter().map(|c|
        (c["ts"].as_i64().unwrap(),["open","high","low","close","volume"].map(|key| c[key].as_f64().unwrap()))).collect::<Vec<_>>();
    let expected = vec![(at("09:00:00").timestamp(),[10.,15.,9.,14.,5.]),
        (at("09:03:00").timestamp(),[102235.,102235.,102235.,102250.,0.]),
        (at("15:18:00").timestamp(),[20.,22.,19.,21.,4.]),
        (at("15:30:00").timestamp(),[30.,35.,29.,34.,7.])];
    let mut baseline = None;
    for case in ["open","missing","unknown","closed"] {
        let root = temp();
        let csv = root.join("candle-store/krx/1m/005930.csv");
        fs::create_dir_all(csv.parent().unwrap()).unwrap();
        let bytes: String = rows.iter().map(|c| {
            let mut row = crate::candle_csv::Row {candle:*c,source:"ls".into(),price_basis:"adjusted".into(),proof_id:"a".repeat(64),row_hash:String::new()};
            row.seal(); row.encode()
        }).collect();
        fs::write(&csv,&bytes).unwrap();
        if case != "missing" {
            let state = if case == "closed" { CalendarState::ConfirmedClosed } else { CalendarState::Unverified };
            let entry = if case == "open" {ordinary("kr","krx",date)} else {crate::candle_expectations::tests::entry("kr","krx",date,state)};
            let path = root.join("shared/market-calendar/market-ledger.json");
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path,serde_json::to_vec(&json!({"schema_version":2,"generated_at":"fixture","entries":[entry]})).unwrap()).unwrap();
        }
        let result = read_sources(root.to_str().unwrap(),None,"005930","krx",as_of).await;
        assert_eq!(values(&result),expected,"{case}: {result}");
        if let Some(ref baseline) = baseline { assert_eq!(&values(&result),baseline,"{case}"); } else { baseline = Some(values(&result)); }
        let rejections = result["coverage"]["rejected_rows"].as_array().unwrap();
        for reason in ["source_conflict","invalid_ohlcv"] {
            assert!(rejections.iter().any(|row|row["reason"]==reason),"{case}: {result}");
        }
        assert_eq!(result["calendar_state"],if case=="open" {"KnownOpen"} else if case=="closed" {"KnownClosed"} else {"Unknown"});
        if case != "open" {
            assert_eq!(result["expected_slots"],json!([]));
            assert_eq!(result["source_slots"],json!([]));
            assert_eq!(result["coverage"]["required_count"],0);
            assert_eq!(result["day_final"],false);
            if case != "closed" { assert_eq!(result["calendar_proof"],Value::Null); }
        }
        let early = read_sources(root.to_str().unwrap(),None,"005930","krx",at("09:02:00")).await;
        assert_eq!(values(&early),vec![(at("09:00:00").timestamp(),[10.,12.,9.,11.,2.])],"future {case}");
        assert!(early["coverage"]["rejected_rows"].as_array().unwrap().iter().any(|row|row["reason"]=="future_observation"));
        assert_eq!(fs::read_to_string(&csv).unwrap(),bytes);
        fs::remove_file(&csv).unwrap();
        let empty = read_sources(root.to_str().unwrap(),None,"005930","krx",as_of).await;
        assert_eq!(empty["candles"],json!([]),"empty {case}");
        fs::remove_dir_all(root).unwrap();
    }
}


#[test]
fn today_before_calendar_open_does_not_hide_received_contract_rows() {
    let (mut g,mut s) = grid("J");
    let received = input(&s.slots[0]);
    let opening = clock("10:00:00").timestamp();
    for calendar_grid in [&mut g,&mut s] {
        calendar_grid.start_ts = Some(opening);
        calendar_grid.slots.retain(|slot| slot.ts >= opening);
    }
    let result = project("005930","krx",clock("09:04:00"),&g,&s,Sources {
        inputs:vec![received],generation:json!({}),failed:false,incomplete:false });
    assert_eq!(result["window_status"],"before_open");
    assert_eq!(result["candles"][0]["ts"],clock("09:00:00").timestamp());
    assert_eq!(result["candles"][0]["close"],102.);
    assert_eq!(result["candles"][0]["volume"],10.);
    assert_eq!(result["coverage"]["required_count"],0);
}


#[test]
fn today_rejects_future_raw_end_inside_the_current_bucket_without_observation_clock() {
    let (g,s) = grid("J");
    let past = input(&s.slots[0]);
    let mut future = input(&s.slots[1]);
    future.observed_until = None; // isolate raw_ts from the observation-clock guard
    future.candle = Candle::new(future.candle.ts,200.,205.,195.,204.,99.);
    let result = project("005930","krx",clock("09:01:30"),&g,&s,Sources {
        inputs:vec![past,future],generation:json!({}),failed:false,incomplete:false });
    assert_eq!(result["candles"].as_array().unwrap().len(),1);
    let bar = &result["candles"][0];
    assert_eq!(["open","high","low","close","volume"].map(|key|bar[key].as_f64().unwrap()),[100.,103.,99.,102.,10.]);
    assert_eq!(result["coverage"]["rejected_rows"][0]["reason"],"future_observation");
}
