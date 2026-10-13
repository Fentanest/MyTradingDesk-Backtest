//! B1 actual snapshot and HTTP route, synthetic calendar only. Fixed ET inputs
//! certify no live provider/calendar and cannot activate the desk controller.
use super::*;
use crate::calendar_contract::{boundary_proof_id, BoundaryOverrides, BoundaryWindow};
use crate::data_integrity_ledger::MarketCalendarLedger;
use std::{
    fs,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};
static ID: AtomicU64 = AtomicU64::new(0);
struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        let p = std::env::temp_dir().join(format!(
            "n15-b1-{}-{}",
            std::process::id(),
            ID.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(p.join("shared/market-calendar")).unwrap();
        Self(p)
    }
    fn publish(&self, entries: Vec<MarketCalendarEntry>) {
        let ledger = MarketCalendarLedger {
            schema_version: 2,
            writer_revision: String::new(),
            generated_at: "synthetic-b1".into(),
            entries,
        };
        let actual = self.0.join("shared/market-calendar/market-ledger.json");
        fs::create_dir_all(actual.parent().unwrap()).unwrap();
        fs::write(actual, serde_json::to_vec(&ledger).unwrap()).unwrap();
    }
    fn at(&self, s: &str) -> Authority {
        evaluate(self.0.to_str().unwrap(), "NAS", epoch(s), || {})
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn epoch(s: &str) -> i64 {
    DateTime::parse_from_rfc3339(s).unwrap().timestamp()
}
fn entry(date: &str) -> MarketCalendarEntry {
    crate::candle_expectations::tests::entry(
        "us",
        "regular",
        NaiveDate::parse_from_str(date, "%Y-%m-%d").unwrap(),
        CalendarState::ConfirmedOpen,
    )
}
fn override_entry(
    mut e: MarketCalendarEntry,
    windows: &[(&str, &str, &str)],
) -> MarketCalendarEntry {
    let mut b = BoundaryOverrides {
        suppressed_windows: vec![],
        timezone: "America/New_York".into(),
        windows: windows
            .iter()
            .map(|(c, s, e)| BoundaryWindow {
                window_code: (*c).into(),
                start: (*s).into(),
                end: (*e).into(),
            })
            .collect(),
        candle_slot_contract_sha256: Contract::load().unwrap().sha256,
        boundary_proof_id: String::new(),
    };
    b.boundary_proof_id = boundary_proof_id(
        "us",
        "regular",
        &e.date,
        &b,
        &e.proof
            .source_refs
            .iter()
            .cloned()
            .zip(e.proof.source_row_hashes.iter().cloned())
            .collect::<Vec<_>>(),
    );
    e.boundary_overrides = Some(b);
    e
}
#[test]
fn n15_b1_boundaries_and_midnight_generation() {
    let t = Temp::new();
    t.publish(vec![entry("2026-09-14"), entry("2026-09-15")]);
    for (edge, before, after) in [
        ("04:00:00", "daytime", "premarket"),
        ("09:30:00", "premarket", "regular"),
        ("16:00:00", "regular", "after"),
        ("20:00:00", "after", "daytime"),
    ] {
        let at = epoch(&format!("2026-09-14T{edge}-04:00"));
        for (delta, want) in [(-1, before), (0, after), (1, after)] {
            let a = evaluate(t.0.to_str().unwrap(), "NAS", at + delta, || {});
            assert_eq!(
                a.active_session.as_deref(),
                Some(want),
                "{edge} {delta}: {a:?}"
            );
            if delta == -1 {
                assert_eq!(a.valid_until, at);
            }
        }
    }
    let before = t.at("2026-09-14T23:59:59-04:00");
    let after = t.at("2026-09-15T00:00:01-04:00");
    assert_eq!(before.authority_generation, after.authority_generation);
    assert_eq!(
        after.session_start_ts,
        Some(epoch("2026-09-14T20:00:00-04:00"))
    );
    assert_ne!(
        t.at("2026-09-14T19:59:59-04:00").authority_generation,
        t.at("2026-09-14T20:00:00-04:00").authority_generation
    );
    assert_eq!(after.trading_date.as_deref(), Some("2026-09-15"));
    assert_eq!(after.valid_until - after.as_of, 30);
}
#[test]
fn n15_b1_calendar_states_and_failure_nulls() {
    let t = Temp::new();
    let day = "2026-09-14";
    let at = "2026-09-14T10:00:00-04:00";
    for state in [
        CalendarState::ConfirmedOpen,
        CalendarState::ConfirmedClosed,
        CalendarState::RuleProjectedOpen,
        CalendarState::RuleProjectedClosed,
        CalendarState::Unverified,
    ] {
        let mut e = entry(day);
        e.state = state;
        e.basis = state.basis().into();
        t.publish(vec![e]);
        let a = t.at(at);
        if state == CalendarState::Unverified {
            assert_eq!(a.state, "unknown");
            assert_eq!(a.trading_date, None);
            assert_eq!(a.authority_generation, None);
        } else {
            assert_eq!(a.state, if state.is_open() { "open" } else { "closed" });
            assert_eq!(a.basis.as_deref(), Some(state.basis()));
            if !state.is_open() {
                assert_eq!(a.active_session, None);
                assert_eq!(a.session_start_ts, None);
            }
        }
    }
    t.publish(vec![]);
    assert_eq!(t.at(at).state, "unknown");
    let mut e = entry(day);
    e.proof.proof_id.clear();
    t.publish(vec![e]);
    assert_eq!(t.at(at).reason, "calendar_evidence_invalid");
    let invalid_before_boundary = t.at("2026-09-14T19:59:59-04:00");
    assert_eq!(invalid_before_boundary.state, "unknown");
    assert_eq!(
        invalid_before_boundary.valid_until,
        epoch("2026-09-14T20:00:00-04:00")
    );
    let mut e = entry(day);
    e.basis = "rule_projected".into();
    t.publish(vec![e]);
    assert_eq!(t.at(at).state, "unknown");
    fs::write(
        t.0.join("shared/market-calendar/market-ledger.json"),
        b"bad",
    )
    .unwrap();
    let a = t.at(at);
    assert_eq!(a.state, "unavailable");
    assert_eq!(a.slot_generation, None);
}
#[test]
fn n15_b1_closed_snapshot_fields_and_generation_at_clock_edges() {
    for (day, next_day, state) in [
        ("2026-09-07", "2026-09-08", CalendarState::ConfirmedClosed),
        (
            "2026-09-14",
            "2026-09-15",
            CalendarState::RuleProjectedClosed,
        ),
        ("2026-09-05", "2026-09-06", CalendarState::ConfirmedClosed),
    ] {
        let t = Temp::new();
        let mut entries = Vec::new();
        for date in [day, next_day] {
            let mut e = entry(date);
            e.state = state;
            e.basis = state.basis().into();
            entries.push(e);
        }
        t.publish(entries);
        let snapshot = live_snapshot::load(t.0.to_str().unwrap()).unwrap();
        let mut generation = None;
        for edge in ["04:00:00", "09:30:00", "16:00:00"] {
            let at = epoch(&format!("{day}T{edge}-04:00"));
            for delta in [-1, 0, 1] {
                let a = evaluate_snapshot(&snapshot, "NAS", at + delta).unwrap();
                assert_eq!(a.state, "closed", "{day} {edge} {delta}");
                assert_eq!(a.trading_date.as_deref(), Some(day));
                assert_eq!(a.active_session, None);
                assert_eq!(a.session_start_ts, None);
                assert_eq!(a.reason, "calendar_closed");
                assert_eq!(
                    a.authority_generation,
                    evaluate(t.0.to_str().unwrap(), "NAS", at + delta, || {}).authority_generation
                );
                assert!(a.authority_generation.is_some());
                if let Some(previous) = &generation {
                    assert_eq!(&a.authority_generation, previous, "{day} {edge} {delta}");
                } else {
                    generation = Some(a.authority_generation);
                }
            }
        }
        // 20:00 ET starts the next trading date. Its new generation must
        // remain stable after that rollover, while retaining date identity.
        let rollover = epoch(&format!("{day}T20:00:00-04:00"));
        let before = evaluate_snapshot(&snapshot, "NAS", rollover - 1).unwrap();
        let at = evaluate_snapshot(&snapshot, "NAS", rollover).unwrap();
        let after = evaluate_snapshot(&snapshot, "NAS", rollover + 1).unwrap();
        assert_eq!(before.trading_date.as_deref(), Some(day));
        assert_eq!(at.trading_date.as_deref(), Some(next_day));
        assert_ne!(before.authority_generation, at.authority_generation);
        assert_eq!(at.authority_generation, after.authority_generation);
        for a in [at, after] {
            assert_eq!(a.state, "closed");
            assert_eq!(a.active_session, None);
            assert_eq!(a.session_start_ts, None);
        }
    }
}

#[test]
fn n15_b1_open_snapshot_keeps_session_transitions() {
    let t = Temp::new();
    t.publish(vec![entry("2026-09-14"), entry("2026-09-15")]);
    let snapshot = live_snapshot::load(t.0.to_str().unwrap()).unwrap();
    for (edge, before, after) in [
        ("04:00:00", "daytime", "premarket"),
        ("09:30:00", "premarket", "regular"),
        ("16:00:00", "regular", "after"),
        ("20:00:00", "after", "daytime"),
    ] {
        let at = epoch(&format!("2026-09-14T{edge}-04:00"));
        let previous = evaluate_snapshot(&snapshot, "NAS", at - 1).unwrap();
        let current = evaluate_snapshot(&snapshot, "NAS", at).unwrap();
        assert_eq!(previous.state, "open");
        assert_eq!(current.state, "open");
        assert_eq!(previous.active_session.as_deref(), Some(before));
        assert_eq!(current.active_session.as_deref(), Some(after));
        assert_eq!(current.session_start_ts, Some(at));
        assert_ne!(previous.authority_generation, current.authority_generation);
        assert_eq!(
            current.authority_generation,
            evaluate(t.0.to_str().unwrap(), "NAS", at, || {}).authority_generation
        );
    }
}
#[test]
fn n15_b1_actual_override_complete_replacement() {
    let t = Temp::new();
    let d = entry("2026-09-14");
    t.publish(vec![override_entry(
        d.clone(),
        &[("regular", "09:30:00", "13:00:00")],
    )]);
    assert_eq!(t.at("2026-09-14T09:29:59-04:00").state, "closed");
    let a = t.at("2026-09-14T12:59:59-04:00");
    assert_eq!(a.state, "open");
    assert_eq!(a.valid_until, epoch("2026-09-14T13:00:00-04:00"));
    assert_eq!(t.at("2026-09-14T13:00:00-04:00").state, "closed");
    assert_eq!(t.at("2026-09-14T16:00:00-04:00").state, "closed");
    t.publish(vec![override_entry(
        d.clone(),
        &[
            ("regular", "09:30:00", "13:00:00"),
            ("after", "13:00:00", "17:00:00"),
        ],
    )]);
    assert_eq!(
        t.at("2026-09-14T13:00:00-04:00").active_session.as_deref(),
        Some("after")
    );
    let mut e = override_entry(d.clone(), &[]);
    t.publish(vec![e.clone()]);
    assert_eq!(t.at("2026-09-14T10:00:00-04:00").state, "unknown");
    let mut bad = override_entry(d.clone(), &[("regular", "09:30:00", "13:00:00")]);
    bad.boundary_overrides
        .as_mut()
        .unwrap()
        .candle_slot_contract_sha256 = "0".repeat(64);
    t.publish(vec![bad]);
    assert_eq!(t.at("2026-09-14T10:00:00-04:00").state, "unknown");
    e = override_entry(
        d,
        &[
            ("daytime_current", "01:00:00", "04:00:00"),
            ("daytime_previous", "20:00:00", "24:00:00"),
        ],
    );
    t.publish(vec![e]);
    assert_eq!(t.at("2026-09-14T00:00:00-04:00").state, "closed");
    assert_eq!(
        t.at("2026-09-14T01:00:00-04:00").session_start_ts,
        Some(epoch("2026-09-14T01:00:00-04:00"))
    );
}
#[test]
fn n15_b1_hash_revision_and_final_snapshot_fence() {
    let t = Temp::new();
    let mut e = entry("2026-09-14");
    t.publish(vec![e.clone()]);
    let a = t.at("2026-09-14T10:00:00-04:00");
    assert_eq!(
        a.authority_generation,
        t.at("2026-09-14T10:00:10-04:00").authority_generation
    );
    e.proof.proof_id.push_str("-revision");
    t.publish(vec![e.clone()]);
    let b = t.at("2026-09-14T10:00:00-04:00");
    assert_ne!(a.calendar_generation, b.calendar_generation);
    assert_ne!(a.authority_generation, b.authority_generation);
    let a = evaluate(
        t.0.to_str().unwrap(),
        "NAS",
        epoch("2026-09-14T10:00:00-04:00"),
        || {
            e.proof.proof_id.push('x');
            t.publish(vec![e]);
        },
    );
    assert_eq!(a.reason, "calendar_generation_changed");
    assert_eq!(a.authority_generation, None);
    assert_eq!(a.slot_generation, None);
}
#[test]
fn n15_b1_dst_and_future_unknown() {
    let t = Temp::new();
    t.publish(vec![
        entry("2026-03-06"),
        entry("2026-03-09"),
        entry("2026-11-02"),
        entry("2026-03-08"),
        entry("2026-11-01"),
    ]);
    for s in [
        "2026-03-06T09:30:00-05:00",
        "2026-03-09T09:30:00-04:00",
        "2026-11-02T09:30:00-05:00",
    ] {
        assert_eq!(t.at(s).session_start_ts, Some(epoch(s)));
    }
    // Ambiguous local override boundaries are rejected by the existing timezone rule.
    let e = override_entry(
        entry("2026-11-01"),
        &[("daytime_current", "01:30:00", "04:00:00")],
    );
    t.publish(vec![e]);
    assert_eq!(t.at("2026-11-01T03:00:00-05:00").state, "unknown");
    let e = override_entry(
        entry("2026-03-08"),
        &[("daytime_current", "02:30:00", "04:00:00")],
    );
    t.publish(vec![e]);
    assert_eq!(t.at("2026-03-08T03:00:00-04:00").state, "unknown");
    t.publish(vec![entry("2026-09-14")]);
    let a = t.at("2026-09-14T19:59:59-04:00");
    assert_eq!(a.valid_until, epoch("2026-09-14T20:00:00-04:00"));
    assert_eq!(t.at("2026-09-14T20:00:00-04:00").state, "unknown");
}
#[tokio::test]
async fn n15_b1_actual_route_exchange_without_symbol() {
    let t = Temp::new();
    t.publish(vec![entry("2026-09-14")]);
    let app = routes_with_clock::<()>(t.0.to_str().unwrap().into(), || {
        epoch("2026-09-14T10:00:00-04:00")
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let task = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let client = reqwest::Client::new();
    for exchange in ["NAS", "NYS", "AMS", "UNKNOWN"] {
        let r = client
            .get(format!(
                "http://{addr}/api/overseas/session-authority?exchange={exchange}"
            ))
            .send()
            .await
            .unwrap();
        assert_eq!(
            r.status().as_u16(),
            if exchange == "UNKNOWN" { 400 } else { 200 }
        );
        assert_eq!(r.headers()["cache-control"], "no-store");
        if exchange != "UNKNOWN" {
            let a = r.json::<Authority>().await.unwrap();
            assert_eq!(a.exchange, exchange);
            assert_eq!(a.state, "open");
        }
    }
    task.abort();
}

#[test]
fn n15_b1_shared_wire_and_conflicting_holiday_evidence() {
    let fixture: serde_json::Value = serde_json::from_slice(include_bytes!(
        "../../../contracts/fixtures/session-authority-v1/wire.json"
    ))
    .unwrap();
    let cases = fixture["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 5);
    let t = Temp::new();
    let at = "2026-09-14T10:00:00-04:00";
    for case in cases {
        let v = &case["response"];
        let state = v["state"].as_str().unwrap();
        let mut e = entry("2026-09-14");
        if state == "closed" {
            e.state = CalendarState::ConfirmedClosed;
        }
        if case["id"] == "projected" {
            e.state = CalendarState::RuleProjectedOpen;
            e.basis = "rule_projected".into();
        }
        t.publish(if state == "unknown" { vec![] } else { vec![e] });
        if state == "unavailable" {
            fs::write(
                t.0.join("shared/market-calendar/market-ledger.json"),
                b"bad",
            )
            .unwrap();
        }
        let actual = serde_json::to_value(t.at(at)).unwrap();
        assert_eq!(
            actual.as_object().unwrap().keys().collect::<Vec<_>>(),
            v.as_object().unwrap().keys().collect::<Vec<_>>()
        );
        for k in [
            "state",
            "as_of",
            "valid_until",
            "active_session",
            "trading_date",
            "session_start_ts",
            "calendar_state",
            "basis",
        ] {
            assert_eq!(actual[k], v[k], "{} {k}", case["id"]);
        }
        for k in [
            "slot_generation",
            "calendar_generation",
            "authority_generation",
        ] {
            assert_eq!(actual[k].is_null(), v[k].is_null());
        }
    }
    let mut e = entry("2026-09-14");
    e.proof
        .provider_record_refs
        .push("finnhub-us-holiday:missing-observation".into());
    t.publish(vec![e]);
    let a = t.at(at);
    assert_ne!(a.state, "open");
    assert_eq!(a.authority_generation, None);
}

#[test]
fn calendar_context_early_close_and_unknown_date() {
    let t = Temp::new();
    let now = epoch("2026-09-14T14:00:00-04:00");
    t.publish(vec![override_entry(
        entry("2026-09-14"),
        &[
            ("regular", "09:30:00", "13:00:00"),
            ("after", "13:00:00", "17:00:00"),
        ],
    )]);
    let c = desk_context(t.0.to_str().unwrap(), "NAS", now, &["2026-09-14".into()]).unwrap();
    assert_eq!(c.windows.iter().find(|w| w.session == "regular").unwrap().end_ts, epoch("2026-09-14T13:00:00-04:00"));
    assert_eq!(c.windows.iter().find(|w| w.session == "after").unwrap().end_ts, epoch("2026-09-14T17:00:00-04:00"));
    t.publish(vec![]);
    assert!(desk_context(t.0.to_str().unwrap(), "NAS", now, &["2026-09-14".into()]).is_err());
}

fn forming_context(t: &Temp, at: i64) -> Result<DeskAuthorityContext> {
    desk_context(t.0.to_str().unwrap(), "NAS", at, &[crate::us_session::at(at).trading_date])
}
#[test]
fn forming_context_unknown_dates() {
    let t = Temp::new();
    let at = epoch("2026-09-07T10:00:00-04:00");
    let mut e = entry("2026-09-07");
    e.state = CalendarState::Unverified;
    e.basis = e.state.basis().into();
    t.publish(vec![e]);
    assert!(forming_context(&t, at).is_err());
    t.publish(vec![]);
    assert!(forming_context(&t, at).is_err());
}
#[test]
fn context_range_generation() {
    let t = Temp::new();
    t.publish(vec![entry("2026-09-14"), entry("2026-09-15")]);
    let at = epoch("2026-09-15T10:00:00-04:00");
    let c = forming_context(&t, at).unwrap();
    let wide = desk_context(t.0.to_str().unwrap(), "NAS", at, &["2026-09-14".into(), "2026-09-15".into()]).unwrap();
    assert_ne!(c.calendar_generation, wide.calendar_generation);
}

#[test]
fn n15_f_invalid_override_hash_and_dst_boundary_fail_closed() {
    for (day, at, boundary) in [
        ("2026-03-08", "2026-03-08T03:00:00-04:00", "02:30:00"),
        ("2026-11-01", "2026-11-01T03:00:00-05:00", "01:30:00"),
    ] {
        let f = { let t = Temp::new(); t.publish(vec![override_entry(
            entry(day),
            &[("daytime_current", boundary, "04:00:00")],
        )]); t };
        assert!(forming_context(&f, epoch(at)).is_err());
    }
    let mut e = override_entry(entry("2026-09-15"), &[("regular", "09:30:00", "13:00:00")]);
    e.boundary_overrides
        .as_mut()
        .unwrap()
        .candle_slot_contract_sha256 = "0".repeat(64);
    let f = Temp::new(); f.publish(vec![e]);
    assert!(forming_context(&f, epoch("2026-09-15T10:00:00-04:00")).is_err());
}
