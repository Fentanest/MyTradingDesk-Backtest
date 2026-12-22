//! WF-1 durable first-publication candidates. WAL remains the commit authority.
use super::*;
use crate::series_ledger_store::format::projection_digest;
use crate::series_ledger_store::{owner::Ticket, reader::ReadView};
use serde::{Deserialize, Serialize};
use std::{
    ffi::CString,
    os::fd::AsRawFd,
    sync::atomic::{AtomicU64, Ordering},
};

// WF-1 self-check counters. They are additive observation only: WAL remains the
// commit authority and no decision reads these values.
static WF1_COMMITS_TOTAL: AtomicU64 = AtomicU64::new(0);
static WF1_LAST_METADATA_PAGE_READS: AtomicU64 = AtomicU64::new(0);
static WF1_MAX_METADATA_PAGE_READS: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Wf1MetricsSnapshot {
    pub commits_total: u64,
    pub last_initial_metadata_page_reads: u64,
    pub max_initial_metadata_page_reads: u64,
}

pub(crate) fn wf1_metrics_snapshot() -> Wf1MetricsSnapshot {
    Wf1MetricsSnapshot {
        commits_total: WF1_COMMITS_TOTAL.load(Ordering::Relaxed),
        last_initial_metadata_page_reads: WF1_LAST_METADATA_PAGE_READS.load(Ordering::Relaxed),
        max_initial_metadata_page_reads: WF1_MAX_METADATA_PAGE_READS.load(Ordering::Relaxed),
    }
}

/// Record one durable publication with the same page-read count logged by
/// `persist` before the intent is written. A failed intent is not a commit.
fn record_wf1_commit(metadata_page_reads: usize) {
    let reads = metadata_page_reads as u64;
    WF1_COMMITS_TOTAL.fetch_add(1, Ordering::Relaxed);
    WF1_LAST_METADATA_PAGE_READS.store(reads, Ordering::Relaxed);
    WF1_MAX_METADATA_PAGE_READS.fetch_max(reads, Ordering::Relaxed);
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Blob {
    target: String,
    sha256: String,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Intent {
    version: u32,
    tx_id: String,
    coordinate: String,
    ledger_epoch: String,
    base_root_sha256: String,
    new_sha: String,
    payload: Blob,
    page: Blob,
    root: Blob,
    active: Blob,
}
fn directory(epoch: &str, coordinate: &str, tx: &str) -> String {
    format!(
        "epochs/{epoch}/publication-intents/{}/{}",
        format::sha(coordinate.as_bytes()),
        format::sha(tx.as_bytes())
    )
}
fn reservation(epoch: &str, generation: u64) -> String {
    format!("epochs/{epoch}/publication-generations/{generation}.json")
}
pub(super) fn available_generation(
    handle: &StoreHandle,
    active: &ActiveV2,
    coordinate: &str,
    tx: &str,
) -> Result<u64> {
    // A retry of this exact prepared transaction reuses its reserved generation.
    // persist still compares every candidate byte and the validation base before
    // the WAL callback, so a changed input/base cannot reuse stale publication.
    let saved_root = format!(
        "{}/root.json",
        directory(&active.ledger_epoch, coordinate, tx)
    );
    if handle.namespace.exists(&saved_root)? {
        let raw =
            handle
                .namespace
                .read(&saved_root, handle.uid, handle.caps.max_metadata_root_bytes)?;
        let (root, _) = decode_root(&raw.bytes, &handle.caps)?;
        if root.ledger_epoch != active.ledger_epoch
            || root.metadata_generation <= active.metadata_generation
        {
            return Err(StoreError::new(
                ErrorKind::IdentityMismatch,
                "stale publication transaction",
            ));
        }
        return Ok(root.metadata_generation);
    }
    let mut generation = active.metadata_generation;
    // Bounded probes of control paths, never metadata pages or payloads.
    for _ in 0..handle.caps.max_series {
        generation = generation.checked_add(1).ok_or_else(|| {
            StoreError::new(
                ErrorKind::CapacityExceeded,
                "publication generation overflow",
            )
        })?;
        if !handle
            .namespace
            .exists(&paths::root_ref(&active.ledger_epoch, generation))?
            && !handle
                .namespace
                .exists(&reservation(&active.ledger_epoch, generation))?
        {
            return Ok(generation);
        }
    }
    Err(StoreError::new(
        ErrorKind::CapacityExceeded,
        "publication generation probe budget",
    ))
}
pub(super) fn persist(
    handle: &StoreHandle,
    coordinate: &str,
    tx: &str,
    new_sha: &str,
    prepared: &PreparedProjection,
) -> Result<()> {
    let Some(metadata) = &prepared.publication else {
        return Ok(());
    };
    let initial_metadata_page_reads = prepared.commit.metrics.metadata_page_reads;
    tracing::info!(coordinate, tx_id=tx, epoch=%prepared.commit.epoch,
        generation=prepared.commit.metadata_generation,
        projection_digest=%prepared.commit.projection_digest,
        initial_metadata_page_reads=initial_metadata_page_reads,
        "WF-1 initial global validation and candidate prepared");
    let dir = directory(&prepared.commit.epoch, coordinate, tx);
    let blob = |target: &str, bytes: &[u8]| Blob {
        target: target.to_owned(),
        sha256: format::sha(bytes),
    };
    let intent = Intent {
        version: 1,
        tx_id: tx.into(),
        coordinate: coordinate.into(),
        ledger_epoch: prepared.commit.epoch.clone(),
        base_root_sha256: metadata.base_root_sha.clone(),
        new_sha: new_sha.into(),
        payload: blob(&prepared.payload_ref, &prepared.payload_bytes),
        page: blob(&metadata.page_path, &metadata.page_bytes),
        root: blob(&metadata.root_path, &metadata.root_bytes),
        active: blob("ACTIVE.json", &metadata.active_bytes),
    };
    let mut written: Vec<String> = Vec::new();
    // A durable reservation protects a candidate even before its final root is
    // written. Never delete reservations/partial intents by name or age.
    for (path, bytes, cap) in [
        (
            reservation(&prepared.commit.epoch, prepared.commit.metadata_generation),
            metadata.root_bytes.as_slice(),
            handle.caps.max_metadata_root_bytes,
        ),
        (
            format!("{dir}/payload.json"),
            prepared.payload_bytes.as_slice(),
            handle.caps.max_coordinate_bytes,
        ),
        (
            format!("{dir}/page.json"),
            metadata.page_bytes.as_slice(),
            handle.caps.max_metadata_page_bytes,
        ),
        (
            format!("{dir}/root.json"),
            metadata.root_bytes.as_slice(),
            handle.caps.max_metadata_root_bytes,
        ),
        (
            format!("{dir}/active.json"),
            metadata.active_bytes.as_slice(),
            handle.caps.max_metadata_root_bytes,
        ),
    ] {
        write_immutable_deferred(handle, &path, bytes, cap)?;
        written.push(path);
    }
    // Every blob is durable (file fsynced) and every directory on their
    // chains is synced once, before the intent that names them is written.
    let refs: Vec<&str> = written.iter().map(String::as_str).collect();
    handle.namespace.sync_dirs_of(&refs)?;
    // The intent's ancestors are already durable; the atomic write syncs its
    // own parent after the rename.
    let path = format!("{dir}/intent.json");
    write_immutable(
        handle,
        &path,
        &encode(&intent)?,
        handle.caps.max_metadata_root_bytes,
    )?;
    record_wf1_commit(initial_metadata_page_reads);
    Ok(())
}

/// The caller holds the canonical CSV lock, as for WAL append and recovery.
pub(crate) fn cleanup_settled_publication(
    data_root: &str,
    coordinate: &str,
    tx: &str,
    permit: &NewWritePermit,
    published: Option<&HotCommit>,
) -> Result<bool> {
    let handle = permit.handle();
    let lock = handle.coordinate_lock(coordinate)?;
    let _coordinate = lock
        .try_lock()
        .map_err(|_| StoreError::new(ErrorKind::GenerationBusy, "publication coordinate busy"))?;
    let _metadata = lock_metadata_publication(handle)?;
    cleanup(data_root, coordinate, tx, permit, Cleanup::Settled(published))
}

/// Called only after persist and while the write attempt still holds all locks.
pub(super) fn cleanup_before_prepare(
    data_root: &str,
    coordinate: &str,
    tx: &str,
    permit: &NewWritePermit,
    generation: u64,
) -> Result<bool> {
    cleanup(
        data_root,
        coordinate,
        tx,
        permit,
        Cleanup::BeforePrepare(generation),
    )
}

enum Cleanup<'a> {
    Settled(Option<&'a HotCommit>),
    BeforePrepare(u64),
}

fn cleanup(
    data_root: &str,
    coordinate: &str,
    tx: &str,
    permit: &NewWritePermit,
    reason: Cleanup<'_>,
) -> Result<bool> {
    let handle = permit.handle();
    permit.check_coordinate(Path::new(data_root), coordinate)?;
    let active = read_active(handle)?;
    let epoch = &active.ledger_epoch;
    let dir = directory(epoch, coordinate, tx);
    let intent_path = format!("{dir}/intent.json");
    let read = |path: &str, cap| match handle.namespace.read(path, handle.uid, cap) {
        Ok(raw) => Ok(Some(raw)),
        Err(error) if error.is_not_found() => Ok(None),
        Err(error) => Err(error),
    };
    let Some(raw) = read(&intent_path, handle.caps.max_metadata_root_bytes)? else {
        return Ok(false);
    };
    let intent: Intent =
        serde_json::from_slice(&raw.bytes).map_err(|e| format::invalid(e.to_string()))?;
    let generation = intent
        .root
        .target
        .rsplit('/')
        .next()
        .and_then(|name| name.strip_suffix(".json"))
        .and_then(|value| value.parse::<u64>().ok())
        .ok_or_else(|| format::invalid("publication cleanup generation"))?;
    if intent.version != 1
        || intent.coordinate != coordinate
        || intent.tx_id != tx
        || intent.ledger_epoch != *epoch
        || intent.root.target != paths::root_ref(epoch, generation)
    {
        return Err(format::invalid("publication cleanup intent binding"));
    }
    let metadata_contains_coordinate = || -> Result<bool> {
        Ok(latest(handle, coordinate, &mut HotWriteMetrics::default())?
            .page
            .entries
            .iter()
            .any(|entry| entry.store_ref == coordinate))
    };
    let wal_matches = match reason {
        Cleanup::Settled(published) if active.metadata_generation >= generation => {
            // The just-synced publication proves membership for this exact
            // root. A later root or an explicit cleanup must verify its page.
            let just_published = published.is_some_and(|commit| {
                generation == active.metadata_generation
                    && generation == commit.metadata_generation
                    && epoch == &commit.epoch
                    && commit.published_root_sha256.as_ref() == Some(&active.metadata_root_sha256)
            });
            if !just_published && !metadata_contains_coordinate()? {
                return Ok(false);
            }
            let root_sha = if active.metadata_generation == generation {
                active.metadata_root_sha256.clone()
            } else {
                handle
                    .namespace
                    .read(
                        &intent.root.target,
                        handle.uid,
                        handle.caps.max_metadata_root_bytes,
                    )?
                    .sha256
            };
            if root_sha != intent.root.sha256 {
                return Err(format::invalid("publication cleanup published root digest"));
            }
            crate::candle_wal::publication_applied(
                data_root,
                coordinate,
                tx,
                &intent.new_sha,
                permit.view(),
            )
        }
        Cleanup::BeforePrepare(expected)
            if generation == expected
                && active.metadata_generation < generation
                && active.metadata_root_sha256 == intent.base_root_sha256 =>
        {
            if metadata_contains_coordinate()? {
                return Ok(false);
            }
            crate::candle_wal::publication_not_prepared(data_root, coordinate, tx, permit.view())
        }
        _ => return Ok(false),
    };
    if !wal_matches.map_err(map_projection)? {
        return Ok(false);
    }

    let identity = |raw: &paths::ReadFile| paths::FileIdentity {
        dev: raw.dev,
        inode: raw.inode,
        bytes: raw.bytes.len() as u64,
    };
    // Validate all remaining files before unlinking any. Keep the intent until
    // last so an interrupted cleanup can verify the same targets on retry.
    let mut files = Vec::new();
    for (path, blob, cap) in [
        (
            format!("{dir}/payload.json"),
            &intent.payload,
            handle.caps.max_coordinate_bytes,
        ),
        (
            format!("{dir}/page.json"),
            &intent.page,
            handle.caps.max_metadata_page_bytes,
        ),
        (
            format!("{dir}/root.json"),
            &intent.root,
            handle.caps.max_metadata_root_bytes,
        ),
        (
            format!("{dir}/active.json"),
            &intent.active,
            handle.caps.max_metadata_root_bytes,
        ),
        (
            reservation(epoch, generation),
            &intent.root,
            handle.caps.max_metadata_root_bytes,
        ),
    ] {
        if let Some(raw) = read(&path, cap)? {
            if raw.sha256 != blob.sha256 {
                return Err(format::invalid("publication cleanup candidate digest"));
            }
            files.push((path, identity(&raw)));
        }
    }
    files.push((intent_path, identity(&raw)));
    handle.check_startup_write()?;
    for (path, expected) in files {
        handle.namespace.unlink_inode(&path, expected, handle.uid)?;
    }
    let (parent, name) = handle.namespace.parent(&dir)?;
    let name = CString::new(name).map_err(|_| format::invalid("publication cleanup directory"))?;
    if unsafe { libc::unlinkat(parent.0.as_raw_fd(), name.as_ptr(), libc::AT_REMOVEDIR) } < 0 {
        return Err(StoreError::storage(
            "publication cleanup directory",
            io::Error::last_os_error(),
        ));
    }
    parent.sync()?;
    Ok(true)
}

fn read_reserved(
    view: &ReadView,
    path: &str,
    cap: usize,
    tickets: &mut Vec<Ticket>,
) -> Result<Vec<u8>> {
    let handle = view.handle();
    // Missing recovery evidence is an absent-coordinate diagnostic, including
    // a missing ancestor or a file disappearing between stat and the read.
    // Preserve actual I/O failures and namespace validation errors unchanged.
    let evidence_error = |error: StoreError| {
        if error.is_not_found() {
            format::invalid(format!(
                "coordinate absent from metadata: publication evidence missing: {path}"
            ))
        } else {
            error
        }
    };
    let size = handle
        .namespace
        .regular(path, handle.uid, false)
        .map_err(evidence_error)?
        .metadata()
        .map_err(|e| StoreError::storage("intent fstat", e))?
        .len();
    let size = usize::try_from(size).map_err(|_| format::invalid("intent size"))?;
    if size > cap {
        return Err(StoreError::new(
            ErrorKind::CapacityExceeded,
            "intent file cap",
        ));
    }
    // Reserve before allocation, including clones/re-encoding used to check the
    // one-page delta. The bounded read cannot grow beyond this reservation.
    tickets.push(view.reserve_authority(size.saturating_add(1).saturating_mul(8))?);
    let bytes = handle
        .namespace
        .read(path, handle.uid, size)
        .map_err(evidence_error)?
        .bytes;
    tickets.push(view.reserve_json_authority(&bytes, std::mem::size_of::<MetadataEntryV2>())?);
    Ok(bytes)
}
fn candidate(
    view: &ReadView,
    dir: &str,
    name: &str,
    blob: &Blob,
    cap: usize,
    tickets: &mut Vec<Ticket>,
) -> Result<Vec<u8>> {
    let bytes = read_reserved(view, &format!("{dir}/{name}.json"), cap, tickets)?;
    if !format::is_hex(&blob.sha256, 64) || format::sha(&bytes) != blob.sha256 {
        return Err(format::invalid("publication candidate digest"));
    }
    Ok(bytes)
}

/// Called only after COMMIT/canonical/proof validation, for an absent coordinate.
/// No calendar re-projection, global identity scan, or unrelated payload reads.
pub(crate) fn redo_new_coordinate(
    data_root: &str,
    coordinate: &str,
    tx: &str,
    new_sha: &str,
    permit: &NewWritePermit,
) -> Result<HotCommit> {
    let _hot = permit.begin_hot_projection()?;
    let identity = permit.check_coordinate(Path::new(data_root), coordinate)?;
    let handle = permit.handle();
    let lock = handle.coordinate_lock(coordinate)?;
    let _coordinate = lock
        .try_lock()
        .map_err(|_| StoreError::new(ErrorKind::GenerationBusy, "publication coordinate busy"))?;
    let _publication = handle
        .metadata_publication
        .try_lock()
        .map_err(|_| StoreError::new(ErrorKind::GenerationBusy, "publication metadata busy"))?;
    let view = handle.try_read_view()?;
    let active = view
        .active()
        .ok_or_else(|| format::invalid("publication requires ACTIVE"))?;
    let dir = directory(&active.ledger_epoch, coordinate, tx);
    let mut tickets = Vec::new();
    let raw = read_reserved(
        &view,
        &format!("{dir}/intent.json"),
        handle.caps.max_metadata_root_bytes,
        &mut tickets,
    )?;
    let intent: Intent =
        serde_json::from_slice(&raw).map_err(|e| format::invalid(e.to_string()))?;
    if intent.version != 1
        || intent.tx_id != tx
        || intent.coordinate != coordinate
        || intent.ledger_epoch != active.ledger_epoch
        || intent.new_sha != new_sha
        || intent.base_root_sha256 != active.metadata_root_sha256
    {
        return Err(StoreError::new(
            ErrorKind::IdentityMismatch,
            "publication intent binding/base root changed",
        ));
    }
    let payload_bytes = candidate(
        &view,
        &dir,
        "payload",
        &intent.payload,
        handle.caps.max_coordinate_bytes,
        &mut tickets,
    )?;
    let page_bytes = candidate(
        &view,
        &dir,
        "page",
        &intent.page,
        handle.caps.max_metadata_page_bytes,
        &mut tickets,
    )?;
    let root_bytes = candidate(
        &view,
        &dir,
        "root",
        &intent.root,
        handle.caps.max_metadata_root_bytes,
        &mut tickets,
    )?;
    let active_bytes = candidate(
        &view,
        &dir,
        "active",
        &intent.active,
        handle.caps.max_metadata_root_bytes,
        &mut tickets,
    )?;
    let (payload, _) = decode_coordinate(&payload_bytes, &handle.caps)?;
    if payload.logical.store_ref != coordinate
        || logical_identity(&payload.logical) != identity
        || reader::validate_wal_projection(
            &payload,
            &active.ledger_epoch,
            &crate::series_ledger_store::WalProjection {
                tx_id: tx,
                new_sha,
                canonical_and_evidence_valid: true,
                storage_available: true,
            },
        )? != crate::series_ledger_store::ProjectionCheck::Satisfied
    {
        return Err(format::invalid("publication payload/receipt binding"));
    }
    let (candidate_active, _) = decode_active(&active_bytes, &handle.caps)?;
    let (candidate_root, _) = decode_root(&root_bytes, &handle.caps)?;
    let (candidate_page, _) = decode_page(&page_bytes, &handle.caps)?;
    reader::validate_root(&candidate_active, &candidate_root)?;
    let mut metrics = HotWriteMetrics {
        new_coordinate: true,
        ..Default::default()
    };
    // latest reads only the target page. The durable root digest certifies the
    // original global identity/count validation; reconstruct only the delta.
    let mut current = latest(handle, coordinate, &mut metrics)?;
    let mut current_page = (*current.page).clone();
    if current.active != *active
        || current_page
            .entries
            .iter()
            .any(|e| e.store_ref == coordinate)
        || candidate_active.ledger_epoch != active.ledger_epoch
        || candidate_active.migration_id != active.migration_id
        || candidate_active.metadata_generation <= active.metadata_generation
        || candidate_active.metadata_root_sha256 != intent.root.sha256
        || candidate_active.metadata_root_ref != intent.root.target
        || intent.root.target
            != paths::root_ref(&active.ledger_epoch, candidate_active.metadata_generation)
        || intent.payload.target != paths::payload_ref(&active.ledger_epoch, coordinate)
        || intent.page.target
            != paths::page_ref(
                &active.ledger_epoch,
                &current_page.bucket,
                &intent.page.sha256,
            )
        || intent.active.target != "ACTIVE.json"
    {
        return Err(format::invalid("publication target/base binding"));
    }
    current_page.entries.push(MetadataEntryV2::from_logical(
        &payload.logical,
        intent.payload.target.clone(),
    ));
    current_page
        .entries
        .sort_by(|a, b| a.store_ref.cmp(&b.store_ref));
    current.root.metadata_generation = candidate_active.metadata_generation;
    current.root.pages[current.page_index].path = intent.page.target.clone();
    current.root.pages[current.page_index].sha256 = intent.page.sha256.clone();
    if candidate_page != current_page || candidate_root != current.root {
        return Err(format::invalid(
            "publication candidate is not the validated single-coordinate delta",
        ));
    }
    let reserved = read_reserved(
        &view,
        &reservation(&active.ledger_epoch, candidate_active.metadata_generation),
        handle.caps.max_metadata_root_bytes,
        &mut tickets,
    )?;
    if reserved != root_bytes {
        return Err(format::invalid("publication generation reservation"));
    }
    let verified_receipt = CommittedReceiptMeta {
        payload_ref: intent.payload.target.clone(),
        payload_sha256: format::sha(&payload_bytes),
        eligibility_digest: format::sha(&encode(&payload.logical.eligibility)?),
        receipt: payload
            .projection_receipt
            .clone()
            .ok_or_else(|| format::invalid("committed receipt absent"))?,
    };
    let prepared = PreparedProjection {
        payload_ref: intent.payload.target,
        payload_bytes,
        replace_payload: false,
        publication: Some(PreparedMetadata {
            base_root_sha: intent.base_root_sha256,
            page_path: intent.page.target,
            page_bytes,
            root_path: intent.root.target,
            root_bytes,
            active_bytes,
        }),
        commit: HotCommit {
            epoch: active.ledger_epoch.clone(),
            metadata_generation: candidate_active.metadata_generation,
            projection_digest: projection_digest(&payload.logical)?,
            metrics,
            published_root_sha256: None,
            verified_receipt: Some(verified_receipt),
        },
    };
    #[cfg(test)]
    crate::candle_wal::TEST_REDO_RESERVED_BYTES.with(|v| v.set(handle.memory_usage().1));
    tracing::info!(
        coordinate,
        reserved_bytes = handle.memory_usage().1,
        "WF-1 publication redo reserved"
    );
    prepared.publish(handle)
}
