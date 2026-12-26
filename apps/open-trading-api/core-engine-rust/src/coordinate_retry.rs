//! N7-§9-R durable, single-coordinate manual retry command journal.
//!
//! Admission resolves a live L snapshot descriptor, rechecks the native
//! checkpoint, and fsyncs this journal before returning 202. The dispatcher
//! shares each native updater's UPDATE_RUNNING exclusion and never creates a
//! campaign, resets attempts, widens a coordinate, or enters a history rebase.
//! N14-D permits only an already isolated confirmed W/M/Y coordinate's settled
//! terminal coverage to enter that same durable manual-retry path. Those
//! coordinates are re-registered for the next ET weekend transport window;
//! the protected POST never turns into an immediate provider send.

use crate::{ingestion_coordinates::RetryDescriptor, state::EngineState};
use anyhow::{anyhow, Context, Result};
use axum::{
    extract::{Path as AxumPath, State},
    http::StatusCode,
    Json,
};
use chrono::{DateTime, Duration as ChronoDuration, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::BTreeSet,
    fs::File,
    io::Read,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};

const JOURNAL_CAP: usize = 16 << 20;
const RECORD_CAP: usize = 16 << 10;
const RECORDS_CAP: usize = 10_000;
const PENDING_CAP: usize = 256;
const RETENTION_DAYS: i64 = 7;

fn digest(bytes: &[u8]) -> String {
    crate::util::sha256_hex(bytes)
}
fn valid_digest(value: &str) -> bool {
    crate::util::is_valid_sha256_hex(value)
}
fn valid_typed_digest(value: &str, prefix: &str) -> bool {
    value.strip_prefix(prefix).is_some_and(valid_digest)
}
fn now() -> String {
    crate::util::now_rfc3339_millis()
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum RetryState {
    Queued,
    QueuedForNextWindow,
    Waiting,
    Running,
    Settled,
    Rejected,
    Superseded,
    Expired,
    OutcomeUnknown,
}

pub(crate) enum NativeRetryRecovery {
    BeforeIntent,
    Active {
        attempts_ls: u64,
        attempts_kis: u64,
        not_before: Option<String>,
    },
    Terminal {
        complete: bool,
        attempts_ls: u64,
        attempts_kis: u64,
        not_before: Option<String>,
    },
    Unknown,
}

impl RetryState {
    fn active(self) -> bool {
        matches!(
            self,
            Self::Queued | Self::QueuedForNextWindow | Self::Waiting | Self::Running
        )
    }
    fn as_str(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::QueuedForNextWindow => "queued_for_next_window",
            Self::Waiting => "waiting",
            Self::Running => "running",
            Self::Settled => "settled",
            Self::Rejected => "rejected",
            Self::Superseded => "superseded",
            Self::Expired => "expired",
            Self::OutcomeUnknown => "outcome_unknown",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct RetryPreflight {
    pub not_before: Option<String>,
    pub queued_for_next_window: bool,
}

impl RetryPreflight {
    pub(crate) fn immediate(not_before: Option<String>) -> Self {
        Self {
            not_before,
            queued_for_next_window: false,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
struct RetryCommand {
    retry_id: String,
    operator_request_id: String,
    principal_digest: String,
    idempotency_digest: String,
    payload_digest: String,
    operation_digest: String,
    owner: String,
    origin_campaign_id: String,
    coordinate_id: String,
    coordinate_revision: String,
    native_key: String,
    original_attempts_ls: u64,
    original_attempts_kis: u64,
    attempts_ls: u64,
    attempts_kis: u64,
    not_before: Option<String>,
    created_at: String,
    updated_at: String,
    state: RetryState,
    reason: Option<String>,
    request_binding: Value,
    native_outcome_ref: Option<String>,
    #[serde(default)]
    native_intent_recovered: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
struct RetryJournal {
    schema_version: u32,
    sequence: u64,
    commands: Vec<RetryCommand>,
}
impl Default for RetryJournal {
    fn default() -> Self {
        Self {
            schema_version: 1,
            sequence: 0,
            commands: Vec::new(),
        }
    }
}

#[derive(Debug)]
pub(crate) struct RetryService {
    path: PathBuf,
    journal: Mutex<RetryJournal>,
    worker: AtomicBool,
    #[cfg(test)]
    test_now: Mutex<Option<DateTime<Utc>>>,
    #[cfg(test)]
    test_persist_failure: Mutex<Option<&'static str>>,
    #[cfg(test)]
    worker_done: tokio::sync::Notify,
}

fn validate_journal(journal: &RetryJournal) -> Result<()> {
    anyhow::ensure!(
        journal.schema_version == 1,
        "retry_journal_unsupported_version"
    );
    anyhow::ensure!(
        journal.commands.len() <= RECORDS_CAP,
        "retry_capacity_exceeded"
    );
    anyhow::ensure!(
        journal
            .commands
            .iter()
            .filter(|command| command.state.active())
            .count()
            <= PENDING_CAP,
        "retry_capacity_exceeded"
    );
    let mut ids = BTreeSet::new();
    for command in &journal.commands {
        anyhow::ensure!(
            ids.insert(command.retry_id.as_str()),
            "retry_journal_duplicate_id"
        );
        anyhow::ensure!(
            serde_json::to_vec(command)?.len() <= RECORD_CAP,
            "retry_record_too_large"
        );
        anyhow::ensure!(
            valid_digest(&command.principal_digest)
                && valid_digest(&command.idempotency_digest)
                && valid_digest(&command.payload_digest)
                && valid_digest(&command.operation_digest),
            "retry_journal_invalid_digest"
        );
    }
    Ok(())
}

fn load_journal(path: &Path) -> Result<RetryJournal> {
    let mut file = match File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(RetryJournal::default())
        }
        Err(error) => return Err(error).context("open retry journal"),
    };
    let mut bytes = Vec::new();
    file.by_ref()
        .take(JOURNAL_CAP as u64 + 1)
        .read_to_end(&mut bytes)?;
    anyhow::ensure!(bytes.len() <= JOURNAL_CAP, "retry_journal_too_large");
    let journal: RetryJournal = serde_json::from_slice(&bytes).context("decode retry journal")?;
    validate_journal(&journal)?;
    Ok(journal)
}

fn persist(path: &Path, journal: &RetryJournal) -> Result<()> {
    validate_journal(journal)?;
    let bytes = serde_json::to_vec(journal)?;
    anyhow::ensure!(bytes.len() <= JOURNAL_CAP, "retry_capacity_exceeded");
    let text = std::str::from_utf8(&bytes).expect("JSON is UTF-8");
    crate::backfill_util::write_atomic(path, text)
}

impl RetryService {
    pub(crate) fn open(root: &str) -> Result<Self> {
        let path = Path::new(root).join("candle-ingestion/coordinate-retries.json");
        let mut journal = load_journal(&path)?;
        let stamp = now();
        let mut changed = false;
        for command in &mut journal.commands {
            if command.state == RetryState::Running {
                let recovered = if command.owner == "kr_incremental" {
                    crate::candle_store::recover_manual_retry(
                        root,
                        &command.native_key,
                        &command.retry_id,
                    )
                } else {
                    crate::us_candle_store::recover_manual_retry(
                        root,
                        &command.native_key,
                        &command.retry_id,
                        command.owner == "us_period_incremental",
                    )
                };
                match recovered {
                    NativeRetryRecovery::BeforeIntent => {
                        command.native_intent_recovered = false;
                        command.state = RetryState::Queued;
                        command.reason = Some("native_intent_not_recorded".into());
                    }
                    NativeRetryRecovery::Active {
                        attempts_ls,
                        attempts_kis,
                        not_before,
                    } => {
                        command.native_intent_recovered = true;
                        command.attempts_ls = attempts_ls;
                        command.attempts_kis = attempts_kis;
                        command.not_before = not_before;
                        command.state = if command.not_before.is_some() {
                            RetryState::Waiting
                        } else {
                            RetryState::Queued
                        };
                        command.reason = Some("native_attempt_consumed_recovered".into());
                    }
                    NativeRetryRecovery::Terminal {
                        complete,
                        attempts_ls,
                        attempts_kis,
                        not_before,
                    } => {
                        command.native_intent_recovered = false;
                        command.attempts_ls = attempts_ls;
                        command.attempts_kis = attempts_kis;
                        command.not_before = not_before;
                        command.state = if complete {
                            RetryState::Settled
                        } else {
                            RetryState::Rejected
                        };
                        command.reason = (!complete).then(|| "native_retry_terminal".into());
                    }
                    NativeRetryRecovery::Unknown => {
                        command.native_intent_recovered = false;
                        command.state = RetryState::OutcomeUnknown;
                        command.reason = Some("native_attempt_outcome_unknown".into());
                    }
                }
                command.updated_at = stamp.clone();
                changed = true;
            }
        }
        if changed {
            persist(&path, &journal)?;
        }
        Ok(Self {
            path,
            journal: Mutex::new(journal),
            worker: AtomicBool::new(false),
            #[cfg(test)]
            test_now: Mutex::new(None),
            #[cfg(test)]
            test_persist_failure: Mutex::new(None),
            #[cfg(test)]
            worker_done: tokio::sync::Notify::new(),
        })
    }

    fn dispatch_now(&self) -> DateTime<Utc> {
        #[cfg(test)]
        if let Some(now) = *self.test_now.lock().unwrap() {
            return now;
        }
        Utc::now()
    }

    #[cfg(test)]
    pub(crate) fn test_worker_active(&self) -> bool {
        self.worker.load(Ordering::Acquire)
    }

    #[cfg(test)]
    fn set_test_now(&self, now: DateTime<Utc>) {
        *self.test_now.lock().unwrap() = Some(now);
    }

    #[cfg(test)]
    fn set_test_persist_failure(&self, stage: Option<&'static str>) {
        *self.test_persist_failure.lock().unwrap() = stage;
    }

    /// Wait for the current dispatcher generation to clear `worker`. Unlike a
    /// fixed polling loop, this survives arbitrarily slow fsyncs while still
    /// failing instead of hanging forever if the worker never exits.
    #[cfg(test)]
    pub(crate) async fn wait_worker_idle(&self) {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(30);
        loop {
            if !self.worker.load(Ordering::SeqCst) {
                return;
            }
            let notified = self.worker_done.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            if !self.worker.load(Ordering::SeqCst) {
                return;
            }
            if tokio::time::timeout_at(deadline, notified).await.is_err() {
                assert!(
                    !self.worker.load(Ordering::SeqCst),
                    "coordinate retry dispatcher did not become idle within 30s"
                );
                return;
            }
        }
    }

    fn persist_candidate(&self, journal: &RetryJournal) -> Result<()> {
        use std::io::Write;

        validate_journal(journal)?;
        let bytes = serde_json::to_vec(journal)?;
        anyhow::ensure!(bytes.len() <= JOURNAL_CAP, "retry_capacity_exceeded");
        let previous = std::fs::read(&self.path).ok();
        crate::backfill_util::create_parent(&self.path)
            .map_err(|_| anyhow!("storage_unavailable"))?;
        #[cfg(test)]
        let failure = *self.test_persist_failure.lock().unwrap();
        #[cfg(not(test))]
        let failure: Option<&'static str> = None;
        if failure == Some("create") {
            return Err(anyhow!("storage_unavailable"));
        }
        static SEQUENCE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let temporary = self.path.with_extension(format!(
            "candidate-{}-{}.tmp",
            std::process::id(),
            SEQUENCE.fetch_add(1, Ordering::Relaxed)
        ));
        let mut file = File::create(&temporary).map_err(|_| anyhow!("storage_unavailable"))?;
        if failure == Some("write") || file.write_all(&bytes).is_err() {
            let _ = std::fs::remove_file(&temporary);
            return Err(anyhow!("storage_unavailable"));
        }
        if failure == Some("file_fsync") || file.sync_all().is_err() {
            drop(file);
            let _ = std::fs::remove_file(&temporary);
            return Err(anyhow!("storage_unavailable"));
        }
        drop(file);
        if failure == Some("rename") || std::fs::rename(&temporary, &self.path).is_err() {
            let _ = std::fs::remove_file(&temporary);
            return Err(anyhow!("storage_unavailable"));
        }
        let parent_synced = failure != Some("parent_fsync")
            && crate::backfill_util::sync_parent(&self.path).is_ok();
        if parent_synced {
            return Ok(());
        }
        // A failure after rename must restore the previously published journal;
        // otherwise a returned 503 becomes an accepted command after restart.
        let restored = match previous {
            Some(bytes) => std::str::from_utf8(&bytes)
                .ok()
                .and_then(|text| crate::backfill_util::write_atomic(&self.path, text).ok())
                .is_some(),
            None => {
                std::fs::remove_file(&self.path)
                    .or_else(|error| {
                        (error.kind() == std::io::ErrorKind::NotFound)
                            .then_some(())
                            .ok_or(error)
                    })
                    .is_ok()
                    && crate::backfill_util::sync_parent(&self.path).is_ok()
            }
        };
        anyhow::ensure!(restored, "storage_unavailable");
        Err(anyhow!("storage_unavailable"))
    }

    fn response(command: &RetryCommand, deduplicated: bool) -> Value {
        json!({
            "schema_version":1,"operator_request_id":command.operator_request_id,"retry_id":command.retry_id,
            "owner":command.owner,"coordinate_id":command.coordinate_id,"coordinate_revision":command.coordinate_revision,
            "state":command.state.as_str(),"reason":command.reason,"not_before":command.not_before,
            "attempts":{"ls":command.attempts_ls,"kis":command.attempts_kis},
            "attempts_scope":"current_persisted_retry_cycle","request_binding":command.request_binding,
            "deduplicated":deduplicated
        })
    }

    fn find_command_response(
        &self,
        predicate: impl Fn(&RetryCommand) -> bool,
        include_op: bool,
    ) -> Option<Value> {
        self.journal
            .lock()
            .unwrap()
            .commands
            .iter()
            .find(|command| predicate(command))
            .map(|command| Self::response(command, include_op))
    }

    fn get(&self, retry_id: &str) -> Option<Value> {
        self.find_command_response(|command| command.retry_id == retry_id, false)
    }

    fn get_operation(&self, operation_digest: &str) -> Option<Value> {
        self.find_command_response(
            |command| command.operation_digest == operation_digest,
            true,
        )
    }

    fn replay(&self, request: &InternalRetryRequest) -> Result<Option<Value>> {
        let journal = self.journal.lock().unwrap();
        if let Some(command) = journal.commands.iter().find(|command| {
            command.principal_digest == request.principal_digest
                && command.idempotency_digest == request.idempotency_digest
        }) {
            anyhow::ensure!(
                command.payload_digest == request.payload_digest,
                "idempotency_conflict"
            );
            return Ok(Some(Self::response(command, true)));
        }
        Ok(journal
            .commands
            .iter()
            .find(|command| {
                command.owner == request.owner
                    && command.coordinate_id == request.coordinate_id
                    && command.coordinate_revision == request.coordinate_revision
                    && command.state.active()
            })
            .map(|command| Self::response(command, true)))
    }

    fn admit(
        &self,
        request: &InternalRetryRequest,
        descriptor: RetryDescriptor,
        preflight: RetryPreflight,
    ) -> Result<(Value, bool)> {
        let mut journal = self.journal.lock().unwrap();
        if let Some(command) = journal.commands.iter().find(|command| {
            command.principal_digest == request.principal_digest
                && command.idempotency_digest == request.idempotency_digest
        }) {
            anyhow::ensure!(
                command.payload_digest == request.payload_digest,
                "idempotency_conflict"
            );
            return Ok((Self::response(command, true), true));
        }
        if let Some(command) = journal.commands.iter().find(|command| {
            command.owner == request.owner
                && command.coordinate_id == request.coordinate_id
                && command.coordinate_revision == request.coordinate_revision
                && command.state.active()
        }) {
            return Ok((Self::response(command, true), true));
        }
        let mut candidate = journal.clone();
        prune_terminal(&mut candidate);
        anyhow::ensure!(
            candidate.commands.len() < RECORDS_CAP
                && candidate
                    .commands
                    .iter()
                    .filter(|command| command.state.active())
                    .count()
                    < PENDING_CAP,
            "retry_capacity_exceeded"
        );
        candidate.sequence = candidate
            .sequence
            .checked_add(1)
            .ok_or_else(|| anyhow!("retry_capacity_exceeded"))?;
        let stamp = now();
        let retry_hash = digest(
            serde_json::to_string(&(
                request.payload_digest.as_str(),
                candidate.sequence,
                stamp.as_str(),
            ))?
            .as_bytes(),
        );
        let command = RetryCommand {
            retry_id: format!("retry-{}-{}", candidate.sequence, &retry_hash[..16]),
            operator_request_id: request.operator_request_id.clone(),
            principal_digest: request.principal_digest.clone(),
            idempotency_digest: request.idempotency_digest.clone(),
            payload_digest: request.payload_digest.clone(),
            operation_digest: request.operation_digest.clone(),
            owner: descriptor.owner,
            origin_campaign_id: descriptor.campaign,
            coordinate_id: descriptor.coordinate_id,
            coordinate_revision: descriptor.revision,
            native_key: descriptor.native_key,
            original_attempts_ls: descriptor.attempts_ls,
            original_attempts_kis: descriptor.attempts_kis,
            attempts_ls: descriptor.attempts_ls,
            attempts_kis: descriptor.attempts_kis,
            not_before: preflight.not_before.clone(),
            created_at: stamp.clone(),
            updated_at: stamp,
            state: if preflight.queued_for_next_window {
                RetryState::QueuedForNextWindow
            } else if preflight.not_before.is_some() {
                RetryState::Waiting
            } else {
                RetryState::Queued
            },
            reason: if preflight.queued_for_next_window {
                Some("queued_for_next_window".into())
            } else {
                preflight
                    .not_before
                    .as_ref()
                    .map(|_| "retry_deadline_pending".into())
            },
            request_binding: descriptor.request_binding,
            native_outcome_ref: None,
            native_intent_recovered: false,
        };
        anyhow::ensure!(
            serde_json::to_vec(&command)?.len() <= RECORD_CAP,
            "retry_record_too_large"
        );
        candidate.commands.push(command);
        // The candidate is not observable through GET/replay/dedup until the
        // complete atomic write (including directory fsync) succeeds.
        self.persist_candidate(&candidate)?;
        *journal = candidate;
        let command = journal.commands.last().expect("inserted command");
        Ok((Self::response(command, false), false))
    }

    fn next(&self) -> Result<Option<RetryCommand>> {
        let mut journal = self.journal.lock().unwrap();
        let mut candidate = journal.clone();
        let stamp = self.dispatch_now();
        let mut changed = false;
        for command in &mut candidate.commands {
            if command.state.active()
                && DateTime::parse_from_rfc3339(&command.created_at)
                    .map(|at| {
                        at.with_timezone(&Utc) + ChronoDuration::days(RETENTION_DAYS) <= stamp
                    })
                    .unwrap_or(true)
            {
                command.state = RetryState::Expired;
                command.reason = Some("retry_expired".into());
                command.updated_at = now();
                changed = true;
            }
        }
        let selected = candidate.commands.iter().position(|command| {
            matches!(
                command.state,
                RetryState::Queued | RetryState::QueuedForNextWindow | RetryState::Waiting
            ) && command
                .not_before
                .as_deref()
                .and_then(|value| DateTime::parse_from_rfc3339(value).ok())
                .is_none_or(|at| at.with_timezone(&Utc) <= stamp)
        });
        let result = if let Some(index) = selected {
            let command = &mut candidate.commands[index];
            command.state = RetryState::Running;
            if command.reason.as_deref() != Some("native_attempt_consumed_recovered") {
                command.reason = None;
            }
            command.updated_at = now();
            changed = true;
            Some(command.clone())
        } else {
            None
        };
        if changed {
            self.persist_candidate(&candidate)?;
            *journal = candidate;
        }
        Ok(result)
    }

    fn settle(&self, retry_id: &str, outcome: NativeRetryOutcome) -> Result<()> {
        let mut journal = self.journal.lock().unwrap();
        let mut candidate = journal.clone();
        let command = candidate
            .commands
            .iter_mut()
            .find(|command| command.retry_id == retry_id)
            .ok_or_else(|| anyhow!("retry_not_found"))?;
        command.state = match outcome.state.as_str() {
            "settled" => RetryState::Settled,
            "waiting" => RetryState::Waiting,
            "superseded" => RetryState::Superseded,
            "outcome_unknown" => RetryState::OutcomeUnknown,
            _ => RetryState::Rejected,
        };
        command.reason = outcome.reason;
        command.not_before = outcome.not_before;
        command.attempts_ls = outcome.attempts_ls;
        command.attempts_kis = outcome.attempts_kis;
        command.native_outcome_ref = outcome.native_outcome_ref;
        command.native_intent_recovered = command.state == RetryState::Waiting;
        command.updated_at = now();
        self.persist_candidate(&candidate)?;
        *journal = candidate;
        Ok(())
    }

    fn next_wake(&self) -> Option<Duration> {
        let journal = self.journal.lock().unwrap();
        let now = self.dispatch_now();
        journal
            .commands
            .iter()
            .filter(|command| {
                matches!(
                    command.state,
                    RetryState::Waiting | RetryState::QueuedForNextWindow
                )
            })
            .filter_map(|command| command.not_before.as_deref())
            .filter_map(|raw| DateTime::parse_from_rfc3339(raw).ok())
            .map(|at| (at.with_timezone(&Utc) - now).to_std().unwrap_or_default())
            .min()
    }
}

fn prune_terminal(journal: &mut RetryJournal) {
    if journal.commands.len() < RECORDS_CAP {
        return;
    }
    let cutoff = Utc::now() - ChronoDuration::days(RETENTION_DAYS);
    journal.commands.retain(|command| {
        command.state.active()
            || DateTime::parse_from_rfc3339(&command.updated_at)
                .map(|at| at.with_timezone(&Utc) >= cutoff)
                .unwrap_or(true)
    });
}

#[derive(Clone, Debug)]
pub(crate) struct NativeRetryOutcome {
    pub state: String,
    pub reason: Option<String>,
    pub not_before: Option<String>,
    pub attempts_ls: u64,
    pub attempts_kis: u64,
    pub native_outcome_ref: Option<String>,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InternalRetryRequest {
    schema_version: u32,
    owner: String,
    origin_campaign_id: String,
    coordinate_id: String,
    coordinate_revision: String,
    snapshot_id: String,
    operator_request_id: String,
    principal_digest: String,
    idempotency_digest: String,
    payload_digest: String,
    operation_digest: String,
}

fn request_payload_digest(request: &InternalRetryRequest) -> String {
    digest(
        serde_json::to_string(&(
            "n7-coordinate-retry.v1",
            request.schema_version,
            request.owner.as_str(),
            request.origin_campaign_id.as_str(),
            request.coordinate_id.as_str(),
            request.coordinate_revision.as_str(),
            request.snapshot_id.as_str(),
        ))
        .expect("retry tuple")
        .as_bytes(),
    )
}

fn error(status: StatusCode, code: &str) -> (StatusCode, Json<Value>) {
    (
        status,
        Json(
            json!({"error":{"code":code,"category":"retry","resumable":status.is_server_error()}}),
        ),
    )
}

fn mapped_error(message: &str) -> (StatusCode, Json<Value>) {
    match message {
        "snapshot_expired" => error(StatusCode::GONE, message),
        "coordinate_not_found" => error(StatusCode::NOT_FOUND, message),
        "coordinate_changed"
        | "idempotency_conflict"
        | "already_complete"
        | "non_retryable"
        | "attempts_exhausted"
        | "fallback_unsupported"
        | "already_running"
        | "historical_retry_target_unsupported"
        | "not_collection_target"
        | "safety_window_unavailable" => error(StatusCode::CONFLICT, message),
        "retry_capacity_exceeded" | "storage_unavailable" | "provider_unavailable" => {
            error(StatusCode::SERVICE_UNAVAILABLE, message)
        }
        _ => error(StatusCode::BAD_REQUEST, message),
    }
}

pub(crate) fn eligibility(descriptor: &RetryDescriptor) -> Result<()> {
    anyhow::ensure!(!matches!(descriptor.coverage_state.as_str(),"provider_gap_unhandled"|"provider_gap_excluded"),"provider_row_recheck_owned");
    anyhow::ensure!(
        matches!(descriptor.timeframe.as_str(), "D" | "W" | "M" | "Y"),
        "manual_dispatch_not_supported"
    );
    anyhow::ensure!(
        !matches!(
            descriptor.coverage_state.as_str(),
            "complete_ls" | "complete_kis" | "no_trade_proved" | "not_expected"
        ),
        "already_complete"
    );
    let legacy_kis_pending = descriptor.is_us()
        && matches!(descriptor.execution_state.as_str(), "kis_queued" | "kis_inflight" | "kis_retry_wait");
    anyhow::ensure!(
        (!legacy_kis_pending && descriptor.coverage_state == "missing_retryable"
            && matches!(
                descriptor.error_class.as_str(),
                "provider_transient" | "credential_unavailable"
            ))
            || (!descriptor.is_us() && descriptor.execution_state == "kis_queued")
            || descriptor.is_us_terminal()
            || descriptor.coverage_state == "target_removed",
        "non_retryable"
    );
    Ok(())
}

pub async fn post_handler(
    State(engine): State<Arc<EngineState>>,
    Json(request): Json<InternalRetryRequest>,
) -> std::result::Result<(StatusCode, Json<Value>), (StatusCode, Json<Value>)> {
    if request.schema_version != 1
        || !matches!(
            request.owner.as_str(),
            "kr_incremental" | "us_incremental" | "us_period_incremental"
        )
        || !valid_typed_digest(&request.coordinate_id, "coord1:")
        || !valid_typed_digest(&request.coordinate_revision, "rev1:")
        || !valid_digest(&request.principal_digest)
        || !valid_digest(&request.idempotency_digest)
        || !valid_digest(&request.payload_digest)
        || !valid_digest(&request.operation_digest)
        || request_payload_digest(&request) != request.payload_digest
    {
        return Err(error(StatusCode::BAD_REQUEST, "invalid_retry_request"));
    }
    // A durable replay wins before the live checkpoint is re-read: the
    // dispatcher's settle legitimately advances the coordinate revision, so an
    // identical idempotent retransmission must still return its accepted body.
    if let Some(body) = engine
        .candle_ingestion
        .coordinate_retries
        .replay(&request)
        .map_err(|error| mapped_error(&error.to_string()))?
    {
        return Ok((StatusCode::OK, Json(body)));
    }
    let descriptor = engine
        .candle_ingestion
        .expected_coordinates
        .resolve_retry(
            &request.snapshot_id,
            &request.owner,
            &request.origin_campaign_id,
            &request.coordinate_id,
            &request.coordinate_revision,
        )
        .map_err(|failure| failure.response())?;
    eligibility(&descriptor).map_err(|error| mapped_error(&error.to_string()))?;
    // Explicit retry validates identity independently of automatic target membership.
    let market = if request.owner == "kr_incremental" {
        crate::collection_targets::Market::Kr
    } else {
        crate::collection_targets::Market::Us
    };
    let admission =
        crate::collection_targets::equity_admission(&engine.data_root, market, &descriptor.symbol);
    if admission.refusal().is_some() {
        return Err(mapped_error("not_collection_target"));
    }
    let current = crate::ingestion_coordinates::resolve_current_retry(
        &engine.data_root,
        &request.owner,
        &request.origin_campaign_id,
        &request.coordinate_id,
        &request.coordinate_revision,
    )
    .map_err(|failure| failure.response())?;
    let preflight = match request.owner.as_str() {
        "kr_incremental" => crate::candle_store::manual_retry_preflight(&engine, &current)
            .map(RetryPreflight::immediate),
        "us_incremental" | "us_period_incremental" => {
            crate::us_candle_store::manual_retry_preflight_at(
                &engine,
                &current,
                engine.candle_ingestion.coordinate_retries.dispatch_now(),
            )
            .await
        }
        _ => unreachable!(),
    }
    .map_err(|error| mapped_error(&error.to_string()))?;
    let (body, deduplicated) = engine
        .candle_ingestion
        .coordinate_retries
        .admit(&request, current.clone(), preflight.clone())
        .map_err(|error| mapped_error(&error.to_string()))?;
    spawn_dispatcher(engine.clone());
    Ok((
        if deduplicated {
            StatusCode::OK
        } else {
            StatusCode::ACCEPTED
        },
        Json(body),
    ))
}

pub async fn get_handler(
    State(engine): State<Arc<EngineState>>,
    AxumPath(retry_id): AxumPath<String>,
) -> std::result::Result<Json<Value>, (StatusCode, Json<Value>)> {
    if retry_id.is_empty() || retry_id.len() > 128 {
        return Err(error(StatusCode::BAD_REQUEST, "invalid_retry_id"));
    }
    let body = if let Some(value) = retry_id.strip_prefix("operation1:") {
        if !valid_digest(value) {
            return Err(error(StatusCode::BAD_REQUEST, "invalid_operation_digest"));
        }
        engine
            .candle_ingestion
            .coordinate_retries
            .get_operation(value)
    } else {
        engine.candle_ingestion.coordinate_retries.get(&retry_id)
    };
    body.map(Json)
        .ok_or_else(|| error(StatusCode::NOT_FOUND, "retry_not_found"))
}

pub(crate) fn native_retry_error_reason(message: &str) -> &'static str {
    if message.starts_with("period_reset_incomplete") {
        "period_reset_incomplete"
    } else if message.contains("already_running") {
        "already_running"
    } else if message.contains("storage_pending") {
        "storage_unavailable"
    } else {
        "native_retry_failed"
    }
}

pub(crate) fn spawn_dispatcher(engine: Arc<EngineState>) {
    use crate::candle_store::collection_gate as gate;
    if gate::is_shutting_down(&engine.data_root) {
        return;
    }
    #[cfg(test)]
    crate::backfill_util::test_record_worker_start(&engine.data_root, "coordinate_retry");
    let service = engine.candle_ingestion.coordinate_retries.clone();
    if service.worker.swap(true, Ordering::SeqCst) {
        return;
    }
    tokio::spawn(async move {
        while let Ok(_retry) = gate::enter_named_writer(&engine.data_root, "coordinate_retry") {
            let command = match service.next() {
                Ok(value) => value,
                Err(error) => {
                    tracing::error!("coordinate retry journal dispatch failed: {error:#}");
                    break;
                }
            };
            let Some(command) = command else {
                break;
            };
            let descriptor_result = if command.native_intent_recovered {
                crate::ingestion_coordinates::resolve_recovered_native_retry(
                    &engine.data_root,
                    &command.owner,
                    &command.origin_campaign_id,
                    &command.native_key,
                )
            } else {
                crate::ingestion_coordinates::resolve_current_retry(
                    &engine.data_root,
                    &command.owner,
                    &command.origin_campaign_id,
                    &command.coordinate_id,
                    &command.coordinate_revision,
                )
            };
            let descriptor = match descriptor_result {
                Ok(value) => value,
                Err(_) => {
                    let _ = service.settle(
                        &command.retry_id,
                        NativeRetryOutcome {
                            state: "superseded".into(),
                            reason: Some("coordinate_changed".into()),
                            not_before: None,
                            attempts_ls: command.attempts_ls,
                            attempts_kis: command.attempts_kis,
                            native_outcome_ref: None,
                        },
                    );
                    continue;
                }
            };
            let outcome = if command.owner == "kr_incremental" {
                crate::candle_store::manual_retry_one(
                    engine.clone(),
                    &descriptor,
                    &command.retry_id,
                )
                .await
            } else {
                crate::us_candle_store::manual_retry_one_at(
                    engine.clone(),
                    &descriptor,
                    &command.retry_id,
                    service.dispatch_now(),
                )
                .await
            };
            if outcome.as_ref().err().is_some_and(|error| error.is::<gate::ShuttingDown>()) {
                // Keep the dispatched intent for the existing startup recovery.
                break;
            }
            let outcome = outcome.unwrap_or_else(|error| NativeRetryOutcome {
                state: "rejected".into(),
                reason: Some(native_retry_error_reason(&error.to_string()).into()),
                not_before: None,
                attempts_ls: descriptor.attempts_ls,
                attempts_kis: descriptor.attempts_kis,
                native_outcome_ref: None,
            });
            if let Err(error) = service.settle(&command.retry_id, outcome) {
                tracing::error!("coordinate retry result persistence failed: {error:#}");
                break;
            }
        }
        service.worker.store(false, Ordering::SeqCst);
        #[cfg(test)]
        service.worker_done.notify_waiters();
        if let Some(delay) = service.next_wake() {
            let engine = engine.clone();
            tokio::spawn(async move {
                tokio::select! {
                    _ = gate::wait_for_shutdown(&engine.data_root) => {},
                    _ = tokio::time::sleep(delay.min(Duration::from_secs(60))) => spawn_dispatcher(engine),
                }
            });
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    fn temp(name: &str) -> crate::test_temp::TestTempDir {
        crate::test_temp::TestTempDir::new(&format!("n7s9-lrh-retry-{name}"))
    }
    #[test]
    fn n7s9_lrh_retry_journal_rejects_caps_and_recovers_running_unknown() {
        let root = temp("recover");
        let _ = std::fs::remove_dir_all(&root);
        let path = root.join("candle-ingestion/coordinate-retries.json");
        let command = RetryCommand {
            retry_id: "retry-1-a".into(),
            operator_request_id: "op-1".into(),
            principal_digest: "a".repeat(64),
            idempotency_digest: "b".repeat(64),
            payload_digest: "c".repeat(64),
            operation_digest: "f".repeat(64),
            owner: "kr_incremental".into(),
            origin_campaign_id: "c".into(),
            coordinate_id: format!("coord1:{}", "d".repeat(64)),
            coordinate_revision: format!("rev1:{}", "e".repeat(64)),
            native_key: "n".into(),
            original_attempts_ls: 1,
            original_attempts_kis: 0,
            attempts_ls: 1,
            attempts_kis: 0,
            not_before: None,
            created_at: now(),
            updated_at: now(),
            state: RetryState::Running,
            reason: None,
            request_binding: json!({"state":"none","request_ids":[],"reason":"native_campaign_has_no_ectl_request"}),
            native_outcome_ref: None,
            native_intent_recovered: false,
        };
        let journal = RetryJournal {
            schema_version: 1,
            sequence: 1,
            commands: vec![command],
        };
        persist(&path, &journal).unwrap();
        let service = RetryService::open(root.to_str().unwrap()).unwrap();
        let body = service.get("retry-1-a").unwrap();
        assert_eq!(body["state"], "outcome_unknown");
        assert_eq!(body["reason"], "native_attempt_outcome_unknown");
        let _ = std::fs::remove_dir_all(root);
    }
    #[test]
    fn n7s9_lrh_retry_payload_digest_is_typed() {
        let mut request = InternalRetryRequest {
            schema_version: 1,
            owner: "kr_incremental".into(),
            origin_campaign_id: "campaign".into(),
            coordinate_id: format!("coord1:{}", "a".repeat(64)),
            coordinate_revision: format!("rev1:{}", "b".repeat(64)),
            snapshot_id: "snapshot".into(),
            operator_request_id: "op".into(),
            principal_digest: "c".repeat(64),
            idempotency_digest: "d".repeat(64),
            payload_digest: String::new(),
            operation_digest: "e".repeat(64),
        };
        let first = request_payload_digest(&request);
        request.snapshot_id.push('2');
        assert_ne!(first, request_payload_digest(&request));
    }

    #[test]
    fn n7s9_stage2_persist_failures_never_publish_or_replay_unwritten_command() {
        for stage in ["create", "write", "file_fsync", "rename", "parent_fsync"] {
            let root = temp(stage);
            let _ = std::fs::remove_dir_all(&root);
            let service = RetryService::open(root.to_str().unwrap()).unwrap();
            service.set_test_persist_failure(Some(stage));
            let descriptor = RetryDescriptor {
                owner: "kr_incremental".into(),
                campaign: "campaign".into(),
                coordinate_id: format!("coord1:{}", "a".repeat(64)),
                revision: format!("rev1:{}", "b".repeat(64)),
                native_key: "campaign:equity:kr:krx:005930:D:2026-09-21".into(),
                target_date: "2026-09-21".into(),
                venue: "krx".into(),
                symbol: "005930".into(),
                timeframe: "D".into(),
                bucket_id: "2026-09-21".into(),
                listing_exchange: None,
                attempts_ls: 0,
                attempts_kis: 0,
                not_before: None,
                execution_state: "ls_retry_wait".into(),
                coverage_state: "missing_retryable".into(),
                error_class: "provider_transient".into(),
                request_binding: json!({"state":"none","request_ids":[],"reason":null}),
            };
            let mut request = InternalRetryRequest {
                schema_version: 1,
                owner: descriptor.owner.clone(),
                origin_campaign_id: descriptor.campaign.clone(),
                coordinate_id: descriptor.coordinate_id.clone(),
                coordinate_revision: descriptor.revision.clone(),
                snapshot_id: "snapshot".into(),
                operator_request_id: "op".into(),
                principal_digest: "c".repeat(64),
                idempotency_digest: "d".repeat(64),
                payload_digest: String::new(),
                operation_digest: "e".repeat(64),
            };
            request.payload_digest = request_payload_digest(&request);
            assert_eq!(
                service
                    .admit(
                        &request,
                        descriptor.clone(),
                        RetryPreflight::immediate(None),
                    )
                    .unwrap_err()
                    .to_string(),
                "storage_unavailable",
                "{stage}"
            );
            let (status, Json(body)) = mapped_error("storage_unavailable");
            assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{stage}");
            assert_eq!(body["error"]["code"], "storage_unavailable", "{stage}");
            assert!(
                !body.to_string().contains(root.to_str().unwrap()),
                "{stage}"
            );
            assert!(service.replay(&request).unwrap().is_none(), "{stage}");
            assert!(service.next().unwrap().is_none(), "{stage}");
            assert!(
                service.get_operation(&request.operation_digest).is_none(),
                "{stage}"
            );
            let mut different = request.clone();
            different.idempotency_digest = digest(format!("different-{stage}").as_bytes());
            different.operation_digest = digest(format!("operation-{stage}").as_bytes());
            assert_eq!(
                service
                    .admit(
                        &different,
                        descriptor.clone(),
                        RetryPreflight::immediate(None),
                    )
                    .unwrap_err()
                    .to_string(),
                "storage_unavailable",
                "{stage}"
            );
            drop(service);
            let reopened = RetryService::open(root.to_str().unwrap()).unwrap();
            assert!(
                reopened.get_operation(&request.operation_digest).is_none(),
                "{stage}"
            );
            assert!(
                reopened
                    .get_operation(&different.operation_digest)
                    .is_none(),
                "{stage}"
            );
            reopened.set_test_persist_failure(None);
            let (committed, deduplicated) = reopened
                .admit(&request, descriptor, RetryPreflight::immediate(None))
                .unwrap();
            assert!(!deduplicated, "{stage}");
            assert_eq!(committed["state"], "queued", "{stage}");
            let _ = std::fs::remove_dir_all(root);
        }
    }

    #[test]
    fn n7s9_stage2_restart_recovers_native_intent_and_scheduler_order() {
        let root = temp("native-intent");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("candle-store")).unwrap();
        let future = (Utc::now() + ChronoDuration::hours(1)).to_rfc3339();
        let native_active = "campaign:equity:kr:krx:005930:D:2026-09-21";
        let native_before = "campaign:equity:kr:krx:000660:D:2026-09-21";
        let mut checkpoint =
            serde_json::to_value(crate::candle_store::UpdateProgress::default()).unwrap();
        checkpoint["coordinates"] = json!({(native_active):{
            "manual_retry_id":"retry-active","campaign_id":"campaign","asset":"equity_kr","market":"kr","venue":"krx","symbol":"005930","timeframe":"D","bucket_id":"2026-09-21","execution_state":"ls_inflight","coverage_state":"missing_retryable","ls_attempts":2,"kis_attempts":0,"next_retry_at":future
        }});
        std::fs::write(
            root.join("candle-store/_update.json"),
            serde_json::to_vec(&checkpoint).unwrap(),
        )
        .unwrap();
        let command = |retry_id: &str, native_key: &str| RetryCommand {
            retry_id: retry_id.into(),
            operator_request_id: format!("op-{retry_id}"),
            principal_digest: "a".repeat(64),
            idempotency_digest: digest(retry_id.as_bytes()),
            payload_digest: "c".repeat(64),
            operation_digest: digest(format!("operation-{retry_id}").as_bytes()),
            owner: "kr_incremental".into(),
            origin_campaign_id: "campaign".into(),
            coordinate_id: format!("coord1:{}", digest(native_key.as_bytes())),
            coordinate_revision: format!("rev1:{}", "e".repeat(64)),
            native_key: native_key.into(),
            original_attempts_ls: 1,
            original_attempts_kis: 0,
            attempts_ls: 1,
            attempts_kis: 0,
            not_before: None,
            created_at: now(),
            updated_at: now(),
            state: RetryState::Running,
            reason: None,
            request_binding: json!({"state":"none","request_ids":[],"reason":null}),
            native_outcome_ref: None,
            native_intent_recovered: false,
        };
        let path = root.join("candle-ingestion/coordinate-retries.json");
        persist(
            &path,
            &RetryJournal {
                schema_version: 1,
                sequence: 2,
                commands: vec![
                    command("retry-active", native_active),
                    command("retry-before", native_before),
                ],
            },
        )
        .unwrap();
        let service = RetryService::open(root.to_str().unwrap()).unwrap();
        let active = service.get("retry-active").unwrap();
        assert_eq!(active["state"], "waiting");
        assert_eq!(active["attempts"]["ls"], 2);
        assert_eq!(active["reason"], "native_attempt_consumed_recovered");
        let before = service.get("retry-before").unwrap();
        assert_eq!(before["state"], "queued");
        assert_eq!(before["reason"], "native_intent_not_recorded");
        let before_dispatch = service.next().unwrap().unwrap();
        assert_eq!(before_dispatch.retry_id, "retry-before");
        service
            .settle(
                "retry-before",
                NativeRetryOutcome {
                    state: "superseded".into(),
                    reason: Some("coordinate_changed".into()),
                    not_before: None,
                    attempts_ls: 1,
                    attempts_kis: 0,
                    native_outcome_ref: None,
                },
            )
            .unwrap();
        service.set_test_now(
            DateTime::parse_from_rfc3339(&future)
                .unwrap()
                .with_timezone(&Utc)
                + ChronoDuration::seconds(1),
        );
        let resumed = service.next().unwrap().unwrap();
        assert_eq!(resumed.retry_id, "retry-active");
        assert!(
            resumed.native_intent_recovered,
            "recovered waiting dispatch must resolve by native state"
        );
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn n7s9_lrh_waiting_settle_stays_active_and_resumes_by_native_state() {
        let root = temp("waiting-active");
        let _ = std::fs::remove_dir_all(&root);
        let service = RetryService::open(root.to_str().unwrap()).unwrap();
        let command = RetryCommand {
            retry_id: "retry-waiting".into(),
            operator_request_id: "op".into(),
            principal_digest: "a".repeat(64),
            idempotency_digest: "b".repeat(64),
            payload_digest: "c".repeat(64),
            operation_digest: "d".repeat(64),
            owner: "kr_incremental".into(),
            origin_campaign_id: "campaign".into(),
            coordinate_id: format!("coord1:{}", "e".repeat(64)),
            coordinate_revision: format!("rev1:{}", "f".repeat(64)),
            native_key: "native".into(),
            original_attempts_ls: 1,
            original_attempts_kis: 0,
            attempts_ls: 1,
            attempts_kis: 0,
            not_before: None,
            created_at: now(),
            updated_at: now(),
            state: RetryState::Running,
            reason: None,
            request_binding: json!({"state":"none","request_ids":[],"reason":null}),
            native_outcome_ref: None,
            native_intent_recovered: false,
        };
        {
            let mut journal = service.journal.lock().unwrap();
            journal.commands.push(command);
        }
        service
            .settle(
                "retry-waiting",
                NativeRetryOutcome {
                    state: "waiting".into(),
                    reason: Some("safety_window_unavailable".into()),
                    not_before: None,
                    attempts_ls: 2,
                    attempts_kis: 0,
                    native_outcome_ref: None,
                },
            )
            .unwrap();
        let body = service.get("retry-waiting").unwrap();
        assert_eq!(body["state"], "waiting");
        let resumed = service.next().unwrap().unwrap();
        assert!(resumed.native_intent_recovered);
        assert_eq!(resumed.attempts_ls, 2);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn n7s9_lrh_retry_n14_d_isolated_terminal_is_durably_queued() {
        let root = temp("isolated-terminal");
        let _ = std::fs::remove_dir_all(&root);
        let descriptor = RetryDescriptor {
            owner: "us_incremental".into(),
            campaign: "campaign".into(),
            coordinate_id: format!("coord1:{}", "a".repeat(64)),
            revision: format!("rev1:{}", "b".repeat(64)),
            native_key: "us:regular:RECOVER:Y:2026".into(),
            target_date: "2026-09-04".into(),
            venue: "regular".into(),
            symbol: "RECOVER".into(),
            timeframe: "Y".into(),
            bucket_id: "2026".into(),
            listing_exchange: Some("NAS".into()),
            attempts_ls: 2,
            attempts_kis: 0,
            not_before: Some("2020-01-01T00:00:00Z".into()),
            execution_state: "settled".into(),
            coverage_state: "fallback_unsupported".into(),
            error_class: "provider_deterministic".into(),
            request_binding: json!({"state":"none","request_ids":[],"reason":"native_campaign_has_no_ectl_request"}),
        };
        eligibility(&descriptor).expect("isolated confirmed-period terminal must be retryable");
        let mut missing_terminal = descriptor.clone();
        missing_terminal.coverage_state = "missing_terminal".into();
        eligibility(&missing_terminal)
            .expect("attempt-exhausted confirmed period must enter the bounded retry path");

        let mut daily = descriptor.clone();
        daily.coverage_state = "missing_retryable".into();
        daily.error_class = "credential_unavailable".into();
        eligibility(&daily).expect("credential outage remains eligible for a bounded retry");
        daily.error_class = "request_invalid".into();
        assert_eq!(
            eligibility(&daily).unwrap_err().to_string(),
            "non_retryable"
        );
        daily = descriptor.clone();
        daily.timeframe = "D".into();
        eligibility(&daily).expect("legacy daily terminal coverage can be retried with LS");
        daily.coverage_state = "missing_terminal".into();
        eligibility(&daily).expect("daily terminal coverage can be retried with LS");
        daily.coverage_state = "missing_retryable".into();
        daily.execution_state = "kis_queued".into();
        daily.error_class = "provider_transient".into();
        assert_eq!(eligibility(&daily).unwrap_err().to_string(), "non_retryable");
        let mut domestic = descriptor.clone();
        domestic.owner = "kr_incremental".into();
        assert_eq!(
            eligibility(&domestic).unwrap_err().to_string(),
            "non_retryable"
        );
        let mut non_terminal = descriptor.clone();
        non_terminal.execution_state = "ls_retry_wait".into();
        assert_eq!(
            eligibility(&non_terminal).unwrap_err().to_string(),
            "non_retryable"
        );

        let mut request = InternalRetryRequest {
            schema_version: 1,
            owner: descriptor.owner.clone(),
            origin_campaign_id: descriptor.campaign.clone(),
            coordinate_id: descriptor.coordinate_id.clone(),
            coordinate_revision: descriptor.revision.clone(),
            snapshot_id: "snapshot".into(),
            operator_request_id: "operator-request".into(),
            principal_digest: "c".repeat(64),
            idempotency_digest: "d".repeat(64),
            payload_digest: String::new(),
            operation_digest: "e".repeat(64),
        };
        request.payload_digest = request_payload_digest(&request);
        let service = RetryService::open(root.to_str().unwrap()).unwrap();
        let (body, deduplicated) = service
            .admit(&request, descriptor, RetryPreflight::immediate(None))
            .unwrap();
        assert!(!deduplicated);
        assert_eq!(body["state"], "queued");
        let reopened = RetryService::open(root.to_str().unwrap()).unwrap();
        assert_eq!(
            reopened.get(body["retry_id"].as_str().unwrap()).unwrap()["state"],
            "queued"
        );
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn n14_d_manual_confirmed_period_journal_records_next_window_state() {
        let root = temp("next-window-state");
        let _ = std::fs::remove_dir_all(&root);
        let descriptor = RetryDescriptor {
            owner: "us_incremental".into(),
            campaign: "campaign".into(),
            coordinate_id: format!("coord1:{}", "1".repeat(64)),
            revision: format!("rev1:{}", "2".repeat(64)),
            native_key: "us:regular:RECOVER:W:2026-W36".into(),
            target_date: "2026-09-04".into(),
            venue: "regular".into(),
            symbol: "RECOVER".into(),
            timeframe: "W".into(),
            bucket_id: "2026-W36".into(),
            listing_exchange: Some("NAS".into()),
            attempts_ls: 2,
            attempts_kis: 1,
            not_before: Some("2026-09-11T00:10:00Z".into()),
            execution_state: "settled".into(),
            coverage_state: "missing_terminal".into(),
            error_class: "provider_deterministic".into(),
            request_binding: json!({"state":"none","request_ids":[],"reason":"native_campaign_has_no_ectl_request"}),
        };
        let mut request = InternalRetryRequest {
            schema_version: 1,
            owner: descriptor.owner.clone(),
            origin_campaign_id: descriptor.campaign.clone(),
            coordinate_id: descriptor.coordinate_id.clone(),
            coordinate_revision: descriptor.revision.clone(),
            snapshot_id: "snapshot".into(),
            operator_request_id: "operator-request".into(),
            principal_digest: "3".repeat(64),
            idempotency_digest: "4".repeat(64),
            payload_digest: String::new(),
            operation_digest: "5".repeat(64),
        };
        request.payload_digest = request_payload_digest(&request);
        let service = RetryService::open(root.to_str().unwrap()).unwrap();
        let (body, deduplicated) = service
            .admit(
                &request,
                descriptor,
                RetryPreflight {
                    not_before: Some("2026-09-11T00:10:00Z".into()),
                    queued_for_next_window: true,
                },
            )
            .unwrap();
        assert!(!deduplicated);
        assert_eq!(body["state"], "queued_for_next_window");
        assert_eq!(body["reason"], "queued_for_next_window");
        assert_eq!(body["not_before"], "2026-09-11T00:10:00Z");
        let reopened = RetryService::open(root.to_str().unwrap()).unwrap();
        assert_eq!(
            reopened.get(body["retry_id"].as_str().unwrap()).unwrap()["state"],
            "queued_for_next_window"
        );
        assert!(reopened.next_wake().is_some());
        let _ = std::fs::remove_dir_all(root);
    }

    #[tokio::test]
    async fn n7s9_replay_precedes_stale_checkpoint_revision_revalidation() {
        let root = temp("replay-stale-revision");
        let _ = std::fs::remove_dir_all(&root);
        let data_root = root.to_str().unwrap();
        let _owner = crate::series_ledger_store::test_owner(data_root);
        crate::collection_targets::test_admit(data_root, &["005930"], &[]);
        let target = "2026-09-21";
        let campaign = "replay-stale-campaign";
        let native_key = format!("{campaign}:equity:kr:krx:005930:D:{target}");
        let manifest = serde_json::to_vec(&json!([
            {"venue":"krx","code":"005930","period":"D","key":"krx:005930:D"}
        ]))
        .unwrap();
        let reference = crate::calendar_contract::hash(&manifest);
        std::fs::create_dir_all(root.join("candle-store/update-campaigns")).unwrap();
        std::fs::write(
            root.join("candle-store/update-campaigns")
                .join(format!("{reference}.json")),
            &manifest,
        )
        .unwrap();
        let reported = json!({
            "campaign_id":campaign,"asset":"equity","market":"kr","venue":"krx",
            "symbol":"005930","timeframe":"D","bucket_id":target,
            "execution_state":"ls_retry_wait","coverage_state":"missing_retryable",
            "ls_attempts":0,"kis_attempts":0,"source":"","last_seen_at":"2026-09-21T00:00:00Z",
            "next_retry_at":null,"last_error_class":"provider_transient","last_error":"fixture",
            "proof_ids":[],"resolved_at":null,"was_isolated":false
        });
        let checkpoint = json!({
            "campaign_id":campaign,"target_date":target,"updated_at":"2026-09-21T00:00:00Z",
            "frozen_work_ref":reference,
            "denominator":{"coordinates_count":1,"coordinates_hash":reference},
            "coordinates":{native_key.clone():reported.clone()},
            "inflight":null
        });
        let checkpoint_path = root.join("candle-store/_update.json");
        std::fs::write(&checkpoint_path, serde_json::to_vec(&checkpoint).unwrap()).unwrap();
        let ingestion =
            Arc::new(crate::candle_ingestion::CandleIngestionService::open(data_root).unwrap());
        let service = ingestion.coordinate_retries.clone();
        let descriptor =
            crate::ingestion_coordinates::test_current_retry_descriptors(data_root, "kr_incremental")
                .unwrap()
                .into_iter()
                .next()
                .unwrap();
        let mut request = InternalRetryRequest {
            schema_version: 1,
            owner: "kr_incremental".into(),
            origin_campaign_id: campaign.into(),
            coordinate_id: descriptor.coordinate_id.clone(),
            coordinate_revision: descriptor.revision.clone(),
            snapshot_id: "replay-stale-snapshot".into(),
            operator_request_id: "op-replay-stale".into(),
            principal_digest: "a".repeat(64),
            idempotency_digest: "b".repeat(64),
            payload_digest: String::new(),
            operation_digest: "c".repeat(64),
        };
        request.payload_digest = request_payload_digest(&request);
        let (admitted, deduplicated) = service
            .admit(&request, descriptor.clone(), RetryPreflight::immediate(None))
            .unwrap();
        assert!(!deduplicated);
        let retry_id = admitted["retry_id"].as_str().unwrap().to_string();
        // The dispatcher's settle advances the native attempt counter, so the
        // live checkpoint no longer reports the revision admitted above.
        let mut advanced = checkpoint.clone();
        advanced["coordinates"][&native_key]["ls_attempts"] = json!(1);
        std::fs::write(&checkpoint_path, serde_json::to_vec(&advanced).unwrap()).unwrap();
        assert!(crate::ingestion_coordinates::resolve_current_retry(
            data_root,
            "kr_incremental",
            campaign,
            &descriptor.coordinate_id,
            &descriptor.revision,
        )
        .is_err());
        ingestion
            .expected_coordinates
            .insert_retry_fixture("replay-stale-snapshot", descriptor.clone());
        let engine = Arc::new(EngineState {
            candles: crate::candle::CandleStore::new(),
            historical_candles: crate::historical_reader::HistoricalCandleCache::new(),
            http: reqwest::Client::new(),
            ls_auth: None,
            candle_ingestion: ingestion,
            data_root: data_root.into(),
            gateway_internal_url: "http://127.0.0.1:1".into(),
            backtest_jobs: crate::backtester::JobStore::new(),
        });
        let (status, Json(body)) = post_handler(State(engine), Json(request)).await.unwrap();
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["retry_id"], retry_id);
        assert_eq!(body["deduplicated"], true);
        let _ = std::fs::remove_dir_all(root);
    }

    #[tokio::test]
    async fn n7s9_2f_immediate_retry_preserves_failure_and_restart_dispatch() {
        let _update_gate = crate::test_update_gate::us().await;
        let root = temp("go-rust-next-window");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("candle-store/update-campaigns")).unwrap();
        let data_root = root.to_str().unwrap();
        let _ledger_owner = crate::series_ledger_store::test_owner(data_root);
        // C3: 좌표 재시도는 수집 대상 종목만 받는다.
        crate::collection_targets::test_admit(data_root, &[], &["N14DY"]);
        // This native-executor fixture asserts the legacy `{symbol}.csv`
        // coordinate; the anchor keeps `LegacyV0` (D511 initializes only empty).
        let anchor = root.join("candle-store/us/D/SEED.csv");
        std::fs::create_dir_all(anchor.parent().unwrap()).unwrap();
        std::fs::write(&anchor, "1786060800,1,2,0.5,1.5,10\n").unwrap();
        let now = DateTime::parse_from_rfc3339("2026-09-05T00:09:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let target = "2025-12-31".to_string();
        let mut days = Vec::new();
        let mut day = chrono::NaiveDate::from_ymd_opt(2025, 1, 1).unwrap();
        while day < chrono::NaiveDate::from_ymd_opt(2026, 1, 1).unwrap() {
            use chrono::Datelike;
            days.push(json!({"market":"us","venue":"regular","date":day.format("%Y%m%d").to_string(),"basis":"","state":if matches!(day.weekday(),chrono::Weekday::Sat|chrono::Weekday::Sun){"confirmed_closed"}else{"confirmed_open"},"source":"fixture","proof":{"proof_id":format!("cal0i:{}",day),"kind":"fixture","provider_record_refs":[],"raw_response_refs":[],"request_hashes":[],"response_hashes":[],"end_proofs":[],"source_refs":[],"source_row_hashes":[]}}));
            day = day.succ_opt().unwrap();
        }
        std::fs::create_dir_all(root.join("shared/market-calendar")).unwrap();
        std::fs::write(root.join("shared/market-calendar/market-ledger.json"), serde_json::to_vec(&json!({"schema_version":2,"writer_revision":"fixture","generated_at":"","entries":days})).unwrap()).unwrap();
        let bucket_id = crate::weekend_period_queue::logical_bucket_id("Y", &target);
        let leg = json!({
            "symbol":{"symbol":"N14DY","exchcd":"82","exchange":"NAS","active":false,"source":["fixture"]},
            "period":"Y","tier":"BoundaryCold","daily_back_days":33,
            "target_date":target,"bucket_id":bucket_id,"completion":{"calendar_start":"2025-01-01","start":"2025-01-01","end":"2025-12-31","allowed":["2025"],"missing":["2025"]}
        });
        let plan = json!({
            "hot": [], "retry": [], "cold": [], "boundary_cold": [],
            "cold_total": 0, "rotation_days": 1
        });
        let (manifest, coordinates_hash) =
            crate::us_candle_store::test_update_manifest(plan, json!([leg.clone()]));
        let manifest_ref = crate::calendar_contract::hash(manifest.as_bytes());
        std::fs::write(
            root.join("candle-store/update-campaigns")
                .join(format!("{manifest_ref}.json")),
            manifest,
        )
        .unwrap();
        let campaign = "n14-d-go-rust-campaign";
        let native_key = format!("us:regular:N14DY:Y:{bucket_id}");
        let denominator = json!({
            "frozen_at":now.to_rfc3339(),"universe_hash":"a".repeat(64),"roster_hashes":{},
            "listing_validity_hash":"b".repeat(64),"coordinates_hash":coordinates_hash,"coordinates_count":1
        });
        let coordinate_state = json!({
            "campaign_id":campaign,"asset":"equity","market":"us","venue":"regular",
            "symbol":"N14DY","timeframe":"Y","bucket_id":bucket_id,
            "execution_state":"settled","coverage_state":"missing_terminal",
            "ls_attempts":2,"kis_attempts":1,"source":"","first_seen_at":now.to_rfc3339(),
            "last_seen_at":now.to_rfc3339(),"next_retry_at":(now+ChronoDuration::days(7)).to_rfc3339(),
            "last_error_class":"provider_deterministic","last_error":"fixture","proof_ids":[],
            "resolved_at":null,"was_isolated":true
        });
        let mut checkpoint =
            serde_json::to_value(crate::us_candle_store::UsUpdateState::default()).unwrap();
        checkpoint["campaign_id"] = json!(campaign);
        checkpoint["target_date"] = json!("2026-09-04");
        checkpoint["period_only"] = json!(true);
        checkpoint["frozen_work_ref"] = json!(manifest_ref);
        checkpoint["denominator"] = denominator.clone();
        checkpoint["legs_total"] = json!(1);
        checkpoint["unresolved_count"] = json!(1);
        let mut isolated = serde_json::Map::new();
        isolated.insert(
            native_key.clone(),
            json!({
                "leg":leg,"state":coordinate_state,"due":null,"denominator":denominator
            }),
        );
        checkpoint["isolated"] = Value::Object(isolated);
        checkpoint["inflight"] = Value::Null;
        std::fs::write(
            root.join("candle-store/_us_period_update.json"),
            serde_json::to_vec(&checkpoint).unwrap(),
        )
        .unwrap();

        let members = crate::ingestion_coordinates::test_current_retry_descriptors(
            data_root,
            "us_period_incremental",
        )
        .unwrap();
        let descriptor = members.into_iter().next().unwrap();

        let initial = crate::weekend_period_queue::admit_confirmed_period_at(
            data_root,
            "us",
            "NAS",
            "N14DY",
            "Y",
            &bucket_id,
            &target,
            None,
            "America/New_York:fixture",
            "fixture",
            "",
            "fixture",
            crate::weekend_period_queue::WeekendTransportCapability {
                signed_start_end_window: true,
            },
            now.timestamp(),
        );
        let _ = initial;
        crate::weekend_period_queue::isolate_confirmed_period_if_present(
            data_root,
            crate::weekend_period_queue::ConfirmedPeriodTransition {
                market: "us",
                venue: "NAS",
                symbol: "N14DY",
                period: "Y",
                bucket_id: &bucket_id,
                occurred_at: now.timestamp(),
                reason: "provider_attempts_exhausted",
            },
        )
        .unwrap();

        let candle_ingestion =
            Arc::new(crate::candle_ingestion::CandleIngestionService::open(data_root).unwrap());
        let snapshot = "n14-d-go-rust-snapshot";
        candle_ingestion
            .expected_coordinates
            .insert_retry_fixture(snapshot, descriptor.clone());
        let provider_calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let provider_succeeds = Arc::new(AtomicBool::new(false));
        let execute_calls = provider_calls.clone();
        let execute_succeeds = provider_succeeds.clone();
        let execute_target = target.replace('-', "");
        let provider_app = axum::Router::new()
            .route(
                "/v2/capabilities",
                axum::routing::get(|| async { Json(json!({"signed_execution_window":"v1"})) }),
            )
            .route(
                "/v2/execute",
                axum::routing::post(move |Json(request): Json<Value>| {
                    let execute_calls = execute_calls.clone();
                    let execute_succeeds = execute_succeeds.clone();
                    let execute_target = execute_target.clone();
                    async move {
                        execute_calls.fetch_add(1, Ordering::SeqCst);
                        if !execute_succeeds.load(Ordering::SeqCst) {
                            return (
                                StatusCode::SERVICE_UNAVAILABLE,
                                Json(json!({"error":"fixture_503"})),
                            );
                        }
                        (
                            StatusCode::OK,
                            Json(json!({
                                "request_id":request["request_id"], "tr":"g3204", "status":200,
                                "headers":{"tr_cont":"N","tr_cont_key":""},
                                "payload":{
                                    "rsp_cd":"00000", "rsp_msg":"success",
                                    "g3204OutBlock":{"cts_date":"","cts_info":""},
                                    "g3204OutBlock1":[{
                                        "date":execute_target,"open":"100","high":"110","low":"90",
                                        "close":"105","volume":"1234","amount":"129570"
                                    }]
                                },
                                "sent_at":"2026-09-05T00:10:01Z", "attempts":1,
                                "result":"success", "outcome_unknown":false, "retryable":false,
                                "error":null
                            })),
                        )
                    }
                }),
            );
        let provider_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let provider_address = provider_listener.local_addr().unwrap();
        let provider_server = tokio::spawn(async move {
            axum::serve(provider_listener, provider_app).await.unwrap();
        });
        let engine = Arc::new(EngineState {
            candles: crate::candle::CandleStore::new(),
            historical_candles: crate::historical_reader::HistoricalCandleCache::new(),

            http: reqwest::Client::new(),

            ls_auth: Some(crate::ls_rest::LsAuth::test_fixture_at(&format!(
                "http://{provider_address}"
            ))),
            candle_ingestion,
            data_root: data_root.into(),
            gateway_internal_url: "http://127.0.0.1:1".into(),

            backtest_jobs: crate::backtester::JobStore::new(),

        });
        engine.candle_ingestion.coordinate_retries.set_test_now(now);
        let app = axum::Router::new()
            .route(
                "/internal/candles/ingestion/coordinate-retries",
                axum::routing::post(post_handler),
            )
            .route(
                "/internal/candles/ingestion/coordinate-retries/:retry_id",
                axum::routing::get(get_handler),
            )
            .with_state(engine.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        let gateway = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../api-gateway-go");
        let output = tokio::process::Command::new("go")
            .args([
                "test",
                "./handlers",
                "-run",
                "^TestN14DProtectedPostToRustFixture$",
                "-count=1",
                "-v",
            ])
            .current_dir(gateway)
            .env("GOTOOLCHAIN", "local")
            .env("MTD_N14D_RUST_FIXTURE_URL", format!("http://{address}"))
            .env("MTD_N14D_OWNER", "us_period_incremental")
            .env("MTD_N14D_CAMPAIGN", campaign)
            .env("MTD_N14D_COORDINATE", &descriptor.coordinate_id)
            .env("MTD_N14D_REVISION", &descriptor.revision)
            .env("MTD_N14D_SNAPSHOT", snapshot)
            .output()
            .await
            .unwrap();
        assert!(
            output.status.success(),
            "Go protected POST failed\nstdout:\n{}\nstderr:\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );

        engine
            .candle_ingestion
            .coordinate_retries
            .wait_worker_idle()
            .await;

        let first_window=now;
        assert_eq!(
            provider_calls.load(Ordering::SeqCst),
            1,
            "503 must consume exactly one physical send; journal={:?}",
            engine
                .candle_ingestion
                .coordinate_retries
                .journal
                .lock()
                .unwrap()
                .commands
        );
        assert!(
            crate::weekend_period_queue::WeekendPeriodQueue::open(data_root)
                .unwrap()
                .snapshot()
                .is_empty()
        );
        let failed_checkpoint: Value = serde_json::from_slice(
            &std::fs::read(root.join("candle-store/_us_period_update.json")).unwrap(),
        )
        .unwrap();
        let failed_state = &failed_checkpoint["isolated"][&native_key]["state"];
        assert!(failed_state["manual_retry_id"].is_null());
        assert_eq!(
            failed_state["last_manual_retry_id"],
            engine
                .candle_ingestion
                .coordinate_retries
                .journal
                .lock()
                .unwrap()
                .commands[0]
                .retry_id
        );

        let request_b_at = first_window + ChronoDuration::hours(6);
        engine
            .candle_ingestion
            .coordinate_retries
            .set_test_now(request_b_at);
        let descriptor_b = crate::ingestion_coordinates::test_current_retry_descriptors(
            data_root,
            "us_period_incremental",
        )
        .unwrap()
        .into_iter()
        .next()
        .unwrap();
        let snapshot_b = "n14-d-go-rust-snapshot-b";
        engine
            .candle_ingestion
            .expected_coordinates
            .insert_retry_fixture(snapshot_b, descriptor_b.clone());
        engine.candle_ingestion.coordinate_retries.worker.store(true,Ordering::SeqCst);
        let output_b = tokio::process::Command::new("go")
            .args([
                "test",
                "./handlers",
                "-run",
                "^TestN14DProtectedPostToRustFixture$",
                "-count=1",
                "-v",
            ])
            .current_dir(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../api-gateway-go"))
            .env("GOTOOLCHAIN", "local")
            .env("MTD_N14D_RUST_FIXTURE_URL", format!("http://{address}"))
            .env("MTD_N14D_OWNER", "us_period_incremental")
            .env("MTD_N14D_CAMPAIGN", campaign)
            .env("MTD_N14D_COORDINATE", &descriptor_b.coordinate_id)
            .env("MTD_N14D_REVISION", &descriptor_b.revision)
            .env("MTD_N14D_SNAPSHOT", snapshot_b)
            .env("MTD_N14D_IDEMPOTENCY_SUFFIX", "-b")
            .output()
            .await
            .unwrap();
        assert!(
            output_b.status.success(),
            "new request B failed\nstdout:\n{}\nstderr:\n{}",
            String::from_utf8_lossy(&output_b.stdout),
            String::from_utf8_lossy(&output_b.stderr)
        );
        assert_eq!(
            provider_calls.load(Ordering::SeqCst),
            1,
            "request B registration must not send"
        );
        assert!(engine.candle_ingestion.coordinate_retries.journal.lock().unwrap().commands.last().unwrap().not_before.is_none());
        let next_b=request_b_at;
        let (retry_id_b, revision_b) = {
            let journal = engine
                .candle_ingestion
                .coordinate_retries
                .journal
                .lock()
                .unwrap();
            let command = journal.commands.last().unwrap();
            (
                command.retry_id.clone(),
                command.coordinate_revision.clone(),
            )
        };
        server.abort();
        let _ = server.await;
        drop(engine);
        let restarted_ingestion =
            Arc::new(crate::candle_ingestion::CandleIngestionService::open(data_root).unwrap());
        let restarted_engine = Arc::new(EngineState {
            candles: crate::candle::CandleStore::new(),
            historical_candles: crate::historical_reader::HistoricalCandleCache::new(),

            http: reqwest::Client::new(),

            ls_auth: Some(crate::ls_rest::LsAuth::test_fixture_at(&format!(
                "http://{provider_address}"
            ))),
            candle_ingestion: restarted_ingestion,
            data_root: data_root.into(),
            gateway_internal_url: "http://127.0.0.1:1".into(),

            backtest_jobs: crate::backtester::JobStore::new(),

        });
        let restored = restarted_engine
            .candle_ingestion
            .coordinate_retries
            .get(&retry_id_b)
            .unwrap();
        assert_eq!(restored["state"], "queued");
        assert_eq!(restored["coordinate_revision"], revision_b);

        provider_succeeds.store(true, Ordering::SeqCst);
        restarted_engine
            .candle_ingestion
            .coordinate_retries
            .set_test_now(next_b);
        spawn_dispatcher(restarted_engine.clone());
        restarted_engine
            .candle_ingestion
            .coordinate_retries
            .wait_worker_idle()
            .await;
        assert_eq!(provider_calls.load(Ordering::SeqCst), 2);
        assert!(!root.join("candle-store/_us_update.json").exists());
        assert!(
            crate::weekend_period_queue::WeekendPeriodQueue::open(data_root)
                .unwrap()
                .snapshot()
                .is_empty()
        );
        let csv = root.join("candle-store/us/Y/N14DY.csv");
        assert!(
            !crate::candle_csv::read(&csv).unwrap().is_empty(),
            "native executor did not store CSV"
        );
        let stored = serde_json::from_slice::<Value>(
            &std::fs::read(root.join("candle-store/_us_period_update.json")).unwrap(),
        )
        .unwrap();
        let final_state = &stored["isolated"][&native_key]["state"];
        assert!(final_state["proof_ids"]
            .as_array()
            .is_some_and(|proofs| !proofs.is_empty()));
        assert!(final_state["manual_retry_id"].is_null());
        assert_eq!(
            final_state["last_manual_retry_id"],
            restarted_engine
                .candle_ingestion
                .coordinate_retries
                .journal
                .lock()
                .unwrap()
                .commands
                .iter()
                .find(|command| command.retry_id == retry_id_b)
                .unwrap()
                .retry_id
        );
        provider_server.abort();
        let _ = std::fs::remove_dir_all(root);
    }

    #[tokio::test]
    async fn n14_d_manual_y_retry_http_200_broker_503_is_one_send_and_clears_manual_state() {
        let _update_gate = crate::test_update_gate::us().await;
        let root = temp("n14d-200-503");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("candle-store/update-campaigns")).unwrap();
        let data_root = root.to_str().unwrap();
        let _ledger_owner = crate::series_ledger_store::test_owner(data_root);
        // C3: 좌표 재시도는 수집 대상 종목만 받는다.
        crate::collection_targets::test_admit(data_root, &[], &["N14DY"]);
        // This native-executor fixture asserts the legacy `{symbol}.csv`
        // coordinate; the anchor keeps `LegacyV0` (D511 initializes only empty).
        let anchor = root.join("candle-store/us/D/SEED.csv");
        std::fs::create_dir_all(anchor.parent().unwrap()).unwrap();
        std::fs::write(&anchor, "1786060800,1,2,0.5,1.5,10\n").unwrap();
        let now = DateTime::parse_from_rfc3339("2026-09-05T00:09:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let target = "2025-12-31".to_string();
        let mut days = Vec::new();
        let mut day = chrono::NaiveDate::from_ymd_opt(2025, 1, 1).unwrap();
        while day < chrono::NaiveDate::from_ymd_opt(2026, 1, 1).unwrap() {
            use chrono::Datelike;
            days.push(json!({"market":"us","venue":"regular","date":day.format("%Y%m%d").to_string(),"basis":"","state":if matches!(day.weekday(),chrono::Weekday::Sat|chrono::Weekday::Sun){"confirmed_closed"}else{"confirmed_open"},"source":"fixture","proof":{"proof_id":format!("cal0i:{}",day),"kind":"fixture","provider_record_refs":[],"raw_response_refs":[],"request_hashes":[],"response_hashes":[],"end_proofs":[],"source_refs":[],"source_row_hashes":[]}}));
            day = day.succ_opt().unwrap();
        }
        std::fs::create_dir_all(root.join("shared/market-calendar")).unwrap();
        std::fs::write(root.join("shared/market-calendar/market-ledger.json"), serde_json::to_vec(&json!({"schema_version":2,"writer_revision":"fixture","generated_at":"","entries":days})).unwrap()).unwrap();
        let bucket_id = crate::weekend_period_queue::logical_bucket_id("Y", &target);
        let leg = json!({
            "symbol":{"symbol":"N14DY","exchcd":"82","exchange":"NAS","active":false,"source":["fixture"]},
            "period":"Y","tier":"BoundaryCold","daily_back_days":33,
            "target_date":target,"bucket_id":bucket_id,"completion":{"calendar_start":"2025-01-01","start":"2025-01-01","end":"2025-12-31","allowed":["2025"],"missing":["2025"]}
        });
        let plan = json!({
            "hot": [], "retry": [], "cold": [], "boundary_cold": [],
            "cold_total": 0, "rotation_days": 1
        });
        let (manifest, coordinates_hash) =
            crate::us_candle_store::test_update_manifest(plan, json!([leg.clone()]));
        let manifest_ref = crate::calendar_contract::hash(manifest.as_bytes());
        std::fs::write(
            root.join("candle-store/update-campaigns")
                .join(format!("{manifest_ref}.json")),
            manifest,
        )
        .unwrap();
        let campaign = "n14-d-go-rust-campaign";
        let native_key = format!("us:regular:N14DY:Y:{bucket_id}");
        let denominator = json!({
            "frozen_at":now.to_rfc3339(),"universe_hash":"a".repeat(64),"roster_hashes":{},
            "listing_validity_hash":"b".repeat(64),"coordinates_hash":coordinates_hash,"coordinates_count":1
        });
        let coordinate_state = json!({
            "campaign_id":campaign,"asset":"equity","market":"us","venue":"regular",
            "symbol":"N14DY","timeframe":"Y","bucket_id":bucket_id,
            "execution_state":"settled","coverage_state":"missing_terminal",
            "ls_attempts":2,"kis_attempts":1,"source":"","first_seen_at":now.to_rfc3339(),
            "last_seen_at":now.to_rfc3339(),"next_retry_at":(now+ChronoDuration::days(7)).to_rfc3339(),
            "last_error_class":"provider_deterministic","last_error":"fixture","proof_ids":[],
            "resolved_at":null,"was_isolated":true
        });
        let mut checkpoint =
            serde_json::to_value(crate::us_candle_store::UsUpdateState::default()).unwrap();
        checkpoint["campaign_id"] = json!(campaign);
        checkpoint["target_date"] = json!("2026-09-04");
        checkpoint["period_only"] = json!(true);
        checkpoint["frozen_work_ref"] = json!(manifest_ref);
        checkpoint["denominator"] = denominator.clone();
        checkpoint["legs_total"] = json!(1);
        checkpoint["unresolved_count"] = json!(1);
        let mut isolated = serde_json::Map::new();
        isolated.insert(
            native_key.clone(),
            json!({
                "leg":leg,"state":coordinate_state,"due":null,"denominator":denominator
            }),
        );
        checkpoint["isolated"] = Value::Object(isolated);
        checkpoint["inflight"] = Value::Null;
        std::fs::write(
            root.join("candle-store/_us_period_update.json"),
            serde_json::to_vec(&checkpoint).unwrap(),
        )
        .unwrap();

        let members = crate::ingestion_coordinates::test_current_retry_descriptors(
            data_root,
            "us_period_incremental",
        )
        .unwrap();
        let descriptor = members.into_iter().next().unwrap();

        let initial = crate::weekend_period_queue::admit_confirmed_period_at(
            data_root,
            "us",
            "NAS",
            "N14DY",
            "Y",
            &bucket_id,
            &target,
            None,
            "America/New_York:fixture",
            "fixture",
            "",
            "fixture",
            crate::weekend_period_queue::WeekendTransportCapability {
                signed_start_end_window: true,
            },
            now.timestamp(),
        );
        let _ = initial;
        crate::weekend_period_queue::isolate_confirmed_period_if_present(
            data_root,
            crate::weekend_period_queue::ConfirmedPeriodTransition {
                market: "us",
                venue: "NAS",
                symbol: "N14DY",
                period: "Y",
                bucket_id: &bucket_id,
                occurred_at: now.timestamp(),
                reason: "provider_attempts_exhausted",
            },
        )
        .unwrap();

        let candle_ingestion =
            Arc::new(crate::candle_ingestion::CandleIngestionService::open(data_root).unwrap());
        let snapshot = "n14-d-go-rust-snapshot";
        candle_ingestion
            .expected_coordinates
            .insert_retry_fixture(snapshot, descriptor.clone());
        let provider_calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let seen = Arc::new(std::sync::Mutex::new(Vec::<Value>::new()));
        let execute_calls = provider_calls.clone();
        let execute_seen = seen.clone();
        let provider_app = axum::Router::new()
            .route(
                "/v2/capabilities",
                axum::routing::get(|| async { Json(json!({"signed_execution_window":"v1"})) }),
            )
            .route(
                "/v2/execute",
                axum::routing::post(move |Json(request): Json<Value>| {
                    let execute_calls = execute_calls.clone();
                    let execute_seen = execute_seen.clone();
                    async move {
                        execute_calls.fetch_add(1, Ordering::SeqCst);
                        execute_seen.lock().unwrap().push(request.clone());
                        // HTTP 200 coordinator envelope carrying a broker 503 throttle.
                        (
                            StatusCode::OK,
                            Json(json!({
                                "request_id":request["request_id"], "tr":"g3204", "status":503,
                                "headers":{}, "payload":{"rsp_cd":"IGW00201"},
                                "sent_at":"2026-09-05T00:10:01Z", "attempts":1,
                                "result":"throttle", "outcome_unknown":false, "retryable":true,
                                "error":null
                            })),
                        )
                    }
                }),
            );
        let provider_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let provider_address = provider_listener.local_addr().unwrap();
        let provider_server = tokio::spawn(async move {
            axum::serve(provider_listener, provider_app).await.unwrap();
        });
        let engine = Arc::new(EngineState {
            candles: crate::candle::CandleStore::new(),
            historical_candles: crate::historical_reader::HistoricalCandleCache::new(),

            http: reqwest::Client::new(),

            ls_auth: Some(crate::ls_rest::LsAuth::test_fixture_at(&format!(
                "http://{provider_address}"
            ))),
            candle_ingestion,
            data_root: data_root.into(),
            gateway_internal_url: "http://127.0.0.1:1".into(),

            backtest_jobs: crate::backtester::JobStore::new(),

        });
        engine.candle_ingestion.coordinate_retries.set_test_now(now);
        let mut request = InternalRetryRequest {
            schema_version: 1,
            owner: "us_period_incremental".into(),
            origin_campaign_id: campaign.into(),
            coordinate_id: descriptor.coordinate_id.clone(),
            coordinate_revision: descriptor.revision.clone(),
            snapshot_id: snapshot.into(),
            operator_request_id: "n14d-200-503-op".into(),
            principal_digest: "a".repeat(64),
            idempotency_digest: "b".repeat(64),
            payload_digest: String::new(),
            operation_digest: "c".repeat(64),
        };
        request.payload_digest = request_payload_digest(&request);
        let (status, Json(body)) = post_handler(State(engine.clone()), Json(request))
            .await
            .unwrap();
        assert_eq!(status, StatusCode::ACCEPTED, "{body}");
        engine
            .candle_ingestion
            .coordinate_retries
            .wait_worker_idle()
            .await;
        assert_eq!(
            provider_calls.load(Ordering::SeqCst),
            1,
            "HTTP 200 + broker 503 must consume exactly one physical send"
        );
        {
            let requests = seen.lock().unwrap();
            assert_eq!(requests.len(), 1);
            assert_eq!(requests[0]["max_physical_attempts"], 1);
            assert_eq!(requests[0]["tr"], "g3204");
        }
        let failed_checkpoint: Value = serde_json::from_slice(
            &std::fs::read(root.join("candle-store/_us_period_update.json")).unwrap(),
        )
        .unwrap();
        let failed_state = &failed_checkpoint["isolated"][&native_key]["state"];
        assert!(failed_state["manual_retry_id"].is_null());
        assert_eq!(
            failed_state["last_manual_retry_id"],
            engine
                .candle_ingestion
                .coordinate_retries
                .journal
                .lock()
                .unwrap()
                .commands[0]
                .retry_id
        );
        provider_server.abort();
        let _ = std::fs::remove_dir_all(root);
    }
}
