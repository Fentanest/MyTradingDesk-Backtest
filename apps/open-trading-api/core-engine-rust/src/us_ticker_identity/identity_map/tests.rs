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
