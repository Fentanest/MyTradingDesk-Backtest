//! M2: the run and writer retain runtime-selected admission before proof/quarantine/staging.
//! Storage admission is pending, not a provider retry or canonical corruption.
//! N7-D publishes immutable evidence before the coordinate WAL transaction,
//! N7-§9-O preserves terminal aliases and the legacy full diagnostics while
//! separate bounded projections expose durable request accounting. Reusing
//! coverage_audit for polling was rejected: it scans CSV/proof/WAL per request.
//! retaining separate post-commit accounting. Staging cursor durability does
//! not advance published-row progress; counting staged rows was rejected because
//! it preceded the canonical rename. Existing N1 ledgers retain their schemas.
//! N7-D: Readers accept legacy six-column and v2 ten-column rows before writer
//! rollout; dropping v2 rows would silently turn valid history into store misses.
//! Durable candle-ingestion queue and private control state machine (Track E).
//! E-DQ probes use a read-only weekend-window admission: query success never
//! completes or blocks the durable store-ingestion coordinate, and K/N venue
//! identity is preserved exactly through the transport boundary.
//!
//! The public surface in P4a is deliberately read-only apart from idempotent
//! registration: callers may inspect [`status_handler`], while
//! start/pause/resume/restart remain methods on this service for the later
//! control-plane round. P4b adds one internal typed store-miss endpoint; it only
//! appends a `consumer_store_miss` request. W3 promotes that provenance internally
//! after provider-local market close and snapshots the exact cohort first. V1b
//! retains one worker and the hard caps, but dispatches FIFO within a durable
//! asset round-robin so one large equity cohort cannot starve indices. The ledger
//! also owns a pending-wake bit and the last asset cursor: a wake arriving during
//! a run, a cap exit, or a process restart resumes without another daily schedule.
//! Reusing the user-registration endpoint was rejected because it would mislabel
//! provenance and synchronously start the queue worker. An operator may opt into the
//! one-shot seed at process start with `CANDLE_INGESTION_SEED_ONCE=true`; merely
//! loading the manifest performs no broker call. `CANDLE_INGESTION_SEED_ASSET`
//! and `CANDLE_INGESTION_SEED_SYMBOL` narrow that one-shot checkpoint restart;
//! an empty scope retains the all-assets campaign. Requests are durable and each
//! response is written together with its checkpoint before a running pause
//! settles to `paused`.  Cancelling an in-flight provider request was rejected:
//! the coordinator lease remains owned until that await returns.
//! Phase-3 S3 exposes only a typed internal adapter over this state machine.
//! Reimplementing queue transitions in the gateway was rejected because it
//! would race W3 automatic promotion and split the durable E-CTL authority.
//! Equity demand uses the existing audited t8451/t8452 and g3203/g3204 writers;
//! treating any non-empty store as complete was rejected because one row says
//! nothing about `required_start_ts/end_ts`. Completion now follows a post-write
//! coverage audit, while finite provider retention ends as non-resumable
//! `coverage_unattainable`. Public E-CTL mutation remains excluded.
//! E6 keeps request provenance rows separate, but canonical coverage totals are
//! deduplicated by the physical series identity; summing a seed request and a
//! user re-registration of the same series was rejected as double counting.
//! Opening an absent ledger is read-only; eagerly creating an empty file was
//! rejected because unrelated read-only domain startup must not require this
//! writer. Restart recovery requeues an interrupted running request from its
//! checkpoint and settles an interrupted pausing request as paused.
//! Checkpoint restart remains limited to resumable failures; explicit
//! from-scratch restart instead clones a terminal completed/failed request so a
//! proven bad canonical series can be rebuilt without weakening normal retries.
//! U16: domestic indices use private KIS period/minute collection. The existing
//! finalization queue refreshes confirmed charts; LS t1511 replacement is retired.
//! Legacy LS rows remain immutable and KIS scale disagreement holds the series.
//! W-IDXUS advances US index D/W/M demand at the 16:25 America/New_York
//! promotion using the requested ET date. Calendar evidence is diagnostic and
//! does not select a past date or delay normal provider collection. Minute
//! series remain outside this date advancement; zero-advance is logged separately.
//! V1a/BL-3 add a service-private t3518 evidence walk for five exact
//! symbol/period groups covering the approved 27 logical tuples. It returns
//! target raw JSON beside legacy-unscaled and fixed-scaled parses and cannot
//! accept arbitrary dates. The matching KIS half deliberately treats SOXX as a
//! non-sending provider_no_data disposition because its official KIS symbol was
//! not verified. A public or caller-defined history probe and a guessed SOXX
//! mapping were rejected because they would bypass the approved investigation
//! scope.
//! N1 provider raw responses and their proof records have no automatic deletion
//! path: they are retained for the lifetime of the corresponding ingestion
//! ledger so a later reclassification can replay the exact hashed evidence.
//! N1 B recollection uses the same queue under the distinct
//! `integrity_recollection` provenance. Those requests are imported one exact
//! series/range at a time without starting transport and dispatch only during
//! KST 04:00 inclusive through 09:00 exclusive. Letting an operator registration
//! bypass an already-covered store, or letting a queued recollection continue
//! past the recovery window, was rejected. Equity pages now use the same typed
//! proof path as every other asset; the old whole-walk adapters could write rows
//! but could never make the series-date ledger leave `partial`.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::historical_reader::normalize_timeframe;
use anyhow::{anyhow, Context, Result};
use axum::{
    extract::{Path as AxumPath, Query, State},
    http::StatusCode,
    Json,
};
use chrono::{Datelike, NaiveDate, Timelike, Utc, Weekday};
use chrono_tz::{America::Chicago, America::New_York, Asia::Seoul};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use thiserror::Error;

use crate::candle::Candle;
use crate::state::EngineState;

static REQUEST_SEQUENCE: AtomicU64 = AtomicU64::new(0);
/// E-CTL worker singleton. Registration and each automatic schedule may race to
/// wake it, but only one dispatcher may own FIFO at a time.
static WORKER_RUNNING: AtomicBool = AtomicBool::new(false);
/// BT #126: an automatic wake that lost the `WORKER_RUNNING` CAS. The wake claim
/// and the final eligibility check run off-thread, so a request registered while
/// the worker is deciding to exit must re-spawn once the worker has released
/// `WORKER_RUNNING` (all accesses SeqCst).
static WAKE_MISSED: AtomicBool = AtomicBool::new(false);
/// BT #127: at most one delayed automatic admission retry is pending.
static ADMISSION_RETRY_SCHEDULED: AtomicBool = AtomicBool::new(false);
/// BT #143: counts automatic admission retries so a test can wait for one
/// deterministically instead of polling the 250 ms flag.
#[cfg(test)]
static BT127_AUTO_ADMISSION_RETRIES: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
#[cfg(test)]
static BT127_AUTO_ADMISSION_RETRY_NOTIFY: std::sync::OnceLock<Arc<tokio::sync::Notify>> =
    std::sync::OnceLock::new();
struct AdmissionRetryGuard;
impl AdmissionRetryGuard {
    fn claim() -> Option<Self> {
        ADMISSION_RETRY_SCHEDULED
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .ok()
            .map(|_| Self)
    }
}
impl Drop for AdmissionRetryGuard {
    fn drop(&mut self) {ADMISSION_RETRY_SCHEDULED.store(false, Ordering::SeqCst);}
}
struct WorkerRunningGuard<'a>(&'a AtomicBool);
impl Drop for WorkerRunningGuard<'_> {
    fn drop(&mut self) {self.0.store(false,Ordering::SeqCst);}
}

const INTEGRITY_RECOLLECTION_MAX_ATTEMPTS: u32 = 3;
pub(super) const INDEX_PERIOD_FINALIZATION_CURSOR: &str = "index_period_finalization_v1";
const INDEX_PERIOD_FINALIZATION_MARKER: &str = "index_kr_period_finalization_v4";
const INDEX_CALENDAR_EVIDENCE_MARKER: &str = "index_kr_calendar_evidence_v1";
const INDEX_PERIOD_FINALIZATION_DONE: &str = "index_period_finalization_done_v1";
const INDEX_PERIOD_FINALIZATION_NO_ROW: &str = "index_period_finalization_no_row_v1";

fn index_period_finalization_provider_cursor(cursor: &str) -> Option<&str> {
    if cursor == INDEX_PERIOD_FINALIZATION_CURSOR {
        return Some("");
    }
    cursor
        .strip_prefix(INDEX_PERIOD_FINALIZATION_CURSOR)
        .and_then(|suffix| suffix.strip_prefix(':'))
}

#[cfg(test)]
#[path = "candle_ingestion/n14_d0_weekend_test.rs"]
mod n14_d0_weekend_test;

fn index_period_finalization_cursor(provider_cursor: &str) -> String {
    if provider_cursor.is_empty() {
        INDEX_PERIOD_FINALIZATION_CURSOR.to_string()
    } else {
        format!("{INDEX_PERIOD_FINALIZATION_CURSOR}:{provider_cursor}")
    }
}

/// Auditable provider termination. Cursor absence or cursor stasis are
/// deliberately absent: neither proves that the provider exhausted history.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum EndProof {
    TrContN,
    CursorSentinel {
        cursor: String,
    },
    ProviderNoData {
        provider_code: String,
    },
    SinglePageContract,
    /// Date windows visited through the requested floor, including empty windows.
    /// This certifies the bounded queries, not an invented oldest provider row.
    KisIndexDateWindows {
        required_start_date: String,
        required_end_date: String,
        final_window_end: String,
        max_rows: usize,
    },
    /// Only the returned KIS window is exhausted; older minutes remain unproved.
    KisIndexMinuteWindow {
        past_data_included: bool,
        max_rows: usize,
        observed_rows: usize,
        first_timestamp: Option<i64>,
        last_timestamp: Option<i64>,
    },
    ShortPage {
        rows: usize,
        requested: usize,
    },
    /// Incremental index refresh began at the provider's latest page and met an
    /// exact timestamp already present in the canonical store. Older provider
    /// pages are outside the missing tail and must not be bought again.
    StoreBoundaryReached {
        store_to_timestamp: i64,
        matching_page_timestamp: i64,
    },
    /// The provider still had older history, but this exact request only asked
    /// for a bounded repair range and the returned page crossed its date floor.
    RequestedRangeCovered {
        required_start_date: String,
        oldest_page_date: String,
    },
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
pub struct ProviderProof {
    pub provider: String,
    pub endpoint_tr: String,
    pub request_date_start: String,
    pub request_date_end: String,
    pub cursor_before: String,
    pub cursor_after: String,
    pub tr_cont: String,
    pub tr_cont_key: String,
    pub expected_out_blocks: Vec<String>,
    pub observed_out_blocks: Vec<String>,
    pub http_status: u16,
    pub provider_code: String,
    pub provider_message: String,
    pub response_at: String,
    pub request_hash: String,
    pub raw_response_ref: String,
    pub response_hash: String,
    /// SHA-256 of the provider bytes before secret redaction, set only when the
    /// stored `raw_response` is a redacted error sample (hash differs by design).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub source_response_hash: String,
    /// Non-empty marks a failed-response sample; it carries no completion proof.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub error_sample: String,
    pub retry_count: u32,
    pub rows_written: u64,
    pub rows_quarantined: u64,
    pub partial_resume_cursor: String,
    /// Oldest provider trading date observed across this bounded request. This
    /// survives page checkpoints so a later empty terminal page cannot pretend
    /// that an earlier, too-shallow prefix reached the requested date floor.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub oldest_observed_date: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end_proof: Option<EndProof>,
    /// Exact response bytes as relayed by the provider-owning transport. They
    /// are content-addressed before the serializable proof is committed.
    #[serde(skip)]
    pub raw_response: String,
    /// Runtime-only completion handle for a confirmed W/M/Y page. It is never
    /// serialized into provider evidence; the logical queue owns its own durable
    /// key and is advanced only after proof/store persistence below.
    #[serde(skip)]
    pub(crate) weekend_admission: Option<crate::weekend_period_queue::PeriodAdmission>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum FetchOutcome<T> {
    Complete {
        rows: T,
        proof: ProviderProof,
        end_proof: EndProof,
    },
    NoData {
        proof: ProviderProof,
        end_proof: EndProof,
    },
    Partial {
        rows: T,
        resume_cursor: String,
        cause: String,
        proof: ProviderProof,
    },
}

#[derive(Clone, Debug, Error)]
#[error("provider fetch failed: {cause}")]
pub struct FetchError {
    pub cause: String,
    pub proof: Option<ProviderProof>,
}

impl From<anyhow::Error> for FetchError {
    fn from(error: anyhow::Error) -> Self {
        Self {
            cause: format!("{error:#}"),
            proof: None,
        }
    }
}

impl From<serde_json::Error> for FetchError {
    fn from(error: serde_json::Error) -> Self {
        Self {
            cause: error.to_string(),
            proof: None,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RequestState {
    New,
    Queued,
    Running,
    Pausing,
    Paused,
    Completed,
    Failed,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct IngestionKey {
    pub asset: String,
    pub market: String,
    pub symbol: String,
    pub timeframe: String,
    /// `us_by_id_v1` physical security key, mirrored 1:1 from `HistoricalKey`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub physical_id: Option<String>,
    /// Identity-map revision that produced `physical_id`; a bump must never
    /// collide with the previous life's pending/completed/failure request.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub identity_map_revision: Option<u64>,
}

impl IngestionKey {
    /// Same shape as `HistoricalKey::idempotency_key`; `None` keeps the legacy
    /// string byte for byte.
    #[cfg(test)]
    pub(crate) fn idempotency_key(&self) -> String {
        let base = format!(
            "{}:{}:{}:{}",
            self.asset,
            self.market.trim().to_ascii_lowercase(),
            self.symbol.trim().to_ascii_uppercase(),
            normalize_timeframe(&self.timeframe),
        );
        match &self.physical_id {
            Some(physical_id) => format!(
                "{base}:id={physical_id}:rev={}",
                self.identity_map_revision.unwrap_or(0)
            ),
            None => base,
        }
    }
}

impl From<&crate::historical_reader::HistoricalKey> for IngestionKey {
    fn from(key: &crate::historical_reader::HistoricalKey) -> Self {
        Self {
            asset: key.asset.as_str().to_string(),
            market: key.market.clone(),
            symbol: key.symbol.clone(),
            timeframe: normalize_timeframe(&key.timeframe),
            physical_id: key.physical_id.clone(),
            identity_map_revision: key.identity_map_revision,
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
pub struct Checkpoint {
    pub cursor: String,
    pub resolved_symbol: String,
    pub rows_written: u64,
    pub last_timestamp: Option<i64>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub oldest_provider_date: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct IngestionError {
    pub request_id: String,
    pub asset: String,
    pub symbol: String,
    pub timeframe: String,
    pub source: String,
    pub stage: String,
    pub error_class: String,
    pub message: String,
    pub attempt: u32,
    pub stopped_at: String,
    pub resumable: bool,
    pub checkpoint: Checkpoint,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct IngestionRequest {
    pub request_id: String,
    pub key: IngestionKey,
    pub source: String,
    #[serde(default = "default_request_source")]
    pub request_source: String,
    pub seed_depth_days: u32,
    #[serde(default)]
    pub required_start_ts: Option<i64>,
    #[serde(default)]
    pub required_end_ts: Option<i64>,
    pub resolver: Option<String>,
    pub state: RequestState,
    pub attempt: u32,
    pub progress_percent: u8,
    pub checkpoint: Checkpoint,
    pub error: Option<IngestionError>,
    pub restarted_from: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
struct Ledger {
    schema_version: u32,
    #[serde(default)]
    wake_pending: bool,
    #[serde(default)]
    last_dispatched_asset: Option<String>,
    /// Authoritative scheduler state lives beside request mutations so losing or
    /// corrupting the convenience marker file cannot repeat/skip a transition.
    #[serde(default)]
    promotion_markers: BTreeMap<String, String>,
    /// physical-series -> confirmed date/proof. Written in the same atomic
    /// ledger replacement as the new date-advance request generation.
    #[serde(default)]
    index_date_advance_markers: BTreeMap<String, String>,
    requests: Vec<IngestionRequest>,
    #[serde(default,skip_serializing_if="BTreeMap::is_empty")]
    badrow_jobs:BTreeMap<String,crate::provider_bad_rows::recheck::Job>,
}

impl Default for Ledger {
    fn default() -> Self {
        Self {
            schema_version: 3,
            wake_pending: false,
            last_dispatched_asset: None,
            promotion_markers: BTreeMap::new(),
            index_date_advance_markers: BTreeMap::new(),
            requests: Vec::new(),
            badrow_jobs:BTreeMap::new(),
        }
    }
}

const DISPATCH_ASSET_ORDER: [&str; 8] = [
    "equity_kr",
    "index_kr",
    "derivative_kr",
    "bond_security",
    "bond_yield_indicator",
    "equity_us",
    "index_us",
    "derivative_overseas",
];

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct ControlScope {
    pub all: bool,
    pub asset: Option<String>,
    pub symbol: Option<String>,
    pub request_id: Option<String>,
    /// Internal provenance selector. It is intentionally not exposed as a public
    /// mutation route; W3 only promotes the demand-signalling cohort.
    pub request_source: Option<String>,
}

impl ControlScope {
    fn matches(&self, request: &IngestionRequest) -> bool {
        if self
            .request_source
            .as_deref()
            .is_some_and(|value| value != request.request_source)
        {
            return false;
        }
        if let Some(request_id) = self.request_id.as_deref() {
            return request_id == request.request_id;
        }
        let narrowed = self.asset.is_some() || self.symbol.is_some();
        let key_matches = self
            .asset
            .as_deref()
            .is_none_or(|value| value == request.key.asset)
            && self
                .symbol
                .as_deref()
                .is_none_or(|value| value == request.key.symbol);
        (self.all || narrowed || self.request_source.is_some()) && key_matches
    }
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RestartMode {
    Checkpoint,
    FromScratch,
}

#[derive(Deserialize)]
pub struct ControlBody {
    scope: ControlScope,
    idempotency_key: String,
    restart_mode: Option<RestartMode>,
}

pub struct CandleIngestionService {
    path: PathBuf,
    data_root: String,
    ledger: Mutex<Ledger>,
    pub(crate) observations: Arc<crate::ingestion_observability::ProjectionCache>,
    pub(crate) expected_coordinates: Arc<crate::ingestion_coordinates::ExpectedCoordinateCache>,
    pub(crate) coordinate_retries: Arc<crate::coordinate_retry::RetryService>,
    /// BT #127: the last refused canonical-store admission of the worker, shown
    /// by the status API until an admission succeeds.
    storage_admission_error: Mutex<Option<StorageAdmissionError>>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct StorageAdmissionError {
    pub kind: String,
    pub transient: bool,
    pub message: String,
    pub recorded_at: String,
}

fn default_request_source() -> String {
    "seed_manifest".to_string()
}

impl CandleIngestionService {
    fn record_storage_admission_error(&self, error: &crate::series_ledger_store::StoreError) {
        *self.storage_admission_error.lock().unwrap() = Some(StorageAdmissionError {
            kind: format!("{:?}", error.kind),
            transient: error.kind == crate::series_ledger_store::ErrorKind::GenerationBusy,
            message: error.to_string(),
            recorded_at: Utc::now().to_rfc3339(),
        });
    }
    fn clear_storage_admission_error(&self) {
        *self.storage_admission_error.lock().unwrap() = None;
    }
    pub(crate) fn storage_admission_error(&self) -> Option<StorageAdmissionError> {
        self.storage_admission_error.lock().unwrap().clone()
    }
    pub(crate) fn badrow_jobs(&self)->BTreeMap<String,crate::provider_bad_rows::recheck::Job> {
        self.ledger.lock().unwrap().badrow_jobs.clone()
    }
    pub(crate) fn register_badrow_jobs(&self,jobs:Vec<(String,crate::provider_bad_rows::recheck::Job)>)->Result<()> {
        let mut ledger=self.ledger.lock().unwrap();
        for (id,job) in jobs {
            if ledger.badrow_jobs.contains_key(&id) {continue;}
            let o=&job.item.observation;
            let key=IngestionKey{asset:if o.market=="kr" {"equity_kr"} else {"equity_us"}.into(),market:if o.market=="kr" {o.venue.clone()} else {"us".into()},symbol:o.symbol.clone(),timeframe:o.period.clone(),physical_id: o.security_key.clone(),identity_map_revision: None};
            validate_registration_key(&key)?;
            let ts=o.timestamp.context("refetch_date_unknown")?;
            ledger.requests.push(IngestionRequest{request_id:id.clone(),source:provider_for(&key)?.into(),key,request_source:"provider_bad_row_refetch".into(),
                seed_depth_days:1,required_start_ts:Some(ts),required_end_ts:Some(ts),resolver:None,state:RequestState::Queued,attempt:0,progress_percent:0,
                checkpoint:Checkpoint::default(),error:None,restarted_from:None,created_at:job.queued_at.clone(),updated_at:job.queued_at.clone()});
            ledger.badrow_jobs.insert(id,job);
        }
        ledger.wake_pending=true;persist_locked(&self.path,&ledger)?;
        crate::candle_provenance::immutable(&self.path.with_file_name("badrow-journal.json"),"{\"version\":1}")
    }
    /// Durable physical reservation. Uncertain transport is never refunded.
    pub(crate) fn reserve_badrow_call(&self,id:&str,now:chrono::DateTime<Utc>)->Result<()> {
        // Serialize authorization and durable reservation with policy writes.
        // Keep the existing lock order: collection targets, then ingestion ledger.
        let _targets = crate::collection_targets::lock()?;
        let mut ledger=self.ledger.lock().unwrap();
        let Some(job)=ledger.badrow_jobs.get(id) else {return Ok(())};
        anyhow::ensure!(!job.finished,"badrow_job_finished");
        let observation = &job.item.observation;
        let market = crate::collection_targets::Market::parse(&observation.market).context("invalid_coordinate")?;
        crate::provider_bad_rows::recheck::require_minute_policy_locked(&self.data_root, market, observation)?;
        anyhow::ensure!(job.reservations.len()<2,"badrow_physical_cap");
        if job.automatic {
            let day=crate::provider_bad_rows::recheck::market_trading_date(market,now);
            let calls=ledger.badrow_jobs.values()
                .filter(|j|j.automatic && crate::collection_targets::Market::parse(&j.item.observation.market)==Some(market))
                .flat_map(|j|j.reservations.iter())
                .filter(|at|chrono::DateTime::parse_from_rfc3339(at).is_ok_and(|at|
                    crate::provider_bad_rows::recheck::market_trading_date(market,at.with_timezone(&Utc))==day)).count();
            anyhow::ensure!(calls<20,"badrow_daily_cap");
        }
        ledger.badrow_jobs.get_mut(id).unwrap().reservations.push(now.to_rfc3339());
        persist_locked(&self.path,&ledger)
    }
    pub(crate) fn retain_badrow_page(&self,id:&str,page:crate::provider_bad_rows::recheck::PendingPage)->Result<()> {
        let mut ledger=self.ledger.lock().unwrap();
        if let Some(job)=ledger.badrow_jobs.get_mut(id) {job.pending=Some(page);persist_locked(&self.path,&ledger)?;}
        Ok(())
    }
    pub(crate) fn requeue_pending_badrow(&self,id:&str)->Result<()> {
        let mut ledger=self.ledger.lock().unwrap();
        if !ledger.badrow_jobs.get(id).is_some_and(|j|!j.finished && j.pending.is_some()) {return Ok(());}
        if let Some(request)=ledger.requests.iter_mut().find(|r|r.request_id==id) {
            if matches!(request.state,RequestState::Running|RequestState::Failed) {request.state=RequestState::Queued;request.error=None;ledger.wake_pending=true;}
        }
        persist_locked(&self.path,&ledger)
    }
    pub(crate) fn finish_badrow_job(&self,id:&str)->Result<()> {
        let mut ledger=self.ledger.lock().unwrap();
        if let Some(job)=ledger.badrow_jobs.get_mut(id) {job.finished=true;}
        if let Some(request)=ledger.requests.iter_mut().find(|r|r.request_id==id) {
            if matches!(request.state,RequestState::Queued|RequestState::Running) {
                request.state=RequestState::Failed;
                request.error=Some(IngestionError{request_id:id.into(),asset:request.key.asset.clone(),symbol:request.key.symbol.clone(),timeframe:request.key.timeframe.clone(),source:request.source.clone(),stage:"badrow_refetch".into(),error_class:"badrow_bound_reached".into(),message:"Bounded recheck ended; row result is retained separately".into(),attempt:request.attempt,stopped_at:Utc::now().to_rfc3339(),resumable:false,checkpoint:request.checkpoint.clone()});
            }
        }
        persist_locked(&self.path,&ledger)
    }
    pub fn open(data_root: &str) -> Result<Self> {
        let path = Path::new(data_root)
            .join("candle-ingestion")
            .join("requests.json");
        let bytes=std::fs::read_to_string(&path);
        let decoded=bytes.as_ref().ok().and_then(|body|serde_json::from_str::<Ledger>(body).ok());
        let badrow_armed=path.with_file_name("badrow-journal.json").try_exists()?;
        anyhow::ensure!(!badrow_armed || decoded.is_some(),"badrow E-CTL journal unavailable; physical reservations must not reset");
        let mut ledger=decoded.unwrap_or_default();
        anyhow::ensure!(!badrow_armed || (ledger.schema_version==3 && !ledger.badrow_jobs.is_empty()),"badrow E-CTL reservations missing or unsupported");
        for (id,job) in &ledger.badrow_jobs {
            let request=ledger.requests.iter().find(|r|r.request_id==*id).context("badrow request binding missing")?;
            anyhow::ensure!(request.request_source=="provider_bad_row_refetch" && request.key.symbol==job.item.observation.symbol
                && request.key.timeframe==job.item.observation.period && request.required_start_ts==job.item.observation.timestamp
                && request.required_end_ts==job.item.observation.timestamp && job.item.refetch.as_ref().is_some_and(|r|r.request_id==*id && r.observation_revision==job.item.observation_revision)
                && job.reservations.len()<=2 && job.reservations.iter().all(|at|chrono::DateTime::parse_from_rfc3339(at).is_ok()),"badrow durable reservation binding invalid");
        }
        anyhow::ensure!(ledger.requests.iter().filter(|r|r.request_source=="provider_bad_row_refetch").all(|r|ledger.badrow_jobs.contains_key(&r.request_id)),"badrow E-CTL job binding missing");
        if !ledger.badrow_jobs.is_empty() {crate::candle_provenance::immutable(&path.with_file_name("badrow-journal.json"),"{\"version\":1}")?;}
        let now = Utc::now().to_rfc3339();
        let mut recovered = ledger.schema_version < 3;
        let mut wake_pending = ledger.wake_pending;
        ledger.schema_version = 3;
        for request in &mut ledger.requests {
            match request.state {
                RequestState::Running => {
                    recovered = true;
                    wake_pending = true;
                    request.state = RequestState::Queued;
                    request.updated_at = now.clone();
                    request.error = None;
                }
                RequestState::Pausing => {
                    recovered = true;
                    request.state = RequestState::Paused;
                    request.updated_at = now.clone();
                    request.error = None;
                }
                RequestState::Queued => wake_pending = true,
                _ => {}
            }
        }
        if ledger.wake_pending != wake_pending {
            recovered = true;
            ledger.wake_pending = wake_pending;
        }
        let service = Self {
            path,
            data_root: data_root.to_string(),
            ledger: Mutex::new(ledger),
            observations: Arc::new(crate::ingestion_observability::ProjectionCache::default()),
            expected_coordinates: Arc::new(
                crate::ingestion_coordinates::ExpectedCoordinateCache::default(),
            ),
            coordinate_retries: Arc::new(crate::coordinate_retry::RetryService::open(data_root)?),
            storage_admission_error: Mutex::new(None),
        };
        if recovered {
            persist_locked(&service.path, &service.ledger.lock().unwrap())?;
        }
        Ok(service)
    }

    /// Register the checked seed contract idempotently. This method only parses
    /// JSON and persists `new` requests; it has no transport handle.
    pub fn register_seed_manifest(&self) -> Result<usize> {
        let manifest = crate::historical_reader::seed_manifest()
            .context("parse checked candle seed manifest")?;
        if manifest.schema_version != 1 {
            return Err(anyhow!("unsupported seed manifest schema"));
        }
        let mut ledger = self.ledger.lock().unwrap();
        let mut inserted = 0;
        for seed in manifest.seeds {
            for timeframe in &seed.timeframes {
                let key = IngestionKey {
                    asset: seed.asset.as_str().to_string(),
                    market: seed.market.clone(),
                    symbol: seed.symbol.clone(),
                    timeframe: timeframe.clone(),

                    physical_id: None,
                    identity_map_revision: None,};
                if ledger.requests.iter().any(|item| {
                    item.key == key
                        && item.source == seed.source
                        && item.request_source == "seed_manifest"
                }) {
                    continue;
                }
                let now = Utc::now().to_rfc3339();
                ledger.requests.push(IngestionRequest {
                    request_id: new_request_id(),
                    key,
                    source: seed.source.clone(),
                    request_source: "seed_manifest".to_string(),
                    seed_depth_days: seed.seed_depth_days,
                    required_start_ts: None,
                    required_end_ts: None,
                    resolver: seed.resolver.clone(),
                    state: RequestState::New,
                    attempt: 0,
                    progress_percent: 0,
                    checkpoint: Checkpoint::default(),
                    error: None,
                    restarted_from: None,
                    created_at: now.clone(),
                    updated_at: now,
                });
                inserted += 1;
            }
        }
        persist_locked(&self.path, &ledger)?;
        Ok(inserted)
    }

    pub fn register(&self, key: IngestionKey, request_source: &str) -> Result<(String, bool)> {
        self.register_required(key, request_source, None, None)
    }

    pub fn register_required(
        &self,
        key: IngestionKey,
        request_source: &str,
        required_start_ts: Option<i64>,
        required_end_ts: Option<i64>,
    ) -> Result<(String, bool)> {
        self.register_required_inner(
            key,
            request_source,
            required_start_ts,
            required_end_ts,
            false,
        )
    }

    fn register_required_inner(
        &self,
        key: IngestionKey,
        request_source: &str,
        required_start_ts: Option<i64>,
        required_end_ts: Option<i64>,
        newest_calendar_generation: bool,
    ) -> Result<(String, bool)> {
        #[cfg(test)]
        REGISTER_REQUIRED_THREADS
            .lock()
            .unwrap()
            .push((key.symbol.clone(), std::thread::current().id()));
        validate_registration_key(&key)?;
        if required_start_ts.is_some_and(|value| value <= 0)
            || required_end_ts.is_some_and(|value| value <= 0)
            || matches!((required_start_ts, required_end_ts), (Some(start), Some(end)) if start > end)
        {
            return Err(anyhow!("invalid required candle range"));
        }
        let provider = provider_for(&key)?.to_string();
        if !matches!(
            request_source,
            "consumer_store_miss"
                | "user_registration"
                | "contract_roll"
                | "integrity_recollection"
                | crate::collection_targets::TARGET_REQUEST_SOURCE
        ) {
            return Err(anyhow!("unsupported ingestion request source"));
        }
        // Explicit demand is independent of automatic selection. Serialize registration
        // with retirement until the ledger request is durable.
        let _targets_guard = if let Some(market) = crate::collection_targets::Market::from_equity_asset(&key.asset) {
            use crate::collection_targets::{self, NotCollected};
            let guard = if matches!(request_source, "consumer_store_miss" | "user_registration" | "integrity_recollection") {
                collection_targets::admit_requested_equity_locked(market, &key.symbol)?
            } else {
                collection_targets::admit_equity_locked(&self.data_root, market, &key.symbol)?
            };
            if crate::candle_store::minute_ncnt(&key.timeframe).is_some() {
                let decision = collection_targets::evaluate_minute_leg_locked(
                    &self.data_root, market, &key.symbol, &key.timeframe,
                );
                if let Some(reason) = decision.refusal() {
                    return Err(NotCollected { reason: reason.into() }.into());
                }
            }
            Some(guard)
        } else {
            None
        };
        let mut ledger = self.ledger.lock().unwrap();
        let matches_key = |request: &IngestionRequest| {
            request.key == key
                && !is_retired(request)
                && request.source == provider
                && request.request_source == request_source
        };
        // A stale finalization belongs to its represented day. Keep its error,
        // cursor and provisional row for diagnosis. This daily series is owned
        // by its newest generation, including forward clones. A newest stale
        // failure or still queued old-date finalization yields a fresh request
        // with an empty cursor; neither old generation changes its date.
        // Failed requests for every other reason keep the old restart contract.
        let calendar_daily = newest_calendar_generation
            && key.asset == "index_kr"
            && key.timeframe == "D"
            && request_source == "consumer_store_miss";
        let existing_index = if calendar_daily {
            ledger.requests.iter().rposition(matches_key)
        } else {
            ledger.requests.iter().position(matches_key)
        }
        .filter(|index| {
            let request = &ledger.requests[*index];
            let old_finalization_cursor =
                required_end_ts
                    .zip(request.required_end_ts)
                    .is_some_and(|(new, old)| {
                        crate::candle_store::normalize_daily_ts(new)
                            > crate::candle_store::normalize_daily_ts(old)
                    })
                    && matches!(
                        request.state,
                        RequestState::New | RequestState::Queued | RequestState::Running
                    )
                    && index_period_finalization_provider_cursor(&request.checkpoint.cursor)
                        .is_some();
            !calendar_daily
                || !(old_finalization_cursor
                    || (request.state == RequestState::Failed
                        && request
                            .error
                            .as_ref()
                            .is_some_and(|error| error.error_class == "finalization_stale")))
        });
        if let Some(existing) = existing_index.map(|index| &mut ledger.requests[index]) {
            let old_start = existing.required_start_ts;
            let old_end = existing.required_end_ts;
            // Explicit user registrations pin one approved range. A duplicate
            // must not silently inherit a wider range or an unbounded cursor.
            if request_source == "user_registration"
                && required_start_ts.is_some()
                && required_end_ts.is_some()
                && (old_start != required_start_ts || old_end != required_end_ts)
            {
                return Err(anyhow!("registration required range conflicts with existing request"));
            }
            existing.required_start_ts = match (old_start, required_start_ts) {
                (Some(left), Some(right)) => Some(left.min(right)),
                (value @ Some(_), None) | (None, value @ Some(_)) => value,
                (None, None) => None,
            };
            existing.required_end_ts = match (old_end, required_end_ts) {
                (Some(left), Some(right)) => Some(left.max(right)),
                (value @ Some(_), None) | (None, value @ Some(_)) => value,
                (None, None) => None,
            };
            if let Some(start) = existing.required_start_ts {
                let required_days = Utc::now()
                    .timestamp()
                    .saturating_sub(start)
                    .div_euclid(86_400)
                    .saturating_add(1)
                    .clamp(1, u32::MAX as i64) as u32;
                existing.seed_depth_days = existing.seed_depth_days.max(required_days);
            }
            if existing.required_start_ts != old_start || existing.required_end_ts != old_end {
                // completed는 당시 범위에 대한 판정이다. 요구 범위가 넓어져 실제 파일이
                // 새 목표를 못 덮으면 completed -> new 합법 재큐잉한다. 기존 체크포인트와
                // 파일은 버리지 않아 ranged writer가 멱등 병합하고, failed는 이 경로가
                // 건드리지 않는다(오직 checkpoint restart).
                if existing.state == RequestState::Completed
                    && !coverage_audit(&self.data_root, existing)?.target_satisfied
                {
                    existing.state = RequestState::New;
                    existing.progress_percent = 0;
                    existing.error = None;
                    // A completed provider cursor points at the historical end,
                    // not the new tail. Index refresh must restart at the latest
                    // page and stop when it reaches canonical store_to; reusing
                    // the old t3518/t8429 cursor both misses the tail and wastes
                    // the full historical walk.
                    if matches!(existing.key.asset.as_str(), "index_kr" | "index_us") {
                        existing.checkpoint.cursor.clear();
                    }
                }
                existing.updated_at = Utc::now().to_rfc3339();
                let request_id = existing.request_id.clone();
                persist_locked(&self.path, &ledger)?;
                return Ok((request_id, true));
            }
            return Ok((existing.request_id.clone(), true));
        }
        let now = Utc::now().to_rfc3339();
        let request_id = new_request_id();
        let seed_depth_days = required_start_ts
            .map(|start| {
                Utc::now()
                    .timestamp()
                    .saturating_sub(start)
                    .div_euclid(86_400)
                    .saturating_add(1)
                    .clamp(1, u32::MAX as i64) as u32
            })
            .unwrap_or(3650)
            .max(3650);
        ledger.requests.push(IngestionRequest {
            request_id: request_id.clone(),
            key,
            source: provider,
            request_source: request_source.to_string(),
            seed_depth_days,
            required_start_ts,
            required_end_ts,
            resolver: None,
            state: RequestState::New,
            attempt: 0,
            progress_percent: 0,
            checkpoint: Checkpoint::default(),
            error: None,
            restarted_from: None,
            created_at: now.clone(),
            updated_at: now,
        });
        persist_locked(&self.path, &ledger)?;
        Ok((request_id, false))
    }

    pub(crate) fn requeue_wal_abort(&self, key: IngestionKey) -> Result<()> {
        // 수집 대상 밖·휴지통 equity 좌표는 다시 큐에 넣지 않는다(입구 판정이 거부).
        let (id, _) = match self.register(key.clone(), crate::collection_targets::TARGET_REQUEST_SOURCE) {
            Ok(registered) => registered,
            Err(error) => {
                if let Some(reason) = crate::collection_targets::not_collected_reason(&error) {
                    tracing::info!(
                        asset = %key.asset, market = %key.market, symbol = %key.symbol,
                        timeframe = %key.timeframe, "WAL abort requeue skipped: {reason}"
                    );
                    return Ok(());
                }
                return Err(error);
            }
        };
        let mut ledger = self.ledger.lock().unwrap();
        let request = ledger
            .requests
            .iter_mut()
            .find(|r| r.request_id == id)
            .unwrap();
        request.state = RequestState::New;
        request.progress_percent = 0;
        request.checkpoint = Checkpoint::default();
        request.error = None;
        persist_locked(&self.path, &ledger)
    }

    pub fn start(&self, scope: &ControlScope) -> Result<usize> {
        self.transition(scope, |request| {
            if request.state == RequestState::New {
                request.state = RequestState::Queued;
                true
            } else {
                false
            }
        })
    }

    // P4a keeps mutation HTTP private; S3 will wire this already-tested method.
    #[allow(dead_code)]
    pub fn pause(&self, scope: &ControlScope) -> Result<usize> {
        self.transition(scope, |request| match request.state {
            RequestState::Queued => {
                request.state = RequestState::Paused;
                true
            }
            RequestState::Running => {
                request.state = RequestState::Pausing;
                true
            }
            _ => false,
        })
    }

    // P4a keeps mutation HTTP private; S3 will wire this already-tested method.
    #[allow(dead_code)]
    pub fn resume(&self, scope: &ControlScope) -> Result<usize> {
        self.transition(scope, |request| {
            if request.state == RequestState::Paused {
                request.state = RequestState::Queued;
                true
            } else {
                false
            }
        })
    }

    pub fn restart(&self, scope: &ControlScope, mode: RestartMode) -> Result<Vec<String>> {
        // Explicit restart preserves history and serializes with retirement.
        let _targets = match mode {
            RestartMode::FromScratch => Some(crate::collection_targets::lock()?),
            RestartMode::Checkpoint => None,
        };
        let mut ledger = self.ledger.lock().unwrap();
        let mut ids = Vec::new();
        let mut replacements = Vec::new();
        for request in ledger
            .requests
            .iter_mut()
            .filter(|item| scope.matches(item))
        {
            match mode {
                RestartMode::Checkpoint => {
                    if request.state != RequestState::Failed
                        || !request.error.as_ref().is_some_and(|error| error.resumable)
                    {
                        continue;
                    }
                    request.state = RequestState::Queued;
                    request.error = None;
                    request.updated_at = Utc::now().to_rfc3339();
                    ids.push(request.request_id.clone());
                }
                RestartMode::FromScratch => {
                    if request.request_source=="provider_bad_row_refetch" {continue;}
                    // 빼기 은퇴는 새 적재의 입구를 지나지 않고 되살리지 않는다(다시 추가 = 새 요청).
                    if !matches!(
                        request.state,
                        RequestState::Completed | RequestState::Failed
                    )
                    {
                        continue;
                    }
                    let now = Utc::now().to_rfc3339();
                    let mut replacement = request.clone();
                    replacement.request_id = new_request_id();
                    if replacement.key.asset == "index_kr" {
                        replacement.source = provider_for(&replacement.key)?.into();
                    }
                    if matches!(replacement.key.asset.as_str(), "equity_kr" | "equity_us") {
                        replacement.request_source = "user_registration".into();
                    }
                    replacement.state = RequestState::Queued;
                    replacement.attempt = 0;
                    replacement.progress_percent = 0;
                    replacement.checkpoint = Checkpoint::default();
                    replacement.error = None;
                    replacement.restarted_from = Some(request.request_id.clone());
                    replacement.created_at = now.clone();
                    replacement.updated_at = now;
                    ids.push(replacement.request_id.clone());
                    replacements.push(replacement);
                }
            }
        }
        ledger.requests.extend(replacements);
        if !ids.is_empty() {
            ledger.wake_pending = true;
        }
        persist_locked(&self.path, &ledger)?;
        Ok(ids)
    }

    /// Re-fetch the latest completed KRX period request once the provider-local
    /// settlement schedule is due. Only the newest consumer request per physical
    /// series is selected, so an operator's historical from-scratch clones do not
    /// multiply daily broker work. Intraday series are already bounded by their
    /// close and are intentionally outside this provisional-day contract.
    fn requeue_index_periods_for_finalization(
        &self,
        scope: &ControlScope,
        represented_date_ts: i64,
    ) -> Result<usize> {
        let mut ledger = self.ledger.lock().unwrap();
        let finalized_series: BTreeSet<_> = ledger
            .requests
            .iter()
            .filter(|request| {
                request.key.asset == "index_kr"
                    && request.request_source == "consumer_store_miss"
                    && request
                        .required_end_ts
                        .map(crate::candle_store::normalize_daily_ts)
                        == Some(represented_date_ts)
                    && request.checkpoint.cursor == INDEX_PERIOD_FINALIZATION_DONE
            })
            .map(|request| {
                format!(
                    "{}:{}:{}:{}",
                    request.key.asset,
                    request.key.market,
                    request.key.symbol,
                    request.key.timeframe
                )
            })
            .collect();
        let mut selected = BTreeSet::new();
        let mut count = 0;
        for request in ledger.requests.iter_mut().rev() {
            let series = format!(
                "{}:{}:{}:{}",
                request.key.asset, request.key.market, request.key.symbol, request.key.timeframe
            );
            if request.request_source != "consumer_store_miss"
                || request.key.asset != "index_kr"
                || !matches!(request.key.timeframe.as_str(), "D" | "W" | "M")
                || request
                    .required_end_ts
                    .map(crate::candle_store::normalize_daily_ts)
                    != Some(represented_date_ts)
            {
                continue;
            }
            // The newest generation owns this physical series, even when it is
            // still running or has already finished finalization.
            if !selected.insert(series)
                || !scope.matches(request)
                || request.state != RequestState::Completed
                || request.checkpoint.cursor == INDEX_PERIOD_FINALIZATION_DONE
                || request.checkpoint.cursor == INDEX_PERIOD_FINALIZATION_NO_ROW
                || finalized_series.contains(&format!(
                    "{}:{}:{}:{}",
                    request.key.asset,
                    request.key.market,
                    request.key.symbol,
                    request.key.timeframe
                ))
            {
                continue;
            }
            request.state = RequestState::Queued;
            request.progress_percent = 0;
            request.checkpoint = Checkpoint {
                cursor: INDEX_PERIOD_FINALIZATION_CURSOR.to_string(),
                ..Checkpoint::default()
            };
            request.error = None;
            request.updated_at = Utc::now().to_rfc3339();
            count += 1;
        }
        if count > 0 {
            ledger.wake_pending = true;
            persist_locked(&self.path, &ledger)?;
        }
        Ok(count)
    }

    fn index_finalization_pending(&self, represented_date_ts: i64) -> bool {
        self.ledger.lock().unwrap().requests.iter().any(|request| {
            request.key.asset == "index_kr"
                && request.request_source == "consumer_store_miss"
                && matches!(request.key.timeframe.as_str(), "D" | "W" | "M")
                && request
                    .required_end_ts
                    .map(crate::candle_store::normalize_daily_ts)
                    == Some(represented_date_ts)
                && matches!(
                    request.state,
                    RequestState::New | RequestState::Queued | RequestState::Running
                )
        })
    }

    fn mark_index_finalization_complete_if_ready(
        &self,
        date: &str,
        represented_date_ts: i64,
    ) -> Result<bool> {
        if self.index_finalization_pending(represented_date_ts) {
            return Ok(false);
        }
        self.mark_promotion_complete(INDEX_PERIOD_FINALIZATION_MARKER, date)?;
        Ok(true)
    }

    /// Persist three consumer-store-miss demands for the daily calendar proof.
    /// The source stays on the existing short index boundary path.
    fn register_calendar_evidence_index_series(&self, represented_ts: i64) -> Result<usize> {
        let mut registered = 0;
        for symbol in crate::data_integrity_ledger::CALENDAR_EVIDENCE_INDEX_SYMBOLS {
            let previous_completed_id = {
                let ledger = self.ledger.lock().unwrap();
                let matching = |request: &IngestionRequest| {
                    request.key.asset == "index_kr"
                        && request.key.market == "krx"
                        && request.key.symbol == symbol
                        && request.key.timeframe == "D"
                        && request.request_source == "consumer_store_miss"
                };
                ledger
                    .requests
                    .iter()
                    .rev()
                    .find(|request| matching(request))
                    .filter(|request| {
                        request.state == RequestState::Completed
                            && request
                                .required_end_ts
                                .map(crate::candle_store::normalize_daily_ts)
                                != Some(represented_ts)
                    })
                    .map(|request| request.request_id.clone())
            };
            let (request_id, _) = self.register_required_inner(
                IngestionKey {
                    asset: "index_kr".into(),
                    market: "krx".into(),
                    symbol: symbol.into(),
                    timeframe: "D".into(),

                    physical_id: None,
                    identity_map_revision: None,},
                "consumer_store_miss", // calendar evidence schedule reuses this source
                None,
                Some(represented_ts),
                true,
            )?;
            if previous_completed_id.as_deref() == Some(request_id.as_str()) {
                let mut ledger = self.ledger.lock().unwrap();
                let request = ledger
                    .requests
                    .iter_mut()
                    .find(|request| request.request_id == request_id)
                    .unwrap();
                request.state = RequestState::New;
                request.progress_percent = 0;
                request.checkpoint.cursor.clear();
                request.error = None;
                request.updated_at = Utc::now().to_rfc3339();
                persist_locked(&self.path, &ledger)?;
            }
            let scope = ControlScope {
                asset: Some("index_kr".into()),
                symbol: Some(symbol.into()),
                request_source: Some("consumer_store_miss".into()),
                ..ControlScope::default()
            };
            self.start(&scope)?;
            tracing::info!("calendar evidence schedule: symbol={symbol}, request_id={request_id}, represented_ts={represented_ts}");
            registered += 1;
        }
        Ok(registered)
    }

    fn calendar_evidence_registered(&self, represented_ts: i64) -> bool {
        let ledger = self.ledger.lock().unwrap();
        crate::data_integrity_ledger::CALENDAR_EVIDENCE_INDEX_SYMBOLS
            .iter()
            .all(|symbol| {
                ledger.requests.iter().any(|request| {
                    request.key.asset == "index_kr"
                        && request.key.market == "krx"
                        && request.key.symbol == *symbol
                        && request.key.timeframe == "D"
                        && request.request_source == "consumer_store_miss"
                        && request
                            .required_end_ts
                            .map(crate::candle_store::normalize_daily_ts)
                            == Some(represented_ts)
                        && (matches!(
                            request.state,
                            RequestState::New | RequestState::Queued | RequestState::Running
                        ) || request.state == RequestState::Completed)
                })
            })
    }

    fn schedule_calendar_evidence_at(
        &self,
        now: chrono::DateTime<Utc>,
        at: (u32, u32),
    ) -> Result<usize> {
        if !calendar_evidence_due(now, at) {
            return Ok(0);
        }
        let (date, represented_ts) = represented_seoul_day(now);
        if self.promotion_markers().get(INDEX_CALENDAR_EVIDENCE_MARKER) == Some(&date) {
            return Ok(0);
        }
        let count = self.register_calendar_evidence_index_series(represented_ts)?;
        if !self.calendar_evidence_registered(represented_ts) {
            return Err(anyhow!(
                "calendar evidence schedule has no viable request for date={date}; retrying"
            ));
        }
        self.mark_promotion_complete(INDEX_CALENDAR_EVIDENCE_MARKER, &date)?;
        Ok(count)
    }

    /// Advance only the newest completed consumer generation for each physical
    /// KRX index D/W/M series. A fresh request id prevents yesterday's completed
    /// coverage/checkpoint from authorizing today's range. The request date and
    /// available calendar diagnostic are persisted with every clone atomically.
    fn advance_index_periods_to_requested_date(
        &self,
        scope: &ControlScope,
        represented_date_ts: i64,
        represented_date: &str,
        calendar_proof_id: &str,
    ) -> Result<usize> {
        self.advance_index_periods_for_asset_to_requested_date(
            scope,
            "index_kr",
            represented_date_ts,
            represented_date,
            calendar_proof_id,
        )
    }

    fn advance_index_us_periods_for_schedule(&self, now: chrono::DateTime<Utc>) -> Result<usize> {
        let Some((date, represented_date_ts, calendar_proof_id)) =
            requested_index_date(&self.data_root, "us", "regular", New_York, now)
        else {
            return Ok(0);
        };
        let scope = ControlScope {
            asset: Some("index_us".to_string()),
            request_source: Some("consumer_store_miss".to_string()),
            ..ControlScope::default()
        };
        self.advance_index_periods_for_asset_to_requested_date(
            &scope,
            "index_us",
            represented_date_ts,
            &date,
            &calendar_proof_id,
        )
    }

    fn advance_index_periods_for_asset_to_requested_date(
        &self,
        scope: &ControlScope,
        asset: &str,
        represented_date_ts: i64,
        represented_date: &str,
        calendar_proof_id: &str,
    ) -> Result<usize> {
        if !matches!(asset, "index_kr" | "index_us") {
            return Err(anyhow!("unsupported index date advance asset"));
        }
        if represented_date.len() != 8 {
            return Err(anyhow!("index request date unavailable"));
        }
        let mut ledger = self.ledger.lock().unwrap();
        let mut selected = BTreeSet::new();
        let mut replacements = Vec::new();
        let now = Utc::now().to_rfc3339();
        for request in ledger.requests.iter().rev() {
            let series = format!(
                "{}:{}:{}:{}",
                request.key.asset, request.key.market, request.key.symbol, request.key.timeframe
            );
            if !scope.matches(request)
                || request.request_source != "consumer_store_miss"
                || request.key.asset != asset
                || !matches!(request.key.timeframe.as_str(), "D" | "W" | "M")
                || request.state != RequestState::Completed
                || !selected.insert(series.clone())
                || request
                    .required_end_ts
                    .map(crate::candle_store::normalize_daily_ts)
                    .is_some_and(|current| current >= represented_date_ts)
            {
                continue;
            }
            let marker = format!("{represented_date}:{calendar_proof_id}");
            if ledger.index_date_advance_markers.get(&series)
                .is_some_and(|old| old.split(':').next() == Some(represented_date)) {
                continue;
            }
            let mut next = request.clone();
            next.request_id = new_request_id();
            next.required_end_ts = Some(represented_date_ts);
            next.state = RequestState::Queued;
            next.attempt = 0;
            next.progress_percent = 0;
            next.checkpoint = Checkpoint::default();
            next.error = None;
            next.restarted_from = Some(request.request_id.clone());
            next.created_at = now.clone();
            next.updated_at = now.clone();
            replacements.push((series, marker, next));
        }
        let count = replacements.len();
        for (series, marker, request) in replacements {
            ledger.index_date_advance_markers.insert(series, marker);
            ledger.requests.push(request);
        }
        if count > 0 {
            ledger.wake_pending = true;
            persist_locked(&self.path, &ledger)?;
        }
        Ok(count)
    }

    fn promotion_markers(&self) -> BTreeMap<String, String> {
        self.ledger.lock().unwrap().promotion_markers.clone()
    }

    fn mark_promotion_complete(&self, key: &str, date: &str) -> Result<()> {
        let mut ledger = self.ledger.lock().unwrap();
        if ledger
            .promotion_markers
            .get(key)
            .is_some_and(|value| value == date)
        {
            return Ok(());
        }
        ledger
            .promotion_markers
            .insert(key.to_string(), date.to_string());
        persist_locked(&self.path, &ledger)
    }

    /// BT #116: advance one durable slot per due window for every shared
    /// `index_kr`/`index_us` minute seed. A pause must leave both request state
    /// and markers untouched so collection resumes normally after the latch is
    /// cleared (D511).
    pub(crate) fn promote_index_minute_schedules(
        &self,
        now: chrono::DateTime<Utc>,
    ) -> Result<usize> {
        if crate::candle_store::collection_gate::automatic_collection_paused(&self.data_root) {
            return Ok(0);
        }
        let mut ledger = self.ledger.lock().unwrap();
        let mut due = Vec::new();
        for request in ledger.requests.iter() {
            if request.request_source != "seed_manifest"
                || !matches!(request.key.asset.as_str(), "index_kr" | "index_us")
                || !is_index_minute_timeframe(&request.key.timeframe)
            {
                continue;
            }
            let promote = match request.state {
                RequestState::New | RequestState::Completed => true,
                RequestState::Failed => request
                    .error
                    .as_ref()
                    .is_some_and(|error| error.resumable),
                RequestState::Queued
                | RequestState::Running
                | RequestState::Pausing
                | RequestState::Paused => false,
            };
            if !promote {
                continue;
            }
            let Some(slot) =
                due_index_minute_slot(&request.key.asset, &request.key.timeframe, now)
            else {
                continue;
            };
            let marker_key = index_minute_marker_key(&request.key);
            if ledger.promotion_markers.get(&marker_key) == Some(&slot) {
                continue;
            }
            due.push((request.request_id.clone(), marker_key, slot));
        }
        if due.is_empty() {
            return Ok(0);
        }
        let stamp = now.to_rfc3339();
        let mut promoted = 0;
        for (request_id, marker_key, slot) in due {
            let Some(request) = ledger
                .requests
                .iter_mut()
                .find(|request| request.request_id == request_id)
            else {
                continue;
            };
            if matches!(request.key.asset.as_str(), "index_kr")
                || request.state == RequestState::New
                || request.state == RequestState::Completed
            {
                request.checkpoint.cursor.clear();
            }
            request.state = RequestState::Queued;
            request.error = None;
            request.progress_percent = 0;
            request.updated_at = stamp.clone();
            ledger.promotion_markers.insert(marker_key, slot);
            promoted += 1;
        }
        if promoted == 0 {
            return Ok(0);
        }
        ledger.wake_pending = true;
        persist_locked(&self.path, &ledger)?;
        Ok(promoted)
    }

    fn transition(
        &self,
        scope: &ControlScope,
        mut change: impl FnMut(&mut IngestionRequest) -> bool,
    ) -> Result<usize> {
        let mut ledger = self.ledger.lock().unwrap();
        let mut count = 0;
        for request in ledger
            .requests
            .iter_mut()
            .filter(|item| scope.matches(item))
        {
            if change(request) {
                request.updated_at = Utc::now().to_rfc3339();
                count += 1;
            }
        }
        if count > 0
            && ledger
                .requests
                .iter()
                .any(|request| request.state == RequestState::Queued)
        {
            ledger.wake_pending = true;
        }
        persist_locked(&self.path, &ledger)?;
        Ok(count)
    }

    #[cfg(test)]
    pub fn dispatch_next(&self) -> Result<Option<IngestionRequest>> {
        self.dispatch_next_at(Utc::now())
    }

    #[cfg(test)]
    fn dispatch_next_at(&self, _now: chrono::DateTime<Utc>) -> Result<Option<IngestionRequest>> {
        self.dispatch_for_requests(None)
    }

    fn dispatch_for_requests(&self, manual: Option<&BTreeSet<String>>) -> Result<Option<IngestionRequest>> {
        // BT #126: the supply veto reads the canonical store (candle_wal I/O), so
        // it is evaluated with no lock held. Verdicts are local to this call and
        // every state check is repeated under the locks before the reservation.
        let mut vetoed = BTreeSet::<String>::new();
        let mut cleared = BTreeSet::<String>::new();
        loop {
            // Registration and retirement acquire the targets lock before the ledger.
            let _targets = crate::collection_targets::lock()?;
            let mut ledger = self.ledger.lock().unwrap();
            let paused = crate::candle_store::collection_gate::paused(&self.data_root)
                || (manual.is_none() && crate::candle_store::collection_gate::maintenance_requested(&self.data_root));
            let admission = |request: &IngestionRequest| {
                if vetoed.contains(&request.request_id) {
                    return Admission::No;
                }
                match self.request_admission_locked(&ledger, request, manual, paused) {
                    Admission::NeedsVeto if cleared.contains(&request.request_id) => Admission::Yes,
                    other => other,
                }
            };
            let start = ledger
                .last_dispatched_asset
                .as_deref()
                .and_then(|asset| DISPATCH_ASSET_ORDER.iter().position(|item| *item == asset))
                .map_or(0, |index| (index + 1) % DISPATCH_ASSET_ORDER.len());
            let selected_asset = (0..DISPATCH_ASSET_ORDER.len())
                .map(|offset| DISPATCH_ASSET_ORDER[(start + offset) % DISPATCH_ASSET_ORDER.len()])
                .find(|asset| {
                    ledger
                        .requests
                        .iter()
                        .any(|request| request.key.asset == *asset && admission(request) != Admission::No)
                });
            let Some(selected_asset) = selected_asset else {
                if ledger.wake_pending && !ledger.requests.iter().any(|r| r.state == RequestState::Queued) {
                    ledger.wake_pending = false;
                    persist_locked(&self.path, &ledger)?;
                }
                return Ok(None);
            };
            let (request_index, verdict) = ledger
                .requests
                .iter()
                .enumerate()
                .find_map(|(index, request)| {
                    (request.key.asset == selected_asset)
                        .then(|| (index, admission(request)))
                        .filter(|(_, verdict)| *verdict != Admission::No)
                })
                .expect("selected dispatch asset must own a queued request");
            if verdict == Admission::NeedsVeto {
                let candidate = ledger.requests[request_index].clone();
                drop(ledger);
                drop(_targets);
                if self.supply_veto(&candidate).is_some() {
                    vetoed.insert(candidate.request_id);
                } else {
                    cleared.insert(candidate.request_id);
                }
                continue;
            }
            let request = &mut ledger.requests[request_index];
            request.state = RequestState::Running;
            request.attempt += 1;
            request.updated_at = Utc::now().to_rfc3339();
            let out = request.clone();
            ledger.last_dispatched_asset = Some(selected_asset.to_string());
            ledger.wake_pending = ledger.requests.iter().any(|request| request.state == RequestState::Queued);
            persist_locked(&self.path, &ledger)?;
            return Ok(Some(out));
        }
    }

    /// Persist the provider response's write result and cursor in one ledger
    /// replacement. If pause was requested while the call was in flight, this
    /// is the only place where `pausing -> paused` occurs.
    pub fn checkpoint(
        &self,
        request_id: &str,
        checkpoint: Checkpoint,
        progress_percent: u8,
        complete: bool,
    ) -> Result<RequestState> {
        let mut ledger = self.ledger.lock().unwrap();
        let request = ledger
            .requests
            .iter_mut()
            .find(|item| item.request_id == request_id)
            .ok_or_else(|| anyhow!("unknown ingestion request"))?;
        // 실행 중에 빼기로 은퇴했다 — 늦은 결과는 은퇴를 되돌리지 않는다(기록된 행은 남는다).
        if is_target_removed(request) {
            return Ok(RequestState::Failed);
        }
        if !matches!(request.state, RequestState::Running | RequestState::Pausing) {
            return Err(anyhow!("checkpoint is invalid from {:?}", request.state));
        }
        request.checkpoint = checkpoint;
        request.progress_percent = progress_percent.min(100);
        request.state = if request.state == RequestState::Pausing {
            RequestState::Paused
        } else if complete {
            request.progress_percent = 100;
            RequestState::Completed
        } else {
            RequestState::Queued
        };
        request.updated_at = Utc::now().to_rfc3339();
        let completed_key = if complete && (request.source.starts_with("kis:") || request.key.asset == "equity_us" && request.source.starts_with("ls:"))
            && (!staged_krx_period(&request.key) || request.state == RequestState::Completed) {
            Some(request.key.clone())
        } else { None };
        let state = request.state;
        if state == RequestState::Queued {
            ledger.wake_pending = true;
        }
        if let Some(job)=ledger.badrow_jobs.get_mut(request_id) {job.pending=None;}
        persist_locked(&self.path, &ledger)?;
        if let Some(key) = completed_key {
            let path = if key.asset == "equity_kr" {
                Path::new(&self.data_root).join("candle-store").join(&key.market).join(&key.timeframe).join(format!("{}.csv", key.symbol))
            } else if key.asset == "equity_us" { equity_us_store_path(&self.data_root, &key, &key.symbol)? } else if key.asset == "index_kr" { store_path(&self.data_root, &key, "")? } else { return Ok(state) };
            let coordinate = crate::candle_wal::coordinate(&self.data_root, &path)?;
            crate::candle_store::period_reset::finish_receiving(&self.data_root, &coordinate)?;
            if staged_krx_period(&key) {
                let staging = Path::new(&self.data_root).join("candle-ingestion/staging")
                    .join(format!("{request_id}.csv"));
                match std::fs::remove_file(&staging) {
                    Ok(()) => crate::backfill_util::sync_parent(&staging)?,
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => {},
                    Err(error) => return Err(error.into()),
                }
                let labels=crate::provider_bad_rows::ingestion::labels_path(&self.data_root,request_id)?;
                if labels.try_exists()? {std::fs::remove_file(&labels)?;crate::backfill_util::sync_parent(&labels)?;}
            }
        }
        Ok(state)
    }

    pub fn fail(
        &self,
        request_id: &str,
        stage: &str,
        error_class: &str,
        message: &str,
        resumable: bool,
    ) -> Result<()> {
        let mut ledger = self.ledger.lock().unwrap();
        let request = ledger
            .requests
            .iter_mut()
            .find(|item| item.request_id == request_id)
            .ok_or_else(|| anyhow!("unknown ingestion request"))?;
        // 실행 중에 빼기로 은퇴한 요청의 늦은 실패가 은퇴 등급을 덮으면 중복 판정에
        // 다시 걸려 재추가가 새 요청을 못 만든다 — 은퇴를 유지한다.
        if is_target_removed(request) {
            return Ok(());
        }
        request.state = RequestState::Failed;
        request.updated_at = Utc::now().to_rfc3339();
        request.error = Some(error_dto(
            request,
            stage,
            error_class,
            &redact_error(message),
            resumable,
        ));
        persist_locked(&self.path, &ledger)
    }

    // Only coordinate queue retirement holds the ledger mutex; copying, fsync,
    // WAL recovery and projection run without it. No stale disk image is loaded.
    pub(crate) fn reset_periods(&self, id: &str, coordinates: &[String], expected: &BTreeMap<String, Option<String>>) -> Result<()> {
        crate::candle_store::period_reset::reset_bound_steps_live(
            &self.data_root, id, coordinates, Some(expected), Some(self), |_| Ok(()))
    }

    pub(crate) fn retire_period_requests(&self, coordinate: &str) -> Result<()> {
        let mut ledger = self.ledger.lock().unwrap();
        retire_period_requests(&self.data_root, coordinate, &mut ledger)?;
        persist_locked(&self.path, &ledger)
    }

    /// 빼기(PLAN-v0.3 §3.2): `keep(symbol)` 이 거짓인 `asset` 요청을 상태와 무관하게
    /// `target_removed` 로 은퇴시킨다(실패·재개 불가, 이력 보존, 중복 판정 제외 — 다시
    /// 추가하면 새 요청). 이미 은퇴한 요청은 그대로 둔다. 실행 중 요청은 늦은 체크포인트·
    /// 실패가 은퇴를 덮지 않는다(`checkpoint`·`fail`).
    pub(crate) fn retire_target_removed(
        &self,
        asset: &str,
        keep: impl Fn(&str) -> bool,
    ) -> Result<usize> {
        let mut ledger = self.ledger.lock().unwrap();
        let jobs = ledger.badrow_jobs.clone();
        let now = Utc::now().to_rfc3339();
        let mut count = 0;
        for request in ledger.requests.iter_mut().filter(|request| {
            request.key.asset == asset && !is_retired(request) && !keep(&request.key.symbol)
                && !explicit_request(request, &jobs)
        }) {
            request.error = Some(error_dto(
                request,
                "collection_target",
                TARGET_REMOVED,
                "removed from collection targets: re-adding creates a new request",
                false,
            ));
            request.state = RequestState::Failed;
            request.updated_at = now.clone();
            count += 1;
        }
        if count > 0 {
            persist_locked(&self.path, &ledger)?;
        }
        Ok(count)
    }

    pub fn snapshot(&self) -> Vec<IngestionRequest> {
        self.ledger.lock().unwrap().requests.clone()
    }

    pub(crate) fn observation_requests(
        &self,
    ) -> std::result::Result<Vec<IngestionRequest>, crate::ingestion_observability::Failure> {
        crate::ingestion_observability::bounded_requests(&self.ledger.lock().unwrap().requests)
    }

    fn wake_pending(&self) -> bool {
        self.ledger.lock().unwrap().wake_pending
    }

    #[cfg(test)]
    fn claim_pending_wake(&self) -> Result<bool> {
        self.claim_wake_for_requests(None)
    }

    /// Called with the targets and request-ledger locks held. Pure in-memory
    /// policy: the canonical-store supply veto is reported as `NeedsVeto` and
    /// must be evaluated by the caller with both locks released.
    fn request_admission_locked(
        &self,
        ledger: &Ledger,
        request: &IngestionRequest,
        manual: Option<&BTreeSet<String>>,
        paused: bool,
    ) -> Admission {
        if request.state != RequestState::Queued
            || (paused && !manual.is_some_and(|ids| ids.contains(&request.request_id)))
        {
            return Admission::No;
        }
        if ledger.badrow_jobs.get(&request.request_id).is_some_and(|job| job.pending.is_some()) {
            return Admission::Yes; // The response is durable and this dispatch only replays it.
        }
        if !minute_transport_admitted_locked(&self.data_root, &request.key, paused) {
            Admission::No
        } else if needs_supply_veto(request) {
            Admission::NeedsVeto
        } else {
            Admission::Yes
        }
    }

    /// Evaluates the supply veto. Must be called with no ingestion lock held.
    fn supply_veto(
        &self,
        request: &IngestionRequest,
    ) -> Option<&'static crate::provider_minute_cache::SupplyWindow> {
        #[cfg(test)]
        {
            let gate = {
                let mut slot = SUPPLY_VETO_GATE.lock().unwrap();
                if slot.as_ref().is_some_and(|gate| gate.root == self.data_root) {
                    slot.take()
                } else {
                    None
                }
            };
            if let Some(gate) = gate {
                let _ = gate.entered.send(());
                let (released, cvar) = &*gate.release;
                let mut released = released.lock().unwrap();
                while !*released {
                    released = cvar.wait(released).unwrap();
                }
            }
        }
        #[cfg(test)]
        {
            // The targets lock has no try-variant; probe it from another thread.
            let targets_free = {
                // Detached: if the lock were held it would only finish later.
                let (tx, rx) = std::sync::mpsc::channel();
                std::thread::spawn(move || {
                    let _ = tx.send(crate::collection_targets::lock().is_ok());
                });
                rx.recv_timeout(Duration::from_millis(500)).unwrap_or(false)
            };
            let unlocked = self.ledger.try_lock().is_ok() && targets_free;
            SUPPLY_VETO_PROBES.lock().unwrap().push((
                self.data_root.clone(),
                std::thread::current().id(),
                unlocked,
            ));
        }
        request_supply_veto(&self.data_root, request)
    }

    fn has_dispatchable_requests(&self, manual: Option<&BTreeSet<String>>) -> Result<bool> {
        let mut candidates = vec![];
        {
            let _targets = crate::collection_targets::lock()?;
            let ledger = self.ledger.lock().unwrap();
            let paused = crate::candle_store::collection_gate::paused(&self.data_root)
                || (manual.is_none() && crate::candle_store::collection_gate::maintenance_requested(&self.data_root));
            for request in &ledger.requests {
                match self.request_admission_locked(&ledger, request, manual, paused) {
                    Admission::Yes => return Ok(true),
                    Admission::NeedsVeto => candidates.push(request.clone()),
                    Admission::No => {}
                }
            }
        }
        Ok(candidates.iter().any(|request| self.supply_veto(request).is_none()))
    }

    fn claim_wake_for_requests(&self, manual: Option<&BTreeSet<String>>) -> Result<bool> {
        let pending = self.has_dispatchable_requests(manual)?;
        if pending {
            let _targets = crate::collection_targets::lock()?;
            let mut ledger = self.ledger.lock().unwrap();
            if ledger.wake_pending {
                ledger.wake_pending = false;
                persist_locked(&self.path, &ledger)?;
            }
        }
        Ok(pending)
    }

    fn defer_minute_dispatch(&self, dispatched: &IngestionRequest) -> Result<()> {
        let mut ledger = self.ledger.lock().unwrap();
        let request = ledger.requests.iter_mut().find(|request| {
            request.request_id == dispatched.request_id && request.attempt == dispatched.attempt
        }).context("minute dispatch changed before policy recheck")?;
        match request.state {
            RequestState::Running => request.state = RequestState::Queued,
            RequestState::Pausing => request.state = RequestState::Paused,
            _ => return Ok(()),
        }
        // Only the dispatch reservation was consumed. No provider call ran.
        request.attempt = request.attempt.saturating_sub(1);
        request.updated_at = Utc::now().to_rfc3339();
        let requeued = request.state == RequestState::Queued;
        ledger.wake_pending |= requeued;
        persist_locked(&self.path, &ledger)
    }

    fn mark_pending_wake(&self) -> Result<()> {
        let mut ledger = self.ledger.lock().unwrap();
        if ledger.wake_pending {
            return Ok(());
        }
        ledger.wake_pending = true;
        persist_locked(&self.path, &ledger)
    }

    fn snapshot_scope(&self, scope: &ControlScope) -> Vec<IngestionRequest> {
        self.ledger
            .lock()
            .unwrap()
            .requests
            .iter()
            .filter(|request| scope.matches(request))
            .cloned()
            .collect()
    }

    fn data_root(&self) -> &str {
        &self.data_root
    }
}

/// 빼기 은퇴 등급(PLAN-v0.3 §3.2).
pub(crate) const TARGET_REMOVED: &str = "target_removed";

fn is_target_removed(request: &IngestionRequest) -> bool {
    request
        .error
        .as_ref()
        .is_some_and(|error| error.error_class == TARGET_REMOVED)
}

/// 은퇴한 요청(U30 기간 초기화·빼기) — 중복 판정에서 빠져 같은 키의 다음 등록이 새 요청이 된다.
pub(crate) fn is_retired(request: &IngestionRequest) -> bool {
    request.error.as_ref().is_some_and(|error| {
        error.error_class == "period_reset_retired" || error.error_class == TARGET_REMOVED
    })
}

fn error_dto(
    request: &IngestionRequest,
    stage: &str,
    error_class: &str,
    message: &str,
    resumable: bool,
) -> IngestionError {
    IngestionError {
        request_id: request.request_id.clone(),
        asset: request.key.asset.clone(),
        symbol: request.key.symbol.clone(),
        timeframe: request.key.timeframe.clone(),
        source: request.source.clone(),
        stage: stage.to_string(),
        error_class: error_class.to_string(),
        message: redact_error(message),
        attempt: request.attempt,
        stopped_at: Utc::now().to_rfc3339(),
        resumable,
        checkpoint: request.checkpoint.clone(),
    }
}

fn redact_error(message: &str) -> String {
    let mut text = message.chars().take(500).collect::<String>();
    for marker in ["Bearer ", "appsecret=", "authorization="] {
        while let Some(start) = text.to_ascii_lowercase().find(&marker.to_ascii_lowercase()) {
            let value_start = start + marker.len();
            let end = text[value_start..]
                .find(char::is_whitespace)
                .map(|offset| value_start + offset)
                .unwrap_or(text.len());
            text.replace_range(start..end, "[REDACTED]");
        }
    }
    text
}

fn new_request_id() -> String {
    let nanos = Utc::now().timestamp_nanos_opt().unwrap_or_default();
    let sequence = REQUEST_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    format!("ing-{nanos}-{sequence}")
}

/// U30 invalidates exactly one physical coordinate's queue/staging. Attempts
/// remain audit history; old requests become non-resumable, never new work.
pub(crate) fn reset_period_requests(root: &str, coordinate: &str) -> Result<()> {
    crate::candle_store::period_reset::validate_settlement_coordinate(coordinate)?;
    let path = Path::new(root).join("candle-ingestion/requests.json");
    let bytes = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e.into()),
    };
    let mut ledger: Ledger = serde_json::from_slice(&bytes)?;
    retire_period_requests(root, coordinate, &mut ledger)?;
    persist_locked(&path, &ledger)
}
fn retire_period_requests(root: &str, coordinate: &str, ledger: &mut Ledger) -> Result<()> {
    crate::candle_store::period_reset::validate_settlement_coordinate(coordinate)?;
    let key = crate::data_integrity_ledger::wal_ingestion_key(root, coordinate)?;
    for request in &mut ledger.requests {
        if request.key.asset != key.asset || request.key.market != key.market || request.key.timeframe != key.timeframe
            || (request.key.symbol != key.symbol && request.checkpoint.resolved_symbol != key.symbol) { continue; }
        let staging = Path::new(root).join("candle-ingestion/staging").join(format!("{}.csv", request.request_id));
        anyhow::ensure!(!request.request_id.contains('/') && !request.request_id.contains(".."), "invalid reset staging ID");
        if staging.try_exists()? {
            std::fs::remove_file(&staging)?;
            crate::backfill_util::sync_parent(&staging)?;
        }
        request.state = RequestState::Failed;
        request.progress_percent = 0;
        request.checkpoint = Checkpoint::default();
        request.error = Some(IngestionError {
            request_id: request.request_id.clone(), asset: key.asset.clone(), symbol: key.symbol.clone(),
            timeframe: key.timeframe.clone(), source: request.source.clone(), stage: "period_reset".into(),
            error_class: "period_reset_retired".into(), message: "U30 reset: new KIS request required".into(),
            attempt: request.attempt, stopped_at: Utc::now().to_rfc3339(), resumable: false, checkpoint: Checkpoint::default(),
        });
    }
    Ok(())
}

fn persist_locked(path: &Path, ledger: &Ledger) -> Result<()> {
    let body = serde_json::to_string_pretty(ledger).context("serialize ingestion ledger")? + "\n";
    crate::backfill_util::write_atomic(path, &body)
}

pub fn store_path(data_root: &str, key: &IngestionKey, resolved_symbol: &str) -> Result<PathBuf> {
    let symbol = if resolved_symbol.trim().is_empty() {
        &key.symbol
    } else {
        resolved_symbol
    };
    for value in [&key.asset, &key.market, &key.timeframe, symbol] {
        if value.is_empty()
            || value.contains("..")
            || !value.bytes().all(|byte| {
                byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'@' | b'.')
            })
        {
            return Err(anyhow!("unsafe candle ingestion key component"));
        }
    }
    let family = match key.asset.as_str() {
        "index_kr" | "index_us" => "index",
        "derivative_kr" | "derivative_overseas" => "derivatives",
        "bond_security" | "bond_yield_indicator" => "bonds",
        _ => return Err(anyhow!("asset uses a dedicated equity writer")),
    };
    let mut path = Path::new(data_root).join("candle-store").join(family);
    if family == "bonds" {
        path = path.join(&key.asset);
    }
    Ok(path
        .join(&key.market)
        .join(&key.timeframe)
        .join(format!("{symbol}.csv")))
}

/// US equity physical path. A resolved `physical_id` never falls back to the
/// legacy `{symbol}.csv` coordinate.
fn equity_us_store_path(
    data_root: &str,
    key: &IngestionKey,
    symbol: &str,
) -> Result<PathBuf> {
    if let Some(physical_id) = key.physical_id.as_deref() {
        let security_key: crate::us_ticker_identity::UsSecurityKey = physical_id
            .parse()
            .context("invalid ingestion physical_id")?;
        return crate::us_ticker_identity::coords::by_id_csv_path(
            data_root,
            &normalize_timeframe(&key.timeframe),
            &security_key,
        );
    }
    if matches!(
        crate::us_ticker_identity::coords::detect_layout(data_root)?,
        crate::us_ticker_identity::coords::UsStoreLayout::ByIdV1 { .. }
            | crate::us_ticker_identity::coords::UsStoreLayout::Empty
    ) {
        // A `by-id` store (and an empty store on its way to `by-id`) has no
        // legacy coordinate to fall back to. Refusing here keeps an
        // unresolvable identity from writing `{symbol}.csv`. This path is also
        // used by read-only audits, so it never initializes the layout.
        return Err(anyhow!(
            "equity_us ingestion key lacks a physical_id under us_by_id_v1"
        ));
    }
    Ok(Path::new(data_root)
        .join("candle-store/us")
        .join(&key.timeframe)
        .join(format!("{symbol}.csv")))
}

fn validate_registration_key(key: &IngestionKey) -> Result<()> {
    let assets = [
        "equity_kr",
        "equity_us",
        "index_kr",
        "index_us",
        "derivative_kr",
        "derivative_overseas",
        "bond_security",
        "bond_yield_indicator",
    ];
    if !assets.contains(&key.asset.as_str()) {
        return Err(anyhow!("unsupported candle asset"));
    }
    for value in [&key.market, &key.symbol, &key.timeframe] {
        if value.is_empty()
            || value.contains("..")
            || !value.bytes().all(|byte| {
                byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'@' | b'.')
            })
        {
            return Err(anyhow!("unsafe registration component"));
        }
    }
    if key.asset == "equity_kr" && (!matches!(key.market.as_str(),"krx"|"nxt"|"unified"|"J"|"NX"|"UN")
        || key.symbol.len()!=6 || !key.symbol.bytes().all(|b|b.is_ascii_alphanumeric())) {
        return Err(anyhow!("asset/market/symbol mismatch: KR equity requires a KR venue and six ASCII alphanumeric characters"));
    }
    if key.asset == "equity_us" && matches!(key.market.as_str(), "krx"|"nxt"|"unified"|"J"|"NX"|"UN") {
        return Err(anyhow!("asset/market/symbol mismatch: US equity cannot use a domestic venue"));
    }
    if let Some(physical_id) = key.physical_id.as_deref() {
        physical_id
            .parse::<crate::us_ticker_identity::UsSecurityKey>()
            .map_err(|_| anyhow!("invalid registration physical_id"))?;
    }
    if key.asset.starts_with("bond_") && key.timeframe != "D" {
        return Err(anyhow!("bond candles support daily timeframe only"));
    }
    Ok(())
}

/// P1 (2026-10-22): bond-yield indicators were collected only through the Toss
/// market-indicator chart. The candle project holds no Toss credential and Toss
/// is outside its broker direct-call allow-list, so the provider is explicitly
/// unavailable: registration and fetch fail with this reason; stored rows stay
/// readable.
pub(crate) const BOND_YIELD_PROVIDER_UNAVAILABLE: &str =
    "bond_yield_indicator provider unavailable: no direct-call broker in the candle project";

fn provider_for(key: &IngestionKey) -> Result<&'static str> {
    Ok(match key.asset.as_str() {
        "equity_kr" => "kis:FHKST03010100,FHKST03010230",
        "equity_us" => "ls:g3204,g3203",
        "index_kr" => "kis:FHKUP03500100,FHKUP03500200",
        "index_us" => "ls:t3518",
        "derivative_kr" => "ls:t9943,t8465,t8466",
        "derivative_overseas" => "ls:o3103,o3108",
        "bond_security" => "kis:FHKBJ773701C0",
        "bond_yield_indicator" => return Err(anyhow!(BOND_YIELD_PROVIDER_UNAVAILABLE)),
        _ => return Err(anyhow!("unsupported candle asset")),
    })
}

// Request provenance protects retained demand from target retirement only.
// It never authorizes a paused execution.
fn explicit_request(request: &IngestionRequest, jobs: &BTreeMap<String, crate::provider_bad_rows::recheck::Job>) -> bool {
    matches!(request.request_source.as_str(), "user_registration" | "integrity_recollection")
        || (request.request_source == "consumer_store_miss"
            && matches!(request.key.asset.as_str(), "equity_kr" | "equity_us"))
        || (request.request_source == "provider_bad_row_refetch"
            && jobs.get(&request.request_id).is_some_and(|job| !job.automatic))
}

fn equity_minute_market(key: &IngestionKey) -> Option<crate::collection_targets::Market> {
    crate::candle_store::minute_ncnt(&key.timeframe)?;
    crate::collection_targets::Market::from_equity_asset(&key.asset)
}

fn minute_transport_admitted_locked(root: &str, key: &IngestionKey, paused: bool) -> bool {
    equity_minute_market(key).is_none_or(|market| {
        !paused && crate::collection_targets::evaluate_minute_leg_locked(root, market, &key.symbol, &key.timeframe)
            == crate::collection_targets::MinuteLegDecision::Admitted
    })
}

#[derive(Debug, Error)]
#[error("minute_collection_not_admitted")]
struct MinuteDispatchHeld;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Admission {
    No,
    Yes,
    NeedsVeto,
}

/// Only these requests can reach the canonical store in `request_supply_veto`.
fn needs_supply_veto(request: &IngestionRequest) -> bool {
    request.key.asset == "equity_us"
        && request.key.timeframe == "1m"
        && request.source == "ls:g3204,g3203"
}

/// BT #126 test gate: the next veto for `root` announces itself and blocks until released.
#[cfg(test)]
struct SupplyVetoGate {
    root: String,
    entered: std::sync::mpsc::Sender<()>,
    release: Arc<(std::sync::Mutex<bool>, std::sync::Condvar)>,
}
#[cfg(test)]
static SUPPLY_VETO_GATE: std::sync::Mutex<Option<SupplyVetoGate>> = std::sync::Mutex::new(None);
/// BT #126 test probe: `(data_root, thread, no ingestion lock held)` per veto.
#[cfg(test)]
static SUPPLY_VETO_PROBES: std::sync::Mutex<Vec<(String, std::thread::ThreadId, bool)>> =
    std::sync::Mutex::new(Vec::new());

/// A durable request retains its queue row, checkpoint, and expected range.
/// Only an exact g3203 one-minute request wholly inside a sampled window is
/// withheld. The next dispatch evaluates the current policy revision again.
fn request_supply_veto(
    data_root: &str,
    request: &IngestionRequest,
) -> Option<&'static crate::provider_minute_cache::SupplyWindow> {
    if request.key.asset != "equity_us"
        || request.key.timeframe != "1m"
        || request.source != "ls:g3204,g3203"
    {
        return None;
    }
    let (Some(start), Some(end_inclusive)) = (request.required_start_ts, request.required_end_ts)
    else {
        return None;
    };
    let end_exclusive = end_inclusive.checked_add(60)?;
    let et_date = chrono::DateTime::<Utc>::from_timestamp(start, 0)?
        .with_timezone(&New_York)
        .format("%Y-%m-%d")
        .to_string();
    let window = crate::provider_minute_cache::unavailable_window(
        "LS",
        "g3203",
        &request.key.symbol,
        "1m",
        &et_date,
        start,
        end_exclusive,
    )?;
    if request.checkpoint.rows_written > 0
        && request
            .checkpoint
            .last_timestamp
            .is_some_and(|ts| window.start_ts <= ts && ts < window.end_ts_exclusive)
    {
        return None;
    }
    // A vetoed request remains Queued, so its own checkpoint cannot observe
    // another writer. The canonical reader checks WAL readability and parses
    // the exact timestamp range; only an actual stored row releases the veto.
    if !crate::us_candle_store::read_range(
        data_root,
        "1m",
        &request.key.symbol,
        Some(window.start_ts),
        Some(window.end_ts_exclusive - 1),
    )
    .is_empty()
    {
        return None;
    }
    Some(window)
}

/// Shared non-equity writer. The file lock covers read/merge/validate/atomic
/// rename, so a monthly roll can only expose the old complete series or both
/// complete series; an alias is never overwritten by the new contract.
/// Writes through the single-writer permit, provenance attribution and the
/// atomic WAL merge (the same commit step as `stage_page_and_commit`), but
/// without cursor staging: received rows become canonical immediately.
pub async fn merge_write(
    data_root: &str,
    key: &IngestionKey,
    resolved_symbol: &str,
    source: &str,
    fresh: &[Candle],
) -> Result<usize> {
    let mut permit =
        crate::series_ledger_store::runtime_write_after_contention(data_root).await?;
    crate::candle_integrity::validate_or_quarantine(
        data_root,
        &format!(
            "{}/{}/{}/{}",
            key.asset, key.market, key.timeframe, resolved_symbol
        ),
        source,
        fresh,
    )?;
    let path = store_path(data_root, key, resolved_symbol)?;
    let lock = crate::backfill_util::file_lock(&path);
    let mode = if key.asset == "index_kr" && source.starts_with("kis:") {
        crate::candle_wal::MergeMode::KisAfterLegacy
    } else {
        crate::candle_wal::MergeMode::Upsert
    };
    let mut attributed_rows: Option<Vec<crate::candle_csv::Row>> = None;
    let mut retry_idx = 0usize;
    loop {
        let guard = lock.lock().await;
        let rows = match &attributed_rows {
            Some(rows) => rows.clone(),
            None => {
                let coordinate = crate::candle_wal::coordinate(data_root, &path)?;
                let normalized: Vec<_> = fresh
                    .iter()
                    .copied()
                    .map(|mut c| {
                        if crate::candle_store::minute_ncnt(&key.timeframe).is_none() {
                            c.ts = crate::candle_store::normalize_daily_ts(c.ts);
                        }
                        c
                    })
                    .collect();
                let rows = crate::candle_provenance::attribute(
                    data_root,
                    &coordinate,
                    &normalized,
                    &key.timeframe,
                )?;
                attributed_rows = Some(rows.clone());
                rows
            }
        };
        match crate::candle_wal::merge_runtime(
            &permit,
            data_root,
            &path,
            rows,
            &key.timeframe,
            mode,
        ) {
            Ok(count) => return Ok(count),
            Err(error)
                if crate::candle_wal::is_pre_commit_generation_busy(&error)
                    && retry_idx < crate::candle_wal::PRE_COMMIT_BUSY_BACKOFF_MS.len() =>
            {
                let delay_ms = crate::candle_wal::PRE_COMMIT_BUSY_BACKOFF_MS[retry_idx];
                retry_idx += 1;
                drop(guard);
                drop(permit);
                tokio::time::sleep(std::time::Duration::from_millis(delay_ms)).await;
                permit =
                    crate::series_ledger_store::runtime_write_after_contention(data_root).await?;
            }
            Err(error) => return Err(error),
        }
    }
}

fn staged_krx_period(key: &IngestionKey) -> bool {
    key.asset == "equity_kr" && key.market == "krx"
        && matches!(key.timeframe.as_str(), "W" | "M")
}

/// Persist a paged request outside the canonical tree and publish it only
/// after the provider has supplied an explicit terminal page. A failed or
/// interrupted request may leave a resumable staging file, never a partial
/// canonical series.
pub async fn stage_page_and_commit(
    data_root: &str,
    request_id: &str,
    key: &IngestionKey,
    resolved_symbol: &str,
    source: &str,
    fresh: &[Candle],
    complete: bool,
) -> Result<usize> {
    let equity_period = staged_krx_period(key);
    let _maintenance_writer = if equity_period {
        Some(crate::candle_store::collection_gate::writer(data_root)?)
    } else { None };
    let normalized_root;
    let data_root = if equity_period {
        validate_registration_key(key)?;
        anyhow::ensure!(key.symbol.len() == 6 && key.symbol.bytes().all(|b| b.is_ascii_alphanumeric())
            && resolved_symbol == key.symbol && source.starts_with("kis:"), "invalid KRX period staging identity");
        anyhow::ensure!(!request_id.is_empty() && request_id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'),
            "invalid KRX staging request ID");
        normalized_root = std::fs::canonicalize(data_root)?;
        normalized_root.to_str().context("non-UTF8 root")?
    } else { data_root };
    let permit = if equity_period {
        crate::series_ledger_store::runtime_write_after_contention(data_root).await?
    } else { crate::series_ledger_store::runtime_write(data_root)? };
    anyhow::ensure!(!equity_period || !crate::candle_store::is_ingestion_excluded(&key.symbol),
        "KRX period ingestion excluded; original preserved");
    let target = format!(
        "{}/{}/{}/{}",
        if equity_period { "equity" } else { &key.asset }, key.market, key.timeframe, resolved_symbol
    );
    crate::candle_integrity::validate_or_quarantine(data_root, &target, source, fresh)?;
    if equity_period {
        for mut proof in crate::candle_provenance::captured().into_iter().filter(|p|p.provider=="kis") {
            let page=crate::provider_bad_rows::ingestion::classify(data_root,request_id,
                &crate::provider_bad_rows::ingestion::Coordinate{market:"kr",venue:&key.market,session:"J",symbol:&key.symbol,period:&key.timeframe},
                &mut proof,None,|ts|Ok(Some(ts)),Utc::now(),true)?;
            anyhow::ensure!(!page.unknown_date,"provider_row_date_unknown: staging selection unverified");
            crate::provider_bad_rows::ingestion::stage_labels(data_root,request_id,&page.labels)?;
        }
    }
    let staging = Path::new(data_root)
        .join("candle-ingestion/staging")
        .join(format!("{request_id}.csv"));
    let lock = crate::backfill_util::file_lock(&staging);
    let _guard = lock.lock().await;
    // Global store_path deliberately continues rejecting equity assets.
    let path = if equity_period {
        Path::new(data_root).join("candle-store/krx").join(&key.timeframe)
            .join(format!("{}.csv", key.symbol))
    } else { store_path(data_root, key, resolved_symbol)? };
    let coordinate = crate::candle_wal::coordinate(data_root, &path)?;
    if equity_period {
        permit.check_coordinate(Path::new(data_root), &coordinate)?;
        anyhow::ensure!(canonical_readable_async(path.clone()).await?, "recovery_conflict: coordinate isolated");
    }
    let mut rows = crate::candle_csv::read_async(staging.clone()).await?
        .into_iter()
        .map(|r| (r.candle.ts, r))
        .collect::<BTreeMap<_, _>>();
    if equity_period {
        crate::candle_provenance::verify(data_root, &coordinate, &rows.values().cloned().collect::<Vec<_>>())?;
    }
    let normalized: Vec<_> = fresh
        .iter()
        .copied()
        .map(|mut c| {
            if crate::candle_store::minute_ncnt(&key.timeframe).is_none() {
                c.ts = crate::candle_store::normalize_daily_ts(c.ts);
            }
            c
        })
        .collect();
    for row in
        crate::candle_provenance::attribute(data_root, &coordinate, &normalized, &key.timeframe)?
    {
        if key.asset == "index_kr" && source.starts_with("kis:") {
            anyhow::ensure!(
                rows.values().all(|r| r.source == "kis"),
                "U16 legacy index staging requires from-scratch restart"
            );
            if let Some(old) = rows.get(&row.candle.ts) {
                if crate::candle_wal::overlap_close_differs(
                    &coordinate,
                    &key.timeframe,
                    old.candle.close,
                    row.candle.close,
                ) {
                    let bucket = chrono::DateTime::from_timestamp(row.candle.ts, 0)
                        .map(|at| at.date_naive().format("%Y-%m-%d").to_string());
                    return Err(crate::basis_change::mismatch(
                        "basis_mismatch: scale mismatch — 한투 재적재(U10) 필요",
                        bucket,
                        Some(old.candle.close),
                        Some(row.candle.close),
                    ));
                }
            }
        }
        rows.insert(row.candle.ts, row);
    }
    let staged: Vec<_> = rows.into_values().collect();
    if staged.is_empty() && !equity_period {
        return Ok(0);
    }
    crate::backfill_util::write_atomic(
        &staging,
        &staged
            .iter()
            .map(crate::candle_csv::Row::encode)
            .collect::<String>(),
    )?;
    if !complete {
        // The provider cursor can resume durable staging, but published-row
        // progress cannot precede the canonical rename in the final page WAL.
        return Ok(read_canonical_csv_async(path.clone()).await?.len());
    }
    // U30: select the latest supplied label across ALL pages before the WAL
    // compares incoming observations with protected canonical buckets. Keep the
    // selected Row/proof intact; raw evidence for both labels remains retained.
    let staged = if equity_period
    {
        let timeframe = crate::candle_expectations::Timeframe::parse(&key.timeframe)?;
        let labels_path = Path::new(data_root).join("candle-ingestion/staging")
            .join(format!("{request_id}.labels.json"));
        let original_labels = if labels_path.try_exists()? {
            Some(crate::provider_bad_rows::ingestion::selected_labels(data_root,request_id,&key.timeframe)?)
        } else { None };
        let mut seen = std::collections::BTreeSet::new();
        let mut selected = Vec::with_capacity(staged.len());
        for row in staged.into_iter().rev() {
            if row.source == "kis"
                && crate::candle_wal::krx_finality::archived(&key.timeframe, row.candle.ts)?
            {
                let date = chrono::DateTime::from_timestamp(row.candle.ts, 0)
                    .context("invalid staged period label")?.date_naive();
                let bucket = timeframe.label(date);
                if original_labels.as_ref().and_then(|m|m.get(&bucket))
                    .is_some_and(|(ts,bad)|*bad || *ts != row.candle.ts) { continue; }
                if !seen.insert(bucket) { continue; }
            }
            selected.push(row);
        }
        selected.reverse();
        selected
    } else { staged };
    if equity_period && staged.is_empty() {
        return Ok(read_canonical_csv_async(path.clone()).await?.len());
    }
    let lock = crate::backfill_util::file_lock(&path);
    let _canonical_guard = lock.lock().await;
    let committed = crate::candle_wal::merge_runtime(
        &permit,
        data_root,
        &path,
        staged,
        &key.timeframe,
        if equity_period || key.asset == "index_kr" && source.starts_with("kis:") {
            crate::candle_wal::MergeMode::KisAfterLegacy
        } else {
            crate::candle_wal::MergeMode::Upsert
        },
    )?;
    if equity_period {
        let labels=crate::provider_bad_rows::ingestion::staged_labels(data_root,request_id)?;
        crate::provider_bad_rows::settlement::normal_stored(data_root,&labels,request_id,&key.timeframe,Utc::now())?;
    }
    if !equity_period {
        std::fs::remove_file(&staging)?;
        crate::backfill_util::sync_parent(&staging)?;
    } // KRX W/M cleanup follows durable Completed checkpoint + reset settlement.
    Ok(committed)
}

#[cfg(test)]
fn read_csv(path: &Path) -> Result<Vec<Candle>> {
    Ok(crate::candle_csv::read(path)?
        .into_iter()
        .map(|row| row.candle)
        .collect())
}

pub async fn status_handler(State(state): State<Arc<EngineState>>) -> Json<Value> {
    let observability = crate::ingestion_observability::summary_handler(State(state.clone())).await;
    let service = state.candle_ingestion.clone();
    let data_root = state.data_root.clone();
    let filtered = tokio::task::spawn_blocking(move || -> Result<Vec<_>, ()> {
        let requests = service.snapshot();
        let mut visibility = crate::candle_trash::ObservationFilter::new(&data_root);
        let mut visible = Vec::new();
        for request in requests {
            match visibility.visible(&json!({"key":request.key})) {
                Ok(true)=>visible.push(request), Ok(false)=>{}, Err(_)=>return Err(())
            }
        }
        Ok(visible)
    }).await;
    let requests = match filtered {
        Ok(Ok(requests)) => requests,
        Ok(Err(())) => return Json(json!({"status":"unavailable","reason":"collection visibility unavailable","total":null})),
        Err(error) => return Json(json!({"error":error.to_string()})),
    };
    let mut coverage_by_request = BTreeMap::new();
    let mut coverage_rows_by_request = BTreeMap::new();
    let mut coverage_audit_errors: BTreeMap<String, String> = BTreeMap::new();
    // BT #124: canonical reads may wait on a same-coordinate commit (up to 2s);
    // keep them off the Tokio worker thread.
    let audit_root = state.data_root.clone();
    let audited = tokio::task::spawn_blocking(move || {
        let audits = requests
            .iter()
            .map(|request| coverage_audit(&audit_root, request))
            .collect::<Vec<_>>();
        (requests, audits)
    })
    .await;
    let (mut requests, audits) = match audited {
        Ok(pair) => pair,
        Err(error) => return Json(json!({"error":error.to_string()})),
    };
    for (request, audit) in requests.iter_mut().zip(audits) {
        match audit {
            Ok(audit) => {
                request.checkpoint.rows_written = audit.rows;
                request.checkpoint.last_timestamp = audit.last_timestamp;
                coverage_rows_by_request.insert(request.request_id.clone(), audit.rows);
                coverage_by_request.insert(request.request_id.clone(), json!(audit));
            }
            Err(error) => {
                // Corrupt/unreadable canonical store: never report it as an empty
                // 0-row store and keep the previously recorded checkpoint.
                let message = error.to_string();
                coverage_by_request.insert(request.request_id.clone(), json!({
                    "status": "unavailable",
                    "audit_error": message,
                    "rows": null,
                    "first_timestamp": null,
                    "last_timestamp": null,
                    "required_start_ts": request.required_start_ts,
                    "required_end_ts": request.required_end_ts,
                    "span_satisfied": null,
                    "provenance_complete": null,
                    "target_satisfied": null,
                }));
                coverage_audit_errors.insert(request.request_id.clone(), message);
            }
        }
    }
    let asset_classes = [
        "equity_kr",
        "equity_us",
        "index_kr",
        "index_us",
        "derivative_kr",
        "derivative_overseas",
        "bond_security",
        "bond_yield_indicator",
    ];
    let mut by_asset = BTreeMap::new();
    for asset in asset_classes {
        let selected = requests
            .iter()
            .filter(|request| request.key.asset == asset)
            .collect::<Vec<_>>();
        let mut counts = all_state_counts();
        for request in &selected {
            *counts
                .entry(format!("{:?}", request.state).to_ascii_lowercase())
                .or_insert(0usize) += 1;
        }
        let rows = selected
            .iter()
            .filter_map(|request| {
                coverage_rows_by_request
                    .get(&request.request_id)
                    .map(|rows| (canonical_coverage_key(request), *rows))
            })
            .collect::<BTreeMap<_, _>>()
            .into_values()
            .sum::<u64>();
        let terminal = selected
            .iter()
            .filter(|request| {
                matches!(
                    request.state,
                    RequestState::Completed | RequestState::Failed
                )
            })
            .count();
        let processing_rate = if selected.is_empty() {
            0
        } else {
            terminal * 100 / selected.len()
        };
        let listing = listing_coverage(&state.data_root, asset, &selected);
        by_asset.insert(
            asset,
            json!({
                "registrations": selected.len(),
                "states": counts,
                "rows_written": rows,
                "terminal": terminal,
                "processing_rate_percent": processing_rate,
                // Compatibility alias: this is no longer the mean of arbitrary
                // per-request progress numbers; it is terminal / total.
                "progress_percent": processing_rate,
                "listing_coverage": listing,
                "audit_error_count": selected
                    .iter()
                    .filter(|request| coverage_audit_errors.contains_key(&request.request_id))
                    .count(),
            }),
        );
    }
    let sources = requests
        .iter()
        .map(|request| request.source.clone())
        .collect::<BTreeSet<_>>();
    let queue_states = requests
        .iter()
        .fold(all_state_counts(), |mut counts, request| {
            *counts
                .entry(format!("{:?}", request.state).to_ascii_lowercase())
                .or_insert(0usize) += 1;
            counts
        });
    let terminal = requests
        .iter()
        .filter(|request| {
            matches!(
                request.state,
                RequestState::Completed | RequestState::Failed
            )
        })
        .count();
    let consumer_requests = requests
        .iter()
        .filter(|request| request.request_source == "consumer_store_miss")
        .collect::<Vec<_>>();
    let consumer_states =
        consumer_requests
            .iter()
            .fold(all_state_counts(), |mut counts, request| {
                *counts
                    .entry(format!("{:?}", request.state).to_ascii_lowercase())
                    .or_insert(0usize) += 1;
                counts
            });
    let consumer_terminal = consumer_requests
        .iter()
        .filter(|request| {
            matches!(
                request.state,
                RequestState::Completed | RequestState::Failed
            )
        })
        .count();
    let integrity_requests = requests
        .iter()
        .filter(|request| request.request_source == "integrity_recollection")
        .collect::<Vec<_>>();
    let integrity_states =
        integrity_requests
            .iter()
            .fold(all_state_counts(), |mut counts, request| {
                *counts
                    .entry(format!("{:?}", request.state).to_ascii_lowercase())
                    .or_insert(0usize) += 1;
                counts
            });
    let integrity_terminal = integrity_requests
        .iter()
        .filter(|request| {
            matches!(
                request.state,
                RequestState::Completed | RequestState::Failed
            )
        })
        .count();
    let root = state.data_root.clone();
    let maintenance = tokio::task::spawn_blocking(move || json!({
        "period_reset": crate::candle_store::period_reset::operator::summary(&root).unwrap_or_else(|e| json!({"error":e.to_string()})),
        "kis_reimport": crate::candle_store::kis_reimport::operator::summary(&root).unwrap_or_else(|e| json!({"error":e.to_string()})),
    })).await.unwrap_or_else(|e| json!({"error":e.to_string()}));
    Json(json!({
        "maintenance": maintenance,
        "schema_version": 3,
        "ingestion_observability": match observability { Ok(Json(summary)) => summary["ingestion_observability"].clone(), Err((_, Json(error))) => error },
        "asset_classes": by_asset,
        "queue": {
            "total": requests.len(),
            "states": queue_states,
            "terminal": terminal,
            "processing_rate_percent": if requests.is_empty() { 0 } else { terminal * 100 / requests.len() },
        },
        "consumer_store_miss_cohort": {
            "total": consumer_requests.len(),
            "states": consumer_states,
            "terminal": consumer_terminal,
            "complete": !consumer_requests.is_empty() && consumer_terminal == consumer_requests.len(),
            "terminal_complete": !consumer_requests.is_empty() && consumer_terminal == consumer_requests.len(),
            "coverage_complete": false,
            "coverage_state": "unavailable",
            "coverage_rate_percent": null,
            "reason": "expected_bucket_evidence_not_projected",
        },
        "integrity_recollection_cohort": {
            "total": integrity_requests.len(),
            "states": integrity_states,
            "terminal": integrity_terminal,
            "complete": !integrity_requests.is_empty() && integrity_terminal == integrity_requests.len(),
            "terminal_complete": !integrity_requests.is_empty() && integrity_terminal == integrity_requests.len(),
            "coverage_complete": false,
            "coverage_state": "unavailable",
            "coverage_rate_percent": null,
            "reason": "expected_bucket_evidence_not_projected",
            "dispatch_window": null,
            "window_open": true,
        },
        "registered_sources": sources,
        "coverage": coverage_by_request,
        "coverage_audit_errors": coverage_audit_errors,
        "requests": requests,
        "storage_admission_error": state.candle_ingestion.storage_admission_error(),
    }))
}

fn validate_operator_scope(scope: &ControlScope) -> Result<()> {
    if scope.request_source.is_some() {
        return Err(anyhow!("request_source is internal-only"));
    }
    let selected = usize::from(scope.all)
        + usize::from(scope.asset.is_some())
        + usize::from(scope.symbol.is_some())
        + usize::from(scope.request_id.is_some());
    if selected != 1 {
        return Err(anyhow!("exactly one control scope is required"));
    }
    for value in [
        scope.asset.as_deref(),
        scope.symbol.as_deref(),
        scope.request_id.as_deref(),
    ]
    .into_iter()
    .flatten()
    {
        if value.is_empty()
            || value.len() > 128
            || !value
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"-_.:".contains(&byte))
        {
            return Err(anyhow!("invalid control scope"));
        }
    }
    Ok(())
}

/// Internal-only S3 adapter. Authentication, challenge consumption, rate
/// limiting, and durable idempotency belong to the API gateway; this handler
/// owns no parallel state and delegates every transition to E-CTL.
pub async fn control_handler(
    State(state): State<Arc<EngineState>>,
    AxumPath(action): AxumPath<String>,
    Json(body): Json<ControlBody>,
) -> Result<(StatusCode, Json<Value>), (StatusCode, Json<Value>)> {
    if validate_operator_scope(&body.scope).is_err()
        || body.idempotency_key.len() < 8
        || body.idempotency_key.len() > 128
        || !body
            .idempotency_key
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"-_.:".contains(&byte))
    {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(json!({
                "error": {
                    "code": "invalid_control_request",
                    "category": "validation",
                    "message": "scope or idempotency key is invalid",
                    "resumable": false,
                }
            })),
        ));
    }

    let transition = match action.as_str() {
        "start" => state
            .candle_ingestion
            .start(&body.scope)
            .map(|count| (count, Vec::new(), count > 0)),
        "pause" => state
            .candle_ingestion
            .pause(&body.scope)
            .map(|count| (count, Vec::new(), false)),
        "resume" => state
            .candle_ingestion
            .resume(&body.scope)
            .map(|count| (count, Vec::new(), count > 0)),
        "restart" => state
            .candle_ingestion
            .restart(
                &body.scope,
                body.restart_mode.unwrap_or(RestartMode::Checkpoint),
            )
            .map(|ids| (ids.len(), ids, true)),
        _ => {
            return Err((
                StatusCode::NOT_FOUND,
                Json(json!({
                    "error": {
                        "code": "unknown_control_operation",
                        "category": "validation",
                        "message": "unsupported control operation",
                        "resumable": false,
                    }
                })),
            ));
        }
    };

    transition
        .map(|(affected, request_ids, wake_worker)| {
            if wake_worker || matches!(action.as_str(), "start" | "resume" | "restart") {
                let ids = if request_ids.is_empty() {
                    state.candle_ingestion.snapshot_scope(&body.scope).into_iter()
                        .filter(|r| r.state == RequestState::Queued).map(|r| r.request_id).collect()
                } else { request_ids.clone() };
                spawn_worker_for_requests(state, ids);
            }
            (
                StatusCode::OK,
                Json(json!({
                    "operation": action,
                    "affected": affected,
                    "request_ids": request_ids,
                    "state_authority": "e_ctl",
                })),
            )
        })
        .map_err(|_| {
            (
                StatusCode::SERVICE_UNAVAILABLE,
                Json(json!({
                    "error": {
                        "code": "control_persistence_failed",
                        "category": "storage",
                        "message": "E-CTL could not persist the transition",
                        "resumable": true,
                    }
                })),
            )
        })
}

fn canonical_coverage_key(request: &IngestionRequest) -> String {
    let resolved = if request.checkpoint.resolved_symbol.is_empty() {
        &request.key.symbol
    } else {
        &request.checkpoint.resolved_symbol
    };
    format!(
        "{}:{}:{}:{}:{}",
        request.key.asset, request.key.market, request.key.timeframe, request.key.symbol, resolved
    )
}

#[derive(Clone, Debug, Serialize)]
struct CoverageGap {
    from_ts: i64,
    to_ts: i64,
    seconds: i64,
}

#[derive(Clone, Debug, Default, Serialize)]
struct CoverageAudit {
    rows: u64,
    first_timestamp: Option<i64>,
    last_timestamp: Option<i64>,
    required_start_ts: Option<i64>,
    required_end_ts: Option<i64>,
    span_satisfied: bool,
    provenance_complete: bool,
    internal_gap_count: usize,
    internal_gaps: Vec<CoverageGap>,
    target_satisfied: bool,
    missing_ranges: Vec<CoverageGap>,
}

fn coverage_audit(data_root: &str, request: &IngestionRequest) -> Result<CoverageAudit> {
    let resolved = if request.checkpoint.resolved_symbol.is_empty() {
        &request.key.symbol
    } else {
        &request.checkpoint.resolved_symbol
    };
    let path = match request.key.asset.as_str() {
        "equity_kr" => Path::new(data_root)
            .join("candle-store")
            .join(&request.key.market)
            .join(&request.key.timeframe)
            .join(format!("{}.csv", request.key.symbol)),
        "equity_us" => match equity_us_store_path(data_root, &request.key, resolved) {
            Ok(path) => path,
            // Unresolved key (e.g. by_id_v1 without physical_id): read-only audit
            // of a store that cannot exist yet, not a corruption signal.
            Err(_) => return Ok(CoverageAudit::default()),
        },
        _ => match store_path(data_root, &request.key, resolved) {
            Ok(path) => path,
            // Unresolved future symbol: same as above, nothing to audit.
            Err(_) => return Ok(CoverageAudit::default()),
        },
    };
    // candle_csv::read maps a missing file to Ok(empty); any Err is real
    // corruption/conflict/I-O and must not be mistaken for an empty store.
    let stored = read_canonical_csv(&path)?;
    let coordinate = crate::candle_wal::coordinate(data_root, &path)?;
    let provenance_complete = !stored.is_empty()
        && stored
            .iter()
            .filter(|r| {
                request.required_start_ts.is_none_or(|ts| r.candle.ts >= ts)
                    && request.required_end_ts.is_none_or(|ts| r.candle.ts <= ts)
            })
            .all(|r| r.source != "legacy_unattributed")
        && crate::candle_provenance::verify(data_root, &coordinate, &stored).is_ok()
        && crate::candle_wal::is_committed(data_root, &coordinate)?;
    let rows = stored.into_iter().map(|r| r.candle).collect::<Vec<_>>();
    let first = rows.first().map(|row| row.ts);
    let last = rows.last().map(|row| row.ts);
    let covers_start = request
        .required_start_ts
        .is_none_or(|required| first.is_some_and(|actual| actual <= required));
    let covers_end = request
        .required_end_ts
        .is_none_or(|required| last.is_some_and(|actual| actual >= required));
    let label_unverified = request.key.asset == "equity_kr" && request.key.timeframe == "1m"
        && serde_json::from_str::<crate::candle_store::kis_pages::Cursor>(&request.checkpoint.cursor)
            .is_ok_and(|cursor| cursor.label_unverified);
    let span_satisfied = !rows.is_empty() && covers_start && covers_end;
    let mut missing_ranges = Vec::new();
    if let Some(required) = request.required_start_ts {
        if first.is_none_or(|actual| actual > required) {
            missing_ranges.push(CoverageGap {
                from_ts: required,
                to_ts: first.unwrap_or(request.required_end_ts.unwrap_or(required)),
                seconds: first.unwrap_or(required).saturating_sub(required),
            });
        }
    }
    if let Some(required) = request.required_end_ts {
        if last.is_none_or(|actual| actual < required) {
            missing_ranges.push(CoverageGap {
                from_ts: last.unwrap_or(request.required_start_ts.unwrap_or(required)),
                to_ts: required,
                seconds: required.saturating_sub(last.unwrap_or(required)),
            });
        }
    }
    let internal_gaps = internal_coverage_gaps(&rows, &request.key.timeframe);
    Ok(CoverageAudit {
        rows: rows.len() as u64,
        first_timestamp: first,
        last_timestamp: last,
        required_start_ts: request.required_start_ts,
        required_end_ts: request.required_end_ts,
        span_satisfied,
        provenance_complete,
        internal_gap_count: internal_gaps.len(),
        internal_gaps,
        // Internal gaps are deliberately a separate diagnostic. A no-trade minute
        // is not a missing provider row, so only the requested boundary span may
        // drive terminal completion without an exchange calendar/trade ledger.
        target_satisfied: span_satisfied && provenance_complete && !label_unverified,
        missing_ranges,
    })
}

#[cfg(test)]
pub(crate) static CANONICAL_READ_THREADS: std::sync::Mutex<Vec<(PathBuf, std::thread::ThreadId)>> =
    std::sync::Mutex::new(Vec::new());

#[cfg(test)]
pub(crate) static REGISTER_REQUIRED_THREADS: std::sync::Mutex<Vec<(String, std::thread::ThreadId)>> =
    std::sync::Mutex::new(Vec::new());

/// Consumer store-miss submission for `async` callers. `register_required` may
/// audit canonical files (a same-coordinate commit can make that wait up to 2s),
/// so it runs on the blocking pool. A failed join is the outer error.
pub(crate) async fn submit_store_miss_joined(
    service: Arc<CandleIngestionService>,
    key: crate::historical_reader::HistoricalKey,
    required_start_ts: Option<i64>,
    required_end_ts: Option<i64>,
) -> std::result::Result<
    std::result::Result<crate::historical_reader::BackfillRequest, crate::historical_reader::HistoricalReadError>,
    tokio::task::JoinError,
> {
    tokio::task::spawn_blocking(move || {
        crate::historical_reader::submit_store_miss(key, required_start_ts, required_end_ts, service.as_ref())
    })
    .await
}

/// Same as [`submit_store_miss_joined`] with a failed join reported as a
/// rejected request, for callers that only map the submit error to a message.
pub(crate) async fn submit_store_miss_async(
    service: Arc<CandleIngestionService>,
    key: crate::historical_reader::HistoricalKey,
    required_start_ts: Option<i64>,
    required_end_ts: Option<i64>,
) -> std::result::Result<crate::historical_reader::BackfillRequest, crate::historical_reader::HistoricalReadError> {
    submit_store_miss_joined(service, key, required_start_ts, required_end_ts)
        .await
        .unwrap_or_else(|error| {
            Err(crate::historical_reader::HistoricalReadError::RequestRejected(
                format!("store-miss task failed: {error}"),
            ))
        })
}

fn read_canonical_csv(path: &Path) -> Result<Vec<crate::candle_csv::Row>> {
    #[cfg(test)]
    CANONICAL_READ_THREADS
        .lock()
        .unwrap()
        .push((path.to_path_buf(), std::thread::current().id()));
    crate::candle_csv::read(path)
}

async fn read_canonical_csv_async(path: PathBuf) -> Result<Vec<crate::candle_csv::Row>> {
    tokio::task::spawn_blocking(move || read_canonical_csv(&path)).await?
}

fn canonical_readable(path: &Path) -> bool {
    #[cfg(test)]
    CANONICAL_READ_THREADS
        .lock()
        .unwrap()
        .push((path.to_path_buf(), std::thread::current().id()));
    crate::candle_wal::readable(path)
}

async fn canonical_readable_async(path: PathBuf) -> Result<bool> {
    Ok(tokio::task::spawn_blocking(move || canonical_readable(&path)).await?)
}

async fn coverage_audit_async(data_root: &str, request: &IngestionRequest) -> Result<CoverageAudit> {
    let (data_root, request) = (data_root.to_string(), request.clone());
    tokio::task::spawn_blocking(move || coverage_audit(&data_root, &request)).await?
}

pub(crate) async fn incremental_index_store_boundary_async(
    data_root: &str,
    request: &IngestionRequest,
) -> Result<Option<i64>> {
    let (data_root, request) = (data_root.to_string(), request.clone());
    tokio::task::spawn_blocking(move || incremental_index_store_boundary(&data_root, &request)).await?
}

async fn committed_represented_row_exists_async(
    data_root: &str,
    request: &IngestionRequest,
    resolved_symbol: &str,
) -> Result<bool> {
    let (data_root, request, symbol) = (data_root.to_string(), request.clone(), resolved_symbol.to_string());
    tokio::task::spawn_blocking(move || committed_represented_row_exists(&data_root, &request, &symbol)).await?
}

#[cfg(test)]
pub(crate) fn test_target_satisfied(root: &str, request: &IngestionRequest) -> bool {
    coverage_audit(root, request).expect("coverage_audit").target_satisfied
}

/// Existing tail boundary for a consumer-driven incremental index refresh.
/// This is intentionally unavailable for initial/deep seeds or a missing head:
/// in those cases meeting store_to does not prove the requested range complete.
pub(crate) fn incremental_index_store_boundary(
    data_root: &str,
    request: &IngestionRequest,
) -> Result<Option<i64>> {
    // BT #116: seed-manifest index minute series advance every trading day.
    // The canonical CSV tail is the only valid stopping point, so a non-empty
    // store supplies it; an empty store still walks the full seed depth.
    if request.request_source == "seed_manifest"
        && matches!(request.key.asset.as_str(), "index_kr" | "index_us")
        && request.key.timeframe.ends_with('m')
    {
        return Ok(coverage_audit(data_root, request)?.last_timestamp);
    }
    if request.request_source != "consumer_store_miss"
        || !matches!(request.key.asset.as_str(), "index_kr" | "index_us")
    {
        return Ok(None);
    }
    let audit = coverage_audit(data_root, request)?;
    let (Some(first), Some(last)) = (audit.first_timestamp, audit.last_timestamp) else {
        return Ok(None);
    };
    if request
        .required_start_ts
        .is_some_and(|required| first > required)
    {
        return Ok(None);
    }
    let finalization =
        index_period_finalization_provider_cursor(&request.checkpoint.cursor).is_some();
    let missing_tail = request
        .required_end_ts
        .is_some_and(|required| last < required);
    Ok((finalization || missing_tail).then_some(last))
}

fn internal_coverage_gaps(rows: &[Candle], timeframe: &str) -> Vec<CoverageGap> {
    let minute = timeframe
        .strip_suffix('m')
        .and_then(|raw| raw.parse::<i64>().ok())
        .filter(|value| *value > 0);
    let threshold = minute
        .map(|value| value * 60 * 2)
        .unwrap_or_else(|| match timeframe {
            "D" => 4 * 86_400,
            "W" => 11 * 86_400,
            "M" => 45 * 86_400,
            "Y" => 400 * 86_400,
            _ => i64::MAX,
        });
    rows.windows(2)
        .filter_map(|pair| {
            let from = pair[0].ts;
            let to = pair[1].ts;
            let seconds = to.saturating_sub(from);
            let same_utc_day = chrono::DateTime::from_timestamp(from, 0).map(|d| d.date_naive())
                == chrono::DateTime::from_timestamp(to, 0).map(|d| d.date_naive());
            let meaningful = if minute.is_some() {
                same_utc_day && seconds > threshold
            } else {
                seconds > threshold
            };
            meaningful.then_some(CoverageGap {
                from_ts: from,
                to_ts: to,
                seconds,
            })
        })
        .take(100)
        .collect()
}

fn all_state_counts() -> BTreeMap<String, usize> {
    [
        "new",
        "queued",
        "running",
        "pausing",
        "paused",
        "completed",
        "failed",
    ]
    .into_iter()
    .map(|state| (state.to_string(), 0))
    .collect()
}

fn listing_coverage(data_root: &str, asset: &str, requests: &[&IngestionRequest]) -> Value {
    fn percent(numerator: usize, denominator: usize) -> Value {
        numerator
            .checked_mul(100)
            .and_then(|scaled| scaled.checked_div(denominator))
            .map_or(Value::Null, |value| json!(value))
    }

    let distinct_symbols = requests
        .iter()
        .map(|request| request.key.symbol.as_str())
        .collect::<BTreeSet<_>>()
        .len();
    let registered_series = requests
        .iter()
        .map(|request| {
            (
                request.key.market.as_str(),
                request.key.symbol.as_str(),
                request.key.timeframe.as_str(),
            )
        })
        .collect::<BTreeSet<_>>()
        .len();
    let scopes = requests
        .iter()
        .map(|request| (request.key.market.as_str(), request.key.timeframe.as_str()))
        .collect::<BTreeSet<_>>();
    let (universe, source) = match asset {
        "equity_kr" => (
            crate::candle_store::load_symbols(data_root).len(),
            "shared/catalog/kr/symbols.json (KOSPI+KOSDAQ)",
        ),
        "equity_us" => (
            crate::us_candle_store::load_universe(data_root).len(),
            "shared/catalog/us/symbols.json (append-only 전체)",
        ),
        _ => (0, "요청 키 집합(비주식은 상장 universe 분모 없음)"),
    };
    let series_denominator = universe.saturating_mul(scopes.len());
    let by_market_timeframe = scopes
        .iter()
        .map(|(market, timeframe)| {
            let registered = requests
                .iter()
                .filter(|request| {
                    request.key.market.as_str() == *market
                        && request.key.timeframe.as_str() == *timeframe
                })
                .map(|request| request.key.symbol.as_str())
                .collect::<BTreeSet<_>>()
                .len();
            json!({
                "market": market,
                "timeframe": timeframe,
                "registered_symbols": registered,
                "universe_symbols": universe,
                "percent": percent(registered, universe),
            })
        })
        .collect::<Vec<_>>();
    json!({
        "registered_symbols": distinct_symbols,
        "registered_series": registered_series,
        "universe_symbols": universe,
        "series_denominator": series_denominator,
        "percent": percent(registered_series, series_denominator),
        "denominator_source": source,
        "dimensions": ["asset", "market", "timeframe"],
        "by_market_timeframe": by_market_timeframe,
    })
}

#[derive(Deserialize)]
pub struct RegistrationBody {
    asset: String,
    market: String,
    symbol: String,
    timeframe: String,
    required_start_ts: Option<i64>,
    required_end_ts: Option<i64>,
}

impl RegistrationBody {
    fn validate_required_range(&self, key: &IngestionKey) -> Result<Option<i64>> {
        let (start, end) = match (self.required_start_ts, self.required_end_ts) {
            (None, None) => return Ok(None), // Preserve legacy unbounded registration.
            (Some(start), Some(end)) if start > 0 && start <= end => (start, end),
            _ => return Err(anyhow!("registration requires a valid start/end pair")),
        };
        anyhow::ensure!(
            matches!(key.asset.as_str(), "equity_kr" | "index_kr" | "equity_us")
                && matches!(key.timeframe.as_str(), "W" | "M" | "Y"),
            "bounded registration requires supported W/M/Y"
        );
        let timeframe = crate::candle_expectations::Timeframe::parse(&key.timeframe)?;
        for ts in [start, end] {
            let date = chrono::DateTime::from_timestamp(ts, 0)
                .context("invalid registration date")?.date_naive();
            anyhow::ensure!(
                ts.rem_euclid(86_400) == 0 && timeframe.bounds(date)?.0 == date,
                "registration range must use UTC-midnight period-first-day labels"
            );
        }
        Ok(self.required_end_ts)
    }
}

/// 입구 판정 거부(수집 대상 아님·휴지통·확인 불가)는 409 와 사유로 돌려준다.
fn registration_error(error: anyhow::Error) -> (StatusCode, Json<Value>) {
    match crate::collection_targets::not_collected_reason(&error) {
        Some(reason) => (
            StatusCode::CONFLICT,
            Json(json!({"error": error.to_string(), "not_collected": reason})),
        ),
        None => (
            StatusCode::BAD_REQUEST,
            Json(json!({"error": error.to_string()})),
        ),
    }
}

pub async fn registration_handler(
    State(state): State<Arc<EngineState>>,
    Json(body): Json<RegistrationBody>,
) -> Result<(StatusCode, Json<Value>), (StatusCode, Json<Value>)> {
    let key = IngestionKey {
        asset: body.asset.trim().to_ascii_lowercase(),
        market: body.market.trim().to_ascii_lowercase(),
        symbol: body.symbol.trim().to_ascii_uppercase(),
        timeframe: normalize_timeframe(&body.timeframe),

        physical_id: None,
        identity_map_revision: None,};
    // BT #124: register_required may audit canonical files (a same-coordinate
    // commit can make that wait up to 2s); keep it off the Tokio worker thread.
    let registered = match body.validate_required_range(&key) {
        Ok(end) => {
            let service = state.candle_ingestion.clone();
            let start = body.required_start_ts;
            tokio::task::spawn_blocking(move || service.register_required(key, "user_registration", start, end))
                .await
                .map_err(|error| anyhow!("registration task failed: {error}"))
                .and_then(|result| result)
        }
        Err(error) => Err(error),
    };
    registered
        .and_then(|(request_id, duplicate)| {
            if !duplicate {
                state.candle_ingestion.start(&ControlScope {
                    request_id: Some(request_id.clone()),
                    ..ControlScope::default()
                })?;
            }
            spawn_worker_for_requests(state.clone(), vec![request_id.clone()]);
            Ok((request_id, duplicate))
        })
        .map(|(request_id, duplicate)| {
            (
                if duplicate {
                    StatusCode::OK
                } else {
                    StatusCode::CREATED
                },
                Json(json!({
                    "request_id": request_id,
                    "duplicate": duplicate,
                    "state": "queued",
                    "request_source": "user_registration",
                })),
            )
        })
        .map_err(registration_error)
}

#[derive(Deserialize)]
pub struct IntegrityRecollectionBody {
    asset: String,
    market: String,
    symbol: String,
    timeframe: String,
    required_start_date: String,
    required_end_date: String,
    missing_map_sha256: String,
}

fn integrity_date_timestamp(value: &str) -> Result<i64> {
    let date = NaiveDate::parse_from_str(value, "%Y%m%d")
        .with_context(|| format!("invalid integrity recollection date {value}"))?;
    Ok(date
        .and_hms_opt(0, 0, 0)
        .expect("valid date midnight")
        .and_utc()
        .timestamp())
}

/// Import one map-proven B recollection request without starting transport.
/// The scheduler below is the only automatic owner of its dispatch window.
pub async fn integrity_recollection_handler(
    State(state): State<Arc<EngineState>>,
    Json(body): Json<IntegrityRecollectionBody>,
) -> Result<(StatusCode, Json<Value>), (StatusCode, Json<Value>)> {
    let map_hash = body.missing_map_sha256.trim().to_ascii_lowercase();
    if map_hash.len() != 64 || !map_hash.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(json!({"error": "invalid missing-map SHA-256"})),
        ));
    }
    let key = IngestionKey {
        asset: body.asset.trim().to_ascii_lowercase(),
        market: body.market.trim().to_ascii_lowercase(),
        symbol: body.symbol.trim().to_ascii_uppercase(),
        timeframe: normalize_timeframe(&body.timeframe),

        physical_id: None,
        identity_map_revision: None,};
    let provider = provider_for(&key).map_err(|error| {
        (
            StatusCode::BAD_REQUEST,
            Json(json!({"error": error.to_string()})),
        )
    })?;
    if !(provider.starts_with("ls:")
        || matches!(key.asset.as_str(), "equity_kr" | "index_kr") && provider.starts_with("kis:"))
    {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(json!({"error": "B recollection permits assigned candle providers only"})),
        ));
    }
    if key.asset == "equity_us" && key.timeframe == "D" {
        return Err((
            StatusCode::CONFLICT,
            Json(json!({"error": "US equity D belongs to the F daily-prefilter pipeline"})),
        ));
    }
    let start = integrity_date_timestamp(body.required_start_date.trim()).map_err(|error| {
        (
            StatusCode::BAD_REQUEST,
            Json(json!({"error": error.to_string()})),
        )
    })?;
    let end = integrity_date_timestamp(body.required_end_date.trim()).map_err(|error| {
        (
            StatusCode::BAD_REQUEST,
            Json(json!({"error": error.to_string()})),
        )
    })?;
    if start > end {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(json!({"error": "integrity recollection start exceeds end"})),
        ));
    }
    let (request_id, duplicate) = {
        let service = state.candle_ingestion.clone();
        let key = key.clone();
        tokio::task::spawn_blocking(move || {
            service.register_required(key, "integrity_recollection", Some(start), Some(end))
        })
        .await
        .map_err(|error| anyhow!("registration task failed: {error}"))
        .and_then(|result| result)
        .map_err(registration_error)?
    };
    let receipt_path = Path::new(&state.data_root)
        .join("diagnostics/candle-store/n1-recollection-imports")
        .join(format!("{request_id}.json"));
    if !receipt_path.exists() {
        let receipt = json!({
            "schema_version": 1,
            "request_id": request_id,
            "request_source": "integrity_recollection",
            "key": key,
            "required_start_date": body.required_start_date.trim(),
            "required_end_date": body.required_end_date.trim(),
            "missing_map_sha256": map_hash,
            "imported_at": Utc::now().to_rfc3339(),
            "transport_started": false,
        });
        crate::backfill_util::write_atomic(
            &receipt_path,
            &(serde_json::to_string_pretty(&receipt).map_err(|error| {
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(json!({"error": error.to_string()})),
                )
            })? + "\n"),
        )
        .map_err(|error| {
            (
                StatusCode::SERVICE_UNAVAILABLE,
                Json(json!({"error": error.to_string()})),
            )
        })?;
    }
    Ok((
        if duplicate {
            StatusCode::OK
        } else {
            StatusCode::CREATED
        },
        Json(json!({
            "request_id": request_id,
            "duplicate": duplicate,
            "state": "new",
            "request_source": "integrity_recollection",
            "transport_started": false,
            "dispatch_window": null,
        })),
    ))
}

#[derive(Deserialize)]
pub struct StoreMissBody {
    key: crate::historical_reader::HistoricalKey,
    required_start_ts: Option<i64>,
    required_end_ts: Option<i64>,
}

/// Internal consumer miss ingress. The server constructs request provenance and
/// idempotency; callers cannot relabel a user registration or choose a provider.
/// Deliberately do not call `start`/`spawn_worker`: E1 submission is durable
/// demand signaling, while execution remains under the E-CTL queue contract.
pub async fn store_miss_handler(
    State(state): State<Arc<EngineState>>,
    Json(body): Json<StoreMissBody>,
) -> Result<(StatusCode, Json<Value>), (StatusCode, Json<Value>)> {
    submit_store_miss_joined(state.candle_ingestion.clone(), body.key, body.required_start_ts, body.required_end_ts)
    .await
    .map_err(|error| (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({"error": format!("store-miss task failed: {error}")}))))?
    .map(|request| {
        // Registration is idempotent: a retained failed request is not a new
        // runnable job. Report the current provider's exact request, without
        // restarting it or exposing provider messages to the consumer UI.
        let key = IngestionKey::from(&request.key);
        let provider = provider_for(&key).ok();
        let ledger = state.candle_ingestion.ledger.lock().unwrap();
        let ingestion = ledger.requests.iter().find(|item| {
            item.key == key && !is_retired(item)
                && Some(item.source.as_str()) == provider
                && item.request_source == "consumer_store_miss"
        }).map(|item| json!({
            "request_id": item.request_id,
            "state": item.state,
            "error_class": item.error.as_ref().map(|error| {
                // Older persisted failures used the generic ingestion_failed.
                if error.message.contains("basis_mismatch") { "basis_mismatch" }
                else { error.error_class.as_str() }
            }),
            "resumable": item.error.as_ref().map(|error| error.resumable),
        }));
        (
            StatusCode::ACCEPTED,
            Json(json!({
                "status": "requested",
                "request": request,
                "ingestion": ingestion,
            })),
        )
    })
    .map_err(|error| {
        let message = error.to_string();
        match crate::collection_targets::not_collected_in_message(&message) {
            // 결손 응답의 사유: 수집 대상 아님·휴지통·확인 불가(요청은 만들지 않았다).
            Some(reason) => (
                StatusCode::CONFLICT,
                Json(json!({"status": "not_collected", "reason": reason, "error": message})),
            ),
            None => (StatusCode::BAD_REQUEST, Json(json!({"error": message}))),
        }
    })
}

/// Service-private E-DQ comparison probe. It never writes the canonical store,
/// is not routed by API Gateway, and always supplies an OverseasWalkGuard so
/// g3204 uses the ingestion principal rather than the interactive principal.
pub async fn dq_us_requery_handler(
    State(state): State<Arc<EngineState>>,
    AxumPath(symbol): AxumPath<String>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    let symbol = symbol.trim().to_ascii_uppercase();
    if symbol.is_empty()
        || !symbol
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
    {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(json!({"error": "invalid US symbol"})),
        ));
    }
    let exchcd =
        crate::us_candle_store::exchcd_for_symbol(&state.data_root, &symbol).ok_or_else(|| {
            (
                StatusCode::BAD_REQUEST,
                Json(json!({"error": "symbol has no checked exchange mapping"})),
            )
        })?;
    let ls = state.ls_auth.as_ref().ok_or_else(|| {
        (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({"error": "LS ingestion principal unavailable"})),
        )
    })?;
    let guard = crate::ls_rest::OverseasWalkGuard::default();
    let fetched = ls
        .fetch_overseas_daily_chart(
            &exchcd,
            &symbol,
            "D",
            "19800101",
            &Utc::now().format("%Y%m%d").to_string(),
            80,
            Some(&guard),
        )
        .await
        .map_err(|error| {
            (
                StatusCode::SERVICE_UNAVAILABLE,
                Json(json!({"error": redact_error(&format!("{error:#}"))})),
            )
        })?;
    if fetched.truncated {
        return Err((
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({
                "error": "g3204 history ended at the safety cap",
                "pages": fetched.pages,
            })),
        ));
    }
    let rows = fetched
        .candles
        .iter()
        .map(|row| Candle::new(row.ts, row.open, row.high, row.low, row.close, row.volume))
        .collect::<Vec<_>>();
    Ok(Json(json!({
        "source": "ls:g3204",
        "symbol": symbol,
        "exchcd": exchcd,
        "pages": fetched.pages,
        "end_signal": fetched.end_signal,
        "rows": rows,
    })))
}

#[derive(Deserialize)]
pub struct DqKrQuery {
    #[serde(default = "default_dq_period")]
    period: String,
    #[serde(default = "default_dq_venue")]
    venue: String,
}

fn default_dq_period() -> String {
    "D".to_string()
}

fn default_dq_venue() -> String {
    "K".to_string()
}

#[allow(clippy::too_many_arguments)]
async fn fetch_dq_kr_chart_at<F, Fut>(
    symbol: &str,
    period: &str,
    venue: &str,
    end: &str,
    capability: crate::weekend_period_queue::WeekendTransportCapability,
    now_utc: i64,
    fetch: F,
) -> Result<Vec<Candle>>
where
    F: FnOnce(Option<crate::weekend_period_queue::QueryPeriodAdmission>) -> Fut,
    Fut: std::future::Future<Output = Result<Vec<Candle>>>,
{
    let bucket_id = crate::weekend_period_queue::logical_bucket_id(period, end);
    let admission = crate::weekend_period_queue::admit_query_period_at(
        "kr", venue, symbol, period, &bucket_id, capability, now_utc,
    )?;
    fetch(admission).await
}

/// Service-private KRX/NXT E-DQ comparison probe. Like the US probe it is
/// read-only and its background lane is forced onto the ingestion principal.
pub async fn dq_kr_requery_handler(
    State(state): State<Arc<EngineState>>,
    AxumPath(symbol): AxumPath<String>,
    Query(query): Query<DqKrQuery>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    let symbol = symbol.trim().to_string();
    let period = query.period.trim().to_ascii_uppercase();
    let venue = query.venue.trim().to_ascii_uppercase();
    if symbol.len() != 6 || !symbol.bytes().all(|byte| byte.is_ascii_alphanumeric()) {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(json!({"error": "invalid KR symbol"})),
        ));
    }
    if !matches!(period.as_str(), "D" | "W" | "M" | "Y") || !matches!(venue.as_str(), "K" | "N") {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(json!({"error": "period must be D/W/M/Y and venue K/N"})),
        ));
    }
    let ls = state.ls_auth.as_ref().ok_or_else(|| {
        (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({"error": "LS ingestion principal unavailable"})),
        )
    })?;
    let now = Utc::now();
    let end = now.with_timezone(&Seoul).format("%Y%m%d").to_string();
    let capability = if matches!(period.as_str(), "W" | "M" | "Y") {
        ls.weekend_transport_capability().await
    } else {
        crate::weekend_period_queue::WeekendTransportCapability::default()
    };
    let fetch_symbol = symbol.clone();
    let fetch_period = period.clone();
    let fetch_venue = venue.clone();
    let fetch_end = end.clone();
    let rows = fetch_dq_kr_chart_at(
        &symbol,
        &period,
        &venue,
        &end,
        capability,
        now.timestamp(),
        |admission| async move {
            let (window, transport_venue) = match admission {
                Some(value) => (Some(value.transport_window()), value.venue().to_string()),
                None => (None, fetch_venue),
            };
            match window {
                Some(window) => {
                    ls.fetch_daily_chart_windowed(
                        &fetch_symbol,
                        &fetch_period,
                        "19800101",
                        &fetch_end,
                        &transport_venue,
                        window,
                    )
                    .await
                }
                None => {
                    ls.fetch_daily_chart(
                        &fetch_symbol,
                        &fetch_period,
                        "19800101",
                        &fetch_end,
                        &transport_venue,
                    )
                    .await
                }
            }
        },
    )
    .await
    .map_err(|error| {
        (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({"error": redact_error(&format!("{error:#}"))})),
        )
    })?;
    Ok(Json(json!({
        "source": "ls:t8451",
        "symbol": symbol,
        "period": period,
        "venue": venue,
        "rows": rows,
    })))
}

#[derive(Deserialize)]
pub struct DqIndexUsQuery {
    period: String,
}

fn approved_index_us_evidence_group(
    logical_symbol: &str,
    period: &str,
) -> Option<(&'static str, &'static [&'static str])> {
    match (logical_symbol, period) {
        ("spx", "D") => Some(("SPI@SPX", &["20080929"])),
        ("nasdaq", "D") => Some((
            "NAS@IXIC",
            &[
                "20121101", "20130102", "20130205", "20130225", "20130619", "20130819", "20140124",
                "20140326", "20140506", "20141010", "20141212", "20141216", "20150310", "20150323",
                "20150324", "20150325", "20150407",
            ],
        )),
        ("nasdaq", "W") => Some((
            "NAS@IXIC",
            &[
                "20091231", "20110930", "20120629", "20120817", "20140124", "20141010", "20141212",
            ],
        )),
        ("dji", "D") => Some(("DJI@DJI", &["20060728"])),
        ("soxx", "D") => Some(("USI@SOXX", &["20130415"])),
        _ => None,
    }
}

fn evidence_num(row: &Value, key: &str) -> f64 {
    match row.get(key) {
        Some(Value::String(value)) => value.trim().parse().unwrap_or(0.0),
        Some(Value::Number(value)) => value.as_f64().unwrap_or(0.0),
        _ => 0.0,
    }
}

fn evidence_target_ts(target: &str) -> i64 {
    NaiveDate::parse_from_str(target, "%Y%m%d")
        .ok()
        .and_then(|date| date.and_hms_opt(0, 0, 0))
        .map(|date| date.and_utc().timestamp())
        .unwrap_or_default()
}

/// Service-private LS half of the V1a provider comparison. t3518 has no date
/// range input, so each approved symbol/period is walked once until every exact
/// target is found or the provider reaches terminal history.
pub async fn dq_index_us_requery_handler(
    State(state): State<Arc<EngineState>>,
    AxumPath(logical_symbol): AxumPath<String>,
    Query(query): Query<DqIndexUsQuery>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    let logical_symbol = logical_symbol.trim().to_ascii_lowercase();
    let period = query.period.trim().to_ascii_uppercase();
    let (ls_symbol, targets) = approved_index_us_evidence_group(&logical_symbol, &period)
        .ok_or_else(|| {
            (
                StatusCode::BAD_REQUEST,
                Json(json!({"error": "query is outside the approved V1a/BL-3 27-row evidence ledger"})),
            )
        })?;
    let ls = state.ls_auth.as_ref().ok_or_else(|| {
        (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({"error": "LS ingestion principal unavailable"})),
        )
    })?;
    let mut cursor = String::new();
    let mut continuation_key = String::new();
    let mut found = BTreeMap::<String, Value>::new();
    let mut page_evidence = Vec::new();
    let jgbn = if period == "W" { "1" } else { "0" };
    let exact_target = targets.iter().max().copied().unwrap_or_default();
    let physical_ts = NaiveDate::parse_from_str(exact_target, "%Y%m%d")
        .ok()
        .and_then(|date| date.and_hms_opt(0, 0, 0))
        .map(|instant| instant.and_utc().timestamp());
    let logical_bucket = crate::weekend_period_queue::logical_bucket_id(&period, exact_target);
    let capability = ls.weekend_transport_capability().await;
    let weekend_admission = crate::weekend_period_queue::admit_confirmed_period(
        &state.data_root,
        "us-index",
        "regular",
        ls_symbol,
        &period,
        &logical_bucket,
        exact_target,
        physical_ts,
        &format!("America/New_York:{}", targets.join(",")),
        "dq_index_us_checked_evidence",
        "",
        &logical_symbol,
        capability,
    )
    .map_err(|error| {
        (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({"error": redact_error(&format!("{error:#}"))})),
        )
    })?;
    let mut walk_complete = false;
    for page_number in 1..=16 {
        let (cts_date, cts_time) = cursor.split_once(':').unwrap_or((&cursor, ""));
        let body = json!({"t3518InBlock": {
            "kind": "S", "symbol": ls_symbol, "cnt": 500,
            "jgbn": jgbn, "nmin": 0,
            "cts_date": cts_date, "cts_time": cts_time
        }});
        let page = match weekend_admission.as_ref() {
            Some(admission) => {
                ls.call_ingestion_page_windowed(
                    "t3518",
                    body,
                    &continuation_key,
                    !cursor.is_empty(),
                    admission.transport_window(),
                )
                .await
            }
            None => {
                ls.call_ingestion_page("t3518", body, &continuation_key, !cursor.is_empty())
                    .await
            }
        }
        .map_err(|error| {
            if let Some(admission) = &weekend_admission {
                let _ = admission.retry(Utc::now().timestamp(), "index_requery_transport_failed");
            }
            (
                StatusCode::SERVICE_UNAVAILABLE,
                Json(json!({"error": redact_error(&format!("{error:#}"))})),
            )
        })?;
        let raw_rows = page
            .payload
            .get("t3518OutBlock1")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let first_date = raw_rows
            .first()
            .and_then(|row| row.get("date"))
            .and_then(Value::as_str)
            .unwrap_or_default();
        let last_date = raw_rows
            .last()
            .and_then(|row| row.get("date"))
            .and_then(Value::as_str)
            .unwrap_or_default();
        let fixed_rows = crate::ls_rest::parse_t3518_candles(&page.payload, &period);
        for raw in raw_rows.iter().filter(|row| {
            row.get("date")
                .and_then(Value::as_str)
                .is_some_and(|date| targets.contains(&date))
        }) {
            let target = raw.get("date").and_then(Value::as_str).unwrap_or_default();
            let target_ts = evidence_target_ts(target);
            let legacy = Candle::new(
                target_ts,
                evidence_num(raw, "open"),
                evidence_num(raw, "high"),
                evidence_num(raw, "low"),
                evidence_num(raw, "price"),
                evidence_num(raw, "volume"),
            );
            let fixed = fixed_rows.iter().find(|row| row.ts == target_ts).copied();
            found.insert(
                target.to_string(),
                json!({
                    "target_date": target,
                    "found": true,
                    "raw": raw,
                    "legacy_parser": legacy,
                    "fixed_parser": fixed,
                }),
            );
        }
        let block = page.payload.get("t3518OutBlock").unwrap_or(&Value::Null);
        let next = format!(
            "{}:{}",
            block
                .get("cts_date")
                .and_then(Value::as_str)
                .unwrap_or_default(),
            block
                .get("cts_time")
                .and_then(Value::as_str)
                .unwrap_or_default()
        )
        .trim_matches(':')
        .to_string();
        page_evidence.push(json!({
            "page": page_number,
            "rsp_cd": page.payload.get("rsp_cd"),
            "rsp_msg": page.payload.get("rsp_msg"),
            "returned_rows": raw_rows.len(),
            "first_date": first_date,
            "last_date": last_date,
            "tr_cont": page.tr_cont,
            "next_cursor": next,
        }));
        let complete = raw_rows.is_empty()
            || page.tr_cont.eq_ignore_ascii_case("N")
            || next.is_empty()
            || next == cursor;
        if found.len() == targets.len() || complete {
            walk_complete = true;
            break;
        }
        cursor = next;
        continuation_key = page.tr_cont_key;
    }
    let evidence = targets
        .iter()
        .map(|target| {
            found.get(*target).cloned().unwrap_or_else(|| {
                json!({
                    "target_date": target,
                    "found": false,
                    "disposition": "provider_no_data",
                })
            })
        })
        .collect::<Vec<_>>();
    if let Some(admission) = &weekend_admission {
        if walk_complete {
            admission
                .complete(Utc::now().timestamp())
                .map_err(|error| {
                    (
                        StatusCode::SERVICE_UNAVAILABLE,
                        Json(json!({"error": redact_error(&format!("{error:#}"))})),
                    )
                })?;
        } else {
            admission
                .retry(Utc::now().timestamp(), "index_requery_cursor_pending")
                .map_err(|error| {
                    (
                        StatusCode::SERVICE_UNAVAILABLE,
                        Json(json!({"error": redact_error(&format!("{error:#}"))})),
                    )
                })?;
        }
    }
    Ok(Json(json!({
        "source": "ls:t3518",
        "kind": "S",
        "logical_symbol": logical_symbol,
        "ls_symbol": ls_symbol,
        "period": period,
        "expected_targets": targets,
        "covered_targets": found.len(),
        "pages": page_evidence,
        "evidence": evidence,
    })))
}

impl crate::historical_reader::BackfillSink for CandleIngestionService {
    fn submit(&self, request: crate::historical_reader::BackfillRequest) -> Result<(), String> {
        let key = IngestionKey::from(&request.key);
        self.register_required(
            key,
            "consumer_store_miss",
            request.required_start_ts,
            request.required_end_ts,
        )
        .map(|_| ())
        .map_err(|error| error.to_string())
    }
}

pub fn bootstrap(state: Arc<EngineState>) {
    crate::provider_bad_rows::recheck::spawn(state.clone());
    if let Err(error) = state.candle_ingestion.register_seed_manifest() {
        tracing::error!("candle ingestion manifest registration failed: {error:#}");
        return;
    }
    if std::env::var("CANDLE_INGESTION_SEED_ONCE")
        .ok()
        .is_some_and(|value| value.eq_ignore_ascii_case("true"))
    {
        let scope = match seed_scope(
            std::env::var("CANDLE_INGESTION_SEED_ASSET").ok(),
            std::env::var("CANDLE_INGESTION_SEED_SYMBOL").ok(),
        ) {
            Ok(scope) => scope,
            Err(error) => {
                tracing::error!("candle ingestion seed scope rejected: {error:#}");
                return;
            }
        };
        // Seed execution is an internal control-plane action. Resume every
        // resumable failure from its durable checkpoint so a coordinator
        // startup race or process restart cannot strand a partial campaign.
        if let Err(error) = state
            .candle_ingestion
            .restart(&scope, RestartMode::Checkpoint)
        {
            tracing::error!("candle ingestion seed resume failed: {error:#}");
            return;
        }
        if let Err(error) = state.candle_ingestion.start(&scope) {
            tracing::error!("candle ingestion seed queue failed: {error:#}");
            return;
        }
        spawn_worker(state.clone());
    }
    if state.candle_ingestion.wake_pending() {
        spawn_worker(state.clone());
    }
    spawn_consumer_promoter(state.clone());
    spawn_integrity_recollection_scheduler(state);
}

fn seed_scope(asset: Option<String>, symbol: Option<String>) -> Result<ControlScope> {
    let asset = asset
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty());
    let symbol = symbol
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty());
    if let Some(value) = asset.as_deref() {
        if ![
            "equity_kr",
            "equity_us",
            "index_kr",
            "index_us",
            "derivative_kr",
            "derivative_overseas",
            "bond_security",
            "bond_yield_indicator",
        ]
        .contains(&value)
        {
            return Err(anyhow!("unsupported candle ingestion seed asset"));
        }
    }
    if let Some(value) = symbol.as_deref() {
        if value.contains("..")
            || !value.bytes().all(|byte| {
                byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'@' | b'.')
            })
        {
            return Err(anyhow!("unsafe candle ingestion seed symbol"));
        }
    }
    Ok(ControlScope {
        all: asset.is_none() && symbol.is_none(),
        asset,
        symbol,
        request_id: None,
        request_source: None,
    })
}

fn integrity_recollection_retryable(request: &IngestionRequest) -> bool {
    request.request_source == "integrity_recollection"
        && request.state == RequestState::Failed
        && request.attempt < INTEGRITY_RECOLLECTION_MAX_ATTEMPTS
        && request.error.as_ref().is_some_and(|error| error.resumable)
}

fn spawn_integrity_recollection_scheduler(state: Arc<EngineState>) {
    use crate::candle_store::collection_gate as gate;
    tokio::spawn(async move {
        while !gate::is_shutting_down(&state.data_root) {
            let scope = ControlScope {
                request_source: Some("integrity_recollection".to_string()),
                ..ControlScope::default()
            };
            let snapshot = state.candle_ingestion.snapshot_scope(&scope);
            for request in snapshot
                .iter()
                .filter(|request| integrity_recollection_retryable(request))
            {
                if gate::is_shutting_down(&state.data_root) {
                    return;
                }
                let request_scope = ControlScope {
                    request_id: Some(request.request_id.clone()),
                    request_source: Some("integrity_recollection".to_string()),
                    ..ControlScope::default()
                };
                if let Err(error) = state
                    .candle_ingestion
                    .restart(&request_scope, RestartMode::Checkpoint)
                {
                    tracing::error!(
                        "N1 integrity recollection checkpoint restart failed: {error:#}"
                    );
                }
            }
            if snapshot
                .iter()
                .any(|request| request.state == RequestState::New)
            {
                if let Err(error) = state.candle_ingestion.start(&scope) {
                    tracing::error!(
                        "N1 integrity recollection queue transition failed: {error:#}"
                    );
                }
            }
            if state
                .candle_ingestion
                .snapshot_scope(&scope)
                .iter()
                .any(|request| request.state == RequestState::Queued)
            {
                spawn_worker(state.clone());
            }
            tokio::select! {
                _ = gate::wait_for_shutdown(&state.data_root) => break,
                _ = tokio::time::sleep(Duration::from_secs(60)) => {}
            }
        }
    });
}

#[derive(Clone, Copy)]
pub(crate) enum PromotionClock {
    Seoul,
    NewYork,
    Chicago,
}

/// The shared minute set for both domestic and overseas index seeds. The
/// manifest and the scheduler must agree; a single market-specific table was
/// rejected because it left `index_us` minute requests permanently `new`.
pub(crate) const INDEX_MINUTE_TIMEFRAMES: [&str; 9] =
    ["1m", "3m", "5m", "10m", "15m", "30m", "60m", "120m", "240m"];

fn is_index_minute_timeframe(timeframe: &str) -> bool {
    INDEX_MINUTE_TIMEFRAMES.contains(&timeframe)
}

fn index_minute_marker_key(key: &IngestionKey) -> String {
    format!(
        "index_minute:{}:{}:{}",
        key.asset, key.timeframe, key.symbol
    )
}

/// Shared provider-window policy for domestic and overseas index minute bars.
/// `index_kr` uses the KIS `FHKUP03500200` 102-bar window: the 09:00-15:30
/// session is covered by 90-minute steps so consecutive polls overlap, and the
/// final 16:20 KST slot confirms the close. `index_us` reuses the existing
/// `16:25` New York daily promotion because `t3518` returns up to 500
/// continuous bars per call.
pub(crate) fn index_minute_schedule_slots(
    asset: &str,
    timeframe: &str,
) -> Option<(PromotionClock, &'static [(u32, u32)])> {
    if !is_index_minute_timeframe(timeframe) {
        return None;
    }
    match asset {
        "index_kr" => {
            let slots: &'static [(u32, u32)] = match timeframe {
                "1m" => &[(10, 30), (12, 0), (13, 30), (15, 0), (16, 20)],
                "3m" => &[(13, 30), (16, 20)],
                _ => &[(16, 20)],
            };
            Some((PromotionClock::Seoul, slots))
        }
        "index_us" => Some((PromotionClock::NewYork, &[(16, 25)])),
        _ => None,
    }
}

/// Latest due local slot stamp (`YYYYMMDD@HHMM`) for an index minute series.
/// Weekends have no session, and a time before the first slot has no demand.
pub(crate) fn due_index_minute_slot(
    asset: &str,
    timeframe: &str,
    now: chrono::DateTime<Utc>,
) -> Option<String> {
    let (clock, slots) = index_minute_schedule_slots(asset, timeframe)?;
    let (date, hour, minute) = match clock {
        PromotionClock::Seoul => {
            let local = now.with_timezone(&Seoul);
            (local.date_naive(), local.hour(), local.minute())
        }
        PromotionClock::NewYork => {
            let local = now.with_timezone(&New_York);
            (local.date_naive(), local.hour(), local.minute())
        }
        PromotionClock::Chicago => {
            let local = now.with_timezone(&Chicago);
            (local.date_naive(), local.hour(), local.minute())
        }
    };
    if matches!(date.weekday(), Weekday::Sat | Weekday::Sun) {
        return None;
    }
    let current = hour * 60 + minute;
    let (slot_hour, slot_minute) = slots
        .iter()
        .copied()
        .filter(|(h, m)| h * 60 + m <= current)
        .max_by_key(|(h, m)| h * 60 + m)?;
    Some(format!(
        "{}@{slot_hour:02}{slot_minute:02}",
        date.format("%Y%m%d")
    ))
}

#[derive(Clone, Copy)]
struct PromotionSchedule {
    asset: &'static str,
    clock: PromotionClock,
    hour: u32,
    minute: u32,
}

/// Provider-local dispatch windows. Every transport still uses the coordinator's
/// `ingestion` principal/lane/TR allowlist; the clock only decides when durable
/// demand is promoted. Runs are singleton, FIFO, request-capped and wall-capped.
const PROMOTION_SCHEDULES: [PromotionSchedule; 7] = [
    // KRX 일봉 거래량은 하루 전체(애프터 16:00~20:00 포함)라 국장 종목은
    // candle_store::KR_DAILY_SETTLE_FLOOR(20:10) 뒤에 승격한다(2026-10-22 사용자 최종 결정).
    // 지수는 정규장 값이라 16:20 유지 — 지수 확정은 자체 시계
    // 16:10을 따른다.
    // P1: bond_yield_indicator 항목은 원천(토스) 제거로 없다.
    PromotionSchedule {
        asset: "equity_kr",
        clock: PromotionClock::Seoul,
        hour: crate::candle_store::KR_DAILY_SETTLE_FLOOR.0,
        minute: crate::candle_store::KR_DAILY_SETTLE_FLOOR.1,
    },
    PromotionSchedule {
        asset: "index_kr",
        clock: PromotionClock::Seoul,
        hour: 16,
        minute: 20,
    },
    PromotionSchedule {
        asset: "derivative_kr",
        clock: PromotionClock::Seoul,
        hour: 16,
        minute: 30,
    },
    PromotionSchedule {
        asset: "bond_security",
        clock: PromotionClock::Seoul,
        hour: 17,
        minute: 0,
    },
    PromotionSchedule {
        asset: "equity_us",
        clock: PromotionClock::NewYork,
        hour: 16,
        minute: 15,
    },
    PromotionSchedule {
        asset: "index_us",
        clock: PromotionClock::NewYork,
        hour: 16,
        minute: 25,
    },
    PromotionSchedule {
        asset: "derivative_overseas",
        clock: PromotionClock::Chicago,
        hour: 17,
        minute: 15,
    },
];

fn promotion_local_stamp(
    schedule: PromotionSchedule,
    now: chrono::DateTime<Utc>,
) -> (String, bool) {
    let (date, hour, minute) = match schedule.clock {
        PromotionClock::Seoul => {
            let local = now.with_timezone(&Seoul);
            (local.date_naive(), local.hour(), local.minute())
        }
        PromotionClock::NewYork => {
            let local = now.with_timezone(&New_York);
            (local.date_naive(), local.hour(), local.minute())
        }
        PromotionClock::Chicago => {
            let local = now.with_timezone(&Chicago);
            (local.date_naive(), local.hour(), local.minute())
        }
    };
    (
        date.format("%Y%m%d").to_string(),
        hour * 60 + minute >= schedule.hour * 60 + schedule.minute,
    )
}

fn promotion_marker_key(schedule: PromotionSchedule) -> &'static str {
    if schedule.asset == "index_kr" {
        INDEX_PERIOD_FINALIZATION_MARKER
    } else {
        schedule.asset
    }
}

fn represented_seoul_day(now: chrono::DateTime<Utc>) -> (String, i64) {
    let date = now.with_timezone(&Seoul).date_naive();
    (
        date.format("%Y%m%d").to_string(),
        date.and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp(),
    )
}

fn calendar_evidence_due(now: chrono::DateTime<Utc>, at: (u32, u32)) -> bool {
    let local = now.with_timezone(&Seoul);
    !matches!(local.weekday(), Weekday::Sat | Weekday::Sun)
        && local.hour() * 60 + local.minute() >= at.0 * 60 + at.1
}

fn calendar_evidence_clock(value: &str) -> (u32, u32) {
    let at = crate::backfill_util::parse_hhmm_or(value, (16, 12));
    if at.0 * 60 + at.1 >= 16 * 60 + 20 {
        (16, 12)
    } else {
        at
    }
}

fn late_index_finalization_due(request: &IngestionRequest, now: chrono::DateTime<Utc>) -> bool {
    let local = now.with_timezone(&Seoul);
    let (_, represented_ts) = represented_seoul_day(now);
    request.key.asset == "index_kr"
        && matches!(request.key.timeframe.as_str(), "D" | "W" | "M")
        && request.request_source == "consumer_store_miss"
        && request
            .required_end_ts
            .map(crate::candle_store::normalize_daily_ts)
            == Some(represented_ts)
        && request.checkpoint.cursor != INDEX_PERIOD_FINALIZATION_DONE
        && request.checkpoint.cursor != INDEX_PERIOD_FINALIZATION_NO_ROW
        && local.hour() * 60 + local.minute() >= 16 * 60 + 20
}

fn schedule_calendar_evidence_index_series(state: &Arc<EngineState>, now: chrono::DateTime<Utc>) {
    let at = calendar_evidence_clock(
        &std::env::var("CANDLE_INDEX_CALENDAR_EVIDENCE_AT").unwrap_or_default(),
    );
    match state
        .candle_ingestion
        .schedule_calendar_evidence_at(now, at)
    {
        Ok(registered) if registered > 0 => {
            let (date, _) = represented_seoul_day(now);
            tracing::info!("calendar evidence index series registered: {registered}, date={date}");
            spawn_worker(state.clone());
        }
        Ok(_) => {}
        Err(error) => tracing::error!("calendar evidence schedule registration failed: {error:#}"),
    }
}

fn requested_index_date(
    data_root: &str,
    market: &str,
    venue: &str,
    zone: chrono_tz::Tz,
    now: chrono::DateTime<Utc>,
) -> Option<(String, i64, String)> {
    let date = now.with_timezone(&zone).format("%Y%m%d").to_string();
    let proof_id = crate::data_integrity_ledger::market_date_entry(data_root, market, venue, &date)
        .map(|entry| entry.proof.proof_id).unwrap_or_default();
    let ts = NaiveDate::parse_from_str(&date, "%Y%m%d")
        .ok()?
        .and_hms_opt(0, 0, 0)?
        .and_utc()
        .timestamp();
    Some((date, ts, proof_id))
}

fn spawn_consumer_promoter(state: Arc<EngineState>) {
    if std::env::var("CANDLE_INGESTION_AUTO_PROMOTE")
        .ok()
        .is_some_and(|value| matches!(value.trim(), "0" | "false" | "FALSE" | "no"))
    {
        tracing::info!("candle ingestion consumer auto-promotion disabled");
        return;
    }
    use crate::candle_store::collection_gate as gate;
    tokio::spawn(async move {
        if gate::is_shutting_down(&state.data_root) {
            return;
        }
        let marker_path =
            Path::new(&state.data_root).join("candle-ingestion/promotion-last-runs.json");
        let mut promoted_dates = std::fs::read_to_string(&marker_path)
            .ok()
            .and_then(|body| serde_json::from_str::<BTreeMap<String, String>>(&body).ok())
            .unwrap_or_default();
        // The request ledger is authoritative. Rebuild the convenience marker
        // after missing/malformed/stale file recovery without replaying a run.
        for (key, value) in state.candle_ingestion.promotion_markers() {
            promoted_dates.insert(key, value);
        }
        if let Ok(body) = serde_json::to_string_pretty(&promoted_dates) {
            if let Err(error) = crate::backfill_util::write_atomic(&marker_path, &(body + "\n")) {
                tracing::error!("candle ingestion promotion marker recovery failed: {error:#}");
            }
        }
        while !gate::is_shutting_down(&state.data_root) {
            let now = Utc::now();
            schedule_calendar_evidence_index_series(&state, now);
            match state.candle_ingestion.promote_index_minute_schedules(now) {
                Ok(promoted) if promoted > 0 => {
                    tracing::info!("index minute promotion queued: requests={promoted}");
                    spawn_worker(state.clone());
                }
                Ok(_) => {}
                Err(error) => tracing::error!("index minute promotion failed: {error:#}"),
            }
            // Date advance is independent from the 16:20 close finalization.
            // Use the requested Seoul date without requiring calendar authority;
            // a chart query is not required to express the demand.
            if let Some((date, represented_ts, proof_id)) =
                requested_index_date(&state.data_root, "kr", "krx", Seoul, now)
            {
                let scope = ControlScope {
                    asset: Some("index_kr".to_string()),
                    request_source: Some("consumer_store_miss".to_string()),
                    ..ControlScope::default()
                };
                match state
                    .candle_ingestion
                    .advance_index_periods_to_requested_date(
                        &scope,
                        represented_ts,
                        &date,
                        &proof_id,
                    ) {
                    Ok(advanced) if advanced > 0 => {
                        tracing::info!(
                            "index_kr request date advanced: date={date}, series={advanced}"
                        );
                        spawn_worker(state.clone());
                    }
                    Ok(_) => {}
                    Err(error) => tracing::error!("index_kr date advance failed: {error:#}"),
                }
            }
            for schedule in PROMOTION_SCHEDULES {
                if gate::is_shutting_down(&state.data_root) {
                    return;
                }
                let (local_date, due) = promotion_local_stamp(schedule, now);
                let marker_key = promotion_marker_key(schedule);
                let already_promoted = if schedule.asset == "index_kr" {
                    state.candle_ingestion.promotion_markers().get(marker_key) == Some(&local_date)
                } else {
                    promoted_dates.get(marker_key) == Some(&local_date)
                };
                if !due || already_promoted {
                    continue;
                }
                let index_us_date_advanced = if schedule.asset == "index_us" {
                    match state
                        .candle_ingestion
                        .advance_index_us_periods_for_schedule(now)
                    {
                        Ok(advanced) => advanced,
                        Err(error) => {
                            tracing::error!("index_us request date advance failed: {error:#}");
                            continue;
                        }
                    }
                } else {
                    0
                };
                let scope = ControlScope {
                    asset: Some(schedule.asset.to_string()),
                    request_source: Some("consumer_store_miss".to_string()),
                    ..ControlScope::default()
                };
                match promote_consumer_scope(&state, &scope, now) {
                    Ok(dispatchable) => {
                        if schedule.asset == "index_kr" {
                            let (_, represented_ts) = represented_seoul_day(now);
                            match state
                                .candle_ingestion
                                .mark_index_finalization_complete_if_ready(
                                    &local_date,
                                    represented_ts,
                                ) {
                                Ok(true) => {}
                                Ok(false) => {
                                    tracing::info!("index_kr finalization promotion pending: date={local_date}");
                                    if dispatchable > 0 {
                                        spawn_worker(state.clone());
                                    }
                                    continue;
                                }
                                Err(error) => {
                                    tracing::error!(
                                        "index_kr finalization marker failed: {error:#}"
                                    );
                                    continue;
                                }
                            }
                        } else if let Err(error) = state
                            .candle_ingestion
                            .mark_promotion_complete(marker_key, &local_date)
                        {
                            tracing::error!(
                                "candle ingestion durable promotion marker write failed: {error:#}"
                            );
                            continue;
                        }
                        promoted_dates.insert(marker_key.to_string(), local_date);
                        if let Ok(body) = serde_json::to_string_pretty(&promoted_dates) {
                            if let Err(error) =
                                crate::backfill_util::write_atomic(&marker_path, &(body + "\n"))
                            {
                                tracing::error!(
                                    "candle ingestion promotion marker write failed: {error:#}"
                                );
                            }
                        }
                        if schedule.asset == "index_us" {
                            tracing::info!(
                                "index_us scheduled promotion completed: date={}, date_advanced={index_us_date_advanced}, dispatchable={dispatchable}",
                                promoted_dates
                                    .get(marker_key)
                                    .map(String::as_str)
                                    .unwrap_or("unknown")
                            );
                        }
                        if dispatchable > 0 {
                            spawn_worker(state.clone());
                        }
                    }
                    Err(error) => tracing::error!(
                        "candle ingestion consumer promotion failed ({}): {error:#}",
                        schedule.asset
                    ),
                }
            }
            tokio::select! {
                _ = gate::wait_for_shutdown(&state.data_root) => break,
                _ = tokio::time::sleep(Duration::from_secs(60)) => {}
            }
        }
    });
}

fn promote_consumer_scope(
    state: &EngineState,
    scope: &ControlScope,
    now: chrono::DateTime<Utc>,
) -> Result<usize> {
    let before = state.candle_ingestion.snapshot_scope(scope);
    if before.is_empty() {
        return Ok(0);
    }
    let snapshot = json!({
        "schema_version": 1,
        "captured_at": now.to_rfc3339(),
        "request_source": "consumer_store_miss",
        "count": before.len(),
        "requests": before.iter().map(|request| json!({
            "request_id": request.request_id,
            "key": request.key,
            "state": request.state,
            "required_start_ts": request.required_start_ts,
            "required_end_ts": request.required_end_ts,
            "checkpoint": request.checkpoint,
            "error": request.error,
        })).collect::<Vec<_>>(),
    });
    let stamp = now.format("%Y%m%dT%H%M%SZ");
    let asset = scope.asset.as_deref().unwrap_or("all");
    let path = Path::new(&state.data_root)
        .join("candle-ingestion/promotions")
        .join(format!("{stamp}-{asset}-before.json"));
    crate::backfill_util::write_atomic(&path, &(serde_json::to_string_pretty(&snapshot)? + "\n"))?;

    let represented_date_ts = now
        .with_timezone(&Seoul)
        .date_naive()
        .and_hms_opt(0, 0, 0)
        .expect("valid KST date")
        .and_utc()
        .timestamp();
    let finalization_queued = state
        .candle_ingestion
        .requeue_index_periods_for_finalization(scope, represented_date_ts)?;
    // Only resumable failures may restart, and always from the durable checkpoint.
    let restarted = state
        .candle_ingestion
        .restart(scope, RestartMode::Checkpoint)?
        .len();
    let started = state.candle_ingestion.start(scope)?;
    let dispatchable = state
        .candle_ingestion
        .snapshot_scope(scope)
        .iter()
        .filter(|request| request.state == RequestState::Queued)
        .count();
    tracing::info!(
        "candle ingestion consumer cohort promoted: asset={asset}, snapshot={}, count={}, new_to_queued={started}, failed_resumed={restarted}, period_finalization_queued={finalization_queued}, dispatchable={dispatchable}",
        path.display(),
        before.len()
    );
    Ok(dispatchable)
}

pub(crate) fn spawn_worker(state: Arc<EngineState>) {
    spawn_worker_with_clock(state, Utc::now);
}
pub(crate) fn worker_running()->bool {WORKER_RUNNING.load(Ordering::Acquire)}

/// Only the current explicit HTTP operation grants this runtime-only scope.
/// Persisted request_source is provenance, not permission to bypass a later pause.
pub(crate) fn spawn_worker_for_requests(state: Arc<EngineState>, request_ids: Vec<String>) {
    if request_ids.is_empty() { return; }
    spawn_worker_for_requests_with_clock(state, Utc::now, Some(Arc::new(request_ids.into_iter().collect())));
}

fn spawn_worker_with_clock(state: Arc<EngineState>, clock: fn() -> chrono::DateTime<Utc>) {
    spawn_worker_for_requests_with_clock(state, clock, None);
}

/// BT #126: dispatch and eligibility checks touch the canonical store (supply
/// veto) and take blocking locks; run them on the blocking pool.
async fn run_blocking<T: Send + 'static>(
    state: &Arc<EngineState>,
    manual: &Option<Arc<BTreeSet<String>>>,
    work: impl FnOnce(&CandleIngestionService, Option<&BTreeSet<String>>) -> Result<T> + Send + 'static,
) -> Result<T> {
    let service = state.candle_ingestion.clone();
    let manual = manual.clone();
    match tokio::task::spawn_blocking(move || work(&service, manual.as_deref())).await {
        Ok(result) => result,
        Err(error) => {
            #[cfg(test)]
            if error.is_panic() {
                std::panic::resume_unwind(error.into_panic());
            }
            Err(anyhow!("candle ingestion blocking task failed: {error}"))
        }
    }
}

/// BT #127: one delayed re-entry after a contended admission. The automatic
/// retry's flag is released just before re-entry so a failed re-entry can
/// schedule again.
fn spawn_admission_retry(
    state: Arc<EngineState>, clock: fn() -> chrono::DateTime<Utc>,
    manual: Option<Arc<BTreeSet<String>>>, retry_guard: Option<AdmissionRetryGuard>,
) {
    #[cfg(test)]
    if manual.is_none() {
        BT127_AUTO_ADMISSION_RETRIES.fetch_add(1, Ordering::SeqCst);
        BT127_AUTO_ADMISSION_RETRY_NOTIFY.get_or_init(Default::default).notify_waiters();
    }
    tokio::spawn(async move {
        tokio::select! {
            _ = crate::candle_store::collection_gate::wait_for_shutdown(&state.data_root) => return,
            _ = tokio::time::sleep(Duration::from_millis(250)) => {}
        }
        drop(retry_guard);
        spawn_worker_for_requests_with_clock(state, clock, manual);
    });
}

fn spawn_worker_for_requests_with_clock(
    state: Arc<EngineState>, clock: fn() -> chrono::DateTime<Utc>, manual: Option<Arc<BTreeSet<String>>>,
) {
    use crate::candle_store::collection_gate as gate;
    if gate::is_shutting_down(&state.data_root) {
        return;
    }
    if manual.is_none() && crate::candle_store::collection_gate::automatic_collection_paused(&state.data_root) { return; }
    #[cfg(test)]
    crate::backfill_util::test_record_worker_start(&state.data_root, "ingestion_worker");
    let collector = if manual.is_some() {
        crate::candle_store::collection_gate::writer(&state.data_root)
    } else {
        crate::candle_store::collection_gate::collector(&state.data_root)
    };
    let Ok(collector) = collector else { return; };
    // Store before CAS (SeqCst): a worker that releases WORKER_RUNNING and then
    // swaps WAKE_MISSED cannot both miss this automatic wake.
    if manual.is_none() {
        WAKE_MISSED.store(true, Ordering::SeqCst);
    }
    if WORKER_RUNNING
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        // Keep a second explicit HTTP operation's scope until the single writer
        // is free. Automatic wakes need no waiting task.
        if manual.is_some() {
            tokio::spawn(async move {
                while WORKER_RUNNING.load(Ordering::Acquire) {
                    tokio::select! {
                        _ = gate::wait_for_shutdown(&state.data_root) => return,
                        _ = tokio::time::sleep(Duration::from_millis(20)) => {}
                    }
                }
                spawn_worker_for_requests_with_clock(state, clock, manual);
            });
        }
        return;
    }
    let running_guard=WorkerRunningGuard(&WORKER_RUNNING);
    tokio::spawn(async move {
        let running_guard=running_guard;
        // BT #127: admission runs here (not on the HTTP handler thread) with the
        // collector and WORKER_RUNNING held, absorbing generation contention.
        let ledger_permit = match crate::series_ledger_store::runtime_write_after_contention(&state.data_root).await {
            Ok(permit) => {
                state.candle_ingestion.clear_storage_admission_error();
                permit
            }
            Err(error) => {
                state.candle_ingestion.record_storage_admission_error(&error);
                let transient = error.kind == crate::series_ledger_store::ErrorKind::GenerationBusy;
                if !transient {
                    tracing::error!("ingestion storage admission refused: {error}");
                    drop(collector);
                    drop(running_guard);
                    return;
                }
                tracing::warn!("ingestion storage admission contended; retrying: {error}");
                let has_work = matches!(
                    run_blocking(&state, &manual, |svc, m| svc.has_dispatchable_requests(m)).await,
                    Ok(true)
                );
                drop(collector);
                drop(running_guard);
                if gate::is_shutting_down(&state.data_root) {
                    return;
                }
                // A manual worker must not erase an automatic wake: only read the
                // flag, and give that wake its own retry.
                let missed = if manual.is_some() {
                    WAKE_MISSED.load(Ordering::SeqCst)
                } else {
                    WAKE_MISSED.swap(false, Ordering::SeqCst)
                };
                let paused = gate::paused(&state.data_root)
                    || (manual.is_none() && gate::maintenance_requested(&state.data_root));
                if manual.is_some() {
                    spawn_admission_retry(state.clone(), clock, manual, None);
                    if missed && !paused {
                        if let Some(guard) = AdmissionRetryGuard::claim() {
                            spawn_admission_retry(state, clock, None, Some(guard));
                        }
                    }
                } else if (has_work || missed) && !paused {
                    if let Some(guard) = AdmissionRetryGuard::claim() {
                        spawn_admission_retry(state, clock, None, Some(guard));
                    }
                }
                return;
            }
        };
        // BT #126: the wake claim evaluates the supply veto (canonical store
        // I/O); keep it off the HTTP handler's async thread. Dropping the guard
        // on an early return restores WORKER_RUNNING.
        // A manual worker serves only its own request ids; it must not erase an
        // automatic wake.
        if manual.is_none() {
            WAKE_MISSED.store(false, Ordering::SeqCst);
        }
        let claim_state = state.clone();
        let claim_manual = manual.clone();
        let claimed = tokio::task::spawn_blocking(move || {
            claim_state.candle_ingestion.claim_wake_for_requests(claim_manual.as_deref())
        })
        .await;
        let claim_failed = match claimed {
            Ok(Ok(true)) => false,
            Ok(Ok(false)) => true,
            Ok(Err(error)) => {
                tracing::error!("candle ingestion wake claim failed: {error:#}");
                true
            }
            Err(error) => {
                #[cfg(test)]
                if error.is_panic() {
                    std::panic::resume_unwind(error.into_panic());
                }
                tracing::error!("candle ingestion wake claim task failed: {error}");
                true
            }
        };
        if claim_failed {
            // Release every permit and WORKER_RUNNING before honouring a wake
            // that arrived while this claim was being decided.
            drop(collector);
            drop(ledger_permit);
            drop(running_guard);
            if WAKE_MISSED.swap(false, Ordering::SeqCst) {
                spawn_worker_for_requests_with_clock(state, clock, None);
            }
            return;
        }
        let _collector = collector;
        let _ledger_permit = ledger_permit;
        let started = Instant::now();
        let mut dispatched = 0usize;
        let request_cap = env_usize("CANDLE_INGESTION_RUN_REQUEST_CAP", 8).clamp(1, 100);
        let wall_cap = Duration::from_secs(
            env_usize("CANDLE_INGESTION_RUN_WALL_SECONDS", 1_800).clamp(60, 7_200) as u64,
        );
        let mut request_cap_hit = false;
        while !gate::is_shutting_down(&state.data_root) {
            if dispatched >= request_cap || started.elapsed() >= wall_cap {
                request_cap_hit = dispatched >= request_cap;
                tracing::info!(
                    "candle ingestion run cap reached: requests={dispatched}/{request_cap}, elapsed={:?}/{wall_cap:?}; durable wake continues queued work",
                    started.elapsed()
                );
                break;
            }
            let request = match run_blocking(&state, &manual, |svc, manual| svc.dispatch_for_requests(manual)).await {
                Ok(Some(request)) => request,
                Ok(None) => break,
                Err(error) => {
                    tracing::error!("candle ingestion dispatch failed: {error:#}");
                    break;
                }
            };
            dispatched += 1;
            // One run owns the request/wall budget for every asset. The deadline
            // is observed cooperatively at the request-admission boundary inside
            // `ingest_one_with_clock`; an admitted fetch/write is never dropped
            // mid-commit.
            let result = crate::candle_store::collection_gate::with_deadline(
                started + wall_cap,
                ingest_one_with_clock(&state, &request, clock),
            )
            .await;
            match result {
                Ok(outcome) => {
                    let complete = outcome.complete && outcome.terminal_error.is_none();
                    let progress = if complete {
                        100
                    } else {
                        request.progress_percent
                    };
                    let checkpoint_result = state.candle_ingestion.checkpoint(
                        &request.request_id,
                        outcome.checkpoint.clone(),
                        progress,
                        complete,
                    );
                    match checkpoint_result {
                        Ok(RequestState::Completed)
                            if late_index_finalization_due(&request, clock()) =>
                        {
                            let scope = ControlScope {
                                request_id: Some(request.request_id.clone()),
                                ..ControlScope::default()
                            };
                            let (_, represented_ts) = represented_seoul_day(clock());
                            match state.candle_ingestion.requeue_index_periods_for_finalization(&scope, represented_ts) {
                                Ok(count) if count > 0 => tracing::info!("calendar evidence schedule late completion queued: request_id={}, count={count}", request.request_id),
                                Ok(_) => {},
                                Err(error) => tracing::error!("calendar evidence schedule late finalization queue failed: {error:#}"),
                            }
                        }
                        Ok(_) => {}
                        Err(error) => {
                            tracing::error!("candle ingestion checkpoint failed: {error:#}");
                            break;
                        }
                    }
                    if let Some(message) = &outcome.terminal_error {
                        let _ = state.candle_ingestion.fail(
                            &request.request_id,
                            "coverage_recheck",
                            if message.starts_with("label_unverified:") {
                                "label_unverified"
                            } else {
                                "coverage_unattainable"
                            },
                            message,
                            false,
                        );
                    }
                    if let Err(error)=crate::provider_bad_rows::recheck::finished(&state,&request,Some(&outcome),None,Utc::now()) {
                        tracing::warn!(error_class=%error,"badrow completion metadata pending");
                    }
                }
                Err(error) => {
                    if error.is::<WallClockCap>() {
                        let _ = state.candle_ingestion.fail(
                            &request.request_id,
                            "run_guard",
                            "wall_clock_cap",
                            "E-CTL run wall-clock cap reached; resume from checkpoint next provider-local run",
                            true,
                        );
                        tracing::warn!(
                            "candle ingestion wall-clock cap stopped request {} after {:?}",
                            request.request_id,
                            started.elapsed()
                        );
                        break;
                    }
                    if error.is::<MinuteDispatchHeld>() {
                        if let Err(error) = state.candle_ingestion.defer_minute_dispatch(&request) {
                            tracing::error!("candle ingestion minute deferral failed: {error:#}");
                            break;
                        }
                        continue;
                    }
                    if error.is::<gate::ShuttingDown>() {
                        // The existing restart path recovers the running request.
                        break;
                    }
                    if error
                        .downcast_ref::<crate::series_ledger_store::StoreError>()
                        .is_some()
                    {
                        tracing::warn!(
                            "ingestion storage pending; provider failure unchanged: {error}"
                        );
                        break;
                    }
                    let _ = record_ingestion_failure(
                        &state.candle_ingestion,
                        &request.request_id,
                        &error,
                    );
                    if let Err(finish_error)=crate::provider_bad_rows::recheck::finished(&state,&request,None,Some(&error.to_string()),Utc::now()) {
                        tracing::warn!(error_class=%finish_error,"badrow failure metadata pending");
                    }
                }
            }
        }
        let queued = state.candle_ingestion.snapshot();
        if queued.iter().any(|r| r.state == RequestState::Queued) {
            if let Err(error) = state.candle_ingestion.mark_pending_wake() {
                tracing::error!("candle ingestion pending wake persistence failed: {error:#}");
            }
        }
        if manual.is_none() {
            WAKE_MISSED.store(false, Ordering::SeqCst);
        }
        let continue_run = !gate::is_shutting_down(&state.data_root)
            && match run_blocking(&state, &manual, |svc, manual| svc.has_dispatchable_requests(manual)).await {
                Ok(dispatchable) => dispatchable,
                Err(error) => {
                    tracing::error!("candle ingestion wake eligibility check failed: {error:#}");
                    false
                }
            };
        // Hitting the per-run request cap only recycles the run (releases the
        // collector/ledger permits); queued work continues immediately.
        let pause = run_continuation_pause(request_cap_hit);
        if continue_run && !pause.is_zero() {
            tokio::select! {
                _ = gate::wait_for_shutdown(&state.data_root) => return,
                _ = tokio::time::sleep(pause) => {}
            }
        }
        drop(_collector);
        drop(_ledger_permit);
        drop(running_guard);
        if continue_run {
            spawn_worker_for_requests_with_clock(state, clock, manual);
        } else if WAKE_MISSED.swap(false, Ordering::SeqCst) {
            spawn_worker_for_requests_with_clock(state, clock, None);
        }
    });
}

/// The run's wall-clock budget ended before this request was admitted to the
/// provider; the request resumes from its checkpoint in the next run.
#[derive(Debug)]
struct WallClockCap;
impl std::fmt::Display for WallClockCap {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("wall_clock_cap")
    }
}
impl std::error::Error for WallClockCap {}

fn run_continuation_pause(request_cap_hit: bool) -> Duration {
    if request_cap_hit { Duration::ZERO } else { Duration::from_secs(1) }
}

fn run_deadline_passed() -> bool {
    let now = Instant::now();
    crate::candle_store::collection_gate::deadline_or(now + Duration::from_secs(86_400 * 365)) <= now
}

fn record_ingestion_failure(
    service: &CandleIngestionService,
    request_id: &str,
    error: &anyhow::Error,
) -> Result<()> {
    let label_unverified = error.to_string().contains("label_unverified");
    let coverage_unattainable = error.to_string().contains("coverage_unattainable");
    let finalization_stale = error.to_string().contains("finalization_stale");
    let queue_cap_reached = error.to_string().contains("kis_queue_cap_reached");
    let source_hold = error.chain().any(|cause| {
        cause.to_string().contains("U16 legacy") || cause.to_string().contains("basis_mismatch")
    });
    service.fail(
        request_id,
        "fetch_or_write",
        if label_unverified {
            "label_unverified"
        } else if finalization_stale {
            "finalization_stale"
        } else if coverage_unattainable {
            "coverage_unattainable"
        } else if queue_cap_reached {
            "cap_reached"
        } else {
            "ingestion_failed"
        },
        &format!("{error:#}"),
        !label_unverified && !coverage_unattainable && !finalization_stale && !source_hold
            && !queue_cap_reached,
    )
}

#[derive(Debug)]
pub(crate) struct IngestOutcome {
    pub(crate) checkpoint: Checkpoint,
    pub(crate) complete: bool,
    pub(crate) terminal_error: Option<String>,
}

#[cfg(test)]
pub(crate) async fn ingest_one(state: &EngineState, request: &IngestionRequest) -> Result<IngestOutcome> {
    ingest_one_with_clock(state, request, Utc::now).await
}

async fn ingest_one_with_clock<C>(
    state: &EngineState,
    request: &IngestionRequest,
    clock: C,
) -> Result<IngestOutcome>
where
    C: Fn() -> chrono::DateTime<Utc> + Copy,
{
    use crate::candle_store::collection_gate as gate;
    anyhow::ensure!(
        request.key.asset != "index_kr" || request.source == provider_for(&request.key)?,
        "U16 legacy index request requires from-scratch restart"
    );
    let coordinate_lock = (request.key.asset == "equity_kr").then(|| {
        crate::candle_store::collection_gate::coordinate_lock(
            &state.data_root,
            &request.key.market,
            &request.key.timeframe,
            &request.key.symbol,
        )
    });
    let _coordinate = match &coordinate_lock {
        Some(lock) => Some(lock.lock().await),
        None => None,
    };
    let _slot = if request.key.asset == "equity_kr" {
        Some(
            crate::candle_store::collection_gate::enter(
                state,
                &request.key.timeframe,
                Some(crate::candle_store::collection_gate::deadline_or(
                    Instant::now() + Duration::from_secs(1800),
                )),
            )
            .await
            .ok_or_else(|| {
                if gate::is_shutting_down(&state.data_root) {
                    gate::ShuttingDown.into()
                } else {
                    anyhow!("collection_capacity_wait: collection window exceeded")
                }
            })?,
        )
    } else {
        None
    };
    let _ledger_permit = crate::series_ledger_store::runtime_write(&state.data_root)?;
    crate::provider_bad_rows::recheck::before_fetch(state,request)?;
    let period_staging = staged_krx_period(&request.key);
    let staging = Path::new(&state.data_root).join("candle-ingestion/staging")
        .join(format!("{}.csv", request.request_id));
    if matches!(request.key.asset.as_str(), "index_us" | "bond_security") {
        let lock = crate::backfill_util::file_lock(&staging);
        let _guard = lock.lock().await;
        if staging.try_exists()? {
            // Old paged requests retain a cursor beyond these received rows.
            // Publish through the same validated, permitted WAL writer before fetching.
            let rows: Vec<_> = crate::candle_csv::read_async(staging.clone()).await?.into_iter().map(|r| r.candle).collect();
            let resolved = if request.checkpoint.resolved_symbol.is_empty() {
                request.key.symbol.as_str()
            } else { request.checkpoint.resolved_symbol.as_str() };
            merge_write(&state.data_root, &request.key, resolved, &request.source, &rows).await?;
            std::fs::remove_file(&staging)?;
            crate::backfill_util::sync_parent(&staging)?;
        }
    }
    if period_staging {
        validate_registration_key(&request.key)?;
        anyhow::ensure!(!crate::candle_store::is_ingestion_excluded(&request.key.symbol),
            "KRX period ingestion excluded; original preserved");
        // The previous page-wise equity writer never created this request's
        // staging. Its old nonempty cursor cannot establish a complete prefix.
        anyhow::ensure!(request.checkpoint.cursor.is_empty() || staging.try_exists()?,
            "KRX period staging prefix unverified; preserve request and budget for operator review");
    }
    crate::candle_provenance::scope(async {
        // A pre-existing file is only a short-circuit when it covers the requested
        // boundaries. "has one row" was the false completion that stranded W3.
        let before = coverage_audit_async(&state.data_root, request).await?;
        let finalization_provider_cursor =
            index_period_finalization_provider_cursor(&request.checkpoint.cursor);
        let force_period_finalization = finalization_provider_cursor.is_some();
        if force_period_finalization && request.key.asset == "index_kr" && request.key.timeframe == "D" {
            // Recovery preserves the cursor. Reject an overnight replay before
            // it can fetch today's quote for yesterday's represented date.
            ensure_current_finalization_date(request, clock())?;
        }
        let integrity_recollection = matches!(request.request_source.as_str(),"integrity_recollection"|"provider_bad_row_refetch");
        // A rolling index minute seed is always "covered" by its own store tail,
        // so the generic shortcut would return `coverage_satisfied` and skip the
        // provider window. D537 requires one official poll per promoted slot.
        let rolling_index_minute_seed = request.request_source == "seed_manifest"
            && matches!(request.key.asset.as_str(), "index_kr" | "index_us")
            && request.key.timeframe.ends_with('m');
        if before.target_satisfied && !force_period_finalization && !integrity_recollection
            && !rolling_index_minute_seed
            && !(period_staging && (request.required_start_ts.is_some()
                || request.required_end_ts.is_some() || staging.try_exists()?)) {
            return Ok(IngestOutcome {
                checkpoint: Checkpoint {
                    cursor: "coverage_satisfied".to_string(),
                    resolved_symbol: request.key.symbol.clone(),
                    rows_written: before.rows,
                    last_timestamp: before.last_timestamp,
                    oldest_provider_date: request.checkpoint.oldest_provider_date.clone(),
                },
                complete: true,
                terminal_error: None,
            });
        }

        // The sentinel belongs to E-CTL, not to the provider cursor grammar. The
        // durable request retains it on failure and wraps the provider continuation;
        // the cloned adapter request sees only the actual LS cursor.
        let mut finalization_request;
        let fetch_request = if force_period_finalization {
            finalization_request = request.clone();
            finalization_request.checkpoint.cursor = finalization_provider_cursor
                .expect("finalization cursor checked")
                .to_string();
            &finalization_request
        } else {
            request
        };
        let pending = state.candle_ingestion.ledger.lock().unwrap().badrow_jobs
            .get(&request.request_id).and_then(|job| job.pending.clone());
        let replaying_response = pending.is_some();
        anyhow::ensure!(!gate::is_shutting_down(&state.data_root), gate::ShuttingDown);
        anyhow::ensure!(!run_deadline_passed(), WallClockCap);
        let ncnt = crate::candle_store::minute_ncnt(&request.key.timeframe);
        let classify_ls = request.key.asset == "equity_us"
            && crate::provider_bad_rows::valid_period(Some("us"), &request.key.timeframe);
        let fetched = if let Some(pending) = pending {
            replay_pending_seed(&state.data_root, pending).map_err(|error| *error)
        } else {
            if equity_minute_market(&request.key).is_some() {
                let _targets = crate::collection_targets::lock()?;
                anyhow::ensure!(
                    minute_transport_admitted_locked(&state.data_root, &request.key, gate::paused(&state.data_root)),
                    MinuteDispatchHeld
                );
            }
            crate::candle_ingestion_fetch::fetch(state, fetch_request).await
        };
        let fetched_outcome = match fetched {
            Ok(outcome) => outcome,
            Err(mut error) => {
                if let Some(proof) = error.proof.as_mut() {
                    persist_provider_proof(
                        state.candle_ingestion.data_root(),
                        &request.request_id,
                        proof,
                    )?;
                    crate::provider_bad_rows::recheck::observed_attempt(state,request,proof)?;
                    if classify_ls && proof.http_status>=200 && proof.http_status<300 {
                        let payload:Value=serde_json::from_str(&proof.raw_response).unwrap_or(Value::Null);
                        let field=if ncnt.is_some() {"g3203OutBlock1"} else {"g3204OutBlock1"};
                        if payload[field].is_array() && payload["rsp_cd"].as_str().is_some_and(crate::ls_rest::chart_response_success) {
                            crate::provider_bad_rows::ingestion::classify_with_key(&state.data_root,&request.request_id,
                                &crate::provider_bad_rows::ingestion::Coordinate{market:"us",venue:"us",session:"regular",symbol:&request.key.symbol,period:&request.key.timeframe},
                                request.key.physical_id.as_deref(),
                                proof,None,|ts|Ok(Some(crate::provider_bad_rows::ingestion::ls_store_start_from_raw_end(ts,ncnt))),clock(),replaying_response)?;
                        }
                    }
                    if let Some(admission) = &proof.weekend_admission {
                        admission.isolate(Utc::now().timestamp(), "ingestion_fetch_rejected")?;
                    }
                }
                return Err(error.into());
            }
        };
        let fetched_outcome = if request.key.asset == "index_kr" {
            crate::candle_ingestion_fetch::complete_at_incremental_store_boundary(
                request,
                fetched_outcome,
                incremental_index_store_boundary_async(&state.data_root, request).await?,
            )
        } else {
            fetched_outcome
        };
        let (fetched, provider_complete, provider_cursor, mut provider_proof) =
            match fetched_outcome {
                FetchOutcome::Complete {
                    rows,
                    mut proof,
                    end_proof,
                } => {
                    proof.end_proof = Some(end_proof);
                    let cursor = proof.cursor_after.clone();
                    (rows, true, cursor, proof)
                }
                FetchOutcome::NoData {
                    mut proof,
                    end_proof,
                } => {
                    proof.end_proof = Some(end_proof);
                    persist_provider_proof(
                        state.candle_ingestion.data_root(),
                        &request.request_id,
                        &mut proof,
                    )?;
                    crate::provider_bad_rows::recheck::observed_attempt(state,request,&proof)?;
                    if integrity_recollection && request.request_source!="provider_bad_row_refetch" {
                        return Err(anyhow!(
                    "confirmed_open_recollection_no_data: exact provider response contained no rows"
                ));
                    }
                    let mut count = 0;
                    let resolved_symbol = if request.checkpoint.resolved_symbol.is_empty() {
                        request.key.symbol.clone()
                    } else {
                        request.checkpoint.resolved_symbol.clone()
                    };
                    if force_period_finalization && request.key.asset == "index_kr" {
                        // A terminal empty continuation still completes the
                        // earlier staged pages; the represented row may be on
                        // the first page rather than this empty last page.
                        count = stage_page_and_commit(
                            state.candle_ingestion.data_root(), &request.request_id,
                            &request.key, &resolved_symbol, &request.source, &[], true,
                        ).await?;
                    }
                    let mut represented_row_absent = false;
                    if force_period_finalization && request.key.asset == "index_kr" && request.key.timeframe == "D" {
                        ensure_current_finalization_date(request, clock())?;
                        if !committed_represented_row_exists_async(&state.data_root, request, &resolved_symbol).await? {
                            represented_row_absent = true;
                            tracing::info!("represented row absent, finalization skipped: request_id={}, symbol={}", request.request_id, request.key.symbol);
                        }
                    }
                    proof.rows_written = count as u64;
                    persist_provider_proof(state.candle_ingestion.data_root(), &request.request_id, &mut proof)?;
                    if let Some(admission) = &proof.weekend_admission {
                        admission.complete(Utc::now().timestamp())?;
                    }
                    return Ok(IngestOutcome {
                        checkpoint: Checkpoint {
                            cursor: if represented_row_absent { INDEX_PERIOD_FINALIZATION_NO_ROW } else if force_period_finalization { INDEX_PERIOD_FINALIZATION_DONE } else { "provider_no_data_proved" }.to_string(),
                            resolved_symbol,
                            rows_written: count as u64,
                            last_timestamp: request.checkpoint.last_timestamp,
                            oldest_provider_date: request.checkpoint.oldest_provider_date.clone(),
                        },
                        complete: true,
                        terminal_error: None,
                    });
                }
                FetchOutcome::Partial {
                    rows,
                    resume_cursor,
                    cause,
                    mut proof,
                } => {
                    proof.partial_resume_cursor = resume_cursor.clone();
                    tracing::debug!(
                        "candle ingestion partial page {}: {cause}; resume={resume_cursor}",
                        request.request_id
                    );
                    (rows, false, resume_cursor, proof)
                }
            };
        let resolved_symbol = fetched.resolved_symbol.clone();
        let target = format!(
            "{}/{}/{}/{}",
            request.key.asset, request.key.market, request.key.timeframe, resolved_symbol
        );
        provider_proof.rows_quarantined = fetched.skipped_rows.len() as u64;
        // Persist raw response and the pre-write proof first. If validation rejects
        // the batch, the evidence remains available for reclassification.
        persist_provider_proof(
            state.candle_ingestion.data_root(),
            &request.request_id,
            &mut provider_proof,
        )?;
        crate::provider_bad_rows::recheck::observed_attempt(state,request,&provider_proof)?;
        state.candle_ingestion.retain_badrow_page(&request.request_id,crate::provider_bad_rows::recheck::PendingPage{
            rows:fetched.rows.clone(),resolved_symbol:fetched.resolved_symbol.clone(),proof:provider_proof.clone(),complete:provider_complete,cursor:provider_cursor.clone(),
        })?;
        crate::candle_integrity::quarantine_provider_skips(
            state.candle_ingestion.data_root(),
            &target,
            &request.source,
            &request.request_id,
            &fetched.skipped_rows,
        )?;
        crate::candle_integrity::record_provider_repairs(
            state.candle_ingestion.data_root(),
            &target,
            &request.source,
            &request.request_id,
            &fetched.repaired_rows,
        )?;
        if !fetched.raw_rows.is_empty() {
            crate::candle_integrity::validate_or_quarantine_with_raw(
                state.candle_ingestion.data_root(),
                &target,
                &request.source,
                &fetched.rows,
                Some(&fetched.raw_rows),
            )?;
        }
        crate::candle_provenance::capture(provider_proof.clone());
        let rows = if classify_ls {
            let page=crate::provider_bad_rows::ingestion::classify_with_key(&state.data_root,&request.request_id,
                &crate::provider_bad_rows::ingestion::Coordinate{market:"us",venue:"us",session:"regular",symbol:&request.key.symbol,period:&request.key.timeframe},
                request.key.physical_id.as_deref(),
                &mut provider_proof,None,|ts|Ok(Some(crate::provider_bad_rows::ingestion::ls_store_start_from_raw_end(ts,ncnt))),Utc::now(),replaying_response)?;
            anyhow::ensure!(!page.unknown_date,"provider_row_date_unknown: LS request range unverified");
            crate::provider_bad_rows::ingestion::retain_normal(&fetched.rows,&page)
        } else {fetched.rows};
        let count = crate::provider_bad_rows::ingestion::replay_scope(replaying_response,async {Ok::<usize,anyhow::Error>(if rows.is_empty() && !period_staging && matches!(request.key.asset.as_str(),"equity_kr"|"equity_us") {
            let venue=if request.key.asset=="equity_us" {"us"} else {match request.key.market.as_str() {"krx"|"J"=>"krx","nxt"|"NX"=>"nxt",_=>"unified"}};
            read_canonical_csv_async(if request.key.asset == "equity_us" {
                equity_us_store_path(&state.data_root, &request.key, &request.key.symbol)?
            } else {
                Path::new(&state.data_root).join("candle-store").join(venue).join(&request.key.timeframe).join(format!("{}.csv",request.key.symbol))
            }).await?.len()
        } else {match request.key.asset.as_str() {
            "equity_kr" if period_staging => {
                stage_page_and_commit(&state.data_root, &request.request_id, &request.key,
                    &resolved_symbol, &request.source, &rows, provider_complete).await?
            }
            "equity_kr" => {
                crate::candle_store::merge_write_kis(
                    &state.data_root,
                    &request.key.market,
                    &request.key.timeframe,
                    &request.key.symbol,
                    &rows,
                )
                .await?
            }
            "equity_us" => {
                crate::us_candle_store::merge_write_with_physical_id(
                    &state.data_root,
                    &request.key.timeframe,
                    &request.key.symbol,
                    request.key.physical_id.as_deref(),
                    &rows,
                )
                .await?
            }
            "index_us" | "bond_security" => {
                // Normal non-stock rows are visible even while the provider
                // cursor remains partial; completion stays in provider metadata.
                merge_write(&state.data_root, &request.key, &resolved_symbol,
                    &request.source, &rows).await?
            }
            _ => {
                stage_page_and_commit(
                    state.candle_ingestion.data_root(),
                    &request.request_id,
                    &request.key,
                    &resolved_symbol,
                    &request.source,
                    &rows,
                    provider_complete,
                )
                .await?
            }
        }})}).await?;
        let mut represented_row_absent = false;
        if force_period_finalization
            && provider_complete
            && request.key.asset == "index_kr"
            && request.key.timeframe == "D"
        {
            ensure_current_finalization_date(request, clock())?;
            if !committed_represented_row_exists_async(&state.data_root, request, &resolved_symbol).await? {
                represented_row_absent = true;
                tracing::info!("represented row absent, finalization skipped: request_id={}, symbol={}", request.request_id, request.key.symbol);
            }
        }
        provider_proof.rows_written = count as u64;
        persist_provider_proof(
            state.candle_ingestion.data_root(),
            &request.request_id,
            &mut provider_proof,
        )?;
        if request.key.asset=="equity_kr" && !period_staging {
            crate::candle_store::kis_pages::settle_request(&state.data_root,request,&mut provider_proof)?;
        }
        if let Some(admission) = &provider_proof.weekend_admission {
            if provider_complete {
                admission.complete(Utc::now().timestamp())?;
            } else {
                admission.retry(Utc::now().timestamp(), "ingestion_cursor_pending")?;
            }
        }
        Ok(IngestOutcome {
            checkpoint: Checkpoint {
                cursor: if represented_row_absent {
                    INDEX_PERIOD_FINALIZATION_NO_ROW.to_string()
                } else if force_period_finalization && provider_complete {
                    INDEX_PERIOD_FINALIZATION_DONE.to_string()
                } else if force_period_finalization {
                    index_period_finalization_cursor(&provider_cursor)
                } else {
                    provider_cursor
                },
                resolved_symbol,
                rows_written: count as u64,
                last_timestamp: if period_staging {
                    coverage_audit_async(&state.data_root, request).await?.last_timestamp
                } else { rows.last().map(|row| row.ts) },
                oldest_provider_date: [
                    request.checkpoint.oldest_provider_date.as_str(),
                    provider_proof.oldest_observed_date.as_str(),
                ]
                .into_iter()
                .filter(|date| !date.is_empty())
                .min()
                .unwrap_or_default()
                .to_string(),
            },
            complete: provider_complete,
            terminal_error: if provider_proof.provider_message.starts_with("label_unverified: range traversal complete") {
                Some(provider_proof.provider_message.clone())
            } else if request.key.asset == "index_kr" && provider_complete
                && request.key.timeframe.ends_with('m')
                // D537: a seed-manifest KIS index minute seed is an unbounded
                // rolling series that accumulates one official 102-bar window
                // per slot. Treating it as unattainable made the worker record a
                // non-resumable failure on the first completed window, so the
                // daily promotion could never re-queue it and forward
                // accumulation stopped forever. An explicit bounded demand keeps
                // the terminal unattainable verdict below.
                && request.request_source != "seed_manifest"
                && (request.required_start_ts.is_none() || !coverage_audit_async(&state.data_root, request).await?.target_satisfied) {
                Some("coverage_unattainable: KIS index minute window exhausted (past=Y, max 102, no continuation); P8 실측 이월".into())
            } else { None },
        })
    })
    .await
}

fn ensure_current_finalization_date(
    request: &IngestionRequest,
    now: chrono::DateTime<Utc>,
) -> Result<()> {
    let represented_ts = request
        .required_end_ts
        .map(crate::candle_store::normalize_daily_ts)
        .ok_or_else(|| anyhow!("finalization_stale: represented date is missing"))?;
    let (_, today_ts) = represented_seoul_day(now);
    if represented_ts != today_ts {
        return Err(anyhow!("finalization_stale: request_id={}, represented_ts={represented_ts}, today_ts={today_ts}", request.request_id));
    }
    Ok(())
}

fn committed_represented_row_exists(
    data_root: &str,
    request: &IngestionRequest,
    resolved_symbol: &str,
) -> Result<bool> {
    let represented_ts = request
        .required_end_ts
        .map(crate::candle_store::normalize_daily_ts)
        .ok_or_else(|| anyhow!("index D finalization requires represented date"))?;
    let path = store_path(data_root, &request.key, resolved_symbol)?;
    Ok(crate::candle_csv::read(&path)?
        .iter()
        .any(|row| crate::candle_store::normalize_daily_ts(row.candle.ts) == represented_ts))
}

fn env_usize(name: &str, default: usize) -> usize {
    std::env::var(name)
        .ok()
        .and_then(|value| value.trim().parse::<usize>().ok())
        .unwrap_or(default)
}

#[derive(Clone, Debug)]
pub(crate) struct FetchedSeed {
    pub rows: Vec<Candle>,
    pub skipped_rows: Vec<crate::candle_integrity::ProviderRowSkip>,
    pub repaired_rows: Vec<crate::candle_integrity::ProviderRowRepair>,
    pub raw_rows: Vec<Value>,
    pub resolved_symbol: String,
}

/// Persist content-addressed provider bytes before the reviewable proof. There
/// is intentionally no TTL/cleanup here; deleting bytes while a proof refers to
/// them would make the ledger conclusion impossible to re-examine.
pub(crate) fn persist_provider_proof(
    data_root: &str,
    request_id: &str,
    proof: &mut ProviderProof,
) -> Result<String> {
    persist_provider_proof_with(data_root, request_id, proof, false)
}

/// Persist only the content-addressed raw provider bytes. Reused by the US
/// daily retry storage deferral so a retained response is not stored twice in
/// the large checkpoint file.
pub(crate) fn persist_provider_raw(
    data_root: &str,
    proof: &ProviderProof,
    private: bool,
) -> Result<String> {
    let response_hash = hex::encode(Sha256::digest(proof.raw_response.as_bytes()));
    if proof.response_hash != response_hash {
        return Err(anyhow!(
            "provider proof response hash mismatch: expected={} actual={response_hash}",
            proof.response_hash
        ));
    }
    let raw_relative = format!("candle-ingestion/provider-raw/{response_hash}.json");
    let raw_path = Path::new(data_root).join(&raw_relative);
    if raw_path.exists() {
        let existing = std::fs::read_to_string(&raw_path)
            .with_context(|| format!("read provider raw response {}", raw_path.display()))?;
        if existing != proof.raw_response {
            return Err(anyhow!(
                "provider raw hash collision/ref mismatch at {}",
                raw_path.display()
            ));
        }
    } else {
        crate::backfill_util::write_atomic_with(&raw_path, &proof.raw_response, private)?;
        crate::candle_provenance::mark_durable_immutable(&raw_path);
    }
    Ok(raw_relative)
}

/// `private` creates raw and proof files owner-only from the first byte.
pub(crate) fn persist_provider_proof_with(
    data_root: &str,
    request_id: &str,
    proof: &mut ProviderProof,
    private: bool,
) -> Result<String> {
    let raw_relative = persist_provider_raw(data_root, proof, private)?;
    proof.raw_response_ref = raw_relative;
    persist_provider_proof_document(data_root, request_id, proof, private)
}

/// Persist only the proof document for a raw response the caller has just
/// verified and stored under this proof's content-addressed raw reference.
/// Falls back to the full path when the reference does not match.
pub(crate) fn persist_provider_proof_with_existing_raw(
    data_root: &str,
    request_id: &str,
    proof: &mut ProviderProof,
    private: bool,
) -> Result<String> {
    let expected_raw_ref = format!(
        "candle-ingestion/provider-raw/{}.json",
        proof.response_hash
    );
    if proof.raw_response_ref != expected_raw_ref {
        return persist_provider_proof_with(data_root, request_id, proof, private);
    }
    persist_provider_proof_document(data_root, request_id, proof, private)
}

fn persist_provider_proof_document(
    data_root: &str,
    request_id: &str,
    proof: &ProviderProof,
    private: bool,
) -> Result<String> {
    let response_hash = proof.response_hash.clone();
    let encoded = serde_json::to_string(&serde_json::to_value(proof)?)?;
    let document_hash = crate::candle_csv::sha(encoded.as_bytes());
    let stage = if proof.rows_written == 0 {
        "pre"
    } else {
        "post"
    };
    let proof_path = Path::new(data_root)
        .join("candle-ingestion/provider-proofs")
        .join(format!(
            "{request_id}-{response_hash}-{stage}-{document_hash}.json"
        ));
    crate::candle_provenance::immutable_with(&proof_path, &encoded, private)?;
    Ok(document_hash)
}

fn replay_pending_seed(
    root: &str,
    mut pending: crate::provider_bad_rows::recheck::PendingPage,
) -> std::result::Result<FetchOutcome<FetchedSeed>, Box<FetchError>> {
    pending.proof.raw_response = std::fs::read_to_string(Path::new(root).join(&pending.proof.raw_response_ref))
        .map_err(|error| Box::new(FetchError::from(anyhow::Error::from(error))))?;
    if crate::candle_csv::sha(pending.proof.raw_response.as_bytes()) != pending.proof.response_hash {
        return Err(Box::new(anyhow!("badrow pending response changed").into()));
    }
    let rows = FetchedSeed {
        rows: pending.rows,
        resolved_symbol: pending.resolved_symbol,
        skipped_rows: vec![],
        repaired_rows: vec![],
        raw_rows: vec![],
    };
    Ok(if pending.complete {
        FetchOutcome::Complete {
            end_proof: pending.proof.end_proof.clone().context("pending terminal proof missing")
                .map_err(|error| Box::new(FetchError::from(error)))?,
            rows,
            proof: pending.proof,
        }
    } else {
        FetchOutcome::Partial {
            rows,
            proof: pending.proof,
            resume_cursor: pending.cursor,
            cause: "durable pending response replay".into(),
        }
    })
}

const US_INDEX_AFTER_HOURS_CLEANUP_TIMEFRAMES: [&str; 9] = [
    "1m", "3m", "5m", "10m", "15m", "30m", "60m", "120m", "240m",
];

struct UsIndexAfterHoursCleanupTarget {
    coordinate: String,
    timeframe: &'static str,
    exists: bool,
    before_rows: usize,
    kept_rows: usize,
    removed_rows: usize,
    before_sha256: String,
    after_sha256: String,
    original: String,
    kept: Vec<crate::candle_csv::Row>,
    removed_bytes: String,
}

impl UsIndexAfterHoursCleanupTarget {
    fn missing(coordinate: String, timeframe: &'static str) -> Self {
        Self {
            coordinate,
            timeframe,
            exists: false,
            before_rows: 0,
            kept_rows: 0,
            removed_rows: 0,
            before_sha256: String::new(),
            after_sha256: String::new(),
            original: String::new(),
            kept: Vec::new(),
            removed_bytes: String::new(),
        }
    }

    fn json(&self, status: &str) -> Value {
        if !self.exists {
            return json!({
                "coordinate": self.coordinate,
                "timeframe": self.timeframe,
                "status": "missing",
            });
        }
        json!({
            "coordinate": self.coordinate,
            "timeframe": self.timeframe,
            "status": status,
            "before_rows": self.before_rows,
            "kept_rows": self.kept_rows,
            "removed_rows": self.removed_rows,
            "before_sha256": self.before_sha256,
            "after_sha256": self.after_sha256,
        })
    }
}

fn us_index_after_hours_coordinate(timeframe: &str) -> String {
    format!("candle-store/index/us/{timeframe}/NAS@IXIC.csv")
}

fn inspect_us_index_after_hours_cleanup(
    root: &Path,
) -> Result<Vec<UsIndexAfterHoursCleanupTarget>> {
    let root_str = root
        .to_str()
        .ok_or_else(|| anyhow!("cleanup DATA_ROOT must be UTF-8"))?;
    let windows = crate::index_minute_session::regular_session_window_map(root_str, "us");
    let mut targets = Vec::with_capacity(US_INDEX_AFTER_HOURS_CLEANUP_TIMEFRAMES.len());
    for timeframe in US_INDEX_AFTER_HOURS_CLEANUP_TIMEFRAMES {
        let coordinate = us_index_after_hours_coordinate(timeframe);
        let minutes = crate::index_minute_session::timeframe_minutes(timeframe)
            .ok_or_else(|| anyhow!("unsupported US index cleanup timeframe: {timeframe}"))?;
        let path = root.join(&coordinate);
        if !path.try_exists()? {
            targets.push(UsIndexAfterHoursCleanupTarget::missing(
                coordinate, timeframe,
            ));
            continue;
        }
        crate::candle_wal::check_readable(&path)?;
        let rows = crate::candle_csv::read(&path)?;
        let original = std::fs::read_to_string(&path)?;
        let before_rows = rows.len();
        let mut kept = Vec::new();
        let mut removed = Vec::new();
        for row in rows {
            if crate::index_minute_session::is_regular_index_minute_bar_with_calendar(
                "us",
                minutes,
                row.candle.ts,
                &windows,
            ) {
                kept.push(row);
            } else {
                removed.push(row);
            }
        }
        let removed_rows = removed.len();
        if removed_rows > 0 {
            anyhow::ensure!(
                !kept.is_empty(),
                "D545 cleanup refuses empty kept history: {coordinate}"
            );
            anyhow::ensure!(
                kept.len().saturating_mul(2) >= before_rows,
                "D545 cleanup refuses partial history: {coordinate} (before={before_rows}, kept={}, removed={removed_rows})",
                kept.len()
            );
        }
        let after = kept
            .iter()
            .map(crate::candle_csv::Row::encode)
            .collect::<String>();
        let before_sha256 = crate::candle_csv::sha(original.as_bytes());
        let after_sha256 = if removed_rows == 0 {
            before_sha256.clone()
        } else {
            crate::candle_csv::sha(after.as_bytes())
        };
        let removed_bytes = removed
            .iter()
            .map(crate::candle_csv::Row::encode)
            .collect::<String>();
        targets.push(UsIndexAfterHoursCleanupTarget {
            coordinate,
            timeframe,
            exists: true,
            before_rows,
            kept_rows: kept.len(),
            removed_rows,
            before_sha256,
            after_sha256,
            original,
            kept,
            removed_bytes,
        });
    }
    Ok(targets)
}

pub(crate) fn plan_us_index_after_hours_cleanup(root: &Path) -> Result<Value> {
    let root = std::fs::canonicalize(root)?;
    let targets = inspect_us_index_after_hours_cleanup(&root)?;
    let total_removed: usize = targets.iter().map(|target| target.removed_rows).sum();
    let files_to_update = targets
        .iter()
        .filter(|target| target.exists && target.removed_rows > 0)
        .count();
    Ok(json!({
        "mode": "dry-run",
        "total_removed": total_removed,
        "files_to_update": files_to_update,
        "targets": targets.iter().map(|target| target.json("present")).collect::<Vec<_>>(),
    }))
}

fn normalized_cleanup_path(path: &Path) -> Result<PathBuf> {
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()?.join(path)
    };
    let mut existing = absolute;
    let mut tail = Vec::new();
    while !existing.exists() {
        let Some(name) = existing.file_name() else {
            return Err(anyhow!("invalid cleanup path: {}", path.display()));
        };
        tail.push(name.to_os_string());
        let Some(parent) = existing.parent() else {
            return Err(anyhow!("invalid cleanup path: {}", path.display()));
        };
        existing = parent.to_path_buf();
    }
    let mut normalized = std::fs::canonicalize(&existing)?;
    for part in tail.into_iter().rev() {
        normalized.push(part);
    }
    Ok(normalized)
}

pub(crate) fn apply_us_index_after_hours_cleanup(
    root: &Path,
    backup_dir: &Path,
) -> Result<Value> {
    let root = std::fs::canonicalize(root)?;
    let backup_dir = normalized_cleanup_path(backup_dir)?;
    anyhow::ensure!(
        backup_dir != root && !backup_dir.starts_with(&root),
        "cleanup backup_dir must be outside DATA_ROOT"
    );
    let root_str = root
        .to_str()
        .ok_or_else(|| anyhow!("cleanup DATA_ROOT must be UTF-8"))?;
    let windows = crate::index_minute_session::regular_session_window_map(root_str, "us");
    let mut existing_coords = Vec::new();
    for timeframe in US_INDEX_AFTER_HOURS_CLEANUP_TIMEFRAMES {
        let coordinate = us_index_after_hours_coordinate(timeframe);
        if root.join(&coordinate).try_exists()? {
            existing_coords.push(coordinate);
        }
    }
    if !existing_coords.is_empty() {
        crate::candle_wal::recover_coordinates(root_str, &existing_coords)?;
    }
    let mut targets = inspect_us_index_after_hours_cleanup(&root)?;
    let runtime = tokio::runtime::Builder::new_current_thread().build()?;
    let mut files_updated = 0usize;
    let mut total_removed = 0usize;
    runtime.block_on(async {
        for target in &mut targets {
            if !target.exists || target.removed_rows == 0 {
                continue;
            }
            let path = root.join(&target.coordinate);
            let target_backup = backup_dir.join(target.timeframe);
            crate::candle_provenance::immutable(
                &target_backup.join("original.csv"),
                &target.original,
            )?;
            crate::candle_provenance::immutable(
                &target_backup.join("removed.csv"),
                &target.removed_bytes,
            )?;
            let manifest = json!({
                "coordinate": target.coordinate,
                "timeframe": target.timeframe,
                "before_rows": target.before_rows,
                "kept_rows": target.kept_rows,
                "removed_rows": target.removed_rows,
                "before_sha256": target.before_sha256,
                "after_sha256": target.after_sha256,
            });
            crate::candle_provenance::immutable(
                &target_backup.join("manifest.json"),
                &serde_json::to_string_pretty(&manifest)?,
            )?;
            let permit = crate::series_ledger_store::runtime_write(root_str)?;
            let lock = crate::backfill_util::file_lock(&path);
            let _guard = lock.lock().await;
            let kept = std::mem::take(&mut target.kept);
            crate::candle_wal::merge_runtime(
                &permit,
                root_str,
                &path,
                kept,
                target.timeframe,
                crate::candle_wal::MergeMode::Replace,
            )?;
            drop(_guard);
            drop(permit);
            crate::candle_wal::check_readable(&path)?;
            anyhow::ensure!(
                crate::candle_wal::is_committed(root_str, &target.coordinate)?,
                "D545 cleanup commit not settled: {}",
                target.coordinate
            );
            let stored = crate::candle_csv::read(&path)?;
            anyhow::ensure!(
                stored.len() == target.kept_rows,
                "D545 cleanup row count mismatch: {} expected={} actual={}",
                target.coordinate,
                target.kept_rows,
                stored.len()
            );
            let post_minutes = crate::index_minute_session::timeframe_minutes(&target.timeframe)
                .ok_or_else(|| {
                    anyhow!(
                        "unsupported US index cleanup timeframe: {}",
                        target.timeframe
                    )
                })?;
            anyhow::ensure!(
                stored.iter().all(|row| {
                    crate::index_minute_session::is_regular_index_minute_bar_with_calendar(
                        "us",
                        post_minutes,
                        row.candle.ts,
                        &windows,
                    )
                }),
                "D545 cleanup left after-hours rows: {}",
                target.coordinate
            );
            files_updated += 1;
            total_removed += target.removed_rows;
        }
        Ok::<(), anyhow::Error>(())
    })?;
    Ok(json!({
        "mode": "apply",
        "backup_dir": backup_dir.to_string_lossy().to_string(),
        "total_removed": total_removed,
        "files_updated": files_updated,
        "targets": targets.iter().map(|target| {
            let status = if !target.exists {
                "missing"
            } else if target.removed_rows > 0 {
                "updated"
            } else {
                "unchanged"
            };
            target.json(status)
        }).collect::<Vec<_>>(),
    }))
}

pub(crate) fn run_us_index_after_hours_cleanup_cli(args: &[String]) -> Result<()> {
    let valid_args = match args.first().map(String::as_str) {
        Some("dry-run") => args.len() == 2,
        Some("apply") => args.len() == 3,
        _ => false,
    };
    anyhow::ensure!(
        valid_args,
        "usage: --cleanup-us-index-after-hours dry-run DATA_ROOT | --cleanup-us-index-after-hours apply DATA_ROOT BACKUP_DIR"
    );
    let root = Path::new(&args[1]);
    // Owner flock excludes the running engine and other offline tools. No
    // namespace creation and no EngineState, dotenv, client or network setup.
    let _owner = crate::series_ledger_store::StoreHandle::open_existing_owner(
        root,
        &crate::series_ledger_store::Caps::default(),
        Arc::new(crate::data_integrity_ledger::series_identity_for_store_ref),
    )?;
    let output = if args[0] == "dry-run" {
        plan_us_index_after_hours_cleanup(root)?
    } else {
        apply_us_index_after_hours_cleanup(root, Path::new(&args[2]))?
    };
    println!("{}", serde_json::to_string_pretty(&output)?);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    // Worker tests share the process-wide WORKER_RUNNING even with separate data roots.
    static WORKER_TEST_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

    #[test]
    fn b26_us_direct_minute_gap_uses_store_timestamp_and_input_window() {
        use crate::backtester::{provider_gaps::GapContext, RunRequest};
        use crate::historical_reader::{AssetClass, HistoricalCandleCache, HistoricalKey};
        use crate::provider_bad_rows as state;
        let root_dir = crate::test_temp::TestTempDir::new("b26-provider-gaps");
        let root = root_dir.to_path_buf();
        let root_str = root_dir.as_str();
        let _owner = crate::series_ledger_store::test_owner(&root);
        state::tests::initialize(root_str);
        let ts = |time| crate::us_session::local_yyyymmdd_hhmmss_to_epoch("20260909", time);
        let mut values = Vec::new();
        for end in ["040500", "200000", "200500"] {
            values.push(serde_json::json!({"date":"20260909","loctime":end,"open":100,"high":1,"low":90,"close":105,"exevol":10}));
        }
        let raw = serde_json::json!({"rsp_cd":"00000","g3203OutBlock1":values}).to_string();
        let mut proof = ProviderProof { provider:"ls".into(), endpoint_tr:"g3203".into(),
            response_hash:crate::candle_csv::sha(raw.as_bytes()),raw_response:raw,
            response_at:"2026-09-10T00:00:00Z".into(),http_status:200,..Default::default() };
        state::ingestion::classify(root_str, "b26-native-gaps", &state::ingestion::Coordinate {
            market:"us", venue:"us", session:"regular", symbol:"AAPL", period:"5m",
        }, &mut proof, None, |end| Ok(Some(end - 300)), Utc::now(), false).unwrap();

        let key = HistoricalKey { asset:AssetClass::EquityUs, market:"us".into(), symbol:"AAPL".into(), timeframe:"5m".into(), physical_id: None, identity_map_revision: None };
        let present = Candle::new(ts("040000"),100.,110.,90.,105.,10.);
        let path = key.store_path(root_str).unwrap();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, crate::candle_csv::Row::legacy(present).encode()).unwrap();
        let (_, snapshot) = crate::series_fetch::freshness::load_proven(root_str).unwrap();
        let cache = HistoricalCandleCache::new();
        let (_, generation) = cache.load_required_with_generation(root_str, key, "b26-native-gaps", None, None,
            &snapshot, || Ok(vec![present])).unwrap();
        let req = RunRequest { market:"us".into(), symbols:vec!["AAPL".into()], interval:"5m".into(),
            session:Some("regular".into()), start_date:"2026-09-09".into(), end_date:"2026-09-09".into(), ..Default::default() };
        let context = GapContext::capture(root_str).unwrap();
        context.observe(root_str, &req, "AAPL", "5m", &generation, None).unwrap();
        let summary = context.result();
        assert!(summary.determinate);
        assert_eq!(summary.unhandled_count, 1);
        assert_eq!(summary.items[0].bucket, ts("195500").to_string());
        assert_eq!(summary.items[0].session, "after");
    }

    #[tokio::test]
    async fn b26_us_empty_selected_range_reaches_all_provider_gaps_classification() {
        use crate::backtester::{load_candle_map, provider_gaps::GapContext, RunRequest};
        use crate::provider_bad_rows;
        use crate::us_session::{local_yyyymmdd_hhmmss_from_epoch, local_yyyymmdd_hhmmss_to_epoch};

        let temp = crate::us_ticker_identity::tests::TempRoot::new();
        let root = &temp.0;
        let data_root = root.to_str().unwrap();
        let day = chrono::NaiveDate::from_ymd_opt(2026, 9, 9).unwrap();
        let ledger = crate::data_integrity_ledger::MarketCalendarLedger {
            schema_version: 2,
            writer_revision: crate::data_integrity_ledger::HOLIDAY_WRITER_REVISION.into(),
            generated_at: "b26-fixture".into(),
            entries: vec![crate::candle_expectations::tests::ordinary("us", "regular", day)],
        };
        let calendar = root.join("shared/market-calendar/market-ledger.json");
        std::fs::create_dir_all(calendar.parent().unwrap()).unwrap();
        std::fs::write(calendar, serde_json::to_vec(&ledger).unwrap()).unwrap();
        let _owner = crate::series_ledger_store::test_owner(root);
        provider_bad_rows::tests::initialize(data_root);

        let path = root.join("candle-store/us/30m/AAPL.csv");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let prior = local_yyyymmdd_hhmmss_to_epoch("20260908", "093000");
        let candle = Candle::new(prior, 100., 110., 90., 105., 10.);
        std::fs::write(path, crate::candle_csv::Row::legacy(candle).encode()).unwrap();

        // The requested day has 32 direct bars across premarket, regular and after-hours.
        let open = local_yyyymmdd_hhmmss_to_epoch("20260909", "040000");
        let width = 30 * 60;
        let rows: Vec<_> = (1..=32)
            .map(|slot| {
                let (date, end) = local_yyyymmdd_hhmmss_from_epoch(open + slot * width);
                json!({"date": date, "loctime": end, "open": 100, "high": 1,
                    "low": 90, "close": 105, "exevol": 10})
            })
            .collect();
        let raw = json!({"rsp_cd": "00000", "g3203OutBlock1": rows}).to_string();
        let now = Utc.with_ymd_and_hms(2026, 9, 10, 0, 0, 0).unwrap();
        let mut proof = ProviderProof {
            provider: "ls".into(),
            endpoint_tr: "g3203".into(),
            response_hash: crate::candle_csv::sha(raw.as_bytes()),
            raw_response: raw,
            response_at: now.to_rfc3339(),
            http_status: 200,
            ..Default::default()
        };
        provider_bad_rows::ingestion::classify(
            data_root,
            "b26-us-all-provider-gaps",
            &provider_bad_rows::ingestion::Coordinate {
                market: "us",
                venue: "us",
                session: "regular",
                symbol: "AAPL",
                period: "30m",
            },
            &mut proof,
            None,
            |end| Ok(Some(end - width)),
            now,
            false,
        )
        .unwrap();

        let context = Arc::new(GapContext::capture(data_root).unwrap());
        let req = RunRequest {
            market: "us".into(),
            symbols: vec!["AAPL".into()],
            interval: "30m".into(),
            session: Some("regular".into()),
            start_date: "2026-09-09".into(),
            end_date: "2026-09-09".into(),
            provider_gap_context: Some(Arc::clone(&context)),
            ..Default::default()
        };
        let error = load_candle_map(data_root, &req).await.unwrap_err().to_string();
        assert_eq!(context.result().unhandled_count, 32, "{error}");
        assert!(error.contains("요청 구간 전체가 공급자 오류 빈칸: 32개"), "{error}");
    }

    #[tokio::test]
    async fn b26_measures_encoder_bytes_with_daytime_rows() {
        use crate::backtester::{provider_gaps::filter_backtest_minutes, CandleInterval, RunRequest};
        use serde_json::json;
        let root_dir = crate::test_temp::TestTempDir::new("b26-encoder-bytes");
        let root = root_dir.to_path_buf();
        let _owner = crate::series_ledger_store::test_owner(&root);
        let root_str = root_dir.as_str();
        let start = crate::us_session::local_yyyymmdd_hhmmss_to_epoch("20260908", "200000");
        // One synthetic trading day, with two low-liquidity daytime hours omitted.
        let starts: Vec<_> = (0..1440).filter(|m| !(240..360).contains(m)).map(|m| start + m * 60).collect();
        let raw_rows: Vec<_> = starts.iter().enumerate().map(|(i, start)| {
            let (date, time) = crate::us_session::local_yyyymmdd_hhmmss_from_epoch(start + 60);
            let close = ["107", "107.25", "107.28125"][i % 3];
            let volume = [9, 12500, 1820521][i % 3];
            json!({"date":date,"loctime":time,"open":"100.1250","high":"120.3750","low":"90.0625",
                "close":close,"exevol":volume,"amount":volume * 107})
        }).collect();
        let mut candles = Vec::new();
        let mut pages = Vec::new();
        let mut raw_bytes = 0;
        for (index, page) in raw_rows.chunks(500).enumerate() {
            let first = &page[0];
            let payload = json!({
                "rsp_cd":"00000","rsp_msg":"조회완료",
                "g3203OutBlock":{"delaygb":"R","keysymbol":"82AAPL","exchcd":"82","symbol":"AAPL",
                    "cts_date":first["date"],"cts_time":first["loctime"],"rec_count":page.len(),
                    "preopen":"100.0000","prehigh":"120.3750","prelow":"90.0625","preclose":"107.0000",
                    "prevolume":167560688,"open":"100.1250","high":"120.3750","low":"90.0625","close":"107.0000",
                    "s_time":"200000","e_time":"180000","timediff":"-13"},
                "g3203OutBlock1":page
            });
            let raw = payload.to_string();
            let mut proof = ProviderProof {
                provider: "ls".into(), endpoint_tr: "g3203".into(), http_status: 200,
                response_hash: crate::candle_csv::sha(raw.as_bytes()), raw_response: raw,
                request_hash: crate::candle_csv::sha(format!("fixture-page-{index}").as_bytes()),
                response_at: "2026-09-10T00:00:00Z".into(), ..Default::default()
            };
            persist_provider_proof(root_str, &format!("b26-encoding-{index}"), &mut proof).unwrap();
            raw_bytes += std::fs::metadata(root.join(&proof.raw_response_ref)).unwrap().len();
            let mut received = crate::ls_rest::parse_g3203_candles(&payload);
            crate::ls_overseas_chart::relabel_minute_bars_to_interval_start(&mut received, 1);
            candles.extend(crate::us_candle_store::settled_store_bars(&received, "1m", Utc::now().timestamp()));
            pages.push(proof);
        }
        let coordinate = "candle-store/us/1m/AAPL.csv";
        let path = root.join(coordinate);
        let rows = crate::candle_provenance::attribute_with(root_str, coordinate, &candles, "1m", pages).unwrap();
        let proof_bytes = std::fs::metadata(crate::candle_provenance::path(root_str, &rows[0].proof_id)).unwrap().len();
        let csv_bytes: usize = rows.iter().map(|row| row.encode().len()).sum();
        let permit = crate::series_ledger_store::runtime_write(root_str).unwrap();
        assert_eq!(crate::candle_wal::merge_runtime(&permit, root_str, &path, rows.as_slice(), "1m", crate::candle_wal::MergeMode::Upsert).unwrap(), 1320);
        assert_eq!(std::fs::metadata(&path).unwrap().len(), csv_bytes as u64);
        let wal = std::fs::read(crate::candle_wal::wal_path(root_str, coordinate)).unwrap();
        assert!(wal.starts_with(b"NCW2"));
        crate::candle_wal::test_committed_receipt(root_str, coordinate);
        let req = RunRequest { market: "us".into(), symbols: vec!["AAPL".into()], ..Default::default() };
        let consumed = filter_backtest_minutes(candles, &req, CandleInterval::Minute(1));
        assert_eq!(starts.len(), 1320);
        assert_eq!(consumed.len(), 960);
        assert_eq!(crate::us_session::local_yyyymmdd_hhmmss_from_epoch(consumed[0].ts), ("20260909".into(), "040000".into()));
        assert_eq!(crate::us_session::local_yyyymmdd_hhmmss_from_epoch(consumed[959].ts), ("20260909".into(), "195900".into()));
        println!("B26 encoders: raw_pages=3 raw_rows={} raw_bytes={raw_bytes} csv_rows={} csv_bytes={csv_bytes} proof_bytes={proof_bytes} active_wal_bytes={} consumed_rows={}", starts.len(), rows.len(), wal.len(), consumed.len());
        drop(permit);
    }

    #[test]
    fn uncover_d5_mismatched_new_registration_preserves_existing_ledger() {
        let (root,service)=service("uncover-market-symbol");
        crate::collection_targets::test_admit(&root,&["005930"],&["AAPL"]);
        let key=|asset:&str,market:&str,symbol:&str|IngestionKey{asset:asset.into(),market:market.into(),symbol:symbol.into(),timeframe:"D".into(),physical_id: None,identity_map_revision: None};
        service.register(key("equity_kr","krx","005930"),"user_registration").unwrap();
        let before=std::fs::read(&service.path).unwrap();
        let requests=serde_json::to_value(service.snapshot()).unwrap();
        for input in [key("equity_kr","krx","AAPL"),key("equity_kr","us","005930"),key("equity_us","krx","AAPL")] {
            assert!(service.register(input,"consumer_store_miss").unwrap_err().to_string().contains("asset/market/symbol mismatch"));
            assert_eq!(std::fs::read(&service.path).unwrap(),before);
            assert_eq!(serde_json::to_value(service.snapshot()).unwrap(),requests);
        }
        for input in [key("equity_kr","krx","0009K0"),key("equity_kr","nxt","005930"),
            key("equity_kr","J","005930"),key("equity_kr","NX","005930"),key("equity_kr","UN","005930"),
            key("equity_us","us","AAPL"),key("equity_us","nas","AAPL"),key("equity_us","nys","AAPL"),key("equity_us","ams","AAPL"),
            key("index_kr","krx","001")] {
            validate_registration_key(&input).unwrap();
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn unit2_worker_liveness_clears_when_unpolled_future_is_dropped() {
        let running=AtomicBool::new(true);
        let guard=WorkerRunningGuard(&running);
        let future=async move {let _guard=guard;std::future::pending::<()>().await;};
        drop(future);
        assert!(!running.load(Ordering::Acquire));
    }

    #[tokio::test]
    async fn mk2_fix1_ingestion_admitted_during_campaign_and_contention_is_not_credentials() {
        use crate::candle_store::collection_gate;
        let app = axum::Router::new().route(
            "/v2/capabilities",
            axum::routing::get(|| async {
                axum::Json(
                    json!({"key_pool":"v1","trs":{"t8451":{"healthy_keys":1,"unique_keys":1}}}),
                )
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let (root, service) = service("mk2-fix1-ingestion");
        crate::collection_targets::test_admit(&root, &["005930"], &[]);
        let _owner = crate::series_ledger_store::test_owner(&root);
        let state = offline_engine(
            &root,
            service,
            crate::ls_rest::LsAuth::test_fixture_at(&format!("http://{address}")),
        );
        let (id, _) = state
            .candle_ingestion
            .register_required(
                IngestionKey {
                    asset: "equity_kr".into(),
                    market: "krx".into(),
                    symbol: "005930".into(),
                    timeframe: "D".into(),

                    physical_id: None,
                    identity_map_revision: None,},
                "consumer_store_miss",
                None,
                None,
            )
            .unwrap();
        let request = state
            .candle_ingestion
            .snapshot()
            .into_iter()
            .find(|r| r.request_id == id)
            .unwrap();
        let campaign: Vec<_> = (0..4)
            .map(|_| collection_gate::try_enter(&state.data_root, "D", 4, 4).unwrap())
            .collect();
        // This is the actual ingestion entry, including its coordinate lock and
        // shared gate. Provider lookup after admission uses a closed local mock.
        let mut ingestion = Box::pin(collection_gate::with_deadline(
            Instant::now() + Duration::from_secs(2),
            ingest_one(&state, &request),
        ));
        assert!(
            tokio::time::timeout(Duration::from_millis(30), &mut ingestion)
                .await
                .is_err()
        );
        drop(campaign);
        assert!(collection_gate::try_enter(&state.data_root, "D", 1, 4).is_none());
        let result = tokio::time::timeout(Duration::from_secs(1), ingestion)
            .await
            .expect("queued ingestion must progress while campaign has work");
        if let Err(error) = result {
            assert!(!error.to_string().contains("collection window exceeded"));
        }
        let held: Vec<_> = (0..4)
            .map(|_| collection_gate::try_enter(&state.data_root, "D", 4, 4).unwrap())
            .collect();
        let error = collection_gate::with_deadline(
            Instant::now() + Duration::from_millis(20),
            ingest_one(&state, &request),
        )
        .await
        .expect_err("capacity deadline");
        assert!(error.to_string().contains("collection_capacity_wait"));
        assert!(!error.to_string().contains("credential_unavailable"));
        drop(held);
        server.abort();
        std::fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn paused_boot_miss_manual_scope_and_resume_preserve_values() {
        let _worker_test = WORKER_TEST_LOCK.lock().await;
        use std::sync::Mutex;
        async fn idle() {
            tokio::task::yield_now().await;
            tokio::time::timeout(Duration::from_secs(30), async {
                while worker_running() { tokio::time::sleep(Duration::from_millis(10)).await; }
            }).await.unwrap();
        }
        async fn completed(state: &Arc<EngineState>, id: &str) {
            tokio::time::timeout(Duration::from_secs(30), async {
                loop {
                    let request = state.candle_ingestion.snapshot().into_iter().find(|r| r.request_id==id).unwrap();
                    assert_ne!(request.state, RequestState::Failed, "{request:?}");
                    if request.state==RequestState::Completed { break; }
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
            }).await.unwrap();
            idle().await;
        }
        let calls = Arc::new(Mutex::new(Vec::<String>::new()));
        let counted = calls.clone();
        let app = axum::Router::new().route("/internal/candle-ingestion/domestic-equity/:symbol",
            axum::routing::get(move |AxumPath(symbol): AxumPath<String>| {
                counted.lock().unwrap().push(symbol);
                async move {
                    let raw=json!({"rt_cd":"0","output2":[{"stck_bsop_date":"20260914","stck_oprc":"100","stck_hgpr":"110","stck_lwpr":"90","stck_clpr":"105","acml_vol":"2"}]}).to_string();
                    Json(json!({"raw_response":raw,"response_sha256":crate::candle_csv::sha(raw.as_bytes()),"request":{}}))
                }
            }));
        let listener=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url=format!("http://{}",listener.local_addr().unwrap());
        let server=tokio::spawn(async move {axum::serve(listener,app).await.unwrap()});
        let (root, service)=service("paused-scope");
        let _owner=crate::series_ledger_store::test_owner(&root);
        crate::provider_bad_rows::tests::initialize(root.to_str().unwrap());
        let ts=integrity_date_timestamp("20260914").unwrap();
        let key=|symbol: &str| IngestionKey {asset:"equity_kr".into(),market:"krx".into(),symbol:symbol.into(),timeframe:"W".into(),
                physical_id: None,
                identity_map_revision: None,};
        let scope=|id: &str| ControlScope {request_id:Some(id.into()),..Default::default()};
        // Even a formerly manual request must not gain a new startup grant.
        let (old, _)=service.register_required(key("005930"),"user_registration",Some(ts),Some(ts)).unwrap();
        service.start(&scope(&old)).unwrap();
        drop(service);
        crate::candle_store::collection_gate::control(root.to_str().unwrap(),"drain").unwrap();
        let reopened=CandleIngestionService::open(root.to_str().unwrap()).unwrap();
        let mut engine=offline_engine(&root,reopened,crate::ls_rest::LsAuth::test_fixture_at(&url));
        engine.gateway_internal_url=url;
        let state=Arc::new(engine);
        bootstrap(state.clone());
        idle().await;
        assert!(calls.lock().unwrap().is_empty());
        let retained=state.candle_ingestion.snapshot().into_iter().find(|r| r.request_id==old).unwrap();
        assert_eq!((retained.state,retained.attempt),(RequestState::Queued,0));
        let body: StoreMissBody=serde_json::from_value(json!({"key":{"asset":"equity_kr","market":"krx","symbol":"000660","timeframe":"W"},"required_start_ts":ts,"required_end_ts":ts})).unwrap();
        let (_,Json(miss))=store_miss_handler(State(state.clone()),Json(body)).await.unwrap();
        let automatic=miss["ingestion"]["request_id"].as_str().unwrap().to_owned();
        assert_eq!(miss["ingestion"]["state"],"new");
        state.candle_ingestion.start(&scope(&automatic)).unwrap(); // automatic queue promotion, no HTTP grant
        spawn_worker(state.clone());idle().await;
        assert!(calls.lock().unwrap().is_empty());
        let body: RegistrationBody=serde_json::from_value(json!({"asset":"equity_kr","market":"krx","symbol":"035420","timeframe":"W","required_start_ts":ts,"required_end_ts":ts})).unwrap();
        let (_,Json(registered))=registration_handler(State(state.clone()),Json(body)).await.unwrap();
        completed(&state,registered["request_id"].as_str().unwrap()).await;
        assert_eq!(*calls.lock().unwrap(),vec!["035420"]);
        for id in [&old,&automatic] {
            let r=state.candle_ingestion.snapshot().into_iter().find(|r| &r.request_id==id).unwrap();
            assert_eq!((r.state,r.attempt),(RequestState::Queued,0));
        }
        assert_eq!(crate::candle_store::read_candles(root.to_str().unwrap(),"krx","W","035420"),vec![Candle::new(ts,100.,110.,90.,105.,2.)]);
        // A fresh manual checkpoint retry keeps its consumer provenance, but its
        // exact request ID is authorized. The other queued ID stays untouched.
        state.candle_ingestion.fail(&automatic,"fixture","retry","retry",true).unwrap();
        let body: ControlBody=serde_json::from_value(json!({"scope":{"request_id":automatic},"idempotency_key":"manual-scope-retry","restart_mode":"checkpoint"})).unwrap();
        let _ = control_handler(State(state.clone()),AxumPath("restart".into()),Json(body)).await.unwrap();
        completed(&state,&automatic).await;
        assert_eq!(*calls.lock().unwrap(),vec!["035420","000660"]);
        let r=state.candle_ingestion.snapshot().into_iter().find(|r|r.request_id==old).unwrap();
        assert_eq!((r.state,r.attempt),(RequestState::Queued,0));
        assert_eq!(state.candle_ingestion.snapshot().into_iter().find(|r|r.request_id==automatic).unwrap().request_source,"consumer_store_miss");
        let _ = crate::candle_store::collection_gate::post_handler(State(state.clone()),AxumPath("resume".into())).await.unwrap();
        completed(&state,&old).await;
        assert_eq!(*calls.lock().unwrap(),vec!["035420","000660","005930"]);
        assert!(!crate::candle_store::collection_gate::paused(root.to_str().unwrap()));
        server.abort();std::fs::remove_dir_all(root).unwrap();
    }

    fn service(name: &str) -> (crate::test_temp::TestTempDir, CandleIngestionService) {
        let root = crate::test_temp::TestTempDir::new(&format!("candle-ingestion-{name}"));
        let service = CandleIngestionService::open(&root.to_string_lossy()).unwrap();
        (root, service)
    }

    fn bt116_state_of(
        service: &CandleIngestionService,
        asset: &str,
        timeframe: &str,
        symbol: &str,
    ) -> (RequestState, String) {
        service
            .ledger
            .lock()
            .unwrap()
            .requests
            .iter()
            .find(|request| {
                request.key.asset == asset
                    && request.key.timeframe == timeframe
                    && request.key.symbol == symbol
            })
            .map(|request| (request.state, request.checkpoint.cursor.clone()))
            .unwrap()
    }

    #[test]
    fn degate_registration_preserves_requested_period_labels_without_calendar() {
        let (root, service) = service("degate-datepin");
        crate::collection_targets::test_admit(&root, &["005930"], &["AAPL"]);
        assert!(!root.join("shared/market-calendar/market-ledger.json").exists());
        for (asset, market, symbol, period, start, end) in [
            ("equity_kr", "krx", "005930", "W", "20250106", "20261012"),
            ("equity_kr", "nxt", "005930", "M", "20250101", "20261001"),
            ("index_kr", "krx", "001", "Y", "20250101", "20260101"),
            ("equity_us", "us", "AAPL", "W", "20250106", "20261012"),
        ] {
            let key = IngestionKey { asset: asset.into(), market: market.into(), symbol: symbol.into(), timeframe: period.into(),
                             physical_id: None,
                             identity_map_revision: None,};
            let mut body = RegistrationBody { asset: asset.into(), market: market.into(), symbol: symbol.into(), timeframe: period.into(),
                required_start_ts: Some(integrity_date_timestamp(start).unwrap()),
                required_end_ts: Some(integrity_date_timestamp(end).unwrap()) };
            let expected_dates = (start.to_string(), end.to_string());
            let end = body.validate_required_range(&key).unwrap();
            assert_eq!(end, body.required_end_ts);
            let (id, _) = service.register_required(key.clone(), "user_registration", body.required_start_ts, end).unwrap();
            let reopened = CandleIngestionService::open(root.to_str().unwrap()).unwrap();
            let saved = reopened.snapshot().into_iter().find(|r| r.request_id == id).unwrap();
            assert_eq!((saved.required_start_ts, saved.required_end_ts), (body.required_start_ts, end));
            if asset == "equity_us" {
                assert_eq!(crate::candle_ingestion_fetch::equity_request_dates(
                    &saved, crate::candle_ingestion_fetch::MarketClock::NewYork), expected_dates);
            }
            body.required_end_ts = end.map(|ts| ts + 1);
            assert!(body.validate_required_range(&key).is_err());
            body.required_end_ts = None;
            assert!(body.validate_required_range(&key).is_err());
            body.required_start_ts = None;
            assert_eq!(body.validate_required_range(&key).unwrap(), None);
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn datepin_registration_range_survives_reopen_and_rejects_conflicting_duplicate() {
        let (root, service) = service("datepin-persistence");
        crate::collection_targets::test_admit(&root, &["005930", "000660"], &[]);
        let key = IngestionKey { asset: "equity_kr".into(), market: "krx".into(), symbol: "005930".into(), timeframe: "W".into(),
                         physical_id: None,
                         identity_map_revision: None,};
        let start = Some(integrity_date_timestamp("20250106").unwrap());
        let end = Some(integrity_date_timestamp("20261005").unwrap());
        let (id, duplicate) = service.register_required(key.clone(), "user_registration", start, end).unwrap();
        assert!(!duplicate);
        drop(service);
        let reopened = CandleIngestionService::open(root.to_str().unwrap()).unwrap();
        assert_eq!(reopened.register_required(key.clone(), "user_registration", start, end).unwrap(), (id.clone(), true));
        assert!(reopened.register_required(key.clone(), "user_registration", start, end.map(|t| t + 7 * 86_400)).is_err());
        let request = reopened.ledger.lock().unwrap().requests.iter().find(|r| r.request_id == id).unwrap().clone();
        assert_eq!((request.required_start_ts, request.required_end_ts), (start, end));
        assert_eq!(crate::candle_ingestion_fetch::equity_request_dates(&request, crate::candle_ingestion_fetch::MarketClock::Kst),
                   ("20250106".into(), "20261005".into()));
        assert_eq!(reopened.register(key.clone(), "user_registration").unwrap(), (id, true));
        let mut legacy_key = key;
        legacy_key.symbol = "000660".into();
        let (legacy_id, _) = reopened.register(legacy_key.clone(), "user_registration").unwrap();
        assert_eq!(reopened.register(legacy_key.clone(), "user_registration").unwrap(), (legacy_id, true));
        assert!(reopened.register_required(legacy_key, "user_registration", start, end).is_err());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn datepin_reset_receiving_preserves_equity_and_index_provider_window() {
        let queries = Arc::new(Mutex::new(Vec::<BTreeMap<String, String>>::new()));
        let seen = queries.clone();
        let app = axum::Router::new().route(
            "/internal/candle-ingestion/:asset/:symbol",
            axum::routing::get(move |axum::extract::Query(query): axum::extract::Query<BTreeMap<String, String>>| {
                seen.lock().unwrap().push(query);
                async { StatusCode::INTERNAL_SERVER_ERROR } // Capture only, no candle writes.
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let (root, service) = service("datepin-wire");
        crate::collection_targets::test_admit(&root, &["005930"], &[]);
        let mut state = offline_engine(&root, service, crate::ls_rest::LsAuth::test_fixture_at(&url));
        state.gateway_internal_url = url;
        let receipt_dir = root.join("candle-ingestion/period-reset/coordinates");
        std::fs::create_dir_all(&receipt_dir).unwrap();
        for (asset, symbol, coordinate) in [
            ("equity_kr", "005930", "candle-store/krx/W/005930.csv"),
            ("index_kr", "001", "candle-store/index/krx/W/001.csv"),
        ] {
            std::fs::write(receipt_dir.join(format!("{}.json", crate::candle_csv::sha(coordinate.as_bytes()))),
                json!({"execution_id":"datepin-fixture","coordinate":coordinate,"old_sha":null,
                       "wal_sha":null,"stage":"Settled","receiving":true}).to_string()).unwrap();
            let key = IngestionKey { asset: asset.into(), market: "krx".into(), symbol: symbol.into(), timeframe: "W".into(),
                             physical_id: None,
                             identity_map_revision: None,};
            let ts = Some(integrity_date_timestamp("20250106").unwrap());
            let (id, _) = state.candle_ingestion.register_required(key, "user_registration", ts, ts).unwrap();
            let reopened = CandleIngestionService::open(root.to_str().unwrap()).unwrap();
            let mut request = reopened.snapshot().into_iter().find(|r| r.request_id == id).unwrap();
            request.created_at = "2030-01-01T00:00:00Z".into();
            assert!(crate::candle_ingestion_fetch::fetch(&state, &request).await.is_err());
            let query = queries.lock().unwrap().last().unwrap().clone();
            assert_eq!(query["from"], "20250106", "{asset}: approved floor");
            assert_eq!(query["to"], "20250112", "{asset}: whole closed target bucket");
        }
        assert_eq!(queries.lock().unwrap().len(), 2);
        server.abort();
        std::fs::remove_dir_all(root).unwrap();
    }

    fn offline_engine(
        root: &Path,
        service: CandleIngestionService,
        ls_auth: crate::ls_rest::LsAuth,
    ) -> EngineState {
        EngineState {
            candles: crate::candle::CandleStore::new(),
            historical_candles: crate::historical_reader::HistoricalCandleCache::new(),

            http: reqwest::Client::new(),

            ls_auth: Some(ls_auth),
            candle_ingestion: Arc::new(service),
            data_root: root.to_string_lossy().into_owned(),
            gateway_internal_url: "http://127.0.0.1:1".into(),

            backtest_jobs: crate::backtester::JobStore::new(),

        }
    }

    fn finalization_fixture_request(
        service: &CandleIngestionService,
        symbol: &str,
        represented_ts: i64,
    ) -> IngestionRequest {
        let (id, _) = service
            .register_required(
                IngestionKey {
                    asset: "index_kr".into(),
                    market: "krx".into(),
                    symbol: symbol.into(),
                    timeframe: "D".into(),

                    physical_id: None,
                    identity_map_revision: None,},
                "consumer_store_miss",
                None,
                Some(represented_ts),
            )
            .unwrap();
        let scope = ControlScope {
            request_id: Some(id.clone()),
            ..ControlScope::default()
        };
        service.start(&scope).unwrap();
        let running = service.dispatch_next().unwrap().unwrap();
        assert_eq!(running.request_id, id);
        service
            .checkpoint(&id, Checkpoint::default(), 100, true)
            .unwrap();
        assert_eq!(
            service
                .requeue_index_periods_for_finalization(&scope, represented_ts)
                .unwrap(),
            1
        );
        service.dispatch_next().unwrap().unwrap()
    }

    #[test]
    fn n15_e_queued_window_is_preserved_and_broadening_reassesses_same_revision() {
        let (root, service) = service("n15-e-supply");
        crate::collection_targets::test_admit(&root, &[], &["NFLX"]);
        let key = IngestionKey {
            asset: "equity_us".into(),
            market: "nas".into(),
            symbol: "NFLX".into(),
            timeframe: "1m".into(),

            physical_id: None,
            identity_map_revision: None,};
        let (id, _) = service
            .register_required(
                key.clone(),
                "consumer_store_miss",
                Some(1786053600),
                Some(1786053660),
            )
            .unwrap();
        service
            .start(&ControlScope {
                request_id: Some(id.clone()),
                ..ControlScope::default()
            })
            .unwrap();
        assert!(service.dispatch_next().unwrap().is_none());
        let queued = service.snapshot().remove(0);
        assert_eq!(queued.state, RequestState::Queued);
        assert_eq!(queued.attempt, 0);
        assert_eq!(queued.required_start_ts, Some(1786053600));
        assert_eq!(queued.required_end_ts, Some(1786053660));
        drop(service);
        let reopened = CandleIngestionService::open(root.to_str().unwrap()).unwrap();
        assert_eq!(reopened.snapshot()[0].request_id, id);
        assert!(reopened.dispatch_next().unwrap().is_none());
        // A lawful broader seed/update/deepen request for the same series is
        // not held hostage by one impossible slot window.
        reopened
            .register_required(
                key,
                "consumer_store_miss",
                Some(1786053540),
                Some(1786053660),
            )
            .unwrap();
        let resumed = reopened.dispatch_next().unwrap().unwrap();
        assert_eq!(resumed.request_id, id);
        assert_eq!(resumed.attempt, 1);
    }

    #[tokio::test(flavor = "current_thread")]
    async fn bt126_f2_claim_wake_runs_supply_veto_off_runtime_and_unlocked() {
        let _worker_test = WORKER_TEST_LOCK.lock().await;
        let runtime_tid = std::thread::current().id();
        let (root, service) = service("bt126-f2-veto");
        let root_str = root.to_string_lossy().into_owned();
        crate::collection_targets::test_admit(&root_str, &[], &["NFLX"]);
        let key = IngestionKey {
            asset: "equity_us".into(),
            market: "nas".into(),
            symbol: "NFLX".into(),
            timeframe: "1m".into(),
            physical_id: None,
            identity_map_revision: None,
        };
        let (id, _) = service
            .register_required(key, "consumer_store_miss", Some(1786053600), Some(1786053660))
            .unwrap();
        service
            .start(&ControlScope { request_id: Some(id.clone()), ..ControlScope::default() })
            .unwrap();
        let probes = |root: &str| -> Vec<(std::thread::ThreadId, bool)> {
            SUPPLY_VETO_PROBES
                .lock()
                .unwrap()
                .iter()
                .filter(|(r, _, _)| r == root)
                .map(|(_, t, free)| (*t, *free))
                .collect()
        };
        // Direct claim and dispatch: the veto runs with no ingestion lock held.
        assert!(!service.claim_wake_for_requests(None).unwrap());
        assert!(service.dispatch_for_requests(None).unwrap().is_none());
        let direct = probes(&root_str);
        assert!(direct.len() >= 2, "{direct:?}");
        assert!(direct.iter().all(|(_, free)| *free), "{direct:?}");
        // Handler path: the wake claim is evaluated on a blocking thread.
        let _owner = crate::series_ledger_store::test_owner(&root_str);
        let state = Arc::new(offline_engine(
            &root,
            service,
            crate::ls_rest::LsAuth::test_fixture_at("http://127.0.0.1:1"),
        ));
        let before = probes(&root_str).len();
        spawn_worker_for_requests(state.clone(), vec![id]);
        for _ in 0..200 {
            if probes(&root_str).len() > before && !worker_running() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        let spawned = probes(&root_str)[before..].to_vec();
        assert!(!spawned.is_empty());
        assert!(spawned.iter().all(|(tid, free)| *tid != runtime_tid && *free), "{spawned:?}");
        assert!(!worker_running());
    }

    #[tokio::test(flavor = "current_thread")]
    async fn bt126_f2_concurrent_wake_during_claim_exit_is_not_lost() {
        let _worker_test = WORKER_TEST_LOCK.lock().await;
        let (root, service) = service("bt126-f2-wake");
        let root_str = root.to_string_lossy().into_owned();
        crate::collection_targets::test_admit(&root_str, &[], &["NFLX", "AAPL"]);
        let us_key = |symbol: &str| IngestionKey {
            asset: "equity_us".into(),
            market: "nas".into(),
            symbol: symbol.into(),
            timeframe: "1m".into(),
            physical_id: None,
            identity_map_revision: None,
        };
        // A is vetoed (cached unsupplied window); the first worker's claim will exit false.
        let (vetoed_id, _) = service
            .register_required(us_key("NFLX"), "consumer_store_miss", Some(1786053600), Some(1786053660))
            .unwrap();
        service
            .start(&ControlScope { request_id: Some(vetoed_id), ..ControlScope::default() })
            .unwrap();
        let _owner = crate::series_ledger_store::test_owner(&root_str);
        let state = Arc::new(offline_engine(
            &root,
            service,
            crate::ls_rest::LsAuth::test_fixture_at("http://127.0.0.1:1"),
        ));
        let (entered_tx, entered_rx) = std::sync::mpsc::channel();
        let release = Arc::new((std::sync::Mutex::new(false), std::sync::Condvar::new()));
        *SUPPLY_VETO_GATE.lock().unwrap() = Some(SupplyVetoGate {
            root: root_str.clone(),
            entered: entered_tx,
            release: release.clone(),
        });
        spawn_worker(state.clone());
        // The first worker is now inside its wake claim (veto evaluation).
        let entered = tokio::task::spawn_blocking(move || entered_rx.recv_timeout(Duration::from_secs(10)))
            .await
            .unwrap();
        assert!(entered.is_ok(), "first worker never reached the veto");
        assert!(worker_running());
        // A new dispatchable request arrives, and its automatic wake loses the CAS.
        let (fresh_id, _) = state
            .candle_ingestion
            .register_required(us_key("AAPL"), "consumer_store_miss", Some(1786053600), Some(1786053660))
            .unwrap();
        state
            .candle_ingestion
            .start(&ControlScope { request_id: Some(fresh_id.clone()), ..ControlScope::default() })
            .unwrap();
        WAKE_MISSED.store(false, Ordering::SeqCst);
        spawn_worker(state.clone());
        assert!(WAKE_MISSED.load(Ordering::SeqCst), "the lost CAS must be recorded");
        {
            let (flag, cvar) = &*release;
            *flag.lock().unwrap() = true;
            cvar.notify_all();
        }
        tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                let fresh = state
                    .candle_ingestion
                    .snapshot()
                    .into_iter()
                    .find(|r| r.request_id == fresh_id)
                    .unwrap();
                if fresh.attempt >= 1 && !worker_running() {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("a wake lost while the first worker exited must re-spawn and dispatch");
    }

    #[tokio::test(flavor = "current_thread")]
    async fn bt126_f2_automatic_wake_during_manual_worker_exit_is_not_lost() {
        let _worker_test = WORKER_TEST_LOCK.lock().await;
        let (root, service) = service("bt126-f2-manual-wake");
        let root_str = root.to_string_lossy().into_owned();
        crate::collection_targets::test_admit(&root_str, &[], &["NFLX", "AAPL"]);
        let us_key = |symbol: &str| IngestionKey {
            asset: "equity_us".into(),
            market: "nas".into(),
            symbol: symbol.into(),
            timeframe: "1m".into(),
            physical_id: None,
            identity_map_revision: None,
        };
        // A is vetoed (cached unsupplied window); the first worker's claim will exit false.
        let (vetoed_id, _) = service
            .register_required(us_key("NFLX"), "consumer_store_miss", Some(1786053600), Some(1786053660))
            .unwrap();
        service
            .start(&ControlScope { request_id: Some(vetoed_id.clone()), ..ControlScope::default() })
            .unwrap();
        let _owner = crate::series_ledger_store::test_owner(&root_str);
        let state = Arc::new(offline_engine(
            &root,
            service,
            crate::ls_rest::LsAuth::test_fixture_at("http://127.0.0.1:1"),
        ));
        let (entered_tx, entered_rx) = std::sync::mpsc::channel();
        let release = Arc::new((std::sync::Mutex::new(false), std::sync::Condvar::new()));
        *SUPPLY_VETO_GATE.lock().unwrap() = Some(SupplyVetoGate {
            root: root_str.clone(),
            entered: entered_tx,
            release: release.clone(),
        });
        // A manual worker (scoped to the vetoed request id) is held in its claim.
        spawn_worker_for_requests(state.clone(), vec![vetoed_id]);
        // The manual worker is now inside its wake claim (veto evaluation).
        let entered = tokio::task::spawn_blocking(move || entered_rx.recv_timeout(Duration::from_secs(10)))
            .await
            .unwrap();
        assert!(entered.is_ok(), "manual worker never reached the veto");
        assert!(worker_running());
        // A new dispatchable request arrives, and its automatic wake loses the CAS.
        let (fresh_id, _) = state
            .candle_ingestion
            .register_required(us_key("AAPL"), "consumer_store_miss", Some(1786053600), Some(1786053660))
            .unwrap();
        state
            .candle_ingestion
            .start(&ControlScope { request_id: Some(fresh_id.clone()), ..ControlScope::default() })
            .unwrap();
        WAKE_MISSED.store(false, Ordering::SeqCst);
        spawn_worker(state.clone());
        assert!(WAKE_MISSED.load(Ordering::SeqCst), "the lost CAS must be recorded");
        {
            let (flag, cvar) = &*release;
            *flag.lock().unwrap() = true;
            cvar.notify_all();
        }
        tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                let fresh = state
                    .candle_ingestion
                    .snapshot()
                    .into_iter()
                    .find(|r| r.request_id == fresh_id)
                    .unwrap();
                if fresh.attempt >= 1 && !worker_running() {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("a wake lost while the first worker exited must re-spawn and dispatch");
    }

    fn bt127_us_key(symbol: &str) -> IngestionKey {
        IngestionKey {
            asset: "equity_us".into(),
            market: "nas".into(),
            symbol: symbol.into(),
            timeframe: "1m".into(),
            physical_id: None,
            identity_map_revision: None,
        }
    }

    async fn bt127_status_admission(state: &Arc<EngineState>) -> Value {
        let Json(status) = status_handler(State(state.clone())).await;
        status["storage_admission_error"].clone()
    }

    /// Holds the real store parser lock (a genuine `GenerationBusy` source).
    fn bt127_hold_parse(
        owner: &Arc<crate::series_ledger_store::StoreHandle>,
        hold: Duration,
    ) -> std::thread::JoinHandle<()> {
        let owner = owner.clone();
        let (held_tx, held_rx) = std::sync::mpsc::channel();
        let handle = std::thread::spawn(move || {
            let _parser = owner.parse.lock().unwrap();
            held_tx.send(()).unwrap();
            std::thread::sleep(hold);
        });
        held_rx.recv().unwrap();
        handle
    }

    /// Holds the parser lock until `release` (or drop), with no wall-clock expiry.
    struct ParseHoldGuard {
        release_tx: Option<std::sync::mpsc::Sender<()>>,
        thread: Option<std::thread::JoinHandle<()>>,
    }
    impl ParseHoldGuard {
        fn release(&mut self) {
            if let Some(tx) = self.release_tx.take() {
                let _ = tx.send(());
            }
            if let Some(thread) = self.thread.take() {
                thread.join().unwrap();
            }
        }
    }
    impl Drop for ParseHoldGuard {
        fn drop(&mut self) {
            if let Some(tx) = self.release_tx.take() {
                let _ = tx.send(());
            }
            if let Some(thread) = self.thread.take() {
                let _ = thread.join();
            }
        }
    }
    fn bt127_hold_parse_gated(owner: &Arc<crate::series_ledger_store::StoreHandle>) -> ParseHoldGuard {
        let owner = owner.clone();
        let (held_tx, held_rx) = std::sync::mpsc::channel();
        let (release_tx, release_rx) = std::sync::mpsc::channel();
        let thread = std::thread::spawn(move || {
            let _parser = owner.parse.lock().unwrap();
            held_tx.send(()).unwrap();
            let _ = release_rx.recv();
        });
        held_rx.recv().unwrap();
        ParseHoldGuard { release_tx: Some(release_tx), thread: Some(thread) }
    }

    #[tokio::test]
    async fn bt127_transient_generation_busy_preserves_automatic_wake_and_clears_status() {
        let _worker_test = WORKER_TEST_LOCK.lock().await;
        let (root, service) = service("bt127-transient");
        let root_str = root.to_string_lossy().into_owned();
        crate::collection_targets::test_admit(&root_str, &[], &["AAPL", "MSFT"]);
        let owner = crate::series_ledger_store::test_owner(&root_str);
        let state = Arc::new(offline_engine(
            &root,
            service,
            crate::ls_rest::LsAuth::test_fixture_at("http://127.0.0.1:1"),
        ));
        let register = |symbol: &str| {
            let (id, _) = state
                .candle_ingestion
                .register_required(bt127_us_key(symbol), "consumer_store_miss", Some(1786053600), Some(1786053660))
                .unwrap();
            state
                .candle_ingestion
                .start(&ControlScope { request_id: Some(id.clone()), ..ControlScope::default() })
                .unwrap();
            id
        };
        let attempted = |id: &str| {
            state.candle_ingestion.snapshot().into_iter().find(|r| r.request_id == id).unwrap().attempt >= 1
        };

        // (1) Contention shorter than the shared backoff is absorbed in place.
        let first = register("AAPL");
        let parser = bt127_hold_parse(&owner, Duration::from_millis(100));
        spawn_worker(state.clone());
        tokio::time::timeout(Duration::from_secs(20), async {
            while !attempted(&first) || worker_running() {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("short contention must not lose the automatic wake");
        parser.join().unwrap();
        assert!(bt127_status_admission(&state).await.is_null());

        // (2) Contention outlasting the backoff is visible as transient and the
        // deferred retry still dispatches the request once the parser frees.
        let second = register("MSFT");
        let mut parser = bt127_hold_parse_gated(&owner);
        spawn_worker(state.clone());
        // The parser stays held until the transient state is observed: no wall-clock
        // expiry can end the contention before the status shows it.
        tokio::time::timeout(Duration::from_secs(15), async {
            loop {
                let status = bt127_status_admission(&state).await;
                if status["transient"] == json!(true) {
                    assert_eq!(status["kind"], json!("GenerationBusy"));
                    break;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("transient contention must be exposed while waiting");
        parser.release();
        tokio::time::timeout(Duration::from_secs(15), async {
            while !attempted(&second) || worker_running() {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("a persistently contended automatic wake must be retried, not lost");
        assert!(bt127_status_admission(&state).await.is_null());
    }

    #[tokio::test]
    async fn bt127_manual_transient_admission_keeps_automatic_wake() {
        let _worker_test = WORKER_TEST_LOCK.lock().await;
        let (root, service) = service("bt127-manual-transient");
        let root_str = root.to_string_lossy().into_owned();
        crate::collection_targets::test_admit(&root_str, &[], &["AAPL", "MSFT"]);
        let owner = crate::series_ledger_store::test_owner(&root_str);
        let state = Arc::new(offline_engine(
            &root,
            service,
            crate::ls_rest::LsAuth::test_fixture_at("http://127.0.0.1:1"),
        ));
        let register = |symbol: &str| {
            let (id, _) = state
                .candle_ingestion
                .register_required(bt127_us_key(symbol), "consumer_store_miss", Some(1786053600), Some(1786053660))
                .unwrap();
            state
                .candle_ingestion
                .start(&ControlScope { request_id: Some(id.clone()), ..ControlScope::default() })
                .unwrap();
            id
        };
        let attempted = |id: &str| {
            state.candle_ingestion.snapshot().into_iter().find(|r| r.request_id == id).unwrap().attempt >= 1
        };
        let manual_id = register("AAPL");
        let mut parser = bt127_hold_parse_gated(&owner);
        let before_auto_retries = BT127_AUTO_ADMISSION_RETRIES.load(Ordering::SeqCst);
        WAKE_MISSED.store(false, Ordering::SeqCst);
        spawn_worker_for_requests(state.clone(), vec![manual_id.clone()]);
        assert!(worker_running(), "manual worker waits in admission");
        let auto_id = register("MSFT");
        spawn_worker(state.clone());
        assert!(WAKE_MISSED.load(Ordering::SeqCst), "the lost CAS must be recorded");
        // The parser stays held until the automatic wake's own deferred retry is
        // scheduled, so neither a 250 ms pulse nor a lock expiry can be missed.
        let retry_notify = BT127_AUTO_ADMISSION_RETRY_NOTIFY.get_or_init(Default::default).clone();
        tokio::time::timeout(Duration::from_secs(15), async {
            loop {
                let notified = retry_notify.notified();
                tokio::pin!(notified);
                notified.as_mut().enable();
                if BT127_AUTO_ADMISSION_RETRIES.load(Ordering::SeqCst) > before_auto_retries { break; }
                notified.await;
            }
        })
        .await
        .expect("the preserved automatic wake must get its own retry");
        assert!(WAKE_MISSED.load(Ordering::SeqCst), "the manual worker must not erase the automatic wake");
        assert_eq!(bt127_status_admission(&state).await["transient"], json!(true));
        parser.release();
        tokio::time::timeout(Duration::from_secs(15), async {
            while !(attempted(&manual_id) && attempted(&auto_id)) || worker_running() {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("a manual worker's contended admission must not lose the automatic wake");
        assert!(bt127_status_admission(&state).await.is_null());
    }

    #[tokio::test]
    async fn bt165_pending_auto_maintenance_blocks_worker_and_ledger_then_release_resumes() {
        let _worker_test = WORKER_TEST_LOCK.lock().await;
        let (root, service) = service("bt165-pending-worker");
        let root_str = root.to_string_lossy().into_owned();
        crate::collection_targets::test_admit(&root_str, &[], &["AAPL"]);
        let _owner = crate::series_ledger_store::test_owner(&root_str);
        let state = Arc::new(offline_engine(
            &root,
            service,
            crate::ls_rest::LsAuth::test_fixture_at("http://127.0.0.1:1"),
        ));
        let key = IngestionKey {
            asset: "equity_us".into(),
            market: "nas".into(),
            symbol: "AAPL".into(),
            timeframe: "1m".into(),
            physical_id: None,
            identity_map_revision: None,
        };
        state
            .candle_ingestion
            .register_required(key, "consumer_store_miss", Some(1786053600), Some(1786053660))
            .unwrap();
        let ledger_before = std::fs::read(&state.candle_ingestion.path).unwrap();
        let spy = crate::backfill_util::test_watch_worker_starts(&root_str);
        let request = crate::candle_store::collection_gate::request_auto_maintenance(
            &root_str,
            "2026-12-16T03:00:00Z".into(),
            "auto_basis_reimport",
            1,
        )
        .unwrap();
        spawn_worker(state.clone());
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert_eq!(
            spy.snapshot().get("ingestion_worker").copied().unwrap_or(0),
            0,
            "pending refusal must not start the ingestion worker"
        );
        assert_eq!(
            std::fs::read(&state.candle_ingestion.path).unwrap(),
            ledger_before,
            "pending refusal must not rewrite the request ledger"
        );
        assert!(!worker_running());
        drop(request);
        spawn_worker(state.clone());
        tokio::time::timeout(Duration::from_secs(5), async {
            while spy.snapshot().get("ingestion_worker").copied().unwrap_or(0) == 0 {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .expect("release allows the ingestion worker to start immediately");
        crate::candle_store::collection_gate::begin_shutdown(&root_str);
        let _ = tokio::time::timeout(Duration::from_secs(5), async {
            while worker_running() {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await;
    }

    #[tokio::test]
    async fn bt127_permanent_admission_error_surfaces_in_status_without_spinning() {
        let _worker_test = WORKER_TEST_LOCK.lock().await;
        let (root, service) = service("bt127-permanent");
        let root_str = root.to_string_lossy().into_owned();
        let state = Arc::new(offline_engine(
            &root,
            service,
            crate::ls_rest::LsAuth::test_fixture_at("http://127.0.0.1:1"),
        ));
        // No owner is registered for this root: a non-GenerationBusy refusal.
        spawn_worker(state.clone());
        tokio::time::timeout(Duration::from_secs(10), async {
            while worker_running() {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("a permanent refusal must end the worker");
        let status = bt127_status_admission(&state).await;
        assert!(status.is_object(), "permanent refusal must be exposed: {status}");
        assert_eq!(status["transient"], json!(false));
        assert!(!status["kind"].as_str().unwrap().is_empty());
        assert!(!status["message"].as_str().unwrap().is_empty());
        // No spin: nothing re-spawned the worker.
        tokio::time::sleep(Duration::from_millis(400)).await;
        assert!(!worker_running());

        let _owner = crate::series_ledger_store::test_owner(&root_str);
        spawn_worker(state.clone());
        tokio::time::timeout(Duration::from_secs(10), async {
            while !bt127_status_admission(&state).await.is_null() || worker_running() {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("a successful admission must clear the error");
    }

    #[tokio::test]
    async fn n15_e_external_canonical_row_releases_queued_veto_on_dispatch() {
        let (root, service) = service("n15-e-external-row");
        crate::collection_targets::test_admit(&root, &[], &["NFLX"]);
        let key = IngestionKey {
            asset: "equity_us".into(),
            market: "nas".into(),
            symbol: "NFLX".into(),
            timeframe: "1m".into(),

            physical_id: None,
            identity_map_revision: None,};
        let (id, _) = service
            .register_required(
                key,
                "consumer_store_miss",
                Some(1786053600),
                Some(1786053660),
            )
            .unwrap();
        service
            .start(&ControlScope {
                request_id: Some(id.clone()),
                ..ControlScope::default()
            })
            .unwrap();
        assert!(service.dispatch_next().unwrap().is_none());
        let queued = service.snapshot().remove(0);
        assert_eq!(queued.checkpoint.rows_written, 0);
        let _owner = crate::series_ledger_store::test_owner(root.to_str().unwrap());
        crate::us_candle_store::merge_write(
            root.to_str().unwrap(),
            "1m",
            "NFLX",
            &[Candle::new(1786053600, 100.0, 101.0, 99.0, 100.0, 1.0)],
        )
        .await
        .unwrap();
        let resumed = service.dispatch_next().unwrap().unwrap();
        assert_eq!(resumed.request_id, id);
        assert_eq!(resumed.attempt, 1);
        assert_eq!(resumed.checkpoint.rows_written, 0);
        assert_eq!(resumed.required_start_ts, Some(1786053600));
        assert_eq!(resumed.required_end_ts, Some(1786053660));
    }

    // Retains the retired t8429/t1511 regression at the actual ingestion boundary.
    #[tokio::test]
    async fn actual_ingest_finalization_counts_quotes_and_preserves_rows_at_midnight() {
        let _worker_test = WORKER_TEST_LOCK.lock().await;
        use std::sync::atomic::AtomicUsize;
        let ls_calls = Arc::new(AtomicUsize::new(0));
        let seen = ls_calls.clone();
        let kis_calls = Arc::new(AtomicUsize::new(0));
        let kis_seen = kis_calls.clone();
        let app = axum::Router::new()
            .route("/v2/execute", axum::routing::post(move || { let seen=seen.clone(); async move { seen.fetch_add(1,Ordering::SeqCst); axum::Json(json!({})) }}))
            .route("/internal/candle-ingestion/domestic-index/:symbol", axum::routing::get(move || { let seen=kis_seen.clone(); async move {
                seen.fetch_add(1, Ordering::SeqCst);
                let raw = json!({"rt_cd":"0","output1":{"bstp_cls_code":"0001"},"output2":[]}).to_string();
                axum::Json(json!({"request":{"tr_id":"FHKUP03500100","query":{"FID_INPUT_ISCD":"0001"}},"response":serde_json::from_str::<Value>(&raw).unwrap(),"response_sha256":crate::candle_csv::sha(raw.as_bytes()),"raw_response":raw}))
            }}));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let (root, service) = service("u16-finalization");
        let _owner = crate::series_ledger_store::test_owner(&root);
        let mut state = offline_engine(
            &root,
            service,
            crate::ls_rest::LsAuth::test_fixture_at(&format!("http://{address}")),
        );
        state.gateway_internal_url = format!("http://{address}");
        fn fixed_clock() -> chrono::DateTime<Utc> {
            Utc.with_ymd_and_hms(2026, 9, 1, 8, 0, 0).unwrap()
        }
        let same_day = fixed_clock();
        let (_, represented_ts) = represented_seoul_day(same_day);
        let mut request =
            finalization_fixture_request(&state.candle_ingestion, "001", represented_ts);
        request.required_start_ts = Some(represented_ts);
        let absent = ingest_one_with_clock(&state, &request, || same_day)
            .await
            .unwrap();
        assert_eq!(absent.checkpoint.cursor, INDEX_PERIOD_FINALIZATION_NO_ROW);
        let old = Candle::new(represented_ts, 10., 11., 9., 10., 1.);
        stage_page_and_commit(
            &state.data_root,
            "fixture",
            &request.key,
            "001",
            "fixture",
            &[old],
            true,
        )
        .await
        .unwrap();
        let path = store_path(&state.data_root, &request.key, "001").unwrap();
        let before = std::fs::read(&path).unwrap();
        let outcome = ingest_one_with_clock(&state, &request, || same_day)
            .await
            .unwrap();
        assert_eq!(outcome.checkpoint.cursor, INDEX_PERIOD_FINALIZATION_DONE);
        assert_eq!(std::fs::read(&path).unwrap(), before);
        let sent_before_stale = kis_calls.load(Ordering::SeqCst);
        let err = ingest_one_with_clock(&state, &request, || same_day + chrono::Duration::days(1))
            .await
            .unwrap_err();
        assert!(err.to_string().contains("finalization_stale"));
        assert_eq!(kis_calls.load(Ordering::SeqCst), sent_before_stale,
            "overnight recovery must reject before KIS transport");
        record_ingestion_failure(&state.candle_ingestion, &request.request_id, &err).unwrap();
        assert!(
            !state.candle_ingestion.snapshot()[0]
                .error
                .as_ref()
                .unwrap()
                .resumable
        );
        // Restore the actual worker completion regression with a fixed clock.
        {
            let mut ledger = state.candle_ingestion.ledger.lock().unwrap();
            let queued = ledger.requests.iter_mut().find(|r| r.request_id == request.request_id).unwrap();
            *queued = request.clone();
            queued.state = RequestState::Queued;
            queued.error = None;
        }
        let state = Arc::new(state);
        spawn_worker_with_clock(state.clone(), fixed_clock);
        tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                let r = state.candle_ingestion.snapshot().remove(0);
                if r.state == RequestState::Completed && !WORKER_RUNNING.load(Ordering::Acquire) {
                    assert_eq!(r.checkpoint.cursor, INDEX_PERIOD_FINALIZATION_DONE);
                    break;
                }
                assert_ne!(r.state, RequestState::Failed, "{r:?}");
                // BT #126: the wake claim runs on the blocking pool, so
                // WORKER_RUNNING is observed before the next re-wake.
                spawn_worker_with_clock(state.clone(), fixed_clock);
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        }).await.unwrap();
        assert!(kis_calls.load(Ordering::SeqCst) > sent_before_stale);
        assert_eq!(std::fs::read(&path).unwrap(), before);
        assert_eq!(
            ls_calls.load(Ordering::SeqCst),
            0,
            "retired t8429/t8409/t1511 must never send"
        );
        server.abort();
        std::fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn w2i_paused_explicit_outside_targets_calls_and_stores_while_auto_waits() {
        let _worker_test = WORKER_TEST_LOCK.lock().await;
        use std::sync::atomic::AtomicUsize;
        let calls = Arc::new(AtomicUsize::new(0));
        let seen = calls.clone();
        let app = axum::Router::new().route("/internal/candle-ingestion/domestic-equity/:symbol", axum::routing::get(move || {
            seen.fetch_add(1, Ordering::SeqCst);
            async move {
                let raw = json!({"rt_cd":"0","output2":[{"stck_bsop_date":"20260914", "stck_oprc":"100","stck_hgpr":"101","stck_lwpr":"99","stck_clpr":"100","acml_vol":"2"}]}).to_string();
                axum::Json(json!({"raw_response":raw,"response_sha256":crate::candle_csv::sha(raw.as_bytes()),"request":{}}))
            }
        }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move {axum::serve(listener,app).await.unwrap()});
        let (root, service) = service("w2i-explicit");
        let _owner = crate::series_ledger_store::test_owner(&root);
        crate::collection_targets::test_admit(&root, &["000001"], &[]);
        crate::provider_bad_rows::tests::initialize(root.to_str().unwrap());
        let key = |symbol: &str| IngestionKey {asset:"equity_kr".into(), market:"krx".into(), symbol:symbol.into(),timeframe:"W".into(),
                    physical_id: None,
                    identity_map_revision: None,};
        let (auto,_) = service.register(key("000001"), crate::collection_targets::TARGET_REQUEST_SOURCE).unwrap();
        crate::candle_store::collection_gate::control(root.to_str().unwrap(), "drain").unwrap();
        let mut engine = offline_engine(&root, service, crate::ls_rest::LsAuth::test_fixture_at(&url));
        engine.gateway_internal_url = url;
        let state = Arc::new(engine);
        state.candle_ingestion.start(&ControlScope {request_id:Some(auto.clone()),..Default::default()}).unwrap();
        let body: RegistrationBody = serde_json::from_value(json!({"asset":"equity_kr","market":"krx","symbol":"005930","timeframe":"W",
            "required_start_ts":integrity_date_timestamp("20260914").unwrap(),"required_end_ts":integrity_date_timestamp("20260914").unwrap()})).unwrap();
        let (_, Json(registered)) = registration_handler(State(state.clone()),Json(body)).await.unwrap();
        let id = registered["request_id"].as_str().unwrap().to_string();
        spawn_worker(state.clone());
        tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                spawn_worker(state.clone());
                let requests = state.candle_ingestion.snapshot();
                let request = requests.iter().find(|r|r.request_id==id).unwrap();
                assert_ne!(request.state, RequestState::Failed, "{request:?}");
                if request.state == RequestState::Completed && !worker_running() { break; }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        }).await.unwrap();
        assert_eq!(calls.load(Ordering::SeqCst),1);
        assert_eq!(crate::candle_store::read_candles(root.to_str().unwrap(),"krx","W","005930"), [Candle::new(integrity_date_timestamp("20260914").unwrap(),100.,101.,99.,100.,2.)]);
        assert_eq!(state.candle_ingestion.snapshot().iter().find(|r|r.request_id==auto).unwrap().state, RequestState::Queued);
        assert!(crate::candle_store::collection_gate::paused(root.to_str().unwrap()));
        server.abort();
        std::fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn k2_f1_queue_provider_failure_retry_cap_survives_restart() {
        use std::sync::atomic::AtomicUsize;
        let calls = Arc::new(AtomicUsize::new(0));
        let seen = calls.clone();
        let app = axum::Router::new().route("/internal/candle-ingestion/domestic-equity/:symbol", axum::routing::get(move || {
            seen.fetch_add(1, Ordering::SeqCst);
            async move {
                let raw = json!({"rt_cd":"1", "msg1":"synthetic provider failure"}).to_string();
                axum::Json(json!({"raw_response":raw,"response_sha256":crate::candle_csv::sha(raw.as_bytes()),"request":{}}))
            }
        }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let (root, service) = service("k2-f1-retry-cap");
        crate::collection_targets::test_admit(&root, &["005930"], &[]);
        let mut state = offline_engine(&root, service, crate::ls_rest::LsAuth::test_fixture_at(&url));
        state.gateway_internal_url = url;
        let (id, _) = state.candle_ingestion.register_required(IngestionKey {
            asset:"equity_kr".into(), market:"krx".into(), symbol:"005930".into(), timeframe:"W".into(),

            physical_id: None,
            identity_map_revision: None,}, "consumer_store_miss", Some(integrity_date_timestamp("20260914").unwrap()),
            Some(integrity_date_timestamp("20260914").unwrap())).unwrap();
        let scope = ControlScope { request_id: Some(id.clone()), ..ControlScope::default() };
        state.candle_ingestion.start(&scope).unwrap();
        // Persist the boundary fixture instead of issuing 511 redundant HTTP calls.
        // COORDINATE_CAP is 512; dispatch reserves the last allowed attempt.
        {
            let mut ledger = state.candle_ingestion.ledger.lock().unwrap();
            ledger.requests[0].attempt = 511;
            persist_locked(&state.candle_ingestion.path, &ledger).unwrap();
        }
        let request = state.candle_ingestion.dispatch_next().unwrap().unwrap();
        assert_eq!(request.attempt, 512);
        // A real provider failure on the last allowed attempt cannot advance
        // the checkpoint or refund the durable dispatch budget.
        let error = crate::candle_store::kis_pages::fetch_queue(&state, &request).await.err().unwrap();
        assert!(error.cause.contains("KIS raw provider response is not successful"), "{}", error.cause);
        record_ingestion_failure(&state.candle_ingestion, &id, &error.into()).unwrap();
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert!(root.join("candle-ingestion/provider-raw").is_dir());
        state.candle_ingestion = Arc::new(CandleIngestionService::open(root.to_str().unwrap()).unwrap());
        let failed = state.candle_ingestion.snapshot().remove(0);
        assert_eq!(failed.state, RequestState::Failed);
        assert_eq!(failed.attempt, 512);
        assert_eq!(failed.checkpoint, request.checkpoint);
        assert_eq!(state.candle_ingestion.restart(&scope, RestartMode::Checkpoint).unwrap(), vec![id.clone()]);
        let retry = state.candle_ingestion.dispatch_next().unwrap().unwrap();
        assert_eq!(retry.attempt, 513);
        let error = crate::candle_store::kis_pages::fetch_queue(&state, &retry).await.err().unwrap();
        assert!(error.cause.contains("kis_queue_cap_reached"), "{}", error.cause);
        record_ingestion_failure(&state.candle_ingestion, &id, &error.into()).unwrap();
        // Reopen once more: the daily promoter's checkpoint restart must not
        // revive the exhausted coordinate, and its diagnostic remains durable.
        let reopened = CandleIngestionService::open(root.to_str().unwrap()).unwrap();
        let exhausted = reopened.snapshot().remove(0);
        assert_eq!(exhausted.state, RequestState::Failed);
        assert_eq!(exhausted.checkpoint, request.checkpoint);
        assert_eq!(exhausted.progress_percent, 0);
        let error = exhausted.error.unwrap();
        assert_eq!(error.error_class, "cap_reached");
        assert!(error.message.contains("kis_queue_cap_reached"));
        assert!(!error.resumable);
        assert!(reopened.restart(&scope, RestartMode::Checkpoint).unwrap().is_empty());
        assert_eq!(reopened.start(&scope).unwrap(), 0);
        assert!(reopened.dispatch_next().unwrap().is_none());
        assert_eq!(calls.load(Ordering::SeqCst), 1, "exhausted page must not be sent again");
        server.abort();
        std::fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn p5f4_kis_pages_queue_saves_verified_rows_and_holds_without_resend() {
        let _worker_test = WORKER_TEST_LOCK.lock().await;
        use std::sync::atomic::AtomicUsize;
        let calls = Arc::new(AtomicUsize::new(0));
        let seen = calls.clone();
        let app = axum::Router::new().route("/internal/candle-ingestion/domestic-equity/:symbol", axum::routing::get(move || {
            seen.fetch_add(1, Ordering::SeqCst);
            async move {
                let rows: Vec<_> = ["090000", "153000", "160000"].iter().map(|time| json!({
                    "stck_bsop_date":"20260930", "stck_cntg_hour":time,
                    "stck_oprc":"100", "stck_hgpr":"101", "stck_lwpr":"99", "stck_prpr":"100", "cntg_vol":"2"
                })).collect();
                let raw = json!({"rt_cd":"0", "output2":rows}).to_string();
                axum::Json(json!({"raw_response":raw,"response_sha256":crate::candle_csv::sha(raw.as_bytes()),"request":{}}))
            }
        }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let (root, service) = service("p5f4-label-hold");
        crate::collection_targets::test_admit(&root, &["005930"], &[]);
        let _owner = crate::series_ledger_store::test_owner(&root);
        let mut state = offline_engine(&root, service, crate::ls_rest::LsAuth::test_fixture_at(&url));
        state.gateway_internal_url = url;
        let start = Seoul.with_ymd_and_hms(2026,9,30,9,1,0).unwrap().timestamp();
        let end = Seoul.with_ymd_and_hms(2026,9,30,15,30,0).unwrap().timestamp();
        let (id, _) = state.candle_ingestion.register_required(IngestionKey {
            asset:"equity_kr".into(),market:"krx".into(),symbol:"005930".into(),timeframe:"1m".into(),

            physical_id: None,
            identity_map_revision: None,}, "consumer_store_miss", Some(start), Some(end)).unwrap();
        state.candle_ingestion.start(&ControlScope { request_id: Some(id.clone()), ..ControlScope::default() }).unwrap();
        let state = Arc::new(state);
        let request = tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                let request = state.candle_ingestion.snapshot().remove(0);
                if request.state == RequestState::Failed && !WORKER_RUNNING.load(Ordering::Acquire) {
                    break request;
                }
                assert_ne!(request.state, RequestState::Completed, "label hold is not complete");
                // BT #126: observe WORKER_RUNNING before the next re-wake (the claim is off-thread).
                spawn_worker(state.clone());
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        }).await.unwrap();
        let classified = request.error.as_ref().unwrap();
        assert_eq!(classified.stage, "coverage_recheck");
        assert_eq!(classified.error_class, "label_unverified");
        assert!(!classified.resumable);
        assert!(classified.message.starts_with("label_unverified:"));
        assert!(!classified.message.contains("coverage_unattainable"));
        assert!(!coverage_audit(&state.data_root, &request).unwrap().target_satisfied);
        let path = root.join("candle-store/krx/1m/005930.csv");
        let stored = crate::candle_csv::read(&path).unwrap();
        assert_eq!(stored.iter().map(|r|r.candle.ts).collect::<Vec<_>>(), vec![start,end]);
        let error = ingest_one(&state, &request).await.unwrap_err();
        record_ingestion_failure(&state.candle_ingestion, &id, &error).unwrap();
        let request = state.candle_ingestion.snapshot().remove(0);
        let error = request.error.unwrap();
        assert_eq!(error.error_class, "label_unverified");
        assert!(!error.resumable);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        server.abort();
        std::fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn degate_index_today_without_calendar_stores_received_values_and_keeps_failure() {
        use std::sync::atomic::AtomicUsize;
        let calls = Arc::new(AtomicUsize::new(0));
        let seen = calls.clone();
        let fail = Arc::new(AtomicBool::new(false));
        let failed = fail.clone();
        let today = Utc::now().with_timezone(&Seoul).date_naive();
        let date = today.format("%Y%m%d").to_string();
        let app = axum::Router::new().route("/internal/candle-ingestion/domestic-index/:symbol",
            axum::routing::get(move |axum::extract::Query(q): axum::extract::Query<BTreeMap<String, String>>| {
                let seen = seen.clone(); let failed = failed.clone(); let date = date.clone(); async move {
                    seen.fetch_add(1, Ordering::SeqCst);
                    assert_eq!(q["from"], date); assert_eq!(q["to"], date);
                    if failed.load(Ordering::SeqCst) { return (StatusCode::BAD_GATEWAY, Json(json!({"error":"provider unavailable"}))); }
                    let raw = json!({"rt_cd":"0","output1":{"bstp_cls_code":"0001"},"output2":[{
                        "stck_bsop_date":date,"bstp_nmix_oprc":"100","bstp_nmix_hgpr":"112",
                        "bstp_nmix_lwpr":"99","bstp_nmix_prpr":"110","acml_vol":"7"}]}).to_string();
                    (StatusCode::OK, Json(json!({"request":{"tr_id":"FHKUP03500100","query":{"FID_INPUT_ISCD":"0001"}},
                        "response":serde_json::from_str::<Value>(&raw).unwrap(),"response_sha256":crate::candle_csv::sha(raw.as_bytes()),"raw_response":raw})))
                }
            }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let (root, service) = service("degate-index-today");
        let _owner = crate::series_ledger_store::test_owner(&root);
        let calendar = root.join("shared/market-calendar/market-ledger.json");
        if calendar.exists() { std::fs::remove_file(&calendar).unwrap(); }
        assert!(!calendar.exists());
        let mut state = offline_engine(&root, service, crate::ls_rest::LsAuth::test_fixture_at(&format!("http://{addr}")));
        state.gateway_internal_url = format!("http://{addr}");
        let ts = today.and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp();
        let key = IngestionKey { asset: "index_kr".into(), market: "krx".into(), symbol: "001".into(), timeframe: "D".into(),
                         physical_id: None,
                         identity_map_revision: None,};
        let (id, _) = state.candle_ingestion.register_required(key.clone(), "integrity_recollection", Some(ts), Some(ts)).unwrap();
        let request = state.candle_ingestion.snapshot().into_iter().find(|r| r.request_id == id).unwrap();
        let result = ingest_one(&state, &request).await.unwrap();
        assert!(result.complete); assert!(result.terminal_error.is_none());
        let path = store_path(&state.data_root, &key, "001").unwrap();
        let rows = crate::candle_csv::read(&path).unwrap();
        assert_eq!(rows.iter().map(|r| r.candle).collect::<Vec<_>>(), vec![Candle::new(ts, 100., 112., 99., 110., 7.)]);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        let saved = std::fs::read(&path).unwrap();
        fail.store(true, Ordering::SeqCst);
        let error = ingest_one(&state, &request).await.unwrap_err();
        record_ingestion_failure(&state.candle_ingestion, &id, &error).unwrap();
        let failed = state.candle_ingestion.snapshot().into_iter().find(|r| r.request_id == id).unwrap();
        assert_eq!(failed.state, RequestState::Failed); assert!(failed.error.is_some());
        assert_eq!(std::fs::read(path).unwrap(), saved);
        assert_eq!(calls.load(Ordering::SeqCst), 2);
        server.abort();
        std::fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn requested_kr_index_period_advances_without_calendar_and_stores_provider_values() {
        use std::sync::atomic::AtomicUsize;
        let calls = Arc::new(AtomicUsize::new(0));
        let seen = calls.clone();
        let app = axum::Router::new().route("/internal/candle-ingestion/domestic-index/:symbol",
            axum::routing::get(move |axum::extract::Query(q): axum::extract::Query<BTreeMap<String, String>>| {
                let seen = seen.clone(); async move {
                    seen.fetch_add(1, Ordering::SeqCst);
                    assert_eq!(q["period"], "W");
                    assert_eq!(q["from"], "20260831");
                    assert_eq!(q["to"], "20260913");
                    let raw = json!({"rt_cd":"0","output1":{"bstp_cls_code":"0001"},"output2":[{
                        "stck_bsop_date":"20260911","bstp_nmix_oprc":"100","bstp_nmix_hgpr":"112",
                        "bstp_nmix_lwpr":"99","bstp_nmix_prpr":"110","acml_vol":"7"}]}).to_string();
                    Json(json!({"request":{"tr_id":"FHKUP03500100","query":{"FID_INPUT_ISCD":"0001"}},
                        "response":serde_json::from_str::<Value>(&raw).unwrap(),
                        "response_sha256":crate::candle_csv::sha(raw.as_bytes()),"raw_response":raw}))
                }
            }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let (root, service) = service("requested-kr-index-week");
        let _owner = crate::series_ledger_store::test_owner(&root);
        std::fs::remove_file(root.join("shared/market-calendar/market-ledger.json")).unwrap();
        let ts = |y, m, d| Utc.with_ymd_and_hms(y, m, d, 0, 0, 0).unwrap().timestamp();
        let key = IngestionKey { asset:"index_kr".into(), market:"krx".into(), symbol:"001".into(), timeframe:"W".into(),
                     physical_id: None,
                     identity_map_revision: None,};
        let (old, _) = service.register_required(key.clone(), "consumer_store_miss",
            Some(ts(2026,8,31)), Some(ts(2026,9,4))).unwrap();
        service.start(&ControlScope { request_id:Some(old.clone()), ..Default::default() }).unwrap();
        assert_eq!(service.dispatch_next().unwrap().unwrap().request_id, old);
        service.checkpoint(&old, Checkpoint::default(), 100, true).unwrap();
        let now = Seoul.with_ymd_and_hms(2026,9,11,16,9,59).unwrap().with_timezone(&Utc);
        let (date, represented, proof) = requested_index_date(root.to_str().unwrap(), "kr", "krx", Seoul, now).unwrap();
        assert_eq!((date.as_str(), represented, proof.as_str()), ("20260911", ts(2026,9,11), ""));
        let scope = ControlScope { asset:Some("index_kr".into()), request_source:Some("consumer_store_miss".into()), ..Default::default() };
        assert_eq!(service.advance_index_periods_to_requested_date(&scope, represented, &date, &proof).unwrap(), 1);
        assert_eq!(service.advance_index_periods_to_requested_date(&scope, represented, &date, &proof).unwrap(), 0);
        let request = service.snapshot_scope(&scope).into_iter().find(|r| r.restarted_from.as_deref() == Some(old.as_str())).unwrap();
        assert_eq!(request.required_end_ts, Some(represented));
        let mut state = offline_engine(&root, service, crate::ls_rest::LsAuth::test_fixture_at(&format!("http://{addr}")));
        state.gateway_internal_url = format!("http://{addr}");
        let result = ingest_one(&state, &request).await.unwrap();
        assert!(result.complete && result.terminal_error.is_none());
        let path = store_path(&state.data_root, &key, "001").unwrap();
        assert_eq!(crate::candle_csv::read(&path).unwrap().iter().map(|r| r.candle).collect::<Vec<_>>(),
            [Candle::new(ts(2026,9,11),100.,112.,99.,110.,7.)]);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        server.abort();
        std::fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn p5i_kis_index_windows_minutes_mapping_and_atomic_scale_hold() {
        let _worker_test = WORKER_TEST_LOCK.lock().await;
        use std::sync::atomic::AtomicUsize;
        let ls_calls = Arc::new(AtomicUsize::new(0));
        let ls_seen = ls_calls.clone();
        let wires = Arc::new(Mutex::new(Vec::<Value>::new()));
        let seen = wires.clone();
        let scale = Arc::new(AtomicUsize::new(1));
        let price = scale.clone();
        let identity_mode = Arc::new(AtomicUsize::new(0));
        let identity = identity_mode.clone();
        let app = axum::Router::new()
            .route("/v2/execute",axum::routing::post(move || { let seen=ls_seen.clone(); async move { seen.fetch_add(1,Ordering::SeqCst); axum::Json(json!({})) }}))
            .route("/internal/candle-ingestion/domestic-index/:symbol",axum::routing::get(move |axum::extract::Path(symbol): axum::extract::Path<String>,axum::extract::Query(q): axum::extract::Query<BTreeMap<String,String>>| {
                let seen=seen.clone(); let price=price.clone(); let identity=identity.clone(); async move {
                    seen.lock().unwrap().push(json!({"symbol":symbol,"q":q}));
                    let minute=q["period"].ends_with('m');
                    let mut rows=vec![];
                    let date=if minute { "20260901" } else { &q["from"] };
                    let first=chrono::NaiveDate::parse_from_str(date,"%Y%m%d").unwrap();
                    let last=if minute {first} else {chrono::NaiveDate::parse_from_str(&q["to"],"%Y%m%d").unwrap()};
                    let mut d=first;
                    while d<=last {
                        let v=100.*price.load(Ordering::SeqCst) as f64;
                        rows.push(json!({"stck_bsop_date":d.format("%Y%m%d").to_string(),"stck_cntg_hour":"100000","bstp_nmix_oprc":v.to_string(),"bstp_nmix_hgpr":v.to_string(),"bstp_nmix_lwpr":v.to_string(),"bstp_nmix_prpr":v.to_string(),"acml_vol":"10","cntg_vol":"2"}));
                        d=d.succ_opt().unwrap();
                    }
                    if minute {
                        let row=rows[0].clone();
                        rows=(0..102).map(|i| { let mut r=row.clone(); r["stck_cntg_hour"]=json!(format!("{:02}{:02}00",10+i/60,i%60)); r }).collect();
                    }
                    let mode=identity.load(Ordering::SeqCst);
                    let raw=json!({"rt_cd":"0","output1":{"bstp_cls_code":if mode==1 {"2001"} else {&symbol}},"output2":rows}).to_string();
                    axum::Json(json!({"request":{"tr_id":if minute {"FHKUP03500200"} else {"FHKUP03500100"},"query":{"FID_INPUT_ISCD":if mode==2 {"2001"} else {&symbol}}},"response":serde_json::from_str::<Value>(&raw).unwrap(),"response_sha256":crate::candle_csv::sha(raw.as_bytes()),"raw_response":raw}))
                }
            }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let (root, service) = service("p5i-kis-windows");
        let _owner = crate::series_ledger_store::test_owner(&root);
        let mut state = offline_engine(
            &root,
            service,
            crate::ls_rest::LsAuth::test_fixture_at(&format!("http://{addr}")),
        );
        state.gateway_internal_url = format!("http://{addr}");
        let start = Utc
            .with_ymd_and_hms(2026, 7, 1, 0, 0, 0)
            .unwrap()
            .timestamp();
        let end = start + 60 * 86400;
        let key = IngestionKey {
            asset: "index_kr".into(),
            market: "krx".into(),
            symbol: "001".into(),
            timeframe: "D".into(),

            physical_id: None,
            identity_map_revision: None,};
        let (id, _) = state
            .candle_ingestion
            .register_required(
                key.clone(),
                "integrity_recollection",
                Some(start),
                Some(end),
            )
            .unwrap();
        let mut request = state
            .candle_ingestion
            .snapshot()
            .into_iter()
            .find(|r| r.request_id == id)
            .unwrap();
        request.required_start_ts = None;
        request.required_end_ts = None;
        request.created_at = "2026-08-30T00:00:00Z".into();
        request.seed_depth_days = 60;
        // Real attributed LS row, intentionally a different scale. Its bytes survive.
        crate::candle_provenance::scope(async {
            let raw = "{\"fixture\":\"LS\"}";
            crate::candle_provenance::capture(ProviderProof {
                provider: "ls".into(),
                endpoint_tr: "t8429".into(),
                request_hash: crate::candle_csv::sha(b"ls fixture"),
                raw_response: raw.into(),
                response_hash: crate::candle_csv::sha(raw.as_bytes()),
                ..Default::default()
            });
            merge_write(
                &state.data_root,
                &key,
                "001",
                "ls:t8429",
                &[Candle::new(start, 10., 10., 10., 10., 1.)],
            )
            .await
            .unwrap();
        })
        .await;
        let path = store_path(&state.data_root, &key, "001").unwrap();
        let before = std::fs::read(&path).unwrap();
        let page = ingest_one(&state, &request).await.unwrap();
        assert!(!page.complete);
        assert_eq!(
            std::fs::read(&path).unwrap(),
            before,
            "partial pages stay staged"
        );
        request.checkpoint = page.checkpoint;
        let page = ingest_one(&state, &request).await.unwrap();
        assert!(page.complete);
        let saved = crate::candle_csv::read(&path).unwrap();
        assert_eq!(saved.len(), 61);
        assert_eq!(saved[0].source, "ls");
        assert_eq!(saved[0].candle.close, 10.);
        assert!(saved[1..].iter().all(|r| r.source == "kis"));
        assert!(std::fs::read(&path).unwrap().starts_with(&before));
        assert_eq!(wires.lock().unwrap().len(), 2);
        // A new date plus changed confirmed KIS overlap must commit neither.
        let stable = std::fs::read(&path).unwrap();
        scale.store(2, Ordering::SeqCst);
        request.request_id = "p5i-scale".into();
        request.checkpoint = Checkpoint::default();
        request.required_start_ts = Some(end);
        request.required_end_ts = Some(end + 86400);
        let err = ingest_one(&state, &request).await.unwrap_err();
        assert!(format!("{err:#}").contains("scale mismatch — 한투 재적재(U10) 필요"));
        record_ingestion_failure(&state.candle_ingestion, &id, &err).unwrap();
        assert!(
            !state.candle_ingestion.snapshot()[0]
                .error
                .as_ref()
                .unwrap()
                .resumable
        );
        assert_eq!(
            std::fs::read(&path).unwrap(),
            stable,
            "zero mixed rows after hold"
        );
        scale.store(1, Ordering::SeqCst);
        // N1: consumer refresh joins the saved tail in one page, even with a
        // ten-year default depth. Integrity/deep-history walks above still finish.
        request.request_id = "p5i-incremental".into();
        request.request_source = "consumer_store_miss".into();
        request.required_start_ts = None;
        request.seed_depth_days = 3650;
        let calls_before = wires.lock().unwrap().len();
        let refreshed = ingest_one(&state, &request).await.unwrap();
        assert!(refreshed.complete);
        assert_eq!(wires.lock().unwrap().len(), calls_before + 1);
        request.request_source = "integrity_recollection".into();
        request.required_start_ts = Some(end);
        let stable = std::fs::read(&path).unwrap();
        for mode in [1, 2] {
            identity_mode.store(mode, Ordering::SeqCst);
            let err = ingest_one(&state, &request).await.unwrap_err();
            assert!(format!("{err:#}").contains("identity mismatch"));
            assert_eq!(std::fs::read(&path).unwrap(), stable);
        }
        identity_mode.store(0, Ordering::SeqCst);
        for (symbol, kis) in [("301", "1001"), ("101", "2001")] {
            request.request_id = format!("p5i-minute-{symbol}");
            request.key.symbol = symbol.into();
            request.key.timeframe = "1m".into();
            request.required_start_ts = Some(
                Seoul
                    .with_ymd_and_hms(2026, 9, 1, 10, 0, 0)
                    .unwrap()
                    .timestamp(),
            );
            request.required_end_ts = request.required_start_ts.map(|ts| ts + 101 * 60);
            let result = ingest_one(&state, &request).await.unwrap();
            assert!(result.complete);
            assert!(result.terminal_error.is_none());
            let rows = crate::candle_csv::read(
                &store_path(&state.data_root, &request.key, symbol).unwrap(),
            )
            .unwrap();
            assert_eq!(rows.len(), 102);
            assert_eq!(rows[0].source, "kis");
            assert_eq!(rows[0].candle.volume, 2.);
            let proof: crate::candle_provenance::Proof = serde_json::from_slice(
                &std::fs::read(crate::candle_provenance::path(
                    &state.data_root,
                    &rows[0].proof_id,
                ))
                .unwrap(),
            )
            .unwrap();
            let page = &proof.provider_proofs[0];
            assert!(matches!(
                page.end_proof.as_ref(),
                Some(EndProof::KisIndexMinuteWindow {
                    past_data_included: true,
                    max_rows: 102,
                    observed_rows: 102,
                    ..
                })
            ));
            let raw =
                std::fs::read(std::path::Path::new(&state.data_root).join(&page.raw_response_ref))
                    .unwrap();
            assert_eq!(crate::candle_csv::sha(&raw), page.response_hash);
            assert_eq!(
                serde_json::from_slice::<Value>(&raw).unwrap()["output2"]
                    .as_array()
                    .unwrap()
                    .len(),
                102
            );
            let wire = wires.lock().unwrap().last().unwrap().clone();
            assert_eq!(wire["symbol"], kis);
            assert_eq!(wire["q"]["past"], "Y");
            request.request_id = format!("p5i-minute-limited-{symbol}");
            request.required_start_ts = Some(start);
            let result = ingest_one(&state, &request).await.unwrap();
            assert!(result.terminal_error.unwrap().contains("P8 실측 이월"));
        }
        // B3: terminal_error is consumed by the real worker into a durable,
        // non-resumable coverage_unattainable failure after saving 102 bars.
        let (minute_id, _) = state.candle_ingestion.register_required(
            IngestionKey { asset: "index_kr".into(), market: "krx".into(),
                symbol: "001".into(), timeframe: "1m".into(),
                        physical_id: None,
                        identity_map_revision: None,},
            "consumer_store_miss", Some(start), Some(end + 3 * 86400),
        ).unwrap();
        state.candle_ingestion.start(&ControlScope {
            request_id: Some(minute_id.clone()), ..ControlScope::default()
        }).unwrap();
        let state = Arc::new(state);
        tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                let r = state.candle_ingestion.snapshot().into_iter().find(|r| r.request_id == minute_id).unwrap();
                if r.state == RequestState::Failed && !WORKER_RUNNING.load(Ordering::Acquire) {
                    let error = r.error.unwrap();
                    assert_eq!(error.error_class, "coverage_unattainable");
                    assert!(!error.resumable);
                    assert_eq!(r.checkpoint.rows_written, 102);
                    break;
                }
                // BT #126: observe WORKER_RUNNING before the next re-wake (the claim is off-thread).
                spawn_worker(state.clone());
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        }).await.unwrap();
        assert_eq!(
            ls_calls.load(Ordering::SeqCst),
            0,
            "t8429/t8409/t1511 sends"
        );
        server.abort();
        std::fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn p5i_f1_month_windows_never_store_clipped_aggregates() {
        use chrono::Datelike;
        let windows = Arc::new(Mutex::new(Vec::new()));
        let seen = windows.clone();
        let app = axum::Router::new().route(
            "/internal/candle-ingestion/domestic-index/:symbol",
            axum::routing::get(move |axum::extract::Query(q): axum::extract::Query<BTreeMap<String, String>>| {
                let seen = seen.clone();
                async move {
                    let from = chrono::NaiveDate::parse_from_str(&q["from"], "%Y%m%d").unwrap();
                    let to = chrono::NaiveDate::parse_from_str(&q["to"], "%Y%m%d").unwrap();
                    seen.lock().unwrap().push((from, to));
                    let mut month = from.with_day(1).unwrap();
                    let mut rows = vec![];
                    while month <= to {
                        let next = month.checked_add_months(chrono::Months::new(1)).unwrap();
                        // Deliberately aggregate ONLY the requested intersection.
                        // A mid-month window yields a truncated volume and fails
                        // the stored full-month assertions below.
                        let days = (to.min(next.pred_opt().unwrap()) - from.max(month)).num_days() + 1;
                        rows.push(json!({"stck_bsop_date":month.format("%Y%m%d").to_string(),
                            "bstp_nmix_oprc":"100", "bstp_nmix_hgpr":"100", "bstp_nmix_lwpr":"100",
                            "bstp_nmix_prpr":"100", "acml_vol":days.to_string()}));
                        month = next;
                    }
                    let raw = json!({"rt_cd":"0", "output1":{"bstp_cls_code":"0001"}, "output2":rows}).to_string();
                    axum::Json(json!({"request":{"tr_id":"FHKUP03500100","query":{"FID_INPUT_ISCD":"0001"}},
                        "response":serde_json::from_str::<Value>(&raw).unwrap(),
                        "response_sha256":crate::candle_csv::sha(raw.as_bytes()),"raw_response":raw}))
                }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let (root, service) = service("p5i-f1-months");
        let _owner = crate::series_ledger_store::test_owner(&root);
        // The standard owner fixture covers 2026. Supply the earlier synthetic
        // labels needed by this two-window monthly test through the same ledger.
        let calendar = root.join("shared/market-calendar/market-ledger.json");
        let mut ledger: Value = serde_json::from_slice(&std::fs::read(&calendar).unwrap()).unwrap();
        let entries = ledger["entries"].as_array_mut().unwrap();
        let template = entries.iter().find(|e| e["market"] == "kr" && e["venue"] == "krx").unwrap().clone();
        for year in 2021..2026 {
            for month in 1..=12 {
                let date = format!("{year}{month:02}01");
                let mut entry = template.clone();
                entry["date"] = json!(date);
                entry["proof"]["proof_id"] = json!(format!("p5i-f1-mock:{date}"));
                entries.push(entry);
            }
        }
        crate::backfill_util::write_atomic(&calendar, &ledger.to_string()).unwrap();
        let mut state = offline_engine(&root, service, crate::ls_rest::LsAuth::test_fixture_at("http://127.0.0.1:1"));
        state.gateway_internal_url = format!("http://{addr}");
        let ts = |y, m, d| Utc.with_ymd_and_hms(y, m, d, 0, 0, 0).unwrap().timestamp();
        let key = IngestionKey { asset:"index_kr".into(), market:"krx".into(), symbol:"001".into(), timeframe:"M".into(),
                     physical_id: None,
                     identity_map_revision: None,};
        let (id, _) = state.candle_ingestion.register_required(key.clone(), "integrity_recollection",
            Some(ts(2021, 7, 13)), Some(ts(2026, 8, 30))).unwrap();
        let mut request = state.candle_ingestion.snapshot().into_iter().find(|r| r.request_id == id).unwrap();
        let path = store_path(&state.data_root, &key, "001").unwrap();
        let first = ingest_one(&state, &request).await.unwrap();
        assert!(!first.complete);
        assert!(!path.exists());
        request.checkpoint = first.checkpoint;
        assert!(ingest_one(&state, &request).await.unwrap().complete);
        let rows = crate::candle_csv::read(&path).unwrap();
        assert_eq!(rows.len(), 61); // Aug 2021 .. Aug 2026; partial floor July excluded.
        for row in rows {
            let month = chrono::DateTime::from_timestamp(row.candle.ts, 0).unwrap().date_naive();
            let days = (month.checked_add_months(chrono::Months::new(1)).unwrap() - month).num_days();
            assert_eq!(month.day(), 1);
            assert_eq!(row.candle.volume, days as f64, "clipped month {month}");
        }
        let windows = windows.lock().unwrap();
        assert_eq!(windows.len(), 2);
        assert_eq!(windows[0].0.day(), 1);
        assert_eq!(windows[1].0, chrono::NaiveDate::from_ymd_opt(2021, 8, 1).unwrap());
        assert_eq!(windows[1].1.succ_opt().unwrap(), windows[0].0);
        server.abort();
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn calendar_evidence_index_series_register_once_per_seoul_day() {
        use chrono::TimeZone as _;
        let (root, service) = service("calendar-evidence-once");
        let before = Seoul
            .with_ymd_and_hms(2026, 9, 3, 16, 11, 0)
            .unwrap()
            .with_timezone(&Utc);
        let due = before + chrono::TimeDelta::minutes(1);
        assert_eq!(
            service
                .schedule_calendar_evidence_at(before, (16, 12))
                .unwrap(),
            0
        );
        assert_eq!(
            service
                .schedule_calendar_evidence_at(due, (16, 12))
                .unwrap(),
            3
        );
        assert_eq!(
            service
                .schedule_calendar_evidence_at(due, (16, 12))
                .unwrap(),
            0
        );
        assert_eq!(service.snapshot().len(), 3);
        assert!(service
            .snapshot()
            .iter()
            .all(|request| request.state == RequestState::Queued));
        let reopened = CandleIngestionService::open(root.to_string_lossy().as_ref()).unwrap();
        assert_eq!(
            reopened
                .schedule_calendar_evidence_at(due, (16, 12))
                .unwrap(),
            0
        );
        let weekend = Seoul
            .with_ymd_and_hms(2026, 9, 5, 16, 12, 0)
            .unwrap()
            .with_timezone(&Utc);
        assert_eq!(
            reopened
                .schedule_calendar_evidence_at(weekend, (16, 12))
                .unwrap(),
            0
        );
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn calendar_evidence_registration_reuses_completed_series_and_clears_index_cursor() {
        use chrono::TimeZone as _;
        let (root, service) = service("calendar-evidence-reuse");
        let yesterday = Seoul
            .with_ymd_and_hms(2026, 9, 2, 16, 12, 0)
            .unwrap()
            .with_timezone(&Utc);
        let today = yesterday + chrono::TimeDelta::days(1);
        service
            .schedule_calendar_evidence_at(yesterday, (16, 12))
            .unwrap();
        for _ in 0..3 {
            let request = service.dispatch_next().unwrap().unwrap();
            service
                .checkpoint(
                    &request.request_id,
                    Checkpoint {
                        cursor: "old-t8429-cursor".into(),
                        ..Checkpoint::default()
                    },
                    100,
                    true,
                )
                .unwrap();
        }
        assert_eq!(
            service
                .schedule_calendar_evidence_at(today, (16, 12))
                .unwrap(),
            3
        );
        let (_, today_ts) = represented_seoul_day(today);
        assert!(service
            .snapshot()
            .iter()
            .all(|request| request.state == RequestState::Queued
                && request.required_end_ts == Some(today_ts)
                && request.checkpoint.cursor.is_empty()));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn calendar_evidence_marker_retries_failed_old_generation_until_viable_generation_exists() {
        use chrono::TimeZone as _;
        let (root, service) = service("calendar-evidence-failed-first");
        let now = Seoul
            .with_ymd_and_hms(2026, 9, 3, 16, 12, 0)
            .unwrap()
            .with_timezone(&Utc);
        let (_, represented_ts) = represented_seoul_day(now);
        let (first_id, _) = service
            .register_required(
                IngestionKey {
                    asset: "index_kr".into(),
                    market: "krx".into(),
                    symbol: "001".into(),
                    timeframe: "D".into(),

                    physical_id: None,
                    identity_map_revision: None,},
                "consumer_store_miss",
                None,
                Some(represented_ts),
            )
            .unwrap();
        service
            .fail(
                &first_id,
                "fixture",
                "failed_old_generation",
                "fixture",
                false,
            )
            .unwrap();
        assert!(service
            .schedule_calendar_evidence_at(now, (16, 12))
            .is_err());
        assert!(!service
            .promotion_markers()
            .contains_key(INDEX_CALENDAR_EVIDENCE_MARKER));
        let scope = ControlScope {
            request_id: Some(first_id),
            ..ControlScope::default()
        };
        assert_eq!(
            service
                .restart(&scope, RestartMode::FromScratch)
                .unwrap()
                .len(),
            1
        );
        assert_eq!(
            service
                .schedule_calendar_evidence_at(now, (16, 12))
                .unwrap(),
            3
        );
        assert_eq!(
            service
                .promotion_markers()
                .get(INDEX_CALENDAR_EVIDENCE_MARKER)
                .map(String::as_str),
            Some("20260903")
        );
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn stale_finalization_recovery_registers_new_calendar_generation_next_trading_day() {
        let (root, service) = service("stale-calendar-next-day");
        let yesterday = Seoul
            .with_ymd_and_hms(2026, 9, 3, 16, 12, 0)
            .unwrap()
            .with_timezone(&Utc);
        let today = Seoul
            .with_ymd_and_hms(2026, 9, 4, 16, 12, 0)
            .unwrap()
            .with_timezone(&Utc);
        let (_, yesterday_ts) = represented_seoul_day(yesterday);
        let (_, today_ts) = represented_seoul_day(today);
        assert_eq!(
            service
                .schedule_calendar_evidence_at(yesterday, (16, 12))
                .unwrap(),
            3
        );
        let mut old_ids = Vec::new();
        for _ in 0..3 {
            let request = service.dispatch_next().unwrap().unwrap();
            old_ids.push(request.request_id.clone());
            service
                .checkpoint(&request.request_id, Checkpoint::default(), 100, true)
                .unwrap();
        }
        assert_eq!(
            service
                .requeue_index_periods_for_finalization(
                    &ControlScope {
                        all: true,
                        ..ControlScope::default()
                    },
                    yesterday_ts
                )
                .unwrap(),
            3
        );
        // A process exits while one finalization is running. Recovery preserves
        // all three finalization cursors, including the interrupted one.
        let running = service.dispatch_next().unwrap().unwrap();
        assert_eq!(running.state, RequestState::Running);
        drop(service);
        let recovered = CandleIngestionService::open(root.to_str().unwrap()).unwrap();
        for id in &old_ids {
            let request = recovered
                .snapshot()
                .into_iter()
                .find(|r| &r.request_id == id)
                .unwrap();
            assert_eq!(request.state, RequestState::Queued);
            assert_eq!(request.checkpoint.cursor, INDEX_PERIOD_FINALIZATION_CURSOR);
            let error = ensure_current_finalization_date(&request, today).unwrap_err();
            assert!(error.to_string().contains("finalization_stale"));
            record_ingestion_failure(&recovered, id, &error).unwrap();
        }
        let old = recovered.snapshot();
        assert_eq!(
            recovered
                .schedule_calendar_evidence_at(today, (16, 12))
                .unwrap(),
            3
        );
        assert_eq!(recovered.snapshot().len(), 6);
        assert!(recovered.calendar_evidence_registered(today_ts));
        assert_eq!(
            recovered.promotion_markers()[INDEX_CALENDAR_EVIDENCE_MARKER],
            "20260904"
        );
        for id in &old_ids {
            let request = recovered
                .snapshot()
                .into_iter()
                .find(|r| &r.request_id == id)
                .unwrap();
            assert_eq!(request.state, RequestState::Failed);
            assert_eq!(request.required_end_ts, Some(yesterday_ts));
            assert_eq!(request.checkpoint.cursor, INDEX_PERIOD_FINALIZATION_CURSOR);
            assert_eq!(
                request.error.as_ref().unwrap().error_class,
                "finalization_stale"
            );
        }
        for _ in 0..3 {
            let request = recovered.dispatch_next().unwrap().unwrap();
            assert!(!old_ids.contains(&request.request_id));
            assert_eq!(request.required_end_ts, Some(today_ts));
            assert!(request.checkpoint.cursor.is_empty());
            recovered
                .checkpoint(&request.request_id, Checkpoint::default(), 100, true)
                .unwrap();
        }
        assert_eq!(
            recovered
                .requeue_index_periods_for_finalization(
                    &ControlScope {
                        all: true,
                        ..ControlScope::default()
                    },
                    today_ts
                )
                .unwrap(),
            3
        );
        assert_eq!(
            recovered
                .requeue_index_periods_for_finalization(
                    &ControlScope {
                        all: true,
                        ..ControlScope::default()
                    },
                    today_ts
                )
                .unwrap(),
            0
        );
        assert_eq!(
            old,
            recovered
                .snapshot()
                .into_iter()
                .filter(|r| old_ids.contains(&r.request_id))
                .collect::<Vec<_>>()
        );
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn calendar_registration_uses_newest_generation_when_forward_clone_is_stale() {
        let (root, service) = service("stale-forward-clone");
        let yesterday = Seoul
            .with_ymd_and_hms(2026, 9, 3, 16, 12, 0)
            .unwrap()
            .with_timezone(&Utc);
        let today = Seoul
            .with_ymd_and_hms(2026, 9, 4, 16, 12, 0)
            .unwrap()
            .with_timezone(&Utc);
        let (_, old_ts) = represented_seoul_day(yesterday);
        let (_, new_ts) = represented_seoul_day(today);
        let (old_id, _) = service
            .register_required(
                IngestionKey {
                    asset: "index_kr".into(),
                    market: "krx".into(),
                    symbol: "001".into(),
                    timeframe: "D".into(),

                    physical_id: None,
                    identity_map_revision: None,},
                "consumer_store_miss",
                None,
                Some(old_ts),
            )
            .unwrap();
        let scope = ControlScope {
            request_id: Some(old_id.clone()),
            ..ControlScope::default()
        };
        service.start(&scope).unwrap();
        let first = service.dispatch_next().unwrap().unwrap();
        service
            .checkpoint(&first.request_id, Checkpoint::default(), 100, true)
            .unwrap();
        let clone_id = service
            .restart(&scope, RestartMode::FromScratch)
            .unwrap()
            .remove(0);
        let clone = service.dispatch_next().unwrap().unwrap();
        assert_eq!(clone.request_id, clone_id);
        service
            .checkpoint(&clone_id, Checkpoint::default(), 100, true)
            .unwrap();
        assert_eq!(
            service
                .requeue_index_periods_for_finalization(
                    &ControlScope {
                        request_id: Some(clone_id.clone()),
                        ..ControlScope::default()
                    },
                    old_ts
                )
                .unwrap(),
            1
        );
        let clone = service.dispatch_next().unwrap().unwrap();
        let error = ensure_current_finalization_date(&clone, today).unwrap_err();
        assert!(error.to_string().contains("finalization_stale"));
        record_ingestion_failure(&service, &clone_id, &error).unwrap();
        drop(service);
        let reopened = CandleIngestionService::open(root.to_str().unwrap()).unwrap();
        assert_eq!(
            reopened
                .schedule_calendar_evidence_at(today, (16, 12))
                .unwrap(),
            3
        );
        let rows = reopened.snapshot();
        assert_eq!(rows.len(), 5);
        assert_eq!(
            rows.iter().find(|r| r.request_id == old_id).unwrap().state,
            RequestState::Completed
        );
        let stale = rows.iter().find(|r| r.request_id == clone_id).unwrap();
        assert_eq!(stale.state, RequestState::Failed);
        assert_eq!(stale.required_end_ts, Some(old_ts));
        assert_eq!(stale.checkpoint.cursor, INDEX_PERIOD_FINALIZATION_CURSOR);
        let current = rows
            .iter()
            .find(|r| r.key.symbol == "001" && r.required_end_ts == Some(new_ts))
            .unwrap();
        assert_eq!(current.state, RequestState::Queued);
        assert!(current.checkpoint.cursor.is_empty());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn next_day_registration_does_not_advance_queued_finalization_cursor() {
        let (root, service) = service("queued-finalization-next-day");
        let yesterday = Seoul
            .with_ymd_and_hms(2026, 9, 3, 16, 12, 0)
            .unwrap()
            .with_timezone(&Utc);
        let today = Seoul
            .with_ymd_and_hms(2026, 9, 4, 16, 12, 0)
            .unwrap()
            .with_timezone(&Utc);
        let (_, old_ts) = represented_seoul_day(yesterday);
        let (_, new_ts) = represented_seoul_day(today);
        service
            .schedule_calendar_evidence_at(yesterday, (16, 12))
            .unwrap();
        for _ in 0..3 {
            let request = service.dispatch_next().unwrap().unwrap();
            service
                .checkpoint(&request.request_id, Checkpoint::default(), 100, true)
                .unwrap();
        }
        assert_eq!(
            service
                .requeue_index_periods_for_finalization(
                    &ControlScope {
                        all: true,
                        ..ControlScope::default()
                    },
                    old_ts
                )
                .unwrap(),
            3
        );
        drop(service);
        let recovered = CandleIngestionService::open(root.to_str().unwrap()).unwrap();
        assert_eq!(
            recovered
                .schedule_calendar_evidence_at(today, (16, 12))
                .unwrap(),
            3
        );
        let rows = recovered.snapshot();
        assert_eq!(rows.len(), 6);
        for symbol in crate::data_integrity_ledger::CALENDAR_EVIDENCE_INDEX_SYMBOLS {
            let old = rows
                .iter()
                .find(|r| r.key.symbol == symbol && r.required_end_ts == Some(old_ts))
                .unwrap();
            let current = rows
                .iter()
                .find(|r| r.key.symbol == symbol && r.required_end_ts == Some(new_ts))
                .unwrap();
            assert_eq!(old.state, RequestState::Queued);
            assert_eq!(old.checkpoint.cursor, INDEX_PERIOD_FINALIZATION_CURSOR);
            assert_eq!(current.state, RequestState::Queued);
            assert!(current.checkpoint.cursor.is_empty());
        }
        let old = recovered.dispatch_next().unwrap().unwrap();
        assert_eq!(old.required_end_ts, Some(old_ts));
        let error = ensure_current_finalization_date(&old, today).unwrap_err();
        record_ingestion_failure(&recovered, &old.request_id, &error).unwrap();
        assert_eq!(
            recovered
                .snapshot()
                .iter()
                .filter(|r| r.required_end_ts == Some(new_ts) && r.state == RequestState::Queued)
                .count(),
            3
        );
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn consumer_store_miss_registration_keeps_existing_failed_request_contract() {
        let (root, service) = service("consumer-failed-unchanged");
        let yesterday = Seoul
            .with_ymd_and_hms(2026, 9, 3, 16, 12, 0)
            .unwrap()
            .with_timezone(&Utc);
        let today = Seoul
            .with_ymd_and_hms(2026, 9, 4, 16, 12, 0)
            .unwrap()
            .with_timezone(&Utc);
        let (_, old_ts) = represented_seoul_day(yesterday);
        let (_, new_ts) = represented_seoul_day(today);
        let key = IngestionKey {
            asset: "index_kr".into(),
            market: "krx".into(),
            symbol: "001".into(),
            timeframe: "D".into(),

            physical_id: None,
            identity_map_revision: None,};
        let (first_id, _) = service
            .register_required(key.clone(), "consumer_store_miss", None, Some(old_ts))
            .unwrap();
        let scope = ControlScope {
            request_id: Some(first_id.clone()),
            ..ControlScope::default()
        };
        service.start(&scope).unwrap();
        service.dispatch_next().unwrap().unwrap();
        service
            .fail(
                &first_id,
                "fetch_or_write",
                "ingestion_failed",
                "fixture",
                false,
            )
            .unwrap();
        let clone_id = service
            .restart(&scope, RestartMode::FromScratch)
            .unwrap()
            .remove(0);
        let (selected, existing) = service
            .register_required(key, "consumer_store_miss", None, Some(new_ts))
            .unwrap();
        assert!(existing);
        assert_eq!(selected, first_id);
        let requests = service.snapshot();
        assert_eq!(requests.len(), 2);
        assert_eq!(requests[0].state, RequestState::Failed);
        assert_eq!(
            requests[0].error.as_ref().unwrap().error_class,
            "ingestion_failed"
        );
        assert_eq!(requests[1].request_id, clone_id);
        assert_eq!(requests[1].required_end_ts, Some(old_ts));
        let _ = std::fs::remove_dir_all(root);
    }

    #[tokio::test(flavor = "current_thread")]
    async fn bt126_f2_stage_page_reads_staging_csv_off_tokio_runtime_thread() {
        use chrono::TimeZone as _;
        let runtime_tid = std::thread::current().id();
        let (root, service) = service("bt126-f2-stage");
        let now = Seoul.with_ymd_and_hms(2026, 9, 3, 16, 21, 0).unwrap().with_timezone(&Utc);
        service.schedule_calendar_evidence_at(now, (16, 12)).unwrap();
        let request = service.snapshot().remove(0);
        let _ledger_owner = crate::series_ledger_store::test_owner(&root);
        let (_, today_ts) = represented_seoul_day(now);
        let old = Candle::new(today_ts - 86400, 10.0, 11.0, 9.0, 10.0, 1.0);
        for (rows, complete) in [(vec![old], false), (vec![], true)] {
            stage_page_and_commit(
                root.to_str().unwrap(),
                &request.request_id,
                &request.key,
                &request.key.symbol,
                "fixture",
                &rows,
                complete,
            )
            .await
            .unwrap();
        }
        let staging = root
            .join("candle-ingestion/staging")
            .join(format!("{}.csv", request.request_id));
        let seen = crate::candle_csv::test_async_read_threads(&staging);
        assert!(!seen.is_empty());
        assert!(seen.iter().all(|t| *t != runtime_tid), "{seen:?}");
    }

    #[tokio::test]
    async fn n13_u9_finalization_skips_when_provider_has_no_represented_row() {
        use chrono::TimeZone as _;
        let (root, service) = service("finalization-no-row");
        let now = Seoul
            .with_ymd_and_hms(2026, 9, 3, 16, 21, 0)
            .unwrap()
            .with_timezone(&Utc);
        service
            .schedule_calendar_evidence_at(now, (16, 12))
            .unwrap();
        let request = service.snapshot().remove(0);
        let _ledger_owner = crate::series_ledger_store::test_owner(&root);
        let (_, today_ts) = represented_seoul_day(now);
        let path = store_path(root.to_str().unwrap(), &request.key, &request.key.symbol).unwrap();
        let old = Candle::new(today_ts - 86400, 10.0, 11.0, 9.0, 10.0, 1.0);
        stage_page_and_commit(
            root.to_str().unwrap(),
            &request.request_id,
            &request.key,
            &request.key.symbol,
            "fixture",
            &[old],
            false,
        )
        .await
        .unwrap();
        stage_page_and_commit(
            root.to_str().unwrap(),
            &request.request_id,
            &request.key,
            &request.key.symbol,
            "fixture",
            &[],
            true,
        )
        .await
        .unwrap();
        assert!(!committed_represented_row_exists(
            root.to_str().unwrap(),
            &request,
            &request.key.symbol
        )
        .unwrap());
        assert_eq!(read_csv(&path).unwrap(), vec![old]);
        let _ = std::fs::remove_dir_all(root);
    }

    #[tokio::test]
    async fn n13_u9_finalization_keeps_sep3_store_with_sep7_represented_row() {
        use chrono::TimeZone as _;
        let (root, service) = service("finalization-first-page");
        let now = Seoul
            .with_ymd_and_hms(2026, 9, 7, 16, 21, 0)
            .unwrap()
            .with_timezone(&Utc);
        service
            .schedule_calendar_evidence_at(now, (16, 12))
            .unwrap();
        let request = service.snapshot().remove(0);
        let _ledger_owner = crate::series_ledger_store::test_owner(&root);
        let (_, today_ts) = represented_seoul_day(now);
        let path = store_path(root.to_str().unwrap(), &request.key, &request.key.symbol).unwrap();
        let today_row = Candle::new(today_ts, 10.0, 11.0, 9.0, 10.0, 1.0);
        let old_ts = Utc
            .with_ymd_and_hms(2026, 9, 3, 0, 0, 0)
            .unwrap()
            .timestamp();
        let old = Candle::new(old_ts, 10.0, 11.0, 9.0, 10.0, 1.0);
        stage_page_and_commit(
            root.to_str().unwrap(),
            &request.request_id,
            &request.key,
            &request.key.symbol,
            "fixture",
            &[today_row],
            false,
        )
        .await
        .unwrap();
        assert!(!path.exists());
        stage_page_and_commit(
            root.to_str().unwrap(),
            &request.request_id,
            &request.key,
            &request.key.symbol,
            "fixture",
            &[old],
            true,
        )
        .await
        .unwrap();
        assert!(committed_represented_row_exists(
            root.to_str().unwrap(),
            &request,
            &request.key.symbol
        )
        .unwrap());
        assert_eq!(read_csv(&path).unwrap(), vec![old, today_row]);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn late_completed_calendar_evidence_series_is_still_finalized_today() {
        use chrono::TimeZone as _;
        let (root, service) = service("calendar-evidence-late");
        let now = Seoul
            .with_ymd_and_hms(2026, 9, 3, 16, 21, 0)
            .unwrap()
            .with_timezone(&Utc);
        service
            .schedule_calendar_evidence_at(now, (16, 12))
            .unwrap();
        let request = service.dispatch_next().unwrap().unwrap();
        service
            .checkpoint(&request.request_id, Checkpoint::default(), 100, true)
            .unwrap();
        assert!(late_index_finalization_due(&request, now));
        let scope = ControlScope {
            request_id: Some(request.request_id.clone()),
            ..ControlScope::default()
        };
        let (_, today_ts) = represented_seoul_day(now);
        assert_eq!(
            service
                .requeue_index_periods_for_finalization(&scope, today_ts)
                .unwrap(),
            1
        );
        assert_eq!(
            service
                .requeue_index_periods_for_finalization(&scope, today_ts)
                .unwrap(),
            0
        );
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn promotion_marker_waits_for_pending_evidence_series() {
        use chrono::TimeZone as _;
        let (root, service) = service("calendar-evidence-pending");
        let now = Seoul
            .with_ymd_and_hms(2026, 9, 3, 16, 21, 0)
            .unwrap()
            .with_timezone(&Utc);
        service
            .schedule_calendar_evidence_at(now, (16, 12))
            .unwrap();
        let (_, today_ts) = represented_seoul_day(now);
        assert!(service.index_finalization_pending(today_ts));
        assert!(!service
            .mark_index_finalization_complete_if_ready("20260903", today_ts)
            .unwrap());
        assert!(!service
            .promotion_markers()
            .contains_key(INDEX_PERIOD_FINALIZATION_MARKER));
        for _ in 0..3 {
            let request = service.dispatch_next().unwrap().unwrap();
            service
                .checkpoint(&request.request_id, Checkpoint::default(), 100, true)
                .unwrap();
        }
        let scope = ControlScope {
            asset: Some("index_kr".into()),
            request_source: Some("consumer_store_miss".into()),
            ..ControlScope::default()
        };
        assert_eq!(
            service
                .requeue_index_periods_for_finalization(&scope, today_ts)
                .unwrap(),
            3
        );
        assert!(!service
            .mark_index_finalization_complete_if_ready("20260903", today_ts)
            .unwrap());
        for _ in 0..3 {
            let request = service.dispatch_next().unwrap().unwrap();
            service
                .checkpoint(
                    &request.request_id,
                    Checkpoint {
                        cursor: INDEX_PERIOD_FINALIZATION_DONE.into(),
                        ..Checkpoint::default()
                    },
                    100,
                    true,
                )
                .unwrap();
        }
        assert!(service
            .mark_index_finalization_complete_if_ready("20260903", today_ts)
            .unwrap());
        assert_eq!(
            service
                .promotion_markers()
                .get(INDEX_PERIOD_FINALIZATION_MARKER)
                .map(String::as_str),
            Some("20260903")
        );
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn stale_dated_request_is_not_finalized_with_todays_quote() {
        use chrono::TimeZone as _;
        let (root, service) = service("calendar-evidence-stale");
        let yesterday = Seoul
            .with_ymd_and_hms(2026, 9, 2, 16, 21, 0)
            .unwrap()
            .with_timezone(&Utc);
        let today = yesterday + chrono::TimeDelta::days(1);
        service
            .schedule_calendar_evidence_at(yesterday, (16, 12))
            .unwrap();
        let request = service.dispatch_next().unwrap().unwrap();
        service
            .checkpoint(&request.request_id, Checkpoint::default(), 100, true)
            .unwrap();
        let scope = ControlScope {
            request_id: Some(request.request_id.clone()),
            ..ControlScope::default()
        };
        let (_, yesterday_ts) = represented_seoul_day(yesterday);
        assert_eq!(
            service
                .requeue_index_periods_for_finalization(&scope, yesterday_ts)
                .unwrap(),
            1
        );
        let running = service.dispatch_next().unwrap().unwrap();
        assert_eq!(running.checkpoint.cursor, INDEX_PERIOD_FINALIZATION_CURSOR);
        let reopened = CandleIngestionService::open(root.to_string_lossy().as_ref()).unwrap();
        let recovered = reopened
            .snapshot()
            .into_iter()
            .find(|item| item.request_id == request.request_id)
            .unwrap();
        assert_eq!(recovered.state, RequestState::Queued);
        assert_eq!(
            recovered.checkpoint.cursor,
            INDEX_PERIOD_FINALIZATION_CURSOR
        );
        assert!(ensure_current_finalization_date(&recovered, today)
            .unwrap_err()
            .to_string()
            .contains("finalization_stale"));
        assert!(ensure_current_finalization_date(&recovered, yesterday).is_ok());
        let _ = std::fs::remove_dir_all(root);
    }

    fn write_us_calendar(root: &Path, dates: &[(&str, &str)]) {
        let dir = root.join("shared/market-calendar");
        std::fs::create_dir_all(&dir).unwrap();
        let entries = dates
            .iter()
            .map(|(date, state)| {
                json!({
                    "market": "us",
                    "venue": "regular",
                    "date": date,
                    "state": state,
                    "source": "w_idxus_fixture",
                    "proof": {
                        "proof_id": format!("w-idxus-calendar-proof-{date}"),
                        "kind": "w_idxus_fixture",
                        "provider_record_refs": [],
                        "raw_response_refs": [],
                        "request_hashes": [],
                        "response_hashes": [],
                        "end_proofs": [],
                        "source_refs": [],
                        "source_row_hashes": []
                    }
                })
            })
            .collect::<Vec<_>>();
        std::fs::write(
            dir.join("market-ledger.json"),
            serde_json::to_vec(&json!({
                "schema_version": 1,
                "generated_at": "2026-09-08T20:25:00Z",
                "entries": entries
            }))
            .unwrap(),
        )
        .unwrap();
    }

    fn complete_consumer_series(
        service: &CandleIngestionService,
        asset: &str,
        market: &str,
        symbol: &str,
        timeframe: &str,
        required_end_ts: i64,
    ) -> String {
        let (id, _) = service
            .register_required(
                IngestionKey {
                    asset: asset.into(),
                    market: market.into(),
                    symbol: symbol.into(),
                    timeframe: timeframe.into(),

                    physical_id: None,
                    identity_map_revision: None,},
                "consumer_store_miss",
                None,
                Some(required_end_ts),
            )
            .unwrap();
        let scope = ControlScope {
            request_id: Some(id.clone()),
            ..ControlScope::default()
        };
        assert_eq!(service.start(&scope).unwrap(), 1);
        let running = service.dispatch_next().unwrap().unwrap();
        assert_eq!(running.request_id, id);
        service
            .checkpoint(&id, Checkpoint::default(), 100, true)
            .unwrap();
        id
    }

    #[tokio::test]
    async fn n14_d_cal0h_dq_kr_route_matrix_leaves_weekend_admission() {
        let inside = New_York
            .with_ymd_and_hms(2026, 9, 4, 20, 10, 0)
            .single()
            .unwrap()
            .with_timezone(&Utc)
            .timestamp();
        let capability = crate::weekend_period_queue::WeekendTransportCapability {
            signed_start_end_window: true,
        };

        for period in ["W", "M", "Y"] {
            let (root, _service) = service(&format!("n14-d-dq-kr-{period}"));
            std::fs::create_dir_all(&root).unwrap();
            let sends = Arc::new(std::sync::atomic::AtomicUsize::new(0));
            for venue in ["K", "N"] {
                for _ in 0..2 {
                    let observed = Arc::new(Mutex::new(None));
                    let send_count = sends.clone();
                    let observed_admission = observed.clone();
                    let rows = fetch_dq_kr_chart_at(
                        "012170",
                        period,
                        venue,
                        "20260904",
                        capability,
                        inside,
                        move |admission| async move {
                            send_count.fetch_add(1, Ordering::Relaxed);
                            *observed_admission.lock().unwrap() = admission;
                            Ok(Vec::new())
                        },
                    )
                    .await
                    .unwrap();
                    assert!(rows.is_empty());
                    assert!(observed.lock().unwrap().is_none());
                }
            }
            assert_eq!(sends.load(Ordering::Relaxed), 4);

            let queue =
                crate::weekend_period_queue::WeekendPeriodQueue::open(&root.to_string_lossy())
                    .unwrap();
            assert!(
                queue.snapshot().is_empty(),
                "read-only queries must not enter load queue"
            );

            let bucket = crate::weekend_period_queue::logical_bucket_id(period, "20260904");
            let load = crate::weekend_period_queue::admit_confirmed_period_at(
                &root.to_string_lossy(),
                "kr",
                "N",
                "012170",
                period,
                &bucket,
                "20260904",
                None,
                "Asia/Seoul:19800101:20260904",
                "equity_kr:load",
                "",
                "test",
                capability,
                inside,
            )
            .unwrap();
            assert!(load.is_none());
            assert!(queue.snapshot().is_empty());
            std::fs::remove_dir_all(root).unwrap();
        }

        let (daily_root, _service) = service("n14-d-dq-kr-daily");
        std::fs::create_dir_all(&daily_root).unwrap();
        let daily_sends = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let daily_count = daily_sends.clone();
        fetch_dq_kr_chart_at(
            "012170",
            "D",
            "K",
            "20260904",
            crate::weekend_period_queue::WeekendTransportCapability::default(),
            inside - 1,
            move |window| async move {
                assert!(window.is_none());
                daily_count.fetch_add(1, Ordering::Relaxed);
                Ok(Vec::new())
            },
        )
        .await
        .unwrap();
        assert_eq!(daily_sends.load(Ordering::Relaxed), 1);
        std::fs::remove_dir_all(daily_root).unwrap();

        let (outside_root, _service) = service("n14-d-dq-kr-outside");
        std::fs::create_dir_all(&outside_root).unwrap();
        let outside_sends = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let outside_count = outside_sends.clone();
        let rows = fetch_dq_kr_chart_at(
            "012170",
            "W",
            "K",
            "20260904",
            capability,
            inside - 1,
            move |_| async move {
                outside_count.fetch_add(1, Ordering::Relaxed);
                Ok(Vec::new())
            },
        )
        .await
        .unwrap();
        assert!(rows.is_empty());
        assert_eq!(outside_sends.load(Ordering::Relaxed), 1);
        std::fs::remove_dir_all(outside_root).unwrap();
    }

    #[test]
    fn open_is_read_only_until_mutation_and_interrupted_work_requeues_durably() {
        let fixture = crate::test_temp::TestTempDir::new("candle-ingestion-lazy-open");
        let root = fixture.join("data");
        let service = CandleIngestionService::open(&root.to_string_lossy()).unwrap();
        assert!(!root.exists());
        service.register_seed_manifest().unwrap();
        let id = service.snapshot()[0].request_id.clone();
        let scope = ControlScope {
            request_id: Some(id.clone()),
            ..ControlScope::default()
        };
        service.start(&scope).unwrap();
        service.dispatch_next().unwrap().unwrap();
        drop(service);

        let reopened = CandleIngestionService::open(&root.to_string_lossy()).unwrap();
        let recovered = reopened
            .snapshot()
            .into_iter()
            .find(|request| request.request_id == id)
            .unwrap();
        assert_eq!(recovered.state, RequestState::Queued);
        assert_eq!(recovered.attempt, 1);
        assert!(recovered.error.is_none());
        assert!(reopened.wake_pending());
        let persisted =
            std::fs::read_to_string(root.join("candle-ingestion/requests.json")).unwrap();
        assert!(persisted.contains("\"wake_pending\": true"));
    }

    async fn assert_recollection_rejected_without_transport(
        key: IngestionKey,
        expected_status: StatusCode,
        expected_error: &str,
    ) {
        use std::sync::atomic::AtomicUsize;
        // These are valid ingestion coordinates with an assigned provider;
        // only the recollection-specific input guards must reject them.
        validate_registration_key(&key).unwrap();
        assert!(provider_for(&key).is_ok());
        let sends = Arc::new(AtomicUsize::new(0));
        let seen = sends.clone();
        let app = axum::Router::new().fallback(move || {
            seen.fetch_add(1, Ordering::SeqCst);
            async { StatusCode::NO_CONTENT }
        });
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let (root, service) = service("recollection-input-guard");
        let mut engine = offline_engine(&root, service, crate::ls_rest::LsAuth::test_fixture_at(&url));
        engine.gateway_internal_url = url;
        let state = Arc::new(engine);
        let body = serde_json::from_value(json!({
            "asset": key.asset, "market": key.market, "symbol": key.symbol,
            "timeframe": key.timeframe, "required_start_date": "20260904",
            "required_end_date": "20260904", "missing_map_sha256": "a".repeat(64),
        })).unwrap();
        let response = integrity_recollection_handler(State(state.clone()), Json(body)).await;
        let requests = state.candle_ingestion.snapshot();
        let dispatch = state.candle_ingestion.dispatch_next().unwrap();
        let sent = sends.load(Ordering::SeqCst);
        server.abort();
        if root.exists() { std::fs::remove_dir_all(root).unwrap(); }

        let (status, Json(body)) = response.expect_err("recollection input must be rejected");
        assert_eq!(status, expected_status);
        assert_eq!(body["error"], expected_error);
        assert!(requests.is_empty(), "rejected input must not enter the durable queue");
        assert!(dispatch.is_none(), "rejected input must not be dispatchable");
        assert_eq!(sent, 0, "rejected input must send neither LS nor gateway transport");
    }

    #[tokio::test]
    async fn integrity_recollection_rejects_unassigned_provider_without_transport() {
        assert_recollection_rejected_without_transport(
            IngestionKey { asset: "bond_security".into(), market: "krx".into(),
                symbol: "KR103502GA34".into(), timeframe: "D".into(),
                        physical_id: None,
                        identity_map_revision: None,},
            StatusCode::BAD_REQUEST,
            "B recollection permits assigned candle providers only",
        ).await;
    }

    #[tokio::test]
    async fn integrity_recollection_rejects_us_daily_without_transport() {
        assert_recollection_rejected_without_transport(
            IngestionKey { asset: "equity_us".into(), market: "nas".into(),
                symbol: "AAPL".into(), timeframe: "D".into(),
                        physical_id: None,
                        identity_map_revision: None,},
            StatusCode::CONFLICT,
            "US equity D belongs to the F daily-prefilter pipeline",
        ).await;
    }

    #[test]
    fn integrity_recollection_dispatches_outside_former_window() {
        let (root, service) = service("integrity-window");
        crate::collection_targets::test_admit(&root, &["005930"], &[]);
        let (request_id, duplicate) = service
            .register_required(
                IngestionKey {
                    asset: "equity_kr".into(),
                    market: "krx".into(),
                    symbol: "005930".into(),
                    timeframe: "1m".into(),

                    physical_id: None,
                    identity_map_revision: None,},
                "integrity_recollection",
                Some(1_788_508_800),
                Some(1_791_100_800),
            )
            .unwrap();
        assert!(!duplicate);
        let scope = ControlScope {
            request_source: Some("integrity_recollection".into()),
            ..ControlScope::default()
        };
        assert_eq!(service.start(&scope).unwrap(), 1);

        let before_window = Seoul
            .with_ymd_and_hms(2026, 9, 5, 3, 59, 59)
            .single()
            .unwrap()
            .with_timezone(&Utc);
        assert_eq!(service.dispatch_next_at(before_window).unwrap().unwrap().request_id, request_id);
        let mut failed = service
            .snapshot_scope(&scope)
            .into_iter()
            .next()
            .expect("integrity request");
        failed.state = RequestState::Failed;
        failed.attempt = INTEGRITY_RECOLLECTION_MAX_ATTEMPTS - 1;
        failed.error = Some(error_dto(
            &failed,
            "fetch_or_write",
            "ingestion_failed",
            "retry fixture",
            true,
        ));
        assert!(integrity_recollection_retryable(&failed));
        failed.attempt = INTEGRITY_RECOLLECTION_MAX_ATTEMPTS;
        assert!(!integrity_recollection_retryable(&failed));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn asset_round_robin_dispatches_index_behind_128_equities() {
        let (root, service) = service("asset-fairness");
        crate::collection_targets::test_admit(&root, &(0..128).map(|index| format!("{index:06}")).collect::<Vec<_>>().iter().map(String::as_str).collect::<Vec<_>>(), &[]);
        for index in 0..128 {
            service
                .register(
                    IngestionKey {
                        asset: "equity_kr".into(),
                        market: "krx".into(),
                        symbol: format!("{index:06}"),
                        timeframe: "D".into(),

                        physical_id: None,
                        identity_map_revision: None,},
                    "consumer_store_miss",
                )
                .unwrap();
        }
        service
            .register(
                IngestionKey {
                    asset: "index_kr".into(),
                    market: "krx".into(),
                    symbol: "001".into(),
                    timeframe: "D".into(),

                    physical_id: None,
                    identity_map_revision: None,},
                "consumer_store_miss",
            )
            .unwrap();
        service
            .start(&ControlScope {
                all: true,
                ..ControlScope::default()
            })
            .unwrap();

        let first = service.dispatch_next().unwrap().unwrap();
        assert_eq!(first.key.asset, "equity_kr");
        service
            .checkpoint(&first.request_id, Checkpoint::default(), 100, true)
            .unwrap();
        let second = service.dispatch_next().unwrap().unwrap();
        assert_eq!(second.key.asset, "index_kr");
        assert_eq!(second.key.symbol, "001");
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn incomplete_checkpoint_restores_the_durable_pending_wake() {
        let (root, service) = service("pending-wake");
        let (request_id, _) = service
            .register(
                IngestionKey {
                    asset: "index_kr".into(),
                    market: "krx".into(),
                    symbol: "001".into(),
                    timeframe: "D".into(),

                    physical_id: None,
                    identity_map_revision: None,},
                "consumer_store_miss",
            )
            .unwrap();
        let scope = ControlScope {
            request_id: Some(request_id.clone()),
            ..ControlScope::default()
        };
        service.start(&scope).unwrap();
        assert!(service.claim_pending_wake().unwrap());
        assert!(!service.wake_pending());
        service.dispatch_next().unwrap().unwrap();
        service
            .checkpoint(&request_id, Checkpoint::default(), 50, false)
            .unwrap();
        assert!(service.wake_pending());

        drop(service);
        let reopened = CandleIngestionService::open(&root.to_string_lossy()).unwrap();
        assert!(reopened.wake_pending());
        assert_eq!(reopened.snapshot()[0].state, RequestState::Queued);
        let _ = std::fs::remove_dir_all(root);
    }

    #[tokio::test]
    async fn public_equity_registration_and_store_miss_accept_outside_targets() {
        let _worker_test = WORKER_TEST_LOCK.lock().await;
        let (root, service) = service("public-explicit");
        let state = Arc::new(offline_engine(&root, service, crate::ls_rest::LsAuth::test_fixture_at("http://127.0.0.1:1")));
        // Exercise unbounded public registration without starting a second worker.
        assert!(WORKER_RUNNING.compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst).is_ok());
        let _worker = WorkerRunningGuard(&WORKER_RUNNING);
        for (asset, market, symbol) in [("equity_kr","krx","005930"),("equity_us","us","AAPL")] {
            let body = serde_json::from_value(json!({"asset":asset,"market":market,"symbol":symbol,"timeframe":"D"})).unwrap();
            let (status, Json(registered)) = registration_handler(State(state.clone()), Json(body)).await.unwrap();
            assert_eq!(status, StatusCode::CREATED);
            assert!(state.candle_ingestion.snapshot().iter().any(|r|r.request_id==registered["request_id"].as_str().unwrap() && r.state==RequestState::Queued));
        }
        let Json(status) = status_handler(State(state.clone())).await;
        assert!(status["integrity_recollection_cohort"]["dispatch_window"].is_null());
        let miss: StoreMissBody = serde_json::from_value(json!({
            "key":{"asset":"equity_us","market":"us","symbol":"MSFT","timeframe":"D"},
        })).unwrap();
        let (status, Json(body)) = store_miss_handler(State(state.clone()),Json(miss)).await.unwrap();
        assert_eq!(status,StatusCode::ACCEPTED);
        assert_eq!(body["ingestion"]["state"],"new");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn store_miss_reports_retained_failure_without_restarting_or_dispatching() {
        let (root, service) = service("store-miss-state");
        crate::collection_targets::test_admit(&root, &["005930"], &[]);
        let state = Arc::new(offline_engine(&root, service, crate::ls_rest::LsAuth::test_fixture_at("http://127.0.0.1:1")));
        let miss = || serde_json::from_value(json!({
            "key": {"asset": "equity_kr", "market": "krx", "symbol": "005930", "timeframe": "1d"},
            "required_start_ts": 1769904000i64, "required_end_ts": 1792713600i64,
        })).unwrap();
        let (_, Json(first)) = store_miss_handler(State(state.clone()), Json(miss())).await.unwrap();
        assert_eq!(first["ingestion"]["state"], "new");
        let id = first["ingestion"]["request_id"].as_str().unwrap().to_string();
        assert!(!state.candle_ingestion.wake_pending());
        assert_eq!(first["request"]["idempotency_key"], "equity_kr:krx:005930:D");
        state.candle_ingestion.start(&ControlScope { request_id: Some(id.clone()), ..ControlScope::default() }).unwrap();
        state.candle_ingestion.dispatch_next().unwrap().unwrap();
        state.candle_ingestion.fail(&id, "fetch_or_write", "ingestion_failed",
            "basis_mismatch: scale mismatch — 한투 재적재(U10) 필요", false).unwrap();
        // A retained LS failure precedes the current KIS request for the same key.
        // Registration and status lookup must both select the current provider.
        {
            let mut ledger = state.candle_ingestion.ledger.lock().unwrap();
            let mut legacy = ledger.requests.iter().find(|r| r.request_id == id).unwrap().clone();
            legacy.request_id = "retained-ls-failure".into();
            legacy.source = "ls:t8451,t8452".into();
            ledger.requests.insert(0, legacy);
        }
        let before = state.candle_ingestion.snapshot();
        let (_, Json(again)) = store_miss_handler(State(state.clone()), Json(miss())).await.unwrap();
        assert_eq!(again["ingestion"]["request_id"], id);
        assert_eq!(again["ingestion"]["state"], "failed");
        assert_eq!(again["ingestion"]["error_class"], "basis_mismatch");
        assert_eq!(again["ingestion"]["resumable"], false);
        assert!(again["ingestion"].get("message").is_none());
        assert_eq!(state.candle_ingestion.snapshot(), before);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn manifest_registers_all_seed_assets_without_starting() {
        let (root, service) = service("manifest");
        assert!(service.register_seed_manifest().unwrap() > 0);
        assert_eq!(service.register_seed_manifest().unwrap(), 0);
        let snapshot = service.snapshot();
        assert!(snapshot
            .iter()
            .all(|request| request.state == RequestState::New));
        assert_eq!(
            snapshot
                .iter()
                .map(|request| request.key.asset.as_str())
                .collect::<BTreeSet<_>>(),
            BTreeSet::from([
                "index_kr",
                "index_us",
                "derivative_kr",
                "derivative_overseas",
                "bond_security",
            ])
        );
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn one_shot_seed_scope_is_exact_and_fail_closed() {
        assert_eq!(
            seed_scope(Some(" bond_security ".into()), None)
                .unwrap()
                .asset
                .as_deref(),
            Some("bond_security")
        );
        assert!(seed_scope(Some("unknown".into()), None).is_err());
        assert!(seed_scope(None, Some("../KR_BOND_3Y".into())).is_err());
        assert!(seed_scope(None, None).unwrap().all);
    }

    #[test]
    fn consumer_store_miss_is_durable_but_never_dispatches_itself() {
        let (root, service) = service("consumer-miss");
        crate::collection_targets::test_admit(&root, &[], &["BRK.B"]);
        let request = crate::historical_reader::submit_store_miss(
            crate::historical_reader::HistoricalKey {
                asset: crate::historical_reader::AssetClass::EquityUs,
                market: "us".into(),
                symbol: "BRK.B".into(),
                timeframe: "1d".into(),
                physical_id: None,
                identity_map_revision: None,
            },
            Some(100),
            Some(200),
            &service,
        )
        .unwrap();
        assert_eq!(request.idempotency_key, "equity_us:us:BRK.B:D");
        let stored = service.snapshot();
        assert_eq!(stored.len(), 1);
        assert_eq!(stored[0].request_source, "consumer_store_miss");
        assert_eq!(stored[0].state, RequestState::New);
        assert_eq!(stored[0].required_start_ts, Some(100));
        assert_eq!(stored[0].required_end_ts, Some(200));
        crate::historical_reader::submit_store_miss(
            crate::historical_reader::HistoricalKey {
                asset: crate::historical_reader::AssetClass::EquityUs,
                market: "us".into(),
                symbol: "BRK.B".into(),
                timeframe: "D".into(),
                physical_id: None,
                identity_map_revision: None,
            },
            Some(50),
            Some(250),
            &service,
        )
        .unwrap();
        let widened = service.snapshot();
        assert_eq!(widened.len(), 1);
        assert_eq!(widened[0].required_start_ts, Some(50));
        assert_eq!(widened[0].required_end_ts, Some(250));
        assert!(service.dispatch_next().unwrap().is_none());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn control_scope_promotes_only_consumer_store_miss_provenance() {
        let (root, service) = service("consumer-scope");
        crate::collection_targets::test_admit(&root, &[], &["AAPL"]);
        let key = IngestionKey {
            asset: "equity_us".into(),
            market: "us".into(),
            symbol: "AAPL".into(),
            timeframe: "D".into(),

            physical_id: None,
            identity_map_revision: None,};
        service
            .register(key.clone(), "consumer_store_miss")
            .unwrap();
        service.register(key, "user_registration").unwrap();
        let scope = ControlScope {
            request_source: Some("consumer_store_miss".into()),
            ..ControlScope::default()
        };
        assert_eq!(service.start(&scope).unwrap(), 1);
        let snapshot = service.snapshot();
        assert_eq!(
            snapshot
                .iter()
                .find(|request| request.request_source == "consumer_store_miss")
                .unwrap()
                .state,
            RequestState::Queued
        );
        assert_eq!(
            snapshot
                .iter()
                .find(|request| request.request_source == "user_registration")
                .unwrap()
                .state,
            RequestState::New
        );
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn completed_request_with_expanded_uncovered_range_legally_requeues() {
        let (root, service) = service("expanded-complete");
        crate::collection_targets::test_admit(&root, &["005930"], &[]);
        let key = IngestionKey {
            asset: "equity_kr".into(),
            market: "krx".into(),
            symbol: "005930".into(),
            timeframe: "D".into(),

            physical_id: None,
            identity_map_revision: None,};
        let (id, _) = service
            .register_required(key.clone(), "consumer_store_miss", Some(200), Some(300))
            .unwrap();
        let scope = ControlScope {
            request_id: Some(id.clone()),
            ..ControlScope::default()
        };
        service.start(&scope).unwrap();
        service.dispatch_next().unwrap().unwrap();
        service
            .checkpoint(&id, Checkpoint::default(), 100, true)
            .unwrap();
        service
            .register_required(key, "consumer_store_miss", Some(100), Some(400))
            .unwrap();
        let request = service
            .snapshot()
            .into_iter()
            .find(|request| request.request_id == id)
            .unwrap();
        assert_eq!(request.state, RequestState::New);
        assert_eq!(request.required_start_ts, Some(100));
        assert_eq!(request.required_end_ts, Some(400));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn expanded_index_refresh_discards_the_old_terminal_cursor() {
        let (root, service) = service("expanded-index-latest-page");
        let key = IngestionKey {
            asset: "index_us".into(),
            market: "us".into(),
            symbol: "SPX".into(),
            timeframe: "D".into(),

            physical_id: None,
            identity_map_revision: None,};
        let (id, _) = service
            .register_required(key.clone(), "consumer_store_miss", Some(200), Some(300))
            .unwrap();
        let scope = ControlScope {
            request_id: Some(id.clone()),
            ..ControlScope::default()
        };
        service.start(&scope).unwrap();
        service.dispatch_next().unwrap().unwrap();
        service
            .checkpoint(
                &id,
                Checkpoint {
                    cursor: "old-terminal-cursor".into(),
                    ..Checkpoint::default()
                },
                100,
                true,
            )
            .unwrap();

        service
            .register_required(key, "consumer_store_miss", Some(200), Some(400))
            .unwrap();
        let request = service
            .snapshot()
            .into_iter()
            .find(|request| request.request_id == id)
            .unwrap();
        assert_eq!(request.state, RequestState::New);
        assert!(request.checkpoint.cursor.is_empty());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn provider_local_promotion_clocks_are_timezone_exact() {
        use chrono::TimeZone as _;

        let seoul = PROMOTION_SCHEDULES
            .iter()
            .copied()
            .find(|schedule| schedule.asset == "equity_kr")
            .unwrap();
        // 국장 종목: 20:09 KST(11:09 UTC) 전, 20:10 KST 부터 승격 — 16:10·16:11 은 아직 아니다.
        for (h, m) in [(7, 9), (7, 10), (7, 11), (11, 9)] {
            let early = chrono::Utc.with_ymd_and_hms(2026, 9, 2, h, m, 0).unwrap();
            assert_eq!(
                promotion_local_stamp(seoul, early),
                ("20260902".into(), false)
            );
        }
        let due = chrono::Utc.with_ymd_and_hms(2026, 9, 2, 11, 10, 0).unwrap();
        assert_eq!(promotion_local_stamp(seoul, due), ("20260902".into(), true));

        let new_york = PROMOTION_SCHEDULES
            .iter()
            .copied()
            .find(|schedule| schedule.asset == "equity_us")
            .unwrap();
        // 2026-09-02 EDT 16:15 == 20:15 UTC.
        let due = chrono::Utc.with_ymd_and_hms(2026, 9, 2, 20, 15, 0).unwrap();
        assert_eq!(
            promotion_local_stamp(new_york, due),
            ("20260902".into(), true)
        );
        let evidence_before = chrono::Utc.with_ymd_and_hms(2026, 9, 2, 7, 11, 0).unwrap();
        let evidence_due = chrono::Utc.with_ymd_and_hms(2026, 9, 2, 7, 12, 0).unwrap();
        assert!(!calendar_evidence_due(evidence_before, (16, 12)));
        assert!(calendar_evidence_due(evidence_due, (16, 12)));
        assert_eq!(calendar_evidence_clock("16:20"), (16, 12));
        assert_eq!(calendar_evidence_clock("16:19"), (16, 19));
        let index_kr = PROMOTION_SCHEDULES
            .iter()
            .copied()
            .find(|schedule| schedule.asset == "index_kr")
            .unwrap();
        assert!(!promotion_local_stamp(index_kr, evidence_due).1);
    }

    #[test]
    fn w_idxus_requested_et_date_advances_only_daily_periods() {
        let (root, service) = service("w-idxus-trading-day");
        write_us_calendar(&root, &[("20260908", "confirmed_open")]);
        let previous = Utc
            .with_ymd_and_hms(2026, 9, 4, 0, 0, 0)
            .unwrap()
            .timestamp();
        let current = Utc
            .with_ymd_and_hms(2026, 9, 8, 0, 0, 0)
            .unwrap()
            .timestamp();
        for timeframe in ["D", "W", "M", "15m"] {
            complete_consumer_series(&service, "index_us", "us", "SPI@SPX", timeframe, previous);
        }
        let now = New_York
            .with_ymd_and_hms(2026, 9, 8, 16, 25, 0)
            .single()
            .unwrap()
            .with_timezone(&Utc);

        assert_eq!(
            service.advance_index_us_periods_for_schedule(now).unwrap(),
            3
        );
        let advanced = service
            .snapshot()
            .into_iter()
            .filter(|request| request.restarted_from.is_some())
            .collect::<Vec<_>>();
        assert_eq!(advanced.len(), 3);
        assert!(advanced.iter().all(|request| {
            request.key.asset == "index_us"
                && matches!(request.key.timeframe.as_str(), "D" | "W" | "M")
                && request.required_end_ts == Some(current)
                && request.state == RequestState::Queued
        }));
        assert!(!advanced
            .iter()
            .any(|request| request.key.timeframe == "15m"));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn requested_index_us_date_ignores_unverified_evidence_and_proof_changes() {
        let (root, service) = service("requested-index-us-date");
        write_us_calendar(&root, &[("20260925", "unverified")]);
        let previous = Utc.with_ymd_and_hms(2026,9,23,0,0,0).unwrap().timestamp();
        for symbol in ["SPI@SPX", "DJI@DJI"] {
            complete_consumer_series(&service, "index_us", "us", symbol, "D", previous);
        }
        let now = cal0e_et(25,16,25);
        assert_eq!(service.advance_index_us_periods_for_schedule(now).unwrap(), 2);
        let current = Utc.with_ymd_and_hms(2026,9,25,0,0,0).unwrap().timestamp();
        let ends = cal0e_index_us_ends(&service);
        for symbol in ["SPI@SPX", "DJI@DJI"] {
            assert!(ends.contains(&(symbol.into(),Some(current),RequestState::Queued)));
        }
        write_us_calendar(&root, &[("20260925", "confirmed_open")]);
        assert_eq!(service.advance_index_us_periods_for_schedule(now).unwrap(), 0,
            "a diagnostic proof change is not a new requested date");
        assert_eq!(cal0e_index_us_ends(&service), ends);
        std::fs::remove_dir_all(root).unwrap();
    }

    fn cal0e_write(path: &Path, body: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, body).unwrap();
    }

    fn cal0e_daily_line(date: &str) -> String {
        let ts = NaiveDate::parse_from_str(date, "%Y%m%d")
            .unwrap()
            .and_hms_opt(0, 0, 0)
            .unwrap()
            .and_utc()
            .timestamp();
        format!("{ts},10,11,9,10,100\n")
    }

    /// Calendar seeds as production has them: KR index D files present and
    /// SPX/DJI D stopped at 2026-09-23.
    fn cal0e_seed_index_csvs(root: &Path) {
        for symbol in ["001", "101", "301"] {
            cal0e_write(
                &root.join(format!("candle-store/index/krx/D/{symbol}.csv")),
                &cal0e_daily_line("20260922"),
            );
        }
        for symbol in ["SPI@SPX", "DJI@DJI"] {
            cal0e_write(
                &root.join(format!("candle-store/index/us/D/{symbol}.csv")),
                &(cal0e_daily_line("20260922") + &cal0e_daily_line("20260923")),
            );
        }
    }

    /// A US provider-cache pointer in the shape the gateway writes.
    fn cal0e_provider_pointer(root: &Path, provider: &str, date: &str, kind: &str, round: &str) {
        let (name, completed, positive, error_class) = match kind {
            "positive" => ("positive", true, 1, ""),
            "zero" => ("zero", true, 0, ""),
            _ => ("5xx", false, 0, "provider_or_transport"),
        };
        let mut record = json!({
            "schema_version": 2, "provider": provider.trim_end_matches("-us"),
            "market": "us", "venue": "regular", "date": date,
            "schema_ok": completed, "completed": completed,
            "end_proof": if completed { "tr_cont_n" } else { "" },
            "exact_positive_rows": positive, "rows_total": positive,
            "error_class": error_class,
            "request_hash": format!("{provider}-{date}-{name}-{round}-q"),
            "response_hash": format!("{provider}-{date}-{name}-{round}-r"),
        });
        if provider == "kis-us" && completed {
            // The calendar reader replays the gateway's exact request/raw;
            // synthetic counters and non-hash placeholders cannot prove a day.
            let request = BTreeMap::from([
                ("FID_INPUT_DATE_1", date), ("FID_INPUT_DATE_2", date),
            ]);
            let payload = json!({"rt_cd":"0","output1":{},"output2":
                if positive > 0 { vec![json!({"stck_bsop_date":date,"ovrs_nmix_prpr":"1"})] }
                else { Vec::<Value>::new() }});
            let raw = serde_json::to_vec(&payload).unwrap();
            let hash = crate::candle_csv::sha(&raw);
            let reference = format!("shared/market-calendar/provider-raw/{hash}.json");
            cal0e_write(&root.join(&reference), std::str::from_utf8(&raw).unwrap());
            record["request_hash"] = json!(crate::candle_csv::sha(&serde_json::to_vec(&request).unwrap()));
            record["request"] = json!(request);
            record["response_hash"] = json!(hash);
            record["raw_response_ref"] = json!(reference);
            record["endpoint"] = json!("/uapi/overseas-price/v1/quotations/inquire-daily-chartprice");
            record["tr"] = json!("FHKST03030100");
            record["tr_cont"] = json!("N");
            record["http_status"] = json!(200);
            record["end_proof"] = json!("exact_date_single_page");
        }
        if !round.is_empty() {
            record["requery_round"] = json!(round);
        }
        cal0e_write(
            &root.join(format!(
                "shared/market-calendar/provider-cache/{provider}/{date}.json"
            )),
            &serde_json::to_string_pretty(&record).unwrap(),
        );
    }

    fn cal0e_et(day: u32, hour: u32, minute: u32) -> chrono::DateTime<Utc> {
        New_York
            .with_ymd_and_hms(2026, 9, day, hour, minute, 0)
            .single()
            .unwrap()
            .with_timezone(&Utc)
    }

    fn cal0e_index_us_ends(
        service: &CandleIngestionService,
    ) -> Vec<(String, Option<i64>, RequestState)> {
        let mut out = service
            .snapshot()
            .into_iter()
            .filter(|request| request.key.asset == "index_us")
            .map(|request| (request.key.symbol, request.required_end_ts, request.state))
            .collect::<Vec<_>>();
        out.sort_by(|left, right| left.0.cmp(&right.0).then(left.1.cmp(&right.1)));
        out
    }

    #[test]
    fn cal0e_midnight_requests_keep_et_date_independent_of_late_evidence() {
        // Input chain as in production: gateway pointers -> core reconcile ->
        // canonical ledger -> promoter catch-up step. No ledger hand-editing.
        let (root, service) = service("cal0e-idxus-midnight");
        let _ledger_owner = crate::series_ledger_store::test_owner(&root);
        cal0e_seed_index_csvs(&root);
        let at_0923 = Utc
            .with_ymd_and_hms(2026, 9, 23, 0, 0, 0)
            .unwrap()
            .timestamp();
        let at_0926 = Utc
            .with_ymd_and_hms(2026, 9, 26, 0, 0, 0)
            .unwrap()
            .timestamp();
        for symbol in ["SPI@SPX", "DJI@DJI"] {
            complete_consumer_series(&service, "index_us", "us", symbol, "D", at_0923);
        }
        for date in ["20260924", "20260925"] {
            cal0e_provider_pointer(&root, "kis-us", date, "zero", "");
            cal0e_provider_pointer(&root, "ls-us", date, "5xx", "");
        }
        let root_str = root.to_string_lossy().to_string();

        // Calendar diagnostics remain unverified, but do not block the request.
        crate::data_integrity_ledger::reconcile_market_calendar(&root_str, cal0e_et(25, 23, 30))
            .unwrap();
        assert_eq!(
            service
                .advance_index_us_periods_for_schedule(cal0e_et(25, 23, 31))
                .unwrap(),
            2
        );
        // ET midnight selects the new requested date without calendar evidence.
        assert_eq!(
            service
                .advance_index_us_periods_for_schedule(cal0e_et(26, 0, 5))
                .unwrap(),
            2
        );

        // 9/26 00:13 ET: the gateway re-query round finds the 9/25 positive row.
        cal0e_provider_pointer(
            &root,
            "kis-us",
            "20260925",
            "positive",
            "2026-09-26T04:13:00Z",
        );
        cal0e_provider_pointer(&root, "ls-us", "20260925", "5xx", "2026-09-26T04:13:00Z");
        let ledger =
            crate::data_integrity_ledger::reconcile_market_calendar(&root_str, cal0e_et(26, 0, 20))
                .unwrap();
        let state = |date: &str| {
            ledger
                .entries
                .iter()
                .find(|entry| entry.market == "us" && entry.date == date)
                .map(|entry| entry.state)
        };
        assert_eq!(
            state("20260925"),
            Some(crate::data_integrity_ledger::CalendarState::ConfirmedOpen)
        );
        assert_eq!(
            state("20260924"),
            Some(crate::data_integrity_ledger::CalendarState::Unverified)
        );
        assert_eq!(
            service
                .advance_index_us_periods_for_schedule(cal0e_et(26, 0, 21))
                .unwrap(),
            0
        );
        let ends = cal0e_index_us_ends(&service);
        for symbol in ["DJI@DJI", "SPI@SPX"] {
            assert!(
                ends.contains(&(symbol.to_string(), Some(at_0926), RequestState::Queued)),
                "{symbol} did not retain requested 2026-09-26: {ends:?}"
            );
        }
        // Same requested ET date: no duplicate generation.
        assert_eq!(
            service
                .advance_index_us_periods_for_schedule(cal0e_et(26, 0, 22))
                .unwrap(),
            0
        );
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn cal0e_weekend_requests_do_not_select_past_confirmed_dates() {
        let (root, service) = service("cal0e-idxus-weekend");
        let _ledger_owner = crate::series_ledger_store::test_owner(&root);
        cal0e_seed_index_csvs(&root);
        let at_0923 = Utc
            .with_ymd_and_hms(2026, 9, 23, 0, 0, 0)
            .unwrap()
            .timestamp();
        let at_0926 = Utc
            .with_ymd_and_hms(2026, 9, 26, 0, 0, 0)
            .unwrap()
            .timestamp();
        for symbol in ["SPI@SPX", "DJI@DJI"] {
            complete_consumer_series(&service, "index_us", "us", symbol, "D", at_0923);
        }
        let root_str = root.to_string_lossy().to_string();
        // Saturday 9/26 10:00 ET: re-query rounds confirm both 9/24 and 9/25.
        for date in ["20260924", "20260925"] {
            cal0e_provider_pointer(&root, "kis-us", date, "positive", "2026-09-26T14:00:00Z");
            cal0e_provider_pointer(&root, "ls-us", date, "5xx", "2026-09-26T14:00:00Z");
        }
        crate::data_integrity_ledger::reconcile_market_calendar(&root_str, cal0e_et(26, 10, 5))
            .unwrap();
        // Saturday keeps the requested 9/26 label instead of rolling back to Friday.
        let before_schedule = cal0e_index_us_ends(&service);
        assert_eq!(
            service
                .advance_index_us_periods_for_schedule(cal0e_et(26, 16, 25))
                .unwrap(),
            2
        );
        assert_ne!(cal0e_index_us_ends(&service), before_schedule);
        assert_eq!(
            service
                .advance_index_us_periods_for_schedule(cal0e_et(26, 10, 6))
                .unwrap(),
            0
        );
        let ends = cal0e_index_us_ends(&service);
        for symbol in ["DJI@DJI", "SPI@SPX"] {
            assert!(
                ends.contains(&(symbol.to_string(), Some(at_0926), RequestState::Queued)),
                "{symbol} did not retain requested 2026-09-26: {ends:?}"
            );
        }
        // Sunday is a new requested ET date; no opening/closing state is inferred.
        assert_eq!(
            service
                .advance_index_us_periods_for_schedule(cal0e_et(27, 9, 0))
                .unwrap(),
            2
        );
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn w_idxus_weekend_and_holiday_keep_requested_et_dates() {
        let (root, service) = service("w-idxus-closed-days");
        write_us_calendar(
            &root,
            &[
                ("20260905", "confirmed_closed"),
                ("20260907", "confirmed_closed"),
            ],
        );
        let previous = Utc
            .with_ymd_and_hms(2026, 9, 4, 0, 0, 0)
            .unwrap()
            .timestamp();
        complete_consumer_series(&service, "index_us", "us", "SPI@SPX", "D", previous);
        for now in [
            New_York
                .with_ymd_and_hms(2026, 9, 5, 16, 25, 0)
                .single()
                .unwrap()
                .with_timezone(&Utc),
            New_York
                .with_ymd_and_hms(2026, 9, 7, 16, 25, 0)
                .single()
                .unwrap()
                .with_timezone(&Utc),
        ] {
            assert_eq!(
                service.advance_index_us_periods_for_schedule(now).unwrap(),
                1
            );
        }
        let snapshot = service.snapshot();
        assert_eq!(snapshot.len(), 3);
        assert_eq!(snapshot[0].state, RequestState::Completed);
        assert_eq!(snapshot.iter().filter(|r| r.restarted_from.is_some()).count(), 2);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn w_idxus_existing_index_kr_date_advance_is_unchanged() {
        let (root, service) = service("w-idxus-kr-unchanged");
        write_us_calendar(&root, &[("20260908", "confirmed_open")]);
        let previous = Utc
            .with_ymd_and_hms(2026, 9, 4, 0, 0, 0)
            .unwrap()
            .timestamp();
        let current = Utc
            .with_ymd_and_hms(2026, 9, 8, 0, 0, 0)
            .unwrap()
            .timestamp();
        complete_consumer_series(&service, "index_kr", "krx", "001", "D", previous);
        complete_consumer_series(&service, "index_us", "us", "SPI@SPX", "D", previous);
        let now = New_York
            .with_ymd_and_hms(2026, 9, 8, 16, 25, 0)
            .single()
            .unwrap()
            .with_timezone(&Utc);
        assert_eq!(
            service.advance_index_us_periods_for_schedule(now).unwrap(),
            1
        );
        let kr_scope = ControlScope {
            asset: Some("index_kr".into()),
            request_source: Some("consumer_store_miss".into()),
            ..ControlScope::default()
        };
        assert_eq!(service.snapshot_scope(&kr_scope).len(), 1);
        assert_eq!(
            service
                .advance_index_periods_to_requested_date(
                    &kr_scope,
                    current,
                    "20260908",
                    "w-idxus-kr-proof-20260908",
                )
                .unwrap(),
            1
        );
        let kr = service.snapshot_scope(&kr_scope);
        assert_eq!(kr.len(), 2);
        assert!(kr.iter().any(|request| {
            request.restarted_from.is_some()
                && request.required_end_ts == Some(current)
                && request.state == RequestState::Queued
        }));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn w_idxus_failed_coordinate_does_not_block_remaining_series() {
        let (root, service) = service("w-idxus-fail-isolate");
        write_us_calendar(&root, &[("20260908", "confirmed_open")]);
        let previous = Utc
            .with_ymd_and_hms(2026, 9, 4, 0, 0, 0)
            .unwrap()
            .timestamp();
        let failed_id =
            complete_consumer_series(&service, "index_us", "us", "SPI@SPX", "D", previous);
        let healthy_id =
            complete_consumer_series(&service, "index_us", "us", "NAS@IXIC", "D", previous);
        service
            .fail(
                &failed_id,
                "provider_fetch",
                "fixture_failure",
                "one coordinate failed",
                false,
            )
            .unwrap();
        let now = New_York
            .with_ymd_and_hms(2026, 9, 8, 16, 25, 0)
            .single()
            .unwrap()
            .with_timezone(&Utc);

        assert_eq!(
            service.advance_index_us_periods_for_schedule(now).unwrap(),
            1
        );
        let snapshot = service.snapshot();
        assert_eq!(
            snapshot
                .iter()
                .find(|request| request.request_id == failed_id)
                .unwrap()
                .state,
            RequestState::Failed
        );
        assert!(!snapshot
            .iter()
            .any(|request| request.restarted_from.as_deref() == Some(&failed_id)));
        assert!(snapshot
            .iter()
            .any(|request| request.restarted_from.as_deref() == Some(&healthy_id)));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn requested_us_date_with_corrupt_calendar_keeps_diagnostic_error_separate() {
        let (root, service) = service("requested-us-corrupt-calendar");
        let previous = Utc.with_ymd_and_hms(2026,9,4,0,0,0).unwrap().timestamp();
        complete_consumer_series(&service,"index_us","us","SPI@SPX","D",previous);
        let path = root.join("shared/market-calendar/market-ledger.json");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, b"{broken").unwrap();
        let now = New_York.with_ymd_and_hms(2026,9,8,16,25,0).unwrap().with_timezone(&Utc);
        assert_eq!(service.advance_index_us_periods_for_schedule(now).unwrap(), 1);
        assert!(crate::data_integrity_ledger::load_market_calendar(root.to_str().unwrap()).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"{broken");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn index_period_finalization_requeues_only_current_completed_consumer_series() {
        use chrono::TimeZone as _;

        let (root, service) = service("index-period-finalization");
        let current = chrono::Utc
            .with_ymd_and_hms(2026, 9, 3, 0, 0, 0)
            .unwrap()
            .timestamp();
        let previous = chrono::Utc
            .with_ymd_and_hms(2026, 9, 2, 0, 0, 0)
            .unwrap()
            .timestamp();
        let complete = |timeframe: &str, required_end: i64| {
            let (id, _) = service
                .register_required(
                    IngestionKey {
                        asset: "index_kr".into(),
                        market: "krx".into(),
                        symbol: "001".into(),
                        timeframe: timeframe.into(),

                        physical_id: None,
                        identity_map_revision: None,},
                    "consumer_store_miss",
                    None,
                    Some(required_end),
                )
                .unwrap();
            let scope = ControlScope {
                request_id: Some(id.clone()),
                ..ControlScope::default()
            };
            service.start(&scope).unwrap();
            let running = service.dispatch_next().unwrap().unwrap();
            assert_eq!(running.request_id, id);
            service
                .checkpoint(
                    &id,
                    Checkpoint {
                        cursor: "old-terminal-cursor".into(),
                        ..Checkpoint::default()
                    },
                    100,
                    true,
                )
                .unwrap();
            id
        };
        let current_daily = complete("D", current);
        let current_minute = complete("5m", current);
        let previous_weekly = complete("W", previous);
        let scope = ControlScope {
            asset: Some("index_kr".into()),
            request_source: Some("consumer_store_miss".into()),
            ..ControlScope::default()
        };

        assert_eq!(
            service
                .requeue_index_periods_for_finalization(&scope, current)
                .unwrap(),
            1
        );
        let snapshot = service.snapshot();
        let by_id = |id: &str| {
            snapshot
                .iter()
                .find(|request| request.request_id == id)
                .unwrap()
        };
        assert_eq!(by_id(&current_daily).state, RequestState::Queued);
        assert_eq!(
            by_id(&current_daily).checkpoint.cursor,
            INDEX_PERIOD_FINALIZATION_CURSOR
        );
        assert_eq!(by_id(&current_minute).state, RequestState::Completed);
        assert_eq!(by_id(&previous_weekly).state, RequestState::Completed);
        let finalizing = service.dispatch_next().unwrap().unwrap();
        assert_eq!(finalizing.request_id, current_daily);
        service
            .checkpoint(
                &current_daily,
                Checkpoint {
                    cursor: INDEX_PERIOD_FINALIZATION_DONE.into(),
                    ..Checkpoint::default()
                },
                100,
                true,
            )
            .unwrap();
        assert_eq!(
            service
                .requeue_index_periods_for_finalization(&scope, current)
                .unwrap(),
            0
        );
        let old_scope = ControlScope {
            request_id: Some(current_daily.clone()),
            ..ControlScope::default()
        };
        let clones = service
            .restart(&old_scope, RestartMode::FromScratch)
            .unwrap();
        assert_eq!(clones.len(), 1);
        let newer = service.dispatch_next().unwrap().unwrap();
        assert_eq!(newer.request_id, clones[0]);
        service
            .checkpoint(&newer.request_id, Checkpoint::default(), 100, true)
            .unwrap();
        assert_eq!(service.requeue_index_periods_for_finalization(&old_scope, current).unwrap(), 0,
            "late completion hook must not requeue an older generation when a newer generation owns the series");
        assert_eq!(service.requeue_index_periods_for_finalization(&scope, current).unwrap(), 0,
            "a completed same-day generation cannot repeat an already successful t1511 finalization");
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn index_period_finalization_uses_a_versioned_promotion_marker() {
        let index = PROMOTION_SCHEDULES
            .iter()
            .copied()
            .find(|schedule| schedule.asset == "index_kr")
            .unwrap();
        let equity = PROMOTION_SCHEDULES
            .iter()
            .copied()
            .find(|schedule| schedule.asset == "equity_kr")
            .unwrap();

        assert_eq!(
            promotion_marker_key(index),
            INDEX_PERIOD_FINALIZATION_MARKER
        );
        assert_eq!(promotion_marker_key(equity), "equity_kr");
        assert_eq!(
            index_period_finalization_provider_cursor(INDEX_PERIOD_FINALIZATION_CURSOR),
            Some("")
        );
        let continued = index_period_finalization_cursor("20260831|Y");
        assert_eq!(
            index_period_finalization_provider_cursor(&continued),
            Some("20260831|Y")
        );
        assert_eq!(
            index_period_finalization_provider_cursor("20260831|Y"),
            None
        );
    }

    #[test]
    fn n13_u9_index_date_advance_clones_current_series_and_marker_atomically() {
        use chrono::TimeZone as _;

        let (root, service) = service("index-date-advance");
        let previous = chrono::Utc
            .with_ymd_and_hms(2026, 9, 2, 0, 0, 0)
            .unwrap()
            .timestamp();
        let current = chrono::Utc
            .with_ymd_and_hms(2026, 9, 3, 0, 0, 0)
            .unwrap()
            .timestamp();
        let (old_id, _) = service
            .register_required(
                IngestionKey {
                    asset: "index_kr".into(),
                    market: "krx".into(),
                    symbol: "001".into(),
                    timeframe: "D".into(),

                    physical_id: None,
                    identity_map_revision: None,},
                "consumer_store_miss",
                None,
                Some(previous),
            )
            .unwrap();
        let old_scope = ControlScope {
            request_id: Some(old_id.clone()),
            ..ControlScope::default()
        };
        service.start(&old_scope).unwrap();
        let running = service.dispatch_next().unwrap().unwrap();
        service
            .checkpoint(&running.request_id, Checkpoint::default(), 100, true)
            .unwrap();
        let scope = ControlScope {
            asset: Some("index_kr".into()),
            request_source: Some("consumer_store_miss".into()),
            ..ControlScope::default()
        };
        assert_eq!(
            service
                .advance_index_periods_to_requested_date(
                    &scope,
                    current,
                    "20260903",
                    "calendar-proof-20260903",
                )
                .unwrap(),
            1
        );
        assert_eq!(
            service
                .advance_index_periods_to_requested_date(
                    &scope,
                    current,
                    "20260903",
                    "calendar-proof-20260903",
                )
                .unwrap(),
            0,
            "same confirmed proof must not generate another request"
        );
        let snapshot = service.snapshot_scope(&scope);
        let old = snapshot
            .iter()
            .find(|request| request.request_id == old_id)
            .unwrap();
        let advanced = snapshot
            .iter()
            .find(|request| request.restarted_from.as_deref() == Some(&old_id))
            .unwrap();
        assert_eq!(old.state, RequestState::Completed);
        assert_eq!(old.required_end_ts, Some(previous));
        assert_eq!(advanced.state, RequestState::Queued);
        assert_eq!(advanced.required_end_ts, Some(current));
        assert!(advanced.checkpoint.cursor.is_empty());
        assert!(service.wake_pending());

        let reopened = CandleIngestionService::open(root.to_string_lossy().as_ref()).unwrap();
        let ledger = reopened.ledger.lock().unwrap();
        assert_eq!(ledger.schema_version, 3);
        assert!(ledger
            .index_date_advance_markers
            .values()
            .any(|value| value == "20260903:calendar-proof-20260903"));
        drop(ledger);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn n13_u9_durable_promotion_marker_survives_sidecar_loss() {
        let (root, service) = service("promotion-marker-recovery");
        service
            .mark_promotion_complete(INDEX_PERIOD_FINALIZATION_MARKER, "20260903")
            .unwrap();
        let reopened = CandleIngestionService::open(root.to_string_lossy().as_ref()).unwrap();
        assert_eq!(
            reopened
                .promotion_markers()
                .get(INDEX_PERIOD_FINALIZATION_MARKER)
                .map(String::as_str),
            Some("20260903")
        );
        let _ = std::fs::remove_dir_all(root);
    }

    #[tokio::test]
    async fn n13_u9_index_final_candle_uses_official_t1511_ohlcv_and_rejects_cross_series() {
        // U16 retires quote-to-candle finalization. The legacy request is held
        // before any transport and cannot overwrite an existing series.
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let (root, service) = service("u16-retired-quote");
        let state = offline_engine(
            &root,
            service,
            crate::ls_rest::LsAuth::test_fixture_at(&format!(
                "http://{}",
                listener.local_addr().unwrap()
            )),
        );
        let (id, _) = state
            .candle_ingestion
            .register(
                IngestionKey {
                    asset: "index_kr".into(),
                    market: "krx".into(),
                    symbol: "001".into(),
                    timeframe: "D".into(),

                    physical_id: None,
                    identity_map_revision: None,},
                "consumer_store_miss",
            )
            .unwrap();
        let mut request = state
            .candle_ingestion
            .snapshot()
            .into_iter()
            .find(|r| r.request_id == id)
            .unwrap();
        request.source = "ls:t8429,t8409".into();
        assert!(ingest_one(&state, &request)
            .await
            .unwrap_err()
            .to_string()
            .contains("U16 legacy"));
        assert!(
            tokio::time::timeout(Duration::from_millis(20), listener.accept())
                .await
                .is_err(),
            "LS calls must be zero"
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn queue_summary_always_contains_all_seven_control_states() {
        let counts = all_state_counts();
        assert_eq!(counts.len(), 7);
        for state in [
            "new",
            "queued",
            "running",
            "pausing",
            "paused",
            "completed",
            "failed",
        ] {
            assert_eq!(counts.get(state), Some(&0));
        }
    }

    #[test]
    fn control_transition_table_and_pause_checkpoint_are_exact() {
        let (root, service) = service("transitions");
        service.register_seed_manifest().unwrap();
        let id = service.snapshot()[0].request_id.clone();
        let scope = ControlScope {
            request_id: Some(id.clone()),
            ..ControlScope::default()
        };
        assert_eq!(service.start(&scope).unwrap(), 1); // new -> queued
        let running = service.dispatch_next().unwrap().unwrap(); // queued -> running
        assert_eq!(running.request_id, id);
        assert_eq!(service.pause(&scope).unwrap(), 1); // running -> pausing
        assert_eq!(
            service
                .checkpoint(&id, Checkpoint::default(), 25, false)
                .unwrap(),
            RequestState::Paused // response+checkpoint -> paused
        );
        assert_eq!(service.resume(&scope).unwrap(), 1); // paused -> queued
        let _ = service.dispatch_next().unwrap().unwrap();
        assert_eq!(
            service
                .checkpoint(&id, Checkpoint::default(), 100, true)
                .unwrap(),
            RequestState::Completed
        );
        assert_eq!(service.pause(&scope).unwrap(), 0); // terminal is immutable
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn queued_pause_and_both_restart_modes_preserve_identity_contract() {
        let (root, service) = service("restart");
        service.register_seed_manifest().unwrap();
        let first = service.snapshot()[0].clone();
        let scope = ControlScope {
            request_id: Some(first.request_id.clone()),
            ..ControlScope::default()
        };
        service.start(&scope).unwrap();
        assert_eq!(service.pause(&scope).unwrap(), 1); // queued -> paused
        service.resume(&scope).unwrap();
        let _ = service.dispatch_next().unwrap();
        service
            .fail(&first.request_id, "fetch", "timeout", "Bearer secret", true)
            .unwrap();
        assert!(!service.snapshot()[0]
            .error
            .as_ref()
            .unwrap()
            .message
            .contains("secret"));
        assert_eq!(
            service.restart(&scope, RestartMode::Checkpoint).unwrap(),
            [first.request_id.clone()]
        );
        let _ = service.dispatch_next().unwrap();
        service
            .checkpoint(&first.request_id, Checkpoint::default(), 100, true)
            .unwrap();
        let new_id = service
            .restart(&scope, RestartMode::FromScratch)
            .unwrap()
            .pop()
            .unwrap();
        assert_ne!(new_id, first.request_id);
        let replacement = service
            .snapshot()
            .into_iter()
            .find(|request| request.request_id == new_id)
            .unwrap();
        assert_eq!(replacement.restarted_from, Some(first.request_id));
        assert_eq!(replacement.checkpoint, Checkpoint::default());
        let _ = std::fs::remove_dir_all(root);
    }

    #[tokio::test]
    async fn roll_writer_preserves_old_contract_and_is_idempotent() {
        let (root, _service) = service("roll");
        let _ledger_owner = crate::series_ledger_store::test_owner(&root);
        let key = IngestionKey {
            asset: "derivative_overseas".into(),
            market: "cme".into(),
            symbol: "@NQ_FRONT".into(),
            timeframe: "D".into(),

            physical_id: None,
            identity_map_revision: None,};
        let row = Candle::new(1_788_220_800, 10.0, 12.0, 9.0, 11.0, 1.0);
        assert_eq!(
            merge_write(&root.to_string_lossy(), &key, "NQU26", "fixture", &[row])
                .await
                .unwrap(),
            1
        );
        assert_eq!(
            merge_write(&root.to_string_lossy(), &key, "NQU26", "fixture", &[row])
                .await
                .unwrap(),
            1
        );
        assert_eq!(
            merge_write(&root.to_string_lossy(), &key, "NQZ26", "fixture", &[row])
                .await
                .unwrap(),
            1
        );
        assert!(store_path(&root.to_string_lossy(), &key, "NQU26")
            .unwrap()
            .exists());
        assert!(store_path(&root.to_string_lossy(), &key, "NQZ26")
            .unwrap()
            .exists());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn unit2_fix1_tick_skips_same_day_presend_deferral() {
        use crate::provider_bad_rows as br;
        let (root, service) = service("fix1-tick");
        let _owner = crate::series_ledger_store::test_owner(&root);
        let root_str = root.to_str().unwrap();
        br::tests::initialize(root_str);
        let now = chrono::DateTime::parse_from_rfc3339("2026-12-04T03:00:00Z").unwrap().with_timezone(&Utc);
        let mut doc = br::load(root_str).unwrap();
        let symbols = doc.items.values().map(|i|i.observation.symbol.clone()).collect::<Vec<_>>();
        let symbols = symbols.iter().map(String::as_str).collect::<Vec<_>>();
        crate::collection_targets::test_admit(&root, &symbols, &[]);
        for item in doc.items.values_mut() { item.next_check_at=Some((now-chrono::Duration::days(1)).to_rfc3339_opts(chrono::SecondsFormat::Secs,true)); }
        let expected = doc.items.keys().take(2).cloned().collect::<Vec<_>>();
        std::fs::write(br::path(root_str),serde_json::to_vec(&doc).unwrap()).unwrap();
        let state = offline_engine(&root, service, crate::ls_rest::LsAuth::test_fixture_at("http://127.0.0.1:1"));
        br::recheck::tick_once(&state, now).unwrap();
        let first = state.candle_ingestion.snapshot().remove(0);
        assert_eq!(state.candle_ingestion.badrow_jobs()[&first.request_id].item.id, expected[0]);
        // A different operation ID replaying the already-active selection uses
        // the same items[] envelope as normal registration and ledger replay.
        let item = br::load(root_str).unwrap().items[&expected[0]].clone();
        let replay = br::recheck::register(&state, &br::Mutation {
            items:vec![br::Selection{id:item.id,revision:item.revision,raw_row_sha256:item.observation.raw_row_sha256}],
            reason:"active registration replay".into(),ledger_request_id:"op-fix1-replay".into()
        }, false, now).unwrap();
        assert_eq!(replay["items"][0]["request_id"],first.request_id);
        assert!(replay.get("request_ids").is_none());
        state.candle_ingestion.fail(&first.request_id,"gate","window_closed","window closed",false).unwrap();
        br::recheck::finished(&state,&first,None,Some("window_closed"),now).unwrap();
        let later = now + chrono::Duration::minutes(2);
        let deferred = br::load(root_str).unwrap().items[&expected[0]].clone();
        assert!(chrono::DateTime::parse_from_rfc3339(deferred.refetch.as_ref().unwrap().next_retry_at.as_ref().unwrap()).unwrap() <= later);
        br::recheck::tick_once(&state,later).unwrap();
        let jobs = state.candle_ingestion.badrow_jobs();
        assert_eq!(jobs.len(),2,"a due same-day deferral must not hide the next item");
        assert!(jobs.values().any(|j|j.item.id==expected[1] && !j.finished));
        assert!(jobs.values().all(|j|j.reservations.is_empty()),"registration never sends a broker request");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn b49_kr_presend_deferral_keeps_trading_day_across_kst_0900() {
        use crate::provider_bad_rows as br;
        let (root, service) = service("b49-kr-0900");
        let _owner = crate::series_ledger_store::test_owner(&root);
        let root_str = root.to_str().unwrap();
        br::tests::initialize(root_str);
        // KST 08:59 and 09:01 on the same KST date: 23:59Z Dec 3 / 00:01Z Dec 4.
        // UTC midnight falls at KST 09:00, so a UTC "day" would renew the ID here.
        let before = chrono::DateTime::parse_from_rfc3339("2026-12-03T23:59:00Z").unwrap().with_timezone(&Utc);
        let after = chrono::DateTime::parse_from_rfc3339("2026-12-04T00:01:00Z").unwrap().with_timezone(&Utc);
        let mut doc = br::load(root_str).unwrap();
        let symbols = doc.items.values().map(|i|i.observation.symbol.clone()).collect::<Vec<_>>();
        let symbols = symbols.iter().map(String::as_str).collect::<Vec<_>>();
        crate::collection_targets::test_admit(&root, &symbols, &[]);
        for item in doc.items.values_mut() { item.next_check_at=Some((before-chrono::Duration::days(1)).to_rfc3339_opts(chrono::SecondsFormat::Secs,true)); }
        let expected = doc.items.keys().take(2).cloned().collect::<Vec<_>>();
        std::fs::write(br::path(root_str),serde_json::to_vec(&doc).unwrap()).unwrap();
        let state = offline_engine(&root, service, crate::ls_rest::LsAuth::test_fixture_at("http://127.0.0.1:1"));
        br::recheck::tick_once(&state, before).unwrap();
        let first = state.candle_ingestion.snapshot().remove(0);
        assert_eq!(state.candle_ingestion.badrow_jobs()[&first.request_id].item.id, expected[0]);
        state.candle_ingestion.fail(&first.request_id,"gate","window_closed","window closed",false).unwrap();
        br::recheck::finished(&state,&first,None,Some("window_closed"),before).unwrap();
        br::recheck::tick_once(&state, after).unwrap();
        let jobs = state.candle_ingestion.badrow_jobs();
        assert!(!jobs.values().any(|j|j.item.id==expected[0] && !j.finished),
            "KST 09:00 is not the trading-day boundary; the same day must not renew the daily ID");
        assert!(jobs.values().any(|j|j.item.id==expected[1] && !j.finished));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn b49_us_presend_deferral_follows_et_trading_day() {
        use crate::provider_bad_rows as br;
        let (root, service) = service("b49-us-et");
        let _owner = crate::series_ledger_store::test_owner(&root);
        let root_str = root.to_str().unwrap();
        br::tests::initialize(root_str);
        crate::collection_targets::test_admit(&root,&[],&["AAPL"]);
        // EST: ET 20:00 is the trading-day boundary. ET 18:59 and 19:01 on the
        // same ET date share one trading day; 20:01 starts the next one.
        let before = chrono::DateTime::parse_from_rfc3339("2026-12-03T23:59:00Z").unwrap().with_timezone(&Utc);
        let after_same = chrono::DateTime::parse_from_rfc3339("2026-12-04T00:01:00Z").unwrap().with_timezone(&Utc);
        let after_new = chrono::DateTime::parse_from_rfc3339("2026-12-04T01:01:00Z").unwrap().with_timezone(&Utc);
        let raw=json!({"rsp_cd":"00000","g3204OutBlock1":[{"date":"20260902","open":140,"high":1,"low":130,"close":145,"volume":10}]}).to_string();
        let checked=before-chrono::Duration::days(8);
        let mut proof=ProviderProof{provider:"ls".into(),endpoint_tr:"g3204".into(),response_hash:crate::candle_csv::sha(raw.as_bytes()),raw_response:raw,response_at:checked.to_rfc3339(),http_status:200,..Default::default()};
        let page=crate::provider_bad_rows::ingestion::classify(root_str,"b49-us-initial",&crate::provider_bad_rows::ingestion::Coordinate{market:"us",venue:"us",session:"regular",symbol:"AAPL",period:"D"},&mut proof,None,|ts|Ok(Some(ts)),checked,false).unwrap();
        let id=page.labels[0].bad_item_id.clone().unwrap();
        let mut doc=br::load(root_str).unwrap();
        for item in doc.items.values_mut() {
            let at = if item.id==id { before-chrono::Duration::days(1) } else { before+chrono::Duration::days(30) };
            item.next_check_at=Some(at.to_rfc3339_opts(chrono::SecondsFormat::Secs,true));
        }
        std::fs::write(br::path(root_str),serde_json::to_vec(&doc).unwrap()).unwrap();
        let state = offline_engine(&root, service, crate::ls_rest::LsAuth::test_fixture_at("http://127.0.0.1:1"));
        br::recheck::tick_once(&state, before).unwrap();
        let first = state.candle_ingestion.snapshot().remove(0);
        assert_eq!(state.candle_ingestion.badrow_jobs()[&first.request_id].item.id, id);
        state.candle_ingestion.fail(&first.request_id,"gate","window_closed","window closed",false).unwrap();
        br::recheck::finished(&state,&first,None,Some("window_closed"),before).unwrap();
        br::recheck::tick_once(&state, after_same).unwrap();
        assert_eq!(state.candle_ingestion.badrow_jobs().len(),1,
            "ET 19:00 is not the trading-day boundary; the same ET day must not renew the daily ID");
        br::recheck::tick_once(&state, after_new).unwrap();
        let jobs = state.candle_ingestion.badrow_jobs();
        assert!(jobs.values().any(|j|j.item.id==id && !j.finished),
            "ET 20:00 starts a new trading day, so the next day may register again");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn b49_daily_cap_counts_per_market_and_trading_day() {
        use crate::provider_bad_rows as br;
        let (root, service) = service("b49-cap");
        let root_str = root.to_str().unwrap();
        br::tests::initialize(root_str);
        let kr_day = chrono::DateTime::parse_from_rfc3339("2026-12-04T03:00:00Z").unwrap().with_timezone(&Utc); // 12:00 KST
        let kr_next = kr_day + chrono::Duration::days(1);
        let item = br::load(root_str).unwrap().items.into_values().next().unwrap();
        let at = kr_day.to_rfc3339_opts(chrono::SecondsFormat::Secs,true);
        let job = |id: &str, market: &str, reservations: Vec<String>| br::recheck::Job {
            item: { let mut i = item.clone(); i.observation.market = market.into(); i },
            automatic: true,
            ledger_request_id: id.into(),
            queued_at: at.clone(),
            reservations,
            finished: false,
            pending: None,
        };
        {
            let mut ledger = service.ledger.lock().unwrap();
            ledger.badrow_jobs.insert("kr-target".into(), job("op-kr-target", "kr", vec![]));
            ledger.badrow_jobs.insert("us-target".into(), job("op-us-target", "us", vec![]));
            for n in 0..10 {
                ledger.badrow_jobs.insert(format!("kr-filler-{n}"), job(&format!("op-kr-filler-{n}"), "kr", vec![at.clone(),at.clone()]));
            }
        }
        let cap = service.reserve_badrow_call("kr-target", kr_day).unwrap_err().to_string();
        assert!(cap.contains("badrow_daily_cap"), "{cap}");
        // KR exhaustion must not close the separate US (LS) daily quota.
        service.reserve_badrow_call("us-target", kr_day).unwrap();
        // The next KST trading date is a fresh quota.
        service.reserve_badrow_call("kr-target", kr_next).unwrap();
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn badrow_paused_tick_stops_but_manual_registration_dispatches() {
        use crate::provider_bad_rows as br;
        let (root, service) = service("recheck-pause");
        let _owner = crate::series_ledger_store::test_owner(&root);
        let root_str = root.to_str().unwrap();
        br::tests::initialize(root_str);
        let now = Utc::now();
        let mut doc = br::load(root_str).unwrap();
        let symbols = doc.items.values().map(|i| i.observation.symbol.clone()).collect::<Vec<_>>();
        let symbols = symbols.iter().map(String::as_str).collect::<Vec<_>>();
        crate::collection_targets::test_admit(&root, &symbols, &[]);
        for item in doc.items.values_mut() { item.next_check_at = Some((now - chrono::Duration::days(1)).to_rfc3339_opts(chrono::SecondsFormat::Secs, true)); }
        std::fs::write(br::path(root_str), serde_json::to_vec(&doc).unwrap()).unwrap();
        let before = std::fs::read(br::path(root_str)).unwrap();
        let state = offline_engine(&root, service, crate::ls_rest::LsAuth::test_fixture_at("http://127.0.0.1:1"));
        let gate = crate::candle_store::collection_gate::control;
        gate(root_str, "drain").unwrap();
        br::recheck::tick_once(&state, now).unwrap();
        assert_eq!(std::fs::read(br::path(root_str)).unwrap(), before, "paused tick must not write");
        assert!(state.candle_ingestion.badrow_jobs().is_empty());
        let item = doc.items.values().next().unwrap().clone();
        let m = br::Mutation {
            items: vec![br::Selection { id: item.id, revision: item.revision, raw_row_sha256: item.observation.raw_row_sha256 }],
            reason: "manual".into(), ledger_request_id: "op-pause-manual".into(),
        };
        let registered = br::recheck::register(&state, &m, false, now).unwrap();
        let id = registered["items"][0]["request_id"].as_str().unwrap().to_owned();
        // Stored provenance alone cannot bypass pause; the current manual call
        // carries only the request ID returned by its registration.
        assert!(state.candle_ingestion.dispatch_next().unwrap().is_none());
        let ids = [id].into_iter().collect();
        let manual = state.candle_ingestion.dispatch_for_requests(Some(&ids)).unwrap().unwrap();
        assert!(!state.candle_ingestion.badrow_jobs()[&manual.request_id].automatic);
        br::recheck::before_fetch(&state, &manual).unwrap();
        assert_eq!(gate(root_str, "status").unwrap()["drained"], true);
        gate(root_str, "resume").unwrap();
        br::recheck::tick_once(&state, now + chrono::Duration::minutes(1)).unwrap();
        assert_eq!(state.candle_ingestion.badrow_jobs().len(), 2, "resumed tick registers next due item");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn unit2_refetch_reuses_ectl_and_replays_pending_without_another_send() {
        use std::sync::atomic::AtomicUsize;
        for corrected in [false,true] {
            let (root,service)=service("unit2-refetch");let _owner=crate::series_ledger_store::test_owner(&root);
            crate::collection_targets::test_admit(&root,&["005930"],&[]);let root_str=root.to_str().unwrap();
            crate::provider_bad_rows::tests::initialize(root_str);
            let mut row=json!({"stck_bsop_date":"20260902","stck_oprc":"140","stck_hgpr":"1","stck_lwpr":"130","stck_clpr":"145","acml_vol":"10"});
            let raw=json!({"rt_cd":"0","output2":[row]}).to_string();
            let mut proof=ProviderProof{provider:"kis".into(),endpoint_tr:"FHKST03010100".into(),response_hash:crate::candle_csv::sha(raw.as_bytes()),raw_response:raw,response_at:Utc::now().to_rfc3339(),http_status:200,..Default::default()};
            let page=crate::provider_bad_rows::ingestion::classify(root_str,"first-bad",&crate::provider_bad_rows::ingestion::Coordinate{market:"kr",venue:"krx",session:"J",symbol:"005930",period:"D"},&mut proof,None,|ts|Ok(Some(ts)),Utc::now(),false).unwrap();
            let item_id=page.labels[0].bad_item_id.clone().unwrap();
            if corrected {row["stck_hgpr"]=json!("150");}
            let calls=Arc::new(AtomicUsize::new(0));let seen=calls.clone();
            let app=axum::Router::new().route("/internal/candle-ingestion/domestic-equity/:symbol",axum::routing::get(move|| {
                let row=row.clone();seen.fetch_add(1,Ordering::SeqCst);
                async move {let raw=json!({"rt_cd":"0","output2":[row]}).to_string();axum::Json(json!({"raw_response":raw,"response_sha256":crate::candle_csv::sha(raw.as_bytes()),"request":{}}))}
            }));
            let listener=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();let url=format!("http://{}",listener.local_addr().unwrap());
            let server=tokio::spawn(async move {axum::serve(listener,app).await.unwrap()});
            let mut state=offline_engine(&root,service,crate::ls_rest::LsAuth::test_fixture_at(&url));state.gateway_internal_url=url;
            let item=crate::provider_bad_rows::load(root_str).unwrap().items[&item_id].clone();
            let mutation=crate::provider_bad_rows::Mutation{items:vec![crate::provider_bad_rows::Selection{id:item.id,revision:item.revision,raw_row_sha256:item.observation.raw_row_sha256}],reason:"bounded mock refetch".into(),ledger_request_id:"op-unit2-refetch".into()};
            let registered=crate::provider_bad_rows::recheck::register(&state,&mutation,false,Utc::now()).unwrap();
            let id=registered["items"][0]["request_id"].as_str().unwrap().to_string();
            let repeated=crate::provider_bad_rows::recheck::register(&state,&mutation,false,Utc::now()).unwrap();assert_eq!(repeated["deduplicated"],true);
            let request=state.candle_ingestion.dispatch_next().unwrap().unwrap();
            let first=ingest_one(&state,&request).await.unwrap();assert!(first.complete);
            if !corrected {assert!(!root.join("candle-store/krx/D/005930.csv").exists(),"all-bad response cannot mint an empty canonical CSV");}
            assert_eq!(calls.load(Ordering::SeqCst),1);
            // Stop after the WAL write, before the E-CTL checkpoint. The saved
            // pending page restores raw bytes by hash, with no budget refund.
            state.candle_ingestion=Arc::new(CandleIngestionService::open(root_str).unwrap());
            let request=state.candle_ingestion.dispatch_next().unwrap().unwrap();
            let replay=ingest_one(&state,&request).await.unwrap();
            assert_eq!(calls.load(Ordering::SeqCst),1);
            assert_eq!(state.candle_ingestion.badrow_jobs()[&id].reservations.len(),1);
            state.candle_ingestion.reserve_badrow_call(&id,Utc::now()).unwrap();
            assert!(state.candle_ingestion.reserve_badrow_call(&id,Utc::now()).is_err());
            state.candle_ingestion.checkpoint(&id,replay.checkpoint.clone(),100,true).unwrap();
            crate::provider_bad_rows::recheck::finished(&state,&request,Some(&replay),None,Utc::now()).unwrap();
            let item=crate::provider_bad_rows::load(root_str).unwrap().items[&item_id].clone();
            assert_eq!(item.refetch.as_ref().unwrap().state,crate::provider_bad_rows::RefetchState::Completed);
            assert_eq!(item.status,if corrected {crate::provider_bad_rows::Status::ResolvedByProvider} else {crate::provider_bad_rows::Status::DetectedUnhandled});
            assert!(state.candle_ingestion.reserve_badrow_call(&id,Utc::now()).is_err());
            let journal=root.join("candle-ingestion/requests.json");let saved=std::fs::read(&journal).unwrap();
            for invalid in ["{broken","{\"schema_version\":3,\"requests\":[]}"] {
                std::fs::write(&journal,invalid).unwrap();assert!(CandleIngestionService::open(root_str).is_err());
                assert_eq!(std::fs::read_to_string(&journal).unwrap(),invalid);
            }
            std::fs::write(&journal,saved).unwrap();
            server.abort();let _=std::fs::remove_dir_all(root);
        }
    }

    #[tokio::test]
    async fn unit2_ls_refetch_limits_physical_sends_and_does_not_store_other_dates() {
        use std::sync::atomic::AtomicUsize;
        for found in [false,true] {
        let (root,service)=service("unit2-ls-refetch");let _owner=crate::series_ledger_store::test_owner(&root);
        crate::collection_targets::test_admit(&root,&[],&["AAPL"]);
        // Physical-id-less ingestion is a legacy-coordinate contract; keep the
        // unmigrated layout explicit (an Empty store now starts `by-id`).
        let anchor=root.join("candle-store/us/D/SEED.csv");
        std::fs::create_dir_all(anchor.parent().unwrap()).unwrap();
        std::fs::write(&anchor,"1786060800,1,2,0.5,1.5,10\n").unwrap();
        let root_str=root.to_str().unwrap();
        crate::provider_bad_rows::tests::initialize(root_str);
        let raw=json!({"rsp_cd":"00000","g3204OutBlock1":[{"date":"20260902","open":140,"high":1,"low":130,"close":145,"volume":10}]}).to_string();
        let checked=Utc::now()-chrono::Duration::days(8);
        let mut proof=ProviderProof{provider:"ls".into(),endpoint_tr:"g3204".into(),response_hash:crate::candle_csv::sha(raw.as_bytes()),raw_response:raw,response_at:checked.to_rfc3339(),http_status:200,..Default::default()};
        let page=crate::provider_bad_rows::ingestion::classify(root_str,"ls-initial",&crate::provider_bad_rows::ingestion::Coordinate{market:"us",venue:"us",session:"regular",symbol:"AAPL",period:"D"},&mut proof,None,|ts|Ok(Some(ts)),checked,false).unwrap();
        let id=page.labels[0].bad_item_id.clone().unwrap();let before=crate::provider_bad_rows::load(root_str).unwrap().items[&id].clone();
        let calls=Arc::new(AtomicUsize::new(0));let seen=calls.clone();
        let app=axum::Router::new().route("/v2/execute",axum::routing::post(move|axum::Json(request):axum::Json<Value>| {
            let n=seen.fetch_add(1,Ordering::SeqCst);
            async move {
                assert_eq!(request["max_physical_attempts"],1);
                assert_eq!(request["body"]["g3204InBlock"]["sdate"],"20260901");
                assert_eq!(request["body"]["g3204InBlock"]["edate"],"20260902");
                let date=if found {"20260902"} else if n==0 {"20260904"} else {"20260903"};
                axum::Json(json!({"request_id":request["request_id"],"tr":request["tr"],"status":200,"headers":{"tr_cont":"Y","tr_cont_key":format!("page-{n}")},
                    "payload":{"rsp_cd":"00000","g3204OutBlock":{"cts_date":date,"cts_info":format!("{n}")},"g3204OutBlock1":[{"date":date,"open":100,"high":110,"low":90,"close":105,"volume":10}]},
                    "sent_at":Utc::now().to_rfc3339(),"attempts":1,"result":"success","outcome_unknown":false,"error":null}))
            }
        }));
        let listener=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();let url=format!("http://{}",listener.local_addr().unwrap());
        let server=tokio::spawn(async move {axum::serve(listener,app).await.unwrap()});
        let state=offline_engine(&root,service,crate::ls_rest::LsAuth::test_fixture_at(&url));
        let mutation=crate::provider_bad_rows::Mutation{items:vec![crate::provider_bad_rows::Selection{id:id.clone(),revision:before.revision,raw_row_sha256:before.observation.raw_row_sha256.clone()}],reason:"bounded LS recheck".into(),ledger_request_id:"op-ls-bounded".into()};
        let registered=crate::provider_bad_rows::recheck::register(&state,&mutation,false,Utc::now()).unwrap();let request_id=registered["items"][0]["request_id"].as_str().unwrap();
        for _ in 0..if found {1} else {2} {
            let request=state.candle_ingestion.dispatch_next().unwrap().unwrap();let outcome=ingest_one(&state,&request).await.unwrap();
            state.candle_ingestion.checkpoint(request_id,outcome.checkpoint.clone(),0,outcome.complete).unwrap();
            crate::provider_bad_rows::recheck::finished(&state,&request,Some(&outcome),None,Utc::now()).unwrap();
        }
        assert_eq!(calls.load(Ordering::SeqCst),if found {1} else {2});assert_eq!(state.candle_ingestion.badrow_jobs()[request_id].reservations.len(),if found {1} else {2});
        assert!(state.candle_ingestion.dispatch_next().unwrap().is_none());assert_eq!(root.join("candle-store/us/D/AAPL.csv").exists(),found);
        let item=crate::provider_bad_rows::load(root_str).unwrap().items[&id].clone();
        if !found {assert_eq!(item.last_checked_at,before.last_checked_at);}
        assert_eq!(item.status,if found {crate::provider_bad_rows::Status::ResolvedByProvider} else {crate::provider_bad_rows::Status::DetectedUnhandled});
        assert_eq!(item.refetch.unwrap().result.unwrap().outcome,if found {crate::provider_bad_rows::RefetchOutcome::ResolvedByProvider} else {crate::provider_bad_rows::RefetchOutcome::RangeNotReached});
        server.abort();let _=std::fs::remove_dir_all(root);
        }
    }

    #[tokio::test]
    async fn bt69_wall_cap_stops_non_kr_request_before_fetch_without_dropping_writes() {
        let (root, service) = service("bt69-wall-cap");
        let _owner = crate::series_ledger_store::test_owner(&root);
        crate::collection_targets::test_admit(&root, &[], &["AAPL"]);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let state = offline_engine(&root, service, crate::ls_rest::LsAuth::test_fixture_at(&url));
        let service = &state.candle_ingestion;
        let key = IngestionKey {
            asset: "equity_us".into(), market: "us".into(),
            symbol: "AAPL".into(), timeframe: "D".into(),
            physical_id: None,
            identity_map_revision: None,};
        let (id, _) = service.register_required(key, "user_registration", None, None).unwrap();
        service.start(&ControlScope { request_id: Some(id.clone()), ..Default::default() }).unwrap();
        let dispatched = service.dispatch_next().unwrap().unwrap();
        let error = crate::candle_store::collection_gate::with_deadline(
            Instant::now(),
            ingest_one(&state, &dispatched),
        )
        .await
        .unwrap_err();
        assert!(error.is::<WallClockCap>(), "{error:#}");
        // Admission stopped cooperatively: nothing was sent and nothing written.
        assert!(tokio::time::timeout(Duration::from_millis(20), listener.accept()).await.is_err());
        assert!(!root.join("candle-store/us/D/AAPL.csv").exists());
        // The worker maps the stop to the resumable wall_clock_cap checkpoint.
        service.fail(&dispatched.request_id, "run_guard", "wall_clock_cap", "cap", true).unwrap();
        let stored = service.snapshot().remove(0);
        assert_eq!(stored.state, RequestState::Failed);
        assert!(stored.error.as_ref().unwrap().resumable);
        assert_eq!(stored.error.as_ref().unwrap().error_class, "wall_clock_cap");
        assert_eq!(stored.checkpoint.cursor, dispatched.checkpoint.cursor);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn bt69_request_cap_recycles_run_without_idle_pause() {
        // 12 queued requests with the default cap of 8: the cap-hit exit must
        // respawn at once, never idle (the 1 s settle only follows other exits).
        assert_eq!(run_continuation_pause(true), Duration::ZERO);
        assert_eq!(run_continuation_pause(false), Duration::from_secs(1));
    }

    fn set_fixture_minute_default(root: &str, enabled: bool) {
        let path = crate::collection_targets::path(root, crate::collection_targets::Market::Us);
        let mut doc: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        doc["minute_collection_default"] = json!(enabled);
        std::fs::write(&path, serde_json::to_vec(&doc).unwrap()).unwrap();
    }

    #[tokio::test]
    async fn b26_ingestion_rechecks_minute_policy_before_dispatch_and_send() {
        let (root, service) = service("b26-minute-policy-recheck");
        let _owner = crate::series_ledger_store::test_owner(&root);
        let root_str = root.to_str().unwrap();
        crate::collection_targets::test_admit(&root, &[], &["AAPL"]);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let state = offline_engine(&root, service, crate::ls_rest::LsAuth::test_fixture_at(&url));
        let service = &state.candle_ingestion;
        let key = IngestionKey {
            asset: "equity_us".into(), market: "us".into(),
            symbol: "AAPL".into(), timeframe: "5m".into(),

            physical_id: None,
            identity_map_revision: None,};
        let (id, _) = service.register_required(key, "user_registration", None, None).unwrap();
        service.start(&ControlScope { request_id: Some(id.clone()), ..Default::default() }).unwrap();
        let manual = BTreeSet::from([id.clone()]);
        set_fixture_minute_default(root_str, false);
        assert!(!service.claim_wake_for_requests(Some(&manual)).unwrap());
        assert!(service.dispatch_for_requests(Some(&manual)).unwrap().is_none());
        assert_eq!(service.snapshot()[0].attempt, 0);

        set_fixture_minute_default(root_str, true);
        let dispatched = service.dispatch_for_requests(Some(&manual)).unwrap().unwrap();
        assert_eq!(dispatched.request_id, id);
        set_fixture_minute_default(root_str, false);
        let error = tokio::time::timeout(Duration::from_secs(3), ingest_one(&state, &dispatched))
            .await.expect("disabled minute must return before transport").unwrap_err();
        assert!(error.is::<MinuteDispatchHeld>(), "{error:#}");
        service.defer_minute_dispatch(&dispatched).unwrap();
        let retained = service.snapshot().remove(0);
        assert_eq!(retained.state, RequestState::Queued);
        assert_eq!(retained.attempt, 0);
        assert_eq!(retained.checkpoint.cursor, dispatched.checkpoint.cursor);
        assert!(service.wake_pending());
        assert!(tokio::time::timeout(Duration::from_millis(20), listener.accept()).await.is_err());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn b26_ingestion_us_minute_refetch_preserves_exact_raw_and_store_labels() {
        use crate::collection_targets::{self, Market};
        use crate::provider_bad_rows as br;
        for (ncnt, bad_end, normal_end) in [
            (1, "000000", "000100"),
            (5, "000000", "000500"),
            (5, "093500", "094000"),
        ] {
            let (root, service) = service("b26-ls-minute-refetch");
            let _owner = crate::series_ledger_store::test_owner(&root);
            let root_str = root.to_str().unwrap();
            crate::collection_targets::test_admit(&root, &[], &["AAPL"]);
            // Physical-id-less ingestion is a legacy-coordinate contract; keep
            // the unmigrated layout explicit.
            let anchor = root.join("candle-store/us/D/SEED.csv");
            std::fs::create_dir_all(anchor.parent().unwrap()).unwrap();
            std::fs::write(&anchor, "1786060800,1,2,0.5,1.5,10\n").unwrap();
            br::tests::initialize(root_str);
            let period = format!("{ncnt}m");
            let expected_start = match (ncnt, bad_end) {
                (1, _) => ("20260908", "235900"),
                (5, "000000") => ("20260908", "235500"),
                _ => ("20260909", "093000"),
            };
            let expected_ts = crate::us_session::local_yyyymmdd_hhmmss_to_epoch(expected_start.0, expected_start.1);
            let absent_first = bad_end == "093500";
            let bodies = Arc::new(Mutex::new(Vec::new()));
            let seen = bodies.clone();
            let app = axum::Router::new().route("/v2/execute", axum::routing::post(
                move |Json(request): Json<Value>| {
                    let n = {
                        let mut seen = seen.lock().unwrap();
                        let n = seen.len();
                        seen.push(request.clone());
                        n
                    };
                    async move {
                        let neighbor = ls_minute_fixture_row("20260909", normal_end, if n == 0 { "111" } else { "112" });
                        let mut rows = vec![neighbor];
                        if n != 1 || !absent_first {
                            let mut bad = ls_minute_fixture_row("20260909", bad_end, "107");
                            if n == 0 { bad["high"] = json!("1"); }
                            rows.push(bad);
                        }
                        Json(json!({"request_id":request["request_id"], "tr":request["tr"],
                            "status":200, "headers":{"tr_cont":"N"},
                            "payload":{"rsp_cd":"00000","g3203OutBlock":{},"g3203OutBlock1":rows},
                            "sent_at":"2026-09-09T18:00:00Z","attempts":1,"result":"success",
                            "outcome_unknown":false,"error":null}))
                    }
                },
            ));
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let url = format!("http://{}", listener.local_addr().unwrap());
            let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
            let mut state = offline_engine(&root, service, crate::ls_rest::LsAuth::test_fixture_at(&url));
            let key = IngestionKey { asset: "equity_us".into(), market: "us".into(), symbol: "AAPL".into(), timeframe: period.clone(),
                             physical_id: None,
                             identity_map_revision: None,};
            let (initial, _) = state.candle_ingestion.register_required(
                key, "user_registration", Some(expected_ts), Some(expected_ts + i64::from(ncnt) * 60),
            ).unwrap();
            state.candle_ingestion.start(&ControlScope { request_id: Some(initial), ..Default::default() }).unwrap();
            let request = state.candle_ingestion.dispatch_next().unwrap().unwrap();
            let collected = ingest_one(&state, &request).await.unwrap();
            assert!(collected.complete);
            state.candle_ingestion.checkpoint(&request.request_id, collected.checkpoint, 100, true).unwrap();

            let path = root.join(format!("candle-store/us/{period}/AAPL.csv"));
            let initial_rows = crate::candle_csv::read(&path).unwrap();
            assert_eq!(initial_rows.len(), 1);
            assert_eq!(initial_rows[0].candle.ts, expected_ts + i64::from(ncnt) * 60);
            let query = format!("market=us&symbol=AAPL&period={period}");
            let filter: br::Filter = serde_json::from_value(json!({"market":"us","symbol":"AAPL","period":period})).unwrap();
            let isolated = br::list(root_str, &filter).unwrap();
            assert_eq!(isolated["total"], 1);
            assert_eq!(isolated["items"][0]["canonical_present"], false);
            let item_id = isolated["items"][0]["id"].as_str().unwrap();
            let item = br::load(root_str).unwrap().items[item_id].clone();
            assert_eq!(item.status, br::Status::DetectedUnhandled);
            assert_eq!(item.observation.timestamp, Some(expected_ts));
            assert_eq!(item.observation.raw_row["loctime"], bad_end);

            for attempt in 0..if absent_first { 2 } else { 1 } {
                let item = br::load(root_str).unwrap().items[item_id].clone();
                let mutation = br::Mutation {
                    items: vec![br::Selection { id: item.id, revision: item.revision, raw_row_sha256: item.observation.raw_row_sha256 }],
                    reason: "isolated minute response".into(),
                    ledger_request_id: format!("op-b26-ls-minute-{attempt}"),
                };
                let recheck_at = chrono::DateTime::parse_from_rfc3339("2026-09-09T18:00:00Z")
                    .unwrap()
                    .with_timezone(&Utc)
                    + chrono::Duration::minutes(attempt * 2);
                let registered = br::recheck::register(&state, &mutation, false, recheck_at).unwrap();
                let id = registered["items"][0]["request_id"].as_str().unwrap();
                let request = state.candle_ingestion.dispatch_next().unwrap().unwrap();
                assert_eq!(request.request_id, id);
                assert_eq!(request.required_end_ts, Some(expected_ts));
                if absent_first && attempt == 0 {
                    // Complete the same preflight as ingest_one, then commit OFF before the real fetch boundary.
                    br::recheck::before_fetch(&state, &request).unwrap();
                    collection_targets::test_set_minute_default(root_str, Market::Us, false);
                    let error = match crate::candle_ingestion_fetch::fetch(&state, &request).await {
                        Err(error) => error,
                        Ok(_) => panic!("refetch sent after OFF"),
                    };
                    assert_eq!(collection_targets::not_collected_in_message(&error.cause), Some("분봉 수집 꺼짐"));
                    assert!(state.candle_ingestion.badrow_jobs()[id].reservations.is_empty());
                    assert_eq!(bodies.lock().unwrap().len(), 1, "only the initial collection sent");
                    collection_targets::test_set_minute_default(root_str, Market::Us, true);
                }
                let recovered = ingest_one(&state, &request).await.unwrap();
                assert!(recovered.complete);
                let replayed = if absent_first && attempt == 0 {
                    assert_eq!(crate::candle_csv::read(&path).unwrap(), initial_rows);
                    recovered
                } else {
                    let normalized = crate::candle_csv::read(&path).unwrap();
                    assert_eq!(normalized.len(), 2);
                    assert_eq!(normalized[0].candle.ts, expected_ts);
                    assert_eq!(normalized[1], initial_rows[0], "same-date neighbor was changed");
                    state.candle_ingestion = Arc::new(CandleIngestionService::open(root_str).unwrap());
                    set_fixture_minute_default(root_str, false);
                    let replay = state.candle_ingestion.dispatch_next().unwrap().unwrap();
                    assert_eq!(replay.request_id, id);
                    if absent_first {
                        collection_targets::test_set_minute_default(root_str, Market::Us, false);
                    }
                    let replayed = ingest_one(&state, &replay).await.unwrap();
                    set_fixture_minute_default(root_str, true);
                    assert_eq!(crate::candle_csv::read(&path).unwrap(), normalized);
                    replayed
                };
                assert_eq!(state.candle_ingestion.badrow_jobs()[id].reservations.len(), 1);
                state.candle_ingestion.checkpoint(id, replayed.checkpoint.clone(), 100, true).unwrap();
                br::recheck::finished(&state, &request, Some(&replayed), None, Utc::now()).unwrap();
                let snapshot = br::load(root_str).unwrap();
                let result = snapshot.items[item_id].refetch.as_ref().unwrap().result.as_ref().unwrap();
                assert_eq!(result.outcome, if absent_first && attempt == 0 {
                    br::RefetchOutcome::RowAbsent
                } else {
                    br::RefetchOutcome::ResolvedByProvider
                });
                if absent_first && attempt == 0 {
                    // Physical sends reserve the wall clock. Align that fixture
                    // reservation with the injected fixture clock so the second
                    // registration's cooldown is deterministic, not run-time
                    // dependent.
                    let mut ledger = state.candle_ingestion.ledger.lock().unwrap();
                    for at in &mut ledger.badrow_jobs.get_mut(id).unwrap().reservations {
                        *at = "2026-09-09T18:00:00Z".into();
                    }
                }
            }
            {
                let bodies = bodies.lock().unwrap();
                assert_eq!(bodies.len(), if absent_first { 3 } else { 2 });
                for body in &bodies[1..] {
                    assert_eq!(body["tr"], "g3203");
                    assert_eq!(body["max_physical_attempts"], 1);
                    let wire = &body["body"]["g3203InBlock"];
                    assert_eq!(wire["sdate"], "20260908");
                    assert_eq!(wire["edate"], "20260909");
                    assert_eq!(wire["ncnt"], ncnt);
                }
            }
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let api_url = format!("http://{}/internal/candles/provider-bad-rows?{query}", listener.local_addr().unwrap());
            let api = br::routes::<()>(Arc::new(state));
            let api_server = tokio::spawn(async move { axum::serve(listener, api).await.unwrap() });
            let page: Value = reqwest::get(api_url).await.unwrap().error_for_status().unwrap().json().await.unwrap();
            assert_eq!(page["total"], 1);
            assert_eq!(page["items"][0]["id"], item_id);
            assert_eq!(page["items"][0]["timestamp"], expected_ts);
            assert_eq!(page["items"][0]["status"], "resolved_by_provider");
            assert_eq!(page["items"][0]["canonical_present"], true);
            api_server.abort();
            server.abort();
            std::fs::remove_dir_all(root).unwrap();
        }
    }

    fn ls_minute_fixture_row(date: &str, time: &str, close: &str) -> Value {
        json!({"date":date,"loctime":time,"open":"100.125","high":"120.375","low":"90.0625",
            "close":close,"exevol":12500,"amount":1337500})
    }

    #[tokio::test]
    async fn b26_ingestion_off_minute_store_miss_refuses_before_queue() {
        use crate::{collection_targets as targets, historical_reader::{AssetClass, HistoricalKey}};
        let (root, service) = service("b26-off-minute");
        let root_str = root.to_str().unwrap();
        targets::test_admit(&root, &[], &["AAPL"]);
        let policy_path = targets::path(root_str, targets::Market::Us);
        let mut policy = targets::load(root_str, targets::Market::Us).unwrap();
        policy.schema_version = 2;
        policy.symbol_minute_overrides.insert("AAPL".into(), false);
        std::fs::write(policy_path, serde_json::to_vec(&policy).unwrap()).unwrap();
        let calls = Arc::new(AtomicU64::new(0));
        let observed = calls.clone();
        let app = axum::Router::new().route("/v2/execute", axum::routing::post(move || async move {
            observed.fetch_add(1, Ordering::SeqCst);
            StatusCode::SERVICE_UNAVAILABLE
        }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let state = Arc::new(offline_engine(&root, service, crate::ls_rest::LsAuth::test_fixture_at(&url)));
        let miss = |timeframe: &str| Json(StoreMissBody {
            key: HistoricalKey { asset: AssetClass::EquityUs, market: "us".into(), symbol: "AAPL".into(), timeframe: timeframe.into(), physical_id: None, identity_map_revision: None },
            required_start_ts: None,
            required_end_ts: None,
        });
        let (status, Json(body)) = store_miss_handler(State(state.clone()), miss("5m")).await.unwrap_err();
        assert_eq!(status, StatusCode::CONFLICT);
        assert_eq!(body["status"], "not_collected");
        assert_eq!(body["reason"], "분봉 수집 꺼짐");
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        assert!(state.candle_ingestion.snapshot().is_empty());
        assert!(state.candle_ingestion.dispatch_next().unwrap().is_none());
        for period in ["D", "W", "M", "Y"] {
            let (status, Json(body)) = store_miss_handler(State(state.clone()), miss(period)).await.unwrap();
            assert_eq!(status, StatusCode::ACCEPTED);
            assert_eq!(body["status"], "requested");
        }
        let periods: Vec<_> = state.candle_ingestion.snapshot().into_iter().map(|request| request.key.timeframe).collect();
        assert_eq!(periods, ["D", "W", "M", "Y"]);
        server.abort();
        std::fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn unit2_bad_latest_label_survives_restart_without_promoting_old_partial() {
        async fn page(root:&str,id:&str,key:&IngestionKey,raw_rows:Value,fresh:&[Candle],complete:bool) {
            let raw=json!({"rt_cd":"0","output2":raw_rows}).to_string();
            crate::candle_provenance::scope(async {
                crate::candle_provenance::capture(ProviderProof{provider:"kis".into(),endpoint_tr:"FHKST03010100".into(),response_hash:crate::candle_csv::sha(raw.as_bytes()),raw_response:raw,response_at:Utc::now().to_rfc3339(),http_status:200,..Default::default()});
                stage_page_and_commit(root,id,key,"005930","kis:FHKST03010100",fresh,complete).await.unwrap();
            }).await;
        }
        fn raw(c:Candle)->Value {json!({"stck_bsop_date":chrono::DateTime::from_timestamp(c.ts,0).unwrap().format("%Y%m%d").to_string(),"stck_oprc":c.open.to_string(),"stck_hgpr":c.high.to_string(),"stck_lwpr":c.low.to_string(),"stck_clpr":c.close.to_string(),"acml_vol":c.volume.to_string()})}
        for preserve in [false,true] {
            let (root,_service)=service("unit2-latest-bad");let _owner=crate::series_ledger_store::test_owner(&root);
            let root_str=root.to_str().unwrap();crate::collection_targets::test_admit(&root,&["005930"],&[]);
            crate::provider_bad_rows::tests::initialize(root_str);
            let key=IngestionKey{asset:"equity_kr".into(),market:"krx".into(),symbol:"005930".into(),timeframe:"W".into(),physical_id: None,identity_map_revision: None};
            let earlier=Candle::new(integrity_date_timestamp("20021230").unwrap(),100.,110.,90.,105.,10.);
            let latest=Candle::new(integrity_date_timestamp("20030102").unwrap(),140.,150.,130.,145.,10.);
            let other=Candle::new(integrity_date_timestamp("20030109").unwrap(),200.,210.,190.,205.,10.);
            if preserve {page(root_str,"unit2-existing",&key,json!([raw(latest)]),&[latest],true).await;}
            let path=root.join("candle-store/krx/W/005930.csv");
            let old=crate::candle_csv::read(&path).unwrap();
            page(root_str,"unit2-cross-year",&key,json!([raw(earlier),raw(other)]),&[earlier,other],false).await;
            assert_eq!(crate::candle_csv::read(&path).unwrap(),old);
            // Only durable original labels and attributed staging are reused.
            let _reopened=CandleIngestionService::open(root_str).unwrap();
            assert_eq!(crate::provider_bad_rows::ingestion::staged_labels(root_str,"unit2-cross-year").unwrap().len(),2);
            let mut bad=raw(latest);bad["stck_hgpr"]=json!("1");
            page(root_str,"unit2-cross-year",&key,json!([bad]),&[],true).await;
            let rows=crate::candle_csv::read(&path).unwrap();
            assert!(!rows.iter().any(|r|r.candle.ts==earlier.ts));
            assert!(rows.iter().any(|r|r.candle==other));
            if preserve {assert!(rows.iter().any(|r|old.contains(r)));}
            let doc=crate::provider_bad_rows::load(root_str).unwrap();
            let item=doc.items.values().find(|i|i.observation.symbol=="005930" && i.observation.period=="W").unwrap();
            let id=item.id.clone();
            assert_eq!(item.status,crate::provider_bad_rows::Status::DetectedUnhandled);assert!(item.correction.is_none());
            assert_eq!(crate::provider_bad_rows::ingestion::gaps(root_str,"kr","krx","005930","W",None).unwrap().unhandled,usize::from(!preserve));
            page(root_str,"unit2-normal-latest",&key,json!([raw(latest)]),&[latest],true).await;
            if !preserve {assert_eq!(crate::provider_bad_rows::load(root_str).unwrap().items[&id].status,crate::provider_bad_rows::Status::ResolvedByProvider);}
            let _=std::fs::remove_dir_all(&root);
        }
    }

    #[tokio::test]
    async fn u30_terminal_staging_selects_latest_supplied_row_across_pages() {
        use std::sync::atomic::AtomicUsize;
        let fixture = crate::test_temp::TestTempDir::new("candle-ingestion-u30-staged-labels");
        let root = fixture.join("core");
        let service = CandleIngestionService::open(root.to_str().unwrap()).unwrap();
        let _owner = crate::series_ledger_store::test_owner(&root);
        let root_str = root.to_str().unwrap();
        crate::collection_targets::test_admit(&root, &["005930"], &[]);
        let key = IngestionKey { asset:"equity_kr".into(),market:"krx".into(),symbol:"005930".into(),timeframe:"W".into(),
                  physical_id: None,
                  identity_map_revision: None,};
        assert!(store_path(root_str, &key, "005930").is_err(), "global equity rejection stays intact");
        let coordinate = "candle-store/krx/W/005930.csv";
        crate::candle_store::period_reset::reset(root_str, "u30-restart", &[coordinate.into()]).unwrap();
        let start = integrity_date_timestamp("20021230").unwrap();
        let (id, _) = service.register_required(key.clone(), "user_registration", Some(start), Some(start)).unwrap();
        let scope = ControlScope { request_id:Some(id.clone()), ..Default::default() };
        service.start(&scope).unwrap();
        let first = service.dispatch_next().unwrap().unwrap();
        let path = root.join(coordinate);
        let staging = root.join("candle-ingestion/staging").join(format!("{id}.csv"));
        // Seed the earlier *partial page* at the existing staging boundary.
        // The depth test exercises actual fetch -> staging -> partial checkpoints.
        let raw = json!({"output2":[{"stck_bsop_date":"20030102","stck_oprc":"120",
            "stck_hgpr":"121","stck_lwpr":"119","stck_clpr":"120","acml_vol":"9"}]}).to_string();
        let hash = crate::candle_csv::sha(raw.as_bytes());
        let count = crate::candle_provenance::scope(async {
            crate::candle_provenance::capture(ProviderProof { provider:"kis".into(),endpoint_tr:"FHKST03010100".into(),
                raw_response:raw,response_hash:hash,response_at:"2026-10-16T00:00:00Z".into(),..Default::default() });
            stage_page_and_commit(root_str, &id, &key, "005930", &first.source,
                &[Candle::new(integrity_date_timestamp("20030102").unwrap(),120.,121.,119.,120.,9.)],false).await
        }).await.unwrap();
        assert_eq!(count, 0);
        assert!(!path.exists());
        let chosen = crate::candle_csv::read(&staging).unwrap().remove(0);
        service.checkpoint(&id, Checkpoint::default(), 0, false).unwrap();
        assert!(crate::candle_store::period_reset::receiving(root_str, coordinate).unwrap());
        let calls = Arc::new(AtomicUsize::new(0));
        let seen = calls.clone();
        let app = axum::Router::new().route("/internal/candle-ingestion/domestic-equity/:symbol", axum::routing::get(move || {
            let n = seen.fetch_add(1, Ordering::SeqCst);
            async move {
                let rows = if n < 2 { vec![json!({"stck_bsop_date":"20021230","stck_oprc":"100",
                    "stck_hgpr":"101","stck_lwpr":"99","stck_clpr":"100","acml_vol":"2"})] } else { vec![] };
                let raw = json!({"rt_cd":"0","output2":rows}).to_string();
                axum::Json(json!({"raw_response":raw,"response_sha256":crate::candle_csv::sha(raw.as_bytes()),"request":{}}))
            }
        }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let mut state = offline_engine(&root, service, crate::ls_rest::LsAuth::test_fixture_at(&url));
        state.gateway_internal_url = url;
        let request = state.candle_ingestion.dispatch_next().unwrap().unwrap();
        let terminal = ingest_one(&state, &request).await.unwrap();
        assert!(terminal.complete && terminal.terminal_error.is_none());
        assert!(staging.is_file(), "WAL commit must not remove pre-checkpoint evidence");
        assert_eq!(crate::candle_csv::read(&path).unwrap(), vec![chosen.clone()]);
        assert_eq!(state.candle_ingestion.snapshot()[0].state, RequestState::Running);
        assert!(crate::candle_store::period_reset::receiving(root_str, coordinate).unwrap());
        let committed = std::fs::read(&path).unwrap();
        // Stop here, before the terminal checkpoint, then reopen/re-dispatch.
        state.candle_ingestion = Arc::new(CandleIngestionService::open(root_str).unwrap());
        let resumed = state.candle_ingestion.dispatch_next().unwrap().unwrap();
        let repeated = ingest_one(&state, &resumed).await.unwrap();
        assert!(repeated.complete);
        assert_eq!(std::fs::read(&path).unwrap(), committed);
        assert!(staging.is_file());
        // A terminal empty retry still publishes the earlier staged Row.
        let empty = ingest_one(&state, &resumed).await.unwrap();
        assert!(empty.complete);
        assert_eq!(std::fs::read(&path).unwrap(), committed);
        assert_eq!(calls.load(Ordering::SeqCst), 3);
        state.candle_ingestion.checkpoint(&id, empty.checkpoint, 100, true).unwrap();
        assert_eq!(state.candle_ingestion.snapshot()[0].state, RequestState::Completed);
        assert!(!crate::candle_store::period_reset::receiving(root_str, coordinate).unwrap());
        assert!(!staging.exists(), "cleanup is after Completed checkpoint and receipt settlement");
        crate::candle_provenance::verify(root_str, coordinate, &crate::candle_csv::read(&path).unwrap()).unwrap();
        assert!(chosen.proof_id == crate::candle_csv::read(&path).unwrap()[0].proof_id);
        // An old cursor without the new path's staging cannot buy another page.
        let mut old = resumed.clone();
        old.checkpoint.cursor = "old-pagewise-cursor".into();
        let error = ingest_one(&state, &old).await.unwrap_err();
        assert!(error.to_string().contains("staging prefix unverified"));
        assert_eq!(calls.load(Ordering::SeqCst), 3);
        // Preserve the two guards previously supplied by merge_write_kis.
        let maintenance = crate::candle_store::collection_gate::maintenance(root_str).unwrap();
        assert!(stage_page_and_commit(root_str, &id, &key, "005930", &first.source, &[], true).await.is_err());
        drop(maintenance);
        let excluded = IngestionKey { symbol:"008500".into(), ..key};
        assert!(stage_page_and_commit(root_str, &id, &excluded, "008500", &first.source, &[], true)
            .await.unwrap_err().to_string().contains("excluded"));
        assert_eq!(std::fs::read(&path).unwrap(), committed);
        let marker = path.with_extension("csv.recovery-conflict");
        std::fs::write(&marker, "synthetic isolation").unwrap();
        let allowed = IngestionKey { symbol:"005930".into(), ..excluded};
        assert_eq!(stage_page_and_commit(root_str, &id, &allowed, "005930", &first.source, &[], true)
            .await.unwrap(), 1);
        assert_eq!(crate::candle_csv::read(&path).unwrap(), vec![chosen]);
        assert_eq!(std::fs::read(&path).unwrap(), committed);
        assert_eq!(std::fs::read(&marker).unwrap(), b"synthetic isolation");
        server.abort();
        std::fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn paged_request_publishes_only_after_a_valid_terminal_page() {
        let (root, _service) = service("staging");
        let _ledger_owner = crate::series_ledger_store::test_owner(&root);
        let key = IngestionKey {
            asset: "index_kr".into(),
            market: "krx".into(),
            symbol: "001".into(),
            timeframe: "D".into(),

            physical_id: None,
            identity_map_revision: None,};
        let first = Candle::new(1_788_220_800, 10.0, 12.0, 9.0, 11.0, 1.0);
        let second = Candle::new(1_788_307_200, 11.0, 13.0, 10.0, 12.0, 2.0);
        let invalid = Candle::new(1_788_307_200, 11.0, 10.0, 9.0, 12.0, 2.0);
        let canonical = store_path(&root.to_string_lossy(), &key, "001").unwrap();
        assert_eq!(
            stage_page_and_commit(
                &root.to_string_lossy(),
                "request-1",
                &key,
                "001",
                "fixture",
                &[first],
                false,
            )
            .await
            .unwrap(),
            0 // staged bytes are not committed progress
        );
        assert!(!canonical.exists());
        assert!(stage_page_and_commit(
            &root.to_string_lossy(),
            "request-1",
            &key,
            "001",
            "fixture",
            &[invalid],
            true,
        )
        .await
        .is_err());
        assert!(!canonical.exists());
        assert_eq!(
            stage_page_and_commit(
                &root.to_string_lossy(),
                "request-1",
                &key,
                "001",
                "fixture",
                &[second],
                true,
            )
            .await
            .unwrap(),
            2
        );
        assert_eq!(read_csv(&canonical).unwrap(), vec![first, second]);
        assert!(!root.join("candle-ingestion/staging/request-1.csv").exists());
        let _ = std::fs::remove_dir_all(root);
    }

    #[tokio::test]
    async fn terminal_zero_row_seed_creates_no_empty_series() {
        let (root, _service) = service("provider-no-data");
        let _ledger_owner = crate::series_ledger_store::test_owner(&root);
        let key = IngestionKey {
            asset: "index_us".into(),
            market: "us".into(),
            symbol: "SPI@SPX".into(),
            timeframe: "D".into(),

            physical_id: None,
            identity_map_revision: None,};
        let canonical = store_path(&root.to_string_lossy(), &key, "SPI@SPX").unwrap();
        assert_eq!(
            stage_page_and_commit(
                &root.to_string_lossy(),
                "request-empty",
                &key,
                "SPI@SPX",
                "ls:t3518",
                &[],
                true,
            )
            .await
            .unwrap(),
            0
        );
        assert!(!canonical.exists());
        assert!(!root
            .join("candle-ingestion/staging/request-empty.csv")
            .exists());
        let typed: FetchOutcome<()> = FetchOutcome::NoData {
            proof: ProviderProof::default(),
            end_proof: EndProof::ProviderNoData {
                provider_code: "00000".into(),
            },
        };
        assert!(matches!(typed, FetchOutcome::NoData { .. }));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn provider_proof_keeps_exact_content_addressed_response() {
        let (root, _) = service("provider-proof");
        let raw = r#"{"rsp_cd":"00000","t8429OutBlock":{},"t8429OutBlock1":[]}"#;
        let hash = hex::encode(Sha256::digest(raw.as_bytes()));
        let mut proof = ProviderProof {
            provider: "ls".into(),
            endpoint_tr: "t8429".into(),
            response_hash: hash.clone(),
            raw_response: raw.into(),
            ..Default::default()
        };
        persist_provider_proof(&root.to_string_lossy(), "request-1", &mut proof).unwrap();
        assert_eq!(
            std::fs::read_to_string(root.join(&proof.raw_response_ref)).unwrap(),
            raw
        );
        let proof_path = std::fs::read_dir(root.join("candle-ingestion/provider-proofs"))
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        let original = std::fs::read(&proof_path).unwrap();
        proof.rows_written = 12;
        persist_provider_proof(&root.to_string_lossy(), "request-1", &mut proof).unwrap();
        assert_eq!(std::fs::read(&proof_path).unwrap(), original);
        assert_eq!(
            std::fs::read_dir(root.join("candle-ingestion/provider-proofs"))
                .unwrap()
                .count(),
            2
        );
        let stored: Value =
            serde_json::from_str(&std::fs::read_to_string(proof_path).unwrap()).unwrap();
        assert_eq!(stored["raw_response_ref"], proof.raw_response_ref);
        assert!(stored.get("raw_response").is_none());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn index_us_evidence_scope_is_exactly_the_approved_twenty_seven_rows() {
        let groups = [
            ("spx", "D", "SPI@SPX", 1usize),
            ("nasdaq", "D", "NAS@IXIC", 17usize),
            ("nasdaq", "W", "NAS@IXIC", 7usize),
            ("dji", "D", "DJI@DJI", 1usize),
            ("soxx", "D", "USI@SOXX", 1usize),
        ];
        assert_eq!(groups.iter().map(|item| item.3).sum::<usize>(), 27);
        for (logical, period, expected_symbol, expected_rows) in groups {
            let (symbol, targets) = approved_index_us_evidence_group(logical, period).unwrap();
            assert_eq!(symbol, expected_symbol);
            assert_eq!(targets.len(), expected_rows);
        }
        for rejected in [
            ("spx", "W"),
            ("nasdaq", "M"),
            ("dji", "W"),
            ("soxx", "W"),
            ("aapl", "D"),
        ] {
            assert!(approved_index_us_evidence_group(rejected.0, rejected.1).is_none());
        }
    }

    #[test]
    fn every_asset_registration_is_idempotent_and_request_sources_stay_distinct() {
        let (root, service) = service("registrations");
        crate::collection_targets::test_admit(&root, &["005930"], &["AAPL", "MSFT"]);
        let fixtures = [
            ("equity_kr", "krx", "005930", "D"),
            ("equity_us", "us", "AAPL", "D"),
            ("index_kr", "krx", "001", "D"),
            ("index_us", "us", "SPI@SPX", "D"),
            ("derivative_kr", "krx", "101V6000", "1m"),
            ("derivative_overseas", "cme", "NQU26", "1m"),
            ("bond_security", "krx", "KR2033022D33", "D"),
        ];
        for (asset, market, symbol, timeframe) in fixtures {
            let key = IngestionKey {
                asset: asset.into(),
                market: market.into(),
                symbol: symbol.into(),
                timeframe: timeframe.into(),

                physical_id: None,
                identity_map_revision: None,};
            let first = service.register(key.clone(), "user_registration").unwrap();
            let second = service.register(key, "user_registration").unwrap();
            assert!(!first.1, "{asset}");
            assert!(second.1, "{asset}");
            assert_eq!(first.0, second.0, "{asset}");
        }
        let unavailable = service
            .register(
                IngestionKey {
                    asset: "bond_yield_indicator".into(),
                    market: "kr".into(),
                    symbol: "KR_BOND_10Y".into(),
                    timeframe: "D".into(),

                    physical_id: None,
                    identity_map_revision: None,},
                "user_registration",
            )
            .unwrap_err();
        assert!(unavailable
            .to_string()
            .contains(BOND_YIELD_PROVIDER_UNAVAILABLE));
        let key = IngestionKey {
            asset: "equity_us".into(),
            market: "us".into(),
            symbol: "MSFT".into(),
            timeframe: "1m".into(),

            physical_id: None,
            identity_map_revision: None,};
        let miss = service
            .register(key.clone(), "consumer_store_miss")
            .unwrap();
        let user = service.register(key, "user_registration").unwrap();
        assert_ne!(miss.0, user.0);
        assert_eq!(
            service
                .snapshot()
                .into_iter()
                .filter(|request| request.key.symbol == "MSFT")
                .map(|request| request.request_source)
                .collect::<BTreeSet<_>>(),
            BTreeSet::from([
                "consumer_store_miss".to_string(),
                "user_registration".to_string(),
            ])
        );
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn e6_coverage_identity_deduplicates_request_provenance() {
        let (root, service) = service("coverage-dedup");
        let key = IngestionKey {
            asset: "bond_security".into(),
            market: "krx".into(),
            symbol: "KR2033022D33".into(),
            timeframe: "D".into(),

            physical_id: None,
            identity_map_revision: None,};
        service.register_seed_manifest().unwrap();
        service.register(key, "user_registration").unwrap();
        let matching = service
            .snapshot()
            .into_iter()
            .filter(|request| request.key.symbol == "KR2033022D33")
            .collect::<Vec<_>>();
        assert_eq!(matching.len(), 2);
        assert_eq!(
            matching
                .iter()
                .map(|request| canonical_coverage_key(request))
                .collect::<BTreeSet<_>>()
                .len(),
            1
        );
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn operator_control_scope_is_exact_and_cannot_select_internal_provenance() {
        assert!(validate_operator_scope(&ControlScope {
            all: true,
            ..ControlScope::default()
        })
        .is_ok());
        assert!(validate_operator_scope(&ControlScope {
            symbol: Some("005930".into()),
            ..ControlScope::default()
        })
        .is_ok());
        assert!(validate_operator_scope(&ControlScope::default()).is_err());
        assert!(validate_operator_scope(&ControlScope {
            asset: Some("equity_kr".into()),
            symbol: Some("005930".into()),
            ..ControlScope::default()
        })
        .is_err());
        assert!(validate_operator_scope(&ControlScope {
            request_source: Some("consumer_store_miss".into()),
            ..ControlScope::default()
        })
        .is_err());
        assert!(validate_operator_scope(&ControlScope {
            request_id: Some("unsafe/request".into()),
            ..ControlScope::default()
        })
        .is_err());
    }

    #[test]
    fn operator_control_body_accepts_one_partial_scope_coordinate() {
        let body: ControlBody = serde_json::from_value(json!({
            "scope": {"request_id": "ing-12345678-1"},
            "idempotency_key": "operator-smoke-1"
        }))
        .unwrap();
        assert_eq!(body.scope.request_id.as_deref(), Some("ing-12345678-1"));
        assert!(!body.scope.all);
        assert!(body.scope.asset.is_none());
        assert!(body.scope.symbol.is_none());
        assert!(validate_operator_scope(&body.scope).is_ok());
    }
    #[tokio::test]
    async fn w3c_merge_write_rejects_fresh_duplicates_before_wal_dedup() {
        let (root, _) = service("w3c-duplicates");
        let _owner = crate::series_ledger_store::test_owner(&root);
        let key = IngestionKey {asset:"index_us".into(),market:"us".into(),symbol:"SPI@SPX".into(),timeframe:"M".into(),
                physical_id: None,
                identity_map_revision: None,};
        let row=Candle::new(1_767_225_600,100.,125.,99.,120.,7.);
        let result=merge_write(root.to_str().unwrap(),&key,"SPI@SPX","ls:t3518",&[row,row]).await;
        assert!(result.is_err(), "fresh duplicate labels must be quarantined before dedup: {result:?}");
        assert!(!store_path(root.to_str().unwrap(),&key,"SPI@SPX").unwrap().exists());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn w3c_merge_write_respects_single_writer_exclusive() {
        let (root, _) = service("w3c-permit");
        let owner = crate::series_ledger_store::test_owner(&root);
        let lease=owner.try_exclusive(crate::series_ledger_store::ExclusivePurpose::ReconcileLegacy).unwrap();
        let key = IngestionKey {asset:"index_us".into(),market:"us".into(),symbol:"SPI@SPX".into(),timeframe:"M".into(),
                physical_id: None,
                identity_map_revision: None,};
        let row=Candle::new(1_767_225_600,100.,125.,99.,120.,7.);
        assert!(merge_write(root.to_str().unwrap(),&key,"SPI@SPX","ls:t3518",&[row]).await.is_err());
        assert!(!store_path(root.to_str().unwrap(),&key,"SPI@SPX").unwrap().exists());
        drop(lease);
        assert_eq!(merge_write(root.to_str().unwrap(),&key,"SPI@SPX","ls:t3518",&[row]).await.unwrap(),1);
        assert_eq!(crate::candle_csv::read(&store_path(root.to_str().unwrap(),&key,"SPI@SPX").unwrap()).unwrap()[0].candle,row);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn bt116_index_minute_schedule_windows_cover_kis_102_bar_limit_and_skip_weekends() {
        let at = |hour, minute| Utc.with_ymd_and_hms(2026, 9, 2, hour, minute, 0).unwrap();
        // 10:30 KST == 01:30 UTC. The first 1m window is due; 3m starts 13:30.
        assert_eq!(
            due_index_minute_slot("index_kr", "1m", at(1, 30)).as_deref(),
            Some("20260902@1030")
        );
        assert_eq!(due_index_minute_slot("index_kr", "1m", at(1, 29)), None);
        assert_eq!(due_index_minute_slot("index_kr", "3m", at(1, 30)), None);
        assert_eq!(
            due_index_minute_slot("index_kr", "3m", at(4, 30)).as_deref(),
            Some("20260902@1330")
        );
        // The 102-bar KIS window is 90 minutes apart, never overlapping the next
        // poll's start by more than the remaining window.
        let (_, kr_slots) = index_minute_schedule_slots("index_kr", "1m").unwrap();
        assert_eq!(kr_slots.len(), 5);
        assert!(kr_slots.windows(2).all(|pair| {
            let left = pair[0].0 * 60 + pair[0].1;
            let right = pair[1].0 * 60 + pair[1].1;
            (right - left) > 0 && (right - left) < 102
        }));
        // Longer domestic minutes confirm at 16:20 KST.
        for timeframe in ["5m", "10m", "15m", "30m", "60m", "120m", "240m"] {
            let (_, slots) = index_minute_schedule_slots("index_kr", timeframe).unwrap();
            assert_eq!(slots, [(16, 20)].as_slice(), "{timeframe}");
            assert_eq!(
                due_index_minute_slot("index_kr", timeframe, at(7, 20)).as_deref(),
                Some("20260902@1620"),
                "{timeframe}"
            );
            assert_eq!(due_index_minute_slot("index_kr", timeframe, at(7, 19)), None, "{timeframe}");
        }
        // 16:25 New York (20:25 UTC in EDT) matches the existing index_us daily slot.
        let et_close = Utc.with_ymd_and_hms(2026, 9, 2, 20, 25, 0).unwrap();
        for timeframe in INDEX_MINUTE_TIMEFRAMES {
            assert_eq!(
                due_index_minute_slot("index_us", timeframe, et_close).as_deref(),
                Some("20260902@1625"),
                "{timeframe}"
            );
        }
        assert_eq!(
            due_index_minute_slot("index_us", "1m", Utc.with_ymd_and_hms(2026, 9, 2, 20, 24, 0).unwrap()),
            None
        );
        // Saturday 2026-09-05 16:30 KST and Sunday have no demand.
        assert_eq!(
            due_index_minute_slot("index_kr", "1m", Utc.with_ymd_and_hms(2026, 9, 5, 7, 30, 0).unwrap()),
            None
        );
        assert_eq!(
            due_index_minute_slot("index_us", "1m", Utc.with_ymd_and_hms(2026, 9, 6, 20, 25, 0).unwrap()),
            None
        );
        // The same instant parsed through four offsets yields the same slot.
        let instants = [
            "2026-09-02T01:30:00+00:00",
            "2026-09-02T10:30:00+09:00",
            "2026-09-01T21:30:00-04:00",
            "2026-09-01T20:30:00-05:00",
        ];
        let slots: Vec<_> = instants
            .iter()
            .map(|instant| {
                due_index_minute_slot(
                    "index_kr",
                    "1m",
                    chrono::DateTime::parse_from_rfc3339(instant)
                        .unwrap()
                        .with_timezone(&Utc),
                )
            })
            .collect();
        assert_eq!(slots, vec![Some("20260902@1030".to_string()); 4]);
        // Other assets/timeframes are outside this policy.
        assert!(index_minute_schedule_slots("index_kr", "D").is_none());
        assert!(index_minute_schedule_slots("equity_kr", "1m").is_none());
    }

    #[test]
    fn bt116_promote_index_minute_schedules_advances_slots_idempotently_and_respects_pause() {
        let (root, service_kr) = service("bt116-promote");
        assert!(service_kr.register_seed_manifest().unwrap() > 0);
        let pause_path = root.join("candle-ingestion/collectors-paused.json");
        std::fs::create_dir_all(pause_path.parent().unwrap()).unwrap();
        std::fs::write(&pause_path, "{}").unwrap();
        let now = Utc.with_ymd_and_hms(2026, 9, 2, 1, 30, 0).unwrap();
        assert_eq!(service_kr.promote_index_minute_schedules(now).unwrap(), 0);
        assert_eq!(
            bt116_state_of(&service_kr, "index_kr", "1m", "001"),
            (RequestState::New, String::new())
        );
        assert!(service_kr
            .promotion_markers()
            .get("index_minute:index_kr:1m:001")
            .is_none());
        std::fs::remove_file(&pause_path).unwrap();
        // 3 domestic 1m requests + 9 NAS@IXIC minute requests are due.
        assert_eq!(service_kr.promote_index_minute_schedules(now).unwrap(), 12);
        assert_eq!(
            bt116_state_of(&service_kr, "index_kr", "1m", "001").0,
            RequestState::Queued
        );
        assert_eq!(
            service_kr.promotion_markers().get("index_minute:index_kr:1m:001"),
            Some(&"20260902@1030".to_string())
        );
        // Replaying the same slot must not re-queue or advance the marker.
        assert_eq!(service_kr.promote_index_minute_schedules(now).unwrap(), 0);
        {
            let mut ledger = service_kr.ledger.lock().unwrap();
            let request = ledger
                .requests
                .iter_mut()
                .find(|request| {
                    request.key.asset == "index_kr"
                        && request.key.timeframe == "1m"
                        && request.key.symbol == "001"
                })
                .unwrap();
            request.state = RequestState::Completed;
            request.checkpoint.cursor = "stale-kis-index:20260901".into();
        }
        // 12:00 KST advances only the completed request; the other two are
        // still queued from 10:30 and must keep their in-flight state.
        assert_eq!(
            service_kr
                .promote_index_minute_schedules(Utc.with_ymd_and_hms(2026, 9, 2, 3, 0, 0).unwrap())
                .unwrap(),
            1
        );
        let (state, cursor) = bt116_state_of(&service_kr, "index_kr", "1m", "001");
        assert_eq!(state, RequestState::Queued);
        assert!(cursor.is_empty());
        assert_eq!(
            service_kr.promotion_markers().get("index_minute:index_kr:1m:001"),
            Some(&"20260902@1200".to_string())
        );
        // 16:25 ET promotes the NAS@IXIC minute seed for the new ET date.
        let (root_us, service_us) = service("bt116-promote-us");
        assert!(service_us.register_seed_manifest().unwrap() > 0);
        assert_eq!(
            service_us
                .promote_index_minute_schedules(Utc.with_ymd_and_hms(2026, 9, 2, 20, 25, 0).unwrap())
                .unwrap(),
            9
        );
        assert_eq!(
            service_us
                .ledger
                .lock()
                .unwrap()
                .requests
                .iter()
                .find(|request| request.key.asset == "index_us" && request.key.timeframe == "1m")
                .unwrap()
                .state,
            RequestState::Queued
        );
        drop(root_us);
    }

    #[test]
    fn bt116_incremental_index_store_boundary_supports_seed_manifest_minute_series() {
        let (root, service) = service("bt116-minute-boundary");
        let request = IngestionRequest {
            request_id: "bt116-boundary".into(),
            key: IngestionKey {
                asset: "index_kr".into(),
                market: "krx".into(),
                symbol: "001".into(),
                timeframe: "5m".into(),
                physical_id: None,
                identity_map_revision: None,
            },
            source: "kis:FHKUP03500100,FHKUP03500200".into(),
            request_source: "seed_manifest".into(),
            seed_depth_days: 3650,
            required_start_ts: None,
            required_end_ts: None,
            resolver: None,
            state: RequestState::New,
            attempt: 0,
            progress_percent: 0,
            checkpoint: Checkpoint::default(),
            error: None,
            restarted_from: None,
            created_at: "2026-09-02T00:00:00Z".into(),
            updated_at: "2026-09-02T00:00:00Z".into(),
        };
        // An empty store must not report a boundary: the first run walks depth.
        assert_eq!(
            incremental_index_store_boundary(root.to_str().unwrap(), &request).unwrap(),
            None
        );
        let path = store_path(root.to_str().unwrap(), &request.key, "001").unwrap();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let last = 1_757_000_000;
        std::fs::write(&path, format!("{last},100,101,99,100,1\n")).unwrap();
        assert_eq!(
            incremental_index_store_boundary(root.to_str().unwrap(), &request).unwrap(),
            Some(last)
        );
        drop(service);
    }

    fn bt116_kis_index_minute_row(date: &str, time: &str) -> Value {
        json!({
            "stck_bsop_date": date,
            "stck_cntg_hour": time,
            "bstp_nmix_oprc": "100",
            "bstp_nmix_hgpr": "112",
            "bstp_nmix_lwpr": "99",
            "bstp_nmix_prpr": "110",
            "acml_vol": "7",
            "cntg_vol": "7",
        })
    }

    fn bt116_kis_index_minute_envelope(rows: &[Value]) -> Value {
        let raw = json!({"rt_cd":"0","output1":{"bstp_cls_code":"0001"},"output2":rows}).to_string();
        json!({
            "request": {"tr_id":"FHKUP03500200","query":{"FID_INPUT_ISCD":"0001"}},
            "response": serde_json::from_str::<Value>(&raw).unwrap(),
            "response_sha256": crate::candle_csv::sha(raw.as_bytes()),
            "raw_response": raw,
        })
    }

    /// The production worker keeps dispatching round-robin until the queue
    /// drains, so one dispatch call may intentionally pick another queued seed
    /// first. Claim exactly this promoted request with the same ledger
    /// transition the worker applies, then run the real provider/write path.
    fn bt116_claim_request(state: &EngineState, request_id: &str) -> IngestionRequest {
        let mut ledger = state.candle_ingestion.ledger.lock().unwrap();
        let index = ledger
            .requests
            .iter()
            .position(|request| request.request_id == request_id)
            .expect("promoted index minute request must exist");
        let request = &mut ledger.requests[index];
        assert_eq!(
            request.state,
            RequestState::Queued,
            "promotion must queue the request before it is claimed"
        );
        request.state = RequestState::Running;
        request.attempt += 1;
        request.updated_at = Utc::now().to_rfc3339();
        let claimed = request.clone();
        ledger.wake_pending = ledger
            .requests
            .iter()
            .any(|request| request.state == RequestState::Queued);
        claimed
    }

    /// Mirrors one worker iteration: claim, run the real provider/write path,
    /// persist the checkpoint, and then let a terminal message become the same
    /// non-resumable failure the worker records.
    async fn bt116_run_index_minute_slot(
        state: &EngineState,
        request_id: &str,
    ) -> (RequestState, Option<String>) {
        let request = bt116_claim_request(state, request_id);
        let outcome = ingest_one(state, &request).await.unwrap();
        let complete = outcome.complete && outcome.terminal_error.is_none();
        let progress = if complete { 100 } else { request.progress_percent };
        let mut request_state = state
            .candle_ingestion
            .checkpoint(
                &request.request_id,
                outcome.checkpoint.clone(),
                progress,
                complete,
            )
            .unwrap();
        if let Some(message) = outcome.terminal_error.clone() {
            state
                .candle_ingestion
                .fail(
                    &request.request_id,
                    "coverage_recheck",
                    "coverage_unattainable",
                    &message,
                    false,
                )
                .unwrap();
            request_state = RequestState::Failed;
        }
        (request_state, outcome.terminal_error)
    }

    fn bt116_seed_request_id(state: &EngineState, asset: &str, timeframe: &str, symbol: &str) -> String {
        state
            .candle_ingestion
            .snapshot()
            .into_iter()
            .find(|request| {
                request.request_source == "seed_manifest"
                    && request.key.asset == asset
                    && request.key.timeframe == timeframe
                    && request.key.symbol == symbol
            })
            .map(|request| request.request_id)
            .expect("seed manifest must register the requested index minute series")
    }

    #[tokio::test]
    async fn bt116_s2_kis_index_minute_forward_accumulation_and_benchmark_read() {
        let _worker_test = WORKER_TEST_LOCK.lock().await;
        use std::sync::atomic::AtomicUsize;

        // Slot 2 mixes an overlapping bar, new completed bars and a bar whose
        // interval is still forming at the real clock.
        let forming = (Utc::now() + chrono::Duration::minutes(10)).with_timezone(&Seoul);
        let forming_date = forming.format("%Y%m%d").to_string();
        let forming_time = forming.format("%H%M00").to_string();
        let scripts = vec![
            vec![
                bt116_kis_index_minute_row("20260902", "090000"),
                bt116_kis_index_minute_row("20260902", "090100"),
                bt116_kis_index_minute_row("20260902", "102900"),
            ],
            vec![
                bt116_kis_index_minute_row("20260902", "102900"),
                bt116_kis_index_minute_row("20260902", "103000"),
                bt116_kis_index_minute_row("20260902", "115900"),
                bt116_kis_index_minute_row(&forming_date, &forming_time),
            ],
        ];
        let scripts = Arc::new(Mutex::new(scripts.into_iter()));
        let kis_calls = Arc::new(AtomicUsize::new(0));
        let ls_calls = Arc::new(AtomicUsize::new(0));
        let kis_seen = kis_calls.clone();
        let ls_seen = ls_calls.clone();
        let app = axum::Router::new()
            .route(
                "/internal/candle-ingestion/domestic-index/:symbol",
                axum::routing::get(
                    move |AxumPath(symbol): AxumPath<String>,
                          axum::extract::Query(query): axum::extract::Query<BTreeMap<String, String>>| {
                        let seen = kis_seen.clone();
                        let scripts = scripts.clone();
                        async move {
                            seen.fetch_add(1, Ordering::SeqCst);
                            assert_eq!(symbol, "0001");
                            assert_eq!(query.get("period").map(String::as_str), Some("1m"));
                            assert_eq!(query.get("past").map(String::as_str), Some("Y"));
                            assert_eq!(query.len(), 2, "{query:?}");
                            let rows = scripts
                                .lock()
                                .unwrap()
                                .next()
                                .expect("unscripted KIS index minute page");
                            Json(bt116_kis_index_minute_envelope(&rows))
                        }
                    },
                ),
            )
            .route(
                "/v2/execute",
                axum::routing::post(move || {
                    let seen = ls_seen.clone();
                    async move {
                        seen.fetch_add(1, Ordering::SeqCst);
                        Json(json!({}))
                    }
                }),
            );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let (root, service) = service("bt116-s2-forward");
        let _owner = crate::series_ledger_store::test_owner(&root);
        let calendar = root.join("shared/market-calendar/market-ledger.json");
        std::fs::create_dir_all(calendar.parent().unwrap()).unwrap();
        std::fs::write(&calendar, "authority").unwrap();
        assert!(service.register_seed_manifest().unwrap() > 0);
        let mut engine = offline_engine(
            &root,
            service,
            crate::ls_rest::LsAuth::test_fixture_at(&format!("http://{addr}")),
        );
        engine.gateway_internal_url = format!("http://{addr}");
        let state = Arc::new(engine);
        let at = |hour, minute| Utc.with_ymd_and_hms(2026, 9, 2, hour, minute, 0).unwrap();
        let request_id = bt116_seed_request_id(&state, "index_kr", "1m", "001");
        let path = root.join("candle-store/index/krx/1m/001.csv");
        let kst = |hour, minute| Seoul.with_ymd_and_hms(2026, 9, 2, hour, minute, 0).unwrap().timestamp();

        // Slot 1 (10:30 KST): 3 domestic 1m + 9 NAS@IXIC minute seeds are due.
        assert_eq!(state.candle_ingestion.promote_index_minute_schedules(at(1, 30)).unwrap(), 12);
        assert_eq!(
            bt116_state_of(&state.candle_ingestion, "index_kr", "1m", "001"),
            (RequestState::Queued, String::new())
        );
        let (first_state, first_terminal) = bt116_run_index_minute_slot(&state, &request_id).await;
        assert_eq!(first_terminal, None);
        assert_eq!(first_state, RequestState::Completed);
        assert_eq!(
            bt116_state_of(&state.candle_ingestion, "index_kr", "1m", "001").0,
            RequestState::Completed
        );
        assert_eq!(
            crate::candle_csv::read(&path)
                .unwrap()
                .iter()
                .map(|row| row.candle.ts)
                .collect::<Vec<_>>(),
            vec![kst(9, 0), kst(9, 1), kst(10, 29)]
        );

        // Slot 2 (12:00 KST): only the completed 1m request is re-promoted and
        // its provider cursor is reset for the next non-contiguous window.
        {
            let mut ledger = state.candle_ingestion.ledger.lock().unwrap();
            let request = ledger
                .requests
                .iter_mut()
                .find(|request| request.request_id == request_id)
                .unwrap();
            request.checkpoint.cursor = "stale-kis-index:20260902".into();
        }
        assert_eq!(state.candle_ingestion.promote_index_minute_schedules(at(3, 0)).unwrap(), 1);
        assert_eq!(
            bt116_state_of(&state.candle_ingestion, "index_kr", "1m", "001"),
            (RequestState::Queued, String::new())
        );
        let (second_state, second_terminal) = bt116_run_index_minute_slot(&state, &request_id).await;
        assert_eq!(second_terminal, None);
        assert_eq!(second_state, RequestState::Completed);

        let stored: Vec<_> = crate::candle_csv::read(&path)
            .unwrap()
            .iter()
            .map(|row| row.candle)
            .collect();
        let candle = |ts| Candle::new(ts, 100., 112., 99., 110., 7.);
        assert_eq!(
            stored,
            vec![
                candle(kst(9, 0)),
                candle(kst(9, 1)),
                candle(kst(10, 29)),
                candle(kst(10, 30)),
                candle(kst(11, 59)),
            ],
            "overlap deduplicated, new bars appended in ascending order"
        );
        assert!(
            !stored.iter().any(|row| row.ts == forming.timestamp()),
            "the still-forming bar must never be stored: {forming_date} {forming_time}"
        );

        // The real consumer reads exactly the accumulated completed bars.
        let cache = crate::historical_reader::HistoricalCandleCache::new();
        let read = crate::benchmark_store::read(
            &cache,
            root.to_str().unwrap(),
            "krx",
            "1m",
            "kospi",
        )
        .unwrap();
        assert_eq!(read, stored);

        assert_eq!(kis_calls.load(Ordering::SeqCst), 2);
        assert_eq!(ls_calls.load(Ordering::SeqCst), 0, "LS t3518 sends");
        server.abort();
    }

    #[tokio::test]
    async fn bt116_s2_kis_index_minute_pause_and_transient_failure_preserve_history() {
        let _worker_test = WORKER_TEST_LOCK.lock().await;
        use std::sync::atomic::AtomicUsize;

        // Call 1 stores two past bars, call 2 returns a transient HTTP 503 and
        // call 3 appends two new completed bars.
        let scripts = vec![
            Some(vec![
                bt116_kis_index_minute_row("20260902", "090000"),
                bt116_kis_index_minute_row("20260902", "090100"),
            ]),
            None,
            Some(vec![
                bt116_kis_index_minute_row("20260902", "103000"),
                bt116_kis_index_minute_row("20260902", "115900"),
            ]),
        ];
        let scripts = Arc::new(Mutex::new(scripts.into_iter()));
        let kis_calls = Arc::new(AtomicUsize::new(0));
        let kis_seen = kis_calls.clone();
        let app = axum::Router::new().route(
            "/internal/candle-ingestion/domestic-index/:symbol",
            axum::routing::get(
                move |AxumPath(symbol): AxumPath<String>,
                      axum::extract::Query(query): axum::extract::Query<BTreeMap<String, String>>| {
                    let seen = kis_seen.clone();
                    let scripts = scripts.clone();
                    async move {
                        seen.fetch_add(1, Ordering::SeqCst);
                        assert_eq!(symbol, "0001");
                        assert_eq!(query.get("period").map(String::as_str), Some("1m"));
                        assert_eq!(query.get("past").map(String::as_str), Some("Y"));
                        match scripts.lock().unwrap().next().expect("unscripted KIS index minute page") {
                            Some(rows) => (StatusCode::OK, Json(bt116_kis_index_minute_envelope(&rows))),
                            None => (
                                StatusCode::SERVICE_UNAVAILABLE,
                                Json(json!({"error": "provider unavailable"})),
                            ),
                        }
                    }
                },
            ),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let (root, service) = service("bt116-s2-transient");
        let _owner = crate::series_ledger_store::test_owner(&root);
        let calendar = root.join("shared/market-calendar/market-ledger.json");
        std::fs::create_dir_all(calendar.parent().unwrap()).unwrap();
        std::fs::write(&calendar, "authority").unwrap();
        assert!(service.register_seed_manifest().unwrap() > 0);
        let mut engine = offline_engine(
            &root,
            service,
            crate::ls_rest::LsAuth::test_fixture_at("http://127.0.0.1:1"),
        );
        engine.gateway_internal_url = format!("http://{addr}");
        let state = Arc::new(engine);
        let at = |hour, minute| Utc.with_ymd_and_hms(2026, 9, 2, hour, minute, 0).unwrap();
        let request_id = bt116_seed_request_id(&state, "index_kr", "1m", "001");
        let path = root.join("candle-store/index/krx/1m/001.csv");
        let kst = |hour, minute| Seoul.with_ymd_and_hms(2026, 9, 2, hour, minute, 0).unwrap().timestamp();
        let stored_ts = || {
            crate::candle_csv::read(&path)
                .unwrap()
                .iter()
                .map(|row| row.candle.ts)
                .collect::<Vec<_>>()
        };

        // Slot 1 (10:30 KST) stores the two historical bars.
        assert_eq!(state.candle_ingestion.promote_index_minute_schedules(at(1, 30)).unwrap(), 12);
        let (first_state, first_terminal) = bt116_run_index_minute_slot(&state, &request_id).await;
        assert_eq!(first_terminal, None);
        assert_eq!(first_state, RequestState::Completed);
        assert_eq!(stored_ts(), vec![kst(9, 0), kst(9, 1)]);
        let saved = std::fs::read(&path).unwrap();

        // Pause (D511): no promotion, no marker, no provider call, no data loss.
        let pause_path = root.join("candle-ingestion/collectors-paused.json");
        std::fs::create_dir_all(pause_path.parent().unwrap()).unwrap();
        std::fs::write(&pause_path, "{\"paused\": true}").unwrap();
        assert_eq!(
            state
                .candle_ingestion
                .promote_index_minute_schedules(at(3, 0))
                .unwrap(),
            0
        );
        assert_eq!(
            state
                .candle_ingestion
                .promotion_markers()
                .get("index_minute:index_kr:1m:001")
                .cloned(),
            Some("20260902@1030".to_string())
        );
        assert_eq!(
            bt116_state_of(&state.candle_ingestion, "index_kr", "1m", "001").0,
            RequestState::Completed
        );
        assert_eq!(kis_calls.load(Ordering::SeqCst), 1);
        assert_eq!(std::fs::read(&path).unwrap(), saved);
        std::fs::remove_file(&pause_path).unwrap();

        // Slot 2 (12:00 KST): the provider answers HTTP 503. The request keeps
        // its resumable failure and the two stored bars stay byte-identical.
        assert_eq!(state.candle_ingestion.promote_index_minute_schedules(at(3, 0)).unwrap(), 1);
        let request = bt116_claim_request(&state, &request_id);
        let error = ingest_one(&state, &request)
            .await
            .expect_err("HTTP 503 must not complete the request");
        record_ingestion_failure(&state.candle_ingestion, &request.request_id, &error).unwrap();
        let failed = state
            .candle_ingestion
            .snapshot()
            .into_iter()
            .find(|request| request.request_id == request_id)
            .unwrap();
        assert_eq!(failed.state, RequestState::Failed);
        let failure = failed.error.expect("transient failure must be recorded");
        assert!(failure.resumable, "{failure:?}");
        assert_eq!(kis_calls.load(Ordering::SeqCst), 2);
        assert_eq!(std::fs::read(&path).unwrap(), saved);

        // Next slot (13:30 KST) re-promotes the resumable failure from scratch;
        // the three domestic 3m seeds also reach their first slot in the same
        // promotion wave, so four requests are queued.
        assert_eq!(state.candle_ingestion.promote_index_minute_schedules(at(4, 30)).unwrap(), 4);
        assert_eq!(
            bt116_state_of(&state.candle_ingestion, "index_kr", "1m", "001"),
            (RequestState::Queued, String::new())
        );
        let (third_state, third_terminal) = bt116_run_index_minute_slot(&state, &request_id).await;
        assert_eq!(third_terminal, None);
        assert_eq!(third_state, RequestState::Completed);
        assert_eq!(
            stored_ts(),
            vec![kst(9, 0), kst(9, 1), kst(10, 30), kst(11, 59)]
        );

        let cache = crate::historical_reader::HistoricalCandleCache::new();
        let read = crate::benchmark_store::read(
            &cache,
            root.to_str().unwrap(),
            "krx",
            "1m",
            "kospi",
        )
        .unwrap();
        assert_eq!(read.len(), 4);
        assert_eq!(
            read.iter().map(|candle| candle.ts).collect::<Vec<_>>(),
            vec![kst(9, 0), kst(9, 1), kst(10, 30), kst(11, 59)]
        );
        assert_eq!(kis_calls.load(Ordering::SeqCst), 3);
        server.abort();
    }


    fn bt124_index_key() -> IngestionKey {
        IngestionKey {
            asset: "index_kr".into(), market: "krx".into(), symbol: "001".into(),
            timeframe: "D".into(), physical_id: None, identity_map_revision: None,
        }
    }

    fn bt124_threads_for(path: &Path) -> Vec<std::thread::ThreadId> {
        CANONICAL_READ_THREADS.lock().unwrap().iter()
            .filter(|(p, _)| p == path).map(|(_, tid)| *tid).collect()
    }

    async fn bt124_completed_index_request(
        service: &CandleIngestionService,
        key: IngestionKey,
        end: i64,
        source: &str,
    ) -> String {
        let (id, _) = service.register_required(key, source, None, Some(end)).unwrap();
        let scope = ControlScope { request_id: Some(id.clone()), ..ControlScope::default() };
        service.start(&scope).unwrap();
        service.dispatch_next().unwrap().unwrap();
        service.checkpoint(&id, Checkpoint {
            cursor: "bt124-cursor".into(), rows_written: 7, ..Checkpoint::default()
        }, 100, true).unwrap();
        id
    }

    #[tokio::test(flavor = "current_thread")]
    async fn bt124_async_canonical_reads_run_off_tokio_runtime_thread() {
        let _worker_test = WORKER_TEST_LOCK.lock().await;
        let runtime_tid = std::thread::current().id();
        let (root, service) = service("bt124-threads");
        let _owner = crate::series_ledger_store::test_owner(&root);
        let root_str = root.to_str().unwrap().to_string();
        crate::collection_targets::test_admit(&root, &["005930"], &[]);
        crate::provider_bad_rows::tests::initialize(&root_str);

        // stage_page_and_commit: incomplete page (:2302 path) then terminal page (:2252 readable).
        let key = IngestionKey { asset: "equity_kr".into(), market: "krx".into(), symbol: "005930".into(),
            timeframe: "W".into(), physical_id: None, identity_map_revision: None };
        let candle = Candle::new(integrity_date_timestamp("20030102").unwrap(), 140., 150., 130., 145., 10.);
        let raw = json!({"rt_cd":"0","output2":[{
            "stck_bsop_date":"20030102","stck_oprc":"140","stck_hgpr":"150","stck_lwpr":"130","stck_clpr":"145","acml_vol":"10"}]}).to_string();
        for complete in [false, true] {
            crate::candle_provenance::scope(async {
                crate::candle_provenance::capture(ProviderProof {
                    provider: "kis".into(), endpoint_tr: "FHKST03010100".into(),
                    response_hash: crate::candle_csv::sha(raw.as_bytes()), raw_response: raw.clone(),
                    response_at: Utc::now().to_rfc3339(), http_status: 200, ..Default::default() });
                stage_page_and_commit(&root_str, "bt124-stage", &key, "005930", "kis:FHKST03010100",
                    if complete { &[] } else { std::slice::from_ref(&candle) }, complete).await.unwrap();
            }).await;
        }
        let canonical = std::fs::canonicalize(&root).unwrap().join("candle-store/krx/W/005930.csv");
        let stage_threads = bt124_threads_for(&canonical);
        assert!(stage_threads.len() >= 2, "{stage_threads:?}");
        assert!(stage_threads.iter().all(|tid| *tid != runtime_tid));

        // status_handler + incremental boundary on an index request.
        let (index_id, _) = service
            .register_required(bt124_index_key(), "consumer_store_miss", None, Some(1_757_000_000)).unwrap();
        let index_request = service.snapshot().into_iter().find(|r| r.request_id == index_id).unwrap();
        let index_path = store_path(&root_str, &index_request.key, "001").unwrap();
        // Completed request whose range the store_miss handler will widen, so
        // register_required_inner really runs coverage_audit.
        let mut widened_key = bt124_index_key();
        widened_key.symbol = "002".into();
        let widened_end = 1_757_000_000;
        let widened_id = bt124_completed_index_request(&service, widened_key.clone(), widened_end, "consumer_store_miss").await;
        let widened_path = store_path(&root_str, &widened_key, "002").unwrap();
        let state = Arc::new(offline_engine(&root, service, crate::ls_rest::LsAuth::test_fixture_at("http://127.0.0.1:1")));
        let Json(_) = status_handler(State(state.clone())).await;
        let after_status = bt124_threads_for(&index_path);
        assert!(!after_status.is_empty());
        assert_eq!(incremental_index_store_boundary_async(&root_str, &index_request).await.unwrap(), None);
        let after_boundary = bt124_threads_for(&index_path);
        assert!(after_boundary.len() > after_status.len());
        assert!(after_boundary.iter().all(|tid| *tid != runtime_tid));

        // store_miss_handler -> register_required_inner -> coverage_audit.
        let before_miss = bt124_threads_for(&widened_path).len();
        let miss: StoreMissBody = serde_json::from_value(json!({
            "key": {"asset": "index_kr", "market": "krx", "symbol": "002", "timeframe": "D"},
            "required_end_ts": widened_end + 7 * 86_400,
        })).unwrap();
        let (status, _) = store_miss_handler(State(state.clone()), Json(miss)).await.unwrap();
        assert_eq!(status, StatusCode::ACCEPTED);
        let miss_threads = bt124_threads_for(&widened_path);
        assert!(miss_threads.len() > before_miss, "coverage_audit did not run: {widened_id}");
        assert!(miss_threads.iter().all(|tid| *tid != runtime_tid));
    }

    #[tokio::test]
    async fn bt124_coverage_audit_propagates_corruption_instead_of_empty_store() {
        let _worker_test = WORKER_TEST_LOCK.lock().await;
        let (root, service) = service("bt124-corrupt");
        let root_str = root.to_str().unwrap().to_string();
        let old_end = 1_757_000_000;
        let id = bt124_completed_index_request(&service, bt124_index_key(), old_end, "consumer_store_miss").await;
        let request = service.snapshot().into_iter().find(|r| r.request_id == id).unwrap();

        // a. Missing file is an empty store, not an error.
        let audit = coverage_audit(&root_str, &request).unwrap();
        assert_eq!((audit.rows, audit.target_satisfied), (0, false));

        // Corrupt the canonical file.
        let path = store_path(&root_str, &request.key, "001").unwrap();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "not-a-valid-row\n").unwrap();
        assert!(crate::candle_csv::read(&path).is_err());

        // b/d. audit and incremental boundary surface the error.
        assert!(coverage_audit(&root_str, &request).is_err());
        assert!(incremental_index_store_boundary(&root_str, &request).is_err());
        let mut consumer = request.clone();
        consumer.request_source = "consumer_store_miss".into();
        assert!(incremental_index_store_boundary(&root_str, &consumer).is_err());

        // c. register_required keeps Completed and the cursor.
        assert!(service.register_required(bt124_index_key(), "consumer_store_miss", None, Some(old_end + 7 * 86_400)).is_err());
        let kept = service.snapshot().into_iter().find(|r| r.request_id == id).unwrap();
        assert_eq!(kept.state, RequestState::Completed);
        assert_eq!(kept.checkpoint.cursor, "bt124-cursor");

        // e. status_handler reports unavailable and keeps the checkpoint.
        let state = Arc::new(offline_engine(&root, service, crate::ls_rest::LsAuth::test_fixture_at("http://127.0.0.1:1")));
        let Json(status) = status_handler(State(state.clone())).await;
        let entry = &status["coverage"][&id];
        assert_eq!(entry["status"], "unavailable");
        assert!(!entry["audit_error"].as_str().unwrap().is_empty());
        assert!(entry["rows"].is_null());
        assert!(status["coverage_audit_errors"][&id].is_string());
        assert_eq!(status["asset_classes"]["index_kr"]["audit_error_count"], 1);
        let reported = status["requests"].as_array().unwrap().iter().find(|r| r["request_id"] == id.as_str()).unwrap();
        assert_eq!(reported["checkpoint"]["rows_written"], 7);
    }

    #[tokio::test]
    async fn bt124_ingest_one_does_not_call_provider_when_coverage_audit_fails() {
        let _worker_test = WORKER_TEST_LOCK.lock().await;
        let hits = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let counter = hits.clone();
        let server = tokio::spawn(async move {
            loop {
                if listener.accept().await.is_ok() {
                    counter.fetch_add(1, Ordering::SeqCst);
                }
            }
        });
        let (root, service) = service("bt124-ingest-one");
        let _owner = crate::series_ledger_store::test_owner(&root);
        let root_str = root.to_str().unwrap().to_string();
        let (id, _) = service.register_required(bt124_index_key(), "consumer_store_miss", None, Some(1_757_000_000)).unwrap();
        let request = service.snapshot().into_iter().find(|r| r.request_id == id).unwrap();
        let path = store_path(&root_str, &request.key, "001").unwrap();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "not-a-valid-row\n").unwrap();
        let mut engine = offline_engine(&root, service, crate::ls_rest::LsAuth::test_fixture_at(&url));
        engine.gateway_internal_url = url;
        let state = Arc::new(engine);
        let error = ingest_one(&state, &request).await.unwrap_err();
        let message = format!("{error:#}");
        assert!(!message.contains("OwnerMismatch"), "{message}");
        let expected = crate::candle_csv::read(&path).unwrap_err().to_string();
        assert!(message.contains(&expected), "{message} vs {expected}");
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert_eq!(hits.load(Ordering::SeqCst), 0, "provider must not be called");
        server.abort();
    }

    fn d545_tree_snapshot(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
        fn walk(base: &Path, dir: &Path, out: &mut BTreeMap<PathBuf, Vec<u8>>) {
            for entry in std::fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    walk(base, &path, out);
                } else {
                    let relative = path.strip_prefix(base).unwrap().to_path_buf();
                    out.insert(relative, std::fs::read(&path).unwrap());
                }
            }
        }
        let mut out = BTreeMap::new();
        walk(root, root, &mut out);
        out
    }

    fn d545_fixture_ts(date: &str, label: &str) -> i64 {
        crate::us_session::local_yyyymmdd_hhmmss_to_epoch(date, label)
    }

    fn d545_commit_rows(
        root: &str,
        coordinate: &str,
        timeframe: &str,
        candles: &[Candle],
        provider: &str,
        endpoint_tr: &str,
    ) {
        let raw = format!("{{\"rsp_cd\":\"00000\",\"fixture\":\"D545 {coordinate}\"}}");
        let rows = crate::candle_provenance::attribute_with(
            root,
            coordinate,
            candles,
            timeframe,
            vec![ProviderProof {
                provider: provider.into(),
                endpoint_tr: endpoint_tr.into(),
                request_date_start: "20261214".into(),
                request_date_end: "20261214".into(),
                request_hash: crate::candle_csv::sha(
                    format!("d545-fixture:{coordinate}").as_bytes(),
                ),
                raw_response: raw.clone(),
                response_hash: crate::candle_csv::sha(raw.as_bytes()),
                response_at: "2026-12-15T00:00:00Z".into(),
                http_status: 200,
                end_proof: Some(EndProof::TrContN),
                ..Default::default()
            }],
        )
        .unwrap();
        let path = Path::new(root).join(coordinate);
        let runtime = tokio::runtime::Builder::new_current_thread().build().unwrap();
        runtime.block_on(async {
            let permit = crate::series_ledger_store::runtime_write(root).unwrap();
            let lock = crate::backfill_util::file_lock(&path);
            let _guard = lock.lock().await;
            crate::candle_wal::merge_runtime(
                &permit,
                root,
                &path,
                rows,
                timeframe,
                crate::candle_wal::MergeMode::Upsert,
            )
            .unwrap();
        });
    }

    fn d545_target_candles(date: &str, labels: &[&str]) -> Vec<Candle> {
        labels
            .iter()
            .map(|label| Candle::new(d545_fixture_ts(date, label), 100., 101., 99., 100., 10.))
            .collect()
    }

    fn d545_seed_standard_targets_and_unrelated(root: &str) {
        for (timeframe, labels) in [
            ("1m", &["155900", "160000", "160100", "160200"][..]),
            ("5m", &["155500", "160000", "160500", "161000"][..]),
            ("240m", &["120000", "160000", "200000"][..]),
        ] {
            let coordinate = format!("candle-store/index/us/{timeframe}/NAS@IXIC.csv");
            let candles = d545_target_candles("20261214", labels);
            d545_commit_rows(root, &coordinate, timeframe, &candles, "ls", "t3518");
        }
        let daily_ts = chrono::NaiveDate::from_ymd_opt(2026, 12, 14)
            .unwrap()
            .and_hms_opt(0, 0, 0)
            .unwrap()
            .and_utc()
            .timestamp();
        d545_commit_rows(
            root,
            "candle-store/index/us/D/NAS@IXIC.csv",
            "D",
            &[Candle::new(daily_ts, 100., 101., 99., 100., 10.)],
            "ls",
            "t8451",
        );
        let krx_ts = chrono::DateTime::parse_from_rfc3339("2026-12-14T09:01:00+09:00")
            .unwrap()
            .timestamp();
        d545_commit_rows(
            root,
            "candle-store/index/krx/1m/001.csv",
            "1m",
            &[Candle::new(krx_ts, 100., 101., 99., 100., 10.)],
            "kis",
            "FHKUP03500200",
        );
    }

    #[test]
    fn bt116_d545_cleanup_replaces_ixic_minute_via_wal_and_passes_restart_recovery() {
        let (_fixture, owner, root) = crate::series_ledger_store::test_empty_physical_store();
        let root_path = Path::new(&root);
        d545_seed_standard_targets_and_unrelated(&root);
        let unrelated = [
            "candle-store/index/us/D/NAS@IXIC.csv",
            "candle-store/index/krx/1m/001.csv",
        ];
        let before = d545_tree_snapshot(root_path);

        let dry = plan_us_index_after_hours_cleanup(root_path).unwrap();
        assert_eq!(dry["mode"], "dry-run");
        assert_eq!(dry["total_removed"], 5);
        assert_eq!(dry["files_to_update"], 3);
        let dry_targets = dry["targets"].as_array().unwrap();
        assert_eq!(dry_targets.len(), 9);
        assert_eq!(
            dry_targets
                .iter()
                .filter(|target| target["status"] == "missing")
                .count(),
            6
        );
        for target in dry_targets {
            if target["status"] != "missing" {
                let kept = target["kept_rows"].as_u64().unwrap();
                let before_rows = target["before_rows"].as_u64().unwrap();
                assert!(kept > 0);
                assert!(kept * 2 >= before_rows);
            }
        }
        assert_eq!(d545_tree_snapshot(root_path), before, "dry-run must not write");

        let backup = crate::test_temp::TestTempDir::new("bt116-d545-backup");
        let backup_dir = backup.join("apply");
        let applied = apply_us_index_after_hours_cleanup(root_path, &backup_dir).unwrap();
        assert_eq!(applied["mode"], "apply");
        assert_eq!(applied["total_removed"], 5);
        assert_eq!(applied["files_updated"], 3);
        let calendar_windows = crate::index_minute_session::regular_session_window_map(&root, "us");

        let expected = [
            ("1m", "candle-store/index/us/1m/NAS@IXIC.csv", 4usize, 2usize),
            ("5m", "candle-store/index/us/5m/NAS@IXIC.csv", 4usize, 2usize),
            ("240m", "candle-store/index/us/240m/NAS@IXIC.csv", 3usize, 2usize),
        ];
        for (timeframe, coordinate, before_rows, kept_rows) in expected {
            let before_bytes = before[Path::new(coordinate)].clone();
            let backup_dir_tf = backup_dir.join(timeframe);
            let original_backup = std::fs::read(backup_dir_tf.join("original.csv")).unwrap();
            assert_eq!(original_backup, before_bytes, "{timeframe} original backup");
            let manifest: Value = serde_json::from_slice(
                &std::fs::read(backup_dir_tf.join("manifest.json")).unwrap(),
            )
            .unwrap();
            assert_eq!(manifest["coordinate"], coordinate);
            assert_eq!(manifest["timeframe"], timeframe);
            assert_eq!(manifest["before_rows"], before_rows);
            assert_eq!(manifest["kept_rows"], kept_rows);
            assert_eq!(manifest["removed_rows"], before_rows - kept_rows);
            assert_eq!(
                manifest["before_sha256"],
                crate::candle_csv::sha(&before_bytes)
            );
            let current_bytes = std::fs::read(root_path.join(coordinate)).unwrap();
            assert_eq!(
                manifest["after_sha256"],
                crate::candle_csv::sha(&current_bytes)
            );
            let original_text = String::from_utf8(before_bytes).unwrap();
            let expected_removed = original_text
                .lines()
                .map(crate::candle_csv::Row::parse)
                .collect::<Result<Vec<_>>>()
                .unwrap()
                .into_iter()
                .filter(|row| {
                    let minutes = crate::index_minute_session::timeframe_minutes(timeframe).unwrap();
                    !crate::index_minute_session::is_regular_index_minute_bar_with_calendar(
                        "us",
                        minutes,
                        row.candle.ts,
                        &calendar_windows,
                    )
                })
                .map(|row| row.encode())
                .collect::<String>();
            assert_eq!(
                std::fs::read_to_string(backup_dir_tf.join("removed.csv")).unwrap(),
                expected_removed,
                "{timeframe} removed rows"
            );
            let path = root_path.join(coordinate);
            crate::candle_wal::check_readable(&path).unwrap();
            assert!(crate::candle_wal::is_committed(&root, coordinate).unwrap());
            let stored = crate::candle_csv::read(&path).unwrap();
            assert_eq!(stored.len(), kept_rows);
            let minutes = crate::index_minute_session::timeframe_minutes(timeframe).unwrap();
            assert!(stored.iter().all(|row| {
                crate::index_minute_session::is_regular_index_minute_bar_with_calendar(
                    "us",
                    minutes,
                    row.candle.ts,
                    &calendar_windows,
                )
            }));
        }
        for coordinate in unrelated {
            assert_eq!(
                std::fs::read(root_path.join(coordinate)).unwrap(),
                before[Path::new(coordinate)],
                "{coordinate} must stay byte-identical"
            );
        }

        drop(owner);
        let restart = crate::series_ledger_store::test_recover_physical_store(&root);
        assert_eq!(restart.recovery_status()["pending_count"], 0);
        let startup = crate::series_ledger_store::Startup {
            owner: Some(restart.clone()),
            error: None,
        };
        assert_eq!(startup.readiness()["ready"], true);
        for coordinate in [
            "candle-store/index/us/1m/NAS@IXIC.csv",
            "candle-store/index/us/5m/NAS@IXIC.csv",
            "candle-store/index/us/240m/NAS@IXIC.csv",
            "candle-store/index/us/D/NAS@IXIC.csv",
            "candle-store/index/krx/1m/001.csv",
        ] {
            let path = root_path.join(coordinate);
            crate::candle_wal::check_readable(&path).unwrap();
            crate::candle_csv::read(&path).unwrap();
        }

        let wal_before = d545_tree_snapshot(&root_path.join("candle-ingestion/wal"));
        let again = apply_us_index_after_hours_cleanup(root_path, &backup_dir).unwrap();
        assert_eq!(again["files_updated"], 0);
        assert_eq!(again["total_removed"], 0);
        let wal_after = d545_tree_snapshot(&root_path.join("candle-ingestion/wal"));
        assert_eq!(wal_before, wal_after, "idempotent apply must not write WAL");
    }

    #[test]
    fn bt116_d545_cleanup_early_close_boundary_overrides_keep_overlapping_bars_and_recover() {
        let (_fixture, owner, root) = crate::series_ledger_store::test_empty_physical_store();
        let root_path = Path::new(&root);
        let calendar = root_path.join("shared/market-calendar/market-ledger.json");
        std::fs::create_dir_all(calendar.parent().unwrap()).unwrap();
        let ledger = json!({
            "schema_version": 2,
            "writer_revision": "n14-holiday-observation-writer-v1",
            "generated_at": "2026-11-27T00:00:00Z",
            "entries": [{
                "basis": "confirmed",
                "market": "us",
                "venue": "regular",
                "date": "20261127",
                "state": "confirmed_open",
                "source": "fixture:early-close",
                "proof": {
                    "proof_id": "fixture",
                    "kind": "fixture_early_close",
                    "provider_record_refs": [],
                    "raw_response_refs": [],
                    "request_hashes": [],
                    "response_hashes": [],
                    "end_proofs": [],
                    "source_refs": [],
                    "source_row_hashes": []
                },
                "boundary_overrides": {
                    "suppressed_windows": [],
                    "timezone": "America/New_York",
                    "windows": [{
                        "window_code": "regular",
                        "start": "09:30:00",
                        "end": "13:00:00"
                    }],
                    "candle_slot_contract_sha256": "fixture",
                    "boundary_proof_id": "fixture"
                }
            }]
        });
        std::fs::write(&calendar, serde_json::to_string(&ledger).unwrap()).unwrap();
        for (timeframe, labels) in [
            ("1m", &["093000", "093100", "130000", "130100"][..]),
            ("5m", &["125500", "130000", "130500"][..]),
            ("120m", &["140000", "160000"][..]),
            ("240m", &["160000", "200000"][..]),
        ] {
            let coordinate = format!("candle-store/index/us/{timeframe}/NAS@IXIC.csv");
            let candles = d545_target_candles("20261127", labels);
            d545_commit_rows(&root, &coordinate, timeframe, &candles, "ls", "t3518");
        }

        let dry = plan_us_index_after_hours_cleanup(root_path).unwrap();
        assert_eq!(dry["total_removed"], 5);
        assert_eq!(dry["files_to_update"], 4);
        let backup = crate::test_temp::TestTempDir::new("bt116-d545-early-close-backup");
        let backup_dir = backup.join("apply");
        let applied = apply_us_index_after_hours_cleanup(root_path, &backup_dir).unwrap();
        assert_eq!(applied["total_removed"], 5);
        assert_eq!(applied["files_updated"], 4);

        let stored_ts = |timeframe: &str| {
            crate::candle_csv::read(
                &root_path.join(format!("candle-store/index/us/{timeframe}/NAS@IXIC.csv")),
            )
            .unwrap()
            .into_iter()
            .map(|row| row.candle.ts)
            .collect::<Vec<_>>()
        };
        let ts = |label: &str| d545_fixture_ts("20261127", label);
        assert_eq!(stored_ts("1m"), vec![ts("093100"), ts("130000")]);
        assert!(!stored_ts("1m").contains(&ts("093000")));
        assert_eq!(stored_ts("5m"), vec![ts("125500"), ts("130000")]);
        assert!(!stored_ts("5m").contains(&ts("130500")));
        assert_eq!(stored_ts("120m"), vec![ts("140000")]);
        assert!(!stored_ts("120m").contains(&ts("160000")));
        assert_eq!(stored_ts("240m"), vec![ts("160000")]);
        assert!(!stored_ts("240m").contains(&ts("200000")));

        drop(owner);
        let restart = crate::series_ledger_store::test_recover_physical_store(&root);
        assert_eq!(restart.recovery_status()["pending_count"], 0);
    }

    #[test]
    fn bt116_d545_cleanup_fails_closed_on_invalid_backup_or_partial_history_or_corrupt_csv() {
        // backup_dir inside (or equal to) DATA_ROOT must be refused with zero writes.
        let (_fixture, owner, root) = crate::series_ledger_store::test_empty_physical_store();
        let root_path = Path::new(&root);
        d545_seed_standard_targets_and_unrelated(&root);
        let before = d545_tree_snapshot(root_path);
        let inside = root_path.join("backup-inside");
        for backup_dir in [inside.clone(), root_path.to_path_buf()] {
            let error = apply_us_index_after_hours_cleanup(root_path, &backup_dir).unwrap_err();
            assert!(
                error.to_string().contains("outside DATA_ROOT"),
                "{error:#}"
            );
            assert_eq!(d545_tree_snapshot(root_path), before);
        }
        assert!(!inside.exists());
        drop(owner);

        // Removed rows more than half of the file must be refused with zero writes.
        let (_fixture, owner, root) = crate::series_ledger_store::test_empty_physical_store();
        let root_path = Path::new(&root);
        let partial = d545_target_candles(
            "20261214",
            &["160000", "160100", "160200", "160300"],
        );
        d545_commit_rows(
            &root,
            "candle-store/index/us/1m/NAS@IXIC.csv",
            "1m",
            &partial,
            "ls",
            "t3518",
        );
        let before = d545_tree_snapshot(root_path);
        let backup = crate::test_temp::TestTempDir::new("bt116-d545-partial-backup");
        let backup_dir = backup.join("apply");
        let error = apply_us_index_after_hours_cleanup(root_path, &backup_dir).unwrap_err();
        assert!(error.to_string().contains("partial history"), "{error:#}");
        assert_eq!(d545_tree_snapshot(root_path), before);
        assert!(!backup_dir.exists());
        drop(owner);

        // One corrupt target must abort all prevalidation before any normal target writes.
        let (_fixture, owner, root) = crate::series_ledger_store::test_empty_physical_store();
        let root_path = Path::new(&root);
        let valid = d545_target_candles("20261214", &["155900", "160000", "160100", "160200"]);
        d545_commit_rows(
            &root,
            "candle-store/index/us/1m/NAS@IXIC.csv",
            "1m",
            &valid,
            "ls",
            "t3518",
        );
        let corrupt = root_path.join("candle-store/index/us/5m/NAS@IXIC.csv");
        std::fs::create_dir_all(corrupt.parent().unwrap()).unwrap();
        std::fs::write(&corrupt, "not a valid candle row\n").unwrap();
        let before = d545_tree_snapshot(root_path);
        let backup = crate::test_temp::TestTempDir::new("bt116-d545-corrupt-backup");
        let backup_dir = backup.join("apply");
        assert!(apply_us_index_after_hours_cleanup(root_path, &backup_dir).is_err());
        assert_eq!(d545_tree_snapshot(root_path), before);
        assert!(!backup_dir.exists());
        drop(owner);
    }
}

// C2-F1 exercises the actual registration gate against native official inputs.

#[cfg(test)]
#[path = "candle_ingestion/tests/b33b_s2c.rs"]
mod b33b_s2c_tests;
