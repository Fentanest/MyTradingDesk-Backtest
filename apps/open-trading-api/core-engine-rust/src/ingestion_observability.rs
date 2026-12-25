//! N7-§9-O reads bounded checkpoint bytes and the E-CTL lock snapshot only.
//! A settled request is not bucket evidence; sparse exception rows cannot be
//! expanded into successful coordinates. Default-filled campaign getters, live
//! CSV/proof/WAL scans, retry transitions and mutable pagination were rejected.
//! Snapshot memory is charged until the final reader drops it; every owner has
//! an independent refresh permit, and a timed-out blocking refresh retains its
//! owner's permit until it actually finishes.
use crate::{
    candle_ingestion::{CandleIngestionService, IngestionRequest, RequestState},
    state::EngineState,
};
use axum::{
    extract::{RawQuery, State},
    http::StatusCode,
    Json,
};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use chrono::{DateTime, Utc};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
#[cfg(test)]
use std::sync::LazyLock;
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    fs::File,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};

#[path = "ingestion_checkpoint.rs"]
pub(crate) mod checkpoint;
const CHECKPOINT_CAP: usize = checkpoint::READ_CAP;
pub(crate) const MANIFEST_CAP: usize = checkpoint::MANIFEST_CAP;
const ROW_CAP: usize = 100_000;
// One US daily manifest may contain a D leg and nine minute legs per symbol.
use checkpoint::US_DAILY_TASK_CAP;
const SUMMARY_CAP: usize = 256 << 10;
const PAGE_CAP: usize = 1 << 20;
// Shared by observation and expected-coordinate snapshots, including readers
// holding an old Arc. Three measured generations (~28 MiB each) plus current
// projections must fit; 256 MiB remains a hard retained-payload limit, not RSS.
const CACHE_CAP: usize = 256 << 20;
// Release cold-read measurements are recorded in QA-B-FIX-A-F1. Parsing stays
// singleflight per reader; timeout does not release a still-running worker.
pub(crate) const PROJECTION_TIMEOUT: Duration = Duration::from_secs(15);
const REFRESH: Duration = Duration::from_secs(5);
/// Same threshold as `projection_stale` (age > 15s) in the served summary.
const STALE: Duration = Duration::from_secs(15);
/// A caller finding an already-stale cache waits this long for the refresh.
pub(crate) const STALE_WAIT: Duration = Duration::from_secs(2);
const RETENTION: Duration = Duration::from_secs(60);
static RETAINED: AtomicUsize = AtomicUsize::new(0);
const OWNERS: [&str; 4] = [
    "ectl",
    "kr_incremental",
    "us_incremental",
    "us_period_incremental",
];
/// Declarative per-owner table: every owner-specific label, cap and validation
/// rule lives here so a market is added or audited in one place.
struct OwnerSpec {
    owner: &'static str,
    authority: &'static str,
    scope: &'static str,
    unit: &'static str,
    zone: Option<&'static str>,
    evidence_level: &'static str,
    /// Frozen-campaign owner backed by a checkpoint file (`campaign`/`coordinate`).
    campaign: Option<&'static str>,
    is_kr: bool,
    expected_market: &'static str,
    /// US only: coordinate venue must be `regular`.
    expects_regular_venue: bool,
    task_cap: usize,
    tracks_minute_backlog: bool,
}
const OWNER_SPECS: &[OwnerSpec] = &[
    OwnerSpec {
        owner: "ectl",
        authority: "ectl_request_ledger",
        scope: "retained_request_history",
        unit: "request",
        zone: None,
        evidence_level: "request_state_reported",
        campaign: None,
        is_kr: false,
        expected_market: "",
        expects_regular_venue: false,
        task_cap: ROW_CAP,
        tracks_minute_backlog: false,
    },
    OwnerSpec {
        owner: "kr_incremental",
        authority: "kr_update_checkpoint",
        scope: "frozen_campaign",
        unit: "planned_task",
        zone: Some("Asia/Seoul"),
        evidence_level: "checkpoint_reported",
        campaign: Some("_update.json"),
        is_kr: true,
        expected_market: "kr",
        expects_regular_venue: false,
        task_cap: ROW_CAP,
        tracks_minute_backlog: false,
    },
    OwnerSpec {
        owner: "us_incremental",
        authority: "us_update_checkpoint",
        scope: "frozen_run_with_retained_isolation",
        unit: "planned_leg",
        zone: Some("America/New_York"),
        evidence_level: "checkpoint_reported",
        campaign: Some("_us_update.json"),
        is_kr: false,
        expected_market: "us",
        expects_regular_venue: true,
        task_cap: US_DAILY_TASK_CAP,
        tracks_minute_backlog: true,
    },
    OwnerSpec {
        owner: "us_period_incremental",
        authority: "us_update_checkpoint",
        scope: "frozen_run_with_retained_isolation",
        unit: "planned_leg",
        zone: Some("America/New_York"),
        evidence_level: "checkpoint_reported",
        campaign: Some("_us_period_update.json"),
        is_kr: false,
        expected_market: "us",
        expects_regular_venue: true,
        task_cap: ROW_CAP,
        tracks_minute_backlog: false,
    },
];
fn owner_spec(owner: &str) -> Option<&'static OwnerSpec> {
    OWNER_SPECS.iter().find(|spec| spec.owner == owner)
}
fn campaign_spec(owner: &str) -> Option<&'static OwnerSpec> {
    owner_spec(owner).filter(|spec| spec.campaign.is_some())
}
const EXECUTIONS: &[&str] = &[
    "queued",
    "ls_inflight",
    "ls_retry_wait",
    "kis_queued",
    "kis_inflight",
    "kis_retry_wait",
    "settled",
];
const COVERAGES: &[&str] = &[
    "provider_gap_unhandled",
    "provider_gap_excluded",
    "complete_ls",
    "complete_kis",
    "no_trade_proved",
    "not_expected",
    "missing_retryable",
    "fallback_unsupported",
    "quarantined",
    "recovery_conflict",
    "missing_terminal",
    "supply_unavailable",
    "target_removed",
];
pub(crate) const ERRORS: &[&str] = &[
    "none",
    "recovery_conflict",
    "basis_mismatch",
    "provider_global",
    "provider_response_invalid",
    "provider_transient",
    "generation_busy",
    "credential_unavailable",
    "nonpositive_price",
    "provider_empty",
    "integrity_rejected",
    "fallback_unsupported",
    "retry_exhausted",
    "supply_unavailable",
    "label_unverified",
    "target_removed",
    "storage_pending",
    "requires_rebase",
    "period_reset_receiving",
    "calendar_projection_unavailable_before_prepare",
];
const ISSUE_KINDS: &[&str] = &[
    "ls_period_unconfirmed",
    "kis_scale_mismatch",
    "basis_other",
    "generation_busy",
    "ls_missing_outblock",
    "target_unproven",
    "integrity_rejected",
    "kis_page_cap",
    "provider_transient",
    "supply_unavailable",
    "fallback_unsupported",
    "retry_exhausted",
    "provider_empty",
    "nonpositive_price",
    "provider_response_invalid",
    "recovery_conflict",
    "other",
];

// Only classify known persisted messages. Private diagnostics never enter the DTO.
fn issue_kind_of(class: &str, message: &str) -> &'static str {
    match class {
        "basis_mismatch" => crate::basis_change::basis_issue_kind(message),
        "generation_busy" => "generation_busy",
        "integrity_rejected" => "integrity_rejected",
        "provider_empty"
            if (message.contains("ls_no_data_without_proof")
                && message.contains("(target_date_missing)"))
                || message.contains("KIS primary target absent before merge")
                || message.contains("target_date_missing") =>
        {
            "target_unproven"
        }
        _ if message.contains("KIS page cap_reached: range incomplete") => "kis_page_cap",
        "provider_empty" => "provider_empty",
        "nonpositive_price" => "nonpositive_price",
        "recovery_conflict" => "recovery_conflict",
        "provider_transient" => "provider_transient",
        "supply_unavailable" => "supply_unavailable",
        "fallback_unsupported" => "fallback_unsupported",
        "retry_exhausted" => "retry_exhausted",
        "provider_response_invalid" => {
            let words: Vec<_> = message.split_whitespace().collect();
            if words.windows(6).any(|w| {
                w[0] == "ls"
                    && ["g3203", "g3204", "t8451", "t8452"].contains(&w[1])
                    && w[2..5] == ["response", "missing", "expected"]
                    && (w[5] == format!("{}OutBlock", w[1]) || w[5] == format!("{}OutBlock1", w[1]))
            }) {
                "ls_missing_outblock"
            } else {
                "provider_response_invalid"
            }
        }
        _ => "other",
    }
}

fn stopped_reason(raw: Option<&str>) -> Value {
    let Some(reason) = raw.filter(|s| !s.is_empty()) else {
        return Value::Null;
    };
    let code = reason.split_once(':').map_or(reason, |(code, _)| code);
    json!(match code {
        "collectors_paused"
        | "window_exceeded"
        | "collection_wait_window_exceeded"
        | "provider_breaker"
        | "manual_retry_budget_exhausted"
        | "scope_blocked"
        | "boundary_wait_calendar"
        | "boundary_not_due"
        | "no_collection_targets"
        | "scheduled_confirmed_closed_day"
        | "settled_coverage_complete"
        | "settled_with_gaps"
        | "runaway_guard"
        | "journal_unavailable"
        | "bad_target_date"
        | "target_already_complete"
        | "no_ls_credentials"
        | "collection_targets_unavailable"
        | "superseded"
        | "replacement_pending"
        | "campaign_manifest_unavailable"
        | "listing_validity_unavailable"
        | "daily_family_pending"
        | "period_lane_pending"
        | "daily_family_busy_exhausted"
        | "update_failed" => code,
        "scope_blocked(universe_unavailable)" => "scope_blocked",
        _ => "unknown",
    })
}

fn optional_time(value: Option<&Value>) -> Result<Value> {
    match value {
        None | Some(Value::Null) => Ok(Value::Null),
        Some(Value::String(s)) if s.is_empty() => Ok(Value::Null),
        Some(value) => utc(value),
    }
}
#[cfg(test)]
static READS: std::sync::LazyLock<Mutex<BTreeMap<std::path::PathBuf, usize>>> =
    std::sync::LazyLock::new(|| Mutex::new(BTreeMap::new()));

#[derive(Clone, Copy, Debug)]
pub(crate) struct Failure(pub &'static str, pub &'static str);
type Result<T> = std::result::Result<T, Failure>;
impl Failure {
    fn response(self) -> (StatusCode, Json<Value>) {
        let status = match self.1 {
            "invalid_query" => StatusCode::BAD_REQUEST,
            "snapshot_expired" => StatusCode::GONE,
            _ => StatusCode::SERVICE_UNAVAILABLE,
        };
        (
            status,
            Json(json!({"error":{"code":self.1,"availability":self.0}})),
        )
    }
}
fn invalid() -> Failure {
    Failure("invalid", "inconsistent_checkpoint")
}
fn hash(bytes: &[u8]) -> String {
    crate::util::sha256_hex(bytes)
}
fn sensitive_json(encoded: &str) -> bool {
    let lower = encoded.to_ascii_lowercase();
    lower.contains("://")
        || lower.contains("bearer ")
        || lower.contains("appsecret")
        || lower.contains("authorization=")
        || lower.contains("\"/")
}
fn now() -> String {
    Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}
fn utc(v: &Value) -> Result<Value> {
    if v.is_null() {
        return Ok(Value::Null);
    }
    let s = v.as_str().ok_or_else(invalid)?;
    DateTime::parse_from_rfc3339(s)
        .map(|d| {
            json!(d
                .with_timezone(&Utc)
                .to_rfc3339_opts(chrono::SecondsFormat::Millis, true))
        })
        .map_err(|_| invalid())
}
fn string<'a>(v: &'a Value, key: &str) -> Result<&'a str> {
    v.get(key).and_then(Value::as_str).ok_or_else(invalid)
}
fn count(v: &Value, key: &str) -> Result<u64> {
    v.get(key).and_then(Value::as_u64).ok_or_else(invalid)
}
fn boolean(v: &Value, key: &str) -> Result<bool> {
    v.get(key).and_then(Value::as_bool).ok_or_else(invalid)
}
fn rate(n: u64, d: u64) -> Value {
    if d == 0 {
        Value::Null
    } else {
        json!(n as f64 * 100.0 / d as f64)
    }
}

/// Serializer counts before allocating: a huge field is rejected under the
/// ledger lock, rather than cloned first and checked after releasing the lock.
struct CountWriter(usize, usize);
impl Write for CountWriter {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0 = self.0.saturating_add(bytes.len());
        if self.0 > self.1 {
            return Err(std::io::Error::other("too_large"));
        }
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
pub(crate) fn bounded_requests(requests: &[IngestionRequest]) -> Result<Vec<IngestionRequest>> {
    if requests.len() > ROW_CAP {
        return Err(Failure("too_large", "too_large"));
    }
    serde_json::to_writer(CountWriter(0, MANIFEST_CAP), requests)
        .map_err(|_| Failure("too_large", "too_large"))?;
    Ok(requests.to_vec())
}

/// Runs `build`; if the shared budget refuses it, `release` drops the
/// superseded (cursor-unpinned) snapshot and the build is retried once.
/// `release` returns whether it freed anything.
pub(crate) fn build_with_release<T, E>(
    mut build: impl FnMut() -> std::result::Result<T, E>,
    is_budget_refusal: impl Fn(&E) -> bool,
    release: impl FnOnce() -> bool,
) -> std::result::Result<T, E> {
    match build() {
        Err(error) if is_budget_refusal(&error) && release() => build(),
        other => other,
    }
}

/// Bytes currently charged against the shared snapshot budget.
pub(crate) fn retained_total() -> usize {
    RETAINED.load(Ordering::SeqCst)
}

pub(crate) struct Charge(usize);
impl Charge {
    fn reserve(bytes: usize) -> Result<Self> {
        RETAINED
            .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |n| {
                n.checked_add(bytes).filter(|n| *n <= CACHE_CAP)
            })
            .map(|_| Self(bytes))
            .map_err(|_| Failure("too_large", "snapshot_memory_limit"))
    }
}
pub(crate) fn reserve_shared_snapshot(bytes: usize) -> std::result::Result<Charge, ()> {
    Charge::reserve(bytes).map_err(|_| ())
}
impl Drop for Charge {
    fn drop(&mut self) {
        RETAINED.fetch_sub(self.0, Ordering::SeqCst);
    }
}

/// Row storage shared by the observation and expected-coordinate snapshots.
/// A row keeps only small ids; every distinct field text, field-name set and
/// filter value lives once in the table, so a full-market snapshot no longer
/// holds one ~1.2 KiB pre-serialized body plus per-filter heap strings per row.
/// `RowJson::render` reproduces exactly the compact `Value::to_string()` text.
/// Build rows with `row`/`filters`, call `finish`, then read.
#[derive(Default)]
pub(crate) struct RowInterner {
    text_ids: std::collections::HashMap<String, u32>,
    value_ids: std::collections::HashMap<String, u32>,
    texts: Vec<Box<str>>,
    values: Vec<Box<str>>,
    key_sets: Vec<Vec<String>>,
    names: Vec<&'static str>,
    /// Nested objects (a part id with `OBJ_PART` set indexes here); their
    /// field values are ordinary shared texts.
    objs: Vec<RowJson>,
}

const OBJ_PART: u32 = 1 << 31;

pub(crate) struct RowJson {
    keys: u16,
    parts: Box<[u32]>,
}

fn intern_id(ids: &mut std::collections::HashMap<String, u32>, text: &str) -> u32 {
    if let Some(id) = ids.get(text) {
        return *id;
    }
    let id = ids.len() as u32;
    ids.insert(text.to_owned(), id);
    id
}

fn drain_ids(ids: &mut std::collections::HashMap<String, u32>, out: &mut Vec<Box<str>>) {
    if ids.is_empty() {
        return;
    }
    let mut table = vec![Box::<str>::default(); ids.len()];
    for (text, id) in ids.drain() {
        table[id as usize] = text.into_boxed_str();
    }
    *out = table;
    ids.shrink_to_fit();
}

impl RowInterner {
    pub(crate) fn row(&mut self, body: &Value) -> RowJson {
        let object = body.as_object().expect("row body is an object");
        let keys = match self.key_sets.iter().position(|set| {
            set.len() == object.len() && set.iter().zip(object.keys()).all(|(a, b)| a == b)
        }) {
            Some(found) => found,
            None => {
                self.key_sets.push(object.keys().cloned().collect());
                self.key_sets.len() - 1
            }
        };
        let parts = object
            .values()
            .map(|value| intern_id(&mut self.text_ids, &value.to_string()))
            .collect();
        RowJson { keys: keys as u16, parts }
    }
    pub(crate) fn key_set(&mut self, keys: &[&str]) -> u16 {
        match self.key_sets.iter().position(|set| {
            set.len() == keys.len() && set.iter().zip(keys.iter()).all(|(a, b)| a == b)
        }) {
            Some(found) => found as u16,
            None => {
                self.key_sets
                    .push(keys.iter().map(|key| (*key).to_owned()).collect());
                (self.key_sets.len() - 1) as u16
            }
        }
    }
    pub(crate) fn intern_text(&mut self, text: &str) -> u32 {
        intern_id(&mut self.text_ids, text)
    }
    /// Interns a nested object whose fields are text ids; returns a part id
    /// to use in a parent row's `parts`.
    pub(crate) fn object_part(&mut self, keys: u16, parts: Box<[u32]>) -> u32 {
        debug_assert_eq!(self.key_sets[keys as usize].len(), parts.len());
        self.objs.push(RowJson { keys, parts });
        OBJ_PART | (self.objs.len() - 1) as u32
    }
    pub(crate) fn row_parts(&self, keys: u16, parts: Box<[u32]>) -> RowJson {
        debug_assert_eq!(self.key_sets[keys as usize].len(), parts.len());
        RowJson { keys, parts }
    }
    fn filters(&mut self, filters: &BTreeMap<&'static str, String>) -> Box<[(u8, u32)]> {
        filters
            .iter()
            .map(|(name, value)| {
                let name = match self.names.iter().position(|known| known == name) {
                    Some(found) => found,
                    None => {
                        self.names.push(name);
                        self.names.len() - 1
                    }
                };
                (name as u8, intern_id(&mut self.value_ids, value))
            })
            .collect()
    }
    /// Freezes the tables (drops the build-time indexes) before any read.
    pub(crate) fn finish(&mut self) {
        drain_ids(&mut self.text_ids, &mut self.texts);
        drain_ids(&mut self.value_ids, &mut self.values);
        self.key_sets.shrink_to_fit();
        self.objs.shrink_to_fit();
    }
    #[cfg(test)]
    pub(crate) fn nested_object_count(&self) -> usize {
        self.objs.len()
    }
    /// Memory the finished tables retain.
    pub(crate) fn retained_bytes(&self) -> usize {
        let boxed = |items: &[Box<str>]| {
            items.iter().map(|t| t.len() + std::mem::size_of::<Box<str>>() + 8).sum::<usize>()
        };
        std::mem::size_of::<Self>()
            + boxed(&self.texts)
            + boxed(&self.values)
            + self.key_sets.iter()
                .map(|set| std::mem::size_of::<Vec<String>>()
                    + set.iter().map(|k| k.len() + std::mem::size_of::<String>()).sum::<usize>())
                .sum::<usize>()
            + self.names.len() * std::mem::size_of::<&str>()
            + self.objs.iter().map(|o| o.own_bytes() + 16).sum::<usize>()
    }
    /// Each distinct text once (plus the shared field names), for checks that
    /// must hold for every row without re-rendering every row.
    pub(crate) fn distinct_text(&self) -> impl Iterator<Item = &str> {
        self.texts
            .iter()
            .map(|t| &**t)
            .chain(self.key_sets.iter().flat_map(|set| set.iter().map(String::as_str)))
    }
}

impl RowJson {
    pub(crate) fn render(&self, table: &RowInterner) -> String {
        let mut out = String::with_capacity(512);
        self.render_into(table, &mut out);
        out
    }
    fn render_into(&self, table: &RowInterner, out: &mut String) {
        let keys = &table.key_sets[self.keys as usize];
        out.push('{');
        for (index, (key, part)) in keys.iter().zip(self.parts.iter()).enumerate() {
            if index > 0 {
                out.push(',');
            }
            out.push_str(&serde_json::to_string(key).expect("field name"));
            out.push(':');
            if part & OBJ_PART != 0 {
                table.objs[(part & !OBJ_PART) as usize].render_into(table, out);
            } else {
                out.push_str(&table.texts[*part as usize]);
            }
        }
        out.push('}');
    }
    pub(crate) fn hash_into(&self, table: &RowInterner, hasher: &mut Sha256) {
        let keys = &table.key_sets[self.keys as usize];
        hasher.update(b"{");
        for (index, (key, part)) in keys.iter().zip(self.parts.iter()).enumerate() {
            if index > 0 {
                hasher.update(b",");
            }
            if key
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_')
            {
                hasher.update(b"\"");
                hasher.update(key.as_bytes());
                hasher.update(b"\":");
            } else {
                let encoded = serde_json::to_string(key).expect("field name");
                hasher.update(encoded.as_bytes());
                hasher.update(b":");
            }
            if part & OBJ_PART != 0 {
                table.objs[(part & !OBJ_PART) as usize].hash_into(table, hasher);
            } else {
                hasher.update(table.texts[*part as usize].as_bytes());
            }
        }
        hasher.update(b"}");
    }
    pub(crate) fn own_bytes(&self) -> usize {
        std::mem::size_of::<Self>() + self.parts.len() * std::mem::size_of::<u32>()
    }
}

struct Row {
    key: Box<str>,
    json: RowJson,
    // (field-name id, value id) into the shared table.
    filters: Box<[(u8, u32)]>,
}
impl Row {
    fn new(
        key: String,
        body: Value,
        filters: BTreeMap<&'static str, String>,
        interner: &mut RowInterner,
    ) -> Self {
        Self {
            key: key.into_boxed_str(),
            json: interner.row(&body),
            filters: interner.filters(&filters),
        }
    }
    fn bytes(&self) -> usize {
        std::mem::size_of::<Self>()
            + self.key.len()
            + self.json.own_bytes()
            + self.filters.len() * std::mem::size_of::<(u8, u32)>()
    }
    fn filter<'a>(&self, table: &'a RowInterner, name: &str) -> Option<&'a str> {
        self.filters
            .iter()
            .find(|(n, _)| table.names[*n as usize] == name)
            .map(|(_, v)| &*table.values[*v as usize])
    }
    fn matches(&self, table: &RowInterner, filters: &BTreeMap<String, String>) -> bool {
        filters.iter().all(|(k, v)| self.filter(table, k) == Some(v.as_str()))
    }
}
#[derive(Default)]
struct MinuteWork {
    completed: usize,
    queued_by_date: BTreeMap<chrono::NaiveDate, usize>,
}

impl MinuteWork {
    fn project(raw: &Value, minutes: &[(String, chrono::NaiveDate)]) -> Self {
        let mut result = Self::default();
        let mut remaining = BTreeMap::new();
        for (key, date) in minutes {
            if raw["journal"]["settled"][key] == true
                || raw["isolated"][key]["state"]["coverage_state"] == "complete_ls"
            {
                result.completed += 1;
            } else if raw["isolated"][key]["policy_retired_execution"].is_null() {
                remaining.insert(key.as_str(), *date);
            }
        }
        if let Some(isolated) = raw["isolated"].as_object() {
            for (key, item) in isolated {
                if item["policy_retired_execution"].is_null()
                    && item["state"]["coverage_state"] != "complete_ls"
                    && item["state"]["coverage_state"] != "target_removed"
                    && item["leg"]["period"].as_str().is_some_and(|period|
                        crate::candle_store::minute_ncnt(period).is_some())
                {
                    if let Some(date) = item["leg"]["target_date"].as_str()
                        .and_then(|date| chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d").ok())
                    {
                        remaining.insert(key, date);
                    }
                }
            }
        }
        for date in remaining.into_values() {
            *result.queued_by_date.entry(date).or_default() += 1;
        }
        result
    }

    fn summary(&self, now: DateTime<Utc>, keys: usize, overhead: f64, threshold: f64) -> Value {
        let rate = (keys > 0).then(|| keys as f64 / (1.10 * overhead));
        // Approximate 94 sampled trading days as calendar hours. This is an
        // alert scenario, and one call per queued coordinate is a lower bound.
        let risk_hours = 94.0 * (7.0 / 5.0) * 24.0 * threshold;
        let mut queued = 0;
        let mut risk = 0;
        let mut lag: f64 = 0.0;
        for (date, count) in &self.queued_by_date {
            let settled = crate::us_session::local_naive_to_epoch(date.and_hms_opt(20, 0, 0).unwrap());
            let age = (now.timestamp() - settled).max(0) as f64 / 3600.0;
            let added = rate.map_or(0.0, |rate| (queued + *count) as f64 / rate / 3600.0);
            queued += count;
            lag = lag.max(age);
            if age + added >= risk_hours {
                risk += count;
            }
        }
        json!({
            "effective_rate_calls_per_sec":rate,
            "effective_rate_status":if rate.is_some() {"추정"} else {"예상 불가"},
            "overhead_factor":overhead,
            "eviction_risk_threshold_ratio":threshold,
            "max_lag_hours":lag,
            "queued_backlog_count":queued,
            "window_completed_count":self.completed,
            "rolling_window_eviction_risk_count":risk,
        })
    }
}

fn minute_config(key: &str, default: f64, minimum: f64, maximum: f64) -> f64 {
    std::env::var(key).ok().and_then(|raw| raw.parse::<f64>().ok())
        .filter(|value| value.is_finite() && *value >= minimum && *value <= maximum)
        .unwrap_or(default)
}

fn basis_item(item: &crate::basis_change::ActiveBasisChange) -> Value {
    json!({
        "market": item.market,
        "venue": item.venue,
        "symbol": item.symbol,
        "period": item.period,
        "detected_at": item.detected_at,
        "issue_kind": item.issue_kind,
        "reference_bucket": item.reference_bucket,
        "ratio": item.ratio,
        "receiving": item.receiving,
        "auto_reimport": item.auto_reimport,
    })
}

struct Block {
    id: String,
    observed: String,
    created: Instant,
    acquired: Mutex<Option<Instant>>,
    summary: Box<str>,
    rows: Box<[Row]>,
    table: RowInterner,
    minute_work: Option<MinuteWork>,
    basis_changes: Box<[Value]>,
    _charge: Charge,
}
impl Block {
    fn new(
        summary: Value,
        rows: Vec<Row>,
        generation: String,
        interner: RowInterner,
    ) -> Result<Arc<Self>> {
        Self::new_with_basis(summary, rows, Vec::new(), generation, interner)
    }
    fn new_with_basis(
        mut summary: Value,
        mut rows: Vec<Row>,
        basis: Vec<crate::basis_change::ActiveBasisChange>,
        generation: String,
        mut interner: RowInterner,
    ) -> Result<Arc<Self>> {
        interner.finish();
        rows.sort_by(|a, b| a.key.cmp(&b.key));
        let row_cap = if summary["authority"] == "us_update_checkpoint" { US_DAILY_TASK_CAP + 1 } else { ROW_CAP };
        if rows.len() > row_cap || rows.windows(2).any(|pair| pair[0].key == pair[1].key) {
            return Err(invalid());
        }
        let id = format!(
            "{generation}-{}",
            Utc::now().timestamp_nanos_opt().unwrap_or_default()
        );
        let observed = now();
        summary["source_generation"] = json!(generation);
        summary["snapshot_id"] = json!(id);
        summary["observed_at"] = json!(observed);
        let encoded = summary.to_string().into_boxed_str();
        if sensitive_json(&encoded) || interner.distinct_text().any(sensitive_json) {
            return Err(Failure("invalid", "invalid_source"));
        }
        if encoded.len() > SUMMARY_CAP / 3 {
            return Err(Failure("too_large", "summary_too_large"));
        }
        let mut basis_changes: Vec<Value> = basis.iter().map(basis_item).collect();
        basis_changes.sort_by(|left, right| {
            (
                left["market"].as_str().unwrap_or(""),
                left["venue"].as_str().unwrap_or(""),
                left["symbol"].as_str().unwrap_or(""),
                left["period"].as_str().unwrap_or(""),
            )
                .cmp(&(
                    right["market"].as_str().unwrap_or(""),
                    right["venue"].as_str().unwrap_or(""),
                    right["symbol"].as_str().unwrap_or(""),
                    right["period"].as_str().unwrap_or(""),
                ))
        });
        let basis_bytes: usize = basis_changes
            .iter()
            .map(|value| value.to_string().len() + 32)
            .sum();
        let bytes = std::mem::size_of::<Self>()
            + id.capacity()
            + observed.capacity()
            + encoded.len()
            + rows.iter().map(Row::bytes).sum::<usize>()
            + interner.retained_bytes()
            + basis_bytes
            + 128;
        let charge = Charge::reserve(bytes)?;
        Ok(Arc::new(Self {
            id,
            observed,
            created: Instant::now(),
            acquired: Mutex::new(None),
            summary: encoded,
            rows: rows.into_boxed_slice(),
            table: interner,
            minute_work: None,
            basis_changes: basis_changes.into_boxed_slice(),
            _charge: charge,
        }))
    }
    #[cfg(test)]
    fn text(&self, row: &Row) -> String {
        row.json.render(&self.table)
    }
    fn retained(&self) -> bool {
        self.acquired
            .lock()
            .unwrap()
            .unwrap_or(self.created)
            .elapsed()
            < RETENTION
    }
    fn summary(&self, failure: Option<Failure>) -> Value {
        self.summary_with_age(failure, self.created.elapsed())
    }
    fn summary_with_age(&self, failure: Option<Failure>, age: Duration) -> Value {
        let mut value: Value = serde_json::from_str(&self.summary).expect("encoded projection");
        let age = age.as_millis() as u64;
        value["projection_age_ms"] = json!(age);
        value["projection_stale"] = json!(age > 15_000);
        value["degraded_reason"] = failure.map(|e| json!(e.1)).unwrap_or(Value::Null);
        value
    }
}
fn base(owner: &str) -> Value {
    // Unknown owners keep the historical US fallback.
    let spec = owner_spec(owner).unwrap_or(&OWNER_SPECS[2]);
    let (authority, scope, unit) = (spec.authority, spec.scope, spec.unit);
    let zone = spec.zone.map_or(Value::Null, |z| json!(z));
    json!({"authority":authority,"scope":scope,"unit":unit,"snapshot_id":null,"observed_at":null,
        "source_updated_at":null,"availability":"available","reason":null,"target":null,"market_timezone":zone,
        "target_freshness":"not_evaluated","evidence_level":spec.evidence_level,
        "current_store_verification":"not_performed","coverage_complete":false,"coverage_state":"unavailable",
        "total":null,"processed_count":null,"processing_rate_percent":null,"coverage_rate_percent":null,
        "reported_coverage_complete":null,"blocker_count":null})
}
fn unavailable(owner: &str, failure: Failure) -> Value {
    let mut v = base(owner);
    v["availability"] = json!(failure.0);
    v["reason"] = json!(failure.1);
    v["projection_age_ms"] = Value::Null;
    v["projection_stale"] = json!(true);
    v
}
fn ectl(service: &CandleIngestionService) -> Result<Arc<Block>> {
    let requests = service.observation_requests()?;
    let mut rows = Vec::with_capacity(requests.len());
    let mut interner = RowInterner::default();
    let mut cohorts: BTreeMap<String, Vec<&IngestionRequest>> = BTreeMap::new();
    cohorts.insert("consumer_store_miss".into(), Vec::new());
    cohorts.insert("integrity_recollection".into(), Vec::new());
    let mut terminal = 0u64;
    let mut source_time = Value::Null;
    for r in &requests {
        let updated = utc(&json!(r.updated_at))?;
        if source_time.as_str() < updated.as_str() {
            source_time = updated;
        }
        terminal += u64::from(matches!(
            r.state,
            RequestState::Completed | RequestState::Failed
        ));
        cohorts.entry(r.request_source.clone()).or_default().push(r);
        let state = serde_json::to_value(r.state).map_err(|_| invalid())?;
        let mut filters = BTreeMap::new();
        for (k, v) in [
            ("asset", r.key.asset.as_str()),
            ("market", &r.key.market),
            ("symbol", &r.key.symbol),
            ("timeframe", &r.key.timeframe),
            ("request_source", &r.request_source),
            ("state", state.as_str().ok_or_else(invalid)?),
        ] {
            filters.insert(k, v.into());
        }
        let mut row = json!({"row_id":r.request_id,"request_id":r.request_id,"key":r.key,
            "request_source":r.request_source,"source":r.source,"state":r.state,"attempt":r.attempt,
            "durable_rows_written":r.checkpoint.rows_written,"last_timestamp":r.checkpoint.last_timestamp,
            "created_at":utc(&json!(r.created_at))?,"updated_at":utc(&json!(r.updated_at))?,
            "last_error_class":r.error.as_ref().map(|e| e.error_class.as_str()),
            "last_error_summary":r.error.as_ref().map(|_|"Request processing failed; inspect private diagnostics")});
        if let Some(key) = r.key.physical_id.as_deref() {
            filters.insert("security_key", key.into());
            row["security_key"] = json!(key);
        }
        rows.push(Row::new(r.request_id.clone(), row, filters, &mut interner));
    }
    let mut summary = base("ectl");
    summary["source_updated_at"] = source_time;
    summary["total"] = json!(requests.len());
    summary["processed_count"] = json!(terminal);
    summary["terminal"] = json!(terminal);
    summary["terminal_complete"] = json!(!requests.is_empty() && terminal == requests.len() as u64);
    summary["processing_rate_percent"] = rate(terminal, requests.len() as u64);
    summary["reason"] = json!("expected_bucket_evidence_not_projected");
    let mut groups = serde_json::Map::new();
    for (source, mut group) in cohorts {
        group.sort_by(|a, b| a.request_id.cmp(&b.request_id));
        let ids: Vec<_> = group.iter().map(|r| r.request_id.as_str()).collect();
        let terminal = group
            .iter()
            .filter(|r| matches!(r.state, RequestState::Completed | RequestState::Failed))
            .count();
        groups.insert(source,json!({"cohort_id":hash(&serde_json::to_vec(&ids).unwrap()),"total":group.len(),"terminal":terminal,
            "terminal_complete":!group.is_empty()&&terminal==group.len(),"processing_rate_percent":rate(terminal as u64,group.len() as u64),
            "coverage_complete":false,"coverage_state":"unavailable","coverage_rate_percent":null,"reason":"expected_bucket_evidence_not_projected"}));
    }
    summary["cohorts"] = Value::Object(groups);
    interner.finish();
    let mut digest = Sha256::new();
    for row in &rows {
        digest.update(row.json.render(&interner).as_bytes());
    }
    Block::new(
        summary,
        rows,
        format!("ectl-{}", hex::encode(digest.finalize())),
        interner,
    )
}

fn read_file(path: &Path, cap: usize) -> Result<Vec<u8>> {
    #[cfg(test)]
    {
        *READS.lock().unwrap().entry(path.to_path_buf()).or_default() += 1;
    }
    let mut file = File::open(path).map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            Failure("absent", "checkpoint_absent")
        } else {
            Failure("io_error", "checkpoint_io_error")
        }
    })?;
    if file.metadata().map_err(|_| Failure("io_error", "checkpoint_io_error"))?.len() > cap as u64 {
        return Err(Failure("too_large", "too_large"));
    }
    let mut bytes = Vec::new();
    Read::by_ref(&mut file)
        .take(cap as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| Failure("io_error", "checkpoint_io_error"))?;
    if bytes.len() > cap {
        return Err(Failure("too_large", "too_large"));
    }
    Ok(bytes)
}
fn required(value: &Value, keys: &[&str]) -> Result<()> {
    if !value.is_object() {
        return Err(Failure("invalid", "malformed_checkpoint"));
    }
    if keys.iter().any(|key| value.get(*key).is_none()) {
        return Err(Failure("legacy", "required_checkpoint_field_missing"));
    }
    Ok(())
}
fn coordinate(
    owner: &str,
    campaign: &str,
    raw: &Value,
    key: Option<&str>,
    interner: &mut RowInterner,
) -> Result<(Row, Option<crate::basis_change::ActiveBasisChange>)> {
    required(
        raw,
        &[
            "campaign_id",
            "asset",
            "market",
            "venue",
            "symbol",
            "timeframe",
            "bucket_id",
            "execution_state",
            "coverage_state",
            "ls_attempts",
            "kis_attempts",
            "source",
            "next_retry_at",
            "last_error_class",
            "proof_ids",
            "resolved_at",
            "was_isolated",
        ],
    )?;
    let mut identity = vec![owner.to_string()];
    for field in [
        "campaign_id",
        "asset",
        "market",
        "venue",
        "symbol",
        "timeframe",
        "bucket_id",
    ] {
        let value = string(raw, field)?;
        if value.is_empty()
            || value.len() > 128
            || !value
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_.:-".contains(&b))
        {
            return Err(Failure("invalid", "invalid_source"));
        }
        identity.push(value.to_string());
    }
    let state: crate::candle_store::UpdateCoordinateState =
        serde_json::from_value(raw.clone()).map_err(|_| Failure("invalid", "invalid_source"))?;
    if let Some(basis) = &state.basis_change {
        if basis.detected_at.is_empty() || utc(&json!(basis.detected_at))?.is_null() {
            return Err(Failure("invalid", "invalid_source"));
        }
        if basis
            .reference_bucket
            .as_deref()
            .is_some_and(|value| value.is_empty() || value.len() > 128
                || !value.bytes().all(|b| b.is_ascii_alphanumeric() || b"_.:-".contains(&b)))
        {
            return Err(Failure("invalid", "invalid_source"));
        }
        if basis
            .issue_kind
            .as_deref()
            .is_some_and(|value| !ISSUE_KINDS.contains(&value))
        {
            return Err(Failure("invalid", "invalid_source"));
        }
    }
    if state.proof_ids.iter().any(|id| {
        id.is_empty()
            || !id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_.:-".contains(&b))
    }) {
        return Err(Failure("invalid", "invalid_source"));
    }
    let mut security_key: Option<String> = None;
    if let Some(key) = key {
        if owner_spec(owner).is_some_and(|spec| spec.is_kr) {
            let expected = format!(
                "{}:equity:kr:{}:{}:{}:{}",
                state.campaign_id, state.venue, state.symbol, state.timeframe, state.bucket_id
            );
            if key != expected {
                return Err(Failure("invalid", "invalid_source"));
            }
        } else {
            // US keys are either `us:regular:{symbol}:{tf}:{bucket}` or
            // `us:regular:{symbol}:{security_key}:{tf}:{bucket}`. The bucket
            // label may itself contain a colon, so match the exact prefix and
            // suffix instead of guessing by token count.
            let legacy = format!(
                "us:regular:{}:{}:{}",
                state.symbol, state.timeframe, state.bucket_id
            );
            if key != legacy {
                let prefix = format!("us:regular:{}:", state.symbol);
                let suffix = format!(":{}:{}", state.timeframe, state.bucket_id);
                let resolved = key
                    .strip_prefix(&prefix)
                    .and_then(|rest| rest.strip_suffix(&suffix))
                    .ok_or(Failure("invalid", "invalid_source"))?;
                resolved
                    .parse::<crate::us_ticker_identity::UsSecurityKey>()
                    .map_err(|_| Failure("invalid", "invalid_source"))?;
                security_key = Some(resolved.to_string());
            }
        }
    }
    if campaign_spec(owner).is_some_and(|spec| {
        state.asset != "equity"
            || state.market != spec.expected_market
            || (spec.expects_regular_venue && state.venue != "regular")
    }) {
        return Err(Failure("invalid", "invalid_source"));
    }
    if !matches!(state.source.as_str(), "" | "ls" | "kis")
        || (!state.last_error_class.is_empty()
            && !ERRORS.contains(&state.last_error_class.as_str()))
    {
        return Err(Failure("invalid", "invalid_source"));
    }
    let execution = string(raw, "execution_state")?;
    let coverage = string(raw, "coverage_state")?;
    let issue_kind = raw.get("issue_kind").and_then(Value::as_str)
        .filter(|kind| *kind != "other" && ISSUE_KINDS.contains(kind))
        .unwrap_or_else(|| issue_kind_of(&state.last_error_class, &state.last_error));
    let halt_status = match state.halt.status.as_str() {
        status @ ("halted" | "not_halted" | "liquidation" | "unverified") => Some(status),
        _ => None,
    };
    let last_error_summary = if state.last_error_class.is_empty() {
        None
    } else {
        let reason = if issue_kind == "other" {
            state.last_error_class.as_str()
        } else {
            issue_kind
        };
        Some(match halt_status {
            Some(status) => format!("{reason}: {status}"),
            None => reason.to_string(),
        })
    };
    let held = state.was_isolated && !state.coverage_state.is_complete();
    let mut filters = BTreeMap::new();
    for (key, value) in [
        ("origin_campaign_id", state.campaign_id.as_str()),
        ("market", &state.market),
        ("venue", &state.venue),
        ("symbol", &state.symbol),
        ("timeframe", &state.timeframe),
        ("execution_state", execution),
        ("coverage_state", coverage),
        ("issue_kind", issue_kind),
        ("held", if held { "true" } else { "false" }),
        (
            "source",
            if state.source.is_empty() {
                "none"
            } else {
                &state.source
            },
        ),
        (
            "error_class",
            if state.last_error_class.is_empty() {
                "none"
            } else {
                &state.last_error_class
            },
        ),
        (
            "was_isolated",
            if state.was_isolated { "true" } else { "false" },
        ),
    ] {
        filters.insert(key, value.into());
    }
    // Two lives of one ticker differ only by `security_key`; it joins the row
    // identity and becomes a filterable field.
    if let Some(key) = &security_key {
        identity.push(key.clone());
        filters.insert("security_key", key.as_str().into());
    }
    let tuple = serde_json::to_string(&identity).unwrap();
    let row_id = URL_SAFE_NO_PAD.encode(tuple.as_bytes());
    let mut row = json!({"row_id":row_id,"owner":owner,"snapshot_campaign_id":campaign,"origin_campaign_id":state.campaign_id,
        "asset":state.asset,"market":state.market,"venue":state.venue,"symbol":state.symbol,"timeframe":state.timeframe,"bucket_id":state.bucket_id,
        "execution_state":state.execution_state,"coverage_state":state.coverage_state,"was_isolated":state.was_isolated,
        "resolved_at":utc(&raw["resolved_at"])?,"next_retry_at":utc(&raw["next_retry_at"])?,
        "issue_kind":issue_kind,"halt_status":halt_status,"last_seen_at":optional_time(raw.get("last_seen_at"))?,
        "attempts":{"ls":state.ls_attempts,"kis":state.kis_attempts},"attempts_scope":"current_persisted_retry_cycle",
        "source":if state.source.is_empty(){Value::Null}else{json!(state.source)},"source_reason":if state.source.is_empty(){json!("not_recorded")}else{Value::Null},
        "proof_ids":state.proof_ids,"proof_validation":"not_performed","tx_id":null,"tx_id_reason":"not_recorded_in_checkpoint",
        "last_error_class":if state.last_error_class.is_empty(){Value::Null}else{json!(state.last_error_class)},
        "last_error_summary":last_error_summary});
    if let Some(key) = &security_key {
        row["security_key"] = json!(key);
        row["display_symbol"] = json!(state.symbol);
    }
    let basis = crate::basis_change::active_change(&state);
    Ok((Row::new(tuple, row, filters, interner), basis))
}

// Borrow simple manifest strings from the bounded input. Materializing a Value
// tree for every task exceeded the 2s cold budget on the maximum fixture.
struct BoundedRows<T, const LIMIT: usize = ROW_CAP>(Vec<T>);
impl<'de, T: serde::Deserialize<'de>, const LIMIT: usize> serde::Deserialize<'de> for BoundedRows<T, LIMIT> {
    fn deserialize<D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> std::result::Result<Self, D::Error> {
        struct Visitor<T, const LIMIT: usize>(std::marker::PhantomData<T>);
        impl<'de, T: serde::Deserialize<'de>, const LIMIT: usize> serde::de::Visitor<'de> for Visitor<T, LIMIT> {
            type Value = BoundedRows<T, LIMIT>;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("bounded task array")
            }
            fn visit_seq<A: serde::de::SeqAccess<'de>>(
                self,
                mut seq: A,
            ) -> std::result::Result<Self::Value, A::Error> {
                let mut rows = Vec::new();
                loop {
                    if rows.len() == LIMIT {
                        if seq.next_element::<serde::de::IgnoredAny>()?.is_some() {
                            return Err(serde::de::Error::custom("too_large"));
                        }
                        break;
                    }
                    match seq.next_element()? {
                        Some(row) => rows.push(row),
                        None => break,
                    }
                }
                Ok(BoundedRows(rows))
            }
        }
        deserializer.deserialize_seq(Visitor::<T, LIMIT>(std::marker::PhantomData))
    }
}
#[derive(serde::Deserialize)]
struct KrManifestTask<'a> {
    #[serde(borrow)]
    venue: std::borrow::Cow<'a, str>,
    #[serde(borrow)]
    code: std::borrow::Cow<'a, str>,
    #[serde(borrow)]
    period: std::borrow::Cow<'a, str>,
    #[serde(borrow)]
    key: std::borrow::Cow<'a, str>,
}
#[derive(serde::Deserialize)]
struct UsManifestLeg {
    symbol: crate::us_candle_store::UsSymbol,
    period: String,
    tier: String,
    daily_back_days: i64,
    target_date: String,
    bucket_id: String,
    /// Resolved `UsSecurityKey`; omitted for legacy `{symbol}` legs.
    #[serde(default)]
    security_key: Option<String>,
}
fn manifest_count(
    bytes: &[u8], kr: bool, retain_minutes: bool,
) -> Result<(usize, Vec<(String, chrono::NaiveDate)>)> {
    let error = |e: serde_json::Error| {
        if e.to_string().contains("too_large") {
            Failure("too_large", "too_large")
        } else {
            invalid()
        }
    };
    if kr {
        let tasks: BoundedRows<KrManifestTask<'_>> =
            serde_json::from_slice(bytes).map_err(error)?;
        for task in &tasks.0 {
            if task.venue.is_empty()
                || task.code.is_empty()
                || task.period.is_empty()
                || task.key != format!("{}:{}:{}", task.venue, task.code, task.period)
            {
                return Err(invalid());
            }
        }
        Ok((tasks.0.len(), Vec::new()))
    } else {
        let (_, tasks): (serde::de::IgnoredAny, BoundedRows<UsManifestLeg, US_DAILY_TASK_CAP>) =
            serde_json::from_slice(bytes).map_err(error)?;
        let mut minutes = Vec::new();
        for task in &tasks.0 {
            if task.symbol.symbol.is_empty()
                || task.period.is_empty()
                || task.tier.is_empty()
                || task.daily_back_days < 0
                || task.target_date.is_empty()
                || task.bucket_id.is_empty()
            {
                return Err(Failure("invalid", "invalid_source"));
            }
            if let Some(key) = task.security_key.as_deref() {
                if key
                    .parse::<crate::us_ticker_identity::UsSecurityKey>()
                    .is_err()
                {
                    return Err(Failure("invalid", "invalid_source"));
                }
            }
            if retain_minutes && crate::candle_store::minute_ncnt(&task.period).is_some() {
                let key = match task.security_key.as_deref() {
                    Some(security_key) => format!(
                        "us:regular:{}:{security_key}:{}:{}",
                        task.symbol.symbol, task.period, task.bucket_id
                    ),
                    None => format!(
                        "us:regular:{}:{}:{}",
                        task.symbol.symbol, task.period, task.bucket_id
                    ),
                };
                minutes.push((
                    key,
                    chrono::NaiveDate::parse_from_str(&task.target_date, "%Y-%m-%d")
                        .map_err(|_| invalid())?,
                ));
            }
        }
        Ok((tasks.0.len(), minutes))
    }
}

type ManifestSignature = (u64, u64, u64, std::time::SystemTime);
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
struct ManifestKey {
    hash: String,
    count: u64,
    signature: ManifestSignature,
    kr: bool,
    tracks_minute_backlog: bool,
}
struct Manifest {
    hash: String,
    count: usize,
    minutes: Vec<(String, chrono::NaiveDate)>,
    signature: ManifestSignature,
    kr: bool,
    tracks_minute_backlog: bool,
    _charge: Charge,
}
/// Owners may refresh in parallel, so manifest entries are shared by `Arc`
/// instead of being moved out of the cache by one sequential worker. The cache
/// keeps at most `OWNERS.len() - 1` entries and deduplicates concurrent loads
/// of the same key before reading or charging the file.
#[derive(Default)]
struct ManifestCache {
    inner: Mutex<ManifestCacheInner>,
    ready: std::sync::Condvar,
}
#[derive(Default)]
struct ManifestCacheInner {
    entries: VecDeque<Arc<Manifest>>,
    loading: BTreeSet<ManifestKey>,
}
struct ManifestLoadingGuard<'a> {
    cache: &'a ManifestCache,
    key: Option<ManifestKey>,
}
impl Drop for ManifestLoadingGuard<'_> {
    fn drop(&mut self) {
        if let Some(key) = self.key.take() {
            self.cache
                .inner
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .loading
                .remove(&key);
            self.cache.ready.notify_all();
        }
    }
}
impl ManifestCache {
    fn get_or_load(
        &self,
        key: ManifestKey,
        load: impl FnOnce() -> Result<Manifest>,
    ) -> Result<Arc<Manifest>> {
        loop {
            let mut inner = self
                .inner
                .lock()
                .unwrap_or_else(|error| error.into_inner());
            if let Some(existing) = inner.entries.iter().find(|manifest| {
                manifest.hash == key.hash
                    && manifest.count as u64 == key.count
                    && manifest.signature == key.signature
                    && manifest.kr == key.kr
                    && manifest.tracks_minute_backlog == key.tracks_minute_backlog
            }) {
                return Ok(existing.clone());
            }
            if inner.loading.insert(key.clone()) {
                let mut guard = ManifestLoadingGuard {
                    cache: self,
                    key: Some(key.clone()),
                };
                drop(inner);
                let loaded = load();
                let mut inner = self
                    .inner
                    .lock()
                    .unwrap_or_else(|error| error.into_inner());
                inner.loading.remove(&key);
                guard.key = None;
                let result = match loaded {
                    Ok(manifest) => {
                        while inner.entries.len() >= OWNERS.len() - 1 {
                            inner.entries.pop_front();
                        }
                        let manifest = Arc::new(manifest);
                        inner.entries.push_back(manifest.clone());
                        Ok(manifest)
                    }
                    Err(failure) => Err(failure),
                };
                drop(inner);
                self.ready.notify_all();
                return result;
            }
            inner = self
                .ready
                .wait(inner)
                .unwrap_or_else(|error| error.into_inner());
        }
    }
}
fn signature(path: &Path) -> Result<ManifestSignature> {
    use std::os::unix::fs::MetadataExt;
    let meta = std::fs::metadata(path).map_err(|_| Failure("io_error", "manifest_io_error"))?;
    Ok((
        meta.dev(),
        meta.ino(),
        meta.len(),
        meta.modified()
            .map_err(|_| Failure("io_error", "manifest_io_error"))?,
    ))
}
fn campaign(root: &str, owner: &str, manifests: &ManifestCache) -> Result<Arc<Block>> {
    campaign_with_stamps(root, owner, manifests).map(|(block, _)| block)
}

fn queue_json_path(root: &str) -> PathBuf {
    Path::new(root)
        .join("candle-ingestion")
        .join("basis-reimport")
        .join("queue.json")
}

fn campaign_with_stamps(
    root: &str,
    owner: &str,
    manifests: &ManifestCache,
) -> Result<(Arc<Block>, Option<CampaignStamps>)> {
    // Unknown owners keep the historical `_us_update.json` fallback.
    let spec = campaign_spec(owner).unwrap_or(&OWNER_SPECS[2]);
    let kr = spec.is_kr;
    let path = Path::new(root)
        .join("candle-store")
        .join(spec.campaign.expect("campaign owner has a checkpoint file"));
    let checkpoint_before = FileStamp::read(&path);
    let queue_before = FileStamp::read(&queue_json_path(root));
    let (raw, generation) = checkpoint::read(&path, CHECKPOINT_CAP)?;
    required(
        &raw,
        &[
            "campaign_id",
            "target_date",
            "updated_at",
            "execution_settled",
            "coverage_complete",
            "done",
            "unresolved_count",
            "denominator",
            "frozen_work_ref",
        ],
    )?;
    required(
        &raw,
        if kr {
            &[
                "total",
                "settled_count",
                "coverage_counts",
                "scope_blocks",
                "coordinates",
                "boundary_plans",
            ]
        } else {
            &[
                "legs_total",
                "next_leg",
                "isolated",
                "inflight",
                "boundary_plan",
            ]
        },
    )?;
    let campaign_id = string(&raw, "campaign_id")?;
    if campaign_id.is_empty() || campaign_id.len() > 128 {
        return Err(invalid());
    }
    let target = string(&raw, "target_date")?;
    if chrono::NaiveDate::parse_from_str(target, "%Y-%m-%d").is_err()
        && chrono::NaiveDate::parse_from_str(target, "%Y%m%d").is_err()
    {
        return Err(invalid());
    }
    let updated = utc(&raw["updated_at"])?;
    if updated.is_null() {
        return Err(invalid());
    }
    let execution = boolean(&raw, "execution_settled")?;
    let reported = boolean(&raw, "coverage_complete")?;
    let total = count(&raw, if kr { "total" } else { "legs_total" })?;
    let done = count(&raw, "done")?;
    let processed = count(&raw, if kr { "settled_count" } else { "next_leg" })?;
    let unresolved = count(&raw, "unresolved_count")?;
    let task_cap = spec.task_cap;
    if total > task_cap as u64 {
        return Err(Failure("too_large", "too_large"));
    }
    let blocked = if kr {
        raw["scope_blocks"].as_object().ok_or_else(invalid)?.len()
    } else {
        let plan: crate::candle_due::BoundaryPlan =
            serde_json::from_value(raw["boundary_plan"].clone()).map_err(|_| invalid())?;
        plan.decisions
            .values()
            .filter(|v| matches!(v, crate::candle_due::Decision::BoundaryWaitCalendar { .. }))
            .count()
    };
    let complete = if kr {
        let counts = raw["coverage_counts"].as_object().ok_or_else(invalid)?;
        if counts.values().any(|v| v.as_u64().is_none()) {
            return Err(invalid());
        }
        [
            "complete_ls",
            "complete_kis",
            "no_trade_proved",
            "not_expected",
            "target_removed",
        ]
        .iter()
        .try_fold(0u64, |sum, k| {
            sum.checked_add(counts.get(*k).and_then(Value::as_u64).unwrap_or(0))
                .ok_or_else(invalid)
        })?
    } else {
        done
    };
    let closed_day_skip = kr
        && total == 0
        && checkpoint::scheduled_confirmed_closed_day_skip(&raw);
    if done > total
        || processed > total
        || complete > total
        || (execution && processed != total)
        || (reported
            && ((total == 0 && !closed_day_skip)
                || !execution
                || complete != total
                || blocked != 0
                || unresolved != 0))
    {
        return Err(invalid());
    }
    if kr && unresolved != total - complete + blocked as u64 {
        return Err(invalid());
    }
    let reference = string(&raw, "frozen_work_ref")?;
    let no_manifest = blocked > 0 && reference.is_empty();
    if no_manifest
        && (total != 0
            || !raw["denominator"].is_null()
            || (kr && !raw["coordinates"].as_object().is_some_and(|c| c.is_empty())))
    {
        return Err(invalid());
    }
    let mut loaded_manifest: Option<Arc<Manifest>> = None;
    let mut manifest_meta: Option<(PathBuf, ManifestSignature)> = None;
    if !no_manifest {
        if raw["denominator"].is_null() || reference.is_empty() {
            return Err(Failure("legacy", "required_checkpoint_field_missing"));
        }
        required(
            &raw["denominator"],
            &[
                "frozen_at",
                "universe_hash",
                "roster_hashes",
                "listing_validity_hash",
                "coordinates_hash",
                "coordinates_count",
            ],
        )?;
        let denominator: crate::candle_due::Denominator =
            serde_json::from_value(raw["denominator"].clone()).map_err(|_| invalid())?;
        if !crate::util::is_valid_sha256_hex(&reference)
            || denominator.coordinates_count as u64 != total
        {
            return Err(invalid());
        }
        let manifest_path = Path::new(root)
            .join("candle-store/update-campaigns")
            .join(format!("{reference}.json"));
        let sig = signature(&manifest_path)?;
        manifest_meta = Some((manifest_path.clone(), sig.clone()));
        let key = ManifestKey {
            hash: reference.into(),
            count: total,
            signature: sig.clone(),
            kr,
            tracks_minute_backlog: spec.tracks_minute_backlog,
        };
        loaded_manifest = Some(manifests.get_or_load(key, || {
            let bytes = read_file(&manifest_path, MANIFEST_CAP)?;
            if hash(&bytes) != reference {
                return Err(Failure("invalid", "manifest_hash_mismatch"));
            }
            let (task_count, minutes) = manifest_count(&bytes, kr, spec.tracks_minute_backlog)?;
            if task_count as u64 != total {
                return Err(invalid());
            }
            Ok(Manifest {
                hash: reference.into(),
                count: task_count,
                signature: sig,
                kr,
                tracks_minute_backlog: spec.tracks_minute_backlog,
                _charge: Charge::reserve(256 + minutes.capacity() * std::mem::size_of::<(String, chrono::NaiveDate)>()
                    + minutes.iter().map(|(key, _)| key.capacity()).sum::<usize>())?,
                minutes,
            })
        })?);
    }
    let mut rows = Vec::new();
    let mut basis_changes = Vec::new();
    let mut interner = RowInterner::default();
    let mut retained_unresolved = 0u64;
    let mut isolated_total = 0u64;
    let mut isolated_truncated = false;
    if kr {
        let coordinates = raw["coordinates"].as_object().ok_or_else(invalid)?;
        if coordinates.len() > ROW_CAP {
            return Err(Failure("too_large", "too_large"));
        }
        let mut carried_keys = BTreeSet::new();
        for (key, value) in coordinates {
            carried_keys.insert((
                value.get("venue").and_then(Value::as_str).unwrap_or("").to_string(),
                value.get("symbol").and_then(Value::as_str).unwrap_or("").to_string(),
                value.get("timeframe").and_then(Value::as_str).unwrap_or("").to_string(),
            ));
            let (row, basis) = coordinate(owner, campaign_id, value, Some(key), &mut interner)?;
            rows.push(row);
            if let Some(basis) = basis { basis_changes.push(basis); }
        }
        if let Some(markers) = raw.get("basis_markers").and_then(Value::as_object) {
            for value in markers.values() {
                let marker_key = (
                    value.get("venue").and_then(Value::as_str).unwrap_or("").to_string(),
                    value.get("symbol").and_then(Value::as_str).unwrap_or("").to_string(),
                    value.get("timeframe").and_then(Value::as_str).unwrap_or("").to_string(),
                );
                if carried_keys.contains(&marker_key) {
                    continue;
                }
                let (row, basis) = coordinate(owner, campaign_id, value, None, &mut interner)?;
                rows.push(row);
                if let Some(basis) = basis { basis_changes.push(basis); }
            }
        }
    } else {
        let isolated = raw["isolated"].as_object().ok_or_else(invalid)?;
        // A long OFF/ON backlog can leave more retired coordinates than one
        // supported campaign. The observation summary reads a bounded prefix
        // and reports the real total; the checkpoint itself is never rewritten.
        isolated_total = isolated.len() as u64;
        isolated_truncated = isolated.len() > task_cap;
        let mut states: BTreeMap<String, &Value> = BTreeMap::new();
        for (key, value) in isolated.iter().take(task_cap) {
            let s = &value["state"];
            let leg = &value["leg"];
            if leg["symbol"]["symbol"] != s["symbol"]
                || leg["period"] != s["timeframe"]
                || leg["bucket_id"] != s["bucket_id"]
            {
                return Err(Failure("invalid", "invalid_source"));
            }
            if ![
                "complete_ls",
                "complete_kis",
                "no_trade_proved",
                "not_expected",
                "target_removed",
            ]
            .contains(&string(s, "coverage_state")?)
            {
                retained_unresolved += 1;
            }
            states.insert(key.clone(), s);
        }
        if (!isolated_truncated && retained_unresolved != unresolved)
            || (isolated_truncated && retained_unresolved > unresolved)
        {
            return Err(invalid());
        }
        if !raw["inflight"].is_null() {
            let i = &raw["inflight"];
            let s = &i["state"];
            let key = match i["leg"]["security_key"].as_str() {
                Some(security_key) => {
                    security_key
                        .parse::<crate::us_ticker_identity::UsSecurityKey>()
                        .map_err(|_| Failure("invalid", "invalid_source"))?;
                    format!(
                        "us:regular:{}:{security_key}:{}:{}",
                        string(s, "symbol")?,
                        string(s, "timeframe")?,
                        string(s, "bucket_id")?
                    )
                }
                None => format!(
                    "us:regular:{}:{}:{}",
                    string(s, "symbol")?,
                    string(s, "timeframe")?,
                    string(s, "bucket_id")?
                ),
            };
            if i["leg"]["symbol"]["symbol"] != s["symbol"]
                || i["leg"]["period"] != s["timeframe"]
                || i["leg"]["bucket_id"] != s["bucket_id"]
            {
                return Err(Failure("invalid", "invalid_source"));
            }
            states.insert(key, s);
        }
        for (key, value) in states {
            let (row, basis) = coordinate(owner, campaign_id, value, Some(&key), &mut interner)?;
            rows.push(row);
            if let Some(basis) = basis { basis_changes.push(basis); }
        }
    }
    let mut summary = base(owner);
    let mut issue_counts: BTreeMap<&str, u64> = BTreeMap::new();
    let mut issue_counts_by_timeframe: BTreeMap<&str, BTreeMap<&str, u64>> = BTreeMap::new();
    interner.finish();
    for row in &rows {
        let filter = |key: &str| row.filter(&interner, key);
        if filter("held") == Some("true") {
            let kind = filter("issue_kind").expect("coordinate kind");
            let timeframe = filter("timeframe").expect("coordinate timeframe");
            *issue_counts.entry(kind).or_default() += 1;
            *issue_counts_by_timeframe
                .entry(timeframe)
                .or_default()
                .entry(kind)
                .or_default() += 1;
        }
    }
    summary["issue_counts"] = json!(issue_counts);
    summary["issue_counts_by_timeframe"] = json!(issue_counts_by_timeframe);
    let mut started_at = optional_time(raw.get("started_at"))?;
    if !kr {
        // BT-UI-12: a resumed US checkpoint previously overwrote `started_at`
        // with the current slice start. The frozen campaign instant is the
        // honest cumulative window; malformed `started_at` already failed above.
        if let Some(frozen_at) = raw
            .get("denominator")
            .and_then(|d| d.get("frozen_at"))
            .and_then(Value::as_str)
            .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
            .map(|at| at.with_timezone(&Utc))
        {
            let reported = started_at
                .as_str()
                .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
                .map(|at| at.with_timezone(&Utc));
            if reported.is_none_or(|reported| frozen_at < reported) {
                started_at = json!(
                    frozen_at.to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
                );
            }
        }
    }
    summary["started_at"] = started_at;
    summary["finished_at"] = optional_time(raw.get("finished_at"))?;
    summary["retry_pending"] = if kr {
        match raw.get("retry_pending") {
            None | Some(Value::Null) => Value::Null,
            Some(Value::Bool(v)) => json!(v),
            _ => return Err(invalid()),
        }
    } else {
        Value::Null
    };
    summary["breaker_retry_count"] = if kr {
        match raw.get("breaker_retry_count") {
            None | Some(Value::Null) => json!(0),
            Some(v) => json!(v.as_u64().ok_or_else(invalid)?),
        }
    } else {
        Value::Null
    };
    summary["breaker_next_retry_at"] = if kr {
        optional_time(raw.get("breaker_next_retry_at"))?
    } else {
        Value::Null
    };
    summary["requeued_provisional_count"] = if kr {
        match raw.get("requeued_provisional_count") {
            None | Some(Value::Null) => json!(0),
            Some(v) => json!(v.as_u64().ok_or_else(invalid)?),
        }
    } else {
        Value::Null
    };
    summary["stopped_reason"] = raw.get("stopped_reason").cloned().unwrap_or(Value::Null);
    summary["source_updated_at"] = updated;
    summary["campaign_id"] = json!(campaign_id);
    if !kr {
        summary["superseded_count"] = raw.get("superseded_count").cloned().unwrap_or(json!(0));
        let superseded: Option<crate::us_candle_store::CampaignSupersession> =
            serde_json::from_value(raw.get("last_superseded").cloned().unwrap_or(Value::Null))
                .map_err(|_| invalid())?;
        summary["last_superseded"] = json!(superseded);
    }
    summary["target"] = json!({"target_date":target,"boundary_plans":if kr{&raw["boundary_plans"]}else{&raw["boundary_plan"]}});
    summary["denominator"] = raw["denominator"].clone();
    summary["frozen_work_ref"] = json!(reference);
    summary["total"] = if no_manifest {
        Value::Null
    } else {
        json!(total)
    };
    summary["processed_count"] = json!(processed);
    summary["done"] = json!(done);
    summary["execution_settled"] = json!(execution);
    summary["reported_coverage_complete"] = json!(reported);
    summary["blocker_count"] = json!(blocked);
    summary["retained_coordinate_count"] = json!(rows.len());
    summary[if kr {
        "unresolved_count"
    } else {
        "retained_unresolved_count"
    }] = json!(if kr { unresolved } else { retained_unresolved });
    if !kr {
        // Truncation is explicit: the summary is a bounded observation view,
        // not the ledger. `unresolved_count` keeps the real isolated total.
        summary["isolated_total_count"] = json!(isolated_total);
        summary["isolated_truncated"] = json!(isolated_truncated);
        summary["unresolved_count"] = json!(unresolved);
    }
    summary["processing_rate_percent"] = if no_manifest {
        Value::Null
    } else {
        rate(processed, total)
    };
    summary["coverage_rate_percent"] = if no_manifest {
        Value::Null
    } else {
        rate(complete, total)
    };
    let closed_day_complete = closed_day_skip
        && reported
        && execution
        && done == 0
        && processed == 0
        && complete == 0
        && blocked == 0
        && unresolved == 0;
    summary["coverage_complete"] =
        json!(reported && ((total > 0 && blocked == 0) || closed_day_complete));
    summary["coverage_state"] = json!(if blocked > 0 {
        "blocked"
    } else if total == 0 && !closed_day_complete {
        "empty"
    } else if reported {
        "reported_complete"
    } else {
        "reported_incomplete"
    });
    let calendar_wait = if kr {
        serde_json::from_value::<BTreeMap<String, crate::candle_store::CalendarWait>>(
            raw.get("calendar_wait")
                .cloned()
                .unwrap_or_else(|| json!({})),
        )
        .map_err(|_| invalid())?
    } else {
        BTreeMap::new()
    };
    if kr {
        summary["calendar_wait"] = json!(calendar_wait);
    }
    summary["reason"] = if calendar_wait.values().any(|wait| wait.open_days >= 1) {
        json!("calendar_wait_stalled")
    } else if blocked > 0 {
        json!("campaign_scope_blocked")
    } else {
        Value::Null
    };
    let statuses = crate::candle_store::basis_reimport::status_snapshot(root);
    for basis in &mut basis_changes {
        basis.auto_reimport = statuses
            .get(&(
                basis.market.clone(),
                basis.venue.clone(),
                basis.symbol.clone(),
                basis.period.clone(),
            ))
            .map(|status| (*status).to_string());
    }
    let mut block = Block::new_with_basis(summary, rows, basis_changes, format!("{owner}-{generation}"), interner)?;
    if spec.tracks_minute_backlog {
        if let Some(manifest) = loaded_manifest.as_ref() {
            Arc::get_mut(&mut block).expect("new snapshot").minute_work =
                Some(MinuteWork::project(&raw, &manifest.minutes));
        }
    }
    let checkpoint_after = FileStamp::read(&path);
    let queue_after = FileStamp::read(&queue_json_path(root));
    let verified_unix = file_stamp_now_unix_secs(root);
    let stamps = match manifest_meta {
        Some((manifest_path, manifest_sig))
            if checkpoint_before.is_present()
                && checkpoint_before == checkpoint_after
                && queue_before.is_present()
                && queue_before == queue_after
                && !checkpoint_after.racy(verified_unix)
                && !queue_after.racy(verified_unix) =>
        {
            let manifest_stamp = FileStamp::read(&manifest_path);
            let manifest_stable = signature(&manifest_path).ok().as_ref() == Some(&manifest_sig);
            if manifest_stamp.is_present()
                && !manifest_stamp.racy(verified_unix)
                && manifest_stable
            {
                Some(CampaignStamps {
                    checkpoint_path: Some(path.clone()),
                    checkpoint: checkpoint_after,
                    manifest_path: Some(manifest_path),
                    manifest: Some(manifest_sig),
                    manifest_stamp,
                    queue: queue_after,
                })
            } else {
                None
            }
        }
        _ => None,
    };
    Ok((block, stamps))
}

const FULL_VERIFY_REUSE_WINDOW: Duration = Duration::from_secs(60);

/// Regular-file metadata stamp used only to skip re-reading unchanged campaign
/// sources. Symlinks and non-regular entries are never trusted. The racy guard
/// rejects stamps written within one second of the verification instant.
#[derive(Clone, Debug, PartialEq, Eq)]
enum FileStamp {
    Missing,
    NotRegular,
    Present {
        len: u64,
        modified: std::time::SystemTime,
        #[cfg(unix)]
        inode: (u64, u64),
        #[cfg(unix)]
        changed: (i64, i64),
    },
}

impl FileStamp {
    fn read(path: &Path) -> Self {
        #[cfg(unix)]
        use std::os::unix::fs::MetadataExt;
        let metadata = match std::fs::symlink_metadata(path) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Self::Missing;
            }
            Err(_) => return Self::NotRegular,
        };
        if !metadata.file_type().is_file() {
            return Self::NotRegular;
        }
        let Ok(modified) = metadata.modified() else {
            return Self::NotRegular;
        };
        Self::Present {
            len: metadata.len(),
            modified,
            #[cfg(unix)]
            inode: (metadata.dev(), metadata.ino()),
            #[cfg(unix)]
            changed: (metadata.ctime(), metadata.ctime_nsec()),
        }
    }

    fn is_present(&self) -> bool {
        matches!(self, Self::Present { .. })
    }

    fn racy(&self, verified_at: i64) -> bool {
        let Self::Present {
            modified,
            #[cfg(unix)]
            changed,
            ..
        } = self
        else {
            return true;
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

#[cfg(test)]
static TEST_STAMP_NOW_OFFSETS: LazyLock<Mutex<BTreeMap<String, i64>>> =
    LazyLock::new(|| Mutex::new(BTreeMap::new()));

fn stamp_root_key(root: &str) -> String {
    std::fs::canonicalize(root)
        .map(|path| path.to_string_lossy().into_owned())
        .unwrap_or_else(|_| root.to_owned())
}

fn file_stamp_now_unix_secs(root: &str) -> i64 {
    #[cfg(not(test))]
    let _ = root;
    let real = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    #[cfg(test)]
    let real = real
        + TEST_STAMP_NOW_OFFSETS
            .lock()
            .ok()
            .and_then(|map| map.get(&stamp_root_key(root)).copied())
            .unwrap_or(0);
    real
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct CampaignStamps {
    checkpoint_path: Option<PathBuf>,
    checkpoint: FileStamp,
    manifest_path: Option<PathBuf>,
    manifest: Option<ManifestSignature>,
    manifest_stamp: FileStamp,
    queue: FileStamp,
}

impl CampaignStamps {
    fn matches_current(&self, root: &str, verified_unix: i64) -> bool {
        // All three sources must be present, equal and non-racy.
        if !self.checkpoint.is_present()
            || !self.manifest_stamp.is_present()
            || !self.queue.is_present()
        {
            return false;
        }
        if self.checkpoint.racy(verified_unix)
            || self.manifest_stamp.racy(verified_unix)
            || self.queue.racy(verified_unix)
        {
            return false;
        }
        let Some(manifest_path) = self.manifest_path.as_ref() else {
            return false;
        };
        let Some(manifest_sig) = self.manifest.as_ref() else {
            return false;
        };
        let Some(checkpoint_path) = self.checkpoint_path.as_ref() else {
            return false;
        };
        FileStamp::read(checkpoint_path) == self.checkpoint
            && FileStamp::read(&queue_json_path(root)) == self.queue
            && FileStamp::read(manifest_path) == self.manifest_stamp
            && signature(manifest_path).ok().as_ref() == Some(manifest_sig)
    }
}


struct Cached {
    block: Option<Arc<Block>>,
    failure: Option<Failure>,
    /// Refresh time of the currently served `block`; a failed refresh keeps
    /// the old block and this timestamp so its age is never reset.
    block_refreshed: Option<Instant>,
    /// Verified source stamps for campaign owners. `None` means the next
    /// refresh must do a full parse (changed, racy, missing, or ectl).
    stamps: Option<CampaignStamps>,
    /// Time of the last full campaign parse; unchanged source reuse expires
    /// after `FULL_VERIFY_REUSE_WINDOW`.
    last_full_verified: Option<Instant>,
}
#[derive(Default)]
struct OwnerRefreshState {
    refreshed: Option<Instant>,
}
#[derive(Default)]
struct CacheState {
    current: BTreeMap<&'static str, Cached>,
    snapshots: VecDeque<Arc<Block>>,
    owners: BTreeMap<&'static str, OwnerRefreshState>,
    /// Set to `true` only after all 4 owners have completed at least one
    /// refresh. Guards against premature `ensure()` short-circuit when only a
    /// subset of owners is loaded (e.g. during cold start).
    populated: bool,
}
impl CacheState {
    fn owner_refreshed(&self, owner: &str) -> Option<Instant> {
        self.owners.get(owner).and_then(|state| state.refreshed)
    }
    fn mark_refreshed(&mut self, owner: &'static str, at: Instant) {
        self.owners.entry(owner).or_default().refreshed = Some(at);
        self.populated = OWNERS
            .iter()
            .all(|owner| self.owner_refreshed(owner).is_some());
    }
    fn stale_owners(&self, now: Instant) -> bool {
        OWNERS.iter().any(|owner| {
            self.owner_refreshed(owner)
                .is_some_and(|at| now.saturating_duration_since(at) >= STALE)
        })
    }
}
/// 테스트 전용 워커 게이트. 실시간 sleep(지연 ms) 대신 워커가 시작했음을 신호로
/// 알리고, 테스트가 열어 줄 때까지 워커를 세워 둔다 — 호출자 마감과 워커 완료의
/// 순서가 스레드 기동 지연·부하와 무관해진다.
#[cfg(test)]
mod owner_spec_tests {
    use super::*;
    #[test]
    fn owner_table_matches_registered_owners_and_invariants() {
        let table: Vec<&str> = OWNER_SPECS.iter().map(|s| s.owner).collect();
        assert_eq!(table, OWNERS.to_vec());
        let kr = owner_spec("kr_incremental").unwrap();
        assert!(kr.is_kr && kr.expected_market == "kr" && !kr.expects_regular_venue);
        assert_eq!(kr.zone, Some("Asia/Seoul"));
        assert_eq!((kr.authority, kr.scope, kr.unit), ("kr_update_checkpoint", "frozen_campaign", "planned_task"));
        assert_eq!((kr.campaign, kr.task_cap, kr.tracks_minute_backlog), (Some("_update.json"), ROW_CAP, false));
        let us = owner_spec("us_incremental").unwrap();
        assert_eq!((us.campaign, us.task_cap, us.tracks_minute_backlog), (Some("_us_update.json"), US_DAILY_TASK_CAP, true));
        let period = owner_spec("us_period_incremental").unwrap();
        assert_eq!((period.campaign, period.task_cap, period.tracks_minute_backlog), (Some("_us_period_update.json"), ROW_CAP, false));
        for spec in [us, period] {
            assert!(!spec.is_kr && spec.expected_market == "us" && spec.expects_regular_venue);
            assert_eq!(spec.zone, Some("America/New_York"));
            assert_eq!((spec.authority, spec.scope, spec.unit), ("us_update_checkpoint", "frozen_run_with_retained_isolation", "planned_leg"));
        }
        let ectl = owner_spec("ectl").unwrap();
        assert!(ectl.campaign.is_none() && ectl.zone.is_none());
        assert_eq!(ectl.evidence_level, "request_state_reported");
        assert_eq!(OWNER_SPECS.iter().filter(|s| s.tracks_minute_backlog).count(), 1);
        assert!(campaign_spec("ectl").is_none() && owner_spec("nope").is_none());
    }
}
#[cfg(test)]
#[derive(Default)]
struct WorkerGate {
    held: std::sync::Mutex<BTreeMap<&'static str, bool>>,
    released: std::sync::Condvar,
    /// 워커가 `workers_started` 를 올린 직후 보내는 신호(permit 저장형).
    started: tokio::sync::Notify,
}
#[cfg(test)]
impl WorkerGate {
    /// 모든 오너 워커를 시작 직후 멈춰 세운다. 반환 가드가 drop 되면(단언 실패로
    /// 되감길 때 포함) 게이트가 열려 blocking 스레드가 남지 않는다.
    fn hold(&self) -> WorkerHold<'_> {
        let mut held = self.held.lock().unwrap();
        for owner in OWNERS {
            held.insert(owner, true);
        }
        WorkerHold {
            gate: self,
            owner: None,
        }
    }
    /// 지정한 오너의 워커만 멈춰 세운다.
    fn hold_owner(&self, owner: &'static str) -> WorkerHold<'_> {
        self.held.lock().unwrap().insert(owner, true);
        WorkerHold {
            gate: self,
            owner: Some(owner),
        }
    }
    fn release_owner(&self, owner: &'static str) {
        self.held.lock().unwrap().insert(owner, false);
        self.released.notify_all();
    }
    fn release_all(&self) {
        let mut held = self.held.lock().unwrap();
        for value in held.values_mut() {
            *value = false;
        }
        drop(held);
        self.released.notify_all();
    }
    fn wait_released(&self, owner: &'static str) {
        let mut held = self.held.lock().unwrap();
        while held.get(owner).copied().unwrap_or(false) {
            held = self.released.wait(held).unwrap();
        }
    }
}
#[cfg(test)]
struct WorkerHold<'a> {
    gate: &'a WorkerGate,
    owner: Option<&'static str>,
}
#[cfg(test)]
impl Drop for WorkerHold<'_> {
    fn drop(&mut self) {
        match self.owner {
            Some(owner) => self.gate.release_owner(owner),
            None => self.gate.release_all(),
        }
    }
}
pub(crate) struct ProjectionCache {
    state: Mutex<CacheState>,
    refresh: BTreeMap<&'static str, Arc<tokio::sync::Mutex<()>>>,
    manifests: ManifestCache,
    notify: tokio::sync::Notify,
    #[cfg(test)]
    test_freshness_now: Mutex<Option<Instant>>,
    #[cfg(test)]
    worker_gate: WorkerGate,
    #[cfg(test)]
    deadline_ms: AtomicUsize,
    #[cfg(test)]
    workers_started: AtomicUsize,
    #[cfg(test)]
    worker_starts: Mutex<BTreeMap<&'static str, usize>>,
}
impl Default for ProjectionCache {
    fn default() -> Self {
        Self {
            state: Mutex::new(CacheState::default()),
            refresh: OWNERS
                .iter()
                .map(|owner| (*owner, Arc::new(tokio::sync::Mutex::new(()))))
                .collect(),
            manifests: ManifestCache::default(),
            notify: tokio::sync::Notify::new(),
            #[cfg(test)]
            test_freshness_now: Mutex::new(None),
            #[cfg(test)]
            worker_gate: WorkerGate::default(),
            #[cfg(test)]
            deadline_ms: AtomicUsize::new(PROJECTION_TIMEOUT.as_millis() as usize),
            #[cfg(test)]
            workers_started: AtomicUsize::new(0),
            #[cfg(test)]
            worker_starts: Mutex::new(BTreeMap::new()),
        }
    }
}
impl ProjectionCache {
    fn freshness_now(&self) -> Instant {
        #[cfg(test)]
        if let Some(now) = *self.test_freshness_now.lock().unwrap() {
            return now;
        }
        Instant::now()
    }
    #[cfg(test)]
    fn worker_starts(&self, owner: &str) -> usize {
        self.worker_starts
            .lock()
            .unwrap()
            .get(owner)
            .copied()
            .unwrap_or(0)
    }
    #[cfg(test)]
    fn owner_permit(&self, owner: &'static str) -> Arc<tokio::sync::Mutex<()>> {
        self.refresh
            .get(owner)
            .expect("registered owner permit")
            .clone()
    }
    #[cfg(test)]
    async fn wait_owner_idle(&self, owner: &'static str) {
        let permit = self.owner_permit(owner).lock_owned().await;
        drop(permit);
    }
    #[cfg(test)]
    async fn wait_all_owners_idle(&self) {
        for owner in OWNERS {
            self.wait_owner_idle(owner).await;
        }
    }
    #[cfg(test)]
    async fn wait_workers_started(&self, expected: usize) {
        loop {
            let started = self.worker_gate.started.notified();
            tokio::pin!(started);
            started.as_mut().enable();
            if self.workers_started.load(Ordering::SeqCst) >= expected {
                break;
            }
            started.await;
        }
    }
    #[cfg(test)]
    async fn wait_owner_started(&self, owner: &'static str, expected: usize) {
        loop {
            let started = self.worker_gate.started.notified();
            tokio::pin!(started);
            started.as_mut().enable();
            if self.worker_starts(owner) >= expected {
                break;
            }
            started.await;
        }
    }
    #[cfg(test)]
    fn reset_owner_refreshed(&self) {
        let mut cache = self.state.lock().unwrap();
        for owner in OWNERS {
            cache.owners.entry(owner).or_default().refreshed = None;
        }
    }

    fn spawn_due_refreshes(self: &Arc<Self>, engine: &Arc<EngineState>) {
        let now = self.freshness_now();
        let due: Vec<&'static str> = {
            let cache = self.state.lock().unwrap();
            OWNERS
                .iter()
                .copied()
                .filter(|owner| {
                    cache
                        .owner_refreshed(owner)
                        .is_none_or(|at| now.saturating_duration_since(at) >= REFRESH)
                })
                .collect()
        };
        for owner in due {
            let Some(permit) = self.refresh.get(owner) else {
                continue;
            };
            let Ok(permit) = permit.clone().try_lock_owned() else {
                continue;
            };
            let this = self.clone();
            let engine = engine.clone();
            tokio::task::spawn_blocking(move || this.run_owner_refresh(owner, permit, engine));
        }
    }
    fn run_owner_refresh(
        self: Arc<Self>,
        owner: &'static str,
        permit: tokio::sync::OwnedMutexGuard<()>,
        engine: Arc<EngineState>,
    ) {
        let _permit = permit;
        #[cfg(test)]
        {
            self.workers_started.fetch_add(1, Ordering::SeqCst);
            *self.worker_starts.lock().unwrap().entry(owner).or_default() += 1;
            self.worker_gate.started.notify_waiters();
            self.worker_gate.wait_released(owner);
        }
        // Parsing/hashing stays off the async executor. The state lock is
        // released during I/O so cached pages remain serviceable.
        {
            let mut cache = self.state.lock().unwrap();
            // Reclaim expired cursor generations before reserving the next snapshot.
            cache.snapshots.retain(|block| block.retained());
        }
        // Campaign owners with unchanged, non-racy source stamps verified less
        // than 60 s ago skip the full multi-megabyte parse. ectl always rebuilds
        // from its in-memory ledger (no reusable file witness).
        if campaign_spec(owner).is_some() {
            let reuse = {
                let cache = self.state.lock().unwrap();
                cache.current.get(owner).and_then(|cached| {
                    if cached.block.is_some() && cached.failure.is_none() {
                        let last = cached.last_full_verified?;
                        if self.freshness_now().saturating_duration_since(last)
                            < FULL_VERIFY_REUSE_WINDOW
                        {
                            cached.stamps.clone()
                        } else {
                            None
                        }
                    } else {
                        None
                    }
                })
            };
            if let Some(stamps) = reuse {
                let verified_unix = file_stamp_now_unix_secs(&engine.data_root);
                if stamps.matches_current(&engine.data_root, verified_unix) {
                    let refreshed_at = self.freshness_now();
                    let mut cache = self.state.lock().unwrap();
                    if let Some(cached) = cache.current.get_mut(owner) {
                        cached.block_refreshed = Some(refreshed_at);
                    }
                    cache.mark_refreshed(owner, refreshed_at);
                    drop(cache);
                    self.notify.notify_waiters();
                    return;
                }
            }
        }
        // Each owner refreshes independently. If the budget is exhausted, the
        // owner's superseded block (not pinned by a cursor) is released and the
        // build is retried once.
        let result = build_with_release(
            || {
                if owner == "ectl" {
                    ectl(&engine.candle_ingestion).map(|block| (block, None))
                } else {
                    campaign_with_stamps(&engine.data_root, owner, &self.manifests)
                }
            },
            |failure: &Failure| failure.1 == "snapshot_memory_limit",
            || {
                let mut cache = self.state.lock().unwrap();
                cache.snapshots.retain(|block| block.retained());
                cache
                    .current
                    .get_mut(owner)
                    .and_then(|cached| {
                        // A block another holder still references would free
                        // nothing, so only sole-owned unpinned ones go.
                        let pinned = cached.block.as_ref().is_some_and(|b| {
                            Arc::strong_count(b) > 1
                                || b.acquired.lock().unwrap().is_some()
                        });
                        if pinned { None } else { cached.block.take() }
                    })
                    .is_some()
            },
        );
        let refreshed_at = self.freshness_now();
        // Publish this owner's snapshot immediately; other owners keep building.
        let mut cache = self.state.lock().unwrap();
        cache.snapshots.retain(|b| b.retained());
        match result {
            Ok((block, stamps)) => {
                let full_verified = stamps.is_some().then_some(refreshed_at);
                if let Some(old) = cache.current.remove(owner).and_then(|c| c.block) {
                    if old.retained() && old.acquired.lock().unwrap().is_some() {
                        cache.snapshots.push_back(old);
                    }
                }
                cache.current.insert(
                    owner,
                    Cached {
                        block: Some(block),
                        failure: None,
                        block_refreshed: Some(refreshed_at),
                        stamps,
                        last_full_verified: full_verified,
                    },
                );
            }
            Err(failure) => {
                let previous = cache.current.remove(owner);
                let (old, block_refreshed) = previous
                    .map(|cached| (cached.block, cached.block_refreshed))
                    .unwrap_or((None, None));
                cache.current.insert(
                    owner,
                    Cached {
                        block: old,
                        failure: Some(failure),
                        block_refreshed,
                        stamps: None,
                        last_full_verified: None,
                    },
                );
            }
        }
        cache.mark_refreshed(owner, refreshed_at);
        drop(cache);
        self.notify.notify_waiters();
    }

    async fn ensure(self: &Arc<Self>, engine: Arc<EngineState>) -> Result<()> {
        #[cfg(not(test))]
        let deadline_duration = PROJECTION_TIMEOUT;
        #[cfg(test)]
        let deadline_duration =
            Duration::from_millis(self.deadline_ms.load(Ordering::SeqCst) as u64);
        let started_at = tokio::time::Instant::now();
        let projection_deadline = started_at + deadline_duration;
        let stale_deadline = started_at + STALE_WAIT.min(deadline_duration);
        self.spawn_due_refreshes(&engine);
        loop {
            let notified = self.notify.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            let now = self.freshness_now();
            let (has_cache, populated, stale) = {
                let cache = self.state.lock().unwrap();
                (
                    cache.populated && !cache.current.is_empty(),
                    cache.populated,
                    cache.stale_owners(now),
                )
            };
            if populated && has_cache {
                if !stale {
                    return Ok(());
                }
                // After idle the cache can be hours old, or one slow owner can
                // lag past STALE while its peers keep refreshing. Wait for all
                // stale owners within the bounded window, then keep serving the
                // cached snapshot instead of failing.
                let remaining =
                    stale_deadline.saturating_duration_since(tokio::time::Instant::now());
                if remaining.is_zero()
                    || tokio::time::timeout(remaining, notified).await.is_err()
                {
                    return Ok(());
                }
                continue;
            }
            // Cold start: all 4 owners must complete at least once before
            // callers can be served.
            let remaining =
                projection_deadline.saturating_duration_since(tokio::time::Instant::now());
            if remaining.is_zero()
                || tokio::time::timeout(remaining, notified).await.is_err()
            {
                return Err(Failure("unavailable", "projection_timeout"));
            }
        }
    }
    /// Non-blocking startup warmup: populates all owners and the immutable
    /// manifest cache via the same single-flight path so the first summary or
    /// coordinates request after restart does not pay a cold multi-owner build.
    pub(crate) async fn warmup(self: &Arc<Self>, engine: Arc<EngineState>) {
        if let Err(failure) = self.ensure(engine).await {
            tracing::warn!(
                availability = failure.0,
                code = failure.1,
                "ingestion observability startup warmup finished without cached summary"
            );
        }
    }
    /// Lightweight freshness keeper for the production process only. It never
    /// builds directly; every tick goes through the same per-owner due/permit
    /// path so tests using `ProjectionCache::default()` keep manual control.
    pub(crate) fn spawn_background_refresh(self: &Arc<Self>, engine: Arc<EngineState>) {
        let cache = self.clone();
        tokio::spawn(async move {
            loop {
                if crate::candle_store::collection_gate::is_shutting_down(&engine.data_root) {
                    break;
                }
                cache.spawn_due_refreshes(&engine);
                tokio::select! {
                    _ = crate::candle_store::collection_gate::wait_for_shutdown(&engine.data_root) => break,
                    _ = tokio::time::sleep(Duration::from_secs(10)) => {}
                }
            }
        });
    }
    fn summary(&self) -> Result<Value> {
        let freshness_now = self.freshness_now();
        let cache = self.state.lock().unwrap();
        if cache.current.is_empty() {
            return Err(Failure("unavailable", "projection_unavailable"));
        }
        if cache.current.values().all(|c| c.block.is_none()) {
            return Err(Failure("unavailable", "projection_unavailable"));
        }
        let mut obs = json!({"schema_version":1,"served_at":now()});
        for owner in OWNERS {
            obs[owner] = match cache.current.get(owner) {
                Some(Cached {
                    block: Some(block),
                    failure,
                    block_refreshed,
                    ..
                }) => match block_refreshed {
                    Some(at) => block.summary_with_age(
                        *failure,
                        freshness_now.saturating_duration_since(*at),
                    ),
                    None => block.summary(*failure),
                },
                Some(Cached {
                    failure: Some(failure),
                    ..
                }) => unavailable(owner, *failure),
                _ => unavailable(owner, Failure("unavailable", "projection_unavailable")),
            };
        }
        let mut basis_items: Vec<Value> = cache
            .current
            .iter()
            .filter_map(|(owner, cached)| {
                (!owner.starts_with("ectl")).then(|| {
                    cached
                        .block
                        .as_ref()
                        .map(|block| block.basis_changes.iter().cloned().collect::<Vec<_>>())
                        .unwrap_or_default()
                })
            })
            .flatten()
            .collect();
        basis_items.sort_by(|left, right| {
            (
                left["market"].as_str().unwrap_or(""),
                left["venue"].as_str().unwrap_or(""),
                left["symbol"].as_str().unwrap_or(""),
                left["period"].as_str().unwrap_or(""),
            )
                .cmp(&(
                    right["market"].as_str().unwrap_or(""),
                    right["venue"].as_str().unwrap_or(""),
                    right["symbol"].as_str().unwrap_or(""),
                    right["period"].as_str().unwrap_or(""),
                ))
        });
        basis_items.dedup_by(|left, right| {
            (
                left["market"].as_str(),
                left["venue"].as_str(),
                left["symbol"].as_str(),
                left["period"].as_str(),
            ) == (
                right["market"].as_str(),
                right["venue"].as_str(),
                right["symbol"].as_str(),
                right["period"].as_str(),
            )
        });
        let basis_total = basis_items.len();
        basis_items.truncate(100);
        let result = json!({
            "schema_version":3,
            "ingestion_observability":obs,
            "basis_changes":{
                "schema_version":1,
                "total":basis_total,
                "truncated":basis_total > basis_items.len(),
                "items":basis_items,
            }
        });
        if result.to_string().len() > SUMMARY_CAP {
            return Err(Failure("too_large", "summary_too_large"));
        }
        Ok(result)
    }
}

/// Additive self-check thresholds. These never gate a product decision.
const CHECKPOINT_WARN_BYTES: u64 = 50 * 1024 * 1024;
const ISOLATED_WARN_COUNT: u64 = 1_000;
const WF1_PAGE_READS_WARN: u64 = 3;
const SELF_CHECK_CHECKPOINTS: [&str; 3] =
    ["_us_update.json", "_update.json", "_us_period_update.json"];

/// Metadata-only sizes. Reading a whole checkpoint here would add the very IO
/// pressure this check exists to expose, so only `stat` lengths are used.
fn checkpoint_bytes(data_root: &str) -> BTreeMap<String, u64> {
    let store = Path::new(data_root).join("candle-store");
    SELF_CHECK_CHECKPOINTS
        .into_iter()
        .map(|name| {
            let bytes = std::fs::metadata(store.join(name))
                .map(|metadata| metadata.len())
                .unwrap_or(0);
            (name.to_owned(), bytes)
        })
        .collect()
}

/// Reuse the isolated totals already projected into the owner summaries; no
/// extra disk read and no second interpretation of the checkpoint.
fn isolated_counts(summary: &Value) -> BTreeMap<String, u64> {
    ["us_incremental", "us_period_incremental"]
        .into_iter()
        .map(|owner| {
            let item = &summary["ingestion_observability"][owner];
            let count = item["isolated_total_count"]
                .as_u64()
                .or_else(|| item["unresolved_count"].as_u64())
                .unwrap_or(0);
            (owner.to_owned(), count)
        })
        .collect()
}

/// Truly unresolved coordinates only (completed retained diagnostics excluded).
fn isolated_unresolved_counts(summary: &Value) -> BTreeMap<String, u64> {
    ["us_incremental", "us_period_incremental"]
        .into_iter()
        .map(|owner| {
            let item = &summary["ingestion_observability"][owner];
            let count = item["unresolved_count"].as_u64().unwrap_or(0);
            (owner.to_owned(), count)
        })
        .collect()
}

fn self_check_warnings(
    checkpoints: &BTreeMap<String, u64>,
    isolated: &BTreeMap<String, u64>,
    wf1: crate::series_ledger_store::writer::Wf1MetricsSnapshot,
) -> Vec<String> {
    let mut warnings = Vec::new();
    for (name, bytes) in checkpoints {
        if *bytes > CHECKPOINT_WARN_BYTES {
            warnings.push(format!("checkpoint_size_exceeded:{name}"));
        }
    }
    for (owner, count) in isolated {
        if *count > ISOLATED_WARN_COUNT {
            warnings.push(format!("isolated_count_exceeded:{owner}"));
        }
    }
    if wf1.last_initial_metadata_page_reads > WF1_PAGE_READS_WARN {
        warnings.push("wf1_metadata_page_reads_exceeded".into());
    }
    warnings
}

pub(crate) fn self_check(data_root: &str, summary: &Value) -> Value {
    let checkpoints = checkpoint_bytes(data_root);
    let retained = isolated_counts(summary);
    let unresolved = isolated_unresolved_counts(summary);
    let wf1 = crate::series_ledger_store::writer::wf1_metrics_snapshot();
    let warnings = self_check_warnings(&checkpoints, &unresolved, wf1);
    json!({
        "checkpoint_bytes": checkpoints,
        "isolated_counts": &retained,
        "isolated_retained_counts": retained,
        "isolated_unresolved_counts": unresolved,
        "wf1_commits_total": wf1.commits_total,
        "last_initial_metadata_page_reads": wf1.last_initial_metadata_page_reads,
        "max_initial_metadata_page_reads": wf1.max_initial_metadata_page_reads,
        "warnings": warnings,
    })
}

/// BT #160: append KR backfill basis holds to the #150 list, preferring an
/// existing update-checkpoint item for the same coordinate.
fn merge_backfill_basis_changes(root: &str, summary: &mut Value) {
    let changes = crate::basis_change::load_backfill_changes(root);
    if changes.is_empty() {
        return;
    }
    let prior_total = summary
        .pointer("/basis_changes/total")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let Some(items) = summary
        .pointer_mut("/basis_changes/items")
        .and_then(Value::as_array_mut)
    else {
        return;
    };
    let mut seen: BTreeSet<(String, String, String, String)> = items
        .iter()
        .map(|item| {
            (
                item["market"].as_str().unwrap_or("").to_string(),
                item["venue"].as_str().unwrap_or("").to_string(),
                item["symbol"].as_str().unwrap_or("").to_string(),
                item["period"].as_str().unwrap_or("").to_string(),
            )
        })
        .collect();
    let mut added = 0u64;
    for change in changes {
        let key = (
            change.market.clone(),
            change.venue.clone(),
            change.symbol.clone(),
            change.period.clone(),
        );
        if seen.insert(key) {
            items.push(basis_item(&change));
            added += 1;
        }
    }
    if added == 0 {
        return;
    }
    items.sort_by(|left, right| {
        (
            left["market"].as_str().unwrap_or(""),
            left["venue"].as_str().unwrap_or(""),
            left["symbol"].as_str().unwrap_or(""),
            left["period"].as_str().unwrap_or(""),
        )
            .cmp(&(
                right["market"].as_str().unwrap_or(""),
                right["venue"].as_str().unwrap_or(""),
                right["symbol"].as_str().unwrap_or(""),
                right["period"].as_str().unwrap_or(""),
            ))
    });
    if items.len() > 100 {
        items.truncate(100);
    }
    let item_len = items.len() as u64;
    let total = prior_total.saturating_add(added);
    let truncated = total > item_len;
    summary["basis_changes"]["total"] = json!(total);
    summary["basis_changes"]["truncated"] = json!(truncated);
}

pub async fn summary_handler(
    State(engine): State<Arc<EngineState>>,
) -> std::result::Result<Json<Value>, (StatusCode, Json<Value>)> {
    let cache = engine.candle_ingestion.observations.clone();
    cache.ensure(engine.clone()).await.map_err(Failure::response)?;
    let mut summary=cache.summary().map_err(Failure::response)?;
    merge_backfill_basis_changes(&engine.data_root, &mut summary);
    if crate::candle_store::basis_reimport::queue_unreadable(&engine.data_root) {
        summary["basis_changes"]["error"] = json!("basis_reimport_queue_unreadable");
    }
    let blocks: Vec<_> = cache.state.lock().unwrap().current.iter()
        .filter_map(|(owner, current)| current.block.clone().map(|block| (*owner, block))).collect();
    let mut visibility = crate::candle_trash::ObservationFilter::new(&engine.data_root);
    for (owner, block) in blocks {
        let mut excluded=0;
        let mut visible_issues: BTreeMap<String, u64> = BTreeMap::new();
        let mut visible_by_timeframe: BTreeMap<String, BTreeMap<String, u64>> = BTreeMap::new();
        for row in block.rows.iter() {
            let is_held = row.filter(&block.table, "held") == Some("true");
            let filter = |name: &str| row.filter(&block.table, name).map(str::to_string);
            if !visibility.visible(&Value::Null).map_err(|_| Failure("unavailable","collection_visibility_unavailable").response())? { excluded+=1; }
            else if is_held {
                // The held filters carry the same issue_kind/timeframe the row body encodes.
                let kind = filter("issue_kind").unwrap_or_else(|| "other".into());
                *visible_issues.entry(kind.clone()).or_default() += 1;
                *visible_by_timeframe.entry(filter("timeframe").unwrap_or_default()).or_default().entry(kind).or_default() += 1;
            }
        }
        if excluded>0 {
            let item=&mut summary["ingestion_observability"][owner];
            // Frozen run totals remain useful historical facts. They must not
            // become completion rates for today's different target membership.
            item["recorded_totals"]=json!({"total":item["total"],"processed_count":item["processed_count"],"processing_rate_percent":item["processing_rate_percent"]});
            for field in ["total","processed_count","blocker_count","processing_rate_percent","coverage_rate_percent","coverage_counts","state_counts","issue_counts","issue_counts_by_timeframe"] { item[field]=Value::Null; }
            if owner != "ectl" {
                item["issue_counts"]=json!(visible_issues);
                item["issue_counts_by_timeframe"]=json!(visible_by_timeframe);
            }
            item["coverage_complete"]=json!(false); item["coverage_state"]=json!("unavailable");
            item["reason"]=json!("collection_targets_filtered"); item["excluded_count"]=json!(excluded);
        }
    }
    if let Some(items) = summary["basis_changes"]["items"].as_array().cloned() {
        let mut visible = Vec::with_capacity(items.len());
        for item in items {
            let row = json!({
                "asset":"equity",
                "market":item["market"],
                "venue":item["venue"],
                "symbol":item["symbol"],
                "timeframe":item["period"],
            });
            if visibility.visible(&row).map_err(|_| Failure("unavailable","collection_visibility_unavailable").response())? {
                visible.push(item);
            } else if let Some(total) = summary["basis_changes"]["total"].as_u64() {
                summary["basis_changes"]["total"] = json!(total.saturating_sub(1));
            }
        }
        summary["basis_changes"]["items"] = json!(visible);
    }
    let minute_owner = OWNER_SPECS.iter().find(|s| s.tracks_minute_backlog).expect("minute owner").owner;
    let minute_block = cache.state.lock().unwrap().current.get(minute_owner)
        .and_then(|current| current.block.clone());
    if let Some(work) = minute_block.as_ref().and_then(|block| block.minute_work.as_ref()) {
        let keys = crate::us_candle_store::minute_health(&engine).await;
        let overhead = minute_config("US_MINUTE_OVERHEAD_FACTOR", 1.15, 1.0, f64::MAX);
        let threshold = minute_config("US_MINUTE_EVICTION_RISK_THRESHOLD", 0.75, f64::EPSILON, 1.0);
        summary["ingestion_observability"][minute_owner]["minute_backlog"] =
            work.summary(Utc::now(), keys, overhead, threshold);
    }
    // Additive: schema_version and every ingestion_observability[owner] field
    // stay byte-for-byte compatible for existing Go/frontend consumers.
    summary["self_check"] = self_check(&engine.data_root, &summary);
    summary["auto_basis_reimport_maintenance"] =
        crate::candle_store::basis_reimport::maintenance_status(&engine.data_root);
    Ok(Json(summary))
}

pub async fn summary_http_handler(
    State(engine): State<Arc<EngineState>>,
    RawQuery(query): RawQuery,
) -> std::result::Result<Json<Value>, (StatusCode, Json<Value>)> {
    if query.is_some_and(|q| !q.is_empty()) {
        return Err(Failure("invalid", "invalid_query").response());
    }
    summary_handler(State(engine)).await
}

#[derive(Clone, Debug)]
struct PageQuery {
    owner: String,
    limit: usize,
    snapshot: Option<String>,
    cursor: Option<String>,
    filters: BTreeMap<String, String>,
}
impl PageQuery {
    fn parse(raw: Option<&str>, coordinates: bool) -> Result<Self> {
        let raw = raw.unwrap_or("");
        if raw.len() > 16_384 {
            return Err(Failure("invalid", "invalid_query"));
        }
        let url = reqwest::Url::parse(&format!("http://projection.invalid/?{raw}"))
            .map_err(|_| Failure("invalid", "invalid_query"))?;
        let mut pairs = BTreeMap::new();
        for (key, value) in url.query_pairs() {
            if pairs.insert(key.into_owned(), value.into_owned()).is_some() {
                return Err(Failure("invalid", "invalid_query"));
            }
        }
        let owner = if coordinates {
            pairs
                .remove("owner")
                .filter(|v| campaign_spec(v).is_some())
                .ok_or(Failure("invalid", "invalid_query"))?
        } else {
            "ectl".into()
        };
        let limit = match pairs.remove("limit") {
            None => 100,
            Some(s) => {
                if !s.bytes().all(|b| b.is_ascii_digit()) {
                    return Err(Failure("invalid", "invalid_query"));
                }
                s.parse::<usize>()
                    .map_err(|_| Failure("invalid", "invalid_query"))?
            }
        };
        if !(1..=200).contains(&limit) {
            return Err(Failure("invalid", "invalid_query"));
        }
        let snapshot = pairs.remove("snapshot_id");
        let cursor = pairs.remove("cursor");
        if snapshot
            .as_ref()
            .is_some_and(|v| v.is_empty() || v.len() > 128)
            || cursor
                .as_ref()
                .is_some_and(|v| v.is_empty() || v.len() > 4096)
        {
            return Err(Failure("invalid", "invalid_query"));
        }
        let allowed = if coordinates {
            &[
                "origin_campaign_id",
                "market",
                "venue",
                "symbol",
                "timeframe",
                "security_key",
                "execution_state",
                "coverage_state",
                "source",
                "error_class",
                "was_isolated",
                "issue_kind",
                "held",
            ][..]
        } else {
            &[
                "asset",
                "market",
                "symbol",
                "timeframe",
                "security_key",
                "request_source",
                "state",
            ][..]
        };
        for (key, value) in &pairs {
            if !allowed.contains(&key.as_str())
                || value.is_empty()
                || value.len() > 128
                || value.chars().any(char::is_control)
            {
                return Err(Failure("invalid", "invalid_query"));
            }
            let enums: Option<&[&str]> = match key.as_str() {
                "execution_state" => Some(EXECUTIONS),
                "coverage_state" => Some(COVERAGES),
                "source" => Some(&["ls", "kis", "none"]),
                "error_class" => Some(ERRORS),
                "was_isolated" => Some(&["true", "false"]),
                "issue_kind" => Some(ISSUE_KINDS),
                "held" => Some(&["true"]),
                "state" => Some(&[
                    "new",
                    "queued",
                    "running",
                    "pausing",
                    "paused",
                    "completed",
                    "failed",
                ]),
                "request_source" => Some(&[
                    "seed_manifest",
                    "consumer_store_miss",
                    "user_registration",
                    "contract_roll",
                    "integrity_recollection",
                    "collection_target",
                ]),
                "asset" => Some(&[
                    "equity_kr",
                    "equity_us",
                    "index_kr",
                    "index_us",
                    "derivative_kr",
                    "derivative_overseas",
                    "bond_security",
                    "bond_yield_indicator",
                ]),
                _ => None,
            };
            if enums.is_some_and(|e| !e.contains(&value.as_str())) {
                return Err(Failure("invalid", "invalid_query"));
            }
        }
        Ok(Self {
            owner,
            limit,
            snapshot,
            cursor,
            filters: pairs,
        })
    }
    fn binding(&self) -> String {
        hash(&serde_json::to_vec(&(&self.owner, self.limit, &self.filters)).unwrap())
    }
}
static CURSOR_KEY: std::sync::LazyLock<std::result::Result<[u8; 32], ()>> =
    std::sync::LazyLock::new(|| {
        let mut key = [0; 32];
        File::open("/dev/urandom")
            .and_then(|mut f| f.read_exact(&mut key))
            .map_err(|_| ())?;
        Ok(key)
    });
fn mac(bytes: &[u8]) -> Result<Vec<u8>> {
    let key = CURSOR_KEY
        .as_ref()
        .map_err(|_| Failure("unavailable", "cursor_unavailable"))?;
    hex::decode(crate::util::hmac_sha256_hex(key, bytes)).map_err(|_| invalid())
}

/// L uses the same process-local cursor authority and retained-memory account as
/// O.  Keeping this seam byte-only prevents either projection from learning the
/// other's cursor payload while still enforcing the shared 64 MiB contract.
pub(crate) fn shared_cursor_mac(bytes: &[u8]) -> std::result::Result<Vec<u8>, ()> {
    mac(bytes).map_err(|_| ())
}
fn issue_cursor(block: &Block, query: &PageQuery, last: &str) -> Result<String> {
    let body =
        serde_json::to_vec(&json!({"snapshot_id":block.id,"binding":query.binding(),"last":last}))
            .unwrap();
    let token = format!(
        "{}.{}",
        URL_SAFE_NO_PAD.encode(&body),
        URL_SAFE_NO_PAD.encode(mac(&body)?)
    );
    if token.len() > 4096 {
        return Err(Failure("too_large", "detail_too_large"));
    }
    Ok(token)
}
impl ProjectionCache {
    #[cfg(test)]
    fn page(&self, query: PageQuery) -> Result<Value> { self.page_visible(query, None) }
    fn page_visible(&self, query: PageQuery, root: Option<&str>) -> Result<Value> {
        let mut last = None;
        let mut id = query.snapshot.clone();
        let mut encoded = None;
        if let Some(cursor) = &query.cursor {
            let (body, signature) = cursor
                .split_once('.')
                .ok_or(Failure("invalid", "invalid_query"))?;
            let bytes = URL_SAFE_NO_PAD
                .decode(body)
                .map_err(|_| Failure("invalid", "invalid_query"))?;
            let payload: Value =
                serde_json::from_slice(&bytes).map_err(|_| Failure("invalid", "invalid_query"))?;
            let snapshot = payload["snapshot_id"]
                .as_str()
                .ok_or(Failure("invalid", "invalid_query"))?;
            if id.as_ref().is_some_and(|id| id != snapshot) || payload["binding"] != query.binding()
            {
                return Err(Failure("invalid", "invalid_query"));
            }
            id = Some(snapshot.to_string());
            last = Some(
                payload["last"]
                    .as_str()
                    .ok_or(Failure("invalid", "invalid_query"))?
                    .to_string(),
            );
            encoded = Some((bytes, signature));
        }
        let block = {
            let mut cache = self.state.lock().unwrap();
            cache.snapshots.retain(|b| b.retained());
            let block = if let Some(id) = id {
                cache
                    .current
                    .get(query.owner.as_str())
                    .and_then(|c| c.block.as_ref())
                    .into_iter()
                    .chain(cache.snapshots.iter())
                    .find(|b| {
                        b.id == id && b.retained() && id.starts_with(&format!("{}-", query.owner))
                    })
                    .cloned()
                    .ok_or(Failure("unavailable", "snapshot_expired"))?
            } else {
                let current = cache
                    .current
                    .get(query.owner.as_str())
                    .ok_or(Failure("unavailable", "projection_unavailable"))?;
                current.block.clone().ok_or(
                    current
                        .failure
                        .unwrap_or(Failure("unavailable", "projection_unavailable")),
                )?
            };
            // Pin the cursor generation while holding the same state lock as
            // refresh eviction. A reader must not lose its lease in between.
            block.acquired.lock().unwrap().get_or_insert_with(Instant::now);
            block
        };
        if let Some((bytes, signature)) = encoded {
            let key = CURSOR_KEY
                .as_ref()
                .map_err(|_| Failure("unavailable", "cursor_unavailable"))?;
            let expected = hex::decode(crate::util::hmac_sha256_hex(key, &bytes))
                .map_err(|_| Failure("invalid", "invalid_query"))?;
            let provided = URL_SAFE_NO_PAD
                .decode(signature)
                .map_err(|_| Failure("invalid", "invalid_query"))?;
            if expected.len() != provided.len()
                || expected
                    .iter()
                    .zip(&provided)
                    .fold(0u8, |acc, (left, right)| acc | (left ^ right))
                    != 0
            {
                return Err(Failure("invalid", "invalid_query"));
            }
        }
        if last.as_ref().is_some_and(|last| {
            !block
                .rows
                .iter()
                .any(|r| r.key.as_ref() == last && r.matches(&block.table, &query.filters))
        }) {
            return Err(Failure("invalid", "invalid_query"));
        }
        let mut visibility = root.map(crate::candle_trash::ObservationFilter::new);
        let mut visible_rows = Vec::new();
        for row in block.rows.iter() {
            if let Some(visibility)=&mut visibility {
                if !visibility.visible(&Value::Null).map_err(|_| Failure("unavailable","collection_visibility_unavailable"))? { continue; }
            }
            visible_rows.push(row);
        }
        let total = visible_rows
            .iter()
            .filter(|r| r.matches(&block.table, &query.filters))
            .count();
        let mut page = Vec::new();
        let mut page_bytes = 0;
        let mut last_key = None;
        let mut has_more = false;
        for row in visible_rows.iter().filter(|r| {
            r.matches(&block.table, &query.filters)
                && last
                    .as_ref()
                    .is_none_or(|last| r.key.as_ref() > last.as_str())
        }) {
            // Reserve the complete envelope and maximum legal cursor. Arrays
            // may shorten a page, but a single row is never partially returned.
            let rendered = row.json.render(&block.table);
            if rendered.len() + 8192 > PAGE_CAP {
                return Err(Failure("too_large", "detail_too_large"));
            }
            if page.len() == query.limit || page_bytes + rendered.len() + 8192 > PAGE_CAP {
                has_more = true;
                break;
            }
            page_bytes += rendered.len() + 1;
            page.push(serde_json::from_str::<Value>(&rendered).expect("encoded row"));
            last_key = Some(row.key.as_ref());
        }
        let next = if has_more {
            Some(issue_cursor(
                &block,
                &query,
                last_key.ok_or(Failure("too_large", "detail_too_large"))?,
            )?)
        } else {
            None
        };
        let result = json!({"schema_version":1,"population":if query.owner=="ectl"{"retained_request_history"}else{"retained_coordinate_states"},
            "owner":query.owner,"snapshot_id":block.id,"observed_at":block.observed,"total":total,"returned_count":page.len(),"next_cursor":next,"rows":page});
        if result.to_string().len() > PAGE_CAP {
            return Err(Failure("too_large", "detail_too_large"));
        }
        Ok(result)
    }
}
async fn detail(
    engine: Arc<EngineState>,
    raw: Option<String>,
    coordinates: bool,
) -> std::result::Result<Json<Value>, (StatusCode, Json<Value>)> {
    let query = PageQuery::parse(raw.as_deref(), coordinates).map_err(Failure::response)?;
    let cache = engine.candle_ingestion.observations.clone();
    if query.snapshot.is_none() && query.cursor.is_none() {
        cache.ensure(engine.clone()).await.map_err(Failure::response)?;
    }
    cache.page_visible(query, Some(&engine.data_root)).map(Json).map_err(Failure::response)
}
pub async fn requests_handler(
    State(engine): State<Arc<EngineState>>,
    RawQuery(query): RawQuery,
) -> std::result::Result<Json<Value>, (StatusCode, Json<Value>)> {
    detail(engine, query, false).await
}
pub async fn coordinates_handler(
    State(engine): State<Arc<EngineState>>,
    RawQuery(query): RawQuery,
) -> std::result::Result<Json<Value>, (StatusCode, Json<Value>)> {
    detail(engine, query, true).await
}

/// Test-only equivalent of one owner's entry in `ProjectionCache::summary`,
/// without starting the background projection cache or any transport.
#[cfg(test)]
pub(crate) fn campaign_summary_for_test(root: &str, owner: &str) -> Value {
    match campaign(root, owner, &ManifestCache::default()) {
        Ok(block) => block.summary(None),
        Err(failure) => unavailable(owner, failure),
    }
}

/// Test-only summary handler against a real EngineState for a prepared root.
#[cfg(test)]
pub(crate) async fn summary_handler_for_test(root: &str) -> Value {
    crate::collection_targets::test_admit(root, &["a", "b", "005930"], &["C00", "AAPL", "MSFT"]);
    let state = Arc::new(EngineState {
        candles: crate::candle::CandleStore::new(),
        historical_candles: crate::historical_reader::HistoricalCandleCache::new(),
        http: reqwest::Client::new(),
        ls_auth: None,
        candle_ingestion: Arc::new(CandleIngestionService::open(root).unwrap()),
        data_root: root.into(),
        gateway_internal_url: "http://127.0.0.1:1".into(),
        backtest_jobs: crate::backtester::JobStore::new(),
    });
    match summary_handler(axum::extract::State(state)).await {
        Ok(Json(value)) => value,
        Err((_, Json(value))) => value,
    }
}

/// Write a minimal valid single-coordinate campaign checkpoint for a summary
/// test with the supplied active state.
#[cfg(test)]
pub(crate) fn write_basis_summary_fixture(root: &str, kr: bool, state: &Value) {
    let symbol = state["symbol"].as_str().unwrap_or("a");
    std::fs::create_dir_all(Path::new(root).join("candle-store/update-campaigns")).unwrap();
    let manifest = if kr {
        json!([{"venue":"krx","code":symbol,"period":"D","key":format!("krx:{symbol}:D")}])
    } else {
        json!([{}, [{
            "symbol":{"symbol":symbol,"exchcd":"82","exchange":"NAS","active":true,"source":[]},
            "period":"D","tier":"Hot","daily_back_days":1,
            "target_date":"2026-09-04","bucket_id":"D:2026-09-04"
        }]])
    };
    let bytes = manifest.to_string();
    let reference = hash(bytes.as_bytes());
    std::fs::write(
        Path::new(root)
            .join("candle-store/update-campaigns")
            .join(format!("{reference}.json")),
        bytes,
    )
    .unwrap();
    let mut v = if kr {
        serde_json::to_value(crate::candle_store::UpdateProgress::default()).unwrap()
    } else {
        serde_json::to_value(crate::us_candle_store::UsUpdateState::default()).unwrap()
    };
    v["campaign_id"] = json!("campaign-current");
    v["target_date"] = json!("2026-09-04");
    v["updated_at"] = json!("2026-09-04T10:00:00+09:00");
    v["denominator"] = json!({"frozen_at":"2026-09-04T01:00:00Z","universe_hash":"a".repeat(64),"roster_hashes":{},"listing_validity_hash":"b".repeat(64),"coordinates_hash":"c".repeat(64),"coordinates_count":1});
    v["frozen_work_ref"] = json!(reference);
    v["unresolved_count"] = json!(1);
    if kr {
        v["total"] = json!(1);
        let key = format!("campaign-current:equity:kr:krx:{symbol}:D:D:2026-09-04");
        let mut coordinates = serde_json::Map::new();
        coordinates.insert(key, state.clone());
        v["coordinates"] = Value::Object(coordinates);
    } else {
        v["legs_total"] = json!(1);
        let leg = json!({"symbol":{"symbol":symbol,"exchcd":"82","exchange":"NAS","active":true,"source":[]},
            "period":"D","tier":"Hot","daily_back_days":1,
            "target_date":"2026-09-04","bucket_id":"D:2026-09-04"});
        let key = format!(
            "us:regular:{}:{}:{}",
            symbol,
            state["timeframe"].as_str().unwrap_or("D"),
            state["bucket_id"].as_str().unwrap_or("D:2026-09-04")
        );
        let mut isolated = serde_json::Map::new();
        isolated.insert(key, json!({"leg": leg, "state": state.clone()}));
        v["isolated"] = Value::Object(isolated);
    }
    let path = Path::new(root).join("candle-store").join(if kr {"_update.json"} else {"_us_update.json"});
    std::fs::write(path, v.to_string()).unwrap();
}

#[cfg(test)]
mod n7s9 {
    use super::*;
    struct Root(std::path::PathBuf);
    impl Root {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!(
                "n7s9-{}-{}",
                std::process::id(),
                Utc::now().timestamp_nanos_opt().unwrap()
            ));
            std::fs::create_dir_all(path.join("candle-store/update-campaigns")).unwrap();
            Self(path)
        }
        fn str(&self) -> &str {
            self.0.to_str().unwrap()
        }
    }
    impl Drop for Root {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[tokio::test]
    async fn bt165_summary_exposes_auto_basis_reimport_maintenance_status() {
        let root = Root::new();
        let _kr = fixture(&root, true);
        let root_str = root.0.to_str().unwrap().to_owned();
        let request = crate::candle_store::collection_gate::request_auto_maintenance(
            &root_str,
            "2026-12-16T03:00:00Z".into(),
            "auto_basis_reimport",
            3,
        )
        .unwrap();
        let state = engine(&root);
        let Ok(Json(summary)) = summary_handler(State(state)).await else { panic!("summary unavailable") };
        let exposed = &summary["auto_basis_reimport_maintenance"];
        assert_eq!(exposed["phase"], "waiting");
        assert_eq!(exposed["reason"], "auto_basis_reimport");
        assert_eq!(exposed["targets"], 3);
        assert_eq!(exposed["since"], "2026-12-16T03:00:00Z");
        assert!(exposed["next_window_at"].is_null());
        drop(request);
        let state = engine(&root);
        let Ok(Json(cleared)) = summary_handler(State(state)).await else { panic!("summary unavailable") };
        assert!(cleared["auto_basis_reimport_maintenance"].is_null());
    }

    #[tokio::test]
    async fn bt150_summary_exposes_active_basis_changes_and_receiving_status() {
        let root = Root::new();
        let mut kr = fixture(&root, true);
        let key = "campaign-current:equity:kr:krx:a:D:D:2026-09-04";
        let mut active = row("a", true);
        active["campaign_id"] = json!("campaign-current");
        active["execution_state"] = json!("settled");
        active["coverage_state"] = json!("missing_retryable");
        active["last_error_class"] = json!("basis_mismatch");
        active["last_error"] = json!("basis_mismatch: scale mismatch — 한투 재적재(U10) 필요");
        active["was_isolated"] = json!(true);
        active["resolved_at"] = Value::Null;
        active["basis_change"] = json!({
            "detected_at": "2026-12-15T01:00:00Z",
            "reference_bucket": "2026-12-12",
            "ratio": 0.5,
            "issue_kind": "kis_scale_mismatch"
        });
        kr["coordinates"] = json!({key: active});
        save(&root, true, &kr);

        let state = engine(&root);
        let Ok(Json(summary)) = summary_handler(State(state.clone())).await else { panic!("summary unavailable") };
        let basis = &summary["basis_changes"];
        assert_eq!(basis["schema_version"], 1);
        assert_eq!(basis["total"], 1);
        assert_eq!(basis["truncated"], false);
        let item = &basis["items"][0];
        assert_eq!(item["market"], "kr");
        assert_eq!(item["venue"], "krx");
        assert_eq!(item["symbol"], "a");
        assert_eq!(item["period"], "D");
        assert_eq!(item["detected_at"], "2026-12-15T01:00:00Z");
        assert_eq!(item["issue_kind"], "kis_scale_mismatch");
        assert_eq!(item["reference_bucket"], "2026-12-12");
        assert_eq!(item["ratio"], 0.5);
        assert_eq!(item["receiving"], false);
        drop(state);
        let queue_path = root.0.join("candle-ingestion/basis-reimport/queue.json");
        std::fs::create_dir_all(queue_path.parent().unwrap()).unwrap();
        let queue_item = |state: &str| json!({
            "coordinate":"candle-store/krx/D/a.csv","market":"kr","venue":"krx","symbol":"a",
            "period":"D","start":"19850101","target":"20260904",
            "detected_at":"2026-12-15T01:00:00Z","state":state,"attempts":1,
            "updated_at":"2026-12-15T01:00:00Z"
        });
        std::fs::write(&queue_path, json!({
            "schema_version":1,"budget_day":"2026-12-15","ls_calls_used":0,"kis_calls_used":0,
            "items":{"kr:krx:a:D": queue_item("running")}
        }).to_string()).unwrap();
        let state = engine(&root);
        let Ok(Json(queued)) = summary_handler(State(state.clone())).await else { panic!("summary unavailable") };
        assert_eq!(queued["basis_changes"]["items"][0]["auto_reimport"], "reimporting");
        drop(state);
        std::fs::write(&queue_path, json!({
            "schema_version":1,"budget_day":"2026-12-15","ls_calls_used":0,"kis_calls_used":0,
            "items":{"kr:krx:a:D": queue_item("failed")}
        }).to_string()).unwrap();

        kr["coordinates"][key]["last_error_class"] = json!("period_reset_receiving");
        kr["coordinates"][key]["last_error"] = json!("");
        save(&root, true, &kr);
        let state = engine(&root);
        let Ok(Json(receiving)) = summary_handler(State(state.clone())).await else { panic!("summary unavailable") };
        assert_eq!(receiving["basis_changes"]["total"], 1);
        assert_eq!(receiving["basis_changes"]["items"][0]["receiving"], true);
        assert_eq!(receiving["basis_changes"]["items"][0]["auto_reimport"], "failed");
        drop(state);

        kr["coordinates"][key]["resolved_at"] = json!("2026-12-15T02:00:00Z");
        save(&root, true, &kr);
        let state = engine(&root);
        let Ok(Json(resolved)) = summary_handler(State(state.clone())).await else { panic!("summary unavailable") };
        assert_eq!(resolved["basis_changes"]["total"], 0);
        assert_eq!(resolved["basis_changes"]["items"], json!([]));
        drop(state);
        std::fs::remove_file(&queue_path).unwrap();

        let mut marker = active.clone();
        marker["campaign_id"] = json!("previous-campaign");
        kr["coordinates"] = json!({});
        kr["basis_markers"] = json!({"krx:a:D": marker});
        save(&root, true, &kr);
        let state = engine(&root);
        let Ok(Json(carried)) = summary_handler(State(state.clone())).await else { panic!("summary unavailable") };
        assert_eq!(carried["basis_changes"]["total"], 1);
        assert_eq!(carried["basis_changes"]["items"][0]["symbol"], "a");
        assert_eq!(carried["basis_changes"]["items"][0]["detected_at"], "2026-12-15T01:00:00Z");
        drop(state);

        // C4: summary keeps cap-overflow active item visible with auto_reimport
        // null while a budget-waiting queue item remains "reimporting".
        let queue_path = root.0.join("candle-ingestion/basis-reimport/queue.json");
        let mut overflow_items = serde_json::Map::new();
        for index in 0..512u32 {
            let symbol = format!("Z{index:05}");
            overflow_items.insert(
                format!("kr:krx:{symbol}:D"),
                json!({
                    "coordinate":format!("candle-store/krx/D/{symbol}.csv"),
                    "market":"kr","venue":"krx","symbol":symbol,"period":"D",
                    "start":"19850101","target":"20260904",
                    "detected_at":"2026-12-15T01:00:00Z","state":"queued","attempts":0,
                    "updated_at":"2026-12-15T01:00:00Z"
                }),
            );
        }
        std::fs::write(&queue_path, json!({
            "schema_version":1,"budget_day":"2026-12-15","ls_calls_used":0,"kis_calls_used":0,
            "items":overflow_items
        }).to_string()).unwrap();
        let state = engine(&root);
        let Ok(Json(overflow)) = summary_handler(State(state.clone())).await else { panic!("summary unavailable") };
        assert_eq!(overflow["basis_changes"]["total"], 1);
        assert_eq!(overflow["basis_changes"]["items"][0]["symbol"], "a");
        assert!(overflow["basis_changes"]["items"][0]["auto_reimport"].is_null());
        drop(state);
        std::fs::write(&queue_path, json!({
            "schema_version":1,"budget_day":"2026-12-15","ls_calls_used":0,"kis_calls_used":0,
            "items":{"kr:krx:a:D": queue_item("queued")}
        }).to_string()).unwrap();
        let state = engine(&root);
        let Ok(Json(budget_wait)) = summary_handler(State(state.clone())).await else { panic!("summary unavailable") };
        assert_eq!(budget_wait["basis_changes"]["items"][0]["auto_reimport"], "reimporting");
        drop(state);
        std::fs::write(&queue_path, "{corrupt").unwrap();
        let state = engine(&root);
        let Ok(Json(corrupt)) = summary_handler(State(state.clone())).await else { panic!("summary unavailable") };
        assert_eq!(corrupt["basis_changes"]["error"], "basis_reimport_queue_unreadable");
        drop(state);
    }

    #[test]
    fn b26_minute_backlog_projects_queued_lag_completion_and_key_recovery() {
        let date = |day| chrono::NaiveDate::from_ymd_opt(2026, 9, day).unwrap();
        let minutes: [(String, chrono::NaiveDate); 4] = [
            ("us:regular:AAPL:1m:2026-09-01".into(), date(1)),
            ("us:regular:AAPL:3m:2026-09-01".into(), date(1)),
            ("us:regular:MSFT:1m:2026-09-02".into(), date(2)),
            ("us:regular:MSFT:3m:2026-09-02".into(), date(2)),
        ];
        let raw = json!({
            "journal":{"settled":{(minutes[0].0.clone()):true, (minutes[1].0.clone()):false}},
            "isolated":{(minutes[3].0.clone()):{"policy_retired_execution":"queued"}},
        });
        let work = MinuteWork::project(&raw, &minutes);
        let clock: DateTime<Utc> = "2026-09-04T00:00:00Z".parse().unwrap();
        let down = work.summary(clock, 0, 1.15, 0.75);
        assert_eq!(down["effective_rate_calls_per_sec"], Value::Null);
        assert_eq!(down["effective_rate_status"], "예상 불가");
        assert_eq!(down["max_lag_hours"], 48.0);
        assert_eq!(down["queued_backlog_count"], 2);
        assert_eq!(down["window_completed_count"], 1);
        assert_eq!(down["rolling_window_eviction_risk_count"], 0);

        let recovered = work.summary(clock, 2, 1.15, 48.0 / (94.0 * 1.4 * 24.0));
        assert_eq!(recovered["effective_rate_calls_per_sec"], 2.0 / (1.10 * 1.15));
        assert_eq!(recovered["effective_rate_status"], "추정");
        assert_eq!(recovered["rolling_window_eviction_risk_count"], 1);
    }

    #[test]
    fn b26_checkpoint_minute_work_preserves_completed_off_and_carried_dates() {
        let date = |month, day| chrono::NaiveDate::from_ymd_opt(2026, month, day).unwrap();
        let key = |symbol, date| format!("us:regular:{symbol}:5m:{date}");
        let today = date(9, 1);
        let previous = date(8, 31);
        let (a, b, c, z) = (key("A", today), key("B", today), key("C", today), key("Z", previous));
        let checkpoint = json!({
            "journal":{"settled":{(a.clone()):true}},
            "isolated":{
                (c.clone()):{"policy_retired_execution":"queued"},
                (z):{"leg":{"period":"5m","target_date":previous}}
            }
        });
        let parsed = checkpoint::from_slice(&serde_json::to_vec(&checkpoint).unwrap()).unwrap();
        let work = MinuteWork::project(&parsed, &[(a, today), (b, today), (c, today)]);
        assert_eq!(work.queued_by_date, BTreeMap::from([(previous, 1), (today, 1)]));
        let clock: DateTime<Utc> = "2026-09-04T00:00:00Z".parse().unwrap();
        let result = work.summary(clock, 0, 1.15, 60.0 / (94.0 * 1.4 * 24.0));
        assert_eq!(result["window_completed_count"], 1);
        assert_eq!(result["queued_backlog_count"], 2);
        assert_eq!(result["max_lag_hours"], 72.0);
        assert_eq!(result["rolling_window_eviction_risk_count"], 1);
    }

    #[test]
    fn checkpoint_budget_rejects_sparse_oversize_in_both_readers() {
        assert_eq!(CHECKPOINT_CAP, checkpoint::READ_CAP);
        let root = Root::new();
        let path = root.0.join("candle-store/_update.json");
        File::create(&path).unwrap().set_len(CHECKPOINT_CAP as u64 + 1).unwrap();
        let error = checkpoint::read(&path, CHECKPOINT_CAP).err().unwrap();
        assert_eq!((error.0, error.1), ("too_large", "too_large"));
        let error = campaign(root.str(), "kr_incremental", &ManifestCache::default()).err().unwrap();
        assert_eq!((error.0, error.1), ("too_large", "too_large"));
        crate::ingestion_coordinates::test_checkpoint_budget(root.str(), checkpoint::READ_CAP);
    }

    fn fixture(root: &Root, kr: bool) -> Value {
        let manifest = if kr {
            json!([{"venue":"krx","code":"a","period":"D","key":"krx:a:D"},{"venue":"krx","code":"b","period":"D","key":"krx:b:D"}])
        } else {
            json!([{},[{"symbol":{"symbol":"AAPL","exchcd":"82","exchange":"NAS","active":true,"source":[]},"period":"D","tier":"Hot","daily_back_days":1,"target_date":"2026-09-04","bucket_id":"D:2026-09-04"},{"symbol":{"symbol":"MSFT","exchcd":"82","exchange":"NAS","active":true,"source":[]},"period":"D","tier":"Hot","daily_back_days":1,"target_date":"2026-09-04","bucket_id":"D:2026-09-04"}]])
        };
        let bytes = manifest.to_string();
        let reference = hash(bytes.as_bytes());
        std::fs::write(
            root.0
                .join("candle-store/update-campaigns")
                .join(format!("{reference}.json")),
            bytes,
        )
        .unwrap();
        let mut v = if kr {
            serde_json::to_value(crate::candle_store::UpdateProgress::default()).unwrap()
        } else {
            serde_json::to_value(crate::us_candle_store::UsUpdateState::default()).unwrap()
        };
        v["campaign_id"] = json!("campaign-current");
        v["target_date"] = json!("2026-09-04");
        v["updated_at"] = json!("2026-09-04T10:00:00+09:00");
        v["denominator"] = json!({"frozen_at":"2026-09-04T01:00:00Z","universe_hash":"a".repeat(64),"roster_hashes":{},"listing_validity_hash":"b".repeat(64),"coordinates_hash":"c".repeat(64),"coordinates_count":2});
        v["frozen_work_ref"] = json!(reference);
        v[if kr { "total" } else { "legs_total" }] = json!(2);
        v["unresolved_count"] = json!(2);
        v
    }
    fn save(root: &Root, kr: bool, v: &Value) {
        std::fs::write(
            root.0.join("candle-store").join(if kr {
                "_update.json"
            } else {
                "_us_update.json"
            }),
            v.to_string(),
        )
        .unwrap();
    }
    // The two bounded-scale snapshots each reserve a large share of CACHE_CAP;
    // serialize them so the shared retained-payload budget is not split.
    static HEAVY_SNAPSHOT: std::sync::Mutex<()> = std::sync::Mutex::new(());

    #[test]
    fn bt28_2b_us_blocks_and_expected_coordinates_coexist_within_cache_cap() {
        let _heavy = HEAVY_SNAPSHOT.lock().unwrap_or_else(|error| error.into_inner());
        let held = |count: usize| {
            let started = Instant::now();
            let mut interner = RowInterner::default();
            let rows = (0..count)
                .map(|index| {
                    coordinate("us_incremental", "campaign-current", &row(&format!("Z{index:05}"), false), None, &mut interner).unwrap().0
                })
                .collect::<Vec<_>>();
            let block = Block::new(base("us_incremental"), rows, "us-coexist".into(), interner).unwrap();
            eprintln!("bt28-2b observability rows={count} charge_bytes={} cold_ms(debug)={}", block._charge.0, started.elapsed().as_millis());
            block
        };
        let old = held(88_000);
        let new = held(88_000);
        let expected = crate::ingestion_coordinates::test_full_market_charge(99_256);
        let total = old._charge.0 + new._charge.0 + expected.charge_bytes();
        eprintln!("bt28-2b coexist total_bytes={total} cap={CACHE_CAP}");
        assert!(total < CACHE_CAP, "old+new us blocks and the expected block share the cap");
        let big = held(128_000);
        assert!(big._charge.0 < CACHE_CAP / 2);
    }

    #[test]
    fn bt110_live_scale_three_owners_warmup_and_stale_refresh_fit_under_cache_cap() {
        let _heavy = HEAVY_SNAPSHOT.lock().unwrap_or_else(|error| error.into_inner());
        let obs = |owner: &str, count: usize| {
            let mut interner = RowInterner::default();
            let rows = (0..count)
                .map(|index| {
                    coordinate(owner, "campaign-current", &row(&format!("Z{index:05}"), owner == "kr_incremental"), None, &mut interner).unwrap().0
                })
                .collect::<Vec<_>>();
            Block::new(base(owner), rows, format!("{owner}-live"), interner).unwrap()
        };
        let us_tf = ["1m", "3m", "5m", "15m", "30m", "60m", "D", "H"];
        let kr_tf = ["1m", "5m", "15m", "30m", "D"];
        let up_tf = ["W", "M", "Y"];
        let exp = |owner: &str, symbols: usize, tfs: &[&str], nested: bool| {
            crate::ingestion_coordinates::test_live_scale_expected(owner, symbols, tfs, nested)
        };
        let peak = std::cell::Cell::new(0usize);
        let note = |label: &str| {
            let now = RETAINED.load(Ordering::SeqCst);
            peak.set(peak.get().max(now));
            eprintln!("bt110 {label} retained={now} cap={CACHE_CAP}");
        };
        // Per-row cost, before (single identity string) vs after (nested interned).
        let (before, after) = (exp("us_incremental", 12_407, &us_tf, false), exp("us_incremental", 12_407, &us_tf, true));
        eprintln!("bt110 expected_us rows=99256 before_bytes={} ({}/row) after_bytes={} ({}/row)",
            before.charge_bytes(), before.charge_bytes() / 99_256, after.charge_bytes(), after.charge_bytes() / 99_256);
        assert!(after.charge_bytes() < before.charge_bytes());
        drop(before);
        drop(after);

        // Warmup: every owner's observation + expected snapshot coexists.
        let _ectl = obs("ectl", 8);
        let obs_us = obs("us_incremental", 99_256);
        let obs_kr = obs("kr_incremental", 21_540);
        let obs_up = obs("us_period_incremental", 37_221);
        let exp_us = exp("us_incremental", 12_407, &us_tf, true);
        let exp_kr = exp("kr_incremental", 4_308, &kr_tf, true);
        let exp_up = exp("us_period_incremental", 12_407, &up_tf, true);
        note("warm");
        // Cold probes inside RETENTION. us: a cursor pins the old observation,
        // so the new one is built alongside it; the unpinned expected one is
        // released as soon as its replacement lands.
        *obs_us.acquired.lock().unwrap() = Some(Instant::now());
        let pinned_old = obs_us;
        let obs_us = obs("us_incremental", 99_256);
        note("us obs old+new");
        let new_exp = exp("us_incremental", 12_407, &us_tf, true);
        note("us exp old+new");
        drop(exp_us);
        let exp_us = new_exp;
        note("us exp swapped");
        // kr / us_period: unpinned old blocks are dropped as the new ones land.
        let new_obs = obs("kr_incremental", 21_540);
        note("kr obs old+new");
        drop(obs_kr);
        let obs_kr = new_obs;
        let new_exp = exp("kr_incremental", 4_308, &kr_tf, true);
        note("kr exp old+new");
        drop(exp_kr);
        let exp_kr = new_exp;
        let new_obs = obs("us_period_incremental", 37_221);
        note("up obs old+new");
        drop(obs_up);
        let obs_up = new_obs;
        let new_exp = exp("us_period_incremental", 12_407, &up_tf, true);
        note("up exp old+new");
        drop(exp_up);
        let exp_up = new_exp;
        note("done");
        eprintln!("bt110 PEAK retained={} ({} MiB) of cap {}", peak.get(), peak.get() >> 20, CACHE_CAP);
        assert!(peak.get() < CACHE_CAP);
        drop((pinned_old, obs_us, obs_kr, obs_up, exp_us, exp_kr, exp_up));
    }

    #[test]
    fn bt28_2b_unpinned_snapshot_is_released_and_build_retried_once() {
        let _heavy = HEAVY_SNAPSHOT.lock().unwrap_or_else(|error| error.into_inner());
        let hold = Charge::reserve(CACHE_CAP - RETAINED.load(Ordering::SeqCst) - 1024).unwrap();
        let old = Mutex::new(Some(hold));
        let mut attempts = 0;
        let fresh = build_with_release(
            || {
                attempts += 1;
                Charge::reserve(4096)
            },
            |failure| failure.1 == "snapshot_memory_limit",
            || old.lock().unwrap().take().is_some(),
        )
        .unwrap();
        assert_eq!(attempts, 2, "one refusal, one retry after the release");
        // Nothing left to release: the budget error is returned, not hidden.
        let hold = Charge::reserve(CACHE_CAP - RETAINED.load(Ordering::SeqCst) - 1024).unwrap();
        let err = build_with_release(|| Charge::reserve(4096), |failure| failure.1 == "snapshot_memory_limit", || false).err().unwrap();
        assert_eq!(err.1, "snapshot_memory_limit");
        drop((fresh, hold));
    }

    #[test]
    fn b26_supported_daily_manifest_accepts_120000_coordinates() {
        let _heavy = HEAVY_SNAPSHOT.lock().unwrap_or_else(|error| error.into_inner());
        let root = Root::new();
        let mut progress = fixture(&root, false);
        let owner = "us_incremental";
        let date = "2026-09-04";
        let periods = ["D", "1m", "3m", "5m", "10m", "15m", "30m", "60m", "120m", "240m"];
        let mut legs = Vec::with_capacity(120_000);
        let mut isolated = serde_json::Map::new();
        for index in 0..12_000 {
            let symbol = format!("Z{index:05}");
            for period in periods {
                let leg = json!({"symbol":{"symbol":symbol,"exchange":"NAS","exchcd":"82","active":true,"source":[]},
                    "period":period,"tier":"Hot","daily_back_days":1,"target_date":date,"bucket_id":date});
                if period != "D" {
                    let mut state = row(&symbol, false);
                    state["timeframe"] = json!(period);
                    state["bucket_id"] = json!(date);
                    state["last_error"] = json!("");
                    let retired = if index == 0 && period == "5m" { Value::Null } else { json!("queued") };
                    isolated.insert(format!("us:regular:{symbol}:{period}:{date}"),
                        json!({"leg":leg,"state":state,"policy_retired_execution":retired}));
                }
                legs.push(leg);
            }
        }
        let coordinates_hash = hash(&serde_json::to_vec(&legs).unwrap());
        let manifest = serde_json::to_vec(&(json!({}), legs)).unwrap();
        let reference = hash(&manifest);
        std::fs::write(root.0.join("candle-store/update-campaigns").join(format!("{reference}.json")), manifest).unwrap();
        progress["frozen_work_ref"] = json!(reference);
        progress["denominator"]["coordinates_hash"] = json!(coordinates_hash);
        progress["denominator"]["coordinates_count"] = json!(120_000);
        progress["legs_total"] = json!(120_000);
        progress["unresolved_count"] = json!(108_000);
        progress["isolated"] = Value::Object(isolated);
        save(&root, false, &progress);
        drop(progress);

        let block = campaign(root.str(), owner, &ManifestCache::default()).unwrap();
        assert_eq!(block.rows.len(), 108_000);
        let summary = block.minute_work.as_ref().unwrap().summary(
            "2026-09-06T00:00:00Z".parse().unwrap(), 1, 1.15, 0.75,
        );
        assert_eq!(summary["queued_backlog_count"], 1);
        drop(block);
        crate::ingestion_coordinates::test_expected_and_retry_at_supported_scale(root.str());
    }

    #[test]
    fn b26_observation_summary_truncates_an_oversized_isolated_ledger() {
        let _heavy = HEAVY_SNAPSHOT.lock().unwrap_or_else(|error| error.into_inner());
        let root = Root::new();
        let mut progress = fixture(&root, false);
        let date = "2026-09-04";
        let mut isolated = serde_json::Map::new();
        for index in 0..128_001 {
            let symbol = format!("Y{index:06}");
            let leg = json!({"symbol":{"symbol":symbol,"exchange":"NAS","exchcd":"82","active":true,"source":[]},
                "period":"1m","tier":"Hot","daily_back_days":1,"target_date":date,"bucket_id":date});
            let mut state = row(&symbol, false);
            state["timeframe"] = json!("1m");
            state["bucket_id"] = json!(date);
            state["last_error"] = json!("");
            isolated.insert(format!("us:regular:{symbol}:1m:{date}"),
                json!({"leg":leg,"state":state,"policy_retired_execution":Value::Null}));
        }
        progress["unresolved_count"] = json!(128_001);
        progress["isolated"] = Value::Object(isolated);
        save(&root, false, &progress);

        let block = campaign(root.str(), "us_incremental", &ManifestCache::default()).unwrap();
        assert_eq!(block.rows.len(), 128_000, "the summary reads the supported bound");
        let summary = block.summary(None);
        assert_eq!(summary["isolated_truncated"], true);
        assert_eq!(summary["isolated_total_count"], 128_001);
        assert_eq!(summary["unresolved_count"], 128_001);
        assert_eq!(summary["retained_coordinate_count"], 128_000);
        drop(block);
    }

    #[test]
    fn cal0j_observation_summary_exposes_supersession_without_changing_denominator() {
        let root = Root::new();
        let mut v = fixture(&root, false);
        let denominator = v["denominator"].clone();
        v["unresolved_count"] = json!(0); // no retained isolation in this fixture
        v["superseded_count"] = json!(1);
        v["last_superseded"] = json!({
            "campaign_id":"old", "target_date":"2026-09-01",
            "replacement_campaign_id":"campaign-current", "replacement_target_date":"2026-09-04",
            "reason":"target_behind_latest_settled", "settled_at":"2026-09-04T01:00:00Z",
            "next_leg":1, "done":1, "errors":0, "legs_total":2, "archive_ref":"a".repeat(64)
        });
        save(&root, false, &v);
        let summary = campaign(root.str(), OWNERS[2], &ManifestCache::default())
            .unwrap()
            .summary(None);
        assert_eq!(summary["last_superseded"], v["last_superseded"]);
        assert_eq!(summary["superseded_count"], 1);
        assert_eq!(summary["denominator"], denominator);
        assert_eq!(summary["total"], 2);
        v.as_object_mut().unwrap().remove("last_superseded");
        v.as_object_mut().unwrap().remove("superseded_count");
        save(&root, false, &v);
        let legacy = campaign(root.str(), OWNERS[2], &ManifestCache::default())
            .unwrap()
            .summary(None);
        assert_eq!(legacy["superseded_count"], 0);
        assert!(legacy["last_superseded"].is_null());
    }

    fn row(symbol: &str, kr: bool) -> Value {
        json!({"campaign_id":"campaign-old","asset":"equity","market":if kr{"kr"}else{"us"},"venue":if kr{"krx"}else{"regular"},"symbol":symbol,"timeframe":"D","bucket_id":"D:2026-09-04","execution_state":"settled","coverage_state":"missing_retryable","ls_attempts":3,"kis_attempts":1,"source":"","first_seen_at":"2026-09-04T01:00:00Z","last_seen_at":"2026-09-04T01:00:00Z","next_retry_at":null,"last_error_class":"provider_transient","last_error":"https://private/?appsecret=SECRET","proof_ids":["p1","p2"],"resolved_at":null,"was_isolated":true})
    }
    fn engine(root: &Root) -> Arc<EngineState> {
        // C4 requires known collection targets before a projection can claim visibility.
        crate::collection_targets::test_admit(root.str(), &["a", "b", "005930"], &["AAPL", "MSFT"]);
        Arc::new(EngineState {
            candles: crate::candle::CandleStore::new(),
            historical_candles: crate::historical_reader::HistoricalCandleCache::new(),

            http: reqwest::Client::new(),

            ls_auth: None,
            candle_ingestion: Arc::new(CandleIngestionService::open(root.str()).unwrap()),
            data_root: root.str().into(),
            gateway_internal_url: "http://127.0.0.1:1".into(),

            backtest_jobs: crate::backtester::JobStore::new(),

        })
    }
    #[test]
    fn b37_saved_checkpoint_projects_only_typed_halt_status() {
        let root = Root::new();
        let mut checkpoint = fixture(&root, true);
        let path = root.0.join("candle-store/_update.json");
        let key = "campaign-old:equity:kr:krx:a:D:D:2026-09-04";
        let halt = |status| json!({
            "status": status,
            "proof_ids": ["private-proof-SECRET"],
            "attempts": 1,
            "private": {"diagnostic": "nested-SECRET"}
        });
        for (stored_halt, expected_status) in [
            (Some(halt("halted")), Some("halted")),
            (Some(halt("not_halted")), Some("not_halted")),
            (Some(halt("liquidation")), Some("liquidation")),
            (Some(halt("unverified")), Some("unverified")),
            (Some(halt("")), None),
            (Some(halt("private-status-SECRET")), None),
            (Some(Value::Null), None),
            (None, None),
        ] {
            let mut raw = row("a", true);
            if let Some(halt) = &stored_halt {
                raw["halt"] = halt.clone();
            }
            raw["last_error_class"] = json!("provider_empty");
            raw["last_error"] = json!("empty candle response without halt evidence; SECRET");
            checkpoint["coordinates"] = json!({key: raw});
            save(&root, true, &checkpoint);

            let (parsed, _) = super::checkpoint::read(&path, CHECKPOINT_CAP).unwrap();
            let parsed_halt = parsed["coordinates"][key].get("halt");
            let expected_halt = stored_halt.as_ref().map(|halt| {
                if halt.is_null() {
                    json!({})
                } else {
                    json!({"status": halt["status"]})
                }
            });
            assert_eq!(parsed_halt, expected_halt.as_ref());

            let block = campaign(root.str(), "kr_incremental", &ManifestCache::default()).unwrap();
            assert_eq!(block.rows.len(), 1);
            let projected = block.text(&block.rows[0]);
            let value: Value = serde_json::from_str(&projected).unwrap();
            assert_eq!(value["issue_kind"], "provider_empty");
            assert_eq!(value["halt_status"], json!(expected_status));
            let summary = expected_status.map_or_else(
                || "provider_empty".to_owned(),
                |status| format!("provider_empty: {status}"),
            );
            assert_eq!(value["last_error_summary"], summary);
            assert_eq!(value["proof_ids"], json!(["p1", "p2"]));
            assert!(value.get("halt").is_none());
            assert!(!projected.contains("SECRET"));
        }
    }

    #[test]
    fn b37_coordinate_dto_projects_typed_ls_failure_details() {
        for (owner, class, message, expected) in [
            ("us_incremental", "provider_response_invalid",
                "ls g3204 response missing expected g3204OutBlock1 SECRET", "ls_missing_outblock"),
            ("us_period_incremental", "nonpositive_price", "nonpositive price SECRET", "nonpositive_price"),
        ] {
            let mut raw = row("AAPL", false);
            raw["execution_state"] = json!("settled");
            raw["coverage_state"] = json!("missing_terminal");
            raw["last_error_class"] = json!(class);
            raw["last_error"] = json!(message);
            let mut table = RowInterner::default();
            let (projected, _) = coordinate(owner, "current", &raw, None, &mut table).unwrap();
            table.finish();
            let value: Value = serde_json::from_str(&projected.json.render(&table)).unwrap();
            assert_eq!(value["issue_kind"], expected);
            assert_eq!(value["last_error_summary"], expected);
            assert_eq!(value["halt_status"], Value::Null);
            assert!(!projected.json.render(&table).contains("SECRET"));
        }
    }

    #[test]
    fn obs_s1_issue_kinds_use_known_messages_without_exposing_diagnostics() {
        for (class, message, expected) in [
            (
                "basis_mismatch",
                "basis_mismatch: LS 마지막 기간 봉 확정 미확인: appsecret=SECRET",
                "ls_period_unconfirmed",
            ),
            (
                "basis_mismatch",
                "basis_mismatch: scale mismatch",
                "kis_scale_mismatch",
            ),
            (
                "basis_mismatch",
                "existing basis unproved/incompatible",
                "basis_other",
            ),
            ("generation_busy", "GenerationBusy", "generation_busy"),
            ("provider_transient", "private timeout", "provider_transient"),
            ("supply_unavailable", "private", "supply_unavailable"),
            (
                "provider_response_invalid",
                "ls g3204 response missing expected g3204OutBlock1",
                "ls_missing_outblock",
            ),
            (
                "provider_response_invalid",
                "KIS response missing expected g3204OutBlock",
                "provider_response_invalid",
            ),
            (
                "provider_response_invalid",
                "ls arbitrary response missing expected arbitraryOutBlock",
                "provider_response_invalid",
            ),
            (
                "provider_empty",
                "ls_no_data_without_proof: LS empty (target_date_missing)",
                "target_unproven",
            ),
            (
                "provider_empty",
                "KIS primary target absent before merge",
                "target_unproven",
            ),
            ("provider_empty", "target_date_missing", "target_unproven"),
            ("provider_empty", "empty response", "provider_empty"),
            ("recovery_conflict", "private recovery conflict", "recovery_conflict"),
            (
                "integrity_rejected",
                "private rejection",
                "integrity_rejected",
            ),
            (
                "provider_transient",
                "KIS page cap_reached: range incomplete",
                "kis_page_cap",
            ),
            (
                "provider_transient",
                "KIS page cap_reached: range incomplete (calls)",
                "kis_page_cap",
            ),
            (
                "provider_transient",
                "KIS page cap_reached: range incomplete (deadline)",
                "kis_page_cap",
            ),
        ] {
            let mut raw = row("a", true);
            raw["last_error_class"] = json!(class);
            raw["last_error"] = json!(message);
            let mut table = RowInterner::default();
            let (projected, _) = coordinate(OWNERS[1], "campaign-current", &raw, None, &mut table).unwrap();
            table.finish();
            let value: Value = serde_json::from_str(&projected.json.render(&table)).unwrap();
            assert_eq!(value["issue_kind"], expected, "{class}");
            assert_eq!(value["last_seen_at"], "2026-09-04T01:00:00.000Z");
            assert!(value.get("last_error").is_none());
            assert!(!projected.json.render(&table).contains("SECRET"));
        }
        assert_eq!(stopped_reason(None), Value::Null);
        assert_eq!(stopped_reason(Some("")), Value::Null);
        assert_eq!(
            stopped_reason(Some("collectors_paused")),
            "collectors_paused"
        );
        assert_eq!(stopped_reason(Some("private appsecret=SECRET")), "unknown");
        assert_eq!(
            stopped_reason(Some("listing_validity_unavailable:appsecret=SECRET")),
            "listing_validity_unavailable"
        );
        assert_eq!(
            stopped_reason(Some("daily_family_pending:GenerationBusy: parser occupied")),
            "daily_family_pending"
        );
        assert_eq!(stopped_reason(Some("period_lane_pending")), "period_lane_pending");
        assert_eq!(
            stopped_reason(Some("daily_family_busy_exhausted:GenerationBusy")),
            "daily_family_busy_exhausted"
        );
    }

    #[tokio::test]
    async fn obs_s1_held_counts_match_pages_keep_blockers_outside_targets() {
        let root = Root::new();
        let mut kr = fixture(&root, true);
        let mut resolved = row("a", true);
        resolved["campaign_id"] = json!("campaign-current");
        resolved["coverage_state"] = json!("complete_ls");
        resolved["resolved_at"] = json!("2026-09-04T03:00:00+02:00");
        resolved["last_error_class"] = json!("basis_mismatch");
        resolved["last_error"] = json!("LS 마지막 기간 봉 확정 미확인 appsecret=SECRET");
        let mut held = row("b", true);
        held["campaign_id"] = json!("campaign-current");
        held["timeframe"] = json!("W");
        held["bucket_id"] = json!("W:2026-09-04");
        held["last_error_class"] = json!("basis_mismatch");
        held["last_error"] = json!("scale mismatch appsecret=SECRET");
        kr["coordinates"] = json!({
            "campaign-current:equity:kr:krx:a:D:D:2026-09-04":resolved,
            "campaign-current:equity:kr:krx:b:W:W:2026-09-04":held,
        });
        kr["coverage_counts"] = json!({"complete_ls":1});
        kr["scope_blocks"] = json!({"calendar":{}});
        kr["unresolved_count"] = json!(2); // one missing coordinate + one scope block
        kr["started_at"] = json!("2026-09-04T10:00:00+09:00");
        kr["finished_at"] = json!("2026-09-04T10:01:00+09:00");
        kr["stopped_because"] = json!("collectors_paused");
        kr["retry_pending"] = json!(true);
        save(&root, true, &kr);

        let mut us = fixture(&root, false);
        let mut carry = row("AAPL", false);
        carry["last_error_class"] = json!("provider_response_invalid");
        carry["last_error"] = json!("ls g3204 response missing expected g3204OutBlock1");
        us["isolated"] = json!({"us:regular:AAPL:D:D:2026-09-04":{"state":carry,"leg":{"symbol":{"symbol":"AAPL"},"period":"D","bucket_id":"D:2026-09-04"}}});
        us["unresolved_count"] = json!(1);
        us["stopped_because"] =
            json!("campaign_manifest_unavailable:https://private/?appsecret=SECRET");
        save(&root, false, &us);
        std::fs::write(
            root.0.join("candle-store/_us_period_update.json"),
            us.to_string(),
        )
        .unwrap();
        let state = engine(&root);
        let Json(summary) = summary_handler(State(state.clone())).await.unwrap();
        let obs = &summary["ingestion_observability"];
        assert_eq!(
            obs[OWNERS[1]]["issue_counts"],
            json!({"kis_scale_mismatch":1})
        );
        assert_eq!(
            obs[OWNERS[1]]["issue_counts_by_timeframe"],
            json!({"W":{"kis_scale_mismatch":1}})
        );
        assert_eq!(obs[OWNERS[1]]["blocker_count"], 1);
        assert_eq!(obs[OWNERS[1]]["started_at"], "2026-09-04T01:00:00.000Z");
        assert_eq!(obs[OWNERS[1]]["finished_at"], "2026-09-04T01:01:00.000Z");
        assert_eq!(obs[OWNERS[1]]["retry_pending"], true);
        assert_eq!(obs[OWNERS[1]]["stopped_reason"], "collectors_paused");
        for owner in [OWNERS[2], OWNERS[3]] {
            assert_eq!(obs[owner]["issue_counts"], json!({"ls_missing_outblock":1}));
            assert_eq!(
                obs[owner]["stopped_reason"],
                "campaign_manifest_unavailable"
            );
            assert!(obs[owner]["retry_pending"].is_null());
            let Json(page) = coordinates_handler(
                State(state.clone()),
                RawQuery(Some(format!(
                    "owner={owner}&held=true&issue_kind=ls_missing_outblock"
                ))),
            )
            .await
            .unwrap();
            assert_eq!(page["total"], 1);
            assert_eq!(page["rows"][0]["origin_campaign_id"], "campaign-old");
            assert_eq!(page["rows"][0]["snapshot_campaign_id"], "campaign-current");
        }
        let Json(page) = coordinates_handler(
            State(state.clone()),
            RawQuery(Some("owner=kr_incremental&held=true".into())),
        )
        .await
        .unwrap();
        assert_eq!(page["total"], 1);
        assert_eq!(page["rows"][0]["symbol"], "b");
        let Json(history) = coordinates_handler(
            State(state.clone()),
            RawQuery(Some("owner=kr_incremental&was_isolated=true".into())),
        )
        .await
        .unwrap();
        assert_eq!(history["total"], 2); // history semantics are unchanged
        assert!(!format!("{summary}{page}{history}").contains("appsecret"));
        assert!(!summary.to_string().contains("https://private"));
        assert!(PageQuery::parse(Some("owner=kr_incremental&held=false"), true).is_err());

        std::fs::write(
            root.0.join("shared/catalog/kr/symbols.json"),
            r#"[{"code":"a","name":"a","market":"KOSPI"}]"#,
        )
        .unwrap();
        let Json(filtered) = summary_handler(State(state.clone())).await.unwrap();
        let filtered = &filtered["ingestion_observability"][OWNERS[1]];
        for field in ["reason", "issue_counts", "issue_counts_by_timeframe", "total", "blocker_count"] {
            assert_eq!(filtered[field], obs[OWNERS[1]][field], "target changes cannot hide recorded {field}");
        }
        let Json(page) = coordinates_handler(
            State(state),
            RawQuery(Some("owner=kr_incremental&held=true".into())),
        )
        .await
        .unwrap();
        assert_eq!(page["total"], 1);
        assert_eq!(page["rows"][0]["symbol"], "b");
        assert_eq!(page["rows"][0]["issue_kind"], "kis_scale_mismatch");
    }

    #[test]
    fn raw_failures_and_kr_blockers_are_distinct() {
        let root = Root::new();
        let manifests = ManifestCache::default();
        assert_eq!(
            campaign(root.str(), OWNERS[1], &manifests)
                .err()
                .unwrap()
                .0,
            "absent"
        );
        std::fs::write(root.0.join("candle-store/_update.json"), "{").unwrap();
        assert_eq!(
            campaign(root.str(), OWNERS[1], &manifests)
                .err()
                .unwrap()
                .1,
            "malformed_checkpoint"
        );
        let mut v = fixture(&root, true);
        v.as_object_mut().unwrap().remove("coverage_complete");
        save(&root, true, &v);
        assert_eq!(
            campaign(root.str(), OWNERS[1], &manifests)
                .err()
                .unwrap()
                .0,
            "legacy"
        );
        v = fixture(&root, true);
        v["scope_blocks"] = json!({"a":{},"b":{},"c":{}});
        v["unresolved_count"] = json!(5);
        save(&root, true, &v);
        let b = campaign(root.str(), OWNERS[1], &manifests).unwrap();
        let s = b.summary(None);
        assert_eq!(s["coverage_state"], "blocked");
        assert_eq!(s["coverage_rate_percent"], 0.0);
        assert_eq!(s["unresolved_count"], 5);
        assert_eq!(s["source_updated_at"], "2026-09-04T01:00:00.000Z");
        assert_eq!(s["target_freshness"], "not_evaluated");
        v["calendar_wait"] = json!({"krx":{"since_target_date":"2026-09-04","open_days":2}});
        save(&root, true, &v);
        let waiting = campaign(root.str(), OWNERS[1], &manifests)
            .unwrap()
            .summary(None);
        assert_eq!(waiting["calendar_wait"]["krx"]["open_days"], 2);
        assert_eq!(waiting["reason"], "calendar_wait_stalled");
        assert_eq!(waiting["blocker_count"], s["blocker_count"]);
        v["coverage_complete"] = json!(true);
        save(&root, true, &v);
        assert_eq!(
            campaign(root.str(), OWNERS[1], &manifests)
                .err()
                .unwrap()
                .1,
            "inconsistent_checkpoint"
        );
        v["coverage_complete"] = json!(false);
        v["frozen_work_ref"] = json!("0".repeat(64));
        save(&root, true, &v);
        assert!(campaign(root.str(), OWNERS[1], &manifests).is_err());
    }
    fn scope_blocked_kr() -> Value {
        let mut v = serde_json::to_value(crate::candle_store::UpdateProgress::default()).unwrap();
        v["campaign_id"] = json!("kr-equity-2026-12-11-1796987400001");
        v["target_date"] = json!("2026-12-11");
        v["updated_at"] = json!("2026-12-11T11:10:00.001481158+00:00");
        v["unresolved_count"] = json!(1);
        v["stopped_because"] = json!("scope_blocked");
        v["scope_blocks"] = json!({"universe:listing_validity":{"scope":"universe:listing_validity",
            "reason":"listing_validity_unavailable:GenerationBusy: parser occupied"}});
        v["denominator"] = Value::Null;
        v["frozen_work_ref"] = json!("");
        v["coordinates"] = json!({});
        v
    }

    #[test]
    fn real_kr_scope_blocked_checkpoint_is_a_normal_blocked_state() {
        let root = Root::new();
        let manifests = ManifestCache::default();
        save(&root, true, &scope_blocked_kr());
        let s = campaign(root.str(), OWNERS[1], &manifests).unwrap().summary(None);
        assert_eq!(s["availability"], "available");
        assert_eq!(s["coverage_state"], "blocked");
        assert_eq!(s["reason"], "campaign_scope_blocked");
        assert_eq!(s["stopped_reason"], "scope_blocked");
        assert_eq!(s["blocker_count"], 1);
        assert!(s["total"].is_null());
    }

    #[test]
    fn corrupt_scope_blocked_variants_stay_fail_closed() {
        let root = Root::new();
        let manifests = ManifestCache::default();
        let cases: [(&str, Value); 5] = [
            ("campaign_id", json!("")),
            ("updated_at", json!("")),
            ("total", json!(1)),
            ("denominator", json!({"coordinates_count":1})),
            ("scope_blocks", json!({})),
        ];
        for (key, value) in cases {
            let mut v = scope_blocked_kr();
            v[key] = value;
            if key == "scope_blocks" {
                v["unresolved_count"] = json!(0);
            }
            save(&root, true, &v);
            let error = campaign(root.str(), OWNERS[1], &manifests).err();
            assert!(error.is_some(), "{key} must not be accepted");
        }
        let mut v = scope_blocked_kr();
        v["coordinates"] = json!({"krx:a:D":{}});
        save(&root, true, &v);
        assert_eq!(
            campaign(root.str(), OWNERS[1], &manifests).err().unwrap().1,
            "inconsistent_checkpoint"
        );
    }

    #[test]
    fn large_native_checkpoints_are_readable_for_both_markets() {
        let root = Root::new();
        for kr in [true, false] {
            let mut value = fixture(&root, kr);
            if !kr { value["unresolved_count"] = json!(0); }
            let mut bytes = serde_json::to_vec(&value).unwrap();
            bytes.resize((8 << 20) + 1024, b' ');
            let path = root.0.join("candle-store").join(if kr { "_update.json" } else { "_us_update.json" });
            std::fs::write(&path, bytes).unwrap();
            assert!(campaign(root.str(), if kr { OWNERS[1] } else { OWNERS[2] }, &ManifestCache::default()).is_ok());
            File::create(&path).unwrap().set_len(CHECKPOINT_CAP as u64 + 1).unwrap();
            assert_eq!(read_file(&path, CHECKPOINT_CAP).unwrap_err().0, "too_large");
        }
    }

    #[tokio::test]
    async fn period_owner_is_refreshed_and_unread_generations_do_not_accumulate() {
        let root = Root::new();
        let mut value = fixture(&root, false);
        value["unresolved_count"] = json!(0);
        std::fs::write(root.0.join("candle-store/_us_period_update.json"), value.to_string()).unwrap();
        let engine = engine(&root);
        let cache = engine.candle_ingestion.observations.clone();
        cache.ensure(engine.clone()).await.unwrap();
        cache.wait_all_owners_idle().await;
        assert_eq!(cache.summary().unwrap()["ingestion_observability"][OWNERS[3]]["availability"], "available");
        for _ in 0..3 {
            cache.reset_owner_refreshed();
            cache.ensure(engine.clone()).await.unwrap();
            // Warm ensure returns immediately; wait for each owner permit itself.
            cache.wait_all_owners_idle().await;
        }
        assert!(cache.state.lock().unwrap().snapshots.is_empty());
        let first = cache.page(PageQuery::parse(None, false).unwrap()).unwrap();
        cache.reset_owner_refreshed();
        cache.ensure(engine.clone()).await.unwrap();
        cache.wait_all_owners_idle().await;
        assert!(cache.state.lock().unwrap().snapshots.iter().any(|block| block.id == first["snapshot_id"]));
    }

    #[test]
    fn kr_generation_busy_coordinate_keeps_summary_and_page_available() {
        let root = Root::new();
        let mut checkpoint = fixture(&root, true);
        let mut busy = row("a", true);
        busy["campaign_id"] = json!("campaign-current");
        busy["source"] = json!("");
        busy["ls_attempts"] = json!(0);
        busy["kis_attempts"] = json!(0);
        busy["last_error_class"] = json!("generation_busy");
        busy["last_error"] = json!("GenerationBusy: parser occupied");
        let mut complete = row("b", true);
        complete["campaign_id"] = json!("campaign-current");
        complete["coverage_state"] = json!("complete_ls");
        complete["source"] = json!("ls");
        complete["last_error_class"] = json!("");
        complete["last_error"] = json!("");
        complete["was_isolated"] = json!(false);
        checkpoint["coordinates"] = json!({
            "campaign-current:equity:kr:krx:a:D:D:2026-09-04": busy,
            "campaign-current:equity:kr:krx:b:D:D:2026-09-04": complete,
        });
        save(&root, true, &checkpoint);

        let block = campaign(root.str(), OWNERS[1], &ManifestCache::default()).unwrap();
        let summary = block.summary(None);
        assert_eq!(summary["availability"], "available");
        assert_eq!(summary["coverage_complete"], false);
        assert_eq!(block.rows.len(), 2);
        let rows: Vec<Value> = block
            .rows
            .iter()
            .map(|row| serde_json::from_str(&block.text(row)).unwrap())
            .collect();
        let busy = rows.iter().find(|row| row["symbol"] == "a").unwrap();
        assert_eq!(busy["source"], Value::Null);
        assert_eq!(busy["source_reason"], "not_recorded");
        assert_eq!(busy["last_error_class"], "generation_busy");
        assert_eq!(busy["coverage_state"], "missing_retryable");
        assert!(!busy.to_string().contains("parser occupied"));
        assert_eq!(
            rows.iter().find(|row| row["symbol"] == "b").unwrap()["source"],
            "ls"
        );
        let cache = ProjectionCache::default();
        cache.state.lock().unwrap().current.insert(
            OWNERS[1],
            Cached {
                block: Some(block),
                failure: None,
                block_refreshed: None,
                stamps: None,
                last_full_verified: None,
            },
        );
        let page = cache
            .page(
                PageQuery::parse(
                    Some("owner=kr_incremental&error_class=generation_busy&source=none"),
                    true,
                )
                .unwrap(),
            )
            .unwrap();
        assert_eq!(page["total"], 1);
        assert_eq!(page["rows"][0]["last_error_class"], "generation_busy");
    }
    #[test]
    fn p5f4_label_unverified_coordinate_keeps_summary_and_page_available() {
        let root = Root::new();
        let mut checkpoint = fixture(&root, true);
        let mut held = row("a", true);
        held["campaign_id"] = json!("campaign-current");
        held["source"] = json!("kis");
        held["last_error_class"] = json!("label_unverified");
        held["last_error"] = json!("label_unverified: unverified minute label");
        checkpoint["coordinates"] = json!({
            "campaign-current:equity:kr:krx:a:D:D:2026-09-04": held,
        });
        save(&root, true, &checkpoint);

        let block = campaign(root.str(), OWNERS[1], &ManifestCache::default()).unwrap();
        let summary = block.summary(None);
        assert_eq!(summary["availability"], "available");
        assert_eq!(summary["coverage_complete"], false);
        let cache = ProjectionCache::default();
        cache.state.lock().unwrap().current.insert(
            OWNERS[1],
            Cached {
                block: Some(block),
                failure: None,
                block_refreshed: None,
                stamps: None,
                last_full_verified: None,
            },
        );
        let page = cache
            .page(
                PageQuery::parse(
                    Some("owner=kr_incremental&error_class=label_unverified&source=kis"),
                    true,
                )
                .unwrap(),
            )
            .unwrap();
        assert_eq!(page["total"], 1);
        assert_eq!(page["rows"][0]["last_error_class"], "label_unverified");
        assert_eq!(page["rows"][0]["coverage_state"], "missing_retryable");
        assert_eq!(page["rows"][0]["source"], "kis");
        assert!(!page.to_string().contains("unverified minute label"));
    }
    #[test]
    fn us_retained_origin_inflight_precedence_and_proofs() {
        let root = Root::new();
        let mut v = fixture(&root, false);
        v["next_leg"] = json!(2);
        v["done"] = json!(2);
        v["execution_settled"] = json!(true);
        v["unresolved_count"] = json!(1);
        let old = row("AAPL", false);
        let key = "us:regular:AAPL:D:D:2026-09-04";
        v["isolated"] = json!({key:{"state":old,"leg":{"symbol":{"symbol":"AAPL"},"period":"D","bucket_id":"D:2026-09-04"}}});
        let mut current = old.clone();
        current["ls_attempts"] = json!(1);
        v["inflight"] = json!({"state":current,"leg":{"symbol":{"symbol":"AAPL"},"period":"D","bucket_id":"D:2026-09-04"}});
        save(&root, false, &v);
        let b = campaign(root.str(), OWNERS[2], &ManifestCache::default()).unwrap();
        let s = b.summary(None);
        assert_eq!(s["coverage_rate_percent"], 100.0);
        assert_eq!(s["coverage_complete"], false);
        assert_eq!(s["retained_unresolved_count"], 1);
        assert_eq!(b.rows.len(), 1);
        let row: Value = serde_json::from_str(&b.text(&b.rows[0])).unwrap();
        assert_eq!(row["origin_campaign_id"], "campaign-old");
        assert_eq!(row["snapshot_campaign_id"], "campaign-current");
        assert_eq!(row["attempts"]["ls"], 1);
        assert_eq!(row["proof_ids"], json!(["p1", "p2"]));
        assert!(row["tx_id"].is_null());
        assert!(!row.to_string().contains("SECRET"));
    }
    #[test]
    fn b33b_s2d_two_lives_project_and_filter_independently() {
        let root = Root::new();
        let mut checkpoint = fixture(&root, false);
        checkpoint["next_leg"] = json!(2);
        checkpoint["done"] = json!(2);
        checkpoint["execution_settled"] = json!(true);
        checkpoint["unresolved_count"] = json!(2);
        let old_key = "cik-0001500435__sym-GPRO__g-001";
        let new_key = "cik-0001500435__sym-GPRO__g-002";
        let old_coordinate = format!("us:regular:GPRO:{old_key}:D:D:2026-09-04");
        let new_coordinate = format!("us:regular:GPRO:{new_key}:D:D:2026-09-04");
        let state = row("GPRO", false);
        let leg = |security_key: &str| {
            json!({"symbol":{"symbol":"GPRO"},"period":"D","bucket_id":"D:2026-09-04","security_key":security_key})
        };
        let mut isolated = serde_json::Map::new();
        isolated.insert(old_coordinate, json!({"state":state.clone(),"leg":leg(old_key)}));
        isolated.insert(new_coordinate, json!({"state":state,"leg":leg(new_key)}));
        checkpoint["isolated"] = Value::Object(isolated);
        save(&root, false, &checkpoint);

        let block = campaign(root.str(), OWNERS[2], &ManifestCache::default()).unwrap();
        assert_eq!(block.rows.len(), 2);
        let decoded: Vec<Value> = block
            .rows
            .iter()
            .map(|row| serde_json::from_str(&block.text(row)).unwrap())
            .collect();
        assert!(decoded.iter().any(|row| {
            row["security_key"] == json!(old_key) && row["display_symbol"] == json!("GPRO")
        }));
        assert!(decoded.iter().any(|row| {
            row["security_key"] == json!(new_key) && row["display_symbol"] == json!("GPRO")
        }));
        assert_ne!(decoded[0]["row_id"], decoded[1]["row_id"]);

        // `security_key` is an accepted query filter and each life filters alone.
        assert!(PageQuery::parse(
            Some(&format!("owner=us_incremental&security_key={old_key}")),
            true,
        )
        .is_ok());
        let filter = BTreeMap::from([("security_key".to_string(), old_key.to_string())]);
        let selected: Vec<&Row> = block.rows.iter().filter(|row| row.matches(&block.table, &filter)).collect();
        assert_eq!(selected.len(), 1);
        assert_eq!(
            serde_json::from_str::<Value>(&block.text(selected[0])).unwrap()["security_key"],
            json!(old_key)
        );
    }

    /// C3(PLAN-v0.3 §3.3): 레그 직전 판정의 `target_removed` 정산은 관측에서도 결손이
    /// 아니라 분모 안의 정산으로 읽힌다(국장 완료 합계·미장 미해결 계수와 일치).
    #[test]
    fn c3_target_removed_coordinates_are_settled_not_gaps() {
        let proof = json!([format!("collection_targets:{}", "d".repeat(64))]);
        let root = Root::new();
        let mut checkpoint = fixture(&root, true);
        let mut removed = row("a", true);
        removed["campaign_id"] = json!("campaign-current");
        removed["coverage_state"] = json!("target_removed");
        removed["source"] = json!("");
        removed["last_error_class"] = json!("target_removed");
        removed["last_error"] = json!("");
        removed["proof_ids"] = proof.clone();
        removed["was_isolated"] = json!(false);
        let mut complete = row("b", true);
        complete["campaign_id"] = json!("campaign-current");
        complete["coverage_state"] = json!("complete_ls");
        complete["source"] = json!("ls");
        complete["last_error_class"] = json!("");
        complete["last_error"] = json!("");
        complete["was_isolated"] = json!(false);
        checkpoint["coordinates"] = json!({
            "campaign-current:equity:kr:krx:a:D:D:2026-09-04": removed,
            "campaign-current:equity:kr:krx:b:D:D:2026-09-04": complete,
        });
        checkpoint["done"] = json!(2);
        checkpoint["settled_count"] = json!(2);
        checkpoint["execution_settled"] = json!(true);
        checkpoint["coverage_complete"] = json!(true);
        checkpoint["unresolved_count"] = json!(0);
        checkpoint["coverage_counts"] = json!({"complete_ls": 1, "target_removed": 1});
        save(&root, true, &checkpoint);
        let block = campaign(root.str(), OWNERS[1], &ManifestCache::default()).unwrap();
        assert_eq!(block.summary(None)["coverage_complete"], true);
        assert_eq!(block.rows.len(), 2);

        let root = Root::new();
        let mut checkpoint = fixture(&root, false);
        checkpoint["next_leg"] = json!(2);
        checkpoint["done"] = json!(2);
        checkpoint["execution_settled"] = json!(true);
        checkpoint["unresolved_count"] = json!(0);
        let key = "us:regular:AAPL:D:D:2026-09-04";
        let mut state = row("AAPL", false);
        state["coverage_state"] = json!("target_removed");
        state["source"] = json!("");
        state["last_error_class"] = json!("target_removed");
        state["proof_ids"] = proof;
        let state = serde_json::to_value(
            serde_json::from_value::<crate::candle_store::UpdateCoordinateState>(state).unwrap(),
        )
        .unwrap();
        checkpoint["isolated"] = json!({key:{"state":state,"leg":{"symbol":{"symbol":"AAPL"},"period":"D","bucket_id":"D:2026-09-04"}}});
        save(&root, false, &checkpoint);
        let block = campaign(root.str(), OWNERS[2], &ManifestCache::default()).unwrap();
        assert_eq!(block.summary(None)["retained_unresolved_count"], 0);
        assert!(PageQuery::parse(Some("owner=us_incremental&coverage_state=target_removed&error_class=target_removed"), true).is_ok());
    }
    #[test]
    fn n15_e_supply_unavailable_retained_us_coordinate_projects_and_filters() {
        let root = Root::new();
        let mut checkpoint = fixture(&root, false);
        checkpoint["next_leg"] = json!(2);
        checkpoint["done"] = json!(2);
        checkpoint["execution_settled"] = json!(true);
        checkpoint["unresolved_count"] = json!(1);
        let key = "us:regular:AAPL:D:D:2026-09-04";
        let mut state = row("AAPL", false);
        state["coverage_state"] = json!("supply_unavailable");
        state["last_error_class"] = json!("supply_unavailable");
        let state = serde_json::to_value(
            serde_json::from_value::<crate::candle_store::UpdateCoordinateState>(state).unwrap(),
        )
        .unwrap();
        checkpoint["isolated"] = json!({key:{"state":state,"leg":{"symbol":{"symbol":"AAPL"},"period":"D","bucket_id":"D:2026-09-04"}}});
        save(&root, false, &checkpoint);
        let block = campaign(root.str(), OWNERS[2], &ManifestCache::default()).unwrap();
        let summary = block.summary(None);
        assert_eq!(summary["retained_unresolved_count"], 1);
        assert_eq!(summary["coverage_complete"], false);
        let coordinate: Value = serde_json::from_str(&block.text(&block.rows[0])).unwrap();
        assert_eq!(coordinate["coverage_state"], "supply_unavailable");
        assert_eq!(coordinate["last_error_class"], "supply_unavailable");
        assert!(PageQuery::parse(Some("owner=us_incremental&coverage_state=supply_unavailable&error_class=supply_unavailable"), true).is_ok());
    }
    #[tokio::test]
    async fn mk1_fix1_credential_unavailable_coordinates_remain_queryable() {
        for kr in [true, false] {
            let root = Root::new();
            let mut checkpoint = fixture(&root, kr);
            let symbol = if kr { "a" } else { "AAPL" };
            let mut failed = row(symbol, kr);
            failed["last_error_class"] = json!("credential_unavailable");
            if kr {
                checkpoint["coordinates"] = json!({
                    "campaign-old:equity:kr:krx:a:D:D:2026-09-04":failed,
                    "campaign-old:equity:kr:krx:b:D:D:2026-09-04":row("b", true)
                });
            } else {
                checkpoint["isolated"] = json!({
                    "us:regular:AAPL:D:D:2026-09-04":{"state":failed,"leg":{"symbol":{"symbol":"AAPL"},"period":"D","bucket_id":"D:2026-09-04"}},
                    "us:regular:MSFT:D:D:2026-09-04":{"state":row("MSFT", false),"leg":{"symbol":{"symbol":"MSFT"},"period":"D","bucket_id":"D:2026-09-04"}}
                });
            }
            save(&root, kr, &checkpoint);
            let state = engine(&root);
            let owner = if kr { OWNERS[1] } else { OWNERS[2] };
            let Json(page) = coordinates_handler(
                State(state.clone()),
                RawQuery(Some(format!("owner={owner}"))),
            )
            .await
            .unwrap();
            assert_eq!(page["total"], 2);
            assert!(page["rows"]
                .as_array()
                .unwrap()
                .iter()
                .any(|r| r["last_error_class"] == "credential_unavailable"));
            let Json(filtered) = coordinates_handler(
                State(state),
                RawQuery(Some(format!(
                    "owner={owner}&error_class=credential_unavailable"
                ))),
            )
            .await
            .unwrap();
            assert_eq!(filtered["total"], 1);
        }
    }
    #[test]
    fn query_and_immutable_cursor_boundaries() {
        for q in [
            "limit=0",
            "limit=-1",
            "limit=201",
            "limit=1&limit=2",
            "state=bogus",
            "path=/tmp",
            "cursor=x&cursor=y",
        ] {
            assert_eq!(
                PageQuery::parse(Some(q), false).err().unwrap().1,
                "invalid_query"
            );
        }
        let cache = ProjectionCache::default();
        let mut rows = Vec::new();
        let mut interner = RowInterner::default();
        for i in 0..201 {
            rows.push(Row::new(
                format!("r{i:03}"),
                json!({"request_id":i}),
                BTreeMap::new(),
                &mut interner,
            ));
        }
        let block = Block::new(base("ectl"), rows, "ectl-first".into(), interner).unwrap();
        cache.state.lock().unwrap().current.insert(
            "ectl",
            Cached {
                block: Some(block.clone()),
                failure: None,
                block_refreshed: None,
                stamps: None,
                last_full_verified: None,
            },
        );
        let first = cache
            .page(PageQuery::parse(Some("limit=200"), false).unwrap())
            .unwrap();
        assert_eq!(first["total"], 201);
        assert_eq!(first["returned_count"], 200);
        cache.state.lock().unwrap().snapshots.push_back(block);
        cache.state.lock().unwrap().current.clear();
        let cursor = first["next_cursor"].as_str().unwrap();
        let second = cache
            .page(PageQuery::parse(Some(&format!("limit=200&cursor={cursor}")), false).unwrap())
            .unwrap();
        assert_eq!(second["total"], 201);
        assert_eq!(second["returned_count"], 1);
        assert!(cache
            .page(PageQuery::parse(Some(&format!("limit=100&cursor={cursor}")), false).unwrap())
            .is_err());
        cache.state.lock().unwrap().snapshots.clear();
        assert_eq!(
            cache
                .page(PageQuery::parse(Some(&format!("limit=200&cursor={cursor}")), false).unwrap())
                .err()
                .unwrap()
                .1,
            "snapshot_expired"
        );
    }
    #[tokio::test]
    async fn actual_handlers_preserve_failed_terminal_and_do_not_write() {
        let root = Root::new();
        std::fs::create_dir_all(root.0.join("candle-ingestion")).unwrap();
        let req = json!({"request_id":"failed-1","key":{"asset":"equity_kr","market":"krx","symbol":"005930","timeframe":"D"},"source":"ls","request_source":"consumer_store_miss","seed_depth_days":1,"resolver":null,"state":"failed","attempt":1,"progress_percent":0,"checkpoint":{"cursor":"","resolved_symbol":"005930","rows_written":17,"last_timestamp":null},"error":null,"restarted_from":null,"created_at":"2026-09-04T00:00:00Z","updated_at":"2026-09-04T00:00:00Z"});
        let path = root.0.join("candle-ingestion/requests.json");
        std::fs::write(
            &path,
            json!({"schema_version":2,"requests":[req]}).to_string(),
        )
        .unwrap();
        let state = engine(&root);
        // Service startup is allowed to migrate the durable request ledger.
        // The read-only guarantee begins after that recovery boundary and
        // covers the actual summary/page/status GET handlers below.
        let before = std::fs::read(&path).unwrap();
        let Json(summary) = summary_handler(State(state.clone())).await.unwrap();
        assert_eq!(
            summary["ingestion_observability"]["ectl"]["terminal_complete"],
            true
        );
        assert_eq!(
            summary["ingestion_observability"]["ectl"]["coverage_complete"],
            false
        );
        let Json(page) = requests_handler(State(state.clone()), RawQuery(None))
            .await
            .unwrap();
        assert_eq!(page["rows"][0]["durable_rows_written"], 17);
        let Json(status) = crate::candle_ingestion::status_handler(State(state.clone())).await;
        assert_eq!(status["schema_version"], 3);
        assert_eq!(status["consumer_store_miss_cohort"]["complete"], true);
        assert_eq!(
            status["consumer_store_miss_cohort"]["terminal_complete"],
            true
        );
        assert_eq!(
            status["consumer_store_miss_cohort"]["coverage_state"],
            "unavailable"
        );
        assert_eq!(status["requests"].as_array().unwrap().len(), 1);
        assert_eq!(std::fs::read(path).unwrap(), before);
        assert!(state.ls_auth.is_none());
        let state_source = include_str!("state.rs");
        assert!(!state_source.contains("pub auth:"));
        assert!(!state_source.contains("AuthManager"));
        assert!(!root.0.join("candle-store/_update.json").exists());
    }
    #[test]
    fn maximum_fixture_cost_and_caps() {
        let started = Instant::now();
        let mut rows = Vec::new();
        let mut interner = RowInterner::default();
        for i in 0..ROW_CAP {
            rows.push(Row::new(
                format!("r{i:06}"),
                json!({"request_id":format!("r{i:06}")}),
                BTreeMap::new(),
                &mut interner,
            ));
        }
        let block = Block::new(base("ectl"), rows, "ectl-cost".into(), interner).unwrap();
        let cold = started.elapsed();
        let cache = ProjectionCache::default();
        cache.state.lock().unwrap().current.insert(
            "ectl",
            Cached {
                block: Some(block.clone()),
                failure: None,
                block_refreshed: None,
                stamps: None,
                last_full_verified: None,
            },
        );
        let mut times = Vec::new();
        let mut bytes = 0;
        for _ in 0..20 {
            let at = Instant::now();
            let page = cache.page(PageQuery::parse(None, false).unwrap()).unwrap();
            bytes = page.to_string().len();
            times.push(at.elapsed().as_millis());
        }
        times.sort();
        println!("n7s9 maximum rows={} cold_ms={} detail_p95_ms={} payload_bytes={} retained_snapshot_bytes={} csv_reads=0 proof_reads=0 global_ledger_reads=0",ROW_CAP,cold.as_millis(),times[18],bytes,block._charge.0);
        assert!(bytes < PAGE_CAP);
        assert!(block._charge.0 < CACHE_CAP);
        let root = Root::new();
        let path = root.0.join("oversized");
        let file = File::create(&path).unwrap();
        file.set_len(CHECKPOINT_CAP as u64 + 1).unwrap();
        assert_eq!(
            read_file(&path, CHECKPOINT_CAP).err().unwrap().0,
            "too_large"
        );
        let mut giant_interner = RowInterner::default();
        let giant = Row::new(
            "large".into(),
            json!({"proof_ids":["x".repeat(PAGE_CAP)]}),
            BTreeMap::new(),
            &mut giant_interner,
        );
        let interner = giant_interner;
        let large = Block::new(base("ectl"), vec![giant], "ectl-large".into(), interner).unwrap();
        cache.state.lock().unwrap().current.insert(
            "ectl",
            Cached {
                block: Some(large),
                failure: None,
                block_refreshed: None,
                stamps: None,
                last_full_verified: None,
            },
        );
        assert_eq!(
            cache
                .page(PageQuery::parse(None, false).unwrap())
                .err()
                .unwrap()
                .1,
            "detail_too_large"
        );
    }
    #[tokio::test]
    async fn timeout_singleflight_and_warm_gets_do_not_start_new_reads() {
        let root = Root::new();
        let state = engine(&root);
        let cache = state.candle_ingestion.observations.clone();
        let frozen = Instant::now();
        *cache.test_freshness_now.lock().unwrap() = Some(frozen);
        // 벽시계 경쟁 없음: 워커는 시작 직후 게이트에서 멈추므로 호출자들의 10ms
        // 마감은 부하와 무관하게 반드시 projection_timeout 으로 끝나고, 워커 시작·완료는
        // sleep 이 아니라 신호(started / notify_waiters)로 기다린다.
        let hold = cache.worker_gate.hold();
        cache.deadline_ms.store(10, Ordering::SeqCst);
        let mut pending = Vec::new();
        for _ in 0..8 {
            let state = state.clone();
            pending.push(tokio::spawn(
                async move { summary_handler(State(state)).await },
            ));
        }
        for task in pending {
            assert_eq!(
                task.await.unwrap().unwrap_err().1 .0["error"]["code"],
                "projection_timeout"
            );
        }
        cache.wait_workers_started(OWNERS.len()).await;
        assert_eq!(cache.workers_started.load(Ordering::SeqCst), OWNERS.len());
        for owner in OWNERS {
            assert_eq!(cache.worker_starts(owner), 1);
        }
        assert!(summary_handler(State(state.clone())).await.is_err());
        assert_eq!(cache.workers_started.load(Ordering::SeqCst), OWNERS.len());
        drop(hold);
        cache.wait_all_owners_idle().await;
        // The external wait exceeds the real TTL, but it must not advance the
        // cache's freshness clock. A warm GET still observes the first worker.
        std::thread::sleep(REFRESH + Duration::from_millis(20));
        for _ in 0..8 {
            assert!(summary_handler(State(state.clone())).await.is_ok());
            assert!(requests_handler(State(state.clone()), RawQuery(None))
                .await
                .is_ok());
        }
        assert_eq!(cache.workers_started.load(Ordering::SeqCst), OWNERS.len());
        for owner in OWNERS {
            assert_eq!(cache.worker_starts(owner), 1);
        }
        let reads = READS.lock().unwrap();
        let counts: Vec<_> = reads
            .iter()
            .filter(|(path, _)| path.starts_with(&root.0))
            .collect();
        assert_eq!(counts.len(), OWNERS.len() - 1);
        assert!(counts.iter().all(|(_, count)| **count == 1));
        println!("n7s9 repeated GET file_reads={counts:?} singleton_workers_per_owner=1");
    }
    #[tokio::test]
    async fn freshness_ttl_boundary_starts_exactly_one_new_worker() {
        let root = Root::new();
        let state = engine(&root);
        let cache = state.candle_ingestion.observations.clone();
        let frozen = Instant::now();
        *cache.test_freshness_now.lock().unwrap() = Some(frozen);
        assert!(summary_handler(State(state.clone())).await.is_ok());
        assert_eq!(cache.workers_started.load(Ordering::SeqCst), OWNERS.len());
        // A notified GET can return before the blocking workers drop their permits.
        // Acquiring each owner permit proves the first refresh has fully ended.
        cache.wait_all_owners_idle().await;

        *cache.test_freshness_now.lock().unwrap() =
            Some(frozen + REFRESH - Duration::from_nanos(1));
        assert!(summary_handler(State(state.clone())).await.is_ok());
        assert_eq!(cache.workers_started.load(Ordering::SeqCst), OWNERS.len());

        *cache.test_freshness_now.lock().unwrap() = Some(frozen + REFRESH);
        assert!(summary_handler(State(state.clone())).await.is_ok());
        cache.wait_workers_started(2 * OWNERS.len()).await;
        cache.wait_all_owners_idle().await;
        assert_eq!(cache.workers_started.load(Ordering::SeqCst), 2 * OWNERS.len());
        for owner in OWNERS {
            assert_eq!(cache.worker_starts(owner), 2);
        }
        for _ in 0..8 {
            assert!(summary_handler(State(state.clone())).await.is_ok());
        }
        assert_eq!(cache.workers_started.load(Ordering::SeqCst), 2 * OWNERS.len());
    }
    #[tokio::test]
    async fn stale_cache_waits_for_refresh_instead_of_serving_idle_snapshot() {
        let root = Root::new();
        let state = engine(&root);
        let cache = state.candle_ingestion.observations.clone();
        let frozen = Instant::now();
        *cache.test_freshness_now.lock().unwrap() = Some(frozen);
        let Json(first) = summary_handler(State(state.clone())).await.unwrap();
        assert_eq!(first["ingestion_observability"][OWNERS[1]]["reason"], "checkpoint_absent");
        cache.wait_all_owners_idle().await;
        std::fs::write(root.0.join("candle-store/_update.json"), "{").unwrap();
        // Past STALE the caller receives the refreshed snapshot, not the idle one.
        *cache.test_freshness_now.lock().unwrap() = Some(frozen + STALE + Duration::from_secs(6_000));
        let Json(fresh) = summary_handler(State(state.clone())).await.unwrap();
        assert_eq!(
            fresh["ingestion_observability"][OWNERS[1]]["reason"],
            "malformed_checkpoint"
        );
    }
    #[tokio::test]
    async fn owners_refresh_independently_while_one_owner_is_slow() {
        let root = Root::new();
        let mut kr = fixture(&root, true);
        let mut kr_a = row("a", true);
        kr_a["campaign_id"] = json!("campaign-current");
        let mut kr_b = row("b", true);
        kr_b["campaign_id"] = json!("campaign-current");
        kr["coordinates"] = json!({
            "campaign-current:equity:kr:krx:a:D:D:2026-09-04": kr_a,
            "campaign-current:equity:kr:krx:b:D:D:2026-09-04": kr_b,
        });
        save(&root, true, &kr);
        let mut us = fixture(&root, false);
        us["isolated"] = json!({
            "us:regular:AAPL:D:D:2026-09-04": {
                "state": row("AAPL", false),
                "leg": {"symbol":{"symbol":"AAPL"},"period":"D","bucket_id":"D:2026-09-04"},
            },
            "us:regular:MSFT:D:D:2026-09-04": {
                "state": row("MSFT", false),
                "leg": {"symbol":{"symbol":"MSFT"},"period":"D","bucket_id":"D:2026-09-04"},
            },
        });
        save(&root, false, &us);
        std::fs::write(root.0.join("candle-store/_us_period_update.json"), us.to_string()).unwrap();
        let state = engine(&root);
        let cache = state.candle_ingestion.observations.clone();
        let frozen = Instant::now();
        *cache.test_freshness_now.lock().unwrap() = Some(frozen);
        cache.ensure(state.clone()).await.unwrap();
        cache.wait_all_owners_idle().await;
        let snapshot_ids = |cache: &ProjectionCache| -> BTreeMap<&'static str, String> {
            let summary = cache.summary().unwrap();
            OWNERS
                .iter()
                .map(|owner| {
                    let item = &summary["ingestion_observability"][owner];
                    assert_eq!(item["availability"], "available", "{owner}: {item}");
                    (
                        *owner,
                        item["snapshot_id"].as_str().expect("snapshot id").to_owned(),
                    )
                })
                .collect()
        };
        let owner_ages = |cache: &ProjectionCache| -> BTreeMap<&'static str, (u64, bool)> {
            let summary = cache.summary().unwrap();
            OWNERS
                .iter()
                .map(|owner| {
                    let item = &summary["ingestion_observability"][owner];
                    (
                        *owner,
                        (
                            item["projection_age_ms"].as_u64().expect("age"),
                            item["projection_stale"].as_bool().expect("stale"),
                        ),
                    )
                })
                .collect()
        };
        let initial = snapshot_ids(&cache);
        let hold = cache.worker_gate.hold_owner("us_incremental");
        let fast = [OWNERS[0], OWNERS[1], OWNERS[3]];
        let mut previous = initial.clone();
        for cycle in 1..=2 {
            *cache.test_freshness_now.lock().unwrap() = Some(frozen + REFRESH * cycle);
            cache.ensure(state.clone()).await.unwrap();
            if cycle == 1 {
                cache.wait_owner_started("us_incremental", 2).await;
            }
            for owner in fast {
                cache.wait_owner_idle(owner).await;
            }
            let ids = snapshot_ids(&cache);
            for owner in fast {
                assert_ne!(
                    ids[owner], previous[owner],
                    "{owner} must publish a new snapshot on cycle {cycle}"
                );
            }
            assert_eq!(
                ids["us_incremental"], initial["us_incremental"],
                "slow owner keeps its old snapshot while gated"
            );
            let ages = owner_ages(&cache);
            for owner in fast {
                assert!(ages[owner].0 <= 15_000, "{owner} age {:?}", ages[owner]);
                assert!(!ages[owner].1, "{owner} must not be stale");
            }
            assert!(!ages["us_incremental"].1, "slow owner is not stale before STALE");
            previous = ids;
            assert_eq!(cache.worker_starts("us_incremental"), 2);
            cache.ensure(state.clone()).await.unwrap();
            assert_eq!(
                cache.worker_starts("us_incremental"),
                2,
                "slow owner permit still blocks a duplicate worker"
            );
        }
        let stale_now = frozen + STALE + Duration::from_millis(1);
        *cache.test_freshness_now.lock().unwrap() = Some(stale_now);
        let fast_before_stale = previous.clone();
        let slow_before_stale = initial["us_incremental"].clone();
        let waiter = tokio::spawn({
            let cache = cache.clone();
            let state = state.clone();
            async move { cache.ensure(state).await }
        });
        for owner in fast {
            cache.wait_owner_started(owner, 4).await;
            cache.wait_owner_idle(owner).await;
        }
        for _ in 0..20 {
            tokio::task::yield_now().await;
        }
        assert!(
            !waiter.is_finished(),
            "warm STALE wait must not exit on a fast owner's notification while the slow owner is stale"
        );
        let mut extra = Vec::new();
        for _ in 0..4 {
            let cache = cache.clone();
            let state = state.clone();
            extra.push(tokio::spawn(async move { cache.ensure(state).await }));
        }
        for _ in 0..20 {
            tokio::task::yield_now().await;
        }
        assert_eq!(
            cache.worker_starts("us_incremental"),
            2,
            "concurrent ensure calls must not spawn a duplicate slow-owner worker"
        );
        let ids = snapshot_ids(&cache);
        for owner in fast {
            assert_ne!(
                ids[owner], fast_before_stale[owner],
                "{owner} refreshes while the slow owner is stale"
            );
        }
        assert_eq!(ids["us_incremental"], slow_before_stale);
        let ages = owner_ages(&cache);
        for owner in fast {
            assert!(ages[owner].0 <= 15_000, "{owner} age {:?}", ages[owner]);
            assert!(!ages[owner].1, "{owner} must stay fresh while the slow owner is stale");
        }
        assert!(
            ages["us_incremental"].0 > 15_000,
            "slow owner age {:?}",
            ages["us_incremental"]
        );
        assert!(ages["us_incremental"].1, "slow owner must be reported stale");
        drop(hold);
        waiter.await.unwrap().unwrap();
        for task in extra {
            task.await.unwrap().unwrap();
        }
        cache.wait_owner_idle("us_incremental").await;
        let ids = snapshot_ids(&cache);
        assert_ne!(ids["us_incremental"], slow_before_stale);
        let ages = owner_ages(&cache);
        assert!(
            !ages["us_incremental"].1,
            "slow owner must recover immediately after release: {:?}",
            ages["us_incremental"]
        );
        assert!(ages["us_incremental"].0 <= 15_000);
        for owner in OWNERS {
            assert!(!ages[owner].1, "{owner} must be fresh after recovery");
        }
        assert_eq!(cache.worker_starts("us_incremental"), 2);
    }
    #[tokio::test]
    async fn failed_refresh_preserves_block_age_and_degraded_reason() {
        let root = Root::new();
        let mut kr = fixture(&root, true);
        let mut kr_a = row("a", true);
        kr_a["campaign_id"] = json!("campaign-current");
        let mut kr_b = row("b", true);
        kr_b["campaign_id"] = json!("campaign-current");
        kr["coordinates"] = json!({
            "campaign-current:equity:kr:krx:a:D:D:2026-09-04": kr_a,
            "campaign-current:equity:kr:krx:b:D:D:2026-09-04": kr_b,
        });
        save(&root, true, &kr);
        let mut us = fixture(&root, false);
        us["isolated"] = json!({
            "us:regular:AAPL:D:D:2026-09-04": {
                "state": row("AAPL", false),
                "leg": {"symbol":{"symbol":"AAPL"},"period":"D","bucket_id":"D:2026-09-04"},
            },
            "us:regular:MSFT:D:D:2026-09-04": {
                "state": row("MSFT", false),
                "leg": {"symbol":{"symbol":"MSFT"},"period":"D","bucket_id":"D:2026-09-04"},
            },
        });
        save(&root, false, &us);
        std::fs::write(root.0.join("candle-store/_us_period_update.json"), us.to_string()).unwrap();
        let state = engine(&root);
        let cache = state.candle_ingestion.observations.clone();
        let frozen = Instant::now();
        *cache.test_freshness_now.lock().unwrap() = Some(frozen);
        cache.ensure(state.clone()).await.unwrap();
        cache.wait_all_owners_idle().await;
        let first = cache.summary().unwrap();
        let kr_first = &first["ingestion_observability"]["kr_incremental"];
        assert_eq!(kr_first["availability"], "available");
        let prior_snapshot = kr_first["snapshot_id"].as_str().unwrap().to_owned();
        std::fs::write(root.0.join("candle-store/_update.json"), "{").unwrap();
        let stale_now = frozen + STALE + Duration::from_millis(1);
        *cache.test_freshness_now.lock().unwrap() = Some(stale_now);
        let Json(summary) = summary_handler(State(state.clone())).await.unwrap();
        let kr_after = &summary["ingestion_observability"]["kr_incremental"];
        assert_eq!(kr_after["availability"], "available");
        assert_eq!(kr_after["snapshot_id"], prior_snapshot);
        assert_eq!(kr_after["degraded_reason"], "malformed_checkpoint");
        assert!(kr_after["projection_age_ms"].as_u64().unwrap() > 15_000);
        assert_eq!(kr_after["projection_stale"], true);
        assert_eq!(
            cache.state.lock().unwrap().owner_refreshed("kr_incremental"),
            Some(stale_now)
        );
        let starts = cache.worker_starts("kr_incremental");
        let Json(again) = summary_handler(State(state.clone())).await.unwrap();
        assert_eq!(cache.worker_starts("kr_incremental"), starts);
        let kr_again = &again["ingestion_observability"]["kr_incremental"];
        assert_eq!(kr_again["snapshot_id"], prior_snapshot);
        assert_eq!(kr_again["degraded_reason"], "malformed_checkpoint");
        assert!(kr_again["projection_age_ms"].as_u64().unwrap() > 15_000);
        assert_eq!(kr_again["projection_stale"], true);
        cache.wait_all_owners_idle().await;
    }
    #[test]
    fn manifest_cache_separates_minute_retention_by_owner_flags() {
        let root = Root::new();
        let manifest = json!([
            {},
            [{
                "symbol":{"symbol":"AAPL","exchcd":"82","exchange":"NAS","active":true,"source":[]},
                "period":"5m","tier":"Hot","daily_back_days":1,
                "target_date":"2026-09-04","bucket_id":"D:2026-09-04",
            }],
        ]);
        let bytes = manifest.to_string().into_bytes();
        let reference = hash(&bytes);
        std::fs::write(
            root.0
                .join("candle-store/update-campaigns")
                .join(format!("{reference}.json")),
            &bytes,
        )
        .unwrap();
        let mut checkpoint = fixture(&root, false);
        let key = "us:regular:AAPL:5m:D:2026-09-04";
        checkpoint["frozen_work_ref"] = json!(reference);
        checkpoint["denominator"]["coordinates_count"] = json!(1);
        checkpoint["legs_total"] = json!(1);
        checkpoint["unresolved_count"] = json!(1);
        checkpoint["done"] = json!(0);
        checkpoint["next_leg"] = json!(0);
        checkpoint["journal"] = json!({"settled": {key: true}});
        let mut state = row("AAPL", false);
        state["timeframe"] = json!("5m");
        checkpoint["isolated"] = json!({key: {
            "state": state,
            "leg": {
                "symbol": {"symbol": "AAPL"},
                "period": "5m",
                "bucket_id": "D:2026-09-04",
                "target_date": "2026-09-04",
            },
        }});
        save(&root, false, &checkpoint);
        std::fs::copy(
            root.0.join("candle-store/_us_update.json"),
            root.0.join("candle-store/_us_period_update.json"),
        )
        .unwrap();
        let manifests = ManifestCache::default();
        let period = campaign(root.str(), OWNERS[3], &manifests).unwrap();
        assert!(period.minute_work.is_none());
        let us = campaign(root.str(), OWNERS[2], &manifests).unwrap();
        let work = us.minute_work.as_ref().expect("us_incremental minute_work");
        assert_eq!(work.completed, 1);
    }
    #[test]
    fn immutable_manifest_cache_detects_changed_file_and_byte_cap() {
        let root = Root::new();
        let v = fixture(&root, true);
        save(&root, true, &v);
        let manifests = ManifestCache::default();
        let b = campaign(root.str(), OWNERS[1], &manifests).unwrap();
        let id = b.id.clone();
        let b2 = campaign(root.str(), OWNERS[1], &manifests).unwrap();
        assert_ne!(id, b2.id);
        let path = root
            .0
            .join("candle-store/update-campaigns")
            .join(format!("{}.json", v["frozen_work_ref"].as_str().unwrap()));
        assert_eq!(READS.lock().unwrap().get(&path), Some(&1));
        std::fs::write(&path, "[]").unwrap();
        assert_eq!(
            campaign(root.str(), OWNERS[1], &manifests)
                .err()
                .unwrap()
                .1,
            "manifest_hash_mismatch"
        );
        let file = File::create(path).unwrap();
        file.set_len(MANIFEST_CAP as u64 + 1).unwrap();
        assert_eq!(
            campaign(root.str(), OWNERS[1], &manifests)
                .err()
                .unwrap()
                .0,
            "too_large"
        );
    }
    #[test]
    fn collector_sized_files_and_three_retained_generations() {
        let root = Root::new();
        let count = 13_347;
        let mut checkpoint = fixture(&root, true);
        let mut coordinates = serde_json::Map::new();
        let tasks: Vec<_> = (0..count).map(|i| {
            let symbol = format!("{i:06}");
            let period = if i + 1 == count { "Y" } else { "D" };
            let bucket = if period == "Y" { "2025" } else { "2026-09-04" };
            let mut state = row(&symbol, true);
            state["campaign_id"] = json!("campaign-current");
            state["timeframe"] = json!(period);
            state["bucket_id"] = json!(bucket);
            state["last_error_class"] = json!(ERRORS[i % ERRORS.len()]);
            coordinates.insert(format!("campaign-current:equity:kr:krx:{symbol}:{period}:{bucket}"), state);
            let mut task = json!({"venue":"krx","code":symbol,"period":period,"key":format!("krx:{symbol}:{period}")});
            if period == "Y" {
                task["catch_up"] = json!({"start":"2025-01-01","end":"2025-12-31","allowed":["2025"],"missing":["2025"]});
            }
            task
        }).collect();
        let mut manifest = serde_json::to_vec(&tasks).unwrap();
        // Largest reported frozen manifest (US W/M/Y); the checkpoint covers
        // the newer 28.3 MB domestic copy as well as the reported 26.5 MB file.
        manifest.resize(29_191_950, b' ');
        let reference = hash(&manifest);
        std::fs::write(root.0.join("candle-store/update-campaigns").join(format!("{reference}.json")), &manifest).unwrap();
        checkpoint["frozen_work_ref"] = json!(reference);
        checkpoint["denominator"]["coordinates_hash"] = json!(reference);
        checkpoint["denominator"]["coordinates_count"] = json!(count);
        checkpoint["total"] = json!(count);
        checkpoint["unresolved_count"] = json!(count);
        checkpoint["coordinates"] = Value::Object(coordinates);
        let mut bytes = serde_json::to_vec(&checkpoint).unwrap();
        assert!(bytes.len() < 28_251_555);
        bytes.resize(28_251_555, b' ');
        std::fs::write(root.0.join("candle-store/_update.json"), &bytes).unwrap();
        drop((checkpoint, bytes, manifest, tasks));
        let started = Instant::now();
        let manifests = ManifestCache::default();
        let generations: Vec<_> = (0..4).map(|_| campaign(root.str(), OWNERS[1], &manifests).unwrap()).collect();
        for block in &generations {
            assert_eq!(block.rows.len(), count);
            assert_eq!(block.summary(None)["availability"], "available");
        }
        let retained: usize = generations.iter().map(|b| b._charge.0).sum();
        // Rows are interned now, so the old 64 MiB floor no longer measures the
        // fixture. Floor instead: every generation charges at least its row structs and keys.
        assert!(retained >= 4 * count * (std::mem::size_of::<Row>() + 6));
        assert!(retained < CACHE_CAP);
        let descriptors = crate::ingestion_coordinates::test_current_retry_descriptors(root.str(), OWNERS[1]).unwrap();
        assert_eq!(descriptors.len(), count);
        let yearly = descriptors.iter().find(|row| row.timeframe == "Y").unwrap();
        assert_eq!(yearly.bucket_id, "2025");
        assert_eq!(yearly.target_date, "2026-09-04"); // Retry window stays campaign-owned.
        println!("collector_sized checkpoint_bytes=28251555 manifest_bytes=29191950 rows={count} generations=4 retained_bytes={retained} observation_plus_members_ms={}", started.elapsed().as_millis());
    }

    #[test]
    #[ignore = "release measurement of an explicitly supplied read-only copy"]
    fn copied_campaign_release_cost() {
        let root = std::env::var("QA_B_COPIED_ROOT").expect("copied fixture root required");
        let root = std::fs::canonicalize(root).unwrap();
        assert!(root.components().any(|part| part.as_os_str() == ".sol-logs"));
        let manifests = ManifestCache::default();
        let mut blocks = Vec::new();
        for owner in &OWNERS[1..] {
            let started = Instant::now();
            let block = campaign(root.to_str().unwrap(), owner, &manifests).unwrap();
            println!("copied owner={owner} observation_ms={} rows={} retained_bytes={}", started.elapsed().as_millis(), block.rows.len(), block._charge.0);
            let started = Instant::now();
            let descriptors = crate::ingestion_coordinates::test_current_retry_descriptors(root.to_str().unwrap(), owner).unwrap();
            println!("copied owner={owner} expected_members_ms={} reported_members={}", started.elapsed().as_millis(), descriptors.len());
            blocks.push(block);
        }
    }

    #[test]
    #[cfg_attr(debug_assertions, ignore = "multi-GiB cap fixture; explicitly run in release")]
    fn maximum_checkpoint_manifest_projection_cost() {
        let root = Root::new();
        let mut v = fixture(&root, true);
        let tasks:Vec<_>=(0..ROW_CAP).map(|i|json!({"venue":"krx","code":format!("{i:06}"),"period":"D","key":format!("krx:{i:06}:D")})).collect();
        let mut manifest = serde_json::to_vec(&tasks).unwrap();
        assert!(manifest.len() <= MANIFEST_CAP);
        manifest.resize(MANIFEST_CAP, b' ');
        let reference = hash(&manifest);
        std::fs::write(
            root.0
                .join("candle-store/update-campaigns")
                .join(format!("{reference}.json")),
            &manifest,
        )
        .unwrap();
        v["frozen_work_ref"] = json!(reference);
        v["total"] = json!(ROW_CAP);
        v["unresolved_count"] = json!(ROW_CAP);
        v["denominator"]["coordinates_count"] = json!(ROW_CAP);
        let mut checkpoint = serde_json::to_vec(&v).unwrap();
        checkpoint.resize(CHECKPOINT_CAP, b' ');
        std::fs::write(root.0.join("candle-store/_update.json"), checkpoint).unwrap();
        let at = Instant::now();
        let block = campaign(root.str(), OWNERS[1], &ManifestCache::default()).unwrap();
        let cold = at.elapsed();
        println!("n7s9 max_input checkpoint_bytes={} manifest_bytes={} tasks={} cold_ms={} summary_bytes={} retained_bytes={}",CHECKPOINT_CAP,MANIFEST_CAP,ROW_CAP,cold.as_millis(),block.summary.len(),block._charge.0);
        assert!(block.summary.len() < SUMMARY_CAP);
    }
    #[test]
    #[cfg_attr(debug_assertions, ignore = "multi-GiB cap fixture; explicitly run in release")]
    fn combined_maximum_input_projection_cost() {
        let root = Root::new();
        for kr in [true, false] {
            let mut value = fixture(&root, kr);
            let original = root.0.join("candle-store/update-campaigns").join(format!(
                "{}.json",
                value["frozen_work_ref"].as_str().unwrap()
            ));
            let mut manifest = if kr {
                let tasks:Vec<_>=(0..ROW_CAP).map(|i|json!({"venue":"krx","code":format!("{i:06}"),"period":"D","key":format!("krx:{i:06}:D")})).collect();
                value["total"] = json!(ROW_CAP);
                value["unresolved_count"] = json!(ROW_CAP);
                value["denominator"]["coordinates_count"] = json!(ROW_CAP);
                serde_json::to_vec(&tasks).unwrap()
            } else {
                value["unresolved_count"] = json!(0);
                std::fs::read(original).unwrap()
            };
            if !kr {
                let mut parsed: Value = serde_json::from_slice(&manifest).unwrap();
                // The observation-only fixture above uses legacy D:date labels.
                // Expected membership requires the native collector's date label.
                for leg in parsed[1].as_array_mut().unwrap() {
                    leg["bucket_id"] = leg["target_date"].clone();
                }
                value["denominator"]["coordinates_hash"] = json!(hash(&serde_json::to_vec(&parsed[1]).unwrap()));
                manifest = serde_json::to_vec(&parsed).unwrap();
            }
            manifest.resize(MANIFEST_CAP, b' ');
            let reference = hash(&manifest);
            if kr { value["denominator"]["coordinates_hash"] = json!(reference); }
            value["frozen_work_ref"] = json!(reference);
            std::fs::write(
                root.0
                    .join("candle-store/update-campaigns")
                    .join(format!("{reference}.json")),
                manifest,
            )
            .unwrap();
            let mut bytes = serde_json::to_vec(&value).unwrap();
            bytes.resize(CHECKPOINT_CAP, b' ');
            std::fs::write(
                root.0.join("candle-store").join(if kr {
                    "_update.json"
                } else {
                    "_us_update.json"
                }),
                bytes,
            )
            .unwrap();
        }
        std::fs::copy(root.0.join("candle-store/_us_update.json"), root.0.join("candle-store/_us_period_update.json")).unwrap();
        let service = CandleIngestionService::open(root.str()).unwrap();
        let manifests = ManifestCache::default();
        let started = Instant::now();
        let blocks = [
            ectl(&service).unwrap(),
            campaign(root.str(), OWNERS[1], &manifests).unwrap(),
            campaign(root.str(), OWNERS[2], &manifests).unwrap(),
            campaign(root.str(), OWNERS[3], &manifests).unwrap(),
        ];
        for owner in &OWNERS[1..] {
            crate::ingestion_coordinates::test_current_retry_descriptors(root.str(), owner)
                .unwrap_or_else(|error| panic!("{owner}: {error:?}"));
        }
        assert!(blocks.iter().map(|b| b._charge.0).sum::<usize>() < CACHE_CAP);
        println!("n7s9 combined_max_input cold_ms={} checkpoint_bytes_each={} manifest_bytes_each={} kr_tasks={} us_tasks=2 ectl_requests=0 retained_bytes={}",started.elapsed().as_millis(),CHECKPOINT_CAP,MANIFEST_CAP,ROW_CAP,blocks.iter().map(|b|b._charge.0).sum::<usize>());
        // The coordinator records this whole-worker measurement separately;
        // parallel correctness tests must not enforce a CPU scheduling target.
    }

    #[tokio::test]
    async fn bt28_observability_warmup_populates_summary_without_cold_503() {
        let root = Root::new();
        let state = engine(&root);
        let cache = state.candle_ingestion.observations.clone();
        let frozen = Instant::now();
        *cache.test_freshness_now.lock().unwrap() = Some(frozen);
        cache.warmup(state.clone()).await;
        assert_eq!(cache.workers_started.load(Ordering::SeqCst), OWNERS.len());
        for owner in OWNERS {
            assert_eq!(cache.worker_starts(owner), 1);
        }
        let summary = summary_handler(State(state)).await.unwrap().0;
        assert_eq!(summary["schema_version"], 3);
        assert_eq!(
            summary["ingestion_observability"]["ectl"]["availability"],
            "available"
        );
        // Subsequent summary hits warm cache without starting a second worker.
        assert_eq!(cache.workers_started.load(Ordering::SeqCst), OWNERS.len());
    }

    // T-1a: populated=false 상태에서 current에 항목이 있어도 ensure()가 조기 Ok를 반환하지 않고
    //        전 오너 적재 완료(populated=true) 까지 대기함을 검증한다.
    #[tokio::test]
    async fn bt110_cold_partial_current_does_not_shortcircuit_ensure() {
        let root = Root::new();
        let state = engine(&root);
        let cache = state.candle_ingestion.observations.clone();
        cache.deadline_ms.store(50, Ordering::SeqCst);
        // Hold every owner permit so no worker can start and set populated=true.
        let mut _permits = Vec::new();
        for owner in OWNERS {
            _permits.push(cache.owner_permit(owner).lock_owned().await);
        }
        // Inject ectl-only partial state: current is non-empty, populated stays false.
        {
            let mut cs = cache.state.lock().unwrap();
            cs.current.insert(
                "ectl",
                Cached {
                    block: None,
                    failure: Some(Failure("unavailable", "projection_unavailable")),
                    block_refreshed: None,
                    stamps: None,
                    last_full_verified: None,
                },
            );
        }
        // ensure() must NOT return Ok() because populated=false.
        // Without the fix (!current.is_empty() alone) it would return Ok immediately.
        let err = cache.ensure(state.clone()).await.unwrap_err();
        assert_eq!(
            err.1, "projection_timeout",
            "partial cold cache (populated=false) must not short-circuit ensure to Ok"
        );
    }

    // T-1b: 갱신 완료 후 고정되지 않은 구 블록이 snapshots에 누적되지 않음을 검증한다.
    //        (Fix C — per-owner 즉시 교체가 보유 세대를 누적하지 않음)
    #[tokio::test]
    async fn bt110_per_owner_refresh_does_not_leak_unpinned_blocks_to_snapshots() {
        let root = Root::new();
        let state = engine(&root);
        let cache = state.candle_ingestion.observations.clone();
        // First full build.
        cache.ensure(state.clone()).await.unwrap();
        cache.wait_all_owners_idle().await;
        assert!(
            cache.state.lock().unwrap().snapshots.is_empty(),
            "cold build leaked unread blocks to snapshots"
        );
        // Second full refresh replaces all 4 owners; none were pinned.
        cache.reset_owner_refreshed();
        cache.ensure(state.clone()).await.unwrap();
        cache.wait_all_owners_idle().await;
        assert!(
            cache.state.lock().unwrap().snapshots.is_empty(),
            "refresh leaked unpinned superseded blocks to snapshots"
        );
    }

    #[test]
    fn bt72_self_check_warns_only_above_thresholds() {
        let normal_checkpoints = BTreeMap::from([("_us_update.json".to_owned(), 1_024)]);
        let normal_isolated = BTreeMap::from([("us_incremental".to_owned(), 0)]);
        let normal = crate::series_ledger_store::writer::Wf1MetricsSnapshot {
            commits_total: 1,
            last_initial_metadata_page_reads: WF1_PAGE_READS_WARN,
            max_initial_metadata_page_reads: WF1_PAGE_READS_WARN,
        };
        assert_eq!(
            self_check_warnings(&normal_checkpoints, &normal_isolated, normal),
            Vec::<String>::new()
        );

        let oversized_checkpoints =
            BTreeMap::from([("_us_update.json".to_owned(), CHECKPOINT_WARN_BYTES + 1)]);
        let oversized_isolated =
            BTreeMap::from([("us_incremental".to_owned(), ISOLATED_WARN_COUNT + 1)]);
        let exceeded = crate::series_ledger_store::writer::Wf1MetricsSnapshot {
            commits_total: 1,
            last_initial_metadata_page_reads: WF1_PAGE_READS_WARN + 1,
            max_initial_metadata_page_reads: WF1_PAGE_READS_WARN + 1,
        };
        assert_eq!(
            self_check_warnings(&oversized_checkpoints, &oversized_isolated, exceeded),
            vec![
                "checkpoint_size_exceeded:_us_update.json".to_owned(),
                "isolated_count_exceeded:us_incremental".to_owned(),
                "wf1_metadata_page_reads_exceeded".to_owned(),
            ]
        );
    }

    #[test]
    fn bt72_self_check_reads_checkpoint_lengths_and_isolated_totals() {
        let root = Root::new();
        std::fs::write(root.0.join("candle-store/_us_update.json"), b"1234567").unwrap();
        std::fs::write(root.0.join("candle-store/_update.json"), b"12345").unwrap();
        let bytes = checkpoint_bytes(root.str());
        assert_eq!(bytes["_us_update.json"], 7);
        assert_eq!(bytes["_update.json"], 5);
        assert_eq!(bytes["_us_period_update.json"], 0);
        let summary = json!({"ingestion_observability":{
            "us_incremental":{"isolated_total_count":12,"unresolved_count":12},
            "us_period_incremental":{"unresolved_count":3}
        }});
        let isolated = isolated_counts(&summary);
        assert_eq!(isolated["us_incremental"], 12);
        assert_eq!(isolated["us_period_incremental"], 3);
    }

    #[test]
    fn bt138_self_check_splits_retained_and_unresolved_isolated_counts() {
        let root = Root::new();
        let summary = json!({"ingestion_observability":{
            "us_incremental":{"isolated_total_count":0,"unresolved_count":0},
            "us_period_incremental":{"isolated_total_count":1560,"unresolved_count":434}
        }});
        let check = self_check(root.str(), &summary);
        assert_eq!(check["isolated_retained_counts"]["us_period_incremental"], 1560);
        assert_eq!(check["isolated_unresolved_counts"]["us_period_incremental"], 434);
        assert_eq!(check["isolated_counts"], check["isolated_retained_counts"]);
        let warnings = check["warnings"].as_array().unwrap();
        assert!(
            warnings.iter().all(|warning| !warning
                .as_str()
                .is_some_and(|text| text.starts_with("isolated_count_exceeded:"))),
            "{warnings:?}"
        );

        let summary = json!({"ingestion_observability":{
            "us_incremental":{"isolated_total_count":0,"unresolved_count":0},
            "us_period_incremental":{"isolated_total_count":1560,"unresolved_count":1001}
        }});
        let check = self_check(root.str(), &summary);
        assert_eq!(check["isolated_retained_counts"]["us_period_incremental"], 1560);
        assert_eq!(check["isolated_unresolved_counts"]["us_period_incremental"], 1001);
        assert_eq!(check["isolated_counts"], check["isolated_retained_counts"]);
        let warnings = check["warnings"].as_array().unwrap();
        assert!(
            warnings
                .iter()
                .any(|warning| warning == "isolated_count_exceeded:us_period_incremental"),
            "{warnings:?}"
        );
    }

    #[tokio::test]
    async fn bt72_summary_adds_self_check_without_changing_schema_or_owners() {
        let root = Root::new();
        let state = engine(&root);
        let cache = state.candle_ingestion.observations.clone();
        cache.warmup(state.clone()).await;
        let summary = summary_handler(State(state)).await.unwrap().0;
        assert_eq!(summary["schema_version"], 3);
        assert!(summary["ingestion_observability"].is_object());
        assert_eq!(
            summary["self_check"]["checkpoint_bytes"]["_us_update.json"],
            0
        );
        // The process-wide WF-1 counter is shared with other tests, so this
        // check is limited to the fields this fixture owns. Threshold behavior
        // is proved deterministically by bt72_self_check_warns_only_above_thresholds.
        let warnings = summary["self_check"]["warnings"]
            .as_array()
            .expect("self_check.warnings must be an array");
        assert!(
            warnings.iter().all(|warning| {
                warning
                    .as_str()
                    .is_some_and(|text| {
                        !text.starts_with("checkpoint_size_exceeded:")
                            && !text.starts_with("isolated_count_exceeded:")
                    })
            }),
            "{warnings:?}"
        );
    }

    #[test]
    fn bt_ui_12_us_observability_uses_earlier_frozen_at_for_resumed_campaign_started_at() {
        let root = Root::new();
        let frozen_at = "2026-12-11T17:10:31.586Z";
        let mut us = fixture(&root, false);
        us["unresolved_count"] = json!(0);
        us["isolated"] = json!({});
        us["started_at"] = json!("2026-12-19T09:52:02.737Z");
        us["finished_at"] = json!("2026-12-19T09:52:33.332Z");
        us["updated_at"] = json!("2026-12-19T09:52:33.332Z");
        us["next_leg"] = json!(1);
        us["done"] = json!(0);
        us["denominator"]["frozen_at"] = json!(frozen_at);
        let period_path = root.0.join("candle-store/_us_period_update.json");
        std::fs::write(&period_path, us.to_string()).unwrap();
        let period = campaign_summary_for_test(root.str(), "us_period_incremental");
        assert_eq!(period["availability"], "available", "{period}");
        assert_eq!(period["started_at"], frozen_at, "{period}");
        assert_eq!(period["finished_at"], "2026-12-19T09:52:33.332Z");

        // The US daily owner applies the same honest campaign window.
        save(&root, false, &us);
        let daily = campaign_summary_for_test(root.str(), "us_incremental");
        assert_eq!(daily["availability"], "available", "{daily}");
        assert_eq!(daily["started_at"], frozen_at, "{daily}");

        // A genuinely earlier started_at is preserved, not replaced.
        us["started_at"] = json!("2026-12-01T00:00:00Z");
        std::fs::write(&period_path, us.to_string()).unwrap();
        let earlier = campaign_summary_for_test(root.str(), "us_period_incremental");
        assert_eq!(earlier["availability"], "available", "{earlier}");
        assert_eq!(earlier["started_at"], "2026-12-01T00:00:00.000Z");

        // KR keeps its reported value even when later than frozen_at.
        let mut kr = fixture(&root, true);
        kr["started_at"] = json!("2026-12-19T09:52:02.737Z");
        save(&root, true, &kr);
        let kr_summary = campaign_summary_for_test(root.str(), "kr_incremental");
        assert_eq!(kr_summary["availability"], "available", "{kr_summary}");
        assert_eq!(kr_summary["started_at"], "2026-12-19T09:52:02.737Z");

        // Malformed started_at still fails closed rather than being masked.
        us["started_at"] = json!("not-a-time");
        std::fs::write(&period_path, us.to_string()).unwrap();
        let malformed = campaign_summary_for_test(root.str(), "us_period_incremental");
        assert_eq!(malformed["availability"], "invalid");
        assert_eq!(malformed["reason"], "inconsistent_checkpoint");
    }
    fn valid_empty_queue_file(root: &Root) -> std::path::PathBuf {
        let path = root.0.join("candle-ingestion/basis-reimport/queue.json");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(
            &path,
            json!({
                "schema_version": 1,
                "budget_day": "",
                "ls_calls_used": 0,
                "kis_calls_used": 0,
                "items": {}
            })
            .to_string(),
        )
        .unwrap();
        path
    }

    #[tokio::test]
    async fn file_stamp_reuse_skips_unchanged_campaign_sources_and_fails_closed() {
        let root = Root::new();
        let kr = fixture(&root, true);
        save(&root, true, &kr);
        valid_empty_queue_file(&root);
        let root_key = stamp_root_key(root.str());
        TEST_STAMP_NOW_OFFSETS.lock().unwrap().insert(root_key.clone(), 10);
        let state = engine(&root);
        let cache = state.candle_ingestion.observations.clone();
        let frozen = Instant::now();
        *cache.test_freshness_now.lock().unwrap() = Some(frozen);
        cache.ensure(state.clone()).await.unwrap();
        cache.wait_all_owners_idle().await;
        let checkpoint = root.0.join("candle-store/_update.json");
        let manifest = root
            .0
            .join("candle-store/update-campaigns")
            .join(format!("{}.json", kr["frozen_work_ref"].as_str().unwrap()));
        let reads = |path: &std::path::PathBuf| -> usize {
            READS.lock().unwrap().get(path).copied().unwrap_or(0)
        };
        assert_eq!(reads(&checkpoint), 1);
        assert_eq!(reads(&manifest), 1);
        let first = summary_handler(State(state.clone())).await.unwrap().0;
        let snapshot_id = first["ingestion_observability"]["kr_incremental"]["snapshot_id"]
            .as_str()
            .unwrap()
            .to_owned();

        // Unchanged stamps + !racy + < 60 s: no full parse, age advances.
        *cache.test_freshness_now.lock().unwrap() = Some(frozen + REFRESH);
        cache.ensure(state.clone()).await.unwrap();
        cache.wait_all_owners_idle().await;
        assert_eq!(reads(&checkpoint), 1, "unchanged checkpoint must not be re-read");
        assert_eq!(reads(&manifest), 1, "unchanged manifest must not be re-read");
        {
            let state_lock = cache.state.lock().unwrap();
            let cached = &state_lock.current["kr_incremental"];
            assert_eq!(cached.block_refreshed, Some(frozen + REFRESH));
            assert_eq!(
                state_lock.owner_refreshed("kr_incremental"),
                Some(frozen + REFRESH)
            );
            assert!(cached.stamps.is_some());
            assert_eq!(cached.last_full_verified, Some(frozen));
        }
        let unchanged = summary_handler(State(state.clone())).await.unwrap().0;
        assert_eq!(
            unchanged["ingestion_observability"]["kr_incremental"]["snapshot_id"],
            snapshot_id.as_str()
        );

        // 60 s full-verification expiry forces a real reread.
        *cache.test_freshness_now.lock().unwrap() = Some(frozen + Duration::from_secs(60));
        cache.ensure(state.clone()).await.unwrap();
        cache.wait_all_owners_idle().await;
        assert_eq!(reads(&checkpoint), 2, "60 s expiry must re-read the checkpoint");

        // A changed checkpoint stamp forces a reread before the 60 s expiry.
        std::fs::write(&checkpoint, format!("{} ", kr)).unwrap();
        *cache.test_freshness_now.lock().unwrap() = Some(frozen + Duration::from_secs(65));
        cache.ensure(state.clone()).await.unwrap();
        cache.wait_all_owners_idle().await;
        assert_eq!(reads(&checkpoint), 3, "changed checkpoint must be re-read");
        let changed = summary_handler(State(state.clone())).await.unwrap().0;
        let changed_snapshot = changed["ingestion_observability"]["kr_incremental"]["snapshot_id"]
            .as_str()
            .unwrap()
            .to_owned();
        assert_ne!(changed_snapshot, snapshot_id);

        // Corrupt checkpoint: fail-closed refresh failure keeps block/block_refreshed.
        let prev_refresh = cache.state.lock().unwrap().current["kr_incremental"]
            .block_refreshed
            .unwrap();
        std::fs::write(&checkpoint, "{broken").unwrap();
        *cache.test_freshness_now.lock().unwrap() = Some(frozen + Duration::from_secs(70));
        cache.ensure(state.clone()).await.unwrap();
        cache.wait_all_owners_idle().await;
        assert_eq!(reads(&checkpoint), 4, "corrupt checkpoint must be re-read");
        let failed = summary_handler(State(state.clone())).await.unwrap().0;
        let kr_item = &failed["ingestion_observability"]["kr_incremental"];
        assert_eq!(kr_item["availability"], "available");
        assert_eq!(kr_item["degraded_reason"], "malformed_checkpoint");
        assert_eq!(kr_item["snapshot_id"], changed_snapshot.as_str());
        {
            let state_lock = cache.state.lock().unwrap();
            let cached = &state_lock.current["kr_incremental"];
            assert_eq!(cached.block_refreshed, Some(prev_refresh));
            assert_eq!(
                state_lock.owner_refreshed("kr_incremental"),
                Some(frozen + Duration::from_secs(70))
            );
            assert!(cached.failure.is_some());
        }
        TEST_STAMP_NOW_OFFSETS.lock().unwrap().remove(&root_key);

        // Racy stamp (verification instant behind the file ctime) forces a reread.
        let racy_root = Root::new();
        let racy_kr = fixture(&racy_root, true);
        save(&racy_root, true, &racy_kr);
        valid_empty_queue_file(&racy_root);
        let racy_key = stamp_root_key(racy_root.str());
        TEST_STAMP_NOW_OFFSETS.lock().unwrap().insert(racy_key.clone(), 10);
        let racy_state = engine(&racy_root);
        let racy_cache = racy_state.candle_ingestion.observations.clone();
        let racy_frozen = Instant::now();
        *racy_cache.test_freshness_now.lock().unwrap() = Some(racy_frozen);
        racy_cache.ensure(racy_state.clone()).await.unwrap();
        racy_cache.wait_all_owners_idle().await;
        let racy_checkpoint = racy_root.0.join("candle-store/_update.json");
        assert_eq!(reads(&racy_checkpoint), 1);
        TEST_STAMP_NOW_OFFSETS
            .lock()
            .unwrap()
            .insert(racy_key.clone(), -10);
        *racy_cache.test_freshness_now.lock().unwrap() = Some(racy_frozen + REFRESH);
        racy_cache.ensure(racy_state.clone()).await.unwrap();
        racy_cache.wait_all_owners_idle().await;
        assert_eq!(
            reads(&racy_checkpoint),
            2,
            "racy stamp must force the full parse path"
        );
        TEST_STAMP_NOW_OFFSETS.lock().unwrap().remove(&racy_key);
    }

}
