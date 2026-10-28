//! B publication capability. No free marker writer, repair or scheduling API.
use super::*;
use crate::series_ledger_store::paths::AtomicMode;
use serde::Serialize;

pub(crate) struct RecordContext {
    cycle_id: String,
}
impl RecordContext {
    #[allow(dead_code)] // The future C caller constructs this after operational intake.
    pub(crate) fn new(cycle_id: &str) -> Result<Self> {
        ensure!(
            !cycle_id.is_empty()
                && cycle_id.len() <= 128
                && cycle_id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_-:.".contains(&b)),
            "invalid audit cycle id"
        );
        Ok(Self {
            cycle_id: cycle_id.to_owned(),
        })
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Recording {
    NotRequested,
    NoFinding,
    Unconfirmed,
    Quarantined,
    GlobalHeld,
}
#[derive(Serialize)]
struct Marker<'a> {
    schema: &'static str,
    version: u32,
    coordinate: &'a str,
    epoch: &'a str,
    tx_id: &'a str,
    expected_sha: &'a str,
    error_class: &'static str,
    source_kind: &'static str,
    observed_at: String,
    cycle_id: &'a str,
}
pub(super) struct PreparedMarker {
    bytes: Vec<u8>,
    _memory: Ticket,
    // Bind the pre-encoded record to this observation, never to a bare bool.
    coordinate: String,
    epoch: String,
    tx: String,
    sha: String,
}
pub(super) fn prepare_marker(
    o: &Observation,
    coordinate: &str,
    context: &RecordContext,
    source_kind: &'static str,
    budget: &Arc<Budget>,
) -> Result<Option<PreparedMarker>> {
    let (Some(active), Some(tx), Some(_)) = (&o.active, &o.transaction, o.canonical) else {
        return Ok(None);
    };
    let size = coordinate
        .len()
        .checked_add(tx.tx.len())
        .and_then(|n| n.checked_add(context.cycle_id.len()))
        .and_then(|n| n.checked_add(2048))
        .context("audit marker accounting")?;
    let memory = budget.reserve(size.checked_mul(4).context("audit marker accounting")?)?;
    let marker = Marker {
        schema: "candle-audit-quarantine",
        version: 1,
        coordinate,
        epoch: &active.ledger_epoch,
        tx_id: &tx.tx,
        expected_sha: &tx.new_sha,
        error_class: "audit_evidence_conflict",
        source_kind,
        observed_at: chrono::Utc::now().to_rfc3339(),
        cycle_id: &context.cycle_id,
    };
    let bytes = serde_json::to_vec(&marker)?;
    Ok(Some(PreparedMarker {
        bytes,
        _memory: memory,
        coordinate: coordinate.to_owned(),
        epoch: active.ledger_epoch.clone(),
        tx: tx.tx.clone(),
        sha: tx.new_sha.clone(),
    }))
}
impl AuditFenceGuard<'_> {
    pub(super) fn hold_global(self) -> Result<Recording> {
        checked(&mut self.control.borrow_mut())?;
        let scope = if self.observation.scope_unresolved {
            "recovery_scope_unresolved: audit scope failure"
        } else {
            "audit global_trust failure"
        };
        self.lease.shared.handle.block_startup_writes(scope.into());
        tracing::error!(
            event = "candle_audit_global_hold",
            coordinate = self.coordinate,
            failure_scope = scope
        );
        Ok(Recording::GlobalHeld)
    }
    pub(super) fn record(self, marker: Option<PreparedMarker>) -> Result<Recording> {
        let Some(marker) = marker else {
            return Ok(Recording::Unconfirmed);
        };
        checked(&mut self.control.borrow_mut())?;
        let o = self.observation;
        let (Some(active), Some(tx)) = (&o.active, &o.transaction) else {
            return Ok(Recording::Unconfirmed);
        };
        ensure!(
            marker.coordinate == self.coordinate
                && marker.epoch == active.ledger_epoch
                && marker.tx == tx.tx
                && marker.sha == tx.new_sha,
            "audit finding/fence mismatch"
        );
        let h = &self.lease.shared.handle;
        let path = format!("{}.recovery-conflict", self.coordinate);
        let start = Instant::now();
        let result =
            h.root
                .atomic_write(&path, &marker.bytes, h.uid, AtomicMode::CreateOnly, false);
        self.control.borrow_mut().counters.marker_write_ns += start.elapsed().as_nanos() as u64;
        if result.is_err() {
            h.set_projection_pending(self.coordinate, Some("audit_marker_durability_unknown"));
            h.block_startup_writes("audit marker durability unknown".into());
            tracing::error!(
                event = "candle_audit_marker_failed",
                coordinate = self.coordinate,
                error_class = "audit_marker_durability_unknown"
            );
            return Ok(Recording::GlobalHeld);
        }
        // A crash here leaves the durable marker. Startup sees it before skip.
        #[cfg(test)]
        super::test_hook(4);
        h.set_projection_pending(self.coordinate, Some("audit_evidence_conflict"));
        tracing::error!(event="candle_audit_quarantined", coordinate=self.coordinate, epoch=%marker.epoch, tx_id=%marker.tx,
            error_class="audit_evidence_conflict");
        Ok(Recording::Quarantined)
    }
}

// Admission may fail before a CSV capability can be minted. Revoking this
// registered handle is safe; this path cannot publish a marker or pending.
pub(super) fn hold_admission_failure(h: &StoreHandle) -> Recording {
    h.block_startup_writes("audit global_trust admission failure".into());
    tracing::error!(
        event = "candle_audit_global_hold",
        failure_scope = "global_trust"
    );
    Recording::GlobalHeld
}
