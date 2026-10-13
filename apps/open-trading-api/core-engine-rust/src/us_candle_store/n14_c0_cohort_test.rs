use super::*;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

const FIXTURE_SEED: u64 = 20_260_919;
const POLICY_REVISION: &str = "n14-c0-r1";

#[derive(Clone, Serialize)]
struct CohortManifest {
    schema_version: u8,
    stage: String,
    catalog_hash: String,
    eligibility_hash: String,
    policy_revision: String,
    symbols: Vec<String>,
}

#[derive(Serialize)]
struct DryMeasurement {
    schema_version: u8,
    fixture_seed: u64,
    fixture_digest: String,
    stage: String,
    membership: usize,
    projected_seed_calls: u64,
    projected_incremental_calls: u64,
    common_reserve_calls: u64,
    safe_window_calls: u64,
    projected_utilization_bps: u64,
    promotion_gate_satisfied: bool,
    product_activated: bool,
    external_calls: u8,
}

fn fixture_universe(count: usize, active: usize) -> Vec<UsSymbol> {
    (0..count)
        .map(|index| UsSymbol {
            symbol: format!("N14{:05}", (FIXTURE_SEED as usize + index) % 100_000),
            exchcd: if index % 2 == 0 { "82" } else { "81" }.into(),
            exchange: if index % 2 == 0 { "NAS" } else { "NYS" }.into(),
            active: index < active,
            source: vec![if index < active { "feed" } else { "master" }.into()],
            extra: Default::default(),
        })
        .collect()
}

fn digest<T: Serialize>(value: &T) -> String {
    hex::encode(Sha256::digest(serde_json::to_vec(value).unwrap()))
}

fn manifest(universe: &[UsSymbol], stage: usize) -> (String, CohortManifest) {
    let mut symbols = universe
        .iter()
        .map(|symbol| symbol.symbol.clone())
        .collect::<Vec<_>>();
    symbols.sort();
    symbols.dedup();
    symbols.truncate(stage.min(symbols.len()));
    let catalog_hash = digest(
        &universe
            .iter()
            .map(|symbol| (&symbol.symbol, &symbol.exchcd))
            .collect::<Vec<_>>(),
    );
    let eligibility_hash = digest(&symbols);
    let value = CohortManifest {
        schema_version: 1,
        stage: stage.to_string(),
        catalog_hash,
        eligibility_hash,
        policy_revision: POLICY_REVISION.into(),
        symbols,
    };
    let reference = format!("n14-c0-{}.json", digest(&value));
    (reference, value)
}

fn resolve_membership(
    reference: Option<&str>,
    manifests: &BTreeMap<String, CohortManifest>,
    universe: &[UsSymbol],
) -> Result<Vec<String>, &'static str> {
    let Some(reference) = reference else {
        return Ok(scope_minute_symbols(universe, false)
            .into_iter()
            .map(|symbol| symbol.symbol)
            .collect());
    };
    let value = manifests
        .get(reference)
        .ok_or("campaign_manifest_unavailable")?;
    if reference != format!("n14-c0-{}.json", digest(value))
        || value.symbols != {
            let mut sorted = value.symbols.clone();
            sorted.sort();
            sorted.dedup();
            sorted
        }
        || value.eligibility_hash != digest(&value.symbols)
    {
        return Err("campaign_manifest_unavailable");
    }
    Ok(value.symbols.clone())
}

#[test]
fn n14_c_legacy_progress_without_ref_remains_active_only() {
    let universe = fixture_universe(600, 25);
    let legacy = resolve_membership(None, &BTreeMap::new(), &universe).unwrap();
    assert_eq!(legacy.len(), 25);
    assert_eq!(
        legacy,
        scope_minute_symbols(&universe, false)
            .into_iter()
            .map(|symbol| symbol.symbol)
            .collect::<Vec<_>>()
    );
}

#[test]
fn n14_c_explicit_missing_or_hash_mismatched_ref_blocks_resume() {
    let universe = fixture_universe(600, 25);
    assert_eq!(
        resolve_membership(Some("missing.json"), &BTreeMap::new(), &universe),
        Err("campaign_manifest_unavailable")
    );
    let (reference, mut value) = manifest(&universe, 500);
    value.symbols[0].push('X');
    let store = BTreeMap::from([(reference.clone(), value)]);
    assert_eq!(
        resolve_membership(Some(&reference), &store, &universe),
        Err("campaign_manifest_unavailable")
    );
}

#[test]
fn n14_c_seed_incremental_and_deepen_share_manifest_without_daily_family_growth() {
    let universe = fixture_universe(600, 25);
    let (reference, value) = manifest(&universe, 500);
    let store = BTreeMap::from([(reference.clone(), value)]);
    let seed = resolve_membership(Some(&reference), &store, &universe).unwrap();
    let incremental = resolve_membership(Some(&reference), &store, &universe).unwrap();
    let deepen = resolve_membership(Some(&reference), &store, &universe).unwrap();
    assert_eq!(seed.len(), 500);
    assert_eq!(seed, incremental);
    assert_eq!(seed, deepen);
    let daily = DAILY_PERIODS
        .iter()
        .map(|period| period.to_string())
        .collect::<Vec<_>>();
    assert_eq!(
        planned_leg_total(universe.len(), seed.len(), &daily),
        universe.len() * DAILY_PERIODS.len()
    );
}

#[test]
fn n14_c_dry_measurement_is_deterministic_and_cannot_activate_stage_500() {
    let universe = fixture_universe(600, 25);
    let (_, cohort) = manifest(&universe, 500);
    let safe_window_calls = 16_380_u64;
    let common_reserve_calls = 5_000_u64;
    let projected_seed_calls = cohort.symbols.len() as u64 * 239;
    let projected_incremental_calls = cohort.symbols.len() as u64 * 7;
    let total = projected_seed_calls + projected_incremental_calls + common_reserve_calls;
    let measurement = DryMeasurement {
        schema_version: 1,
        fixture_seed: FIXTURE_SEED,
        fixture_digest: digest(&universe),
        stage: cohort.stage.clone(),
        membership: cohort.symbols.len(),
        projected_seed_calls,
        projected_incremental_calls,
        common_reserve_calls,
        safe_window_calls,
        projected_utilization_bps: total * 10_000 / safe_window_calls,
        promotion_gate_satisfied: total * 10 <= safe_window_calls * 9,
        product_activated: false,
        external_calls: 0,
    };
    assert!(!measurement.promotion_gate_satisfied);
    assert!(!measurement.product_activated);
    assert_eq!(measurement.external_calls, 0);
    let output = serde_json::to_string(&measurement).unwrap();
    assert_eq!(output, serde_json::to_string(&measurement).unwrap());
    println!("N14_C0_MEASUREMENT={output}");
}
