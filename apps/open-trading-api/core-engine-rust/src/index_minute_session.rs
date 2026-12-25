//! Shared regular-session predicate for index minute bars (D545/D546).
//!
//! US index t3518 labels are interval-end times (ET); Korean index KIS labels
//! are interval-start times (KST). Collection, the D545 offline cleanup and
//! later readers all call this single module so the session boundary cannot
//! drift between writers and readers.

use std::collections::BTreeMap;

use chrono::{DateTime, Datelike, NaiveDate, NaiveTime, Timelike};
use chrono_tz::{America::New_York, Asia::Seoul};

use crate::candle::Candle;
use crate::data_integrity_ledger::CalendarState;

const US_DEFAULT_OPEN_SECS: i64 = 9 * 3600 + 30 * 60;
const US_DEFAULT_CLOSE_SECS: i64 = 16 * 3600;

fn is_us_market(market: &str) -> bool {
    market.trim().eq_ignore_ascii_case("us")
}

fn clock_seconds(value: &str) -> Option<i64> {
    let value = value.trim();
    ["%H:%M:%S", "%H:%M"].iter().find_map(|format| {
        NaiveTime::parse_from_str(value, format)
            .ok()
            .map(|time| i64::from(time.num_seconds_from_midnight()))
    })
}

/// Confirmed open regular-session windows keyed by local trading date.
pub fn regular_session_window_map(
    data_root: &str,
    market: &str,
) -> BTreeMap<NaiveDate, (i64, i64)> {
    let Ok(ledger) = crate::data_integrity_ledger::load_market_calendar(data_root) else {
        return BTreeMap::new();
    };
    let us = is_us_market(market);
    let default_open = if us {
        US_DEFAULT_OPEN_SECS
    } else {
        i64::from(crate::domestic_session::boundary("krx_regular_open"))
    };
    let mut windows = BTreeMap::new();
    for entry in ledger.entries {
        let target = if us {
            entry.market == "us" && entry.venue == "regular"
        } else {
            entry.market == "kr" && entry.venue == "krx"
        };
        if !target || entry.basis != "confirmed" || entry.state != CalendarState::ConfirmedOpen {
            continue;
        }
        let Ok(date) = NaiveDate::parse_from_str(&entry.date, "%Y%m%d") else {
            continue;
        };
        let boundary_window = entry.boundary_overrides.as_ref().and_then(|overrides| {
            overrides
                .windows
                .iter()
                .find(|window| window.window_code == "regular")
                .and_then(|window| {
                    let open = clock_seconds(&window.start)?;
                    let close = clock_seconds(&window.end)?;
                    (open < close).then_some((open, close))
                })
        });
        let window = boundary_window.or_else(|| {
            let observation = entry.holiday_observation.as_ref()?;
            if observation.kind != "early_close" {
                return None;
            }
            let close = clock_seconds(observation.regular_close_local.as_deref()?)?;
            Some((default_open, close))
        });
        if let Some(window) = window {
            windows.insert(date, window);
        }
    }
    windows
}

/// Parse `1m`..`240m` minute timeframes, normalizing whitespace and case.
pub fn timeframe_minutes(timeframe: &str) -> Option<i64> {
    let normalized = timeframe.trim().to_ascii_lowercase();
    let minutes = normalized.strip_suffix('m')?.trim().parse::<i64>().ok()?;
    (1..=240).contains(&minutes).then_some(minutes)
}

/// Whether one timestamp belongs to a regular index minute session window.
pub fn is_regular_index_minute_bar(
    market: &str,
    timeframe_minutes: i64,
    ts: i64,
    window_override: Option<(i64, i64)>,
) -> bool {
    if timeframe_minutes <= 0 {
        return false;
    }
    let Some(utc) = DateTime::from_timestamp(ts, 0) else {
        return false;
    };
    if is_us_market(market) {
        let et = utc.with_timezone(&New_York);
        if et.weekday().number_from_monday() > 5 {
            return false;
        }
        let (regular_open, regular_close) =
            window_override.unwrap_or((US_DEFAULT_OPEN_SECS, US_DEFAULT_CLOSE_SECS));
        let end_secs = i64::from(et.num_seconds_from_midnight());
        let start_secs = end_secs - timeframe_minutes * 60;
        start_secs < regular_close && end_secs > regular_open
    } else {
        let kst = utc.with_timezone(&Seoul);
        if kst.weekday().number_from_monday() > 5 {
            return false;
        }
        let (regular_open, regular_close) = window_override.unwrap_or_else(|| {
            (
                i64::from(crate::domestic_session::boundary("krx_regular_open")),
                i64::from(crate::domestic_session::boundary("krx_session_close")),
            )
        });
        let start_secs = i64::from(kst.num_seconds_from_midnight());
        start_secs >= regular_open && start_secs <= regular_close
    }
}

/// Apply the confirmed local-date window from the market calendar, falling
/// back to the default regular session when the date is absent.
pub fn is_regular_index_minute_bar_with_calendar(
    market: &str,
    timeframe_minutes: i64,
    ts: i64,
    windows: &BTreeMap<NaiveDate, (i64, i64)>,
) -> bool {
    let Some(utc) = DateTime::from_timestamp(ts, 0) else {
        return false;
    };
    let local_date = if is_us_market(market) {
        utc.with_timezone(&New_York).date_naive()
    } else {
        utc.with_timezone(&Seoul).date_naive()
    };
    is_regular_index_minute_bar(
        market,
        timeframe_minutes,
        ts,
        windows.get(&local_date).copied(),
    )
}

/// Batch filter usable by readers and offline tools.
pub fn filter_regular_index_minute_bars(
    data_root: Option<&str>,
    market: &str,
    timeframe: &str,
    candles: Vec<Candle>,
) -> Vec<Candle> {
    let Some(minutes) = timeframe_minutes(timeframe) else {
        return candles;
    };
    let windows = data_root
        .map(|root| regular_session_window_map(root, market))
        .unwrap_or_default();
    candles
        .into_iter()
        .filter(|candle| {
            is_regular_index_minute_bar_with_calendar(market, minutes, candle.ts, &windows)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calendar_contract::{BoundaryOverrides, BoundaryWindow};
    use crate::data_integrity_ledger::{
        CalendarProof, HolidayObservation, MarketCalendarEntry, MarketCalendarLedger,
    };
    use crate::test_temp::TestTempDir;
    use sha2::{Digest, Sha256};

    fn sha_hex(bytes: &[u8]) -> String {
        format!("{:x}", Sha256::digest(bytes))
    }

    fn write_file(path: &std::path::Path, content: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, content).unwrap();
    }

    fn finalize_proof(mut proof: CalendarProof) -> CalendarProof {
        proof.proof_id.clear();
        proof.proof_id = sha_hex(&serde_json::to_vec(&proof).unwrap());
        proof
    }

    fn et_ts(date: &str, time: &str) -> i64 {
        crate::us_session::local_yyyymmdd_hhmmss_to_epoch(date, time)
    }

    fn kst_ts(date: &str, time: &str) -> i64 {
        chrono::DateTime::parse_from_rfc3339(&format!(
            "{}-{}-{}T{}:{}:{}+09:00",
            &date[0..4],
            &date[4..6],
            &date[6..8],
            &time[0..2],
            &time[2..4],
            &time[4..6]
        ))
        .unwrap()
        .timestamp()
    }

    fn empty_entry(market: &str, venue: &str, date: &str) -> MarketCalendarEntry {
        MarketCalendarEntry {
            basis: "confirmed".into(),
            market: market.into(),
            venue: venue.into(),
            date: date.into(),
            state: CalendarState::ConfirmedOpen,
            source: "fixture:boundary".into(),
            proof: CalendarProof {
                import: None,
                official: None,
                proof_id: String::new(),
                kind: "fixture_boundary".into(),
                provider_record_refs: Vec::new(),
                raw_response_refs: Vec::new(),
                request_hashes: Vec::new(),
                response_hashes: Vec::new(),
                end_proofs: Vec::new(),
                source_refs: Vec::new(),
                source_row_hashes: Vec::new(),
            },
            boundary_overrides: None,
            holiday_observation: None,
        }
    }

    fn write_ledger(root: &std::path::Path, entries: Vec<MarketCalendarEntry>) {
        let ledger = MarketCalendarLedger {
            schema_version: 2,
            writer_revision: "n14-holiday-observation-writer-v1".into(),
            generated_at: "2026-09-08T00:00:00Z".into(),
            entries,
        };
        write_file(
            &root.join("shared/market-calendar/market-ledger.json"),
            &serde_json::to_string(&ledger).unwrap(),
        );
    }

    fn install_finnhub_2023_early_close(root: &std::path::Path) {
        let bundle: serde_json::Value = serde_json::from_str(include_str!(
            "../../contracts/fixtures/market-calendar/reader-parity.json"
        ))
        .unwrap();
        for (path, content) in bundle["files"].as_object().unwrap() {
            write_file(&root.join(path), content.as_str().unwrap());
        }
        let seed_refs: Vec<String> = ["SPI@SPX", "DJI@DJI"]
            .iter()
            .map(|symbol| format!("candle-store/index/us/D/{symbol}.csv"))
            .collect();
        let day = NaiveDate::from_ymd_opt(2023, 11, 24).unwrap();
        let ts = day.and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp();
        let line = format!("{ts},10,11,9,10,1");
        let row_hash = sha_hex(line.as_bytes());
        for reference in &seed_refs {
            write_file(&root.join(reference), &format!("{line}\n"));
        }
        let provider_ref = "shared/market-calendar/provider-cache/finnhub-us-holiday/20260907.json";
        let record: serde_json::Value =
            serde_json::from_str(bundle["files"][provider_ref].as_str().unwrap()).unwrap();
        let observation: HolidayObservation =
            serde_json::from_value(record["holiday_observations"]["20231124"].clone()).unwrap();
        let raw_ref = record["raw_response_ref"].as_str().unwrap().to_string();
        let request_hash = record["request_hash"].as_str().unwrap().to_string();
        let response_hash = record["response_hash"].as_str().unwrap().to_string();
        let mut source_refs = seed_refs;
        source_refs.push("finnhub:20260907".into());
        let proof = finalize_proof(CalendarProof {
            import: None,
            official: None,
            proof_id: String::new(),
            kind: "fixture_early_close_union".into(),
            provider_record_refs: vec![provider_ref.into()],
            raw_response_refs: vec![raw_ref],
            request_hashes: vec![request_hash],
            response_hashes: vec![response_hash],
            end_proofs: vec!["complete_explicit_date_snapshot".into()],
            source_refs,
            source_row_hashes: vec![row_hash],
        });
        let mut entry = empty_entry("us", "regular", "20231124");
        entry.source = "ls:SPX-DJI-intersection".into();
        entry.proof = proof;
        entry.holiday_observation = Some(observation);
        write_ledger(root, vec![entry]);
    }

    #[test]
    fn bt116_session_timeframe_normalization() {
        assert_eq!(timeframe_minutes("1m"), Some(1));
        assert_eq!(timeframe_minutes(" 240M "), Some(240));
        assert_eq!(timeframe_minutes("5m"), Some(5));
        assert_eq!(timeframe_minutes("0m"), None);
        assert_eq!(timeframe_minutes("241m"), None);
        for period in ["D", "W", "M", "Y", "", "60"] {
            assert_eq!(timeframe_minutes(period), None, "{period}");
        }
    }

    #[test]
    fn bt116_session_us_normal_day_and_weekend_boundaries() {
        for date in ["20261214", "20260615"] {
            assert!(!is_regular_index_minute_bar("us", 1, et_ts(date, "093000"), None));
            assert!(is_regular_index_minute_bar("us", 1, et_ts(date, "093100"), None));
            assert!(is_regular_index_minute_bar("us", 1, et_ts(date, "160000"), None));
            assert!(!is_regular_index_minute_bar("US", 1, et_ts(date, "160100"), None));
            for (minutes, time) in [
                (5, "160500"),
                (60, "170000"),
                (120, "180000"),
                (240, "200000"),
            ] {
                assert!(
                    !is_regular_index_minute_bar("us", minutes, et_ts(date, time), None),
                    "{date} {minutes}m {time}"
                );
            }
        }
        assert!(!is_regular_index_minute_bar(
            "us",
            1,
            et_ts("20261212", "100000"),
            None
        ));
        assert!(!is_regular_index_minute_bar("us", 0, et_ts("20261214", "093100"), None));
    }

    #[test]
    fn bt116_session_us_early_close_overlap_and_calendar_schemas() {
        let early = Some((9 * 3600 + 30 * 60, 13 * 3600));
        let date = "20261214";
        assert!(is_regular_index_minute_bar("us", 1, et_ts(date, "130000"), early));
        assert!(!is_regular_index_minute_bar("us", 1, et_ts(date, "130100"), early));
        assert!(is_regular_index_minute_bar("us", 5, et_ts(date, "130000"), early));
        assert!(!is_regular_index_minute_bar("us", 5, et_ts(date, "130500"), early));
        assert!(is_regular_index_minute_bar("us", 60, et_ts(date, "130000"), early));
        assert!(!is_regular_index_minute_bar("us", 60, et_ts(date, "140000"), early));
        assert!(is_regular_index_minute_bar("us", 120, et_ts(date, "140000"), early));
        assert!(!is_regular_index_minute_bar("us", 120, et_ts(date, "160000"), early));
        assert!(is_regular_index_minute_bar("us", 240, et_ts(date, "160000"), early));
        assert!(!is_regular_index_minute_bar("us", 240, et_ts(date, "200000"), early));

        let temp = TestTempDir::new("bt116-session-us-calendar");
        let mut override_entry = empty_entry("us", "regular", "20261127");
        override_entry.boundary_overrides = Some(BoundaryOverrides {
            suppressed_windows: Vec::new(),
            timezone: "America/New_York".into(),
            windows: vec![BoundaryWindow {
                window_code: "regular".into(),
                start: "09:30".into(),
                end: "13:00".into(),
            }],
            candle_slot_contract_sha256: "fixture".into(),
            boundary_proof_id: "fixture".into(),
        });
        let mut unverified = empty_entry("us", "regular", "20261126");
        unverified.state = CalendarState::Unverified;
        unverified.basis = "unverified".into();
        write_ledger(temp.as_ref(), vec![override_entry, unverified]);
        let windows = regular_session_window_map(temp.as_str(), "us");
        assert_eq!(
            windows.get(&NaiveDate::from_ymd_opt(2026, 11, 27).unwrap()),
            Some(&(9 * 3600 + 30 * 60, 13 * 3600))
        );
        assert!(!windows.contains_key(&NaiveDate::from_ymd_opt(2026, 11, 26).unwrap()));
        let close_date = "20261127";
        assert!(!is_regular_index_minute_bar_with_calendar(
            "us",
            5,
            et_ts(close_date, "130500"),
            &windows
        ));
        assert!(is_regular_index_minute_bar_with_calendar(
            "us",
            120,
            et_ts(close_date, "140000"),
            &windows
        ));
        assert!(!is_regular_index_minute_bar_with_calendar(
            "us",
            120,
            et_ts(close_date, "160000"),
            &windows
        ));
        assert!(is_regular_index_minute_bar_with_calendar(
            "us",
            240,
            et_ts(close_date, "160000"),
            &windows
        ));
        assert!(!is_regular_index_minute_bar_with_calendar(
            "us",
            240,
            et_ts(close_date, "200000"),
            &windows
        ));
        // Missing/unconfirmed date falls back to the 16:00 default.
        assert!(is_regular_index_minute_bar_with_calendar(
            "us",
            1,
            et_ts("20261126", "160000"),
            &windows
        ));
        assert!(!is_regular_index_minute_bar_with_calendar(
            "us",
            1,
            et_ts("20261126", "160100"),
            &windows
        ));
        assert!(regular_session_window_map("/nonexistent/bt116", "us").is_empty());

        let finnhub = TestTempDir::new("bt116-session-us-finnhub");
        install_finnhub_2023_early_close(finnhub.as_ref());
        let windows = regular_session_window_map(finnhub.as_str(), "us");
        assert_eq!(
            windows.get(&NaiveDate::from_ymd_opt(2023, 11, 24).unwrap()),
            Some(&(9 * 3600 + 30 * 60, 13 * 3600))
        );
        let holiday_date = "20231124";
        assert!(!is_regular_index_minute_bar_with_calendar(
            "us",
            5,
            et_ts(holiday_date, "130500"),
            &windows
        ));
        assert!(is_regular_index_minute_bar_with_calendar(
            "us",
            120,
            et_ts(holiday_date, "140000"),
            &windows
        ));
        assert!(!is_regular_index_minute_bar_with_calendar(
            "us",
            120,
            et_ts(holiday_date, "160000"),
            &windows
        ));
        assert!(is_regular_index_minute_bar_with_calendar(
            "us",
            240,
            et_ts(holiday_date, "160000"),
            &windows
        ));
        assert!(!is_regular_index_minute_bar_with_calendar(
            "us",
            240,
            et_ts(holiday_date, "200000"),
            &windows
        ));

        let candles = vec![
            Candle::new(et_ts(holiday_date, "130000"), 1., 1., 1., 1., 0.),
            Candle::new(et_ts(holiday_date, "130100"), 1., 1., 1., 1., 0.),
        ];
        let filtered = filter_regular_index_minute_bars(
            Some(finnhub.as_str()),
            "us",
            "1m",
            candles,
        );
        assert_eq!(
            filtered.iter().map(|candle| candle.ts).collect::<Vec<_>>(),
            vec![et_ts(holiday_date, "130000")]
        );
        let daily = vec![Candle::new(et_ts("20261127", "130100"), 1., 1., 1., 1., 0.)];
        assert_eq!(
            filter_regular_index_minute_bars(None, "us", "D", daily.clone()).len(),
            1
        );
    }

    #[test]
    fn bt116_session_kr_boundaries_and_special_override() {
        let date = "20260902";
        assert!(!is_regular_index_minute_bar("kr", 1, kst_ts(date, "085900"), None));
        assert!(is_regular_index_minute_bar("kr", 1, kst_ts(date, "090000"), None));
        assert!(is_regular_index_minute_bar("krx", 1, kst_ts(date, "153000"), None));
        assert!(!is_regular_index_minute_bar("kr", 1, kst_ts(date, "153100"), None));
        assert!(!is_regular_index_minute_bar("kr", 1, kst_ts(date, "153200"), None));
        assert!(!is_regular_index_minute_bar("kr", 1, kst_ts("20260905", "100000"), None));
        let special = Some((10 * 3600, 16 * 3600 + 30 * 60));
        assert!(!is_regular_index_minute_bar("kr", 1, kst_ts(date, "095900"), special));
        assert!(is_regular_index_minute_bar("kr", 1, kst_ts(date, "100000"), special));
        assert!(is_regular_index_minute_bar("kr", 1, kst_ts(date, "163000"), special));
        assert!(!is_regular_index_minute_bar("kr", 1, kst_ts(date, "163100"), special));

        let temp = TestTempDir::new("bt116-session-kr-calendar");
        let mut entry = empty_entry("kr", "krx", "20260102");
        entry.boundary_overrides = Some(BoundaryOverrides {
            suppressed_windows: Vec::new(),
            timezone: "Asia/Seoul".into(),
            windows: vec![BoundaryWindow {
                window_code: "regular".into(),
                start: "10:00:00".into(),
                end: "16:30:00".into(),
            }],
            candle_slot_contract_sha256: "fixture".into(),
            boundary_proof_id: "fixture".into(),
        });
        write_ledger(temp.as_ref(), vec![entry]);
        let windows = regular_session_window_map(temp.as_str(), "kr");
        assert_eq!(
            windows.get(&NaiveDate::from_ymd_opt(2026, 1, 2).unwrap()),
            Some(&(10 * 3600, 16 * 3600 + 30 * 60))
        );
        let special_date = "20260102";
        assert!(!is_regular_index_minute_bar_with_calendar(
            "kr",
            1,
            kst_ts(special_date, "095900"),
            &windows
        ));
        assert!(is_regular_index_minute_bar_with_calendar(
            "kr",
            1,
            kst_ts(special_date, "100000"),
            &windows
        ));
        assert!(is_regular_index_minute_bar_with_calendar(
            "kr",
            1,
            kst_ts(special_date, "163000"),
            &windows
        ));
        assert!(!is_regular_index_minute_bar_with_calendar(
            "kr",
            1,
            kst_ts(special_date, "163100"),
            &windows
        ));
        assert!(is_regular_index_minute_bar_with_calendar(
            "kr",
            1,
            kst_ts("20260105", "153000"),
            &windows
        ));
        assert!(!is_regular_index_minute_bar_with_calendar(
            "kr",
            1,
            kst_ts("20260105", "153100"),
            &windows
        ));
    }
}
