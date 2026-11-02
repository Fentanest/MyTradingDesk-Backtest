//! BADROW schema v2: fixed contracts for Units 2/3/4; no scheduler or auto-clear.
use super::*;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SourceEvidence {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coordinate_index: Option<usize>,
    pub page_index: usize,
    pub raw_response_ref: String,
    pub response_sha256: String,
    pub provider_document_id: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ParsedOhlcv {
    pub open: Option<f64>,
    pub high: Option<f64>,
    pub low: Option<f64>,
    pub close: Option<f64>,
    pub volume: Option<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Actor {
    SeedMigration,
    Collector,
    Operator,
    RecheckService,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum EventKind {
    SeedMigrated,
    AutoDetected,
    ObservationChanged,
    ObservationSuperseded,
    ConflictDetected,
    OperatorApproved,
    OperatorUnapproved,
    NormalStored,
    ResolvedByProvider,
    RefetchQueued,
    RefetchStarted,
    RefetchFinished,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum RefetchState {
    Queued,
    Running,
    Completed,
    Failed,
    Deferred,
    Unconfirmed,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum RefetchOutcome {
    StillInvalid,
    NormalStoredWalPending,
    NormalStoredFinalityPending,
    ResolvedByProvider,
    RowAbsent,
    RangeNotReached,
    ProviderRetentionExpired,
    Blocked,
    Failed,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum RecheckReason {
    WindowClosed,
    TargetRemoved,
    DateUnknown,
    PendingSettlement,
    PriceBasisConflict,
    StorageUnavailable,
    ProviderUnavailable,
    CredentialRejected,
    BudgetExhausted,
    ProviderNoData,
    UnexplainedResponse,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ResultReference {
    pub request_id: String,
    pub artifact_sha256: String,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RefetchResult {
    pub outcome: RefetchOutcome,
    pub reason: Option<RecheckReason>,
    pub result_ref: Option<ResultReference>,
    pub response_sha256: Option<String>,
    pub provider_document_id: Option<String>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Refetch {
    /// Target observation; retained across a later bad-row reopening.
    pub observation_revision: u64,
    pub request_id: String,
    pub state: RefetchState,
    pub queued_at: String,
    pub started_at: Option<String>,
    pub last_attempt_at: Option<String>,
    pub completed_at: Option<String>,
    pub next_retry_at: Option<String>,
    pub result: Option<RefetchResult>,
}
impl Refetch {
    pub(super) fn validate(&self) -> Result<()> {
        ensure!(safe(&self.request_id), "invalid_refetch_request");
        ensure!(
            self.observation_revision > 0,
            "invalid_refetch_observation_revision"
        );
        instant(&self.queued_at)?;
        for at in [
            &self.started_at,
            &self.last_attempt_at,
            &self.completed_at,
            &self.next_retry_at,
        ]
        .into_iter()
        .flatten()
        {
            instant(at)?;
        }
        match self.state {
            RefetchState::Queued => ensure!(
                self.completed_at.is_none() && self.result.is_none(),
                "invalid_refetch_pending"
            ),
            RefetchState::Running => ensure!(
                self.started_at.is_some()
                    && self.last_attempt_at.is_some()
                    && self.completed_at.is_none()
                    && self.result.is_none(),
                "invalid_refetch_running"
            ),
            _ => ensure!(
                self.completed_at.is_some() && self.result.is_some(),
                "refetch_result_missing"
            ),
        }
        if let Some(r) = &self.result {
            let valid = match self.state {
                RefetchState::Completed => matches!(
                    r.outcome,
                    RefetchOutcome::StillInvalid
                        | RefetchOutcome::NormalStoredWalPending
                        | RefetchOutcome::NormalStoredFinalityPending
                        | RefetchOutcome::ResolvedByProvider
                ),
                RefetchState::Failed => r.outcome == RefetchOutcome::Failed && r.reason.is_some(),
                RefetchState::Deferred => {
                    r.outcome == RefetchOutcome::Blocked && r.reason.is_some()
                }
                RefetchState::Unconfirmed => matches!(
                    r.outcome,
                    RefetchOutcome::RowAbsent
                        | RefetchOutcome::RangeNotReached
                        | RefetchOutcome::ProviderRetentionExpired
                ),
                _ => false,
            };
            ensure!(valid, "refetch_outcome_state_mismatch");
            if matches!(
                self.state,
                RefetchState::Completed | RefetchState::Unconfirmed
            ) {
                ensure!(
                    r.result_ref.is_some()
                        && r.response_sha256.is_some()
                        && r.provider_document_id.is_some(),
                    "refetch_result_evidence_missing"
                );
            }
            if let Some(v) = &r.result_ref {
                ensure!(
                    v.request_id == self.request_id && digest(&v.artifact_sha256),
                    "invalid_refetch_result_ref"
                );
            }
            for h in [&r.response_sha256, &r.provider_document_id]
                .into_iter()
                .flatten()
            {
                ensure!(digest(h), "invalid_refetch_evidence");
            }
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum CorrectionState {
    WalPending,
    FinalityPending,
    EligibleSettled,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum FinalityState {
    Pending,
    Confirmed,
    NotRequired,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CorrectionEvidence {
    pub state: CorrectionState,
    pub selected_provider_timestamp: i64,
    pub selection_proof_id: String,
    pub normal_row_content_sha256: String,
    pub row_proof_id: String,
    pub response_sha256: String,
    pub wal_transaction_id: String,
    pub wal_receipt_sha256: Option<String>,
    pub stored_at: String,
    pub settled_at: Option<String>,
    pub finality: FinalityState,
    pub finality_proof_id: Option<String>,
}
impl CorrectionEvidence {
    pub(super) fn validate(&self, o: &Observation) -> Result<()> {
        ensure!(
            Some(self.selected_provider_timestamp) == o.timestamp,
            "correction_label_mismatch"
        );
        for h in [
            &self.selection_proof_id,
            &self.normal_row_content_sha256,
            &self.row_proof_id,
            &self.response_sha256,
        ] {
            ensure!(digest(h), "invalid_correction_proof");
        }
        ensure!(wal_transaction_id(&self.wal_transaction_id), "invalid_wal_transaction");
        instant(&self.stored_at)?;
        for h in [&self.wal_receipt_sha256, &self.finality_proof_id]
            .into_iter()
            .flatten()
        {
            ensure!(digest(h), "invalid_settlement_proof");
        }
        if let Some(at) = &self.settled_at {
            instant(at)?;
        }
        match self.state {
            CorrectionState::WalPending => ensure!(
                self.wal_receipt_sha256.is_none() && self.settled_at.is_none(),
                "invalid_wal_pending"
            ),
            CorrectionState::FinalityPending => ensure!(
                self.wal_receipt_sha256.is_some()
                    && self.settled_at.is_some()
                    && self.finality == FinalityState::Pending,
                "invalid_finality_pending"
            ),
            CorrectionState::EligibleSettled => ensure!(
                self.wal_receipt_sha256.is_some()
                    && self.settled_at.is_some()
                    && self.finality != FinalityState::Pending,
                "invalid_eligible_settlement"
            ),
        }
        ensure!(
            (self.finality == FinalityState::Confirmed) == self.finality_proof_id.is_some(),
            "invalid_finality_proof"
        );
        Ok(())
    }
}

/// WAL IDs are references, not paths or operator/request IDs. Keep the common
/// `safe` grammar unchanged. Writers produce a fresh nanos-pid-sequence ID,
/// optionally prefixed by a collection attempt or KH-1 page proof intent.
fn wal_transaction_id(value: &str) -> bool {
    fn fresh(value: &str) -> bool {
        let parts: Vec<_> = value.split('-').collect();
        parts.len() == 3 && parts.iter().enumerate().all(|(index, part)| {
            !part.is_empty() && part.len() <= if index == 1 { 10 } else { 20 }
                && part.bytes().all(|b| b.is_ascii_digit())
                && part.parse::<u64>().is_ok_and(|number| number.to_string() == *part)
        })
    }
    if value.is_empty() || value.len() > 128 { return false; }
    if let Some((intent, tx)) = value.split_once("--") {
        (intent.strip_prefix("kh1:").is_some_and(digest) || fresh(intent)) && fresh(tx)
    } else { fresh(value) }
}

#[cfg(test)]
mod wal_id_tests {
    use super::*;
    #[test]
    fn writer_transaction_ids_are_lossless_and_path_safe() {
        let tx = crate::candle_wal::tx_id();
        for id in [tx.clone(), format!("{tx}--{tx}"),format!("kh1:{}--{tx}","a".repeat(64))] {
            assert!(wal_transaction_id(&id), "{id}");
        }
        for id in ["../1-2-3", "1-2-3/../x", "kh1:abc--1-2-3", "1-2-3--1-2-3--1-2-3", "01-2-3", "1-2", "1-2-3\n"] {
            assert!(!wal_transaction_id(id), "{id}");
        }
        assert!(!wal_transaction_id(&format!("kh1:{}--1-2-3", "a".repeat(129))));
        assert!(!safe(&format!("kh1:{}--{tx}","a".repeat(64))));
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ResolutionEvidence {
    pub resolved_at: String,
    pub observation_revision: u64,
    pub raw_row_sha256s: Vec<String>,
    pub correction: CorrectionEvidence,
}

/// Persisted progress is not evidence that a worker is currently alive.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RecheckProgress {
    pub last_tick_at: Option<String>,
    pub last_attempt_at: Option<String>,
    pub last_completed_at: Option<String>,
    pub last_failure_at: Option<String>,
    pub last_failure: Option<RecheckReason>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum WorkerStatus {
    NotConnected,
    Running,
    Idle,
    Stopped,
    Unknown,
}
#[derive(Serialize)]
pub(crate) struct RecheckSummary {
    pub connected: bool,
    pub worker_active: bool,
    pub worker_status: WorkerStatus,
    pub last_tick_at: Option<String>,
    pub worker_started_at: Option<String>,
    pub last_attempt_at: Option<String>,
    pub last_completed_at: Option<String>,
    pub last_failure_at: Option<String>,
    pub last_failure: Option<RecheckReason>,
    pub due_count: usize,
    pub queued_count: usize,
    pub running_count: usize,
    pub delayed_count: usize,
    pub failure_count: usize,
    pub queue_limit: usize,
    pub concurrency_limit: usize,
    pub coordinate_cooldown_seconds: i64,
}
