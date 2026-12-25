//! v1 identity-map snapshot. Initialization is explicit; ordinary reads and
//! mutations fail closed if the map is missing, unreadable or invalid.
//!
//! ## `valid_to_basis` Contract (`form25_rule_10d`)
//! When `valid_to` is populated from SEC Form `25` / `25-NSE` as `filing_date + 10d`,
//! the record carries `valid_to_basis = "form25_rule_10d"`. This date is a statutory
//! rule-based estimate under SEC Rule `17 CFR 240.12d2-2(d)(1)`, NOT verification of
//! the security's actual last exchange trading day; the actual last trading day can
//! only be confirmed from historical price data.

use super::security_key::{digits, valid_exchange, UsSecurityKey};
use super::{registry, storage, Rule, Status};
use crate::us_ticker_identity::normalize_symbol;
use anyhow::{ensure, Context, Result};
use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum AttributionGrade {
    FinalProven,
    ProvisionalUnverified,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ValidityBasis {
    RegistryOverride,
    SecFilingProven,
    SameCompanyVerified,
    FallbackUncontested,
    SecListedUncontested,
}

impl ValidityBasis {
    fn grade(self) -> AttributionGrade {
        use AttributionGrade::*;
        match self {
            Self::RegistryOverride | Self::SecFilingProven | Self::SameCompanyVerified => {
                FinalProven
            }
            Self::FallbackUncontested | Self::SecListedUncontested => ProvisionalUnverified,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ConflictState {
    None,
    PendingBoundaryVerification,
    OverlappingAliasConflict,
    SameCikSecurityAmbiguous,
}

/// Provenance basis for a record's `valid_to` boundary.
///
/// Contract: `Form25Rule10d` explicitly marks that `valid_to` (`filing_date + 10d`)
/// is a statutory rule-based estimate under SEC Rule `17 CFR 240.12d2-2(d)(1)`,
/// NOT a confirmed actual last exchange trading date. Actual last trading dates
/// can only be confirmed from historical price data.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
pub(crate) enum ValidToBasis {
    #[serde(rename = "form25_rule_10d")]
    Form25Rule10d,
}

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum FilingForm {
    #[serde(rename = "8-K")]
    EightK,
    #[serde(rename = "25")]
    TwentyFive,
    #[serde(rename = "25-NSE")]
    TwentyFiveNse,
    #[serde(rename = "CERT")]
    Cert,
    #[serde(rename = "8-A12B")]
    EightA12B,
    #[serde(rename = "S-4")]
    SFour,
}

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(tag = "basis", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum AliasEvidence {
    SecFilingProven { form: FilingForm, url: String },
    RegistryOverride { reference: String },
}

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ProvenAlias {
    pub symbol: String,
    pub exchange: String,
    #[serde(deserialize_with = "Deserialize::deserialize")]
    pub valid_from: Option<NaiveDate>,
    #[serde(deserialize_with = "Deserialize::deserialize")]
    pub valid_to: Option<NaiveDate>,
    pub evidence: AliasEvidence,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct IdentityRecord {
    security_key: UsSecurityKey,
    pub symbol: String,
    pub exchange: String,
    pub cik: Option<String>,
    pub series_id: Option<String>,
    pub class_id: Option<String>,
    #[serde(deserialize_with = "Deserialize::deserialize")]
    pub valid_from: Option<NaiveDate>,
    #[serde(deserialize_with = "Deserialize::deserialize")]
    pub valid_to: Option<NaiveDate>,
    /// Provenance floor from an earlier Form 25 delisted lifecycle on the same
    /// symbol: rows on or before this date belong to the prior security and are
    /// quarantined, while rows after it belong to this new lifecycle. Not a
    /// `valid_from` estimate: `valid_from` stays `None` until a filing proves it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prior_delisted_through: Option<NaiveDate>,
    /// Basis for `valid_to` (omitted when `None` to keep existing v1 records
    /// byte-compatible). For Form 25 / 25-NSE records this is `form25_rule_10d`
    /// (rule-based statutory estimate under 17 CFR 240.12d2-2; actual last
    /// trading date can only be verified from historical price data).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub valid_to_basis: Option<ValidToBasis>,
    pub validity_basis: ValidityBasis,
    pub grade: AttributionGrade,
    pub conflict_state: ConflictState,
    pub observed_exchange: Option<String>,
    pub first_observed_at: Option<DateTime<Utc>>,
    pub last_observed_at: Option<DateTime<Utc>>,
    pub quarantine_from: Option<NaiveDate>,
    pub quarantine_to: Option<NaiveDate>,
    pub rules: Vec<Rule>,
    registry_status: Option<Status>,
    pub evidence_urls: Vec<String>,
    aliases: Vec<ProvenAlias>,
}

impl IdentityRecord {
    pub fn new(
        symbol: &str,
        exchange: &str,
        cik: Option<&str>,
        series: Option<&str>,
        class: Option<&str>,
        generation: u16,
    ) -> Result<Self> {
        let validity_basis = if cik.is_some() {
            ValidityBasis::SecListedUncontested
        } else {
            ValidityBasis::FallbackUncontested
        };
        Ok(Self {
            security_key: UsSecurityKey::issue(symbol, exchange, cik, series, class, generation)?,
            symbol: symbol.into(),
            exchange: exchange.into(),
            cik: cik.map(str::to_owned),
            series_id: series.map(str::to_owned),
            class_id: class.map(str::to_owned),
            valid_from: None,
            valid_to: None,
            prior_delisted_through: None,
            valid_to_basis: None,
            validity_basis,
            grade: validity_basis.grade(),
            conflict_state: ConflictState::None,
            observed_exchange: None,
            first_observed_at: None,
            last_observed_at: None,
            quarantine_from: None,
            quarantine_to: None,
            rules: Vec::new(),
            registry_status: None,
            evidence_urls: Vec::new(),
            aliases: Vec::new(),
        })
    }

    pub fn security_key(&self) -> &UsSecurityKey {
        &self.security_key
    }

    /// Earliest date on which this record's lifecycle may hold rows: the later
    /// of a proven `valid_from` and the day after `prior_delisted_through`.
    pub(crate) fn effective_lower_bound(&self) -> Option<NaiveDate> {
        let prior_start = self.prior_delisted_through.and_then(|date| date.succ_opt());
        match (self.valid_from, prior_start) {
            (Some(from), Some(prior)) => Some(from.max(prior)),
            (Some(from), None) => Some(from),
            (None, Some(prior)) => Some(prior),
            (None, None) => None,
        }
    }

    pub fn registry_status(&self) -> Option<&Status> {
        self.registry_status.as_ref()
    }

    pub fn aliases(&self) -> &[ProvenAlias] {
        &self.aliases
    }

    #[cfg(test)]
    pub(crate) fn test_with_aliases(mut self, aliases: Vec<ProvenAlias>) -> Self {
        self.aliases = aliases;
        self
    }

    fn validate(&self) -> Result<()> {
        validate_symbol_exchange(&self.symbol, &self.exchange)?;
        ensure!(
            self.observed_exchange.as_deref().is_none_or(valid_exchange),
            "invalid observed exchange"
        );
        ensure!(
            ordered(self.valid_from, self.valid_to),
            "reversed validity range"
        );
        if let Some(floor) = self.prior_delisted_through {
            ensure!(
                floor.succ_opt().is_some(),
                "prior delisted floor out of date range"
            );
            ensure!(
                ordered(floor.succ_opt(), self.valid_to),
                "prior delisted floor after valid_to"
            );
            ensure!(
                self.valid_from.is_none_or(|from| from > floor),
                "valid_from overlaps prior delisted lifecycle"
            );
        }
        ensure!(
            self.valid_to_basis.is_none() || self.valid_to.is_some(),
            "valid_to_basis requires valid_to"
        );
        ensure!(
            self.grade == self.validity_basis.grade(),
            "grade does not match validity evidence"
        );
        ensure!(
            (self.valid_from.is_none() && self.valid_to.is_none())
                || matches!(
                    self.validity_basis,
                    ValidityBasis::RegistryOverride | ValidityBasis::SecFilingProven
                ),
            "lifecycle boundaries require registry or filing evidence"
        );
        ensure!(
            self.grade != AttributionGrade::FinalProven || !self.evidence_urls.is_empty(),
            "final attribution requires evidence"
        );
        ensure!(
            self.evidence_urls.iter().all(|url| valid_evidence_url(url)),
            "invalid evidence URL"
        );
        ensure!(
            ordered(self.first_observed_at, self.last_observed_at),
            "reversed observation range"
        );
        ensure!(
            ordered(self.quarantine_from, self.quarantine_to),
            "reversed quarantine range"
        );
        ensure!(
            self.cik
                .as_deref()
                .is_none_or(|id| digits(id, 10) && id != "0000000000")
                && self
                    .series_id
                    .as_deref()
                    .is_none_or(|id| self.cik.is_some()
                        && id.strip_prefix('S').is_some_and(|n| digits(n, 9)))
                && self
                    .class_id
                    .as_deref()
                    .is_none_or(|id| self.series_id.is_some()
                        && id.strip_prefix('C').is_some_and(|n| digits(n, 9))),
            "invalid SEC identity metadata"
        );
        for alias in &self.aliases {
            validate_symbol_exchange(&alias.symbol, &alias.exchange)?;
            ensure!(
                ordered(alias.valid_from, alias.valid_to),
                "reversed alias range"
            );
            ensure!(
                match &alias.evidence {
                    AliasEvidence::SecFilingProven { url, .. } => valid_evidence_url(url),
                    AliasEvidence::RegistryOverride { reference } => !reference.trim().is_empty(),
                },
                "alias continuity requires filing or registry evidence"
            );
        }
        Ok(())
    }
}

fn ordered<T: Ord>(from: Option<T>, to: Option<T>) -> bool {
    from.zip(to).is_none_or(|(from, to)| from <= to)
}

fn valid_evidence_url(url: &str) -> bool {
    reqwest::Url::parse(url).is_ok_and(|url| url.scheme() == "https" && url.host_str().is_some())
}

fn validate_symbol_exchange(symbol: &str, exchange: &str) -> Result<()> {
    ensure!(
        normalize_symbol(symbol).as_deref() == Some(symbol) && valid_exchange(exchange),
        "invalid identity symbol or exchange"
    );
    Ok(())
}

/// A closed Form 25 life from a different CIK that ended strictly before the
/// observed date can serve as a prior-lifecycle floor without guessing a new
/// `valid_from`.
fn record_is_closed_form25_prior(
    record: &IdentityRecord,
    observed_cik: &str,
    observed_date: NaiveDate,
) -> bool {
    record.conflict_state == ConflictState::None
        && record
            .cik
            .as_deref()
            .is_some_and(|cik| cik != observed_cik)
        && record.valid_to_basis == Some(ValidToBasis::Form25Rule10d)
        && record.valid_to.is_some_and(|to| to < observed_date)
}

/// Any alias of `record` claiming `(symbol, exchange)` must also be closed
/// strictly before `observed_date` for the prior-delisting reuse path.
fn matching_alias_claims_closed_before(
    record: &IdentityRecord,
    symbol: &str,
    exchange: &str,
    observed_date: NaiveDate,
) -> bool {
    record
        .aliases()
        .iter()
        .filter(|alias| alias.symbol == symbol && alias.exchange == exchange)
        .all(|alias| alias.valid_to.is_some_and(|to| to < observed_date))
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct SecReconcileSummary {
    pub added: usize,
    pub updated: usize,
    pub conflicted: usize,
    pub skipped_conflicted: usize,
    pub retired_unexchanged_fund_conflicts: usize,
    pub retired_same_cik_phantom_conflicts: usize,
    pub conflicts_resolved: usize,
    pub demoted_dates: usize,
    pub revision: u64,
    pub changed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SecFilingLifecycleEvidence {
    pub cik: String,
    pub symbol: Option<String>,
    pub series_id: Option<String>,
    pub exchange: Option<String>,
    pub valid_from: Option<NaiveDate>,
    pub valid_to: Option<NaiveDate>,
    pub form: FilingForm,
    pub evidence_url: String,
}

/// A Form 25 / 25-NSE delisting of a historical CIK that is not (or no longer)
/// present in the current identity map. `valid_from` is intentionally absent:
/// historical delistings never guess a listing start date.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct HistoricalDelistingEvidence {
    pub cik: String,
    pub symbol: String,
    pub exchange: String,
    pub valid_to: NaiveDate,
    pub form: FilingForm,
    pub evidence_url: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct SecFilingApplySummary {
    pub promoted: usize,
    pub updated: usize,
    pub conflicts_resolved: usize,
    pub rejected: usize,
    pub revision: u64,
    pub changed: bool,
    #[serde(default)]
    pub historical_added: usize,
    #[serde(default)]
    pub historical_skipped_overlap: usize,
}

/// One normalized SEC listing row ready for the identity-map batch. The caller
/// has already applied the no-guess rules (padded CIK, normalized symbol,
/// exchange from SEC or the universe manifest, fund series/class aggregation).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SecObservation {
    pub symbol: String,
    pub exchange: String,
    pub cik: String,
    pub series_id: Option<String>,
    pub class_id: Option<String>,
    /// True when SEC confirmed an active national exchange for this row, false
    /// when the exchange was only inferred from the local universe manifest.
    pub exchange_from_sec: bool,
}

pub(crate) struct SecReconcileOutcome {
    pub summary: SecReconcileSummary,
    pub conflicted_keys: Vec<UsSecurityKey>,
}

fn ambiguous_conflict_state(
    map: &IdentityMap,
    candidates: &[usize],
    cik: &str,
) -> ConflictState {
    if !candidates.is_empty()
        && candidates
            .iter()
            .all(|index| map.records[*index].cik.as_deref() == Some(cik))
    {
        ConflictState::SameCikSecurityAmbiguous
    } else {
        ConflictState::OverlappingAliasConflict
    }
}

fn mark_conflicts(
    map: &mut IdentityMap,
    indexes: impl IntoIterator<Item = usize>,
    state: ConflictState,
    conflicted_keys: &mut Vec<UsSecurityKey>,
) {
    for index in indexes {
        let record = &mut map.records[index];
        if record.conflict_state == ConflictState::None {
            record.conflict_state = state;
            conflicted_keys.push(record.security_key().clone());
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct IdentityMap {
    schema_version: u32,
    revision: u64,
    registry_revision: String,
    records: Vec<IdentityRecord>,
}

/// Floor candidate contributed by this record's claim on `symbol`: primary
/// claims use `record.valid_to`; alias-only claims use the matching alias
/// `valid_to` (not the primary's later delisting date).
fn prior_claim_floor(record: &IdentityRecord, symbol: &str) -> Option<NaiveDate> {
    if record.symbol == symbol {
        record.valid_to
    } else {
        record
            .aliases()
            .iter()
            .filter(|alias| alias.symbol == symbol)
            .filter_map(|alias| alias.valid_to)
            .max()
    }
}

type AliasClaim = (Option<NaiveDate>, Option<NaiveDate>, ConflictState, usize);

impl IdentityMap {
    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn records(&self) -> &[IdentityRecord] {
        &self.records
    }

    pub fn record(&self, key: &UsSecurityKey) -> Option<&IdentityRecord> {
        self.records
            .iter()
            .find(|record| &record.security_key == key)
    }

    #[cfg(test)]
    pub(crate) fn test_map(records: Vec<IdentityRecord>) -> Self {
        Self {
            schema_version: 1,
            revision: 1,
            registry_revision: "test-registry".into(),
            records,
        }
    }

    fn validate(&self) -> Result<()> {
        ensure!(
            self.schema_version == 1
                && self.revision > 0
                && !self.registry_revision.is_empty()
                && !self.records.is_empty(),
            "invalid identity map header"
        );
        let mut used_keys = HashSet::new();
        let mut claims: HashMap<(&str, &str), Vec<AliasClaim>> = HashMap::new();
        for (index, record) in self.records.iter().enumerate() {
            record.validate()?;
            ensure!(
                used_keys.insert(&record.security_key),
                "duplicate US security key"
            );
            let primary = (
                record.symbol.as_str(),
                record.exchange.as_str(),
                record.effective_lower_bound(),
                record.valid_to,
            );
            let extras = record.aliases.iter().map(|alias| {
                (
                    alias.symbol.as_str(),
                    alias.exchange.as_str(),
                    alias.valid_from,
                    alias.valid_to,
                )
            });
            for (symbol, exchange, from, to) in std::iter::once(primary).chain(extras) {
                let claims = claims.entry((symbol, exchange)).or_default();
                for &(other_from, other_to, other_state, other_index) in claims.iter() {
                    if ordered(from, other_to) && ordered(other_from, to) {
                        // Two concurrently valid rows for one ticker are only
                        // admissible when both sides are already flagged for a
                        // concrete conflict. Distinct SEC identity alone never
                        // permits an unflagged overlap: that would let the
                        // resolver silently pick one life.
                        ensure!(
                            index != other_index
                                && matches!(
                                    record.conflict_state,
                                    ConflictState::OverlappingAliasConflict
                                        | ConflictState::SameCikSecurityAmbiguous
                                )
                                && matches!(
                                    other_state,
                                    ConflictState::OverlappingAliasConflict
                                        | ConflictState::SameCikSecurityAmbiguous
                                ),
                            "overlapping US ticker aliases"
                        );
                    }
                }
                claims.push((from, to, record.conflict_state, index));
            }
        }
        Ok(())
    }

    pub(crate) fn record_mut(&mut self, key: &UsSecurityKey) -> Result<&mut IdentityRecord> {
        self.records
            .iter_mut()
            .find(|record| &record.security_key == key)
            .context("US security key is not registered")
    }

    pub(crate) fn push_record(&mut self, record: IdentityRecord) {
        self.records.push(record);
    }

    pub(crate) fn bump_revision(&mut self) -> Result<u64> {
        self.revision = self
            .revision
            .checked_add(1)
            .context("identity map revision overflow")?;
        Ok(self.revision)
    }

    pub(crate) fn seeded() -> Result<Self> {
        let source = registry();
        let mut records = Vec::with_capacity(source.entries.len());
        for entry in &source.entries {
            let exchange = entry
                .exchange
                .as_deref()
                .context("seed exchange unavailable")?;
            let mut record = IdentityRecord::new(
                &entry.symbol,
                exchange,
                entry.cik.as_deref(),
                entry.series_id.as_deref(),
                None,
                1,
            )?;
            record.validity_basis = match entry.status {
                Status::ReuseConfirmed | Status::SameCompanySyntheticRows => {
                    ValidityBasis::RegistryOverride
                }
                Status::SameCompanyVerified => ValidityBasis::SameCompanyVerified,
                Status::IdentityUnverified => {
                    anyhow::bail!("unverified entry in confirmed registry seed")
                }
            };
            record.grade = record.validity_basis.grade();
            record.valid_from = entry.valid_from;
            // TR-1 has no valid_to column. quarantine_to belongs to the
            // exclusion rule or prior security, not this lifecycle.
            record.quarantine_from = entry.quarantine_from;
            record.quarantine_to = entry.quarantine_to;
            record.rules = entry.rules.clone();
            record.registry_status = Some(entry.status.clone());
            record.evidence_urls = entry.evidence_urls.clone();
            records.push(record);
        }
        Ok(Self {
            schema_version: 1,
            revision: 1,
            registry_revision: source.revision.clone(),
            records,
        })
    }
}

pub(crate) struct IdentityMapStore {
    path: PathBuf,
}

/// `load()` 캐시 키 — 원자적 publish 가 rename 이므로 inode 가 바뀐다. 같은
/// 파일을 mtime/size 만으로 비교하면 같은 초·같은 크기의 교체를 놓칠 수 있어
/// dev/ino/ctime 까지 포함한다.
#[derive(Clone, Copy, Eq, PartialEq)]
struct MapFileId {
    dev: u64,
    ino: u64,
    size: u64,
    mtime: i64,
    mtime_nsec: i64,
    ctime: i64,
    ctime_nsec: i64,
}

fn map_file_id(metadata: &fs::Metadata) -> MapFileId {
    use std::os::unix::fs::MetadataExt;
    MapFileId {
        dev: metadata.dev(),
        ino: metadata.ino(),
        size: metadata.size(),
        mtime: metadata.mtime(),
        mtime_nsec: metadata.mtime_nsec(),
        ctime: metadata.ctime(),
        ctime_nsec: metadata.ctime_nsec(),
    }
}

/// 한 프로세스가 같은 map 을 쓰기마다 다시 파싱하지 않도록 마지막으로 검증한
/// 스냅샷을 보관한다. 다른 주체가 교체하면 파일 정체가 바뀌므로 다음 load 가
/// 새 파일을 읽는다(낡은 map 으로 쓰지 않는다).
struct CachedIdentityMap {
    identity: MapFileId,
    map: Arc<IdentityMap>,
}

static MAP_CACHE: LazyLock<Mutex<HashMap<PathBuf, CachedIdentityMap>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

const MAP_CACHE_LIMIT: usize = 16;

impl IdentityMapStore {
    /// directory is the identity-store directory chosen by the caller.
    pub fn new(directory: &Path) -> Self {
        Self {
            path: directory.join("identity-map.json"),
        }
    }

    fn load_shared(&self) -> Result<Arc<IdentityMap>> {
        (|| -> Result<Arc<IdentityMap>> {
            let mut file = fs::File::open(&self.path)?;
            let id = map_file_id(&file.metadata()?);
            if let Ok(cache) = MAP_CACHE.lock() {
                if let Some(cached) = cache.get(&self.path) {
                    if cached.identity == id {
                        return Ok(cached.map.clone());
                    }
                }
            }
            let mut bytes = Vec::with_capacity(id.size as usize);
            file.read_to_end(&mut bytes)?;
            let map: IdentityMap = serde_json::from_slice(&bytes)?;
            map.validate()?;
            let map = Arc::new(map);
            if let Ok(mut cache) = MAP_CACHE.lock() {
                if cache.len() >= MAP_CACHE_LIMIT {
                    cache.clear();
                }
                cache.insert(
                    self.path.clone(),
                    CachedIdentityMap {
                        identity: id,
                        map: map.clone(),
                    },
                );
            }
            Ok(map)
        })()
        .context("us_identity_map_unavailable")
    }

    pub fn load(&self) -> Result<IdentityMap> {
        Ok((*self.load_shared()?).clone())
    }

    pub fn initialize_from_registry(&self) -> Result<IdentityMap> {
        let _lock = self.lock()?;
        match fs::symlink_metadata(&self.path) {
            Ok(_) => return self.load(),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error).context("us_identity_map_unavailable"),
        }
        let map = IdentityMap::seeded()?;
        self.publish(&map)?;
        Ok(map)
    }

    /// Register a new security key. Callers that must also flag overlapping
    /// records use [`IdentityMapStore::commit_batch`] directly.
    pub fn register(&self, record: IdentityRecord) -> Result<u64> {
        self.commit(|map| {
            map.records.push(record);
            Ok(())
        })
    }

    // Alias edits go through merge_alias so updates cannot transfer an alias
    // or turn an SEC listing observation into evidence of continuity.
    #[allow(dead_code)]
    pub fn update(
        &self,
        key: &UsSecurityKey,
        edit: impl FnOnce(&mut IdentityRecord) -> Result<()>,
    ) -> Result<u64> {
        self.commit(|map| {
            let record = map.record_mut(key)?;
            let primary = (record.symbol.clone(), record.exchange.clone());
            let aliases = record.aliases.clone();
            let registry_status = record.registry_status.clone();
            edit(record)?;
            ensure!(record.security_key == *key, "US security key is immutable");
            ensure!(
                (record.symbol.as_str(), record.exchange.as_str())
                    == (primary.0.as_str(), primary.1.as_str())
                    && record.aliases == aliases,
                "US ticker aliases require an evidence-backed merge"
            );
            ensure!(
                record.registry_status == registry_status,
                "registry seed status is immutable"
            );
            Ok(())
        })
    }

    #[cfg(test)]
    pub fn merge_alias(&self, key: &UsSecurityKey, alias: ProvenAlias) -> Result<u64> {
        self.commit(|map| {
            map.record_mut(key)?.aliases.push(alias);
            Ok(())
        })
    }

    fn lock(&self) -> Result<crate::util::FileLockGuard> {
        storage::lock_exclusive(&self.path.with_file_name(".identity-map.lock"), None)
            .context("us_identity_map_unavailable")
    }

    pub(crate) fn publish(&self, map: &IdentityMap) -> Result<()> {
        map.validate()?;
        storage::publish(&self.path, &serde_json::to_vec(map)?, None)
    }

    pub(crate) fn commit_batch(
        &self,
        edit: impl FnOnce(&mut IdentityMap) -> Result<bool>,
    ) -> Result<(u64, bool)> {
        let _lock = self.lock()?;
        let mut map = self.load()?;
        let changed = edit(&mut map)?;
        if changed {
            map.bump_revision()?;
            self.publish(&map)?;
        }
        Ok((map.revision(), changed))
    }

    fn commit(&self, edit: impl FnOnce(&mut IdentityMap) -> Result<()>) -> Result<u64> {
        let (revision, _) = self.commit_batch(|map| {
            edit(map)?;
            Ok(true)
        })?;
        Ok(revision)
    }

    /// SEC snapshot reconciliation: one lock, one load, and one atomic publish
    /// only when a substantive change (record add, metadata backfill, conflict
    /// mark) occurred. Refreshing `last_observed_at` alone never invalidates
    /// the revision-keyed caches.
    pub(crate) fn reconcile_sec(
        &self,
        observations: &[SecObservation],
        observed_at: DateTime<Utc>,
    ) -> Result<SecReconcileOutcome> {
        self.reconcile_sec_with_retirements(
            observations,
            observed_at,
            &HashSet::new(),
            &HashSet::new(),
        )
    }

    /// Reconcile SEC observations while safely retiring provisional un-exchanged
    /// fund rows whose security key is verified to hold zero stored candles on
    /// disk and whose `(symbol, exchange)` is actively claimed by a single
    /// exchange-listed operating company, plus same-CIK post-Form-25 phantom
    /// conflicts whose security key holds zero stored candles on disk.
    pub(crate) fn reconcile_sec_with_retirements(
        &self,
        observations: &[SecObservation],
        observed_at: DateTime<Utc>,
        retirable_unexchanged_funds: &HashSet<UsSecurityKey>,
        retirable_same_cik_phantoms: &HashSet<UsSecurityKey>,
    ) -> Result<SecReconcileOutcome> {
        let _lock = self.lock()?;
        let mut map = self.load()?;
        let observed_date = observed_at
            .with_timezone(&chrono_tz::America::New_York)
            .date_naive();
        let mut summary = SecReconcileSummary {
            revision: map.revision(),
            ..SecReconcileSummary::default()
        };
        let mut conflicted_keys = Vec::new();
        if !retirable_unexchanged_funds.is_empty() {
            let retired = retire_misattributed_unexchanged_funds(
                &mut map,
                observations,
                retirable_unexchanged_funds,
            );
            summary.retired_unexchanged_fund_conflicts = retired;
            if retired > 0 {
                summary.conflicts_resolved += clear_non_overlapping_conflicts(&mut map);
            }
        }
        if !retirable_same_cik_phantoms.is_empty() {
            let retired = retire_same_cik_post_form25_phantoms(
                &mut map,
                observations,
                retirable_same_cik_phantoms,
                observed_date,
            );
            summary.retired_same_cik_phantom_conflicts = retired;
            if retired > 0 {
                summary.conflicts_resolved += clear_non_overlapping_conflicts(&mut map);
            }
        }
        // Local indexes keep a 7k+ record map from being rescanned per
        // observation and make generation-independent key collisions cheap.
        let mut by_symbol: HashMap<String, Vec<usize>> = HashMap::new();
        for (index, record) in map.records.iter().enumerate() {
            by_symbol
                .entry(record.symbol.clone())
                .or_default()
                .push(index);
            for alias in record.aliases() {
                by_symbol.entry(alias.symbol.clone()).or_default().push(index);
            }
        }
        let mut key_index: HashMap<UsSecurityKey, usize> = map
            .records
            .iter()
            .enumerate()
            .map(|(index, record)| (record.security_key().clone(), index))
            .collect();
        for observation in observations {
            let candidates: Vec<usize> = by_symbol
                .get(&observation.symbol)
                .into_iter()
                .flatten()
                .copied()
                .collect::<BTreeSet<_>>()
                .into_iter()
                .filter(|index| {
                    super::coords::record_observable_at(
                        &map.records[*index],
                        &observation.symbol,
                        observed_date,
                    )
                })
                .collect();
            // §3-2: an unresolved conflict keeps its state; never pick a side.
            if candidates
                .iter()
                .any(|index| map.records[*index].conflict_state != ConflictState::None)
            {
                summary.skipped_conflicted += 1;
                continue;
            }
            let compatible: Vec<usize> = candidates
                .iter()
                .copied()
                .filter(|index| {
                    !super::coords::identity_conflicts(
                        &map.records[*index],
                        Some(&observation.cik),
                        observation.series_id.as_deref(),
                    )
                })
                .collect();
            // A symbol-level ambiguity must isolate only this ticker; aborting
            // the whole batch would drop every other symbol's evidence.
            if compatible.len() > 1
                || (compatible.len() == 1 && candidates.len() > 1)
            {
                let state = ambiguous_conflict_state(&map, &candidates, &observation.cik);
                mark_conflicts(
                    &mut map,
                    candidates.iter().copied(),
                    state,
                    &mut conflicted_keys,
                );
                summary.skipped_conflicted += 1;
                continue;
            }
            if let Some(&index) = compatible.first() {
                let record = &mut map.records[index];
                // §2-1: only None fields may be backfilled. Key, basis, grade,
                // lifecycle boundaries, rules, registry status, evidence and
                // aliases stay byte-identical.
                let before = (
                    record.cik.clone(),
                    record.series_id.clone(),
                    record.class_id.clone(),
                    record.observed_exchange.clone(),
                );
                if record.cik.is_none() {
                    record.cik = Some(observation.cik.clone());
                }
                if record.series_id.is_none() {
                    record.series_id = observation.series_id.clone();
                }
                if record.class_id.is_none() {
                    record.class_id = observation.class_id.clone();
                }
                if record.exchange != observation.exchange {
                    record.observed_exchange = Some(observation.exchange.clone());
                }
                if record.first_observed_at.is_none() {
                    record.first_observed_at = Some(observed_at);
                }
                record.last_observed_at = Some(observed_at);
                let after = (
                    record.cik.clone(),
                    record.series_id.clone(),
                    record.class_id.clone(),
                    record.observed_exchange.clone(),
                );
                if before != after {
                    summary.updated += 1;
                }
                continue;
            }
            let conflict_state = ambiguous_conflict_state(&map, &candidates, &observation.cik);
            // Both the active conflicting records (any exchange) and every
            // record claiming this (symbol, exchange) overlap the new record's
            // unknown start..end window; mark the union in one publish.
            let mut targets: BTreeSet<usize> = candidates.iter().copied().collect();
            targets.extend(
                by_symbol
                    .get(&observation.symbol)
                    .into_iter()
                    .flatten()
                    .copied()
                    .collect::<BTreeSet<_>>()
                    .into_iter()
                    .filter(|index| {
                        super::coords::record_claims(
                            &map.records[*index],
                            &observation.symbol,
                            &observation.exchange,
                        )
                    }),
            );
            let targets_for_prior: Vec<usize> = targets.iter().copied().collect();
            // Same-CIK post-Form-25 self-conflict prevention: when SEC left the
            // exchange blank (manifest-only fallback, `exchange_from_sec ==
            // false`) and the same CIK already has a closed proven Form 25
            // equity record for this `(symbol, exchange)`, the row is a stale
            // manifest echo, not a re-listing. Never spawn a phantom `g-002`.
            // An explicit SEC national exchange still flows through unchanged.
            if !observation.exchange_from_sec
                && observation.series_id.is_none()
                && candidates.is_empty()
                && targets_for_prior.iter().any(|&index| {
                    let record = &map.records[index];
                    record.cik.as_deref() == Some(observation.cik.as_str())
                        && record.series_id.is_none()
                        && record.symbol == observation.symbol
                        && record.exchange == observation.exchange
                        && record.grade == AttributionGrade::FinalProven
                        && record.valid_to_basis == Some(ValidToBasis::Form25Rule10d)
                        && record.valid_to.is_some_and(|to| to < observed_date)
                })
            {
                continue;
            }
            let prior_floor = if candidates.is_empty()
                && targets_for_prior.iter().all(|&index| {
                    let record = &map.records[index];
                    record_is_closed_form25_prior(record, &observation.cik, observed_date)
                        && matching_alias_claims_closed_before(
                            record,
                            &observation.symbol,
                            &observation.exchange,
                            observed_date,
                        )
                })
            {
                by_symbol
                    .get(&observation.symbol)
                    .into_iter()
                    .flatten()
                    .copied()
                    .collect::<BTreeSet<_>>()
                    .into_iter()
                    .filter(|&index| {
                        record_is_closed_form25_prior(
                            &map.records[index],
                            &observation.cik,
                            observed_date,
                        )
                    })
                    .filter_map(|index| prior_claim_floor(&map.records[index], &observation.symbol))
                    .max()
            } else {
                None
            };
            let mut generation = 1u16;
            'issue: loop {
                let mut record = IdentityRecord::new(
                    &observation.symbol,
                    &observation.exchange,
                    Some(&observation.cik),
                    observation.series_id.as_deref(),
                    observation.class_id.as_deref(),
                    generation,
                )?;
                record.first_observed_at = Some(observed_at);
                record.last_observed_at = Some(observed_at);
                let key = record.security_key().clone();
                if let Some(&index) = key_index.get(&key) {
                    // A fund key (`cik-...__s-...__c-...`) has no generation
                    // suffix, so incrementing never frees it.
                    let next_generation = generation.checked_add(1).filter(|next| *next <= 999);
                    let generation_changes_key = match next_generation {
                        Some(next) => {
                            UsSecurityKey::issue(
                                &observation.symbol,
                                &observation.exchange,
                                Some(&observation.cik),
                                observation.series_id.as_deref(),
                                observation.class_id.as_deref(),
                                next,
                            )? != key
                        }
                        None => false,
                    };
                    if !generation_changes_key {
                        mark_conflicts(
                            &mut map,
                            std::iter::once(index),
                            ConflictState::SameCikSecurityAmbiguous,
                            &mut conflicted_keys,
                        );
                        summary.skipped_conflicted += 1;
                        break 'issue;
                    }
                    generation =
                        next_generation.context("US security key generation exhausted")?;
                    continue;
                }
                summary.added += 1;
                if let Some(floor) = prior_floor {
                    record.valid_from = None;
                    record.prior_delisted_through = Some(floor);
                    record.conflict_state = ConflictState::None;
                    let index = map.records.len();
                    by_symbol
                        .entry(observation.symbol.clone())
                        .or_default()
                        .push(index);
                    key_index.insert(key, index);
                    map.records.push(record);
                } else if targets.is_empty() {
                    let index = map.records.len();
                    by_symbol
                        .entry(observation.symbol.clone())
                        .or_default()
                        .push(index);
                    key_index.insert(key, index);
                    map.records.push(record);
                } else {
                    record.conflict_state = conflict_state;
                    conflicted_keys.push(key.clone());
                    mark_conflicts(
                        &mut map,
                        targets.iter().copied(),
                        conflict_state,
                        &mut conflicted_keys,
                    );
                    let index = map.records.len();
                    by_symbol
                        .entry(observation.symbol.clone())
                        .or_default()
                        .push(index);
                    key_index.insert(key, index);
                    map.records.push(record);
                }
                break 'issue;
            }
        }
        conflicted_keys.sort_by(|left, right| left.as_str().cmp(right.as_str()));
        conflicted_keys.dedup();
        summary.conflicted = conflicted_keys.len();
        summary.changed = summary.added
            + summary.updated
            + summary.retired_unexchanged_fund_conflicts
            + summary.retired_same_cik_phantom_conflicts
            + summary.conflicts_resolved
            > 0
            || !conflicted_keys.is_empty();
        if summary.changed {
            map.revision = map
                .revision
                .checked_add(1)
                .context("identity map revision overflow")?;
            self.publish(&map)?;
        }
        summary.revision = map.revision();
        Ok(SecReconcileOutcome {
            summary,
            conflicted_keys,
        })
    }

    /// Apply verified SEC filing lifecycle boundaries (`Form 25`/`25-NSE`
    /// `valid_to` and explicitly stated `CERT`/`8-A12B` `valid_from`) onto
    /// matching records, promoting proven records to `SecFilingProven` /
    /// `FinalProven` and clearing `OverlappingAliasConflict` whenever intervals
    /// become strictly disjoint.
    pub(crate) fn apply_sec_filings(
        &self,
        evidences: &[SecFilingLifecycleEvidence],
    ) -> Result<SecFilingApplySummary> {
        self.apply_sec_filings_and_historical(evidences, &[])
    }

    /// Apply verified SEC filing lifecycle boundaries together with historical
    /// delisted-CIK Form 25 records in one lock/validate/revision/publish batch.
    /// Existing records are never modified or quarantined on a ticker-reuse
    /// overlap (checked at symbol level across every exchange); the new
    /// historical record is skipped and counted instead.
    pub(crate) fn apply_sec_filings_and_historical(
        &self,
        evidences: &[SecFilingLifecycleEvidence],
        historical: &[HistoricalDelistingEvidence],
    ) -> Result<SecFilingApplySummary> {
        let _lock = self.lock()?;
        let mut map = self.load()?;
        let mut summary = SecFilingApplySummary {
            revision: map.revision(),
            ..SecFilingApplySummary::default()
        };

        for ev in evidences {
            if !valid_evidence_url(&ev.evidence_url)
                || (ev.valid_from.is_none() && ev.valid_to.is_none())
                || !ordered(ev.valid_from, ev.valid_to)
                || !digits(&ev.cik, 10)
                || ev.cik == "0000000000"
            {
                summary.rejected += 1;
                continue;
            }
            if let Some(ex) = ev.exchange.as_deref() {
                if !valid_exchange(ex) {
                    summary.rejected += 1;
                    continue;
                }
            }

            let matching_indices: Vec<usize> = map
                .records
                .iter()
                .enumerate()
                .filter(|(_, record)| {
                    if record.cik.as_deref() != Some(ev.cik.as_str()) {
                        return false;
                    }
                    if let Some(ex) = ev.exchange.as_deref() {
                        if record.exchange != ex {
                            return false;
                        }
                    }
                    if record.series_id.is_some() {
                        // Never broadcast a CIK-level filing across sibling ETFs
                        // in a multi-series trust without explicit series/symbol match.
                        let series_match = ev.series_id.as_deref().is_some_and(|s| {
                            record.series_id.as_deref() == Some(s)
                        });
                        let symbol_match = ev.symbol.as_deref().is_some_and(|s| {
                            record.symbol == s
                        });
                        if !series_match && !symbol_match {
                            return false;
                        }
                    } else if let Some(sym) = ev.symbol.as_deref() {
                        if record.symbol != sym {
                            return false;
                        }
                    }
                    true
                })
                .map(|(idx, _)| idx)
                .collect();

            if matching_indices.is_empty() {
                continue;
            }

            for idx in matching_indices {
                let record = &mut map.records[idx];
                let mut candidate = record.clone();
                let mut boundary_applied = false;

                // Never overwrite manually audited TR-1 RegistryOverride or
                // SameCompanyVerified records' `valid_from` or basis.
                let manual_tr1 = matches!(
                    candidate.validity_basis,
                    ValidityBasis::RegistryOverride | ValidityBasis::SameCompanyVerified
                );
                if let Some(vf) = ev.valid_from {
                    if !manual_tr1 && candidate.valid_from.is_none() {
                        if candidate
                            .prior_delisted_through
                            .is_some_and(|floor| vf <= floor)
                        {
                            // A filing start on/before the proven prior delisting
                            // floor would overlap the prior lifecycle: never
                            // silently overwrite, reject fail-closed.
                            summary.rejected += 1;
                            continue;
                        }
                        candidate.valid_from = Some(vf);
                        boundary_applied = true;
                    }
                }
                if let Some(vt) = ev.valid_to {
                    // Audit B-2: never stamp delisting from an old exchange onto
                    // a record already observed trading on a different exchange.
                    let transferred_elsewhere = candidate
                        .observed_exchange
                        .as_deref()
                        .zip(ev.exchange.as_deref())
                        .is_some_and(|(obs, ev_ex)| obs != ev_ex);
                    if !transferred_elsewhere && candidate.valid_to.is_none() {
                        candidate.valid_to = Some(vt);
                        if matches!(ev.form, FilingForm::TwentyFive | FilingForm::TwentyFiveNse) {
                            candidate.valid_to_basis = Some(ValidToBasis::Form25Rule10d);
                        }
                        boundary_applied = true;
                    }
                }
                if !boundary_applied {
                    continue;
                }
                if !ordered(candidate.valid_from, candidate.valid_to) {
                    summary.rejected += 1;
                    continue;
                }
                if candidate.valid_from.is_none() && candidate.valid_to.is_none() {
                    continue;
                }

                // Only attach evidence URL when a lifecycle boundary actually changed (audit m-4).
                if !candidate.evidence_urls.iter().any(|u| u == &ev.evidence_url) {
                    candidate.evidence_urls.push(ev.evidence_url.clone());
                }

                let was_final = record.grade == AttributionGrade::FinalProven;
                if candidate.validity_basis != ValidityBasis::RegistryOverride {
                    // Preserve `RegistryOverride`; promote provisional or upgrade
                    // `SameCompanyVerified` only when a verified Form 25 `valid_to`
                    // was attached (which requires RegistryOverride or SecFilingProven).
                    let _ = &ev.form;
                    candidate.validity_basis = ValidityBasis::SecFilingProven;
                    candidate.grade = candidate.validity_basis.grade();
                }

                let changed = candidate.valid_from != record.valid_from
                    || candidate.valid_to != record.valid_to
                    || candidate.valid_to_basis != record.valid_to_basis
                    || candidate.validity_basis != record.validity_basis
                    || candidate.grade != record.grade
                    || candidate.evidence_urls != record.evidence_urls;
                if !changed {
                    continue;
                }
                if candidate.validate().is_err() {
                    summary.rejected += 1;
                    continue;
                }
                *record = candidate;
                if !was_final && record.grade == AttributionGrade::FinalProven {
                    summary.promoted += 1;
                } else {
                    summary.updated += 1;
                }
            }
        }

        // Historical delisted-CIK Form 25 records: valid_from is always None.
        // Overlap protection is symbol-level across EVERY exchange (both
        // primary symbols and proven aliases), so a historical `(XYZ, NYS,
        // None..2015)` can never coexist with a current or other-exchange
        // `XYZ` claim and make exchange-hint-less resolution ambiguous.
        let mut declared_keys: HashSet<UsSecurityKey> = map
            .records
            .iter()
            .map(|record| record.security_key().clone())
            .collect();
        // symbol -> (any claim with effective low bound None, earliest Some bound)
        let mut claim_min_from: HashMap<String, (bool, Option<NaiveDate>)> = HashMap::new();
        for record in &map.records {
            for (symbol, from) in
                std::iter::once((record.symbol.as_str(), record.effective_lower_bound()))
                    .chain(
                        record
                            .aliases
                            .iter()
                            .map(|alias| (alias.symbol.as_str(), alias.valid_from)),
                    )
            {
                let entry = claim_min_from
                    .entry(symbol.to_owned())
                    .or_insert((false, None));
                if from.is_none() {
                    entry.0 = true;
                } else if let Some(from) = from {
                    entry.1 = Some(entry.1.map_or(from, |prev| prev.min(from)));
                }
            }
        }
        for ev in historical {
            if !valid_evidence_url(&ev.evidence_url)
                || !digits(&ev.cik, 10)
                || ev.cik == "0000000000"
                || !valid_exchange(&ev.exchange)
                || normalize_symbol(&ev.symbol).as_deref() != Some(ev.symbol.as_str())
                || !matches!(ev.form, FilingForm::TwentyFive | FilingForm::TwentyFiveNse)
                || !ordered(None, Some(ev.valid_to))
            {
                summary.rejected += 1;
                continue;
            }
            // Any existing primary/alias claim of this symbol on any exchange
            // that can overlap [None..ev.valid_to] blocks the new historical row.
            let overlaps = claim_min_from
                .get(&ev.symbol)
                .is_some_and(|(always_none, min_from)| {
                    *always_none || min_from.is_none_or(|from| from <= ev.valid_to)
                });
            if overlaps {
                summary.historical_skipped_overlap += 1;
                continue;
            }
            let mut key = None;
            for generation in 1..=u16::MAX {
                let Ok(candidate) = UsSecurityKey::issue(
                    &ev.symbol,
                    &ev.exchange,
                    Some(&ev.cik),
                    None,
                    None,
                    generation,
                ) else {
                    break;
                };
                if !declared_keys.contains(&candidate) {
                    key = Some(candidate);
                    break;
                }
            }
            let Some(key) = key else {
                summary.rejected += 1;
                continue;
            };
            let mut record = IdentityRecord::new(
                &ev.symbol,
                &ev.exchange,
                Some(&ev.cik),
                None,
                None,
                1,
            )?;
            record.security_key = key.clone();
            record.valid_from = None;
            record.valid_to = Some(ev.valid_to);
            record.valid_to_basis = Some(ValidToBasis::Form25Rule10d);
            record.validity_basis = ValidityBasis::SecFilingProven;
            record.grade = AttributionGrade::FinalProven;
            record.conflict_state = ConflictState::None;
            record.evidence_urls = vec![ev.evidence_url.clone()];
            if record.validate().is_err() {
                summary.rejected += 1;
                continue;
            }
            declared_keys.insert(key);
            claim_min_from
                .entry(ev.symbol.clone())
                .and_modify(|entry| entry.0 = true)
                .or_insert((true, None));
            map.records.push(record);
            summary.historical_added += 1;
        }

        summary.conflicts_resolved = clear_non_overlapping_conflicts(&mut map);
        summary.changed = summary.promoted
            + summary.updated
            + summary.conflicts_resolved
            + summary.historical_added
            > 0;
        if summary.changed {
            map.validate()?;
            map.revision = map
                .revision
                .checked_add(1)
                .context("identity map revision overflow")?;
            self.publish(&map)?;
        }
        summary.revision = map.revision();
        Ok(summary)
    }
}

fn retire_misattributed_unexchanged_funds(
    map: &mut IdentityMap,
    observations: &[SecObservation],
    retirable_unexchanged_funds: &HashSet<UsSecurityKey>,
) -> usize {
    let mut to_remove = HashSet::new();
    for (idx, record) in map.records.iter().enumerate() {
        if !retirable_unexchanged_funds.contains(record.security_key()) {
            continue;
        }
        if record.conflict_state != ConflictState::OverlappingAliasConflict
            || record.series_id.is_none()
            || record.grade != AttributionGrade::ProvisionalUnverified
            || record.valid_from.is_some()
            || record.valid_to.is_some()
            || !record.evidence_urls.is_empty()
            || !record.aliases.is_empty()
        {
            continue;
        }
        let equity_obs_count = observations
            .iter()
            .filter(|obs| {
                obs.symbol == record.symbol
                    && obs.exchange == record.exchange
                    && obs.series_id.is_none()
                    && Some(obs.cik.as_str()) != record.cik.as_deref()
            })
            .count();
        let fund_still_observed = observations.iter().any(|obs| {
            obs.symbol == record.symbol
                && obs.exchange == record.exchange
                && Some(obs.cik.as_str()) == record.cik.as_deref()
                && obs.series_id == record.series_id
        });
        if equity_obs_count == 1 && !fund_still_observed {
            to_remove.insert(idx);
        }
    }
    if to_remove.is_empty() {
        return 0;
    }
    let mut idx = 0usize;
    map.records.retain(|_| {
        let keep = !to_remove.contains(&idx);
        idx += 1;
        keep
    });
    to_remove.len()
}

/// Retire already-persisted same-CIK post-Form-25 phantom conflicts (`g-002`)
/// whose security key is verified to hold zero stored candles on disk. A
/// phantom is eligible only when it is a provisional equity with no lifecycle
/// boundaries, no evidence or aliases, a CIK, a closed same-CIK `FinalProven`
/// `Form25Rule10d` sibling on the same `(symbol, exchange)`, and no active-SEC
/// exchange confirmation in the current observations.
fn retire_same_cik_post_form25_phantoms(
    map: &mut IdentityMap,
    observations: &[SecObservation],
    retirable_same_cik_phantoms: &HashSet<UsSecurityKey>,
    observed_date: NaiveDate,
) -> usize {
    let mut to_remove = HashSet::new();
    for (idx, record) in map.records.iter().enumerate() {
        if !retirable_same_cik_phantoms.contains(record.security_key()) {
            continue;
        }
        if record.conflict_state != ConflictState::OverlappingAliasConflict
            || record.series_id.is_some()
            || record.grade != AttributionGrade::ProvisionalUnverified
            || record.valid_from.is_some()
            || record.valid_to.is_some()
            || !record.evidence_urls.is_empty()
            || !record.aliases.is_empty()
            || record.cik.is_none()
        {
            continue;
        }
        let has_closed_same_cik_sibling =
            map.records.iter().enumerate().any(|(other_idx, sibling)| {
                other_idx != idx
                    && sibling.cik == record.cik
                    && sibling.symbol == record.symbol
                    && sibling.exchange == record.exchange
                    && sibling.series_id.is_none()
                    && sibling.grade == AttributionGrade::FinalProven
                    && sibling.valid_to_basis == Some(ValidToBasis::Form25Rule10d)
                    && sibling.valid_to.is_some_and(|to| to < observed_date)
            });
        if !has_closed_same_cik_sibling {
            continue;
        }
        let actively_confirmed_by_sec = observations.iter().any(|obs| {
            obs.symbol == record.symbol
                && obs.exchange == record.exchange
                && Some(obs.cik.as_str()) == record.cik.as_deref()
                && obs.series_id.is_none()
                && obs.exchange_from_sec
        });
        if !actively_confirmed_by_sec {
            to_remove.insert(idx);
        }
    }
    if to_remove.is_empty() {
        return 0;
    }
    let mut idx = 0usize;
    map.records.retain(|_| {
        let keep = !to_remove.contains(&idx);
        idx += 1;
        keep
    });
    to_remove.len()
}

/// Clear `OverlappingAliasConflict` on any record whose primary + alias claims
/// no longer overlap any other record claiming the same `symbol` (across any
/// exchange, matching `reconcile_sec`'s symbol-level ambiguity check).
fn clear_non_overlapping_conflicts(map: &mut IdentityMap) -> usize {
    let mut claims_by_symbol: HashMap<String, Vec<(Option<NaiveDate>, Option<NaiveDate>, usize)>> =
        HashMap::new();
    for (idx, record) in map.records.iter().enumerate() {
        claims_by_symbol
            .entry(record.symbol.clone())
            .or_default()
            .push((record.effective_lower_bound(), record.valid_to, idx));
        for alias in record.aliases() {
            claims_by_symbol
                .entry(alias.symbol.clone())
                .or_default()
                .push((alias.valid_from, alias.valid_to, idx));
        }
    }

    let mut overlapping_indices = HashSet::new();
    for list in claims_by_symbol.values() {
        for i in 0..list.len() {
            for j in (i + 1)..list.len() {
                let (from_a, to_a, idx_a) = list[i];
                let (from_b, to_b, idx_b) = list[j];
                if idx_a != idx_b && ordered(from_a, to_b) && ordered(from_b, to_a) {
                    overlapping_indices.insert(idx_a);
                    overlapping_indices.insert(idx_b);
                }
            }
        }
    }

    let mut resolved = 0usize;
    for (idx, record) in map.records.iter_mut().enumerate() {
        if record.conflict_state == ConflictState::OverlappingAliasConflict
            && !overlapping_indices.contains(&idx)
        {
            record.conflict_state = ConflictState::None;
            resolved += 1;
        }
    }
    resolved
}

#[cfg(test)]
#[path = "identity_map/tests.rs"]
mod tests;
