use super::*;

fn member(symbol: &str, security_key: &str, store_ref: &str, native_key: &str) -> Member {
    Member {
        owner: "us_incremental".into(),
        campaign: "campaign".into(),
        manifest: "a".repeat(64),
        target: "2026-09-01".into(),
        asset: "equity_us".into(),
        market: "us".into(),
        venue: "regular".into(),
        symbol: symbol.into(),
        timeframe: "D".into(),
        bucket_id: "2026-09-01".into(),
        security_key: Some(security_key.into()),
        bucket_kind: "calendar_period".into(),
        listing_exchange: Some("NAS".into()),
        timezone: "America/New_York".into(),
        store_ref: store_ref.into(),
        native_key: native_key.into(),
        reported: None,
        _boundary: None,
    }
}

#[test]
fn b33b_s2c_member_identity_separates_two_lives_of_one_ticker() {
    let old_key = "fb__exch-NAS__sym-LIFE__g-001";
    let new_key = "fb__exch-NAS__sym-LIFE__g-002";
    let old = member(
        "LIFE",
        old_key,
        "candle-store/us/by-id/D/fb__exch-NAS__sym-LIFE__g-001.csv",
        "us:regular:LIFE:fb__exch-NAS__sym-LIFE__g-001:D:2026-09-01",
    );
    let new = member(
        "LIFE",
        new_key,
        "candle-store/us/by-id/D/fb__exch-NAS__sym-LIFE__g-002.csv",
        "us:regular:LIFE:fb__exch-NAS__sym-LIFE__g-002:D:2026-09-01",
    );
    assert_ne!(old.coordinate_id(), new.coordinate_id());
    assert_ne!(old.row_id(), new.row_id());
    assert_ne!(old.sort_key(), new.sort_key());
    assert_ne!(old.store_ref, new.store_ref);
    assert_ne!(old.native_key, new.native_key);
}

#[test]
fn b33b_s2c_us_leg_deserializes_optional_security_key() {
    let raw = r#"{
        "symbol": {"symbol": "LIFE", "exchange": "NAS"},
        "period": "D",
        "target_date": "2026-09-01",
        "bucket_id": "2026-09-01",
        "security_key": "fb__exch-NAS__sym-LIFE__g-002"
    }"#;
    let leg: UsLeg = serde_json::from_str(raw).unwrap();
    assert_eq!(
        leg.security_key.as_deref(),
        Some("fb__exch-NAS__sym-LIFE__g-002")
    );
    let legacy = r#"{
        "symbol": {"symbol": "LIFE", "exchange": "NAS"},
        "period": "D",
        "target_date": "2026-09-01",
        "bucket_id": "2026-09-01"
    }"#;
    let leg: UsLeg = serde_json::from_str(legacy).unwrap();
    assert!(leg.security_key.is_none());
}
