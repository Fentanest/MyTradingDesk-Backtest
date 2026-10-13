//! N14-C immutable US minute-candle cohort manifests.
//!
//! A manifest freezes only membership and its selection evidence. Candle
//! coverage remains in the existing WAL/progress ledgers. An absent reference
//! is the sole legacy signal and resolves to the active symbols; an explicit
//! reference is fail-closed on absence, corruption, or hash mismatch.

use super::UsSymbol;
use anyhow::{bail, Context, Result};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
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

/// Operator-supplied measurement for one frozen, currently approved stage.
/// p95/p99 limits have no numeric policy in N1 F-2a, so the measurement
/// artifact must carry its explicit pass decision as well as the observations.
/// Costs include daily minute maintenance, D, existing interactive/other
/// reserve, D carryover, and candidate seed/deepen in the same safe window.
#[derive(Clone, Debug)]
#[allow(dead_code)] // Operator-only seam: runtime workers must not call create.
pub(crate) struct PromotionGateInput {
    pub measured_manifest_ref: String,
    pub measured_at_utc: DateTime<Utc>,
    pub expires_at_utc: DateTime<Utc>,
    pub p95_pages_per_day: u64,
    pub p99_pages_per_day: u64,
    pub p95_p99_gate_satisfied: bool,
    pub five_hour_window_seconds: u64,
    pub projected_g3203_calls: u64,
    pub five_hour_g3203_capacity_calls: u64,
    pub projected_total_cost: u64,
    pub safe_window_cost: u64,
    pub common_reserve_satisfied: bool,
    pub d_carryover_reserve_protected: bool,
}

/// An operator's explicit approval to reduce the next campaign's membership.
/// Binding it to the current immutable ref prevents reuse after a stage change.
#[derive(Clone, Debug)]
#[allow(dead_code)] // Operator-only seam, like PromotionGateInput.
pub(crate) struct StageReductionApproval {
    pub current_manifest_ref: String,
    pub reason: String,
}

#[derive(Clone, Copy)]
#[allow(dead_code)] // Operator-only seam.
pub(crate) enum StageChangeEvidence<'a> {
    Promotion(&'a PromotionGateInput),
    Reduction(&'a StageReductionApproval),
}

fn stage_rank(stage: &str) -> Option<u8> {
    match stage {
        "500" => Some(0),
        "2000" => Some(1),
        "6000" => Some(2),
        "all" => Some(3),
        _ => None,
    }
}

#[allow(dead_code)] // Used only when the operator creates a later stage.
fn preceding_stage(stage: &str) -> Option<&'static str> {
    match stage {
        "2000" => Some("500"),
        "6000" => Some("2000"),
        "all" => Some("6000"),
        _ => None,
    }
}

#[allow(dead_code)] // Used only when the operator creates a later stage.
fn check_promotion(
    data_root: &str,
    stage: &str,
    symbols: &[String],
    current_manifest_ref: Option<&str>,
    gate: Option<&PromotionGateInput>,
    now_utc: DateTime<Utc>,
) -> Result<()> {
    let Some(previous_stage) = preceding_stage(stage) else {
        if stage == "500" {
            return Ok(());
        }
        bail!("invalid minute cohort promotion stage")
    };
    let gate = gate.context("minute cohort promotion denied: measurement missing")?;
    if current_manifest_ref != Some(gate.measured_manifest_ref.as_str()) {
        bail!("minute cohort promotion denied: measurement membership differs from current stage")
    }
    if gate.measured_at_utc > now_utc || gate.expires_at_utc <= now_utc {
        bail!("minute cohort promotion denied: measurement expired or future-dated")
    }
    let previous = load(data_root, &gate.measured_manifest_ref)
        .context("minute cohort promotion denied: measured membership unavailable")?;
    if previous.stage != previous_stage {
        bail!("minute cohort promotion denied: measured stage is not the preceding stage")
    }
    if !previous
        .symbols
        .iter()
        .all(|symbol| symbols.binary_search(symbol).is_ok())
    {
        bail!("minute cohort promotion denied: candidate drops measured members")
    }
    if gate.p95_pages_per_day == 0
        || gate.p99_pages_per_day < gate.p95_pages_per_day
        || !gate.p95_p99_gate_satisfied
    {
        bail!("minute cohort promotion denied: p95/p99 measurement gate unmet")
    }
    if gate.five_hour_window_seconds != 18_000
        || gate.five_hour_g3203_capacity_calls == 0
        || (gate.projected_g3203_calls as u128) * 10
            > (gate.five_hour_g3203_capacity_calls as u128) * 9
    {
        bail!("minute cohort promotion denied: five-hour 90% gate unmet")
    }
    if gate.safe_window_cost == 0
        || (gate.projected_total_cost as u128) * 10 > (gate.safe_window_cost as u128) * 9
        || !gate.common_reserve_satisfied
        || !gate.d_carryover_reserve_protected
    {
        bail!("minute cohort promotion denied: common reserve unmet")
    }
    Ok(())
}

#[allow(dead_code)] // Operator-only seam.
fn check_reduction(
    current: &MinuteCohortManifest,
    current_ref: &str,
    symbols: &[String],
    approval: Option<&StageReductionApproval>,
) -> Result<()> {
    let approval = approval.context("minute cohort reduction denied: approval missing")?;
    if approval.current_manifest_ref != current_ref || approval.reason.trim().is_empty() {
        bail!("minute cohort reduction denied: approval does not match current membership or lacks a reason")
    }
    if !symbols
        .iter()
        .all(|symbol| current.symbols.binary_search(symbol).is_ok())
    {
        bail!("minute cohort reduction denied: candidate adds members")
    }
    Ok(())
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

/// Explicit tooling seam used by controlled promotion jobs. Runtime workers do
/// not call it and therefore cannot auto-promote a stage from live catalog data.
#[allow(dead_code)] // Explicit operator-only seam, absent from runtime workers.
pub(crate) fn create(
    data_root: &str,
    stage: &str,
    catalog_hash: &str,
    policy_revision: &str,
    symbols: &[String],
    current_manifest_ref: Option<&str>,
    evidence: Option<StageChangeEvidence<'_>>,
) -> Result<String> {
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
    validate(&manifest)?;
    // A persisted manifest is only an approved candidate. Product activation
    // requires an operator to pin its reference in BOTH durable campaign
    // states for a subsequent campaign; creation never changes either state.
    let transition = (|| {
        let current = current_manifest_ref
            .map(|reference| load(data_root, reference))
            .transpose()
            .context("minute cohort promotion denied: measured membership unavailable")?;
        match current.as_ref() {
            Some(previous) if stage_rank(stage) < stage_rank(&previous.stage) => check_reduction(
                previous,
                current_manifest_ref.expect("loaded current ref"),
                &manifest.symbols,
                match evidence {
                    Some(StageChangeEvidence::Reduction(approval)) => Some(approval),
                    _ => None,
                },
            ),
            _ => check_promotion(
                data_root,
                stage,
                &manifest.symbols,
                current_manifest_ref,
                match evidence {
                    Some(StageChangeEvidence::Promotion(gate)) => Some(gate),
                    _ => None,
                },
                Utc::now(),
            ),
        }
    })();
    if let Err(error) = transition {
        tracing::warn!(reason = %error, "minute cohort stage change rejected");
        return Err(error);
    }
    let raw = serde_json::to_vec(&manifest).context("encode minute cohort manifest")?;
    let hash = digest(&raw);
    let path = manifest_root(data_root).join(format!("{hash}.json"));
    if path.exists() {
        let existing = std::fs::read(&path)
            .with_context(|| format!("read existing minute cohort: {}", path.display()))?;
        if existing != raw {
            bail!("immutable minute cohort collision")
        }
    } else {
        crate::backfill_util::write_atomic(
            &path,
            std::str::from_utf8(&raw).expect("manifest JSON is UTF-8"),
        )?;
    }
    Ok(format!("{REF_PREFIX}{hash}"))
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let reference = create(
            root.to_str().unwrap(),
            "500",
            &catalog_hash,
            "n14-c-r1",
            &["BBB".into(), "AAA".into()],
            None,
            None,
        )
        .unwrap();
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

        let reference = create(
            root,
            "500",
            &digest(b"catalog"),
            "n14-c-r1",
            &["AAA".into()],
            None,
            None,
        )
        .unwrap();
        let hash = reference.strip_prefix(REF_PREFIX).unwrap();
        std::fs::write(manifest_root(root).join(format!("{hash}.json")), b"{}").unwrap();
        assert!(resolve(root, Some(&reference), &catalog).is_err());
        std::fs::remove_dir_all(root_path).unwrap();
    }

    fn gate(reference: &str, now: DateTime<Utc>) -> PromotionGateInput {
        PromotionGateInput {
            measured_manifest_ref: reference.into(),
            measured_at_utc: now - chrono::Duration::hours(1),
            expires_at_utc: now + chrono::Duration::hours(1),
            p95_pages_per_day: 2,
            p99_pages_per_day: 3,
            p95_p99_gate_satisfied: true,
            five_hour_window_seconds: 18_000,
            projected_g3203_calls: 8,
            five_hour_g3203_capacity_calls: 10,
            projected_total_cost: 8,
            safe_window_cost: 10,
            common_reserve_satisfied: true,
            d_carryover_reserve_protected: true,
        }
    }

    #[test]
    fn n14_r2_promotion_requires_frozen_measurement_and_both_budget_gates() {
        let root_path = fixture_root("promotion");
        let root = root_path.to_str().unwrap();
        let now = Utc::now();
        let catalog_hash = digest(b"catalog");
        let current = create(
            root,
            "500",
            &catalog_hash,
            "n14-c-r1",
            &["AAA".into()],
            None,
            None,
        )
        .unwrap();
        let candidate = ["AAA".into(), "BBB".into()];
        let attempt = |evidence: Option<&PromotionGateInput>, current_ref: Option<&str>| {
            create(
                root,
                "2000",
                &catalog_hash,
                "n14-c-r1",
                &candidate,
                current_ref,
                evidence.map(StageChangeEvidence::Promotion),
            )
        };
        assert!(attempt(None, Some(&current))
            .unwrap_err()
            .to_string()
            .contains("measurement missing"));
        let valid = gate(&current, now);
        assert!(attempt(Some(&valid), None)
            .unwrap_err()
            .to_string()
            .contains("membership differs"));
        let mut expired = valid.clone();
        expired.expires_at_utc = now;
        assert!(attempt(Some(&expired), Some(&current))
            .unwrap_err()
            .to_string()
            .contains("expired"));
        let mut future = valid.clone();
        future.measured_at_utc = now + chrono::Duration::hours(1);
        assert!(attempt(Some(&future), Some(&current))
            .unwrap_err()
            .to_string()
            .contains("future-dated"));
        let mut missing_ref = valid.clone();
        missing_ref.measured_manifest_ref = format!("sha256:{}", "0".repeat(64));
        assert!(
            attempt(Some(&missing_ref), Some(&missing_ref.measured_manifest_ref))
                .unwrap_err()
                .to_string()
                .contains("measured membership unavailable")
        );
        let mut p95 = valid.clone();
        p95.p95_p99_gate_satisfied = false;
        assert!(attempt(Some(&p95), Some(&current))
            .unwrap_err()
            .to_string()
            .contains("p95/p99"));
        let mut p99 = valid.clone();
        p99.p99_pages_per_day = 1;
        assert!(attempt(Some(&p99), Some(&current))
            .unwrap_err()
            .to_string()
            .contains("p95/p99"));
        let mut five_hour = valid.clone();
        five_hour.projected_g3203_calls = 10;
        assert!(attempt(Some(&five_hour), Some(&current))
            .unwrap_err()
            .to_string()
            .contains("five-hour"));
        let mut wrong_window = valid.clone();
        wrong_window.five_hour_window_seconds = 3_600;
        assert!(attempt(Some(&wrong_window), Some(&current))
            .unwrap_err()
            .to_string()
            .contains("five-hour"));
        let mut reserve = valid.clone();
        reserve.projected_total_cost = 10;
        assert!(attempt(Some(&reserve), Some(&current))
            .unwrap_err()
            .to_string()
            .contains("common reserve"));
        let mut reserve_decision = valid.clone();
        reserve_decision.common_reserve_satisfied = false;
        assert!(attempt(Some(&reserve_decision), Some(&current))
            .unwrap_err()
            .to_string()
            .contains("common reserve"));
        let mut carryover = valid.clone();
        carryover.d_carryover_reserve_protected = false;
        assert!(attempt(Some(&carryover), Some(&current))
            .unwrap_err()
            .to_string()
            .contains("common reserve"));
        let next = attempt(Some(&valid), Some(&current)).unwrap();
        assert_eq!(load(root, &next).unwrap().stage, "2000");
        let skipped = create(
            root,
            "6000",
            &catalog_hash,
            "n14-c-r1",
            &candidate,
            Some(&current),
            Some(StageChangeEvidence::Promotion(&valid)),
        );
        assert!(skipped.unwrap_err().to_string().contains("preceding stage"));
        let stage_6000 = create(
            root,
            "6000",
            &catalog_hash,
            "n14-c-r1",
            &candidate,
            Some(&next),
            Some(StageChangeEvidence::Promotion(&gate(&next, now))),
        )
        .unwrap();
        let stage_all = create(
            root,
            "all",
            &catalog_hash,
            "n14-c-r1",
            &candidate,
            Some(&stage_6000),
            Some(StageChangeEvidence::Promotion(&gate(&stage_6000, now))),
        )
        .unwrap();
        assert_eq!(load(root, &stage_all).unwrap().stage, "all");
        assert!(!product_activated_for_campaign(
            &next, None, None, false, true
        ));
        assert!(!product_activated_for_campaign(
            &next,
            Some(&next),
            None,
            false,
            true
        ));
        assert!(!product_activated_for_campaign(
            &next,
            Some(&next),
            Some(&next),
            true,
            true
        ));
        assert!(!product_activated_for_campaign(
            &next,
            Some(&next),
            Some(&next),
            false,
            false
        ));
        assert!(product_activated_for_campaign(
            &next,
            Some(&next),
            Some(&next),
            false,
            true
        ));
        std::fs::remove_dir_all(root_path).unwrap();
    }

    #[test]
    fn n14_r2_approved_reduction_creates_new_manifest_without_erasing_history() {
        let root_path = fixture_root("reduction");
        let root = root_path.to_str().unwrap();
        let catalog_hash = digest(b"catalog");
        let now = Utc::now();
        let initial = create(
            root,
            "500",
            &catalog_hash,
            "n14-c-r1",
            &["AAA".into()],
            None,
            None,
        )
        .unwrap();
        let promote = |stage: &str, members: &[&str], current: &str| {
            create(
                root,
                stage,
                &catalog_hash,
                "n14-c-r1",
                &members
                    .iter()
                    .map(|member| (*member).into())
                    .collect::<Vec<_>>(),
                Some(current),
                Some(StageChangeEvidence::Promotion(&gate(current, now))),
            )
            .unwrap()
        };
        let lower_ref = promote("2000", &["AAA", "BBB"], &initial);
        let stage_6000 = promote("6000", &["AAA", "BBB", "CCC"], &lower_ref);
        let stage_all = promote("all", &["AAA", "BBB", "CCC", "DDD"], &stage_6000);

        // These are the actual durable state, completion-ledger and candle paths.
        // Manifest creation must leave all of them byte-for-byte untouched.
        let preserved = [
            super::super::progress_path(root),
            super::super::update_state_path(root),
            super::super::completion_snapshot_path(root),
            super::super::completion_journal_path(root),
            super::super::csv_path(root, "1", "DDD"),
        ];
        for (index, path) in preserved.iter().enumerate() {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, format!("preserved-{index}")).unwrap();
        }
        let reduce = |stage: &str,
                      members: &[&str],
                      current: &str,
                      approval: Option<&StageReductionApproval>| {
            create(
                root,
                stage,
                &catalog_hash,
                "n14-c-r1",
                &members
                    .iter()
                    .map(|member| (*member).into())
                    .collect::<Vec<_>>(),
                Some(current),
                approval.map(StageChangeEvidence::Reduction),
            )
        };
        assert!(reduce("6000", &["AAA", "CCC"], &stage_all, None)
            .unwrap_err()
            .to_string()
            .contains("approval missing"));
        let wrong_ref = StageReductionApproval {
            current_manifest_ref: stage_6000.clone(),
            reason: "operator approved smaller next campaign".into(),
        };
        assert!(
            reduce("6000", &["AAA", "CCC"], &stage_all, Some(&wrong_ref))
                .unwrap_err()
                .to_string()
                .contains("does not match")
        );
        let empty_reason = StageReductionApproval {
            current_manifest_ref: stage_all.clone(),
            reason: "  ".into(),
        };
        assert!(
            reduce("6000", &["AAA", "CCC"], &stage_all, Some(&empty_reason))
                .unwrap_err()
                .to_string()
                .contains("lacks a reason")
        );
        let all_approval = StageReductionApproval {
            current_manifest_ref: stage_all.clone(),
            reason: "operator approved smaller next campaign".into(),
        };
        let reduced_6000 =
            reduce("6000", &["AAA", "CCC"], &stage_all, Some(&all_approval)).unwrap();
        assert_eq!(load(root, &reduced_6000).unwrap().symbols, ["AAA", "CCC"]);
        let six_approval = StageReductionApproval {
            current_manifest_ref: stage_6000.clone(),
            reason: "operator approved smaller next campaign".into(),
        };
        let reduced_2000 = reduce("2000", &["AAA"], &stage_6000, Some(&six_approval)).unwrap();
        assert_eq!(load(root, &reduced_2000).unwrap().symbols, ["AAA"]);
        assert!(reduce("2000", &["ZZZ"], &stage_6000, Some(&six_approval))
            .unwrap_err()
            .to_string()
            .contains("adds members"));

        // An existing lower manifest remains a valid next-campaign choice.
        assert_eq!(load(root, &lower_ref).unwrap().symbols, ["AAA", "BBB"]);
        assert_eq!(load(root, &stage_6000).unwrap().stage, "6000");
        assert_eq!(load(root, &stage_all).unwrap().stage, "all");
        assert_eq!(
            campaign_reference(Some(&lower_ref), Some(&lower_ref)).unwrap(),
            Some(lower_ref.as_str())
        );
        let catalog = vec![
            symbol("AAA", true),
            symbol("BBB", false),
            symbol("CCC", true),
        ];
        assert_eq!(
            resolve(root, Some(&lower_ref), &catalog)
                .unwrap()
                .iter()
                .map(|member| member.symbol.as_str())
                .collect::<Vec<_>>(),
            ["AAA", "BBB"]
        );
        assert!(!product_activated_for_campaign(
            &reduced_2000,
            Some(&stage_6000),
            Some(&stage_6000),
            false,
            true
        ));
        assert!(product_activated_for_campaign(
            &lower_ref,
            Some(&lower_ref),
            Some(&lower_ref),
            false,
            true
        ));
        for (index, path) in preserved.iter().enumerate() {
            assert_eq!(
                std::fs::read(path).unwrap(),
                format!("preserved-{index}").into_bytes()
            );
        }
        std::fs::remove_dir_all(root_path).unwrap();
    }
}
