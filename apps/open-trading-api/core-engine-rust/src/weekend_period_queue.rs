//! N14-D durable W/M/Y carry queue.
//!
//! The queue freezes bucket and manifest identity, preserves `due_at` across
//! retries, and computes the two ET weekend windows as exact 18,000-second UTC
//! ranges. Provider dispatch remains fail-closed until the coordinator proves
//! it understands signed `start_utc`/`end_utc`; this module performs no network
//! I/O and offers no legacy fallback. Read-only probes receive an ephemeral
//! admission so they cannot complete or pin a durable ingestion coordinate.

use anyhow::{bail, Context, Result};
use chrono::{Datelike, Duration, NaiveDate, TimeZone, Utc, Weekday};
use chrono_tz::America::New_York;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};

const SCHEMA_VERSION: u32 = 1;
const MAX_QUEUE_BYTES: u64 = 16 * 1024 * 1024;
const MAX_ITEMS: usize = 100_000;
const WINDOW_SECONDS: i64 = 18_000;

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct PeriodQueueKey {
    pub market: String,
    pub venue: String,
    pub symbol: String,
    pub period: String,
    pub bucket_id: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub(crate) struct FrozenPeriodPlan {
    pub target_manifest_hash: String,
    pub calendar_manifest_hash: String,
    pub eligibility_manifest_hash: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum PeriodQueueState {
    Queued,
    Isolated,
    ReplanNeeded,
    Completed,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub(crate) struct PeriodQueueItem {
    pub key: PeriodQueueKey,
    pub plan: FrozenPeriodPlan,
    pub due_at: i64,
    pub next_attempt_at: i64,
    pub attempts: u32,
    pub state: PeriodQueueState,
    #[serde(default)]
    pub exact_target: String,
    #[serde(default)]
    pub physical_ts: Option<i64>,
    #[serde(default)]
    pub calendar_snapshot: String,
    #[serde(default)]
    pub eligibility_snapshot: String,
    #[serde(default)]
    pub source_cursor: String,
    #[serde(default)]
    pub execution_cursor: String,
    #[serde(default)]
    pub failure_count: u32,
    #[serde(default)]
    pub failed_at: Option<i64>,
    #[serde(default)]
    pub retry_count: u32,
    #[serde(default)]
    pub isolated: bool,
    #[serde(default)]
    pub isolated_at: Option<i64>,
    #[serde(default)]
    pub committed_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, Default)]
struct QueueSnapshot {
    schema_version: u32,
    items: Vec<PeriodQueueItem>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ExecutionWindow {
    pub start_utc: i64,
    pub end_utc: i64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct WeekendTransportCapability {
    pub signed_start_end_window: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Admission {
    Admitted {
        item: Box<PeriodQueueItem>,
        window: ExecutionWindow,
    },
    Queued {
        reason: &'static str,
        eta: Option<i64>,
    },
    Empty,
}

/// Exact domestic equity axes used by the updater, N1 fetcher and DQ reader.
/// Unified and overseas/index axes keep the original N14-D transport contract.
pub(crate) fn domestic_daily_period(market: &str, venue: &str, period: &str) -> bool {
    matches!(period, "W" | "M" | "Y")
        && ((market == "kr" && matches!(venue, "krx" | "nxt" | "K" | "N"))
            || (matches!(market, "krx" | "nxt") && venue == market))
}

/// CAL-0i: US equity aliases used by canonical storage, updater and N1 readers.
pub(crate) fn us_daily_period(market: &str, venue: &str, period: &str) -> bool {
    market == "us"
        && matches!(
            venue,
            "regular" | "us" | "NAS" | "NYS" | "AMS" | "81" | "82"
        )
        && matches!(period, "W" | "M" | "Y")
}

pub(crate) struct WeekendPeriodQueue {
    path: PathBuf,
    items: Mutex<Vec<PeriodQueueItem>>,
}

static RUNTIME_QUEUES: LazyLock<Mutex<BTreeMap<String, Arc<WeekendPeriodQueue>>>> =
    LazyLock::new(|| Mutex::new(BTreeMap::new()));

#[derive(Clone)]
pub(crate) struct PeriodAdmission {
    queue: Arc<WeekendPeriodQueue>,
    key: PeriodQueueKey,
    pub window: ExecutionWindow,
}

/// Read-only probes need the same signed transport window without consuming a
/// durable ingestion coordinate. Keeping the requested venue on this key makes
/// K/N/U query identity auditable while leaving load completion to store writers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct QueryPeriodAdmission {
    key: PeriodQueueKey,
    pub window: ExecutionWindow,
}

impl QueryPeriodAdmission {
    pub(crate) fn transport_window(&self) -> crate::ls_coordinator::ExecutionWindow {
        crate::ls_coordinator::ExecutionWindow {
            start_utc: self.window.start_utc,
            end_utc: self.window.end_utc,
        }
    }

    pub(crate) fn venue(&self) -> &str {
        &self.key.venue
    }
}

impl std::fmt::Debug for PeriodAdmission {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("PeriodAdmission")
            .field("key", &self.key)
            .field("window", &self.window)
            .finish_non_exhaustive()
    }
}

impl PartialEq for PeriodAdmission {
    fn eq(&self, other: &Self) -> bool {
        self.key == other.key && self.window == other.window
    }
}

impl Eq for PeriodAdmission {}

impl PeriodAdmission {
    pub(crate) fn transport_window(&self) -> crate::ls_coordinator::ExecutionWindow {
        crate::ls_coordinator::ExecutionWindow {
            start_utc: self.window.start_utc,
            end_utc: self.window.end_utc,
        }
    }

    pub(crate) fn retry(&self, next_attempt_at: i64, reason: &str) -> Result<()> {
        self.queue
            .retry_with_reason(&self.key, next_attempt_at, reason)
    }

    pub(crate) fn complete(&self, committed_at: i64) -> Result<()> {
        self.queue.complete_at(&self.key, committed_at)
    }

    pub(crate) fn isolate(&self, isolated_at: i64, reason: &str) -> Result<()> {
        self.queue.isolate_at(&self.key, isolated_at, reason)
    }

    pub(crate) fn contains(&self, now_utc: i64) -> bool {
        now_utc >= self.window.start_utc && now_utc < self.window.end_utc
    }
}

impl WeekendPeriodQueue {
    pub(crate) fn open(data_root: &str) -> Result<Self> {
        let path = Path::new(data_root)
            .join("candle-store")
            .join("_weekend-period-queue.json");
        let mut items = if path.exists() {
            let metadata = std::fs::metadata(&path)
                .with_context(|| format!("stat weekend period queue: {}", path.display()))?;
            if metadata.len() > MAX_QUEUE_BYTES {
                bail!("weekend period queue exceeds byte cap")
            }
            let raw = std::fs::read(&path)
                .with_context(|| format!("read weekend period queue: {}", path.display()))?;
            let snapshot: QueueSnapshot =
                serde_json::from_slice(&raw).context("decode weekend period queue")?;
            if snapshot.schema_version != SCHEMA_VERSION || snapshot.items.len() > MAX_ITEMS {
                bail!("unsupported weekend period queue snapshot")
            }
            validate_unique(&snapshot.items)?;
            snapshot.items
        } else {
            Vec::new()
        };
        let mut retired = false;
        for item in &mut items {
            if us_daily_period(&item.key.market, &item.key.venue, &item.key.period)
                && item.source_cursor != "uc3_reconcile"
                && item.state == PeriodQueueState::Queued
            {
                item.state = PeriodQueueState::Completed;
                item.reason = Some("cal0i_daily_campaign_owns_collection".into());
                retired = true;
            }
        }
        if retired {
            persist(&path, &items)?;
        }
        Ok(Self {
            path,
            items: Mutex::new(items),
        })
    }

    pub(crate) fn enqueue(&self, mut item: PeriodQueueItem) -> Result<PeriodQueueState> {
        validate_item(&item)?;
        let mut items = self.items.lock().expect("weekend queue mutex");
        if let Some(index) = items.iter().position(|value| value.key == item.key) {
            if items[index].plan == item.plan {
                let state = items[index].state.clone();
                if state == PeriodQueueState::Queued {
                    // The key and frozen plan identify the logical bucket. Dates,
                    // provider snapshots and cursors are execution observations:
                    // refreshing them on resume/source fallback must not move due_at
                    // or turn the same bucket into ReplanNeeded.
                    items[index].exact_target = item.exact_target;
                    items[index].physical_ts = item.physical_ts;
                    items[index].calendar_snapshot = item.calendar_snapshot;
                    items[index].eligibility_snapshot = item.eligibility_snapshot;
                    items[index].source_cursor = item.source_cursor;
                    items[index].execution_cursor = item.execution_cursor;
                    persist(&self.path, &items)?;
                }
                return Ok(state);
            }
            items[index].state = PeriodQueueState::ReplanNeeded;
            items[index].reason = Some("conflicting_manifest".into());
            persist(&self.path, &items)?;
            return Ok(PeriodQueueState::ReplanNeeded);
        }
        if items.len() >= MAX_ITEMS {
            bail!("weekend period queue item cap reached")
        }
        item.attempts = 0;
        item.retry_count = 0;
        item.failure_count = 0;
        item.failed_at = None;
        item.isolated = false;
        item.isolated_at = None;
        item.committed_at = None;
        item.state = PeriodQueueState::Queued;
        item.reason = None;
        items.push(item);
        stable_sort(&mut items);
        persist(&self.path, &items)?;
        Ok(PeriodQueueState::Queued)
    }

    #[cfg(test)]
    pub(crate) fn admission(
        &self,
        now_utc: i64,
        capability: WeekendTransportCapability,
    ) -> Admission {
        self.admission_for(None, now_utc, capability)
    }

    fn admission_for(
        &self,
        key: Option<&PeriodQueueKey>,
        now_utc: i64,
        capability: WeekendTransportCapability,
    ) -> Admission {
        let items = self.items.lock().expect("weekend queue mutex");
        let candidate = items.iter().find(|item| {
            item.state == PeriodQueueState::Queued
                // CAL-0h: legacy domestic entries remain auditable but are no
                // longer weekend work. Ignore them, including non-roster keys,
                // so they cannot hold the unchanged US FIFO head hostage.
                && !domestic_daily_period(&item.key.market, &item.key.venue, &item.key.period)
                // UC-3 has its own durable repair worker and restart path; retain it.
                && !(us_daily_period(&item.key.market, &item.key.venue, &item.key.period)
                    && item.source_cursor != "uc3_reconcile")
                && item.due_at <= now_utc
                && item.next_attempt_at <= now_utc
        });
        let Some(item) = candidate else {
            return Admission::Empty;
        };
        // Admission is global, not caller-local. A later symbol may not jump an
        // earlier due item merely because its own key was requested first.
        if key.is_some_and(|key| &item.key != key) {
            return Admission::Queued {
                reason: "waiting_for_earlier_due_item",
                eta: Some(item.due_at.max(item.next_attempt_at)),
            };
        }
        if !capability.signed_start_end_window {
            return Admission::Queued {
                reason: "blocked_transport_window_capability_unavailable",
                eta: next_window(now_utc).map(|window| window.start_utc),
            };
        }
        let Some(window) = containing_window(now_utc) else {
            return Admission::Queued {
                reason: "outside_weekend_window",
                eta: next_window(now_utc).map(|window| window.start_utc),
            };
        };
        Admission::Admitted {
            item: Box::new(item.clone()),
            window,
        }
    }

    #[cfg(test)]
    pub(crate) fn retry(&self, key: &PeriodQueueKey, next_attempt_at: i64) -> Result<()> {
        self.retry_with_reason(key, next_attempt_at, "retry")
    }

    fn retry_with_reason(
        &self,
        key: &PeriodQueueKey,
        next_attempt_at: i64,
        reason: &str,
    ) -> Result<()> {
        if !self.retry_if_present(key, next_attempt_at, reason)? {
            bail!("weekend period queue key is not retryable")
        }
        Ok(())
    }

    fn retry_if_present(
        &self,
        key: &PeriodQueueKey,
        next_attempt_at: i64,
        reason: &str,
    ) -> Result<bool> {
        let mut items = self.items.lock().expect("weekend queue mutex");
        let Some(item) = items.iter_mut().find(|item| &item.key == key) else {
            return Ok(false);
        };
        if item.state != PeriodQueueState::Queued {
            return Ok(false);
        }
        item.next_attempt_at = item.next_attempt_at.max(next_attempt_at);
        item.attempts = item.attempts.saturating_add(1);
        item.failure_count = item.failure_count.saturating_add(1);
        item.failed_at = Some(Utc::now().timestamp());
        item.retry_count = item.retry_count.saturating_add(1);
        item.reason = Some(reason.chars().take(256).collect());
        stable_sort(&mut items);
        persist(&self.path, &items)?;
        Ok(true)
    }

    fn complete_at(&self, key: &PeriodQueueKey, committed_at: i64) -> Result<()> {
        if !self.complete_if_present(key, committed_at)? {
            bail!("weekend period queue key not found")
        }
        Ok(())
    }

    fn complete_if_present(&self, key: &PeriodQueueKey, committed_at: i64) -> Result<bool> {
        let mut items = self.items.lock().expect("weekend queue mutex");
        let Some(item) = items.iter_mut().find(|item| &item.key == key) else {
            return Ok(false);
        };
        item.state = PeriodQueueState::Completed;
        item.committed_at = Some(committed_at);
        item.reason = None;
        persist(&self.path, &items)?;
        Ok(true)
    }

    fn isolate_at(&self, key: &PeriodQueueKey, isolated_at: i64, reason: &str) -> Result<()> {
        if !self.isolate_if_present(key, isolated_at, reason)? {
            bail!("weekend period queue key not found")
        }
        Ok(())
    }

    fn isolate_if_present(
        &self,
        key: &PeriodQueueKey,
        isolated_at: i64,
        reason: &str,
    ) -> Result<bool> {
        let mut items = self.items.lock().expect("weekend queue mutex");
        let Some(item) = items.iter_mut().find(|item| &item.key == key) else {
            return Ok(false);
        };
        item.state = PeriodQueueState::Isolated;
        item.isolated = true;
        item.isolated_at = Some(isolated_at);
        item.failure_count = item.failure_count.saturating_add(1);
        item.failed_at = Some(isolated_at);
        item.reason = Some(reason.chars().take(256).collect());
        persist(&self.path, &items)?;
        Ok(true)
    }

    fn resume_isolated_if_present(
        &self,
        key: &PeriodQueueKey,
        next_attempt_at: i64,
        reason: &str,
    ) -> Result<bool> {
        let mut items = self.items.lock().expect("weekend queue mutex");
        let Some(item) = items.iter_mut().find(|item| &item.key == key) else {
            return Ok(false);
        };
        if item.state != PeriodQueueState::Isolated {
            return Ok(false);
        }
        item.state = PeriodQueueState::Queued;
        item.next_attempt_at = next_attempt_at.max(item.due_at);
        item.isolated = false;
        item.isolated_at = None;
        item.committed_at = None;
        item.reason = Some(reason.chars().take(256).collect());
        stable_sort(&mut items);
        persist(&self.path, &items)?;
        Ok(true)
    }

    #[cfg(test)]
    pub(crate) fn snapshot(&self) -> Vec<PeriodQueueItem> {
        self.items.lock().expect("weekend queue mutex").clone()
    }
}

fn digest_snapshot(value: &str) -> String {
    hex::encode(Sha256::digest(value.as_bytes()))
}

pub(crate) fn logical_bucket_id(period: &str, target: &str) -> String {
    let parsed = NaiveDate::parse_from_str(target, "%Y-%m-%d")
        .or_else(|_| NaiveDate::parse_from_str(target, "%Y%m%d"));
    let Ok(date) = parsed else {
        return target.to_string();
    };
    match period {
        "W" => {
            let iso = date.iso_week();
            format!("{}-W{:02}", iso.year(), iso.week())
        }
        "M" => date.format("%Y-%m").to_string(),
        "Y" => date.format("%Y").to_string(),
        _ => date.format("%Y-%m-%d").to_string(),
    }
}

fn runtime_queue(data_root: &str) -> Result<Arc<WeekendPeriodQueue>> {
    let mut queues = RUNTIME_QUEUES.lock().expect("weekend runtime queue mutex");
    if let Some(queue) = queues.get(data_root) {
        return Ok(queue.clone());
    }
    let queue = Arc::new(WeekendPeriodQueue::open(data_root)?);
    queues.insert(data_root.to_string(), queue.clone());
    Ok(queue)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn admit_confirmed_period(
    data_root: &str,
    market: &str,
    venue: &str,
    symbol: &str,
    period: &str,
    bucket_id: &str,
    exact_target: &str,
    physical_ts: Option<i64>,
    calendar_snapshot: &str,
    eligibility_snapshot: &str,
    source_cursor: &str,
    execution_cursor: &str,
    capability: WeekendTransportCapability,
) -> Result<Option<PeriodAdmission>> {
    admit_confirmed_period_at(
        data_root,
        market,
        venue,
        symbol,
        period,
        bucket_id,
        exact_target,
        physical_ts,
        calendar_snapshot,
        eligibility_snapshot,
        source_cursor,
        execution_cursor,
        capability,
        Utc::now().timestamp(),
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn admit_confirmed_period_at(
    data_root: &str,
    market: &str,
    venue: &str,
    symbol: &str,
    period: &str,
    bucket_id: &str,
    exact_target: &str,
    physical_ts: Option<i64>,
    calendar_snapshot: &str,
    eligibility_snapshot: &str,
    source_cursor: &str,
    execution_cursor: &str,
    capability: WeekendTransportCapability,
    now_utc: i64,
) -> Result<Option<PeriodAdmission>> {
    if !matches!(period, "W" | "M" | "Y")
        || domestic_daily_period(market, venue, period)
        || us_daily_period(market, venue, period)
    {
        return Ok(None);
    }
    let queue = runtime_queue(data_root)?;
    let key = PeriodQueueKey {
        market: market.to_string(),
        venue: venue.to_string(),
        symbol: symbol.to_string(),
        period: period.to_string(),
        bucket_id: bucket_id.to_string(),
    };
    let item = PeriodQueueItem {
        key: key.clone(),
        plan: FrozenPeriodPlan {
            // Manifest identity is deliberately limited to the logical bucket.
            // Runtime dates, provider choice and cursors remain retained evidence
            // below, but changing them on resume or LS->KIS fallback is not a new plan.
            target_manifest_hash: digest_snapshot(&format!(
                "target|{market}|{venue}|{symbol}|{period}|{bucket_id}"
            )),
            calendar_manifest_hash: digest_snapshot(&format!(
                "calendar|{market}|{venue}|{period}|{bucket_id}"
            )),
            eligibility_manifest_hash: digest_snapshot(&format!(
                "eligibility|{market}|{venue}|{symbol}|{period}|{bucket_id}"
            )),
        },
        due_at: now_utc,
        next_attempt_at: now_utc,
        attempts: 0,
        state: PeriodQueueState::Queued,
        exact_target: exact_target.to_string(),
        physical_ts,
        calendar_snapshot: calendar_snapshot.to_string(),
        eligibility_snapshot: eligibility_snapshot.to_string(),
        source_cursor: source_cursor.to_string(),
        execution_cursor: execution_cursor.to_string(),
        failure_count: 0,
        failed_at: None,
        retry_count: 0,
        isolated: false,
        isolated_at: None,
        committed_at: None,
        reason: None,
    };
    if queue.enqueue(item)? == PeriodQueueState::ReplanNeeded {
        bail!("weekend_period_replan_needed")
    }
    match queue.admission_for(Some(&key), now_utc, capability) {
        Admission::Admitted { window, .. } => Ok(Some(PeriodAdmission { queue, key, window })),
        Admission::Queued { reason, eta } => {
            bail!("queued_outside_window reason={reason} eta={eta:?}")
        }
        Admission::Empty => bail!("weekend_period_queue_not_due"),
    }
}

/// Admit a read-only W/M/Y query without enqueueing or completing a durable
/// ingestion item. The caller-provided venue is deliberately not normalized:
/// KRX, NXT and unified queries are distinct transport coordinates.
#[allow(clippy::too_many_arguments)]
pub(crate) fn admit_query_period_at(
    market: &str,
    venue: &str,
    symbol: &str,
    period: &str,
    bucket_id: &str,
    capability: WeekendTransportCapability,
    now_utc: i64,
) -> Result<Option<QueryPeriodAdmission>> {
    if !matches!(period, "W" | "M" | "Y")
        || domestic_daily_period(market, venue, period)
        || us_daily_period(market, venue, period)
    {
        return Ok(None);
    }
    if !capability.signed_start_end_window {
        let eta = next_window(now_utc).map(|window| window.start_utc);
        bail!(
            "queued_outside_window reason=blocked_transport_window_capability_unavailable eta={eta:?}"
        )
    }
    let Some(window) = containing_window(now_utc) else {
        let eta = next_window(now_utc).map(|window| window.start_utc);
        bail!("queued_outside_window reason=outside_weekend_window eta={eta:?}")
    };
    Ok(Some(QueryPeriodAdmission {
        key: PeriodQueueKey {
            market: market.to_string(),
            venue: venue.to_string(),
            symbol: symbol.to_string(),
            period: period.to_string(),
            bucket_id: bucket_id.to_string(),
        },
        window,
    }))
}

fn confirmed_period_key(
    market: &str,
    venue: &str,
    symbol: &str,
    period: &str,
    bucket_id: &str,
) -> Option<PeriodQueueKey> {
    (matches!(period, "W" | "M" | "Y")
        && !domestic_daily_period(market, venue, period)
        && !us_daily_period(market, venue, period))
    .then(|| PeriodQueueKey {
        market: market.to_string(),
        venue: venue.to_string(),
        symbol: symbol.to_string(),
        period: period.to_string(),
        bucket_id: bucket_id.to_string(),
    })
}

pub(crate) struct ConfirmedPeriodTransition<'a> {
    pub(crate) market: &'a str,
    pub(crate) venue: &'a str,
    pub(crate) symbol: &'a str,
    pub(crate) period: &'a str,
    pub(crate) bucket_id: &'a str,
    pub(crate) occurred_at: i64,
    pub(crate) reason: &'a str,
}

pub(crate) fn retry_confirmed_period_if_present(
    data_root: &str,
    transition: ConfirmedPeriodTransition<'_>,
) -> Result<bool> {
    let Some(key) = confirmed_period_key(
        transition.market,
        transition.venue,
        transition.symbol,
        transition.period,
        transition.bucket_id,
    ) else {
        return Ok(false);
    };
    runtime_queue(data_root)?.retry_if_present(&key, transition.occurred_at, transition.reason)
}

pub(crate) fn complete_confirmed_period_if_present(
    data_root: &str,
    market: &str,
    venue: &str,
    symbol: &str,
    period: &str,
    bucket_id: &str,
    committed_at: i64,
) -> Result<bool> {
    let Some(key) = confirmed_period_key(market, venue, symbol, period, bucket_id) else {
        return Ok(false);
    };
    runtime_queue(data_root)?.complete_if_present(&key, committed_at)
}

pub(crate) fn isolate_confirmed_period_if_present(
    data_root: &str,
    transition: ConfirmedPeriodTransition<'_>,
) -> Result<bool> {
    let Some(key) = confirmed_period_key(
        transition.market,
        transition.venue,
        transition.symbol,
        transition.period,
        transition.bucket_id,
    ) else {
        return Ok(false);
    };
    runtime_queue(data_root)?.isolate_if_present(&key, transition.occurred_at, transition.reason)
}

pub(crate) fn resume_isolated_confirmed_period_if_present(
    data_root: &str,
    key: PeriodQueueKey,
    next_attempt_at: i64,
    reason: &str,
) -> Result<bool> {
    if !matches!(key.period.as_str(), "W" | "M" | "Y")
        || us_daily_period(&key.market, &key.venue, &key.period)
    {
        return Ok(false);
    }
    runtime_queue(data_root)?.resume_isolated_if_present(&key, next_attempt_at, reason)
}

// --- UC-3 단일 활성 항목 API -----------------------------------------------------------
//
// UC-3 의 W/M/Y 교정은 (venue=`uc3:{exchcd}`, 종목, 주기)마다 **활성 항목 하나**만 둔다.
// 아래 함수는 모두 큐 잠금 안에서 읽기·판정·쓰기를 한 번에 한다. 갱신기 항목과 기존
// `admit_confirmed_period_at` 경로·파일 형식은 바꾸지 않는다.

/// [`upsert_merging`] 결과.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum UpsertOutcome {
    /// 항목이 없어 새로 만들었다(Queued).
    Created,
    /// 활성(Queued) 항목에 병합했고 스냅샷이 바뀌었다.
    Merged,
    /// 활성 항목에 병합했지만 바뀐 것이 없다.
    Unchanged,
    /// 완료·격리된 항목을 새 교정으로 다시 열었다(Queued, 시도 초기화).
    Reopened,
}

/// UC-3: 항목을 큐 잠금 안에서 만들거나 병합하거나 다시 연다. `merge` 는 기존 활성 스냅샷
/// (`Some`) 또는 새 항목(`None`)에 대해 저장할 스냅샷을 돌려준다.
pub(crate) fn upsert_merging(
    data_root: &str,
    template: PeriodQueueItem,
    merge: &dyn Fn(Option<&str>) -> String,
    now_utc: i64,
) -> Result<UpsertOutcome> {
    validate_item(&template)?;
    let queue = runtime_queue(data_root)?;
    let mut items = queue.items.lock().expect("weekend queue mutex");
    let outcome = match items.iter().position(|item| item.key == template.key) {
        None => {
            if items.len() >= MAX_ITEMS {
                bail!("weekend period queue item cap reached")
            }
            let mut item = template;
            item.eligibility_snapshot = merge(None);
            item.due_at = now_utc;
            item.next_attempt_at = now_utc;
            item.attempts = 0;
            item.state = PeriodQueueState::Queued;
            items.push(item);
            UpsertOutcome::Created
        }
        Some(index) => match items[index].state {
            PeriodQueueState::Queued => {
                let merged = merge(Some(items[index].eligibility_snapshot.as_str()));
                if merged == items[index].eligibility_snapshot {
                    return Ok(UpsertOutcome::Unchanged);
                }
                items[index].eligibility_snapshot = merged;
                UpsertOutcome::Merged
            }
            PeriodQueueState::Completed | PeriodQueueState::Isolated => {
                let item = &mut items[index];
                item.eligibility_snapshot = merge(None);
                item.state = PeriodQueueState::Queued;
                item.due_at = now_utc;
                item.next_attempt_at = now_utc;
                item.attempts = 0;
                item.retry_count = 0;
                item.failure_count = 0;
                item.failed_at = None;
                item.isolated = false;
                item.isolated_at = None;
                item.committed_at = None;
                item.reason = Some("reopened".into());
                UpsertOutcome::Reopened
            }
            PeriodQueueState::ReplanNeeded => bail!("weekend_period_replan_needed"),
        },
    };
    stable_sort(&mut items);
    persist(&queue.path, &items)?;
    Ok(outcome)
}

/// UC-3: 이미 있는 항목의 admission 만 본다(항목·스냅샷을 쓰지 않음). 오류 문자열은
/// [`admit_confirmed_period_at`] 과 같다.
pub(crate) fn admit_existing_at(
    data_root: &str,
    key: &PeriodQueueKey,
    capability: WeekendTransportCapability,
    now_utc: i64,
) -> Result<Option<PeriodAdmission>> {
    let queue = runtime_queue(data_root)?;
    match queue.admission_for(Some(key), now_utc, capability) {
        Admission::Admitted { window, .. } => Ok(Some(PeriodAdmission {
            queue,
            key: key.clone(),
            window,
        })),
        Admission::Queued { reason, eta } => {
            bail!("queued_outside_window reason={reason} eta={eta:?}")
        }
        Admission::Empty => bail!("weekend_period_queue_not_due"),
    }
}

/// UC-3: 항목 하나를 큐 잠금 안에서 바꾼다. `update` 가 참을 돌려주면 저장한다.
pub(crate) fn update_item_locked(
    data_root: &str,
    key: &PeriodQueueKey,
    update: &mut dyn FnMut(&mut PeriodQueueItem) -> bool,
) -> Result<bool> {
    let queue = runtime_queue(data_root)?;
    let mut items = queue.items.lock().expect("weekend queue mutex");
    let Some(item) = items.iter_mut().find(|item| &item.key == key) else {
        return Ok(false);
    };
    if !update(item) {
        return Ok(false);
    }
    stable_sort(&mut items);
    persist(&queue.path, &items)?;
    Ok(true)
}

/// UC-3: 한 항목의 사본.
pub(crate) fn item_copy(data_root: &str, key: &PeriodQueueKey) -> Result<Option<PeriodQueueItem>> {
    let queue = runtime_queue(data_root)?;
    let items = queue.items.lock().expect("weekend queue mutex");
    Ok(items.iter().find(|item| &item.key == key).cloned())
}

/// UC-3: 재기동 복구용 — `source_cursor` 가 같은 Queued 항목 사본.
pub(crate) fn queued_items_from_source(
    data_root: &str,
    source_cursor: &str,
) -> Result<Vec<PeriodQueueItem>> {
    let queue = runtime_queue(data_root)?;
    let items = queue.items.lock().expect("weekend queue mutex");
    Ok(items
        .iter()
        .filter(|item| {
            item.state == PeriodQueueState::Queued && item.source_cursor == source_cursor
        })
        .cloned()
        .collect())
}

fn validate_item(item: &PeriodQueueItem) -> Result<()> {
    if !matches!(item.key.period.as_str(), "W" | "M" | "Y") {
        bail!("weekend carry queue accepts only W/M/Y")
    }
    if [
        item.key.market.as_str(),
        item.key.venue.as_str(),
        item.key.symbol.as_str(),
        item.key.bucket_id.as_str(),
        item.plan.target_manifest_hash.as_str(),
        item.plan.calendar_manifest_hash.as_str(),
        item.plan.eligibility_manifest_hash.as_str(),
    ]
    .iter()
    .any(|value| value.trim().is_empty() || value.len() > 256)
    {
        bail!("weekend carry queue identity is incomplete")
    }
    Ok(())
}

fn validate_unique(items: &[PeriodQueueItem]) -> Result<()> {
    let mut keys = std::collections::BTreeSet::new();
    for item in items {
        validate_item(item)?;
        if !keys.insert(&item.key) {
            bail!("duplicate weekend period queue key")
        }
    }
    Ok(())
}

fn stable_sort(items: &mut [PeriodQueueItem]) {
    items.sort_by(|left, right| match left.due_at.cmp(&right.due_at) {
        Ordering::Equal => left.key.cmp(&right.key),
        other => other,
    });
}

fn persist(path: &Path, items: &[PeriodQueueItem]) -> Result<()> {
    let snapshot = QueueSnapshot {
        schema_version: SCHEMA_VERSION,
        items: items.to_vec(),
    };
    let raw = serde_json::to_string(&snapshot).context("encode weekend period queue")?;
    if raw.len() as u64 > MAX_QUEUE_BYTES {
        bail!("weekend period queue exceeds byte cap")
    }
    crate::backfill_util::write_atomic(path, &raw)
}

fn window_for_local_date(date: chrono::NaiveDate) -> Option<ExecutionWindow> {
    if !matches!(date.weekday(), Weekday::Fri | Weekday::Sat) {
        return None;
    }
    let start = New_York
        .with_ymd_and_hms(date.year(), date.month(), date.day(), 20, 10, 0)
        .single()?
        .with_timezone(&Utc)
        .timestamp();
    Some(ExecutionWindow {
        start_utc: start,
        end_utc: start + WINDOW_SECONDS,
    })
}

fn containing_window(now_utc: i64) -> Option<ExecutionWindow> {
    let now = Utc.timestamp_opt(now_utc, 0).single()?;
    let local_date = now.with_timezone(&New_York).date_naive();
    for offset in [-1_i64, 0] {
        let date = local_date.checked_add_signed(Duration::days(offset))?;
        if let Some(window) = window_for_local_date(date) {
            if now_utc >= window.start_utc && now_utc < window.end_utc {
                return Some(window);
            }
        }
    }
    None
}

fn next_window(now_utc: i64) -> Option<ExecutionWindow> {
    let now = Utc.timestamp_opt(now_utc, 0).single()?;
    let local_date = now.with_timezone(&New_York).date_naive();
    (0..=8)
        .filter_map(|offset| window_for_local_date(local_date + Duration::days(offset)))
        .find(|window| window.end_utc > now_utc)
}

/// Manual W/M/Y repair is registration for a future automatic window, never
/// admission to a window that has already started.
pub(crate) fn next_window_start_after(now_utc: i64) -> Option<i64> {
    let now = Utc.timestamp_opt(now_utc, 0).single()?;
    let local_date = now.with_timezone(&New_York).date_naive();
    (0..=8)
        .filter_map(|offset| window_for_local_date(local_date + Duration::days(offset)))
        .find(|window| window.start_utc > now_utc)
        .map(|window| window.start_utc)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn root(label: &str) -> PathBuf {
        let value = std::env::temp_dir().join(format!(
            "mtd-n14-d-{label}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&value).unwrap();
        value
    }

    fn item(symbol: &str, period: &str, due_at: i64) -> PeriodQueueItem {
        PeriodQueueItem {
            key: PeriodQueueKey {
                market: "us".into(),
                venue: "regular".into(),
                symbol: symbol.into(),
                period: period.into(),
                bucket_id: "2026-W36".into(),
            },
            plan: FrozenPeriodPlan {
                target_manifest_hash: "target".into(),
                calendar_manifest_hash: "calendar".into(),
                eligibility_manifest_hash: "eligibility".into(),
            },
            due_at,
            next_attempt_at: due_at,
            attempts: 99,
            state: PeriodQueueState::Completed,
            exact_target: "2026-09-04".into(),
            physical_ts: Some(1_788_480_000),
            calendar_snapshot: "calendar".into(),
            eligibility_snapshot: "eligibility".into(),
            source_cursor: "uc3_reconcile".into(),
            execution_cursor: "execution".into(),
            failure_count: 0,
            failed_at: None,
            retry_count: 0,
            isolated: false,
            isolated_at: None,
            committed_at: None,
            reason: Some("caller value is ignored".into()),
        }
    }

    #[test]
    fn n14_d_manual_retry_chooses_a_strictly_future_weekend_start() {
        let friday = window_for_local_date(NaiveDate::from_ymd_opt(2026, 9, 4).unwrap()).unwrap();
        assert_eq!(
            next_window_start_after(friday.start_utc),
            window_for_local_date(NaiveDate::from_ymd_opt(2026, 9, 5).unwrap())
                .map(|window| window.start_utc)
        );
        let saturday_end = window_for_local_date(NaiveDate::from_ymd_opt(2026, 9, 5).unwrap())
            .unwrap()
            .end_utc;
        assert_eq!(
            next_window_start_after(saturday_end),
            window_for_local_date(NaiveDate::from_ymd_opt(2026, 9, 11).unwrap())
                .map(|window| window.start_utc)
        );
    }

    #[test]
    fn n14_d_product_queue_dedupes_replans_retries_and_recovers() {
        let root = root("persistence");
        let queue = WeekendPeriodQueue::open(root.to_str().unwrap()).unwrap();
        let first = item("AAPL", "W", 100);
        assert_eq!(
            queue.enqueue(first.clone()).unwrap(),
            PeriodQueueState::Queued
        );
        assert_eq!(
            queue.enqueue(first.clone()).unwrap(),
            PeriodQueueState::Queued
        );
        queue.retry(&first.key, 150).unwrap();
        let after_retry = queue.snapshot().pop().unwrap();
        assert_eq!(after_retry.due_at, 100);
        assert_eq!(after_retry.next_attempt_at, 150);
        assert_eq!(after_retry.attempts, 1);
        drop(queue);
        let restarted = WeekendPeriodQueue::open(root.to_str().unwrap()).unwrap();
        assert_eq!(restarted.snapshot(), vec![after_retry]);

        let mut conflict = first;
        conflict.plan.calendar_manifest_hash = "different".into();
        assert_eq!(
            restarted.enqueue(conflict).unwrap(),
            PeriodQueueState::ReplanNeeded
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn n14_d_same_due_orders_by_market_venue_symbol_period_and_bucket() {
        let root = root("stable-order");
        let queue = WeekendPeriodQueue::open(root.to_str().unwrap()).unwrap();
        queue.enqueue(item("MSFT", "W", 100)).unwrap();
        queue.enqueue(item("AAPL", "W", 100)).unwrap();
        let symbols = queue
            .snapshot()
            .into_iter()
            .map(|item| item.key.symbol)
            .collect::<Vec<_>>();
        assert_eq!(symbols, ["AAPL", "MSFT"]);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn n14_d_product_queue_requires_transport_capability_and_exact_window() {
        let root = root("admission");
        let queue = WeekendPeriodQueue::open(root.to_str().unwrap()).unwrap();
        let friday = New_York
            .with_ymd_and_hms(2026, 3, 6, 20, 10, 0)
            .single()
            .unwrap()
            .with_timezone(&Utc)
            .timestamp();
        queue.enqueue(item("AAPL", "M", friday - 1)).unwrap();
        assert!(matches!(
            queue.admission(friday, WeekendTransportCapability::default()),
            Admission::Queued {
                reason: "blocked_transport_window_capability_unavailable",
                ..
            }
        ));
        let admitted = queue.admission(
            friday,
            WeekendTransportCapability {
                signed_start_end_window: true,
            },
        );
        let Admission::Admitted { window, .. } = admitted else {
            panic!("expected admission")
        };
        assert_eq!(window.end_utc - window.start_utc, WINDOW_SECONDS);
        assert!(matches!(
            queue.admission(
                friday + WINDOW_SECONDS,
                WeekendTransportCapability {
                    signed_start_end_window: true,
                }
            ),
            Admission::Queued {
                reason: "outside_weekend_window",
                ..
            }
        ));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn n14_d_window_boundaries_and_dst_fixtures_are_exact() {
        for (year, month, day) in [(2026, 3, 6), (2026, 3, 7), (2026, 10, 30), (2026, 10, 31)] {
            let date = chrono::NaiveDate::from_ymd_opt(year, month, day).unwrap();
            let window = window_for_local_date(date).unwrap();
            assert_eq!(window.end_utc - window.start_utc, 18_000);
            assert!(containing_window(window.start_utc - 1).is_none());
            assert_eq!(containing_window(window.start_utc), Some(window));
            assert!(containing_window(window.end_utc - 1).is_some());
            assert!(containing_window(window.end_utc).is_none());
        }
    }

    #[test]
    fn n14_d_daily_and_minute_bypass_without_queue_or_capability() {
        let root = root("bypass");
        for period in ["D", "1m"] {
            let admitted = admit_confirmed_period_at(
                root.to_str().unwrap(),
                "us",
                "regular",
                "AAPL",
                period,
                "2026-09-04",
                "2026-09-04",
                Some(1),
                "calendar",
                "eligible",
                "source",
                "execution",
                WeekendTransportCapability::default(),
                1,
            )
            .unwrap();
            assert!(admitted.is_none());
        }
        assert!(!root
            .join("candle-store/_weekend-period-queue.json")
            .exists());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn n14_d_runtime_dates_and_provider_switch_keep_one_logical_manifest() {
        let root = root("logical-resume");
        let friday = New_York
            .with_ymd_and_hms(2026, 9, 4, 20, 10, 0)
            .single()
            .unwrap()
            .with_timezone(&Utc)
            .timestamp();
        let capability = WeekendTransportCapability {
            signed_start_end_window: true,
        };
        let first = admit_confirmed_period_at(
            root.to_str().unwrap(),
            "us-index",
            "NAS",
            "AAPL",
            "W",
            "2026-W36",
            "20260904",
            Some(1),
            "calendar:20260904",
            "ls:g3204",
            "ls-cursor",
            "run-friday",
            capability,
            friday,
        )
        .unwrap()
        .unwrap();
        first.retry(friday, "provider_fetch_failed").unwrap();

        let second = admit_confirmed_period_at(
            root.to_str().unwrap(),
            "us-index",
            "NAS",
            "AAPL",
            "W",
            "2026-W36",
            "20260905",
            Some(2),
            "calendar:20260905",
            "kis:HHDFS76240000",
            "kis-cursor",
            "run-saturday",
            capability,
            friday + 1,
        )
        .unwrap()
        .unwrap();
        let snapshot = second.queue.snapshot();
        assert_eq!(snapshot.len(), 1);
        assert_eq!(snapshot[0].state, PeriodQueueState::Queued);
        assert_eq!(snapshot[0].due_at, friday);
        assert_eq!(snapshot[0].exact_target, "20260905");
        assert_eq!(snapshot[0].eligibility_snapshot, "kis:HHDFS76240000");
        assert_eq!(snapshot[0].retry_count, 1);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn n14_d_requested_key_cannot_bypass_global_due_symbol_order() {
        let root = root("global-head");
        let queue = WeekendPeriodQueue::open(root.to_str().unwrap()).unwrap();
        let mut later = item("MSFT", "W", 100);
        later.state = PeriodQueueState::Queued;
        let later_key = later.key.clone();
        let mut first = item("AAPL", "W", 100);
        first.state = PeriodQueueState::Queued;
        queue.enqueue(later).unwrap();
        queue.enqueue(first).unwrap();
        assert!(matches!(
            queue.admission_for(
                Some(&later_key),
                100,
                WeekendTransportCapability {
                    signed_start_end_window: true,
                }
            ),
            Admission::Queued {
                reason: "waiting_for_earlier_due_item",
                ..
            }
        ));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn n14_d_logical_bucket_ids_ignore_execution_date_within_period() {
        assert_eq!(logical_bucket_id("W", "20260904"), "2026-W36");
        assert_eq!(logical_bucket_id("W", "2026-09-05"), "2026-W36");
        assert_eq!(logical_bucket_id("M", "20260904"), "2026-09");
        assert_eq!(logical_bucket_id("Y", "2026-09-05"), "2026");
    }

    #[test]
    fn n14_d_confirmed_route_matrix_admits_inside_and_rejects_before_send_outside() {
        let inside = New_York
            .with_ymd_and_hms(2026, 9, 4, 20, 10, 0)
            .single()
            .unwrap()
            .with_timezone(&Utc)
            .timestamp();
        let capability = WeekendTransportCapability {
            signed_start_end_window: true,
        };
        for route in [
            "domestic-updater",
            "domestic-backfill",
            "domestic-rebase",
            "domestic-kis-fallback",
            "overseas-index-requery",
        ] {
            let inside_root = root(&format!("route-inside-{route}"));
            let admission = admit_confirmed_period_at(
                inside_root.to_str().unwrap(),
                if route == "overseas-index-requery" {
                    "us-index"
                } else {
                    "kr"
                },
                "regular",
                route,
                "W",
                "2026-W36",
                "20260904",
                Some(1),
                "calendar",
                route,
                "",
                "test",
                capability,
                inside,
            )
            .unwrap()
            .expect("W route must carry an execution window");
            assert!(admission.contains(inside));
            std::fs::remove_dir_all(inside_root).unwrap();

            let outside_root = root(&format!("route-outside-{route}"));
            let mut sends = 0;
            let result = admit_confirmed_period_at(
                outside_root.to_str().unwrap(),
                if route == "overseas-index-requery" {
                    "us-index"
                } else {
                    "kr"
                },
                "regular",
                route,
                "W",
                "2026-W36",
                "20260904",
                Some(1),
                "calendar",
                route,
                "",
                "test",
                capability,
                inside - 1,
            );
            if result.is_ok() {
                sends += 1;
            }
            assert_eq!(sends, 0, "{route} must not reach transport outside window");
            assert!(
                result
                    .unwrap_err()
                    .to_string()
                    .contains("queued_outside_window"),
                "{route} must return the queue boundary error"
            );
            std::fs::remove_dir_all(outside_root).unwrap();
        }
    }

    #[test]
    fn n14_d_terminal_transitions_are_persisted() {
        let root = root("terminal-transitions");
        let queue = WeekendPeriodQueue::open(root.to_str().unwrap()).unwrap();
        let complete = item("COMPLETE", "W", 100);
        let isolated = item("ISOLATED", "W", 101);
        queue.enqueue(complete.clone()).unwrap();
        queue.enqueue(isolated.clone()).unwrap();
        queue.complete_at(&complete.key, 200).unwrap();
        queue
            .isolate_at(&isolated.key, 201, "response_rejected")
            .unwrap();

        let snapshot = queue.snapshot();
        let completed = snapshot
            .iter()
            .find(|item| item.key == complete.key)
            .unwrap();
        assert_eq!(completed.state, PeriodQueueState::Completed);
        assert_eq!(completed.committed_at, Some(200));
        let rejected = snapshot
            .iter()
            .find(|item| item.key == isolated.key)
            .unwrap();
        assert_eq!(rejected.state, PeriodQueueState::Isolated);
        assert!(rejected.isolated);
        assert_eq!(rejected.isolated_at, Some(201));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn n14_d_isolated_item_can_be_explicitly_requeued_and_completed() {
        let root = root("isolated-resume");
        let queue = WeekendPeriodQueue::open(root.to_str().unwrap()).unwrap();
        let friday = New_York
            .with_ymd_and_hms(2026, 9, 4, 20, 10, 0)
            .single()
            .unwrap()
            .with_timezone(&Utc)
            .timestamp();
        let carry = item("RECOVER", "W", friday);
        queue.enqueue(carry.clone()).unwrap();
        queue
            .isolate_at(&carry.key, friday, "provider_attempts_exhausted")
            .unwrap();
        assert!(queue
            .resume_isolated_if_present(&carry.key, friday, "explicit_retry")
            .unwrap());
        let reopened = queue.snapshot().pop().unwrap();
        assert_eq!(reopened.state, PeriodQueueState::Queued);
        assert_eq!(reopened.next_attempt_at, friday);
        assert!(!reopened.isolated);
        assert!(reopened.isolated_at.is_none());
        let Admission::Admitted { window, .. } = queue.admission_for(
            Some(&carry.key),
            friday,
            WeekendTransportCapability {
                signed_start_end_window: true,
            },
        ) else {
            panic!("requeued item must be admitted")
        };
        assert_eq!(window.start_utc, friday);
        queue.complete_at(&carry.key, friday + 1).unwrap();
        assert_eq!(
            queue.snapshot().pop().unwrap().state,
            PeriodQueueState::Completed
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn n14_d_cal0i_query_admission_exempts_only_equity_axes() {
        let inside = window_for_local_date(NaiveDate::from_ymd_opt(2026, 9, 4).unwrap())
            .unwrap()
            .start_utc;
        let capability = WeekendTransportCapability {
            signed_start_end_window: true,
        };
        for venue in ["K", "N"] {
            for at in [inside - 1, inside] {
                assert!(admit_query_period_at(
                    "kr", venue, "012170", "W", "2026-W36", capability, at
                )
                .unwrap()
                .is_none());
            }
        }
        let unified =
            admit_query_period_at("kr", "U", "012170", "W", "2026-W36", capability, inside)
                .unwrap()
                .unwrap();
        assert_eq!(unified.venue(), "U");
        assert!(admit_query_period_at(
            "kr",
            "U",
            "012170",
            "W",
            "2026-W36",
            capability,
            inside - 1
        )
        .is_err());
        assert!(admit_query_period_at(
            "us",
            "regular",
            "AAPL",
            "W",
            "2026-W36",
            capability,
            inside - 1
        )
        .unwrap()
        .is_none());
    }

    #[test]
    fn n14_d_cal0h_legacy_domestic_entries_never_block_us_fifo_after_restart() {
        let root = root("cal0h-legacy");
        let inside = window_for_local_date(NaiveDate::from_ymd_opt(2026, 9, 4).unwrap())
            .unwrap()
            .start_utc;
        let capability = WeekendTransportCapability {
            signed_start_end_window: true,
        };
        let queue = WeekendPeriodQueue::open(root.to_str().unwrap()).unwrap();
        for venue in ["krx", "nxt", "K", "N"] {
            let mut legacy = item("not-in-roster", "W", inside - 100);
            legacy.key.market = "kr".into();
            legacy.key.venue = venue.into();
            queue.enqueue(legacy).unwrap();
        }
        let first = item("AAPL", "W", inside - 10);
        let second = item("MSFT", "M", inside - 5);
        queue.enqueue(first.clone()).unwrap();
        queue.enqueue(second.clone()).unwrap();
        let before = queue.snapshot();
        drop(queue);
        let queue = WeekendPeriodQueue::open(root.to_str().unwrap()).unwrap();
        assert!(matches!(
            queue.admission(inside - 1, capability),
            Admission::Queued {
                reason: "outside_weekend_window",
                ..
            }
        ));
        assert!(matches!(
            queue.admission_for(Some(&second.key), inside, capability),
            Admission::Queued {
                reason: "waiting_for_earlier_due_item",
                ..
            }
        ));
        let Admission::Admitted { item, .. } = queue.admission(inside, capability) else {
            panic!("US head")
        };
        assert_eq!(item.key, first.key);
        assert_eq!(queue.snapshot(), before); // no rewritten manifest or fabricated completion
        queue.complete_at(&first.key, inside).unwrap();
        let Admission::Admitted { item, .. } = queue.admission(inside, capability) else {
            panic!("second US")
        };
        assert_eq!(item.key, second.key);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn n14_d_cal0h_domestic_admission_does_not_open_even_a_corrupt_queue() {
        let root = root("cal0h-no-queue");
        std::fs::create_dir_all(root.join("candle-store")).unwrap();
        std::fs::write(
            root.join("candle-store/_weekend-period-queue.json"),
            b"invalid",
        )
        .unwrap();
        for (market, venue) in [("kr", "krx"), ("kr", "nxt"), ("krx", "krx"), ("nxt", "nxt")] {
            for period in ["W", "M", "Y"] {
                assert!(admit_confirmed_period_at(
                    root.to_str().unwrap(),
                    market,
                    venue,
                    "005930",
                    period,
                    "bucket",
                    "20260930",
                    None,
                    "calendar",
                    "eligibility",
                    "updater",
                    "end",
                    WeekendTransportCapability::default(),
                    0
                )
                .unwrap()
                .is_none());
            }
        }
        assert_eq!(
            std::fs::read(root.join("candle-store/_weekend-period-queue.json")).unwrap(),
            b"invalid"
        );
        std::fs::remove_dir_all(root).unwrap();
    }
}
