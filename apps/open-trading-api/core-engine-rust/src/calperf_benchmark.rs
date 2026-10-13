//! Opt-in synthetic benchmark; never reads an operating data directory.
use super::*;
use chrono::NaiveDate;
use std::{fs, time::Instant};

#[test]
#[ignore = "run explicitly for CALPERF-RS evidence"]
fn synthetic_nine_megabyte_calendar() {
    let root = std::env::temp_dir().join(format!(
        "mtd-calperf-{}-{}",
        std::process::id(),
        chrono::Utc::now().timestamp_nanos_opt().unwrap_or_default()
    ));
    let ledger_path = root.join("shared/market-calendar/market-ledger.json");
    fs::create_dir_all(ledger_path.parent().unwrap()).unwrap();
    // Reuse only reviewed offline CAL-0f proof bytes, never a production file.
    let bundle: serde_json::Value = serde_json::from_slice(
        &fs::read(
            calendar_contract::contract_dir().join("fixtures/market-calendar/cal0f-kr-exact.json"),
        )
        .unwrap(),
    )
    .unwrap();
    let case = &bundle["cases"][2];
    for (path, raw) in case["files"].as_object().unwrap() {
        let target = root.join(path);
        fs::create_dir_all(target.parent().unwrap()).unwrap();
        fs::write(target, raw.as_str().unwrap()).unwrap();
    }
    let mut entry = case["entry"].clone();
    let mut data =
        String::from("{\"schema_version\":2,\"generated_at\":\"synthetic\",\"entries\":[");
    let first = NaiveDate::from_ymd_opt(2026, 9, 24).unwrap();
    let mut count = 0;
    while data.len() < 9 * 1024 * 1024 {
        if count != 0 {
            data.push(',');
        }
        let date = (first + chrono::Duration::days(count))
            .format("%Y%m%d")
            .to_string();
        entry["date"] = date.into();
        data.push_str(&serde_json::to_string(&entry).unwrap());
        count += 1;
    }
    data.push_str("]}");
    fs::write(&ledger_path, &data).unwrap();
    let root_string = root.to_str().unwrap();
    std::env::set_var("DATA_ROOT", root_string);
    let date = "20260924";
    let timed = |label: &str, mut call: Box<dyn FnMut()>| {
        let mut samples = Vec::new();
        for _ in 0..4 {
            let start = Instant::now();
            call();
            samples.push(start.elapsed().as_secs_f64() * 1000.0);
        }
        println!("CALPERF {label} ms={samples:?}");
    };
    println!("CALPERF bytes={} entries={count}", data.len());
    timed(
        "project_live_calendar",
        Box::new(|| {
            let _ = candle_expectations::project_live_calendar(root_string, "kr", "krx", date);
        }),
    );
    timed(
        "readiness",
        Box::new(|| {
            let _ = calendar_contract::readiness();
        }),
    );
    timed(
        "load_market_calendar",
        Box::new(|| {
            assert_eq!(
                data_integrity_ledger::load_market_calendar(root_string)
                    .unwrap()
                    .entries
                    .len(),
                count as usize
            );
        }),
    );
    fs::remove_dir_all(root).unwrap();
}
