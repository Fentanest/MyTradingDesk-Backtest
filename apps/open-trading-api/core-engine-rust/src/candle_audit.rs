//! BT-BOOT-AUDIT A: synchronous, one-coordinate observation only. No worker,
//! endpoint, repair or success cache. inspect stays read-only; the separate B
//! entry point may record a confirmed finding while its typed fence is held.
use crate::{
    boot_recovery_metrics::Source,
    candle_authority::{self as authority, Rows},
    series_ledger_store::{
        format::{self, ActiveV2, CoordinateEnvelopeV2, MetadataPageV2, MetadataRootV2},
        owner::{Budget, StoreHandle, Ticket},
        paths::Dir,
        reader, ErrorKind, StoreError,
    },
};
use anyhow::{ensure, Context, Result};
use std::{
    cell::RefCell,
    fs::{File, Metadata},
    io::{self, Read},
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    rc::Rc,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};

mod quarantine;
pub(crate) use quarantine::{RecordContext, Recording};

const RATE: f64 = 8.0 * 1024.0 * 1024.0;
const BURST: f64 = 1024.0 * 1024.0;
const QUANTUM: u64 = 25_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Outcome {
    Verified,
    Corruption,
    Unavailable,
    Changed,
    Nonterminal,
    Cancelled,
    Busy,
    GlobalTrust,
}
#[derive(Debug)]
struct Stop(Outcome);
impl std::fmt::Display for Stop {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "audit {:?}", self.0)
    }
}
impl std::error::Error for Stop {}
#[derive(Clone, Debug, Default)]
pub(crate) struct Counters {
    pub bytes: [u64; 7],
    pub cpu_ns: u64,
    pub sleep_ns: u64,
    pub fences: u64,
    pub fence_max_ns: u64,
    pub fence_overruns: u64,
    pub fence_reads: u64,
    pub fence_decodes: u64,
    pub fence_sleeps: u64,
    pub marker_write_ns: u64,
}
#[derive(Debug)]
pub(crate) struct Report {
    pub recording: Recording,
    pub outcome: Outcome,
    #[allow(dead_code)]
    // Returned identity consumed by the future C caller, exercised by A fixtures.
    pub coordinate: String,
    pub epoch: Option<String>,
    #[cfg(test)]
    pub read_trace: Vec<(u64, usize)>,
    pub tx: Option<String>,
    pub new_sha: Option<String>,
    pub detail: Option<String>,
    pub counters: Counters,
    pub rows_verified: Option<usize>,
    pub canonical_sha256: Option<String>,
}
pub(crate) trait Clock {
    fn wall(&self) -> u64;
    fn cpu(&self) -> u64;
    fn sleep(&self, duration: Duration);
}
struct SystemClock {
    start: Instant,
}
impl Clock for SystemClock {
    fn wall(&self) -> u64 {
        self.start.elapsed().as_nanos() as u64
    }
    fn cpu(&self) -> u64 {
        let mut t = libc::timespec {
            tv_sec: 0,
            tv_nsec: 0,
        };
        // Linux is the repository's runtime target. Failure is not a zero CPU reading.
        assert_eq!(
            unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &mut t) },
            0
        );
        t.tv_sec as u64 * 1_000_000_000 + t.tv_nsec as u64
    }
    fn sleep(&self, duration: Duration) {
        std::thread::sleep(duration);
    }
}
struct Control {
    root: String,
    budget: Arc<Budget>,
    cancel: Arc<AtomicBool>,
    clock: Rc<dyn Clock>,
    start_wall: u64,
    start_cpu: u64,
    last_tokens: u64,
    last_cpu: u64,
    last_cpu_wall: u64,
    cpu_credit: f64,
    tokens: f64,
    counters: Counters,
    stop: Option<Outcome>,
    in_fence: bool,
    parse: Option<Ticket>,
    parse_steps: usize,
    #[cfg(test)]
    read_trace: Vec<(u64, usize)>,
}
thread_local! { static CONTROL: RefCell<Option<Rc<RefCell<Control>>>> = const { RefCell::new(None) }; }
fn current() -> Option<Rc<RefCell<Control>>> {
    CONTROL.with(|c| c.borrow().clone())
}
struct Scope;
impl Drop for Scope {
    fn drop(&mut self) {
        CONTROL.with(|c| {
            c.borrow_mut().take();
        });
    }
}
fn stop(c: &mut Control, why: Outcome) -> io::Error {
    c.stop = Some(why);
    io::Error::other(Stop(why))
}
fn checked(c: &mut Control) -> io::Result<()> {
    if c.cancel.load(Ordering::Acquire) {
        return Err(stop(c, Outcome::Cancelled));
    }
    if let Some(reason) = c.stop {
        return Err(io::Error::other(Stop(reason)));
    }
    Ok(())
}
fn sleep(c: &mut Control, ns: u64) -> io::Result<()> {
    if c.in_fence {
        c.counters.fence_sleeps += 1;
        return Err(stop(c, Outcome::Changed));
    }
    let ns = ns.min(25_000_000);
    c.clock.sleep(Duration::from_nanos(ns));
    c.counters.sleep_ns += ns;
    checked(c)
}
fn cpu_pace(c: &mut Control, force: bool) -> io::Result<()> {
    checked(c)?;
    loop {
        let cpu = c.clock.cpu();
        let wall = c.clock.wall();
        c.counters.cpu_ns = cpu.saturating_sub(c.start_cpu);
        c.cpu_credit = (c.cpu_credit + wall.saturating_sub(c.last_cpu_wall) as f64 * 0.2
            - cpu.saturating_sub(c.last_cpu) as f64)
            .min(QUANTUM as f64);
        c.last_cpu = cpu;
        c.last_cpu_wall = wall;
        let local_debt = (-c.cpu_credit * 5.0).max(0.0).ceil() as u64;
        let total_debt = if force {
            c.counters
                .cpu_ns
                .saturating_mul(5)
                .saturating_sub(wall.saturating_sub(c.start_wall))
        } else {
            0
        };
        let debt = local_debt.max(total_debt);
        if debt == 0 {
            return Ok(());
        }
        sleep(c, debt)?;
    }
}
pub(crate) fn pace() -> Result<()> {
    if let Some(c) = current() {
        cpu_pace(&mut c.borrow_mut(), false)?;
    }
    Ok(())
}
pub(crate) fn budget(root: &str) -> Option<Arc<Budget>> {
    current().and_then(|c| {
        let c = c.borrow();
        (c.root == root).then(|| c.budget.clone())
    })
}
/// Both CountRead and HashRead enter here exactly once per underlying read.
pub(crate) fn read<R: Read>(inner: &mut R, buf: &mut [u8], source: Source) -> io::Result<usize> {
    let Some(shared) = current() else {
        return inner.read(buf);
    };
    let mut c = shared.borrow_mut();
    checked(&mut c)?;
    if c.in_fence {
        c.counters.fence_reads += 1;
        return Err(stop(&mut c, Outcome::Changed));
    }
    cpu_pace(&mut c, false)?;
    let requested = buf.len().min(64 * 1024);
    loop {
        let now = c.clock.wall();
        c.tokens = (c.tokens + now.saturating_sub(c.last_tokens) as f64 * RATE / 1e9).min(BURST);
        c.last_tokens = now;
        if c.tokens >= requested as f64 {
            break;
        }
        let ns = ((requested as f64 - c.tokens) * 1e9 / RATE).ceil() as u64;
        sleep(&mut c, ns.max(1))?;
    }
    c.tokens -= requested as f64;
    let result = inner.read(&mut buf[..requested]);
    let n = result.as_ref().copied().unwrap_or(0);
    c.tokens = (c.tokens + (requested - n) as f64).min(BURST);
    c.counters.bytes[source as usize] += n as u64;
    #[cfg(test)]
    {
        let now = c.clock.wall();
        if n > 0 {
            c.read_trace.push((now, n));
        }
    }
    result
}
/// Called by the existing StrictSeed before container allocations. Strings and
/// serde scratch have already been reserved at eight times the raw input size.
pub(crate) fn parse_charge(bytes: usize) -> Result<()> {
    if let Some(shared) = current() {
        let mut c = shared.borrow_mut();
        checked(&mut c)?;
        if c.in_fence {
            c.counters.fence_decodes += 1;
            return Err(stop(&mut c, Outcome::Changed).into());
        }
        if let Some(ticket) = c.parse.as_mut() {
            if let Err(e) = ticket.grow(bytes.checked_mul(2).context("audit parse overflow")?) {
                c.stop = Some(Outcome::Busy);
                return Err(e.into());
            }
            c.parse_steps += 1;
            if c.parse_steps % 256 == 0 {
                cpu_pace(&mut c, false)?;
            }
        }
    }
    Ok(())
}
fn decode<T>(
    bytes: &[u8],
    f: impl FnOnce(&[u8]) -> crate::series_ledger_store::Result<(T, usize)>,
) -> Result<(T, Ticket)> {
    let c = current().context("audit decode outside scope")?;
    let scratch = c.borrow().budget.reserve(
        bytes
            .len()
            .checked_mul(8)
            .context("audit scratch overflow")?,
    )?;
    c.borrow_mut().parse = Some(scratch);
    let result = f(bytes);
    let mut ticket = c.borrow_mut().parse.take().expect("audit parse ticket");
    if let Some(reason) = c.borrow().stop {
        return Err(Stop(reason).into());
    }
    let (value, n) = result?;
    // All allocation peaks were charged before decoding. Retain only the
    // conservative decoded size now, after Value/scratch have been destroyed.
    if n < ticket.bytes() {
        ticket.shrink_to(n);
    }
    Ok((value, ticket))
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Stamp {
    dev: u64,
    ino: u64,
    len: u64,
    mt: (i64, i64),
    ct: (i64, i64),
    mode: u32,
    uid: u32,
    links: u64,
}
fn stamp(m: &Metadata) -> Stamp {
    Stamp {
        dev: m.dev(),
        ino: m.ino(),
        len: m.len(),
        mt: (m.mtime(), m.mtime_nsec()),
        ct: (m.ctime(), m.ctime_nsec()),
        mode: m.mode(),
        uid: m.uid(),
        links: m.nlink(),
    }
}
struct Observed {
    dir: Dir,
    path: String,
    file: Option<File>,
    stamp: Option<Stamp>,
}
impl Observed {
    fn open(dir: &Dir, path: &str, uid: u32) -> Result<Self> {
        match dir.regular(path, uid, false) {
            Ok(file) => {
                let s = stamp(&file.metadata()?);
                Ok(Self {
                    dir: dir.clone(),
                    path: path.into(),
                    file: Some(file),
                    stamp: Some(s),
                })
            }
            Err(e) if e.is_not_found() => Ok(Self {
                dir: dir.clone(),
                path: path.into(),
                file: None,
                stamp: None,
            }),
            Err(e) => Err(e.into()),
        }
    }
    fn unchanged(&self, uid: u32) -> Result<bool> {
        let now = Self::open(&self.dir, &self.path, uid)?;
        Ok(now.stamp == self.stamp
            && self
                .file
                .as_ref()
                .map(|f| f.metadata().map(|m| stamp(&m)))
                .transpose()?
                == self.stamp)
    }
}
struct Observation {
    files: Vec<Observed>,
    _memory: Vec<Ticket>,
    active: Option<ActiveV2>,
    payload_sha: Option<String>,
    transaction: Option<crate::candle_wal::AuditTransaction>,
    canonical: Option<usize>,
    candidate: Option<Outcome>,
    detail: Option<String>,
    pending: bool,
    scope_unresolved: bool,
    coordinate_mismatch: bool,
}
impl Observation {
    fn new() -> Self {
        Self {
            files: Vec::new(),
            _memory: Vec::new(),
            active: None,
            payload_sha: None,
            transaction: None,
            canonical: None,
            candidate: None,
            detail: None,
            pending: false,
            scope_unresolved: false,
            coordinate_mismatch: false,
        }
    }
    fn observe(&mut self, dir: &Dir, path: &str, h: &StoreHandle) -> Result<usize> {
        self._memory.push(h.transient.reserve(path.len() + 512)?);
        self.files.push(Observed::open(dir, path, h.uid)?);
        Ok(self.files.len() - 1)
    }
    fn bytes(
        &mut self,
        dir: &Dir,
        path: &str,
        cap: usize,
        h: &StoreHandle,
        source: Source,
    ) -> Result<(Vec<u8>, Ticket)> {
        let i = self.observe(dir, path, h)?;
        let input = &mut self.files[i];
        let size = input
            .stamp
            .as_ref()
            .map(|s| s.len)
            .context("audit missing file")?;
        if size > cap as u64 {
            return Err(Stop(Outcome::Unavailable).into());
        }
        let memory = h.transient.reserve(size as usize + 1)?;
        let mut bytes = Vec::with_capacity(size as usize + 1);
        crate::boot_recovery_metrics::CountRead {
            inner: input.file.as_mut().expect("observed file"),
            source,
        }
        .take(size + 1)
        .read_to_end(&mut bytes)?;
        if bytes.len() as u64 != size || !input.unchanged(h.uid)? {
            return Err(Stop(Outcome::Changed).into());
        }
        Ok((bytes, memory))
    }
    fn stable(
        &self,
        h: &StoreHandle,
        coordinate: &str,
        started_wall: u64,
        clock: &dyn Clock,
    ) -> Result<bool> {
        h.audit_admission()?;
        if h.audit_pending(coordinate)? != self.pending {
            return Ok(false);
        }
        for f in &self.files {
            if clock.wall().saturating_sub(started_wall) > QUANTUM || !f.unchanged(h.uid)? {
                return Ok(false);
            }
        }
        Ok(true)
    }
}
fn classify(error: &anyhow::Error, scope: bool) -> Outcome {
    if let Some(e) = error.downcast_ref::<Stop>() {
        return e.0;
    }
    // Only this record/descriptor binding defect crosses the coordinate
    // evidence boundary. Other WAL, parser and IO failures keep their policy.
    if error.is::<crate::candle_wal::AuditWalCoordinateMismatch>() {
        return Outcome::GlobalTrust;
    }
    if let Some(e) = error.downcast_ref::<StoreError>() {
        return match e.kind {
            ErrorKind::GenerationBusy | ErrorKind::CapacityExceeded => Outcome::Busy,
            ErrorKind::StorageUnavailable
                if scope
                    && e.io.as_ref().is_none_or(|io| {
                        !matches!(
                            io.kind(),
                            io::ErrorKind::WouldBlock
                                | io::ErrorKind::Interrupted
                                | io::ErrorKind::TimedOut
                        )
                    }) =>
            {
                Outcome::GlobalTrust
            }
            ErrorKind::StorageUnavailable => Outcome::Unavailable,
            _ if scope => Outcome::GlobalTrust,
            _ => Outcome::Corruption,
        };
    }
    // A proof parsing pass wraps read failures in serde_json::Error; its
    // source chain need not expose the original std::io::Error to anyhow.
    if let Some(_kind) = error
        .downcast_ref::<serde_json::Error>()
        .and_then(serde_json::Error::io_error_kind)
    {
        return Outcome::Unavailable;
    }
    if let Some(e) = error.downcast_ref::<io::Error>() {
        // Transient/local IO cannot revoke trust in every coordinate. Missing
        // required scope evidence remains a trust failure; optional absence
        // is classified outside scope.
        if e.kind() != io::ErrorKind::NotFound || !scope {
            return Outcome::Unavailable;
        }
    }
    if scope {
        Outcome::GlobalTrust
    } else {
        Outcome::Corruption
    }
}

pub(crate) fn transient_error(error: &anyhow::Error) -> Option<Outcome> {
    match classify(error, true) {
        outcome @ (Outcome::Busy | Outcome::Changed) => Some(outcome),
        _ => None,
    }
}

fn prepare(
    h: &Arc<StoreHandle>,
    coordinate: &str,
    release: Option<&crate::series_ledger_store::audit_release::OfflineRelease>,
    require_canonical: bool,
) -> Observation {
    let mut o = Observation::new();
    let mut scope = true;
    let result: Result<()> = (|| {
        h.audit_admission()?;
        if let Some(release) = release {
            release.check_controls()?;
        }
        o.pending = h.audit_pending(coordinate)?;
        // Presence gates have no content authority: pause/marker/reset cannot
        // be bypassed by inventing a receipt. Reset decoding is handled below.
        for path in [
            "candle-ingestion/collectors-paused.json".to_string(),
            format!("{coordinate}.recovery-conflict"),
        ] {
            let i = o.observe(&h.root, &path, h)?;
            if release.is_some() {
                if o.files[i].file.is_none() {
                    return Err(Stop(Outcome::Nonterminal).into());
                }
            } else if o.files[i].file.is_some() {
                return Err(Stop(Outcome::Nonterminal).into());
            }
        }
        let reset = format!(
            "candle-ingestion/period-reset/coordinates/{}.json",
            format::sha(coordinate.as_bytes())
        );
        let i = o.observe(&h.root, &reset, h)?;
        if o.files[i].file.is_some() {
            let (bytes, _m) = o.bytes(
                &h.root,
                &reset,
                h.caps.max_metadata_root_bytes,
                h,
                Source::Metadata,
            )?;
            let _parse = h
                .transient
                .reserve(bytes.len().checked_mul(8).context("reset decode memory")?)?;
            if !crate::candle_store::period_reset::audit_ready(&bytes, coordinate)? {
                return Err(Stop(Outcome::Nonterminal).into());
            }
        }
        if o.pending {
            return Err(Stop(Outcome::Nonterminal).into());
        }
        let (bytes, _m) = o.bytes(
            &h.namespace,
            "OWNER.json",
            h.caps.max_metadata_root_bytes,
            h,
            Source::Metadata,
        )?;
        ensure!(
            format::sha(&bytes) == h.audit_owner_sha(),
            "audit OWNER digest"
        );
        drop(bytes);
        drop(_m);
        let (bytes, _m) = o.bytes(
            &h.namespace,
            "ACTIVE.json",
            h.caps.max_metadata_root_bytes,
            h,
            Source::Metadata,
        )?;
        let (active, m) = decode(&bytes, |b| format::decode_active(b, &h.caps))?;
        // Same pure ACTIVE path binding as reader::select, before following
        // the ref. F0/F1 still confirm stability without invoking a reader.
        if active.metadata_root_ref
            != crate::series_ledger_store::paths::root_ref(
                &active.ledger_epoch,
                active.metadata_generation,
            )
        {
            return Err(StoreError::new(ErrorKind::InvalidPath, "active root ref").into());
        }
        o._memory.push(m);
        o.active = Some(active.clone());
        drop(bytes);
        drop(_m);
        let (bytes, _m) = o.bytes(
            &h.namespace,
            &active.metadata_root_ref,
            h.caps.max_metadata_root_bytes,
            h,
            Source::Metadata,
        )?;
        ensure!(
            format::sha(&bytes) == active.metadata_root_sha256,
            "audit root digest"
        );
        let (root, root_memory): (MetadataRootV2, _) =
            decode(&bytes, |b| format::decode_root(b, &h.caps))?;
        reader::validate_root(&active, &root)?;
        drop(bytes);
        drop(_m);
        let identity = reader::resolve(h, coordinate)?;
        let hash = format::sha(coordinate.as_bytes());
        let bucket = usize::from_str_radix(&hash[..2], 16)?;
        o.scope_unresolved = true;
        let reference = &root.pages[bucket];
        let (bytes, _m) = o.bytes(
            &h.namespace,
            &reference.path,
            h.caps.max_metadata_page_bytes,
            h,
            Source::Metadata,
        )?;
        ensure!(format::sha(&bytes) == reference.sha256, "audit page digest");
        let (page, page_memory): (MetadataPageV2, _) =
            decode(&bytes, |b| format::decode_page(b, &h.caps))?;
        reader::validate_page(h, &active, reference, &page)?;
        drop(bytes);
        drop(_m);
        let descriptor = format!("candle-ingestion/wal/{hash}.coordinate");
        let (bytes, _m) = o.bytes(
            &h.root,
            &descriptor,
            h.caps.max_metadata_root_bytes,
            h,
            Source::Descriptor,
        )?;
        ensure!(bytes == coordinate.as_bytes(), "audit descriptor binding");
        drop(bytes);
        drop(_m);
        scope = false;
        // A valid shared page may not yet contain a committed new coordinate.
        // This is unpublished work, not a shared-page/global-trust defect.
        let entry = page
            .entries
            .iter()
            .find(|e| e.store_ref == coordinate)
            .ok_or(Stop(Outcome::Nonterminal))?;
        let (bytes, _m) = o.bytes(
            &h.namespace,
            &entry.payload_ref,
            h.caps.max_coordinate_bytes,
            h,
            Source::Metadata,
        )?;
        o.payload_sha = Some(format::sha(&bytes));
        let (envelope, m): (CoordinateEnvelopeV2, _) =
            decode(&bytes, |b| format::decode_coordinate(b, &h.caps))?;
        let bound = reader::validate_coordinate(&active, &identity, entry, coordinate, &envelope)?;
        if envelope.projection_receipt.is_none() {
            return Err(Stop(Outcome::Nonterminal).into());
        }
        ensure!(
            bound == reader::ReceiptBinding::Bound,
            "audit receipt not Bound"
        );
        drop(bytes);
        drop(_m);
        drop(page);
        drop(page_memory);
        drop(root);
        drop(root_memory);
        let wal = format!("candle-ingestion/wal/{hash}.wal");
        let i = o.observe(&h.root, &wal, h)?;
        let file = o.files[i]
            .file
            .as_ref()
            .context("audit missing WAL")?
            .try_clone()?;
        let tx = crate::candle_wal::audit_transaction(file, h.transient.clone(), coordinate)?
            .ok_or(Stop(Outcome::Nonterminal))?;
        let receipt = envelope
            .projection_receipt
            .as_ref()
            .context("audit receipt absent")?;
        ensure!(
            receipt.tx_id == tx.tx && receipt.new_sha == tx.new_sha,
            "audit receipt/transaction mismatch"
        );
        drop(envelope);
        drop(m);
        let settled = format!("candle-ingestion/wal/{}.settled.json", tx.tx);
        let (bytes, _m) = o.bytes(&h.root, &settled, 64 * 1024, h, Source::Settled)?;
        let _parse = h
            .transient
            .reserve(bytes.len().checked_mul(8).context("settlement memory")?)?;
        crate::candle_wal::audit_settlement(&bytes, coordinate, &tx.tx)?;
        o.transaction = Some(tx);
        let canonical = o.observe(&h.root, coordinate, h)?;
        o.canonical = Some(canonical);
        if require_canonical {
            ensure!(o.files[canonical].file.is_some(), "audit missing canonical");
        }
        Ok(())
    })();
    if let Err(error) = result {
        o.coordinate_mismatch = error.is::<crate::candle_wal::AuditWalCoordinateMismatch>();
        o.candidate = Some(classify(&error, scope));
        o.detail = Some(format!("{error:#}"));
    }
    o
}
struct AuditLease {
    shared: crate::series_ledger_store::owner::SharedLease,
    _maintenance: crate::candle_store::collection_gate::Writer,
}
impl AuditLease {
    fn acquire(h: &Arc<StoreHandle>) -> Result<Self> {
        let (shared, maintenance) = h.audit_lease()?;
        Ok(Self {
            shared,
            _maintenance: maintenance,
        })
    }
}
// Private fields: no caller can manufacture marker authority from a coordinate
// or a report. The owner lease and the actual CSV lock outlive publication.
struct AuditFenceGuard<'a> {
    lease: &'a AuditLease,
    observation: &'a Observation,
    coordinate: &'a str,
    _csv: tokio::sync::OwnedMutexGuard<()>,
    control: Rc<RefCell<Control>>,
    started_wall: u64,
}
impl Drop for AuditFenceGuard<'_> {
    fn drop(&mut self) {
        let mut c = self.control.borrow_mut();
        c.in_fence = false;
        c.counters.fences += 1;
        let held = c.clock.wall().saturating_sub(self.started_wall);
        c.counters.fence_max_ns = c.counters.fence_max_ns.max(held);
        if held > QUANTUM {
            c.counters.fence_overruns += 1;
        }
    }
}
fn fence<'a>(
    lease: &'a AuditLease,
    o: &'a Observation,
    coordinate: &'a str,
    path: &Path,
) -> Result<AuditFenceGuard<'a>> {
    let shared = current().expect("audit fence scope");
    cpu_pace(&mut shared.borrow_mut(), true)?;
    let csv = crate::backfill_util::file_lock(path)
        .try_lock_owned()
        .map_err(|_| Stop(Outcome::Busy))?;
    let (started_wall, clock) = {
        let c = shared.borrow();
        (c.clock.wall(), c.clock.clone())
    };
    let guard = AuditFenceGuard {
        lease,
        observation: o,
        coordinate,
        _csv: csv,
        control: shared,
        started_wall,
    };
    guard.control.borrow_mut().in_fence = true;
    #[cfg(test)]
    test_hook(5); // Deterministic OS-descheduling/fence-age regression only.
    if o.stable(&lease.shared.handle, coordinate, started_wall, &*clock)?
        && clock.wall().saturating_sub(started_wall) <= QUANTUM
    {
        Ok(guard)
    } else {
        Err(Stop(Outcome::Changed).into())
    }
}
fn same_version(begin: &Observation, end: &Observation) -> bool {
    let (Some(a), Some(b), Some(ai), Some(bi)) = (
        &begin.transaction,
        &end.transaction,
        begin.canonical,
        end.canonical,
    ) else {
        return false;
    };
    begin.active.as_ref().map(|a| &a.ledger_epoch) == end.active.as_ref().map(|a| &a.ledger_epoch)
        && begin.payload_sha.is_some()
        && begin.payload_sha == end.payload_sha
        && a.tx == b.tx
        && a.new_sha == b.new_sha
        && a.proof_ids == b.proof_ids
        && begin.files[ai].stamp == end.files[bi].stamp
}

/// The future C caller must run this on one blocking thread and pass its
/// already-registered physical-v2 StoreHandle (C selects the store first).
/// Legacy/NoStore scheduling is outside this internal API. A never registers
/// a worker or mutates data.
#[allow(dead_code)] // A ships an internal surface; C's operational wiring is explicitly excluded.
pub(crate) fn inspect(h: &Arc<StoreHandle>, coordinate: &str, cancel: Arc<AtomicBool>) -> Report {
    inspect_clock(
        h,
        coordinate,
        cancel,
        Rc::new(SystemClock {
            start: Instant::now(),
        }),
        None,
        None,
        None,
    )
}
/// B-only internal operation. No HTTP/CLI/scheduler is wired to it.
#[allow(dead_code)] // Operational caller belongs to C after R/alert intake.
pub(crate) fn inspect_and_record(
    h: &Arc<StoreHandle>,
    coordinate: &str,
    cancel: Arc<AtomicBool>,
    context: &RecordContext,
) -> Report {
    inspect_clock(
        h,
        coordinate,
        cancel,
        Rc::new(SystemClock {
            start: Instant::now(),
        }),
        Some(context),
        None,
        None,
    )
}
fn control_scope(
    h: &Arc<StoreHandle>,
    cancel: Arc<AtomicBool>,
    clock: Rc<dyn Clock>,
) -> (Rc<RefCell<Control>>, Scope) {
    assert!(current().is_none(), "nested audit scope");
    let now = clock.wall();
    let cpu = clock.cpu();
    let control = Rc::new(RefCell::new(Control {
        #[cfg(test)]
        read_trace: Vec::new(),
        root: h.audit_root().into(),
        budget: h.transient.clone(),
        cancel,
        clock,
        start_wall: now,
        start_cpu: cpu,
        last_tokens: now,
        last_cpu: cpu,
        last_cpu_wall: now,
        cpu_credit: QUANTUM as f64,
        tokens: BURST,
        counters: Counters::default(),
        stop: None,
        in_fence: false,
        parse: None,
        parse_steps: 0,
    }));
    CONTROL.with(|c| *c.borrow_mut() = Some(control.clone()));
    (control, Scope)
}

fn inspect_clock(
    h: &Arc<StoreHandle>,
    coordinate: &str,
    cancel: Arc<AtomicBool>,
    clock: Rc<dyn Clock>,
    record: Option<&RecordContext>,
    release: Option<&crate::series_ledger_store::audit_release::OfflineRelease>,
    evidence: Option<&RefCell<authority::Evidence>>,
) -> Report {
    let mut report = Report {
        recording: if record.is_some() {
            Recording::NoFinding
        } else {
            Recording::NotRequested
        },
        #[cfg(test)]
        read_trace: Vec::new(),
        outcome: Outcome::Unavailable,
        coordinate: coordinate.into(),
        epoch: None,
        tx: None,
        new_sha: None,
        detail: None,
        counters: Counters::default(),
        rows_verified: None,
        canonical_sha256: None,
    };
    if current().is_some() {
        report.detail = Some("nested audit refused".into());
        return report;
    }
    let (control, _scope) = control_scope(h, cancel, clock);
    let result: Result<Outcome> = (|| {
        let lease = AuditLease::acquire(h)?;
        reader::resolve(h, coordinate)?;
        let path = PathBuf::from(h.audit_root()).join(coordinate);
        let begin = prepare(h, coordinate, release, true);
        test_hook(3);
        let first = fence(&lease, &begin, coordinate, &path)?;
        if let Some(outcome) = begin.candidate {
            report.detail = begin.detail.clone();
            if record.is_some() && outcome == Outcome::GlobalTrust {
                report.recording = first.diagnose_global()?;
            } else if let Some(context) = record.filter(|_| outcome == Outcome::Corruption) {
                drop(first);
                let end = prepare(h, coordinate, release, true);
                let marker = quarantine::prepare_marker(
                    &end,
                    coordinate,
                    context,
                    "coordinate_evidence",
                    &h.transient,
                )?;
                let last = fence(&lease, &end, coordinate, &path)?;
                if end.candidate == Some(Outcome::GlobalTrust) {
                    report.recording = last.diagnose_global()?;
                    return Ok(Outcome::GlobalTrust);
                }
                if marker.is_none() {
                    report.recording = Recording::Unconfirmed;
                    return Ok(outcome);
                }
                if !same_version(&begin, &end) || end.candidate != Some(Outcome::Corruption) {
                    report.recording = Recording::Unconfirmed;
                    return Ok(Outcome::Changed);
                }
                report.recording = last.record(marker)?;
                if report.recording == Recording::Unconfirmed {
                    return Ok(Outcome::GlobalTrust);
                }
            }
            return Ok(outcome);
        }
        drop(first);
        let tx = begin
            .transaction
            .as_ref()
            .context("audit prepared transaction")?;
        report.epoch = begin.active.as_ref().map(|a| a.ledger_epoch.clone());
        report.tx = Some(tx.tx.clone());
        report.new_sha = Some(tx.new_sha.clone());
        test_hook(0);
        let file = begin.files[begin.canonical.context("audit canonical index")?]
            .file
            .as_ref()
            .context("audit canonical fd")?
            .try_clone()?;
        let canonical_evidence = release
            .map(|_| -> Result<_> { Ok((file.try_clone()?, authority::evidence_stamp(&file)?)) })
            .transpose()?;
        let mut rows = Rows::from_file(h.audit_root(), file, &tx.new_sha)?;
        let content = if release.is_some() {
            authority::verify_observed(
                h.audit_root(),
                coordinate,
                &mut rows,
                Some(&tx.proof_ids),
                |_, _| Ok(()),
                evidence,
            )
        } else {
            authority::verify(h.audit_root(), coordinate, &mut rows, Some(&tx.proof_ids))
        };
        if let Ok(n) = &content {
            report.rows_verified = Some(*n);
            report.canonical_sha256 = rows.actual_sha().map(str::to_owned);
            if let (Some(evidence), Some((file, before)), Some(sha)) = (
                evidence,
                canonical_evidence,
                report.canonical_sha256.as_ref(),
            ) {
                evidence.borrow_mut().record(
                    authority::MeasuredFile {
                        kind: "canonical".into(),
                        path: coordinate.into(),
                        sha256: sha.clone(),
                        bytes: before.2,
                    },
                    file,
                    before,
                )?;
            }
        }
        test_hook(1);
        for attempt in 0..3 {
            let end = prepare(h, coordinate, release, true);
            let outcome = match &content {
                Ok(_) => Outcome::Verified,
                Err(e) => classify(e, false),
            };
            let marker = if let Some(context) = record.filter(|_| {
                outcome == Outcome::Corruption
                    && end.candidate.is_none()
                    && same_version(&begin, &end)
            }) {
                quarantine::prepare_marker(
                    &end,
                    coordinate,
                    context,
                    "canonical_proof_raw",
                    &h.transient,
                )?
            } else {
                None
            };
            test_hook(2);
            let last = match fence(&lease, &end, coordinate, &path) {
                Err(error)
                    if error
                        .downcast_ref::<Stop>()
                        .is_some_and(|e| e.0 == Outcome::Changed)
                        && attempt < 2 =>
                {
                    continue
                }
                result => result?,
            };
            if let Some(outcome) = end.candidate {
                report.detail = end.detail.clone();
                if record.is_some() && outcome == Outcome::GlobalTrust {
                    report.recording = last.diagnose_global()?;
                }
                return Ok(outcome);
            }
            if !same_version(&begin, &end) {
                return Ok(Outcome::Changed);
            }
            if let Err(error) = &content {
                report.detail = Some(format!("{error:#}"));
            }
            if record.is_some() && outcome == Outcome::Corruption {
                report.recording = last.record(marker)?;
                if report.recording == Recording::Unconfirmed {
                    return Ok(Outcome::GlobalTrust);
                }
            }
            return Ok(outcome);
        }
        Err(Stop(Outcome::Changed).into())
    })();
    report.outcome = match result {
        Ok(outcome) => outcome,
        Err(error) => {
            report.detail = Some(format!("{error:#}"));
            classify(&error, true)
        }
    };
    if record.is_some()
        && report.outcome == Outcome::GlobalTrust
        && report.recording == Recording::NoFinding
        && control.borrow().stop.is_none()
    {
        report.recording = quarantine::diagnose_admission_failure(h);
    }
    if let Err(error) = cpu_pace(&mut control.borrow_mut(), true) {
        report.detail = Some(error.to_string());
    }
    if !matches!(
        report.recording,
        Recording::Recorded | Recording::Unconfirmed
    ) {
        if let Some(reason) = control.borrow().stop {
            report.outcome = reason;
        }
    }
    report.counters = control.borrow().counters.clone();
    #[cfg(test)]
    {
        report.read_trace = control.borrow().read_trace.clone();
    }
    report
}
#[cfg(test)]
thread_local! { pub(crate) static HOOK: RefCell<Option<Box<dyn FnMut(u8)>>> = const {RefCell::new(None)}; }
fn test_hook(stage: u8) {
    #[cfg(test)]
    HOOK.with(|h| {
        if let Some(f) = h.borrow_mut().as_mut() {
            f(stage);
        }
    });
    #[cfg(not(test))]
    let _ = stage;
}
#[cfg(test)]
pub(crate) fn test_empty_tokens() {
    let c = current().unwrap();
    let mut c = c.borrow_mut();
    c.tokens = 0.0;
    c.last_tokens = c.clock.wall();
}

#[cfg(test)]
pub(crate) fn inspect_test_clock(
    h: &Arc<StoreHandle>,
    coordinate: &str,
    cancel: Arc<AtomicBool>,
    clock: Rc<dyn Clock>,
) -> Report {
    inspect_clock(h, coordinate, cancel, clock, None, None, None)
}

#[cfg(test)]
pub(crate) fn test_classify(error: &anyhow::Error) -> Outcome {
    classify(error, false)
}

#[cfg(test)]
pub(crate) fn test_classify_scope(error: &anyhow::Error) -> Outcome {
    classify(error, true)
}

#[cfg(test)]
pub(crate) fn test_record(
    h: &Arc<StoreHandle>,
    coordinate: &str,
    cancel: Arc<AtomicBool>,
    clock: Rc<dyn Clock>,
    context: &RecordContext,
) -> Report {
    inspect_clock(h, coordinate, cancel, clock, Some(context), None, None)
}

/// Private release capability changes only the pause/marker presence gate.
/// No recording, recovery, writer or pending-clear path is selected here.
pub(crate) fn inspect_release(
    cap: &crate::series_ledger_store::audit_release::OfflineRelease,
    evidence: &RefCell<authority::Evidence>,
) -> Report {
    inspect_clock(
        cap.handle(),
        cap.coordinate(),
        Arc::new(AtomicBool::new(false)),
        Rc::new(SystemClock {
            start: Instant::now(),
        }),
        None,
        Some(cap),
        Some(evidence),
    )
}
pub(crate) struct ReleaseBinding {
    pub epoch: String,
    pub transaction: crate::candle_wal::AuditTransaction,
    pub preservation_paths: Vec<String>,
    _memory: Ticket,
}
pub(crate) fn release_binding(
    cap: &crate::series_ledger_store::audit_release::OfflineRelease,
) -> Result<ReleaseBinding> {
    let h = cap.handle();
    let (control, _scope) = control_scope(
        h,
        Arc::new(AtomicBool::new(false)),
        Rc::new(SystemClock {
            start: Instant::now(),
        }),
    );
    let lease = AuditLease::acquire(h)?;
    let observation = prepare(h, cap.coordinate(), Some(cap), false);
    let path = PathBuf::from(h.audit_root()).join(cap.coordinate());
    drop(fence(&lease, &observation, cap.coordinate(), &path)?);
    cpu_pace(&mut control.borrow_mut(), true)?;
    ensure!(
        observation.candidate.is_none(),
        "release binding: {:?}: {:?}",
        observation.candidate,
        observation.detail
    );
    let h = cap.handle();
    let mut preservation_paths = Vec::new();
    let mut memory = h.transient.reserve(256)?;
    for observed in &observation.files {
        if observed.file.is_none() && observed.path != cap.coordinate() {
            continue;
        }
        let prefix = if observed.dir.identity()? == h.namespace.identity()? {
            "candle-ingestion/series-ledger-v2/"
        } else {
            ""
        };
        memory.grow(prefix.len() + observed.path.len() + 128)?;
        preservation_paths.push(format!("{prefix}{}", observed.path));
    }
    Ok(ReleaseBinding {
        preservation_paths,
        _memory: memory,
        epoch: observation.active.context("release ACTIVE")?.ledger_epoch,
        transaction: observation.transaction.context("release transaction")?,
    })
}
