//! F3 operator adapter and restart-only settlement. Internal HTTP inherits the
//! core private-network boundary; public authentication/challenges live in Go.
//! No broker call occurs in apply or recovery. Immutable intent precedes WAL.
use super::*;
use crate::candle_ingestion_fetch::{index_bucket_start};
use crate::candle_store::{self as store, collection_gate, parallel_update};
use crate::state::EngineState;
use axum::{
    extract::{Path as HttpPath, Query, State},
    http::StatusCode,
    Json,
};
use std::{path::PathBuf, sync::Arc};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Request {
    intent_json: String,
    scope_ref: String,
    operation_digest: String,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Intent {
    run_id: String,
    artifact_sha256: String,
    coordinates: Vec<Coordinate>,
    #[serde(default)]
    reason: String,
}
pub(crate) fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && !matches!(
            id,
            "period-reset"
                | "status"
                | "inspect"
                | "apply"
                | "acknowledge"
                | "confirm-release"
                | "cleanup"
                | "stop"
        )
        && id.len() <= 128
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}
// Durable cooperative stop: finish the current page/coordinate, never tear a WAL operation.
pub(crate) fn check_stop(run: &Path) -> Result<()> {
    ensure!(!run.join("stop-request.json").try_exists()?, "operator_stop_requested");
    Ok(())
}
pub(crate) fn request_stop(run: &Path) -> Result<Value> {
    write(&run.join("stop-request.json"), &json!({"requested":true}))?;
    Ok(json!({"stop_requested":true}))
}
pub(crate) fn clear_stop(run: &Path) -> Result<()> {
    let path = run.join("stop-request.json");
    if path.try_exists()? { std::fs::remove_file(&path)?; crate::backfill_util::sync_parent(&path)?; }
    Ok(())
}
fn digest(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
pub(crate) fn parent(root: &Path) -> Result<PathBuf> {
    let root = root.canonicalize()?;
    let name = root
        .file_name()
        .context("root has no name")?
        .to_str()
        .context("root encoding")?;
    Ok(root.with_file_name(format!("{name}-kis-reimport")))
}
fn write(path: &Path, value: &impl Serialize) -> Result<()> {
    crate::backfill_util::write_atomic(path, &serde_json::to_string_pretty(value)?)
}
fn read<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T> {
    Ok(serde_json::from_slice(&std::fs::read(path)?)?)
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct ManifestFileStamp {
    len: u64,
    modified: Option<u128>,
    #[cfg(unix)]
    inode: (u64, u64),
}

fn manifest_file_stamp(path: &Path) -> Option<ManifestFileStamp> {
    #[cfg(unix)]
    use std::os::unix::fs::MetadataExt;
    let metadata = std::fs::metadata(path).ok()?;
    let modified = metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_nanos());
    Some(ManifestFileStamp {
        len: metadata.len(),
        modified,
        #[cfg(unix)]
        inode: (metadata.dev(), metadata.ino()),
    })
}

#[derive(Clone)]
struct HeaderSummary {
    spec: RunSpec,
    calls: u64,
    remaining_calls: u64,
    eligible: usize,
    inspected: usize,
    failures: Vec<Value>,
    permanent_failures: usize,
    artifact_sha256: String,
}

const MANIFEST_HEADER_CACHE_CAPACITY: usize = 512;
type ManifestHeaderKey = (PathBuf, ManifestFileStamp);
static MANIFEST_HEADER_CACHE: std::sync::LazyLock<
    std::sync::Mutex<std::collections::HashMap<ManifestHeaderKey, HeaderSummary>>,
> = std::sync::LazyLock::new(|| std::sync::Mutex::new(std::collections::HashMap::new()));

#[cfg(test)]
pub(super) fn manifest_header_cache_len() -> usize {
    MANIFEST_HEADER_CACHE
        .lock()
        .map(|cache| cache.len())
        .unwrap_or(0)
}

/// Manifest files are immutable per run; cache only the lightweight status
/// header fields keyed by file stamp instead of re-reading 6 MiB of candidates
/// on every `reimport/status` poll.
fn manifest_header(run: &Path) -> Result<Option<HeaderSummary>> {
    let path = run.join("manifest.json");
    if !path.exists() {
        return Ok(None);
    }
    let stamp = manifest_file_stamp(&path);
    if let Some(stamp) = &stamp {
        let key = (path.clone(), stamp.clone());
        if let Some(hit) = MANIFEST_HEADER_CACHE
            .lock()
            .ok()
            .and_then(|cache| cache.get(&key).cloned())
        {
            return Ok(Some(hit));
        }
    }
    #[derive(Deserialize)]
    struct CandidateStatus {
        comparison: EligibilityWithReasons,
        coordinate: Coordinate,
        #[serde(default)]
        failure_detail: Option<String>,
        #[serde(default)]
        termination: String,
        #[serde(default)]
        last_page_failure_class: Option<String>,
    }
    #[derive(Deserialize)]
    struct EligibilityWithReasons {
        eligible: bool,
        #[serde(default)]
        reasons: Vec<String>,
    }
    #[derive(Deserialize)]
    struct Header {
        spec: RunSpec,
        calls: u64,
        remaining_calls: u64,
        candidates: Vec<CandidateStatus>,
    }
    let bytes = std::fs::read(&path)?;
    let h: Header = serde_json::from_slice(&bytes)?;
    let mut permanent_failures = 0;
    let failures: Vec<_> = h
        .candidates
        .iter()
        .filter_map(|c| {
            let permanent = c.termination == PERMANENT_PAGE_FETCH_FAILED;
            permanent_failures += usize::from(permanent);
            let reason = public_failure_reason(
                c.failure_detail.as_deref(),
                &c.comparison.reasons,
                c.last_page_failure_class.as_deref(),
            )?;
            let mut failure = json!({"coordinate": c.coordinate, "reason": reason});
            if permanent {
                failure["permanent_failure"] = json!(true);
            }
            Some(failure)
        })
        .collect();
    let inspected = h
        .candidates
        .iter()
        .filter(|c| !c.termination.is_empty() && c.termination != "pending")
        .count();
    let summary = HeaderSummary {
        spec: h.spec,
        calls: h.calls,
        remaining_calls: h.remaining_calls,
        eligible: h.candidates.iter().filter(|c| c.comparison.eligible).count(),
        inspected,
        failures,
        permanent_failures,
        artifact_sha256: sha(&bytes),
    };
    if let Some(stamp) = stamp {
        let key = (path, stamp);
        if let Ok(mut cache) = MANIFEST_HEADER_CACHE.lock() {
            if cache.len() >= MANIFEST_HEADER_CACHE_CAPACITY && !cache.contains_key(&key) {
                cache.clear();
            }
            cache.insert(key, summary.clone());
        }
    }
    Ok(Some(summary))
}
fn manifest(run: &Path, root: &Path, expected: &str) -> Result<Manifest> {
    let bytes = std::fs::read(run.join("manifest.json"))?;
    ensure!(sha(&bytes) == expected, "artifact hash mismatch");
    let m: Manifest = serde_json::from_slice(&bytes)?;
    ensure!(
        m.canonical_root == root.to_string_lossy()
            && m.spec.run_id == run.file_name().unwrap().to_string_lossy(),
        "run ID/root mismatch"
    );
    Ok(m)
}
// Explicit requests validate the coordinate, independently of calendar closure.
pub(super) fn requested_coordinate(c: &Coordinate, _now: chrono::DateTime<chrono::Utc>) -> Result<()> {
    require_daily(std::slice::from_ref(c))?;
    ensure!(c.supported(), "unsupported coordinate");
    NaiveDate::parse_from_str(&c.target, "%Y%m%d")?;
    Ok(())
}

#[derive(Clone, Serialize, Deserialize)]
struct BasisSnapshot {
    id: String,
    revision: u64,
    task: store::UpdateTask,
    state: store::UpdateCoordinateState,
    failure: Option<store::UpdateFailure>,
    alerts: BTreeMap<String, store::UpdateAlert>,
}
#[derive(Serialize, Deserialize)]
pub(super) struct Settlement {
    manifest_sha256: String,
    campaign_id: String,
    coordinate_revision: u64,
    basis: Vec<BasisSnapshot>,
    result: String,
}
fn same(a: &impl Serialize, b: &impl Serialize) -> bool {
    serde_json::to_value(a).ok() == serde_json::to_value(b).ok()
}
pub(super) fn capture(root: &str, c: &Coordinate, hash: &str) -> Result<Settlement> {
    let p = parallel_update::load(root)?;
    let mut tasks = p.frozen_tasks.clone();
    if tasks.is_empty() && !p.frozen_work_ref.is_empty() {
        tasks = crate::candle_due::thaw_work(root, &p.frozen_work_ref)?;
    }
    let mut fallback = c.task();
    fallback.key = store::completed_key(&c.venue, &c.code, &c.period);
    tasks.push(fallback);
    let mut basis = vec![];
    for (id, state) in &p.coordinates {
        if state.venue != c.venue
            || state.symbol != c.code
            || state.timeframe != c.period
            || state.last_error_class != "basis_mismatch"
        {
            continue;
        }
        let task = tasks
            .iter()
            .find(|t| store::coordinate_id(&p, t) == *id)
            .context("basis task revision unavailable")?;
        let target = NaiveDate::parse_from_str(store::task_target_date(&p, task), "%Y-%m-%d")?;
        ensure!(
            index_bucket_start(&c.period, target)
                <= index_bucket_start(&c.period, NaiveDate::parse_from_str(&c.target, "%Y%m%d")?),
            "candidate does not cover basis target"
        );
        basis.push(BasisSnapshot {
            id: id.clone(),
            revision: parallel_update::revision(root, &p, id)?,
            task: task.clone(),
            state: state.clone(),
            failure: p.failures.get(&task.key).cloned(),
            alerts: p
                .alerts
                .iter()
                .filter(|(_, a)| a.coordinate == *id && a.error_class == "basis_mismatch")
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect(),
        });
    }
    Ok(Settlement {
        manifest_sha256: hash.into(),
        campaign_id: p.campaign_id,
        coordinate_revision: p.coordinate_revision,
        basis,
        result: "pending".into(),
    })
}

/// Strict, fail-closed verifier for a committed replacement that was later
/// superseded by legitimate subsequent WAL transactions (e.g. normal daily
/// updates advancing the CSV hash). Requires a complete, checksum-valid WAL,
/// no unsettled transaction, an unbroken hash chain from `new` to `current`,
/// and a readable canonical CSV. Anything else returns `Ok(None)` so callers
/// keep the `binding_alarm` fail-closed path.
fn verify_superseded_replacement(
    root: &Path,
    coord: &str,
    old: &str,
    new: &str,
    current: &str,
    expected_tx: Option<&str>,
) -> Result<Option<String>> {
    use std::io::ErrorKind;
    const MAGIC: &[u8; 4] = b"NCW2";
    const HEADER: usize = 40;
    const MAX_FRAME: usize = 64 * 1024 * 1024;
    #[derive(Deserialize)]
    #[serde(tag = "kind", rename_all = "SCREAMING_SNAKE_CASE")]
    enum WalRecord {
        Prepare {
            tx_id: String,
            coordinate: String,
            old_sha: Option<String>,
            new_sha: String,
            #[serde(default)]
            replace_image: bool,
        },
        Commit {
            tx_id: String,
        },
        Abort {
            tx_id: String,
        },
        Applied {
            tx_id: String,
        },
    }
    let root_str = root.to_str().context("root encoding")?;
    let wal = crate::candle_wal::wal_path(root_str, coord);
    let bytes = match std::fs::read(&wal) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    let mut at = 0usize;
    let mut records = Vec::new();
    while at < bytes.len() {
        let Some(header) = bytes.get(at..at + HEADER) else {
            return Ok(None);
        };
        if &header[..4] != MAGIC {
            return Ok(None);
        }
        let Ok(length) = <[u8; 4]>::try_from(&header[4..8]) else {
            return Ok(None);
        };
        let len = u32::from_be_bytes(length) as usize;
        if len > MAX_FRAME {
            return Ok(None);
        }
        let Some(payload) = bytes.get(at + HEADER..at + HEADER + len) else {
            return Ok(None);
        };
        let mut hashed = header[4..8].to_vec();
        hashed.extend_from_slice(payload);
        if hex::encode(&header[8..40]) != sha(&hashed) {
            return Ok(None);
        }
        let Ok(record) = serde_json::from_slice::<WalRecord>(payload) else {
            return Ok(None);
        };
        records.push(record);
        at += HEADER + len;
    }
    if at != bytes.len() || records.is_empty() {
        return Ok(None);
    }
    struct Tx {
        tx_id: String,
        coordinate: String,
        old_sha: Option<String>,
        new_sha: String,
        replace_image: bool,
        committed: bool,
        applied: bool,
        aborted: bool,
    }
    let mut txs: Vec<Tx> = Vec::new();
    let mut current_tx: Option<usize> = None;
    for record in records {
        match record {
            WalRecord::Prepare {
                tx_id,
                coordinate,
                old_sha,
                new_sha,
                replace_image,
            } => {
                if let Some(index) = current_tx {
                    let previous = &txs[index];
                    if previous.committed && !previous.applied {
                        return Ok(None);
                    }
                    if !previous.committed && !previous.aborted {
                        return Ok(None);
                    }
                }
                txs.push(Tx {
                    tx_id,
                    coordinate,
                    old_sha,
                    new_sha,
                    replace_image,
                    committed: false,
                    applied: false,
                    aborted: false,
                });
                current_tx = Some(txs.len() - 1);
            }
            WalRecord::Commit { tx_id } => {
                let Some(index) = current_tx else {
                    return Ok(None);
                };
                if txs[index].tx_id != tx_id || txs[index].committed || txs[index].aborted {
                    return Ok(None);
                }
                txs[index].committed = true;
            }
            WalRecord::Applied { tx_id } => {
                let Some(index) = current_tx else {
                    return Ok(None);
                };
                if txs[index].tx_id != tx_id
                    || !txs[index].committed
                    || txs[index].applied
                    || txs[index].aborted
                {
                    return Ok(None);
                }
                txs[index].applied = true;
            }
            WalRecord::Abort { tx_id } => {
                let Some(index) = current_tx else {
                    return Ok(None);
                };
                if txs[index].tx_id != tx_id || txs[index].committed || txs[index].aborted {
                    return Ok(None);
                }
                txs[index].aborted = true;
            }
        }
    }
    if txs.iter().any(|tx| tx.committed && !tx.applied) {
        return Ok(None);
    }
    let Some(replacement_index) = txs.iter().position(|tx| {
        tx.replace_image
            && tx.coordinate == coord
            && tx.old_sha.as_deref() == Some(old)
            && tx.new_sha == new
            && tx.committed
            && tx.applied
    }) else {
        return Ok(None);
    };
    let tx_id = txs[replacement_index].tx_id.clone();
    if let Some(expected) = expected_tx {
        if expected != tx_id {
            anyhow::bail!("committed image/candidate binding mismatch");
        }
    }
    let mut chain_sha = new;
    let mut subsequent = 0usize;
    for tx in txs.iter().skip(replacement_index + 1) {
        if !(tx.committed && tx.applied) {
            continue;
        }
        subsequent += 1;
        if tx.coordinate != coord || tx.old_sha.as_deref() != Some(chain_sha) {
            return Ok(None);
        }
        chain_sha = tx.new_sha.as_str();
    }
    if subsequent == 0 || chain_sha != current {
        return Ok(None);
    }
    if crate::candle_wal::check_readable(&root.join(coord)).is_err() {
        return Ok(None);
    }
    Ok(Some(tx_id))
}

// WAL has already recovered. A receipt alone never establishes application.
pub(super) fn reconcile(
    root: &Path,
    run: &Path,
    m: &Manifest,
    index: usize,
    hash: &str,
) -> Result<String> {
    let c = &m.candidates[index];
    let attempt = run.join(format!("applications/{index}"));
    let receipt_path = attempt.join("receipt.json");
    if !receipt_path.exists() {
        // Missing evidence is not a failed attempt. Keep its intent pending.
        return Ok(if attempt.exists() {
            "binding_alarm"
        } else {
            "not_started"
        }
        .into());
    }
    let mut r: ApplyReceipt = read(&receipt_path)?;
    let checked = (|| -> Result<String> {
        ensure!(
            r.run_id == m.spec.run_id
                && r.coordinate == c.coordinate
                && r.manifest_sha256 == hash
                && r.original_sha256 == c.original_sha256
                && r.candidate_sha256 == c.candidate_sha256,
            "receipt binding mismatch"
        );
        let old = c.original_sha256.as_deref().context("missing old hash")?;
        let new = c
            .candidate_sha256
            .as_deref()
            .context("missing candidate hash")?;
        let current = sha(&std::fs::read(root.join(c.coordinate.path()))?);
        match crate::candle_wal::replacement_receipt(
            root.to_str().unwrap(),
            &c.coordinate.path(),
            old,
            new,
        )? {
            Some((tx, true)) => {
                ensure!(
                    current == new && r.wal_tx.as_ref().is_none_or(|id| *id == tx),
                    "committed image/candidate binding mismatch"
                );
                ensure!(
                    r.backup_sha256.as_deref() == Some(old)
                        && sha(&std::fs::read(attempt.join("canonical.csv"))?) == old,
                    "backup binding mismatch"
                );
                r.wal_tx = Some(tx);
                Ok("applied".into())
            }
            None if current == old => Ok("not_applied".into()),
            _ => {
                if current != old {
                    if let Some(tx) = verify_superseded_replacement(
                        root,
                        &c.coordinate.path(),
                        old,
                        new,
                        &current,
                        r.wal_tx.as_deref(),
                    )? {
                        ensure!(
                            r.backup_sha256.as_deref() == Some(old)
                                && sha(&std::fs::read(attempt.join("canonical.csv"))?) == old,
                            "backup binding mismatch"
                        );
                        r.wal_tx = Some(tx);
                        return Ok("superseded".into());
                    }
                }
                anyhow::bail!("WAL commit/projection/candidate binding unconfirmed")
            }
        }
    })();
    match checked {
        Ok(status) => {
            r.projection = status;
            r.error = None;
        }
        Err(error) => {
            r.projection = "binding_alarm".into();
            r.error = Some(error.to_string());
            tracing::error!(run_id = %m.spec.run_id, coordinate = %c.coordinate.path(), "reimport binding alarm: {error}");
        }
    }
    write(&receipt_path, &r)?;
    Ok(r.projection)
}

fn backfill_hold_covered_by_candidate(state: &store::UpdateCoordinateState, c: &Coordinate) -> bool {
    let raw = state.bucket_id.trim();
    let raw = raw.strip_prefix("D:").unwrap_or(raw);
    let Ok(date) = NaiveDate::parse_from_str(raw, "%Y-%m-%d")
        .or_else(|_| NaiveDate::parse_from_str(raw, "%Y%m%d"))
    else {
        return false;
    };
    let Ok(target) = NaiveDate::parse_from_str(&c.target, "%Y%m%d") else {
        return false;
    };
    if index_bucket_start(&c.period, date) > index_bucket_start(&c.period, target) {
        return false;
    }
    // A backfill hold comes from a deep-history walk: a short manual U10
    // starting near the target does not cover it.
    let Ok(start) = NaiveDate::parse_from_str(&c.start, "%Y%m%d") else {
        return false;
    };
    let Ok(floor) = NaiveDate::parse_from_str(store::FLOOR_DATE, "%Y%m%d") else {
        return false;
    };
    index_bucket_start(&c.period, start) <= index_bucket_start(&c.period, floor)
}

pub(crate) fn settle(root: &str, path: &Path, c: &Coordinate, status: &str) -> Result<()> {
    let mut s: Settlement = read(path)?;
    if s.result != "pending" {
        return Ok(());
    }
    if status == "superseded" {
        s.result = "superseded".into();
        write(path, &s)?;
        return Ok(());
    }
    if status != "applied" {
        if status == "not_applied" {
            s.result = status.into();
            write(path, &s)?;
        }
        return Ok(());
    }
    // U10 applied replacement clears any full-history proof for KR and US
    // by-id coordinates before the market-specific checkpoint settlement.
    store::period_completion::invalidate_verified(root, &c.path())?;
    if c.is_us() {
        crate::us_candle_store::reset_coordinate_for_symbol(root,&c.path(),Some(&c.code))?;
        crate::candle_ingestion::reset_period_requests(root,&c.path())?;
        s.result="settled".into();return write(path,&s);
    }
    let mut p = parallel_update::load(root)?;
    let now = chrono::Utc::now().to_rfc3339();
    let mut changed = false;
    for b in &s.basis {
        // Full state (including attempts/error timestamps) pins the coordinate
        // revision; campaign pins restart/new execution. Unrelated revisions may advance.
        if p.campaign_id != s.campaign_id
            || parallel_update::revision(root, &p, &b.id)? != b.revision
            || !p
                .coordinates
                .get(&b.id)
                .is_some_and(|state| same(state, &b.state))
        {
            continue;
        }
        let saved_failure = p.failures.get(&b.task.key).cloned();
        let gaps=if crate::provider_bad_rows::path(root).try_exists()? {crate::provider_bad_rows::ingestion::gaps(root,"kr",&c.venue,&c.code,&c.period,None)?} else {Default::default()};
        store::settle_task(
            &mut p,
            &b.task,
            if gaps.unhandled>0 {store::UpdateCoverageState::ProviderGapUnhandled} else if gaps.excluded>0 {store::UpdateCoverageState::ProviderGapExcluded} else {store::UpdateCoverageState::CompleteKis},
            "kis",
            &[],
            &now,
        );
        let state = p.coordinates.get_mut(&b.id).unwrap();
        state.provider_bad_rows=gaps.item_ids;state.provider_gap_unhandled_count=gaps.unhandled;state.provider_gap_excluded_count=gaps.excluded;
        state.last_error_class.clear();
        state.last_error.clear();
        state.basis_change = None;
        if let Some(journal) = &mut state.kis_pages {
            journal.pending = None;
            journal.cursor.termination = Some(Termination::RangeComplete);
        }
        // A different failure/alert must survive even on the same coordinate.
        if !same(&saved_failure, &b.failure)
            || saved_failure.as_ref().is_some_and(|f| {
                f.last_error != b.state.last_error && !f.last_error.contains("basis_mismatch")
            })
        {
            if let Some(f) = saved_failure {
                p.failures.insert(b.task.key.clone(), f);
            }
        } else if let Some(f) = p.failures.get_mut(&b.task.key) {
            f.last_error.clear();
        }
        for (key, alert) in &b.alerts {
            if p.alerts.get(key).is_some_and(|a| same(a, alert)) {
                p.alerts.remove(key);
            }
        }
        changed = true;
    }
    // Settle backfill first. Completion and backfill-only basis-hold release
    // do not depend on an update-checkpoint basis capture. If snapshot
    // publication fails, restart repeats only these idempotent state writes.
    let progress_path = store::progress_path(root);
    let mut backfill_changed = false;
    if progress_path.exists() {
        let parsed = std::fs::read(&progress_path)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<store::BackfillProgress>(&bytes).ok());
        if let Some(mut backfill) = parsed {
            let before_completed = backfill.completed.len();
            let before_markers = backfill.basis_markers.len();
            backfill.basis_markers.retain(|_, state| {
                if !state.venue.eq_ignore_ascii_case(&c.venue)
                    || state.symbol != c.code
                    || state.timeframe != c.period
                {
                    return true;
                }
                !backfill_hold_covered_by_candidate(state, c)
            });
            let key = store::completed_key(&c.venue, &c.code, &c.period);
            let has_hold = backfill.basis_markers.values().any(|state| {
                state.venue.eq_ignore_ascii_case(&c.venue)
                    && state.symbol == c.code
                    && state.timeframe == c.period
            });
            if has_hold {
                backfill.completed.remove(&key);
            } else {
                backfill.completed.insert(key);
            }
            backfill_changed = backfill.completed.len() != before_completed
                || backfill.basis_markers.len() != before_markers;
            if changed || backfill_changed {
                write(&progress_path, &backfill)?;
                *store::PROGRESS.lock().unwrap() = Some((root.to_string(), backfill));
            }
        } else {
            tracing::warn!(
                path = %progress_path.display(),
                "backfill progress unreadable during U10 settle; leaving backfill checkpoint untouched"
            );
        }
    } else if changed {
        let mut backfill = store::BackfillProgress::default();
        backfill
            .completed
            .insert(store::completed_key(&c.venue, &c.code, &c.period));
        write(&progress_path, &backfill)?;
        *store::PROGRESS.lock().unwrap() = Some((root.to_string(), backfill));
    }
    if changed {
        store::recompute_update_totals(&mut p);
        store::record_summary_alert(&mut p, &now);
        #[cfg(test)]
        if SETTLEMENT_FAILURE.with(|f| f.borrow().as_deref() == Some(root)) {
            anyhow::bail!("injected state save failure");
        }
        store::save_update_progress(root, &p)?;
    }
    s.result = if changed || backfill_changed {
        "settled"
    } else {
        "unchanged_revision_or_already_settled"
    }
    .into();
    write(path, &s)
}

#[cfg(test)]
pub(super) async fn apply(parent: &Path, root: &Path, id: &str, hash: &str) -> Result<Value> {
    let lock = crate::backfill_util::file_lock(&parent.join(id).join("operator-lock"));
    let _guard = lock.try_lock().context("reimport operation busy")?;
    apply_locked(parent, root, id, hash, None).await
}

async fn apply_locked(parent: &Path, root: &Path, id: &str, hash: &str, service: Option<&crate::candle_ingestion::CandleIngestionService>) -> Result<Value> {
    ensure!(valid_id(id) && digest(hash), "invalid run ID/hash");
    let root = root.canonicalize()?;
    let root_str = root.to_str().context("root encoding")?;
    let maintenance = collection_gate::maintenance(root_str)?;
    maintenance
        .scope(async {
            let (value, _) = apply_manifest(parent, &root, root_str, id, hash, service, None).await?;
            Ok(value)
        })
        .await
}

/// Validate and normalize one operator-requested coordinate. The physical path
/// is always resolved by the server from (venue, period, code, range); any
/// supplied path must be a safe store-relative path matching that resolution.
pub(crate) fn resolve_requested_coordinate(
    root: &str,
    mut c: Coordinate,
    now: chrono::DateTime<chrono::Utc>,
) -> Result<Coordinate> {
    requested_coordinate(&c, now)?;
    let expected = resolve_coordinate_path(
        root,
        &c.venue,
        &c.period,
        &c.code,
        &c.start,
        &c.target,
        None,
    )?;
    let legacy = format!("candle-store/{}/{}/{}.csv", c.venue, c.period, c.code);
    if let Some(raw) = &c.path {
        ensure!(is_safe_relative_store_path(raw), "unsafe coordinate path");
        ensure!(raw == &expected, "coordinate path mismatch");
    } else if c.venue == "us" && expected != legacy {
        c.path = Some(expected);
    }
    Ok(c)
}

/// Shared coordinate application body. Caller MUST hold maintenance admission
/// for the store; US/KR checkpoint settlement shares the same exclusion premise
/// as manual U10 apply.
async fn apply_manifest(
    parent: &Path,
    root: &Path,
    root_str: &str,
    id: &str,
    hash: &str,
    service: Option<&crate::candle_ingestion::CandleIngestionService>,
    expected_single: Option<&RunSpec>,
) -> Result<(Value, Vec<String>)> {
    let run = parent.join(id);
    let m = manifest(&run, root, hash)?;
    require_daily(&m.spec.coordinates)?;
    if let Some(spec) = expected_single {
        ensure!(
            m.spec.coordinates.len() == 1
                && m.spec.coordinates.first() == spec.coordinates.first()
                && m.spec.coordinates.first().is_some_and(|c| is_safe_relative_store_path(&c.path())),
            "auto reimport run must contain exactly the queued coordinate"
        );
    }
    for c in m.candidates.iter().filter(|c| c.comparison.eligible) {
        requested_coordinate(&c.coordinate, chrono::Utc::now())?;
        validate_coordinate_path(root_str, &c.coordinate)?;
    }
    // Keep startup recovery semantics, but never rescan unrelated WALs
    // while live readers share the parser with this bounded apply.
    let coordinates: Vec<_> = m
        .candidates
        .iter()
        .filter(|c| c.comparison.eligible)
        .map(|c| c.coordinate.path())
        .collect();
    crate::candle_wal::recover_coordinates(root_str, &coordinates)?;
    let mut results = vec![];
    let mut statuses = Vec::with_capacity(m.candidates.len());
    for (i, c) in m.candidates.iter().enumerate() {
        check_stop(&run)?;
        if !c.comparison.eligible {
            results.push(json!({"coordinate":c.coordinate,"status":"ineligible"}));
            statuses.push("ineligible".to_string());
            continue;
        }
        let settlement = run.join(format!("settlement-{i}.json"));
        if !settlement.exists() {
            // No old F2 attempt may acquire a new revision snapshot after restart.
            ensure!(
                !run.join(format!("applications/{i}")).exists(),
                "apply attempt lacks original settlement intent"
            );
            let captured = capture(root_str, &c.coordinate, hash)?;
            let (rows, applied) = candidate_rows(&run, root, c, &m.spec)?;
            ensure!(applied == c.row_exceptions_applied, "row exception replay evidence changed");
            for basis in &captured.basis {
                ensure!(
                    rows.iter().any(|r| bucket(r, &c.coordinate.period)
                        .is_ok_and(|(b, _)| b == basis.state.bucket_id))
                        || (m.spec.badrow_policy.is_some() && provider_gap_buckets(root, c)?.contains(&basis.state.bucket_id)),
                    "candidate lacks basis target bucket"
                );
            }
            crate::candle_provenance::immutable(
                &settlement,
                &serde_json::to_string_pretty(&captured)?,
            )?;
        }
        let saved: Settlement = read(&settlement)?;
        ensure!(saved.manifest_sha256 == hash, "settlement artifact changed");
        if saved.result != "pending" {
            results.push(json!({"coordinate":c.coordinate,"settlement":saved.result,"deduplicated":true}));
            statuses.push(saved.result.clone());
            continue;
        }
        if !run.join(format!("applications/{i}")).exists() {
            // A request/process may have stopped while waiting for the F2
            // lock. Reuse the immutable intent and inspection budget.
            let applied = apply_coordinate(parent, root, &m.spec, i).await;
            if !run.join(format!("applications/{i}/receipt.json")).exists() {
                // Only an actual returned pre-WAL failure is final.
                if applied.is_err()
                    || applied.as_ref().is_ok_and(|r| r.projection == "recheck_required")
                {
                    settle(root_str, &settlement, &c.coordinate, "not_applied")?;
                    applied?;
                    results.push(json!({"coordinate":c.coordinate,"status":"not_applied"}));
                    statuses.push("not_applied".to_string());
                    continue;
                }
            }
            applied?;
        }
        let status = reconcile(root, &run, &m, i, hash)?;
        if status == "applied" && c.coordinate.is_us() {
            if let Some(service) = service {
                service.retire_period_requests(&c.coordinate.path())?;
            }
        }
        settle(root_str, &settlement, &c.coordinate, &status)?;
        results.push(json!({"coordinate":c.coordinate,"status":status}));
        statuses.push(status);
    }
    Ok((json!({"run_id":id,"artifact_sha256":hash,"results":results}), statuses))
}

/// BT #154 D548: automatic queue entry reusing the U10 apply/settle engine.
/// Acquires the same maintenance exclusion as manual U10 apply; callers treat a
/// busy maintenance admission as a deferred tick, not a failed attempt.
pub(crate) async fn auto_apply(
    root: &str,
    run_id: &str,
    spec: &RunSpec,
    service: Option<&crate::candle_ingestion::CandleIngestionService>,
) -> Result<String> {
    let root_path = Path::new(root).canonicalize()?;
    let root_str = root_path.to_str().context("root encoding")?;
    if collection_gate::inside_maintenance(root_str) {
        return auto_apply_in_scope(&root_path, root_str, run_id, spec, service).await;
    }
    let maintenance = collection_gate::maintenance(root_str)?;
    maintenance
        .scope(auto_apply_in_scope(
            &root_path, root_str, run_id, spec, service,
        ))
        .await
}

async fn auto_apply_in_scope(
    root_path: &Path,
    root_str: &str,
    run_id: &str,
    spec: &RunSpec,
    service: Option<&crate::candle_ingestion::CandleIngestionService>,
) -> Result<String> {
    let parent = parent(root_path)?;
    let run = parent.join(run_id);
    let bytes = std::fs::read(run.join("manifest.json"))?;
    let hash = sha(&bytes);
    let (_, statuses) = apply_manifest(
        &parent,
        root_path,
        root_str,
        run_id,
        &hash,
        service,
        Some(spec),
    )
    .await?;
    let status = statuses.first().cloned().unwrap_or_else(|| "not_applied".into());
    match status.as_str() {
        "applied" | "settled" | "superseded" => Ok(status),
        other => anyhow::bail!("auto_reimport_settlement: {other}"),
    }
}

// Called after EngineState WAL recovery and before starting any writer. Never
// starts collection or calls apply_coordinate, including pre-WAL orphan proofs.
pub(crate) fn recover(root: &str) -> Result<()> {
    let root = Path::new(root).canonicalize()?;
    let parent = parent(&root)?;
    if !parent.exists() {
        return Ok(());
    }
    let maintenance = collection_gate::maintenance(root.to_str().unwrap())?;
    maintenance.sync_scope(|| {
        for entry in std::fs::read_dir(parent)? {
            let run = entry?.path();
            if !run.is_dir() {
                continue;
            }
            if !run
                .file_name()
                .and_then(|s| s.to_str())
                .is_some_and(valid_id)
            {
                continue;
            }
            let recovered = recover_run(&root, &run, None);
            if let Err(error) = recovered {
                tracing::error!(run = %run.display(), "reimport settlement deferred: {error:#}");
            }
        }
        Ok(())
    })
}

// Each pending coordinate is independent. A binding alarm never skips another
// coordinate/run's settlement, including during startup.
fn recover_run(root: &Path, run: &Path, acknowledgement: Option<&str>) -> Result<Value> {
    let mut pending = vec![];
    for entry in std::fs::read_dir(run)? {
        let path = entry?.path();
        let name = path.file_name().unwrap().to_string_lossy();
        if name.starts_with("settlement-") && name.ends_with(".json") {
            pending.push(path);
        }
    }
    if pending.is_empty() {
        return Ok(json!([]));
    }
    pending.sort();
    let bytes = std::fs::read(run.join("manifest.json"))?;
    let hash = sha(&bytes);
    let m = manifest(run, root, &hash)?;
    let mut results = vec![];
    for path in pending {
        let result = (|| -> Result<Value> {
            let s: Settlement = read(&path)?;
            if s.result != "pending" {
                return Ok(json!({"settlement":s.result}));
            }
            ensure!(
                s.manifest_sha256 == hash,
                "restart artifact binding mismatch"
            );
            let index: usize = path
                .file_stem()
                .unwrap()
                .to_str()
                .unwrap()
                .strip_prefix("settlement-")
                .unwrap()
                .parse()?;
            let c = m
                .candidates
                .get(index)
                .context("settlement coordinate missing")?;
            let attempt = run.join(format!("applications/{index}"));
            if acknowledgement.is_some() {
                // Reuse the existing coordinate-only WAL recovery (despite its
                // reset entrypoint name); do not recover unrelated runs here.
                let root_str = root.to_str().unwrap();
                let permit = crate::series_ledger_store::runtime_write(root_str)?;
                let lock = crate::backfill_util::file_lock(&root.join(c.coordinate.path()));
                let _guard = lock.try_lock().context("reimport coordinate busy")?;
                crate::candle_wal::prepare_period_reset(root_str, &c.coordinate.path(), &permit)?;
            }
            let status = if acknowledgement.is_some()
                && attempt.exists()
                && !attempt.join("receipt.json").exists()
            {
                // An interrupted pre-WAL attempt is only released after operator
                // cause confirmation AND objective proof that canonical is old.
                let old = c.original_sha256.as_deref().context("old hash missing")?;
                let new = c
                    .candidate_sha256
                    .as_deref()
                    .context("candidate hash missing")?;
                ensure!(
                    sha(&std::fs::read(root.join(c.coordinate.path()))?) == old
                        && crate::candle_wal::replacement_receipt(
                            root.to_str().unwrap(),
                            &c.coordinate.path(),
                            old,
                            new
                        )?
                        .is_none(),
                    "missing receipt cannot be proven not applied"
                );
                "not_applied".into()
            } else {
                reconcile(root, run, &m, index, &hash)?
            };
            settle(root.to_str().unwrap(), &path, &c.coordinate, &status)?;
            Ok(json!({"index":index,"coordinate":c.coordinate,"status":status}))
        })();
        results.push(match result { Ok(v) => v, Err(e) => json!({"settlement_file":path.file_name().unwrap(),"status":"binding_alarm","reason":e.to_string()}) });
    }
    let value = json!(results);
    write(&run.join("recovery-result.json"), &value)?;
    Ok(value)
}
pub(super) fn acknowledge(
    parent: &Path,
    root: &Path,
    id: &str,
    hash: &str,
    reason: &str,
) -> Result<Value> {
    ensure!(
        valid_id(id) && !reason.trim().is_empty() && reason.len() <= 1000,
        "valid run ID and cause confirmation required"
    );
    let run = parent.join(id);
    manifest(&run, root, hash)?;
    let lock = crate::backfill_util::file_lock(&run.join("operator-lock"));
    let _guard = lock.try_lock().context("reimport operation busy")?;
    let maintenance = collection_gate::maintenance(root.to_str().unwrap())?;
    maintenance.sync_scope(|| {
        write(
            &run.join("acknowledgement.json"),
            &json!({"run_id":id,"artifact_sha256":hash,"reason":reason}),
        )?;
        // Startup already recovered WAL. Recheck only this run; acknowledging
        // one alarm must not mutate another run's pending reset or receipt.
        recover_run(root, &run, Some(reason))
    })
}

pub(super) fn start_apply(
    parent: PathBuf,
    root: PathBuf,
    id: String,
    hash: String,
    service: Option<Arc<crate::candle_ingestion::CandleIngestionService>>,
) -> Result<tokio::task::JoinHandle<()>> {
    ensure!(valid_id(&id) && digest(&hash), "invalid run ID/hash");
    manifest(&parent.join(&id), &root, &hash)?;
    let lock = crate::backfill_util::file_lock(&parent.join(&id).join("operator-lock"));
    let guard = lock.try_lock_owned().context("reimport operation busy")?;
    clear_stop(&parent.join(&id))?;
    write(
        &parent.join(&id).join("application-result.json"),
        &json!({"application":"applying"}),
    )?;
    let runtime = tokio::runtime::Handle::current();
    Ok(tokio::task::spawn_blocking(move || {
        let _guard = guard;
        let result = runtime.block_on(apply_locked(&parent, &root, &id, &hash, service.as_deref()));
        let outcome = match result {
            Ok(value) => json!({"application":"complete","outcome":value}),
            Err(error) => json!({"application":if error.to_string()=="operator_stop_requested" {"stopped"} else {"failed"},"error":error.to_string()}),
        };
        if let Err(error) = write(&parent.join(id).join("application-result.json"), &outcome) {
            tracing::error!("reimport report save failed: {error}");
        }
    }))
}

// Component budgets leave room for hashes, errors and envelope below 1 MiB.
const DETAIL_BYTES: usize = 256 * 1024;
const PUBLIC_PENDING_BYTES: usize = 16 * 1024;
const MAX_UNSETTLED: usize = 100;

fn bounded(value: Value, limit: usize) -> Result<Value> {
    let bytes = serde_json::to_vec(&value)?;
    Ok(if bytes.len() <= limit {
        value
    } else {
        json!({"omitted":true,"bytes":bytes.len(),"sha256":sha(&bytes)})
    })
}
fn error_summary(value: &Value) -> Value {
    value.as_str().map_or(Value::Null, |s| json!({
        "message":s.chars().take(2000).collect::<String>(),
        "truncated":s.chars().count() > 2000
    }))
}
fn application(run: &Path, i: usize) -> Result<Value> {
    let mut item = json!({"index":i});
    for (key, relative, field) in [
        ("receipt", format!("applications/{i}/receipt.json"), "projection"),
        ("settlement", format!("settlement-{i}.json"), "result"),
    ] {
        if run.join(&relative).exists() {
            let saved: Value = read(&run.join(relative))?;
            item[key] = json!({field:saved[field],"error":error_summary(&saved["error"])});
        }
    }
    if item["settlement"]["result"] == "pending" {
        item["reason"] = json!(if item["receipt"].is_null()
            && run.join(format!("applications/{i}")).exists()
        {
            "attempt_without_receipt"
        } else if item["receipt"]["projection"] == "binding_alarm" {
            "binding_alarm"
        } else {
            "settlement_pending"
        });
    }
    Ok(item)
}

pub(super) fn status(parent: &Path, id: &str) -> Result<Value> {
    status_view(parent, id, true)
}
// Public projection is an allowlisted explanation, never the stored free-form error.
fn public_failure_reason(detail: Option<&str>, reasons: &[String], failure_class: Option<&str>) -> Option<String> {
    if reasons.iter().any(|reason| reason == PERMANENT_PAGE_FETCH_FAILED) {
        return Some(permanent_failure_reason(failure_class));
    }
    if detail.is_none() && reasons.is_empty() { return None; }
    let text = detail.unwrap_or_default();
    Some(if text.contains("OhlcOutsideRange") {
        "공급자 봉의 고가·저가 범위가 맞지 않아 후보에서 제외했습니다."
    } else if text.contains("NonPositivePrice") || text.contains("nonpositive") {
        "공급자가 0 이하 가격을 보내 후보에서 제외했습니다."
    } else if text.contains("immutable evidence collision") {
        "보관된 검사 자료와 새 자료가 달라 원본을 유지했습니다."
    } else if text.contains("proof") {
        "공급자 원문과 검증 자료가 일치하지 않아 원본을 유지했습니다."
    } else if reasons.iter().any(|r| r.contains("cap_reached")) {
        "조회 한도에 도달해 남은 이력을 확인하지 못했습니다."
    } else if reasons.iter().any(|r| r.contains("unsupported")) {
        "이 대상은 기존 재적재 경로에서 지원하지 않습니다."
    } else {
        "후보의 데이터·검증 조건을 충족하지 못해 원본을 유지했습니다."
    }.to_owned())
}

fn permanent_failure_reason(class: Option<&str>) -> String {
    let mut parts = class.unwrap_or_default().split(':');
    let category = match parts.next().unwrap_or_default() {
        "http" | "broker" => "증권사 응답 오류",
        "transport" => "연결 또는 시간 초과",
        "read" | "transport_or_read" => "연결 또는 응답 읽기 오류",
        "parse" => "응답 형식 오류",
        "request_contract" => "조회 요청 오류",
        _ => "조회 실패",
    };
    let mut reason = format!("반복 조회 실패({PAGE_FETCH_FAILURE_LIMIT}회)로 영구 실패 분리됨 — {category}");
    for part in parts.take(2) {
        if part.len() == 3 && part.parse::<u16>().is_ok_and(|n| (100..=599).contains(&n)) {
            reason.push_str(&format!(" · HTTP {part}"));
        } else if (4..=16).contains(&part.len()) && part.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit()) {
            reason.push_str(&format!(" · {part}"));
        }
    }
    reason
}

fn status_view(parent: &Path, id: &str, detail: bool) -> Result<Value> {
    ensure!(valid_id(id), "invalid run ID");
    let run = parent.join(id);
    let header = manifest_header(&run)?;
    let (spec, calls, remaining, eligible, inspected, failures, permanent_failures) = if let Some(h) = &header {
        (h.spec.clone(), Some(h.calls), Some(h.remaining_calls), h.eligible, h.inspected, h.failures.clone(), h.permanent_failures)
    } else {
        (read::<RunSpec>(&parent.join(format!("{id}.intent.json")))?, None, None, 0, 0, vec![], 0)
    };
    let mut applications = vec![];
    let mut pending = vec![];
    let mut reasons: BTreeMap<String, usize> = BTreeMap::new();
    let (mut applied, mut settled, mut unsettled, mut failed) = (0, 0, 0, 0);
    for i in 0..spec.coordinates.len() {
        let item = application(&run, i)?;
        applied += usize::from(matches!(
            item["receipt"]["projection"].as_str(),
            Some("applied" | "superseded")
        ));
        settled += usize::from(item["settlement"]["result"].as_str().is_some_and(|s| s != "pending"));
        failed += usize::from(!item["receipt"]["error"].is_null());
        if let Some(reason) = item["reason"].as_str() {
            unsettled += 1;
            *reasons.entry(reason.into()).or_default() += 1;
            if pending.len() < MAX_UNSETTLED {
                pending.push(json!({"index":i,"reason":reason}));
            }
        }
        if detail { applications.push(item); }
    }
    let mut value = json!({"run_id":id,"approval_file_sha256":row_exceptions::approval_hash(&spec)?,"coordinate_count":spec.coordinates.len(),
        "inspected_count":inspected,"coordinate_failures":failures,"permanent_failure_count":permanent_failures,"eligible_count":eligible,"ineligible_count":spec.coordinates.len().saturating_sub(eligible),
        "applied_count":applied,"settled_count":settled,"failed_count":failed,
        "unsettled_count":unsettled,"unsettled_reason_counts":reasons,
        "unsettled":if unsettled <= MAX_UNSETTLED { pending } else { vec![] },
        "unsettled_omitted":unsettled > MAX_UNSETTLED,"calls":calls,"remaining_calls":remaining});
    if let Some(policy)=&spec.badrow_policy {value["approval_source"]=json!("operational");value["badrow_policy_version"]=json!(policy.version);value["approval_revision"]=json!(policy.approval_revision);}
    value["unsettled"] = bounded(value["unsettled"].take(), PUBLIC_PENDING_BYTES)?;
    for (key, file, field) in [
        ("inspection_result", "inspection-result.json", "inspection"),
        ("application_result", "application-result.json", "application"),
        ("legacy_result", "operator-result.json", "application"),
    ] {
        if run.join(file).exists() {
            let saved: Value = read(&run.join(file))?;
            // Outcome contains one entry per coordinate; receipt/settlement counts
            // above remain authoritative. Always retain the top-level failure.
            value[key] = json!({field:saved[field]});
            if detail { value[key]["error"] = error_summary(&saved["error"]); }
        }
    }
    let lock = crate::backfill_util::file_lock(&run.join("operator-lock"));
    value["inspecting"] = json!(lock.try_lock().is_err() && value["application_result"]["application"] != "applying");
    value["applying"] =
        json!(value["application_result"]["application"] == "applying" && lock.try_lock().is_err());
    if value["application_result"]["application"] == "applying" && value["applying"] == false {
        value["application_result"]["application"] = json!("interrupted");
    }
    value["stop_requested"] = json!(run.join("stop-request.json").try_exists()?);
    value["stopped"] = json!(value["stop_requested"] == true && value["inspecting"] == false && value["applying"] == false);
    if detail {
        value["target_coordinates"] = json!(spec.coordinates);
        value["artifact_sha256"] = json!(header.as_ref().map(|h| h.artifact_sha256.clone()));
        value["applications"] = bounded(json!(applications), DETAIL_BYTES)?;
        value["coordinate_detail_query"] = json!("?coordinate_index=<0-based index>[&page_index=<0-based index>]");
        if run.join("acknowledgement.json").exists() {
            value["acknowledgement"] = bounded(read(&run.join("acknowledgement.json"))?, 16 * 1024)?;
        }
        if run.join("recovery-result.json").exists() {
            let recovery: Value = read(&run.join("recovery-result.json"))?;
            let items = recovery.as_array().context("invalid recovery result")?;
            value["recovery_result"] = json!({"count":items.len(),
                "failed_count":items.iter().filter(|v| v["status"] == "binding_alarm").count(),
                "first_failure":items.iter().find(|v| v["status"] == "binding_alarm").map(|v| error_summary(&v["reason"]))});
        }
        value["result"] = if !value["application_result"].is_null() {
            value["application_result"].clone()
        } else if !value["inspection_result"].is_null() {
            value["inspection_result"].clone()
        } else { value["legacy_result"].clone() };
    } else {
        for (key, field) in [("inspection_result", "inspection"), ("application_result", "application"), ("legacy_result", "application")] {
            value[key] = value[key][field].clone();
        }
    }
    Ok(value)
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct DetailQuery {
    coordinate_index: Option<usize>,
    page_index: Option<usize>,
    #[serde(default)]
    coordinates: bool,
}
pub(super) fn coordinate_status(parent: &Path, id: &str, index: usize, page: Option<usize>) -> Result<Value> {
    ensure!(valid_id(id), "invalid run ID");
    let run = parent.join(id);
    let bytes = std::fs::read(run.join("manifest.json"))?;
    let mut m: Manifest = serde_json::from_slice(&bytes)?;
    let approval_hash = row_exceptions::approval_hash(&m.spec)?;
    let c = m.candidates.get_mut(index).context("coordinate index out of range")?;
    let pages = std::mem::take(&mut c.pages);
    let mut value = json!({"run_id":id,"artifact_sha256":sha(&bytes),"index":index,
        "coordinate":c.coordinate,"page_count":pages.len(),
        "eligible":c.comparison.eligible,"failure_summary":bounded(json!(c.comparison.reasons),16 * 1024)?,
        "failure_detail":c.failure_detail,"approval_file_sha256":approval_hash,"row_exceptions_applied":c.row_exceptions_applied,"provider_bad_rows":c.provider_bad_rows,
        "candidate":bounded(json!(c),DETAIL_BYTES)?,"application":application(&run,index)?});
    for (key, path) in [("receipt", run.join(format!("applications/{index}/receipt.json"))),
        ("settlement", run.join(format!("settlement-{index}.json")))] {
        if path.exists() { value[key] = bounded(read(&path)?, 64 * 1024)?; }
    }
    // A coordinate can have 512 proofs (>1 MiB); fetch just one proof at a time.
    if let Some(page) = page {
        value["page_index"] = json!(page);
        value["page"] = bounded(json!(pages.get(page).context("page index out of range")?),DETAIL_BYTES)?;
    }
    Ok(value)
}

// One immutable manifest snapshot per inspection round; no cache or new
// persistence format. Proofs stay on disk and individual detail GETs remain.
pub(super) fn coordinate_summaries(parent: &Path, id: &str) -> Result<Value> {
    ensure!(valid_id(id), "invalid run ID");
    let bytes = std::fs::read(parent.join(id).join("manifest.json"))?;
    let m: Manifest = serde_json::from_slice(&bytes)?;
    let hash = sha(&bytes);
    let approval_hash = row_exceptions::approval_hash(&m.spec)?;
    let coordinates: Vec<_> = m.candidates.iter().enumerate().map(|(index, c)| {
        json!({"run_id":id,"artifact_sha256":hash,"index":index,
            "coordinate":c.coordinate,"eligible":c.comparison.eligible,
            "failure_summary":c.comparison.reasons,"failure_detail":c.failure_detail,
            "approval_file_sha256":approval_hash,"row_exceptions_applied":c.row_exceptions_applied,"provider_bad_rows":c.provider_bad_rows,
            "candidate":{"termination":c.termination,"calls":c.calls,
                "remaining_calls":c.remaining_calls,"cursor":c.cursor,"pending":c.pending,
                "last_successful_call":c.last_successful_call.unwrap_or(0),
                "consecutive_page_fetch_failures":c.consecutive_page_fetch_failures,
                "last_page_failure_class":c.last_page_failure_class,"last_page_failure_at":c.last_page_failure_at}})
    }).collect();
    let value = json!({"run_id":id,"artifact_sha256":hash,"approval_file_sha256":approval_hash,"coordinates":coordinates});
    ensure!(serde_json::to_vec(&value)?.len() <= 1024 * 1024, "coordinate summary too large");
    Ok(value)
}

pub(crate) fn summary(root: &str) -> Result<Value> {
    let parent = parent(Path::new(root))?;
    let mut runs = vec![];
    if parent.exists() {
        for entry in std::fs::read_dir(&parent)? {
            let entry = entry?;
            let id = entry.file_name().to_string_lossy().into_owned();
            if !entry.path().is_dir() || !valid_id(&id) { continue; }
            runs.push(match status_view(&parent, &id, false) {
                Ok(v) => v,
                Err(_) => json!({"run_id":id,"error":"status_unavailable"}),
            });
        }
    }
    Ok(json!(runs))
}

pub(super) fn status_envelope(root: &str) -> Result<Value> {
    let policy=crate::provider_bad_rows::policy::current_for_status(root)?;
    Ok(json!({"current_approval_source":"operational","badrow_policy_version":policy.version,"current_approval_revision":policy.approval_revision,
        "current_approval_file_sha256":policy.approval_snapshot_sha256,"current_approval_entry_count":policy.count()?,"runs":summary(root)?}))
}

pub(crate) async fn get_handler(
    State(state): State<Arc<EngineState>>,
    HttpPath(id): HttpPath<String>,
    Query(query): Query<DetailQuery>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    let root = state.data_root.clone();
    tokio::task::spawn_blocking(move || {
        ensure!(query.page_index.is_none() || query.coordinate_index.is_some(), "page query requires coordinate index");
        ensure!(!query.coordinates || (id != "status" && query.coordinate_index.is_none() && query.page_index.is_none()), "invalid coordinate summary query");
        if id == "status" {
            ensure!(query.coordinate_index.is_none(), "coordinate query requires run ID");
            status_envelope(&root)
        } else {
            let p = parent(Path::new(&root))?;
            if query.coordinates { return coordinate_summaries(&p, &id); }
            match query.coordinate_index {
                Some(index) => coordinate_status(&p, &id, index, query.page_index),
                None => status(&p, &id),
            }
        }
    })
    .await
    .map_err(|e| http_error(e.into()))?
    .map(Json)
    .map_err(http_error)
}
fn http_error(e: anyhow::Error) -> (StatusCode, Json<Value>) {
    (StatusCode::CONFLICT, Json(json!({"error":e.to_string()})))
}

pub(crate) async fn post_handler(
    State(state): State<Arc<EngineState>>,
    HttpPath(action): HttpPath<String>,
    Json(request): Json<Request>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    async {
        ensure!(
            digest(&request.operation_digest)
                && request.scope_ref
                    == format!("reimport1:{}", sha(request.intent_json.as_bytes())),
            "invalid operator binding"
        );
        let intent: Intent = serde_json::from_str(&request.intent_json)?;
        let root = Path::new(&state.data_root).canonicalize()?;
        let parent = parent(&root)?;
        if action == "stop" {
            ensure!(valid_id(&intent.run_id) && intent.coordinates.is_empty(), "invalid stop intent");
            ensure!(parent.join(format!("{}.intent.json", intent.run_id)).try_exists()? && parent.join(&intent.run_id).join("manifest.json").try_exists()?, "run initialization pending; inspect same run");
            return request_stop(&parent.join(&intent.run_id));
        }
        if action == "acknowledge" {
            ensure!(
                intent.coordinates.is_empty(),
                "acknowledgement uses server artifact only"
            );
            return tokio::task::spawn_blocking(move || {
                acknowledge(
                    &parent,
                    &root,
                    &intent.run_id,
                    &intent.artifact_sha256,
                    &intent.reason,
                )
            })
            .await?;
        }
        if action == "apply" {
            ensure!(
                intent.coordinates.is_empty(),
                "apply uses server artifact only"
            );
            let id = intent.run_id.clone();
            tokio::task::spawn_blocking(move || {
                start_apply(parent, root, intent.run_id, intent.artifact_sha256, Some(state.candle_ingestion.clone()))
            })
            .await??;
            return Ok(json!({"run_id":id,"application":"accepted"}));
        }
        ensure!(action == "inspect", "unsupported operator action");
        let id = if intent.run_id.is_empty() {
            request.operation_digest.clone()
        } else {
            intent.run_id.clone()
        };
        ensure!(valid_id(&id), "invalid run ID");
        std::fs::create_dir_all(&parent)?;
        let intent_path = parent.join(format!("{id}.intent.json"));
        let spec: RunSpec = if intent.run_id.is_empty() {
            ensure!(
                !intent.coordinates.is_empty() && intent.artifact_sha256.is_empty(),
                "invalid start options"
            );
            let root_str = root.to_str().context("root encoding")?;
            let coordinates: Vec<Coordinate> = intent
                .coordinates
                .iter()
                .cloned()
                .map(|c| resolve_requested_coordinate(root_str, c, chrono::Utc::now()))
                .collect::<Result<_>>()?;
            if intent_path.exists() {
                let saved: RunSpec = read(&intent_path)?;
                ensure!(saved.run_id == id && saved.coordinates == coordinates, "immutable run inputs changed");
                row_exceptions::pinned(&saved)?;
                saved
            } else {
            let spec = RunSpec {
                run_id: id.clone(),
                code_version: format!("{}-P5F3", env!("CARGO_PKG_VERSION")),
                coordinates,
                row_exception_approval: None,
                badrow_policy:Some(crate::provider_bad_rows::policy::current(root.to_str().context("root encoding")?)?),
            };
            crate::candle_provenance::immutable(
                &intent_path,
                &serde_json::to_string_pretty(&spec)?,
            )?;
            spec
            }
        } else {
            ensure!(
                intent.coordinates.is_empty() && intent.artifact_sha256.is_empty(),
                "resume uses server options only"
            );
            read(&intent_path)?
        };
        for c in &spec.coordinates {
            validate_coordinate_path(root.to_str().context("root encoding")?, c)?;
        }
        let lock = crate::backfill_util::file_lock(&parent.join(&id).join("operator-lock"));
        let guard = lock.try_lock_owned().context("reimport operation busy")?;
        clear_stop(&parent.join(&id))?;
        let gateway = state.gateway_internal_url.clone();
        let run = parent.join(&id);
        ensure!(
            !run.join("applications").exists()
                && (!run.exists()
                    || !std::fs::read_dir(&run)?.any(|e| e.is_ok_and(|e| e
                        .file_name()
                        .to_string_lossy()
                        .starts_with("settlement-")))),
            "applied/attempted run cannot collect again"
        );
        let runtime = tokio::runtime::Handle::current();
        tokio::task::spawn_blocking(move || {
            let _guard = guard;
            let result = match collection_gate::maintenance(root.to_str().unwrap()) {
                Ok(maintenance) => runtime.block_on(maintenance.scope(collect(&parent, &root, &gateway, &spec))),
                Err(e) => Err(e),
            };
            let outcome = match result {
                Ok(_) => json!({"inspection":"complete"}),
                Err(e) => json!({"inspection":if e.to_string()=="operator_stop_requested" {"stopped"} else {"failed"},"error":e.to_string()}),
            };
            if let Err(error) = write(&run.join("inspection-result.json"), &outcome) {
                tracing::error!("reimport report save failed: {error}");
            }
        });
        Ok(json!({"run_id":id,"inspection":"accepted"}))
    }
    .await
    .map(Json)
    .map_err(http_error)
}

#[cfg(test)]
thread_local! { pub(super) static SETTLEMENT_FAILURE: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) }; }

#[cfg(test)]
mod btfeat_tests {
    use super::*;
    #[test]
    fn btfeat_public_failure_is_safe_and_stage_specific() {
        assert!(public_failure_reason(Some("candidate integrity failed: page=0 OhlcOutsideRange date=2025-01-02 private=example"), &[], None).unwrap().contains("고가·저가"));
        let reason = public_failure_reason(Some("https://private/?secret=example"), &[], None).unwrap();
        assert!(!reason.contains("private") && !reason.contains("example"));
        assert!(public_failure_reason(None, &[], None).is_none());
    }
}
