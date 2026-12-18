use super::*;
use crate::us_ticker_identity::tests::TempRoot;

#[test]
fn seed_preserves_registry_boundaries_and_missing_or_damaged_map_fails_closed() {
    let root = TempRoot::new();
    let store = IdentityMapStore::new(&root.0);
    assert_eq!(
        store.load().unwrap_err().to_string(),
        "us_identity_map_unavailable"
    );
    let map = store.initialize_from_registry().unwrap();
    assert_eq!(map.revision(), 1);
    assert_eq!(map.records().len(), 112);
    let mut totals = [0; 3];
    for (entry, record) in registry().entries.iter().zip(map.records()) {
        let (index, basis) = match entry.status {
            Status::SameCompanyVerified => (0, ValidityBasis::SameCompanyVerified),
            Status::SameCompanySyntheticRows => {
                assert_eq!(record.symbol, "SCKT");
                assert!(record.valid_from.is_none());
                assert_eq!(record.rules.len(), 2);
                (1, ValidityBasis::RegistryOverride)
            }
            Status::ReuseConfirmed => (2, ValidityBasis::RegistryOverride),
            Status::IdentityUnverified => unreachable!(),
        };
        totals[index] += 1;
        assert_eq!(record.symbol, entry.symbol);
        assert_eq!(record.valid_from, entry.valid_from);
        assert_eq!(record.valid_to, None);
        assert_eq!(record.quarantine_from, entry.quarantine_from);
        assert_eq!(record.quarantine_to, entry.quarantine_to);
        assert_eq!(record.rules, entry.rules);
        assert_eq!(record.registry_status(), Some(&entry.status));
        assert_eq!(record.evidence_urls, entry.evidence_urls);
        assert_eq!(record.validity_basis, basis);
        assert_eq!(record.grade, AttributionGrade::FinalProven);
        assert_eq!(record.conflict_state, ConflictState::None);
        assert!(record.first_observed_at.is_none());
    }
    assert_eq!(totals, [13, 1, 98]);
    assert_eq!(store.load().unwrap().records().len(), 112);
    fs::write(&store.path, b"{").unwrap();
    assert_eq!(
        store.initialize_from_registry().unwrap_err().to_string(),
        "us_identity_map_unavailable"
    );
    assert_eq!(fs::read(&store.path).unwrap(), b"{");
}

#[test]
fn colliding_registrations_are_serialized_and_never_replace_a_key() {
    let root = TempRoot::new();
    let store = IdentityMapStore::new(&root.0);
    store.initialize_from_registry().unwrap();
    std::thread::scope(|scope| {
        let register = || {
            let record = IdentityRecord::new("BTTEST", "NAS", None, None, None, 1).unwrap();
            store.register(record)
        };
        let first = scope.spawn(register);
        let second = scope.spawn(register);
        let outcomes = [first.join().unwrap(), second.join().unwrap()];
        assert_eq!(outcomes.iter().filter(|result| result.is_ok()).count(), 1);
        let error = outcomes.into_iter().find_map(Result::err).unwrap();
        assert_eq!(error.to_string(), "duplicate US security key");
    });
    assert_eq!(store.load().unwrap().revision(), 2);
}

#[test]
fn observations_and_evidence_backed_aliases_keep_the_issued_key() {
    let root = TempRoot::new();
    let store = IdentityMapStore::new(&root.0);
    store.initialize_from_registry().unwrap();
    let record = IdentityRecord::new("BTTEST", "NAS", None, None, None, 1).unwrap();
    let key = record.security_key().clone();
    store.register(record).unwrap();
    store
        .update(&key, |record| {
            record.cik = Some("0001432353".into());
            record.series_id = Some("S000061717".into());
            record.observed_exchange = Some("NYS".into());
            record.first_observed_at = Some(Utc::now());
            record.validity_basis = ValidityBasis::SecListedUncontested;
            Ok(())
        })
        .unwrap();
    store
        .update(&key, |record| {
            record.class_id = Some("C000201123".into());
            record.last_observed_at = Some(Utc::now());
            Ok(())
        })
        .unwrap();
    assert!(store
        .update(&key, |record| {
            record.security_key = UsSecurityKey::issue(
                "BTTEST",
                "NYS",
                record.cik.as_deref(),
                record.series_id.as_deref(),
                record.class_id.as_deref(),
                1,
            )?;
            Ok(())
        })
        .is_err());
    assert!(store
        .update(&key, |record| {
            record.valid_from = record.first_observed_at.map(|date| date.date_naive());
            Ok(())
        })
        .is_err());
    let mut alias = ProvenAlias {
        symbol: "BTNEW".into(),
        exchange: "NYS".into(),
        valid_from: NaiveDate::from_ymd_opt(2026, 1, 1),
        valid_to: None,
        evidence: AliasEvidence::RegistryOverride {
            reference: String::new(),
        },
    };
    assert!(store.merge_alias(&key, alias.clone()).is_err());
    alias.evidence = AliasEvidence::SecFilingProven {
        form: FilingForm::EightK,
        url: "https://example.invalid/mock-filing".into(),
    };
    store.merge_alias(&key, alias.clone()).unwrap();
    let map = store.load().unwrap();
    assert_eq!(map.revision(), 5);
    let record = map.records().last().unwrap();
    assert_eq!(record.security_key(), &key);
    assert_eq!(record.aliases(), &[alias]);
    assert_eq!((record.valid_from, record.valid_to), (None, None));
    assert_eq!(record.grade, AttributionGrade::ProvisionalUnverified);
}

#[test]
fn bt155_stage2_b2_blocks_cross_exchange_symbol_claims_and_keeps_resolution_unambiguous() {
    let root = TempRoot::new();
    let store = IdentityMapStore::new(&root.0);
    store.initialize_from_registry().unwrap();
    store
        .register(
            IdentityRecord::new("ZZXYZ", "NAS", Some("0009500001"), None, None, 1).unwrap(),
        )
        .unwrap();
    // An existing alias claim on another exchange must also block reuse.
    store
        .register(
            IdentityRecord::new("ZZBAS", "NAS", Some("0009500002"), None, None, 1).unwrap(),
        )
        .unwrap();
    let base_key = store
        .load()
        .unwrap()
        .records()
        .iter()
        .find(|record| record.symbol == "ZZBAS")
        .unwrap()
        .security_key()
        .clone();
    store
        .merge_alias(
            &base_key,
            ProvenAlias {
                symbol: "ZZALI".into(),
                exchange: "NYS".into(),
                valid_from: Some(NaiveDate::from_ymd_opt(2010, 1, 1).unwrap()),
                valid_to: None,
                evidence: AliasEvidence::SecFilingProven {
                    form: FilingForm::EightK,
                    url: "https://example.invalid/alias".into(),
                },
            },
        )
        .unwrap();
    let before = store.load().unwrap();
    let valid_to = NaiveDate::from_ymd_opt(2015, 6, 20).unwrap();
    let summary = store
        .apply_sec_filings_and_historical(
            &[],
            &[
                HistoricalDelistingEvidence {
                    cik: "0009500011".into(),
                    symbol: "ZZXYZ".into(),
                    exchange: "NYS".into(),
                    valid_to,
                    form: FilingForm::TwentyFiveNse,
                    evidence_url: "https://example.invalid/zzxyz-25.xml".into(),
                },
                HistoricalDelistingEvidence {
                    cik: "0009500012".into(),
                    symbol: "ZZALI".into(),
                    exchange: "NAS".into(),
                    valid_to,
                    form: FilingForm::TwentyFive,
                    evidence_url: "https://example.invalid/zzali-25.xml".into(),
                },
            ],
        )
        .unwrap();
    assert_eq!(summary.historical_added, 0);
    assert_eq!(summary.historical_skipped_overlap, 2);
    assert_eq!(summary.revision, before.revision());
    assert!(!summary.changed);
    let after = store.load().unwrap();
    let claims: Vec<_> = after
        .records()
        .iter()
        .filter(|record| record.symbol == "ZZXYZ")
        .collect();
    assert_eq!(claims.len(), 1);
    assert_eq!(claims[0].exchange, "NAS");
    assert_eq!(claims[0].valid_from, None);
    assert_eq!(claims[0].valid_to, None);
    assert_eq!(claims[0].cik.as_deref(), Some("0009500001"));
    assert!(!after
        .records()
        .iter()
        .any(|record| record.symbol == "ZZALI"));

    // Exchange-hint-less resolution of the surviving current record must not
    // hit `same_symbol_exchange_ambiguous`.
    let resolved = crate::us_ticker_identity::coords::resolve_in_map(
        &after,
        "ZZXYZ",
        None,
        NaiveDate::from_ymd_opt(2010, 1, 1).unwrap(),
        NaiveDate::from_ymd_opt(2015, 6, 30).unwrap(),
    )
    .unwrap();
    assert_eq!(resolved.record.exchange, "NAS");
    assert_eq!(resolved.record.symbol, "ZZXYZ");
    assert_eq!(resolved.record.valid_to, None);
}

#[test]
fn bt155_stage2_b2_same_batch_duplicate_historical_symbol_registers_only_first() {
    let root = TempRoot::new();
    let store = IdentityMapStore::new(&root.0);
    store.initialize_from_registry().unwrap();
    let first_to = NaiveDate::from_ymd_opt(2014, 5, 11).unwrap();
    let second_to = NaiveDate::from_ymd_opt(2016, 5, 11).unwrap();
    let summary = store
        .apply_sec_filings_and_historical(
            &[],
            &[
                HistoricalDelistingEvidence {
                    cik: "0009600001".into(),
                    symbol: "ZZDUP".into(),
                    exchange: "NAS".into(),
                    valid_to: first_to,
                    form: FilingForm::TwentyFiveNse,
                    evidence_url: "https://example.invalid/first-25.xml".into(),
                },
                HistoricalDelistingEvidence {
                    cik: "0009600002".into(),
                    symbol: "ZZDUP".into(),
                    exchange: "NYS".into(),
                    valid_to: second_to,
                    form: FilingForm::TwentyFiveNse,
                    evidence_url: "https://example.invalid/second-25.xml".into(),
                },
            ],
        )
        .unwrap();
    assert_eq!(summary.historical_added, 1);
    assert_eq!(summary.historical_skipped_overlap, 1);
    let map = store.load().unwrap();
    map.validate().unwrap();
    let rows: Vec<_> = map
        .records()
        .iter()
        .filter(|record| record.symbol == "ZZDUP")
        .collect();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].cik.as_deref(), Some("0009600001"));
    assert_eq!(rows[0].exchange, "NAS");
    assert_eq!(rows[0].valid_from, None);
    assert_eq!(rows[0].valid_to, Some(first_to));
    assert_eq!(rows[0].valid_to_basis, Some(ValidToBasis::Form25Rule10d));
    assert_eq!(rows[0].validity_basis, ValidityBasis::SecFilingProven);
    assert_eq!(rows[0].grade, AttributionGrade::FinalProven);
}

#[test]
#[ignore = "manual scale benchmark; run with --ignored --nocapture"]
fn identity_map_historical_scale_and_startup_benchmark() {
    use std::time::Instant;
    const BASELINE: usize = 13_500;
    for extra in [0usize, 5_000, 15_000, 30_000] {
        let root = TempRoot::new();
        fs::create_dir_all(&root.0).unwrap();
        let store = IdentityMapStore::new(&root.0);
        let mut records = Vec::with_capacity(BASELINE);
        for i in 0..BASELINE {
            let symbol = format!("C{i:05}");
            let cik = format!("{:010}", 10_000_000 + i as u64);
            records.push(
                IdentityRecord::new(&symbol, "NAS", Some(&cik), None, None, 1).unwrap(),
            );
        }
        let map = IdentityMap {
            schema_version: 1,
            revision: 1,
            registry_revision: "bench-registry".into(),
            records,
        };
        let started = Instant::now();
        store.publish(&map).unwrap();
        let baseline_publish_ms = started.elapsed().as_secs_f64() * 1000.0;

        let historical: Vec<HistoricalDelistingEvidence> = (0..extra)
            .map(|j| {
                let symbol = format!("H{j:05}");
                let cik = format!("{:010}", 20_000_000 + j as u64);
                HistoricalDelistingEvidence {
                    cik,
                    symbol,
                    exchange: "NAS".into(),
                    valid_to: NaiveDate::from_ymd_opt(2020, 1, 11).unwrap(),
                    form: FilingForm::TwentyFiveNse,
                    evidence_url: format!("https://example.invalid/bench-{j}.xml"),
                }
            })
            .collect();
        let started = Instant::now();
        let summary = store
            .apply_sec_filings_and_historical(&[], &historical)
            .unwrap();
        let apply_ms = started.elapsed().as_secs_f64() * 1000.0;
        assert_eq!(summary.historical_added, extra);

        let size_bytes = fs::metadata(&store.path).unwrap().len();
        let size_mb = size_bytes as f64 / (1024.0 * 1024.0);
        if let Ok(mut cache) = MAP_CACHE.lock() {
            cache.clear();
        }
        let started = Instant::now();
        let loaded = store.load().unwrap();
        let cold_load_ms = started.elapsed().as_secs_f64() * 1000.0;
        assert_eq!(loaded.records().len(), BASELINE + extra);
        drop(loaded);

        let started = Instant::now();
        let iterations = 1_000u32;
        for _ in 0..iterations {
            let shared = store.load_shared().unwrap();
            std::hint::black_box(shared.revision());
        }
        let cache_hit_us = started.elapsed().as_secs_f64() * 1_000_000.0 / iterations as f64;
        let started = Instant::now();
        let cloned = store.load().unwrap();
        let cached_load_clone_ms = started.elapsed().as_secs_f64() * 1000.0;
        assert_eq!(cloned.records().len(), BASELINE + extra);
        drop(cloned);
        if let Ok(mut cache) = MAP_CACHE.lock() {
            cache.clear();
        }
        println!(
            "BT155_SCALE baseline={BASELINE} added={extra} total={} json_bytes={size_bytes} json_mb={size_mb:.3} apply_publish_ms={apply_ms:.2} baseline_publish_ms={baseline_publish_ms:.2} cold_load_validate_ms={cold_load_ms:.2} cache_hit_us={cache_hit_us:.2} cached_load_clone_ms={cached_load_clone_ms:.2}",
            BASELINE + extra
        );
    }
}

#[test]
fn bt155_r5_alias_only_prior_claim_uses_alias_valid_to_for_prior_floor() {
    use crate::us_ticker_identity::tests::TempRoot;

    let root = TempRoot::new();
    let data_root = root.0.to_str().unwrap();
    crate::us_ticker_identity::coords::initialize_by_id_layout(data_root, "generation-1").unwrap();
    let store = IdentityMapStore::new(&crate::us_ticker_identity::coords::identity_dir(data_root));
    let mut prior = IdentityRecord::new(
        "OLD",
        "NAS",
        Some("0005000041"),
        None,
        None,
        1,
    )
    .unwrap();
    prior.valid_from = None;
    prior.valid_to = Some(NaiveDate::from_ymd_opt(2024, 1, 10).unwrap());
    prior.valid_to_basis = Some(ValidToBasis::Form25Rule10d);
    prior.validity_basis = ValidityBasis::SecFilingProven;
    prior.grade = AttributionGrade::FinalProven;
    prior.evidence_urls = vec!["https://example.test/form25".into()];
    let prior_key = prior.security_key().clone();
    store.register(prior).unwrap();
    store
        .merge_alias(
            &prior_key,
            ProvenAlias {
                symbol: "XREU".into(),
                exchange: "NAS".into(),
                valid_from: Some(NaiveDate::from_ymd_opt(2010, 1, 1).unwrap()),
                valid_to: Some(NaiveDate::from_ymd_opt(2010, 12, 31).unwrap()),
                evidence: AliasEvidence::SecFilingProven {
                    form: FilingForm::EightK,
                    url: "https://example.test/8-K".into(),
                },
            },
        )
        .unwrap();
    let observed: DateTime<Utc> = "2025-12-01T15:00:00Z".parse().unwrap();
    store
        .reconcile_sec(
            &[SecObservation {
                symbol: "XREU".into(),
                exchange: "NAS".into(),
                cik: "0005000042".into(),
                series_id: None,
                class_id: None,
                exchange_from_sec: true,
            }],
            observed,
        )
        .unwrap();
    let map = store.load().unwrap();
    let successor = map
        .records()
        .iter()
        .find(|record| record.cik.as_deref() == Some("0005000042"))
        .unwrap();
    assert_eq!(successor.conflict_state, ConflictState::None);
    assert_eq!(
        successor.prior_delisted_through,
        Some(NaiveDate::from_ymd_opt(2010, 12, 31).unwrap()),
        "alias-only claim must use the alias valid_to, not the primary 2024 delisting"
    );
    assert_eq!(
        successor.effective_lower_bound(),
        Some(NaiveDate::from_ymd_opt(2011, 1, 1).unwrap())
    );
}

#[test]
fn bt125_reconcile_retires_same_cik_phantom_and_skips_manifest_only_observation() {
    let root = TempRoot::new();
    let data_root = root.0.to_str().unwrap();
    crate::us_ticker_identity::coords::initialize_by_id_layout(data_root, "generation-1").unwrap();
    let store = IdentityMapStore::new(&crate::us_ticker_identity::coords::identity_dir(data_root));

    let mut closed = IdentityRecord::new(
        "AMZE",
        "NAS",
        Some("0001880343"),
        None,
        None,
        1,
    )
    .unwrap();
    closed.valid_from = None;
    closed.valid_to = Some(NaiveDate::from_ymd_opt(2025, 6, 10).unwrap());
    closed.valid_to_basis = Some(ValidToBasis::Form25Rule10d);
    closed.validity_basis = ValidityBasis::SecFilingProven;
    closed.grade = AttributionGrade::FinalProven;
    closed.conflict_state = ConflictState::OverlappingAliasConflict;
    closed.evidence_urls = vec!["https://example.test/amze-form25".into()];
    let closed_key = closed.security_key().clone();

    let phantom = {
        let mut record = IdentityRecord::new(
            "AMZE",
            "NAS",
            Some("0001880343"),
            None,
            None,
            2,
        )
        .unwrap();
        record.conflict_state = ConflictState::OverlappingAliasConflict;
        record
    };
    let phantom_key = phantom.security_key().clone();

    let mut map = store.load().unwrap();
    map.push_record(closed);
    map.push_record(phantom);
    map.bump_revision().unwrap();
    store.publish(&map).unwrap();

    let observed: DateTime<Utc> = "2025-12-01T15:00:00Z".parse().unwrap();
    let manifest_only = [SecObservation {
        symbol: "AMZE".into(),
        exchange: "NAS".into(),
        cik: "0001880343".into(),
        series_id: None,
        class_id: None,
        exchange_from_sec: false,
    }];
    let mut retirable = HashSet::new();
    retirable.insert(phantom_key.clone());
    let summary = store
        .reconcile_sec_with_retirements(&manifest_only, observed, &HashSet::new(), &retirable)
        .unwrap()
        .summary;
    assert_eq!(summary.retired_same_cik_phantom_conflicts, 1);
    assert_eq!(summary.conflicts_resolved, 1);
    assert_eq!(summary.added, 0);
    assert_eq!(summary.conflicted, 0);
    assert!(summary.changed);

    let after = store.load().unwrap();
    let amze: Vec<_> = after
        .records()
        .iter()
        .filter(|record| record.symbol == "AMZE")
        .collect();
    assert_eq!(amze.len(), 1);
    assert_eq!(amze[0].security_key(), &closed_key);
    assert_eq!(amze[0].conflict_state, ConflictState::None);
    assert_eq!(amze[0].grade, AttributionGrade::FinalProven);
    assert!(after.record(&phantom_key).is_none());

    // Explicit SEC national-exchange confirmation for the same CIK is never
    // silently ignored: it spawns the successor and flags the overlap again.
    let sec_confirmed = [SecObservation {
        symbol: "AMZE".into(),
        exchange: "NAS".into(),
        cik: "0001880343".into(),
        series_id: None,
        class_id: None,
        exchange_from_sec: true,
    }];
    let outcome = store.reconcile_sec(&sec_confirmed, observed).unwrap();
    assert_eq!(outcome.summary.added, 1);
    assert_eq!(outcome.summary.conflicted, 2);
    let after = store.load().unwrap();
    let amze: Vec<_> = after
        .records()
        .iter()
        .filter(|record| record.symbol == "AMZE")
        .collect();
    assert_eq!(amze.len(), 2);
    assert!(amze
        .iter()
        .all(|record| record.conflict_state == ConflictState::OverlappingAliasConflict));
}
