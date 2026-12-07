use super::*;

fn us_key(physical_id: Option<&str>, revision: Option<u64>) -> IngestionKey {
    IngestionKey {
        asset: "equity_us".into(),
        market: "us".into(),
        symbol: "LIFE".into(),
        timeframe: "D".into(),
        physical_id: physical_id.map(str::to_owned),
        identity_map_revision: revision,
    }
}

fn bar(day: &str) -> crate::candle::Candle {
    let ts = chrono::NaiveDate::parse_from_str(day, "%Y-%m-%d")
        .unwrap()
        .and_hms_opt(0, 0, 0)
        .unwrap()
        .and_utc()
        .timestamp();
    crate::candle::Candle::new(ts, 100., 101., 99., 100.5, 10.)
}

fn by_id_life(
    generation: u16,
    from: &str,
    to: Option<&str>,
) -> crate::us_ticker_identity::identity_map::IdentityRecord {
    use crate::us_ticker_identity::identity_map::{AttributionGrade, IdentityRecord, ValidityBasis};
    let mut record = IdentityRecord::new("LIFE", "NAS", None, None, None, generation).unwrap();
    record.valid_from = Some(chrono::NaiveDate::parse_from_str(from, "%Y-%m-%d").unwrap());
    record.valid_to = to.map(|day| chrono::NaiveDate::parse_from_str(day, "%Y-%m-%d").unwrap());
    record.validity_basis = ValidityBasis::RegistryOverride;
    record.grade = AttributionGrade::FinalProven;
    record.evidence_urls = vec!["https://example.test/filing".into()];
    record
}

#[test]
fn b33b_s2c_idempotency_key_separates_lives_and_revisions() {
    let legacy = us_key(None, None);
    assert_eq!(legacy.idempotency_key(), "equity_us:us:LIFE:D");

    let old = us_key(Some("fb__exch-NAS__sym-LIFE__g-001"), Some(1));
    let new = us_key(Some("fb__exch-NAS__sym-LIFE__g-002"), Some(1));
    let bumped = us_key(Some("fb__exch-NAS__sym-LIFE__g-001"), Some(2));
    assert_ne!(old.idempotency_key(), new.idempotency_key());
    assert_ne!(old.idempotency_key(), bumped.idempotency_key());
    assert_ne!(new.idempotency_key(), bumped.idempotency_key());
    assert_eq!(
        old.idempotency_key(),
        "equity_us:us:LIFE:D:id=fb__exch-NAS__sym-LIFE__g-001:rev=1"
    );
}

#[test]
fn b33b_s2c_equity_us_store_path_uses_physical_id_only() {
    let temp = crate::us_ticker_identity::tests::TempRoot::new();
    let root = temp.0.to_str().unwrap();
    let key = us_key(Some("fb__exch-NAS__sym-LIFE__g-001"), Some(1));
    let resolved = equity_us_store_path(root, &key, "LIFE").unwrap();
    assert_eq!(
        resolved,
        crate::us_ticker_identity::coords::by_id_csv_path(
            root,
            "D",
            &"fb__exch-NAS__sym-LIFE__g-001".parse().unwrap()
        )
        .unwrap()
    );
    assert!(!resolved.ends_with("candle-store/us/D/LIFE.csv"));
    // An empty store is on its way to `by-id`, so a physical-id-less key is
    // refused instead of falling back to the legacy `{symbol}.csv`.
    let legacy = us_key(None, None);
    let error = equity_us_store_path(root, &legacy, "LIFE").unwrap_err();
    assert!(error.to_string().contains("physical_id"), "{error}");
}

#[test]
fn b33b_s2c_by_id_layout_refuses_physical_id_less_store_path() {
    let temp = crate::us_ticker_identity::tests::TempRoot::new();
    let root = temp.0.to_str().unwrap();
    crate::us_ticker_identity::coords::initialize_by_id_layout(root, "generation-1").unwrap();
    let error = equity_us_store_path(root, &us_key(None, None), "LIFE").unwrap_err();
    assert!(error.to_string().contains("physical_id"), "{error}");

    // An unmigrated legacy store keeps the legacy coordinate byte for byte.
    let legacy = crate::us_ticker_identity::tests::TempRoot::new();
    let legacy_root = legacy.0.to_str().unwrap();
    std::fs::create_dir_all(legacy.0.join("candle-store/us/D")).unwrap();
    std::fs::write(legacy.0.join("candle-store/us/D/AAA.csv"), b"legacy\n").unwrap();
    assert_eq!(
        equity_us_store_path(legacy_root, &us_key(None, None), "LIFE").unwrap(),
        std::path::Path::new(legacy_root)
            .join("candle-store/us/D/LIFE.csv")
    );
}

#[test]
fn b33b_s2c_physical_identity_round_trips_through_key_and_store_miss() {
    use crate::historical_reader::{AssetClass, HistoricalKey};

    let historical = HistoricalKey {
        asset: AssetClass::EquityUs,
        market: "us".into(),
        symbol: "LIFE".into(),
        timeframe: "D".into(),
        physical_id: Some("fb__exch-NAS__sym-LIFE__g-001".into()),
        identity_map_revision: Some(7),
    };
    let converted: IngestionKey = (&historical).into();
    assert_eq!(
        converted.physical_id.as_deref(),
        Some("fb__exch-NAS__sym-LIFE__g-001")
    );
    assert_eq!(converted.identity_map_revision, Some(7));
    assert_eq!(
        converted.idempotency_key(),
        "equity_us:us:LIFE:D:id=fb__exch-NAS__sym-LIFE__g-001:rev=7"
    );

    let body: StoreMissBody = serde_json::from_value(serde_json::json!({
        "key": {
            "asset": "equity_us",
            "market": "us",
            "symbol": "LIFE",
            "timeframe": "D",
            "physical_id": "fb__exch-NAS__sym-LIFE__g-001",
            "identity_map_revision": 7
        },
        "required_start_ts": 1788220800,
        "required_end_ts": 1788220800
    }))
    .unwrap();
    assert_eq!(
        body.key.physical_id.as_deref(),
        Some("fb__exch-NAS__sym-LIFE__g-001")
    );
    assert_eq!(body.key.identity_map_revision, Some(7));
    assert_eq!(
        IngestionKey::from(&body.key).idempotency_key(),
        converted.idempotency_key()
    );
}

#[tokio::test]
async fn b33b_s2c_two_lives_register_as_distinct_pending_requests() {
    let root = crate::test_temp::TestTempDir::new("b33b-s2c-ingestion");
    let service = CandleIngestionService::open(root.as_str()).unwrap();
    let (old_id, old_duplicate) = service
        .register(
            us_key(Some("fb__exch-NAS__sym-LIFE__g-001"), Some(1)),
            "user_registration",
        )
        .unwrap();
    let (new_id, new_duplicate) = service
        .register(
            us_key(Some("fb__exch-NAS__sym-LIFE__g-002"), Some(1)),
            "user_registration",
        )
        .unwrap();
    assert!(!old_duplicate);
    assert!(!new_duplicate);
    assert_ne!(old_id, new_id);
    assert_eq!(
        service
            .snapshot()
            .iter()
            .filter(|request| request.key.symbol == "LIFE")
            .count(),
        2
    );
}

#[tokio::test]
async fn b33b_s2c_old_completion_and_failure_do_not_touch_new_life() {
    let temp = crate::us_ticker_identity::tests::TempRoot::new();
    let root = temp.0.to_str().unwrap();
    let _owner = crate::series_ledger_store::test_owner(&temp.0);
    crate::us_ticker_identity::coords::initialize_by_id_layout(root, "generation-1").unwrap();
    crate::provider_bad_rows::tests::initialize(root);

    let old = by_id_life(1, "2010-01-01", Some("2015-01-01"));
    let failed = by_id_life(2, "2016-01-01", Some("2017-01-01"));
    let new = by_id_life(3, "2020-01-01", None);
    let old_key = old.security_key().clone();
    let failed_key = failed.security_key().clone();
    let new_key = new.security_key().clone();
    let store = crate::us_ticker_identity::IdentityMapStore::new(
        &crate::us_ticker_identity::coords::identity_dir(root),
    );
    store.register(old).unwrap();
    store.register(failed).unwrap();
    store.register(new).unwrap();

    // S_old has a completed by-id series with provenance.
    crate::candle_provenance::scope(async {
        let raw = "{\"rsp_cd\":\"00000\",\"g3204OutBlock1\":[]}";
        crate::candle_provenance::capture(ProviderProof {
            provider: "ls".into(),
            endpoint_tr: "g3204".into(),
            request_date_start: "19850101".into(),
            request_date_end: "20261231".into(),
            request_hash: crate::candle_csv::sha(b"b33b-s2c-ingestion-request"),
            response_hash: crate::candle_csv::sha(raw.as_bytes()),
            raw_response: raw.into(),
            http_status: 200,
            ..Default::default()
        });
        crate::us_candle_store::merge_write_with_physical_id(
            root,
            "D",
            "LIFE",
            Some(old_key.as_str()),
            &[bar("2012-06-01")],
        )
        .await
    })
    .await
    .unwrap();

    let service = CandleIngestionService::open(root).unwrap();
    let (old_id, old_duplicate) = service
        .register(us_key(Some(old_key.as_str()), Some(1)), "user_registration")
        .unwrap();
    assert!(!old_duplicate);
    {
        let mut ledger = service.ledger.lock().unwrap();
        let request = ledger
            .requests
            .iter_mut()
            .find(|request| request.request_id == old_id)
            .unwrap();
        request.state = RequestState::Completed;
        persist_locked(&service.path, &ledger).unwrap();
    }

    let (failed_id, _) = service
        .register(
            us_key(Some(failed_key.as_str()), Some(1)),
            "user_registration",
        )
        .unwrap();
    service
        .fail(&failed_id, "fixture", "permanent", "permanent fixture", false)
        .unwrap();
    assert_eq!(
        service
            .snapshot()
            .into_iter()
            .find(|request| request.request_id == failed_id)
            .unwrap()
            .state,
        RequestState::Failed
    );

    // A completed and a permanently failed prior life never block or alias the
    // next life's registration.
    let (new_id, new_duplicate) = service
        .register(us_key(Some(new_key.as_str()), Some(1)), "user_registration")
        .unwrap();
    assert!(!new_duplicate);
    assert_ne!(new_id, old_id);
    assert_ne!(new_id, failed_id);

    let snapshot = service.snapshot();
    let request = |id: &str| {
        snapshot
            .iter()
            .find(|request| request.request_id == id)
            .unwrap()
            .clone()
    };
    assert!(test_target_satisfied(root, &request(&old_id)));
    assert!(!test_target_satisfied(root, &request(&failed_id)));
    assert!(!test_target_satisfied(root, &request(&new_id)));
    assert_eq!(
        snapshot
            .iter()
            .filter(|request| request.key.symbol == "LIFE")
            .count(),
        3
    );
}
