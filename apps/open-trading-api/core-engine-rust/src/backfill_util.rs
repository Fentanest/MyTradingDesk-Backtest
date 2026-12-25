//! Shared backfill/store scaffolding for the persistent stores
//! (`candle_store`, `investor_flow_store`).
//!
//! Both stores grew the same slow-crawl infrastructure independently: a
//! RUNNING-flag spawn guard, `_progress.json` checkpoint read/write, atomic
//! write-then-rename CSV persistence, per-call fetch timeouts and per-file
//! write locks. The candle store's copy hardened over several incidents
//! (2026-07-10 frozen updater, 2026-07-22 hung fetch holding RUNNING); this
//! module extracts the behavior-identical pieces so the investor-flow store
//! (and any future store) gets the same hardening instead of a stale fork.
//! The progress JSON *shapes* stay per-store (they differ field-by-field:
//! periods/minute_settled vs depth_days) — only the generic read/write
//! mechanics are shared here.
//! N7-D: rename alone was rejected as a durability boundary. Sync the temporary
//! file before publication and its parent directory afterwards; propagate errors.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex, OnceLock};

use anyhow::{Context, Result};

/// Finite per-call bounds on upstream fetches, so ONE hung LS/KIS connection
/// can never freeze a crawl / hold a RUNNING flag forever (incident 2026-07-22:
/// the candle backfill hung on a chart call with no per-call timeout and held
/// the run lock for hours). Sized to stay far above any LEGITIMATE call:
/// - RANGED: an LS fetch that self-paginates a bounded window (t8451 caps at 40
///   pages, the updater's ~7-day t8452 window is a handful of pages, one t1702
///   window is a single paced call + backoff retries; worst legit
///   ≈ pages × shared 1.1s pace + throttle-backoff retries ≪ 5 min).
/// - DEEP: the candle backfill's full ~1-year t8452 walk (≤600 pages × the
///   GLOBAL 1.1s `pace()` gate ≈ 11 min legit best case, more under pace
///   contention with the concurrent updater) — generous but finite.
pub const FETCH_TIMEOUT_RANGED: std::time::Duration = std::time::Duration::from_secs(300);
pub const FETCH_TIMEOUT_DEEP: std::time::Duration = std::time::Duration::from_secs(1800);

/// Run `fut` under `limit`. On timeout: warn-log and surface an Err — callers
/// count it as an error for that symbol and CONTINUE the crawl (the symbol is
/// never marked completed, so a later run retries it).
pub async fn timed_fetch<T>(
    limit: std::time::Duration,
    what: &str,
    fut: impl std::future::Future<Output = Result<T>>,
) -> Result<T> {
    match tokio::time::timeout(limit, fut).await {
        Ok(res) => res,
        Err(_) => {
            tracing::warn!("fetch timed out after {}s: {what}", limit.as_secs());
            anyhow::bail!("fetch timed out after {}s: {what}", limit.as_secs())
        }
    }
}

/// Per-file async locks serializing every read→merge→write-then-rename of ONE
/// store file. Two concurrent writers on the SAME file (backfill vs updater vs
/// an on-demand API merge) each do read-merge-write; without the lock the last
/// writer silently drops the other's freshly appended rows (the write itself is
/// already atomic via rename, so the hazard is lost rows, not a torn file).
/// Different files proceed concurrently; the same file serializes. The outer std
/// Mutex only guards the map lookup and is never held across an await; each task
/// holds at most one per-file lock at a time and no upstream fetch / `pace()`
/// await happens inside the critical section — so no lock-ordering cycle and no
/// deadlock is possible. The map is process-global and keyed by full path, so
/// candle and investor-flow store files never collide.
/// 데이터 루트·시장(`lane`)별로 지금 돌고 있는 정기 갱신 작업 수(PLAN-v0.3 NB1). 시드·딥닝
/// 백필은 같은 루트·시장의 정기 갱신이 돌면 레그 경계에서 양보한다. 루트별이라 다른
/// 루트(시험 고정물)의 갱신에는 양보하지 않는다.
static REGULAR_UPDATES: OnceLock<Mutex<std::collections::BTreeMap<String, usize>>> = OnceLock::new();

fn regular_updates() -> &'static Mutex<std::collections::BTreeMap<String, usize>> {
    REGULAR_UPDATES.get_or_init(Default::default)
}

/// Wakes yielding backfills the moment any regular update ends, so they do not
/// sit out a whole poll period (BT #137). Waiters re-check their own lane.
static REGULAR_UPDATE_ENDED: tokio::sync::Notify = tokio::sync::Notify::const_new();

pub(crate) struct RegularUpdateMark(String);

impl RegularUpdateMark {
    pub(crate) fn new(lane: &str, root: &str) -> Self {
        let key = format!("{lane}|{root}");
        if let Ok(mut marks) = regular_updates().lock() {
            *marks.entry(key.clone()).or_default() += 1;
        }
        Self(key)
    }
}

impl Drop for RegularUpdateMark {
    fn drop(&mut self) {
        if let Ok(mut marks) = regular_updates().lock() {
            if let Some(count) = marks.get_mut(&self.0) {
                *count = count.saturating_sub(1);
                if *count == 0 {
                    marks.remove(&self.0);
                }
            }
        }
        REGULAR_UPDATE_ENDED.notify_waiters();
    }
}

pub(crate) fn regular_update_active(lane: &str, root: &str) -> bool {
    regular_updates()
        .lock()
        .map(|marks| marks.contains_key(&format!("{lane}|{root}")))
        .unwrap_or(false)
}

/// 정기 갱신이 끝날 때까지 레그 경계에서 기다린다(체크포인트는 그대로 이어 간다).
/// 일시정지·종료(drain·SIGTERM)에도 즉시 돌려보내 호출자가 협력 종료할 수 있게 한다.
pub(crate) async fn yield_to_regular_update(lane: &str, root: &str, what: &str) {
    use crate::candle_store::collection_gate;
    let mut announced = false;
    loop {
        // Register before the condition check so an end/pause/shutdown landing
        // in between is not lost.
        let changed = collection_gate::changed(root);
        let changed = changed.notified();
        tokio::pin!(changed);
        changed.as_mut().enable();
        let ended = REGULAR_UPDATE_ENDED.notified();
        tokio::pin!(ended);
        ended.as_mut().enable();
        if !regular_update_active(lane, root)
            || collection_gate::is_shutting_down(root)
            || collection_gate::automatic_collection_paused(root)
        {
            break;
        }
        if !announced {
            tracing::info!("{lane} candle {what}: 정기 갱신이 돌고 있어 레그 경계에서 양보한다");
            announced = true;
        }
        tokio::select! {
            _ = collection_gate::wait_for_shutdown(root) => {}
            _ = &mut changed => {}
            _ = &mut ended => {}
            _ = tokio::time::sleep(std::time::Duration::from_secs(5)) => {}
        }
    }
    if announced {
        tracing::info!("{lane} candle {what}: 양보를 마치고 이어 간다");
    }
}

// ---------------------------------------------------------------------------
// BT #131 / #67: shared update-run lease (KR and US). One place records which
// update run holds a lane's UPDATE_RUNNING flag, lets a later scheduled fire
// request that an overdue (older-target) run yield, and exposes what the
// scheduler deferred, so a fire is never lost silently. State is keyed by
// (lane, canonical data root): parallel fixtures never see each other.
// ---------------------------------------------------------------------------

#[allow(dead_code)] // slice budget is wired by BT #67 (US); KR uses Superseded only
/// Why an active run is asked to stop starting new work and checkpoint.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum UpdateYieldReason {
    /// A later scheduled fire found this run's target date overdue.
    Superseded { by_venue: String, fire_date: chrono::NaiveDate, requested_at: String },
    /// A later same-day venue fire (e.g. NXT 20:30 while KRX 20:10 runs) asked
    /// the active campaign to checkpoint and yield so it can merge the new venue.
    SameDayMerge { by_venue: String, fire_date: chrono::NaiveDate, requested_at: String },
    /// The run used up its per-slice item/time budget (US daily_retries, #67).
    SliceBudget { items_done: usize, elapsed_ms: u64 },
}

impl UpdateYieldReason {
    /// `stopped_because` text. `superseded*` is recognised by ingestion observability.
    pub(crate) fn stopped_because(&self) -> &'static str {
        match self {
            Self::Superseded { .. } => "superseded:next_scheduled_fire",
            Self::SameDayMerge { .. } => "yielded:same_day_merge",
            Self::SliceBudget { .. } => "slice_budget",
        }
    }
}

#[allow(dead_code)] // slice budget is wired by BT #67 (US); KR uses Superseded only
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct UpdateSliceBudget {
    pub max_items: Option<usize>,
    pub max_duration: Option<std::time::Duration>,
}

#[allow(dead_code)] // slice budget is wired by BT #67 (US); KR uses Superseded only
struct ActiveRun {
    campaign_id: String,
    target_date: Option<chrono::NaiveDate>,
    venues: Vec<String>,
    slice_budget: Option<UpdateSliceBudget>,
    started: std::time::Instant,
    yield_reason: Option<UpdateYieldReason>,
}

#[derive(Clone, Debug, Default, serde::Serialize)]
pub(crate) struct DeferredFire {
    pub venue: String,
    pub fire_date: String,
    pub reason: String,
    pub active_campaign_id: String,
    pub active_target_date: String,
    pub at: String,
}

#[derive(Clone, Debug, Default, serde::Serialize)]
pub(crate) struct TakeoverRecord {
    pub superseded_campaign_id: String,
    pub superseded_target_date: String,
    pub by_venue: String,
    pub fire_date: String,
    pub requested_at: String,
    pub completed_at: Option<String>,
}

#[derive(Default)]
struct LaneState {
    active: Option<ActiveRun>,
    last_deferred: Option<DeferredFire>,
    last_takeover: Option<TakeoverRecord>,
    released: Arc<tokio::sync::Notify>,
    /// A slice-budget yield left work behind: the next tick of this lane/root
    /// gives the other pending work (period resume) the first turn.
    yielded_turn: bool,
}

static LEASES: OnceLock<Mutex<HashMap<String, LaneState>>> = OnceLock::new();

fn with_lane<R>(lane: &str, root: &str, f: impl FnOnce(&mut LaneState) -> R) -> R {
    let key = format!(
        "{lane}|{}",
        crate::candle_store::collection_gate::canonical_root_path(root).to_string_lossy()
    );
    let mut all = LEASES
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    f(all.entry(key).or_default())
}

/// Record that a run of this lane/root yielded its turn with work still pending.
pub(crate) fn mark_yielded_turn(lane: &str, root: &str) {
    with_lane(lane, root, |s| s.yielded_turn = true);
}

/// Consume the yielded-turn mark (true at most once per `mark_yielded_turn`).
pub(crate) fn take_yielded_turn(lane: &str, root: &str) -> bool {
    with_lane(lane, root, |s| std::mem::take(&mut s.yielded_turn))
}

/// Notified whenever a run lease of this lane/root ends.
pub(crate) fn gate_released(lane: &str, root: &str) -> Arc<tokio::sync::Notify> {
    with_lane(lane, root, |s| s.released.clone())
}

/// RAII registration of the active run. Dropping it (finish, error, panic)
/// removes the run and wakes anyone waiting for the lane's gate.
pub(crate) struct UpdateRunLease {
    lane: String,
    root: String,
}

impl UpdateRunLease {
    pub(crate) fn acquire(
        lane: &str,
        root: &str,
        campaign_id: &str,
        target_date: Option<chrono::NaiveDate>,
        venues: &[String],
        slice_budget: Option<UpdateSliceBudget>,
    ) -> Self {
        with_lane(lane, root, |s| {
            s.active = Some(ActiveRun {
                campaign_id: campaign_id.to_string(),
                target_date,
                venues: venues.to_vec(),
                slice_budget,
                started: std::time::Instant::now(),
                yield_reason: None,
            });
        });
        Self { lane: lane.to_string(), root: root.to_string() }
    }

    #[allow(dead_code)] // slice budget is wired by BT #67 (US); KR uses Superseded only
    /// Checked at the same safe points as the pause gate: a takeover request wins,
    /// then the slice budget (`items_done` counts items settled in this run).
    pub(crate) fn should_yield(&self, items_done: usize) -> Option<UpdateYieldReason> {
        with_lane(&self.lane, &self.root, |s| {
            let active = s.active.as_ref()?;
            if let Some(reason) = &active.yield_reason {
                return Some(reason.clone());
            }
            let budget = active.slice_budget?;
            let elapsed = active.started.elapsed();
            let over_items = budget.max_items.is_some_and(|max| items_done >= max);
            let over_time = budget.max_duration.is_some_and(|max| elapsed >= max);
            if over_items || over_time {
                Some(UpdateYieldReason::SliceBudget { items_done, elapsed_ms: elapsed.as_millis() as u64 })
            } else {
                None
            }
        })
    }
}

impl Drop for UpdateRunLease {
    fn drop(&mut self) {
        let released = with_lane(&self.lane, &self.root, |s| {
            s.active = None;
            s.released.clone()
        });
        released.notify_waiters();
    }
}

/// The takeover/yield request pending for the lane's active run, if any.
pub(crate) fn is_yield_requested(lane: &str, root: &str) -> Option<UpdateYieldReason> {
    with_lane(lane, root, |s| s.active.as_ref().and_then(|a| a.yield_reason.clone()))
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum TakeoverRequest {
    Requested,
    AlreadyRequested,
    /// The active run is not older than the fire; it keeps the gate.
    NotOverdue,
    /// Nothing registered holds the gate (admission, or a foreign holder).
    NoActiveRun,
}

/// Latch a takeover when the active run's target date is older than `fire_date`
/// (or equal to it when `inclusive`: the fire's own next fire time already passed).
/// A same-day run is never preempted. `wake` interrupts the run's wait loop.
pub(crate) fn request_overdue_takeover(
    lane: &str,
    root: &str,
    fire_date: chrono::NaiveDate,
    inclusive: bool,
    by_venue: &str,
    now_rfc3339: &str,
    wake: Option<&tokio::sync::Notify>,
) -> TakeoverRequest {
    let outcome = with_lane(lane, root, |s| {
        let Some(active) = s.active.as_mut() else { return TakeoverRequest::NoActiveRun };
        let overdue = match active.target_date {
            Some(target) => target < fire_date || (inclusive && target == fire_date),
            None => false,
        };
        if !overdue {
            return TakeoverRequest::NotOverdue;
        }
        if active.yield_reason.is_some() {
            return TakeoverRequest::AlreadyRequested;
        }
        active.yield_reason = Some(UpdateYieldReason::Superseded {
            by_venue: by_venue.to_string(),
            fire_date,
            requested_at: now_rfc3339.to_string(),
        });
        let record = TakeoverRecord {
            superseded_campaign_id: active.campaign_id.clone(),
            superseded_target_date: active.target_date.map(|d| d.to_string()).unwrap_or_default(),
            by_venue: by_venue.to_string(),
            fire_date: fire_date.to_string(),
            requested_at: now_rfc3339.to_string(),
            completed_at: None,
        };
        s.last_takeover = Some(record);
        TakeoverRequest::Requested
    });
    if outcome == TakeoverRequest::Requested {
        if let Some(wake) = wake {
            wake.notify_waiters();
        }
    }
    outcome
}

/// BT #68: a later same-day venue fire asks the active same-day campaign to
/// checkpoint and yield so the later fire can extend it with its venue. Venues
/// already in the campaign, different target dates and an existing yield
/// request never latch a new yield (and overdue takeovers are never downgraded).
/// Only the cooperative yield latch changes: no overdue-takeover record is made.
pub(crate) fn request_same_day_merge_yield(
    lane: &str,
    root: &str,
    fire_date: chrono::NaiveDate,
    by_venue: &str,
    now_rfc3339: &str,
    wake: Option<&tokio::sync::Notify>,
) -> TakeoverRequest {
    let outcome = with_lane(lane, root, |s| {
        let Some(active) = s.active.as_mut() else { return TakeoverRequest::NoActiveRun };
        if active.target_date != Some(fire_date)
            || active.venues.iter().any(|v| v.eq_ignore_ascii_case(by_venue))
        {
            return TakeoverRequest::NotOverdue;
        }
        if active.yield_reason.is_some() {
            return TakeoverRequest::AlreadyRequested;
        }
        active.yield_reason = Some(UpdateYieldReason::SameDayMerge {
            by_venue: by_venue.to_string(),
            fire_date,
            requested_at: now_rfc3339.to_string(),
        });
        TakeoverRequest::Requested
    });
    if outcome == TakeoverRequest::Requested {
        if let Some(wake) = wake {
            wake.notify_waiters();
        }
    }
    outcome
}

/// The new campaign that replaced a superseded/expired one has started.
pub(crate) fn complete_takeover(lane: &str, root: &str, now_rfc3339: &str) {
    with_lane(lane, root, |s| {
        if let Some(record) = s.last_takeover.as_mut().filter(|r| r.completed_at.is_none()) {
            record.completed_at = Some(now_rfc3339.to_string());
        }
    });
}

/// A takeover that needed no request (an expired crash checkpoint was replaced).
pub(crate) fn record_completed_takeover(lane: &str, root: &str, record: TakeoverRecord) {
    with_lane(lane, root, |s| s.last_takeover = Some(record));
}

/// A scheduled fire could not start. Recorded so it is never lost silently.
pub(crate) fn record_deferred_fire(
    lane: &str,
    root: &str,
    venue: &str,
    fire_date: chrono::NaiveDate,
    reason: &str,
    now_rfc3339: &str,
) {
    with_lane(lane, root, |s| {
        s.last_deferred = Some(DeferredFire {
            venue: venue.to_string(),
            fire_date: fire_date.to_string(),
            reason: reason.to_string(),
            active_campaign_id: s.active.as_ref().map(|a| a.campaign_id.clone()).unwrap_or_default(),
            active_target_date: s
                .active
                .as_ref()
                .and_then(|a| a.target_date)
                .map(|d| d.to_string())
                .unwrap_or_default(),
            at: now_rfc3339.to_string(),
        });
    });
}

/// The venue's fire started: its earlier deferral no longer applies.
pub(crate) fn clear_deferred_fire(lane: &str, root: &str, venue: &str) {
    with_lane(lane, root, |s| {
        if s.last_deferred.as_ref().is_some_and(|d| d.venue == venue) {
            s.last_deferred = None;
        }
    });
}

pub(crate) fn scheduler_status(lane: &str, root: &str) -> serde_json::Value {
    with_lane(lane, root, |s| {
        let yield_reason = s.active.as_ref().and_then(|a| a.yield_reason.as_ref());
        serde_json::json!({
            "last_deferred": s.last_deferred,
            "last_takeover": s.last_takeover,
            // An overdue takeover (or a US slice-budget yield) stays distinct
            // from a same-day venue merge yield so #131 takeover telemetry is
            // not polluted by cooperative same-day merging (BT #68).
            "takeover_requested": matches!(
                yield_reason,
                Some(UpdateYieldReason::Superseded { .. } | UpdateYieldReason::SliceBudget { .. })
            ),
            "merge_yield_requested": matches!(
                yield_reason,
                Some(UpdateYieldReason::SameDayMerge { .. })
            ),
            "active_campaign_id": s.active.as_ref().map(|a| a.campaign_id.clone()).unwrap_or_default(),
            "active_target_date": s.active.as_ref().and_then(|a| a.target_date).map(|d| d.to_string()).unwrap_or_default(),
            "active_venues": s.active.as_ref().map(|a| a.venues.clone()).unwrap_or_default(),
        })
    })
}

static FILE_LOCKS: OnceLock<Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>> = OnceLock::new();

/// Return (creating on first use) the async lock guarding one store file path.
pub fn file_lock(path: &Path) -> Arc<tokio::sync::Mutex<()>> {
    let map = FILE_LOCKS.get_or_init(|| Mutex::new(HashMap::new()));
    let mut guard = map.lock().unwrap();
    guard
        .entry(path.to_string_lossy().into_owned())
        .or_insert_with(|| Arc::new(tokio::sync::Mutex::new(())))
        .clone()
}

/// Tmp sibling naming shape kept for the progress test contract.
#[cfg(test)]
fn tmp_path(path: &Path) -> PathBuf {
    match path.extension().and_then(|e| e.to_str()) {
        Some(ext) => path.with_extension(format!("{ext}.tmp")),
        None => path.with_extension("tmp"),
    }
}

/// Write-then-rename so a crash mid-write can never leave a truncated file
/// behind a progress entry that says the symbol is completed. Creates parent
/// directories as needed. Delegates to the shared durable writer in `util`.
pub fn write_atomic(path: &Path, contents: &str) -> Result<()> {
    write_atomic_with(path, contents, false)
}

/// `private` creates the temp (and so the final) file owner-only from the start.
pub fn write_atomic_with(path: &Path, contents: &str, private: bool) -> Result<()> {
    crate::util::write_atomic_bytes_with(path, contents.as_bytes(), private)
}

/// Sync each newly created ancestor before a file can depend on its existence.
pub fn create_parent(path: &Path) -> Result<()> {
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        if !parent.exists() {
            create_parent(parent)?;
            std::fs::create_dir_all(parent)?;
            sync_parent(parent)?;
        }
    }
    Ok(())
}

/// Persist the directory entry of a newly published file.
pub fn sync_parent(path: &Path) -> Result<()> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    std::fs::File::open(parent)?
        .sync_all()
        .with_context(|| format!("fsync directory {}", parent.display()))
}

/// Fsync a file while invoking a per-store test counting hook first.
pub fn fsync_file_counted(file: &std::fs::File, on_sync: impl FnOnce()) -> std::io::Result<()> {
    on_sync();
    file.sync_all()
}

/// Fsync a parent directory while invoking a per-store test counting hook first.
pub fn sync_parent_counted(path: &Path, on_sync: impl FnOnce()) -> Result<()> {
    on_sync();
    sync_parent(path)
}

/// Read a `_progress.json`-style checkpoint; any missing/unparseable file falls
/// back to `Default` (both stores' historical behavior — a wiped checkpoint just
/// re-crawls, it never crashes the run).
pub fn load_progress_json<T: serde::de::DeserializeOwned + Default>(path: &Path) -> T {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

/// Persist a checkpoint. Upgraded (2026-07-25) to the same write-then-rename the
/// CSV stores use: both stores previously wrote `_progress.json` with a plain
/// `fs::write`, so a crash mid-write left a torn file that `load_progress_json`
/// silently reads as `Default` — wiping every `completed` checkpoint. Errors are
/// swallowed exactly as before (progress persistence is best-effort).
pub fn save_progress_json<T: serde::Serialize>(path: &Path, value: &T) {
    if let Ok(text) = serde_json::to_string(value) {
        let _ = write_atomic(path, &text);
    }
}

/// RUNNING-flag spawn guard shared by every store crawl: refuse to start when
/// `flag` is already held (returns false), otherwise run `fut` on a background
/// task and clear the flag when it finishes. Which crawls share one flag is the
/// caller's policy (candle: backfill-vs-backfill only; investor-flow: backfill
/// and updater share one flag).
/// BT #161: shared outcome for manual backfill starts so the HTTP layer can
/// distinguish a real running lock from a collection-gate refusal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum StartOutcome {
    Started,
    AlreadyRunning,
    GateRefused(&'static str),
}

/// Read a store RUNNING flag with the shared SeqCst/consistent visibility.
pub(crate) fn flag_is_running(flag: &AtomicBool) -> bool {
    flag.load(Ordering::SeqCst)
}

/// Shared `_progress.json`-style progress persistence contract. Stores keep
/// their own progress shape and memory cache; paths, JSON mechanics and running
/// flag access go through this single helper.
pub(crate) trait ProgressStore {
    type Progress: Clone + Default + serde::Serialize + serde::de::DeserializeOwned;

    fn store_dir(data_root: &str) -> PathBuf;
    fn progress_file() -> &'static str;

    fn progress_path(data_root: &str) -> PathBuf {
        Self::store_dir(data_root).join(Self::progress_file())
    }

    fn load_progress(data_root: &str) -> Self::Progress {
        load_progress_json(&Self::progress_path(data_root))
    }

    fn save_progress(data_root: &str, progress: &Self::Progress) {
        save_progress_json(&Self::progress_path(data_root), progress);
    }

    fn is_running(flag: &AtomicBool) -> bool {
        flag_is_running(flag)
    }

    fn cached_progress(
        cache: &Mutex<Option<(String, Self::Progress)>>,
        data_root: &str,
    ) -> Option<Self::Progress> {
        cache.lock().unwrap().clone().and_then(|(root, progress)| {
            (root == data_root).then_some(progress)
        })
    }
}

/// BT #161: shared startup-failure recording shape for KR/US checkpoints.
/// Each store keeps its own progress file/lock via the load/save closures, but
/// the record path is one function instead of market-specific copies.
pub(crate) trait StartupFailureProgress {
    fn last_error(&self) -> Option<&str>;
    fn set_last_error(&mut self, reason: &str);
    fn updated_at_mut(&mut self) -> &mut String;

    /// Returns true when stored failure fields changed (identical repeats skip
    /// the save so 30s retries cannot rewrite the checkpoint with only a new time).
    fn apply_startup_failure(&mut self, reason: &str, _transient: bool, _auto_retry: bool) -> bool {
        if self.last_error() == Some(reason) {
            return false;
        }
        self.set_last_error(reason);
        true
    }

    fn stamp_updated_at(&mut self) {
        *self.updated_at_mut() = chrono::Utc::now().to_rfc3339();
    }
}

/// BT #164 r5: memory-only startup refusals are keyed by market/work lane so
/// one card's refusal never masks another card's real checkpoint failure.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum StartupTask {
    KrBackfill,
    KrUpdate,
    UsBackfill,
    UsUpdate,
}

type MemoryStartupKey = (String, StartupTask);
static MEMORY_STARTUP_ERRORS: LazyLock<Mutex<HashMap<MemoryStartupKey, String>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// BT #164: a gate/writer-less refusal must not touch the progress file. The
/// reason is exposed through the status API only, shared by KR and US.
/// Returns true only when the stored reason actually changed (or a previously
/// cleared refusal reappeared) so repeated ticks can avoid duplicate warnings.
pub(crate) fn record_memory_startup_error(
    data_root: &str,
    lane: StartupTask,
    reason: &str,
) -> bool {
    let key = (data_root.to_string(), lane);
    let mut errors = MEMORY_STARTUP_ERRORS.lock().unwrap();
    if errors.get(&key).map(String::as_str) == Some(reason) {
        return false;
    }
    errors.insert(key, reason.to_string());
    true
}

pub(crate) fn memory_startup_error(data_root: &str, lane: StartupTask) -> Option<String> {
    MEMORY_STARTUP_ERRORS
        .lock()
        .unwrap()
        .get(&(data_root.to_string(), lane))
        .cloned()
}

pub(crate) fn clear_memory_startup_error(data_root: &str, lane: StartupTask) {
    MEMORY_STARTUP_ERRORS
        .lock()
        .unwrap()
        .remove(&(data_root.to_string(), lane));
}

/// Shared decision point for startup-failure writes (#161/#164). The save is
/// skipped when the error/state is unchanged; a changed error or a cleared
/// failure (handled by callers on actual start/completion) is always written.
pub(crate) fn record_startup_failure<P: StartupFailureProgress>(
    data_root: &str,
    reason: &str,
    transient: bool,
    auto_retry: bool,
    load: impl FnOnce(&str) -> Option<P>,
    save: impl FnOnce(&str, &P),
) -> bool {
    let Some(mut progress) = load(data_root) else { return false; };
    if !progress.apply_startup_failure(reason, transient, auto_retry) {
        return false;
    }
    progress.stamp_updated_at();
    save(data_root, &progress);
    true
}

/// Apply a startup failure to an already-loaded checkpoint under the same
/// unchanged-repeat rule; the caller owns the subsequent save.
pub(crate) fn apply_startup_failure<P: StartupFailureProgress>(
    progress: &mut P,
    reason: &str,
    transient: bool,
    auto_retry: bool,
) -> bool {
    if !progress.apply_startup_failure(reason, transient, auto_retry) {
        return false;
    }
    progress.stamp_updated_at();
    true
}

/// RAII guard clearing an `AtomicBool` flag on drop (`SeqCst`, matching the
/// exclusive spawn/manual-update/worker guards it replaces).
pub struct AtomicFlagGuard<'a>(&'a AtomicBool);

impl<'a> AtomicFlagGuard<'a> {
    pub fn new(flag: &'a AtomicBool) -> Self {
        Self(flag)
    }
}

impl Drop for AtomicFlagGuard<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

pub fn spawn_exclusive<F>(flag: &'static AtomicBool, fut: F) -> bool
where
    F: std::future::Future<Output = ()> + Send + 'static,
{
    if flag.swap(true, Ordering::SeqCst) {
        return false;
    }
    tokio::spawn(async move {
        let clear = AtomicFlagGuard::new(flag);
        fut.await;
        drop(clear);
    });
    true
}

/// BT #163: same exclusion guard, but run `finally` with the future's output
/// only after the flag has been cleared, so wake-ups observe the released flag.
pub fn spawn_exclusive_with_finally<F, T, G>(
    flag: &'static AtomicBool,
    fut: F,
    finally: G,
) -> bool
where
    F: std::future::Future<Output = T> + Send + 'static,
    T: Send + 'static,
    G: FnOnce(T) + Send + 'static,
{
    if flag.swap(true, Ordering::SeqCst) {
        return false;
    }
    tokio::spawn(async move {
        let clear = AtomicFlagGuard::new(flag);
        let output = fut.await;
        drop(clear);
        finally(output);
    });
    true
}

/// Test-only, fixture-root scoped record of calls that try to start a worker.
/// Recording before a process-wide exclusion check also catches a bad handler
/// call when another parallel test happens to hold that exclusion flag.
#[cfg(test)]
mod worker_start_spy {
    use std::collections::{BTreeMap, HashMap};
    use std::sync::{Arc, Mutex, OnceLock};

    type Counts = Arc<Mutex<BTreeMap<&'static str, usize>>>;
    static WATCHES: OnceLock<Mutex<HashMap<String, Counts>>> = OnceLock::new();

    fn watches() -> &'static Mutex<HashMap<String, Counts>> {
        WATCHES.get_or_init(|| Mutex::new(HashMap::new()))
    }

    pub(crate) struct WorkerStartSpy {
        root: String,
        counts: Counts,
    }

    impl WorkerStartSpy {
        pub(crate) fn snapshot(&self) -> BTreeMap<&'static str, usize> {
            self.counts.lock().unwrap().clone()
        }
    }

    impl Drop for WorkerStartSpy {
        fn drop(&mut self) {
            watches().lock().unwrap().remove(&self.root);
        }
    }

    pub(crate) fn watch(root: &str) -> WorkerStartSpy {
        let counts = Arc::new(Mutex::new(BTreeMap::new()));
        assert!(
            watches()
                .lock()
                .unwrap()
                .insert(root.to_owned(), counts.clone())
                .is_none(),
            "duplicate worker spy fixture root: {root}"
        );
        WorkerStartSpy {
            root: root.to_owned(),
            counts,
        }
    }

    pub(crate) fn record(root: &str, kind: &'static str) {
        if let Some(counts) = watches().lock().unwrap().get(root) {
            *counts.lock().unwrap().entry(kind).or_default() += 1;
        }
    }
}

#[cfg(test)]
pub(crate) use worker_start_spy::WorkerStartSpy;

#[cfg(test)]
pub(crate) fn test_watch_worker_starts(root: &str) -> WorkerStartSpy {
    worker_start_spy::watch(root)
}

#[cfg(test)]
pub(crate) fn test_record_worker_start(root: &str, kind: &'static str) {
    worker_start_spy::record(root, kind);
}

/// Parse "HH:MM" (KST) → (hour, minute), falling back to `default` on any
/// malformed input. Shared by the stores' daily schedulers (only the default
/// fire time differs per store).
pub fn parse_hhmm_or(s: &str, default: (u32, u32)) -> (u32, u32) {
    crate::util::parse_hhmm_tuple(s).unwrap_or(default)
}

#[cfg(test)]
mod tests {

    #[test]
    fn lease_superseded_only_for_older_target_and_clears_on_drop() {
        let root = "bt131-unit-superseded";
        let d = |day| chrono::NaiveDate::from_ymd_opt(2026, 12, day).unwrap();
        assert_eq!(
            request_overdue_takeover("kr", root, d(14), false, "krx", "t", None),
            TakeoverRequest::NoActiveRun
        );
        let lease = UpdateRunLease::acquire("kr", root, "c1", Some(d(13)), &["krx".into()], None);
        assert_eq!(lease.should_yield(0), None);
        // Same-day fire never preempts; the next-fire-passed form does.
        assert_eq!(
            request_overdue_takeover("kr", root, d(13), false, "nxt", "t", None),
            TakeoverRequest::NotOverdue
        );
        assert_eq!(
            request_overdue_takeover("kr", root, d(14), false, "krx", "t1", None),
            TakeoverRequest::Requested
        );
        assert_eq!(
            request_overdue_takeover("kr", root, d(14), false, "krx", "t2", None),
            TakeoverRequest::AlreadyRequested
        );
        assert!(matches!(lease.should_yield(0), Some(UpdateYieldReason::Superseded { .. })));
        assert!(is_yield_requested("us", root).is_none(), "lanes are isolated");
        let status = scheduler_status("kr", root);
        assert_eq!(status["takeover_requested"], true);
        assert_eq!(status["last_takeover"]["superseded_campaign_id"], "c1");
        drop(lease);
        assert!(is_yield_requested("kr", root).is_none());
        assert_eq!(scheduler_status("kr", root)["takeover_requested"], false);
    }

    #[test]
    fn lease_inclusive_takeover_covers_target_equal_to_fire_but_not_later_targets() {
        let root = "bt131-unit-inclusive";
        let d = |day| chrono::NaiveDate::from_ymd_opt(2026, 12, day).unwrap();
        let later = UpdateRunLease::acquire("kr", root, "c2", Some(d(14)), &["krx".into()], None);
        assert_eq!(
            request_overdue_takeover("kr", root, d(13), true, "krx", "t", None),
            TakeoverRequest::NotOverdue
        );
        drop(later);
        let equal = UpdateRunLease::acquire("kr", root, "c1", Some(d(13)), &["krx".into()], None);
        assert_eq!(
            request_overdue_takeover("kr", root, d(13), true, "krx", "t", None),
            TakeoverRequest::Requested
        );
        assert!(equal.should_yield(0).is_some());
    }

    #[tokio::test]
    async fn same_day_merge_yield_latches_for_new_venue_and_wakes_without_takeover_record() {
        let root = "bt68-unit-merge-yield";
        let d = |day| chrono::NaiveDate::from_ymd_opt(2026, 12, day).unwrap();
        let lease = UpdateRunLease::acquire("kr", root, "c1", Some(d(18)), &["krx".into()], None);

        // A different target date or a venue already in the campaign never yields.
        assert_eq!(
            request_same_day_merge_yield("kr", root, d(19), "nxt", "t0", None),
            TakeoverRequest::NotOverdue
        );
        assert_eq!(
            request_same_day_merge_yield("kr", root, d(18), "krx", "t0", None),
            TakeoverRequest::NotOverdue
        );
        assert_eq!(
            request_same_day_merge_yield("kr", root, d(18), "KRX", "t0", None),
            TakeoverRequest::NotOverdue,
            "venue membership is case-insensitive"
        );
        assert_eq!(lease.should_yield(0), None);
        assert!(scheduler_status("kr", root)["last_takeover"].is_null());

        let wake = tokio::sync::Notify::new();
        let notified = wake.notified();
        tokio::pin!(notified);
        notified.as_mut().enable();
        assert_eq!(
            request_same_day_merge_yield("kr", root, d(18), "nxt", "t1", Some(&wake)),
            TakeoverRequest::Requested
        );
        tokio::time::timeout(std::time::Duration::from_secs(5), notified)
            .await
            .expect("merge yield wakes the active run");
        let reason = lease.should_yield(0).expect("merge yield requested");
        assert_eq!(
            reason,
            UpdateYieldReason::SameDayMerge {
                by_venue: "nxt".into(),
                fire_date: d(18),
                requested_at: "t1".into(),
            }
        );
        assert_eq!(reason.stopped_because(), "yielded:same_day_merge");
        let status = scheduler_status("kr", root);
        assert_eq!(status["takeover_requested"], false);
        assert_eq!(status["merge_yield_requested"], true);
        assert!(status["last_takeover"].is_null(), "no overdue takeover record");

        // A repeat request is acknowledged without overwriting the latch.
        assert_eq!(
            request_same_day_merge_yield("kr", root, d(18), "nxt", "t2", None),
            TakeoverRequest::AlreadyRequested
        );
        assert_eq!(lease.should_yield(0).unwrap(), reason);
        drop(lease);
        assert_eq!(
            request_same_day_merge_yield("kr", root, d(18), "nxt", "t3", None),
            TakeoverRequest::NoActiveRun
        );
        assert!(is_yield_requested("kr", root).is_none());
        assert_eq!(scheduler_status("kr", root)["takeover_requested"], false);
        assert_eq!(scheduler_status("kr", root)["merge_yield_requested"], false);
    }

    #[test]
    fn same_day_merge_yield_never_downgrades_an_overdue_takeover() {
        let root = "bt68-unit-merge-yield-superseded";
        let d = |day| chrono::NaiveDate::from_ymd_opt(2026, 12, day).unwrap();
        let lease = UpdateRunLease::acquire("kr", root, "c2", Some(d(18)), &["krx".into()], None);
        assert_eq!(
            request_overdue_takeover("kr", root, d(19), false, "krx", "t1", None),
            TakeoverRequest::Requested
        );
        assert_eq!(
            request_same_day_merge_yield("kr", root, d(18), "nxt", "t2", None),
            TakeoverRequest::AlreadyRequested
        );
        let reason = lease.should_yield(0).expect("overdue takeover remains");
        assert!(matches!(&reason, UpdateYieldReason::Superseded { .. }));
        assert_eq!(reason.stopped_because(), "superseded:next_scheduled_fire");
        let status = scheduler_status("kr", root);
        assert_eq!(status["takeover_requested"], true);
        assert_eq!(status["merge_yield_requested"], false);
        assert_eq!(status["last_takeover"]["requested_at"], "t1");
        assert_eq!(status["last_takeover"]["by_venue"], "krx");
    }

    #[test]
    fn lease_slice_budget_yields_on_items_and_on_time() {
        let root = "bt131-unit-slice";
        let by_items = UpdateRunLease::acquire(
            "us", root, "c", None, &[],
            Some(UpdateSliceBudget { max_items: Some(3), max_duration: None }),
        );
        assert_eq!(by_items.should_yield(2), None);
        assert!(matches!(by_items.should_yield(3), Some(UpdateYieldReason::SliceBudget { items_done: 3, .. })));
        drop(by_items);
        let by_time = UpdateRunLease::acquire(
            "us", root, "c", None, &[],
            Some(UpdateSliceBudget { max_items: None, max_duration: Some(std::time::Duration::ZERO) }),
        );
        assert!(matches!(by_time.should_yield(0), Some(UpdateYieldReason::SliceBudget { .. })));
        assert_eq!(
            by_time.should_yield(0).unwrap().stopped_because(),
            "slice_budget"
        );
    }

    #[test]
    fn yielded_turn_is_taken_once_per_lane_and_root() {
        mark_yielded_turn("us", "bt67r2-unit-turn-a");
        assert!(!take_yielded_turn("us", "bt67r2-unit-turn-b"));
        assert!(!take_yielded_turn("kr", "bt67r2-unit-turn-a"));
        assert!(take_yielded_turn("us", "bt67r2-unit-turn-a"));
        assert!(!take_yielded_turn("us", "bt67r2-unit-turn-a"));
    }

    #[tokio::test]
    async fn lease_drop_wakes_gate_waiters() {
        let root = "bt131-unit-wake";
        let lease = UpdateRunLease::acquire("kr", root, "c", None, &[], None);
        let released = gate_released("kr", root);
        let notified = released.notified();
        tokio::pin!(notified);
        notified.as_mut().enable();
        drop(lease);
        tokio::time::timeout(std::time::Duration::from_secs(5), notified).await.expect("woken");
    }
    use super::*;
    use serde::{Deserialize, Serialize};

    #[derive(Default, Serialize, Deserialize, PartialEq, Debug)]
    struct DemoProgress {
        done: usize,
        completed: Vec<String>,
    }

    #[test]
    fn progress_roundtrips_and_falls_back_to_default() {
        let fixture_dir = crate::test_temp::TestTempDir::new("bfu-progress");
        let dir = fixture_dir.to_path_buf();
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("store").join("_progress.json");
        // Missing file → Default.
        assert_eq!(
            load_progress_json::<DemoProgress>(&path),
            DemoProgress::default()
        );
        // Save (creates parents) → load returns the same value.
        let p = DemoProgress {
            done: 3,
            completed: vec!["krx:005930".into()],
        };
        save_progress_json(&path, &p);
        assert_eq!(load_progress_json::<DemoProgress>(&path), p);
        // No stray tmp file remains after the rename.
        assert!(!tmp_path(&path).exists());
        // Corrupt file → Default (never a crash).
        std::fs::write(&path, "{ torn").unwrap();
        assert_eq!(
            load_progress_json::<DemoProgress>(&path),
            DemoProgress::default()
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn write_atomic_creates_parents_and_replaces_content() {
        let fixture_dir = crate::test_temp::TestTempDir::new("bfu-atomic");
        let dir = fixture_dir.to_path_buf();
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("krx").join("005930.csv");
        write_atomic(&path, "1,2\n").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "1,2\n");
        write_atomic(&path, "3,4\n").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "3,4\n");
        // Tmp naming matches the historical "<name>.csv.tmp" shape.
        assert_eq!(
            tmp_path(&path).file_name().and_then(|n| n.to_str()),
            Some("005930.csv.tmp")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn parse_hhmm_or_uses_caller_default() {
        assert_eq!(parse_hhmm_or("20:30", (16, 10)), (20, 30));
        assert_eq!(parse_hhmm_or("bad", (16, 40)), (16, 40));
        assert_eq!(parse_hhmm_or("99:99", (16, 10)), (16, 10));
        assert_eq!(parse_hhmm_or("", (7, 5)), (7, 5));
    }

    #[tokio::test]
    async fn timed_fetch_times_out_and_passes_through() {
        // Pass-through Ok.
        let ok: Result<u32> =
            timed_fetch(std::time::Duration::from_secs(5), "ok", async { Ok(7u32) }).await;
        assert_eq!(ok.unwrap(), 7);
        // Timeout surfaces as Err mentioning the label.
        let hung: Result<u32> =
            timed_fetch(std::time::Duration::from_millis(10), "hung call", async {
                tokio::time::sleep(std::time::Duration::from_secs(60)).await;
                Ok(1u32)
            })
            .await;
        let err = hung.unwrap_err().to_string();
        assert!(
            err.contains("timed out") && err.contains("hung call"),
            "{err}"
        );
    }

    #[tokio::test]
    async fn spawn_exclusive_rejects_second_start_and_clears_flag() {
        static FLAG: AtomicBool = AtomicBool::new(false);
        let (tx, rx) = tokio::sync::oneshot::channel::<()>();
        assert!(spawn_exclusive(&FLAG, async move {
            let _ = rx.await;
        }));
        // While the first task runs, a second start is refused.
        assert!(!spawn_exclusive(&FLAG, async {}));
        let _ = tx.send(());
        // The flag clears once the task finishes.
        for _ in 0..100 {
            if !FLAG.load(Ordering::SeqCst) {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
        assert!(!FLAG.load(Ordering::SeqCst));
        // And a new start succeeds again.
        assert!(spawn_exclusive(&FLAG, async {}));
        while FLAG.load(Ordering::SeqCst) {
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
    }

    #[test]
    fn spawn_exclusive_with_finally_clears_flag_on_drop_and_panic() {
        static CANCEL_FLAG: AtomicBool = AtomicBool::new(false);
        let started = std::sync::Arc::new(tokio::sync::Notify::new());
        let signal = started.clone();
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async move {
            assert!(spawn_exclusive_with_finally(
                &CANCEL_FLAG,
                async move {
                    signal.notify_one();
                    std::future::pending::<()>().await;
                },
                |_| {},
            ));
            started.notified().await;
        });
        // Dropping the runtime cancels the still-pending task.
        drop(rt);
        assert!(
            !CANCEL_FLAG.load(Ordering::SeqCst),
            "cancelled task must clear its exclusive flag"
        );

        static PANIC_FLAG: AtomicBool = AtomicBool::new(false);
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            assert!(spawn_exclusive_with_finally(
                &PANIC_FLAG,
                async { panic!("simulated task panic") },
                |_: ()| {},
            ));
            tokio::time::timeout(std::time::Duration::from_secs(1), async {
                while PANIC_FLAG.load(Ordering::SeqCst) {
                    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
                }
            })
            .await
            .expect("panicking task must clear its exclusive flag");
        });
    }

    #[tokio::test]
    async fn file_lock_serializes_same_path_only() {
        let a1 = file_lock(Path::new("/tmp/bfu-lock-a.csv"));
        let a2 = file_lock(Path::new("/tmp/bfu-lock-a.csv"));
        let b = file_lock(Path::new("/tmp/bfu-lock-b.csv"));
        assert!(Arc::ptr_eq(&a1, &a2), "same path shares one lock");
        assert!(!Arc::ptr_eq(&a1, &b), "different paths have distinct locks");
        let guard = a1.lock().await;
        assert!(a2.try_lock().is_err(), "same file is held");
        assert!(b.try_lock().is_ok(), "different file proceeds");
        drop(guard);
        assert!(a2.try_lock().is_ok());
    }
}
