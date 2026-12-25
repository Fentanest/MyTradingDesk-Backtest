//! U30 market-common W/M/Y reset. A synced intent precedes verified copies; canonical
//! absence after the copied stage commits deletion. Startup settles it before
//! ordinary WAL replay. Settled receipts never touch subsequently collected rows.
//! Operator HTTP/authorization and bundle disposal belong to U28-E.
use super::*;
use crate::series_ledger_store::RuntimeWritePermit;
use std::fs;
pub(crate) mod operator;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
enum Stage {
    Intent,
    Copied,
    Deleted,
    Settled,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Reset {
    execution_id: String,
    coordinate: String,
    old_sha: Option<String>,
    wal_sha: Option<String>,
    stage: Stage,
    receiving: bool,
    #[serde(default)]
    retirement: bool,
}
fn directory(root: &str) -> PathBuf {
    Path::new(root).join("candle-ingestion/period-reset")
}
fn bundle_root(root: &str) -> Result<PathBuf> {
    let canonical = fs::canonicalize(root)?;
    let name = canonical
        .file_name()
        .context("reset root has no name")?
        .to_str()
        .context("reset root encoding")?;
    // Same sibling rule as kis_reimport::operator::parent. Compose persists
    // /app/data-kis-reimport; the bundle stays outside canonical candle-store.
    Ok(canonical.with_file_name(format!("{name}-kis-reimport")).join("period-reset"))
}
fn receipt_path(root: &str, c: &str) -> PathBuf {
    directory(root)
        .join("coordinates")
        .join(format!("{}.json", crate::candle_csv::sha(c.as_bytes())))
}
fn read_reset(root: &str, c: &str) -> Result<Option<Reset>> {
    match fs::read(receipt_path(root, c)) {
        Ok(bytes) => {
            let r: Reset = serde_json::from_slice(&bytes)?;
            anyhow::ensure!(r.coordinate == c, "reset coordinate mismatch");
            validate_receipt_coordinate(&r)?;
            validate_execution(&r.execution_id)?;
            Ok(Some(r))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}
fn save(root: &str, r: &Reset) -> Result<()> {
    crate::backfill_util::write_atomic(
        &receipt_path(root, &r.coordinate),
        &serde_json::to_string(r)?,
    )
}
fn hash(path: &Path) -> Result<Option<String>> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(crate::candle_csv::sha(&bytes))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}
pub(crate) fn validate_coordinate(c: &str) -> Result<()> {
    let parts: Vec<_> = c.split('/').collect();
    if let ["candle-store", "us", "by-id", period, file] = parts.as_slice() {
        let key = file.strip_suffix(".csv").unwrap_or_default();
        anyhow::ensure!(
            matches!(*period, "W" | "M" | "Y")
                && key
                    .parse::<crate::us_ticker_identity::UsSecurityKey>()
                    .is_ok(),
            "reset outside supported W/M/Y: {c}"
        );
        return Ok(());
    }
    let (venue, period, file) = match parts.as_slice() {
        ["candle-store", venue @ ("krx" | "nxt" | "unified" | "us"), period, file]
            if *period != "by-id" =>
        {
            (*venue, *period, *file)
        }
        ["candle-store", "index", "krx", period, file] => ("index/krx", *period, *file),
        _ => anyhow::bail!("reset outside supported W/M/Y: {c}"),
    };
    let symbol = file.strip_suffix(".csv").unwrap_or_default();
    anyhow::ensure!(
        !venue.is_empty()
            && matches!(period, "W" | "M" | "Y")
            && !symbol.is_empty()
            && (venue != "us" || crate::us_ticker_identity::normalize_symbol(symbol).as_deref() == Some(symbol))
            && symbol
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-' || venue == "us" && b == b'.'),
        "reset outside supported W/M/Y: {c}"
    );
    Ok(())
}
pub(crate) fn check_ready(root: &str, c: &str) -> Result<()> {
    anyhow::ensure!(
        read_reset(root, c)?.is_none_or(|r| r.stage == Stage::Settled),
        "period_reset_incomplete: {c}"
    );
    Ok(())
}
pub(crate) fn receiving(root: &str, c: &str) -> Result<bool> {
    let reset = read_reset(root, c)?;
    anyhow::ensure!(
        reset.as_ref().is_none_or(|r| r.stage == Stage::Settled),
        "period_reset_incomplete: {c}"
    );
    Ok(reset.is_some_and(|r| r.receiving))
}
/// BT #147: a settled receipt with receiving=false proves the post-reset full
/// range receive completed (finish_receiving runs only after KIS full traversal).
pub(crate) fn receiving_completed(root: &str, c: &str) -> Result<bool> {
    let reset = read_reset(root, c)?;
    anyhow::ensure!(
        reset.as_ref().is_none_or(|r| r.stage == Stage::Settled),
        "period_reset_incomplete: {c}"
    );
    Ok(reset.is_some_and(|r| !r.retirement && !r.receiving))
}
fn validate_execution(id: &str) -> Result<()> {
    anyhow::ensure!(super::kis_reimport::operator::valid_id(id), "invalid/reserved reset execution ID");
    Ok(())
}
fn receipts(root: &str) -> Result<Vec<Reset>> {
    let entries = match fs::read_dir(directory(root).join("coordinates")) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
        Err(e) => return Err(e.into()),
    };
    let mut result = vec![];
    for entry in entries {
        let path = entry?.path();
        if path.extension().is_some_and(|e| e == "json") {
            let r: Reset = serde_json::from_slice(&fs::read(&path)?)?;
            validate_receipt_coordinate(&r)?;
            validate_execution(&r.execution_id)?;
            anyhow::ensure!(
                path == receipt_path(root, &r.coordinate),
                "reset receipt path mismatch"
            );
            result.push(r);
        }
    }
    Ok(result)
}
pub(crate) fn require_settled(root: &str) -> Result<()> {
    anyhow::ensure!(
        receipts(root)?.iter().all(|r| r.stage == Stage::Settled),
        "period reset requires startup recovery before migration"
    );
    Ok(())
}
/// U28-E calls this only while services are drained, then reloads their in-memory
/// checkpoints. Existing maintenance admission additionally excludes writers.
#[cfg(test)]
pub(crate) fn reset(root: &str, execution_id: &str, coordinates: &[String]) -> Result<()> {
    reset_steps(root, execution_id, coordinates, |_| Ok(()))
}
#[cfg(test)]
pub(crate) fn reset_interrupted(root: &str, execution_id: &str, c: &str) -> Result<()> {
    reset_steps(root, execution_id, &[c.into()], |stage| {
        anyhow::ensure!(stage != "after_delete", "injected after_delete");
        Ok(())
    })
}
#[cfg(test)]
fn reset_steps(
    root: &str,
    execution_id: &str,
    coordinates: &[String],
    mut step: impl FnMut(&str) -> Result<()>,
) -> Result<()> {
    reset_bound_steps(root, execution_id, coordinates, None, &mut step)
}
#[cfg(test)]
pub(crate) fn reset_bound_steps(
    root: &str,
    execution_id: &str,
    coordinates: &[String],
    expected: Option<&BTreeMap<String, Option<String>>>,
    step: impl FnMut(&str) -> Result<()>,
) -> Result<()> {
    reset_bound_steps_live(root, execution_id, coordinates, expected, None, step)
}
pub(crate) fn reset_bound_steps_live(
    root: &str,
    execution_id: &str,
    coordinates: &[String],
    expected: Option<&BTreeMap<String, Option<String>>>,
    service: Option<&crate::candle_ingestion::CandleIngestionService>,
    mut step: impl FnMut(&str) -> Result<()>,
) -> Result<()> {
    validate_execution(execution_id)?;
    anyhow::ensure!(!coordinates.is_empty(), "empty reset manifest");
    let mut coordinates = coordinates.to_vec();
    coordinates.sort();
    coordinates.dedup();
    for c in &coordinates {
        validate_coordinate(c)?;
    }
    let maintenance = collection_gate::maintenance(root)?;
    maintenance.sync_scope(|| {
        // Check the entire inspected set under drained writer admission before
        // any deletion. A retry binds to the original receipt, never new KIS rows.
        for c in &coordinates {
            let prior = read_reset(root, c)?;
            // Revalidate old operator artifacts under maintenance admission,
            // before any coordinate is copied/deleted. Settled retries are no-ops.
            if service.is_some() && !prior.as_ref().is_some_and(|r| r.stage == Stage::Settled) {
                operator::ensure_recollection_supported(root, c)?;
            }
            if let Some(r) = &prior {
                anyhow::ensure!(r.execution_id == execution_id,
                    "coordinate already reset by execution {}; retry that same execution ID", r.execution_id);
            }
            if let Some(expected) = expected {
                let actual = match prior { Some(r) => r.old_sha, None => hash(&Path::new(root).join(c))? };
                anyhow::ensure!(expected.get(c) == Some(&actual), "reset inspected hash mismatch: {c}");
            }
        }
        if coordinates.iter().map(|c| read_reset(root, c)).collect::<Result<Vec<_>>>()?
            .iter().all(|r| r.as_ref().is_some_and(|r| r.stage == Stage::Settled)) {
            return Ok(());
        }
        let manifest = bundle_root(root)?.join(execution_id).join("manifest.json");
        let body = serde_json::to_vec(&coordinates)?;
        if manifest.try_exists()? {
            anyhow::ensure!(
                fs::read(&manifest)? == body,
                "reset execution manifest mismatch"
            );
        } else {
            crate::backfill_util::write_atomic(&manifest, std::str::from_utf8(&body)?)?;
        }
        // One atomic image of global state, before any coordinate is reset.
        // Existing images survive retries, even after checkpoints have changed.
        let shared = manifest.with_file_name("shared.json");
        if !shared.try_exists()? {
            let mut files = BTreeMap::new();
            for (name, source) in [
                ("update.json", update_progress_path(root)),
                ("backfill.json", progress_path(root)),
                ("requests.json", Path::new(root).join("candle-ingestion/requests.json")),
            ] {
                if source.try_exists()? {
                    files.insert(name, fs::read_to_string(source)?);
                }
            }
            if let Some(update) = files.get("update.json") {
                let _: UpdateProgress = serde_json::from_str(update)?;
                files.insert("update-folded.json", serde_json::to_string(&parallel_update::load(root)?)?);
            }
            crate::backfill_util::write_atomic(&shared, &serde_json::to_string(&files)?)?;
        }
        for c in coordinates {
            if service.is_some() {
                super::kis_reimport::operator::check_stop(&directory(root).join("runs").join(execution_id))?;
            }
            let permit = crate::series_ledger_store::runtime_write(root)?;
            permit.check_coordinate(Path::new(root), &c)?;
            let path = Path::new(root).join(&c);
            let lock = crate::backfill_util::file_lock(&path);
            let _guard = lock
                .try_lock()
                .map_err(|_| anyhow!("reset coordinate busy"))?;
            let mut r = if let Some(r) = read_reset(root, &c)? {
                anyhow::ensure!(
                    r.execution_id == execution_id,
                    "coordinate already reset by another execution"
                );
                r
            } else {
                crate::candle_wal::prepare_period_reset(root, &c, &permit)?;
                if let Some(expected) = expected {
                    anyhow::ensure!(expected.get(&c) == Some(&hash(&path)?), "reset inspected hash changed during WAL recovery: {c}");
                }
                anyhow::ensure!(
                    crate::candle_wal::readable(&path),
                    "reset refuses isolated coordinate"
                );
                let r = Reset {
                    execution_id: execution_id.into(),
                    coordinate: c.clone(),
                    old_sha: hash(&path)?,
                    wal_sha: hash(&crate::candle_wal::wal_path(root, &c))?,
                    stage: Stage::Intent,
                    receiving: true,
                    retirement: false,
                };
                save(root, &r)?;
                r
            };
            settle(root, &mut r, &permit, service, &mut step)?;
        }
        Ok(())
    })
}
/// Copy via a temporary file: a torn copy is retryable and never a verified backup.
fn copy(
    root: &str, r: &Reset, path: &Path, name: &str, expected: Option<&str>,
    step: &mut impl FnMut(&str) -> Result<()>,
) -> Result<()> {
    let dest = bundle_root(root)?
        .join(&r.execution_id)
        .join(crate::candle_csv::sha(r.coordinate.as_bytes()))
        .join(name);
    if let Some(expected) = expected {
        if hash(&dest)?.as_deref() != Some(expected) {
            anyhow::ensure!(
                hash(path)?.as_deref() == Some(expected),
                "reset source changed before copy"
            );
            crate::backfill_util::create_parent(&dest)?;
            let tmp = dest.with_extension("copying");
            fs::copy(path, &tmp)?;
            step("after_copy")?;
            fs::File::open(&tmp)?.sync_all()?;
            anyhow::ensure!(
                hash(&tmp)?.as_deref() == Some(expected),
                "reset copy hash mismatch"
            );
            fs::rename(tmp, &dest)?;
        }
        fs::File::open(&dest)?.sync_all()?;
        crate::backfill_util::sync_parent(&dest)?;
        anyhow::ensure!(
            hash(&dest)?.as_deref() == Some(expected),
            "reset backup mismatch"
        );
    }
    Ok(())
}
fn remove(path: &Path) -> Result<()> {
    match fs::remove_file(path) {
        Ok(()) => crate::backfill_util::sync_parent(path),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            if path.parent().is_some_and(|p| p.exists()) {
                crate::backfill_util::sync_parent(path)?;
            }
            Ok(())
        }
        Err(e) => Err(e.into()),
    }
}
// Same bounded GenerationBusy policy as the v2 writer: four attempts with
// 5/10/20 ms backoff. Only snapshot reads repeat; no copy, receipt or deletion.
fn retry_snapshot<T>(mut attempt: impl FnMut() -> Result<T>) -> Result<T> {
    for retry in 0..4 {
        match attempt() {
            Err(error) if retry < 3 && error.downcast_ref::<crate::series_ledger_store::StoreError>()
                .is_some_and(|e| e.kind == crate::series_ledger_store::ErrorKind::GenerationBusy) => {
                std::thread::sleep(std::time::Duration::from_millis(5 << retry));
            }
            result => return result,
        }
    }
    unreachable!()
}

fn read_snapshot(root: &str, coordinate: &str, permit: &RuntimeWritePermit) -> Result<Option<Value>> {
    permit.check_coordinate(Path::new(root), coordinate)?;
    let owner = crate::series_ledger_store::StoreHandle::for_registered_root(Path::new(root))?;
    // WAL preparation may have published metadata after permit acquisition.
    // Keep a fresh validated snapshot rather than infer absence from its old view.
    let view = crate::candle_wal::open_read_view_with_retry(&owner)?;
    Ok(match view.selection() {
        crate::series_ledger_store::StoreSelection::Legacy => Some(serde_json::to_value(
            view.legacy_full()?.series.into_iter().find(|s| s.store_ref == coordinate),
        )?),
        crate::series_ledger_store::StoreSelection::New => {
            // The existing coordinate reader validates this bucket's digest,
            // epoch, identity and payload binding. No all-market listing needed.
            if view.metadata_entry(coordinate)?.is_some() {
                Some(serde_json::to_value(view.coordinate(coordinate)?.envelope)?)
            } else {
                None
            }
        }
        crate::series_ledger_store::StoreSelection::NoStore => None,
    })
}

fn settle(
    root: &str,
    r: &mut Reset,
    permit: &RuntimeWritePermit,
    service: Option<&crate::candle_ingestion::CandleIngestionService>,
    step: &mut impl FnMut(&str) -> Result<()>,
) -> Result<()> {
    if r.stage == Stage::Settled {
        return Ok(());
    }
    let path = Path::new(root).join(&r.coordinate);
    let wal = crate::candle_wal::wal_path(root, &r.coordinate);
    if r.stage == Stage::Intent {
        step("intent")?;
        copy(root, r, &path, "canonical.csv", r.old_sha.as_deref(), step)?;
        copy(root, r, &wal, "retired.wal", r.wal_sha.as_deref(), step)?;
        let snapshot = retry_snapshot(|| read_snapshot(root, &r.coordinate, permit))?;
        let snapshot_path = bundle_root(root)?
            .join(&r.execution_id)
            .join(crate::candle_csv::sha(r.coordinate.as_bytes()))
            .join("ledger.json");
        crate::backfill_util::write_atomic(&snapshot_path, &serde_json::to_string(&snapshot)?)?;
        r.stage = Stage::Copied;
        save(root, r)?;
    }
    if r.stage == Stage::Copied {
        // Recheck both backup images even on restart; never restore/recreate CSV.
        copy(root, r, &path, "canonical.csv", r.old_sha.as_deref(), step)?;
        copy(root, r, &wal, "retired.wal", r.wal_sha.as_deref(), step)?;
        let current = hash(&path)?;
        anyhow::ensure!(
            current.is_none() || current == r.old_sha,
            "reset canonical conflict"
        );
        step("before_delete")?;
        remove(&path)?;
        crate::candle_wal::publish_commit(&path);
        step("after_delete")?;
        r.stage = Stage::Deleted;
        save(root, r)?;
    }
    if r.stage == Stage::Deleted {
        anyhow::ensure!(
            hash(&path)?.is_none(),
            "reset new canonical before settlement"
        );
        let current = hash(&wal)?;
        anyhow::ensure!(
            current.is_none() || current == r.wal_sha,
            "reset WAL conflict"
        );
        step("projection")?;
        match permit {
            RuntimeWritePermit::Legacy(p) => {
                crate::data_integrity_ledger::reset_period_coordinate(root, &r.coordinate, p)?
            }
            RuntimeWritePermit::New(p) => {
                crate::series_ledger_store::writer::reset_period_coordinate(root, &r.coordinate, p)?
            }
        }
        if r.coordinate.starts_with("candle-store/us/") {
            if r.retirement { crate::us_candle_store::retire_coordinate(root, &r.coordinate)?; }
            else { crate::us_candle_store::reset_coordinate_preserving_basis(root, &r.coordinate)?; }
        } else {
            reset_checkpoints(root, &r.coordinate, r.retirement)?;
        }
        if let Some(service) = service {
            service.retire_period_requests(&r.coordinate)?;
        } else {
            crate::candle_ingestion::reset_period_requests(root, &r.coordinate)?;
        }
        step("checkpoints")?;
        // Only the captured WAL generation is retired; no new writer is admitted yet.
        remove(&wal)?;
        // The immutable descriptor contains identity only. Keep it: permits may
        // cache its publication, and a later KIS WAL needs the same descriptor.
        r.stage = Stage::Settled;
        save(root, r)?;
        match permit {
            RuntimeWritePermit::Legacy(p) => p.clear_projection_pending(&r.coordinate),
            RuntimeWritePermit::New(p) => p.handle().set_projection_pending(&r.coordinate, None),
        }
        crate::candle_wal::publish_commit(&path);
    }
    Ok(())
}
pub(crate) fn recover_all(root: &str) -> Result<()> {
    let pending: Vec<_> = receipts(root)?
        .into_iter()
        .filter(|r| r.stage != Stage::Settled)
        .collect();
    if pending.is_empty() {
        return Ok(());
    }
    let maintenance = collection_gate::maintenance(root)?;
    maintenance.sync_scope(|| {
        for mut r in pending {
            // Explicit durable reset/deletion recovery also runs during automatic pause.
            let permit = crate::series_ledger_store::runtime_write(root)?;
            let lock = crate::backfill_util::file_lock(&Path::new(root).join(&r.coordinate));
            let _guard = lock
                .try_lock()
                .map_err(|_| anyhow!("reset recovery coordinate busy"))?;
            if let Err(error) = settle(root, &mut r, &permit, None, &mut |_| Ok(())) {
                crate::series_ledger_store::StoreHandle::for_registered_root(Path::new(root))?
                    .set_projection_pending(&r.coordinate, Some("period_reset_incomplete"));
                tracing::error!(coordinate = %r.coordinate, %error, "period reset recovery pending");
            }
        }
        Ok(())
    })
}
fn validate_receipt_coordinate(r: &Reset) -> Result<()> {
    if r.retirement { crate::candle_trash::validate_coordinate(&r.coordinate) } else { validate_coordinate(&r.coordinate) }
}
/// Internal settlement primitive. Public U30 input remains strictly domestic W/M/Y.
pub(crate) fn validate_settlement_coordinate(c: &str) -> Result<()> {
    validate_coordinate(c).or_else(|_| crate::candle_trash::validate_coordinate(c))
}
/// The caller owns retirement maintenance and TARGETS_LOCK. Unlike U30, retirement
/// does not replay a pending WAL or request recollection before making its copy.
pub(crate) fn retire(root: &str, execution_id: &str, coordinates: &[String], service: Option<&crate::candle_ingestion::CandleIngestionService>) -> Result<()> {
    retire_steps(root, execution_id, coordinates, service, |_| Ok(()))
}
fn retire_steps(root: &str, execution_id: &str, coordinates: &[String], service: Option<&crate::candle_ingestion::CandleIngestionService>, mut step: impl FnMut(&str)->Result<()>) -> Result<()> {
    validate_execution(execution_id)?;
    for c in coordinates {
        crate::candle_trash::validate_coordinate(c)?;
        let permit = crate::series_ledger_store::runtime_write(root)?;
        permit.check_coordinate(Path::new(root), c)?;
        let path = Path::new(root).join(c);
        let lock = crate::backfill_util::file_lock(&path);
        let _guard = lock.try_lock().map_err(|_| anyhow!("retirement coordinate busy"))?;
        let mut r = match read_reset(root,c)? {
            Some(r) if r.execution_id == execution_id => { anyhow::ensure!(r.retirement,"retirement mode mismatch"); r },
            prior => {
                anyhow::ensure!(prior.is_none_or(|r| r.stage == Stage::Settled), "prior reset unsettled");
                let r = Reset { execution_id:execution_id.into(), coordinate:c.clone(), old_sha:hash(&path)?,
                    wal_sha:hash(&crate::candle_wal::wal_path(root,c))?, stage:Stage::Intent, receiving:false, retirement:true };
                save(root,&r)?; r
            }
        };
        settle(root,&mut r,&permit,service,&mut step)?;
    }
    Ok(())
}
fn reset_checkpoints(root: &str, c: &str, retirement: bool) -> Result<()> {
    // KR/US by-id and index coordinates also hold period verification markers.
    // Clear the proof before legacy 4-part checkpoint cleanup can early-return.
    super::period_completion::invalidate_verified(root, c)?;
    let parts: Vec<_> = c.split('/').collect();
    if parts.len() != 4 {
        return Ok(());
    } // index uses ingestion checkpoints.
    let (venue, period, symbol) = (parts[1], parts[2], parts[3].trim_end_matches(".csv"));
    let key = completed_key(venue, symbol, period);
    super::remove_kis_backfill_checkpoint(root, &key);
    let checkpoint = parallel_update::checkpoint_lock(root);
    let _guard = checkpoint.lock().unwrap();
    if update_progress_path(root).try_exists()? {
        let mut progress = parallel_update::load(root)?;
        let retired_ids: std::collections::BTreeSet<_> = progress
            .coordinates
            .iter()
            .filter(|(_, s)| s.venue == venue && s.symbol == symbol && s.timeframe == period)
            .map(|(id, _)| id.clone())
            .collect();
        for state in progress
            .coordinates
            .values_mut()
            .filter(|s| s.venue == venue && s.symbol == symbol && s.timeframe == period)
        {
            if state.basis_change.is_none() && state.last_error_class == "basis_mismatch" {
                let detected_at = if state.last_seen_at.is_empty() {
                    state.first_seen_at.clone()
                } else {
                    state.last_seen_at.clone()
                };
                state.basis_change = Some(crate::basis_change::BasisChange {
                    detected_at,
                    ..Default::default()
                });
            }
            state.kis_pages = None;
            state.commit_intent = None;
            state.manual_retry_id = None;
            state.proof_ids.clear();
            state.next_retry_at = None;
            state.execution_state = UpdateExecutionState::Settled;
            state.coverage_state = UpdateCoverageState::MissingRetryable;
            state.last_error_class = "period_reset_receiving".into();
            state.resolved_at = None;
            if state.basis_change.is_some() {
                state.was_isolated = true;
            }
        }
        let marker_key = super::basis_marker_key(venue, symbol, period);
        if progress.coordinates.values().any(|state| {
            state.venue == venue && state.symbol == symbol && state.timeframe == period
        }) {
            progress.basis_markers.remove(&marker_key);
        } else if let Some(marker) = progress.basis_markers.get_mut(&marker_key) {
            if marker.basis_change.is_none() && marker.last_error_class == "basis_mismatch" {
                marker.basis_change = Some(crate::basis_change::BasisChange {
                    detected_at: if marker.last_seen_at.is_empty() {
                        marker.first_seen_at.clone()
                    } else {
                        marker.last_seen_at.clone()
                    },
                    ..Default::default()
                });
            }
            marker.execution_state = UpdateExecutionState::Settled;
            marker.coverage_state = UpdateCoverageState::MissingRetryable;
            marker.last_error_class = "period_reset_receiving".into();
            marker.resolved_at = None;
            if marker.basis_change.is_some() {
                marker.was_isolated = true;
            }
        }
        if retirement { progress.coordinates.retain(|_, s| !(s.venue == venue && s.symbol == symbol && s.timeframe == period)); }
        progress.period_exhausted.remove(&key);
        progress.failures.remove(&key);
        progress
            .alerts
            .retain(|_, a| !retired_ids.contains(&a.coordinate) && a.coordinate != key);
        if !progress.frozen_work_ref.is_empty() {
            let mut tasks: Vec<UpdateTask> =
                crate::candle_due::thaw_work(root, &progress.frozen_work_ref)?;
            tasks.retain(|t| t.key != key);
            progress.frozen_work_ref = crate::candle_due::freeze_work(root, &tasks)?;
            parallel_update::project(&mut progress, &tasks);
        }
        // The folded watermark retires old per-coordinate journals, retaining
        // physical-call/attempt counters. No old pending page can overlay it.
        crate::backfill_util::write_atomic(
            &update_progress_path(root),
            &serde_json::to_string(&progress)?,
        )?;
    }
    if progress_path(root).try_exists()? {
        let mut progress: BackfillProgress =
            serde_json::from_slice(&fs::read(progress_path(root))?)?;
        if progress.completed.remove(&key) {
            progress.done = progress.done.saturating_sub(1);
        }
        progress.minute_settled.remove(&key);
        if progress.current == key {
            progress.current.clear();
        }
        crate::backfill_util::write_atomic(
            &progress_path(root),
            &serde_json::to_string(&progress)?,
        )?;
        *PROGRESS.lock().unwrap() = None;
    }
    Ok(())
}
/// Called only after the existing KIS cursor proves range completion/exhaustion,
/// after raw-proof verification and page persistence (including a missing tail).
fn mark_receiving_done(root: &str, c: &str) -> Result<()> {
    if let Some(mut r) = read_reset(root, c)? {
        anyhow::ensure!(
            r.stage == Stage::Settled,
            "reset incomplete at KIS completion"
        );
        if r.receiving {
            // Release before flipping the receipt: if the process stops in
            // between, receiving=true makes the next completion retry release.
            clear_backfill_basis_for_coordinate(root, c)?;
            r.receiving = false;
            save(root, &r)?;
        }
        return Ok(());
    }
    Ok(())
}

/// BT #160: period_reset full reception completion releases any backfill basis
/// hold for the same KR coordinate through the shared marker-map cleanup.
fn clear_backfill_basis_for_coordinate(root: &str, c: &str) -> Result<()> {
    let parts: Vec<_> = c.split('/').collect();
    if let ["candle-store", venue @ ("krx" | "nxt" | "unified"), period, file] =
        parts.as_slice()
    {
        super::clear_backfill_basis_marker(root, venue, file.trim_end_matches(".csv"), period)?;
    }
    Ok(())
}

fn clear_basis_receiving_in_progress(
    progress: &mut UpdateProgress,
    venue: &str,
    period: &str,
    symbol: &str,
) -> bool {
    let mut changed = false;
    for state in progress.coordinates.values_mut().filter(|state| {
        state.venue == venue && state.symbol == symbol && state.timeframe == period
    }) {
        changed |= crate::basis_change::clear_pending(state);
    }
    changed |= super::clear_basis_markers_for(progress, venue, symbol, period);
    changed
}

pub(crate) fn finish_receiving(root: &str, c: &str) -> Result<()> {
    mark_receiving_done(root, c)?;
    clear_basis_receiving(root, c)
}

/// KIS worker path: clear the in-memory progress that is saved after the walk;
/// a disk read-modify-write here would be overwritten by the worker snapshot.
pub(crate) fn finish_receiving_progress(
    root: &str,
    c: &str,
    progress: &mut UpdateProgress,
) -> Result<()> {
    mark_receiving_done(root, c)?;
    let parts: Vec<_> = c.split('/').collect();
    if let ["candle-store", venue @ ("krx" | "nxt" | "unified"), period, file] =
        parts.as_slice()
    {
        clear_basis_receiving_in_progress(progress, venue, period, file.trim_end_matches(".csv"));
    }
    Ok(())
}

/// BT #150: only full reception clears a preserved period-reset basis change.
/// Failure/stop paths never call this, so the item stays in the list.
fn clear_basis_receiving(root: &str, c: &str) -> Result<()> {
    if c.starts_with("candle-store/us/") {
        return crate::us_candle_store::finish_period_reset(root, c);
    }
    let parts: Vec<_> = c.split('/').collect();
    let (venue, period, symbol) = match parts.as_slice() {
        ["candle-store", venue @ ("krx" | "nxt" | "unified"), period, file] => {
            (*venue, *period, file.trim_end_matches(".csv"))
        }
        _ => return Ok(()),
    };
    let checkpoint = parallel_update::checkpoint_lock(root);
    let _guard = checkpoint.lock().unwrap();
    if !update_progress_path(root).try_exists()? {
        return Ok(());
    }
    let mut progress = parallel_update::load(root)?;
    if clear_basis_receiving_in_progress(&mut progress, venue, period, symbol) {
        crate::backfill_util::write_atomic(
            &update_progress_path(root),
            &serde_json::to_string(&progress)?,
        )?;
    }
    Ok(())
}

#[cfg(test)]
#[path = "period_reset_tests.rs"]
mod tests;

// Pure decode for the audit's already-accounted, stamp-bound observation.
pub(crate) fn audit_ready(bytes: &[u8], coordinate: &str) -> Result<bool> {
    let r: Reset = serde_json::from_slice(bytes)?;
    anyhow::ensure!(r.coordinate == coordinate, "reset coordinate mismatch");
    validate_receipt_coordinate(&r)?;
    validate_execution(&r.execution_id)?;
    Ok(r.stage == Stage::Settled)
}
