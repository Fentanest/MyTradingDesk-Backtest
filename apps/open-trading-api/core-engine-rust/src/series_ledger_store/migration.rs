//! Offline physical-v2 migration. Import and resume write only a work-directory
//! candidate. Verify compares every logical coordinate and binds a durable
//! manifest. Activate installs one same-filesystem epoch and publishes ACTIVE;
//! export drains hot writers and emits a separate legacy-schema file. Source
//! parsing reuses the fingerprinted file handle and hashes parser-read bytes.

use super::{
    format::{
        self, decode_active, decode_coordinate, decode_logical_value, decode_page, decode_root,
        encode, logical_identity, projection_digest, ActiveV2, CoordinateEnvelopeV2, Identity,
        MetadataEntryV2, MetadataPageV2, MetadataRootV2, PageRefV2, ProjectionReceiptV2,
        StrictValueSeed,
    },
    owner::{IdentityResolver, StoreHandle, ToolExclusivePurpose},
    paths::{self, AtomicMode, Dir},
    reader::{self, ListingEntry},
    Caps, ErrorKind, Result, StoreError,
};
use crate::data_integrity_ledger::{ReconcileLimits, SeriesLedgerSeries, SeriesScanStats};
use anyhow::Context;
use serde::{
    de::{DeserializeSeed, IgnoredAny, MapAccess, SeqAccess, Visitor},
    Deserialize, Serialize,
};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
    fs::File,
    io::{BufReader, Read, Seek, SeekFrom, Write},
    os::unix::fs::MetadataExt,
    path::Path,
    time::{Duration, Instant},
};

#[cfg(test)]
use std::cell::Cell;

#[cfg(test)]
thread_local! {
    static TEST_FAIL_IMPORT_AFTER: Cell<Option<usize>> = const { Cell::new(None) };
    static TEST_FAIL_REDO_AFTER: Cell<Option<usize>> = const { Cell::new(None) };
    static TEST_FAULT_TERMINALIZE: Cell<bool> = const { Cell::new(false) };
    static TEST_SOURCE_MUTATION_BEFORE_PARSE: Cell<Option<TestSourceMutation>> = const { Cell::new(None) };
}

#[cfg(test)]
#[derive(Clone, Copy)]
enum TestSourceMutation {
    RetargetPath,
    RewriteBytes,
}

#[cfg(test)]
pub(crate) enum TestFault {
    ImportAfter(usize),
    RedoDeadlineAfter(usize),
    Terminalize,
    SourcePathRetargetBeforeParse,
    SourceBytesRewriteBeforeParse,
}

#[cfg(test)]
pub(crate) struct TestFaultGuard {
    import_after: Option<usize>,
    redo_after: Option<usize>,
    terminalize: bool,
    source_mutation: Option<TestSourceMutation>,
}

#[cfg(test)]
pub(crate) fn test_fault(fault: TestFault) -> TestFaultGuard {
    let import_after = TEST_FAIL_IMPORT_AFTER.with(Cell::get);
    let redo_after = TEST_FAIL_REDO_AFTER.with(Cell::get);
    let terminalize = TEST_FAULT_TERMINALIZE.with(Cell::get);
    let source_mutation = TEST_SOURCE_MUTATION_BEFORE_PARSE.with(Cell::get);
    match fault {
        TestFault::ImportAfter(value) => TEST_FAIL_IMPORT_AFTER.set(Some(value)),
        TestFault::RedoDeadlineAfter(value) => TEST_FAIL_REDO_AFTER.set(Some(value)),
        TestFault::Terminalize => TEST_FAULT_TERMINALIZE.set(true),
        TestFault::SourcePathRetargetBeforeParse => {
            TEST_SOURCE_MUTATION_BEFORE_PARSE.set(Some(TestSourceMutation::RetargetPath))
        }
        TestFault::SourceBytesRewriteBeforeParse => {
            TEST_SOURCE_MUTATION_BEFORE_PARSE.set(Some(TestSourceMutation::RewriteBytes))
        }
    }
    TestFaultGuard {
        import_after,
        redo_after,
        terminalize,
        source_mutation,
    }
}

#[cfg(test)]
impl Drop for TestFaultGuard {
    fn drop(&mut self) {
        TEST_FAIL_IMPORT_AFTER.set(self.import_after);
        TEST_FAIL_REDO_AFTER.set(self.redo_after);
        TEST_FAULT_TERMINALIZE.set(self.terminalize);
        TEST_SOURCE_MUTATION_BEFORE_PARSE.set(self.source_mutation);
    }
}

#[cfg(test)]
pub(crate) fn test_source_replacement(path: &Path) -> std::path::PathBuf {
    let mut replacement = path.as_os_str().to_os_string();
    replacement.push(".m2-parse-replacement");
    replacement.into()
}

fn fault_source_before_parse(_path: &Path) -> Result<()> {
    #[cfg(test)]
    if let Some(mutation) = TEST_SOURCE_MUTATION_BEFORE_PARSE.take() {
        let replacement = test_source_replacement(_path);
        match mutation {
            TestSourceMutation::RetargetPath => std::fs::rename(replacement, _path)
                .map_err(|error| StoreError::storage("injected source path retarget", error))?,
            TestSourceMutation::RewriteBytes => {
                let bytes = std::fs::read(replacement)
                    .map_err(|error| StoreError::storage("read injected source bytes", error))?;
                std::fs::write(_path, bytes)
                    .map_err(|error| StoreError::storage("inject source bytes", error))?;
            }
        }
    }
    Ok(())
}

fn fail_import_after() -> Option<usize> {
    #[cfg(test)]
    if let Some(value) = TEST_FAIL_IMPORT_AFTER.with(Cell::get) {
        return Some(value);
    }
    std::env::var("M2_FAIL_IMPORT_AFTER_COORDINATES")
        .ok()
        .and_then(|value| value.parse::<usize>().ok())
}

fn fail_redo_after() -> Option<usize> {
    #[cfg(test)]
    if let Some(value) = TEST_FAIL_REDO_AFTER.with(Cell::get) {
        return Some(value);
    }
    std::env::var("M2_FAIL_REDO_AFTER_TRANSACTIONS")
        .ok()
        .and_then(|value| value.parse::<usize>().ok())
}

fn fault_terminalize() -> bool {
    #[cfg(test)]
    if TEST_FAULT_TERMINALIZE.with(Cell::get) {
        return true;
    }
    std::env::var_os("M2_FAULT_TERMINALIZE").is_some()
}

const BOUNDARY_VERSION: u32 = 1;
const VERIFIED_VERSION: u32 = 1;

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct SourceFingerprint {
    pub path: String,
    pub sha256: String,
    pub bytes: u64,
    pub dev: u64,
    pub inode: u64,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Boundary {
    pub boundary_version: u32,
    pub migration_id: String,
    pub namespace: String,
    pub epoch: String,
    pub expected_head: String,
    pub source: SourceFingerprint,
    pub evidence_digest: String,
    pub caps: Caps,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Checkpoint {
    pub boundary_sha256: String,
    pub next_coordinate: usize,
    pub redo_next_recovery: usize,
    pub date_entries: usize,
    pub candidate_bytes: u64,
    pub candidate_files_and_directories: usize,
    pub complete: bool,
}

#[derive(Clone, Debug)]
struct RedoBinding {
    index: usize,
    coordinate: String,
    tx_id: String,
    new_sha: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct VerifiedManifest {
    pub verified_version: u32,
    pub status: String,
    pub migration_id: String,
    pub boundary_sha256: String,
    pub source_sha256: String,
    pub epoch: String,
    pub expected_head: String,
    pub caps_sha256: String,
    pub candidate_active_sha256: String,
    pub logical_digest: String,
    pub series: usize,
    pub date_entries: usize,
    pub listing_sha256_by_market: BTreeMap<String, String>,
    pub unsupported_prepared_abort: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct ActivationIntent {
    migration_id: String,
    boundary_sha256: String,
    verified_sha256: String,
    expected_active: Option<String>,
    target_active_sha256: String,
    epoch: String,
    epoch_installed: bool,
    active_published: bool,
    terminalized: bool,
}

#[derive(Clone, Debug)]
pub struct ImportRequest<'a> {
    pub data_root: &'a Path,
    pub work_dir: &'a Path,
    pub source: &'a Path,
    pub source_sha256: &'a str,
    pub migration_id: &'a str,
    pub expected_head: &'a str,
    pub caps: &'a Caps,
    pub deadline: Duration,
    pub resume: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct ImportSummary {
    pub epoch: String,
    pub series: usize,
    pub date_entries: usize,
    pub candidate_bytes: u64,
    pub resumed_from: usize,
    pub redo_resumed_from: usize,
}

#[derive(Clone, Debug, Serialize)]
pub struct ActivationSummary {
    pub epoch: String,
    pub active_sha256: String,
    pub recovered_publication: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct InspectSummary {
    pub active_state: String,
    pub active_sha256: Option<String>,
    pub epoch: Option<String>,
    pub candidates: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct LegacyHeader {
    pub schema_version: u32,
    pub reconciled_at: String,
    pub window_start: String,
    pub window_end: String,
    pub scan_complete: bool,
    pub stats: SeriesScanStats,
}

#[derive(Clone, Debug, Serialize)]
pub struct LogicalReadSummary {
    pub storage: String,
    pub active_sha256: Option<String>,
    pub epoch: Option<String>,
    pub header: LegacyHeader,
    pub selected_series: usize,
    pub missing_store_refs: Vec<String>,
}

fn invalid(detail: impl Into<String>) -> StoreError {
    StoreError::new(ErrorKind::InvalidFormat, detail)
}

fn capacity(detail: impl Into<String>) -> StoreError {
    StoreError::new(ErrorKind::CapacityExceeded, detail)
}

fn recovery_error(error: anyhow::Error) -> StoreError {
    match error.downcast::<StoreError>() {
        Ok(error) => error,
        Err(error) => invalid(error.to_string()),
    }
}

fn redo_deadline() -> anyhow::Error {
    StoreError::new(
        ErrorKind::StorageUnavailable,
        "private redo deadline exceeded",
    )
    .into()
}

fn validate_redo_result(
    envelope: &CoordinateEnvelopeV2,
    binding: &RedoBinding,
    epoch: &str,
) -> Result<()> {
    let identity = crate::data_integrity_ledger::series_identity_for_store_ref(&binding.coordinate)
        .ok_or_else(|| StoreError::new(ErrorKind::IdentityMismatch, "private redo store_ref"))?;
    let receipt = envelope.projection_receipt.as_ref().ok_or_else(|| {
        StoreError::new(
            ErrorKind::IdentityMismatch,
            "resumed private redo receipt missing",
        )
    })?;
    if envelope.ledger_epoch != epoch
        || envelope.logical.store_ref != binding.coordinate
        || logical_identity(&envelope.logical) != identity
        || receipt.tx_id != binding.tx_id
        || receipt.new_sha != binding.new_sha
        || receipt.ledger_epoch != epoch
        || receipt.projection_digest != projection_digest(&envelope.logical)?
    {
        return Err(StoreError::new(
            ErrorKind::IdentityMismatch,
            "resumed private redo result mismatch",
        ));
    }
    Ok(())
}

fn migration_component(value: &str) -> Result<()> {
    if value.is_empty()
        || value.len() > 128
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
    {
        return Err(StoreError::new(
            ErrorKind::InvalidPath,
            "migration-id must be 1..128 ASCII alnum/_/-",
        ));
    }
    Ok(())
}

fn relative(migration_id: &str, name: &str) -> String {
    format!("candidates/{migration_id}/{name}")
}

fn open_parent_file(path: &Path, uid: u32, write_create: bool) -> Result<(Dir, String, File)> {
    if !path.is_absolute() {
        return Err(StoreError::new(
            ErrorKind::InvalidPath,
            "external path must be absolute",
        ));
    }
    let parent_path = path
        .parent()
        .ok_or_else(|| StoreError::new(ErrorKind::InvalidPath, "external path parent"))?;
    let name = path
        .file_name()
        .and_then(|value| value.to_str())
        .ok_or_else(|| StoreError::new(ErrorKind::InvalidPath, "external filename"))?
        .to_owned();
    let parent = Dir::open_root(parent_path)?;
    let file = parent.regular(&name, uid, write_create)?;
    Ok((parent, name, file))
}

fn fingerprint_with_exact_bytes(
    path: &Path,
    caps: &Caps,
    exact_bytes: Option<u64>,
) -> Result<(SourceFingerprint, File)> {
    let uid = unsafe { libc::geteuid() };
    let (_, _, mut file) = open_parent_file(path, uid, false)?;
    let before = file
        .metadata()
        .map_err(|error| StoreError::storage("source fstat", error))?;
    if exact_bytes.is_some_and(|exact| before.len() != exact) {
        return Err(StoreError::new(
            ErrorKind::IdentityMismatch,
            "source-bound input cap must equal source byte length",
        ));
    }
    if before.len() > caps.max_input_bytes as u64 {
        return Err(capacity("source input byte cap"));
    }
    let mut hasher = Sha256::new();
    let mut bytes = 0u64;
    let mut block = [0u8; 64 * 1024];
    loop {
        let read = file
            .read(&mut block)
            .map_err(|error| StoreError::storage("source read", error))?;
        if read == 0 {
            break;
        }
        bytes = bytes
            .checked_add(read as u64)
            .ok_or_else(|| capacity("source length overflow"))?;
        if bytes > caps.max_input_bytes as u64 {
            return Err(capacity("source input byte cap"));
        }
        hasher.update(&block[..read]);
    }
    let after = file
        .metadata()
        .map_err(|error| StoreError::storage("source fstat", error))?;
    if before.dev() != after.dev()
        || before.ino() != after.ino()
        || before.len() != after.len()
        || before.mtime() != after.mtime()
        || before.mtime_nsec() != after.mtime_nsec()
        || before.len() != bytes
    {
        return Err(StoreError::new(
            ErrorKind::StorageUnavailable,
            "source changed while hashing",
        ));
    }
    file.seek(SeekFrom::Start(0))
        .map_err(|error| StoreError::storage("rewind fingerprinted source", error))?;
    Ok((
        SourceFingerprint {
            path: path.to_string_lossy().into_owned(),
            sha256: hex::encode(hasher.finalize()),
            bytes,
            dev: before.dev(),
            inode: before.ino(),
        },
        file,
    ))
}

fn fingerprint(path: &Path, caps: &Caps) -> Result<SourceFingerprint> {
    Ok(fingerprint_with_exact_bytes(path, caps, None)?.0)
}

pub(super) fn validate_source_bound_identity(
    caps: &Caps,
    actual_bytes: u64,
    actual_sha256: &str,
    expected_sha256: &str,
) -> Result<()> {
    if caps.max_input_bytes > Caps::default().max_input_bytes
        && actual_bytes != caps.max_input_bytes as u64
    {
        return Err(StoreError::new(
            ErrorKind::IdentityMismatch,
            "source-bound input cap must equal source byte length",
        ));
    }
    if !format::is_hex(expected_sha256, 64) || actual_sha256 != expected_sha256 {
        return Err(StoreError::new(
            ErrorKind::IdentityMismatch,
            "source sha256 mismatch",
        ));
    }
    Ok(())
}

fn open_source_fingerprint(
    path: &Path,
    caps: &Caps,
    expected_sha256: &str,
) -> Result<(SourceFingerprint, File)> {
    if !format::is_hex(expected_sha256, 64) {
        return Err(StoreError::new(
            ErrorKind::IdentityMismatch,
            "source sha256 mismatch",
        ));
    }
    let exact_bytes = (caps.max_input_bytes > Caps::default().max_input_bytes)
        .then_some(caps.max_input_bytes as u64);
    let (source, file) = fingerprint_with_exact_bytes(path, caps, exact_bytes)?;
    validate_source_bound_identity(caps, source.bytes, &source.sha256, expected_sha256)?;
    Ok((source, file))
}

fn source_fingerprint(
    path: &Path,
    caps: &Caps,
    expected_sha256: &str,
) -> Result<SourceFingerprint> {
    Ok(open_source_fingerprint(path, caps, expected_sha256)?.0)
}

fn checked_roots(data_root: &Path, work_dir: &Path, source: &Path) -> Result<(Dir, Dir)> {
    let data = Dir::open_root(data_root)?;
    let work = Dir::open_root(work_dir)?;
    if data.identity()? == work.identity()? {
        return Err(StoreError::new(
            ErrorKind::InvalidPath,
            "data-root and work-dir alias",
        ));
    }
    // Every component was opened no-follow before lexical normalization here.
    let data_canonical = std::fs::canonicalize(data_root)
        .map_err(|error| StoreError::storage("data-root canonical path", error))?;
    let work_canonical = std::fs::canonicalize(work_dir)
        .map_err(|error| StoreError::storage("work-dir canonical path", error))?;
    let source_canonical = std::fs::canonicalize(source)
        .map_err(|error| StoreError::storage("source canonical path", error))?;
    if data_canonical.starts_with(&work_canonical)
        || work_canonical.starts_with(&data_canonical)
        || source_canonical.starts_with(&work_canonical)
    {
        return Err(StoreError::new(
            ErrorKind::InvalidPath,
            "data/work/source nesting is not allowed",
        ));
    }
    Ok((data, work))
}

fn boundary_bytes(boundary: &Boundary) -> Result<Vec<u8>> {
    encode(boundary)
}

fn caps_sha(caps: &Caps) -> Result<String> {
    Ok(format::sha(&encode(caps)?))
}

fn read_json<T: for<'de> Deserialize<'de>>(
    dir: &Dir,
    path: &str,
    cap: usize,
    caps: &Caps,
) -> Result<(T, String)> {
    let raw = dir.read(path, unsafe { libc::geteuid() }, cap)?;
    let (value, _) = format::strict_value(&raw.bytes, caps.max_hot_transient_bytes)?;
    let typed = serde_json::from_value(value).map_err(|error| invalid(error.to_string()))?;
    Ok((typed, raw.sha256))
}

fn write_json(dir: &Dir, path: &str, value: &impl Serialize, cap: usize) -> Result<()> {
    let bytes = encode(value)?;
    if bytes.len() > cap {
        return Err(capacity(format!("manifest cap: {path}")));
    }
    dir.atomic_write(
        path,
        &bytes,
        unsafe { libc::geteuid() },
        AtomicMode::Replace,
        true,
    )?;
    Ok(())
}

fn immutable(dir: &Dir, path: &str, bytes: &[u8], cap: usize) -> Result<()> {
    if bytes.len() > cap {
        return Err(capacity(format!("candidate file cap: {path}")));
    }
    let uid = unsafe { libc::geteuid() };
    match dir.atomic_write(path, bytes, uid, AtomicMode::CreateOnly, true) {
        Ok(_) => Ok(()),
        Err(error)
            if error.io.as_ref().and_then(std::io::Error::raw_os_error) == Some(libc::EEXIST) =>
        {
            if dir.read(path, uid, cap)?.bytes == bytes {
                Ok(())
            } else {
                Err(StoreError::new(
                    ErrorKind::IdentityMismatch,
                    format!("candidate immutable collision: {path}"),
                ))
            }
        }
        Err(error) => Err(error),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StrictStats {
    files_discovered: usize,
    series_scanned: usize,
    bytes_read: u64,
    entries_written: usize,
    limits: StrictLimits,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StrictLimits {
    max_series: usize,
    max_bytes: u64,
    max_entries: usize,
    max_wall_seconds: u64,
}

impl From<StrictStats> for SeriesScanStats {
    fn from(value: StrictStats) -> Self {
        Self {
            files_discovered: value.files_discovered,
            series_scanned: value.series_scanned,
            bytes_read: value.bytes_read,
            entries_written: value.entries_written,
            limits: ReconcileLimits {
                max_series: value.limits.max_series,
                max_bytes: value.limits.max_bytes,
                max_entries: value.limits.max_entries,
                max_wall_seconds: value.limits.max_wall_seconds,
            },
        }
    }
}

struct SeriesSequenceSeed<'a> {
    caps: &'a Caps,
    callback: &'a mut dyn FnMut(usize, SeriesLedgerSeries) -> Result<()>,
    refs: &'a mut BTreeSet<String>,
    identities: &'a mut BTreeSet<Identity>,
    count: &'a mut usize,
    date_count: &'a mut usize,
    last_ref: &'a mut Option<String>,
}

impl<'de> DeserializeSeed<'de> for SeriesSequenceSeed<'_> {
    type Value = ();
    fn deserialize<D: serde::Deserializer<'de>>(
        self,
        deserializer: D,
    ) -> std::result::Result<(), D::Error> {
        deserializer.deserialize_seq(self)
    }
}

impl<'de> Visitor<'de> for SeriesSequenceSeed<'_> {
    type Value = ();
    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("legacy series array")
    }
    fn visit_seq<S: SeqAccess<'de>>(self, mut sequence: S) -> std::result::Result<(), S::Error> {
        while let Some(value) = sequence.next_element_seed(StrictValueSeed {
            limit: self.caps.max_hot_transient_bytes,
        })? {
            let series = decode_logical_value(value, self.caps).map_err(|error| {
                serde::de::Error::custom(format!("M2:{:?}:{}", error.kind, error))
            })?;
            let encoded = encode(&series).map_err(|error| {
                serde::de::Error::custom(format!("M2:{:?}:{}", error.kind, error))
            })?;
            if encoded.len() > self.caps.max_coordinate_bytes {
                return Err(serde::de::Error::custom(
                    "M2:CapacityExceeded:coordinate byte cap",
                ));
            }
            *self.count += 1;
            if *self.count > self.caps.max_series {
                return Err(serde::de::Error::custom("M2:CapacityExceeded:series cap"));
            }
            *self.date_count = self
                .date_count
                .checked_add(series.dates.len())
                .ok_or_else(|| serde::de::Error::custom("M2:CapacityExceeded:date count"))?;
            if *self.date_count > self.caps.max_date_entries {
                return Err(serde::de::Error::custom(
                    "M2:CapacityExceeded:date entries cap",
                ));
            }
            if !self.refs.insert(series.store_ref.clone()) {
                return Err(serde::de::Error::custom(
                    "M2:InvalidFormat:duplicate store_ref",
                ));
            }
            let identity = logical_identity(&series);
            if !self.identities.insert(identity) {
                return Err(serde::de::Error::custom(
                    "M2:InvalidFormat:duplicate identity",
                ));
            }
            // Logical coordinates are a keyed set. Production reconciliation
            // currently sorts store_ref, but import does not invent an ordering
            // requirement absent from schema v1.
            *self.last_ref = Some(series.store_ref.clone());
            (self.callback)(*self.count - 1, series).map_err(|error| {
                serde::de::Error::custom(format!("M2:{:?}:{}", error.kind, error))
            })?;
        }
        Ok(())
    }
}

struct LegacySeed<'a> {
    caps: &'a Caps,
    callback: &'a mut dyn FnMut(usize, SeriesLedgerSeries) -> Result<()>,
    series_count: &'a mut usize,
    date_count: &'a mut usize,
}

impl<'de> DeserializeSeed<'de> for LegacySeed<'_> {
    type Value = LegacyHeader;
    fn deserialize<D: serde::Deserializer<'de>>(
        self,
        deserializer: D,
    ) -> std::result::Result<LegacyHeader, D::Error> {
        deserializer.deserialize_map(self)
    }
}

impl<'de> Visitor<'de> for LegacySeed<'_> {
    type Value = LegacyHeader;
    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("strict legacy series ledger")
    }
    fn visit_map<M: MapAccess<'de>>(
        self,
        mut map: M,
    ) -> std::result::Result<LegacyHeader, M::Error> {
        let mut schema_version = None;
        let mut reconciled_at = None;
        let mut window_start = None;
        let mut window_end = None;
        let mut scan_complete = None;
        let mut stats = None;
        let mut series_seen = false;
        let mut refs = BTreeSet::new();
        let mut identities = BTreeSet::new();
        let mut last_ref = None;
        while let Some(key) = map.next_key::<String>()? {
            match key.as_str() {
                "schema_version" if schema_version.is_none() => {
                    schema_version = Some(map.next_value::<u32>()?)
                }
                "reconciled_at" if reconciled_at.is_none() => {
                    reconciled_at = Some(map.next_value::<String>()?)
                }
                "window_start" if window_start.is_none() => {
                    window_start = Some(map.next_value::<String>()?)
                }
                "window_end" if window_end.is_none() => {
                    window_end = Some(map.next_value::<String>()?)
                }
                "scan_complete" if scan_complete.is_none() => {
                    scan_complete = Some(map.next_value::<bool>()?)
                }
                "stats" if stats.is_none() => stats = Some(map.next_value::<StrictStats>()?),
                "series" if !series_seen => {
                    series_seen = true;
                    map.next_value_seed(SeriesSequenceSeed {
                        caps: self.caps,
                        callback: self.callback,
                        refs: &mut refs,
                        identities: &mut identities,
                        count: self.series_count,
                        date_count: self.date_count,
                        last_ref: &mut last_ref,
                    })?;
                }
                "schema_version" | "reconciled_at" | "window_start" | "window_end"
                | "scan_complete" | "stats" | "series" => {
                    return Err(serde::de::Error::custom(format!("duplicate field {key}")))
                }
                _ => {
                    map.next_value::<IgnoredAny>()?;
                    return Err(serde::de::Error::custom(format!("unknown field {key}")));
                }
            }
        }
        let schema_version =
            schema_version.ok_or_else(|| serde::de::Error::missing_field("schema_version"))?;
        if schema_version != 1 {
            return Err(serde::de::Error::custom("logical schema must be 1"));
        }
        if !series_seen {
            return Err(serde::de::Error::missing_field("series"));
        }
        Ok(LegacyHeader {
            schema_version,
            reconciled_at: reconciled_at
                .ok_or_else(|| serde::de::Error::missing_field("reconciled_at"))?,
            window_start: window_start
                .ok_or_else(|| serde::de::Error::missing_field("window_start"))?,
            window_end: window_end.ok_or_else(|| serde::de::Error::missing_field("window_end"))?,
            scan_complete: scan_complete
                .ok_or_else(|| serde::de::Error::missing_field("scan_complete"))?,
            stats: stats
                .ok_or_else(|| serde::de::Error::missing_field("stats"))?
                .into(),
        })
    }
}

struct HashingReader<R> {
    inner: R,
    hasher: Sha256,
    bytes: u64,
}

impl<R> HashingReader<R> {
    fn new(inner: R) -> Self {
        Self {
            inner,
            hasher: Sha256::new(),
            bytes: 0,
        }
    }

    fn finish(self) -> (R, u64, String) {
        (self.inner, self.bytes, hex::encode(self.hasher.finalize()))
    }
}

impl<R: Read> Read for HashingReader<R> {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        let read = self.inner.read(buffer)?;
        self.bytes = self
            .bytes
            .checked_add(read as u64)
            .ok_or_else(|| std::io::Error::other("parsed source length overflow"))?;
        self.hasher.update(&buffer[..read]);
        Ok(read)
    }
}

fn source_metadata(file: &File, detail: &str) -> Result<std::fs::Metadata> {
    file.metadata()
        .map_err(|error| StoreError::storage(detail, error))
}

fn ensure_source_identity(metadata: &std::fs::Metadata, source: &SourceFingerprint) -> Result<()> {
    if metadata.dev() != source.dev
        || metadata.ino() != source.inode
        || metadata.len() != source.bytes
    {
        return Err(StoreError::new(
            ErrorKind::IdentityMismatch,
            "parsed source dev/inode/length mismatch",
        ));
    }
    Ok(())
}

fn ensure_source_path_identity(path: &Path, source: &SourceFingerprint) -> Result<()> {
    let uid = unsafe { libc::geteuid() };
    let (_, _, file) = open_parent_file(path, uid, false)?;
    ensure_source_identity(&source_metadata(&file, "source path fstat")?, source)
}

fn stream_opened_legacy(
    path: &Path,
    file: File,
    source: &SourceFingerprint,
    caps: &Caps,
    callback: &mut dyn FnMut(usize, SeriesLedgerSeries) -> Result<()>,
) -> Result<(LegacyHeader, usize, usize)> {
    let before = source_metadata(&file, "parsed source fstat")?;
    ensure_source_identity(&before, source)?;
    ensure_source_path_identity(path, source)?;
    if before.len() > caps.max_input_bytes as u64 {
        return Err(capacity("source input cap"));
    }
    let mut series = 0usize;
    let mut dates = 0usize;
    let mut parsed = HashingReader::new(file.take(caps.max_input_bytes as u64 + 1));
    let header = {
        let mut deserializer =
            serde_json::Deserializer::from_reader(BufReader::with_capacity(64 * 1024, &mut parsed));
        let header = LegacySeed {
            caps,
            callback,
            series_count: &mut series,
            date_count: &mut dates,
        }
        .deserialize(&mut deserializer)
        .map_err(|error| {
            let message = error.to_string();
            if message.contains("CapacityExceeded") || message.contains("parse memory cap") {
                capacity(message)
            } else if message.contains("StorageUnavailable") {
                StoreError::new(ErrorKind::StorageUnavailable, message)
            } else {
                invalid(message)
            }
        })?;
        deserializer
            .end()
            .map_err(|error| invalid(error.to_string()))?;
        header
    };
    let (taken, parsed_bytes, parsed_sha256) = parsed.finish();
    let file = taken.into_inner();
    let after = source_metadata(&file, "parsed source fstat")?;
    if before.dev() != after.dev()
        || before.ino() != after.ino()
        || before.len() != after.len()
        || before.mtime() != after.mtime()
        || before.mtime_nsec() != after.mtime_nsec()
    {
        return Err(StoreError::new(
            ErrorKind::StorageUnavailable,
            "source changed while parsing",
        ));
    }
    ensure_source_identity(&after, source)?;
    ensure_source_path_identity(path, source)?;
    if parsed_bytes != source.bytes || parsed_sha256 != source.sha256 {
        return Err(StoreError::new(
            ErrorKind::IdentityMismatch,
            "parsed source bytes do not match fingerprint",
        ));
    }
    Ok((header, series, dates))
}

fn stream_legacy(
    path: &Path,
    caps: &Caps,
    callback: &mut dyn FnMut(usize, SeriesLedgerSeries) -> Result<()>,
) -> Result<(LegacyHeader, usize, usize)> {
    let (source, file) = fingerprint_with_exact_bytes(path, caps, None)?;
    stream_opened_legacy(path, file, &source, caps, callback)
}

fn evidence_digest(data_root: &Path, caps: &Caps) -> Result<String> {
    // Boundary only reads the bounded WAL directory inventory. It does not
    // repair, truncate, isolate, append, or visit unrelated candle payloads.
    let directory = data_root.join("candle-ingestion/wal");
    let mut material = Vec::<(String, u64, String)>::new();
    match Dir::open_root(&directory) {
        Ok(dir) => {
            for name in dir.names(caps.max_new_files_and_directories)? {
                if !(name.ends_with(".wal") || name.ends_with(".coordinate")) {
                    continue;
                }
                let raw = dir.read(&name, unsafe { libc::geteuid() }, caps.max_coordinate_bytes)?;
                material.push((name, raw.bytes.len() as u64, raw.sha256));
            }
        }
        Err(error) if error.is_not_found() => {}
        Err(error) => return Err(error),
    }
    Ok(format::sha(&encode(&material)?))
}

fn validate_boundary(request: &ImportRequest<'_>, boundary: &Boundary) -> Result<()> {
    if boundary.boundary_version != BOUNDARY_VERSION
        || boundary.migration_id != request.migration_id
        || boundary.namespace != paths::NAMESPACE
        || boundary.expected_head != request.expected_head
        || boundary.source.path != request.source.to_string_lossy()
        || boundary.source.sha256 != request.source_sha256
        || boundary.caps != *request.caps
    {
        return Err(StoreError::new(
            ErrorKind::IdentityMismatch,
            "resume boundary identity mismatch",
        ));
    }
    Ok(())
}

fn logical_digest_header(header: &LegacyHeader, series_digest: String) -> Result<String> {
    #[derive(Serialize)]
    struct Material<'a> {
        schema_version: u32,
        reconciled_at: &'a str,
        window_start: &'a str,
        window_end: &'a str,
        scan_complete: bool,
        stats: &'a SeriesScanStats,
        series_digest: String,
    }
    Ok(format::sha(&encode(&Material {
        schema_version: header.schema_version,
        reconciled_at: &header.reconciled_at,
        window_start: &header.window_start,
        window_end: &header.window_end,
        scan_complete: header.scan_complete,
        stats: &header.stats,
        series_digest,
    })?))
}

/// Migration re-projects WAL rows that the source already carries with their
/// calendar proof. A missing calendar would silently empty those proofs
/// (2026-09-23 m2k: 1.38 M entries), so migration commands fail closed.
fn migration_calendar<'a>(
    cell: &'a std::cell::OnceCell<crate::data_integrity_ledger::MarketCalendarLedger>,
    data_root: &Path,
) -> Result<&'a crate::data_integrity_ledger::MarketCalendarLedger> {
    if let Some(ledger) = cell.get() {
        return Ok(ledger);
    }
    let ledger =
        crate::data_integrity_ledger::load_market_calendar(data_root.to_string_lossy().as_ref())
            .map_err(|error| {
                StoreError::new(
                    ErrorKind::StorageUnavailable,
                    format!("market calendar required for WAL projection: {error:#}"),
                )
            })?;
    Ok(cell.get_or_init(|| ledger))
}

pub fn import_or_resume(request: &ImportRequest<'_>) -> Result<ImportSummary> {
    // One quiesced calendar serves every private redo projection (see
    // project_wal_coordinate_with_calendar).
    let redo_calendar = std::cell::OnceCell::new();
    migration_component(request.migration_id)?;
    if request.deadline.is_zero() {
        return Err(capacity("zero import deadline"));
    }
    let started = Instant::now();
    let (_data, work) = checked_roots(request.data_root, request.work_dir, request.source)?;
    let (source, source_file) =
        open_source_fingerprint(request.source, request.caps, request.source_sha256)?;
    let boundary_path = relative(request.migration_id, "boundary.json");
    let checkpoint_path = relative(request.migration_id, "checkpoint.json");
    let evidence = evidence_digest(request.data_root, request.caps)?;
    let epoch = format::sha(
        format!(
            "m2-series-ledger-v2\0{}\0{}\0{}",
            request.migration_id, source.sha256, evidence
        )
        .as_bytes(),
    );
    let proposed = Boundary {
        boundary_version: BOUNDARY_VERSION,
        migration_id: request.migration_id.to_owned(),
        namespace: paths::NAMESPACE.to_owned(),
        epoch: epoch.clone(),
        expected_head: request.expected_head.to_owned(),
        source: source.clone(),
        evidence_digest: evidence,
        caps: request.caps.clone(),
    };
    let boundary = if work.exists(&boundary_path)? {
        if !request.resume {
            return Err(StoreError::new(
                ErrorKind::IdentityMismatch,
                "candidate exists; use resume",
            ));
        }
        let existing: Boundary = read_json(
            &work,
            &boundary_path,
            request.caps.max_metadata_root_bytes,
            request.caps,
        )?
        .0;
        validate_boundary(request, &existing)?;
        if existing != proposed {
            return Err(StoreError::new(
                ErrorKind::IdentityMismatch,
                "source/evidence boundary changed",
            ));
        }
        existing
    } else {
        if request.resume {
            return Err(StoreError::new(
                ErrorKind::IdentityMismatch,
                "resume candidate is absent",
            ));
        }
        // All alias, fingerprint, hash and boundary checks precede first create.
        write_json(
            &work,
            &boundary_path,
            &proposed,
            request.caps.max_metadata_root_bytes,
        )?;
        proposed
    };
    let boundary_sha = format::sha(&boundary_bytes(&boundary)?);
    let mut checkpoint = if work.exists(&checkpoint_path)? {
        let value: Checkpoint = read_json(
            &work,
            &checkpoint_path,
            request.caps.max_metadata_root_bytes,
            request.caps,
        )?
        .0;
        if value.boundary_sha256 != boundary_sha {
            return Err(StoreError::new(
                ErrorKind::IdentityMismatch,
                "checkpoint boundary mismatch",
            ));
        }
        value
    } else {
        Checkpoint {
            boundary_sha256: boundary_sha.clone(),
            next_coordinate: 0,
            redo_next_recovery: 0,
            date_entries: 0,
            candidate_bytes: 0,
            candidate_files_and_directories: 0,
            complete: false,
        }
    };
    let resumed_from = checkpoint.next_coordinate;
    let redo_resumed_from = checkpoint.redo_next_recovery;
    if checkpoint.complete {
        return Ok(ImportSummary {
            epoch,
            series: checkpoint.next_coordinate,
            date_entries: checkpoint.date_entries,
            candidate_bytes: checkpoint.candidate_bytes,
            resumed_from,
            redo_resumed_from,
        });
    }
    let store_path = relative(request.migration_id, "store");
    let store = work.descend(&store_path, true)?;
    let mut redo_bindings = BTreeMap::<String, RedoBinding>::new();
    let mut recovery_count = 0usize;
    crate::candle_wal::for_each_migration_recovery(
        request.data_root.to_string_lossy().as_ref(),
        request.caps.max_input_bytes as u64,
        request.caps.max_series,
        |recovery| {
            if started.elapsed() > request.deadline {
                return Err(redo_deadline());
            }
            let index = recovery_count;
            recovery_count = recovery_count
                .checked_add(1)
                .context("private redo recovery count")?;
            if let crate::candle_wal::MigrationRecovery::Committed(plan) = recovery {
                if index <= checkpoint.redo_next_recovery {
                    let binding = RedoBinding {
                        index,
                        coordinate: plan.coordinate.clone(),
                        tx_id: plan.tx_id,
                        new_sha: plan.new_sha,
                    };
                    if redo_bindings
                        .insert(binding.coordinate.clone(), binding)
                        .is_some()
                    {
                        anyhow::bail!("duplicate private redo coordinate");
                    }
                }
            }
            Ok(())
        },
    )
    .map_err(recovery_error)?;
    if checkpoint.redo_next_recovery > recovery_count {
        return Err(StoreError::new(
            ErrorKind::IdentityMismatch,
            "private redo checkpoint exceeds recovery boundary",
        ));
    }
    let mut buckets: Vec<Vec<MetadataEntryV2>> = (0..256).map(|_| Vec::new()).collect();
    let fail_after = fail_import_after();
    let mut candidate_bytes = 0u64;
    let mut series_hasher = Sha256::new();
    let mut source_date_counts = BTreeMap::<String, usize>::new();
    let mut callback = |index: usize, series: SeriesLedgerSeries| -> Result<()> {
        if started.elapsed() > request.deadline {
            return Err(StoreError::new(
                ErrorKind::StorageUnavailable,
                "import deadline exceeded",
            ));
        }
        let identity =
            crate::data_integrity_ledger::series_identity_for_store_ref(&series.store_ref)
                .ok_or_else(|| StoreError::new(ErrorKind::IdentityMismatch, "source store_ref"))?;
        if identity != logical_identity(&series) {
            return Err(StoreError::new(
                ErrorKind::IdentityMismatch,
                "source logical identity/store_ref mismatch",
            ));
        }
        let logical_bytes = encode(&series)?;
        series_hasher.update((logical_bytes.len() as u64).to_be_bytes());
        series_hasher.update(&logical_bytes);
        let payload_path = paths::payload_ref(&boundary.epoch, &series.store_ref);
        let original_envelope = CoordinateEnvelopeV2 {
            physical_format_version: 2,
            ledger_epoch: boundary.epoch.clone(),
            logical: series.clone(),
            projection_receipt: None,
        };
        let bytes = encode(&original_envelope)?;
        candidate_bytes = candidate_bytes
            .checked_add(bytes.len() as u64)
            .ok_or_else(|| capacity("candidate byte overflow"))?;
        if candidate_bytes > request.caps.max_scratch_bytes {
            return Err(capacity("candidate scratch byte cap"));
        }
        let mut metadata_series = series.clone();
        if index < resumed_from {
            let existing = store.read(
                &payload_path,
                unsafe { libc::geteuid() },
                request.caps.max_coordinate_bytes,
            )?;
            if let Some(binding) = redo_bindings.get(&series.store_ref) {
                let (resumed_envelope, _) = decode_coordinate(&existing.bytes, request.caps)?;
                let redo_is_durable = binding.index < checkpoint.redo_next_recovery
                    || resumed_envelope.projection_receipt.is_some();
                if redo_is_durable {
                    validate_redo_result(&resumed_envelope, binding, &boundary.epoch)?;
                    metadata_series = resumed_envelope.logical;
                } else if existing.bytes != bytes {
                    return Err(StoreError::new(
                        ErrorKind::IdentityMismatch,
                        "resume coordinate bytes changed before private redo",
                    ));
                }
            } else if existing.bytes != bytes {
                return Err(StoreError::new(
                    ErrorKind::IdentityMismatch,
                    "resume coordinate bytes changed",
                ));
            }
        } else {
            immutable(
                &store,
                &payload_path,
                &bytes,
                request.caps.max_coordinate_bytes,
            )?;
            checkpoint.next_coordinate = index + 1;
            checkpoint.date_entries = checkpoint
                .date_entries
                .checked_add(series.dates.len())
                .ok_or_else(|| capacity("checkpoint date count"))?;
            checkpoint.candidate_bytes = candidate_bytes;
            checkpoint.candidate_files_and_directories = index + 1 + 5;
            if checkpoint.candidate_files_and_directories
                > request.caps.max_new_files_and_directories
            {
                return Err(capacity("candidate file/directory cap"));
            }
            write_json(
                &work,
                &checkpoint_path,
                &checkpoint,
                request.caps.max_metadata_root_bytes,
            )?;
            if fail_after == Some(index + 1) {
                return Err(StoreError::storage(
                    "injected import interruption",
                    std::io::Error::from_raw_os_error(libc::EINTR),
                ));
            }
        }
        if source_date_counts
            .insert(series.store_ref.clone(), series.dates.len())
            .is_some()
        {
            return Err(StoreError::new(
                ErrorKind::IdentityMismatch,
                "duplicate source coordinate",
            ));
        }
        let bucket = usize::from_str_radix(&format::sha(series.store_ref.as_bytes())[..2], 16)
            .map_err(|_| invalid("source bucket"))?;
        buckets[bucket].push(MetadataEntryV2::from_logical(
            &metadata_series,
            payload_path,
        ));
        Ok(())
    };
    fault_source_before_parse(request.source)?;
    let (header, series_count, date_entries) = stream_opened_legacy(
        request.source,
        source_file,
        &source,
        request.caps,
        &mut callback,
    )?;
    // Private redo is still private: canonical/proof/WAL are read only and no
    // terminal record is appended. Each recovery item advances a durable cursor
    // only after its replacement is durable. Resume validates cursor-covered
    // envelopes by their receipt/result instead of comparing them to old bytes.
    let mut recovered_series = series_count;
    let mut recovered_dates = date_entries;
    let mut recovered_transactions = 0usize;
    let mut prepared_abort = false;
    let mut recovery_index = 0usize;
    crate::candle_wal::for_each_migration_recovery(
        request.data_root.to_string_lossy().as_ref(),
        request.caps.max_input_bytes as u64,
        request.caps.max_series,
        |recovery| {
            if started.elapsed() > request.deadline {
                return Err(redo_deadline());
            }
            let index = recovery_index;
            if index > checkpoint.redo_next_recovery {
                return Err(anyhow::anyhow!("private redo checkpoint gap"));
            }
            match recovery {
                crate::candle_wal::MigrationRecovery::PreparedAbort { .. } => {
                    prepared_abort = true;
                }
                crate::candle_wal::MigrationRecovery::Committed(plan) => {
                    let payload_path = paths::payload_ref(&boundary.epoch, &plan.coordinate);
                    let binding = RedoBinding {
                        index,
                        coordinate: plan.coordinate.clone(),
                        tx_id: plan.tx_id.clone(),
                        new_sha: plan.new_sha.clone(),
                    };
                    let existing = match store.read(
                        &payload_path,
                        unsafe { libc::geteuid() },
                        request.caps.max_coordinate_bytes,
                    ) {
                        Ok(raw) => {
                            Some((decode_coordinate(&raw.bytes, request.caps)?.0, raw.bytes))
                        }
                        Err(error) if error.is_not_found() => None,
                        Err(error) => return Err(error.into()),
                    };
                    let already_replaced = existing
                        .as_ref()
                        .is_some_and(|(envelope, _)| envelope.projection_receipt.is_some());
                    let projected = if already_replaced {
                        let (envelope, _) = existing.as_ref().expect("checked existing envelope");
                        if index > checkpoint.redo_next_recovery {
                            return Err(anyhow::anyhow!("out-of-order private redo result"));
                        }
                        validate_redo_result(envelope, &binding, &boundary.epoch)?;
                        envelope.logical.clone()
                    } else {
                        if index < checkpoint.redo_next_recovery {
                            return Err(anyhow::anyhow!(StoreError::new(
                                ErrorKind::IdentityMismatch,
                                "checkpointed private redo result is absent",
                            )));
                        }
                        crate::data_integrity_ledger::project_wal_image_with_calendar(
                            request.data_root.to_string_lossy().as_ref(),
                            &plan.coordinate,
                            existing
                                .as_ref()
                                .map(|(envelope, _)| envelope.logical.clone()),
                            &plan.rows,
                            None,
                            migration_calendar(&redo_calendar, request.data_root)?,
                            plan.replace_image,
                        )?
                    };
                    let resolver_identity =
                        crate::data_integrity_ledger::series_identity_for_store_ref(
                            &plan.coordinate,
                        )
                        .ok_or_else(|| anyhow::anyhow!("private redo store_ref"))?;
                    if logical_identity(&projected) != resolver_identity {
                        return Err(anyhow::anyhow!("private redo identity mismatch"));
                    }
                    let digest = projection_digest(&projected)?;
                    let envelope = CoordinateEnvelopeV2 {
                        physical_format_version: 2,
                        ledger_epoch: boundary.epoch.clone(),
                        logical: projected.clone(),
                        projection_receipt: Some(ProjectionReceiptV2 {
                            tx_id: plan.tx_id,
                            new_sha: plan.new_sha,
                            projection_digest: digest,
                            ledger_epoch: boundary.epoch.clone(),
                        }),
                    };
                    let bytes = encode(&envelope)?;
                    if already_replaced {
                        if existing.as_ref().expect("checked redo result").1 != bytes {
                            return Err(anyhow::anyhow!(StoreError::new(
                                ErrorKind::IdentityMismatch,
                                "resumed private redo bytes mismatch",
                            )));
                        }
                    } else if existing.is_some() {
                        store.atomic_write(
                            &payload_path,
                            &bytes,
                            unsafe { libc::geteuid() },
                            AtomicMode::Replace,
                            false,
                        )?;
                    } else {
                        immutable(
                            &store,
                            &payload_path,
                            &bytes,
                            request.caps.max_coordinate_bytes,
                        )?;
                    }
                    let source_dates = source_date_counts.get(&plan.coordinate).copied();
                    if source_dates.is_none() {
                        let bucket = usize::from_str_radix(
                            &format::sha(plan.coordinate.as_bytes())[..2],
                            16,
                        )?;
                        if buckets[bucket]
                            .iter()
                            .any(|entry| entry.identity() == resolver_identity)
                        {
                            return Err(anyhow::anyhow!("private redo identity collision"));
                        }
                        buckets[bucket]
                            .push(MetadataEntryV2::from_logical(&projected, payload_path));
                        recovered_series += 1;
                    }
                    recovered_dates = recovered_dates
                        .checked_sub(source_dates.unwrap_or(0))
                        .and_then(|value| value.checked_add(projected.dates.len()))
                        .ok_or_else(|| anyhow::anyhow!("private redo date count"))?;
                    if recovered_series > request.caps.max_series
                        || recovered_dates > request.caps.max_date_entries
                    {
                        return Err(anyhow::anyhow!("private redo cap"));
                    }
                    candidate_bytes = candidate_bytes
                        .checked_add(bytes.len() as u64)
                        .ok_or_else(|| anyhow::anyhow!("private redo scratch"))?;
                    recovered_transactions += 1;
                }
            }
            recovery_index = recovery_index
                .checked_add(1)
                .context("private redo recovery cursor")?;
            checkpoint.redo_next_recovery = recovery_index;
            checkpoint.candidate_bytes = candidate_bytes;
            checkpoint.candidate_files_and_directories = recovered_series + 5;
            if checkpoint.candidate_files_and_directories
                > request.caps.max_new_files_and_directories
            {
                return Err(anyhow::anyhow!(capacity("candidate file/directory cap",)));
            }
            write_json(
                &work,
                &checkpoint_path,
                &checkpoint,
                request.caps.max_metadata_root_bytes,
            )?;
            if fail_redo_after() == Some(recovered_transactions)
                || started.elapsed() > request.deadline
            {
                return Err(redo_deadline());
            }
            Ok(())
        },
    )
    .map_err(recovery_error)?;
    if recovery_index != recovery_count || checkpoint.redo_next_recovery != recovery_count {
        return Err(StoreError::new(
            ErrorKind::IdentityMismatch,
            "private redo recovery boundary changed",
        ));
    }
    write_json(
        &work,
        &relative(request.migration_id, "private-redo.json"),
        &serde_json::json!({
            "boundary_sha256":boundary_sha,
            "transactions":recovered_transactions,
            "unsupported_prepared_abort":prepared_abort,
            "imported_series":series_count,
            "recovered_series":recovered_series,
            "imported_date_entries":date_entries,
            "recovered_date_entries":recovered_dates
        }),
        request.caps.max_metadata_root_bytes,
    )?;
    let mut pages = Vec::with_capacity(256);
    for (index, entries) in buckets.iter_mut().enumerate() {
        entries.sort_by(|left, right| left.store_ref.cmp(&right.store_ref));
        let bucket = format!("{index:02x}");
        let page = MetadataPageV2 {
            physical_format_version: 2,
            ledger_epoch: boundary.epoch.clone(),
            bucket: bucket.clone(),
            entries: std::mem::take(entries),
        };
        let bytes = encode(&page)?;
        let sha = format::sha(&bytes);
        let path = paths::page_ref(&boundary.epoch, &bucket, &sha);
        immutable(&store, &path, &bytes, request.caps.max_metadata_page_bytes)?;
        candidate_bytes = candidate_bytes
            .checked_add(bytes.len() as u64)
            .ok_or_else(|| capacity("candidate bytes"))?;
        pages.push(PageRefV2 {
            bucket,
            path,
            sha256: sha,
        });
    }
    let root = MetadataRootV2 {
        physical_format_version: 2,
        ledger_epoch: boundary.epoch.clone(),
        metadata_generation: 1,
        logical_schema_version: header.schema_version,
        reconciled_at: header.reconciled_at.clone(),
        window_start: header.window_start.clone(),
        window_end: header.window_end.clone(),
        scan_complete: header.scan_complete,
        stats: header.stats.clone(),
        pages,
    };
    let root_bytes = encode(&root)?;
    let root_path = paths::root_ref(&boundary.epoch, 1);
    immutable(
        &store,
        &root_path,
        &root_bytes,
        request.caps.max_metadata_root_bytes,
    )?;
    let active = ActiveV2 {
        physical_format_version: 2,
        ledger_epoch: boundary.epoch.clone(),
        metadata_generation: 1,
        metadata_root_ref: root_path,
        metadata_root_sha256: format::sha(&root_bytes),
        migration_id: request.migration_id.to_owned(),
    };
    let active_bytes = encode(&active)?;
    immutable(
        &store,
        "ACTIVE.json",
        &active_bytes,
        request.caps.max_metadata_root_bytes,
    )?;
    candidate_bytes = candidate_bytes
        .checked_add(root_bytes.len() as u64 + active_bytes.len() as u64)
        .ok_or_else(|| capacity("candidate bytes"))?;
    if candidate_bytes > request.caps.max_scratch_bytes {
        return Err(capacity("candidate scratch byte cap"));
    }
    checkpoint.next_coordinate = series_count;
    checkpoint.date_entries = date_entries;
    checkpoint.candidate_bytes = candidate_bytes;
    checkpoint.candidate_files_and_directories = recovered_series + 256 + 9;
    if checkpoint.candidate_files_and_directories > request.caps.max_new_files_and_directories {
        return Err(capacity("candidate file/directory cap"));
    }
    checkpoint.complete = true;
    write_json(
        &work,
        &checkpoint_path,
        &checkpoint,
        request.caps.max_metadata_root_bytes,
    )?;
    let digest = logical_digest_header(&header, hex::encode(series_hasher.finalize()))?;
    write_json(
        &work,
        &relative(request.migration_id, "import-digest.json"),
        &serde_json::json!({
            "boundary_sha256":boundary_sha,
            "logical_digest":digest,
            "series":series_count,
            "date_entries":date_entries,
            "recovered_series":recovered_series,
            "recovered_date_entries":recovered_dates,
            "unsupported_prepared_abort":prepared_abort
        }),
        request.caps.max_metadata_root_bytes,
    )?;
    Ok(ImportSummary {
        epoch,
        series: recovered_series,
        date_entries: recovered_dates,
        candidate_bytes,
        resumed_from,
        redo_resumed_from,
    })
}

fn load_candidate(
    store: &Dir,
    caps: &Caps,
) -> Result<(ActiveV2, MetadataRootV2, Vec<MetadataPageV2>, String)> {
    let active_raw = store.read(
        "ACTIVE.json",
        unsafe { libc::geteuid() },
        caps.max_metadata_root_bytes,
    )?;
    let (active, _) = decode_active(&active_raw.bytes, caps)?;
    let root_raw = store.read(
        &active.metadata_root_ref,
        unsafe { libc::geteuid() },
        caps.max_metadata_root_bytes,
    )?;
    if root_raw.sha256 != active.metadata_root_sha256 {
        return Err(invalid("candidate root digest"));
    }
    let (root, _) = decode_root(&root_raw.bytes, caps)?;
    reader::validate_root(&active, &root)?;
    let mut pages = Vec::with_capacity(256);
    for reference in &root.pages {
        let raw = store.read(
            &reference.path,
            unsafe { libc::geteuid() },
            caps.max_metadata_page_bytes,
        )?;
        if raw.sha256 != reference.sha256 {
            return Err(invalid("candidate page digest"));
        }
        let (page, _) = decode_page(&raw.bytes, caps)?;
        if page.ledger_epoch != active.ledger_epoch || page.bucket != reference.bucket {
            return Err(invalid("candidate page binding"));
        }
        pages.push(page);
    }
    Ok((active, root, pages, active_raw.sha256))
}

fn listing_hashes(
    entries: impl IntoIterator<Item = MetadataEntryV2>,
) -> Result<BTreeMap<String, String>> {
    let mut markets = BTreeMap::<String, Vec<ListingEntry>>::new();
    for entry in entries {
        markets
            .entry(entry.market.clone())
            .or_default()
            .push(ListingEntry {
                asset: entry.asset,
                market: entry.market,
                venue: entry.venue,
                symbol: entry.symbol,
                timeframe: entry.timeframe,
                eligibility: entry.eligibility,
            });
    }
    let mut out = BTreeMap::new();
    for (market, values) in &mut markets {
        values.sort_by(|left, right| {
            (&left.asset, &left.venue, &left.symbol, &left.timeframe).cmp(&(
                &right.asset,
                &right.venue,
                &right.symbol,
                &right.timeframe,
            ))
        });
        out.insert(market.clone(), format::sha(&encode(values)?));
    }
    Ok(out)
}

pub struct VerifyRequest<'a> {
    pub data_root: &'a Path,
    pub work_dir: &'a Path,
    pub source: &'a Path,
    pub source_sha256: &'a str,
    pub migration_id: &'a str,
    pub expected_head: &'a str,
    pub caps: &'a Caps,
    pub deadline: Duration,
}

pub fn verify(request: VerifyRequest<'_>) -> Result<VerifiedManifest> {
    let verify_calendar = std::cell::OnceCell::new();
    let VerifyRequest {
        data_root,
        work_dir,
        source,
        source_sha256,
        migration_id,
        expected_head,
        caps,
        deadline,
    } = request;
    migration_component(migration_id)?;
    let started = Instant::now();
    let (_data, work) = checked_roots(data_root, work_dir, source)?;
    let boundary_path = relative(migration_id, "boundary.json");
    let checkpoint_path = relative(migration_id, "checkpoint.json");
    let (boundary, boundary_file_sha): (Boundary, String) =
        read_json(&work, &boundary_path, caps.max_metadata_root_bytes, caps)?;
    if boundary_file_sha != format::sha(&boundary_bytes(&boundary)?)
        || boundary.migration_id != migration_id
        || boundary.expected_head != expected_head
        || boundary.source.path != source.to_string_lossy()
        || boundary.source.sha256 != source_sha256
        || boundary.caps != *caps
    {
        return Err(StoreError::new(
            ErrorKind::IdentityMismatch,
            "verify boundary mismatch",
        ));
    }
    let (source_fingerprint, source_file) = open_source_fingerprint(source, caps, source_sha256)?;
    if source_fingerprint != boundary.source {
        return Err(StoreError::new(
            ErrorKind::IdentityMismatch,
            "verify source mismatch",
        ));
    }
    let checkpoint: Checkpoint =
        read_json(&work, &checkpoint_path, caps.max_metadata_root_bytes, caps)?.0;
    if !checkpoint.complete || checkpoint.boundary_sha256 != boundary_file_sha {
        return Err(StoreError::new(
            ErrorKind::IdentityMismatch,
            "candidate import is incomplete",
        ));
    }
    let store = work.descend(&relative(migration_id, "store"), false)?;
    let (active, root, pages, candidate_active_sha256) = load_candidate(&store, caps)?;
    if active.ledger_epoch != boundary.epoch || active.migration_id != migration_id {
        return Err(StoreError::new(
            ErrorKind::IdentityMismatch,
            "candidate/boundary epoch",
        ));
    }
    let mut entries = BTreeMap::<String, MetadataEntryV2>::new();
    let mut identities = BTreeSet::new();
    for page in pages {
        for entry in page.entries {
            if entries
                .insert(entry.store_ref.clone(), entry.clone())
                .is_some()
                || !identities.insert(entry.identity())
            {
                return Err(invalid("candidate duplicate coordinate/identity"));
            }
        }
    }
    if entries.len() > caps.max_series {
        return Err(capacity("candidate series cap"));
    }
    let candidate_refs = entries.keys().cloned().collect::<Vec<_>>();
    let listing = listing_hashes(entries.values().cloned())?;
    let mut plans = BTreeMap::<String, crate::candle_wal::MigrationPlan>::new();
    let mut unsupported_prepared_abort = false;
    let mut planned_rows = 0usize;
    crate::candle_wal::for_each_migration_recovery(
        data_root.to_string_lossy().as_ref(),
        caps.max_input_bytes as u64,
        caps.max_series,
        |recovery| {
            match recovery {
                crate::candle_wal::MigrationRecovery::PreparedAbort { .. } => {
                    unsupported_prepared_abort = true
                }
                crate::candle_wal::MigrationRecovery::Committed(plan) => {
                    planned_rows = planned_rows
                        .checked_add(plan.rows.len())
                        .context("verify planned rows")?;
                    if planned_rows > caps.max_date_entries {
                        anyhow::bail!("verify planned row cap");
                    }
                    if plans.insert(plan.coordinate.clone(), plan).is_some() {
                        anyhow::bail!("duplicate migration plan coordinate");
                    }
                }
            }
            Ok(())
        },
    )
    .map_err(|error| invalid(error.to_string()))?;
    if unsupported_prepared_abort {
        return Err(StoreError::new(
            ErrorKind::IdentityMismatch,
            "unsupported_prepared_abort",
        ));
    }
    let mut callback = |_index: usize, series: SeriesLedgerSeries| -> Result<()> {
        if started.elapsed() > deadline {
            return Err(StoreError::new(
                ErrorKind::StorageUnavailable,
                "verify deadline exceeded",
            ));
        }
        let entry = entries.remove(&series.store_ref).ok_or_else(|| {
            StoreError::new(
                ErrorKind::IdentityMismatch,
                "source coordinate absent from candidate",
            )
        })?;
        let plan = plans.remove(&series.store_ref);
        let expected = if let Some(plan) = &plan {
            crate::data_integrity_ledger::project_wal_image_with_calendar(
                data_root.to_string_lossy().as_ref(),
                &series.store_ref,
                Some(series.clone()),
                &plan.rows,
                None,
                migration_calendar(&verify_calendar, data_root)?,
                plan.replace_image,
            )
            .map_err(recovery_error)?
        } else {
            series
        };
        if entry.identity() != logical_identity(&expected)
            || entry.eligibility != expected.eligibility
            || entry.payload_ref != paths::payload_ref(&active.ledger_epoch, &expected.store_ref)
        {
            return Err(StoreError::new(
                ErrorKind::IdentityMismatch,
                "source/candidate metadata mismatch",
            ));
        }
        let raw = store.read(
            &entry.payload_ref,
            unsafe { libc::geteuid() },
            caps.max_coordinate_bytes,
        )?;
        let envelope = decode_coordinate(&raw.bytes, caps)?.0;
        if envelope.ledger_epoch != active.ledger_epoch || envelope.logical != expected {
            return Err(StoreError::new(
                ErrorKind::IdentityMismatch,
                "source/candidate logical mismatch",
            ));
        }
        if let Some(plan) = plan {
            let receipt = envelope.projection_receipt.as_ref().ok_or_else(|| {
                StoreError::new(ErrorKind::IdentityMismatch, "private redo receipt missing")
            })?;
            if receipt.tx_id != plan.tx_id
                || receipt.new_sha != plan.new_sha
                || receipt.ledger_epoch != active.ledger_epoch
                || receipt.projection_digest != projection_digest(&envelope.logical)?
            {
                return Err(StoreError::new(
                    ErrorKind::IdentityMismatch,
                    "private redo receipt mismatch",
                ));
            }
        }
        Ok(())
    };
    fault_source_before_parse(source)?;
    let (header, series, date_entries) = stream_opened_legacy(
        source,
        source_file,
        &source_fingerprint,
        caps,
        &mut callback,
    )?;
    // A committed first write may introduce a coordinate absent from the old
    // source. Every remaining candidate entry must be exactly such a WAL plan.
    for (coordinate, plan) in std::mem::take(&mut plans) {
        let entry = entries.remove(&coordinate).ok_or_else(|| {
            StoreError::new(
                ErrorKind::IdentityMismatch,
                "private redo coordinate absent from candidate",
            )
        })?;
        let expected = crate::data_integrity_ledger::project_wal_image_with_calendar(
            data_root.to_string_lossy().as_ref(),
            &coordinate,
            None,
            &plan.rows,
            None,
            migration_calendar(&verify_calendar, data_root)?,
            plan.replace_image,
        )
        .map_err(recovery_error)?;
        let raw = store.read(
            &entry.payload_ref,
            unsafe { libc::geteuid() },
            caps.max_coordinate_bytes,
        )?;
        let envelope = decode_coordinate(&raw.bytes, caps)?.0;
        let receipt = envelope
            .projection_receipt
            .as_ref()
            .ok_or_else(|| invalid("new private redo receipt missing"))?;
        if envelope.logical != expected
            || entry.identity() != logical_identity(&expected)
            || receipt.tx_id != plan.tx_id
            || receipt.new_sha != plan.new_sha
            || receipt.ledger_epoch != active.ledger_epoch
            || receipt.projection_digest != projection_digest(&expected)?
        {
            return Err(StoreError::new(
                ErrorKind::IdentityMismatch,
                "new private redo comparison mismatch",
            ));
        }
    }
    if !entries.is_empty()
        || root.logical_schema_version != header.schema_version
        || root.reconciled_at != header.reconciled_at
        || root.window_start != header.window_start
        || root.window_end != header.window_end
        || root.scan_complete != header.scan_complete
        || root.stats != header.stats
        || series != checkpoint.next_coordinate
        || date_entries != checkpoint.date_entries
    {
        return Err(StoreError::new(
            ErrorKind::IdentityMismatch,
            "candidate full comparison mismatch",
        ));
    }
    let mut series_hasher = Sha256::new();
    let mut candidate_dates = 0usize;
    for coordinate in &candidate_refs {
        let payload = paths::payload_ref(&active.ledger_epoch, coordinate);
        let raw = store.read(
            &payload,
            unsafe { libc::geteuid() },
            caps.max_coordinate_bytes,
        )?;
        let envelope = decode_coordinate(&raw.bytes, caps)?.0;
        candidate_dates = candidate_dates
            .checked_add(envelope.logical.dates.len())
            .ok_or_else(|| capacity("verified candidate date count"))?;
        if candidate_dates > caps.max_date_entries {
            return Err(capacity("verified candidate date cap"));
        }
        let bytes = encode(&envelope.logical)?;
        series_hasher.update((bytes.len() as u64).to_be_bytes());
        series_hasher.update(bytes);
    }
    let manifest = VerifiedManifest {
        verified_version: VERIFIED_VERSION,
        status: "verified".into(),
        migration_id: migration_id.into(),
        boundary_sha256: boundary_file_sha,
        source_sha256: source_sha256.into(),
        epoch: active.ledger_epoch,
        expected_head: expected_head.into(),
        caps_sha256: caps_sha(caps)?,
        candidate_active_sha256,
        logical_digest: logical_digest_header(&header, hex::encode(series_hasher.finalize()))?,
        series: candidate_refs.len(),
        date_entries: candidate_dates,
        listing_sha256_by_market: listing,
        unsupported_prepared_abort: false,
    };
    write_json(
        &work,
        &relative(migration_id, "verified.json"),
        &manifest,
        caps.max_metadata_root_bytes,
    )?;
    Ok(manifest)
}

fn active_sha(namespace: &Dir, caps: &Caps) -> Result<Option<String>> {
    match namespace.read(
        "ACTIVE.json",
        unsafe { libc::geteuid() },
        caps.max_metadata_root_bytes,
    ) {
        Ok(raw) => Ok(Some(raw.sha256)),
        Err(error) if error.is_not_found() => Ok(None),
        Err(error) => Err(error),
    }
}

#[allow(clippy::too_many_arguments)]
pub fn activate(
    data_root: &Path,
    work_dir: &Path,
    source: &Path,
    source_sha256: &str,
    migration_id: &str,
    expected_head: &str,
    expected_active: Option<&str>,
    caps: &Caps,
    resolver: IdentityResolver,
) -> Result<ActivationSummary> {
    migration_component(migration_id)?;
    let (_data, work) = checked_roots(data_root, work_dir, source)?;
    let (boundary, boundary_sha): (Boundary, String) = read_json(
        &work,
        &relative(migration_id, "boundary.json"),
        caps.max_metadata_root_bytes,
        caps,
    )?;
    let (verified, verified_sha): (VerifiedManifest, String) = read_json(
        &work,
        &relative(migration_id, "verified.json"),
        caps.max_metadata_root_bytes,
        caps,
    )?;
    if verified.status != "verified"
        || verified.unsupported_prepared_abort
        || verified.boundary_sha256 != boundary_sha
        || verified.source_sha256 != source_sha256
        || verified.expected_head != expected_head
        || verified.caps_sha256 != caps_sha(caps)?
        || source_fingerprint(source, caps, source_sha256)? != boundary.source
    {
        return Err(StoreError::new(
            ErrorKind::IdentityMismatch,
            "activate verified input mismatch",
        ));
    }
    let candidate_store = work.descend(&relative(migration_id, "store"), false)?;
    let candidate_active = candidate_store.read(
        "ACTIVE.json",
        unsafe { libc::geteuid() },
        caps.max_metadata_root_bytes,
    )?;
    if candidate_active.sha256 != verified.candidate_active_sha256 {
        return Err(StoreError::new(
            ErrorKind::IdentityMismatch,
            "candidate ACTIVE changed after verify",
        ));
    }
    let active = decode_active(&candidate_active.bytes, caps)?.0;
    if active.ledger_epoch != verified.epoch || active.migration_id != migration_id {
        return Err(StoreError::new(
            ErrorKind::IdentityMismatch,
            "verified candidate identity",
        ));
    }
    let intent_path = relative(migration_id, "activation-intent.json");
    let mut intent = if work.exists(&intent_path)? {
        let value: ActivationIntent =
            read_json(&work, &intent_path, caps.max_metadata_root_bytes, caps)?.0;
        if value.migration_id != migration_id
            || value.boundary_sha256 != boundary_sha
            || value.verified_sha256 != verified_sha
            || value.expected_active.as_deref() != expected_active
            || value.target_active_sha256 != candidate_active.sha256
            || value.epoch != active.ledger_epoch
        {
            return Err(StoreError::new(
                ErrorKind::IdentityMismatch,
                "activation intent mismatch",
            ));
        }
        value
    } else {
        let value = ActivationIntent {
            migration_id: migration_id.into(),
            boundary_sha256: boundary_sha,
            verified_sha256: verified_sha,
            expected_active: expected_active.map(str::to_owned),
            target_active_sha256: candidate_active.sha256.clone(),
            epoch: active.ledger_epoch.clone(),
            epoch_installed: false,
            active_published: false,
            terminalized: false,
        };
        write_json(&work, &intent_path, &value, caps.max_metadata_root_bytes)?;
        value
    };
    let owner = StoreHandle::open_existing_owner(data_root, caps, resolver)?;
    let observed = active_sha(&owner.namespace, caps)?;
    let recovered_publication = observed.as_deref() == Some(&intent.target_active_sha256);
    let lease_expected = if recovered_publication {
        observed.as_deref()
    } else {
        expected_active
    };
    let lease = owner.try_tool_exclusive(ToolExclusivePurpose::Activate, lease_expected)?;
    lease.check_root(data_root)?;
    if !recovered_publication && observed.as_deref() != expected_active {
        return Err(StoreError::new(
            ErrorKind::IdentityMismatch,
            "expected ACTIVE changed before activation",
        ));
    }
    if !intent.epoch_installed {
        let source_epochs = candidate_store.descend("epochs", false)?;
        if source_epochs.entry_exists(&active.ledger_epoch)? {
            owner.namespace.install_directory_from(
                &source_epochs,
                &active.ledger_epoch,
                "epochs",
                &active.ledger_epoch,
            )?;
        } else if !owner
            .namespace
            .descend("epochs", false)?
            .entry_exists(&active.ledger_epoch)?
        {
            return Err(StoreError::new(
                ErrorKind::StorageUnavailable,
                "candidate epoch absent before install",
            ));
        }
        intent.epoch_installed = true;
        write_json(&work, &intent_path, &intent, caps.max_metadata_root_bytes)?;
    }
    if !recovered_publication {
        if let Err(error) = owner.namespace.atomic_write(
            "ACTIVE.json",
            &candidate_active.bytes,
            owner.uid,
            AtomicMode::Replace,
            false,
        ) {
            if error.detail.contains("parent") {
                owner.block_startup_writes(format!("activation durability unknown: {error}"));
                return Err(StoreError {
                    kind: ErrorKind::UnknownActivation,
                    detail: "ACTIVE rename may have succeeded before parent fsync".into(),
                    io: error.io,
                    missing_calendar_date: None,
                });
            }
            return Err(error);
        }
    } else {
        owner.namespace.sync()?;
    }
    let published = active_sha(&owner.namespace, caps)?;
    if published.as_deref() != Some(&intent.target_active_sha256) {
        return Err(StoreError::new(
            ErrorKind::UnknownActivation,
            "published ACTIVE does not match activation intent",
        ));
    }
    intent.active_published = true;
    write_json(&work, &intent_path, &intent, caps.max_metadata_root_bytes)?;
    if fault_terminalize() {
        return Err(StoreError::new(
            ErrorKind::UnknownActivation,
            "injected terminalize failure after ACTIVE",
        ));
    }
    crate::candle_wal::terminalize_migration(data_root.to_string_lossy().as_ref(), &owner)
        .map_err(|error| StoreError::new(ErrorKind::UnknownActivation, error.to_string()))?;
    intent.terminalized = true;
    write_json(&work, &intent_path, &intent, caps.max_metadata_root_bytes)?;
    Ok(ActivationSummary {
        epoch: active.ledger_epoch,
        active_sha256: intent.target_active_sha256,
        recovered_publication,
    })
}

fn load_installed(
    namespace: &Dir,
    uid: u32,
    caps: &Caps,
) -> Result<(ActiveV2, MetadataRootV2, Vec<MetadataEntryV2>)> {
    let active_raw = namespace.read("ACTIVE.json", uid, caps.max_metadata_root_bytes)?;
    let active = decode_active(&active_raw.bytes, caps)?.0;
    let root_raw = namespace.read(&active.metadata_root_ref, uid, caps.max_metadata_root_bytes)?;
    if root_raw.sha256 != active.metadata_root_sha256 {
        return Err(invalid("installed root digest"));
    }
    let root = decode_root(&root_raw.bytes, caps)?.0;
    reader::validate_root(&active, &root)?;
    let mut entries = Vec::new();
    let mut identities = BTreeSet::new();
    for reference in &root.pages {
        let raw = namespace.read(&reference.path, uid, caps.max_metadata_page_bytes)?;
        if raw.sha256 != reference.sha256 {
            return Err(invalid("installed page digest"));
        }
        let page = decode_page(&raw.bytes, caps)?.0;
        if page.ledger_epoch != active.ledger_epoch || page.bucket != reference.bucket {
            return Err(invalid("installed page binding"));
        }
        for entry in page.entries {
            if !identities.insert(entry.identity()) {
                return Err(invalid("installed duplicate identity"));
            }
            entries.push(entry);
            if entries.len() > caps.max_series {
                return Err(capacity("installed series cap"));
            }
        }
    }
    entries.sort_by(|left, right| left.store_ref.cmp(&right.store_ref));
    if entries
        .windows(2)
        .any(|pair| pair[0].store_ref == pair[1].store_ref)
    {
        return Err(invalid("installed duplicate store_ref"));
    }
    Ok((active, root, entries))
}

pub fn export(
    data_root: &Path,
    work_dir: &Path,
    expected_epoch: &str,
    output: &Path,
    caps: &Caps,
    resolver: IdentityResolver,
) -> Result<(usize, usize, String)> {
    if !format::is_hex(expected_epoch, 64) || !output.is_absolute() {
        return Err(StoreError::new(
            ErrorKind::InvalidPath,
            "export epoch/output",
        ));
    }
    let data = std::fs::canonicalize(data_root)
        .map_err(|error| StoreError::storage("data root", error))?;
    let work =
        std::fs::canonicalize(work_dir).map_err(|error| StoreError::storage("work dir", error))?;
    let output_parent = output
        .parent()
        .ok_or_else(|| StoreError::new(ErrorKind::InvalidPath, "output parent"))?;
    let output_parent_canonical = std::fs::canonicalize(output_parent)
        .map_err(|error| StoreError::storage("output parent", error))?;
    let output_normalized = output_parent_canonical.join(
        output
            .file_name()
            .ok_or_else(|| StoreError::new(ErrorKind::InvalidPath, "output filename"))?,
    );
    if output_normalized.starts_with(&data)
        || output_normalized.starts_with(&work)
        || data.starts_with(&output_normalized)
        || work.starts_with(&output_normalized)
    {
        return Err(StoreError::new(
            ErrorKind::InvalidPath,
            "export output aliases or nests data/work",
        ));
    }
    let owner = StoreHandle::open_existing_owner(data_root, caps, resolver)?;
    let expected_active =
        active_sha(&owner.namespace, caps)?.ok_or_else(|| invalid("export requires ACTIVE"))?;
    let lease = owner.try_tool_exclusive(ToolExclusivePurpose::Export, Some(&expected_active))?;
    lease.check_root(data_root)?;
    let (active, root, entries) = load_installed(&owner.namespace, owner.uid, caps)?;
    if active.ledger_epoch != expected_epoch {
        return Err(StoreError::new(
            ErrorKind::IdentityMismatch,
            "export expected epoch mismatch",
        ));
    }
    let parent = Dir::open_root(output_parent)?;
    let name = output
        .file_name()
        .and_then(|value| value.to_str())
        .ok_or_else(|| StoreError::new(ErrorKind::InvalidPath, "output filename"))?
        .to_owned();
    if parent.entry_exists(&name)? {
        parent.regular(&name, owner.uid, false)?;
    }
    let mut date_entries = 0usize;
    let namespace = owner.namespace.clone();
    let uid = owner.uid;
    let mut written_series = 0usize;
    parent.atomic_write_with(
        &name,
        uid,
        AtomicMode::Replace,
        false,
        caps.max_input_bytes,
        |file| {
            file.write_all(b"{\"schema_version\":")?;
            serde_json::to_writer(&mut *file, &root.logical_schema_version)
                .map_err(std::io::Error::other)?;
            file.write_all(b",\"reconciled_at\":")?;
            serde_json::to_writer(&mut *file, &root.reconciled_at)
                .map_err(std::io::Error::other)?;
            file.write_all(b",\"window_start\":")?;
            serde_json::to_writer(&mut *file, &root.window_start).map_err(std::io::Error::other)?;
            file.write_all(b",\"window_end\":")?;
            serde_json::to_writer(&mut *file, &root.window_end).map_err(std::io::Error::other)?;
            file.write_all(b",\"scan_complete\":")?;
            serde_json::to_writer(&mut *file, &root.scan_complete)
                .map_err(std::io::Error::other)?;
            file.write_all(b",\"stats\":")?;
            serde_json::to_writer(&mut *file, &root.stats).map_err(std::io::Error::other)?;
            file.write_all(b",\"series\":[")?;
            for (index, entry) in entries.iter().enumerate() {
                let raw = namespace
                    .read(&entry.payload_ref, uid, caps.max_coordinate_bytes)
                    .map_err(std::io::Error::other)?;
                let envelope = decode_coordinate(&raw.bytes, caps)
                    .map_err(std::io::Error::other)?
                    .0;
                if envelope.ledger_epoch != active.ledger_epoch
                    || envelope.logical.store_ref != entry.store_ref
                    || logical_identity(&envelope.logical) != entry.identity()
                    || envelope.logical.eligibility != entry.eligibility
                {
                    return Err(std::io::Error::other("export coordinate binding"));
                }
                date_entries = date_entries
                    .checked_add(envelope.logical.dates.len())
                    .ok_or_else(|| std::io::Error::other("export date count"))?;
                if date_entries > caps.max_date_entries {
                    return Err(std::io::Error::other("export date cap"));
                }
                if index != 0 {
                    file.write_all(b",")?;
                }
                serde_json::to_writer(&mut *file, &envelope.logical)
                    .map_err(std::io::Error::other)?;
                written_series += 1;
            }
            file.write_all(b"]}\n")
        },
    )?;
    let digest = fingerprint(output, caps)?.sha256;
    Ok((written_series, date_entries, digest))
}

pub fn inspect(data_root: &Path, work_dir: &Path, caps: &Caps) -> Result<InspectSummary> {
    let root = Dir::open_root(data_root)?;
    let uid = unsafe { libc::geteuid() };
    let (active_state, active_sha256, epoch) = match root.descend(paths::NAMESPACE, false) {
        Ok(namespace) => match namespace.read("ACTIVE.json", uid, caps.max_metadata_root_bytes) {
            Ok(raw) => {
                let active = decode_active(&raw.bytes, caps)?.0;
                let root_raw =
                    namespace.read(&active.metadata_root_ref, uid, caps.max_metadata_root_bytes)?;
                if root_raw.sha256 != active.metadata_root_sha256 {
                    return Err(invalid("inspect ACTIVE root digest"));
                }
                let metadata = decode_root(&root_raw.bytes, caps)?.0;
                reader::validate_root(&active, &metadata)?;
                ("new".into(), Some(raw.sha256), Some(active.ledger_epoch))
            }
            Err(error) if error.is_not_found() => match root.regular(paths::LEGACY, uid, false) {
                Ok(_) => ("legacy".into(), None, None),
                Err(error) if error.is_not_found() => {
                    if namespace.owner_shell_only()? {
                        ("none".into(), None, None)
                    } else {
                        ("inactive_namespace".into(), None, None)
                    }
                }
                Err(error) => return Err(error),
            },
            Err(error) => return Err(error),
        },
        Err(error) if error.is_not_found() => match root.regular(paths::LEGACY, uid, false) {
            Ok(_) => ("legacy".into(), None, None),
            Err(error) if error.is_not_found() => ("none".into(), None, None),
            Err(error) => return Err(error),
        },
        Err(error) => return Err(error),
    };
    let work = Dir::open_root(work_dir)?;
    let candidates = match work.descend("candidates", false) {
        Ok(directory) => directory.names(caps.max_series)?,
        Err(error) if error.is_not_found() => Vec::new(),
        Err(error) => return Err(error),
    };
    Ok(InspectSummary {
        active_state,
        active_sha256,
        epoch,
        candidates,
    })
}

/// Bounded logical-coordinate reader used by offline consumers such as N1-B3.
/// It supports either legacy schema-v1 or physical-v2 without materializing the
/// whole ledger. `limit` is a logical coordinate count, not a byte shortcut.
#[allow(dead_code)] // Retained for the N1-B3 offline consumer; not wired by this binary yet.
pub fn read_logical_coordinates(
    data_root: &Path,
    limit: usize,
    caps: &Caps,
    mut callback: impl FnMut(&SeriesLedgerSeries) -> Result<()>,
) -> Result<usize> {
    if limit > caps.max_series {
        return Err(capacity("logical coordinate limit"));
    }
    let root = Dir::open_root(data_root)?;
    let uid = unsafe { libc::geteuid() };
    if let Ok(namespace) = root.descend(paths::NAMESPACE, false) {
        if namespace.entry_exists("ACTIVE.json")? {
            let (_active, _metadata, entries) = load_installed(&namespace, uid, caps)?;
            let mut count = 0usize;
            for entry in entries.into_iter().take(limit) {
                let raw = namespace.read(&entry.payload_ref, uid, caps.max_coordinate_bytes)?;
                let envelope = decode_coordinate(&raw.bytes, caps)?.0;
                callback(&envelope.logical)?;
                count += 1;
            }
            return Ok(count);
        }
    }
    let legacy = data_root.join(paths::LEGACY);
    let mut count = 0usize;
    let mut sink = |index: usize, series: SeriesLedgerSeries| -> Result<()> {
        if index < limit {
            callback(&series)?;
            count += 1;
        }
        Ok(())
    };
    stream_legacy(&legacy, caps, &mut sink)?;
    Ok(count)
}

/// Read only the requested logical series under one owner/generation snapshot.
/// Physical-v2 resolves one metadata bucket and payload per requested
/// store_ref; legacy schema-v1 is parsed as a strict one-series-at-a-time
/// stream. The callback must consume each coordinate before returning.
pub fn read_selected_logical_coordinates(
    data_root: &Path,
    selected: &BTreeSet<String>,
    caps: &Caps,
    resolver: IdentityResolver,
    mut callback: impl FnMut(&SeriesLedgerSeries) -> Result<()>,
) -> Result<LogicalReadSummary> {
    if selected.is_empty() || selected.len() > caps.max_series {
        return Err(capacity("logical selected-series cap"));
    }
    for store_ref in selected {
        if resolver(store_ref).is_none() {
            return Err(StoreError::new(
                ErrorKind::IdentityMismatch,
                format!("scope store_ref identity: {store_ref}"),
            ));
        }
    }
    let root = Dir::open_root(data_root)?;
    if let Ok(namespace) = root.descend(paths::NAMESPACE, false) {
        if namespace.entry_exists("ACTIVE.json")? {
            let active_digest = active_sha(&namespace, caps)?
                .ok_or_else(|| invalid("selected reader ACTIVE disappeared"))?;
            let owner = StoreHandle::open_existing_owner(data_root, caps, resolver)?;
            let view = owner.try_read_view()?;
            if view.selection() != super::StoreSelection::New {
                return Err(invalid("selected reader expected physical-v2"));
            }
            let active = view
                .active()
                .ok_or_else(|| invalid("selected reader ACTIVE snapshot"))?;
            let metadata = view
                .root()
                .ok_or_else(|| invalid("selected reader metadata snapshot"))?;
            let header = LegacyHeader {
                schema_version: metadata.logical_schema_version,
                reconciled_at: metadata.reconciled_at.clone(),
                window_start: metadata.window_start.clone(),
                window_end: metadata.window_end.clone(),
                scan_complete: metadata.scan_complete,
                stats: metadata.stats.clone(),
            };
            let epoch = active.ledger_epoch.clone();
            let mut found = BTreeSet::new();
            for store_ref in selected {
                if view.metadata_entry(store_ref)?.is_none() {
                    continue;
                }
                let coordinate = view.coordinate(store_ref)?;
                callback(&coordinate.envelope.logical)?;
                found.insert(store_ref.clone());
            }
            let missing_store_refs = selected.difference(&found).cloned().collect::<Vec<_>>();
            return Ok(LogicalReadSummary {
                storage: "physical-v2".into(),
                active_sha256: Some(active_digest),
                epoch: Some(epoch),
                header,
                selected_series: found.len(),
                missing_store_refs,
            });
        }
    }
    let legacy = data_root.join(paths::LEGACY);
    let mut found = BTreeSet::new();
    let mut sink = |_index: usize, series: SeriesLedgerSeries| -> Result<()> {
        if selected.contains(&series.store_ref) {
            callback(&series)?;
            found.insert(series.store_ref.clone());
        }
        Ok(())
    };
    let (header, _, _) = stream_legacy(&legacy, caps, &mut sink)?;
    let missing_store_refs = selected.difference(&found).cloned().collect::<Vec<_>>();
    Ok(LogicalReadSummary {
        storage: "legacy-v1".into(),
        active_sha256: None,
        epoch: None,
        header,
        selected_series: found.len(),
        missing_store_refs,
    })
}
