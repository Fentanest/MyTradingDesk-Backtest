//! CAL-0f retained operating evidence is an offline, hash-bound fixture.
use super::*;

fn bundle() -> serde_json::Value {
    serde_json::from_slice(
        &fs::read(
            calendar_contract::contract_dir().join("fixtures/market-calendar/cal0f-kr-exact.json"),
        )
        .unwrap(),
    )
    .unwrap()
}
fn install(root: &Path, case: &serde_json::Value) {
    for (path, raw) in case["files"].as_object().unwrap() {
        tests::write(&root.join(path), raw.as_str().unwrap());
    }
}

pub(super) fn cal0f_production_and_replay_parity() {
    for c in bundle()["cases"].as_array().unwrap() {
        let root = tests::temp_root("cal0f-parity");
        install(&root, c);
        let mut acc = CalendarAccumulator::default();
        collect_kr_provider_evidence(&root, &mut acc).unwrap();
        let date = c["date"].as_str().unwrap();
        assert!(
            acc.evidence.keys().all(|k| k.2 == date),
            "other date: {}",
            c["id"]
        );
        if c["index_open"] == true {
            let refs = CALENDAR_EVIDENCE_INDEX_SYMBOLS
                .map(|s| format!("candle-store/index/krx/D/{s}.csv"));
            let hashes = index_intersection(&refs.clone().map(|r| root.join(r)), None)
                .unwrap()
                .remove(date)
                .unwrap();
            acc.push(MarketCalendarEntry {
                market: "kr".into(),
                venue: "krx".into(),
                date: date.into(),
                basis: "confirmed".into(),
                state: CalendarState::ConfirmedOpen,
                source: "ls:kr-index-three-way-intersection".into(),
                proof: calendar_proof("ls_kr_index_three_way_intersection", refs.to_vec(), hashes),
                boundary_overrides: None,
                holiday_observation: None,
            });
        }
        let mut entries = acc.evidence.into_values().next().unwrap();
        let got = resolve_calendar_evidence(entries.clone());
        entries.reverse();
        assert_eq!(got, resolve_calendar_evidence(entries));
        let expected: MarketCalendarEntry = serde_json::from_value(c["entry"].clone()).unwrap();
        assert_eq!(got, expected, "{}", c["id"]);
        let mut ledger = MarketCalendarLedger {
            schema_version: 2,
            writer_revision: HOLIDAY_WRITER_REVISION.into(),
            generated_at: String::new(),
            entries: vec![got.clone()],
        };
        replay_market_calendar(root.to_str().unwrap(), &mut ledger).unwrap();
        assert_eq!(ledger.entries[0], got, "replay {}", c["id"]);
        if got.state == CalendarState::ConfirmedClosed || c["index_open"] == true {
            fs::remove_file(root.join(&got.proof.raw_response_refs[0])).unwrap();
            replay_market_calendar(root.to_str().unwrap(), &mut ledger).unwrap();
            assert_eq!(ledger.entries[0].state, CalendarState::Unverified);
        }
        fs::remove_dir_all(root).unwrap();
    }
}

#[test]
fn cal0f_reconcile_production_without_calls_or_record_rewrites() {
    let root = tests::temp_root("cal0f-reconcile");
    let _owner = crate::series_ledger_store::test_owner(&root);
    cal0_weekday_tests::install(&root);
    let bundle = bundle();
    for case in bundle["cases"].as_array().unwrap().iter().take(4) {
        install(&root, case);
    }
    let now = DateTime::parse_from_rfc3339("2026-09-27T21:00:00+09:00")
        .unwrap()
        .with_timezone(&Utc);
    let first = reconcile_market_calendar(root.to_str().unwrap(), now).unwrap();
    for date in ["20260924", "20260925"] {
        let e = first
            .entries
            .iter()
            .find(|e| e.market == "kr" && e.venue == "krx" && e.date == date)
            .unwrap();
        assert_eq!(e.state, CalendarState::ConfirmedClosed);
        assert!(e.boundary_overrides.is_none());
    }
    let replayed = load_market_calendar(root.to_str().unwrap()).unwrap();
    for date in ["20260924", "20260925"] {
        assert_eq!(
            replayed
                .entries
                .iter()
                .find(|e| e.venue == "krx" && e.date == date)
                .unwrap()
                .state,
            CalendarState::ConfirmedClosed
        );
    }
    let second = reconcile_market_calendar(root.to_str().unwrap(), now).unwrap();
    assert_eq!(first.entries, second.entries);
    for case in bundle["cases"].as_array().unwrap().iter().take(4) {
        for (path, raw) in case["files"].as_object().unwrap() {
            assert_eq!(
                fs::read(root.join(path)).unwrap(),
                raw.as_str().unwrap().as_bytes()
            );
        }
    }
    // 9/24's forward page contains 9/25, but cannot replace 9/25's own request.
    fs::remove_file(root.join("shared/market-calendar/provider-cache/kis-kr/20260925.json"))
        .unwrap();
    let missing = reconcile_market_calendar(root.to_str().unwrap(), now).unwrap();
    assert!(!missing
        .entries
        .iter()
        .any(|e| e.venue == "krx" && e.date == "20260925" && e.state.is_confirmed()));
    fs::remove_dir_all(root).unwrap();
}

// Give older local unit cases real request/raw binding instead of trusted flags.
pub(super) fn write_record(root: &Path, date: &str, open: &str) {
    let request = serde_json::json!({"BASS_DT":date});
    let raw = serde_json::to_vec(
        &serde_json::json!({"rt_cd":"0","output":[{"bass_dt":date,"opnd_yn":open}]}),
    )
    .unwrap();
    let hash = sha256_hex(&raw);
    let reference = format!("shared/market-calendar/provider-raw/{hash}.json");
    tests::write(&root.join(&reference), std::str::from_utf8(&raw).unwrap());
    write_json_durable(&root.join(format!("shared/market-calendar/provider-cache/kis-kr/{date}.json")), &serde_json::json!({
        "schema_version":2,"provider":"kis","market":"kr","venue":"krx","date":date,"endpoint":"/uapi/domestic-stock/v1/quotations/chk-holiday","tr":"CTCA0903R",
        "http_status":200,"provider_code":"0","request":request,"request_hash":sha256_hex(&serde_json::to_vec(&request).unwrap()),"raw_response_ref":reference,"response_hash":hash
    })).unwrap();
}
