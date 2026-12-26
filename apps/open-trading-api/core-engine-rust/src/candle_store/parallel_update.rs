//! MK-2 durable coordinate ownership. The checkpoint has one writer, workers
//! publish only their own coordinate, and the cursor is a contiguous projection.
use super::*;
use futures::{stream::FuturesUnordered, StreamExt};

// File writes are synchronous and atomic. A short process-wide mutex also covers
// non-worker/manual publications; no mutex guard survives an await.
#[cfg(not(test))]
static CHECKPOINT: LazyLock<Arc<Mutex<()>>> = LazyLock::new(Default::default);
pub(super) fn checkpoint_lock(_root: &str) -> Arc<Mutex<()>> {
    #[cfg(not(test))]
    {
        CHECKPOINT.clone()
    }
    #[cfg(test)]
    {
        // Independent test stores must not spend each other's wall windows on
        // synchronous IO. Same-store workers/manual writes still share one lock.
        static STORES: LazyLock<Mutex<HashMap<PathBuf, Arc<Mutex<()>>>>> =
            LazyLock::new(Default::default);
        let key = std::fs::canonicalize(_root).unwrap_or_else(|_| PathBuf::from(_root));
        STORES.lock().unwrap().entry(key).or_default().clone()
    }
}
// The worker handle is cloned into `spawn_blocking` for async checkpoint saves.
// Per-worker fallback deltas are shared through the same mutex. This alias keeps
// the existing `RefCell::new(Default::default())` test literal type-compatible
// with `Arc<Mutex<BTreeMap<..>>>` (`Mutex<T>` and `Arc<T>` are Default).
type RefCell<T> = Arc<Mutex<T>>;
#[derive(Clone)]
struct Worker {
    task: UpdateTask,
    tasks: Arc<Vec<UpdateTask>>,
    shared: Arc<Mutex<UpdateProgress>>,
    fallback: RefCell<BTreeMap<String, usize>>,
    scheduler_wait: std::time::Duration,
}
tokio::task_local! { static WORKER: Worker; }

/// BT #153(3): scheduler wait before a parallel worker gets its coordinate
/// lock and collection slot, included in the leg timing event.
pub(super) fn worker_scheduler_wait() -> Option<std::time::Duration> {
    WORKER.try_with(|worker| worker.scheduler_wait).ok()
}

pub(super) fn project(progress: &mut UpdateProgress, tasks: &[UpdateTask]) {
    progress.execution_counts.clear();
    progress.coverage_counts.clear();
    for task in tasks {
        if let Some(state) = progress.coordinates.get(&coordinate_id(progress, task)) {
            *progress
                .execution_counts
                .entry(state.execution_state.as_str().into())
                .or_default() += 1;
            *progress
                .coverage_counts
                .entry(state.coverage_state.as_str().into())
                .or_default() += 1;
        }
    }
    progress.done = tasks
        .iter()
        .take_while(|task| {
            progress
                .coordinates
                .get(&coordinate_id(progress, task))
                .is_some_and(|s| s.execution_state == UpdateExecutionState::Settled)
        })
        .count();
    progress.next_key = tasks
        .get(progress.done)
        .map(|t| t.key.clone())
        .unwrap_or_default();
    progress.errors = progress
        .coordinates
        .values()
        .filter(|s| s.was_isolated)
        .count();
    recompute_update_totals(progress);
}
pub(super) fn migrate(progress: &mut UpdateProgress, tasks: &[UpdateTask], prefix: usize) {
    for (i, task) in tasks.iter().enumerate() {
        let id = coordinate_id(progress, task);
        let bucket_id = task_bucket_id(progress, task);
        let old_success = !progress.coordinate_checkpoint && i < prefix;
        progress
            .coordinates
            .entry(id)
            .or_insert_with(|| UpdateCoordinateState {
                campaign_id: progress.campaign_id.clone(),
                asset: "equity".into(),
                market: "kr".into(),
                venue: task.venue.clone(),
                symbol: task.code.clone(),
                timeframe: task.period.clone(),
                bucket_id,
                execution_state: if old_success {
                    UpdateExecutionState::Settled
                } else {
                    UpdateExecutionState::Queued
                },
                coverage_state: if old_success {
                    UpdateCoverageState::CompleteLs
                } else {
                    UpdateCoverageState::MissingRetryable
                },
                source: if old_success {
                    "ls".into()
                } else {
                    String::new()
                },
                first_seen_at: progress.started_at.clone(),
                ..Default::default()
            });
    }
    progress.coordinate_checkpoint = true;
    project(progress, tasks);
}
// Each atomic coordinate record is authoritative after the snapshot watermark.
// A record carries absolute global fallback counts: overwriting an earlier record
// for the same coordinate cannot lose an increment during replay.
#[derive(Clone, Serialize, Deserialize)]
struct CoordinateRecord {
    revision: u64,
    id: String,
    state: UpdateCoordinateState,
    task_key: String,
    failure: Option<UpdateFailure>,
    alerts: BTreeMap<String, UpdateAlert>,
    fallback_counts: BTreeMap<String, usize>,
    stopped_because: String,
    #[serde(default)]
    breaker_retry_count: u32,
    #[serde(default)]
    breaker_next_retry_at: Option<String>,
    updated_at: String,
}
fn records_dir(root: &str, campaign: &str) -> PathBuf {
    store_dir(root)
        .join("update-coordinates")
        .join(crate::util::sha256_hex(campaign.as_bytes()))
}
// Called only after the replacement snapshot and its directory entry are durable,
// while CHECKPOINT is held. Workers use the same lock, so no live atomic write can
// own a .tmp here. Never remove current .json records, even below the watermark.
// No cleanup cursor is needed: a partial deletion is safe to retry at the next
// non-worker snapshot (including restart/resume). Status reads stay read-only.
pub(super) fn cleanup_obsolete(root: &str, campaign: &str) {
    if campaign.is_empty() {
        return;
    }
    fn report(path: &std::path::Path, result: std::io::Result<()>) {
        if let Err(error) = result {
            tracing::warn!(
                error_class = "update_journal_cleanup_failed",
                path = %path.display(), %error,
                "candle update journal cleanup deferred; will retry after next snapshot"
            );
        }
    }
    fn entries(dir: &std::path::Path) -> Vec<std::fs::DirEntry> {
        match std::fs::read_dir(dir) {
            Ok(entries) => entries
                .filter_map(|entry| match entry {
                    Ok(entry) => Some(entry),
                    Err(error) => {
                        report(dir, Err(error));
                        None
                    }
                })
                .collect(),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(error) => {
                report(dir, Err(error));
                Vec::new()
            }
        }
    }
    let current = records_dir(root, campaign);
    let journals = store_dir(root).join("update-coordinates");
    for entry in entries(&journals) {
        let path = entry.path();
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if path == current {
            // Only temps are abandoned; all current durable records stay intact.
            for temp in entries(&current) {
                if temp.path().extension().is_some_and(|ext| ext == "tmp") {
                    report(&temp.path(), std::fs::remove_file(temp.path()));
                }
            }
        } else if crate::util::is_valid_sha256_hex(&name) {
            // remove_dir_all does not follow symlinks. Do not traverse unrelated
            // names or any other candle-store data.
            let result = std::fs::remove_dir_all(&path);
            #[cfg(test)]
            if result.is_ok() && std::env::var("MK2_FIX2_CRASH_ROOT").as_deref() == Ok(root) {
                // Simulate process loss after only one obsolete directory is gone.
                std::process::exit(86);
            }
            report(&path, result);
        } else if path.extension().is_some_and(|ext| ext == "tmp") {
            report(&path, std::fs::remove_file(&path));
        }
    }
    // write_atomic uses _update.json.<pid>-<sequence>.tmp or
    // ._update.json.<pid>-<sequence>.tmp. Keep other writers'
    // temporaries (CSV, calendar markers, etc.) outside this ownership boundary.
    for entry in entries(&store_dir(root)) {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if (name.starts_with("_update.json.") || name.starts_with("._update.json."))
            && name.ends_with(".tmp")
        {
            report(&entry.path(), std::fs::remove_file(entry.path()));
        }
    }
}

impl CoordinateRecord {
    fn apply(self, progress: &mut UpdateProgress) {
        progress.coordinate_revision = self.revision;
        progress.coordinates.insert(self.id, self.state);
        if let Some(failure) = self.failure {
            progress.failures.insert(self.task_key, failure);
        }
        progress.alerts.extend(self.alerts);
        progress.fallback_counts = self.fallback_counts;
        if !self.stopped_because.is_empty() {
            progress.stopped_because = self.stopped_because;
            progress.retry_pending = true;
            if self.breaker_retry_count > 0 {
                progress.breaker_retry_count = self.breaker_retry_count;
            }
            if self.breaker_next_retry_at.is_some() {
                progress.breaker_next_retry_at = self.breaker_next_retry_at;
            }
        }
        progress.updated_at = self.updated_at;
    }
}
// BT #68: parsed coordinate records are cached by file signature (same pattern as
// the US store). Every lookup still stats the file, so atomic replacement,
// in-place rewrite and removal stay observable; only the re-parse is skipped.
type Stamp = crate::file_stamp::FileStamp;
fn stamp(path: &std::path::Path) -> std::io::Result<Stamp> {
    crate::file_stamp::FileStamp::read(path)
}
#[derive(Default)]
struct ReadCache {
    directory: PathBuf,
    records: HashMap<PathBuf, (Stamp, Arc<CoordinateRecord>)>,
}
static READ_CACHE: LazyLock<Mutex<Vec<ReadCache>>> = LazyLock::new(Default::default);
/// Per-test-thread parse counter so concurrent test stores do not pollute
/// each other's warm-load assertions.
#[cfg(test)]
pub(super) struct RecordParses;
#[cfg(test)]
std::thread_local! {
    static RECORD_PARSES_COUNT: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}
#[cfg(test)]
impl RecordParses {
    pub(super) fn load(&self, _order: std::sync::atomic::Ordering) -> usize {
        RECORD_PARSES_COUNT.with(std::cell::Cell::get)
    }
    pub(super) fn store(&self, value: usize, _order: std::sync::atomic::Ordering) {
        RECORD_PARSES_COUNT.with(|cell| cell.set(value));
    }
    fn increment(&self) {
        RECORD_PARSES_COUNT.with(|cell| cell.set(cell.get() + 1));
    }
}
#[cfg(test)]
pub(super) static RECORD_PARSES: RecordParses = RecordParses;

pub(super) fn load(root: &str) -> Result<UpdateProgress> {
    let path = update_progress_path(root);
    let bytes = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(UpdateProgress::default()),
        Err(e) => return Err(e).with_context(|| format!("read {}", path.display())),
    };
    let mut progress: UpdateProgress = match serde_json::from_slice(&bytes) {
        Ok(progress) => progress,
        Err(error) => {
            // The old loader treated legacy type mismatches (including a null
            // frozen_work_ref in pre-campaign state) as an empty checkpoint.
            // Keep that compatibility, but never discard coordinate authority.
            let legacy = serde_json::from_slice::<Value>(&bytes)
                .ok()
                .is_some_and(|v| {
                    matches!(
                        v.get("coordinate_checkpoint"),
                        None | Some(Value::Bool(false))
                    )
                });
            if legacy {
                return Ok(UpdateProgress::default());
            }
            return Err(error).with_context(|| format!("decode {}", path.display()));
        }
    };
    if !progress.coordinate_checkpoint {
        return Ok(progress);
    }
    let directory = records_dir(root, &progress.campaign_id);
    let entries = match std::fs::read_dir(&directory) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(progress),
        Err(e) => return Err(e.into()),
    };
    let mut caches = READ_CACHE.lock().unwrap();
    let index = if let Some(index) = caches.iter().position(|c| c.directory == directory) {
        index
    } else {
        if caches.len() == 4 {
            caches.remove(0);
        }
        caches.push(ReadCache { directory, ..Default::default() });
        caches.len() - 1
    };
    let cache = &mut caches[index].records;
    let mut seen = HashSet::new();
    let mut records = Vec::new();
    for entry in entries {
        let path = entry?.path();
        if path.extension().and_then(|s| s.to_str()) != Some("json") {
            continue;
        }
        let before = stamp(&path)?;
        let record = match cache.get(&path).filter(|(old, _)| old == &before) {
            Some((_, record)) => record.clone(),
            None => {
                #[cfg(test)]
                RECORD_PARSES.increment();
                let record: Arc<CoordinateRecord> =
                    Arc::new(serde_json::from_slice(&std::fs::read(&path)?)?);
                // A racing writer is safe to replay, but never cache under
                // metadata that describes different bytes.
                if before == stamp(&path)? {
                    cache.insert(path.clone(), (before, record.clone()));
                }
                record
            }
        };
        seen.insert(path);
        if record.revision > progress.coordinate_revision {
            records.push(record);
        }
    }
    cache.retain(|path, _| seen.contains(path));
    drop(caches);
    records.sort_by_key(|r| r.revision);
    if !records.is_empty() {
        for record in records {
            (*record).clone().apply(&mut progress);
        }
        let tasks: Vec<UpdateTask> = crate::candle_due::thaw_work(root, &progress.frozen_work_ref)?;
        project(&mut progress, &tasks);
    }
    Ok(progress)
}
// F3 pins the persisted coordinate revision as well as its state. Missing
// per-coordinate journals are legacy snapshots, identified by their watermark.
pub(super) fn revision(root: &str, progress: &UpdateProgress, id: &str) -> Result<u64> {
    let path = records_dir(root, &progress.campaign_id).join(format!(
        "{}.json",
        crate::util::sha256_hex(id.as_bytes())
    ));
    match std::fs::read(path) {
        Ok(bytes) => Ok(serde_json::from_slice::<CoordinateRecord>(&bytes)?.revision),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(progress.coordinate_revision),
        Err(e) => Err(e.into()),
    }
}

#[cfg(test)]
pub(super) async fn with_test_worker<T>(
    task: UpdateTask,
    tasks: Arc<Vec<UpdateTask>>,
    shared: Arc<Mutex<UpdateProgress>>,
    future: impl std::future::Future<Output = T>,
) -> T {
    let worker = Worker {
        task,
        tasks,
        shared,
        fallback: RefCell::new(Default::default()),
        scheduler_wait: std::time::Duration::ZERO,
    };
    WORKER.scope(worker, future).await
}

pub(super) fn save_worker(root: &str, local: &UpdateProgress) -> Option<Result<()>> {
    WORKER
        .try_with(|worker| save_worker_with(root, local, worker))
        .ok()
}

/// BT #147: production workers persist their coordinate record, fallback
/// deltas and (every 1024 revisions) the full checkpoint on the blocking pool so
/// the Tokio runtime can keep polling peer workers and HTTP requests.
pub(super) const SNAPSHOT_COMPACTION_REVISION_INTERVAL: u64 = 1024;
pub(super) async fn save_worker_async(root: &str, local: &UpdateProgress) -> Option<Result<()>> {
    let worker = WORKER.try_with(Clone::clone).ok()?;
    let root_owned = root.to_owned();
    let local_owned = local.clone();
    match tokio::task::spawn_blocking(move || {
        save_worker_with(&root_owned, &local_owned, &worker)
    })
    .await
    {
        Ok(result) => Some(result),
        Err(error) => Some(Err(anyhow::anyhow!(
            "save_worker_blocking_failed: {error}"
        ))),
    }
}

fn save_worker_with(root: &str, local: &UpdateProgress, worker: &Worker) -> Result<()> {
    let checkpoint = checkpoint_lock(root);
    let _guard = checkpoint.lock().unwrap();
    let id = coordinate_id(local, &worker.task);
    // Only the in-memory read/update holds `worker.shared`. Serialization and
    // fsync run after releasing it so parallel completions are not blocked by
    // this worker's disk writes.
    let record = {
        let merged = worker.shared.lock().unwrap();
        anyhow::ensure!(
            merged.campaign_id == local.campaign_id,
            "worker campaign changed"
        );
        let prior_calls = merged
            .coordinates
            .get(&id)
            .map_or(0, |s| s.kis_physical_calls);
        let next_calls = local
            .coordinates
            .get(&id)
            .map_or(0, |s| s.kis_physical_calls);
        anyhow::ensure!(
            kis_pages::execution_calls(&merged)
                + u64::from(next_calls.saturating_sub(prior_calls))
                <= kis_pages::EXECUTION_CAP,
            "cap_reached: KIS execution physical budget"
        );
        let previous = worker.fallback.lock().unwrap();
        let mut fallback_counts = merged.fallback_counts.clone();
        for (key, count) in &local.fallback_counts {
            *fallback_counts.entry(key.clone()).or_default() +=
                count.saturating_sub(*previous.get(key).unwrap_or(&0));
        }
        CoordinateRecord {
            revision: merged.coordinate_revision + 1,
            state: local
                .coordinates
                .get(&id)
                .context("worker coordinate missing")?
                .clone(),
            task_key: worker.task.key.clone(),
            failure: local.failures.get(&worker.task.key).cloned(),
            alerts: local
                .alerts
                .iter()
                .filter(|(_, a)| a.coordinate == id)
                .map(|(k, a)| (k.clone(), a.clone()))
                .collect(),
            fallback_counts,
            stopped_because: local.stopped_because.clone(),
            breaker_retry_count: local.breaker_retry_count,
            breaker_next_retry_at: local.breaker_next_retry_at.clone(),
            updated_at: Utc::now().to_rfc3339(),
            id,
        }
    };
    let path = records_dir(root, &local.campaign_id).join(format!(
        "{}.json",
        crate::util::sha256_hex(record.id.as_bytes())
    ));
    let encoded = serde_json::to_string(&record)?;
    crate::backfill_util::write_atomic(&path, &encoded)?;
    // At most ~1 GB of full snapshots for 8,612 normal two-save coordinates,
    // instead of ~120 GB. The coordinate file always lands BEFORE its watermark.
    let snapshot = {
        let mut merged = worker.shared.lock().unwrap();
        let mut previous = worker.fallback.lock().unwrap();
        record.apply(&mut merged);
        *previous = local.fallback_counts.clone();
        if merged.coordinate_revision % SNAPSHOT_COMPACTION_REVISION_INTERVAL == 0 {
            project(&mut merged, &worker.tasks);
            Some(merged.clone())
        } else {
            None
        }
    };
    if let Some(snapshot) = snapshot {
        let snapshot_json = serde_json::to_string(&snapshot)?;
        crate::backfill_util::write_atomic(&update_progress_path(root), &snapshot_json)?;
    }
    Ok(())
}
/// Sync form kept for tests; production callers use `recover_committed_async`.
#[cfg(test)]
pub(super) fn recover_committed(
    root: &str,
    progress: &mut UpdateProgress,
    task: &UpdateTask,
) -> Result<bool> {
    let Some(path) = recover_committed_path(root, progress, task)? else {
        return Ok(false);
    };
    let rows = crate::candle_csv::read(&path)?;
    recover_committed_apply(root, progress, task, rows)
}
/// BT #126: the committed CSV read runs on the blocking pool.
pub(super) async fn recover_committed_async(
    root: &str,
    progress: &mut UpdateProgress,
    task: &UpdateTask,
) -> Result<bool> {
    let Some(path) = recover_committed_path(root, progress, task)? else {
        return Ok(false);
    };
    let rows = crate::candle_csv::read_async(path).await?;
    recover_committed_apply(root, progress, task, rows)
}
fn recover_committed_path(
    root: &str,
    progress: &UpdateProgress,
    task: &UpdateTask,
) -> Result<Option<std::path::PathBuf>> {
    let id = coordinate_id(progress, task);
    let Some(state) = progress.coordinates.get(&id) else {
        return Ok(None);
    };
    if !matches!(
        state.execution_state,
        UpdateExecutionState::LsInflight | UpdateExecutionState::KisInflight
    ) {
        return Ok(None);
    }
    if state
        .kis_pages
        .as_ref()
        .is_some_and(|p| !p.cursor.finished() || p.cursor.label_unverified)
    {
        return Ok(None);
    }
    let Some(intent) = &state.commit_intent else {
        return Ok(None);
    };
    let path = csv_path(root, &task.venue, &task.period, &task.code);
    if !crate::candle_wal::collection_committed(root, &path, intent)? {
        return Ok(None);
    }
    Ok(Some(path))
}
fn recover_committed_apply(
    root: &str,
    progress: &mut UpdateProgress,
    task: &UpdateTask,
    rows: Vec<crate::candle_csv::Row>,
) -> Result<bool> {
    let id = coordinate_id(progress, task);
    let Some(state) = progress.coordinates.get(&id) else {
        return Ok(false);
    };
    let covered = if is_daily_family(&task.period) || task.catch_up.is_some() {
        stored_target_row(root, task, task_target_date(progress, task))
    } else {
        rows.iter().any(|r| {
            DateTime::from_timestamp(r.candle.ts, 0).is_some_and(|at| {
                update_bucket_id(&at.format("%Y-%m-%d").to_string(), &task.period)
                    == task_bucket_id(progress, task)
            })
        })
    };
    if !covered {
        return Ok(false);
    }
    let kis = state.execution_state == UpdateExecutionState::KisInflight;
    let proofs = rows
        .iter()
        .filter(|r| {
            !r.proof_id.is_empty() && row_in_target(r, task, task_target_date(progress, task))
        })
        .map(|r| r.proof_id.clone())
        .collect::<Vec<_>>();
    settle_task(
        progress,
        task,
        if kis {
            UpdateCoverageState::CompleteKis
        } else {
            UpdateCoverageState::CompleteLs
        },
        if kis { "kis" } else { "ls" },
        &proofs,
        &Utc::now().to_rfc3339(),
    );
    Ok(true)
}

pub(super) async fn run<E: UpdateExecutor>(
    root: &str,
    progress: &mut UpdateProgress,
    tasks: &[UpdateTask],
    executor: &E,
    timing: &UpdateTiming,
    started: std::time::Instant,
) -> Result<()> {
    // Reconcile committed intents before health admission: no provider send is
    // needed even if every key is now unavailable. No worker is running yet.
    let mut recovered = false;
    for task in tasks {
        let id = coordinate_id(progress, task);
        if progress.coordinates.get(&id).is_some_and(|s| {
            s.commit_intent.is_some()
                && matches!(
                    s.execution_state,
                    UpdateExecutionState::LsInflight | UpdateExecutionState::KisInflight
                )
        }) {
            let lock =
                collection_gate::coordinate_lock(root, &task.venue, &task.period, &task.code);
            let _guard = lock.lock().await;
            recovered |= recover_committed_async(root, progress, task).await?;
        }
    }
    if recovered {
        project(progress, tasks);
        save_update_progress_async(root, progress).await?;
    }
    let tasks = Arc::new(tasks.to_vec());
    let shared = Arc::new(Mutex::new(progress.clone()));
    let mut template = progress.clone();
    template.coordinates.clear();
    template.failures.clear();
    template.alerts.clear();
    template.frozen_tasks.clear();
    let changed = collection_gate::changed(root);
    let mut workers = FuturesUnordered::new();
    let mut pending: std::collections::VecDeque<_> = tasks.iter().cloned().collect();
    let mut stop = false;
    let mut failure = None;
    let mut exhausted = 0;
    let mut carry_resumed = false;
    let mut status_refresh = std::time::Instant::now();
    // BT #153(3): contended coordinates wait in a separate lock-wait list. Each
    // assignment round retries their locks first, without blocking peers.
    let mut lock_wait: Vec<UpdateTask> = Vec::new();
    let mut prelocked: HashMap<String, tokio::sync::OwnedMutexGuard<()>> = HashMap::new();
    let mut ready_at: HashMap<String, std::time::Instant> = tasks
        .iter()
        .map(|task| (task.key.clone(), std::time::Instant::now()))
        .collect();
    // BT #68: coordinates waiting for a persisted retry time hold neither their
    // coordinate lock nor a collection slot; peers overtake them meanwhile.
    let mut retry_wait: Vec<(DateTime<Utc>, UpdateTask)> = Vec::new();
    // BT #68: completion bookkeeping is O(1) per worker. The whole-checkpoint
    // clone + projection that used to run on every completion is O(n^2) in the
    // coordinate count; the full projection now runs only where it is consumed.
    let mut settled_total = tasks
        .iter()
        .filter(|task| {
            progress
                .coordinates
                .get(&coordinate_id(progress, task))
                .is_some_and(|s| s.execution_state == UpdateExecutionState::Settled)
        })
        .count();
    loop {
        let due_at = Utc::now();
        let mut index = 0;
        while index < retry_wait.len() {
            if retry_wait[index].0 <= due_at {
                let task = retry_wait.swap_remove(index).1;
                ready_at.insert(task.key.clone(), std::time::Instant::now());
                pending.push_front(task);
            } else {
                index += 1;
            }
        }
        let notified = changed.notified();
        tokio::pin!(notified);
        notified.as_mut().enable();
        if collection_gate::is_shutting_down(root) {
            stop = true;
        } else if collection_gate::automatic_collection_paused(root) {
            stop = true;
            progress.stopped_because = "collectors_paused".into();
        } else if let Some(reason) = super::update_yield_reason(root) {
            // BT #131: a later fire asked this overdue run to yield. No new
            // coordinate starts; running workers drain and the checkpoint is saved.
            stop = true;
            if progress.stopped_because.is_empty() {
                progress.stopped_because = reason.into();
            }
        }
        if timing.window.is_some_and(|w| tokio::time::Instant::from_std(started).elapsed() >= w) {
            stop = true;
            progress.stopped_because = "window_exceeded".into();
        }
        // Re-observe an unknown coordinator health result while MK-2 waits.
        // Refresh between worker groups: the one checkpoint writer publishes
        // the snapshot before any new worker copies it; no worker can clobber it.
        if !stop
            && workers.is_empty()
            && (!pending.is_empty() || !lock_wait.is_empty())
            && halt::selection_pending(progress)
            && status_refresh.elapsed() >= std::time::Duration::from_secs(1)
        {
            project(progress, &tasks);
            let mut status_executor = executor.fork().expect("forkable executor");
            halt::refresh_selection(root, progress, &mut status_executor).await?;
            shared.lock().unwrap().halt = progress.halt.clone();
            template.halt = progress.halt.clone();
            status_refresh = std::time::Instant::now();
        }
        if !stop
            && workers.is_empty()
            && (!pending.is_empty() || !lock_wait.is_empty())
            && halt::selection_pending(progress)
        {
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
            continue;
        }
        // Retry contended coordinate locks before assigning any new candidate.
        // Locked tasks stay in lock_wait and never block peers in pending.
        lock_wait.sort_by_key(|task| (update_period_rank(&task.period), task.key.clone()));
        let mut lock_index = 0;
        while lock_index < lock_wait.len()
            && !stop
            && workers.len() < collection_gate::cap()
        {
            let rank = update_period_rank(&lock_wait[lock_index].period);
            if pending
                .front()
                .is_some_and(|next| update_period_rank(&next.period) < rank)
            {
                break;
            }
            let task = &lock_wait[lock_index];
            let lock =
                collection_gate::coordinate_lock(root, &task.venue, &task.period, &task.code);
            if let Ok(coordinate) = lock.try_lock_owned() {
                let task = lock_wait.remove(lock_index);
                prelocked.insert(task.key.clone(), coordinate);
                let position = pending
                    .iter()
                    .position(|later| {
                        let later_rank = update_period_rank(&later.period);
                        later_rank > rank || (later_rank == rank && later.key > task.key)
                    })
                    .unwrap_or(pending.len());
                pending.insert(position, task);
            } else {
                lock_index += 1;
            }
        }
        let mut scanned = 0;
        let candidates = pending.len();

        while !stop && workers.len() < collection_gate::cap() && scanned < candidates {
            scanned += 1;
            // D·1m priority: retired minutes resume after D legs and before
            // the 1m/W/M/Y stages; W/M/Y tasks stay behind the 1m lane.
            if !carry_resumed
                && progress.periods.iter().any(|period| period == "1m")
                && pending.front().is_some_and(|task| {
                    update_period_rank(&task.period) >= 1
                })
            {
                if !workers.is_empty() {
                    break;
                }
                carry_resumed = true;
                // No worker is running here, so the shared copy is current. Work on
                // an up-to-date `progress`, then publish EVERYTHING the carry run
                // recorded (alerts, stop reason, coordinates...): the final
                // `*progress = shared.clone()` would otherwise erase it.
                {
                    let reason = progress.stopped_because.clone();
                    *progress = shared.lock().unwrap().clone();
                    if !reason.is_empty() { progress.stopped_because = reason; }
                }
                project(progress, &tasks);
                let mut carry_executor = executor.fork().expect("forkable executor");
                let carried = super::resume_retired_kr_minutes(
                    root, &mut carry_executor, timing, started, progress,
                ).await;
                *shared.lock().unwrap() = progress.clone();
                carried?;
                if !progress.stopped_because.is_empty() {
                    stop = true;
                    break;
                }
                continue;
            }
            let task = pending.pop_front().expect("pending candidate");
            let id = coordinate_id(progress, &task);
            if progress.coordinates[&id].execution_state == UpdateExecutionState::Settled {
                prelocked.remove(&task.key);
                ready_at.remove(&task.key);
                continue;
            }
            // Every consumer takes coordinate ownership BEFORE shared capacity.
            // Reserving a slot while waiting for a backfill's coordinate would
            // deadlock at one healthy key (backfill waits for that same slot).
            let coordinate = if let Some(coordinate) = prelocked.remove(&task.key) {
                coordinate
            } else {
                let lock =
                    collection_gate::coordinate_lock(root, &task.venue, &task.period, &task.code);
                match lock.try_lock_owned() {
                    Ok(coordinate) => coordinate,
                    Err(_) => {
                        if !lock_wait.iter().any(|waiting| waiting.key == task.key) {
                            lock_wait.push(task);
                        }
                        continue;
                    }
                }
            };
            // No coordinate is dispatched until it owns shared capacity. Backfill
            // and manual retry use the same registry through enter().
            let healthy = if executor.collection_state().is_some() {
                collection_gate::cap()
            } else {
                #[cfg(test)]
                {
                    executor.fixture_keys()
                }
                #[cfg(not(test))]
                {
                    0
                }
            };
            if collection_gate::is_shutting_down(root) {
                stop = true;
                break;
            }
            if collection_gate::automatic_collection_paused(root) {
                stop = true;
                progress.stopped_because = "collectors_paused".into();
                pending.push_front(task);
                break;
            }
            if let Some(reason) = super::update_yield_reason(root) {
                stop = true;
                if progress.stopped_because.is_empty() {
                    progress.stopped_because = reason.into();
                }
                pending.push_front(task);
                break;
            }
            if timing.window.is_some_and(|w| tokio::time::Instant::from_std(started).elapsed() >= w) {
                pending.push_front(task);
                break;
            }
            let Some(slot) =
                collection_gate::try_enter(root, &task.period, healthy, collection_gate::cap())
            else {
                pending.push_front(task);
                break;
            };
            let scheduler_wait = ready_at
                .remove(&task.key)
                .map(|ready| ready.elapsed())
                .unwrap_or_default();
            let mut local = template.clone();
            local
                .coordinates
                .insert(id.clone(), progress.coordinates[&id].clone());
            if let Some(failure) = progress.failures.get(&task.key) {
                local.failures.insert(task.key.clone(), failure.clone());
            }
            local.alerts.extend(
                progress
                    .alerts
                    .iter()
                    .filter(|(_, a)| a.coordinate == id)
                    .map(|(k, a)| (k.clone(), a.clone())),
            );
            local.fallback_counts = progress.fallback_counts.clone();
            let worker = Worker {
                task: task.clone(),
                tasks: tasks.clone(),
                shared: shared.clone(),
                fallback: RefCell::new(Mutex::new(local.fallback_counts.clone())),
                scheduler_wait,
            };
            let mut exec = executor.fork().expect("forkable executor");
            workers.push(async move {
                let _coordinate = coordinate;
                let _slot = slot;
                WORKER
                    .scope(worker, async move {
                        let result = run_one_update_task(
                            root, &mut local, &task, &mut exec, timing, started,
                        )
                        .await;
                        save_update_progress_async(root, &local).await?;
                        if !timing.throttle.is_zero() {
                            tokio::select! {
                                _ = collection_gate::wait_for_shutdown(root) => {},
                                _ = tokio::time::sleep(timing.throttle) => {}
                            }
                        }
                        result.map(|r| (id, task, r))
                    })
                    .await
            });
        }
        let wait = {
            let normal = wait_duration(timing, started);
            if lock_wait.is_empty() {
                normal
            } else {
                normal.min(std::time::Duration::from_millis(50))
            }
        };
        if workers.is_empty() {
            if stop || (pending.is_empty() && lock_wait.is_empty() && retry_wait.is_empty()) {
                break;
            }
            tokio::select! {
                _ = &mut notified => {},
                _ = tokio::time::sleep(wait) => {},
            }
            continue;
        }
        tokio::select! {
            result = workers.next() => {
                let result = result.expect("worker");
                match &result {
                    Ok((id, task, _)) => absorb_completion(progress, &shared.lock().unwrap(), id, &task.key),
                    Err(_) => {
                        let reason = progress.stopped_because.clone();
                        *progress = shared.lock().unwrap().clone();
                        project(progress, &tasks);
                        if !reason.is_empty() { progress.stopped_because = reason; }
                    }
                }
                if let Ok((id, _, TaskDisposition::Settled)) = &result {
                    if progress.coordinates.get(id).is_some_and(|s| s.execution_state == UpdateExecutionState::Settled) {
                        settled_total += 1;
                    }
                }
                match result {
                    Ok((id, task, TaskDisposition::RetryWait)) => {
                        let due = progress
                            .coordinates
                            .get(&id)
                            .and_then(|state| state.next_retry_at.as_deref())
                            .and_then(|at| DateTime::parse_from_rfc3339(at).ok())
                            .map(|at| at.with_timezone(&Utc))
                            .unwrap_or_else(Utc::now);
                        retry_wait.push((due, task));
                    }
                    Ok((id, _, TaskDisposition::Settled)) => {
                        let transient = progress.coordinates.get(&id).is_some_and(|s| {
                            s.source == "kis"
                                && !s.coverage_state.is_complete()
                                && s.last_error_class == "provider_transient"
                        });
                        exhausted = if transient { exhausted + 1 } else { 0 };
                        if exhausted == 3 && settled_total < tasks.len() {
                            let state = &progress.coordinates[&id];
                            let bucket = state.bucket_id.clone();
                            let proofs = state.proof_ids.clone();
                            let now = Utc::now();
                            record_alert(progress, &id, &bucket, "provider_global", "critical", None, &proofs, &now.to_rfc3339());
                            super::open_provider_breaker(progress, now);
                            // Peer completions must preserve the breaker alert
                            // without clobbering alerts other in-flight workers
                            // already published to the shared checkpoint.
                            let mut shared_progress = shared.lock().unwrap();
                            for (key, alert) in &progress.alerts {
                                shared_progress
                                    .alerts
                                    .entry(key.clone())
                                    .and_modify(|existing| {
                                        if alert.count >= existing.count {
                                            *existing = alert.clone();
                                        }
                                    })
                                    .or_insert_with(|| alert.clone());
                            }
                            shared_progress.stopped_because = progress.stopped_because.clone();
                            shared_progress.retry_pending = progress.retry_pending;
                            shared_progress.breaker_retry_count = progress.breaker_retry_count;
                            shared_progress.breaker_next_retry_at = progress.breaker_next_retry_at.clone();
                            stop = true;
                        }
                    }
                    Ok(_) => stop = true,
                    Err(error) => { failure = Some(error); stop = true; }
                }
                if !progress.stopped_because.is_empty() { stop = true; }
            }
            _ = &mut notified, if !stop => {}
            _ = tokio::time::sleep(wait), if !stop => {}
        }
    }
    {
        let reason = progress.stopped_because.clone();
        *progress = shared.lock().unwrap().clone();
        if !reason.is_empty() { progress.stopped_because = reason; }
    }
    project(progress, &tasks);
    if progress.done == progress.total && progress.stopped_because == "window_exceeded" {
        progress.stopped_because.clear();
    }
    if let Some(error) = failure {
        return Err(error);
    }
    Ok(())
}
// Copy only what one finished worker published into the shared checkpoint:
// its coordinate, failure, alerts, the global fallback counters and the stop
// reason. Exactly the fields `CoordinateRecord::apply` writes.
fn absorb_completion(progress: &mut UpdateProgress, shared: &UpdateProgress, id: &str, key: &str) {
    progress.coordinate_revision = shared.coordinate_revision;
    if let Some(state) = shared.coordinates.get(id) {
        progress.coordinates.insert(id.to_string(), state.clone());
    }
    if let Some(failure) = shared.failures.get(key) {
        progress.failures.insert(key.to_string(), failure.clone());
    }
    for (alert_key, alert) in shared.alerts.iter().filter(|(_, a)| a.coordinate == id) {
        progress.alerts.insert(alert_key.clone(), alert.clone());
    }
    progress.fallback_counts = shared.fallback_counts.clone();
    progress.updated_at = shared.updated_at.clone();
    progress.retry_pending = shared.retry_pending;
    if progress.stopped_because.is_empty() {
        progress.stopped_because = shared.stopped_because.clone();
    }
}
fn wait_duration(timing: &UpdateTiming, started: std::time::Instant) -> std::time::Duration {
    let refresh = std::time::Duration::from_secs(1);
    timing
        .window
        .map(|w| w.saturating_sub(tokio::time::Instant::from_std(started).elapsed()).min(refresh))
        .unwrap_or(refresh)
}
pub(super) fn in_worker() -> bool {
    WORKER.try_with(|_| ()).is_ok()
}

// Completion references only this target; historical row evidence remains in
// CSV/WAL. Copying every historical proof into every checkpoint is unbounded.
pub(super) fn row_in_target(row: &crate::candle_csv::Row, task: &UpdateTask, target: &str) -> bool {
    let Some(at) = DateTime::from_timestamp(row.candle.ts, 0) else {
        return false;
    };
    let date = if minute_ncnt(&task.period).is_some() {
        at.with_timezone(&crate::util::kst_offset()).date_naive()
    } else {
        at.date_naive()
    };
    let bucket = update_bucket_id(&date.to_string(), &task.period);
    if let Some(plan) = &task.catch_up {
        return date.to_string() >= plan.start && date.to_string() <= plan.end;
    }
    bucket == update_bucket_id(target, &task.period)
}

#[cfg(test)]
#[path = "parallel_update_fix1_tests.rs"]
mod fix1_tests;

#[cfg(test)]
mod cleanup_tmp_tests {
    use super::*;

    #[test]
    fn d579_cleanup_obsolete_removes_dot_and_plain_update_json_tmp_only() {
        let dir = crate::test_temp::TestTempDir::new("d579-cleanup-tmp");
        let root = dir.as_str();
        let store = store_dir(root);
        std::fs::create_dir_all(&store).unwrap();

        let plain_tmp = store.join("_update.json.1234-1.tmp");
        let dot_tmp = store.join("._update.json.1234-2.tmp");
        let live_checkpoint = store.join("_update.json");
        let other_tmp = store.join("005930.csv.tmp");
        for path in [&plain_tmp, &dot_tmp, &live_checkpoint, &other_tmp] {
            std::fs::write(path, b"test").unwrap();
        }

        cleanup_obsolete(root, "active-campaign");

        assert!(!plain_tmp.exists(), "_update.json.*.tmp must be removed");
        assert!(!dot_tmp.exists(), "._update.json.*.tmp must be removed");
        assert!(live_checkpoint.exists(), "_update.json must be preserved");
        assert!(other_tmp.exists(), "unrelated .tmp must be preserved");
    }
}
