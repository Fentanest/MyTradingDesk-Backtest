use super::tests::{n14_install_finnhub, temp_root, write};
use super::*;
// N14-A repair acceptance cases share immutable input/expected JSON with Go.
// A successful parser return or a zero-selected filter cannot replace assertions.
// The NXT wire regression runs the Python owner and the actual Rust writer on
// all 551 retained dates. Copying a Python candidate into a fake ledger was
// rejected: that test would miss writer-only additive fields such as basis.

#[test]
fn n14_a_nxt_python_projection_matches_writer_for_551_dates_and_all_bases() {
    let duplicates: Vec<serde_json::Value> = serde_json::from_slice(
        &fs::read(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../../scripts/tests/fixtures/nxt-calendar-duplicates.json"),
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(nxt_page_dates(&duplicates).unwrap().len(), 3);
    let mut conflicting = duplicates[0].clone();
    conflicting["totalAccTdQty"] = serde_json::json!(94887716);
    assert!(nxt_page_dates(&[duplicates[0].clone(), conflicting]).is_err());
    let mut second_empty = duplicates[3].clone();
    second_empty["registDt"] = serde_json::json!(duplicates[3]["registDt"].as_i64().unwrap() + 1);
    assert!(nxt_page_dates(&[duplicates[3].clone(), second_empty]).is_err());
    let root = temp_root("n14-nxt-python-wire");
    // This regression supplies no KRX/US observations; only NXT is projected.
    for seed in [
        "krx/D/001.csv",
        "krx/D/101.csv",
        "krx/D/301.csv",
        "us/D/SPI@SPX.csv",
        "us/D/DJI@DJI.csv",
    ] {
        write(&root.join("candle-store/index").join(seed), "");
    }
    let fixtures = calendar_contract::contract_dir().join("fixtures/nxt-calendar");
    let archive = root.join("nxt-archiver");
    for directory in ["calendar-raw", "calendar-proofs"] {
        fs::create_dir_all(archive.join(directory)).unwrap();
        for file in fs::read_dir(fixtures.join(directory)).unwrap() {
            let path = file.unwrap().path();
            fs::copy(
                &path,
                archive.join(directory).join(path.file_name().unwrap()),
            )
            .unwrap();
        }
    }
    fs::copy(
        fixtures.join("calendar-evidence.json"),
        archive.join("calendar-evidence.json"),
    )
    .unwrap();
    let bases = [
        CalendarState::ConfirmedOpen,
        CalendarState::ConfirmedClosed,
        CalendarState::RuleProjectedOpen,
        CalendarState::RuleProjectedClosed,
        CalendarState::Unverified,
    ]
    .into_iter()
    .map(|state| (state, state.basis()))
    .collect::<Vec<_>>();
    let scripts = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../scripts");
    let prepare = std::process::Command::new("python3")
        .env("PYTHONDONTWRITEBYTECODE", "1")
        .arg("-c")
        .arg(
            r#"import json, sys
from pathlib import Path
sys.path.insert(0, sys.argv[1])
import nxt_calendar as c
root, contract = Path(sys.argv[2]), Path(sys.argv[3])
bases = json.loads(sys.argv[4])
assert len(bases) == 5
for state, basis in bases:
    assert c.calendar_basis(state) == basis, (state, basis)
walks = list((root / 'calendar-proofs').glob('*.json'))
assert len(walks) == 1, walks
manifest = json.loads(walks[0].read_bytes())
# Exercise the real Python producer -> Rust replay with an added empty row.
payload = json.loads(c.read_raw(root, manifest['pages'][0]['response_hash']))
empty = dict(payload['dailyInfoList'][0])
for field in c.NXT_TRADE_FIELDS:
    empty[field] = 0
empty['registDt'] += 1
payload['dailyInfoList'].insert(0, empty)
payload['records'] += 1
raw = c.encode(payload)
manifest = c.walk(root, manifest['source_url'], lambda *_: (raw, payload), 3000,
                  lambda: None, '20250304', '20260905')
evidence = json.loads((root / 'calendar-evidence.json').read_bytes())
result = c.candidate(root, manifest, evidence, contract, persist=False)
assert len(result['entries']) == 551
c.atomic(root / 'calendar-candidate.json', c.encode(result))
"#,
        )
        .arg(&scripts)
        .arg(&archive)
        .arg(calendar_contract::contract_dir().join("candle-slot-contract.json"))
        .arg(serde_json::to_string(&bases).unwrap())
        .output()
        .unwrap();
    assert!(
        prepare.status.success(),
        "{}",
        String::from_utf8_lossy(&prepare.stderr)
    );
    reconcile_market_calendar(&root.to_string_lossy(), Utc::now()).unwrap();
    let verify = std::process::Command::new("python3")
        .env("PYTHONDONTWRITEBYTECODE", "1")
        .arg("-c")
        .arg(
            r#"import json, sys
from pathlib import Path
sys.path.insert(0, sys.argv[1])
import nxt_calendar as c
root = Path(sys.argv[2])
result = json.loads((root / 'nxt-archiver/calendar-candidate.json').read_bytes())
ledger = json.loads((root / 'shared/market-calendar/market-ledger.json').read_bytes())
c.verify_projection(result, ledger, '20260905')
actual = {e['date']: e for e in ledger['entries'] if e['market'] == 'kr' and e['venue'] == 'nxt' and e['date'] <= '20260905'}
assert len(actual) == len(result['entries']) == 551
assert sum(e['state'] == 'confirmed_open' for e in actual.values()) == 370
assert sum(e['state'] == 'confirmed_closed' for e in actual.values()) == 181
assert sum('boundary_overrides' in e for e in actual.values()) == 3
for entry in result['entries']:
    assert entry.keys() == actual[entry['date']].keys(), entry['date']
    assert entry == actual[entry['date']] or c.weekend_agreement(entry, actual[entry['date']]), entry['date']
print('NXT Python/Rust: 551/551 candidate components preserved (weekend unions validated); open=370 closed=181 boundaries=3; all 5 bases equal')
"#,
        )
        .arg(scripts)
        .arg(root.as_os_str())
        .output()
        .unwrap();
    assert!(
        verify.status.success(),
        "{}",
        String::from_utf8_lossy(&verify.stderr)
    );
    print!("{}", String::from_utf8_lossy(&verify.stdout));
    fs::remove_dir_all(root).unwrap();
}

fn n14_parity_bundle() -> serde_json::Value {
    serde_json::from_slice(
        &fs::read(
            calendar_contract::contract_dir().join("fixtures/market-calendar/reader-parity.json"),
        )
        .unwrap(),
    )
    .unwrap()
}
fn n14_install_case(root: &Path, bundle: &serde_json::Value, case: &serde_json::Value) {
    for (path, raw) in bundle["files"].as_object().unwrap() {
        write(&root.join(path), raw.as_str().unwrap());
    }
    for (path, raw) in case["changes"].as_object().unwrap() {
        if raw.is_null() {
            fs::remove_file(root.join(path)).unwrap();
        } else {
            write(&root.join(path), raw.as_str().unwrap());
        }
    }
    write_json_durable(&market_ledger_path(root), &case["ledger"]).unwrap();
}

#[test]
fn n14_a_readers_share_twenty_saved_ledger_and_writer_cases() {
    let bundle = n14_parity_bundle();
    let cases = bundle["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 20);
    for case in cases {
        let root = temp_root(case["name"].as_str().unwrap());
        n14_install_case(&root, &bundle, case);
        let ledger = load_market_calendar(&root.to_string_lossy()).unwrap();
        assert_eq!(ledger.entries.len(), 1);
        assert_eq!(
            serde_json::to_value(&ledger.entries[0]).unwrap(),
            case["expected"],
            "case {}",
            case["name"]
        );
        assert_eq!(
            ledger.writer_revision,
            case["expected_writer_revision"].as_str().unwrap()
        );
        fs::remove_dir_all(root).unwrap();
    }
}

#[test]
fn n14_a_four_preserved_raw_lengths_hashes_and_parsers() {
    let dir = calendar_contract::contract_dir().join("fixtures");
    let specs=[
        ("market-calendar/finnhub-market-holiday-US.json",5636,"b3e6cb4e846fd717d1e11f1c2138cf83ea5bb7e702c77e3765dd1cdfa2289367",62),
        ("market-calendar/finnhub-market-status-US.json",114,"e3ff291c30d6f4f2a31d25bd6091e1dd1b619809deafbd67ee8fae6160850994",0),
        ("nxt-calendar/calendar-raw/89ccce131de8d0c4baa6a30d62b7d2e8e3bdc872c71a21d7d81d4b667330d384.json",2049,"89ccce131de8d0c4baa6a30d62b7d2e8e3bdc872c71a21d7d81d4b667330d384",17),
        ("nxt-calendar/calendar-raw/2f66d968b9063f5827da0f361159d1c87d9e281c810e8c321ebad2039e111e1b.json",1963,"2f66d968b9063f5827da0f361159d1c87d9e281c810e8c321ebad2039e111e1b",16),
    ];
    for (index, (path, length, hash, count)) in specs.into_iter().enumerate() {
        let mut raw = fs::read(dir.join(path)).unwrap();
        if index == 0 {
            raw.pop();
        }
        assert_eq!(raw.len(), length, "{path}");
        assert_eq!(sha256_hex(&raw), hash, "{path}");
        let value: serde_json::Value = serde_json::from_slice(&raw).unwrap();
        match index {
            0 => {
                let (rows, coverage) = parse_finnhub_holiday_raw(
                    &raw,
                    "2026-09-08T00:00:00Z".into(),
                    &format!("shared/market-calendar/provider-raw/{hash}.json"),
                    hash,
                    &finnhub_semantic_request_hash(),
                )
                .unwrap();
                assert_eq!(rows.len(), count);
                assert!(coverage.coverage_years.is_empty());
            }
            1 => {
                assert_eq!(
                    value,
                    serde_json::json!({"exchange":"US","holiday":"Labor Day","isOpen":false,"session":null,"timezone":"America/New_York","t":1788782617})
                );
            }
            _ => {
                assert_eq!(value["block1"].as_array().unwrap().len(), count);
                // Run the actual Python KRX owner parser on each retained entity.
                let scripts = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../scripts");
                let output=std::process::Command::new("python3").arg("-c").arg("import sys;sys.path.insert(0,sys.argv[1]);import krx_calendar as k;from pathlib import Path;print(len(k.holidays(Path(sys.argv[2]).read_bytes(),sys.argv[3])))")
                    .arg(scripts).arg(dir.join(path)).arg(if index==2 {"2026"} else {"2027"}).output().unwrap();
                assert!(
                    output.status.success(),
                    "{}",
                    String::from_utf8_lossy(&output.stderr)
                );
                assert_eq!(
                    String::from_utf8_lossy(&output.stdout).trim(),
                    count.to_string()
                );
            }
        }
    }
}

#[test]
fn n14_a_metadata_preserves_all_four_us_session_slots() {
    use crate::candle_expectations::{ExpectationEngine, SlotOutcome};
    let bundle = n14_parity_bundle();
    let root = temp_root("n14-slots");
    let case = bundle["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == "early_valid")
        .unwrap();
    n14_install_case(&root, &bundle, case);
    let after = load_market_calendar(&root.to_string_lossy()).unwrap();
    let mut before = after.clone();
    before.entries[0].holiday_observation = None;
    // Only metadata changes, so both proof/window authorities are held constant.
    write_json_durable(&market_ledger_path(&root), &before).unwrap();
    // The production reader replays holiday-bound refs, so use an in-memory
    // authority to compare the identical entry with/without optional metadata.
    #[derive(Clone)]
    struct Authority(MarketCalendarEntry);
    impl crate::candle_expectations::Calendar for Authority {
        fn entry(&self, market: &str, venue: &str, _: NaiveDate) -> Result<MarketCalendarEntry> {
            assert_eq!((market, venue), ("us", "regular"));
            Ok(self.0.clone())
        }
    }
    let ordinary = crate::candle_expectations::tests::ordinary(
        "us",
        "regular",
        NaiveDate::from_ymd_opt(2026, 11, 27).unwrap(),
    );
    let mut with_metadata = ordinary.clone();
    with_metadata.holiday_observation = after.entries[0].holiday_observation.clone();
    let a = ExpectationEngine::with_calendar(
        Authority(ordinary),
        &calendar_contract::contract_dir(),
        60,
    )
    .unwrap();
    let b = ExpectationEngine::with_calendar(
        Authority(with_metadata),
        &calendar_contract::contract_dir(),
        60,
    )
    .unwrap();
    assert!(after.entries[0].boundary_overrides.is_none());
    let date = NaiveDate::from_ymd_opt(2026, 11, 27).unwrap();
    let mut total = 0;
    for (session, count) in [
        ("daytime", 480),
        ("premarket", 330),
        ("regular", 390),
        ("after", 240),
    ] {
        let pre = a.expected_slots(session, date, "1m").unwrap();
        let post = b.expected_slots(session, date, "1m").unwrap();
        assert_eq!(
            serde_json::to_value(&pre).unwrap(),
            serde_json::to_value(&post).unwrap(),
            "{session}"
        );
        let SlotOutcome::Available { slots, .. } = post else {
            panic!("{session} must exercise actual slots")
        };
        assert_eq!(slots.len(), count);
        total += slots.len();
    }
    assert!(total > 390);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn n14_a_snapshot_io_distinguishes_absence_permissions_and_invalid_last_good() {
    use std::os::unix::fs::PermissionsExt;
    let root = temp_root("n14-io");
    let directory = root.join("shared/market-calendar/provider-cache/finnhub-us-holiday");
    assert!(latest_valid_finnhub_snapshot(&root).unwrap().is_none());
    let record = n14_install_finnhub(&root, "20260907", "2026-09-08T00:00:00Z");
    for path in [
        &directory,
        &directory.join("20260907.json"),
        &root.join(&record.raw_response_ref),
    ] {
        let prior = fs::metadata(path).unwrap().permissions();
        fs::set_permissions(path, fs::Permissions::from_mode(0o0)).unwrap();
        let result = latest_valid_finnhub_snapshot(&root);
        fs::set_permissions(path, prior).unwrap();
        let error = result.unwrap_err();
        assert!(is_calendar_io_failure(&error));
        assert!(format!("{error:#}").contains("Permission denied"));
    }
    // A directory in place of a .json snapshot produces an actual read failure.
    fs::create_dir(directory.join("20260908.json")).unwrap();
    assert!(is_calendar_io_failure(
        &latest_valid_finnhub_snapshot(&root).unwrap_err()
    ));
    fs::remove_dir(directory.join("20260908.json")).unwrap();
    write(&directory.join("20260908.json"), "not-json");
    assert_eq!(
        latest_valid_finnhub_snapshot(&root)
            .unwrap()
            .unwrap()
            .1
            .date,
        "20260907"
    );
    fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn n14_a_http_wire_known_unknown_invalid_and_reader_error() {
    use axum::{extract::Query, http::StatusCode, routing::get, Router};
    let bundle = n14_parity_bundle();
    let root = temp_root("n14-wire");
    n14_install_case(&root, &bundle, &bundle["cases"][0]);
    let data_root = root.to_string_lossy().to_string();
    let app = Router::new().route(
        "/api/market-calendar",
        get(move |Query(query): Query<crate::MarketCalendarQuery>| {
            let root = data_root.clone();
            async move {
                crate::market_calendar_response(
                    &root,
                    &query,
                    DateTime::parse_from_rfc3339("2026-09-08T01:00:00Z")
                        .unwrap()
                        .with_timezone(&Utc),
                )
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    for (query, status, expected) in [
        (
            "market=us&date=20260907",
            StatusCode::OK,
            serde_json::json!({"state":"confirmed_closed","basis":"confirmed","reason":"explicit_holiday","proof":bundle["cases"][0]["expected"]["proof"],"observed_at":"2026-09-08T00:00:00Z","coverage":bundle["cases"][0]["expected"]["holiday_observation"]["coverage"],"refresh_status":"fresh","holiday_observation":bundle["cases"][0]["expected"]["holiday_observation"]}),
        ),
        (
            "market=us&date=20280912",
            StatusCode::OK,
            serde_json::json!({"state":"unverified","basis":"unverified","reason":"evidence_absent","proof":null,"observed_at":"2026-09-08T00:00:00Z","coverage":bundle["cases"][0]["expected"]["holiday_observation"]["coverage"],"refresh_status":"fresh"}),
        ),
        (
            "market=kr&date=20260924",
            StatusCode::BAD_REQUEST,
            serde_json::json!({"status":"error","reason":"invalid_request: KR venue is required"}),
        ),
    ] {
        let response = reqwest::get(format!("http://{address}/api/market-calendar?{query}"))
            .await
            .unwrap();
        assert_eq!(response.status(), status);
        let body = response.bytes().await.unwrap();
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&body).unwrap(),
            expected
        );
    }
    let directory = root.join("shared/market-calendar/provider-cache/finnhub-us-holiday");
    fs::create_dir(directory.join("20260908.json")).unwrap();
    let response = reqwest::get(format!(
        "http://{address}/api/market-calendar?market=us&date=20260907"
    ))
    .await
    .unwrap();
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    let value: serde_json::Value =
        serde_json::from_slice(&response.bytes().await.unwrap()).unwrap();
    server.abort();
    assert_eq!(
        value,
        serde_json::json!({"status":"error","reason":"calendar_reader_unavailable","message":format!("read Finnhub snapshot {}",directory.join("20260908.json").display())})
    );
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn n14_a_snapshot_iterator_failure_is_reader_error() {
    let result = finnhub_snapshot_paths(
        [
            Ok(PathBuf::from("good.json")),
            Err(std::io::Error::from_raw_os_error(5)),
        ],
        Path::new("fixture-directory"),
    );
    let error = result.unwrap_err();
    assert!(is_calendar_io_failure(&error));
    assert_eq!(
        error.to_string(),
        "iterate Finnhub snapshot directory fixture-directory"
    );
}

#[test]
fn n14_a_weekend_coverage_freshness_and_nxt_axis_are_independent() {
    let bundle = n14_parity_bundle();
    let root = temp_root("n14-axis");
    n14_install_case(&root, &bundle, &bundle["cases"][0]);
    let mut ledger: MarketCalendarLedger =
        serde_json::from_value(bundle["cases"][0]["ledger"].clone()).unwrap();
    for (venue, state) in [
        ("krx", CalendarState::RuleProjectedClosed),
        ("nxt", CalendarState::ConfirmedOpen),
    ] {
        ledger.entries.push(MarketCalendarEntry {
            basis: state.basis().into(),
            market: "kr".into(),
            venue: venue.into(),
            date: "20260924".into(),
            state,
            source: "fixture-axis".into(),
            proof: calendar_proof("fixture-axis", vec![], vec![]),
            boundary_overrides: None,
            holiday_observation: None,
        });
    }
    write_json_durable(&market_ledger_path(&root), &ledger).unwrap();
    let now = DateTime::parse_from_rfc3339("2026-09-08T01:00:00Z")
        .unwrap()
        .with_timezone(&Utc);
    for (market, venue, date, expected) in [
        ("kr", "krx", "20260924", CalendarState::RuleProjectedClosed),
        ("kr", "nxt", "20260924", CalendarState::ConfirmedOpen),
        ("kr", "nxt", "20260907", CalendarState::Unverified),
        ("us", "regular", "20260912", CalendarState::Unverified),
        ("us", "regular", "20280103", CalendarState::Unverified),
    ] {
        assert_eq!(
            query_market_calendar(&root.to_string_lossy(), market, Some(venue), date, now)
                .unwrap()
                .state,
            expected
        );
    }
    for (age, expected) in [
        (chrono::Duration::hours(47), "fresh"),
        (
            chrono::Duration::hours(47) + chrono::Duration::seconds(1),
            "stale",
        ),
    ] {
        assert_eq!(
            query_market_calendar(&root.to_string_lossy(), "us", None, "20260907", now + age)
                .unwrap()
                .refresh_status,
            expected
        );
    }
    let stale = query_market_calendar(
        &root.to_string_lossy(),
        "us",
        None,
        "20260907",
        now + chrono::Duration::hours(49),
    )
    .unwrap();
    assert_eq!(stale.state, CalendarState::ConfirmedClosed);
    assert_eq!(stale.refresh_status, "stale");
    assert!(stale.coverage.unwrap().coverage_years.is_empty());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn n14_a_kr_other_dates_are_diagnostic_only() {
    let root = temp_root("n14-kr-evidence");
    let dir = root.join("shared/market-calendar/provider-cache/kis-kr");
    for date in ["20260907", "20260908", "20260909"] {
        write_json_durable(
            &dir.join(format!("{date}.json")),
            &serde_json::json!({
                "schema_version":2,"provider":"kis","date":date,"schema_ok":true,"completed":true,
                "days":[{"date":"20260924","opnd_yn":"N"}]
            }),
        )
        .unwrap();
    }
    let mut accumulator = CalendarAccumulator::default();
    collect_kr_provider_evidence(&root, &mut accumulator).unwrap();
    let entries = accumulator.finalize();
    assert_eq!(entries.len(), 3);
    assert!(entries
        .values()
        .all(|e| e.state == CalendarState::Unverified && e.date != "20260924"));
    fs::remove_dir_all(root).unwrap();
}
