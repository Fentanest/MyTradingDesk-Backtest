use super::*;
use crate::candle::Candle;
use crate::candle_csv::Row;
use crate::candle_ingestion::ProviderProof;
use crate::series_ledger_store::test_owner;
use crate::us_ticker_identity::coords::UsStoreLayout;
use crate::us_ticker_identity::identity_map::{
    AttributionGrade, ConflictState, IdentityMap, IdentityRecord, ValidityBasis,
};
use crate::us_ticker_identity::tests::TempRoot;
use chrono::NaiveDate;

fn d(value: &str) -> NaiveDate {
    NaiveDate::parse_from_str(value, "%Y-%m-%d").unwrap()
}

fn candle(day: &str, open: f64, high: f64, low: f64, close: f64, volume: f64) -> Candle {
    Candle::new(
        d(day).and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp(),
        open,
        high,
        low,
        close,
        volume,
    )
}

fn page() -> ProviderProof {
    ProviderProof {
        provider: "ls".into(),
        endpoint_tr: "fixture".into(),
        raw_response: "{}".into(),
        response_hash: sha(b"{}"),
        request_hash: sha(b"fixture"),
        ..ProviderProof::default()
    }
}

fn v2_rows(root: &str, coordinate: &str, period: &str, candles: &[Candle]) -> Vec<Row> {
    candle_provenance::attribute_with(root, coordinate, candles, period, vec![page()]).unwrap()
}

fn write_rows(root: &Path, coordinate: &str, rows: &[Row]) {
    let path = root.join(coordinate);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let body: String = rows.iter().map(Row::encode).collect();
    std::fs::write(path, body).unwrap();
}

fn final_record(symbol: &str, valid_from: Option<&str>) -> IdentityRecord {
    let mut record = IdentityRecord::new(symbol, "NAS", None, None, None, 1).unwrap();
    record.valid_from = valid_from.map(d);
    record.validity_basis = ValidityBasis::RegistryOverride;
    record.grade = AttributionGrade::FinalProven;
    record.evidence_urls = vec!["https://example.test/filing".into()];
    record
}

fn publish_map(root: &Path, records: Vec<IdentityRecord>) {
    let dir = coords::identity_dir(root.to_str().unwrap());
    std::fs::create_dir_all(&dir).unwrap();
    let map = IdentityMap::test_map(records);
    std::fs::write(
        dir.join("identity-map.json"),
        serde_json::to_vec(&map).unwrap(),
    )
    .unwrap();
}

#[test]
fn b33b_s3_zero_legacy_by_id_to_next_gen_correction_and_rollback() {
    let temp = TempRoot::new();
    let root = temp.0.clone();
    let _owner = test_owner(&root);
    let root_s = root.to_str().unwrap();

    // A provisional by-id generation-1 record with no proven start.
    let record = IdentityRecord::new("MIGQ", "NAS", None, None, None, 1).unwrap();
    let key = record.security_key().clone();
    publish_map(&root, vec![record]);
    coords::publish_layout_marker(root_s, "generation-1").unwrap();

    let d_coord = coords::by_id_store_ref("D", &key).unwrap();
    let w_coord = coords::by_id_store_ref("W", &key).unwrap();
    let old_d = candle("2020-01-02", 10., 11., 9., 10.5, 100.);
    let new_d = candle("2020-01-15", 20., 21., 19., 20.5, 200.);
    let straddle_w = candle("2020-01-06", 30., 31., 29., 30.5, 300.);
    let new_w = candle("2020-01-13", 40., 41., 39., 40.5, 400.);
    let d_rows = v2_rows(root_s, &d_coord, "D", &[old_d, new_d]);
    let w_rows = v2_rows(root_s, &w_coord, "W", &[straddle_w, new_w]);
    write_rows(&root, &d_coord, &d_rows);
    write_rows(&root, &w_coord, &w_rows);
    let original_d_bytes = std::fs::read(root.join(&d_coord)).unwrap();

    // §3-2 conflict discovery then an evidence-backed boundary confirmation.
    coords::mark_conflict_and_invalidate(
        root_s,
        &key,
        ConflictState::PendingBoundaryVerification,
    )
    .unwrap();
    assert!(coords::resolve_us_coordinate(
        root_s,
        "MIGQ",
        None,
        d("2020-01-01"),
        d("2021-01-01")
    )
    .is_err());
    IdentityMapStore::new(&coords::identity_dir(root_s))
        .update(&key, |record| {
            record.valid_from = Some(d("2020-01-08"));
            record.conflict_state = ConflictState::None;
            record.validity_basis = ValidityBasis::RegistryOverride;
            record.grade = AttributionGrade::FinalProven;
            record.evidence_urls = vec!["https://example.test/filing".into()];
            Ok(())
        })
        .unwrap();

    let plan = super::plan(&root, None).unwrap();
    assert_eq!(plan.source_generation, "generation-1");
    assert_eq!(plan.target_generation, "generation-2");
    assert!(plan
        .entries
        .iter()
        .all(|entry| entry.source_coordinate.starts_with("candle-store/us/by-id/")));
    assert!(plan.mappings.iter().any(|mapping| mapping
        .quarantine_reason
        .as_deref()
        == Some("boundary_straddling_period_bar")));

    // Interrupt at the staged→by-id promotion, then resume idempotently.
    apply(&root, &plan, |step| {
        if step == 2 {
            anyhow::bail!("injected stage-2 interruption");
        }
        Ok(())
    })
    .unwrap_err();
    apply(&root, &plan, |_| Ok(())).unwrap();
    apply(&root, &plan, |_| Ok(())).unwrap();
    verify(&root, &plan).unwrap();

    let read = crate::us_candle_store::read_range(root_s, "D", "MIGQ", None, None);
    assert_eq!(read, vec![new_d]);
    let mappings: usize = plan.mappings.len();
    let quarantined = plan
        .mappings
        .iter()
        .filter(|mapping| mapping.quarantine_reason.is_some())
        .count();
    assert_eq!(mappings, plan.entries.iter().map(|e| e.input_rows).sum::<usize>());
    assert!(quarantined >= 2);

    rollback(&root, &plan).unwrap();
    assert_eq!(
        coords::detect_layout(root_s).unwrap(),
        UsStoreLayout::ByIdV1 {
            active_generation: "generation-1".into()
        }
    );
    assert_eq!(std::fs::read(root.join(&d_coord)).unwrap(), original_d_bytes);
    let restored = crate::candle_csv::read(&root.join(&d_coord)).unwrap();
    assert_eq!(restored, d_rows);
    candle_provenance::verify(root_s, &d_coord, &restored).unwrap();
}

#[test]
fn b33b_s3_sckt_four_row_types_migration_preserves_real_and_outside_rows() {
    let temp = TempRoot::new();
    let root = temp.0.clone();
    let root_s = root.to_str().unwrap();

    let flat_inside = Row::legacy(candle("2012-06-04", 10., 10., 10., 10., 0.));
    let normal_inside = Row::legacy(candle("2012-06-01", 10., 11., 9., 10.5, 100.));
    let flat_outside = Row::legacy(candle("2016-06-22", 10., 10., 10., 10., 0.));
    let weekend_label = Row::legacy(candle("2012-06-02", 10., 11., 9., 10.5, 100.));
    write_rows(
        &root,
        "candle-store/us/D/SCKT.csv",
        &[flat_inside, normal_inside.clone(), flat_outside.clone()],
    );
    write_rows(&root, "candle-store/us/W/SCKT.csv", &[weekend_label]);

    let plan = super::plan(&root, None).unwrap();
    assert_eq!(plan.source_generation, "legacy_v0");
    assert_eq!(plan.target_generation, "generation-1");
    let reasons: BTreeSet<&str> = plan
        .mappings
        .iter()
        .filter_map(|mapping| mapping.quarantine_reason.as_deref())
        .collect();
    assert!(reasons.contains("synthetic_flat_zero_volume"));
    assert!(reasons.contains("non_trading_period_label"));

    apply(&root, &plan, |_| Ok(())).unwrap();
    verify(&root, &plan).unwrap();

    let map = IdentityMapStore::new(&coords::identity_dir(root_s))
        .load()
        .unwrap();
    let sckt = map.records().iter().find(|rec| rec.symbol == "SCKT").unwrap();
    assert!(sckt.valid_from.is_none());
    assert_eq!(sckt.rules.len(), 2);
    let d_coord = coords::by_id_store_ref("D", sckt.security_key()).unwrap();
    let stored = crate::candle_csv::read(&root.join(&d_coord)).unwrap();
    assert_eq!(stored.len(), 2);
    assert!(stored.iter().all(|row| row.source == "legacy_unattributed"));
    assert!(stored.iter().any(|row| row.candle.ts == normal_inside.candle.ts));
    assert!(stored.iter().any(|row| row.candle.ts == flat_outside.candle.ts));

    rollback(&root, &plan).unwrap();
    assert_eq!(coords::detect_layout(root_s).unwrap(), UsStoreLayout::LegacyV0);
    assert!(!root.join("shared/us-identity/identity-map.json").exists());
    assert_eq!(
        crate::candle_csv::read(&root.join("candle-store/us/D/SCKT.csv"))
            .unwrap()
            .len(),
        3
    );
}

struct Mixed {
    temp: TempRoot,
    root: PathBuf,
    coordinate: String,
    original: Vec<u8>,
}

fn mixed_fixture() -> Mixed {
    let temp = TempRoot::new();
    let root = temp.0.clone();
    let root_s = root.to_str().unwrap();
    let record = final_record("LEGX", Some("2012-01-01"));
    publish_map(&root, vec![record]);

    let coordinate = "candle-store/us/D/LEGX.csv".to_owned();
    let good = v2_rows(
        root_s,
        &coordinate,
        "D",
        &[candle("2012-02-01", 10., 11., 9., 10.5, 100.)],
    );
    // ② a valid proof from another coordinate, kept with a consistent row hash.
    let other = v2_rows(
        root_s,
        "candle-store/us/D/OTHER.csv",
        "D",
        &[candle("2012-02-02", 10., 11., 9., 10.5, 100.)],
    );
    // ③ proof exists for this coordinate, but this content is not in it.
    let mut absent = good[0].clone();
    absent.candle = candle("2012-02-03", 12., 13., 11., 12.5, 150.);
    absent.seal();
    // ④ a broken final row hash.
    let mut bad_hash = good[0].clone();
    bad_hash.row_hash = "0".repeat(64);
    // ⑤ a normal six-column legacy row.
    let legacy = Row::legacy(candle("2012-03-01", 20., 21., 19., 20.5, 200.));
    // ⑥ same timestamp, different content.
    let conflict_a = Row::legacy(candle("2012-04-01", 30., 31., 29., 30.5, 300.));
    let conflict_b = Row::legacy(candle("2012-04-01", 30., 32., 29., 31.5, 350.));

    write_rows(
        &root,
        &coordinate,
        &[
            good[0].clone(),
            other[0].clone(),
            absent,
            bad_hash,
            legacy,
            conflict_a,
            conflict_b,
        ],
    );
    let original = std::fs::read(root.join(&coordinate)).unwrap();
    Mixed {
        temp,
        root,
        coordinate,
        original,
    }
}

fn assert_mixed_plan(plan: &Plan) {
    let reasons: BTreeSet<&str> = plan
        .mappings
        .iter()
        .filter_map(|mapping| mapping.quarantine_reason.as_deref())
        .collect();
    for reason in [
        "proof_coordinate_mismatch",
        "row_absent_from_proof",
        "row_hash_mismatch",
        "conflicting_duplicate_timestamp",
    ] {
        assert!(reasons.contains(reason), "missing {reason}: {reasons:?}");
    }
    let legacy = plan
        .mappings
        .iter()
        .filter(|mapping| mapping.source_class == "legacy_unattributed")
        .flat_map(|mapping| mapping.dest_coordinate.clone())
        .count();
    assert!(legacy >= 1, "the preserved legacy row must have a destination");
}

#[test]
fn b33b_s3_mixed_legacy_migration_wal_stale_three_crashes_and_legacy_rollback() {
    // WAL settlement / external change invalidates the approved plan.
    let mixed = mixed_fixture();
    let plan = super::plan(&mixed.root, None).unwrap();
    assert_mixed_plan(&plan);
    let path = mixed.root.join(&mixed.coordinate);
    std::fs::write(&path, [mixed.original.as_slice(), b"\n"].concat()).unwrap();
    let error = apply(&mixed.root, &plan, |_| Ok(())).unwrap_err();
    assert!(
        error.to_string().contains(STALE),
        "expected {STALE}: {error:#}"
    );
    assert_eq!(
        coords::detect_layout(mixed.root.to_str().unwrap()).unwrap(),
        UsStoreLayout::LegacyV0
    );
    std::fs::write(&path, &mixed.original).unwrap();
    apply(&mixed.root, &plan, |_| Ok(())).unwrap();
    verify(&mixed.root, &plan).unwrap();
    rollback(&mixed.root, &plan).unwrap();
    assert_eq!(
        coords::detect_layout(mixed.root.to_str().unwrap()).unwrap(),
        UsStoreLayout::LegacyV0
    );
    assert_eq!(std::fs::read(&path).unwrap(), mixed.original);
    let restored = parse_input(
        mixed.coordinate.clone(),
        LEGACY_V0,
        std::fs::read_to_string(&path).unwrap(),
    )
    .unwrap();
    // The valid rows were never weakened: the good v2 row and legacy rows still
    // verify on their original coordinate after rollback.
    candle_provenance::verify(
        mixed.root.to_str().unwrap(),
        &mixed.coordinate,
        std::slice::from_ref(&restored.rows[0]),
    )
    .unwrap();
    assert!(!crate::us_candle_store::read_range(
        mixed.root.to_str().unwrap(),
        "D",
        "LEGX",
        None,
        None
    )
    .is_empty());

    // Three forced interruptions at backup, promotion and activation.
    for crash in 1..=3u8 {
        let mixed = mixed_fixture();
        let plan = super::plan(&mixed.root, None).unwrap();
        let error = apply(&mixed.root, &plan, |step| {
            if step == crash {
                anyhow::bail!("injected crash at {step}");
            }
            Ok(())
        })
        .unwrap_err();
        assert!(error.to_string().contains("injected crash"), "{error:#}");
        apply(&mixed.root, &plan, |_| Ok(())).unwrap();
        verify(&mixed.root, &plan).unwrap();
        // Completed re-runs are idempotent.
        apply(&mixed.root, &plan, |_| Ok(())).unwrap();
        verify(&mixed.root, &plan).unwrap();
        rollback(&mixed.root, &plan).unwrap();
        assert_eq!(
            coords::detect_layout(mixed.root.to_str().unwrap()).unwrap(),
            UsStoreLayout::LegacyV0
        );
        assert_eq!(std::fs::read(mixed.root.join(&mixed.coordinate)).unwrap(), mixed.original);
        drop(mixed.temp);
    }
    drop(mixed.temp);
}

#[test]
fn b33b_s3_cli_run_plan_apply_verify_rollback_and_tampered_plan_refusal() {
    use crate::us_ticker_identity::by_id_migration::run;

    let mixed = mixed_fixture();
    let _owner = test_owner(&mixed.root);
    let root_s = mixed.root.canonicalize().unwrap();
    let root_s = root_s.to_str().unwrap();
    let plan_path = mixed
        .root
        .join("candle-store/us-identity-plan.json");
    let plan_path_s = plan_path.to_str().unwrap().to_owned();

    run(&[
        "plan".into(),
        root_s.into(),
        plan_path_s.clone(),
    ])
    .unwrap();
    let approved = std::fs::read(&plan_path).unwrap();

    // A tampered plan is refused before any destination write.
    let mut tampered: Plan = serde_json::from_slice(&approved).unwrap();
    tampered.target_generation = "generation-9".into();
    std::fs::write(&plan_path, serde_json::to_vec(&tampered).unwrap()).unwrap();
    assert!(run(&["apply".into(), root_s.into(), plan_path_s.clone()]).is_err());
    assert_eq!(
        coords::detect_layout(root_s).unwrap(),
        UsStoreLayout::LegacyV0
    );

    std::fs::write(&plan_path, &approved).unwrap();
    run(&["apply".into(), root_s.into(), plan_path_s.clone()]).unwrap();
    run(&["verify".into(), root_s.into(), plan_path_s.clone()]).unwrap();
    run(&["rollback".into(), root_s.into(), plan_path_s.clone()]).unwrap();
    assert_eq!(
        coords::detect_layout(root_s).unwrap(),
        UsStoreLayout::LegacyV0
    );
    assert_eq!(
        std::fs::read(mixed.root.join(&mixed.coordinate)).unwrap(),
        mixed.original
    );
    drop(mixed.temp);
}
