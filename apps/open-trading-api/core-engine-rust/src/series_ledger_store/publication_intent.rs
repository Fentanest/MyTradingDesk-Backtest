//! WF-1 durable first-publication candidates. WAL remains the commit authority.
use super::*;
use crate::series_ledger_store::{owner::Ticket, reader::ReadView};
use serde::{Deserialize, Serialize};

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
    tracing::info!(coordinate, tx_id=tx, epoch=%prepared.commit.epoch,
        generation=prepared.commit.metadata_generation,
        projection_digest=%prepared.commit.projection_digest,
        initial_metadata_page_reads=prepared.commit.metrics.metadata_page_reads,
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
        write_immutable(handle, &path, bytes, cap)?;
        handle.namespace.sync_file_chain(&path, handle.uid)?;
    }
    let path = format!("{dir}/intent.json");
    write_immutable(
        handle,
        &path,
        &encode(&intent)?,
        handle.caps.max_metadata_root_bytes,
    )?;
    handle.namespace.sync_file_chain(&path, handle.uid)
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
    if current.active != *active
        || current
            .page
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
                &current.page.bucket,
                &intent.page.sha256,
            )
        || intent.active.target != "ACTIVE.json"
    {
        return Err(format::invalid("publication target/base binding"));
    }
    current.page.entries.push(MetadataEntryV2::from_logical(
        &payload.logical,
        intent.payload.target.clone(),
    ));
    current
        .page
        .entries
        .sort_by(|a, b| a.store_ref.cmp(&b.store_ref));
    current.root.metadata_generation = candidate_active.metadata_generation;
    current.root.pages[current.page_index].path = intent.page.target.clone();
    current.root.pages[current.page_index].sha256 = intent.page.sha256.clone();
    if candidate_page != current.page || candidate_root != current.root {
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
