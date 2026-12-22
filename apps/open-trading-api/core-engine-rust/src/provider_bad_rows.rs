//! BADROW Unit 1: core-owned operational exclusions. No candle writes or fetches.
//! State and history share one atomic snapshot. Missing/corrupt is unknown, not zero.
//! Unit 2 owns ingestion/auto-clear and E-CTL connection; legacy reimport stays pinned.
use anyhow::{anyhow, ensure, Context, Result};
use chrono::{DateTime, Duration, NaiveDate, Utc};
use crate::candle_store::minute_ncnt;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque},
    io::ErrorKind,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Condvar, LazyLock, Mutex,
    },
    time::{Instant, SystemTime},
};

mod contracts;
mod http;
pub(crate) mod ingestion;
pub(crate) mod settlement;
pub(crate) mod policy;
pub(crate) mod recheck;
pub(crate) use contracts::*;
pub(crate) use http::routes;
#[cfg(test)]
pub(crate) mod tests;

static LOCK: Mutex<()> = Mutex::new(());
const SNAPSHOT_CACHE_CAPACITY: usize = 8;
type SnapshotKey = (String, Option<String>);
struct SnapshotCache {
    entries: HashMap<SnapshotKey, Arc<Snapshot>>,
    by_root: HashMap<String, SnapshotKey>,
    order: VecDeque<String>,
}
impl Default for SnapshotCache {
    fn default() -> Self {
        Self {
            entries: HashMap::new(),
            by_root: HashMap::new(),
            order: VecDeque::new(),
        }
    }
}
impl SnapshotCache {
    #[cfg(test)]
    fn contains_key(&self, key: &SnapshotKey) -> bool {
        self.entries.contains_key(key)
    }
    #[cfg(test)]
    fn remove(&mut self, key: &SnapshotKey) -> Option<Arc<Snapshot>> {
        let removed = self.entries.remove(key);
        self.by_root.retain(|_, mapped| mapped != key);
        let by_root = &self.by_root;
        self.order.retain(|root| by_root.contains_key(root));
        removed
    }
}
static SNAPSHOT_CACHE: LazyLock<Mutex<SnapshotCache>> =
    LazyLock::new(|| Mutex::new(SnapshotCache::default()));

#[cfg(test)]
static SNAPSHOT_CACHE_PINS: LazyLock<Mutex<HashMap<String, usize>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));
#[cfg(test)]
struct SnapshotCachePin(String);
#[cfg(test)]
impl Drop for SnapshotCachePin {
    fn drop(&mut self) {
        if let Ok(mut pins) = SNAPSHOT_CACHE_PINS.lock() {
            if let Some(count) = pins.get_mut(&self.0) {
                if *count <= 1 {
                    pins.remove(&self.0);
                } else {
                    *count -= 1;
                }
            }
        }
    }
}
/// Test isolation: parallel tests share the cache; keep a test fixture's root
/// from being evicted by unrelated test roots while it asserts warm hits.
#[cfg(test)]
fn pin_snapshot_cache_root(root: &str) -> SnapshotCachePin {
    let key = canonical_root_string(root);
    if let Ok(mut pins) = SNAPSHOT_CACHE_PINS.lock() {
        *pins.entry(key.clone()).or_default() += 1;
    }
    SnapshotCachePin(key)
}
#[cfg(test)]
fn snapshot_cache_root_pinned(root: &str) -> bool {
    SNAPSHOT_CACHE_PINS
        .lock()
        .map(|pins| pins.get(root).copied().unwrap_or(0) > 0)
        .unwrap_or(false)
}
#[cfg(not(test))]
fn snapshot_cache_root_pinned(_root: &str) -> bool {
    false
}

/// One cached snapshot per canonical root. Replacing a root's key retires the
/// old entry immediately unless another root still references the same key;
/// only the oldest roots are retired when the root count exceeds capacity.
/// Removed `Arc<Snapshot>` values are returned so callers drop them after
/// releasing the cache lock (a production snapshot can be ~900 MiB of RAM).
fn snapshot_cache_record_root(
    cache: &mut SnapshotCache,
    canonical_root: &str,
    key: &SnapshotKey,
    retired: &mut Vec<Arc<Snapshot>>,
) {
    if let Some(old_key) = cache.by_root.insert(canonical_root.to_owned(), key.clone()) {
        if old_key != *key && !cache.by_root.values().any(|mapped| mapped == &old_key) {
            if let Some(removed) = cache.entries.remove(&old_key) {
                retired.push(removed);
            }
        }
    }
    if let Some(position) = cache.order.iter().position(|root| root == canonical_root) {
        cache.order.remove(position);
    }
    cache.order.push_back(canonical_root.to_owned());
    while cache.by_root.len() > SNAPSHOT_CACHE_CAPACITY {
        let mut evicted = false;
        let mut index = 0;
        while index < cache.order.len() {
            let old_root = cache.order[index].clone();
            if !cache.by_root.contains_key(&old_root) {
                cache.order.remove(index);
                continue;
            }
            if snapshot_cache_root_pinned(&old_root) {
                index += 1;
                continue;
            }
            cache.order.remove(index);
            let Some(old_key) = cache.by_root.remove(&old_root) else {
                index += 1;
                continue;
            };
            if !cache.by_root.values().any(|mapped| mapped == &old_key) {
                if let Some(removed) = cache.entries.remove(&old_key) {
                    retired.push(removed);
                }
            }
            evicted = true;
            break;
        }
        if !evicted {
            break;
        }
    }
    let by_root = &cache.by_root;
    cache.order.retain(|root| by_root.contains_key(root));
}

fn snapshot_cache_publish(
    canonical_root: &str,
    key: SnapshotKey,
    payload: Arc<Snapshot>,
) -> Result<()> {
    let mut retired = Vec::new();
    {
        let mut cache = SNAPSHOT_CACHE
            .lock()
            .map_err(|_| anyhow!("badrow_lock_unavailable"))?;
        snapshot_cache_record_root(&mut cache, canonical_root, &key, &mut retired);
        if let Some(previous) = cache.entries.insert(key, Arc::clone(&payload)) {
            if !Arc::ptr_eq(&previous, &payload) {
                retired.push(previous);
            }
        }
    }
    drop(retired);
    Ok(())
}

fn snapshot_cache_lookup_and_touch(
    canonical_root: &str,
    key: &SnapshotKey,
) -> Result<Option<Arc<Snapshot>>> {
    let mut retired = Vec::new();
    let hit = {
        let mut cache = SNAPSHOT_CACHE
            .lock()
            .map_err(|_| anyhow!("badrow_lock_unavailable"))?;
        let hit = cache.entries.get(key).cloned();
        if hit.is_some() {
            snapshot_cache_record_root(&mut cache, canonical_root, key, &mut retired);
        }
        hit
    };
    drop(retired);
    Ok(hit)
}
struct DecodeFlight {
    outcome: Mutex<Option<std::result::Result<Arc<Snapshot>, String>>>,
    done: Condvar,
    #[cfg(test)]
    waiters: std::sync::atomic::AtomicUsize,
}
impl Default for DecodeFlight {
    fn default() -> Self {
        Self {
            outcome: Mutex::new(None),
            done: Condvar::new(),
            #[cfg(test)]
            waiters: std::sync::atomic::AtomicUsize::new(0),
        }
    }
}
static INFLIGHT_DECODE: LazyLock<Mutex<HashMap<SnapshotKey, Arc<DecodeFlight>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));
struct DecodeFlightGuard {
    key: SnapshotKey,
    flight: Arc<DecodeFlight>,
}
impl DecodeFlightGuard {
    fn complete(&self, result: std::result::Result<Arc<Snapshot>, String>) {
        let mut outcome = self
            .flight
            .outcome
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if outcome.is_none() {
            *outcome = Some(result);
        }
    }
}
impl Drop for DecodeFlightGuard {
    fn drop(&mut self) {
        {
            let mut outcome = self
                .flight
                .outcome
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            if outcome.is_none() {
                *outcome = Some(Err("badrow_decode_aborted".into()));
            }
        }
        let mut inflight = INFLIGHT_DECODE
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if inflight
            .get(&self.key)
            .is_some_and(|flight| Arc::ptr_eq(flight, &self.flight))
        {
            inflight.remove(&self.key);
        }
        drop(inflight);
        self.flight.done.notify_all();
    }
}
#[cfg(test)]
static DECODE_SNAPSHOT_CALLS: LazyLock<Mutex<HashMap<SnapshotKey, usize>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));
#[cfg(test)]
static DECODE_LEADER_HOLD: LazyLock<Mutex<HashMap<SnapshotKey, usize>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));
#[cfg(test)]
static DECODE_PANIC_ONCE: LazyLock<Mutex<HashMap<SnapshotKey, bool>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));
#[cfg(test)]
fn record_decode_snapshot_call(key: &SnapshotKey) {
    if let Ok(mut counts) = DECODE_SNAPSHOT_CALLS.lock() {
        *counts.entry(key.clone()).or_insert(0) += 1;
    }
}

const CANONICAL_CACHE_CAPACITY: usize = 4096;
type CanonicalCoordinate = (PathBuf, String);
type CanonicalCache = HashMap<(CanonicalCoordinate, String), Arc<HashSet<String>>>;
static CANONICAL_CACHE: LazyLock<Mutex<CanonicalCache>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

const LAST_CONFIRMED_SUMMARY_CAPACITY: usize = 64;
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct SummaryCacheKey {
    canonical_root: String,
    market: Option<String>,
    venue: Option<String>,
    session: Option<String>,
    symbol: Option<String>,
    period: Option<String>,
    security_key: Option<String>,
    status: Option<Status>,
    violation_kind: Option<String>,
    date_from: Option<String>,
    date_to: Option<String>,
}
impl SummaryCacheKey {
    fn new(root: &str, f: &Filter) -> Self {
        let canonical_root = std::fs::canonicalize(root)
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_else(|_| root.to_owned());
        Self {
            canonical_root,
            market: f.market.clone(),
            venue: f.venue.clone(),
            session: f.session.clone(),
            symbol: f.symbol.clone(),
            period: f.period.clone(),
            security_key: f.security_key.clone(),
            status: f.status.clone(),
            violation_kind: f.violation_kind.clone(),
            date_from: f.date_from.clone(),
            date_to: f.date_to.clone(),
        }
    }
}
static LAST_CONFIRMED_SUMMARY: LazyLock<Mutex<HashMap<SummaryCacheKey, Value>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

const LAST_CONFIRMED_LIST_CAPACITY: usize = 128;
type ListCacheKey = (SummaryCacheKey, usize, usize);
struct HttpListCacheEntry {
    value: Value,
    inserted_at: Instant,
    invalidation_epoch: u64,
    state_stamp: FileStamp,
    migration_stamp: FileStamp,
}
static LAST_CONFIRMED_LIST: LazyLock<Mutex<HashMap<ListCacheKey, Value>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));
static HTTP_LIST_CACHE: LazyLock<Mutex<HashMap<ListCacheKey, HttpListCacheEntry>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));
const HTTP_LIST_CACHE_CAPACITY: usize = 128;

const LAST_CONFIRMED_SNAPSHOT_CAPACITY: usize = 8;
static LAST_CONFIRMED_SNAPSHOT: LazyLock<Mutex<HashMap<String, Arc<Snapshot>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

fn store_last_confirmed_snapshot(canonical_root: &str, doc: &Arc<Snapshot>) {
    if let Ok(mut cache) = LAST_CONFIRMED_SNAPSHOT.lock() {
        if cache.len() >= LAST_CONFIRMED_SNAPSHOT_CAPACITY
            && !cache.contains_key(canonical_root)
        {
            cache.clear();
        }
        cache.insert(canonical_root.to_owned(), Arc::clone(doc));
    }
}

fn evict_last_confirmed_snapshot(canonical_root: &str) {
    if let Ok(mut cache) = LAST_CONFIRMED_SNAPSHOT.lock() {
        cache.remove(canonical_root);
    }
}

const HTTP_SUMMARY_CACHE_TTL: std::time::Duration = std::time::Duration::from_secs(20);
const HTTP_SUMMARY_CACHE_CAPACITY: usize = 64;
struct HttpSummaryCacheEntry {
    value: Value,
    coord_count: usize,
    inserted_at: Instant,
    invalidation_epoch: u64,
    state_stamp: FileStamp,
    migration_stamp: FileStamp,
}
static HTTP_SUMMARY_CACHE: LazyLock<Mutex<HashMap<SummaryCacheKey, HttpSummaryCacheEntry>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));
static HTTP_SUMMARY_EPOCHS: LazyLock<Mutex<HashMap<String, Arc<AtomicU64>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

fn http_summary_epoch(canonical_root: &str) -> u64 {
    HTTP_SUMMARY_EPOCHS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(canonical_root)
        .map(|epoch| epoch.load(Ordering::SeqCst))
        .unwrap_or(0)
}

fn bump_http_summary_epoch(canonical_root: &str) {
    let mut epochs = HTTP_SUMMARY_EPOCHS
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let epoch = epochs
        .entry(canonical_root.to_owned())
        .or_insert_with(|| Arc::new(AtomicU64::new(0)))
        .clone();
    epoch.fetch_add(1, Ordering::SeqCst);
}

pub(crate) fn invalidate_http_summary_cache(root: &str) {
    bump_http_summary_epoch(&canonical_root_string(root));
}

#[cfg(test)]
thread_local! {
    static SNAPSHOT_VALIDATIONS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static SNAPSHOT_LOAD_CACHED_CALLS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static CANONICAL_HASHES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static CANONICAL_VALIDATIONS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}
/// Per canonical root (so parallel tests and `spawn_blocking` workers agree):
/// shifts only the racy-clean clock sampled by the summary.
#[cfg(test)]
static TEST_STAMP_NOW_OFFSETS: LazyLock<Mutex<HashMap<String, i64>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));
/// Per canonical root: (dirty verified, reused) of the last summary run.
#[cfg(test)]
static SUMMARY_COUNTS: LazyLock<Mutex<HashMap<String, (usize, usize)>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));
pub(crate) const BATCH_LIMIT: usize = 20;
pub(crate) const REFETCH_CONCURRENCY: usize = 1;
pub(crate) const REFETCH_COOLDOWN_SECONDS: i64 = 60;
const KIS_HASH: &str = "kis-raw-row-strings-v1";
const JSON_HASH: &str = "provider-json-row-v1";

#[derive(Clone, PartialEq, Eq)]
enum FileStamp {
    Missing,
    Present {
        len: u64,
        modified: SystemTime,
        #[cfg(unix)]
        inode: (u64, u64),
        #[cfg(unix)]
        changed: (i64, i64),
    },
}

impl FileStamp {
    fn read(path: &Path) -> std::io::Result<Self> {
        #[cfg(unix)]
        use std::os::unix::fs::MetadataExt;
        let metadata = match std::fs::metadata(path) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Self::Missing),
            Err(error) => return Err(error),
        };
        Ok(Self::Present {
            len: metadata.len(),
            modified: metadata.modified()?,
            #[cfg(unix)]
            inode: (metadata.dev(), metadata.ino()),
            #[cfg(unix)]
            changed: (metadata.ctime(), metadata.ctime_nsec()),
        })
    }

    /// Racy-clean guard (git "racy" rule): a file modified or changed within one
    /// second of `verified_at` may still be rewritten inside the same timestamp
    /// tick with the same length, so its stamp is never evidence of its bytes.
    fn racy(&self, verified_at: i64) -> bool {
        let Self::Present { modified, #[cfg(unix)] changed, .. } = self else {
            return false;
        };
        let modified_secs = modified
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(i64::MAX);
        if modified_secs >= verified_at - 1 {
            return true;
        }
        #[cfg(unix)]
        if changed.0 >= verified_at - 1 {
            return true;
        }
        false
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Status {
    DetectedUnhandled,
    ApprovedExcluded,
    ResolvedByProvider,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Observation {
    pub market: String,
    pub venue: String,
    pub session: String,
    pub symbol: String,
    pub period: String,
    pub provider: String,
    pub tr_id: String,
    pub price_basis: String,
    /// Provider label date, ISO; minute timestamps are absolute storage labels.
    pub date: Option<String>,
    pub timestamp: Option<i64>,
    pub raw_row: Value,
    pub row_hash_version: String,
    pub raw_row_sha256: String,
    pub response_sha256: String,
    pub raw_response_ref: String,
    pub provider_document_id: String,
    pub row_index: Option<usize>,
    pub source_evidence: SourceEvidence,
    pub violation_kinds: Vec<String>,
    pub problem_fields: Vec<String>,
    pub parsed_ohlcv: ParsedOhlcv,
    /// Resolved `UsSecurityKey` for a `by-id` observation. Legacy/stored rows
    /// omit it so their identity hash and JSON stay byte-compatible.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub security_key: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Decision {
    pub raw_row_sha256: String,
    pub raw_row_sha256s: Vec<String>,
    pub observation_revision: u64,
    pub reason: String,
    pub actor: Actor,
    pub ledger_request_id: String,
    pub at: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Item {
    pub id: String,
    /// Changes only when the raw observation or operator decision changes.
    pub revision: u64,
    pub observation_revision: u64,
    pub observation: Observation,
    /// Concurrent distinct raw rows of this exact provider label, not old revisions.
    pub conflicting_observations: Vec<Observation>,
    pub status: Status,
    pub decision: Option<Decision>,
    pub first_detected_at: String,
    pub last_seen_at: String,
    pub seen_count: u64,
    pub last_checked_at: Option<String>,
    pub next_check_at: Option<String>,
    pub refetch: Option<Refetch>,
    pub correction: Option<CorrectionEvidence>,
    pub resolution: Option<ResolutionEvidence>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Event {
    pub sequence: u64,
    pub item_id: String,
    pub kind: EventKind,
    pub at: String,
    pub actor: Actor,
    pub ledger_request_id: Option<String>,
    pub reason: Option<String>,
    /// Immutable old/new observations and decisions survive reopening.
    pub item: Item,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct SeedMigration {
    pub version: u32,
    pub seed_sha256: String,
    pub count: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Snapshot {
    pub schema_version: u32,
    pub revision: u64,
    pub approval_revision: u64,
    pub seed_migration: SeedMigration,
    pub items: BTreeMap<String, Item>,
    pub events: Vec<Event>,
    pub recheck_progress: Option<RecheckProgress>,
}

pub(crate) fn path(root: &str) -> PathBuf {
    Path::new(root).join("shared/provider-bad-rows/state.json")
}
fn marker(root: &str) -> PathBuf {
    path(root).with_file_name("migration.json")
}
fn digest(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
fn safe(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
        && s != "."
        && s != ".."
}
fn instant(s: &str) -> Result<DateTime<Utc>> {
    Ok(DateTime::parse_from_rfc3339(s)?.with_timezone(&Utc))
}
fn time(now: DateTime<Utc>) -> String {
    now.to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

fn canonical_json(value: &Value) -> Value {
    match value {
        Value::Object(m) => Value::Object(
            m.iter()
                .map(|(k, v)| (k.clone(), canonical_json(v)))
                .collect::<BTreeMap<_, _>>()
                .into_iter()
                .collect(),
        ),
        Value::Array(a) => Value::Array(a.iter().map(canonical_json).collect()),
        _ => value.clone(),
    }
}
pub(crate) fn row_hash(raw: &Value, version: &str) -> Result<String> {
    ensure!(raw.is_object(), "raw_row_not_object");
    ensure!(
        matches!(version, KIS_HASH | JSON_HASH),
        "unsupported_row_hash_version"
    );
    if version == KIS_HASH {
        ensure!(
            raw.as_object().unwrap().values().all(Value::is_string),
            "kis_raw_row_not_strings"
        );
    }
    Ok(crate::candle_csv::sha(&serde_json::to_vec(
        &canonical_json(raw),
    )?))
}

pub(crate) fn valid_period(market: Option<&str>, period: &str) -> bool {
    matches!(period, "D" | "W" | "M" | "Y" | "1m")
        || (market != Some("kr")
            && matches!(period, "3m" | "5m" | "10m" | "15m" | "30m" | "60m" | "120m" | "240m"))
}

pub(crate) fn bucket(o: &Observation) -> Result<Option<String>> {
    if minute_ncnt(&o.period).is_some() {
        return Ok(o.timestamp.map(|v| v.to_string()));
    }
    o.date
        .as_deref()
        .map(|date| {
            let date = NaiveDate::parse_from_str(date, "%Y-%m-%d")?;
            Ok(crate::candle_expectations::Timeframe::parse(&o.period)?.label(date))
        })
        .transpose()
}
fn validate_observation(o: &Observation) -> Result<()> {
    ensure!(
        matches!(o.market.as_str(), "kr" | "us") && safe(&o.symbol),
        "invalid_coordinate"
    );
    ensure!(
        valid_period(Some(&o.market), &o.period),
        "invalid_period"
    );
    ensure!(
        (o.market == "kr"
            && o.provider == "kis"
            && matches!(o.venue.as_str(), "krx" | "nxt" | "unified"))
            || (o.market == "us" && o.provider == "ls" && o.venue == "us"),
        "invalid_provider_coordinate"
    );
    ensure!(
        safe(&o.session) && safe(&o.tr_id) && safe(&o.price_basis),
        "invalid_context"
    );
    if let Some(key) = o.security_key.as_deref() {
        ensure!(
            o.market == "us"
                && key
                    .parse::<crate::us_ticker_identity::UsSecurityKey>()
                    .is_ok(),
            "invalid_security_key"
        );
    }
    ensure!(
        row_hash(&o.raw_row, &o.row_hash_version)? == o.raw_row_sha256,
        "row_hash_mismatch"
    );
    ensure!(
        digest(&o.response_sha256)
            && digest(&o.provider_document_id)
            && o.raw_response_ref
                == format!("candle-ingestion/provider-raw/{}.json", o.response_sha256),
        "invalid_evidence_reference"
    );
    let source = &o.source_evidence;
    ensure!(
        source.raw_response_ref == o.raw_response_ref
            && source.response_sha256 == o.response_sha256
            && source.provider_document_id == o.provider_document_id,
        "source_evidence_mismatch"
    );
    ensure!(
        source.run_id.as_deref().is_some_and(digest)
            || source.request_id.as_deref().is_some_and(safe),
        "source_request_missing"
    );
    ensure!(
        [
            o.parsed_ohlcv.open,
            o.parsed_ohlcv.high,
            o.parsed_ohlcv.low,
            o.parsed_ohlcv.close,
            o.parsed_ohlcv.volume
        ]
        .into_iter()
        .flatten()
        .all(f64::is_finite),
        "nonfinite_parsed_value"
    );
    ensure!(
        !o.violation_kinds.is_empty() && o.violation_kinds.iter().all(|s| safe(s)),
        "invalid_violation_kind"
    );
    if let Some(ts) = o.timestamp {
        ensure!(ts > 0, "invalid_storage_timestamp");
    }
    if minute_ncnt(&o.period).is_none() {
        ensure!(
            o.date.is_some() == o.timestamp.is_some(),
            "date_timestamp_mismatch"
        );
        if let (Some(d), Some(ts)) = (&o.date, o.timestamp) {
            ensure!(
                NaiveDate::parse_from_str(d, "%Y-%m-%d")?
                    .and_hms_opt(0, 0, 0)
                    .unwrap()
                    .and_utc()
                    .timestamp()
                    == ts,
                "date_timestamp_mismatch"
            );
        }
    }
    bucket(o)?;
    Ok(())
}
fn identity(o: &Observation) -> Result<String> {
    // Provider-label identity is independent of the physical W/M/Y gap bucket.
    let label = match (&o.date, o.timestamp) {
        (Some(date), Some(ts)) => format!("label:{date}:{ts}"),
        _ => format!("unknown:{}:{:?}", o.response_sha256, o.row_index),
    };
    // A resolved key joins the hash input so two lives of one ticker never share
    // an item id. Rows without a key keep the exact legacy byte sequence.
    let bytes = match o.security_key.as_deref() {
        None => serde_json::to_vec(&(
            o.market.as_str(),
            o.venue.as_str(),
            o.session.as_str(),
            o.symbol.as_str(),
            o.period.as_str(),
            o.provider.as_str(),
            o.tr_id.as_str(),
            o.price_basis.as_str(),
            label,
        ))?,
        Some(key) => serde_json::to_vec(&(
            o.market.as_str(),
            o.venue.as_str(),
            o.session.as_str(),
            o.symbol.as_str(),
            o.period.as_str(),
            o.provider.as_str(),
            o.tr_id.as_str(),
            o.price_basis.as_str(),
            key,
            label,
        ))?,
    };
    Ok(crate::candle_csv::sha(&bytes))
}

// Current correction/resolution guards also validate archived target frames.
fn validate_item_evidence(item: &Item) -> Result<()> {
    if let Some(e) = &item.correction {
        e.validate(&item.observation)?;
    }
    match (&item.status, &item.resolution) {
        (Status::ResolvedByProvider, Some(e)) => {
            instant(&e.resolved_at)?;
            e.correction.validate(&item.observation)?;
            ensure!(
                e.observation_revision == item.observation_revision
                    && e.raw_row_sha256s == current_hashes(item)
                    && e.correction.state == CorrectionState::EligibleSettled
                    && item.correction.as_ref() == Some(&e.correction),
                "invalid_resolution_evidence"
            );
        }
        (Status::ResolvedByProvider, None) => anyhow::bail!("resolution_evidence_missing"),
        (_, Some(_)) => anyhow::bail!("unexpected_resolution_evidence"),
        _ => {}
    }
    Ok(())
}
fn validate_refetch_result(item: &Item, r: &Refetch) -> Result<()> {
    ensure!(
        r.observation_revision == item.observation_revision,
        "refetch_target_mismatch"
    );
    if let Some(result) = r.result.as_ref() {
        match result.outcome {
            RefetchOutcome::NormalStoredWalPending => ensure!(
                item.correction
                    .as_ref()
                    .is_some_and(|c| c.state == CorrectionState::WalPending),
                "refetch_correction_missing"
            ),
            RefetchOutcome::NormalStoredFinalityPending => ensure!(
                item.correction
                    .as_ref()
                    .is_some_and(|c| c.state == CorrectionState::FinalityPending),
                "refetch_correction_missing"
            ),
            RefetchOutcome::ResolvedByProvider => ensure!(
                item.status == Status::ResolvedByProvider,
                "refetch_resolution_missing"
            ),
            _ => {}
        }
    }
    Ok(())
}

fn read_optional(path: &Path) -> std::io::Result<Option<Vec<u8>>> {
    match std::fs::read(path) {
        Ok(body) => Ok(Some(body)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

pub(crate) fn load(root: &str) -> Result<Snapshot> {
    let body = std::fs::read(path(root)).context("badrow_state_unavailable")?;
    let migration = read_optional(&marker(root))?;
    decode_snapshot(&body, migration.as_deref())
}

fn decode_snapshot(body: &[u8], migration: Option<&[u8]>) -> Result<Snapshot> {
    #[cfg(test)]
    SNAPSHOT_VALIDATIONS.with(|count| count.set(count.get() + 1));
    let doc: Snapshot = serde_json::from_slice(body).context("badrow_state_malformed")?;
    validate_snapshot(&doc, migration)?;
    Ok(doc)
}

fn validate_snapshot(doc: &Snapshot, migration: Option<&[u8]>) -> Result<()> {
    ensure!(
        doc.schema_version == 2
            && doc.revision > 0
            && doc.seed_migration.version == 1
            && digest(&doc.seed_migration.seed_sha256),
        "badrow_state_version"
    );
    for (id, item) in &doc.items {
        validate_observation(&item.observation)?;
        let mut hashes = BTreeSet::from([item.observation.raw_row_sha256.as_str()]);
        for other in &item.conflicting_observations {
            validate_observation(other)?;
            ensure!(
                identity(other)? == *id
                    && other.row_hash_version == item.observation.row_hash_version
                    && hashes.insert(&other.raw_row_sha256),
                "invalid_conflict_group"
            );
        }
        if let Some(r) = &item.refetch {
            r.validate()?;
        }
        validate_item_evidence(item)?;
        if let Some(r) = &item.refetch {
            ensure!(
                r.observation_revision <= item.observation_revision,
                "invalid_refetch_observation_revision"
            );
            if r.observation_revision == item.observation_revision {
                validate_refetch_result(item, r)?;
            } else if r.result.is_some() {
                // A stale completed result is valid only against its retained
                // target frame, never as evidence about this new observation.
                let past = doc
                    .events
                    .iter()
                    .rev()
                    .find(|event| {
                        event.item_id == *id
                            && event.item.observation_revision == r.observation_revision
                            && event.item.refetch.as_ref() == Some(r)
                    })
                    .context("refetch_history_missing")?;
                validate_observation(&past.item.observation)?;
                ensure!(
                    identity(&past.item.observation)? == *id,
                    "refetch_history_identity_mismatch"
                );
                validate_item_evidence(&past.item)?;
                validate_refetch_result(&past.item, r)?;
            }
        }
        ensure!(
            id == &item.id
                && identity(&item.observation)? == *id
                && item.revision > 0
                && item.observation_revision > 0,
            "invalid_item_identity"
        );
        instant(&item.first_detected_at)?;
        instant(&item.last_seen_at)?;
        if let Some(at) = &item.last_checked_at {
            instant(at)?;
        }
        if let Some(at) = &item.next_check_at {
            instant(at)?;
        }
        if item.status == Status::ApprovedExcluded {
            let d = item
                .decision
                .as_ref()
                .context("approved_decision_missing")?;
            ensure!(
                d.raw_row_sha256 == item.observation.raw_row_sha256
                    && d.raw_row_sha256s == current_hashes(item)
                    && d.observation_revision == item.observation_revision
                    && !d.reason.trim().is_empty()
                    && !d.ledger_request_id.is_empty(),
                "approved_decision_mismatch"
            );
        }
    }
    if let Some(p) = &doc.recheck_progress {
        for at in [
            &p.last_tick_at,
            &p.last_attempt_at,
            &p.last_completed_at,
            &p.last_failure_at,
        ]
        .into_iter()
        .flatten()
        {
            instant(at)?;
        }
        ensure!(
            p.last_failure_at.is_some() == p.last_failure.is_some(),
            "invalid_recheck_failure"
        );
    }
    for (i, e) in doc.events.iter().enumerate() {
        ensure!(
            e.sequence == i as u64 + 1
                && doc.items.contains_key(&e.item_id)
                && e.item.id == e.item_id,
            "badrow_history_invalid"
        );
    }
    if let Some(migration) = migration {
        let m: SeedMigration = serde_json::from_slice(migration)?;
        ensure!(m == doc.seed_migration, "badrow_migration_mismatch");
    }
    Ok(())
}

pub(super) fn load_cached(root: &str) -> Result<Arc<Snapshot>> {
    #[cfg(test)]
    SNAPSHOT_LOAD_CACHED_CALLS.with(|count| count.set(count.get() + 1));
    let canonical_root = canonical_root_string(root);
    let body = std::fs::read(path(root)).context("badrow_state_unavailable")?;
    let migration = read_optional(&marker(root))?;
    let key = (
        crate::candle_csv::sha(&body),
        migration.as_deref().map(crate::candle_csv::sha),
    );
    if let Some(doc) = snapshot_cache_lookup_and_touch(&canonical_root, &key)? {
        return Ok(doc);
    }

    let (flight, leader) = {
        let mut inflight = INFLIGHT_DECODE
            .lock()
            .map_err(|_| anyhow!("badrow_lock_unavailable"))?;
        if let Some(existing) = inflight.get(&key) {
            (existing.clone(), false)
        } else {
            // A predecessor may have populated SNAPSHOT_CACHE just before
            // releasing its flight slot.
            if let Some(doc) = snapshot_cache_lookup_and_touch(&canonical_root, &key)? {
                return Ok(doc);
            }
            let flight = Arc::new(DecodeFlight::default());
            inflight.insert(key.clone(), flight.clone());
            (flight, true)
        }
    };
    if !leader {
        #[cfg(test)]
        flight.waiters.fetch_add(1, Ordering::SeqCst);
        let mut outcome = flight.outcome.lock().unwrap_or_else(|e| e.into_inner());
        while outcome.is_none() {
            outcome = flight.done.wait(outcome).unwrap_or_else(|e| e.into_inner());
        }
        return match outcome.clone().expect("decode flight outcome set") {
            Ok(doc) => Ok(doc),
            Err(message) => Err(anyhow!(message)),
        };
    }
    let guard = DecodeFlightGuard {
        key: key.clone(),
        flight: flight.clone(),
    };
    #[cfg(test)]
    {
        let want = DECODE_LEADER_HOLD
            .lock()
            .ok()
            .and_then(|map| map.get(&key).copied());
        if let Some(want) = want {
            let deadline = Instant::now() + std::time::Duration::from_secs(10);
            while flight.waiters.load(Ordering::SeqCst) < want && Instant::now() < deadline {
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
        }
        record_decode_snapshot_call(&key);
        let panic_once = DECODE_PANIC_ONCE
            .lock()
            .ok()
            .and_then(|mut map| map.remove(&key))
            .unwrap_or(false);
        if panic_once {
            panic!("bt168_stage3_injected_decode_panic");
        }
    }
    let doc = match decode_snapshot(&body, migration.as_deref()) {
        Ok(doc) => Arc::new(doc),
        Err(error) => {
            guard.complete(Err(error.to_string()));
            return Err(error);
        }
    };
    snapshot_cache_publish(&canonical_root, key, Arc::clone(&doc))?;
    guard.complete(Ok(Arc::clone(&doc)));
    Ok(doc)
}

fn save(root: &str, doc: &Snapshot) -> Result<()> {
    let encoded = serde_json::to_string(doc)?;
    crate::backfill_util::write_atomic(&path(root), &encoded)?;
    invalidate_http_summary_cache(root);
    publish_saved_snapshot(root, Arc::new(doc.clone()), &encoded);
    Ok(())
}

/// Ownership-taking save for production callers that no longer use `doc`.
/// Avoids cloning the ~900 MiB snapshot just to publish the write-through cache.
fn save_owned(root: &str, doc: Snapshot) -> Result<()> {
    let encoded = serde_json::to_string(&doc)?;
    crate::backfill_util::write_atomic(&path(root), &encoded)?;
    invalidate_http_summary_cache(root);
    publish_saved_snapshot(root, Arc::new(doc), &encoded);
    Ok(())
}

/// Write-through for a completed save. Any failure in this best-effort
/// publication only evicts the witness; it never turns a durable save into an
/// error and never bypasses the migration contract checked by `decode_snapshot`.
fn publish_saved_snapshot(root: &str, payload: Arc<Snapshot>, encoded: &str) {
    let key = canonical_root_string(root);
    let migration = match read_optional(&marker(root)) {
        Ok(migration) => migration,
        Err(_) => {
            evict_snapshot_witness(&key);
            evict_last_confirmed_snapshot(&key);
            return;
        }
    };
    if validate_snapshot(&payload, migration.as_deref()).is_err() {
        evict_snapshot_witness(&key);
        evict_last_confirmed_snapshot(&key);
        return;
    }
    let body_sha = crate::candle_csv::sha(encoded.as_bytes());
    let cache_key = (body_sha, migration.as_deref().map(crate::candle_csv::sha));
    if snapshot_cache_publish(&key, cache_key, Arc::clone(&payload)).is_err() {
        evict_snapshot_witness(&key);
        evict_last_confirmed_snapshot(&key);
        return;
    }
    let (Ok(state_stamp), Ok(migration_stamp)) =
        (FileStamp::read(&path(root)), FileStamp::read(&marker(root)))
    else {
        evict_snapshot_witness(&key);
        evict_last_confirmed_snapshot(&key);
        return;
    };
    if !matches!(
        &state_stamp,
        FileStamp::Present { len, .. } if *len == encoded.len() as u64
    ) {
        evict_snapshot_witness(&key);
        evict_last_confirmed_snapshot(&key);
        return;
    }
    let stable = FileStamp::read(&path(root)).ok().as_ref() == Some(&state_stamp)
        && FileStamp::read(&marker(root)).ok().as_ref() == Some(&migration_stamp);
    if !stable {
        evict_snapshot_witness(&key);
        evict_last_confirmed_snapshot(&key);
        return;
    }
    // A completed validated save is our own last-confirmed snapshot even while
    // the racy witness keeps strict readers re-reading.
    store_last_confirmed_snapshot(&key, &payload);
    let verified_at = stamp_now_unix_secs(root);
    let now = Utc::now();
    let trusted = !state_stamp.racy(verified_at) && !migration_stamp.racy(verified_at);
    let retired_witness = match SNAPSHOT_WITNESS.lock() {
        Ok(mut map) => map.insert(
            key,
            SnapshotWitness {
                state: state_stamp,
                migration: migration_stamp,
                trusted,
                doc: payload,
                full_verified_at_unix_secs: now.timestamp(),
                full_verified_at: time(now),
            },
        ),
        Err(_) => None,
    };
    drop(retired_witness);
}
fn event(
    doc: &mut Snapshot,
    item: &Item,
    kind: EventKind,
    actor: Actor,
    ledger: Option<&str>,
    reason: Option<&str>,
    now: DateTime<Utc>,
) {
    doc.events.push(Event {
        sequence: doc.events.len() as u64 + 1,
        item_id: item.id.clone(),
        kind,
        at: time(now),
        actor,
        ledger_request_id: ledger.map(str::to_owned),
        reason: reason.map(str::to_owned),
        item: item.clone(),
    });
}

/// Migration is called before collectors, only after root owner admission.
pub(crate) fn ensure_migrated(root: &str) -> Result<()> {
    let _guard = LOCK
        .lock()
        .map_err(|_| anyhow!("badrow_lock_unavailable"))?;
    if path(root).try_exists()? {
        let doc = load(root)?;
        crate::candle_provenance::immutable(
            &marker(root),
            &serde_json::to_string(&doc.seed_migration)?,
        )?;
        invalidate_http_summary_cache(root);
        return Ok(());
    }
    ensure!(
        !marker(root).try_exists()?,
        "badrow_state_missing_after_migration"
    );
    let (hash, mut seed) = crate::candle_store::kis_reimport::initial_bad_row_seed()?;
    let root_path = Path::new(root).canonicalize()?;
    let name = root_path.file_name().and_then(|s| s.to_str()).context("seed_root_invalid")?;
    // The embedded approvals describe an old reimport, not every installation.
    // A missing or empty source directory means a fresh install (docker-compose
    // always creates the bind-mounted sibling even before any reimport). If it
    // holds any entry, or cannot be read, migration must still verify every raw
    // file and fail on missing/corrupt evidence.
    let source = root_path.with_file_name(format!("{name}-kis-reimport"));
    if source_is_absent_or_empty(&source).context("seed_source_unreadable")? {
        seed["entries"] = json!([]);
    }
    migrate(root, &hash, &seed, Utc::now())
}

fn source_is_absent_or_empty(source: &Path) -> std::io::Result<bool> {
    match std::fs::read_dir(source) {
        Ok(mut entries) => match entries.next() {
            None => Ok(true),
            Some(Ok(_)) => Ok(false),
            Some(Err(error)) => Err(error),
        },
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(true),
        Err(error) => Err(error),
    }
}

fn migrate(root: &str, seed_sha: &str, seed: &Value, now: DateTime<Utc>) -> Result<()> {
    let entries = seed["entries"].as_array().context("seed_entries_missing")?;
    let mut doc = Snapshot {
        schema_version: 2,
        revision: 1,
        approval_revision: 1,
        seed_migration: SeedMigration {
            version: 1,
            seed_sha256: seed_sha.into(),
            count: entries.len(),
        },
        items: BTreeMap::new(),
        events: vec![],
        recheck_progress: None,
    };
    for entry in entries {
        let src = &entry["source_evidence"];
        let mut parsed = serde_json::Map::new();
        for (name, field) in [
            ("open", "stck_oprc"),
            ("high", "stck_hgpr"),
            ("low", "stck_lwpr"),
            ("close", "stck_clpr"),
            ("volume", "acml_vol"),
        ] {
            let value: f64 = entry["raw_row"][field]
                .as_str()
                .context("seed_number_missing")?
                .trim()
                .parse()?;
            parsed.insert(name.into(), json!(value));
        }
        let mut problem_fields = vec![];
        for name in ["open", "high", "low", "close"] {
            if parsed[name].as_f64().unwrap() <= 0.0 {
                problem_fields.push(name.to_string());
            }
        }
        if entry["violation_kind"] == "ohlc_outside_range" {
            let edge = parsed["open"]
                .as_f64()
                .unwrap()
                .min(parsed["close"].as_f64().unwrap());
            if parsed["low"].as_f64().unwrap() > edge {
                problem_fields.push("low".into());
            }
            let edge = parsed["open"]
                .as_f64()
                .unwrap()
                .max(parsed["close"].as_f64().unwrap());
            if parsed["high"].as_f64().unwrap() < edge {
                problem_fields.push("high".into());
            }
        }
        let date = NaiveDate::parse_from_str(
            entry["date"].as_str().context("seed_date_missing")?,
            "%Y%m%d",
        )?;
        let o = Observation {
            market: "kr".into(),
            venue: "krx".into(),
            session: "J".into(),
            symbol: entry["code"].as_str().context("seed_code_missing")?.into(),
            period: "D".into(),
            provider: "kis".into(),
            tr_id: "FHKST03010100".into(),
            price_basis: "raw".into(),
            date: Some(date.to_string()),
            timestamp: Some(date.and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp()),
            raw_row: entry["raw_row"].clone(),
            row_hash_version: KIS_HASH.into(),
            raw_row_sha256: entry["raw_row_sha256"]
                .as_str()
                .context("seed_hash_missing")?
                .into(),
            response_sha256: src["response_sha256"]
                .as_str()
                .context("seed_response_missing")?
                .into(),
            raw_response_ref: src["raw_response_ref"]
                .as_str()
                .context("seed_ref_missing")?
                .into(),
            provider_document_id: src["provider_document_id"]
                .as_str()
                .context("seed_proof_missing")?
                .into(),
            row_index: None,
            source_evidence: serde_json::from_value(src.clone())?,
            violation_kinds: vec![entry["violation_kind"]
                .as_str()
                .context("seed_kind_missing")?
                .into()],
            problem_fields,
            parsed_ohlcv: serde_json::from_value(Value::Object(parsed))?,
            security_key: None,
        };
        validate_observation(&o)?;
        preserve_seed_raw(root, &o)?;
        let mut item = new_item(o, now)?;
        item.status = Status::ApprovedExcluded;
        item.decision = Some(Decision {
            raw_row_sha256: item.observation.raw_row_sha256.clone(),
            raw_row_sha256s: current_hashes(&item),
            observation_revision: 1,
            reason: entry["reason_note"]
                .as_str()
                .context("seed_reason_missing")?
                .into(),
            actor: Actor::SeedMigration,
            ledger_request_id: entry["approval_ref"]
                .as_str()
                .context("seed_approval_missing")?
                .into(),
            at: time(now),
        });
        ensure!(!doc.items.contains_key(&item.id), "duplicate_seed_item");
        event(
            &mut doc,
            &item,
            EventKind::SeedMigrated,
            Actor::SeedMigration,
            None,
            None,
            now,
        );
        doc.items.insert(item.id.clone(), item);
    }
    let seed_migration = serde_json::to_string(&doc.seed_migration)?;
    save_owned(root, doc)?;
    crate::candle_provenance::immutable(&marker(root), &seed_migration)?;
    invalidate_http_summary_cache(root);
    Ok(())
}

fn preserve_seed_raw(root: &str, o: &Observation) -> Result<()> {
    let dest = Path::new(root).join(&o.raw_response_ref);
    let bytes = if dest.try_exists()? {
        std::fs::read(&dest)?
    } else {
        let root = Path::new(root).canonicalize()?;
        let name = root
            .file_name()
            .and_then(|s| s.to_str())
            .context("seed_root_invalid")?;
        let run = o
            .source_evidence
            .run_id
            .as_deref()
            .context("seed_run_missing")?;
        ensure!(digest(run), "seed_run_invalid");
        std::fs::read(
            root.with_file_name(format!("{name}-kis-reimport"))
                .join(run)
                .join(&o.raw_response_ref),
        )
        .context("seed_raw_unavailable")?
    };
    ensure!(
        crate::candle_csv::sha(&bytes) == o.response_sha256,
        "seed_raw_hash_mismatch"
    );
    let payload: Value = serde_json::from_slice(&bytes)?;
    ensure!(
        payload["output2"]
            .as_array()
            .is_some_and(|rows| rows.contains(&o.raw_row)),
        "seed_row_absent_from_raw"
    );
    crate::candle_provenance::immutable(&dest, std::str::from_utf8(&bytes)?)
}

fn new_item(o: Observation, now: DateTime<Utc>) -> Result<Item> {
    Ok(Item {
        id: identity(&o)?,
        revision: 1,
        observation_revision: 1,
        observation: o,
        conflicting_observations: vec![],
        status: Status::DetectedUnhandled,
        decision: None,
        first_detected_at: time(now),
        last_seen_at: time(now),
        seen_count: 1,
        last_checked_at: None,
        next_check_at: Some(time(now)),
        refetch: None,
        correction: None,
        resolution: None,
    })
}

/// Unit 2 supplies verified raw/proof context, not HTTP callers. Persists no candles.
pub(crate) fn record(root: &str, o: Observation, now: DateTime<Utc>) -> Result<Item> {
    record_inner(root, o, now, false)
}
/// Unit 2 calls this for raw variants concurrently observed at the same label.
pub(crate) fn record_conflict(root: &str, o: Observation, now: DateTime<Utc>) -> Result<Item> {
    record_inner(root, o, now, true)
}
fn current_hashes(item: &Item) -> Vec<String> {
    std::iter::once(&item.observation)
        .chain(item.conflicting_observations.iter())
        .map(|o| o.raw_row_sha256.clone())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}
fn record_inner(root: &str, o: Observation, now: DateTime<Utc>, concurrent: bool) -> Result<Item> {
    validate_observation(&o)?;
    let raw = std::fs::read(Path::new(root).join(&o.raw_response_ref))?;
    ensure!(
        crate::candle_csv::sha(&raw) == o.response_sha256,
        "badrow_raw_hash_mismatch"
    );
    let payload: Value = serde_json::from_slice(&raw)?;
    let field = if o.provider == "kis" {
        "output2"
    } else if minute_ncnt(&o.period).is_some() {
        "g3203OutBlock1"
    } else {
        "g3204OutBlock1"
    };
    let rows = payload[field]
        .as_array()
        .context("badrow_raw_rows_missing")?;
    ensure!(
        o.row_index.map_or_else(
            || rows.contains(&o.raw_row),
            |i| rows.get(i) == Some(&o.raw_row)
        ),
        "badrow_raw_row_mismatch"
    );
    let _guard = LOCK
        .lock()
        .map_err(|_| anyhow!("badrow_lock_unavailable"))?;
    let mut doc = load(root)?;
    let id = identity(&o)?;
    let mut item = match doc.items.get(&id).cloned() {
        Some(item) => item,
        None => new_item(o.clone(), now)?,
    };
    let is_new = !doc.items.contains_key(&id);
    let known = std::iter::once(&item.observation)
        .chain(item.conflicting_observations.iter())
        .any(|old| {
            old.raw_row_sha256 == o.raw_row_sha256 && old.row_hash_version == o.row_hash_version
        });
    let changed = !is_new
        && (!known || item.status == Status::ResolvedByProvider || item.correction.is_some());
    if changed {
        if item.refetch.is_some() || item.correction.is_some() || item.resolution.is_some() {
            event(
                &mut doc,
                &item,
                EventKind::ObservationSuperseded,
                Actor::Collector,
                None,
                None,
                now,
            );
        }
        item.revision += 1;
        item.observation_revision += 1;
        item.status = Status::DetectedUnhandled;
        item.decision = None;
        item.correction = None;
        item.resolution = None;
        doc.approval_revision += 1;
    }
    if concurrent && !known && !is_new {
        ensure!(
            item.observation.row_hash_version == o.row_hash_version,
            "conflict_hash_version_mismatch"
        );
        item.conflicting_observations.push(o);
        item.conflicting_observations
            .sort_by(|a, b| a.raw_row_sha256.cmp(&b.raw_row_sha256));
    } else if !known || is_new {
        item.observation = o;
        item.conflicting_observations.clear();
    } else if item.observation.raw_row_sha256 == o.raw_row_sha256 {
        item.observation = o;
    } else if let Some(old) = item
        .conflicting_observations
        .iter_mut()
        .find(|old| old.raw_row_sha256 == o.raw_row_sha256)
    {
        *old = o;
    }
    item.last_seen_at = time(now);
    if !is_new {
        item.seen_count += 1;
    }
    item.last_checked_at = Some(time(now));
    item.next_check_at = Some(time(now + Duration::days(7)));
    if is_new || changed {
        event(
            &mut doc,
            &item,
            if is_new {
                EventKind::AutoDetected
            } else if concurrent {
                EventKind::ConflictDetected
            } else {
                EventKind::ObservationChanged
            },
            Actor::Collector,
            None,
            None,
            now,
        );
    }
    doc.items.insert(id, item.clone());
    doc.revision += 1;
    save_owned(root, doc)?;
    Ok(item)
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Selection {
    pub id: String,
    pub revision: u64,
    pub raw_row_sha256: String,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Mutation {
    pub items: Vec<Selection>,
    pub reason: String,
    pub ledger_request_id: String,
}

fn selected(doc: &Snapshot, items: &[Selection]) -> Result<Vec<Item>> {
    ensure!(
        !items.is_empty() && items.len() <= BATCH_LIMIT,
        "batch_limit"
    );
    let mut seen = BTreeSet::new();
    items
        .iter()
        .map(|s| {
            ensure!(
                digest(&s.id) && digest(&s.raw_row_sha256) && seen.insert(s.id.as_str()),
                "invalid_selection"
            );
            let item = doc.items.get(&s.id).context("item_not_found")?;
            ensure!(
                item.revision == s.revision && item.observation.raw_row_sha256 == s.raw_row_sha256,
                "item_changed"
            );
            Ok(item.clone())
        })
        .collect()
}
pub(crate) fn mutate(
    root: &str,
    action: &str,
    request: &Mutation,
    now: DateTime<Utc>,
) -> Result<Snapshot> {
    ensure!(matches!(action, "approve" | "revoke"), "invalid_action");
    ensure!(
        !request.reason.trim().is_empty()
            && request.reason.chars().count() <= 1000
            && request.ledger_request_id.starts_with("op-")
            && safe(&request.ledger_request_id),
        "invalid_mutation"
    );
    let _guard = LOCK
        .lock()
        .map_err(|_| anyhow!("badrow_lock_unavailable"))?;
    let mut doc = load(root)?;
    // Durable replay also covers an upstream response lost after core commit.
    if doc
        .events
        .iter()
        .any(|e| e.ledger_request_id.as_deref() == Some(&request.ledger_request_id))
    {
        return Ok(doc);
    }
    let items = selected(&doc, &request.items)?;
    let first = &items[0].observation;
    for item in &items {
        let o = &item.observation;
        ensure!(
            o.market == first.market
                && o.period == first.period
                && o.date == first.date
                && o.date.is_some(),
            "batch_group_mismatch"
        );
        ensure!(
            item.status != Status::ResolvedByProvider,
            "already_resolved"
        );
    }
    for mut item in items {
        item.revision += 1;
        item.status = if action == "approve" {
            Status::ApprovedExcluded
        } else {
            Status::DetectedUnhandled
        };
        item.decision = Some(Decision {
            raw_row_sha256: item.observation.raw_row_sha256.clone(),
            raw_row_sha256s: current_hashes(&item),
            observation_revision: item.observation_revision,
            reason: request.reason.trim().into(),
            actor: Actor::Operator,
            ledger_request_id: request.ledger_request_id.clone(),
            at: time(now),
        });
        event(
            &mut doc,
            &item,
            if action == "approve" {
                EventKind::OperatorApproved
            } else {
                EventKind::OperatorUnapproved
            },
            Actor::Operator,
            Some(&request.ledger_request_id),
            Some(request.reason.trim()),
            now,
        );
        doc.items.insert(item.id.clone(), item);
    }
    doc.revision += 1;
    doc.approval_revision += 1;
    save(root, &doc)?;
    Ok(doc)
}

pub(crate) fn refetch_guard(
    doc: &Snapshot,
    selections: &[Selection],
    now: DateTime<Utc>,
) -> Result<()> {
    let items = selected(doc, selections)?;
    let queued = doc
        .items
        .values()
        .filter_map(|i| {
            i.refetch
                .as_ref()
                .filter(|r| r.state == RefetchState::Queued)
                .map(|r| r.request_id.as_str())
        })
        .collect::<BTreeSet<_>>()
        .len();
    let running = doc
        .items
        .values()
        .filter_map(|i| {
            i.refetch
                .as_ref()
                .filter(|r| r.state == RefetchState::Running)
                .map(|r| r.request_id.as_str())
        })
        .collect::<BTreeSet<_>>()
        .len();
    ensure!(
        queued + items.len() <= BATCH_LIMIT,
        "refetch_capacity_exceeded"
    );
    ensure!(running < REFETCH_CONCURRENCY, "refetch_busy");
    let mut coordinates = BTreeSet::new();
    for item in items {
        let o = &item.observation;
        ensure!(
            o.date.is_some() && o.timestamp.is_some(),
            "refetch_date_unknown"
        );
        ensure!(
            coordinates.insert((
                o.market.clone(),
                o.venue.clone(),
                o.symbol.clone(),
                o.period.clone()
            )),
            "duplicate_refetch_coordinate"
        );
        for other in doc
            .items
            .values()
            .filter(|other| coordinate_key(&other.observation) == coordinate_key(o))
        {
            if let Some(r) = &other.refetch {
                ensure!(
                    !matches!(r.state, RefetchState::Queued | RefetchState::Running),
                    "refetch_already_pending"
                );
                if let Some(at) = &r.last_attempt_at {
                    ensure!(
                        now.signed_duration_since(instant(at)?).num_seconds()
                            >= REFETCH_COOLDOWN_SECONDS,
                        "refetch_cooldown"
                    );
                }
            }
        }
    }
    Ok(())
}

fn coordinate_key(o: &Observation) -> (&str, &str, &str, &str, Option<&str>) {
    (
        &o.market,
        &o.venue,
        &o.symbol,
        &o.period,
        o.security_key.as_deref(),
    )
}

fn canonical_rows(root: &str, o: &Observation) -> Result<Vec<crate::candle_csv::Row>> {
    validate_observation(o)?;
    let rows = crate::candle_csv::read(&canonical_path(root, o)?)?;
    validate_canonical_rows(&rows)?;
    Ok(rows)
}

fn canonical_path(root: &str, o: &Observation) -> Result<PathBuf> {
    use crate::us_ticker_identity::coords::{self, UsStoreLayout, MIGRATION_REQUIRED};
    if o.market == "us" {
        if let Some(raw) = o.security_key.as_deref() {
            let key: crate::us_ticker_identity::UsSecurityKey = raw
                .parse()
                .context("invalid_security_key")?;
            // A resolved key never falls back to the legacy `{symbol}.csv`.
            return coords::by_id_csv_path(root, &o.period, &key);
        }
        if matches!(coords::detect_layout(root)?, UsStoreLayout::ByIdV1 { .. }) {
            anyhow::bail!("{MIGRATION_REQUIRED}: US observation lacks security_key");
        }
    }
    let venue = if o.market == "us" {
        "us"
    } else {
        o.venue.as_str()
    };
    Ok(Path::new(root)
        .join("candle-store")
        .join(venue)
        .join(&o.period)
        .join(format!("{}.csv", o.symbol)))
}

fn validate_canonical_rows(rows: &[crate::candle_csv::Row]) -> Result<()> {
    ensure!(
        crate::candle_integrity::violations(&rows.iter().map(|r| r.candle).collect::<Vec<_>>())
            .is_empty(),
        "canonical_integrity_unavailable"
    );
    Ok(())
}

fn canonical_timeframe(period: &str) -> Result<Option<crate::candle_expectations::Timeframe>> {
    if minute_ncnt(period).is_some() {
        Ok(None)
    } else {
        crate::candle_expectations::Timeframe::parse(period).map(Some)
    }
}

fn canonical_bucket(
    timestamp: i64,
    timeframe: Option<crate::candle_expectations::Timeframe>,
) -> Result<String> {
    match timeframe {
        None => Ok(timestamp.to_string()),
        Some(timeframe) => {
            let date = DateTime::from_timestamp(timestamp, 0)
                .context("canonical_date_invalid")?
                .date_naive();
            Ok(timeframe.label(date))
        }
    }
}

// Ingestion makes its decision against the rows it just read.
fn represented(o: &Observation, rows: &[crate::candle_csv::Row]) -> Result<Option<bool>> {
    let Some(wanted) = bucket(o)? else {
        return Ok(None);
    };
    let timeframe = canonical_timeframe(&o.period)?;
    for row in rows {
        if canonical_bucket(row.candle.ts, timeframe)? == wanted {
            return Ok(Some(true));
        }
    }
    Ok(Some(false))
}

#[derive(Debug)]
struct CanonicalTransientContention(String);

impl std::fmt::Display for CanonicalTransientContention {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for CanonicalTransientContention {}

fn is_transient_wal_contention(error: &anyhow::Error) -> bool {
    crate::candle_wal::is_transient_read_contention(error)
}

fn is_checksum_mismatch_during_write(error: &anyhow::Error) -> bool {
    error.chain().any(|cause| {
        let msg = cause.to_string();
        msg.contains("WAL/CSV checksum mismatch") || msg.contains("ledger/CSV checksum mismatch")
    })
}

fn is_transient_canonical_contention(error: &anyhow::Error) -> bool {
    error.downcast_ref::<CanonicalTransientContention>().is_some()
        || error
            .chain()
            .any(|cause| cause.downcast_ref::<CanonicalTransientContention>().is_some())
}

#[derive(Default)]
struct CanonicalLookup {
    buckets: HashMap<CanonicalCoordinate, Arc<HashSet<String>>>,
    views: HashMap<String, crate::candle_wal::RootReadView>,
}

impl CanonicalLookup {
    fn present(&mut self, root: &str, o: &Observation) -> Result<Option<bool>> {
        // List, summary and detail only pass observations validated by load.
        let Some(wanted) = bucket(o)? else {
            return Ok(None);
        };
        let coordinate = (canonical_path(root, o)?, o.period.clone());
        if let Some(buckets) = self.buckets.get(&coordinate) {
            return Ok(Some(buckets.contains(&wanted)));
        }
        let buckets = self.canonical_buckets_with_retry(&coordinate)?;
        let present = buckets.contains(&wanted);
        self.buckets.insert(coordinate, buckets);
        Ok(Some(present))
    }

    fn invalidate_view_for(&mut self, path: &Path) {
        if let Some(store) = path
            .ancestors()
            .find(|p| p.file_name().is_some_and(|n| n == "candle-store"))
        {
            if let Some(root) = store.parent().and_then(Path::to_str) {
                self.views.remove(root);
            }
        }
    }

    fn canonical_buckets_with_retry(
        &mut self,
        coordinate: &CanonicalCoordinate,
    ) -> Result<Arc<HashSet<String>>> {
        const RETRY_DELAYS_MS: [u64; 2] = [10, 20];
        for delay_ms in RETRY_DELAYS_MS {
            match self.canonical_buckets_once(coordinate) {
                Ok(buckets) => return Ok(buckets),
                Err(error) if is_transient_canonical_contention(&error) => {
                    self.invalidate_view_for(&coordinate.0);
                    std::thread::sleep(std::time::Duration::from_millis(delay_ms));
                }
                Err(error) => return Err(error),
            }
        }
        self.canonical_buckets_once(coordinate)
    }

    fn canonical_buckets_once(
        &mut self,
        coordinate: &CanonicalCoordinate,
    ) -> Result<Arc<HashSet<String>>> {
        let (path, period) = coordinate;
        // The stamp only checks for replacement during the read/WAL check. It
        // cannot establish content identity for a subsequent request.
        let stamp = FileStamp::read(path)?;
        let Some(body) = read_optional(path).context("canonical_integrity_unavailable")? else {
            self.check_canonical_readable(path, None, &stamp)?;
            return Ok(Arc::default());
        };
        #[cfg(test)]
        CANONICAL_HASHES.with(|count| count.set(count.get() + 1));
        let actual_csv_sha = crate::candle_csv::sha(&body);
        let key = (coordinate.clone(), actual_csv_sha.clone());
        let cached = CANONICAL_CACHE
            .lock()
            .map_err(|_| anyhow!("badrow_lock_unavailable"))?
            .get(&key)
            .cloned();
        if let Some(buckets) = cached {
            self.check_canonical_readable(path, Some(&actual_csv_sha), &stamp)?;
            return Ok(buckets);
        }

        #[cfg(test)]
        CANONICAL_VALIDATIONS.with(|count| count.set(count.get() + 1));
        let rows = std::str::from_utf8(&body)
            .context("canonical_integrity_unavailable")?
            .lines()
            .map(crate::candle_csv::Row::parse)
            .collect::<Result<Vec<_>>>()
            .context("canonical_integrity_unavailable")?;
        validate_canonical_rows(&rows)?;
        let timeframe = canonical_timeframe(period)?;
        let buckets = Arc::new(
            rows.iter()
                .map(|r| canonical_bucket(r.candle.ts, timeframe))
                .collect::<Result<HashSet<_>>>()?,
        );

        self.check_canonical_readable(path, Some(&actual_csv_sha), &stamp)?;
        let mut cache = CANONICAL_CACHE
            .lock()
            .map_err(|_| anyhow!("badrow_lock_unavailable"))?;
        let retired = (cache.len() == CANONICAL_CACHE_CAPACITY && !cache.contains_key(&key))
            .then(|| std::mem::take(&mut *cache));
        cache.insert(key, Arc::clone(&buckets));
        drop(cache);
        drop(retired);
        Ok(buckets)
    }

    fn check_canonical_readable(
        &mut self,
        path: &Path,
        sha: Option<&str>,
        stamp: &FileStamp,
    ) -> Result<()> {
        let result = crate::candle_wal::check_readable_with_reusable_view(
            &mut self.views,
            path,
            sha,
        );
        let current_stamp = FileStamp::read(path)?;
        match result {
            Ok(()) => {
                if current_stamp != *stamp {
                    return Err(anyhow::Error::new(CanonicalTransientContention(
                        "canonical_file_changed".into(),
                    )));
                }
                Ok(())
            }
            Err(error) => {
                if is_transient_wal_contention(&error) {
                    return Err(error.context(CanonicalTransientContention(
                        "canonical_transient_contention".into(),
                    )));
                }
                if current_stamp != *stamp && is_checksum_mismatch_during_write(&error) {
                    return Err(anyhow::Error::new(CanonicalTransientContention(
                        "canonical_file_changed".into(),
                    )));
                }
                Err(error.context("recovery_conflict: isolated CSV"))
            }
        }
    }
}

pub(crate) fn public_item(root: &str, item: &Item) -> Result<Value> {
    public_item_with_lookup(root, item, &mut CanonicalLookup::default())
}

fn public_item_value(item: &Item, canonical_present: Option<bool>) -> Result<Value> {
    let o = &item.observation;
    let mut value = json!({"id":item.id,"revision":item.revision,"observation_revision":item.observation_revision,"market":o.market,"venue":o.venue,"session":o.session,"symbol":o.symbol,"period":o.period,"provider":o.provider,"tr_id":o.tr_id,"price_basis":o.price_basis,"date":o.date,"timestamp":o.timestamp,"bucket":bucket(o)?,"status":item.status,"violation_kinds":o.violation_kinds,"problem_fields":o.problem_fields,"parsed_ohlcv":o.parsed_ohlcv,"raw_row_sha256":o.raw_row_sha256,"current_raw_row_sha256s":current_hashes(item),"conflict_count":item.conflicting_observations.len(),"first_detected_at":item.first_detected_at,"last_seen_at":item.last_seen_at,"last_checked_at":item.last_checked_at,"next_check_at":item.next_check_at,"canonical_present":canonical_present,"refetch":item.refetch,"refetch_is_current":item.refetch.as_ref().is_some_and(|r|r.observation_revision==item.observation_revision),"correction":item.correction,"resolution":item.resolution});
    if let Some(key) = o.security_key.as_deref() {
        value["security_key"] = json!(key);
    }
    Ok(value)
}

fn public_item_with_lookup(root: &str, item: &Item, lookup: &mut CanonicalLookup) -> Result<Value> {
    let present = lookup.present(root, &item.observation)?;
    public_item_value(item, present)
}

#[derive(Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Filter {
    pub market: Option<String>,
    pub venue: Option<String>,
    pub session: Option<String>,
    pub symbol: Option<String>,
    pub period: Option<String>,
    pub security_key: Option<String>,
    pub status: Option<Status>,
    pub violation_kind: Option<String>,
    pub date_from: Option<String>,
    pub date_to: Option<String>,
    pub page: Option<usize>,
    pub page_size: Option<usize>,
}
fn matches(item: &Item, f: &Filter) -> bool {
    let o = &item.observation;
    [
        (f.market.as_ref(), &o.market),
        (f.venue.as_ref(), &o.venue),
        (f.session.as_ref(), &o.session),
        (f.symbol.as_ref(), &o.symbol),
        (f.period.as_ref(), &o.period),
    ]
    .iter()
    .all(|(wanted, v)| wanted.is_none_or(|w| w == *v))
        && f.security_key
            .as_ref()
            .is_none_or(|w| o.security_key.as_ref() == Some(w))
        && f.status.as_ref().is_none_or(|s| s == &item.status)
        && f.violation_kind
            .as_ref()
            .is_none_or(|v| o.violation_kinds.contains(v))
        && f.date_from
            .as_ref()
            .is_none_or(|v| o.date.as_ref().is_some_and(|d| d >= v))
        && f.date_to
            .as_ref()
            .is_none_or(|v| o.date.as_ref().is_some_and(|d| d <= v))
}
fn validate_filter(f: &Filter) -> Result<()> {
    let size = f.page_size.unwrap_or(50);
    let page = f.page.unwrap_or(1);
    ensure!(
        (1..=50).contains(&size) && page > 0 && page <= 1_000_000,
        "invalid_pagination"
    );
    for v in [&f.date_from, &f.date_to].into_iter().flatten() {
        NaiveDate::parse_from_str(v, "%Y-%m-%d").context("invalid_date_filter")?;
    }
    ensure!(
        f.date_from
            .as_ref()
            .zip(f.date_to.as_ref())
            .is_none_or(|(a, b)| a <= b),
        "invalid_date_filter"
    );
    for v in [
        &f.market,
        &f.venue,
        &f.session,
        &f.symbol,
        &f.period,
        &f.violation_kind,
    ]
    .into_iter()
    .flatten()
    {
        ensure!(safe(v), "invalid_filter");
    }
    ensure!(
        f.market.as_deref().is_none_or(|v| matches!(v, "kr" | "us"))
            && f.period
                .as_deref()
                .is_none_or(|v| valid_period(f.market.as_deref(), v)),
        "invalid_filter"
    );
    Ok(())
}
pub(crate) fn list(root: &str, f: &Filter) -> Result<Value> {
    validate_filter(f)?;
    let size = f.page_size.unwrap_or(50);
    let page = f.page.unwrap_or(1);
    let doc = load_cached_witnessed(root)?;
    let items: Vec<_> = doc.items.values().filter(|i| matches(i, f)).collect();
    let mut lookup = CanonicalLookup::default();
    let view = items
        .iter()
        .skip((page - 1) * size)
        .take(size)
        .map(|i| public_item_with_lookup(root, i, &mut lookup))
        .collect::<Result<Vec<_>>>()?;
    Ok(
        json!({"schema_version":2,"revision":doc.revision,"approval_revision":doc.approval_revision,"total":items.len(),"page":page,"page_size":size,"items":view}),
    )
}
/// Last field: true = full verification (`summary`), false = incremental (HTTP).
type SummaryFlightKey = (SummaryCacheKey, u64, u64, bool);
type SummaryFlightOutcome = std::result::Result<(Value, usize), Arc<anyhow::Error>>;
#[derive(Default)]
struct SummaryFlight {
    outcome: Mutex<Option<SummaryFlightOutcome>>,
    done: Condvar,
    #[cfg(test)]
    waiters: std::sync::atomic::AtomicUsize,
}
static INFLIGHT_SUMMARY: LazyLock<Mutex<HashMap<SummaryFlightKey, Arc<SummaryFlight>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));
#[cfg(test)]
static SUMMARY_COMPUTE_CALLS: LazyLock<Mutex<HashMap<String, usize>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));
#[cfg(test)]
static INCREMENTAL_LOAD_CALLS: LazyLock<Mutex<HashMap<String, usize>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));
#[cfg(test)]
static SUMMARY_LEADER_HOLD: LazyLock<Mutex<HashMap<String, usize>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

#[derive(Clone)]
struct SummaryFinished {
    value: Value,
    coord_count: usize,
    from_transient_fallback: bool,
}
pub(crate) const HTTP_SUMMARY_STALE_WAIT: std::time::Duration =
    std::time::Duration::from_secs(2);
#[cfg(test)]
static HTTP_SUMMARY_STALE_WAIT_MS: LazyLock<Mutex<HashMap<String, u64>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));
#[cfg(test)]
static HTTP_SUMMARY_WORKER_DELAY_MS: LazyLock<Mutex<HashMap<String, u64>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

fn http_summary_stale_wait(canonical_root: &str) -> std::time::Duration {
    #[cfg(test)]
    {
        if let Some(ms) = HTTP_SUMMARY_STALE_WAIT_MS
            .lock()
            .ok()
            .and_then(|map| map.get(canonical_root).copied())
        {
            return std::time::Duration::from_millis(ms);
        }
    }
    let _ = canonical_root;
    HTTP_SUMMARY_STALE_WAIT
}

#[cfg(test)]
pub(crate) fn set_http_summary_stale_wait_for_test(root: &str, ms: u64) {
    let key = canonical_root_string(root);
    if ms == 2_000 {
        HTTP_SUMMARY_STALE_WAIT_MS.lock().unwrap().remove(&key);
    } else {
        HTTP_SUMMARY_STALE_WAIT_MS
            .lock()
            .unwrap()
            .insert(key, ms);
    }
}

#[cfg(test)]
pub(crate) fn set_http_summary_worker_delay_for_test(root: &str, ms: u64) {
    let key = canonical_root_string(root);
    if ms == 0 {
        HTTP_SUMMARY_WORKER_DELAY_MS.lock().unwrap().remove(&key);
    } else {
        HTTP_SUMMARY_WORKER_DELAY_MS
            .lock()
            .unwrap()
            .insert(key, ms);
    }
}

struct HttpSummaryFlight {
    outcome: Mutex<Option<std::result::Result<SummaryFinished, Arc<anyhow::Error>>>>,
    done: Condvar,
    #[cfg(test)]
    waiters: std::sync::atomic::AtomicUsize,
}
impl Default for HttpSummaryFlight {
    fn default() -> Self {
        Self {
            outcome: Mutex::new(None),
            done: Condvar::new(),
            #[cfg(test)]
            waiters: std::sync::atomic::AtomicUsize::new(0),
        }
    }
}
static INFLIGHT_HTTP_SUMMARY: LazyLock<Mutex<HashMap<SummaryCacheKey, Arc<HttpSummaryFlight>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));
#[cfg(test)]
static HTTP_SUMMARY_LEADER_HOLD: LazyLock<Mutex<HashMap<String, usize>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));
struct HttpSummaryFlightGuard {
    key: SummaryCacheKey,
    flight: Arc<HttpSummaryFlight>,
}
impl Drop for HttpSummaryFlightGuard {
    fn drop(&mut self) {
        {
            let mut outcome = self
                .flight
                .outcome
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            if outcome.is_none() {
                *outcome = Some(Err(Arc::new(anyhow!("summary_compute_aborted"))));
            }
        }
        let mut inflight = INFLIGHT_HTTP_SUMMARY
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if inflight
            .get(&self.key)
            .is_some_and(|flight| Arc::ptr_eq(flight, &self.flight))
        {
            inflight.remove(&self.key);
        }
        drop(inflight);
        self.flight.done.notify_all();
    }
}

fn is_transient_shared_summary(error: &anyhow::Error) -> bool {
    is_transient_canonical_contention(error)
        || error.chain().any(|cause| {
            cause
                .downcast_ref::<SharedSummaryError>()
                .is_some_and(|shared| is_transient_canonical_contention(&shared.0))
        })
}

/// Evict every summary projection rooted at `canonical_root` after a
/// non-transient failure so the next call must recompute or fail closed.
fn evict_root_summary_caches(canonical_root: &str) {
    if let Ok(mut cache) = LAST_CONFIRMED_SUMMARY.lock() {
        cache.retain(|key, _| key.canonical_root != canonical_root);
    }
    if let Ok(mut cache) = HTTP_SUMMARY_CACHE.lock() {
        cache.retain(|key, _| key.canonical_root != canonical_root);
    }
    if let Ok(mut cache) = LAST_CONFIRMED_LIST.lock() {
        cache.retain(|key, _| key.0.canonical_root != canonical_root);
    }
    if let Ok(mut cache) = HTTP_LIST_CACHE.lock() {
        cache.retain(|key, _| key.0.canonical_root != canonical_root);
    }
    evict_last_confirmed_snapshot(canonical_root);
    policy::evict_status_cache(canonical_root);
    bump_http_summary_epoch(canonical_root);
    let removed_witness = SNAPSHOT_WITNESS
        .lock()
        .ok()
        .and_then(|mut map| map.remove(canonical_root));
    drop(removed_witness);
    if let Ok(mut map) = VERIFIED_SUMMARY_COORDS.lock() {
        map.retain(|key, _| key.0 != canonical_root);
    }
}

fn start_http_summary_flight(
    root: String,
    f: Filter,
    now: DateTime<Utc>,
    cache_key: SummaryCacheKey,
    flight: Arc<HttpSummaryFlight>,
) {
    let thread_key = cache_key.clone();
    let thread_flight = flight.clone();
    let canonical_root = cache_key.canonical_root.clone();
    let spawned = std::thread::Builder::new()
        .name("badrow-summary-refresh".into())
        .spawn(move || {
            let guard = HttpSummaryFlightGuard {
                key: thread_key.clone(),
                flight: thread_flight.clone(),
            };
            #[cfg(test)]
            {
                let want = HTTP_SUMMARY_LEADER_HOLD
                    .lock()
                    .unwrap()
                    .get(&thread_key.canonical_root)
                    .copied();
                if let Some(want) = want {
                    let deadline = Instant::now() + std::time::Duration::from_secs(10);
                    while thread_flight.waiters.load(Ordering::SeqCst) < want
                        && Instant::now() < deadline
                    {
                        std::thread::sleep(std::time::Duration::from_millis(1));
                    }
                }
                if let Some(delay_ms) = HTTP_SUMMARY_WORKER_DELAY_MS
                    .lock()
                    .unwrap()
                    .get(&thread_key.canonical_root)
                    .copied()
                {
                    std::thread::sleep(std::time::Duration::from_millis(delay_ms));
                }
            }
            let result = (|| -> Result<SummaryFinished> {
                // Re-check once as flight leader: a predecessor may have
                // populated the cache just before handing off the flight slot.
                if let Some(value) = http_summary_cache_lookup(&root, &thread_key)? {
                    return Ok(SummaryFinished {
                        value,
                        coord_count: 0,
                        from_transient_fallback: false,
                    });
                }
                let invalidation_epoch = http_summary_epoch(&thread_key.canonical_root);
                let state_stamp =
                    FileStamp::read(&path(&root)).context("badrow_state_unavailable")?;
                let migration_stamp = FileStamp::read(&marker(&root))?;
                let finished = summary_run(&root, &f, now, false)?;
                if !finished.from_transient_fallback {
                    store_http_summary_cache(
                        thread_key.clone(),
                        finished.value.clone(),
                        finished.coord_count,
                        invalidation_epoch,
                        state_stamp,
                        migration_stamp,
                    );
                }
                Ok(finished)
            })()
            .map_err(Arc::new);
            if let Err(error) = &result {
                if !is_transient_shared_summary(error) {
                    evict_root_summary_caches(&canonical_root);
                }
            }
            *thread_flight
                .outcome
                .lock()
                .unwrap_or_else(|e| e.into_inner()) = Some(result);
            drop(guard);
        });
    if let Err(error) = spawned {
        let mut inflight = INFLIGHT_HTTP_SUMMARY
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if inflight
            .get(&cache_key)
            .is_some_and(|existing| Arc::ptr_eq(existing, &flight))
        {
            inflight.remove(&cache_key);
        }
        drop(inflight);
        *flight.outcome.lock().unwrap_or_else(|e| e.into_inner()) = Some(Err(Arc::new(anyhow!(
            "summary_worker_spawn_failed: {error}"
        ))));
        flight.done.notify_all();
    }
}

/// Error handed to followers of a failed flight; keeps the leader's message and chain.
#[derive(Debug)]
struct SharedSummaryError(Arc<anyhow::Error>);
impl std::fmt::Display for SharedSummaryError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}
impl std::error::Error for SharedSummaryError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        self.0.chain().nth(1)
    }
}

/// Removes the flight and wakes followers even if the leader panics.
struct SummaryFlightGuard {
    key: SummaryFlightKey,
    flight: Arc<SummaryFlight>,
}
impl Drop for SummaryFlightGuard {
    fn drop(&mut self) {
        {
            let mut outcome = self.flight.outcome.lock().unwrap_or_else(|e| e.into_inner());
            if outcome.is_none() {
                *outcome = Some(Err(Arc::new(anyhow!("summary_compute_aborted"))));
            }
        }
        INFLIGHT_SUMMARY
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&self.key);
        self.flight.done.notify_all();
    }
}

fn singleflight_summary(
    key: SummaryFlightKey,
    compute: impl FnOnce() -> Result<(Value, usize)>,
) -> SummaryFlightOutcome {
    let (flight, leader) = {
        let mut inflight = INFLIGHT_SUMMARY.lock().unwrap_or_else(|e| e.into_inner());
        match inflight.get(&key) {
            Some(existing) => (existing.clone(), false),
            None => {
                let flight = Arc::new(SummaryFlight::default());
                inflight.insert(key.clone(), flight.clone());
                (flight, true)
            }
        }
    };
    if !leader {
        #[cfg(test)]
        flight.waiters.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let mut outcome = flight.outcome.lock().unwrap_or_else(|e| e.into_inner());
        while outcome.is_none() {
            outcome = flight.done.wait(outcome).unwrap_or_else(|e| e.into_inner());
        }
        return outcome.clone().expect("flight outcome set");
    }
    let guard = SummaryFlightGuard { key: key.clone(), flight: flight.clone() };
    #[cfg(test)]
    {
        let want = SUMMARY_LEADER_HOLD
            .lock()
            .unwrap()
            .get(&key.0.canonical_root)
            .copied();
        if let Some(want) = want {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
            while flight.waiters.load(std::sync::atomic::Ordering::SeqCst) < want
                && std::time::Instant::now() < deadline
            {
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
        }
        *SUMMARY_COMPUTE_CALLS
            .lock()
            .unwrap()
            .entry(key.0.canonical_root.clone())
            .or_insert(0) += 1;
    }
    let result = compute().map_err(Arc::new);
    *flight.outcome.lock().unwrap_or_else(|e| e.into_inner()) = Some(result.clone());
    drop(guard);
    result
}

/// Full verification of every coordinate (never reads the incremental table);
/// on success it records the verified witnesses so the next HTTP request hits.
pub(crate) fn summary(root: &str, f: &Filter, now: DateTime<Utc>) -> Result<Value> {
    summary_run(root, f, now, true).map(|finished| finished.value)
}

#[allow(dead_code)] // Direct verification path used by regression tests; HTTP goes through the TTL wrapper.
pub(crate) fn summary_for_http(root: &str, f: &Filter, now: DateTime<Utc>) -> Result<Value> {
    summary_run(root, f, now, false).map(|finished| finished.value)
}

fn registered_http_summary_owner(
    root: &str,
) -> Result<Option<Arc<crate::series_ledger_store::StoreHandle>>> {
    use crate::series_ledger_store::{ErrorKind as StoreErrorKind, StoreHandle};
    match StoreHandle::for_registered_root(Path::new(root)) {
        Ok(owner) => Ok(Some(owner)),
        Err(e)
            if e.kind == StoreErrorKind::OwnerMismatch && e.detail == "root is not registered" =>
        {
            Ok(None)
        }
        Err(e) if e.is_not_found() => Ok(None),
        Err(e) => Err(e.into()),
    }
}

fn http_summary_cache_lookup(root: &str, cache_key: &SummaryCacheKey) -> Result<Option<Value>> {
    let epoch = http_summary_epoch(&cache_key.canonical_root);
    let state_stamp = FileStamp::read(&path(root)).context("badrow_state_unavailable")?;
    let migration_stamp = FileStamp::read(&marker(root))?;
    http_summary_cache_lookup_stamped(cache_key, epoch, state_stamp, migration_stamp)
}

fn http_summary_cache_lookup_stamped(
    cache_key: &SummaryCacheKey,
    epoch: u64,
    state_stamp: FileStamp,
    migration_stamp: FileStamp,
) -> Result<Option<Value>> {
    let hit = {
        let mut cache = HTTP_SUMMARY_CACHE
            .lock()
            .map_err(|_| anyhow!("badrow_lock_unavailable"))?;
        match cache.get(cache_key) {
            Some(entry)
                if entry.inserted_at.elapsed() < HTTP_SUMMARY_CACHE_TTL
                    && entry.invalidation_epoch == epoch
                    && entry.state_stamp == state_stamp
                    && entry.migration_stamp == migration_stamp =>
            {
                Some((entry.value.clone(), entry.coord_count))
            }
            Some(_) => {
                cache.remove(cache_key);
                None
            }
            None => None,
        }
    };
    let Some((value, coord_count)) = hit else {
        return Ok(None);
    };
    #[cfg(test)]
    {
        if let Ok(mut counts) = SUMMARY_COUNTS.lock() {
            counts.insert(cache_key.canonical_root.clone(), (0, coord_count));
        }
    }
    #[cfg(not(test))]
    let _ = coord_count;
    Ok(Some(value))
}

fn store_http_summary_cache(
    cache_key: SummaryCacheKey,
    value: Value,
    coord_count: usize,
    invalidation_epoch: u64,
    state_stamp: FileStamp,
    migration_stamp: FileStamp,
) {
    let Ok(mut cache) = HTTP_SUMMARY_CACHE.lock() else {
        return;
    };
    if cache.len() >= HTTP_SUMMARY_CACHE_CAPACITY && !cache.contains_key(&cache_key) {
        cache.clear();
    }
    cache.insert(
        cache_key,
        HttpSummaryCacheEntry {
            value,
            coord_count,
            inserted_at: Instant::now(),
            invalidation_epoch,
            state_stamp,
            migration_stamp,
        },
    );
}

#[cfg(test)]
fn expire_http_summary_cache_for_test(root: &str) {
    let key = canonical_root_string(root);
    let ttl = HTTP_SUMMARY_CACHE_TTL + std::time::Duration::from_secs(1);
    let mut remove = Vec::new();
    if let Ok(mut cache) = HTTP_SUMMARY_CACHE.lock() {
        for (entry_key, entry) in cache.iter_mut() {
            if entry_key.canonical_root == key {
                match Instant::now().checked_sub(ttl) {
                    Some(expired_at) => entry.inserted_at = expired_at,
                    None => remove.push(entry_key.clone()),
                }
            }
        }
        for entry_key in remove {
            cache.remove(&entry_key);
        }
    }
}

/// HTTP-only summary: fail-closed preconditions, short TTL cache, and a
/// background singleflight refresh. Cold callers wait for completion; warm
/// callers with a confirmed summary wait at most `HTTP_SUMMARY_STALE_WAIT`
/// and then return the last confirmed summary while the worker finishes.
pub(crate) fn summary_for_http_cached(root: &str, f: &Filter, now: DateTime<Utc>) -> Result<Value> {
    validate_filter(f)?;
    let owner = registered_http_summary_owner(root)?;
    if let Some(owner) = &owner {
        owner.check_startup_write()?;
    }
    let state_stamp = FileStamp::read(&path(root)).context("badrow_state_unavailable")?;
    let migration_stamp = FileStamp::read(&marker(root))?;
    let cache_key = SummaryCacheKey::new(root, f);
    let epoch = http_summary_epoch(&cache_key.canonical_root);
    if let Some(value) =
        http_summary_cache_lookup_stamped(&cache_key, epoch, state_stamp.clone(), migration_stamp.clone())?
    {
        return Ok(value);
    }
    let (flight, leader) = {
        let mut inflight = INFLIGHT_HTTP_SUMMARY
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        match inflight.get(&cache_key) {
            Some(existing) => (existing.clone(), false),
            None => {
                let flight = Arc::new(HttpSummaryFlight::default());
                inflight.insert(cache_key.clone(), flight.clone());
                (flight, true)
            }
        }
    };
    if !leader {
        #[cfg(test)]
        flight.waiters.fetch_add(1, Ordering::SeqCst);
    }
    if leader {
        start_http_summary_flight(root.to_owned(), f.clone(), now, cache_key.clone(), flight.clone());
    }
    let has_confirmed = LAST_CONFIRMED_SUMMARY
        .lock()
        .ok()
        .is_some_and(|cache| cache.contains_key(&cache_key));
    let state_exists = matches!(state_stamp, FileStamp::Present { .. });
    let bounded = has_confirmed && state_exists;
    let mut outcome = flight
        .outcome
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    if bounded {
        let deadline = Instant::now() + http_summary_stale_wait(&cache_key.canonical_root);
        while outcome.is_none() {
            let Some(remaining) = deadline.checked_duration_since(Instant::now()) else {
                break;
            };
            if remaining.is_zero() {
                break;
            }
            let (guard, wait) = flight
                .done
                .wait_timeout(outcome, remaining)
                .unwrap_or_else(|e| e.into_inner());
            outcome = guard;
            if wait.timed_out() {
                break;
            }
        }
    } else {
        while outcome.is_none() {
            outcome = flight
                .done
                .wait(outcome)
                .unwrap_or_else(|e| e.into_inner());
        }
    }
    if let Some(result) = outcome.clone() {
        return result
            .map(|finished| finished.value)
            .map_err(|shared| anyhow::Error::new(SharedSummaryError(shared)));
    }
    drop(outcome);
    // Bounded wait expired: serve the exact last confirmed summary checked_at
    // and last_full_verified_at while the background worker finishes.
    if let Some(confirmed) = LAST_CONFIRMED_SUMMARY
        .lock()
        .ok()
        .and_then(|cache| cache.get(&cache_key).cloned())
    {
        return Ok(confirmed);
    }
    // A concurrent non-transient failure evicted the confirmed value before
    // the worker published its outcome; wait for that outcome to fail closed.
    let mut outcome = flight
        .outcome
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    while outcome.is_none() {
        outcome = flight
            .done
            .wait(outcome)
            .unwrap_or_else(|e| e.into_inner());
    }
    outcome
        .clone()
        .expect("flight outcome set")
        .map(|finished| finished.value)
        .map_err(|shared| anyhow::Error::new(SharedSummaryError(shared)))
}

fn summary_run(root: &str, f: &Filter, now: DateTime<Utc>, full: bool) -> Result<SummaryFinished> {
    validate_filter(f)?;
    let verified_at = stamp_now_unix_secs(root);
    let snapshot = load_cached_incremental(root, verified_at, now, full)?;
    let doc = snapshot.0.clone();
    let cache_key = SummaryCacheKey::new(root, f);
    let flight_key = (cache_key.clone(), doc.revision, doc.approval_revision, full);
    let outcome = singleflight_summary(flight_key, || {
        compute_summary_incremental(root, &doc, f, now, verified_at, &snapshot, full)
    });
    finish_summary(cache_key, outcome)
}

fn finish_summary(cache_key: SummaryCacheKey, outcome: SummaryFlightOutcome) -> Result<SummaryFinished> {
    match outcome {
        Ok((value, coord_count)) => {
            if let Ok(mut cache) = LAST_CONFIRMED_SUMMARY.lock() {
                if cache.len() >= LAST_CONFIRMED_SUMMARY_CAPACITY && !cache.contains_key(&cache_key)
                {
                    cache.clear();
                }
                cache.insert(cache_key, value.clone());
            }
            Ok(SummaryFinished {
                value,
                coord_count,
                from_transient_fallback: false,
            })
        }
        Err(shared) => {
            let error = anyhow::Error::new(SharedSummaryError(shared.clone()));
            if is_transient_canonical_contention(&shared) {
                if let Ok(cache) = LAST_CONFIRMED_SUMMARY.lock() {
                    if let Some(confirmed) = cache.get(&cache_key) {
                        tracing::warn!(
                            error = %shared,
                            "provider-bad-rows summary transient contention; returning last confirmed summary"
                        );
                        return Ok(SummaryFinished {
                            value: confirmed.clone(),
                            coord_count: 0,
                            from_transient_fallback: true,
                        });
                    }
                }
            }
            Err(error)
        }
    }
}

// ---------------------------------------------------------------------------
// HTTP list / status fast path.
//
// The strict readers (`load`, `load_cached`, `load_cached_witnessed`, `list`)
// remain unchanged and fail closed on any stamp mismatch. HTTP reads add a
// stale-while-revalidate snapshot flight plus last-confirmed snapshot/list
// fallbacks so a 141 MiB state.json rewrite never stalls status/detail reads.
// ---------------------------------------------------------------------------
pub(crate) const HTTP_LIST_STALE_WAIT: std::time::Duration =
    std::time::Duration::from_millis(500);
#[cfg(test)]
static HTTP_LIST_STALE_WAIT_MS: LazyLock<Mutex<HashMap<String, u64>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));
#[cfg(test)]
static HTTP_LIST_WORKER_DELAY_MS: LazyLock<Mutex<HashMap<String, u64>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

fn http_list_stale_wait(canonical_root: &str) -> std::time::Duration {
    #[cfg(test)]
    {
        if let Some(ms) = HTTP_LIST_STALE_WAIT_MS
            .lock()
            .ok()
            .and_then(|map| map.get(canonical_root).copied())
        {
            return std::time::Duration::from_millis(ms);
        }
    }
    let _ = canonical_root;
    HTTP_LIST_STALE_WAIT
}

#[cfg(test)]
pub(crate) fn set_http_list_stale_wait_for_test(root: &str, ms: u64) {
    let key = canonical_root_string(root);
    if ms == 500 {
        HTTP_LIST_STALE_WAIT_MS.lock().unwrap().remove(&key);
    } else {
        HTTP_LIST_STALE_WAIT_MS
            .lock()
            .unwrap()
            .insert(key, ms);
    }
}

#[cfg(test)]
pub(crate) fn set_http_list_worker_delay_for_test(root: &str, ms: u64) {
    let key = canonical_root_string(root);
    if ms == 0 {
        HTTP_LIST_WORKER_DELAY_MS.lock().unwrap().remove(&key);
    } else {
        HTTP_LIST_WORKER_DELAY_MS
            .lock()
            .unwrap()
            .insert(key, ms);
    }
}

#[derive(Debug)]
struct SharedSnapshotError(Arc<anyhow::Error>);
impl SharedSnapshotError {
    fn is_transient(&self) -> bool {
        is_transient_canonical_contention(&self.0)
    }
}
impl std::fmt::Display for SharedSnapshotError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}
impl std::error::Error for SharedSnapshotError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        self.0.chain().nth(1)
    }
}

type SnapshotFlightOutcome = std::result::Result<Arc<Snapshot>, Arc<anyhow::Error>>;
struct HttpSnapshotFlight {
    outcome: Mutex<Option<SnapshotFlightOutcome>>,
    done: Condvar,
    #[cfg(test)]
    waiters: std::sync::atomic::AtomicUsize,
}
impl Default for HttpSnapshotFlight {
    fn default() -> Self {
        Self {
            outcome: Mutex::new(None),
            done: Condvar::new(),
            #[cfg(test)]
            waiters: std::sync::atomic::AtomicUsize::new(0),
        }
    }
}
static INFLIGHT_HTTP_SNAPSHOT: LazyLock<Mutex<HashMap<String, Arc<HttpSnapshotFlight>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));
#[cfg(test)]
static HTTP_SNAPSHOT_LEADER_HOLD: LazyLock<Mutex<HashMap<String, usize>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

struct HttpSnapshotFlightGuard {
    key: String,
    flight: Arc<HttpSnapshotFlight>,
}
impl Drop for HttpSnapshotFlightGuard {
    fn drop(&mut self) {
        {
            let mut outcome = self
                .flight
                .outcome
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            if outcome.is_none() {
                *outcome = Some(Err(Arc::new(anyhow!("snapshot_refresh_aborted"))));
            }
        }
        let mut inflight = INFLIGHT_HTTP_SNAPSHOT
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if inflight
            .get(&self.key)
            .is_some_and(|flight| Arc::ptr_eq(flight, &self.flight))
        {
            inflight.remove(&self.key);
        }
        drop(inflight);
        self.flight.done.notify_all();
    }
}

fn start_http_snapshot_flight(
    root: String,
    canonical_root: String,
    flight: Arc<HttpSnapshotFlight>,
) {
    let thread_key = canonical_root.clone();
    let thread_flight = flight.clone();
    let spawned = std::thread::Builder::new()
        .name("badrow-snapshot-refresh".into())
        .spawn(move || {
            let guard = HttpSnapshotFlightGuard {
                key: thread_key.clone(),
                flight: thread_flight.clone(),
            };
            #[cfg(test)]
            {
                let want = HTTP_SNAPSHOT_LEADER_HOLD
                    .lock()
                    .unwrap()
                    .get(&thread_key)
                    .copied();
                if let Some(want) = want {
                    let deadline = Instant::now() + std::time::Duration::from_secs(10);
                    while thread_flight.waiters.load(Ordering::SeqCst) < want
                        && Instant::now() < deadline
                    {
                        std::thread::sleep(std::time::Duration::from_millis(1));
                    }
                }
                if let Some(delay_ms) = HTTP_LIST_WORKER_DELAY_MS
                    .lock()
                    .unwrap()
                    .get(&thread_key)
                    .copied()
                {
                    std::thread::sleep(std::time::Duration::from_millis(delay_ms));
                }
            }
            let result = load_cached_witnessed(&root).map_err(|error| {
                if !is_transient_canonical_contention(&error) {
                    evict_root_summary_caches(&thread_key);
                }
                Arc::new(error)
            });
            *thread_flight
                .outcome
                .lock()
                .unwrap_or_else(|e| e.into_inner()) = Some(result);
            drop(guard);
        });
    if let Err(error) = spawned {
        let mut inflight = INFLIGHT_HTTP_SNAPSHOT
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if inflight
            .get(&canonical_root)
            .is_some_and(|existing| Arc::ptr_eq(existing, &flight))
        {
            inflight.remove(&canonical_root);
        }
        drop(inflight);
        *flight.outcome.lock().unwrap_or_else(|e| e.into_inner()) = Some(Err(Arc::new(anyhow!(
            "snapshot_worker_spawn_failed: {error}"
        ))));
        flight.done.notify_all();
    }
}

/// Fail-closed HTTP snapshot reader. Returns a zero-copy `Arc<Snapshot>` from:
/// 1) a trusted unchanged witness (0 disk IO), 2) a single-flight background
/// revalidation if it completes within `HTTP_LIST_STALE_WAIT` for warm callers,
/// or 3) the last confirmed snapshot while a slow revalidation is still busy.
/// Cold callers wait for the refresh and fail closed on any error.
fn load_snapshot_for_http_read(root: &str) -> Result<Arc<Snapshot>> {
    let canonical_root = canonical_root_string(root);
    let state = FileStamp::read(&path(root)).context("badrow_state_unavailable")?;
    ensure!(
        matches!(state, FileStamp::Present { .. }),
        "badrow_state_unavailable"
    );
    let migration = FileStamp::read(&marker(root))?;
    let now = Utc::now();
    let witness_hit = {
        let witness = SNAPSHOT_WITNESS
            .lock()
            .map_err(|_| anyhow!("badrow_lock_unavailable"))?;
        witness.get(&canonical_root).and_then(|w| {
            (w.trusted
                && w.state == state
                && w.migration == migration
                && !full_verify_expired(w.full_verified_at_unix_secs, now))
                .then(|| Arc::clone(&w.doc))
        })
    };
    if let Some(doc) = witness_hit {
        store_last_confirmed_snapshot(&canonical_root, &doc);
        return Ok(doc);
    }
    let has_confirmed = LAST_CONFIRMED_SNAPSHOT
        .lock()
        .ok()
        .is_some_and(|cache| cache.contains_key(&canonical_root));
    let (flight, leader) = {
        let mut inflight = INFLIGHT_HTTP_SNAPSHOT
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        match inflight.get(&canonical_root) {
            Some(existing) => (Arc::clone(existing), false),
            None => {
                let flight = Arc::new(HttpSnapshotFlight::default());
                inflight.insert(canonical_root.clone(), Arc::clone(&flight));
                (flight, true)
            }
        }
    };
    if !leader {
        #[cfg(test)]
        flight.waiters.fetch_add(1, Ordering::SeqCst);
    }
    if leader {
        start_http_snapshot_flight(root.to_owned(), canonical_root.clone(), Arc::clone(&flight));
    }
    let bounded = has_confirmed;
    let mut outcome = flight
        .outcome
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    if bounded {
        let deadline = Instant::now() + http_list_stale_wait(&canonical_root);
        while outcome.is_none() {
            let Some(remaining) = deadline.checked_duration_since(Instant::now()) else {
                break;
            };
            if remaining.is_zero() {
                break;
            }
            let (guard, wait) = flight
                .done
                .wait_timeout(outcome, remaining)
                .unwrap_or_else(|e| e.into_inner());
            outcome = guard;
            if wait.timed_out() {
                break;
            }
        }
    } else {
        while outcome.is_none() {
            outcome = flight
                .done
                .wait(outcome)
                .unwrap_or_else(|e| e.into_inner());
        }
    }
    if let Some(result) = outcome.clone() {
        return result.map_err(|shared| anyhow::Error::new(SharedSnapshotError(shared)));
    }
    drop(outcome);
    if let Some(confirmed) = LAST_CONFIRMED_SNAPSHOT
        .lock()
        .ok()
        .and_then(|cache| cache.get(&canonical_root).cloned())
    {
        return Ok(confirmed);
    }
    // A concurrent non-transient failure evicted the confirmed snapshot before
    // the worker published its outcome; wait for that outcome to fail closed.
    let mut outcome = flight
        .outcome
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    while outcome.is_none() {
        outcome = flight
            .done
            .wait(outcome)
            .unwrap_or_else(|e| e.into_inner());
    }
    outcome
        .clone()
        .expect("snapshot flight outcome set")
        .map_err(|shared| anyhow::Error::new(SharedSnapshotError(shared)))
}

fn http_list_cache_lookup(
    cache_key: &ListCacheKey,
    epoch: u64,
    state_stamp: &FileStamp,
    migration_stamp: &FileStamp,
) -> Option<Value> {
    let mut cache = HTTP_LIST_CACHE.lock().ok()?;
    match cache.get(cache_key) {
        Some(entry)
            if entry.inserted_at.elapsed() < HTTP_SUMMARY_CACHE_TTL
                && entry.invalidation_epoch == epoch
                && &entry.state_stamp == state_stamp
                && &entry.migration_stamp == migration_stamp =>
        {
            Some(entry.value.clone())
        }
        Some(_) => {
            cache.remove(cache_key);
            None
        }
        None => None,
    }
}

fn store_http_list_cache(
    cache_key: ListCacheKey,
    value: Value,
    epoch: u64,
    state_stamp: FileStamp,
    migration_stamp: FileStamp,
) {
    let Ok(mut cache) = HTTP_LIST_CACHE.lock() else {
        return;
    };
    if cache.len() >= HTTP_LIST_CACHE_CAPACITY && !cache.contains_key(&cache_key) {
        cache.clear();
    }
    cache.insert(
        cache_key,
        HttpListCacheEntry {
            value,
            inserted_at: Instant::now(),
            invalidation_epoch: epoch,
            state_stamp,
            migration_stamp,
        },
    );
}

fn store_last_confirmed_list(cache_key: ListCacheKey, value: Value) {
    if let Ok(mut cache) = LAST_CONFIRMED_LIST.lock() {
        if cache.len() >= LAST_CONFIRMED_LIST_CAPACITY && !cache.contains_key(&cache_key) {
            cache.clear();
        }
        cache.insert(cache_key, value);
    }
}

struct HttpListWitness {
    root: String,
    canonical_root: String,
    now: DateTime<Utc>,
    owner: Option<Arc<crate::series_ledger_store::StoreHandle>>,
    view: Option<crate::series_ledger_store::ReadView>,
}

impl HttpListWitness {
    fn new(root: &str, canonical_root: &str, now: DateTime<Utc>) -> Result<Self> {
        use crate::series_ledger_store::{ErrorKind as StoreErrorKind, StoreHandle};
        let owner = match StoreHandle::for_registered_root(Path::new(root)) {
            Ok(owner) => Some(owner),
            Err(e)
                if e.kind == StoreErrorKind::OwnerMismatch
                    && e.detail == "root is not registered" =>
            {
                None
            }
            Err(e) if e.is_not_found() => None,
            Err(e) => return Err(e.into()),
        };
        let mut view = None;
        if let Some(owner) = &owner {
            owner.check_startup_write()?;
            view = Some(match crate::candle_wal::open_read_view_with_retry(owner) {
                Ok(v) => v,
                Err(e) if is_transient_wal_contention(&e) => {
                    return Err(e.context(CanonicalTransientContention(
                        "canonical_transient_contention".into(),
                    )))
                }
                Err(e) => return Err(e),
            });
        }
        Ok(Self {
            root: root.to_owned(),
            canonical_root: canonical_root.to_owned(),
            now,
            owner,
            view,
        })
    }

    fn present(&self, o: &Observation, lookup: &mut CanonicalLookup) -> Result<Option<bool>> {
        use crate::series_ledger_store::StoreSelection;
        let Some(wanted) = bucket(o)? else {
            return Ok(None);
        };
        let path = canonical_path(&self.root, o)?;
        let c = crate::candle_wal::coordinate(&self.root, &path)?;
        let key: SummaryCoordKey = (
            self.canonical_root.clone(),
            c.clone(),
            o.period.clone(),
        );
        let cached = VERIFIED_SUMMARY_COORDS
            .lock()
            .map_err(|_| anyhow!("badrow_lock_unavailable"))?
            .get(&key)
            .cloned();
        if let Some(e) = cached {
            let wal = crate::candle_wal::wal_path(&self.root, &c);
            let csv = FileStamp::read(&path)?;
            let wal_stamp = FileStamp::read(&wal)?;
            let (commit_active, commit_seq) = self
                .owner
                .as_ref()
                .map_or((0, 0), |o| o.active_commit_state(&c));
            let (epoch, page_sha) = match self
                .view
                .as_ref()
                .filter(|v| v.selection() == StoreSelection::New)
            {
                Some(v) => ledger_epoch_and_page(v, &c),
                None => (String::new(), None),
            };
            let witness_ok = e.trusted
                && !summary_coord_full_verify_expired(
                    &key,
                    e.full_verified_at_unix_secs,
                    self.now,
                )
                && commit_active == 0
                && commit_seq == e.commit_seq
                && e.ledger_epoch == epoch
                && e.csv_stamp == csv
                && e.wal_stamp == wal_stamp;
            if witness_ok && page_sha == e.bucket_page_sha256 {
                let payload_same = match &e.payload_ref {
                    Some(pr) => {
                        FileStamp::read(&payload_path(&self.root, pr))? == e.payload_stamp
                    }
                    None => true,
                };
                if payload_same && e.checked_buckets.contains(&wanted) {
                    return Ok(Some(e.present_buckets.contains(&wanted)));
                }
            }
        }
        lookup.present(&self.root, o)
    }
}

fn is_transient_list_error(error: &anyhow::Error) -> bool {
    is_transient_canonical_contention(error)
        || error.chain().any(|cause| {
            cause
                .downcast_ref::<SharedSnapshotError>()
                .is_some_and(SharedSnapshotError::is_transient)
        })
}

/// HTTP-only list: fail-closed preconditions, short-TTL cache, single-pass
/// pagination (never collects all 32k matches), witness-backed canonical_present,
/// and last-confirmed list fallback on transient canonical contention.
pub(crate) fn list_for_http_cached(root: &str, f: &Filter, now: DateTime<Utc>) -> Result<Value> {
    validate_filter(f)?;
    let owner = registered_http_summary_owner(root)?;
    if let Some(owner) = &owner {
        owner.check_startup_write()?;
    }
    let state_stamp = FileStamp::read(&path(root)).context("badrow_state_unavailable")?;
    ensure!(
        matches!(state_stamp, FileStamp::Present { .. }),
        "badrow_state_unavailable"
    );
    let migration_stamp = FileStamp::read(&marker(root))?;
    let size = f.page_size.unwrap_or(50);
    let page = f.page.unwrap_or(1);
    let canonical_root = canonical_root_string(root);
    let cache_key: ListCacheKey = (SummaryCacheKey::new(root, f), page, size);
    let epoch = http_summary_epoch(&canonical_root);
    if let Some(value) =
        http_list_cache_lookup(&cache_key, epoch, &state_stamp, &migration_stamp)
    {
        return Ok(value);
    }
    let result = (|| -> Result<Value> {
        let doc = load_snapshot_for_http_read(root)?;
        let witness = HttpListWitness::new(root, &canonical_root, now)?;
        let offset = (page - 1).saturating_mul(size);
        let mut total = 0usize;
        let mut page_items: Vec<&Item> = Vec::with_capacity(size);
        for item in doc.items.values() {
            if !matches(item, f) {
                continue;
            }
            if total >= offset && page_items.len() < size {
                page_items.push(item);
            }
            total += 1;
        }
        let mut lookup = CanonicalLookup::default();
        let mut view = Vec::with_capacity(page_items.len());
        for item in page_items {
            let present = witness.present(&item.observation, &mut lookup)?;
            view.push(public_item_value(item, present)?);
        }
        Ok(json!({
            "schema_version": 2,
            "revision": doc.revision,
            "approval_revision": doc.approval_revision,
            "total": total,
            "page": page,
            "page_size": size,
            "items": view
        }))
    })();
    match result {
        Ok(value) => {
            if http_summary_epoch(&canonical_root) == epoch {
                store_last_confirmed_list(cache_key.clone(), value.clone());
                store_http_list_cache(
                    cache_key,
                    value.clone(),
                    epoch,
                    state_stamp,
                    migration_stamp,
                );
            }
            Ok(value)
        }
        Err(error) => {
            if is_transient_list_error(&error) {
                if let Some(confirmed) = LAST_CONFIRMED_LIST
                    .lock()
                    .ok()
                    .and_then(|cache| cache.get(&cache_key).cloned())
                {
                    tracing::warn!(
                        error = %error,
                        "provider-bad-rows list transient contention; returning last confirmed list"
                    );
                    return Ok(confirmed);
                }
            }
            evict_root_summary_caches(&canonical_root);
            Err(error)
        }
    }
}

/// Fills the canonical/receipt caches once so the first operator request is warm.
/// Failures only warn; a corrupt coordinate is never stored as a confirmed summary.
pub(crate) fn warmup_summaries(root: &str, now: DateTime<Utc>) -> usize {
    let mut ok = 0;
    for market in [Some("kr"), Some("us"), None] {
        if crate::candle_store::collection_gate::is_shutting_down(root) {
            break;
        }
        let filter = Filter { market: market.map(str::to_owned), ..Default::default() };
        match summary(root, &filter, now) {
            Ok(_) => ok += 1,
            Err(error) => tracing::warn!(
                market = market.unwrap_or("all"),
                error = %format!("{error:#}"),
                "provider-bad-rows startup warmup failed"
            ),
        }
    }
    ok
}

/// Non-blocking: readiness never waits for this.
pub(crate) fn spawn_startup_warmup(root: String) {
    tokio::task::spawn_blocking(move || {
        warmup_summaries(&root, Utc::now());
    });
}

/// Distinct `(path, period)` coordinates of the filtered items with a known
/// bucket, ordered by metadata bucket then path so one scan walks the 256
/// metadata pages sequentially instead of jumping by random item id.
struct CoordWork {
    path: PathBuf,
    period: String,
    bucket_hex: String,
    wanted: BTreeSet<String>,
}

fn metadata_bucket_hex(root: &str, path: &Path) -> String {
    crate::candle_wal::coordinate(root, path)
        .map(|c| crate::series_ledger_store::format::sha(c.as_bytes())[..2].to_owned())
        .unwrap_or_else(|_| "00".to_owned())
}

fn collect_coords(root: &str, doc: &Snapshot, f: &Filter) -> Result<Vec<CoordWork>> {
    let mut map: HashMap<(PathBuf, String), CoordWork> = HashMap::new();
    for i in doc.items.values().filter(|i| matches(i, f)) {
        let Some(wanted) = bucket(&i.observation)? else {
            continue;
        };
        let path = canonical_path(root, &i.observation)?;
        let key = (path.clone(), i.observation.period.clone());
        map.entry(key)
            .or_insert_with(|| CoordWork {
                bucket_hex: metadata_bucket_hex(root, &path),
                path,
                period: i.observation.period.clone(),
                wanted: BTreeSet::new(),
            })
            .wanted
            .insert(wanted);
    }
    let mut work: Vec<_> = map.into_values().collect();
    work.sort_by(|a, b| (&a.bucket_hex, &a.path).cmp(&(&b.bucket_hex, &b.path)));
    Ok(work)
}

fn aggregate_summary(
    doc: &Snapshot,
    f: &Filter,
    now: DateTime<Utc>,
    last_full_verified_at: &str,
    mut present_of: impl FnMut(&Observation) -> Result<Option<bool>>,
    root: &str,
) -> Result<Value> {
    let (mut unhandled, mut approved, mut resolved, mut old, mut ug, mut ag, mut unknown) =
        (0, 0, 0, 0, 0, 0, 0);
    let mut unhandled_keys = BTreeSet::new();
    let mut approved_keys = BTreeSet::new();
    for i in doc.items.values().filter(|i| matches(i, f)) {
        let present = present_of(&i.observation)?;
        match i.status {
            Status::DetectedUnhandled => {
                unhandled += 1;
                if now
                    .signed_duration_since(instant(&i.first_detected_at)?)
                    .num_days()
                    >= 7
                {
                    old += 1;
                }
                if present == Some(false) {
                    unhandled_keys.insert(format!(
                        "{}:{}:{}:{}:{}:{:?}",
                        i.observation.market,
                        i.observation.venue,
                        i.observation.session,
                        i.observation.symbol,
                        i.observation.period,
                        bucket(&i.observation)?
                    ));
                }
            }
            Status::ApprovedExcluded => {
                approved += 1;
                if present == Some(false) {
                    approved_keys.insert(format!(
                        "{}:{}:{}:{}:{}:{:?}",
                        i.observation.market,
                        i.observation.venue,
                        i.observation.session,
                        i.observation.symbol,
                        i.observation.period,
                        bucket(&i.observation)?
                    ));
                }
            }
            Status::ResolvedByProvider => resolved += 1,
        }
        if present.is_none() {
            unknown += 1;
        }
    }
    ug += unhandled_keys.len();
    // A gap with any unhandled row is not simultaneously a fully approved gap.
    ag += approved_keys.difference(&unhandled_keys).count();
    let rechecks = recheck_summary(root, doc, f, now)?;
    Ok(
        json!({"schema_version":2,"revision":doc.revision,"approval_revision":doc.approval_revision,"checked_at":time(now),"unhandled_count":unhandled,"approved_excluded_count":approved,"resolved_count":resolved,"old_unhandled_count":old,"unhandled_gap_count":ug,"approved_excluded_gap_count":ag,"unknown_gap_count":unknown,"refetch":rechecks,"last_full_verified_at":last_full_verified_at,"full_verify_interval_seconds":SUMMARY_FULL_VERIFY_INTERVAL_SECS}),
    )
}
fn recheck_summary(root: &str, doc: &Snapshot, f: &Filter, now: DateTime<Utc>) -> Result<RecheckSummary> {
    let mut out = RecheckSummary {
        connected: false,
        worker_active: false,
        worker_status: WorkerStatus::NotConnected,
        last_tick_at: doc
            .recheck_progress
            .as_ref()
            .and_then(|p| p.last_tick_at.clone()),
        worker_started_at: None,
        last_attempt_at: doc
            .recheck_progress
            .as_ref()
            .and_then(|p| p.last_attempt_at.clone()),
        last_completed_at: doc
            .recheck_progress
            .as_ref()
            .and_then(|p| p.last_completed_at.clone()),
        last_failure_at: doc
            .recheck_progress
            .as_ref()
            .and_then(|p| p.last_failure_at.clone()),
        last_failure: doc.recheck_progress.as_ref().and_then(|p| p.last_failure),
        due_count: 0,
        queued_count: 0,
        running_count: 0,
        delayed_count: 0,
        failure_count: 0,
        queue_limit: BATCH_LIMIT,
        concurrency_limit: REFETCH_CONCURRENCY,
        coordinate_cooldown_seconds: REFETCH_COOLDOWN_SECONDS,
    };
    let (mut queued, mut running) = (BTreeSet::new(), BTreeSet::new());
    for item in doc.items.values().filter(|i| matches(i, f)) {
        let due = item.status != Status::ResolvedByProvider
            && item.observation.date.is_some()
            && item.observation.timestamp.is_some()
            && item
                .next_check_at
                .as_deref()
                .map(instant)
                .transpose()?
                .is_some_and(|at| at <= now);
        if due {
            out.due_count += 1;
        }
        for r in item.refetch.iter() {
            for (source, dest) in [
                (&r.last_attempt_at, &mut out.last_attempt_at),
                (&r.completed_at, &mut out.last_completed_at),
            ] {
                if let Some(at) = source {
                    if dest
                        .as_deref()
                        .map(instant)
                        .transpose()?
                        .is_none_or(|old| instant(at).is_ok_and(|new| new > old))
                    {
                        *dest = Some(at.clone());
                    }
                }
            }
            match r.state {
                RefetchState::Queued => {
                    queued.insert(r.request_id.as_str());
                }
                RefetchState::Running => {
                    running.insert(r.request_id.as_str());
                }
                RefetchState::Deferred if due => out.delayed_count += 1,
                RefetchState::Failed => {
                    out.failure_count += 1;
                    if let Some(at) = &r.completed_at {
                        if out
                            .last_failure_at
                            .as_deref()
                            .map(instant)
                            .transpose()?
                            .is_none_or(|old| instant(at).is_ok_and(|new| new > old))
                        {
                            out.last_failure_at = Some(at.clone());
                            out.last_failure = r.result.as_ref().and_then(|result| result.reason);
                        }
                    }
                }
                _ => {}
            }
        }
    }
    if recheck::live(root) {
        out.connected=true;out.worker_active=true;out.worker_started_at=recheck::started_at(root);
        out.worker_status=if crate::candle_ingestion::worker_running() {WorkerStatus::Running}
            else if running.is_empty() {WorkerStatus::Idle}
            else {out.worker_active=false;WorkerStatus::Stopped};
        if out.last_tick_at.as_deref().and_then(|at|instant(at).ok()).is_none_or(|at|now.signed_duration_since(at).num_seconds()>180) {
            out.worker_status=WorkerStatus::Unknown;out.worker_active=false;
        }
    }
    out.queued_count = queued.len();
    out.running_count = running.len();
    Ok(out)
}
pub(crate) fn neighbors(root: &str, item: &Item) -> Result<Value> {
    let ts = item.observation.timestamp.context("date_unknown")?;
    let rows = canonical_rows(root, &item.observation)?;
    let view = |r: &crate::candle_csv::Row| json!({"candle":r.candle,"source":r.source,"price_basis":r.price_basis,"proof_id":r.proof_id});
    let mut before: Vec<_> = rows
        .iter()
        .filter(|r| r.candle.ts < ts)
        .rev()
        .take(3)
        .map(view)
        .collect();
    before.reverse();
    let after: Vec<_> = rows
        .iter()
        .filter(|r| r.candle.ts > ts)
        .take(3)
        .map(view)
        .collect();
    Ok(json!({"id":item.id,"before":before,"after":after}))
}

// ---------------------------------------------------------------------------
// BT #129 incremental summary (HTTP only).
//
// `summary_for_http` may skip the SHA-256 re-read of a coordinate only while
// every witness below is unchanged AND the last full verification is younger
// than `SUMMARY_FULL_VERIFY_INTERVAL_SECS`. Every other reader (backtest,
// benchmark, `candle_csv::read`, `check_readable`, ingestion, recovery, `list`,
// `detail`, `summary`) keeps its full SHA-256 verification.
// ---------------------------------------------------------------------------
pub(crate) const SUMMARY_FULL_VERIFY_INTERVAL_SECS: i64 = 300;
const VERIFIED_SUMMARY_COORDS_CAPACITY: usize = 16_384;
const PARALLEL_VERIFY_THRESHOLD: usize = 128;
static PARALLEL_SUMMARY_SCAN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn stamp_now_unix_secs(_root: &str) -> i64 {
    let real = SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    #[cfg(test)]
    let real = real
        + TEST_STAMP_NOW_OFFSETS
            .lock()
            .ok()
            .and_then(|m| m.get(&canonical_root_string(_root)).copied())
            .unwrap_or(0);
    real
}

fn full_verify_expired(full_verified_at_unix_secs: i64, now: DateTime<Utc>) -> bool {
    let age = now.timestamp() - full_verified_at_unix_secs;
    !(0..SUMMARY_FULL_VERIFY_INTERVAL_SECS).contains(&age)
}

/// Deterministic per-coordinate full-verification interval in 180..=300 s.
/// The 300 s ceiling is preserved (and every coordinate expires at 300 s),
/// while the 6,928-coordinate startup warmup spreads re-verification across
/// 120 s instead of expiring all coordinates on the same tick.
fn summary_coord_verify_interval_secs(key: &SummaryCoordKey) -> i64 {
    let digest = crate::candle_csv::sha(
        format!(
            "provider-bad-rows-verify-period-v1|29|{}|{}",
            key.1, key.2
        )
        .as_bytes(),
    );
    let sample = u64::from_str_radix(&digest[..16], 16).unwrap_or(0);
    180 + (sample % 121) as i64
}

fn summary_coord_full_verify_expired(
    key: &SummaryCoordKey,
    full_verified_at_unix_secs: i64,
    now: DateTime<Utc>,
) -> bool {
    let age = now.timestamp() - full_verified_at_unix_secs;
    if age < 0 || age >= SUMMARY_FULL_VERIFY_INTERVAL_SECS {
        return true;
    }
    if age < 180 {
        return false;
    }
    age >= summary_coord_verify_interval_secs(key)
}

type SummaryCoordKey = (String, String, String);

#[derive(Clone)]
struct SummaryCoordEntry {
    ledger_epoch: String,
    bucket_page_sha256: Option<String>,
    payload_ref: Option<String>,
    eligibility_digest: Option<String>,
    commit_seq: u64,
    csv_stamp: FileStamp,
    wal_stamp: FileStamp,
    payload_stamp: FileStamp,
    /// False when any stamp was racy-clean at verification: never reusable.
    trusted: bool,
    full_verified_at_unix_secs: i64,
    full_verified_at: String,
    checked_buckets: HashSet<String>,
    present_buckets: HashSet<String>,
}

static VERIFIED_SUMMARY_COORDS: LazyLock<Mutex<HashMap<SummaryCoordKey, SummaryCoordEntry>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

fn evict_summary_coord(key: &SummaryCoordKey) {
    if let Ok(mut map) = VERIFIED_SUMMARY_COORDS.lock() {
        map.remove(key);
    }
}

struct SnapshotWitness {
    state: FileStamp,
    migration: FileStamp,
    trusted: bool,
    doc: Arc<Snapshot>,
    full_verified_at_unix_secs: i64,
    full_verified_at: String,
}
static SNAPSHOT_WITNESS: LazyLock<Mutex<HashMap<String, SnapshotWitness>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

fn canonical_root_string(root: &str) -> String {
    std::fs::canonicalize(root)
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|_| root.to_owned())
}

fn evict_snapshot_witness(key: &str) {
    let removed = SNAPSHOT_WITNESS
        .lock()
        .ok()
        .and_then(|mut map| map.remove(key));
    drop(removed);
}

/// `state.json` / `migration.json` are re-read and re-hashed only when their
/// stamps changed, were racy-clean, or the 300 s full verification came due.
/// `force` (full `summary`) never reuses a witness but still records one.
type SnapshotVerified = (Arc<Snapshot>, i64, String);
fn load_snapshot_witnessed(
    root: &str,
    verified_at: i64,
    now: DateTime<Utc>,
    force: bool,
) -> Result<SnapshotVerified> {
    let key = canonical_root_string(root);
    let state = match FileStamp::read(&path(root)) {
        Ok(state) => state,
        Err(error) => {
            evict_snapshot_witness(&key);
            evict_last_confirmed_snapshot(&key);
            return Err(anyhow::Error::new(error).context("badrow_state_unavailable"));
        }
    };
    let migration = match FileStamp::read(&marker(root)) {
        Ok(migration) => migration,
        Err(error) => {
            evict_snapshot_witness(&key);
            evict_last_confirmed_snapshot(&key);
            return Err(error.into());
        }
    };
    let witness_hit = {
        let witness = SNAPSHOT_WITNESS
            .lock()
            .map_err(|_| anyhow!("badrow_lock_unavailable"))?;
        witness.get(&key).and_then(|w| {
            (!force
                && w.trusted
                && w.state == state
                && w.migration == migration
                && !full_verify_expired(w.full_verified_at_unix_secs, now))
                .then(|| {
                    (
                        Arc::clone(&w.doc),
                        w.full_verified_at_unix_secs,
                        w.full_verified_at.clone(),
                    )
                })
        })
    };
    if let Some((doc, verified_at, full_verified_at)) = witness_hit {
        store_last_confirmed_snapshot(&key, &doc);
        return Ok((doc, verified_at, full_verified_at));
    }
    let doc = match load_cached(root) {
        Ok(doc) => doc,
        Err(error) => {
            evict_snapshot_witness(&key);
            if !is_transient_canonical_contention(&error) {
                evict_last_confirmed_snapshot(&key);
            }
            return Err(error);
        }
    };
    let stable = match (FileStamp::read(&path(root)), FileStamp::read(&marker(root))) {
        (Ok(state_now), Ok(migration_now)) => {
            state_now == state && migration_now == migration
        }
        (state_now, migration_now) => {
            if let Err(error) = state_now {
                evict_snapshot_witness(&key);
                evict_last_confirmed_snapshot(&key);
                return Err(anyhow::Error::new(error).context("badrow_state_unavailable"));
            }
            if let Err(error) = migration_now {
                evict_snapshot_witness(&key);
                evict_last_confirmed_snapshot(&key);
                return Err(error.into());
            }
            false
        }
    };
    let full_verified_at = time(now);
    store_last_confirmed_snapshot(&key, &doc);
    if stable {
        let trusted = !state.racy(verified_at) && !migration.racy(verified_at);
        let retired_witness = SNAPSHOT_WITNESS
            .lock()
            .map_err(|_| anyhow!("badrow_lock_unavailable"))?
            .insert(
                key,
                SnapshotWitness {
                    state,
                    migration,
                    trusted,
                    doc: doc.clone(),
                    full_verified_at_unix_secs: now.timestamp(),
                    full_verified_at: full_verified_at.clone(),
                },
            );
        drop(retired_witness);
    }
    Ok((doc, now.timestamp(), full_verified_at))
}

fn load_cached_incremental(
    root: &str,
    verified_at: i64,
    now: DateTime<Utc>,
    force: bool,
) -> Result<SnapshotVerified> {
    #[cfg(test)]
    {
        let key = canonical_root_string(root);
        *INCREMENTAL_LOAD_CALLS
            .lock()
            .unwrap()
            .entry(key)
            .or_insert(0) += 1;
    }
    load_snapshot_witnessed(root, verified_at, now, force)
}

/// Witnessed reader for read-only snapshot callers (`list`, ingestion page
/// snapshots, replay checks). Shares `SNAPSHOT_WITNESS` and the same racy-clean
/// and 300 s full-verification rules as the HTTP incremental summary.
pub(super) fn load_cached_witnessed(root: &str) -> Result<Arc<Snapshot>> {
    let verified_at = stamp_now_unix_secs(root);
    load_snapshot_witnessed(root, verified_at, Utc::now(), false)
        .map(|(doc, _, _)| doc)
}

/// Everything sampled before a coordinate is (re)verified. A change in any of
/// it during verification means the result is returned but never recorded.
struct PreState {
    ledger_epoch: String,
    page_sha: Option<String>,
    payload_ref: Option<String>,
    eligibility_digest: Option<String>,
    payload_path: Option<PathBuf>,
    commit_active: usize,
    commit_seq: u64,
    csv: FileStamp,
    wal: FileStamp,
    payload: FileStamp,
}

struct DirtyJob<'a> {
    key: SummaryCoordKey,
    work: &'a CoordWork,
    wal: PathBuf,
    pre: PreState,
    carry: Option<SummaryCoordEntry>,
}

struct PendingCoord<'a> {
    key: SummaryCoordKey,
    work: &'a CoordWork,
    wal: PathBuf,
    csv: FileStamp,
    wal_stamp: FileStamp,
    commit_active: usize,
    commit_seq: u64,
    epoch: String,
    page_sha: Option<String>,
    cached: Option<SummaryCoordEntry>,
    witness_ok: bool,
}

enum Presence {
    Full(Arc<HashSet<String>>),
    Subset(HashSet<String>),
}

struct VerifyCtx {
    owner: Option<Arc<crate::series_ledger_store::StoreHandle>>,
    verified_at: i64,
    now: DateTime<Utc>,
    now_str: String,
}

fn ledger_epoch_and_page(view: &crate::series_ledger_store::ReadView, c: &str) -> (String, Option<String>) {
    let Some(root) = view.root() else {
        return (String::new(), None);
    };
    let page = usize::from_str_radix(&crate::series_ledger_store::format::sha(c.as_bytes())[..2], 16)
        .ok()
        .and_then(|i| root.pages.get(i))
        .map(|p| p.sha256.clone());
    (root.ledger_epoch.clone(), page)
}

fn payload_path(root: &str, payload_ref: &str) -> PathBuf {
    Path::new(root)
        .join(crate::series_ledger_store::paths::NAMESPACE)
        .join(payload_ref)
}

fn record_verified_coord(
    job: &DirtyJob<'_>,
    ctx: &VerifyCtx,
    buckets: &HashSet<String>,
) -> Result<()> {
    let pre = &job.pre;
    let payload_now = match &pre.payload_path {
        Some(p) => FileStamp::read(p)?,
        None => FileStamp::Missing,
    };
    let (active, seq) = ctx
        .owner
        .as_ref()
        .map_or((0, 0), |o| o.active_commit_state(&job.work_c()));
    if FileStamp::read(&job.work.path)? != pre.csv
        || FileStamp::read(&job.wal)? != pre.wal
        || payload_now != pre.payload
        || pre.commit_active != 0
        || active != 0
        || seq != pre.commit_seq
    {
        return Ok(());
    }
    let mut checked = job.carry.as_ref().map(|c| c.checked_buckets.clone()).unwrap_or_default();
    checked.extend(job.work.wanted.iter().cloned());
    let present = checked.iter().filter(|b| buckets.contains(*b)).cloned().collect();
    let entry = SummaryCoordEntry {
        ledger_epoch: pre.ledger_epoch.clone(),
        bucket_page_sha256: pre.page_sha.clone(),
        payload_ref: pre.payload_ref.clone(),
        eligibility_digest: pre.eligibility_digest.clone(),
        commit_seq: pre.commit_seq,
        trusted: !pre.csv.racy(ctx.verified_at)
            && !pre.wal.racy(ctx.verified_at)
            && !pre.payload.racy(ctx.verified_at),
        csv_stamp: pre.csv.clone(),
        wal_stamp: pre.wal.clone(),
        payload_stamp: pre.payload.clone(),
        full_verified_at_unix_secs: ctx.now.timestamp(),
        full_verified_at: ctx.now_str.clone(),
        checked_buckets: checked,
        present_buckets: present,
    };
    let mut map = VERIFIED_SUMMARY_COORDS
        .lock()
        .map_err(|_| anyhow!("badrow_lock_unavailable"))?;
    if map.len() >= VERIFIED_SUMMARY_COORDS_CAPACITY && !map.contains_key(&job.key) {
        map.clear();
    }
    map.insert(job.key.clone(), entry);
    Ok(())
}

impl DirtyJob<'_> {
    fn work_c(&self) -> String {
        self.key.1.clone()
    }
}

/// Full (pre-existing) verification of one coordinate; recording happens only
/// after it passed. Any failure evicts the coordinate before propagating.
fn verify_dirty_job(
    lookup: &mut CanonicalLookup,
    job: &DirtyJob<'_>,
    ctx: &VerifyCtx,
) -> Result<Arc<HashSet<String>>> {
    let result = lookup
        .canonical_buckets_with_retry(&(job.work.path.clone(), job.work.period.clone()))
        .and_then(|buckets| record_verified_coord(job, ctx, &buckets).map(|()| buckets));
    if result.is_err() {
        evict_summary_coord(&job.key);
    }
    result
}

fn parallel_verify_threads() -> usize {
    (std::thread::available_parallelism().map_or(1, |n| n.get()) / 4).clamp(1, 3)
}

struct ParallelScanGuard;
impl Drop for ParallelScanGuard {
    fn drop(&mut self) {
        PARALLEL_SUMMARY_SCAN.store(false, std::sync::atomic::Ordering::SeqCst);
    }
}

fn compute_summary_incremental(
    root: &str,
    doc: &Snapshot,
    f: &Filter,
    now: DateTime<Utc>,
    verified_at: i64,
    snapshot: &SnapshotVerified,
    full_mode: bool,
) -> Result<(Value, usize)> {
    use crate::series_ledger_store::{ErrorKind as StoreErrorKind, StoreHandle, StoreSelection};
    let work = collect_coords(root, doc, f)?;
    let coord_count = work.len();
    let canonical_root = canonical_root_string(root);
    let now_str = time(now);

    // Gate that runs on every call and never consults the reuse table.
    let owner = match StoreHandle::for_registered_root(Path::new(root)) {
        Ok(owner) => Some(owner),
        Err(e)
            if e.kind == StoreErrorKind::OwnerMismatch && e.detail == "root is not registered" =>
        {
            None
        }
        Err(e) if e.is_not_found() => None,
        Err(e) => return Err(e.into()),
    };
    let mut view = None;
    if let Some(owner) = &owner {
        owner.check_startup_write()?;
        if !work.is_empty() {
            view = Some(match crate::candle_wal::open_read_view_with_retry(owner) {
                Ok(v) => v,
                Err(e) if is_transient_wal_contention(&e) => {
                    return Err(e.context(CanonicalTransientContention(
                        "canonical_transient_contention".into(),
                    )))
                }
                Err(e) => return Err(e),
            });
        }
    }
    let ctx = VerifyCtx { owner: owner.clone(), verified_at, now, now_str };

    let mut presence: HashMap<(PathBuf, String), (Presence, i64, String)> = HashMap::new();
    let mut dirty: Vec<DirtyJob<'_>> = Vec::new();
    let mut pending: Vec<PendingCoord<'_>> = Vec::new();
    for w in &work {
        let c = crate::candle_wal::coordinate(root, &w.path)?;
        let key: SummaryCoordKey = (canonical_root.clone(), c.clone(), w.period.clone());
        let gate = (|| -> Result<()> {
            crate::candle_store::period_reset::check_ready(root, &c)?;
            if let Some(owner) = &owner {
                let seq0 = owner.coordinate_commit_seq(&c);
                let busy0 = owner.is_commit_active(&c) || owner.coordinate_projection_busy(&c);
                if owner.projection_pending(&c) {
                    if busy0
                        || owner.is_commit_active(&c)
                        || owner.coordinate_projection_busy(&c)
                        || owner.coordinate_commit_seq(&c) != seq0
                    {
                        return Err(anyhow::Error::new(CanonicalTransientContention(
                            format!("recovery_pending: {c}"),
                        )));
                    }
                    anyhow::bail!("recovery_pending: {c}");
                }
            }
            Ok(())
        })();
        if let Err(e) = gate {
            evict_summary_coord(&key);
            return Err(e);
        }
        let wal = crate::candle_wal::wal_path(root, &c);
        let csv = FileStamp::read(&w.path)?;
        let wal_stamp = FileStamp::read(&wal)?;
        let (commit_active, commit_seq) =
            owner.as_ref().map_or((0, 0), |o| o.active_commit_state(&c));
        let (epoch, page_sha) = match view.as_ref().filter(|v| v.selection() == StoreSelection::New) {
            Some(v) => ledger_epoch_and_page(v, &c),
            None => (String::new(), None),
        };
        let cached = if full_mode { None } else { VERIFIED_SUMMARY_COORDS
            .lock()
            .map_err(|_| anyhow!("badrow_lock_unavailable"))?
            .get(&key)
            .cloned() };
        let mut witness_ok = false;
        if let Some(e) = &cached {
            witness_ok = e.trusted
                && !summary_coord_full_verify_expired(&key, e.full_verified_at_unix_secs, now)
                && commit_active == 0
                && commit_seq == e.commit_seq
                && e.ledger_epoch == epoch
                && e.csv_stamp == csv
                && e.wal_stamp == wal_stamp;
            // Unchanged page/content witness: finish without any metadata page
            // decode or scan, exactly like the previous warm-hit path.
            if witness_ok && page_sha == e.bucket_page_sha256 {
                let payload_same = match &e.payload_ref {
                    Some(pr) => FileStamp::read(&payload_path(root, pr))? == e.payload_stamp,
                    None => true,
                };
                if payload_same && w.wanted.iter().all(|b| e.checked_buckets.contains(b)) {
                    presence.insert(
                        (w.path.clone(), w.period.clone()),
                        (
                            Presence::Subset(e.present_buckets.clone()),
                            e.full_verified_at_unix_secs,
                            e.full_verified_at.clone(),
                        ),
                    );
                    continue;
                }
            }
        }
        pending.push(PendingCoord {
            key,
            work: w,
            wal,
            csv,
            wal_stamp,
            commit_active,
            commit_seq,
            epoch,
            page_sha,
            cached,
            witness_ok,
        });
    }
    let view_is_new = view
        .as_ref()
        .is_some_and(|v| v.selection() == StoreSelection::New);
    let entries = if view_is_new && !pending.is_empty() {
        let pending_refs: Vec<&str> = pending.iter().map(|p| p.key.1.as_str()).collect();
        let scanned = match view.as_ref() {
            Some(v) => v.metadata_entries_scan(&pending_refs),
            None => Ok(HashMap::new()),
        };
        Some(match scanned {
            Ok(entries) => entries,
            Err(error) => {
                let error: anyhow::Error = error.into();
                if is_transient_wal_contention(&error) {
                    return Err(error.context(CanonicalTransientContention(
                        "canonical_transient_contention".into(),
                    )));
                }
                return Err(error);
            }
        })
    } else {
        None
    };
    for p in pending {
        let (payload_ref, eligibility_digest) = match &entries {
            Some(entries) => match entries.get(&p.key.1) {
                Some(Some(entry)) => {
                    let digest = crate::series_ledger_store::format::sha(
                        &crate::series_ledger_store::format::encode(&entry.eligibility)?,
                    );
                    (Some(entry.payload_ref.clone()), Some(digest))
                }
                _ => (None, None),
            },
            None => (None, None),
        };
        let mut carry = None;
        if let (Some(e), true) = (&p.cached, p.witness_ok) {
            let ledger_same = if p.page_sha == e.bucket_page_sha256 {
                true
            } else if view_is_new {
                payload_ref == e.payload_ref && eligibility_digest == e.eligibility_digest
            } else {
                false
            };
            let payload_same = match &e.payload_ref {
                Some(pr) => FileStamp::read(&payload_path(root, pr))? == e.payload_stamp,
                None => true,
            };
            if ledger_same && payload_same {
                if p.work.wanted.iter().all(|b| e.checked_buckets.contains(b)) {
                    presence.insert(
                        (p.work.path.clone(), p.work.period.clone()),
                        (
                            Presence::Subset(e.present_buckets.clone()),
                            e.full_verified_at_unix_secs,
                            e.full_verified_at.clone(),
                        ),
                    );
                    continue;
                }
                carry = Some(e.clone());
            }
        }
        let payload_path = payload_ref.as_deref().map(|pr| payload_path(root, pr));
        let payload = match &payload_path {
            Some(p) => FileStamp::read(p)?,
            None => FileStamp::Missing,
        };
        let PendingCoord {
            key,
            work,
            wal,
            csv,
            wal_stamp,
            commit_active,
            commit_seq,
            epoch,
            page_sha,
            ..
        } = p;
        dirty.push(DirtyJob {
            key,
            work,
            wal,
            pre: PreState {
                ledger_epoch: epoch,
                page_sha,
                payload_ref,
                eligibility_digest,
                payload_path,
                commit_active,
                commit_seq,
                csv,
                wal: wal_stamp,
                payload,
            },
            carry,
        });
    }
    #[cfg(test)]
    {
        if let Ok(mut m) = SUMMARY_COUNTS.lock() {
            m.insert(canonical_root.clone(), (dirty.len(), presence.len()));
        }
    }

    let full = (ctx.now.timestamp(), ctx.now_str.clone());
    let threads = parallel_verify_threads();
    let parallel = !full_mode
        && dirty.len() >= PARALLEL_VERIFY_THRESHOLD
        && threads > 1
        && PARALLEL_SUMMARY_SCAN
            .compare_exchange(
                false,
                true,
                std::sync::atomic::Ordering::SeqCst,
                std::sync::atomic::Ordering::SeqCst,
            )
            .is_ok();
    let verified: Vec<Arc<HashSet<String>>> = if parallel {
        let _guard = ParallelScanGuard;
        drop(view.take());
        let chunk = dirty.len().div_ceil(threads);
        let results: Vec<Result<Vec<Arc<HashSet<String>>>>> = std::thread::scope(|scope| {
            let handles: Vec<_> = dirty
                .chunks(chunk)
                .map(|jobs| {
                    let ctx = &ctx;
                    scope.spawn(move || -> Result<Vec<Arc<HashSet<String>>>> {
                        let mut lookup = CanonicalLookup::default();
                        jobs.iter().map(|job| verify_dirty_job(&mut lookup, job, ctx)).collect()
                    })
                })
                .collect();
            handles
                .into_iter()
                .map(|h| h.join().unwrap_or_else(|_| Err(anyhow!("summary_worker_panicked"))))
                .collect()
        });
        let mut all = Vec::with_capacity(dirty.len());
        for r in results {
            all.extend(r?);
        }
        all
    } else {
        let mut lookup = CanonicalLookup::default();
        if let (Some(owner), Some(view)) = (owner.clone(), view.take()) {
            lookup.views.insert(
                root.to_owned(),
                crate::candle_wal::RootReadView::Registered { owner, view: Box::new(view) },
            );
        }
        dirty
            .iter()
            .map(|job| verify_dirty_job(&mut lookup, job, &ctx))
            .collect::<Result<_>>()?
    };
    for (job, buckets) in dirty.iter().zip(verified) {
        presence.insert(
            (job.work.path.clone(), job.work.period.clone()),
            (Presence::Full(buckets), full.0, full.1.clone()),
        );
    }

    // The snapshot (state.json / migration.json) is always a candidate.
    let oldest = presence
        .values()
        .map(|(_, secs, s)| (*secs, s))
        .chain(std::iter::once((snapshot.1, &snapshot.2)))
        .min_by_key(|(secs, _)| *secs)
        .map(|(_, s)| s.clone())
        .unwrap_or_default();
    let value = aggregate_summary(
        doc,
        f,
        now,
        &oldest,
        |o| {
            let Some(wanted) = bucket(o)? else {
                return Ok(None);
            };
            let found = presence
                .get(&(canonical_path(root, o)?, o.period.clone()))
                .context("summary_coordinate_unverified")?;
            Ok(Some(match &found.0 {
                Presence::Full(set) => set.contains(&wanted),
                Presence::Subset(set) => set.contains(&wanted),
            }))
        },
        root,
    )?;
    Ok((value, coord_count))
}
