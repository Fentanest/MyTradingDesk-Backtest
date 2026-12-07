use super::*;
use std::collections::BTreeMap;

fn leg_fixture(security_key: &str) -> UpdateLeg {
    UpdateLeg {
        completion: None,
        symbol: UsSymbol {
            security_key: Some(security_key.to_owned()),
            symbol: "LIFE".into(),
            exchcd: "82".into(),
            exchange: "NAS".into(),
            active: true,
            source: vec!["fixture".into()],
            extra: BTreeMap::new(),
        },
        period: "D".into(),
        security_key: Some(security_key.to_owned()),
        tier: UpdateTier::Hot,
        daily_back_days: 1,
        target_date: "2026-09-01".into(),
        bucket_id: "2026-09-01".into(),
    }
}

#[test]
fn b33b_s2c_two_lives_have_distinct_update_keys_and_coordinates() {
    let key_a = crate::us_ticker_identity::UsSecurityKey::issue(
        "LIFE", "NAS", None, None, None, 1,
    )
    .unwrap();
    let key_b = crate::us_ticker_identity::UsSecurityKey::issue(
        "LIFE", "NAS", None, None, None, 2,
    )
    .unwrap();
    let old = leg_fixture(key_a.as_str());
    let new = leg_fixture(key_b.as_str());

    assert_ne!(key(&old), key(&new));
    assert!(key(&old).contains(key_a.as_str()));
    assert!(key(&new).contains(key_b.as_str()));

    let state = crate::us_candle_store::UsUpdateState::default();
    let isolation = fresh(&state, &old);
    assert!(same_coordinate(&isolation, &old));
    assert!(!same_coordinate(&isolation, &new));
}
