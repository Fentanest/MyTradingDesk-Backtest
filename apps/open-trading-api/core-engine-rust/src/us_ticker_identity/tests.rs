use super::*;

#[test]
fn tr1_registry_schema_duplicates_dates_and_approved_inventory() {
    let r = parse(SOURCE).unwrap();
    assert_eq!(r.entries.len(), 112);
    assert_eq!(
        r.entries
            .iter()
            .filter(|e| e.status == Status::ReuseConfirmed)
            .count(),
        17
    );
    assert_eq!(
        r.entries
            .iter()
            .filter(|e| e.status == Status::IdentityUnverified)
            .count(),
        94
    );
    for replacement in [
        SOURCE.replace("\"schema_version\": 2", "\"schema_version\": 3"),
        SOURCE.replace("2020-06-26", "2020-02-30"),
        SOURCE.replace("\"AGL\"", "\"ACI\""),
        SOURCE.replace("2016-01-15", "2022-01-15"),
    ] {
        assert!(parse(&replacement).is_err());
    }
    let mut bad: serde_json::Value = serde_json::from_str(SOURCE).unwrap();
    bad["entries"][18]["valid_from"] = "2020-01-01".into();
    assert!(parse(&bad.to_string()).is_err());
}

fn row(day: &str) -> Candle {
    Candle::new(
        NaiveDate::parse_from_str(day, "%Y-%m-%d")
            .unwrap()
            .and_hms_opt(0, 0, 0)
            .unwrap()
            .and_utc()
            .timestamp(),
        10.,
        10.,
        10.,
        10.,
        0.,
    )
}

#[test]
fn tr1_exact_boundaries_et_minutes_and_unverified_annotation() {
    assert!(excluded("GPRO", "D", &row("2014-06-25")));
    assert!(!excluded("GPRO", "D", &row("2014-06-26")));
    assert!(excluded("GPRO", "1m", &row("2014-06-26")));
    let mut open = row("2014-06-26");
    open.ts += 4 * 3600;
    assert!(!excluded("GPRO", "1m", &open));
    assert!(excluded("SCKT", "D", &row("2013-03-12")));
    assert!(excluded("SCKT", "D", &row("2016-06-21")));
    assert!(excluded("SCKT", "D", &row("2013-03-11")));
    assert!(!excluded("SCKT", "D", &row("2016-06-22")));
    let mut real = row("2014-01-02");
    real.volume = 1.;
    assert!(!excluded("SCKT", "D", &real));
    real.volume = 0.;
    real.high = 11.;
    assert!(!excluded("SCKT", "D", &real));
    assert!(!excluded("ACET", "D", &row("1970-01-02")));
    assert_eq!(annotation("ACET")["status"], "identity_unverified");
    assert_eq!(
        summary()["identity_unverified"].as_array().unwrap().len(),
        94
    );
    assert!(
        !coordinate_excluded("", "candle-store/equity/krx/D/GPRO.csv", &row("1970-01-02")).unwrap()
    );
}

#[test]
fn tr1_observation_marks_identity_without_changing_rows() {
    let f = crate::ls_rest::OverseasChartFetch::default();
    let metadata = crate::us_chart_observation::minute_metadata("ACET", &[], &f);
    assert_eq!(metadata["ticker_identity"]["status"], "identity_unverified");
    assert_eq!(metadata["contract"], "uc2_api_observation_v1");
}

#[test]
fn tr1_fix1_sckt_early_synthetic_and_tw_exchange() {
    for day in [
        "2011-12-01",
        "2011-12-26",
        "2012-02-20",
        "2012-04-06",
        "2012-09-03",
        "2012-09-14",
        "2013-03-11",
    ] {
        assert!(excluded("SCKT", "D", &row(day)), "{day}");
    }
    assert!(!excluded("SCKT", "D", &row("2011-11-30")));
    assert_eq!(annotation("TW")["exchange"], "NAS");
}

// A guard declared before the owner removes only this test's unique root after
// all owner/permit handles have dropped, including on assertion failure.
pub(crate) struct TempRoot(pub std::path::PathBuf);
impl TempRoot {
    pub(crate) fn new() -> Self {
        Self(std::env::temp_dir().join(format!("tr1-{}", crate::candle_wal::tx_id())))
    }
}
impl Drop for TempRoot {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn tr1_fix1_period_rules_boundaries_and_schema() {
    let temp = TempRoot::new();
    let _owner = crate::series_ledger_store::test_owner(&temp.0);
    let root = temp.0.to_str().unwrap();
    crate::series_ledger_store::test_add_calendar_dates(&temp.0, &["20120103", "20120405"]);
    let mut real = row("2012-04-06");
    real.high = 12.;
    real.volume = 50.;
    for period in ["W", "M", "Y"] {
        let coordinate = format!("candle-store/us/{period}/SCKT.csv");
        assert!(coordinate_excluded(root, &coordinate, &real).unwrap());
        real.ts = row("2012-04-05").ts;
        assert!(!coordinate_excluded(root, &coordinate, &real).unwrap());
        real.ts = row("2012-04-07").ts;
        assert!(coordinate_excluded(root, &coordinate, &real).unwrap());
        real.ts = row("2016-06-25").ts; // outside the bounded rule
        assert!(!coordinate_excluded(root, &coordinate, &real).unwrap());
        real.ts = row("2012-04-06").ts;
    }
    assert!(!coordinate_excluded(root, "candle-store/us/D/SCKT.csv", &real).unwrap());
    assert!(!coordinate_excluded(root, "candle-store/us/1m/SCKT.csv", &real).unwrap());
    real.ts = row("2012-04-04").ts;
    assert!(coordinate_excluded(root, "candle-store/us/W/SCKT.csv", &real).is_err());
    let mut bad: serde_json::Value = serde_json::from_str(SOURCE).unwrap();
    bad["entries"][17]["rules"] = serde_json::json!([]);
    assert!(parse(&bad.to_string()).is_err());
    bad = serde_json::from_str(SOURCE).unwrap();
    bad["entries"][17]["rules"][1]["known_closed_dates"] = serde_json::json!(["2026-01-01"]);
    assert!(parse(&bad.to_string()).is_err());
}
