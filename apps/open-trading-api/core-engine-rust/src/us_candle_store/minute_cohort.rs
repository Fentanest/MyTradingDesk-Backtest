//! N14-C immutable US minute-candle cohort manifests.
//!
//! A manifest freezes only membership and its selection evidence. Candle
//! coverage remains in the existing WAL/progress ledgers. An absent reference
//! is the sole legacy signal and resolves to the active symbols; an explicit
//! reference is fail-closed on absence, corruption, or hash mismatch.
//!
//! P1 (2026-10-22): the operator-only stage promotion/reduction gate (`create`,
//! measurement and approval inputs) had no runtime caller and was removed. The
//! runtime keeps reading and resolving existing manifests; collection targets
//! replace cohort membership in C3.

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

/// Resolve one campaign's reference. Different explicit references are never
/// silently reconciled; stage changes take effect only after both durable
/// campaign states point at the new immutable manifest.
pub(crate) fn campaign_reference<'a>(
    progress: Option<&'a str>,
    update: Option<&'a str>,
) -> Result<Option<&'a str>> {
    match (progress, update) {
        (None, None) => Ok(None),
        (Some(reference), None) | (None, Some(reference)) => Ok(Some(reference)),
        (Some(left), Some(right)) if left == right => Ok(Some(left)),
        (Some(_), Some(_)) => bail!("minute cohort campaign references disagree"),
    }
}

/// Creation alone never activates a cohort. The approved immutable ref must
/// already be pinned in both durable states before a *new minute* campaign begins.
/// A resumed or one-sided legacy state cannot claim product activation.
pub(crate) fn product_activated_for_campaign(
    approved_ref: &str,
    progress_ref: Option<&str>,
    update_ref: Option<&str>,
    resuming: bool,
    minute_legs_started: bool,
) -> bool {
    !resuming
        && minute_legs_started
        && progress_ref == Some(approved_ref)
        && update_ref == Some(approved_ref)
}

/// Returns manifest members in frozen order. The current catalog contributes
/// transport attributes only; it cannot add, remove, or replace membership.
pub(crate) fn resolve(
    data_root: &str,
    reference: Option<&str>,
    catalog: &[UsSymbol],
) -> Result<Vec<UsSymbol>> {
    let Some(reference) = reference else {
        return Ok(catalog
            .iter()
            .filter(|symbol| symbol.active)
            .cloned()
            .collect());
    };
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

    fn fixture_root(label: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!(
            "mtd-n14-c-{label}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&path).unwrap();
        path
    }

    fn symbol(name: &str, active: bool) -> UsSymbol {
        UsSymbol {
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
    fn n14_c_product_manifest_is_immutable_and_legacy_is_active_only() {
        let root = fixture_root("immutable");
        let catalog = vec![symbol("AAA", true), symbol("BBB", false)];
        let legacy = resolve(root.to_str().unwrap(), None, &catalog).unwrap();
        assert_eq!(
            legacy.iter().map(|s| s.symbol.as_str()).collect::<Vec<_>>(),
            ["AAA"]
        );

        let catalog_hash = digest(b"catalog-fixture");
        let reference = write_manifest(
            root.to_str().unwrap(),
            "500",
            &catalog_hash,
            "n14-c-r1",
            &["BBB".into(), "AAA".into()],
        );
        let members = resolve(root.to_str().unwrap(), Some(&reference), &catalog).unwrap();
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
    fn n14_c_product_manifest_missing_tampered_or_disagreed_ref_blocks() {
        let root_path = fixture_root("blocked");
        let root = root_path.to_str().unwrap();
        let catalog = vec![symbol("AAA", true)];
        assert!(resolve(root, Some(&format!("sha256:{}", "0".repeat(64))), &catalog).is_err());
        assert!(campaign_reference(Some("sha256:a"), Some("sha256:b")).is_err());

        let reference = write_manifest(root, "500", &digest(b"catalog"), "n14-c-r1", &["AAA".into()]);
        let hash = reference.strip_prefix(REF_PREFIX).unwrap();
        std::fs::write(manifest_root(root).join(format!("{hash}.json")), b"{}").unwrap();
        assert!(resolve(root, Some(&reference), &catalog).is_err());
        std::fs::remove_dir_all(root_path).unwrap();
    }
}
