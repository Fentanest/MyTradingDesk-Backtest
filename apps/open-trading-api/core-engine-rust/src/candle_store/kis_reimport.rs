//! SPLIT-P5F1/F2 / U10: stock D/W/M/Y inspection and maintenance WAL replacement.
//! One caller-owned run ID, one staging manifest and immutable response/candidate
//! artifacts. F2 rechecks hashes/proofs/range before a durable backup and WAL
//! Replace; F3 owns operator admission and the confirmed target decision.
//! No scheduler, HTTP route or state settlement lives here.
pub(crate) mod operator;
mod row_exceptions;
mod ls_pages;

/// Unit 1 reuses the reviewed seed validator without changing reimport replay.
pub(crate) fn initial_bad_row_seed() -> Result<(String, Value)> {
    let (hash, file) = row_exceptions::embedded()?;
    Ok((hash, serde_json::to_value(file)?))
}

use super::{kis_market_code, kis_pages, update_bucket_id, UpdateTask};
use crate::candle_csv::{sha, Row};
use anyhow::{ensure, Context, Result};
use chrono::NaiveDate;
use kis_pages::{Cursor, Pending, Termination, COORDINATE_CAP, EXECUTION_CAP};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{collections::BTreeMap, path::Path};

// Whole-bucket cursor replay differs from v1; do not resume unaligned proofs.
const FORMAT_VERSION: u32 = 2;
fn normalization(spec: &RunSpec) -> &'static str {
    if spec.coordinates.iter().any(Coordinate::is_us) { "reimport-ls-et-v1" } else { "kis-daily-utc-date-v1" }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Coordinate {
    pub venue: String,
    pub period: String,
    pub code: String,
    /// Inclusive YYYYMMDD request floor. W/M/Y must start at a bucket boundary.
    pub start: String,
    /// Inclusive YYYYMMDD, resolved by the caller to the last confirmed period.
    /// This function does not authorize a forming period as confirmed.
    pub target: String,
    /// Physical canonical CSV path (US by-id coordinates); absent keeps the
    /// historical derived legacy path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
}

impl Coordinate {
    fn is_us(&self) -> bool { self.venue == "us" }
    fn market(&self) -> &'static str { if self.is_us() { "us" } else { "kr" } }
    fn source(&self) -> &'static str { if self.is_us() { "ls" } else { "kis" } }
    fn basis(&self) -> &'static str {
        if self.period == "1m" { "provider_intraday" } else if self.venue == "index/krx" { "provider_official" } else { "adjusted" }
    }
    fn supported(&self) -> bool {
        (self.is_us() && matches!(self.period.as_str(), "D" | "1m")
            && crate::us_ticker_identity::normalize_symbol(&self.code).as_deref() == Some(self.code.as_str()))
            || matches!(self.venue.as_str(), "krx" | "nxt" | "unified")
            && matches!(self.period.as_str(), "D" | "W" | "M" | "Y")
            && self.code.len() == 6
            && self.code.bytes().all(|b| b.is_ascii_alphanumeric())
            || (self.venue == "index/krx" && self.period == "D"
                && crate::candle_ingestion_fetch::kis_index_code(&self.code).is_ok())
    }
    pub(crate) fn path(&self) -> String {
        if let Some(path) = &self.path {
            return path.clone();
        }
        format!(
            "candle-store/{}/{}/{}.csv",
            self.venue, self.period, self.code
        )
    }
    fn task(&self) -> UpdateTask {
        UpdateTask {
            venue: self.venue.clone(),
            code: self.code.clone(),
            period: self.period.clone(),
            key: self.path(),
            catch_up: None,
        }
    }
    /// Resolved `by-id` life key for a US coordinate. Legacy, unspecified or
    /// period-mismatched paths stay `None`; the key is never guessed.
    pub(crate) fn security_key(&self) -> Option<String> {
        if !self.is_us() {
            return None;
        }
        use crate::us_ticker_identity::coords::{parse_us_coordinate, ParsedUsCoordinate};
        match parse_us_coordinate(&self.path()) {
            Some(ParsedUsCoordinate::ById { period, security_key }) if period == self.period => {
                Some(security_key.as_str().to_owned())
            }
            _ => None,
        }
    }
    fn cursor(&self) -> Result<Cursor> {
        if self.is_us() { ls_pages::cursor(self) } else { kis_pages::reimport_cursor(&self.task(), &self.start, &self.target) }
    }
}

/// Server-owned canonical physical CSV path for a coordinate. US by-id stores
/// are resolved here from (period, code, request range); request-supplied paths
/// are only ever compared against this result, never trusted directly.
pub(crate) fn resolve_coordinate_path(
    root: &str,
    venue: &str,
    period: &str,
    code: &str,
    start: &str,
    target: &str,
    security_key: Option<&str>,
) -> Result<String> {
    let legacy = format!("candle-store/{venue}/{period}/{code}.csv");
    if venue == "us" {
        use crate::us_ticker_identity::coords;
        return match coords::detect_layout(root)? {
            coords::UsStoreLayout::ByIdV1 { .. } => {
                let canonical = std::fs::canonicalize(root).unwrap_or_else(|_| Path::new(root).to_path_buf());
                let root_str = canonical.to_str().context("non-UTF8 root")?;
                let path = if let Some(raw) = security_key {
                    let key: crate::us_ticker_identity::UsSecurityKey = raw.parse()?;
                    coords::by_id_csv_path(root_str, period, &key)?
                } else {
                    let start_date = NaiveDate::parse_from_str(start, "%Y%m%d")
                        .context("invalid US reimport start date")?;
                    let end_date = NaiveDate::parse_from_str(target, "%Y%m%d")
                        .context("invalid US reimport target date")?;
                    crate::us_candle_store::collection_csv_path(
                        root_str, period, code, None, start_date, end_date,
                    )
                    .context("US by-id coordinate path unresolved")?
                };
                relative_store_path(&canonical, &path)
            }
            coords::UsStoreLayout::LegacyV0 | coords::UsStoreLayout::Empty => Ok(legacy),
        };
    }
    if venue == "index/krx" {
        return Ok(legacy);
    }
    ensure!(
        matches!(venue, "krx" | "nxt" | "unified"),
        "unsupported reimport coordinate venue: {venue}"
    );
    Ok(legacy)
}

pub(crate) fn is_safe_relative_store_path(raw: &str) -> bool {
    !raw.is_empty()
        && !raw.contains('\\')
        && raw.starts_with("candle-store/")
        && !Path::new(raw).is_absolute()
        && Path::new(raw)
            .components()
            .all(|component| matches!(component, std::path::Component::Normal(_)))
}

fn relative_store_path(root: &Path, path: &Path) -> Result<String> {
    let rel = path
        .strip_prefix(root)
        .map_err(|_| anyhow::anyhow!("coordinate path outside store"))?;
    let rel = rel.to_string_lossy().replace('\\', "/");
    ensure!(is_safe_relative_store_path(&rel), "unsafe coordinate path");
    Ok(rel)
}

pub(crate) fn validate_coordinate_path(root: &str, c: &Coordinate) -> Result<()> {
    let expected = resolve_coordinate_path(
        root,
        &c.venue,
        &c.period,
        &c.code,
        &c.start,
        &c.target,
        None,
    )?;
    match c.path.as_deref() {
        Some(raw) => {
            ensure!(is_safe_relative_store_path(raw), "unsafe coordinate path");
            ensure!(raw == expected, "coordinate path mismatch");
        }
        None => {
            let legacy = format!("candle-store/{}/{}/{}.csv", c.venue, c.period, c.code);
            ensure!(
                c.venue != "us" || expected == legacy,
                "US by-id coordinate path must be resolved by server"
            );
        }
    }
    Ok(())
}

const DAILY_ONLY: &str = "reimport_daily_only: W/M/Y는 U30 삭제 후 정상 수집 대상입니다";

fn require_daily(coordinates: &[Coordinate]) -> Result<()> {
    ensure!(coordinates.iter().all(|c| c.period == "D" || c.is_us() && c.period == "1m"), "{DAILY_ONLY}");
    ensure!(coordinates.len() <= 512, "reimport coordinate limit: 512");
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct RunSpec {
    pub run_id: String,
    /// Fixed source revision/build identity supplied by the internal caller.
    pub code_version: String,
    pub coordinates: Vec<Coordinate>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub row_exception_approval: Option<row_exceptions::ApprovalSnapshot>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub badrow_policy:Option<crate::provider_bad_rows::policy::Policy>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(crate) struct Summary {
    pub rows_by_source: BTreeMap<String, usize>,
    pub first_date: Option<String>,
    pub last_date: Option<String>,
    pub first_bucket: Option<String>,
    pub last_bucket: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Difference {
    pub bucket: String,
    /// Candidate minus original, in O/H/L/C/V order; diagnostic only.
    pub ohlcv_delta: [f64; 5],
    pub close_ratio: Option<f64>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(crate) struct Comparison {
    pub original: Summary,
    pub candidate: Summary,
    pub missing_buckets: Vec<String>,
    pub new_buckets: Vec<String>,
    pub overlap_count: usize,
    pub max_abs_ohlcv_delta: [f64; 5],
    /// First/middle/last overlap and largest close difference, deduplicated.
    pub samples: Vec<Difference>,
    pub eligible: bool,
    pub reasons: Vec<String>,
    pub backup_hash: Option<String>,
    pub wal_tx_projection: Option<String>,
    pub settlement: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct ResponseRef {
    path: String,
    sha256: String,
    http_status: u16,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Candidate {
    pub coordinate: Coordinate,
    pub market: String,
    pub original_sha256: Option<String>,
    pub original_ref: Option<String>,
    pub candidate_sha256: Option<String>,
    pub candidate_ref: Option<String>,
    pub calls: u32,
    pub remaining_calls: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    last_successful_call: Option<u32>,
    #[serde(default, skip_serializing_if = "is_zero")]
    consecutive_page_fetch_failures: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    last_page_failure_class: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    last_page_failure_at: Option<String>,
    /// Bounded safe stage/kind metadata (page/date for integrity; no paths or prices).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure_detail: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub row_exceptions_applied: Vec<row_exceptions::Applied>,
    #[serde(default,skip_serializing_if="Vec::is_empty")]
    pub provider_bad_rows:Vec<String>,
    pub termination: String,
    pub comparison: Comparison,
    cursor: Option<Cursor>,
    pending: Option<ResponseRef>,
    /// Provider raw/document references and before/after cursors, all below run root.
    pages: Vec<Pending>,
}

fn is_zero(count: &u32) -> bool {
    *count == 0
}

const PERMANENT_PAGE_FETCH_FAILED: &str = "permanent_page_fetch_failed";
const PAGE_FETCH_FAILURE_LIMIT: u32 = 3;

fn safe_failure_code(failure: &Value) -> String {
    // The gateway may include the upstream status and code in the safe evidence.
    let provider = &failure["provider"];
    let class = provider["classification"].as_str().or(failure["classification"].as_str());
    let mut code = match class {
        Some(class @ ("http" | "broker" | "transport" | "read" | "transport_or_read" | "parse")) => class.to_owned(),
        _ => "request_contract".to_owned(),
    };
    if let Some(status) = provider["http_status"].as_u64().or(failure["http_status"].as_u64())
        .filter(|status| (100..=599).contains(status))
    {
        code.push_str(&format!(":{status}"));
    }
    if let Some(msg_cd) = provider["msg_cd"].as_str().filter(|s| {
        !s.is_empty() && s.len() <= 16 && s.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
    }) {
        code.push_str(&format!(":{msg_cd}"));
    }
    code
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Manifest {
    pub schema_version: u32,
    pub normalization_version: String,
    pub spec: RunSpec,
    pub spec_sha256: String,
    pub canonical_root: String,
    pub fid_org_adj_prc: String,
    pub coordinate_cap: u32,
    pub execution_cap: u64,
    pub calls: u64,
    pub remaining_calls: u64,
    pub candidates: Vec<Candidate>,
}

fn save(run: &Path, manifest: &Manifest) -> Result<()> {
    // Reservation and progress use fsync + atomic rename + directory fsync.
    crate::backfill_util::write_atomic(
        &run.join("manifest.json"),
        &serde_json::to_string_pretty(manifest)?,
    )
}

fn parse_csv(bytes: &[u8]) -> Result<Vec<Row>> {
    std::str::from_utf8(bytes)?
        .lines()
        .map(Row::parse)
        .collect()
}

fn read_fixed(run: &Path, path: &str, hash: &str) -> Result<Vec<u8>> {
    ensure!(
        !Path::new(path).is_absolute()
            && Path::new(path)
                .components()
                .all(|c| matches!(c, std::path::Component::Normal(_))),
        "invalid artifact reference"
    );
    let bytes = std::fs::read(run.join(path))?;
    ensure!(sha(&bytes) == hash, "artifact hash mismatch");
    Ok(bytes)
}

fn initialize(run: &Path, root: &Path, spec: &RunSpec) -> Result<Manifest> {
    let mut coordinates = std::collections::BTreeSet::new();
    let mut candidates = Vec::new();
    for (i, coordinate) in spec.coordinates.iter().enumerate() {
        ensure!(
            coordinates.insert((&coordinate.venue, &coordinate.period, &coordinate.code)),
            "duplicate coordinate"
        );
        let supported = coordinate.supported();
        let mut c = Candidate {
            coordinate: coordinate.clone(),
            market: if supported {
                if coordinate.is_us() { "LS" } else if coordinate.venue == "index/krx" { "U" } else { kis_market_code(&coordinate.venue) }.into()
            } else {
                String::new()
            },
            original_sha256: None,
            original_ref: None,
            candidate_sha256: None,
            candidate_ref: None,
            calls: 0,
            remaining_calls: COORDINATE_CAP,
            termination: "pending".into(),
            comparison: Comparison::default(),
            cursor: None,
            pending: None,
            pages: vec![],
            last_successful_call: None,
            consecutive_page_fetch_failures: 0,
            last_page_failure_class: None,
            last_page_failure_at: None,
            failure_detail: None,
            row_exceptions_applied: vec![],
            provider_bad_rows:vec![],
        };
        if !supported {
            c.termination = "unsupported_coordinate".into();
            c.comparison.reasons.push(c.termination.clone());
        } else if !crate::candle_wal::readable(&root.join(coordinate.path())) {
            c.termination = "original_quarantined".into();
            c.comparison.reasons.push(c.termination.clone());
        } else {
            c.cursor = Some(coordinate.cursor()?);
            // Copy bytes, never rename or write the original. Missing files cannot
            // authorize history replacement and are recorded without broker calls.
            match std::fs::read(root.join(coordinate.path())) {
                Ok(bytes) => {
                    if parse_csv(&bytes)
                        .and_then(|rows| summarize(&rows, &coordinate.period).map(|_| ()))
                        .is_err()
                    {
                        c.termination = "original_read_or_integrity_failed".into();
                        c.comparison.reasons.push(c.termination.clone());
                        candidates.push(c);
                        continue;
                    }
                    let relative = format!("originals/{i}.csv");
                    crate::candle_provenance::immutable(
                        &run.join(&relative),
                        std::str::from_utf8(&bytes)?,
                    )?;
                    c.original_sha256 = Some(sha(&bytes));
                    c.original_ref = Some(relative);
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    c.termination = "original_missing".into();
                    c.comparison.reasons.push(c.termination.clone());
                }
                Err(_) => {
                    c.termination = "original_read_or_integrity_failed".into();
                    c.comparison.reasons.push(c.termination.clone());
                }
            }
        }
        candidates.push(c);
    }
    let manifest = Manifest {
        schema_version: FORMAT_VERSION,
        normalization_version: normalization(spec).into(),
        spec: spec.clone(),
        spec_sha256: sha(&serde_json::to_vec(spec)?),
        canonical_root: root.to_string_lossy().into_owned(),
        fid_org_adj_prc: "0".into(),
        coordinate_cap: COORDINATE_CAP,
        execution_cap: EXECUTION_CAP,
        calls: 0,
        remaining_calls: EXECUTION_CAP,
        candidates,
    };
    save(run, &manifest)?;
    Ok(manifest)
}

/// Check the actual echoed request and retain only public request fields.
/// Gateway headers, URLs, error bodies and credentials never enter the manifest.
fn public_envelope(task: &UpdateTask, cursor: &Cursor, envelope: &Value) -> Result<Value> {
    let mut expected = json!({
        "method": "GET", "path": "/uapi/domestic-stock/v1/quotations/inquire-daily-itemchartprice",
        "tr_id": "FHKST03010100", "query": {
            "FID_COND_MRKT_DIV_CODE": kis_market_code(&task.venue), "FID_INPUT_ISCD": task.code,
            "FID_INPUT_DATE_1": cursor.date(cursor.window_start), "FID_INPUT_DATE_2": cursor.date(cursor.inner_end),
            "FID_PERIOD_DIV_CODE": task.period, "FID_ORG_ADJ_PRC": "0"
        }
    });
    if task.venue == "index/krx" {
        expected["path"] = json!("/uapi/domestic-stock/v1/quotations/inquire-daily-indexchartprice");
        expected["tr_id"] = json!("FHKUP03500100");
        expected["query"]["FID_COND_MRKT_DIV_CODE"] = json!("U");
        expected["query"]["FID_INPUT_ISCD"] = json!(crate::candle_ingestion_fetch::kis_index_code(&task.code)?);
        expected["query"].as_object_mut().unwrap().remove("FID_ORG_ADJ_PRC");
    }
    for key in ["method", "path", "tr_id", "query"] {
        ensure!(
            envelope["request"][key] == expected[key],
            "request contract mismatch"
        );
    }
    Ok(
        json!({"request": expected, "raw_response": envelope["raw_response"], "response_sha256": envelope["response_sha256"]}),
    )
}

fn bucket(row: &Row, period: &str) -> Result<(String, String)> {
    if period == "1m" {
        let date = crate::us_session::local_yyyymmdd_hhmmss_from_epoch(row.candle.ts).0;
        return Ok((row.candle.ts.to_string(), NaiveDate::parse_from_str(&date, "%Y%m%d")?.to_string()));
    }
    ensure!(
        row.candle.ts % 86400 == 0,
        "daily timestamp is not UTC midnight"
    );
    let date = chrono::DateTime::from_timestamp(row.candle.ts, 0)
        .context("invalid row timestamp")?
        .format("%Y-%m-%d")
        .to_string();
    Ok((update_bucket_id(&date, period), date))
}

fn summarize<'a>(rows: &'a [Row], period: &str) -> Result<(Summary, BTreeMap<String, &'a Row>)> {
    ensure!(
        crate::candle_integrity::violations(&rows.iter().map(|r| r.candle).collect::<Vec<_>>())
            .is_empty(),
        "OHLCV integrity failed"
    );
    let mut summary = Summary::default();
    let mut buckets = BTreeMap::new();
    for row in rows {
        let (key, date) = bucket(row, period)?;
        ensure!(
            buckets.insert(key.clone(), row).is_none(),
            "duplicate period bucket"
        );
        *summary
            .rows_by_source
            .entry(row.source.clone())
            .or_default() += 1;
        summary.first_date.get_or_insert(date.clone());
        summary.last_date = Some(date);
        summary.first_bucket.get_or_insert(key.clone());
        summary.last_bucket = Some(key);
    }
    Ok((summary, buckets))
}

fn compare(
    coordinate: &Coordinate,
    old: &[Row],
    new: &[Row],
    complete: bool,
) -> Result<Comparison> {
    let (original, old_map) = summarize(old, &coordinate.period)?;
    let (candidate, new_map) = summarize(new, &coordinate.period)?;
    let mut result = Comparison {
        original,
        candidate,
        ..Default::default()
    };
    result.missing_buckets = old_map
        .keys()
        .filter(|k| !new_map.contains_key(*k))
        .cloned()
        .collect();
    result.new_buckets = new_map
        .keys()
        .filter(|k| !old_map.contains_key(*k))
        .cloned()
        .collect();
    let target = NaiveDate::parse_from_str(&coordinate.target, "%Y%m%d")?
        .format("%Y-%m-%d")
        .to_string();
    let target_bucket = update_bucket_id(&target, &coordinate.period);
    if old.is_empty() {
        result.reasons.push("original_empty".into());
    }
    if !complete {
        result.reasons.push("request_range_incomplete".into());
    }
    if !result.missing_buckets.is_empty() {
        result
            .reasons
            .push("existing_dates_or_buckets_missing".into());
    }
    if !(if coordinate.period == "1m" { new.iter().any(|r| bucket(r, "1m").is_ok_and(|(_, d)| d == target)) } else { new_map.contains_key(&target_bucket) }) {
        result.reasons.push("last_confirmed_bucket_missing".into());
    }
    let mut differences = Vec::new();
    for (key, previous) in &old_map {
        let Some(next) = new_map.get(key) else {
            continue;
        };
        let a = previous.candle;
        let b = next.candle;
        let delta = [
            b.open - a.open,
            b.high - a.high,
            b.low - a.low,
            b.close - a.close,
            b.volume - a.volume,
        ];
        ensure!(delta.iter().all(|x| x.is_finite()), "nonfinite comparison");
        for (max, d) in result.max_abs_ohlcv_delta.iter_mut().zip(delta) {
            *max = max.max(d.abs());
        }
        differences.push(Difference {
            bucket: key.clone(),
            ohlcv_delta: delta,
            close_ratio: Some(b.close / a.close).filter(|x| x.is_finite()),
        });
    }
    result.overlap_count = differences.len();
    if !differences.is_empty() {
        let largest = differences
            .iter()
            .enumerate()
            .max_by(|a, b| {
                a.1.ohlcv_delta[3]
                    .abs()
                    .total_cmp(&b.1.ohlcv_delta[3].abs())
            })
            .unwrap()
            .0;
        let indices = [0, differences.len() / 2, differences.len() - 1, largest]
            .into_iter()
            .collect::<std::collections::BTreeSet<_>>();
        result.samples = indices
            .into_iter()
            .map(|i| differences[i].clone())
            .collect();
    }
    result.eligible = result.reasons.is_empty();
    Ok(result)
}

fn candidate_rows(run: &Path, canonical_root: &Path, c: &Candidate, spec: &RunSpec) -> Result<(Vec<Row>, Vec<row_exceptions::Applied>)> {
    let mut exceptions = row_exceptions::Replay::new(row_exceptions::pinned(spec)
        .context("row exception approval validation failed")?, &c.coordinate);
    let root = run.to_str().context("non-UTF8 staging path")?;
    let mut rows = BTreeMap::<i64, Row>::new();
    let mut bad_labels=std::collections::BTreeSet::new();
    // Every fallible boundary supplies a safe outer message. collect persists
    // only that message, never a lower error's paths or response contents.
    let mut expected_cursor = serde_json::to_value(
        c.coordinate.cursor().context("candidate cursor validation failed")?,
    ).context("candidate cursor encoding failed")?;
    for (page_no, pending) in c.pages.iter().enumerate() {
        // A resumed manifest must still refer to the original immutable proof,
        // not silently mint a replacement proof from altered journal metadata.
        let encoded = serde_json::to_vec(
            &serde_json::to_value(&pending.provider).context("page proof encoding failed")?,
        ).context("page proof encoding failed")?;
        ensure!(
            sha(&encoded) == pending.page.provider_document_id,
            "page proof identity changed"
        );
        let proof_path = format!(
            "candle-ingestion/provider-proofs/kis-page-{}-pre-{}.json",
            pending.page.response_hash, pending.page.provider_document_id
        );
        ensure!(
            read_fixed(run, &proof_path, &pending.page.provider_document_id)
                .context("page proof read/hash validation failed")? == encoded,
            "provider proof changed"
        );
        ensure!(
            pending.provider.response_hash == pending.page.response_hash
                && pending.provider.request_hash
                    == sha(&serde_json::to_vec(&pending.page.request)
                        .context("page request encoding failed")?)
                && serde_json::to_value(&pending.page.cursor_before)
                    .context("page cursor encoding failed")? == expected_cursor
                && pending.provider.cursor_before
                    == serde_json::to_string(&pending.page.cursor_before)
                        .context("page cursor encoding failed")?
                && pending.provider.cursor_after
                    == serde_json::to_string(&pending.page.cursor_after)
                        .context("page cursor encoding failed")?,
            "page proof/cursor chain mismatch"
        );
        expected_cursor = serde_json::to_value(&pending.page.cursor_after)
            .context("page cursor encoding failed")?;
        let raw = read_fixed(
            run,
            &pending.provider.raw_response_ref,
            &pending.page.response_hash,
        ).context("page response read/hash validation failed")?;
        let payload: Value = serde_json::from_slice(&raw).context("page response JSON parsing failed")?;
        if c.coordinate.is_us() { ls_pages::validate_page(&c.coordinate, pending, std::str::from_utf8(&raw)?, c.pages.get(page_no.wrapping_sub(1)))?; }
        let candles = if c.coordinate.is_us() && payload["rsp_cd"]=="IGW40011" { vec![] } else if spec.badrow_policy.is_some() && c.coordinate.venue!="index/krx" {
            let mut proof=pending.provider.clone();
            proof.raw_response=String::from_utf8(raw.clone()).context("raw response encoding")?;
            let observed_at=chrono::DateTime::parse_from_rfc3339(&proof.response_at)?.with_timezone(&chrono::Utc);
            let security_key = c.coordinate.security_key();
            let page=crate::provider_bad_rows::ingestion::classify_with_key(canonical_root.to_str().context("canonical root encoding")?,
                "kis-reimport",&crate::provider_bad_rows::ingestion::Coordinate {market:c.coordinate.market(),venue:&c.coordinate.venue,session:if c.coordinate.is_us() { "regular" } else { kis_market_code(&c.coordinate.venue) },symbol:&c.coordinate.code,period:&c.coordinate.period},
                security_key.as_deref(),
                &mut proof,Some(if c.coordinate.is_us() {(pending.page.cursor_before.start,pending.page.cursor_before.end)} else {(pending.page.cursor_before.window_start,pending.page.cursor_before.inner_end)}),|ts|Ok(Some(if c.coordinate.period=="1m" {ts-60} else {ts})),
                observed_at,true)?;
            ensure!(!page.unknown_date,"provider row date unknown");
            bad_labels.extend(page.labels.iter().filter(|l|l.bad_item_id.is_some()).map(|l|l.timestamp));page.rows
        } else if c.coordinate.is_us() { ls_pages::rows(&c.coordinate, &payload, &pending.page.cursor_before)? } else { kis_pages::parse_task_rows(&c.coordinate.task(), &payload, &pending.page.cursor_before)
            .context("page row parsing failed")? };
        let candles = if spec.badrow_policy.is_none() && exceptions.active() {
            exceptions.filter(&raw, candles, pending, page_no).context("row exception matching failed")?
        } else { candles };
        let violations = crate::candle_integrity::violations(&candles);
        if let Some(first) = violations.first() {
            // Page number, kind and date only; never the row's prices.
            let date = chrono::DateTime::from_timestamp(first.row.ts, 0)
                .map_or_else(|| first.row.ts.to_string(), |d| d.format("%Y-%m-%d").to_string());
            anyhow::bail!(
                "candidate integrity failed: page={page_no} kind={:?} date={date} violations={}",
                first.kind,
                violations.len()
            );
        }
        let mut provider = pending.provider.clone();
        provider.raw_response = String::from_utf8(raw).context("page response encoding failed")?;
        let attributed = crate::candle_provenance::attribute_with_calendar(
            root,
            canonical_root.to_str().context("canonical root encoding")?,
            &c.coordinate.path(),
            &candles,
            &c.coordinate.period,
            vec![provider],
        ).context("candidate row attribution failed")?;
        for row in attributed {
            if let Some(previous) = rows.get(&row.candle.ts) {
                ensure!(previous.candle == row.candle, "conflicting page overlap");
            } else {
                rows.insert(row.candle.ts, row);
            }
        }
    }
    ensure!(
        serde_json::to_value(c.cursor.as_ref().context("missing cursor")?)
            .context("range completion encoding failed")? == expected_cursor,
        "unproved range completion"
    );
    if spec.badrow_policy.is_some() {
        let original=parse_csv(&read_fixed(run,c.original_ref.as_deref().context("original reference missing")?,c.original_sha256.as_deref().context("original hash missing")?)?)?;
        for old in original.into_iter().filter(|old|!rows.contains_key(&old.candle.ts) && bad_labels.contains(&old.candle.ts)).collect::<Vec<_>>() {
            ensure!(old.source==c.coordinate.source() && old.price_basis==c.coordinate.basis() && !old.proof_id.is_empty(),"existing_row_protected");
            crate::candle_provenance::verify(canonical_root.to_str().context("canonical root encoding")?,&c.coordinate.path(),std::slice::from_ref(&old))?;
            if c.coordinate.venue=="krx" {
                crate::candle_wal::krx_finality::require_backtest_final(canonical_root.to_str().context("canonical root encoding")?,&c.coordinate.path(),&c.coordinate.period,std::slice::from_ref(&old)).map_err(|_|anyhow::anyhow!("existing_row_protected"))?;
            }
            copy_row_proofs(canonical_root,run,&c.coordinate.path(),std::slice::from_ref(&old))?;
            rows.insert(old.candle.ts,old);
        }
    }
    let rows: Vec<_> = rows.into_values().collect();
    crate::candle_provenance::verify(root, &c.coordinate.path(), &rows)
        .context("candidate row proof verification failed")?;
    let applied = exceptions.finish(spec.badrow_policy.is_none() && c.cursor.as_ref().is_some_and(|c| c.termination == Some(Termination::RangeComplete)))
        .context("row exception completion failed")?;
    Ok((rows, applied))
}

fn finish_coordinate(run: &Path, canonical_root: &Path, index: usize, c: &mut Candidate, spec: &RunSpec) -> Result<()> {
    if c.termination == PERMANENT_PAGE_FETCH_FAILED {
        return Ok(());
    }
    c.row_exceptions_applied.clear();
    let original = (|| -> Result<Vec<Row>> {
        let rows = parse_csv(&read_fixed(
            run,
            c.original_ref
                .as_deref()
                .context("original reference missing")?,
            c.original_sha256
                .as_deref()
                .context("original hash missing")?,
        )?)?;
        summarize(&rows, &c.coordinate.period)?;
        Ok(rows)
    })();
    let old = match original {
        Ok(rows) => rows,
        Err(_) => {
            c.comparison.eligible = false;
            c.comparison.reasons = vec!["original_read_or_integrity_failed".into()];
            return Ok(());
        }
    };
    let (rows, applied) = candidate_rows(run, canonical_root, c, spec)?;
    if spec.badrow_policy.is_some() {
        let security_key = c.coordinate.security_key();
        let doc=crate::provider_bad_rows::load(canonical_root.to_str().context("root encoding")?)?;
        let responses=c.pages.iter().map(|p|p.page.response_hash.as_str()).collect::<std::collections::BTreeSet<_>>();
        c.provider_bad_rows=doc.items.values().filter(|i|i.observation.market==c.coordinate.market() && i.observation.venue==c.coordinate.venue && i.observation.symbol==c.coordinate.code && i.observation.period==c.coordinate.period && responses.contains(i.observation.response_sha256.as_str()) && (security_key.is_none() || i.observation.security_key.as_deref()==security_key.as_deref())).map(|i|i.id.clone()).collect();
    }
    c.row_exceptions_applied = applied;
    let complete = c
        .cursor
        .as_ref()
        .is_some_and(|cursor| cursor.termination == Some(Termination::RangeComplete));
    c.comparison = policy_comparison(canonical_root,c,&old,&rows,complete,spec)
        .context("candidate comparison failed")?;
    if c.termination != "range_complete" {
        c.comparison.eligible = false;
        c.comparison.reasons.push(c.termination.clone());
    }
    // Seal even an ineligible completed candidate for inspection. Incomplete
    // candidates remain reproducible from immutable page proofs, not mutable CSVs.
    if complete {
        let bytes = rows.iter().map(Row::encode).collect::<String>();
        let hash = sha(bytes.as_bytes());
        if let Some(fixed) = &c.candidate_sha256 {
            ensure!(fixed == &hash, "sealed candidate changed");
        }
        let relative = format!("candidates/{index}.csv");
        crate::candle_provenance::immutable(&run.join(&relative), &bytes).map_err(|e| {
            let message = e.to_string();
            let safe = if message == "immutable evidence collision"
                || message.starts_with("immutable evidence collision: ")
            {
                "candidate seal failed: immutable evidence collision"
            } else {
                "candidate seal write failed"
            };
            e.context(safe)
        })?;
        c.candidate_ref = Some(relative);
        c.candidate_sha256 = Some(hash);
    }
    Ok(())
}

fn provider_gap_buckets(root:&Path,c:&Candidate)->Result<std::collections::BTreeSet<String>> {
    if c.provider_bad_rows.is_empty() {return Ok(Default::default());}
    let root=root.to_str().context("root encoding")?;
    let security_key = c.coordinate.security_key();
    let gaps=crate::provider_bad_rows::ingestion::gaps_with_key(root,c.coordinate.market(),&c.coordinate.venue,&c.coordinate.code,&c.coordinate.period,None,security_key.as_deref())?;
    let doc=crate::provider_bad_rows::load(root)?;
    gaps.item_ids.iter().filter(|id|c.provider_bad_rows.contains(id)).filter_map(|id|doc.items.get(id))
        .filter_map(|i|crate::provider_bad_rows::bucket(&i.observation).transpose()).collect()
}
fn policy_comparison(root:&Path,c:&Candidate,old:&[Row],new:&[Row],complete:bool,spec:&RunSpec)->Result<Comparison> {
    let mut comparison=compare(&c.coordinate,old,new,complete)?;
    if spec.badrow_policy.is_some() {
        let target=NaiveDate::parse_from_str(&c.coordinate.target,"%Y%m%d")?.to_string();
        if provider_gap_buckets(root,c)?.contains(&update_bucket_id(&target,&c.coordinate.period)) {
            comparison.reasons.retain(|r|r!="last_confirmed_bucket_missing");
            comparison.eligible=comparison.reasons.is_empty();
        }
    }
    Ok(comparison)
}

fn comparison_table(manifest: &Manifest) -> String {
    let mut text = String::from("좌표\t기존/후보 출처별 행 수\t첫/끝 날짜·버킷\t빠진/새 버킷 수\t겹침 OHLCV 차이 요약\t교체 적격 여부·사유\tcalls/termination\t백업 해시\tWAL tx/투영\t상태 정산 결과\n");
    for c in &manifest.candidates {
        let v = &c.comparison;
        // JSON string encoding keeps even rejected identifiers on one TSV line.
        let fields = [
            json!([c.coordinate.venue, c.coordinate.period, c.coordinate.code]),
            json!([v.original.rows_by_source, v.candidate.rows_by_source]),
            json!([v.original, v.candidate]),
            json!([v.missing_buckets.len(), v.new_buckets.len()]),
            json!({"overlap":v.overlap_count,"max_abs_ohlcv_delta":v.max_abs_ohlcv_delta,"samples":v.samples}),
            json!({"eligible":v.eligible,"reasons":v.reasons}),
            json!({"calls":c.calls,"remaining":c.remaining_calls,"termination":c.termination}),
            json!(v.backup_hash),
            json!(v.wal_tx_projection),
            json!(v.settlement),
        ];
        text.push_str(
            &fields
                .iter()
                .map(Value::to_string)
                .collect::<Vec<_>>()
                .join("\t"),
        );
        text.push('\n');
    }
    text
}

/// Start explicitly or resume exactly this run; never auto-create a replacement ID.
/// Caller must serialize different processes and supply the requested target.
/// The existing process-local file lock serializes calls within the core process.
/// Explicit reimport validates identity independently of automatic selection.
fn require_targets(canonical_root: &Path, coordinates: &[Coordinate]) -> Result<()> {
    let root = canonical_root.to_string_lossy();
    // 지원하지 않는 좌표는 원래대로 실패로 남고(원본 보존) 호출하지 않으므로 여기서 거르지 않는다.
    for c in coordinates.iter().filter(|c| c.venue != "index/krx" && c.supported()) {
        let admission = crate::collection_targets::equity_admission(
            &root,
            if c.is_us() { crate::collection_targets::Market::Us } else { crate::collection_targets::Market::Kr },
            &c.code,
        );
        if let Some(refusal) = admission.refusal() {
            anyhow::bail!("reimport refused: {refusal}: {}", c.path());
        }
    }
    Ok(())
}

pub(crate) async fn collect(staging_parent: &Path, canonical_root: &Path, gateway_url: &str, spec: &RunSpec) -> Result<Manifest> {
    require_daily(&spec.coordinates)?;
    require_targets(canonical_root, &spec.coordinates)?;
    let ls = if spec.coordinates.iter().any(Coordinate::is_us) {
        Some(
            crate::ls_rest::LsAuth::from_env(
                crate::net_egress::ipv4_client_builder()
                    .build()
                    .context("LS ingestion HTTP client")?,
            )
            .context("LS ingestion principal unavailable")?,
        )
    } else { None };
    collect_sources(staging_parent, canonical_root, gateway_url, spec, ls.as_ref()).await
}

/// Same U10 engine with the caller-owned LS principal (automatic queue reuse).
pub(crate) async fn collect_with_ls(
    staging_parent: &Path,
    canonical_root: &Path,
    gateway_url: &str,
    spec: &RunSpec,
    ls: Option<&crate::ls_rest::LsAuth>,
) -> Result<Manifest> {
    require_daily(&spec.coordinates)?;
    require_targets(canonical_root, &spec.coordinates)?;
    collect_sources(staging_parent, canonical_root, gateway_url, spec, ls).await
}

// Private engine retained for historical artifact/recovery regression fixtures.
#[cfg(test)]
async fn collect_inner(
    staging_parent: &Path,
    canonical_root: &Path,
    gateway_url: &str,
    spec: &RunSpec,
) -> Result<Manifest> {
    collect_sources(staging_parent, canonical_root, gateway_url, spec, None).await
}

async fn collect_sources(staging_parent: &Path, canonical_root: &Path, gateway_url: &str, spec: &RunSpec, ls: Option<&crate::ls_rest::LsAuth>) -> Result<Manifest> {
    ensure!(
        operator::valid_id(&spec.run_id),
        "invalid run ID"
    );
    ensure!(
        !spec.code_version.is_empty() && !spec.coordinates.is_empty(),
        "missing fixed run inputs"
    );
    row_exceptions::pinned(spec)?;
    let parent = staging_parent.canonicalize()?;
    let canonical = canonical_root.canonicalize()?;
    ensure!(
        !parent.starts_with(&canonical) && !canonical.starts_with(&parent),
        "staging must be disjoint from canonical root"
    );
    let run = parent.join(&spec.run_id);
    let lock = crate::backfill_util::file_lock(&run.join("manifest.json"));
    let _guard = lock.lock().await;
    let mut manifest = if run.exists() {
        ensure!(
            !std::fs::symlink_metadata(&run)?.file_type().is_symlink(),
            "run is a symlink"
        );
        let m: Manifest = serde_json::from_slice(&std::fs::read(run.join("manifest.json"))?)?;
        ensure!(
            m.schema_version == FORMAT_VERSION
                && m.normalization_version == normalization(spec)
                && m.candidates.len() == spec.coordinates.len()
                && m.candidates
                    .iter()
                    .zip(&spec.coordinates)
                    .all(|(c, expected)| c.coordinate == *expected
                        && c.calls <= COORDINATE_CAP
                        && c.remaining_calls == COORDINATE_CAP - c.calls)
                && m.spec == *spec
                && m.spec_sha256 == sha(&serde_json::to_vec(spec)?)
                && m.canonical_root == canonical.to_string_lossy()
                && m.fid_org_adj_prc == "0"
                && m.coordinate_cap == COORDINATE_CAP
                && m.execution_cap == EXECUTION_CAP,
            "immutable run inputs changed"
        );
        ensure!(
            m.calls == m.candidates.iter().map(|c| u64::from(c.calls)).sum::<u64>()
                && m.calls <= EXECUTION_CAP
                && m.remaining_calls == EXECUTION_CAP - m.calls,
            "inconsistent persisted budget"
        );
        m
    } else {
        std::fs::create_dir(&run)?;
        crate::backfill_util::sync_parent(&run)?;
        initialize(&run, &canonical, spec)?
    };
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(300);
    for i in 0..manifest.candidates.len() {
        operator::check_stop(&run)?;
        if manifest.candidates[i].original_ref.is_none()
            || manifest.candidates[i].termination == PERMANENT_PAGE_FETCH_FAILED
        {
            continue;
        }
        loop {
            operator::check_stop(&run)?;
            let c = &manifest.candidates[i];
            let cursor = c.cursor.as_ref().context("missing cursor")?.clone();
            if cursor.termination == Some(Termination::RangeComplete) {
                break;
            }
            if cursor.termination == Some(Termination::NoProgress) {
                break;
            }
            if c.pending.is_none() {
                if c.calls >= COORDINATE_CAP || manifest.calls >= EXECUTION_CAP {
                    manifest.candidates[i].termination = "cap_reached".into();
                    break;
                }
                if std::time::Instant::now() >= deadline {
                    manifest.candidates[i].termination = "runtime_window_elapsed".into();
                    break;
                }
                let c = &mut manifest.candidates[i];
                c.calls += 1;
                c.remaining_calls = COORDINATE_CAP - c.calls;
                c.termination = "send_reserved".into();
                manifest.calls += 1;
                manifest.remaining_calls = EXECUTION_CAP - manifest.calls;
                save(&run, &manifest)?; // No send before durable reservation, no refunds.
                let task = manifest.candidates[i].coordinate.task();
                let coordinate = &manifest.candidates[i].coordinate;
                let response = if coordinate.is_us() {
                    ls_pages::request(ls.context("LS ingestion principal unavailable")?, canonical_root, coordinate, &cursor, manifest.candidates[i].pages.last()).await
                } else { kis_pages::request_page(gateway_url, &task, &cursor, None, true).await };
                let (status, envelope) = match response {
                    Ok((status, envelope)) => match if coordinate.is_us() { Ok(envelope) } else { public_envelope(&task, &cursor, &envelope) } {
                        Ok(envelope) => (status, envelope),
                        Err(_) => {
                            manifest.candidates[i].termination = "request_contract_failed".into();
                            break;
                        }
                    },
                    Err(error) => {
                        let failure = error.downcast_ref::<kis_pages::PageFetchFailure>()
                            .cloned().unwrap_or_else(|| kis_pages::PageFetchFailure::new("request_contract", None, None, None));
                        let failure = serde_json::to_value(failure)?;
                        let observed_at = chrono::Utc::now().to_rfc3339();
                        let c = &manifest.candidates[i];
                        let evidence = json!({"run_id":spec.run_id,"spec_sha256":manifest.spec_sha256,
                            "coordinate_index":i,"coordinate":c.coordinate,"reservation":c.calls,
                            "cursor":cursor,"observed_at":observed_at,
                            "failure":failure});
                        crate::candle_provenance::immutable(
                            &run.join(format!("failures/{i}-{}.json", c.calls)),
                            &serde_json::to_string(&evidence)?,
                        )?;
                        let c = &mut manifest.candidates[i];
                        let safe_code = safe_failure_code(&failure);
                        c.consecutive_page_fetch_failures += 1;
                        c.last_page_failure_class = Some(safe_code.clone());
                        c.last_page_failure_at = Some(observed_at);
                        c.termination = "page_fetch_failed".into();
                        if c.consecutive_page_fetch_failures >= PAGE_FETCH_FAILURE_LIMIT {
                            c.termination = PERMANENT_PAGE_FETCH_FAILED.into();
                            c.comparison.eligible = false;
                            c.comparison.reasons = vec![PERMANENT_PAGE_FETCH_FAILED.into()];
                            c.failure_detail = Some(format!("{PERMANENT_PAGE_FETCH_FAILED}: {safe_code}"));
                        }
                        break;
                    }
                };
                let bytes = serde_json::to_string(&envelope)?;
                let relative = format!("responses/{i}-{}.json", manifest.candidates[i].calls);
                crate::candle_provenance::immutable(&run.join(&relative), &bytes)?;
                manifest.candidates[i].pending = Some(ResponseRef {
                    path: relative,
                    sha256: sha(bytes.as_bytes()),
                    http_status: status,
                });
                save(&run, &manifest)?;
            }
            let c = &manifest.candidates[i];
            let response = c.pending.as_ref().unwrap();
            let envelope: Value =
                serde_json::from_slice(&read_fixed(&run, &response.path, &response.sha256)?)?;
            let pending = (|| -> Result<Pending> {
                if c.coordinate.is_us() { return ls_pages::prepare(&run, &c.coordinate, &cursor, &envelope, c.pages.last()); }
                let raw: Value = serde_json::from_str(
                    envelope["raw_response"].as_str().context("missing raw")?,
                )?;
                let mut dates = std::collections::BTreeSet::new();
                for row in raw["output2"].as_array().context("missing output2")?.iter().filter(|_|spec.badrow_policy.is_none()) {
                    ensure!(
                        dates.insert(row["stck_bsop_date"].as_str().context("missing date")?),
                        "duplicate raw date"
                    );
                }
                kis_pages::prepare_page_inner(
                    run.to_str().context("non-UTF8 staging")?,
                    &c.coordinate.task(),
                    &cursor,
                    response.http_status,
                    &envelope,
                    spec.badrow_policy.as_ref().map(|_|canonical_root.to_str().context("canonical root encoding")).transpose()?,
                )
            })();
            match pending {
                Ok(page) => {
                    let c = &mut manifest.candidates[i];
                    c.cursor = Some(page.page.cursor_after.clone());
                    c.termination = match c.cursor.as_ref().unwrap().termination {
                        Some(Termination::RangeComplete) => "range_complete",
                        Some(Termination::NoProgress) => "no_progress",
                        _ => "collecting",
                    }
                    .into();
                    c.last_successful_call = Some(c.calls);
                    c.consecutive_page_fetch_failures = 0;
                    c.last_page_failure_class = None;
                    c.last_page_failure_at = None;
                    c.pages.push(page);
                    c.pending = None;
                    save(&run, &manifest)?;
                }
                Err(_) => {
                    manifest.candidates[i].termination = "page_parse_or_proof_failed".into();
                    break;
                }
            }
        }
        let c = &mut manifest.candidates[i];
        if let Err(e) = finish_coordinate(&run, canonical_root, i, c, spec) {
            // finish_coordinate supplies safe outer messages; do not format its error chain.
            c.failure_detail = Some(e.to_string().chars().take(512).collect());
            c.comparison.eligible = false;
            c.comparison.reasons = vec!["candidate_integrity_or_proof_failed".into()];
        }
        save(&run, &manifest)?;
    }
    crate::backfill_util::write_atomic(&run.join("comparison.tsv"), &comparison_table(&manifest))?;
    Ok(manifest)
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct ApplyReceipt {
    pub run_id: String,
    pub coordinate: Coordinate,
    pub manifest_sha256: String,
    pub original_sha256: Option<String>,
    pub candidate_sha256: Option<String>,
    pub backup_ref: Option<String>,
    pub backup_sha256: Option<String>,
    pub wal_tx: Option<String>,
    /// applied / recovery_required / recheck_required / ineligible.
    pub projection: String,
    pub error: Option<String>,
}

/// Copy the original proof graph without changing any reference or removing the
/// canonical proofs. The destination has the same relative evidence layout.
fn copy_row_proofs(from: &Path, to: &Path, coordinate: &str, rows: &[Row]) -> Result<()> {
    crate::candle_provenance::verify(
        from.to_str().context("non-UTF8 proof root")?,
        coordinate,
        rows,
    )?;
    let ids = rows
        .iter()
        .filter(|r| r.source != "legacy_unattributed")
        .map(|r| &r.proof_id)
        .collect::<std::collections::BTreeSet<_>>();
    for id in ids {
        let relative = format!("candle-ingestion/row-proofs/{id}.json");
        let bytes = read_fixed(from, &relative, id)?;
        let proof: crate::candle_provenance::Proof = serde_json::from_slice(&bytes)?;
        for provider in proof.provider_proofs {
            let raw = read_fixed(from, &provider.raw_response_ref, &provider.response_hash)?;
            crate::candle_provenance::immutable(
                &to.join(&provider.raw_response_ref),
                std::str::from_utf8(&raw)?,
            )?;
        }
        crate::candle_provenance::immutable(&to.join(relative), std::str::from_utf8(&bytes)?)?;
    }
    Ok(())
}

/// F2 internal coordinate entry point. Caller owns maintenance admission: every
/// other writer using this root must be stopped and drained, and the target
/// bucket must be closed. No broker calls, operator admission or state settlement.
/// An existing attempt is handed to F3 for WAL recovery/reconciliation, never
/// silently re-applied. Backups and attempts are never overwritten or deleted.
pub(crate) async fn apply_coordinate(staging_parent: &Path, canonical_root: &Path, spec: &RunSpec, index: usize) -> Result<ApplyReceipt> {
    require_daily(&spec.coordinates)?;
    require_targets(canonical_root, spec.coordinates.get(index).map(std::slice::from_ref).unwrap_or_default())?;
    apply_coordinate_inner(staging_parent, canonical_root, spec, index).await
}

// Private engine retained for historical artifact/recovery regression fixtures.
async fn apply_coordinate_inner(
    staging_parent: &Path,
    canonical_root: &Path,
    spec: &RunSpec,
    index: usize,
) -> Result<ApplyReceipt> {
    ensure!(
        operator::valid_id(&spec.run_id),
        "invalid run ID"
    );
    row_exceptions::pinned(spec)?;
    let parent = staging_parent.canonicalize()?;
    let root = canonical_root.canonicalize()?;
    ensure!(
        !parent.starts_with(&root) && !root.starts_with(&parent),
        "staging must be disjoint from canonical root"
    );
    let run = parent.join(&spec.run_id);
    ensure!(
        !std::fs::symlink_metadata(&run)?.file_type().is_symlink(),
        "run is a symlink"
    );
    let run_lock = crate::backfill_util::file_lock(&run.join("manifest.json"));
    let _run_guard = run_lock.lock().await;
    let manifest_bytes = std::fs::read(run.join("manifest.json"))?;
    let m: Manifest = serde_json::from_slice(&manifest_bytes)?;
    ensure!(
        m.schema_version == FORMAT_VERSION
            && m.normalization_version == normalization(spec)
            && m.spec == *spec
            && m.spec_sha256 == sha(&serde_json::to_vec(spec)?)
            && m.canonical_root == root.to_string_lossy()
            && m.fid_org_adj_prc == "0"
            && m.candidates.len() == spec.coordinates.len(),
        "immutable run inputs changed"
    );
    let c = m
        .candidates
        .get(index)
        .context("coordinate index missing")?;
    ensure!(
        spec.coordinates.get(index) == Some(&c.coordinate),
        "coordinate changed"
    );
    let mut receipt = ApplyReceipt {
        run_id: spec.run_id.clone(),
        coordinate: c.coordinate.clone(),
        manifest_sha256: sha(&manifest_bytes),
        original_sha256: c.original_sha256.clone(),
        candidate_sha256: c.candidate_sha256.clone(),
        backup_ref: None,
        backup_sha256: None,
        wal_tx: None,
        projection: "ineligible".into(),
        error: None,
    };
    if !c.comparison.eligible {
        return Ok(receipt);
    }
    let root_str = root.to_str().context("non-UTF8 canonical root")?;
    // Match normal writer ordering: generation admission -> canonical CSV lock.
    let permit = crate::series_ledger_store::runtime_write(root_str)?;
    let path = root.join(c.coordinate.path());
    let lock = crate::backfill_util::file_lock(&path);
    let _guard = lock.lock().await;
    let checked = (|| -> Result<(Vec<u8>, Vec<Row>, Vec<Row>)> {
        if let Some(policy)=&spec.badrow_policy {
            policy.check_coordinate(canonical_root.to_str().context("root encoding")?,&c.coordinate.venue,&c.coordinate.code,&c.coordinate.period)?;
        }
        ensure!(
            c.coordinate.supported()
                && !(c.coordinate.venue == "unified" && c.coordinate.period != "D"),
            "unsupported coordinate"
        );
        ensure!(crate::candle_wal::readable(&path), "original quarantined");
        let old = std::fs::read(&path)?;
        ensure!(
            Some(sha(&old)) == c.original_sha256,
            "original hash changed"
        );
        ensure!(
            read_fixed(
                &run,
                c.original_ref.as_deref().context("original missing")?,
                c.original_sha256
                    .as_deref()
                    .context("original hash missing")?
            )? == old,
            "original artifact changed"
        );
        let old_rows = parse_csv(&old)?;
        crate::candle_provenance::verify(root_str, &c.coordinate.path(), &old_rows)?;
        let fixed = read_fixed(
            &run,
            c.candidate_ref.as_deref().context("candidate missing")?,
            c.candidate_sha256
                .as_deref()
                .context("candidate hash missing")?,
        )?;
        for page in c.pages.iter().filter(|_| !c.coordinate.is_us()) {
            public_envelope(
                &c.coordinate.task(),
                &page.page.cursor_before,
                &json!({"request":page.page.request["gateway_request"]}),
            )?;
        }
        let (rows, applied) = candidate_rows(&run, canonical_root, c, spec)?;
        ensure!(applied == c.row_exceptions_applied, "row exception replay evidence changed");
        ensure!(
            rows.iter().map(Row::encode).collect::<String>().as_bytes() == fixed,
            "candidate proof image changed"
        );
        let complete = c.termination == "range_complete"
            && c.pending.is_none()
            && c.cursor
                .as_ref()
                .is_some_and(|v| v.termination == Some(Termination::RangeComplete));
        ensure!(
            policy_comparison(canonical_root,c,&old_rows,&rows,complete,spec)?.eligible,
            "range no longer eligible"
        );
        ensure!(
            rows.iter()
                .all(|r| r.source == c.coordinate.source() && r.price_basis == c.coordinate.basis()),
            "candidate source/basis changed"
        );
        Ok((old, old_rows, rows))
    })();
    let (old, old_rows, rows) = match checked {
        Ok(checked) => checked,
        Err(error) => {
            receipt.projection = "recheck_required".into();
            receipt.error = Some(error.to_string());
            crate::candle_provenance::immutable(
                &run.join(format!(
                    "rechecks/{index}-{}.json",
                    crate::candle_wal::tx_id()
                )),
                &serde_json::to_string_pretty(&receipt)?,
            )?;
            return Ok(receipt);
        }
    };
    let attempt = run.join(format!("applications/{index}"));
    if let Some(policy)=&spec.badrow_policy {policy.check_coordinate(canonical_root.to_str().context("root encoding")?,&c.coordinate.venue,&c.coordinate.code,&c.coordinate.period)?;}
    crate::candle_wal::create_parent(&attempt)?;
    ensure!(
        attempt.parent().unwrap().canonicalize()? == run.join("applications"),
        "backup directory must stay below run root"
    );
    std::fs::create_dir(&attempt)
        .context("existing apply attempt requires reconciliation; backup is never overwritten")?;
    crate::backfill_util::sync_parent(&attempt)?;
    let backup = attempt.join("canonical.csv");
    // create-new copy, not move; no WAL or canonical-root mutation before the
    // complete backup (including original proofs) has been synced and checked.
    use std::io::Write;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&backup)?;
    file.write_all(&old)?;
    file.sync_all()?;
    crate::backfill_util::sync_parent(&backup)?;
    ensure!(
        sha(&std::fs::read(&backup)?) == sha(&old),
        "backup hash mismatch"
    );
    copy_row_proofs(&root, &attempt, &c.coordinate.path(), &old_rows)?;
    receipt.backup_ref = Some(format!("applications/{index}/canonical.csv"));
    receipt.backup_sha256 = Some(sha(&old));
    receipt.projection = "recovery_required".into();
    let receipt_path = attempt.join("receipt.json");
    crate::backfill_util::write_atomic(&receipt_path, &serde_json::to_string_pretty(&receipt)?)?;
    // Preserve the exact candidate proof IDs and page provenance in the root
    // consumed by WAL verification. No re-attribution across pages.
    copy_row_proofs(&run, &root, &c.coordinate.path(), &rows)?;
    // Only this validated reimport opts into replacement projection/recovery.
    let mut image = crate::candle_wal::write_admission::WriteInput::from(rows);
    image.replace_image = true;
    let policy_guard=if let Some(policy)=&spec.badrow_policy {
        match policy.lock_coordinate(root_str,&c.coordinate.venue,&c.coordinate.code,&c.coordinate.period) {
            Ok(guard)=>Some(guard),
            Err(error)=>{receipt.projection="recheck_required".into();receipt.error=Some(error.to_string());crate::backfill_util::write_atomic(&receipt_path,&serde_json::to_string_pretty(&receipt)?)?;return Ok(receipt);}
        }
    } else {None};
    let result = crate::candle_wal::merge_runtime(
        &permit,
        root_str,
        &path,
        image,
        &c.coordinate.period,
        crate::candle_wal::MergeMode::Replace,
    );
    drop(policy_guard);
    let binding = crate::candle_wal::replacement_receipt(
        root_str,
        &c.coordinate.path(),
        receipt.original_sha256.as_deref().unwrap(),
        receipt.candidate_sha256.as_deref().unwrap(),
    );
    match binding {
        Ok(Some((tx, applied))) => {
            receipt.wal_tx = Some(tx);
            if result.is_ok()
                && applied
                && Some(sha(&std::fs::read(&path)?)) == receipt.candidate_sha256
            {
                receipt.projection = "applied".into();
            }
        }
        Ok(None) => {}
        Err(error) => receipt.error = Some(error.to_string()),
    }
    if let Err(error) = result {
        receipt.error = Some(format!("{error:#}"));
    }
    crate::backfill_util::write_atomic(&receipt_path, &serde_json::to_string_pretty(&receipt)?)?;
    if receipt.projection=="applied" && spec.badrow_policy.is_some() {
        for pending in c.pages.iter().filter(|p|p.provider.provider_code!="IGW40011") {
            let mut proof=pending.provider.clone();
            proof.raw_response=String::from_utf8(read_fixed(&run,&proof.raw_response_ref,&proof.response_hash)?).context("raw response encoding")?;
            let at=chrono::DateTime::parse_from_rfc3339(&proof.response_at)?.with_timezone(&chrono::Utc);
            let security_key = c.coordinate.security_key();
            let page=crate::provider_bad_rows::ingestion::classify_with_key(root_str,"kis-reimport",
                &crate::provider_bad_rows::ingestion::Coordinate{market:c.coordinate.market(),venue:&c.coordinate.venue,session:if c.coordinate.is_us() { "regular" } else { kis_market_code(&c.coordinate.venue) },symbol:&c.coordinate.code,period:&c.coordinate.period},
                security_key.as_deref(),
                &mut proof,Some(if c.coordinate.is_us() {(pending.page.cursor_before.start,pending.page.cursor_before.end)} else {(pending.page.cursor_before.window_start,pending.page.cursor_before.inner_end)}),|ts|Ok(Some(if c.coordinate.period=="1m" {ts-60} else {ts})),at,true)?;
            crate::provider_bad_rows::settlement::normal_stored(root_str,&page.labels,&spec.run_id,&c.coordinate.period,chrono::Utc::now())?;
        }
    }
    Ok(receipt)
}

#[cfg(test)]
mod tests;
