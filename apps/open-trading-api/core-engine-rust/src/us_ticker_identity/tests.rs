use super::*;

#[test]
fn tr1_registry_schema_duplicates_dates_and_approved_inventory() {
    let r = parse(SOURCE).unwrap();
    assert_eq!(r.entries.len(), 112);
    assert_eq!(r.revision, "TR-1-20261202-cik94");
    for (status, count) in [
        (Status::ReuseConfirmed, 98),
        (Status::SameCompanySyntheticRows, 1),
        (Status::SameCompanyVerified, 13),
        (Status::IdentityUnverified, 0),
    ] {
        assert_eq!(
            r.entries.iter().filter(|e| e.status == status).count(),
            count,
            "{status:?}"
        );
    }
    assert_eq!(r.entries.iter().filter(|e| e.cik.is_some()).count(), 94);
    assert!(r.entries[18..].iter().all(|e| e.cik.is_some()));
    for replacement in [
        SOURCE.replace("\"schema_version\": 2", "\"schema_version\": 3"),
        SOURCE.replace("2020-06-26", "2020-02-30"),
        SOURCE.replace("\"AGL\"", "\"ACI\""),
        SOURCE.replace("2016-01-15", "2022-01-15"),
    ] {
        assert!(parse(&replacement).is_err());
    }
}

#[test]
fn tr1_registry_rejects_invalid_identity_fields_and_filter_boundaries() {
    let mut input: serde_json::Value = serde_json::from_str(SOURCE).unwrap();
    input["entries"] = serde_json::json!([entry("SPTM").unwrap()]);
    for (field, value, error) in [
        ("cik", "000123456", "invalid CIK"),
        ("cik", "000123456x", "invalid CIK"),
        ("cik", "0000000000", "invalid CIK"),
        ("series_id", "X000006973", "invalid series ID"),
        ("series_id", "S00000697", "invalid series ID"),
        ("series_id", "S00000697x", "invalid series ID"),
        (
            "valid_from",
            "2020-01-01",
            "verified same-company identity cannot filter data",
        ),
    ] {
        let mut bad = input.clone();
        bad["entries"][0][field] = value.into();
        assert_eq!(parse(&bad.to_string()).unwrap_err().to_string(), error);
    }
    for field in ["exchange", "cik"] {
        let mut bad = input.clone();
        bad["entries"][0][field] = serde_json::Value::Null;
        assert!(parse(&bad.to_string()).is_err(), "missing {field}");
    }

    let unverified = input["entries"][0].as_object_mut().unwrap();
    unverified.insert("status".into(), "identity_unverified".into());
    for field in ["exchange", "cik", "series_id"] {
        unverified.remove(field);
    }
    assert!(parse(&input.to_string()).is_ok());
    input["entries"][0]["valid_from"] = "2020-01-01".into();
    assert_eq!(
        parse(&input.to_string()).unwrap_err().to_string(),
        "unverified identity cannot filter data"
    );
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
fn tr1_exact_boundaries_et_minutes_and_synthetic_rows() {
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
    assert!(
        !coordinate_excluded("", "candle-store/equity/krx/D/GPRO.csv", &row("1970-01-02")).unwrap()
    );
}

#[test]
fn tr1_cik_verified_reuse_boundaries_and_same_company_rows() {
    for (symbol, before, first_day) in [
        ("ACET", "2020-09-15", "2020-09-16"),
        ("NIO", "2018-09-11", "2018-09-12"),
        ("QQQM", "2020-10-12", "2020-10-13"),
        ("RNA", "2026-02-26", "2026-02-27"),
    ] {
        assert!(excluded(symbol, "D", &row(before)), "{symbol}");
        assert!(!excluded(symbol, "D", &row(first_day)), "{symbol}");
    }
    assert_eq!(annotation("QQQM")["series_id"], "S000069448");
    for symbol in ["ACV", "BGH", "SPTM"] {
        let old = row("1970-01-02");
        assert!(!excluded(symbol, "D", &old), "{symbol}");
        let coordinate = format!("candle-store/us/W/{symbol}.csv");
        assert!(!coordinate_excluded("", &coordinate, &old).unwrap());
        assert!(retain_projected_date("", &coordinate, "19700102", false, 1).unwrap());
        assert_eq!(annotation(symbol)["status"], "same_company_verified");
    }
    assert_eq!(summary()["identity_unverified"], serde_json::json!([]));
}

#[test]
fn bt155_r5_retain_projected_date_honors_prior_delisted_through() {
    let mut record = identity_map::IdentityRecord::new(
        "PRIOR",
        "NAS",
        Some("0005000031"),
        None,
        None,
        1,
    )
    .unwrap();
    record.valid_from = None;
    record.prior_delisted_through =
        Some(NaiveDate::from_ymd_opt(2025, 6, 10).unwrap());
    let key = record.security_key().clone();
    let map = identity_map::IdentityMap::test_map(vec![record]);
    let coordinate = coords::by_id_store_ref("D", &key).unwrap();
    assert!(
        !retain_projected_date_with(Some(&map), &coordinate, "20250610", false, 1).unwrap(),
        "prior lifecycle date must be retired from the projection"
    );
    assert!(
        retain_projected_date_with(Some(&map), &coordinate, "20250611", false, 1).unwrap(),
        "date after prior_delisted_through must stay projected"
    );
}

#[test]
fn tr1_observation_marks_identity_without_changing_rows() {
    let f = crate::ls_rest::OverseasChartFetch::default();
    let metadata = crate::us_chart_observation::minute_metadata("ACV", &[], &f);
    assert_eq!(
        metadata["ticker_identity"],
        serde_json::json!({
            "status": "same_company_verified", "exchange": "NYS",
            "cik": "0001636289", "series_id": null, "valid_from": null,
            "checked_on": "2026-12-02", "registry_revision": "TR-1-20261202-cik94"
        })
    );
    assert_eq!(metadata["contract"], "uc2_api_observation_v1");
    assert_eq!(metadata["sessions"], serde_json::json!([]));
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
