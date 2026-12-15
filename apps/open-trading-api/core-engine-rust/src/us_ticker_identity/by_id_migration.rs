//! B#33(b) stage 3 offline `--us-identity-migrate` engine.
//!
//! `plan` is strictly read-only: it pins each real on-disk input coordinate, its
//! bytes and the result of `candle_provenance::verify` on that exact coordinate,
//! then writes only `PLAN.json`. `apply` re-acquires the owner lock, backs up the
//! previous generation, re-derives the approved destinations from those pinned
//! bytes and only publishes them after a full destination verify. `verify` is
//! read-only; `rollback` restores the backed-up generation byte for byte.
//!
//! The operation is offline: no EngineState, dotenv, network or ingestion worker
//! is started, and every path is checked for symlinks and parent escape.

use super::coords::{self, ParsedUsCoordinate, RowAttribution};
use super::identity_map::{
    AttributionGrade, ConflictState, IdentityMap, IdentityMapStore, IdentityRecord,
};
use super::security_key::UsSecurityKey;
use crate::candle_csv::{sha, Row};
use crate::candle_provenance::{self, Proof};
use crate::series_ledger_store::{Caps, StoreHandle};
use anyhow::{bail, ensure, Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

pub(crate) const COMMAND: &str = "--us-identity-migrate";
const SCHEMA_VERSION: u32 = 1;
const WORK_DIR: &str = "candle-store/_migrations/us-identity";
const STALE: &str = "plan_stale_after_wal_settlement";
const LEGACY_V0: &str = "legacy_v0";
/// Previous-generation auxiliary state preserved so rollback restores the whole
/// generation, not only the CSVs. Absent paths are simply not recorded.
const AUX_PATHS: &[&str] = &[
    "candle-store/_us_update.json",
    "candle-store/_us_period_update.json",
    "shared/candle-trash",
    "shared/collection-targets/us.json",
    "shared/provider-bad-rows",
];

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Destination {
    pub coordinate: String,
    pub rows: usize,
    pub output_sha256: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quarantine_reason: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct FileMigrationEntry {
    pub source_generation: String,
    pub source_coordinate: String,
    pub source_key: String,
    pub source_sha256: String,
    pub input_rows: usize,
    pub destinations: Vec<Destination>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct RowMapping {
    pub source_coordinate: String,
    pub input_row_ordinal: usize,
    pub content_hash: String,
    pub source_class: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dest_coordinate: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_row_ordinal: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quarantine_reason: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Plan {
    pub schema_version: u32,
    pub data_root: PathBuf,
    pub source_generation: String,
    pub target_generation: String,
    pub identity_map_revision: u64,
    pub identity_map_sha256: String,
    pub row_mapping_digest: String,
    pub plan_sha256: String,
    pub entries: Vec<FileMigrationEntry>,
    pub mappings: Vec<RowMapping>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct State {
    plan_sha256: String,
    step: u8,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Receipt {
    plan_sha256: String,
    state: String,
    target_generation: String,
    row_mapping_digest: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct BackupFile {
    coordinate: String,
    sha256: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct BackupManifest {
    identity_map_present: bool,
    marker_present: bool,
    files: Vec<BackupFile>,
}

struct InputFile {
    coordinate: String,
    generation: String,
    raw: String,
    rows: Vec<Row>,
    raw_lines: Vec<String>,
    parsed: ParsedUsCoordinate,
    period: String,
    source_key: String,
}

#[derive(Clone, Copy)]
enum SourceClass {
    VerifiedV2,
    RejectedV2,
    LegacyUnattributed,
}

impl SourceClass {
    fn code(self) -> &'static str {
        match self {
            Self::VerifiedV2 => "verified_v2",
            Self::RejectedV2 => "unverified_v2",
            Self::LegacyUnattributed => "legacy_unattributed",
        }
    }
}

enum Route {
    Dest {
        coordinate: String,
        source_proof_id: Option<String>,
    },
    Quarantine {
        reason: &'static str,
    },
}

struct PendingRow {
    mapping_index: usize,
    coordinate: String,
    row: Row,
    source_proof_id: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct QuarantineEntry {
    source_coordinate: String,
    input_row_ordinal: usize,
    content_hash: String,
    source_class: String,
    reason: String,
    raw_line: String,
}

struct Draft {
    mappings: Vec<RowMapping>,
    entries: Vec<FileMigrationEntry>,
    pending: Vec<PendingRow>,
    quarantine: Vec<QuarantineEntry>,
}

struct Assembly {
    mappings: Vec<RowMapping>,
    entries: Vec<FileMigrationEntry>,
    dest: BTreeMap<String, Vec<Row>>,
    /// new proof id -> original proof id; publications go through
    /// `candle_provenance::rebind_migrated_proof`.
    migrated: BTreeMap<String, String>,
    quarantine: Vec<QuarantineEntry>,
}

fn canonical<T: Serialize>(value: &T) -> Result<String> {
    Ok(serde_json::to_string(&serde_json::to_value(value)?)?)
}

fn digest<T: Serialize>(value: &T) -> Result<String> {
    Ok(sha(canonical(value)?.as_bytes()))
}

/// The approved-plan digest. Destination output hashes are recomputed by apply
/// and verify, so they are excluded only from this identity digest; every other
/// pin (root, generations, map digest, mappings, destinations/counts) is covered.
fn plan_digest(plan: &Plan) -> Result<String> {
    let mut view = plan.clone();
    view.plan_sha256.clear();
    for entry in &mut view.entries {
        for destination in &mut entry.destinations {
            destination.output_sha256.clear();
        }
    }
    digest(&view)
}

fn check_plan_digest(plan: &Plan) -> Result<()> {
    ensure!(
        plan.schema_version == SCHEMA_VERSION,
        "unsupported migration plan schema"
    );
    ensure!(
        plan_digest(plan)? == plan.plan_sha256,
        "migration plan digest mismatch"
    );
    Ok(())
}

fn workdir(root: &Path, plan_sha256: &str) -> PathBuf {
    root.join(WORK_DIR).join(plan_sha256)
}

fn backup_dir(workdir: &Path) -> PathBuf {
    workdir.join("backup")
}

fn backup_data_path(backup: &Path, coordinate: &str) -> PathBuf {
    backup.join("data").join(coordinate)
}

fn identity_map_file(root: &Path) -> PathBuf {
    coords::identity_dir(root.to_str().unwrap_or(""))
        .join("identity-map.json")
}

fn write_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    crate::backfill_util::create_parent(path)?;
    let tmp = path.with_extension(format!("{}.tmp", crate::candle_wal::tx_id()));
    crate::candle_wal::write_synced_with(&tmp, bytes, false)?;
    fs::rename(&tmp, path)?;
    crate::backfill_util::sync_parent(path)
}

fn ensure_clean(root: &Path, path: &Path) -> Result<()> {
    let relative = path
        .strip_prefix(root)
        .with_context(|| format!("migration path escapes data root: {}", path.display()))?;
    let mut cursor = root.to_path_buf();
    for part in relative.components() {
        ensure!(
            matches!(part, Component::Normal(_)),
            "invalid migration path component: {}",
            path.display()
        );
        cursor.push(part);
        match fs::symlink_metadata(&cursor) {
            Ok(meta) => ensure!(
                !meta.file_type().is_symlink(),
                "migration refuses symlink: {}",
                cursor.display()
            ),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => (),
            Err(error) => return Err(error.into()),
        }
    }
    Ok(())
}

fn safe_generation(generation: &str) -> bool {
    (1..=64).contains(&generation.len())
        && generation
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}

fn auto_target(source: &str) -> String {
    if source == LEGACY_V0 {
        return "generation-1".into();
    }
    source
        .strip_prefix("generation-")
        .and_then(|n| n.parse::<u64>().ok())
        .map(|n| format!("generation-{}", n.saturating_add(1)))
        .unwrap_or_else(|| "generation-next".into())
}

fn resolve_target(source: &str, requested: Option<&str>) -> Result<String> {
    let target = requested.map(str::to_owned).unwrap_or_else(|| auto_target(source));
    ensure!(safe_generation(&target), "unsafe target generation: {target}");
    ensure!(
        target != source,
        "target generation must differ from the source generation"
    );
    Ok(target)
}

fn valid_exchange(token: &str) -> bool {
    matches!(token, "NAS" | "NYS" | "AMS")
}

/// Legacy-store symbols that are not in the confirmed registry seed but whose
/// `shared/catalog/us/symbols.json` hints resolve to exactly one valid exchange.
/// Produced in memory only and deterministically ordered; ambiguous/unknown
/// exchanges are omitted so their rows keep failing closed into quarantine.
fn provisional_extras(
    root: &Path,
    coordinates: &[String],
    seed: &[IdentityRecord],
) -> Result<Vec<IdentityRecord>> {
    let root_s = root.to_str().context("migration root is not UTF-8")?;
    let universe = crate::us_candle_store::load_universe(root_s);
    let mut seen = BTreeSet::new();
    let mut extras = Vec::new();
    for coordinate in coordinates {
        let Some(ParsedUsCoordinate::Legacy { symbol, .. }) =
            coords::parse_us_coordinate(coordinate)
        else {
            continue;
        };
        if seed.iter().any(|record| claims_symbol(record, &symbol))
            || !seen.insert(symbol.clone())
        {
            continue;
        }
        let exchanges: BTreeSet<&str> = universe
            .iter()
            .filter(|hint| hint.symbol == symbol && valid_exchange(&hint.exchange))
            .map(|hint| hint.exchange.as_str())
            .collect();
        if exchanges.len() == 1 {
            extras.push(IdentityRecord::new(
                &symbol,
                exchanges.iter().next().expect("single exchange"),
                None,
                None,
                None,
                1,
            )?);
        }
    }
    Ok(extras)
}

/// `(records, revision, identity_map_sha256)` — `"absent"` when no map exists.
/// With no map on a legacy store the registry seed plus single-exchange
/// manifest hints are materialised in memory only.
fn load_plan_map(
    root: &Path,
    legacy: bool,
    coordinates: &[String],
) -> Result<(Vec<IdentityRecord>, u64, String)> {
    let path = identity_map_file(root);
    match fs::read(&path) {
        Ok(bytes) => {
            let store = IdentityMapStore::new(&coords::identity_dir(
                root.to_str().context("migration root is not UTF-8")?,
            ));
            let map = store.load()?;
            Ok((map.records().to_vec(), map.revision(), sha(&bytes)))
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            let seed = IdentityMap::seeded()?;
            let mut records = seed.records().to_vec();
            if legacy {
                records.extend(provisional_extras(root, coordinates, &records)?);
            }
            Ok((records, 1, "absent".into()))
        }
        Err(error) => Err(error.into()),
    }
}

fn scan_sources(root: &Path, layout: &coords::UsStoreLayout) -> Result<(String, Vec<String>)> {
    let mut coordinates = Vec::new();
    let (generation, base) = match layout {
        coords::UsStoreLayout::LegacyV0 => (LEGACY_V0.to_owned(), root.join("candle-store/us")),
        coords::UsStoreLayout::ByIdV1 { active_generation } => (
            active_generation.clone(),
            root.join("candle-store/us/by-id"),
        ),
        coords::UsStoreLayout::Empty => bail!("no US candle files found"),
    };
    let entries = match fs::read_dir(&base) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            bail!("no US candle files found")
        }
        Err(error) => return Err(error.into()),
    };
    for entry in entries {
        let entry = entry?;
        if !entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            continue;
        }
        let period = entry.file_name().to_string_lossy().into_owned();
        if period == "by-id" || period.starts_with('.') || !coords::valid_period(&period) {
            continue;
        }
        let mut files = Vec::new();
        for file in fs::read_dir(entry.path())? {
            let file = file?;
            if !file.file_type().is_ok_and(|kind| kind.is_file()) {
                continue;
            }
            let name = file.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') || !name.ends_with(".csv") {
                continue;
            }
            let coordinate = match layout {
                coords::UsStoreLayout::LegacyV0 => {
                    format!("candle-store/us/{period}/{name}")
                }
                _ => format!("candle-store/us/by-id/{period}/{name}"),
            };
            files.push(coordinate);
        }
        files.sort();
        coordinates.extend(files);
    }
    coordinates.sort();
    if coordinates.is_empty() {
        bail!("no US candle files found");
    }
    for coordinate in &coordinates {
        let path = root.join(coordinate);
        ensure_clean(root, &path)?;
        ensure!(
            crate::candle_wal::readable(&path),
            "recovery-conflict marker: {coordinate}"
        );
    }
    Ok((generation, coordinates))
}

/// Lenient row decode for migration input. Attributed rows are kept even when
/// their own `row_hash` is broken so the plan can quarantine them with the
/// exact `row_hash_mismatch` reason and preserve the original raw line. Fuel is
/// written through the strict `candle_csv` codec only.
fn parse_lenient(text: &str) -> Result<Row> {
    let fields: Vec<&str> = text.split(',').collect();
    if !matches!(fields.len(), 6 | 10) {
        bail!("invalid candle CSV shape");
    }
    let candle = crate::candle::Candle::new(
        fields[0].parse()?,
        fields[1].parse()?,
        fields[2].parse()?,
        fields[3].parse()?,
        fields[4].parse()?,
        fields[5].parse()?,
    );
    if fields.len() == 6 {
        return Ok(Row::legacy(candle));
    }
    let source = fields[6].to_owned();
    ensure!(
        matches!(source.as_str(), "ls" | "kis" | "legacy_unattributed"),
        "invalid candle source"
    );
    Ok(Row {
        candle,
        source,
        price_basis: fields[7].to_owned(),
        proof_id: fields[8].to_owned(),
        row_hash: fields[9].to_owned(),
    })
}

fn parse_input(coordinate: String, generation: &str, raw: String) -> Result<InputFile> {
    let parsed = coords::parse_us_coordinate(&coordinate)
        .with_context(|| format!("invalid US migration coordinate: {coordinate}"))?;
    let (period, source_key) = match &parsed {
        ParsedUsCoordinate::ById {
            period,
            security_key,
        } => (period.clone(), security_key.as_str().to_owned()),
        ParsedUsCoordinate::Legacy { period, symbol } => (period.clone(), symbol.clone()),
    };
    let mut rows = Vec::new();
    let mut raw_lines = Vec::new();
    for line in raw.split_inclusive('\n') {
        let text = line.trim_end_matches(['\r', '\n']);
        if text.trim().is_empty() {
            continue;
        }
        rows.push(parse_lenient(text)?);
        raw_lines.push(line.to_owned());
    }
    Ok(InputFile {
        coordinate,
        generation: generation.to_owned(),
        raw,
        rows,
        raw_lines,
        parsed,
        period,
        source_key,
    })
}

fn conflicting_ordinals(rows: &[Row]) -> BTreeSet<usize> {
    let mut by_time: BTreeMap<i64, Vec<usize>> = BTreeMap::new();
    for (ordinal, row) in rows.iter().enumerate() {
        by_time.entry(row.candle.ts).or_default().push(ordinal);
    }
    let mut out = BTreeSet::new();
    for ordinals in by_time.values() {
        let hashes: BTreeSet<String> = ordinals.iter().map(|i| rows[*i].content_hash()).collect();
        if hashes.len() > 1 {
            out.extend(ordinals.iter().copied());
        }
    }
    out
}

fn claims_symbol(record: &IdentityRecord, symbol: &str) -> bool {
    record.symbol == symbol
        || record
            .aliases()
            .iter()
            .any(|alias| alias.symbol == symbol)
}

fn candidates<'a>(records: &'a [IdentityRecord], input: &InputFile) -> Vec<&'a IdentityRecord> {
    match &input.parsed {
        // A `by-id` source file is keyed to one issued key, but a later proven
        // boundary can split its rows onto a registered `S_old` that shares the
        // ticker. Consider every record claiming the source record's symbol, not
        // just the source key itself.
        ParsedUsCoordinate::ById { security_key, .. } => {
            let Some(source) = records
                .iter()
                .find(|record| record.security_key() == security_key)
            else {
                return Vec::new();
            };
            let symbol = source.symbol.as_str();
            records
                .iter()
                .filter(|record| claims_symbol(record, symbol))
                .collect()
        }
        ParsedUsCoordinate::Legacy { symbol, .. } => records
            .iter()
            .filter(|record| claims_symbol(record, symbol))
            .collect(),
    }
}

fn by_id_coordinate(period: &str, key: &UsSecurityKey) -> Result<String> {
    coords::by_id_store_ref(period, key)
}

/// Pick the single proven record a row belongs to, or the exact quarantine
/// reason. `require_final` is set for `legacy_unattributed` rows (`proof_id`
/// must never be synthesized for a provisional life).
fn choose_keep(
    root: &str,
    candidates: &[&IdentityRecord],
    period: &str,
    row: &Row,
    require_final: bool,
) -> Result<std::result::Result<UsSecurityKey, &'static str>> {
    if candidates.is_empty() {
        return Ok(Err(if require_final {
            "legacy_unattributed_unproven_lifecycle"
        } else {
            "outside_proven_lifecycle"
        }));
    }
    if let Some(conflicted) = candidates
        .iter()
        .find(|record| record.conflict_state != ConflictState::None)
    {
        return Ok(Err(match conflicted.conflict_state {
            ConflictState::PendingBoundaryVerification => "pending_boundary_verification",
            _ => "conflict_pending_quarantined",
        }));
    }
    let mut keeps = Vec::new();
    let mut reasons = Vec::new();
    for record in candidates {
        match coords::classify_row_for_record(root, record, period, &row.candle)? {
            RowAttribution::Keep => keeps.push(*record),
            RowAttribution::Quarantine(reason) => reasons.push(reason.code()),
        }
    }
    if keeps.len() == 1 {
        let record = keeps[0];
        if require_final && record.grade != AttributionGrade::FinalProven {
            return Ok(Err("legacy_unattributed_unproven_lifecycle"));
        }
        return Ok(Ok(record.security_key().clone()));
    }
    if keeps.len() > 1 {
        return Ok(Err("ambiguous_lifecycle"));
    }
    // Record order must never decide the quarantine class for a multi-candidate
    // store, so the most specific reason wins by a fixed priority.
    const PRIORITY: &[&str] = &[
        "boundary_straddling_period_bar",
        "post_delisting_gap",
        "prior_lifecycle_unregistered_quarantined",
        "synthetic_flat_zero_volume",
        "non_trading_period_label",
        "outside_proven_lifecycle",
    ];
    let reason = PRIORITY
        .iter()
        .find(|reason| reasons.contains(reason))
        .copied()
        .unwrap_or("outside_proven_lifecycle");
    Ok(Err(reason))
}

/// Exact pre-apply failure reason for an attributed row, checked in the same
/// order the plan contract lists: row hash, proof/raw integrity, coordinate,
/// then content membership. No proof is ever created here.
fn classify_verify_failure(root: &str, coordinate: &str, row: &Row) -> Result<&'static str> {
    let expected = sha(format!("{}{}", row.content_hash(), row.proof_id).as_bytes());
    if row.row_hash != expected {
        return Ok("row_hash_mismatch");
    }
    let proof_path = candle_provenance::path(root, &row.proof_id);
    let bytes = match fs::read(&proof_path) {
        Ok(bytes) => bytes,
        Err(_) => return Ok("proof_corrupt_or_raw_missing"),
    };
    if sha(&bytes) != row.proof_id {
        return Ok("proof_corrupt_or_raw_missing");
    }
    let proof: Proof = match serde_json::from_slice(&bytes) {
        Ok(proof) => proof,
        Err(_) => return Ok("proof_corrupt_or_raw_missing"),
    };
    for page in &proof.provider_proofs {
        let expected_ref = format!(
            "candle-ingestion/provider-raw/{}.json",
            page.response_hash
        );
        if page.raw_response_ref != expected_ref {
            return Ok("proof_corrupt_or_raw_missing");
        }
        let raw = match fs::read(Path::new(root).join(&expected_ref)) {
            Ok(raw) => raw,
            Err(_) => return Ok("proof_corrupt_or_raw_missing"),
        };
        if sha(&raw) != page.response_hash {
            return Ok("proof_corrupt_or_raw_missing");
        }
    }
    if proof.coordinate != coordinate
        || proof.source != row.source
        || proof.price_basis != row.price_basis
    {
        return Ok("proof_coordinate_mismatch");
    }
    if !proof.row_content_hashes.contains(&row.content_hash()) {
        return Ok("row_absent_from_proof");
    }
    Ok("proof_corrupt_or_raw_missing")
}

fn classify_row(
    root: &str,
    records: &[IdentityRecord],
    input: &InputFile,
    row: &Row,
    duplicate_conflict: bool,
) -> Result<(SourceClass, Route)> {
    if row.source == "legacy_unattributed" {
        if duplicate_conflict {
            return Ok((
                SourceClass::LegacyUnattributed,
                Route::Quarantine {
                    reason: "conflicting_duplicate_timestamp",
                },
            ));
        }
        let candidates = candidates(records, input);
        let route = match choose_keep(root, &candidates, &input.period, row, true)? {
            Ok(key) => Route::Dest {
                coordinate: by_id_coordinate(&input.period, &key)?,
                source_proof_id: None,
            },
            Err(reason) => Route::Quarantine { reason },
        };
        return Ok((SourceClass::LegacyUnattributed, route));
    }
    if duplicate_conflict {
        return Ok((
            SourceClass::RejectedV2,
            Route::Quarantine {
                reason: "conflicting_duplicate_timestamp",
            },
        ));
    }
    if candle_provenance::verify(root, &input.coordinate, std::slice::from_ref(row)).is_err() {
        let reason = classify_verify_failure(root, &input.coordinate, row)?;
        return Ok((SourceClass::RejectedV2, Route::Quarantine { reason }));
    }
    let candidates = candidates(records, input);
    match choose_keep(root, &candidates, &input.period, row, false)? {
        Ok(key) => Ok((
            SourceClass::VerifiedV2,
            Route::Dest {
                coordinate: by_id_coordinate(&input.period, &key)?,
                source_proof_id: Some(row.proof_id.clone()),
            },
        )),
        // Provenance was already verified above; a lifecycle/boundary reason
        // here must not be conflated with a provenance-verification failure.
        Err(reason) => Ok((
            SourceClass::VerifiedV2,
            Route::Quarantine { reason },
        )),
    }
}

fn draft(root: &str, records: &[IdentityRecord], inputs: &[InputFile]) -> Result<Draft> {
    let mut mappings = Vec::new();
    let mut entries = Vec::new();
    let mut pending = Vec::new();
    let mut quarantine = Vec::new();
    for input in inputs {
        let conflicting = conflicting_ordinals(&input.rows);
        let mut dest_counts: BTreeMap<String, usize> = BTreeMap::new();
        let mut quarantine_counts: BTreeMap<String, usize> = BTreeMap::new();
        for (ordinal, (row, raw_line)) in input.rows.iter().zip(&input.raw_lines).enumerate() {
            let (class, route) =
                classify_row(root, records, input, row, conflicting.contains(&ordinal))?;
            let mapping_index = mappings.len();
            let mut mapping = RowMapping {
                source_coordinate: input.coordinate.clone(),
                input_row_ordinal: ordinal,
                content_hash: row.content_hash(),
                source_class: class.code().to_owned(),
                dest_coordinate: None,
                output_row_ordinal: None,
                quarantine_reason: None,
            };
            match route {
                Route::Dest {
                    coordinate,
                    source_proof_id,
                } => {
                    *dest_counts.entry(coordinate.clone()).or_insert(0) += 1;
                    pending.push(PendingRow {
                        mapping_index,
                        coordinate,
                        row: row.clone(),
                        source_proof_id,
                    });
                }
                Route::Quarantine { reason } => {
                    *quarantine_counts.entry(reason.to_owned()).or_insert(0) += 1;
                    mapping.quarantine_reason = Some(reason.to_owned());
                    quarantine.push(QuarantineEntry {
                        source_coordinate: input.coordinate.clone(),
                        input_row_ordinal: ordinal,
                        content_hash: row.content_hash(),
                        source_class: class.code().to_owned(),
                        reason: reason.to_owned(),
                        raw_line: raw_line.clone(),
                    });
                }
            }
            mappings.push(mapping);
        }
        let mut destinations = Vec::new();
        for (coordinate, rows) in dest_counts {
            destinations.push(Destination {
                coordinate,
                rows,
                output_sha256: String::new(),
                quarantine_reason: None,
            });
        }
        for (reason, rows) in quarantine_counts {
            destinations.push(Destination {
                coordinate: format!("quarantine/{reason}"),
                rows,
                output_sha256: String::new(),
                quarantine_reason: Some(reason),
            });
        }
        destinations.sort_by(|a, b| a.coordinate.cmp(&b.coordinate));
        entries.push(FileMigrationEntry {
            source_generation: input.generation.clone(),
            source_coordinate: input.coordinate.clone(),
            source_key: input.source_key.clone(),
            source_sha256: sha(input.raw.as_bytes()),
            input_rows: input.rows.len(),
            destinations,
        });
    }
    // Output ordinals depend only on routing order, not on the re-sealed proof
    // ids, so the full 1:1 mapping is pinned before the plan digest is taken.
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for pending in &pending {
        let ordinal = counts.entry(pending.coordinate.clone()).or_insert(0);
        mappings[pending.mapping_index].dest_coordinate = Some(pending.coordinate.clone());
        mappings[pending.mapping_index].output_row_ordinal = Some(*ordinal);
        *ordinal += 1;
    }
    Ok(Draft {
        mappings,
        entries,
        pending,
        quarantine,
    })
}

fn load_proof(root: &str, proof_id: &str, cache: &mut BTreeMap<String, Proof>) -> Result<Proof> {
    if let Some(proof) = cache.get(proof_id) {
        return Ok(proof.clone());
    }
    let bytes = fs::read(candle_provenance::path(root, proof_id))?;
    ensure!(sha(&bytes) == proof_id, "source proof_id mismatch");
    let proof: Proof = serde_json::from_slice(&bytes)?;
    cache.insert(proof_id.to_owned(), proof.clone());
    Ok(proof)
}

fn finalize(root: &str, draft: Draft, plan_sha256: &str) -> Result<Assembly> {
    let mut groups: BTreeMap<(String, Option<String>), Vec<usize>> = BTreeMap::new();
    for (index, pending) in draft.pending.iter().enumerate() {
        groups
            .entry((pending.coordinate.clone(), pending.source_proof_id.clone()))
            .or_default()
            .push(index);
    }
    let mut cache = BTreeMap::new();
    let mut proof_ids: BTreeMap<(String, Option<String>), String> = BTreeMap::new();
    let mut migrated = BTreeMap::new();
    for (key, indexes) in &groups {
        let Some(source_id) = &key.1 else {
            continue;
        };
        let source = load_proof(root, source_id, &mut cache)?;
        let hashes: Vec<String> = indexes
            .iter()
            .map(|index| draft.pending[*index].row.content_hash())
            .collect();
        let (new_id, _) =
            candle_provenance::migrated_proof(&source, source_id, &key.0, &hashes, plan_sha256)?;
        proof_ids.insert(key.clone(), new_id.clone());
        migrated.insert(new_id, source_id.clone());
    }

    let mut dest: BTreeMap<String, Vec<Row>> = BTreeMap::new();
    for pending in &draft.pending {
        let key = (pending.coordinate.clone(), pending.source_proof_id.clone());
        let row = match proof_ids.get(&key) {
            Some(new_id) => {
                let mut row = pending.row.clone();
                row.proof_id = new_id.clone();
                row.seal();
                row
            }
            // Legacy rows keep their six-column unattributed representation and
            // are never given a synthesized proof id.
            None => Row::legacy(pending.row.candle),
        };
        dest.entry(pending.coordinate.clone()).or_default().push(row);
    }

    let mut dest_sha: BTreeMap<String, String> = BTreeMap::new();
    for (coordinate, rows) in &dest {
        let bytes: String = rows.iter().map(Row::encode).collect();
        dest_sha.insert(coordinate.clone(), sha(bytes.as_bytes()));
    }
    let mut quarantine_buf: BTreeMap<(String, String), String> = BTreeMap::new();
    for entry in &draft.quarantine {
        quarantine_buf
            .entry((entry.source_coordinate.clone(), entry.reason.clone()))
            .or_default()
            .push_str(&entry.raw_line);
    }
    let mut quarantine_sha: BTreeMap<(String, String), String> = BTreeMap::new();
    for (key, buffer) in quarantine_buf {
        quarantine_sha.insert(key, sha(buffer.as_bytes()));
    }
    let mut entries = draft.entries;
    for entry in &mut entries {
        for destination in &mut entry.destinations {
            destination.output_sha256 = match &destination.quarantine_reason {
                Some(reason) => quarantine_sha
                    .get(&(entry.source_coordinate.clone(), reason.clone()))
                    .cloned()
                    .unwrap_or_default(),
                None => dest_sha
                    .get(&destination.coordinate)
                    .cloned()
                    .unwrap_or_default(),
            };
        }
    }
    Ok(Assembly {
        mappings: draft.mappings,
        entries,
        dest,
        migrated,
        quarantine: draft.quarantine,
    })
}

fn read_inputs(
    root: &Path,
    generation: &str,
    coordinates: &[String],
    from_backup: bool,
    backup: Option<&Path>,
) -> Result<Vec<InputFile>> {
    let mut inputs = Vec::with_capacity(coordinates.len());
    for coordinate in coordinates {
        let path = match backup {
            Some(backup) if from_backup => backup_data_path(backup, coordinate),
            _ => root
                .join(coordinate)
                .canonicalize()
                .unwrap_or_else(|_| root.join(coordinate)),
        };
        let raw = fs::read_to_string(&path)
            .with_context(|| format!("cannot read migration input: {}", path.display()))?;
        inputs.push(parse_input(coordinate.clone(), generation, raw)?);
    }
    Ok(inputs)
}

/// Read-only plan. Never mutates anything under `DATA_ROOT`.
pub(crate) fn plan(root: &Path, requested_target: Option<&str>) -> Result<Plan> {
    let root = root.canonicalize().context("migration data root")?;
    let root_s = root
        .to_str()
        .context("migration data root is not UTF-8")?
        .to_owned();
    let layout = coords::detect_layout(&root_s)?;
    let (source_generation, coordinates) = scan_sources(&root, &layout)?;
    let target_generation = resolve_target(&source_generation, requested_target)?;
    let legacy = matches!(layout, coords::UsStoreLayout::LegacyV0);
    let (records, revision, map_sha) = load_plan_map(&root, legacy, &coordinates)?;
    let inputs = read_inputs(&root, &source_generation, &coordinates, false, None)?;
    let draft = draft(&root_s, &records, &inputs)?;
    let row_mapping_digest = digest(&draft.mappings)?;
    let mut plan = Plan {
        schema_version: SCHEMA_VERSION,
        data_root: root,
        source_generation,
        target_generation,
        identity_map_revision: revision,
        identity_map_sha256: map_sha,
        row_mapping_digest,
        plan_sha256: String::new(),
        entries: draft.entries.clone(),
        mappings: draft.mappings.clone(),
    };
    plan.plan_sha256 = plan_digest(&plan)?;
    let assembly = finalize(&root_s, draft, &plan.plan_sha256)?;
    ensure!(
        assembly.mappings == plan.mappings,
        "migration plan mapping drift"
    );
    plan.entries = assembly.entries;
    Ok(plan)
}

fn read_state(dir: &Path, plan_sha256: &str) -> Result<u8> {
    let path = dir.join("state.json");
    match fs::read(&path) {
        Ok(bytes) => {
            let state: State = serde_json::from_slice(&bytes)?;
            ensure!(
                state.plan_sha256 == plan_sha256,
                "migration work directory belongs to another plan"
            );
            Ok(state.step)
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(0),
        Err(error) => Err(error.into()),
    }
}

fn receipt_matches(dir: &Path, plan: &Plan) -> Result<bool> {
    let bytes = match fs::read(dir.join("receipt.json")) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(error.into()),
    };
    let receipt: Receipt = serde_json::from_slice(&bytes)?;
    Ok(receipt.plan_sha256 == plan.plan_sha256
        && receipt.state == "activated"
        && receipt.row_mapping_digest == plan.row_mapping_digest)
}

fn write_state(dir: &Path, plan_sha256: &str, step: u8) -> Result<()> {
    let state = State {
        plan_sha256: plan_sha256.to_owned(),
        step,
    };
    write_atomic(&dir.join("state.json"), &serde_json::to_vec(&state)?)
}

fn staleness_check(root: &Path, plan: &Plan) -> Result<()> {
    let root_s = root.to_str().context("migration root is not UTF-8")?;
    let layout = coords::detect_layout(root_s)?;
    match (&layout, plan.source_generation.as_str()) {
        (coords::UsStoreLayout::LegacyV0, LEGACY_V0) => {}
        (
            coords::UsStoreLayout::ByIdV1 { active_generation },
            source,
        ) if active_generation == source => {}
        _ => bail!("{STALE}: layout changed since plan"),
    }
    let coordinates: Vec<String> = plan
        .entries
        .iter()
        .map(|entry| entry.source_coordinate.clone())
        .collect();
    // Settle any unresolved WAL before comparing the pinned bytes. Without a
    // live owner we cannot settle; a lingering WAL is then refused outright.
    let has_owner = StoreHandle::for_registered_root(root).is_ok();
    if has_owner {
        crate::candle_wal::recover_coordinates(root_s, &coordinates)?;
    }
    for entry in &plan.entries {
        let path = root.join(&entry.source_coordinate);
        ensure_clean(root, &path)?;
        let wal = crate::candle_wal::wal_path(root_s, &entry.source_coordinate);
        if wal.try_exists()? {
            ensure!(
                has_owner
                    && crate::candle_wal::is_committed(root_s, &entry.source_coordinate)?,
                "{STALE}: unsettled WAL for {}",
                entry.source_coordinate
            );
        }
        ensure!(
            crate::candle_wal::readable(&path),
            "{STALE}: recovery conflict for {}",
            entry.source_coordinate
        );
        let current = sha(&fs::read(&path)?);
        ensure!(
            current == entry.source_sha256,
            "{STALE}: {} changed since plan",
            entry.source_coordinate
        );
    }
    let legacy = plan.source_generation == LEGACY_V0;
    let (_, _, map_sha) = load_plan_map(root, legacy, &coordinates)?;
    ensure!(
        map_sha == plan.identity_map_sha256,
        "{STALE}: identity map changed since plan"
    );
    Ok(())
}

fn collect_files(root: &Path, relative: &Path, out: &mut Vec<PathBuf>) -> Result<()> {
    let path = root.join(relative);
    match fs::symlink_metadata(&path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.into()),
        Ok(meta) if meta.file_type().is_symlink() => {
            bail!("migration refuses symlink: {}", path.display())
        }
        Ok(meta) if meta.is_dir() => {
            let mut entries: Vec<_> = fs::read_dir(&path)?.collect::<Result<_, _>>()?;
            entries.sort_by_key(|entry| entry.file_name());
            for entry in entries {
                collect_files(root, &relative.join(entry.file_name()), out)?;
            }
            Ok(())
        }
        Ok(_) => {
            out.push(relative.to_path_buf());
            Ok(())
        }
    }
}

fn backup_generation(
    root: &Path,
    plan: &Plan,
    backup: &Path,
) -> Result<BackupManifest> {
    let map_path = identity_map_file(root);
    let identity_map_present = map_path.try_exists()?;
    if identity_map_present {
        let bytes = fs::read(&map_path)?;
        write_atomic(&backup.join("identity-map.json"), &bytes)?;
    }
    let marker = coords::layout_marker_path(root.to_str().context("migration root is not UTF-8")?);
    let marker_present = marker.try_exists()?;
    if marker_present {
        write_atomic(&backup.join("layout-marker.json"), &fs::read(&marker)?)?;
    }
    let mut files = Vec::with_capacity(plan.entries.len());
    for entry in &plan.entries {
        let path = root.join(&entry.source_coordinate);
        ensure_clean(root, &path)?;
        let bytes = fs::read(&path)?;
        ensure!(
            sha(&bytes) == entry.source_sha256,
            "{STALE}: {} changed during backup",
            entry.source_coordinate
        );
        write_atomic(&backup_data_path(backup, &entry.source_coordinate), &bytes)?;
        files.push(BackupFile {
            coordinate: entry.source_coordinate.clone(),
            sha256: entry.source_sha256.clone(),
        });
    }
    for relative in AUX_PATHS {
        let mut paths = Vec::new();
        collect_files(root, Path::new(relative), &mut paths)?;
        for path in paths {
            let coordinate = path.to_string_lossy().into_owned();
            let full = root.join(&path);
            ensure_clean(root, &full)?;
            let bytes = fs::read(&full)?;
            let sha256 = sha(&bytes);
            write_atomic(&backup_data_path(backup, &coordinate), &bytes)?;
            files.push(BackupFile { coordinate, sha256 });
        }
    }
    let manifest = BackupManifest {
        identity_map_present,
        marker_present,
        files,
    };
    write_atomic(&backup.join("manifest.json"), &serde_json::to_vec(&manifest)?)?;
    Ok(manifest)
}

fn ensure_map_for_apply(root: &Path, plan: &Plan, manifest: &BackupManifest) -> Result<()> {
    if manifest.identity_map_present {
        return Ok(());
    }
    let root_s = root.to_str().context("migration root is not UTF-8")?;
    let store = IdentityMapStore::new(&coords::identity_dir(root_s));
    store.initialize_from_registry()?;
    let coordinates: Vec<String> = plan
        .entries
        .iter()
        .map(|entry| entry.source_coordinate.clone())
        .collect();
    let seed = IdentityMap::seeded()?.records().to_vec();
    let extras = if plan.source_generation == LEGACY_V0 {
        provisional_extras(root, &coordinates, &seed)?
    } else {
        Vec::new()
    };
    let existing = store.load()?;
    for record in extras {
        // Registration is idempotent across an interrupted resume: a key that
        // already exists from an earlier attempt is left untouched.
        if existing.record(record.security_key()).is_none() {
            store.register(record)?;
        }
    }
    Ok(())
}

fn rebuild(root: &Path, plan: &Plan, backup: &Path) -> Result<Assembly> {
    let root_s = root.to_str().context("migration root is not UTF-8")?;
    let coordinates: Vec<String> = plan
        .entries
        .iter()
        .map(|entry| entry.source_coordinate.clone())
        .collect();
    let (records, _, _) = load_plan_map(root, plan.source_generation == LEGACY_V0, &coordinates)?;
    let inputs = read_inputs(
        root,
        &plan.source_generation,
        &coordinates,
        true,
        Some(backup),
    )?;
    let draft = draft(root_s, &records, &inputs)?;
    ensure!(
        draft.mappings == plan.mappings,
        "migration plan mapping differs from approved rows"
    );
    ensure!(
        digest(&draft.mappings)? == plan.row_mapping_digest,
        "migration plan row mapping digest mismatch"
    );
    let assembly = finalize(root_s, draft, &plan.plan_sha256)?;
    ensure!(
        assembly.entries == plan.entries,
        "migration plan destination pin mismatch"
    );
    Ok(assembly)
}

fn publish_destinations(
    root: &Path,
    plan: &Plan,
    assembly: &Assembly,
    dir: &Path,
) -> Result<()> {
    let root_s = root.to_str().context("migration root is not UTF-8")?;
    for (coordinate, rows) in &assembly.dest {
        let mut groups: BTreeMap<String, Vec<Row>> = BTreeMap::new();
        for row in rows {
            if row.source != "legacy_unattributed" {
                groups.entry(row.proof_id.clone()).or_default().push(row.clone());
            }
        }
        for (new_id, group) in groups {
            let source_id = assembly
                .migrated
                .get(&new_id)
                .context("migrated proof source pin missing")?;
            let rebound = candle_provenance::rebind_migrated_proof(
                root_s,
                source_id,
                coordinate,
                &group,
                &plan.plan_sha256,
            )?;
            ensure!(
                rebound.iter().all(|row| row.proof_id == new_id),
                "rebound proof id differs from the approved plan"
            );
        }
        // Stage and fsync under the migration work directory, then promote to
        // the final by-id coordinate atomically (same filesystem rename).
        let staged = dir.join("staged").join(coordinate);
        let bytes: String = rows.iter().map(Row::encode).collect();
        write_atomic(&staged, bytes.as_bytes())?;
        let path = root.join(coordinate);
        ensure_clean(root, &path)?;
        crate::backfill_util::create_parent(&path)?;
        fs::rename(&staged, &path)?;
        crate::backfill_util::sync_parent(&path)?;
    }
    // A `by-id -> generation_next` correction may leave a previous-generation
    // source file whose every row moved to another key or into quarantine. It is
    // backed up, so remove it from the live store (`rollback` restores it).
    if plan.source_generation != LEGACY_V0 {
        for entry in &plan.entries {
            if assembly.dest.contains_key(&entry.source_coordinate) {
                continue;
            }
            let path = root.join(&entry.source_coordinate);
            ensure_clean(root, &path)?;
            match fs::remove_file(&path) {
                Ok(()) => crate::backfill_util::sync_parent(&path)?,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(error.into()),
            }
        }
    }
    Ok(())
}

fn verify_destinations(root: &Path, plan: &Plan, assembly: &Assembly) -> Result<()> {
    let root_s = root.to_str().context("migration root is not UTF-8")?;
    for (coordinate, rows) in &assembly.dest {
        let path = root.join(coordinate);
        ensure_clean(root, &path)?;
        let stored = crate::candle_csv::read(&path)?;
        ensure!(&stored == rows, "destination rows differ: {coordinate}");
        candle_provenance::verify(root_s, coordinate, &stored)?;
        let mut migrated: BTreeSet<String> = BTreeSet::new();
        for row in &stored {
            if row.source == "legacy_unattributed" {
                ensure!(row.proof_id.is_empty(), "legacy row claims a proof");
                continue;
            }
            let proof = load_migrated_proof(root_s, &row.proof_id, plan, &mut migrated)?;
            ensure!(
                proof.coordinate == *coordinate,
                "migrated proof coordinate mismatch"
            );
        }
    }
    if plan.source_generation != LEGACY_V0 {
        for entry in &plan.entries {
            if assembly.dest.contains_key(&entry.source_coordinate) {
                continue;
            }
            ensure!(
                !root.join(&entry.source_coordinate).try_exists()?,
                "stale previous-generation by-id source remains: {}",
                entry.source_coordinate
            );
        }
    }
    Ok(())
}

fn load_migrated_proof(
    root: &str,
    proof_id: &str,
    plan: &Plan,
    seen: &mut BTreeSet<String>,
) -> Result<Proof> {
    let bytes = fs::read(candle_provenance::path(root, proof_id))?;
    ensure!(sha(&bytes) == proof_id, "migrated proof id mismatch");
    let proof: Proof = serde_json::from_slice(&bytes)?;
    ensure!(
        proof.migration_plan_sha256.as_deref() == Some(plan.plan_sha256.as_str()),
        "migrated proof plan mismatch"
    );
    let source_id = proof
        .migrated_from_proof_id
        .as_deref()
        .context("migrated proof lost its source pin")?;
    if seen.insert(source_id.to_owned()) {
        let source_bytes = fs::read(candle_provenance::path(root, source_id))?;
        ensure!(
            sha(&source_bytes) == source_id,
            "source proof id mismatch after migration"
        );
        let source: Proof = serde_json::from_slice(&source_bytes)?;
        for page in &source.provider_proofs {
            let expected = format!(
                "candle-ingestion/provider-raw/{}.json",
                page.response_hash
            );
            ensure!(
                page.raw_response_ref == expected,
                "source provider raw reference mismatch"
            );
            let raw = fs::read(Path::new(root).join(&expected))?;
            ensure!(
                sha(&raw) == page.response_hash,
                "source provider raw hash mismatch"
            );
        }
    }
    Ok(proof)
}

/// Apply the approved plan, resuming from the pinned backup after any of the
/// three interruption points. Re-running an activated plan is idempotent.
pub(crate) fn apply(
    root: &Path,
    plan: &Plan,
    mut checkpoint: impl FnMut(u8) -> Result<()>,
) -> Result<()> {
    check_plan_digest(plan)?;
    let root = root.canonicalize().context("migration data root")?;
    ensure!(root == plan.data_root, "migration root differs from plan");
    let root_s = root.to_str().context("migration root is not UTF-8")?;
    let dir = workdir(&root, &plan.plan_sha256);
    let backup = backup_dir(&dir);
    let state = read_state(&dir, &plan.plan_sha256)?;
    if state >= 3 {
        let assembly = rebuild(&root, plan, &backup)?;
        verify_destinations(&root, plan, &assembly)?;
        return Ok(());
    }
    if state == 0 {
        let backup_ready = backup.join("manifest.json").exists();
        let target_active = matches!(
            coords::detect_layout(root_s)?,
            coords::UsStoreLayout::ByIdV1 { active_generation }
                if active_generation == plan.target_generation
        );
        if target_active {
            // An activated generation is only idempotent when the durable
            // receipt and backup manifest both agree with this exact plan.
            ensure!(
                backup_ready && receipt_matches(&dir, plan)?,
                "{STALE}: already activated without a matching receipt"
            );
            let assembly = rebuild(&root, plan, &backup)?;
            return verify_destinations(&root, plan, &assembly);
        }
        if !backup_ready {
            staleness_check(&root, plan)?;
        }
    }
    if state < 1 {
        let manifest_path = backup.join("manifest.json");
        let manifest: BackupManifest = if manifest_path.exists() {
            serde_json::from_slice(&fs::read(&manifest_path)?)?
        } else {
            fs::create_dir_all(&backup)?;
            backup_generation(&root, plan, &backup)?
        };
        ensure_map_for_apply(&root, plan, &manifest)?;
        let assembly = rebuild(&root, plan, &backup)?;
        write_atomic(
            &dir.join("quarantine-ledger.json"),
            &serde_json::to_vec(&assembly.quarantine)?,
        )?;
        write_state(&dir, &plan.plan_sha256, 1)?;
        checkpoint(1)?;
    }
    if state < 2 {
        let assembly = rebuild(&root, plan, &backup)?;
        publish_destinations(&root, plan, &assembly, &dir)?;
        write_state(&dir, &plan.plan_sha256, 2)?;
        checkpoint(2)?;
    }
    let assembly = rebuild(&root, plan, &backup)?;
    let ledger = fs::read(dir.join("quarantine-ledger.json"))?;
    ensure!(
        ledger == serde_json::to_vec(&assembly.quarantine)?,
        "quarantine ledger mismatch"
    );
    verify_destinations(&root, plan, &assembly)?;
    checkpoint(3)?;
    coords::publish_layout_marker(root_s, &plan.target_generation)?;
    let receipt = Receipt {
        plan_sha256: plan.plan_sha256.clone(),
        state: "activated".into(),
        target_generation: plan.target_generation.clone(),
        row_mapping_digest: plan.row_mapping_digest.clone(),
    };
    write_atomic(&dir.join("receipt.json"), &serde_json::to_vec(&receipt)?)?;
    write_state(&dir, &plan.plan_sha256, 3)?;
    Ok(())
}

/// Read-only verification of an activated plan. Rebuilds the approved 1:1 row
/// mapping from the pinned backup and re-verifies every destination proof chain.
pub(crate) fn verify(root: &Path, plan: &Plan) -> Result<()> {
    check_plan_digest(plan)?;
    let root = root.canonicalize().context("migration data root")?;
    ensure!(root == plan.data_root, "migration root differs from plan");
    let root_s = root.to_str().context("migration root is not UTF-8")?;
    match coords::detect_layout(root_s)? {
        coords::UsStoreLayout::ByIdV1 { active_generation } => ensure!(
            active_generation == plan.target_generation,
            "active generation does not match plan target"
        ),
        _ => bail!("migration is not activated"),
    }
    let dir = workdir(&root, &plan.plan_sha256);
    let backup = backup_dir(&dir);
    let assembly = rebuild(&root, plan, &backup)?;
    ensure!(
        assembly.mappings == plan.mappings,
        "verified mapping differs from plan"
    );
    let ledger = fs::read(dir.join("quarantine-ledger.json"))?;
    ensure!(
        ledger == serde_json::to_vec(&assembly.quarantine)?,
        "quarantine ledger mismatch"
    );
    verify_destinations(&root, plan, &assembly)?;
    Ok(())
}

/// Restore the previous generation from the pinned backup. The original
/// `Proof`/`provider-raw` evidence is never deleted.
pub(crate) fn rollback(root: &Path, plan: &Plan) -> Result<()> {
    check_plan_digest(plan)?;
    let root = root.canonicalize().context("migration data root")?;
    ensure!(root == plan.data_root, "migration root differs from plan");
    let root_s = root.to_str().context("migration root is not UTF-8")?;
    let dir = workdir(&root, &plan.plan_sha256);
    let backup = backup_dir(&dir);
    let manifest: BackupManifest = serde_json::from_slice(
        &fs::read(backup.join("manifest.json")).context("migration backup manifest")?,
    )?;
    let backed: BTreeSet<&str> = manifest
        .files
        .iter()
        .map(|file| file.coordinate.as_str())
        .collect();

    // Remove destination files this plan created that did not exist before.
    for entry in &plan.entries {
        for destination in &entry.destinations {
            if destination.quarantine_reason.is_some() {
                continue;
            }
            if !backed.contains(destination.coordinate.as_str()) {
                let path = root.join(&destination.coordinate);
                ensure_clean(&root, &path)?;
                match fs::remove_file(&path) {
                    Ok(()) => crate::backfill_util::sync_parent(&path)?,
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                    Err(error) => return Err(error.into()),
                }
            }
        }
    }

    if plan.source_generation == LEGACY_V0 {
        coords::remove_layout_marker(root_s)?;
    } else if manifest.marker_present {
        let bytes = fs::read(backup.join("layout-marker.json"))?;
        write_atomic(&coords::layout_marker_path(root_s), &bytes)?;
    } else {
        coords::publish_layout_marker(root_s, &plan.source_generation)?;
    }

    let map_path = identity_map_file(&root);
    if manifest.identity_map_present {
        let bytes = fs::read(backup.join("identity-map.json"))?;
        write_atomic(&map_path, &bytes)?;
    } else {
        match fs::remove_file(&map_path) {
            Ok(()) => crate::backfill_util::sync_parent(&map_path)?,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
    }

    for file in &manifest.files {
        let source = backup_data_path(&backup, &file.coordinate);
        let bytes = fs::read(&source)?;
        ensure!(
            sha(&bytes) == file.sha256,
            "backup bytes for {} are corrupt",
            file.coordinate
        );
        let path = root.join(&file.coordinate);
        ensure_clean(&root, &path)?;
        write_atomic(&path, &bytes)?;
    }

    for entry in &plan.entries {
        let path = root.join(&entry.source_coordinate);
        ensure!(
            sha(&fs::read(&path)?) == entry.source_sha256,
            "rollback did not restore {}",
            entry.source_coordinate
        );
        let raw = fs::read_to_string(&path)?;
        let restored = parse_input(entry.source_coordinate.clone(), &plan.source_generation, raw)?;
        for row in &restored.rows {
            if row.source == "legacy_unattributed" {
                ensure!(row.proof_id.is_empty(), "legacy row claims a proof");
            }
        }
        // Rows the plan classified as `verified_v2` were pin-verified on this
        // exact source coordinate; a rollback must reproduce that proof or fail.
        for mapping in plan.mappings.iter().filter(|mapping| {
            mapping.source_coordinate == entry.source_coordinate
                && mapping.source_class == "verified_v2"
        }) {
            let row = restored
                .rows
                .get(mapping.input_row_ordinal)
                .with_context(|| {
                    format!(
                        "rollback row {} missing from {}",
                        mapping.input_row_ordinal, entry.source_coordinate
                    )
                })?;
            candle_provenance::verify(
                root_s,
                &entry.source_coordinate,
                std::slice::from_ref(row),
            )?;
        }
    }
    let layout = coords::detect_layout(root_s)?;
    if plan.source_generation == LEGACY_V0 {
        ensure!(
            layout == coords::UsStoreLayout::LegacyV0,
            "rollback did not restore the legacy layout"
        );
    } else {
        ensure!(
            matches!(&layout, coords::UsStoreLayout::ByIdV1 { active_generation } if active_generation == &plan.source_generation),
            "rollback did not restore the source generation"
        );
    }

    for name in ["state.json", "receipt.json"] {
        let path = dir.join(name);
        match fs::remove_file(&path) {
            Ok(()) => crate::backfill_util::sync_parent(&path)?,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
    }
    let staged = dir.join("staged");
    if staged.exists() {
        fs::remove_dir_all(&staged)?;
    }
    Ok(())
}

/// `--us-identity-migrate` CLI entry point. Opens the existing store owner so it
/// can never run beside a live writer, and starts no engine, dotenv or network.
pub(crate) fn run(args: &[String]) -> Result<()> {
    ensure!(
        !args.is_empty(),
        "usage: {COMMAND} plan DATA_ROOT PLAN.json [--generation NEXT] | apply|verify|rollback DATA_ROOT PLAN.json"
    );
    let command = args[0].as_str();
    let (root_arg, plan_arg, target) = match command {
        "plan" if args.len() == 3 => (&args[1], &args[2], None),
        "plan" if args.len() == 5 && args[3] == "--generation" => {
            (&args[1], &args[2], Some(args[4].as_str()))
        }
        "apply" | "verify" | "rollback" if args.len() == 3 => (&args[1], &args[2], None),
        _ => bail!(
            "usage: {COMMAND} plan DATA_ROOT PLAN.json [--generation NEXT] | apply|verify|rollback DATA_ROOT PLAN.json"
        ),
    };
    if command != "plan" && target.is_some() {
        bail!("{command} does not accept --generation");
    }
    let root = Path::new(root_arg);
    let plan_path = Path::new(plan_arg);
    let _owner = StoreHandle::open_existing_owner(
        root,
        &Caps::default(),
        Arc::new(crate::data_integrity_ledger::series_identity_for_store_ref),
    )?;
    match command {
        "plan" => {
            let plan = plan(root, target)?;
            let json = serde_json::to_string_pretty(&plan)?;
            candle_provenance::immutable(plan_path, &json)?;
            println!("{json}");
        }
        "apply" => {
            let plan: Plan = serde_json::from_slice(&fs::read(plan_path)?)?;
            apply(root, &plan, |_| Ok(()))?;
            println!(
                "{}",
                serde_json::json!({"status":"activated", "plan_sha256":plan.plan_sha256})
            );
        }
        "verify" => {
            let plan: Plan = serde_json::from_slice(&fs::read(plan_path)?)?;
            verify(root, &plan)?;
            println!(
                "{}",
                serde_json::json!({"status":"verified", "plan_sha256":plan.plan_sha256})
            );
        }
        "rollback" => {
            let plan: Plan = serde_json::from_slice(&fs::read(plan_path)?)?;
            rollback(root, &plan)?;
            println!(
                "{}",
                serde_json::json!({"status":"rolled_back", "source_generation":plan.source_generation})
            );
        }
        _ => unreachable!("command validated above"),
    }
    Ok(())
}

#[cfg(test)]
#[path = "by_id_migration/tests.rs"]
mod tests;
