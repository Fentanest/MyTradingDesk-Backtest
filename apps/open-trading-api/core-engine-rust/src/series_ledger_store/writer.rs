//! Bounded physical-v2 hot projection. Existing coordinates replace one payload;
//! new coordinates publish payload -> immutable page -> immutable root -> ACTIVE.
//! The metadata mutex is entered only for the latter and the current root is
//! re-read inside it, preventing same-bucket lost updates.

use super::{
    format::{
        self, decode_active, decode_coordinate, decode_page, decode_root, encode, logical_identity,
        ActiveV2, CoordinateEnvelopeV2, Identity, MetadataEntryV2,
        MetadataPageV2, MetadataRootV2, PageRefV2, ProjectionReceiptV2,
    },
    owner::{ExclusivePurpose, NewWritePermit, StoreHandle},
    paths::{self, AtomicMode},
    reader, ErrorKind, Result, StoreError,
};
#[path = "publication_intent.rs"]
mod intent;
pub(crate) use intent::{cleanup_settled_publication, redo_new_coordinate};
pub(crate) use intent::{wf1_metrics_snapshot, Wf1MetricsSnapshot};

use crate::{
    candle_csv::Row,
    data_integrity_ledger::{project_wal_coordinate, ReconcileLimits, SeriesScanStats},
};
use chrono::{DateTime, Utc};
use std::{
    collections::{BTreeMap, HashMap},
    io,
    path::Path,
    sync::Arc,
    time::Instant,
};

/// Fresh-install bootstrap: only a genuinely empty installation may start as
/// physical-v2. An existing legacy store (CSV or ledger present) or a store
/// already at some other selection is left untouched (`Ok(false)`).
pub(crate) fn initialize_empty_new_store(
    data_root: &Path,
    now: DateTime<Utc>,
    limits: ReconcileLimits,
) -> Result<bool> {
    let handle = StoreHandle::for_registered_root(data_root)?;
    if reader::select(&handle)? != reader::StoreSelection::NoStore {
        return Ok(false);
    }
    let store = data_root.join("candle-store");
    if csv_exists_below(&store)? {
        return Ok(false);
    }
    let _lease = match handle.try_exclusive(ExclusivePurpose::BootstrapEmptyNew) {
        Ok(lease) => lease,
        // Another writer activated a store between the checks above.
        Err(error) if error.kind == ErrorKind::NewActiveReadOnly => return Ok(false),
        Err(error) => return Err(error),
    };
    // Recheck under the exclusive generation lease: the decision to create a
    // new store is made once, with no concurrent writer.
    if reader::select(&handle)? != reader::StoreSelection::NoStore {
        return Ok(false);
    }
    if csv_exists_below(&store)? {
        return Ok(false);
    }
    let epoch = fresh_epoch()?;
    let mut pages = Vec::with_capacity(256);
    for index in 0..256 {
        let bucket = format!("{index:02x}");
        let page = MetadataPageV2 {
            physical_format_version: 2,
            ledger_epoch: epoch.clone(),
            bucket: bucket.clone(),
            entries: Vec::new(),
        };
        let bytes = encode(&page)?;
        if bytes.len() > handle.caps.max_metadata_page_bytes {
            return Err(StoreError::new(
                ErrorKind::CapacityExceeded,
                "fresh metadata page cap",
            ));
        }
        let digest = format::sha(&bytes);
        let path = paths::page_ref(&epoch, &bucket, &digest);
        handle
            .namespace
            .atomic_write(&path, &bytes, handle.uid, AtomicMode::CreateOnly, true)?;
        handle.namespace.sync_file_chain(&path, handle.uid)?;
        pages.push(PageRefV2 {
            bucket,
            path,
            sha256: digest,
        });
    }
    let root = MetadataRootV2 {
        physical_format_version: 2,
        ledger_epoch: epoch.clone(),
        metadata_generation: 1,
        logical_schema_version: 1,
        reconciled_at: now.to_rfc3339(),
        window_start: String::new(),
        window_end: String::new(),
        scan_complete: true,
        stats: SeriesScanStats {
            files_discovered: 0,
            series_scanned: 0,
            bytes_read: 0,
            entries_written: 0,
            limits,
        },
        pages,
    };
    let root_bytes = encode(&root)?;
    if root_bytes.len() > handle.caps.max_metadata_root_bytes {
        return Err(StoreError::new(
            ErrorKind::CapacityExceeded,
            "fresh metadata root cap",
        ));
    }
    let root_path = paths::root_ref(&epoch, 1);
    handle.namespace.atomic_write(
        &root_path,
        &root_bytes,
        handle.uid,
        AtomicMode::CreateOnly,
        true,
    )?;
    handle
        .namespace
        .sync_file_chain(&root_path, handle.uid)?;
    let active = ActiveV2 {
        physical_format_version: 2,
        ledger_epoch: epoch,
        metadata_generation: 1,
        metadata_root_ref: root_path,
        metadata_root_sha256: format::sha(&root_bytes),
        migration_id: "fresh-install-v2".into(),
    };
    reader::validate_root(&active, &root)?;
    let active_bytes = encode(&active)?;
    if active_bytes.len() > handle.caps.max_metadata_root_bytes {
        return Err(StoreError::new(
            ErrorKind::CapacityExceeded,
            "fresh ACTIVE cap",
        ));
    }
    handle.namespace.atomic_write(
        "ACTIVE.json",
        &active_bytes,
        handle.uid,
        AtomicMode::CreateOnly,
        false,
    )?;
    handle.clear_readiness();
    if reader::select(&handle)? != reader::StoreSelection::New {
        return Err(StoreError::new(
            ErrorKind::StorageUnavailable,
            "fresh ACTIVE not observed",
        ));
    }
    Ok(true)
}

/// Any canonical CSV means this is a legacy store to recover, not a fresh
/// installation. Non-CSV files never elevate a new store by themselves.
fn csv_exists_below(dir: &Path) -> Result<bool> {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(StoreError::storage("fresh store scan", error)),
    };
    for entry in entries {
        let entry = entry.map_err(|error| StoreError::storage("fresh store scan", error))?;
        let file_type = entry
            .file_type()
            .map_err(|error| StoreError::storage("fresh store scan", error))?;
        if file_type.is_dir() {
            if csv_exists_below(&entry.path())? {
                return Ok(true);
            }
        } else if file_type.is_file()
            && entry
                .path()
                .extension()
                .is_some_and(|ext| ext.to_string_lossy().eq_ignore_ascii_case("csv"))
        {
            return Ok(true);
        }
    }
    Ok(false)
}

fn fresh_epoch() -> Result<String> {
    let mut random = [0u8; 32];
    let mut at = 0;
    while at < random.len() {
        let n = unsafe { libc::getrandom(random[at..].as_mut_ptr().cast(), random.len() - at, 0) };
        if n < 0 {
            let error = std::io::Error::last_os_error();
            if error.kind() == std::io::ErrorKind::Interrupted {
                continue;
            }
            return Err(StoreError::storage("fresh ledger entropy", error));
        }
        if n == 0 {
            return Err(StoreError::new(
                ErrorKind::StorageUnavailable,
                "empty fresh ledger entropy",
            ));
        }
        at += n as usize;
    }
    Ok(hex::encode(random))
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HotWriteMetrics {
    pub coordinate_payload_reads: usize,
    pub coordinate_payload_writes: usize,
    pub unrelated_coordinate_payload_reads: usize,
    pub unrelated_coordinate_payload_writes: usize,
    pub metadata_page_reads: usize,
    pub metadata_page_writes: usize,
    pub metadata_root_reads: usize,
    pub metadata_root_writes: usize,
    pub active_writes: usize,
    pub full_index_rewrites: usize,
    pub whole_ledger_parse_sorts: usize,
    pub elapsed_micros: u128,
    pub new_coordinate: bool,
}

#[derive(Clone, Debug)]
pub struct HotCommit {
    pub epoch: String,
    pub metadata_generation: u64,
    pub projection_digest: String,
    pub metrics: HotWriteMetrics,
    published_root_sha256: Option<String>,
    /// Exact receipt binding of the payload bytes atomically written by this
    /// commit, used by the WAL path to seed its verified-receipt cache.
    pub(crate) verified_receipt: Option<CommittedReceiptMeta>,
}

#[derive(Clone, Debug)]
pub(crate) struct CommittedReceiptMeta {
    pub payload_ref: String,
    pub payload_sha256: String,
    pub eligibility_digest: String,
    pub receipt: ProjectionReceiptV2,
}

struct Latest {
    active: ActiveV2,
    root: MetadataRootV2,
    page: Arc<MetadataPageV2>,
    page_stamp: paths::FileStamp,
    page_index: usize,
}

fn read_active(handle: &StoreHandle) -> Result<ActiveV2> {
    let active_raw = handle.namespace.read(
        "ACTIVE.json",
        handle.uid,
        handle.caps.max_metadata_root_bytes,
    )?;
    let (active, _) = decode_active(&active_raw.bytes, &handle.caps)?;
    if active.metadata_root_ref != paths::root_ref(&active.ledger_epoch, active.metadata_generation)
    {
        return Err(StoreError::new(ErrorKind::InvalidPath, "active root ref"));
    }
    Ok(active)
}

fn latest(handle: &StoreHandle, coordinate: &str, metrics: &mut HotWriteMetrics) -> Result<Latest> {
    let active_raw = handle.namespace.read(
        "ACTIVE.json",
        handle.uid,
        handle.caps.max_metadata_root_bytes,
    )?;
    let (active, _) = decode_active(&active_raw.bytes, &handle.caps)?;
    if active.metadata_root_ref != paths::root_ref(&active.ledger_epoch, active.metadata_generation)
    {
        return Err(StoreError::new(ErrorKind::InvalidPath, "active root ref"));
    }
    let root_raw = handle.namespace.read(
        &active.metadata_root_ref,
        handle.uid,
        handle.caps.max_metadata_root_bytes,
    )?;
    metrics.metadata_root_reads += 1;
    if root_raw.sha256 != active.metadata_root_sha256 {
        return Err(format::invalid("metadata root digest"));
    }
    // Content-addressed reuse only after the exact on-disk SHA-256 matched;
    // the decoded root must still validate against the active epoch.
    let cached_root = reader::root_cache_hit(handle, &active_raw, &root_raw);
    let root = match &cached_root {
        Some(cached) => cached.root().clone(),
        None => decode_root(&root_raw.bytes, &handle.caps)?.0,
    };
    reader::validate_root(&active, &root)?;
    let digest = format::sha(coordinate.as_bytes());
    let page_index = usize::from_str_radix(&digest[..2], 16)
        .map_err(|_| format::invalid("coordinate bucket"))?;
    let reference = &root.pages[page_index];
    let page_raw = handle.namespace.read(
        &reference.path,
        handle.uid,
        handle.caps.max_metadata_page_bytes,
    )?;
    metrics.metadata_page_reads += 1;
    if page_raw.sha256 != reference.sha256 {
        return Err(format::invalid("metadata page digest"));
    }
    // Same content-addressed reuse/insert as the reader page cache: only after
    // the immutable page digest matched the active root. A miss populates the
    // cache and hits reuse the shared Arc without cloning the page.
    let (page, _) = reader::decode_page_cached(handle, &page_raw)?;
    if page.ledger_epoch != active.ledger_epoch || page.bucket != reference.bucket {
        return Err(format::invalid("root/page binding"));
    }
    Ok(Latest {
        active,
        root,
        page,
        page_stamp: page_raw.stamp,
        page_index,
    })
}

fn map_projection(error: anyhow::Error) -> StoreError {
    // Keep calendar/storage and capacity errors typed for pending diagnostics.
    let error = match error.downcast::<StoreError>() {
        Ok(error) => return error,
        Err(error) => error,
    };
    if let Some(io) = error.downcast_ref::<io::Error>() {
        return StoreError::storage(
            "coordinate projection",
            io::Error::new(io.kind(), io.to_string()),
        );
    }
    StoreError::new(
        ErrorKind::InvalidFormat,
        crate::candle_wal::bounded_error_chain(&error),
    )
}

fn envelope(
    epoch: &str,
    logical: crate::data_integrity_ledger::SeriesLedgerSeries,
    tx_id: &str,
    new_sha: &str,
) -> Result<(CoordinateEnvelopeV2, Vec<u8>, String)> {
    if tx_id.is_empty() || !format::is_hex(new_sha, 64) {
        return Err(format::invalid("receipt tx/new sha"));
    }
    let logical_bytes = encode(&logical)?;
    let digest = format::sha(&logical_bytes);
    let value = CoordinateEnvelopeV2 {
        physical_format_version: 2,
        ledger_epoch: epoch.to_owned(),
        logical,
        projection_receipt: Some(ProjectionReceiptV2 {
            tx_id: tx_id.to_owned(),
            new_sha: new_sha.to_owned(),
            projection_digest: digest.clone(),
            ledger_epoch: epoch.to_owned(),
        }),
    };
    // Splice the already serialized logical bytes into the exact serde field
    // order instead of serializing the multi-megabyte logical image twice.
    let mut bytes = Vec::with_capacity(logical_bytes.len() + 256);
    bytes.extend_from_slice(b"{\"physical_format_version\":2,\"ledger_epoch\":");
    bytes.extend_from_slice(&encode(&epoch)?);
    bytes.extend_from_slice(b",\"logical\":");
    bytes.extend_from_slice(&logical_bytes);
    bytes.extend_from_slice(b",\"projection_receipt\":{\"tx_id\":");
    bytes.extend_from_slice(&encode(&tx_id)?);
    bytes.extend_from_slice(b",\"new_sha\":");
    bytes.extend_from_slice(&encode(&new_sha)?);
    bytes.extend_from_slice(b",\"projection_digest\":");
    bytes.extend_from_slice(&encode(&digest)?);
    bytes.extend_from_slice(b",\"ledger_epoch\":");
    bytes.extend_from_slice(&encode(&epoch)?);
    bytes.extend_from_slice(b"}}");
    Ok((value, bytes, digest))
}

/// Create-only write whose directory durability is deferred: the file data is
/// fsynced (fresh temp file, or the existing file on collision) and renamed,
/// but no directory is synced. The caller MUST `sync_dirs_of` every path
/// written here before any dependent publication step.
pub(super) fn write_immutable_deferred(
    handle: &StoreHandle,
    path: &str,
    bytes: &[u8],
    cap: usize,
) -> Result<()> {
    if bytes.len() > cap {
        return Err(StoreError::new(
            ErrorKind::CapacityExceeded,
            format!("immutable file cap: {path}"),
        ));
    }
    match handle.namespace.atomic_write_deferred_dirs(
        path,
        bytes,
        handle.uid,
        AtomicMode::CreateOnly,
        true,
    ) {
        Ok(_) => Ok(()),
        Err(error) if error.io.as_ref().and_then(io::Error::raw_os_error) == Some(libc::EEXIST) => {
            let existing = handle.namespace.read(path, handle.uid, cap)?;
            if existing.bytes == bytes {
                handle.namespace.sync_file(path, handle.uid)
            } else {
                Err(StoreError::new(
                    ErrorKind::IdentityMismatch,
                    format!("immutable path collision: {path}"),
                ))
            }
        }
        Err(error) => Err(error),
    }
}

fn write_immutable(handle: &StoreHandle, path: &str, bytes: &[u8], cap: usize) -> Result<()> {
    if bytes.len() > cap {
        return Err(StoreError::new(
            ErrorKind::CapacityExceeded,
            format!("immutable file cap: {path}"),
        ));
    }
    match handle
        .namespace
        .atomic_write(path, bytes, handle.uid, AtomicMode::CreateOnly, true)
    {
        Ok(_) => Ok(()),
        Err(error) if error.io.as_ref().and_then(io::Error::raw_os_error) == Some(libc::EEXIST) => {
            let existing = handle.namespace.read(path, handle.uid, cap)?;
            if existing.bytes == bytes {
                handle.namespace.sync_file_chain(path, handle.uid)
            } else {
                Err(StoreError::new(
                    ErrorKind::IdentityMismatch,
                    format!("immutable path collision: {path}"),
                ))
            }
        }
        Err(error) => Err(error),
    }
}

fn validate_entry(
    handle: &StoreHandle,
    epoch: &str,
    coordinate: &str,
    identity: &Identity,
    entry: &MetadataEntryV2,
) -> Result<()> {
    if &entry.identity() != identity
        || entry.store_ref != coordinate
        || entry.payload_ref != paths::payload_ref(epoch, coordinate)
    {
        return Err(StoreError::new(
            ErrorKind::IdentityMismatch,
            "metadata coordinate binding",
        ));
    }
    if (handle.resolver)(coordinate).as_ref() != Some(identity) {
        return Err(StoreError::new(
            ErrorKind::IdentityMismatch,
            "resolver changed during projection",
        ));
    }
    Ok(())
}

#[derive(Clone, Copy)]
enum ProjectionInput<'a> { Rows(&'a [Row]), Summary(&'a crate::candle_authority::projection::Summary) }

struct ExistingWrite<'a> {
    data_root: &'a str,
    handle: &'a StoreHandle,
    latest: &'a Latest,
    entry: &'a MetadataEntryV2,
    identity: &'a Identity,
    coordinate: &'a str,
    rows: ProjectionInput<'a>,
    error: Option<&'a str>,
    tx_id: &'a str,
    new_sha: &'a str,
    replace_image: bool,
}

fn prepare_existing(
    request: ExistingWrite<'_>,
    metrics: &mut HotWriteMetrics,
) -> Result<PreparedProjection> {
    let ExistingWrite {
        data_root,
        handle,
        latest,
        entry,
        identity,
        coordinate,
        rows,
        error,
        tx_id,
        new_sha,
        replace_image,
    } = request;
    validate_entry(
        handle,
        &latest.active.ledger_epoch,
        coordinate,
        identity,
        entry,
    )?;
    let raw = handle.namespace.read(
        &entry.payload_ref,
        handle.uid,
        handle.caps.max_coordinate_bytes,
    )?;
    metrics.coordinate_payload_reads += 1;
    let (current, _) = decode_coordinate(&raw.bytes, &handle.caps)?;
    if current.ledger_epoch != latest.active.ledger_epoch
        || current.logical.store_ref != coordinate
        || logical_identity(&current.logical) != *identity
        || current.logical.eligibility != entry.eligibility
    {
        return Err(StoreError::new(
            ErrorKind::IdentityMismatch,
            "payload identity/eligibility binding",
        ));
    }
    let projected = match rows {
        ProjectionInput::Rows(rows) => crate::data_integrity_ledger::project_wal_image(
            data_root, coordinate, Some(current.logical), rows, error, replace_image,
        ),
        ProjectionInput::Summary(summary) => crate::data_integrity_ledger::project_wal_summary(
            data_root, coordinate, Some(current.logical), summary, error, replace_image,
        ),
    }.map_err(map_projection)?;
    // A hot update may never mutate eligibility; reconcile owns that metadata.
    if projected.eligibility != entry.eligibility {
        return Err(StoreError::new(
            ErrorKind::IdentityMismatch,
            "hot projection changed eligibility",
        ));
    }
    let (projected, bytes, digest) =
        envelope(&latest.active.ledger_epoch, projected, tx_id, new_sha)?;
    if bytes.len() > handle.caps.max_coordinate_bytes
        || projected.logical.dates.len() > handle.caps.max_coordinate_dates
    {
        return Err(StoreError::new(
            ErrorKind::CapacityExceeded,
            "coordinate byte/date cap",
        ));
    }
    let verified_receipt = CommittedReceiptMeta {
        payload_ref: entry.payload_ref.clone(),
        payload_sha256: format::sha(&bytes),
        eligibility_digest: format::sha(&encode(&entry.eligibility)?),
        receipt: projected
            .projection_receipt
            .clone()
            .ok_or_else(|| format::invalid("committed receipt absent"))?,
    };
    Ok(PreparedProjection {
        payload_ref: entry.payload_ref.clone(),
        payload_bytes: bytes,
        replace_payload: true,
        publication: None,
        commit: HotCommit {
            epoch: latest.active.ledger_epoch.clone(),
            metadata_generation: latest.active.metadata_generation,
            projection_digest: digest,
            metrics: metrics.clone(),
            published_root_sha256: None,
            verified_receipt: Some(verified_receipt),
        },
    })
}

struct VerifiedBucket {
    path: String,
    sha256: String,
    stamp: paths::FileStamp,
    entries: Vec<(Arc<str>, Arc<Identity>)>,
    cost: usize,
}

/// Per-handle record of the 256 metadata pages already SHA-256/decode
/// verified for one ledger epoch. A page is trusted again only while its
/// referenced path+sha256 are unchanged AND a no-follow `fstatat` stamp
/// (dev/inode/len/mtime/ctime) still equals the stamp taken while it was read.
/// Any mismatch or error falls back to the full read+verify (fail-closed).
pub(crate) struct VerifiedMetadataIndex {
    ledger_epoch: String,
    buckets: Vec<Option<VerifiedBucket>>,
    total_series: usize,
    store_refs: HashMap<Arc<str>, usize>,
    identities: BTreeMap<Arc<Identity>, usize>,
    estimated_bytes: usize,
}

impl VerifiedMetadataIndex {
    /// Retained only while its own estimate stays within the cap; otherwise
    /// the caller drops it and the next commit does the full uncached scan.
    pub(crate) fn retainable(&self, budget_cap: usize) -> bool {
        self.estimated_bytes <= budget_cap
    }
    #[cfg(test)]
    pub(crate) fn estimated_bytes(&self) -> usize {
        self.estimated_bytes
    }
    fn new(ledger_epoch: &str) -> Self {
        Self {
            ledger_epoch: ledger_epoch.to_owned(),
            buckets: (0..256).map(|_| None).collect(),
            total_series: 0,
            store_refs: HashMap::new(),
            identities: BTreeMap::new(),
            estimated_bytes: std::mem::size_of::<Self>() + 256 * std::mem::size_of::<Option<VerifiedBucket>>(),
        }
    }
    fn remove_bucket(&mut self, index: usize) {
        let Some(old) = self.buckets[index].take() else {
            return;
        };
        self.estimated_bytes = self.estimated_bytes.saturating_sub(old.cost);
        self.total_series = self.total_series.saturating_sub(old.entries.len());
        for (store_ref, identity) in old.entries {
            if let Some(count) = self.store_refs.get_mut(&store_ref) {
                *count -= 1;
                if *count == 0 {
                    self.store_refs.remove(&store_ref);
                }
            }
            if let Some(count) = self.identities.get_mut(&identity) {
                *count -= 1;
                if *count == 0 {
                    self.identities.remove(&identity);
                }
            }
        }
    }
    fn replace_bucket(
        &mut self,
        index: usize,
        reference: &PageRefV2,
        stamp: paths::FileStamp,
        page: &MetadataPageV2,
    ) -> Result<()> {
        self.remove_bucket(index);
        let total = self
            .total_series
            .checked_add(page.entries.len())
            .ok_or_else(|| StoreError::new(ErrorKind::CapacityExceeded, "series count"))?;
        let mut cost = reference.path.len() + reference.sha256.len() + 128;
        let mut entries = Vec::with_capacity(page.entries.len());
        for entry in &page.entries {
            let store_ref: Arc<str> = Arc::from(entry.store_ref.as_str());
            let identity = Arc::new(entry.identity());
            // store_ref and Identity are each allocated once and shared by the
            // bucket list and the maps; 160 B covers map/Arc/Vec overhead.
            cost += std::mem::size_of::<Identity>()
                + store_ref.len()
                + identity.asset.len()
                + identity.market.len()
                + identity.venue.len()
                + identity.symbol.len()
                + identity.timeframe.len()
                + 160;
            *self.store_refs.entry(store_ref.clone()).or_insert(0) += 1;
            *self.identities.entry(identity.clone()).or_insert(0) += 1;
            entries.push((store_ref, identity));
        }
        self.total_series = total;
        self.estimated_bytes = self.estimated_bytes.saturating_add(cost);
        self.buckets[index] = Some(VerifiedBucket {
            path: reference.path.clone(),
            sha256: reference.sha256.clone(),
            stamp,
            entries,
            cost,
        });
        Ok(())
    }
}

fn refresh_index(
    handle: &StoreHandle,
    latest: &Latest,
    idx: &mut VerifiedMetadataIndex,
    metrics: &mut HotWriteMetrics,
) -> Result<()> {
    for (index, reference) in latest.root.pages.iter().enumerate() {
        if index == latest.page_index {
            let same = idx.buckets[index].as_ref().is_some_and(|b| {
                b.path == reference.path && b.sha256 == reference.sha256 && b.stamp == latest.page_stamp
            });
            if !same {
                idx.replace_bucket(index, reference, latest.page_stamp, &latest.page)?;
            }
            continue;
        }
        if let Some(cached) = idx.buckets[index]
            .as_ref()
            .filter(|b| b.path == reference.path && b.sha256 == reference.sha256)
        {
            let current = handle.namespace.stat_regular(
                &reference.path,
                handle.uid,
                handle.caps.max_metadata_page_bytes,
            )?;
            if current == cached.stamp {
                continue;
            }
        }
        let raw = handle.namespace.read(
            &reference.path,
            handle.uid,
            handle.caps.max_metadata_page_bytes,
        )?;
        metrics.metadata_page_reads += 1;
        if raw.sha256 != reference.sha256 {
            return Err(format::invalid("metadata page digest"));
        }
        let page = decode_page(&raw.bytes, &handle.caps)?.0;
        idx.replace_bucket(index, reference, raw.stamp, &page)?;
    }
    Ok(())
}

fn validate_new_identity_and_count(
    handle: &StoreHandle,
    latest: &Latest,
    identity: &Identity,
    coordinate: &str,
    metrics: &mut HotWriteMetrics,
) -> Result<()> {
    let budget_cap = handle.caps.max_metadata_lock_pin_cache_bytes;
    let mut guard = handle
        .metadata_index
        .lock()
        .map_err(|_| StoreError::new(ErrorKind::OwnerMismatch, "metadata index poisoned"))?;
    // Taking the index out means every early error leaves the slot empty.
    let mut idx = match guard.take() {
        Some(idx) if idx.ledger_epoch == latest.active.ledger_epoch => idx,
        _ => VerifiedMetadataIndex::new(&latest.active.ledger_epoch),
    };
    if let Err(error) = refresh_index(handle, latest, &mut idx, metrics) {
        return Err(error);
    }
    let verdict = if idx.store_refs.contains_key(coordinate) || idx.identities.contains_key(identity) {
        Err(StoreError::new(
            ErrorKind::IdentityMismatch,
            "new coordinate collides with existing store_ref/identity",
        ))
    } else if idx.total_series >= handle.caps.max_series {
        Err(StoreError::new(ErrorKind::CapacityExceeded, "series cap"))
    } else {
        Ok(())
    };
    // The snapshot is fully verified even when the candidate is rejected.
    if idx.retainable(budget_cap) {
        *guard = Some(idx);
    }
    verdict
}

#[allow(clippy::too_many_arguments)]
fn project_new(
    data_root: &str,
    handle: &StoreHandle,
    epoch: &str,
    identity: &Identity,
    coordinate: &str,
    rows: &[Row],
    error: Option<&str>,
    tx_id: &str,
    new_sha: &str,
) -> Result<(CoordinateEnvelopeV2, Vec<u8>, String)> {
    let projected =
        project_wal_coordinate(data_root, coordinate, None, rows, error).map_err(map_projection)?;
    if logical_identity(&projected) != *identity || projected.store_ref != coordinate {
        return Err(StoreError::new(
            ErrorKind::IdentityMismatch,
            "new projection identity",
        ));
    }
    let (new_envelope, payload_bytes, digest) = envelope(epoch, projected, tx_id, new_sha)?;
    if payload_bytes.len() > handle.caps.max_coordinate_bytes
        || new_envelope.logical.dates.len() > handle.caps.max_coordinate_dates
    {
        return Err(StoreError::new(
            ErrorKind::CapacityExceeded,
            "new coordinate cap",
        ));
    }
    Ok((new_envelope, payload_bytes, digest))
}

fn prepare_new(
    handle: &StoreHandle,
    mut latest: Latest,
    identity: &Identity,
    coordinate: &str,
    (new_envelope, payload_bytes, digest): (CoordinateEnvelopeV2, Vec<u8>, String),
    tx_id: &str,
    metrics: &mut HotWriteMetrics,
) -> Result<PreparedProjection> {
    handle.check_startup_write()?;
    if latest.active.ledger_epoch != new_envelope.ledger_epoch {
        return Err(StoreError::new(
            ErrorKind::UnknownActivation,
            "projection epoch changed",
        ));
    }
    let base_root_sha = latest.active.metadata_root_sha256.clone();
    validate_new_identity_and_count(handle, &latest, identity, coordinate, metrics)?;
    let payload_ref = paths::payload_ref(&latest.active.ledger_epoch, coordinate);
    // The path is mutable after publication. An identical-identity orphan from
    // a failed prior publication may be replaced; a hash/identity collision may not.
    if handle.namespace.exists(&payload_ref)? {
        let raw =
            handle
                .namespace
                .read(&payload_ref, handle.uid, handle.caps.max_coordinate_bytes)?;
        let existing = decode_coordinate(&raw.bytes, &handle.caps)?.0;
        if existing.logical.store_ref != coordinate
            || logical_identity(&existing.logical) != *identity
            || existing.ledger_epoch != latest.active.ledger_epoch
        {
            return Err(StoreError::new(
                ErrorKind::IdentityMismatch,
                "orphan payload collision",
            ));
        }
    }
    let replace_payload = handle.namespace.exists(&payload_ref)?;
    let prepared_payload_ref = payload_ref.clone();
    let verified_receipt = CommittedReceiptMeta {
        payload_ref: prepared_payload_ref.clone(),
        payload_sha256: format::sha(&payload_bytes),
        eligibility_digest: format::sha(&encode(&new_envelope.logical.eligibility)?),
        receipt: new_envelope
            .projection_receipt
            .clone()
            .ok_or_else(|| format::invalid("committed receipt absent"))?,
    };

    let mut page = (*latest.page).clone();
    page.entries.push(MetadataEntryV2::from_logical(
        &new_envelope.logical,
        payload_ref,
    ));
    page
        .entries
        .sort_by(|left, right| left.store_ref.cmp(&right.store_ref));
    let page_bytes = encode(&page)?;
    if page_bytes.len() > handle.caps.max_metadata_page_bytes {
        return Err(StoreError::new(
            ErrorKind::CapacityExceeded,
            "metadata page cap",
        ));
    }
    let page_sha = format::sha(&page_bytes);
    let page_path = paths::page_ref(&latest.active.ledger_epoch, &page.bucket, &page_sha);
    latest.root.pages[latest.page_index].path = page_path.clone();
    latest.root.pages[latest.page_index].sha256 = page_sha;
    // Preserve unpublished roots and reserved candidates. Gaps are allowed;
    // never overwrite A's g+1 just to let B make progress.
    latest.root.metadata_generation =
        intent::available_generation(handle, &latest.active, coordinate, tx_id)?;
    let root_bytes = encode(&latest.root)?;
    if root_bytes.len() > handle.caps.max_metadata_root_bytes {
        return Err(StoreError::new(
            ErrorKind::CapacityExceeded,
            "metadata root cap",
        ));
    }
    let root_path = paths::root_ref(&latest.active.ledger_epoch, latest.root.metadata_generation);
    let active = ActiveV2 {
        physical_format_version: 2,
        ledger_epoch: latest.active.ledger_epoch.clone(),
        metadata_generation: latest.root.metadata_generation,
        metadata_root_ref: root_path.clone(),
        metadata_root_sha256: format::sha(&root_bytes),
        migration_id: latest.active.migration_id,
    };
    let active_bytes = encode(&active)?;
    for (path, bytes, cap) in [
        (&page_path, &page_bytes, handle.caps.max_metadata_page_bytes),
        (&root_path, &root_bytes, handle.caps.max_metadata_root_bytes),
    ] {
        if handle.namespace.exists(path)?
            && handle.namespace.read(path, handle.uid, cap)?.bytes != *bytes
        {
            return Err(StoreError::new(
                ErrorKind::IdentityMismatch,
                "immutable publication collision",
            ));
        }
    }
    if active_bytes.len() > handle.caps.max_metadata_root_bytes {
        return Err(StoreError::new(ErrorKind::CapacityExceeded, "ACTIVE cap"));
    }
    Ok(PreparedProjection {
        payload_ref: prepared_payload_ref,
        payload_bytes,
        replace_payload,
        publication: Some(PreparedMetadata {
            base_root_sha,
            page_path,
            page_bytes,
            root_path,
            root_bytes,
            active_bytes,
        }),
        commit: HotCommit {
            epoch: active.ledger_epoch,
            metadata_generation: active.metadata_generation,
            projection_digest: digest,
            metrics: metrics.clone(),
            published_root_sha256: None,
            verified_receipt: Some(verified_receipt),
        },
    })
}

struct PreparedMetadata {
    base_root_sha: String,
    page_path: String,
    page_bytes: Vec<u8>,
    root_path: String,
    root_bytes: Vec<u8>,
    active_bytes: Vec<u8>,
}
struct PreparedProjection {
    payload_ref: String,
    payload_bytes: Vec<u8>,
    replace_payload: bool,
    publication: Option<PreparedMetadata>,
    commit: HotCommit,
}
impl PreparedProjection {
    fn publish(&self, handle: &StoreHandle) -> Result<HotCommit> {
        handle.check_startup_write()?;
        // Files are fsynced once each (inside the atomic write); every
        // directory on their chains is then synced once, before ACTIVE.json.
        let mut written: Vec<&str> = vec![self.payload_ref.as_str()];
        // The canonical payload replaces an existing file at the same path;
        // only the file inode and its immediate parent need fsync.
        if self.replace_payload && self.publication.is_none() {
            handle.namespace.atomic_write(
                &self.payload_ref,
                &self.payload_bytes,
                handle.uid,
                AtomicMode::Replace,
                false,
            )?;
        } else {
            if self.replace_payload {
                handle.namespace.atomic_write_deferred_dirs(
                    &self.payload_ref,
                    &self.payload_bytes,
                    handle.uid,
                    AtomicMode::Replace,
                    false,
                )?;
            } else {
                write_immutable_deferred(
                    handle,
                    &self.payload_ref,
                    &self.payload_bytes,
                    handle.caps.max_coordinate_bytes,
                )?;
            }
            if self.publication.is_none() {
                handle.namespace.sync_dirs_of(&written)?;
            }
        }
        let mut commit = self.commit.clone();
        commit.metrics.coordinate_payload_writes += 1;
        if let Some(metadata) = &self.publication {
            write_immutable_deferred(
                handle,
                &metadata.page_path,
                &metadata.page_bytes,
                handle.caps.max_metadata_page_bytes,
            )?;
            write_immutable_deferred(
                handle,
                &metadata.root_path,
                &metadata.root_bytes,
                handle.caps.max_metadata_root_bytes,
            )?;
            written.push(metadata.page_path.as_str());
            written.push(metadata.root_path.as_str());
            handle.namespace.sync_dirs_of(&written)?;
            if let Err(error) = handle.namespace.atomic_write(
                "ACTIVE.json",
                &metadata.active_bytes,
                handle.uid,
                AtomicMode::Replace,
                false,
            ) {
                if error.detail.contains("parent") || error.detail.contains("injected parent_fsync")
                {
                    handle.block_startup_writes(format!(
                        "ACTIVE publication durability unknown: {error}"
                    ));
                    return Err(StoreError {
                        kind: ErrorKind::UnknownActivation,
                        detail: "ACTIVE rename may have succeeded before parent fsync".into(),
                        io: error.io,
                        missing_calendar_date: None,
                    });
                }
                return Err(error);
            }
            commit.metrics.metadata_page_writes += 1;
            commit.metrics.metadata_root_writes += 1;
            commit.metrics.active_writes += 1;
            commit.published_root_sha256 = Some(format::sha(&metadata.root_bytes));
        }
        Ok(commit)
    }
}

// Four attempts total, 5/10/20 ms backoff. Only transient busy errors may
// be retried. The WAL callback itself is never retried.
/// More concurrent writers than `hot_projection_concurrency` is expected load
/// (US + KR writers share one handle): queue for a slot with a bounded wait.
/// `begin_hot_projection` itself still fails immediately at the cap.
fn wait_hot_projection_slot(permit: &NewWritePermit) -> Result<super::owner::HotProjectionSlot> {
    use super::owner::SeqNotify;
    let handle = permit.handle();
    let deadline = std::time::Instant::now() + std::time::Duration::from_millis(1000);
    loop {
        let seen = handle.hot_slot_notify().seq();
        match permit.begin_hot_projection() {
            Err(error) if error.kind == ErrorKind::GenerationBusy => {
                let now = std::time::Instant::now();
                if now >= deadline {
                    return Err(error);
                }
                handle.hot_slot_notify().wait_changed(
                    seen,
                    (deadline - now).min(std::time::Duration::from_millis(25)),
                );
            }
            result => return result,
        }
    }
}

fn retry_projection<T>(mut attempt: impl FnMut() -> Result<T>) -> Result<T> {
    for retry in 0..4 {
        match attempt() {
            Err(error) if error.kind == ErrorKind::GenerationBusy && retry < 3 => {
                std::thread::sleep(std::time::Duration::from_millis(5 << retry));
            }
            result => return result,
        }
    }
    unreachable!()
}

#[cfg(test)]
thread_local! {
    pub(crate) static TEST_METADATA_ATTEMPT: std::cell::RefCell<Option<Box<dyn Fn(bool)>>> =
        std::cell::RefCell::new(None);
    pub(crate) static TEST_HOT_SLOT_HOOK:
        std::cell::RefCell<Option<Box<dyn FnOnce(&StoreHandle) -> Result<()>>>> =
        const { std::cell::RefCell::new(None) };
}

fn lock_metadata_publication(
    handle: &StoreHandle,
) -> Result<super::owner::MetadataPublicationGuard<'_>> {
    // Bounded wait (1200ms total) for concurrent new-coordinate fsync
    // publications across markets; woken on release instead of blind sleeps.
    use super::owner::SeqNotify;
    let attempt = || {
        let seen = handle.metadata_publication_notify().seq();
        let result = handle.metadata_publication.try_lock();
        #[cfg(test)]
        TEST_METADATA_ATTEMPT.with(|hook| {
            if let Some(hook) = hook.borrow().as_ref() {
                hook(result.is_ok());
            }
        });
        (seen, result.ok())
    };
    let (mut seen, first) = attempt();
    if let Some(guard) = first {
        return Ok(handle.guard_metadata_publication(guard));
    }
    let deadline = std::time::Instant::now() + std::time::Duration::from_millis(1200);
    loop {
        let now = std::time::Instant::now();
        if now >= deadline {
            return match handle.metadata_publication.try_lock() {
                Ok(guard) => Ok(handle.guard_metadata_publication(guard)),
                Err(_) => Err(StoreError::new(
                    ErrorKind::GenerationBusy,
                    "metadata publication already in progress",
                )),
            };
        }
        handle.metadata_publication_notify().wait_changed(
            seen,
            (deadline - now).min(std::time::Duration::from_millis(25)),
        );
        let (s, got) = attempt();
        seen = s;
        if let Some(guard) = got {
            return Ok(handle.guard_metadata_publication(guard));
        }
    }
}

/// Apply one already-authorized canonical CSV image to the active v2 ledger.
/// The caller must acquire this permit before its CSV coordinate lock.
#[cfg(test)]
pub fn apply_wal_rows(
    data_root: &str,
    coordinate: &str,
    rows: &[Row],
    error: Option<&str>,
    tx_id: &str,
    new_sha: &str,
    permit: &NewWritePermit,
) -> Result<HotCommit> {
    apply_wal_rows_inner(
        data_root, coordinate, rows, error, tx_id, new_sha, permit, None,
    )
}

/// Recovery only replaces an existing coordinate. Date-summary input cannot
/// enter the new-coordinate metadata scan on this path.
pub(crate) fn redo_wal_summary(
    data_root: &str,
    coordinate: &str,
    summary: &crate::candle_authority::projection::Summary,
    tx_id: &str,
    new_sha: &str,
    permit: &NewWritePermit,
    replace_image: bool,
) -> Result<HotCommit> {
    with_projection_input(
        replace_image,
        data_root,
        coordinate,
        ProjectionInput::Summary(summary),
        None,
        tx_id,
        new_sha,
        permit,
        None,
        || Ok(()),
    )
    .map_err(map_projection)
}

#[allow(clippy::too_many_arguments)]
#[cfg(test)]
fn apply_wal_rows_inner(
    data_root: &str,
    coordinate: &str,
    rows: &[Row],
    error: Option<&str>,
    tx_id: &str,
    new_sha: &str,
    permit: &NewWritePermit,
    calendar: Option<&crate::data_integrity_ledger::MarketCalendarLedger>,
) -> Result<HotCommit> {
    with_wal_projection(
        data_root,
        coordinate,
        rows,
        error,
        tx_id,
        new_sha,
        permit,
        calendar,
        || Ok(()),
    )
    .map_err(map_projection)
}

/// Test convenience wrapper for ordinary (non-reimport) projection.
#[cfg(test)]
#[allow(clippy::too_many_arguments)]
pub(crate) fn with_wal_projection(
    data_root: &str,
    coordinate: &str,
    rows: &[Row],
    error: Option<&str>,
    tx_id: &str,
    new_sha: &str,
    permit: &NewWritePermit,
    calendar: Option<&crate::data_integrity_ledger::MarketCalendarLedger>,
    before_publish: impl FnOnce() -> anyhow::Result<()>,
) -> anyhow::Result<HotCommit> {
    with_wal_image_projection(
        false,
        data_root,
        coordinate,
        rows,
        error,
        tx_id,
        new_sha,
        permit,
        calendar,
        before_publish,
    )
}

/// Prepare every deterministic projection/cap/metadata decision before the WAL
/// callback. Keep the hot slot, coordinate lock and (only for new coordinates)
/// metadata publication lock through COMMIT and durable receipt publication.
#[allow(clippy::too_many_arguments)]
pub(crate) fn with_wal_image_projection(
    replace_image: bool,
    data_root: &str,
    coordinate: &str,
    rows: &[Row],
    error: Option<&str>,
    tx_id: &str,
    new_sha: &str,
    permit: &NewWritePermit,
    calendar: Option<&crate::data_integrity_ledger::MarketCalendarLedger>,
    before_publish: impl FnOnce() -> anyhow::Result<()>,
) -> anyhow::Result<HotCommit> {
    with_projection_input(replace_image, data_root, coordinate, ProjectionInput::Rows(rows), error,
        tx_id, new_sha, permit, calendar, before_publish)
}

#[allow(clippy::too_many_arguments)]
fn with_projection_input(
    replace_image: bool,
    data_root: &str,
    coordinate: &str,
    rows: ProjectionInput<'_>,
    error: Option<&str>,
    tx_id: &str,
    new_sha: &str,
    permit: &NewWritePermit,
    calendar: Option<&crate::data_integrity_ledger::MarketCalendarLedger>,
    before_publish: impl FnOnce() -> anyhow::Result<()>,
) -> anyhow::Result<HotCommit> {
    let _hot_projection = wait_hot_projection_slot(permit)?;
    let started = Instant::now();
    // `select_during_write` already owns a single bounded parser wait; do not
    // multiply it by retry_projection inside the same merge admission.
    let identity = permit.check_coordinate(Path::new(data_root), coordinate)?;
    let handle = permit.handle().clone();
    #[cfg(test)]
    TEST_HOT_SLOT_HOOK.with(|hook| -> Result<()> {
        if let Some(hook) = hook.borrow_mut().take() {
            hook(&handle)?;
        }
        Ok(())
    })?;
    let lock = handle.coordinate_lock(coordinate)?;
    let _coordinate = lock.try_lock().map_err(|_| {
        StoreError::new(
            ErrorKind::GenerationBusy,
            "coordinate projection already in progress",
        )
    })?;
    let mut metrics = HotWriteMetrics::default();
    let current = latest(&handle, coordinate, &mut metrics)?;
    if permit
        .view()
        .active()
        .is_none_or(|active| active.ledger_epoch != current.active.ledger_epoch)
    {
        return Err(
            StoreError::new(ErrorKind::UnknownActivation, "projection epoch changed").into(),
        );
    }
    let mut publication = None;
    let existing = current
        .page
        .entries
        .binary_search_by(|entry| entry.store_ref.as_str().cmp(coordinate));
    let prepared = if let Ok(position) = existing {
        let entry = &current.page.entries[position];
        prepare_existing(
            ExistingWrite {
                data_root,
                handle: &handle,
                latest: &current,
                entry,
                identity: &identity,
                coordinate,
                rows,
                error,
                tx_id,
                new_sha,
                replace_image,
            },
            &mut metrics,
        )
    } else {
        if calendar.is_some() {
            return Err(StoreError::new(
                ErrorKind::IdentityMismatch,
                "redo coordinate absent from metadata",
            )
            .into());
        }
        metrics.new_coordinate = true;
        let ProjectionInput::Rows(rows) = rows else {
            return Err(format::invalid("redo coordinate absent from metadata").into());
        };
        let projected = project_new(
            data_root,
            &handle,
            &current.active.ledger_epoch,
            &identity,
            coordinate,
            rows,
            error,
            tx_id,
            new_sha,
        )?;
        publication = Some(lock_metadata_publication(&handle)?);
        prepare_new(
            &handle,
            latest(&handle, coordinate, &mut metrics)?,
            &identity,
            coordinate,
            projected,
            tx_id,
            &mut metrics,
        )
    }?;
    intent::persist(&handle, coordinate, tx_id, new_sha, &prepared)?;
    if let Err(error) = before_publish() {
        if prepared.publication.is_some() {
            // The CSV, coordinate and metadata locks still cover this attempt.
            if let Err(cleanup) = intent::cleanup_before_prepare(
                data_root,
                coordinate,
                tx_id,
                permit,
                prepared.commit.metadata_generation,
            ) {
                return Err(error.context(format!("publication cleanup failed: {cleanup}")));
            }
        }
        return Err(error);
    }
    let result = retry_projection(|| prepared.publish(&handle));
    drop(publication);
    result
        .map(|mut commit| {
            commit.metrics.elapsed_micros = started.elapsed().as_micros();
            debug_assert_eq!(commit.metrics.unrelated_coordinate_payload_reads, 0);
            debug_assert_eq!(commit.metrics.unrelated_coordinate_payload_writes, 0);
            debug_assert_eq!(commit.metrics.full_index_rewrites, 0);
            debug_assert_eq!(commit.metrics.whole_ledger_parse_sorts, 0);
            commit
        })
        .map_err(anyhow::Error::new)
}

#[cfg(test)]
mod inc_wal_retry_tests {
    use super::*;
    #[test]
    fn projection_mapping_preserves_busy_and_shows_format_cause() {
        let busy = StoreError::new(
            ErrorKind::GenerationBusy,
            "market calendar changed during replay",
        );
        let mapped = map_projection(anyhow::Error::new(busy).context("calendar required"));
        assert_eq!(mapped.kind, ErrorKind::GenerationBusy);
        assert!(mapped.to_string().contains("changed during replay"));

        let mapped = map_projection(anyhow::anyhow!("malformed JSON").context("calendar required"));
        assert_eq!(mapped.kind, ErrorKind::InvalidFormat);
        assert!(mapped.detail.contains("calendar required: malformed JSON"));
    }

    #[test]
    fn calreplay_unknown_variant_projection_detail_is_bounded() {
        #[derive(Debug, serde::Deserialize)]
        enum State {
            Ready,
        }
        let value = format!("{}TAIL_VALUE", "x".repeat(1024 * 1024));
        let error = serde_json::from_value::<State>(serde_json::json!(value)).unwrap_err();
        let mapped = map_projection(anyhow::Error::new(error).context("calendar ledger"));
        assert_eq!(mapped.kind, ErrorKind::InvalidFormat);
        assert!(mapped.detail.contains("unknown variant"));
        assert!(mapped.detail.len() <= 512);
        assert!(!mapped.detail.contains("TAIL_VALUE"));
    }

    #[test]
    fn inc_wal_retry_is_bounded_and_only_for_generation_busy() {
        for failures in [0, 2, 4] {
            let mut attempts = 0;
            let result = retry_projection(|| {
                attempts += 1;
                if attempts <= failures {
                    Err(StoreError::new(
                        ErrorKind::GenerationBusy,
                        "synthetic parser pressure",
                    ))
                } else {
                    Ok(())
                }
            });
            assert_eq!(attempts, (failures + 1).min(4));
            assert_eq!(result.is_ok(), failures < 4);
        }
        let mut attempts = 0;
        let result: Result<()> = retry_projection(|| {
            attempts += 1;
            Err(StoreError::new(ErrorKind::UnknownActivation, "must stop"))
        });
        assert!(result.is_err());
        assert_eq!(attempts, 1);
    }
}

/// U30 reset uses the active writer's coordinate lock and durable publication.
/// No observation receipt survives; metadata identity/eligibility stay pinned.
pub(crate) fn reset_period_coordinate(
    root: &str,
    coordinate: &str,
    permit: &NewWritePermit,
) -> anyhow::Result<()> {
    crate::candle_store::period_reset::validate_settlement_coordinate(coordinate)?;
    let _hot = permit.begin_hot_projection()?;
    let identity = permit.check_coordinate(Path::new(root), coordinate)?;
    let handle = permit.handle();
    let lock = handle.coordinate_lock(coordinate)?;
    let _guard = lock.try_lock().map_err(|_| StoreError::new(ErrorKind::GenerationBusy, "reset coordinate busy"))?;
    let current = latest(handle, coordinate, &mut HotWriteMetrics::default())?;
    let Some(entry) = current.page.entries.iter().find(|e| e.store_ref == coordinate) else { return Ok(()) };
    validate_entry(handle, &current.active.ledger_epoch, coordinate, &identity, entry)?;
    let raw = handle.namespace.read(&entry.payload_ref, handle.uid, handle.caps.max_coordinate_bytes)?;
    let (mut payload, _) = decode_coordinate(&raw.bytes, &handle.caps)?;
    anyhow::ensure!(payload.ledger_epoch == current.active.ledger_epoch
        && payload.logical.store_ref == coordinate
        && logical_identity(&payload.logical) == identity
        && payload.logical.eligibility == entry.eligibility, "reset payload identity mismatch");
    payload.logical.dates.clear();
    payload.projection_receipt = None;
    handle.check_startup_write()?;
    handle.namespace.atomic_write(&entry.payload_ref, &encode(&payload)?, handle.uid, AtomicMode::Replace, false)?;
    handle.namespace.sync_file_chain(&entry.payload_ref, handle.uid)?;
    Ok(())
}

#[cfg(test)]
mod bt147_envelope_tests {
    use super::*;
    use crate::data_integrity_ledger::{
        EligibilityEvidence, SeriesDateEntry, SeriesDateState, SeriesLedgerSeries,
    };
    use crate::series_ledger_store::format::projection_digest;

    fn date(index: usize) -> SeriesDateEntry {
        let day = chrono::NaiveDate::from_ymd_opt(2020, 1, 1).unwrap()
            + chrono::Duration::days(index as i64);
        SeriesDateEntry {
            provider_bad_rows: Vec::new(),
            trading_date: day.format("%Y%m%d").to_string(),
            state: SeriesDateState::Complete,
            expected: index % 3 == 0,
            attempt_count: 1,
            next_retry_at: None,
            last_error_class: None,
            proof_id: format!("proof-{index:05}-{}", "p".repeat(24)),
            request_hash: "b".repeat(64),
            calendar_proof_id: format!("cal:kr:regular:{}", day.format("%Y%m%d")),
            observed_rows: 1,
            observed_rows_hash: "c".repeat(64),
            proof_kind: "canonical_rows".into(),
        }
    }

    #[test]
    fn bt147_envelope_3500_rows_single_serialization_matches_serde_bytes() {
        let epoch = "a".repeat(64);
        let logical = SeriesLedgerSeries {
            asset: "equity_kr".into(),
            market: "kr".into(),
            venue: "krx".into(),
            symbol: "005305".into(),
            timeframe: "D".into(),
            eligibility: EligibilityEvidence {
                listing_start_date: Some("20200102".into()),
                listing_start_proof: "listing".into(),
                listing_end_date: None,
                listing_end_proof: String::new(),
                eligibility_start_date: "20200103".into(),
                eligibility_start_proof: "eligibility".into(),
                eligibility_end_date: None,
                eligibility_end_proof: String::new(),
            },
            store_ref: "candle-store/krx/D/005305.csv".into(),
            dates: (0..3500).map(date).collect(),
        };
        let expected_digest = projection_digest(&logical).unwrap();
        let started = Instant::now();
        let (value, bytes, digest) = envelope(
            &epoch,
            logical,
            "tx\"quote\\path",
            &"d".repeat(64),
        )
        .unwrap();
        let elapsed = started.elapsed();
        eprintln!("BT147 envelope 3500 rows elapsed={elapsed:?} bytes={}", bytes.len());
        assert_eq!(bytes, encode(&value).unwrap());
        assert_eq!(digest, expected_digest);
        assert_eq!(
            value.projection_receipt.as_ref().unwrap().projection_digest,
            digest
        );
        assert!(elapsed < std::time::Duration::from_secs(2));
    }
}
