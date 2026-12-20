//! BT #154 D548: bounded automatic U10 re-download queue for daily D basis
//! changes, plus campaign-independent active-marker reconciliation.
use super::*;
use crate::basis_change;
use crate::candle_store::kis_reimport::{self, Coordinate, RunSpec};
use crate::state::EngineState;
use chrono::{DateTime, NaiveDate, Timelike, Utc};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
    sync::{Arc, LazyLock, Mutex},
    time::{Duration, Instant},
};

pub(crate) const QUEUE_CAP: usize = 512;
pub(crate) const DAILY_CALL_CAP: u32 = 4_096; // per provider (LS and KIS independently)
pub(crate) const MAX_ATTEMPTS: u8 = 3;
const RETRY_DELAYS_SECS: [i64; 2] = [300, 1800];
const START_FLOOR: &str = "19850101";
const WORKER_TICK_SECS: u64 = 30;
/// Continuous busy/paused deferral is a separate, finite wait bound from the
/// three provider attempt retries. No new configuration knob is introduced.
const DEFER_FAIL_AFTER_SECS: i64 = 24 * 60 * 60;
/// BT #165: a maintenance window is opened at most once per this interval.
pub(crate) const MAINTENANCE_WINDOW_MIN_INTERVAL_SECS: i64 = 6 * 60 * 60;
/// Expected local apply time reserved before the KR settlement blackout.
const AUTO_APPLY_EXPECTED_SECS: i64 = 300;
/// KR daily settlement time (19:50~21:00 KST). Opening is also blocked for
/// MAINTENANCE_DRAIN_WAIT + apply allowance before 19:50.
const KR_SETTLEMENT_BLACKOUT_START_SECS: u32 = 19 * 3600 + 50 * 60;
const KR_SETTLEMENT_BLACKOUT_END_SECS: u32 = 21 * 3600;
const AUTO_MAINTENANCE_REASON: &str = "auto_basis_reimport";

static QUEUE_LOCK: LazyLock<Mutex<()>> = LazyLock::new(Default::default);

#[cfg(test)]
std::thread_local! {
    static TEST_FAIL_NEXT_ENQUEUE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static TEST_ACTIVE_CHECKPOINT_PARSES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}
#[cfg(test)]
pub(crate) fn fail_next_enqueue() {
    TEST_FAIL_NEXT_ENQUEUE.with(|flag| flag.set(true));
}
#[cfg(test)]
fn active_checkpoint_parse_count() -> usize {
    TEST_ACTIVE_CHECKPOINT_PARSES.with(|count| count.get())
}

type CheckpointFileSig = Option<(std::time::SystemTime, u64)>;
type CheckpointSignature = [CheckpointFileSig; 3];

struct CachedActiveStates {
    signature: CheckpointSignature,
    states: Vec<basis_change::ActiveCoordinateState>,
}

static ACTIVE_STATES_CACHE: LazyLock<Mutex<BTreeMap<String, CachedActiveStates>>> =
    LazyLock::new(Default::default);

fn checkpoint_signature(root: &str) -> CheckpointSignature {
    let store = Path::new(root).join("candle-store");
    ["_update.json", "_us_update.json", "_us_period_update.json"].map(|name| {
        let meta = fs::metadata(store.join(name)).ok()?;
        Some((meta.modified().ok()?, meta.len()))
    })
}

/// The 30-second safety-net tick must not reparse unchanged multi-megabyte
/// checkpoints. Active states are reused until one of the three checkpoint
/// files changes by mtime or length; reconciliation itself still runs so a
/// missing queue item is re-enqueued.
fn cached_active_states(root: &str) -> Vec<basis_change::ActiveCoordinateState> {
    let signature = checkpoint_signature(root);
    let cached = {
        let cache = ACTIVE_STATES_CACHE.lock().unwrap();
        cache
            .get(root)
            .filter(|cached| cached.signature == signature)
            .map(|cached| cached.states.clone())
    };
    let mut all = match cached {
        Some(states) => states,
        None => {
            #[cfg(test)]
            TEST_ACTIVE_CHECKPOINT_PARSES.with(|count| count.set(count.get() + 1));
            let states = basis_change::load_checkpoint_states(root);
            ACTIVE_STATES_CACHE.lock().unwrap().insert(
                root.to_string(),
                CachedActiveStates {
                    signature,
                    states: states.clone(),
                },
            );
            states
        }
    };
    all.extend(basis_change::load_backfill_marker_states(root));
    all
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum QueueState {
    Queued,
    Running,
    Failed,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct QueueItem {
    pub coordinate: String,
    pub market: String,
    pub venue: String,
    pub symbol: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub security_key: Option<String>,
    pub period: String,
    pub start: String,
    pub target: String,
    pub detected_at: String,
    pub state: QueueState,
    pub attempts: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_attempt_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_error: Option<String>,
    pub updated_at: String,
    #[serde(default)]
    pub(crate) reserved_calls: u32,
    /// Unique per detection episode; keys U10 run directories so a later
    /// basis change on the same coordinate never reuses an old manifest.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub episode_id: String,
    /// Why the automatic worker deferred this item (regular_collection_busy or
    /// paused) and when that continuous deferral began.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub defer_reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub defer_since: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct QueueFile {
    pub schema_version: u32,
    pub budget_day: String,
    pub ls_calls_used: u32,
    pub kis_calls_used: u32,
    pub items: BTreeMap<String, QueueItem>,
    /// BT #165 additive: start time of the last applied maintenance window.
    /// Persisted in the queue so the 6-hour spacing survives process restarts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_maintenance_window_at: Option<String>,
}
impl Default for QueueFile {
    fn default() -> Self {
        Self {
            schema_version: 1,
            budget_day: String::new(),
            ls_calls_used: 0,
            kis_calls_used: 0,
            items: BTreeMap::new(),
            last_maintenance_window_at: None,
        }
    }
}

fn queue_path(root: &str) -> PathBuf {
    Path::new(root)
        .join("candle-ingestion")
        .join("basis-reimport")
        .join("queue.json")
}

fn load_queue(root: &str) -> Result<QueueFile> {
    match fs::read(queue_path(root)) {
        Ok(bytes) => Ok(serde_json::from_slice(&bytes)?),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(QueueFile::default()),
        Err(e) => Err(e.into()),
    }
}

fn save_queue(root: &str, queue: &QueueFile) -> Result<()> {
    crate::backfill_util::write_atomic(
        &queue_path(root),
        &serde_json::to_string_pretty(queue)?,
    )
}

fn safe_error(message: &str) -> String {
    message.chars().take(160).collect()
}

fn queue_key(market: &str, venue: &str, symbol: &str, period: &str) -> String {
    format!("{market}:{venue}:{symbol}:{period}")
}

fn queue_identity(state: &UpdateCoordinateState) -> (String, String, String) {
    let market = if state.market.eq_ignore_ascii_case("us") {
        "us"
    } else {
        "kr"
    };
    let venue = if market == "us" {
        "us".to_string()
    } else {
        normalize_venue(&state.venue).to_string()
    };
    let symbol = if market == "us" {
        state.symbol.to_ascii_uppercase()
    } else {
        state.symbol.clone()
    };
    (market.into(), venue, symbol)
}

fn bucket_target(bucket_id: &str) -> Option<String> {
    let raw = bucket_id.trim().strip_prefix("D:").unwrap_or(bucket_id.trim());
    NaiveDate::parse_from_str(raw, "%Y-%m-%d")
        .ok()
        .or_else(|| NaiveDate::parse_from_str(raw, "%Y%m%d").ok())
        .map(|date| date.format("%Y%m%d").to_string())
}

fn coordinate_path(
    root: &str,
    market: &str,
    venue: &str,
    symbol: &str,
    security_key: Option<&str>,
    start: &str,
    target: &str,
) -> Result<String> {
    let actual_venue = if market == "us" {
        "us"
    } else if venue == "index/krx" {
        "index/krx"
    } else {
        venue
    };
    kis_reimport::resolve_coordinate_path(
        root,
        actual_venue,
        "D",
        symbol,
        start,
        target,
        security_key,
    )
}

fn target_guess(bucket_id: &str) -> String {
    bucket_target(bucket_id).unwrap_or_else(|| {
        Utc::now()
            .with_timezone(&chrono_tz::America::New_York)
            .date_naive()
            .format("%Y%m%d")
            .to_string()
    })
}

fn new_episode_id() -> String {
    format!("{}-{}", crate::candle_wal::tx_id(), Utc::now().timestamp_nanos_opt().unwrap_or(0))
}

fn run_id_for(item: &QueueItem, attempt: u8) -> String {
    let seed = if item.episode_id.is_empty() {
        format!(
            "{}:{}:{}:{}",
            item.coordinate, item.detected_at, item.updated_at, item.target
        )
    } else {
        format!("{}:{}", item.coordinate, item.episode_id)
    };
    let episode = crate::candle_csv::sha(seed.as_bytes());
    format!("auto-d548-{}-r{attempt}", &episode[..16])
}

fn target_for(
    root: &str,
    coordinate: &str,
    bucket_id: &str,
) -> Result<String> {
    if let Ok(date) = NaiveDate::parse_from_str(
        bucket_id.trim().strip_prefix("D:").unwrap_or(bucket_id.trim()),
        "%Y-%m-%d",
    ) {
        return Ok(date.format("%Y%m%d").to_string());
    }
    if let Ok(date) = NaiveDate::parse_from_str(bucket_id.trim(), "%Y%m%d") {
        return Ok(date.format("%Y%m%d").to_string());
    }
    let path = Path::new(root).join(coordinate);
    let rows = crate::candle_csv::read(&path)?;
    let newest = rows
        .last()
        .and_then(|r| chrono::DateTime::from_timestamp(crate::candle_store::normalize_daily_ts(r.candle.ts), 0))
        .map(|at| at.date_naive())
        .context("basis reimport target date unavailable")?;
    Ok(newest.format("%Y%m%d").to_string())
}

fn detected_at_of(state: &UpdateCoordinateState) -> String {
    state
        .basis_change
        .as_ref()
        .map(|b| b.detected_at.clone())
        .filter(|v| !v.is_empty())
        .or_else(|| (!state.last_seen_at.is_empty()).then(|| state.last_seen_at.clone()))
        .unwrap_or_else(|| Utc::now().to_rfc3339())
}

/// Enqueue a D coordinate from an update checkpoint state. Best effort: callers
/// keep the active checkpoint marker if this fails; the 30-second reconcile
/// scanner retries missing active coordinates.
pub(crate) fn enqueue_from_state(
    root: &str,
    state: &UpdateCoordinateState,
    security_key: Option<&str>,
) -> Result<()> {
    if state.timeframe != "D" || !basis_change::price_mismatch(state) {
        return Ok(());
    }
    #[cfg(test)]
    if TEST_FAIL_NEXT_ENQUEUE.with(|flag| flag.replace(false)) {
        anyhow::bail!("injected enqueue failure");
    }
    let (market, venue, symbol) = queue_identity(state);
    let probe_target = target_guess(&state.bucket_id);
    let coordinate = coordinate_path(
        root,
        &market,
        &venue,
        &symbol,
        security_key,
        START_FLOOR,
        &probe_target,
    )?;
    let target = target_for(root, &coordinate, &state.bucket_id)?;
    let key = queue_key(&market, &venue, &symbol, "D");
    let _guard = QUEUE_LOCK.lock().unwrap();
    let mut queue = load_queue(root)?;
    if queue.items.contains_key(&key) || queue.items.len() >= QUEUE_CAP {
        return Ok(());
    }
    let now = Utc::now().to_rfc3339();
    queue.items.insert(
        key,
        QueueItem {
            coordinate,
            market,
            venue,
            symbol,
            security_key: security_key.map(str::to_string),
            period: "D".into(),
            start: START_FLOOR.into(),
            target,
            detected_at: detected_at_of(state),
            state: QueueState::Queued,
            attempts: 0,
            next_attempt_at: None,
            run_id: None,
            last_error: None,
            updated_at: now,
            reserved_calls: 0,
            episode_id: new_episode_id(),
            defer_reason: None,
            defer_since: None,
        },
    );
    save_queue(root, &queue)
}

fn active_reconcile_states(root: &str) -> Vec<basis_change::ActiveCoordinateState> {
    cached_active_states(root)
        .into_iter()
        .filter(|entry| {
            entry.state.timeframe == "D" && basis_change::price_mismatch(&entry.state)
        })
        .collect()
}

/// Resolve missing active coordinates outside `QUEUE_LOCK`. The caller passes
/// the queue snapshot keys/length so existing items are never re-resolved.
fn reconcile_candidates(
    root: &str,
    active: Vec<basis_change::ActiveCoordinateState>,
    existing_keys: &BTreeSet<String>,
    existing_len: usize,
) -> (BTreeSet<String>, Vec<(String, QueueItem)>) {
    let mut keys = BTreeSet::new();
    let mut seen = existing_keys.clone();
    let mut planned = Vec::new();
    let mut occupied = existing_len;
    for entry in active {
        let (market, venue, symbol) = queue_identity(&entry.state);
        let key = queue_key(&market, &venue, &symbol, "D");
        keys.insert(key.clone());
        if seen.contains(&key) || occupied >= QUEUE_CAP {
            continue;
        }
        let probe_target = target_guess(&entry.state.bucket_id);
        let coordinate = match coordinate_path(
            root,
            &market,
            &venue,
            &symbol,
            entry.security_key.as_deref(),
            START_FLOOR,
            &probe_target,
        ) {
            Ok(value) => value,
            Err(error) => {
                tracing::warn!(
                    market = %market,
                    venue = %venue,
                    symbol = %symbol,
                    error = %safe_error(&error.to_string()),
                    "basis automatic reimport coordinate unresolved; leaving active marker for manual list"
                );
                continue;
            }
        };
        let target = match target_for(root, &coordinate, &entry.state.bucket_id) {
            Ok(value) => value,
            Err(error) => {
                tracing::warn!(
                    coordinate = %coordinate,
                    error = %safe_error(&error.to_string()),
                    "basis automatic reimport target unresolved; leaving active marker for manual list"
                );
                continue;
            }
        };
        occupied += 1;
        seen.insert(key.clone());
        planned.push((
            key,
            QueueItem {
                coordinate,
                market,
                venue,
                symbol,
                security_key: entry.security_key,
                period: "D".into(),
                start: START_FLOOR.into(),
                target,
                detected_at: detected_at_of(&entry.state),
                state: QueueState::Queued,
                attempts: 0,
                next_attempt_at: None,
                run_id: None,
                last_error: None,
                updated_at: Utc::now().to_rfc3339(),
                reserved_calls: 0,
                episode_id: new_episode_id(),
                defer_reason: None,
                defer_since: None,
            },
        ));
    }
    (keys, planned)
}

fn merge_reconcile(
    queue: &mut QueueFile,
    keys: &BTreeSet<String>,
    planned: Vec<(String, QueueItem)>,
) {
    for (key, item) in planned {
        if !queue.items.contains_key(&key) && queue.items.len() < QUEUE_CAP {
            queue.items.insert(key, item);
        }
    }
    queue.items.retain(|key, _| keys.contains(key));
}

/// Read-only status map for #150 list items: (`market`,`venue`,`symbol`,`period`)
/// -> `"reimporting"` | `"failed"`. Missing/corrupt queue fails soft (None).
/// A market whose collection switch is off never executes automatically, so its
/// item is omitted: the list shows the manual "관리자 다시 받기" link instead.
pub(crate) fn status_snapshot(root: &str) -> BTreeMap<(String, String, String, String), &'static str> {
    let Ok(queue) = load_queue(root) else { return BTreeMap::new() };
    queue
        .items
        .into_iter()
        .filter_map(|(_, item)| {
            if !collection_enabled_for(&item.market, &item.venue) {
                return None;
            }
            let status = match item.state {
                QueueState::Queued | QueueState::Running => "reimporting",
                QueueState::Failed => "failed",
            };
            Some((
                (item.market, item.venue, item.symbol, item.period),
                status,
            ))
        })
        .collect()
}

/// True when queue.json exists but cannot be read/decoded. Observability exposes
/// this so a corrupt queue is visible instead of silently stopping automation.
pub(crate) fn queue_unreadable(root: &str) -> bool {
    load_queue(root).is_err()
}

fn env_flag(key: &str, default: bool) -> bool {
    match std::env::var(key) {
        Ok(value) => match value.trim().to_ascii_lowercase().as_str() {
            "1" | "true" | "yes" | "on" => true,
            "0" | "false" | "no" | "off" => false,
            _ => default,
        },
        Err(_) => default,
    }
}

/// Follow the same market/provider collection switches as the regular
/// updaters. US (LS) uses US_CANDLE_UPDATE_ENABLED; KR (KIS) uses
/// CANDLE_UPDATE_ENABLED and the configured CANDLE_UPDATE_VENUES list.
pub(crate) fn collection_enabled_for(market: &str, venue: &str) -> bool {
    if market.eq_ignore_ascii_case("us") {
        return env_flag("US_CANDLE_UPDATE_ENABLED", false);
    }
    if !env_flag("CANDLE_UPDATE_ENABLED", true) {
        return false;
    }
    if venue == "index/krx" {
        return true;
    }
    crate::candle_store::default_update_venues()
        .iter()
        .any(|configured| configured == venue)
}

fn maintenance_busy(error: &anyhow::Error) -> bool {
    let message = error.to_string();
    message == "reimport_writer_busy" || message == "core_engine_shutting_down"
}

fn effective_now(base: DateTime<Utc>, started: Instant) -> DateTime<Utc> {
    base + chrono::Duration::seconds(started.elapsed().as_secs() as i64)
}

fn kst_seconds_of_day(now: DateTime<Utc>) -> u32 {
    now.with_timezone(&crate::util::kst_offset())
        .num_seconds_from_midnight()
}

/// KR regular settlement (19:50~21:00 KST) also blocks opening earlier by the
/// drain wait and expected apply allowance so an opened wait cannot overlap it.
fn kr_window_blackout(now: DateTime<Utc>) -> bool {
    let wait = crate::candle_store::collection_gate::MAINTENANCE_DRAIN_WAIT.as_secs() as i64;
    let latest_open = (i64::from(KR_SETTLEMENT_BLACKOUT_START_SECS) - wait - AUTO_APPLY_EXPECTED_SECS)
        .max(0) as u32;
    let secs = kst_seconds_of_day(now);
    secs >= latest_open && secs < KR_SETTLEMENT_BLACKOUT_END_SECS
}

/// Already-open drain waits abort only near the actual settlement boundary
/// (19:45~21:00 KST = 19:50 minus the apply allowance), not at the earlier
/// 19:15 window-opening cutoff.
fn kr_settlement_imminent(now: DateTime<Utc>) -> bool {
    let cutoff = (i64::from(KR_SETTLEMENT_BLACKOUT_START_SECS) - AUTO_APPLY_EXPECTED_SECS)
        .max(0) as u32;
    let secs = kst_seconds_of_day(now);
    secs >= cutoff && secs < KR_SETTLEMENT_BLACKOUT_END_SECS
}

fn last_maintenance_window_at(queue: &QueueFile) -> Option<DateTime<Utc>> {
    queue
        .last_maintenance_window_at
        .as_deref()
        .and_then(|raw| DateTime::parse_from_rfc3339(raw).ok())
        .map(|at| at.with_timezone(&Utc))
}

fn window_open_allowed(now: DateTime<Utc>, queue: &QueueFile) -> bool {
    if kr_window_blackout(now) {
        return false;
    }
    match last_maintenance_window_at(queue) {
        Some(last) => now.signed_duration_since(last)
            >= chrono::Duration::seconds(MAINTENANCE_WINDOW_MIN_INTERVAL_SECS),
        None => true,
    }
}

fn next_window_open_at(now: DateTime<Utc>, queue: &QueueFile) -> DateTime<Utc> {
    let mut candidate = now;
    if let Some(last) = last_maintenance_window_at(queue) {
        let earliest = last + chrono::Duration::seconds(MAINTENANCE_WINDOW_MIN_INTERVAL_SECS);
        if earliest > candidate {
            candidate = earliest;
        }
    }
    if kr_window_blackout(candidate) {
        let zone = crate::util::kst_offset();
        if let Some(end) = candidate
            .with_timezone(&zone)
            .date_naive()
            .and_hms_opt(21, 0, 0)
            .and_then(|naive| naive.and_local_timezone(zone).single())
        {
            let end = end.with_timezone(&Utc);
            if end > candidate {
                candidate = end;
            }
        }
    }
    candidate
}

fn item_manifest_path(root: &str, item: &QueueItem) -> Option<PathBuf> {
    let run_id = item.run_id.as_deref()?;
    if !kis_reimport::operator::valid_id(run_id) {
        return None;
    }
    let root_path = Path::new(root).canonicalize().ok()?;
    let parent = kis_reimport::operator::parent(&root_path).ok()?;
    Some(parent.join(run_id).join("manifest.json"))
}

fn item_prepared(root: &str, item: &QueueItem) -> bool {
    item.state == QueueState::Queued
        && item.next_attempt_at.is_none()
        && item.run_id.is_some()
        && item_manifest_path(root, item).is_some_and(|path| path.is_file())
}

fn manifest_calls(root: &str, item: &QueueItem, fallback: u32) -> u32 {
    item_manifest_path(root, item)
        .and_then(|path| fs::read(path).ok())
        .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
        .and_then(|value| value["calls"].as_u64())
        .map(|calls| calls.min(u32::MAX as u64) as u32)
        .unwrap_or(fallback)
}

fn prepared_due_keys(root: &str, queue: &QueueFile, now: DateTime<Utc>) -> Vec<String> {
    due_keys(queue, now)
        .into_iter()
        .filter(|key| {
            queue
                .items
                .get(key)
                .is_some_and(|item| item_prepared(root, item))
        })
        .collect()
}

fn prepared_committed_calls(root: &str, queue: &QueueFile, market: &str) -> u32 {
    queue
        .items
        .values()
        .filter(|item| item.market == market && item_prepared(root, item))
        .map(|item| manifest_calls(root, item, estimated_calls(root, item)))
        .fold(0u32, |total, calls| total.saturating_add(calls))
}

/// True when the window is currently openable and another unprepared due item
/// still fits the provider budget; collection must finish before opening.
fn more_collection_before_window(root: &str, now: DateTime<Utc>) -> Result<bool> {
    let queue = {
        let _guard = QUEUE_LOCK.lock().unwrap();
        load_queue(root)?
    };
    if !window_open_allowed(now, &queue) {
        return Ok(false);
    }
    for key in due_keys(&queue, now) {
        let Some(item) = queue.items.get(&key) else {
            continue;
        };
        if item_prepared(root, item) {
            continue;
        }
        let estimate = estimated_calls(root, item);
        let used = provider_used(&queue, &item.market)
            .saturating_add(prepared_committed_calls(root, &queue, &item.market));
        if used.saturating_add(estimate) <= DAILY_CALL_CAP {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Additive status for ingestion observability and collector control. Null when
/// no automatic maintenance window is requested, applying, or schedule-deferred.
pub(crate) fn maintenance_status(root: &str) -> serde_json::Value {
    maintenance_status_at(root, Utc::now())
}

pub(crate) fn maintenance_status_at(root: &str, now: DateTime<Utc>) -> serde_json::Value {
    if let Some(snapshot) = crate::candle_store::collection_gate::auto_maintenance_snapshot(root) {
        return serde_json::json!({
            "phase": if snapshot.applying { "applying" } else { "waiting" },
            "since": snapshot.since,
            "reason": snapshot.reason,
            "targets": snapshot.targets,
            "next_window_at": serde_json::Value::Null,
        });
    }
    let Ok(queue) = load_queue(root) else {
        return serde_json::Value::Null;
    };
    let prepared: Vec<&QueueItem> = queue
        .items
        .values()
        .filter(|item| item_prepared(root, item))
        .collect();
    if prepared.is_empty() || window_open_allowed(now, &queue) {
        return serde_json::Value::Null;
    }
    let since = prepared
        .iter()
        .filter_map(|item| item.defer_since.clone())
        .min()
        .or_else(|| prepared.iter().map(|item| item.updated_at.clone()).min())
        .unwrap_or_else(|| now.to_rfc3339());
    let next = next_window_open_at(now, &queue);
    serde_json::json!({
        "phase": "deferred",
        "since": since,
        "reason": AUTO_MAINTENANCE_REASON,
        "targets": prepared.len(),
        "next_window_at": next.to_rfc3339(),
    })
}

fn rollback_reservation(
    queue: &mut QueueFile,
    key: &str,
    market: &str,
    estimate: u32,
    now: DateTime<Utc>,
) {
    let used = provider_used(queue, market);
    set_provider_used(queue, market, used.saturating_sub(estimate));
    if let Some(item) = queue.items.get_mut(key) {
        item.attempts = item.attempts.saturating_sub(1);
        item.state = QueueState::Queued;
        item.reserved_calls = 0;
        item.next_attempt_at = None;
        item.updated_at = now.to_rfc3339();
    }
}

fn record_item_failure(
    queue: &mut QueueFile,
    key: &str,
    market: &str,
    estimate: u32,
    actual: u32,
    error: &anyhow::Error,
    now: DateTime<Utc>,
) {
    let used = provider_used(queue, market);
    set_provider_used(
        queue,
        market,
        used.saturating_sub(estimate).saturating_add(actual),
    );
    if let Some(item) = queue.items.get_mut(key) {
        item.last_error = Some(safe_error(&error.to_string()));
        item.defer_reason = None;
        item.defer_since = None;
        item.updated_at = now.to_rfc3339();
        item.reserved_calls = 0;
        if item.attempts >= MAX_ATTEMPTS {
            item.state = QueueState::Failed;
            item.next_attempt_at = None;
        } else {
            item.state = QueueState::Queued;
            let delay = RETRY_DELAYS_SECS
                [(item.attempts.saturating_sub(1) as usize).min(RETRY_DELAYS_SECS.len() - 1)];
            item.next_attempt_at = Some((now + chrono::Duration::seconds(delay)).to_rfc3339());
        }
    }
}

fn defer_keys(root: &str, keys: &[String], reason: &str, now: DateTime<Utc>) -> Result<()> {
    if keys.is_empty() {
        return Ok(());
    }
    let _guard = QUEUE_LOCK.lock().unwrap();
    let mut queue = load_queue(root)?;
    let mut changed = false;
    for key in keys {
        if let Some(item) = queue.items.get_mut(key) {
            defer_pending(item, reason, now);
            changed = true;
        }
    }
    if changed {
        save_queue(root, &queue)?;
    }
    Ok(())
}

fn resume_ingestion_worker_after_release(state: &Arc<EngineState>) {
    #[cfg(test)]
    crate::backfill_util::test_record_worker_start(
        &state.data_root,
        "auto_maintenance_release",
    );
    if state
        .candle_ingestion
        .snapshot()
        .iter()
        .any(|request| request.state == crate::candle_ingestion::RequestState::Queued)
    {
        crate::candle_ingestion::spawn_worker(state.clone());
    }
}

fn paused_tick(root: &str, now: DateTime<Utc>) -> Result<()> {
    let _guard = QUEUE_LOCK.lock().unwrap();
    let mut queue = load_queue(root)?;
    clear_disabled_deferrals(&mut queue);
    for key in due_keys(&queue, now) {
        if let Some(item) = queue.items.get_mut(&key) {
            defer_pending(item, "paused", now);
        }
    }
    if !queue.items.is_empty() {
        save_queue(root, &queue)?;
    }
    Ok(())
}

/// Record a continuous busy/paused deferral. Past the 24-hour wait bound the
/// item becomes a visible failure so the manual "다시 받기" link returns.
fn defer_pending(item: &mut QueueItem, reason: &str, now: DateTime<Utc>) -> bool {
    if item.state == QueueState::Failed {
        return false;
    }
    let since = item
        .defer_since
        .as_deref()
        .and_then(|raw| DateTime::parse_from_rfc3339(raw).ok())
        .map(|at| at.with_timezone(&Utc))
        .unwrap_or(now);
    item.defer_since = Some(since.to_rfc3339());
    item.defer_reason = Some(reason.to_string());
    item.updated_at = now.to_rfc3339();
    if now.signed_duration_since(since) > chrono::Duration::seconds(DEFER_FAIL_AFTER_SECS) {
        item.state = QueueState::Failed;
        item.next_attempt_at = None;
        item.reserved_calls = 0;
        item.last_error = Some(if reason == "paused" {
            "collectors_paused: 수집 일시 정지가 계속되어 적용 구간 없음".into()
        } else {
            "regular_collection_busy: 수집 작업이 계속 바빠 적용 구간 없음".into()
        });
        return true;
    }
    false
}

fn clear_disabled_deferrals(queue: &mut QueueFile) -> bool {
    let mut changed = false;
    for item in queue.items.values_mut() {
        if !collection_enabled_for(&item.market, &item.venue)
            && (item.defer_reason.is_some() || item.defer_since.is_some())
        {
            item.defer_reason = None;
            item.defer_since = None;
            changed = true;
        }
    }
    changed
}

fn due_keys(queue: &QueueFile, now: DateTime<Utc>) -> Vec<String> {
    queue
        .items
        .iter()
        .filter(|(_, item)| {
            item.state != QueueState::Failed
                && collection_enabled_for(&item.market, &item.venue)
                && item
                    .next_attempt_at
                    .as_deref()
                    .and_then(|raw| DateTime::parse_from_rfc3339(raw).ok())
                    .map(|at| at.with_timezone(&Utc) <= now)
                    .unwrap_or(true)
        })
        .map(|(key, _)| key.clone())
        .collect()
}

fn estimated_calls(root: &str, item: &QueueItem) -> u32 {
    if item.market == "us" {
        let rows = fs::read_to_string(Path::new(root).join(&item.coordinate))
            .map(|body| body.lines().filter(|l| !l.trim().is_empty()).count())
            .unwrap_or(0);
        ((rows as u32).div_ceil(500) + 1).max(1).min(512)
    } else {
        let start = NaiveDate::parse_from_str(&item.start, "%Y%m%d").unwrap_or(NaiveDate::MIN);
        let target = NaiveDate::parse_from_str(&item.target, "%Y%m%d").unwrap_or(start);
        let days = (target - start).num_days().max(0);
        ((days / 90 + 1) as u32 + 1).max(1).min(512)
    }
}

fn provider_used(queue: &QueueFile, market: &str) -> u32 {
    if market == "us" { queue.ls_calls_used } else { queue.kis_calls_used }
}
fn set_provider_used(queue: &mut QueueFile, market: &str, value: u32) {
    if market == "us" { queue.ls_calls_used = value; } else { queue.kis_calls_used = value; }
}

fn budget_day(now: DateTime<Utc>) -> String {
    now.format("%Y-%m-%d").to_string()
}

fn run_spec(root: &str, item: &QueueItem) -> Result<RunSpec> {
    let run_id = item
        .run_id
        .clone()
        .unwrap_or_else(|| run_id_for(item, item.attempts.max(1)));
    Ok(RunSpec {
        run_id,
        code_version: format!("{}-AUTO-D548", env!("CARGO_PKG_VERSION")),
        coordinates: vec![Coordinate {
            venue: item.venue.clone(),
            period: "D".into(),
            code: item.symbol.clone(),
            start: item.start.clone(),
            target: item.target.clone(),
            path: Some(item.coordinate.clone()),
        }],
        row_exception_approval: None,
        badrow_policy: Some(crate::provider_bad_rows::policy::current(root)?),
    })
}

enum PrepareOutcome {
    Ready,
    Deferred(&'static str),
    Failed(anyhow::Error),
}

enum ApplyOutcome {
    Done { calls: u32 },
    Deferred(&'static str),
    Failed(anyhow::Error),
}

/// Collection runs outside maintenance. Only the apply window is serialized.
async fn prepare_item(state: &Arc<EngineState>, item: &QueueItem) -> PrepareOutcome {
    let root = state.data_root.as_str();
    if !collection_enabled_for(&item.market, &item.venue) {
        return PrepareOutcome::Deferred("collection_off");
    }
    if crate::candle_store::collection_gate::paused(root) {
        return PrepareOutcome::Deferred("paused");
    }
    if crate::candle_store::collection_gate::is_shutting_down(root) {
        return PrepareOutcome::Deferred("shutdown");
    }
    let spec = match run_spec(root, item) {
        Ok(spec) => spec,
        Err(error) => return PrepareOutcome::Failed(error),
    };
    let root_path = match Path::new(root).canonicalize() {
        Ok(path) => path,
        Err(error) => return PrepareOutcome::Failed(error.into()),
    };
    let parent = match kis_reimport::operator::parent(&root_path) {
        Ok(parent) => parent,
        Err(error) => return PrepareOutcome::Failed(error),
    };
    if let Err(error) = fs::create_dir_all(&parent) {
        return PrepareOutcome::Failed(error.into());
    }
    let ls = if item.market == "us" { state.ls_auth.as_ref() } else { None };
    let manifest = match kis_reimport::collect_with_ls(
        &parent,
        &root_path,
        &state.gateway_internal_url,
        &spec,
        ls,
    )
    .await
    {
        Ok(manifest) => manifest,
        Err(error) => return PrepareOutcome::Failed(error),
    };
    let Some(candidate) = manifest.candidates.first() else {
        return PrepareOutcome::Failed(anyhow::anyhow!("auto reimport candidate missing"));
    };
    if !candidate.comparison.eligible {
        return PrepareOutcome::Failed(anyhow::anyhow!(
            "auto_reimport_ineligible: {:?}",
            candidate.comparison.reasons
        ));
    }
    if !collection_enabled_for(&item.market, &item.venue) {
        return PrepareOutcome::Deferred("collection_off");
    }
    if crate::candle_store::collection_gate::paused(root) {
        return PrepareOutcome::Deferred("paused");
    }
    if crate::candle_store::collection_gate::is_shutting_down(root) {
        return PrepareOutcome::Deferred("shutdown");
    }
    PrepareOutcome::Ready
}

/// Existing U10 apply/settle engine, called with a real maintenance scope held.
async fn apply_prepared(
    state: &Arc<EngineState>,
    item: &QueueItem,
    estimate: u32,
) -> ApplyOutcome {
    let root = state.data_root.as_str();
    if !collection_enabled_for(&item.market, &item.venue) {
        return ApplyOutcome::Deferred("collection_off");
    }
    if crate::candle_store::collection_gate::paused(root) {
        return ApplyOutcome::Deferred("paused");
    }
    if crate::candle_store::collection_gate::is_shutting_down(root) {
        return ApplyOutcome::Deferred("shutdown");
    }
    let spec = match run_spec(root, item) {
        Ok(spec) => spec,
        Err(error) => return ApplyOutcome::Failed(error),
    };
    match kis_reimport::operator::auto_apply(
        root,
        &spec.run_id,
        &spec,
        Some(state.candle_ingestion.as_ref()),
    )
    .await
    {
        Ok(_) => ApplyOutcome::Done {
            calls: manifest_calls(root, item, estimate),
        },
        Err(error) if maintenance_busy(&error) => {
            ApplyOutcome::Deferred("regular_collection_busy")
        }
        Err(error) => ApplyOutcome::Failed(error),
    }
}

#[derive(Clone)]
struct WindowCandidate {
    key: String,
    estimate: u32,
}

fn window_candidates(root: &str, queue: &QueueFile, now: DateTime<Utc>) -> Vec<WindowCandidate> {
    let mut selected = Vec::new();
    let mut planned: BTreeMap<String, u32> = BTreeMap::new();
    for key in prepared_due_keys(root, queue, now) {
        let Some(item) = queue.items.get(&key) else {
            continue;
        };
        let estimate = estimated_calls(root, item);
        let market = item.market.clone();
        let base = provider_used(queue, &market);
        let extra = planned.get(&market).copied().unwrap_or(0);
        if base.saturating_add(extra).saturating_add(estimate) > DAILY_CALL_CAP {
            continue;
        }
        *planned.entry(market).or_default() += estimate;
        selected.push(WindowCandidate { key, estimate });
    }
    selected
}

/// Apply every prepared item in one maintenance window after draining writers.
async fn open_and_apply_window(
    state: &Arc<EngineState>,
    base_now: DateTime<Utc>,
    started: Instant,
    wait_duration: Duration,
) -> Result<usize> {
    let root = state.data_root.as_str();
    let effective = effective_now(base_now, started);
    let candidates = {
        let root_owned = root.to_string();
        tokio::task::spawn_blocking(move || -> Result<Vec<WindowCandidate>> {
            let queue = {
                let _guard = QUEUE_LOCK.lock().unwrap();
                load_queue(&root_owned)?
            };
            let due = due_keys(&queue, effective);
            let prepared: Vec<String> = due
                .into_iter()
                .filter(|key| {
                    queue
                        .items
                        .get(key)
                        .is_some_and(|item| item_prepared(&root_owned, item))
                })
                .collect();
            if prepared.is_empty() {
                return Ok(Vec::new());
            }
            if !window_open_allowed(effective, &queue) {
                let _guard = QUEUE_LOCK.lock().unwrap();
                let mut queue = load_queue(&root_owned)?;
                let mut changed = false;
                for key in &prepared {
                    if let Some(item) = queue.items.get_mut(key) {
                        defer_pending(item, "regular_collection_busy", base_now);
                        changed = true;
                    }
                }
                if changed {
                    save_queue(&root_owned, &queue)?;
                }
                return Ok(Vec::new());
            }
            Ok(window_candidates(&root_owned, &queue, effective))
        })
        .await
        .map_err(|error| anyhow::anyhow!("basis_reimport_worker_panicked: {error}"))??
    };
    if candidates.is_empty() {
        return Ok(0);
    }
    let keys: Vec<String> = candidates.iter().map(|candidate| candidate.key.clone()).collect();
    if crate::candle_store::collection_gate::paused(root) {
        defer_keys(root, &keys, "paused", base_now)?;
        return Ok(0);
    }
    if crate::candle_store::collection_gate::is_shutting_down(root) {
        defer_keys(root, &keys, "regular_collection_busy", base_now)?;
        return Ok(0);
    }
    if crate::candle_store::collection_gate::maintenance_or_retirement_active(root) {
        defer_keys(root, &keys, "regular_collection_busy", base_now)?;
        return Ok(0);
    }
    let mut request = match crate::candle_store::collection_gate::request_auto_maintenance(
        root,
        effective.to_rfc3339(),
        AUTO_MAINTENANCE_REASON,
        keys.len(),
    ) {
        Ok(request) => request,
        Err(error) if maintenance_busy(&error) => {
            defer_keys(root, &keys, "regular_collection_busy", base_now)?;
            return Ok(0);
        }
        Err(error) => return Err(error),
    };
    let wait_started = Instant::now();
    tracing::info!(
        phase = "start",
        targets = keys.len(),
        since = %effective.to_rfc3339(),
        "auto basis reimport maintenance drain wait started"
    );
    let deadline = wait_started + wait_duration;
    let mut maintenance = None;
    let mut abort_reason = None;
    let mut timed_out = false;
    while maintenance.is_none() {
        let changed = crate::candle_store::collection_gate::changed(root);
        let notified = changed.notified();
        tokio::pin!(notified);
        notified.as_mut().enable();
        let current = effective_now(base_now, started);
        if crate::candle_store::collection_gate::auto_maintenance_snapshot(root).is_none() {
            abort_reason = Some("regular_collection_busy");
            break;
        }
        if crate::candle_store::collection_gate::paused(root) {
            abort_reason = Some("paused");
            break;
        }
        if crate::candle_store::collection_gate::is_shutting_down(root) {
            abort_reason = Some("regular_collection_busy");
            break;
        }
        if crate::candle_store::collection_gate::maintenance_or_retirement_active(root) {
            abort_reason = Some("regular_collection_busy");
            break;
        }
        if kr_settlement_imminent(current) {
            abort_reason = Some("regular_collection_busy");
            break;
        }
        if Instant::now() >= deadline {
            abort_reason = Some("regular_collection_busy");
            timed_out = true;
            break;
        }
        match request.try_acquire() {
            Ok(Some(guard)) => {
                maintenance = Some(guard);
                break;
            }
            Ok(None) => {}
            Err(error) => return Err(error),
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        tokio::select! {
            _ = &mut notified => {}
            _ = tokio::time::sleep(remaining.min(Duration::from_millis(250))) => {}
        }
    }
    let Some(maintenance) = maintenance else {
        drop(request);
        let reason = abort_reason.unwrap_or("regular_collection_busy");
        let elapsed_ms = wait_started.elapsed().as_millis() as u64;
        if timed_out {
            tracing::warn!(
                phase = "timeout",
                targets = keys.len(),
                elapsed_ms,
                "auto basis reimport maintenance drain wait timed out"
            );
        } else {
            tracing::warn!(
                phase = "released",
                targets = keys.len(),
                elapsed_ms,
                reason,
                "auto basis reimport maintenance drain wait released without window"
            );
        }
        let release_now = effective_now(base_now, started);
        defer_keys(root, &keys, reason, release_now)?;
        resume_ingestion_worker_after_release(state);
        return Ok(0);
    };
    drop(request);
    tracing::info!(
        phase = "complete",
        targets = keys.len(),
        elapsed_ms = wait_started.elapsed().as_millis() as u64,
        "auto basis reimport maintenance drain complete"
    );
    let result = maintenance
        .scope(apply_window_items(state, base_now, started))
        .await;
    drop(maintenance);
    tracing::info!(
        phase = "released",
        targets = keys.len(),
        elapsed_ms = wait_started.elapsed().as_millis() as u64,
        "auto basis reimport maintenance window released"
    );
    resume_ingestion_worker_after_release(state);
    result
}

async fn apply_window_items(
    state: &Arc<EngineState>,
    base_now: DateTime<Utc>,
    started: Instant,
) -> Result<usize> {
    let root = state.data_root.as_str();
    if crate::candle_store::collection_gate::paused(root)
        || crate::candle_store::collection_gate::is_shutting_down(root)
    {
        return Ok(0);
    }
    let effective = effective_now(base_now, started);
    let candidates = {
        let root_owned = root.to_string();
        tokio::task::spawn_blocking(move || -> Result<Vec<WindowCandidate>> {
            let queue = {
                let _guard = QUEUE_LOCK.lock().unwrap();
                load_queue(&root_owned)?
            };
            let selected = window_candidates(&root_owned, &queue, effective);
            if selected.is_empty() {
                return Ok(selected);
            }
            let _guard = QUEUE_LOCK.lock().unwrap();
            let mut queue = load_queue(&root_owned)?;
            queue.last_maintenance_window_at = Some(effective.to_rfc3339());
            save_queue(&root_owned, &queue)?;
            Ok(selected)
        })
        .await
        .map_err(|error| anyhow::anyhow!("basis_reimport_worker_panicked: {error}"))??
    };
    let mut processed = 0usize;
    for candidate in candidates {
        if crate::candle_store::collection_gate::paused(root)
            || crate::candle_store::collection_gate::is_shutting_down(root)
        {
            break;
        }
        let WindowCandidate { key, estimate } = candidate;
        let item = {
            let root_owned = root.to_string();
            let key_owned = key.clone();
            tokio::task::spawn_blocking(move || -> Result<Option<QueueItem>> {
                let item = {
                    let _guard = QUEUE_LOCK.lock().unwrap();
                    load_queue(&root_owned)?.items.get(&key_owned).cloned()
                };
                let Some(mut item) = item else {
                    return Ok(None);
                };
                if !item_prepared(&root_owned, &item) {
                    return Ok(None);
                }
                let _guard = QUEUE_LOCK.lock().unwrap();
                let mut queue = load_queue(&root_owned)?;
                let Some(current) = queue.items.get(&key_owned).cloned() else {
                    return Ok(None);
                };
                item = current;
                let used = provider_used(&queue, &item.market);
                if used.saturating_add(estimate) > DAILY_CALL_CAP {
                    return Ok(None);
                }
                set_provider_used(&mut queue, &item.market, used + estimate);
                item.attempts = item.attempts.saturating_add(1);
                item.state = QueueState::Running;
                item.updated_at = base_now.to_rfc3339();
                if item.run_id.is_none() {
                    item.run_id = Some(run_id_for(&item, item.attempts));
                }
                item.reserved_calls = estimate;
                queue.items.insert(key_owned.clone(), item.clone());
                save_queue(&root_owned, &queue)?;
                Ok(Some(item))
            })
            .await
            .map_err(|error| anyhow::anyhow!("basis_reimport_worker_panicked: {error}"))??
        };
        let Some(item) = item else {
            continue;
        };
        let outcome = apply_prepared(state, &item, estimate).await;
        let failed_actual = match &outcome {
            ApplyOutcome::Failed(_) => {
                let (root_owned, failed_item) = (root.to_string(), item.clone());
                Some(
                    tokio::task::spawn_blocking(move || {
                        manifest_calls(&root_owned, &failed_item, estimate)
                    })
                    .await
                    .unwrap_or(estimate),
                )
            }
            _ => None,
        };
        let _guard = QUEUE_LOCK.lock().unwrap();
        let mut queue = load_queue(root)?;
        let mut stop_window = false;
        match outcome {
            ApplyOutcome::Done { calls } => {
                let used = provider_used(&queue, &item.market);
                set_provider_used(
                    &mut queue,
                    &item.market,
                    used.saturating_sub(estimate).saturating_add(calls),
                );
                queue.items.remove(&key);
                processed += 1;
            }
            ApplyOutcome::Deferred(reason) => {
                let used = provider_used(&queue, &item.market);
                set_provider_used(&mut queue, &item.market, used.saturating_sub(estimate));
                if let Some(current) = queue.items.get_mut(&key) {
                    current.attempts = current.attempts.saturating_sub(1);
                    current.state = QueueState::Queued;
                    current.reserved_calls = 0;
                    current.next_attempt_at = None;
                    current.updated_at = base_now.to_rfc3339();
                    if reason == "collection_off" {
                        current.defer_reason = Some("collection_off".into());
                        current.defer_since = None;
                    } else {
                        defer_pending(current, reason, base_now);
                    }
                }
                stop_window = true;
            }
            ApplyOutcome::Failed(error) => {
                let actual = failed_actual.unwrap_or(estimate);
                record_item_failure(
                    &mut queue,
                    &key,
                    &item.market,
                    estimate,
                    actual,
                    &error,
                    base_now,
                );
                processed += 1;
            }
        }
        save_queue(root, &queue)?;
        if stop_window {
            break;
        }
    }
    Ok(processed)
}

/// BT #150/#154: one bounded reconciliation pass. Best-effort update-hook enqueue
/// failures leave the active checkpoint marker; the 30-second worker tick calls
/// this to recreate any missing queued item and drop resolved entries.
pub(crate) fn safety_net_once(root: &str) -> Result<usize> {
    let snapshot = {
        let _guard = QUEUE_LOCK.lock().unwrap();
        load_queue(root)?
    };
    let active = active_reconcile_states(root);
    let existing_keys = snapshot.items.keys().cloned().collect();
    let (keys, planned) =
        reconcile_candidates(root, active, &existing_keys, snapshot.items.len());
    let _guard = QUEUE_LOCK.lock().unwrap();
    let mut queue = load_queue(root)?;
    merge_reconcile(&mut queue, &keys, planned);
    save_queue(root, &queue)?;
    Ok(queue.items.len())
}

/// Process prepared items in one bounded maintenance window. Collection itself
/// stays outside maintenance; a window is requested only when prepared manifests
/// exist and the interval/settlement schedule allows it.
pub(crate) async fn process_once_at(
    state: &Arc<EngineState>,
    now: DateTime<Utc>,
) -> Result<usize> {
    process_once_at_with_drain_wait(
        state,
        now,
        crate::candle_store::collection_gate::MAINTENANCE_DRAIN_WAIT,
    )
    .await
}

enum TickAction {
    Idle,
    Collect {
        key: String,
        item: QueueItem,
        estimate: u32,
    },
    Window,
}

struct TickFacts {
    estimates: BTreeMap<String, u32>,
    prepared: BTreeSet<String>,
    manifest_calls: BTreeMap<String, u32>,
}

/// All checkpoint, manifest, coordinate-plan and ledger I/O for one queue
/// tick runs here (called from `spawn_blocking`); `QUEUE_LOCK` surrounds only
/// the small `queue.json` read/merge/atomic-save steps.
fn compute_tick_action(
    root: &str,
    day: &str,
    loop_now: DateTime<Utc>,
) -> Result<TickAction> {
    use crate::candle_store::collection_gate as gate;
    let snapshot = {
        let _guard = QUEUE_LOCK.lock().unwrap();
        load_queue(root)?
    };
    let active = active_reconcile_states(root);
    let existing_keys: BTreeSet<String> = snapshot.items.keys().cloned().collect();
    let (keys, planned) =
        reconcile_candidates(root, active, &existing_keys, snapshot.items.len());
    let queue = {
        let _guard = QUEUE_LOCK.lock().unwrap();
        let mut queue = load_queue(root)?;
        clear_disabled_deferrals(&mut queue);
        merge_reconcile(&mut queue, &keys, planned);
        if queue.budget_day != day {
            queue.budget_day = day.to_string();
            queue.ls_calls_used = 0;
            queue.kis_calls_used = 0;
        }
        save_queue(root, &queue)?;
        queue
    };
    let due = due_keys(&queue, loop_now);
    let maintenance = gate::maintenance_or_retirement_active(root);
    let mut estimates = BTreeMap::new();
    for key in &due {
        if let Some(item) = queue.items.get(key) {
            estimates.insert(key.clone(), estimated_calls(root, item));
        }
    }
    let mut prepared = BTreeSet::new();
    let mut manifest_calls_map = BTreeMap::new();
    for (key, item) in &queue.items {
        if item_prepared(root, item) {
            prepared.insert(key.clone());
            let estimate = *estimates
                .entry(key.clone())
                .or_insert_with(|| estimated_calls(root, item));
            manifest_calls_map.insert(key.clone(), manifest_calls(root, item, estimate));
        }
    }
    let facts = TickFacts {
        estimates,
        prepared,
        manifest_calls: manifest_calls_map,
    };
    let action = {
        let _guard = QUEUE_LOCK.lock().unwrap();
        let mut queue = load_queue(root)?;
        let due = due_keys(&queue, loop_now);
        if maintenance {
            for key in &due {
                let Some(item) = queue.items.get(key) else {
                    continue;
                };
                let estimate = facts.estimates.get(key).copied().unwrap_or(0);
                if provider_used(&queue, &item.market).saturating_add(estimate)
                    > DAILY_CALL_CAP
                {
                    continue;
                }
                if let Some(item) = queue.items.get_mut(key) {
                    defer_pending(item, "regular_collection_busy", loop_now);
                }
            }
            save_queue(root, &queue)?;
            return Ok(TickAction::Idle);
        }
        let prepared_due: Vec<String> = due
            .iter()
            .filter(|key| facts.prepared.contains(*key) && queue.items.contains_key(*key))
            .cloned()
            .collect();
        let allowed = window_open_allowed(loop_now, &queue);
        let mut chosen: Option<(String, QueueItem, u32)> = None;
        for key in &due {
            let Some(item) = queue.items.get(key) else {
                continue;
            };
            if facts.prepared.contains(key) {
                continue;
            }
            let estimate = facts.estimates.get(key).copied().unwrap_or(0);
            let market = item.market.clone();
            let baseline = provider_used(&queue, &market);
            let committed = queue
                .items
                .iter()
                .filter(|(k, item)| item.market == market && facts.prepared.contains(*k))
                .map(|(k, _)| facts.manifest_calls.get(k).copied().unwrap_or(0))
                .fold(0u32, |total, calls| total.saturating_add(calls));
            let used = baseline.saturating_add(committed);
            if used.saturating_add(estimate) > DAILY_CALL_CAP {
                continue;
            }
            set_provider_used(&mut queue, &market, baseline.saturating_add(estimate));
            if let Some(item) = queue.items.get_mut(key) {
                item.reserved_calls = estimate;
                item.attempts = item.attempts.saturating_add(1);
                item.state = QueueState::Running;
                item.updated_at = loop_now.to_rfc3339();
                item.run_id = Some(run_id_for(item, item.attempts));
                item.next_attempt_at = None;
                chosen = Some((key.clone(), item.clone(), estimate));
            }
            break;
        }
        let action = if let Some((key, item, estimate)) = chosen {
            TickAction::Collect {
                key,
                item,
                estimate,
            }
        } else if !prepared_due.is_empty() && allowed {
            TickAction::Window
        } else if !prepared_due.is_empty() && !allowed {
            for key in &prepared_due {
                if let Some(item) = queue.items.get_mut(key) {
                    defer_pending(item, "regular_collection_busy", loop_now);
                }
            }
            TickAction::Idle
        } else {
            TickAction::Idle
        };
        save_queue(root, &queue)?;
        action
    };
    Ok(action)
}

pub(crate) async fn process_once_at_with_drain_wait(
    state: &Arc<EngineState>,
    now: DateTime<Utc>,
    wait_duration: Duration,
) -> Result<usize> {
    use crate::candle_store::collection_gate as gate;
    let root = state.data_root.as_str();
    if gate::is_shutting_down(root) {
        return Ok(0);
    }
    if gate::paused(root) {
        paused_tick(root, now)?;
        return Ok(0);
    }
    let started = Instant::now();
    let day = budget_day(now);
    'tick: loop {
        let loop_now = effective_now(now, started);
        let action = {
            let root = root.to_string();
            let day = day.clone();
            tokio::task::spawn_blocking(move || compute_tick_action(&root, &day, loop_now))
                .await
                .map_err(|error| anyhow::anyhow!("basis_reimport_worker_panicked: {error}"))??
        };
        match action {
            TickAction::Idle => return Ok(0),
            TickAction::Window => {
                return open_and_apply_window(state, now, started, wait_duration).await;
            }
            TickAction::Collect {
                key,
                item,
                estimate,
            } => {
                let outcome = prepare_item(state, &item).await;
                match outcome {
                    PrepareOutcome::Ready => {
                        {
                            let _guard = QUEUE_LOCK.lock().unwrap();
                            let mut queue = load_queue(root)?;
                            rollback_reservation(
                                &mut queue,
                                &key,
                                &item.market,
                                estimate,
                                loop_now,
                            );
                            save_queue(root, &queue)?;
                        }
                        let effective = effective_now(now, started);
                        if gate::paused(root) {
                            paused_tick(root, effective)?;
                            return Ok(0);
                        }
                        if gate::is_shutting_down(root) {
                            return Ok(0);
                        }
                        if gate::maintenance_or_retirement_active(root) {
                            let (root_owned, effective_copy) =
                                (root.to_string(), effective);
                            let keys = tokio::task::spawn_blocking(move || {
                                let queue = {
                                    let _guard = QUEUE_LOCK.lock().unwrap();
                                    load_queue(&root_owned)
                                };
                                queue
                                    .map(|queue| {
                                        prepared_due_keys(&root_owned, &queue, effective_copy)
                                    })
                                    .unwrap_or_default()
                            })
                            .await
                            .unwrap_or_default();
                            defer_keys(root, &keys, "regular_collection_busy", now)?;
                            return Ok(0);
                        }
                        // Collect every budget-runnable unprepared due item in
                        // this tick before opening the single apply window.
                        let root_owned = root.to_string();
                        let more = tokio::task::spawn_blocking(move || {
                            more_collection_before_window(&root_owned, effective)
                        })
                        .await
                        .map_err(|error| {
                            anyhow::anyhow!("basis_reimport_worker_panicked: {error}")
                        })??;
                        if more {
                            continue 'tick;
                        }
                        return open_and_apply_window(state, now, started, wait_duration).await;
                    }
                    PrepareOutcome::Deferred(reason) => {
                        let _guard = QUEUE_LOCK.lock().unwrap();
                        let mut queue = load_queue(root)?;
                        rollback_reservation(&mut queue, &key, &item.market, estimate, loop_now);
                        if let Some(current) = queue.items.get_mut(&key) {
                            if reason == "collection_off" {
                                current.defer_reason = Some("collection_off".into());
                                current.defer_since = None;
                            } else {
                                defer_pending(current, reason, loop_now);
                            }
                        }
                        save_queue(root, &queue)?;
                        return Ok(0);
                    }
                    PrepareOutcome::Failed(error) => {
                        let (root_owned, failed_item) = (root.to_string(), item.clone());
                        let actual = tokio::task::spawn_blocking(move || {
                            manifest_calls(&root_owned, &failed_item, estimate)
                        })
                        .await
                        .unwrap_or(estimate);
                        let _guard = QUEUE_LOCK.lock().unwrap();
                        let mut queue = load_queue(root)?;
                        record_item_failure(
                            &mut queue,
                            &key,
                            &item.market,
                            estimate,
                            actual,
                            &error,
                            loop_now,
                        );
                        save_queue(root, &queue)?;
                        return Ok(1);
                    }
                }
            }
        }
    }
}

pub(crate) async fn process_once(state: &Arc<EngineState>) -> Result<usize> {
    process_once_at(state, Utc::now()).await
}

pub(crate) fn spawn_worker(state: Arc<EngineState>) {
    tokio::spawn(async move {
        loop {
            if crate::candle_store::collection_gate::is_shutting_down(&state.data_root) {
                break;
            }
            if let Err(error) = process_once(&state).await {
                tracing::warn!(error = %safe_error(&error.to_string()), "basis automatic reimport queue pending");
            }
            tokio::select! {
                _ = crate::candle_store::collection_gate::wait_for_shutdown(&state.data_root) => break,
                _ = tokio::time::sleep(std::time::Duration::from_secs(WORKER_TICK_SECS)) => {}
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::basis_change::BasisChange;
    use crate::candle_store::{UpdateCoverageState, UpdateExecutionState, UpdateProgress};

    fn active_state(symbol: &str) -> UpdateCoordinateState {
        UpdateCoordinateState {
            campaign_id: "campaign".into(),
            market: "kr".into(),
            venue: "krx".into(),
            symbol: symbol.into(),
            timeframe: "D".into(),
            bucket_id: "D:2026-09-04".into(),
            basis_change: Some(BasisChange {
                detected_at: "2026-12-15T01:00:00Z".into(),
                reference_bucket: Some("2026-09-04".into()),
                ratio: Some(0.99),
                issue_kind: Some("basis_other".into()),
            }),
            last_error_class: "basis_mismatch".into(),
            coverage_state: UpdateCoverageState::MissingRetryable,
            execution_state: UpdateExecutionState::Settled,
            resolved_at: None,
            was_isolated: true,
            ..Default::default()
        }
    }

    fn write_checkpoint(root: &str, states: &[&str]) {
        let mut progress = UpdateProgress::default();
        for symbol in states {
            progress.coordinates.insert(
                format!("campaign:equity:kr:krx:{symbol}:D:D:2026-09-04"),
                active_state(symbol),
            );
        }
        let path = Path::new(root).join("candle-store/_update.json");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, serde_json::to_vec(&progress).unwrap()).unwrap();
    }

    #[test]
    fn bt154_best_effort_enqueue_failure_is_recovered_by_safety_net_and_cleared_on_resolution() {
        let dir = crate::test_temp::TestTempDir::new("bt154-safety");
        let root = dir.to_str().unwrap();
        write_checkpoint(root, &["005930"]);
        fail_next_enqueue();
        let error = enqueue_from_state(root, &active_state("005930"), None).unwrap_err();
        assert!(error.to_string().contains("injected enqueue failure"));
        assert_eq!(safety_net_once(root).unwrap(), 1, "30-second safety net must enqueue");
        let statuses = status_snapshot(root);
        assert_eq!(
            statuses.get(&("kr".into(), "krx".into(), "005930".into(), "D".into())),
            Some(&"reimporting")
        );
        // Resolution clears the active checkpoint marker; next reconcile drops the queue item.
        write_checkpoint(root, &[]);
        assert_eq!(safety_net_once(root).unwrap(), 0);
        assert!(status_snapshot(root).is_empty());
    }

    #[test]
    fn bt154_unchanged_checkpoints_are_not_reparsed_on_next_tick() {
        let dir = crate::test_temp::TestTempDir::new("bt154-cache");
        let root = dir.to_str().unwrap();
        write_checkpoint(root, &["005930"]);
        let before = active_checkpoint_parse_count();
        assert_eq!(safety_net_once(root).unwrap(), 1);
        assert_eq!(active_checkpoint_parse_count() - before, 1);
        assert_eq!(safety_net_once(root).unwrap(), 1);
        assert_eq!(
            active_checkpoint_parse_count() - before,
            1,
            "unchanged checkpoint files must not be reparsed"
        );
        write_checkpoint(root, &["005930", "000660"]);
        assert_eq!(safety_net_once(root).unwrap(), 2);
        assert_eq!(
            active_checkpoint_parse_count() - before,
            2,
            "a changed checkpoint file is parsed on the next tick"
        );
    }

    #[tokio::test]
    async fn bt154_queue_cap_keeps_extra_active_coordinates_out_of_auto_queue() {
        let dir = crate::test_temp::TestTempDir::new("bt154-cap");
        let root = dir.to_str().unwrap();
        write_checkpoint(root, &["000660"]);
        let mut queue = QueueFile {
            budget_day: "2026-12-15".into(),
            ..Default::default()
        };
        for index in 0..QUEUE_CAP {
            let symbol = format!("{index:06}");
            let key = queue_key("kr", "krx", &symbol, "D");
            queue.items.insert(
                key,
                QueueItem {
                    coordinate: format!("candle-store/krx/D/{symbol}.csv"),
                    market: "kr".into(),
                    venue: "krx".into(),
                    symbol,
                    security_key: None,
                    period: "D".into(),
                    start: "19850101".into(),
                    target: "20260904".into(),
                    detected_at: "2026-12-15T01:00:00Z".into(),
                    state: QueueState::Queued,
                    attempts: 0,
                    next_attempt_at: None,
                    run_id: None,
                    last_error: None,
                    updated_at: "2026-12-15T01:00:00Z".into(),
                    reserved_calls: 0,
                    episode_id: new_episode_id(),
                    defer_reason: None,
                    defer_since: None,
                },
            );
        }
        save_queue(root, &queue).unwrap();
        enqueue_from_state(root, &active_state("000660"), None).unwrap();
        let after = load_queue(root).unwrap();
        assert_eq!(after.items.len(), QUEUE_CAP, "cap must not be exceeded");
        assert!(!after.items.contains_key(&queue_key("kr", "krx", "000660", "D")));
        // The checkpoint marker remains so #150 visibility is not lost (fail-soft status None).
        let active = crate::basis_change::load_active_changes(root);
        assert_eq!(active.len(), 1);
        assert_eq!(active[0].symbol, "000660");
        assert_eq!(active[0].auto_reimport, None, "cap overflow stays on the manual list");
        // Summary response uses the same status: item present, auto_reimport null.
        let summary_dir = crate::test_temp::TestTempDir::new("bt154-cap-summary");
        let summary_root = summary_dir.to_str().unwrap();
        let mut summary_state = active_state("a");
        summary_state.campaign_id = "campaign-current".into();
        summary_state.asset = "equity".into();
        summary_state.market = "kr".into();
        summary_state.venue = "krx".into();
        crate::ingestion_observability::write_basis_summary_fixture(
            summary_root,
            true,
            &serde_json::to_value(&summary_state).unwrap(),
        );
        let summary_queue_path = Path::new(summary_root).join("candle-ingestion/basis-reimport/queue.json");
        fs::create_dir_all(summary_queue_path.parent().unwrap()).unwrap();
        fs::write(&summary_queue_path, serde_json::to_string(&queue).unwrap()).unwrap();
        let summary = crate::ingestion_observability::summary_handler_for_test(summary_root).await;
        let item = &summary["basis_changes"]["items"][0];
        assert_eq!(summary["basis_changes"]["total"], 1, "{summary}");
        assert_eq!(item["symbol"], "a", "{summary}");
        assert!(item["auto_reimport"].is_null(), "cap overflow: manual reimport only: {summary}");

        // Safety-net reconcile (same path as the 30s worker tick) must also keep
        // an overflow active coordinate on the list with no queue status.
        let dir2 = crate::test_temp::TestTempDir::new("bt154-cap-net");
        let root2 = dir2.to_str().unwrap();
        let symbols: Vec<String> = (0..QUEUE_CAP + 1).map(|i| format!("{i:06}")).collect();
        let refs: Vec<&str> = symbols.iter().map(String::as_str).collect();
        write_checkpoint(root2, &refs);
        assert_eq!(safety_net_once(root2).unwrap(), QUEUE_CAP);
        let active2 = crate::basis_change::load_active_changes(root2);
        assert_eq!(active2.len(), QUEUE_CAP + 1);
        assert_eq!(active2.iter().filter(|item| item.auto_reimport.is_none()).count(), 1);
        assert_eq!(active2.iter().filter(|item| item.auto_reimport.as_deref() == Some("reimporting")).count(), QUEUE_CAP);
    }

    #[test]
    fn bt154_non_price_basis_hold_is_not_auto_enqueued() {
        let dir = crate::test_temp::TestTempDir::new("bt154-nonprice");
        let root = dir.to_str().unwrap();
        let mut state = active_state("005930");
        state.last_error_class = "basis_mismatch".into();
        state.last_error = "basis_mismatch: existing basis unproved/incompatible".into();
        state.basis_change = Some(BasisChange {
            detected_at: "2026-12-15T01:00:00Z".into(),
            reference_bucket: None,
            ratio: None,
            issue_kind: Some("basis_other".into()),
        });
        let mut progress = UpdateProgress::default();
        progress.coordinates.insert(
            "campaign:equity:kr:krx:005930:D:D:2026-09-04".into(),
            state.clone(),
        );
        let path = Path::new(root).join("candle-store/_update.json");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, serde_json::to_vec(&progress).unwrap()).unwrap();
        enqueue_from_state(root, &state, None).unwrap();
        assert_eq!(safety_net_once(root).unwrap(), 0, "non-price hold stays manual only");
        let active = crate::basis_change::load_active_changes(root);
        assert_eq!(active.len(), 1);
        assert_eq!(active[0].auto_reimport, None);
        // Period-finality uncertainty stays on the manual list even when the
        // stored detail carries a bucket/ratio and the worker reconciles again.
        state.basis_change = Some(BasisChange {
            detected_at: "2026-12-15T01:00:00Z".into(),
            reference_bucket: Some("2026-09-04".into()),
            ratio: Some(0.5),
            issue_kind: Some("ls_period_unconfirmed".into()),
        });
        state.last_error = "basis_mismatch: LS 마지막 기간 봉 확정 미확인 — 한투 재적재(U10) 시 정리".into();
        progress.coordinates.insert(
            "campaign:equity:kr:krx:005930:D:D:2026-09-04".into(),
            state.clone(),
        );
        fs::write(&path, serde_json::to_vec(&progress).unwrap()).unwrap();
        enqueue_from_state(root, &state, None).unwrap();
        assert_eq!(safety_net_once(root).unwrap(), 0, "unconfirmed period hold stays manual only");
        let active = crate::basis_change::load_active_changes(root);
        assert_eq!(active.len(), 1);
        assert_eq!(active[0].auto_reimport, None);
    }

    fn write_legacy_basis_checkpoint(
        root: &str,
        entries: &[(&str, &str, &str, bool)],
    ) {
        let mut coordinates = serde_json::Map::new();
        for (symbol, timeframe, last_error, with_basis_change) in entries {
            let mut state = serde_json::json!({
                "campaign_id": "campaign-legacy",
                "market": "kr",
                "venue": "krx",
                "symbol": symbol,
                "timeframe": timeframe,
                "bucket_id": "D:2026-12-15",
                "coverage_state": "missing_retryable",
                "execution_state": "settled",
                "resolved_at": null,
                "was_isolated": true,
                "last_error_class": "basis_mismatch",
                "last_error": last_error,
                "last_seen_at": "2026-12-15T01:00:00Z"
            });
            if *with_basis_change {
                state["basis_change"] = serde_json::json!({
                    "detected_at": "2026-12-15T01:00:00Z",
                    "issue_kind": "basis_other"
                });
            }
            coordinates.insert(
                format!("campaign:equity:kr:krx:{symbol}:{timeframe}:D:2026-12-15"),
                state,
            );
        }
        let path = Path::new(root).join("candle-store/_update.json");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(
            &path,
            serde_json::to_vec(&serde_json::json!({"coordinates": coordinates})).unwrap(),
        )
        .unwrap();
    }

    #[test]
    fn bt154_legacy_scale_mismatch_daily_is_auto_enqueued_but_other_reasons_and_periods_stay_manual() {
        let scale = "basis_mismatch: scale mismatch — 한투 재적재(U10) 필요";
        // ① Old-format daily holds with a persisted scale-mismatch reason qualify:
        // with the legacy basis_change marker, or with only last_error_class/last_error.
        let dir = crate::test_temp::TestTempDir::new("bt154-legacy-scale-d");
        let root = dir.to_str().unwrap();
        write_legacy_basis_checkpoint(
            root,
            &[("0007F0", "D", scale, true), ("0008S0", "D", scale, false)],
        );
        assert_eq!(safety_net_once(root).unwrap(), 2);
        let active = crate::basis_change::load_active_changes(root);
        assert_eq!(active.len(), 2);
        assert!(active
            .iter()
            .all(|item| item.auto_reimport.as_deref() == Some("reimporting")));

        // ② Old-format daily holds with another reason stay on the manual list.
        let other_dir = crate::test_temp::TestTempDir::new("bt154-legacy-other-d");
        let other_root = other_dir.to_str().unwrap();
        write_legacy_basis_checkpoint(
            other_root,
            &[(
                "0016X0",
                "D",
                "basis_mismatch: existing basis unproved/incompatible",
                true,
            )],
        );
        assert_eq!(safety_net_once(other_root).unwrap(), 0);
        let other = crate::basis_change::load_active_changes(other_root);
        assert_eq!(other.len(), 1);
        assert_eq!(other[0].auto_reimport, None);

        // ③ W/M scale-mismatch holds remain manual per D549.
        let period_dir = crate::test_temp::TestTempDir::new("bt154-legacy-scale-wm");
        let period_root = period_dir.to_str().unwrap();
        write_legacy_basis_checkpoint(
            period_root,
            &[("0018C0", "W", scale, true), ("0026S0", "M", scale, false)],
        );
        assert_eq!(safety_net_once(period_root).unwrap(), 0);
        let periods = crate::basis_change::load_active_changes(period_root);
        assert_eq!(periods.len(), 2);
        assert!(periods.iter().all(|item| item.auto_reimport.is_none()));
    }

    #[test]
    fn bt154_reconcile_skips_unresolved_coordinate_without_stopping_other_items() {
        let dir = crate::test_temp::TestTempDir::new("bt154-skip-bad");
        let root = dir.to_str().unwrap();
        // US active marker with a malformed security key; resolver fails for it
        // but the KR coordinate behind it must still be reconciled.
        let mut kr = UpdateProgress::default();
        kr.coordinates.insert(
            "campaign:equity:kr:krx:005930:D:D:2026-09-04".into(),
            active_state("005930"),
        );
        let kr_path = Path::new(root).join("candle-store/_update.json");
        fs::create_dir_all(kr_path.parent().unwrap()).unwrap();
        fs::write(&kr_path, serde_json::to_vec(&kr).unwrap()).unwrap();
        crate::us_ticker_identity::coords::initialize_by_id_layout(root, "generation-1").unwrap();
        let mut us_state = active_state("BAD");
        us_state.market = "us".into();
        us_state.venue = "regular".into();
        let us_json = serde_json::json!({"isolated":{"us:regular:BAD:D:2026-09-04":{
            "state":us_state,
            "leg":{"security_key":"not-a-key","period":"D","symbol":{"symbol":"BAD"}}
        }}});
        fs::write(
            Path::new(root).join("candle-store/_us_update.json"),
            serde_json::to_vec(&us_json).unwrap(),
        )
        .unwrap();
        assert_eq!(safety_net_once(root).unwrap(), 1);
    }

    #[tokio::test]
    async fn bt154_auto_worker_obeys_collection_switches() {
        let child = std::env::var("BT154_SWITCH_CHILD").is_ok();
        if !child {
            let output = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "candle_store::basis_reimport::tests::bt154_auto_worker_obeys_collection_switches",
                    "--nocapture",
                ])
                .env("BT154_SWITCH_CHILD", "1")
                .env("US_CANDLE_UPDATE_ENABLED", "false")
                .env("CANDLE_UPDATE_ENABLED", "false")
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "{}{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
            return;
        }
        let dir = crate::test_temp::TestTempDir::new("bt154-switch");
        let root = dir.to_str().unwrap();
        fs::create_dir_all(Path::new(root).join("candle-store")).unwrap();
        // US active item + queue item.
        let mut us_state = active_state("C00");
        us_state.market = "us".into();
        us_state.venue = "regular".into();
        let us_json = serde_json::json!({"isolated":{"us:regular:C00:D:2026-09-04":{
            "state":us_state
        }}});
        fs::write(
            Path::new(root).join("candle-store/_us_update.json"),
            serde_json::to_vec(&us_json).unwrap(),
        )
        .unwrap();
        // KR active item + queue item.
        write_checkpoint(root, &["005930"]);
        let mut queue = QueueFile {
            budget_day: Utc::now().format("%Y-%m-%d").to_string(),
            ..Default::default()
        };
        for (key, coordinate, market, venue, symbol) in [
            ("kr:krx:005930:D", "candle-store/krx/D/005930.csv", "kr", "krx", "005930"),
            ("us:us:C00:D", "candle-store/us/D/C00.csv", "us", "us", "C00"),
        ] {
            queue.items.insert(
                key.into(),
                QueueItem {
                    coordinate: coordinate.into(),
                    market: market.into(),
                    venue: venue.into(),
                    symbol: symbol.into(),
                    security_key: None,
                    period: "D".into(),
                    start: "19850101".into(),
                    target: "20260904".into(),
                    detected_at: "2026-12-15T01:00:00Z".into(),
                    state: QueueState::Queued,
                    attempts: 0,
                    next_attempt_at: None,
                    run_id: None,
                    last_error: None,
                    updated_at: "2026-12-15T01:00:00Z".into(),
                    reserved_calls: 0,
                    episode_id: new_episode_id(),
                    defer_reason: None,
                    defer_since: None,
                },
            );
        }
        save_queue(root, &queue).unwrap();
        let engine = Arc::new(EngineState {
            candles: crate::candle::CandleStore::new(),
            historical_candles: crate::historical_reader::HistoricalCandleCache::new(),
            http: reqwest::Client::new(),
            ls_auth: None,
            candle_ingestion: Arc::new(
                crate::candle_ingestion::CandleIngestionService::open(root).unwrap(),
            ),
            data_root: root.into(),
            gateway_internal_url: "http://127.0.0.1:1".into(),
            backtest_jobs: crate::backtester::JobStore::new(),
        });
        assert_eq!(process_once_at(&engine, Utc::now()).await.unwrap(), 0);
        let after = load_queue(root).unwrap();
        assert_eq!(after.items.len(), 2);
        assert!(after.items.values().all(|item| item.attempts == 0
            && item.state == QueueState::Queued
            && item.reserved_calls == 0));
        assert_eq!(after.ls_calls_used, 0);
        assert_eq!(after.kis_calls_used, 0);
        assert!(
            status_snapshot(root).is_empty(),
            "collection-off markets must show the manual list state, not reimporting"
        );
        let active = crate::basis_change::load_active_changes(root);
        assert_eq!(active.len(), 2, "{active:?}");
        assert!(active.iter().all(|item| item.auto_reimport.is_none()));
    }

    fn test_engine(root: &str) -> Arc<EngineState> {
        Arc::new(EngineState {
            candles: crate::candle::CandleStore::new(),
            historical_candles: crate::historical_reader::HistoricalCandleCache::new(),
            http: reqwest::Client::new(),
            ls_auth: None,
            candle_ingestion: Arc::new(
                crate::candle_ingestion::CandleIngestionService::open(root).unwrap(),
            ),
            data_root: root.into(),
            gateway_internal_url: "http://127.0.0.1:1".into(),
            backtest_jobs: crate::backtester::JobStore::new(),
        })
    }

    fn parse_time(raw: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(raw)
            .unwrap()
            .with_timezone(&Utc)
    }

    fn mark_prepared(root: &str, key: &str, run_id: &str) {
        let mut queue = load_queue(root).unwrap();
        let item = queue.items.get_mut(key).expect("queue item");
        item.run_id = Some(run_id.into());
        save_queue(root, &queue).unwrap();
        let root_path = Path::new(root).canonicalize().unwrap();
        let parent = kis_reimport::operator::parent(&root_path).unwrap();
        fs::create_dir_all(parent.join(run_id)).unwrap();
        fs::write(parent.join(run_id).join("manifest.json"), r#"{"calls":0}"#).unwrap();
    }

    fn seed_prepared_mismatch(root: &str, symbol: &str, run_id: &str) {
        write_checkpoint(root, &[symbol]);
        enqueue_from_state(root, &active_state(symbol), None).unwrap();
        mark_prepared(root, &format!("kr:krx:{symbol}:D"), run_id);
    }

    #[tokio::test]
    async fn bt154_long_busy_defer_promotes_to_failed_without_consuming_attempts() {
        let dir = crate::test_temp::TestTempDir::new("bt154-defer-busy");
        let root = dir.to_str().unwrap();
        seed_prepared_mismatch(root, "005930", "bt154-busy-manifest");
        let engine = test_engine(root);
        let writer = crate::candle_store::collection_gate::writer(root).unwrap();
        let t0 = parse_time("2026-12-15T00:00:00Z");
        assert_eq!(
            process_once_at_with_drain_wait(&engine, t0, Duration::from_millis(20))
                .await
                .unwrap(),
            0
        );
        let q = load_queue(root).unwrap();
        let item = &q.items["kr:krx:005930:D"];
        assert_eq!(item.state, QueueState::Queued);
        assert_eq!(item.attempts, 0);
        assert_eq!(item.reserved_calls, 0);
        assert_eq!(item.run_id.as_deref(), Some("bt154-busy-manifest"));
        assert_eq!(item.defer_reason.as_deref(), Some("regular_collection_busy"));
        assert_eq!(parse_time(item.defer_since.as_deref().unwrap()), t0);
        assert_eq!(q.kis_calls_used, 0);
        assert!(crate::candle_store::collection_gate::auto_maintenance_snapshot(root).is_none());
        let active = crate::basis_change::load_active_changes(root);
        assert_eq!(active[0].auto_reimport.as_deref(), Some("reimporting"));

        // 23 hours of continuous deferral stays in progress and unconsumed.
        let t23 = t0 + chrono::Duration::hours(23);
        assert_eq!(
            process_once_at_with_drain_wait(&engine, t23, Duration::from_millis(20))
                .await
                .unwrap(),
            0
        );
        let q = load_queue(root).unwrap();
        let item = &q.items["kr:krx:005930:D"];
        assert_eq!(item.state, QueueState::Queued);
        assert_eq!(item.attempts, 0);
        assert_eq!(parse_time(item.defer_since.as_deref().unwrap()), t0);
        let active = crate::basis_change::load_active_changes(root);
        assert_eq!(active[0].auto_reimport.as_deref(), Some("reimporting"));

        // Past 24 hours the continuous wait fails visibly so the manual link returns.
        let t25 = t0 + chrono::Duration::hours(24) + chrono::Duration::seconds(1);
        assert_eq!(
            process_once_at_with_drain_wait(&engine, t25, Duration::from_millis(20))
                .await
                .unwrap(),
            0
        );
        let q = load_queue(root).unwrap();
        let item = &q.items["kr:krx:005930:D"];
        assert_eq!(item.state, QueueState::Failed);
        assert_eq!(item.attempts, 0, "deferral promotion must not consume an attempt");
        assert!(
            item.last_error
                .as_deref()
                .is_some_and(|error| error.contains("수집 작업이 계속 바빠 적용 구간 없음")),
            "{:?}",
            item.last_error
        );
        let active = crate::basis_change::load_active_changes(root);
        assert_eq!(active[0].auto_reimport.as_deref(), Some("failed"));
        drop(writer);
    }

    #[tokio::test]
    async fn bt154_paused_defer_records_reason_and_time() {
        let dir = crate::test_temp::TestTempDir::new("bt154-defer-paused");
        let root = dir.to_str().unwrap();
        write_checkpoint(root, &["005930"]);
        enqueue_from_state(root, &active_state("005930"), None).unwrap();
        let pause = Path::new(root).join("candle-ingestion/collectors-paused.json");
        fs::create_dir_all(pause.parent().unwrap()).unwrap();
        fs::write(&pause, b"{}").unwrap();
        let engine = test_engine(root);
        let t0 = parse_time("2026-12-15T00:00:00Z");
        assert_eq!(process_once_at(&engine, t0).await.unwrap(), 0);
        let q = load_queue(root).unwrap();
        let item = &q.items["kr:krx:005930:D"];
        assert_eq!(item.state, QueueState::Queued);
        assert_eq!(item.attempts, 0);
        assert_eq!(item.defer_reason.as_deref(), Some("paused"));
        assert_eq!(parse_time(item.defer_since.as_deref().unwrap()), t0);
        assert_eq!(q.kis_calls_used, 0);
        assert_eq!(
            crate::basis_change::load_active_changes(root)[0]
                .auto_reimport
                .as_deref(),
            Some("reimporting")
        );
        // A long pause also exits to the manual failure list after the bound.
        let t25 = t0 + chrono::Duration::hours(24) + chrono::Duration::seconds(1);
        assert_eq!(process_once_at(&engine, t25).await.unwrap(), 0);
        let q = load_queue(root).unwrap();
        let item = &q.items["kr:krx:005930:D"];
        assert_eq!(item.state, QueueState::Failed);
        assert_eq!(item.attempts, 0);
        assert!(item
            .last_error
            .as_deref()
            .is_some_and(|error| error.contains("일시 정지")));
        drop(engine);
        let _ = fs::remove_file(&pause);
    }

    fn kst(hour: u32, minute: u32, second: u32) -> DateTime<Utc> {
        chrono::NaiveDate::from_ymd_opt(2026, 12, 16)
            .unwrap()
            .and_hms_opt(hour, minute, second)
            .unwrap()
            .and_local_timezone(crate::util::kst_offset())
            .single()
            .unwrap()
            .with_timezone(&Utc)
    }

    #[tokio::test]
    async fn bt165_timeout_clears_pending_defers_without_attempt_or_manifest_loss() {
        let dir = crate::test_temp::TestTempDir::new("bt165-timeout");
        let root = dir.to_str().unwrap();
        seed_prepared_mismatch(root, "005930", "bt165-timeout-manifest");
        let engine = test_engine(root);
        let writer = crate::candle_store::collection_gate::writer(root).unwrap();
        crate::candle_store::collection_gate::reset_auto_maintenance_request_count(root);
        let now = kst(12, 0, 0);
        assert_eq!(
            process_once_at_with_drain_wait(&engine, now, Duration::from_millis(30))
                .await
                .unwrap(),
            0
        );
        assert_eq!(
            crate::candle_store::collection_gate::auto_maintenance_request_count(root),
            1
        );
        assert!(crate::candle_store::collection_gate::auto_maintenance_snapshot(root).is_none());
        let q = load_queue(root).unwrap();
        let item = &q.items["kr:krx:005930:D"];
        assert_eq!(item.state, QueueState::Queued);
        assert_eq!(item.attempts, 0);
        assert_eq!(item.reserved_calls, 0);
        assert_eq!(item.defer_reason.as_deref(), Some("regular_collection_busy"));
        assert_eq!(item.run_id.as_deref(), Some("bt165-timeout-manifest"));
        assert!(item_manifest_path(root, item).is_some_and(|path| path.is_file()));
        assert!(q.last_maintenance_window_at.is_none(), "timed out wait is not a window");
        drop(writer);
        // (timeout must release the in-memory marker; no disk pause marker exists)
        assert!(crate::candle_store::collection_gate::writer(root).is_ok());
    }

    #[tokio::test]
    async fn bt165_blackout_interval_restart_and_first_window_schedule() {
        use crate::candle_store::collection_gate as gate;
        let dir = crate::test_temp::TestTempDir::new("bt165-schedule");
        let root = dir.to_str().unwrap();
        seed_prepared_mismatch(root, "005930", "bt165-schedule-manifest");
        let engine = test_engine(root);
        let writer = gate::writer(root).unwrap();
        gate::reset_auto_maintenance_request_count(root);

        // Blackout [19:15, 21:00) KST: prepared work waits, no window request,
        // and the additive status carries the stable since/reason/targets/next time.
        let blackout = kst(19, 30, 0);
        assert_eq!(
            process_once_at_with_drain_wait(&engine, blackout, Duration::from_millis(20))
                .await
                .unwrap(),
            0
        );
        assert_eq!(gate::auto_maintenance_request_count(root), 0);
        let status = maintenance_status_at(root, blackout);
        assert_eq!(status["phase"], "deferred");
        assert_eq!(status["reason"], "auto_basis_reimport");
        assert_eq!(status["targets"], 1);
        assert_eq!(parse_time(status["since"].as_str().unwrap()), blackout);
        assert_eq!(parse_time(status["next_window_at"].as_str().unwrap()), kst(21, 0, 0));
        let q = load_queue(root).unwrap();
        assert!(q.last_maintenance_window_at.is_none());

        // Last opening instant is 19:14:59 (19:50 - 1800s wait - 300s apply allowance).
        gate::reset_auto_maintenance_request_count(root);
        assert_eq!(
            process_once_at_with_drain_wait(
                &engine,
                kst(19, 14, 59),
                Duration::from_millis(20)
            )
            .await
            .unwrap(),
            0
        );
        assert_eq!(gate::auto_maintenance_request_count(root), 1, "first window opens immediately");
        gate::reset_auto_maintenance_request_count(root);
        assert_eq!(
            process_once_at_with_drain_wait(
                &engine,
                kst(19, 15, 0),
                Duration::from_millis(20)
            )
            .await
            .unwrap(),
            0
        );
        assert_eq!(gate::auto_maintenance_request_count(root), 0);

        // Interval: persisted last window survives reload/restart and blocks <6h.
        let last = kst(12, 0, 0);
        let mut queue = load_queue(root).unwrap();
        queue.last_maintenance_window_at = Some(last.to_rfc3339());
        save_queue(root, &queue).unwrap();
        let restarted_engine = test_engine(root);
        gate::reset_auto_maintenance_request_count(root);
        assert_eq!(
            process_once_at_with_drain_wait(
                &restarted_engine,
                last + chrono::Duration::hours(5),
                Duration::from_millis(20)
            )
            .await
            .unwrap(),
            0
        );
        assert_eq!(gate::auto_maintenance_request_count(root), 0);
        let status = maintenance_status_at(root, last + chrono::Duration::hours(5));
        assert_eq!(status["phase"], "deferred");
        assert_eq!(status["targets"], 1);
        assert_eq!(
            parse_time(status["next_window_at"].as_str().unwrap()),
            last + chrono::Duration::hours(6)
        );
        assert_eq!(
            process_once_at_with_drain_wait(
                &restarted_engine,
                last + chrono::Duration::hours(6),
                Duration::from_millis(20)
            )
            .await
            .unwrap(),
            0
        );
        assert_eq!(gate::auto_maintenance_request_count(root), 1);
        drop(writer);
    }

    #[test]
    fn bt165_interval_plus_blackout_never_exceeds_24h_gap() {
        let mut max_gap = chrono::Duration::zero();
        for minute in (0..(24 * 60)).step_by(15) {
            let last = kst((minute / 60) as u32, (minute % 60) as u32, 0);
            let queue = QueueFile {
                last_maintenance_window_at: Some(last.to_rfc3339()),
                ..Default::default()
            };
            let next = next_window_open_at(last, &queue);
            let gap = next.signed_duration_since(last);
            assert!(gap >= chrono::Duration::hours(6), "{gap}");
            assert!(gap < chrono::Duration::hours(24), "gap must stay below 24h: {gap}");
            if gap > max_gap {
                max_gap = gap;
            }
        }
        assert!(max_gap <= chrono::Duration::hours(8), "observed max gap {max_gap}");
    }

    #[test]
    fn bt165_wait_abort_boundary_is_settlement_imminent_1945_not_open_cutoff_1915() {
        // New windows may not open in [19:15,21:00), but a wait opened earlier
        // aborts only at the 19:45 settlement-imminent boundary (19:50 - 300s).
        assert!(!kr_window_blackout(kst(19, 14, 59)));
        assert!(kr_window_blackout(kst(19, 15, 0)));
        assert!(!kr_settlement_imminent(kst(19, 14, 59)));
        assert!(!kr_settlement_imminent(kst(19, 15, 0)));
        assert!(!kr_settlement_imminent(kst(19, 44, 59)));
        assert!(kr_settlement_imminent(kst(19, 45, 0)));
        assert!(kr_settlement_imminent(kst(20, 59, 59)));
        assert!(!kr_settlement_imminent(kst(21, 0, 0)));
    }

    #[tokio::test]
    async fn bt154_empty_queue_tick_does_not_take_maintenance_probe() {
        let dir = crate::test_temp::TestTempDir::new("bt154-empty-probe");
        let root = dir.to_str().unwrap();
        fs::create_dir_all(Path::new(root).join("candle-store")).unwrap();
        let root_key = crate::candle_store::collection_gate::canonical_root_path(root)
            .to_string_lossy()
            .into_owned();
        let engine = test_engine(root);
        let writer = crate::candle_store::collection_gate::writer(&root_key).unwrap();
        let error = crate::candle_store::collection_gate::retirement_maintenance(
            &root_key,
            crate::collection_targets::Market::Kr,
            "005930",
        )
        .err()
        .unwrap();
        assert!(
            error.to_string().contains("retirement_transactions_draining"),
            "{error}"
        );
        drop(writer);
        // The empty queue tick must return before maintenance(), preserving the
        // retirement gap reservation (writer admission remains blocked).
        assert_eq!(process_once_at(&engine, Utc::now()).await.unwrap(), 0);
        let probe = crate::candle_store::collection_gate::writer(&root_key);
        assert!(
            probe.is_err(),
            "empty queue tick must not clear retirement_pending"
        );
        drop(probe);
        crate::candle_store::collection_gate::cancel_retirement_request(&root_key);
    }
    #[test]
    fn maintenance_status_at_reads_queue_without_blocking_on_queue_lock() {
        let dir = crate::test_temp::TestTempDir::new("bt-ui-r2-status-lock");
        let root = dir.to_str().unwrap().to_owned();
        let (locked_tx, locked_rx) = std::sync::mpsc::channel();
        let (release_tx, release_rx) = std::sync::mpsc::channel::<()>();
        let holder = std::thread::spawn(move || {
            let _guard = QUEUE_LOCK.lock().unwrap();
            let _ = locked_tx.send(());
            let _ = release_rx.recv();
        });
        locked_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("helper thread acquired QUEUE_LOCK");
        let started = Instant::now();
        let status = maintenance_status_at(&root, Utc::now());
        let elapsed = started.elapsed();
        let _ = release_tx.send(());
        holder.join().unwrap();
        assert!(
            elapsed < Duration::from_secs(1),
            "maintenance_status_at blocked on QUEUE_LOCK for {elapsed:?}"
        );
        assert!(status.is_null());
    }

}
