//! Replayed calendar generations. Every file actually opened during replay,
//! including an absent optional source, participates in the cache key.
use super::*;
use std::cell::RefCell;
use std::os::unix::fs::MetadataExt;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{LazyLock, Mutex, RwLock};

const MAX_REPLAY_RETRIES: usize = 3;

#[derive(Clone, Debug, PartialEq, Eq)]
struct FileSignature {
    dev: u64,
    ino: u64,
    len: u64,
    mode: u32,
    mtime: (i64, i64),
    ctime: (i64, i64),
}

fn signature(path: &Path) -> std::io::Result<Option<FileSignature>> {
    match fs::metadata(path) {
        Ok(m) => Ok(Some(FileSignature {
            dev: m.dev(),
            ino: m.ino(),
            len: m.len(),
            mode: m.mode(),
            mtime: (m.mtime(), m.mtime_nsec()),
            ctime: (m.ctime(), m.ctime_nsec()),
        })),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

type Signatures = BTreeMap<PathBuf, Option<FileSignature>>;
thread_local! {
    static LOADING: RefCell<Option<Signatures>> = const { RefCell::new(None) };
}

struct Recording;
impl Recording {
    fn start() -> Self {
        LOADING.with(|slot| *slot.borrow_mut() = Some(BTreeMap::new()));
        Self
    }
    fn finish(self) -> Signatures {
        LOADING.with(|slot| slot.borrow_mut().take().unwrap_or_default())
    }
}
impl Drop for Recording {
    fn drop(&mut self) {
        LOADING.with(|slot| *slot.borrow_mut() = None);
    }
}

fn record(path: &Path) -> std::io::Result<()> {
    let newly_recorded: std::io::Result<bool> = LOADING.with(|slot| {
        let mut loading = slot.borrow_mut();
        if let Some(files) = loading.as_mut() {
            if !files.contains_key(path) {
                files.insert(path.to_owned(), signature(path)?);
                return Ok(true);
            }
        }
        Ok(false)
    });
    let newly_recorded = newly_recorded?;
    #[cfg(test)]
    if newly_recorded {
        pause_record_for_test(path);
    }
    #[cfg(not(test))]
    let _ = newly_recorded;
    Ok(())
}

pub(crate) fn read(path: impl AsRef<Path>) -> std::io::Result<Vec<u8>> {
    record(path.as_ref())?;
    fs::read(path)
}

pub(super) fn open(path: impl AsRef<Path>) -> std::io::Result<File> {
    record(path.as_ref())?;
    File::open(path)
}

fn unchanged(files: &Signatures) -> Result<bool> {
    for (path, before) in files {
        if &signature(path)? != before {
            return Ok(false);
        }
    }
    Ok(true)
}

struct Cached {
    id: u64,
    files: Signatures,
    ledger: Arc<MarketCalendarLedger>,
    // Time-invariant facts from this validated generation. Time-dependent
    // readiness values are rendered from them per call.
    facts: Arc<crate::official_calendar::ReadinessFacts>,
    expires_at: Option<i64>,
}
type RootCache = Arc<RwLock<Option<Cached>>>;
static CACHES: LazyLock<Mutex<HashMap<String, RootCache>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));
static NEXT_GENERATION: AtomicU64 = AtomicU64::new(1);

#[cfg(test)]
struct ReplayPause {
    reached: std::sync::mpsc::Sender<()>,
    proceed: std::sync::mpsc::Receiver<()>,
}

#[cfg(test)]
static REPLAY_PAUSES: LazyLock<Mutex<HashMap<PathBuf, std::collections::VecDeque<ReplayPause>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

#[cfg(test)]
fn pause_record_for_test(path: &Path) {
    let pause = REPLAY_PAUSES
        .lock()
        .unwrap()
        .get_mut(path)
        .and_then(|pauses| pauses.pop_front());
    if let Some(pause) = pause {
        pause.reached.send(()).unwrap();
        pause
            .proceed
            .recv_timeout(std::time::Duration::from_secs(5))
            .expect("resume replay after atomic input replacement");
    }
}

#[cfg(test)]
struct AfterReadPause {
    reached: std::sync::mpsc::Sender<()>,
    proceed: std::sync::mpsc::Receiver<()>,
}

#[cfg(test)]
static AFTER_READ_PAUSES: LazyLock<
    Mutex<HashMap<PathBuf, std::collections::VecDeque<AfterReadPause>>>,
> = LazyLock::new(|| Mutex::new(HashMap::new()));

#[cfg(test)]
pub(crate) fn pause_after_read(
    path: &Path,
    reached: std::sync::mpsc::Sender<()>,
    proceed: std::sync::mpsc::Receiver<()>,
) {
    AFTER_READ_PAUSES
        .lock()
        .unwrap()
        .entry(path.to_owned())
        .or_default()
        .push_back(AfterReadPause { reached, proceed });
}

#[cfg(test)]
pub(crate) fn pause_after_read_hook(path: &Path) {
    let pause = AFTER_READ_PAUSES
        .lock()
        .unwrap()
        .get_mut(path)
        .and_then(|pauses| pauses.pop_front());
    if let Some(pause) = pause {
        pause.reached.send(()).unwrap();
        pause
            .proceed
            .recv_timeout(std::time::Duration::from_secs(5))
            .expect("resume after the ledger was read");
    }
}

#[cfg(test)]
pub(crate) fn pause_next_record(
    path: &Path,
    reached: std::sync::mpsc::Sender<()>,
    proceed: std::sync::mpsc::Receiver<()>,
) {
    REPLAY_PAUSES
        .lock()
        .unwrap()
        .entry(path.to_owned())
        .or_default()
        .push_back(ReplayPause { reached, proceed });
}

#[cfg(test)]
struct ReplayHold {
    started: std::sync::mpsc::Sender<()>,
    release: std::sync::mpsc::Receiver<()>,
}

#[cfg(test)]
static REPLAY_HOLD: LazyLock<Mutex<HashMap<String, ReplayHold>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// Releases a replay held by [`hold_next_replay`].
#[cfg(test)]
pub(crate) struct HeldReplay {
    release: std::sync::mpsc::Sender<()>,
    stop_watchdog: std::sync::mpsc::Sender<()>,
    watchdog: std::thread::JoinHandle<bool>,
}

#[cfg(test)]
impl HeldReplay {
    /// Release the replay; `true` means the hang watchdog had already done so.
    pub(crate) fn release(self) -> bool {
        let _ = self.stop_watchdog.send(());
        let fired = self.watchdog.join().unwrap();
        let _ = self.release.send(());
        fired
    }
}

/// Hold the next cold replay of `data_root`, under its write lock, until the
/// returned handle releases it. The first receiver reports that the replay is
/// held. A 30 s watchdog releases it only so a regression fails instead of
/// hanging; no pass decision depends on that duration.
#[cfg(test)]
pub(crate) fn hold_next_replay(data_root: &str) -> (std::sync::mpsc::Receiver<()>, HeldReplay) {
    let (started, started_rx) = std::sync::mpsc::channel();
    let (release, release_rx) = std::sync::mpsc::channel();
    let (stop_watchdog, stop_rx) = std::sync::mpsc::channel::<()>();
    let watchdog_release = release.clone();
    let watchdog = std::thread::spawn(move || {
        let fired = matches!(
            stop_rx.recv_timeout(std::time::Duration::from_secs(30)),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout)
        );
        if fired {
            let _ = watchdog_release.send(());
        }
        fired
    });
    REPLAY_HOLD.lock().unwrap().insert(
        data_root.to_owned(),
        ReplayHold {
            started,
            release: release_rx,
        },
    );
    (
        started_rx,
        HeldReplay {
            release,
            stop_watchdog,
            watchdog,
        },
    )
}

pub(crate) fn load(data_root: &str) -> Result<Arc<MarketCalendarLedger>> {
    Ok(load_generation(data_root)?.0)
}

/// Health readiness metadata for the current validated generation.
pub(crate) fn readiness(data_root: &str) -> Result<serde_json::Value> {
    let facts = load_generation(data_root)?.2;
    Ok(facts.render(Utc::now()))
}

struct PublishedFacts {
    files: Signatures,
    expires_at: Option<i64>,
    facts: Arc<crate::official_calendar::ReadinessFacts>,
}

static PUBLISHED: LazyLock<Mutex<HashMap<String, Arc<PublishedFacts>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

struct Failure {
    files: Signatures,
    reason: String,
}

static FAILURES: LazyLock<Mutex<HashMap<String, Arc<Failure>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

static REBUILDING: LazyLock<Mutex<std::collections::BTreeSet<String>>> =
    LazyLock::new(|| Mutex::new(std::collections::BTreeSet::new()));

#[cfg(test)]
static REPLAY_ATTEMPTS: LazyLock<Mutex<HashMap<String, usize>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

#[cfg(test)]
pub(crate) fn replay_attempts(data_root: &str) -> usize {
    REPLAY_ATTEMPTS
        .lock()
        .ok()
        .and_then(|attempts| attempts.get(data_root).copied())
        .unwrap_or(0)
}

pub(crate) enum ReadinessCache {
    Ready(serde_json::Value),
    Building,
    Failed(String),
}

fn current_failure(data_root: &str) -> Option<Arc<Failure>> {
    let failure = FAILURES
        .lock()
        .ok()
        .and_then(|failures| failures.get(data_root).cloned())?;
    if unchanged(&failure.files).unwrap_or(false) {
        return Some(failure);
    }
    if let Ok(mut failures) = FAILURES.lock() {
        failures.remove(data_root);
    }
    None
}

/// Non-blocking readiness read. A published generation is used only while its
/// input signature is current, even if a background rebuild holds the write
/// lock. A failed attempt is reported as a failure, not as building, and is
/// reused until the input signature changes. The health path never waits for a
/// replay and never serves a stale generation as if it described current input.
pub(crate) fn readiness_cached(data_root: &str) -> ReadinessCache {
    let published = PUBLISHED
        .lock()
        .ok()
        .and_then(|published| published.get(data_root).cloned());
    if let Some(published) = published {
        if published
            .expires_at
            .is_none_or(|at| Utc::now().timestamp() < at)
            && unchanged(&published.files).unwrap_or(false)
        {
            return ReadinessCache::Ready(published.facts.render(Utc::now()));
        }
    }
    if let Some(failure) = current_failure(data_root) {
        return ReadinessCache::Failed(failure.reason.clone());
    }
    // Without a ledger there is no generation to build; keep the existing
    // official-only diagnostic path instead of reporting building forever.
    if !market_ledger_path(Path::new(data_root)).exists() {
        return ReadinessCache::Ready(crate::official_calendar::readiness_from_ledger(
            Path::new(data_root),
            None,
            Utc::now(),
        ));
    }
    spawn_rebuild(data_root);
    ReadinessCache::Building
}

fn record_failure(data_root: &str, files: &Signatures, reason: String) {
    if let Ok(mut failures) = FAILURES.lock() {
        failures.insert(data_root.to_owned(), Arc::new(Failure { files: files.clone(), reason }));
    }
}

/// `REBUILDING` 표시를 반드시 해제하는 RAII 가드. `load_generation` 이 패닉해도
/// 해당 `data_root` 가 영구히 "재구성 중"으로 남지 않는다(poison 복구 포함).
struct RebuildGuard(String);

impl Drop for RebuildGuard {
    fn drop(&mut self) {
        let mut rebuilding = match REBUILDING.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        rebuilding.remove(&self.0);
        drop(rebuilding);
        #[cfg(test)]
        notify_rebuild_idle();
    }
}

fn spawn_rebuild(data_root: &str) {
    let mut rebuilding = match REBUILDING.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    };
    if crate::candle_store::collection_gate::is_shutting_down(data_root) {
        return;
    }
    if !rebuilding.insert(data_root.to_owned()) {
        return;
    }
    drop(rebuilding);
    let root = data_root.to_owned();
    std::thread::spawn(move || {
        let guard = RebuildGuard(root);
        let _ = load_generation(&guard.0);
    });
}

// Test synchronization for background rebuilds. Waiting on the condvar instead
// of polling with fixed sleeps lets tests judge the completed replay immediately.
#[cfg(test)]
static REBUILD_IDLE: LazyLock<(Mutex<()>, std::sync::Condvar)> =
    LazyLock::new(|| (Mutex::new(()), std::sync::Condvar::new()));

#[cfg(test)]
fn notify_rebuild_idle() {
    let _guard = REBUILD_IDLE.0.lock().unwrap();
    REBUILD_IDLE.1.notify_all();
}

/// Wait until no background replay is rebuilding `data_root`. `true` means the
/// rebuild finished within `timeout`; the timeout is only a hang guard.
#[cfg(test)]
pub(crate) fn wait_for_rebuild_idle(data_root: &str, timeout: std::time::Duration) -> bool {
    let deadline = std::time::Instant::now() + timeout;
    let mut guard = REBUILD_IDLE.0.lock().unwrap();
    loop {
        let busy = REBUILDING
            .lock()
            .map(|rebuilding| rebuilding.contains(data_root))
            .unwrap_or(false);
        if !busy {
            return true;
        }
        let now = std::time::Instant::now();
        if now >= deadline {
            return false;
        }
        guard = REBUILD_IDLE.1.wait_timeout(guard, deadline - now).unwrap().0;
    }
}

#[cfg(test)]
fn generation(data_root: &str) -> Result<u64> {
    Ok(load_generation(data_root)?.1)
}

fn load_generation(
    data_root: &str,
) -> Result<(
    Arc<MarketCalendarLedger>,
    u64,
    Arc<crate::official_calendar::ReadinessFacts>,
)> {
    // This synchronous API also has indirect async callers (calendar and
    // historical readers). A cache miss may replay under the write lock, and
    // even a hit can wait for that replay. Tell the multithread runtime to
    // replace its worker before either operation begins.
    if tokio::runtime::Handle::try_current()
        .is_ok_and(|handle| handle.runtime_flavor() == tokio::runtime::RuntimeFlavor::MultiThread)
    {
        tokio::task::block_in_place(|| load_generation_sync(data_root))
    } else {
        load_generation_sync(data_root)
    }
}

fn load_generation_sync(
    data_root: &str,
) -> Result<(
    Arc<MarketCalendarLedger>,
    u64,
    Arc<crate::official_calendar::ReadinessFacts>,
)> {
    let root_cache = CACHES
        .lock()
        .map_err(|_| anyhow!("market calendar cache map poisoned"))?
        .entry(data_root.to_owned())
        .or_insert_with(|| Arc::new(RwLock::new(None)))
        .clone();
    {
        let guard = root_cache
            .read()
            .map_err(|_| anyhow!("market calendar cache lock poisoned"))?;
        if let Some(old) = guard.as_ref() {
            if old.expires_at.is_none_or(|at| Utc::now().timestamp() < at) && unchanged(&old.files)? {
                return Ok((Arc::clone(&old.ledger), old.id, Arc::clone(&old.facts)));
            }
        }
    }
    // A root has one replay at a time; concurrent hits can stat in parallel.
    let mut guard = root_cache
        .write()
        .map_err(|_| anyhow!("market calendar cache lock poisoned"))?;
    if let Some(old) = guard.as_ref() {
        if old.expires_at.is_none_or(|at| Utc::now().timestamp() < at) && unchanged(&old.files)? {
            return Ok((Arc::clone(&old.ledger), old.id, Arc::clone(&old.facts)));
        }
    }
    #[cfg(test)]
    if let Some(ReplayHold { started, release }) = REPLAY_HOLD.lock().unwrap().remove(data_root) {
        let _ = started.send(());
        let _ = release.recv();
    }
    for retry in 0..=MAX_REPLAY_RETRIES {
        // Shutdown is not a replay failure: stop before reading or replaying.
        if crate::candle_store::collection_gate::is_shutting_down(data_root) {
            return Err(crate::candle_store::collection_gate::ShuttingDown.into());
        }
        #[cfg(test)]
        if let Ok(mut attempts) = REPLAY_ATTEMPTS.lock() {
            *attempts.entry(data_root.to_owned()).or_insert(0) += 1;
        }
        let recording = Recording::start();
        let replayed = read_market_calendar_inputs(data_root).and_then(|mut ledger| {
            replay_market_calendar(data_root, &mut ledger)?;
            Ok(ledger)
        });
        // A shutdown interrupt must not be cached as a failed replay, retried,
        // or turned into readiness facts.
        if replayed
            .as_ref()
            .is_err_and(|e| e.is::<crate::candle_store::collection_gate::ShuttingDown>())
            || crate::candle_store::collection_gate::is_shutting_down(data_root)
        {
            return Err(crate::candle_store::collection_gate::ShuttingDown.into());
        }
        // Compute readiness reads inside the recording only on a successful
        // replay. A failed replay still checks for a changed input first so a
        // half-written file is retried, exactly as before the cache change.
        let facts = match replayed.as_ref() {
            Ok(ledger) => Some(Arc::new(crate::official_calendar::readiness_facts(
                Path::new(data_root),
                Some(ledger),
                Utc::now(),
            ))),
            Err(_) => None,
        };
        let files = recording.finish();
        // A writer can replace either the ledger or a raw proof while replay
        // reads it. Retry even if that attempt failed to parse mixed inputs.
        if !unchanged(&files)? {
            if retry == MAX_REPLAY_RETRIES {
                let error = crate::series_ledger_store::StoreError::new(
                    crate::series_ledger_store::ErrorKind::GenerationBusy,
                    format!(
                        "market calendar changed during replay after {} attempts",
                        MAX_REPLAY_RETRIES + 1
                    ),
                );
                record_failure(data_root, &files, format!("{error:#}"));
                return Err(error.into());
            }
            continue;
        }
        let replayed = match replayed {
            Ok(replayed) => replayed,
            Err(error) => {
                record_failure(data_root, &files, format!("{error:#}"));
                return Err(error);
            }
        };
        let facts = facts.expect("a successful replay produced readiness facts");
        let expires_at = replayed
            .entries
            .iter()
            .filter_map(crate::official_calendar::import::expires)
            .min();
        let ledger = Arc::new(replayed);
        let id = NEXT_GENERATION.fetch_add(1, Ordering::Relaxed);
        if let Ok(mut failures) = FAILURES.lock() {
            failures.remove(data_root);
        }
        if let Ok(mut published) = PUBLISHED.lock() {
            published.insert(
                data_root.to_owned(),
                Arc::new(PublishedFacts {
                    files: files.clone(),
                    expires_at,
                    facts: Arc::clone(&facts),
                }),
            );
        }
        *guard = Some(Cached {
            id,
            files,
            expires_at,
            ledger: Arc::clone(&ledger),
            facts: Arc::clone(&facts),
        });
        return Ok((ledger, id, facts));
    }
    unreachable!("bounded replay either publishes or returns an error")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Barrier;

    fn replace_atomically(path: &Path, bytes: &[u8]) {
        let replacement = path.with_extension("replacement");
        fs::write(&replacement, bytes).unwrap();
        fs::rename(replacement, path).unwrap();
    }

    fn load_with_one_replacement(
        root: PathBuf,
        changed_path: PathBuf,
        replacement: Vec<u8>,
    ) -> Arc<MarketCalendarLedger> {
        let (reached_tx, reached_rx) = std::sync::mpsc::channel();
        let (proceed_tx, proceed_rx) = std::sync::mpsc::channel();
        pause_next_record(&changed_path, reached_tx, proceed_rx);
        let worker = std::thread::spawn(move || load(root.to_str().unwrap()));
        reached_rx
            .recv_timeout(std::time::Duration::from_secs(5))
            .expect("replay recorded the old input");
        replace_atomically(&changed_path, &replacement);
        proceed_tx.send(()).unwrap();
        worker.join().unwrap().unwrap()
    }

    fn fixture() -> (
        crate::test_temp::TestTempDir,
        MarketCalendarEntry,
        serde_json::Map<String, serde_json::Value>,
    ) {
        let root = super::super::tests::temp_root("calperf-cache");
        let bundle: serde_json::Value = serde_json::from_slice(
            &fs::read(
                calendar_contract::contract_dir()
                    .join("fixtures/market-calendar/cal0f-kr-exact.json"),
            )
            .unwrap(),
        )
        .unwrap();
        let case = &bundle["cases"][2]; // CAL-0f confirmed closed with a bound KIS raw file.
        let files = case["files"].as_object().unwrap().clone();
        for (path, raw) in &files {
            super::super::tests::write(&root.join(path), raw.as_str().unwrap());
        }
        let entry: MarketCalendarEntry = serde_json::from_value(case["entry"].clone()).unwrap();
        let ledger = MarketCalendarLedger {
            schema_version: 2,
            writer_revision: HOLIDAY_WRITER_REVISION.into(),
            generated_at: "a".into(),
            entries: vec![entry.clone()],
        };
        write_json_durable(&market_ledger_path(&root), &ledger).unwrap();
        (root, entry, files)
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn calperf_rs_direct_cache_loads_leave_a_worker_for_light_tasks() {
        let (root, _, _) = fixture();
        let name = root.to_string_lossy().into_owned();
        let (started_rx, held) = hold_next_replay(&name);
        let first_root = name.clone();
        let first = tokio::spawn(async move { generation(&first_root) });
        tokio::task::spawn_blocking(move || {
            started_rx.recv_timeout(std::time::Duration::from_secs(2))
        })
        .await
        .unwrap()
        .expect("cold replay started");
        let second_root = name.clone();
        let second = tokio::spawn(async move { load_market_calendar(&second_root) });
        tokio::task::yield_now().await;
        // Both direct loads now block on the held replay. A light async task must
        // still be able to complete while it is held. The task signals its own
        // completion instead of relying on a fixed sleep duration.
        let (light_tx, light_rx) = tokio::sync::oneshot::channel();
        tokio::spawn(async move {
            let _ = light_tx.send(());
        });
        light_rx.await.expect("light async task ran");
        assert!(
            !held.release(),
            "light async task ran only after the held replay was released"
        );
        first.await.unwrap().unwrap();
        second.await.unwrap().unwrap();
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn hit_dependency_change_atomic_replace_and_public_copy() {
        let (root, entry, files) = fixture();
        let name = root.to_str().unwrap();
        let first = load(name).unwrap();
        assert_eq!(first.entries[0], entry);
        assert!(Arc::ptr_eq(&first, &load(name).unwrap()));
        let historical_before =
            crate::historical_reader::HistoricalAuthorityProof::capture(name).unwrap();
        let mut copy = load_market_calendar(name).unwrap();
        copy.entries.clear();
        assert_eq!(load(name).unwrap().entries.len(), 1);

        let raw_path = root.join(&entry.proof.raw_response_refs[0]);
        fs::remove_file(&raw_path).unwrap();
        let missing = load(name).unwrap();
        assert!(!Arc::ptr_eq(&first, &missing));
        assert_eq!(missing.entries[0].state, CalendarState::Unverified);
        let historical_after =
            crate::historical_reader::HistoricalAuthorityProof::capture(name).unwrap();
        assert_eq!(historical_before, historical_after, "calendar diagnostics do not invalidate candle values");
        super::super::tests::write(
            &raw_path,
            files[&entry.proof.raw_response_refs[0]].as_str().unwrap(),
        );
        assert_eq!(load(name).unwrap().entries[0], entry);

        let path = market_ledger_path(&root);
        let original = fs::read(&path).unwrap();
        let changed = String::from_utf8(original.clone()).unwrap().replacen(
            "\"generated_at\": \"a\"",
            "\"generated_at\": \"b\"",
            1,
        );
        assert_eq!(changed.len(), original.len());
        let replacement = path.with_extension("replacement");
        fs::write(&replacement, changed).unwrap();
        fs::rename(replacement, &path).unwrap();
        let replaced = load(name).unwrap();
        assert_eq!(replaced.generated_at, "b");
        assert!(!Arc::ptr_eq(&first, &replaced));
        let good_bytes = fs::read(&path).unwrap();
        fs::write(&path, b"{invalid").unwrap();
        assert!(
            load(name).is_err(),
            "a failed refresh must not serve last-good"
        );
        fs::write(&path, good_bytes).unwrap();
        assert_eq!(load(name).unwrap().generated_at, "b");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn failure_is_not_cached_and_concurrent_calls_share_generation() {
        let (root, entry, _) = fixture();
        let path = market_ledger_path(&root);
        fs::write(&path, b"{invalid").unwrap();
        assert!(load(root.to_str().unwrap()).is_err());
        let valid = MarketCalendarLedger {
            schema_version: 2,
            writer_revision: HOLIDAY_WRITER_REVISION.into(),
            generated_at: String::new(),
            entries: vec![entry],
        };
        fs::write(&path, serde_json::to_vec(&valid).unwrap()).unwrap();
        let gate = Arc::new(Barrier::new(8));
        let handles: Vec<_> = (0..8)
            .map(|_| {
                let gate = Arc::clone(&gate);
                let root = root.to_path_buf();
                std::thread::spawn(move || {
                    gate.wait();
                    load(root.to_str().unwrap()).unwrap()
                })
            })
            .collect();
        let generations: Vec<_> = handles.into_iter().map(|h| h.join().unwrap()).collect();
        assert!(generations
            .iter()
            .all(|generation| Arc::ptr_eq(generation, &generations[0])));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn atomic_ledger_change_during_replay_restarts_and_publishes_new_input() {
        let (root, _, _) = fixture();
        let path = market_ledger_path(&root);
        let mut ledger: MarketCalendarLedger =
            serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        ledger.generated_at = "after-rename".into();
        let loaded =
            load_with_one_replacement(root.to_path_buf(), path, serde_json::to_vec(&ledger).unwrap());
        assert_eq!(loaded.generated_at, "after-rename");
        assert!(Arc::ptr_eq(&loaded, &load(root.to_str().unwrap()).unwrap()));
        fs::remove_dir_all(root).unwrap();
    }

    // A half-written ledger makes the first replay fail. If the input changed
    // during that attempt, the cache must retry before returning the error.
    #[test]
    fn failed_replay_with_changed_input_retries_before_returning_the_error() {
        use std::sync::mpsc;
        let (root, entry, _) = fixture();
        let path = market_ledger_path(&root);
        let valid = serde_json::to_vec(&MarketCalendarLedger {
            schema_version: 2,
            writer_revision: HOLIDAY_WRITER_REVISION.into(),
            generated_at: "recovered".into(),
            entries: vec![entry],
        })
        .unwrap();
        fs::write(&path, b"{invalid").unwrap();
        let (reached_tx, reached_rx) = mpsc::channel();
        let (proceed_tx, proceed_rx) = mpsc::channel();
        pause_after_read(&path, reached_tx, proceed_rx);
        let root_string = root.to_str().unwrap().to_owned();
        let worker = std::thread::spawn(move || load(&root_string));
        reached_rx
            .recv_timeout(std::time::Duration::from_secs(5))
            .expect("the failing replay read the ledger");
        fs::write(&path, &valid).unwrap();
        proceed_tx.send(()).unwrap();
        let loaded = worker.join().unwrap().expect("changed input retried");
        assert_eq!(loaded.generated_at, "recovered");
        assert_eq!(loaded.entries.len(), 1);
        fs::remove_dir_all(root).unwrap();
    }

    // BT #111: shutdown arriving while the bootstrap replay is in flight is
    // not a replay failure. It must stop at once, leave no failure cache or
    // reconcile diagnostic, and release the named writer immediately.
    #[test]
    fn shutdown_during_bootstrap_replay_stops_without_recording_failure() {
        use crate::candle_store::collection_gate as gate;
        let (root, _, _) = fixture();
        let name = root.to_str().unwrap().to_owned();
        let path = market_ledger_path(&root);
        let (reached_tx, reached_rx) = std::sync::mpsc::channel();
        let (proceed_tx, proceed_rx) = std::sync::mpsc::channel();
        pause_after_read(&path, reached_tx, proceed_rx);
        let writer = gate::enter_named_writer(&name, "integrity_bootstrap").unwrap();
        let worker_root = name.clone();
        let worker = std::thread::spawn(move || {
            let result = super::super::load_market_calendar(&worker_root);
            drop(writer);
            result
        });
        reached_rx.recv_timeout(std::time::Duration::from_secs(5)).expect("replay read the ledger");
        gate::begin_shutdown(&name);
        proceed_tx.send(()).unwrap();
        let error = worker.join().unwrap().expect_err("shutdown interrupts the replay");
        assert!(error.is::<gate::ShuttingDown>(), "{error:#}");
        assert_eq!(REPLAY_ATTEMPTS.lock().unwrap().get(&name).copied(), Some(1), "no retry");
        assert!(!FAILURES.lock().unwrap().contains_key(&name));
        assert!(!PUBLISHED.lock().unwrap().contains_key(&name));
        assert!(!matches!(readiness_cached(&name), ReadinessCache::Failed(_)));
        assert!(!root.join("shared/data-integrity/reconcile-failures").exists());
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(gate::wait_for_writers_drained(&name, std::time::Duration::from_millis(200)))
            .expect("integrity_bootstrap writer was released immediately");
        // A root that is not shutting down still replays normally.
        let (other, entry, _) = fixture();
        let loaded = load(other.to_str().unwrap()).unwrap();
        assert_eq!(loaded.entries[0], entry);
        fs::remove_dir_all(root).unwrap();
        fs::remove_dir_all(other).unwrap();
    }

    // BT #111 r2: drive bootstrap() itself. A shutdown during its first load
    // must return without the second load, a reconcile failure record, or a
    // cached failure, and must release the integrity_bootstrap writer.
    #[test]
    fn bootstrap_interrupted_by_shutdown_does_not_retry_or_record_failure() {
        use crate::candle_store::collection_gate as gate;
        let (root, _, _) = fixture();
        let name = root.to_str().unwrap().to_owned();
        let path = market_ledger_path(&root);
        let state = Arc::new(crate::state::EngineState {
            candles: crate::candle::CandleStore::new(),
            historical_candles: crate::historical_reader::HistoricalCandleCache::new(),
            http: reqwest::Client::new(),
            ls_auth: None,
            candle_ingestion: Arc::new(
                crate::candle_ingestion::CandleIngestionService::open(&name).unwrap(),
            ),
            data_root: name.clone(),
            gateway_internal_url: String::new(),
            backtest_jobs: crate::backtester::JobStore::new(),
        });
        let (reached_tx, reached_rx) = std::sync::mpsc::channel();
        let (proceed_tx, proceed_rx) = std::sync::mpsc::channel();
        pause_after_read(&path, reached_tx, proceed_rx);
        let worker = std::thread::spawn(move || super::super::bootstrap(state));
        reached_rx.recv_timeout(std::time::Duration::from_secs(5)).expect("bootstrap read the ledger");
        gate::begin_shutdown(&name);
        proceed_tx.send(()).unwrap();
        worker.join().unwrap();
        assert_eq!(REPLAY_ATTEMPTS.lock().unwrap().get(&name).copied(), Some(1), "no second load");
        assert!(!FAILURES.lock().unwrap().contains_key(&name));
        assert!(!root.join("shared/data-integrity/reconcile-failures").exists());
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(gate::wait_for_writers_drained(&name, std::time::Duration::from_millis(200)))
            .expect("integrity_bootstrap writer was released immediately");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn atomic_raw_proof_change_during_replay_restarts_before_publication() {
        let (root, entry, _) = fixture();
        let path = root.join(&entry.proof.raw_response_refs[0]);
        let replacement = fs::read(&path).unwrap();
        let loaded = load_with_one_replacement(root.to_path_buf(), path, replacement);
        assert_eq!(loaded.entries[0], entry);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn continually_changing_ledger_is_generation_busy_and_not_cached() {
        let (root, _, _) = fixture();
        let path = market_ledger_path(&root);
        let mut steps = Vec::new();
        for _ in 0..=MAX_REPLAY_RETRIES {
            let (reached_tx, reached_rx) = std::sync::mpsc::channel();
            let (proceed_tx, proceed_rx) = std::sync::mpsc::channel();
            pause_next_record(&path, reached_tx, proceed_rx);
            steps.push((reached_rx, proceed_tx));
        }
        let worker_root = root.to_path_buf();
        let worker = std::thread::spawn(move || {
            super::super::cached_market_calendar(worker_root.to_str().unwrap())
        });
        for (attempt, (reached, proceed)) in steps.into_iter().enumerate() {
            reached
                .recv_timeout(std::time::Duration::from_secs(5))
                .expect("bounded replay attempt started");
            let mut ledger: MarketCalendarLedger =
                serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
            ledger.generated_at = format!("attempt-{attempt}");
            replace_atomically(&path, &serde_json::to_vec(&ledger).unwrap());
            proceed.send(()).unwrap();
        }
        let error = worker.join().unwrap().unwrap_err();
        assert!(format!("{error:#}").contains("market calendar changed during replay"));
        let kind = error
            .downcast_ref::<crate::series_ledger_store::StoreError>()
            .unwrap()
            .kind;
        assert_eq!(kind, crate::series_ledger_store::ErrorKind::GenerationBusy);
        let classified = crate::candle_store::classify_attempt_error(
            crate::candle_store::UpdateProvider::Ls,
            error,
        );
        assert_eq!(
            classified.kind,
            crate::candle_store::UpdateErrorKind::GenerationBusy
        );
        assert_eq!(classified.error_class, "generation_busy");
        assert_eq!(
            load(root.to_str().unwrap()).unwrap().generated_at,
            "attempt-3"
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn malformed_unchanged_ledger_stays_permanent_format_error() {
        let (root, _, _) = fixture();
        let path = market_ledger_path(&root);
        replace_atomically(&path, b"{invalid");
        let error = super::super::cached_market_calendar(root.to_str().unwrap()).unwrap_err();
        assert!(error
            .downcast_ref::<crate::series_ledger_store::StoreError>()
            .is_none());
        assert!(format!("{error:#}").contains("market calendar required for WAL projection"));
        fs::remove_dir_all(root).unwrap();
    }

    /// BT #92: 재구성 스레드가 패닉해도 `REBUILDING` 표시는 해제된다.
    #[test]
    fn bt92_rebuild_guard_releases_flag_on_panic() {
        let root = "/tmp/bt92-replay-guard";
        match REBUILDING.lock() {
            Ok(mut rebuilding) => { rebuilding.insert(root.to_string()); }
            Err(poisoned) => { poisoned.into_inner().insert(root.to_string()); }
        }
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _guard = RebuildGuard(root.to_string());
            panic!("simulated rebuilder panic");
        }));
        let rebuilding = match REBUILDING.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        assert!(!rebuilding.contains(root), "flag must be cleared by the guard");
    }
}
