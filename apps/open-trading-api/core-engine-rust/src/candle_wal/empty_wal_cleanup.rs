//! #48: proof-gated cleanup of an old-version WAL that has zero valid frames.
//!
//! This module never treats zero frames as success. It proves upgrade-era torn
//! first PREPARE (C1), pre-WAL ledger history (C2), absence of a settled
//! receipt (C3), an exact canonical CSV/ledger match (C4) and the untouched
//! coordinate boundary (C5). Only then does it archive the raw evidence (C6)
//! and remove the empty WAL. Every uncertainty is `Refused`, which falls back
//! to the existing `#44` coordinate isolation without escalating global trust.

use super::{
    canonical, decode_records, directory, marker, wal_path, HEADER, MAGIC, MAX_FRAME,
};
use crate::candle_csv::{sha, Row};
use crate::series_ledger_store::{
    paths::{AtomicMode, Dir},
    reader::ReadView,
    StoreHandle, StoreSelection,
};
use anyhow::{Result as AnyResult};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    io::{BufRead, BufReader, Read},
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
};

pub(super) const MAX_SETTLED_SCAN_FILES: usize = 2_000_000;
pub(super) const MAX_SETTLED_SCAN_WALL_MS: u64 = 120_000;
const MAX_SETTLEMENT_BYTES: u64 = 64 * 1024;
const MAX_DESCRIPTOR_BYTES: u64 = 4 * 1024;
const PRE_WAL_PROOF_KINDS: [&str; 6] = [
    "canonical_rows",
    "no_trade_proved_by_daily",
    "confirmed_open_without_proved_series_result",
    "non_resumable_request_failure",
    "provider_row_pending",
    "provider_row_excluded",
];
const PREPARE_PREFIX: &[u8] = b"{\"kind\":\"PREPARE\",";

/// Result of one coordinate's cleanup decision. `Refused` is coordinate-local:
/// callers must keep the existing `#44` isolation path and never promote it to
/// a global startup block.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum CleanupOutcome {
    NotCandidate,
    Cleaned,
    Refused { reason: String },
}

#[cfg(test)]
pub(super) mod test_limits {
    use std::cell::Cell;
    thread_local! {
        static SETTLED_MAX_FILES: Cell<Option<usize>> = const { Cell::new(None) };
    }
    pub(crate) struct SettledLimitGuard;
    impl Drop for SettledLimitGuard {
        fn drop(&mut self) {
            SETTLED_MAX_FILES.with(|value| value.set(None));
        }
    }
    pub(crate) fn settled_max_files() -> Option<usize> {
        SETTLED_MAX_FILES.with(|value| value.get())
    }
    pub(crate) fn set_settled_max_files(n: usize) -> SettledLimitGuard {
        SETTLED_MAX_FILES.with(|value| value.set(Some(n)));
        SettledLimitGuard
    }
}

#[derive(Clone, Debug)]
struct CsvFacts {
    present: bool,
    rows: usize,
    sha256: String,
    sibling_tmps: Vec<String>,
}

impl CsvFacts {
    fn absent() -> Self {
        Self {
            present: false,
            rows: 0,
            sha256: String::new(),
            sibling_tmps: Vec::new(),
        }
    }
}

struct ProbedWal {
    bytes: Vec<u8>,
    _memory: Option<crate::series_ledger_store::owner::Ticket>,
}

struct Candidate {
    coordinate: String,
    wal: PathBuf,
    wal_bytes: Vec<u8>,
    wal_sha256: String,
    csv: CsvFacts,
    selection: &'static str,
    _memory: Option<crate::series_ledger_store::owner::Ticket>,
}

type Outcome = std::result::Result<(), String>;

fn selection_name(selection: StoreSelection) -> &'static str {
    match selection {
        StoreSelection::Legacy => "Legacy",
        StoreSelection::NoStore => "NoStore",
        StoreSelection::New => "New",
    }
}

fn open_nofollow(path: &Path) -> std::io::Result<File> {
    fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
        .open(path)
}

fn read_nofollow_bounded(path: &Path, cap: u64) -> std::io::Result<Vec<u8>> {
    let meta = fs::symlink_metadata(path)?;
    if meta.file_type().is_symlink() {
        return Err(std::io::Error::other("symlink refused"));
    }
    if !meta.is_file() {
        return Err(std::io::Error::other("not a regular file"));
    }
    if meta.len() > cap {
        return Err(std::io::Error::other("file exceeds cap"));
    }
    let file = open_nofollow(path)?;
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    file.take(cap + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > meta.len() {
        return Err(std::io::Error::other("file grew beyond stat"));
    }
    Ok(bytes)
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

/// A complete `"coordinate":"..."` field in an accumulated payload. A field
/// still being written (no closing quote) yields None and is not a mismatch.
fn complete_coordinate_field(payload: &[u8]) -> Option<&[u8]> {
    let needle = b"\"coordinate\":\"";
    let start = find_subslice(payload, needle)? + needle.len();
    let end = payload[start..].iter().position(|byte| *byte == b'"')? + start;
    Some(&payload[start..end])
}

/// C1: the bytes are a prefix of one first PREPARE frame, without any valid or
/// checksum-valid complete frame. `decode_records` supplies the middle-damage
/// classification instead of a second framing parser.
fn incomplete_first_prepare(bytes: &[u8], coordinate: &str) -> bool {
    match decode_records(bytes) {
        Ok((records, 0)) if records.is_empty() => {}
        _ => return false,
    }
    let len = bytes.len();
    if len < HEADER {
        return match len {
            0 => true,
            1..=3 => bytes == &MAGIC[..len],
            _ => &bytes[..4] == MAGIC,
        };
    }
    if &bytes[..4] != MAGIC {
        return false;
    }
    let frame_len = u32::from_be_bytes(bytes[4..8].try_into().unwrap()) as usize;
    if frame_len == 0 || frame_len > MAX_FRAME {
        return false;
    }
    // A fully delimited first frame is not a torn first write.
    if len >= HEADER + frame_len {
        return false;
    }
    let payload = &bytes[HEADER..];
    if payload.is_empty() {
        return true;
    }
    if payload.len() < PREPARE_PREFIX.len() {
        return PREPARE_PREFIX.starts_with(payload);
    }
    if !payload.starts_with(PREPARE_PREFIX) {
        return false;
    }
    let utf8_ok = match std::str::from_utf8(payload) {
        Ok(_) => true,
        Err(error) => error.valid_up_to() >= payload.len().saturating_sub(3),
    };
    if !utf8_ok {
        return false;
    }
    match complete_coordinate_field(payload) {
        Some(found) => found == coordinate.as_bytes(),
        None => true,
    }
}

/// Bounded WAL probe. `Ok(None)` keeps the ordinary recovery path; `Err` is a
/// coordinate-local refusal. A normal WAL with a complete first frame only
/// reads its 40-byte header.
fn probe_wal_bytes(
    path: &Path,
    coordinate: &str,
    budget: Option<&std::sync::Arc<crate::series_ledger_store::owner::Budget>>,
) -> std::result::Result<Option<ProbedWal>, String> {
    let reserve = |bytes: usize| {
        budget
            .map(|budget| {
                budget
                    .reserve(bytes)
                    .map_err(|error| format!("wal_authority_budget: {error}"))
            })
            .transpose()
    };
    let meta = fs::symlink_metadata(path).map_err(|e| format!("wal_stat: {e}"))?;
    if meta.file_type().is_symlink() {
        return Err("wal_symlink".into());
    }
    if !meta.is_file() {
        return Err("wal_not_regular".into());
    }
    let len = meta.len();
    let cap = (HEADER + MAX_FRAME) as u64;
    if len >= cap {
        return Err("wal_exceeds_single_frame_cap".into());
    }
    let mut file = open_nofollow(path).map_err(|e| format!("wal_open: {e}"))?;
    if len < HEADER as u64 {
        let _memory = reserve(len as usize)?;
        let mut bytes = Vec::with_capacity(len as usize);
        file.take(len).read_to_end(&mut bytes).map_err(|e| format!("wal_read: {e}"))?;
        return Ok(incomplete_first_prepare(&bytes, coordinate).then_some(ProbedWal {
            bytes,
            _memory,
        }));
    }
    let mut memory = reserve(HEADER)?;
    let mut header = [0u8; HEADER];
    file.read_exact(&mut header).map_err(|e| format!("wal_header: {e}"))?;
    if &header[..4] != MAGIC {
        return Ok(None);
    }
    let frame_len = u32::from_be_bytes(header[4..8].try_into().unwrap()) as usize;
    if frame_len == 0 || frame_len > MAX_FRAME {
        return Ok(None);
    }
    if len >= (HEADER + frame_len) as u64 {
        return Ok(None);
    }
    if let Some(ticket) = memory.as_mut() {
        ticket
            .grow((len as usize).saturating_sub(HEADER))
            .map_err(|error| format!("wal_authority_budget: {error}"))?;
    }
    let mut bytes = Vec::with_capacity(len as usize);
    bytes.extend_from_slice(&header);
    file.take(len - HEADER as u64)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("wal_read: {e}"))?;
    Ok(incomplete_first_prepare(&bytes, coordinate).then_some(ProbedWal {
        bytes,
        _memory: memory,
    }))
}
/// Shared `#44` marker gate. Only the exact prior-isolation reason is accepted;
/// a symlink, unreadable/unparseable or unrelated marker is a refusal so the
/// archive step can never delete a marker this cleanup does not own.
fn verify_recovery_marker(root: &str, coordinate: &str) -> std::result::Result<bool, String> {
    let csv = canonical(root, coordinate).map_err(|e| format!("coordinate: {e}"))?;
    let marker_path = marker(&csv);
    match fs::symlink_metadata(&marker_path) {
        Ok(meta) => {
            if meta.file_type().is_symlink() {
                return Err("recovery_marker_symlink".into());
            }
            let bytes = read_nofollow_bounded(&marker_path, MAX_SETTLEMENT_BYTES)
                .map_err(|e| format!("recovery_marker_read: {e}"))?;
            let value: serde_json::Value = serde_json::from_slice(&bytes)
                .map_err(|e| format!("recovery_marker_parse: {e}"))?;
            if value.get("error_class").and_then(|v| v.as_str()) == Some("recovery_conflict")
                && value.get("reason").and_then(|v| v.as_str()) == Some("WAL has no valid frame")
            {
                Ok(true)
            } else {
                Err("recovery_marker_reason".into())
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(format!("recovery_marker_stat: {e}")),
    }
}

fn c2_new(root: &str, view: &ReadView, coordinate: &str) -> Outcome {
    // A marker that this cleanup does not own must block the archive/unlink.
    verify_recovery_marker(root, coordinate)?;
    match view.metadata_entry(coordinate) {
        Ok(None) => Ok(()),
        Ok(Some(_)) => {
            let read = view
                .coordinate(coordinate)
                .map_err(|e| format!("ledger_read: {e}"))?;
            if read.envelope.projection_receipt.is_some() {
                return Err("projection_receipt_present".into());
            }
            for date in &read.envelope.logical.dates {
                if !PRE_WAL_PROOF_KINDS.contains(&date.proof_kind.as_str()) {
                    return Err(format!("proof_kind_not_pre_wal: {}", date.proof_kind));
                }
            }
            Ok(())
        }
        Err(e) => Err(format!("ledger_read: {e}")),
    }
}

fn new_series(view: &ReadView, coordinate: &str) -> Option<crate::data_integrity_ledger::SeriesLedgerSeries> {
    view.metadata_entry(coordinate).ok().flatten()?;
    view.coordinate(coordinate)
        .ok()
        .map(|read| read.envelope.logical)
}

fn c2_legacy(
    root: &str,
    coordinate: &str,
    series: Option<&crate::data_integrity_ledger::SeriesLedgerSeries>,
) -> Outcome {
    let prior_b44 = verify_recovery_marker(root, coordinate)?;
    if let Some(series) = series {
        for date in &series.dates {
            let kind = date.proof_kind.as_str();
            let allowed = PRE_WAL_PROOF_KINDS.contains(&kind)
                || (prior_b44 && kind == "recovery_conflict");
            if !allowed {
                return Err(format!("proof_kind_not_pre_wal: {}", date.proof_kind));
            }
        }
    }
    Ok(())
}

fn csv_sibling_tmps(path: &Path) -> Vec<String> {
    let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else {
        return Vec::new();
    };
    let prefix = format!("{}.", name.to_string_lossy());
    let Ok(entries) = fs::read_dir(parent) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let file = entry.file_name().to_string_lossy().into_owned();
        if file.starts_with(&prefix) && file.ends_with(".tmp") {
            out.push(file);
        }
    }
    out.sort();
    out
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum UsLayoutKind {
    Empty,
    LegacyV0,
    ByIdV1,
}

fn us_layout(root: &str, coordinate: &str, csv_present: bool) -> Outcome {
    use crate::us_ticker_identity::coords::{
        detect_layout, identity_dir, parse_us_coordinate, UsStoreLayout,
    };
    use crate::us_ticker_identity::identity_map::{ConflictState, IdentityMapStore};
    use crate::us_ticker_identity::ParsedUsCoordinate;
    if !coordinate.starts_with("candle-store/us/") {
        return Ok(());
    }
    let layout = detect_layout(root).map_err(|e| format!("us_layout_corrupt: {e}"))?;
    let kind = match layout {
        UsStoreLayout::Empty => UsLayoutKind::Empty,
        UsStoreLayout::LegacyV0 => UsLayoutKind::LegacyV0,
        UsStoreLayout::ByIdV1 { .. } => UsLayoutKind::ByIdV1,
    };
    match kind {
        UsLayoutKind::Empty => Ok(()),
        UsLayoutKind::LegacyV0 => {
            if csv_present {
                Err("us_legacy_csv_present".into())
            } else {
                Ok(())
            }
        }
        UsLayoutKind::ByIdV1 => {
            let Some(ParsedUsCoordinate::ById { security_key, .. }) =
                parse_us_coordinate(coordinate)
            else {
                return Err("us_by_id_coordinate_invalid".into());
            };
            let map = IdentityMapStore::new(&identity_dir(root))
                .load()
                .map_err(|e| format!("us_identity_map_unavailable: {e}"))?;
            let record = map.record(&security_key).ok_or("us_identity_key_unregistered")?;
            if record.conflict_state != ConflictState::None {
                return Err("us_identity_conflict".into());
            }
            Ok(())
        }
    }
}

/// C4: direct `O_NOFOLLOW` stream. `candle_csv::read` is forbidden because an
/// empty WAL on disk makes `check_readable` reject every read.
fn c4(
    root: &str,
    coordinate: &str,
    series: Option<&crate::data_integrity_ledger::SeriesLedgerSeries>,
) -> std::result::Result<CsvFacts, String> {
    let path = canonical(root, coordinate).map_err(|e| format!("coordinate: {e}"))?;
    let meta = match fs::symlink_metadata(&path) {
        Ok(meta) => meta,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            us_layout(root, coordinate, false)?;
            if series.is_some_and(|series| series.dates.iter().any(|d| d.observed_rows > 0)) {
                return Err("csv_missing_but_ledger_observed_rows".into());
            }
            return Ok(CsvFacts::absent());
        }
        Err(e) => return Err(format!("csv_stat: {e}")),
    };
    if meta.file_type().is_symlink() {
        return Err("csv_symlink".into());
    }
    if !meta.is_file() {
        return Err("csv_not_regular".into());
    }
    us_layout(root, coordinate, true)?;
    if meta.len() == 0 {
        return Err("empty_canonical_csv".into());
    }
    let file = open_nofollow(&path).map_err(|e| format!("csv_open: {e}"))?;
    let mut reader = BufReader::new(file);
    let mut aggregate = crate::data_integrity_ledger::SixColumnCsvDates::for_store_ref(
        root,
        coordinate,
    )
    .map_err(|e| format!("csv_series_key: {e}"))?;
    let mut hasher = Sha256::new();
    let mut rows = 0usize;
    let mut line = String::new();
    loop {
        line.clear();
        let read = reader
            .read_line(&mut line)
            .map_err(|e| format!("csv_read: {e}"))?;
        if read == 0 {
            break;
        }
        hasher.update(line.as_bytes());
        let text = line.strip_suffix('\n').unwrap_or(&line);
        let text = text.strip_suffix('\r').unwrap_or(text);
        if text.split(',').count() != 6 {
            return Err("csv_not_six_columns".into());
        }
        Row::parse(text).map_err(|e| format!("csv_row_parse: {e}"))?;
        aggregate.push(text).map_err(|e| format!("csv_aggregate: {e}"))?;
        rows += 1;
    }
    if rows == 0 {
        return Err("empty_canonical_csv".into());
    }
    let series = series.ok_or("csv_without_ledger_series")?;
    if !series.dates.iter().any(|date| date.observed_rows > 0) {
        return Err("csv_without_observed_ledger_dates".into());
    }
    let aggregate = aggregate.finish();
    for date in &series.dates {
        let found = aggregate.get(&date.trading_date);
        if date.observed_rows == 0 {
            if found.is_some_and(|(rows, _)| *rows > 0) {
                return Err("csv_rows_for_zero_ledger_date".into());
            }
            continue;
        }
        let matches = found.is_some_and(|(rows, hash)| {
            *rows == date.observed_rows && *hash == date.observed_rows_hash
        });
        if !matches {
            return Err("ledger_observed_rows_mismatch".into());
        }
    }
    let known: BTreeSet<&str> = series
        .dates
        .iter()
        .map(|date| date.trading_date.as_str())
        .collect();
    if let (Some(min), Some(max)) = (known.iter().min(), known.iter().max()) {
        for date in aggregate.keys() {
            if known.contains(date.as_str()) {
                continue;
            }
            if date.as_str() > *max {
                return Err("csv_new_date_after_ledger_max".into());
            }
            if date.as_str() >= *min {
                return Err("csv_missing_ledger_date_in_window".into());
            }
        }
    }
    Ok(CsvFacts {
        present: true,
        rows,
        sha256: hex::encode(hasher.finalize()),
        sibling_tmps: csv_sibling_tmps(&path),
    })
}

fn c5(root: &str, coordinate: &str, wal: &Path, check: &dyn Fn(&str) -> AnyResult<()>) -> Outcome {
    if wal != wal_path(root, coordinate) {
        return Err("wal_path_mismatch".into());
    }
    if let Err(error) = canonical(root, coordinate) {
        return Err(format!("coordinate: {error}"));
    }
    let descriptor = wal.with_extension("coordinate");
    let bytes = match read_nofollow_bounded(&descriptor, MAX_DESCRIPTOR_BYTES) {
        Ok(bytes) => bytes,
        Err(e) => return Err(format!("descriptor_read: {e}")),
    };
    if bytes != coordinate.as_bytes() {
        return Err("descriptor_mismatch".into());
    }
    // This is a pre-screen only. A refusal (including a global trust error)
    // falls through to the canonical path immediately below, which enforces the
    // full global/coordinate contract without cleanup hiding it.
    if let Err(error) = check(coordinate) {
        return Err(format!("scope: {error}"));
    }
    if let Err(error) = crate::candle_store::period_reset::check_ready(root, coordinate) {
        return Err(format!("period_reset: {error}"));
    }
    Ok(())
}
fn settled_matches(root: &str, targets: &BTreeSet<String>) -> std::result::Result<BTreeSet<String>, String> {
    let dir = directory(root);
    let entries = match fs::read_dir(&dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(BTreeSet::new()),
        Err(e) => return Err(format!("settled_scan: {e}")),
    };
    #[cfg(test)]
    let max_files = test_limits::settled_max_files().unwrap_or(MAX_SETTLED_SCAN_FILES);
    #[cfg(not(test))]
    let max_files = MAX_SETTLED_SCAN_FILES;
    let started = std::time::Instant::now();
    let mut files = 0usize;
    let mut matched = BTreeSet::new();
    for entry in entries {
        let path = entry.map_err(|e| format!("settled_scan: {e}"))?.path();
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or_default();
        if !name.ends_with(".settled.json") {
            continue;
        }
        files += 1;
        if files.is_multiple_of(4096) {
            crate::boot_recovery_metrics::progress(false, "empty_wal_settled_scan");
        }
        if files > max_files {
            return Err("settled_scan_cap_exceeded".into());
        }
        if started.elapsed().as_millis() as u64 > MAX_SETTLED_SCAN_WALL_MS {
            return Err("settled_scan_cap_exceeded".into());
        }
        let bytes = read_nofollow_bounded(&path, MAX_SETTLEMENT_BYTES)
            .map_err(|e| format!("settled_receipt_unreadable: {e}"))?;
        let receipt: SettlementCoordinate = serde_json::from_slice(&bytes)
            .map_err(|e| format!("settled_receipt_unreadable: {e}"))?;
        if targets.contains(&receipt.coordinate) {
            matched.insert(receipt.coordinate);
        }
    }
    Ok(matched)
}

#[derive(Deserialize)]
struct SettlementCoordinate {
    coordinate: String,
}

#[derive(Serialize)]
struct Receipt<'a> {
    schema_version: u32,
    coordinate: &'a str,
    coord_hash: String,
    wal_bytes: usize,
    wal_sha256: &'a str,
    csv_present: bool,
    csv_rows: usize,
    csv_sha256: &'a str,
    store_selection: &'a str,
    csv_sibling_tmps: &'a [String],
    archived_at_utc: String,
    checks: Checks,
}

#[derive(Serialize)]
struct Checks {
    c1: bool,
    c2: bool,
    c3: bool,
    c4: bool,
    c5: bool,
}

fn archive_and_remove(
    root: &str,
    candidate: &Candidate,
    handle: &StoreHandle,
) -> Outcome {
    let coordinate = candidate.coordinate.as_str();
    let bundle = Path::new(root)
        .join("candle-ingestion/wal-quarantine/empty-first-prepare")
        .join(format!(
            "{}-{}",
            sha(coordinate.as_bytes()),
            candidate.wal_sha256
        ));
    fs::create_dir_all(&bundle).map_err(|e| format!("archive_dir: {e}"))?;
    let dir = Dir::open_root(&bundle).map_err(|e| format!("archive_open: {e}"))?;
    let uid = unsafe { libc::geteuid() };
    dir.atomic_write("original.wal", &candidate.wal_bytes, uid, AtomicMode::Replace, false)
        .map_err(|e| format!("archive_wal: {e}"))?;
    dir.atomic_write(
        "original.coordinate",
        coordinate.as_bytes(),
        uid,
        AtomicMode::Replace,
        false,
    )
    .map_err(|e| format!("archive_coordinate: {e}"))?;
    let csv = canonical(root, coordinate).map_err(|e| format!("coordinate: {e}"))?;
    let marker_path = marker(&csv);
    let marker_bytes = match read_nofollow_bounded(&marker_path, MAX_SETTLEMENT_BYTES) {
        Ok(bytes) => {
            dir.atomic_write(
                "original.recovery-conflict",
                &bytes,
                uid,
                AtomicMode::Replace,
                false,
            )
            .map_err(|e| format!("archive_marker: {e}"))?;
            Some(bytes)
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(format!("archive_marker_read: {e}")),
    };
    let receipt = Receipt {
        schema_version: 1,
        coordinate,
        coord_hash: sha(coordinate.as_bytes()),
        wal_bytes: candidate.wal_bytes.len(),
        wal_sha256: &candidate.wal_sha256,
        csv_present: candidate.csv.present,
        csv_rows: candidate.csv.rows,
        csv_sha256: &candidate.csv.sha256,
        store_selection: candidate.selection,
        csv_sibling_tmps: &candidate.csv.sibling_tmps,
        archived_at_utc: chrono::Utc::now().to_rfc3339(),
        checks: Checks {
            c1: true,
            c2: true,
            c3: true,
            c4: true,
            c5: true,
        },
    };
    let body = serde_json::to_vec(&receipt).map_err(|e| format!("archive_receipt: {e}"))?;
    dir.atomic_write("receipt.json", &body, uid, AtomicMode::Replace, false)
        .map_err(|e| format!("archive_receipt: {e}"))?;
    let archived = read_nofollow_bounded(&bundle.join("original.wal"), (HEADER + MAX_FRAME) as u64)
        .map_err(|e| format!("archive_verify: {e}"))?;
    if sha(&archived) != candidate.wal_sha256 {
        return Err("archive_sha_mismatch".into());
    }
    if marker_bytes.is_some() {
        fs::remove_file(&marker_path).map_err(|e| format!("marker_unlink: {e}"))?;
        crate::backfill_util::sync_parent(&marker_path)
            .map_err(|e| format!("marker_sync: {e}"))?;
    }
    fs::remove_file(&candidate.wal).map_err(|e| format!("wal_unlink: {e}"))?;
    crate::backfill_util::sync_parent(&candidate.wal).map_err(|e| format!("wal_sync: {e}"))?;
    handle.set_projection_pending(coordinate, None);
    tracing::warn!(
        coordinate,
        wal_sha256 = %candidate.wal_sha256,
        archive = %bundle.display(),
        "empty-first-PREPARE WAL archived and cleared; recollect to restore data"
    );
    Ok(())
}

/// Two-stage startup batch. Likely candidates are found first; the old ledger
/// and `*.settled.json` are each read at most once. Every refusal is local.
pub(super) fn startup_cleanup(
    root: &str,
    selection: StoreSelection,
    view: &ReadView,
    handle: &StoreHandle,
    check: &dyn Fn(&str) -> AnyResult<()>,
    items: &[(String, PathBuf)],
) -> BTreeMap<String, CleanupOutcome> {
    let mut outcomes = BTreeMap::new();
    if items.is_empty() {
        return outcomes;
    }
    let budget = view.authority_budget();
    let mut probes: Vec<(String, PathBuf, Option<ProbedWal>)> = Vec::new();
    let mut targets = BTreeSet::new();
    for (coordinate, wal) in items {
        if crate::candle_store::collection_gate::is_shutting_down(root) {
            // Startup recovery re-checks the gate and stops; unfinished items
            // simply stay un-cleaned.
            return outcomes;
        }
        if *wal != wal_path(root, coordinate) {
            outcomes.insert(coordinate.clone(), CleanupOutcome::Refused {
                reason: "wal_path_mismatch".into(),
            });
            continue;
        }
        match probe_wal_bytes(wal, coordinate, Some(&budget)) {
            Ok(None) => {
                outcomes.insert(coordinate.clone(), CleanupOutcome::NotCandidate);
            }
            Ok(Some(probed)) => {
                targets.insert(coordinate.clone());
                probes.push((coordinate.clone(), wal.clone(), Some(probed)));
            }
            Err(reason) => {
                outcomes.insert(coordinate.clone(), CleanupOutcome::Refused { reason });
            }
        }
    }
    if targets.is_empty() {
        return outcomes;
    }
    let legacy = if selection == StoreSelection::Legacy {
        match view.legacy_series_subset(&targets) {
            Ok(series) => series,
            Err(error) => {
                for coordinate in &targets {
                    outcomes.insert(
                        coordinate.clone(),
                        CleanupOutcome::Refused {
                            reason: format!("legacy_ledger_read: {error}"),
                        },
                    );
                }
                return outcomes;
            }
        }
    } else {
        BTreeMap::new()
    };
    let mut candidates: Vec<Candidate> = Vec::new();
    for (coordinate, wal, probed) in probes {
        if crate::candle_store::collection_gate::is_shutting_down(root) {
            // Startup recovery re-checks the gate and stops; unfinished items
            // simply stay un-cleaned.
            return outcomes;
        }
        let Some(probed) = probed else { continue };
        let bytes = probed.bytes;
        let owned_series = if selection == StoreSelection::New {
            new_series(view, &coordinate)
        } else {
            None
        };
        let series = if selection == StoreSelection::New {
            owned_series.as_ref()
        } else {
            legacy.get(&coordinate)
        };
        let ledger = match selection {
            StoreSelection::New => c2_new(root, view, &coordinate),
            StoreSelection::Legacy | StoreSelection::NoStore => {
                c2_legacy(root, &coordinate, series)
            }
        };
        if let Err(reason) = ledger {
            outcomes.insert(coordinate, CleanupOutcome::Refused { reason });
            continue;
        }
        let csv = match c4(root, &coordinate, series) {
            Ok(csv) => csv,
            Err(reason) => {
                outcomes.insert(coordinate, CleanupOutcome::Refused { reason });
                continue;
            }
        };
        if let Err(reason) = c5(root, &coordinate, &wal, check) {
            outcomes.insert(coordinate, CleanupOutcome::Refused { reason });
            continue;
        }
        candidates.push(Candidate {
            wal_sha256: sha(&bytes),
            coordinate,
            wal,
            wal_bytes: bytes,
            csv,
            selection: selection_name(selection),
            _memory: probed._memory,
        });
    }
    if candidates.is_empty() {
        return outcomes;
    }
    let candidate_targets: BTreeSet<String> = candidates
        .iter()
        .map(|candidate| candidate.coordinate.clone())
        .collect();
    let matched = match settled_matches(root, &candidate_targets) {
        Ok(matched) => matched,
        Err(reason) => {
            for candidate in &candidates {
                outcomes.insert(
                    candidate.coordinate.clone(),
                    CleanupOutcome::Refused {
                        reason: reason.clone(),
                    },
                );
            }
            return outcomes;
        }
    };
    for candidate in candidates.drain(..) {
        if crate::candle_store::collection_gate::is_shutting_down(root) {
            // Startup recovery re-checks the gate and stops; unfinished items
            // simply stay un-cleaned.
            return outcomes;
        }
        if matched.contains(&candidate.coordinate) {
            outcomes.insert(
                candidate.coordinate,
                CleanupOutcome::Refused {
                    reason: "settled_receipt_present".into(),
                },
            );
            continue;
        }
        let csv_path = match canonical(root, &candidate.coordinate) {
            Ok(path) => path,
            Err(error) => {
                outcomes.insert(
                    candidate.coordinate,
                    CleanupOutcome::Refused {
                        reason: format!("coordinate: {error}"),
                    },
                );
                continue;
            }
        };
        let lock = crate::backfill_util::file_lock(&csv_path);
        let _guard = match lock.try_lock() {
            Ok(guard) => guard,
            Err(_) => {
                outcomes.insert(
                    candidate.coordinate,
                    CleanupOutcome::Refused {
                        reason: "writer_busy".into(),
                    },
                );
                continue;
            }
        };
        // Revalidate the evidence bytes and CSV under the coordinate lock.
        let current = match probe_wal_bytes(&candidate.wal, &candidate.coordinate, Some(&budget)) {
            Ok(Some(probed)) if sha(&probed.bytes) == candidate.wal_sha256 => probed,
            Ok(_) => {
                outcomes.insert(
                    candidate.coordinate,
                    CleanupOutcome::Refused {
                        reason: "wal_changed".into(),
                    },
                );
                continue;
            }
            Err(reason) => {
                outcomes.insert(
                    candidate.coordinate,
                    CleanupOutcome::Refused { reason },
                );
                continue;
            }
        };
        let locked_series = if selection == StoreSelection::New {
            new_series(view, &candidate.coordinate)
        } else {
            None
        };
        let series = if selection == StoreSelection::New {
            locked_series.as_ref()
        } else {
            legacy.get(&candidate.coordinate)
        };
        let csv = match c4(root, &candidate.coordinate, series) {
            Ok(csv) => csv,
            Err(reason) => {
                outcomes.insert(
                    candidate.coordinate,
                    CleanupOutcome::Refused { reason },
                );
                continue;
            }
        };
        if csv.present != candidate.csv.present
            || csv.rows != candidate.csv.rows
            || csv.sha256 != candidate.csv.sha256
        {
            outcomes.insert(
                candidate.coordinate,
                CleanupOutcome::Refused {
                    reason: "csv_changed".into(),
                },
            );
            continue;
        }
        let final_candidate = Candidate {
            wal_bytes: current.bytes,
            _memory: current._memory,
            ..candidate
        };        match archive_and_remove(root, &final_candidate, handle) {
            Ok(()) => {
                outcomes.insert(final_candidate.coordinate, CleanupOutcome::Cleaned);
            }
            Err(reason) => {
                outcomes.insert(
                    final_candidate.coordinate,
                    CleanupOutcome::Refused { reason },
                );
            }
        }
    }
    outcomes
}

/// Single-coordinate variant used by `prepare_period_reset` (`W`/`M`/`Y`).
/// The caller already holds the coordinate CSV lock, so no second lock is
/// acquired; the same bounded `*.settled.json` scan limits apply.
pub(super) fn cleanup_coordinate(
    root: &str,
    selection: StoreSelection,
    view: &ReadView,
    handle: &StoreHandle,
    check: &dyn Fn(&str) -> AnyResult<()>,
    coordinate: &str,
) -> CleanupOutcome {
    let wal = wal_path(root, coordinate);
    match wal.try_exists() {
        Ok(true) => {}
        Ok(false) => return CleanupOutcome::NotCandidate,
        Err(error) => {
            return CleanupOutcome::Refused {
                reason: format!("wal_stat: {error}"),
            }
        }
    }
    let budget = view.authority_budget();
    let probed = match probe_wal_bytes(&wal, coordinate, Some(&budget)) {
        Ok(Some(probed)) => probed,
        Ok(None) => return CleanupOutcome::NotCandidate,
        Err(reason) => return CleanupOutcome::Refused { reason },
    };
    let original_sha = sha(&probed.bytes);
    let series = match selection {
        StoreSelection::Legacy => {
            let mut targets = BTreeSet::new();
            targets.insert(coordinate.to_owned());
            match view.legacy_series_subset(&targets) {
                Ok(mut series) => series.remove(coordinate),
                Err(error) => {
                    return CleanupOutcome::Refused {
                        reason: format!("legacy_ledger_read: {error}"),
                    }
                }
            }
        }
        StoreSelection::New => new_series(view, coordinate),
        StoreSelection::NoStore => None,
    };
    let ledger = match selection {
        StoreSelection::New => c2_new(root, view, coordinate),
        StoreSelection::Legacy | StoreSelection::NoStore => {
            c2_legacy(root, coordinate, series.as_ref())
        }
    };
    if let Err(reason) = ledger {
        return CleanupOutcome::Refused { reason };
    }
    let csv = match c4(root, coordinate, series.as_ref()) {
        Ok(csv) => csv,
        Err(reason) => return CleanupOutcome::Refused { reason },
    };
    if let Err(reason) = c5(root, coordinate, &wal, check) {
        return CleanupOutcome::Refused { reason };
    }
    let targets: BTreeSet<String> = std::iter::once(coordinate.to_owned()).collect();
    let matched = match settled_matches(root, &targets) {
        Ok(matched) => matched,
        Err(reason) => return CleanupOutcome::Refused { reason },
    };
    if matched.contains(coordinate) {
        return CleanupOutcome::Refused {
            reason: "settled_receipt_present".into(),
        };
    }
    // The `prepare_period_reset` caller already holds the coordinate CSV lock.
    let current = match probe_wal_bytes(&wal, coordinate, Some(&budget)) {
        Ok(Some(probed)) if sha(&probed.bytes) == original_sha => probed,
        _ => {
            return CleanupOutcome::Refused {
                reason: "wal_changed".into(),
            }
        }
    };
    let candidate = Candidate {
        coordinate: coordinate.to_owned(),
        wal,
        wal_sha256: sha(&current.bytes),
        wal_bytes: current.bytes,
        csv,
        selection: selection_name(selection),
        _memory: current._memory,
    };
    match archive_and_remove(root, &candidate, handle) {
        Ok(()) => CleanupOutcome::Cleaned,
        Err(reason) => CleanupOutcome::Refused { reason },
    }
}

#[cfg(test)]
mod tests {
    use super::*;


    #[test]
    fn b48_torn_prepare_allocation_is_bounded_by_file_length() {
        let root_dir = crate::test_temp::TestTempDir::new("b48-torn-alloc");
        let wal = root_dir.to_path_buf().join("torn.wal");
        let mut bytes = [0u8; HEADER + 5];
        bytes[..4].copy_from_slice(MAGIC);
        bytes[4..8].copy_from_slice(&(MAX_FRAME as u32).to_be_bytes());
        bytes[HEADER..].copy_from_slice(br#"{"kin"#);
        fs::write(&wal, &bytes).unwrap();
        let probed = probe_wal_bytes(&wal, "candle-store/krx/D/005930.csv", None)
            .unwrap()
            .unwrap();
        assert_eq!(probed.bytes.len(), bytes.len());
        assert!(
            probed.bytes.capacity() <= bytes.len(),
            "capacity {} exceeds file length {}",
            probed.bytes.capacity(),
            bytes.len()
        );
        assert!(probed.bytes.capacity() < HEADER + MAX_FRAME);
    }

    #[test]
    fn b48_wal_over_single_frame_cap_is_refused_before_read() {
        let root_dir = crate::test_temp::TestTempDir::new("b48-wal-cap");
        let wal = root_dir.to_path_buf().join("cap.wal");
        let file = File::create(&wal).unwrap();
        file.set_len((HEADER + MAX_FRAME) as u64).unwrap();
        match probe_wal_bytes(
            &wal,
            "candle-store/krx/D/005930.csv",
            None,
        ) {
            Err(reason) => assert_eq!(reason, "wal_exceeds_single_frame_cap"),
            Ok(_) => panic!("oversized WAL was not refused"),
        }
    }

    #[test]
    fn b48_c1_prefix_classification_is_conservative() {
        let coordinate = "candle-store/krx/D/005930.csv";
        assert!(incomplete_first_prepare(&[], coordinate));
        assert!(incomplete_first_prepare(b"N", coordinate));
        assert!(incomplete_first_prepare(b"NCW2", coordinate));
        assert!(!incomplete_first_prepare(b"XXXX", coordinate));
        let mut header = [0u8; HEADER];
        header[..4].copy_from_slice(MAGIC);
        header[4..8].copy_from_slice(&60u32.to_be_bytes());
        assert!(incomplete_first_prepare(&header, coordinate));
        let mut torn = header.to_vec();
        torn.extend_from_slice(PREPARE_PREFIX);
        torn.extend_from_slice(&[0xff, 0xfe]);
        assert!(incomplete_first_prepare(&torn, coordinate));
        let mut wrong = header.to_vec();
        wrong.extend_from_slice(
            br#"{"kind":"PREPARE","tx_id":"t","coordinate":"candle-store/krx/D/OTHER.csv","#,
        );
        assert!(!incomplete_first_prepare(&wrong, coordinate));
    }
}
