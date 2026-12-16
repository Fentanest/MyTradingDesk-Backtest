//! N7-§9-L full expected-coordinate projection.
//!
//! Membership comes only from the hash/count checked frozen native manifest.
//! Evidence is materialized before the first page and retained immutably; later
//! pages never reopen checkpoint, M2, CSV, proof, WAL, or calendar files.

use crate::{
    series_ledger_store::{Startup, StoreSelection},
    state::EngineState,
};
use axum::{
    extract::{RawQuery, State},
    http::StatusCode,
    Extension, Json,
};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use chrono::{Datelike, NaiveDate, Utc};
use serde::Deserialize;
use serde_json::{json, value::RawValue, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet, HashSet, VecDeque},
    fs::File,
    io::{Read, Write},
    path::Path,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};

const CHECKPOINT_CAP: usize = crate::ingestion_observability::checkpoint::READ_CAP;
const MANIFEST_CAP: usize = crate::ingestion_observability::MANIFEST_CAP;
const PAGE_CAP: usize = 1 << 20;
const ROW_CAP: usize = 100_000;

fn campaign_row_cap(owner: &str) -> usize {
    if owner == "us_incremental" {
        crate::ingestion_observability::checkpoint::US_DAILY_TASK_CAP
    } else {
        ROW_CAP
    }
}
const EVIDENCE_FILE_CAP: u64 = 8 << 20;
const EVIDENCE_TOTAL_CAP: u64 = 64 << 20;
const DEEP_BUCKET_CAP: usize = 256;
const DEEP_SERIES_CAP: usize = 8;
const FRESH: Duration = Duration::from_secs(5);
const RETENTION: Duration = Duration::from_secs(60);

#[derive(Clone, Copy, Debug)]
pub(crate) struct Failure(pub(crate) &'static str, pub(crate) &'static str);
type Result<T> = std::result::Result<T, Failure>;

impl Failure {
    pub(crate) fn response(self) -> (StatusCode, Json<Value>) {
        let status = match self.1 {
            "invalid_query" => StatusCode::BAD_REQUEST,
            "snapshot_expired" => StatusCode::GONE,
            "coordinate_not_found" => StatusCode::NOT_FOUND,
            "coordinate_changed" => StatusCode::CONFLICT,
            _ => StatusCode::SERVICE_UNAVAILABLE,
        };
        (
            status,
            Json(json!({"error":{"code":self.1,"availability":self.0}})),
        )
    }
}

struct Sha256Writer<'a>(&'a mut Sha256);

impl Write for Sha256Writer<'_> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.update(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn sha(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

fn typed_hash_prefixed<T: serde::Serialize>(prefix: &str, value: &T) -> String {
    let mut hasher = Sha256::new();
    serde_json::to_writer(Sha256Writer(&mut hasher), value).expect("typed coordinate descriptor");
    let digest = hasher.finalize();
    let mut out = String::with_capacity(prefix.len() + 64);
    out.push_str(prefix);
    const HEX: &[u8; 16] = b"0123456789abcdef";
    for byte in digest {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0f) as usize] as char);
    }
    out
}

fn typed_hash<T: serde::Serialize>(value: &T) -> String {
    typed_hash_prefixed("", value)
}

fn now() -> String {
    Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

fn read_bounded(path: &Path, cap: usize, absent: &'static str) -> Result<Vec<u8>> {
    let mut file = File::open(path).map_err(|error| {
        if error.kind() == std::io::ErrorKind::NotFound {
            Failure("absent", absent)
        } else {
            Failure("io_error", "checkpoint_io_error")
        }
    })?;
    let len = file
        .metadata()
        .map_err(|_| Failure("io_error", "checkpoint_io_error"))?
        .len();
    if len > cap as u64 {
        return Err(Failure("too_large", "too_large"));
    }
    let mut bytes = Vec::with_capacity((len as usize).saturating_add(1));
    Read::by_ref(&mut file)
        .take(cap as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| Failure("io_error", "checkpoint_io_error"))?;
    if bytes.len() > cap {
        return Err(Failure("too_large", "too_large"));
    }
    Ok(bytes)
}

fn required<'a>(value: &'a Value, key: &str) -> Result<&'a Value> {
    value
        .get(key)
        .ok_or(Failure("invalid", "malformed_checkpoint"))
}

fn required_string<'a>(value: &'a Value, key: &str) -> Result<&'a str> {
    required(value, key)?
        .as_str()
        .filter(|value| !value.is_empty() && value.len() <= 128)
        .ok_or(Failure("invalid", "malformed_checkpoint"))
}

fn normalize_date(raw: &str) -> Result<String> {
    for format in ["%Y-%m-%d", "%Y%m%d"] {
        if let Ok(date) = NaiveDate::parse_from_str(raw, format) {
            return Ok(date.format("%Y-%m-%d").to_string());
        }
    }
    Err(Failure("invalid", "malformed_checkpoint"))
}

fn bucket(target: &str, timeframe: &str) -> Result<String> {
    let date = NaiveDate::parse_from_str(target, "%Y-%m-%d")
        .map_err(|_| Failure("invalid", "invalid_source"))?;
    Ok(match timeframe {
        "W" => {
            let iso = date.iso_week();
            format!("{}-W{:02}", iso.year(), iso.week())
        }
        "M" => date.format("%Y-%m").to_string(),
        "Y" => date.format("%Y").to_string(),
        _ => date.format("%Y-%m-%d").to_string(),
    })
}

fn valid_timeframe(value: &str) -> bool {
    matches!(value, "D" | "W" | "M" | "Y")
        || value
            .strip_suffix('m')
            .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) && n != "0")
}

#[derive(Clone, Debug)]
struct Member {
    owner: String,
    campaign: String,
    manifest: String,
    target: String,
    asset: String,
    market: String,
    venue: String,
    symbol: String,
    timeframe: String,
    bucket_id: String,
    security_key: Option<String>,
    bucket_kind: String,
    listing_exchange: Option<String>,
    timezone: String,
    store_ref: String,
    native_key: String,
    reported: Option<Value>,
    _boundary: Option<crate::candle_due::Decision>,
}

impl Member {
    fn coordinate_id(&self) -> String {
        match &self.security_key {
            Some(key) => typed_hash_prefixed(
                "coord1:",
                &(
                    "n7-coordinate.v2",
                    &self.asset,
                    &self.market,
                    &self.venue,
                    &self.symbol,
                    &self.timeframe,
                    &self.bucket_id,
                    key,
                ),
            ),
            // Byte-identical to the pre-by-id coordinate contract.
            None => typed_hash_prefixed(
                "coord1:",
                &(
                    "n7-coordinate.v1",
                    &self.asset,
                    &self.market,
                    &self.venue,
                    &self.symbol,
                    &self.timeframe,
                    &self.bucket_id,
                ),
            ),
        }
    }

    fn row_id_for(&self, coordinate_id: &str) -> String {
        typed_hash_prefixed(
            "row1:",
            &("n7-campaign-row.v1", &self.owner, &self.campaign, coordinate_id),
        )
    }

    #[cfg(test)]
    fn row_id(&self) -> String {
        self.row_id_for(&self.coordinate_id())
    }

    fn sort_key(&self) -> String {
        let mut key = [
            self.owner.as_str(),
            self.campaign.as_str(),
            self.asset.as_str(),
            self.market.as_str(),
            self.venue.as_str(),
            self.symbol.as_str(),
            self.timeframe.as_str(),
            self.bucket_id.as_str(),
        ]
        .join("\0");
        if let Some(security_key) = &self.security_key {
            key.push('\0');
            key.push_str(security_key);
        }
        key
    }

    fn identity_filter(&self, filters: &BTreeMap<String, String>) -> bool {
        filters.iter().all(|(key, expected)| match key.as_str() {
            "market" => &self.market == expected,
            "venue" => &self.venue == expected,
            "symbol" => &self.symbol == expected,
            "timeframe" => &self.timeframe == expected,
            "bucket_id" => &self.bucket_id == expected,
            "security_key" => self.security_key.as_deref() == Some(expected.as_str()),
            _ => true,
        })
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct KrTask {
    venue: String,
    code: String,
    period: String,
    key: String,
    #[serde(default)]
    catch_up: Option<KrCatchUp>,
}

#[derive(Deserialize)]
struct KrCatchUp {
    // CAL-0h freezes the last closed bucket in catch_up.end. Other plan fields
    // describe collection work and are not needed to identify this coordinate.
    end: String,
}

#[derive(Deserialize)]
struct UsSymbol {
    symbol: String,
    exchange: String,
}

#[derive(Deserialize)]
struct UsLeg {
    symbol: UsSymbol,
    period: String,
    target_date: String,
    bucket_id: String,
    #[serde(default)]
    security_key: Option<String>,
}

fn parse_optional_security_key(
    raw: Option<&str>,
) -> Result<Option<crate::us_ticker_identity::UsSecurityKey>> {
    match raw {
        Some(raw) => Ok(Some(
            raw.parse::<crate::us_ticker_identity::UsSecurityKey>()
                .map_err(|_| Failure("invalid", "invalid_source"))?,
        )),
        None => Ok(None),
    }
}

fn us_native_key(
    symbol: &str,
    security_key: Option<&crate::us_ticker_identity::UsSecurityKey>,
    period: &str,
    bucket_id: &str,
) -> String {
    match security_key {
        Some(key) => format!("us:regular:{symbol}:{key}:{period}:{bucket_id}"),
        None => format!("us:regular:{symbol}:{period}:{bucket_id}"),
    }
}

fn insert_us_reported(
    result: &mut BTreeMap<String, Value>,
    entry: &Value,
    allow_override: bool,
) -> Result<()> {
    let state = required(entry, "state")?.clone();
    let raw_security_key = match entry.get("leg").and_then(|leg| leg.get("security_key")) {
        Some(Value::Null) | None => None,
        Some(Value::String(raw)) => Some(raw.as_str()),
        Some(_) => return Err(Failure("invalid", "invalid_source")),
    };
    let security_key = parse_optional_security_key(raw_security_key)?;
    let key = us_native_key(
        required_string(&state, "symbol")?,
        security_key.as_ref(),
        required_string(&state, "timeframe")?,
        required_string(&state, "bucket_id")?,
    );
    if result.insert(key, state).is_some() && !allow_override {
        return Err(Failure("invalid", "invalid_source"));
    }
    Ok(())
}

fn reported_map(owner: &str, checkpoint: &Value) -> Result<BTreeMap<String, Value>> {
    let mut result = BTreeMap::new();
    if owner == "kr_incremental" {
        let coordinates = required(checkpoint, "coordinates")?
            .as_object()
            .ok_or(Failure("invalid", "malformed_checkpoint"))?;
        if coordinates.len() > ROW_CAP {
            return Err(Failure("too_large", "too_large"));
        }
        for (key, value) in coordinates {
            result.insert(key.clone(), value.clone());
        }
    } else {
        let isolated = required(checkpoint, "isolated")?
            .as_object()
            .ok_or(Failure("invalid", "malformed_checkpoint"))?;
        for value in isolated.values() {
            insert_us_reported(&mut result, value, false)?;
        }
        // Producer `us_candle_update` intentionally retains `isolated[id]` while
        // persisting `inflight = Some(item)` across mid-send, pause, shutdown and
        // deferral checkpoints (`unresolved_count` is counted from `isolated`).
        // Match `ingestion_observability` and producer readers: `inflight` takes
        // precedence over the older `isolated` entry for the same coordinate key,
        // while duplicate keys within `isolated` remain fail-closed.
        if !required(checkpoint, "inflight")?.is_null() {
            insert_us_reported(&mut result, required(checkpoint, "inflight")?, true)?;
        }
    }
    Ok(result)
}

/// Normal "campaign blocked before a manifest could be frozen" state. It is a
/// valid checkpoint (not corruption) and carries no coordinate membership.
#[derive(Clone, Debug)]
struct BlockedState {
    stopped_reason: &'static str,
    scopes: Vec<Value>,
}

struct Loaded {
    members: Vec<Member>,
    coordinate_ids: Vec<String>,
    campaign: String,
    target: String,
    manifest: String,
    blocked: Option<BlockedState>,
}

fn inconsistent() -> Failure {
    Failure("invalid", "inconsistent_checkpoint")
}

fn checkpoint_count(checkpoint: &Value, key: &str) -> Result<u64> {
    required(checkpoint, key)?
        .as_u64()
        .ok_or(Failure("invalid", "malformed_checkpoint"))
}

fn checkpoint_bool(checkpoint: &Value, key: &str) -> Result<bool> {
    required(checkpoint, key)?
        .as_bool()
        .ok_or(Failure("invalid", "malformed_checkpoint"))
}

fn safe_code(raw: &str, max: usize) -> Option<String> {
    let lower = raw.to_ascii_lowercase();
    let sensitive = ["://", "bearer ", "appsecret", "authorization="]
        .iter()
        .any(|needle| lower.contains(needle));
    (!raw.is_empty()
        && raw.len() <= max
        && !sensitive
        && raw
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b':' | b'_' | b'.' | b'-' | b'(' | b')')))
    .then(|| raw.to_string())
}

/// Accepts a checkpoint with no frozen manifest only when every invariant of
/// the real scope-blocked state holds; anything else stays a 503.
fn classify_scope_blocked_without_manifest(owner: &str, checkpoint: &Value) -> Result<BlockedState> {
    let updated = required(checkpoint, "updated_at")?
        .as_str()
        .filter(|value| chrono::DateTime::parse_from_rfc3339(value).is_ok());
    if updated.is_none() {
        return Err(Failure("invalid", "malformed_checkpoint"));
    }
    if checkpoint_bool(checkpoint, "execution_settled")?
        || checkpoint_bool(checkpoint, "coverage_complete")?
    {
        return Err(inconsistent());
    }
    if owner == "kr_incremental" {
        if checkpoint_count(checkpoint, "total")? != 0
            || checkpoint_count(checkpoint, "done")? != 0
            || checkpoint_count(checkpoint, "settled_count")? != 0
        {
            return Err(inconsistent());
        }
        let blocks = required(checkpoint, "scope_blocks")?
            .as_object()
            .ok_or(Failure("invalid", "malformed_checkpoint"))?;
        if blocks.is_empty() {
            return Err(Failure("invalid", "malformed_checkpoint"));
        }
        if checkpoint_count(checkpoint, "unresolved_count")? != blocks.len() as u64 {
            return Err(inconsistent());
        }
        if !required(checkpoint, "coordinates")?
            .as_object()
            .is_some_and(|coordinates| coordinates.is_empty())
        {
            return Err(inconsistent());
        }
        if checkpoint.get("stopped_reason").and_then(Value::as_str) != Some("scope_blocked") {
            return Err(inconsistent());
        }
        let mut scopes = blocks
            .iter()
            .map(|(key, value)| {
                let scope = safe_code(key, 128).unwrap_or_else(|| "scope_blocked".into());
                let reason = value
                    .get("reason")
                    .and_then(Value::as_str)
                    .map(|reason| reason.split_once(':').map_or(reason, |(code, _)| code))
                    .and_then(|code| safe_code(code, 64))
                    .unwrap_or_else(|| "scope_blocked".into());
                (scope, reason)
            })
            .collect::<Vec<_>>();
        scopes.sort();
        return Ok(BlockedState {
            stopped_reason: "scope_blocked",
            scopes: scopes
                .into_iter()
                .map(|(scope, reason)| json!({"scope": scope, "reason": reason}))
                .collect(),
        });
    }
    if checkpoint_count(checkpoint, "legs_total")? != 0
        || checkpoint_count(checkpoint, "done")? != 0
        || checkpoint_count(checkpoint, "next_leg")? != 0
    {
        return Err(inconsistent());
    }
    let plan: crate::candle_due::BoundaryPlan =
        serde_json::from_value(required(checkpoint, "boundary_plan")?.clone())
            .map_err(|_| Failure("invalid", "malformed_checkpoint"))?;
    let mut scopes = plan
        .decisions
        .iter()
        .filter(|(_, decision)| {
            matches!(decision, crate::candle_due::Decision::BoundaryWaitCalendar { .. })
        })
        .map(|(timeframe, _)| {
            safe_code(timeframe, 32)
                .map(|tf| json!({"scope": format!("boundary:{tf}"), "reason": "boundary_wait_calendar"}))
                .ok_or(inconsistent())
        })
        .collect::<Result<Vec<_>>>()?;
    if scopes.is_empty() {
        return Err(inconsistent());
    }
    scopes.sort_by_key(|scope| scope["scope"].as_str().unwrap_or_default().to_string());
    if !required(checkpoint, "isolated")?.is_object() || !required(checkpoint, "inflight")?.is_null() {
        return Err(inconsistent());
    }
    Ok(BlockedState {
        stopped_reason: "boundary_wait_calendar",
        scopes,
    })
}

/// `us_incremental` D legs settle at `next_weekday 09:30 ET`: between 20:00
/// and 09:30 ET `us_candle_store::build_update_legs_for_periods` clamps D legs
/// to `target.min(daily_storage_settled_date(frozen_at))`, even when
/// `boundary_plan.decisions["D"]` already lists the newer `Due` session.
/// Legacy checkpoints without a D decision only forbid future dates.
fn us_leg_target_ok(
    owner: &str,
    period: &str,
    target_date: &str,
    target: &str,
    boundary: Option<&crate::candle_due::BoundaryPlan>,
    frozen_at_ts: Option<i64>,
) -> bool {
    match owner {
        "us_period_incremental" => true,
        "us_incremental" if period == "D" => {
            if target_date == target {
                return true;
            }
            if let Some(ts) = frozen_at_ts {
                let settled = crate::us_candle_store::daily_storage_settled_date(ts);
                let expected = target.min(settled.as_str());
                if target_date == expected {
                    return true;
                }
            }
            match boundary.and_then(|plan| plan.decisions.get("D")) {
                Some(crate::candle_due::Decision::Due { period, .. }) => {
                    target_date == period.last_trading_date.format("%Y-%m-%d").to_string()
                }
                _ => target_date <= target,
            }
        }
        _ => target_date == target,
    }
}

fn load_members(root: &str, owner: &str) -> Result<Loaded> {
    let kr = owner == "kr_incremental";
    let checkpoint_path = Path::new(root).join("candle-store").join(if kr {
        "_update.json"
    } else if owner == "us_period_incremental" {
        "_us_period_update.json"
    } else {
        "_us_update.json"
    });
    let (checkpoint, _) = crate::ingestion_observability::checkpoint::read(&checkpoint_path, CHECKPOINT_CAP)
        .map_err(|error| Failure(error.0, error.1))?;
    let campaign = required_string(&checkpoint, "campaign_id")?.to_string();
    let target = normalize_date(required_string(&checkpoint, "target_date")?)?;
    if required(&checkpoint, "frozen_work_ref")?.as_str() == Some("")
        && required(&checkpoint, "denominator")?.is_null()
    {
        let blocked = classify_scope_blocked_without_manifest(owner, &checkpoint)?;
        return Ok(Loaded {
            members: Vec::new(),
            coordinate_ids: Vec::new(),
            campaign,
            target,
            manifest: String::new(),
            blocked: Some(blocked),
        });
    }
    let reference = required_string(&checkpoint, "frozen_work_ref")?.to_ascii_lowercase();
    if reference.len() != 64 || !reference.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(Failure("invalid", "invalid_source"));
    }
    let denominator = required(&checkpoint, "denominator")?;
    let frozen_at_ts = denominator
        .get("frozen_at")
        .and_then(Value::as_str)
        .or_else(|| checkpoint.get("started_at").and_then(Value::as_str))
        .and_then(|raw| chrono::DateTime::parse_from_rfc3339(raw).ok())
        .map(|dt| dt.timestamp());
    let expected_count = required(denominator, "coordinates_count")?
        .as_u64()
        .and_then(|n| usize::try_from(n).ok())
        .ok_or(Failure("invalid", "malformed_checkpoint"))?;
    if expected_count > campaign_row_cap(owner) {
        return Err(Failure("too_large", "too_large"));
    }
    if kr && expected_count == 0 {
        let skip = crate::ingestion_observability::checkpoint::scheduled_confirmed_closed_day_skip(&checkpoint);
        let execution = checkpoint_bool(&checkpoint, "execution_settled")?;
        let coverage = checkpoint_bool(&checkpoint, "coverage_complete")?;
        let total = checkpoint_count(&checkpoint, "total")?;
        if skip || execution || coverage {
            let valid = skip
                && execution
                && coverage
                && total == 0
                && checkpoint_count(&checkpoint, "done")? == 0
                && checkpoint_count(&checkpoint, "settled_count")? == 0
                && checkpoint_count(&checkpoint, "unresolved_count")? == 0;
            if !valid {
                return Err(inconsistent());
            }
        }
    }
    let coordinates_hash = required_string(denominator, "coordinates_hash")?.to_ascii_lowercase();
    if coordinates_hash.len() != 64 || !coordinates_hash.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(Failure("invalid", "invalid_source"));
    }
    if kr && coordinates_hash != reference {
        return Err(Failure("invalid", "manifest_hash_mismatch"));
    }
    let manifest_path = Path::new(root)
        .join("candle-store/update-campaigns")
        .join(format!("{reference}.json"));
    let manifest_bytes = read_bounded(&manifest_path, MANIFEST_CAP, "manifest_absent")?;
    if sha(&manifest_bytes) != reference {
        return Err(Failure("invalid", "manifest_hash_mismatch"));
    }
    let reported = reported_map(owner, &checkpoint)?;
    let kr_boundaries = if kr {
        checkpoint
            .get("boundary_plans")
            .cloned()
            .and_then(|value| {
                serde_json::from_value::<BTreeMap<String, crate::candle_due::BoundaryPlan>>(value)
                    .ok()
            })
            .unwrap_or_default()
    } else {
        BTreeMap::new()
    };
    // CAL-0c: KR D/minute coordinates are bucketed at the venue's D target;
    // legacy checkpoints without `daily_targets` keep the campaign target.
    let kr_daily_targets = if kr {
        let mut targets = BTreeMap::new();
        if let Some(raw) = checkpoint.get("daily_targets").and_then(Value::as_object) {
            for (venue, target) in raw {
                let date = target
                    .get("date")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                if !date.is_empty() {
                    targets.insert(venue.clone(), normalize_date(date)?);
                }
            }
        }
        targets
    } else {
        BTreeMap::new()
    };
    let us_boundary = if kr {
        None
    } else {
        checkpoint
            .get("boundary_plan")
            .cloned()
            .and_then(|value| serde_json::from_value::<crate::candle_due::BoundaryPlan>(value).ok())
    };
    let mut members = Vec::new();
    if kr {
        let tasks: Vec<KrTask> = serde_json::from_slice(&manifest_bytes)
            .map_err(|_| Failure("invalid", "invalid_source"))?;
        if tasks.len() != expected_count || tasks.len() > ROW_CAP {
            return Err(Failure("invalid", "manifest_count_mismatch"));
        }
        for task in tasks {
            if !matches!(task.venue.as_str(), "krx" | "nxt")
                || task.code.is_empty()
                || !valid_timeframe(&task.period)
                || task.key != format!("{}:{}:{}", task.venue, task.code, task.period)
            {
                return Err(Failure("invalid", "invalid_source"));
            }
            let task_target =
                if let Some(plan) = &task.catch_up {
                    &plan.end
                } else if task.period == "D" || crate::candle_store::minute_ncnt(&task.period).is_some() {
                    kr_daily_targets.get(&task.venue).unwrap_or(&target)
                } else {
                    &target
                };
            let bucket_id = bucket(task_target, &task.period)?;
            let native_key = format!(
                "{}:equity:kr:{}:{}:{}:{}",
                campaign, task.venue, task.code, task.period, bucket_id
            );
            members.push(Member {
                owner: owner.into(),
                campaign: campaign.clone(),
                manifest: reference.clone(),
                target: target.clone(),
                asset: "equity_kr".into(),
                market: "kr".into(),
                venue: task.venue.clone(),
                symbol: task.code.clone(),
                timeframe: task.period.clone(),
                bucket_id,
                security_key: None,
                bucket_kind: if crate::candle_store::minute_ncnt(&task.period).is_some() {
                    "trading_date_scope".into()
                } else {
                    "calendar_period".into()
                },
                listing_exchange: None,
                timezone: "Asia/Seoul".into(),
                store_ref: format!(
                    "candle-store/{}/{}/{}.csv",
                    task.venue, task.period, task.code
                ),
                native_key: native_key.clone(),
                reported: reported.get(&native_key).cloned(),
                _boundary: kr_boundaries
                    .get(&task.venue)
                    .and_then(|plan| plan.decisions.get(&task.period))
                    .cloned(),
            });
        }
    } else {
        let (_plan, legs_raw): (serde::de::IgnoredAny, &RawValue) =
            serde_json::from_slice(&manifest_bytes)
                .map_err(|_| Failure("invalid", "invalid_source"))?;
        if sha(legs_raw.get().as_bytes()) != coordinates_hash {
            return Err(Failure("invalid", "manifest_hash_mismatch"));
        }
        let legs: Vec<UsLeg> = serde_json::from_str(legs_raw.get())
            .map_err(|_| Failure("invalid", "invalid_source"))?;
        if legs.len() != expected_count || legs.len() > campaign_row_cap(owner) {
            return Err(Failure("invalid", "manifest_count_mismatch"));
        }
        for leg in legs {
            let target_date = normalize_date(&leg.target_date)?;
            // Daily legs settle at `next_weekday 09:30 ET`: between 20:00 and
            // 09:30 ET the unsettled D leg keeps the prior settled session
            // while minute legs follow the campaign target.
            let target_ok = us_leg_target_ok(
                owner,
                &leg.period,
                &target_date,
                &target,
                us_boundary.as_ref(),
                frozen_at_ts,
            );
            if !target_ok
                || leg.symbol.symbol.is_empty()
                || leg.symbol.exchange.is_empty()
                || !valid_timeframe(&leg.period)
                || bucket(&target_date, &leg.period)? != leg.bucket_id
            {
                return Err(Failure("invalid", "invalid_source"));
            }
            let security_key = parse_optional_security_key(leg.security_key.as_deref())?;
            let native_key = us_native_key(
                &leg.symbol.symbol,
                security_key.as_ref(),
                &leg.period,
                &leg.bucket_id,
            );
            let store_ref = match &security_key {
                Some(key) => crate::us_ticker_identity::coords::by_id_store_ref(
                    &leg.period,
                    key,
                )
                .map_err(|_| Failure("invalid", "invalid_source"))?,
                None => format!("candle-store/us/{}/{}.csv", leg.period, leg.symbol.symbol),
            };
            members.push(Member {
                owner: owner.into(),
                campaign: campaign.clone(),
                manifest: reference.clone(),
                target: target_date,
                asset: "equity_us".into(),
                market: "us".into(),
                venue: "regular".into(),
                symbol: leg.symbol.symbol.clone(),
                timeframe: leg.period.clone(),
                bucket_id: leg.bucket_id.clone(),
                security_key: security_key.map(|key| key.as_str().to_owned()),
                bucket_kind: if crate::candle_store::minute_ncnt(&leg.period).is_some() {
                    "trading_date_scope".into()
                } else {
                    "calendar_period".into()
                },
                listing_exchange: Some(leg.symbol.exchange),
                timezone: "America/New_York".into(),
                store_ref,
                native_key: native_key.clone(),
                reported: reported.get(&native_key).cloned(),
                _boundary: us_boundary
                    .as_ref()
                    .and_then(|plan| plan.decisions.get(&leg.period))
                    .cloned(),
            });
        }
    }
    // Materialized rows are sorted once below. Compute each coordinate_id once
    // here for duplicate detection and reuse it during row materialization.
    let mut seen = HashSet::<String>::with_capacity(members.len());
    let mut coordinate_ids = Vec::with_capacity(members.len());
    for member in &members {
        let id = member.coordinate_id();
        if !seen.insert(id.clone()) {
            return Err(Failure("invalid", "invalid_source"));
        }
        coordinate_ids.push(id);
    }
    Ok(Loaded {
        members,
        coordinate_ids,
        campaign,
        target,
        manifest: reference,
        blocked: None,
    })
}

#[derive(Clone, Debug)]
pub(crate) struct RetryDescriptor {
    pub owner: String,
    pub campaign: String,
    pub coordinate_id: String,
    pub revision: String,
    pub native_key: String,
    pub target_date: String,
    pub venue: String,
    pub symbol: String,
    pub timeframe: String,
    pub bucket_id: String,
    pub listing_exchange: Option<String>,
    pub attempts_ls: u64,
    pub attempts_kis: u64,
    pub not_before: Option<String>,
    pub execution_state: String,
    pub coverage_state: String,
    pub error_class: String,
    pub request_binding: Value,
}

impl RetryDescriptor {
    /// Heap bytes owned by this descriptor (struct itself excluded).
    fn heap_bytes(&self) -> usize {
        [&self.owner, &self.campaign, &self.coordinate_id, &self.revision, &self.native_key,
            &self.target_date, &self.venue, &self.symbol, &self.timeframe, &self.bucket_id,
            &self.execution_state, &self.coverage_state, &self.error_class]
            .iter()
            .map(|text| text.capacity())
            .sum::<usize>()
            + self.listing_exchange.as_ref().map_or(0, String::capacity)
            + self.not_before.as_ref().map_or(0, String::capacity)
            + self.request_binding.to_string().len() * 2
    }
    pub(crate) fn is_us(&self) -> bool {
        matches!(self.owner.as_str(), "us_incremental" | "us_period_incremental")
    }

    pub(crate) fn is_us_terminal(&self) -> bool {
        self.is_us()
            && self.execution_state == "settled"
            && matches!(self.coverage_state.as_str(), "missing_terminal" | "fallback_unsupported")
    }
}

struct MaterializedRow {
    key: String,
    json: crate::ingestion_observability::RowJson,
    /// Coverage bucket (0 certified, 1 incomplete, 2 unavailable, 3 conflict),
    /// fixed at build so `page()` counts without re-parsing every row.
    class: u8,
    retry: Option<Box<RetryDescriptor>>,
}

fn coverage_class(row: &Value) -> u8 {
    let state = row["evidence"]["coverage_state"].as_str().unwrap_or("unavailable");
    if row["evidence"]["coverage_complete"] == true {
        0
    } else if state == "incomplete" {
        1
    } else if state == "conflict" {
        3
    } else {
        2
    }
}

fn reported_fields(member: &Member) -> (Value, Option<RetryDescriptor>) {
    reported_fields_with_id(member, &member.coordinate_id())
}

fn reported_fields_with_id(
    member: &Member,
    coordinate_id: &str,
) -> (Value, Option<RetryDescriptor>) {
    let Some(raw) = member.reported.as_ref() else {
        return (
            json!({"origin_campaign_id":null,"execution_state":null,"coverage_state":null,
                "source":null,"attempts":null,"attempts_scope":null,"next_retry_at":null,
                "last_error_class":null,"proof_ids":[]}),
            None,
        );
    };
    let string = |key: &str| raw.get(key).and_then(Value::as_str).unwrap_or_default();
    let origin = string("campaign_id");
    let execution = string("execution_state");
    let coverage = string("coverage_state");
    let source = string("source");
    let error = string("last_error_class");
    let ls = raw.get("ls_attempts").and_then(Value::as_u64).unwrap_or(0);
    let kis = raw.get("kis_attempts").and_then(Value::as_u64).unwrap_or(0);
    let next = raw.get("next_retry_at").cloned().unwrap_or(Value::Null);
    let proofs = raw
        .get("proof_ids")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let revision = typed_hash_prefixed(
        "rev1:",
        &(
            "n7-coordinate-revision.v1",
            &member.owner,
            &member.campaign,
            coordinate_id,
            execution,
            coverage,
            ls,
            kis,
            &next,
            &proofs,
            error,
            &member.manifest,
        ),
    );
    let descriptor = RetryDescriptor {
        owner: member.owner.clone(),
        campaign: member.campaign.clone(),
        coordinate_id: coordinate_id.to_owned(),
        revision: revision.clone(),
        native_key: member.native_key.clone(),
        target_date: member.target.clone(),
        venue: member.venue.clone(),
        symbol: member.symbol.clone(),
        timeframe: member.timeframe.clone(),
        bucket_id: member.bucket_id.clone(),
        listing_exchange: member.listing_exchange.clone(),
        attempts_ls: ls,
        attempts_kis: kis,
        not_before: next.as_str().map(str::to_string),
        execution_state: execution.into(),
        coverage_state: coverage.into(),
        error_class: error.into(),
        request_binding: json!({"state":"none","request_ids":[],"reason":"native_campaign_has_no_ectl_request"}),
    };
    (
        json!({
            "origin_campaign_id": if origin.is_empty(){Value::Null}else{json!(origin)},
            "execution_state": if execution.is_empty(){Value::Null}else{json!(execution)},
            "coverage_state": if coverage.is_empty(){Value::Null}else{json!(coverage)},
            "source": if source.is_empty(){json!("none")}else{json!(source)},
            "attempts":{"ls":ls,"kis":kis},
            "attempts_scope":"current_persisted_retry_cycle",
            "next_retry_at":next,
            "last_error_class":if error.is_empty(){Value::Null}else{json!(error)},
            "proof_ids":proofs
        }),
        Some(descriptor),
    )
}

fn retry_fields(member: &Member, descriptor: Option<&RetryDescriptor>) -> Value {
    let daily = matches!(member.timeframe.as_str(), "D" | "W" | "M" | "Y");
    let Some(descriptor) = descriptor else {
        return json!({"supported":daily,"eligible":false,"reason":"native_state_not_reported",
            "native_owner":member.owner,"coordinate_revision":null,"not_before":null});
    };
    if descriptor.is_us() {
        let reason = crate::coordinate_retry::eligibility(descriptor)
            .err()
            .map(|error| error.to_string());
        return json!({"supported":daily,"eligible":reason.is_none(),"reason":reason,
            "native_owner":member.owner,"coordinate_revision":descriptor.revision,
            "not_before":descriptor.not_before});
    }
    let eligible = daily
        && ((descriptor.coverage_state == "missing_retryable"
            && matches!(
                descriptor.error_class.as_str(),
                "provider_transient" | "credential_unavailable"
            ))
            || descriptor.execution_state == "kis_queued"
            || descriptor.coverage_state == "target_removed");
    let reason = if !daily {
        Some("manual_dispatch_not_supported")
    } else if matches!(descriptor.coverage_state.as_str(),"provider_gap_unhandled"|"provider_gap_excluded") {
        Some("provider_row_recheck_owned")
    } else if eligible {
        None
    } else if matches!(
        descriptor.coverage_state.as_str(),
        "complete_ls" | "complete_kis" | "no_trade_proved" | "not_expected"
    ) {
        Some("already_complete")
    } else if !matches!(
        descriptor.error_class.as_str(),
        "provider_transient" | "credential_unavailable"
    ) && descriptor.execution_state != "kis_queued"
    {
        Some("non_retryable")
    } else {
        Some("attempts_or_state_not_eligible")
    };
    json!({"supported":daily,"eligible":eligible,"reason":reason,
        "native_owner":member.owner,"coordinate_revision":descriptor.revision,
        "not_before":descriptor.not_before})
}

fn date_bucket(date: &str, timeframe: &str) -> Option<String> {
    let date = NaiveDate::parse_from_str(date, "%Y%m%d")
        .or_else(|_| NaiveDate::parse_from_str(date, "%Y-%m-%d"))
        .ok()?;
    Some(match timeframe {
        "W" => {
            let iso = date.iso_week();
            format!("{}-W{:02}", iso.year(), iso.week())
        }
        "M" => date.format("%Y-%m").to_string(),
        "Y" => date.format("%Y").to_string(),
        _ => date.format("%Y-%m-%d").to_string(),
    })
}

fn base_ledger(storage: &str) -> Value {
    json!({"state":null,"reason":null,"date_entries":[],"storage":storage,
        "ledger_epoch":null,"metadata_generation":null,"projection_tx_id":null,
        "receipt_binding":"unavailable"})
}

fn unavailable_evidence(reason: &str, validation: &str) -> Value {
    json!({"coverage_state":"unavailable","coverage_complete":false,"reason":reason,
        "validation":validation,"source_mix":null,"row_proof_ids":[],"calendar_proof_ids":[],
        "tx_ids":[],"tx_scope":null,"coordinate_snapshot_id":null,"observed_at":null})
}

fn charge_evidence_file(path: &Path, evidence_bytes: &mut u64) -> bool {
    charge_evidence_file_with_cap(path, evidence_bytes, EVIDENCE_FILE_CAP)
}

fn charge_evidence_file_with_cap(path: &Path, evidence_bytes: &mut u64, cap: u64) -> bool {
    let Ok(metadata) = std::fs::metadata(path) else {
        return true;
    };
    let len = metadata.len();
    if len > cap || evidence_bytes.saturating_add(len) > EVIDENCE_TOTAL_CAP {
        return false;
    }
    *evidence_bytes += len;
    true
}

fn reference_evidence() -> (Value, Value) {
    (
        base_ledger("unavailable"),
        json!({"coverage_state":"unavailable","coverage_complete":false,
            "reason":"verification_scope_too_large","validation":"not_performed",
            "source_mix":null,"row_proof_ids":[],"calendar_proof_ids":[],"tx_ids":[],
            "tx_scope":null,"coordinate_snapshot_id":null,"observed_at":null}),
    )
}

fn evidence(
    root: &str,
    member: &Member,
    view: Option<&crate::series_ledger_store::ReadView>,
    evidence_bytes: &mut u64,
) -> (Value, Value) {
    if !matches!(member.timeframe.as_str(), "D" | "W" | "M" | "Y") {
        return (
            base_ledger("unavailable"),
            unavailable_evidence("minute_evidence_not_supported", "unavailable"),
        );
    }
    let Some(view) = view else {
        return (
            base_ledger("unavailable"),
            unavailable_evidence("storage_unavailable", "unavailable"),
        );
    };
    match view.selection() {
        StoreSelection::Legacy => {
            return (
                base_ledger("legacy_v1"),
                unavailable_evidence("legacy_logical_online_unavailable", "unavailable"),
            )
        }
        StoreSelection::NoStore => {
            let mut ledger = base_ledger("absent");
            ledger["receipt_binding"] = json!("unavailable");
            return (
                ledger,
                unavailable_evidence("canonical_coordinate_absent", "unavailable"),
            );
        }
        StoreSelection::New => {}
    }
    let canonical = Path::new(root).join(&member.store_ref);
    let lock = crate::backfill_util::file_lock(&canonical);
    let started = Instant::now();
    let _guard = loop {
        match lock.clone().try_lock_owned() {
            Ok(guard) => break guard,
            Err(_) if started.elapsed() < Duration::from_millis(50) => {
                std::thread::sleep(Duration::from_millis(1));
            }
            Err(_) => {
                return (
                    base_ledger("unavailable"),
                    unavailable_evidence("coordinate_busy", "unavailable"),
                )
            }
        }
    };
    let coordinate = match crate::candle_wal::retry_store_busy_read(|| {
        view.coordinate(&member.store_ref)
    }) {
        Ok(value) => value,
        Err(error) => {
            let reason = match error.kind {
                crate::series_ledger_store::ErrorKind::InvalidFormat
                | crate::series_ledger_store::ErrorKind::IdentityMismatch
                | crate::series_ledger_store::ErrorKind::InvalidPath => "ledger_identity_conflict",
                crate::series_ledger_store::ErrorKind::CapacityExceeded => "evidence_too_large",
                _ => "ledger_coordinate_unavailable",
            };
            return (
                base_ledger("physical_v2"),
                unavailable_evidence(reason, "unavailable"),
            );
        }
    };
    let active = view.active().expect("new selection has active");
    let root_meta = view.root().expect("new selection has root");
    let matching_dates = coordinate
        .envelope
        .logical
        .dates
        .iter()
        .filter(|entry| {
            date_bucket(&entry.trading_date, &member.timeframe)
                .as_deref()
                .is_some_and(|value| value == member.bucket_id)
        })
        .cloned()
        .collect::<Vec<_>>();
    let receipt = coordinate.envelope.projection_receipt.as_ref();
    let ledger = json!({
        "state": matching_dates.first().and_then(|first| {
            let value=serde_json::to_value(first.state).ok()?;
            matching_dates.iter().all(|entry| entry.state==first.state).then_some(value)
        }).unwrap_or(Value::Null),
        "reason": if matching_dates.is_empty(){json!("bucket_not_in_ledger_window")}else{Value::Null},
        "date_entries": matching_dates.iter().map(|entry| json!({
            "trading_date":entry.trading_date,"state":entry.state,"expected":entry.expected,
            "observed_rows":entry.observed_rows,"observed_rows_hash":entry.observed_rows_hash,
            "proof_id":entry.proof_id,"proof_kind":entry.proof_kind,
            "calendar_proof_id":entry.calendar_proof_id
        })).collect::<Vec<_>>(),
        "storage":"physical_v2","ledger_epoch":active.ledger_epoch,
        "metadata_generation":root_meta.metadata_generation,
        "projection_tx_id":receipt.map(|value|value.tx_id.clone()),
        "receipt_binding":match coordinate.receipt_binding {
            crate::series_ledger_store::reader::ReceiptBinding::Bound=>"bound",
            crate::series_ledger_store::reader::ReceiptBinding::MissingOrStale=>"missing_or_stale"
        }
    });
    if !charge_evidence_file(&canonical, evidence_bytes) {
        return (ledger, unavailable_evidence("evidence_too_large", "unavailable"));
    }
    // Missing proof/receipts do not gate received rows. Existing transaction
    // damage or unfinished recovery must not be certified as complete.
    if let Err(error) = crate::candle_wal::check_readable(&canonical) {
        if crate::candle_wal::is_transient_read_contention(&error) {
            return (
                ledger,
                unavailable_evidence("storage_unavailable", "unavailable"),
            );
        }
        return (ledger, unavailable_evidence("recovery_pending", "failed"));
    }
    let (bytes, _ticket) = match view.read_authority(&canonical, 1) {
        Ok(value) => value,
        Err(_) => {
            return (
                ledger,
                unavailable_evidence("storage_unavailable", "unavailable"),
            )
        }
    };
    let text = match std::str::from_utf8(&bytes) {
        Ok(value) => value,
        Err(_) => return (ledger, unavailable_evidence("evidence_conflict", "failed")),
    };
    let all_rows = match text
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(crate::candle_csv::Row::parse)
        .collect::<anyhow::Result<Vec<_>>>()
    {
        Ok(value) => value,
        Err(_) => return (ledger, unavailable_evidence("evidence_conflict", "failed")),
    };
    let rows = all_rows
        .iter()
        .filter(|row| {
            chrono::DateTime::from_timestamp(row.candle.ts, 0)
                .and_then(|at| date_bucket(&at.format("%Y%m%d").to_string(), &member.timeframe))
                .as_deref()
                .is_some_and(|value| value == member.bucket_id)
        })
        .collect::<Vec<_>>();
    if rows.is_empty() {
        let no_trade = !matching_dates.is_empty() && matching_dates.iter().all(|entry| entry.state == crate::data_integrity_ledger::SeriesDateState::NoTrade);
        return (
            ledger,
            json!({"coverage_state":if no_trade {"no_trade_proved"} else {"incomplete"},"coverage_complete":no_trade,
                "reason":if no_trade {Value::Null} else {json!("canonical_bucket_missing")},"validation":"verified",
                "source_mix":null,"row_proof_ids":[],"calendar_proof_ids":[],
                "tx_ids":receipt.map(|r|vec![r.tx_id.clone()]).unwrap_or_default(),
                "tx_scope":"canonical_file_image","coordinate_snapshot_id":null,
                "observed_at":now()}),
        );
    }
    if !crate::candle_integrity::violations(&rows.iter().map(|row| row.candle).collect::<Vec<_>>())
        .is_empty()
    {
        return (ledger, unavailable_evidence("integrity_conflict", "failed"));
    }
    let mut ls = 0u64;
    let mut kis = 0u64;
    let mut legacy = 0u64;
    let mut unknown = 0u64;
    let mut proof_ids = BTreeSet::new();
    for row in &rows {
        match row.source.as_str() {
            "ls" => ls += 1,
            "kis" => kis += 1,
            "legacy_unattributed" => legacy += 1,
            _ => unknown += 1,
        }
        if !row.proof_id.is_empty() {
            proof_ids.insert(row.proof_id.clone());
        }
    }
    let calendar_ids: BTreeSet<_> = matching_dates.iter()
        .filter(|entry| !entry.calendar_proof_id.is_empty())
        .map(|entry| entry.calendar_proof_id.clone()).collect();
    let coverage = if ls > 0 && kis == 0 {
        "complete_ls"
    } else if kis > 0 && ls == 0 {
        "complete_kis"
    } else {
        "complete_mixed"
    };
    let tx_ids = receipt
        .map(|value| vec![value.tx_id.clone()])
        .unwrap_or_default();
    let coordinate_snapshot = format!(
        "csnap1:{}",
        typed_hash(&(
            "n7-coordinate-snapshot.v1",
            member.coordinate_id(),
            &coordinate.envelope.logical,
            sha(&bytes),
            &calendar_ids,
            &tx_ids,
        ))
    );
    (
        ledger,
        json!({"coverage_state":coverage,"coverage_complete":true,"reason":null,
            "validation":"verified","source_mix":{"unit":"canonical_bucket_row",
                "total":rows.len(),"ls":ls,"kis":kis,"legacy_unattributed":legacy,"unknown":unknown},
            "row_proof_ids":proof_ids,"calendar_proof_ids":calendar_ids,"tx_ids":tx_ids,
            "tx_scope":"canonical_file_image","coordinate_snapshot_id":coordinate_snapshot,
            "observed_at":now()}),
    )
}

#[derive(Clone, Debug)]
struct Query {
    owner: String,
    limit: usize,
    snapshot: Option<String>,
    cursor: Option<String>,
    filters: BTreeMap<String, String>,
}

impl Query {
    fn parse(raw: Option<&str>) -> Result<Self> {
        let raw = raw.unwrap_or_default();
        if raw.len() > 16_384 {
            return Err(Failure("invalid", "invalid_query"));
        }
        let url = reqwest::Url::parse(&format!("http://expected.invalid/?{raw}"))
            .map_err(|_| Failure("invalid", "invalid_query"))?;
        let mut pairs = BTreeMap::new();
        for (key, value) in url.query_pairs() {
            let key = key.into_owned();
            let value = value.into_owned();
            if pairs.insert(key, value).is_some() {
                return Err(Failure("invalid", "invalid_query"));
            }
        }
        let owner = pairs
            .remove("owner")
            .filter(|value| {
                matches!(
                    value.as_str(),
                    "kr_incremental" | "us_incremental" | "us_period_incremental"
                )
            })
            .ok_or(Failure("invalid", "invalid_query"))?;
        let limit = match pairs.remove("limit") {
            None => 100,
            Some(value) if value.bytes().all(|b| b.is_ascii_digit()) => value
                .parse()
                .map_err(|_| Failure("invalid", "invalid_query"))?,
            _ => return Err(Failure("invalid", "invalid_query")),
        };
        if !(1..=200).contains(&limit) {
            return Err(Failure("invalid", "invalid_query"));
        }
        let snapshot = pairs.remove("snapshot_id");
        let cursor = pairs.remove("cursor");
        if snapshot
            .as_ref()
            .is_some_and(|v| v.is_empty() || v.len() > 4096)
            || cursor
                .as_ref()
                .is_some_and(|v| v.is_empty() || v.len() > 4096)
        {
            return Err(Failure("invalid", "invalid_query"));
        }
        let allowed = [
            "market",
            "venue",
            "symbol",
            "timeframe",
            "bucket_id",
            "security_key",
            "execution_state",
            "coverage_state",
            "source",
            "error_class",
            "origin_campaign_id",
        ];
        for (key, value) in &pairs {
            if !allowed.contains(&key.as_str())
                || value.is_empty()
                || value.len() > 128
                || value.chars().any(char::is_control)
            {
                return Err(Failure("invalid", "invalid_query"));
            }
            let valid = match key.as_str() {
                "market" => match owner.as_str() {
                    "kr_incremental" => value == "kr",
                    _ => value == "us",
                },
                "venue" => match owner.as_str() {
                    "kr_incremental" => matches!(value.as_str(), "krx" | "nxt"),
                    _ => value == "regular",
                },
                "timeframe" => valid_timeframe(value),
                "security_key" => value
                    .parse::<crate::us_ticker_identity::UsSecurityKey>()
                    .is_ok(),
                "execution_state" => [
                    "queued",
                    "ls_inflight",
                    "ls_retry_wait",
                    "kis_queued",
                    "kis_inflight",
                    "kis_retry_wait",
                    "settled",
                ]
                .contains(&value.as_str()),
                "coverage_state" => [
                    "complete_ls",
                    "complete_kis",
                    "complete_mixed",
                    "no_trade_proved",
                    "not_expected",
                    "incomplete",
                    "unavailable",
                    "conflict",
                ]
                .contains(&value.as_str()),
                "source" => [
                    "ls",
                    "kis",
                    "mixed",
                    "legacy_unattributed",
                    "unknown",
                    "none",
                ]
                .contains(&value.as_str()),
                "error_class" => crate::ingestion_observability::ERRORS.contains(&value.as_str()),
                _ => true,
            };
            if !valid {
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

    fn scope(&self) -> String {
        typed_hash(&("n7-expected-scope.v1", &self.owner, &self.filters))
    }

    fn cursor_binding(&self) -> String {
        typed_hash(&(
            "n7-expected-cursor.v1",
            &self.owner,
            &self.filters,
            self.limit,
        ))
    }
}

fn filters_for(row: &Value) -> BTreeMap<String, String> {
    let identity = &row["identity"];
    let reported = &row["reported"];
    let evidence = &row["evidence"];
    let source = evidence["source_mix"].as_object().map_or("none", |mix| {
        let ls = mix.get("ls").and_then(Value::as_u64).unwrap_or(0);
        let kis = mix.get("kis").and_then(Value::as_u64).unwrap_or(0);
        let legacy = mix
            .get("legacy_unattributed")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let unknown = mix.get("unknown").and_then(Value::as_u64).unwrap_or(0);
        if legacy > 0 {
            "legacy_unattributed"
        } else if unknown > 0 {
            "unknown"
        } else if ls > 0 && kis > 0 {
            "mixed"
        } else if ls > 0 {
            "ls"
        } else if kis > 0 {
            "kis"
        } else {
            "none"
        }
    });
    [
        ("market", identity["market"].as_str()),
        ("venue", identity["venue"].as_str()),
        ("symbol", identity["symbol"].as_str()),
        ("timeframe", identity["timeframe"].as_str()),
        ("bucket_id", identity["bucket_id"].as_str()),
        ("execution_state", reported["execution_state"].as_str()),
        ("coverage_state", evidence["coverage_state"].as_str()),
        ("source", Some(source)),
        (
            "error_class",
            reported["last_error_class"].as_str().or(Some("none")),
        ),
        (
            "origin_campaign_id",
            reported["origin_campaign_id"].as_str(),
        ),
    ]
    .into_iter()
    .filter_map(|(key, value)| value.map(|value| (key.into(), value.into())))
    .collect()
}

struct Block {
    id: String,
    scope: String,
    owner: String,
    campaign: String,
    manifest: String,
    target: String,
    started_at: String,
    observed_at: String,
    created: Instant,
    acquired: Mutex<Option<Instant>>,
    rows: Box<[MaterializedRow]>,
    table: crate::ingestion_observability::RowInterner,
    blocked: Option<BlockedState>,
    _charge: crate::ingestion_observability::Charge,
}

impl Block {
    fn retained(&self) -> bool {
        // Snapshot retention is an absolute lease from materialization. A late
        // first page must not turn the 60-second lease into a sliding lease.
        self.created.elapsed() < RETENTION
    }
}

#[derive(Default)]
struct CacheState {
    current: BTreeMap<String, Arc<Block>>,
    snapshots: VecDeque<Arc<Block>>,
}

pub(crate) struct ExpectedCoordinateCache {
    state: Mutex<CacheState>,
    boot_nonce: String,
    snapshot_sequence: AtomicU64,
    build: Arc<tokio::sync::Mutex<()>>,
    notify: tokio::sync::Notify,
    #[cfg(test)]
    retry_fixtures: Mutex<BTreeMap<String, RetryDescriptor>>,
}

impl Default for ExpectedCoordinateCache {
    fn default() -> Self {
        static BOOT_SEQUENCE: AtomicU64 = AtomicU64::new(0);
        let boot_nonce = typed_hash(&(
            "n7-expected-boot.v1",
            std::process::id(),
            Utc::now().timestamp_nanos_opt(),
            BOOT_SEQUENCE.fetch_add(1, Ordering::Relaxed),
        ));
        Self {
            state: Mutex::new(CacheState::default()),
            boot_nonce,
            snapshot_sequence: AtomicU64::new(0),
            build: Arc::new(tokio::sync::Mutex::new(())),
            notify: tokio::sync::Notify::new(),
            #[cfg(test)]
            retry_fixtures: Mutex::new(BTreeMap::new()),
        }
    }
}

/// Top-level JSON field order matching `serde_json::Map` (alphabetical).
const EXPECTED_ROW_KEYS: [&str; 12] = [
    "coordinate_id",
    "evidence",
    "expected",
    "expected_reason",
    "identity",
    "ledger",
    "owner",
    "reported",
    "request_binding",
    "retry",
    "row_id",
    "snapshot_campaign_id",
];

/// Pre-BT#110 single-string identity form, kept only as the byte reference and
/// the "before" size model for the nested interned identity.
#[cfg(test)]
#[derive(serde::Serialize)]
struct IdentityBody<'a> {
    asset: &'a str,
    bucket_id: &'a str,
    bucket_kind: &'a str,
    listing_exchange: Option<&'a str>,
    market: &'a str,
    market_timezone: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    security_key: Option<&'a str>,
    symbol: &'a str,
    timeframe: &'a str,
    venue: &'a str,
}

fn build_block(
    root: &str,
    owner: Arc<crate::series_ledger_store::StoreHandle>,
    query: &Query,
    boot_nonce: &str,
    snapshot_sequence: u64,
) -> Result<Arc<Block>> {
    let started_at = now();
    let Loaded {
        members,
        coordinate_ids,
        campaign,
        target,
        manifest,
        blocked,
    } = load_members(root, &query.owner)?;
    let mut members = members
        .into_iter()
        .zip(coordinate_ids)
        .filter(|(member, _)| member.identity_filter(&query.filters))
        .collect::<Vec<_>>();
    let deep = blocked.is_none()
        && members.len() <= DEEP_BUCKET_CAP
        && members
            .iter()
            .map(|(member, _)| member.store_ref.as_str())
            .collect::<BTreeSet<_>>()
            .len()
            <= DEEP_SERIES_CAP;
    let view = if deep {
        crate::candle_wal::open_read_view_with_retry(&owner).ok()
    } else {
        None
    };
    let mut evidence_bytes = 0u64;
    let mut rows = Vec::with_capacity(members.len());
    let mut interner = crate::ingestion_observability::RowInterner::default();
    if !deep && query.filters.is_empty() {
        let keys_id = interner.key_set(&EXPECTED_ROW_KEYS);
        let (ref_ledger, ref_evidence) = reference_evidence();
        let ref_class = coverage_class(&json!({ "evidence": &ref_evidence }));
        let evidence_id = interner.intern_text(&ref_evidence.to_string());
        let ledger_id = interner.intern_text(&ref_ledger.to_string());
        let expected_id = interner.intern_text("true");
        let expected_reason_id = interner.intern_text("\"frozen_manifest\"");
        let owner_id = interner.intern_text(&serde_json::to_string(&query.owner).expect("owner"));
        let campaign_id = interner.intern_text(&serde_json::to_string(&campaign).expect("campaign"));
        let request_binding_id = interner.intern_text(
            &json!({"state":"none","request_ids":[],"reason":"native_campaign_has_no_ectl_request"})
                .to_string(),
        );
        let unreported_id = interner.intern_text(
            &json!({"origin_campaign_id":null,"execution_state":null,"coverage_state":null,
                "source":null,"attempts":null,"attempts_scope":null,"next_retry_at":null,
                "last_error_class":null,"proof_ids":[]})
            .to_string(),
        );
        let unreported_retry_daily_id = interner.intern_text(
            &json!({"supported":true,"eligible":false,"reason":"native_state_not_reported",
                "native_owner":&query.owner,"coordinate_revision":null,"not_before":null})
            .to_string(),
        );
        let unreported_retry_minute_id = interner.intern_text(
            &json!({"supported":false,"eligible":false,"reason":"native_state_not_reported",
                "native_owner":&query.owner,"coordinate_revision":null,"not_before":null})
            .to_string(),
        );
        let null_id = interner.intern_text("null");
        let identity_keys_some = interner.key_set(&[
            "asset", "bucket_id", "bucket_kind", "listing_exchange", "market",
            "market_timezone", "security_key", "symbol", "timeframe", "venue",
        ]);
        let identity_keys_none = interner.key_set(&[
            "asset", "bucket_id", "bucket_kind", "listing_exchange", "market",
            "market_timezone", "symbol", "timeframe", "venue",
        ]);
        let mut quoted = String::with_capacity(80);
        for (member, coord_id) in members.drain(..) {
            let row_id = member.row_id_for(&coord_id);
            let (reported_part, retry_part, retry_descriptor) = if member.reported.is_none() {
                let daily = matches!(member.timeframe.as_str(), "D" | "W" | "M" | "Y");
                (
                    unreported_id,
                    if daily {
                        unreported_retry_daily_id
                    } else {
                        unreported_retry_minute_id
                    },
                    None,
                )
            } else {
                let (reported, descriptor) = reported_fields_with_id(&member, &coord_id);
                let retry = retry_fields(&member, descriptor.as_ref());
                (
                    interner.intern_text(&reported.to_string()),
                    interner.intern_text(&retry.to_string()),
                    descriptor,
                )
            };
            quoted.clear();
            quoted.push('"');
            quoted.push_str(&coord_id);
            quoted.push('"');
            let coord_part = interner.intern_text(&quoted);
            quoted.clear();
            quoted.push('"');
            quoted.push_str(&row_id);
            quoted.push('"');
            let row_id_part = interner.intern_text(&quoted);
            let identity_part = {
                let mut text = |value: &str| {
                    interner.intern_text(&serde_json::to_string(value).expect("identity text"))
                };
                let asset = text(&member.asset);
                let bucket_id = text(&member.bucket_id);
                let bucket_kind = text(&member.bucket_kind);
                let market = text(&member.market);
                let market_timezone = text(&member.timezone);
                let symbol = text(&member.symbol);
                let timeframe = text(&member.timeframe);
                let venue = text(&member.venue);
                let listing = match member.listing_exchange.as_deref() {
                    Some(value) => text(value),
                    None => null_id,
                };
                match member.security_key.as_deref() {
                    Some(key) => {
                        let key = text(key);
                        interner.object_part(
                            identity_keys_some,
                            Box::new([
                                asset, bucket_id, bucket_kind, listing, market,
                                market_timezone, key, symbol, timeframe, venue,
                            ]),
                        )
                    }
                    None => interner.object_part(
                        identity_keys_none,
                        Box::new([
                            asset, bucket_id, bucket_kind, listing, market,
                            market_timezone, symbol, timeframe, venue,
                        ]),
                    ),
                }
            };
            let json = interner.row_parts(
                keys_id,
                Box::new([
                    coord_part,
                    evidence_id,
                    expected_id,
                    expected_reason_id,
                    identity_part,
                    ledger_id,
                    owner_id,
                    reported_part,
                    request_binding_id,
                    retry_part,
                    row_id_part,
                    campaign_id,
                ]),
            );
            rows.push(MaterializedRow {
                key: member.sort_key(),
                class: ref_class,
                json,
                retry: retry_descriptor.map(Box::new),
            });
        }
    } else {
        for (member, coord_id) in members.drain(..) {
            let (reported, retry_descriptor) = reported_fields_with_id(&member, &coord_id);
            let (ledger, evidence) = if deep {
                evidence(root, &member, view.as_ref(), &mut evidence_bytes)
            } else {
                reference_evidence()
            };
            let request_binding = json!({"state":"none","request_ids":[],
                "reason":"native_campaign_has_no_ectl_request"});
            let mut identity = json!({"asset":member.asset,"market":member.market,"venue":member.venue,
                    "symbol":member.symbol,"timeframe":member.timeframe,"bucket_id":member.bucket_id,
                    "bucket_kind":member.bucket_kind,"listing_exchange":member.listing_exchange,
                    "market_timezone":member.timezone});
            if let Some(security_key) = &member.security_key {
                identity["security_key"] = json!(security_key);
            }
            let body = json!({
                "row_id":member.row_id_for(&coord_id),"coordinate_id":coord_id,
                "owner":member.owner,"snapshot_campaign_id":member.campaign,
                "identity":identity,
                "expected":true,"expected_reason":"frozen_manifest",
                "reported":reported,"ledger":ledger,"evidence":evidence,
                "request_binding":request_binding,
                "retry":retry_fields(&member,retry_descriptor.as_ref())
            });
            if !query.filters.is_empty() {
                let row_filters = filters_for(&body);
                if !query
                    .filters
                    .iter()
                    .all(|(key, value)| row_filters.get(key) == Some(value))
                {
                    continue;
                }
            }
            rows.push(MaterializedRow {
                key: member.sort_key(),
                class: coverage_class(&body),
                json: interner.row(&body),
                retry: retry_descriptor.map(Box::new),
            });
        }
    }
    rows.sort_by(|left, right| left.key.cmp(&right.key));
    if rows.len() > campaign_row_cap(&query.owner) || rows.windows(2).any(|pair| pair[0].key == pair[1].key) {
        return Err(Failure("invalid", "invalid_source"));
    }
    interner.finish();
    let bytes = rows_charge(&rows, &interner).ok_or(Failure("too_large", "snapshot_memory_limit"))?;
    let charge = crate::ingestion_observability::reserve_shared_snapshot(bytes)
        .map_err(|_| Failure("too_large", "snapshot_memory_limit"))?;
    let observed_at = now();
    let id = snapshot_id(
        boot_nonce,
        snapshot_sequence,
        &query.owner,
        &campaign,
        &manifest,
        &rows,
        &interner,
        blocked.as_ref(),
    );
    Ok(Arc::new(Block {
        id,
        scope: query.scope(),
        owner: query.owner.clone(),
        campaign,
        manifest,
        target,
        started_at,
        observed_at,
        created: Instant::now(),
        acquired: Mutex::new(None),
        rows: rows.into_boxed_slice(),
        table: interner,
        blocked,
        _charge: charge,
    }))
}

/// Bytes this snapshot really retains: row structs, keys, per-row piece
/// pointers and each distinct interned piece once.
fn rows_charge(rows: &[MaterializedRow], interner: &crate::ingestion_observability::RowInterner) -> Option<usize> {
    rows.iter().try_fold(
        2048usize.checked_add(interner.retained_bytes())?,
        |sum, row| {
            sum.checked_add(std::mem::size_of::<MaterializedRow>())?
                .checked_add(row.key.capacity())?
                .checked_add(row.json.own_bytes())?
                .checked_add(row.retry.as_ref().map_or(0, |retry| {
                    std::mem::size_of::<RetryDescriptor>() + retry.heap_bytes()
                }))
        },
    )
}

#[cfg(test)]
fn test_full_market_rows(
    count: usize,
) -> (Vec<MaterializedRow>, crate::ingestion_observability::RowInterner, Duration) {
    let mut interner = crate::ingestion_observability::RowInterner::default();
    let mut intern_time = Duration::ZERO;
    let mut probes = Vec::new();
    let rows: Vec<MaterializedRow> = (0..count)
        .map(|i| {
            let body = json!({"row_id":format!("{:064x}", i),"coordinate_id":format!("{:064x}", i + 1),
                "owner":"us_incremental","snapshot_campaign_id":"us-equity-2026-12-10-1",
                "identity":{"asset":"equity_us","market":"us","venue":"regular","symbol":format!("Z{i:05}"),
                    "timeframe":"1m","bucket_id":"2026-12-10","bucket_kind":"trading_date_scope",
                    "listing_exchange":"NAS","market_timezone":"America/New_York"},
                "expected":true,"expected_reason":"frozen_manifest",
                "reported":{"origin_campaign_id":null,"execution_state":null,"coverage_state":null,"source":null,
                    "attempts":null,"attempts_scope":null,"next_retry_at":null,"last_error_class":null,"proof_ids":[]},
                "ledger":{"state":"reference","note":"x".repeat(200)},
                "evidence":{"coverage_state":"unavailable","coverage_complete":false,"source_mix":null},
                "request_binding":{"state":"none","request_ids":[],"reason":"native_campaign_has_no_ectl_request"},
                "retry":{"eligible":false,"reason":"not_retryable"}});
            let at = Instant::now();
            let json = interner.row(&body);
            intern_time += at.elapsed();
            if i % 20_000 == 0 {
                probes.push((i, body.to_string()));
            }
            MaterializedRow { key: format!("k{i:06}"), class: coverage_class(&body), json, retry: None }
        })
        .collect();
    interner.finish();
    for (i, expected) in probes {
        assert_eq!(rows[i].json.render(&interner), expected);
    }
    (rows, interner, intern_time)
}

#[cfg(test)]
pub(crate) struct TestFullMarket {
    _rows: Vec<MaterializedRow>,
    charge: crate::ingestion_observability::Charge,
    bytes: usize,
}
#[cfg(test)]
impl TestFullMarket {
    pub(crate) fn charge_bytes(&self) -> usize {
        let _ = &self.charge;
        self.bytes
    }
}
#[cfg(test)]
pub(crate) fn test_full_market_charge(count: usize) -> TestFullMarket {
    let (rows, interner, _) = test_full_market_rows(count);
    let bytes = rows_charge(&rows, &interner).unwrap();
    let charge = crate::ingestion_observability::reserve_shared_snapshot(bytes).unwrap();
    TestFullMarket { _rows: rows, charge, bytes }
}

/// Live-scale expected snapshot (BT #110): `symbols` x `timeframes` rows shaped
/// like the `build_block` fast path, with real-length `by-id` security keys.
/// `nested == false` reproduces the pre-fix one-string-per-row identity.
#[cfg(test)]
pub(crate) fn test_live_scale_expected(
    owner: &str,
    symbols: usize,
    timeframes: &[&str],
    nested: bool,
) -> TestFullMarket {
    let mut interner = crate::ingestion_observability::RowInterner::default();
    let keys_id = interner.key_set(&EXPECTED_ROW_KEYS);
    let (ref_ledger, ref_evidence) = reference_evidence();
    let ref_class = coverage_class(&json!({ "evidence": &ref_evidence }));
    let shared = |i: &mut crate::ingestion_observability::RowInterner, v: String| i.intern_text(&v);
    let evidence_id = shared(&mut interner, ref_evidence.to_string());
    let ledger_id = shared(&mut interner, ref_ledger.to_string());
    let expected_id = shared(&mut interner, "true".into());
    let reason_id = shared(&mut interner, "\"frozen_manifest\"".into());
    let owner_id = shared(&mut interner, serde_json::to_string(owner).unwrap());
    let campaign_id = shared(&mut interner, "\"us-equity-2026-12-11-1\"".into());
    let binding_id = shared(
        &mut interner,
        json!({"state":"none","request_ids":[],"reason":"native_campaign_has_no_ectl_request"}).to_string(),
    );
    let reported_id = shared(&mut interner, json!({"origin_campaign_id":null,"execution_state":null,
        "coverage_state":null,"source":null,"attempts":null,"attempts_scope":null,
        "next_retry_at":null,"last_error_class":null,"proof_ids":[]}).to_string());
    let retry_id = shared(&mut interner, json!({"supported":true,"eligible":false,
        "reason":"native_state_not_reported","native_owner":owner,"coordinate_revision":null,
        "not_before":null}).to_string());
    let null_id = interner.intern_text("null");
    let keys_some = interner.key_set(&["asset","bucket_id","bucket_kind","listing_exchange","market",
        "market_timezone","security_key","symbol","timeframe","venue"]);
    let mut rows = Vec::with_capacity(symbols * timeframes.len());
    for s in 0..symbols {
        let symbol = format!("Z{s:05}");
        let security_key = format!("cik-{s:010}__s-S{s:09}__c-C{s:09}");
        for tf in timeframes {
            let coord = format!("coord1:{:064x}", s * 31 + tf.len());
            let row_id = format!("{:064x}", s * 131 + tf.len() * 7 + tf.as_bytes()[0] as usize);
            let identity_part = if nested {
                let mut text = |v: &str| interner.intern_text(&serde_json::to_string(v).unwrap());
                let parts = [text("equity_us"), text("2026-12-11"), text("trading_date_scope"), null_id,
                    text("us"), text("America/New_York"), text(&security_key), text(&symbol),
                    text(tf), text("regular")];
                interner.object_part(keys_some, Box::new(parts))
            } else {
                let body = serde_json::to_string(&IdentityBody {
                    asset: "equity_us", bucket_id: "2026-12-11", bucket_kind: "trading_date_scope",
                    listing_exchange: None, market: "us", market_timezone: "America/New_York",
                    security_key: Some(&security_key), symbol: &symbol, timeframe: tf, venue: "regular",
                }).unwrap();
                interner.intern_text(&body)
            };
            let coord_part = interner.intern_text(&format!("\"{coord}\""));
            let row_part = interner.intern_text(&format!("\"{row_id}\""));
            let json = interner.row_parts(keys_id, Box::new([coord_part, evidence_id, expected_id,
                reason_id, identity_part, ledger_id, owner_id, reported_id, binding_id, retry_id,
                row_part, campaign_id]));
            rows.push(MaterializedRow { key: format!("{owner}:{symbol}:{tf}:{row_id}"), class: ref_class, json, retry: None });
        }
    }
    interner.finish();
    let bytes = rows_charge(&rows, &interner).unwrap();
    let charge = crate::ingestion_observability::reserve_shared_snapshot(bytes).unwrap();
    TestFullMarket { _rows: rows, charge, bytes }
}

fn snapshot_id(
    boot_nonce: &str,
    snapshot_sequence: u64,
    owner: &str,
    campaign: &str,
    manifest: &str,
    rows: &[MaterializedRow],
    table: &crate::ingestion_observability::RowInterner,
    blocked: Option<&BlockedState>,
) -> String {
    // Streamed so the id never needs every rendered body in memory at once.
    let mut hasher = Sha256::new();
    hasher.update(
        serde_json::to_vec(&(
            "n7-expected-snapshot.v1",
            boot_nonce,
            snapshot_sequence,
            owner,
            campaign,
            manifest,
        ))
        .expect("typed coordinate descriptor"),
    );
    for row in rows {
        row.json.hash_into(table, &mut hasher);
        hasher.update(b"\n");
    }
    hasher.update(
        serde_json::to_vec(&blocked.map(|state| (state.stopped_reason, &state.scopes)))
            .expect("typed coordinate descriptor"),
    );
    format!("expected1:{}", hex::encode(hasher.finalize()))
}

impl ExpectedCoordinateCache {
    fn find(&self, scope: &str, id: Option<&str>, fresh: bool) -> Option<Arc<Block>> {
        let mut state = self.state.lock().unwrap();
        state.snapshots.retain(|block| block.retained());
        state.current.retain(|_, block| block.retained());
        let candidates = state
            .current
            .get(scope)
            .into_iter()
            .chain(state.snapshots.iter());
        candidates
            .filter(|block| block.retained())
            .find(|block| {
                block.scope == scope
                    && id.is_none_or(|id| block.id == id)
                    && (!fresh || block.created.elapsed() < FRESH)
            })
            .cloned()
    }

    /// Pins `block` for reading — acquires the `acquired` timestamp (if not
    /// already set) under `self.state` lock first so the locking order matches
    /// `spawn_build` / `release_unpinned` (state → acquired). If the block is
    /// no longer in `current` or `snapshots` but is still alive and within its
    /// retention window, it is rescued back into `snapshots` so a concurrent
    /// cursor read is not evicted mid-flight.
    fn pin_for_read(&self, block: &Arc<Block>) {
        let mut state = self.state.lock().unwrap();
        block.acquired.lock().unwrap().get_or_insert_with(Instant::now);
        let in_current = state.current.values().any(|b| Arc::ptr_eq(b, block));
        let in_snapshots = state.snapshots.iter().any(|b| Arc::ptr_eq(b, block));
        if !in_current && !in_snapshots && block.retained() {
            state.snapshots.push_back(block.clone());
        }
    }

    fn spawn_build(
        self: &Arc<Self>,
        permit: tokio::sync::OwnedMutexGuard<()>,
        root: String,
        owner: Arc<crate::series_ledger_store::StoreHandle>,
        query: Query,
        scope: String,
    ) -> tokio::task::JoinHandle<Result<Arc<Block>>> {
        let this = self.clone();
        let boot_nonce = self.boot_nonce.clone();
        let snapshot_sequence = self.snapshot_sequence.fetch_add(1, Ordering::Relaxed);
        tokio::task::spawn_blocking(move || {
            let _permit = permit;
            // Reclaim expired leases before reserving the next snapshot.
            {
                let mut state = this.state.lock().unwrap();
                state.snapshots.retain(|block| block.retained());
                state.current.retain(|_, block| block.retained());
            }
            // Safety net: when the budget refuses the build, drop this scope's
            // superseded snapshot unless a cursor still pins it, then retry once.
            let result = crate::ingestion_observability::build_with_release(
                || build_block(&root, owner.clone(), &query, &boot_nonce, snapshot_sequence),
                |failure: &Failure| failure.1 == "snapshot_memory_limit",
                || this.release_unpinned(&scope),
            );
            match &result {
                Ok(block) => {
                    let mut state = this.state.lock().unwrap();
                    state.snapshots.retain(|block| block.retained());
                    state.current.retain(|_, block| block.retained());
                    if let Some(old) = state.current.insert(scope, block.clone()) {
                        // Only a snapshot a cursor/retry actually pinned must
                        // outlive its replacement; an unpinned one is released now.
                        if old.retained() && old.acquired.lock().unwrap().is_some() {
                            state.snapshots.push_back(old);
                        }
                    }
                }
                Err(failure) => {
                    tracing::warn!(
                        owner = %query.owner,
                        availability = failure.0,
                        code = failure.1,
                        "expected-coordinates projection build failed"
                    );
                }
            }
            this.notify.notify_waiters();
            result
        })
    }

    /// Budget-refusal release: frees expired and never-pinned snapshots that
    /// only this cache holds (`strong_count == 1`; a block an in-flight request
    /// still holds would free nothing). Returns whether any blocks were actually
    /// released (counts removals, not the global RETAINED delta, to avoid racing
    /// with concurrent allocations in other caches).
    fn release_unpinned(&self, scope: &str) -> bool {
        let mut released = 0usize;
        let mut state = self.state.lock().unwrap();
        // Drop expired entries before counting sole-owned blocks.
        state.snapshots.retain(|block| block.retained());
        state.current.retain(|_, block| block.retained());
        // Release unretained/sole-owned snapshots (no cursor holds them).
        let snap_before = state.snapshots.len();
        state.snapshots.retain(|block| {
            Arc::strong_count(block) > 1 || block.acquired.lock().unwrap().is_some()
        });
        released += snap_before - state.snapshots.len();
        // Release sole-owned, evictable current entries.
        state.current.retain(|key, block| {
            let sole = Arc::strong_count(block) == 1 && block.acquired.lock().unwrap().is_none();
            let evictable = key == scope || block.created.elapsed() >= FRESH;
            if sole && evictable {
                released += 1;
                false
            } else {
                true
            }
        });
        released > 0
    }

    fn resolve_stale_refresh(
        outcome: std::result::Result<
            std::result::Result<Result<Arc<Block>>, tokio::task::JoinError>,
            tokio::time::error::Elapsed,
        >,
        retained: Arc<Block>,
    ) -> Result<Arc<Block>> {
        match outcome {
            Ok(Ok(Ok(fresh))) => Ok(fresh),
            // Propagate fast fail-closed rejections (e.g. corrupt/absent
            // checkpoint) instead of masking them behind an older block.
            Ok(Ok(Err(failure))) => Err(failure),
            // Never mask a panicked/aborted blocking worker behind a stale block.
            Ok(Err(_)) => Err(Failure("unavailable", "projection_unavailable")),
            // Refresh exceeded STALE_WAIT; serve the retained snapshot while
            // the detached worker completes in the background.
            Err(_) => Ok(retained),
        }
    }

    async fn ensure(
        self: &Arc<Self>,
        root: String,
        owner: Arc<crate::series_ledger_store::StoreHandle>,
        query: Query,
    ) -> Result<Arc<Block>> {
        let scope = query.scope();
        if let Some(block) = self.find(&scope, None, true) {
            return Ok(block);
        }
        // Mirror `ProjectionCache`: when a retained snapshot exists for this
        // scope (`age < RETENTION`), kick off a single-flight background
        // refresh, give it `STALE_WAIT` to land, and otherwise serve the
        // retained snapshot (with accurate `projection_age_ms`/`projection_stale`)
        // instead of failing with a 503 timeout.
        if let Some(retained) = self.find(&scope, None, false) {
            if let Ok(permit) = self.build.clone().try_lock_owned() {
                let task = self.spawn_build(permit, root, owner, query, scope);
                let outcome = tokio::time::timeout(
                    crate::ingestion_observability::STALE_WAIT,
                    task,
                )
                .await;
                return Self::resolve_stale_refresh(outcome, retained);
            }
            let notified = self.notify.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            let _ = tokio::time::timeout(crate::ingestion_observability::STALE_WAIT, notified)
                .await;
            if let Some(fresh) = self.find(&scope, None, true) {
                return Ok(fresh);
            }
            return Ok(retained);
        }
        // Another scope's completed build cannot satisfy this request. Queue
        // behind it, recheck our own scope, then build under the same bound.
        let deadline =
            tokio::time::Instant::now() + crate::ingestion_observability::PROJECTION_TIMEOUT;
        let permit = tokio::time::timeout_at(deadline, self.build.clone().lock_owned())
            .await
            .map_err(|_| Failure("unavailable", "projection_busy"))?;
        if let Some(block) = self.find(&scope, None, true) {
            return Ok(block);
        }
        let task = self.spawn_build(permit, root, owner, query, scope);
        match tokio::time::timeout_at(deadline, task).await {
            Ok(Ok(result)) => result,
            Ok(Err(_)) => Err(Failure("unavailable", "projection_unavailable")),
            Err(_) => Err(Failure("unavailable", "projection_timeout")),
        }
    }

    /// Non-blocking startup warmup for the three default unfiltered owner
    /// scopes so the first post-restart UI read shares or hits a warmed cache.
    pub(crate) async fn warmup_defaults(
        self: &Arc<Self>,
        root: String,
        owner: Arc<crate::series_ledger_store::StoreHandle>,
    ) {
        const DEFAULTS: [(&str, &str); 3] = [
            ("kr_incremental", "_update.json"),
            ("us_incremental", "_us_update.json"),
            ("us_period_incremental", "_us_period_update.json"),
        ];
        for (target_owner, checkpoint_file) in DEFAULTS {
            if crate::candle_store::collection_gate::is_shutting_down(&root) {
                break;
            }
            let checkpoint_path = Path::new(&root)
                .join("candle-store")
                .join(checkpoint_file);
            if !checkpoint_path.exists() {
                continue;
            }
            let Ok(query) = Query::parse(Some(&format!("owner={target_owner}"))) else {
                continue;
            };
            if let Err(failure) = self.ensure(root.clone(), owner.clone(), query).await {
                tracing::warn!(
                    owner = target_owner,
                    availability = failure.0,
                    code = failure.1,
                    "expected-coordinates startup warmup finished without cached block"
                );
            }
        }
    }

    pub(crate) fn resolve_retry(
        &self,
        snapshot: &str,
        owner: &str,
        campaign: &str,
        coordinate: &str,
        revision: &str,
    ) -> Result<RetryDescriptor> {
        #[cfg(test)]
        if let Some(descriptor) = self.retry_fixtures.lock().unwrap().get(snapshot) {
            if descriptor.owner != owner
                || descriptor.campaign != campaign
                || descriptor.coordinate_id != coordinate
                || descriptor.revision != revision
            {
                return Err(Failure("invalid", "coordinate_changed"));
            }
            return Ok(descriptor.clone());
        }
        let mut state = self.state.lock().unwrap();
        state.snapshots.retain(|block| block.retained());
        state.current.retain(|_, block| block.retained());
        let block = state
            .current
            .values()
            .chain(state.snapshots.iter())
            .find(|block| block.id == snapshot && block.retained())
            .ok_or(Failure("unavailable", "snapshot_expired"))?;
        if block.owner != owner || block.campaign != campaign {
            return Err(Failure("invalid", "coordinate_changed"));
        }
        let descriptor = block
            .rows
            .iter()
            .filter_map(|row| row.retry.as_deref())
            .find(|descriptor| descriptor.coordinate_id == coordinate)
            .ok_or(Failure("absent", "coordinate_not_found"))?;
        if descriptor.revision != revision {
            return Err(Failure("invalid", "coordinate_changed"));
        }
        Ok(descriptor.clone())
    }

    #[cfg(test)]
    pub(crate) fn insert_retry_fixture(&self, snapshot: &str, descriptor: RetryDescriptor) {
        self.retry_fixtures
            .lock()
            .unwrap()
            .insert(snapshot.into(), descriptor);
    }

    fn page(&self, query: &Query, block: Arc<Block>, root: &str) -> Result<Value> {
        let mut last = None;
        if let Some(cursor) = &query.cursor {
            let (body, signature) = cursor
                .split_once('.')
                .ok_or(Failure("invalid", "invalid_query"))?;
            let bytes = URL_SAFE_NO_PAD
                .decode(body)
                .map_err(|_| Failure("invalid", "invalid_query"))?;
            let expected = crate::ingestion_observability::shared_cursor_mac(&bytes)
                .map_err(|_| Failure("unavailable", "cursor_unavailable"))?;
            let supplied = URL_SAFE_NO_PAD
                .decode(signature)
                .map_err(|_| Failure("invalid", "invalid_query"))?;
            if expected != supplied {
                return Err(Failure("invalid", "invalid_query"));
            }
            let payload: Value =
                serde_json::from_slice(&bytes).map_err(|_| Failure("invalid", "invalid_query"))?;
            if payload["snapshot_id"] != block.id || payload["binding"] != query.cursor_binding() {
                return Err(Failure("invalid", "invalid_query"));
            }
            last = payload["last"].as_str().map(str::to_string);
            if last.is_none() {
                return Err(Failure("invalid", "invalid_query"));
            }
        }
        self.pin_for_read(&block);
        if last
            .as_ref()
            .is_some_and(|last| !block.rows.iter().any(|row| &row.key == last))
        {
            return Err(Failure("invalid", "invalid_query"));
        }
        if let Some(blocked) = &block.blocked {
            let age = block.created.elapsed().as_millis() as u64;
            let value = json!({
                "schema_version":1,"population":"frozen_expected_coordinates","owner":block.owner,
                "snapshot_campaign_id":block.campaign,"manifest_sha256":Value::Null,
                "snapshot_id":block.id,"snapshot_semantics":"materialized_coordinate_read_set",
                "snapshot_started_at":block.started_at,"observed_at":block.observed_at,
                "target":{"target_date":block.target,"market_timezone":if block.owner=="kr_incremental"{"Asia/Seoul"}else{"America/New_York"}},
                "authority":"campaign_scope_blocked","evidence_level":"mixed_coordinate_evidence",
                "coverage_state":"blocked","reason":"campaign_scope_blocked",
                "stopped_reason":blocked.stopped_reason,"blocker_count":blocked.scopes.len(),
                "scope_blocks":blocked.scopes,
                "projection_age_ms":age,"projection_stale":age>15_000,"total":0,
                "returned_count":0,"next_cursor":Value::Null,
                "counts":{"certified":0,"incomplete":0,"unavailable":0,"conflict":0},"rows":[]
            });
            if value.to_string().len() > PAGE_CAP {
                return Err(Failure("too_large", "detail_too_large"));
            }
            return Ok(value);
        }
        let mut visibility = crate::candle_trash::ObservationFilter::new(root);
        let mut visible_rows=Vec::new();
        for row in block.rows.iter() {
            if visibility.visible(&Value::Null).map_err(|_| Failure("unavailable","collection_visibility_unavailable"))? { visible_rows.push(row); }
        }
        let mut page = Vec::new();
        let mut bytes = 8192usize;
        let mut last_key = None;
        let mut more = false;
        for row in visible_rows
            .iter()
            .filter(|row| last.as_ref().is_none_or(|last| row.key > *last))
        {
            let rendered = row.json.render(&block.table);
            if rendered.len() + 8192 > PAGE_CAP {
                return Err(Failure("too_large", "detail_too_large"));
            }
            if page.len() == query.limit || bytes + rendered.len() > PAGE_CAP {
                more = true;
                break;
            }
            bytes += rendered.len();
            page.push(serde_json::from_str::<Value>(&rendered).expect("materialized row"));
            last_key = Some(row.key.as_str());
        }
        let next_cursor = if more {
            let body = serde_json::to_vec(&json!({"snapshot_id":block.id,
                "binding":query.cursor_binding(),"last":last_key.ok_or(Failure("too_large","detail_too_large"))?}))
                .expect("cursor body");
            let signature = crate::ingestion_observability::shared_cursor_mac(&body)
                .map_err(|_| Failure("unavailable", "cursor_unavailable"))?;
            Some(format!(
                "{}.{}",
                URL_SAFE_NO_PAD.encode(body),
                URL_SAFE_NO_PAD.encode(signature)
            ))
        } else {
            None
        };
        let mut counts = BTreeMap::from([
            ("certified", 0u64),
            ("incomplete", 0),
            ("unavailable", 0),
            ("conflict", 0),
        ]);
        let mut tally = [0u64; 4];
        for row in visible_rows.iter() {
            tally[row.class as usize] += 1;
        }
        for (key, index) in [("certified", 0), ("incomplete", 1), ("unavailable", 2), ("conflict", 3)] {
            *counts.get_mut(key).unwrap() += tally[index];
        }
        let age = block.created.elapsed().as_millis() as u64;
        let value = json!({
            "schema_version":1,"population":"frozen_expected_coordinates","owner":block.owner,
            "snapshot_campaign_id":block.campaign,"manifest_sha256":block.manifest,
            "snapshot_id":block.id,"snapshot_semantics":"materialized_coordinate_read_set",
            "snapshot_started_at":block.started_at,"observed_at":block.observed_at,
            "target":{"target_date":block.target,"market_timezone":if block.owner=="kr_incremental"{"Asia/Seoul"}else{"America/New_York"}},
            "authority":"frozen_manifest_with_coordinate_evidence","evidence_level":"mixed_coordinate_evidence",
            "projection_age_ms":age,"projection_stale":age>15_000,"total":visible_rows.len(),
            "returned_count":page.len(),"next_cursor":next_cursor,"counts":counts,"rows":page
        });
        if value.to_string().len() > PAGE_CAP {
            return Err(Failure("too_large", "detail_too_large"));
        }
        Ok(value)
    }
}

pub async fn handler(
    State(engine): State<Arc<EngineState>>,
    Extension(startup): Extension<Arc<Startup>>,
    RawQuery(raw): RawQuery,
) -> std::result::Result<Json<Value>, (StatusCode, Json<Value>)> {
    let query = Query::parse(raw.as_deref()).map_err(Failure::response)?;
    let cache = engine.candle_ingestion.expected_coordinates.clone();
    let block = if query.snapshot.is_some() || query.cursor.is_some() {
        let mut cursor_id = None;
        if let Some(cursor) = &query.cursor {
            let (encoded, signature) = cursor
                .split_once('.')
                .ok_or_else(|| Failure("invalid", "invalid_query").response())?;
            let bytes = URL_SAFE_NO_PAD
                .decode(encoded)
                .map_err(|_| Failure("invalid", "invalid_query").response())?;
            let supplied = URL_SAFE_NO_PAD
                .decode(signature)
                .map_err(|_| Failure("invalid", "invalid_query").response())?;
            let expected = crate::ingestion_observability::shared_cursor_mac(&bytes)
                .map_err(|_| Failure("unavailable", "cursor_unavailable").response())?;
            if supplied != expected {
                return Err(Failure("invalid", "invalid_query").response());
            }
            let payload: Value = serde_json::from_slice(&bytes)
                .map_err(|_| Failure("invalid", "invalid_query").response())?;
            if payload["binding"] != query.cursor_binding() {
                return Err(Failure("invalid", "invalid_query").response());
            }
            let body = payload["snapshot_id"]
                .as_str()
                .map(str::to_string)
                .ok_or_else(|| Failure("invalid", "invalid_query").response())?;
            if query.snapshot.as_deref().is_some_and(|id| id != body) {
                return Err(Failure("invalid", "invalid_query").response());
            }
            cursor_id = Some(body);
        }
        let id = query.snapshot.as_deref().or(cursor_id.as_deref());
        cache
            .find(&query.scope(), id, false)
            .ok_or_else(|| Failure("unavailable", "snapshot_expired").response())?
    } else {
        let owner = startup
            .owner
            .clone()
            .ok_or_else(|| Failure("unavailable", "storage_unavailable").response())?;
        cache
            .ensure(engine.data_root.clone(), owner, query.clone())
            .await
            .map_err(Failure::response)?
    };
    cache
        .page(&query, block, &engine.data_root)
        .map(Json)
        .map_err(Failure::response)
}

/// Re-read the current native checkpoint/manifest and require the exact L
/// revision again immediately before dispatch. This does not consult a cached L
/// snapshot and therefore detects campaign rotation or attempt advancement.
pub(crate) fn resolve_current_retry(
    root: &str,
    owner: &str,
    campaign: &str,
    coordinate: &str,
    revision: &str,
) -> Result<RetryDescriptor> {
    let Loaded { members, campaign: current_campaign, .. } = load_members(root, owner)?;
    if current_campaign != campaign {
        return Err(Failure("invalid", "coordinate_changed"));
    }
    let member = members
        .into_iter()
        .find(|member| member.coordinate_id() == coordinate)
        .ok_or(Failure("absent", "coordinate_not_found"))?;
    let (_, descriptor) = reported_fields(&member);
    let descriptor = descriptor.ok_or(Failure("absent", "coordinate_not_found"))?;
    if descriptor.revision != revision {
        return Err(Failure("invalid", "coordinate_changed"));
    }
    Ok(descriptor)
}

/// Restart-only recovery lookup. The durable journal already bound the original
/// L revision; after a persisted native intent, attempt counters legitimately
/// change that revision. Resume by the still-identical native key/campaign
/// instead of misclassifying the consumed attempt as a superseded coordinate.
pub(crate) fn resolve_recovered_native_retry(
    root: &str,
    owner: &str,
    campaign: &str,
    native_key: &str,
) -> Result<RetryDescriptor> {
    let Loaded { members, campaign: current_campaign, .. } = load_members(root, owner)?;
    if current_campaign != campaign {
        return Err(Failure("invalid", "coordinate_changed"));
    }
    members
        .into_iter()
        .find(|member| member.native_key == native_key)
        .and_then(|member| reported_fields(&member).1)
        .ok_or(Failure("absent", "coordinate_not_found"))
}

#[cfg(test)]
pub(crate) fn test_current_retry_descriptors(
    root: &str,
    owner: &str,
) -> Result<Vec<RetryDescriptor>> {
    let Loaded { members, .. } = load_members(root, owner)?;
    Ok(members
        .iter()
        .filter_map(|member| reported_fields(member).1)
        .collect())
}

#[cfg(test)]
pub(crate) fn test_expected_and_retry_at_supported_scale(root: &str) {
    let query = Query::parse(Some("owner=us_incremental&symbol=Z00000&timeframe=5m")).unwrap();
    let store = crate::series_ledger_store::test_owner(root);
    let block = build_block(root, store, &query, "b26-test", 0).unwrap();
    assert_eq!(block.rows.len(), 1);
    let descriptor = block.rows[0].retry.as_deref().unwrap();
    let resolved = resolve_current_retry(
        root, &query.owner, &descriptor.campaign, &descriptor.coordinate_id, &descriptor.revision,
    ).unwrap();
    assert_eq!(resolved.native_key, "us:regular:Z00000:5m:2026-09-04");
}

#[cfg(test)]
pub(crate) fn test_expected_page_for_owner(root: &str, owner: &str) -> std::result::Result<Value, &'static str> {
    let query = Query::parse(Some(&format!("owner={owner}"))).map_err(|failure| failure.1)?;
    let store = crate::series_ledger_store::test_owner(root);
    let block = build_block(root, store, &query, "bt136-test", 0).map_err(|failure| failure.1)?;
    ExpectedCoordinateCache::default()
        .page(&query, block, root)
        .map_err(|failure| failure.1)
}

#[cfg(test)]
pub(crate) fn test_checkpoint_budget(root: &str, expected_cap: usize) {
    assert_eq!(CHECKPOINT_CAP, expected_cap);
    let error = load_members(root, "kr_incremental").err().unwrap();
    assert_eq!((error.0, error.1), ("too_large", "too_large"));
}

#[cfg(test)]
mod tests {
    use super::*;

    include!("ingestion_coordinates_u28a_tests.rs");

    fn n7s9_2g_write(path: impl AsRef<Path>, bytes: &[u8]) {
        let path = path.as_ref();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }

    fn n7s9_2g_date_entry(date: &str) -> crate::data_integrity_ledger::SeriesDateEntry {
        crate::data_integrity_ledger::SeriesDateEntry {
            provider_bad_rows:vec![],
            trading_date: date.replace('-', ""),
            state: crate::data_integrity_ledger::SeriesDateState::Retry,
            expected: true,
            attempt_count: 1,
            next_retry_at: None,
            last_error_class: None,
            proof_id: "pending".into(),
            request_hash: "fixture-request".into(),
            calendar_proof_id: "pending-calendar".into(),
            observed_rows: 0,
            observed_rows_hash: String::new(),
            proof_kind: "fixture_pending".into(),
        }
    }

    fn n7s9_2g_calendar(dates: &[&str]) -> crate::data_integrity_ledger::MarketCalendarLedger {
        crate::data_integrity_ledger::MarketCalendarLedger {
            schema_version: 2,
            writer_revision: "n7s9-2g-fixture".into(),
            generated_at: "2026-09-30T00:00:00Z".into(),
            entries: dates
                .iter()
                .map(|date| crate::data_integrity_ledger::MarketCalendarEntry {
                    basis: "confirmed".into(),
                    market: "kr".into(),
                    venue: "krx".into(),
                    date: date.replace('-', ""),
                    state: crate::data_integrity_ledger::CalendarState::ConfirmedOpen,
                    source: "fixture".into(),
                    proof: crate::data_integrity_ledger::CalendarProof {
                        official: None,
                        proof_id: format!("calendar-{date}"),
                        kind: "fixture".into(),
                        provider_record_refs: vec![],
                        raw_response_refs: vec![],
                        request_hashes: vec![],
                        response_hashes: vec![],
                        end_proofs: vec![],
                        source_refs: vec![],
                        source_row_hashes: vec![],
                    },
                    boundary_overrides: None,
                    holiday_observation: None,
                })
                .collect(),
        }
    }

    fn n7s9_2g_activate_physical_store(
        root: &Path,
        dates: &[&str],
    ) -> Arc<crate::series_ledger_store::StoreHandle> {
        n7s9_2g_activate_period_store(root, dates, "D")
    }

    fn n7s9_2g_activate_period_store(
        root: &Path,
        dates: &[&str],
        timeframe: &str,
    ) -> Arc<crate::series_ledger_store::StoreHandle> {
        use crate::series_ledger_store::{format, paths};

        let owner = crate::series_ledger_store::test_owner(root);
        let epoch = "a".repeat(64);
        let store_ref = format!("candle-store/krx/{timeframe}/005930.csv");
        let store_ref = store_ref.as_str();
        let series = crate::data_integrity_ledger::SeriesLedgerSeries {
            asset: "equity_kr".into(),
            market: "kr".into(),
            venue: "krx".into(),
            symbol: "005930".into(),
            timeframe: timeframe.into(),
            eligibility: crate::data_integrity_ledger::EligibilityEvidence {
                listing_start_date: Some("2026-01-01".into()),
                listing_start_proof: "fixture-listing".into(),
                listing_end_date: None,
                listing_end_proof: String::new(),
                eligibility_start_date: "2026-01-01".into(),
                eligibility_start_proof: "fixture-eligibility".into(),
                eligibility_end_date: None,
                eligibility_end_proof: String::new(),
            },
            store_ref: store_ref.into(),
            dates: dates.iter().map(|date| n7s9_2g_date_entry(date)).collect(),
        };
        let namespace = root.join(paths::NAMESPACE);
        let payload_ref = paths::payload_ref(&epoch, store_ref);
        let envelope = format::CoordinateEnvelopeV2 {
            physical_format_version: 2,
            ledger_epoch: epoch.clone(),
            logical: series.clone(),
            projection_receipt: None,
        };
        n7s9_2g_write(
            namespace.join(&payload_ref),
            &format::encode(&envelope).unwrap(),
        );

        let coordinate_bucket = &format::sha(store_ref.as_bytes())[..2];
        let mut page_refs = Vec::with_capacity(256);
        for index in 0..256 {
            let bucket = format!("{index:02x}");
            let entries = if bucket == coordinate_bucket {
                vec![format::MetadataEntryV2::from_logical(
                    &series,
                    payload_ref.clone(),
                )]
            } else {
                vec![]
            };
            let page = format::MetadataPageV2 {
                physical_format_version: 2,
                ledger_epoch: epoch.clone(),
                bucket: bucket.clone(),
                entries,
            };
            let bytes = format::encode(&page).unwrap();
            let digest = format::sha(&bytes);
            let path = paths::page_ref(&epoch, &bucket, &digest);
            n7s9_2g_write(namespace.join(&path), &bytes);
            page_refs.push(format::PageRefV2 {
                bucket,
                path,
                sha256: digest,
            });
        }
        let root_metadata = format::MetadataRootV2 {
            physical_format_version: 2,
            ledger_epoch: epoch.clone(),
            metadata_generation: 1,
            logical_schema_version: 1,
            reconciled_at: "2026-09-30T00:00:00Z".into(),
            window_start: "2026-09-01".into(),
            window_end: "2026-09-30".into(),
            scan_complete: true,
            stats: crate::data_integrity_ledger::SeriesScanStats {
                files_discovered: 1,
                series_scanned: 1,
                bytes_read: 0,
                entries_written: dates.len(),
                limits: crate::data_integrity_ledger::ReconcileLimits {
                    max_series: 10,
                    max_bytes: 1 << 30,
                    max_entries: 100,
                    max_wall_seconds: 60,
                },
            },
            pages: page_refs,
        };
        let root_bytes = format::encode(&root_metadata).unwrap();
        let root_ref = paths::root_ref(&epoch, 1);
        n7s9_2g_write(namespace.join(&root_ref), &root_bytes);
        let active = format::ActiveV2 {
            physical_format_version: 2,
            ledger_epoch: epoch,
            metadata_generation: 1,
            metadata_root_ref: root_ref,
            metadata_root_sha256: format::sha(&root_bytes),
            migration_id: "n7s9-2g-fixture".into(),
        };
        n7s9_2g_write(
            namespace.join("ACTIVE.json"),
            &format::encode(&active).unwrap(),
        );
        assert_eq!(
            owner.try_read_view().unwrap().selection(),
            StoreSelection::New
        );
        owner
    }

    fn n7s9_2g_seed_rows(
        root: &Path,
        dates_and_raw_bytes: &[(&str, usize)],
    ) -> (
        Arc<crate::series_ledger_store::StoreHandle>,
        crate::data_integrity_ledger::MarketCalendarLedger,
    ) {
        let dates = dates_and_raw_bytes
            .iter()
            .map(|(date, _)| *date)
            .collect::<Vec<_>>();
        let calendar = n7s9_2g_calendar(&dates);
        n7s9_2g_write(
            root.join("shared/market-calendar/market-ledger.json"),
            &serde_json::to_vec(&calendar).unwrap(),
        );
        let owner = n7s9_2g_activate_physical_store(root, &dates);
        let canonical = root.join("candle-store/krx/D/005930.csv");
        let coordinate = crate::candle_wal::coordinate(root.to_str().unwrap(), &canonical).unwrap();
        let mut rows = Vec::with_capacity(dates_and_raw_bytes.len());
        for (index, (date, raw_bytes)) in dates_and_raw_bytes.iter().enumerate() {
            let parsed = NaiveDate::parse_from_str(date, "%Y-%m-%d").unwrap();
            let ts = parsed.and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp();
            let raw = format!("{index}{}", "x".repeat(raw_bytes.saturating_sub(1)));
            let response_hash = crate::candle_csv::sha(raw.as_bytes());
            let attributed = crate::candle_provenance::attribute_with(
                root.to_str().unwrap(),
                &coordinate,
                &[crate::candle::Candle::new(
                    ts,
                    100.0 + index as f64,
                    110.0 + index as f64,
                    90.0 + index as f64,
                    105.0 + index as f64,
                    1_000.0 + index as f64,
                )],
                "D",
                vec![crate::candle_ingestion::ProviderProof {
                    provider: "ls".into(),
                    endpoint_tr: "t8451".into(),
                    request_date_start: date.replace('-', ""),
                    request_date_end: date.replace('-', ""),
                    response_hash,
                    raw_response: raw,
                    ..Default::default()
                }],
            )
            .unwrap();
            rows.extend(attributed);
        }
        rows.sort_by_key(|row| row.candle.ts);
        let permit = owner.try_new_write().unwrap();
        crate::candle_wal::commit_new(&permit, root.to_str().unwrap(), &canonical, &rows).unwrap();
        drop(permit);
        (owner, calendar)
    }

    fn n7s9_2g_member(bucket: &str) -> Member {
        let date = NaiveDate::parse_from_str(bucket, "%Y-%m-%d").unwrap();
        Member {
            owner: "kr_incremental".into(),
            campaign: "campaign".into(),
            manifest: "a".repeat(64),
            target: bucket.into(),
            asset: "equity_kr".into(),
            market: "kr".into(),
            venue: "krx".into(),
            symbol: "005930".into(),
            timeframe: "D".into(),
            bucket_id: bucket.into(),
            security_key: None,
            bucket_kind: "trading_date_scope".into(),
            listing_exchange: None,
            timezone: "Asia/Seoul".into(),
            store_ref: "candle-store/krx/D/005930.csv".into(),
            native_key: "native".into(),
            reported: None,
            _boundary: Some(crate::candle_due::Decision::Due {
                period: crate::candle_expectations::PeriodKey {
                    timeframe: crate::candle_expectations::Timeframe::D,
                    venue: "krx".into(),
                    physical_ts: date.and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp(),
                    label: bucket.into(),
                    first_trading_date: date,
                    last_trading_date: date,
                    state: crate::candle_expectations::PeriodState::Closed,
                    forming_reason: None,
                    settlement_at: date.and_hms_opt(20, 30, 0).unwrap().and_utc().timestamp(),
                },
                proof: crate::candle_expectations::CalendarEvidence {
                    candle_slot_contract_sha256: "contract".into(),
                    provider_fixture_sha256: "fixture".into(),
                    proof_id: format!("boundary-{bucket}"),
                    dates: vec![],
                },
            }),
        }
    }

    fn n7s9_2g_mark_no_trade(root: &Path, owner: &Arc<crate::series_ledger_store::StoreHandle>) {
        use crate::series_ledger_store::{format, paths};

        let view = owner.try_read_view().unwrap();
        let active = view.active().unwrap().clone();
        drop(view);
        let payload = root.join(paths::NAMESPACE).join(paths::payload_ref(
            &active.ledger_epoch,
            "candle-store/krx/D/005930.csv",
        ));
        let mut envelope: format::CoordinateEnvelopeV2 =
            serde_json::from_slice(&std::fs::read(&payload).unwrap()).unwrap();
        let entry = envelope.logical.dates.first_mut().unwrap();
        entry.state = crate::data_integrity_ledger::SeriesDateState::NoTrade;
        entry.observed_rows = 0;
        entry.observed_rows_hash.clear();
        entry.proof_kind = "no_trade_proved_by_daily".into();
        let digest = format::projection_digest(&envelope.logical).unwrap();
        envelope
            .projection_receipt
            .as_mut()
            .unwrap()
            .projection_digest = digest;
        n7s9_2g_write(payload, &format::encode(&envelope).unwrap());
    }

    fn live2_projection_fixture() -> (crate::test_temp::TestTempDir, Arc<crate::series_ledger_store::StoreHandle>) {
        let root = crate::test_temp::TestTempDir::new("live2-projection");
        let owner = crate::series_ledger_store::test_owner(&root);
        let manifest = json!([
            {"venue":"krx","code":"005930","period":"D","key":"krx:005930:D"},
            {"venue":"krx","code":"000020","period":"D","key":"krx:000020:D"}
        ]).to_string();
        let hash = sha(manifest.as_bytes());
        let dir = root.join("candle-store/update-campaigns");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(format!("{hash}.json")), manifest).unwrap();
        std::fs::write(root.join("candle-store/_update.json"), json!({
            "campaign_id":"live2", "target_date":"2026-10-23", "frozen_work_ref":hash,
            "denominator":{"coordinates_count":2,"coordinates_hash":hash}, "coordinates":{}
        }).to_string()).unwrap();
        (root, owner)
    }

    #[test]
    fn live2_calendar_file_does_not_limit_coordinate_snapshot() {
        let (root, owner) = live2_projection_fixture();
        let path = root.join("shared/market-calendar/market-ledger.json");
        let mut bytes = std::fs::read(&path).unwrap();
        bytes.resize(14_398_535, b' '); // Real ledger size; still valid JSON.
        std::fs::write(&path, bytes).unwrap();
        let query = Query::parse(Some("owner=kr_incremental&symbol=005930")).unwrap();
        let block = build_block(root.to_str().unwrap(), owner.clone(), &query, "test", 1).unwrap();
        assert_eq!(block.rows.len(), 1);
        let row: Value = serde_json::from_str(&block.rows[0].json.render(&block.table)).unwrap();
        assert_eq!(row["identity"]["symbol"], "005930");
        assert_eq!(row["evidence"]["coverage_complete"], false);

        File::create(&path).unwrap().set_len(crate::calendar_contract::MAX_MARKET_BYTES + 1).unwrap();
        let oversized = build_block(root.to_str().unwrap(), owner, &query, "test", 2).unwrap();
        assert_eq!(oversized.rows[0].json.render(&oversized.table), block.rows[0].json.render(&block.table));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn live2_waiting_scope_builds_after_another_scope_releases() {
        let (root, owner) = live2_projection_fixture();
        let cache = Arc::new(ExpectedCoordinateCache::default());
        let held = cache.build.clone().lock_owned().await;
        let q1 = Query::parse(Some("owner=kr_incremental&symbol=005930")).unwrap();
        let q2 = Query::parse(Some("owner=kr_incremental&symbol=000020")).unwrap();
        let (first, second, _) = tokio::join!(biased;
            cache.ensure(root.to_string_lossy().into_owned(), owner.clone(), q1.clone()),
            cache.ensure(root.to_string_lossy().into_owned(), owner, q2.clone()),
            async { drop(held); }
        );
        assert_eq!(first.unwrap().scope, q1.scope());
        assert_eq!(second.unwrap().scope, q2.scope());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn n7s9_lrh_identity_hashes_are_typed_and_stable() {
        let member = Member {
            owner: "kr_incremental".into(),
            campaign: "campaign-a".into(),
            manifest: "a".repeat(64),
            target: "2026-09-18".into(),
            asset: "equity_kr".into(),
            market: "kr".into(),
            venue: "krx".into(),
            symbol: "005930".into(),
            timeframe: "D".into(),
            bucket_id: "2026-09-18".into(),
            security_key: None,
            bucket_kind: "calendar_period".into(),
            listing_exchange: None,
            timezone: "Asia/Seoul".into(),
            store_ref: "candle-store/krx/D/005930.csv".into(),
            native_key: "native".into(),
            reported: None,
            _boundary: None,
        };
        assert!(member.coordinate_id().starts_with("coord1:"));
        assert_eq!(member.coordinate_id().len(), 71);
        assert!(member.row_id().starts_with("row1:"));
        assert_ne!(member.coordinate_id(), member.row_id());
    }

    #[test]
    fn n7s9_lrh_query_is_strict_and_owner_scoped() {
        assert!(Query::parse(Some("owner=kr_incremental&limit=200&venue=nxt")).is_ok());
        assert!(Query::parse(Some(
            "owner=kr_incremental&error_class=credential_unavailable"
        ))
        .is_ok());
        assert!(Query::parse(Some("owner=kr_incremental&venue=regular")).is_err());
        assert!(Query::parse(Some("owner=us_incremental&venue=krx")).is_err());
        assert!(Query::parse(Some("owner=us_incremental&owner=us_incremental")).is_err());
        assert!(Query::parse(Some("owner=us_incremental&unknown=1")).is_err());
    }

    #[test]
    fn b33b_s2d_expected_coordinates_security_key_filter() {
        let old = "cik-0001500435__sym-GPRO__g-001";
        let new = "cik-0001500435__sym-GPRO__g-002";
        let query =
            Query::parse(Some(&format!("owner=us_incremental&security_key={old}"))).unwrap();
        assert_eq!(
            query.filters.get("security_key").map(String::as_str),
            Some(old)
        );
        assert!(Query::parse(Some("owner=us_incremental&security_key=not-a-key")).is_err());
        assert!(Query::parse(Some(&format!(
            "owner=us_incremental&security_key={}",
            "a".repeat(97)
        )))
        .is_err());

        let member = |key: &str| Member {
            owner: "us_incremental".into(),
            campaign: "campaign-a".into(),
            manifest: "a".repeat(64),
            target: "2026-09-04".into(),
            asset: "equity_us".into(),
            market: "us".into(),
            venue: "regular".into(),
            symbol: "GPRO".into(),
            timeframe: "D".into(),
            bucket_id: "D:2026-09-04".into(),
            security_key: Some(key.into()),
            bucket_kind: "calendar_period".into(),
            listing_exchange: None,
            timezone: "America/New_York".into(),
            store_ref: format!("candle-store/us/by-id/D/{key}.csv"),
            native_key: "native".into(),
            reported: None,
            _boundary: None,
        };
        let filter = |key: &str| BTreeMap::from([("security_key".to_string(), key.to_string())]);
        assert!(member(old).identity_filter(&filter(old)));
        assert!(!member(old).identity_filter(&filter(new)));
        assert!(member(new).identity_filter(&filter(new)));
        assert_ne!(member(old).coordinate_id(), member(new).coordinate_id());
    }

    #[test]
    fn mk1_credential_unavailable_is_manual_retry_eligible() {
        let member = n7s9_2g_member("2026-09-18");
        let descriptor = RetryDescriptor {
            owner: member.owner.clone(),
            campaign: member.campaign.clone(),
            coordinate_id: member.coordinate_id(),
            revision: "revision".into(),
            native_key: member.native_key.clone(),
            target_date: member.target.clone(),
            venue: member.venue.clone(),
            symbol: member.symbol.clone(),
            timeframe: member.timeframe.clone(),
            bucket_id: member.bucket_id.clone(),
            listing_exchange: None,
            attempts_ls: 1,
            attempts_kis: 0,
            not_before: None,
            execution_state: "settled".into(),
            coverage_state: "missing_retryable".into(),
            error_class: "credential_unavailable".into(),
            request_binding: json!({"state":"none","request_ids":[],"reason":"native_campaign_has_no_ectl_request"}),
        };
        let retry = retry_fields(&member, Some(&descriptor));
        assert_eq!(retry["eligible"], true);
        assert!(retry["reason"].is_null());
    }

    #[test]
    fn n7s9_lrh_wide_scope_is_explicitly_unverified() {
        let (_, evidence) = reference_evidence();
        assert_eq!(evidence["validation"], "not_performed");
        assert_eq!(evidence["reason"], "verification_scope_too_large");
        assert_eq!(evidence["coverage_complete"], false);
    }

    include!("ingestion_coordinates_wf2_tests.rs");

    #[test]
    fn missing_storage_is_unavailable_independent_of_calendar_boundary() {
        let mut member = Member {
            owner: "kr_incremental".into(),
            campaign: "campaign".into(),
            manifest: "a".repeat(64),
            target: "2026-09-18".into(),
            asset: "equity_kr".into(),
            market: "kr".into(),
            venue: "krx".into(),
            symbol: "005930".into(),
            timeframe: "D".into(),
            bucket_id: "2026-09-18".into(),
            security_key: None,
            bucket_kind: "trading_date_scope".into(),
            listing_exchange: None,
            timezone: "Asia/Seoul".into(),
            store_ref: "candle-store/krx/D/005930.csv".into(),
            native_key: "native".into(),
            reported: None,
            _boundary: Some(crate::candle_due::Decision::BoundaryWaitCalendar {
                reason: "calendar unavailable".into(),
            }),
        };
        let mut bytes = 0;
        let (_, unavailable) = evidence("unused", &member, None, &mut bytes);
        assert_eq!(unavailable["coverage_state"], "unavailable");
        assert_eq!(unavailable["reason"], "storage_unavailable");
        member._boundary = None;
        let (_, outside) = evidence("unused", &member, None, &mut bytes);
        assert_eq!(outside["coverage_state"], "unavailable");
        assert_ne!(outside["coverage_state"], "incomplete");
    }

    #[test]
    fn degate_ledger_window_is_diagnostic_and_actual_missing_bucket_stays_incomplete() {
        let root_dir = crate::test_temp::TestTempDir::new("n7s9-2g-outside-view");
        let root = root_dir.to_path_buf();
        let _ = std::fs::remove_dir_all(&root);
        let (owner, _calendar) = n7s9_2g_seed_rows(&root, &[("2026-09-18", 2)]);
        let view = owner.try_read_view().expect("actual pinned read view");
        assert_eq!(view.selection(), StoreSelection::New);
        assert_eq!(view.root().unwrap().window_end, "2026-09-30");
        let member = n7s9_2g_member("2026-10-01");
        let mut bytes = 0;
        let (ledger, evidence) = evidence(
            root.to_str().unwrap(),
            &member,
            Some(&view),
            &mut bytes,
        );
        assert_eq!(ledger["storage"], "physical_v2");
        assert_eq!(ledger["reason"], "bucket_not_in_ledger_window");
        assert_eq!(evidence["coverage_state"], "incomplete");
        assert_eq!(evidence["reason"], "canonical_bucket_missing");
        assert_eq!(evidence["coverage_complete"], false);
        drop(view);
        drop(owner);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn coverage_uses_received_rows_without_calendar_and_keeps_no_trade_diagnostic() {
        let root_dir = crate::test_temp::TestTempDir::new("n7s9-2g-calendar-no-trade");
        let root = root_dir.to_path_buf();
        let _ = std::fs::remove_dir_all(&root);
        let (owner, _calendar) = n7s9_2g_seed_rows(&root, &[("2026-09-18", 2)]);
        std::fs::remove_file(root.join("shared/market-calendar/market-ledger.json")).unwrap();
        for directory in ["candle-ingestion/row-proofs", "candle-ingestion/provider-raw"] {
            let path = root.join(directory);
            if path.exists() { std::fs::remove_dir_all(path).unwrap(); }
        }
        let member = n7s9_2g_member("2026-09-18");
        let view = owner.try_read_view().unwrap();
        let mut bytes = 0;
        let (_, mismatch) = evidence(
            root.to_str().unwrap(),
            &member,
            Some(&view),
            &mut bytes,
        );
        assert_eq!(mismatch["coverage_state"], "complete_ls");
        assert_eq!(mismatch["coverage_complete"], true);
        assert_eq!(mismatch["source_mix"]["total"], 1);
        assert_eq!(mismatch["reason"], Value::Null);
        drop(view);

        n7s9_2g_mark_no_trade(&root, &owner);
        let view = owner.try_read_view().unwrap();
        let mut bytes = 0;
        let (_, exact) = evidence(
            root.to_str().unwrap(),
            &member,
            Some(&view),
            &mut bytes,
        );
        assert_eq!(exact["coverage_state"], "complete_ls");
        assert_eq!(exact["coverage_complete"], true);
        assert_eq!(exact["source_mix"]["total"], 1);
        assert_eq!(exact["reason"], Value::Null);
        drop(view);
        drop(owner);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn no_trade_empty_coordinate_is_complete_without_retry_or_synthetic_rows() {
        let root_dir = crate::test_temp::TestTempDir::new("w4-no-trade");
        let root = root_dir.to_path_buf();
        let owner = n7s9_2g_activate_physical_store(&root, &["2026-09-18"]);
        let canonical = root.join("candle-store/krx/D/005930.csv");
        // A valid empty coordinate has an empty committed image, rather than
        // truncating a previous price image behind its still-valid WAL.
        crate::candle_wal::commit_new(&owner.try_new_write().unwrap(), root.to_str().unwrap(),
            &canonical, Vec::<crate::candle_csv::Row>::new()).unwrap();
        n7s9_2g_mark_no_trade(&root,&owner);
        let mut member = n7s9_2g_member("2026-09-18");
        member.reported = Some(json!({"execution_state":"settled","coverage_state":"no_trade_proved",
            "source":"none","ls_attempts":1,"kis_attempts":0,"last_error_class":"","next_retry_at":null}));
        for _ in 0..2 {
            let view = owner.try_read_view().unwrap();
            let (ledger,result) = evidence(root.to_str().unwrap(),&member,Some(&view),&mut 0);
            assert_eq!(ledger["state"],"no_trade");
            assert_eq!(result["coverage_state"],"no_trade_proved");
            assert_eq!(result["coverage_complete"],true);
            assert_eq!(result["reason"],Value::Null);
            let (reported,descriptor) = reported_fields(&member);
            assert_eq!(reported["attempts"],json!({"ls":1,"kis":0}));
            assert_eq!(retry_fields(&member,descriptor.as_ref())["eligible"],false);
            assert_eq!(retry_fields(&member,descriptor.as_ref())["reason"],"already_complete");
        }
        assert_eq!(std::fs::read(&canonical).unwrap(), b"");
        // NoTrade cannot hide an actual WAL/CSV mismatch.
        std::fs::write(&canonical, "1789689600,100,110,90,105,1000\n").unwrap();
        let view = owner.try_read_view().unwrap();
        let (_, damaged) = evidence(root.to_str().unwrap(), &member, Some(&view), &mut 0);
        assert_eq!(damaged["coverage_complete"], false);
        assert_eq!(damaged["reason"], "recovery_pending");
        drop(view);
        drop(owner);
        std::fs::remove_dir_all(root).unwrap();
    }

    fn n7s9_2f_tree_bytes(root: &Path) -> BTreeMap<std::path::PathBuf, Vec<u8>> {
        fn walk(root: &Path, at: &Path, out: &mut BTreeMap<std::path::PathBuf, Vec<u8>>) {
            let Ok(entries) = std::fs::read_dir(at) else {
                return;
            };
            let mut entries = entries
                .filter_map(std::result::Result::ok)
                .collect::<Vec<_>>();
            entries.sort_by_key(std::fs::DirEntry::path);
            for entry in entries {
                let path = entry.path();
                if path.is_dir() {
                    walk(root, &path, out);
                } else if path.is_file() {
                    out.insert(
                        path.strip_prefix(root).unwrap().to_path_buf(),
                        std::fs::read(path).unwrap(),
                    );
                }
            }
        }
        let mut out = BTreeMap::new();
        walk(root, root, &mut out);
        out
    }

    #[tokio::test]
    async fn n7s9_2f_l_get_preserves_files_workers_and_broker_calls() {
        let root_dir = crate::test_temp::TestTempDir::new("n7s9-2f-read-only-get");
        let root = root_dir.to_path_buf();
        let _ = std::fs::remove_dir_all(&root);
        let worker_starts = crate::backfill_util::test_watch_worker_starts(root.to_str().unwrap());
        let owner = crate::series_ledger_store::test_owner(&root);
        let broker_calls = Arc::new(AtomicU64::new(0));
        let counted = broker_calls.clone();
        let app = axum::Router::new().fallback(move || {
            let counted = counted.clone();
            async move {
                counted.fetch_add(1, Ordering::SeqCst);
                StatusCode::INTERNAL_SERVER_ERROR
            }
        });
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let candle_ingestion = Arc::new(
            crate::candle_ingestion::CandleIngestionService::open(root.to_str().unwrap()).unwrap(),
        );
        let engine = Arc::new(EngineState {
            candles: crate::candle::CandleStore::new(),
            historical_candles: crate::historical_reader::HistoricalCandleCache::new(),

            http: reqwest::Client::new(),

            ls_auth: Some(crate::ls_rest::LsAuth::test_fixture_at(&format!(
                "http://{address}"
            ))),
            candle_ingestion,
            data_root: root.to_string_lossy().into_owned(),
            gateway_internal_url: "http://127.0.0.1:1".into(),

            backtest_jobs: crate::backtester::JobStore::new(),

        });
        let query = Query::parse(Some("owner=kr_incremental&limit=1")).unwrap();
        let mut table = crate::ingestion_observability::RowInterner::default();
        let row_json = table.row(
            &json!({"evidence":{"coverage_state":"unavailable","coverage_complete":false}}),
        );
        table.finish();
        let block = Arc::new(Block {
            id: "expected1:read-only".into(),
            scope: query.scope(),
            owner: "kr_incremental".into(),
            campaign: "campaign".into(),
            manifest: "a".repeat(64),
            target: "2026-09-18".into(),
            started_at: "2026-09-18T00:00:00Z".into(),
            observed_at: "2026-09-18T00:00:00Z".into(),
            created: Instant::now(),
            acquired: Mutex::new(None),
            rows: vec![MaterializedRow {
                key: "row".into(),
                class: 2,
                json: row_json,
                retry: None,
            }]
            .into_boxed_slice(),
            table,
            blocked: None,
            _charge: crate::ingestion_observability::reserve_shared_snapshot(512).unwrap(),
        });
        engine
            .candle_ingestion
            .expected_coordinates
            .state
            .lock()
            .unwrap()
            .current
            .insert(query.scope(), block);
        let startup = Arc::new(Startup {
            owner: Some(owner),
            error: None,
        });
        let before_files = n7s9_2f_tree_bytes(&root);
        // 전역 실행 플래그와 무관하게 이 fixture의 워커 시작 시도를 관측한다.
        assert!(worker_starts.snapshot().is_empty());
        let before_requests = engine.candle_ingestion.snapshot();
        assert!(before_requests.is_empty());
        assert!(!engine
            .candle_ingestion
            .coordinate_retries
            .test_worker_active());
        for _ in 0..2 {
            let Json(body) = handler(
                State(engine.clone()),
                Extension(startup.clone()),
                RawQuery(Some(
                    "owner=kr_incremental&limit=1&snapshot_id=expected1%3Aread-only".into(),
                )),
            )
            .await
            .expect("actual GET handler");
            assert_eq!(body["returned_count"], 1);
        }
        assert!(
            worker_starts.snapshot().is_empty(),
            "{:?}",
            worker_starts.snapshot()
        );
        assert_eq!(n7s9_2f_tree_bytes(&root), before_files);
        assert_eq!(engine.candle_ingestion.snapshot(), before_requests);
        assert!(!engine
            .candle_ingestion
            .coordinate_retries
            .test_worker_active());
        assert_eq!(broker_calls.load(Ordering::SeqCst), 0);
        server.abort();
        drop(engine);
        drop(startup);
        let _ = std::fs::remove_dir_all(root);
    }

    fn bt28_scope_blocked_checkpoint() -> Value {
        let mut v = serde_json::to_value(crate::candle_store::UpdateProgress::default()).unwrap();
        v["campaign_id"] = json!("kr-equity-2026-12-11-1796987400001");
        v["target_date"] = json!("2026-12-11");
        v["updated_at"] = json!("2026-12-11T11:10:00.001481158+00:00");
        v["unresolved_count"] = json!(1);
        v["stopped_because"] = json!("scope_blocked");
        v["scope_blocks"] = json!({"universe:listing_validity":{"scope":"universe:listing_validity",
            "reason":"listing_validity_unavailable:GenerationBusy: parser occupied /secret/path appsecret=X"}});
        v["denominator"] = Value::Null;
        v["frozen_work_ref"] = json!("");
        v["coordinates"] = json!({});
        v
    }

    fn bt28_write(root: &Path, value: &Value) {
        n7s9_2g_write(
            root.join("candle-store/_update.json"),
            value.to_string().as_bytes(),
        );
    }

    #[test]
    fn bt28_scope_blocked_kr_is_200_blocked_page_without_writes() {
        let dir = crate::test_temp::TestTempDir::new("bt28-scope-blocked-200");
        let root = dir.to_path_buf();
        bt28_write(&root, &bt28_scope_blocked_checkpoint());
        let store = crate::series_ledger_store::test_owner(&root);
        let before = n7s9_2f_tree_bytes(&root);
        let query = Query::parse(Some("owner=kr_incremental")).unwrap();
        let root_str = root.to_str().unwrap();
        let block = build_block(root_str, store, &query, "bt28", 0).unwrap();
        let cache = ExpectedCoordinateCache::default();
        let page = cache.page(&query, block.clone(), root_str).unwrap();
        assert_eq!(page["authority"], "campaign_scope_blocked");
        assert!(page["manifest_sha256"].is_null());
        assert_eq!(page["coverage_state"], "blocked");
        assert_eq!(page["reason"], "campaign_scope_blocked");
        assert_eq!(page["stopped_reason"], "scope_blocked");
        assert_eq!(page["blocker_count"], 1);
        assert_eq!(
            page["scope_blocks"],
            json!([{"scope":"universe:listing_validity","reason":"listing_validity_unavailable"}])
        );
        assert_eq!(page["total"], 0);
        assert_eq!(page["returned_count"], 0);
        assert!(page["next_cursor"].is_null());
        assert_eq!(page["rows"], json!([]));
        assert_eq!(
            page["counts"],
            json!({"certified":0,"incomplete":0,"unavailable":0,"conflict":0})
        );
        assert!(!page.to_string().contains("secret"));
        assert!(page["snapshot_id"].as_str().unwrap().starts_with("expected1:"));
        assert_eq!(n7s9_2f_tree_bytes(&root), before, "GET must not write");
        // No members: retries are refused, never invented.
        let campaign = "kr-equity-2026-12-11-1796987400001";
        assert_eq!(
            resolve_current_retry(root_str, "kr_incremental", campaign, "coord1:x", "rev1:x")
                .unwrap_err()
                .1,
            "coordinate_not_found"
        );
        assert_eq!(
            resolve_recovered_native_retry(root_str, "kr_incremental", campaign, "k")
                .unwrap_err()
                .1,
            "coordinate_not_found"
        );
        assert_eq!(
            resolve_current_retry(root_str, "kr_incremental", "other", "c", "r")
                .unwrap_err()
                .1,
            "coordinate_changed"
        );
    }

    #[test]
    fn bt28_corrupt_scope_blocked_checkpoints_stay_503() {
        let dir = crate::test_temp::TestTempDir::new("bt28-scope-blocked-corrupt");
        let root = dir.to_path_buf();
        let cases: Vec<(&str, Value, &str)> = vec![
            ("campaign_id", json!(""), "malformed_checkpoint"),
            ("updated_at", json!(""), "malformed_checkpoint"),
            ("updated_at", json!("not-a-time"), "malformed_checkpoint"),
            ("execution_settled", json!(true), "inconsistent_checkpoint"),
            ("coverage_complete", json!(true), "inconsistent_checkpoint"),
            ("total", json!(1), "inconsistent_checkpoint"),
            ("done", json!(1), "inconsistent_checkpoint"),
            ("settled_count", json!(1), "inconsistent_checkpoint"),
            ("unresolved_count", json!(2), "inconsistent_checkpoint"),
            ("coordinates", json!({"k":{}}), "inconsistent_checkpoint"),
            ("scope_blocks", json!({}), "malformed_checkpoint"),
            ("stopped_because", json!("collectors_paused"), "inconsistent_checkpoint"),
            ("denominator", json!({"coordinates_count":1}), "malformed_checkpoint"),
            ("frozen_work_ref", json!("a".repeat(64)), "malformed_checkpoint"),
        ];
        for (key, value, code) in cases {
            let mut v = bt28_scope_blocked_checkpoint();
            v[key] = value;
            bt28_write(&root, &v);
            let error = load_members(root.to_str().unwrap(), "kr_incremental")
                .err()
                .unwrap_or_else(|| panic!("{key} accepted"));
            assert_eq!(error.1, code, "{key}");
            assert_eq!(error.response().0, StatusCode::SERVICE_UNAVAILABLE);
        }
    }

    #[test]
    fn bt28_scope_blocked_with_symbol_filter_and_us_calendar_wait_return_200() {
        let dir = crate::test_temp::TestTempDir::new("bt28-scope-blocked-filter-us");
        let root = dir.to_path_buf();
        let root_str = root.to_str().unwrap();
        let store = crate::series_ledger_store::test_owner(&root);
        let cache = ExpectedCoordinateCache::default();

        // Default UI filter (?owner=kr_incremental&symbol=005930&limit=20) still returns 200 blocked.
        bt28_write(&root, &bt28_scope_blocked_checkpoint());
        let kr_query = Query::parse(Some("owner=kr_incremental&symbol=005930&limit=20")).unwrap();
        let kr_block = build_block(root_str, store.clone(), &kr_query, "bt28-filter", 0).unwrap();
        let kr_page = cache.page(&kr_query, kr_block, root_str).unwrap();
        assert_eq!(kr_page["authority"], "campaign_scope_blocked");
        assert!(kr_page["manifest_sha256"].is_null());
        assert_eq!(kr_page["blocker_count"], 1);
        assert_eq!(kr_page["rows"], json!([]));

        // US boundary_wait_calendar without manifest returns 200 blocked; empty decisions stays 503.
        let mut us = json!({
            "campaign_id": "us-equity-2026-12-11-1",
            "target_date": "2026-12-11",
            "updated_at": "2026-12-11T11:10:00Z",
            "execution_settled": false,
            "coverage_complete": false,
            "legs_total": 0,
            "done": 0,
            "next_leg": 0,
            "unresolved_count": 0,
            "denominator": Value::Null,
            "frozen_work_ref": "",
            "isolated": {},
            "inflight": Value::Null,
            "boundary_plan": {
                "decisions": {
                    "D": {"BoundaryWaitCalendar": {"reason": "calendar unavailable"}}
                }
            }
        });
        n7s9_2g_write(root.join("candle-store/_us_update.json"), us.to_string().as_bytes());
        let us_query = Query::parse(Some("owner=us_incremental&symbol=AAPL&limit=20")).unwrap();
        let us_block = build_block(root_str, store, &us_query, "bt28-us", 1).unwrap();
        let us_page = cache.page(&us_query, us_block, root_str).unwrap();
        assert_eq!(us_page["authority"], "campaign_scope_blocked");
        assert!(us_page["manifest_sha256"].is_null());
        assert_eq!(us_page["stopped_reason"], "boundary_wait_calendar");
        assert_eq!(us_page["blocker_count"], 1);
        assert_eq!(
            us_page["scope_blocks"],
            json!([{"scope":"boundary:D","reason":"boundary_wait_calendar"}])
        );

        us["boundary_plan"] = json!({"decisions": {}});
        n7s9_2g_write(root.join("candle-store/_us_update.json"), us.to_string().as_bytes());
        let err = load_members(root_str, "us_incremental").err().unwrap();
        assert_eq!(err.1, "inconsistent_checkpoint");
        assert_eq!(err.response().0, StatusCode::SERVICE_UNAVAILABLE);
    }

    #[test]
    fn bt28_2b_us_daily_leg_follows_settled_session_between_2000_and_0930_et() {
        let date = NaiveDate::from_ymd_opt(2026, 12, 9).unwrap();
        let due = |last: NaiveDate| {
            let mut plan = crate::candle_due::BoundaryPlan::default();
            plan.decisions.insert("D".into(), crate::candle_due::Decision::Due {
                period: crate::candle_expectations::PeriodKey {
                    timeframe: crate::candle_expectations::Timeframe::D,
                    venue: "us".into(),
                    physical_ts: 0,
                    label: "x".into(),
                    first_trading_date: last,
                    last_trading_date: last,
                    state: crate::candle_expectations::PeriodState::Closed,
                    forming_reason: None,
                    settlement_at: 0,
                },
                proof: crate::candle_expectations::CalendarEvidence {
                    candle_slot_contract_sha256: "c".into(),
                    provider_fixture_sha256: "f".into(),
                    proof_id: "p".into(),
                    dates: vec![],
                },
            });
            plan
        };
        let plan = due(date);
        let ok = |period, day, boundary, frozen_ts| {
            us_leg_target_ok("us_incremental", period, day, "2026-12-10", boundary, frozen_ts)
        };
        assert!(ok("D", "2026-12-09", Some(&plan), None), "settled D leg");
        assert!(ok("1m", "2026-12-10", Some(&plan), None), "minute leg follows campaign target");
        assert!(!ok("D", "2026-12-08", Some(&plan), None), "D leg off the settled session");
        assert!(!ok("1m", "2026-12-09", Some(&plan), None), "minute leg stays strict");
        assert!(ok("D", "2026-12-09", None, None), "legacy checkpoint past date");
        assert!(!ok("D", "2026-12-11", None, None), "legacy checkpoint future date");
        assert!(us_leg_target_ok("us_period_incremental", "D", "2026-12-01", "2026-12-10", None, None));

        // Live-observed case: `boundary_plan.decisions["D"]` already names 2026-12-10 as Due,
        // while the campaign froze at 2026-12-11 06:01 ET (< 09:30 ET), so `build_update_legs`
        // froze D legs at 2026-12-09 via `daily_storage_settled_date(frozen_at)`.
        let due_1210 = due(NaiveDate::from_ymd_opt(2026, 12, 10).unwrap());
        let before_0930_et = chrono::DateTime::parse_from_rfc3339("2026-12-11T11:01:56Z").unwrap().timestamp();
        let after_0930_et = chrono::DateTime::parse_from_rfc3339("2026-12-11T15:00:00Z").unwrap().timestamp();
        assert!(ok("D", "2026-12-09", Some(&due_1210), Some(before_0930_et)), "pre-09:30 ET settled D leg");
        assert!(!ok("D", "2026-12-08", Some(&due_1210), Some(before_0930_et)), "wrong earlier D leg still rejected");
        assert!(!ok("D", "2026-12-11", Some(&due_1210), Some(before_0930_et)), "future D leg still rejected");
        assert!(!ok("1m", "2026-12-09", Some(&due_1210), Some(before_0930_et)), "minute leg stays strict pre-09:30 ET");
        assert!(!ok("D", "2026-12-09", Some(&due_1210), Some(after_0930_et)), "post-09:30 ET stale D leg rejected");
        assert!(ok("D", "2026-12-10", Some(&due_1210), Some(after_0930_et)), "post-09:30 ET settled D leg accepted");
    }

    #[test]
    fn bt28_2b_mixed_us_daily_and_minute_targets_project_end_to_end() {
        let dir = crate::test_temp::TestTempDir::new("bt28-2b-mixed-us-targets");
        let root = dir.to_path_buf();
        let root_str = root.to_str().unwrap();
        let store = crate::series_ledger_store::test_owner(&root);
        let settled = NaiveDate::from_ymd_opt(2026, 12, 9).unwrap();
        let mut plan = crate::candle_due::BoundaryPlan::default();
        plan.decisions.insert("D".into(), crate::candle_due::Decision::Due {
            period: crate::candle_expectations::PeriodKey {
                timeframe: crate::candle_expectations::Timeframe::D,
                venue: "us".into(),
                physical_ts: 0,
                label: "2026-12-09".into(),
                first_trading_date: settled,
                last_trading_date: settled,
                state: crate::candle_expectations::PeriodState::Closed,
                forming_reason: None,
                settlement_at: 0,
            },
            proof: crate::candle_expectations::CalendarEvidence {
                candle_slot_contract_sha256: "c".into(),
                provider_fixture_sha256: "f".into(),
                proof_id: "p".into(),
                dates: vec![],
            },
        });
        let leg = |period: &str, date: &str| {
            json!({"symbol":{"symbol":"AAPL","exchange":"NAS","exchcd":"82","active":true,"source":[]},
                "period":period,"tier":"Hot","daily_back_days":1,"target_date":date,
                "bucket_id":bucket(date, period).unwrap()})
        };
        let write = |d_date: &str| {
            let legs = vec![leg("D", d_date), leg("1m", "2026-12-10")];
            let hash = sha(&serde_json::to_vec(&legs).unwrap());
            let manifest = serde_json::to_vec(&(json!({}), legs)).unwrap();
            let reference = sha(&manifest);
            let dir = root.join("candle-store/update-campaigns");
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join(format!("{reference}.json")), manifest).unwrap();
            let mut checkpoint =
                serde_json::to_value(crate::us_candle_store::UsUpdateState::default()).unwrap();
            checkpoint["campaign_id"] = json!("us-equity-2026-12-10-1");
            checkpoint["target_date"] = json!("2026-12-10");
            checkpoint["updated_at"] = json!("2026-12-10T22:00:00Z");
            checkpoint["frozen_work_ref"] = json!(reference);
            checkpoint["denominator"] = json!({"frozen_at":"2026-12-10T21:00:00Z",
                "universe_hash":"a".repeat(64),"roster_hashes":{},"listing_validity_hash":"b".repeat(64),
                "coordinates_hash":hash,"coordinates_count":2});
            checkpoint["legs_total"] = json!(2);
            checkpoint["unresolved_count"] = json!(2);
            checkpoint["boundary_plan"] = serde_json::to_value(&plan).unwrap();
            n7s9_2g_write(
                root.join("candle-store/_us_update.json"),
                checkpoint.to_string().as_bytes(),
            );
        };
        write("2026-12-09");
        let loaded = load_members(root_str, "us_incremental").unwrap();
        let targets: BTreeMap<_, _> =
            loaded.members.iter().map(|m| (m.timeframe.clone(), m.target.clone())).collect();
        assert_eq!(targets["D"], "2026-12-09");
        assert_eq!(targets["1m"], "2026-12-10");
        let query = Query::parse(Some("owner=us_incremental&limit=20")).unwrap();
        let block = build_block(root_str, store, &query, "bt28-2b", 0).unwrap();
        let page = ExpectedCoordinateCache::default().page(&query, block, root_str).unwrap();
        assert_eq!(page["total"], 2);

        // Also verify the live campaign shape where `boundary_plan.decisions["D"]`
        // already lists 2026-12-10 as Due while `frozen_at` is 2026-12-11 06:01 ET (< 09:30 ET).
        let due_1210 = NaiveDate::from_ymd_opt(2026, 12, 10).unwrap();
        let mut plan_1210 = plan.clone();
        if let Some(crate::candle_due::Decision::Due { period, .. }) = plan_1210.decisions.get_mut("D") {
            period.label = "2026-12-10".into();
            period.first_trading_date = due_1210;
            period.last_trading_date = due_1210;
        }
        let legs = vec![leg("D", "2026-12-09"), leg("1m", "2026-12-10")];
        let hash = sha(&serde_json::to_vec(&legs).unwrap());
        let manifest = serde_json::to_vec(&(json!({}), legs)).unwrap();
        let reference = sha(&manifest);
        std::fs::write(root.join("candle-store/update-campaigns").join(format!("{reference}.json")), manifest).unwrap();
        let mut cp_live = serde_json::to_value(crate::us_candle_store::UsUpdateState::default()).unwrap();
        cp_live["campaign_id"] = json!("us-equity-2026-12-10-live");
        cp_live["target_date"] = json!("2026-12-10");
        cp_live["started_at"] = json!("2026-12-11T11:01:56.064505720+00:00");
        cp_live["updated_at"] = json!("2026-12-11T17:10:06.170671411+00:00");
        cp_live["frozen_work_ref"] = json!(reference);
        cp_live["denominator"] = json!({"frozen_at":"2026-12-11T11:01:56.064505720+00:00",
            "universe_hash":"a".repeat(64),"roster_hashes":{},"listing_validity_hash":"b".repeat(64),
            "coordinates_hash":hash,"coordinates_count":2});
        cp_live["legs_total"] = json!(2);
        cp_live["unresolved_count"] = json!(2);
        cp_live["boundary_plan"] = serde_json::to_value(&plan_1210).unwrap();
        n7s9_2g_write(root.join("candle-store/_us_update.json"), cp_live.to_string().as_bytes());
        let loaded_live = load_members(root_str, "us_incremental").unwrap();
        assert_eq!(loaded_live.members.len(), 2);

        // Verify by-id `security_key` reported matching: `isolated` and `inflight`
        // entries with `leg.security_key` match 4-segment `native_key` (including two
        // distinct security lives of the same ticker without collision).
        let sk_a = "cik-0001551950__s-S000097584__c-C000267034";
        let sk_b = "fb__exch-AMS__sym-AAAC__g-001";
        let leg_sk = |period: &str, date: &str, sk: &str| {
            json!({"symbol":{"symbol":"AAAC","exchange":"NAS","exchcd":"82","active":true,"source":[]},
                "period":period,"security_key":sk,"tier":"Hot","daily_back_days":1,"target_date":date,
                "bucket_id":bucket(date, period).unwrap()})
        };
        let by_id_legs = vec![
            leg_sk("D", "2026-12-09", sk_a),
            leg_sk("D", "2026-12-09", sk_b),
            leg_sk("1m", "2026-12-10", sk_a),
        ];
        let by_id_hash = sha(&serde_json::to_vec(&by_id_legs).unwrap());
        let by_id_manifest = serde_json::to_vec(&(json!({}), by_id_legs.clone())).unwrap();
        let by_id_ref = sha(&by_id_manifest);
        std::fs::write(root.join("candle-store/update-campaigns").join(format!("{by_id_ref}.json")), by_id_manifest).unwrap();
        let state_row = |period: &str, date: &str, cov: &str, err: &str| {
            json!({
                "symbol": "AAAC", "timeframe": period, "bucket_id": date,
                "origin_campaign_id": "us-equity-2026-12-10-live",
                "execution_state": "retry_wait", "coverage_state": cov,
                "source": "ls", "ls_attempts": 1, "kis_attempts": 0,
                "next_retry_at": null, "last_error_class": err,
                "provider_bad_rows": []
            })
        };
        let mut cp_by_id = cp_live.clone();
        cp_by_id["frozen_work_ref"] = json!(by_id_ref);
        cp_by_id["denominator"]["coordinates_hash"] = json!(by_id_hash);
        cp_by_id["denominator"]["coordinates_count"] = json!(3);
        cp_by_id["legs_total"] = json!(3);
        cp_by_id["unresolved_count"] = json!(2);
        cp_by_id["isolated"] = json!({
            format!("us:regular:AAAC:{sk_a}:D:2026-12-09"): {
                "leg": by_id_legs[0],
                "state": state_row("D", "2026-12-09", "missing_retryable", "provider_transient"),
            },
            format!("us:regular:AAAC:{sk_b}:D:2026-12-09"): {
                "leg": by_id_legs[1],
                "state": state_row("D", "2026-12-09", "complete_ls", ""),
            },
        });
        cp_by_id["inflight"] = json!({
            "leg": by_id_legs[2],
            "state": state_row("1m", "2026-12-10", "missing_retryable", "provider_throttled"),
        });
        n7s9_2g_write(root.join("candle-store/_us_update.json"), cp_by_id.to_string().as_bytes());
        let loaded_by_id = load_members(root_str, "us_incremental").unwrap();
        assert_eq!(loaded_by_id.members.len(), 3);
        for member in &loaded_by_id.members {
            assert!(
                member.reported.is_some(),
                "by-id member {} must match its reported state",
                member.native_key
            );
        }
        let by_sk: BTreeMap<_, _> = loaded_by_id
            .members
            .iter()
            .filter(|m| m.timeframe == "D")
            .map(|m| (m.security_key.as_deref().unwrap(), m.reported.as_ref().unwrap()["coverage_state"].as_str().unwrap()))
            .collect();
        assert_eq!(by_sk[sk_a], "missing_retryable");
        assert_eq!(by_sk[sk_b], "complete_ls");

        // Exact 09:30 ET cutoff check (EST = UTC-5): 09:29:59 ET accepts prior settled
        // D leg (2026-12-09), while 09:30:05 ET rejects it when Due is 2026-12-10.
        let before_cutoff = chrono::DateTime::parse_from_rfc3339("2026-12-11T14:29:59Z")
            .unwrap()
            .timestamp();
        let after_cutoff = chrono::DateTime::parse_from_rfc3339("2026-12-11T14:30:05Z")
            .unwrap()
            .timestamp();
        assert!(us_leg_target_ok(
            "us_incremental",
            "D",
            "2026-12-09",
            "2026-12-10",
            Some(&plan_1210),
            Some(before_cutoff),
        ));
        assert!(!us_leg_target_ok(
            "us_incremental",
            "D",
            "2026-12-09",
            "2026-12-10",
            Some(&plan_1210),
            Some(after_cutoff),
        ));

        write("2026-12-08");
        let rejected = load_members(root_str, "us_incremental").err().unwrap();
        assert_eq!(rejected.1, "invalid_source");
    }

    #[test]
    fn bt28_2b_full_market_rows_are_compact_and_page_is_fast() {
        let (rows, table, intern_time) = test_full_market_rows(99_256);
        let charge = rows_charge(&rows, &table).unwrap();
        eprintln!("bt28-2b coordinates rows=99256 charge_bytes={charge} per_row={} row_intern_ms(debug)={}", charge / rows.len(), intern_time.as_millis());
        assert!(charge < 64 << 20, "full-market snapshot stays compact");
        let query = Query::parse(Some("owner=us_incremental&limit=20")).unwrap();
        let block = Arc::new(Block {
            id: "expected1:page".into(),
            scope: query.scope(),
            owner: "us_incremental".into(),
            campaign: "campaign".into(),
            manifest: "a".repeat(64),
            target: "2026-12-10".into(),
            started_at: "2026-12-10T00:00:00Z".into(),
            observed_at: "2026-12-10T00:00:00Z".into(),
            created: Instant::now(),
            acquired: Mutex::new(None),
            rows: rows.into_boxed_slice(),
            table,
            blocked: None,
            _charge: crate::ingestion_observability::reserve_shared_snapshot(charge).unwrap(),
        });
        let cache = ExpectedCoordinateCache::default();
        let started = Instant::now();
        let page = cache.page(&query, block, "/nonexistent-root").unwrap();
        eprintln!("bt28-2b coordinates page_ms(debug)={}", started.elapsed().as_millis());
        assert_eq!(page["total"], 99_256);
        assert_eq!(page["returned_count"], 20);
        assert_eq!(page["counts"]["unavailable"], 99_256);
    }

    #[test]
    fn n7s9_stage2_snapshot_boot_nonce_changes_per_cache_instance() {
        let first = ExpectedCoordinateCache::default();
        let second = ExpectedCoordinateCache::default();
        assert_ne!(first.boot_nonce, second.boot_nonce);
        let mut table = crate::ingestion_observability::RowInterner::default();
        let rows = [MaterializedRow {
            key: "same".into(),
            class: 2,
            json: table.row(&json!({"same":true})),
            retry: None,
        }];
        table.finish();
        let first_id = snapshot_id(&first.boot_nonce, 0, "kr_incremental", "c", "m", &rows, &table, None);
        assert_ne!(
            first_id,
            snapshot_id(&first.boot_nonce, 1, "kr_incremental", "c", "m", &rows, &table, None),
            "same rows regenerated in one process need a new immutable snapshot id"
        );
        assert_ne!(
            first_id,
            snapshot_id(&second.boot_nonce, 0, "kr_incremental", "c", "m", &rows, &table, None),
            "restart/boot identity must participate in the snapshot id"
        );
    }

    #[test]
    fn n7s9_lrh_expired_snapshot_releases_its_budget_charge() {
        let cache = ExpectedCoordinateCache::default();
        let block = Arc::new(Block {
            id: "expired".into(),
            scope: "scope".into(),
            owner: "kr_incremental".into(),
            campaign: "campaign".into(),
            manifest: "a".repeat(64),
            target: "2026-09-18".into(),
            started_at: "2026-09-18T00:00:00Z".into(),
            observed_at: "2026-09-18T00:00:00Z".into(),
            created: Instant::now() - RETENTION - Duration::from_millis(1),
            acquired: Mutex::new(None),
            rows: Vec::new().into_boxed_slice(),
            table: crate::ingestion_observability::RowInterner::default(),
            blocked: None,
            _charge: crate::ingestion_observability::reserve_shared_snapshot(256).unwrap(),
        });
        let weak = Arc::downgrade(&block);
        cache
            .state
            .lock()
            .unwrap()
            .current
            .insert("scope".into(), block);
        assert!(weak.upgrade().is_some());
        assert!(cache.find("scope", None, false).is_none());
        assert!(
            weak.upgrade().is_none(),
            "expired cache entry retained its memory budget"
        );
    }

    #[test]
    fn bt28_fast_row_materialization_and_hash_into_are_byte_identical_to_json_value_path() {
        let dir = crate::test_temp::TestTempDir::new("bt28-fast-row-parity");
        let root = dir.to_path_buf();
        let root_str = root.to_str().unwrap();
        let store = crate::series_ledger_store::test_owner(&root);
        let due_1210 = NaiveDate::from_ymd_opt(2026, 12, 10).unwrap();
        let mut plan = crate::candle_due::BoundaryPlan::default();
        plan.decisions.insert(
            "D".into(),
            crate::candle_due::Decision::Due {
                period: crate::candle_expectations::PeriodKey {
                    timeframe: crate::candle_expectations::Timeframe::D,
                    venue: "us".into(),
                    physical_ts: 0,
                    label: "2026-12-10".into(),
                    first_trading_date: due_1210,
                    last_trading_date: due_1210,
                    state: crate::candle_expectations::PeriodState::Closed,
                    forming_reason: None,
                    settlement_at: 0,
                },
                proof: crate::candle_expectations::CalendarEvidence {
                    candle_slot_contract_sha256: "c".into(),
                    provider_fixture_sha256: "f".into(),
                    proof_id: "p".into(),
                    dates: vec![],
                },
            },
        );
        // Build > DEEP_BUCKET_CAP (257) legs so `build_block` takes the `!deep` fast path,
        // mixing by-id daily, legacy minute, and reported entries.
        let mut legs = Vec::with_capacity(260);
        for i in 0..260 {
            let sym = format!("T{i:04}");
            let (period, date) = if i % 2 == 0 {
                ("D", "2026-12-09")
            } else {
                ("1m", "2026-12-10")
            };
            let mut leg = json!({
                "symbol":{"symbol":sym,"exchange":"NAS","exchcd":"82","active":true,"source":[]},
                "period":period,"tier":"Hot","daily_back_days":1,"target_date":date,
                "bucket_id":bucket(date, period).unwrap()
            });
            if i % 3 == 0 {
                leg["security_key"] = json!(format!("fb__exch-NAS__sym-T{i:04}__g-001"));
            }
            legs.push(leg);
        }
        let hash = sha(&serde_json::to_vec(&legs).unwrap());
        let manifest = serde_json::to_vec(&(json!({}), legs.clone())).unwrap();
        let reference = sha(&manifest);
        let campaigns_dir = root.join("candle-store/update-campaigns");
        std::fs::create_dir_all(&campaigns_dir).unwrap();
        std::fs::write(campaigns_dir.join(format!("{reference}.json")), manifest).unwrap();
        let mut cp = serde_json::to_value(crate::us_candle_store::UsUpdateState::default()).unwrap();
        cp["campaign_id"] = json!("us-equity-2026-12-10-parity");
        cp["target_date"] = json!("2026-12-10");
        cp["started_at"] = json!("2026-12-11T11:01:56.064505720+00:00");
        cp["updated_at"] = json!("2026-12-11T17:10:06.170671411+00:00");
        cp["frozen_work_ref"] = json!(reference);
        cp["denominator"] = json!({
            "frozen_at": "2026-12-11T11:01:56.064505720+00:00",
            "universe_hash": "a".repeat(64),
            "roster_hashes": {},
            "listing_validity_hash": "b".repeat(64),
            "coordinates_hash": hash,
            "coordinates_count": legs.len(),
        });
        cp["legs_total"] = json!(legs.len());
        cp["unresolved_count"] = json!(1);
        cp["boundary_plan"] = serde_json::to_value(&plan).unwrap();
        cp["isolated"] = json!({
            "us:regular:T0000:fb__exch-NAS__sym-T0000__g-001:D:2026-12-09": {
                "leg": legs[0],
                "state": {
                    "campaign_id": "us-equity-2026-12-10-parity",
                    "symbol": "T0000", "timeframe": "D", "bucket_id": "2026-12-09",
                    "execution_state": "ls_retry_wait", "coverage_state": "missing_retryable",
                    "source": "ls", "ls_attempts": 1, "kis_attempts": 0,
                    "next_retry_at": null, "last_error_class": "provider_transient",
                    "proof_ids": []
                }
            }
        });
        n7s9_2g_write(root.join("candle-store/_us_update.json"), cp.to_string().as_bytes());

        let loaded = load_members(root_str, "us_incremental").unwrap();
        let query = Query::parse(Some("owner=us_incremental&limit=20")).unwrap();
        let fast_block = build_block(root_str, store, &query, "parity", 7).unwrap();
        assert_eq!(fast_block.rows.len(), 260);

        // Compare every materialized row byte-for-byte against the reference
        // `serde_json::Value` builder and verify `RowJson::hash_into` parity.
        let mut ref_by_key = BTreeMap::new();
        for (member, coord_id) in loaded.members.iter().zip(loaded.coordinate_ids.iter()) {
            let legacy_coord = format!(
                "coord1:{}",
                sha(&serde_json::to_vec(&match &member.security_key {
                    Some(k) => json!(["n7-coordinate.v2", member.asset, member.market, member.venue, member.symbol, member.timeframe, member.bucket_id, k]),
                    None => json!(["n7-coordinate.v1", member.asset, member.market, member.venue, member.symbol, member.timeframe, member.bucket_id]),
                }).unwrap())
            );
            assert_eq!(coord_id, &legacy_coord);
            let (reported, desc) = reported_fields(member);
            let (ledger, ev) = reference_evidence();
            let mut identity = json!({
                "asset": member.asset, "market": member.market, "venue": member.venue,
                "symbol": member.symbol, "timeframe": member.timeframe, "bucket_id": member.bucket_id,
                "bucket_kind": member.bucket_kind, "listing_exchange": member.listing_exchange,
                "market_timezone": member.timezone
            });
            if let Some(sk) = &member.security_key {
                identity["security_key"] = json!(sk);
            }
            let body = json!({
                "row_id": member.row_id(), "coordinate_id": member.coordinate_id(),
                "owner": member.owner, "snapshot_campaign_id": member.campaign,
                "identity": identity, "expected": true, "expected_reason": "frozen_manifest",
                "reported": reported, "ledger": ledger, "evidence": ev,
                "request_binding": {"state":"none","request_ids":[],"reason":"native_campaign_has_no_ectl_request"},
                "retry": retry_fields(member, desc.as_ref())
            });
            ref_by_key.insert(member.sort_key(), body.to_string());
        }
        let mut h_render = Sha256::new();
        let mut h_stream = Sha256::new();
        for row in fast_block.rows.iter() {
            let rendered = row.json.render(&fast_block.table);
            assert_eq!(rendered, ref_by_key[&row.key], "row JSON must be byte-identical");
            h_render.update(rendered.as_bytes());
            row.json.hash_into(&fast_block.table, &mut h_stream);
        }
        assert_eq!(h_render.finalize(), h_stream.finalize(), "hash_into must match render bytes");
    }

    #[tokio::test]
    async fn bt28_expected_coordinates_warmup_defaults_and_stale_while_revalidate_avoid_503() {
        let (root, owner) = live2_projection_fixture();
        let root_str = root.to_string_lossy().into_owned();
        let cache = Arc::new(ExpectedCoordinateCache::default());

        // Startup warmup populates present owners (`kr_incremental`) and skips absent ones cleanly.
        cache.warmup_defaults(root_str.clone(), owner.clone()).await;
        let query = Query::parse(Some("owner=kr_incremental&limit=20")).unwrap();
        let scope = query.scope();
        let warmed = cache.find(&scope, None, true).expect("kr_incremental warmed");
        let warmed_id = warmed.id.clone();

        // Subsequent ensure hits warm cache without rebuilding.
        let hit = cache
            .ensure(root_str.clone(), owner.clone(), query.clone())
            .await
            .unwrap();
        assert_eq!(hit.id, warmed_id);

        // Age the warmed block past FRESH (5s) but still within RETENTION (60s),
        // then hold `cache.build` to simulate a busy builder: ensure must serve
        // the retained snapshot (200) instead of failing with 503 projection_busy.
        let aged = Arc::new(Block {
            id: warmed.id.clone(),
            scope: warmed.scope.clone(),
            owner: warmed.owner.clone(),
            campaign: warmed.campaign.clone(),
            manifest: warmed.manifest.clone(),
            target: warmed.target.clone(),
            started_at: warmed.started_at.clone(),
            observed_at: warmed.observed_at.clone(),
            created: Instant::now() - FRESH - Duration::from_secs(1),
            acquired: Mutex::new(None),
            rows: Vec::new().into_boxed_slice(),
            table: crate::ingestion_observability::RowInterner::default(),
            blocked: warmed.blocked.clone(),
            _charge: crate::ingestion_observability::reserve_shared_snapshot(256).unwrap(),
        });
        cache
            .state
            .lock()
            .unwrap()
            .current
            .insert(scope.clone(), aged.clone());
        let held = cache.build.clone().lock_owned().await;
        let served_stale = cache
            .ensure(root_str.clone(), owner.clone(), query.clone())
            .await
            .unwrap();
        assert_eq!(served_stale.id, aged.id);
        drop(held);

        // Once the builder is free, ensure refreshes within STALE_WAIT and returns a new fresh block.
        let refreshed = cache
            .ensure(root_str.clone(), owner.clone(), query.clone())
            .await
            .unwrap();
        assert_ne!(refreshed.id, aged.id);
        assert!(refreshed.created.elapsed() < FRESH);

        // Fail-closed: corrupting the checkpoint while a stale retained block exists
        // must propagate the error instead of masking corruption behind the stale block.
        let aged2 = Arc::new(Block {
            id: refreshed.id.clone(),
            scope: refreshed.scope.clone(),
            owner: refreshed.owner.clone(),
            campaign: refreshed.campaign.clone(),
            manifest: refreshed.manifest.clone(),
            target: refreshed.target.clone(),
            started_at: refreshed.started_at.clone(),
            observed_at: refreshed.observed_at.clone(),
            created: Instant::now() - FRESH - Duration::from_secs(1),
            acquired: Mutex::new(None),
            rows: Vec::new().into_boxed_slice(),
            table: crate::ingestion_observability::RowInterner::default(),
            blocked: refreshed.blocked.clone(),
            _charge: crate::ingestion_observability::reserve_shared_snapshot(256).unwrap(),
        });
        cache
            .state
            .lock()
            .unwrap()
            .current
            .insert(scope, aged2);
        std::fs::write(root.join("candle-store/_update.json"), b"{corrupt").unwrap();
        let err = cache
            .ensure(root_str, owner, query)
            .await
            .err()
            .expect("corrupt checkpoint must fail closed");
        assert_eq!(err.1, "malformed_checkpoint");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn bt28_us_inflight_overrides_same_key_in_isolated_while_isolated_duplicates_fail_closed() {
        let dir = crate::test_temp::TestTempDir::new("bt28-inflight-isolated");
        let root = dir.to_path_buf();
        let root_str = root.to_str().unwrap();
        let store = crate::series_ledger_store::test_owner(&root);
        let due_1210 = NaiveDate::from_ymd_opt(2026, 12, 10).unwrap();
        let mut plan = crate::candle_due::BoundaryPlan::default();
        plan.decisions.insert(
            "D".into(),
            crate::candle_due::Decision::Due {
                period: crate::candle_expectations::PeriodKey {
                    timeframe: crate::candle_expectations::Timeframe::D,
                    venue: "us".into(),
                    physical_ts: 0,
                    label: "2026-12-10".into(),
                    first_trading_date: due_1210,
                    last_trading_date: due_1210,
                    state: crate::candle_expectations::PeriodState::Closed,
                    forming_reason: None,
                    settlement_at: 0,
                },
                proof: crate::candle_expectations::CalendarEvidence {
                    candle_slot_contract_sha256: "c".into(),
                    provider_fixture_sha256: "f".into(),
                    proof_id: "p".into(),
                    dates: vec![],
                },
            },
        );
        let sk_a = "cik-0001551950__s-S000097584__c-C000267034";
        let sk_b = "fb__exch-AMS__sym-AAAC__g-001";
        let make_leg = |period: &str, date: &str, sk: Option<&str>| {
            let mut value = json!({
                "symbol":{"symbol":"AAAC","exchange":"NAS","exchcd":"82","active":true,"source":[]},
                "period":period,"tier":"Hot","daily_back_days":1,"target_date":date,
                "bucket_id":bucket(date, period).unwrap()
            });
            if let Some(sk) = sk {
                value["security_key"] = json!(sk);
            }
            value
        };
        let state_row = |period: &str, date: &str, exec: &str, cov: &str, ls: u64, err: &str| {
            json!({
                "campaign_id": "us-equity-2026-12-10-live",
                "symbol": "AAAC", "timeframe": period, "bucket_id": date,
                "execution_state": exec, "coverage_state": cov,
                "source": "ls", "ls_attempts": ls, "kis_attempts": 0,
                "next_retry_at": null, "last_error_class": err,
                "proof_ids": []
            })
        };
        let write_checkpoint = |legs: &[Value], isolated: Value, inflight: Value| {
            let hash = sha(&serde_json::to_vec(legs).unwrap());
            let manifest = serde_json::to_vec(&(json!({}), legs)).unwrap();
            let reference = sha(&manifest);
            let campaigns_dir = root.join("candle-store/update-campaigns");
            std::fs::create_dir_all(&campaigns_dir).unwrap();
            std::fs::write(campaigns_dir.join(format!("{reference}.json")), manifest).unwrap();
            let mut cp = serde_json::to_value(crate::us_candle_store::UsUpdateState::default()).unwrap();
            cp["campaign_id"] = json!("us-equity-2026-12-10-live");
            cp["target_date"] = json!("2026-12-10");
            cp["started_at"] = json!("2026-12-11T11:01:56.064505720+00:00");
            cp["updated_at"] = json!("2026-12-11T17:10:06.170671411+00:00");
            cp["frozen_work_ref"] = json!(reference);
            cp["denominator"] = json!({
                "frozen_at": "2026-12-11T11:01:56.064505720+00:00",
                "universe_hash": "a".repeat(64),
                "roster_hashes": {},
                "listing_validity_hash": "b".repeat(64),
                "coordinates_hash": hash,
                "coordinates_count": legs.len(),
            });
            cp["legs_total"] = json!(legs.len());
            cp["unresolved_count"] = json!(1);
            cp["boundary_plan"] = serde_json::to_value(&plan).unwrap();
            cp["isolated"] = isolated;
            cp["inflight"] = inflight;
            n7s9_2g_write(root.join("candle-store/_us_update.json"), cp.to_string().as_bytes());
        };

        // 1. By-id overlap (exact `us_candle_update` pause/shutdown/mid-send shape):
        // `sk_a` exists in both `isolated` (older retry_wait) and `inflight` (newer ls_inflight).
        let by_id_legs = vec![
            make_leg("D", "2026-12-09", Some(sk_a)),
            make_leg("D", "2026-12-09", Some(sk_b)),
            make_leg("1m", "2026-12-10", Some(sk_a)),
        ];
        write_checkpoint(
            &by_id_legs,
            json!({
                format!("us:regular:AAAC:{sk_a}:D:2026-12-09"): {
                    "leg": by_id_legs[0],
                    "state": state_row("D", "2026-12-09", "ls_retry_wait", "missing_retryable", 1, "provider_transient"),
                },
                format!("us:regular:AAAC:{sk_b}:D:2026-12-09"): {
                    "leg": by_id_legs[1],
                    "state": state_row("D", "2026-12-09", "settled", "complete_ls", 1, ""),
                },
            }),
            json!({
                "leg": by_id_legs[0],
                "state": state_row("D", "2026-12-09", "ls_inflight", "missing_retryable", 2, ""),
            }),
        );
        let loaded = load_members(root_str, "us_incremental").unwrap();
        assert_eq!(loaded.members.len(), 3);
        let m_a = loaded
            .members
            .iter()
            .find(|m| m.timeframe == "D" && m.security_key.as_deref() == Some(sk_a))
            .unwrap();
        let rep_a = m_a.reported.as_ref().unwrap();
        assert_eq!(rep_a["execution_state"], "ls_inflight");
        assert_eq!(rep_a["ls_attempts"], 2);
        assert_eq!(rep_a["last_error_class"], "");
        let m_b = loaded
            .members
            .iter()
            .find(|m| m.timeframe == "D" && m.security_key.as_deref() == Some(sk_b))
            .unwrap();
        assert_eq!(m_b.reported.as_ref().unwrap()["coverage_state"], "complete_ls");

        // End-to-end materialized page also reflects the fresher inflight state.
        let query = Query::parse(Some("owner=us_incremental&limit=20")).unwrap();
        let block = build_block(root_str, store, &query, "bt28-inflight", 0).unwrap();
        let page = ExpectedCoordinateCache::default().page(&query, block, root_str).unwrap();
        assert_eq!(page["total"], 3);
        let row_a = page["rows"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["identity"]["timeframe"] == "D" && r["identity"]["security_key"] == sk_a)
            .unwrap();
        assert_eq!(row_a["reported"]["execution_state"], "ls_inflight");
        assert_eq!(row_a["reported"]["attempts"]["ls"], 2);

        // 2. Legacy 3-segment overlap without `security_key`: `inflight` supersedes `isolated`.
        let legacy_legs = vec![make_leg("D", "2026-12-09", None)];
        write_checkpoint(
            &legacy_legs,
            json!({
                "us:regular:AAAC:D:2026-12-09": {
                    "leg": legacy_legs[0],
                    "state": state_row("D", "2026-12-09", "ls_retry_wait", "missing_retryable", 1, "provider_transient"),
                },
            }),
            json!({
                "leg": legacy_legs[0],
                "state": state_row("D", "2026-12-09", "ls_inflight", "missing_retryable", 2, ""),
            }),
        );
        let loaded_legacy = load_members(root_str, "us_incremental").unwrap();
        assert_eq!(loaded_legacy.members[0].reported.as_ref().unwrap()["execution_state"], "ls_inflight");
        assert_eq!(loaded_legacy.members[0].reported.as_ref().unwrap()["ls_attempts"], 2);

        // 3. Fail-closed: duplicate derived keys *within* `isolated` still fail with 503 invalid_source.
        write_checkpoint(
            &by_id_legs,
            json!({
                "dup-key-1": {
                    "leg": by_id_legs[0],
                    "state": state_row("D", "2026-12-09", "ls_retry_wait", "missing_retryable", 1, "provider_transient"),
                },
                "dup-key-2": {
                    "leg": by_id_legs[0],
                    "state": state_row("D", "2026-12-09", "ls_retry_wait", "missing_retryable", 2, "provider_transient"),
                },
            }),
            Value::Null,
        );
        let dup_err = load_members(root_str, "us_incremental").err().unwrap();
        assert_eq!((dup_err.0, dup_err.1), ("invalid", "invalid_source"));

        // 4. Fail-closed: non-string `inflight.leg.security_key` still fails with 503 invalid_source.
        let mut bad_leg = by_id_legs[0].clone();
        bad_leg["security_key"] = json!(12345);
        write_checkpoint(
            &by_id_legs,
            json!({}),
            json!({
                "leg": bad_leg,
                "state": state_row("D", "2026-12-09", "ls_inflight", "missing_retryable", 2, ""),
            }),
        );
        let bad_err = load_members(root_str, "us_incremental").err().unwrap();
        assert_eq!((bad_err.0, bad_err.1), ("invalid", "invalid_source"));
    }

    #[test]
    fn bt63_error_class_query_accepts_every_observability_error_and_rejects_unknown() {
        assert!(crate::ingestion_observability::ERRORS.contains(&"generation_busy"));
        for class in crate::ingestion_observability::ERRORS {
            let query = Query::parse(Some(&format!("owner=us_incremental&error_class={class}")))
                .unwrap_or_else(|_| panic!("error_class {class} must be accepted"));
            assert_eq!(query.filters.get("error_class").map(String::as_str), Some(*class));
        }
        for bad in ["not_a_real_error_class", "Generation_Busy", "GENERATION_BUSY", " generation_busy", "generation_busy ", ""] {
            let raw = format!("owner=us_incremental&error_class={}", bad.replace(' ', "%20"));
            assert!(Query::parse(Some(&raw)).is_err(), "error_class {bad:?} must be rejected");
        }
    }

    #[test]
    fn bt63_expected_coordinates_filters_rows_by_generation_busy() {
        let dir = crate::test_temp::TestTempDir::new("bt63-generation-busy");
        let root = dir.to_path_buf();
        let root_str = root.to_str().unwrap();
        let store = crate::series_ledger_store::test_owner(&root);
        let due = NaiveDate::from_ymd_opt(2026, 12, 10).unwrap();
        let mut plan = crate::candle_due::BoundaryPlan::default();
        plan.decisions.insert(
            "D".into(),
            crate::candle_due::Decision::Due {
                period: crate::candle_expectations::PeriodKey {
                    timeframe: crate::candle_expectations::Timeframe::D,
                    venue: "us".into(),
                    physical_ts: 0,
                    label: "2026-12-10".into(),
                    first_trading_date: due,
                    last_trading_date: due,
                    state: crate::candle_expectations::PeriodState::Closed,
                    forming_reason: None,
                    settlement_at: 0,
                },
                proof: crate::candle_expectations::CalendarEvidence {
                    candle_slot_contract_sha256: "c".into(),
                    provider_fixture_sha256: "f".into(),
                    proof_id: "p".into(),
                    dates: vec![],
                },
            },
        );
        let sk_a = "cik-0001551950__s-S000097584__c-C000267034";
        let sk_b = "fb__exch-AMS__sym-AAAC__g-001";
        let leg = |sk: &str| {
            json!({
                "symbol":{"symbol":"AAAC","exchange":"NAS","exchcd":"82","active":true,"source":[]},
                "period":"D","security_key":sk,"tier":"Hot","daily_back_days":1,"target_date":"2026-12-09",
                "bucket_id":bucket("2026-12-09", "D").unwrap()
            })
        };
        let legs = vec![leg(sk_a), leg(sk_b)];
        let state = |err: &str| {
            json!({
                "campaign_id": "us-equity-2026-12-10-live",
                "symbol": "AAAC", "timeframe": "D", "bucket_id": "2026-12-09",
                "execution_state": "settled", "coverage_state": "missing_retryable",
                "source": "ls", "ls_attempts": 1, "kis_attempts": 0,
                "next_retry_at": null, "last_error_class": err, "proof_ids": []
            })
        };
        let hash = sha(&serde_json::to_vec(&legs).unwrap());
        let manifest = serde_json::to_vec(&(json!({}), legs.clone())).unwrap();
        let reference = sha(&manifest);
        let campaigns_dir = root.join("candle-store/update-campaigns");
        std::fs::create_dir_all(&campaigns_dir).unwrap();
        std::fs::write(campaigns_dir.join(format!("{reference}.json")), manifest).unwrap();
        let mut cp = serde_json::to_value(crate::us_candle_store::UsUpdateState::default()).unwrap();
        cp["campaign_id"] = json!("us-equity-2026-12-10-live");
        cp["target_date"] = json!("2026-12-10");
        cp["started_at"] = json!("2026-12-11T11:01:56.064505720+00:00");
        cp["updated_at"] = json!("2026-12-11T17:10:06.170671411+00:00");
        cp["frozen_work_ref"] = json!(reference);
        cp["denominator"] = json!({
            "frozen_at": "2026-12-11T11:01:56.064505720+00:00",
            "universe_hash": "a".repeat(64), "roster_hashes": {},
            "listing_validity_hash": "b".repeat(64),
            "coordinates_hash": hash, "coordinates_count": 2,
        });
        cp["legs_total"] = json!(2);
        cp["unresolved_count"] = json!(2);
        cp["boundary_plan"] = serde_json::to_value(&plan).unwrap();
        cp["isolated"] = json!({
            format!("us:regular:AAAC:{sk_a}:D:2026-12-09"): {"leg": legs[0], "state": state("generation_busy")},
            format!("us:regular:AAAC:{sk_b}:D:2026-12-09"): {"leg": legs[1], "state": state("provider_transient")},
        });
        n7s9_2g_write(root.join("candle-store/_us_update.json"), cp.to_string().as_bytes());

        let page_for = |raw: &str| {
            let query = Query::parse(Some(raw)).unwrap();
            let block = build_block(root_str, store.clone(), &query, "bt63", 0).unwrap();
            ExpectedCoordinateCache::default().page(&query, block, root_str).unwrap()
        };
        let all = page_for("owner=us_incremental&limit=20");
        assert_eq!(all["total"], 2);
        let busy = page_for("owner=us_incremental&limit=20&error_class=generation_busy");
        assert_eq!(busy["total"], 1);
        let rows = busy["rows"].as_array().unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["identity"]["security_key"], sk_a);
        assert_eq!(rows[0]["reported"]["last_error_class"], "generation_busy");
        let transient = page_for("owner=us_incremental&limit=20&error_class=provider_transient");
        assert_eq!(transient["total"], 1);
        assert_eq!(transient["rows"][0]["identity"]["security_key"], sk_b);
    }

    #[tokio::test]
    async fn bt28_stale_refresh_propagates_join_error_instead_of_masking_panic() {
        let retained = Arc::new(Block {
            id: "expected1:retained".into(),
            scope: "owner=us_incremental".into(),
            owner: "us_incremental".into(),
            campaign: "c".into(),
            manifest: "a".repeat(64),
            target: "2026-12-10".into(),
            started_at: "2026-12-10T00:00:00Z".into(),
            observed_at: "2026-12-10T00:00:00Z".into(),
            created: Instant::now() - FRESH - Duration::from_secs(1),
            acquired: Mutex::new(None),
            rows: Vec::new().into_boxed_slice(),
            table: crate::ingestion_observability::RowInterner::default(),
            blocked: None,
            _charge: crate::ingestion_observability::reserve_shared_snapshot(256).unwrap(),
        });
        let panicked = tokio::task::spawn_blocking(|| -> Result<Arc<Block>> {
            panic!("simulated worker panic");
        });
        let join_outcome = tokio::time::timeout(Duration::from_secs(1), panicked).await;
        let err = ExpectedCoordinateCache::resolve_stale_refresh(join_outcome, retained.clone())
            .err()
            .expect("worker panic must not be masked by retained block");
        assert_eq!((err.0, err.1), ("unavailable", "projection_unavailable"));

        // Timeout (slow worker, not a panic) still serves the retained block.
        let slow = tokio::time::timeout(
            Duration::from_millis(10),
            tokio::spawn(async {
                tokio::time::sleep(Duration::from_secs(5)).await;
                Err(Failure("unavailable", "unused"))
            }),
        )
        .await;
        let served =
            ExpectedCoordinateCache::resolve_stale_refresh(slow, retained.clone()).unwrap();
        assert_eq!(served.id, retained.id);
    }

    fn bt110_block(scope: &str, age: Duration, bytes: usize, pinned: bool) -> Arc<Block> {
        Arc::new(Block {
            id: format!("{scope}-{bytes}"),
            scope: scope.into(),
            owner: "kr_incremental".into(),
            campaign: "c".into(),
            manifest: "a".repeat(64),
            target: "2026-12-10".into(),
            started_at: "2026-12-10T00:00:00Z".into(),
            observed_at: "2026-12-10T00:00:00Z".into(),
            created: Instant::now() - age,
            acquired: Mutex::new(pinned.then(Instant::now)),
            rows: Vec::new().into_boxed_slice(),
            table: crate::ingestion_observability::RowInterner::default(),
            blocked: None,
            _charge: crate::ingestion_observability::reserve_shared_snapshot(bytes).unwrap(),
        })
    }

    #[tokio::test]
    async fn bt110_unpinned_superseded_block_not_leaked_and_strong_count_preserves_current() {
        // (a) A refreshed scope's never-pinned superseded block is released at once.
        let (root, owner) = live2_projection_fixture();
        let root_str = root.to_string_lossy().into_owned();
        let cache = Arc::new(ExpectedCoordinateCache::default());
        cache.warmup_defaults(root_str.clone(), owner.clone()).await;
        let query = Query::parse(Some("owner=kr_incremental&limit=20")).unwrap();
        let scope = query.scope();
        let warmed = cache.find(&scope, None, true).expect("warmed");
        let aged = bt110_block(&scope, FRESH + Duration::from_secs(1), 256, false);
        cache.state.lock().unwrap().current.insert(scope.clone(), aged.clone());
        drop(warmed);
        let before = Arc::downgrade(&aged);
        drop(aged);
        let fresh = cache.ensure(root_str, owner, query).await.unwrap();
        assert!(fresh.created.elapsed() < FRESH);
        assert!(cache.state.lock().unwrap().snapshots.is_empty(), "unpinned old block leaked into snapshots");
        assert!(before.upgrade().is_none(), "unpinned superseded block still held");

        // (b) Budget release never removes a block another holder still references
        // (it would free nothing and destroy the valid current entry).
        let cache = ExpectedCoordinateCache::default();
        let held = bt110_block("mine", Duration::from_secs(6), 4096, false);
        cache.state.lock().unwrap().current.insert("mine".into(), held.clone());
        assert!(!cache.release_unpinned("mine"), "freed nothing, must report false");
        assert!(cache.state.lock().unwrap().current.contains_key("mine"), "current destroyed");
        // Other scopes: stale+unpinned+sole goes; fresh, pinned or still-referenced stay.
        let stale_other = bt110_block("stale", Duration::from_secs(6), 4096, false);
        let fresh_other = bt110_block("fresh", Duration::ZERO, 4096, false);
        let pinned_other = bt110_block("pinned", Duration::from_secs(6), 4096, true);
        {
            let mut state = cache.state.lock().unwrap();
            state.current.insert("stale".into(), stale_other);
            state.current.insert("fresh".into(), fresh_other);
            state.current.insert("pinned".into(), pinned_other);
        }
        assert!(cache.release_unpinned("mine"));
        let state = cache.state.lock().unwrap();
        assert!(!state.current.contains_key("stale"));
        assert!(state.current.contains_key("fresh") && state.current.contains_key("pinned"));
        assert!(state.current.contains_key("mine"));
        drop(state);
        drop(held);
        assert!(cache.release_unpinned("mine"), "sole-owned own scope is released");
        assert!(!cache.state.lock().unwrap().current.contains_key("mine"));
    }

    // T-1c: pin_for_read이 current에서 교체된 직후의 블록을 snapshots로 복구해
    //        find(id=old_id)가 snapshot_expired 없이 성공함을 검증한다.
    #[tokio::test]
    async fn bt110_pin_for_read_rescues_replaced_block_from_eviction() {
        let (root, owner) = live2_projection_fixture();
        let root_str = root.to_string_lossy().into_owned();
        let cache = Arc::new(ExpectedCoordinateCache::default());
        cache.warmup_defaults(root_str.clone(), owner.clone()).await;
        let query = Query::parse(Some("owner=kr_incremental&limit=20")).unwrap();
        let scope = query.scope();
        let old = cache.find(&scope, None, true).expect("warmed block");
        let old_id = old.id.clone();
        // Simulate a concurrent replacement: remove old from current while still holding Arc.
        {
            let mut state = cache.state.lock().unwrap();
            state.current.remove(&scope);
        }
        // pin_for_read must rescue old into snapshots (it's retained, alive, not in current/snap).
        cache.pin_for_read(&old);
        assert!(
            cache.find(&scope, Some(&old_id), false).is_some(),
            "pinned block must remain findable after current eviction"
        );
        // A block already in current is not double-pushed into snapshots.
        let (root2, owner2) = live2_projection_fixture();
        let root_str2 = root2.to_string_lossy().into_owned();
        let cache2 = Arc::new(ExpectedCoordinateCache::default());
        cache2.warmup_defaults(root_str2.clone(), owner2.clone()).await;
        let q2 = Query::parse(Some("owner=kr_incremental&limit=20")).unwrap();
        let sc2 = q2.scope();
        let current_block = cache2.find(&sc2, None, true).expect("warmed");
        let snap_before = cache2.state.lock().unwrap().snapshots.len();
        cache2.pin_for_read(&current_block);
        let snap_after = cache2.state.lock().unwrap().snapshots.len();
        assert_eq!(snap_before, snap_after, "block still in current must not be pushed to snapshots");
    }

    // T-2: 실제 build_block !deep fast path에서 생성된 Block의 table에 nested objs가
    //       행 수만큼 적재됨을 검증한다 — Fix D를 단일 문자열로 되돌리면 이 시험이 실패한다.
    //       fast path 조건: members.len() > DEEP_BUCKET_CAP(256).
    #[test]
    fn bt110_build_block_nested_identity_objs_count_matches_row_count() {
        let root = crate::test_temp::TestTempDir::new("bt110-fast-path");
        let owner = crate::series_ledger_store::test_owner(&root);
        // 257 members → members.len() > DEEP_BUCKET_CAP=256 → !deep → fast path with object_part
        let members: Vec<_> = (0u32..257)
            .map(|i| json!({"venue":"krx","code":format!("{i:06}"),"period":"D","key":format!("krx:{i:06}:D")}))
            .collect();
        let manifest = serde_json::to_string(&members).unwrap();
        let hash = sha(manifest.as_bytes());
        let dir = root.join("candle-store/update-campaigns");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(format!("{hash}.json")), &manifest).unwrap();
        std::fs::write(
            root.join("candle-store/_update.json"),
            json!({
                "campaign_id":"bt110-fast","target_date":"2026-10-23","frozen_work_ref":hash,
                "denominator":{"coordinates_count":257,"coordinates_hash":hash},"coordinates":{}
            }).to_string(),
        ).unwrap();
        let root_str = root.to_string_lossy().into_owned();
        let query = Query::parse(Some("owner=kr_incremental")).unwrap();
        let block = build_block(&root_str, owner, &query, "test-nonce", 0).unwrap();
        let row_count = block.rows.len();
        assert_eq!(row_count, 257, "fixture must produce 257 rows via fast path");
        let obj_count = block.table.nested_object_count();
        assert_eq!(
            obj_count, row_count,
            "fast path must intern exactly one nested identity object per row via object_part"
        );
    }

    #[test]
    fn bt142_expected_coordinates_deep_absorbs_transient_parser_busy_and_degrades_when_held() {
        type Release = std::sync::Arc<(std::sync::Mutex<bool>, std::sync::Condvar)>;
        let hold_parser = |owner: &Arc<crate::series_ledger_store::StoreHandle>,
                           timeout_ms: u64|
         -> (Release, std::thread::JoinHandle<()>) {
            let owner = owner.clone();
            let release: Release = Default::default();
            let held = std::sync::Arc::new(std::sync::Barrier::new(2));
            let thread = std::thread::spawn({
                let (release, held) = (release.clone(), held.clone());
                move || {
                    let _parse = owner.parse.lock().unwrap();
                    held.wait();
                    let (flag, cvar) = &*release;
                    let _ = cvar
                        .wait_timeout_while(
                            flag.lock().unwrap(),
                            std::time::Duration::from_millis(timeout_ms),
                            |released| !*released,
                        )
                        .unwrap();
                }
            });
            held.wait();
            (release, thread)
        };
        let fixture = || {
            let root_dir = crate::test_temp::TestTempDir::new("bt142-coords-deep");
            let root = root_dir.to_path_buf();
            let (owner, _calendar) = n7s9_2g_seed_rows(&root, &[("2026-09-18", 2)]);
            let manifest = json!([{
                "venue":"krx","code":"005930","period":"D","key":"krx:005930:D"
            }])
            .to_string();
            let hash = sha(manifest.as_bytes());
            let dir = root.join("candle-store/update-campaigns");
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join(format!("{hash}.json")), &manifest).unwrap();
            std::fs::write(
                root.join("candle-store/_update.json"),
                json!({
                    "campaign_id":"bt142-campaign",
                    "target_date":"2026-09-18",
                    "frozen_work_ref":hash,
                    "denominator":{"coordinates_count":1,"coordinates_hash":hash},
                    "coordinates":{}
                })
                .to_string(),
            )
            .unwrap();
            let root_str = root.to_string_lossy().into_owned();
            let query = Query::parse(Some("owner=kr_incremental")).unwrap();
            (root_dir, owner, root_str, query)
        };

        // (a) transient parser occupancy is absorbed for deep evidence.
        let (_dir, owner, root, query) = fixture();
        *owner.root_cache.lock().unwrap() = None;
        *owner.coordinate_cache.lock().unwrap() =
            crate::series_ledger_store::reader::DecodeCache::new();
        let (_release, thread) = hold_parser(&owner, 15);
        let block = build_block(&root, owner.clone(), &query, "bt142", 0).unwrap();
        thread.join().unwrap();
        let row: Value = serde_json::from_str(&block.rows[0].json.render(&block.table)).unwrap();
        assert_eq!(row["ledger"]["storage"], "physical_v2", "{row}");
        assert_ne!(row["evidence"]["coverage_state"], "unavailable", "{row}");
        assert_eq!(row["evidence"]["coverage_complete"], true, "{row}");

        // (b) held parser occupancy degrades to unavailable (fail-closed), never
        // misclassified as recovery_pending/failed.
        let (_dir, owner, root, query) = fixture();
        *owner.root_cache.lock().unwrap() = None;
        *owner.coordinate_cache.lock().unwrap() =
            crate::series_ledger_store::reader::DecodeCache::new();
        let (release, thread) = hold_parser(&owner, 10_000);
        let block = build_block(&root, owner.clone(), &query, "bt142", 1).unwrap();
        *release.0.lock().unwrap() = true;
        release.1.notify_all();
        thread.join().unwrap();
        let row: Value = serde_json::from_str(&block.rows[0].json.render(&block.table)).unwrap();
        assert_eq!(row["evidence"]["coverage_state"], "unavailable", "{row}");
        assert_ne!(row["evidence"]["reason"], "recovery_pending", "{row}");
        assert_ne!(row["evidence"]["validation"], "failed", "{row}");
    }

    #[test]
    fn bt110_nested_identity_matches_value_path_with_and_without_security_key() {
        let mut interner = crate::ingestion_observability::RowInterner::default();
        let some = interner.key_set(&["asset","bucket_id","bucket_kind","listing_exchange","market",
            "market_timezone","security_key","symbol","timeframe","venue"]);
        let none = interner.key_set(&["asset","bucket_id","bucket_kind","listing_exchange","market",
            "market_timezone","symbol","timeframe","venue"]);
        let outer = interner.key_set(&["identity","n"]);
        let mut cases = Vec::new();
        for (sk, le) in [(Some("cik-0001551950__s-S000097584__c-C000267034"), Some("NAS")), (None, None), (Some("q\"u\\o\u{00e9}"), None)] {
            let body = IdentityBody { asset: "equity_us", bucket_id: "2026-12-11", bucket_kind: "k",
                listing_exchange: le, market: "us", market_timezone: "America/New_York",
                security_key: sk, symbol: "A\"B", timeframe: "1m", venue: "regular" };
            let expected_identity = serde_json::to_string(&body).unwrap();
            let mut t = |v: &str| interner.intern_text(&serde_json::to_string(v).unwrap());
            let listing = match le { Some(v) => t(v), None => 0 };
            let mut parts = vec![t("equity_us"), t("2026-12-11"), t("k"), listing, t("us"), t("America/New_York")];
            let keys = if let Some(k) = sk { parts.push(t(k)); some } else { none };
            parts.extend([t("A\"B"), t("1m"), t("regular")]);
            let null = interner.intern_text("null");
            if le.is_none() { parts[3] = null; }
            let ident = interner.object_part(keys, parts.into_boxed_slice());
            let n = interner.intern_text("1");
            cases.push((interner.row_parts(outer, Box::new([ident, n])), expected_identity));
        }
        interner.finish();
        for (row, identity) in &cases {
            let expected = format!("{{\"identity\":{identity},\"n\":1}}");
            let value: Value = serde_json::from_str(&expected).unwrap();
            assert_eq!(row.render(&interner), value.to_string());
            let mut hasher = Sha256::new();
            row.hash_into(&interner, &mut hasher);
            let mut reference = Sha256::new();
            reference.update(value.to_string().as_bytes());
            assert_eq!(hasher.finalize(), reference.finalize());
        }
    }

}

#[cfg(test)]
#[path = "ingestion_coordinates/tests/b33b_s2c.rs"]
mod b33b_s2c_tests;
