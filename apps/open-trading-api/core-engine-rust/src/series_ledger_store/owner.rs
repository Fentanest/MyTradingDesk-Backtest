//! Process owner and nonqueued generation permits. A Tokio mutex alone cannot
//! exclude another process; owner lock files are never replaced or unlinked.
//! Guards keep the StoreHandle alive. Legacy and physical-v2 writers use
//! different typed permits, both acquired before the existing CSV lock.

use super::{
    format::{self, Identity, OwnerManifestV2},
    paths::{self, Dir},
    reader, Caps, ErrorKind, Result, StoreError,
};
use std::{
    collections::{BTreeMap, HashMap},
    fs::File,
    os::{fd::AsRawFd, unix::fs::MetadataExt},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, AtomicUsize, Ordering},
        Arc, LazyLock, Mutex, Weak,
    },
    time::{Duration, Instant},
};
use tokio::sync::{OwnedRwLockReadGuard, OwnedRwLockWriteGuard, RwLock};

pub type IdentityResolver = Arc<dyn Fn(&str) -> Option<Identity> + Send + Sync>;

/// Bounded wait for a short foreign parser decode before fail-closed
/// `GenerationBusy`. A direct `Mutex` holder that never notifies is still
/// detected through the 5 ms wait slices.
pub(crate) const PARSE_WAIT_TIMEOUT: Duration = Duration::from_millis(100);
const PARSE_WAIT_SLICE: Duration = Duration::from_millis(5);
const PARSE_SLOW_HOLD_WARN_NS: u64 = 50_000_000;

#[allow(dead_code)] // Parser-contention diagnostics; exercised by regression tests.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct ParseStats {
    pub(crate) acquisitions: u64,
    pub(crate) wait_hits: u64,
    pub(crate) busy_rejects: u64,
    pub(crate) hold_ns_total: u64,
    pub(crate) hold_ns_max: u64,
    pub(crate) wait_ns_total: u64,
    pub(crate) wait_ns_max: u64,
}

#[derive(Default)]
struct ParseCounters {
    acquisitions: AtomicU64,
    wait_hits: AtomicU64,
    busy_rejects: AtomicU64,
    hold_ns_total: AtomicU64,
    hold_ns_max: AtomicU64,
    wait_ns_total: AtomicU64,
    wait_ns_max: AtomicU64,
}

fn elapsed_ns(duration: Duration) -> u64 {
    duration.as_nanos().min(u64::MAX as u128) as u64
}
type OwnerRegistry = BTreeMap<(u64, u64), Weak<StoreHandle>>;
static REGISTRY: LazyLock<Mutex<OwnerRegistry>> = LazyLock::new(|| Mutex::new(BTreeMap::new()));
pub(crate) struct Budget {
    used: AtomicUsize,
    peak: AtomicUsize,
    limit: usize,
}
impl Budget {
    fn new(limit: usize) -> Arc<Self> {
        Arc::new(Self {
            used: AtomicUsize::new(0),
            peak: AtomicUsize::new(0),
            limit,
        })
    }
    #[cfg(test)]
    pub(crate) fn reset_peak(&self) { self.peak.store(self.used.load(Ordering::Acquire), Ordering::Relaxed); }
    #[cfg(test)]
    pub(crate) fn peak(&self) -> usize { self.peak.load(Ordering::Relaxed) }
    pub fn remaining(&self) -> usize {
        self.limit.saturating_sub(self.used.load(Ordering::Acquire))
    }
    pub fn reserve(self: &Arc<Self>, bytes: usize) -> Result<Ticket> {
        let previous = self.used
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |old| {
                old.checked_add(bytes).filter(|n| *n <= self.limit)
            })
            .map_err(|_| StoreError::new(ErrorKind::CapacityExceeded, "retained memory budget"))?;
        self.peak.fetch_max(previous + bytes, Ordering::Relaxed);
        Ok(Ticket {
            budget: self.clone(),
            bytes,
        })
    }
}
pub(crate) struct Ticket {
    budget: Arc<Budget>,
    bytes: usize,
}
impl Ticket {
    pub(crate) fn bytes(&self) -> usize {
        self.bytes
    }
    pub(crate) fn shrink_to(&mut self, bytes: usize) {
        assert!(bytes <= self.bytes);
        self.budget.used.fetch_sub(self.bytes - bytes, Ordering::AcqRel);
        self.bytes = bytes;
    }
    pub fn grow(&mut self, bytes: usize) -> Result<()> {
        let next = self
            .bytes
            .checked_add(bytes)
            .ok_or_else(|| StoreError::new(ErrorKind::CapacityExceeded, "ticket overflow"))?;
        let mut extra = self.budget.reserve(bytes)?;
        self.bytes = next;
        extra.bytes = 0;
        Ok(())
    }
}
impl Drop for Ticket {
    fn drop(&mut self) {
        self.budget.used.fetch_sub(self.bytes, Ordering::AcqRel);
    }
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct ReadinessFileSig {
    dev: u64,
    ino: u64,
    len: u64,
    mtime: (i64, i64),
    ctime: (i64, i64),
    mode: u32,
}

fn readiness_file_sig(path: &Path) -> Option<ReadinessFileSig> {
    let m = std::fs::metadata(path).ok()?;
    Some(ReadinessFileSig {
        dev: m.dev(),
        ino: m.ino(),
        len: m.len(),
        mtime: (m.mtime(), m.mtime_nsec()),
        ctime: (m.ctime(), m.ctime_nsec()),
        mode: m.mode(),
    })
}

#[derive(Clone)]
pub(crate) struct ReadinessSnapshot {
    pub selection: reader::StoreSelection,
    files: Vec<(PathBuf, Option<ReadinessFileSig>)>,
}

impl ReadinessSnapshot {
    fn current(&self) -> bool {
        self.files
            .iter()
            .all(|(path, before)| &readiness_file_sig(path) == before)
    }
}

pub struct StoreHandle {
    pub(crate) root: Dir,
    maintenance_root: String,
    pub(crate) namespace: Dir,
    pub(crate) uid: u32,
    pub(crate) caps: Caps,
    pub(crate) resolver: IdentityResolver,
    lock: File,
    owner_sha: String,
    lease: Arc<RwLock<()>>,
    startup_write_error: Mutex<Option<String>>,
    recovery_pending: Mutex<BTreeMap<String, String>>,
    /// Per coordinate: (active commit count, monotonic commit sequence). The
    /// sequence advances at every begin and end, so a reader can prove that no
    /// commit started or finished on its coordinate while it was reading.
    active_commits: Mutex<HashMap<String, (usize, u64)>>,
    active_commits_changed: std::sync::Condvar,
    /// Latest SHA-256-verified decoded ACTIVE/root pair (content addressed).
    pub(crate) root_cache: Mutex<Option<reader::RootCacheEntry>>,
    /// Recent SHA-256-verified decoded metadata pages (content addressed).
    pub(crate) page_cache: Mutex<reader::PageCache>,
    /// Recent SHA-256-verified decoded coordinate envelopes (content addressed).
    pub(crate) coordinate_cache: Mutex<reader::CoordinateCache>,
    pub(crate) metadata: Arc<Budget>,
    pub(crate) transient: Arc<Budget>,
    pub(crate) parse: Mutex<()>,
    parse_notify: (Mutex<u64>, std::sync::Condvar),
    parse_counters: ParseCounters,
    pub(crate) metadata_publication: Mutex<()>,
    coordinate_locks: Mutex<BTreeMap<String, Weak<Mutex<()>>>>,
    hot_projection_count: AtomicUsize,
    hot_slot_notify: (Mutex<u64>, std::sync::Condvar),
    metadata_publication_notify: (Mutex<u64>, std::sync::Condvar),
    readiness_cache: Mutex<Option<ReadinessSnapshot>>,
    pub(crate) metadata_index: Mutex<Option<super::writer::VerifiedMetadataIndex>>,
    _memory: Ticket,
}
impl StoreHandle {
    /// Shared parser admission. Uncontended callers take the mutex directly;
    /// a briefly held parser is waited for with immediate release notification,
    /// and a sustained foreign hold fails closed with `GenerationBusy`.
    pub(crate) fn acquire_parse(&self) -> Result<ParseGuard<'_>> {
        self.acquire_parse_op("unspecified")
    }
    pub(crate) fn acquire_parse_with_timeout(&self, timeout: Duration) -> Result<ParseGuard<'_>> {
        self.acquire_parse_with_timeout_op(timeout, "unspecified")
    }
    pub(crate) fn acquire_parse_op(&self, op: &'static str) -> Result<ParseGuard<'_>> {
        self.acquire_parse_with_timeout_op(PARSE_WAIT_TIMEOUT, op)
    }
    pub(crate) fn acquire_parse_with_timeout_op(
        &self,
        timeout: Duration,
        op: &'static str,
    ) -> Result<ParseGuard<'_>> {
        let started = Instant::now();
        match self.parse.try_lock() {
            Ok(guard) => {
                self.parse_counters.acquisitions.fetch_add(1, Ordering::Relaxed);
                return Ok(ParseGuard {
                    handle: self,
                    guard: Some(guard),
                    acquired_at: Instant::now(),
                    op,
                });
            }
            Err(std::sync::TryLockError::Poisoned(_)) => {
                self.parse_counters.busy_rejects.fetch_add(1, Ordering::Relaxed);
                return Err(StoreError::new(ErrorKind::GenerationBusy, "parser occupied"));
            }
            Err(std::sync::TryLockError::WouldBlock) => {}
        }
        self.parse_counters.wait_hits.fetch_add(1, Ordering::Relaxed);
        let deadline = started + timeout;
        loop {
            // Read the notification sequence before retrying so a release
            // between the failed try_lock and the wait cannot be missed.
            let seen = self.parse_notify.seq();
            match self.parse.try_lock() {
                Ok(guard) => {
                    let waited_ns = elapsed_ns(started.elapsed());
                    self.record_parse_wait(waited_ns);
                    self.parse_counters.acquisitions.fetch_add(1, Ordering::Relaxed);
                    if waited_ns >= 1_000_000 {
                        tracing::debug!(
                            wait_ms = waited_ns as f64 / 1_000_000.0,
                            "ledger parser waited for decode release"
                        );
                    }
                    return Ok(ParseGuard {
                        handle: self,
                        guard: Some(guard),
                        acquired_at: Instant::now(),
                        op,
                    });
                }
                Err(std::sync::TryLockError::Poisoned(_)) => {
                    self.record_parse_wait(elapsed_ns(started.elapsed()));
                    self.parse_counters.busy_rejects.fetch_add(1, Ordering::Relaxed);
                    return Err(StoreError::new(ErrorKind::GenerationBusy, "parser occupied"));
                }
                Err(std::sync::TryLockError::WouldBlock) => {}
            }
            let Some(remaining) = deadline.checked_duration_since(Instant::now()) else {
                break;
            };
            if remaining.is_zero() {
                break;
            }
            self.parse_notify
                .wait_changed(seen, remaining.min(PARSE_WAIT_SLICE));
        }
        let waited_ns = elapsed_ns(started.elapsed());
        self.record_parse_wait(waited_ns);
        self.parse_counters.busy_rejects.fetch_add(1, Ordering::Relaxed);
        tracing::debug!(
            wait_ms = waited_ns as f64 / 1_000_000.0,
            "ledger parser wait rejected as GenerationBusy"
        );
        Err(StoreError::new(ErrorKind::GenerationBusy, "parser occupied"))
    }
    fn record_parse_wait(&self, nanos: u64) {
        if nanos == 0 {
            return;
        }
        self.parse_counters
            .wait_ns_total
            .fetch_add(nanos, Ordering::Relaxed);
        self.parse_counters
            .wait_ns_max
            .fetch_max(nanos, Ordering::Relaxed);
    }
    #[allow(dead_code)] // Read-only parser-contention diagnostics snapshot.
    pub(crate) fn parse_stats(&self) -> ParseStats {
        ParseStats {
            acquisitions: self.parse_counters.acquisitions.load(Ordering::Relaxed),
            wait_hits: self.parse_counters.wait_hits.load(Ordering::Relaxed),
            busy_rejects: self.parse_counters.busy_rejects.load(Ordering::Relaxed),
            hold_ns_total: self.parse_counters.hold_ns_total.load(Ordering::Relaxed),
            hold_ns_max: self.parse_counters.hold_ns_max.load(Ordering::Relaxed),
            wait_ns_total: self.parse_counters.wait_ns_total.load(Ordering::Relaxed),
            wait_ns_max: self.parse_counters.wait_ns_max.load(Ordering::Relaxed),
        }
    }
    pub(crate) fn hot_slot_notify(&self) -> &(Mutex<u64>, std::sync::Condvar) {
        &self.hot_slot_notify
    }
    #[cfg(test)]
    pub(crate) fn hot_projection_in_use(&self) -> usize {
        self.hot_projection_count.load(Ordering::Acquire)
    }
    pub(crate) fn metadata_publication_notify(&self) -> &(Mutex<u64>, std::sync::Condvar) {
        &self.metadata_publication_notify
    }
    pub(crate) fn guard_metadata_publication<'a>(
        &'a self,
        guard: std::sync::MutexGuard<'a, ()>,
    ) -> MetadataPublicationGuard<'a> {
        MetadataPublicationGuard {
            guard: Some(guard),
            handle: self,
        }
    }
    pub fn open_owner(root: &Path, caps: &Caps, resolver: IdentityResolver) -> Result<Arc<Self>> {
        Self::open_owner_inner(root, caps, resolver, true)
    }
    /// Mutation tools may join an installation but may not create OWNER or the
    /// namespace. This keeps `inspect` and a typoed data root from normalizing
    /// an unknown path into a writable installation.
    pub fn open_existing_owner(
        root: &Path,
        caps: &Caps,
        resolver: IdentityResolver,
    ) -> Result<Arc<Self>> {
        Self::open_owner_inner(root, caps, resolver, false)
    }
    fn open_owner_inner(
        root: &Path,
        caps: &Caps,
        resolver: IdentityResolver,
        create_installation: bool,
    ) -> Result<Arc<Self>> {
        let maintenance_root = std::fs::canonicalize(root)
            .map_err(|e| StoreError::storage("canonical maintenance root", e))?
            .to_string_lossy()
            .into_owned();
        let root = Dir::open_root(root)?;
        let id = root.identity()?;
        let mut registry = REGISTRY
            .lock()
            .map_err(|_| StoreError::new(ErrorKind::OwnerMismatch, "registry poisoned"))?;
        registry.retain(|_, v| v.strong_count() > 0);
        if let Some(handle) = registry.get(&id).and_then(Weak::upgrade) {
            handle.assert_owner()?;
            return Ok(handle);
        }
        let namespace = root.descend(paths::NAMESPACE, create_installation)?;
        let uid = unsafe { libc::geteuid() };
        let lock = namespace.regular("OWNER.lock", uid, create_installation)?;
        if unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } < 0 {
            let io = std::io::Error::last_os_error();
            let kind = if io.raw_os_error() == Some(libc::EWOULDBLOCK) {
                ErrorKind::OwnerBusy
            } else {
                ErrorKind::StorageUnavailable
            };
            return Err(StoreError {
                kind,
                detail: "flock OWNER.lock".into(),
                io: Some(io),
                missing_calendar_date: None,
            });
        }
        let metadata = Budget::new(caps.max_metadata_lock_pin_cache_bytes);
        let memory = metadata.reserve(std::mem::size_of::<Self>() + 4096)?;
        let owner = match namespace.read("OWNER.json", uid, caps.max_metadata_root_bytes) {
            Ok(file) => {
                format::decode_owner(&file.bytes, caps)?;
                file
            }
            Err(e) if e.is_not_found() => {
                if !create_installation {
                    return Err(StoreError::new(
                        ErrorKind::OwnerMismatch,
                        "existing installation has no owner manifest",
                    ));
                }
                // Unknown pre-existing content is not an installation we may claim.
                if !namespace.owner_shell_only()? {
                    return Err(StoreError::new(
                        ErrorKind::OwnerMismatch,
                        "missing owner manifest in nonempty namespace",
                    ));
                }
                let mut random = [0u8; 32];
                let mut at = 0;
                while at < random.len() {
                    let n = unsafe {
                        libc::getrandom(random[at..].as_mut_ptr().cast(), random.len() - at, 0)
                    };
                    if n < 0 {
                        let io = std::io::Error::last_os_error();
                        if io.kind() == std::io::ErrorKind::Interrupted {
                            continue;
                        }
                        return Err(StoreError::storage("installation entropy", io));
                    }
                    if n == 0 {
                        return Err(StoreError::new(
                            ErrorKind::StorageUnavailable,
                            "empty installation entropy",
                        ));
                    }
                    at += n as usize;
                }
                let doc = OwnerManifestV2 {
                    physical_format_version: 2,
                    installation_id: hex::encode(random),
                    created_at: chrono::Utc::now().to_rfc3339(),
                };
                namespace.create_owner_manifest(&format::encode(&doc)?)?;
                namespace.read("OWNER.json", uid, caps.max_metadata_root_bytes)?
            }
            Err(e) => return Err(e),
        };
        tracing::trace!(
            dev = owner.dev,
            inode = owner.inode,
            "M2 owner manifest FD observed"
        );
        let handle = Arc::new(Self {
            root,
            maintenance_root,
            namespace,
            uid,
            caps: caps.clone(),
            resolver,
            lock,
            owner_sha: owner.sha256,
            lease: Arc::new(RwLock::new(())),
            startup_write_error: Mutex::new(None),
            recovery_pending: Mutex::new(BTreeMap::new()),
            active_commits: Mutex::new(HashMap::new()),
            active_commits_changed: std::sync::Condvar::new(),
            root_cache: Mutex::new(None),
            page_cache: Mutex::new(reader::PageCache::new()),
            coordinate_cache: Mutex::new(reader::DecodeCache::new()),
            metadata,
            transient: Budget::new(caps.max_hot_transient_bytes),
            parse: Mutex::new(()),
            parse_notify: (Mutex::new(0), std::sync::Condvar::new()),
            parse_counters: ParseCounters::default(),
            metadata_publication: Mutex::new(()),
            coordinate_locks: Mutex::new(BTreeMap::new()),
            hot_projection_count: AtomicUsize::new(0),
            hot_slot_notify: (Mutex::new(0), std::sync::Condvar::new()),
            metadata_publication_notify: (Mutex::new(0), std::sync::Condvar::new()),
            readiness_cache: Mutex::new(None),
            metadata_index: Mutex::new(None),
            _memory: memory,
        });
        handle.assert_owner()?;
        registry.insert(id, Arc::downgrade(&handle));
        Ok(handle)
    }
    pub fn for_registered_root(root: &Path) -> Result<Arc<Self>> {
        let id = Dir::open_root(root)?.identity()?;
        let handle = REGISTRY
            .lock()
            .map_err(|_| StoreError::new(ErrorKind::OwnerMismatch, "registry poisoned"))?
            .get(&id)
            .and_then(Weak::upgrade)
            .ok_or_else(|| StoreError::new(ErrorKind::OwnerMismatch, "root is not registered"))?;
        handle.assert_owner()?;
        Ok(handle)
    }
    pub(crate) fn assert_owner(&self) -> Result<()> {
        if self.root.descend(paths::NAMESPACE, false)?.identity()? != self.namespace.identity()? {
            return Err(StoreError::new(
                ErrorKind::OwnerMismatch,
                "namespace replaced",
            ));
        }
        let current = self.namespace.regular("OWNER.lock", self.uid, false)?;
        let a = self
            .lock
            .metadata()
            .map_err(|e| StoreError::storage("owner fstat", e))?;
        let b = current
            .metadata()
            .map_err(|e| StoreError::storage("owner path fstat", e))?;
        if a.dev() != b.dev() || a.ino() != b.ino() || a.nlink() != 1 {
            return Err(StoreError::new(
                ErrorKind::OwnerMismatch,
                "owner lock inode changed",
            ));
        }
        if self
            .namespace
            .read("OWNER.json", self.uid, self.caps.max_metadata_root_bytes)?
            .sha256
            != self.owner_sha
        {
            return Err(StoreError::new(
                ErrorKind::OwnerMismatch,
                "owner manifest changed",
            ));
        }
        Ok(())
    }
    pub(crate) fn shared(self: &Arc<Self>) -> Result<SharedLease> {
        self.assert_owner()?;
        let guard =
            self.lease.clone().try_read_owned().map_err(|_| {
                StoreError::new(ErrorKind::GenerationBusy, "generation exclusive held")
            })?;
        Ok(SharedLease {
            handle: self.clone(),
            _guard: guard,
        })
    }
    // Audit receives the registered owner directly; no hidden OWNER read or
    // parser mutex is acquired here. Prepared bytes authenticate it separately.
    pub(crate) fn audit_lease(self: &Arc<Self>) -> Result<(SharedLease, crate::candle_store::collection_gate::Writer)> {
        self.audit_admission()?;
        let guard = self.lease.clone().try_read_owned()
            .map_err(|_| StoreError::new(ErrorKind::GenerationBusy, "audit generation busy"))?;
        Ok((SharedLease { handle: self.clone(), _guard: guard },
            crate::candle_store::collection_gate::audit_writer(&self.maintenance_root)
                .map_err(|e| StoreError::new(ErrorKind::GenerationBusy, e.to_string()))?))
    }
    pub(crate) fn audit_root(&self) -> &str { &self.maintenance_root }
    pub(crate) fn audit_owner_sha(&self) -> &str { &self.owner_sha }
    pub(crate) fn audit_admission(&self) -> Result<()> {
        let status = self.startup_write_error.try_lock()
            .map_err(|_| StoreError::new(ErrorKind::GenerationBusy, "audit admission busy"))?;
        if status.is_some() { return Err(StoreError::new(ErrorKind::StorageUnavailable, "startup admission revoked")); }
        if !crate::candle_store::collection_gate::audit_allowed(&self.maintenance_root) {
            return Err(StoreError::new(ErrorKind::GenerationBusy, "audit maintenance/retirement busy"));
        }
        let current = Dir::open_root(Path::new(&self.maintenance_root))?;
        if current.identity()? != self.root.identity()? || current.descend(paths::NAMESPACE, false)?.identity()? != self.namespace.identity()? {
            return Err(StoreError::new(ErrorKind::OwnerMismatch, "audit namespace replaced"));
        }
        let lock = self.namespace.regular("OWNER.lock", self.uid, false)?;
        let a = self.lock.metadata().map_err(|e| StoreError::storage("audit owner", e))?;
        let b = lock.metadata().map_err(|e| StoreError::storage("audit owner path", e))?;
        if a.dev() != b.dev() || a.ino() != b.ino() || a.nlink() != 1 {
            return Err(StoreError::new(ErrorKind::OwnerMismatch, "audit owner lock replaced"));
        }
        Ok(())
    }
    pub(crate) fn audit_pending(&self, coordinate: &str) -> Result<bool> {
        Ok(self.recovery_pending.try_lock().map_err(|_| StoreError::new(ErrorKind::GenerationBusy, "audit pending busy"))?.contains_key(coordinate))
    }
    /// Record the validated selection and the exact files that authorized it.
    /// The health path reuses this snapshot only while every signature is
    /// unchanged; it never promotes a changed or unvalidated store.
    pub(crate) fn record_readiness(
        &self,
        selection: reader::StoreSelection,
        root: Option<&format::MetadataRootV2>,
    ) {
        let base = Path::new(&self.maintenance_root).join(paths::NAMESPACE);
        let files = match selection {
            reader::StoreSelection::New => {
                let mut files = vec![(base.join("ACTIVE.json"), readiness_file_sig(&base.join("ACTIVE.json")))];
                if let Some(root) = root {
                    let ref_path = base.join(paths::root_ref(&root.ledger_epoch, root.metadata_generation));
                    files.push((ref_path.clone(), readiness_file_sig(&ref_path)));
                }
                files
            }
            reader::StoreSelection::Legacy => {
                let active = base.join("ACTIVE.json");
                let legacy = Path::new(&self.maintenance_root).join(paths::LEGACY);
                vec![
                    (active.clone(), readiness_file_sig(&active)),
                    (legacy.clone(), readiness_file_sig(&legacy)),
                ]
            }
            reader::StoreSelection::NoStore => {
                let active = base.join("ACTIVE.json");
                let legacy = Path::new(&self.maintenance_root).join(paths::LEGACY);
                // A stray namespace entry turns NoStore into NoStoreWithCandidate;
                // the directory signature makes that arrival invalidate the snapshot.
                vec![
                    (base.clone(), readiness_file_sig(&base)),
                    (active.clone(), readiness_file_sig(&active)),
                    (legacy.clone(), readiness_file_sig(&legacy)),
                ]
            }
        };
        if let Ok(mut cache) = self.readiness_cache.lock() {
            *cache = Some(ReadinessSnapshot { selection, files });
        }
    }
    pub(crate) fn cached_readiness(&self) -> Option<ReadinessSnapshot> {
        let cache = self.readiness_cache.lock().ok()?;
        cache.as_ref().filter(|snapshot| snapshot.current()).cloned()
    }
    pub(crate) fn clear_metadata_index(&self) {
        if let Ok(mut index) = self.metadata_index.lock() {
            *index = None;
        }
    }
    pub(crate) fn clear_readiness(&self) {
        self.clear_metadata_index();
        if let Ok(mut cache) = self.readiness_cache.lock() {
            *cache = None;
        }
    }
    pub fn try_read_view(self: &Arc<Self>) -> Result<reader::ReadView> {
        reader::ReadView::open(self.shared()?)
    }
    fn maintenance_writer(&self) -> Result<crate::candle_store::collection_gate::Writer> {
        crate::candle_store::collection_gate::writer(&self.maintenance_root)
            .map_err(|e| StoreError::new(ErrorKind::GenerationBusy, e.to_string()))
    }
    pub fn try_legacy_write(self: &Arc<Self>) -> Result<LegacyWritePermit> {
        self.check_startup_write()?;
        let lease = self.shared()?;
        let selection = reader::select(self)?;
        match selection {
            reader::StoreSelection::Legacy | reader::StoreSelection::NoStore => {
                Ok(LegacyWritePermit {
                    lease,
                    _maintenance: self.maintenance_writer()?,
                })
            }
            reader::StoreSelection::New => Err(StoreError::new(
                ErrorKind::NewActiveReadOnly,
                "new ACTIVE refuses old writer",
            )),
        }
    }
    /// Write admission: a reader decoding under the parser mutex for a few ms
    /// is contention, not a store fault. Spin-yield for at most ~5 ms of wall
    /// clock to absorb that very short occupancy; a longer occupancy still
    /// reports `GenerationBusy: parser occupied` to the callers' own retries.
    fn open_view_for_write(self: &Arc<Self>) -> Result<reader::ReadView> {
        let deadline = std::time::Instant::now() + std::time::Duration::from_millis(5);
        loop {
            match reader::ReadView::open_for_write(self.shared()?) {
                Err(error)
                    if error.kind == ErrorKind::GenerationBusy
                        && error.detail == "parser occupied"
                        && std::time::Instant::now() < deadline =>
                {
                    std::thread::yield_now();
                }
                result => return result,
            }
        }
    }
    pub fn try_new_write(self: &Arc<Self>) -> Result<NewWritePermit> {
        self.check_startup_write()?;
        let view = match self.open_view_for_write() {
            Ok(view) if view.selection() == reader::StoreSelection::New => view,
            Ok(_) => {
                return Err(StoreError::new(
                    ErrorKind::NewActiveReadOnly,
                    "physical-v2 writer requires ACTIVE",
                ))
            }
            Err(error) => return Err(error),
        };
        Ok(NewWritePermit {
            view,
            _maintenance: self.maintenance_writer()?,
        })
    }
    pub fn try_runtime_write(self: &Arc<Self>) -> Result<RuntimeWritePermit> {
        self.check_startup_write()?;
        let view = self.open_view_for_write()?;
        if view.selection() == reader::StoreSelection::New {
            return Ok(RuntimeWritePermit::New(NewWritePermit {
                view,
                _maintenance: self.maintenance_writer()?,
            }));
        }
        drop(view);
        self.try_legacy_write().map(RuntimeWritePermit::Legacy)
    }
    pub fn try_exclusive(self: &Arc<Self>, purpose: ExclusivePurpose) -> Result<ExclusiveLease> {
        self.check_startup_write()?;
        self.assert_owner()?;
        let guard = self.lease.clone().try_write_owned().map_err(|_| {
            StoreError::new(
                ErrorKind::GenerationBusy,
                "shared generation holders remain",
            )
        })?;
        self.clear_metadata_index();
        if reader::select(self)? == reader::StoreSelection::New {
            return Err(StoreError::new(
                ErrorKind::NewActiveReadOnly,
                "new ACTIVE refuses old exclusive writer",
            ));
        }
        Ok(ExclusiveLease {
            handle: self.clone(),
            purpose,
            _guard: guard,
        })
    }
    pub fn try_tool_exclusive(
        self: &Arc<Self>,
        purpose: ToolExclusivePurpose,
        expected_active: Option<&str>,
    ) -> Result<ToolExclusiveLease> {
        self.check_startup_write()?;
        self.assert_owner()?;
        let guard = self.lease.clone().try_write_owned().map_err(|_| {
            StoreError::new(
                ErrorKind::GenerationBusy,
                "shared generation holders remain",
            )
        })?;
        self.clear_metadata_index();
        let actual =
            match self
                .namespace
                .read("ACTIVE.json", self.uid, self.caps.max_metadata_root_bytes)
            {
                Ok(file) => Some(file.sha256),
                Err(error) if error.is_not_found() => None,
                Err(error) => return Err(error),
            };
        if actual.as_deref() != expected_active {
            return Err(StoreError::new(
                ErrorKind::IdentityMismatch,
                format!(
                    "expected ACTIVE {:?}, observed {:?}",
                    expected_active, actual
                ),
            ));
        }
        Ok(ToolExclusiveLease {
            handle: self.clone(),
            purpose,
            expected_active: actual,
            _guard: guard,
        })
    }
    #[allow(dead_code)] // Reader accounting diagnostics; exercised by actual fixture tests.
    pub fn memory_usage(&self) -> (usize, usize) {
        (
            self.metadata.used.load(Ordering::Acquire),
            self.transient.used.load(Ordering::Acquire),
        )
    }
    pub(crate) fn block_startup_writes(&self, reason: String) {
        *self
            .startup_write_error
            .lock()
            .expect("startup write status") = Some(reason);
    }
    /// Process diagnostics mirror durable WAL and audit quarantine state.
    /// Read-only receipt observations cannot clear a coordinate.
    pub(crate) fn set_projection_pending(&self, coordinate: &str, reason: Option<&str>) {
        let mut pending = self.recovery_pending.lock().expect("projection status");
        if let Some(reason) = reason {
            if !pending.contains_key(coordinate) && pending.len() >= self.caps.max_series {
                drop(pending);
                self.block_startup_writes("recovery pending coordinate capacity exceeded".into());
                return;
            }
            pending.insert(coordinate.to_owned(), reason.to_owned());
        } else {
            pending.remove(coordinate);
        }
    }
    pub(crate) fn projection_pending(&self, coordinate: &str) -> bool {
        self.recovery_pending
            .lock()
            .expect("projection status")
            .contains_key(coordinate)
    }
    /// RAII guard marking an in-process physical-v2 commit as actively executing
    /// on `coordinate`. Automatically clears on both `Ok` completion and `Err`
    /// / unwind so a failed or stalled `projection_pending` entry is never
    /// misclassified as transient contention.
    pub(crate) fn begin_active_commit(self: &Arc<Self>, coordinate: &str) -> ActiveCommitGuard {
        let mut active = self.active_commits.lock().expect("active commits");
        let slot = active.entry(coordinate.to_owned()).or_insert((0, 0));
        slot.0 += 1;
        slot.1 = slot.1.wrapping_add(1);
        ActiveCommitGuard {
            handle: Arc::clone(self),
            coordinate: coordinate.to_owned(),
        }
    }
    /// Monotonic per-coordinate commit sequence (changes at every commit begin
    /// and end on exactly this coordinate; siblings never touch it).
    pub(crate) fn coordinate_commit_seq(&self, coordinate: &str) -> u64 {
        self.active_commits
            .lock()
            .ok()
            .and_then(|active| active.get(coordinate).map(|slot| slot.1))
            .unwrap_or(0)
    }
    /// `(active commit count, commit sequence)` read under one lock.
    pub(crate) fn active_commit_state(&self, coordinate: &str) -> (usize, u64) {
        self.active_commits
            .lock()
            .ok()
            .and_then(|active| active.get(coordinate).copied())
            .unwrap_or((0, 0))
    }
    pub(crate) fn is_commit_active(&self, coordinate: &str) -> bool {
        self.active_commits
            .lock()
            .ok()
            .is_some_and(|active| active.get(coordinate).map_or(0, |slot| slot.0) > 0)
    }
    /// Event-based wait for an in-process commit on `coordinate` to finish.
    /// Returns `true` immediately when none is active (so a stale pending marker
    /// or damaged coordinate never waits), and `false` only if `timeout` expires
    /// while a commit is still active.
    pub(crate) fn wait_active_commit_clear(
        &self,
        coordinate: &str,
        timeout: std::time::Duration,
    ) -> bool {
        let deadline = std::time::Instant::now() + timeout;
        let Ok(mut active) = self.active_commits.lock() else {
            return false;
        };
        while active.get(coordinate).map_or(0, |slot| slot.0) > 0 {
            let Some(left) = deadline.checked_duration_since(std::time::Instant::now()) else {
                return false;
            };
            match self.active_commits_changed.wait_timeout(active, left) {
                Ok((guard, _)) => active = guard,
                Err(_) => return false,
            }
        }
        true
    }
    pub(crate) fn coordinate_projection_busy(&self, coordinate: &str) -> bool {
        let Ok(locks) = self.coordinate_locks.lock() else {
            return false;
        };
        locks
            .get(coordinate)
            .and_then(Weak::upgrade)
            .is_some_and(|lock| lock.try_lock().is_err())
    }
    pub(crate) fn audit_recovery_snapshot(&self) -> Result<(Option<String>, BTreeMap<String, String>)> {
        let startup = self.startup_write_error.lock()
            .map_err(|_| StoreError::new(ErrorKind::OwnerMismatch, "startup recovery status poisoned"))?;
        let pending = self.recovery_pending.lock()
            .map_err(|_| StoreError::new(ErrorKind::OwnerMismatch, "projection recovery status poisoned"))?;
        Ok((startup.clone(), pending.clone()))
    }
    pub(crate) fn recovery_status(&self) -> serde_json::Value {
        let pending = self.recovery_pending.lock().expect("projection status");
        let mut reasons = BTreeMap::<&str, usize>::new();
        for reason in pending.values() {
            *reasons.entry(reason.as_str()).or_default() += 1;
        }
        serde_json::json!({"pending_count": pending.len(), "pending_reasons": reasons})
    }
    pub(crate) fn coordinate_lock(&self, coordinate: &str) -> Result<Arc<Mutex<()>>> {
        let mut locks = self
            .coordinate_locks
            .lock()
            .map_err(|_| StoreError::new(ErrorKind::GenerationBusy, "coordinate locks poisoned"))?;
        locks.retain(|_, lock| lock.strong_count() > 0);
        if let Some(lock) = locks.get(coordinate).and_then(Weak::upgrade) {
            return Ok(lock);
        }
        let lock = Arc::new(Mutex::new(()));
        locks.insert(coordinate.to_owned(), Arc::downgrade(&lock));
        Ok(lock)
    }
    pub(crate) fn check_startup_write(&self) -> Result<()> {
        if let Some(reason) = &*self
            .startup_write_error
            .lock()
            .map_err(|_| StoreError::new(ErrorKind::OwnerMismatch, "startup status poisoned"))?
        {
            return Err(StoreError::new(
                ErrorKind::StorageUnavailable,
                reason.clone(),
            ));
        }
        Ok(())
    }
}
/// RAII parser occupancy guard. Releases the mutex before notifying waiters
/// and records hold time plus structured slow-hold warning.
pub(crate) struct ParseGuard<'a> {
    handle: &'a StoreHandle,
    guard: Option<std::sync::MutexGuard<'a, ()>>,
    acquired_at: Instant,
    op: &'static str,
}
impl Drop for ParseGuard<'_> {
    fn drop(&mut self) {
        let held_ns = elapsed_ns(self.acquired_at.elapsed());
        // Release first: waiters must not wake while the mutex is still held.
        drop(self.guard.take());
        self.handle
            .parse_counters
            .hold_ns_total
            .fetch_add(held_ns, Ordering::Relaxed);
        self.handle
            .parse_counters
            .hold_ns_max
            .fetch_max(held_ns, Ordering::Relaxed);
        self.handle.parse_notify.bump();
        if held_ns >= PARSE_SLOW_HOLD_WARN_NS {
            tracing::warn!(
                op = self.op,
                hold_ms = held_ns as f64 / 1_000_000.0,
                "ledger parser held long"
            );
        }
    }
}
/// Single bounded wait used by write admission checks. Callers already own
/// bounded retry layers, so this must not add another unbounded/multiplied
/// wait: a sustained parser hold fails closed here after at most 200 ms.
const SELECT_DURING_WRITE_PARSE_TIMEOUT: Duration = Duration::from_millis(200);

/// A writer already holds the generation permit, so a reader briefly occupying
/// the parser while it decodes is contention, not a store fault. The write
/// path still explicitly verifies parser availability (the legacy contract
/// that a held parser fails closed) and absorbs a short occupancy once.
fn select_during_write(handle: &StoreHandle) -> Result<reader::StoreSelection> {
    let parse = handle.acquire_parse_with_timeout(SELECT_DURING_WRITE_PARSE_TIMEOUT)?;
    drop(parse);
    reader::select(handle)
}
pub(crate) struct ActiveCommitGuard {
    handle: Arc<StoreHandle>,
    coordinate: String,
}
impl Drop for ActiveCommitGuard {
    fn drop(&mut self) {
        if let Ok(mut active) = self.handle.active_commits.lock() {
            if let Some(slot) = active.get_mut(&self.coordinate) {
                slot.0 = slot.0.saturating_sub(1);
                slot.1 = slot.1.wrapping_add(1);
                if slot.0 == 0 {
                    self.handle.active_commits_changed.notify_all();
                }
            }
        }
    }
}
pub(crate) struct SharedLease {
    pub handle: Arc<StoreHandle>,
    _guard: OwnedRwLockReadGuard<()>,
}
pub struct LegacyWritePermit {
    _maintenance: crate::candle_store::collection_gate::Writer,
    lease: SharedLease,
}
pub(crate) struct HotProjectionSlot {
    handle: Arc<StoreHandle>,
}
impl Drop for HotProjectionSlot {
    fn drop(&mut self) {
        self.handle
            .hot_projection_count
            .fetch_sub(1, Ordering::AcqRel);
        self.handle.hot_slot_notify.bump();
    }
}
/// Release notification: a sequence counter plus condvar so bounded waiters
/// wake on release instead of sleep-polling (no lost wakeup: waiters compare
/// the sequence they observed before their failed attempt).
pub(crate) trait SeqNotify {
    fn seq(&self) -> u64;
    fn bump(&self);
    /// Wait until the sequence differs from `seen` or `timeout` elapses.
    fn wait_changed(&self, seen: u64, timeout: std::time::Duration);
}
impl SeqNotify for (Mutex<u64>, std::sync::Condvar) {
    fn seq(&self) -> u64 {
        *self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
    fn bump(&self) {
        let mut n = self.0.lock().unwrap_or_else(|e| e.into_inner());
        *n = n.wrapping_add(1);
        drop(n);
        self.1.notify_all();
    }
    fn wait_changed(&self, seen: u64, timeout: std::time::Duration) {
        let g = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if *g != seen {
            return;
        }
        let _ = self.1.wait_timeout(g, timeout);
    }
}
/// Holds `metadata_publication`; on drop releases the mutex first, then wakes
/// waiters.
pub(crate) struct MetadataPublicationGuard<'a> {
    guard: Option<std::sync::MutexGuard<'a, ()>>,
    handle: &'a StoreHandle,
}
impl Drop for MetadataPublicationGuard<'_> {
    fn drop(&mut self) {
        self.guard.take();
        self.handle.metadata_publication_notify.bump();
    }
}
pub struct NewWritePermit {
    _maintenance: crate::candle_store::collection_gate::Writer,
    pub(crate) view: reader::ReadView,
}
impl NewWritePermit {
    pub(crate) fn handle(&self) -> &Arc<StoreHandle> {
        self.view.handle()
    }
    pub(crate) fn view(&self) -> &reader::ReadView {
        &self.view
    }
    pub(crate) fn begin_hot_projection(&self) -> Result<HotProjectionSlot> {
        let handle = self.handle();
        handle
            .hot_projection_count
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |old| {
                (old < handle.caps.hot_projection_concurrency).then_some(old + 1)
            })
            .map_err(|_| {
                StoreError::new(ErrorKind::GenerationBusy, "hot projection concurrency cap")
            })?;
        Ok(HotProjectionSlot {
            handle: handle.clone(),
        })
    }
    pub fn check_coordinate(&self, root: &Path, coordinate: &str) -> Result<Identity> {
        let handle = self.handle();
        // Admission can have been revoked after this permit was acquired (e.g.
        // another writer's ACTIVE rename succeeded but its fsync failed).
        handle.check_startup_write()?;
        handle.assert_owner()?;
        if Dir::open_root(root)?.identity()? != handle.root.identity()? {
            return Err(StoreError::new(
                ErrorKind::IdentityMismatch,
                "new permit root mismatch",
            ));
        }
        if select_during_write(handle)? != reader::StoreSelection::New {
            return Err(StoreError::new(
                ErrorKind::StorageUnavailable,
                "ACTIVE disappeared during new write",
            ));
        }
        let raw = handle.namespace.read(
            "ACTIVE.json",
            handle.uid,
            handle.caps.max_metadata_root_bytes,
        )?;
        let (active, _) = format::decode_active(&raw.bytes, &handle.caps)?;
        if self
            .view
            .active()
            .is_none_or(|pinned| pinned.ledger_epoch != active.ledger_epoch)
        {
            return Err(StoreError::new(
                ErrorKind::UnknownActivation,
                "new permit epoch changed",
            ));
        }
        reader::resolve(handle, coordinate)
    }
}
pub enum RuntimeWritePermit {
    Legacy(LegacyWritePermit),
    New(NewWritePermit),
}
impl RuntimeWritePermit {
    pub fn check_coordinate(&self, root: &Path, coordinate: &str) -> Result<Identity> {
        match self {
            Self::Legacy(permit) => permit.check_coordinate(root, coordinate),
            Self::New(permit) => permit.check_coordinate(root, coordinate),
        }
    }
}
impl LegacyWritePermit {
    pub(crate) fn clear_projection_pending(&self, coordinate: &str) {
        self.lease.handle.set_projection_pending(coordinate, None);
    }

    pub fn check_coordinate(&self, root: &Path, coordinate: &str) -> Result<Identity> {
        self.lease.handle.assert_owner()?;
        if Dir::open_root(root)?.identity()? != self.lease.handle.root.identity()? {
            return Err(StoreError::new(
                ErrorKind::IdentityMismatch,
                "permit root mismatch",
            ));
        }
        // Recheck ACTIVE immediately before caller write; never trust a permit
        // after an unauthorized external activation/manifest replacement.
        if reader::select(&self.lease.handle)? == reader::StoreSelection::New {
            return Err(StoreError::new(
                ErrorKind::NewActiveReadOnly,
                "ACTIVE changed",
            ));
        }
        reader::resolve(&self.lease.handle, coordinate)
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExclusivePurpose {
    BootstrapLegacy,
    // Fresh-install bootstrap writes an empty physical-v2 store before any
    // legacy checkpoint can be created. Retained for diagnostics only.
    #[allow(dead_code)]
    BootstrapEmptyNew,
    #[allow(dead_code)] // Explicit reconciliation API is retained for the later tool.
    ReconcileLegacy,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolExclusivePurpose {
    Activate,
    ReconcilePhysical,
}
pub struct ToolExclusiveLease {
    pub(crate) handle: Arc<StoreHandle>,
    pub purpose: ToolExclusivePurpose,
    expected_active: Option<String>,
    _guard: OwnedRwLockWriteGuard<()>,
}
impl ToolExclusiveLease {
    pub fn check_root(&self, root: &Path) -> Result<()> {
        self.handle.assert_owner()?;
        if Dir::open_root(root)?.identity()? != self.handle.root.identity()? {
            return Err(StoreError::new(
                ErrorKind::IdentityMismatch,
                "tool exclusive root mismatch",
            ));
        }
        Ok(())
    }
    pub fn expected_active(&self) -> Option<&str> {
        self.expected_active.as_deref()
    }
}
pub struct ExclusiveLease {
    handle: Arc<StoreHandle>,
    pub purpose: ExclusivePurpose,
    _guard: OwnedRwLockWriteGuard<()>,
}
impl ExclusiveLease {
    pub(crate) fn check_root(&self, root: &Path) -> Result<()> {
        if Dir::open_root(root)?.identity()? != self.handle.root.identity()? {
            return Err(StoreError::new(
                ErrorKind::IdentityMismatch,
                "exclusive root mismatch",
            ));
        }
        self.recheck()?;
        Ok(())
    }
    pub fn recheck(&self) -> Result<reader::StoreSelection> {
        tracing::trace!(purpose=?self.purpose, "M2 exclusive admission recheck");
        self.handle.assert_owner()?;
        let s = reader::select(&self.handle)?;
        if s == reader::StoreSelection::New {
            return Err(StoreError::new(ErrorKind::NewActiveReadOnly, "new ACTIVE"));
        }
        Ok(s)
    }
}
