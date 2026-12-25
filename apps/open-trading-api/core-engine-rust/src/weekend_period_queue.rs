//! Retained W/M/Y work history and UC-3 retry/terminal accounting.
//! New collection/query requests do not reserve a weekend queue or negotiate
//! signed execution windows. Legacy items and fields remain readable; actual
//! physical TR/key pacing and attempt budgets belong to the coordinator.

use anyhow::{bail, Context, Result};
use chrono::{Datelike, Utc};
#[cfg(test)]
use chrono::TimeZone;
#[cfg(test)]
use chrono_tz::America::New_York;
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};

const SCHEMA_VERSION: u32 = 1;
const MAX_QUEUE_BYTES: u64 = 16 * 1024 * 1024;
const MAX_ITEMS: usize = 100_000;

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



/// Declarative per-market daily-period (W/M/Y) axis table.
pub(crate) struct MarketDailyPeriodSpec {
    /// `market` key as stored (e.g. `kr`, `us`).
    pub market: &'static str,
    /// Accepted `venue` aliases for that market key.
    pub venues: &'static [&'static str],
    /// When true, `market` may also be the venue itself (`krx`/`nxt` axes: market == venue).
    pub venue_as_market: &'static [&'static str],
}

const MARKET_DAILY_PERIOD_SPECS: [MarketDailyPeriodSpec; 2] = [
    MarketDailyPeriodSpec {
        market: "kr",
        venues: &["krx", "nxt", "K", "N"],
        venue_as_market: &["krx", "nxt"],
    },
    MarketDailyPeriodSpec {
        market: "us",
        venues: &["regular", "us", "NAS", "NYS", "AMS", "81", "82"],
        venue_as_market: &[],
    },
];

/// Shared daily-period (W/M/Y) predicate for the market table. `spec_market` is the
/// table key (`kr`/`us`); unified and overseas/index axes keep the original N14-D contract.
pub(crate) fn is_market_daily_period(
    spec_market: &str,
    market: &str,
    venue: &str,
    period: &str,
) -> bool {
    if !matches!(period, "W" | "M" | "Y") {
        return false;
    }
    MARKET_DAILY_PERIOD_SPECS
        .iter()
        .filter(|spec| spec.market == spec_market)
        .any(|spec| {
            (market == spec.market && spec.venues.contains(&venue))
                || (spec.venue_as_market.contains(&market) && venue == market)
        })
}

/// Exact domestic equity axes used by the updater, N1 fetcher and DQ reader.
pub(crate) fn domestic_daily_period(market: &str, venue: &str, period: &str) -> bool {
    is_market_daily_period("kr", market, venue, period)
}

/// CAL-0i: US equity aliases used by canonical storage, updater and N1 readers.
pub(crate) fn us_daily_period(market: &str, venue: &str, period: &str) -> bool {
    is_market_daily_period("us", market, venue, period)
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

/// Retained legacy metadata type; new query admission returns None.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct QueryPeriodAdmission {
    key: PeriodQueueKey,
    pub window: ExecutionWindow,
}

fn transport_window_of(
    window: &ExecutionWindow,
) -> crate::ls_coordinator::ExecutionWindow {
    crate::ls_coordinator::ExecutionWindow {
        start_utc: window.start_utc,
        end_utc: window.end_utc,
    }
}

impl QueryPeriodAdmission {
    pub(crate) fn transport_window(&self) -> crate::ls_coordinator::ExecutionWindow {
        transport_window_of(&self.window)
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
        transport_window_of(&self.window)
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

    #[cfg(test)]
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

pub(crate) fn logical_bucket_id(period: &str, target: &str) -> String {
    let Some(date) = crate::util::parse_ymd_flexible(target) else {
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
    _data_root: &str,
    _market: &str,
    _venue: &str,
    _symbol: &str,
    _period: &str,
    _bucket_id: &str,
    _exact_target: &str,
    _physical_ts: Option<i64>,
    _calendar_snapshot: &str,
    _eligibility_snapshot: &str,
    _source_cursor: &str,
    _execution_cursor: &str,
    _capability: WeekendTransportCapability,
    _now_utc: i64,
) -> Result<Option<PeriodAdmission>> {
    // Legacy admission fields are parsing compatibility, not execution permission.
    Ok(None)
}

/// Admit a read-only W/M/Y query without enqueueing or completing a durable
/// ingestion item. The caller-provided venue is deliberately not normalized:
/// KRX, NXT and unified queries are distinct transport coordinates.
#[allow(clippy::too_many_arguments)]
pub(crate) fn admit_query_period_at(
    _market: &str,
    _venue: &str,
    _symbol: &str,
    _period: &str,
    _bucket_id: &str,
    _capability: WeekendTransportCapability,
    _now_utc: i64,
) -> Result<Option<QueryPeriodAdmission>> {
    // Legacy admission fields are parsing compatibility, not execution permission.
    Ok(None)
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

fn confirmed_period_if_present(
    data_root: &str,
    transition: ConfirmedPeriodTransition<'_>,
    apply: impl FnOnce(&WeekendPeriodQueue, &PeriodQueueKey, i64, &str) -> Result<bool>,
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
    let queue = runtime_queue(data_root)?;
    apply(
        queue.as_ref(),
        &key,
        transition.occurred_at,
        transition.reason,
    )
}

pub(crate) fn retry_confirmed_period_if_present(
    data_root: &str,
    transition: ConfirmedPeriodTransition<'_>,
) -> Result<bool> {
    confirmed_period_if_present(data_root, transition, |queue, key, at, reason| {
        queue.retry_if_present(key, at, reason)
    })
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
    confirmed_period_if_present(data_root, transition, |queue, key, at, reason| {
        queue.isolate_if_present(key, at, reason)
    })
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
    _capability: WeekendTransportCapability,
    _now_utc: i64,
) -> Result<Option<PeriodAdmission>> {
    let queue = runtime_queue(data_root)?;
    if queue.items.lock().expect("weekend queue mutex").iter()
        .any(|item| &item.key == key && item.state == PeriodQueueState::Queued) {
        Ok(None)
    } else { bail!("weekend_period_queue_not_due") }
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

#[cfg(test)]
mod tests {
    #[test]
    fn market_daily_period_table_matches_kr_and_us_axes() {
        for p in ["W", "M", "Y"] {
            for v in ["krx", "nxt", "K", "N"] {
                assert!(domestic_daily_period("kr", v, p));
                assert!(!us_daily_period("kr", v, p));
            }
            assert!(domestic_daily_period("krx", "krx", p));
            assert!(domestic_daily_period("nxt", "nxt", p));
            assert!(!domestic_daily_period("krx", "nxt", p));
            for v in ["regular", "us", "NAS", "NYS", "AMS", "81", "82"] {
                assert!(us_daily_period("us", v, p));
                assert!(!domestic_daily_period("us", v, p));
            }
            assert!(!domestic_daily_period("kr", "unified", p));
            assert!(!us_daily_period("kr", "NAS", p));
            assert!(!us_daily_period("us", "krx", p));
        }
        for p in ["D", "1m", "5m", ""] {
            assert!(!domestic_daily_period("kr", "krx", p));
            assert!(!us_daily_period("us", "regular", p));
        }
    }

    use super::*;

    fn root(label: &str) -> crate::test_temp::TestTempDir {
        crate::test_temp::TestTempDir::new(&format!("mtd-n14-d-{label}"))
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
    fn legacy_queue_keeps_manifest_and_actual_retry_journal() {
        let root = root("logical-resume");
        let queue = WeekendPeriodQueue::open(root.to_str().unwrap()).unwrap();
        let first = item("AAPL","W",100);
        queue.enqueue(first.clone()).unwrap();
        queue.retry(&first.key,150).unwrap();
        let mut next = first;
        next.exact_target = "20260905".into();
        next.eligibility_snapshot = "kis:HHDFS76240000".into();
        next.source_cursor = "kis-cursor".into();
        queue.enqueue(next).unwrap();
        let rows = queue.snapshot();
        assert_eq!(rows.len(),1);
        assert_eq!((rows[0].due_at,rows[0].next_attempt_at,rows[0].retry_count),(100,150,1));
        assert_eq!(rows[0].exact_target,"20260905");
        assert_eq!(rows[0].eligibility_snapshot,"kis:HHDFS76240000");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn legacy_queue_does_not_authorize_new_period_requests() {
        let root = root("legacy-not-permission");
        let queue = WeekendPeriodQueue::open(root.to_str().unwrap()).unwrap();
        let first = item("AAPL","W",i64::MAX);
        let second = item("MSFT","M",i64::MAX);
        queue.enqueue(first).unwrap();
        queue.enqueue(second.clone()).unwrap();
        let before = queue.snapshot();
        assert!(admit_existing_at(root.to_str().unwrap(),&second.key,
            WeekendTransportCapability::default(),1).unwrap().is_none());
        assert_eq!(queue.snapshot(),before);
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
    fn weekday_period_requests_need_no_window_or_capability_or_queue() {
        let root = root("weekday-unrestricted");
        for period in ["W","M","Y"] {
            assert!(admit_confirmed_period_at(root.to_str().unwrap(),"kr","unified","005930",period,
                "requested","20260930",None,"","","","",WeekendTransportCapability::default(),1)
                .unwrap().is_none());
            assert!(admit_query_period_at("us-index","regular","SPX",period,"requested",
                WeekendTransportCapability::default(),1).unwrap().is_none());
        }
        assert!(!root.join("candle-store/_weekend-period-queue.json").exists());
        std::fs::remove_dir_all(root).unwrap();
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
        assert!(admit_existing_at(root.to_str().unwrap(),&carry.key,
            WeekendTransportCapability::default(),friday).unwrap().is_none());
        queue.complete_at(&carry.key, friday + 1).unwrap();
        assert_eq!(
            queue.snapshot().pop().unwrap().state,
            PeriodQueueState::Completed
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn query_admission_does_not_distinguish_equity_window_exceptions() {
        for (market,venue) in [("kr","krx"),("kr","nxt"),("kr","unified"),("us","regular"),("us-index","regular")] {
            assert!(admit_query_period_at(market,venue,"symbol","W","bucket",
                WeekendTransportCapability::default(),1).unwrap().is_none());
        }
    }

    #[test]
    fn legacy_records_keep_order_without_blocking_other_keys() {
        let root = root("legacy-order");
        let queue = WeekendPeriodQueue::open(root.to_str().unwrap()).unwrap();
        let mut first = item("005930","W",100);
        first.key.market = "kr".into();
        first.key.venue = "krx".into();
        let second = item("MSFT","M",101);
        queue.enqueue(first.clone()).unwrap();
        queue.enqueue(second.clone()).unwrap();
        let before = queue.snapshot();
        let manifest = root.join("candle-store/_weekend-period-queue.json");
        let manifest_bytes = std::fs::read(&manifest).unwrap();
        assert!(admit_existing_at(root.to_str().unwrap(),&second.key,
            WeekendTransportCapability::default(),1).unwrap().is_none());
        assert!(admit_existing_at(root.to_str().unwrap(),&first.key,
            WeekendTransportCapability::default(),1).unwrap().is_none());
        assert_eq!(queue.snapshot(),before);
        assert_eq!(std::fs::read(&manifest).unwrap(),manifest_bytes);
        let reopened = WeekendPeriodQueue::open(root.to_str().unwrap()).unwrap();
        assert_eq!(reopened.snapshot(),before);
        assert_eq!(std::fs::read(&manifest).unwrap(),manifest_bytes);
        assert_eq!(queue.snapshot()[0].key,first.key);
        queue.complete_at(&first.key,102).unwrap();
        assert_eq!(queue.snapshot()[0].state,PeriodQueueState::Completed);
        assert_eq!(queue.snapshot()[1].state,PeriodQueueState::Queued);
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
