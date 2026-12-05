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
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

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
    }
}

pub(crate) fn regular_update_active(lane: &str, root: &str) -> bool {
    regular_updates()
        .lock()
        .map(|marks| marks.contains_key(&format!("{lane}|{root}")))
        .unwrap_or(false)
}

/// 정기 갱신이 끝날 때까지 레그 경계에서 기다린다(체크포인트는 그대로 이어 간다).
pub(crate) async fn yield_to_regular_update(lane: &str, root: &str, what: &str) {
    if !regular_update_active(lane, root) {
        return;
    }
    tracing::info!("{lane} candle {what}: 정기 갱신이 돌고 있어 레그 경계에서 양보한다");
    while regular_update_active(lane, root) {
        tokio::time::sleep(std::time::Duration::from_secs(5)).await;
    }
    tracing::info!("{lane} candle {what}: 정기 갱신이 끝나 이어 간다");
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

/// Tmp sibling used by [`write_atomic`]: `005930.csv` → `005930.csv.tmp`
/// (matches the pre-extraction `with_extension("csv.tmp")` naming exactly).
fn tmp_path(path: &Path) -> PathBuf {
    match path.extension().and_then(|e| e.to_str()) {
        Some(ext) => path.with_extension(format!("{ext}.tmp")),
        None => path.with_extension("tmp"),
    }
}

/// Write-then-rename so a crash mid-write can never leave a truncated file
/// behind a progress entry that says the symbol is completed. Creates parent
/// directories as needed.
pub fn write_atomic(path: &Path, contents: &str) -> Result<()> {
    write_atomic_with(path, contents, false)
}

/// `private` creates the temp (and so the final) file owner-only from the start.
pub fn write_atomic_with(path: &Path, contents: &str, private: bool) -> Result<()> {
    create_parent(path)?;
    let tmp = tmp_path(path).with_extension(format!(
        "{}-{}.tmp",
        std::process::id(),
        ATOMIC_WRITE_SEQUENCE.fetch_add(1, Ordering::Relaxed)
    ));
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    if private {
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    }
    let mut file = options
        .open(&tmp)
        .with_context(|| format!("create {}", tmp.display()))?;
    file.write_all(contents.as_bytes())
        .with_context(|| format!("write {}", tmp.display()))?;
    file.sync_all()
        .with_context(|| format!("fsync {}", tmp.display()))?;
    std::fs::rename(&tmp, path)
        .with_context(|| format!("rename {} -> {}", tmp.display(), path.display()))?;
    sync_parent(path)?;
    Ok(())
}

static ATOMIC_WRITE_SEQUENCE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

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
pub fn spawn_exclusive<F>(flag: &'static AtomicBool, fut: F) -> bool
where
    F: std::future::Future<Output = ()> + Send + 'static,
{
    if flag.swap(true, Ordering::SeqCst) {
        return false;
    }
    tokio::spawn(async move {
        fut.await;
        flag.store(false, Ordering::SeqCst);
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
    match s.split_once(':') {
        Some((h, m)) => match (h.trim().parse::<u32>(), m.trim().parse::<u32>()) {
            (Ok(h), Ok(m)) if h < 24 && m < 60 => (h, m),
            _ => default,
        },
        None => default,
    }
}

#[cfg(test)]
mod tests {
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
