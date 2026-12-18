use super::*;
use crate::us_ticker_identity::identity_map::{
    AliasEvidence, AttributionGrade, ConflictState, FilingForm, IdentityMap, ProvenAlias,
    SecFilingLifecycleEvidence, SecObservation, ValidityBasis, ValidToBasis,
};
use crate::us_ticker_identity::Rule;
use chrono::NaiveDate;
use std::collections::BTreeSet;

fn d(value: &str) -> NaiveDate {
    NaiveDate::parse_from_str(value, "%Y-%m-%d").unwrap()
}

fn record(
    symbol: &str,
    exchange: &str,
    generation: u16,
    from: Option<&str>,
    to: Option<&str>,
) -> IdentityRecord {
    let mut record = IdentityRecord::new(symbol, exchange, None, None, None, generation).unwrap();
    record.valid_from = from.map(d);
    record.valid_to = to.map(d);
    record.validity_basis = ValidityBasis::RegistryOverride;
    record.grade = AttributionGrade::FinalProven;
    record.evidence_urls = vec!["https://example.test/filing".into()];
    record
}

fn provisional(symbol: &str, exchange: &str) -> IdentityRecord {
    IdentityRecord::new(symbol, exchange, None, None, None, 1).unwrap()
}

/// A single reuse-confirmed style record whose lifecycle starts on `from`.
fn resolved(
    map: &IdentityMap,
    symbol: &str,
    start: &str,
    end: &str,
) -> Result<ResolvedUsCoordinate, ResolveError> {
    resolve_in_map(map, symbol, None, d(start), d(end))
}

fn code(error: ResolveError) -> String {
    error.code().to_owned()
}

#[test]
fn b33b_s2a_zero_cases_and_full_lifecycle_are_exact() {
    // 0a: final proven, no start boundary, no rules.
    let zero_final = record("AAA", "NAS", 1, None, None);
    // 0b: provisional, no start boundary.
    let zero_provisional = provisional("BBB", "NAS");
    // 0c: synthetic rows keep the quarantine interval and rules.
    let mut synthetic = record("SCKT", "NAS", 1, None, None);
    synthetic.rules = vec![
        Rule::FlatOhlcZeroVolume,
        Rule::NonTradingPeriodLabel {
            known_closed_dates: BTreeSet::from([d("2012-04-06")]),
        },
    ];
    synthetic.quarantine_from = Some(d("2011-11-08"));
    synthetic.quarantine_to = Some(d("2013-06-30"));
    // Case 1: request inside one proven life.
    let single = record("CCC", "NAS", 1, Some("2020-01-01"), Some("2022-01-01"));

    let map = IdentityMap::test_map(vec![
        zero_final.clone(),
        zero_provisional.clone(),
        synthetic.clone(),
        single.clone(),
    ]);

    let out = resolved(&map, "AAA", "2021-01-01", "2021-12-31").unwrap();
    assert_eq!(out.security_key(), zero_final.security_key());
    assert!(out.warnings.is_empty());
    assert_eq!((out.effective_start, out.effective_end), (d("2021-01-01"), d("2021-12-31")));

    let out = resolved(&map, "BBB", "2021-01-01", "2021-12-31").unwrap();
    assert_eq!(out.warnings, vec![ResolveWarning::ProvisionalUnverified]);
    assert_eq!(out.warnings[0].code(), "us_identity_provisional_unverified");
    assert_eq!(out.effective_start, d("2021-01-01"));

    let out = resolved(&map, "SCKT", "2012-01-01", "2012-12-31").unwrap();
    assert!(out.warnings.is_empty());
    assert_eq!(out.record.quarantine_from, synthetic.quarantine_from);
    assert_eq!(out.record.rules.len(), 2);

    let out = resolved(&map, "CCC", "2021-01-01", "2021-06-01").unwrap();
    assert_eq!(out.security_key(), single.security_key());
    assert!(out.warnings.is_empty());
}

#[test]
fn b33b_s2a_two_lifecycle_cross_and_listing_before_are_closed() {
    let old = record("DDD", "NAS", 1, Some("2010-01-01"), Some("2015-01-01"));
    let new = record("DDD", "NAS", 2, Some("2020-01-01"), None);
    let map = IdentityMap::test_map(vec![old.clone(), new.clone()]);

    // 2a: two registered lives, request straddles the new start.
    let out = resolved(&map, "DDD", "2014-06-01", "2021-06-01").unwrap();
    assert_eq!(out.security_key(), new.security_key());
    assert_eq!((out.effective_start, out.effective_end), (d("2020-01-01"), d("2021-06-01")));
    assert_eq!(out.warnings, vec![ResolveWarning::LifecycleClipped]);
    assert!(out.prior_lifecycle_registered);

    // 2b straddle: only the new life is registered.
    let map = IdentityMap::test_map(vec![new.clone()]);
    let out = resolved(&map, "DDD", "2018-01-01", "2021-01-01").unwrap();
    assert_eq!(out.effective_start, d("2020-01-01"));
    assert_eq!(out.warnings, vec![ResolveWarning::LifecycleClipped]);
    assert!(!out.prior_lifecycle_registered);

    // 2b listing-before fails closed.
    assert_eq!(
        code(resolved(&map, "DDD", "2015-01-01", "2018-01-01").unwrap_err()),
        "historical_data_unavailable: prior_ticker_lifecycle_unregistered"
    );
}

#[test]
fn b33b_s2a_closed_history_and_delisting_gap_are_exact() {
    let old = record("EEE", "NAS", 1, Some("2010-01-01"), Some("2015-01-01"));
    let new = record("EEE", "NAS", 2, Some("2020-01-01"), None);
    let map = IdentityMap::test_map(vec![old.clone(), new.clone()]);

    // Case 3: request wholly inside a registered closed life.
    let out = resolved(&map, "EEE", "2012-01-01", "2013-01-01").unwrap();
    assert_eq!(out.security_key(), old.security_key());
    assert_eq!(out.warnings, vec![ResolveWarning::HistoricalLifecycleSelected]);
    assert_eq!(out.warnings[0].code(), "us_historical_ticker_lifecycle_selected");

    // Case 4: delisted before end date, request overlaps the old life.
    let map = IdentityMap::test_map(vec![old.clone()]);
    let out = resolved(&map, "EEE", "2013-01-01", "2018-01-01").unwrap();
    assert_eq!(out.security_key(), old.security_key());
    assert_eq!((out.effective_start, out.effective_end), (d("2013-01-01"), d("2015-01-01")));
    assert_eq!(out.warnings, vec![ResolveWarning::DelistedBeforeEndDate]);
    assert_eq!(out.warnings[0].code(), "us_ticker_delisted_before_end_date");

    // Case 4 zero overlap fails closed.
    assert_eq!(
        code(resolved(&map, "EEE", "2017-01-01", "2018-01-01").unwrap_err()),
        "historical_data_unavailable: no_active_ticker_lifecycle"
    );
}

#[test]
fn b33b_s2a_conflict_states_and_corrupt_map_fail_closed() {
    let mut pending = record("FFF", "NAS", 1, None, None);
    pending.conflict_state = ConflictState::PendingBoundaryVerification;
    let mut overlap = record("GGG", "NAS", 1, None, None);
    overlap.conflict_state = ConflictState::OverlappingAliasConflict;
    let mut cik = record("HHH", "NAS", 1, None, None);
    cik.conflict_state = ConflictState::SameCikSecurityAmbiguous;
    let map = IdentityMap::test_map(vec![pending, overlap, cik]);
    for (symbol, expected) in [
        ("FFF", "pending_boundary_verification"),
        ("GGG", "overlapping_alias_conflict"),
        ("HHH", "same_cik_security_ambiguous"),
    ] {
        assert_eq!(
            code(resolved(&map, symbol, "2021-01-01", "2021-12-31").unwrap_err()),
            format!("historical_data_unavailable: {expected}")
        );
    }

    let temp = crate::us_ticker_identity::tests::TempRoot::new();
    let root = temp.0.to_str().unwrap();
    let error = resolve_us_coordinate(root, "AAA", None, d("2021-01-01"), d("2021-12-31"))
        .unwrap_err();
    assert_eq!(error.code(), "us_identity_map_unavailable");
}

#[test]
fn b33b_s2a_alias_continuity_and_exchange_ambiguity() {
    // Proven alias on the same record resolves to the same security key.
    let meta = record("META", "NAS", 1, None, None).test_with_aliases(vec![ProvenAlias {
        symbol: "FB".into(),
        exchange: "NAS".into(),
        valid_from: Some(d("2012-05-18")),
        valid_to: Some(d("2022-06-09")),
        evidence: AliasEvidence::SecFilingProven {
            form: FilingForm::EightK,
            url: "https://example.test/8-K".into(),
        },
    }]);
    let map = IdentityMap::test_map(vec![meta.clone()]);
    assert_eq!(
        resolved(&map, "FB", "2015-01-01", "2016-01-01")
            .unwrap()
            .security_key(),
        meta.security_key()
    );

    // Separate reuse records with no proven alias are never merged.
    let fb_old = record("FB2", "NAS", 1, Some("2010-01-01"), Some("2015-01-01"));
    let meta_new = record("META2", "NAS", 2, Some("2020-01-01"), None);
    let map = IdentityMap::test_map(vec![fb_old.clone(), meta_new]);
    let out = resolved(&map, "FB2", "2011-01-01", "2012-01-01").unwrap();
    assert_eq!(out.security_key(), fb_old.security_key());

    // Same symbol on two exchanges while both are valid: no hint, fail closed.
    let nas = record("XYZ", "NAS", 1, None, None);
    let nys = record("XYZ", "NYS", 2, None, None);
    let map = IdentityMap::test_map(vec![nas.clone(), nys]);
    assert_eq!(
        code(resolved(&map, "XYZ", "2021-01-01", "2021-12-31").unwrap_err()),
        "historical_data_unavailable: same_symbol_exchange_ambiguous"
    );
    let out = resolve_in_map(&map, "XYZ", Some("NAS"), d("2021-01-01"), d("2021-12-31")).unwrap();
    assert_eq!(out.security_key(), nas.security_key());
}

fn candle(day: &str, volume: f64, trading_shape: bool) -> Candle {
    let ts = d(day).and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp();
    if trading_shape {
        Candle::new(ts, 10., 11., 9., 10.5, volume)
    } else {
        Candle::new(ts, 10., 10., 10., 10., volume)
    }
}

#[test]
fn b33b_s2a_sckt_synthetic_rows_preserve_trading_and_outside_rows() {
    let mut synthetic = record("SCKT", "NAS", 1, None, None);
    synthetic.rules = vec![
        Rule::FlatOhlcZeroVolume,
        Rule::NonTradingPeriodLabel {
            known_closed_dates: BTreeSet::from([d("2012-04-06")]),
        },
    ];
    synthetic.quarantine_from = Some(d("2012-01-01"));
    synthetic.quarantine_to = Some(d("2012-12-31"));
    let root = "";

    // Inside interval, flat zero-volume synthetic row.
    assert_eq!(
        classify_row_for_record(root, &synthetic, "D", &candle("2012-06-01", 0., false))
            .unwrap(),
        RowAttribution::Quarantine(QuarantineReason::SyntheticFlatZeroVolume)
    );
    // Inside interval, genuine trading row.
    assert_eq!(
        classify_row_for_record(root, &synthetic, "D", &candle("2012-06-01", 100., true))
            .unwrap(),
        RowAttribution::Keep
    );
    // Outside interval, flat zero-volume row is preserved.
    assert_eq!(
        classify_row_for_record(root, &synthetic, "D", &candle("2015-06-01", 0., false))
            .unwrap(),
        RowAttribution::Keep
    );
    // Inside interval, weekend W/M/Y label with real OHLC is a non-trading label.
    for period in ["W", "M", "Y"] {
        assert_eq!(
            classify_row_for_record(root, &synthetic, period, &candle("2012-06-02", 100., true))
                .unwrap(),
            RowAttribution::Quarantine(QuarantineReason::SyntheticNonTradingPeriodLabel),
            "{period}"
        );
    }
}

#[test]
fn b33b_s2a_period_bar_boundary_straddling_is_quarantined() {
    let life = record("III", "NAS", 1, Some("2020-01-08"), None);
    // W bucket 2020-01-06..2020-01-12 straddles the 2020-01-08 boundary.
    assert_eq!(
        classify_row_for_record("", &life, "W", &candle("2020-01-06", 100., true)).unwrap(),
        RowAttribution::Quarantine(QuarantineReason::BoundaryStraddlingPeriodBar)
    );
    // A bucket wholly after the start is kept.
    assert_eq!(
        classify_row_for_record("", &life, "W", &candle("2020-01-13", 100., true)).unwrap(),
        RowAttribution::Keep
    );
    // M bucket straddles a mid-month start.
    let mid_month = record("JJJ", "NAS", 1, Some("2020-01-15"), None);
    assert_eq!(
        classify_row_for_record("", &mid_month, "M", &candle("2020-01-10", 100., true)).unwrap(),
        RowAttribution::Quarantine(QuarantineReason::BoundaryStraddlingPeriodBar)
    );
    // Y bucket straddles a mid-year start.
    let mid_year = record("KKK", "NAS", 1, Some("2020-07-01"), None);
    assert_eq!(
        classify_row_for_record("", &mid_year, "Y", &candle("2020-02-01", 100., true)).unwrap(),
        RowAttribution::Quarantine(QuarantineReason::BoundaryStraddlingPeriodBar)
    );
    // Rows before a current (open-ended) life are prior-lifecycle quarantines.
    assert_eq!(
        classify_row_for_record("", &life, "D", &candle("2020-01-02", 100., true)).unwrap(),
        RowAttribution::Quarantine(QuarantineReason::PriorLifecycleUnregisteredQuarantined)
    );
}

#[test]
fn b33b_s2a_layout_marker_empty_legacy_corrupt() {
    use crate::us_ticker_identity::tests::TempRoot;
    use std::fs;

    let temp = TempRoot::new();
    let root = temp.0.to_str().unwrap();
    assert_eq!(detect_layout(root).unwrap(), UsStoreLayout::Empty);
    let map = initialize_by_id_layout(root, "generation-1").unwrap();
    assert!(!map.records().is_empty());
    assert_eq!(
        detect_layout(root).unwrap(),
        UsStoreLayout::ByIdV1 {
            active_generation: "generation-1".into()
        }
    );

    let legacy = TempRoot::new();
    let legacy_root = legacy.0.to_str().unwrap();
    fs::create_dir_all(legacy.0.join("candle-store/us/D")).unwrap();
    fs::write(legacy.0.join("candle-store/us/D/AAA.csv"), "legacy\n").unwrap();
    assert_eq!(detect_layout(legacy_root).unwrap(), UsStoreLayout::LegacyV0);
    assert_eq!(
        initialize_by_id_layout(legacy_root, "gen").unwrap_err().to_string(),
        "us_identity_migration_required"
    );

    let corrupt = TempRoot::new();
    let corrupt_root = corrupt.0.to_str().unwrap();
    fs::create_dir_all(corrupt.0.join("candle-store/us/D")).unwrap();
    fs::write(corrupt.0.join("candle-store/us/D/AAA.csv"), "legacy\n").unwrap();
    fs::create_dir_all(corrupt.0.join("candle-store/us")).unwrap();
    fs::write(layout_marker_path(corrupt_root), "{not json").unwrap();
    // A damaged marker is never treated as legacy even with legacy CSVs present.
    assert!(detect_layout(corrupt_root)
        .unwrap_err()
        .to_string()
        .contains("us_identity_layout_corrupt"));
    fs::write(
        layout_marker_path(corrupt_root),
        r#"{"schema_version":2,"layout_marker":"us_by_id_v1","active_generation":"g"}"#,
    )
    .unwrap();
    assert!(detect_layout(corrupt_root).is_err());
}

#[test]
fn b33b_s2a_missing_start_respects_valid_to_and_successor() {
    let old = record("LLL", "NAS", 1, None, Some("2015-01-01"));
    let new = record("LLL", "NAS", 2, Some("2020-01-01"), None);
    let map = IdentityMap::test_map(vec![old.clone(), new.clone()]);

    // A later request selects the current life, never the closed old one.
    let out = resolved(&map, "LLL", "2021-01-01", "2021-12-31").unwrap();
    assert_eq!(out.security_key(), new.security_key());
    assert_eq!(out.identity_map_revision, map.revision());

    // 2a: an unknown-start prior life is still recognized as registered.
    let out = resolved(&map, "LLL", "2014-01-01", "2021-06-01").unwrap();
    assert_eq!(out.security_key(), new.security_key());
    assert_eq!(out.effective_start, d("2020-01-01"));
    assert!(out.prior_lifecycle_registered);
    assert_eq!(out.warnings, vec![ResolveWarning::LifecycleClipped]);

    // Closed history with an unknown start is selected, not treated as open.
    let out = resolved(&map, "LLL", "2012-01-01", "2013-01-01").unwrap();
    assert_eq!(out.security_key(), old.security_key());
    assert_eq!(out.warnings, vec![ResolveWarning::HistoricalLifecycleSelected]);

    // A gap request on the unknown-start delisted life fails closed.
    let solo = IdentityMap::test_map(vec![old.clone()]);
    assert_eq!(
        code(resolved(&solo, "LLL", "2017-01-01", "2018-01-01").unwrap_err()),
        "historical_data_unavailable: no_active_ticker_lifecycle"
    );
    // A request overlapping it is clipped at valid_to, with a delisting warning.
    let out = resolved(&solo, "LLL", "2013-01-01", "2018-01-01").unwrap();
    assert_eq!((out.effective_start, out.effective_end), (d("2013-01-01"), d("2015-01-01")));
    assert_eq!(out.warnings, vec![ResolveWarning::DelistedBeforeEndDate]);
}

#[test]
fn b33b_s2a_missing_start_still_quarantines_after_valid_to() {
    let old = record("MMM", "NAS", 1, None, Some("2015-01-01"));
    assert_eq!(
        classify_row_for_record("", &old, "D", &candle("2020-06-01", 100., true)).unwrap(),
        RowAttribution::Quarantine(QuarantineReason::PostDelistingGap)
    );
    // A W bucket that straddles valid_to must be quarantined, not kept.
    assert_eq!(
        classify_row_for_record("", &old, "W", &candle("2014-12-29", 100., true)).unwrap(),
        RowAttribution::Quarantine(QuarantineReason::BoundaryStraddlingPeriodBar)
    );
    assert_eq!(
        classify_row_for_record("", &old, "D", &candle("2015-01-01", 100., true)).unwrap(),
        RowAttribution::Keep
    );
}

#[test]
fn b33b_s2a_symbol_normalization_and_hint_ambiguity() {
    let aapl = record("AAPL", "NAS", 1, None, None);
    let map = IdentityMap::test_map(vec![aapl.clone()]);
    let out = resolve_in_map(&map, " aapl ", None, d("2021-01-01"), d("2021-12-31")).unwrap();
    assert_eq!(out.requested_symbol, "AAPL");
    assert_eq!(out.security_key(), aapl.security_key());
    assert_eq!(
        code(resolve_in_map(&map, "AA PL", None, d("2021-01-01"), d("2021-12-31")).unwrap_err()),
        "historical_data_unavailable: invalid_symbol"
    );

    // Two keys simultaneously valid on the same symbol + exchange fail closed
    // even when the exchange hint is supplied.
    let left = record("ZZZ", "NYS", 1, None, None);
    let right = record("ZZZ", "NYS", 2, None, None);
    let map = IdentityMap::test_map(vec![left, right]);
    assert_eq!(
        code(resolve_in_map(&map, "ZZZ", Some("NYS"), d("2021-01-01"), d("2021-12-31")).unwrap_err()),
        "historical_data_unavailable: same_symbol_exchange_ambiguous"
    );
}

#[test]
fn b33b_s2c_continuous_sync_never_moves_an_issued_key() {
    use crate::us_ticker_identity::tests::TempRoot;
    use chrono::Utc;
    use std::fs;

    let temp = TempRoot::new();
    let root = temp.0.to_str().unwrap();
    initialize_by_id_layout(root, "generation-1").unwrap();
    let observed = Utc::now();

    // Offline fallback observation, later SEC activation and exchange correction.
    let first = register_or_observe_symbol(
        root, "FOO", "NAS", None, None, None, observed,
    )
    .unwrap();
    let first_key = first.security_key().clone();
    assert!(first.valid_from.is_none());
    assert_eq!(first.first_observed_at, Some(observed));
    let sentinel = by_id_csv_path(root, "D", &first_key).unwrap();
    crate::backfill_util::create_parent(&sentinel).unwrap();
    fs::write(&sentinel, b"sentinel\n").unwrap();
    let bytes = fs::read(&sentinel).unwrap();

    let sec = register_or_observe_symbol(
        root,
        "FOO",
        "NAS",
        Some("0001234567"),
        None,
        None,
        observed,
    )
    .unwrap();
    assert_eq!(sec.security_key(), &first_key);
    assert_eq!(sec.cik.as_deref(), Some("0001234567"));
    let moved = register_or_observe_symbol(
        root,
        "FOO",
        "NYS",
        Some("0001234567"),
        None,
        None,
        observed,
    )
    .unwrap();
    assert_eq!(moved.security_key(), &first_key);
    assert_eq!(moved.exchange, "NAS");
    assert_eq!(moved.observed_exchange.as_deref(), Some("NYS"));
    assert_eq!(fs::read(&sentinel).unwrap(), bytes, "issued by-id bytes move");

    // A second class on the same SERIES keeps the issued class-unconfirmed key.
    let fund = register_or_observe_symbol(
        root,
        "FUNDQ",
        "NAS",
        Some("0007654321"),
        Some("S000000001"),
        None,
        observed,
    )
    .unwrap();
    let fund_key = fund.security_key().clone();
    let second_class = register_or_observe_symbol(
        root,
        "FUNDQ",
        "NAS",
        Some("0007654321"),
        Some("S000000001"),
        Some("C000000001"),
        observed,
    )
    .unwrap();
    assert_eq!(second_class.security_key(), &fund_key);
    assert_eq!(second_class.class_id.as_deref(), Some("C000000001"));

    // Two unknown classes of one series on different symbols are separate keys.
    let left = register_or_observe_symbol(
        root,
        "UF1",
        "NAS",
        Some("0007654321"),
        Some("S000000009"),
        None,
        observed,
    )
    .unwrap();
    let right = register_or_observe_symbol(
        root,
        "UF2",
        "NAS",
        Some("0007654321"),
        Some("S000000009"),
        None,
        observed,
    )
    .unwrap();
    assert_ne!(left.security_key(), right.security_key());

    // Same CIK, same initial ticker, different SERIES = distinct securities.
    let series_a = register_or_observe_symbol(
        root,
        "SAMESEC",
        "NAS",
        Some("0007654321"),
        Some("S000000010"),
        None,
        observed,
    )
    .unwrap();
    let series_b = register_or_observe_symbol(
        root,
        "SAMESEC",
        "NAS",
        Some("0007654321"),
        Some("S000000011"),
        None,
        observed,
    )
    .unwrap();
    assert_ne!(series_a.security_key(), series_b.security_key());
    let map = IdentityMapStore::new(&identity_dir(root)).load().unwrap();
    assert!(map.record(series_a.security_key()).is_some());
    assert!(map.record(series_b.security_key()).is_some());
    for key in [
        first_key,
        fund_key,
        left.security_key().clone(),
        right.security_key().clone(),
        series_a.security_key().clone(),
        series_b.security_key().clone(),
    ] {
        let record = map.record(&key).unwrap();
        assert!(record.valid_from.is_none());
        assert!(record.first_observed_at.is_some());
        assert_eq!(record.first_observed_at, record.last_observed_at);
    }
}

#[test]
fn b33b_s2c_offline_fund_key_survives_sec_activation_round_trip() {
    use crate::us_ticker_identity::tests::TempRoot;
    use chrono::Utc;

    let temp = TempRoot::new();
    let root = temp.0.to_str().unwrap();
    initialize_by_id_layout(root, "generation-1").unwrap();
    let observed = Utc::now();

    // Offline registration has no CIK/series: it must still be the one key the
    // later SEC fund identity and a later offline re-observation reuse.
    let offline = register_or_observe_symbol(root, "FDFF", "NAS", None, None, None, observed)
        .unwrap();
    let key = offline.security_key().clone();
    let sec = register_or_observe_symbol(
        root,
        "FDFF",
        "NAS",
        Some("0001112223"),
        Some("S000000123"),
        None,
        observed,
    )
    .unwrap();
    assert_eq!(sec.security_key(), &key);
    assert_eq!(sec.cik.as_deref(), Some("0001112223"));
    assert_eq!(sec.series_id.as_deref(), Some("S000000123"));

    let again = register_or_observe_symbol(root, "FDFF", "NAS", None, None, None, observed)
        .unwrap();
    assert_eq!(again.security_key(), &key);
    // The later offline observation never erases the confirmed SEC identity.
    assert_eq!(again.cik.as_deref(), Some("0001112223"));
    assert_eq!(again.series_id.as_deref(), Some("S000000123"));
}

#[test]
fn b33b_s2c_closed_prior_life_is_not_reused_for_a_successor() {
    use crate::us_ticker_identity::tests::TempRoot;

    let temp = TempRoot::new();
    let root = temp.0.to_str().unwrap();
    initialize_by_id_layout(root, "generation-1").unwrap();

    let mut old = IdentityRecord::new("OLDCO", "NAS", None, None, None, 1).unwrap();
    old.valid_from = Some(d("2010-01-01"));
    old.valid_to = Some(d("2013-07-02"));
    old.validity_basis = ValidityBasis::RegistryOverride;
    old.grade = AttributionGrade::FinalProven;
    old.evidence_urls = vec!["https://example.test/filing".into()];
    let old_key = old.security_key().clone();
    IdentityMapStore::new(&identity_dir(root)).register(old).unwrap();

    let observed: chrono::DateTime<Utc> = "2026-12-01T15:00:00Z".parse().unwrap();
    let fresh = register_or_observe_symbol(root, "OLDCO", "NAS", None, None, None, observed)
        .unwrap();
    assert_ne!(fresh.security_key(), &old_key, "closed life must not be reused");

    let map = IdentityMapStore::new(&identity_dir(root)).load().unwrap();
    // An unknown successor start overlaps the closed life mathematically, so
    // both sides stay fail-closed instead of silently attributing rows.
    assert_eq!(
        map.record(fresh.security_key()).unwrap().conflict_state,
        ConflictState::OverlappingAliasConflict
    );
    assert_eq!(
        map.record(&old_key).unwrap().conflict_state,
        ConflictState::OverlappingAliasConflict
    );
}

#[test]
fn b33b_s2c_same_cik_distinct_series_split_and_mark_both() {
    use crate::us_ticker_identity::tests::TempRoot;
    use chrono::Utc;

    let temp = TempRoot::new();
    let root = temp.0.to_str().unwrap();
    initialize_by_id_layout(root, "generation-1").unwrap();
    let observed = Utc::now();

    let first = register_or_observe_symbol(
        root,
        "SAMESEC",
        "NAS",
        Some("0007654321"),
        Some("S000000010"),
        None,
        observed,
    )
    .unwrap();
    let second = register_or_observe_symbol(
        root,
        "SAMESEC",
        "NAS",
        Some("0007654321"),
        Some("S000000011"),
        None,
        observed,
    )
    .unwrap();
    assert_ne!(first.security_key(), second.security_key());

    let map = IdentityMapStore::new(&identity_dir(root)).load().unwrap();
    assert_eq!(
        map.record(first.security_key()).unwrap().conflict_state,
        ConflictState::SameCikSecurityAmbiguous
    );
    assert_eq!(
        map.record(second.security_key()).unwrap().conflict_state,
        ConflictState::SameCikSecurityAmbiguous
    );

    // §3-1 case 5: both registrations fail closed for a read.
    let error = resolve_us_coordinate(root, "SAMESEC", None, d("2026-01-01"), d("2026-12-31"))
        .unwrap_err();
    assert_eq!(
        error.code(),
        "historical_data_unavailable: same_cik_security_ambiguous"
    );
}

#[tokio::test]
async fn b33b_s2c_conflict_bumps_revision_demotes_only_provisional_dates() {
    use crate::us_ticker_identity::tests::TempRoot;
    use chrono::Utc;

    let temp = TempRoot::new();
    let root = temp.0.to_str().unwrap();
    let _owner = crate::series_ledger_store::test_owner(&temp.0);
    initialize_by_id_layout(root, "generation-1").unwrap();
    let record = register_or_observe_symbol(
        root, "CONF", "NAS", None, None, None, Utc::now(),
    )
    .unwrap();
    let key = record.security_key().clone();
    let coordinate = by_id_store_ref("D", &key).unwrap();
    let ledger_series = crate::data_integrity_ledger::SeriesLedgerSeries {
        asset: "equity_us".into(),
        market: "us".into(),
        venue: "regular".into(),
        symbol: key.as_str().into(),
        timeframe: "D".into(),
        eligibility: crate::data_integrity_ledger::EligibilityEvidence {
            listing_start_date: None,
            listing_start_proof: "test".into(),
            listing_end_date: None,
            listing_end_proof: "test".into(),
            eligibility_start_date: "20260901".into(),
            eligibility_start_proof: "test".into(),
            eligibility_end_date: None,
            eligibility_end_proof: "test".into(),
        },
        store_ref: coordinate.clone(),
        dates: vec![crate::data_integrity_ledger::SeriesDateEntry {
            provider_bad_rows: Vec::new(),
            trading_date: "20260901".into(),
            state: crate::data_integrity_ledger::SeriesDateState::Complete,
            expected: true,
            attempt_count: 0,
            next_retry_at: None,
            last_error_class: None,
            proof_id: "proof".into(),
            request_hash: "request".into(),
            calendar_proof_id: "calendar".into(),
            observed_rows: 3,
            observed_rows_hash: "hash".into(),
            proof_kind: "canonical_rows".into(),
        }],
    };
    let ledger = crate::data_integrity_ledger::SeriesDateLedger {
        schema_version: crate::data_integrity_ledger::SERIES_LEDGER_SCHEMA,
        reconciled_at: Utc::now().to_rfc3339(),
        window_start: "20260901".into(),
        window_end: "20260901".into(),
        scan_complete: true,
        stats: crate::data_integrity_ledger::SeriesScanStats {
            files_discovered: 1,
            series_scanned: 1,
            bytes_read: 1,
            entries_written: 1,
            limits: crate::data_integrity_ledger::ReconcileLimits {
                max_series: 1,
                max_bytes: 1,
                max_entries: 1,
                max_wall_seconds: 1,
            },
        },
        series: vec![ledger_series],
    };
    let ledger_path = crate::data_integrity_ledger::series_ledger_path_for_test(root);
    crate::backfill_util::create_parent(&ledger_path).unwrap();
    crate::data_integrity_ledger::write_json_durable(&ledger_path, &ledger).unwrap();
    let csv = by_id_csv_path(root, "D", &key).unwrap();
    crate::backfill_util::create_parent(&csv).unwrap();
    std::fs::write(&csv, b"1,2,3,4,5,6\n").unwrap();
    let csv_bytes = std::fs::read(&csv).unwrap();

    let before = IdentityMapStore::new(&identity_dir(root))
        .load()
        .unwrap()
        .revision();
    let after = mark_conflict_and_invalidate(
        root,
        &key,
        ConflictState::PendingBoundaryVerification,
    )
    .unwrap();
    assert_eq!(after, before + 1);
    let map = IdentityMapStore::new(&identity_dir(root)).load().unwrap();
    assert_eq!(
        map.record(&key).unwrap().conflict_state,
        ConflictState::PendingBoundaryVerification
    );
    let stored: crate::data_integrity_ledger::SeriesDateLedger =
        serde_json::from_slice(&std::fs::read(&ledger_path).unwrap()).unwrap();
    let date = &stored.series[0].dates[0];
    assert_eq!(date.state, crate::data_integrity_ledger::SeriesDateState::Retry);
    assert_eq!(date.proof_kind, "provisional_invalidated");
    assert_eq!(
        date.last_error_class.as_deref(),
        Some("provisional_invalidated")
    );
    assert_eq!(date.observed_rows, 3);
    assert_eq!(std::fs::read(&csv).unwrap(), csv_bytes);

    // Any later write for the conflicted key fails closed without touching bytes.
    let later = crate::candle::Candle::new(
        d("2026-09-02").and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp(),
        1.,
        2.,
        0.5,
        1.5,
        10.,
    );
    let error = crate::us_candle_store::merge_write(root, "D", "CONF", &[later])
        .await
        .unwrap_err();
    assert!(error.to_string().contains("pending_boundary_verification"));
    assert_eq!(std::fs::read(&csv).unwrap(), csv_bytes);
}

#[test]
fn b33b_s2a_series_identity_rejects_invalid_by_id_periods() {
    let key = UsSecurityKey::issue("AAPL", "NAS", Some("0000320193"), None, None, 1).unwrap();
    let valid = format!("candle-store/us/by-id/D/{}.csv", key.as_str());
    assert!(crate::data_integrity_ledger::series_identity_for_store_ref(&valid).is_some());
    for period in ["BAD", "by-id"] {
        let bad = format!("candle-store/us/by-id/{period}/{}.csv", key.as_str());
        assert!(
            crate::data_integrity_ledger::series_identity_for_store_ref(&bad).is_none(),
            "{period}"
        );
    }
    assert!(crate::data_integrity_ledger::series_identity_for_store_ref(
        "candle-store/us/by-id/D/not-a-security-key.csv"
    )
    .is_none());
}

#[test]
fn b33b_s2a_period_reset_accepts_by_id_five_segments_only() {
    let key = UsSecurityKey::issue(
        "AAPL",
        "NAS",
        Some("0000320193"),
        None,
        None,
        1,
    )
    .unwrap();
    let good = by_id_store_ref("W", &key).unwrap();
    assert_eq!(
        good,
        format!("candle-store/us/by-id/W/{}.csv", key.as_str())
    );
    crate::candle_store::period_reset::validate_coordinate(&good).unwrap();
    crate::candle_store::period_reset::validate_coordinate("candle-store/us/W/AAPL.csv").unwrap();
    crate::candle_store::period_reset::validate_coordinate("candle-store/krx/W/005930.csv")
        .unwrap();
    assert!(
        crate::candle_store::period_reset::validate_coordinate(
            "candle-store/us/by-id/W/NOT_A_SECURITY_KEY.csv"
        )
        .is_err()
    );
    assert!(
        crate::candle_store::period_reset::validate_coordinate(
            "candle-store/us/by-id/D/AAPL.csv"
        )
        .is_err()
    );
}

#[test]
fn b33b_s2a_parse_us_coordinate_round_trip() {
    let key = UsSecurityKey::issue("BRK.B", "NYS", None, None, None, 1).unwrap();
    let reference = by_id_store_ref("D", &key).unwrap();
    assert_eq!(
        parse_us_coordinate(&reference),
        Some(ParsedUsCoordinate::ById {
            period: "D".into(),
            security_key: key.clone(),
        })
    );
    assert_eq!(
        parse_us_coordinate("candle-store/us/W/BRK.B.csv"),
        Some(ParsedUsCoordinate::Legacy {
            period: "W".into(),
            symbol: "BRK.B".into(),
        })
    );
    assert_eq!(parse_us_coordinate("candle-store/krx/D/005930.csv"), None);
    assert_eq!(parse_us_coordinate("candle-store/us/by-id/D/not-a-key.csv"), None);
}

#[test]
fn bt60_n4_index_resolution_equals_map_scan() {
    let meta = record("META", "NAS", 1, None, None).test_with_aliases(vec![ProvenAlias {
        symbol: "FB".into(),
        exchange: "NAS".into(),
        valid_from: Some(d("2012-05-18")),
        valid_to: Some(d("2022-06-09")),
        evidence: AliasEvidence::SecFilingProven {
            form: FilingForm::EightK,
            url: "https://example.test/8-K".into(),
        },
    }]);
    let mut conflicted = record("CNF", "NAS", 1, None, None);
    conflicted.conflict_state = ConflictState::OverlappingAliasConflict;
    let map = IdentityMap::test_map(vec![
        record("AAA", "NAS", 1, None, None),
        meta,
        record("XYZ", "NAS", 1, None, None),
        record("XYZ", "NYS", 2, None, None),
        record("DDD", "NAS", 1, Some("2010-01-01"), Some("2015-01-01")),
        record("DDD", "NAS", 2, Some("2020-01-01"), None),
        record("CLS", "NYS", 1, Some("2010-01-01"), Some("2015-01-01")),
        provisional("PRV", "AMS"),
        conflicted,
    ]);
    let index = SymbolIndex::new(&map);
    let ranges = [
        ("2011-01-01", "2012-01-01"),
        ("2014-06-01", "2021-06-01"),
        ("2021-01-01", "2021-12-31"),
        ("2016-01-01", "2018-01-01"),
        ("2022-01-01", "2021-01-01"),
    ];
    let shape = |r: Result<ResolvedUsCoordinate, ResolveError>| {
        r.map(|v| {
            (
                v.security_key().as_str().to_owned(),
                format!("{:?}", v.warnings),
                v.effective_start,
                v.effective_end,
                v.prior_lifecycle_registered,
            )
        })
        .map_err(|e| e.code().to_owned())
    };
    for symbol in ["AAA", "META", "FB", "XYZ", "DDD", "CLS", "PRV", "CNF", "NONE", " aaa ", "A A"] {
        for hint in [None, Some("NAS"), Some("NYS"), Some("AMS")] {
            for (start, end) in ranges {
                assert_eq!(
                    shape(resolve_in_index(&index, symbol, hint, d(start), d(end))),
                    shape(resolve_in_map(&map, symbol, hint, d(start), d(end))),
                    "{symbol} {hint:?} {start}..{end}"
                );
            }
        }
    }
    assert!(index.has_symbol("FB") && index.has_symbol("CLS") && !index.has_symbol("NONE"));
}

#[test]
fn bt60_n4_index_scale_12407_symbols_over_12305_records() {
    let records: Vec<_> = (0..12_305)
        .map(|i| record(&format!("S{i}"), "NAS", 1, None, None))
        .collect();
    let map = IdentityMap::test_map(records);
    let symbols: Vec<String> = (0..12_407).map(|i| format!("S{i}")).collect();
    let today = d("2026-12-10");
    let started = std::time::Instant::now();
    let index = SymbolIndex::new(&map);
    let indexed: Vec<bool> = symbols
        .iter()
        .map(|s| resolve_in_index(&index, s, None, today, today).is_ok())
        .collect();
    let index_ms = started.elapsed().as_millis();
    let started = std::time::Instant::now();
    let scanned: Vec<bool> = symbols
        .iter()
        .map(|s| resolve_in_map(&map, s, None, today, today).is_ok())
        .collect();
    let scan_ms = started.elapsed().as_millis();
    assert_eq!(indexed, scanned);
    assert_eq!(indexed.iter().filter(|ok| **ok).count(), 12_305);
    println!("BT60_N4 symbols=12407 records=12305 index_ms={index_ms} scan_ms={scan_ms}");
}

fn form25_delisted(symbol: &str, exchange: &str, cik: &str, valid_to: &str) -> IdentityRecord {
    let mut record = IdentityRecord::new(symbol, exchange, Some(cik), None, None, 1).unwrap();
    record.valid_from = None;
    record.valid_to = Some(d(valid_to));
    record.valid_to_basis = Some(ValidToBasis::Form25Rule10d);
    record.validity_basis = ValidityBasis::SecFilingProven;
    record.grade = AttributionGrade::FinalProven;
    record.evidence_urls = vec!["https://example.test/form25".into()];
    record
}

#[test]
fn bt155_stage2_r3_s2m1_same_exchange_reuse_has_no_conflict_quarantines_prior_bars_and_cert_promotes()
{
    use crate::us_ticker_identity::tests::TempRoot;

    let temp = TempRoot::new();
    let root = temp.0.to_str().unwrap();
    initialize_by_id_layout(root, "generation-1").unwrap();
    let store = IdentityMapStore::new(&identity_dir(root));
    let prior = form25_delisted("REUSE", "NAS", "0005000001", "2025-06-10");
    let prior_key = prior.security_key().clone();
    store.register(prior).unwrap();
    let observed: chrono::DateTime<chrono::Utc> =
        "2025-12-01T15:00:00Z".parse().unwrap();
    let outcome = store
        .reconcile_sec(
            &[SecObservation {
                symbol: "REUSE".into(),
                exchange: "NAS".into(),
                cik: "0005000002".into(),
                series_id: None,
                class_id: None,
                exchange_from_sec: true,
            }],
            observed,
        )
        .unwrap();
    assert_eq!(outcome.summary.added, 1);
    assert_eq!(outcome.summary.conflicted, 0);

    let map = store.load().unwrap();
    let rows: Vec<_> = map
        .records()
        .iter()
        .filter(|record| record.symbol == "REUSE")
        .collect();
    assert_eq!(rows.len(), 2);
    let a = map.record(&prior_key).unwrap();
    assert_eq!(a.conflict_state, ConflictState::None);
    let b = rows
        .iter()
        .find(|record| record.cik.as_deref() == Some("0005000002"))
        .unwrap();
    assert_eq!(b.conflict_state, ConflictState::None);
    assert_eq!(b.valid_from, None);
    assert_eq!(b.prior_delisted_through, Some(d("2025-06-10")));
    assert_eq!(b.grade, AttributionGrade::ProvisionalUnverified);

    assert_eq!(
        classify_row_for_record("", b, "D", &candle("2025-06-10", 100., true)).unwrap(),
        RowAttribution::Quarantine(QuarantineReason::PriorLifecycleUnregisteredQuarantined)
    );
    assert_eq!(
        classify_row_for_record("", b, "D", &candle("2025-12-01", 100., true)).unwrap(),
        RowAttribution::Keep
    );
    assert_eq!(
        classify_row_for_record("", b, "W", &candle("2025-06-09", 100., true)).unwrap(),
        RowAttribution::Quarantine(QuarantineReason::BoundaryStraddlingPeriodBar)
    );

    // Past A / current B / spanning clipped interval.
    let past = resolve_in_map(&map, "REUSE", None, d("2025-05-01"), d("2025-06-10")).unwrap();
    assert_eq!(past.security_key(), &prior_key);
    assert_eq!(
        past.warnings,
        vec![ResolveWarning::HistoricalLifecycleSelected]
    );
    let current = resolve_in_map(&map, "REUSE", None, d("2025-11-01"), d("2025-12-15")).unwrap();
    assert_eq!(current.security_key(), b.security_key());
    assert_eq!(
        (current.effective_start, current.effective_end),
        (d("2025-11-01"), d("2025-12-15"))
    );
    assert_eq!(current.warnings, vec![ResolveWarning::ProvisionalUnverified]);
    assert!(!current.prior_lifecycle_registered);
    let clipped = resolve_in_map(&map, "REUSE", None, d("2025-05-01"), d("2025-12-15")).unwrap();
    assert_eq!(clipped.security_key(), b.security_key());
    assert_eq!(
        (clipped.effective_start, clipped.effective_end),
        (d("2025-06-11"), d("2025-12-15"))
    );
    assert_eq!(
        clipped.warnings,
        vec![
            ResolveWarning::LifecycleClipped,
            ResolveWarning::ProvisionalUnverified
        ]
    );
    assert!(clipped.prior_lifecycle_registered);

    // Subsequent CERT proves valid_from after the prior delisting floor.
    let apply = store
        .apply_sec_filings(&[SecFilingLifecycleEvidence {
            cik: "0005000002".into(),
            symbol: Some("REUSE".into()),
            series_id: None,
            exchange: Some("NAS".into()),
            valid_from: Some(d("2025-11-15")),
            valid_to: None,
            form: FilingForm::Cert,
            evidence_url: "https://example.test/cert".into(),
        }])
        .unwrap();
    assert_eq!(apply.promoted, 1);
    let map = store.load().unwrap();
    let b = map
        .records()
        .iter()
        .find(|record| record.cik.as_deref() == Some("0005000002"))
        .unwrap();
    assert_eq!(b.valid_from, Some(d("2025-11-15")));
    assert_eq!(b.prior_delisted_through, Some(d("2025-06-10")));
    assert_eq!(b.validity_basis, ValidityBasis::SecFilingProven);
    assert_eq!(b.grade, AttributionGrade::FinalProven);
    assert_eq!(b.conflict_state, ConflictState::None);
    assert_eq!(
        classify_row_for_record("", b, "D", &candle("2025-06-10", 100., true)).unwrap(),
        RowAttribution::Quarantine(QuarantineReason::PriorLifecycleUnregisteredQuarantined)
    );
    assert_eq!(
        classify_row_for_record("", b, "D", &candle("2025-12-01", 100., true)).unwrap(),
        RowAttribution::Keep
    );
}

#[test]
fn bt155_stage2_r3_s2m1_cross_exchange_reuse_resolves_without_exchange_hint() {
    use crate::us_ticker_identity::tests::TempRoot;

    let temp = TempRoot::new();
    let root = temp.0.to_str().unwrap();
    initialize_by_id_layout(root, "generation-1").unwrap();
    let store = IdentityMapStore::new(&identity_dir(root));
    let prior = form25_delisted("XREU", "NYS", "0005000011", "2025-06-10");
    let prior_key = prior.security_key().clone();
    store.register(prior).unwrap();
    let observed: chrono::DateTime<chrono::Utc> =
        "2025-12-01T15:00:00Z".parse().unwrap();
    let outcome = store
        .reconcile_sec(
            &[SecObservation {
                symbol: "XREU".into(),
                exchange: "NAS".into(),
                cik: "0005000012".into(),
                series_id: None,
                class_id: None,
                exchange_from_sec: true,
            }],
            observed,
        )
        .unwrap();
    assert_eq!(outcome.summary.conflicted, 0);
    let map = store.load().unwrap();
    assert_eq!(
        map.record(&prior_key).unwrap().conflict_state,
        ConflictState::None
    );
    let b = map
        .records()
        .iter()
        .find(|record| record.cik.as_deref() == Some("0005000012"))
        .unwrap();
    assert_eq!(b.conflict_state, ConflictState::None);
    assert_eq!(b.valid_from, None);
    assert_eq!(b.prior_delisted_through, Some(d("2025-06-10")));

    let resolved = resolve_us_coordinate(
        root,
        "XREU",
        None,
        d("2025-12-01"),
        d("2025-12-20"),
    )
    .unwrap();
    assert_eq!(resolved.record.exchange, "NAS");
    assert_eq!(resolved.security_key(), b.security_key());
    assert_eq!(resolved.warnings, vec![ResolveWarning::ProvisionalUnverified]);
}

#[test]
fn bt155_stage2_r3_s2m1_real_overlap_isolates_and_cert_before_floor_is_rejected() {
    use crate::us_ticker_identity::tests::TempRoot;

    let observed: chrono::DateTime<chrono::Utc> = "2025-12-01T15:00:00Z".parse().unwrap();
    let observation = [SecObservation {
        symbol: "REUSE".into(),
        exchange: "NAS".into(),
        cik: "0005000022".into(),
        series_id: None,
        class_id: None,
        exchange_from_sec: true,
    }];
    // ① Same day and earlier than valid_to must isolate both records.
    for observed_str in ["2025-06-10T15:00:00Z", "2025-06-05T15:00:00Z"] {
        let temp = TempRoot::new();
        let root = temp.0.to_str().unwrap();
        initialize_by_id_layout(root, "generation-1").unwrap();
        let store = IdentityMapStore::new(&identity_dir(root));
        let prior = form25_delisted("REUSE", "NAS", "0005000021", "2025-06-10");
        let prior_key = prior.security_key().clone();
        store.register(prior).unwrap();
        let same_or_before: chrono::DateTime<chrono::Utc> = observed_str.parse().unwrap();
        store
            .reconcile_sec(&observation, same_or_before)
            .unwrap();
        let map = store.load().unwrap();
        let a = map.record(&prior_key).unwrap();
        let b = map
            .records()
            .iter()
            .find(|record| record.cik.as_deref() == Some("0005000022"))
            .unwrap();
        assert_eq!(a.conflict_state, ConflictState::OverlappingAliasConflict);
        assert_eq!(b.conflict_state, ConflictState::OverlappingAliasConflict);
        assert_eq!(b.prior_delisted_through, None);
    }
    // ② valid_to == None isolates.
    {
        let temp = TempRoot::new();
        let root = temp.0.to_str().unwrap();
        initialize_by_id_layout(root, "generation-1").unwrap();
        let store = IdentityMapStore::new(&identity_dir(root));
        let mut prior = IdentityRecord::new("REUSE", "NAS", Some("0005000021"), None, None, 1).unwrap();
        prior.valid_from = None;
        prior.valid_to = None;
        prior.validity_basis = ValidityBasis::SecFilingProven;
        prior.grade = AttributionGrade::FinalProven;
        prior.evidence_urls = vec!["https://example.test/form25".into()];
        let prior_key = prior.security_key().clone();
        store.register(prior).unwrap();
        store.reconcile_sec(&observation, observed).unwrap();
        let map = store.load().unwrap();
        assert_eq!(
            map.record(&prior_key).unwrap().conflict_state,
            ConflictState::OverlappingAliasConflict
        );
        let b = map
            .records()
            .iter()
            .find(|record| record.cik.as_deref() == Some("0005000022"))
            .unwrap();
        assert_eq!(b.conflict_state, ConflictState::OverlappingAliasConflict);
        assert_eq!(b.prior_delisted_through, None);
    }
    // ③ valid_to_basis == None isolates.
    {
        let temp = TempRoot::new();
        let root = temp.0.to_str().unwrap();
        initialize_by_id_layout(root, "generation-1").unwrap();
        let store = IdentityMapStore::new(&identity_dir(root));
        let mut prior = IdentityRecord::new("REUSE", "NAS", Some("0005000021"), None, None, 1).unwrap();
        prior.valid_from = None;
        prior.valid_to = Some(d("2025-06-10"));
        prior.valid_to_basis = None;
        prior.validity_basis = ValidityBasis::SecFilingProven;
        prior.grade = AttributionGrade::FinalProven;
        prior.evidence_urls = vec!["https://example.test/form25".into()];
        let prior_key = prior.security_key().clone();
        store.register(prior).unwrap();
        store.reconcile_sec(&observation, observed).unwrap();
        let map = store.load().unwrap();
        assert_eq!(
            map.record(&prior_key).unwrap().conflict_state,
            ConflictState::OverlappingAliasConflict
        );
        let b = map
            .records()
            .iter()
            .find(|record| record.cik.as_deref() == Some("0005000022"))
            .unwrap();
        assert_eq!(b.conflict_state, ConflictState::OverlappingAliasConflict);
        assert_eq!(b.prior_delisted_through, None);
    }
    // ④ Subsequent CERT with valid_from <= prior_delisted_through is rejected.
    {
        let temp = TempRoot::new();
        let root = temp.0.to_str().unwrap();
        initialize_by_id_layout(root, "generation-1").unwrap();
        let store = IdentityMapStore::new(&identity_dir(root));
        store
            .register(form25_delisted("REUSE", "NAS", "0005000021", "2025-06-10"))
            .unwrap();
        store.reconcile_sec(&observation, observed).unwrap();
        for vf in ["2025-06-10", "2025-06-05"] {
            let apply = store
                .apply_sec_filings(&[SecFilingLifecycleEvidence {
                    cik: "0005000022".into(),
                    symbol: Some("REUSE".into()),
                    series_id: None,
                    exchange: Some("NAS".into()),
                    valid_from: Some(d(vf)),
                    valid_to: None,
                    form: FilingForm::Cert,
                    evidence_url: "https://example.test/cert".into(),
                }])
                .unwrap();
            assert_eq!(apply.rejected, 1, "valid_from {vf} must be rejected");
            let map = store.load().unwrap();
            let b = map
                .records()
                .iter()
                .find(|record| record.cik.as_deref() == Some("0005000022"))
                .unwrap();
            assert_eq!(b.valid_from, None);
            assert_eq!(b.grade, AttributionGrade::ProvisionalUnverified);
            assert_eq!(b.validity_basis, ValidityBasis::SecListedUncontested);
            assert_eq!(b.prior_delisted_through, Some(d("2025-06-10")));
        }
    }
}
