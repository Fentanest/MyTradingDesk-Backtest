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
    let legacy = us_key(None, None);
    assert_eq!(
        equity_us_store_path(root, &legacy, "LIFE").unwrap(),
        std::path::Path::new(root)
            .join("candle-store/us/D/LIFE.csv")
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
