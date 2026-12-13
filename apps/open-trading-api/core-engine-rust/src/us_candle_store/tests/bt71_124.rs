//! BT #71 items 1: `ByIdV1` collection coordinates (path, lock, completion, retry key).
use super::*;
use crate::us_ticker_identity::coords;

const KEY_A: &str = "cik-0000000001__sym-AAA__g-001";
const KEY_B: &str = "cik-0000000002__sym-AAA__g-001";

fn root(tag: &str) -> crate::test_temp::TestTempDir {
    let dir = crate::test_temp::TestTempDir::new(&format!("bt71-124-{tag}"));
    coords::initialize_by_id_layout(dir.as_str(), "generation-1").unwrap();
    dir
}

fn leg(key: &str) -> UpdateLeg {
    UpdateLeg {
        symbol: UsSymbol {
            symbol: "AAA".into(),
            exchcd: "82".into(),
            exchange: "NAS".into(),
            active: false,
            source: vec!["test".into()],
            security_key: Some(key.into()),
            extra: BTreeMap::new(),
        },
        period: "1m".into(),
        security_key: Some(key.into()),
        tier: UpdateTier::Hot,
        daily_back_days: 33,
        target_date: "2026-09-03".into(),
        bucket_id: "2026-09-03".into(),
        completion: None,
    }
}

fn day(s: &str) -> NaiveDate {
    NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
}

#[test]
fn by_id_collection_path_never_falls_back_to_legacy_ticker_file() {
    let dir = root("path");
    let root = dir.as_str();
    let key: crate::us_ticker_identity::UsSecurityKey = KEY_A.parse().unwrap();
    let keyed = coords::by_id_csv_path(root, "D", &key).unwrap();
    assert_eq!(
        collection_csv_path(root, "D", "AAA", Some(KEY_A), day("2026-09-03"), day("2026-09-03")),
        Some(keyed)
    );
    // Unregistered ticker without a key: unresolved, not `{SYMBOL}.csv`.
    assert_eq!(
        collection_csv_path(root, "D", "AAA", None, day("2026-09-03"), day("2026-09-03")),
        None
    );
    assert_ne!(
        collection_csv_path(root, "D", "AAA", Some(KEY_A), day("2026-09-03"), day("2026-09-03")),
        Some(csv_path(root, "D", "AAA"))
    );
}

#[test]
fn reused_ticker_lives_get_distinct_coordinate_locks() {
    let dir = root("lock");
    let root = dir.as_str();
    let a = collection_gate::coordinate(root, &leg(KEY_A));
    let b = collection_gate::coordinate(root, &leg(KEY_B));
    assert!(!Arc::ptr_eq(&a, &b), "two lives of one ticker must not share a lock");
    assert!(Arc::ptr_eq(&a, &collection_gate::coordinate(root, &leg(KEY_A))));
}

#[test]
fn period_completion_reads_the_keyed_by_id_file_only() {
    let dir = root("complete");
    let root = dir.as_str();
    let key: crate::us_ticker_identity::UsSecurityKey = KEY_A.parse().unwrap();
    let path = coords::by_id_csv_path(root, "D", &key).unwrap();
    let mut row = crate::candle_csv::Row::legacy(Candle::new(
        day("2026-09-03").and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp(),
        1.0,
        2.0,
        0.5,
        1.5,
        10.0,
    ));
    row.proof_id = "ab".repeat(32);
    row.source = "ls".into();
    row.price_basis = "raw".into();
    row.seal();
    crate::backfill_util::create_parent(&path).unwrap();
    std::fs::write(&path, row.encode()).unwrap();
    assert!(!csv_path(root, "D", "AAA").exists(), "legacy file must be absent");
    let plan = crate::candle_store::period_completion::PeriodCompletion {
        start: "2026-09-01".into(),
        end: "2026-09-04".into(),
        calendar_start: None,
        allowed: Default::default(),
        missing: Default::default(),
    };
    let proofs = period_completion::complete(root, "AAA", Some(KEY_A), "D", &plan).unwrap();
    assert_eq!(proofs, vec!["ab".repeat(32)]);
    // The other life has no file: fail-closed, not the first life's rows.
    assert!(period_completion::complete(root, "AAA", Some(KEY_B), "D", &plan).is_err());
}

#[test]
fn daily_retry_keeps_security_key_across_serialization_and_upsert() {
    let mut sym = leg(KEY_A).symbol;
    let mut st = UsUpdateState::default();
    upsert_daily_retry(&mut st, &sym, "2026-09-03", false, None, 1_788_000_000);
    assert_eq!(st.daily_retries[0].security_key.as_deref(), Some(KEY_A));
    let back: UsDailyRetry =
        serde_json::from_str(&serde_json::to_string(&st.daily_retries[0]).unwrap()).unwrap();
    assert_eq!(back.security_key.as_deref(), Some(KEY_A));
    // Old disk entries (no field) deserialize and are filled on the next upsert.
    let mut old: serde_json::Value = serde_json::to_value(&back).unwrap();
    old.as_object_mut().unwrap().remove("security_key");
    st.daily_retries[0] = serde_json::from_value(old).unwrap();
    assert_eq!(st.daily_retries[0].security_key, None);
    sym.security_key = Some(KEY_A.into());
    upsert_daily_retry(&mut st, &sym, "2026-09-03", false, None, 1_788_000_100);
    assert_eq!(st.daily_retries[0].security_key.as_deref(), Some(KEY_A));
}
