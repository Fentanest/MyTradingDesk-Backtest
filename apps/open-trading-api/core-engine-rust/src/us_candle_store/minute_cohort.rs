//! N14-C immutable US minute-candle cohort manifests.
//!
//! A manifest freezes only membership and its selection evidence. Candle
//! coverage remains in the existing WAL/progress ledgers. An explicit
//! reference is fail-closed on absence, corruption, or hash mismatch.
//!
//! P1 (2026-10-22): the operator-only stage promotion/reduction gate (`create`,
//! measurement and approval inputs) had no runtime caller and was removed.
//! C3 (PLAN-v0.3 §3.3): collection targets are the only membership input. A
//! campaign that already holds a reference finishes on it (frozen); new
//! campaigns never set one. No reference no longer means "active symbols".
//!
//! The N14-R2 stage promotion gate (500/2000/6000/all) is retired by P1 and C3.
//! Current capacity and budget are given by `collection_targets`'s
//! `capacity_projection` and `docs/open-trading-api/us-collection-throughput-budget.md`.

use super::UsSymbol;
use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

const SCHEMA_VERSION: u32 = 1;
const MAX_MANIFEST_BYTES: u64 = 2 * 1024 * 1024;
const MAX_SYMBOLS: usize = 20_000;
const REF_PREFIX: &str = "sha256:";

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct MinuteCohortManifest {
    pub schema_version: u32,
    pub stage: String,
    pub catalog_hash: String,
    pub eligibility_hash: String,
    pub policy_revision: String,
    pub symbols: Vec<String>,
}

fn manifest_root(data_root: &str) -> PathBuf {
    Path::new(data_root)
        .join("candle-store")
        .join("us-minute-cohorts")
}

fn valid_digest(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn digest(value: &[u8]) -> String {
    crate::calendar_contract::hash(value)
}

fn eligibility_hash(symbols: &[String]) -> String {
    digest(&serde_json::to_vec(symbols).expect("minute cohort symbols encode"))
}

fn validate(manifest: &MinuteCohortManifest) -> Result<()> {
    if manifest.schema_version != SCHEMA_VERSION {
        bail!("unsupported minute cohort schema")
    }
    if !matches!(manifest.stage.as_str(), "500" | "2000" | "6000" | "all") {
        bail!("invalid minute cohort stage")
    }
    if manifest.policy_revision.trim().is_empty()
        || !valid_digest(&manifest.catalog_hash)
        || !valid_digest(&manifest.eligibility_hash)
    {
        bail!("incomplete minute cohort evidence")
    }
    if manifest.symbols.is_empty() || manifest.symbols.len() > MAX_SYMBOLS {
        bail!("invalid minute cohort cardinality")
    }
    let mut canonical = manifest.symbols.clone();
    canonical.sort();
    canonical.dedup();
    if canonical != manifest.symbols {
        bail!("minute cohort symbols are not sorted and unique")
    }
    if eligibility_hash(&manifest.symbols) != manifest.eligibility_hash {
        bail!("minute cohort eligibility hash mismatch")
    }
    let cap = match manifest.stage.as_str() {
        "500" => Some(500),
        "2000" => Some(2_000),
        "6000" => Some(6_000),
        _ => None,
    };
    if cap.is_some_and(|cap| manifest.symbols.len() > cap) {
        bail!("minute cohort exceeds its stage")
    }
    Ok(())
}

fn reference_digest(reference: &str) -> Result<&str> {
    let Some(value) = reference.strip_prefix(REF_PREFIX) else {
        bail!("invalid minute cohort reference")
    };
    if !valid_digest(value) {
        bail!("invalid minute cohort reference")
    }
    Ok(value)
}

pub(crate) fn load(data_root: &str, reference: &str) -> Result<MinuteCohortManifest> {
    let expected = reference_digest(reference)?;
    let path = manifest_root(data_root).join(format!("{expected}.json"));
    let metadata = std::fs::metadata(&path)
        .with_context(|| format!("minute cohort manifest missing: {}", path.display()))?;
    if metadata.len() > MAX_MANIFEST_BYTES {
        bail!("minute cohort manifest exceeds byte cap")
    }
    let raw = std::fs::read(&path)
        .with_context(|| format!("read minute cohort manifest: {}", path.display()))?;
    if digest(&raw) != expected {
        bail!("minute cohort manifest reference hash mismatch")
    }
    let manifest: MinuteCohortManifest =
        serde_json::from_slice(&raw).context("decode minute cohort manifest")?;
    validate(&manifest)?;
    Ok(manifest)
}

/// Returns manifest members in frozen order. The current catalog contributes
/// transport attributes only; it cannot add, remove, or replace membership.
pub(crate) fn resolve(
    data_root: &str,
    reference: &str,
    catalog: &[UsSymbol],
) -> Result<Vec<UsSymbol>> {
    let manifest = load(data_root, reference)?;
    let by_symbol: BTreeMap<&str, &UsSymbol> = catalog
        .iter()
        .map(|symbol| (symbol.symbol.as_str(), symbol))
        .collect();
    manifest
        .symbols
        .iter()
        .map(|symbol| {
            by_symbol
                .get(symbol.as_str())
                .map(|value| (*value).clone())
                .with_context(|| format!("minute cohort symbol missing from catalog: {symbol}"))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    fn fixture_root(label: &str) -> crate::test_temp::TestTempDir {
        crate::test_temp::TestTempDir::new(&format!("mtd-n14-c-{label}"))
    }

    fn symbol(name: &str, active: bool) -> UsSymbol {
        UsSymbol {
            security_key: None,
            symbol: name.into(),
            exchcd: "82".into(),
            exchange: "NAS".into(),
            active,
            source: vec!["fixture".into()],
            extra: BTreeMap::new(),
        }
    }

    /// Writes a validated immutable manifest the way the removed operator
    /// seam did for a first stage, so the runtime readers can be exercised.
    fn write_manifest(
        data_root: &str,
        stage: &str,
        catalog_hash: &str,
        policy_revision: &str,
        symbols: &[String],
    ) -> String {
        let canonical: Vec<String> = symbols
            .iter()
            .cloned()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        let manifest = MinuteCohortManifest {
            schema_version: SCHEMA_VERSION,
            stage: stage.to_string(),
            catalog_hash: catalog_hash.to_string(),
            eligibility_hash: eligibility_hash(&canonical),
            policy_revision: policy_revision.to_string(),
            symbols: canonical,
        };
        validate(&manifest).unwrap();
        let raw = serde_json::to_vec(&manifest).unwrap();
        let hash = digest(&raw);
        let path = manifest_root(data_root).join(format!("{hash}.json"));
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, &raw).unwrap();
        format!("{REF_PREFIX}{hash}")
    }

    #[test]
    fn n14_c_product_manifest_is_immutable() {
        let root = fixture_root("immutable");
        let catalog = vec![symbol("AAA", true), symbol("BBB", false)];

        let catalog_hash = digest(b"catalog-fixture");
        let reference = write_manifest(
            root.to_str().unwrap(),
            "500",
            &catalog_hash,
            "n14-c-r1",
            &["BBB".into(), "AAA".into()],
        );
        let members = resolve(root.to_str().unwrap(), &reference, &catalog).unwrap();
        assert_eq!(
            members
                .iter()
                .map(|s| s.symbol.as_str())
                .collect::<Vec<_>>(),
            ["AAA", "BBB"]
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn n14_c_product_manifest_missing_or_tampered_ref_blocks() {
        let root_path = fixture_root("blocked");
        let root = root_path.to_str().unwrap();
        let catalog = vec![symbol("AAA", true)];
        assert!(resolve(root, &format!("sha256:{}", "0".repeat(64)), &catalog).is_err());

        let reference = write_manifest(root, "500", &digest(b"catalog"), "n14-c-r1", &["AAA".into()]);
        let hash = reference.strip_prefix(REF_PREFIX).unwrap();
        std::fs::write(manifest_root(root).join(format!("{hash}.json")), b"{}").unwrap();
        assert!(resolve(root, &reference, &catalog).is_err());
        std::fs::remove_dir_all(root_path).unwrap();
    }
}
