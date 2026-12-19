//! Startup settlement is not content validity. Runtime observers/writers share
//! the same transaction decoder but always verify canonical/proof/raw bytes.
use super::*;
use crate::series_ledger_store::{owner::Ticket, reader::ReceiptBinding};
use std::io::Read;

pub(super) struct Transaction {
    pub prepare: Option<Record>,
    pub committed: bool,
    pub applied: bool,
    pub replacement_aborted: bool,
    pub last_applied: bool,
    /// Last transaction whose APPLIED terminal was accepted in this WAL scan.
    pub last_applied_tx: Option<String>,
    pub memory: Option<(Ticket, Ticket)>,
}
pub(super) enum Decoded {
    Complete(Box<Transaction>),
    Missing,
    Conflict,
}

/// Exact former new_projection_from_wal state machine, also used by startup.
/// Retain the PREPARE tickets until its strings/proof list are released.
pub(super) fn transaction(path: &Path, view: &ReadView) -> Result<Decoded> {
    let frames = match frames::Frames::open(path, view) {
        Ok(frames) => frames,
        Err(e) if crate::candle_authority::is_not_found(&e) => return Ok(Decoded::Missing),
        Err(e) => return Err(e).context("WAL authority read"),
    };
    decode_transaction(frames)
}
pub(super) fn decode_transaction(mut frames: frames::Frames) -> Result<Decoded> {
    let mut state = Transaction {
        prepare: None,
        committed: false,
        applied: false,
        replacement_aborted: false,
        last_applied: false,
        last_applied_tx: None,
        memory: None,
    };
    // A valid non-replacement ABORT clears prepare but still has frames.
    let mut saw_frame = false;
    loop {
        let frames::ChargedRecord { record, memory } = match frames.next() {
            Ok(Some(record)) => record,
            Ok(None) => break,
            Err(e) if is_storage_error(&e) => return Err(e),
            Err(_) => return Ok(Decoded::Conflict),
        };
        saw_frame = true;
        state.last_applied = matches!(&record, Record::Applied { .. });
        match record {
            p @ Record::Prepare { .. } => {
                if state.prepare.is_some() && !state.committed && !state.replacement_aborted {
                    return Ok(Decoded::Conflict);
                }
                state.prepare = Some(p);
                state.memory = Some(memory);
                state.committed = false;
                state.applied = false;
                state.replacement_aborted = false;
            }
            terminal => {
                let Some(Record::Prepare {
                    tx_id: expected, ..
                }) = &state.prepare
                else {
                    return Ok(Decoded::Conflict);
                };
                match terminal {
                    Record::Commit { tx_id } if &tx_id == expected => state.committed = true,
                    Record::Applied { tx_id } if &tx_id == expected && state.committed => {
                        state.applied = true;
                        state.last_applied_tx = Some(tx_id);
                    }
                    Record::Abort { tx_id } if &tx_id == expected && !state.committed => {
                        state.replacement_aborted = matches!(
                            state.prepare,
                            Some(Record::Prepare {
                                replace_image: true,
                                ..
                            })
                        );
                        if !state.replacement_aborted {
                            state.prepare = None;
                            state.memory = None;
                        }
                    }
                    _ => return Ok(Decoded::Conflict),
                }
            }
        }
    }
    Ok(if !saw_frame {
        Decoded::Conflict
    } else if frames.complete {
        Decoded::Complete(Box::new(state))
    } else {
        Decoded::Missing
    })
}

#[derive(Deserialize)]
struct Settlement {
    tx_id: String,
    coordinate: String,
    rows_written: u64,
}
fn matching_settlement(root: &str, coordinate: &str, tx: &str, view: &ReadView) -> Result<bool> {
    // A malformed/oversized settlement is only a failed shortcut, never a
    // reason to create/repair a marker without the existing full recovery.
    let file = crate::candle_authority::open(&directory(root).join(format!("{tx}.settled.json")))?;
    let size = usize::try_from(file.metadata()?.len())?;
    if size > 64 * 1024 {
        return Ok(false);
    }
    let capacity = size + 1;
    let _memory = view.reserve_authority(4 * capacity)?;
    let mut bytes = Vec::with_capacity(capacity);
    crate::boot_recovery_metrics::CountRead {
        inner: file,
        source: crate::boot_recovery_metrics::Source::Settled,
    }
    .take(capacity as u64)
    .read_to_end(&mut bytes)?;
    if bytes.len() != size {
        return Ok(false);
    }
    let Settlement {
        tx_id,
        coordinate: stored,
        rows_written: _recorded_rows,
    } = serde_json::from_slice(&bytes)?;
    Ok(tx_id == tx && stored == coordinate)
}

/// Called only in explicit startup mode, after scope validation and while the
/// CSV lock is held. False means full recovery; it never clears pending state.
pub(super) fn settled(
    root: &str,
    c: &str,
    permit: &NewWritePermit,
    observed: &Path,
) -> Result<bool> {
    match settled_inner(root, c, permit, observed) {
        Err(error) if condition_unavailable(&error) => Ok(false),
        result => result,
    }
}

// Only transient resource/availability conditions fall back. Owner, scope,
// malformed/oversized ACTIVE/root and durable storage failures still propagate
// globally. Coordinate/WAL/settlement capacity is already handled as false in
// settled_inner; do not reinterpret a root file-cap error as a transient one.
fn condition_unavailable(error: &anyhow::Error) -> bool {
    let transient_io = |io: &std::io::Error| {
        matches!(
            io.kind(),
            std::io::ErrorKind::WouldBlock
                | std::io::ErrorKind::Interrupted
                | std::io::ErrorKind::TimedOut
        )
    };
    error.downcast_ref::<StoreError>().is_some_and(|e| {
        e.kind == ErrorKind::GenerationBusy
            || (e.kind == ErrorKind::StorageUnavailable && e.io.as_ref().is_some_and(transient_io))
    }) || error
        .downcast_ref::<std::io::Error>()
        .is_some_and(transient_io)
}

fn settled_inner(root: &str, c: &str, permit: &NewWritePermit, observed: &Path) -> Result<bool> {
    permit.check_coordinate(Path::new(root), c)?;
    permit.handle().check_startup_write()?;
    if observed != wal_path(root, c)
        || permit.handle().projection_pending(c)
        || marker(&canonical(root, c)?).try_exists()?
    {
        return Ok(false);
    }
    let current = current_recovery_view(permit)?;
    let view = current.as_ref().unwrap_or(permit.view());
    let Some(active) = view.active() else {
        return Ok(false);
    };
    let state = match transaction(observed, view) {
        Ok(Decoded::Complete(state)) => state,
        _ => return Ok(false),
    };
    if !state.last_applied || !state.applied || !state.committed {
        return Ok(false);
    }
    let Some(Record::Prepare {
        tx_id,
        coordinate,
        new_sha,
        ..
    }) = &state.prepare
    else {
        return Ok(false);
    };
    if coordinate != c
        || !crate::candle_csv::is_hash(new_sha)
        || !crate::series_ledger_store::paths::components(tx_id).is_ok_and(|p| p.len() == 1)
        || !matching_settlement(root, c, tx_id, view).unwrap_or(false)
    {
        return Ok(false);
    }
    let coordinate = match view.coordinate(c) {
        Ok(coordinate) => coordinate,
        Err(_) => return Ok(false),
    };
    let Some(receipt) = &coordinate.envelope.projection_receipt else {
        return Ok(false);
    };
    if coordinate.receipt_binding != ReceiptBinding::Bound
        || receipt.ledger_epoch != active.ledger_epoch
        || receipt.tx_id != *tx_id
        || receipt.new_sha != *new_sha
    {
        return Ok(false);
    }
    let handle = permit.handle();
    let raw = handle.namespace.read(
        "ACTIVE.json",
        handle.uid,
        handle.caps.max_metadata_root_bytes,
    )?;
    let (end, _) = crate::series_ledger_store::format::decode_active(&raw.bytes, &handle.caps)?;
    if &end != active {
        return Ok(false);
    }
    permit.check_coordinate(Path::new(root), c)?;
    handle.check_startup_write()?;
    Ok(true)
}

pub(super) fn audit_settlement(bytes: &[u8], c: &str, tx: &str) -> Result<()> {
    let value: Settlement = serde_json::from_slice(bytes)?;
    anyhow::ensure!(
        value.coordinate == c && value.tx_id == tx,
        "audit settlement binding"
    );
    Ok(())
}
